//! Claude and Codex sessions running outside kennel: in another terminal or
//! an editor, written to in the last few minutes, that no tab has. The
//! sidebar lists them dimmed under "Elsewhere", at its foot, with what their
//! transcripts say they are doing (kennel::turn). A click opens one in a tab
//! on its exact session, but only once the processes running now show
//! nothing else has it open (platform::holder): when a claude or codex may
//! have it, or kennel can't tell, it asks first and says which process.
//! The picker, the library, the welcome, "Who wrote this?" and a session
//! asked for from outside the window (`why --open`, Workspace::open_asked)
//! open sessions the same way (open_looked), and a closed tab put back
//! starts its session after the same look (start_looked).
//! They are read again when the memory meter reads (meter.rs), while the
//! sidebar is drawn, never on a timer of their own, and kept in memory only.

use std::f32::consts::FRAC_PI_2;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use gpui_kit::assets::IconNamed;
use gpui_kit::component::IconName;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use kennel::git::Checkout;
use kennel::launch::Roots;
use kennel::paths::tilde;
use kennel::provider::Provider;
use kennel::sessions::{self, Session};
use kennel::text::{fit, short_path};
use kennel::turn::{self, Turn};

use super::controls::{Named, icon, tooltip, tooltip_delay};
use super::marks;
use super::motion::{CLOSE, Enter, OPEN};
// The space above the group is GROUP_GAP, as between the sidebar's own groups.
use super::sidebar::{FOLDER_ROW, GROUP_GAP, LIST_LEFT, LIST_RIGHT, ROW_GAP, ROW_X};
use super::style::px;
use super::style::{H_BADGE, ICON_SM, R_SM, S4, S6, S8, Type, TypeExt, small_width};
use super::tab_row::{LEAD_MARK, LINE_2, PAD_RIGHT, status_slot};
use super::theme::{MONO_AVG, Tokens};
use super::usage::UsageState;
use super::workspace::{Overlay, Workspace};
use crate::app::Confirm;
use crate::platform::{self, Holder, Holding, OwnTabs};

// Written this recently, a session may still be open somewhere else.
const RECENT: Duration = Duration::from_secs(10 * 60);
// The meter reads every few seconds; the sessions are read again at most
// this often, since each read stats every transcript.
const EVERY: Duration = Duration::from_secs(20);
// A tab's status line report this long after anything was last typed into
// it says where its claude is: the last key of a /resume can set off a
// report before claude has moved, and claude reports again as the
// conversation changes.
const SETTLED: Duration = Duration::from_secs(10);
// A tab closed this soon before its session was last written was the one
// writing it: the program writes a last line or two as it stops.
const CLOSE_SLACK: Duration = Duration::from_secs(60);
// The group's chevron, among the folders' in motion.rs: no folder id has
// a space in it.
pub(super) const CHEVRON: &str = "elsewhere group";

// A session seen running elsewhere, and what its transcript says it does.
#[derive(Clone)]
pub struct Seen {
    pub session: Session,
    pub turn: Option<Turn>,
}

#[derive(Default)]
pub struct Elsewhere {
    // Newest first.
    pub seen: Vec<Seen>,
    reading: bool,
    read_at: Option<Instant>,
    // Counts the clicks that look through the processes: only the newest
    // one's answer opens or asks, since you clicked past the others.
    checks: u64,
    // Whether the sidebar was drawn at the last frame: hidden, nothing is
    // read.
    drawn: bool,
}

impl Elsewhere {
    // The next read goes ahead whenever it was last read: the window just
    // came back, or the setting just came on.
    pub fn read_soon(&mut self) {
        self.read_at = None;
    }

    // Called with each frame's layout. Shown again, the sessions catch up
    // at the meter's next read.
    pub fn drawn(&mut self, drawn: bool) {
        if drawn && !self.drawn {
            self.read_soon();
        }
        self.drawn = drawn;
    }

    // Whether a read goes out now: none is out, the last went out EVERY ago
    // or more, and the sidebar is drawn, since nothing is read while hidden.
    fn due(&self) -> bool {
        let soon = self.read_at.is_some_and(|at| at.elapsed() < EVERY);
        !self.reading && !soon && self.drawn
    }

    #[cfg(debug_assertions)]
    pub fn show(&mut self, seen: Vec<Seen>) {
        self.seen = seen;
        // Held off for an hour, so a read in the empty test home leaves
        // them up for the screenshot.
        self.read_at = Some(Instant::now() + Duration::from_secs(3600));
    }
}

// The sessions kennel has, or had a moment ago, so they are never listed
// as elsewhere.
#[derive(Default)]
struct Owners {
    // Every session a tab runs or ran since kennel started.
    sessions: Vec<String>,
    // claude and codex tabs at work whose session kennel can't be sure of:
    // codex says it only after it starts, and a claude tab moves on to a
    // new one (after /clear, say) that only its status line reports. A
    // session in the same folder may be theirs.
    unknown: Vec<(Provider, PathBuf)>,
    // Tabs closed lately: the session, and when its tab closed.
    closed: Vec<(String, SystemTime)>,
}

impl Owners {
    // `same` compares two folders: kennel::platform::same_path off the UI
    // thread, which follows links, and same_folder_text on it, which reads
    // no disk.
    fn have(&self, s: &Session, same: impl Fn(&Path, &Path) -> bool) -> bool {
        self.sessions.contains(&s.id)
            || self
                .unknown
                .iter()
                .any(|(provider, cwd)| *provider == s.provider && same(cwd, &s.cwd))
            || self
                .closed
                .iter()
                .any(|(id, at)| *id == s.id && *at + CLOSE_SLACK >= s.modified)
    }
}

// The sessions written since `now - RECENT` that are worth a row: typed in
// (not `claude -p` or an SDK's), in a folder that is still there, and not
// kennel's own. The ones a tab runs are left out by their file names, so
// their transcripts are never read.
fn look(accounts: &[Roots], owners: &Owners, now: SystemTime) -> Vec<Seen> {
    let since = now.checked_sub(RECENT).unwrap_or(SystemTime::UNIX_EPOCH);
    let mut found = sessions::scan_since_without(accounts, since, &owners.sessions);
    found.retain(|s| !s.headless && !owners.have(s, kennel::platform::same_path) && s.cwd.is_dir());
    found
        .into_iter()
        .map(|session| Seen {
            turn: turn::turn(&session, now),
            session,
        })
        .collect()
}

// What a read that came back leaves on screen: nothing with the setting
// off (it may have gone off while the read was out), and none a tab took
// in the meantime.
fn keep(seen: Vec<Seen>, on: bool, owners: &Owners) -> Vec<Seen> {
    if !on {
        return Vec::new();
    }
    seen.into_iter()
        .filter(|s| !owners.have(&s.session, kennel::platform::same_folder_text))
        .collect()
}

// OwnTabs from each running tab's id, first process and when it was last
// typed into (TerminalView::sent_at). A report from before that process
// started (the tab slept and woke, or a claude was started again in it)
// may name a session it no longer has, so it is left out, and that tab's
// claude counts by its command line and folder alone. A report SETTLED
// after the last key is the tab's session still.
fn own_tabs_of(
    kennel: u32,
    running: impl IntoIterator<Item = (u64, u32, Option<Instant>)>,
    usage: &UsageState,
) -> OwnTabs {
    let mut tabs = OwnTabs {
        kennel,
        ..OwnTabs::default()
    };
    for (tab, pid, sent) in running {
        tabs.firsts.insert(pid);
        let Some(on) = usage.reported_since(tab, pid) else {
            continue;
        };
        tabs.on.insert(pid, on.to_string());
        let at = usage.reported_at(tab);
        if at.is_some_and(|at| sent.is_none_or(|sent| at >= sent + SETTLED)) {
            tabs.settled.insert(pid);
        }
    }
    tabs
}

// The session as of now: the read it came from may be seconds old. Off
// the UI thread, as a stat on a network folder can stall.
pub(super) fn fresh(mut session: Session) -> Session {
    if let Ok(at) = fs::metadata(&session.path).and_then(|m| m.modified()) {
        session.modified = at;
    }
    session
}

pub(super) fn program(provider: Provider) -> &'static str {
    match provider {
        Provider::Codex => "codex",
        _ => "claude",
    }
}

// Who has the session open, from the processes running now. Off the UI
// thread: it reads every process's command line, and the Git folders of
// the claudes running in other folders.
pub(super) fn holder_of(session: &Session, tabs: &OwnTabs) -> Holder {
    holder_among(platform::process::running().as_deref(), tabs, session)
}

fn holder_among(
    running: Option<&[platform::Running]>,
    tabs: &OwnTabs,
    session: &Session,
) -> Holder {
    // claude's /resume may list the sessions of the repository's other
    // worktrees too, so a claude in one of them may have it. The session's
    // own is read only once there is a claude in another folder.
    let repo = |dir: &Path| Checkout::find(dir).map(|c| c.common_dir());
    let home = std::cell::OnceCell::new();
    platform::holder(
        running,
        tabs,
        program(session.provider),
        &session.id,
        &session.cwd,
        kennel::platform::same_path,
        |cwd| {
            let home = home.get_or_init(|| repo(&session.cwd));
            home.is_some() && repo(cwd) == *home
        },
    )
}

