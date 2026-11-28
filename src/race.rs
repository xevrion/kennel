//! Racing one task across several agents: each lane an ordinary tab running
//! the real CLI in its own new Git worktree, all made off one base commit,
//! and "Keep this one" bringing one lane's work into the checkout the race
//! started from. Everything here runs the real git, so its checks and hooks
//! apply; the desktop app calls it off the UI thread. The record of a race
//! lives on its sidebar folder (folders.rs), and what each lane is doing is
//! worked out from its tab (`state`), never stored.
//!
//! Nothing here overwrites anything of yours: worktrees are removed without
//! --force, a branch is deleted only while it still points at the base, and
//! a keep that can't finish leaves the checkout exactly as it was.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde::{Deserialize, Deserializer, Serialize};

use crate::git::{self, Checkout};
use crate::provider::Provider;
use crate::text::mask_secrets;

// Two to four lanes: split view shows four.
pub const LEAST: usize = 2;
pub const MOST: usize = 4;
// The slug a branch takes from the task, in characters.
const SLUG_MAX: usize = 32;

// What a race keeps on its sidebar folder. All of it optional on the way
// in, so a hand-edited record loads as far as it makes sense (lenient).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Race {
    // The task as typed, masked the way receipts mask prompts.
    pub task: String,
    // The checkout the race started from, where a keep goes.
    pub home: PathBuf,
    // The commit every lane's worktree starts from.
    pub base: String,
    // The branch home had out when the race began; none on a detached HEAD.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    // Unix seconds.
    #[serde(default)]
    pub started: u64,
    #[serde(default)]
    pub lanes: Vec<Lane>,
    // The lane kept, by index; none until a keep.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kept: Option<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lane {
    pub branch: String,
    pub path: PathBuf,
    pub agent: Provider,
    // The kennel folder whose variables put this lane on another account,
    // by id; none for the race folder's own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub env: Option<String>,
    // The workspace whose variables put it on another account, by id, for
    // a lane on a workspace's account (`env` is none then).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub space: Option<String>,
    // The sidebar folder the lane's tab starts in, when not the race's own:
    // one inside it carrying `env`'s variables (the desktop app makes it).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
}

impl Race {
    pub fn new(task: &str, home: &Path, base: &str, branch: Option<String>, started: u64) -> Race {
        Race {
            task: mask_secrets(task.trim()),
            home: home.to_path_buf(),
            base: base.to_string(),
            branch,
            started,
            lanes: Vec::new(),
            kept: None,
        }
    }

    // The lane whose worktree is `cwd` or holds it: a tab belongs to a lane
    // by where it runs, wherever it sits in the sidebar.
    pub fn lane_at(&self, cwd: &Path) -> Option<usize> {
        self.lanes.iter().position(|lane| {
            crate::platform::same_path(&lane.path, cwd) || cwd.starts_with(&lane.path)
        })
    }

    // The ref a keep leaves at home's HEAD as it was, so it is always one
    // `git reset --keep` away.
    pub fn before_ref(id: &str) -> String {
        format!("refs/kennel/race/{}/before", ref_part(id))
    }
}

// A folder id as one part of a ref name: only what check-ref-format takes.
fn ref_part(id: &str) -> String {
    let part: String = id
        .chars()
        .map(|c| match c {
            'a'..='z' | 'A'..='Z' | '0'..='9' | '-' | '_' => c,
            _ => '-',
        })
        .collect();
    if part.is_empty() { "race".into() } else { part }
}

// `race` as written, read as far as it makes sense: a record that isn't
// one is no race, a lane without a branch, a path or an agent is left out,
// and a `kept` past the lanes is none. Never an error, so a hand-edited
// record never costs the rest of tabs.json.
pub fn lenient<'de, D: Deserializer<'de>>(de: D) -> Result<Option<Race>, D::Error> {
    let value = Option::<serde_json::Value>::deserialize(de)?;
    Ok(value.and_then(from_value))
}

fn from_value(value: serde_json::Value) -> Option<Race> {
    let mut object = match value {
        serde_json::Value::Object(object) => object,
        _ => return None,
    };
    let lanes = match object.remove("lanes") {
        Some(serde_json::Value::Array(lanes)) => lanes
            .into_iter()
            .filter_map(|lane| serde_json::from_value::<Lane>(lane).ok())
            .filter(|lane| !lane.branch.is_empty() && lane.path.is_absolute())
            .collect(),
        _ => Vec::new(),
    };
    let kept = object.remove("kept");
    let mut race: Race = serde_json::from_value(serde_json::Value::Object(object)).ok()?;
    race.lanes = lanes;
    race.kept = kept
        .and_then(|k| k.as_u64())
        .map(|k| k as usize)
        .filter(|&k| k < race.lanes.len());
    Some(race)
}

// The part of a branch name taken from the task's first line: lowercase
// letters and digits, words joined by `-`, cut at a word.
pub fn slug(task: &str) -> String {
    let line = task.lines().find(|l| !l.trim().is_empty()).unwrap_or("");
    let mut words: Vec<String> = Vec::new();
    let mut word = String::new();
    for c in line.chars().flat_map(char::to_lowercase) {
        if c.is_ascii_alphanumeric() {
            word.push(c);
        } else if !word.is_empty() {
            words.push(std::mem::take(&mut word));
        }
    }
    if !word.is_empty() {
        words.push(word);
    }
    let mut out = String::new();
    for word in words {
        let more = if out.is_empty() { 0 } else { 1 } + word.len();
        if out.len() + more > SLUG_MAX {
            if out.is_empty() {
                out = word[..SLUG_MAX].to_string();
            }
            break;
        }
        if !out.is_empty() {
            out.push('-');
        }
        out.push_str(&word);
    }
    if out.is_empty() { "task".into() } else { out }
}

