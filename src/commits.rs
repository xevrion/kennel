//! Commit by who did it: the uncommitted changes in a git checkout split
//! into one commit per agent session that made them, worked out from the
//! edits its transcript recorded (edits.rs), and one more for the lines no
//! session wrote. `plan` reads and changes nothing. `commit` makes the
//! commits on the branch that is out, and only that branch: each commit's
//! files are built in an index file of kennel's own with git's plumbing,
//! the branch moves only if it still points where the plan found it, and
//! the working tree is never written, so no change can be lost. Nothing is
//! pushed.
//!
//! A change git shows as one hunk whose new lines come from more than one
//! author can't go into one commit without giving one author the other's
//! lines, so a plan with one is refused whole, saying where.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::fs;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::Write;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use similar::{Algorithm, DiffTag};

use crate::edits::{Cache, Change, Confidence, Hunk, Index, Origin, Progress, copy_hash};
use crate::launch::Roots;
use crate::sessions::Session;
use crate::{git, text};

// Files bigger than this go whole, to the commit for what no session wrote.
const BIG: usize = 4 << 20;
const DIFF_TIME: Duration = Duration::from_secs(2);
// How long the index gets to come free after the branch moved: 2 seconds.
const FOLLOW_TRIES: u32 = 10;
const FOLLOW_WAIT: Duration = Duration::from_millis(200);
// Characters of a prompt in a commit's first line.
const SUBJECT: usize = 72;
pub const NOBODY: &str = "Changes no agent session made";
// The hooks `git commit -F` runs on a message, in its order.
const MESSAGE_HOOKS: [&str; 2] = ["prepare-commit-msg", "commit-msg"];
// The ones it runs on the files and after the commit, which these commits
// can't: the working tree holds every commit's changes at once, so a check
// of it says nothing about one of them.
const TREE_HOOKS: [&str; 2] = ["pre-commit", "post-commit"];

// What `commit` would do, and what it needs to do it.
#[derive(Clone, Debug)]
pub struct Plan {
    pub top: PathBuf,
    // The branch that is out, like "main".
    pub branch: String,
    // The commit it pointed to, which the new commits go on top of.
    pub head: String,
    // Oldest session first, the one for no session last.
    pub commits: Vec<Commit>,
    // New files no session wrote. They are left as they are, since an
    // untracked file can be anything (a .env nobody ignored).
    pub left_out: Vec<String>,
    // Whether each message ends with a Signed-off-by line for the
    // committer, as `git commit -s` adds it. Off unless whoever makes the
    // commits turns it on (--signoff, or the box on the page), since Git has
    // no setting that does.
    pub signoff: bool,
    pub hooks: Hooks,
    files: Vec<File>,
}

// The checkout's commit hooks: the message ones these commits run, and
// the ones they don't, so the plan can say so before you say yes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Hooks {
    // prepare-commit-msg and commit-msg, those the checkout has, run on
    // each message the way `git commit -F` runs them.
    pub run: Vec<&'static str>,
    // pre-commit and post-commit, those it has, and the message ones too
    // with a Git older than 2.36, which has no `git hook` to run them.
    pub skipped: Vec<&'static str>,
}

#[derive(Clone, Debug)]
pub struct Commit {
    // None for the lines no session wrote.
    pub by: Option<By>,
    pub message: String,
    pub files: Vec<Count>,
}

#[derive(Clone, Debug)]
pub struct By {
    pub session: Session,
    // Its newest edit among these changes, in unix milliseconds.
    pub at: i64,
}

// Lines a commit adds to and takes out of one file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Count {
    pub path: String,
    pub added: usize,
    pub removed: usize,
}

// One change with more than one author's lines in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tangle {
    pub path: String,
    // Its first line in the file as it is now, from 1.
    pub line: usize,
    // "claude 1a2b3c4d", or "no session".
    pub authors: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Problem {
    NotGit,
    Detached,
    NoCommits,
    // A merge, rebase, cherry-pick or revert is half done.
    Busy(&'static str),
    Staged,
    // Added with `git add -N`: in the index with no content, and not in HEAD.
    Intended(String),
    // A tracked file that is a folder now.
    Folder(String),
    Clean,
    Tangled(Vec<Tangle>),
    // Sessions kennel can't fully read (formats.rs) that some of the
    // changes came from, named as in a Tangle.
    Unread(Vec<String>),
    // Changes, as `file:line`, with lines a long file's diff ran out of
    // time on and couldn't place (Line::Unplaced).
    Unplaced(Vec<String>),
    // Since the plan was made.
    Changed(String),
    Moved,
    // Another Git command holds the index (its index.lock is there).
    Locked,
    // A message hook refused a commit's message, or left it empty.
    Hook(Refused),
    // Git isn't there to run, or is macOS's stand-in for it: what to do.
    NoGit(String),
    Stopped,
    Git(String),
}

// Which hook refused which commit's message, and what it said.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refused {
    pub hook: &'static str,
    // The commit's place in the plan, from 1.
    pub commit: usize,
    // Its session, "claude 1a2b3c4d", or None for the lines no session wrote.
    pub by: Option<String>,
    // What the hook printed, on one line; None when it left the message
    // empty instead.
    pub said: Option<String>,
}

// What `commit` made, oldest first, and Git's message when the index
// couldn't be brought to the new commit afterwards.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Made {
    pub commits: Vec<String>,
    pub stale: Option<String>,
}

impl Made {
    // What to tell you when the commits are made but Git's index still
    // holds the old commit: left so, the next plain `git commit` would take
    // back what they did.
    pub fn stale_warning(&self) -> Option<String> {
        let err = self.stale.as_ref()?;
        Some(format!(
            "Git's index still holds the commit before them ({err}). Run `git reset` (without --hard) in this checkout before you stage or commit anything, or the next commit undoes them."
        ))
    }
}

impl Refused {
    // Without "nothing was committed": the page's heading and the toast say
    // that already, and the command line says it on a line of its own.
    fn message(&self) -> String {
        let Refused { hook, commit, .. } = self;
        let whose = match &self.by {
            Some(by) => by.as_str(),
            None => "the lines no session wrote",
        };
        match self.said.as_deref() {
            None => format!("your {hook} hook left the message of commit {commit} ({whose}) empty"),
            Some("") => {
                format!("your {hook} hook refused the message of commit {commit} ({whose})")
            }
            Some(said) => {
                format!("your {hook} hook refused the message of commit {commit} ({whose}): {said}")
            }
        }
    }
}

impl Problem {
    pub fn message(&self) -> String {
        match self {
            Problem::NotGit => "not in a Git repository".into(),
            Problem::Detached => "no branch is out (a detached HEAD), so there is nothing to commit on".into(),
            Problem::NoCommits => "the branch has no commits yet; make the first one yourself".into(),
            Problem::Busy(what) => format!("{what} is in progress; finish or abort it first"),
            Problem::Staged => "some changes are staged already; commit or unstage them first, so kennel doesn't mix them in".into(),
            Problem::Intended(path) => format!(
                "{path} was added with `git add -N`; run `git reset -- {path}` first, and kennel takes it as a new file"
            ),
            Problem::Folder(path) => format!(
                "{path} was a file and is a folder now; commit that yourself first"
            ),
            Problem::Clean => "there are no uncommitted changes".into(),
            Problem::Tangled(t) => format!(
                "{} {} more than one author's lines in one piece, so kennel can't split them and committed nothing",
                t.len(),
                if t.len() == 1 { "change has" } else { "changes have" }
            ),
            Problem::Unread(who) => format!(
                "some changes came from {}, whose transcript kennel can't fully read, so it can't tell who made them and committed nothing",
                who.join(" and ")
            ),
            Problem::Unplaced(places) => format!(
                "the diff of a long file ran out of time, so kennel couldn't tell who wrote some lines at {} and committed nothing; try again",
                places.join(", ")
            ),
            Problem::Changed(path) => format!("{path} changed since the plan was made; nothing was committed, look again"),
            Problem::Moved => "the branch moved since the plan was made; nothing was committed, look again".into(),
            Problem::Locked => "another Git command is using this checkout (its index.lock is there); nothing was committed, try again once it's done".into(),
            Problem::Hook(r) => r.message(),
            Problem::Stopped => "stopped before the sessions were all read".into(),
            Problem::Git(err) => format!("Git said: {err}"),
            Problem::NoGit(what) => what.clone(),
        }
    }
}

