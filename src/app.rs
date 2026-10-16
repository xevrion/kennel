use std::path::{Path, PathBuf};
use std::sync::mpsc::SyncSender;
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use ratatui::layout::Rect;

use crate::launch;
use crate::provider::Provider;
use crate::sessions::{self, Session};
use crate::state::{self, State, TabSpec};
use crate::tab::{Discovery, Proc, Status, Tab};
use crate::term::{self, Activity, Colors};
use crate::theme;

const SIDEBAR_MIN: u16 = 26;
const SIDEBAR_MAX: u16 = 36;
pub const MIN_COLS: u16 = 40;
pub const MIN_ROWS: u16 = 10;
// Below this width the sidebar hides itself unless alt+s forces it back.
const AUTO_SIDEBAR_COLS: u16 = 70;
const FRAME: Duration = Duration::from_millis(16);
const SPIN: Duration = Duration::from_millis(80);
const TOAST: Duration = Duration::from_secs(4);
// Claude rewrites its session title as the conversation goes.
const TITLE_EVERY: Duration = Duration::from_secs(15);
const DISCOVER_EVERY: Duration = Duration::from_secs(2);
const DISCOVER_FOR: Duration = Duration::from_secs(30);
pub const LIVE: Duration = Duration::from_secs(120);

pub enum Event {
    Input(crossterm::event::Event),
    Output(u64, Vec<u8>),
    Exited(u64, u32),
    Sessions(Vec<Session>),
}

#[derive(Default)]
pub struct Input {
    pub text: String,
    pub cursor: usize,
}

impl Input {
    pub fn new(text: &str) -> Input {
        Input {
            text: text.to_string(),
            cursor: text.chars().count(),
        }
    }

    fn byte(&self, char_index: usize) -> usize {
        self.text
            .char_indices()
            .nth(char_index)
            .map_or(self.text.len(), |(i, _)| i)
    }

    pub fn insert(&mut self, s: &str) {
        let at = self.byte(self.cursor);
        let clean: String = s.chars().filter(|c| !c.is_control()).collect();
        self.text.insert_str(at, &clean);
        self.cursor += clean.chars().count();
    }

    pub fn backspace(&mut self) {
        if self.cursor > 0 {
            self.cursor -= 1;
            let at = self.byte(self.cursor);
            self.text.remove(at);
        }
    }

    pub fn delete(&mut self) {
        if self.cursor < self.text.chars().count() {
            let at = self.byte(self.cursor);
            self.text.remove(at);
        }
    }

    pub fn delete_word(&mut self) {
        let chars: Vec<char> = self.text.chars().collect();
        let mut start = self.cursor;
        while start > 0 && chars[start - 1] == ' ' {
            start -= 1;
        }
        while start > 0 && chars[start - 1] != ' ' && chars[start - 1] != '/' {
            start -= 1;
        }
        if start == self.cursor && start > 0 {
            start -= 1;
        }
        let (from, to) = (self.byte(start), self.byte(self.cursor));
        self.text.replace_range(from..to, "");
        self.cursor = start;
    }

    pub fn left(&mut self) {
        self.cursor = self.cursor.saturating_sub(1);
    }

    pub fn right(&mut self) {
        self.cursor = (self.cursor + 1).min(self.text.chars().count());
    }

    pub fn home(&mut self) {
        self.cursor = 0;
    }

    pub fn end(&mut self) {
        self.cursor = self.text.chars().count();
    }

    pub fn clear(&mut self) {
        self.text.clear();
        self.cursor = 0;
    }
}

pub struct NewTab {
    pub input: Input,
    pub provider: Provider,
    pub error: Option<String>,
    pub matches: Vec<String>,
}

#[derive(Default)]
pub struct Picker {
    pub query: Input,
    pub selected: usize,
    // Indexes into App::sessions, recomputed only when the query or the list changes.
    pub matches: Vec<usize>,
}

pub enum Confirm {
    Close(u64),
    Quit,
    OpenLive(Session),
}

pub enum Mode {
    Normal,
    Rename(Input),
    NewTab(NewTab),
    Picker(Picker),
    Confirm(Confirm),
    Help,
}