// The race's branch prefix, prefilled in the dialog.
pub fn prefix(task: &str) -> String {
    format!("race/{}", slug(task))
}

// Each lane's branch: the prefix and its agent's label (`claude`,
// `codex-work`), a repeat numbered from 2.
pub fn lane_branches(prefix: &str, labels: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for (i, label) in labels.iter().enumerate() {
        let label = slug(label);
        let seen = labels[..i].iter().filter(|l| slug(l) == label).count();
        out.push(match seen {
            0 => format!("{prefix}-{label}"),
            n => format!("{prefix}-{label}-{}", n + 1),
        });
    }
    out
}

// The names again, each one `taken` refuses moved on to the next free
// number, never onto another lane's.
pub fn free_branches(names: &[String], taken: impl Fn(&str) -> bool) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for name in names {
        let mut n = 1;
        let mut candidate = name.clone();
        while taken(&candidate) || out.contains(&candidate) || names_later(names, &out, &candidate)
        {
            n += 1;
            candidate = format!("{name}-{n}");
        }
        out.push(candidate);
    }
    out
}

// Whether `candidate` is a later lane's own name, which that lane keeps.
fn names_later(names: &[String], done: &[String], candidate: &str) -> bool {
    names[done.len() + 1..].iter().any(|n| n == candidate)
}

// Whether the repository `dir` is in has a branch `name`.
pub fn has_branch(dir: &Path, name: &str) -> bool {
    let mut git = git::git(dir);
    git.args(["show-ref", "--verify", "--quiet"])
        .arg(format!("refs/heads/{name}"));
    git::run(git).is_ok()
}

// The commit `dir` has out, in full.
pub fn head_commit(dir: &Path) -> Option<String> {
    let out = read(dir, &["rev-parse", "--verify", "HEAD^{commit}"]).ok()?;
    let sha = String::from_utf8_lossy(&out).trim().to_string();
    (!sha.is_empty()).then_some(sha)
}

// Whether `dir` has changes git would show: tracked or untracked files
// that aren't ignored. The new tab dialog says they aren't in the race.
pub fn has_changes(dir: &Path) -> bool {
    read(dir, &["status", "--porcelain", "-z"]).is_ok_and(|out| !out.is_empty())
}

// A lane git refused to make, and what it said.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refused {
    pub lane: usize,
    pub message: String,
}

// Every lane's worktree, made in `home` from `base`, one after another.
// All or nothing: when one fails, the ones made before it are removed
// (fresh, so git agrees without --force) and their branches deleted (each
// still at the base, so no commit goes), and what git said comes back with
// the lane it was about.
pub fn make(home: &Path, base: &str, lanes: &[(String, PathBuf)]) -> Result<(), Refused> {
    for (i, (branch, path)) in lanes.iter().enumerate() {
        // git makes the branch before the folder, so a folder it can't
        // make leaves a branch behind: that one goes too, unless it was
        // there before (then git refused it, and it isn't the race's).
        let existed = has_branch(home, branch);
        if let Err(message) = git::add_worktree(home, branch, path, base) {
            if !existed {
                let _ = delete_branch_at(home, branch, base);
            }
            for (branch, path) in lanes[..i].iter().rev() {
                let _ = git::remove_worktree(home, path);
                let _ = delete_branch_at(home, branch, base);
            }
            return Err(Refused { lane: i, message });
        }
    }
    Ok(())
}

// `git update-ref -d refs/heads/BRANCH BASE`: the branch goes only while it
// still points at `base`, checked by git as it deletes, so a commit made
// on it a moment ago is never lost.
fn delete_branch_at(dir: &Path, branch: &str, base: &str) -> Result<(), String> {
    git::check_branch(branch).map_err(str::to_string)?;
    let mut git = git::git(dir);
    git.args(["update-ref", "-d"])
        .arg(format!("refs/heads/{branch}"))
        .arg(base);
    git::run(git)
}

