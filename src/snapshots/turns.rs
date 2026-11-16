//! One agent turn, between the copy taken as it went to work and the one
//! taken as it ended (Why::TurnEnded): what it changed, for the turn's
//! receipt, and undoing only that. "Undo this turn" puts back, from the
//! turn's first copy, only the paths that differ between the two copies,
//! and of those only the ones still as the turn left them. A path changed
//! again since, by you or another agent, is listed and left alone. What
//! another tab changed in the same folder during the turn is in the turn's
//! copies too, so the receipt counts it: the copies can't tell who wrote a
//! file. The undo leaves alone what a whole turn of another session, both
//! of its copies taken while this turn ran, changed: putting that back
//! would take back the other tab's work, and leaving it in place at worst
//! leaves some of this turn's. Anything else another tab changed, before
//! its first copy or after its last, or with no copies of its own, as a
//! shell's, the undo takes back like the turn's own.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io;
use std::path::Path;
use std::time::UNIX_EPOCH;

use super::restore::Pick;
use super::walk::{self, Entry, Files};
use super::{Diff, Error, Options, Plan, Snapshot, Store, Why, diff, same_owner};

pub struct TurnPlan {
    // A restore from the turn's first copy of only what the turn changed.
    pub plan: Plan,
    // What the turn changed, its first copy to its last.
    pub turn: Diff,
    // Paths the turn changed that changed again since.
    pub changed_since: Vec<String>,
}

// Why a path the turn changed is left out of its undo.
pub const CHANGED_SINCE: &str = "changed since the turn ended";
pub const IN_THE_WAY: &str = "a file the turn never touched is in it or in its way now";
pub const THERE_BEFORE: &str = "it was there before the turn began, and its first copy left it out";
pub const OTHER_TURN: &str = "a turn in another tab changed it while this one ran";

// Why a turn has no receipt or undo.
pub const START_GONE: &str = "the copy from when this turn began is gone";
pub const LATE_START: &str = "the copy from when this turn began was taken after the agent \
     had started, so it may hold some of the turn's changes already";
pub const LATE_END: &str = "the copy from when this turn ended was taken after the agent \
     had gone back to work, so it may hold some of the next turn's changes";
pub const SLOW_START: &str = "a file changed while the copy from when this turn began was \
     still reading the folder, so it may hold some of the turn's changes already";

