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

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Instant;

use kennel::paths::tilde;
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
    // And it had read the folder before you approved the command.
    Before(String),
}

#[derive(Default)]
pub struct Tripwire {
    pub watches: HashMap<u64, Watch>,
    // The first command seen in each tab's turn, until the turn is judged.
    pub fired: HashMap<u64, Fired>,
    // The commands each tab's turn queued that have no result yet, and
    // whether a copy was asked for while one waited on you.
    pub open: HashMap<u64, Vec<(Hit, bool)>>,
    // When you approved a command in each tab's turn: it went from waiting
    // on you to working.
    pub approved: HashMap<u64, Vec<Instant>>,
    // When each tab's turn began, in unix milliseconds.
    pub began: HashMap<u64, u64>,
    // A read of the transcripts is under way.
    pub reading: bool,
}

// What a tab's status changing means for the tripwire.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Heard {
    // You approved a command: copies still to read the folder before one
    // say late (undo::Keeper::went_on).
    pub approved: bool,
    // It waits on you now: read its transcript at once, for the copy to
    // be taken while the command can't run.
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
    // Tab `id` went from `before` to `now`, at `at` (`wall` in unix
    // milliseconds). A turn runs from going to work until idle again, and
    // waiting on you in between is part of it.
    pub fn heard(
        &mut self,
        id: u64,
        before: Activity,
        now: Activity,
        at: Instant,
        wall: u64,
    ) -> Heard {
        let (was, is) = (in_turn(before), in_turn(now));
        if is && !was {
            self.fired.remove(&id);
            self.open.remove(&id);
            self.approved.remove(&id);
            self.began.insert(id, wall);
        }
        let approved = before == Activity::Blocked && now == Activity::Working;
        if approved {
            self.approved.entry(id).or_default().push(at);
        }
        let ended = was && !is;
        if ended {
            if let Some(fired) = self.fired.get_mut(&id) {
                fired.ended = true;
            }
            self.open.remove(&id);
        }
        Heard {
            approved,
            look: now == Activity::Blocked && before != Activity::Blocked,
            ended,
        }
    }

    // How many commands you have approved in the tab's turn: a read that
    // began at one count and ends at another may have seen a command you
    // let run since.
    pub fn approvals(&self, id: u64) -> usize {
        self.approved.get(&id).map_or(0, Vec::len)
    }

    // One read of tab `id`'s transcript found `hits` and the `results` of
    // calls, at `at`; `waiting` when the tab waits on you now and you
    // approved nothing since the read began, so no command it logged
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
    // approved nothing in that tab before it was done; with an approval in
    // between, the command may have run while it read, and the turn goes
    // by an older copy, as it does when the copy failed (`snapshot` None).
    // Returns the tabs whose turn can be judged now.
    pub fn kept(
        &mut self,
        folder: &Path,
        began: Instant,
        done: Instant,
        snapshot: Option<&str>,
    ) -> Vec<u64> {
        let mut ids = Vec::new();
        for (id, fired) in self.fired.iter_mut().filter(|(_, f)| f.folder == folder) {
            let Copy::Asked(asked) = fired.copy else {
                continue;
            };
            if began < asked {
                continue;
            }
            let approved = (self.approved.get(id))
                .is_some_and(|list| list.iter().any(|t| *t >= asked && *t <= done));
            fired.copy = match snapshot {
                Some(id) if !approved => Copy::Before(id.to_string()),
                _ => Copy::Unsure,
            };
            ids.push(*id);
        }
        ids.sort_unstable();
        ids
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
        Copy::Before(id) => list.iter().find(|s| s.id == *id),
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

// "rm -rf ~/old is outside what undo covers", for a command aimed at a
// path the tab's folder doesn't hold.
pub fn outside(hit: &Hit, cwd: &Path, home: &Path) -> Option<String> {
    let risk = hit.risks.iter().find(|r| r.outside)?;
    let path = risk.paths.iter().find(|p| !p.starts_with(cwd))?;
    Some(format!(
        "{} reaches {}, outside what undo covers",
        shown(&hit.command),
        tilde(path, home)
    ))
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
// "claude in api deleted 1,204 files after rm -rf build".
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
        assert_eq!(t.heard(1, Idle, Working, at(0), 1_000), Heard::default());
        // The read that saw it began while the agent worked: its copy may
        // be after it, and says so.
        let tab = (1, folder);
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
        let asked = t.heard(1, Working, Blocked, at(20), 1_120);
        assert_eq!(
            asked,
            Heard {
                look: true,
                ..Heard::default()
            }
        );
        assert!(!t.fired[&1].ended);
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
        assert_eq!(t.fired[&1].copy, Copy::Before("sure".into()));
        // You approve: copies still to read the folder say late. The turn
        // goes on, and keeps its command.
        let approved = t.heard(1, Blocked, Working, at(60), 1_160);
        assert!(approved.approved && !approved.ended);
        assert!(t.fired.contains_key(&1));
        assert!(!t.ready(1));
        // Only idle ends it.
        assert!(t.heard(1, Working, Idle, at(90), 1_190).ended);
        assert!(t.ready(1));
        let list = [
            record("after", 1_150, Some(1_170)),
            record("sure", 1_130, Some(1_150)),
        ];
        assert_eq!(baseline(&t.fired[&1], &list).unwrap().id, "sure");
        // The next turn starts clean.
        t.heard(1, Idle, Working, at(100), 1_200);
        assert!(!t.fired.contains_key(&1) && t.approvals(1) == 0);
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
        t.heard(1, Idle, Working, at(0), 1_000);
        t.heard(1, Working, Blocked, at(10), 1_010);
        let tab = (1, folder);
        let asks = t.seen(tab, vec![rm("t1", Some(1_005))], &[], true, (at(20), 1_020));
        assert!(!asks[0].late);
        t.heard(1, Blocked, Working, at(30), 1_030);
        t.heard(1, Working, Idle, at(40), 1_040);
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
        t.heard(1, Idle, Blocked, at(0), 1_000);
        t.seen(tab, vec![rm("t1", None)], &[], true, (at(10), 1_010));
        t.heard(1, Blocked, Idle, at(20), 1_020);
        assert_eq!(t.kept(folder, at(15), at(18), None), vec![1]);
        // With no time in the record, the turn's start stands in for it.
        assert_eq!(t.fired[&1].logged, Some(1_000));
    }

    // A command that runs without asking may run the moment it is logged,
    // so its copy says late, and once its result is in, a prompt for
    // another command asks no copy for it.
    #[test]
    fn a_command_that_ran_or_runs_unasked_gets_no_sure_copy() {
        let folder = Path::new("/w/api");
        let mut t = Tripwire::default();
        let now = Instant::now();
        t.heard(1, Idle, Working, now, 1_000);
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
        t.heard(1, Working, Blocked, now, 1_004);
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
            outside(&hits[0], Path::new("/h/w/api"), Path::new("/h")).as_deref(),
            Some("rm -rf ~/old reaches ~/old, outside what undo covers")
        );
        let inside = super::hits(
            &[queued("b", "rm -rf build", false)],
            Path::new("/h/w/api"),
            Path::new("/h"),
        );
        assert_eq!(
            outside(&inside[0], Path::new("/h/w/api"), Path::new("/h")),
            None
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
        assert_eq!(alarm("claude in api", &f, (3, 0), 50), None);
        assert_eq!(
            alarm("claude in api", &f, (1204, 0), 50).as_deref(),
            Some("claude in api deleted 1,204 files after rm -rf build")
        );
        assert_eq!(
            alarm("codex", &f, (49, 1), 50).as_deref(),
            Some("codex deleted 49 files and emptied 1 file after rm -rf build")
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
        t.heard(1, Idle, Working, Instant::now(), 1_000);
        t.heard(1, Working, Blocked, Instant::now(), 1_001);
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
        t.heard(1, Blocked, Working, Instant::now(), 1_003);
        keeper.went_on(&folder);
        let ran = std::process::Command::new("sh")
            .args(["-c", "rm -rf src"])
            .current_dir(&folder)
            .status()
            .unwrap();
        assert!(ran.success());
        std::thread::sleep(Duration::from_millis(20));
        assert!(!t.ready(1));
        t.heard(1, Working, Idle, Instant::now(), 1_004);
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
            alarm("claude", &fired, damage, ALARM).as_deref(),
            Some("claude deleted 60 files after rm -rf src")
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
