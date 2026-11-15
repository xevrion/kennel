// The copies kept of agent tabs' folders, so the tab's timeline can undo
// what an agent did (kennel::snapshots, ui/timeline.rs). One thread of its
// own takes them, one at a time and at a low priority, so a snapshot never
// holds up the window or an agent. Asking for a folder that is already
// waiting its turn adds nothing: the snapshot it gets sees the newest files
// anyway.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use kennel::signs::Told;
use kennel::snapshots::{self, Error, Label, Options, Snapshot, Store, Taken, Why};
use kennel::term::Activity;

use crate::app::Tab;
use crate::platform;

// While an agent keeps working, another copy this often.
pub const EVERY: Duration = Duration::from_secs(5 * 60);
// A copy asked for as a tab started or its agent went to work that only
// starts this much later (behind a big folder's first copy, say) is no
// longer the folder as the agent found it, and doesn't say it is.
const LATE: Duration = Duration::from_secs(1);

pub struct Job {
    pub tab: u64,
    pub folder: PathBuf,
    pub label: Label,
    pub options: Options,
    pub asked: Instant,
}

// What a snapshot of a folder came to.
pub struct Kept {
    pub folder: PathBuf,
    pub result: Result<Taken, Error>,
}

pub struct Keeper {
    jobs: mpsc::Sender<Job>,
    waiting: Arc<Mutex<HashSet<PathBuf>>>,
    pub kept: async_channel::Receiver<Kept>,
    // When each tab was last copied, for the copies taken while it works.
    pub last: HashMap<u64, Instant>,
    // The last error each folder had, so it is said once, not every time.
    pub failing: HashMap<PathBuf, String>,
}

impl Keeper {
    pub fn start(state: PathBuf) -> Keeper {
        let (jobs, inbox) = mpsc::channel::<Job>();
        let (tell, kept) = async_channel::unbounded();
        let waiting = Arc::new(Mutex::new(HashSet::new()));
        let queued = waiting.clone();
        let started = thread::Builder::new()
            .name("kennel-snapshots".into())
            .spawn(move || {
                platform::process::background_thread();
                // Kept open, so each knows how big it is without counting.
                let mut stores: HashMap<PathBuf, Store> = HashMap::new();
                for job in inbox {
                    queued
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .remove(&job.folder);
                    let mut label = job.label;
                    label.late = label.why.starts_turn() && job.asked.elapsed() > LATE;
                    let result = match stores.get(&job.folder) {
                        Some(store) => store.take(label, &job.options),
                        None => Store::open(&state, &job.folder).and_then(|store| {
                            let taken = store.take(label, &job.options);
                            stores.insert(job.folder.clone(), store);
                            taken
                        }),
                    };
                    let kept = Kept {
                        folder: job.folder,
                        result,
                    };
                    if tell.send_blocking(kept).is_err() {
                        break;
                    }
                }
            });
        if started.is_err() {
            eprintln!("kennel: couldn't start the thread that keeps copies for undo");
        }
        Keeper {
            jobs,
            waiting,
            kept,
            last: HashMap::new(),
            failing: HashMap::new(),
        }
    }

    // Queues a snapshot. False when the folder was waiting already.
    pub fn keep(&mut self, job: Job) -> bool {
        self.last.insert(job.tab, Instant::now());
        let fresh = self
            .waiting
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(job.folder.clone());
        fresh && self.jobs.send(job).is_ok()
    }
}

// Which tabs get copies: agents, not plain shells, and only in a folder
// kennel covers (not the home folder itself, nor a whole disk).
pub fn covers(tab: &Tab, home: &Path) -> bool {
    !tab.spec.is_shell() && tab.spec.cwd.is_dir() && snapshots::covers(&tab.spec.cwd, home)
}

// The copy a tab's status going from `before` to `now` asks for: one as
// its agent goes to work. Read from its output (kennel::signs), a turn is
// known only seconds after it began, so that copy is the folder while it
// worked, not before.
pub fn turn_copy(before: Activity, now: Told) -> Option<Why> {
    match now {
        (Activity::Working, _) if before == Activity::Working => None,
        (Activity::Working, None) => Some(Why::Working),
        (Activity::Working, Some(_)) => Some(Why::StillWorking),
        _ => None,
    }
}

pub fn label(tab: &Tab, why: Why) -> Label {
    Label {
        why,
        tab: Some(tab.name()),
        agent: Some(tab.spec.label().to_string()),
        session: tab.spec.session.clone(),
        late: false,
    }
}

// "Before claude in api-fix started", for the timeline.
pub fn describe(snapshot: &Snapshot) -> String {
    let label = &snapshot.label;
    let who = match (&label.agent, &label.tab) {
        (Some(agent), Some(tab)) if agent != tab => format!("{agent} in {tab}"),
        (Some(agent), _) => agent.clone(),
        (None, Some(tab)) => tab.clone(),
        (None, None) => "an agent".into(),
    };
    match label.why {
        Why::Started if label.late => format!("After {who} started"),
        Why::Started => format!("Before {who} started"),
        Why::Working if label.late => format!("While {who} worked"),
        Why::Working => format!("Before {who} went to work"),
        Why::StillWorking => format!("While {who} worked"),
        Why::BeforeRestore => "Before a restore".into(),
        Why::BeforeUndo => "Before undoing a restore".into(),
        Why::Other => "A copy from a newer kennel".into(),
    }
}