#[derive(Clone, Debug)]
struct File {
    path: String,
    // A hash of what the working tree held, None when the file was gone,
    // to make sure nothing changed before committing.
    seen: Option<u64>,
    how: How,
}

#[derive(Clone, Debug)]
enum How {
    // Line by line: the file in HEAD as the working tree has it (empty for
    // a new file, which comes into being with its first commit) and its
    // changes, in order, each with its commit.
    Lines {
        old: Vec<String>,
        pieces: Vec<Piece>,
    },
    // All of it in one commit: deleted, binary, a link, a submodule, too
    // big, or only its mode changed.
    Whole {
        step: usize,
    },
}

#[derive(Clone, Debug)]
struct Piece {
    old: Range<usize>,
    new: Vec<String>,
    step: usize,
}

// Who wrote a line or a piece: a session, by its index in the Index, or
// nobody kennel can see.
type Author = Option<usize>;

// What one line of the working tree came from.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Line {
    Sure(usize, usize),
    // Text several sessions wrote: it goes with the session the rest of its
    // piece is from.
    Shared,
    Nobody,
    // A line a diff that ran out of time couldn't place (edits::Origin's
    // `rough`): kennel couldn't tell who wrote it, which is not saying no
    // session did. It may be yours as much as the session's around it, so
    // a change with one in it is never committed.
    Unplaced,
}

// The plan for the checkout `dir` is in, from the sessions in `roots`,
// counting the transcripts read in `progress`.
pub fn plan(
    roots: &[Roots],
    dir: &Path,
    cache: &Cache,
    progress: &Progress,
) -> Result<Plan, Problem> {
    let top = top_of(dir)?;
    let (reference, head) = branch(&top)?;
    let index = Index::build_with(roots, &top, cache, progress);
    // Missing the transcripts it didn't get to, so never a plan.
    if progress.stopped() {
        return Err(Problem::Stopped);
    }
    plan_with(&index, top, reference, head)
}

fn plan_with(
    index: &Index,
    top: PathBuf,
    reference: String,
    head: String,
) -> Result<Plan, Problem> {
    let changed = changed(&top)?;
    if changed.is_empty() {
        return Err(Problem::Clean);
    }
    let modes = modes(&top)?;
    let tracked: Vec<&str> = changed
        .iter()
        .filter(|(_, untracked)| !untracked)
        .map(|(p, _)| p.as_str())
        .collect();
    let filtered = filtered(&top, &tracked)?;
    // Per author: its newest edit, and when its first one was.
    let mut seen: HashMap<Author, (Option<usize>, i64)> = HashMap::new();
    let mut note = |who: Author, edit: Option<usize>| {
        let at = edit.map_or(i64::MAX, |e| index.edits()[e].at);
        let entry = seen.entry(who).or_insert((edit, at));
        entry.0 = entry.0.max(edit);
        entry.1 = entry.1.min(at);
    };
    let mut files = Vec::new();
    let mut left_out = Vec::new();
    let mut tangles = Vec::new();
    let mut unplaced = Vec::new();
    // Steps hold authors until the commits are put in order below.
    let mut authors: Vec<Author> = Vec::new();
    let mut step_of = |who: Author| match authors.iter().position(|&a| a == who) {
        Some(i) => i,
        None => {
            authors.push(who);
            authors.len() - 1
        }
    };
    for (path, untracked) in changed {
        let abs = top.join(&path);
        let meta = fs::symlink_metadata(&abs).ok();
        let bytes = match &meta {
            Some(m) if m.is_file() => fs::read(&abs).ok(),
            _ => None,
        };
        let seen_hash = match (&meta, &bytes) {
            (_, Some(b)) => Some(hash(b)),
            (Some(m), None) if m.is_symlink() => fs::read_link(&abs)
                .ok()
                .map(|l| hash(l.to_string_lossy().as_bytes())),
            _ => None,
        };
        let mode = modes.get(&path).map(String::as_str);
        // Adding the path would take in every file in the folder, the ones
        // left out too, so the commits could never add up to the plan.
        if !untracked && meta.as_ref().is_some_and(|m| m.is_dir()) && mode != Some("160000") {
            return Err(Problem::Folder(path));
        }
        let text = bytes.as_deref().and_then(as_text);
        let old = match (untracked, mode) {
            (false, Some("100644" | "100755")) if !filtered.contains(&path) => {
                old_text(&top, &path)?
            }
            (true, _) => Some(String::new()),
            _ => None,
        };
        let (Some(new), Some(old)) = (text, old) else {
            // Deleted, binary, a link, a submodule or filtered.
            if untracked {
                left_out.push(path);
                continue;
            }
            let who = if meta.is_none() {
                deleter(index, &abs, since(&top, &path))
            } else {
                None
            };
            note(who, who.and_then(|s| last_edit(index, s, &abs)));
            files.push(File {
                path,
                seen: seen_hash,
                how: How::Whole { step: step_of(who) },
            });
            continue;
        };
        let lines = lines_of(index, &abs, new);
        let old: Vec<String> = old.split_inclusive('\n').map(String::from).collect();
        let now: Vec<String> = new.split_inclusive('\n').map(String::from).collect();
        let mut pieces = Vec::new();
        // Asked of git only for a file with lines taken out.
        let mut from: Option<i64> = None;
        let changes = hunks(&old, &now);
        for (i, (range, at)) in changes.iter().cloned().enumerate() {
            let before = i.checked_sub(1).map(|j| &changes[j]);
            let after = changes.get(i + 1);
            let taken = Taken {
                now: &now,
                old_around: (
                    before.map_or(0, |(r, _)| r.end),
                    after.map_or(old.len(), |(r, _)| r.start),
                ),
                new_around: (
                    before.map_or(0, |(_, a)| a.end),
                    after.map_or(now.len(), |(_, a)| a.start),
                ),
                lines: &old[range.clone()],
                put: &now[at.clone()],
                within: &old,
                start: range.start,
                since: if range.is_empty() {
                    i64::MAX
                } else {
                    *from.get_or_insert_with(|| since(&top, &path))
                },
            };
            if lines[at.clone()].contains(&Line::Unplaced) {
                unplaced.push(format!("{path}:{}", at.start + 1));
                continue;
            }
            match split(index, &abs, taken, &lines[at.clone()]) {
                Ok(parts) => {
                    for Part {
                        who,
                        edit,
                        old,
                        new,
                    } in parts
                    {
                        note(who, edit);
                        let old = old.start + range.start..old.end + range.start;
                        let new = new.start + at.start..new.end + at.start;
                        pieces.push((old, now[new].to_vec(), who));
                    }
                }
                Err(who) => tangles.push(Tangle {
                    path: path.clone(),
                    line: at.start + 1,
                    authors: who.iter().map(|&w| name(index, w)).collect(),
                }),
            }
        }
        if untracked && pieces.iter().all(|(_, _, who)| who.is_none()) {
            left_out.push(path);
            continue;
        }
        if pieces.is_empty() {
            // Only its mode changed.
            note(None, None);
            files.push(File {
                path,
                seen: seen_hash,
                how: How::Whole {
                    step: step_of(None),
                },
            });
            continue;
        }
        let pieces = pieces
            .into_iter()
            .map(|(old, new, who)| Piece {
                old,
                new,
                step: step_of(who),
            })
            .collect();
        files.push(File {
            path,
            seen: seen_hash,
            how: How::Lines { old, pieces },
        });
    }
    if !tangles.is_empty() {
        return Err(Problem::Tangled(tangles));
    }
    if !unplaced.is_empty() {
        return Err(Problem::Unplaced(unplaced));
    }
    // A line or a deletion credited to a session kennel can't fully read
    // may be another's, so it is never committed under any name.
    let mut unread: Vec<String> = (seen.keys().flatten())
        .filter(|&&s| index.sessions()[s].unread.is_some())
        .map(|&s| name(index, Some(s)))
        .collect();
    if !unread.is_empty() {
        unread.sort();
        return Err(Problem::Unread(unread));
    }
    if files.is_empty() {
        return Err(Problem::Clean);
    }
    // Sessions in the order they started on these changes; nobody last.
    let mut order: Vec<usize> = (0..authors.len()).collect();
    order.sort_by_key(|&i| {
        let who = authors[i];
        (who.is_none(), seen.get(&who).map_or(i64::MAX, |s| s.1))
    });
    let mut renumber = vec![0; authors.len()];
    for (to, &from) in order.iter().enumerate() {
        renumber[from] = to;
    }
    for f in &mut files {
        match &mut f.how {
            How::Whole { step } => *step = renumber[*step],
            How::Lines { pieces, .. } => {
                for p in pieces {
                    p.step = renumber[p.step];
                }
            }
        }
    }
    let commits = order
        .iter()
        .enumerate()
        .map(|(step, &i)| {
            let who = authors[i];
            let newest = seen.get(&who).and_then(|s| s.0);
            Commit {
                by: who.map(|s| By {
                    session: index.sessions()[s].session.clone(),
                    at: newest.map_or(0, |e| index.edits()[e].at),
                }),
                message: message(index, who, newest),
                files: counts(&files, step),
            }
        })
        .collect();
    let hooks = hooks_of(&top, hook_command(&top))?;
    Ok(Plan {
        top,
        branch: reference
            .strip_prefix("refs/heads/")
            .unwrap_or(&reference)
            .to_string(),
        head,
        commits,
        left_out,
        signoff: false,
        hooks,
        files,
    })
}

