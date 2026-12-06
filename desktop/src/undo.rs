// The copies kept of agent tabs' folders, so the tab's timeline can undo
// what an agent did (kennel::snapshots, ui/timeline.rs). One thread of its
// own takes them, one at a time and the ones no tab waits on at a low
// priority, so a snapshot never holds up the window or an agent, and tabs
// woken together never read their folders all at once. Asking for a folder
// that is already waiting its turn adds nothing: the snapshot it gets sees
// the newest files anyway.
//
// A tab's first copy is taken before its agent starts: the tab holds the
// agent back until the copy is whole (`begin`, `hold`, and Status::Holding
// in app.rs). Those copies go ahead of the ones taken while agents work.

use std::collections::{HashMap, VecDeque};
use std::panic::{self, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError, Weak};
use std::thread;
use std::time::{Duration, Instant};

use kennel::launch::Launch;
use kennel::signs::Told;
use kennel::snapshots::{self, Error, Label, Options, Snapshot, Store, Taken, Uncovered, Why};
use kennel::state::NotRun;
use kennel::term::Activity;

use crate::app::{Starting, Status, Tab};
use crate::names;
use crate::platform;
use crate::prefs::Prefs;

// While an agent keeps working, another copy this often.
pub const EVERY: Duration = Duration::from_secs(5 * 60);
// A copy asked for as an agent went to work that only starts this much
// later (behind a big folder's first copy, say) is no longer the folder as
// the agent found it, and doesn't say it is.
const LATE: Duration = Duration::from_secs(1);

pub struct Job {
    pub tab: u64,
    pub folder: PathBuf,
    pub label: Label,
    pub options: Options,
    pub asked: Instant,
    // A tab's agent waits for this copy to start (see `hold`).
    pub holds: bool,
}

// What a snapshot of a folder came to, and when it began reading the
// folder: a tab that asked before then may start its agent.
pub struct Kept {
    pub folder: PathBuf,
    pub began: Instant,
    // When it had read the folder, or a moment after: what was done to the
    // folder later is not in it (the tripwire goes by this).
    pub done: Instant,
    // Whether a tab waited on it as it began, so it ran at the usual
    // priority (`runs_in_background`). Only such a copy lets a held tab
    // start (`released`).
    holds: bool,
    pub result: Result<Taken, Error>,
}

// What asking for a copy did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Asked {
    Queued,
    // The folder was waiting its turn already; that copy serves both.
    Joined,
    // No thread is there to take it.
    Off,
}

struct Waiting {
    job: Job,
    // The copy asked for as an agent went to work that a held one also
    // serves, with its label and when it was asked: what it goes back to
    // if the tabs waiting on it sleep or close (`cancel`).
    besides: Option<(Label, Instant)>,
}

// The copy being taken now. `starts` when it says "Before ... started",
// `holds` when a tab waited on it as it began. `said` is its label, which
// the thread reads only once the copy has read the folder
// (Store::take_before), so a tab started early (`rush`) or one put to
// sleep (`cancel`) while it reads still changes what it says. `tab` is
// the tab that label names.
struct Copying {
    folder: PathBuf,
    began: Instant,
    tab: u64,
    said: Arc<Mutex<Label>>,
    starts: bool,
    holds: bool,
}

impl Copying {
    // The tab it was for no longer waits: it speaks for `heir` from now on,
    // and stays late if it was.
    fn speak_for(&mut self, (tab, label): (u64, Label)) {
        self.tab = tab;
        let mut said = self.said.lock().unwrap_or_else(PoisonError::into_inner);
        *said = Label {
            late: said.late,
            ..label
        };
    }

    fn mark_late(&self) {
        self.said
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .late = true;
    }
}

// A tab whose agent waits for a copy of its folder: when it asked, and the
// label a copy taken for it carries.
struct Held {
    folder: PathBuf,
    asked: Instant,
    label: Label,
}

// Kept under the lock the thread takes too, with the tabs held, so a
// held tab's Ticket can let go of its place from wherever the tab stops.
#[derive(Default)]
struct Queue {
    jobs: VecDeque<Waiting>,
    copying: Option<Copying>,
    // Tabs whose agent waits for a copy of their folder.
    held: HashMap<u64, Held>,
    closed: bool,
}

// What a tab whose agent waits for a copy waits behind (render_holding in
// ui/pane.rs).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Wait {
    // Its own folder's copy, taken now or next.
    Own,
    // Another folder's copy, taken now or next. Copies go one at a time
    // and one that has begun runs to the end.
    Behind(PathBuf),
}

type Shared = Arc<(Mutex<Queue>, Condvar)>;

fn lock(shared: &Shared) -> MutexGuard<'_, Queue> {
    shared.0.lock().unwrap_or_else(PoisonError::into_inner)
}

pub struct Keeper {
    queue: Shared,
    running: bool,
    pub kept: async_channel::Receiver<Kept>,
    // When each tab was last copied, for the copies taken while it works.
    pub last: HashMap<u64, Instant>,
    // The last error each folder had, so it is said once, not every time.
    pub failing: HashMap<PathBuf, String>,
}

// A held tab's place in the queue, kept in its Status::Holding. However
// the tab stops waiting, put to sleep, closed or dropped as kennel quits,
// the status goes and this with it, which lets go of a copy only that tab
// waited for (`cancel`). So no way of stopping a tab can forget to.
pub struct Ticket {
    tab: u64,
    queue: Weak<(Mutex<Queue>, Condvar)>,
}

impl Ticket {
    // A place in no queue, for the KENNEL_DEMO step that shows the
    // waiting pane without a copy (ui/demo.rs), and for tests.
    #[cfg(any(test, debug_assertions))]
    pub fn detached() -> Ticket {
        Ticket {
            tab: 0,
            queue: Weak::new(),
        }
    }
}

impl Drop for Ticket {
    fn drop(&mut self) {
        if let Some(queue) = self.queue.upgrade() {
            cancel(&mut lock(&queue), self.tab);
        }
    }
}

impl Keeper {
    pub fn start(state: PathBuf) -> Keeper {
        let (mut keeper, tell) = Keeper::new();
        keeper.running = keeper.run(state, tell);
        if !keeper.running {
            eprintln!("kennel-desktop: couldn't start the thread that keeps copies for undo");
        }
        keeper
    }

    // A keeper with no thread yet. Tests queue jobs on it before `run`, so
    // the order they are taken in doesn't depend on timing.
    fn new() -> (Keeper, async_channel::Sender<Kept>) {
        let (tell, kept) = async_channel::unbounded();
        let keeper = Keeper {
            queue: Arc::default(),
            running: true,
            kept,
            last: HashMap::new(),
            failing: HashMap::new(),
        };
        (keeper, tell)
    }

    // Starts the thread that takes the queued copies, one at a time. False
    // when there is no thread to be had.
    fn run(&self, state: PathBuf, tell: async_channel::Sender<Kept>) -> bool {
        let shared = self.queue.clone();
        let started = thread::Builder::new()
            .name("kennel-snapshots".into())
            .spawn(move || {
                // Kept open, so each knows how big it is without counting.
                let mut stores: HashMap<PathBuf, Store> = HashMap::new();
                while let Some((waiting, said, began)) = next(&shared) {
                    let background = runs_in_background(&waiting.job);
                    let holds = waiting.job.holds;
                    let Job {
                        folder, options, ..
                    } = waiting.job;
                    let mut work = || take(&mut stores, &state, &folder, &options, &said);
                    // A copy a tab waits on runs at the usual priority, so
                    // the tab starts as soon as it can; the rest in the
                    // background (`lower`). A copy that panics still
                    // answers, so a tab waiting on it starts.
                    let result = panic::catch_unwind(AssertUnwindSafe(|| match background {
                        true => lower(work),
                        false => work(),
                    }))
                    .unwrap_or_else(|_| {
                        let error = std::io::Error::other("Kennel's copy stopped short");
                        Err(Error::Io("keep a copy of the folder".into(), error))
                    });
                    lock(&shared).copying = None;
                    let kept = Kept {
                        folder,
                        began,
                        done: Instant::now(),
                        holds,
                        result,
                    };
                    if tell.send_blocking(kept).is_err() {
                        break;
                    }
                }
            });
        started.is_ok()
    }

    // Queues a snapshot, or leaves it to the one of the same folder that is
    // waiting already. A copy a tab waits on goes ahead of the rest, behind
    // the others tabs wait on.
    pub fn keep(&mut self, job: Job) -> Asked {
        if !self.running {
            return Asked::Off;
        }
        self.last.insert(job.tab, Instant::now());
        let mut queue = lock(&self.queue);
        if matches!(
            job.label.why,
            Why::Working | Why::StillWorking | Why::BeforeCommand
        ) {
            back_at_work(&mut queue, &job);
        }
        // A copy of the folder that began after the tab asked frees it
        // (`released`), so a second one would only read it again. Only one
        // a tab waits on: a copy begun as an agent went to work, in the
        // moment between the tab asking and getting here, runs in the
        // background and says it is about that agent.
        let began_after = (queue.copying.as_ref())
            .is_some_and(|c| c.folder == job.folder && c.holds && c.began >= job.asked);
        if job.holds && began_after {
            return Asked::Joined;
        }
        if let Some(at) = queue.jobs.iter().position(|w| w.job.folder == job.folder) {
            let there = &mut queue.jobs[at];
            let there_holds = there.job.holds;
            let ends = job.label.why == Why::TurnEnded;
            let there_ends = there.job.label.why == Why::TurnEnded;
            if ends && !there_holds && there.job.label.why == Why::StillWorking {
                // Not begun yet, so it will see the folder as the turn left
                // it: it marks the turn's end instead.
                there.job.tab = job.tab;
                there.job.label = job.label;
                there.job.asked = job.asked;
            } else if there_ends && !job.holds && !ends {
                // A copy waiting to mark the end of a turn is no copy from
                // before the one going on now: joined to it, this turn would
                // have no start, and that copy, saying the turn before it
                // had ended, would hold some of this one. So it gets a copy
                // of its own, after that one, or ahead of it before a
                // command.
                match urgent(&job) {
                    true => ahead(&mut queue.jobs, Waiting { job, besides: None }),
                    false => queue.jobs.push_back(Waiting { job, besides: None }),
                }
                self.queue.1.notify_one();
                return Asked::Queued;
            } else if ends {
                // The copy waiting marks something else (another tab's
                // turn, or a tab waiting on it). Joined to it, this turn
                // would have no end and no receipt, so its end is a copy of
                // its own after that one, unless one is queued already.
                let marked = (queue.jobs.iter()).any(|w| {
                    w.job.folder == job.folder
                        && w.job.tab == job.tab
                        && w.job.label.why == Why::TurnEnded
                });
                if !marked {
                    queue.jobs.push_back(Waiting { job, besides: None });
                    self.queue.1.notify_one();
                    return Asked::Queued;
                }
            } else if job.label.why == Why::Working
                && !job.holds
                && !there_holds
                && there.job.label.why == Why::StillWorking
            {
                // Not begun yet, so it will see the folder as this agent
                // found it: it marks this turn's start instead.
                there.job.tab = job.tab;
                there.job.label = job.label;
                there.job.asked = job.asked;
            } else if job.label.why == Why::Working
                && !job.holds
                && (there_holds || there.job.tab != job.tab || !there.job.label.why.starts_turn())
            {
                // The copy waiting marks something else: another tab's turn,
                // a tab waiting on it, or a command. Joined to it, this turn
                // would have no start of its own, and Store::turn_start
                // would go back to an older one, holding what was done in
                // between. So it gets a copy of its own after that one,
                // unless one is queued already.
                let marked = (queue.jobs.iter()).any(|w| {
                    w.job.folder == job.folder
                        && w.job.tab == job.tab
                        && !w.job.holds
                        && w.job.label.why == Why::Working
                });
                if !marked {
                    queue.jobs.push_back(Waiting { job, besides: None });
                    self.queue.1.notify_one();
                    return Asked::Queued;
                }
            } else if !job.holds && there.job.holds && there.besides.is_none() {
                there.besides = Some((job.label, job.asked));
            } else if urgent(&job)
                && !there_holds
                && let Some(mut waiting) = queue.jobs.remove(at)
            {
                // Not begun yet, so it is still the folder before the
                // command: it goes ahead, and says so unless it marks an
                // agent's turn, which it keeps.
                if !waiting.job.label.why.starts_turn() {
                    waiting.job.tab = job.tab;
                    waiting.job.label = job.label;
                    waiting.job.asked = job.asked;
                }
                ahead(&mut queue.jobs, waiting);
            } else if job.holds
                && !there_holds
                && let Some(mut waiting) = queue.jobs.remove(at)
            {
                // It keeps the label of the agent that went to work: that
                // turn's mark is what the timeline and pruning go by.
                waiting.besides = Some((waiting.job.label.clone(), waiting.job.asked));
                waiting.job.holds = true;
                ahead(&mut queue.jobs, waiting);
            }
            return Asked::Joined;
        }
        let waiting = Waiting { job, besides: None };
        match waiting.job.holds || urgent(&waiting.job) {
            true => ahead(&mut queue.jobs, waiting),
            false => queue.jobs.push_back(waiting),
        }
        self.queue.1.notify_one();
        Asked::Queued
    }

