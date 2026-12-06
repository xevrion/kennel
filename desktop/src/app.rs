use std::cell::{Ref, RefCell};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::atomic::AtomicBool;

use gpui_kit::{Entity, Subscription};
use kennel::accounts::Book;
use kennel::agents::{self, Agent};
use kennel::closed::{self, Closed};
use kennel::facts;
use kennel::folders::{
    self, AccountLabel, AccountLabels, Folder, FolderAt, Group, Place, Top, group,
};
use kennel::launch::{self, Hold, Launch, Roots};
use kennel::paths::{folder_name, tilde};
use kennel::program_status::Said;
use kennel::provider::Provider;
use kennel::sessions::{self, Session};
use kennel::sets::{self, Set};
use kennel::signs::Source;
use kennel::spaces::{self, Column, Layout, Line, Side, Space, World};
use kennel::state::{self, State, TabSpec};
use kennel::term::{Activity, Ended};
use kennel::watch::Watching;

use crate::attention::{self, Nudges};
use crate::notify::News;
use crate::prefs::{self, Prefs};
use crate::procs;
use crate::terminal::{GridSize, Room, TerminalView};
use crate::turns::Asked;
use crate::writes;

// Claude rewrites its session title as the conversation goes.
const TITLE_EVERY: Duration = Duration::from_secs(15);
const DISCOVER_EVERY: Duration = Duration::from_secs(2);
const DISCOVER_FOR: Duration = Duration::from_secs(30);

pub struct Run {
    pub view: Entity<TerminalView>,
    pub started: bool,
    // Printed nothing for a while after it opened (STARTING_GRACE): the
    // pane stops covering it and its mark stops spinning, though `started`
    // still waits for the first byte, and what waits on it waits too.
    pub quiet: bool,
    // What the view's output is watched for (ui/watch.rs), said here for
    // the row and the menu. It goes with the run, as the view's watch does.
    pub watching: Option<Watching>,
    _events: Subscription,
}

impl Run {
    pub fn new(view: Entity<TerminalView>, events: Subscription) -> Run {
        Run {
            view,
            started: false,
            quiet: false,
            watching: None,
            _events: events,
        }
    }

    // Still behind "Starting": nothing printed, and not yet long enough to
    // call it a program that starts in silence.
    pub fn starting(&self) -> bool {
        starting(self.started, self.quiet)
    }
}

fn starting(started: bool, quiet: bool) -> bool {
    !started && !quiet
}

// Where the folders and tabs sat (Kennel::placing).
#[derive(Clone, Debug, PartialEq)]
pub struct Placing {
    folders: Vec<Folder>,
    tabs: Vec<TabPlace>,
}

// Where one tab sat: the TabSpec fields that place it in the sidebar.
#[derive(Clone, Debug, PartialEq)]
struct TabPlace {
    id: u64,
    folder: Option<String>,
    above: Option<String>,
    pinned: bool,
    workspace: Option<String>,
}

pub enum Status {
    Running(Run),
    // Its program waits to start until undo's copy of the folder is whole
    // (undo.rs, ui/tabs.rs): the command line ready to run, since when,
    // and its place in the copies' queue, given up when this status goes.
    Holding {
        launch: Box<Launch>,
        since: Instant,
        _ticket: crate::undo::Ticket,
    },
    Sleeping,
    Exited {
        code: u32,
        last_lines: Vec<String>,
    },
    Failed(String),
}

// Codex picks its own session id, so a new codex tab looks for the rollout
// file it writes for a while each time codex starts working, until it is
// found. Not before: codex may write nothing before the first prompt, and a
// tab with no rollout of its own would take the one rollout there, another
// tab's or a terminal's (launch::discover_codex). The first look comes
// DISCOVER_EVERY after the work began, so codex has had time to write it.
pub struct Discovery {
    since: SystemTime,
    until: Instant,
    next: Instant,
}

impl Discovery {
    fn new(since: SystemTime, now: Instant) -> Discovery {
        Discovery {
            since,
            until: now,
            next: now,
        }
    }

    fn looking(&self) -> bool {
        self.next < self.until
    }
}

// A tab kennel put to sleep for sitting idle, so its card can say why.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Slept {
    pub after: Duration,
    // What its programs held, in bytes, if that was known.
    pub freed: Option<u64>,
    // Put to sleep because the machine was short of memory (ui/tight.rs).
    pub tight: bool,
}

impl Slept {
    pub fn describe(&self) -> String {
        let after = match self.tight {
            true => format!("Slept when memory ran low, after {} idle", span(self.after)),
            false => format!("Slept after {} idle", span(self.after)),
        };
        match self.freed {
            Some(bytes) => format!("{after}, frees {}", procs::size(bytes)),
            None => after,
        }
    }
}

// "40 s", "15 min", "1 h", "1 h 20 min".
fn span(time: Duration) -> String {
    let secs = time.as_secs();
    let (hours, minutes) = (secs / 3600, secs % 3600 / 60);
    match secs {
        0..60 => format!("{secs} s"),
        60..3600 => format!("{minutes} min"),
        _ if minutes == 0 => format!("{hours} h"),
        _ => format!("{hours} h {minutes} min"),
    }
}

// What a tab whose folder went says, on its card and once waking failed.
pub fn folder_gone_text(cwd: &Path, home: &Path) -> String {
    format!(
        "{} isn't there any more. {}",
        tilde(cwd, home),
        crate::keys::fill("Move it back[ and press {wake-tab}], or close this tab.")
    )
}

// What deciding to sleep a running tab for being idle looks at.
#[derive(Clone, Copy, Debug)]
pub struct Idle {
    pub active: bool,
    pub activity: Activity,
    // Since its status last changed, it last printed anything, or you last
    // looked at it, whichever came last.
    pub quiet: Duration,
    // From the tab's process tree: None when it could not be read.
    pub busy: Option<bool>,
    pub resumable: bool,
    // kennel is to type continue into it when its usage limit resets
    // (ui/resume.rs), which a sleeping tab can't take.
    pub armed: bool,
}

impl Idle {
    // Never the tab you are on, never an agent at work or waiting on you,
    // never a shell running a command (a build or a server would die with
    // it), never one armed to continue at its limit's reset, and never on a
    // guess: unknown counts as busy.
    pub fn may_sleep(&self, limit: Duration) -> bool {
        !self.active
            && !self.armed
            && self.activity == Activity::Idle
            && self.busy == Some(false)
            && self.resumable
            && self.quiet >= limit
    }
}

pub struct Tab {
    pub id: u64,
    pub spec: TabSpec,
    pub title: Option<String>,
    // What a shell tab runs now, while a command has its terminal
    // (terminal/running.rs): it names a tab you didn't name. Only while it
    // runs.
    pub running: Option<String>,
    pub status: Status,
    pub activity: Activity,
    // Where its activity was read when the program doesn't report it (a
    // bell, a notification, its output), for the status tooltip.
    pub source: Option<Source>,
    // Why the program waits on you, when it said (OSC 7501's kind and msg):
    // the status tooltip gives it.
    pub said: Option<Said>,
    pub unseen: bool,
    // When its activity last changed: how long it has been waiting on you,
    // or since it finished.
    pub changed: Instant,
    // When the tab last showed a sign of life other than output, which its
    // terminal keeps: launched, a status change, or you leaving it.
    pub quiet_since: Instant,
    // When you last moved off it, for listing the tabs you were just on
    // first (ui/switcher.rs). Only for this run.
    pub left: Option<Instant>,
    pub slept: Option<Slept>,
    // When its program last stopped in this run, and as which process:
    // what its transcript says after that, a moment for its last lines
    // aside, was written by something else (ui/wake_look.rs).
    pub stopped: Option<Stopped>,
    // A look before it wakes is under way (ui/wake_look.rs): it shows as
    // starting, and another press waits for that look.
    pub waking: bool,
    // Where unpinning puts a tab pinned in this run: before this tab, when
    // that one is still in the tab's folder.
    pub unpin_before: Option<u64>,
    // What its agent waits on you for, once the transcript has said; gone
    // when it stops waiting (ui/turns.rs).
    pub asked: Option<Asked>,
    // The row's line for a turn cut off when kennel last stopped, until
    // the agent works again.
    pub cut_off: Option<String>,
    // For a claude tab opened on an earlier session, the session after its
    // /clear that it doesn't follow on into (launch::Hold). Only for this
    // run: after a restart, another tab on that session holds it instead.
    held: Option<String>,
    // The account claude or codex was last started on, which it keeps
    // until it starts again however its folder changes. Only for this run.
    account: Option<Started>,
    // The size its terminal last measured its pane at, for this run only.
    pub grid: Option<GridSize>,
    discovery: Option<Discovery>,
    // When a codex tab that knows its session looks again at the rollout
    // its codex holds open, which /new and /resume change: once, soon after
    // each time it starts working (look_again).
    recheck: Option<Instant>,
    // Its running program, whose open files say which rollout a codex tab
    // writes (Lookups::look_up). Only while it runs: launched sets it and
    // stop clears it.
    pid: Option<u32>,
    title_due: Option<Instant>,
    // Why it failed to start, when that is its session being under another
    // account than its folder gives it now (Kennel::launch).
    pub moved: Option<Moved>,
    // Turns its agent finished in this run, and whether the tab was made in
    // this run for a new session, rather than loaded from tabs.json or
    // opened on a session: a race's lane is done once one says so (race.rs).
    pub turns: u32,
    pub fresh: bool,
}

// A tab whose saved session is under another claude or codex account than
// the one its place in the sidebar gives it (launch::moved_from): where the
// session is, and the place whose account that is, for the card's way back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Moved {
    pub account: PathBuf,
    pub back: Option<Opening>,
}

// Where a tab's claude or codex keeps its sessions, as it started with
// them, and what that account was called then (Kennel::tab_account). Every
// reader of a running tab's sessions uses these (Kennel::tab_roots).
#[derive(Clone, Debug)]
struct Started {
    roots: Roots,
    name: Option<String>,
}

impl Tab {
    // As if kennel had started this run on the account in `dir`.
    #[cfg(test)]
    pub fn started_on_for_test(&mut self, dir: PathBuf) {
        let roots = Roots {
            claude: dir.clone(),
            codex: dir,
        };
        self.account = Some(Started { roots, name: None });
    }

    // The claude or codex folder this run was started on, which says its
    // account.
    pub fn started_on(&self) -> Option<&Path> {
        let provider = self.spec.provider;
        self.account.as_ref()?.roots.dir(provider)
    }

    pub fn new(id: u64, spec: TabSpec) -> Tab {
        Tab {
            id,
            spec,
            title: None,
            running: None,
            status: Status::Sleeping,
            activity: Activity::Idle,
            source: None,
            said: None,
            unseen: false,
            changed: Instant::now(),
            quiet_since: Instant::now(),
            left: None,
            slept: None,
            stopped: None,
            waking: false,
            unpin_before: None,
            asked: None,
            cut_off: None,
            held: None,
            account: None,
            grid: None,
            discovery: None,
            recheck: None,
            pid: None,
            title_due: None,
            moved: None,
            turns: 0,
            fresh: false,
        }
    }

    // Whether waking brings back this same session. A codex tab learns its
    // id only after codex writes it; woken before that, it starts a new one.
    pub fn resumable(&self) -> bool {
        self.spec.provider != Provider::Codex || self.spec.session.is_some()
    }

    pub fn run(&self) -> Option<&Run> {
        match &self.status {
            Status::Running(run) => Some(run),
            _ => None,
        }
    }

    pub fn watching(&self) -> Option<&Watching> {
        self.run().and_then(|run| run.watching.as_ref())
    }

    pub fn view(&self) -> Option<&Entity<TerminalView>> {
        self.run().map(|run| &run.view)
    }

    pub fn running(&self) -> bool {
        self.run().is_some()
    }

    // Whether starting the tab starts a new session, and with which task.
    // A new session that never ran (put to sleep, or kennel stopped, while
    // it waited for undo's copy) starts new again with the task typed for
    // it, not as a resume of a session that never was. Asked for a new
    // session instead, it gets the task asked with that.
    pub fn starts_new(&self, fresh: bool, task: Option<String>) -> (bool, Option<String>) {
        match &self.spec.not_run {
            Some(not_run) if !fresh => (true, not_run.task.clone()),
            _ => (fresh || self.spec.not_run.is_some(), task),
        }
    }

    pub fn holding(&self) -> bool {
        matches!(self.status, Status::Holding { .. })
    }

    // Running, or about to: what sleep stops, quit warns about and waking
    // leaves alone.
    pub fn awake(&self) -> bool {
        self.running() || self.holding()
    }

    // Put to sleep (sleep in ui/tabs.rs): a running tab, and one still
    // waiting for undo's first copy, which gives up its place in the queue
    // as its status goes (undo::Ticket). False when it slept already.
    pub fn put_to_sleep(&mut self) -> bool {
        if !self.awake() {
            return false;
        }
        self.stop();
        true
    }

    // A held tab's launch, to run now (undo::finished and undo::start_now,
    // which clear it for start_held in ui/tabs.rs). It reads as asleep until
    // the program is in.
    pub fn let_go(&mut self) -> Option<Launch> {
        if !self.holding() {
            return None;
        }
        match std::mem::replace(&mut self.status, Status::Sleeping) {
            Status::Holding { launch, .. } => Some(*launch),
            _ => None,
        }
    }

    // Yours first, then its session's title, then what its shell runs now,
    // then its folder's.
    pub fn name(&self) -> String {
        let name = self.spec.name.as_ref().or(self.title.as_ref());
        match name.or(self.running.as_ref()) {
            Some(name) => name.clone(),
            None => folder_name(&self.spec.cwd),
        }
    }

    // Whether alt+g can bring the session back once the tab is closed. Claude
    // gets its id up front but writes nothing before the first prompt.
    pub fn saved(&self, roots: &Roots) -> bool {
        match (self.spec.provider, &self.spec.session) {
            (Provider::Claude, Some(id)) => launch::claude_transcript(roots, id).is_some(),
            (_, session) => session.is_some(),
        }
    }

    pub fn launched(&mut self, run: Run, pid: Option<u32>, now: Instant) {
        self.status = Status::Running(run);
        self.began(pid, now);
    }

    // What starting its program sets besides the terminal view, apart so
    // the tests can start a tab without a window.
    fn began(&mut self, pid: Option<u32>, now: Instant) {
        self.pid = pid;
        self.quiet_since = now;
        self.slept = None;
        self.title_due = Some(now);
        self.moved = None;
        // It looks once codex is at work (look_again), not before.
        if self.spec.provider == Provider::Codex && self.spec.session.is_none() {
            self.discovery = Some(Discovery::new(SystemTime::now(), now));
        }
    }

    // Dropping the terminal view drops its pty, which kills the child. A
    // tab waiting for undo's copy gives up its place (undo::Ticket).
    pub fn stop(&mut self) {
        if self.running() || self.pid.is_some() {
            self.stopped = Some(Stopped {
                at: SystemTime::now(),
                when: Instant::now(),
                pid: self.pid,
            });
        }
        self.status = Status::Sleeping;
        self.slept = None;
        self.activity = Activity::Idle;
        self.source = None;
        self.said = None;
        self.asked = None;
        self.discovery = None;
        self.recheck = None;
        self.pid = None;
        self.title_due = None;
        self.running = None;
    }
}

// When a tab's program last stopped, and its first process then. `at`
// compares with transcripts' times; `when` measures how long ago, which a
// wall clock stepped back would get wrong.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stopped {
    pub at: SystemTime,
    pub when: Instant,
    pub pid: Option<u32>,
}

// A tab about to start (Kennel::starting): its command line, whether it is
// a new session, and the task that session starts on. take_task in
// ui/task.rs puts the task on the command line, and leaves here only one it
// put there. `lost`: a codex tab that never learned its session starts a
// new one (launch::resume), and the tab says so.
pub struct Starting {
    pub launch: Launch,
    pub fresh: bool,
    pub task: Option<String>,
    pub lost: bool,
}

// What reopening a closed tab did: added it back at this index, or found its
// session already open in the tab at this index.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reopened {
    Added(usize),
    Shown(usize),
}

// A sleeping tab being woken, its session as its transcript says now, and
// what may have that session open.
#[derive(Clone, Debug)]
pub struct Held {
    pub tab: u64,
    pub session: Session,
    pub holder: crate::platform::Holder,
}

#[derive(Clone)]
pub enum Confirm {
    Close(u64),
    // Picked tabs, closed together after one question.
    CloseTabs(Vec<u64>),
    Quit,
    // Forking a session another terminal is probably still writing.
    ForkLive(Session),
    // A session no tab has that another claude or codex may have open, by
    // what the processes running now say (ui/elsewhere.rs).
    OpenElsewhere(Session, crate::platform::Holder),
    // Sleeping tabs being woken whose sessions another claude or codex may
    // have open (ui/wake_look.rs).
    WakeElsewhere(Vec<Held>),
    // A git worktree's folder, and the clone where git runs to remove it.
    RemoveWorktree {
        top: PathBuf,
        main: PathBuf,
    },
    // Every copy kept for undo, from the settings.
    ClearCopies,
    // A project set, by its name (ui/sets.rs).
    DeleteSet(String),
    // A workspace, by its id; its tabs and folders move, none closes, and
    // those on its account are kept on it (Kennel::keeps_for).
    DeleteWorkspace(String, Vec<Keep>),
    // Claude or codex tabs whose folder gives them their account, moved
    // alone to another workspace, or a folder taken out of the one that
    // does: they would resume under another account, so the question
    // offers to move their top folders whole instead. Nothing moves, and
    // no workspace is made, until you say.
    MoveFolderInstead {
        asked: MoveAsked,
        instead: Instead,
        to: SpaceTo,
    },
    // A change in the sidebar that would take claude or codex tabs off the
    // account their sessions are on: the tabs, the variable that would
    // change, and the change that waits on the answer.
    LeaveAccount {
        tabs: Vec<u64>,
        var: &'static str,
        change: AccountChange,
    },
    // A workspace's variables changing account (its account list or its
    // environment dialog): the tabs with sessions on the old one are kept
    // on it (Kennel::keeps_for). Nothing changes until you say.
    KeepAccounts {
        space: String,
        env: BTreeMap<String, String>,
        account: String,
        keeps: Vec<Keep>,
    },
    // Running new tabs on another account (Settings › Accounts): every
    // workspace that sets none changes with it, so the tabs with sessions on
    // the old one are kept on it. Nothing changes until you say.
    NewTabsAccount {
        new_tabs: kennel::accounts::NewTabs,
        name: String,
        keeps: Vec<Keep>,
    },
    // A tab's own account given up for its place's, which doesn't have its
    // session (the account menu's "Follow api's account").
    FollowPlace(u64),
    // A program in a tab, by its id where kennel knows which, asked the
    // doorbell to open a tab or a session (ui/callers.rs).
    FromTab {
        asks: crate::doorbell::Asks,
        tab: Option<u64>,
    },
}

// What waits on Confirm::LeaveAccount.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AccountChange {
    // Tabs dragged or put (the menu's "Move to folder") where their
    // account differs: out of a folder that gives it, into one that gives
    // another, or loose in a workspace on another. Every tab that moves;
    // the question names only those whose account changes.
    Tabs {
        tabs: Vec<u64>,
        group: Group,
        before: Option<u64>,
    },
    // A tab moved one place up or down (Kennel::step_tab) past its
    // folder's edge, out of it or into the next.
    Step {
        tab: u64,
        step: isize,
    },
    // A folder's variables and account name, from its dialog or its list.
    FolderEnv {
        id: String,
        env: BTreeMap<String, String>,
        account: String,
    },
    DeleteFolder(String),
    // A folder moved inside its workspace: up, down, out, or dragged.
    PlaceFolder {
        id: String,
        at: FolderAt,
    },
    // The tabs into a new folder ("Move to a New Folder…"), which sets no
    // variable and is made only once you say: every tab that moves.
    NewFolder(Vec<u64>),
}

// What was asked to move to another workspace: tabs, or a folder, by id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MoveAsked {
    Tabs(Vec<u64>),
    Folder(String),
}

// Where a move goes: a workspace by its id, or one to make with this name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SpaceTo {
    Id(String),
    New(String),
}

// What moves instead when a move would take a tab out of its account
// (Kennel::tabs_instead, folder_instead).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Instead {
    // Top folders, by id, that move whole with every folder, variable and
    // tab inside them.
    pub folders: Vec<String>,
    // Tabs asked for that are in none of them, which move alone.
    pub rest: Vec<u64>,
    // The variables that would have changed, each once, in the order the
    // tabs were picked.
    pub vars: Vec<&'static str>,
    // What still changes account after that, in a workspace on another
    // one, and how each such tab is kept on its own (Kennel::keeps_for).
    pub keep: Vec<Keep>,
}

// What a move to another workspace comes to (Kennel::plan_tabs_move,
// plan_folder_move): nothing, because it is all there already; the
// question about an account first, for these tabs; or the move, of these
// tabs alone (none listed for a folder, which moves whole).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SpaceMove {
    Nothing,
    Ask(Vec<u64>, Instead),
    Alone(Vec<u64>),
}

// Whether the account `roots` holds the session `id` of `provider`, as far
// as can be told without walking a whole codex sessions/ folder, which
// would stall the window (Rollouts::has). A rollout only a walk finds is
// left to the wake, which walks off the UI thread and fails the tab with
// the way to its account.
fn has_session(rollouts: &Rollouts, roots: &Roots, provider: Provider, id: &str) -> bool {
    match provider {
        Provider::Claude => launch::claude_transcript(roots, id).is_some(),
        Provider::Codex => rollouts.has(&roots.codex, id) == Some(true),
        Provider::Shell => false,
    }
}

// Whether a change of account costs the tab its session: a claude or codex
// tab (not a custom agent) with one, or running, since a running codex tab
// has one under the account it started on before kennel learns its id.
fn minds(tab: &Tab) -> bool {
    let agent = matches!(tab.spec.provider, Provider::Claude | Provider::Codex);
    agent && tab.spec.agent.is_none() && (tab.spec.session.is_some() || tab.awake())
}

// What forking a session needs first (Kennel::fork_check).
#[derive(Debug, PartialEq, Eq)]
pub enum ForkCheck {
    Go,
    // Another terminal is probably still writing it.
    Ask,
    // It can't be forked, and this says why.
    Refuse(String),
}

// The tabs, which one is active, and the start folder, without drawing or
// process handling. Nothing in here needs a window.
//
// The tabs are kept in sidebar order, so a folder's tabs sit next to each
// other (see kennel::folders); everything that moves a tab keeps it so.
pub struct Kennel {
    pub tabs: Vec<Tab>,
    pub folders: Vec<Folder>,
    // The workspaces, never none, and the one on screen (see
    // kennel::spaces). Each workspace's tabs sit together in `tabs`.
    pub spaces: Vec<Space>,
    pub space: usize,
    // Your own coding agents, from agents.json (see kennel::agents).
    pub agents: Vec<Agent>,
    // Tabs closed lately, newest first, from closed.json (see kennel::closed).
    pub closed: Vec<Closed>,
    // Folders' tabs saved to open again, from sets.json (see kennel::sets).
    pub sets: Vec<Set>,
    pub active: usize,
    // Sleeping and exited tabs have no row in the sidebar (alt+shift+h).
    // A desktop setting, saved in desktop.json, not tabs.json.
    pub hide_asleep: bool,
    // The focused pane alone fills the pane area (zoom-pane), for this run
    // only; the layout itself stays as saved.
    pub zoomed: bool,
    // The tab last dropped on the panes and the tab of the pane it was
    // dropped on, which stays in sight beside it while it has the keys in a
    // window too small for every pane (spaces::fitted).
    beside: Option<(u64, u64)>,
    // A tab whose row is being dragged keeps its row while it is held
    // (Workspace::reopen_under_drag).
    pub held_row: Option<u64>,
    // The tabs drawn in a pane last frame. Fewer than on_screen while
    // zoomed, or in a window too small for every pane (spaces::fitted):
    // what finishes where you can see it goes by these.
    pub drawn: Vec<u64>,
    pub home: PathBuf,
    pub default_dir: PathBuf,
    pub grid: GridSize,
    // The pane area and the terminals' cells, from the last frame: what a
    // tab that has not drawn yet works its first size out from.
    pub room: Option<Room>,
    // A race's lanes about to open side by side, and the pane the next one
    // takes: set while Workspace::start_lanes starts them, so each lane's
    // program starts at its pane's size before the lanes are laid out.
    pub lanes_ahead: Option<(usize, usize)>,
    // The reminders for tabs that wait on you, and the snoozed tabs. The
    // snoozes are saved beside each tab in tabs.json (see Kennel::save).
    pub nudges: Nudges,
    // Files that are there but could not be read this run, so saving would
    // write over what kennel never saw (see kennel::state::Trouble).
    tabs_unread: bool,
    // tabs.json was read and parsed: not unread, and not moved aside to
    // tabs.json.bad (see tabs_loaded).
    tabs_loaded: bool,
    closed_unread: bool,
    // desktop.json's, which main reads (prefs::load) and Workspace saves.
    pub prefs_unread: bool,
    state_dir: PathBuf,
    next_id: u64,
    // Each claude tab's sessions before its /clears, by tab id, with the
    // session they were read back from: in memory only, and read again
    // once the tab's session moves on (Kennel::earlier).
    earlier: HashMap<u64, (String, Vec<Earlier>)>,
    // The account labels for the folders and workspaces as they were when
    // last worked out, so rows drawn many times a second don't look at
    // every folder each time (account_label).
    labels: RefCell<Option<(LabelsKey, AccountLabels)>>,
    // The tabs already said to be off their session's account, so moving
    // another tab doesn't say it of them again (Kennel::newly_off_account).
    off_account: HashSet<u64>,
    // What walks of codex sessions/ folders found, for tabs waking, and the
    // tabs waiting on one (Kennel::rollout_to_find).
    pub rollouts: Rollouts,
    // The accounts added by name and the one new tabs run on, from
    // desktop.json (kennel::accounts). Workspace sets it from the prefs and
    // saves it back with them.
    pub book: Book,
    // The races whose worktrees git is making now, by folder id (race.rs).
    pub racing: HashSet<String>,
}

// A codex tab whose place gives it another account than it last ran on
// wakes only once kennel knows where its rollout is (launch::moved_from_with),
// and finding that out can mean walking every day folder of a sessions/,
// tens of milliseconds on a big one. Walks run off the UI thread
// (find_rollout in ui/tabs.rs) and leave their answer here for the wake
// that asked, which takes it (Kennel::launch), so nothing goes stale.
#[derive(Default)]
pub struct Rollouts {
    known: HashMap<launch::Unknown, bool>,
    // Tabs whose wake waits on a walk, which waking again doesn't repeat.
    pub waiting: HashSet<u64>,
}

impl Rollouts {
    pub fn found(&mut self, unknown: launch::Unknown, there: bool) {
        self.known.insert(unknown, there);
    }

    // Whether `dir` has rollout `id`: what a walk found, or what the day
    // folders the id names say when they have it (sessions::rollout_on_its_day,
    // three directory reads). None when only a walk can tell.
    fn has(&self, dir: &Path, id: &str) -> Option<bool> {
        let unknown = launch::Unknown {
            dir: dir.to_path_buf(),
            id: id.to_string(),
        };
        if let Some(&there) = self.known.get(&unknown) {
            return Some(there);
        }
        kennel::sessions::rollout_on_its_day(dir, id).map(|_| true)
    }

    // A wake took what the walks found for session `id`.
    fn forget(&mut self, id: &str) {
        self.known.retain(|unknown, _| unknown.id != id);
    }
}

// What the account labels are worked out from: the folders, and what of
// each workspace names or sets an account. A pane's width changing doesn't
// rename anything.
type LabelsKey = (
    Book,
    Vec<Folder>,
    Vec<(String, String, BTreeMap<String, String>, Option<String>)>,
);

fn labels_key(book: &Book, folders: &[Folder], spaces: &[Space]) -> LabelsKey {
    let spaces = (spaces.iter())
        .map(|s| {
            (
                s.id.clone(),
                s.name.clone(),
                s.env.clone(),
                s.account.clone(),
            )
        })
        .collect();
    (book.clone(), folders.to_vec(), spaces)
}

// Where a session opens (Kennel::place_for): in a folder, or loose in a
// workspace, by id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Opening {
    pub folder: Option<String>,
    pub workspace: Option<String>,
}

impl Kennel {
    pub fn load(
        state_dir: PathBuf,
        home: PathBuf,
        default_dir: PathBuf,
    ) -> (Kennel, Option<String>) {
        let (saved, warning) = state::load(&state_dir);
        let (agents, agents_warning) = agents::load(&state_dir);
        let (closed, closed_warning) = closed::load(&state_dir);
        let (sets, sets_warning) = sets::load(&state_dir);
        let spaces = match saved.workspaces {
            spaces if spaces.is_empty() => vec![Space::main()],
            spaces => spaces,
        };
        let mut kennel = Kennel {
            tabs: Vec::new(),
            folders: saved.folders,
            space: spaces::index_of(&spaces, saved.workspace.as_deref()),
            spaces,
            agents,
            closed,
            sets: sets.sets,
            active: saved.active,
            hide_asleep: false,
            book: Book::default(),
            zoomed: false,
            beside: None,
            held_row: None,
            drawn: Vec::new(),
            home,
            default_dir,
            grid: GridSize::default(),
            room: None,
            lanes_ahead: None,
            nudges: Nudges::default(),
            tabs_unread: warning.as_ref().is_some_and(|t| t.unread),
            tabs_loaded: warning.is_none(),
            closed_unread: closed_warning.as_ref().is_some_and(|t| t.unread),
            prefs_unread: false,
            state_dir,
            next_id: 0,
            earlier: HashMap::new(),
            labels: RefCell::default(),
            off_account: HashSet::new(),
            rollouts: Rollouts::default(),
            racing: HashSet::new(),
        };
        let now = Instant::now();
        let clock = SystemTime::now();
        for (i, spec) in saved.tabs.into_iter().enumerate() {
            let id = kennel.alloc_id();
            if let Some(kept) = saved.snoozes.get(i) {
                kennel.nudges.restore(id, *kept, clock);
            }
            let mut tab = Tab::new(id, spec);
            // Sleeping tabs still show their session's title, read once.
            tab.title_due = Some(now);
            kennel.tabs.push(tab);
        }
        // Tabs already off their account when kennel last stopped were
        // said to be then, and their cards say it again when they wake;
        // the first save must not say they just moved.
        kennel.newly_off_account();
        // Several files can be broken at once, and each warning says where
        // its file went.
        let warnings: Vec<String> = warning
            .into_iter()
            .chain(agents_warning)
            .chain(closed_warning)
            .chain(sets_warning)
            .map(|t| t.text)
            .collect();
        (kennel, (!warnings.is_empty()).then(|| warnings.join("\n")))
    }

    // What a tab at `place` starts with on top of kennel's environment:
    // its workspace's variables, then its folders' (folders::env_at).
    pub fn vars(&self, place: Place) -> Vec<(String, String)> {
        folders::env_at(&self.book, &self.folders, &self.spaces, place, &self.home)
    }

    // Where claude and codex keep sessions for tabs at `place`: where a tab
    // there would run now. An existing tab's are tab_roots.
    pub fn roots(&self, place: Place) -> Roots {
        Roots::new(&self.home, &self.vars(place))
    }

    // Where an existing tab's sessions are: the account it started on while
    // it runs, since a change to its folder or workspace reaches it only
    // when it starts again, else its place's.
    pub fn tab_roots(&self, tab: &Tab) -> Roots {
        match tab.account.as_ref().filter(|_| tab.awake()) {
            Some(started) => started.roots.clone(),
            None => self.roots(Place::of(&tab.spec)).at(&tab.spec.cwd),
        }
    }

    // tab_roots for the tab whose spec this is, or where a tab with it
    // would run.
    pub fn spec_roots(&self, spec: &TabSpec) -> Roots {
        match self.tabs.iter().find(|t| std::ptr::eq(&t.spec, spec)) {
            Some(tab) => self.tab_roots(tab),
            None => self.roots(Place::of(spec)).at(&spec.cwd),
        }
    }

    // Loose in the workspace on screen.
    pub fn loose_here(&self) -> Place<'_> {
        Place::loose(self.spaces.get(self.space).map(|s| s.id.as_str()))
    }

    // Where the tab's saved session is, when the account its place in the
    // sidebar gives it doesn't have it (launch::moved_from), and the place
    // whose account that is.
    fn moved(&self, index: usize) -> Option<Moved> {
        let spec = &self.tabs.get(index)?.spec;
        let account = self.moved_from(spec)?;
        Some(Moved {
            back: self.account_place(spec.provider, &spec.cwd, &account, self.space_of(index)),
            account,
        })
    }

    // launch::moved_from for a tab where it sits: the account it last ran
    // on, then every other one kennel knows.
    fn moved_from(&self, spec: &TabSpec) -> Option<PathBuf> {
        let (roots, accounts) = self.accounts_for(spec);
        launch::moved_from(spec, &roots, &accounts)
    }

    fn accounts_for(&self, spec: &TabSpec) -> (Roots, Vec<PathBuf>) {
        let roots = self.roots(Place::of(spec)).at(&spec.cwd);
        let accounts: Vec<PathBuf> = (self.accounts().into_iter())
            .filter_map(|r| r.at(&spec.cwd).dir(spec.provider).map(Path::to_path_buf))
            .collect();
        (roots, accounts)
    }

    // moved_from as waking the tab asks it, with no walk of a codex
    // sessions/ folder on this thread: what the walks found so far
    // (Rollouts), or the folder still to walk.
    fn moved_known(&self, index: usize) -> Result<Option<Moved>, launch::Unknown> {
        let Some(tab) = self.tabs.get(index) else {
            return Ok(None);
        };
        let spec = &tab.spec;
        let (roots, accounts) = self.accounts_for(spec);
        let rollouts = &self.rollouts;
        let account =
            launch::moved_from_with(spec, &roots, &accounts, |dir, id| rollouts.has(dir, id))?;
        Ok(account.map(|account| Moved {
            back: self.account_place(spec.provider, &spec.cwd, &account, self.space_of(index)),
            account,
        }))
    }

    // The codex sessions/ folder to walk before tab `index` can wake as
    // `fresh` asks, or None when it can wake now. A fresh start resumes
    // nothing and looks nothing up.
    pub fn rollout_to_find(&self, index: usize, fresh: bool) -> Option<launch::Unknown> {
        let tab = self.tabs.get(index)?;
        let (fresh, _) = tab.starts_new(fresh, None);
        if fresh || tab.awake() {
            return None;
        }
        self.moved_known(index).err()
    }

    // The account folder a claude or codex tab's session is on: the one it
    // started on while it runs, else where its saved session is, which is
    // its place's unless it was moved off it (moved_from). Never just where
    // it sits, or a tab already off its account would be counted on the
    // wrong one.
    fn session_dir(&self, tab: &Tab) -> Option<PathBuf> {
        let provider = tab.spec.provider;
        if tab.awake() {
            return self.tab_roots(tab).dir(provider).map(Path::to_path_buf);
        }
        let here = self.roots(Place::of(&tab.spec)).at(&tab.spec.cwd);
        let here = here.dir(provider)?.to_path_buf();
        Some(self.moved_from(&tab.spec).unwrap_or(here))
    }

    // session_dir, for a tab whose place gives it that account now: a
    // change can take only such a tab off its account. One already off it
    // waits to be moved back (Moved), and no change is asked about for it.
    fn on_account(&self, tab: &Tab) -> Option<PathBuf> {
        let dir = self.session_dir(tab)?;
        let here = self.roots(Place::of(&tab.spec)).at(&tab.spec.cwd);
        (here.dir(tab.spec.provider))
            .is_some_and(|d| kennel::platform::same_path(d, &dir))
            .then_some(dir)
    }

    // Puts a tab whose session is under another account back in the place
    // whose account that is (Moved::back). A place in another workspace
    // takes the tab there, and that workspace comes on screen with the tab
    // in front. Returns whether the tab is there now.
    pub fn move_back(&mut self, id: u64) -> bool {
        let Some(back) = (self.by_id(id)).and_then(|t| t.moved.as_ref()?.back.clone()) else {
            return false;
        };
        let space = match back.folder.as_deref().and_then(|f| self.folder_index(f)) {
            Some(f) => spaces::folder_space(&self.spaces, &self.folders, f),
            None => spaces::index_of(&self.spaces, back.workspace.as_deref()),
        };
        if self.space_of_id(id) != Some(space) {
            self.move_to_workspace(id, space);
        }
        if let Some(index) = self.index_of(id) {
            self.focus(index);
        }
        self.place(id, Group::from(back.folder.clone()), None);
        (self.by_id(id)).is_some_and(|t| t.spec.folder == back.folder)
            && self.space_of_id(id) == Some(space)
    }

    // The command that resumes the tab in another terminal, with the
    // variables to put in front of it (ui/menu.rs, resume_command): its
    // workspace's and folder's, but for a tab moved off its session's
    // account, that account's. With its place's alone, claude would start
    // a blank session under the same id, which the tab would then resume
    // in place of its conversation.
    pub fn resume_elsewhere(&self, index: usize) -> Option<(Vec<(String, String)>, Launch)> {
        let spec = &self.tabs.get(index)?.spec;
        let mut vars = self.tab_env(spec);
        if let Some(moved) = self.moved(index)
            && let Some(var) = folders::account_key(spec.provider)
        {
            vars.retain(|(key, _)| key != var);
            vars.push((var.to_string(), moved.account.display().to_string()));
        }
        let (launch, _) = launch::for_tab(spec, &self.agents, &vars, &self.home, false).ok()?;
        Some((vars, launch))
    }

    // The first place where a tab in `cwd` runs under `account`, read as
    // `moved` reads it, so a relative account path still finds its way
    // back: loose in the tab's own workspace `space`, then its folders,
    // then each other workspace the same way, which moving back would take
    // it to.
    fn account_place(
        &self,
        provider: Provider,
        cwd: &Path,
        account: &Path,
        space: usize,
    ) -> Option<Opening> {
        self.first_place(space, |place| {
            (self.roots(place).at(cwd).dir(provider))
                .is_some_and(|dir| kennel::platform::same_path(dir, account))
        })
    }

    // The first place `fits`: loose in workspace `first`, then its folders
    // in the sidebar's list, then each other workspace the same way.
    fn first_place(&self, first: usize, fits: impl Fn(Place) -> bool) -> Option<Opening> {
        let id_of = |space: usize| self.spaces.get(space).map(|s| s.id.clone());
        let order = std::iter::once(first).chain((0..self.spaces.len()).filter(|&s| s != first));
        for space in order {
            let id = id_of(space);
            if fits(Place::loose(id.as_deref())) {
                return Some(Opening {
                    folder: None,
                    workspace: id,
                });
            }
            let inside = (0..self.folders.len())
                .filter(|&f| spaces::folder_space(&self.spaces, &self.folders, f) == space);
            for f in inside {
                if fits(Place::at(Some(&self.folders[f].id))) {
                    return Some(Opening {
                        folder: Some(self.folders[f].id.clone()),
                        workspace: id,
                    });
                }
            }
        }
        None
    }

    // What a tab moved off its session's account says when it won't wake.
    fn moved_text(&self, index: usize, moved: &Moved) -> String {
        let at = tilde(&moved.account, &self.home);
        let here = self.space_of(index);
        // A place in another workspace says which, since moving back goes
        // there.
        let space_name = |space: usize| {
            (space != here)
                .then(|| self.spaces.get(space))
                .flatten()
                .map(|s| s.name.clone())
        };
        let Some(back) = &moved.back else {
            // The tab can pick that account for itself (resume_on_own).
            let picks = (self.tabs.get(index)).is_some_and(|t| {
                self.pick_for(&t.spec, Some(moved.account.clone()))
                    .is_some()
            });
            if picks {
                return format!(
                    "This session is in {at}, and no workspace or folder points there now. Resume it on that account, or start a new session."
                );
            }
            let provider = (self.tabs.get(index)).map_or(Provider::Claude, |t| t.spec.provider);
            let key = folders::account_key(provider).unwrap_or("CLAUDE_CONFIG_DIR");
            // The value kennel itself would write for that account: empty
            // for the default one, since claude keys its login to the
            // variable's text and ~/.claude written out would be another
            // login.
            let set = match self.account_value(provider, &moved.account) {
                value if value.is_empty() => format!("{key}= with nothing after it"),
                value => format!("{key}={value}"),
            };
            return format!(
                "This session is in {at}, and no workspace or folder points there now. Set {set} on a workspace or folder and move the tab there, or start a new session."
            );
        };
        match back.folder.as_deref() {
            Some(id) => {
                let name = self.folder(id).map(|f| f.name.clone()).unwrap_or_default();
                let space = (self.folder_index(id))
                    .map(|f| spaces::folder_space(&self.spaces, &self.folders, f))
                    .and_then(space_name)
                    .map(|name| format!(" in {name}"))
                    .unwrap_or_default();
                format!(
                    "This session is in {at}. Move the tab back to {name}{space}, or start a new session."
                )
            }
            None => {
                let space = spaces::index_of(&self.spaces, back.workspace.as_deref());
                match space_name(space) {
                    Some(name) => format!(
                        "This session is in {at}. Move the tab back to {name}, or start a new session."
                    ),
                    None => format!(
                        "This session is in {at}. Move the tab out of its folder, or start a new session."
                    ),
                }
            }
        }
    }

    // Whether the tab would wake under another account than `account`,
    // where its session is, from where it sits now.
    fn off(&self, tab: &Tab, account: &Path) -> bool {
        if tab.spec.session.is_none() || tab.spec.agent.is_some() {
            return false;
        }
        let roots = self.roots(Place::of(&tab.spec)).at(&tab.spec.cwd);
        (roots.dir(tab.spec.provider)).is_some_and(|dir| !kennel::platform::same_path(dir, account))
    }

    // The tabs that have gone off their session's account since this was
    // last asked, by a move, a deleted folder or a changed environment.
    // Each is counted once, until it is back.
    pub fn newly_off_account(&mut self) -> usize {
        let off: HashSet<u64> = (self.tabs.iter())
            .filter(|t| (t.spec.account.as_deref()).is_some_and(|account| self.off(t, account)))
            .map(|t| t.id)
            .collect();
        let new = off.difference(&self.off_account).count();
        self.off_account = off;
        new
    }

    // Tabs a question asked about, which "Change anyway" takes off their
    // account: said there, so newly_off_account doesn't say it again.
    pub fn asked_off(&mut self, tabs: &[u64]) {
        self.off_account.extend(tabs.iter().copied());
    }

    // Every workspace and folder that sets claude's or codex's config
    // folder is an account a session can go on in ("Continue in..." and a
    // race's lanes): the workspaces first, in switcher order, then the
    // folders in the sidebar's. handoff::targets shows one account once, as
    // the workspace's when both have it.
    pub fn account_places(&self) -> Vec<kennel::handoff::Account> {
        let own = Roots::new(&self.home, &[]);
        let account = |place: Place, name: &str, folder: Option<&str>, space: Option<&str>| {
            let roots = self.roots(place);
            let account = kennel::handoff::Account {
                folder: folder.map(str::to_string),
                workspace: space.map(str::to_string),
                name: kennel::text::fit(name, 24),
                claude: (roots.claude != own.claude).then(|| roots.claude.clone()),
                codex: (roots.codex != own.codex).then(|| roots.codex.clone()),
                added: false,
            };
            (account.claude.is_some() || account.codex.is_some()).then_some(account)
        };
        let spaces = (self.spaces.iter()).filter_map(|s| {
            let name = self
                .space_account_name_of(&s.id)
                .unwrap_or_else(|| s.name.clone());
            account(Place::loose(Some(&s.id)), &name, None, Some(&s.id))
        });
        let folders = (self.folders.iter())
            .filter_map(|f| account(Place::at(Some(&f.id)), &f.name, Some(&f.id), None));
        spaces.chain(folders).collect()
    }

    // Where a session can go on ("Continue in..."): the places that set an
    // account (account_places), then each account added by name, then every
    // other account the account menu lists (accounts_of), kennel's own
    // among them, which a tab reaches by picking it.
    pub fn hand_off_accounts(&self) -> Vec<kennel::handoff::Account> {
        let mut out = self.account_places();
        for added in &self.book.added {
            out.push(kennel::handoff::Account {
                folder: None,
                workspace: None,
                name: kennel::text::fit(&added.name, 24),
                claude: added.dir(Provider::Claude, &self.home),
                codex: added.dir(Provider::Codex, &self.home),
                added: true,
            });
        }
        for provider in [Provider::Claude, Provider::Codex] {
            for other in self.accounts_of(provider) {
                let listed = out.iter().any(|a| {
                    let dir = match provider {
                        Provider::Claude => a.claude.as_deref(),
                        _ => a.codex.as_deref(),
                    };
                    dir.is_some_and(|d| kennel::platform::same_path(d, &other.dir))
                });
                if listed {
                    continue;
                }
                let dir = Some(other.dir);
                out.push(kennel::handoff::Account {
                    folder: None,
                    workspace: None,
                    name: kennel::text::fit(&other.name, 24),
                    claude: dir.clone().filter(|_| provider == Provider::Claude),
                    codex: dir.filter(|_| provider == Provider::Codex),
                    added: true,
                });
            }
        }
        out
    }

    // Every account the picker lists sessions from: kennel's own, then any
    // a workspace or folder points to.
    pub fn accounts(&self) -> Vec<Roots> {
        let tabs: Vec<&TabSpec> = self.tabs.iter().map(|t| &t.spec).collect();
        let mut out = folders::accounts(&self.book, &self.folders, &self.spaces, &tabs, &self.home);
        // A running tab still on an account nothing points to any more is
        // one whose sessions are listed too.
        for tab in self.tabs.iter().filter(|t| t.awake()) {
            if let Some(started) = &tab.account
                && !out.contains(&started.roots)
            {
                out.push(started.roots.clone());
            }
        }
        out
    }

    // Each workspace's and sidebar folder's name with the claude or codex
    // directory its environment moves away from kennel's own, for `acct:`
    // in the picker (kennel::filter).
    // The names the account labels give them come first, so `acct:` takes
    // what a tab's row says.
    pub fn account_names(&self) -> Vec<(String, PathBuf)> {
        let own = Roots::new(&self.home, &[]);
        let mut out = self.labels().names();
        let spaces = (self.spaces.iter()).map(|s| (s.name.clone(), Place::loose(Some(&s.id))));
        let folders = (self.folders.iter()).map(|f| (f.name.clone(), Place::at(Some(&f.id))));
        for (name, place) in spaces.chain(folders) {
            let roots = self.roots(place);
            if roots.claude != own.claude {
                out.push((name.clone(), roots.claude.clone()));
            }
            if roots.codex != own.codex {
                out.push((name, roots.codex));
            }
        }
        out
    }

    // Where a session from the picker opens: `wanted` (a folder, or none
    // for loose in the workspace on screen) when its account is the
    // session's, else the first place whose account is, so claude or codex
    // finds the session to resume. The workspace on screen comes first,
    // loose then its folders, then each other workspace the same way, so a
    // session stays on screen when it can.
    pub fn place_for(&self, session: &Session, wanted: Option<String>) -> Opening {
        self.place_for_dir(session.provider, &session.config, wanted)
    }

    // The same for a session of `provider` kept in the account folder
    // `config`.
    pub fn place_for_dir(
        &self,
        provider: Provider,
        config: &Path,
        wanted: Option<String>,
    ) -> Opening {
        let fits = |place: Place| self.roots(place).dir(provider) == Some(config);
        let on_screen = Opening {
            folder: wanted.clone(),
            workspace: self.spaces.get(self.space).map(|s| s.id.clone()),
        };
        let wanted_place = match wanted.as_deref() {
            Some(folder) if self.folder(folder).is_some() => Place::at(Some(folder)),
            _ => self.loose_here(),
        };
        if fits(wanted_place) {
            return on_screen;
        }
        self.first_place(self.space, fits).unwrap_or(on_screen)
    }

    pub fn set_folder_env(&mut self, id: &str, env: BTreeMap<String, String>) {
        if let Some(folder) = self.folder_mut(id) {
            folder.env = env;
        }
    }

    // What the folder's account goes by; empty goes back to the folder's
    // name.
    pub fn set_folder_account(&mut self, id: &str, name: &str) {
        if let Some(folder) = self.folder_mut(id) {
            let name = name.trim();
            folder.account = (!name.is_empty()).then(|| name.to_string());
        }
    }

    // The account labels for the folders and workspaces as they are now,
    // worked out again only when they have changed.
    pub fn labels(&self) -> Ref<'_, AccountLabels> {
        let key = labels_key(&self.book, &self.folders, &self.spaces);
        let stale = (self.labels.borrow().as_ref()).is_none_or(|(was, _)| *was != key);
        if stale {
            let labels = AccountLabels::new(&self.book, &self.folders, &self.spaces, &self.home);
            *self.labels.borrow_mut() = Some((key, labels));
        }
        Ref::map(self.labels.borrow(), |l| match l {
            Some((_, labels)) => labels,
            None => unreachable!("worked out just above"),
        })
    }

    // Whether `provider`'s tabs say their account: once the folders give
    // it more than one, or a tab still runs on one they no longer send it
    // to.
    fn several(&self, labels: &AccountLabels, provider: Provider) -> bool {
        labels.several(provider)
            || self.tabs.iter().any(|t| {
                t.spec.provider == provider
                    && t.spec.agent.is_none()
                    && t.awake()
                    && (t.account.as_ref())
                        .and_then(|a| a.roots.dir(provider))
                        .is_some_and(|dir| Some(dir) != labels.own(provider))
            })
    }

    // The account a tab of `provider` started at `place` now runs on, once
    // there is more than one (folders::AccountLabels).
    pub fn account_label(&self, place: Place, provider: Provider) -> Option<AccountLabel> {
        let labels = self.labels();
        if !self.several(&labels, provider) {
            return None;
        }
        let dir = labels.dir(place, provider)?;
        labels.label(provider, &dir, None)
    }

    // The account the tab's agent runs on: an awake tab's is the one it
    // started on, since moving it or changing its folder's variables
    // reaches it only when it starts again. A custom agent's is its own
    // business, so it has none.
    pub fn tab_account(&self, tab: &Tab) -> Option<AccountLabel> {
        if tab.spec.agent.is_some() {
            return None;
        }
        let provider = tab.spec.provider;
        let started = (tab.account.as_ref().filter(|_| tab.awake()))
            .and_then(|a| Some((a.roots.dir(provider)?.to_path_buf(), a)));
        let Some((dir, started)) = started else {
            return self.account_label(Place::of(&tab.spec), provider);
        };
        let labels = self.labels();
        if !self.several(&labels, provider) {
            return None;
        }
        labels.label(provider, &dir, started.name.as_deref())
    }

    pub fn agent(&self, name: &str) -> Option<&Agent> {
        agents::find(&self.agents, name)
    }

    // agents.json may have been edited by hand since kennel read it. A
    // broken edit is moved aside and the list kennel last knew is written
    // back, so tabs keep their agents; the message says where the edit went.
    // A file that could not be read at all stays as it is.
    pub fn reload_agents(&mut self) -> Option<String> {
        match agents::load(&self.state_dir) {
            (agents, None) => {
                self.agents = agents;
                None
            }
            (_, Some(trouble)) => {
                if !trouble.unread {
                    let _ = agents::save(&self.state_dir, &self.agents);
                }
                Some(trouble.text)
            }
        }
    }

    // Both start from the file, not the list read at start, so a change
    // from settings never writes over a hand edit, and the list in memory
    // only changes once the file has.
    pub fn add_agent(&mut self, agent: Agent) -> Result<(), String> {
        if let Some(warning) = self.reload_agents() {
            return Err(warning);
        }
        let mut agents = self.agents.clone();
        agents.push(agents::check(agent, &agents)?);
        agents::save(&self.state_dir, &agents)
            .map_err(|e| format!("Couldn't save agents. {}", kennel::text::io_words(&e)))?;
        self.agents = agents;
        Ok(())
    }

    // Tabs that run it stay, and say so when they next start.
    pub fn remove_agent(&mut self, name: &str) -> Result<(), String> {
        if let Some(warning) = self.reload_agents() {
            return Err(warning);
        }
        let mut agents = self.agents.clone();
        agents.retain(|a| a.name != name);
        agents::save(&self.state_dir, &agents)
            .map_err(|e| format!("Couldn't save agents. {}", kennel::text::io_words(&e)))?;
        self.agents = agents;
        Ok(())
    }

    // sets.json may have been edited by hand since kennel read it. A broken
    // edit is moved aside and the sets kennel last knew are written back;
    // the message says where the edit went. A file that could not be read
    // at all stays as it is.
    pub fn reload_sets(&mut self) -> Option<String> {
        match sets::load(&self.state_dir) {
            (file, None) => {
                self.sets = file.sets;
                None
            }
            (_, Some(trouble)) => {
                if !trouble.unread {
                    let file = sets::SetFile {
                        sets: self.sets.clone(),
                        ..sets::SetFile::default()
                    };
                    let _ = sets::save(&self.state_dir, &file);
                }
                Some(trouble.text)
            }
        }
    }

    // Like agents, every change starts from the file, so it never writes
    // over a hand edit or what a newer kennel added, and the sets in memory
    // only change once the file has.
    fn change_sets(
        &mut self,
        change: impl FnOnce(&mut Vec<Set>) -> Result<(), String>,
    ) -> Result<(), String> {
        if let Some(warning) = self.reload_sets() {
            return Err(warning);
        }
        let (mut file, _) = sets::load(&self.state_dir);
        change(&mut file.sets)?;
        sets::save(&self.state_dir, &file)
            .map_err(|e| format!("Couldn't save sets. {}", kennel::text::io_words(&e)))?;
        self.sets = file.sets;
        Ok(())
    }

    // "Save Tabs as a Set…": the folder's own tabs under `name`. Returns
    // the name as saved.
    pub fn save_set(&mut self, folder: &str, name: &str) -> Result<String, String> {
        let state = State {
            active: self.active,
            tabs: self.specs(),
            folders: self.folders.clone(),
            // Its workspace's variables come along with the folder's.
            workspaces: self.spaces.clone(),
            workspace: None,
            snoozes: Vec::new(),
        };
        let mut set = sets::from_folder(&state, folder, &self.home);
        if set.tabs.is_empty() {
            return Err("This folder has no tabs of its own to save".into());
        }
        let mut saved = String::new();
        self.change_sets(|list| {
            saved = sets::check_name(name, list, None)?;
            set.name = saved.clone();
            list.push(set);
            Ok(())
        })?;
        Ok(saved)
    }

    pub fn rename_set(&mut self, old: &str, name: &str) -> Result<String, String> {
        let mut saved = String::new();
        self.change_sets(|list| {
            saved = sets::check_name(name, list, Some(old))?;
            let set = list
                .iter_mut()
                .find(|s| s.name == old)
                .ok_or_else(|| format!("There is no set named {old} any more"))?;
            set.name = saved.clone();
            Ok(())
        })?;
        Ok(saved)
    }

    // The tabs a set opened stay: they are ordinary tabs by then.
    pub fn delete_set(&mut self, name: &str) -> Result<(), String> {
        self.change_sets(|list| {
            list.retain(|s| s.name != name);
            Ok(())
        })
    }

    // Opens `set` under `base`: one new sidebar folder named after it, with
    // its environment, holding a new tab for each of its tabs, none with a
    // session yet. A folder the set had that `base` lacks starts that tab
    // in `base` itself, so it can still start. Returns each new tab's id
    // with its task, in the set's order, for the caller to start them;
    // tabs.json gets nothing but the folder and the tabs.
    pub fn open_set(
        &mut self,
        set: &Set,
        base: &Path,
    ) -> Result<Vec<(u64, Option<String>)>, String> {
        let specs = sets::open(set, base)?;
        if specs.is_empty() {
            return Err(format!("The set {} has no tabs", set.name));
        }
        let mut folder = Folder::new(&set.name);
        folder.env = set.env.clone();
        folder.workspace = spaces::id_for(&self.spaces, self.space);
        let id = folder.id.clone();
        self.folders.push(folder);
        let mut opened = Vec::new();
        for (mut spec, tab) in specs.into_iter().zip(&set.tabs) {
            if !spec.cwd.is_dir() {
                spec.cwd = base.to_path_buf();
            }
            spec.folder = Some(id.clone());
            let index = self.insert(spec, None);
            opened.push((self.tabs[index].id, tab.task.clone()));
        }
        Ok(opened)
    }

    fn alloc_id(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id
    }

    // The tab you are on. A workspace with no tabs has none, though
    // `active` still names the tab of the one you came from.
    pub fn tab(&self) -> Option<&Tab> {
        self.tabs
            .get(self.active)
            .filter(|tab| spaces::space_of(&self.spaces, *tab) == self.space)
    }

    // `active`, while it is the tab you are on (see tab).
    pub fn active_here(&self) -> Option<usize> {
        self.tab().map(|_| self.active)
    }

    pub fn index_of(&self, id: u64) -> Option<usize> {
        self.tabs.iter().position(|t| t.id == id)
    }

    pub fn by_id(&self, id: u64) -> Option<&Tab> {
        self.tabs.iter().find(|t| t.id == id)
    }

    pub fn by_id_mut(&mut self, id: u64) -> Option<&mut Tab> {
        self.tabs.iter_mut().find(|t| t.id == id)
    }

    // Whether a tab other than `tab` runs the session `id`.
    fn held_elsewhere(&self, tab: u64, id: &str) -> bool {
        self.tabs
            .iter()
            .any(|t| t.id != tab && t.spec.session.as_deref() == Some(id))
    }

    // What keeps a tab on its own session instead of the one its /clear
    // went on in, for reading the transcript it writes (launch::claude_writes).
    pub fn hold(&self, tab: u64) -> Hold {
        Hold {
            from: self.by_id(tab).and_then(|t| t.held.clone()),
            others: self
                .tabs
                .iter()
                .filter(|t| t.id != tab)
                .filter_map(|t| t.spec.session.clone())
                .collect(),
        }
    }

    pub fn with_session(&self, id: &str) -> Option<usize> {
        self.tabs
            .iter()
            .position(|t| t.spec.session.as_deref() == Some(id))
    }

    // The tab a session opens in instead of a second copy: the one with its
    // id, or for claude the one that followed it through /clear to the
    // session it continued in, which opening it would resume too.
    pub fn tab_for(&self, session: &Session) -> Option<usize> {
        let roots = Roots {
            claude: session.config.clone(),
            ..Roots::new(&self.home, &[])
        };
        self.tab_following(session.provider, &session.id, &roots)
    }

    // The same for a session id read off the screen (a keyboard hint),
    // whose agent and account aren't known: a tab with the id, or a claude
    // tab that went on from it in any account the picker lists. A codex id
    // has no claude transcript, so it is only ever its own.
    pub fn tab_for_id(&self, id: &str) -> Option<usize> {
        self.with_session(id).or_else(|| {
            self.accounts()
                .iter()
                .find_map(|roots| self.tab_following(Provider::Claude, id, roots))
        })
    }

    fn tab_following(&self, provider: Provider, id: &str, roots: &Roots) -> Option<usize> {
        self.with_session(id).or_else(|| {
            if provider != Provider::Claude {
                return None;
            }
            let latest = launch::claude_latest(roots, id);
            (latest != id).then(|| self.with_session(&latest))?
        })
    }

    pub fn state_dir(&self) -> &Path {
        &self.state_dir
    }

    // Whether this run knows the tabs tabs.json names. Until it does, the
    // saved screens and mid-turn.json are left alone, as they belong to
    // those tabs (Workspace::new).
    pub fn tabs_loaded(&self) -> bool {
        self.tabs_loaded
    }

    // What the last run left mid-turn, taken only once the tabs it names
    // loaded, so a tabs.json put back by hand can still be offered them.
    pub fn take_mid_turn(&self) -> Vec<state::MidTurn> {
        if !self.tabs_loaded {
            return Vec::new();
        }
        state::take_mid_turn(&self.state_dir)
    }

    // Does nothing while tabs.json is unread: the warning at start said so.
    // Waits for the disk, so the window saves with save_soon instead.
    pub fn save(&self) -> io::Result<()> {
        if self.tabs_unread {
            return Ok(());
        }
        writes::now(&self.state_dir, state::FILE, &state::encode(&self.state())?)
    }

    // tabs.json, written off the window's thread (writes::soon). The
    // receiver hears how that write went, unless a newer save came first.
    pub fn save_soon(&self) -> Option<async_channel::Receiver<io::Result<()>>> {
        if self.tabs_unread {
            return None;
        }
        match state::encode(&self.state()) {
            Ok(text) => Some(writes::soon(&self.state_dir, state::FILE, text)),
            Err(err) => {
                let (told, heard) = async_channel::bounded(1);
                let _ = told.try_send(Err(err));
                Some(heard)
            }
        }
    }

    fn state(&self) -> State {
        let now = SystemTime::now();
        State {
            active: self.active,
            tabs: self.tabs.iter().map(|t| t.spec.clone()).collect(),
            folders: self.folders.clone(),
            workspaces: self.spaces.clone(),
            workspace: spaces::id_for(&self.spaces, self.space),
            snoozes: self
                .tabs
                .iter()
                .map(|t| self.nudges.kept(t.id, now))
                .collect(),
        }
    }

    pub fn folder(&self, id: &str) -> Option<&Folder> {
        self.folders.iter().find(|f| f.id == id)
    }

    fn folder_mut(&mut self, id: &str) -> Option<&mut Folder> {
        self.folders.iter_mut().find(|f| f.id == id)
    }

    pub fn folder_index(&self, id: &str) -> Option<usize> {
        self.folders.iter().position(|f| f.id == id)
    }

    // The place of the tab's group in the sidebar, top to bottom (see
    // folders::outline).
    pub fn group_of(&self, index: usize) -> usize {
        group(&self.folders, &self.tabs[index].spec)
    }

    // The group itself.
    pub fn group_at(&self, index: usize) -> Group {
        folders::group_of(&self.folders, &self.tabs[index].spec)
    }

    // The tabs that sit under the folder in the sidebar: a pinned tab keeps
    // its folder but sits above them all.
    pub fn in_folder(&self, id: &str) -> impl Iterator<Item = &Tab> {
        self.tabs
            .iter()
            .filter(move |t| t.spec.folder.as_deref() == Some(id) && !t.spec.pinned)
    }

    // The same, with the tabs of every folder inside it.
    pub fn in_tree(&self, id: &str) -> impl Iterator<Item = &Tab> {
        let top = self.folder_index(id);
        self.tabs.iter().filter(move |t| {
            !t.spec.pinned
                && t.spec
                    .folder
                    .as_deref()
                    .and_then(|f| self.folder_index(f))
                    .zip(top)
                    .is_some_and(|(f, top)| folders::within(&self.folders, f, top))
        })
    }

    // How many folders the folder at `index` sits in.
    pub fn depth(&self, index: usize) -> usize {
        folders::depth(&self.folders, index)
    }

    // How far a tab's row sits in: one step for each folder it is in.
    pub fn tab_depth(&self, index: usize) -> usize {
        match self.group_at(index) {
            Group::In(id) => self.folder_index(&id).map_or(0, |f| self.depth(f) + 1),
            _ => 0,
        }
    }

    // A collapsed folder hides its tabs, except those on screen: a tab you
    // are looking at always has a row. So does hiding sleeping tabs. Pinned
    // tabs always have one too, which is what pinning is for.
    // Another workspace's tabs have no row at all.
    pub fn hidden(&self, index: usize) -> bool {
        self.space_of(index) != self.space
            || index != self.active
                && !self.on_screen(index)
                && !self.tabs[index].spec.pinned
                && self.held_row != Some(self.tabs[index].id)
                && (self.folded(index) || self.hide_asleep && self.asleep(index))
    }

    // In a collapsed folder, or a folder inside one.
    fn folded(&self, index: usize) -> bool {
        self.tabs[index]
            .spec
            .folder
            .as_deref()
            .and_then(|id| self.folder_index(id))
            .is_some_and(|f| self.shut(f, true))
    }

    // Whether a collapsed folder holds the folder at `index`, or with `own`,
    // whether it is collapsed itself.
    pub fn shut(&self, index: usize, own: bool) -> bool {
        folders::ancestry(&self.folders, index)
            .into_iter()
            .skip(usize::from(!own))
            .any(|f| self.folders[f].collapsed)
    }

    // What hiding sleeping tabs takes out of the sidebar: tabs that sleep or
    // exited. A tab that failed to start says what to do about it, and one
    // that finished while you looked away is still news, so both stay.
    pub fn asleep(&self, index: usize) -> bool {
        let tab = &self.tabs[index];
        matches!(tab.status, Status::Sleeping | Status::Exited { .. }) && !tab.unseen
    }

    // How many rows hiding sleeping tabs takes away right now; tabs in a
    // folded folder are out of sight anyway and don't count.
    pub fn hidden_asleep(&self) -> usize {
        if !self.hide_asleep {
            return 0;
        }
        (0..self.tabs.len())
            .filter(|&i| self.space_of(i) == self.space && self.hidden(i) && !self.folded(i))
            .count()
    }

    // A folder with tabs, every one of them hidden for sleeping, the tabs
    // of the folders inside it too.
    pub fn folder_asleep(&self, id: &str) -> bool {
        let tree: Vec<u64> = self.in_tree(id).map(|t| t.id).collect();
        let mut tabs = (0..self.tabs.len())
            .filter(|&i| tree.contains(&self.tabs[i].id))
            .peekable();
        self.hide_asleep
            && tabs.peek().is_some()
            && tabs.all(|i| i != self.active && !self.on_screen(i) && self.asleep(i))
    }

    fn visible(&self) -> Vec<usize> {
        (0..self.tabs.len()).filter(|&i| !self.hidden(i)).collect()
    }

    // The nth tab with a row in the sidebar; ctrl+1 to ctrl+9 count these.
    pub fn nth_visible(&self, n: usize, last: bool) -> Option<usize> {
        let visible = self.visible();
        if last {
            visible.last().copied()
        } else {
            visible.get(n).copied()
        }
    }

    fn arrange(&mut self) {
        let order = spaces::arrange(&self.spaces, &self.folders, &mut self.tabs);
        self.active = spaces::moved(&order, self.active);
    }

    // The workspaces' changes that touch the tabs, the active one and the
    // layouts at once (kennel::spaces::World).
    fn world(&mut self) -> World<'_, Tab> {
        World {
            spaces: &mut self.spaces,
            current: &mut self.space,
            active: &mut self.active,
            tabs: &mut self.tabs,
            folders: &mut self.folders,
        }
    }

    // The id of the folder `open --folder NAME` asks for: the one with that
    // name, else one whose name differs only in case, else a new one, so a
    // script can name a folder before it exists. The first of two with the
    // same name, as the sidebar shows them.
    pub fn folder_named(&mut self, name: &str) -> String {
        match self.find_folder(name) {
            Some(id) => id.to_string(),
            None => self.new_folder(name.trim()),
        }
    }

    // The id of the folder folder_named would pick, without making one.
    pub fn find_folder(&self, name: &str) -> Option<&str> {
        let name = name.trim();
        let lower = name.to_lowercase();
        let found = (self.folders.iter().find(|f| f.name == name))
            .or_else(|| self.folders.iter().find(|f| f.name.to_lowercase() == lower));
        found.map(|folder| folder.id.as_str())
    }

    // "Move to a New Folder…": the tabs in a folder of their own, made at the
    // end of the folders as new_folder makes it. Its id.
    pub fn move_to_new_folder(&mut self, tabs: &[u64]) -> String {
        let folder = self.new_folder("New Folder");
        self.place_all(tabs, Some(folder.clone()), None);
        folder
    }

    // A new, empty folder at the end of the folders; returns its id.
    pub fn new_folder(&mut self, name: &str) -> String {
        let mut folder = Folder::new(name);
        folder.workspace = spaces::id_for(&self.spaces, self.space);
        let id = folder.id.clone();
        self.folders.push(folder);
        id
    }

    // An empty name keeps the old one: a folder always has a name.
    pub fn rename_folder(&mut self, id: &str, text: &str) {
        let text = kennel::text::shown_title(text);
        let text = text.trim();
        if let Some(folder) = self.folder_mut(id).filter(|_| !text.is_empty()) {
            folder.name = text.to_string();
        }
    }

    pub fn toggle_folder(&mut self, id: &str) {
        if let Some(folder) = self.folder_mut(id) {
            folder.collapsed = !folder.collapsed;
        }
    }

    // The folder goes and what was in it stays where it was: its tabs and
    // the folders inside it move into the folder holding it, or at the top
    // level take its place there. Returns how many tabs it showed, how many
    // pinned tabs, drawn above it, were in it too and lose its settings, and
    // how many folders were inside it.
    pub fn delete_folder(&mut self, id: &str) -> (usize, usize, usize) {
        self.scoped(|k| k.delete_folder_here(id))
    }

    // Where every folder and tab sits in the sidebar, to put a deleted
    // folder back (Act::Undelete).
    pub fn placing(&self) -> Placing {
        Placing {
            folders: self.folders.clone(),
            tabs: (self.tabs.iter())
                .map(|t| TabPlace {
                    id: t.id,
                    folder: t.spec.folder.clone(),
                    above: t.spec.above.clone(),
                    pinned: t.spec.pinned,
                    workspace: t.spec.workspace.clone(),
                })
                .collect(),
        }
    }

    // Puts the sidebar back as `before` had it, if it is still as the
    // delete left it (`after`): a folder or tab moved, added or closed
    // since would land somewhere else. Returns whether it went back.
    pub fn undelete_folder(&mut self, before: &Placing, after: &Placing) -> bool {
        if self.placing() != *after {
            return false;
        }
        self.folders = before.folders.clone();
        for tab in &mut self.tabs {
            if let Some(was) = before.tabs.iter().find(|p| p.id == tab.id) {
                tab.spec.folder = was.folder.clone();
                tab.spec.above = was.above.clone();
                tab.spec.pinned = was.pinned;
                tab.spec.workspace = was.workspace.clone();
            }
        }
        self.arrange();
        true
    }

    fn delete_folder_here(&mut self, id: &str) -> (usize, usize, usize) {
        let Some(index) = self.folder_index(id) else {
            return (0, 0, 0);
        };
        let up = folders::parent(&self.folders, index).map(|p| self.folders[p].id.clone());
        let inner: Vec<String> = (0..self.folders.len())
            .filter(|&f| folders::parent(&self.folders, f) == Some(index))
            .map(|f| self.folders[f].id.clone())
            .collect();
        let order = self.top_level();
        let (mut held, mut pinned) = (0, 0);
        let mut freed = Vec::new();
        for (i, tab) in self.tabs.iter_mut().enumerate() {
            if tab.spec.folder.as_deref() == Some(id) {
                tab.spec.folder = up.clone();
                match tab.spec.pinned {
                    true => pinned += 1,
                    false => {
                        held += 1;
                        freed.push(Top::Tab(i));
                    }
                }
            }
        }
        for folder in &mut self.folders {
            if inner.contains(&folder.id) {
                folder.parent = up.clone();
            }
        }
        if up.is_none() {
            // Its tabs, then the folders it held, take its place.
            let gone = Top::Folder(id.to_string());
            let order: Vec<Top> = order
                .into_iter()
                .flat_map(|top| match top == gone {
                    true => freed
                        .iter()
                        .cloned()
                        .chain(inner.iter().map(|f| Top::Folder(f.clone())))
                        .collect(),
                    false => vec![top],
                })
                .collect();
            folders::set_top(&mut self.tabs, &mut self.folders, &order, |t| &mut t.spec);
        }
        self.folders.remove(index);
        self.arrange();
        (held, pinned, inner.len())
    }

    // Moves a folder, with its tabs and the folders inside it, to `at`.
    // Returns whether anything changed.
    pub fn place_folder(&mut self, id: &str, at: &FolderAt) -> bool {
        self.scoped(|k| {
            let before = (k.folders.clone(), k.specs());
            folders::place_folder(&mut k.tabs, &mut k.folders, id, at, |t| &mut t.spec);
            k.arrange();
            (k.folders.clone(), k.specs()) != before
        })
    }

    // Whether place_folder would change anything, for drawing the drop
    // line only where a drop does something.
    pub fn would_place_folder(&self, id: &str, at: &FolderAt) -> bool {
        let (folders, specs) = self.here();
        let (mut after, mut moved) = (folders.clone(), specs.clone());
        folders::place_folder(&mut moved, &mut after, id, at, |t| t);
        folders::arrange(&mut moved, &after, 0, |t| t);
        (after, moved) != (folders, specs)
    }

    // The top level below the pinned tabs of the workspace on screen, in
    // order, its tabs by their index in the whole list.
    pub fn top_level(&self) -> Vec<Top> {
        let (folders, _) = self.here();
        let of: Vec<Group> = (0..self.tabs.len())
            .map(|i| match self.space_of(i) == self.space {
                true => self.group_at(i),
                // Never at the top level: pinned tabs are above it.
                false => Group::Pinned,
            })
            .collect();
        folders::top_of(&of, &folders)
    }

    // The folders of the workspace on screen, and its tabs' specs, in
    // order: the folder functions work on one workspace at a time.
    fn here(&self) -> (Vec<Folder>, Vec<TabSpec>) {
        let folders = (0..self.folders.len())
            .filter(|&f| spaces::folder_space(&self.spaces, &self.folders, f) == self.space)
            .map(|f| self.folders[f].clone())
            .collect();
        let specs = (0..self.tabs.len())
            .filter(|&i| self.space_of(i) == self.space)
            .map(|i| self.tabs[i].spec.clone())
            .collect();
        (folders, specs)
    }

    // Runs `change` on the workspace on screen alone: its tabs and
    // folders stand for all of them while it runs, so a tab moving at
    // the edge of a folder, or a folder moving at the top level, never
    // lands among another workspace's. Afterwards everything is put
    // back together, the top folders made or moved still in this one.
    fn scoped<R>(&mut self, change: impl FnOnce(&mut Kennel) -> R) -> R {
        if self.spaces.len() <= 1 {
            return change(self);
        }
        let space = self.space;
        let active = self.tabs.get(self.active).map(|t| t.id);
        let mine: Vec<bool> = (0..self.folders.len())
            .map(|f| spaces::folder_space(&self.spaces, &self.folders, f) == space)
            .collect();
        let (mut folders, mut others_f) = (Vec::new(), Vec::new());
        for (folder, mine) in std::mem::take(&mut self.folders).into_iter().zip(mine) {
            if mine {
                folders.push(folder);
            } else {
                others_f.push(folder);
            }
        }
        let (mut tabs, mut others) = (Vec::new(), Vec::new());
        for tab in std::mem::take(&mut self.tabs) {
            if spaces::space_of(&self.spaces, &tab) == space {
                tabs.push(tab);
            } else {
                others.push(tab);
            }
        }
        self.tabs = tabs;
        self.folders = folders;
        self.active = active
            .and_then(|id| self.index_of(id))
            .unwrap_or(usize::MAX);
        let done = change(self);
        let id = spaces::id_for(&self.spaces, space);
        for f in 0..self.folders.len() {
            let top = folders::parent(&self.folders, f).is_none();
            self.folders[f].workspace = top.then(|| id.clone()).flatten();
        }
        // Whichever tab `change` left active, else the one before.
        let active = self.tabs.get(self.active).map(|t| t.id).or(active);
        others_f.append(&mut self.folders);
        self.folders = others_f;
        others.append(&mut self.tabs);
        self.tabs = others;
        self.active = active.and_then(|id| self.index_of(id)).unwrap_or(0);
        self.arrange();
        done
    }

    // Where one place up or down takes the folder: past the next thing at
    // the top level, a tab or a folder, or past the next folder in the
    // folder holding it. None at the end.
    pub fn folder_step(&self, id: &str, down: bool) -> Option<FolderAt> {
        let index = self.folder_index(id)?;
        match folders::parent(&self.folders, index) {
            None => {
                let mut order = self.top_level();
                let at = order
                    .iter()
                    .position(|t| *t == Top::Folder(id.to_string()))?;
                order.remove(at);
                let to = if down { at + 1 } else { at.checked_sub(1)? };
                (to <= order.len()).then_some(FolderAt::Top(to))
            }
            Some(up) => {
                let siblings: Vec<usize> = (0..self.folders.len())
                    .filter(|&f| folders::parent(&self.folders, f) == Some(up))
                    .collect();
                let at = siblings.iter().position(|&f| f == index)?;
                if down {
                    siblings.get(at + 1)?;
                    Some(match siblings.get(at + 2) {
                        Some(&after) => FolderAt::Before(self.folders[after].id.clone()),
                        None => FolderAt::Into(self.folders[up].id.clone()),
                    })
                } else {
                    let before = siblings[at.checked_sub(1)?];
                    Some(FolderAt::Before(self.folders[before].id.clone()))
                }
            }
        }
    }

    // Out of the folder holding it, right under that folder.
    pub fn folder_out(&self, id: &str) -> Option<FolderAt> {
        let index = self.folder_index(id)?;
        let up = folders::parent(&self.folders, index)?;
        let up_id = self.folders[up].id.clone();
        match folders::parent(&self.folders, up) {
            None => {
                let order = self.top_level();
                let up = Top::Folder(up_id);
                let at = order.iter().position(|t| *t == up)?;
                Some(FolderAt::Top(at + 1))
            }
            Some(outer) => {
                let after = (up + 1..self.folders.len())
                    .find(|&f| folders::parent(&self.folders, f) == Some(outer));
                Some(match after {
                    Some(f) => FolderAt::Before(self.folders[f].id.clone()),
                    None => FolderAt::Into(self.folders[outer].id.clone()),
                })
            }
        }
    }

    fn specs(&self) -> Vec<TabSpec> {
        self.tabs.iter().map(|t| t.spec.clone()).collect()
    }

    // The workspace on screen's tabs, where each sits in the sidebar.
    fn order(&self) -> Vec<Spot> {
        self.tabs
            .iter()
            .filter(|t| spaces::space_of(&self.spaces, *t) == self.space)
            .map(|t| Spot {
                id: t.id,
                folder: t.spec.folder.clone(),
                pinned: t.spec.pinned,
                above: t.spec.above.clone(),
            })
            .collect()
    }

    // Puts a tab in `group`, right before the tab `before` when that one is
    // in the same group, else at the group's end. A pinned tab put
    // elsewhere is pinned no more. Returns whether anything changed.
    pub fn place(&mut self, id: u64, group: impl Into<Group>, before: Option<u64>) -> bool {
        self.put(id, group.into(), before)
    }

    // Pins a tab, right before the pinned tab `before`, else after the
    // pinned tabs. It keeps its folder, for its environment and for coming
    // back to it when unpinned.
    pub fn pin(&mut self, id: u64, before: Option<u64>) -> bool {
        let Some(index) = self.index_of(id) else {
            return false;
        };
        if !self.tabs[index].spec.pinned {
            let mine = self.group_of(index);
            let next = (self.tabs.get(index + 1))
                .filter(|_| self.group_of(index + 1) == mine)
                .map(|t| t.id);
            self.tabs[index].unpin_before = next;
        }
        self.put(id, Group::Pinned, before)
    }

    // Several tabs at once, as one drag of a selection moves them: each in
    // turn lands right before `before`, or at the group's end, so they
    // keep the order of `ids`. Asked first, since moves in between can add
    // up to no move at all.
    pub fn place_all(&mut self, ids: &[u64], group: impl Into<Group>, before: Option<u64>) -> bool {
        let group = group.into();
        if !self.would_place_all(ids, group.clone(), before) {
            return false;
        }
        for &id in ids {
            self.place(id, group.clone(), before);
        }
        true
    }

    // Whether place_all would change anything, for drawing the drop line
    // only where a drop does something. Tabs gone since are left out, as
    // place leaves them.
    pub fn would_place_all(
        &self,
        ids: &[u64],
        group: impl Into<Group>,
        before: Option<u64>,
    ) -> bool {
        let group = group.into();
        let order = self.order();
        let (folders, _) = self.here();
        let known = ids.iter().filter(|&&id| self.by_id(id).is_some());
        let after = known.fold(order.clone(), |order, &id| {
            placed(&order, &folders, id, &group, before)
        });
        after != order
    }

    pub fn pin_all(&mut self, ids: &[u64], before: Option<u64>) -> bool {
        if !self.would_pin_all(ids, before) {
            return false;
        }
        for &id in ids {
            self.pin(id, before);
        }
        true
    }

    pub fn would_pin_all(&self, ids: &[u64], before: Option<u64>) -> bool {
        self.would_place_all(ids, Group::Pinned, before)
    }

    // Back to its folder, where it was if this run pinned it, else at the
    // folder's end, or among the tabs in no folder.
    pub fn unpin(&mut self, id: u64) -> bool {
        let Some(tab) = self.by_id(id).filter(|t| t.spec.pinned) else {
            return false;
        };
        let mut unpinned = tab.spec.clone();
        unpinned.pinned = false;
        let group = folders::group_of(&self.folders, &unpinned);
        self.put(id, group, tab.unpin_before)
    }

    fn put(&mut self, id: u64, group: Group, before: Option<u64>) -> bool {
        self.scoped(|k| k.put_here(id, group, before))
    }

    fn put_here(&mut self, id: u64, group: Group, before: Option<u64>) -> bool {
        let order = self.order();
        let placed = placed(&order, &self.folders, id, &group, before);
        if placed == order {
            return false;
        }
        let active = self.tab().map(|t| t.id);
        let mut old: Vec<Option<Tab>> = self.tabs.drain(..).map(Some).collect();
        for spot in placed {
            let Some(mut tab) = old.iter_mut().find_map(|t| t.take_if(|t| t.id == spot.id)) else {
                continue;
            };
            tab.spec.folder = spot.folder;
            tab.spec.pinned = spot.pinned;
            tab.spec.above = spot.above;
            self.tabs.push(tab);
        }
        self.active = active.and_then(|a| self.index_of(a)).unwrap_or(0);
        true
    }

    // An empty note clears it.
    pub fn set_note(&mut self, id: u64, text: &str) {
        if let Some(tab) = self.by_id_mut(id) {
            tab.spec.note = tidy_note(text);
        }
    }

    // Whether the active tab can move that way, into the next group at the
    // edge of its own (see folders::step). Pinned tabs move among
    // themselves, and nothing moves into them.
    // Within the tab's own workspace, as move_tab moves it.
    pub fn can_move(&self, index: usize, down: bool) -> bool {
        let (folders, specs) = self.here();
        let Some(index) = (0..self.tabs.len())
            .filter(|&i| self.space_of(i) == self.space)
            .position(|i| i == index)
        else {
            return false;
        };
        let group_of = |i: usize| folders::group(&folders, &specs[i]);
        let group = group_of(index);
        let neighbor = if down {
            Some(index + 1).filter(|&i| i < specs.len())
        } else {
            index.checked_sub(1)
        };
        if neighbor.is_some_and(|n| group_of(n) == group) {
            return true;
        }
        group != 0
            && if down {
                group + 1 < folders::groups(&folders).len()
            } else {
                group > 1
            }
    }

    // Returns whether the active tab changed. A tab of another workspace
    // brings that one on screen, unzoomed as switch_workspace leaves it.
    pub fn focus(&mut self, index: usize) -> bool {
        if index >= self.tabs.len() || self.active_here() == Some(index) {
            return false;
        }
        self.left_active();
        if self.space_of(index) != self.space {
            self.zoomed = false;
        }
        // Into its workspace and pane, or the focused pane (spaces::World::show).
        self.world().show(index);
        self.active = index;
        self.tabs[index].unseen = false;
        self.nudges.opened(self.tabs[index].id);
        true
    }

    // The tab you just left starts its idle time now, not from whenever it
    // last printed while you were reading it.
    fn left_active(&mut self) {
        if let Some(tab) = self.tabs.get_mut(self.active) {
            tab.quiet_since = Instant::now();
            tab.left = Some(tab.quiet_since);
        }
    }

    // The tab `step` rows away from the active one, wrapping at the ends.
    // Tabs hidden in a collapsed folder are skipped.
    pub fn neighbor(&self, step: isize) -> Option<usize> {
        let visible = self.visible();
        let at = visible.iter().position(|&i| i == self.active)?;
        let n = visible.len() as isize;
        (n > 1).then(|| visible[(at as isize + step).rem_euclid(n) as usize])
    }

    // One place up or down; at the edge of a folder the tab steps out of it,
    // or into the next one.
    pub fn move_tab(&mut self, step: isize) -> bool {
        self.scoped(|k| k.move_tab_here(step))
    }

    // The tab `id` one place up or down, as move_tab moves the active one:
    // the tab menu's "Move Up" and "Move Down". The active tab stays so.
    pub fn step_tab(&mut self, id: u64, step: isize) -> bool {
        let Some(index) = self.index_of(id) else {
            return false;
        };
        let active = self.tab().map(|t| t.id);
        self.active = index;
        let moved = self.move_tab(step);
        if let Some(active) = active.and_then(|a| self.index_of(a)) {
            self.active = active;
        }
        moved
    }

    fn move_tab_here(&mut self, step: isize) -> bool {
        if self.tab().is_none() {
            return false;
        }
        // Swapping past a tab that has no row (asleep and hidden, or in a
        // folded folder) changes nothing you can see, so keep going until
        // the tab passes one that shows, or changes folder.
        let mut moved = false;
        loop {
            let from = self.active;
            let Some(to) = folders::step(&mut self.tabs, &self.folders, from, step > 0, |t| {
                &mut t.spec
            }) else {
                break;
            };
            self.active = to;
            moved = true;
            if to == from || !self.hidden(from) {
                break;
            }
        }
        moved
    }

    // New tabs become active. One in the active tab's folder goes right
    // after it, one in another folder at that folder's end. One in no
    // folder made while a tab in no folder is active joins it, wherever it
    // sits. A session that gets a tab, by whatever route, leaves the
    // recently closed list, so ctrl+shift+t never lands on it; the caller
    // saves that list.
    pub fn insert(&mut self, mut spec: TabSpec, title: Option<String>) -> usize {
        if let Some(id) = spec.session.as_deref() {
            self.closed.retain(|c| c.tab.session.as_deref() != Some(id));
        }
        let space = self.space_for(&spec);
        if space != self.space {
            self.world().switch(space);
            self.zoomed = false;
        }
        spec.workspace = spaces::id_for(&self.spaces, space);
        spec.pane = None;
        // A session on an account no workspace or folder here gives (one
        // added by name, or one its place gave before it changed) opens on
        // that account by the tab's own pick, so it resumes there instead
        // of stopping at launch (Kennel::moved).
        if spec.chosen_account.is_none()
            && spec.session.is_some()
            && let Some(dir) = spec.account.clone().filter(|d| d.is_absolute())
        {
            spec.chosen_account = self.pick_for(&spec, Some(dir));
        }
        if let Some(Group::Loose(above)) = self.tab().map(|_| self.group_at(self.active))
            && spec.folder.is_none()
            && !spec.pinned
        {
            spec.above = above;
        }
        let id = self.alloc_id();
        let mine = group(&self.folders, &spec);
        // A tab made for a new session; one reopened or opened on a session
        // had its turns before.
        let fresh = spec.session.is_none();
        let mut tab = Tab::new(id, spec);
        tab.title = title;
        tab.fresh = fresh;
        self.left_active();
        let index = match self.tab() {
            None => 0,
            Some(_) if self.group_of(self.active) == mine => self.active + 1,
            Some(_) => (0..self.tabs.len())
                .filter(|&i| self.group_of(i) <= mine)
                .count(),
        };
        self.tabs.insert(index, tab);
        self.active = index;
        // Counted over every workspace's tabs, the place can be among
        // another's.
        if self.spaces.len() > 1 {
            self.arrange();
        }
        self.active
    }

    // The workspace a new tab opens in: the one on screen, unless its
    // folder is in another. The folder can give it its account, so it goes
    // with the folder, and insert brings that workspace on screen.
    // A tab in no folder that names a workspace still there (place_for)
    // goes to that one.
    fn space_for(&self, spec: &TabSpec) -> usize {
        if let Some(f) = (spec.folder.as_deref()).and_then(|id| self.folder_index(id)) {
            return spaces::folder_space(&self.spaces, &self.folders, f);
        }
        (spec.workspace.as_deref())
            .and_then(|id| self.spaces.iter().position(|s| s.id == id))
            .unwrap_or(self.space)
    }

    // Sessions picked up after a restart, as sleeping tabs added out of
    // sight. Each goes where insert puts it, with its account's folder, and
    // the workspace, the panes and the tab you are on stay as they were: one
    // whose folder is in another workspace leaves you where you were, and
    // the next with no folder lands here too. Returns the new tabs' ids.
    pub fn bring_back(&mut self, sessions: &[Session]) -> Vec<u64> {
        let home = self.space;
        let was = self.tab().map(|t| t.id);
        let mut added = Vec::new();
        for session in sessions {
            if self.with_session(&session.id).is_some() {
                continue;
            }
            let opening = self.place_for(session, None);
            let spec = TabSpec {
                chosen_account: None,
                resume: None,
                name: None,
                cwd: session.cwd.clone(),
                provider: session.provider,
                session: Some(session.id.clone()),
                folder: opening.folder,
                above: None,
                agent: None,
                note: None,
                pinned: false,
                screen: None,
                brake: None,
                forked_from: None,
                not_run: None,
                workspace: opening.workspace,
                pane: None,
                account: Some(session.config.clone()),
            };
            // Over there first, so the tab its focused pane shows is known
            // and goes back in that pane after insert puts the new one in it.
            let space = self.space_for(&spec);
            self.world().switch(space);
            let there = self.tab().map(|t| t.id);
            let index = self.insert(spec, Some(session.title.clone()));
            added.push(self.tabs[index].id);
            if let Some(i) = there.and_then(|id| self.index_of(id)) {
                self.world().show(i);
            }
            self.world().switch(home);
        }
        if let Some(i) = was.and_then(|id| self.index_of(id)) {
            self.world().show(i);
        }
        added
    }

    // Out of its pane first, which closes up (spaces::World::unshow).
    pub fn remove(&mut self, id: u64) -> Option<Tab> {
        let index = self.index_of(id)?;
        let tab = self.world().remove(index);
        self.nudges.forget(id);
        Some(tab)
    }

    // Remembers a tab that was just closed, so ctrl+shift+t or the picker
    // can bring it back as it was.
    pub fn remember_closed(&mut self, tab: &Tab) -> io::Result<()> {
        let mut spec = tab.spec.clone();
        // Its saved screen goes with the tab: reopening starts it again
        // at once, so the screen would never show.
        spec.screen = None;
        // So does what it would have resumed: closing the tab ends that
        // (OSC 7577), and a reopened tab starts as a plain shell.
        spec.resume = None;
        // Reopening brings it back to its workspace, named outright since
        // the first one may be another by then, and into the focused pane.
        // With only Main there is nothing to name, and closed.json reads as
        // it always has.
        let space = spaces::space_of(&self.spaces, tab);
        spec.workspace = (self.spaces.len() > 1)
            .then(|| self.spaces.get(space).map(|s| s.id.clone()))
            .flatten();
        spec.pane = None;
        let entry = Closed::new(spec, tab.title.clone());
        closed::remember(&mut self.closed, entry);
        self.save_closed()
    }

    // desktop.json, written off the window's thread (prefs::save_soon). One
    // kennel could not read is never saved over: the warning at start said so.
    pub fn save_prefs(&self, prefs: &Prefs) {
        if self.prefs_unread {
            return;
        }
        prefs::save_soon(&self.state_dir, prefs);
    }

    pub fn save_closed(&self) -> io::Result<()> {
        if self.closed_unread {
            return Ok(());
        }
        closed::save(&self.state_dir, &self.closed)
    }

    // Takes the closed tab at `at` off the list and puts it back among the
    // tabs, active, without starting it. One whose session has a tab again
    // by now is only switched to: two programs on one session would both
    // write its transcript. A folder deleted since leaves it in no folder.
    pub fn reopen(&mut self, at: usize) -> Option<Reopened> {
        if at >= self.closed.len() {
            return None;
        }
        let Closed { mut tab, title, .. } = self.closed.remove(at);
        let roots = self.roots(Place::of(&tab)).at(&tab.cwd);
        let open = tab
            .session
            .as_deref()
            .and_then(|id| self.tab_following(tab.provider, id, &roots));
        if let Some(index) = open {
            return Some(Reopened::Shown(index));
        }
        if tab
            .folder
            .as_deref()
            .is_some_and(|id| self.folder(id).is_none())
        {
            tab.folder = None;
        }
        // Back to its workspace if it is still there, else this one.
        let mut space = (tab.workspace.as_deref())
            .and_then(|id| self.spaces.iter().position(|s| s.id == id))
            .unwrap_or(self.space);
        // Its session is on another account than its place gives it now
        // (the workspace or folder changed account since it closed): it
        // goes where that account is, so it resumes it.
        let agent =
            matches!(tab.provider, Provider::Claude | Provider::Codex) && tab.agent.is_none();
        let place = Place {
            folder: tab.folder.as_deref(),
            space: self.spaces.get(space).map(|s| s.id.as_str()),
            chosen: Place::of(&tab).chosen,
        };
        let at = self.roots(place).at(&tab.cwd);
        // The account it last ran on is looked at too, which nothing may
        // point to any more.
        let last = (tab.account.clone()).map(|dir| match tab.provider {
            Provider::Codex => Roots {
                codex: dir,
                ..at.clone()
            },
            _ => Roots {
                claude: dir,
                ..at.clone()
            },
        });
        if let (true, Some(id)) = (agent, tab.session.clone())
            && !has_session(&self.rollouts, &at, tab.provider, &id)
            && let Some(dir) = (self.accounts().into_iter())
                .map(|r| r.at(&tab.cwd))
                .chain(last)
                .find(|r| has_session(&self.rollouts, r, tab.provider, &id))
                .and_then(|r| r.dir(tab.provider).map(Path::to_path_buf))
        {
            let opening = self.place_for_dir(tab.provider, &dir, tab.folder.clone());
            space = (opening.workspace.as_deref())
                .and_then(|id| self.spaces.iter().position(|s| s.id == id))
                .unwrap_or(space);
            tab.folder = opening.folder;
            // Where no place gives that account, insert has the tab pick
            // it, in place of a pick that doesn't have the session.
            tab.account = Some(dir);
            tab.chosen_account = None;
        }
        tab.workspace = self.spaces.get(space).map(|s| s.id.clone());
        self.world().switch(space);
        Some(Reopened::Added(self.insert(tab, title)))
    }

    // The tabs alt+u visits, in order: those waiting on you, then those
    // that finished while you were on another tab, each oldest first.
    // Snoozed tabs are passed by.
    pub fn needing_you(&self) -> Vec<usize> {
        let tabs = &self.tabs;
        let now = SystemTime::now();
        let loud = |i: usize| self.nudges.snoozed(tabs[i].id, now).is_none();
        let mut waiting: Vec<usize> = (0..tabs.len())
            .filter(|&i| tabs[i].activity == Activity::Blocked && loud(i))
            .collect();
        let mut finished: Vec<usize> = (0..tabs.len())
            .filter(|&i| tabs[i].unseen && tabs[i].activity == Activity::Idle && loud(i))
            .collect();
        // A stable sort, so ties keep the sidebar's order.
        waiting.sort_by_key(|&i| tabs[i].changed);
        finished.sort_by_key(|&i| tabs[i].changed);
        waiting.extend(finished);
        waiting
    }

    // Where alt+u goes: the tab after the active one in that order, or the
    // first when the active tab needs nothing. Going round like this visits
    // every one, not only the two oldest. None when no other tab needs you.
    pub fn next_needing_you(&self) -> Option<usize> {
        let needing = self.needing_you();
        let next = match needing.iter().position(|&i| i == self.active) {
            Some(at) => needing[(at + 1) % needing.len()],
            None => *needing.first()?,
        };
        (next != self.active).then_some(next)
    }

    // Tells the reminders which tabs wait on you now, and since when
    // (attention::Nudges). Called whenever a tab's activity may have
    // changed (ui/snooze.rs).
    pub fn note_waits(&mut self) {
        let (now, wall_now) = (Instant::now(), SystemTime::now());
        for tab in &self.tabs {
            let start = attention::wall_of(tab.changed, now, wall_now);
            match tab.activity {
                Activity::Blocked => self.nudges.waiting(tab.id, tab.changed, start),
                _ => self.nudges.clear(tab.id),
            }
        }
    }

    // An empty name clears the kennel name so the session's own title shows.
    pub fn rename(&mut self, id: u64, text: &str) {
        let Some(tab) = self.by_id_mut(id) else {
            return;
        };
        // A pasted name loses what wouldn't draw, as a session's title does.
        let text = kennel::text::shown_title(text);
        let text = text.trim();
        if tab.spec.name.is_none() && text == tab.name() {
            return;
        }
        tab.spec.name = (!text.is_empty()).then(|| text.to_string());
    }

    // What starting the tab runs (start in ui/tabs.rs), with `fresh` and
    // `task` as asked for. A new session that never ran starts new again
    // with its own task (Tab::starts_new), which undo::begin keeps in
    // tabs.json while the tab waits for its copy. None when the tab can't
    // start, as `launch`.
    pub fn starting(
        &mut self,
        index: usize,
        fresh: bool,
        task: Option<String>,
    ) -> Option<Starting> {
        let tab = self.tabs.get(index)?;
        let (fresh, task) = tab.starts_new(fresh, task);
        // Read before `launch`, which may give the tab a session.
        let lost = !fresh && tab.spec.agent.is_none() && !tab.resumable();
        let launch = self.launch(index, fresh)?;
        Some(Starting {
            launch,
            fresh,
            task,
            lost,
        })
    }

    // Works out the command that starts or resumes the tab. A folder that is
    // gone fails the tab instead, with a message that says what to do, and
    // so does a claude or codex session under another account than its
    // place gives it now (Kennel::moved).
    pub fn launch(&mut self, index: usize, fresh: bool) -> Option<Launch> {
        let home = self.home.clone();
        let vars = self.vars(Place::of(&self.tabs.get(index)?.spec));
        // Where its rollout is isn't known yet: it waits asleep for the walk
        // (rollout_to_find) rather than start blank or fail.
        let moved = match fresh {
            true => None,
            false => self.moved_known(index).ok()?,
        };
        if let Some(id) = self.tabs.get(index).and_then(|t| t.spec.session.clone()) {
            self.rollouts.forget(&id);
        }
        let failed = moved.as_ref().map(|m| self.moved_text(index, m));
        let tab = self.tabs.get_mut(index).filter(|t| !t.awake())?;
        let cwd = tab.spec.cwd.clone();
        if !cwd.is_dir() {
            tab.status = Status::Failed(folder_gone_text(&cwd, &home));
            return None;
        }
        // Waking it here would start a blank session under this account,
        // under the same id for claude, and strand the conversation.
        if let (Some(moved), Some(text)) = (moved, failed) {
            tab.status = Status::Failed(text);
            tab.moved = Some(moved);
            return None;
        }
        // A fork whose own transcript is there, or a new session in its
        // tab, is no longer a fork: it resumes like any other tab.
        let roots = Roots::new(&home, &vars).at(&cwd);
        if tab.spec.agent.is_none() {
            tab.spec.account = roots.dir(tab.spec.provider).map(Path::to_path_buf);
        }
        if fresh || launch::fork_pending(&tab.spec, &roots).is_none() {
            tab.spec.forked_from = None;
        }
        let id = tab.id;
        let asked = tab.spec.session.clone();
        let claude = tab.spec.provider == Provider::Claude && tab.spec.agent.is_none();
        match launch::for_tab(&tab.spec, &self.agents, &vars, &home, fresh) {
            Ok((mut launch, mut session)) => {
                // A session opened from "Earlier sessions" resumes as itself,
                // not as the one its /clear went on in, which another tab
                // runs or ran when it was opened (open_earlier). Following
                // it there would put two claude on one transcript, so the
                // tab stays held back until you use it (launch::Hold).
                let hold = self.hold(id);
                let mut held = None;
                if let (true, false, Some(asked), Some(latest)) =
                    (claude, fresh, asked.as_ref(), session.as_ref())
                    && asked != latest
                    && launch::claude_writes(&roots, asked, &hold) == *asked
                {
                    launch::hold_back(&mut launch, latest, asked);
                    held = launch::claude_next(&roots, asked);
                    session = Some(asked.clone());
                }
                let tab = self.by_id(id)?;
                let (provider, custom) = (tab.spec.provider, tab.spec.agent.is_some());
                let dir = roots.dir(provider).filter(|_| !custom);
                let account = dir.map(|dir| Started {
                    name: self.labels().label(provider, dir, None).map(|l| l.name),
                    roots: roots.clone(),
                });
                let tab = self.by_id_mut(id)?;
                tab.spec.session = session;
                tab.held = held;
                tab.account = account;
                Some(launch)
            }
            Err(message) => {
                tab.status = Status::Failed(message);
                None
            }
        }
    }

    // set_activity_as with kennel's window in front and nothing said about
    // how the turn ended. Only the KENNEL_DEMO steps and tests ask for it.
    #[cfg(any(test, debug_assertions))]
    pub fn set_activity(&mut self, id: u64, activity: Activity) -> Option<News> {
        self.set_activity_as(id, activity, true, None)
    }

    // An agent that finishes while you aren't looking at it, in another tab
    // or with kennel's window behind another app (`focused` false), leaves
    // it marked, like an unread message, until you look. `ended` is how
    // the program said its turn ended: esc ends it with nothing to tell,
    // and an error waits on you. Returns what the change is worth a
    // notification for, if anything.
    pub fn set_activity_as(
        &mut self,
        id: u64,
        activity: Activity,
        focused: bool,
        ended: Option<Ended>,
    ) -> Option<News> {
        // A tab in another pane you can see finished where you saw it.
        let index = self.index_of(id)?;
        let looking = focused && self.in_sight(index);
        let tab = &mut self.tabs[index];
        let news = match (tab.activity, activity) {
            // A turn you stopped with esc stays quiet even when a background
            // agent kept the tab working and finishes later: you were there
            // to stop it, and background agents never alert on their own.
            (Activity::Working, Activity::Idle) => match ended {
                Some(Ended::Stopped) => None,
                Some(Ended::Error) => Some(News::Failed),
                Some(Ended::Done) | None => Some(News::Finished),
            },
            (Activity::Idle | Activity::Working, Activity::Blocked) => Some(News::Waiting),
            _ => None,
        };
        if matches!(news, Some(News::Finished | News::Failed)) && !looking {
            tab.unseen = true;
        }
        if tab.activity == Activity::Working && activity != Activity::Working {
            tab.turns += 1;
        }
        if tab.activity != activity {
            tab.quiet_since = Instant::now();
            tab.changed = tab.quiet_since;
            // What it asked was answered, or never will be now.
            tab.asked = None;
        }
        // At work again, by itself, by kennel's continue or by yours.
        if activity == Activity::Working {
            tab.cut_off = None;
        }
        tab.activity = activity;
        news
    }

    // What the transcript says a tab asks, read since it started waiting
    // at `since` (ui/turns.rs). Kept, and true, only while it still waits
    // on that question: answered or asking again by now, what was read is
    // about a question that is gone, and nothing is said about it.
    pub fn heard_asked(&mut self, id: u64, since: Instant, asked: Option<Asked>) -> bool {
        let Some(tab) = self.by_id_mut(id) else {
            return false;
        };
        if tab.activity != Activity::Blocked || tab.changed != since {
            return false;
        }
        tab.asked = asked;
        true
    }

    // The program's own turn stopped waiting on you while a background
    // agent of it still does, so the tab stays blocked but what it asked
    // was answered (ui/tabs.rs, on TerminalEvent::Asks).
    pub fn stopped_asking(&mut self, id: u64) {
        if let Some(tab) = self.by_id_mut(id) {
            tab.asked = None;
        }
    }

    // A codex tab with no session yet looks for it once codex is at work,
    // which is when it has written one (see Discovery). One that has its
    // session looks once whether its codex went on in another (recheck).
    // Returns whether it does, so the caller schedules the look.
    pub fn look_again(&mut self, id: u64, now: Instant) -> bool {
        let Some(tab) = self
            .by_id_mut(id)
            .filter(|t| t.activity == Activity::Working)
        else {
            return false;
        };
        // The look reads its codex's open files, so it needs a program to
        // read them from, which only a running tab has.
        let follows = tab.spec.provider == Provider::Codex
            && tab.spec.session.is_some()
            && tab.pid.is_some()
            && tab.recheck.is_none();
        match &mut tab.discovery {
            Some(d) if !d.looking() => {
                (d.until, d.next) = (now + DISCOVER_FOR, now + DISCOVER_EVERY);
                true
            }
            None if follows => {
                tab.recheck = Some(now + DISCOVER_EVERY);
                true
            }
            _ => false,
        }
    }

    pub fn exited(&mut self, id: u64, code: u32, last_lines: Vec<String>) {
        if let Some(tab) = self.by_id_mut(id) {
            tab.stop();
            tab.status = Status::Exited { code, last_lines };
        }
    }

    // A tab waiting for undo's copy counts: its agent is about to run.
    pub fn running_count(&self) -> usize {
        self.tabs.iter().filter(|t| t.awake()).count()
    }

    pub fn stop_all(&mut self) {
        for tab in &mut self.tabs {
            tab.stop();
        }
    }

    // A session you renamed in kennel shows your name in the picker too.
    pub fn label<'a>(&'a self, session: &'a Session) -> &'a str {
        self.with_session(&session.id)
            .and_then(|i| self.tabs[i].spec.name.as_deref())
            .unwrap_or(&session.title)
    }

    // Whether a session can be forked now. One another terminal is
    // probably still writing asks first, as opening it would; one whose
    // own tab is in kennel doesn't, since only the original is read.
    pub fn fork_check(&self, session: &Session) -> ForkCheck {
        if session.provider != Provider::Claude || !launch::is_session_id(&session.id) {
            return ForkCheck::Refuse("Only claude sessions can be forked".into());
        }
        if !session.cwd.is_dir() {
            let folder = tilde(&session.cwd, &self.home);
            return ForkCheck::Refuse(format!("{folder} isn't there any more"));
        }
        if self.tab_for(session).is_none() && session.is_live() {
            return ForkCheck::Ask;
        }
        ForkCheck::Go
    }

    // A claude session forked into a new tab, which becomes active: a copy
    // of the conversation so far that goes its own way. Its id is picked
    // here and the original is kept in tabs.json until the fork has a
    // transcript, so the tab resumes the fork and never the original, and
    // never an empty session (launch::fork_pending). It goes where opening
    // the session would put it, so it runs with the same account.
    pub fn fork(&mut self, session: &Session, wanted: Option<String>) -> usize {
        let opening = self.place_for(session, wanted);
        let spec = TabSpec {
            chosen_account: None,
            resume: None,
            name: None,
            cwd: session.cwd.clone(),
            provider: Provider::Claude,
            session: Some(launch::fork_id()),
            folder: opening.folder,
            above: None,
            agent: None,
            note: tidy_note(&format!("Forked from {}", self.label(session))),
            pinned: false,
            screen: None,
            brake: None,
            forked_from: Some(session.id.clone()),
            not_run: None,
            workspace: opening.workspace,
            pane: None,
            account: Some(session.config.clone()),
        };
        self.insert(spec, Some(session.title.clone()))
    }

    // An earlier session of a claude tab, from before one of its /clears,
    // resumed in a new tab that becomes active. It is opened by its own id:
    // opening it as the picker would finds the tab it went on in and only
    // switches there. It does not follow /clear on into the session that
    // tab runs, when it launches (Kennel::launch) or later, even once that
    // tab closes, until you use it. Its own tab, if it has one already, is
    // shown instead.
    pub fn open_earlier(&mut self, session: &Session, wanted: Option<String>) -> (usize, bool) {
        if let Some(index) = self.with_session(&session.id) {
            return (index, false);
        }
        let roots = Roots {
            claude: session.config.clone(),
            ..Roots::new(&self.home, &[])
        };
        let held = launch::claude_next(&roots, &session.id);
        let opening = self.place_for(session, wanted);
        let spec = TabSpec {
            chosen_account: None,
            resume: None,
            name: None,
            cwd: session.cwd.clone(),
            provider: Provider::Claude,
            session: Some(session.id.clone()),
            folder: opening.folder,
            above: None,
            agent: None,
            note: None,
            pinned: false,
            screen: None,
            brake: None,
            forked_from: None,
            not_run: None,
            workspace: opening.workspace,
            pane: None,
            account: Some(session.config.clone()),
        };
        let index = self.insert(spec, Some(session.title.clone()));
        self.tabs[index].held = held;
        (index, true)
    }

    // Whether a tab can have sessions from before a /clear that kennel can
    // find: a claude tab with a session. Codex writes no record of a
    // /clear, and an agent of your own may not be claude at all.
    pub fn has_earlier(&self, index: usize) -> bool {
        self.tabs.get(index).is_some_and(|tab| {
            tab.spec.provider == Provider::Claude
                && tab.spec.agent.is_none()
                && tab.spec.session.is_some()
        })
    }

    // The tab's sessions before its /clears, newest first, as last read for
    // the session it runs now; None until they are read for it.
    pub fn earlier(&self, index: usize) -> Option<&[Earlier]> {
        let tab = self.tabs.get(index)?;
        let (session, list) = self.earlier.get(&tab.id)?;
        (tab.spec.session.as_ref() == Some(session)).then_some(list.as_slice())
    }

    // What reading them needs, when they aren't read yet for the tab's
    // session. The caller runs it off the UI thread and hands the result to
    // learn_earlier.
    pub fn earlier_lookup(&self, index: usize) -> Option<EarlierLookup> {
        if !self.has_earlier(index) || self.earlier(index).is_some() {
            return None;
        }
        let tab = &self.tabs[index];
        Some(EarlierLookup {
            tab: tab.id,
            session: tab.spec.session.clone()?,
            roots: self.tab_roots(tab),
        })
    }

    // Keeps what was read, unless the tab moved on to another session
    // while it was read. Returns whether it was kept.
    pub fn learn_earlier(&mut self, found: EarlierFound) -> bool {
        let tabs: HashSet<u64> = self.tabs.iter().map(|t| t.id).collect();
        self.earlier.retain(|id, _| tabs.contains(id));
        let current = self
            .by_id(found.tab)
            .is_some_and(|tab| tab.spec.session.as_ref() == Some(&found.session));
        if current {
            self.earlier.insert(found.tab, (found.session, found.list));
        }
        current
    }

    // What was read for tab `tab` turned out stale: read it again next time.
    pub fn forget_earlier(&mut self, tab: u64) {
        self.earlier.remove(&tab);
    }

    pub fn deadline(&self) -> Option<Instant> {
        self.tabs
            .iter()
            .flat_map(|t| {
                let codex = t.discovery.as_ref().filter(|d| d.looking());
                [t.title_due, codex.map(|d| d.next), t.recheck]
            })
            .flatten()
            .min()
    }

    // The title refreshes and codex lookups that are due, with their next
    // times already moved on. They read session files, so the caller runs
    // them off the main thread with look_up and hands the results to learn.
    pub fn due(&mut self, now: Instant) -> Lookups {
        let taken = self
            .tabs
            .iter()
            .filter_map(|t| t.spec.session.clone())
            .collect();
        let roots: Vec<Roots> = self.tabs.iter().map(|t| self.tab_roots(t)).collect();
        let holds: Vec<Hold> = self.tabs.iter().map(|t| self.hold(t.id)).collect();
        let mut jobs = Vec::new();
        for ((tab, roots), hold) in self.tabs.iter_mut().zip(roots).zip(holds) {
            let title = tab.title_due.is_some_and(|at| at <= now);
            let live = tab.running() && tab.spec.provider == Provider::Claude;
            if title {
                tab.title_due = live.then(|| now + TITLE_EVERY);
            }
            let codex = tab
                .discovery
                .as_mut()
                .filter(|d| d.looking() && d.next <= now)
                .map(|d| {
                    d.next = now + DISCOVER_EVERY;
                    d.since
                });
            let recheck = tab.recheck.is_some_and(|at| at <= now);
            if recheck {
                tab.recheck = None;
            }
            if title || codex.is_some() || recheck {
                jobs.push(Job {
                    tab: tab.id,
                    roots,
                    provider: tab.spec.provider,
                    cwd: tab.spec.cwd.clone(),
                    session: tab.spec.session.clone(),
                    title,
                    follow: title && live,
                    hold,
                    codex,
                    recheck,
                    pid: tab.pid,
                });
            }
        }
        Lookups { taken, jobs }
    }

    // Returns whether a session id changed, which needs a save. A tab whose
    // session changed while the lookup ran keeps what it has now.
    pub fn learn(&mut self, found: Vec<Found>, now: Instant) -> bool {
        let mut learned = false;
        for found in found {
            // The lookup leaves a held tab where it is (launch::Hold). A tab
            // that took the session while it ran keeps it to itself, and
            // the title read is that tab's too.
            if found
                .session
                .as_deref()
                .is_some_and(|id| self.held_elsewhere(found.tab, id))
            {
                continue;
            }
            let Some(tab) = self
                .by_id_mut(found.tab)
                .filter(|t| t.spec.session == found.asked)
            else {
                continue;
            };
            if let Some(id) = found.session {
                // Used again and cleared, a held tab follows its own /clear.
                tab.held = None;
                tab.spec.session = Some(id);
                learned = true;
                if found.discovered {
                    tab.discovery = None;
                    tab.title_due = Some(now);
                }
            }
            if found.title.is_some() {
                tab.title = found.title;
            }
        }
        learned
    }
}

// A tab's place in the sidebar's groups: its id, folder and whether it is
// pinned.
// A tab's place in the sidebar, as placing it works it out.
#[derive(Clone, PartialEq)]
struct Spot {
    id: u64,
    folder: Option<String>,
    pinned: bool,
    above: Option<String>,
}

// The longest note kept, in characters: a line, not a page.
pub const NOTE_MAX: usize = 200;

// A note as one line of ordinary text: a pasted paragraph, or one with
// line breaks from a hand-edited tabs.json, would make a card as tall as
// it. None when nothing is left.
pub fn tidy_note(text: &str) -> Option<String> {
    let words: Vec<&str> = text
        .split(|c: char| c.is_whitespace() || c.is_control())
        .filter(|w| !w.is_empty())
        .collect();
    let line: String = words.join(" ").chars().take(NOTE_MAX).collect();
    let line = line.trim_end();
    (!line.is_empty()).then(|| line.to_string())
}

// The tab order after taking the tab out and putting it in `group`: before
// `before` if that tab is in the same group, else at the group's end.
fn placed(
    order: &[Spot],
    folders: &[Folder],
    id: u64,
    group: &Group,
    before: Option<u64>,
) -> Vec<Spot> {
    let Some(mut spot) = order.iter().find(|s| s.id == id).cloned() else {
        return order.to_vec();
    };
    match group {
        Group::Pinned => spot.pinned = true,
        Group::Loose(above) => {
            (spot.folder, spot.pinned, spot.above) = (None, false, above.clone());
        }
        Group::In(folder) => {
            (spot.folder, spot.pinned, spot.above) = (Some(folder.clone()), false, None);
        }
    }
    let mut placed: Vec<Spot> = order.iter().filter(|s| s.id != id).cloned().collect();
    let groups = folders::groups(folders);
    let rank = |s: &Spot| {
        let group = folders::group_from(folders, s.folder.as_deref(), s.pinned, s.above.as_deref());
        folders::rank_of(&groups, &group)
    };
    let goal = rank(&spot);
    let at = before
        .and_then(|b| placed.iter().position(|s| s.id == b && rank(s) == goal))
        .unwrap_or_else(|| placed.iter().filter(|s| rank(s) <= goal).count());
    placed.insert(at, spot);
    placed
}

pub struct Lookups {
    // Every session id kennel already has, so two codex tabs never claim
    // the same rollout.
    taken: Vec<String>,
    jobs: Vec<Job>,
}

struct Job {
    tab: u64,
    // The tab's account: its folder may point claude or codex elsewhere.
    roots: Roots,
    provider: Provider,
    cwd: PathBuf,
    session: Option<String>,
    title: bool,
    // /clear moves a running claude to a new session id; following it keeps
    // the tab resuming, titling and de-duplicating the current one.
    follow: bool,
    // What keeps it from following, as the tab was when this was asked.
    hold: Hold,
    // Look for a new codex tab's rollout written since then.
    codex: Option<SystemTime>,
    // Whether a codex tab with a session looks at which rollout its codex
    // holds open now, after /new or /resume.
    recheck: bool,
    // The tab's program, whose tree's open files name its rollout.
    pid: Option<u32>,
}

// A session a claude tab ran before one of its /clears, as its menu's
// "Earlier sessions" lists it.
#[derive(Clone, Debug)]
pub struct Earlier {
    pub session: Session,
    // The prompts you typed in it; counted from its end only, and so at
    // least this many, when it was too big to read whole.
    pub turns: usize,
    pub partial: bool,
    // When it last wrote: the /clear that ended it, give or take.
    pub ended: SystemTime,
}

// A tab's earlier sessions to read, off the UI thread (Kennel::earlier_lookup).
pub struct EarlierLookup {
    tab: u64,
    session: String,
    roots: Roots,
}

pub struct EarlierFound {
    tab: u64,
    session: String,
    list: Vec<Earlier>,
}

impl EarlierLookup {
    // The chain comes from the tails of the project's transcripts
    // (launch::claude_earlier); each session found is then read as the
    // library reads it, for its turns. One whose transcript can't be read
    // is left out, as the picker would leave it out.
    pub fn run(self) -> EarlierFound {
        let stop = AtomicBool::new(false);
        let list = launch::claude_earlier(&self.roots, &self.session)
            .iter()
            .filter_map(|id| sessions::find(&self.roots, Provider::Claude, id))
            .map(|session| {
                let facts = facts::read(Provider::Claude, &session.path, &stop);
                let ended = facts
                    .as_ref()
                    .and_then(|f| f.ended)
                    .and_then(|at| u64::try_from(at).ok())
                    .map_or(session.modified, |at| UNIX_EPOCH + Duration::from_secs(at));
                Earlier {
                    turns: facts.as_ref().map_or(0, |f| f.turns),
                    partial: facts.as_ref().is_some_and(|f| f.partial),
                    ended,
                    session,
                }
            })
            .collect();
        EarlierFound {
            tab: self.tab,
            session: self.session,
            list,
        }
    }
}

pub struct Found {
    tab: u64,
    asked: Option<String>,
    session: Option<String>,
    discovered: bool,
    title: Option<String>,
}

impl Lookups {
    pub fn is_empty(&self) -> bool {
        self.jobs.is_empty()
    }

    pub fn look_up(self) -> Vec<Found> {
        self.look_up_with(crate::platform::process::open_files)
    }

    // `open_files` names the files a tab's program and its children hold
    // open. A codex tab's own codex holds its rollout open, which tells it
    // apart from one another tab or a terminal started in the same folder
    // at the same moment; only where that can't be read, or where codex's
    // shared server writes every rollout (launch::codex_served), does a new
    // tab go by time (launch::discover_codex). A tab whose files could be
    // read but that holds no rollout yet waits for its codex to open one:
    // by time, with the other tabs' rollouts taken, a codex in a terminal
    // there could look like its only match.
    fn look_up_with(mut self, open_files: impl Fn(u32) -> Option<Vec<PathBuf>>) -> Vec<Found> {
        let mut held: HashMap<u64, String> = HashMap::new();
        let mut read: HashSet<u64> = HashSet::new();
        for job in &self.jobs {
            if job.provider != Provider::Codex || (job.codex.is_none() && !job.recheck) {
                continue;
            }
            let Some(open) = job.pid.and_then(&open_files) else {
                continue;
            };
            // Under codex's shared server no tab's tree holds a rollout, and
            // a tab goes by time as where open files can't be read.
            if launch::codex_served(&job.roots, &open) {
                continue;
            }
            read.insert(job.tab);
            let current = job.session.as_deref();
            if let Some(id) = launch::codex_held(&job.roots, &open, current, &self.taken) {
                self.taken.push(id.clone());
                held.insert(job.tab, id);
            }
        }
        let mut found = Vec::new();
        for job in self.jobs {
            let roots = &job.roots;
            let mut session = None;
            let mut discovered = false;
            if let Some(id) = held.remove(&job.tab) {
                session = Some(id);
                discovered = true;
            } else if let Some(since) = job.codex
                && !read.contains(&job.tab)
                && let Some(id) = launch::discover_codex(roots, &job.cwd, since, &self.taken)
            {
                self.taken.push(id.clone());
                session = Some(id);
                discovered = true;
            }
            if job.follow
                && let Some(id) = &job.session
                && let latest = launch::claude_writes(roots, id, &job.hold)
                && &latest != id
            {
                session = Some(latest);
            }
            let title = job
                .title
                .then(|| session.as_ref().or(job.session.as_ref()))
                .flatten()
                .and_then(|id| sessions::title(roots, job.provider, id));
            found.push(Found {
                tab: job.tab,
                asked: job.session,
                session,
                discovered,
                title,
            });
        }
        found
    }
}

impl spaces::Spec for Tab {
    fn spec(&self) -> &TabSpec {
        &self.spec
    }
    fn spec_mut(&mut self) -> &mut TabSpec {
        &mut self.spec
    }
}

// What a workspace holds, for its row in the switcher and its segment in
// the strip.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SpaceCount {
    pub tabs: usize,
    pub awake: usize,
    // Tabs waiting on you, and tabs that finished while you looked away.
    pub waiting: usize,
    pub unseen: usize,
}

// Making, deleting, renaming, ordering and moving between workspaces: the
// switcher (ui/workspaces.rs), its strip in the sidebar and the tab and
// folder menus.
impl Kennel {
    // Whether the tab is drawn now, in a pane of the workspace on screen.
    pub fn on_screen(&self, index: usize) -> bool {
        spaces::on_screen(&self.spaces, self.space, self.active, &self.tabs, index)
    }

    // Whether you can see the tab: the one with the keys, or one drawn in
    // another pane last frame. A pane hidden by zoom or a small window
    // is on screen but out of sight.
    pub fn in_sight(&self, index: usize) -> bool {
        self.active_here() == Some(index)
            || (self.tabs.get(index)).is_some_and(|t| self.drawn.contains(&t.id))
    }

    // Back in kennel's window: a turn that ended in a tab you can see while
    // you were in another app is seen now.
    pub fn seen_in_sight(&mut self) {
        let seen: Vec<usize> = (0..self.tabs.len()).filter(|&i| self.in_sight(i)).collect();
        for index in seen {
            self.tabs[index].unseen = false;
        }
    }

    pub fn space_of_id(&self, id: u64) -> Option<usize> {
        self.index_of(id).map(|index| self.space_of(index))
    }

    pub fn space_count(&self, space: usize) -> SpaceCount {
        let mut count = SpaceCount::default();
        for i in (0..self.tabs.len()).filter(|&i| self.space_of(i) == space) {
            let tab = &self.tabs[i];
            count.tabs += 1;
            count.awake += usize::from(tab.awake());
            let waits =
                matches!(tab.status, Status::Running(_)) && tab.activity == Activity::Blocked;
            count.waiting += usize::from(waits);
            count.unseen += usize::from(tab.unseen);
        }
        count
    }

    // An empty name keeps the old one, as for folders.
    pub fn rename_workspace(&mut self, space: usize, name: &str) {
        if let Some(s) = self.spaces.get_mut(space) {
            s.rename(name);
        }
    }

    // One place up or down the switcher; the one on screen stays there.
    pub fn move_workspace(&mut self, space: usize, down: bool) -> bool {
        let to = match down {
            true => space + 1,
            false => match space.checked_sub(1) {
                Some(to) => to,
                None => return false,
            },
        };
        self.world().reorder(space, to)
    }

    // The account a claude or codex tab resumes under comes from its
    // workspace's and folder's variables (CLAUDE_CONFIG_DIR, CODEX_HOME).
    // Moved alone into folder `to` of its workspace (none for loose there),
    // would it look for its session under another one? Then it would not
    // find it. Returns the variable that would change.
    pub fn account_moves(&self, index: usize, to: Option<&str>) -> Option<&'static str> {
        let tab = self.tabs.get(index)?;
        // The account the tab picked for itself goes with it.
        let place = Place {
            folder: to,
            space: tab.spec.workspace.as_deref(),
            chosen: Place::of(&tab.spec).chosen,
        };
        let to = self.roots(place).at(&tab.spec.cwd);
        self.shift(tab, &to)
    }

    // Would the tab look for its session under another account with `to`'s
    // roots than the one it is on (on_account)? The variable that says so.
    // Only a claude or codex tab with a session minds, or one running,
    // whose session is on the account it started on even before codex says
    // its id. One already off its account has nothing to lose here.
    pub fn shift(&self, tab: &Tab, to: &Roots) -> Option<&'static str> {
        if !minds(tab) {
            return None;
        }
        let provider = tab.spec.provider;
        let from = self.on_account(tab)?;
        (to.dir(provider))
            .is_none_or(|dir| !kennel::platform::same_path(dir, &from))
            .then(|| folders::account_key(provider))
            .flatten()
    }

    // The folder at the top of the tab's, which moves with every folder
    // and variable inside it.
    pub fn top_folder_of(&self, index: usize) -> Option<String> {
        let id = self.tabs.get(index)?.spec.folder.as_deref()?;
        let f = self.folder_index(id)?;
        let top = *folders::ancestry(&self.folders, f).last().unwrap_or(&f);
        Some(self.folders[top].id.clone())
    }

    // Whether the folder tab `id` is in sits inside one of `tops`.
    fn inside_any(&self, id: u64, tops: &[String]) -> bool {
        let folder = (self.by_id(id)).and_then(|t| t.spec.folder.as_deref());
        let Some(f) = folder.and_then(|f| self.folder_index(f)) else {
            return false;
        };
        (tops.iter().filter_map(|top| self.folder_index(top)))
            .any(|top| folders::within(&self.folders, f, top))
    }

    // Tabs about to move to another workspace, each alone: would any leave
    // the account its folder gives it? Then every such tab's top folder
    // moves whole instead, and the others asked for move alone with them.
    pub fn tabs_instead(&self, ids: &[u64]) -> Option<Instead> {
        let mut folders = Vec::new();
        let mut vars = Vec::new();
        for &id in ids {
            let Some(index) = self.index_of(id) else {
                continue;
            };
            let (Some(v), Some(top)) = (self.account_moves(index, None), self.top_folder_of(index))
            else {
                continue;
            };
            if !vars.contains(&v) {
                vars.push(v);
            }
            if !folders.contains(&top) {
                folders.push(top);
            }
        }
        if vars.is_empty() {
            return None;
        }
        let rest = (ids.iter().copied())
            .filter(|&id| !self.inside_any(id, &folders))
            .collect();
        Some(Instead {
            folders,
            rest,
            vars,
            keep: Vec::new(),
        })
    }

    // Of `ids`, the tabs not already in `space`: only they would move, so
    // only they can leave an account. A drop on the workspace a tab is
    // already in moves nothing and asks nothing.
    pub fn leaving(&self, ids: &[u64], space: usize) -> Vec<u64> {
        (ids.iter().copied())
            .filter(|&id| self.space_of_id(id).is_some_and(|s| s != space))
            .collect()
    }

    // What moving tabs to workspace `space` comes to, decided here so the
    // UI (move_tabs_to_space) only does what it says.
    // A tab that would still change account, in a workspace on another
    // one, asks too, and is kept on its own (Instead::keep). `space` may be
    // the list's length, for a workspace made for the move.
    pub fn plan_tabs_move(&mut self, ids: &[u64], space: usize) -> SpaceMove {
        let ids: Vec<u64> = match space < self.spaces.len() {
            true => self.leaving(ids, space),
            false => ids.to_vec(),
        };
        if ids.is_empty() {
            return SpaceMove::Nothing;
        }
        let mut instead = self.tabs_instead(&ids).unwrap_or_else(|| Instead {
            folders: Vec::new(),
            rest: ids.clone(),
            vars: Vec::new(),
            keep: Vec::new(),
        });
        instead.keep = self.keeps_for(|k| {
            let space = k.made_for(space);
            k.move_instead(&instead, space);
        });
        match instead.vars.is_empty() && instead.keep.is_empty() {
            true => SpaceMove::Alone(ids),
            false => SpaceMove::Ask(ids, instead),
        }
    }

    // `space`, made first when it is one past the last (plan_tabs_move).
    fn made_for(&mut self, space: usize) -> usize {
        match space < self.spaces.len() {
            true => space,
            false => self.new_workspace(""),
        }
    }

    // The same for a folder (move_folder_to_space): one already in `space`
    // moves nothing and asks nothing.
    pub fn plan_folder_move(&mut self, folder: &str, space: usize) -> SpaceMove {
        let Some(f) = self.folder_index(folder) else {
            return SpaceMove::Nothing;
        };
        if spaces::folder_space(&self.spaces, &self.folders, f) == space {
            return SpaceMove::Nothing;
        }
        let mut instead = self.folder_instead(folder).unwrap_or_else(|| Instead {
            folders: vec![folder.to_string()],
            rest: Vec::new(),
            vars: Vec::new(),
            keep: Vec::new(),
        });
        instead.keep = self.keeps_for(|k| {
            let space = k.made_for(space);
            k.move_instead(&instead, space);
        });
        match instead.vars.is_empty() && instead.keep.is_empty() {
            true => SpaceMove::Alone(Vec::new()),
            false => SpaceMove::Ask(Vec::new(), instead),
        }
    }

    // A folder inside another, moved to another workspace, leaves the one
    // it is in for the top, and with it the variables that folder gives
    // its tabs. When that would take a claude or codex tab out of its
    // account, its top folder moves whole instead.
    pub fn folder_instead(&self, folder: &str) -> Option<Instead> {
        let f = self.folder_index(folder)?;
        self.folders[f].parent.as_ref()?;
        let top = *folders::ancestry(&self.folders, f).last()?;
        // Out at the top of the same workspace: what its workspace gives
        // is the keep's business (keeps_for), not this question's.
        let mut alone = self.folders.clone();
        alone[f].parent = None;
        alone[f].workspace = self.folders[top].workspace.clone();
        let inside = |tab: &&Tab| {
            let at = tab
                .spec
                .folder
                .as_deref()
                .and_then(|id| self.folder_index(id));
            at.is_some_and(|i| folders::within(&self.folders, i, f))
        };
        let mut vars = Vec::new();
        for tab in self.tabs.iter().filter(inside) {
            let env = folders::env_at(
                &self.book,
                &alone,
                &self.spaces,
                Place::of(&tab.spec),
                &self.home,
            );
            let to = Roots::new(&self.home, &env).at(&tab.spec.cwd);
            if let Some(v) = self.shift(tab, &to)
                && !vars.contains(&v)
            {
                vars.push(v);
            }
        }
        if vars.is_empty() {
            return None;
        }
        Some(Instead {
            folders: vec![self.folders[top].id.clone()],
            rest: Vec::new(),
            vars,
            keep: Vec::new(),
        })
    }

    // After the question: the top folders move whole, then the tabs left
    // over alone. Returns how many tabs moved.
    pub fn move_instead(&mut self, instead: &Instead, space: usize) -> usize {
        let before: Vec<usize> = (0..self.tabs.len()).map(|i| self.space_of(i)).collect();
        let ids: Vec<u64> = self.tabs.iter().map(|t| t.id).collect();
        for folder in &instead.folders {
            self.move_folder_to_workspace(folder, space);
        }
        for &id in &instead.rest {
            if self.space_of_id(id).is_some_and(|s| s != space) {
                self.move_to_workspace(id, space);
            }
        }
        self.apply_keeps(&instead.keep);
        (ids.iter().zip(before))
            .filter(|&(&id, was)| was != space && self.space_of_id(id) == Some(space))
            .count()
    }

    // Whether putting `tabs` in `group` from the sidebar takes a claude or
    // codex tab out of the account its folder gives it; the variable that
    // would change. Pinning keeps a tab's folder, so it never does.
    pub fn place_leaves_account(&self, tabs: &[u64], group: &Group) -> Option<&'static str> {
        let to = match group {
            Group::In(folder) => Some(folder.as_str()),
            Group::Loose(_) => None,
            Group::Pinned => return None,
        };
        tabs.iter()
            .filter_map(|&id| self.index_of(id))
            .find_map(|i| self.account_moves(i, to))
    }

    // Of `tabs`, the ones place_leaves_account would take off their
    // account, which the question names.
    pub fn place_leavers(&self, tabs: &[u64], group: &Group) -> Vec<u64> {
        (tabs.iter().copied())
            .filter(|&id| self.place_leaves_account(&[id], group).is_some())
            .collect()
    }

    // A tab of the workspace on screen that no pane shows, which a split
    // could bring in.
    pub fn any_off_screen(&self) -> bool {
        (0..self.tabs.len()).any(|i| self.space_of(i) == self.space && !self.on_screen(i))
    }

    pub fn space_of(&self, index: usize) -> usize {
        spaces::space_of(&self.spaces, &self.tabs[index])
    }

    pub fn new_workspace(&mut self, name: &str) -> usize {
        self.world().new_space(name)
    }

    // Its tabs and folders move to another workspace; no tab closes.
    pub fn delete_workspace(&mut self, space: usize) -> bool {
        self.world().delete(space)
    }

    // How the tabs of a workspace about to be deleted stay on its account
    // where the one they move to is on another.
    pub fn delete_keeps(&mut self, space: usize) -> Vec<Keep> {
        self.keeps_for(|k| {
            k.delete_workspace(space);
        })
    }

    // A tab moved alone leaves its pane and its folder and keeps running.
    // Returns its index.
    pub fn move_to_workspace(&mut self, id: u64, space: usize) -> Option<usize> {
        let index = self.index_of(id)?;
        Some(self.world().move_to(index, space))
    }

    pub fn move_folder_to_workspace(&mut self, folder: &str, space: usize) {
        if let Some(index) = self.folder_index(folder) {
            self.world().move_folder(index, space);
        }
    }

    // The keys go to the other workspace's focused pane at once; what you
    // see slides over (ui/workspaces.rs).
    pub fn switch_workspace(&mut self, space: usize) -> bool {
        if space == self.space || space >= self.spaces.len() {
            return false;
        }
        let before = self.active;
        self.left_active();
        self.world().switch(space);
        self.zoomed = false;
        if self.active != before {
            self.focus_moved(before);
        }
        true
    }
}

// A claude or codex tab that minds, on the account it ran on before a
// trial change (Kennel::trial): the account folder and its name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Was {
    pub tab: u64,
    pub provider: Provider,
    pub dir: PathBuf,
    pub name: String,
}

// A claude or codex tab a change would move to another account (Kennel::
// trial): the variable that says which, the account folder it runs on now
// and that account's name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shift {
    pub tab: u64,
    pub provider: Provider,
    pub var: &'static str,
    pub from: PathBuf,
    pub name: String,
}

// How a tab whose workspace changes account stays on its own
// (Kennel::keeps_for): the variable, set to `value`, on a folder it is in,
// or on a folder at the top of its workspace that it goes into, one
// already there or a new one named after the account.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Keep {
    pub tab: u64,
    pub var: &'static str,
    pub value: String,
    pub account: String,
    pub into: KeepIn,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeepIn {
    // A folder the tab is in, or one it sits inside, by id, which gets
    // the variable: the highest that moves no other tab's account.
    Set(String),
    // A folder at the top of its workspace that gives the account already.
    Folder(String),
    // A folder to make at the top of the tab's workspace, so named. Tabs
    // of one workspace kept with the same name share it.
    New(String),
}

// What a trial change is undone from: everything a change to folders,
// workspaces or where tabs sit touches.
struct Trial {
    book: Book,
    folders: Vec<Folder>,
    spaces: Vec<Space>,
    space: usize,
    active: usize,
    zoomed: bool,
    specs: Vec<(u64, TabSpec)>,
}

// What a workspace or folder's account is set to from its list
// (Kennel::accounts_to_pick): kennel's own, or one of the others.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pick {
    Own,
    Account(Roots),
}

// Which accounts claude and codex tabs run on, and keeping them there when
// a workspace or folder changes: the switcher's account list, the folder
// menu's, the folder environment dialog, deleting and moving.
impl Kennel {
    fn snapshot(&self) -> Trial {
        Trial {
            book: self.book.clone(),
            folders: self.folders.clone(),
            spaces: self.spaces.clone(),
            space: self.space,
            active: self.active,
            zoomed: self.zoomed,
            specs: self.tabs.iter().map(|t| (t.id, t.spec.clone())).collect(),
        }
    }

    fn restore(&mut self, trial: Trial) {
        let order: HashMap<u64, usize> = (trial.specs.iter().enumerate())
            .map(|(i, (id, _))| (*id, i))
            .collect();
        self.tabs
            .sort_by_key(|t| order.get(&t.id).copied().unwrap_or(usize::MAX));
        for (tab, (_, spec)) in self.tabs.iter_mut().zip(trial.specs) {
            tab.spec = spec;
        }
        self.book = trial.book;
        self.folders = trial.folders;
        self.spaces = trial.spaces;
        self.space = trial.space;
        self.active = trial.active;
        self.zoomed = trial.zoomed;
    }

    // Runs `change` on the tabs, folders and workspaces, sees which tabs it
    // would move to another account, lets `look` see (and try more
    // changes on) the result, and undoes it all. Each claude or codex tab
    // that minds (minds) is compared on the account its session is on
    // (on_account: the one it started on while awake, else where its
    // saved session is) with the one its place gives it after. A tab
    // already off its account is left out: the change can only bring it
    // back, or leave it waiting as it was.
    pub fn trial<R>(
        &mut self,
        change: impl FnOnce(&mut Kennel),
        look: impl FnOnce(&mut Kennel, &[Shift], &[Was]) -> R,
    ) -> R {
        let was: Vec<Was> = (self.tabs.iter())
            .filter(|t| minds(t))
            .filter_map(|t| {
                let provider = t.spec.provider;
                let dir = self.session_dir(t)?;
                let name = self.labels().label(provider, &dir, None)?.name;
                Some(Was {
                    tab: t.id,
                    provider,
                    dir,
                    name,
                })
            })
            .collect();
        // Only a tab on its account before the change can be taken off it.
        let on: HashSet<u64> = (was.iter())
            .filter(|w| self.still_on(w))
            .map(|w| w.tab)
            .collect();
        let trial = self.snapshot();
        change(self);
        let shifts: Vec<Shift> = (was.iter())
            .filter(|w| on.contains(&w.tab) && !self.still_on(w))
            .filter_map(|w| {
                Some(Shift {
                    tab: w.tab,
                    provider: w.provider,
                    var: folders::account_key(w.provider)?,
                    from: w.dir.clone(),
                    name: w.name.clone(),
                })
            })
            .collect();
        // What a keep must leave on its account: every tab the change
        // leaves on it or brings back to it, and those it shifts. One off
        // its account before and after is no keep's business.
        let watched: Vec<Was> = (was.into_iter())
            .filter(|w| self.still_on(w) || shifts.iter().any(|s| s.tab == w.tab))
            .collect();
        let out = look(self, &shifts, &watched);
        self.restore(trial);
        out
    }

    // Whether the tab runs on the account it did before a trial change, by
    // its place now. One gone counts as on it: nothing is asked for it.
    fn still_on(&self, was: &Was) -> bool {
        let Some(tab) = self.by_id(was.tab) else {
            return true;
        };
        let after = self.roots(Place::of(&tab.spec)).at(&tab.spec.cwd);
        (after.dir(was.provider)).is_some_and(|dir| kennel::platform::same_path(dir, &was.dir))
    }

    // The tabs `change` would move to another account.
    pub fn account_shifts(&mut self, change: impl FnOnce(&mut Kennel)) -> Vec<Shift> {
        self.trial(change, |_, shifts, _| shifts.to_vec())
    }

    // How each tab `change` would move to another account stays on its
    // own, worked out on the change done: a tab in a folder by giving the
    // variable to the highest folder around it that moves no other tab, a
    // loose one (or one no folder around it can hold) by going into a
    // folder on its account at the top of its workspace. A tab with no
    // session follows the change.
    pub fn keeps_for(&mut self, change: impl FnOnce(&mut Kennel)) -> Vec<Keep> {
        self.trial(change, |k, shifts, was| k.keeps(shifts, was))
    }

    // Each keep is tried on the changed state as it is found, so the next
    // one is checked against it: a folder's variable that would move a
    // tab already kept, or one that never shifted, is not used.
    fn keeps(&mut self, shifts: &[Shift], was: &[Was]) -> Vec<Keep> {
        let mut out: Vec<Keep> = Vec::new();
        // Folders an earlier keep in this trial gave the variable or made
        // (which apply_keeps makes again under new ids): never one for a
        // loose tab to go into, which only one already on its account is.
        let mut made: Vec<String> = Vec::new();
        for (n, shift) in shifts.iter().enumerate() {
            let Some(index) = self.index_of(shift.tab) else {
                continue;
            };
            let value = self.account_value(shift.provider, &shift.from);
            let waiting: Vec<u64> = shifts[n + 1..].iter().map(|s| s.tab).collect();
            let into = match self.keep_by_folder(index, shift.var, &value, was, &waiting) {
                Some(folder) => {
                    made.push(folder.clone());
                    KeepIn::Set(folder)
                }
                None => {
                    let into = self.keep_loose(index, shift, &value, &out, &made);
                    self.try_keep_loose(index, shift, &value, &into, &mut made);
                    into
                }
            };
            out.push(Keep {
                tab: shift.tab,
                var: shift.var,
                value,
                account: shift.name.clone(),
                into,
            });
        }
        out
    }

    // The highest folder around the tab that, given `var` = `value`, keeps
    // it on its account and moves no tab of `was` but those `waiting`
    // (not kept yet) off theirs. Left set, for the keeps after it.
    fn keep_by_folder(
        &mut self,
        index: usize,
        var: &str,
        value: &str,
        was: &[Was],
        waiting: &[u64],
    ) -> Option<String> {
        let own = self.tabs[index].spec.folder.as_deref()?;
        let f = self.folder_index(own)?;
        let ids: Vec<String> = (folders::ancestry(&self.folders, f).into_iter().rev())
            .map(|f| self.folders[f].id.clone())
            .collect();
        let fine = |k: &Kennel| (was.iter()).all(|w| waiting.contains(&w.tab) || k.still_on(w));
        for id in ids {
            let folder = self.folder_mut(&id)?;
            let old = folder.env.insert(var.to_string(), value.to_string());
            if fine(self) {
                return Some(id);
            }
            let folder = self.folder_mut(&id)?;
            match old {
                Some(old) => folder.env.insert(var.to_string(), old),
                None => folder.env.remove(var),
            };
        }
        None
    }

    // A folder at the top of the tab's workspace for it to go into: one
    // that gives its account already, one made for an earlier keep there
    // with the same variable, else a new one named after the account.
    fn keep_loose(
        &self,
        index: usize,
        shift: &Shift,
        value: &str,
        out: &[Keep],
        made: &[String],
    ) -> KeepIn {
        let space = self.space_of(index);
        let fits = |f: usize| {
            self.folders[f].parent.is_none()
                && !made.contains(&self.folders[f].id)
                && spaces::folder_space(&self.spaces, &self.folders, f) == space
                && self
                    .roots(Place::at(Some(&self.folders[f].id)))
                    .dir(shift.provider)
                    == Some(shift.from.as_path())
        };
        if let Some(f) = (0..self.folders.len()).find(|&f| fits(f)) {
            return KeepIn::Folder(self.folders[f].id.clone());
        }
        let here = |k: &Keep| self.index_of(k.tab).map(|i| self.space_of(i)) == Some(space);
        let again = out.iter().find_map(|k| match &k.into {
            KeepIn::New(name) if here(k) && k.var == shift.var && k.value == value => {
                Some(KeepIn::New(name.clone()))
            }
            _ => None,
        });
        again.unwrap_or_else(|| {
            let taken: Vec<String> = (out.iter())
                .filter(|k| here(k))
                .filter_map(|k| match &k.into {
                    KeepIn::New(name) => Some(name.clone()),
                    _ => None,
                })
                .chain(
                    (0..self.folders.len())
                        .filter(|&f| spaces::folder_space(&self.spaces, &self.folders, f) == space)
                        .map(|f| self.folders[f].name.clone()),
                )
                .collect();
            KeepIn::New(free_name(&taken, &shift.name))
        })
    }

    // keep_loose done on the trial state, so the keeps after it see the
    // tab where it goes: the folder a New keep makes is made here too.
    fn try_keep_loose(
        &mut self,
        index: usize,
        shift: &Shift,
        value: &str,
        into: &KeepIn,
        made: &mut Vec<String>,
    ) {
        let space = self.space_of(index);
        let folder = match into {
            KeepIn::Set(_) => return,
            KeepIn::Folder(id) => id.clone(),
            KeepIn::New(name) => {
                let workspace = spaces::id_for(&self.spaces, space);
                let there = (self.folders.iter())
                    .find(|f| made.contains(&f.id) && f.name == *name && f.workspace == workspace);
                match there {
                    Some(f) => f.id.clone(),
                    None => {
                        let mut folder = Folder::new(name);
                        folder.workspace = workspace;
                        folder.env.insert(shift.var.to_string(), value.to_string());
                        let id = folder.id.clone();
                        self.folders.insert(0, folder);
                        made.push(id.clone());
                        id
                    }
                }
            }
        };
        let tab = &mut self.tabs[index];
        tab.spec.folder = Some(folder);
        tab.spec.above = None;
    }

    // What `provider`'s variable is set to so a tab runs on `dir`: the
    // folder with ~ for home, or empty for kennel's own, which a tab gets
    // unset (Launch::command). When kennel itself was started with the variable,
    // its own account is that folder, so it is written out instead.
    pub fn account_value(&self, provider: Provider, dir: &Path) -> String {
        let own = Roots::new(&self.home, &[]);
        let started_with = (folders::account_key(provider))
            .and_then(|key| std::env::var(key).ok())
            .is_some_and(|v| !v.is_empty());
        match own.dir(provider) == Some(dir) && !started_with {
            true => String::new(),
            false => tilde(dir, &self.home),
        }
    }

    // Done for real after the change keeps_for was worked out on, in the
    // same order: the variables go on their folders, and the other tabs
    // into theirs, made where none was.
    pub fn apply_keeps(&mut self, keeps: &[Keep]) {
        let mut made: HashMap<(usize, String), String> = HashMap::new();
        for keep in keeps {
            let Some(space) = self.space_of_id(keep.tab) else {
                continue;
            };
            let folder = match &keep.into {
                KeepIn::Set(id) => {
                    if let Some(f) = self.folder_mut(id) {
                        f.env.insert(keep.var.to_string(), keep.value.clone());
                    }
                    continue;
                }
                KeepIn::Folder(id) => id.clone(),
                KeepIn::New(name) => {
                    let key = (space, name.clone());
                    match made.get(&key) {
                        Some(id) => id.clone(),
                        None => {
                            let mut folder = Folder::new(name);
                            folder.workspace = spaces::id_for(&self.spaces, space);
                            folder.env.insert(keep.var.to_string(), keep.value.clone());
                            if keep.account != folders::OWN_ACCOUNT {
                                folder.account = Some(keep.account.clone());
                            }
                            let id = folder.id.clone();
                            // At the top of its workspace.
                            self.folders.insert(0, folder);
                            made.insert(key, id.clone());
                            id
                        }
                    }
                }
            };
            if let Some(tab) = self.by_id_mut(keep.tab) {
                tab.spec.folder = Some(folder);
                tab.spec.above = None;
            }
        }
        self.arrange();
    }

    // The accounts a workspace or folder can be put on from its list, as
    // the list shows them: kennel's own first, then every other one kennel
    // knows, each with its name. One both agents share counts once.
    pub fn accounts_to_pick(&self) -> Vec<(Pick, String)> {
        let own = Roots::new(&self.home, &[]);
        let labels = self.labels();
        let mut out = vec![(Pick::Own, folders::OWN_ACCOUNT.to_string())];
        for roots in self.accounts().into_iter().filter(|r| *r != own) {
            if roots.claude.is_relative() || roots.codex.is_relative() {
                continue;
            }
            let name = [Provider::Claude, Provider::Codex]
                .into_iter()
                .filter(|&p| roots.dir(p) != own.dir(p))
                .find_map(|p| labels.name_of(p, roots.dir(p)?).map(str::to_string));
            if let Some(name) = name {
                out.push((Pick::Account(roots), name));
            }
        }
        out
    }

    // Which of accounts_to_pick a workspace is on now.
    pub fn space_pick(&self, space: usize) -> Pick {
        let id = self.spaces.get(space).map(|s| s.id.as_str());
        match self.roots(Place::loose(id)) {
            roots if roots == Roots::new(&self.home, &[]) => Pick::Own,
            roots => Pick::Account(roots),
        }
    }

    // The name of the account a workspace runs new tabs on, when it isn't
    // kennel's own: what the switcher, the strip and the move menu say.
    pub fn space_account_name(&self, space: usize) -> Option<String> {
        match self.space_pick(space) {
            Pick::Own => None,
            pick => self
                .pick_name(&pick)
                .or_else(|| self.spaces.get(space).map(|s| s.name.clone())),
        }
    }

    pub fn space_account_name_of(&self, id: &str) -> Option<String> {
        let space = self.spaces.iter().position(|s| s.id == id)?;
        self.space_account_name(space)
    }

    // What the picker and the library open with typed in a workspace on
    // another account, so its sessions show first: `acct:` and the name the
    // account goes by, its first word when it has several, which `acct:`
    // takes as the start of the name (kennel::filter).
    pub fn acct_word(&self) -> Option<String> {
        let name = self.space_account_name(self.space)?;
        let word = name.split_whitespace().next()?.to_lowercase();
        Some(format!("acct:{word} "))
    }

    // Where that account keeps sessions, as the strip's tooltip says it.
    pub fn space_account_dirs(&self, space: usize) -> String {
        let own = Roots::new(&self.home, &[]);
        let Pick::Account(roots) = self.space_pick(space) else {
            return String::new();
        };
        let dirs: Vec<String> = [Provider::Claude, Provider::Codex]
            .into_iter()
            .filter(|&p| roots.dir(p) != own.dir(p))
            .filter_map(|p| roots.dir(p).map(|d| tilde(d, &self.home)))
            .collect();
        dirs.join(", ")
    }

    pub fn folder_pick(&self, folder: &str) -> Pick {
        match self.roots(Place::at(Some(folder))) {
            roots if roots == Roots::new(&self.home, &[]) => Pick::Own,
            roots => Pick::Account(roots),
        }
    }

    // A workspace's variables with `pick`'s account in them: only the
    // account variables change, each other one typed there stays. Own
    // takes both away.
    pub fn space_env_with(&self, space: usize, pick: &Pick) -> BTreeMap<String, String> {
        let mut env = (self.spaces.get(space)).map_or_else(BTreeMap::new, |s| s.env.clone());
        let own = Roots::new(&self.home, &[]);
        // Where a workspace that sets nothing runs: the account new tabs run
        // on, which kennel's own has to be written out against.
        let base = Roots::new(&self.home, &self.book.vars());
        for provider in [Provider::Claude, Provider::Codex] {
            let (Some(key), Some(own_dir)) = (folders::account_key(provider), own.dir(provider))
            else {
                continue;
            };
            match pick {
                Pick::Account(roots) if roots.dir(provider) != own.dir(provider) => {
                    if let Some(dir) = roots.dir(provider) {
                        env.insert(key.to_string(), tilde(dir, &self.home));
                    }
                }
                _ if base.dir(provider) != own.dir(provider) => {
                    env.insert(key.to_string(), self.account_value(provider, own_dir));
                }
                _ => {
                    env.remove(key);
                }
            }
        }
        env
    }

    // The same for a folder. Own can't just take its variables away while
    // its workspace sets one, which would show through: it writes the
    // variable empty, kennel's own account (account_value).
    pub fn folder_env_with(&self, folder: &str, pick: &Pick) -> BTreeMap<String, String> {
        let Some(f) = self.folder_index(folder) else {
            return BTreeMap::new();
        };
        let mut env = self.folders[f].env.clone();
        let own = Roots::new(&self.home, &[]);
        // What the folder would get without its own: the workspace's and
        // the outer folders'.
        let mut bare = self.folders.clone();
        bare[f].env.clear();
        let under = Roots::new(
            &self.home,
            &folders::env_at(
                &self.book,
                &bare,
                &self.spaces,
                Place::at(Some(folder)),
                &self.home,
            ),
        );
        for provider in [Provider::Claude, Provider::Codex] {
            let (Some(key), Some(own_dir)) = (folders::account_key(provider), own.dir(provider))
            else {
                continue;
            };
            let want = match pick {
                Pick::Account(roots) => roots.dir(provider).unwrap_or(own_dir),
                Pick::Own => own_dir,
            };
            if under.dir(provider) == Some(want) {
                env.remove(key);
            } else {
                env.insert(key.to_string(), self.account_value(provider, want));
            }
        }
        env
    }

    // The name a pick writes as the workspace's or folder's account: the
    // one the account goes by already, so giving a second workspace the
    // work account never renames it to that workspace's name.
    pub fn pick_name(&self, pick: &Pick) -> Option<String> {
        match pick {
            Pick::Own => None,
            Pick::Account(roots) => {
                let own = Roots::new(&self.home, &[]);
                let labels = self.labels();
                [Provider::Claude, Provider::Codex]
                    .into_iter()
                    .filter(|&p| roots.dir(p) != own.dir(p))
                    .find_map(|p| labels.name_of(p, roots.dir(p)?).map(str::to_string))
            }
        }
    }

    pub fn set_space_env(&mut self, space: usize, env: BTreeMap<String, String>, account: &str) {
        if let Some(s) = self.spaces.get_mut(space) {
            s.env = env;
            let name = account.trim();
            s.account =
                (!name.is_empty() && folders::sets_account(&s.env)).then(|| name.to_string());
        }
    }
}

// `name`, or with a number after it when a folder there has it already.
fn free_name(taken: &[String], name: &str) -> String {
    let free = |n: &str| !taken.iter().any(|t| t.to_lowercase() == n.to_lowercase());
    if free(name) {
        return name.to_string();
    }
    (2..)
        .map(|i| format!("{name} {i}"))
        .find(|n| free(n))
        .unwrap_or_else(|| name.to_string())
}

// Where a dragged tab or pane is let go: over the pane area, `at` in the
// same units as `area` (design px from its top left), or over the
// sidebar's list.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Aim {
    Panes { area: spaces::Rect, at: (f32, f32) },
    Sidebar,
}

// Split view: the panes of the workspace on screen. The focused pane's tab
// is always `active`, so everything that acts on the tab you are on acts on
// the focused pane's.
impl Kennel {
    pub fn columns(&self) -> &[Column] {
        &self.spaces[self.space].columns
    }

    pub fn places(&self) -> usize {
        self.spaces[self.space].places()
    }

    pub fn focused_place(&self) -> usize {
        usize::from(self.spaces[self.space].focus)
    }

    // The tab each pane of the workspace on screen shows, by index, in
    // reading order; none while it has no tabs.
    pub fn shown(&self) -> Option<Layout<usize>> {
        spaces::layout(
            &self.spaces,
            self.space,
            self.active,
            &self.tabs,
            self.space,
        )
    }

    // The pane a tab is in, if it is on screen.
    pub fn place_of(&self, index: usize) -> Option<usize> {
        self.shown()?.shown.iter().position(|&i| i == index)
    }

    // A tab off screen comes in beside the focused pane, which splits
    // along `side`, and takes the keys.
    pub fn split_pane(&mut self, side: Side, index: usize) -> bool {
        let before = self.active;
        let split = self.world().split(side, index);
        if split {
            self.focus_moved(before);
        }
        split
    }

    // The focused pane goes and its tab keeps running, off screen; the
    // pane that takes its room takes the keys. The last pane stays.
    pub fn close_pane(&mut self) -> bool {
        let before = self.active;
        let closed = self.world().close_pane();
        if closed {
            self.focus_moved(before);
        }
        closed
    }

    // The pane showing the tab at `index` goes, from its header's button.
    // The keys stay where they are, unless they were in it.
    pub fn close_pane_of(&mut self, index: usize) -> bool {
        if !self.on_screen(index) || self.places() <= 1 {
            return false;
        }
        let before = self.active;
        self.world().unshow(index);
        self.focus_moved(before);
        true
    }

    // A terminal measured its pane. A new tab starts in the focused pane,
    // so the focused one's size is the one it starts at.
    pub fn grid_changed(&mut self, id: u64, size: GridSize) {
        if self.tab().map(|t| t.id) == Some(id) {
            self.grid = size;
        }
        if let Some(tab) = self.by_id_mut(id) {
            tab.grid = Some(size);
        }
    }

    // The size the tab at `index` starts at: the grid of the pane it is
    // in, or of the focused pane, where it shows once you pick it, worked
    // out from the last frame's pane area (Room). Its program then draws
    // its first screen for the grid you see. Before the window has laid
    // anything out: its pane's last measure while it has one on screen,
    // else the focused pane's.
    pub fn start_grid(&self, index: usize) -> GridSize {
        if let Some(size) = (self.room.as_ref()).and_then(|room| self.room_grid(room, index)) {
            return size;
        }
        let own = (self.tabs.get(index)).filter(|_| self.on_screen(index));
        (own.and_then(|t| t.grid))
            .or_else(|| self.tab().and_then(|t| t.grid))
            .unwrap_or(self.grid)
    }

    // The panes as render_split lays them out in `room`, zoom and a window
    // too small for all of them included, and the one the tab is drawn in.
    fn room_grid(&self, room: &Room, index: usize) -> Option<GridSize> {
        let (min_w, min_h) = room.min;
        if let Some((lanes, place)) = self.lanes_ahead {
            let layout = Layout::side_by_side(vec![(); lanes])?;
            let drawn = spaces::fitted(&layout.columns, &[0], room.area, min_w, min_h, self.zoomed);
            let pane = |place: usize| drawn.iter().find(|(p, _)| *p == place).map(|(_, r)| *r);
            return pane(place).or_else(|| pane(0)).map(|rect| room.grid(rect));
        }
        let Some(layout) = self.shown().filter(|l| l.places() > 1) else {
            return Some(room.grid(room.area));
        };
        let focus = self.focused_place();
        let drawn = self.fitted(&layout, room.area, room.min);
        let pane = |place: usize| drawn.iter().find(|(p, _)| *p == place).map(|(_, r)| *r);
        let own = layout.shown.iter().position(|&i| i == index).and_then(pane);
        own.or_else(|| pane(focus)).map(|rect| room.grid(rect))
    }

    // Two to four tabs of the workspace on screen in a fresh layout, the
    // first with the keys: a race's lanes side by side (ui/race.rs).
    pub fn side_by_side(&mut self, picked: &[usize]) -> bool {
        let before = self.active;
        let shown = self.world().side_by_side(picked);
        if shown {
            self.focus_moved(before);
        }
        shown
    }

    // The panes of `layout`, the one on screen, that a pane area of `area`
    // shows, and where (spaces::fitted).
    pub fn fitted(
        &self,
        layout: &Layout<usize>,
        area: spaces::Rect,
        min: (f32, f32),
    ) -> Vec<(usize, spaces::Rect)> {
        let beside = (self.beside)
            .filter(|&(dropped, _)| self.tab().is_some_and(|t| t.id == dropped))
            .and_then(|(_, by)| self.index_of(by));
        let mut first = vec![self.active];
        first.extend(beside);
        let keep = self.keep(layout, self.focused_place(), &first, None);
        spaces::fitted(&layout.columns, &keep, area, min.0, min.1, self.zoomed)
    }

    // The places of `layout` in the order they keep their room when the
    // window is too small for all of them: `focus`, the tabs in `first`,
    // then the tabs you were on most recently, `just_left` (the tab with
    // the keys now, which a drop takes from it) before them all.
    fn keep(
        &self,
        layout: &Layout<usize>,
        focus: usize,
        first: &[usize],
        just_left: Option<usize>,
    ) -> Vec<usize> {
        let mut keep = vec![focus];
        let place = |index: &usize| layout.shown.iter().position(|i| i == index);
        keep.extend(first.iter().chain(&just_left).filter_map(place));
        let mut rest: Vec<(usize, Instant)> = (layout.shown.iter().enumerate())
            .filter_map(|(p, &i)| Some((p, self.tabs.get(i)?.left?)))
            .collect();
        rest.sort_by_key(|&(_, left)| std::cmp::Reverse(left));
        keep.extend(rest.into_iter().map(|(p, _)| p));
        let mut seen = HashSet::new();
        keep.retain(|p| seen.insert(*p));
        keep
    }

    // The tab of the pane on screen at `at` in `area`, which a drop there
    // lands beside or in.
    fn pane_under(&self, now: &Layout<usize>, area: spaces::Rect, at: (f32, f32)) -> Option<usize> {
        let (place, _) = spaces::zone_at(&self.drawn_in(now, area), area, at)?;
        now.shown.get(place).copied()
    }

    // The panes letting go of `picked` at `aim` would leave on screen, in a
    // pane area of `area` with panes at least `min`: the landing layout,
    // and where each of its panes it shows is. The dropped tab, the pane it
    // lands beside and the one you were in stay in sight.
    pub fn landing_fitted(
        &self,
        picked: &[usize],
        aim: Aim,
        area: spaces::Rect,
        min: (f32, f32),
    ) -> Option<(Layout<usize>, spaces::Drawn)> {
        let after = self.landing(picked, aim)?;
        let first: Vec<usize> = match (aim, picked) {
            (Aim::Panes { area: on, at }, [one]) => {
                let by = self.shown().and_then(|now| self.pane_under(&now, on, at));
                std::iter::once(*one).chain(by).collect()
            }
            (Aim::Panes { .. }, many) => many.to_vec(),
            (Aim::Sidebar, _) => vec![self.active],
        };
        let focus = (after.shown.iter())
            .position(|i| first.first() == Some(i))
            .unwrap_or(0);
        let keep = self.keep(&after, focus, &first, Some(self.active));
        let drawn = spaces::fitted(&after.columns, &keep, area, min.0, min.1, false);
        Some((after, drawn))
    }

    // The layout letting go of `picked` (tabs by index, in sidebar order)
    // at `aim` would leave, or none when it would change nothing. The
    // drag's preview draws this and `land` does it, so the two never
    // disagree: one tab goes where spaces::drop_at says, two to four fill a
    // fresh layout side by side, and a pane held over the sidebar leaves
    // the split.
    pub fn landing(&self, picked: &[usize], aim: Aim) -> Option<Layout<usize>> {
        let now = self.shown()?;
        let here = |i: &usize| *i < self.tabs.len() && self.space_of(*i) == self.space;
        if picked.is_empty() || !picked.iter().all(here) {
            return None;
        }
        let after = match (aim, picked) {
            (Aim::Sidebar, [one]) => {
                let mut after = now.clone();
                after.close(after.shown.iter().position(|i| i == one)?)?;
                after
            }
            (Aim::Panes { area, at }, [one]) => {
                let drawn = self.drawn_in(&now, area);
                return spaces::drop_in(&now, &drawn, area, at, one);
            }
            (Aim::Panes { .. }, many) => Layout::side_by_side(many.to_vec())?,
            (Aim::Sidebar, _) => return None,
        };
        (after != now).then_some(after)
    }

    // Lets go of `picked` at `aim`, as `landing` previewed. The keys go
    // with the dropped tab, or to the first of several; a pane let go over
    // the sidebar leaves them where they were unless they were in it.
    pub fn land(&mut self, picked: &[usize], aim: Aim) -> bool {
        if self.landing(picked, aim).is_none() {
            return false;
        }
        let before = self.active;
        let landed = match (aim, picked) {
            (Aim::Sidebar, &[one]) => return self.close_pane_of(one),
            (Aim::Panes { area, at }, &[one]) => {
                let now = self.shown();
                let by = (now.as_ref()).and_then(|now| self.pane_under(now, area, at));
                let drawn = now.map(|now| self.drawn_in(&now, area)).unwrap_or_default();
                let dropped = self.world().drop_in(area, &drawn, at, one);
                if dropped {
                    let id = |i: usize| self.tabs.get(i).map(|t| t.id);
                    self.beside = id(one).zip(by.and_then(id));
                }
                dropped
            }
            (Aim::Panes { .. }, many) => self.world().side_by_side(many),
            (Aim::Sidebar, _) => false,
        };
        if landed {
            self.zoomed = false;
            self.focus_moved(before);
        }
        landed
    }

    // Where each pane of `now` is drawn in `area`, as the last frame drew
    // them: every pane at its place before anything is laid out.
    fn drawn_in(&self, now: &Layout<usize>, area: spaces::Rect) -> Vec<(usize, spaces::Rect)> {
        match &self.room {
            Some(room) => self.fitted(now, area, room.min),
            None => spaces::rects(&now.columns, area)
                .into_iter()
                .enumerate()
                .collect(),
        }
    }

    // The keys stay with the tab that had them.
    pub fn swap_panes(&mut self, a: usize, b: usize) -> bool {
        self.world().swap(a, b)
    }

    // What the focus ring is around (Fx::ring): the tab with the keys and
    // the place of its pane. Either changing makes the ring glide.
    pub fn ring_holder(&self) -> (u64, usize) {
        (self.tab().map_or(0, |t| t.id), self.focused_place())
    }

    // Every tab you can see now (in_sight), for what moves only while it
    // is seen, like the spinners.
    pub fn tabs_in_sight(&self) -> Vec<&Tab> {
        (0..self.tabs.len())
            .filter(|&i| self.in_sight(i))
            .map(|i| &self.tabs[i])
            .collect()
    }

    // The pane `side` of the focused one, if there is one.
    pub fn neighbor_place(&self, side: Side) -> Option<usize> {
        spaces::neighbor(self.columns(), self.focused_place(), side)
    }

    // The keys go to the tab in that pane. Only the KENNEL_DEMO steps and
    // tests ask for it.
    #[cfg(any(test, debug_assertions))]
    pub fn focus_place(&mut self, place: usize) -> bool {
        match self.shown().and_then(|l| l.shown.get(place).copied()) {
            Some(index) => self.focus(index),
            None => false,
        }
    }

    // A divider moved; `at` is a share of the pane area, `min` the least a
    // pane keeps as a share of it.
    pub fn drag_line(&mut self, line: Line, at: f32, min: f32) {
        let space = self.space;
        spaces::drag_line(&mut self.spaces[space].columns, line, at, min);
    }

    pub fn even_line(&mut self, line: Line) {
        let space = self.space;
        spaces::even_line(&mut self.spaces[space].columns, line);
    }

    // The keys moved from the tab at `before` to the active one, as
    // `focus` moves them.
    fn focus_moved(&mut self, before: usize) {
        if before == self.active {
            return;
        }
        if let Some(tab) = self.tabs.get_mut(before) {
            tab.quiet_since = Instant::now();
            tab.left = Some(tab.quiet_since);
        }
        if let Some(tab) = self.tabs.get_mut(self.active) {
            tab.unseen = false;
            let id = tab.id;
            self.nudges.opened(id);
        }
    }
}

mod named;
pub use named::{AccountRow, Other};

#[cfg(test)]
mod accounts_tests;
#[cfg(test)]
mod daily_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn a_pasted_name_loses_what_would_not_draw() {
        let mut k = kennel(&["api"]);
        let id = k.tabs[0].id;
        k.rename(id, " web\u{202E}\x1b[1m app ");
        assert_eq!(k.tabs[0].spec.name.as_deref(), Some("web app"));
    }

    #[test]
    fn a_run_stops_starting_when_it_prints_or_stays_quiet() {
        assert!(starting(false, false));
        assert!(!starting(true, false));
        // Quiet past its grace: drawn as running, though not started.
        assert!(!starting(false, true));
        assert!(!starting(true, true));
    }

    fn kennel(names: &[&str]) -> Kennel {
        let missing = PathBuf::from("/nonexistent/kennel-state");
        let (mut k, _) = Kennel::load(missing, "/home/me".into(), "/".into());
        for name in names {
            k.insert(spec(name), None);
        }
        k
    }

    fn spec(name: &str) -> TabSpec {
        TabSpec {
            chosen_account: None,
            resume: None,
            name: Some(name.to_string()),
            cwd: format!("/home/me/{name}").into(),
            provider: Provider::Shell,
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
        }
    }

    fn session(provider: Provider, config: &str) -> Session {
        Session {
            provider,
            id: "aaaa".into(),
            cwd: "/".into(),
            title: String::new(),
            modified: SystemTime::now(),
            config: config.into(),
            path: "/".into(),
            headless: false,
            version: None,
        }
    }

    const FROM: &str = "0b5c8f9e-1111-4222-8333-444455556666";

    // A claude session in a folder that is there, last written an hour ago.
    fn forkable(cwd: &Path, config: &Path) -> Session {
        Session {
            id: FROM.into(),
            cwd: cwd.into(),
            title: "fix the parser".into(),
            modified: SystemTime::now() - Duration::from_secs(3600),
            ..session(Provider::Claude, &config.to_string_lossy())
        }
    }

    #[test]
    fn a_tab_says_its_account_once_a_folder_sets_another() {
        let mut k = kennel(&["loose"]);
        let work = k.new_folder("work");
        let claude = |k: &Kennel, folder: Option<&str>| {
            let mut spec = spec("t");
            spec.provider = Provider::Claude;
            spec.folder = folder.map(str::to_string);
            k.tab_account(&Tab::new(0, spec)).map(|l| (l.name, l.own))
        };
        assert_eq!(claude(&k, Some(&work)), None);
        let mut env = BTreeMap::new();
        env.insert(
            "CLAUDE_CONFIG_DIR".to_string(),
            "/srv/claude-work".to_string(),
        );
        k.set_folder_env(&work, env);
        // The labels follow the folders without being told.
        assert_eq!(claude(&k, Some(&work)), Some(("work".into(), false)));
        assert_eq!(claude(&k, None), Some(("default".into(), true)));
        k.set_folder_account(&work, "  acme ");
        assert_eq!(claude(&k, Some(&work)), Some(("acme".into(), false)));
        k.set_folder_account(&work, " ");
        assert_eq!(claude(&k, Some(&work)), Some(("work".into(), false)));
        // A shell or a custom agent has no account to show.
        assert_eq!(k.tab_account(&k.tabs[0]), None);
        let mut custom = spec("c");
        custom.agent = Some("my-agent".into());
        custom.folder = Some(work.clone());
        assert_eq!(k.tab_account(&Tab::new(1, custom)), None);
    }

    #[test]
    fn an_awake_tab_says_the_account_it_started_on() {
        let tmp = tempfile::tempdir().unwrap();
        let mut k = kennel(&[]);
        let work = k.new_folder("work");
        // Whole paths on every system: on Windows /srv has no drive.
        let at = |name: &str| tmp.path().join(name).to_string_lossy().into_owned();
        let mut env = BTreeMap::new();
        env.insert("CLAUDE_CONFIG_DIR".to_string(), at("claude-work"));
        k.set_folder_env(&work, env.clone());
        let mut s = spec("t");
        s.provider = Provider::Claude;
        s.cwd = tmp.path().to_path_buf();
        s.folder = Some(work.clone());
        let index = k.insert(s, None);
        let launch = k.launch(index, true).unwrap();
        let name = |k: &Kennel| k.tab_account(&k.tabs[index]).map(|l| (l.name, l.own));
        let work_label = Some(("work".to_string(), false));
        k.tabs[index].status = Status::Holding {
            launch: Box::new(launch),
            since: Instant::now(),
            _ticket: crate::undo::Ticket::detached(),
        };
        assert_eq!(name(&k), work_label);

        // Dragged out of its folder, it still spends the work plan.
        k.tabs[index].spec.folder = None;
        assert_eq!(name(&k), work_label);
        // Its folder's variables changed, or gone altogether: still the
        // account it started on, by the name it had then, unless the
        // folder's new account goes by that name now.
        k.tabs[index].spec.folder = Some(work.clone());
        env.insert("CLAUDE_CONFIG_DIR".to_string(), at("other"));
        k.set_folder_env(&work, env);
        assert_eq!(name(&k), Some(("work 2".to_string(), false)));
        k.set_folder_env(&work, BTreeMap::new());
        assert_eq!(name(&k), work_label);
        // A new tab in the folder would start on kennel's own, which says
        // so while that tab runs on another.
        assert_eq!(
            k.account_label(Place::at(Some(&work)), Provider::Claude)
                .map(|l| l.own),
            Some(true)
        );

        // Asleep, it says the account it will start on.
        k.tabs[index].status = Status::Sleeping;
        assert_eq!(name(&k), None);
    }

    #[test]
    fn a_folder_asked_for_by_name_is_found_or_made_once() {
        let mut k = kennel(&["other"]);
        let work = k.new_folder("Work");
        let api = k.new_folder("api");
        assert_eq!(k.folder_named("Work"), work);
        assert_eq!(k.folder_named(" work "), work);
        assert_eq!(k.folder_named("api"), api);
        let made = k.folder_named("Acme");
        assert_eq!(k.folder(&made).unwrap().name, "Acme");
        assert_eq!(k.folder_named("acme"), made);
        assert_eq!(k.folders.len(), 3);
    }

    #[test]
    fn a_fork_gets_its_own_id_and_keeps_its_origin_until_it_is_written() {
        let tmp = tempfile::tempdir().unwrap();
        let claude = tmp.path().join("claude-work");
        let mut k = kennel(&["other"]);
        let work = k.new_folder("work");
        let mut env = BTreeMap::new();
        env.insert(
            "CLAUDE_CONFIG_DIR".to_string(),
            claude.display().to_string(),
        );
        k.set_folder_env(&work, env);
        let s = forkable(tmp.path(), &claude);

        let index = k.fork(&s, None);
        assert_eq!(k.active, index);
        let tab = &k.tabs[index];
        let id = tab.spec.session.clone().unwrap();
        assert!(launch::is_session_id(&id) && id != FROM, "{id}");
        assert_eq!(tab.spec.forked_from.as_deref(), Some(FROM));
        assert_eq!(tab.spec.provider, Provider::Claude);
        assert_eq!(tab.spec.cwd, tmp.path());
        // In the folder whose account has the session, so claude finds it.
        assert_eq!(tab.spec.folder.as_deref(), Some(work.as_str()));
        assert_eq!(tab.spec.note.as_deref(), Some("Forked from fix the parser"));
        assert_eq!(tab.title.as_deref(), Some("fix the parser"));

        // Started, it is a copy of the original under its own id, with the
        // folder's account.
        let fork = [
            "--resume",
            FROM,
            "--fork-session",
            "--session-id",
            id.as_str(),
        ];
        let launch = k.launch(index, false).unwrap();
        assert_eq!(launch.args, fork);
        let var = (
            "CLAUDE_CONFIG_DIR".to_string(),
            claude.display().to_string(),
        );
        assert!(launch.env.contains(&var), "{:?}", launch.env);
        // Started again before claude wrote anything: a copy again.
        assert_eq!(k.launch(index, false).unwrap().args, fork);
        assert_eq!(k.tabs[index].spec.forked_from.as_deref(), Some(FROM));

        // Once claude has written the fork, the tab resumes it and forgets
        // the original.
        let project = claude.join("projects").join("-tmp-x");
        fs::create_dir_all(&project).unwrap();
        fs::write(project.join(format!("{id}.jsonl")), "{}\n").unwrap();
        assert_eq!(
            k.launch(index, false).unwrap().args,
            ["--resume", id.as_str()]
        );
        assert_eq!(k.tabs[index].spec.forked_from, None);

        // A new session in a fork's tab is not a fork.
        let index = k.fork(&s, None);
        let launch = k.launch(index, true).unwrap();
        assert!(!launch.args.iter().any(|a| a == "--fork-session"));
        assert_eq!(k.tabs[index].spec.forked_from, None);
    }

    #[test]
    fn forking_asks_first_only_when_another_terminal_may_be_writing() {
        let tmp = tempfile::tempdir().unwrap();
        let mut k = kennel(&[]);
        let config = k.roots(Place::at(None)).claude;
        let s = forkable(tmp.path(), &config);
        assert_eq!(k.fork_check(&s), ForkCheck::Go);

        let live = Session {
            modified: SystemTime::now(),
            ..s.clone()
        };
        assert_eq!(k.fork_check(&live), ForkCheck::Ask);
        // Its own tab is here: only the original is read, so no question.
        let mut mine = spec("mine");
        mine.provider = Provider::Claude;
        mine.session = Some(FROM.into());
        k.insert(mine, None);
        assert_eq!(k.fork_check(&live), ForkCheck::Go);

        let refused = |s: &Session| match k.fork_check(s) {
            ForkCheck::Refuse(why) => why,
            other => panic!("{other:?}"),
        };
        let gone = Session {
            cwd: tmp.path().join("gone"),
            ..s.clone()
        };
        assert!(refused(&gone).ends_with("gone isn't there any more"));
        let codex = Session {
            provider: Provider::Codex,
            ..s.clone()
        };
        assert_eq!(refused(&codex), "Only claude sessions can be forked");
        let odd = Session {
            id: "--help".into(),
            ..s
        };
        assert_eq!(refused(&odd), "Only claude sessions can be forked");
    }

    #[test]
    fn a_new_session_that_never_ran_starts_new_again_with_its_task() {
        let task = || Some("fix the login test".to_string());
        let mut tab = Tab::new(1, spec("api"));
        assert_eq!(tab.starts_new(false, None), (false, None));
        assert_eq!(tab.starts_new(true, task()), (true, task()));
        tab.spec.not_run = Some(kennel::state::NotRun { task: task() });
        // Woken, as after a sleep or a restart: new, with its task.
        assert_eq!(tab.starts_new(false, None), (true, task()));
        // Started new on purpose: only what was asked with that.
        assert_eq!(tab.starts_new(true, None), (true, None));
        tab.spec.not_run = Some(kennel::state::NotRun::default());
        assert_eq!(tab.starts_new(false, None), (true, None));
    }

    #[test]
    fn a_session_opens_where_its_account_is() {
        let mut k = kennel(&[]);
        let work = k.new_folder("work");
        let mut env = BTreeMap::new();
        env.insert(
            "CLAUDE_CONFIG_DIR".to_string(),
            "~/.claude-work".to_string(),
        );
        k.set_folder_env(&work, env);
        let plain = k.new_folder("plain");
        let default = k.roots(Place::at(None));
        assert_eq!(k.accounts().len(), 2);
        assert_eq!(k.accounts()[1].claude, Path::new("/home/me/.claude-work"));

        let theirs = session(Provider::Claude, "/home/me/.claude-work");
        assert_eq!(k.place_for(&theirs, None).folder, Some(work.clone()));
        assert_eq!(
            k.place_for(&theirs, Some(plain.clone())).folder,
            Some(work.clone())
        );
        let mine = session(Provider::Claude, &default.claude.to_string_lossy());
        assert_eq!(k.place_for(&mine, Some(plain.clone())).folder, Some(plain));
        assert_eq!(k.place_for(&mine, Some(work.clone())).folder, None);
        // The work folder only moves claude; its codex is everyone's.
        let codex = session(Provider::Codex, &default.codex.to_string_lossy());
        assert_eq!(k.place_for(&codex, Some(work.clone())).folder, Some(work));
    }

    #[test]
    fn a_tab_whose_agent_is_gone_fails_with_a_way_out() {
        let mut k = kennel(&[]);
        let mut tab = spec("x");
        tab.cwd = "/".into();
        tab.agent = Some("opencode".into());
        k.insert(tab, None);
        assert!(k.launch(0, false).is_none());
        let Status::Failed(message) = &k.tabs[0].status else {
            panic!("tab did not fail");
        };
        assert!(message.contains("no agent called opencode"), "{message}");
    }

    fn names(k: &Kennel) -> Vec<String> {
        k.tabs.iter().map(Tab::name).collect()
    }

    // Names with their folder's name in front: "work/a".
    fn layout(k: &Kennel) -> Vec<String> {
        k.tabs
            .iter()
            .map(
                |t| match t.spec.folder.as_deref().and_then(|f| k.folder(f)) {
                    Some(f) => format!("{}/{}", f.name, t.name()),
                    None => t.name(),
                },
            )
            .collect()
    }

    fn id_of(k: &Kennel, name: &str) -> u64 {
        k.tabs.iter().find(|t| t.name() == name).unwrap().id
    }

    #[test]
    fn placing_tabs_in_folders_keeps_them_together() {
        let mut k = kennel(&["a", "b", "c", "d"]);
        let work = k.new_folder("work");
        let (a, c, d) = (id_of(&k, "a"), id_of(&k, "c"), id_of(&k, "d"));
        assert!(k.place(c, Some(work.clone()), None));
        assert!(k.place(a, Some(work.clone()), Some(c)));
        assert_eq!(layout(&k), ["work/a", "work/c", "b", "d"]);
        assert_eq!(k.tabs[k.active].name(), "d");
        assert!(!k.place(a, Some(work.clone()), Some(c)));
        assert!(k.would_place_all(&[d], None, Some(id_of(&k, "b"))));
        assert!(!k.would_place_all(&[d], None, None));
    }

    #[test]
    fn a_selection_moves_together_and_keeps_its_order() {
        let mut k = kennel(&["a", "b", "c", "d", "e"]);
        let work = k.new_folder("work");
        let [a, b, c, d, e] = ["a", "b", "c", "d", "e"].map(|n| id_of(&k, n));
        k.place(e, Some(work.clone()), None);
        // Into the folder, before e, in the sidebar's order.
        assert!(k.would_place_all(&[b, d], Some(work.clone()), Some(e)));
        assert!(k.place_all(&[b, d], Some(work.clone()), Some(e)));
        assert_eq!(layout(&k), ["work/b", "work/d", "work/e", "a", "c"]);
        assert!(!k.would_place_all(&[b, d], Some(work.clone()), Some(e)));
        assert!(!k.place_all(&[b, d], Some(work.clone()), Some(e)));
        // Out of it again, to the end of the loose tabs.
        assert!(k.place_all(&[d, e], None, None));
        assert_eq!(layout(&k), ["work/b", "a", "c", "d", "e"]);
        // Before a loose tab, and a tab closed meanwhile is passed over.
        assert!(k.place_all(&[b, 999, d], None, Some(a)));
        assert_eq!(layout(&k), ["b", "d", "a", "c", "e"]);
        // Pinned in one go, before the pinned tab there.
        assert!(k.pin(c, None));
        assert!(k.would_pin_all(&[a, e], Some(c)));
        assert!(k.pin_all(&[a, e], Some(c)));
        assert_eq!(pins(&k), ["*a", "*e", "*c", "b", "d"]);
        assert!(!k.would_pin_all(&[a, e], Some(c)));
        assert!(!k.would_place_all(&[999], None, None));
    }

    // Pinned tabs with a * in front.
    fn pins(k: &Kennel) -> Vec<String> {
        layout(k)
            .into_iter()
            .zip(&k.tabs)
            .map(|(name, t)| {
                if t.spec.pinned {
                    format!("*{name}")
                } else {
                    name
                }
            })
            .collect()
    }

    #[test]
    fn pinning_puts_tabs_on_top_and_unpinning_puts_them_back() {
        let mut k = kennel(&["a", "b", "c", "d"]);
        let work = k.new_folder("work");
        let [a, b, c, d] = ["a", "b", "c", "d"].map(|n| id_of(&k, n));
        k.place(a, Some(work.clone()), None);
        k.place(b, Some(work.clone()), None);
        k.place(c, Some(work.clone()), None);
        assert_eq!(pins(&k), ["work/a", "work/b", "work/c", "d"]);
        assert!(k.pin(b, None));
        assert!(k.pin(d, None));
        assert_eq!(pins(&k), ["*work/b", "*d", "work/a", "work/c"]);
        // The active tab follows its tab, and pinning again does nothing.
        assert_eq!(k.tabs[k.active].name(), "d");
        assert!(!k.pin(d, None));
        // Pinned tabs reorder among themselves, before a pinned tab.
        assert!(k.would_pin_all(&[d], Some(b)));
        assert!(k.pin(d, Some(b)));
        assert_eq!(pins(&k), ["*d", "*work/b", "work/a", "work/c"]);
        // Back where it was, between a and c, and d to the loose tabs.
        assert!(k.unpin(b));
        assert!(k.unpin(d));
        assert!(!k.unpin(d));
        assert_eq!(pins(&k), ["work/a", "work/b", "work/c", "d"]);
        // Dropped into a folder, a pinned tab is pinned no more.
        k.pin(d, None);
        assert!(k.place(d, Some(work.clone()), None));
        assert_eq!(pins(&k), ["work/a", "work/b", "work/c", "work/d"]);
    }

    #[test]
    fn pinned_tabs_stay_in_sight_and_move_among_themselves() {
        let mut k = kennel(&["a", "b", "c"]);
        let work = k.new_folder("work");
        let [a, b, c] = ["a", "b", "c"].map(|n| id_of(&k, n));
        k.place(a, Some(work.clone()), None);
        k.place(b, Some(work.clone()), None);
        k.pin(a, None);
        k.toggle_folder(&work);
        k.hide_asleep = true;
        k.focus(k.index_of(c).unwrap());
        // a sleeps in a folded folder but is pinned: still on show, and
        // not counted as the folder's.
        assert_eq!(pins(&k), ["*work/a", "work/b", "c"]);
        assert!(!k.hidden(0) && k.hidden(1));
        assert_eq!(k.hidden_asleep(), 0);
        assert_eq!(k.in_folder(&work).count(), 1);
        assert_eq!(k.nth_visible(0, false), Some(0));
        // Moves stop at the pinned group's edge both ways.
        assert!(!k.can_move(0, true) && !k.can_move(0, false));
        k.focus(0);
        assert!(!k.move_tab(1));
        k.pin(c, None);
        assert!(k.can_move(0, true));
        assert!(k.move_tab(1));
        assert_eq!(pins(&k), ["*c", "*work/a", "work/b"]);
        // A new tab made from a pinned one goes in its folder, not the pins.
        let mut new = spec("e");
        new.folder = Some(work.clone());
        assert_eq!(k.insert(new, None), 3);
        assert_eq!(pins(&k), ["*c", "*work/a", "work/b", "work/e"]);
    }

    #[test]
    fn notes_trim_and_an_empty_one_clears() {
        let mut k = kennel(&["a"]);
        let a = id_of(&k, "a");
        k.set_note(a, "  waiting on ci  ");
        assert_eq!(k.tabs[0].spec.note.as_deref(), Some("waiting on ci"));
        k.set_note(a, "   ");
        assert_eq!(k.tabs[0].spec.note, None);
        k.set_note(a, "two\nlines\t and\x07 a bell");
        assert_eq!(k.tabs[0].spec.note.as_deref(), Some("two lines and a bell"));
        k.set_note(a, &"ab ".repeat(100));
        let long = k.tabs[0].spec.note.clone().unwrap();
        assert_eq!(long.chars().count(), NOTE_MAX);
        assert_eq!(tidy_note("\x1b\n"), None);
    }

    #[test]
    fn new_tabs_join_the_folder_they_are_made_in() {
        let mut k = kennel(&["a", "b"]);
        let work = k.new_folder("work");
        k.place(id_of(&k, "a"), Some(work.clone()), None);
        k.focus(0);
        let mut joined = spec("c");
        joined.folder = Some(work.clone());
        k.insert(joined, None);
        assert_eq!(layout(&k), ["work/a", "work/c", "b"]);
        let fun = k.new_folder("fun");
        let mut other = spec("e");
        other.folder = Some(fun);
        assert_eq!(k.insert(other, None), 2);
        assert_eq!(layout(&k), ["work/a", "work/c", "fun/e", "b"]);
    }

    #[test]
    fn collapsed_folders_hide_all_but_the_active_tab() {
        let mut k = kennel(&["a", "b", "c"]);
        let work = k.new_folder("work");
        k.place(id_of(&k, "a"), Some(work.clone()), None);
        k.place(id_of(&k, "b"), Some(work.clone()), None);
        k.toggle_folder(&work);
        assert_eq!(names(&k), ["a", "b", "c"]);
        assert_eq!(k.tabs[k.active].name(), "c");
        assert_eq!(k.neighbor(1), None);
        assert_eq!(k.nth_visible(0, false), Some(2));
        k.focus(0);
        assert!(!k.hidden(0) && k.hidden(1));
        assert_eq!(k.neighbor(1), Some(2));
    }

    #[test]
    fn hiding_sleeping_tabs_keeps_the_active_one_and_the_news() {
        let mut k = kennel(&["a", "b", "c", "d"]);
        let work = k.new_folder("work");
        k.place(id_of(&k, "a"), Some(work.clone()), None);
        k.focus(1);
        // Nothing is hidden until asked, and asking hides every sleeping
        // tab but the one you're on.
        assert_eq!(k.hidden_asleep(), 0);
        assert!(!k.folder_asleep(&work));
        k.hide_asleep = true;
        assert_eq!(
            (0..4).map(|i| k.hidden(i)).collect::<Vec<_>>(),
            [true, false, true, true]
        );
        assert_eq!(k.hidden_asleep(), 3);
        assert!(k.folder_asleep(&work));
        // alt+j and ctrl+1 skip them like they skip a folded folder.
        assert_eq!(k.neighbor(1), None);
        assert_eq!(k.nth_visible(0, false), Some(1));
        // A failed start and an unseen finish keep their rows.
        k.tabs[2].status = Status::Failed("gone".into());
        k.tabs[3].status = Status::Exited {
            code: 0,
            last_lines: Vec::new(),
        };
        k.tabs[3].unseen = true;
        assert!(!k.hidden(2) && !k.hidden(3));
        assert_eq!(k.hidden_asleep(), 1);
        assert_eq!(k.neighbor(1), Some(2));
        // A folded folder's tabs are out of sight already: not counted, and
        // an empty folder is not asleep.
        k.toggle_folder(&work);
        assert_eq!(k.hidden_asleep(), 0);
        assert!(k.hidden(0));
        let empty = k.new_folder("empty");
        assert!(!k.folder_asleep(&empty));
        // Going to a hidden tab shows it again, and its folder wakes up.
        k.toggle_folder(&work);
        k.focus(0);
        assert!(!k.hidden(0) && k.hidden(1));
        assert!(!k.folder_asleep(&work));
    }

    #[test]
    fn moving_a_tab_jumps_over_hidden_ones() {
        let mut k = kennel(&["a", "b", "c", "d"]);
        k.hide_asleep = true;
        // A failed start keeps its row like a running tab does.
        k.tabs[0].status = Status::Failed("gone".into());
        k.tabs[3].status = Status::Failed("gone".into());
        k.focus(0);
        // b and c sleep out of sight, so one press puts a below d.
        assert!(k.move_tab(1));
        assert_eq!(names(&k), ["b", "c", "d", "a"]);
        assert_eq!(k.tabs[k.active].name(), "a");
        // And one press back puts it above d again.
        assert!(k.move_tab(-1));
        assert_eq!(names(&k), ["b", "c", "a", "d"]);
        // With nothing hidden it moves one place at a time.
        k.hide_asleep = false;
        assert!(k.move_tab(-1));
        assert_eq!(names(&k), ["b", "a", "c", "d"]);
    }

    #[test]
    fn deleting_a_folder_keeps_its_tabs() {
        let mut k = kennel(&["a", "b", "c"]);
        let work = k.new_folder("work");
        k.place(id_of(&k, "c"), Some(work.clone()), None);
        k.rename_folder(&work, "  ");
        assert_eq!(k.folder(&work).unwrap().name, "work");
        assert_eq!(k.delete_folder(&work), (1, 0, 0));
        assert_eq!(names(&k), ["c", "a", "b"]);
        assert_eq!(k.tabs[k.active].name(), "c");
        assert!(k.folders.is_empty());
        // A pinned tab in it is counted apart: the folder never showed it.
        let fun = k.new_folder("fun");
        k.place(id_of(&k, "a"), Some(fun.clone()), None);
        k.place(id_of(&k, "b"), Some(fun.clone()), None);
        assert!(k.pin(id_of(&k, "b"), None));
        assert_eq!(k.delete_folder(&fun), (1, 1, 0));
        assert!(k.tabs.iter().all(|t| t.spec.folder.is_none()));
    }

    #[test]
    fn a_deleted_folder_comes_back_as_it_was() {
        let mut k = kennel(&["a", "b", "c", "d"]);
        let (work, api) = (k.new_folder("work"), k.new_folder("api"));
        k.place(id_of(&k, "a"), Some(work.clone()), None);
        k.place(id_of(&k, "b"), Some(api.clone()), None);
        assert!(k.place_folder(&api, &FolderAt::Into(work.clone())));
        k.place(id_of(&k, "c"), Some(work.clone()), None);
        assert!(k.pin(id_of(&k, "c"), None));
        let i = k.folder_index(&work).unwrap();
        k.folders[i]
            .env
            .insert("CLAUDE_CONFIG_DIR".into(), "~/.claude-work".into());
        let (shown, before) = (layout(&k), k.placing());
        k.delete_folder(&work);
        let after = k.placing();
        assert_ne!(before, after);
        assert!(k.undelete_folder(&before, &after));
        assert_eq!(k.placing(), before);
        assert_eq!(layout(&k), shown);
        assert_eq!(k.folder(&work).unwrap().env.len(), 1);
        // Once the sidebar changed, it stays as it is.
        k.delete_folder(&work);
        let after = k.placing();
        k.place(id_of(&k, "d"), Some(api.clone()), None);
        let moved = k.placing();
        assert!(!k.undelete_folder(&before, &after));
        assert_eq!(k.placing(), moved);
    }

    #[test]
    fn moving_a_folder_moves_its_tabs() {
        let mut k = kennel(&["a", "b"]);
        let (work, fun) = (k.new_folder("work"), k.new_folder("fun"));
        k.place(id_of(&k, "a"), Some(work.clone()), None);
        k.place(id_of(&k, "b"), Some(fun.clone()), None);
        assert!(k.place_folder(&fun, &FolderAt::Top(0)));
        assert_eq!(layout(&k), ["fun/b", "work/a"]);
        assert!(!k.place_folder(&fun, &FolderAt::Top(0)));
    }

    #[test]
    fn a_tab_can_sit_between_folders_and_new_ones_join_it() {
        let mut k = kennel(&["a", "b", "c"]);
        let (work, fun) = (k.new_folder("work"), k.new_folder("fun"));
        k.place(id_of(&k, "a"), Some(work.clone()), None);
        k.place(id_of(&k, "b"), Some(fun.clone()), None);
        let c = id_of(&k, "c");
        assert!(k.place(c, Group::Loose(Some(fun.clone())), None));
        assert_eq!(layout(&k), ["work/a", "c", "fun/b"]);
        assert!(!k.would_place_all(&[c], Group::Loose(Some(fun.clone())), None));
        assert!(k.would_place_all(&[c], None, None));
        // A tab made while c is open goes right after it, between the folders.
        k.focus(1);
        k.insert(spec("d"), None);
        assert_eq!(layout(&k), ["work/a", "c", "d", "fun/b"]);
        // A folder dropped between them splits them.
        assert_eq!(
            k.top_level(),
            [
                Top::Folder(work.clone()),
                Top::Tab(1),
                Top::Tab(2),
                Top::Folder(fun.clone())
            ]
        );
        assert!(k.place_folder(&fun, &FolderAt::Top(2)));
        assert_eq!(layout(&k), ["work/a", "c", "fun/b", "d"]);
        // Pinning and unpinning puts it back between the folders.
        let d = id_of(&k, "d");
        assert!(k.pin(d, None));
        assert!(k.unpin(d));
        assert_eq!(layout(&k), ["work/a", "c", "fun/b", "d"]);
        assert!(k.pin(c, None));
        assert!(k.unpin(c));
        assert_eq!(layout(&k), ["work/a", "c", "fun/b", "d"]);
    }

    #[test]
    fn folders_inside_folders_fold_move_and_delete_without_losing_anything() {
        let mut k = kennel(&["a", "b", "c", "d"]);
        let (work, api, fun) = (
            k.new_folder("work"),
            k.new_folder("api"),
            k.new_folder("fun"),
        );
        assert!(k.place_folder(&api, &FolderAt::Into(work.clone())));
        assert!(!k.place_folder(&work, &FolderAt::Into(api.clone())));
        k.place(id_of(&k, "a"), Some(work.clone()), None);
        k.place(id_of(&k, "b"), Some(api.clone()), None);
        k.place(id_of(&k, "c"), Some(fun.clone()), None);
        assert_eq!(layout(&k), ["work/a", "api/b", "fun/c", "d"]);
        assert_eq!(
            (k.in_tree(&work).count(), k.in_folder(&work).count()),
            (2, 1)
        );
        let at = |k: &Kennel, name: &str| k.index_of(id_of(k, name)).unwrap();
        assert_eq!(k.tab_depth(at(&k, "b")), 2);
        // Folding work hides api's tabs too, all but the active one.
        k.focus(at(&k, "d"));
        k.toggle_folder(&work);
        assert!(k.hidden(at(&k, "a")) && k.hidden(at(&k, "b")));
        assert!(k.shut(k.folder_index(&api).unwrap(), false));
        k.focus(at(&k, "b"));
        assert!(!k.hidden(at(&k, "b")));
        k.toggle_folder(&work);
        // Up and down go past one thing at the top level; a folder alone
        // in its folder has nowhere to go.
        assert_eq!(k.folder_step(&fun, false), Some(FolderAt::Top(0)));
        assert_eq!(k.folder_step(&fun, true), Some(FolderAt::Top(2)));
        assert_eq!(k.folder_step(&work, false), None);
        assert_eq!(k.folder_step(&api, true), None);
        // Out of work, right under it.
        let out = k.folder_out(&api).unwrap();
        assert!(k.place_folder(&api, &out));
        assert_eq!(k.depth(k.folder_index(&api).unwrap()), 0);
        assert_eq!(layout(&k), ["work/a", "api/b", "fun/c", "d"]);
        assert_eq!(k.folder_out(&api), None);
        // Deleting work keeps its tab and the folder in it where work was.
        assert!(k.place_folder(&api, &FolderAt::Into(work.clone())));
        assert_eq!(k.delete_folder(&work), (1, 0, 1));
        assert_eq!(layout(&k), ["a", "api/b", "fun/c", "d"]);
        assert_eq!(k.depth(k.folder_index(&api).unwrap()), 0);
        // Deleting a folder inside another moves its tabs into that one.
        assert!(k.place_folder(&api, &FolderAt::Into(fun.clone())));
        assert_eq!(layout(&k), ["a", "fun/c", "api/b", "d"]);
        assert_eq!(k.delete_folder(&api), (1, 0, 0));
        assert_eq!(layout(&k), ["a", "fun/c", "fun/b", "d"]);
        assert_eq!(names(&k).len(), 4);
    }

    #[test]
    fn moving_steps_in_and_out_of_folders() {
        let mut k = kennel(&["a", "b"]);
        let work = k.new_folder("work");
        k.place(id_of(&k, "a"), Some(work.clone()), None);
        k.focus(0);
        assert!(k.can_move(0, true));
        assert!(k.move_tab(1));
        assert_eq!(layout(&k), ["a", "b"]);
        assert!(k.move_tab(-1));
        assert_eq!(layout(&k), ["work/a", "b"]);
        // Up once more: out of work, above it, and that is the top.
        assert!(k.can_move(0, false));
        assert!(k.move_tab(-1));
        assert_eq!(layout(&k), ["a", "b"]);
        assert_eq!(k.top_level()[0], Top::Tab(0));
        assert!(!k.can_move(0, false));
        assert!(!k.move_tab(-1));
    }

    #[test]
    fn insert_goes_after_the_active_tab() {
        let mut k = kennel(&["a", "b"]);
        assert_eq!((names(&k), k.active), (vec!["a".into(), "b".into()], 1));
        k.focus(0);
        k.insert(spec("c"), None);
        assert_eq!(
            (names(&k), k.active),
            (vec!["a".into(), "c".into(), "b".into()], 1)
        );
    }

    #[test]
    fn switching_wraps_and_moving_stops_at_the_ends() {
        let mut k = kennel(&["a", "b", "c"]);
        assert_eq!(k.neighbor(1), Some(0));
        assert!(k.focus(0));
        assert_eq!(k.neighbor(-1), Some(2));
        assert!(!k.move_tab(-1));
        assert!(k.move_tab(1));
        assert_eq!(
            (names(&k), k.active),
            (vec!["b".into(), "a".into(), "c".into()], 1)
        );
    }

    #[test]
    fn dragging_keeps_the_active_tab() {
        let mut k = kennel(&["a", "b", "c", "d"]);
        k.focus(1);
        let a = id_of(&k, "a");
        assert!(k.place(id_of(&k, "d"), None, Some(a)));
        assert_eq!(names(&k), ["d", "a", "b", "c"]);
        assert_eq!(k.tabs[k.active].name(), "b");
        assert!(k.place(id_of(&k, "b"), None, None));
        assert_eq!(names(&k), ["d", "a", "c", "b"]);
        assert_eq!(k.active, 3);
    }

    #[test]
    fn remove_keeps_a_valid_active_index() {
        let mut k = kennel(&["a", "b", "c"]);
        let last = k.tabs[2].id;
        assert!(k.remove(last).is_some());
        assert_eq!(k.active, 1);
        let first = k.tabs[0].id;
        k.remove(first);
        assert_eq!((names(&k), k.active), (vec!["b".into()], 0));
    }

    fn index(k: &Kennel, name: &str) -> usize {
        k.index_of(id_of(k, name)).unwrap()
    }

    fn active_name(k: &Kennel) -> String {
        k.tab().unwrap().name()
    }

    #[test]
    fn a_split_shows_a_tab_beside_and_gives_it_the_keys() {
        let mut k = kennel(&["a", "b", "c"]);
        k.focus(index(&k, "a"));
        assert!(k.split_pane(Side::Right, index(&k, "b")));
        assert_eq!(active_name(&k), "b");
        assert_eq!((k.places(), k.focused_place()), (2, 1));
        assert!(k.on_screen(index(&k, "a")) && k.on_screen(index(&k, "b")));
        assert!(!k.on_screen(index(&k, "c")));
        assert_eq!(k.place_of(index(&k, "a")), Some(0));
        // A tab already on screen can't be split in a second time, so no
        // session ever has two panes.
        assert!(!k.split_pane(Side::Down, index(&k, "a")));
        // Showing a tab off screen puts it in the focused pane; the one it
        // replaces goes off screen and keeps its row's place.
        k.focus(index(&k, "c"));
        assert_eq!(k.place_of(index(&k, "c")), Some(1));
        assert!(!k.on_screen(index(&k, "b")));
        // Showing a tab that is in another pane moves the keys there.
        k.focus(index(&k, "a"));
        assert_eq!((active_name(&k), k.focused_place()), ("a".into(), 0));
        assert_eq!(k.place_of(index(&k, "c")), Some(1));
        assert_eq!(k.tabs.len(), 3);
    }

    #[test]
    fn closing_a_pane_keeps_its_tab_and_the_pane_beside_takes_the_keys() {
        let mut k = kennel(&["a", "b", "c"]);
        k.focus(index(&k, "a"));
        k.split_pane(Side::Right, index(&k, "b"));
        k.split_pane(Side::Down, index(&k, "c"));
        assert_eq!(k.places(), 3);
        assert_eq!(active_name(&k), "c");
        assert!(k.close_pane());
        // b, above c, took its room and the keys; c is still a tab.
        assert_eq!((k.places(), active_name(&k)), (2, "b".into()));
        assert!(!k.on_screen(index(&k, "c")));
        assert_eq!(names(&k).len(), 3);
        // Closing the tab in a pane closes the pane with it.
        let a = id_of(&k, "a");
        k.remove(a);
        assert_eq!((k.places(), active_name(&k)), (1, "b".into()));
        // The last pane stays.
        assert!(!k.close_pane());
    }

    #[test]
    fn the_focus_keys_walk_the_panes_and_swapping_keeps_the_keys() {
        let mut k = kennel(&["a", "b", "c"]);
        k.focus(index(&k, "a"));
        k.split_pane(Side::Right, index(&k, "b"));
        k.split_pane(Side::Down, index(&k, "c"));
        // a | b over c, the keys on c.
        assert_eq!(k.neighbor_place(Side::Up), Some(1));
        assert_eq!(k.neighbor_place(Side::Left), Some(0));
        assert_eq!(k.neighbor_place(Side::Right), None);
        assert!(k.focus_place(0));
        assert_eq!(active_name(&k), "a");
        assert!(k.swap_panes(0, 2));
        assert_eq!(active_name(&k), "a");
        assert_eq!(k.focused_place(), 2);
        assert_eq!(k.place_of(index(&k, "c")), Some(0));
    }

    // The pane area of drop_landing_tests: 900 by 600 design px.
    fn panes_at(x: f32, y: f32) -> Aim {
        let area = spaces::Rect {
            x: 0.,
            y: 0.,
            w: 900.,
            h: 600.,
        };
        Aim::Panes { area, at: (x, y) }
    }

    fn shown_names(k: &Kennel) -> Vec<String> {
        let shown = k.shown().map(|l| l.shown).unwrap_or_default();
        shown.iter().map(|&i| k.tabs[i].name()).collect()
    }

    #[test]
    fn a_tab_dropped_where_the_preview_said_lands_there_with_the_keys() {
        let mut k = kennel(&["a", "b", "c", "d"]);
        k.focus(index(&k, "a"));
        // b held over a's right third: a new pane to its right, and the
        // preview is that layout before anything changes.
        let b = index(&k, "b");
        let preview = k.landing(&[b], panes_at(800., 300.)).unwrap();
        assert_eq!(shown_names(&k), ["a"]);
        assert!(k.land(&[b], panes_at(800., 300.)));
        assert_eq!(Some(preview), k.shown());
        assert_eq!(shown_names(&k), ["a", "b"]);
        assert_eq!(active_name(&k), "b");
        // c over the bottom third of b's pane: b's column splits, c below.
        let c = index(&k, "c");
        assert!(k.land(&[c], panes_at(675., 550.)));
        assert_eq!(shown_names(&k), ["a", "b", "c"]);
        assert_eq!(k.columns()[1].split, Some(0.5));
        // d over the middle of a's pane takes a's place; a keeps running,
        // off screen, and keeps its row.
        let d = index(&k, "d");
        assert!(k.land(&[d], panes_at(225., 300.)));
        assert_eq!(shown_names(&k), ["d", "b", "c"]);
        assert!(!k.on_screen(index(&k, "a")));
        assert_eq!(k.tabs.len(), 4);
    }

    #[test]
    fn a_drop_that_changes_nothing_previews_nothing() {
        let mut k = kennel(&["a", "b"]);
        k.focus(index(&k, "a"));
        let a = index(&k, "a");
        // The one pane's own tab, anywhere over it.
        for (x, y) in [(450., 300.), (850., 300.), (10., 300.), (450., 590.)] {
            assert_eq!(k.landing(&[a], panes_at(x, y)), None);
            assert!(!k.land(&[a], panes_at(x, y)));
        }
        // Outside the pane area, or a pane over the sidebar when there is
        // only one, nothing either.
        assert_eq!(k.landing(&[a], panes_at(950., 300.)), None);
        assert_eq!(k.landing(&[a], Aim::Sidebar), None);
        assert_eq!(shown_names(&k), ["a"]);
    }

    #[test]
    fn a_pane_dragged_swaps_moves_or_leaves_the_split() {
        let mut k = kennel(&["a", "b", "c"]);
        // Three even columns, 300 px each.
        let abc: Vec<usize> = ["a", "b", "c"].iter().map(|n| index(&k, n)).collect();
        assert!(k.side_by_side(&abc));
        assert_eq!(shown_names(&k), ["a", "b", "c"]);
        // a's pane onto c's middle: they swap.
        let a = index(&k, "a");
        assert!(k.land(&[a], panes_at(750., 300.)));
        assert_eq!(shown_names(&k), ["c", "b", "a"]);
        // a's pane onto the bottom of b's: it moves there, and its old
        // place closes up.
        assert!(k.land(&[a], panes_at(450., 550.)));
        assert_eq!(shown_names(&k), ["c", "b", "a"]);
        assert_eq!(k.columns().len(), 2);
        assert_eq!(k.columns()[1].split, Some(0.5));
        // Held over the sidebar, b's pane leaves the split; b keeps
        // running and the keys stay with a.
        let b = index(&k, "b");
        let preview = k.landing(&[b], Aim::Sidebar).unwrap();
        assert!(k.land(&[b], Aim::Sidebar));
        assert_eq!(Some(preview), k.shown());
        assert_eq!(shown_names(&k), ["c", "a"]);
        assert_eq!(active_name(&k), "a");
        assert_eq!(k.tabs.len(), 3);
    }

    #[test]
    fn a_selection_dropped_on_the_panes_shows_side_by_side() {
        let mut k = kennel(&["a", "b", "c", "d", "e"]);
        let picked: Vec<usize> = ["b", "d", "e"].iter().map(|n| index(&k, n)).collect();
        assert!(k.land(&picked, panes_at(100., 100.)));
        assert_eq!(shown_names(&k), ["b", "d", "e"]);
        assert_eq!(active_name(&k), "b");
        // Five is more than a workspace shows, and a selection doesn't go
        // into the sidebar as a pane.
        let all: Vec<usize> = (0..5).collect();
        assert_eq!(k.landing(&all, panes_at(100., 100.)), None);
        assert_eq!(k.landing(&picked[..2], Aim::Sidebar), None);
        // The same tabs again change nothing.
        assert_eq!(k.landing(&picked, panes_at(100., 100.)), None);
    }

    #[test]
    fn a_tab_in_another_pane_keeps_its_row_and_finishes_where_you_see_it() {
        let mut k = kennel(&["a", "b", "c"]);
        k.focus(index(&k, "a"));
        k.split_pane(Side::Right, index(&k, "b"));
        k.focus_place(0);
        let (a, b) = (id_of(&k, "a"), id_of(&k, "b"));
        // Both panes drawn, as render_panes leaves it.
        k.drawn = vec![a, b];
        assert!(k.in_sight(index(&k, "b")));
        k.set_activity(b, Activity::Working);
        assert_eq!(k.set_activity(b, Activity::Idle), Some(News::Finished));
        assert!(!k.by_id(b).unwrap().unseen);
        // Off screen it would have been marked.
        let c = id_of(&k, "c");
        k.set_activity(c, Activity::Working);
        k.set_activity(c, Activity::Idle);
        assert!(k.by_id(c).unwrap().unseen);
        // Zoomed, or in a window too small for both, only a is drawn: b is
        // on screen, but finishes out of sight.
        k.drawn = vec![a];
        assert!(k.on_screen(index(&k, "b")) && !k.in_sight(index(&k, "b")));
        assert!(k.in_sight(index(&k, "a")));
        k.set_activity(b, Activity::Working);
        k.set_activity(b, Activity::Idle);
        assert!(k.by_id(b).unwrap().unseen);
        let at = index(&k, "b");
        k.tabs[at].unseen = false;
        // Asleep and hidden, a tab on screen still has its row.
        k.hide_asleep = true;
        let at = index(&k, "b");
        k.tabs[at].status = Status::Sleeping;
        assert!(!k.hidden(at));
        let c = index(&k, "c");
        k.tabs[c].status = Status::Sleeping;
        k.tabs[c].unseen = false;
        assert!(k.hidden(c));
    }

    #[test]
    fn a_folder_with_a_tab_on_screen_is_never_asleep() {
        let mut k = kennel(&["a", "b", "c"]);
        let work = k.new_folder("work");
        for name in ["b", "c"] {
            let at = index(&k, name);
            k.tabs[at].spec.folder = Some(work.clone());
        }
        k.focus(index(&k, "a"));
        k.hide_asleep = true;
        assert!(k.folder_asleep(&work));
        // b beside a, asleep: its folder still shows it.
        k.split_pane(Side::Right, index(&k, "b"));
        k.focus_place(0);
        assert!(!k.folder_asleep(&work));
    }

    #[test]
    fn closing_another_pane_leaves_the_keys_where_they_are() {
        let mut k = kennel(&["a", "b", "c", "d"]);
        k.focus(index(&k, "a"));
        k.split_pane(Side::Right, index(&k, "b"));
        k.split_pane(Side::Down, index(&k, "c"));
        // a | b over c, the keys on a.
        k.focus_place(0);
        assert!(k.any_off_screen());
        assert!(k.close_pane_of(index(&k, "c")));
        assert_eq!((k.places(), active_name(&k)), (2, "a".into()));
        assert!(!k.on_screen(index(&k, "c")));
        // A tab not in a pane has none to close.
        assert!(!k.close_pane_of(index(&k, "d")));
        // Closing the pane with the keys hands them to the one beside.
        assert!(k.close_pane_of(index(&k, "a")));
        assert_eq!((k.places(), active_name(&k)), (1, "b".into()));
        // The last pane stays.
        assert!(!k.close_pane_of(index(&k, "b")));
        assert_eq!(k.tabs.len(), 4);
    }

    #[test]
    fn the_ring_follows_the_tab_with_the_keys_and_its_place() {
        let mut k = kennel(&["a", "b", "c"]);
        k.focus(index(&k, "a"));
        k.split_pane(Side::Right, index(&k, "b"));
        let (a, b) = (id_of(&k, "a"), id_of(&k, "b"));
        assert_eq!(k.ring_holder(), (b, 1));
        k.focus_place(0);
        assert_eq!(k.ring_holder(), (a, 0));
        // A swap keeps the keys on a, now in the other pane.
        assert!(k.swap_panes(0, 1));
        assert_eq!(k.ring_holder(), (a, 1));
    }

    #[test]
    fn a_pane_hidden_by_zoom_is_on_screen_but_out_of_sight() {
        let mut k = kennel(&["a", "b", "c"]);
        k.focus(index(&k, "a"));
        k.split_pane(Side::Right, index(&k, "b"));
        let (a, b, c) = (id_of(&k, "a"), id_of(&k, "b"), id_of(&k, "c"));
        let ids = |k: &Kennel| {
            let mut ids: Vec<u64> = k.tabs_in_sight().iter().map(|t| t.id).collect();
            ids.sort();
            ids
        };
        // Both panes drawn: both in sight, c in none.
        k.drawn = vec![a, b];
        let mut both = vec![a, b];
        both.sort();
        assert_eq!(ids(&k), both);
        // Zoomed on b, a's pane is not drawn though it is still in the
        // layout.
        k.zoomed = true;
        k.drawn = vec![b];
        assert!(k.on_screen(index(&k, "a")));
        assert_eq!(ids(&k), [b]);
        assert!(!ids(&k).contains(&c));
    }

    #[test]
    fn a_new_tab_starts_at_the_size_of_the_pane_with_the_keys() {
        let size = |cols| GridSize {
            cols,
            ..GridSize::default()
        };
        let mut k = kennel(&["a", "b", "c"]);
        k.focus(index(&k, "a"));
        k.split_pane(Side::Right, index(&k, "b"));
        let (a, b) = (id_of(&k, "a"), id_of(&k, "b"));
        // The keys on b: a measuring its pane doesn't change the start size.
        k.grid_changed(b, size(60));
        k.grid_changed(a, size(100));
        assert_eq!(k.grid.cols, 60);
        let c = index(&k, "c");
        assert_eq!(k.start_grid(c).cols, 60);
        // The keys go to a with nothing measured again: a's size now.
        k.focus_place(0);
        assert_eq!(k.start_grid(c).cols, 100);
        // A tab in a pane starts at its own pane's size.
        assert_eq!(k.start_grid(index(&k, "b")).cols, 60);
    }

    // What zsh writes before each prompt (PROMPT_SP): a "%" and spaces to
    // the last column of the width it was told, a return, and a space over
    // the "%". Kept, it shows only when the line before had no end; here
    // there was none, so nothing of it may show.
    fn prompt_sp(told: u16) -> Vec<u8> {
        let mut bytes = b"\x1b[7m%\x1b[27m".to_vec();
        bytes.extend(std::iter::repeat_n(b' ', usize::from(told - 1)));
        bytes.extend(b"\r \r$ ");
        bytes
    }

    #[test]
    fn zsh_leaves_a_percent_above_its_prompt_when_told_more_columns_than_drawn() {
        let colors = kennel::term::Colors {
            fg: kennel::term::Rgb { r: 0, g: 0, b: 0 },
            bg: kennel::term::Rgb { r: 0, g: 0, b: 0 },
        };
        // The first row's first character, and the row the prompt is on.
        let start = |told: u16, drawn: u16| {
            use alacritty_terminal::index::{Column, Line};
            let mut screen = kennel::term::Screen::new(drawn, 4);
            screen.feed(&prompt_sp(told), &colors);
            let first = screen.grid()[Line(0)][Column(0)].c;
            (first, screen.cursor().map(|(_, row)| row))
        };
        // Told the width it is drawn at, or less: the prompt on the first row.
        assert_eq!(start(111, 111), ('$', Some(0)));
        assert_eq!(start(100, 111), ('$', Some(0)));
        // Told 120 by a terminal opened at the old default and drawn at 111:
        // the row of spaces wraps and the "%" stays above the prompt.
        assert_eq!(start(120, 111), ('%', Some(1)));
    }

    #[test]
    fn a_tab_starts_at_the_size_its_pane_will_draw() {
        use crate::terminal::Room;
        let area = kennel::spaces::Rect {
            x: 0.,
            y: 0.,
            w: 1000.,
            h: 800.,
        };
        let room = Room::sized(area, 44., (360., 200.), (8., 16.), 2.);
        let whole = room.grid(area);
        // 976 px across after the padding, 740 down after the header.
        assert_eq!((whole.cols, whole.rows), (122, 46));
        assert_eq!((whole.cell_width, whole.cell_height), (16, 32));
        let mut k = kennel(&["a", "b", "c"]);
        // Nothing has measured yet, as at start: the pane's size, not the
        // terminal's default.
        assert_eq!(k.start_grid(index(&k, "a")), GridSize::default());
        k.room = Some(room.clone());
        assert_eq!(k.start_grid(index(&k, "a")), whole);
        // A tab woken in a pane of a split starts at that pane's size, even
        // with a measure from before the window changed.
        k.focus(index(&k, "a"));
        k.split_pane(Side::Right, index(&k, "b"));
        let b = index(&k, "b");
        k.tabs[b].grid = Some(GridSize::default());
        let half = k.start_grid(b);
        assert!(half.cols < whole.cols / 2 + 1 && half.cols > 50, "{half:?}");
        assert_eq!(half.rows, whole.rows);
        // One off screen starts at the pane with the keys, where it shows.
        let keys = k.active;
        assert_eq!(k.start_grid(index(&k, "c")), k.start_grid(keys));
        // Zoomed, the pane with the keys fills the area.
        k.zoomed = true;
        assert_eq!(k.start_grid(keys), whole);
    }

    #[test]
    fn a_race_lane_starts_at_the_size_of_its_pane_before_the_lanes_are_laid_out() {
        use crate::terminal::Room;
        let area = kennel::spaces::Rect {
            x: 0.,
            y: 0.,
            w: 1000.,
            h: 800.,
        };
        let room = Room::sized(area, 44., (360., 200.), (8., 16.), 2.);
        let whole = room.grid(area);
        let mut k = kennel(&["a", "b"]);
        k.room = Some(room);
        // The first lane is still the one pane on screen as it starts.
        let a = index(&k, "a");
        assert_eq!(k.start_grid(a), whole);
        k.lanes_ahead = Some((2, 0));
        let first = k.start_grid(a);
        assert!(
            first.cols < whole.cols / 2 + 1 && first.cols > 50,
            "{first:?}"
        );
        assert_eq!(first.rows, whole.rows);
        // Once side by side, the lanes are drawn at the size they started at.
        k.lanes_ahead = Some((2, 1));
        let second = k.start_grid(index(&k, "b"));
        k.lanes_ahead = None;
        assert!(k.side_by_side(&[a, index(&k, "b")]));
        assert_eq!(k.start_grid(a), first);
        assert_eq!(k.start_grid(index(&k, "b")), second);
        // Four lanes take a quarter each.
        k.lanes_ahead = Some((4, 3));
        let quarter = k.start_grid(a);
        assert_eq!(quarter.cols, first.cols);
        assert!(quarter.rows < whole.rows / 2 + 1, "{quarter:?}");
    }

    #[test]
    fn a_divider_drag_is_saved_and_loads_back() {
        let tmp = tempfile::tempdir().unwrap();
        let (mut k, _) = Kennel::load(tmp.path().into(), "/home/me".into(), "/".into());
        k.insert(spec("a"), None);
        k.insert(spec("b"), None);
        k.focus(index(&k, "a"));
        k.split_pane(Side::Right, index(&k, "b"));
        k.drag_line(Line::Between(0), 0.7, 0.1);
        k.save().unwrap();
        let (again, _) = Kennel::load(tmp.path().into(), "/home/me".into(), "/".into());
        assert_eq!(again.places(), 2);
        assert!((again.columns()[0].width - 0.7).abs() < 1e-4);
        assert_eq!(again.tab().unwrap().name(), "b");
        assert!(again.on_screen(index(&again, "a")));
        // A double click evens them.
        k.even_line(Line::Between(0));
        assert!((k.columns()[0].width - 0.5).abs() < 1e-4);
    }

    // The window's saves go to the writer thread; the last one is what
    // loads, and a save made now is never written over by them.
    #[test]
    fn tabs_saved_soon_load_back_as_the_last_one_left_them() {
        let tmp = tempfile::tempdir().unwrap();
        let (mut k, _) = Kennel::load(tmp.path().into(), "/home/me".into(), "/".into());
        k.insert(spec("a"), None);
        k.insert(spec("b"), None);
        for at in [0, 1, 0, 1] {
            k.focus(at);
            k.save_soon().unwrap();
        }
        writes::flush();
        let (again, _) = Kennel::load(tmp.path().into(), "/home/me".into(), "/".into());
        assert_eq!(again.tab().unwrap().name(), "b");
        k.focus(0);
        k.save_soon().unwrap();
        k.focus(1);
        k.save().unwrap();
        writes::flush();
        let (again, _) = Kennel::load(tmp.path().into(), "/home/me".into(), "/".into());
        assert_eq!(again.tab().unwrap().name(), "b");
        let file = tmp.path().join(state::FILE);
        assert!(
            writes::written_on(&file)
                .iter()
                .any(|t| t.as_deref() == Some("kennel-writer"))
        );
        // One kennel could not read is never saved over.
        k.tabs_unread = true;
        assert!(k.save_soon().is_none());
    }

    #[test]
    fn an_empty_workspace_shows_no_tab_and_the_one_you_left_comes_back() {
        let mut k = kennel(&["a", "b"]);
        k.focus(index(&k, "b"));
        let side = k.new_workspace("Side");
        assert!(k.switch_workspace(side));
        assert!(k.tab().is_none(), "nothing of Main's is the tab you are on");
        assert!((0..k.tabs.len()).all(|i| k.hidden(i)), "and none has a row");
        assert_eq!(k.nth_visible(0, false), None);
        assert!(!k.in_sight(index(&k, "b")));
        assert!(!k.switch_workspace(side));
        assert!(k.switch_workspace(0));
        assert_eq!(k.tab().map(|t| t.name()), Some("b".into()));
        assert!(!k.hidden(index(&k, "a")));
    }

    #[test]
    fn a_tab_of_another_workspace_is_shown_by_going_there() {
        let mut k = kennel(&["a", "b"]);
        let side = k.new_workspace("Side");
        let b = id_of(&k, "b");
        k.move_to_workspace(b, side);
        assert_eq!(k.space, 0);
        // From an empty workspace too, where `active` still names Main's.
        let third = k.new_workspace("Third");
        k.switch_workspace(third);
        assert!(k.focus(k.index_of(b).unwrap()));
        assert_eq!(k.space, side);
        assert_eq!(k.tab().map(|t| t.id), Some(b));
    }

    #[test]
    fn folders_made_in_a_workspace_stay_in_it_and_tabs_move_only_within_it() {
        let mut k = kennel(&["a"]);
        let main_folder = k.new_folder("main work");
        let mut m = spec("m");
        m.folder = Some(main_folder.clone());
        k.insert(m, None);
        let side = k.new_workspace("Side");
        k.switch_workspace(side);
        let work = k.new_folder("side work");
        let w = k.folder_index(&work).unwrap();
        assert_eq!(spaces::folder_space(&k.spaces, &k.folders, w), side);
        k.insert(spec("s1"), None);
        k.insert(spec("s2"), None);
        // Up past the first of Side's tabs there is only Side's folder,
        // never Main's.
        k.focus(index(&k, "s1"));
        while k.move_tab(-1) {}
        let s1 = index(&k, "s1");
        assert_eq!(workspace_of(&k, "s1"), "Side");
        let folder = k.tabs[s1].spec.folder.clone();
        assert!(
            folder.is_none() || folder == Some(work.clone()),
            "{folder:?}"
        );
        while k.move_tab(1) {}
        assert_eq!(workspace_of(&k, "s1"), "Side");
        // The top level knows only Side's folders.
        let tops = k.top_level();
        assert!(!tops.contains(&Top::Folder(main_folder.clone())));
        assert!(tops.contains(&Top::Folder(work.clone())));
        // Into the folder from a menu, and out again.
        let s2 = id_of(&k, "s2");
        assert!(k.place(s2, Group::In(work.clone()), None));
        assert!(k.place(s2, Group::Loose(None), None));
        assert_eq!(workspace_of(&k, "s2"), "Side");
        assert_eq!(workspace_of(&k, "m"), "Main");
        // Each workspace's tabs still sit together.
        let order: Vec<usize> = (0..k.tabs.len()).map(|i| k.space_of(i)).collect();
        assert!(order.windows(2).all(|w| w[0] <= w[1]), "{order:?}");
        // Deleting Side's folder leaves Main's alone.
        k.delete_folder(&work);
        assert!(k.folder(&main_folder).is_some());
        assert_eq!(workspace_of(&k, "m"), "Main");
        assert_eq!(names(&k).len(), 4);
    }

    #[test]
    fn a_tab_whose_folder_gives_its_account_is_asked_about_before_it_leaves() {
        let mut k = kennel(&["shell"]);
        let work = k.new_folder("work");
        let f = k.folder_index(&work).unwrap();
        k.folders[f]
            .env
            .insert("CLAUDE_CONFIG_DIR".into(), "~/.claude-work".into());
        let mut claude = spec("agent");
        claude.provider = Provider::Claude;
        claude.session = Some("aaaa".into());
        claude.folder = Some(work.clone());
        k.insert(claude, None);
        let agent = index(&k, "agent");
        assert_eq!(k.account_moves(agent, None), Some("CLAUDE_CONFIG_DIR"));
        assert_eq!(k.account_moves(agent, Some(&work)), None);
        assert_eq!(k.top_folder_of(agent), Some(work.clone()));
        // A shell has no session to lose.
        let mut shell = spec("sh");
        shell.folder = Some(work.clone());
        k.insert(shell, None);
        assert_eq!(k.account_moves(index(&k, "sh"), None), None);
        // A codex tab only minds CODEX_HOME.
        let mut codex = spec("codex");
        codex.provider = Provider::Codex;
        codex.session = Some("bbbb".into());
        codex.folder = Some(work.clone());
        k.insert(codex, None);
        assert_eq!(k.account_moves(index(&k, "codex"), None), None);
    }

    // A claude or codex tab with a session, in `folder`.
    fn agent_in(k: &mut Kennel, name: &str, provider: Provider, folder: Option<&str>) -> u64 {
        let mut s = spec(name);
        s.provider = provider;
        s.session = Some(format!("{name}-session"));
        s.folder = folder.map(str::to_string);
        k.insert(s, None);
        id_of(k, name)
    }

    fn account_folder(k: &mut Kennel, name: &str, var: &str) -> String {
        let id = k.new_folder(name);
        let f = k.folder_index(&id).unwrap();
        (k.folders[f].env).insert(var.into(), format!("~/.{name}"));
        id
    }

    #[test]
    fn moving_several_tabs_asks_about_every_folder_that_holds_an_account() {
        let mut k = kennel(&["loose"]);
        let work = account_folder(&mut k, "work", "CLAUDE_CONFIG_DIR");
        let play = account_folder(&mut k, "play", "CODEX_HOME");
        let a = agent_in(&mut k, "a", Provider::Claude, Some(&work));
        let b = agent_in(&mut k, "b", Provider::Codex, Some(&play));
        let mut sh = spec("sh");
        sh.folder = Some(work.clone());
        k.insert(sh, None);
        let (sh, loose) = (id_of(&k, "sh"), id_of(&k, "loose"));
        // Tabs that keep their account move alone, with no question.
        assert_eq!(k.tabs_instead(&[sh, loose]), None);
        let instead = k.tabs_instead(&[a, sh, b, loose]).unwrap();
        assert_eq!(instead.folders, vec![work.clone(), play.clone()]);
        // The shell goes with its folder; the loose tab moves alone.
        assert_eq!(instead.rest, vec![loose]);
        assert_eq!(instead.vars, vec!["CLAUDE_CONFIG_DIR", "CODEX_HOME"]);
        let roots = (
            k.roots(Place::at(Some(&work))),
            k.roots(Place::at(Some(&play))),
        );
        let side = k.new_workspace("Side");
        assert_eq!(k.move_instead(&instead, side), 4);
        for name in ["a", "b", "sh", "loose"] {
            assert_eq!(workspace_of(&k, name), "Side", "{name}");
        }
        // Each still resumes under its own account.
        assert_eq!(k.by_id(a).unwrap().spec.folder.as_deref(), Some(&*work));
        assert_eq!(k.by_id(b).unwrap().spec.folder.as_deref(), Some(&*play));
        assert_eq!(
            (
                k.roots(Place::at(Some(&work))),
                k.roots(Place::at(Some(&play)))
            ),
            roots
        );
        assert_eq!(k.tabs.len(), 4);
    }

    #[test]
    fn a_drop_on_the_workspace_a_tab_is_in_asks_nothing() {
        let mut k = kennel(&["loose"]);
        let work = account_folder(&mut k, "work", "CLAUDE_CONFIG_DIR");
        let a = agent_in(&mut k, "a", Provider::Claude, Some(&work));
        let loose = id_of(&k, "loose");
        let main = k.space;
        // Nothing leaves the workspace it is in, so nothing asks.
        assert!(k.leaving(&[a, loose], main).is_empty());
        assert_eq!(k.tabs_instead(&k.leaving(&[a], main)), None);
        let side = k.new_workspace("Side");
        assert_eq!(k.leaving(&[a, loose], side), vec![a, loose]);
        k.move_to_workspace(loose, side);
        // Picked in two workspaces and dropped on one, only the tab from
        // the other is asked about, and the one already there stays out.
        let instead = k.tabs_instead(&k.leaving(&[a, loose], side)).unwrap();
        assert_eq!(instead.folders, vec![work]);
        assert!(instead.rest.is_empty());
        assert_eq!(k.move_instead(&instead, side), 1);
        assert_eq!(workspace_of(&k, "a"), "Side");
    }

    #[test]
    fn a_move_to_where_it_all_is_already_plans_nothing() {
        let mut k = kennel(&["loose"]);
        let outer = account_folder(&mut k, "outer", "CLAUDE_CONFIG_DIR");
        let inner = k.new_folder("inner");
        assert!(k.place_folder(&inner, &FolderAt::Into(outer.clone())));
        let a = agent_in(&mut k, "a", Provider::Claude, Some(&inner));
        let loose = id_of(&k, "loose");
        let main = k.space;
        // Everything is in Main, so a move there neither asks nor moves,
        // though the same move elsewhere would ask about the account.
        assert_eq!(k.plan_tabs_move(&[a, loose], main), SpaceMove::Nothing);
        assert_eq!(k.plan_folder_move(&inner, main), SpaceMove::Nothing);
        assert_eq!(
            k.plan_folder_move("no-such-folder", main),
            SpaceMove::Nothing
        );
        let side = k.new_workspace("Side");
        let SpaceMove::Ask(asked, instead) = k.plan_tabs_move(&[a, loose], side) else {
            panic!("moving a's tab alone should ask");
        };
        assert_eq!(asked, vec![a, loose]);
        assert_eq!(instead.folders, vec![outer.clone()]);
        assert!(matches!(
            k.plan_folder_move(&inner, side),
            SpaceMove::Ask(..)
        ));
        assert_eq!(
            k.plan_folder_move(&outer, side),
            SpaceMove::Alone(Vec::new())
        );
        // With the loose tab moved, only the tab still in Main is asked
        // about, and once the folder is there too nothing is left to do.
        k.move_to_workspace(loose, side);
        assert_eq!(k.plan_tabs_move(&[loose], side), SpaceMove::Nothing);
        assert_eq!(
            k.plan_tabs_move(&[loose], main),
            SpaceMove::Alone(vec![loose])
        );
        k.move_folder_to_workspace(&outer, side);
        assert_eq!(k.plan_tabs_move(&[a, loose], side), SpaceMove::Nothing);
        assert_eq!(k.plan_folder_move(&inner, side), SpaceMove::Nothing);
    }

    #[test]
    fn a_folder_moved_out_of_the_one_that_gives_its_account_asks_first() {
        let mut k = kennel(&[]);
        let outer = account_folder(&mut k, "outer", "CLAUDE_CONFIG_DIR");
        let inner = k.new_folder("inner");
        let quiet = k.new_folder("quiet");
        assert!(k.place_folder(&inner, &FolderAt::Into(outer.clone())));
        assert!(k.place_folder(&quiet, &FolderAt::Into(outer.clone())));
        let a = agent_in(&mut k, "a", Provider::Claude, Some(&inner));
        let mut sh = spec("sh");
        sh.folder = Some(quiet.clone());
        k.insert(sh, None);
        let before = k.roots(Place::at(Some(&inner)));
        // A top folder keeps every variable it has; a folder with only a
        // shell has no session to lose.
        assert_eq!(k.folder_instead(&outer), None);
        assert_eq!(k.folder_instead(&quiet), None);
        let instead = k.folder_instead(&inner).unwrap();
        assert_eq!(instead.folders, vec![outer.clone()]);
        assert!(instead.rest.is_empty());
        assert_eq!(instead.vars, vec!["CLAUDE_CONFIG_DIR"]);
        // A codex tab in there doesn't mind CLAUDE_CONFIG_DIR.
        let mut only_codex = kennel(&[]);
        let o = account_folder(&mut only_codex, "o", "CLAUDE_CONFIG_DIR");
        let i = only_codex.new_folder("i");
        assert!(only_codex.place_folder(&i, &FolderAt::Into(o.clone())));
        agent_in(&mut only_codex, "c", Provider::Codex, Some(&i));
        assert_eq!(only_codex.folder_instead(&i), None);
        // Moving the top folder instead keeps the tab where its session is.
        let side = k.new_workspace("Side");
        assert_eq!(k.move_instead(&instead, side), 2);
        assert_eq!(workspace_of(&k, "a"), "Side");
        let f = k.folder_index(&inner).unwrap();
        assert_eq!(k.folders[f].parent.as_deref(), Some(&*outer));
        assert_eq!(k.roots(Place::at(Some(&inner))), before);
        assert_eq!(k.account_moves(k.index_of(a).unwrap(), Some(&inner)), None);
    }

    #[test]
    fn a_drop_in_the_list_asks_before_a_tab_leaves_its_account() {
        let mut k = kennel(&[]);
        let work = account_folder(&mut k, "work", "CLAUDE_CONFIG_DIR");
        let plain = k.new_folder("plain");
        let a = agent_in(&mut k, "a", Provider::Claude, Some(&work));
        let loose = Group::Loose(None);
        assert_eq!(
            k.place_leaves_account(&[a], &loose),
            Some("CLAUDE_CONFIG_DIR")
        );
        assert_eq!(
            k.place_leaves_account(&[a], &Group::In(plain)),
            Some("CLAUDE_CONFIG_DIR")
        );
        assert_eq!(k.place_leaves_account(&[a], &Group::In(work)), None);
        // Pinning keeps its folder.
        assert_eq!(k.place_leaves_account(&[a], &Group::Pinned), None);
        let free = agent_in(&mut k, "free", Provider::Claude, None);
        assert_eq!(k.place_leaves_account(&[free], &loose), None);
    }

    #[test]
    fn workspaces_rename_and_reorder_and_say_what_they_hold() {
        let mut k = kennel(&["a", "b"]);
        let side = k.new_workspace("Side");
        k.move_to_workspace(id_of(&k, "b"), side);
        k.rename_workspace(side, "  Client work ");
        assert_eq!(k.spaces[side].name, "Client work");
        k.rename_workspace(side, "   ");
        assert_eq!(k.spaces[side].name, "Client work");
        assert_eq!(k.space_count(side).tabs, 1);
        assert_eq!(k.space_count(0).tabs, 1);
        assert!(k.move_workspace(side, false));
        assert!(!k.move_workspace(0, false));
        assert_eq!(k.spaces[0].name, "Client work");
        assert_eq!(k.spaces[k.space].name, "Main", "Main stays on screen");
        assert_eq!(workspace_of(&k, "b"), "Client work");
        assert_eq!(workspace_of(&k, "a"), "Main");
        assert_eq!(k.tab().map(|t| t.name()), Some("a".into()));
    }

    fn workspace_of(k: &Kennel, name: &str) -> String {
        let index = k.index_of(id_of(k, name)).unwrap();
        k.spaces[k.space_of(index)].name.clone()
    }

    #[test]
    fn deleting_a_workspace_moves_its_tabs_and_folders_and_closes_none() {
        let mut k = kennel(&["a", "b"]);
        let side = k.new_workspace("Side");
        k.switch_workspace(side);
        let work = k.new_folder("work");
        k.move_folder_to_workspace(&work, side);
        let mut c = spec("c");
        c.folder = Some(work.clone());
        k.insert(c, None);
        k.insert(spec("d"), None);
        assert_eq!(workspace_of(&k, "c"), "Side");
        assert_eq!(workspace_of(&k, "d"), "Side");
        assert!(k.delete_workspace(side));
        assert_eq!(k.spaces.len(), 1);
        let mut all = names(&k);
        all.sort();
        assert_eq!(all, ["a", "b", "c", "d"]);
        // The folder came along, with its tab still in it.
        assert_eq!(k.folders.len(), 1);
        let c = k.index_of(id_of(&k, "c")).unwrap();
        assert_eq!(k.tabs[c].spec.folder.as_deref(), Some(work.as_str()));
        assert!(k.on_screen(k.active));
        // The last workspace stays.
        assert!(!k.delete_workspace(0));
    }

    #[test]
    fn moving_a_tab_to_another_workspace_takes_it_out_of_its_pane() {
        let mut k = kennel(&["a", "b"]);
        let side = k.new_workspace("Side");
        let b = id_of(&k, "b");
        assert!(k.on_screen(k.index_of(b).unwrap()));
        let at = k.move_to_workspace(b, side).unwrap();
        assert_eq!(workspace_of(&k, "b"), "Side");
        // a took the pane; b is the only tab of Side, so it is in Side's one
        // pane, not on screen while Main is.
        assert_eq!(k.tab().map(|t| t.name()), Some("a".into()));
        assert!(!k.on_screen(at));
        assert_eq!(k.tabs[at].spec.pane, Some(0));
        // It went on running: the tab is the same one.
        assert_eq!(k.tabs[at].id, b);
        // Saved and loaded, it is still there.
        let tmp = tempfile::tempdir().unwrap();
        k.state_dir = tmp.path().into();
        k.save().unwrap();
        let (again, _) = Kennel::load(tmp.path().into(), "/home/me".into(), "/".into());
        assert_eq!(again.spaces.len(), 2);
        assert_eq!(workspace_of(&again, "b"), "Side");
        assert_eq!(workspace_of(&again, "a"), "Main");
    }

    #[test]
    fn a_session_open_in_another_workspace_is_shown_not_opened_again() {
        let mut k = kennel(&["a"]);
        let mut s = spec("agent");
        s.provider = Provider::Codex;
        s.session = Some("aaaa".into());
        k.insert(s, None);
        let side = k.new_workspace("Side");
        k.move_to_workspace(id_of(&k, "agent"), side);
        assert_eq!(k.space, 0);
        // Opening its session again finds the tab in Side.
        let open = k
            .tab_for(&session(Provider::Codex, "/home/me/.codex"))
            .unwrap();
        assert_eq!(k.tabs[open].name(), "agent");
        assert!(k.focus(open));
        assert_eq!(k.space, side);
        assert_eq!(k.active, open);
        assert!(k.on_screen(open));
        assert_eq!(k.tabs.len(), 2);
    }

    // Picking up sessions after a restart (ui/pick_up.rs): one whose
    // account's folder is in another workspace goes there, and you stay on
    // the workspace, the panes and the tab you were on, in both workspaces.
    #[test]
    fn sessions_picked_up_leave_you_where_you_were() {
        let mut k = kennel(&["a", "b"]);
        k.focus(index(&k, "a"));
        k.split_pane(Side::Right, index(&k, "b"));
        let side = k.new_workspace("Side");
        k.switch_workspace(side);
        k.insert(spec("s"), None);
        let work = k.new_folder("work");
        let mut env = BTreeMap::new();
        env.insert(
            "CLAUDE_CONFIG_DIR".to_string(),
            "~/.claude-work".to_string(),
        );
        k.set_folder_env(&work, env);
        k.switch_workspace(0);
        assert_eq!(k.tab().map(|t| t.name()), Some("b".into()));

        let mut theirs = session(Provider::Claude, "/home/me/.claude-work");
        theirs.id = "w1".into();
        let default = k.roots(Place::at(None)).claude;
        let mut loose = session(Provider::Claude, &default.to_string_lossy());
        loose.id = "l1".into();
        let added = k.bring_back(&[theirs, loose]);
        assert_eq!(added.len(), 2);

        assert_eq!(k.space, 0, "still on Main");
        assert_eq!(k.tab().map(|t| t.name()), Some("b".into()));
        assert!(k.on_screen(index(&k, "a")) && k.on_screen(index(&k, "b")));
        let space_of = |k: &Kennel, id: u64| k.space_of(k.index_of(id).unwrap());
        assert_eq!(space_of(&k, added[0]), side, "with its account's folder");
        assert_eq!(space_of(&k, added[1]), 0, "no folder: where you were");
        assert!(
            added
                .iter()
                .all(|&id| !k.on_screen(k.index_of(id).unwrap()))
        );
        // Side still shows what it showed.
        k.switch_workspace(side);
        assert_eq!(k.tab().map(|t| t.name()), Some("s".into()));
        // Asked again, a session with a tab gets no second one.
        let mut again = session(Provider::Claude, &default.to_string_lossy());
        again.id = "l1".into();
        assert!(k.bring_back(&[again]).is_empty());
    }

    // Going to a tab of another workspace by its row, a notification, the
    // quick switcher or alt+u unzooms, as switching workspaces does; within
    // one workspace the zoom stays.
    #[test]
    fn going_to_another_workspace_by_a_tab_unzooms() {
        let mut k = kennel(&["a", "b", "c"]);
        k.focus(index(&k, "a"));
        k.split_pane(Side::Right, index(&k, "b"));
        let side = k.new_workspace("Side");
        k.move_to_workspace(id_of(&k, "c"), side);
        k.zoomed = true;
        assert!(k.focus(index(&k, "a")));
        assert!(k.zoomed, "same workspace");
        assert!(k.focus(index(&k, "c")));
        assert_eq!(k.space, side);
        assert!(!k.zoomed);
    }

    #[test]
    fn a_reopened_tab_goes_back_to_its_workspace() {
        let tmp = tempfile::tempdir().unwrap();
        let (mut k, _) = Kennel::load(tmp.path().into(), "/home/me".into(), "/".into());
        k.insert(spec("a"), None);
        let side = k.new_workspace("Side");
        k.switch_workspace(side);
        k.insert(spec("b"), None);
        k.insert(spec("c"), None);
        assert_eq!(workspace_of(&k, "b"), "Side");
        let closed = k.remove(id_of(&k, "b")).unwrap();
        k.remember_closed(&closed).unwrap();
        assert_eq!(k.closed[0].tab.pane, None);
        k.switch_workspace(0);
        let Some(Reopened::Added(index)) = k.reopen(0) else {
            panic!("not reopened");
        };
        assert_eq!(k.space, side);
        assert_eq!(workspace_of(&k, "b"), "Side");
        assert_eq!(k.active, index);
        // A workspace that is gone since: it comes back to this one.
        let closed = k.remove(id_of(&k, "b")).unwrap();
        k.remember_closed(&closed).unwrap();
        k.switch_workspace(0);
        k.delete_workspace(side);
        k.reopen(0);
        assert_eq!(workspace_of(&k, "b"), "Main");
    }

    #[test]
    fn empty_rename_brings_back_the_title() {
        let mut k = kennel(&["a"]);
        let id = k.tabs[0].id;
        k.tabs[0].title = Some("fix the parser".into());
        k.rename(id, "  ");
        assert_eq!(k.tabs[0].name(), "fix the parser");
        k.rename(id, "mine");
        assert_eq!(k.tabs[0].spec.name.as_deref(), Some("mine"));
    }

    #[test]
    fn a_shell_tab_you_did_not_name_goes_by_what_runs_in_it() {
        let mut k = kennel(&["api"]);
        let id = k.tabs[0].id;
        k.rename(id, "");
        assert_eq!(k.tabs[0].name(), "api");
        k.tabs[0].running = Some("bun run dev".into());
        assert_eq!(k.tabs[0].name(), "bun run dev");
        // Back at the prompt.
        k.tabs[0].running = None;
        assert_eq!(k.tabs[0].name(), "api");
        // A name you gave wins, and stays when the command ends.
        k.tabs[0].running = Some("cargo test".into());
        k.rename(id, "server");
        assert_eq!(k.tabs[0].name(), "server");
        // Stopping the tab forgets what ran.
        k.rename(id, "");
        k.tabs[0].stop();
        assert_eq!(k.tabs[0].running, None);
        assert_eq!(k.tabs[0].name(), "api");
    }

    #[test]
    fn finishing_in_the_background_marks_the_tab_unseen() {
        let mut k = kennel(&["a", "b"]);
        let (a, b) = (k.tabs[0].id, k.tabs[1].id);
        for id in [a, b] {
            assert_eq!(k.set_activity(id, Activity::Working), None);
            assert_eq!(k.set_activity(id, Activity::Idle), Some(News::Finished));
        }
        assert!(k.tabs[0].unseen);
        assert!(!k.tabs[1].unseen);
        k.focus(0);
        assert!(!k.tabs[0].unseen);
    }

    // Looking means the tab is in sight and kennel's window has focus: a
    // turn that ends in the open tab while you're in another app is marked
    // too, until you come back to the window.
    #[test]
    fn finishing_behind_another_app_marks_the_open_tab_until_you_come_back() {
        let mut k = kennel(&["a", "b", "c"]);
        k.focus(index(&k, "a"));
        k.split_pane(Side::Right, index(&k, "b"));
        k.focus_place(0);
        let (a, b, c) = (id_of(&k, "a"), id_of(&k, "b"), id_of(&k, "c"));
        k.drawn = vec![a, b];
        for id in [a, b, c] {
            k.set_activity_as(id, Activity::Working, false, None);
            let news = k.set_activity_as(id, Activity::Idle, false, Some(Ended::Done));
            assert_eq!(news, Some(News::Finished));
            assert!(k.by_id(id).unwrap().unseen);
        }
        // Back in the window, what you can see is seen, and only that.
        k.seen_in_sight();
        assert!(!k.by_id(a).unwrap().unseen);
        assert!(!k.by_id(b).unwrap().unseen);
        assert!(k.by_id(c).unwrap().unseen);
        // With the window in front, the open tab finishes where you see it.
        k.set_activity_as(a, Activity::Working, true, None);
        k.set_activity_as(a, Activity::Idle, true, Some(Ended::Done));
        assert!(!k.by_id(a).unwrap().unseen);
    }

    // Esc ends a turn with nothing to tell and nothing to mark; an error is
    // news that waits on you, marked like a finish where you didn't see it.
    #[test]
    fn an_interrupt_is_quiet_and_an_error_needs_you() {
        let mut k = kennel(&["a", "b"]);
        let a = k.tabs[0].id;
        k.set_activity(a, Activity::Working);
        let news = k.set_activity_as(a, Activity::Idle, true, Some(Ended::Stopped));
        assert_eq!(news, None);
        assert!(!k.tabs[0].unseen);
        assert_eq!(k.tabs[0].turns, 1);
        k.set_activity(a, Activity::Working);
        let news = k.set_activity_as(a, Activity::Idle, true, Some(Ended::Error));
        assert_eq!(news, Some(News::Failed));
        assert!(k.tabs[0].unseen);
        // A program that doesn't report how it ended finishes, as before.
        k.set_activity(a, Activity::Working);
        assert_eq!(k.set_activity(a, Activity::Idle), Some(News::Finished));
        // Waiting is news however the last turn ended.
        let news = k.set_activity_as(a, Activity::Blocked, true, Some(Ended::Stopped));
        assert_eq!(news, Some(News::Waiting));
    }

    #[test]
    fn asking_for_you_is_news_once() {
        let mut k = kennel(&["a"]);
        let a = k.tabs[0].id;
        assert_eq!(k.set_activity(a, Activity::Blocked), Some(News::Waiting));
        assert_eq!(k.set_activity(a, Activity::Blocked), None);
        // Answered: back to work, then done.
        assert_eq!(k.set_activity(a, Activity::Working), None);
        assert_eq!(k.set_activity(a, Activity::Blocked), Some(News::Waiting));
        assert_eq!(k.set_activity(a, Activity::Idle), None);
        assert_eq!(k.set_activity(99, Activity::Blocked), None);
    }

    #[test]
    fn what_was_asked_goes_once_answered_and_a_cut_off_line_once_at_work() {
        let mut k = kennel(&["a"]);
        let a = k.tabs[0].id;
        let asked = Asked {
            row: "Run git push".into(),
            says: "wants to run git push".into(),
        };
        k.set_activity(a, Activity::Blocked);
        k.tabs[0].asked = Some(asked.clone());
        // The same report again changes nothing.
        k.set_activity(a, Activity::Blocked);
        assert_eq!(k.tabs[0].asked.as_ref(), Some(&asked));
        k.set_activity(a, Activity::Working);
        assert_eq!(k.tabs[0].asked, None);
        // A cut-off line stays through idle and waiting, and goes at work.
        k.set_activity(a, Activity::Idle);
        k.tabs[0].cut_off = Some("Cut off mid-turn".into());
        k.set_activity(a, Activity::Blocked);
        k.set_activity(a, Activity::Idle);
        assert!(k.tabs[0].cut_off.is_some());
        k.set_activity(a, Activity::Working);
        assert_eq!(k.tabs[0].cut_off, None);
    }

    #[test]
    fn what_was_asked_is_kept_only_while_the_tab_still_waits_on_it() {
        let mut k = kennel(&["a"]);
        let a = k.tabs[0].id;
        let asked = Asked {
            row: "Run git push".into(),
            says: "wants to run git push".into(),
        };
        k.set_activity(a, Activity::Blocked);
        let since = k.tabs[0].changed;
        assert!(k.heard_asked(a, since, Some(asked.clone())));
        assert_eq!(k.tabs[0].asked.as_ref(), Some(&asked));
        // Answered while the transcript was read: nothing is kept or said.
        k.set_activity(a, Activity::Working);
        assert!(!k.heard_asked(a, since, Some(asked.clone())));
        assert_eq!(k.tabs[0].asked, None);
        // Asking again: the read was about the question before.
        std::thread::sleep(Duration::from_millis(2));
        k.set_activity(a, Activity::Blocked);
        assert!(!k.heard_asked(a, since, Some(asked.clone())));
        assert_eq!(k.tabs[0].asked, None);
        assert!(!k.heard_asked(99, since, Some(asked)));
    }

    #[test]
    fn what_was_asked_goes_when_the_turn_is_answered_while_a_background_agent_still_waits() {
        let mut k = kennel(&["a"]);
        let a = k.tabs[0].id;
        let asked = Asked {
            row: "Run rm -rf build".into(),
            says: "wants to run rm -rf build".into(),
        };
        k.set_activity(a, Activity::Blocked);
        let since = k.tabs[0].changed;
        assert!(k.heard_asked(a, since, Some(asked)));
        // A background agent asks too, then the turn's own question is
        // answered: the tab still waits, on the agent.
        k.set_activity(a, Activity::Blocked);
        k.stopped_asking(a);
        assert_eq!(k.tabs[0].activity, Activity::Blocked);
        assert_eq!(k.tabs[0].asked, None);
        k.stopped_asking(99);
    }

    // Tab `name` started waiting on you, or finished unseen, `secs` ago.
    fn needs(k: &mut Kennel, name: &str, activity: Activity, secs: u64) {
        let i = k.tabs.iter().position(|t| t.name() == name).unwrap();
        let tab = &mut k.tabs[i];
        tab.activity = activity;
        tab.unseen = activity == Activity::Idle;
        tab.changed = Instant::now() - Duration::from_secs(secs);
    }

    fn next_name(k: &Kennel) -> Option<String> {
        k.next_needing_you().map(|i| k.tabs[i].name())
    }

    #[test]
    fn waiting_tabs_come_first_oldest_first_then_finished_ones() {
        let mut k = kennel(&["a", "b", "c", "d", "e"]);
        assert_eq!(k.needing_you(), Vec::<usize>::new());
        assert_eq!(k.next_needing_you(), None);
        needs(&mut k, "a", Activity::Idle, 50);
        needs(&mut k, "b", Activity::Blocked, 10);
        needs(&mut k, "c", Activity::Blocked, 30);
        needs(&mut k, "d", Activity::Idle, 20);
        // Unseen but at work again: it has not finished.
        needs(&mut k, "e", Activity::Idle, 90);
        k.tabs[4].activity = Activity::Working;
        let order: Vec<String> = k.needing_you().iter().map(|&i| k.tabs[i].name()).collect();
        assert_eq!(order, ["c", "b", "a", "d"]);
    }

    #[test]
    fn snoozed_tabs_are_passed_by_until_the_snooze_ends() {
        use crate::attention::Until;
        let mut k = kennel(&["a", "b", "c", "d"]);
        needs(&mut k, "a", Activity::Blocked, 30);
        needs(&mut k, "b", Activity::Blocked, 20);
        needs(&mut k, "c", Activity::Idle, 10);
        let names = |k: &Kennel| -> Vec<String> {
            k.needing_you().iter().map(|&i| k.tabs[i].name()).collect()
        };
        let (a, c) = (id_of(&k, "a"), id_of(&k, "c"));
        k.nudges.snooze(a, Until::Opened);
        k.nudges
            .snooze(c, Until::At(SystemTime::now() + Duration::from_secs(1800)));
        assert_eq!(names(&k), ["b"]);
        // A snooze that ended counts for nothing.
        k.nudges
            .snooze(c, Until::At(SystemTime::now() - Duration::from_secs(1)));
        assert_eq!(names(&k), ["b", "c"]);
        // Opening a tab ends its snooze until you did.
        let at = k.index_of(a).unwrap();
        k.focus(at);
        assert_eq!(names(&k), ["a", "b", "c"]);
        // A closed tab leaves the book.
        k.nudges.snooze(c, Until::Opened);
        k.remove(c);
        assert_eq!(k.nudges.snoozed(c, SystemTime::now()), None);
    }

    #[test]
    fn snoozes_outlast_a_restart_until_they_end() {
        use crate::attention::Until;
        let tmp = tempfile::tempdir().unwrap();
        let (mut k, _) = Kennel::load(tmp.path().into(), "/home/me".into(), "/".into());
        for name in ["a", "b", "c", "d"] {
            k.insert(spec(name), None);
        }
        let now = SystemTime::now();
        let later = now + Duration::from_secs(1800);
        k.nudges.snooze(id_of(&k, "a"), Until::At(later));
        k.nudges.snooze(id_of(&k, "b"), Until::Opened);
        // One that already ended is not saved.
        k.nudges
            .snooze(id_of(&k, "c"), Until::At(now - Duration::from_secs(1)));
        k.save().unwrap();

        let (k, _) = Kennel::load(tmp.path().into(), "/home/me".into(), "/".into());
        let snoozed = |name: &str| k.nudges.snoozed(id_of(&k, name), now);
        // Read back to the second, never earlier than it was.
        let Some(Until::At(a)) = snoozed("a") else {
            panic!("a's snooze is gone");
        };
        assert!(a >= later && a < later + Duration::from_secs(1));
        assert_eq!(snoozed("b"), Some(Until::Opened));
        assert_eq!((snoozed("c"), snoozed("d")), (None, None));

        // One that ended while kennel was closed is gone at the next start.
        let mut saved = state::load(tmp.path()).0;
        saved.snoozes[3].until = Some(1);
        state::save(tmp.path(), &saved).unwrap();
        let (k, _) = Kennel::load(tmp.path().into(), "/home/me".into(), "/".into());
        assert_eq!(
            k.nudges.snoozed(id_of(&k, "d"), SystemTime::UNIX_EPOCH),
            None
        );
        assert!(k.nudges.snoozed(id_of(&k, "a"), now).is_some());
    }

    #[test]
    fn the_reminders_follow_the_tabs_that_wait() {
        let mut k = kennel(&["a", "b"]);
        // Seconds, not minutes: an Instant can't go back past when the
        // computer started, which on a fresh Windows runner is minutes ago.
        k.nudges.set_after(Some(Duration::from_secs(20)));
        needs(&mut k, "a", Activity::Blocked, 25);
        needs(&mut k, "b", Activity::Blocked, 5);
        k.note_waits();
        let (a, b) = (id_of(&k, "a"), id_of(&k, "b"));
        let due: Vec<u64> = k
            .nudges
            .due(SystemTime::now())
            .iter()
            .map(|d| d.0)
            .collect();
        assert_eq!(due, [a]);
        // Answered: b's reminder goes with its wait.
        k.set_activity(b, Activity::Working);
        k.note_waits();
        assert_eq!(k.nudges.next_deadline(), None);
    }

    #[test]
    fn going_round_visits_every_tab_that_needs_you() {
        let mut k = kennel(&["a", "b", "c", "d"]);
        needs(&mut k, "a", Activity::Blocked, 30);
        needs(&mut k, "b", Activity::Blocked, 20);
        needs(&mut k, "c", Activity::Idle, 10);
        // On d, which needs nothing: the oldest first.
        let mut seen = Vec::new();
        for _ in 0..4 {
            let next = k.next_needing_you().unwrap();
            seen.push(k.tabs[next].name());
            k.focus(next);
        }
        // c was finished news, and looking at it was the point.
        assert_eq!(seen, ["a", "b", "c", "a"]);
        assert!(!k.tabs[2].unseen);
    }

    #[test]
    fn only_the_active_tab_waiting_goes_nowhere() {
        let mut k = kennel(&["a", "b"]);
        needs(&mut k, "b", Activity::Blocked, 5);
        assert_eq!(k.tabs[k.active].name(), "b");
        assert_eq!(next_name(&k), None);
        needs(&mut k, "a", Activity::Blocked, 1);
        assert_eq!(next_name(&k).as_deref(), Some("a"));
    }

    #[test]
    fn a_tab_that_needs_you_in_a_shut_folder_still_gets_a_row() {
        let mut k = kennel(&["a", "b"]);
        let work = k.new_folder("work");
        k.place(id_of(&k, "a"), Some(work.clone()), None);
        k.toggle_folder(&work);
        needs(&mut k, "a", Activity::Blocked, 5);
        let next = k.next_needing_you().unwrap();
        assert!(k.hidden(next));
        k.focus(next);
        assert!(!k.hidden(next));
    }

    #[test]
    fn a_closed_tab_comes_back_as_it_was() {
        let tmp = tempfile::tempdir().unwrap();
        let (mut k, _) = Kennel::load(tmp.path().into(), "/home/me".into(), "/".into());
        let work = k.new_folder("work");
        let mut tab = spec("a");
        tab.provider = Provider::Claude;
        tab.session = Some("s1".into());
        tab.folder = Some(work.clone());
        tab.screen = Some("abc".into());
        // A new session closed while it waited for undo's first copy.
        let task = Some("fix the login test".to_string());
        tab.not_run = Some(kennel::state::NotRun { task: task.clone() });
        k.insert(tab.clone(), Some("fix the parser".into()));
        // The saved screen is deleted on close, so its name isn't kept.
        tab.screen = None;
        k.insert(spec("b"), None);
        let closed = k.remove(id_of(&k, "a")).unwrap();
        k.remember_closed(&closed).unwrap();
        assert_eq!(closed::load(tmp.path()).0, k.closed);
        assert_eq!(k.closed[0].title.as_deref(), Some("fix the parser"));

        assert_eq!(k.reopen(5), None);
        let Some(Reopened::Added(index)) = k.reopen(0) else {
            panic!("not reopened");
        };
        assert_eq!(k.tabs[index].spec, tab);
        assert_eq!(k.tabs[index].starts_new(false, None), (true, task));
        assert_eq!(k.tabs[index].title.as_deref(), Some("fix the parser"));
        assert_eq!(k.active, index);
        assert!(k.closed.is_empty());
    }

    #[test]
    fn reopening_an_open_session_switches_to_it() {
        let mut k = kennel(&["a", "b"]);
        k.tabs[0].spec.session = Some("s1".into());
        let mut gone = spec("old copy");
        gone.session = Some("s1".into());
        gone.folder = Some("deleted folder".into());
        closed::remember(&mut k.closed, Closed::new(gone.clone(), None));
        assert_eq!(k.reopen(0), Some(Reopened::Shown(0)));
        assert_eq!(k.tabs.len(), 2);
        assert!(k.closed.is_empty());

        // Gone from every tab, it comes back, outside the folder that is gone.
        gone.session = Some("s2".into());
        closed::remember(&mut k.closed, Closed::new(gone, None));
        let Some(Reopened::Added(index)) = k.reopen(0) else {
            panic!("not reopened");
        };
        assert_eq!(k.tabs[index].spec.folder, None);
        assert_eq!(k.tabs.len(), 3);
    }

    #[test]
    fn a_claude_session_from_before_a_clear_opens_in_the_tab_that_went_on_from_it() {
        let home = tempfile::tempdir().unwrap();
        let (old, new) = (
            "aaaaaaaa-0000-4000-8000-000000000001",
            "bbbbbbbb-0000-4000-8000-000000000002",
        );
        let dir = home.path().join(".claude/projects/-p");
        fs::create_dir_all(&dir).unwrap();
        let cleared = format!(
            "{{\"type\":\"user\"}}\n{{\"type\":\"continued-in\",\"continuedInSessionId\":\"{new}\"}}\n"
        );
        fs::write(dir.join(format!("{old}.jsonl")), cleared).unwrap();
        let mut k = kennel(&["a", "b"]);
        k.home = home.path().into();
        k.tabs[1].spec.provider = Provider::Claude;
        k.tabs[1].spec.session = Some(new.into());
        let mut asked = session(
            Provider::Claude,
            &home.path().join(".claude").to_string_lossy(),
        );
        asked.id = old.into();
        assert_eq!(k.tab_for(&asked), Some(1));
        // An id picked from the screen, with no agent or account to it.
        assert_eq!(k.tab_for_id(old), Some(1));
        assert_eq!(k.tab_for_id(new), Some(1));
        assert_eq!(k.tab_for_id("cccccccc-0000-4000-8000-000000000003"), None);
        // A codex id is only ever its own.
        asked.provider = Provider::Codex;
        assert_eq!(k.tab_for(&asked), None);
        // Reopening a closed tab that had the old id shows the same tab.
        let mut gone = spec("before the clear");
        (gone.provider, gone.session) = (Provider::Claude, Some(old.into()));
        closed::remember(&mut k.closed, Closed::new(gone, None));
        assert_eq!(k.reopen(0), Some(Reopened::Shown(1)));
    }

    #[test]
    fn a_session_opened_another_way_leaves_the_closed_list() {
        let mut k = kennel(&["a"]);
        let mut gone = spec("renamed");
        gone.session = Some("s1".into());
        closed::remember(&mut k.closed, Closed::new(gone.clone(), None));
        let mut shell = spec("older");
        shell.session = None;
        closed::remember(&mut k.closed, Closed::new(shell, None));
        // The picker's plain session row opens s1 with no name of its own.
        gone.name = None;
        k.insert(gone, Some("fix the parser".into()));
        assert_eq!(k.closed.len(), 1);
        assert_eq!(k.closed[0].tab.name.as_deref(), Some("older"));
    }

    #[test]
    fn a_sleeping_tab_reads_its_title_once() {
        let mut k = kennel(&["a"]);
        let now = Instant::now();
        k.tabs[0].title_due = Some(now);
        assert!(!k.due(now).is_empty());
        assert_eq!(k.deadline(), None);
        assert!(k.due(now + TITLE_EVERY).is_empty());
    }

    #[test]
    fn lookups_never_undo_a_newer_session() {
        let mut k = kennel(&["a"]);
        k.tabs[0].spec.session = Some("current".into());
        let found = |asked: &str| Found {
            tab: k.tabs[0].id,
            asked: Some(asked.into()),
            session: Some("cleared".into()),
            discovered: false,
            title: Some("fix the parser".into()),
        };
        let (stale, fresh) = (found("before"), found("current"));
        assert!(!k.learn(vec![stale], Instant::now()));
        assert_eq!(k.tabs[0].spec.session.as_deref(), Some("current"));
        assert!(k.learn(vec![fresh], Instant::now()));
        assert_eq!(k.tabs[0].spec.session.as_deref(), Some("cleared"));
        assert_eq!(k.tabs[0].title.as_deref(), Some("fix the parser"));
    }

    #[test]
    fn only_a_quiet_idle_background_tab_may_sleep() {
        let hour = Duration::from_secs(3600);
        let idle = || Idle {
            active: false,
            activity: Activity::Idle,
            quiet: hour,
            busy: Some(false),
            resumable: true,
            armed: false,
        };
        assert!(idle().may_sleep(hour));
        assert!(!idle().may_sleep(hour + Duration::from_secs(1)));
        let not = [
            Idle {
                active: true,
                ..idle()
            },
            Idle {
                activity: Activity::Working,
                ..idle()
            },
            Idle {
                activity: Activity::Blocked,
                ..idle()
            },
            // A shell running `sleep 1000`, a build or a server.
            Idle {
                busy: Some(true),
                ..idle()
            },
            // Its processes could not be read.
            Idle {
                busy: None,
                ..idle()
            },
            Idle {
                resumable: false,
                ..idle()
            },
            // Stopped at its usage limit, with continue armed for the reset:
            // asleep, it would miss it.
            Idle {
                armed: true,
                ..idle()
            },
        ];
        for idle in not {
            assert!(!idle.may_sleep(Duration::ZERO));
        }
    }

    #[test]
    fn leaving_a_tab_or_a_status_change_restarts_its_idle_time() {
        let mut k = kennel(&["a", "b"]);
        let long_ago = Instant::now() - Duration::from_secs(60);
        for tab in &mut k.tabs {
            tab.quiet_since = long_ago;
        }
        let before = Instant::now();
        k.focus(0);
        assert!(k.tabs[1].quiet_since >= before);
        assert_eq!(k.tabs[0].quiet_since, long_ago);
        k.insert(spec("c"), None);
        assert!(k.tabs[0].quiet_since >= before);
        let b = k.tabs[2].id;
        k.tabs[2].quiet_since = long_ago;
        k.set_activity(b, Activity::Idle);
        assert_eq!(k.tabs[2].quiet_since, long_ago);
        k.set_activity(b, Activity::Working);
        assert!(k.tabs[2].quiet_since >= before);
    }

    #[test]
    fn a_new_codex_tab_waits_for_its_session_before_sleeping() {
        let mut k = kennel(&["a"]);
        assert!(k.tabs[0].resumable());
        k.tabs[0].spec.provider = Provider::Codex;
        assert!(!k.tabs[0].resumable());
        k.tabs[0].spec.session = Some("019a".into());
        assert!(k.tabs[0].resumable());
    }

    // A rollout codex started at `at`, in `cwd`, under `home`'s ~/.codex.
    fn rollout(home: &Path, id: &str, cwd: &Path, at: SystemTime) {
        let secs = at.duration_since(SystemTime::UNIX_EPOCH).unwrap().as_secs();
        let (y, m, d) = kennel::text::civil_from_days((secs / 86_400) as i64);
        let s = secs % 86_400;
        let stamp = format!(
            "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.000Z",
            s / 3600,
            s / 60 % 60,
            s % 60
        );
        let dir = home.join(format!(".codex/sessions/{y:04}/{m:02}/{d:02}"));
        fs::create_dir_all(&dir).unwrap();
        let meta = serde_json::json!({
            "type": "session_meta",
            "payload": { "id": id, "timestamp": stamp, "cwd": cwd },
        });
        fs::write(
            dir.join(format!("rollout-x-{id}.jsonl")),
            format!("{meta}\n"),
        )
        .unwrap();
    }

    // Half a second into a second ten minutes ago: rollouts carry whole
    // seconds (see rollout), so no tab's start ties with a rollout's.
    fn ten_minutes_ago() -> SystemTime {
        let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
        SystemTime::UNIX_EPOCH
            + Duration::from_secs(now.unwrap().as_secs() - 600)
            + Duration::from_millis(500)
    }

    // Tab `i` becomes a new codex tab in `cwd`, started at `since`.
    fn new_codex(k: &mut Kennel, i: usize, cwd: &Path, since: SystemTime) {
        let tab = &mut k.tabs[i];
        tab.spec.provider = Provider::Codex;
        tab.spec.cwd = cwd.into();
        tab.discovery = Some(Discovery::new(since, Instant::now()));
    }

    // The codex in tab `i` starts working at `now`.
    fn codex_works(k: &mut Kennel, i: usize, now: Instant) {
        let id = k.tabs[i].id;
        k.set_activity(id, Activity::Working);
        assert!(k.look_again(id, now));
    }

    // The looks due at `now`, learned, and each tab's session after them.
    fn look(k: &mut Kennel, now: Instant) -> Vec<Option<String>> {
        let found = k.due(now).look_up();
        k.learn(found, now);
        k.tabs.iter().map(|t| t.spec.session.clone()).collect()
    }

    #[test]
    fn a_codex_tab_takes_no_session_before_its_codex_has_worked() {
        let home = tempfile::tempdir().unwrap();
        let work = tempfile::tempdir().unwrap();
        let since = ten_minutes_ago();
        let at = |secs| since + Duration::from_secs(secs);
        let mut k = kennel(&["a"]);
        k.home = home.path().into();
        new_codex(&mut k, 0, work.path(), since);
        // A codex in a terminal in the same folder begins after the tab did,
        // before the tab's own codex has written anything.
        let terminal = "019a0000-0000-7000-8000-00000000c001";
        rollout(home.path(), terminal, work.path(), at(5));
        let start = Instant::now();
        let looks = |k: &mut Kennel, at| k.due(at).jobs.iter().any(|j| j.codex.is_some());
        assert!(!looks(&mut k, start + DISCOVER_FOR), "no look before work");
        // Once it works its own rollout is there too, and it can't tell
        // which is its own.
        codex_works(&mut k, 0, start);
        rollout(
            home.path(),
            "019a0000-0000-7000-8000-00000000c002",
            work.path(),
            at(30),
        );
        assert_eq!(look(&mut k, start + DISCOVER_EVERY), [None]);
    }

    #[test]
    fn a_later_codex_tab_never_takes_an_earlier_ones_slow_rollout() {
        let home = tempfile::tempdir().unwrap();
        let work = tempfile::tempdir().unwrap();
        let base = ten_minutes_ago();
        let start = Instant::now();
        let soon = start + DISCOVER_EVERY;
        for (n, first_written) in [true, false].into_iter().enumerate() {
            let mut k = kennel(&["a", "b"]);
            k.home = home.path().into();
            let since = base + Duration::from_secs(100 * n as u64);
            let at = |ms| since + Duration::from_millis(ms);
            new_codex(&mut k, 0, work.path(), since);
            new_codex(&mut k, 1, work.path(), at(1_000));
            let first = format!("019a0000-0000-7000-8000-00000000{n}b01");
            let second = format!("019a0000-0000-7000-8000-00000000{n}b02");
            // The first tab's codex wrote its start time only after the
            // second tab began, and the second tab's codex works first.
            if first_written {
                rollout(home.path(), &first, work.path(), at(1_500));
            }
            codex_works(&mut k, 1, start);
            rollout(home.path(), &second, work.path(), at(3_000));
            let sessions = look(&mut k, soon);
            if first_written {
                // Both are there and either could be the second tab's.
                assert_eq!(sessions, [None, None]);
                codex_works(&mut k, 0, soon);
                assert_eq!(look(&mut k, soon + DISCOVER_EVERY), [None, None]);
            } else {
                // The first tab's codex had written nothing: the one there
                // is the second tab's, and the first finds its own later.
                assert_eq!(sessions, [None, Some(second.clone())]);
                rollout(home.path(), &first, work.path(), at(9_000));
                codex_works(&mut k, 0, soon);
                let sessions = look(&mut k, soon + DISCOVER_EVERY);
                assert_eq!(sessions, [Some(first), Some(second)]);
            }
        }
    }

    #[test]
    fn codex_tabs_opened_seconds_apart_in_one_folder_each_find_their_session() {
        let home = tempfile::tempdir().unwrap();
        let work = tempfile::tempdir().unwrap();
        let since = ten_minutes_ago();
        let at = |secs| since + Duration::from_secs(secs);
        let mut k = kennel(&["a", "b"]);
        k.home = home.path().into();
        new_codex(&mut k, 0, work.path(), since);
        new_codex(&mut k, 1, work.path(), at(5));
        let first = "019a0000-0000-7000-8000-000000000d01";
        let second = "019a0000-0000-7000-8000-000000000d02";
        rollout(home.path(), first, work.path(), at(1));
        rollout(home.path(), second, work.path(), at(6));
        let start = Instant::now();
        codex_works(&mut k, 0, start);
        codex_works(&mut k, 1, start);
        // The first tab sees both and waits; the second sees only its own,
        // so the first finds its own in the look after.
        let soon = start + DISCOVER_EVERY;
        let (first, second) = (Some(first.to_string()), Some(second.to_string()));
        assert_eq!(look(&mut k, soon), [None, second.clone()]);
        assert_eq!(look(&mut k, soon + DISCOVER_EVERY), [first, second]);
    }

    #[test]
    fn a_codex_tab_looks_for_its_session_each_time_codex_works() {
        let mut k = kennel(&["a"]);
        let id = k.tabs[0].id;
        k.tabs[0].spec.provider = Provider::Codex;
        let start = Instant::now();
        k.tabs[0].discovery = Some(Discovery::new(SystemTime::now(), start));
        assert!(!k.tabs[0].discovery.as_ref().unwrap().looking());
        assert_eq!(k.deadline(), None, "nothing ticks before codex works");
        assert!(!k.look_again(id, start), "only once codex is at work");
        k.set_activity(id, Activity::Working);
        assert!(k.look_again(id, start));
        assert!(!k.look_again(id, start), "already looking");
        let codex = |k: &mut Kennel, at| k.due(at).jobs.iter().any(|j| j.codex.is_some());
        assert!(
            !codex(&mut k, start),
            "the first look waits for the rollout"
        );
        assert!(codex(&mut k, start + DISCOVER_EVERY));
        let soon = start + DISCOVER_EVERY + Duration::from_secs(1);
        assert!(!codex(&mut k, soon), "one look per interval");
        // Its window passes with nothing found, and the next work starts
        // another.
        let late = start + DISCOVER_FOR;
        k.due(late);
        assert!(!k.tabs[0].discovery.as_ref().unwrap().looking());
        assert!(k.look_again(id, late));
    }

    #[test]
    fn a_slept_card_says_why_and_what_it_freed() {
        let slept = |secs, freed| Slept {
            after: Duration::from_secs(secs),
            freed,
            tight: false,
        };
        assert_eq!(
            slept(3600, Some(812 * 1024 * 1024)).describe(),
            "Slept after 1 h idle, frees 810 MB"
        );
        let tight = Slept {
            tight: true,
            ..slept(3600, Some(812 * 1024 * 1024))
        };
        assert_eq!(
            tight.describe(),
            "Slept when memory ran low, after 1 h idle, frees 810 MB"
        );
        assert_eq!(slept(900, None).describe(), "Slept after 15 min idle");
        assert_eq!(slept(5, None).describe(), "Slept after 5 s idle");
        assert_eq!(slept(4800, None).describe(), "Slept after 1 h 20 min idle");
        // Waking or sleeping by hand forgets it.
        let mut k = kennel(&["a"]);
        k.tabs[0].slept = Some(slept(900, None));
        k.tabs[0].stop();
        assert_eq!(k.tabs[0].slept, None);
    }

    #[test]
    fn a_missing_folder_fails_instead_of_launching() {
        let mut k = kennel(&["gone"]);
        assert!(k.launch(0, true).is_none());
        let Status::Failed(message) = &k.tabs[0].status else {
            panic!("tab did not fail");
        };
        assert_eq!(
            message,
            &crate::shown(
                "~/gone isn't there any more. Move it back and press Enter, or close this tab."
            )
        );
        // With wake-tab taken away in keys.json, the sentence names no key.
        crate::keys::set_for_test("wake-tab", &[]);
        assert!(k.launch(0, true).is_none());
        let Status::Failed(message) = &k.tabs[0].status else {
            panic!("tab did not fail");
        };
        assert_eq!(
            message,
            &crate::shown("~/gone isn't there any more. Move it back, or close this tab.")
        );
    }

    #[test]
    fn agent_changes_keep_hand_edits() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().to_path_buf();
        let agent = |name: &str| Agent {
            name: name.into(),
            command: name.into(),
            ..Agent::default()
        };
        let names = |k: &Kennel| k.agents.iter().map(|a| a.name.clone()).collect::<Vec<_>>();
        let (mut k, _) = Kennel::load(dir.clone(), "/home/me".into(), "/".into());
        k.add_agent(agent("a")).unwrap();
        // Written by hand while kennel runs.
        agents::save(&dir, &[agent("a"), agent("hand")]).unwrap();
        k.add_agent(agent("b")).unwrap();
        assert_eq!(names(&k), ["a", "hand", "b"]);
        assert_eq!(agents::load(&dir).0, k.agents);
        k.remove_agent("a").unwrap();
        assert_eq!(agents::load(&dir).0, [agent("hand"), agent("b")]);

        // A broken edit is moved aside and the last good list written back.
        fs::write(dir.join("agents.json"), "{ nope").unwrap();
        let err = k.add_agent(agent("c")).unwrap_err();
        assert!(err.contains("agents.json.bad"));
        assert_eq!(agents::load(&dir), (k.agents.clone(), None));
        assert_eq!(names(&k), ["hand", "b"]);
    }

    #[test]
    fn every_broken_file_is_reported() {
        let tmp = tempfile::tempdir().unwrap();
        for file in ["tabs.json", "agents.json", "closed.json"] {
            fs::write(tmp.path().join(file), "{ nope").unwrap();
        }
        let (_, warning) = Kennel::load(tmp.path().into(), "/home/me".into(), "/".into());
        let warning = warning.unwrap();
        for file in ["tabs.json.bad", "agents.json.bad", "closed.json.bad"] {
            assert!(warning.contains(file), "{warning}");
        }
    }

    // A tabs.json that is a folder can't be read; one that doesn't parse
    // is moved aside. Either way the turns it cut off wait for its tabs.
    #[test]
    fn turns_cut_off_are_kept_until_the_tabs_that_ran_them_load() {
        let turn = state::MidTurn {
            provider: Provider::Claude,
            session: "s1".into(),
            waiting: false,
        };
        for broken in [true, false] {
            let tmp = tempfile::tempdir().unwrap();
            let dir = tmp.path().to_path_buf();
            if broken {
                fs::write(dir.join("tabs.json"), "{ nope").unwrap();
            } else {
                fs::create_dir(dir.join("tabs.json")).unwrap();
            }
            state::save_mid_turn(&dir, std::slice::from_ref(&turn)).unwrap();
            let (k, _) = Kennel::load(dir.clone(), "/home/me".into(), "/".into());
            assert!(!k.tabs_loaded());
            assert!(k.take_mid_turn().is_empty());
            assert!(dir.join("mid-turn.json").is_file(), "broken: {broken}");
        }
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().to_path_buf();
        state::save_mid_turn(&dir, std::slice::from_ref(&turn)).unwrap();
        let (k, _) = Kennel::load(dir.clone(), "/home/me".into(), "/".into());
        assert!(k.tabs_loaded());
        assert_eq!(k.take_mid_turn(), [turn]);
        assert!(!dir.join("mid-turn.json").exists());
    }

    // Here each file is a folder, which can't be read; a disk that failed
    // for a moment or a file another program holds open is the same.
    #[test]
    fn files_that_could_not_be_read_are_never_saved_over() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().to_path_buf();
        let files = ["tabs.json", "agents.json", "closed.json"];
        for file in files {
            fs::create_dir(dir.join(file)).unwrap();
        }
        let (mut k, warning) = Kennel::load(dir.clone(), "/home/me".into(), "/".into());
        let warning = warning.unwrap();
        assert_eq!(
            warning.matches("saves nothing over it").count(),
            3,
            "{warning}"
        );
        k.insert(spec("new"), None);
        k.save().unwrap();
        let tab = k.remove(k.tabs[0].id).unwrap();
        k.remember_closed(&tab).unwrap();
        let agent = Agent {
            name: "mine".into(),
            command: "mine".into(),
            ..Agent::default()
        };
        assert!(k.add_agent(agent).is_err());
        let mut names: Vec<String> = fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        assert_eq!(names, ["agents.json", "closed.json", "tabs.json"]);
        for file in files {
            assert!(dir.join(file).is_dir(), "{file}");
        }
    }

    #[test]
    fn a_desktop_json_that_could_not_be_read_is_never_saved_over() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().to_path_buf();
        let file = dir.join("desktop.json");
        fs::write(&file, "what kennel never read").unwrap();
        let (mut k, _) = Kennel::load(dir.clone(), "/home/me".into(), "/".into());
        k.prefs_unread = true;
        let changed = Prefs {
            undo: true,
            ..Prefs::default()
        };
        k.save_prefs(&changed);
        writes::flush();
        assert_eq!(fs::read_to_string(&file).unwrap(), "what kennel never read");
        k.prefs_unread = false;
        k.save_prefs(&changed);
        writes::flush();
        assert_eq!(prefs::load(&dir).0, changed);
    }

    // Saves are written off the window's thread, the newest one last.
    #[test]
    fn many_saves_in_a_row_are_written_off_the_window_thread_and_leave_the_last() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().to_path_buf();
        let (k, _) = Kennel::load(dir.clone(), "/home/me".into(), "/".into());
        for size in 10..=24 {
            let step = Prefs {
                font_size: size as f32,
                ..Prefs::default()
            };
            k.save_prefs(&step);
        }
        writes::flush();
        assert_eq!(prefs::load(&dir).0.font_size, 24.);
        // Every one was written by the writer thread, none by this one.
        let written_on = prefs::written_on(&dir);
        assert!(!written_on.is_empty());
        assert!(
            written_on
                .iter()
                .all(|t| t.as_deref() == Some("kennel-writer")),
            "{written_on:?}"
        );
        let names: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert!(
            !names.iter().any(|n| n.to_string_lossy().ends_with(".tmp")),
            "{names:?}"
        );
    }

    const BEFORE: &str = "aaaaaaaa-0000-4000-8000-000000000001";
    const AFTER: &str = "bbbbbbbb-0000-4000-8000-000000000002";
    const LATER: &str = "cccccccc-0000-4000-8000-000000000003";

    // A kennel with one folder whose account is a fake claude folder in
    // `tmp`, where BEFORE went on in AFTER after a /clear, and a claude tab
    // in that folder running AFTER.
    fn cleared(tmp: &Path) -> (Kennel, String) {
        let claude = tmp.join("claude");
        let project = claude.join("projects/-work");
        fs::create_dir_all(&project).unwrap();
        let user = |id: &str| {
            format!(
                r#"{{"type":"user","sessionId":"{id}","cwd":{},"message":{{"role":"user","content":"fix the parser"}}}}"#,
                serde_json::to_string(tmp).unwrap()
            )
        };
        let cont = format!(
            r#"{{"type":"continued-in","sessionId":"{BEFORE}","continuedInSessionId":"{AFTER}"}}"#
        );
        fs::write(
            project.join(format!("{BEFORE}.jsonl")),
            format!("{}\n{}\n{cont}\n", user(BEFORE), user(BEFORE)),
        )
        .unwrap();
        fs::write(project.join(format!("{AFTER}.jsonl")), user(AFTER) + "\n").unwrap();
        let mut k = kennel(&[]);
        let work = k.new_folder("work");
        let mut env = BTreeMap::new();
        env.insert(
            "CLAUDE_CONFIG_DIR".to_string(),
            claude.display().to_string(),
        );
        k.set_folder_env(&work, env);
        let mut tab = spec("after");
        tab.cwd = tmp.into();
        tab.provider = Provider::Claude;
        tab.session = Some(AFTER.into());
        tab.folder = Some(work.clone());
        k.insert(tab, None);
        (k, work)
    }

    #[test]
    fn a_claude_tab_reads_its_earlier_sessions_with_their_turns() {
        let tmp = tempfile::tempdir().unwrap();
        let (k, _) = cleared(tmp.path());
        assert!(k.has_earlier(0));
        assert!(k.earlier(0).is_none());
        let found = k.earlier_lookup(0).unwrap().run();
        let mut k = k;
        assert!(k.learn_earlier(found));
        let earlier = k.earlier(0).unwrap();
        assert_eq!(earlier.len(), 1);
        assert_eq!(earlier[0].session.id, BEFORE);
        assert_eq!(earlier[0].turns, 2);
        // Read once for this session, it isn't read again.
        assert!(k.earlier_lookup(0).is_none());
    }

    #[test]
    fn a_tab_whose_session_moves_on_through_follow_gets_a_fresh_list() {
        let tmp = tempfile::tempdir().unwrap();
        let (mut k, _) = cleared(tmp.path());
        let found = k.earlier_lookup(0).unwrap().run();
        k.learn_earlier(found);
        assert!(k.earlier(0).is_some());
        // A /clear in the tab, as the title lookup follows it.
        let moved = Found {
            tab: k.tabs[0].id,
            asked: Some(AFTER.into()),
            session: Some(LATER.into()),
            discovered: false,
            title: None,
        };
        assert!(k.learn(vec![moved], Instant::now()));
        assert!(k.earlier(0).is_none());
        let lookup = k.earlier_lookup(0).unwrap();
        assert_eq!(lookup.session, LATER);
        // A list read for the old session while it moved on is dropped.
        let stale = EarlierFound {
            tab: k.tabs[0].id,
            session: AFTER.into(),
            list: Vec::new(),
        };
        assert!(!k.learn_earlier(stale));
        assert!(k.earlier(0).is_none());
    }

    #[test]
    fn codex_shells_and_your_own_agents_have_no_earlier_sessions() {
        let mut k = kennel(&["shell"]);
        let mut codex = spec("codex");
        codex.provider = Provider::Codex;
        codex.session = Some(AFTER.into());
        k.insert(codex, None);
        let mut agent = spec("agent");
        agent.provider = Provider::Claude;
        agent.session = Some(AFTER.into());
        agent.agent = Some("mine".into());
        k.insert(agent, None);
        let mut fresh = spec("new claude");
        fresh.provider = Provider::Claude;
        k.insert(fresh, None);
        for index in 0..k.tabs.len() {
            assert!(!k.has_earlier(index), "{:?}", k.tabs[index].spec.name);
            assert!(k.earlier_lookup(index).is_none());
        }
    }

    #[test]
    fn an_earlier_session_resumes_as_itself_while_another_tab_runs_the_one_after_it() {
        let tmp = tempfile::tempdir().unwrap();
        let (mut k, work) = cleared(tmp.path());
        let found = k.earlier_lookup(0).unwrap().run();
        k.learn_earlier(found);
        let before = k.earlier(0).unwrap()[0].session.clone();
        let (index, new) = k.open_earlier(&before, Some(work));
        assert!(new);
        assert_eq!(k.active, index);
        assert_eq!(k.tabs[index].spec.session.as_deref(), Some(BEFORE));
        let launch = k.launch(index, false).unwrap();
        assert_eq!(launch.args, ["--resume", BEFORE]);
        assert_eq!(k.tabs[index].spec.session.as_deref(), Some(BEFORE));
        // Its title lookup doesn't move it on to the other tab's session,
        // and its title is read from its own.
        k.tabs[index].title = None;
        let found = follow(&k, index);
        assert_eq!(found[0].session, None);
        k.learn(found, Instant::now());
        assert_eq!(k.tabs[index].spec.session.as_deref(), Some(BEFORE));
        let roots = k.roots(Place::of(&k.tabs[index].spec));
        let own = sessions::title(&roots, Provider::Claude, BEFORE);
        assert!(own.is_some());
        assert_eq!(k.tabs[index].title, own);
        // Nor does one that raced another tab onto that session.
        let follow = Found {
            tab: k.tabs[index].id,
            asked: Some(BEFORE.into()),
            session: Some(AFTER.into()),
            discovered: false,
            title: Some("the other tab's title".into()),
        };
        assert!(!k.learn(vec![follow], Instant::now()));
        assert_eq!(k.tabs[index].spec.session.as_deref(), Some(BEFORE));
        // Opened again, its own tab is shown.
        assert_eq!(k.open_earlier(&before, None), (index, false));
    }

    // A tab's title refresh, as `due` asks it for a running claude tab.
    fn follow(k: &Kennel, index: usize) -> Vec<Found> {
        let tab = &k.tabs[index];
        Lookups {
            taken: Vec::new(),
            jobs: vec![Job {
                tab: tab.id,
                roots: k.roots(Place::of(&tab.spec)).at(&tab.spec.cwd),
                provider: tab.spec.provider,
                cwd: tab.spec.cwd.clone(),
                session: tab.spec.session.clone(),
                title: true,
                follow: true,
                hold: k.hold(tab.id),
                codex: None,
                recheck: false,
                pid: None,
            }],
        }
        .look_up()
    }

    #[test]
    fn an_earlier_session_stays_itself_once_the_tab_after_it_closes() {
        let tmp = tempfile::tempdir().unwrap();
        let (mut k, work) = cleared(tmp.path());
        let found = k.earlier_lookup(0).unwrap().run();
        k.learn_earlier(found);
        let before = k.earlier(0).unwrap()[0].session.clone();
        let (index, _) = k.open_earlier(&before, Some(work));
        assert_eq!(k.launch(index, false).unwrap().args, ["--resume", BEFORE]);
        let id = k.tabs[index].id;
        // The tab on AFTER closes before you type in this one.
        k.tabs.retain(|t| t.id == id);
        let found = follow(&k, 0);
        assert_eq!(found[0].session, None);
        assert!(!k.learn(found, Instant::now()));
        assert_eq!(k.tabs[0].spec.session.as_deref(), Some(BEFORE));
        // What reads its transcript reads its own, not AFTER's.
        let roots = k.roots(Place::of(&k.tabs[0].spec));
        let own = launch::claude_transcript(&roots, BEFORE);
        assert!(own.is_some());
        let read = kennel::turn::transcript(&roots, Provider::Claude, BEFORE, &k.hold(id));
        assert_eq!(read, own);
        // AFTER opened again from the picker is not this tab.
        assert_eq!(k.tab_for_id(AFTER), None);
        // Used again and cleared into LATER, it follows its own /clear.
        let path = own.unwrap();
        let mut text = fs::read_to_string(&path).unwrap();
        text.push_str(&format!(
            "{}\n{}\n",
            r#"{"type":"user","message":{"role":"user","content":"and the lexer"}}"#,
            format_args!(
                r#"{{"type":"continued-in","sessionId":"{BEFORE}","continuedInSessionId":"{LATER}"}}"#
            ),
        ));
        fs::write(&path, text).unwrap();
        let found = follow(&k, 0);
        assert_eq!(found[0].session.as_deref(), Some(LATER));
        assert!(k.learn(found, Instant::now()));
        assert_eq!(k.tabs[0].spec.session.as_deref(), Some(LATER));
        assert_eq!(k.hold(id), Hold::default());
    }

    #[test]
    fn with_no_tab_on_the_session_after_it_an_earlier_one_follows_its_clear() {
        let tmp = tempfile::tempdir().unwrap();
        let (mut k, _) = cleared(tmp.path());
        k.tabs[0].spec.session = Some(BEFORE.into());
        let launch = k.launch(0, false).unwrap();
        assert_eq!(launch.args, ["--resume", AFTER]);
        assert_eq!(k.tabs[0].spec.session.as_deref(), Some(AFTER));
    }

    #[test]
    fn a_saved_set_opens_its_tabs_in_one_new_folder_with_new_sessions() {
        let tmp = tempfile::tempdir().unwrap();
        let state = tmp.path().join("state");
        let api = tmp.path().join("api");
        fs::create_dir_all(api.join("web")).unwrap();
        let (mut k, warning) = Kennel::load(state.clone(), "/home/me".into(), "/".into());
        assert_eq!(warning, None);
        let work = k.new_folder("api");
        let mut env = BTreeMap::new();
        env.insert(
            "CLAUDE_CONFIG_DIR".to_string(),
            "~/.claude-work".to_string(),
        );
        k.set_folder_env(&work, env.clone());
        let mut tab = |provider: Provider, cwd: PathBuf, agent: Option<&str>| {
            let mut spec = spec("x");
            spec.name = None;
            spec.provider = provider;
            spec.cwd = cwd;
            spec.agent = agent.map(String::from);
            spec.folder = Some(work.clone());
            spec.session = Some("old-session".into());
            k.insert(spec, None)
        };
        let claude = tab(Provider::Claude, api.clone(), None);
        tab(Provider::Codex, api.clone(), None);
        tab(Provider::Shell, api.join("web"), None);
        tab(Provider::Shell, api.clone(), Some("opencode"));
        k.tabs[claude].spec.note = Some("the endpoints".into());
        k.tabs[claude].spec.brake = Some(kennel::state::Brake::five_hour(40));

        assert_eq!(k.save_set(&work, " api  set ").unwrap(), "api set");
        assert!(k.save_set(&work, "API SET").is_err());
        assert!(state.join("sets.json").is_file());
        // A hand edit gives the shell a task; kennel reads it again.
        let (mut file, _) = sets::load(&state);
        file.sets[0].tabs[2].task = Some("bun run dev".into());
        file.sets[0].tabs[0].task = Some("fix the failing test".into());
        sets::save(&state, &file).unwrap();
        assert_eq!(k.reload_sets(), None);

        let copy = tmp.path().join("api-copy");
        fs::create_dir_all(copy.join("web")).unwrap();
        let set = k.sets[0].clone();
        let (tabs, folders) = (k.tabs.len(), k.folders.len());
        let opened = k.open_set(&set, &copy).unwrap();
        assert_eq!(opened.len(), 4);
        assert_eq!(k.tabs.len(), tabs + 4);
        assert_eq!(k.folders.len(), folders + 1);
        let folder = k.folders.last().unwrap().clone();
        assert_eq!(folder.name, "api set");
        assert_eq!(folder.env, env);
        let new: Vec<&Tab> = opened.iter().map(|(id, _)| k.by_id(*id).unwrap()).collect();
        assert!(
            new.iter()
                .all(|t| t.spec.folder.as_deref() == Some(folder.id.as_str()))
        );
        assert!(new.iter().all(|t| t.spec.session.is_none()));
        let providers: Vec<Provider> = new.iter().map(|t| t.spec.provider).collect();
        assert_eq!(
            providers,
            [
                Provider::Claude,
                Provider::Codex,
                Provider::Shell,
                Provider::Shell
            ]
        );
        assert_eq!(new[3].spec.agent.as_deref(), Some("opencode"));
        assert_eq!(new[0].spec.note.as_deref(), Some("the endpoints"));
        assert_eq!(new[0].spec.brake, Some(kennel::state::Brake::five_hour(40)));
        assert_eq!(new[2].spec.cwd, copy.join("web"));
        assert_eq!(opened[0].1.as_deref(), Some("fix the failing test"));
        assert_eq!(opened[2].1.as_deref(), Some("bun run dev"));
        // Tasks stay in sets.json: tabs.json has only ordinary tabs.
        k.save().unwrap();
        let text = fs::read_to_string(state.join("tabs.json")).unwrap();
        assert!(!text.contains("bun run dev") && !text.contains("task"));
        assert_eq!(state::load(&state).0.tabs.len(), tabs + 4);
    }

    #[test]
    fn a_set_whose_folder_is_missing_here_starts_that_tab_in_the_base() {
        let tmp = tempfile::tempdir().unwrap();
        let (mut k, _) = Kennel::load(tmp.path().join("state"), "/home/me".into(), "/".into());
        let set = Set {
            name: "web".into(),
            tabs: vec![sets::SetTab {
                rel_cwd: "gone".into(),
                ..sets::SetTab::default()
            }],
            ..Set::default()
        };
        let opened = k.open_set(&set, tmp.path()).unwrap();
        assert_eq!(k.by_id(opened[0].0).unwrap().spec.cwd, tmp.path());
        let mut escapes = set.clone();
        escapes.tabs[0].rel_cwd = "../x".into();
        let folders = k.folders.len();
        assert!(k.open_set(&escapes, tmp.path()).is_err());
        assert_eq!(k.folders.len(), folders);
    }

    #[test]
    fn sets_are_renamed_and_deleted_in_the_file() {
        let tmp = tempfile::tempdir().unwrap();
        let state = tmp.path().join("state");
        let (mut k, _) = Kennel::load(state.clone(), "/home/me".into(), "/".into());
        let work = k.new_folder("work");
        let mut one = spec("a");
        one.folder = Some(work.clone());
        k.insert(one, None);
        assert!(k.save_set("no-such-folder", "x").is_err());
        k.save_set(&work, "first").unwrap();
        k.save_set(&work, "second").unwrap();
        assert!(k.rename_set("first", "Second").is_err());
        assert_eq!(k.rename_set("first", "First").unwrap(), "First");
        k.delete_set("second").unwrap();
        let (file, _) = sets::load(&state);
        let names: Vec<&str> = file.sets.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["First"]);
        assert_eq!(k.sets, file.sets);
    }

    const ACME_ID: &str = "acacacac-0000-4000-8000-00000000000a";

    // kennel with a home of its own, a folder "acme" whose tabs use the
    // claude account in `home`/.claude-acme, and a claude tab in it whose
    // conversation is there.
    fn acme(home: &Path) -> (Kennel, String, u64) {
        let account = home.join(".claude-acme");
        let project = account.join("projects/-w");
        fs::create_dir_all(&project).unwrap();
        let line = format!(r#"{{"type":"user","sessionId":"{ACME_ID}"}}"#);
        fs::write(project.join(format!("{ACME_ID}.jsonl")), line + "\n").unwrap();
        let missing = home.join("no-state");
        let (mut k, _) = Kennel::load(missing, home.into(), "/".into());
        let folder = k.new_folder("acme");
        let env = BTreeMap::from([(
            "CLAUDE_CONFIG_DIR".to_string(),
            account.display().to_string(),
        )]);
        k.set_folder_env(&folder, env);
        let mut tab = spec("acme");
        tab.cwd = home.into();
        tab.provider = Provider::Claude;
        tab.session = Some(ACME_ID.into());
        tab.folder = Some(folder.clone());
        k.insert(tab, None);
        let id = k.tabs[0].id;
        let launch = k.launch(0, false).unwrap();
        assert_eq!(launch.args, ["--resume", ACME_ID]);
        assert_eq!(k.tabs[0].spec.account, Some(account));
        (k, folder, id)
    }

    // What waking the tab does now: the command, or why it failed.
    fn wake(k: &mut Kennel, id: u64) -> Result<Vec<String>, String> {
        let index = k.index_of(id).unwrap();
        k.tabs[index].status = Status::Sleeping;
        match k.launch(index, false) {
            Some(launch) => Ok(launch.args),
            None => match &k.tabs[index].status {
                Status::Failed(text) => Err(text.clone()),
                _ => Err(String::new()),
            },
        }
    }

    #[test]
    fn a_tab_dragged_off_its_account_fails_with_the_way_back_instead_of_starting_blank() {
        let home = tempfile::tempdir().unwrap();
        let (mut k, folder, id) = acme(home.path());
        assert!(k.place(id, Group::Loose(None), None));
        assert_eq!(k.newly_off_account(), 1);
        assert_eq!(k.newly_off_account(), 0, "said once");
        let text = wake(&mut k, id).unwrap_err();
        assert!(text.contains(".claude-acme"), "{text}");
        assert!(text.contains("Move the tab back to acme"), "{text}");
        let moved = k.by_id(id).unwrap().moved.clone().unwrap();
        assert_eq!(moved.back.and_then(|b| b.folder), Some(folder.clone()));
        // The card's way back.
        assert!(k.move_back(id));
        assert_eq!(wake(&mut k, id).unwrap(), ["--resume", ACME_ID]);
        assert_eq!(k.newly_off_account(), 0);
        // Or a new session where it is now, which never reuses the id.
        k.place(id, Group::Loose(None), None);
        let index = k.index_of(id).unwrap();
        k.tabs[index].status = Status::Sleeping;
        let fresh = k.launch(index, true).unwrap();
        assert!(!fresh.args.iter().any(|a| a == ACME_ID), "{:?}", fresh.args);
    }

    #[test]
    fn deleting_a_folder_that_holds_an_account_asks_and_its_tab_finds_its_session_there() {
        let home = tempfile::tempdir().unwrap();
        let (mut k, folder, id) = acme(home.path());
        let empty = k.new_folder("empty");
        let deleting = |k: &mut Kennel, id: &str| {
            let id = id.to_string();
            k.account_shifts(move |k| {
                k.delete_folder(&id);
            })
            .len()
        };
        assert_eq!(deleting(&mut k, &empty), 0);
        assert_eq!(deleting(&mut k, &folder), 1);
        k.delete_folder(&folder);
        let text = wake(&mut k, id).unwrap_err();
        // No folder points there any more: the tab still knows where it ran.
        assert!(
            text.contains("no workspace or folder points there"),
            "{text}"
        );
        assert_eq!(k.by_id(id).unwrap().moved.as_ref().unwrap().back, None);
    }

    // Its folder is in another workspace now: the way back names it and
    // takes the tab there, where it resumes.
    #[test]
    fn moving_back_to_a_folder_in_another_workspace_takes_the_tab_there() {
        let home = tempfile::tempdir().unwrap();
        let (mut k, folder, id) = acme(home.path());
        let clients = k.new_workspace("Clients");
        k.move_folder_to_workspace(&folder, clients);
        assert_eq!(k.space_of_id(id), Some(clients));
        k.move_to_workspace(id, 0);
        k.switch_workspace(0);
        assert_eq!(k.space_of_id(id), Some(0));
        assert_eq!(k.by_id(id).unwrap().spec.folder, None);
        let text = wake(&mut k, id).unwrap_err();
        assert!(text.contains("back to acme in Clients"), "{text}");
        assert!(k.move_back(id));
        assert_eq!(k.space_of_id(id), Some(clients));
        assert_eq!(k.space, clients);
        assert_eq!(k.tab().map(|t| t.id), Some(id));
        assert_eq!(wake(&mut k, id).unwrap(), ["--resume", ACME_ID]);
    }

    // A folder for the account in the tab's own workspace comes first.
    #[test]
    fn the_way_back_prefers_a_folder_in_the_tabs_own_workspace() {
        let home = tempfile::tempdir().unwrap();
        let (mut k, folder, id) = acme(home.path());
        let env = k.folder(&folder).unwrap().env.clone();
        let clients = k.new_workspace("Clients");
        k.move_folder_to_workspace(&folder, clients);
        k.move_to_workspace(id, 0);
        k.switch_workspace(0);
        let near = k.new_folder("acme here");
        k.set_folder_env(&near, env);
        wake(&mut k, id).unwrap_err();
        let moved = k.by_id(id).unwrap().moved.clone().unwrap();
        assert_eq!(moved.back.and_then(|b| b.folder), Some(near));
    }

    #[test]
    fn editing_a_folders_account_asks_and_its_tab_finds_its_session_there() {
        let home = tempfile::tempdir().unwrap();
        let (mut k, folder, id) = acme(home.path());
        let typo = BTreeMap::from([(
            "CLAUDE_CONFIG_DIR".to_string(),
            home.path().join(".claude-acem").display().to_string(),
        )]);
        let same = k.folder(&folder).unwrap().env.clone();
        let editing = |k: &mut Kennel, env: &BTreeMap<String, String>| {
            let (id, env) = (folder.clone(), env.clone());
            k.account_shifts(move |k| k.set_folder_env(&id, env)).len()
        };
        assert_eq!(editing(&mut k, &same), 0);
        assert_eq!(editing(&mut k, &typo), 1);
        k.set_folder_env(&folder, typo);
        let text = wake(&mut k, id).unwrap_err();
        assert!(text.contains(".claude-acme"), "{text}");
        k.set_folder_env(&folder, same);
        assert_eq!(wake(&mut k, id).unwrap(), ["--resume", ACME_ID]);
    }

    // A rollout under the codex folder `codex`, its path for a tab's open
    // files.
    // Today's day folder (UTC): kennel looks for a codex tab's rollout only
    // in the last few days' folders, so a fixed date would age out.
    fn today(codex: &Path) -> PathBuf {
        let secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs();
        let (y, m, d) = kennel::text::civil_from_days((secs / 86_400) as i64);
        codex.join(format!("sessions/{y}/{m:02}/{d:02}"))
    }

    fn held_rollout(codex: &Path, id: &str, cwd: &Path, stamp: &str) -> PathBuf {
        let day = today(codex);
        fs::create_dir_all(&day).unwrap();
        let path = day.join(format!("rollout-2999-01-01T00-00-00-{id}.jsonl"));
        let meta = serde_json::json!({
            "type": "session_meta",
            "payload": { "id": id, "timestamp": stamp, "cwd": cwd },
        });
        fs::write(&path, format!("{meta}\n")).unwrap();
        path
    }

    fn codex_job(k: &Kennel, index: usize, since: Option<SystemTime>, pid: u32) -> Job {
        let tab = &k.tabs[index];
        Job {
            tab: tab.id,
            roots: k.roots(Place::of(&tab.spec)).at(&tab.spec.cwd),
            provider: Provider::Codex,
            cwd: tab.spec.cwd.clone(),
            session: tab.spec.session.clone(),
            title: false,
            follow: false,
            hold: k.hold(tab.id),
            codex: since,
            recheck: since.is_none(),
            pid: Some(pid),
        }
    }

    #[test]
    fn two_codex_tabs_opened_a_second_apart_each_learn_the_session_their_codex_writes() {
        let home = tempfile::tempdir().unwrap();
        let work = tempfile::tempdir().unwrap();
        let missing = home.path().join("no-state");
        let (mut k, _) = Kennel::load(missing, home.path().into(), "/".into());
        for name in ["one", "two"] {
            let mut tab = spec(name);
            tab.cwd = work.path().into();
            tab.provider = Provider::Codex;
            k.insert(tab, None);
        }
        let since = SystemTime::now() - Duration::from_secs(60);
        // Far in the future, so by time alone both began after either tab.
        let stamp = |secs| format!("2999-01-01T00:00:0{secs}.000Z");
        let codex = home.path().join(".codex");
        let first = held_rollout(
            &codex,
            "c0dec0de-0000-4000-8000-000000000001",
            work.path(),
            &stamp(2),
        );
        let second = held_rollout(
            &codex,
            "c0dec0de-0000-4000-8000-000000000002",
            work.path(),
            &stamp(3),
        );
        let lookups = Lookups {
            taken: Vec::new(),
            jobs: vec![
                codex_job(&k, 1, Some(since), 2),
                codex_job(&k, 0, Some(since + Duration::from_secs(1)), 1),
            ],
        };
        let open = |pid| match pid {
            1 => Some(vec![PathBuf::from("/dev/null"), first.clone()]),
            2 => Some(vec![second.clone()]),
            _ => None,
        };
        let found = lookups.look_up_with(open);
        assert!(k.learn(found, Instant::now()));
        let sessions: Vec<&str> = k
            .tabs
            .iter()
            .filter_map(|t| t.spec.session.as_deref())
            .collect();
        assert_eq!(
            sessions,
            [
                "c0dec0de-0000-4000-8000-000000000001",
                "c0dec0de-0000-4000-8000-000000000002"
            ]
        );
        // After /resume in the first tab its codex holds another rollout,
        // and the tab follows it there.
        let resumed = held_rollout(
            &codex,
            "c0dec0de-0000-4000-8000-000000000003",
            work.path(),
            &stamp(0),
        );
        let lookups = Lookups {
            taken: k
                .tabs
                .iter()
                .filter_map(|t| t.spec.session.clone())
                .collect(),
            jobs: vec![codex_job(&k, 0, None, 1)],
        };
        let found = lookups.look_up_with(|_| Some(vec![resumed.clone()]));
        assert!(k.learn(found, Instant::now()));
        assert_eq!(
            k.tabs[0].spec.session.as_deref(),
            Some("c0dec0de-0000-4000-8000-000000000003")
        );
    }

    // The agent in a codex tab runs `codex exec` as a tool call: the tab's
    // tree holds its own rollout and the child's. A recheck then keeps the
    // tab on its conversation, so a restart resumes that and not the exec.
    #[test]
    fn a_codex_tab_stays_on_its_conversation_while_a_child_codex_writes_another() {
        let home = tempfile::tempdir().unwrap();
        let work = tempfile::tempdir().unwrap();
        let missing = PathBuf::from("/nonexistent/kennel-state");
        let (mut k, _) = Kennel::load(missing, home.path().into(), "/".into());
        let mut tab = spec("one");
        tab.cwd = work.path().into();
        tab.provider = Provider::Codex;
        tab.session = Some("c0dec0de-0000-4000-8000-000000000001".into());
        k.insert(tab, None);
        let codex = home.path().join(".codex");
        let stamp = "2026-11-16T10:00:00.000Z";
        let own = held_rollout(
            &codex,
            "c0dec0de-0000-4000-8000-000000000001",
            work.path(),
            stamp,
        );
        let exec = today(&codex).join("rollout-2026-11-16T10-01-00-exec.jsonl");
        let meta = serde_json::json!({
            "type": "session_meta",
            "payload": {
                "id": "c0dec0de-0000-4000-8000-0000000000e1",
                "timestamp": stamp,
                "cwd": work.path(),
                "originator": "codex_exec",
                "source": "exec",
            },
        });
        fs::write(&exec, format!("{meta}\n")).unwrap();
        for open in [vec![own.clone(), exec.clone()], vec![exec.clone()]] {
            let lookups = Lookups {
                taken: vec!["c0dec0de-0000-4000-8000-000000000001".into()],
                jobs: vec![codex_job(&k, 0, None, 1)],
            };
            let found = lookups.look_up_with(|_| Some(open.clone()));
            k.learn(found, Instant::now());
            assert_eq!(
                k.tabs[0].spec.session.as_deref(),
                Some("c0dec0de-0000-4000-8000-000000000001")
            );
        }
    }

    #[test]
    fn a_moved_tabs_resume_command_resumes_it_in_the_account_its_session_is_in() {
        let home = tempfile::tempdir().unwrap();
        let (mut k, folder, id) = acme(home.path());
        let account = home.path().join(".claude-acme").display().to_string();
        let var = |vars: &[(String, String)]| -> Vec<String> {
            (vars.iter())
                .filter(|(key, _)| key == "CLAUDE_CONFIG_DIR")
                .map(|(_, value)| value.clone())
                .collect()
        };
        assert!(k.place(id, Group::Loose(None), None));
        let (vars, launch) = k.resume_elsewhere(k.index_of(id).unwrap()).unwrap();
        assert_eq!(var(&vars), std::slice::from_ref(&account));
        assert_eq!(launch.args, ["--resume", ACME_ID]);
        // Back in its folder, the folder's own variable, said once.
        k.place(id, Group::In(folder), None);
        let (vars, launch) = k.resume_elsewhere(k.index_of(id).unwrap()).unwrap();
        assert_eq!(var(&vars), [account]);
        assert_eq!(launch.args, ["--resume", ACME_ID]);
    }

    #[test]
    fn a_tab_already_off_its_account_when_kennel_starts_is_not_said_to_have_just_moved() {
        let home = tempfile::tempdir().unwrap();
        let (mut k, _, id) = acme(home.path());
        assert!(k.place(id, Group::Loose(None), None));
        assert_eq!(k.newly_off_account(), 1);
        k.save().unwrap();
        let state = home.path().join("no-state");
        let (mut k, _) = Kennel::load(state, home.path().into(), "/".into());
        assert_eq!(k.newly_off_account(), 0);
        // It still fails with the way back when it wakes.
        let id = k.tabs[0].id;
        assert!(wake(&mut k, id).unwrap_err().contains(".claude-acme"));
    }

    // The look before a wake goes by when the tab's program last stopped
    // (ui/wake_look.rs): a sleep or an exit says, a tab that never ran
    // doesn't.
    #[test]
    fn a_tab_remembers_when_its_program_last_stopped() {
        let home = tempfile::tempdir().unwrap();
        let (mut k, _) = Kennel::load(home.path().join("no-state"), home.path().into(), "/".into());
        k.insert(spec("one"), None);
        let tab = &mut k.tabs[0];
        tab.stop();
        assert_eq!(tab.stopped, None, "never ran");
        let before = SystemTime::now();
        tab.began(Some(7), Instant::now());
        tab.stop();
        assert!(
            tab.stopped
                .is_some_and(|s| s.at >= before && s.pid == Some(7))
        );
        let slept = tab.stopped;
        // Stopping a tab that is asleep already changes nothing.
        tab.stop();
        assert_eq!(tab.stopped, slept);
        let id = tab.id;
        k.tabs[0].began(Some(8), Instant::now());
        k.exited(id, 1, Vec::new());
        let exited = k.tabs[0].stopped.unwrap();
        assert!(exited.at >= slept.unwrap().at);
        assert_eq!(exited.pid, Some(8));
    }

    // Two codex tabs started in one folder, their programs `pid` 1 and 2.
    fn two_codex(home: &Path, work: &Path, now: Instant) -> Kennel {
        let missing = home.join("no-state");
        let (mut k, _) = Kennel::load(missing, home.into(), "/".into());
        for (name, pid) in [("one", 1), ("two", 2)] {
            let mut tab = spec(name);
            tab.cwd = work.into();
            tab.provider = Provider::Codex;
            k.insert(tab, None);
            let index = k.tabs.len() - 1;
            k.tabs[index].began(Some(pid), now);
        }
        k
    }

    // Every tab starts working, and the lookups that are due then run.
    fn work_and_look(
        k: &mut Kennel,
        now: Instant,
        open: impl Fn(u32) -> Option<Vec<PathBuf>>,
    ) -> bool {
        let ids: Vec<u64> = k.tabs.iter().map(|t| t.id).collect();
        for id in ids {
            k.set_activity(id, Activity::Idle);
            k.set_activity(id, Activity::Working);
            k.look_again(id, now);
        }
        let found = k.due(now + DISCOVER_EVERY).look_up_with(open);
        k.learn(found, now + DISCOVER_EVERY)
    }

    #[test]
    fn running_codex_tabs_learn_and_follow_the_rollouts_their_own_programs_hold() {
        let home = tempfile::tempdir().unwrap();
        let work = tempfile::tempdir().unwrap();
        let now = Instant::now();
        let mut k = two_codex(home.path(), work.path(), now);
        let codex = home.path().join(".codex");
        let stamp = |secs| format!("2999-01-01T00:00:0{secs}.000Z");
        let one = "c0dec0de-0000-4000-8000-000000000001";
        let two = "c0dec0de-0000-4000-8000-000000000002";
        let first = held_rollout(&codex, one, work.path(), &stamp(3));
        let second = held_rollout(&codex, two, work.path(), &stamp(2));
        // By time alone the two are one rollout too many for either tab.
        let open = |pid| match pid {
            1 => Some(vec![first.clone()]),
            2 => Some(vec![second.clone()]),
            _ => None,
        };
        assert!(work_and_look(&mut k, now, open));
        let sessions: Vec<Option<&str>> =
            (k.tabs.iter()).map(|t| t.spec.session.as_deref()).collect();
        assert_eq!(sessions, [Some(one), Some(two)]);
        // After /resume in the first tab, its codex holds another rollout,
        // and the tab follows it the next time it works.
        let three = "c0dec0de-0000-4000-8000-000000000003";
        let resumed = held_rollout(&codex, three, work.path(), &stamp(0));
        let later = now + Duration::from_secs(10);
        let open = |pid| match pid {
            1 => Some(vec![resumed.clone()]),
            2 => Some(vec![second.clone()]),
            _ => None,
        };
        assert!(work_and_look(&mut k, later, open));
        assert_eq!(k.tabs[0].spec.session.as_deref(), Some(three));
        assert_eq!(k.tabs[1].spec.session.as_deref(), Some(two));
        // A stopped tab has no program to read, so it doesn't look.
        k.tabs[0].stop();
        k.tabs[0].activity = Activity::Working;
        assert!(!k.look_again(k.tabs[0].id, later));
    }

    #[test]
    fn a_codex_tab_whose_files_can_be_read_never_takes_a_rollout_by_time() {
        let home = tempfile::tempdir().unwrap();
        let work = tempfile::tempdir().unwrap();
        let now = Instant::now();
        let mut k = two_codex(home.path(), work.path(), now);
        k.remove(k.tabs[1].id);
        // A codex started in a terminal in the same folder; the tab's own
        // has opened no rollout yet.
        let theirs = "c0dec0de-0000-4000-8000-00000000000f";
        held_rollout(
            &home.path().join(".codex"),
            theirs,
            work.path(),
            "2999-01-01T00:00:01.000Z",
        );
        let nothing = |_| Some(vec![PathBuf::from("/dev/null")]);
        assert!(!work_and_look(&mut k, now, nothing));
        assert_eq!(k.tabs[0].spec.session, None);
        // Where the files can't be read, time is all there is to go by.
        let later = now + Duration::from_secs(5);
        assert!(work_and_look(&mut k, later, |_| None));
        assert_eq!(k.tabs[0].spec.session.as_deref(), Some(theirs));
    }

    // codex 0.157 and later run one shared server per account, which
    // writes every rollout: no tab's tree holds one, and the tabs go by
    // time. Two tabs that began together in one folder see two new
    // rollouts there and take neither, so neither resumes the other's;
    // once one learned its own, the other's is the only one left.
    #[test]
    fn codex_tabs_under_codexs_shared_server_learn_their_sessions_by_time() {
        let home = tempfile::tempdir().unwrap();
        let work = tempfile::tempdir().unwrap();
        let now = Instant::now();
        let mut k = two_codex(home.path(), work.path(), now);
        let codex = home.path().join(".codex");
        let server = codex.join("app-server-daemon");
        fs::create_dir_all(&server).unwrap();
        fs::write(server.join("daemon.pid"), r#"{"pid":4242}"#).unwrap();
        let one = "c0dec0de-0000-4000-8000-000000000001";
        let two = "c0dec0de-0000-4000-8000-000000000002";
        held_rollout(&codex, one, work.path(), "2999-01-01T00:00:01.000Z");
        held_rollout(&codex, two, work.path(), "2999-01-01T00:00:02.000Z");
        // The trees hold the tabs' terminals and nothing of codex's.
        let clients = |_| Some(vec![PathBuf::from("/dev/null")]);
        assert!(!work_and_look(&mut k, now, clients));
        let sessions: Vec<Option<&str>> =
            (k.tabs.iter()).map(|t| t.spec.session.as_deref()).collect();
        assert_eq!(sessions, [None, None]);
        // The first tab learned its own some other way (a restart that
        // resumed it); the second's is then the one left by time.
        k.tabs[0].spec.session = Some(one.into());
        k.tabs[0].discovery = None;
        let later = now + Duration::from_secs(5);
        assert!(work_and_look(&mut k, later, clients));
        assert_eq!(k.tabs[1].spec.session.as_deref(), Some(two));
        assert_eq!(k.tabs[0].spec.session.as_deref(), Some(one));
    }
}
