//! One agent turn, between the copy taken as it went to work and the one
//! taken as it ended (Why::TurnEnded): what it changed, for the turn's
//! receipt, and undoing only that. "Undo this turn" puts back, from the
//! turn's first copy, only the paths that differ between the two copies,
//! and of those only the ones still as the turn left them. A path changed
//! again since, by you or another agent, is listed and left alone. What
//! another tab changed in the same folder during the turn is in the turn's
//! copies too, so it counts as the turn's: the copies can't tell who wrote
//! a file. Leaving out what another session's copies show changed during
//! the turn would leave in place whatever this turn wrote in that time,
//! and the receipt would count too little, so it isn't done.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io;

use super::restore::Pick;
use super::walk::{self, Entry, Files};
use super::{Diff, Error, Options, Plan, Snapshot, Store, Why, diff};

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
        Ok(diff(&self.files(start)?, &self.files(end)?))
    }

    // What undoing the turn from copy `start` to copy `end` does: a plan
    // to restore from `start` the paths the turn changed that are still as
    // `end` has them, removing those it added. The others are in the
    // plan's `blocked`, with CHANGED_SINCE, and so is one whose restore
    // would take a file the turn never touched, with IN_THE_WAY.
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
        let before = self.files(&self.get(start)?)?;
        let after = self.files(&end)?;
        let turn = diff(&before, &after);
        let now: Files = match self.folder.is_dir() {
            true => self.current_locked(options)?.files,
            false => Files::new(),
        };
        let blind = self.ignores_case(&turn, &now);
        let (mut undo, since) = still_as_left(&turn, &after, &now, blind, |p| {
            self.left_out_but_there(p, before.get(p))
        });
        // A restore of a path also takes what is under it now, and clears a
        // file in the way of a folder it needs. When the turn turned a file
        // into a folder of the same name, or back, those can be files
        // written since that the turn never touched, which the check above
        // never sees: the turn's path that would take them is left alone.
        // So is one whose name on disk now, where the disk ignores case, is
        // a file the turn never touched.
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
            let (out, keep): (Vec<String>, Vec<String>) = undo.into_iter().partition(|p| {
                theirs
                    .iter()
                    .any(|q| p == q || inside(p, q) || inside(q, p))
            });
            if out.is_empty() {
                return Err(Error::Blocked(IN_THE_WAY.into()));
            }
            in_the_way.extend(out);
            undo = keep;
        };
        plan.blocked
            .extend(since.iter().map(|p| (p.clone(), CHANGED_SINCE.to_string())));
        plan.blocked.extend(
            in_the_way
                .iter()
                .map(|p| (p.clone(), IN_THE_WAY.to_string())),
        );
        plan.turn = Some(end.id.clone());
        Ok(TurnPlan {
            plan,
            turn,
            changed_since: since,
        })
    }

    // Whether the folder's disk ignores case, told from the turn's paths
    // without writing anything: one the walk didn't list that the disk
    // still finds, under a name that differs in case.
    fn ignores_case(&self, turn: &Diff, now: &Files) -> bool {
        let paths = turn.changed.iter().chain(&turn.added).chain(&turn.deleted);
        paths.filter(|p| !now.contains_key(*p)).any(|p| {
            fs::symlink_metadata(walk::join(&self.folder, p)).is_ok()
                && walk::on_disk(&self.folder, p).is_some_and(|real| real != *p)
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