impl Store {
    // The copy the turn that `end` ended began from: the newest older copy
    // taken as the same session (or, with none, the same tab) started or
    // went to work. Refused, with why, when the turn's first copy is gone,
    // or another turn of that session ended in between, which means it was
    // never taken, or it was taken late: begun after the agent had gone to
    // work, it may hold some of the turn's changes already, which the
    // receipt would leave out and its undo leave in place. A copy that began
    // on time can still be slow to read a big folder while the agent works:
    // one holding a file changed in a later millisecond than it began is
    // refused the same way. A file deleted in that time leaves no such
    // sign. An end taken late, after the agent went back to work, may hold
    // some of the next turn, which the receipt would count and its undo put
    // back: it is refused too. A copy taken as the tab started or woke can
    // be hours older than the turn: it stands in for the turn's start only
    // when no copy of another session, or of none, lies between it and the
    // end, since what was done before such a copy was not this turn's.
    pub fn turn_start(&self, end: &Snapshot) -> Result<Snapshot, &'static str> {
        if end.label.late {
            return Err(LATE_END);
        }
        let ours = |s: &Snapshot| match (&end.label.session, &s.label.session) {
            (Some(a), Some(b)) => a == b,
            _ => end.label.tab.is_some() && s.label.tab == end.label.tab,
        };
        let list = self.list();
        let at = list.iter().position(|s| s.id == end.id).ok_or(START_GONE)?;
        let mut others = false;
        for s in &list[at + 1..] {
            if !ours(s) {
                others = true;
                continue;
            }
            if s.label.why == Why::TurnEnded || (s.label.why == Why::Started && others) {
                return Err(START_GONE);
            }
            if s.label.why.starts_turn() {
                if s.label.late {
                    return Err(LATE_START);
                }
                let after = (s.at as i64).saturating_add(1).saturating_mul(1_000_000);
                let changed = self
                    .files(s)
                    .is_ok_and(|f| f.values().any(|e| e.mtime >= after));
                return match changed {
                    true => Err(SLOW_START),
                    false => Ok(s.clone()),
                };
            }
        }
        Err(START_GONE)
    }

    // What changed from copy `start` to copy `end`.
    pub fn turn_diff(&self, start: &Snapshot, end: &Snapshot) -> Result<Diff, Error> {
        let (before, after) = (self.files(start)?, self.files(end)?);
        Ok(self.turn_changes(start, &before, &after).0)
    }

    // What the turn changed, its first copy to its last, but for a file the
    // last copy has and the first doesn't that was there before the turn
    // began (`there_before`), as git ignored it then, it was too big, or
    // Settings left it out: the turn didn't make it, so it is listed apart,
    // and its undo never removes it. A file moved keeps when it was made,
    // so that counts only for one that holds what no file of the first copy
    // did: one the turn renamed, or copied keeping that, is the turn's.
    fn turn_changes(&self, start: &Snapshot, before: &Files, after: &Files) -> (Diff, Vec<String>) {
        let mut turn = diff(before, after);
        let held: HashSet<&str> = before.values().map(|e| e.hash.as_str()).collect();
        let (old, new) = std::mem::take(&mut turn.added).into_iter().partition(|p| {
            let Some(entry) = after.get(p) else {
                return false;
            };
            let born = match held.contains(entry.hash.as_str()) {
                true => None,
                false => born(&walk::join(&self.folder, p)),
            };
            there_before(entry.stamp, born, start.at)
        });
        turn.added = new;
        (turn, old)
    }

    // The paths a turn of another session changed, from its first copy to
    // its last, both taken after `start` and before `end`.
    fn other_turns(&self, start: &Snapshot, end: &Snapshot) -> HashSet<String> {
        let list = self.list();
        let index = |id: &str| list.iter().position(|s| s.id == id);
        let mut paths = HashSet::new();
        let (Some(to), Some(from)) = (index(&end.id), index(&start.id)) else {
            return paths;
        };
        for other in list.iter().take(from).skip(to + 1) {
            if other.label.why != Why::TurnEnded || same_owner(&other.label, &end.label) {
                continue;
            }
            let Ok(first) = self.turn_start(other) else {
                continue;
            };
            if !index(&first.id).is_some_and(|i| i > to && i < from) {
                continue;
            }
            if let (Ok(a), Ok(b)) = (self.files(&first), self.files(other)) {
                let d = diff(&a, &b);
                paths.extend(d.changed.into_iter().chain(d.added).chain(d.deleted));
            }
        }
        paths
    }

    // What undoing the turn from copy `start` to copy `end` does: a plan
    // to restore from `start` the paths the turn changed that are still as
    // `end` has them, removing those it added. The others are in the
    // plan's `blocked`, with CHANGED_SINCE, and so is one whose restore
    // would take a file the turn never touched, with IN_THE_WAY, one there
    // before the turn that its first copy left out, with THERE_BEFORE, and
    // one a turn in another tab changed meanwhile, with OTHER_TURN.
    pub fn turn_plan(&self, start: &str, end: &str, options: &Options) -> Result<TurnPlan, Error> {
        let _lock = self.lock()?;
        self.turn_plan_locked(start, end, options)
    }

    // The same, with the store's lock held: `restore` runs it again for a
    // turn's plan, so a file changed between the preview and `enter` is left
    // as it is then.
    pub(super) fn turn_plan_locked(
        &self,
        start: &str,
        end: &str,
        options: &Options,
    ) -> Result<TurnPlan, Error> {
        let end = self.get(end)?;
        if end.label.late {
            return Err(Error::Blocked(LATE_END.into()));
        }
        let first = self.get(start)?;
        let before = self.files(&first)?;
        let after = self.files(&end)?;
        let (turn, there_before) = self.turn_changes(&first, &before, &after);
        let now: Files = match self.folder.is_dir() {
            true => self.current_locked(options)?.files,
            false => Files::new(),
        };
        let blind = self.ignores_case(&turn, &now);
        let (undo, since) = still_as_left(&turn, &after, &now, blind, |p| {
            self.left_out_but_there(p, before.get(p))
        });
        let others = self.other_turns(&first, &end);
        let (other_turns, mut undo): (Vec<String>, Vec<String>) =
            undo.into_iter().partition(|p| others.contains(p));
        // A restore of a path also takes what is under it now, and clears a
        // file in the way of a folder it needs. When the turn turned a file
        // into a folder of the same name, or back, those can be files
        // written since that the turn never touched, which the check above
        // never sees: the turn's path that would take them is left alone.
        // So is one whose name on disk now, where the disk ignores case, is
        // a file the turn never touched, and there a file in the way is
        // matched to the turn's path whatever the case of either.
        let mut in_the_way = Vec::new();
        let mut plan = loop {
            let plan = self.plan_locked(start, &Pick::Paths(undo.clone()), true, options)?;
            let ours: HashSet<&str> = undo.iter().map(String::as_str).collect();
            let theirs: Vec<&str> = (plan.changes.iter())
                .filter(|c| {
                    !ours.contains(c.path.as_str())
                        || c.now.as_deref().is_some_and(|n| !ours.contains(n))
                })
                .map(|c| c.path.as_str())
                .collect();
            if theirs.is_empty() {
                break plan;
            }
            let (out, keep): (Vec<String>, Vec<String>) = undo
                .into_iter()
                .partition(|p| theirs.iter().any(|q| overlaps(p, q, blind)));
            if out.is_empty() {
                return Err(Error::Blocked(IN_THE_WAY.into()));
            }
            in_the_way.extend(out);
            undo = keep;
        };
        plan.blocked
            .extend(since.iter().map(|p| (p.clone(), CHANGED_SINCE.to_string())));
        let why = |list: &[String], why: &str| {
            list.iter()
                .map(|p| (p.clone(), why.to_string()))
                .collect::<Vec<_>>()
        };
        plan.blocked.extend(why(&in_the_way, IN_THE_WAY));
        plan.blocked.extend(why(&there_before, THERE_BEFORE));
        plan.blocked.extend(why(&other_turns, OTHER_TURN));
        plan.turn = Some(end.id.clone());
        Ok(TurnPlan {
            plan,
            turn,
            changed_since: since,
        })
    }

    // Whether the folder's disk ignores case, told from the turn's paths
    // without writing anything: one the walk didn't list that the disk
    // still finds, or a folder on the way to it, under a name that differs
    // in case. The `DIR` you wrote where the turn deleted `dir/a.txt` is
    // found as `dir`.
    fn ignores_case(&self, turn: &Diff, now: &Files) -> bool {
        let paths = turn.changed.iter().chain(&turn.added).chain(&turn.deleted);
        paths.filter(|p| !now.contains_key(*p)).any(|p| {
            let ends = p.match_indices('/').map(|(i, _)| i).chain([p.len()]);
            ends.map(|i| &p[..i]).any(|p| {
                fs::symlink_metadata(walk::join(&self.folder, p)).is_ok()
                    && walk::on_disk(&self.folder, p).is_some_and(|real| real != p)
            })
        })
    }

    // Whether a file or link is at `path` now though the walk of the folder
    // listed none, other than the one the turn's first copy (`start`) has:
    // one too big to copy, one git ignores, or one the disk finds by a name
    // the walk lists spelled another way (in another case, or another
    // Unicode form of the same letters, both of which macOS's disks match).
    // The disk itself looks the name up, so it finds what comparing names
    // would miss. A file or link on the way to it is not followed, and a
    // folder there now is no file: the plan leaves out a path whose restore
    // would take either, when the turn never touched it.
    fn left_out_but_there(&self, path: &str, start: Option<&Entry>) -> bool {
        let parts: Vec<&str> = path.split('/').collect();
        for i in 0..parts.len() {
            let last = i + 1 == parts.len();
            match fs::symlink_metadata(walk::join(&self.folder, &parts[..=i].join("/"))) {
                Ok(meta) if meta.is_dir() && !last => {}
                Ok(meta) if meta.is_dir() || !last => return false,
                Ok(_) => {}
                // One kennel can't look at counts as there.
                Err(err) => {
                    return !matches!(
                        err.kind(),
                        io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
                    );
                }
            }
        }
        // As it was when the turn began: putting that back writes nothing.
        let same = start.is_some_and(|start| {
            walk::look_at(&self.folder, path, start.size).is_some_and(|now| now.same(start))
        });
        !same
    }
}

