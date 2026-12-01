// The tripwire: while an agent is in a turn, working or waiting on you,
// kennel reads the shell commands it queues from its transcript
// (kennel::risk::read_since). One that can destroy files
// (kennel::risk::classify) gets a fresh undo copy right away, ahead of the
// others (undo::urgent), and when the turn ends kennel compares the folder
// with a copy from before the command: past `ALARM` files deleted or
// emptied, a toast says so and opens the timeline.
//
// Only a copy taken while the command waited on you to approve it, and
// whole before you did, is sure to be the folder before it: that one says
// "Before" in the timeline and is what the turn is judged by. A command
// that runs without asking may run as soon as it is logged, so its copy
// says "After", and the turn is judged by the newest copy that had read the
// whole folder before the command was logged (`baseline`). It is a best
// effort: it never stops a command, and one that hides what it does passes
// unseen. ui/tripwire.rs runs it; nothing here touches a window.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use kennel::paths::tilde;
use kennel::platform::SEPARATORS;
use kennel::provider::Provider;
use kennel::risk::{self, Kind, Queued, Risk};
use kennel::snapshots::{Diff, Entry, Files, Snapshot};
use kennel::term::Activity;
use kennel::text::{fit, mask_command};

use crate::undo::in_turn;

// Files deleted or emptied by a turn the tripwire saw before kennel says so.
pub const ALARM: u32 = 50;
// How much of a command a toast shows.
const SHOWN: usize = 60;
// How many approvals in a folder are remembered (Tripwire::approved_in).
const APPROVALS_KEPT: usize = 64;

// One tab's transcript, read from where the last read stopped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Watch {
    pub path: PathBuf,
    pub provider: Provider,
    // None until the first read, which starts at the end: what the session
    // ran before kennel watched it is not news.
    pub offset: Option<u64>,
}

// The first command the tripwire saw in one tab's turn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fired {
    pub folder: PathBuf,
    pub call: String,
    pub command: String,
    pub kind: Kind,
    // When the agent logged it (unix milliseconds), or with no time in the
    // record, when its turn began: the soonest it could have run.
    pub logged: Option<u64>,
    pub copy: Copy,
    // The turn it was in has ended.
    pub ended: bool,
}

// The copy of the folder before a command.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Copy {
    // None was asked for while the command waited on you: it may have run
    // as soon as it was logged (`baseline` finds an older copy).
    Unsure,
    // One was, then: the turn is judged once it is kept.
    Asked(Instant),
    // And it had read the folder, by the Instant given, before you
    // approved the command.
    Before(String, Instant),
}

// How long after you approve a command kennel may hear of it: the tab's
// status says so a moment later. A copy done that soon before an approval
// kennel hears of may have read the folder while the command ran.
pub const APPROVAL_LAG: Duration = Duration::from_secs(1);

#[derive(Default)]
pub struct Tripwire {
    pub watches: HashMap<u64, Watch>,
    // The first command seen in each tab's turn, until the turn is judged.
    pub fired: HashMap<u64, Fired>,
    // The commands each tab's turn queued that have no result yet, and
    // whether a copy was asked for while one waited on you.
    pub open: HashMap<u64, Vec<(Hit, bool)>>,
    // When you approved a command in each tab's turn: its own turn stopped
    // waiting on you and went on.
    pub approved: HashMap<u64, Vec<Instant>>,
    // When you approved a command in each folder, in any tab: a command
    // another tab's agent runs there may run into a copy too. The last
    // APPROVALS_KEPT of each.
    pub approved_in: HashMap<PathBuf, Vec<Instant>>,
    // The tabs whose agent's own turn waits on you now. A background agent
    // waiting keeps the tab Blocked without that, and its question is no
    // command in the transcript.
    pub asking: HashSet<u64>,
    // When each tab's turn began, in unix milliseconds.
    pub began: HashMap<u64, u64>,
    // A read of the transcripts is under way.
    pub reading: bool,
    // And a tab started waiting on you during it: read again once it ends.
    pub again: bool,
}

// What a read of one tab knew as it began: whether its agent's own turn
// waited on you, how many commands you had approved, and when the turn
// began.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mark {
    pub asking: bool,
    pub approvals: usize,
    pub turn: Option<u64>,
}

// What a tab's status changing means for the tripwire.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Heard {
    // You approved a command: copies still to read the folder before one
    // say late (undo::Keeper::went_on).
    pub approved: bool,
    // Its agent's own turn waits on you now: read its transcript at once,
    // for the copy to be taken while the command can't run.
    pub look: bool,
    // Its turn is over: judge it.
    pub ended: bool,
}

// A copy one read asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ask {
    pub hit: Hit,
    // It may be running already.
    pub late: bool,
    // Seen before, by a read while it could run: say nothing of it again.
    pub again: bool,
}

