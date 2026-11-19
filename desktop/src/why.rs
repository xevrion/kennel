// `kennel-desktop why FILE[:LINE[-END]]`: which session wrote those lines,
// when, and what you had asked it, read from the Claude and Codex
// transcripts on this machine (kennel::edits). `--open` wakes that session
// in a tab, so you can ask the agent that wrote the code, with its memory;
// `--json` is the same for editors. `--was` says instead what sessions
// took out there that the file no longer has.

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use kennel::edits::{Cache, Confidence, Gone, Index, Span};
use kennel::launch::{self, Roots};
use kennel::text::{self, mask_secrets};
use kennel::{folders, paths, platform, state};
use serde_json::{Value, json};

use crate::doorbell::Resume;

pub const ARG: &str = "why";

// The first and last line asked about, from 1.
type Lines = (usize, usize);
// Characters of a prompt on one line of output.
const PROMPT: usize = 72;
// Lines of what was taken out shown under each, at most, and the
// characters of each.
const TAKEN: usize = 12;
const TAKEN_CHARS: usize = 120;

#[derive(Debug, PartialEq)]
struct Ask {
    file: PathBuf,
    // From 1, both ends counted.
    lines: Option<Lines>,
    open: bool,
    json: bool,
    was: bool,
}

pub enum Outcome {
    Done(ExitCode),
    // Start kennel, or ask the running one, to open this session.
    Open(Resume),
}

pub const USAGE: &str = "\
usage: kennel-desktop why FILE[:LINE[-END]] [--was] [--open] [--json]

Which claude or codex session wrote those lines of FILE (all of it without a
line), read from the sessions on this machine: the lines, the agent, when,
what you had asked it, how sure kennel is, and the session's id. Lines no
session kennel can see explains are a person's, or another tool's.

--was    what sessions took out at those lines (anywhere in FILE without a
         line) that it no longer has: the lines, where they were, the agent,
         when, what you had asked it and how sure kennel is
--open   open the session that wrote the first of those lines in a tab of
         the running kennel (or the tab that has it), or start kennel with it;
         none when several sessions wrote that text. With --was, the session
         that took out the newest of them
--json   the same as JSON, for editors";

// `exists` says whether a FILE as written names a file, which tells
// `src/a.rs:12:5` (a column after the line) from a file named `src/a.rs:12`.
fn parse(
    args: impl IntoIterator<Item = String>,
    exists: impl Fn(&str) -> bool,
) -> Result<Option<Ask>, String> {
    let (mut file, mut open, mut json, mut was) = (None, false, false, false);
    for arg in args {
        match arg.as_str() {
            "-h" | "--help" => return Ok(None),
            "--open" => open = true,
            "--json" => json = true,
            "--was" => was = true,
            _ if arg.starts_with('-') => return Err(format!("unknown option {arg}")),
            _ if file.is_some() => return Err("one file at a time".into()),
            _ => file = Some(arg),
        }
    }
    let file = file.ok_or("name a file: kennel-desktop why src/app.rs:42")?;
    let (file, lines) = split_place(&file, exists)?;
    Ok(Some(Ask {
        file: PathBuf::from(file),
        lines,
        open,
        json,
        was,
    }))
}

// `src/a.rs:12` or `src/a.rs:12-30`. A colon that is not followed by line
// numbers is part of the name.
fn split_lines(text: &str) -> Result<(&str, Option<Lines>), String> {
    let Some((file, range)) = text.rsplit_once(':') else {
        return Ok((text, None));
    };
    let number = |n: &str| n.parse::<usize>().ok().filter(|&n| n > 0);
    let lines = match range.split_once('-') {
        Some((a, b)) => number(a).zip(number(b)),
        None => number(range).map(|n| (n, n)),
    };
    match lines {
        Some((a, b)) if a > b => Err(format!("{range} ends before it starts")),
        Some(lines) => Ok((file, Some(lines))),
        None if range.chars().all(|c| c.is_ascii_digit() || c == '-') && !range.is_empty() => {
            Err(format!("{range} is not a line or a range of lines"))
        }
        None => Ok((text, None)),
    }
}