// What this Git's `git hook` can do: `run` with --ignore-missing came in
// Git 2.36, and `list`, which also sees hooks set in Git's settings
// (hook.NAME.command), came later.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct HookCommand {
    run: bool,
    list: bool,
}

// Asked of Git itself rather than read from `git version`, which a build
// may word its own way: a Git that can't run hooks this way is never taken
// for one that can, and then the plan says they don't run.
fn hook_command(top: &Path) -> HookCommand {
    let mut call = git::git(top);
    // Untranslated, since the usage text is what is read.
    call.args(["hook", "-h"])
        .env("LC_ALL", "C")
        .env("LANGUAGE", "C")
        .stdout(Stdio::piped());
    match call.output() {
        Ok(out) => {
            let mut said = String::from_utf8_lossy(&out.stdout).into_owned();
            said.push_str(&String::from_utf8_lossy(&out.stderr));
            hook_usage(&said)
        }
        Err(_) => HookCommand::default(),
    }
}

// From what `git hook -h` printed: its usage, or that there is no such
// command in a Git older than 2.36.
fn hook_usage(said: &str) -> HookCommand {
    let run = said.contains("git hook run") && said.contains("--ignore-missing");
    HookCommand {
        run,
        list: run && said.contains("git hook list"),
    }
}

// The hooks the checkout has, and which of them run: the message ones only
// when this Git can run them. With `git hook list` Git says itself which
// it would run, its settings' ones too; without it, the files where Git
// looks (core.hooksPath, if it is set).
fn hooks_of(top: &Path, git: HookCommand) -> Result<Hooks, Problem> {
    let mut hooks = Hooks::default();
    for hook in MESSAGE_HOOKS.into_iter().chain(TREE_HOOKS) {
        let there = if git.list {
            line(top, &["hook", "list", hook]).is_some()
        } else {
            hook_file(
                &git_path(top, &format!("hooks/{hook}"))?,
                crate::platform::HOOK_EXTENSION,
                crate::platform::runs_as_hook,
            )
        };
        if !there {
            continue;
        }
        if git.run && MESSAGE_HOOKS.contains(&hook) {
            hooks.run.push(hook);
        } else {
            hooks.skipped.push(hook);
        }
    }
    Ok(hooks)
}

// Whether Git finds a hook at `path`: the file itself, or, where Git tries
// a second name (Git for Windows: commit-msg.exe), that one.
fn hook_file(path: &Path, extension: &str, runs: impl Fn(&Path) -> bool) -> bool {
    if runs(path) {
        return true;
    }
    if extension.is_empty() {
        return false;
    }
    let mut named = path.as_os_str().to_owned();
    named.push(extension);
    runs(Path::new(&named))
}

// Makes the plan's commits, with `messages` in place of the drafted ones
// when given (one per commit).
pub fn commit(plan: &Plan, messages: Option<&[String]>) -> Result<Made, Problem> {
    let top = &plan.top;
    let (reference, head) = branch(top)?;
    if reference != format!("refs/heads/{}", plan.branch) || head != plan.head {
        return Err(Problem::Moved);
    }
    for f in &plan.files {
        if current(&top.join(&f.path)) != f.seen {
            return Err(Problem::Changed(f.path.clone()));
        }
    }
    // Once the branch moves the index has to follow it; while another Git
    // command holds it, it can't, so don't start.
    let lock = git_path(top, "index.lock")?;
    if lock.exists() {
        return Err(Problem::Locked);
    }
    let staged = git_path(top, "kennel-commits.index")?;
    let full = git_path(top, "kennel-commits-all.index")?;
    let note = git_path(top, "kennel-commits.msg")?;
    let out = make(plan, messages, &staged, &full, &note);
    // kennel's own scratch files, never the repository's.
    let _ = fs::remove_file(&staged);
    let _ = fs::remove_file(&full);
    let _ = fs::remove_file(&note);
    let commits = out?;
    let Some(last) = commits.last() else {
        return Ok(Made {
            commits,
            stale: None,
        });
    };
    land(top, &reference, last, &plan.head)?;
    let stale = follow(top).err();
    Ok(Made { commits, stale })
}

// Moves `reference` from `old` to `new`, only if it still points at `old`.
fn land(top: &Path, reference: &str, new: &str, old: &str) -> Result<(), Problem> {
    let args = [
        "update-ref",
        "-m",
        "kennel: commit by session",
        reference,
        new,
        old,
    ];
    let Err(err) = run(top, None, &args, None) else {
        return Ok(());
    };
    let now = line(top, &["rev-parse", "-q", "--verify", reference]);
    Err(if now.as_deref() == Some(old) {
        // Still where it was: a lock or a full disk, not someone else's commit.
        err
    } else {
        Problem::Moved
    })
}

// Brings Git's index to the new HEAD, leaving the working tree alone, as
// `git reset` without --hard does. Until it does, Git's index holds the old
// commit, and the next `git commit` would take back the new ones, so a lock
// another command holds for a moment is waited out; Git's message if it never
// lets go.
fn follow(top: &Path) -> Result<(), String> {
    let mut tries = 0;
    loop {
        match run(top, None, &["reset", "-q"], None) {
            Ok(_) => return Ok(()),
            Err(Problem::Git(err)) if tries >= FOLLOW_TRIES => return Err(err),
            Err(Problem::Git(_)) => {}
            Err(other) => return Err(other.message()),
        }
        tries += 1;
        std::thread::sleep(FOLLOW_WAIT);
    }
}

