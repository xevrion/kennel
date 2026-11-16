//! Whether a shell command an agent has queued can destroy files: `rm -rf`,
//! `git reset --hard`, `git clean -fdx`, `git checkout .`, `find -delete`,
//! a `>` that empties a file. The desktop's tripwire (desktop/src/tripwire.rs)
//! reads each new command from the transcript (`calls_since`) and, when this
//! says it is one of those, asks undo for a fresh copy before it runs.
//!
//! It is a best effort, read from the words alone: a command that hides what
//! it does (a script, a variable, an alias) passes, and nothing here ever
//! stops a command. A copy taken for nothing costs only a little disk.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Component, Path, PathBuf};

use serde_json::Value;

use crate::facts::{SHELLS, command_line};
use crate::provider::Provider;

// What a command does that undo cares about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    // rm -r, rm with a wildcard, shred, unlink.
    Remove,
    // find with -delete, or -exec rm.
    Find,
    // > over a file, or truncate.
    Empty,
    // git reset --hard, git checkout . or -f, git restore, git switch -f.
    GitDiscard,
    // git clean -f.
    GitClean,
    // git branch -D, git stash drop or clear.
    GitRefs,
}

impl Kind {
    // How the tripwire's toast says it.
    pub fn label(self) -> &'static str {
        match self {
            Kind::Remove => "deletes files",
            Kind::Find => "deletes what find matches",
            Kind::Empty => "empties a file",
            Kind::GitDiscard => "throws away changes",
            Kind::GitClean => "deletes untracked files",
            Kind::GitRefs => "drops a branch or a stash",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Risk {
    pub kind: Kind,
    // The paths it names, made absolute. Empty when it names none it could
    // read (a variable, xargs).
    pub paths: Vec<PathBuf>,
    // A path it names is outside the tab's folder, so undo's copies of that
    // folder don't hold it.
    pub outside: bool,
}

// Every part of `command` that can destroy files, as run in `cwd`.
pub fn classify(command: &str, cwd: &Path, home: &Path) -> Vec<Risk> {
    let mut found = Vec::new();
    classify_into(command, cwd, home, 0, &mut found);
    found
}

// A shell wrapped in a shell (`bash -lc '...'`) is read again, a few deep.
const DEPTH: usize = 4;

fn classify_into(command: &str, cwd: &Path, home: &Path, depth: usize, found: &mut Vec<Risk>) {
    if depth > DEPTH {
        return;
    }
    let mut cwd = cwd.to_path_buf();
    for simple in split(command) {
        // `cd dir && rm -rf build` removes dir/build.
        if let [cd, to] = simple.words.as_slice()
            && cd == "cd"
        {
            cwd = resolve(to, &cwd, home);
            continue;
        }
        for target in &simple.truncates {
            if !is_device(target) {
                found.push(risk(Kind::Empty, std::slice::from_ref(target), &cwd, home));
            }
        }
        let words = unwrap(&simple.words);
        if let Some(script) = shell_script(words) {
            classify_into(script, &cwd, home, depth + 1, found);
            continue;
        }
        if let Some(risk) = simple_risk(words, &cwd, home) {
            found.push(risk);
        }
    }
}

// One command between `&&`, `||`, `;`, `|`, `&` or a new line: its words,
// and the files a `>` in it writes over.
#[derive(Debug, Default, PartialEq)]
struct Simple {
    words: Vec<String>,
    truncates: Vec<String>,
}

// Splits a command line the way a POSIX shell would, closely enough to find
// the commands in it: quotes and backslashes, the operators between
// commands, and redirections. `$(...)` and backticks are left in words.
fn split(line: &str) -> Vec<Simple> {
    let mut out = Vec::new();
    let mut simple = Simple::default();
    let mut word = String::new();
    // A word was started, even an empty one ('').
    let mut started = false;
    // The next word is where a `>` writes.
    let mut redirect: Option<bool> = None;
    let chars: Vec<char> = line.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        match c {
            '\'' => {
                started = true;
                i += 1;
                while i < chars.len() && chars[i] != '\'' {
                    word.push(chars[i]);
                    i += 1;
                }
            }
            '"' => {
                started = true;
                i += 1;
                while i < chars.len() && chars[i] != '"' {
                    if chars[i] == '\\' && i + 1 < chars.len() && "\"\\$`".contains(chars[i + 1]) {
                        i += 1;
                    }
                    word.push(chars[i]);
                    i += 1;
                }
            }
            '\\' if i + 1 < chars.len() => {
                started = true;
                i += 1;
                if chars[i] != '\n' {
                    word.push(chars[i]);
                }
            }
            '#' if !started => {
                while i < chars.len() && chars[i] != '\n' {
                    i += 1;
                }
                continue;
            }
            ' ' | '\t' => end_word(&mut word, &mut started, &mut simple, &mut redirect),
            '\n' | ';' | '&' | '|' | '(' | ')' => {
                // `2>&1` and `>&2` point one stream at another: no file.
                if c == '&' && (word.ends_with('>') || chars.get(i + 1) == Some(&'>')) {
                    if word.ends_with('>') {
                        word.pop();
                        started = !word.is_empty();
                    }
                    end_word(&mut word, &mut started, &mut simple, &mut redirect);
                    // `&>file` writes over the file, `>&2` doesn't.
                    if chars.get(i + 1) == Some(&'>') {
                        i += 1;
                        let append = chars.get(i + 1) == Some(&'>');
                        if append {
                            i += 1;
                        }
                        redirect = Some(!append);
                    } else {
                        redirect = Some(false);
                    }
                    i += 1;
                    continue;
                }
                end_word(&mut word, &mut started, &mut simple, &mut redirect);
                if !simple.words.is_empty() || !simple.truncates.is_empty() {
                    out.push(std::mem::take(&mut simple));
                }
            }
            '>' => {
                // A number right before it names the stream: `2>err.log`.
                if word.chars().all(|c| c.is_ascii_digit()) && !word.is_empty() {
                    word.clear();
                    started = false;
                }
                end_word(&mut word, &mut started, &mut simple, &mut redirect);
                let mut append = false;
                if chars.get(i + 1) == Some(&'>') {
                    append = true;
                    i += 1;
                } else if chars.get(i + 1) == Some(&'|') {
                    i += 1;
                }
                if chars.get(i + 1) == Some(&'&') {
                    // `>&2`: another stream.
                    i += 1;
                    redirect = Some(false);
                } else {
                    redirect = Some(!append);
                }
            }
            '<' => {
                end_word(&mut word, &mut started, &mut simple, &mut redirect);
                redirect = Some(false);
                // A heredoc's body is the shell's input, not commands.
                if chars.get(i + 1) == Some(&'<') {
                    break;
                }
            }
            c => {
                started = true;
                word.push(c);
            }
        }
        i += 1;
    }
    end_word(&mut word, &mut started, &mut simple, &mut redirect);
    if !simple.words.is_empty() || !simple.truncates.is_empty() {
        out.push(simple);
    }
    out
}

// Ends the word being read: a command's word, or where a `>` writes.
fn end_word(
    word: &mut String,
    started: &mut bool,
    simple: &mut Simple,
    redirect: &mut Option<bool>,
) {
    if !*started {
        return;
    }
    let text = std::mem::take(word);
    match redirect.take() {
        Some(true) => simple.truncates.push(text),
        Some(false) => {}
        None => simple.words.push(text),
    }
    *started = false;
}

// The command a wrapper runs: `sudo rm`, `env X=1 rm`, `time rm`, `xargs rm`.
fn unwrap(mut words: &[String]) -> &[String] {
    loop {
        let Some((first, rest)) = words.split_first() else {
            return words;
        };
        let name = program(first);
        words = match name {
            _ if first.contains('=') && !first.starts_with('=') && !first.starts_with('-') => rest,
            "sudo" | "doas" | "env" | "time" | "nohup" | "nice" | "command" | "exec"
            | "builtin" | "xargs" | "caffeinate" => skip_flags(rest),
            "timeout" => skip_flags(rest).get(1..).unwrap_or(&[]),
            _ => return words,
        };
    }
}

fn skip_flags(words: &[String]) -> &[String] {
    let at = words
        .iter()
        .position(|w| !w.starts_with('-'))
        .unwrap_or(words.len());
    &words[at..]
}

// A program's name, wherever it lives: `/bin/rm` is rm.
fn program(word: &str) -> &str {
    word.rsplit('/').next().unwrap_or(word)
}

// `bash -lc 'rm -rf x'` and `sh -c "..."`: the script it runs. `eval` too.
fn shell_script(words: &[String]) -> Option<&str> {
    let (first, rest) = words.split_first()?;
    match program(first) {
        "eval" => rest.first().map(String::as_str),
        "sh" | "bash" | "zsh" | "dash" | "ksh" | "fish" => {
            let at = rest
                .iter()
                .position(|w| w.starts_with('-') && !w.starts_with("--") && w[1..].contains('c'))?;
            rest.get(at + 1).map(String::as_str)
        }
        _ => None,
    }
}

fn simple_risk(words: &[String], cwd: &Path, home: &Path) -> Option<Risk> {
    let (first, rest) = words.split_first()?;
    let (kind, paths): (Kind, Vec<String>) = match program(first) {
        "rm" => {
            let (flags, args) = flags_and_args(rest);
            let recursive = flags
                .iter()
                .any(|f| f == "--recursive" || (!f.starts_with("--") && f.contains(['r', 'R'])));
            let wild = args.iter().any(|a| a.contains(['*', '?']));
            if !recursive && !wild {
                return None;
            }
            (Kind::Remove, args)
        }
        "shred" | "unlink" => (Kind::Remove, flags_and_args(rest).1),
        "truncate" => (Kind::Empty, flags_and_args(rest).1),
        "find" => {
            let deletes = rest.iter().any(|w| w == "-delete")
                || rest.windows(2).any(|w| {
                    matches!(w[0].as_str(), "-exec" | "-execdir") && program(&w[1]) == "rm"
                });
            if !deletes {
                return None;
            }
            let roots: Vec<String> = rest
                .iter()
                .take_while(|w| !w.starts_with('-') && !w.starts_with('(') && *w != "!")
                .cloned()
                .collect();
            let roots = if roots.is_empty() {
                vec![".".into()]
            } else {
                roots
            };
            (Kind::Find, roots)
        }
        "git" => return git_risk(rest, cwd, home),
        _ => return None,
    };
    Some(risk(kind, &paths, cwd, home))
}

// `-rf a -- -b`: the flags, and the rest, `--` ending the flags.
fn flags_and_args(words: &[String]) -> (Vec<String>, Vec<String>) {
    let (mut flags, mut args) = (Vec::new(), Vec::new());
    let mut ended = false;
    for word in words {
        if !ended && word == "--" {
            ended = true;
        } else if !ended && word.starts_with('-') && word.len() > 1 {
            flags.push(word.clone());
        } else {
            args.push(word.clone());
        }
    }
    (flags, args)
}

fn git_risk(words: &[String], cwd: &Path, home: &Path) -> Option<Risk> {
    // `git -C dir ...` works in dir; other options before the command are
    // passed over.
    let mut dir = cwd.to_path_buf();
    let mut i = 0;
    while let Some(word) = words.get(i) {
        match word.as_str() {
            "-C" => {
                dir = resolve(words.get(i + 1)?, cwd, home);
                i += 2;
            }
            "-c" | "--git-dir" | "--work-tree" => i += 2,
            w if w.starts_with('-') => i += 1,
            _ => break,
        }
    }
    let (command, rest) = words.get(i..)?.split_first()?;
    let has = |flag: &str| rest.iter().any(|w| w == flag);
    let short = |letter: char| {
        rest.iter()
            .any(|w| w.starts_with('-') && !w.starts_with("--") && w.contains(letter))
    };
    let kind = match command.as_str() {
        "reset" if has("--hard") || has("--merge") || has("--keep") => Kind::GitDiscard,
        "checkout" if has(".") || has("--") || short('f') || has("--force") => Kind::GitDiscard,
        "restore" if !(rest.iter().all(|w| w.starts_with('-')) || is_staged_only(rest)) => {
            Kind::GitDiscard
        }
        "switch" if short('f') || has("--force") || has("--discard-changes") => Kind::GitDiscard,
        "clean" if short('f') || has("--force") => Kind::GitClean,
        "stash" if matches!(rest.first().map(String::as_str), Some("drop" | "clear")) => {
            Kind::GitRefs
        }
        "branch" if short('D') || has("--delete") || short('d') => Kind::GitRefs,
        _ => return None,
    };
    let dir = dir.to_string_lossy().into_owned();
    Some(risk(kind, &[dir], cwd, home))
}

// `git restore --staged x` only touches the index, never a file.
fn is_staged_only(words: &[String]) -> bool {
    let staged = words.iter().any(|w| w == "--staged" || w == "-S");
    let worktree = words.iter().any(|w| w == "--worktree" || w == "-W");
    staged && !worktree
}

fn risk(kind: Kind, paths: &[String], cwd: &Path, home: &Path) -> Risk {
    let mut resolved = Vec::new();
    let mut outside = false;
    for path in paths {
        // A path from a variable kennel can't read, or a wildcard's own
        // folder: its folder is what counts.
        let path = match path.find(['*', '?', '[']) {
            Some(at) => &path[..at],
            None => path.as_str(),
        };
        if unreadable(path) {
            continue;
        }
        let at = resolve(path, cwd, home);
        outside |= !at.starts_with(cwd);
        resolved.push(at);
    }
    Risk {
        kind,
        paths: resolved,
        outside,
    }
}

// A word whose path depends on what kennel can't see: `$DIR`, `$(pwd)`.
fn unreadable(path: &str) -> bool {
    let known = ["$HOME", "${HOME}"];
    let rest = known.iter().fold(path.to_string(), |p, k| p.replace(k, ""));
    rest.contains('$') || rest.contains('`')
}

// A path as the shell would find it from `cwd`, `..` and `.` taken out.
fn resolve(path: &str, cwd: &Path, home: &Path) -> PathBuf {
    let home_text = home.to_string_lossy();
    let path = path
        .replace("${HOME}", &home_text)
        .replace("$HOME", &home_text);
    let path = crate::paths::expand_home(&path, home);
    let joined = if path.is_absolute() {
        path
    } else {
        cwd.join(path)
    };
    let mut out = PathBuf::new();
    for part in joined.components() {
        match part {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            part => out.push(part),
        }
    }
    out
}

fn is_device(path: &str) -> bool {
    path.starts_with("/dev/") || path.starts_with('&')
}

// A shell command an agent logged, from its transcript.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Queued {
    // The tool call's id.
    pub call: String,
    pub command: String,
    // Its result was in the same read: it had run already when kennel saw
    // it.
    pub ran: bool,
    // When the agent logged it, in unix milliseconds, from the record's own
    // timestamp: the soonest it could have run. None when the record has
    // none.
    pub at: Option<i64>,
}