// split_lines, but when that doesn't name a file and the text ends in
// `:LINE:COLUMN`, as compilers print a place, the column is left out.
// `exists` says whether a file part, as written, names a file. The CLI and
// "Who wrote this?" both read a place this way.
pub(crate) fn split_place(
    text: &str,
    exists: impl Fn(&str) -> bool,
) -> Result<(&str, Option<Lines>), String> {
    let first = split_lines(text);
    if let Ok((file, _)) = first
        && exists(file)
    {
        return first;
    }
    let without_column = text.rsplit_once(':').and_then(|(place, column)| {
        column.parse::<usize>().ok()?;
        match split_lines(place) {
            Ok((file, Some(lines))) if exists(file) => Some((file, Some(lines))),
            _ => None,
        }
    });
    without_column.map_or(first, Ok)
}

// A FILE as written on the command line, as a path from `here`.
fn resolve(file: &str, home: &Path, here: Option<&Path>) -> PathBuf {
    let file = paths::expand_home(file, home);
    match here {
        Some(here) if file.is_relative() => here.join(file),
        _ => file,
    }
}

pub fn main(args: impl IntoIterator<Item = String>) -> Outcome {
    let home = launch::home();
    let here = std::env::current_dir().ok();
    let exists = |file: &str| resolve(file, &home, here.as_deref()).is_file();
    let ask = match parse(args, exists) {
        Ok(Some(ask)) => ask,
        Ok(None) => {
            println!("{USAGE}");
            return Outcome::Done(ExitCode::SUCCESS);
        }
        Err(err) => {
            eprintln!("kennel-desktop why: {err}\n\n{USAGE}");
            return Outcome::Done(ExitCode::FAILURE);
        }
    };
    let file = resolve(&ask.file.to_string_lossy(), &home, here.as_deref());
    if !file.is_file() {
        eprintln!("kennel-desktop why: {} is not a file", file.display());
        return Outcome::Done(ExitCode::FAILURE);
    }
    let file = platform::canonical(&file);
    let roots = accounts(&home);
    let cache = Cache::default();
    let index = Index::build(&roots, &file, &cache);
    // Read once: the answer is for these lines, whatever an agent writes to
    // the file meanwhile.
    let text = match std::fs::read(&file) {
        Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
        Err(err) => {
            eprintln!(
                "kennel-desktop why: could not read {}: {err}",
                file.display()
            );
            return Outcome::Done(ExitCode::FAILURE);
        }
    };
    let count = text.lines().count();
    if let Some((from, _)) = ask.lines
        && from > count
    {
        eprintln!("kennel-desktop why: {} has {count} lines", file.display());
        return Outcome::Done(ExitCode::FAILURE);
    }
    if ask.was {
        let gone = index.gone_in(&file, &text);
        return was(&index, &file, &home, &ask, gone, count);
    }
    let origins = index.origins_in(&file, &text);
    let spans = index.spans(&origins, ask.lines);
    if ask.json {
        println!("{}", as_json(&index, &file, ask.lines, &spans));
    } else {
        print(&index, &file, &home, &spans);
    }
    if !ask.open {
        return Outcome::Done(ExitCode::SUCCESS);
    }
    match wanted(&index, &spans) {
        Some(resume) => Outcome::Open(resume),
        None if spans.iter().any(|s| s.edit.is_some()) => {
            // Any span from a session kennel can't fully read says so, not
            // only the first.
            let unread = (spans.iter())
                .filter_map(|s| s.edit)
                .find_map(|i| index.unread_of(i));
            let why = match unread {
                Some(unread) => unread.message(),
                None => "several sessions wrote that text".to_string(),
            };
            eprintln!(
                "{why}, so kennel won't guess which to open. These edited {}, newest first:",
                paths::tilde(&file, &home)
            );
            for &seen in &index.touchers(&file) {
                let session = &index.sessions()[seen].session;
                eprintln!(
                    "  {:<6} {}  \"{}\"",
                    session.provider.label(),
                    text::visible(&session.id),
                    quoted(&session.title)
                );
            }
            Outcome::Done(ExitCode::FAILURE)
        }
        None => {
            eprintln!("{}", none_to_open(&spans));
            Outcome::Done(ExitCode::FAILURE)
        }
    }
}