impl Tripwire {
    // Tab `id` went from `before` to `now` (`wall` in unix milliseconds).
    // A turn runs from going to work until idle again, and waiting on you
    // in between is part of it. Whether the agent's own turn waits on you
    // is told apart, by `asked`, after this.
    pub fn heard(&mut self, id: u64, before: Activity, now: Activity, wall: u64) -> Heard {
        let (was, is) = (in_turn(before), in_turn(now));
        if is && !was {
            self.fired.remove(&id);
            self.open.remove(&id);
            self.approved.remove(&id);
            self.asking.remove(&id);
            self.began.insert(id, wall);
        }
        let ended = was && !is;
        if ended {
            if let Some(fired) = self.fired.get_mut(&id) {
                fired.ended = true;
            }
            self.open.remove(&id);
            self.asking.remove(&id);
        }
        Heard {
            ended,
            ..Heard::default()
        }
    }

    // Tab `id`'s agent's own turn started (`asks`) or stopped waiting on
    // you at `at`, with the tab now `now`. Stopping while the turn goes on,
    // even with a background agent keeping the tab Blocked, is you
    // approving the command; starting is the moment to read the transcript.
    pub fn asked(&mut self, id: u64, asks: bool, now: Activity, at: Instant) -> Heard {
        let is = in_turn(now);
        let asks = asks && is;
        let was = match asks {
            true => !self.asking.insert(id),
            false => self.asking.remove(&id),
        };
        let approved = was && !asks && is;
        if approved {
            self.approved.entry(id).or_default().push(at);
        }
        Heard {
            approved,
            look: asks && !was,
            ended: false,
        }
    }

    // How many commands you have approved in the tab's turn: a read that
    // began at one count and ends at another may have seen a command you
    // let run since.
    pub fn approvals(&self, id: u64) -> usize {
        self.approved.get(&id).map_or(0, Vec::len)
    }

    // What a read of tab `id` beginning now knows.
    pub fn mark(&self, id: u64) -> Mark {
        Mark {
            asking: self.asking.contains(&id),
            approvals: self.approvals(id),
            turn: self.began.get(&id).copied(),
        }
    }

    // Whether no command tab `id` logged without a result can have been
    // running at any time during a read that began at `mark` and ends now:
    // its agent's own turn waited on you at both ends, in the same turn,
    // and you approved nothing in between. A read that began while it
    // worked may have seen a command that ran and ended before the next
    // prompt.
    pub fn waiting(&self, id: u64, mark: Mark) -> bool {
        mark.asking && self.mark(id) == mark
    }

    // Whether the turn a read of tab `id` began in (`mark`) still runs,
    // with the tab now `now`. A read that ends after its turn did asks for
    // nothing: a copy for it would come after the turn's end copy and mark
    // that late (undo::back_at_work), costing the turn its receipt, and
    // its turn was judged already.
    pub fn current(&self, id: u64, mark: Mark, now: Activity) -> bool {
        in_turn(now) && self.began.get(&id).copied() == mark.turn
    }

    // One read of tab `id`'s transcript found `hits` and the `results` of
    // calls, at `at`; `waiting` when its agent's own turn waited on you
    // all through the read (`Tripwire::waiting`), so no command it logged
    // without a result can be running. Each command that can destroy files
    // gets a copy, sure only when it waits on you; one seen earlier, while
    // it could run, gets a sure copy now that it waits. `wall` is when the
    // read began, in unix milliseconds, for a command logged with no time.
    pub fn seen(
        &mut self,
        (id, folder): (u64, &Path),
        hits: Vec<Hit>,
        results: &[String],
        waiting: bool,
        (at, wall): (Instant, u64),
    ) -> Vec<Ask> {
        let mut asks = Vec::new();
        let open = self.open.entry(id).or_default();
        open.retain(|(hit, _)| !results.contains(&hit.call));
        if waiting {
            for (hit, sure) in open.iter_mut().filter(|(_, sure)| !*sure) {
                *sure = true;
                asks.push(Ask {
                    hit: hit.clone(),
                    late: false,
                    again: true,
                });
            }
        }
        for hit in hits {
            let sure = waiting && !hit.ran;
            if !hit.ran {
                open.push((hit.clone(), sure));
            }
            asks.push(Ask {
                hit,
                late: !sure,
                again: false,
            });
        }
        let began = self.began.get(&id).copied();
        for ask in &asks {
            let hit = &ask.hit;
            let fired = self.fired.entry(id).or_insert_with(|| Fired {
                folder: folder.to_path_buf(),
                call: hit.call.clone(),
                command: hit.command.clone(),
                kind: hit.risks[0].kind,
                logged: (hit.at.map(|t| t.max(0) as u64)).or(began).or(Some(wall)),
                copy: Copy::Unsure,
                ended: false,
            });
            if !ask.late && fired.call == hit.call && fired.copy == Copy::Unsure {
                fired.copy = Copy::Asked(at);
            }
        }
        asks
    }