// Leaves out the sessions another claude or codex may have open, for what
// opens sessions without asking one by one (pick_up.rs, which brings them
// back in tabs), from `running` (platform::process::running()). Off the UI
// thread, like holder_of.
pub(super) fn keep_free(
    sessions: &mut Vec<Session>,
    running: Option<&[platform::Running]>,
    tabs: &OwnTabs,
) {
    sessions.retain(|s| holder_among(running, tabs, s) == Holder::Free);
}

// What a click's look finds: the session as its transcript says now, since
// the row or the picker may have read it minutes ago and one written
// moments ago asks first; who may have it open (`holder`, holder_of
// outside the tests); and whether its folder is still there. Off the UI
// thread.
pub(super) fn look_now(
    session: Session,
    holder: impl FnOnce(&Session) -> Holder,
) -> (Session, Holder, bool) {
    let session = fresh(session);
    let holder = holder(&session);
    let there = session.cwd.is_dir();
    (session, holder, there)
}

// What opening a codex session codex archived says instead: how to bring it
// back, as codex itself says it when asked to resume one.
pub(super) fn archived_note(session: &Session) -> String {
    let title = fit(&session.title, 30);
    format!(
        "“{title}” is archived in Codex. Run codex unarchive {} to resume it.",
        session.id
    )
}

// The session a closed tab put back would resume, as its transcript says
// now. Never written, it is looked for by its id and folder alone. Off the
// UI thread.
pub(super) fn put_back(
    roots: &Roots,
    provider: Provider,
    id: String,
    cwd: PathBuf,
    title: String,
) -> Session {
    sessions::find(roots, provider, &id).unwrap_or(Session {
        provider,
        id,
        cwd,
        title,
        modified: SystemTime::UNIX_EPOCH,
        config: PathBuf::new(),
        path: PathBuf::new(),
        headless: false,
        version: None,
    })
}

// What the look for a tab about to start found (start_after_look).
struct Looked {
    session: Session,
    holder: Holder,
    clicked: Instant,
}

// What runs once a checked session opened without a question.
pub(super) type Then = Box<dyn FnOnce(&mut Workspace, &mut Window, &mut Context<Workspace>)>;

// What the look through the processes found for a click at `clicked`.
struct Checked {
    session: Session,
    holder: Holder,
    // Whether its folder is still there.
    there: bool,
    clicked: Instant,
    // Which click it was (Elsewhere::checks).
    check: u64,
}

// What opening a session comes to, once the processes are read.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Step {
    Open,
    // Ask first, saying what may have it open (who_may_hold).
    Ask(Holder),
    // One of kennel's own tabs has it, the one with this first process:
    // show that tab and leave the session there. A tab that only may have
    // it is asked about like any other program.
    InTab(u32),
    // Its folder went while kennel looked.
    Gone,
    // You went on (typed, clicked, opened a dialog) while kennel looked:
    // opening or asking now would take the keys from what you are doing.
    Later,
}

// Whether you went on while kennel looked: `typed` when a key or click came
// since, or a dialog is up. Not the offer of yesterday's sessions, which
// comes up by itself as kennel starts, while the session kennel was
// started with is still looked at.
pub(super) fn went_on(typed: bool, dialog: Option<&Overlay>) -> bool {
    typed || dialog.is_some_and(|d| !matches!(d, Overlay::PickUp(_)))
}

// A session no process may have opens without a question, however lately
// it was written: the list was read whole, so whatever wrote it has gone,
// as after you quit claude in a terminal to open it here.
fn step(holder: Holder, folder_there: bool, moved_on: bool) -> Step {
    match holder {
        Holder::Named(Holding { tab: Some(tab), .. }) => Step::InTab(tab),
        _ if !folder_there => Step::Gone,
        _ if moved_on => Step::Later,
        Holder::Free => Step::Open,
        holder => Step::Ask(holder),
    }
}

// What a look that came back comes to, with `latest` the newest click's
// check, `open_in` the tab that has the session now
// (Kennel::with_session) and `moved_on` whether you went on since the
// click. None when there is nothing to do: a later click replaced this
// one, or a tab took the session while kennel looked.
fn settle(checked: &Checked, latest: u64, open_in: Option<usize>, moved_on: bool) -> Option<Step> {
    if checked.check != latest || open_in.is_some() {
        return None;
    }
    Some(step(checked.holder.clone(), checked.there, moved_on))
}

// What a look for a closed tab put back comes to, with `running` whether
// the tab runs now: None when you woke it while kennel looked, since
// starting it again could put two of its program on one session. Its
// folder is not looked at: a tab whose folder went says so as it starts.
fn start_step(running: bool, holder: Holder, moved_on: bool) -> Option<Step> {
    (!running).then(|| step(holder, true, moved_on))
}

// The tab to show for a session one of kennel's tabs has, at `index` when
// one still runs that process: none once you went on, so the keys stay
// with what you are doing.
fn shown_tab(index: Option<usize>, moved_on: bool) -> Option<usize> {
    index.filter(|_| !moved_on)
}

// The tab to wake once you said "Open Anyway": the one that had the
// session before the answer, `had` as its id and whether it runs, when it
// is a closed tab put back asleep while kennel asked (start_looked).
pub(super) fn to_wake(had: Option<(u64, bool)>) -> Option<u64> {
    had.and_then(|(id, running)| (!running).then_some(id))
}

// "process 4312 in a terminal's name", "process 4312 in one of kennel's
// tabs", or without the terminal where it isn't known.
pub(super) fn process(h: &Holding) -> String {
    match &h.terminal {
        _ if h.tab.is_some() => format!("process {} in one of Kennel's tabs", h.pid),
        Some(terminal) => format!("process {} in {terminal}", h.pid),
        None => format!("process {}", h.pid),
    }
}

// The dialog's sentence: what may have the session open, where and as
// which process. Why kennel can't be sure is why_may_hold's, for the
// tooltip.
pub(super) fn who_may_hold(holder: &Holder, session: &Session, home: &Path) -> String {
    let name = session.provider.name();
    match holder {
        Holder::Named(h) => format!("{name} has it open now, as {}.", process(h)),
        Holder::Folder(h) => format!(
            "{name} in {} may still have it open, as {}.",
            tilde(&session.cwd, home),
            process(h)
        ),
        Holder::Reach(h) => {
            let there = h
                .cwd
                .as_deref()
                .map_or(String::new(), |cwd| tilde(cwd, home));
            format!(
                "{name} in {there} may still have it open, as {}.",
                process(h)
            )
        }
        Holder::Unsure { maybe: Some(h) } => format!(
            "{} may be {name} with it open, and Kennel can't read enough of it to tell.",
            capitalized(&process(h))
        ),
        Holder::Unsure { maybe: None } => format!(
            "Kennel can't tell whether {name} still has it open in another terminal or editor."
        ),
        Holder::Free => "It was written to moments ago, by something Kennel doesn't know.".into(),
    }
}

// Why the process who_may_hold names may have the session without saying
// so, for those who want to know; None where its sentence says it all.
pub(super) fn why_may_hold(holder: &Holder, session: &Session) -> Option<String> {
    let name = session.provider.name();
    let switches = match session.provider {
        Provider::Codex => "/new or /resume",
        _ => "/clear or /resume",
    };
    match (holder, session.provider) {
        (Holder::Folder(h), _) if h.newest => Some(format!(
            "{} takes the folder's newest session, which may be this one.",
            match session.provider {
                Provider::Codex => "codex resume --last",
                _ => "claude --continue",
            }
        )),
        (Holder::Folder(_), _) => Some(format!(
            "After {switches}, {name}'s command line no longer says which session it has."
        )),
        (Holder::Reach(_), Provider::Codex) => {
            Some("Codex's /resume can offer sessions from every folder.".into())
        }
        (Holder::Reach(_), _) => Some(
            "It runs in another worktree of the same Git repository, and Claude's /resume \
             may list that repository's sessions."
                .into(),
        ),
        _ => None,
    }
}

// What the question asks of you: quit the program "there", in the terminal
// or tab who_may_hold names, or, for one that runs in neither (left by a
// crash, say), end that process.
pub(super) fn quit_first(holder: &Holder) -> &'static str {
    let holding = match holder {
        Holder::Named(h) | Holder::Folder(h) | Holder::Reach(h) => Some(h),
        Holder::Unsure { maybe } => maybe.as_ref(),
        Holder::Free => None,
    };
    match holding {
        Some(h) if h.terminal.is_none() && h.tab.is_none() => "End that process first.",
        _ => "Quit it there first.",
    }
}

// Where the dialog's yes gives way to the question: the offer of
// yesterday's sessions, which came up by itself, comes again next start
// (pick_up.rs).
pub(super) fn give_way(workspace: &mut Workspace) {
    if matches!(workspace.overlay, Some(Overlay::PickUp(_))) {
        workspace.prefs.picked_up_on = None;
        workspace.save_prefs();
    }
}

