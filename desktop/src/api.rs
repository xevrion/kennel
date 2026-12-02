//! What scripts can read from kennel: `kennel-desktop tabs`, `waiting` and
//! `events`, the first, read-only piece of the local API plugins will use
//! (TODO.md, "Plugins and a marketplace"). The running kennel keeps a Board
//! of its tabs, which ui/api_model.rs rebuilds whenever the workspace
//! changes, and answers over the doorbell (doorbell.rs), only to its own
//! user. Nothing listens on a network port, and nothing here can change a
//! tab. With no kennel running, `tabs` reads tabs.json without writing it.

use std::io::BufRead;
use std::path::Path;
use std::process::ExitCode;
use std::sync::mpsc::{Receiver, SyncSender, TrySendError, sync_channel};
use std::sync::{Arc, Mutex, MutexGuard};

use kennel::paths::tilde;
use kennel::state::BrakeWindow;
use kennel::text::{fit, visible};
use kennel::{folders, launch, spaces, state};
use serde::{Deserialize, Serialize};

use crate::doorbell::{self, Answer};
use crate::usage;

pub const TABS: &str = "tabs";
pub const WAITING: &str = "waiting";
pub const EVENTS: &str = "events";

// Each `events` caller gets its own line of waiting events, this long. A
// caller that lets this many pile up has stopped reading and is let go.
const BACKLOG: usize = 1024;
// At most this many callers at once, each with two threads that sleep
// until something happens (doorbell.rs, send_events). One that goes is let
// go at once, so only callers still there count.
pub const MOST_LISTENERS: usize = 64;
// Characters of a tab's name in a column.
const NAME: usize = 28;

pub const USAGE: &str = "\
usage: kennel-desktop tabs [--json]
       kennel-desktop waiting [--json]
       kennel-desktop events [--json]

tabs lists every tab of the running kennel in sidebar order: its name, agent,
whether it is working, waiting on you, awake, asleep or exited, and its
folder. With no kennel running it lists the tabs in tabs.json, all asleep.

waiting lists the tabs waiting on you, longest first, and what each asks
when its transcript says.

events prints a line each time a tab opens, closes or changes, until kennel
quits or you stop it. The first line is every tab as it is now.

--json prints JSON for scripts (desktop/README.md describes the fields).
kennel answers only your own user, on its doorbell, and nothing it answers
can change a tab.";

// What a tab is doing, as the sidebar shows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    // Its agent is at work.
    Working,
    // Its agent waits on you: a permission, a question, a plan.
    Waiting,
    // Its program runs and waits for nothing, or starts as soon as undo's
    // first copy of its folder is kept.
    Awake,
    // Asleep: nothing runs, and waking it resumes the session.
    Asleep,
    // Its program ended or could not start.
    Exited,
    // From tabs.json while something other than kennel-desktop holds the
    // lock, kennel's old terminal UI, which may be running it.
    Unknown,
}

impl State {
    fn word(self) -> &'static str {
        match self {
            State::Working => "working",
            State::Waiting => "waiting",
            State::Awake => "awake",
            State::Asleep => "asleep",
            State::Exited => "exited",
            State::Unknown => "unknown",
        }
    }
}