// The turn's paths, split into those still as the turn left them and
// those changed since. Where the disk ignores case (`blind`), a path is
// looked up under the name it has on each side, which can differ from the
// turn's in case: the `Readme.md` the turn deleted is the `README.md` you
// wrote since, and a file whose name changed case since counts as changed.
// A path missing from both counts as still gone only when `on_disk`, the
// disk asked for that path, finds nothing either: the walk of now leaves
// out files too big to copy and those git ignores, and lists each name
// only as it is spelled on disk.
pub(super) fn still_as_left(
    turn: &Diff,
    after: &Files,
    now: &Files,
    blind: bool,
    on_disk: impl Fn(&str) -> bool,
) -> (Vec<String>, Vec<String>) {
    let (after_folded, now_folded) = match blind {
        true => (Some(folded(after)), Some(folded(now))),
        false => (None, None),
    };
    let (mut undo, mut since) = (Vec::new(), Vec::new());
    for path in turn.changed.iter().chain(&turn.added).chain(&turn.deleted) {
        let then = find(after, after_folded.as_ref(), path);
        let there = find(now, now_folded.as_ref(), path);
        let same = match (then, there) {
            (Some((a, then)), Some((b, there))) => {
                walk::last(a) == walk::last(b) && then.same(there)
            }
            (None, None) => !on_disk(path),
            _ => false,
        };
        match same {
            true => undo.push(path.clone()),
            false => since.push(path.clone()),
        }
    }
    (undo, since)
}