fn capitalized(text: &str) -> String {
    let mut chars = text.chars();
    chars
        .next()
        .map(|c| c.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

// The toast for a session one of kennel's tabs has open, by the tab's
// name, or None when that tab closed or slept while kennel looked.
pub(super) fn in_tab_text(session: &Session, tab: Option<&str>) -> String {
    let title = fit(&session.title, 30);
    match tab {
        Some(tab) => format!("“{title}” is open in “{}” already", fit(tab, 30)),
        None => format!("“{title}” was open in a tab that just closed or slept: try again"),
    }
}

impl Workspace {
    fn owners(&self) -> Owners {
        let k = &self.kennel;
        let mut sessions: Vec<String> = k
            .tabs
            .iter()
            .filter_map(|tab| tab.spec.session.clone())
            .collect();
        sessions.extend(
            k.tabs
                .iter()
                .filter_map(|tab| self.usage.reported_session(tab.id))
                .map(String::from),
        );
        sessions.extend(self.watch.ran_sessions().map(String::from));
        let unknown = k
            .tabs
            .iter()
            .filter(|tab| tab.running())
            .filter(|tab| match tab.spec.provider {
                Provider::Codex => tab.spec.session.is_none(),
                Provider::Claude => self.usage.reported_session(tab.id).is_none(),
                Provider::Shell => false,
            })
            .map(|tab| (tab.spec.provider, tab.spec.cwd.clone()))
            .collect();
        let closed = k
            .closed
            .iter()
            .filter_map(|c| Some((c.tab.session.clone()?, c.closed_at())))
            .collect();
        Owners {
            sessions,
            unknown,
            closed,
        }
    }

    // Reads them again in the background, unless a read is out, came back
    // less than EVERY ago, or the sidebar isn't drawn. With the setting off
    // there is nothing to read.
    pub(super) fn read_elsewhere(&mut self, cx: &mut Context<Workspace>) {
        let e = &mut self.elsewhere;
        if !self.prefs.elsewhere {
            if !e.seen.is_empty() {
                e.seen.clear();
                cx.notify();
            }
            return;
        }
        if !e.due() {
            return;
        }
        e.reading = true;
        e.read_at = Some(Instant::now());
        let accounts = self.kennel.accounts();
        let owners = self.owners();
        cx.spawn(async move |this, cx| {
            let seen = cx
                .background_spawn(async move { look(&accounts, &owners, SystemTime::now()) })
                .await;
            let _ = this.update(cx, |this, cx| this.found_elsewhere(seen, cx));
        })
        .detach();
    }

    fn found_elsewhere(&mut self, seen: Vec<Seen>, cx: &mut Context<Workspace>) {
        self.elsewhere.reading = false;
        let seen = keep(seen, self.prefs.elsewhere, &self.owners());
        let before: Vec<_> = self.elsewhere.seen.iter().map(shown).collect();
        let changed = before != seen.iter().map(shown).collect::<Vec<_>>();
        self.elsewhere.seen = seen;
        if changed {
            cx.notify();
        }
    }

    // What kennel knows of its own tabs, for platform::holder: each claude
    // tab's first process and the session its status line last named.
    pub(super) fn own_tabs(&self, cx: &App) -> OwnTabs {
        let running = self.kennel.tabs.iter().filter_map(|tab| {
            let view = tab.view()?.read(cx);
            Some((tab.id, view.pid()?, view.sent_at()))
        });
        own_tabs_of(std::process::id(), running, &self.usage)
    }

    // A row's click.
    pub(super) fn open_elsewhere(&mut self, id: &str, cx: &mut Context<Workspace>) {
        if let Some(seen) = self.elsewhere.seen.iter().find(|s| s.session.id == id) {
            self.open_checked(seen.session.clone(), None, cx);
        }
    }

    // How the picker, the library, the welcome, "Who wrote this?" and
    // open_asked open a session, with `then` to run once it is open in a
    // tab: in the tab that has it, or after the processes running now say
    // whether to ask first (open_checked), since another terminal may have
    // it open and two writers corrupt it.
    pub(super) fn open_looked(
        &mut self,
        session: Session,
        then: Option<Then>,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        // codex refuses to resume an archived session, and the tab would
        // only show that it quit; kennel never unarchives it itself.
        if session.archived() && self.kennel.with_session(&session.id).is_none() {
            self.toast(archived_note(&session), false, cx);
            return;
        }
        if self.kennel.with_session(&session.id).is_none() {
            self.open_checked(session, then, cx);
            return;
        }
        self.open(&session, window, cx);
        if let Some(then) = then {
            then(self, window, cx);
        }
    }

    // Opens a session no tab has: reads the processes running now off the
    // UI thread, then opens it, asks, or says which tab has it
    // (checked_elsewhere), with `then` to run once it opened without a
    // question. A click while another is looked up wins over it.
    pub(super) fn open_checked(
        &mut self,
        session: Session,
        then: Option<Then>,
        cx: &mut Context<Workspace>,
    ) {
        let clicked = Instant::now();
        self.elsewhere.checks += 1;
        let check = self.elsewhere.checks;
        let tabs = self.own_tabs(cx);
        cx.spawn(async move |this, cx| {
            let (session, holder, there) = cx
                .background_spawn(async move { look_now(session, |s| holder_of(s, &tabs)) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.if_shown(cx, move |this, window, cx| {
                    let checked = Checked {
                        session,
                        holder,
                        there,
                        clicked,
                        check,
                    };
                    this.checked_elsewhere(checked, then, window, cx)
                });
            });
        })
        .detach();
    }

    fn checked_elsewhere(
        &mut self,
        checked: Checked,
        then: Option<Then>,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let moved_on = went_on(self.input_since(checked.clicked), self.overlay.as_ref());
        let open_in = self.kennel.with_session(&checked.session.id);
        let Some(step) = settle(&checked, self.elsewhere.checks, open_in, moved_on) else {
            return;
        };
        let session = checked.session;
        let title = fit(&session.title, 30);
        match step {
            Step::Open => {
                self.bring_here(session, window, cx);
                if let Some(then) = then {
                    then(self, window, cx);
                }
            }
            Step::Ask(holder) => self.ask_open(session, holder, window, cx),
            Step::InTab(first) => {
                if self.show_holding_tab(first, &session, moved_on, window, cx)
                    && let Some(then) = then
                {
                    then(self, window, cx);
                }
            }
            Step::Gone => {
                let folder = tilde(&session.cwd, &self.kennel.home);
                self.toast(format!("{folder} isn't there any more"), false, cx);
            }
            Step::Later => self.toast(
                format!("“{title}” wasn't opened since you went on"),
                false,
                cx,
            ),
        }
    }

    // Whether to open `session` anyway, though `holder` may have it. The
    // offer of yesterday's sessions, which came up by itself, gives way to
    // the question and comes again next start (pick_up.rs).
    pub(super) fn ask_open(
        &mut self,
        session: Session,
        holder: Holder,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        give_way(self);
        self.confirm(Confirm::OpenElsewhere(session, holder), window, cx);
    }

    // How ctrl+shift+t, a "recently closed" row in the picker and the
    // closed tabs' undo start the tab they put back (reopen_closed): at once
    // when it has no session another program could resume, else once the
    // processes running now say nothing else has it open, as for a session
    // no tab has (checked_elsewhere). Until then, or when kennel asks, it
    // stays put back asleep.
    pub(super) fn start_looked(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        self.start_after_look(index, window, cx);
    }

    fn start_after_look(&mut self, index: usize, window: &mut Window, cx: &mut Context<Workspace>) {
        let Some(tab) = self.kennel.tabs.get(index) else {
            return;
        };
        let (Some(id), Provider::Claude | Provider::Codex, None) =
            (tab.spec.session.clone(), tab.spec.provider, &tab.spec.agent)
        else {
            self.start(index, false, window, cx);
            return;
        };
        let clicked = Instant::now();
        let tab_id = tab.id;
        let provider = tab.spec.provider;
        let cwd = tab.spec.cwd.clone();
        let title = tab.name();
        let roots = self.kennel.tab_roots(tab);
        let tabs = self.own_tabs(cx);
        cx.spawn(async move |this, cx| {
            let (session, holder) = cx
                .background_spawn(async move {
                    let session = put_back(&roots, provider, id, cwd, title);
                    let holder = holder_of(&session, &tabs);
                    (session, holder)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.if_shown(cx, move |this, window, cx| {
                    let looked = Looked {
                        session,
                        holder,
                        clicked,
                    };
                    this.looked_before_start(tab_id, looked, window, cx)
                });
            });
        })
        .detach();
    }

    fn looked_before_start(
        &mut self,
        tab_id: u64,
        looked: Looked,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let Looked {
            session,
            holder,
            clicked,
        } = looked;
        // Closed again, or woken by you, while kennel looked.
        let Some(index) = self.kennel.index_of(tab_id) else {
            return;
        };
        let tab = &self.kennel.tabs[index];
        let running = tab.running();
        let name = fit(&tab.name(), 30);
        let moved_on = went_on(self.input_since(clicked), self.overlay.as_ref());
        let Some(step) = start_step(running, holder, moved_on) else {
            return;
        };
        match step {
            Step::Open | Step::Gone => self.start(index, false, window, cx),
            Step::Ask(holder) => self.ask_open(session, holder, window, cx),
            Step::InTab(first) => {
                self.show_holding_tab(first, &session, moved_on, window, cx);
            }
            Step::Later => self.toast(
                format!("“{name}” is back asleep since you went on"),
                false,
                cx,
            ),
        }
    }

    // The tab whose first process is `first`, which has `session` open by
    // its own report or a child's command line: shown, and true, unless you
    // went on while kennel looked, when the toast names it instead. A tab
    // that closed or slept since is said to, and nothing opens: look again
    // by opening it again.
    pub(super) fn show_holding_tab(
        &mut self,
        first: u32,
        session: &Session,
        moved_on: bool,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> bool {
        let index = self.kennel.tabs.iter().position(|tab| {
            tab.view()
                .is_some_and(|view| view.read(cx).pid() == Some(first))
        });
        let tab = index.map(|i| self.kennel.tabs[i].name());
        match shown_tab(index, moved_on) {
            Some(index) => {
                self.show(index, window, cx);
                true
            }
            None => {
                self.toast(in_tab_text(session, tab.as_deref()), false, cx);
                false
            }
        }
    }

    pub(super) fn bring_here(
        &mut self,
        session: Session,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        self.elsewhere.seen.retain(|s| s.session.id != session.id);
        self.open(&session, window, cx);
        self.locate_active();
        cx.notify();
    }

    fn toggle_elsewhere(&mut self, cx: &mut Context<Workspace>) {
        self.prefs.elsewhere_open = !self.prefs.elsewhere_open;
        self.save_prefs();
        cx.notify();
    }

    // The settings switch. Turned off, the rows go.
    pub(super) fn set_elsewhere(&mut self, on: bool, cx: &mut Context<Workspace>) {
        self.prefs.elsewhere = on;
        if on {
            self.elsewhere.read_soon();
        }
        self.read_elsewhere(cx);
        self.save_prefs();
        cx.notify();
    }

    // The rows, without the ones a tab took since the last read, nor, while
    // the pane shows the welcome, the ones its Recent list already offers.
    fn elsewhere_rows(&self) -> Vec<&Seen> {
        if !self.prefs.elsewhere {
            return Vec::new();
        }
        let recent: Vec<&Session> = match self.kennel.tab() {
            None => self.recent(),
            Some(_) => Vec::new(),
        };
        let in_recent = |s: &Session| {
            recent
                .iter()
                .any(|r| r.provider == s.provider && r.id == s.id)
        };
        self.elsewhere
            .seen
            .iter()
            .filter(|s| self.kennel.with_session(&s.session.id).is_none())
            .filter(|s| !in_recent(&s.session))
            .collect()
    }

    // Each frame, with the list's own rows (sidebar.rs): the chevron turns
    // like a folder's, and rows ease in like new tabs.
    pub(super) fn lay_out_elsewhere(&mut self, calm: bool) {
        let open = self.prefs.elsewhere_open;
        let response = (!calm).then_some(if open { OPEN } else { CLOSE });
        self.motion.turn(CHEVRON, open, response);
        let ids: Vec<String> = if open {
            self.elsewhere_rows()
                .into_iter()
                .map(|s| s.session.id.clone())
                .collect()
        } else {
            Vec::new()
        };
        let row = self.row_height();
        for (i, id) in ids.into_iter().enumerate() {
            let top = i as f32 * (row + ROW_GAP);
            self.motion.elsewhere.place(id, top, Enter::Ease, response);
        }
        self.motion.elsewhere.finish();
    }

    // Where each row's top and bottom are in the list, for the "3 more"
    // cues, with the group starting at `top`.
    pub(super) fn elsewhere_spans(&self, top: Pixels) -> Vec<(Pixels, Pixels)> {
        if !self.prefs.elsewhere_open {
            return Vec::new();
        }
        let first = top + px(GROUP_GAP + FOLDER_ROW + ROW_GAP);
        let row = self.row_height();
        (0..self.elsewhere_rows().len())
            .map(|i| {
                let at = first + px(i as f32 * (row + ROW_GAP));
                (at, at + px(row))
            })
            .collect()
    }

    // The group under the list's last row, from `top` down, with how tall it
    // is in design pixels; nothing while no session runs elsewhere.
    pub(super) fn render_elsewhere(
        &self,
        top: Pixels,
        t: &Tokens,
        cx: &mut Context<Workspace>,
    ) -> Option<(Div, f32)> {
        let rows = self.elsewhere_rows();
        if rows.is_empty() {
            return None;
        }
        let open = self.prefs.elsewhere_open;
        let shown = if open { rows.len() } else { 0 };
        let height = GROUP_GAP + FOLDER_ROW + shown as f32 * (ROW_GAP + self.row_height());
        let header = self.elsewhere_header(rows.len(), open, t, cx);
        let rows = rows
            .into_iter()
            .take(shown)
            .enumerate()
            .map(|(i, seen)| self.elsewhere_row(i, seen, t, cx));
        // The rows are a list of their own for screen readers, after the
        // header, which folds them.
        let rows = div()
            .id("elsewhere-rows")
            .list_box("Elsewhere")
            .flex()
            .flex_col()
            .gap(px(ROW_GAP))
            .children(rows);
        let group = div()
            .absolute()
            .left(px(LIST_LEFT))
            .right(px(LIST_RIGHT))
            .top(top + px(GROUP_GAP))
            .flex()
            .flex_col()
            .gap(px(ROW_GAP))
            .child(header)
            .when(shown > 0, |el| el.child(rows));
        Some((group, height))
    }

    fn elsewhere_header(
        &self,
        count: usize,
        open: bool,
        t: &Tokens,
        cx: &mut Context<Workspace>,
    ) -> Stateful<Div> {
        let turn = self
            .motion
            .chevron(CHEVRON)
            .unwrap_or(if open { 1. } else { 0. });
        div()
            .id("elsewhere")
            .role(Role::Button)
            .aria_label("Elsewhere")
            .aria_expanded(open)
            .aria_description(match count {
                1 => "1 session running outside Kennel".to_string(),
                n => format!("{n} sessions running outside Kennel"),
            })
            .flex()
            .flex_none()
            .items_center()
            .gap(px(S8))
            .h(px(FOLDER_ROW))
            .pl(px(ROW_X))
            .pr(px(S6))
            .rounded(px(R_SM))
            .tooltip(tooltip(
                "Claude and Codex sessions running outside Kennel",
                None,
            ))
            .tooltip_show_delay(tooltip_delay())
            .on_click(cx.listener(|this, _, _, cx| {
                if this.overlay.is_none() {
                    this.toggle_elsewhere(cx);
                }
            }))
            .child(status_slot(
                icon(IconName::ChevronRight.path(), ICON_SM, t.text_muted)
                    .with_transformation(Transformation::rotate(radians(turn * FRAC_PI_2))),
            ))
            // A folder's header, as quiet as one whose tabs all sleep: these
            // sessions run, but not in kennel.
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .typ(Type::Heading)
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(t.text_secondary)
                    .child("Elsewhere"),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .h(px(H_BADGE))
                    .px(px(S4))
                    .typ(Type::Caption)
                    .text_color(t.asleep_muted)
                    .child(count.to_string()),
            )
    }

    fn elsewhere_row(
        &self,
        index: usize,
        seen: &Seen,
        t: &Tokens,
        cx: &mut Context<Workspace>,
    ) -> Stateful<Div> {
        let s = &seen.session;
        let word = match seen.turn {
            Some(Turn::Working) => Some("working"),
            Some(Turn::Done) => Some("done"),
            None => None,
        };
        let (offset, opacity) = self.motion.elsewhere.at(&s.id);
        let (text, muted) = (t.asleep_text, t.asleep_muted);
        let word_room = word.map_or(0., |w| small_width(w) + S8);
        let room =
            self.sidebar.width - LIST_LEFT - LIST_RIGHT - (ROW_X + PAD_RIGHT + LINE_2 + LEAD_MARK);
        let path_chars = ((room - word_room) / MONO_AVG).floor().max(4.) as usize;
        let two_lines = self.prefs.two_line_rows;
        // On one line, the word follows the title; with two it ends the
        // path's line.
        let word = word.map(|w| div().flex_none().ml(px(S8)).typ(Type::Caption).child(w));
        let (trailing, word) = if two_lines {
            (None, word)
        } else {
            (word, None)
        };
        let id = s.id.clone();
        let said = format!(
            "{}, in {}",
            row_state(seen),
            tilde(&s.cwd, &self.kennel.home)
        );
        div()
            .id(("elsewhere-row", index))
            .option(false)
            .aria_label(s.title.clone())
            .aria_description(said)
            .relative()
            .top(px(offset))
            .when(opacity < 1., |el| el.opacity(opacity))
            .flex()
            .flex_col()
            .flex_none()
            .justify_center()
            .h(px(self.row_height()))
            .pl(px(ROW_X))
            .pr(px(PAD_RIGHT))
            .rounded(px(R_SM))
            .tooltip(tooltip(row_tip(seen), None))
            .tooltip_show_delay(tooltip_delay())
            .on_click(cx.listener(move |this, _, _, cx| {
                if this.overlay.is_none() {
                    this.open_elsewhere(&id, cx);
                }
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(S8))
                    .h(px(Type::Small.metrics().1))
                    .child(status_slot(marks::elsewhere(
                        seen.turn == Some(Turn::Working),
                        t,
                    )))
                    .child(marks::provider(s.provider, t.text_secondary, t))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .typ(Type::Small)
                            .text_color(text)
                            .child(s.title.clone()),
                    )
                    .children(trailing.map(|w| w.text_color(muted))),
            )
            .when(two_lines, |el| {
                el.child(
                    div()
                        .flex()
                        .items_center()
                        .h(px(Type::Mono.metrics().1))
                        .pl(px(LINE_2 + LEAD_MARK))
                        .typ(Type::Mono)
                        .text_color(muted)
                        .whitespace_nowrap()
                        .child(div().flex_1().min_w_0().overflow_hidden().child(short_path(
                            &s.cwd,
                            &self.kennel.home,
                            path_chars,
                        )))
                        .children(word),
                )
            })
    }
}

// What a row shows, to tell whether a read changed anything on screen.
fn shown(seen: &Seen) -> (String, String, Option<Turn>) {
    (
        seen.session.id.clone(),
        seen.session.title.clone(),
        seen.turn,
    )
}

// "Working, from its transcript. Click to open it here if nothing else has
// it open."
fn row_tip(seen: &Seen) -> String {
    let state = row_state(seen);
    format!("{state}. Click to open it here, after asking if something else may have it open.")
}

// What a row's mark and word say, for its tooltip and a screen reader.
fn row_state(seen: &Seen) -> &'static str {
    match seen.turn {
        Some(Turn::Working) => "Working, from its transcript",
        Some(Turn::Done) => "Finished its turn, from its transcript",
        None => "Running outside Kennel",
    }
}

#[cfg(test)]
mod tests {
    // Not super::*: gpui's own `test` attribute would come with it.
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::time::{Duration, Instant, SystemTime};

    use kennel::launch::Roots;
    use kennel::provider::Provider;
    use kennel::sessions::Session;
    use kennel::turn::Turn;

    use super::{
        Checked, Elsewhere, Holder, Holding, OwnTabs, Owners, Seen, Step, UsageState, in_tab_text,
        keep, keep_free, look, own_tabs_of, row_tip, settle, shown_tab, start_step, step, to_wake,
        who_may_hold, why_may_hold,
    };
    use crate::platform::Running;
    use crate::usage::Report;

    #[test]
    fn an_archived_codex_session_says_how_to_bring_it_back() {
        let session = Session {
            provider: Provider::Codex,
            id: "019d-aaaa".into(),
            cwd: "/w".into(),
            title: "fix the flaky test".into(),
            modified: SystemTime::now(),
            config: "/h/.codex".into(),
            path: "/h/.codex/archived_sessions/rollout-2026-01-01T00-00-00-019d-aaaa.jsonl".into(),
            headless: false,
            version: None,
        };
        assert!(session.archived());
        assert_eq!(
            super::archived_note(&session),
            "“fix the flaky test” is archived in Codex. Run codex unarchive 019d-aaaa to resume it."
        );
    }

    #[test]
    fn a_tabs_report_counts_only_from_the_process_that_sent_it() {
        let mut usage = UsageState::default();
        let report = |tab: u64, session: &str| Report {
            tab,
            session: Some(session.into()),
            ..Report::default()
        };
        usage.keep_report(report(1, "a"), Some(100));
        usage.keep_report(report(2, "b"), Some(200));
        // Tab 2 slept and woke since its report: process 300 now. Tab 3
        // never reported.
        let tabs = own_tabs_of(10, [(1, 100, None), (2, 300, None), (3, 400, None)], &usage);
        assert_eq!(tabs.kennel, 10);
        assert_eq!(tabs.on, [(100, "a".to_string())].into_iter().collect());
    }

    #[test]
    fn a_tabs_report_settles_only_well_after_its_last_key() {
        let mut usage = UsageState::default();
        for (tab, pid) in [(1, 100), (2, 200), (3, 300), (4, 400)] {
            let report = Report {
                tab,
                session: Some(format!("s{tab}")),
                ..Report::default()
            };
            usage.keep_report(report, Some(pid));
        }
        let now = Instant::now();
        let running = [
            // Nothing typed since it started.
            (1, 100, None),
            // Typed into a minute before its report.
            (2, 200, Some(now - Duration::from_secs(60))),
            // Typed into moments before it: the report may be from before
            // a /resume that key finished.
            (3, 300, Some(now - Duration::from_secs(2))),
            // Typed into after it.
            (4, 400, Some(now + Duration::from_secs(1))),
        ];
        let tabs = own_tabs_of(10, running, &usage);
        assert_eq!(tabs.on.len(), 4);
        assert_eq!(tabs.settled, [100, 200].into());
    }

    fn session(id: &str, provider: Provider, cwd: &str, age: u64) -> Session {
        Session {
            provider,
            id: id.into(),
            cwd: cwd.into(),
            title: "fix the login".into(),
            modified: SystemTime::now() - Duration::from_secs(age),
            config: "/tmp/.claude".into(),
            path: "/tmp/none.jsonl".into(),
            headless: false,
            version: None,
        }
    }

    #[test]
    fn sessions_kennel_runs_or_just_closed_are_not_elsewhere() {
        let now = SystemTime::now();
        let owners = Owners {
            sessions: vec!["tab".into()],
            unknown: vec![(Provider::Codex, "/work/cli".into())],
            closed: vec![
                ("closed".into(), now - Duration::from_secs(30)),
                ("closed-then-worked".into(), now - Duration::from_secs(300)),
            ],
        };
        let has = |id: &str, provider: Provider, cwd: &str| {
            owners.have(&session(id, provider, cwd, 5), |a, b| a == b)
        };
        assert!(has("tab", Provider::Claude, "/work/app"));
        // A codex tab still finding its session may be writing this one.
        assert!(has("new", Provider::Codex, "/work/cli"));
        assert!(!has("new", Provider::Claude, "/work/cli"));
        assert!(!has("new", Provider::Codex, "/work/app"));
        // Its tab closed and it stopped; or it went on in another terminal.
        assert!(has("closed", Provider::Claude, "/work/app"));
        assert!(!has("closed-then-worked", Provider::Claude, "/work/app"));
        assert!(!has("other", Provider::Claude, "/work/app"));
    }

    // Written into `home` like claude writes one, `age` seconds ago.
    fn transcript(home: &Path, id: &str, cwd: &Path, entrypoint: &str, age: u64) {
        let path = home.join(format!(".claude/projects/-app/{id}.jsonl"));
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let line = serde_json::json!({
            "type": "user", "cwd": cwd, "entrypoint": entrypoint,
            "message": {"role": "user", "content": "fix it"},
        });
        fs::write(&path, format!("{line}\n")).unwrap();
        let at = SystemTime::now() - Duration::from_secs(age);
        fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(at)
            .unwrap();
    }

    #[test]
    fn a_tab_in_the_same_folder_by_another_path_still_owns_its_session() {
        let home = tempfile::tempdir().unwrap();
        let project = home.path().join("app");
        fs::create_dir_all(project.join("sub")).unwrap();
        transcript(home.path(), "new", &project, "cli", 5);
        // A claude tab not yet reporting its session, whose folder was
        // written another way that leads to the same place.
        let owners = Owners {
            unknown: vec![(Provider::Claude, project.join("sub/.."))],
            ..Owners::default()
        };
        assert!(look(&[Roots::home(home.path())], &owners, SystemTime::now()).is_empty());
        let found = look(
            &[Roots::home(home.path())],
            &Owners::default(),
            SystemTime::now(),
        );
        assert_eq!(found.len(), 1);
    }

    #[test]
    fn only_recent_typed_in_sessions_in_folders_still_there_are_found() {
        let home = tempfile::tempdir().unwrap();
        let project = home.path().join("app");
        fs::create_dir_all(&project).unwrap();
        let cwd = project.to_string_lossy().into_owned();
        let write = |id: &str, cwd: &str, extra: &str, age: u64| {
            let path = home
                .path()
                .join(format!(".claude/projects/-app/{id}.jsonl"));
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            let line = serde_json::json!({
                "type": "user", "cwd": cwd, "entrypoint": extra, "version": "2.1.3",
                "message": {"role": "user", "content": "fix it"},
            });
            fs::write(&path, format!("{line}\n")).unwrap();
            let at = SystemTime::now() - Duration::from_secs(age);
            fs::File::options()
                .write(true)
                .open(&path)
                .unwrap()
                .set_modified(at)
                .unwrap();
        };
        write("live", &cwd, "cli", 5);
        write("old", &cwd, "cli", 3600);
        write("headless", &cwd, "sdk-cli", 5);
        write("gone", "/nowhere/kennel-test", "cli", 5);
        write("mine", &cwd, "cli", 5);
        let owners = Owners {
            sessions: vec!["mine".into()],
            ..Owners::default()
        };
        let found = look(&[Roots::home(home.path())], &owners, SystemTime::now());
        let ids: Vec<_> = found.iter().map(|s| s.session.id.as_str()).collect();
        assert_eq!(ids, ["live"]);
        assert_eq!(found[0].turn, Some(Turn::Working));
    }

    #[test]
    fn a_read_that_comes_back_after_the_setting_went_off_shows_nothing() {
        let seen = vec![
            Seen {
                session: session("a", Provider::Claude, "/work/app", 5),
                turn: None,
            },
            Seen {
                session: session("taken", Provider::Claude, "/work/app", 5),
                turn: None,
            },
        ];
        let owners = Owners {
            sessions: vec!["taken".into()],
            ..Owners::default()
        };
        assert!(keep(seen.clone(), false, &owners).is_empty());
        let kept: Vec<_> = keep(seen, true, &owners)
            .into_iter()
            .map(|s| s.session.id)
            .collect();
        assert_eq!(kept, ["a"]);
    }

    fn by(pid: u32, ours: bool, terminal: Option<&str>) -> Holding {
        Holding {
            pid,
            // The tests' tabs start with process 3.
            tab: ours.then_some(3),
            terminal: terminal.map(String::from),
            cwd: None,
            newest: false,
        }
    }

    #[test]
    fn a_session_another_program_may_have_open_is_only_opened_after_asking() {
        let outside = [
            Holder::Named(by(7, false, None)),
            Holder::Folder(by(7, false, Some("term"))),
            Holder::Reach(by(7, false, Some("term"))),
            Holder::Unsure { maybe: None },
            Holder::Unsure {
                maybe: Some(by(7, false, None)),
            },
            // A tab that may have it, but doesn't say: asked about too,
            // with "Open Anyway", not left there.
            Holder::Folder(by(7, true, None)),
            Holder::Reach(by(7, true, None)),
            Holder::Unsure {
                maybe: Some(by(7, true, None)),
            },
        ];
        for holder in outside {
            assert_eq!(step(holder.clone(), true, false), Step::Ask(holder.clone()));
        }
        // Nothing has it, however lately it was written: what wrote it went.
        assert_eq!(step(Holder::Free, true, false), Step::Open);
    }

    #[test]
    fn one_a_tab_has_is_left_there() {
        let holder = Holder::Named(by(7, true, None));
        for moved_on in [false, true] {
            for there in [false, true] {
                assert_eq!(step(holder.clone(), there, moved_on), Step::InTab(3));
            }
        }
    }

    #[test]
    fn only_the_newest_click_on_a_session_no_tab_took_opens_or_asks() {
        let checked = |age: u64, check: u64| Checked {
            session: session("s", Provider::Claude, "/work/app", age),
            holder: Holder::Free,
            there: true,
            clicked: Instant::now(),
            check,
        };
        assert_eq!(settle(&checked(600, 3), 3, None, false), Some(Step::Open));
        // Written to moments ago by something that has gone: opened too.
        assert_eq!(settle(&checked(1, 3), 3, None, false), Some(Step::Open));
        // A later click replaced it.
        assert_eq!(settle(&checked(600, 3), 4, None, false), None);
        assert_eq!(settle(&checked(1, 3), 4, None, false), None);
        // A tab took it while kennel looked.
        assert_eq!(settle(&checked(600, 3), 3, Some(0), false), None);
        assert_eq!(settle(&checked(600, 3), 3, None, true), Some(Step::Later));
    }

    fn agent(pid: u32, ppid: u32, name: &str, cwd: &str) -> Running {
        Running {
            pid,
            ppid,
            name: name.into(),
            args: Some(vec![name.into()]),
            cwd: Some(cwd.into()),
        }
    }

    #[test]
    fn yesterdays_sessions_another_program_may_have_are_not_offered() {
        let kennel = 10;
        let mut tabs = OwnTabs {
            kennel,
            on: [(20, "tab-session".to_string())].into(),
            ..OwnTabs::default()
        };
        let mut sessions = vec![
            session("in-a-terminal", Provider::Claude, "/work/app", 5),
            session("free", Provider::Claude, "/work/web", 5),
            session("codex", Provider::Codex, "/work/cli", 5),
            session("beside-a-tab", Provider::Claude, "/work/tab", 5),
        ];
        let running = [
            agent(kennel, 1, "kennel-desktop", "/"),
            agent(30, 1, "claude", "/work/app"),
            agent(31, 1, "codex", "/work/other"),
            // A claude tab whose status line says it is on its own session,
            // which may be older than a /clear or /resume.
            agent(20, kennel, "claude", "/work/tab"),
        ];
        let mut kept = sessions.clone();
        keep_free(&mut kept, Some(&running), &tabs);
        let ids: Vec<_> = kept.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids, ["free"]);
        // With nothing typed into that tab since it reported, its claude is
        // on its own session, and the one beside it is free.
        tabs.settled = [20].into();
        let mut kept = sessions.clone();
        keep_free(&mut kept, Some(&running), &tabs);
        let ids: Vec<_> = kept.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids, ["free", "beside-a-tab"]);
        tabs.settled.clear();
        // Without the list nothing counts as free.
        keep_free(&mut sessions, None, &tabs);
        assert!(sessions.is_empty());
    }

    #[test]
    fn a_claude_in_another_worktree_of_the_repository_counts() {
        let root = tempfile::tempdir().unwrap();
        let main = root.path().join("app");
        let linked = root.path().join("app-fix");
        let apart = root.path().join("web");
        let meta = main.join(".git/worktrees/app-fix");
        fs::create_dir_all(&meta).unwrap();
        fs::create_dir_all(&linked).unwrap();
        fs::create_dir_all(apart.join(".git")).unwrap();
        fs::write(meta.join("commondir"), "../..\n").unwrap();
        fs::write(linked.join(".git"), format!("gitdir: {}\n", meta.display())).unwrap();
        let s = session("s", Provider::Claude, &main.to_string_lossy(), 5);
        let tabs = OwnTabs {
            kennel: 10,
            ..OwnTabs::default()
        };
        let held = |cwd: &Path| {
            let running = [agent(30, 1, "claude", &cwd.to_string_lossy())];
            super::holder_among(Some(&running), &tabs, &s)
        };
        assert!(matches!(held(&linked), Holder::Reach(h) if h.pid == 30));
        assert_eq!(held(&apart), Holder::Free);
    }

    #[test]
    fn a_claude_in_the_folder_by_another_path_counts() {
        let root = tempfile::tempdir().unwrap();
        let app = root.path().join("app");
        fs::create_dir_all(app.join("sub")).unwrap();
        // The transcript's folder written one way, the process's another
        // (on a Mac, /tmp and /private/tmp), both leading to the same place.
        let s = session(
            "s",
            Provider::Claude,
            &app.join("sub/..").to_string_lossy(),
            5,
        );
        let real = fs::canonicalize(&app).unwrap();
        let running = [agent(30, 1, "claude", &real.to_string_lossy())];
        let tabs = OwnTabs {
            kennel: 10,
            ..OwnTabs::default()
        };
        let held = super::holder_among(Some(&running), &tabs, &s);
        assert!(
            matches!(held, Holder::Folder(ref h) if h.pid == 30),
            "{held:?}"
        );
    }

    #[test]
    fn a_click_looks_at_the_session_as_of_now_and_opens_one_nothing_holds() {
        let dir = tempfile::tempdir().unwrap();
        // The row read it an hour ago; claude in a terminal wrote it a
        // moment ago, and has quit since.
        let mut s = session("s", Provider::Claude, &dir.path().to_string_lossy(), 3600);
        s.path = dir.path().join("s.jsonl");
        fs::write(&s.path, "{}\n").unwrap();
        let mut seen = None;
        let (now, holder, there) = super::look_now(s, |s| {
            seen = Some(s.modified);
            Holder::Free
        });
        assert!(now.is_live());
        assert_eq!(
            seen,
            Some(now.modified),
            "the holder saw the session as of now"
        );
        assert!(there);
        let checked = Checked {
            session: now,
            holder,
            there,
            clicked: Instant::now(),
            check: 1,
        };
        assert_eq!(settle(&checked, 1, None, false), Some(Step::Open));
        // Its folder gone while kennel looked.
        let gone = session("g", Provider::Claude, "/nowhere/kennel-test", 3600);
        assert!(!super::look_now(gone, |_| Holder::Free).2);
    }

    #[test]
    fn a_closed_tab_put_back_starts_on_a_session_written_moments_ago_that_nothing_holds() {
        let home = tempfile::tempdir().unwrap();
        let project = home.path().join("app");
        fs::create_dir_all(&project).unwrap();
        let roots = Roots::home(home.path());
        let put_back = |id: &str| {
            let title = "fix the login".to_string();
            super::put_back(&roots, Provider::Claude, id.into(), project.clone(), title)
        };
        let id = "0a1b2c3d-0000-4000-8000-000000000001";
        transcript(home.path(), id, &project, "cli", 5);
        let written = put_back(id);
        assert_eq!(
            written.path,
            home.path()
                .join(format!(".claude/projects/-app/{id}.jsonl"))
        );
        assert!(written.is_live());
        assert_eq!(start_step(false, Holder::Free, false), Some(Step::Open));
        // Never written: by its id and folder alone.
        let never = put_back("0a1b2c3d-0000-4000-8000-000000000002");
        assert_eq!(never.cwd, project);
        assert_eq!(never.modified, SystemTime::UNIX_EPOCH);
        assert!(!never.is_live());
    }

    fn rust_files(dir: &Path, found: &mut Vec<PathBuf>) {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                rust_files(&path, found);
            } else if path.extension().is_some_and(|e| e == "rs") {
                found.push(path);
            }
        }
    }

    // The body of the first function in `text` whose signature starts with
    // `sig`, up to its closing brace at the method's indent.
    fn body<'a>(text: &'a str, sig: &str) -> &'a str {
        let after = text.split(sig).nth(1).unwrap_or_else(|| panic!("no {sig}"));
        &after[..after.find("\n    }\n").unwrap()]
    }

    // Every place that opens a session goes through open_looked, which
    // opens it in the tab that has it or looks through the processes first:
    // only elsewhere.rs opens one directly, and the "Open Anyway" answer in
    // commands.rs. That takes in the session kennel is started with and
    // the doorbell's (`why --open`), in main.rs, through open_asked. Every
    // file under desktop/src is read, the platform and doorbell ones too.
    #[test]
    fn sessions_open_only_after_the_look_through_the_processes() {
        let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let ui = src.join("ui");
        let mut files = Vec::new();
        rust_files(&src, &mut files);
        assert!(files.len() > 50, "{} files", files.len());
        for name in ["main.rs", "doorbell.rs", "app.rs", "platform/mod.rs"] {
            assert!(files.contains(&src.join(name)), "{name}");
        }
        // Put together, so this test's own words don't count. Any call of
        // Workspace::open, whatever it is called on and however its session
        // is passed, takes a session; the editor in lsp.rs's tests and a
        // file opened for writing don't.
        let call = [".open", "("].concat();
        let not_a_session = |line: &str| {
            line.contains(&["editor", &call].concat())
                || line.contains(&[&call, "&path)"].concat())
                || line.contains(&[&call, "path)"].concat())
        };
        for path in &files {
            // With `/` between its names, on Windows too.
            let names = path.strip_prefix(&src).unwrap().components();
            let name = (names.map(|c| c.as_os_str().to_string_lossy()))
                .collect::<Vec<_>>()
                .join("/");
            let text = fs::read_to_string(path).unwrap();
            let opens = text
                .lines()
                .filter(|line| line.contains(&call) && !not_a_session(line))
                .count();
            let allowed = match name.as_ref() {
                "ui/elsewhere.rs" => 2,
                "ui/commands.rs" => 1,
                _ => 0,
            };
            assert_eq!(opens, allowed, "{name} opens a session without the look");
        }
        for name in ["picker.rs", "library.rs", "cards.rs", "who_wrote.rs"] {
            let text = fs::read_to_string(ui.join(name)).unwrap();
            assert!(text.contains("self.open_looked("), "{name}");
        }
        let main = fs::read_to_string(src.join("main.rs")).unwrap();
        assert_eq!(main.matches("this.open_asked(session").count(), 2);
        let tabs = fs::read_to_string(ui.join("tabs.rs")).unwrap();
        let asked = body(&tabs, "pub fn open_asked(");
        assert!(asked.contains("self.open_looked(session, None, window, cx)"));
        // A closed tab put back starts its session only after the look too.
        let reopen = body(&tabs, "fn reopen_closed(");
        assert!(reopen.contains("self.start_looked(index, window, cx)"));
        assert!(!reopen.contains("self.start("));
        // So does a new tab on one of a tab's earlier sessions, which the
        // tab menu opens only through open_earlier.
        let earlier = body(&tabs, "pub(super) fn open_earlier(");
        assert!(earlier.contains("self.start_looked(index, window, cx)"));
        assert!(!earlier.contains("self.start("));
        // Workspace::open_earlier in menu.rs, and Kennel's in tabs.rs and
        // the tests of app.rs and app/accounts_tests.rs, nowhere else.
        let earlier_call = [".open_earlier", "("].concat();
        let menu = fs::read_to_string(ui.join("menu.rs")).unwrap();
        let pick = body(&menu, "fn pick_earlier(");
        let pick_call = format!("self{earlier_call}&session, window, cx)");
        assert_eq!(pick.matches(&pick_call).count(), 1);
        assert!(!pick.contains("self.start("));
        for path in &files {
            // With `/` between its names, on Windows too.
            let names = path.strip_prefix(&src).unwrap().components();
            let name = (names.map(|c| c.as_os_str().to_string_lossy()))
                .collect::<Vec<_>>()
                .join("/");
            let text = fs::read_to_string(path).unwrap();
            let allowed = match name.as_ref() {
                "ui/menu.rs" | "ui/tabs.rs" | "app/accounts_tests.rs" => 1,
                "app.rs" => 3,
                _ => 0,
            };
            let calls = text.matches(&earlier_call).count();
            assert_eq!(
                calls, allowed,
                "{name} opens an earlier session another way"
            );
        }
        // The offer lists only what offerable leaves, and enter brings back
        // only what still_free leaves, looked at again since the offer may
        // have waited.
        let pick_up = fs::read_to_string(ui.join("pick_up.rs")).unwrap();
        let offer = body(&pick_up, "pub(super) fn offer_pick_up(");
        assert!(offer.contains("offerable(found, platform::process::running, &tabs)"));
        assert!(offer.contains("this.show_pick_up(found, today, true, cx);"));
        let all = body(&pick_up, "pub(super) fn pick_up_all(");
        assert!(all.contains("still_free(sessions, running.as_deref(), &tabs)"));
        assert!(all.contains("this.bring_back(free, left_out, cx);"));
        assert_eq!(all.matches("bring_back(").count(), 1);
        // Kennel adds them out of sight, where its tests check it.
        let back = body(&pick_up, "fn bring_back(");
        assert!(back.contains("self.kennel.bring_back(&sessions)"));
        assert!(!back.contains("self.kennel.insert("));
    }

    // What the look and its answer do is in pure functions with tests of
    // their own; these are the lines that hand them their work, and a break
    // in any would start a second claude or codex on a held session.
    #[test]
    fn the_look_and_its_answer_are_wired_in() {
        let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/ui");
        let text = fs::read_to_string(src.join("elsewhere.rs")).unwrap();
        // A session no tab has goes to the look, and only one a tab has
        // is opened (shown) at once.
        let looked = body(&text, "pub(super) fn open_looked(");
        assert!(looked.contains(
            "if self.kennel.with_session(&session.id).is_none() {\n            \
             self.open_checked(session, then, cx);\n            return;\n        }"
        ));
        // Both looks read the processes and the transcript as it is now
        // (look_now, put_back), and nothing counts as free without that.
        let click = body(&text, "fn open_checked(");
        assert!(click.contains("look_now(session, |s| holder_of(s, &tabs))"));
        let start = body(&text, "fn start_after_look(");
        assert!(start.contains("let session = put_back(&roots, provider, id, cwd, title);"));
        assert!(start.contains("let holder = holder_of(&session, &tabs);"));
        for (sig, look) in [("open_checked", click), ("start_looked", start)] {
            assert!(!look.contains("Holder::Free"), "{sig}");
            assert!(!look.contains("Session {"), "{sig}");
        }
        // Both answers know whether you went on since the click.
        for sig in ["fn checked_elsewhere(", "fn looked_before_start("] {
            assert!(
                body(&text, sig).contains("let moved_on = went_on(self.input_since("),
                "{sig}"
            );
        }
        assert!(body(&text, "fn open_checked(").contains("this.checked_elsewhere(checked,"));
        assert!(body(&text, "fn start_after_look(").contains("this.looked_before_start("));
        // The way in to that look goes through it, and only it starts.
        let way = body(&text, "pub(super) fn start_looked(");
        assert!(way.contains("self.start_after_look(index, window, cx);"));
        assert!(!way.contains("self.start("));
        // Each answer that may be held asks, and only Open opens or starts.
        let ask = "Step::Ask(holder) => self.ask_open(session, holder, window, cx),";
        let checked = body(&text, "fn checked_elsewhere(");
        assert!(checked.contains("settle(&checked, self.elsewhere.checks, open_in, moved_on)"));
        assert!(checked.contains(ask));
        assert_eq!(checked.matches("self.bring_here(").count(), 1);
        assert!(checked.contains("Step::Open => {\n                self.bring_here("));
        let start = body(&text, "fn looked_before_start(");
        assert!(start.contains("start_step(running, holder, moved_on)"));
        assert!(start.contains("let running = tab.running();"));
        assert!(start.contains(ask));
        assert_eq!(start.matches("self.start(").count(), 1);
        assert!(start.contains("Step::Open | Step::Gone => self.start("));
        let asked = body(&text, "fn ask_open(");
        assert!(
            asked.contains("self.confirm(Confirm::OpenElsewhere(session, holder), window, cx)")
        );
        assert!(body(&text, "fn show_holding_tab(").contains("shown_tab(index, moved_on)"));
        assert!(body(&text, "pub(super) fn read_elsewhere(").contains("if !e.due() {"));
        // "Open Anyway" wakes the closed tab put back asleep while kennel
        // asked, or the sleeping tab a wake asked about, without another
        // look.
        let commands = fs::read_to_string(src.join("commands.rs")).unwrap();
        let answer = body(&commands, "pub(super) fn answer(");
        assert!(answer.contains(
            "if let Some(id) = super::elsewhere::to_wake(had) {\n                    \
             self.wake_now(id, window, cx);"
        ));
    }

    #[test]
    fn a_tab_woken_while_kennel_looked_is_not_started_again() {
        let holders = [
            Holder::Named(by(7, false, None)),
            Holder::Folder(by(7, false, None)),
            Holder::Unsure { maybe: None },
            Holder::Free,
        ];
        for holder in holders {
            for moved_on in [false, true] {
                assert_eq!(start_step(true, holder.clone(), moved_on), None);
                assert_eq!(
                    start_step(false, holder.clone(), moved_on),
                    Some(step(holder.clone(), true, moved_on))
                );
            }
        }
        assert_eq!(start_step(false, Holder::Free, false), Some(Step::Open));
    }

    #[test]
    fn the_tab_that_has_it_is_shown_only_if_you_did_not_go_on() {
        assert_eq!(shown_tab(Some(2), false), Some(2));
        assert_eq!(shown_tab(Some(2), true), None);
        assert_eq!(shown_tab(None, false), None);
        assert_eq!(shown_tab(None, true), None);
    }

    #[test]
    fn open_anyway_wakes_only_a_tab_left_asleep() {
        assert_eq!(to_wake(Some((4, false))), Some(4));
        assert_eq!(to_wake(Some((4, true))), None);
        assert_eq!(to_wake(None), None);
    }

    #[test]
    fn nothing_is_read_while_the_sidebar_is_hidden() {
        let mut e = Elsewhere::default();
        assert!(!e.due(), "never drawn");
        e.drawn(true);
        assert!(e.due());
        e.drawn(false);
        assert!(!e.due());
        e.drawn(true);
        e.reading = true;
        assert!(!e.due(), "a read is out");
        e.reading = false;
        e.read_at = Some(Instant::now());
        assert!(!e.due(), "read moments ago");
        e.read_at = Instant::now().checked_sub(super::EVERY + Duration::from_secs(1));
        assert!(e.due());
    }

    #[test]
    fn nothing_opens_or_asks_once_you_went_on_or_the_folder_went() {
        let holders = [
            Holder::Named(by(7, false, None)),
            Holder::Folder(by(7, false, None)),
            Holder::Unsure { maybe: None },
            Holder::Free,
        ];
        for holder in holders {
            assert_eq!(step(holder.clone(), true, true), Step::Later);
            assert_eq!(step(holder.clone(), false, false), Step::Gone);
            assert_eq!(step(holder.clone(), false, true), Step::Gone);
        }
    }

    #[test]
    fn the_question_says_which_process_may_have_it() {
        let s = session("s", Provider::Codex, "/home/me/app", 5);
        let home = Path::new("/home/me");
        let ask = |holder| who_may_hold(&holder, &s, home);
        assert_eq!(
            ask(Holder::Named(by(42, false, Some("term")))),
            "Codex has it open now, as process 42 in term."
        );
        assert_eq!(
            ask(Holder::Folder(by(42, false, Some("term")))),
            "Codex in ".to_string()
                + &crate::shown("~/app")
                + " may still have it open, as process 42 in term."
        );
        assert_eq!(
            ask(Holder::Folder(by(42, true, None))),
            "Codex in ".to_string()
                + &crate::shown("~/app")
                + " may still have it open, as process 42 in one of Kennel's tabs."
        );
        let other = |ours| Holding {
            cwd: Some("/home/me/cli".into()),
            ..by(42, ours, Some("term"))
        };
        assert_eq!(
            ask(Holder::Reach(other(false))),
            "Codex in ".to_string()
                + &crate::shown("~/cli")
                + " may still have it open, as process 42 in term."
        );
        assert_eq!(
            ask(Holder::Unsure {
                maybe: Some(by(42, false, None))
            }),
            "Process 42 may be Codex with it open, and Kennel can't read enough of it to tell."
        );
        assert_eq!(
            ask(Holder::Unsure { maybe: None }),
            "Kennel can't tell whether Codex still has it open in another terminal or editor."
        );
        // Why kennel can't be sure goes in the tooltip, in the words the
        // dialog once said itself.
        let why = |holder, s: &Session| why_may_hold(&holder, s);
        assert_eq!(
            why(Holder::Folder(by(42, false, None)), &s).as_deref(),
            Some(
                "After /new or /resume, Codex's command line no longer says which session it has."
            )
        );
        assert_eq!(
            why(Holder::Reach(other(false)), &s).as_deref(),
            Some("Codex's /resume can offer sessions from every folder.")
        );
        let claude = session("s", Provider::Claude, "/home/me/app", 5);
        assert!(
            why(Holder::Folder(by(42, false, None)), &claude)
                .is_some_and(|w| w.starts_with("After /clear or /resume, Claude's"))
        );
        assert_eq!(
            why(Holder::Reach(other(false)), &claude).as_deref(),
            Some(
                "It runs in another worktree of the same Git repository, and Claude's \
                 /resume may list that repository's sessions."
            )
        );
        assert_eq!(why(Holder::Named(by(42, false, None)), &s), None);
        assert_eq!(why(Holder::Unsure { maybe: None }, &s), None);
        // The toast names the tab, so you can find it when kennel didn't
        // show it.
        assert_eq!(
            in_tab_text(&s, Some("api")),
            "“fix the login” is open in “api” already"
        );
        assert_eq!(
            in_tab_text(&s, None),
            "“fix the login” was open in a tab that just closed or slept: try again"
        );
    }

    #[test]
    fn the_tooltip_says_where_the_state_comes_from() {
        let seen = Seen {
            session: session("s", Provider::Claude, "/work/app", 5),
            turn: Some(Turn::Working),
        };
        assert_eq!(
            row_tip(&seen),
            "Working, from its transcript. Click to open it here, after asking if something \
             else may have it open."
        );
        let quiet = Seen {
            session: session("s", Provider::Claude, "/work/app", 300),
            turn: None,
        };
        assert_eq!(
            row_tip(&quiet),
            "Running outside Kennel. Click to open it here, after asking if something else \
             may have it open."
        );
    }

    // A claude and a codex session started in a terminal, outside kennel:
    // both show under Elsewhere, and once one is opened in a tab it wakes
    // on that exact session, in its folder, and leaves the group.
    #[test]
    fn a_session_from_another_terminal_shows_here_and_opens_on_its_own_id() {
        let home = tempfile::tempdir().unwrap();
        let project = home.path().join("app");
        fs::create_dir_all(&project).unwrap();
        let claude_id = "7e3a1b2c-0000-4000-8000-00000000c1a0";
        let codex_id = "019a7e3a-0000-7000-8000-00000000c0de";
        let transcript = home
            .path()
            .join(format!(".claude/projects/-app/{claude_id}.jsonl"));
        fs::create_dir_all(transcript.parent().unwrap()).unwrap();
        let line = serde_json::json!({
            "type": "user", "cwd": project, "entrypoint": "cli", "version": "2.1.3",
            "sessionId": claude_id, "message": {"role": "user", "content": "fix it"},
        });
        fs::write(&transcript, format!("{line}\n")).unwrap();
        let rollout = home.path().join(format!(
            ".codex/sessions/2026/11/30/rollout-2026-11-30T09-00-00-{codex_id}.jsonl"
        ));
        fs::create_dir_all(rollout.parent().unwrap()).unwrap();
        let meta = serde_json::json!({
            "type": "session_meta",
            "payload": {"id": codex_id, "cwd": project, "originator": "codex_cli_rs"},
        });
        let prompt = serde_json::json!({
            "type": "event_msg",
            "payload": {"type": "user_message", "message": "add the docs", "images": []},
        });
        fs::write(&rollout, format!("{meta}\n{prompt}\n")).unwrap();

        let roots = [Roots::home(home.path())];
        let found = look(&roots, &Owners::default(), SystemTime::now());
        let mut ids: Vec<&str> = found.iter().map(|s| s.session.id.as_str()).collect();
        ids.sort();
        assert_eq!(ids, [codex_id, claude_id]);
        // Nothing else has them open: a click opens them.
        assert_eq!(step(Holder::Free, true, false), Step::Open);

        let state = home.path().join("state");
        let (mut k, _) = crate::app::Kennel::load(state, home.path().into(), "/".into());
        let sessions: Vec<Session> = found.into_iter().map(|s| s.session).collect();
        assert_eq!(k.bring_back(&sessions).len(), 2);
        for session in &sessions {
            let index = k.with_session(&session.id).unwrap();
            let launch = k.launch(index, false).unwrap();
            let args = match session.provider {
                Provider::Claude => ["--resume", claude_id],
                _ => ["resume", codex_id],
            };
            assert_eq!(launch.args, args);
            assert_eq!(launch.cwd, project);
        }
        // A tab has them now, so they are not elsewhere any more.
        let owners = Owners {
            sessions: (k.tabs.iter())
                .filter_map(|t| t.spec.session.clone())
                .collect(),
            ..Owners::default()
        };
        assert!(look(&roots, &owners, SystemTime::now()).is_empty());
    }
}