// What a failed snapshot tells you, once.
pub fn failure(folder: &Path, home: &Path, error: &Error) -> String {
    let name = kennel::paths::tilde(folder, home);
    match error {
        Error::Full => format!(
            "Undo couldn't keep a copy of {name}: the disk is full. The agent goes on as usual"
        ),
        error => format!("Undo couldn't keep a copy of {name}: {error}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snapshot(label: Label) -> Snapshot {
        Snapshot {
            version: 1,
            id: "x".into(),
            at: 0,
            label,
            root: String::new(),
            content: String::new(),
            files: 0,
            bytes: 0,
            skipped: Vec::new(),
        }
    }

    #[test]
    fn a_turn_read_from_output_is_copied_as_while_it_worked() {
        use kennel::signs::Source;
        use kennel::term::Activity::*;
        assert_eq!(turn_copy(Idle, (Working, None)), Some(Why::Working));
        assert_eq!(turn_copy(Blocked, (Working, None)), Some(Why::Working));
        assert_eq!(
            turn_copy(Idle, (Working, Some(Source::Output))),
            Some(Why::StillWorking)
        );
        // Only going to work asks for one.
        assert_eq!(turn_copy(Working, (Working, Some(Source::Output))), None);
        assert_eq!(turn_copy(Working, (Idle, Some(Source::Output))), None);
        assert_eq!(turn_copy(Idle, (Blocked, Some(Source::Bell))), None);
    }

    #[test]
    fn rows_say_who_was_about_to_work() {
        let label = |why, agent: Option<&str>, tab: Option<&str>| Label {
            why,
            agent: agent.map(String::from),
            tab: tab.map(String::from),
            session: None,
            late: false,
        };
        let say = |l| describe(&snapshot(l));
        assert_eq!(
            say(label(Why::Started, Some("claude"), Some("api-fix"))),
            "Before claude in api-fix started"
        );
        assert_eq!(
            say(label(Why::Working, Some("codex"), Some("codex"))),
            "Before codex went to work"
        );
        assert_eq!(
            say(label(Why::StillWorking, None, Some("api"))),
            "While api worked"
        );
        assert_eq!(
            say(label(Why::BeforeRestore, None, None)),
            "Before a restore"
        );
    }

    #[test]
    fn a_copy_that_waited_its_turn_doesnt_say_it_is_from_before() {
        let state = tempfile::tempdir().unwrap();
        let folder = tempfile::tempdir().unwrap();
        std::fs::write(folder.path().join("a.txt"), "a").unwrap();
        let mut keeper = Keeper::start(state.path().to_path_buf());
        let label = Label {
            why: Why::Working,
            agent: Some("claude".into()),
            tab: Some("api-fix".into()),
            session: None,
            late: false,
        };
        // Asked for as the agent went to work, but taken seconds later,
        // behind a big folder's first copy: the agent was at work by then.
        keeper.keep(Job {
            tab: 1,
            folder: folder.path().to_path_buf(),
            label: label.clone(),
            options: Options::default(),
            asked: Instant::now() - Duration::from_secs(5),
        });
        let kept = keeper.kept.recv_blocking().unwrap().result.unwrap();
        assert!(kept.snapshot().label.late);
        assert_eq!(describe(kept.snapshot()), "While claude in api-fix worked");
        // One taken at once is from before.
        std::fs::write(folder.path().join("a.txt"), "b").unwrap();
        keeper.keep(Job {
            tab: 1,
            folder: folder.path().to_path_buf(),
            label,
            options: Options::default(),
            asked: Instant::now(),
        });
        let kept = keeper.kept.recv_blocking().unwrap().result.unwrap();
        assert!(!kept.snapshot().label.late);
        assert_eq!(
            describe(kept.snapshot()),
            "Before claude in api-fix went to work"
        );
    }

    #[test]
    fn a_folder_waiting_its_turn_is_queued_once() {
        let state = tempfile::tempdir().unwrap();
        let folder = tempfile::tempdir().unwrap();
        std::fs::write(folder.path().join("a.txt"), "a").unwrap();
        let mut keeper = Keeper::start(state.path().to_path_buf());
        let job = || Job {
            tab: 1,
            folder: folder.path().to_path_buf(),
            label: Label::default(),
            options: Options::default(),
            asked: Instant::now(),
        };
        // Each one that starts lets one more wait, but asking again while
        // one waits adds nothing.
        let queued = (0..20).filter(|_| keeper.keep(job())).count();
        assert!((1..10).contains(&queued), "{queued}");
        let kept = keeper.kept.recv_blocking().unwrap();
        assert!(matches!(kept.result, Ok(Taken::New(_))));
        assert_eq!(kept.folder, folder.path());
    }
}