fn make(
    plan: &Plan,
    messages: Option<&[String]>,
    staged: &Path,
    full: &Path,
    note: &Path,
) -> Result<Vec<String>, Problem> {
    let top = &plan.top;
    // Everything at once, the way `git add` sees it, to take whole files
    // from and to check the last commit against.
    run(top, Some(full), &["read-tree", &plan.head], None)?;
    let mut paths = Vec::new();
    for f in &plan.files {
        paths.extend_from_slice(f.path.as_bytes());
        paths.push(0);
    }
    run(
        top,
        Some(full),
        &["add", "-A", "--pathspec-from-file=-", "--pathspec-file-nul"],
        Some(&paths),
    )?;
    let entries = entries(top, full)?;
    let want = String::from_utf8_lossy(&run(top, Some(full), &["write-tree"], None)?)
        .trim()
        .to_string();

    // `git commit` signs when commit.gpgsign says so; commit-tree only when
    // asked. With a key from user.signingkey and gpg.format as git commit
    // takes them; if signing fails, nothing is committed.
    let sign =
        line(top, &["config", "--type=bool", "--get", "commit.gpgsign"]).as_deref() == Some("true");
    let signer = if plan.signoff {
        Some(committer(top)?)
    } else {
        None
    };
    let cleanup = cleanup_of(line(top, &["config", "--get", "commit.cleanup"]).as_deref())
        .map_err(Problem::Git)?;
    run(top, Some(staged), &["read-tree", &plan.head], None)?;
    let mut parent = plan.head.clone();
    let mut made = Vec::new();
    let mut tree = String::from_utf8_lossy(&run(top, Some(staged), &["write-tree"], None)?)
        .trim()
        .to_string();
    for step in 0..plan.commits.len() {
        let mut info = Vec::new();
        let mut gone = Vec::new();
        for f in &plan.files {
            let entry = entries.get(&f.path);
            match &f.how {
                How::Whole { step: s } if *s == step => match entry {
                    Some((mode, sha)) => push_entry(&mut info, mode, sha, &f.path),
                    None => {
                        gone.extend_from_slice(f.path.as_bytes());
                        gone.push(0);
                    }
                },
                How::Lines { old, pieces } if pieces.iter().any(|p| p.step == step) => {
                    let Some((mode, _)) = entry else {
                        return Err(Problem::Changed(f.path.clone()));
                    };
                    let text = content(old, pieces, step);
                    let sha = run(
                        top,
                        None,
                        &["hash-object", "-w", "--stdin", "--path", &f.path],
                        Some(text.as_bytes()),
                    )?;
                    let sha = String::from_utf8_lossy(&sha).trim().to_string();
                    push_entry(&mut info, mode, &sha, &f.path);
                }
                _ => {}
            }
        }
        if !info.is_empty() {
            run(
                top,
                Some(staged),
                &["update-index", "-z", "--index-info"],
                Some(&info),
            )?;
        }
        if !gone.is_empty() {
            run(
                top,
                Some(staged),
                &["update-index", "-z", "--force-remove", "--stdin"],
                Some(&gone),
            )?;
        }
        let before = std::mem::replace(
            &mut tree,
            String::from_utf8_lossy(&run(top, Some(staged), &["write-tree"], None)?)
                .trim()
                .to_string(),
        );
        // Nothing Git would record: no empty commit for it.
        if tree == before {
            continue;
        }
        let message = messages
            .and_then(|m| m.get(step))
            .filter(|m| !m.trim().is_empty())
            .unwrap_or(&plan.commits[step].message);
        let message = finished(
            plan,
            step,
            message,
            signer.as_deref(),
            cleanup,
            staged,
            note,
        )?;
        let mut args = vec!["commit-tree", &tree, "-p", &parent, "-F", "-"];
        if sign {
            args.push("-S");
        }
        let sha = run(top, None, &args, Some(message.as_bytes()))?;
        parent = String::from_utf8_lossy(&sha).trim().to_string();
        made.push(parent.clone());
    }
    // The commits together hold exactly what `git add` would have taken;
    // anything else means a file changed while this ran.
    if tree != want {
        return Err(Problem::Changed("a file".into()));
    }
    Ok(made)
}

// A commit's message as `git commit -F` would record it: signed off by
// `signer` when given, then through the message hooks the checkout has,
// which may change it or refuse it, then cleaned up as commit.cleanup says.
// The hooks get this commit's index as Git's index, as `git commit` gives
// them its own, so one that reads the tree (`git write-tree`, a Change-Id)
// sees this commit's. HEAD and the branch stay where the plan found them
// until the last commit is made, though, so a hook that compares the index
// with HEAD (`git diff --cached`) sees the earlier commits' changes too.
fn finished(
    plan: &Plan,
    step: usize,
    message: &str,
    signer: Option<&str>,
    cleanup: Cleanup,
    staged: &Path,
    note: &Path,
) -> Result<String, Problem> {
    let top = &plan.top;
    let refused = |hook, said| {
        Problem::Hook(Refused {
            hook,
            commit: step + 1,
            by: plan.commits[step]
                .by
                .as_ref()
                .map(|b| format!("{} {}", b.session.provider.label(), short(&b.session.id))),
            said,
        })
    };
    let mut message = match signer {
        Some(who) => signed_off(message, who),
        None => message.to_string(),
    };
    let unwritable =
        |e: std::io::Error| Problem::Git(format!("could not use {}: {e}", note.display()));
    for &hook in &plan.hooks.run {
        fs::write(note, &message).map_err(unwritable)?;
        // Not through `status`: the variables it sets for kennel's own Git
        // must not reach the hook, where `git diff -- '*.rs'` is a pattern.
        let mut call = git::git(top);
        call.args(["hook", "run", "--ignore-missing", hook, "--"])
            .arg(note);
        if hook == "prepare-commit-msg" {
            // Where the message came from, as `git commit -F` says it.
            call.arg("message");
        }
        call.env("GIT_INDEX_FILE", staged)
            .env("GIT_EDITOR", ":")
            .stdout(Stdio::piped());
        let out = call
            .output()
            .map_err(|e| Problem::NoGit(git::not_started(&e)))?;
        if !out.status.success() {
            // `git hook run` sends what the hook prints all to stderr.
            let mut said = String::from_utf8_lossy(&out.stderr).into_owned();
            said.push_str(&String::from_utf8_lossy(&out.stdout));
            return Err(refused(hook, Some(hook_said(&said))));
        }
        message = String::from_utf8_lossy(&fs::read(note).map_err(unwritable)?).into_owned();
    }
    let clean = match cleanup {
        Cleanup::Verbatim => message.into_bytes(),
        Cleanup::Whitespace => run(top, None, &["stripspace"], Some(message.as_bytes()))?,
        Cleanup::Strip => run(
            top,
            None,
            &["stripspace", "--strip-comments"],
            Some(message.as_bytes()),
        )?,
    };
    if clean.is_empty() {
        // `git commit` stops then too. A message of only comments can come
        // out empty with commit.cleanup set to strip; otherwise only a hook
        // can have emptied it.
        return Err(match plan.hooks.run.last() {
            Some(&hook) => refused(hook, None),
            None => Problem::Git(format!(
                "the message of commit {} is empty once Git's cleanup takes out its comments",
                step + 1
            )),
        });
    }
    Ok(String::from_utf8_lossy(&clean).into_owned())
}

// How `git commit -F` cleans a message up, by commit.cleanup: "default",
// "whitespace" and "scissors" all take out only blank lines and trailing
// spaces when no editor opens, "strip" takes out comments as well, and
// "verbatim" leaves it as it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Cleanup {
    Verbatim,
    Whitespace,
    Strip,
}

// A setting Git doesn't know stops `git commit` too, so it stops these.
fn cleanup_of(setting: Option<&str>) -> Result<Cleanup, String> {
    match setting {
        None | Some("default" | "whitespace" | "scissors") => Ok(Cleanup::Whitespace),
        Some("strip") => Ok(Cleanup::Strip),
        Some("verbatim") => Ok(Cleanup::Verbatim),
        Some(other) => Err(format!(
            "commit.cleanup is set to {other:?}, which Git doesn't know, so `git commit` would stop too"
        )),
    }
}