    // Asks for the copy a starting tab's agent waits for. False when no
    // copy will come, and the agent should start at once.
    pub fn hold(&mut self, mut job: Job) -> bool {
        job.holds = true;
        let tab = job.tab;
        let held = Held {
            folder: job.folder.clone(),
            asked: job.asked,
            label: job.label.clone(),
        };
        if self.keep(job) == Asked::Off {
            return false;
        }
        lock(&self.queue).held.insert(tab, held);
        true
    }

    // What a held tab keeps in its status, so it lets go of its place
    // however it stops (Ticket).
    pub fn ticket(&self, tab: u64) -> Ticket {
        Ticket {
            tab,
            queue: Arc::downgrade(&self.queue),
        }
    }

    // The tabs a finished copy lets start: those that asked for a copy of
    // its folder before it began reading it. A failed copy lets them start
    // too, and says why in a toast (ui/copies.rs). A copy begun as an agent
    // went to work lets none start: the tab waits on one of its own.
    pub fn released(&mut self, kept: &Kept) -> Vec<u64> {
        if !kept.holds {
            return Vec::new();
        }
        let mut queue = lock(&self.queue);
        let mut ids: Vec<u64> = (queue.held.iter())
            .filter(|(_, held)| held.folder == kept.folder && held.asked <= kept.began)
            .map(|(id, _)| *id)
            .collect();
        ids.sort_unstable();
        for id in &ids {
            queue.held.remove(id);
        }
        ids
    }

    // A held tab you started anyway. The copy that would say "Before ...
    // started" of it no longer shows the folder as its agent found it: it
    // says so (`late`), unless another tab still waits on it, which then
    // speaks for it instead, queued or being taken. A copy taken as another
    // agent went to work keeps its label, which is about that agent.
    pub fn rush(&mut self, tab: u64) {
        let mut queue = lock(&self.queue);
        let queue = &mut *queue;
        let Some(rushed) = queue.held.remove(&tab) else {
            return;
        };
        let folder = &rushed.folder;
        let began = (queue.copying.as_ref())
            .filter(|c| c.folder == *folder && c.holds)
            .map(|c| c.began);
        // The copy being taken speaks for the tab only if the tab asked
        // before it began; otherwise the tab waited on a later one.
        if let Some(copying) = (queue.copying.as_mut())
            .filter(|c| c.folder == *folder && c.starts && c.holds && rushed.asked <= c.began)
        {
            let began = copying.began;
            match heir(&queue.held, folder, |asked| asked <= began) {
                Some(heir) if copying.tab == tab => copying.speak_for(heir),
                Some(_) => {}
                None => copying.mark_late(),
            }
        }
        let queued = (queue.jobs.iter_mut()).find(|w| {
            w.job.folder == *folder && w.job.tab == tab && w.job.label.why == Why::Started
        });
        if let Some(waiting) = queued {
            match heir(&queue.held, folder, |asked| began.is_none_or(|b| asked > b)) {
                Some((id, label)) => {
                    waiting.job.tab = id;
                    waiting.job.label = label;
                }
                None => waiting.job.label.late = true,
            }
        }
    }

    // You approved a command an agent in `folder` asked to run: a copy
    // before a command there that hasn't read the whole folder yet, queued
    // or being taken, may now see it run, and says late. Every one in the
    // folder, whichever tab asked for it, since saying After of a copy
    // that is whole only undersells it.
    pub fn went_on(&mut self, folder: &Path) {
        let mut queue = lock(&self.queue);
        let queue = &mut *queue;
        if let Some(copying) = (queue.copying.as_ref()).filter(|c| c.folder == folder) {
            let mut said = copying.said.lock().unwrap_or_else(PoisonError::into_inner);
            if said.why == Why::BeforeCommand {
                said.late = true;
            }
        }
        for waiting in queue.jobs.iter_mut().filter(|w| w.job.folder == folder) {
            if waiting.job.label.why == Why::BeforeCommand {
                waiting.job.label.late = true;
            }
            if let Some((label, _)) = waiting.besides.as_mut()
                && label.why == Why::BeforeCommand
            {
                label.late = true;
            }
        }
    }

    // A held tab put to sleep or closed (`cancel` below). Its Ticket does
    // this as the tab stops; tests call it on tabs they hold by hand.
    #[cfg(test)]
    pub fn cancel(&mut self, tab: u64) {
        cancel(&mut lock(&self.queue), tab);
    }

    // Whether a copy for the tab is being taken, waits its turn, or holds
    // its agent, so memory running low leaves the tab be until its copy is
    // whole (ui/tight.rs). `folder` is the tab's: a second tab's copy of a
    // folder joins the one already asked for, which keeps the first tab's
    // id (`keep`), so the folder says it is the second's too.
    pub fn busy_for(&self, tab: u64, folder: &Path) -> bool {
        let queue = lock(&self.queue);
        let ours = |id: u64, of: &Path| id == tab || of == folder;
        queue.held.contains_key(&tab)
            || queue
                .copying
                .as_ref()
                .is_some_and(|c| ours(c.tab, &c.folder))
            || queue.jobs.iter().any(|w| ours(w.job.tab, &w.job.folder))
    }

    // What a held tab's copy waits behind now, if it still waits.
    pub fn wait(&self, tab: u64) -> Option<Wait> {
        let queue = lock(&self.queue);
        let folder = &queue.held.get(&tab)?.folder;
        Some(match &queue.copying {
            Some(c) if c.folder == *folder => Wait::Own,
            Some(c) => Wait::Behind(c.folder.clone()),
            // Between two copies: its own is next, or another one is.
            None => match queue.jobs.front() {
                Some(w) if w.job.folder != *folder => Wait::Behind(w.job.folder.clone()),
                _ => Wait::Own,
            },
        })
    }
}

// A held tab put to sleep or closed: its agent no longer waits, and a copy
// queued only for it is not taken. One that was also asked for as an agent
// went to work goes back to being that. Another tab waiting on the folder
// keeps the queued copy only if it needs it: one that asked before the
// folder's copy now running began is let go by that one (`released`). A
// copy, queued or being taken, that spoke for this tab speaks for the one
// of them that asked first from then on (`heir`), as in `rush`, so
// starting that one early marks it late.
fn cancel(queue: &mut Queue, tab: u64) {
    let Some(Held { folder, .. }) = queue.held.remove(&tab) else {
        return;
    };
    let began = (queue.copying.as_ref())
        .filter(|c| c.folder == folder && c.holds)
        .map(|c| c.began);
    if let Some(copying) = (queue.copying.as_mut())
        .filter(|c| c.folder == folder && c.starts && c.holds && c.tab == tab)
    {
        let began = copying.began;
        if let Some(heir) = heir(&queue.held, &folder, |asked| asked <= began) {
            copying.speak_for(heir);
        }
    }
    let heir = heir(&queue.held, &folder, |asked| {
        began.is_none_or(|b| asked > b)
    });
    if let Some((id, label)) = heir {
        let queued = (queue.jobs.iter_mut()).find(|w| {
            w.job.folder == folder && w.job.tab == tab && w.job.label.why == Why::Started
        });
        if let Some(waiting) = queued {
            waiting.job.tab = id;
            waiting.job.label = label;
        }
        return;
    }
    let at = (queue.jobs.iter()).position(|w| w.job.folder == folder && w.job.holds);
    let Some(mut waiting) = at.and_then(|at| queue.jobs.remove(at)) else {
        return;
    };
    if let Some((label, asked)) = waiting.besides.take() {
        waiting.job.label = label;
        waiting.job.asked = asked;
        waiting.job.holds = false;
        queue.jobs.push_back(waiting);
    }
}

// A tab's agent is at work again. A copy marking the end of its last turn
// that hasn't read the whole folder yet, queued or being taken, would hold
// some of this turn too: it says late, and has no receipt or undo
// (Store::turn_start).
fn back_at_work(queue: &mut Queue, job: &Job) {
    let ours = |tab: u64, folder: &Path| tab == job.tab && folder == job.folder;
    if let Some(copying) = (queue.copying.as_ref()).filter(|c| ours(c.tab, &c.folder)) {
        let mut said = copying.said.lock().unwrap_or_else(PoisonError::into_inner);
        if said.why == Why::TurnEnded {
            said.late = true;
        }
    }
    for waiting in queue.jobs.iter_mut() {
        if ours(waiting.job.tab, &waiting.job.folder) && waiting.job.label.why == Why::TurnEnded {
            waiting.job.label.late = true;
        }
    }
}

// Of the tabs still waiting on a copy of `folder` that it `serves` (by
// when each asked), the one that asked first, with the label a copy for
// it carries: who a copy speaks for once its own tab no longer waits.
fn heir(
    held: &HashMap<u64, Held>,
    folder: &Path,
    serves: impl Fn(Instant) -> bool,
) -> Option<(u64, Label)> {
    (held.iter())
        .filter(|(_, held)| held.folder == folder && serves(held.asked))
        .min_by_key(|(id, held)| (held.asked, **id))
        .map(|(id, held)| (*id, held.label.clone()))
}

impl Drop for Keeper {
    fn drop(&mut self) {
        lock(&self.queue).closed = true;
        self.queue.1.notify_all();
    }
}

// The next job, as it begins, once there is one; None once the keeper is
// gone. It leaves the queue under the same lock a tab asking for a copy
// takes, so a tab that joined it asked before `began`.
// With it comes the label the copy says, which can change until the copy
// has read the folder (Copying::said).
fn next(shared: &Shared) -> Option<(Waiting, Arc<Mutex<Label>>, Instant)> {
    let mut queue = lock(shared);
    loop {
        if queue.closed {
            return None;
        }
        if let Some(waiting) = queue.jobs.pop_front() {
            let began = Instant::now();
            let job = &waiting.job;
            let mut label = job.label.clone();
            // A held agent hasn't started, however long its copy waited;
            // one that went to work already has, and keeps its mark when a
            // held tab joined its copy.
            // A copy before a command says late unless it was asked for
            // while the command waited on you, and stays so only until you
            // approve it (`went_on`), however long it waits.
            // A turn's end says late only once its agent went back to work
            // (`back_at_work`).
            let keeps = matches!(label.why, Why::BeforeCommand | Why::TurnEnded);
            if !(keeps || job.holds && label.why == Why::Started) {
                label.late = label.why.starts_turn() && job.asked.elapsed() > LATE;
            }
            let said = Arc::new(Mutex::new(label));
            queue.copying = Some(Copying {
                folder: job.folder.clone(),
                began,
                tab: job.tab,
                said: said.clone(),
                starts: job.label.why == Why::Started,
                holds: job.holds,
            });
            return Some((waiting, said, began));
        }
        queue = shared.1.wait(queue).unwrap_or_else(PoisonError::into_inner);
    }
}