pub struct Toast {
    pub text: String,
    pub error: bool,
    until: Instant,
}

pub struct App {
    pub tabs: Vec<Tab>,
    pub active: usize,
    pub mode: Mode,
    pub home: PathBuf,
    pub default_dir: PathBuf,
    pub colors: Colors,
    pub toast: Option<Toast>,
    pub sessions: Option<Vec<Session>>,
    pub scanning: bool,
    pub size: (u16, u16),
    pub quit: bool,
    sidebar: Option<bool>,
    state_dir: PathBuf,
    events: SyncSender<Event>,
    next_id: u64,
    next_run: u64,
    epoch: Instant,
    dirty: bool,
    drawn: Instant,
}

impl App {
    pub fn new(
        state_dir: PathBuf,
        home: PathBuf,
        default_dir: PathBuf,
        colors: Colors,
        size: (u16, u16),
        events: SyncSender<Event>,
    ) -> App {
        let (saved, warning) = state::load(&state_dir);
        let mut app = App {
            tabs: Vec::new(),
            active: saved.active,
            mode: Mode::Normal,
            home,
            default_dir,
            colors,
            toast: None,
            sessions: None,
            scanning: false,
            size,
            quit: false,
            sidebar: None,
            state_dir,
            events,
            next_id: 1,
            next_run: 1,
            epoch: Instant::now(),
            dirty: true,
            drawn: Instant::now(),
        };
        let now = Instant::now();
        for spec in saved.tabs {
            let id = app.alloc_id();
            let mut tab = Tab::new(id, spec);
            // Sleeping tabs still show their session's title, read once.
            tab.title_due = Some(now);
            app.tabs.push(tab);
        }
        if let Some(warning) = warning {
            app.error(warning);
        }
        if !app.tabs.is_empty() {
            app.wake(app.active);
        }
        app
    }

    fn alloc_id(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id
    }

    pub fn tab(&self) -> Option<&Tab> {
        self.tabs.get(self.active)
    }

    pub fn tab_mut(&mut self) -> Option<&mut Tab> {
        self.tabs.get_mut(self.active)
    }

    pub fn touch(&mut self) {
        self.dirty = true;
    }

    pub fn spin_frame(&self) -> usize {
        (self.epoch.elapsed().as_millis() / SPIN.as_millis()) as usize
    }

    pub fn sidebar_visible(&self) -> bool {
        self.sidebar.unwrap_or(self.size.0 >= AUTO_SIDEBAR_COLS)
    }

    pub fn toggle_sidebar(&mut self) {
        self.sidebar = Some(!self.sidebar_visible());
        self.relayout();
    }

    pub fn too_small(&self) -> bool {
        self.size.0 < MIN_COLS || self.size.1 < MIN_ROWS
    }

    // Wide windows get a wider sidebar, so session titles stop cutting off at a
    // few words while the pane still keeps six sevenths of the width.
    pub fn sidebar_width(&self) -> u16 {
        (self.size.0 / 7).clamp(SIDEBAR_MIN, SIDEBAR_MAX)
    }

    pub fn pane(&self) -> Rect {
        let (w, h) = self.size;
        let side = self.sidebar_width();
        // One blank column after the separator keeps prompts off the line.
        if self.sidebar_visible() && w > side + 2 {
            Rect::new(side + 2, 0, w - side - 2, h)
        } else {
            Rect::new(0, 0, w, h)
        }
    }

    pub fn resize(&mut self, cols: u16, rows: u16) {
        self.size = (cols, rows);
        self.relayout();
    }

    fn relayout(&mut self) {
        let pane = self.pane();
        for tab in &mut self.tabs {
            if let Some(proc) = tab.proc_mut() {
                proc.resize(pane.width, pane.height);
            }
        }
        self.touch();
    }

    pub fn info(&mut self, text: impl Into<String>) {
        self.toast(text.into(), false);
    }

    pub fn error(&mut self, text: impl Into<String>) {
        self.toast(text.into(), true);
    }

    fn toast(&mut self, text: String, error: bool) {
        self.toast = Some(Toast {
            text,
            error,
            until: Instant::now() + TOAST,
        });
        self.touch();
    }