// The most read in one go. A transcript that grew by more since the last
// read is read from this far before its end.
const READ_CAP: u64 = 8 * 1024 * 1024;

// The shell commands written to the transcript at `path` from byte `from`
// on, and where the next read starts: after the last whole line, so a line
// being written is read whole next time. None when the file can't be read.
pub fn calls_since(provider: Provider, path: &Path, from: u64) -> Option<(Vec<Queued>, u64)> {
    read_since(provider, path, from).map(|read| (read.calls, read.at))
}

// One read of a transcript: the shell commands logged in it, the calls
// whose result it logged (an earlier read's commands among them), and
// where the next read starts.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Logged {
    pub calls: Vec<Queued>,
    pub results: Vec<String>,
    pub at: u64,
}

// The same as `calls_since`, with the results.
pub fn read_since(provider: Provider, path: &Path, from: u64) -> Option<Logged> {
    let mut file = File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    // Shorter than before: a new file in its place.
    let from = if from > len { 0 } else { from };
    let start = from.max(len.saturating_sub(READ_CAP));
    file.seek(SeekFrom::Start(start)).ok()?;
    let mut bytes = Vec::with_capacity((len - start) as usize);
    file.by_ref()
        .take(len - start)
        .read_to_end(&mut bytes)
        .ok()?;
    let mut skip = 0;
    // Read from the middle of a line: that line was read before, or is too
    // far back.
    if start > from {
        skip = memchr::memchr(b'\n', &bytes).map_or(bytes.len(), |at| at + 1);
    }
    let whole = memchr::memrchr(b'\n', &bytes).map_or(0, |at| at + 1);
    let mut calls: Vec<Queued> = Vec::new();
    let mut results = Vec::new();
    if whole > skip {
        for line in bytes[skip..whole].split(|&b| b == b'\n') {
            read_line(provider, line, &mut calls, &mut results);
        }
    }
    for call in &mut calls {
        call.ran = results.contains(&call.call);
    }
    Some(Logged {
        calls,
        results,
        at: start + whole.max(skip) as u64,
    })
}