// What `print` says of lines no session it can see is known to have
// written. A diff that ran out of time on a long file doesn't know, and
// saying a person wrote them would be wrong as often as right.
fn nobody(span: &Span) -> &'static str {
    if span.rough {
        "kennel couldn't tell"
    } else {
        "not from a session kennel can see"
    }
}

// What `--open` says when none of the lines asked about has a session, for
// the same reason as `nobody`.
fn none_to_open(spans: &[Span]) -> &'static str {
    if spans.iter().any(|s| s.rough) {
        "kennel couldn't tell which session wrote those lines, so it opens none"
    } else {
        "no session kennel can see wrote those lines, so there is none to open"
    }
}

fn print(index: &Index, file: &Path, home: &Path, spans: &[Span]) {
    let now = SystemTime::now();
    let width = spans.iter().map(|s| range(s).len()).max().unwrap_or(0);
    println!("{}", paths::tilde(file, home));
    print_unread(index, file);
    for span in spans {
        let lines = format!("{:>width$}", range(span));
        let Some(edit) = span.edit.map(|i| &index.edits()[i]) else {
            println!("  {lines}  {}", nobody(span));
            continue;
        };
        let session = &index.sessions()[edit.session].session;
        let when = ago(edit.at, now);
        let prompt = index
            .prompt(edit)
            .map(|p| format!("  \"{}\"", quoted(p)))
            .unwrap_or_default();
        println!(
            "  {lines}  {:<6} {:>8}  {:<7} {}{prompt}",
            session.provider.label(),
            when,
            span.confidence.label(),
            text::visible(&session.id),
        );
    }
}

// A prompt or a session title as `why` prints it: secrets masked, cut to
// fit, and any escape or other control character shown as `^[` and so on
// (text::visible), so text from a transcript can't write the clipboard or
// retitle the terminal it is printed in, as `log` does.
fn quoted(text: &str) -> String {
    text::fit(&text::visible(&mask_secrets(text)), PROMPT)
}

// The sessions kennel won't answer for, before the answer: what they wrote
// shows as unknown, and this says why.
fn print_unread(index: &Index, file: &Path) {
    for seen in index.unread_near(file) {
        let Some(unread) = &seen.unread else { continue };
        println!(
            "  note: {}, so what session {} did here shows as unknown ({})",
            unread.message(),
            seen.session.id,
            unread.detail()
        );
    }
}

// `--was`: what sessions took out at the lines asked about, newest first.
// `gone` is what edits took out of `file`, whose text has `count` lines.
fn was(
    index: &Index,
    file: &Path,
    home: &Path,
    ask: &Ask,
    gone: Vec<Gone>,
    count: usize,
) -> Outcome {
    let gone: Vec<Gone> = gone
        .into_iter()
        .filter(|g| ask.lines.is_none_or(|(from, to)| g.near(from, to)))
        .collect();
    if ask.json {
        println!("{}", gone_json(index, file, ask.lines, &gone));
    } else {
        print_gone(index, file, home, &gone, count);
    }
    if !ask.open {
        return Outcome::Done(ExitCode::SUCCESS);
    }
    // The newest that kennel is sure enough of to name its session, saying
    // so when newer ones came first.
    match gone
        .iter()
        .position(|g| g.confidence != Confidence::Unknown)
    {
        Some(n) => {
            if n > 0 {
                eprintln!(
                    "kennel isn't sure which session made the newest changes there, so it opens the newest one it is sure of"
                );
            }
            Outcome::Open(resume(index, gone[n].edit))
        }
        None if !gone.is_empty() => {
            eprintln!("kennel isn't sure which session took those lines out, so it opens none");
            Outcome::Done(ExitCode::FAILURE)
        }
        None => {
            eprintln!("no session kennel can see took lines out there, so there is none to open");
            Outcome::Done(ExitCode::FAILURE)
        }
    }
}