    pub fn save(&mut self) {
        let state = State {
            active: self.active,
            tabs: self.tabs.iter().map(|t| t.spec.clone()).collect(),
        };
        if let Err(err) = state::save(&self.state_dir, &state) {
            self.error(format!("could not save tabs: {err}"));
        }
    }

    pub fn focus(&mut self, index: usize) {
        if index >= self.tabs.len() || index == self.active {
            return;
        }
        self.send_focus(false);
        self.active = index;
        self.tabs[index].unseen = false;
        self.send_focus(true);
        self.save();
        self.touch();
    }

    pub fn type_ahead(&self, bytes: Vec<u8>) {
        if let Some(proc) = self.tab().and_then(Tab::proc) {
            proc.send(bytes);
        }
    }

    pub fn window_title(&self) -> String {
        match self.tab() {
            Some(tab) => format!("kennel · {}", tab.name()),
            None => "kennel".into(),
        }
    }

    pub fn send_focus(&self, gained: bool) {
        if let Some(proc) = self.tab().and_then(Tab::proc)
            && proc.screen.modes().focus
        {
            proc.send(if gained {
                b"\x1b[I".to_vec()
            } else {
                b"\x1b[O".to_vec()
            });
        }
    }

    pub fn cycle(&mut self, step: isize) {
        let n = self.tabs.len() as isize;
        if n > 1 {
            self.focus((self.active as isize + step).rem_euclid(n) as usize);
        }
    }

    pub fn move_tab(&mut self, step: isize) {
        let to = self.active as isize + step;
        if to < 0 || to >= self.tabs.len() as isize {
            return;
        }
        self.tabs.swap(self.active, to as usize);
        self.active = to as usize;
        self.save();
        self.touch();
    }

    pub fn create(&mut self, cwd: PathBuf, provider: Provider) {
        let spec = TabSpec {
            name: None,
            cwd,
            provider,
            session: None,
        };
        let index = self.insert(spec, None);
        self.start(index, true);
    }

    pub fn open(&mut self, session: &Session) {
        if let Some(i) = self
            .tabs
            .iter()
            .position(|t| t.spec.session.as_deref() == Some(session.id.as_str()))
        {
            self.focus(i);
            return;
        }
        let spec = TabSpec {
            name: None,
            cwd: session.cwd.clone(),
            provider: session.provider,
            session: Some(session.id.clone()),
        };
        let index = self.insert(spec, Some(session.title.clone()));
        self.start(index, false);
    }

    fn insert(&mut self, spec: TabSpec, title: Option<String>) -> usize {
        let id = self.alloc_id();
        let mut tab = Tab::new(id, spec);
        tab.title = title;
        let index = if self.tabs.is_empty() {
            0
        } else {
            self.active + 1
        };
        self.tabs.insert(index, tab);
        self.send_focus(false);
        self.active = index;
        index
    }

    pub fn wake(&mut self, index: usize) {
        self.start(index, false);
    }

    fn start(&mut self, index: usize, fresh: bool) {
        let pane = self.pane();
        let run = self.next_run;
        self.next_run += 1;
        let home = self.home.clone();
        let events = self.events.clone();
        let Some(tab) = self.tabs.get_mut(index) else {
            return;
        };
        if tab.running() {
            return;
        }
        let cwd = tab.spec.cwd.clone();
        if !cwd.is_dir() {
            let shown = tilde(&cwd, &home);
            tab.status = Status::Failed(format!(
                "folder not found: {shown}. close this tab with alt+w."
            ));
            self.save();
            self.touch();
            return;
        }
        let (launch, session) = if fresh {
            launch::start(tab.spec.provider, &cwd)
        } else {
            launch::resume(tab.spec.provider, &cwd, tab.spec.session.as_deref(), &home)
        };
        tab.spec.session = session;
        match Proc::spawn(&launch, run, (pane.width, pane.height), events) {
            Ok(proc) => {
                tab.status = Status::Running(Box::new(proc));
                let now = Instant::now();
                tab.title_due = Some(now);
                if tab.spec.provider == Provider::Codex && tab.spec.session.is_none() {
                    tab.discovery = Some(Discovery {
                        since: SystemTime::now(),
                        until: now + DISCOVER_FOR,
                        next: now + DISCOVER_EVERY,
                    });
                }
            }
            Err(err) => tab.status = Status::Failed(err),
        }
        self.save();
        self.touch();
    }