// What a hook printed, on one line and short enough to show.
fn hook_said(said: &str) -> String {
    let said = said
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    match said.char_indices().nth(300) {
        Some((at, _)) => format!("{}…", &said[..at]),
        None => said,
    }
}

// "NAME <EMAIL>", the committer Git would name, as `git commit -s` signs.
fn committer(top: &Path) -> Result<String, Problem> {
    let ident = run(top, None, &["var", "GIT_COMMITTER_IDENT"], None)?;
    let ident = String::from_utf8_lossy(&ident);
    // "NAME <EMAIL> 1789990000 +0000": the date isn't part of it.
    let who = ident.find('>').map_or(ident.trim(), |end| &ident[..=end]);
    Ok(who.trim().to_string())
}

// `message` with "Signed-off-by: WHO" at its end, the way `git commit -s`
// puts it: in the trailers ending the message when there are some (a
// Change-Id, another sign-off), in a paragraph of its own otherwise, and
// not again when it is the last line already. Done here rather than with
// `git interpret-trailers`, which would also run any trailer.*.cmd in your
// settings that `git commit -s` never runs.
fn signed_off(message: &str, who: &str) -> String {
    let line = format!("Signed-off-by: {who}");
    let body = message.trim_end();
    let lines: Vec<&str> = body.lines().collect();
    if lines.last().map(|l| l.trim_end()) == Some(line.as_str()) {
        return format!("{body}\n");
    }
    // The last paragraph, never the first: a subject is not a trailer.
    let footer = lines
        .iter()
        .rposition(|l| l.trim().is_empty())
        .is_some_and(|blank| trailers(&lines[blank + 1..]));
    if footer {
        format!("{body}\n{line}\n")
    } else {
        format!("{body}\n\n{line}\n")
    }
}

// Whether a paragraph is trailers as Git reads them: all "Token: value"
// lines (one starting with a space goes on the line before), or a quarter of
// them at least with one Git puts there itself.
fn trailers(lines: &[&str]) -> bool {
    let (mut trailers, mut others, mut by_git) = (0, 0, false);
    for l in lines {
        if l.starts_with([' ', '\t']) {
            continue;
        }
        let token = l.split_once(':').map(|(token, _)| token.trim_end());
        if l.starts_with("(cherry picked from commit ") {
            trailers += 1;
            by_git = true;
        } else if token.is_some_and(|t| {
            !t.is_empty() && t.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        }) {
            trailers += 1;
            by_git |= l.starts_with("Signed-off-by: ");
        } else {
            others += 1;
        }
    }
    trailers > 0 && (others == 0 || (by_git && trailers * 3 >= others))
}

fn push_entry(info: &mut Vec<u8>, mode: &str, sha: &str, path: &str) {
    info.extend_from_slice(format!("{mode} {sha}\t{path}").as_bytes());
    info.push(0);
}

// The file as it is after commits 0 to `step`: HEAD's lines with the
// pieces of those commits put in. Pieces never overlap, so any of them can
// go in without the others.
fn content(old: &[String], pieces: &[Piece], step: usize) -> String {
    let mut out = String::new();
    let mut at = 0;
    for p in pieces.iter().filter(|p| p.step <= step) {
        for l in &old[at..p.old.start.max(at)] {
            out.push_str(l);
        }
        for l in &p.new {
            out.push_str(l);
        }
        at = at.max(p.old.end);
    }
    for l in &old[at..] {
        out.push_str(l);
    }
    out
}

fn counts(files: &[File], step: usize) -> Vec<Count> {
    let mut out = Vec::new();
    for f in files {
        match &f.how {
            How::Whole { step: s } if *s == step => out.push(Count {
                path: f.path.clone(),
                added: 0,
                removed: 0,
            }),
            How::Lines { pieces, .. } => {
                let mine: Vec<&Piece> = pieces.iter().filter(|p| p.step == step).collect();
                if !mine.is_empty() {
                    out.push(Count {
                        path: f.path.clone(),
                        added: mine.iter().map(|p| p.new.len()).sum(),
                        removed: mine.iter().map(|p| p.old.len()).sum(),
                    });
                }
            }
            _ => {}
        }
    }
    out
}

// The changed lines of `old` against `new`, as git shows them: the lines
// taken out and where the lines put in are now.
fn hunks(old: &[String], new: &[String]) -> Vec<(Range<usize>, Range<usize>)> {
    let deadline = std::time::Instant::now() + DIFF_TIME;
    let mut out: Vec<(Range<usize>, Range<usize>)> = Vec::new();
    for op in similar::capture_diff_slices_deadline(Algorithm::Myers, old, new, Some(deadline)) {
        let (tag, a, b) = op.as_tag_tuple();
        if tag == DiffTag::Equal {
            continue;
        }
        match out.last_mut() {
            Some((ra, rb)) if ra.end == a.start && rb.end == b.start => {
                ra.end = a.end;
                rb.end = b.end;
            }
            _ => out.push((a, b)),
        }
    }
    out
}

// The lines one hunk takes out of the file in HEAD.
#[derive(Clone, Copy)]
struct Taken<'a> {
    lines: &'a [String],
    // The lines the hunk puts in their place.
    put: &'a [String],
    // All of the file in HEAD, and where `lines` start in it.
    within: &'a [String],
    start: usize,
    // Edits from before this, in unix milliseconds, may be in HEAD already.
    since: i64,
    // All of the file as it is now, and the lines from the hunk before to
    // the hunk after, in HEAD's file and in this one: Git may line a change
    // up against any of the equal lines there.
    now: &'a [String],
    old_around: (usize, usize),
    new_around: (usize, usize),
}

// One author's share of a hunk: the lines it takes out and the lines it
// puts in, both counted from the hunk's start, and the author's newest
// edit.
struct Part {
    who: Author,
    edit: Option<usize>,
    old: Range<usize>,
    new: Range<usize>,
}

