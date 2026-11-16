// `kennel-desktop commits [FOLDER] [--dry-run]`: the uncommitted changes in
// FOLDER's checkout, split into one commit per claude or codex session that
// made them and one for the lines no session wrote (kennel::commits). The
// plan is printed first; the commits are made on the branch that is out only
// after you say yes, and nothing is pushed.

use std::io::{self, BufRead, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::SystemTime;

use kennel::commits::{self, Made, Plan, Problem};
use kennel::edits::{Cache, Progress};
use kennel::{launch, paths, platform as core, text};

use crate::why;

pub const ARG: &str = "commits";

pub const USAGE: &str = "\
usage: kennel-desktop commits [FOLDER] [--dry-run]

Splits the uncommitted changes in FOLDER's Git checkout (default: the current
folder) into one commit per claude or codex session that made them, each with
a message drafted from what you asked it, and one more for the lines no
session wrote. Which session made a change is read from the sessions on this
machine, as `why` does.

The plan is shown first, and the commits are made on the branch that is out
only when you answer yes. Nothing is pushed, no other branch changes, your
files are left as they are, and Git's commit hooks (pre-commit, commit-msg,
post-commit) don't run; the commits are signed when commit.gpgsign is set.
Each message names the session and holds the first line of what you asked
it, so both go wherever you push. New files no session wrote are left out.
When one change mixes lines from two authors, kennel says where and commits
nothing.

--dry-run  show the plan and stop";

#[derive(Debug, PartialEq)]
struct Ask {
    folder: Option<PathBuf>,
    dry_run: bool,
}

fn parse(args: impl IntoIterator<Item = String>) -> Result<Option<Ask>, String> {
    let mut ask = Ask {
        folder: None,
        dry_run: false,
    };
    for arg in args {
        match arg.as_str() {
            "-h" | "--help" => return Ok(None),
            "-n" | "--dry-run" => ask.dry_run = true,
            _ if arg.starts_with('-') => return Err(format!("unknown option {arg}")),
            _ if ask.folder.is_some() => return Err("one folder at a time".into()),
            _ => ask.folder = Some(PathBuf::from(arg)),
        }
    }
    Ok(Some(ask))
}

pub fn main(args: impl IntoIterator<Item = String>) -> ExitCode {
    let ask = match parse(args) {
        Ok(Some(ask)) => ask,
        Ok(None) => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        Err(err) => {
            eprintln!("kennel-desktop commits: {err}\n\n{USAGE}");
            return ExitCode::FAILURE;
        }
    };
    let home = launch::home();
    let here = std::env::current_dir().unwrap_or_else(|_| home.clone());
    let folder = match &ask.folder {
        Some(f) => paths::expand_home(&f.to_string_lossy(), &home),
        None => here.clone(),
    };
    let folder = if folder.is_relative() {
        here.join(folder)
    } else {
        folder
    };
    if !folder.is_dir() {
        eprintln!(
            "kennel-desktop commits: {} is not a folder",
            folder.display()
        );
        return ExitCode::FAILURE;
    }
    let folder = core::canonical(&folder);
    let roots = why::accounts(&home);
    let plan = match commits::plan(&roots, &folder, &Cache::default(), &Progress::default()) {
        Ok(plan) => plan,
        Err(problem) => {
            eprint!("{}", refused(&problem));
            return ExitCode::FAILURE;
        }
    };
    print!("{}", describe(&plan, &home, SystemTime::now()));
    if ask.dry_run {
        return ExitCode::SUCCESS;
    }
    let stdin = io::stdin();
    if !stdin.is_terminal() {
        eprintln!("kennel-desktop commits: answer in a terminal to make them, or pass --dry-run");
        return ExitCode::FAILURE;
    }
    print!("\n{} Nothing is pushed. [y/N] ", question(&plan));
    let _ = io::stdout().flush();
    if !confirmed(&mut stdin.lock()) {
        println!("Nothing was committed.");
        return ExitCode::SUCCESS;
    }
    match commits::commit(&plan, None) {
        Ok(made) if made.stale.is_some() => {
            eprintln!("{}", done(&plan, &made));
            ExitCode::FAILURE
        }
        Ok(made) => {
            println!("{}", done(&plan, &made));
            ExitCode::SUCCESS
        }
        Err(problem) => {
            eprint!("{}", refused(&problem));
            ExitCode::FAILURE
        }
    }
}

fn refused(problem: &Problem) -> String {
    let mut out = format!("kennel-desktop commits: {}\n", problem.message());
    if let Problem::Tangled(tangles) = problem {
        for t in tangles {
            let authors = t.authors.join(" and ");
            out.push_str(&format!("  {}:{}  {authors}\n", t.path, t.line));
        }
        out.push_str(
            "Commit those yourself first, or change them so each piece is one author's.\n",
        );
    }
    // Paths and session ids, as in describe().
    text::visible(&out).into_owned()
}

pub(crate) fn question(plan: &Plan) -> String {
    match plan.commits.len() {
        1 => format!("Make this commit on {}?", plan.branch),
        n => format!("Make these {n} commits on {}?", plan.branch),
    }
}