// One tab, as scripts see it. Paths are text: a path that isn't UTF-8 is
// shown with replacement characters, as everywhere else kennel prints one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tab {
    // Names the tab while this kennel runs; a new number next start. None
    // when read from tabs.json.
    pub id: Option<u64>,
    pub name: String,
    // Where its program runs.
    pub dir: String,
    // The sidebar folder it sits in.
    pub folder: Option<String>,
    // claude, codex, shell, or the name of your own agent.
    pub agent: String,
    // The claude or codex session it resumes.
    pub session: Option<String>,
    pub state: State,
    // When it took that state, in unix seconds, as far as this kennel saw.
    pub since: Option<i64>,
    // What it waits on you for, once its transcript has said: "Run git push".
    pub asks: Option<String>,
    // It finished while you were on another tab, and you have not looked.
    pub unseen: bool,
    // Its share of the account's 5-hour window, in whole percent, once
    // kennel has worked it out.
    pub share: Option<u8>,
    // The tab's own brake, in percent of the window in brake_window.
    pub brake: Option<u8>,
    // The window that brake goes by, "five_hour" or "weekly". Missing from
    // a kennel from before weekly brakes, whose brakes are all five_hour.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub brake_window: Option<BrakeWindow>,
    // A brake stopped it, and the window has not started over since.
    pub braked: bool,
    // The tab with the keys: the one the window shows, or in a split the
    // focused pane's.
    pub active: bool,
    pub pinned: bool,
    // In a pane on screen, focused or not, and which: 0 to 3 in reading
    // order. Missing from a kennel from before split view, so read as
    // false and none.
    #[serde(default)]
    pub shown: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pane: Option<u8>,
    // The workspace it is in, by name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace: Option<String>,
}

// One line of `kennel-desktop events --json`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "lowercase")]
pub enum Event {
    // First, every tab as it is when the caller starts listening.
    Tabs { at: i64, tabs: Vec<Tab> },
    Opened { at: i64, tab: Tab },
    // Anything about the tab changed; `was` is the state it had before.
    Changed { at: i64, was: State, tab: Tab },
    // As it was last.
    Closed { at: i64, tab: Tab },
}

// What changed from one look at the tabs to the next: the closed ones
// first, then the rest in sidebar order.
pub fn changes(before: &[Tab], after: &[Tab], at: i64) -> Vec<Event> {
    let old = |id| before.iter().find(|t| t.id == id);
    let mut events: Vec<Event> = before
        .iter()
        .filter(|t| !after.iter().any(|a| a.id == t.id))
        .map(|tab| Event::Closed {
            at,
            tab: tab.clone(),
        })
        .collect();
    for tab in after {
        match old(tab.id) {
            None => events.push(Event::Opened {
                at,
                tab: tab.clone(),
            }),
            Some(was) if was != tab => events.push(Event::Changed {
                at,
                was: was.state,
                tab: tab.clone(),
            }),
            Some(_) => {}
        }
    }
    events
}

// The running kennel's tabs as last published, shared between the window
// side, which publishes, and the doorbell's thread, which answers.
#[derive(Clone, Default)]
pub struct Board(Arc<Mutex<Shown>>);

#[derive(Default)]
struct Shown {
    // None until the window side first says.
    tabs: Option<Vec<Tab>>,
    listeners: Vec<Listener>,
    next: u64,
}

struct Listener {
    // The number `listen` gave it, for `forget` and `done_sending`.
    id: u64,
    send: SyncSender<Arc<str>>,
    // Set once the caller has sent all it will: whether it is still there
    // to hear, asked without sending it anything.
    still_there: Option<Box<dyn Fn() -> bool + Send>>,
}

// One `events` caller's place on the Board: the tabs as they were, as the
// first line, and every change after it.
pub struct Listening {
    pub id: u64,
    pub first: String,
    pub heard: Receiver<Arc<str>>,
}