// What a lane changed against the base: what "Keep this one" would bring.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Changes {
    pub files: Vec<Changed>,
    // Commits on its branch since the base.
    pub commits: usize,
    // Files its worktree has changed since its own last commit, untracked
    // ones that aren't ignored among them.
    pub uncommitted: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Changed {
    // From the worktree's top, with `/`.
    pub path: String,
    pub did: Did,
    // None for a binary file.
    pub lines: Option<(usize, usize)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Did {
    Added,
    Edited,
    Deleted,
}

impl Changes {
    pub fn lines(&self) -> (usize, usize) {
        self.files
            .iter()
            .filter_map(|f| f.lines)
            .fold((0, 0), |(a, r), (x, y)| (a + x, r + y))
    }

    pub fn count(&self, did: Did) -> usize {
        self.files.iter().filter(|f| f.did == did).count()
    }

    pub fn is_empty(&self) -> bool {
        self.files.is_empty() && self.commits == 0 && self.uncommitted == 0
    }
}

// Read only: `git diff --numstat BASE` in the lane's worktree, plus the
// untracked files that aren't ignored, its commits since the base and
// whether it has anything uncommitted. Works whether or not undo is on.
pub fn changes(lane: &Path, base: &str) -> Result<Changes, String> {
    let kinds = read(
        lane,
        &["diff", "--no-renames", "--name-status", "-z", base, "--"],
    )?;
    let numbers = read(
        lane,
        &["diff", "--no-renames", "--numstat", "-z", base, "--"],
    )?;
    let mut lines: BTreeMap<String, Option<(usize, usize)>> = BTreeMap::new();
    for record in numbers.split(|&b| b == 0).filter(|r| !r.is_empty()) {
        let text = String::from_utf8_lossy(record);
        let mut parts = text.splitn(3, '\t');
        let (added, removed, path) = (parts.next(), parts.next(), parts.next());
        if let (Some(a), Some(r), Some(path)) = (added, removed, path) {
            let counted = a.parse().ok().zip(r.parse().ok());
            lines.insert(path.to_string(), counted);
        }
    }
    let mut files = Vec::new();
    let mut fields = kinds.split(|&b| b == 0).filter(|r| !r.is_empty());
    while let (Some(kind), Some(path)) = (fields.next(), fields.next()) {
        let path = String::from_utf8_lossy(path).into_owned();
        let did = match kind.first() {
            Some(b'A') => Did::Added,
            Some(b'D') => Did::Deleted,
            _ => Did::Edited,
        };
        let counted = lines.get(&path).copied().flatten();
        files.push(Changed {
            path,
            did,
            lines: counted,
        });
    }
    for path in untracked(lane)? {
        let counted = text_lines(&lane.join(&path)).map(|n| (n, 0));
        files.push(Changed {
            path,
            did: Did::Added,
            lines: counted,
        });
    }
    files.sort_by(|a, b| a.path.cmp(&b.path));
    let commits = git::commits_between(lane, base, "HEAD").unwrap_or(0);
    let uncommitted = read(lane, &["status", "--porcelain", "--no-renames", "-z"])?
        .split(|&b| b == 0)
        .filter(|r| r.len() > 3 && r[2] == b' ')
        .count();
    Ok(Changes {
        files,
        commits,
        uncommitted,
    })
}

// The untracked files git shows, from the worktree's top.
fn untracked(dir: &Path) -> Result<Vec<String>, String> {
    let out = read(dir, &["ls-files", "--others", "--exclude-standard", "-z"])?;
    Ok(out
        .split(|&b| b == 0)
        .filter(|r| !r.is_empty())
        .map(|r| String::from_utf8_lossy(r).into_owned())
        .collect())
}

// A text file's lines, None for one that reads as binary (a zero byte in
// its first 8 KB, as git judges it) or can't be read.
fn text_lines(path: &Path) -> Option<usize> {
    let bytes = fs::read(path).ok()?;
    if bytes[..bytes.len().min(8000)].contains(&0) {
        return None;
    }
    let newlines = bytes.iter().filter(|&&b| b == b'\n').count();
    Some(newlines + usize::from(!bytes.is_empty() && !bytes.ends_with(b"\n")))
}

// One file's diff against the base, as git prints it, for the compare
// view's diff pane. An untracked file is shown as all added.
pub fn diff(lane: &Path, base: &str, file: &str) -> Result<String, String> {
    let out = read(lane, &["diff", "--no-renames", base, "--", file])?;
    if !out.is_empty() {
        return Ok(String::from_utf8_lossy(&out).into_owned());
    }
    let path = lane.join(file);
    let mut text = String::new();
    let mut head = Vec::new();
    let opened = fs::File::open(&path).map_err(|e| e.to_string())?;
    opened
        .take(256 * 1024)
        .read_to_end(&mut head)
        .map_err(|e| e.to_string())?;
    if head[..head.len().min(8000)].contains(&0) {
        return Ok(format!("Binary file {file} added\n"));
    }
    text.push_str(&format!("new file {file}\n"));
    for line in String::from_utf8_lossy(&head).lines() {
        text.push('+');
        text.push_str(line);
        text.push('\n');
    }
    Ok(text)
}

// Why a keep can't go ahead in home.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Blocked {
    // It has uncommitted changes to tracked files.
    Changes,
    // A merge, rebase, cherry-pick or revert is halfway.
    Halfway(&'static str),
    // It isn't a checkout any more.
    Gone,
}

// Whether home can take a keep: no uncommitted change to a tracked file
// (untracked ones stay as they are) and nothing halfway. Nothing in home is
// ever overwritten.
pub fn home_ready(home: &Path) -> Result<(), Blocked> {
    let checkout = Checkout::find(home).ok_or(Blocked::Gone)?;
    for (file, what) in [
        ("MERGE_HEAD", "a merge"),
        ("CHERRY_PICK_HEAD", "a cherry-pick"),
        ("REVERT_HEAD", "a revert"),
        ("rebase-merge", "a rebase"),
        ("rebase-apply", "a rebase"),
    ] {
        if checkout.git_dir.join(file).exists() {
            return Err(Blocked::Halfway(what));
        }
    }
    let status = read(
        home,
        &["status", "--porcelain", "-z", "--untracked-files=no"],
    )
    .map_err(|_| Blocked::Gone)?;
    if !status.is_empty() {
        return Err(Blocked::Changes);
    }
    Ok(())
}

// What to bring over, the confirm's two boxes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Keep {
    pub commits: bool,
    pub changes: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Kept {
    pub commits: usize,
    // Files the uncommitted changes touched, left uncommitted in home.
    pub files: usize,
    // Where home's HEAD was, `refs/kennel/race/ID/before`.
    pub before: String,
}

impl Kept {
    // The command that takes the keep back, said only where one does:
    // `reset --keep` takes back kennel's commits, but it leaves applied
    // changes where they are, and refuses outright when a file it would
    // reset has them.
    pub fn undo(&self) -> Option<String> {
        (self.commits > 0 && self.files == 0).then(|| format!("git reset --keep {}", self.before))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeepFailed {
    Blocked(Blocked),
    // A lane of this race was kept already: a second keep would move the
    // ref that marks where home was before the first.
    AlreadyKept,
    // The cherry-pick stopped on this commit (its short id and subject);
    // it was aborted.
    Conflict(String),
    // The uncommitted changes don't apply; git's line, which names the
    // file. The commits picked before were taken back.
    Refused(String),
    // A commit to pick, or the uncommitted changes, would write over or
    // delete this file, which home has on disk without tracking it (an
    // ignored .env, say), or which sits in a folder of home's the lane makes
    // a file: git would do it without a word, and a failed keep's reset
    // could then delete it. Nothing was kept.
    Overwrites(String),
    // The uncommitted changes rename a file to this name, changing only its
    // case, which git apply can't do on a disk that ignores case. Committed,
    // the rename keeps. The commits picked before were taken back.
    CaseRenamed(String),
    // The lane renamed a file or folder to this name, changing only its
    // case, without git mv, and didn't commit it: on a disk that ignores
    // case git sees no change, and the keep would drop the rename. Nothing
    // was kept.
    CaseMoved(String),
    // The lane merged other work in, and picking its own commits wouldn't
    // bring what the merge did; nothing was kept.
    Merged,
    // A keep that failed for `why`, whose commits git then wouldn't take
    // back (git's line): home is left with them, at `before` + those.
    NotPutBack { why: Box<KeepFailed>, said: String },
    Git(String),
}

// "Keep this one": the lane's commits since the base that home doesn't
// have yet cherry-picked onto what home has out, then its uncommitted
// changes (tracked, untracked and deleted files, binary ones too) applied
// and left uncommitted. Before anything is written,
// `refs/kennel/race/ID/before` marks home's HEAD; a race keeps once, so a
// second keep never moves it. When any step fails, home is put back exactly
// as it was: the cherry-pick aborted, kennel's own new commits taken back
// with `reset --keep`, and the mark removed.
pub fn keep(
    home: &Path,
    id: &str,
    base: &str,
    lane: &Lane,
    what: Keep,
) -> Result<Kept, KeepFailed> {
    home_ready(home).map_err(KeepFailed::Blocked)?;
    let before_sha =
        head_commit(home).ok_or_else(|| KeepFailed::Git("No commit in home".into()))?;
    let before = Race::before_ref(id);
    if read(home, &["rev-parse", "--verify", "--quiet", &before]).is_ok() {
        return Err(KeepFailed::AlreadyKept);
    }
    // The empty old value: git writes the mark only while there is none.
    let mut mark = git::git(home);
    mark.args(["update-ref", &before, &before_sha, ""]);
    git::run(mark).map_err(|_| KeepFailed::AlreadyKept)?;
    let result = keep_marked(home, base, lane, what, &before_sha);
    match result {
        Ok((commits, files)) => Ok(Kept {
            commits,
            files,
            before,
        }),
        Err(failed) => {
            let mut unmark = git::git(home);
            unmark.args(["update-ref", "-d", &before, &before_sha]);
            let _ = git::run(unmark);
            Err(failed)
        }
    }
}

// keep, once home's HEAD is marked: the commits picked and the files the
// changes touched.
fn keep_marked(
    home: &Path,
    base: &str,
    lane: &Lane,
    what: Keep,
    before_sha: &str,
) -> Result<(usize, usize), KeepFailed> {
    // Read the lane before home is touched, so nothing it does meanwhile
    // gets half in.
    let (patch, patched) = match what.changes {
        true => uncommitted_patch(&lane.path).map_err(KeepFailed::Git)?,
        false => (Vec::new(), Vec::new()),
    };
    if what.changes
        && let Some(name) = case_moved(&lane.path).map_err(KeepFailed::Git)?
    {
        return Err(KeepFailed::CaseMoved(name));
    }
    let tip = head_commit(&lane.path)
        .ok_or_else(|| KeepFailed::Git(format!("Can't read {}", lane.branch)))?;
    let picks = match what.commits {
        true => picks(home, base, &tip).map_err(KeepFailed::Git)?,
        false => Vec::new(),
    };
    let merged = what.commits && merges(home, base, &tip).map_err(KeepFailed::Git)?;
    // Picking a merge's sides can't bring what it changed itself, so a
    // lane that merged keeps only when it holds all of home already: then
    // what the picks leave has to be the lane's tip exactly.
    if merged && !is_ancestor(home, before_sha, &tip) {
        return Err(KeepFailed::Merged);
    }
    if let Some(file) = overwrites(home, &picks).map_err(KeepFailed::Git)? {
        return Err(KeepFailed::Overwrites(file));
    }
    if !picks.is_empty() {
        let mut pick = git::git(home);
        // --allow-empty keeps a commit the lane made empty; one that only
        // empties now is one home has in another form, and stops the pick.
        pick.args(["cherry-pick", "--allow-empty"]).args(&picks);
        if let Err(said) = git::run(pick) {
            let stopped = stopped_on(home).unwrap_or(said);
            let mut abort = git::git(home);
            abort.args(["cherry-pick", "--abort"]);
            let _ = git::run(abort);
            return Err(put_back(home, before_sha, KeepFailed::Conflict(stopped)));
        }
    }
    if merged && read(home, &["diff", "--quiet", "HEAD", &tip, "--"]).is_err() {
        return Err(put_back(home, before_sha, KeepFailed::Merged));
    }
    let mut files = 0;
    if !patch.is_empty() {
        // `git apply` refuses to add a file that is there already, but
        // changes or deletes one whatever is on disk, tracked or not. So
        // every file the patch touches is checked against home as the
        // picks left it.
        let found = match listed(&patched) {
            Err(odd) => Some(odd),
            Ok(names) => endangered(home, &names).map_err(KeepFailed::Git)?,
        };
        if let Some(file) = found {
            return Err(put_back(home, before_sha, KeepFailed::Overwrites(file)));
        }
        files = patch_files(&patch);
        let applied = apply(home, &patch, true).and_then(|()| apply(home, &patch, false));
        if let Err(said) = applied {
            let why = match case_renamed(&patch) {
                Some(name) => KeepFailed::CaseRenamed(name),
                None => KeepFailed::Refused(said),
            };
            return Err(put_back(home, before_sha, why));
        }
    }
    Ok((picks.len(), files))
}

// The lane's commits since the base that a keep cherry-picks into home,
// oldest first: none home has already, by id or as the same change (a lane
// that rebased onto home, or merged it, has home's own), and no merges.
pub fn picks(home: &Path, base: &str, tip: &str) -> Result<Vec<String>, String> {
    let range = format!("HEAD...{tip}");
    let not_base = format!("^{base}");
    let out = read(
        home,
        &[
            "rev-list",
            "--reverse",
            "--right-only",
            "--cherry-pick",
            "--no-merges",
            &range,
            &not_base,
            "--",
        ],
    )?;
    Ok(String::from_utf8_lossy(&out)
        .split_whitespace()
        .map(str::to_string)
        .collect())
}

// The first file one of `picks` writes (adds, changes or renames to) that
// a cherry-pick would write over or delete without a word, as
// `endangered` says. A changed one counts too: when home has stopped
// tracking a file the lane changed, the cherry-pick stops on a
// modify/delete conflict after it has written the lane's copy over yours,
// and the abort then deletes it.
fn overwrites(home: &Path, picks: &[String]) -> Result<Option<String>, String> {
    if picks.is_empty() {
        return Ok(None);
    }
    let mut args = vec![
        "log",
        "--no-walk=unsorted",
        "--format=",
        "--name-only",
        "-z",
        // Everything but deletes; with --no-renames a rename is an add.
        "--diff-filter=d",
        "--no-renames",
    ];
    args.extend(picks.iter().map(String::as_str));
    args.push("--");
    let out = read(home, &args)?;
    match listed(&out) {
        Err(odd) => Ok(Some(odd)),
        Ok(names) => endangered(home, &names),
    }
}

// The names in git's -z list of paths, each once. A name that isn't UTF-8
// can't be looked for on disk, so it comes back as the error, to count as
// there.
fn listed(out: &[u8]) -> Result<Vec<String>, String> {
    let mut names: Vec<String> = Vec::new();
    for raw in out.split(|&b| b == 0) {
        // `log`'s list for each commit starts on a line of its own.
        let raw = raw.strip_prefix(b"\n").unwrap_or(raw);
        if raw.is_empty() {
            continue;
        }
        let Ok(name) = std::str::from_utf8(raw) else {
            return Err(String::from_utf8_lossy(raw).into_owned());
        };
        if !names.iter().any(|n| n == name) {
            names.push(name.to_string());
        }
    }
    Ok(names)
}

// The first of `names` (paths from the checkout's top, with /) that git
// would write over or delete in home without a word: one home has on disk
// but doesn't track at HEAD, or that sits under a file or link home doesn't
// track (git refuses to write over an untracked file only when it adds it,
// and over an ignored one never), or, where home has a folder, the first
// untracked or ignored file in it, which making that path a file would
// delete. Each is looked up as home's disk spells it, and counts as
// tracked when HEAD has it by that spelling or by the lane's: on a disk
// that ignores case the two are one file, and git status is clean when
// the disk and HEAD spell it differently (a rename in a file manager, or
// HEAD's Docs/a and docs/b in one folder). What comes back is the disk's
// spelling, a file HEAD has in neither.
fn endangered(home: &Path, names: &[String]) -> Result<Option<String>, String> {
    let mut listings = BTreeMap::new();
    // (home's spelling, the lane's) of each path found.
    let mut there: Vec<(String, String)> = Vec::new();
    for name in names {
        let Some((found, theirs)) = on_disk(home, name, &mut listings) else {
            continue;
        };
        if fs::symlink_metadata(home.join(&found)).is_ok_and(|m| m.is_dir()) {
            if let Some(file) = untracked_in(home, &found)? {
                return Ok(Some(file));
            }
            continue;
        }
        if !there.iter().any(|(f, _)| *f == found) {
            there.push((found, theirs));
        }
    }
    if there.is_empty() {
        return Ok(None);
    }
    // Of those, the ones home's HEAD has are tracked: git merges with them,
    // or stops, as with any other file.
    let mut ls = git::git(home);
    ls.env("GIT_LITERAL_PATHSPECS", "1")
        .args(["ls-tree", "-z", "--name-only", "HEAD", "--"])
        .args(there.iter().flat_map(|(f, t)| [f, t]));
    let tracked = output(ls)?;
    let tracked: Vec<&[u8]> = tracked.split(|&b| b == 0).collect();
    let has = |name: &String| tracked.contains(&name.as_bytes());
    Ok(there
        .into_iter()
        .find(|(found, theirs)| !has(found) && !has(theirs))
        .map(|(found, _)| found))
}

// The first file or folder in home's `folder` that home doesn't track,
// ignored ones too. A folder that is all untracked comes back whole, and an
// empty one not at all, as nothing would be lost with it.
fn untracked_in(home: &Path, folder: &str) -> Result<Option<String>, String> {
    let mut ls = git::git(home);
    ls.env("GIT_LITERAL_PATHSPECS", "1")
        .args([
            "ls-files",
            "-z",
            "--others",
            "--directory",
            "--no-empty-directory",
            "--",
        ])
        .arg(format!("{folder}/"));
    let out = output(ls)?;
    Ok(out
        .split(|&b| b == 0)
        .find(|raw| !raw.is_empty())
        .map(|raw| String::from_utf8_lossy(raw).into_owned()))
}

// `name` (a path from the checkout's top, with /) if home has something
// there, else the first folder on its way that is a file or a link: spelled
// as home's disk has it, and as `name` has it. `listings` keeps the folders
// read so far.
fn on_disk(
    home: &Path,
    name: &str,
    listings: &mut BTreeMap<String, Vec<String>>,
) -> Option<(String, String)> {
    let parts: Vec<&str> = name.split('/').collect();
    let mut at = String::new();
    let mut theirs = String::new();
    for (i, part) in parts.iter().enumerate() {
        let path = joined(&at, part);
        let meta = fs::symlink_metadata(home.join(&path)).ok()?;
        let spelled = spelled(home, &at, part, listings);
        at = joined(&at, &spelled);
        theirs = joined(&theirs, part);
        if i + 1 < parts.len() && !meta.is_dir() {
            return Some((at, theirs));
        }
    }
    Some((at, theirs))
}

fn joined(folder: &str, name: &str) -> String {
    match folder {
        "" => name.to_string(),
        _ => format!("{folder}/{name}"),
    }
}

// `part`, which home's `folder` has, as the folder's listing spells it.
// Only a disk that ignores case finds a name the listing spells another
// way: on one that doesn't, the listing has `part` exactly, and that is
// always the answer. A name the listing has in no case (one the disk
// changed in another way) stays as it is.
fn spelled(
    home: &Path,
    folder: &str,
    part: &str,
    listings: &mut BTreeMap<String, Vec<String>>,
) -> String {
    let listing = listings.entry(folder.to_string()).or_insert_with(|| {
        fs::read_dir(home.join(folder))
            .map(|list| {
                list.flatten()
                    .filter_map(|e| e.file_name().into_string().ok())
                    .collect()
            })
            .unwrap_or_default()
    });
    if listing.iter().any(|n| n == part) {
        return part.to_string();
    }
    let lower = part.to_lowercase();
    let mut alike = listing.iter().filter(|n| n.to_lowercase() == lower);
    match (alike.next(), alike.next()) {
        (Some(only), None) => only.clone(),
        _ => part.to_string(),
    }
}

// The first file or folder in `lane` whose name its disk spells otherwise
// than its index does, and than any path in the index does: one renamed
// changing only its case without git mv, which git can't see on a disk
// that ignores case. A disk that doesn't never finds a file by the index's
// name in another spelling, and a spelling some other path in the index
// has (HEAD's Docs/a and docs/b, one folder Docs on disk) is no rename.
fn case_moved(lane: &Path) -> Result<Option<String>, String> {
    let out = read(lane, &["ls-files", "-z"])?;
    let mut known: BTreeSet<String> = BTreeSet::new();
    let mut names: Vec<&str> = Vec::new();
    for raw in out.split(|&b| b == 0).filter(|raw| !raw.is_empty()) {
        let Ok(name) = std::str::from_utf8(raw) else {
            continue;
        };
        let mut at = String::new();
        for part in name.split('/') {
            at = joined(&at, part);
            known.insert(at.clone());
        }
        names.push(name);
    }
    let mut listings = BTreeMap::new();
    for name in names {
        if fs::symlink_metadata(lane.join(name)).is_err() {
            continue;
        }
        let mut at = String::new();
        for part in name.split('/') {
            let spelled = spelled(lane, &at, part, &mut listings);
            let theirs = joined(&at, &spelled);
            if spelled != part && !known.contains(&theirs) {
                return Ok(Some(theirs));
            }
            at = joined(&at, part);
        }
    }
    Ok(None)
}

// The name a file is renamed to in `patch` when the patch deletes a file
// and adds one whose name differs from it only in case. git apply can't
// do that on a disk that ignores case: the new name is "already there".
fn case_renamed(patch: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(patch);
    let mut added: Vec<&str> = Vec::new();
    let mut deleted: Vec<&str> = Vec::new();
    let mut file = None;
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("diff --git a/") {
            // "a/NAME b/NAME": the same name twice, as renames are off.
            let half = (rest.len().saturating_sub(3)) / 2;
            file = rest
                .get(..half)
                .filter(|name| rest.get(half..) == Some(&format!(" b/{name}")[..]));
        } else if let Some(name) = file {
            if line.starts_with("new file mode ") {
                added.push(name);
            } else if line.starts_with("deleted file mode ") {
                deleted.push(name);
            }
        }
    }
    added
        .into_iter()
        .find(|new| {
            deleted
                .iter()
                .any(|old| old != new && old.to_lowercase() == new.to_lowercase())
        })
        .map(str::to_string)
}

// Whether the lane merged anything in since the base that home doesn't
// have.
fn merges(home: &Path, base: &str, tip: &str) -> Result<bool, String> {
    let out = read(
        home,
        &[
            "rev-list",
            "--count",
            "--merges",
            tip,
            "^HEAD",
            &format!("^{base}"),
            "--",
        ],
    )?;
    Ok(String::from_utf8_lossy(&out).trim() != "0")
}

fn is_ancestor(dir: &Path, ancestor: &str, of: &str) -> bool {
    read(dir, &["merge-base", "--is-ancestor", ancestor, of]).is_ok()
}

// Home back at `sha`, which only kennel's cherry-picked commits moved it
// off, after a keep failed for `why`. `--keep` refuses to touch a file
// changed since, so nothing of yours can go with it; when it refuses, the
// failure says so instead of that nothing changed.
fn put_back(home: &Path, sha: &str, why: KeepFailed) -> KeepFailed {
    if head_commit(home).as_deref() == Some(sha) {
        return why;
    }
    let mut reset = git::git(home);
    reset.args(["reset", "--keep", sha]);
    match git::run(reset) {
        Ok(()) => why,
        Err(said) => KeepFailed::NotPutBack {
            why: Box::new(why),
            said,
        },
    }
}

// The commit a stopped cherry-pick is on: "a1b2c3d fix the redirect".
fn stopped_on(home: &Path) -> Option<String> {
    let out = read(
        home,
        &["log", "-1", "--format=%h %s", "CHERRY_PICK_HEAD", "--"],
    )
    .ok()?;
    let line = String::from_utf8_lossy(&out).trim().to_string();
    (!line.is_empty()).then_some(line)
}

// The lane's uncommitted changes against its own HEAD as one binary patch,
// untracked files that aren't ignored included, and git's -z list of the
// paths it touches, deletes too. Read through an index of kennel's own, so
// the lane's index and files stay as they are.
fn uncommitted_patch(lane: &Path) -> Result<(Vec<u8>, Vec<u8>), String> {
    let (scratch, git_dir) = tempfile_path(lane)?;
    let index = scratch.join("index");
    // Unsplit: a split index writes shared ones into the lane's git
    // folder, and the clean-up of old ones that comes with it could take
    // the one the lane's own index reads.
    let with_index = |args: &[&str]| -> Result<Vec<u8>, String> {
        let mut git = git::git(lane);
        git.env("GIT_INDEX_FILE", &index)
            .args(["-c", "core.splitIndex=false"])
            .args(args);
        output(git)
    };
    let result = (|| {
        // From a copy of the lane's own index, so a rename the lane staged
        // that changes only a name's case stays one: on a disk that ignores
        // case, `add -A` from HEAD's files would find the old name still
        // there and drop it.
        let own = git_dir.join("index");
        if copy_index(&own, &index).is_err() {
            with_index(&["read-tree", "HEAD"])?;
        }
        with_index(&["add", "-A", "--", "."])?;
        let patch = with_index(&["diff", "--cached", "--binary", "--no-renames", "HEAD"])?;
        let names = with_index(&[
            "diff",
            "--cached",
            "--name-only",
            "-z",
            "--no-renames",
            "HEAD",
        ])?;
        Ok((patch, names))
    })();
    let _ = fs::remove_dir_all(&scratch);
    result
}

// The index copied with its own modified time. Git trusts a file whose
// size and times match its entry only when the file is older than the
// index; one changed in the same second as the index was written, to the
// same size, it reads again. A copy made later would make that file look
// older and its change unseen.
fn copy_index(own: &Path, copy: &Path) -> std::io::Result<()> {
    fs::copy(own, copy)?;
    let written = fs::metadata(own)?.modified()?;
    fs::OpenOptions::new()
        .write(true)
        .open(copy)?
        .set_modified(written)
}

// A folder of kennel's own inside the lane's git folder, for the index,
// and that git folder.
fn tempfile_path(lane: &Path) -> Result<(PathBuf, PathBuf), String> {
    let checkout = Checkout::find(lane).ok_or("That lane isn't a Git checkout any more")?;
    let dir = checkout
        .git_dir
        .join(format!("kennel-race-{}", uuid::Uuid::new_v4().simple()));
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok((dir, checkout.git_dir))
}

// How many files a patch touches.
fn patch_files(patch: &[u8]) -> usize {
    String::from_utf8_lossy(patch)
        .lines()
        .filter(|l| l.starts_with("diff --git "))
        .count()
}

// `git apply` of `patch` in home, from stdin; `check` only says whether it
// would apply. A plain apply is all or nothing: a patch that doesn't fit
// writes no file.
fn apply(home: &Path, patch: &[u8], check: bool) -> Result<(), String> {
    use std::io::Write;
    let mut git = git::git(home);
    git.arg("apply");
    if check {
        git.arg("--check");
    }
    git.arg("-").stdin(Stdio::piped());
    let mut child = git.spawn().map_err(|e| format!("Couldn't run Git: {e}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(patch);
    }
    let out = child
        .wait_with_output()
        .map_err(|e| format!("Couldn't run Git: {e}"))?;
    match out.status.success() {
        true => Ok(()),
        false => Err(git::message(&String::from_utf8_lossy(&out.stderr))),
    }
}

// What tidying up would do with a lane, read before the question asks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tidy {
    // Its worktree folder is gone already.
    pub gone: bool,
    // Uncommitted or untracked files: it can't be ticked.
    pub uncommitted: usize,
    // Commits on its branch since the base: its branch stays.
    pub commits: usize,
}

impl Tidy {
    pub fn removable(&self) -> bool {
        !self.gone && self.uncommitted == 0
    }
}

pub fn tidy_check(lane: &Lane, base: &str) -> Tidy {
    if !lane.path.is_dir() {
        return Tidy {
            gone: true,
            uncommitted: 0,
            commits: 0,
        };
    }
    let uncommitted = read(&lane.path, &["status", "--porcelain", "--no-renames", "-z"])
        .map(|out| out.split(|&b| b == 0).filter(|r| r.len() > 3).count())
        .unwrap_or(usize::MAX);
    let commits = git::commits_between(&lane.path, base, "HEAD").unwrap_or(usize::MAX);
    Tidy {
        gone: false,
        uncommitted,
        commits,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Removed {
    pub branch_deleted: bool,
}

// A lane's worktree removed by `git worktree remove`, without --force, so
// git refuses one with changes or untracked files, and that refusal comes
// back as it is. Its branch goes too, only while it still points at the
// base; one with commits stays.
pub fn remove(home: &Path, lane: &Lane, base: &str) -> Result<Removed, String> {
    if lane.path.exists() {
        git::remove_worktree(home, &lane.path)?;
    }
    let branch_deleted = delete_branch_at(home, &lane.branch, base).is_ok();
    Ok(Removed { branch_deleted })
}

// What a lane is doing, worked out from its tab and its folder every time
// it is shown; only "kept" is stored.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    // Its worktree is being made, or its tab waits for undo's first copy.
    Starting,
    // Its agent is in a turn.
    Running,
    // Its agent finished a turn and waits on you.
    Done,
    // Its program exited without a turn ending, or its tab failed to
    // start, and why.
    Failed(String),
    // Its tab was closed; the worktree and transcript are still there.
    Closed,
    // Its worktree folder is gone.
    Gone,
    Kept,
    SetAside,
}

impl State {
    pub fn label(&self) -> &str {
        match self {
            State::Starting => "starting",
            State::Running => "running",
            State::Done => "done",
            State::Failed(_) => "failed",
            State::Closed => "closed",
            State::Gone => "gone",
            State::Kept => "kept",
            State::SetAside => "set aside",
        }
    }

    // Whether it is over, for "all 3 done".
    pub fn finished(&self) -> bool {
        matches!(self, State::Done | State::Failed(_))
    }

    // Whether the compare view can read it.
    pub fn compares(&self) -> bool {
        !matches!(self, State::Gone)
    }
}

// What kennel knows of a lane's tab.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Seen {
    // No tab runs in the lane's folder.
    NoTab,
    // Waiting for undo's first copy, or launched with nothing heard yet.
    Starting,
    Working,
    // Not at work: `finished` when a turn has ended since it started, or
    // it was started before this run of kennel with a session.
    Quiet { finished: bool },
    Exited { finished: bool },
    Failed(String),
}

// The lane's state from what is seen of it, whether its worktree is there,
// and the race's kept lane. `made` is false while kennel is still making
// the worktrees. A lane from a kennel that stopped halfway has no tab and
// was never started: the caller sees it as Failed with that said.
pub fn state(lane: usize, kept: Option<usize>, there: bool, made: bool, seen: &Seen) -> State {
    if !made {
        return State::Starting;
    }
    if !there {
        return State::Gone;
    }
    match kept {
        Some(k) if k == lane => return State::Kept,
        Some(_) => return State::SetAside,
        None => {}
    }
    match seen {
        Seen::NoTab => State::Closed,
        Seen::Starting => State::Starting,
        Seen::Working => State::Running,
        Seen::Quiet { finished: true } | Seen::Exited { finished: true } => State::Done,
        Seen::Quiet { finished: false } => State::Running,
        Seen::Exited { finished: false } => {
            State::Failed("It exited before it finished a turn".into())
        }
        Seen::Failed(why) => State::Failed(why.clone()),
    }
}

// "2 of 3 done", for the race folder's row.
pub fn tally(states: &[State]) -> String {
    let done = states.iter().filter(|s| s.finished()).count();
    match (done, states.len()) {
        (_, 0) => String::new(),
        (d, n) if d == n => format!("all {n} done"),
        (d, n) => format!("{d} of {n} done"),
    }
}

// Runs git with its output piped, and returns stdout.
fn read(dir: &Path, args: &[&str]) -> Result<Vec<u8>, String> {
    let mut git = git::git(dir);
    git.args(args);
    output(git)
}

fn output(mut git: Command) -> Result<Vec<u8>, String> {
    git.stdout(Stdio::piped());
    let out = git.output().map_err(|e| format!("Couldn't run Git: {e}"))?;
    if out.status.success() {
        Ok(out.stdout)
    } else {
        Err(git::message(&String::from_utf8_lossy(&out.stderr)))
    }
}

#[cfg(test)]
mod tests;