// Splits one hunk by author, in the order its parts go in the file. One
// author takes the whole hunk when the lines it takes out are that
// author's too; several only when it takes nothing out, since then each run
// is an insertion of its own, or when a session replaced the first or the
// last of the lines taken out and the rest are a deletion of their own.
// Otherwise the authors, for saying why it can't be split.
fn split(
    index: &Index,
    file: &Path,
    taken: Taken,
    lines: &[Line],
) -> Result<Vec<Part>, Vec<Author>> {
    let removed = taken.lines;
    if lines.is_empty() {
        return Ok(vec![deletion(index, file, taken, 0..removed.len())]);
    }
    let sure: BTreeSet<usize> = lines
        .iter()
        .filter_map(|l| match l {
            Line::Sure(s, _) => Some(*s),
            _ => None,
        })
        .collect();
    let nobody = lines.contains(&Line::Nobody);
    let newest = |s: usize| {
        lines
            .iter()
            .filter_map(|l| match l {
                Line::Sure(t, e) if *t == s => Some(*e),
                _ => None,
            })
            .max()
    };
    let all = 0..lines.len();
    match (sure.len(), nobody) {
        (0, _) => {
            return Ok(vec![Part {
                who: None,
                edit: None,
                old: 0..removed.len(),
                new: all,
            }]);
        }
        (1, false) => {
            let s = *sure.first().unwrap_or(&0);
            let whole = |old: Range<usize>| Part {
                who: Some(s),
                edit: newest(s),
                old,
                new: all.clone(),
            };
            if removed.is_empty()
                || taker(index, file, taken, false) == Some(s)
                || took_all(index, file, taken, s)
            {
                return Ok(vec![whole(0..removed.len())]);
            }
            // The session replaced only some of the lines, the first ones
            // or the last, in one edit that put its lines in their place,
            // and the others were taken out on their own.
            for k in 1..removed.len() {
                let first = Taken {
                    lines: &removed[..k],
                    ..taken
                };
                if taker(index, file, first, true) == Some(s) {
                    let rest = deletion(index, file, taken, k..removed.len());
                    return Ok(vec![whole(0..k), rest]);
                }
                let last = Taken {
                    lines: &removed[k..],
                    start: taken.start + k,
                    ..taken
                };
                if taker(index, file, last, true) == Some(s) {
                    let rest = deletion(index, file, taken, 0..k);
                    return Ok(vec![rest, whole(k..removed.len())]);
                }
            }
            // Where its lines went among the ones taken out can't be
            // told, so neither part can be committed without the other.
            // The other author is the session that took them out, if one
            // did, and otherwise no session.
            return Err(vec![Some(s), taker(index, file, taken, false)]);
        }
        _ => {}
    }
    if !removed.is_empty() {
        let mut who: Vec<Author> = sure.into_iter().map(Some).collect();
        if nobody {
            who.push(None);
        }
        return Err(who);
    }
    // Shared lines go with the run before them, or the one after.
    let mut owners: Vec<Option<Author>> = lines
        .iter()
        .map(|l| match l {
            Line::Sure(s, _) => Some(Some(*s)),
            Line::Nobody => Some(None),
            Line::Shared | Line::Unplaced => None,
        })
        .collect();
    for i in 1..owners.len() {
        if owners[i].is_none() {
            owners[i] = owners[i - 1];
        }
    }
    for i in (0..owners.len().saturating_sub(1)).rev() {
        if owners[i].is_none() {
            owners[i] = owners[i + 1];
        }
    }
    let mut out: Vec<Part> = Vec::new();
    for (i, who) in owners.into_iter().enumerate() {
        let who = who.flatten();
        let edit = match lines[i] {
            Line::Sure(_, e) => Some(e),
            _ => None,
        };
        match out.last_mut() {
            Some(p) if p.who == who => {
                p.new.end = i + 1;
                p.edit = p.edit.max(edit);
            }
            _ => out.push(Part {
                who,
                edit,
                old: 0..0,
                new: i..i + 1,
            }),
        }
    }
    Ok(out)
}

// The lines `old` of a hunk's taken-out lines as a deletion of their own,
// with the session that took them out, if one did.
fn deletion(index: &Index, file: &Path, taken: Taken, old: Range<usize>) -> Part {
    let alone = Taken {
        lines: &taken.lines[old.clone()],
        start: taken.start + old.start,
        put: &[],
        ..taken
    };
    // A line that is in HEAD's file more than once, a second `}`, is still
    // the session's to take out when its edits, replayed, took out just the
    // lines this hunk does (see `took_all`).
    let who = taker(index, file, alone, false).or_else(|| {
        if old.len() < taken.lines.len() {
            return None;
        }
        let (top, rel) = index.place(file)?;
        let mut sessions = (index.edits().iter())
            .filter(|e| e.rel == rel && e.top == top && !e.carried() && e.at >= taken.since)
            .map(|e| e.session)
            .collect::<BTreeSet<usize>>()
            .into_iter();
        sessions.find(|&s| took_all(index, file, taken, s))
    });
    Part {
        who,
        edit: who.and_then(|s| last_edit(index, s, file)),
        old,
        new: 0..0,
    }
}

// Each line of `text`, the file as it is now, by who wrote it. What git
// brought in through a session's commands is not that session's: the
// replay in edits.rs never gives such a line an edit.
fn lines_of(index: &Index, file: &Path, text: &str) -> Vec<Line> {
    let origins: Vec<Origin> = index.origins_in(file, text);
    origins
        .into_iter()
        .map(|o| match o.edit {
            // Unknown too (edits.rs), but its own author, never folded into
            // the session beside it: plan_with refuses any part it has.
            Some(e) if index.unread_of(e).is_some() => Line::Sure(index.edits()[e].session, e),
            Some(_) if o.confidence == Confidence::Unknown => Line::Shared,
            Some(e) => Line::Sure(index.edits()[e].session, e),
            None if o.rough => Line::Unplaced,
            None => Line::Nobody,
        })
        .collect()
}

// The one session whose edits took out the lines, in that order, without
// an edit putting them back since; None when none did, or several. Only an
// edit of this checkout made after the file's last commit counts, since an
// older one may be what HEAD holds already. Where the edit took them out
// has to be clear: the lines are in HEAD's file once (otherwise the
// session may have taken out another copy of them, a `}` of its own, and
// you this one), or the same edit put the hunk's new lines in their place.
// `beside` asks for the second only.
fn taker(index: &Index, file: &Path, taken: Taken, beside: bool) -> Option<usize> {
    let (top, rel) = index.place(file)?;
    let want: Vec<&str> = taken.lines.iter().map(|l| l.trim()).collect();
    if want.iter().all(|l| l.is_empty()) {
        return None;
    }
    let put: Vec<&str> = taken.put.iter().map(|l| l.trim()).collect();
    let anchored = !put.iter().all(|l| l.is_empty());
    let within: Vec<&str> = taken.within.iter().map(|l| l.trim()).collect();
    let once = !beside && within.windows(want.len()).filter(|w| *w == want).count() == 1;
    if !once && !anchored {
        return None;
    }
    // The edits in the order they were made, so a line taken out and put
    // back later, by the same session or another, is no one's to take out.
    let mut who = BTreeSet::new();
    for e in index
        .edits()
        .iter()
        .filter(|e| e.rel == rel && e.top == top && !e.carried() && e.at >= taken.since)
    {
        for h in &e.hunks {
            let out: Vec<&str> = h.removed.iter().map(|l| l.trim()).collect();
            let back: Vec<&str> = h.inserted.iter().map(|l| l.trim()).collect();
            match (holds(&out, &want), holds(&back, &want)) {
                (true, false) if once || holds(&back, &put) => {
                    who.insert(e.session);
                }
                (false, true) => who.clear(),
                _ => {}
            }
        }
    }
    (who.len() == 1).then(|| who.into_iter().next()).flatten()
}