// Whether a copy, as it begins, runs in the background. A copy some tab
// waits on, asked for by that tab or joined by it while queued, doesn't;
// one whose waiting tabs all slept or closed (`cancel`) does again. A tab
// that joins a copy already running (`keep`) leaves it as it began.
fn runs_in_background(job: &Job) -> bool {
    !job.holds && !urgent(job)
}

// The tripwire's copy (ui/tripwire.rs): the agent may run the command any
// moment, so the copy goes ahead of the ones taken while agents work, right
// behind those a starting tab waits on, at the usual priority. It holds no
// tab back.
fn urgent(job: &Job) -> bool {
    job.label.why == Why::BeforeCommand
}

// The system's background priority for one copy (platform::process). Not
// in tests, which check the choice through `Kept::background` instead: with
// the other tests writing files at the same time, a Mac holds a background
// thread's reads back so long that the undo tests took 70 s instead of 2.
fn lower<T: Send>(work: impl FnOnce() -> T + Send) -> T {
    match cfg!(test) {
        true => work(),
        false => platform::process::in_background(work),
    }
}

// After the other copies tabs wait on, before the ones agents at work get.
fn ahead(jobs: &mut VecDeque<Waiting>, waiting: Waiting) {
    let at = jobs.iter().position(|w| !w.job.holds).unwrap_or(jobs.len());
    jobs.insert(at, waiting);
}

fn take(
    stores: &mut HashMap<PathBuf, Store>,
    state: &Path,
    folder: &Path,
    options: &Options,
    said: &Mutex<Label>,
) -> Result<Taken, Error> {
    if let Some(store) = stores.get(folder) {
        return store.take_before(said, options);
    }
    let store = Store::open(state, folder)?;
    let taken = store.take_before(said, options);
    stores.insert(folder.to_path_buf(), store);
    taken
}

// A tab's command line that undo has let run: its copy is whole, it was
// started anyway, or it had none to wait for. Only `begin`, `finished`
// and `start_now` make one, and the tab's terminal starts only from one
// (spawn in ui/tabs.rs), so a tab's agent can't run before `begin` has
// seen the launch and decided, from the settings, whether a copy comes
// first.
pub struct Cleared(Launch);

impl Cleared {
    pub fn launch(&self) -> &Launch {
        &self.0
    }
}

// The copy of a tab's folder to ask for, if undo keeps one: it is on, and
// the tab is an agent's in a folder it covers.
pub fn job(prefs: &Prefs, tab: &Tab, home: &Path, why: Why) -> Option<Job> {
    if !prefs.undo || !covers(tab, home) {
        return None;
    }
    Some(Job {
        tab: tab.id,
        folder: tab.spec.cwd.clone(),
        label: label(tab, why),
        options: prefs.undo_options(),
        asked: Instant::now(),
        holds: false,
    })
}

// How a tab's agent starts (start in ui/tabs.rs). With a copy to take
// first, the tab holds the launch and nothing runs yet: once the copy is
// whole, `finished` hands the launch back (copied in ui/copies.rs).
// Without one, or with no thread to take it, it runs now. A new session
// held keeps its task in tabs.json (TabSpec::not_run), so a sleep or a quit
// before the agent runs doesn't lose the task or wake a session that never
// was.
pub fn begin(
    keeper: &mut Keeper,
    tab: &mut Tab,
    prefs: &Prefs,
    home: &Path,
    starting: Starting,
) -> Option<Cleared> {
    let copy = job(prefs, tab, home, Why::Started);
    let new = starting.fresh.then_some(NotRun {
        task: starting.task,
    });
    hold_or_run(keeper, tab, copy, starting.launch, new)
}

fn hold_or_run(
    keeper: &mut Keeper,
    tab: &mut Tab,
    copy: Option<Job>,
    launch: Launch,
    new: Option<NotRun>,
) -> Option<Cleared> {
    // An earlier wait's ticket goes first, so it can't let go of this one.
    tab.let_go();
    if copy.is_some_and(|job| keeper.hold(job)) {
        tab.status = Status::Holding {
            launch: Box::new(launch),
            since: Instant::now(),
            _ticket: keeper.ticket(tab.id),
        };
        tab.spec.not_run = new;
        return None;
    }
    tab.spec.not_run = None;
    Some(Cleared(launch))
}

// The held tabs a finished copy lets start, with what each runs
// (start_held in ui/tabs.rs).
pub fn finished(keeper: &mut Keeper, tabs: &mut [Tab], kept: &Kept) -> Vec<(u64, Cleared)> {
    let ids = keeper.released(kept);
    (tabs.iter_mut())
        .filter(|tab| ids.contains(&tab.id))
        .filter_map(|tab| Some((tab.id, let_go(tab)?)))
        .collect()
}

// "Start Now" on a held tab: it runs without waiting for its copy, which
// then says so (`rush`). The pane offers it only after a while (start_now
// in ui/tabs.rs).
pub fn start_now(keeper: &mut Keeper, tab: &mut Tab) -> Option<Cleared> {
    if !tab.holding() {
        return None;
    }
    keeper.rush(tab.id);
    let_go(tab)
}

// A held tab's launch, to run now. None when the tab doesn't hold one.
fn let_go(tab: &mut Tab) -> Option<Cleared> {
    let launch = tab.let_go()?;
    tab.spec.not_run = None;
    Some(Cleared(launch))
}

// Which tabs get copies: agents, not plain shells, and only in a folder
// kennel covers (not the home folder itself, a whole disk, or a folder of
// keys and tokens, see snapshots::Uncovered).
pub fn covers(tab: &Tab, home: &Path) -> bool {
    !tab.spec.is_shell() && tab.spec.cwd.is_dir() && snapshots::covers(&tab.spec.cwd, home)
}

// What an agent tab undo would copy, but whose folder kennel refuses to,
// says in a toast (once a folder, see refuse_copies in ui/copies.rs).
pub fn refused(prefs: &Prefs, tab: &Tab, home: &Path) -> Option<String> {
    if !prefs.undo || tab.spec.is_shell() || !tab.spec.cwd.is_dir() {
        return None;
    }
    let why = snapshots::uncovered(&tab.spec.cwd, home)?;
    let name = kennel::paths::tilde(&tab.spec.cwd, home);
    let reason = match why {
        Uncovered::Home => {
            "it is your home folder, or holds it. Start the tab in a project folder."
        }
        Uncovered::Disk => "it is a whole disk. Start the tab in a project folder.",
        Uncovered::Secrets => "it holds keys, tokens or passwords, like ~/.ssh or ~/.aws",
    };
    Some(format!("Undo keeps no copies of {name}: {reason}"))
}

// The timeline's line for a folder kennel keeps no copies of.
pub fn uncovered_line(why: Uncovered) -> &'static str {
    match why {
        Uncovered::Home => {
            "Kennel doesn't keep copies of your whole home folder. Start the tab in a project folder."
        }
        Uncovered::Disk => {
            "Kennel doesn't keep copies of a whole disk. Start the tab in a project folder."
        }
        Uncovered::Secrets => {
            "This folder holds keys, tokens or passwords (like ~/.ssh or ~/.aws), \
             and Kennel never copies those"
        }
    }
}

// The copy a tab's status going from `before` to `now` asks for: one as
// its agent goes to work, and one as it stops, for the turn's receipt and
// its undo (kennel::snapshots::turns). Read from its output
// (kennel::signs), a turn is known only seconds after it began, so that
// copy is the folder while it worked, not before. A turn runs until the
// agent is idle again: waiting on you to approve a command, or answer it,
// is part of it, so that neither ends it nor starts another.
pub fn turn_copy(before: Activity, now: Told) -> Option<Why> {
    match now {
        _ if in_turn(before) && in_turn(now.0) => None,
        (Activity::Working | Activity::Blocked, None) => Some(Why::Working),
        (Activity::Working, Some(_)) => Some(Why::StillWorking),
        // Only a turn the CLI reported itself has a first copy from before
        // it, which its receipt and undo start from.
        (_, None) if in_turn(before) => Some(Why::TurnEnded),
        _ => None,
    }
}

// At work, or stopped in the middle of a turn to ask you something.
pub fn in_turn(activity: Activity) -> bool {
    matches!(activity, Activity::Working | Activity::Blocked)
}

pub fn label(tab: &Tab, why: Why) -> Label {
    Label {
        why,
        tab: Some(tab.name()),
        agent: Some(tab.spec.label().to_string()),
        session: tab.spec.session.clone(),
        late: false,
        command: None,
    }
}

// The copy the tripwire asks for when a tab's agent queues `command`
// (ui/tripwire.rs): before it runs, or `late` when it may be running
// already (crate::tripwire::Tripwire::seen says which).
pub fn before_command(tab: &Tab, command: &str, late: bool) -> Label {
    Label {
        late,
        command: Some(crate::tripwire::shown(command)),
        ..label(tab, Why::BeforeCommand)
    }
}

// "Before Claude in api-fix started", for the timeline.
pub fn describe(snapshot: &Snapshot) -> String {
    let label = &snapshot.label;
    let who = match (&label.agent, &label.tab) {
        (Some(agent), Some(tab)) if agent != tab => format!("{} in {tab}", names::agent(agent)),
        (Some(agent), _) => names::agent(agent).to_string(),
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
        Why::TurnEnded if label.late => format!("After {who} finished a turn and began another"),
        Why::TurnEnded => format!("After {who} finished a turn"),
        Why::BeforeCommand => {
            let command = label.command.as_deref().unwrap_or("a command");
            match label.late {
                true => format!("After {who} ran {command}"),
                false => format!("Before {who} ran {command}"),
            }
        }
        Why::Other => "A copy from a newer Kennel".into(),
    }
}