fn read_line(provider: Provider, line: &[u8], calls: &mut Vec<Queued>, results: &mut Vec<String>) {
    let looks = |what: &[u8]| memchr::memmem::find(line, what).is_some();
    match provider {
        Provider::Claude => {
            if !looks(br#""tool_use""#) && !looks(br#""tool_result""#) {
                return;
            }
            let Ok(record) = serde_json::from_slice::<Value>(line) else {
                return;
            };
            let Some(blocks) = record["message"]["content"].as_array() else {
                return;
            };
            let at = logged(&record);
            for block in blocks {
                match block["type"].as_str() {
                    Some("tool_use") if block["name"] == "Bash" => {
                        let (Some(id), Some(command)) =
                            (block["id"].as_str(), block["input"]["command"].as_str())
                        else {
                            continue;
                        };
                        calls.push(Queued {
                            call: id.to_string(),
                            command: command.to_string(),
                            ran: false,
                            at,
                        });
                    }
                    Some("tool_result") => {
                        if let Some(id) = block["tool_use_id"].as_str() {
                            results.push(id.to_string());
                        }
                    }
                    _ => {}
                }
            }
        }
        Provider::Codex => {
            if !looks(br#""response_item""#) {
                return;
            }
            let Ok(record) = serde_json::from_slice::<Value>(line) else {
                return;
            };
            let payload = &record["payload"];
            let id = payload["call_id"].as_str().unwrap_or("").to_string();
            let at = logged(&record);
            match payload["type"].as_str() {
                Some("function_call")
                    if SHELLS.contains(&payload["name"].as_str().unwrap_or("")) =>
                {
                    let args = payload["arguments"]
                        .as_str()
                        .and_then(|a| serde_json::from_str::<Value>(a).ok())
                        .unwrap_or(Value::Null);
                    let command = codex_command(&args["command"])
                        .or_else(|| args["cmd"].as_str().map(String::from));
                    if let Some(command) = command {
                        calls.push(Queued {
                            call: id,
                            command,
                            ran: false,
                            at,
                        });
                    }
                }
                Some("local_shell_call") => {
                    if let Some(command) = codex_command(&payload["action"]["command"]) {
                        calls.push(Queued {
                            call: id,
                            command,
                            ran: false,
                            at,
                        });
                    }
                }
                Some("function_call_output" | "custom_tool_call_output") => results.push(id),
                _ => {}
            }
        }
        Provider::Shell => {}
    }
}