// "above 12", "at the end", or the lines put in their place: "12-13", or
// "12, 16-17" when others went in between them since.
fn gone_place(g: &Gone, lines: usize) -> String {
    if g.put.is_empty() {
        return match g.line > lines {
            true => "at the end".to_string(),
            false => format!("above {}", g.line),
        };
    }
    let mut runs: Vec<(usize, usize)> = Vec::new();
    for &n in &g.put {
        match runs.last_mut() {
            Some((_, last)) if *last + 1 == n => *last = n,
            _ => runs.push((n, n)),
        }
    }
    let runs: Vec<String> = (runs.iter())
        .map(|&(a, b)| match a == b {
            true => a.to_string(),
            false => format!("{a}-{b}"),
        })
        .collect();
    runs.join(", ")
}

fn print_gone(index: &Index, file: &Path, home: &Path, gone: &[Gone], lines: usize) {
    let now = SystemTime::now();
    println!("{}", paths::tilde(file, home));
    print_unread(index, file);
    if gone.is_empty() {
        println!("  nothing a session kennel can see took out there is missing now");
        return;
    }
    let width = (gone.iter())
        .map(|g| gone_place(g, lines).len())
        .max()
        .unwrap_or(0);
    for g in gone {
        let edit = &index.edits()[g.edit];
        let session = &index.sessions()[edit.session].session;
        let prompt = index
            .prompt(edit)
            .map(|p| format!("  \"{}\"", quoted(p)))
            .unwrap_or_default();
        // With lines put in their place, they were changed, not only
        // taken out.
        let verb = match g.put.is_empty() {
            true => "took out",
            false => "changed",
        };
        let taken = match g.lines.len() {
            1 => format!("{verb} 1 line"),
            n => format!("{verb} {n} lines"),
        };
        println!(
            "  {:>width$}  {:<6} {:>8}  {:<7} {}  {taken}{prompt}",
            gone_place(g, lines),
            session.provider.label(),
            ago(edit.at, now),
            g.confidence.label(),
            text::visible(&session.id),
        );
        // A line of code is from a transcript too (see `quoted`).
        for line in g.lines.iter().take(TAKEN) {
            println!(
                "  {:width$}  - {}",
                "",
                text::fit(&text::visible(&mask_line(line)), TAKEN_CHARS)
            );
        }
        if g.lines.len() > TAKEN {
            println!("  {:width$}  … {} more", "", g.lines.len() - TAKEN);
        }
    }
}

fn gone_json(index: &Index, file: &Path, lines: Option<Lines>, gone: &[Gone]) -> Value {
    let removed: Vec<Value> = gone
        .iter()
        .map(|g| {
            let edit = &index.edits()[g.edit];
            let session = &index.sessions()[edit.session].session;
            json!({
                "line": g.line,
                "replaced_by": g.put,
                "confidence": g.confidence.label(),
                "text": g.lines.iter().map(|l| mask_line(l)).collect::<Vec<_>>(),
                "agent": session.provider.label(),
                "session": session.id,
                "title": mask_secrets(&session.title),
                "cwd": session.cwd,
                "at": iso(edit.at),
                "prompt": index.prompt(edit).map(mask_secrets),
            })
        })
        .collect();
    json!({
        "file": file,
        "lines": lines.map(|(a, b)| [a, b]),
        "sessions": index.sessions().len(),
        "edits": index.edits().len(),
        "unread": unread_json(index, file),
        "removed": removed,
    })
}

// A line of code taken out, with anything in it that looks like a key, a
// token or a password masked, as in a prompt, and its indent kept.
fn mask_line(line: &str) -> String {
    let body = line.trim_start();
    let indent = &line[..line.len() - body.len()];
    format!("{indent}{}", mask_secrets(body))
}

// The same for --json.
fn unread_json(index: &Index, file: &Path) -> Value {
    let sessions: Vec<Value> = index
        .unread_near(file)
        .into_iter()
        .filter_map(|seen| {
            let unread = seen.unread.as_ref()?;
            Some(json!({
                "agent": seen.session.provider.label(),
                "session": seen.session.id,
                "version": unread.version,
                "message": unread.message(),
                "detail": unread.detail(),
            }))
        })
        .collect();
    json!(sessions)
}

