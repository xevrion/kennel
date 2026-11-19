//! What is left uncommitted in a folder: lines added and removed and the
//! files they are in, against HEAD, with files git doesn't track yet
//! counted whole. The sidebar shows it on an agent tab's row, so you see
//! what an agent left behind. Runs git, so never on the UI thread, and gives
//! up after a time limit rather than make a huge repository wait.

use std::fs::{self, OpenOptions};
use std::io::Read;
use std::path::Path;
use std::process::{Child, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use crate::git::{self, Checkout};
use crate::platform;

// An untracked file bigger than this is counted as a file, with no lines,
// the way git counts a binary one.
const READ_AT_MOST: u64 = 1 << 20;

// One changed file, its path relative to the folder asked about. Lines are
// None for a binary file, as `git diff --numstat` says "-".
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Changed {
    pub path: String,
    pub added: Option<u64>,
    pub removed: Option<u64>,
    // Not tracked by git yet.
    pub new: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Count {
    Clean,
    // Sorted by path.
    Changed(Vec<Changed>),
    // git took longer than the limit: a huge repository, or a slow disk.
    // Nothing is known, so it is neither clean nor dirty.
    Uncounted,
}

impl Count {
    pub fn added(&self) -> u64 {
        self.files().iter().filter_map(|c| c.added).sum()
    }

    pub fn removed(&self) -> u64 {
        self.files().iter().filter_map(|c| c.removed).sum()
    }

    pub fn files(&self) -> &[Changed] {
        match self {
            Count::Changed(files) => files,
            Count::Clean | Count::Uncounted => &[],
        }
    }

    pub fn dirty(&self) -> bool {
        matches!(self, Count::Changed(_))
    }

    // "+120 −30, 4 files", leaving out a side that is nothing; "2 files"
    // when only binary or empty files changed; "Not counted" when git took
    // too long. None while clean.
    pub fn label(&self) -> Option<String> {
        let files = match self {
            Count::Clean => return None,
            Count::Uncounted => return Some("Not counted".into()),
            Count::Changed(files) => files.len(),
        };
        let lines: Vec<String> = [("+", self.added()), ("\u{2212}", self.removed())]
            .into_iter()
            .filter(|(_, n)| *n > 0)
            .map(|(sign, n)| format!("{sign}{n}"))
            .collect();
        let files = match files {
            1 => "1 file".to_string(),
            n => format!("{n} files"),
        };
        Some(match lines.is_empty() {
            true => files,
            false => format!("{}, {files}", lines.join(" ")),
        })
    }
}

// The uncommitted changes in `dir` and below, or None when it is in no git
// checkout or git can't say (not installed, a broken repository). Two git
// calls, the diff and the untracked files, both inside `limit`.
pub fn count(dir: &Path, limit: Duration) -> Option<Count> {
    // Only stats, so a folder outside git costs no process.
    Checkout::find(dir)?;
    let until = Instant::now() + limit;
    let diff = |args: &[&str]| {
        let mut all = vec![
            "-c",
            "core.quotepath=off",
            "diff",
            "--numstat",
            "-z",
            "--no-renames",
            "--no-ext-diff",
            "--no-textconv",
            "--no-color",
            "--relative",
            // As in commits.rs: what changed inside a submodule is its own.
            "--ignore-submodules=dirty",
        ];
        all.extend_from_slice(args);
        run(dir, &all, until)
    };
    let tracked = match diff(&["HEAD", "--"])? {
        Ran::Out(out) => out,
        Ran::Late => return Some(Count::Uncounted),
        // No commit yet: what is staged is all there is to compare.
        Ran::Failed => match diff(&["--cached", "--"])? {
            Ran::Out(out) => out,
            Ran::Late => return Some(Count::Uncounted),
            Ran::Failed => return None,
        },
    };
    let mut files = numstat(&tracked);
    let untracked = match run(
        dir,
        &[
            "-c",
            "core.quotepath=off",
            "ls-files",
            "--others",
            "--exclude-standard",
            "-z",
        ],
        until,
    )? {
        Ran::Out(out) => out,
        Ran::Late => return Some(Count::Uncounted),
        Ran::Failed => return None,
    };
    for path in untracked.split(|&b| b == 0).filter(|p| !p.is_empty()) {
        if Instant::now() >= until {
            return Some(Count::Uncounted);
        }
        let path = String::from_utf8_lossy(path).into_owned();
        let Some(lines) = lines_in(&dir.join(&path)) else {
            continue;
        };
        files.push(Changed {
            path,
            added: lines,
            removed: lines.map(|_| 0),
            new: true,
        });
    }
    if files.is_empty() {
        return Some(Count::Clean);
    }
    files.sort_by(|a, b| a.path.cmp(&b.path));
    Some(Count::Changed(files))
}

// `diff --numstat -z`: "ADDED\tREMOVED\tPATH" and a NUL for each file,
// "-" for both counts of a binary one.
fn numstat(out: &[u8]) -> Vec<Changed> {
    out.split(|&b| b == 0)
        .filter_map(|entry| {
            let text = String::from_utf8_lossy(entry);
            let mut parts = text.splitn(3, '\t');
            let (added, removed, path) = (parts.next()?, parts.next()?, parts.next()?);
            (!path.is_empty()).then(|| Changed {
                path: path.to_string(),
                added: added.parse().ok(),
                removed: removed.parse().ok(),
                new: false,
            })
        })
        .collect()
}

// The lines of a new file as git would count them: Some(None) when binary
// (a NUL in what was read) or too big to read, and a last line without a
// newline counts. A link is never followed: git counts it as its target's
// name, one line, and what it points at may be outside the folder, or a
// pipe that would block the read for good. None for what git can't commit
// (a pipe, a socket, a device) and for a folder, which `ls-files` names
// only for a repository nested inside.
fn lines_in(path: &Path) -> Option<Option<u64>> {
    let meta = fs::symlink_metadata(path).ok()?;
    if meta.file_type().is_symlink() {
        return Some(Some(1));
    }
    if !meta.is_file() {
        return None;
    }
    // Swapped for a pipe since the look above, the open still returns at
    // once, and the check after it leaves the pipe unread.
    let mut options = OpenOptions::new();
    options.read(true);
    platform::never_wait(&mut options);
    let Ok(file) = options.open(path) else {
        return Some(None);
    };
    match file.metadata() {
        Ok(meta) if meta.is_file() && meta.len() <= READ_AT_MOST => {}
        Ok(meta) if !meta.is_file() => return None,
        _ => return Some(None),
    }
    let mut bytes = Vec::new();
    if file.take(READ_AT_MOST).read_to_end(&mut bytes).is_err() || bytes.contains(&0) {
        return Some(None);
    }
    let newlines = bytes.iter().filter(|&&b| b == b'\n').count() as u64;
    let unended = bytes.last().is_some_and(|&b| b != b'\n');
    Some(Some(newlines + u64::from(unended)))
}

enum Ran {
    Out(Vec<u8>),
    Failed,
    Late,
}

// git's output, read on a thread of its own so a full pipe never holds git
// up, and git killed once `until` passes. None when git can't start.
fn run(dir: &Path, args: &[&str], until: Instant) -> Option<Ran> {
    let mut cmd = git::git(dir);
    cmd.args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        // Reading takes no lock, so an agent's own git never waits on it.
        .env("GIT_OPTIONAL_LOCKS", "0");
    let mut child = cmd.spawn().ok()?;
    let mut stdout = child.stdout.take()?;
    let (send, got) = mpsc::channel();
    std::thread::spawn(move || {
        let mut out = Vec::new();
        let read = stdout.read_to_end(&mut out).map(|_| out);
        let _ = send.send(read);
    });
    let left = until.saturating_duration_since(Instant::now());
    match got.recv_timeout(left) {
        Ok(Ok(out)) => Some(match wait(&mut child, until)? {
            true => Ran::Out(out),
            false => Ran::Failed,
        }),
        Ok(Err(_)) => {
            let _ = wait(&mut child, until);
            Some(Ran::Failed)
        }
        Err(_) => {
            stop(&mut child);
            Some(Ran::Late)
        }
    }
}

// Whether git exited well, once its output is all read. The wait is short
// by then; a git that hangs anyway is killed at `until`.
fn wait(child: &mut Child, until: Instant) -> Option<bool> {
    loop {
        if let Some(status) = child.try_wait().ok()? {
            return Some(status.success());
        }
        if Instant::now() >= until {
            stop(child);
            return Some(false);
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn stop(child: &mut Child) {
    let _ = child.kill();
    let _ = child.wait();
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::process::Command;

    const LIMIT: Duration = Duration::from_secs(10);

    fn git(dir: &Path, args: &[&str]) {
        let ok = Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(["-c", "user.name=t", "-c", "user.email=t@t", "-c"])
            .arg("commit.gpgsign=false")
            .args(args)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .unwrap()
            .success();
        assert!(ok, "git {args:?}");
    }

    fn repo() -> (tempfile::TempDir, PathBuf) {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("repo");
        fs::create_dir(&dir).unwrap();
        git(&dir, &["init", "-q"]);
        (tmp, dir)
    }

    fn committed(dir: &Path, files: &[(&str, &str)]) {
        for (name, text) in files {
            let path = dir.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
        git(dir, &["add", "-A"]);
        git(dir, &["commit", "-q", "-m", "x"]);
    }

    #[test]
    fn a_folder_outside_git_has_no_count() {
        let tmp = tempfile::tempdir().unwrap();
        assert_eq!(count(tmp.path(), LIMIT), None);
    }

    #[test]
    fn a_clean_checkout_is_clean() {
        let (_tmp, dir) = repo();
        committed(&dir, &[("a.txt", "one\ntwo\n")]);
        let count = count(&dir, LIMIT).unwrap();
        assert_eq!(count, Count::Clean);
        assert_eq!(count.label(), None);
        assert!(!count.dirty());
    }

    #[test]
    fn edits_staged_and_not_and_new_files_all_count() {
        let (_tmp, dir) = repo();
        committed(
            &dir,
            &[
                ("a.txt", "one\ntwo\nthree\n"),
                ("b.txt", "x\n"),
                ("gone.txt", "1\n2\n"),
            ],
        );
        fs::write(dir.join("a.txt"), "one\n2\nthree\nfour\n").unwrap();
        fs::write(dir.join("b.txt"), "x\ny\n").unwrap();
        git(&dir, &["add", "b.txt"]);
        fs::remove_file(dir.join("gone.txt")).unwrap();
        // Three lines, the last without its newline.
        fs::write(dir.join("new.txt"), "a\nb\nc").unwrap();
        fs::write(dir.join(".gitignore"), "ignored.txt\n").unwrap();
        fs::write(dir.join("ignored.txt"), "never\ncounted\n").unwrap();
        let count = count(&dir, LIMIT).unwrap();
        let paths: Vec<&str> = count.files().iter().map(|c| c.path.as_str()).collect();
        assert_eq!(
            paths,
            [".gitignore", "a.txt", "b.txt", "gone.txt", "new.txt"]
        );
        // a: +2 -1, b: +1, gone: -2, new: +3, .gitignore: +1.
        assert_eq!((count.added(), count.removed()), (7, 3));
        assert_eq!(count.label().unwrap(), "+7 \u{2212}3, 5 files");
        let new = count.files().iter().find(|c| c.path == "new.txt").unwrap();
        assert!(new.new);
        assert_eq!((new.added, new.removed), (Some(3), Some(0)));
    }

    #[test]
    fn a_tab_in_a_subfolder_counts_only_what_is_under_it() {
        let (_tmp, dir) = repo();
        committed(&dir, &[("top.txt", "a\n"), ("sub/in.txt", "a\n")]);
        fs::write(dir.join("top.txt"), "b\n").unwrap();
        fs::write(dir.join("sub/in.txt"), "a\nb\n").unwrap();
        fs::write(dir.join("sub/new.txt"), "n\n").unwrap();
        fs::write(dir.join("loose.txt"), "n\n").unwrap();
        let count = count(&dir.join("sub"), LIMIT).unwrap();
        let paths: Vec<&str> = count.files().iter().map(|c| c.path.as_str()).collect();
        assert_eq!(paths, ["in.txt", "new.txt"]);
        assert_eq!(count.label().unwrap(), "+2, 2 files");
    }

    #[test]
    fn binary_files_count_as_files_without_lines() {
        let (_tmp, dir) = repo();
        committed(&dir, &[("a.txt", "a\n")]);
        fs::write(dir.join("img.bin"), [0u8, 1, 2, 0]).unwrap();
        let count = count(&dir, LIMIT).unwrap();
        assert_eq!(count.label().unwrap(), "1 file");
        assert_eq!(count.files()[0].added, None);
    }

    #[test]
    fn paths_with_spaces_and_unicode_come_through_whole() {
        let (_tmp, dir) = repo();
        committed(&dir, &[("my file é.txt", "a\n")]);
        fs::write(dir.join("my file é.txt"), "a\nb\n").unwrap();
        fs::write(dir.join("ñew one.txt"), "x\n").unwrap();
        let count = count(&dir, LIMIT).unwrap();
        let paths: Vec<&str> = count.files().iter().map(|c| c.path.as_str()).collect();
        assert_eq!(paths, ["my file é.txt", "ñew one.txt"]);
    }

    #[test]
    fn a_repository_with_no_commit_yet_counts_what_it_has() {
        let (_tmp, dir) = repo();
        fs::write(dir.join("staged.txt"), "a\nb\n").unwrap();
        git(&dir, &["add", "staged.txt"]);
        fs::write(dir.join("loose.txt"), "c\n").unwrap();
        let count = count(&dir, LIMIT).unwrap();
        assert_eq!(count.label().unwrap(), "+3, 2 files");
    }

    #[test]
    fn a_limit_too_short_says_not_counted_instead_of_waiting() {
        let (_tmp, dir) = repo();
        committed(&dir, &[("a.txt", "a\n")]);
        fs::write(dir.join("a.txt"), "b\n").unwrap();
        let count = count(&dir, Duration::ZERO).unwrap();
        assert_eq!(count, Count::Uncounted);
        // Not known to be dirty, so no dot; the row says it wasn't counted.
        assert!(!count.dirty());
        assert_eq!(count.label().unwrap(), "Not counted");
    }

    // A link counts as git counts it, its target's name on one line, never
    // what it points at: not a big file outside the folder, and not a pipe,
    // whose open would block the read and every row's count after it.
    #[test]
    fn new_links_count_one_line_and_are_never_followed() {
        let (tmp, dir) = repo();
        committed(&dir, &[("a.txt", "a\n")]);
        let big = tmp.path().join("big.txt");
        fs::write(&big, "line\n".repeat(500)).unwrap();
        // Windows makes links only in developer mode or as an administrator.
        if platform::make_link(&big, &dir.join("to-big")).is_err() {
            return;
        }
        let pipe = tmp.path().join("pipe");
        let piped = Command::new("mkfifo").arg(&pipe).status();
        let has_pipe = piped.is_ok_and(|s| s.success());
        if has_pipe {
            platform::make_link(&pipe, &dir.join("to-pipe")).unwrap();
        }
        let (done, read) = mpsc::channel();
        let at = dir.clone();
        std::thread::spawn(move || done.send(count(&at, LIMIT)).unwrap());
        let count = read
            .recv_timeout(Duration::from_secs(20))
            .expect("the count blocked on a link")
            .unwrap();
        let link = |path: &str| Changed {
            path: path.into(),
            added: Some(1),
            removed: Some(0),
            new: true,
        };
        let mut want = vec![link("to-big")];
        if has_pipe {
            want.push(link("to-pipe"));
        }
        assert_eq!(count, Count::Changed(want));
        // git agrees once they are added.
        git(&dir, &["add", "-A"]);
        let out = Command::new("git")
            .arg("-C")
            .arg(&dir)
            .args(["diff", "--cached", "--numstat", "--", "to-big"])
            .output()
            .unwrap();
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "1\t0\tto-big");
    }

    // A pipe left in the folder itself is nothing git can commit: left out,
    // and never opened.
    #[test]
    fn a_pipe_in_the_folder_is_left_out_without_blocking() {
        let (_tmp, dir) = repo();
        committed(&dir, &[("a.txt", "a\n")]);
        let made = Command::new("mkfifo").arg(dir.join("pipe")).status();
        if !made.is_ok_and(|s| s.success()) {
            return;
        }
        fs::write(dir.join("b.txt"), "b\n").unwrap();
        let (done, read) = mpsc::channel();
        let at = dir.clone();
        std::thread::spawn(move || done.send(count(&at, LIMIT)).unwrap());
        let count = read
            .recv_timeout(Duration::from_secs(20))
            .expect("the count blocked on a pipe")
            .unwrap();
        let paths: Vec<&str> = count.files().iter().map(|c| c.path.as_str()).collect();
        assert_eq!(paths, ["b.txt"]);
        // And read straight, the pipe is nothing to count.
        assert_eq!(lines_in(&dir.join("pipe")), None);
        assert_eq!(lines_in(&dir.join("b.txt")), Some(Some(1)));
    }

    #[test]
    fn one_file_and_only_removals_read_right() {
        let only_removed = Count::Changed(vec![Changed {
            path: "a".into(),
            added: Some(0),
            removed: Some(4),
            new: false,
        }]);
        assert_eq!(only_removed.label().unwrap(), "\u{2212}4, 1 file");
    }
}