// When a transcript record was written: claude and codex both stamp each
// one with an ISO time.
fn logged(record: &Value) -> Option<i64> {
    record["timestamp"]
        .as_str()
        .and_then(crate::text::parse_iso_ms)
}

// A command as Codex hands it to its shell: a list of words, or one string.
fn codex_command(command: &Value) -> Option<String> {
    match command {
        Value::String(text) => Some(text.clone()),
        Value::Array(list) => {
            let words: Vec<String> = list
                .iter()
                .filter_map(|w| w.as_str().map(String::from))
                .collect();
            (!words.is_empty()).then(|| command_line(&words))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn kinds(command: &str) -> Vec<(Kind, bool)> {
        classify(command, Path::new("/w/api"), Path::new("/home/me"))
            .into_iter()
            .map(|r| (r.kind, r.outside))
            .collect()
    }

    #[test]
    fn real_destructive_commands_are_found() {
        let cases: &[(&str, Kind)] = &[
            ("rm -rf build", Kind::Remove),
            ("rm -r src/", Kind::Remove),
            ("rm -fR target", Kind::Remove),
            ("rm --recursive --force dist", Kind::Remove),
            ("rm *.log", Kind::Remove),
            ("/bin/rm -rf build", Kind::Remove),
            ("sudo rm -rf build", Kind::Remove),
            ("env FOO=1 rm -rf build", Kind::Remove),
            ("FOO=1 rm -rf build", Kind::Remove),
            ("find . -name '*.orig' -delete", Kind::Find),
            ("find src -type f -exec rm {} +", Kind::Find),
            ("echo > src/main.rs", Kind::Empty),
            (": > notes.md", Kind::Empty),
            ("cat a >| b", Kind::Empty),
            ("truncate -s 0 data.db", Kind::Empty),
            ("git reset --hard HEAD~3", Kind::GitDiscard),
            ("git checkout .", Kind::GitDiscard),
            ("git checkout -- src/lib.rs", Kind::GitDiscard),
            ("git checkout -f main", Kind::GitDiscard),
            ("git restore src/lib.rs", Kind::GitDiscard),
            ("git switch --discard-changes main", Kind::GitDiscard),
            ("git clean -fdx", Kind::GitClean),
            ("git -C sub clean -f", Kind::GitClean),
            ("git stash drop", Kind::GitRefs),
            ("git stash clear", Kind::GitRefs),
            ("git branch -D feature", Kind::GitRefs),
        ];
        for (command, kind) in cases {
            assert_eq!(kinds(command), vec![(*kind, false)], "{command}");
        }
    }

    #[test]
    fn harmless_commands_pass() {
        for command in [
            "rm notes.txt",
            "ls -la",
            "cargo test",
            "echo hi >> log.txt",
            "cargo build 2>&1 | tail",
            "cargo build > /dev/null 2>&1",
            "make &> /dev/null",
            "find . -name '*.rs'",
            "git status",
            "git checkout main",
            "git checkout -b feature",
            "git restore --staged src/lib.rs",
            "git stash",
            "git stash pop",
            "git branch -a",
            "git reset HEAD~1",
            "git clean -n",
            "echo 'rm -rf /' ",
            "grep -r 'git reset --hard' docs",
            "cat <<EOF > /dev/null\nrm -rf x\nEOF",
            "# rm -rf build",
        ] {
            assert_eq!(kinds(command), Vec::new(), "{command}");
        }
    }

    #[test]
    fn commands_inside_others_are_found() {
        assert_eq!(
            kinds("cargo build && rm -rf target"),
            vec![(Kind::Remove, false)]
        );
        assert_eq!(kinds("ls; rm -rf a || true"), vec![(Kind::Remove, false)]);
        assert_eq!(
            kinds("bash -lc 'rm -rf build'"),
            vec![(Kind::Remove, false)]
        );
        assert_eq!(
            kinds("sh -c \"git reset --hard\""),
            vec![(Kind::GitDiscard, false)]
        );
        assert_eq!(
            kinds("find . -name x | xargs rm -rf"),
            vec![(Kind::Remove, false)]
        );
        assert_eq!(kinds("eval 'rm -rf dist'"), vec![(Kind::Remove, false)]);
        assert_eq!(
            kinds("(cd sub && git clean -fdx)"),
            vec![(Kind::GitClean, false)]
        );
        assert_eq!(
            kinds("rm -rf a\nrm -rf b"),
            vec![(Kind::Remove, false), (Kind::Remove, false)]
        );
    }

    #[test]
    fn paths_are_read_through_quotes_home_and_cd() {
        let risks = classify(
            "cd src && rm -rf 'my dir' ../old \"$HOME/tmp\" ~/notes",
            Path::new("/w/api"),
            Path::new("/home/me"),
        );
        assert_eq!(risks.len(), 1);
        assert_eq!(
            risks[0].paths,
            vec![
                PathBuf::from("/w/api/src/my dir"),
                PathBuf::from("/w/api/old"),
                PathBuf::from("/home/me/tmp"),
                PathBuf::from("/home/me/notes"),
            ]
        );
        assert!(risks[0].outside);
    }

    #[test]
    fn a_command_aimed_outside_the_folder_says_so() {
        assert_eq!(kinds("rm -rf ../other"), vec![(Kind::Remove, true)]);
        assert_eq!(kinds("rm -rf /tmp/x"), vec![(Kind::Remove, true)]);
        assert_eq!(kinds("rm -rf ~"), vec![(Kind::Remove, true)]);
        assert_eq!(
            kinds("git -C /elsewhere reset --hard"),
            vec![(Kind::GitDiscard, true)]
        );
        assert_eq!(kinds("rm -rf ./build"), vec![(Kind::Remove, false)]);
        // A path kennel can't read is no claim either way.
        let risks = classify("rm -rf \"$OUT\"/*", Path::new("/w/api"), Path::new("/h"));
        assert_eq!(risks.len(), 1);
        assert!(risks[0].paths.is_empty() && !risks[0].outside);
    }

    #[test]
    fn rm_with_a_wildcard_names_its_folder() {
        let risks = classify("rm build/*.o", Path::new("/w/api"), Path::new("/h"));
        assert_eq!(risks[0].paths, vec![PathBuf::from("/w/api/build")]);
    }

    fn write(lines: &[Value]) -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.jsonl");
        let text: String = lines.iter().map(|l| format!("{l}\n")).collect();
        std::fs::write(&path, text).unwrap();
        (dir, path)
    }

    fn claude_call(id: &str, command: &str) -> Value {
        json!({"type": "assistant", "message": {"content": [
            {"type": "tool_use", "id": id, "name": "Bash", "input": {"command": command}}
        ]}})
    }

    fn claude_result(id: &str) -> Value {
        json!({"type": "user", "message": {"content": [
            {"type": "tool_result", "tool_use_id": id, "content": "ok"}
        ]}})
    }

    #[test]
    fn new_claude_commands_are_read_from_where_the_last_read_stopped() {
        let mut stamped = claude_call("b", "rm -rf build");
        stamped["timestamp"] = json!("2026-11-16T10:00:00.250Z");
        let (_dir, path) = write(&[claude_call("a", "ls"), claude_result("a"), stamped]);
        let (calls, at) = calls_since(Provider::Claude, &path, 0).unwrap();
        assert_eq!(
            calls,
            vec![
                Queued {
                    call: "a".into(),
                    command: "ls".into(),
                    ran: true,
                    at: None,
                },
                Queued {
                    call: "b".into(),
                    command: "rm -rf build".into(),
                    ran: false,
                    at: Some(1_794_823_200_250),
                },
            ]
        );
        assert_eq!(at, std::fs::metadata(&path).unwrap().len());
        // Nothing new, then a half-written line, which waits to be whole.
        assert_eq!(
            calls_since(Provider::Claude, &path, at).unwrap(),
            (Vec::new(), at)
        );
        let line = claude_call("c", "git clean -fdx").to_string();
        let mut file = std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .unwrap();
        std::io::Write::write_all(&mut file, &line.as_bytes()[..10]).unwrap();
        assert_eq!(
            calls_since(Provider::Claude, &path, at).unwrap(),
            (Vec::new(), at)
        );
        std::io::Write::write_all(&mut file, &line.as_bytes()[10..]).unwrap();
        std::io::Write::write_all(&mut file, b"\n").unwrap();
        let (calls, at) = calls_since(Provider::Claude, &path, at).unwrap();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].command, "git clean -fdx");
        // The result of a command an earlier read saw comes in a later one.
        let line = format!("{}\n", claude_result("b"));
        std::io::Write::write_all(&mut file, line.as_bytes()).unwrap();
        let read = read_since(Provider::Claude, &path, at).unwrap();
        assert_eq!(
            (read.calls, read.results),
            (Vec::new(), vec!["b".to_string()])
        );
    }

    #[test]
    fn codex_commands_are_read_from_its_calls() {
        let (_dir, path) = write(&[
            json!({"type": "response_item", "payload": {"type": "function_call",
                "name": "shell", "call_id": "c1",
                "arguments": json!({"command": ["bash", "-lc", "rm -rf dist"]}).to_string()}}),
            json!({"type": "response_item", "payload": {"type": "function_call_output",
                "call_id": "c1", "output": "ok"}}),
            json!({"type": "response_item", "payload": {"type": "function_call",
                "name": "exec_command", "call_id": "c2",
                "arguments": json!({"cmd": "git reset --hard"}).to_string()}}),
        ]);
        let (calls, _) = calls_since(Provider::Codex, &path, 0).unwrap();
        assert_eq!(
            calls,
            vec![
                Queued {
                    call: "c1".into(),
                    command: "rm -rf dist".into(),
                    ran: true,
                    at: None,
                },
                Queued {
                    call: "c2".into(),
                    command: "git reset --hard".into(),
                    ran: false,
                    at: None,
                },
            ]
        );
    }

    #[test]
    fn a_file_that_shrank_is_read_again_from_its_start() {
        let (_dir, path) = write(&[claude_call("a", "rm -rf a")]);
        let (calls, _) = calls_since(Provider::Claude, &path, 1_000_000).unwrap();
        assert_eq!(calls.len(), 1);
        assert!(calls_since(Provider::Claude, Path::new("/no/such/file"), 0).is_none());
    }
}