fn as_json(index: &Index, file: &Path, lines: Option<Lines>, spans: &[Span]) -> Value {
    let spans: Vec<Value> = spans
        .iter()
        .map(|span| {
            let mut out = json!({
                "start": span.start,
                "end": span.end,
                "confidence": span.confidence.label(),
                // Placed by a diff that ran out of time: with a session, at
                // most likely; with none, kennel couldn't tell who wrote them.
                "rough": span.rough,
            });
            if let Some(edit) = span.edit.map(|i| &index.edits()[i]) {
                let session = &index.sessions()[edit.session].session;
                out["agent"] = json!(session.provider.label());
                out["session"] = json!(session.id);
                // Often the first prompt, so masked the same way.
                out["title"] = json!(mask_secrets(&session.title));
                out["cwd"] = json!(session.cwd);
                out["at"] = json!(iso(edit.at));
                out["prompt"] = json!(index.prompt(edit).map(mask_secrets));
            }
            out
        })
        .collect();
    json!({
        "file": file,
        "lines": lines.map(|(a, b)| [a, b]),
        "sessions": index.sessions().len(),
        "edits": index.edits().len(),
        "unread": unread_json(index, file),
        "spans": spans,
    })
}

// The session to open: the one that wrote the first line asked about, or
// else the latest one to write any of them.
fn wanted(index: &Index, spans: &[Span]) -> Option<Resume> {
    Some(resume(index, pick(spans)?))
}

// The account kennel's own environment names, and any second account a
// workspace or folder in kennel points to, read from its tabs.json without
// changing it.
pub(crate) fn accounts(home: &Path) -> Vec<Roots> {
    accounts_in(&state::dir(), home)
}

pub(crate) fn accounts_in(dir: &Path, home: &Path) -> Vec<Roots> {
    let state = state::peek(dir);
    let tabs: Vec<_> = state.tabs.iter().collect();
    let book = crate::prefs::peek(dir).book();
    folders::accounts(&book, &state.folders, &state.workspaces, &tabs, home)
}

// The session that made edit `edit`, as the doorbell opens it.
pub(crate) fn resume(index: &Index, edit: usize) -> Resume {
    let session = &index.sessions()[index.edits()[edit].session].session;
    Resume {
        provider: session.provider,
        id: session.id.clone(),
        title: session.title.clone(),
        config: session.config.clone(),
        dir: session.cwd.clone(),
    }
}

// Whether kennel is sure enough of an answer to name the session to someone
// who did not ask for the details: what an editor shows says "unknown"
// below this, since a wrong answer is worse than none.
pub(crate) fn sure(confidence: Confidence) -> bool {
    matches!(confidence, Confidence::Exact | Confidence::Likely)
}

// "just now", "5m ago", "2d ago".
pub(crate) fn ago(ms: i64, now: SystemTime) -> String {
    match text::age(time(ms), now).as_str() {
        "now" => "just now".to_string(),
        age => format!("{age} ago"),
    }
}

// The edit that `wanted` opens the session of. Never the one kennel shows
// for text several sessions wrote (unknown): that is only the newest of
// them, a guess, as "Who wrote this?" says too (ui/who_wrote.rs).
fn pick(spans: &[Span]) -> Option<usize> {
    let sure = |s: &&Span| s.confidence != Confidence::Unknown;
    match spans.first() {
        Some(first) if first.edit.is_some() => Some(first).filter(sure)?.edit,
        _ => spans.iter().filter(sure).filter_map(|s| s.edit).max(),
    }
}

fn range(span: &Span) -> String {
    if span.start == span.end {
        span.start.to_string()
    } else {
        format!("{}-{}", span.start, span.end)
    }
}

pub(crate) fn time(ms: i64) -> SystemTime {
    UNIX_EPOCH + Duration::from_millis(ms.max(0) as u64)
}

pub(crate) fn iso(ms: i64) -> String {
    let secs = ms.div_euclid(1000);
    let (y, m, d) = text::civil_from_days(secs.div_euclid(86_400));
    let s = secs.rem_euclid(86_400);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.{:03}Z",
        s / 3600,
        s / 60 % 60,
        s % 60,
        ms.rem_euclid(1000)
    )
}

#[cfg(test)]
mod tests {
    use std::fs;

