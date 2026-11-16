//! One agent turn, between the copy taken as it went to work and the one
//! taken as it ended (Why::TurnEnded): what it changed, for the turn's
//! receipt, and undoing only that. "Undo this turn" puts back, from the
//! turn's first copy, only the paths that differ between the two copies,
//! and of those only the ones still as the turn left them. A path changed
//! again since, by you or another agent, is listed and left alone. What
//! another tab changed in the same folder during the turn is in the turn's
//! copies too, so it counts as the turn's: the copies can't tell who wrote
//! a file.

use std::collections::HashSet;

use super::restore::Pick;
use super::walk::Files;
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
        let (mut undo, mut since) = (Vec::new(), Vec::new());
        for path in turn.changed.iter().chain(&turn.added).chain(&turn.deleted) {
            let same = match (after.get(path), now.get(path)) {
                (Some(then), Some(now)) => then.same(now),
                (None, None) => true,
                _ => false,
            };
            match same {
                true => undo.push(path.clone()),
                false => since.push(path.clone()),
            }
        }
        // A restore of a path also takes what is under it now, and clears a
        // file in the way of a folder it needs. When the turn turned a file
        // into a folder of the same name, or back, those can be files
        // written since that the turn never touched, which the check above
        // never sees: the turn's path that would take them is left alone.
        let mut in_the_way = Vec::new();
        let mut plan = loop {
            let plan = self.plan_locked(start, &Pick::Paths(undo.clone()), true, options)?;
            let ours: HashSet<&str> = undo.iter().map(String::as_str).collect();
            let theirs: Vec<&str> = (plan.changes.iter())
                .map(|c| c.path.as_str())
                .filter(|p| !ours.contains(p))
                .collect();
            if theirs.is_empty() {
                break plan;
            }
            let (out, keep): (Vec<String>, Vec<String>) = undo
                .into_iter()
                .partition(|p| theirs.iter().any(|q| inside(p, q) || inside(q, p)));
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
        Ok(TurnPlan {
            plan,
            turn,
            changed_since: since,
        })
    }
}

// Is `path` inside the folder `folder`?
fn inside(path: &str, folder: &str) -> bool {
    path.strip_prefix(folder)
        .is_some_and(|rest| rest.starts_with('/'))
}