    // A copy of `folder` that began reading it at `began` and was done by
    // `done` was kept, as `snapshot`. It is the copy before the command a
    // tab's turn waits on when it began after that was asked for and you
    // approved nothing in that tab or folder before it was done, nor in the
    // APPROVAL_LAG after (`went_on` checks for one heard later); with an
    // approval in between, the command may have run while it read, and the
    // turn goes by an older copy, as it does when the copy failed
    // (`snapshot` None). Returns the tabs whose turn can be judged now.
    pub fn kept(
        &mut self,
        folder: &Path,
        began: Instant,
        done: Instant,
        snapshot: Option<&str>,
    ) -> Vec<u64> {
        let mut ids = Vec::new();
        let until = done + APPROVAL_LAG;
        let during = |list: Option<&Vec<Instant>>, asked: Instant| {
            list.is_some_and(|list| list.iter().any(|t| *t >= asked && *t <= until))
        };
        for (id, fired) in self.fired.iter_mut().filter(|(_, f)| f.folder == folder) {
            let Copy::Asked(asked) = fired.copy else {
                continue;
            };
            if began < asked {
                continue;
            }
            let approved =
                during(self.approved.get(id), asked) || during(self.approved_in.get(folder), asked);
            fired.copy = match snapshot {
                Some(id) if !approved => Copy::Before(id.to_string(), done),
                _ => Copy::Unsure,
            };
            ids.push(*id);
        }
        ids.sort_unstable();
        ids
    }

    // You approved a command in `folder`, in any tab, and kennel heard of
    // it at `at`. A copy before a command there that was done within
    // APPROVAL_LAG of it may have read the folder after you approved, so
    // the turn goes by an older copy. Its timeline label, saved already,
    // still says Before.
    pub fn went_on(&mut self, folder: &Path, at: Instant) {
        let list = self.approved_in.entry(folder.to_path_buf()).or_default();
        list.push(at);
        if list.len() > APPROVALS_KEPT {
            list.remove(0);
        }
        for fired in self.fired.values_mut().filter(|f| f.folder == folder) {
            if let Copy::Before(_, done) = fired.copy
                && at <= done + APPROVAL_LAG
            {
                fired.copy = Copy::Unsure;
            }
        }
    }

    // Whether tab `id`'s turn is over and has the copy it is judged by.
    pub fn ready(&self, id: u64) -> bool {
        (self.fired.get(&id)).is_some_and(|f| f.ended && !matches!(f.copy, Copy::Asked(_)))
    }
}

// The copy a turn's damage is measured from, out of the folder's copies,
// newest first: the one taken while the command waited on you, or else the
// newest one that had read the whole folder before the command was logged.
// A record from before kennel noted when a copy was done goes by when it
// began. None when there is no such copy.
pub fn baseline<'a>(fired: &Fired, list: &'a [Snapshot]) -> Option<&'a Snapshot> {
    match &fired.copy {
        Copy::Before(id, _) => list.iter().find(|s| s.id == *id),
        _ => {
            let logged = fired.logged?;
            list.iter().find(|s| s.done.unwrap_or(s.at) <= logged)
        }
    }
}

// A command that can destroy files, as one tab's agent queued it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hit {
    // The tool call's id.
    pub call: String,
    pub command: String,
    // It had run already when kennel read it.
    pub ran: bool,
    // When the agent logged it, in unix milliseconds.
    pub at: Option<i64>,
    pub risks: Vec<Risk>,
}

// The commands among `calls` that can destroy files, run in `cwd`.
pub fn hits(calls: &[Queued], cwd: &Path, home: &Path) -> Vec<Hit> {
    calls
        .iter()
        .filter_map(|call| {
            let risks = risk::classify(&call.command, cwd, home);
            (!risks.is_empty()).then(|| Hit {
                call: call.call.clone(),
                command: call.command.clone(),
                ran: call.ran,
                at: call.at,
                risks,
            })
        })
        .collect()
}

// "Undo can't bring back ~/old: it is outside the tab's folder (rm -rf
// ~/old)", for a command aimed at a path the tab's folder doesn't hold.
// Temp folders (`temp`) are left alone: a log or a scratch file there is
// nothing anyone wants back, and agents write to them all the time.
pub fn outside(hit: &Hit, cwd: &Path, home: &Path, temp: &[PathBuf]) -> Option<String> {
    let path = (hit.risks.iter())
        .filter(|r| r.outside)
        .flat_map(|r| &r.paths)
        .find(|p| !p.starts_with(cwd) && !temp.iter().any(|t| p.starts_with(t)))?;
    Some(format!(
        "Undo can't bring back {}: it is outside the tab's folder ({})",
        short_path(&tilde(path, home)),
        shown(&short_paths(&hit.command))
    ))
}

// A command with each long path in it cut like short_path, so the toast
// wraps between words instead of cutting a folder name in half.
fn short_paths(command: &str) -> String {
    let words: Vec<String> = (command.split_whitespace())
        .map(|w| {
            if w.contains(SEPARATORS) {
                short_path(w)
            } else {
                w.to_string()
            }
        })
        .collect();
    words.join(" ")
}