// Whether session `s`'s edits, taken together, made the change the hunk
// makes: they took out lines of HEAD's file there, not other copies of
// them, and left those lines just as they are now. Two edits of neighbouring lines, or a line it changed and then
// changed again, show up in Git as one change that no single edit made.
// The edits of this checkout after the file's last commit are replayed on
// HEAD's file, which follows each of its lines by place, so a line put in
// again later is a new one. Each edit has to have been made on just the
// copy the replay has, as Claude recorded it: a `}` you put back by hand
// before an edit, and another you took out, would otherwise look like the
// one the session took out.
fn took_all(index: &Index, file: &Path, taken: Taken, s: usize) -> bool {
    let (Some((top, rel)), Some(focus)) = (index.place(file), index.focus(file)) else {
        return false;
    };
    let made_on: HashMap<usize, Option<u64>> = focus.made_on().into_iter().collect();
    // Each line of the copy, with its place in HEAD's file when it is from
    // there, and who took out each line of HEAD's file.
    let mut copy: Vec<(&str, Option<usize>)> = (taken.within.iter().enumerate())
        .map(|(n, l)| (l.as_str(), Some(n)))
        .collect();
    let mut by: Vec<Option<usize>> = vec![None; taken.within.len()];
    let edits = index.edits();
    for (i, e) in (edits.iter().enumerate())
        .filter(|(_, e)| e.rel == rel && e.top == top && !e.carried() && e.at >= taken.since)
    {
        let Some(&Some(hash)) = made_on.get(&i) else {
            return false;
        };
        if copy_hash(copy.iter().map(|(l, _)| *l)) != hash {
            return false;
        }
        let mut take = |lines: &[(&str, Option<usize>)]| {
            for n in lines.iter().filter_map(|(_, n)| *n) {
                by[n] = Some(e.session);
            }
        };
        match e.change {
            Change::Patch if !e.fragment => {
                // Bottom up, so the places of the ones above hold.
                let mut order: Vec<&Hunk> = e.hunks.iter().collect();
                order.sort_by_key(|h| std::cmp::Reverse(h.at));
                for h in order {
                    let Some(at) = h.at else {
                        return false;
                    };
                    let end = at + h.removed.len();
                    let fits = copy.get(at..end).is_some_and(|run| {
                        (run.iter().zip(&h.removed)).all(|((l, _), r)| l.trim() == r.trim())
                    });
                    if !fits {
                        return false;
                    }
                    take(&copy[at..end]);
                    let put = h.inserted.iter().map(|l| (l.as_str(), None));
                    copy.splice(at..end, put);
                }
            }
            Change::Whole => {
                take(&copy);
                copy = (e.hunks.iter())
                    .flat_map(|h| h.inserted.iter().map(|l| (l.as_str(), None)))
                    .collect();
            }
            _ => return false,
        }
    }
    // What the edits left has to be the file as it is now from the hunk
    // before to the hunk after: a line the session put back and you took
    // out again would otherwise leave its own change looking like the one
    // Git shows. Every line of HEAD's file there that the edits took out
    // has to be the session's. Which of two equal lines went is the edits'
    // say, not Git's: a `}` taken out below another is the same change as
    // the one above it.
    let (from, to) = taken.old_around;
    let Some(left) = left_as_now(&copy, taken.now, taken.new_around) else {
        return false;
    };
    let kept: BTreeSet<usize> = copy[left].iter().filter_map(|(_, n)| *n).collect();
    kept.iter().all(|n| (from..to).contains(n))
        && (from..to).all(|n| kept.contains(&n) || by[n] == Some(s))
}

// Where the lines `around` of the file as it is now are in `copy`, what
// the replay in `took_all` left, when they are all there, together and
// unchanged, and reach an end of `copy` when they reach that end of the
// file.
fn left_as_now(
    copy: &[(&str, Option<usize>)],
    now: &[String],
    (from, to): (usize, usize),
) -> Option<Range<usize>> {
    let bare = |l: &str| l.trim_end_matches(['\n', '\r']).to_string();
    let left: Vec<String> = copy.iter().map(|(l, _)| bare(l)).collect();
    let now: Vec<String> = now.iter().map(|l| bare(l)).collect();
    if from == to {
        return (left.is_empty() && now.is_empty()).then_some(0..0);
    }
    let deadline = std::time::Instant::now() + DIFF_TIME;
    let mut found: Option<Range<usize>> = None;
    let ops = similar::capture_diff_slices_deadline(Algorithm::Myers, &left, &now, Some(deadline));
    for op in ops {
        let (tag, a, b) = op.as_tag_tuple();
        // Lines only `copy` has touch `around` when they are between two of
        // its lines.
        let touches = if b.is_empty() {
            from < b.start && b.start < to
        } else {
            b.start < to && b.end > from
        };
        if !touches {
            continue;
        }
        if tag != DiffTag::Equal {
            return None;
        }
        let start = a.start + from.max(b.start) - b.start;
        let end = a.start + to.min(b.end) - b.start;
        match &mut found {
            Some(r) if r.end == start => r.end = end,
            Some(_) => return None,
            None => found = Some(start..end),
        }
    }
    let found = found?;
    let whole = found.len() == to - from
        && (from > 0 || found.start == 0)
        && (to < now.len() || found.end == left.len());
    whole.then_some(found)
}

fn holds(lines: &[&str], run: &[&str]) -> bool {
    !run.is_empty() && lines.windows(run.len()).any(|w| w == run)
}

// The session that deleted `file`: the one whose edit of it in this
// checkout was the last, when that edit deleted it and came after the
// file's last commit (`since`). A file committed again since, by you, isn't
// the session's to delete any more.
fn deleter(index: &Index, file: &Path, since: i64) -> Option<usize> {
    let (top, rel) = index.place(file)?;
    let last = index
        .edits()
        .iter()
        .rev()
        .find(|e| e.rel == rel && e.top == top && !e.carried())?;
    (last.change == Change::Deleted && last.at >= since).then_some(last.session)
}

// From when, in unix milliseconds, an edit of `path` can't be in HEAD: the
// second after the last commit that changed it. Git keeps whole seconds, so
// an edit in that same second doesn't count. Never, when Git can't say.
fn since(top: &Path, path: &str) -> i64 {
    let args = [
        "log",
        "-1",
        "--no-show-signature",
        "--format=%ct",
        "HEAD",
        "--",
        path,
    ];
    line(top, &args)
        .and_then(|s| s.parse::<i64>().ok())
        .map_or(i64::MAX, |s| (s + 1) * 1000)
}

fn last_edit(index: &Index, session: usize, file: &Path) -> Option<usize> {
    index.edits_by(session, file).last().copied()
}

fn name(index: &Index, who: Author) -> String {
    match who {
        Some(s) => {
            let session = &index.sessions()[s].session;
            format!("{} {}", session.provider.label(), short(&session.id))
        }
        None => "no session".into(),
    }
}

pub fn short(id: &str) -> &str {
    id.get(..8).unwrap_or(id)
}

// The commit message drafted for an author: the first line of what was
// asked just before its newest edit, and which session it was.
fn message(index: &Index, who: Author, newest: Option<usize>) -> String {
    let Some(s) = who else {
        return NOBODY.into();
    };
    let session = &index.sessions()[s].session;
    let asked = newest
        .and_then(|e| index.prompt(&index.edits()[e]))
        .unwrap_or(&session.title);
    // The id comes from a file name or a transcript, like the prompt.
    let id = text::visible(&session.id);
    let subject = subject(asked).unwrap_or_else(|| {
        format!(
            "Changes from {} session {}",
            session.provider.label(),
            short(&id)
        )
    });
    format!(
        "{subject}\n\nMade in {} session {id}\n",
        session.provider.label(),
    )
}

// A prompt's control characters are shown, not kept, so the message can't
// write the clipboard or retitle a terminal that shows it, here or in
// `git log` (text::visible).
pub(crate) fn subject(prompt: &str) -> Option<String> {
    let line = prompt.lines().map(str::trim).find(|l| !l.is_empty())?;
    let line = text::mask_secrets(&text::visible(line));
    let mut chars = line.chars();
    let first = chars.next()?.to_uppercase().collect::<String>();
    Some(text::fit(&(first + chars.as_str()), SUBJECT))
}

fn as_text(bytes: &[u8]) -> Option<&str> {
    if bytes.len() > BIG || bytes.iter().take(8000).any(|&b| b == 0) {
        return None;
    }
    std::str::from_utf8(bytes).ok()
}

fn hash(bytes: &[u8]) -> u64 {
    let mut h = DefaultHasher::new();
    bytes.hash(&mut h);
    h.finish()
}

fn current(path: &Path) -> Option<u64> {
    let meta = fs::symlink_metadata(path).ok()?;
    if meta.is_symlink() {
        return fs::read_link(path)
            .ok()
            .map(|l| hash(l.to_string_lossy().as_bytes()));
    }
    fs::read(path).ok().map(|b| hash(&b))
}

// What git said when it failed, or that it is the stand-in for one that
// isn't installed.
fn git_failed(err: &str) -> Problem {
    match git::missing(err) {
        Some(missing) => Problem::NoGit(missing.into()),
        None => Problem::Git(git::message(err)),
    }
}

// Runs git in `top`, with `index` as its index file when given, and gives
// back what it printed.
fn run(
    top: &Path,
    index: Option<&Path>,
    args: &[&str],
    input: Option<&[u8]>,
) -> Result<Vec<u8>, Problem> {
    let (ok, out, err) = status(top, index, args, input)?;
    if ok { Ok(out) } else { Err(git_failed(&err)) }
}