    use kennel::sessions;

    use super::*;

    // A Claude transcript in a fake home that writes `file` whole as `v1`,
    // then again as `v2`, with the file before it as Claude logs it.
    fn written_twice(home: &Path, file: &Path, v1: &str, v2: &str) {
        let cwd = file.parent().unwrap();
        let tool = |id: &str, at: &str, content: &str| {
            json!({"type": "assistant", "timestamp": at, "cwd": cwd,
                "message": {"role": "assistant", "content": [{"type": "tool_use", "id": id,
                "name": "Write", "input": {"file_path": file, "content": content}}]}})
        };
        let done = |id: &str, at: &str, outcome: Value| {
            json!({"type": "user", "timestamp": at, "message": {"role": "user",
                "content": [{"type": "tool_result", "tool_use_id": id, "content": "ok"}]},
                "toolUseResult": outcome})
        };
        let ask = |at: &str, text: &str| {
            json!({"type": "user", "timestamp": at, "cwd": cwd,
                "message": {"role": "user", "content": text}})
        };
        let lines = [
            ask("2026-09-21T14:13:01.000Z", "write it"),
            tool("w1", "2026-09-21T14:13:02.000Z", v1),
            done(
                "w1",
                "2026-09-21T14:13:03.000Z",
                json!({"type": "create", "filePath": file, "content": v1,
                    "structuredPatch": [], "originalFile": null}),
            ),
            ask("2026-09-21T14:13:04.000Z", "rename two"),
            tool("w2", "2026-09-21T14:13:05.000Z", v2),
            done(
                "w2",
                "2026-09-21T14:13:06.000Z",
                json!({"type": "update", "filePath": file, "content": v2,
                    "structuredPatch": [], "originalFile": v1}),
            ),
        ];
        let path = (home.join(".claude/projects"))
            .join(sessions::project_name(cwd))
            .join("aaaa-0001.jsonl");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let text: Vec<String> = lines.iter().map(Value::to_string).collect();
        fs::write(path, text.join("\n") + "\n").unwrap();
    }

    #[test]
    fn the_json_names_the_lines_put_in_their_place_replaced_by() {
        let home = tempfile::tempdir().unwrap();
        let app = home.path().join("app");
        fs::create_dir_all(&app).unwrap();
        let app = kennel::platform::canonical(&app);
        let file = app.join("a.py");
        let (v1, v2) = ("one()\ntwo()\nthree()\n", "one()\nTWO()\nthree()\n");
        written_twice(home.path(), &file, v1, v2);
        fs::write(&file, v2).unwrap();
        let roots = vec![Roots::home(home.path())];
        let index = Index::build(&roots, &file, &Cache::default());
        let gone = index.gone(&file).unwrap();
        let removed = &gone_json(&index, &file, None, &gone)["removed"];
        assert_eq!(removed.as_array().map(Vec::len), Some(1), "{removed}");
        assert_eq!(removed[0]["replaced_by"], json!([2]));
        assert_eq!(removed[0]["line"], json!(2));
        assert_eq!(removed[0]["text"], json!(["two()"]));
        assert!(removed[0].get("put_in").is_none());
    }

    fn ask(line: &str) -> Result<Option<Ask>, String> {
        parse(line.split_whitespace().map(String::from), |file| {
            ["src/app.rs", "notes:draft.md"].contains(&file)
        })
    }

    // OSC 52 writes the clipboard, OSC 0 retitles the window, and \x9b is
    // the one-byte CSI.
    #[test]
    fn prompts_and_titles_print_with_no_escapes_left() {
        let prompt = "fix it\x1b]52;c;cm0gLXJmIH4=\x07 then \x1b]0;owned\x07 and \u{9b}2J";
        let shown = quoted(prompt);
        assert!(!shown.chars().any(char::is_control), "{shown:?}");
        assert_eq!(
            shown,
            r"fix it^[]52;c;cm0gLXJmIH4=^G then ^[]0;owned^G and \x9b2J"
        );
    }