    pub fn sleep(&mut self) {
        if let Some(tab) = self.tab_mut()
            && tab.running()
        {
            tab.stop();
            self.touch();
        }
    }

    pub fn close(&mut self, id: u64) {
        let Some(index) = self.tabs.iter().position(|t| t.id == id) else {
            return;
        };
        let mut tab = self.tabs.remove(index);
        tab.stop();
        let reopen = if tab.spec.session.is_some() {
            ". alt+g opens it again"
        } else {
            ""
        };
        self.info(format!("closed {}{reopen}", theme::fit(&tab.name(), 20)));
        if self.active > index || self.active >= self.tabs.len() {
            self.active = self.active.saturating_sub(1);
        }
        self.send_focus(true);
        self.save();
        self.touch();
    }

    pub fn rename(&mut self, text: &str) {
        let Some(tab) = self.tab_mut() else {
            return;
        };
        let text = text.trim();
        let unchanged = tab.spec.name.is_none() && text == tab.name();
        if !unchanged {
            tab.spec.name = (!text.is_empty()).then(|| text.to_string());
        }
        self.save();
        self.touch();
    }

    pub fn running_count(&self) -> usize {
        self.tabs.iter().filter(|t| t.running()).count()
    }

    pub fn stop_all(&mut self) {
        for tab in &mut self.tabs {
            tab.stop();
        }
    }

    pub fn scan(&mut self) {
        if self.scanning {
            return;
        }
        self.scanning = true;
        let home = self.home.clone();
        let events = self.events.clone();
        thread::spawn(move || {
            let _ = events.send(Event::Sessions(sessions::scan(&home)));
        });
    }

    pub fn output(&mut self, run: u64, bytes: &[u8]) {
        let colors = self.colors;
        let active = self.active;
        let Some((index, tab)) = self
            .tabs
            .iter_mut()
            .enumerate()
            .find(|(_, t)| t.proc().is_some_and(|p| p.run == run))
        else {
            return;
        };
        if let Some(activity) = term::activity(bytes) {
            // An agent that finishes while you look at another tab leaves it
            // marked, like an unread message, until you switch to it.
            if tab.activity == Activity::Working && activity == Activity::Idle && index != active {
                tab.unseen = true;
            }
            tab.activity = activity;
        }
        if let Some(proc) = tab.proc_mut() {
            let reply = proc.screen.feed(bytes, &colors);
            proc.send(reply);
            proc.started = true;
        }
        self.touch();
    }

    pub fn exited(&mut self, run: u64, code: u32) {
        if let Some(tab) = self
            .tabs
            .iter_mut()
            .find(|t| t.proc().is_some_and(|p| p.run == run))
        {
            let last = tab
                .proc()
                .map(|p| p.screen.last_lines(3))
                .unwrap_or_default();
            tab.stop();
            tab.status = Status::Exited(code, last);
            self.touch();
        }
    }

    pub fn sessions_loaded(&mut self, list: Vec<Session>) {
        self.scanning = false;
        self.sessions = Some(list);
        if let Mode::Picker(mut picker) = std::mem::replace(&mut self.mode, Mode::Normal) {
            self.refilter(&mut picker, true);
            self.mode = Mode::Picker(picker);
        }
        self.touch();
    }