impl Board {
    fn lock(&self) -> MutexGuard<'_, Shown> {
        self.0.lock().unwrap_or_else(|p| p.into_inner())
    }

    // Takes the tabs as they are now and tells every listener what
    // changed. Only called when something did (ui/api_model.rs).
    pub fn publish(&self, tabs: Vec<Tab>, at: i64) {
        let mut shown = self.lock();
        let lines: Vec<Arc<str>> = match &shown.tabs {
            Some(before) => changes(before, &tabs, at)
                .iter()
                .map(|event| Arc::from(line(event)))
                .collect(),
            None => Vec::new(),
        };
        shown.tabs = Some(tabs);
        shown.listeners.retain(|listener| {
            lines
                .iter()
                .all(|line| match listener.send.try_send(line.clone()) {
                    Ok(()) => true,
                    Err(TrySendError::Full(_) | TrySendError::Disconnected(_)) => false,
                })
        });
    }

    pub fn tabs(&self) -> Option<Vec<Tab>> {
        self.lock().tabs.clone()
    }

    #[cfg(test)]
    pub fn listeners(&self) -> usize {
        self.lock().listeners.len()
    }

    // The tabs as they are, as the first line, and every change after it,
    // with nothing missed between the two. None before the window side has
    // said anything, or with too many listening already. A caller done
    // sending that has since gone would keep its place until the next
    // change, so when every place is taken those are asked first.
    pub fn listen(&self, at: i64) -> Option<Listening> {
        let mut shown = self.lock();
        let tabs = shown.tabs.clone()?;
        if shown.listeners.len() >= MOST_LISTENERS {
            shown
                .listeners
                .retain(|listener| listener.still_there.as_ref().is_none_or(|there| there()));
        }
        if shown.listeners.len() >= MOST_LISTENERS {
            return None;
        }
        let (send, heard) = sync_channel(BACKLOG);
        let id = shown.next;
        shown.next += 1;
        shown.listeners.push(Listener {
            id,
            send,
            still_there: None,
        });
        Some(Listening {
            id,
            first: line(&Event::Tabs { at, tabs }),
            heard,
        })
    }

    // Lets a caller that went go before any change would show it, which
    // also ends what `heard` gave it.
    pub fn forget(&self, id: u64) {
        self.lock().listeners.retain(|listener| listener.id != id);
    }

    // The caller `id` will send nothing more but may still be reading, as
    // after `nc -N`. Nothing then tells kennel when it goes, so `still_there`
    // is asked when its place is wanted (listen). It must answer at once:
    // the board waits on it.
    pub fn done_sending(&self, id: u64, still_there: impl Fn() -> bool + Send + 'static) {
        if let Some(listener) = self.lock().listeners.iter_mut().find(|l| l.id == id) {
            listener.still_there = Some(Box::new(still_there));
        }
    }
}

// serde_json escapes newlines inside strings, so this is one line.
fn line(event: &Event) -> String {
    let mut text = serde_json::to_string(event).unwrap_or_default();
    text.push('\n');
    text
}

// tabs.json as it is, for when no kennel-desktop is running: nothing runs,
// so every tab is asleep, unless `state` says otherwise.
pub fn from_file(dir: &Path, state: State) -> Vec<Tab> {
    let saved = state::peek(dir);
    let spaces = match saved.workspaces.is_empty() {
        true => vec![spaces::Space::main()],
        false => saved.workspaces.clone(),
    };
    let current = spaces::index_of(&spaces, saved.workspace.as_deref());
    let place = |index: usize| {
        spaces::on_screen(&spaces, current, saved.active, &saved.tabs, index)
            .then(|| spaces::pane_of(&spaces, current, saved.active, &saved.tabs, index))
            .flatten()
    };
    saved
        .tabs
        .iter()
        .enumerate()
        .map(|(index, spec)| Tab {
            shown: place(index).is_some(),
            pane: place(index).map(|p| p as u8),
            workspace: Some(spaces[spaces::space_of(&spaces, spec)].name.clone()),
            id: None,
            name: spec
                .name
                .clone()
                .unwrap_or_else(|| kennel::paths::folder_name(&spec.cwd)),
            dir: spec.cwd.to_string_lossy().into_owned(),
            folder: folder_name(&saved.folders, spec.folder.as_deref()),
            agent: spec.label().to_string(),
            session: spec.session.clone(),
            state,
            since: None,
            asks: None,
            unseen: false,
            share: None,
            brake: spec.brake.map(|b| b.at),
            brake_window: spec.brake.map(|b| b.window),
            braked: false,
            active: index == saved.active,
            pinned: spec.pinned,
        })
        .collect()
}