// The system's temp folders, as written and with links resolved (on a Mac
// /tmp is /private/tmp, and the per-user one sits under /private/var). The
// platform's canonical, not std's, which on Windows writes C:\ as \\?\C:\
// and so would never match a path a command names.
pub fn temp_folders() -> Vec<PathBuf> {
    let mut list = vec![
        std::env::temp_dir(),
        PathBuf::from("/tmp"),
        PathBuf::from("/var/tmp"),
    ];
    let resolved: Vec<PathBuf> = list
        .iter()
        .map(|p| kennel::platform::canonical(p))
        .collect();
    list.extend(resolved);
    list.sort();
    list.dedup();
    list
}

// A long path cut to its last two names, so a toast never shows half a
// folder name: "…/scratchpad/build.log", with the slash the path ends with
// (on Windows either).
fn short_path(path: &str) -> String {
    const LONG: usize = 40;
    if path.chars().count() <= LONG {
        return path.to_string();
    }
    let slash = (path.chars().rev())
        .find(|c| SEPARATORS.contains(c))
        .unwrap_or('/');
    let names: Vec<&str> = (path.rsplit(SEPARATORS))
        .filter(|n| !n.is_empty())
        .take(2)
        .collect();
    match names.as_slice() {
        [name, parent] => format!("…{slash}{parent}{slash}{name}"),
        _ => path.to_string(),
    }
}

// A command as a toast or a timeline row shows it: secrets masked, on one
// line, cut short.
pub fn shown(command: &str) -> String {
    let masked = mask_command(command);
    let one_line = masked.split_whitespace().collect::<Vec<_>>().join(" ");
    fit(&one_line, SHOWN)
}

// What a turn did to the files the copy before its command had: deleted,
// and emptied (a file that had bytes and has none).
pub fn damage(before: &Files, now: &Files) -> (usize, usize) {
    let diff: Diff = kennel::snapshots::diff(before, now);
    let emptied = diff
        .changed
        .iter()
        .filter(|path| {
            let was: Option<&Entry> = before.get(path.as_str());
            let is: Option<&Entry> = now.get(path.as_str());
            was.is_some_and(|e| e.size > 0) && is.is_some_and(|e| e.size == 0)
        })
        .count();
    (diff.deleted.len(), emptied)
}

// The alarm's words, when a turn deleted or emptied at least `at` files:
// "Claude in api deleted 1,204 files after rm -rf build".
pub fn alarm(
    who: &str,
    fired: &Fired,
    (deleted, emptied): (usize, usize),
    at: u32,
) -> Option<String> {
    let at = at.max(1) as usize;
    if deleted + emptied < at {
        return None;
    }
    let mut parts = Vec::new();
    if deleted > 0 {
        parts.push(format!("deleted {}", files(deleted)));
    }
    if emptied > 0 {
        parts.push(format!("emptied {}", files(emptied)));
    }
    Some(format!(
        "{who} {} after {}",
        parts.join(" and "),
        shown(&fired.command)
    ))
}

// "1 file", "1,204 files".
fn files(n: usize) -> String {
    if n == 1 {
        return "1 file".into();
    }
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    format!("{out} files")
}

#[cfg(test)]
mod tests {
    use super::*;
    use kennel::snapshots::Kind as FileKind;
    use std::time::Duration;

    fn entry(size: u64) -> Entry {
        Entry {
            kind: FileKind::File,
            size,
            mtime: 0,
            stamp: 0,
            mode: 0o644,
            hash: format!("{size}"),
            target: String::new(),
        }
    }

    fn files_of(list: &[(&str, u64)]) -> Files {
        list.iter()
            .map(|(p, s)| (p.to_string(), entry(*s)))
            .collect()
    }

    fn fired(command: &str) -> Fired {
        Fired {
            folder: PathBuf::from("/w/api"),
            call: "t1".into(),
            command: command.into(),
            kind: Kind::Remove,
            logged: None,
            copy: Copy::Unsure,
            ended: true,
        }
    }

    fn queued(call: &str, command: &str, ran: bool) -> Queued {
        Queued {
            call: call.into(),
            command: command.into(),
            ran,
            at: None,
        }
    }

    fn rm(call: &str, at: Option<i64>) -> Hit {
        let calls = [Queued {
            at,
            ..queued(call, "rm -rf build", false)
        }];
        hits(&calls, Path::new("/w/api"), Path::new("/h")).remove(0)
    }

    fn record(id: &str, at: u64, done: Option<u64>) -> Snapshot {
        Snapshot {
            version: 1,
            id: id.into(),
            at,
            done,
            label: Default::default(),
            root: String::new(),
            content: String::new(),
            files: 0,
            bytes: 0,
            skipped: Vec::new(),
            refs: None,
        }
    }

    use Activity::{Blocked, Idle, Working};