// What a failed snapshot tells you, once.
pub fn failure(folder: &Path, home: &Path, error: &Error) -> String {
    let name = kennel::paths::tilde(folder, home);
    match error {
        Error::Full => format!(
            "Undo couldn't keep a copy of {name}: the disk is full. The agent goes on as usual."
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
            done: None,
            label,
            root: String::new(),
            content: String::new(),
            files: 0,
            bytes: 0,
            skipped: Vec::new(),
            refs: None,
        }
    }

    fn started(tab: u64, folder: &Path) -> Job {
        Job {
            tab,
            folder: folder.to_path_buf(),
            label: Label {
                why: Why::Started,
                agent: Some("claude".into()),
                tab: Some(format!("tab {tab}")),
                session: None,
                late: false,
                command: None,
            },
            options: Options::default(),
            asked: Instant::now(),
            holds: false,
        }
    }

    // A folder an agent stand-in empties: `count` files over a few levels,
    // big enough that reading it takes a while.
    fn project(count: usize) -> tempfile::TempDir {
        let folder = tempfile::tempdir().unwrap();
        for i in 0..count {
            let dir = folder.path().join(format!("src/m{}/n{}", i % 40, i % 7));
            std::fs::create_dir_all(&dir).unwrap();
            let text = format!("file {i}\n").repeat(40);
            std::fs::write(dir.join(format!("f{i}.rs")), text).unwrap();
        }
        folder
    }

    // What the agent does the moment it runs: delete every file it finds,
    // as `rm -rf` would, on a thread of its own like a real process.
    fn agent_deletes_everything(folder: &Path) -> thread::JoinHandle<()> {
        let folder = folder.to_path_buf();
        thread::spawn(move || {
            for entry in walkdir(&folder) {
                let _ = std::fs::remove_file(entry);
            }
        })
    }

    fn walkdir(folder: &Path) -> Vec<PathBuf> {
        let mut files = Vec::new();
        let mut dirs = vec![folder.to_path_buf()];
        while let Some(dir) = dirs.pop() {
            for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
                match entry.file_type().is_ok_and(|t| t.is_dir()) {
                    true => dirs.push(entry.path()),
                    false => files.push(entry.path()),
                }
            }
        }
        files
    }

    // The next copy the thread finishes. A copy that never comes fails the
    // test, rather than leaving it waiting for ever.
    fn next_kept(keeper: &Keeper) -> Kept {
        let until = Instant::now() + Duration::from_secs(30);
        loop {
            match keeper.kept.try_recv() {
                Ok(kept) => return kept,
                Err(async_channel::TryRecvError::Closed) => panic!("the thread is gone"),
                Err(async_channel::TryRecvError::Empty) => {
                    assert!(Instant::now() < until, "no copy came");
                    thread::sleep(Duration::from_millis(5));
                }
            }
        }
    }

    // A keeper with no thread taking copies, so a test sets what is being
    // copied and takes jobs off the queue itself, as the thread would.
    fn idle() -> Keeper {
        Keeper::new().0
    }

    // A copy tab `tab` waits on, being taken as it would be after `next`.
    fn copying(keeper: &Keeper, tab: u64, folder: &Path, began: Instant) {
        lock(&keeper.queue).copying = Some(Copying {
            folder: folder.to_path_buf(),
            began,
            tab,
            said: Arc::new(Mutex::new(started(tab, folder).label)),
            starts: true,
            holds: true,
        });
    }

    // What the copy being taken says now.
    fn said(keeper: &Keeper) -> Label {
        let queue = lock(&keeper.queue);
        let said = &queue.copying.as_ref().expect("no copy is being taken").said;
        said.lock().unwrap().clone()
    }

    // The job the thread would take next, as it begins. `next` waits for
    // one, so with none queued the test fails here instead of hanging.
    fn next_job(keeper: &Keeper) -> (Waiting, Instant) {
        assert!(!lock(&keeper.queue).jobs.is_empty(), "no copy is queued");
        let (waiting, _, began) = next(&keeper.queue).unwrap();
        (waiting, began)
    }

    // What the thread hands back for a copy a tab waited on, of `folder`,
    // that began then.
    fn done(folder: &Path, began: Instant) -> Kept {
        Kept {
            folder: folder.to_path_buf(),
            began,
            done: began,
            holds: true,
            result: Err(Error::Full),
        }
    }

    // The jobs the thread would take next, in order, and whether each runs
    // in the background.
    fn taken(keeper: &Keeper) -> Vec<(PathBuf, bool)> {
        let mut jobs = Vec::new();
        while !lock(&keeper.queue).jobs.is_empty() {
            let (waiting, _) = next_job(keeper);
            jobs.push((waiting.job.folder.clone(), runs_in_background(&waiting.job)));
        }
        jobs
    }

    fn working(tab: u64, folder: &Path) -> Job {
        let mut job = started(tab, folder);
        job.label.why = Why::Working;
        job
    }

    fn before_command(tab: u64, folder: &Path) -> Job {
        let mut job = started(tab, folder);
        job.label.why = Why::BeforeCommand;
        job.label.command = Some("rm -rf build".into());
        job
    }

    #[test]
    fn a_copy_before_a_command_goes_ahead_of_working_copies_at_the_usual_priority() {
        let (a, b, c) = (Path::new("/a"), Path::new("/b"), Path::new("/c"));
        let mut keeper = idle();
        assert_eq!(keeper.keep(working(1, a)), Asked::Queued);
        assert!(keeper.hold(started(2, b)));
        assert_eq!(keeper.keep(before_command(3, c)), Asked::Queued);
        // Behind the copy a starting tab waits on, ahead of the one taken
        // as an agent went to work, and not in the background.
        assert_eq!(
            taken(&keeper),
            vec![(b.into(), false), (c.into(), false), (a.into(), true)]
        );
    }

    #[test]
    fn a_command_queued_behind_a_working_copy_of_its_folder_moves_it_ahead() {
        let (a, b) = (Path::new("/a"), Path::new("/b"));
        let mut keeper = idle();
        assert_eq!(keeper.keep(working(1, a)), Asked::Queued);
        let mut still = working(2, b);
        still.label.why = Why::StillWorking;
        assert_eq!(keeper.keep(still), Asked::Queued);
        assert_eq!(keeper.keep(before_command(2, b)), Asked::Joined);
        let (first, _) = next_job(&keeper);
        assert_eq!(first.job.folder, b);
        // A copy taken while the agent worked now says what it is for.
        assert_eq!(first.job.label.why, Why::BeforeCommand);
        assert!(!runs_in_background(&first.job));
        // One that marks an agent's turn keeps its mark.
        let mut keeper = idle();
        assert_eq!(keeper.keep(working(1, a)), Asked::Queued);
        assert_eq!(keeper.keep(working(2, b)), Asked::Queued);
        assert_eq!(keeper.keep(before_command(2, b)), Asked::Joined);
        let (first, _) = next_job(&keeper);
        assert_eq!(
            (first.job.folder.as_path(), first.job.label.why),
            (b, Why::Working)
        );
    }

    #[test]
    fn a_turn_ending_while_a_working_copy_waits_makes_that_copy_its_end() {
        let (a, b) = (Path::new("/a"), Path::new("/b"));
        let mut keeper = idle();
        assert_eq!(keeper.keep(working(1, a)), Asked::Queued);
        let mut still = working(2, b);
        still.label.why = Why::StillWorking;
        assert_eq!(keeper.keep(still), Asked::Queued);
        let mut ended = working(2, b);
        ended.label.why = Why::TurnEnded;
        assert_eq!(keeper.keep(ended), Asked::Joined);
        let (_, _) = next_job(&keeper);
        let (second, _) = next_job(&keeper);
        assert_eq!(second.job.label.why, Why::TurnEnded);
        // Another agent's turn mark keeps its own, and the turn's end gets
        // a copy of its own after it, once.
        let mut keeper = idle();
        assert_eq!(keeper.keep(working(1, a)), Asked::Queued);
        let ended = || {
            let mut job = working(2, a);
            job.label.why = Why::TurnEnded;
            job
        };
        assert_eq!(keeper.keep(ended()), Asked::Queued);
        assert_eq!(keeper.keep(ended()), Asked::Joined);
        assert_eq!(next_job(&keeper).0.job.label.why, Why::Working);
        let (end, _) = next_job(&keeper);
        assert_eq!((end.job.tab, end.job.label.why), (2, Why::TurnEnded));
    }

    fn ended(tab: u64, folder: &Path) -> Job {
        let mut job = working(tab, folder);
        job.label.why = Why::TurnEnded;
        job
    }

    // A turn's end waits behind another folder's copy, and the next turn
    // begins before it is taken: that turn gets a first copy of its own,
    // after the end, and the end, taken after the agent went back to work,
    // says late, so no receipt counts the next turn's changes as its own.
    #[test]
    fn a_turn_begun_while_the_last_one_s_end_waits_gets_a_first_copy_of_its_own() {
        let (a, b) = (Path::new("/a"), Path::new("/b"));
        let mut keeper = idle();
        assert_eq!(keeper.keep(working(1, a)), Asked::Queued);
        assert_eq!(keeper.keep(ended(2, b)), Asked::Queued);
        assert_eq!(keeper.keep(working(2, b)), Asked::Queued);
        let said = |keeper: &Keeper| {
            let (waiting, said, _) = next(&keeper.queue).unwrap();
            let label = said.lock().unwrap().clone();
            (waiting.job.folder, label.why, label.late)
        };
        assert_eq!(said(&keeper), (a.to_path_buf(), Why::Working, false));
        assert_eq!(said(&keeper), (b.to_path_buf(), Why::TurnEnded, true));
        assert_eq!(said(&keeper), (b.to_path_buf(), Why::Working, false));
        // One still reading the folder as the agent goes back to work says
        // late too.
        let mut keeper = idle();
        assert_eq!(keeper.keep(ended(2, b)), Asked::Queued);
        let (_, reading, _) = next(&keeper.queue).unwrap();
        assert_eq!(keeper.keep(working(2, b)), Asked::Queued);
        assert!(reading.lock().unwrap().late);
        // Another tab going to work leaves a turn's end as it is.
        let mut keeper = idle();
        assert_eq!(keeper.keep(ended(2, b)), Asked::Queued);
        let (_, reading, _) = next(&keeper.queue).unwrap();
        assert_eq!(keeper.keep(ended(2, b)), Asked::Queued);
        assert_eq!(keeper.keep(working(3, b)), Asked::Queued);
        assert!(!reading.lock().unwrap().late);
        let (end, _) = next_job(&keeper);
        assert_eq!(
            (end.job.tab, end.job.label.why, end.job.label.late),
            (2, Why::TurnEnded, false)
        );
        assert_eq!(next_job(&keeper).0.job.label.why, Why::Working);
    }

    // A copy before a command goes ahead of a turn's end waiting in the
    // queue as a copy of its own, and the end keeps its label, so that turn
    // still has its end, on time unless it is the same tab's.
    #[test]
    fn a_copy_before_a_command_leaves_another_turn_s_end_its_own() {
        let b = Path::new("/b");
        let mut keeper = idle();
        assert_eq!(keeper.keep(ended(2, b)), Asked::Queued);
        assert_eq!(keeper.keep(before_command(3, b)), Asked::Queued);
        let (first, _) = next_job(&keeper);
        assert_eq!(
            (first.job.tab, first.job.label.why),
            (3, Why::BeforeCommand)
        );
        let (end, _) = next_job(&keeper);
        assert_eq!(
            (end.job.tab, end.job.label.why, end.job.label.late),
            (2, Why::TurnEnded, false)
        );
        // The same tab's agent queuing a command is at work again.
        let mut keeper = idle();
        assert_eq!(keeper.keep(ended(2, b)), Asked::Queued);
        assert_eq!(keeper.keep(before_command(2, b)), Asked::Queued);
        let _ = next_job(&keeper);
        assert!(next_job(&keeper).0.job.label.late);
    }

    // An agent going to work while another tab's copy of the folder waits
    // its turn, behind a bigger folder's, gets a copy that names it: joined
    // to the other one, its turn would have no start of its own.
    #[test]
    fn a_turn_starting_while_another_tab_s_copy_waits_gets_its_own() {
        let (a, b) = (Path::new("/a"), Path::new("/b"));
        let mut keeper = idle();
        assert_eq!(keeper.keep(working(9, a)), Asked::Queued);
        assert_eq!(keeper.keep(working(1, b)), Asked::Queued);
        assert_eq!(keeper.keep(working(2, b)), Asked::Queued);
        assert_eq!(keeper.keep(working(2, b)), Asked::Joined);
        let marks = |keeper: &Keeper| {
            let mut marks = Vec::new();
            while !lock(&keeper.queue).jobs.is_empty() {
                let (waiting, _) = next_job(keeper);
                marks.push((
                    waiting.job.folder.clone(),
                    waiting.job.tab,
                    waiting.job.label.why,
                ));
            }
            marks
        };
        assert_eq!(
            marks(&keeper),
            vec![
                (a.into(), 9, Why::Working),
                (b.into(), 1, Why::Working),
                (b.into(), 2, Why::Working),
            ]
        );
        // Behind a copy a starting tab waits on, too.
        let mut keeper = idle();
        assert_eq!(keeper.keep(working(9, a)), Asked::Queued);
        assert!(keeper.hold(started(1, b)));
        assert_eq!(keeper.keep(working(2, b)), Asked::Queued);
        assert_eq!(
            marks(&keeper),
            vec![
                (b.into(), 1, Why::Started),
                (a.into(), 9, Why::Working),
                (b.into(), 2, Why::Working),
            ]
        );
        // A copy queued only because another agent kept working becomes
        // this turn's start, since it hasn't begun.
        let mut keeper = idle();
        assert_eq!(keeper.keep(working(9, a)), Asked::Queued);
        let mut still = working(1, b);
        still.label.why = Why::StillWorking;
        assert_eq!(keeper.keep(still), Asked::Queued);
        assert_eq!(keeper.keep(working(2, b)), Asked::Joined);
        assert_eq!(
            marks(&keeper),
            vec![(a.into(), 9, Why::Working), (b.into(), 2, Why::Working)]
        );
    }

    // A tab's StillWorking copy that a turn's end takes over says it is
    // that tab's, so the end is found as the tab's own.
    #[test]
    fn a_still_working_copy_that_marks_a_turn_s_end_is_that_tab_s() {
        let b = Path::new("/b");
        let mut keeper = idle();
        let mut still = working(1, b);
        still.label.why = Why::StillWorking;
        assert_eq!(keeper.keep(still), Asked::Queued);
        assert_eq!(keeper.keep(ended(2, b)), Asked::Joined);
        assert_eq!(keeper.keep(working(2, b)), Asked::Queued);
        let (end, _) = next_job(&keeper);
        assert_eq!(
            (end.job.tab, end.job.label.why, end.job.label.late),
            (2, Why::TurnEnded, true)
        );
    }

    // A copy asked for while the command waits on you is the folder before
    // it however long it waits its turn, until you approve the command:
    // then one queued, or one still reading the folder, says After.
    #[test]
    fn a_copy_before_a_command_says_after_once_you_approve_it() {
        let a = Path::new("/a");
        let mut keeper = idle();
        let mut job = before_command(1, a);
        job.asked = Instant::now() - LATE * 2;
        keeper.keep(job);
        let (_, _) = next_job(&keeper);
        assert!(!said(&keeper).late);
        // Approved while it reads the folder.
        keeper.went_on(a);
        assert!(said(&keeper).late);
        // Approved while it waits behind another copy.
        let mut keeper = idle();
        keeper.keep(working(2, Path::new("/b")));
        keeper.keep(before_command(1, a));
        keeper.went_on(Path::new("/elsewhere"));
        keeper.went_on(a);
        let (first, _) = next_job(&keeper);
        assert_eq!(first.job.folder, a);
        assert!(first.job.label.late);
        assert!(said(&keeper).late);
        // A copy that isn't one before a command keeps what it says.
        let mut keeper = idle();
        keeper.keep(working(1, a));
        keeper.went_on(a);
        let (first, _) = next_job(&keeper);
        assert!(!first.job.label.late);
    }

    // A command one tab queues in a folder whose copy another tab's
    // StillWorking asked for speaks for the tab that queued it, so that
    // tab's approval reaches it.
    #[test]
    fn a_command_that_takes_over_a_queued_copy_names_its_own_tab() {
        let a = Path::new("/a");
        let mut keeper = idle();
        let mut still = working(2, a);
        still.label.why = Why::StillWorking;
        keeper.keep(still);
        assert_eq!(keeper.keep(before_command(1, a)), Asked::Joined);
        let (first, _) = next_job(&keeper);
        assert_eq!(
            (first.job.tab, first.job.label.why),
            (1, Why::BeforeCommand)
        );
    }

    #[test]
    fn a_copy_a_tab_waits_on_runs_at_the_usual_priority() {
        let (a, b, c) = (Path::new("/a"), Path::new("/b"), Path::new("/c"));
        let mut keeper = idle();
        assert!(keeper.hold(started(1, a)));
        assert_eq!(keeper.keep(working(2, b)), Asked::Queued);
        assert_eq!(keeper.keep(working(3, c)), Asked::Queued);
        // A tab starting in c joins the copy queued as an agent went to
        // work there, which then runs ahead of b's, and as soon as it can.
        assert!(keeper.hold(started(4, c)));
        assert_eq!(
            taken(&keeper),
            vec![(a.into(), false), (c.into(), false), (b.into(), true)]
        );
        // Once the only tab waiting on it sleeps, it is a working copy
        // again, in the background.
        assert_eq!(keeper.keep(working(2, b)), Asked::Queued);
        assert!(keeper.hold(started(5, b)));
        keeper.cancel(5);
        assert_eq!(taken(&keeper), vec![(b.into(), true)]);
    }

    // The same, as the thread takes them: queued before it starts, so the
    // order doesn't depend on timing.
    #[test]
    fn the_thread_takes_a_copy_a_tab_waits_on_at_the_usual_priority() {
        let state = tempfile::tempdir().unwrap();
        let (a, b, c, d) = (project(1), project(1), project(1), project(1));
        let (mut keeper, tell) = Keeper::new();
        assert!(keeper.hold(started(1, a.path())));
        assert_eq!(keeper.keep(working(2, b.path())), Asked::Queued);
        assert_eq!(keeper.keep(working(3, c.path())), Asked::Queued);
        assert!(keeper.hold(started(4, c.path())));
        assert_eq!(keeper.keep(working(5, d.path())), Asked::Queued);
        assert!(keeper.hold(started(6, d.path())));
        keeper.cancel(6);
        assert!(keeper.run(state.path().to_path_buf(), tell));
        let kept: Vec<(PathBuf, bool)> = (0..4)
            .map(|_| next_kept(&keeper))
            .map(|kept| (kept.folder, !kept.holds))
            .collect();
        let want = vec![
            (a.path().to_path_buf(), false),
            (c.path().to_path_buf(), false),
            (b.path().to_path_buf(), true),
            (d.path().to_path_buf(), true),
        ];
        assert_eq!(kept, want);
    }

    // Starting one waiting tab early marks only the copy that speaks for
    // it, and a copy another tab still waits on speaks for that tab.
    #[test]
    fn starting_a_tab_early_marks_only_its_own_copy_late() {
        let (shared, alone, turn) = (Path::new("/s"), Path::new("/a"), Path::new("/t"));
        let mut keeper = idle();
        let started_flag = |keeper: &Keeper, folder: &Path| {
            let queue = lock(&keeper.queue);
            let waiting = queue.jobs.iter().find(|w| w.job.folder == folder).unwrap();
            (waiting.job.label.late, waiting.job.tab)
        };
        assert!(keeper.hold(started(1, shared)));
        assert!(keeper.hold(started(2, shared)));
        keeper.rush(1);
        assert_eq!(started_flag(&keeper, shared), (false, 2));
        keeper.rush(2);
        assert_eq!(started_flag(&keeper, shared), (true, 2));
        assert!(keeper.hold(started(3, alone)));
        keeper.rush(3);
        assert_eq!(started_flag(&keeper, alone), (true, 3));
        // A tab that joined another agent's turn leaves that copy as it is.
        assert_eq!(keeper.keep(working(4, turn)), Asked::Queued);
        assert!(keeper.hold(started(5, turn)));
        keeper.rush(5);
        assert_eq!(started_flag(&keeper, turn), (false, 4));
        // The copy running now, too: tab 7 still waits on it.
        let mut keeper = idle();
        let began = Instant::now();
        copying(&keeper, 6, shared, began);
        let mut six = started(6, shared);
        six.asked = began - Duration::from_secs(1);
        let mut seven = started(7, shared);
        seven.asked = six.asked;
        let mut eight = started(8, shared);
        eight.asked = began - Duration::from_millis(500);
        assert!(keeper.hold(six));
        assert!(keeper.hold(seven));
        assert!(keeper.hold(eight));
        let running = |keeper: &Keeper| {
            let said = said(keeper);
            (said.late, said.tab)
        };
        // Tab 8 starting leaves the copy as it is: it is named for tab 6,
        // whose agent hasn't started, so it still says "Before" of it.
        keeper.rush(8);
        assert_eq!(running(&keeper), (false, Some("tab 6".into())));
        keeper.rush(6);
        assert_eq!(running(&keeper), (false, Some("tab 7".into())));
        // Once no tab waits on it, it is from after they started.
        keeper.rush(7);
        assert_eq!(running(&keeper), (true, Some("tab 7".into())));
    }

    #[test]
    fn a_tab_whose_copy_is_held_queued_or_taken_counts_as_busy() {
        let (a, b, c) = (Path::new("/a"), Path::new("/b"), Path::new("/c"));
        let mut keeper = idle();
        assert!(!keeper.busy_for(1, a));
        assert!(keeper.hold(started(1, a)));
        assert!(keeper.busy_for(1, a));
        keeper.cancel(1);
        assert!(!keeper.busy_for(1, a));
        copying(&keeper, 2, b, Instant::now());
        assert!(keeper.busy_for(2, b));
        assert!(!keeper.busy_for(3, c));
        // Another tab in the folder being copied waits on that copy too.
        assert!(keeper.busy_for(3, b));
        // A second tab's copy of a folder joins the queued one, which keeps
        // the first tab's id: the second still counts as busy.
        assert_eq!(keeper.keep(started(4, c)), Asked::Queued);
        assert_eq!(keeper.keep(started(5, c)), Asked::Joined);
        assert!(keeper.busy_for(5, c));
        assert!(!keeper.busy_for(6, a));
    }

    // Two tabs share a queued copy; the one it was asked for sleeps. The
    // other keeps the copy, which speaks for it from then on: started
    // early, its copy says "After" of it, not "Before" of the slept one.
    #[test]
    fn a_shared_copy_kept_for_the_tab_left_waiting_speaks_for_it() {
        let (busy, folder) = (Path::new("/busy"), Path::new("/p"));
        let mut keeper = idle();
        assert!(keeper.hold(started(1, busy)));
        assert!(keeper.hold(started(2, folder)));
        assert!(keeper.hold(started(3, folder)));
        keeper.cancel(2);
        keeper.rush(3);
        let queue = lock(&keeper.queue);
        let waiting = queue.jobs.iter().find(|w| w.job.folder == folder).unwrap();
        assert_eq!(waiting.job.tab, 3);
        assert_eq!(waiting.job.label.tab.as_deref(), Some("tab 3"));
        assert!(waiting.job.label.late, "not marked late");
    }

    // The same, as the thread takes the copies.
    #[test]
    fn a_shared_copy_started_early_after_its_first_tab_slept_says_after() {
        let state = tempfile::tempdir().unwrap();
        let busy = project(200);
        let folder = project(10);
        let mut keeper = Keeper::start(state.path().to_path_buf());
        assert!(keeper.hold(started(1, busy.path())));
        assert!(keeper.hold(started(2, folder.path())));
        assert!(keeper.hold(started(3, folder.path())));
        keeper.cancel(2);
        keeper.rush(3);
        let mut late = None;
        for _ in 0..2 {
            let kept = next_kept(&keeper);
            if kept.folder == folder.path() {
                late = Some(kept.result.unwrap());
            }
        }
        let late = late.expect("no copy of the folder");
        assert!(late.snapshot().label.late);
        assert_eq!(describe(late.snapshot()), "After Claude in tab 3 started");
    }

    // The same with the copy already reading the folder when the first tab
    // sleeps: from then on it speaks for the tab left waiting, so it never
    // names a tab whose agent never ran. Holding the store's lock keeps
    // the copy from reading until the test has done both.
    #[test]
    fn a_running_copy_whose_first_tab_slept_speaks_for_the_one_left() {
        let folder = project(10);
        for rushed in [false, true] {
            let state = tempfile::tempdir().unwrap();
            let store = Store::open(state.path(), folder.path()).unwrap();
            let reading = store.lock().unwrap();
            // Both wait before the thread takes the copy, so it is for both.
            let (mut keeper, tell) = Keeper::new();
            assert!(keeper.hold(started(2, folder.path())));
            assert!(keeper.hold(started(3, folder.path())));
            assert!(keeper.run(state.path().to_path_buf(), tell));
            let until = Instant::now() + Duration::from_secs(30);
            while lock(&keeper.queue).copying.is_none() {
                assert!(Instant::now() < until, "the copy never began");
                thread::sleep(Duration::from_millis(1));
            }
            keeper.cancel(2);
            if rushed {
                keeper.rush(3);
            }
            drop(reading);
            let kept = next_kept(&keeper);
            let released = keeper.released(&kept);
            assert_eq!(released, if rushed { vec![] } else { vec![3] });
            let said = match rushed {
                true => "After Claude in tab 3 started",
                false => "Before Claude in tab 3 started",
            };
            assert_eq!(describe(kept.result.unwrap().snapshot()), said);
        }
    }

    // The tab a shared copy passes to is the one that asked first, not the
    // one with the lowest id.
    #[test]
    fn a_shared_copy_passes_to_the_tab_that_asked_first() {
        let folder = Path::new("/p");
        let now = Instant::now();
        let asked = |tab: u64, ago: u64| {
            let mut job = started(tab, folder);
            job.asked = now - Duration::from_secs(ago);
            job
        };
        let mut keeper = idle();
        assert!(keeper.hold(asked(5, 3)));
        assert!(keeper.hold(asked(2, 1)));
        assert!(keeper.hold(asked(4, 2)));
        keeper.cancel(5);
        let tab = |keeper: &Keeper| lock(&keeper.queue).jobs[0].job.tab;
        assert_eq!(tab(&keeper), 4);
        keeper.rush(4);
        assert_eq!(tab(&keeper), 2);
        // The copy being taken passes on the same way.
        let mut keeper = idle();
        assert!(keeper.hold(asked(5, 3)));
        assert!(keeper.hold(asked(2, 1)));
        assert!(keeper.hold(asked(4, 2)));
        next_job(&keeper);
        keeper.cancel(5);
        assert_eq!(said(&keeper).tab.as_deref(), Some("tab 4"));
        keeper.rush(4);
        let said = said(&keeper);
        assert_eq!((said.tab.as_deref(), said.late), (Some("tab 2"), false));
    }

    // Tab 1 waits on the copy running now, which lets it go; tab 2 asked
    // after it began, so it waits on a second one. When tab 2 sleeps, the
    // second copy has no one to wait for it.
    #[test]
    fn a_copy_queued_for_a_slept_tab_goes_though_another_waits_on_the_folder() {
        let folder = Path::new("/p");
        let mut keeper = idle();
        let began = Instant::now() - Duration::from_secs(1);
        copying(&keeper, 1, folder, began);
        let mut first = started(1, folder);
        first.asked = began - Duration::from_secs(1);
        assert!(keeper.hold(first));
        assert!(
            lock(&keeper.queue).jobs.is_empty(),
            "joined the one running"
        );
        assert!(keeper.hold(started(2, folder)));
        assert_eq!(lock(&keeper.queue).jobs.len(), 1);
        keeper.cancel(2);
        assert!(lock(&keeper.queue).jobs.is_empty(), "an extra copy");
        assert_eq!(keeper.wait(1), Some(Wait::Own));
        // One that asked after the running copy began keeps its own.
        assert!(keeper.hold(started(3, folder)));
        assert!(keeper.hold(started(4, folder)));
        keeper.cancel(4);
        assert_eq!(taken(&keeper), vec![(folder.into(), false)]);
    }

    // Whether the copy being taken says it is late, and the tab it names.
    fn running_says(keeper: &Keeper) -> (bool, Option<String>) {
        let said = said(keeper);
        (said.late, said.tab)
    }

    // Whether the copy queued for `folder` says it is late, and its tab.
    fn queued_for(keeper: &Keeper, folder: &Path) -> (bool, u64) {
        let queue = lock(&keeper.queue);
        let waiting = queue.jobs.iter().find(|w| w.job.folder == folder);
        let waiting = waiting.expect("no copy of the folder is queued");
        (waiting.job.label.late, waiting.job.tab)
    }

    // Tab 1 waits on the copy running now; tab 2 asked after it began, so
    // it waits on the next one, queued for it.
    fn one_asked_before_and_one_after(folder: &Path) -> Keeper {
        let mut keeper = idle();
        let began = Instant::now() - Duration::from_secs(1);
        copying(&keeper, 1, folder, began);
        let mut first = started(1, folder);
        first.asked = began - Duration::from_secs(1);
        assert!(keeper.hold(first));
        assert!(keeper.hold(started(2, folder)));
        assert_eq!(queued_for(&keeper, folder), (false, 2));
        keeper
    }

    // Tab 1, the one the running copy is named for, sleeps. Tab 2 asked
    // after the copy began, so the copy never speaks for it, and starting
    // tab 2 early marks only tab 2's own copy late.
    #[test]
    fn a_running_copy_never_speaks_for_a_tab_that_asked_after_it_began() {
        let folder = Path::new("/p");
        let mut keeper = one_asked_before_and_one_after(folder);
        keeper.cancel(1);
        assert_eq!(running_says(&keeper), (false, Some("tab 1".into())));
        assert_eq!(queued_for(&keeper, folder), (false, 2));
        keeper.rush(2);
        assert_eq!(running_says(&keeper), (false, Some("tab 1".into())));
        assert_eq!(queued_for(&keeper, folder), (true, 2));
    }

    // Tab 1 is started early. The running copy, named for it, can't pass to
    // tab 2, whose own copy still comes before its agent starts: it says
    // it is late instead, and tab 2's copy is left as it was.
    #[test]
    fn a_running_copy_started_early_passes_only_to_a_tab_it_lets_go() {
        let folder = Path::new("/p");
        let mut keeper = one_asked_before_and_one_after(folder);
        keeper.rush(1);
        assert_eq!(running_says(&keeper), (true, Some("tab 1".into())));
        assert_eq!(queued_for(&keeper, folder), (false, 2));
    }

    // Tab 2 is started early. Its queued copy can't pass to tab 1, which
    // the running copy lets go before then, so it says it is late.
    #[test]
    fn a_queued_copy_started_early_passes_only_to_a_tab_still_waiting_on_it() {
        let folder = Path::new("/p");
        let mut keeper = one_asked_before_and_one_after(folder);
        keeper.rush(2);
        assert_eq!(queued_for(&keeper, folder), (true, 2));
        assert_eq!(running_says(&keeper), (false, Some("tab 1".into())));
    }

    // A copy taken as an agent went to work runs in the background and lets
    // no held tab go, though tabs 1 and 2 asked before it began. Started
    // early or put to sleep, tab 1 hands its queued copy to tab 2.
    #[test]
    fn a_background_copy_running_leaves_the_queued_one_to_the_tab_still_waiting() {
        let folder = Path::new("/p");
        for slept in [false, true] {
            let mut keeper = idle();
            let began = Instant::now() - Duration::from_secs(1);
            lock(&keeper.queue).copying = Some(Copying {
                folder: folder.to_path_buf(),
                began,
                tab: 9,
                said: Arc::new(Mutex::new(working(9, folder).label)),
                starts: false,
                holds: false,
            });
            for tab in [1, 2] {
                let mut job = started(tab, folder);
                job.asked = began - Duration::from_secs(1);
                assert!(keeper.hold(job));
            }
            assert_eq!(queued_for(&keeper, folder), (false, 1));
            match slept {
                true => keeper.cancel(1),
                false => keeper.rush(1),
            }
            assert_eq!(queued_for(&keeper, folder), (false, 2));
        }
    }

    // Tabs that ask at the same instant share one copy, named for the one
    // that asked for it first. Another of them sleeping leaves it named for
    // that tab, which still waits on it.
    #[test]
    fn a_running_copy_keeps_its_tab_when_another_tab_on_it_sleeps() {
        let folder = Path::new("/p");
        let mut keeper = idle();
        let asked = Instant::now();
        for tab in [9, 2, 3] {
            let mut job = started(tab, folder);
            job.asked = asked;
            assert!(keeper.hold(job));
        }
        next_job(&keeper);
        assert_eq!(running_says(&keeper), (false, Some("tab 9".into())));
        keeper.cancel(3);
        assert_eq!(running_says(&keeper), (false, Some("tab 9".into())));
    }

    fn tab(id: u64, folder: &Path) -> Tab {
        let spec = kennel::state::TabSpec {
            chosen_account: None,
            resume: None,
            name: Some(format!("tab {id}")),
            cwd: folder.to_path_buf(),
            provider: kennel::provider::Provider::Claude,
            session: None,
            folder: None,
            above: None,
            agent: None,
            note: None,
            pinned: false,
            screen: None,
            brake: None,
            forked_from: None,
            not_run: None,
            workspace: None,
            pane: None,
            account: None,
        };
        Tab::new(id, spec)
    }

    // The command line a stand-in agent runs: whatever it is, it starts in
    // the tab's folder.
    fn launch(folder: &Path) -> Launch {
        Launch {
            program: "stand-in".into(),
            args: Vec::new(),
            cwd: folder.to_path_buf(),
            env: Vec::new(),
        }
    }

    // Undo is off unless you turn it on; these tests are about it on.
    fn undo_on() -> Prefs {
        Prefs {
            undo: true,
            ..Prefs::default()
        }
    }

    // That command line, starting a new session or resuming one.
    fn starting(folder: &Path, fresh: bool) -> Starting {
        Starting {
            launch: launch(folder),
            fresh,
            task: None,
            lost: false,
        }
    }

    // The way kennel starts a tab and lets its agent run: start in
    // ui/tabs.rs calls `begin` with the settings, and copied in
    // ui/copies.rs runs what `finished` hands back. The agent runs only
    // from a launch one of them cleared (spawn in ui/tabs.rs takes nothing
    // else), so if `begin` cleared it before the copy, as tabs used to
    // start, the copy would lose files: it kept 6 to 19 of these 400, in
    // six runs that way.
    #[test]
    fn the_first_copy_has_every_file_an_agent_deletes_as_its_tab_starts() {
        const FILES: usize = 400;
        let (state, home) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let folder = project(FILES);
        let mut keeper = Keeper::start(state.path().to_path_buf());
        let mut tabs = vec![tab(1, folder.path())];
        let prefs = undo_on();
        let started = begin(
            &mut keeper,
            &mut tabs[0],
            &prefs,
            home.path(),
            starting(folder.path(), false),
        );
        let mut agent = started.map(|cleared| agent_deletes_everything(&cleared.launch().cwd));
        let ran_at_once = agent.is_some();
        let held = tabs[0].holding() && tabs[0].awake() && !tabs[0].running();
        let kept = next_kept(&keeper);
        let released = finished(&mut keeper, &mut tabs, &kept);
        for (_, cleared) in &released {
            agent.get_or_insert_with(|| agent_deletes_everything(&cleared.launch().cwd));
        }
        agent.expect("the agent never ran").join().unwrap();
        assert!(walkdir(folder.path()).is_empty());
        let first = kept.result.unwrap();
        let first = first.snapshot();
        assert_eq!(first.files, FILES as u64, "the copy missed files");
        assert!(!ran_at_once && held, "the agent started before its copy");
        let ids: Vec<u64> = released.iter().map(|(id, _)| *id).collect();
        assert_eq!(ids, vec![1]);
        assert!(!tabs[0].holding());
        assert!(!first.label.late);
        assert_eq!(describe(first), "Before Claude in tab 1 started");
        // And all of it comes back.
        let store = Store::open(state.path(), folder.path()).unwrap();
        let plan = store
            .plan(&first.id, &snapshots::Pick::All, true, &Options::default())
            .unwrap();
        assert_eq!(plan.changes.len(), FILES);
    }

    // An agent tab in a folder undo covers waits for its copy while undo
    // is on; with undo off, a shell, or the home folder, it runs at once.
    #[test]
    fn a_tab_waits_for_a_copy_only_when_undo_keeps_one() {
        let home = tempfile::tempdir().unwrap();
        let folder = project(1);
        let mut keeper = idle();
        let on = undo_on();
        let off = Prefs {
            undo: false,
            ..Prefs::default()
        };
        let mut start = |tab: &mut Tab, prefs: &Prefs| {
            let new = starting(&tab.spec.cwd, true);
            let cleared = begin(&mut keeper, tab, prefs, home.path(), new);
            cleared.is_some()
        };
        let mut agent = tab(1, folder.path());
        assert!(!start(&mut agent, &on), "it didn't wait for its copy");
        assert!(agent.holding());
        assert_eq!(agent.spec.not_run, Some(NotRun::default()));
        let mut agent = tab(2, folder.path());
        assert!(start(&mut agent, &off));
        assert!(!agent.holding());
        assert_eq!(agent.spec.not_run, None);
        let mut shell = tab(3, folder.path());
        shell.spec.provider = kennel::provider::Provider::Shell;
        assert!(start(&mut shell, &on));
        let mut at_home = tab(4, home.path());
        assert!(start(&mut at_home, &on));
        assert!(let_go(&mut at_home).is_none());
        // The copy asked for is the folder as the tab's agent finds it.
        let queue = lock(&keeper.queue);
        assert_eq!(queue.jobs.len(), 1);
        let job = &queue.jobs[0].job;
        assert_eq!((job.tab, job.folder.as_path()), (1, folder.path()));
        assert_eq!((job.label.why, job.holds), (Why::Started, true));
    }

    // A claude tab opened in ~/.ssh runs at once, with no copy asked for,
    // and says why undo has none; one in a project says nothing.
    #[test]
    fn an_agent_in_a_folder_of_keys_gets_no_copy_and_says_why() {
        let home = tempfile::tempdir().unwrap();
        let keys = home.path().join(".ssh");
        let api = home.path().join("api");
        std::fs::create_dir_all(&keys).unwrap();
        std::fs::create_dir_all(&api).unwrap();
        let mut keeper = idle();
        let prefs = undo_on();
        let mut agent = tab(1, &keys);
        let cleared = begin(
            &mut keeper,
            &mut agent,
            &prefs,
            home.path(),
            starting(&keys, true),
        );
        assert!(cleared.is_some());
        assert!(lock(&keeper.queue).jobs.is_empty());
        let said = refused(&prefs, &agent, home.path()).unwrap();
        assert_eq!(
            said,
            format!(
                "Undo keeps no copies of {}: it holds keys, tokens or passwords, like ~/.ssh or ~/.aws",
                crate::shown("~/.ssh")
            )
        );
        let at_home = tab(2, home.path());
        assert!(
            refused(&prefs, &at_home, home.path())
                .unwrap()
                .contains("home folder")
        );
        assert_eq!(refused(&prefs, &tab(3, &api), home.path()), None);
        let off = Prefs {
            undo: false,
            ..Prefs::default()
        };
        assert_eq!(refused(&off, &agent, home.path()), None);
    }

    // Only the tabs a finished copy was taken for start, each with its own
    // launch; a copy taken as an agent went to work starts none.
    #[test]
    fn a_finished_copy_starts_only_the_tabs_it_was_taken_for() {
        let (a, b) = (Path::new("/a"), Path::new("/b"));
        let mut keeper = idle();
        let mut tabs = vec![tab(1, a), tab(2, b), tab(3, a)];
        for tab in &mut tabs {
            let (id, folder) = (tab.id, tab.spec.cwd.clone());
            let copy = Some(started(id, &folder));
            assert!(hold_or_run(&mut keeper, tab, copy, launch(&folder), None).is_none());
        }
        let (_, began) = next_job(&keeper);
        let turn = Kept {
            holds: false,
            ..done(a, began)
        };
        assert!(finished(&mut keeper, &mut tabs, &turn).is_empty());
        let ran: Vec<(u64, PathBuf)> = finished(&mut keeper, &mut tabs, &done(a, began))
            .into_iter()
            .map(|(id, cleared)| (id, cleared.launch().cwd.clone()))
            .collect();
        assert_eq!(ran, vec![(1, a.into()), (3, a.into())]);
        assert!(!tabs[0].holding() && tabs[1].holding() && !tabs[2].holding());
        assert_eq!(keeper.wait(2), Some(Wait::Behind(a.into())));
        // Done once, it starts nothing again.
        assert!(finished(&mut keeper, &mut tabs, &done(a, began)).is_empty());
    }

    // "Start Now" runs a held tab's launch at once, and its copy says it
    // is from after the agent started. A tab not waiting starts nothing.
    #[test]
    fn start_now_runs_a_waiting_tab_and_marks_its_copy_late() {
        let folder = Path::new("/p");
        let mut keeper = idle();
        let mut tab = tab(1, folder);
        let copy = Some(started(1, folder));
        assert!(hold_or_run(&mut keeper, &mut tab, copy, launch(folder), None).is_none());
        let cleared = start_now(&mut keeper, &mut tab).expect("it didn't start");
        assert_eq!(cleared.launch().cwd, folder);
        assert!(!tab.holding());
        assert_eq!(keeper.wait(1), None);
        next_job(&keeper);
        assert!(said(&keeper).late);
        assert!(start_now(&mut keeper, &mut tab).is_none());
    }

    // A new session's task stays with the tab, in tabs.json, until its
    // agent runs, and only then is it gone.
    #[test]
    fn a_new_session_waiting_for_its_copy_keeps_its_task_until_it_runs() {
        let folder = Path::new("/p");
        let mut keeper = idle();
        let mut tab = tab(1, folder);
        let task = NotRun {
            task: Some("fix the login test".into()),
        };
        let mut hold = |tab: &mut Tab, new: Option<NotRun>| {
            let copy = Some(started(1, folder));
            hold_or_run(&mut keeper, tab, copy, launch(folder), new).is_none()
        };
        assert!(hold(&mut tab, Some(task.clone())));
        assert_eq!(tab.spec.not_run, Some(task.clone()));
        assert!(let_go(&mut tab).is_some());
        assert_eq!(tab.spec.not_run, None);
        // Put to sleep while it waits: it keeps the task for the next start.
        assert!(hold(&mut tab, Some(task.clone())));
        tab.stop();
        assert!(!tab.awake());
        assert_eq!(tab.spec.not_run, Some(task));
        // A resume keeps nothing.
        assert!(hold(&mut tab, None));
        assert_eq!(tab.spec.not_run, None);
    }

    // The way start in ui/tabs.rs starts a tab, short of drawing it:
    // Kennel::starting, then `begin`. A new claude session put to sleep
    // while it waits, or left waiting as kennel quits, wakes as a new
    // session with the task it was given, never as a resume of a session
    // claude never wrote, and waits for its copy again keeping that task.
    #[test]
    fn a_new_session_that_slept_or_quit_while_waiting_starts_new_with_its_task() {
        let (state, home) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let folder = project(1);
        let (mut k, _) =
            crate::app::Kennel::load(state.path().into(), home.path().into(), "/".into());
        let spec = kennel::state::TabSpec {
            session: Some("2f0c9a4e-1b2d-4c3e-8f90-a1b2c3d4e5f6".into()),
            ..tab(0, folder.path()).spec
        };
        let index = k.insert(spec, None);
        let mut keeper = idle();
        let prefs = undo_on();
        let task = Some("fix the login test".to_string());
        let kept = Some(NotRun { task: task.clone() });

        let new = k.starting(index, true, task.clone()).unwrap();
        assert!(begin(&mut keeper, &mut k.tabs[index], &prefs, home.path(), new).is_none());
        assert!(k.tabs[index].holding());
        assert_eq!(k.tabs[index].spec.not_run, kept);

        // Put to sleep while it waits, then woken: no task asked for, and
        // not as a new session, as enter or a click wakes a tab.
        assert!(k.tabs[index].put_to_sleep());
        let woken = k.starting(index, false, None).unwrap();
        assert!(woken.fresh, "it resumed a session that never ran");
        assert_eq!(woken.task, task);
        assert_eq!(
            woken.launch.args[0], "--session-id",
            "{:?}",
            woken.launch.args
        );
        assert!(!woken.launch.args.iter().any(|a| a == "--resume"));
        assert!(begin(&mut keeper, &mut k.tabs[index], &prefs, home.path(), woken).is_none());
        assert_eq!(k.tabs[index].spec.not_run, kept);

        // Left waiting at quit: tabs.json has its spec, task and all.
        let saved = k.tabs[index].spec.clone();
        let again = k.insert(saved, None);
        let woken = k.starting(again, false, None).unwrap();
        assert_eq!((woken.fresh, woken.task.clone()), (true, task));
        // Once it has run, it resumes like any other tab.
        assert!(begin(&mut keeper, &mut k.tabs[again], &prefs, home.path(), woken).is_none());
        assert!(let_go(&mut k.tabs[again]).is_some());
        assert!(!k.starting(again, false, None).unwrap().fresh);
    }

    // A new session that slept while it waited keeps its task. Woken with
    // no copy to wait for (undo off since, a folder undo doesn't cover, or
    // no thread to take copies), it runs at once and the task goes with
    // it: every later wake resumes the session, never sending the task
    // again as a new one.
    #[test]
    fn a_new_session_that_runs_at_once_gives_up_the_task_it_kept() {
        let (state, home) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let folder = project(1);
        let (mut k, _) =
            crate::app::Kennel::load(state.path().into(), home.path().into(), "/".into());
        let off = Prefs {
            undo: false,
            ..Prefs::default()
        };
        let on = undo_on();
        let mut no_thread = idle();
        no_thread.running = false;
        let cases = [
            (idle(), &off, folder.path()),
            (idle(), &on, home.path()),
            (no_thread, &on, folder.path()),
        ];
        for (i, (mut keeper, prefs, cwd)) in cases.into_iter().enumerate() {
            let spec = kennel::state::TabSpec {
                session: Some(format!("2f0c9a4e-1b2d-4c3e-8f90-a1b2c3d4e5f{i}")),
                not_run: Some(NotRun {
                    task: Some("fix the login test".into()),
                }),
                ..tab(0, cwd).spec
            };
            let index = k.insert(spec, None);
            let woken = k.starting(index, false, None).unwrap();
            assert!(woken.fresh, "it lost the task it kept");
            let tab = &mut k.tabs[index];
            assert!(begin(&mut keeper, tab, prefs, home.path(), woken).is_some());
            assert_eq!(tab.spec.not_run, None, "it keeps a task that ran");
            let again = k.starting(index, false, None).unwrap();
            assert!(!again.fresh, "it would send the task again");
        }
    }

    // With no thread to take copies (Keeper::start couldn't make one), a
    // tab runs at once: no copy will come for it to wait on.
    #[test]
    fn with_no_thread_to_keep_copies_a_tab_starts_at_once() {
        let home = tempfile::tempdir().unwrap();
        let folder = project(1);
        let mut keeper = idle();
        keeper.running = false;
        let mut tab = tab(1, folder.path());
        let new = starting(folder.path(), true);
        let cleared = begin(&mut keeper, &mut tab, &undo_on(), home.path(), new);
        assert!(cleared.is_some(), "it waits for a copy no thread will take");
        assert!(!tab.holding());
        assert_eq!(tab.spec.not_run, None);
        assert_eq!(keeper.wait(1), None);
        assert!(lock(&keeper.queue).held.is_empty());
    }

    // A waiting tab put to sleep, closed, or dropped as kennel quits lets
    // go of its place, whatever stopped it (sleep and close_all in
    // ui/tabs.rs call Tab::put_to_sleep and Tab::stop, nothing of undo's):
    // the copy only it waited for is not taken, and the keeper no longer
    // holds it.
    #[test]
    fn a_waiting_tab_stopped_any_way_drops_the_copy_only_it_waited_for() {
        let (a, b, c) = (Path::new("/a"), Path::new("/b"), Path::new("/c"));
        let mut keeper = idle();
        let mut tabs = vec![tab(1, a), tab(2, b), tab(3, c)];
        for tab in &mut tabs {
            let (id, folder) = (tab.id, tab.spec.cwd.clone());
            let copy = Some(started(id, &folder));
            assert!(hold_or_run(&mut keeper, tab, copy, launch(&folder), None).is_none());
        }
        // Put to sleep the way sleep in ui/tabs.rs does it.
        assert!(tabs[0].put_to_sleep(), "a waiting tab didn't sleep");
        assert_eq!(keeper.wait(1), None);
        assert!(!tabs[0].awake());
        assert!(!tabs[0].put_to_sleep());
        let closed = tabs.remove(2);
        drop(closed);
        assert_eq!(keeper.wait(3), None);
        assert_eq!(keeper.wait(2), Some(Wait::Own));
        assert!(tabs[1].holding());
        assert_eq!(taken(&keeper), vec![(b.into(), false)]);
        lock(&keeper.queue).copying = None;
        // Starting it again asks again; the wait it had before doesn't
        // take the new one with it.
        let copy = Some(started(1, a));
        assert!(hold_or_run(&mut keeper, &mut tabs[0], copy, launch(a), None).is_none());
        let copy = Some(started(1, a));
        assert!(hold_or_run(&mut keeper, &mut tabs[0], copy, launch(a), None).is_none());
        assert_eq!(keeper.wait(1), Some(Wait::Own));
    }

    #[test]
    fn tabs_asking_while_a_copy_runs_wait_for_one_that_begins_after() {
        let folder = Path::new("/p");
        let mut keeper = idle();
        let began = Instant::now() - Duration::from_secs(1);
        copying(&keeper, 1, folder, began);
        // Tab 1 asked before the copy running now began, so it joins it.
        let mut first = started(1, folder);
        first.asked = began - Duration::from_secs(1);
        assert!(keeper.hold(first));
        // Tab 2 asks while that copy is reading the folder: it may have
        // passed files changed since, so tab 2 waits on a copy of its own.
        assert!(keeper.hold(started(2, folder)));
        assert_eq!(keeper.released(&done(folder, began)), vec![1]);
        lock(&keeper.queue).copying = None;
        let (_, again) = next_job(&keeper);
        assert_eq!(keeper.released(&done(folder, again)), vec![2]);
    }

    #[test]
    fn a_tab_started_anyway_makes_its_copy_say_it_is_late() {
        let state = tempfile::tempdir().unwrap();
        let busy = project(200);
        let folder = project(10);
        let mut keeper = Keeper::start(state.path().to_path_buf());
        // Behind another tab's copy, so it is still waiting when you start
        // it anyway.
        assert!(keeper.hold(started(1, busy.path())));
        assert!(keeper.hold(started(2, folder.path())));
        keeper.rush(2);
        let mut late = None;
        for _ in 0..2 {
            let kept = next_kept(&keeper);
            let released = keeper.released(&kept);
            if kept.folder == folder.path() {
                assert!(released.is_empty(), "started already");
                late = Some(kept.result.unwrap());
            }
        }
        let late = late.unwrap();
        assert!(late.snapshot().label.late);
        assert_eq!(describe(late.snapshot()), "After Claude in tab 2 started");
    }

    #[test]
    fn copies_tabs_wait_on_go_ahead_of_those_taken_while_agents_work() {
        let state = tempfile::tempdir().unwrap();
        let busy = project(200);
        let working = project(5);
        let starting = project(5);
        let mut keeper = Keeper::start(state.path().to_path_buf());
        // The first is taken first whatever the timing; the other two wait
        // behind it.
        assert!(keeper.hold(started(1, busy.path())));
        let mut still = started(2, working.path());
        still.label.why = Why::StillWorking;
        assert_eq!(keeper.keep(still), Asked::Queued);
        assert!(keeper.hold(started(3, starting.path())));
        let order: Vec<PathBuf> = (0..3).map(|_| next_kept(&keeper).folder).collect();
        assert_eq!(order[1], starting.path());
        assert_eq!(order[2], working.path());
    }

    // A held tab joining the copy asked for as another agent went to work
    // leaves that copy's mark alone, and sleeping it gives the copy back to
    // that agent.
    #[test]
    fn a_held_tab_joining_a_turns_copy_keeps_its_mark() {
        let state = tempfile::tempdir().unwrap();
        let busy = project(200);
        let folder = project(5);
        let mut keeper = Keeper::start(state.path().to_path_buf());
        assert!(keeper.hold(started(1, busy.path())));
        let mut working = started(2, folder.path());
        working.label.why = Why::Working;
        assert_eq!(keeper.keep(working), Asked::Queued);
        assert!(keeper.hold(started(3, folder.path())));
        let mut kept = next_kept(&keeper);
        if kept.folder == busy.path() {
            kept = next_kept(&keeper);
        }
        assert_eq!(keeper.released(&kept), vec![3]);
        let taken = kept.result.unwrap();
        assert_eq!(taken.snapshot().label.why, Why::Working);
        assert_eq!(taken.snapshot().label.tab.as_deref(), Some("tab 2"));
    }

    #[test]
    fn a_copy_only_a_slept_tab_waited_for_is_not_taken() {
        let state = tempfile::tempdir().unwrap();
        let busy = project(200);
        let slept = project(5);
        let shared = project(5);
        let mut keeper = Keeper::start(state.path().to_path_buf());
        assert!(keeper.hold(started(1, busy.path())));
        assert!(keeper.hold(started(2, slept.path())));
        // Two tabs wait on this one; one of them closing leaves it.
        assert!(keeper.hold(started(3, shared.path())));
        assert!(keeper.hold(started(4, shared.path())));
        keeper.cancel(2);
        keeper.cancel(3);
        assert_eq!(keeper.wait(2), None);
        let first = next_kept(&keeper);
        let second = next_kept(&keeper);
        let mut folders = vec![first.folder, second.folder];
        folders.sort();
        let mut want = vec![busy.path().to_path_buf(), shared.path().to_path_buf()];
        want.sort();
        assert_eq!(folders, want);
        // Nothing else comes: the slept tab's copy was dropped.
        assert!(keeper.hold(started(5, busy.path())));
        assert_eq!(next_kept(&keeper).folder, busy.path());
    }

    #[test]
    fn a_tab_waiting_behind_another_folder_is_told_which() {
        let state = tempfile::tempdir().unwrap();
        let busy = project(200);
        let folder = project(5);
        let mut keeper = Keeper::start(state.path().to_path_buf());
        assert!(keeper.hold(started(1, busy.path())));
        assert!(keeper.hold(started(2, folder.path())));
        assert_eq!(
            keeper.wait(2),
            Some(Wait::Behind(busy.path().to_path_buf()))
        );
        assert_eq!(keeper.wait(1), Some(Wait::Own));
        assert_eq!(keeper.wait(9), None);
    }

    // A copy another tab waits on, begun after this tab asked, already
    // frees it, so asking adds no second walk.
    #[test]
    fn a_tab_asking_after_its_folders_copy_began_joins_it() {
        let folder = Path::new("/p");
        let mut keeper = idle();
        // Asked before the copy below begins, and only held once it runs.
        let second = started(2, folder);
        assert!(keeper.hold(started(1, folder)));
        let (_, began) = next_job(&keeper);
        assert!(keeper.hold(second));
        assert!(lock(&keeper.queue).jobs.is_empty(), "a second walk");
        assert_eq!(keeper.released(&done(folder, began)), vec![1, 2]);
    }

    // A copy begun as an agent went to work, between a tab asking and its
    // ask reaching the queue, would run in the background and be about
    // that agent: the tab waits on one of its own instead, which says
    // "Before ... started" and goes at the usual priority.
    #[test]
    fn a_tab_never_waits_on_a_copy_taken_as_another_agent_went_to_work() {
        let folder = Path::new("/p");
        let mut keeper = idle();
        let asking = started(2, folder);
        assert_eq!(keeper.keep(working(1, folder)), Asked::Queued);
        let (_, began) = next_job(&keeper);
        assert!(keeper.hold(asking));
        let turn = Kept {
            holds: false,
            ..done(folder, began)
        };
        assert_eq!(keeper.released(&turn), Vec::<u64>::new());
        assert_eq!(keeper.wait(2), Some(Wait::Own));
        lock(&keeper.queue).copying = None;
        let (own, again) = next_job(&keeper);
        assert!(!runs_in_background(&own.job));
        assert_eq!(own.job.label.why, Why::Started);
        assert_eq!(keeper.released(&done(folder, again)), vec![2]);
    }

    #[test]
    fn a_turn_read_from_output_is_copied_as_while_it_worked() {
        use kennel::signs::Source;
        use kennel::term::Activity::*;
        assert_eq!(turn_copy(Idle, (Working, None)), Some(Why::Working));
        assert_eq!(
            turn_copy(Idle, (Working, Some(Source::Output))),
            Some(Why::StillWorking)
        );
        // Read from output, only going to work asks for one.
        assert_eq!(turn_copy(Working, (Working, Some(Source::Output))), None);
        assert_eq!(turn_copy(Working, (Idle, Some(Source::Output))), None);
        assert_eq!(turn_copy(Idle, (Blocked, Some(Source::Bell))), None);
        // A turn the CLI reported ends with a copy of its own.
        assert_eq!(turn_copy(Working, (Idle, None)), Some(Why::TurnEnded));
        assert_eq!(turn_copy(Blocked, (Idle, None)), Some(Why::TurnEnded));
    }

    // claude asks before running a command by reporting itself blocked.
    // That is the middle of the turn: asking neither ends it, which would
    // give the turn a receipt and an undo of only its first half, nor does
    // going on after you answer start another, which would leave the undo
    // only what came after the prompt.
    #[test]
    fn a_permission_prompt_neither_ends_a_turn_nor_starts_one() {
        use kennel::term::Activity::*;
        let turn = [Idle, Working, Blocked, Working, Blocked, Working, Idle];
        let copies: Vec<Why> = (turn.windows(2))
            .filter_map(|w| turn_copy(w[0], (w[1], None)))
            .collect();
        assert_eq!(copies, [Why::Working, Why::TurnEnded]);
        // One that asks before it does anything at all starts the turn there.
        assert_eq!(turn_copy(Idle, (Blocked, None)), Some(Why::Working));
        assert_eq!(turn_copy(Blocked, (Working, None)), None);
    }

    #[test]
    fn rows_say_who_was_about_to_work() {
        let label = |why, agent: Option<&str>, tab: Option<&str>| Label {
            why,
            agent: agent.map(String::from),
            tab: tab.map(String::from),
            session: None,
            late: false,
            command: None,
        };
        let say = |l| describe(&snapshot(l));
        assert_eq!(
            say(label(Why::Started, Some("claude"), Some("api-fix"))),
            "Before Claude in api-fix started"
        );
        assert_eq!(
            say(label(Why::Working, Some("codex"), Some("codex"))),
            "Before Codex went to work"
        );
        assert_eq!(
            say(label(Why::StillWorking, None, Some("api"))),
            "While api worked"
        );
        assert_eq!(
            say(label(Why::BeforeRestore, None, None)),
            "Before a restore"
        );
        let command = Label {
            command: Some("rm -rf build".into()),
            ..label(Why::BeforeCommand, Some("claude"), Some("api"))
        };
        assert_eq!(
            say(command.clone()),
            "Before Claude in api ran rm -rf build"
        );
        let late = Label {
            late: true,
            ..command
        };
        assert_eq!(say(late), "After Claude in api ran rm -rf build");
        let end = label(Why::TurnEnded, Some("claude"), Some("api"));
        assert_eq!(say(end.clone()), "After Claude in api finished a turn");
        let late = Label { late: true, ..end };
        assert_eq!(
            say(late),
            "After Claude in api finished a turn and began another"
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
            command: None,
        };
        // Asked for as the agent went to work, but taken seconds later,
        // behind a big folder's first copy: the agent was at work by then.
        keeper.keep(Job {
            tab: 1,
            folder: folder.path().to_path_buf(),
            label: label.clone(),
            options: Options::default(),
            asked: Instant::now() - Duration::from_secs(5),
            holds: false,
        });
        let kept = next_kept(&keeper).result.unwrap();
        assert!(kept.snapshot().label.late);
        assert_eq!(describe(kept.snapshot()), "While Claude in api-fix worked");
        // One taken at once is from before.
        std::fs::write(folder.path().join("a.txt"), "b").unwrap();
        keeper.keep(Job {
            tab: 1,
            folder: folder.path().to_path_buf(),
            label,
            options: Options::default(),
            asked: Instant::now(),
            holds: false,
        });
        let kept = next_kept(&keeper).result.unwrap();
        assert!(!kept.snapshot().label.late);
        assert_eq!(
            describe(kept.snapshot()),
            "Before Claude in api-fix went to work"
        );
    }

    #[test]
    fn a_held_copy_that_waited_its_turn_is_still_from_before() {
        let state = tempfile::tempdir().unwrap();
        let folder = project(5);
        let mut keeper = Keeper::start(state.path().to_path_buf());
        let mut job = started(1, folder.path());
        job.asked = Instant::now() - Duration::from_secs(5);
        assert!(keeper.hold(job));
        let kept = next_kept(&keeper).result.unwrap();
        assert!(!kept.snapshot().label.late);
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
            holds: false,
        };
        // Each one that starts lets one more wait, but asking again while
        // one waits adds nothing.
        let queued = (0..20)
            .filter(|_| keeper.keep(job()) == Asked::Queued)
            .count();
        assert!((1..10).contains(&queued), "{queued}");
        let kept = next_kept(&keeper);
        assert!(matches!(kept.result, Ok(Taken::New(_))));
        assert_eq!(kept.folder, folder.path());
    }
}