pub fn folder_name(folders: &[folders::Folder], id: Option<&str>) -> Option<String> {
    let id = id?;
    folders.iter().find(|f| f.id == id).map(|f| f.name.clone())
}

// Those waiting on you, the longest first.
pub fn waiting(tabs: Vec<Tab>) -> Vec<Tab> {
    let mut waiting: Vec<Tab> = tabs
        .into_iter()
        .filter(|t| t.state == State::Waiting)
        .collect();
    // A stable sort, so ties keep the sidebar's order.
    waiting.sort_by_key(|t| t.since.unwrap_or(i64::MAX));
    waiting
}

#[derive(Debug, PartialEq)]
struct Ask {
    what: &'static str,
    json: bool,
}

fn parse(
    what: &'static str,
    args: impl IntoIterator<Item = String>,
) -> Result<Option<Ask>, String> {
    let mut json = false;
    for arg in args {
        match arg.as_str() {
            "-h" | "--help" => return Ok(None),
            "--json" => json = true,
            _ => return Err(format!("{what} takes --json and nothing else, not {arg}")),
        }
    }
    Ok(Some(Ask { what, json }))
}

// `kennel-desktop tabs`, `waiting` or `events`.
pub fn main(what: &'static str, args: impl IntoIterator<Item = String>) -> ExitCode {
    let ask = match parse(what, args) {
        Ok(Some(ask)) => ask,
        Ok(None) => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        Err(err) => {
            eprintln!("kennel-desktop: {err}\n\n{USAGE}");
            return ExitCode::FAILURE;
        }
    };
    let dir = state::dir();
    if ask.what == EVENTS {
        return events(&dir, ask.json);
    }
    let tabs = match doorbell::tabs(&dir) {
        Ok(tabs) => tabs,
        Err(Answer::Nobody) => match not_answering(&dir) {
            Ok(state) => from_file(&dir, state),
            Err(code) => return code,
        },
        Err(answer) => return refused(answer),
    };
    let home = launch::home();
    let now = usage::now();
    let out = match (ask.what == WAITING, ask.json) {
        (false, true) => serde_json::to_string_pretty(&tabs).unwrap_or_default(),
        (true, true) => serde_json::to_string_pretty(&waiting(tabs)).unwrap_or_default(),
        (false, false) => table(&tabs, &home, now),
        (true, false) => waiting_list(&waiting(tabs), now),
    };
    if !out.is_empty() {
        println!("{out}");
    }
    ExitCode::SUCCESS
}

// Nothing answered the doorbell: no kennel, which leaves tabs.json to read,
// or kennel's old terminal UI, which runs tabs this can't see. Only a lock
// file that is there is tried, so a folder kennel never used stays as it is.
fn not_answering(dir: &Path) -> Result<State, ExitCode> {
    if !dir.join("lock").exists() {
        return Ok(State::Asleep);
    }
    match state::held(dir) {
        Ok(false) => Ok(State::Asleep),
        Ok(true) => Ok(State::Unknown),
        Err(err) => {
            eprintln!("kennel-desktop: couldn't lock {}: {err}", dir.display());
            Err(ExitCode::FAILURE)
        }
    }
}

fn refused(answer: Answer) -> ExitCode {
    match answer {
        // Only a kennel-desktop from before these commands refuses them.
        Answer::Refused(why) if why == doorbell::UNKNOWN => eprintln!(
            "kennel-desktop: the running kennel is older than this command; \
             quit it and start it again to use it"
        ),
        Answer::Refused(why) => eprintln!("kennel-desktop: the running kennel said: {why}"),
        Answer::Nobody => eprintln!(
            "kennel-desktop: kennel is not running, or it is kennel's old terminal UI, \
             which does not answer"
        ),
        Answer::Silent | Answer::Done | Answer::AsksYou | Answer::Quit(_) => {
            eprintln!("kennel-desktop: kennel did not answer in time")
        }
    }
    ExitCode::FAILURE
}