    // claude asks before running `rm -rf build`: it reports itself blocked,
    // which is the middle of the turn, not its end. The copy asked for
    // while the prompt is up is the folder before the command, the turn is
    // judged only once it is idle, and by that copy.
    #[test]
    fn a_command_that_waits_on_you_is_judged_by_the_copy_taken_while_it_waited() {
        let folder = Path::new("/w/api");
        let mut t = Tripwire::default();
        let t0 = Instant::now();
        let at = |ms: u64| t0 + Duration::from_millis(ms);
        assert_eq!(t.heard(1, Idle, Working, 1_000), Heard::default());
        // The read that saw it began while the agent worked: its copy may
        // be after it, and says so.
        let tab = (1, folder);
        let mark = t.mark(1);
        assert!(!t.waiting(1, mark));
        let asks = t.seen(
            tab,
            vec![rm("t1", Some(1_100))],
            &[],
            false,
            (at(10), 1_050),
        );
        assert_eq!(asks.len(), 1);
        assert!(asks[0].late && !asks[0].again);
        // claude asks you: not the end of the turn, and a read at once.
        assert_eq!(t.heard(1, Working, Blocked, 1_120), Heard::default());
        let asked = t.asked(1, true, Blocked, at(20));
        assert_eq!(
            asked,
            Heard {
                look: true,
                ..Heard::default()
            }
        );
        assert!(!t.fired[&1].ended);
        // Told again, it is nothing new; a read that began while it worked
        // is still not one that waited all through.
        assert_eq!(t.asked(1, true, Blocked, at(21)), Heard::default());
        assert!(!t.waiting(1, mark));
        assert!(t.waiting(1, t.mark(1)));
        // That read finds nothing new, and asks for a sure copy of the
        // command still waiting, once.
        let asks = t.seen(tab, Vec::new(), &[], true, (at(30), 1_130));
        assert_eq!(asks.len(), 1);
        assert!(!asks[0].late && asks[0].again);
        assert!(
            t.seen(tab, Vec::new(), &[], true, (at(40), 1_140))
                .is_empty()
        );
        assert_eq!(t.fired[&1].copy, Copy::Asked(at(30)));
        // An earlier copy, and the late one, are not it.
        assert!(t.kept(folder, at(5), at(25), Some("old")).is_empty());
        assert_eq!(t.fired[&1].copy, Copy::Asked(at(30)));
        // The sure copy is whole before you approve.
        assert_eq!(t.kept(folder, at(35), at(50), Some("sure")), vec![1]);
        assert_eq!(t.fired[&1].copy, Copy::Before("sure".into(), at(50)));
        // You approve: copies still to read the folder say late. The turn
        // goes on, and keeps its command.
        assert!(!t.heard(1, Blocked, Working, 1_160).ended);
        let approved = t.asked(1, false, Working, at(60));
        assert!(approved.approved && !approved.ended);
        assert!(t.fired.contains_key(&1));
        assert!(!t.ready(1));
        // Only idle ends it.
        assert!(t.heard(1, Working, Idle, 1_190).ended);
        assert!(t.ready(1));
        let list = [
            record("after", 1_150, Some(1_170)),
            record("sure", 1_130, Some(1_150)),
        ];
        assert_eq!(baseline(&t.fired[&1], &list).unwrap().id, "sure");
        // The next turn starts clean.
        t.heard(1, Idle, Working, 1_200);
        assert!(!t.fired.contains_key(&1) && t.approvals(1) == 0);
    }

    // A read that began in a turn and ends after it, or in the next one,
    // asks for no copy: one would mark that turn's end copy late.
    #[test]
    fn a_read_that_ends_after_its_turn_asks_for_nothing() {
        let mut t = Tripwire::default();
        t.heard(1, Idle, Working, 1_000);
        let mark = t.mark(1);
        assert!(t.current(1, mark, Working));
        assert!(t.current(1, mark, Blocked));
        t.heard(1, Working, Idle, 1_100);
        assert!(!t.current(1, mark, Idle));
        t.heard(1, Idle, Working, 1_200);
        assert!(!t.current(1, mark, Working));
        assert!(t.current(1, t.mark(1), Working));
    }