    pub fn tick(&mut self, now: Instant) {
        if self.toast.as_ref().is_some_and(|t| t.until <= now) {
            self.toast = None;
            self.touch();
        }
        let home = &self.home;
        let discovering = self
            .tabs
            .iter()
            .any(|t| t.discovery.as_ref().is_some_and(|d| d.next <= now));
        let mut taken: Vec<String> = if discovering {
            self.tabs
                .iter()
                .filter_map(|t| t.spec.session.clone())
                .collect()
        } else {
            Vec::new()
        };
        let mut learned = false;
        for tab in &mut self.tabs {
            if let Some(proc) = tab.proc_mut()
                && proc.screen.sync_deadline().is_some_and(|at| at <= now)
            {
                proc.screen.flush();
                self.dirty = true;
            }
            if tab.title_due.is_some_and(|at| at <= now) {
                let live = tab.running() && tab.spec.provider == Provider::Claude;
                tab.title_due = live.then(|| now + TITLE_EVERY);
                // /clear moves a running claude to a new session id; follow it so
                // the tab resumes, titles and de-duplicates the current one.
                if live
                    && let Some(id) = &tab.spec.session
                    && let latest = launch::claude_latest(home, id)
                    && &latest != id
                {
                    tab.spec.session = Some(latest);
                    learned = true;
                }
                if let Some(id) = &tab.spec.session
                    && let Some(title) = sessions::title(home, tab.spec.provider, id)
                    && tab.title.as_ref() != Some(&title)
                {
                    tab.title = Some(title);
                    self.dirty = true;
                }
            }
            if let Some(d) = &mut tab.discovery
                && d.next <= now
            {
                if let Some(id) = launch::discover_codex(home, &tab.spec.cwd, d.since, &taken) {
                    taken.push(id.clone());
                    tab.spec.session = Some(id);
                    tab.discovery = None;
                    tab.title_due = Some(now);
                    learned = true;
                } else if now >= d.until {
                    tab.discovery = None;
                } else {
                    d.next = now + DISCOVER_EVERY;
                }
            }
        }
        if learned {
            self.save();
        }
        if self.animating() {
            self.dirty = true;
        }
    }

    fn animating(&self) -> bool {
        self.tabs.iter().any(|t| {
            t.proc()
                .is_some_and(|p| !p.started || t.activity == Activity::Working)
        }) || (self.scanning && matches!(self.mode, Mode::Picker(_)))
    }

    pub fn deadline(&self) -> Option<Instant> {
        let mut at: Option<Instant> = None;
        let mut take = |t: Option<Instant>| {
            if let Some(t) = t {
                at = Some(at.map_or(t, |a| a.min(t)));
            }
        };
        take(self.toast.as_ref().map(|t| t.until));
        for tab in &self.tabs {
            take(tab.title_due);
            take(tab.discovery.as_ref().map(|d| d.next));
            take(tab.proc().and_then(|p| p.screen.sync_deadline()));
        }
        if self.animating() {
            take(Some(self.drawn + SPIN));
        }
        if self.dirty {
            take(Some(self.drawn + FRAME));
        }
        at
    }

    pub fn should_draw(&self, now: Instant) -> bool {
        self.dirty && now >= self.drawn + FRAME
    }

    pub fn drew(&mut self, now: Instant) {
        self.dirty = false;
        self.drawn = now;
    }

    // keep: hold on to the highlighted session when the list underneath changes.
    pub fn refilter(&self, picker: &mut Picker, keep: bool) {
        let kept = keep
            .then(|| self.picked(picker).map(|s| s.id.clone()))
            .flatten();
        let words: Vec<String> = picker
            .query
            .text
            .to_lowercase()
            .split_whitespace()
            .map(String::from)
            .collect();
        let list = self.sessions.as_deref().unwrap_or_default();
        picker.matches = (0..list.len())
            .filter(|&i| {
                let s = &list[i];
                let hay = format!(
                    "{} {} {}",
                    self.label(s).to_lowercase(),
                    tilde(&s.cwd, &self.home).to_lowercase(),
                    s.provider.label()
                );
                words.iter().all(|w| hay.contains(w.as_str()))
            })
            .collect();
        picker.selected = kept
            .and_then(|id| picker.matches.iter().position(|&i| list[i].id == id))
            .unwrap_or(0);
    }