// Prints each event as it comes, until kennel quits or the reader goes.
fn events(dir: &Path, json: bool) -> ExitCode {
    let heard = match doorbell::events(dir) {
        Ok(heard) => heard,
        Err(answer) => return refused(answer),
    };
    let home = launch::home();
    for line in heard.lines() {
        let Ok(line) = line else {
            break;
        };
        let shown = if json {
            Some(line)
        } else {
            serde_json::from_str::<Event>(&line)
                .ok()
                .map(|event| event_text(&event, &home))
        };
        if let Some(shown) = shown {
            // A pipe the reader closed ends it.
            if !print(&shown) {
                break;
            }
        }
    }
    ExitCode::SUCCESS
}

fn print(line: &str) -> bool {
    use std::io::Write;
    let mut out = std::io::stdout().lock();
    writeln!(out, "{line}").and_then(|_| out.flush()).is_ok()
}

fn pad(text: &str, width: usize) -> String {
    let fitted = fit(text, width);
    let short = width.saturating_sub(fitted.chars().count());
    format!("{fitted}{}", " ".repeat(short))
}

// The state with how long it has held, once that is a minute or more:
// "waiting 4m", short like the ends of the sidebar's rows, for the table's
// column.
fn state_for(tab: &Tab, now: i64) -> String {
    match (tab.state, tab.since) {
        (State::Working | State::Waiting, Some(since)) if now - since >= 60 => {
            let held = std::time::Duration::from_secs(u64::try_from(now - since).unwrap_or(0));
            format!("{} {}", tab.state.word(), crate::attention::ago(held))
        }
        _ => tab.state.word().to_string(),
    }
}

// The tab with its text made safe to print. Names, folders and questions
// come from session titles, paths and transcripts, which can hold escapes
// that set the clipboard or the window title, so they show the way `log`
// shows them. A line break becomes a space, so a tab stays one line.
fn readable(tab: &Tab) -> Tab {
    let line = |text: &str| visible(&text.replace(['\n', '\t'], " ")).into_owned();
    Tab {
        name: line(&tab.name),
        agent: line(&tab.agent),
        dir: line(&tab.dir),
        asks: tab.asks.as_deref().map(line),
        ..tab.clone()
    }
}