    // A background agent of the tab waits on you while the agent itself
    // works: the tab says Blocked, but nothing the agent logged waits, so
    // its `rm -rf build` may be running and its copy says late. Approving
    // the agent's own prompt while the background one still waits leaves
    // the tab Blocked, and is still an approval.
    #[test]
    fn a_background_agent_waiting_is_not_a_command_waiting_on_you() {
        let folder = Path::new("/w/api");
        let mut t = Tripwire::default();
        let t0 = Instant::now();
        let at = |ms: u64| t0 + Duration::from_millis(ms);
        let tab = (1, folder);
        t.heard(1, Idle, Working, 1_000);
        // Only the background agent waits: no own prompt is told.
        t.heard(1, Working, Blocked, 1_010);
        assert_eq!(t.asked(1, false, Blocked, at(10)), Heard::default());
        let mark = t.mark(1);
        assert!(!t.waiting(1, mark));
        let waiting = t.waiting(1, mark);
        let asks = t.seen(
            tab,
            vec![rm("t1", Some(1_005))],
            &[],
            waiting,
            (at(20), 1_020),
        );
        assert!(asks[0].late);
        assert_eq!(t.fired[&1].copy, Copy::Unsure);
        // The agent itself asks, with the tab Blocked all along.
        assert!(t.asked(1, true, Blocked, at(30)).look);
        let mark = t.mark(1);
        let waiting = t.waiting(1, mark);
        let done = ["t1".to_string()];
        let asks = t.seen(
            tab,
            vec![rm("t2", Some(1_030))],
            &done,
            waiting,
            (at(40), 1_040),
        );
        assert_eq!(asks.len(), 1);
        assert!(!asks[0].late);
        // You approve it, and the background agent still waits.
        let approved = t.asked(1, false, Blocked, at(50));
        assert!(approved.approved && !approved.ended);
        assert_eq!(t.approvals(1), 1);
        // A read that began while it waited and ends after is not sure.
        assert!(!t.waiting(1, mark));
        // Nor is one that spans an approval and the next prompt.
        assert!(t.asked(1, true, Blocked, at(60)).look);
        assert!(!t.waiting(1, mark));
        // Turning down a prompt that ends the turn approves nothing.
        assert!(t.heard(1, Blocked, Idle, 1_070).ended);
        assert!(!t.asked(1, false, Idle, at(70)).approved);
        assert_eq!(t.approvals(1), 1);
    }

    // You approve while the copy asked for during the prompt is still
    // reading the folder: the command may have run into it, so the turn is
    // judged by the newest copy done before the command was logged.
    #[test]
    fn a_copy_you_approved_during_is_not_the_one_before() {
        let folder = Path::new("/w/api");
        let mut t = Tripwire::default();
        let t0 = Instant::now();
        let at = |ms: u64| t0 + Duration::from_millis(ms);
        t.heard(1, Idle, Working, 1_000);
        t.heard(1, Working, Blocked, 1_010);
        t.asked(1, true, Blocked, at(10));
        let tab = (1, folder);
        let asks = t.seen(tab, vec![rm("t1", Some(1_005))], &[], true, (at(20), 1_020));
        assert!(!asks[0].late);
        t.heard(1, Blocked, Working, 1_030);
        t.asked(1, false, Working, at(30));
        t.heard(1, Working, Idle, 1_040);
        // Over, but it waits on that copy.
        assert!(!t.ready(1));
        assert_eq!(t.kept(folder, at(25), at(35), Some("raced")), vec![1]);
        assert_eq!(t.fired[&1].copy, Copy::Unsure);
        assert!(t.ready(1));
        let list = [
            record("raced", 1_025, Some(1_035)),
            record("reading", 1_000, Some(1_010)),
            record("working", 900, Some(1_004)),
        ];
        assert_eq!(baseline(&t.fired[&1], &list).unwrap().id, "working");
        // A record from before kennel noted when a copy was done goes by
        // when it began.
        let old = [record("old", 1_004, None)];
        assert_eq!(baseline(&t.fired[&1], &old).unwrap().id, "old");
        // And a copy that failed leaves the turn to the older copies too.
        let mut t = Tripwire::default();
        t.heard(1, Idle, Blocked, 1_000);
        t.asked(1, true, Blocked, at(0));
        t.seen(tab, vec![rm("t1", None)], &[], true, (at(10), 1_010));
        t.heard(1, Blocked, Idle, 1_020);
        assert_eq!(t.kept(folder, at(15), at(18), None), vec![1]);
        // With no time in the record, the turn's start stands in for it.
        assert_eq!(t.fired[&1].logged, Some(1_000));
    }

    // kennel hears of an approval a moment after you give it, and a
    // command another tab's agent runs in the folder can run into the copy
    // too: a copy done just before an approval kennel hears of, or while
    // you approved one in another tab there, is not the one before.
    #[test]
    fn a_copy_done_just_before_an_approval_or_during_another_tab_s_is_not_the_one_before() {
        let folder = Path::new("/w/api");
        let t0 = Instant::now();
        let at = |ms: u64| t0 + Duration::from_millis(ms);
        let waits = |t: &mut Tripwire| {
            t.heard(1, Idle, Blocked, 1_000);
            t.asked(1, true, Blocked, at(0));
            t.seen(
                (1, folder),
                vec![rm("t1", None)],
                &[],
                true,
                (at(10), 1_010),
            );
        };
        // Approved 200 ms after the copy was done: heard of late.
        let mut t = Tripwire::default();
        waits(&mut t);
        t.kept(folder, at(15), at(100), Some("close"));
        assert_eq!(t.fired[&1].copy, Copy::Before("close".into(), at(100)));
        t.went_on(folder, at(300));
        assert_eq!(t.fired[&1].copy, Copy::Unsure);
        // Approved well after: it stays the one before.
        let mut t = Tripwire::default();
        waits(&mut t);
        t.kept(folder, at(15), at(100), Some("whole"));
        t.went_on(folder, at(100) + APPROVAL_LAG + Duration::from_millis(1));
        assert_eq!(t.fired[&1].copy, Copy::Before("whole".into(), at(100)));
        // You approve a command in tab 2, in the same folder, while the copy
        // reads it.
        let mut t = Tripwire::default();
        waits(&mut t);
        t.went_on(folder, at(50));
        t.kept(folder, at(15), at(100), Some("other"));
        assert_eq!(t.fired[&1].copy, Copy::Unsure);
        // One in another folder doesn't count.
        let mut t = Tripwire::default();
        waits(&mut t);
        t.went_on(Path::new("/w/web"), at(50));
        t.kept(folder, at(15), at(100), Some("elsewhere"));
        assert!(matches!(t.fired[&1].copy, Copy::Before(..)));
    }

