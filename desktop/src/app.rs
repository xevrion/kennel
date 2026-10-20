use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use std::collections::BTreeMap;

use gpui_kit::{Entity, Subscription};
use kennel::agents::{self, Agent};
use kennel::closed::{self, Closed};
use kennel::folders::{self, Folder, group, rank};
use kennel::launch::{self, Launch, Roots};
use kennel::paths::{folder_name, tilde};
use kennel::provider::Provider;
use kennel::sessions::{self, Session};
use kennel::state::{self, State, TabSpec};
use kennel::term::Activity;

use crate::notify::News;
use crate::procs;
use crate::terminal::{GridSize, TerminalView};

// Claude rewrites its session title as the conversation goes.
const TITLE_EVERY: Duration = Duration::from_secs(15);
const DISCOVER_EVERY: Duration = Duration::from_secs(2);
const DISCOVER_FOR: Duration = Duration::from_secs(30);

pub struct Run {
    pub view: Entity<TerminalView>,
    pub started: bool,
    _events: Subscription,
}

impl Run {
    pub fn new(view: Entity<TerminalView>, events: Subscription) -> Run {
        Run {
            view,
            started: false,
            _events: events,
        }
    }
}

pub enum Status {
    Running(Run),
    Sleeping,
    Exited { code: u32, last_lines: Vec<String> },
    Failed(String),
}

// Codex picks its own session id, so a new codex tab looks for the rollout
// file it writes for a while after launch.
pub struct Discovery {
    since: SystemTime,
    until: Instant,
    next: Instant,
}

// A tab kennel put to sleep for sitting idle, so its card can say why.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Slept {
    pub after: Duration,
    // What its programs held, in bytes, if that was known.
    pub freed: Option<u64>,
}