// A line per tab: name, agent, state, folder, and what it asks.
fn table(tabs: &[Tab], home: &Path, now: i64) -> String {
    if tabs.is_empty() {
        return "no tabs".into();
    }
    let tabs: Vec<Tab> = tabs.iter().map(readable).collect();
    let agent = tabs
        .iter()
        .map(|t| t.agent.chars().count())
        .max()
        .unwrap_or(0);
    let states: Vec<String> = tabs.iter().map(|t| state_for(t, now)).collect();
    let state = states.iter().map(|s| s.chars().count()).max().unwrap_or(0);
    let name = tabs
        .iter()
        .map(|t| t.name.chars().count())
        .max()
        .unwrap_or(0)
        .min(NAME);
    tabs.iter()
        .zip(&states)
        .map(|(tab, shown)| {
            let mut line = format!(
                "{}  {}  {}  {}",
                pad(&tab.name, name),
                pad(&tab.agent, agent),
                pad(shown, state),
                tilde(Path::new(&tab.dir), home)
            );
            if let Some(asks) = &tab.asks {
                line.push_str(&format!("  {asks}"));
            }
            line.trim_end().to_string()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn waiting_list(tabs: &[Tab], now: i64) -> String {
    if tabs.is_empty() {
        return "nothing is waiting on you".into();
    }
    tabs.iter()
        .map(readable)
        .map(|tab| {
            let how_long = tab
                .since
                .map(|since| format!(" for {}", usage::how_long(now - since)))
                .unwrap_or_default();
            let asks = tab.asks.as_deref().unwrap_or("waits on you");
            format!("{} ({}){how_long}: {asks}", tab.name, tab.agent)
        })
        .collect::<Vec<_>>()
        .join("\n")
}

// One event as a line for a person: "api (claude) waiting: Run git push".
fn event_text(event: &Event, home: &Path) -> String {
    let who = |tab: &Tab| format!("{} ({})", tab.name, tab.agent);
    match event {
        Event::Tabs { tabs, at } => match tabs.len() {
            0 => "no tabs yet".into(),
            _ => table(tabs, home, *at),
        },
        Event::Opened { tab, .. } => {
            let tab = readable(tab);
            format!(
                "{} opened in {}",
                who(&tab),
                tilde(Path::new(&tab.dir), home)
            )
        }
        Event::Closed { tab, .. } => format!("{} closed", who(&readable(tab))),
        Event::Changed { was, tab, .. } if *was == tab.state => {
            format!("{} {}", who(&readable(tab)), tab.state.word())
        }
        Event::Changed { was, tab, .. } => {
            let tab = readable(tab);
            let mut text = format!("{} {}, was {}", who(&tab), tab.state.word(), was.word());
            if let Some(asks) = &tab.asks {
                text.push_str(&format!(": {asks}"));
            }
            text
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use super::*;

    pub fn tab(id: u64, name: &str, state: State) -> Tab {
        Tab {
            id: Some(id),
            name: name.into(),
            dir: format!("/home/me/{name}"),
            folder: None,
            agent: "claude".into(),
            session: None,
            state,
            since: Some(1_000),
            asks: None,
            unseen: false,
            share: None,
            brake: None,
            brake_window: None,
            braked: false,
            active: false,
            pinned: false,
            shown: false,
            pane: None,
            workspace: None,
        }
    }

    #[test]
    fn changes_say_what_opened_changed_and_closed() {
        let before = vec![
            tab(1, "api", State::Working),
            tab(2, "docs", State::Awake),
            tab(3, "web", State::Asleep),
        ];
        let mut asks = tab(1, "api", State::Waiting);
        asks.asks = Some("Run git push".into());
        let after = vec![
            asks.clone(),
            tab(2, "docs", State::Awake),
            tab(4, "new", State::Awake),
        ];
        let events = changes(&before, &after, 7);
        assert_eq!(
            events,
            [
                Event::Closed {
                    at: 7,
                    tab: tab(3, "web", State::Asleep)
                },
                Event::Changed {
                    at: 7,
                    was: State::Working,
                    tab: asks
                },
                Event::Opened {
                    at: 7,
                    tab: tab(4, "new", State::Awake)
                },
            ]
        );
        assert!(changes(&after, &after, 8).is_empty());
    }

    #[test]
    fn events_are_one_line_of_json_each_with_their_kind_first() {
        let mut odd = tab(1, "two\nlines", State::Waiting);
        odd.asks = Some("Asks: \"which one?\"".into());
        let text = line(&Event::Changed {
            at: 5,
            was: State::Working,
            tab: odd.clone(),
        });
        assert_eq!(text.matches('\n').count(), 1);
        assert!(text.starts_with(r#"{"event":"changed","at":5,"was":"working","tab":{"#));
        let back: Event = serde_json::from_str(&text).unwrap();
        assert_eq!(
            back,
            Event::Changed {
                at: 5,
                was: State::Working,
                tab: odd
            }
        );
    }

    #[test]
    fn a_listener_hears_the_tabs_first_then_every_change() {
        let board = Board::default();
        assert!(
            board.listen(1).is_none(),
            "nothing to say before the first look"
        );
        board.publish(vec![tab(1, "api", State::Working)], 1);
        let Listening { first, heard, .. } = board.listen(2).unwrap();
        let first: Event = serde_json::from_str(&first).unwrap();
        assert_eq!(
            first,
            Event::Tabs {
                at: 2,
                tabs: vec![tab(1, "api", State::Working)]
            }
        );
        board.publish(vec![tab(1, "api", State::Awake)], 3);
        let changed: Event = serde_json::from_str(&heard.try_recv().unwrap()).unwrap();
        assert!(matches!(
            changed,
            Event::Changed {
                was: State::Working,
                ..
            }
        ));
        assert!(heard.try_recv().is_err());
        assert_eq!(board.tabs().unwrap()[0].state, State::Awake);
    }

    #[test]
    fn a_listener_that_stops_reading_is_let_go() {
        let board = Board::default();
        board.publish(Vec::new(), 0);
        let heard = board.listen(0).unwrap().heard;
        for at in 0..=BACKLOG as i64 {
            let state = if at % 2 == 0 {
                State::Awake
            } else {
                State::Working
            };
            board.publish(vec![tab(1, "api", state)], at);
        }
        assert_eq!(board.lock().listeners.len(), 0);
        drop(heard);
        // One that went away is let go at the next change.
        let gone = board.listen(0).unwrap().heard;
        drop(gone);
        board.publish(Vec::new(), 1);
        assert_eq!(board.lock().listeners.len(), 0);
    }

    #[test]
    fn too_many_listeners_are_turned_away() {
        let board = Board::default();
        board.publish(Vec::new(), 0);
        let kept: Vec<_> = (0..MOST_LISTENERS)
            .map(|_| board.listen(0).unwrap())
            .collect();
        assert!(board.listen(0).is_none());
        drop(kept);
    }

    #[test]
    fn a_forgotten_listener_frees_its_place_and_hears_no_more() {
        let board = Board::default();
        board.publish(Vec::new(), 0);
        let kept: Vec<_> = (0..MOST_LISTENERS)
            .map(|_| board.listen(0).unwrap())
            .collect();
        board.forget(kept[3].id);
        assert!(kept[3].heard.recv().is_err(), "its line of events ended");
        assert_eq!(board.listeners(), MOST_LISTENERS - 1);
        assert!(board.listen(0).is_some(), "its place is free again");
        assert_eq!(
            kept[4].heard.try_recv(),
            Err(std::sync::mpsc::TryRecvError::Empty),
            "the others stay"
        );
    }

    #[test]
    fn without_kennel_the_tabs_come_from_tabs_json_asleep() {
        let tmp = tempfile::tempdir().unwrap();
        let text = r#"{"version":1,"active":1,"folders":[{"id":"f1","name":"work"}],
            "tabs":[
              {"cwd":"/home/me/api","provider":"claude","session":"2f0c9a4e-1b2d-4c3e-8f90-a1b2c3d4e5f6","folder":"f1","brake":30},
              {"name":"notes","cwd":"/home/me/notes","provider":"shell","session":null,"pinned":true}
            ]}"#;
        fs::write(tmp.path().join("tabs.json"), text).unwrap();
        let before = fs::read(tmp.path().join("tabs.json")).unwrap();
        let tabs = from_file(tmp.path(), State::Asleep);
        let names: Vec<&str> = tabs.iter().map(|t| t.name.as_str()).collect();
        assert!(names.contains(&"api") && names.contains(&"notes"));
        let api = tabs.iter().find(|t| t.name == "api").unwrap();
        assert_eq!(api.folder.as_deref(), Some("work"));
        assert_eq!(api.agent, "claude");
        assert_eq!(api.brake, Some(30));
        assert_eq!(api.id, None);
        assert!(tabs.iter().all(|t| t.state == State::Asleep));
        assert_eq!(tabs.iter().filter(|t| t.active).count(), 1);
        // Only read: the file is as it was, and nothing else was written.
        assert_eq!(fs::read(tmp.path().join("tabs.json")).unwrap(), before);
        assert_eq!(fs::read_dir(tmp.path()).unwrap().count(), 1);
        assert!(from_file(&PathBuf::from("/nonexistent/kennel"), State::Asleep).is_empty());
    }

    #[test]
    fn a_broken_tabs_json_is_left_where_it_is() {
        let tmp = tempfile::tempdir().unwrap();
        fs::write(tmp.path().join("tabs.json"), "{not json").unwrap();
        assert!(from_file(tmp.path(), State::Asleep).is_empty());
        assert_eq!(
            fs::read_to_string(tmp.path().join("tabs.json")).unwrap(),
            "{not json"
        );
        assert_eq!(fs::read_dir(tmp.path()).unwrap().count(), 1);
    }

    #[test]
    fn waiting_lists_the_longest_waiting_first() {
        let mut later = tab(1, "api", State::Waiting);
        later.since = Some(500);
        let mut sooner = tab(2, "docs", State::Waiting);
        sooner.since = Some(100);
        let tabs = vec![later, tab(3, "web", State::Working), sooner];
        let names: Vec<String> = waiting(tabs).into_iter().map(|t| t.name).collect();
        assert_eq!(names, ["docs", "api"]);
    }

    #[test]
    fn the_text_forms_read_plainly() {
        let home = PathBuf::from("/home/me");
        let mut api = tab(1, "api", State::Waiting);
        api.asks = Some("Run git push".into());
        let tabs = vec![api.clone(), tab(2, "documentation", State::Asleep)];
        assert_eq!(
            table(&tabs, &home, 1_000 + 240),
            crate::shown(
                "api            claude  waiting 4m  ~/api  Run git push\n\
                 documentation  claude  asleep      ~/documentation"
            )
        );
        // Under a minute it says no time at all.
        assert!(
            table(&tabs, &home, 1_030)
                .starts_with(&crate::shown("api            claude  waiting  ~/api"))
        );
        assert_eq!(table(&[], &home, 0), "no tabs");
        assert_eq!(
            waiting_list(&[api.clone()], 1_000 + 240),
            "api (claude) for 4 minutes: Run git push"
        );
        assert_eq!(waiting_list(&[], 0), "nothing is waiting on you");
        let event = Event::Changed {
            at: 0,
            was: State::Working,
            tab: api,
        };
        assert_eq!(
            event_text(&event, &home),
            "api (claude) waiting, was working: Run git push"
        );
    }

    #[test]
    fn the_text_forms_send_no_escapes_to_the_terminal() {
        let home = PathBuf::from("/home/me");
        let mut tab = tab(1, "api", State::Waiting);
        tab.name = "api\x1b]0;owned\x07".into();
        tab.agent = "claude\u{9b}2J".into();
        tab.dir = "/home/me/a\x1b[2Jb".into();
        tab.asks = Some("Run printf \x1b]52;c;aGk=\x07\nforged row".into());
        let opened = Event::Opened {
            at: 0,
            tab: tab.clone(),
        };
        let changed = Event::Changed {
            at: 0,
            was: State::Working,
            tab: tab.clone(),
        };
        let one = std::slice::from_ref(&tab);
        let shown = [
            table(one, &home, 1_000),
            waiting_list(one, 1_000),
            event_text(&opened, &home),
            event_text(&changed, &home),
        ];
        for text in shown {
            assert!(!text.chars().any(char::is_control), "{text:?}");
            assert!(text.contains("api^[]0;owned^G"), "{text:?}");
        }
        assert!(table(one, &home, 1_000).contains(&crate::shown(
            "~/a^[[2Jb  Run printf ^[]52;c;aGk=^G forged row"
        )));
    }

    #[test]
    fn only_json_is_taken() {
        let words = |line: &str| {
            line.split_whitespace()
                .map(String::from)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            parse(TABS, words("--json")),
            Ok(Some(Ask {
                what: TABS,
                json: true
            }))
        );
        assert!(!parse(WAITING, words("")).unwrap().unwrap().json);
        assert_eq!(parse(EVENTS, words("-h")), Ok(None));
        assert!(parse(TABS, words("--all")).is_err());
    }
}