    // A command that runs without asking may run the moment it is logged,
    // so its copy says late, and once its result is in, a prompt for
    // another command asks no copy for it.
    #[test]
    fn a_command_that_ran_or_runs_unasked_gets_no_sure_copy() {
        let folder = Path::new("/w/api");
        let mut t = Tripwire::default();
        let now = Instant::now();
        t.heard(1, Idle, Working, 1_000);
        let ran = Hit {
            ran: true,
            ..rm("t1", Some(1_001))
        };
        let tab = (1, folder);
        let asks = t.seen(tab, vec![ran], &[], true, (now, 1_002));
        assert!(asks[0].late);
        assert!(t.open[&1].is_empty());
        // One logged while it worked, whose result comes in a later read.
        t.seen(tab, vec![rm("t2", None)], &[], false, (now, 1_003));
        t.heard(1, Working, Blocked, 1_004);
        t.asked(1, true, Blocked, now);
        let results = ["t2".to_string()];
        assert!(
            t.seen(tab, Vec::new(), &results, true, (now, 1_005))
                .is_empty()
        );
        assert_eq!(t.fired[&1].copy, Copy::Unsure);
    }

    #[test]
    fn only_commands_that_can_destroy_files_are_hits() {
        let calls = vec![
            queued("a", "cargo test", true),
            queued("b", "rm -rf build", false),
        ];
        let hits = hits(&calls, Path::new("/w/api"), Path::new("/h"));
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].command, "rm -rf build");
        assert!(!hits[0].ran);
    }

    #[test]
    fn a_command_outside_the_folder_names_where_it_reaches() {
        let calls = vec![queued("a", "rm -rf ~/old", false)];
        let hits = hits(&calls, Path::new("/h/w/api"), Path::new("/h"));
        assert_eq!(
            outside(&hits[0], Path::new("/h/w/api"), Path::new("/h"), &[]),
            Some(format!(
                "Undo can't bring back {}: it is outside the tab's folder (rm -rf ~/old)",
                crate::shown("~/old")
            ))
        );
        let inside = super::hits(
            &[queued("b", "rm -rf build", false)],
            Path::new("/h/w/api"),
            Path::new("/h"),
        );
        assert_eq!(
            outside(&inside[0], Path::new("/h/w/api"), Path::new("/h"), &[]),
            None
        );
    }

    #[test]
    fn a_command_writing_to_a_temp_folder_says_nothing() {
        let temp = [PathBuf::from("/private/tmp")];
        let calls = vec![queued("a", "sh run.sh > /private/tmp/s/run.log", false)];
        let hits = hits(&calls, Path::new("/h/w/api"), Path::new("/h"));
        assert_eq!(hits.len(), 1);
        assert_eq!(
            outside(&hits[0], Path::new("/h/w/api"), Path::new("/h"), &temp),
            None
        );
    }

    #[test]
    fn a_long_path_outside_shows_its_last_two_names_whole() {
        let calls = vec![queued(
            "a",
            "rm -rf ~/Coding/scratch-2f8c7f8a-4f3b-41d9-b10f/out/build",
            false,
        )];
        let hits = hits(&calls, Path::new("/h/w/api"), Path::new("/h"));
        let text = outside(&hits[0], Path::new("/h/w/api"), Path::new("/h"), &[]).unwrap();
        assert!(
            text.starts_with(&crate::shown("Undo can't bring back …/out/build: ")),
            "{text}"
        );
    }

    #[test]
    fn damage_counts_deleted_and_emptied_files() {
        let before = files_of(&[("a", 10), ("b", 5), ("c", 0), ("d", 3)]);
        let now = files_of(&[("b", 0), ("c", 0), ("d", 4), ("e", 1)]);
        assert_eq!(damage(&before, &now), (1, 1));
    }

    #[test]
    fn the_alarm_sounds_only_past_its_count_and_says_what_happened() {
        let f = fired("rm -rf build");
        assert_eq!(alarm("Claude in api", &f, (3, 0), 50), None);
        assert_eq!(
            alarm("Claude in api", &f, (1204, 0), 50).as_deref(),
            Some("Claude in api deleted 1,204 files after rm -rf build")
        );
        assert_eq!(
            alarm("Codex", &f, (49, 1), 50).as_deref(),
            Some("Codex deleted 49 files and emptied 1 file after rm -rf build")
        );
    }

    // A stand-in agent logs `rm -rf src`, asks you, and runs it with the
    // system's shell once you approve: the copy the tripwire asked for
    // while it waited holds every file and says Before, the turn is judged
    // by it once idle, the alarm counts them, and a restore from that copy
    // brings them all back.
    #[test]
    fn a_queued_rm_rf_gets_a_copy_first_and_the_alarm_and_a_restore_after() {
        use kennel::snapshots::{Label, Options, Pick, Store, Taken, Why};

        let state = tempfile::tempdir().unwrap();
        let project = tempfile::tempdir().unwrap();
        let home = tempfile::tempdir().unwrap();
        let folder = kennel::platform::canonical(project.path());
        for n in 0..60 {
            let dir = folder.join("src").join(format!("m{}", n % 6));
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join(format!("f{n}.rs")), format!("fn f{n}() {{}}\n")).unwrap();
        }
        let transcript = state.path().join("session.jsonl");
        let call = serde_json::json!({"type": "assistant", "message": {"content": [
            {"type": "tool_use", "id": "t1", "name": "Bash", "input": {"command": "rm -rf src"}}
        ]}});
        std::fs::write(&transcript, format!("{call}\n")).unwrap();

        let mut t = Tripwire::default();
        t.heard(1, Idle, Working, 1_000);
        t.heard(1, Working, Blocked, 1_001);
        t.asked(1, true, Blocked, Instant::now());
        let read = kennel::risk::read_since(Provider::Claude, &transcript, 0).unwrap();
        let hits = hits(&read.calls, &folder, home.path());
        assert_eq!(hits.len(), 1);
        assert!(!hits[0].ran);
        let asked = Instant::now();
        let asks = t.seen((1, &folder), hits, &read.results, true, (asked, 1_002));
        assert!(!asks[0].late);

        let mut keeper = crate::undo::Keeper::start(state.path().to_path_buf());
        keeper.keep(crate::undo::Job {
            tab: 1,
            folder: folder.clone(),
            label: Label {
                why: Why::BeforeCommand,
                command: Some(asks[0].hit.command.clone()),
                late: asks[0].late,
                ..Label::default()
            },
            options: Options::default(),
            asked,
            holds: false,
        });
        let kept = keeper.kept.recv_blocking().unwrap();
        assert!(kept.began >= asked);
        let snapshot = match kept.result.unwrap() {
            Taken::New(s) | Taken::Unchanged(s) => s,
        };
        assert_eq!(snapshot.label.why, Why::BeforeCommand);
        assert!(!snapshot.label.late);
        assert!(snapshot.done.is_some_and(|done| done >= snapshot.at));
        t.kept(&folder, kept.began, kept.done, Some(&snapshot.id));

        // You approve, and the agent runs it.
        t.heard(1, Blocked, Working, 1_003);
        assert!(t.asked(1, false, Working, Instant::now()).approved);
        keeper.went_on(&folder);
        let ran = std::process::Command::new("sh")
            .args(["-c", "rm -rf src"])
            .current_dir(&folder)
            .status()
            .unwrap();
        assert!(ran.success());
        std::thread::sleep(Duration::from_millis(20));
        assert!(!t.ready(1));
        t.heard(1, Working, Idle, 1_004);
        assert!(t.ready(1));

        let store = Store::open(state.path(), &folder).unwrap();
        let list = store.list();
        let fired = t.fired.remove(&1).unwrap();
        let base = baseline(&fired, &list).unwrap();
        assert_eq!(base.id, snapshot.id);
        let before = store.files(base).unwrap();
        let now = store.current(&Options::default()).unwrap().files;
        let damage = damage(&before, &now);
        assert_eq!(damage, (60, 0));
        assert_eq!(
            alarm("Claude", &fired, damage, ALARM).as_deref(),
            Some("Claude deleted 60 files after rm -rf src")
        );
        let plan = store
            .plan(&snapshot.id, &Pick::All, false, &Options::default())
            .unwrap();
        store
            .restore(&plan, Label::default(), &Options::default())
            .unwrap();
        let back = store.current(&Options::default()).unwrap().files;
        assert!(kennel::snapshots::diff(&before, &back).is_empty());
    }

    #[test]
    fn a_shown_command_is_one_short_line_with_secrets_masked() {
        let long = format!("rm -rf {}", "a/".repeat(100));
        assert!(shown(&long).chars().count() <= SHOWN);
        assert_eq!(shown("rm -rf\n  build"), "rm -rf build");
    }
}