pub(crate) fn done(plan: &Plan, made: &Made) -> String {
    let n = made.commits.len();
    let what = if n == 1 { "commit" } else { "commits" };
    let Some(tip) = made.commits.last().map(|s| commits::short(s)) else {
        return "Git had nothing to record, so nothing was committed.".into();
    };
    let mut out = format!("Made {n} {what} on {}, now at {tip}.", plan.branch);
    let skipped = plan.commits.len().saturating_sub(n);
    if skipped > 0 {
        out.push_str(&format!(
            " {skipped} of the planned ones had nothing Git would record."
        ));
    }
    if let Some(warning) = made.stale_warning() {
        out.push(' ');
        out.push_str(&warning);
    }
    out
}

// "claude aaaa-0001, 2h ago" or "no session".
pub(crate) fn author(commit: &commits::Commit, now: SystemTime) -> String {
    match &commit.by {
        Some(by) => format!(
            "{} {}, {}",
            by.session.provider.label(),
            text::visible(&by.session.id),
            why::ago(by.at, now)
        ),
        None => "lines no session wrote".into(),
    }
}

pub(crate) fn subject(message: &str) -> &str {
    message.lines().next().unwrap_or("")
}

pub(crate) fn count(c: &commits::Count) -> String {
    match (c.added, c.removed) {
        (0, 0) => "whole file".into(),
        (a, 0) => format!("+{a}"),
        (0, r) => format!("-{r}"),
        (a, r) => format!("+{a} -{r}"),
    }
}

fn describe(plan: &Plan, home: &Path, now: SystemTime) -> String {
    let n = plan.commits.len();
    let mut out = format!(
        "{}, on {}: {n} {}\n",
        paths::tilde(&plan.top, home),
        plan.branch,
        if n == 1 { "commit" } else { "commits" }
    );
    for (i, c) in plan.commits.iter().enumerate() {
        out.push_str(&format!("\n{}. {}\n", i + 1, author(c, now)));
        out.push_str(&format!("   \"{}\"\n", subject(&c.message)));
        let width = c.files.iter().map(|f| f.path.len()).max().unwrap_or(0);
        for f in &c.files {
            out.push_str(&format!("   {:<width$}  {}\n", f.path, count(f)));
        }
    }
    if !plan.left_out.is_empty() {
        out.push_str("\nLeft as they are, new files no session wrote:\n");
        for path in &plan.left_out {
            out.push_str(&format!("   {path}\n"));
        }
    }
    // File and branch names can hold control characters too, which must
    // not reach the terminal as they are (text::visible).
    text::visible(&out).into_owned()
}

fn confirmed(input: &mut impl BufRead) -> bool {
    let mut line = String::new();
    if input.read_line(&mut line).is_err() {
        return false;
    }
    matches!(line.trim().to_lowercase().as_str(), "y" | "yes")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask(line: &str) -> Result<Option<Ask>, String> {
        parse(line.split_whitespace().map(String::from))
    }

    #[test]
    fn a_folder_and_dry_run_are_read() {
        let a = ask("~/api --dry-run").unwrap().unwrap();
        assert_eq!(a.folder, Some(PathBuf::from("~/api")));
        assert!(a.dry_run);
        assert_eq!(ask("").unwrap().unwrap().folder, None);
        assert!(ask("a b").is_err());
        assert!(ask("--force").is_err());
        assert!(ask("--help").unwrap().is_none());
    }

    #[test]
    fn an_author_shows_no_escape_sequence_from_a_session_id() {
        let session = kennel::sessions::Session {
            provider: kennel::provider::Provider::Claude,
            id: "aaaa\x1b]52;c;aGk=\x07".into(),
            cwd: PathBuf::new(),
            title: String::new(),
            modified: SystemTime::UNIX_EPOCH,
            config: PathBuf::new(),
            path: PathBuf::new(),
            headless: false,
            version: None,
        };
        let commit = commits::Commit {
            by: Some(commits::By { session, at: 0 }),
            message: String::new(),
            files: Vec::new(),
        };
        let shown = author(&commit, SystemTime::UNIX_EPOCH);
        assert!(!shown.chars().any(char::is_control), "{shown:?}");
        assert!(shown.contains("aaaa^[]52;c;aGk=^G"), "{shown}");
    }

    #[test]
    fn a_refusal_shows_no_escape_sequence_from_a_path_or_session_id() {
        let tangled = Problem::Tangled(vec![commits::Tangle {
            path: "src/\x1b]0;x\x07.rs".into(),
            line: 3,
            authors: vec!["claude \x1b]0;\x07ab".into()],
        }]);
        let shown = refused(&tangled);
        assert!(!shown.contains(['\x1b', '\x07']), "{shown:?}");
        assert!(
            shown.contains("src/^[]0;x^G.rs:3  claude ^[]0;^Gab\n"),
            "{shown}"
        );
        let shown = refused(&Problem::Changed("a\x1b[2Jb".into()));
        assert!(!shown.contains('\x1b'), "{shown:?}");
    }

    #[test]
    fn only_a_yes_makes_the_commits() {
        for (typed, yes) in [
            ("y\n", true),
            ("Yes\n", true),
            ("\n", false),
            ("n\n", false),
            ("", false),
            ("yep\n", false),
        ] {
            assert_eq!(confirmed(&mut typed.as_bytes()), yes, "{typed:?}");
        }
    }
}