impl Slept {
    pub fn describe(&self) -> String {
        let after = format!("Slept after {} idle", span(self.after));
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

// What deciding to sleep a running tab for being idle looks at.
pub struct Idle {
    pub active: bool,
    pub activity: Activity,
    // Since its status last changed, it last printed anything, or you last
    // looked at it, whichever came last.
    pub quiet: Duration,
    // From the tab's process tree: None when it could not be read.
    pub busy: Option<bool>,
    pub resumable: bool,
}

impl Idle {
    // Never the tab you are on, never an agent at work or waiting on you,
    // never a shell running a command (a build or a server would die with
    // it), and never on a guess: unknown counts as busy.
    pub fn may_sleep(&self, limit: Duration) -> bool {
        !self.active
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
    pub status: Status,
    pub activity: Activity,
    pub unseen: bool,
    // When its activity last changed: how long it has been waiting on you,
    // or since it finished.
    pub changed: Instant,
    // When the tab last showed a sign of life other than output, which its
    // terminal keeps: launched, a status change, or you leaving it.
    pub quiet_since: Instant,
    pub slept: Option<Slept>,
    // Where unpinning puts a tab pinned in this run: before this tab, when
    // that one is still in the tab's folder.
    pub unpin_before: Option<u64>,
    discovery: Option<Discovery>,
    title_due: Option<Instant>,
}

impl Tab {
    pub fn new(id: u64, spec: TabSpec) -> Tab {
        Tab {
            id,
            spec,
            title: None,
            status: Status::Sleeping,
            activity: Activity::Idle,
            unseen: false,
            changed: Instant::now(),
            quiet_since: Instant::now(),
            slept: None,
            unpin_before: None,
            discovery: None,
            title_due: None,
        }
    }

    // Whether waking brings back this same session. A codex tab learns its
    // id only after codex writes it; woken before that, it would resume
    // whichever session was last.
    pub fn resumable(&self) -> bool {
        self.spec.provider != Provider::Codex || self.spec.session.is_some()
    }

    pub fn run(&self) -> Option<&Run> {
        match &self.status {
            Status::Running(run) => Some(run),
            _ => None,
        }
    }

    pub fn view(&self) -> Option<&Entity<TerminalView>> {
        self.run().map(|run| &run.view)
    }

    pub fn running(&self) -> bool {
        self.run().is_some()
    }

    pub fn name(&self) -> String {
        match self.spec.name.as_ref().or(self.title.as_ref()) {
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

    pub fn launched(&mut self, run: Run, now: Instant) {
        self.status = Status::Running(run);
        self.quiet_since = now;
        self.slept = None;
        self.title_due = Some(now);
        if self.spec.provider == Provider::Codex && self.spec.session.is_none() {
            self.discovery = Some(Discovery {
                since: SystemTime::now(),
                until: now + DISCOVER_FOR,
                next: now + DISCOVER_EVERY,
            });
        }
    }

    // Dropping the terminal view drops its pty, which kills the child.
    pub fn stop(&mut self) {
        self.status = Status::Sleeping;
        self.slept = None;
        self.activity = Activity::Idle;
        self.discovery = None;
        self.title_due = None;
    }
}

// What reopening a closed tab did: added it back at this index, or found its
// session already open in the tab at this index.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reopened {
    Added(usize),
    Shown(usize),
}

#[derive(Clone)]
pub enum Confirm {
    Close(u64),
    // Picked tabs, closed together after one question.
    CloseTabs(Vec<u64>),
    Quit,
    OpenLive(Session),
    // A git worktree's folder, and the clone where git runs to remove it.
    RemoveWorktree { top: PathBuf, main: PathBuf },
    // Every copy kept for undo, from the settings.
    ClearCopies,
}

// What the TUI's App holds, minus drawing and process handling: the tabs, which
// one is active, and the start folder. Nothing in here needs a window.
//
// The tabs are kept in sidebar order, so a folder's tabs sit next to each
// other (see kennel::folders); everything that moves a tab keeps it so.
pub struct Kennel {
    pub tabs: Vec<Tab>,
    pub folders: Vec<Folder>,
    // Your own coding agents, from agents.json (see kennel::agents).
    pub agents: Vec<Agent>,
    // Tabs closed lately, newest first, from closed.json (see kennel::closed).
    pub closed: Vec<Closed>,
    pub active: usize,
    // Sleeping and exited tabs have no row in the sidebar (alt+shift+h).
    // A desktop setting, saved in desktop.json, not tabs.json.
    pub hide_asleep: bool,
    pub home: PathBuf,
    pub default_dir: PathBuf,
    pub grid: GridSize,
    state_dir: PathBuf,
    next_id: u64,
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
        let mut kennel = Kennel {
            tabs: Vec::new(),
            folders: saved.folders,
            agents,
            closed,
            active: saved.active,
            hide_asleep: false,
            home,
            default_dir,
            grid: GridSize::default(),
            state_dir,
            next_id: 0,
        };
        let now = Instant::now();
        for spec in saved.tabs {
            let id = kennel.alloc_id();
            let mut tab = Tab::new(id, spec);
            // Sleeping tabs still show their session's title, read once.
            tab.title_due = Some(now);
            kennel.tabs.push(tab);
        }
        // Several files can be broken at once, and each warning says where
        // its file went.
        let warnings: Vec<String> = warning
            .into_iter()
            .chain(agents_warning)
            .chain(closed_warning)
            .collect();
        (kennel, (!warnings.is_empty()).then(|| warnings.join("\n")))
    }

    // What a tab in `folder` starts with on top of kennel's environment.
    pub fn vars(&self, folder: Option<&str>) -> Vec<(String, String)> {
        folders::env_of(&self.folders, folder, &self.home)
    }

    // Where claude and codex keep sessions for tabs in `folder`.
    pub fn roots(&self, folder: Option<&str>) -> Roots {
        Roots::new(&self.home, &self.vars(folder))
    }

    // Every account the picker lists sessions from: kennel's own, then any
    // a folder points to.
    pub fn accounts(&self) -> Vec<Roots> {
        let folders = self.folders.iter().filter(|f| !f.env.is_empty());
        std::iter::once(self.roots(None))
            .chain(folders.map(|f| self.roots(Some(&f.id))))
            .collect()
    }

    // The folder a session from the picker opens in: `wanted` when its
    // account is the session's, else the first place whose account is, so
    // claude or codex finds the session to resume.
    pub fn folder_for(&self, session: &Session, wanted: Option<String>) -> Option<String> {
        let fits = |folder: Option<&str>| {
            self.roots(folder).dir(session.provider) == Some(session.config.as_path())
        };
        if fits(wanted.as_deref()) {
            return wanted;
        }
        if fits(None) {
            return None;
        }
        self.folders
            .iter()
            .find(|f| fits(Some(&f.id)))
            .map(|f| f.id.clone())
            .or(wanted)
    }

    pub fn set_folder_env(&mut self, id: &str, env: BTreeMap<String, String>) {
        if let Some(folder) = self.folder_mut(id) {
            folder.env = env;
        }
    }

    pub fn agent(&self, name: &str) -> Option<&Agent> {
        agents::find(&self.agents, name)
    }

    // agents.json may have been edited by hand since kennel read it. A
    // broken edit is moved aside and the list kennel last knew is written
    // back, so tabs keep their agents; the message says where the edit went.
    pub fn reload_agents(&mut self) -> Option<String> {
        match agents::load(&self.state_dir) {
            (agents, None) => {
                self.agents = agents;
                None
            }
            (_, Some(warning)) => {
                let _ = agents::save(&self.state_dir, &self.agents);
                Some(warning)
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
            .map_err(|e| format!("Could not save agents: {e}"))?;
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
            .map_err(|e| format!("Could not save agents: {e}"))?;
        self.agents = agents;
        Ok(())
    }

    fn alloc_id(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id
    }

    pub fn tab(&self) -> Option<&Tab> {
        self.tabs.get(self.active)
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

    pub fn with_session(&self, id: &str) -> Option<usize> {
        self.tabs
            .iter()
            .position(|t| t.spec.session.as_deref() == Some(id))
    }

    pub fn state_dir(&self) -> &Path {
        &self.state_dir
    }

    pub fn save(&self) -> io::Result<()> {
        let state = State {
            active: self.active,
            tabs: self.tabs.iter().map(|t| t.spec.clone()).collect(),
            folders: self.folders.clone(),
        };
        state::save(&self.state_dir, &state)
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

    // Pinned tabs first, then each folder's, then those in no folder.
    pub fn group_of(&self, index: usize) -> usize {
        group(&self.folders, &self.tabs[index].spec)
    }

    // The tabs that sit under the folder in the sidebar: a pinned tab keeps
    // its folder but sits above them all.
    pub fn in_folder(&self, id: &str) -> impl Iterator<Item = &Tab> {
        self.tabs
            .iter()
            .filter(move |t| t.spec.folder.as_deref() == Some(id) && !t.spec.pinned)
    }

    // A collapsed folder hides its tabs, except the active one: the tab you
    // are looking at always has a row. So does hiding sleeping tabs. Pinned
    // tabs always have one too, which is what pinning is for.
    pub fn hidden(&self, index: usize) -> bool {
        index != self.active
            && !self.tabs[index].spec.pinned
            && (self.folded(index) || self.hide_asleep && self.asleep(index))
    }

    fn folded(&self, index: usize) -> bool {
        self.tabs[index]
            .spec
            .folder
            .as_deref()
            .and_then(|id| self.folder(id))
            .is_some_and(|f| f.collapsed)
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
            .filter(|&i| self.hidden(i) && !self.folded(i))
            .count()
    }

    // A folder with tabs, every one of them hidden for sleeping.
    pub fn folder_asleep(&self, id: &str) -> bool {
        let mut tabs = (0..self.tabs.len())
            .filter(|&i| self.tabs[i].spec.folder.as_deref() == Some(id))
            .filter(|&i| !self.tabs[i].spec.pinned)
            .peekable();
        self.hide_asleep
            && tabs.peek().is_some()
            && tabs.all(|i| i != self.active && self.asleep(i))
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
        self.active = folders::arrange(&mut self.tabs, &self.folders, self.active, |t| &mut t.spec);
    }

    // A new, empty folder at the end of the folders; returns its id.
    pub fn new_folder(&mut self, name: &str) -> String {
        let folder = Folder::new(name);
        let id = folder.id.clone();
        self.folders.push(folder);
        id
    }

    // An empty name keeps the old one: a folder always has a name.
    pub fn rename_folder(&mut self, id: &str, text: &str) {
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

    // The folder goes and its tabs stay, as the first tabs in no folder.
    // Returns how many tabs it showed, and how many pinned tabs, drawn
    // above it, were in it too and lose its settings.
    pub fn delete_folder(&mut self, id: &str) -> (usize, usize) {
        let Some(index) = self.folder_index(id) else {
            return (0, 0);
        };
        self.folders.remove(index);
        let (mut held, mut pinned) = (0, 0);
        for tab in &mut self.tabs {
            if tab.spec.folder.as_deref() == Some(id) {
                tab.spec.folder = None;
                match tab.spec.pinned {
                    true => pinned += 1,
                    false => held += 1,
                }
            }
        }
        self.arrange();
        (held, pinned)
    }

    // Moves a folder, with its tabs, to place `to` among the folders.
    pub fn move_folder(&mut self, id: &str, to: usize) -> bool {
        let Some(from) = self.folder_index(id) else {
            return false;
        };
        let to = to.min(self.folders.len() - 1);
        if from == to {
            return false;
        }
        let folder = self.folders.remove(from);
        self.folders.insert(to, folder);
        self.arrange();
        true
    }

    fn order(&self) -> Vec<Spot> {
        self.tabs
            .iter()
            .map(|t| (t.id, t.spec.folder.clone(), t.spec.pinned))
            .collect()
    }

    // Puts a tab in `folder` (None for no folder), right before the tab
    // `before` when that one is in the same folder, else at the folder's end.
    // A pinned tab put in a folder is pinned no more. Returns whether
    // anything changed.
    pub fn place(&mut self, id: u64, folder: Option<String>, before: Option<u64>) -> bool {
        self.put(id, folder, false, before)
    }

    // Pins a tab, right before the pinned tab `before`, else after the
    // pinned tabs. It keeps its folder, for its environment and for coming
    // back to it when unpinned.
    pub fn pin(&mut self, id: u64, before: Option<u64>) -> bool {
        let Some(index) = self.index_of(id) else {
            return false;
        };
        let folder = self.tabs[index].spec.folder.clone();
        if !self.tabs[index].spec.pinned {
            let mine = self.group_of(index);
            let next = (self.tabs.get(index + 1))
                .filter(|_| self.group_of(index + 1) == mine)
                .map(|t| t.id);
            self.tabs[index].unpin_before = next;
        }
        self.put(id, folder, true, before)
    }

    // Several tabs at once, as one drag of a selection moves them: each in
    // turn lands right before `before`, or at the folder's end, so they
    // keep the order of `ids`. Asked first, since moves in between can add
    // up to no move at all.
    pub fn place_all(&mut self, ids: &[u64], folder: Option<String>, before: Option<u64>) -> bool {
        if !self.would_place_all(ids, folder.clone(), before) {
            return false;
        }
        for &id in ids {
            self.place(id, folder.clone(), before);
        }
        true
    }

    // Whether place_all would change anything, for drawing the drop line
    // only where a drop does something. Tabs gone since are left out, as
    // place leaves them.
    pub fn would_place_all(
        &self,
        ids: &[u64],
        folder: Option<String>,
        before: Option<u64>,
    ) -> bool {
        let order = self.order();
        let known = ids.iter().filter(|&&id| self.by_id(id).is_some());
        let after = known.fold(order.clone(), |order, &id| {
            placed(&order, &self.folders, (id, folder.clone(), false), before)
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
        let order = self.order();
        let known = ids.iter().filter_map(|&id| self.by_id(id));
        let after = known.fold(order.clone(), |order, tab| {
            let spot = (tab.id, tab.spec.folder.clone(), true);
            placed(&order, &self.folders, spot, before)
        });
        after != order
    }

    // Back to its folder, where it was if this run pinned it, else at the
    // folder's end, or among the tabs in no folder.
    pub fn unpin(&mut self, id: u64) -> bool {
        let Some(tab) = self.by_id(id).filter(|t| t.spec.pinned) else {
            return false;
        };
        let (folder, before) = (tab.spec.folder.clone(), tab.unpin_before);
        self.put(id, folder, false, before)
    }

    fn put(&mut self, id: u64, folder: Option<String>, pinned: bool, before: Option<u64>) -> bool {
        let order = self.order();
        let placed = placed(&order, &self.folders, (id, folder, pinned), before);
        if placed == order {
            return false;
        }
        let active = self.tab().map(|t| t.id);
        let mut old: Vec<Option<Tab>> = self.tabs.drain(..).map(Some).collect();
        for (id, folder, pinned) in placed {
            let Some(mut tab) = old.iter_mut().find_map(|t| t.take_if(|t| t.id == id)) else {
                continue;
            };
            tab.spec.folder = folder;
            tab.spec.pinned = pinned;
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
    pub fn can_move(&self, index: usize, down: bool) -> bool {
        let group = self.group_of(index);
        let neighbor = if down {
            Some(index + 1).filter(|&i| i < self.tabs.len())
        } else {
            index.checked_sub(1)
        };
        if neighbor.is_some_and(|n| self.group_of(n) == group) {
            return true;
        }
        group != 0
            && if down {
                group <= self.folders.len()
            } else {
                group > 1
            }
    }

    // Returns whether the active tab changed.
    pub fn focus(&mut self, index: usize) -> bool {
        if index >= self.tabs.len() || index == self.active {
            return false;
        }
        self.left_active();
        self.active = index;
        self.tabs[index].unseen = false;
        true
    }

    // The tab you just left starts its idle time now, not from whenever it
    // last printed while you were reading it.
    fn left_active(&mut self) {
        if let Some(tab) = self.tabs.get_mut(self.active) {
            tab.quiet_since = Instant::now();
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
        if self.tabs.is_empty() {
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
    // after it, one in another folder at that folder's end. A session that
    // gets a tab, by whatever route, leaves the recently closed list, so
    // ctrl+shift+t never lands on it; the caller saves that list.
    pub fn insert(&mut self, spec: TabSpec, title: Option<String>) -> usize {
        if let Some(id) = spec.session.as_deref() {
            self.closed.retain(|c| c.tab.session.as_deref() != Some(id));
        }
        let id = self.alloc_id();
        let mine = group(&self.folders, &spec);
        let mut tab = Tab::new(id, spec);
        tab.title = title;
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
        index
    }

    pub fn remove(&mut self, id: u64) -> Option<Tab> {
        let index = self.index_of(id)?;
        let tab = self.tabs.remove(index);
        if self.active > index || self.active >= self.tabs.len() {
            self.active = self.active.saturating_sub(1);
        }
        Some(tab)
    }

    // Remembers a tab that was just closed, so ctrl+shift+t or the picker
    // can bring it back as it was.
    pub fn remember_closed(&mut self, tab: &Tab) -> io::Result<()> {
        let mut spec = tab.spec.clone();
        // Its saved screen goes with the tab: reopening starts it again
        // at once, so the screen would never show.
        spec.screen = None;
        let entry = Closed::new(spec, tab.title.clone());
        closed::remember(&mut self.closed, entry);
        self.save_closed()
    }

    pub fn save_closed(&self) -> io::Result<()> {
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
        if let Some(index) = tab.session.as_deref().and_then(|id| self.with_session(id)) {
            return Some(Reopened::Shown(index));
        }
        if tab
            .folder
            .as_deref()
            .is_some_and(|id| self.folder(id).is_none())
        {
            tab.folder = None;
        }
        Some(Reopened::Added(self.insert(tab, title)))
    }

    // The tabs alt+u visits, in order: those waiting on you, then those
    // that finished while you were on another tab, each oldest first.
    pub fn needing_you(&self) -> Vec<usize> {
        let tabs = &self.tabs;
        let mut waiting: Vec<usize> = (0..tabs.len())
            .filter(|&i| tabs[i].activity == Activity::Blocked)
            .collect();
        let mut finished: Vec<usize> = (0..tabs.len())
            .filter(|&i| tabs[i].unseen && tabs[i].activity == Activity::Idle)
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

    // An empty name clears the kennel name so the session's own title shows.
    pub fn rename(&mut self, id: u64, text: &str) {
        let Some(tab) = self.by_id_mut(id) else {
            return;
        };
        let text = text.trim();
        if tab.spec.name.is_none() && text == tab.name() {
            return;
        }
        tab.spec.name = (!text.is_empty()).then(|| text.to_string());
    }

    // Works out the command that starts or resumes the tab. A folder that is
    // gone fails the tab instead, with a message that says what to do.
    pub fn launch(&mut self, index: usize, fresh: bool) -> Option<Launch> {
        let home = self.home.clone();
        let tab = self.tabs.get_mut(index).filter(|t| !t.running())?;
        let cwd = tab.spec.cwd.clone();
        if !cwd.is_dir() {
            let shown = tilde(&cwd, &home);
            tab.status = Status::Failed(format!(
                "{shown} isn't there any more. Move it back and press enter, or close this tab."
            ));
            return None;
        }
        let vars = folders::env_of(&self.folders, tab.spec.folder.as_deref(), &home);
        match launch::for_tab(&tab.spec, &self.agents, &vars, &home, fresh) {
            Ok((launch, session)) => {
                tab.spec.session = session;
                Some(launch)
            }
            Err(message) => {
                tab.status = Status::Failed(message);
                None
            }
        }
    }

    // An agent that finishes while you look at another tab leaves it marked,
    // like an unread message, until you switch to it. Returns what the
    // change is worth a notification for, if anything.
    pub fn set_activity(&mut self, id: u64, activity: Activity) -> Option<News> {
        let active = self.tab().map(|t| t.id);
        let tab = self.by_id_mut(id)?;
        let news = match (tab.activity, activity) {
            (Activity::Working, Activity::Idle) => Some(News::Finished),
            (Activity::Idle | Activity::Working, Activity::Blocked) => Some(News::Waiting),
            _ => None,
        };
        if news == Some(News::Finished) && Some(id) != active {
            tab.unseen = true;
        }
        if tab.activity != activity {
            tab.quiet_since = Instant::now();
            tab.changed = tab.quiet_since;
        }
        tab.activity = activity;
        news
    }

    pub fn exited(&mut self, id: u64, code: u32, last_lines: Vec<String>) {
        if let Some(tab) = self.by_id_mut(id) {
            tab.stop();
            tab.status = Status::Exited { code, last_lines };
        }
    }

    pub fn running_count(&self) -> usize {
        self.tabs.iter().filter(|t| t.running()).count()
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

    pub fn deadline(&self) -> Option<Instant> {
        self.tabs
            .iter()
            .flat_map(|t| [t.title_due, t.discovery.as_ref().map(|d| d.next)])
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
        let roots: Vec<Roots> = self
            .tabs
            .iter()
            .map(|t| self.roots(t.spec.folder.as_deref()))
            .collect();
        let mut jobs = Vec::new();
        for (tab, roots) in self.tabs.iter_mut().zip(roots) {
            let title = tab.title_due.is_some_and(|at| at <= now);
            let live = tab.running() && tab.spec.provider == Provider::Claude;
            if title {
                tab.title_due = live.then(|| now + TITLE_EVERY);
            }
            let codex = tab.discovery.as_mut().filter(|d| d.next <= now).map(|d| {
                d.next = now + DISCOVER_EVERY;
                d.since
            });
            if tab.discovery.as_ref().is_some_and(|d| now >= d.until) {
                tab.discovery = None;
            }
            if title || codex.is_some() {
                jobs.push(Job {
                    tab: tab.id,
                    roots,
                    provider: tab.spec.provider,
                    cwd: tab.spec.cwd.clone(),
                    session: tab.spec.session.clone(),
                    title,
                    follow: title && live,
                    codex,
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
            let Some(tab) = self
                .by_id_mut(found.tab)
                .filter(|t| t.spec.session == found.asked)
            else {
                continue;
            };
            if let Some(id) = found.session {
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
type Spot = (u64, Option<String>, bool);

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

// The tab order after taking the tab out and putting it back as `spot` says:
// before `before` if that tab is in the same group, else at the group's end.
fn placed(order: &[Spot], folders: &[Folder], spot: Spot, before: Option<u64>) -> Vec<Spot> {
    let id = spot.0;
    let mut placed: Vec<Spot> = order.iter().filter(|s| s.0 != id).cloned().collect();
    let group_of = |(_, folder, pinned): &Spot| {
        if *pinned {
            0
        } else {
            1 + rank(folders, folder.as_deref())
        }
    };
    let goal = group_of(&spot);
    let at = before
        .and_then(|b| placed.iter().position(|s| s.0 == b && group_of(s) == goal))
        .unwrap_or_else(|| placed.iter().filter(|s| group_of(s) <= goal).count());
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
    // Look for a new codex tab's rollout written since then.
    codex: Option<SystemTime>,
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

    pub fn look_up(mut self) -> Vec<Found> {
        let mut found = Vec::new();
        for job in self.jobs {
            let roots = &job.roots;
            let mut session = None;
            let mut discovered = false;
            if let Some(since) = job.codex
                && let Some(id) = launch::discover_codex(roots, &job.cwd, since, &self.taken)
            {
                self.taken.push(id.clone());
                session = Some(id);
                discovered = true;
            }
            if job.follow
                && let Some(id) = &job.session
                && let latest = launch::claude_latest(roots, id)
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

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
            name: Some(name.to_string()),
            cwd: format!("/home/me/{name}").into(),
            provider: Provider::Shell,
            session: None,
            folder: None,
            agent: None,
            note: None,
            pinned: false,
            screen: None,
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
        }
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
        let default = k.roots(None);
        assert_eq!(k.accounts().len(), 2);
        assert_eq!(k.accounts()[1].claude, Path::new("/home/me/.claude-work"));

        let theirs = session(Provider::Claude, "/home/me/.claude-work");
        assert_eq!(k.folder_for(&theirs, None), Some(work.clone()));
        assert_eq!(
            k.folder_for(&theirs, Some(plain.clone())),
            Some(work.clone())
        );
        let mine = session(Provider::Claude, &default.claude.to_string_lossy());
        assert_eq!(k.folder_for(&mine, Some(plain.clone())), Some(plain));
        assert_eq!(k.folder_for(&mine, Some(work.clone())), None);
        // The work folder only moves claude; its codex is everyone's.
        let codex = session(Provider::Codex, &default.codex.to_string_lossy());
        assert_eq!(k.folder_for(&codex, Some(work.clone())), Some(work));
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
        assert_eq!(k.delete_folder(&work), (1, 0));
        assert_eq!(names(&k), ["c", "a", "b"]);
        assert_eq!(k.tabs[k.active].name(), "c");
        assert!(k.folders.is_empty());
        // A pinned tab in it is counted apart: the folder never showed it.
        let fun = k.new_folder("fun");
        k.place(id_of(&k, "a"), Some(fun.clone()), None);
        k.place(id_of(&k, "b"), Some(fun.clone()), None);
        assert!(k.pin(id_of(&k, "b"), None));
        assert_eq!(k.delete_folder(&fun), (1, 1));
        assert!(k.tabs.iter().all(|t| t.spec.folder.is_none()));
    }

    #[test]
    fn moving_a_folder_moves_its_tabs() {
        let mut k = kennel(&["a", "b"]);
        let (work, fun) = (k.new_folder("work"), k.new_folder("fun"));
        k.place(id_of(&k, "a"), Some(work.clone()), None);
        k.place(id_of(&k, "b"), Some(fun.clone()), None);
        assert!(k.move_folder(&fun, 0));
        assert_eq!(layout(&k), ["fun/b", "work/a"]);
        assert!(!k.move_folder(&fun, 0));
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

    #[test]
    fn a_slept_card_says_why_and_what_it_freed() {
        let slept = |secs, freed| Slept {
            after: Duration::from_secs(secs),
            freed,
        };
        assert_eq!(
            slept(3600, Some(812 * 1024 * 1024)).describe(),
            "Slept after 1 h idle, frees 810 MB"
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
            "~/gone isn't there any more. Move it back and press enter, or close this tab."
        );
    }

    #[test]
    fn agent_changes_keep_hand_edits() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().to_path_buf();
        let agent = |name: &str| Agent {
            name: name.into(),
            command: name.into(),
            resume: None,
            mark: None,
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
}
