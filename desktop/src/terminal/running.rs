//! What a shell tab with no name of its own is called while a command runs
//! in it ("bun run dev", "cargo test"): the command line of the program in
//! the foreground of its terminal (platform::process::foreground), read a
//! moment after output arrives and at most once a second while it keeps
//! coming, never while the tab is quiet. At the shell's prompt the tab goes
//! back to its usual name. A name you gave the tab always wins (Tab::name).

use std::time::{Duration, Instant};

// Output comes before the command it belongs to has the terminal: the echo
// of the enter that starts it, and the prompt a moment after one ends.
pub const READ_AFTER: Duration = Duration::from_millis(150);
// While output keeps coming (a dev server's log), reads are this far apart.
pub const READ_GAP: Duration = Duration::from_secs(1);
// The longest name kept, in characters; the sidebar cuts it shorter still.
const MOST_CHARS: usize = 40;

// Programs a script runs through when it is started by its own name: the
// kernel runs `#!/usr/bin/env node` as `node /usr/local/bin/tool`, which
// reads better as `tool`.
const INTERPRETERS: [&str; 13] = [
    "node", "nodejs", "python", "python2", "python3", "ruby", "perl", "php", "sh", "bash", "zsh",
    "dash", "fish",
];

// When the next read may run, after output at `now` with the last read at
// `last`: READ_AFTER from now, and never closer than READ_GAP to the last.
pub fn next_read(now: Instant, last: Option<Instant>) -> Instant {
    let soon = now + READ_AFTER;
    match last {
        Some(last) => soon.max(last + READ_GAP),
        None => soon,
    }
}