fn status(
    top: &Path,
    index: Option<&Path>,
    args: &[&str],
    input: Option<&[u8]>,
) -> Result<(bool, Vec<u8>, String), Problem> {
    let mut cmd = git::git(top);
    cmd.args(args)
        .stdout(Stdio::piped())
        // Paths are names, never patterns, and reading takes no lock.
        .env("GIT_LITERAL_PATHSPECS", "1")
        .env("GIT_OPTIONAL_LOCKS", "0");
    if let Some(index) = index {
        cmd.env("GIT_INDEX_FILE", index);
    }
    if input.is_some() {
        cmd.stdin(Stdio::piped());
    }
    let mut child = cmd
        .spawn()
        .map_err(|e| Problem::NoGit(git::not_started(&e)))?;
    // The input goes in from a thread of its own while this one reads what
    // comes out: check-attr answers each path as it reads it, so with
    // thousands of paths both pipes fill and each side would wait on the
    // other for good.
    let stdin = child.stdin.take();
    let (out, wrote) = std::thread::scope(|scope| {
        let writer = input
            .zip(stdin)
            .map(|(input, mut stdin)| scope.spawn(move || stdin.write_all(input)));
        let out = child.wait_with_output();
        let wrote = writer.map_or(Ok(()), |w| w.join().unwrap_or(Ok(())));
        (out, wrote)
    });
    let out = out.map_err(|e| Problem::Git(format!("could not run Git: {e}")))?;
    // A Git that quit before reading it all says why in its own output.
    match wrote {
        Err(e) if e.kind() != std::io::ErrorKind::BrokenPipe => {
            return Err(Problem::Git(format!("could not talk to Git: {e}")));
        }
        _ => {}
    }
    Ok((
        out.status.success(),
        out.stdout,
        String::from_utf8_lossy(&out.stderr).into_owned(),
    ))
}

fn line(top: &Path, args: &[&str]) -> Option<String> {
    let (ok, out, _) = status(top, None, args, None).ok()?;
    ok.then(|| String::from_utf8_lossy(&out).trim().to_string())
        .filter(|s| !s.is_empty())
}

fn top_of(dir: &Path) -> Result<PathBuf, Problem> {
    let top = line(dir, &["rev-parse", "--show-toplevel"]).ok_or(Problem::NotGit)?;
    Ok(crate::platform::canonical(Path::new(&top)))
}

// The branch that is out, as refs/heads/..., and its commit, once nothing
// is half done and nothing is staged.
fn branch(top: &Path) -> Result<(String, String), Problem> {
    // First, since a rebase detaches HEAD while it runs.
    for (file, what) in [
        ("MERGE_HEAD", "a merge"),
        ("CHERRY_PICK_HEAD", "a cherry-pick"),
        ("REVERT_HEAD", "a revert"),
        ("rebase-merge", "a rebase"),
        ("rebase-apply", "a rebase"),
    ] {
        if git_path(top, file)?.exists() {
            return Err(Problem::Busy(what));
        }
    }
    let reference = line(top, &["symbolic-ref", "-q", "HEAD"]).ok_or(Problem::Detached)?;
    if !reference.starts_with("refs/heads/") {
        return Err(Problem::Detached);
    }
    let head =
        line(top, &["rev-parse", "-q", "--verify", "HEAD^{commit}"]).ok_or(Problem::NoCommits)?;
    let (clean, _, err) = status(
        top,
        None,
        &[
            "diff",
            "--cached",
            "--quiet",
            "--no-ext-diff",
            "--ignore-submodules=none",
        ],
        None,
    )?;
    if !clean {
        return Err(if err.trim().is_empty() {
            Problem::Staged
        } else {
            git_failed(&err)
        });
    }
    Ok((reference, head))
}

fn git_path(top: &Path, name: &str) -> Result<PathBuf, Problem> {
    let path = run(top, None, &["rev-parse", "--git-path", name], None)?;
    let path = PathBuf::from(String::from_utf8_lossy(&path).trim());
    Ok(if path.is_relative() {
        top.join(path)
    } else {
        path
    })
}

// Every changed path, and whether it is new to git; refused while a merge
// left a conflict.
fn changed(top: &Path) -> Result<Vec<(String, bool)>, Problem> {
    let out = run(
        top,
        None,
        &[
            "status",
            "--porcelain=v1",
            "-z",
            "--untracked-files=all",
            "--no-renames",
            // A submodule only counts when it is on another commit: what is
            // changed inside it is its own, and no commit here could hold it.
            "--ignore-submodules=dirty",
        ],
        None,
    )?;
    let mut changed = Vec::new();
    for entry in out.split(|&b| b == 0).filter(|e| e.len() > 3) {
        let (xy, path) = entry.split_at(3);
        let path = String::from_utf8_lossy(path).into_owned();
        match &xy[..2] {
            b"??" if !path.ends_with('/') => changed.push((path, true)),
            // A repository inside this one: not this one's to commit.
            b"??" => {}
            b" A" => return Err(Problem::Intended(path)),
            [x, _] if *x != b' ' => return Err(Problem::Staged),
            _ => changed.push((path, false)),
        }
    }
    Ok(changed)
}

// Each tracked path's mode, from the index, which matches HEAD since
// nothing is staged.
fn modes(top: &Path) -> Result<HashMap<String, String>, Problem> {
    let out = run(top, None, &["ls-files", "-s", "-z"], None)?;
    Ok(entries_from(&out)
        .into_iter()
        .map(|(path, (mode, _))| (path, mode))
        .collect())
}

fn entries(top: &Path, index: &Path) -> Result<HashMap<String, (String, String)>, Problem> {
    let out = run(top, Some(index), &["ls-files", "-s", "-z"], None)?;
    Ok(entries_from(&out))
}

// `ls-files -s -z`: "MODE SHA STAGE\tPATH", NUL after each.
fn entries_from(out: &[u8]) -> HashMap<String, (String, String)> {
    let mut map = HashMap::new();
    for entry in out.split(|&b| b == 0) {
        let text = String::from_utf8_lossy(entry);
        let Some((meta, path)) = text.split_once('\t') else {
            continue;
        };
        let mut parts = meta.split(' ');
        if let (Some(mode), Some(sha)) = (parts.next(), parts.next()) {
            map.insert(path.to_string(), (mode.to_string(), sha.to_string()));
        }
    }
    map
}

// The paths among `paths` a `filter` attribute names a filter for (Git LFS,
// say). What HEAD holds of them would only come out through that filter's
// smudge, which may fetch from a remote and write inside `.git`, and the
// plan runs nothing that does: they go whole, like a binary file.
fn filtered(top: &Path, paths: &[&str]) -> Result<HashSet<String>, Problem> {
    if paths.is_empty() {
        return Ok(HashSet::new());
    }
    let mut input = Vec::new();
    for p in paths {
        input.extend_from_slice(p.as_bytes());
        input.push(0);
    }
    let out = run(
        top,
        None,
        &["check-attr", "-z", "--stdin", "filter"],
        Some(&input),
    )?;
    let fields: Vec<String> = out
        .split(|&b| b == 0)
        .map(|f| String::from_utf8_lossy(f).into_owned())
        .collect();
    let (triples, _) = fields.as_chunks::<3>();
    Ok(triples
        .iter()
        .filter(|[_, _, value]| value != "unspecified" && value != "unset")
        .map(|[path, _, _]| path.clone())
        .collect())
}

// The file in HEAD as the working tree would have it (line endings
// converted), or None when it isn't text. Never asked for a filtered file.
fn old_text(top: &Path, path: &str) -> Result<Option<String>, Problem> {
    let spec = format!("HEAD:{path}");
    let out = run(top, None, &["cat-file", "--filters", &spec], None)?;
    Ok(as_text(&out).map(String::from))
}

#[cfg(test)]
mod tests;