    pub fn rows<'a>(&'a self, picker: &Picker) -> Vec<&'a Session> {
        let list = self.sessions.as_deref().unwrap_or_default();
        picker.matches.iter().filter_map(|&i| list.get(i)).collect()
    }

    pub fn picked(&self, picker: &Picker) -> Option<&Session> {
        let i = *picker.matches.get(picker.selected)?;
        self.sessions.as_ref()?.get(i)
    }

    fn tab_with_session(&self, id: &str) -> Option<&Tab> {
        self.tabs
            .iter()
            .find(|t| t.spec.session.as_deref() == Some(id))
    }

    // A session you renamed in kennel shows your name in the picker too.
    pub fn label<'a>(&'a self, session: &'a Session) -> &'a str {
        self.tab_with_session(&session.id)
            .and_then(|t| t.spec.name.as_deref())
            .unwrap_or(&session.title)
    }

    pub fn is_open(&self, session: &Session) -> bool {
        self.tab_with_session(&session.id).is_some()
    }
}

pub fn is_live(session: &Session) -> bool {
    SystemTime::now()
        .duration_since(session.modified)
        .is_ok_and(|age| age < LIVE)
}

pub fn tilde(path: &Path, home: &Path) -> String {
    match path.strip_prefix(home) {
        Ok(rest) if rest.as_os_str().is_empty() => "~".into(),
        Ok(rest) => format!("~/{}", rest.display()),
        Err(_) => path.display().to_string(),
    }
}

// Shell-style Tab completion for the new-tab folder input: completes to the
// longest common prefix of matching directories and lists them.
pub fn complete_dir(text: &str, home: &Path) -> (Option<String>, Vec<String>) {
    let (parent, prefix) = match text.rfind('/') {
        Some(i) => (&text[..=i], &text[i + 1..]),
        None => ("", text),
    };
    let dir = crate::tab::expand_home(if parent.is_empty() { "." } else { parent }, home);
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return (None, Vec::new());
    };
    let mut names: Vec<String> = entries
        .flatten()
        .filter(|e| e.path().is_dir())
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| n.starts_with(prefix) && (prefix.starts_with('.') || !n.starts_with('.')))
        .collect();
    names.sort();
    let Some(first) = names.first() else {
        return (None, names);
    };
    let common = names.iter().fold(first.clone(), |acc, n| {
        acc.chars()
            .zip(n.chars())
            .take_while(|(a, b)| a == b)
            .map(|(a, _)| a)
            .collect()
    });
    let completed = if names.len() == 1 {
        format!("{parent}{common}/")
    } else {
        format!("{parent}{common}")
    };
    let changed = (completed != text).then_some(completed);
    if names.len() == 1 {
        names.clear();
    }
    (changed, names)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn input_editing() {
        let mut i = Input::new("héllo");
        i.left();
        i.left();
        i.insert("X\n");
        assert_eq!((i.text.as_str(), i.cursor), ("hélXlo", 4));
        i.backspace();
        i.delete();
        assert_eq!(i.text, "hélo");
        i.end();
        i.insert(" world/there");
        i.delete_word();
        assert_eq!(i.text, "hélo world/");
        i.delete_word();
        assert_eq!(i.text, "hélo world");
        i.home();
        i.backspace();
        assert_eq!(i.cursor, 0);
    }

    #[test]
    fn directory_completion() {
        let tmp = tempfile::tempdir().unwrap();
        for d in ["Coding", "Code", "Docs", ".config"] {
            std::fs::create_dir(tmp.path().join(d)).unwrap();
        }
        std::fs::write(tmp.path().join("Cfile"), "").unwrap();
        let home = tmp.path();
        assert_eq!(
            complete_dir("~/Co", home),
            (Some("~/Cod".into()), vec!["Code".into(), "Coding".into()])
        );
        assert_eq!(
            complete_dir("~/Codi", home),
            (Some("~/Coding/".into()), vec![])
        );
        assert_eq!(complete_dir("~/D", home).0.as_deref(), Some("~/Docs/"));
        assert_eq!(complete_dir("~/.c", home).0.as_deref(), Some("~/.config/"));
        assert_eq!(complete_dir("~/", home).1, vec!["Code", "Coding", "Docs"]);
        assert_eq!(complete_dir("~/zz", home), (None, vec![]));
    }

    #[test]
    fn tilde_paths() {
        let home = Path::new("/home/me");
        assert_eq!(tilde(Path::new("/home/me"), home), "~");
        assert_eq!(tilde(Path::new("/home/me/Coding"), home), "~/Coding");
        assert_eq!(tilde(Path::new("/tmp"), home), "/tmp");
    }
}