// The name a command line gives its tab, or None for one with nothing to
// show. The program goes by its file name (no folder, no `.exe`, no login
// shell's `-`), a script started through its interpreter by its own path
// goes by the script, other whole paths by their file name, and the line
// stops with an ellipsis before the word that would take it past
// MOST_CHARS (inside a first word that is longer by itself).
pub fn name(args: &[String]) -> Option<String> {
    let blank = |c: char| c.is_whitespace() || c.is_control();
    let mut args: Vec<&str> = args
        .iter()
        .map(|arg| arg.trim_matches(blank))
        .filter(|arg| !arg.is_empty())
        .collect();
    let mut program = file_name(args.first()?).trim_start_matches('-');
    program = strip_exe(program).unwrap_or(program);
    if INTERPRETERS.contains(&program)
        && let Some(&script) = args.get(1).filter(|arg| whole_path(arg))
    {
        program = file_name(script);
        args.remove(1);
    }
    args[0] = program;
    for arg in args.iter_mut().skip(1) {
        if whole_path(arg) {
            *arg = file_name(arg);
        }
    }
    // A line break inside an argument (`sh -c`) reads as a space.
    let words = args
        .into_iter()
        .flat_map(|arg| arg.split(blank))
        .filter(|w| !w.is_empty());
    let mut line = String::new();
    for word in words {
        let room = MOST_CHARS.saturating_sub(line.chars().count() + 1);
        if line.is_empty() && word.chars().count() > MOST_CHARS {
            let cut: String = word.chars().take(MOST_CHARS).collect();
            return Some(format!("{cut}…"));
        }
        if !line.is_empty() && word.chars().count() > room {
            line.push('…');
            return Some(line);
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(word);
    }
    (!line.is_empty()).then_some(line)
}

// A path from the root: `/usr/bin/x`, `C:\x` or `C:/x`, `\\host\share`.
fn whole_path(word: &str) -> bool {
    let bytes = word.as_bytes();
    let drive = bytes.len() > 2
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && matches!(bytes[2], b'\\' | b'/');
    (word.starts_with('/') && word.len() > 1) || word.starts_with("\\\\") || drive
}

fn file_name(word: &str) -> &str {
    let trimmed = word.trim_end_matches(['/', '\\']);
    match trimmed.rsplit(['/', '\\']).next() {
        Some(name) if !name.is_empty() => name,
        _ => word,
    }
}

fn strip_exe(name: &str) -> Option<&str> {
    let cut = name.len().checked_sub(4)?;
    let (stem, ext) = (name.get(..cut)?, name.get(cut..)?);
    (ext.eq_ignore_ascii_case(".exe") && !stem.is_empty()).then_some(stem)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(args: &[&str]) -> Option<String> {
        let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
        name(&args)
    }

    #[test]
    fn a_command_is_named_as_you_typed_it() {
        assert_eq!(
            named(&["bun", "run", "dev"]).as_deref(),
            Some("bun run dev")
        );
        assert_eq!(named(&["cargo", "test"]).as_deref(), Some("cargo test"));
        assert_eq!(named(&["nvim"]).as_deref(), Some("nvim"));
        // npm renames itself to this.
        assert_eq!(named(&["npm run dev"]).as_deref(), Some("npm run dev"));
    }

    #[test]
    fn a_program_goes_by_its_file_name() {
        assert_eq!(
            named(&["/opt/homebrew/bin/htop", "-d", "10"]).as_deref(),
            Some("htop -d 10")
        );
        assert_eq!(named(&["-zsh"]).as_deref(), Some("zsh"));
        assert_eq!(
            named(&[r"C:\Program Files\nodejs\node.exe", "server.js"]).as_deref(),
            Some("node server.js")
        );
        assert_eq!(
            named(&["CARGO.EXE", "build"]).as_deref(),
            Some("CARGO build")
        );
        // Only the extension goes, and only a whole one.
        assert_eq!(named(&[".exe"]).as_deref(), Some(".exe"));
    }

    #[test]
    fn a_script_started_by_its_name_goes_by_the_script() {
        assert_eq!(
            named(&["node", "/usr/local/bin/vite", "--port", "3000"]).as_deref(),
            Some("vite --port 3000")
        );
        assert_eq!(
            named(&["/usr/bin/python3", "/home/me/.local/bin/http-server"]).as_deref(),
            Some("http-server")
        );
        assert_eq!(
            named(&["bash", "/usr/local/bin/deploy.sh", "prod"]).as_deref(),
            Some("deploy.sh prod")
        );
        // Typed with a relative path, or with flags first, it stays as typed.
        assert_eq!(
            named(&["python3", "manage.py", "runserver"]).as_deref(),
            Some("python3 manage.py runserver")
        );
        assert_eq!(
            named(&["node", "--inspect", "/srv/app.js"]).as_deref(),
            Some("node --inspect app.js")
        );
        // Not an interpreter: the path is only an argument.
        assert_eq!(
            named(&["less", "/var/log/system.log"]).as_deref(),
            Some("less system.log")
        );
    }

    #[test]
    fn whole_paths_shorten_and_relative_ones_stay() {
        assert_eq!(
            named(&["nvim", "/Users/me/code/kennel/src/main.rs"]).as_deref(),
            Some("nvim main.rs")
        );
        assert_eq!(
            named(&["nvim", "src/main.rs"]).as_deref(),
            Some("nvim src/main.rs")
        );
        assert_eq!(named(&["ls", "/"]).as_deref(), Some("ls /"));
        assert_eq!(named(&["cd", "/tmp/"]).as_deref(), Some("cd tmp"));
        assert_eq!(
            named(&["code", r"\\server\share\notes.txt"]).as_deref(),
            Some("code notes.txt")
        );
    }

    #[test]
    fn a_long_line_stops_with_an_ellipsis() {
        let long = named(&[
            "cargo",
            "test",
            "--workspace",
            "--all-targets",
            "--features",
            "mac-test",
        ])
        .unwrap();
        assert_eq!(long, "cargo test --workspace --all-targets…");
        let word = "x".repeat(60);
        assert_eq!(named(&[&word]).unwrap().chars().count(), MOST_CHARS + 1);
        // Characters, not bytes.
        let wide = "日本".repeat(30);
        assert!(named(&["echo", &wide]).unwrap().ends_with('…'));
    }

    #[test]
    fn line_breaks_and_empty_words_go() {
        assert_eq!(
            named(&["sh", "-c", "sleep 5\nmake"]).as_deref(),
            Some("sh -c sleep 5 make")
        );
        assert_eq!(named(&["top", "", "  "]).as_deref(), Some("top"));
        assert_eq!(named(&[]), None);
        assert_eq!(named(&["", "\t"]), None);
    }

    #[test]
    fn reads_wait_for_the_command_and_space_out_under_steady_output() {
        let now = Instant::now();
        assert_eq!(next_read(now, None), now + READ_AFTER);
        // Read long ago: soon.
        assert_eq!(next_read(now, Some(now - READ_GAP * 5)), now + READ_AFTER);
        // Read just now: a second after that read.
        let last = now - Duration::from_millis(100);
        assert_eq!(next_read(now, Some(last)), last + READ_GAP);
    }
}