// Every path of `files` by its lowercase name.
fn folded(files: &Files) -> HashMap<String, &str> {
    files
        .keys()
        .map(|p| (p.to_lowercase(), p.as_str()))
        .collect()
}

// `path` in `files`, under the name it has there: itself, or with
// `folded`, one that differs from it only in case.
fn find<'a>(
    files: &'a Files,
    folded: Option<&HashMap<String, &'a str>>,
    path: &str,
) -> Option<(&'a str, &'a Entry)> {
    if let Some((name, entry)) = files.get_key_value(path) {
        return Some((name.as_str(), entry));
    }
    let name = *folded?.get(&path.to_lowercase())?;
    Some((name, files.get(name)?))
}

// Is `path` inside the folder `folder`?
fn inside(path: &str, folder: &str) -> bool {
    path.strip_prefix(folder)
        .is_some_and(|rest| rest.starts_with('/'))
}

// Whether paths `a` and `b` are the same or one is inside the other, on a
// disk that ignores case (`blind`) whatever their case: the `DIR` you wrote
// is in the way of the turn's `dir/a.txt` there.
pub(super) fn overlaps(a: &str, b: &str, blind: bool) -> bool {
    let (a, b) = match blind {
        true => (a.to_lowercase(), b.to_lowercase()),
        false => (a.to_string(), b.to_string()),
    };
    a == b || inside(&a, &b) || inside(&b, &a)
}

// Whether a file the turn's last copy has and its first doesn't was there
// before the turn began (`start`, in milliseconds since 1970). Its change
// stamp in the last copy (`stamp`), which any write moves on and nothing
// sets back, says it was last written before then; when it was made
// (`born`, where the disk keeps it), that it was there then though the turn
// may have written to it since. Nanoseconds since 1970, 0 for none. A file
// the turn made from nothing is newer than the turn on both counts.
pub(super) fn there_before(stamp: i64, born: Option<i64>, start: u64) -> bool {
    let start = (start as i64).saturating_mul(1_000_000);
    (stamp != 0 && stamp < start) || born.is_some_and(|b| b != 0 && b < start)
}

// When the file or link at `path` was made, where the disk keeps that.
fn born(path: &Path) -> Option<i64> {
    let made = fs::symlink_metadata(path).ok()?.created().ok()?;
    let made = made.duration_since(UNIX_EPOCH).ok()?.as_nanos();
    Some(made.min(i64::MAX as u128) as i64)
}