    #[test]
    fn where_lines_were_taken_out_reads_plainly() {
        let gone = |line, put: &[usize]| Gone {
            edit: 0,
            lines: vec!["x".into()],
            put: put.to_vec(),
            line,
            confidence: Confidence::Exact,
        };
        assert_eq!(gone_place(&gone(4, &[]), 10), "above 4");
        assert_eq!(gone_place(&gone(11, &[]), 10), "at the end");
        assert_eq!(gone_place(&gone(4, &[4]), 10), "4");
        assert_eq!(gone_place(&gone(4, &[4, 5, 6]), 10), "4-6");
        assert_eq!(gone_place(&gone(2, &[2, 6, 7]), 10), "2, 6-7");
    }

    #[test]
    fn files_and_line_ranges_are_read() {
        let a = ask("src/app.rs:12-30 --open").unwrap().unwrap();
        assert_eq!(a.file, PathBuf::from("src/app.rs"));
        assert_eq!(a.lines, Some((12, 30)));
        assert!(a.open && !a.json && !a.was);
        let b = ask("--json src/app.rs:7").unwrap().unwrap();
        assert_eq!((b.lines, b.json), (Some((7, 7)), true));
        let c = ask("--was src/app.rs:7 --json").unwrap().unwrap();
        assert_eq!((c.lines, c.was, c.json), (Some((7, 7)), true, true));
        assert_eq!(
            ask("notes:draft.md").unwrap().unwrap().file,
            PathBuf::from("notes:draft.md")
        );
        assert_eq!(ask("src/app.rs").unwrap().unwrap().lines, None);
        assert!(ask("src/app.rs:30-12").is_err());
        assert!(ask("src/app.rs:0").is_err());
        assert!(ask("a b").is_err());
        assert!(ask("--vim a").is_err());
        assert!(ask("").is_err());
        assert!(ask("-h").unwrap().is_none());
    }

    // As compilers print it, with the column after the line.
    #[test]
    fn a_column_after_the_line_is_left_out() {
        let a = ask("src/app.rs:12:5").unwrap().unwrap();
        assert_eq!(
            (a.file, a.lines),
            (PathBuf::from("src/app.rs"), Some((12, 12)))
        );
        let b = ask("src/app.rs:12-30").unwrap().unwrap();
        assert_eq!(
            (b.file, b.lines),
            (PathBuf::from("src/app.rs"), Some((12, 30)))
        );
    }

    #[test]
    fn open_never_wakes_a_session_that_is_only_a_guess() {
        let span = |edit, confidence| Span {
            start: 1,
            end: 1,
            edit,
            confidence,
            rough: false,
        };
        let (exact, likely, unknown) = (Confidence::Exact, Confidence::Likely, Confidence::Unknown);
        assert_eq!(
            pick(&[span(Some(3), exact), span(Some(7), likely)]),
            Some(3)
        );
        // The first line asked about is one of several sessions' text.
        assert_eq!(pick(&[span(Some(7), unknown), span(Some(3), exact)]), None);
        // Nobody's, so the latest sure one among the rest.
        let rest = [
            span(None, unknown),
            span(Some(9), unknown),
            span(Some(4), likely),
        ];
        assert_eq!(pick(&rest), Some(4));
        assert_eq!(pick(&[span(None, unknown), span(Some(9), unknown)]), None);
        assert_eq!(pick(&[]), None);
    }

    #[test]
    fn lines_a_diff_out_of_time_couldnt_place_are_not_called_a_persons() {
        let span = |rough| Span {
            start: 1,
            end: 1,
            edit: None,
            confidence: Confidence::Unknown,
            rough,
        };
        assert_eq!(nobody(&span(true)), "kennel couldn't tell");
        assert_eq!(nobody(&span(false)), "not from a session kennel can see");
        assert_eq!(
            none_to_open(&[span(false), span(true)]),
            "kennel couldn't tell which session wrote those lines, so it opens none"
        );
        assert_eq!(
            none_to_open(&[span(false)]),
            "no session kennel can see wrote those lines, so there is none to open"
        );
    }

    #[test]
    fn times_print_as_utc() {
        assert_eq!(iso(0), "1970-01-01T00:00:00.000Z");
        assert_eq!(iso(1_790_000_000_123), "2026-09-21T14:13:20.123Z");
    }
}
