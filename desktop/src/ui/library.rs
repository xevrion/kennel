use std::collections::HashMap;
use std::fs;
use std::iter;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use gpui_kit::assets::IconNamed;
use gpui_kit::component::IconName;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use kennel::facts::{self, Facts};
use kennel::filter;
use kennel::launch;
use kennel::paths::tilde;
use kennel::provider::Provider;
use kennel::search::{self, End, Hit, Index};
use kennel::sessions::Session;
use kennel::share::{self, History, Project};
use kennel::text::{age, days_from_civil};

use super::controls::{
    Kind, Named, Size, Slide, Tone, action_tooltip, badge, button_sized, chip_sm, divider,
    empty_state, ghost_sm, icon, icon_button_sized, key_button, key_text, lift, popover_surface,
    quiet_tag, quoted, ringed, scope_toggle, segment, segmented, start, tooltip, tooltip_delay,
};
use super::filters::{FileLookup, Owner, TITLES};
use super::fx::SlideKey;
use super::marks::{self, FOLDER_GONE, SessionTag, Shape};
use super::menu::MENU_WIDTH;
use super::overlay::{
    LIST_PAD, MARK, MARK_GAP, ROW_X, busy_line, emphasized, loading_state, modal_width,
    palette_footer, search_row, sheet_height, word_marks,
};
use super::picker;
use super::style::px;
use super::style::{
    BUSY_DELAY, H_BADGE, H_CTRL_SM, H_DAY_BAR, H_HIT_ROW, H_MENU_LINE, H_PALETTE_ROW, ICON,
    ICON_SM, INSET_X, R_BAR, R_SM, R_XS, S2, S4, S6, S8, S10, S12, S16, S24, Type, W_DAY_BAR,
    W_SHEET,
};
use super::style::{TypeExt, small_width, text_width};
use super::theme::{self, MONO_AVG, Tokens, UI_AVG};
use super::workspace::{Overlay, Workspace};
use crate::actions::{ByDay, NextAgent, NextSpan, ThisFolder};
use crate::assets;
use crate::clock::{MONTHS, clock};
use crate::keys;
use crate::platform::{self, LocalTime};
// The project a folder belongs to (stats and small reads: off the UI
// thread), as `usage` groups by it too.
use crate::spend::{self, project_of};

// The session library: every claude and codex session on disk on one page,
// by project, by day or by what each used, with what the selected one did
// beside the list. The list comes from what the session scan already knows,
// so it is there at once; what a session did is read from its transcript
// only when its row is in view or selected, off the UI thread, and kept in
// memory (Shelf). The usage view's token counts (kennel::share::History)
// are read each time it opens, off the UI thread, and kept nowhere.

// The page's width; its height and where it sits are every sheet's
// (overlay.rs, sheet_height).
pub(super) const WIDTH: f32 = W_SHEET;
// A session's row, as tall as a palette's, so the 14 px title has air.
const ROW: f32 = H_PALETTE_ROW;
const HIT_ROW: f32 = H_HIT_ROW;
// The detail pane's share of the page, and its narrowest and widest.
const DETAIL_SHARE: f32 = 0.38;
const DETAIL_MIN: f32 = 300.;
const DETAIL_MAX: f32 = 420.;
// The columns at a row's right end: its length, its age, and in the day
// view its folder.
const LENGTH: f32 = 136.;
const AGE: f32 = 40.;
// The day view's "14:03", "tue" or "oct 12".
const AGE_DAYS: f32 = 52.;
const FOLDER: f32 = 132.;
// Below this list width the length column gives way to the title.
const LENGTH_FROM: f32 = 520.;
// Typing a word does not search inside per letter.
const DEBOUNCE: Duration = Duration::from_millis(120);
// A project lists its newest this many until you type or narrow to it.
const NEWEST: usize = 5;
// A row in view reads its transcript only up to this size, since all it
// shows is the length; a bigger one is read once it is selected.
const ROW_READ_CAP: u64 = 16 * 1024 * 1024;
// Sessions whose facts are kept in memory at most, the oldest read going
// first.
const SHELVED: usize = 1000;
// What the detail pane lists before it says how many more.
const FILES_SHOWN: usize = 8;
const COMMANDS_SHOWN: usize = 6;
// Lines a message in "where it stopped" shows at most, and the agent's
// final answer.
const SAID_LINES: usize = 3;
const FINAL_LINES: usize = 6;
const WEEKDAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
const INSIDE: &str = "Search what you and the agents said";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum View {
    #[default]
    Projects,
    Days,
    // Each project's share of what the agents used over the last days.
    Usage,
}

impl View {
    // The next one alt+d goes to.
    fn next(self) -> View {
        match self {
            View::Projects => View::Days,
            View::Days => View::Usage,
            View::Usage => View::Projects,
        }
    }
}

const VIEWS: [(View, &str); 3] = [
    (View::Projects, "Projects"),
    (View::Days, "By day"),
    (View::Usage, "Usage"),
];

// The usage view's choice of how far back, in days.
const USAGE_DAYS: [i64; 3] = spend::DAYS;
// The share column of a row in the usage view: "38%".
const SHARE: f32 = 44.;

// The agent choice in the header, in its order.
const AGENTS: [(Option<Provider>, &str); 3] = [
    (None, "All"),
    (Some(Provider::Claude), "Claude"),
    (Some(Provider::Codex), "Codex"),
];

// One line of the list: a group's heading, a session, or the sessions a
// project holds past its newest few. Every line is as tall as the next, so
// headings sit at the bottom of a row's height.
#[derive(Clone, Debug, PartialEq)]
enum Line {
    Heading {
        title: String,
        path: Option<String>,
        count: usize,
    },
    // An index into Workspace::sessions.
    Session(usize),
    // `count` more sessions in the project at `folder`, the newest of them
    // `next`.
    More {
        folder: PathBuf,
        count: usize,
        next: usize,
    },
    // A project's heading in the usage view: its share of everything used,
    // in percent, and each day's use against the busiest day of any project
    // listed, 0 to 1.
    Spent {
        title: String,
        path: Option<String>,
        share: f64,
        days: Vec<f64>,
        count: usize,
    },
}

impl Line {
    fn session(&self) -> Option<usize> {
        match self {
            Line::Session(i) => Some(*i),
            Line::Heading { .. } | Line::More { .. } | Line::Spent { .. } => None,
        }
    }

    fn selectable(&self) -> bool {
        !matches!(self, Line::Heading { .. } | Line::Spent { .. })
    }
}

// What the library keeps between openings: what each transcript said, by
// its path and the time it was written, and the view last picked.
#[derive(Default)]
pub struct Shelf {
    known: HashMap<PathBuf, Shelved>,
    // Counts what was put on the shelf, so the oldest can go first.
    serial: u64,
    view: View,
    // How many days back the usage view went last, 0 before it was opened.
    usage_days: i64,
    // The project each folder sessions ran in belongs to (project_of).
    projects: HashMap<PathBuf, PathBuf>,
    // For a claude transcript, by its path and the time it was written:
    // the session it continued from before a /clear and the one it went on
    // in after one (launch::claude_around). Read for the selected session
    // only, since it reads the tails of its whole project folder.
    chains: HashMap<PathBuf, (SystemTime, Chain)>,
}

#[derive(Clone, Default, PartialEq)]
struct Chain {
    from: Option<String>,
    into: Option<String>,
}

struct Shelved {
    modified: SystemTime,
    known: Known,
    // The session's folder was not there when its transcript was read.
    folder_gone: bool,
    serial: u64,
}

#[derive(Clone)]
enum Known {
    // With whether each of the first FILES_SHOWN files changed is there
    // now, looked at on the reading thread, since a stat on a network
    // folder can stall a frame.
    Read(Arc<Facts>, Arc<[bool]>),
    // Gone or unreadable since the scan.
    Unreadable,
    // Too big to read for a row in view; selecting it reads it.
    Big,
}

impl Shelf {
    fn put(&mut self, want: &Want, known: Known, folder_gone: bool) {
        self.serial += 1;
        let shelved = Shelved {
            modified: want.modified,
            known,
            folder_gone,
            serial: self.serial,
        };
        self.known.insert(want.path.clone(), shelved);
        if self.known.len() > SHELVED {
            let oldest = self
                .known
                .iter()
                .min_by_key(|(_, s)| s.serial)
                .map(|(path, _)| path.clone());
            if let Some(path) = oldest {
                self.known.remove(&path);
            }
        }
    }

    fn shelved(&self, s: &Session) -> Option<&Shelved> {
        self.known.get(&s.path).filter(|e| e.modified == s.modified)
    }

    fn get(&self, s: &Session) -> Option<&Known> {
        self.shelved(s).map(|e| &e.known)
    }

    fn folder_gone(&self, s: &Session) -> bool {
        self.shelved(s).is_some_and(|e| e.folder_gone)
    }

    // How many days back the usage view goes when it opens.
    pub(super) fn usage_days(&self) -> i64 {
        match self.usage_days {
            0 => USAGE_DAYS[0],
            days => days,
        }
    }

    // The folder itself until its project is known.
    fn project<'a>(&'a self, cwd: &'a Path) -> &'a Path {
        self.projects.get(cwd).map_or(cwd, PathBuf::as_path)
    }

    // Takes in the projects worked out for new folders. A list narrowed to
    // a folder before its project was known is narrowed to that project
    // now, or none of its sessions would be left. Returns whether the
    // narrowed list gained or lost a folder, so a search over it starts
    // again only then.
    fn learn(&mut self, found: Vec<(PathBuf, PathBuf)>, folder: &mut Option<PathBuf>) -> bool {
        let Some(narrowed) = folder else {
            self.projects.extend(found);
            return false;
        };
        let cwds: Vec<PathBuf> = found.iter().map(|(cwd, _)| cwd.clone()).collect();
        let within = |shelf: &Shelf, narrowed: &Path| -> Vec<bool> {
            cwds.iter().map(|c| shelf.project(c) == narrowed).collect()
        };
        let was = within(self, narrowed);
        self.projects.extend(found);
        // The narrowed folder itself can turn out to sit inside a project
        // learned earlier, and then the list widens to that whole project.
        let mut widened = false;
        if let Some(project) = self.projects.get(narrowed.as_path()) {
            widened = project != narrowed;
            *narrowed = project.clone();
        }
        widened || within(self, narrowed) != was
    }

    fn chain(&self, s: &Session) -> Option<&Chain> {
        self.chains
            .get(&s.path)
            .filter(|(modified, _)| *modified == s.modified)
            .map(|(_, chain)| chain)
    }

    fn facts(&self, s: &Session) -> Option<&Facts> {
        match self.get(s)? {
            Known::Read(facts, _) => Some(facts),
            _ => None,
        }
    }

    // Whether there is nothing to read for it: for a selected session a
    // big transcript still is.
    fn settled(&self, s: &Session, selected: bool) -> bool {
        match self.get(s) {
            Some(Known::Big) => !selected,
            Some(_) => true,
            None => false,
        }
    }
}

// A transcript to read, and whether only for its row.
#[derive(Clone)]
struct Want {
    provider: Provider,
    path: PathBuf,
    cwd: PathBuf,
    modified: SystemTime,
    row: bool,
}

impl Want {
    fn of(s: &Session, row: bool) -> Want {
        Want {
            provider: s.provider,
            path: s.path.clone(),
            cwd: s.cwd.clone(),
            modified: s.modified,
            row,
        }
    }

    // What the transcript says, and whether the session's folder is gone.
    // None when stopped part way.
    fn read(&self, stop: &AtomicBool) -> Option<(Known, bool)> {
        let folder_gone = !self.cwd.is_dir();
        let big = fs::metadata(&self.path).is_ok_and(|m| m.len() > ROW_READ_CAP);
        if self.row && big {
            return Some((Known::Big, folder_gone));
        }
        let known = match facts::read(self.provider, &self.path, stop) {
            Some(facts) => {
                let there = (facts.files.iter().take(FILES_SHOWN))
                    .map(|f| self.cwd.join(&f.what).is_file())
                    .collect();
                Known::Read(Arc::new(facts), there)
            }
            None if stop.load(Ordering::Relaxed) => return None,
            None => Known::Unreadable,
        };
        Some((known, folder_gone))
    }
}

// The transcripts still to read, the selected one first, and the one being
// read now with the flag that stops it. Rendering replaces the list; the
// reader takes from its front.
#[derive(Default)]
struct Wants {
    list: Vec<Want>,
    reading: Option<(PathBuf, Arc<AtomicBool>)>,
}

impl Wants {
    // The read going on now gives up.
    fn skip(&self) {
        if let Some((_, skip)) = &self.reading {
            skip.store(true, Ordering::Relaxed);
        }
    }

    // The transcript being read now, unless that read was told to stop.
    fn reading(&self) -> Option<&PathBuf> {
        self.reading
            .as_ref()
            .filter(|(_, skip)| !skip.load(Ordering::Relaxed))
            .map(|(path, _)| path)
    }
}

// Tells reads and searches still going in the background to give up once
// the page closes.
struct Stop(Arc<AtomicBool>);

impl Drop for Stop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

// The usage view's reading: the days asked for, what the transcripts said
// once read, and the read going on. Leaving the view or closing the page
// drops the read, and with it `stop`, which tells History to give up.
#[derive(Default)]
struct Usage {
    days: i64,
    history: Option<Arc<History>>,
    reading: Option<(Task<()>, Stop)>,
    // Each listed session's share and calls, by its index in the list.
    rows: HashMap<usize, Spent>,
}

pub struct Library {
    pub query: Entity<InputState>,
    view: View,
    // Narrowed to one folder, or one agent.
    folder: Option<PathBuf>,
    agent: Option<Provider>,
    // Searching what was said instead of titles and folders.
    pub(super) inside: bool,
    lines: Vec<Line>,
    selected: usize,
    // The session to select again when the list is made again.
    keep: Option<String>,
    // The selection was moved by hand since a search inside started, so
    // matches landing above it don't move it off its session.
    chosen: bool,
    scroll: UniformListScrollHandle,
    detail_scroll: ScrollHandle,
    // The session the detail pane last showed, to scroll it back to the top
    // for another one.
    detail_for: Option<PathBuf>,
    // The lines last drawn.
    visible: Range<usize>,
    // Searching inside: each session's snippet, by its index.
    hits: HashMap<usize, Hit>,
    index: Arc<Index>,
    // A search inside is under way, its results not in yet; it began reading
    // at `busy_since`, and its spinner shows from BUSY_DELAY on, drawn by
    // `busy_wake` (picker::busy_shown).
    searching: bool,
    busy_since: Option<Instant>,
    busy_wake: Option<Task<()>>,
    end: End,
    search: Option<Task<()>>,
    wants: Arc<Mutex<Wants>>,
    reader: Option<Task<()>>,
    // Working out the projects of folders not seen before.
    finding: Option<Task<()>>,
    usage: Usage,
    // Reading the selected claude session's chain, and for which
    // transcript (want_chain).
    chain_read: Option<(PathBuf, Task<()>)>,
    stop: Stop,
    // The sessions a `file:` in the query edited (ui/filters.rs).
    pub(super) file: Option<FileLookup>,
    // The ··· menu at the detail's title, of what can be copied from the
    // selected session: None while it is shut, else the line lit in it,
    // none until the pointer or a key picks one.
    pub(super) copies: Option<Option<usize>>,
    _changes: Subscription,
}

impl Drop for Library {
    // A transcript still being read for the page stops being read.
    fn drop(&mut self) {
        self.wants
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .skip();
    }
}

impl Library {
    fn new(
        query: &str,
        view: View,
        days: i64,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> Library {
        let query = query.to_string();
        let input = cx.new(|cx| {
            let mut input = InputState::new(window, cx).placeholder(TITLES);
            input.set_value(query, window, cx);
            input
        });
        let changes = cx.subscribe(&input, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                if let Some(Overlay::Library(library)) = &mut this.overlay {
                    library.keep = None;
                    library.copies = None;
                }
                this.refilter_library(cx);
                cx.notify();
            }
        });
        Library {
            query: input,
            view,
            folder: None,
            agent: None,
            inside: false,
            lines: Vec::new(),
            selected: 0,
            keep: None,
            chosen: false,
            scroll: UniformListScrollHandle::new(),
            detail_scroll: ScrollHandle::new(),
            detail_for: None,
            visible: 0..0,
            hits: HashMap::new(),
            index: Arc::default(),
            searching: false,
            busy_since: None,
            busy_wake: None,
            end: End::All,
            search: None,
            wants: Arc::default(),
            reader: None,
            finding: None,
            usage: Usage {
                days,
                ..Usage::default()
            },
            chain_read: None,
            stop: Stop(Arc::default()),
            file: None,
            copies: None,
            _changes: changes,
        }
    }

    fn busy_shown(&self) -> bool {
        super::picker::busy_shown(self.busy_since, Instant::now())
    }

    // A search inside stopped or finished: no spinner.
    fn not_busy(&mut self) {
        self.searching = false;
        self.busy_since = None;
        self.busy_wake = None;
    }

    pub fn query(&self, cx: &App) -> String {
        self.query.read(cx).value().to_string()
    }

    // Searching, or reading a transcript: a spinner on the page turns.
    pub fn busy(&self) -> bool {
        self.busy_shown()
            || self.reader.is_some()
            || self.usage.reading.is_some()
            || self.reading_file().is_some()
    }

    // How far a `file:` in the query has been read, while it is.
    fn reading_file(&self) -> Option<String> {
        self.file.as_ref().and_then(FileLookup::reading)
    }

    pub(super) fn selected_session(&self) -> Option<usize> {
        self.lines.get(self.selected).and_then(Line::session)
    }

    // The session the selection stays on when the list is made again: the
    // selected one, or for a project's "more" line the newest of the
    // sessions folded into it, whose project's line it finds again.
    fn held(&self) -> Option<usize> {
        match self.lines.get(self.selected)? {
            Line::Session(i) | Line::More { next: i, .. } => Some(*i),
            Line::Heading { .. } | Line::Spent { .. } => None,
        }
    }

    pub fn step(&mut self, step: isize) {
        // With the copies' menu open the arrows go round its lines.
        if let Some(lit) = &mut self.copies {
            *lit = Some(copies_step(*lit, step));
            return;
        }
        self.keep = None;
        self.chosen = true;
        let at = stepped(&self.lines, self.selected, step);
        self.select(at);
    }

    fn select(&mut self, at: usize) {
        self.selected = at;
        // A heading right above the first row scrolls into view with it.
        let shown = match at.checked_sub(1) {
            Some(above) if !self.lines[above].selectable() => above,
            _ => at,
        };
        self.scroll.scroll_to_item(shown, ScrollStrategy::Nearest);
    }
}

// The copies' menu line an arrow lights after `lit`: one line on, round
// from either end as a menu goes, and from none the first or the last.
fn copies_step(lit: Option<usize>, step: isize) -> usize {
    let lines = COPIES.len() as isize;
    match lit {
        None if step < 0 => COPIES.len() - 1,
        None => 0,
        Some(at) => (at as isize + step.signum()).rem_euclid(lines) as usize,
    }
}

// The line `step` lines away from `from`, kept inside the list and off the
// headings: past one, or back the other way at the top.
fn stepped(lines: &[Line], from: usize, step: isize) -> usize {
    let Some(last) = lines.len().checked_sub(1) else {
        return 0;
    };
    let at = (from as isize + step).clamp(0, last as isize) as usize;
    let ok = |&i: &usize| lines[i].selectable();
    let (ahead, behind) = if step < 0 {
        ((0..=at).rev().find(ok), (at..=last).find(ok))
    } else {
        ((at..=last).find(ok), (0..at).rev().find(ok))
    };
    ahead.or(behind).unwrap_or(from)
}

// The local calendar day of a moment, as days since 1970.
pub(super) fn local_day(time: SystemTime) -> Option<i64> {
    let secs = i64::try_from(time.duration_since(UNIX_EPOCH).ok()?.as_secs()).ok()?;
    let at = platform::time::local(secs)?;
    Some(days_from_civil(
        at.year.into(),
        at.month.into(),
        at.day.into(),
    ))
}

// When a row in the day view was last written, `days` before today, in the
// words its group uses: the time today and yesterday, the weekday this
// week, the date before that.
fn day_stamp(at: SystemTime, days: i64) -> String {
    at.duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|d| i64::try_from(d.as_secs()).ok())
        .and_then(platform::time::local)
        .map_or_else(String::new, |at| stamp(at, days))
}

fn stamp(at: LocalTime, days: i64) -> String {
    match days {
        ..=1 => format!("{:02}:{:02}", at.hour, at.minute),
        2..=6 => WEEKDAYS[at.weekday.clamp(0, 6) as usize].to_string(),
        _ => format!(
            "{} {}",
            MONTHS[(at.month - 1).clamp(0, 11) as usize],
            at.day
        ),
    }
}

// The day group a session falls in, `days` before today.
fn day_title(days: i64) -> &'static str {
    match days {
        ..=0 => "Today",
        1 => "Yesterday",
        2..=6 => "This week",
        _ => "Older",
    }
}

// A folder's name, or its whole path for one with none, such as the root.
fn folder_name(path: &Path, home: &Path) -> String {
    path.file_name()
        .map_or_else(|| tilde(path, home), |n| n.to_string_lossy().into_owned())
}

// Where a session ran inside its project, for a row under the project's
// heading: the subfolder, or a worktree's name.
fn within(cwd: &Path, project: &Path, home: &Path) -> Option<String> {
    if cwd == project {
        return None;
    }
    match cwd.strip_prefix(project) {
        Ok(inside) => Some(inside.display().to_string()),
        Err(_) => Some(folder_name(cwd, home)),
    }
}

// One group of the list, as arrange makes it.
struct Group {
    title: String,
    // A project's folder; None for a day.
    folder: Option<PathBuf>,
    members: Vec<usize>,
}

// The list as the page shows it: `list` (newest first) cut to the sessions
// `keep` leaves, in groups by project (the one worked in last first) or by
// day. With `cap`, a project lists only its newest few and a line for the
// rest.
fn arrange<'a>(
    list: &'a [Session],
    keep: impl Fn(usize) -> bool,
    view: View,
    days_ago: impl Fn(SystemTime) -> i64,
    project: impl Fn(&'a Path) -> &'a Path,
    cap: Option<usize>,
    home: &Path,
) -> Vec<Line> {
    let mut groups: Vec<Group> = Vec::new();
    match view {
        // The usage view is arranged by arrange_usage.
        View::Projects | View::Usage => {
            let mut at: HashMap<&Path, usize> = HashMap::new();
            for i in (0..list.len()).filter(|&i| keep(i)) {
                let folder = project(list[i].cwd.as_path());
                let group = *at.entry(folder).or_insert_with(|| {
                    groups.push(Group {
                        title: folder_name(folder, home),
                        folder: Some(folder.to_path_buf()),
                        members: Vec::new(),
                    });
                    groups.len() - 1
                });
                groups[group].members.push(i);
            }
        }
        View::Days => {
            for i in (0..list.len()).filter(|&i| keep(i)) {
                let title = day_title(days_ago(list[i].modified));
                match groups.last_mut() {
                    Some(last) if last.title == title => last.members.push(i),
                    _ => groups.push(Group {
                        title: title.to_string(),
                        folder: None,
                        members: vec![i],
                    }),
                }
            }
        }
    }
    let mut lines = Vec::new();
    for Group {
        title,
        folder,
        members,
    } in groups
    {
        lines.push(Line::Heading {
            title,
            path: folder.as_deref().map(|f| tilde(f, home)),
            count: members.len(),
        });
        // Never a line for just one more: it would take that row anyway.
        let shown = match (cap, &folder) {
            (Some(cap), Some(_)) if members.len() > cap + 1 => cap,
            _ => members.len(),
        };
        lines.extend(members[..shown].iter().map(|&i| Line::Session(i)));
        if let (Some(folder), Some(&next)) = (folder, members.get(shown)) {
            lines.push(Line::More {
                folder,
                count: members.len() - shown,
                next,
            });
        }
    }
    named_once(&mut lines);
    lines
}

// A heading names its project by its folder's name alone; its path stays
// only where two headings share a name (two folders called "app"), to
// tell them apart. Two accounts of one agent keep their folders the same
// way. In the usage view a project's name need only be its own under its
// account's heading.
fn named_once(lines: &mut [Line]) {
    // A heading's title by the account it is under (0 for any Heading).
    let keys = |lines: &[Line]| -> Vec<Option<(usize, String)>> {
        let mut section = 0;
        lines
            .iter()
            .map(|line| match line {
                Line::Heading { title, .. } => {
                    section += 1;
                    Some((0, title.clone()))
                }
                Line::Spent { title, .. } => Some((section, title.clone())),
                Line::Session(_) | Line::More { .. } => None,
            })
            .collect()
    };
    let keys = keys(lines);
    let mut seen: HashMap<&(usize, String), usize> = HashMap::new();
    for key in keys.iter().flatten() {
        *seen.entry(key).or_default() += 1;
    }
    for (line, key) in lines.iter_mut().zip(&keys) {
        if let Line::Heading { path, .. } | Line::Spent { path, .. } = line
            && key.as_ref().and_then(|k| seen.get(k)) == Some(&1)
        {
            *path = None;
        }
    }
}

// A listed session's figures in the usage view: its share of its account's
// use, and the model calls it made, both over the view's days.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Spent {
    share: f64,
    calls: usize,
}

// The usage view's list: each account under its own heading when more than
// one used something, since a share only means something within one
// account (a Codex token and a Claude one are weighed in different units,
// and two accounts are two plans). Under it each project that used
// something, the one that used most first, with its sessions that used most
// under it, cut to those `keep` leaves. A project's heading is its whole
// share of the account, as `kennel-desktop usage` gives it, whatever is
// listed under it. `place` finds a session's row in the library's list by
// its transcript; one the scan hasn't listed has no row to open, so it is
// left out of the rows but not out of the heading. A project with no row
// left is left out only while `narrowed` (by typing, a folder or an
// agent). Also gives each listed session's figures, by its place.
fn arrange_usage(
    history: &History,
    place: impl Fn(&Path) -> Option<usize>,
    keep: impl Fn(usize) -> bool,
    narrowed: bool,
    project: impl Fn(&Path) -> PathBuf,
    cap: Option<usize>,
    home: &Path,
) -> (Vec<Line>, HashMap<usize, Spent>) {
    struct Kept {
        project: Project,
        // Places in the list, with their figures, most first.
        members: Vec<(usize, Spent)>,
    }
    let mut kept: Vec<Kept> = Vec::new();
    for p in history.projects(project) {
        let mut members = Vec::new();
        for used in p.sessions.iter().map(|&n| &history.sessions[n]) {
            let Some(i) = place(&used.session.path).filter(|&i| keep(i)) else {
                continue;
            };
            let spent = Spent {
                share: history.percent(used.account, used.weight),
                calls: used.calls,
            };
            members.push((i, spent));
        }
        if members.is_empty() && narrowed {
            continue;
        }
        kept.push(Kept {
            project: p,
            members,
        });
    }
    let mut accounts: Vec<usize> = kept.iter().map(|k| k.project.account).collect();
    accounts.dedup();
    let headed = accounts.len() > 1;
    let mut lines = Vec::new();
    let mut rows = HashMap::new();
    for account in accounts {
        let of_account = || kept.iter().filter(|k| k.project.account == account);
        if headed {
            let a = &history.accounts[account];
            lines.push(Line::Heading {
                title: agent_name(a.provider).to_string(),
                path: Some(tilde(&a.config, home)),
                count: history
                    .sessions
                    .iter()
                    .filter(|u| u.account == account)
                    .count(),
            });
        }
        // The bars are against the busiest day of a project of this account.
        let busiest = of_account()
            .flat_map(|k| k.project.by_day.iter().copied())
            .fold(0., f64::max);
        for k in of_account() {
            let p = &k.project;
            let days = p
                .by_day
                .iter()
                .map(|w| if busiest > 0. { w / busiest } else { 0. })
                .collect();
            lines.push(Line::Spent {
                title: folder_name(&p.folder, home),
                path: Some(tilde(&p.folder, home)),
                share: history.percent(account, p.weight),
                days,
                count: p.sessions.len(),
            });
            let shown = match cap {
                Some(cap) if k.members.len() > cap + 1 => cap,
                _ => k.members.len(),
            };
            rows.extend(k.members.iter().copied());
            lines.extend(k.members[..shown].iter().map(|&(i, _)| Line::Session(i)));
            if let Some(&(next, _)) = k.members.get(shown) {
                lines.push(Line::More {
                    folder: p.folder.clone(),
                    count: k.members.len() - shown,
                    next,
                });
            }
        }
    }
    named_once(&mut lines);
    (lines, rows)
}

// An agent's name as a heading writes it.
fn agent_name(provider: Provider) -> &'static str {
    match provider {
        Provider::Claude => "Claude",
        Provider::Codex => "Codex",
        other => other.label(),
    }
}

fn count_sessions(n: usize) -> String {
    match n {
        1 => "1 session".to_string(),
        n => format!("{n} sessions"),
    }
}

// The footer's count of what `lines` lists, out of `total` sessions, or of
// the matches a search inside found (`found`, how it ended). Elsewhere a
// heading counts the sessions folded into its project's "more" line too,
// but the usage view's headings count sessions that have no row or don't
// match, and an account's heading sits over its projects, so there only
// rows, "more" lines and project headings count.
fn listed_count(
    lines: &[Line],
    view: View,
    found: Option<End>,
    narrowed: bool,
    total: usize,
) -> String {
    let (mut sessions, mut groups, mut rows) = (0, 0, 0);
    for line in lines {
        match line {
            Line::Spent { .. } => groups += 1,
            Line::Heading { count, .. } if view != View::Usage => {
                (sessions, groups) = (sessions + count, groups + 1)
            }
            Line::Heading { .. } => {}
            Line::Session(_) => rows += 1,
            Line::More { count, .. } if view == View::Usage => rows += count,
            Line::More { .. } => {}
        }
    }
    if view == View::Usage || groups == 0 {
        sessions = rows;
    }
    if let Some(end) = found {
        return match (end, sessions) {
            (End::More, n) => format!("{n}+ sessions said it"),
            // A match came from a session searched, so `of` is at least 1.
            (End::Newest(1), _) => "Only the newest session fit, and it said it".into(),
            (End::Newest(of), 1) => format!("1 of the newest {of} sessions said it"),
            (End::Newest(of), n) => format!("{n} of the newest {of} sessions said it"),
            (End::All, 1) => "1 session said it".into(),
            (End::All, n) => format!("{n} sessions said it"),
        };
    }
    if narrowed {
        format!("{sessions} of {}", count_sessions(total))
    } else if view != View::Days {
        let projects = if groups == 1 { "project" } else { "projects" };
        format!("{} · {groups} {projects}", count_sessions(sessions))
    } else {
        count_sessions(sessions)
    }
}

// "42 turns · 1h 20m": what you typed, and about how long it was worked on.
fn length(facts: &Facts) -> String {
    match worked(facts.active) {
        Some(time) => format!("{} · {time}", turns(facts)),
        None => turns(facts),
    }
}

fn turns(facts: &Facts) -> String {
    match (facts.turns, facts.partial) {
        (1, false) => "1 turn".to_string(),
        (n, false) => format!("{n} turns"),
        (n, true) => format!("{n}+ turns"),
    }
}

fn calls(n: usize) -> String {
    match n {
        1 => "1 call".to_string(),
        n => format!("{n} calls"),
    }
}

fn worked(secs: u64) -> Option<String> {
    match secs {
        0 => None,
        1..60 => Some("<1m".into()),
        60..3600 => Some(format!("{}m", secs / 60)),
        // Past ten hours the minutes are noise.
        36_000.. => Some(format!("{}h", secs / 3600)),
        _ if secs % 3600 < 60 => Some(format!("{}h", secs / 3600)),
        _ => Some(format!("{}h {}m", secs / 3600, secs % 3600 / 60)),
    }
}

// The first prompt, when the title shown is that prompt cut short (not a
// name given to the tab, nor a title the agent wrote), so the detail pane
// can show it whole as the title instead of twice.
fn whole_title<'a>(label: &str, s: &Session, facts: &'a Facts) -> Option<&'a str> {
    let first = facts.first.as_deref()?;
    let title = s.title.trim();
    let made_from_it = label == s.title
        && !title.is_empty()
        && first.to_lowercase().starts_with(&title.to_lowercase());
    made_from_it.then_some(first)
}

// A file an agent changed, from the session's own folder when it is in it.
fn short_file(file: &str, cwd: &Path, home: &Path) -> String {
    match Path::new(file).strip_prefix(cwd) {
        Ok(inside) if !inside.as_os_str().is_empty() => inside.display().to_string(),
        _ if Path::new(file).is_absolute() => tilde(Path::new(file), home),
        _ => file.to_string(),
    }
}

impl Workspace {
    pub(super) fn open_library(
        &mut self,
        _: &crate::actions::OpenLibrary,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        // From the picker it takes the query along, and goes on searching
        // inside if the picker was.
        // Opened on its own, in a workspace on another account, it starts
        // on that account's sessions, as the picker does; the usage view,
        // which compares accounts, starts on all of them.
        let (query, inside) = match &self.overlay {
            None if self.shelf.view == View::Usage => (String::new(), false),
            None => (self.kennel.acct_word().unwrap_or_default(), false),
            Some(Overlay::Picker(picker)) => (picker.query(cx), picker.inside()),
            Some(Overlay::Library(_)) => return self.close_overlay(window, cx),
            // A sheet that gives way closes first.
            Some(_) => {
                if !self.make_way(window, cx) {
                    return;
                }
                match self.shelf.view {
                    View::Usage => (String::new(), false),
                    _ => (self.kennel.acct_word().unwrap_or_default(), false),
                }
            }
        };
        let view = self.shelf.view;
        self.show_library(&query, view, None, window, cx);
        if inside {
            self.library_inside(window, cx);
        }
    }

    // The usage popover's way to the usage view: the page opens on it.
    pub(super) fn show_usage_history(&mut self, window: &mut Window, cx: &mut Context<Workspace>) {
        self.close_overlay(window, cx);
        self.shelf.view = View::Usage;
        self.show_library("", View::Usage, None, window, cx);
    }

    // The page on `view`, with `query` typed and, if it is listed, the
    // session `select` selected.
    pub(super) fn show_library(
        &mut self,
        query: &str,
        view: View,
        select: Option<String>,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let days = self.shelf.usage_days();
        let mut library = Library::new(query, view, days, window, cx);
        library.keep = select;
        self.open_overlay(Overlay::Library(Box::new(library)), window, cx);
        self.refilter_library(cx);
        self.scan(cx);
    }

    // Makes the list again for the query, the view and what it is narrowed
    // to, keeping the selected session selected when it is still there.
    pub(super) fn refilter_library(&mut self, cx: &mut Context<Workspace>) {
        self.find_projects(cx);
        let Some(Overlay::Library(library)) = &self.overlay else {
            return;
        };
        let typed = library.query(cx);
        let known = self.known();
        let words = known.filter(&typed);
        let base = self.file_base(library.folder.as_deref());
        let file = (words.file.as_deref()).map(|f| filter::resolve(f, &base, &self.kennel.home));
        self.want_file(Owner::Library, file, cx);
        let Some(Overlay::Library(library)) = &mut self.overlay else {
            return;
        };
        let list = self.sessions.as_deref().unwrap_or_default();
        if library.keep.is_none() {
            library.keep = library
                .held()
                .and_then(|i| list.get(i))
                .map(|s| s.id.clone());
        }
        if library.inside {
            self.search_library(cx);
            return;
        }
        library.search = None;
        library.not_busy();
        library.hits.clear();
        let home = &self.kennel.home;
        let kennel = &self.kennel;
        let shelf = &self.shelf;
        let (folder, agent) = (library.folder.clone(), library.agent);
        let edited = library.file.as_ref().and_then(FileLookup::found);
        let facts = known.facts(home, &self.cut_left, edited.as_deref());
        let keep = |i: usize| {
            let s = &list[i];
            if folder
                .as_deref()
                .is_some_and(|f| f != shelf.project(&s.cwd))
                || agent.is_some_and(|a| a != s.provider)
            {
                return false;
            }
            let hay = format!(
                "{} {} {}",
                kennel.label(s).to_lowercase(),
                tilde(&s.cwd, home).to_lowercase(),
                s.provider.label()
            );
            filter::fits(&words.words, &hay) && filter::keeps(&words, s, &facts)
        };
        let today = local_day(SystemTime::now());
        let days_ago = |at: SystemTime| match (today, local_day(at)) {
            (Some(today), Some(day)) => today - day,
            _ => i64::MAX,
        };
        // The overview lists each project's newest few; typing or narrowing
        // to a project lists all it has.
        let typed_words = !words.words.is_empty() || words.narrows();
        let cap = (!typed_words && folder.is_none()).then_some(NEWEST);
        if library.view == View::Usage {
            library.usage.rows.clear();
            let narrowed = typed_words || folder.is_some() || agent.is_some();
            library.lines = match library.usage.history.clone() {
                Some(history) => {
                    let at: HashMap<&Path, usize> = list
                        .iter()
                        .enumerate()
                        .map(|(i, s)| (s.path.as_path(), i))
                        .collect();
                    let place = |path: &Path| at.get(path).copied();
                    let project = |cwd: &Path| shelf.project(cwd).to_path_buf();
                    let (lines, rows) =
                        arrange_usage(&history, place, keep, narrowed, project, cap, home);
                    library.usage.rows = rows;
                    lines
                }
                None => Vec::new(),
            };
        } else {
            let project = |cwd| shelf.project(cwd);
            library.lines = arrange(list, keep, library.view, days_ago, project, cap, home);
        }
        // The kept session's row, or the line its project's older sessions
        // fold into.
        let kept = library.keep.as_ref().and_then(|id| {
            let i = list.iter().position(|s| s.id == *id)?;
            let folder = shelf.project(&list[i].cwd);
            library.lines.iter().position(|line| match line {
                Line::Session(at) => *at == i,
                Line::More { folder: f, .. } => f == folder,
                Line::Heading { .. } | Line::Spent { .. } => false,
            })
        });
        library.select(stepped(&library.lines, kept.unwrap_or(0), 0));
        self.read_history(cx);
    }

    // Reads, off the UI thread, what every session used over the usage
    // view's days, unless it is read or being read already. Nothing starts
    // outside the usage view.
    fn read_history(&mut self, cx: &mut Context<Workspace>) {
        let Some(Overlay::Library(library)) = &mut self.overlay else {
            return;
        };
        let usage = &mut library.usage;
        if library.view != View::Usage || usage.history.is_some() || usage.reading.is_some() {
            return;
        }
        let roots = self.kennel.accounts();
        let days = usage.days;
        let stop = Arc::new(AtomicBool::new(false));
        let reading = stop.clone();
        let task = cx.spawn(async move |this, cx| {
            let history = cx
                .background_spawn(async move {
                    let now = share::now();
                    let since = share::days_back(days, now, &spend::tz_offset);
                    History::read(&roots, since, now, &spend::tz_offset, &reading)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                let Some(Overlay::Library(library)) = &mut this.overlay else {
                    return;
                };
                library.usage.reading = None;
                let Some(history) = history else {
                    return;
                };
                library.usage.history = Some(Arc::new(history));
                this.refilter_library(cx);
                cx.notify();
            });
        });
        usage.reading = Some((task, Stop(stop)));
    }

    // The usage view over the last `days` days, read again.
    fn library_usage_days(&mut self, days: i64, cx: &mut Context<Workspace>) {
        if let Some(Overlay::Library(library)) = &mut self.overlay
            && library.usage.days != days
        {
            library.usage = Usage {
                days,
                ..Usage::default()
            };
            self.shelf.usage_days = days;
        }
        self.refilter_library(cx);
        cx.notify();
    }

    // Works out, off the UI thread, the project of every folder sessions
    // ran in that is not known yet, then groups the list again.
    fn find_projects(&mut self, cx: &mut Context<Workspace>) {
        let Some(Overlay::Library(library)) = &mut self.overlay else {
            return;
        };
        if library.finding.is_some() {
            return;
        }
        let list = self.sessions.as_deref().unwrap_or_default();
        // The usage view also has sessions the list hasn't got yet, which
        // go under their project, as `kennel-desktop usage` puts them.
        let used = library.usage.history.as_deref();
        let used = used.into_iter().flat_map(|h| &h.sessions);
        let mut unknown: Vec<PathBuf> = list
            .iter()
            .chain(used.map(|u| &u.session))
            .filter(|s| !self.shelf.projects.contains_key(&s.cwd))
            .map(|s| s.cwd.clone())
            .collect();
        if unknown.is_empty() {
            return;
        }
        unknown.sort_unstable();
        unknown.dedup();
        let home = self.kennel.home.clone();
        library.finding = Some(cx.spawn(async move |this, cx| {
            let found: Vec<(PathBuf, PathBuf)> = cx
                .background_spawn(async move {
                    unknown
                        .into_iter()
                        .map(|cwd| {
                            let project = project_of(&cwd, &home);
                            (cwd, project)
                        })
                        .collect()
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                let Some(Overlay::Library(library)) = &mut this.overlay else {
                    this.shelf.projects.extend(found);
                    return;
                };
                let moved = this.shelf.learn(found, &mut library.folder);
                library.finding = None;
                // Matches found inside are listed without groups, but a
                // search narrowed to a project starts over when the project
                // turns out to have other folders.
                if !library.inside || moved {
                    this.refilter_library(cx);
                }
                cx.notify();
            });
        }));
    }

    // The session list is about to be replaced by `new`, read again in a new
    // order. The rows point into the list by place, so the selected session
    // is remembered by id, and the rows found inside move to their
    // sessions' new places until the search started again replaces them:
    // none shows another session's snippet or opens the wrong one.
    pub(super) fn library_follow(&mut self, new: &[Session]) {
        let Some(Overlay::Library(library)) = &mut self.overlay else {
            return;
        };
        let old = self.sessions.as_deref().unwrap_or_default();
        let selected = library.selected_session();
        if library.keep.is_none() {
            library.keep = library
                .held()
                .and_then(|i| old.get(i))
                .map(|s| s.id.clone());
        }
        if !library.inside {
            return;
        }
        let at: HashMap<&Path, usize> = new
            .iter()
            .enumerate()
            .map(|(i, s)| (s.path.as_path(), i))
            .collect();
        let moved = |i: usize| at.get(old.get(i)?.path.as_path()).copied();
        library.hits = library
            .hits
            .drain()
            .filter_map(|(i, hit)| Some((moved(i)?, hit)))
            .collect();
        let mut found: Vec<usize> = library.hits.keys().copied().collect();
        found.sort_unstable();
        library.lines = found.into_iter().map(Line::Session).collect();
        let selected = selected
            .and_then(moved)
            .and_then(|to| library.lines.iter().position(|l| *l == Line::Session(to)));
        library.select(selected.unwrap_or(0));
    }

    // Starts the search inside over for the query, once typing pauses, over
    // the sessions the folder and agent leave. Matches stream in as files
    // are read, newest first; the rows found so far stay until the new
    // search starts, so they don't blink away on every key.
    fn search_library(&mut self, cx: &mut Context<Workspace>) {
        let known = self.known();
        let Some(Overlay::Library(library)) = &mut self.overlay else {
            return;
        };
        let typed = library.query(cx);
        let query = filter::plain(&typed);
        let words = known.filter(&typed);
        let edited = library.file.as_ref().and_then(FileLookup::found);
        let facts = known.facts(&self.kennel.home, &self.cut_left, edited.as_deref());
        let list = self.sessions.as_deref().unwrap_or_default();
        let (folder, agent) = (library.folder.clone(), library.agent);
        let shelf = &self.shelf;
        let places: Vec<usize> = (0..list.len())
            .filter(|&i| {
                folder
                    .as_deref()
                    .is_none_or(|f| f == shelf.project(&list[i].cwd))
            })
            .filter(|&i| agent.is_none_or(|a| a == list[i].provider))
            .filter(|&i| filter::keeps(&words, &list[i], &facts))
            .collect();
        if search::needle(&query).is_none() || places.is_empty() {
            library.search = None;
            library.not_busy();
            library.lines.clear();
            library.hits.clear();
            library.end = End::All;
            library.select(0);
            return;
        }
        let targets: Vec<_> = places
            .iter()
            .map(|&i| (list[i].provider, list[i].path.clone()))
            .collect();
        let index = library.index.clone();
        library.searching = true;
        library.busy_since = None;
        library.busy_wake = None;
        library.chosen = false;
        // The task belongs to the page: typing over the search or closing
        // the page drops it, and with it `_stop`, which stops the reading.
        library.search = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(DEBOUNCE).await;
            let stop = Arc::new(AtomicBool::new(false));
            let _stop = Stop(stop.clone());
            let (found, hits) = async_channel::unbounded();
            let work = cx.background_spawn(async move {
                search::search(&targets, &query, &index, &stop, &|at, hit| {
                    let _ = found.send_blocking((places[at], hit));
                })
            });
            let _ = this.update(cx, |this, cx| {
                if let Some(Overlay::Library(library)) = &mut this.overlay {
                    library.busy_since = Some(Instant::now());
                    library.busy_wake = Some(cx.spawn(async |this, cx| {
                        cx.background_executor().timer(BUSY_DELAY).await;
                        this.update(cx, |_, cx| cx.notify()).ok();
                    }));
                }
            });
            // The last query's lines stay until the first sessions found
            // replace them in one frame, or the search ends with none: never
            // an empty page between.
            let mut stale = true;
            let clear = |this: &mut Workspace| {
                if let Some(Overlay::Library(library)) = &mut this.overlay {
                    library.lines.clear();
                    library.hits.clear();
                    library.end = End::All;
                }
            };
            while let Ok(first) = hits.recv().await {
                let batch: Vec<(usize, Hit)> = iter::once(first)
                    .chain(iter::from_fn(|| hits.try_recv().ok()))
                    .collect();
                let fresh = std::mem::take(&mut stale);
                let _ = this.update(cx, |this, cx| {
                    if fresh {
                        clear(this);
                    }
                    this.add_library_hits(batch);
                    cx.notify();
                });
            }
            let end = work.await;
            let _ = this.update(cx, |this, cx| {
                if stale {
                    clear(this);
                }
                if let Some(Overlay::Library(library)) = &mut this.overlay {
                    library.not_busy();
                    library.end = end;
                }
                cx.notify();
            });
        }));
    }

    // Found sessions go in by their place in the list, newest first. The
    // selection stays on the newest match, or once moved by hand (or kept
    // from before the search), on its session.
    fn add_library_hits(&mut self, batch: Vec<(usize, Hit)>) {
        let Some(Overlay::Library(library)) = &mut self.overlay else {
            return;
        };
        let list = self.sessions.as_deref().unwrap_or_default();
        let on = library.selected_session().filter(|_| library.chosen);
        for (i, hit) in batch {
            if library.hits.insert(i, hit).is_none() {
                let at = library
                    .lines
                    .partition_point(|line| line.session().is_some_and(|m| m < i));
                library.lines.insert(at, Line::Session(i));
            }
        }
        let place = |want: &dyn Fn(usize) -> bool| {
            library
                .lines
                .iter()
                .position(|line| line.session().is_some_and(want))
        };
        let kept = library
            .keep
            .as_ref()
            .and_then(|id| place(&|i| list.get(i).is_some_and(|s| s.id == *id)));
        let at = on.and_then(|on| place(&|i| i == on)).or(kept).unwrap_or(0);
        library.select(at);
    }

    pub(super) fn library_inside(&mut self, window: &mut Window, cx: &mut Context<Workspace>) {
        let Some(Overlay::Library(library)) = &mut self.overlay else {
            return;
        };
        library.inside = !library.inside;
        let placeholder = if library.inside { INSIDE } else { TITLES };
        let query = library.query.clone();
        query.update(cx, |query, cx| {
            query.set_placeholder(placeholder, window, cx)
        });
        self.refilter_library(cx);
        cx.notify();
    }

    // The page on `view`, or with None on the next one. Leaving the usage
    // view stops its reading and lets go of what it read.
    pub(super) fn library_view(&mut self, view: Option<View>, cx: &mut Context<Workspace>) {
        if let Some(Overlay::Library(library)) = &mut self.overlay {
            library.view = view.unwrap_or(library.view.next());
            if library.view != View::Usage {
                library.usage = Usage {
                    days: library.usage.days,
                    ..Usage::default()
                };
            }
            self.shelf.view = library.view;
        }
        self.refilter_library(cx);
        cx.notify();
    }

    // Narrows the list to the selected session's folder, or back to every
    // folder.
    fn library_folder(&mut self, cx: &mut Context<Workspace>) {
        let list = self.sessions.as_deref().unwrap_or_default();
        if let Some(Overlay::Library(library)) = &mut self.overlay {
            library.folder = match (&library.folder, library.lines.get(library.selected)) {
                (Some(_), _) => None,
                (None, Some(Line::Session(i))) => list
                    .get(*i)
                    .map(|s| self.shelf.project(&s.cwd).to_path_buf()),
                (None, Some(Line::More { folder, .. })) => Some(folder.clone()),
                (None, _) => None,
            };
        }
        self.refilter_library(cx);
        cx.notify();
    }

    // A project's "N more" line: every session in it, the selection on the
    // first one not listed before.
    fn library_more(&mut self, at: usize, cx: &mut Context<Workspace>) {
        let list = self.sessions.as_deref().unwrap_or_default();
        if let Some(Overlay::Library(library)) = &mut self.overlay
            && let Some(Line::More { folder, next, .. }) = library.lines.get(at)
        {
            library.keep = list.get(*next).map(|s| s.id.clone());
            library.folder = Some(folder.clone());
        }
        self.refilter_library(cx);
        cx.notify();
    }

    // Every agent, then claude only, then codex only.
    fn library_agent(&mut self, agent: Option<Option<Provider>>, cx: &mut Context<Workspace>) {
        if let Some(Overlay::Library(library)) = &mut self.overlay {
            library.agent = agent.unwrap_or(match library.agent {
                None => Some(Provider::Claude),
                Some(Provider::Claude) => Some(Provider::Codex),
                Some(_) => None,
            });
        }
        self.refilter_library(cx);
        cx.notify();
    }

    // Esc clears what was typed, then what the list is narrowed to, then
    // closes. False when there was nothing left to clear.
    pub(super) fn library_escape(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> bool {
        let Some(Overlay::Library(library)) = &mut self.overlay else {
            return false;
        };
        if library.copies.take().is_some() {
            cx.notify();
            return true;
        }
        if !library.query(cx).is_empty() {
            let query = library.query.clone();
            query.update(cx, |query, cx| query.set_value("", window, cx));
            // Setting the value is not typing: no change event comes.
            self.refilter_library(cx);
            cx.notify();
            return true;
        }
        if library.folder.is_some() || library.agent.is_some() {
            library.folder = None;
            library.agent = None;
            self.refilter_library(cx);
            cx.notify();
            return true;
        }
        false
    }

    // Enter opens the selected session in a tab, or goes to the tab it is
    // open in; a session another terminal may still be writing asks first.
    pub(super) fn submit_library(
        &mut self,
        library: Box<Library>,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        // Enter in the copies' menu copies what its lit line says.
        if let Some(lit) = library.copies {
            self.overlay = Some(Overlay::Library(library));
            match lit {
                Some(at) => self.copy_from_menu(at, cx),
                None => self.shut_copies(cx),
            }
            return;
        }
        let session = library
            .selected_session()
            .and_then(|i| self.sessions.as_ref()?.get(i).cloned());
        let Some(session) = session else {
            let selected = library.selected;
            self.overlay = Some(Overlay::Library(library));
            self.library_more(selected, cx);
            return;
        };
        let had = self.kennel.tab_for(&session).is_some();
        // Looked at again here, not taken from the shelf: the folder may be
        // back by now.
        if !had && !session.cwd.is_dir() {
            self.overlay = Some(Overlay::Library(library));
            let folder = tilde(&session.cwd, &self.kennel.home);
            self.toast(format!("{folder} isn't there any more"), false, cx);
            return;
        }
        self.overlay = Some(Overlay::Library(library));
        self.close_overlay(window, cx);
        // A tab that already had it may be asleep: enter wakes it too. A new
        // one starts by itself, and one whose start failed is not tried
        // again at once.
        let then = move |this: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>| {
            if let Some(tab) = this.kennel.tab().filter(|tab| had && !tab.awake()) {
                let id = tab.id;
                this.wake(id, window, cx);
            }
            this.locate_active();
        };
        self.open_looked(session, Some(Box::new(then)), window, cx);
    }

    // What enter does for a session: open it in a new tab, go to the tab it
    // is open in, or wake that tab.
    fn enter_label(&self, s: &Session) -> &'static str {
        match self
            .kennel
            .with_session(&s.id)
            .and_then(|at| self.kennel.tabs.get(at))
        {
            Some(tab) if tab.awake() => "Go to tab",
            Some(_) => "Wake its tab",
            None => "Open in a tab",
        }
    }

    // Which transcripts to read next: the selected session's, then those of
    // the rows in view. One reader at a time works through them.
    fn want_facts(&mut self, cx: &mut Context<Workspace>) {
        let Some(Overlay::Library(library)) = &mut self.overlay else {
            return;
        };
        let list = self.sessions.as_deref().unwrap_or_default();
        let shelf = &self.shelf;
        let selected = library.selected_session();
        let shown = library
            .visible
            .clone()
            .filter_map(|ix| library.lines.get(ix)?.session());
        let mut wanted: Vec<Want> = Vec::new();
        for i in selected.into_iter().chain(shown) {
            let Some(s) = list.get(i) else {
                continue;
            };
            let is_selected = Some(i) == selected;
            if !shelf.settled(s, is_selected) && !wanted.iter().any(|w| w.path == s.path) {
                wanted.push(Want::of(s, !is_selected));
            }
        }
        let empty = wanted.is_empty();
        {
            let mut wants = library.wants.lock().unwrap_or_else(PoisonError::into_inner);
            // A read no longer wanted, such as a long one for a row the
            // selection moved past, gives way to what is.
            if let Some(reading) = wants.reading()
                && !wanted.iter().any(|w| w.path == *reading)
            {
                wants.skip();
            }
            let reading = wants.reading().cloned();
            wanted.retain(|w| Some(&w.path) != reading.as_ref());
            wants.list = wanted;
        }
        if empty || library.reader.is_some() {
            return;
        }
        let wants = library.wants.clone();
        let stop = library.stop.0.clone();
        library.reader = Some(cx.spawn(async move |this, cx| {
            loop {
                if stop.load(Ordering::Relaxed) {
                    return;
                }
                let next = {
                    let mut wants = wants.lock().unwrap_or_else(PoisonError::into_inner);
                    let next = (!wants.list.is_empty()).then(|| wants.list.remove(0));
                    let skip = Arc::new(AtomicBool::new(false));
                    wants.reading = next.as_ref().map(|w| (w.path.clone(), skip.clone()));
                    next.map(|next| (next, skip))
                };
                let Some((want, skip)) = next else {
                    break;
                };
                let read = want.clone();
                let known = cx.background_spawn(async move { read.read(&skip) }).await;
                // Stopped part way: nothing is kept, and the next one is
                // read unless the page has closed.
                let Some((known, folder_gone)) = known else {
                    continue;
                };
                let _ = this.update(cx, |this, cx| {
                    this.shelf.put(&want, known, folder_gone);
                    cx.notify();
                });
            }
            let _ = this.update(cx, |this, cx| {
                if let Some(Overlay::Library(library)) = &mut this.overlay {
                    library.reader = None;
                    library
                        .wants
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .reading = None;
                }
                cx.notify();
            });
        }));
    }

    // The selected claude session's chain through /clear, read off the UI
    // thread once per transcript and time written. A read goes through the
    // tail of every transcript in the project folder, so it starts only once
    // the selection rests for DEBOUNCE: holding an arrow key starts one, for
    // where it stops, since selecting another session drops the wait.
    fn want_chain(&mut self, s: &Session, cx: &mut Context<Workspace>) {
        let Some(Overlay::Library(library)) = &mut self.overlay else {
            return;
        };
        let reading = library.chain_read.as_ref().map(|(path, _)| path);
        if s.provider != Provider::Claude
            || self.shelf.chain(s).is_some()
            || reading == Some(&s.path)
        {
            return;
        }
        let (path, modified) = (s.path.clone(), s.modified);
        let read = path.clone();
        let task = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(DEBOUNCE).await;
            let (from, into) = cx
                .background_spawn(async move { launch::claude_around(&read) })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.shelf.chains.len() >= SHELVED {
                    this.shelf.chains.clear();
                }
                let chain = Chain { from, into };
                this.shelf.chains.insert(path, (modified, chain));
                if let Some(Overlay::Library(library)) = &mut this.overlay {
                    library.chain_read = None;
                }
                cx.notify();
            });
        });
        library.chain_read = Some((s.path.clone(), task));
    }

    // A "Continued from" or "Continued in" link: the selection moves to
    // that session, its project's whole list shown if it was folded away,
    // and a search or agent that hid it cleared.
    fn library_goto(&mut self, id: &str, window: &mut Window, cx: &mut Context<Workspace>) {
        let list = self.sessions.as_deref().unwrap_or_default();
        let Some(at) = list.iter().position(|s| s.id == id) else {
            return;
        };
        let project = self.shelf.project(&list[at].cwd).to_path_buf();
        let Some(Overlay::Library(library)) = &mut self.overlay else {
            return;
        };
        library.chosen = true;
        if let Some(line) = library.lines.iter().position(|l| *l == Line::Session(at)) {
            library.keep = None;
            library.select(line);
            cx.notify();
            return;
        }
        let query = library.query.clone();
        if !library.query(cx).is_empty() {
            // Setting the value is not typing: no change event comes.
            query.update(cx, |query, cx| query.set_value("", window, cx));
        }
        if library.inside {
            library.inside = false;
            query.update(cx, |query, cx| query.set_placeholder(TITLES, window, cx));
        }
        library.agent = None;
        library.folder = Some(project);
        library.keep = Some(id.to_string());
        self.refilter_library(cx);
        cx.notify();
    }

    pub(super) fn library_keys(&self, el: Div, cx: &mut Context<Workspace>) -> Div {
        self.session_keys(el, cx)
            .on_action(cx.listener(|this, _: &ByDay, _, cx| this.library_view(None, cx)))
            .on_action(cx.listener(|this, _: &ThisFolder, _, cx| this.library_folder(cx)))
            .on_action(cx.listener(|this, _: &NextAgent, _, cx| this.library_agent(None, cx)))
            .on_action(cx.listener(|this, _: &NextSpan, _, cx| this.library_span(cx)))
    }

    // The usage view's next choice of days, 7, 14, 30 and round again; from
    // another view, the usage view itself.
    fn library_span(&mut self, cx: &mut Context<Workspace>) {
        let Some(Overlay::Library(library)) = &self.overlay else {
            return;
        };
        if library.view != View::Usage {
            return self.library_view(Some(View::Usage), cx);
        }
        let next = USAGE_DAYS
            .iter()
            .position(|d| *d == library.usage.days)
            .map_or(0, |n| (n + 1) % USAGE_DAYS.len());
        self.library_usage_days(USAGE_DAYS[next], cx);
    }

    pub(super) fn render_library(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> AnyElement {
        let t = theme::tokens(cx).clone();
        let viewport = window.viewport_size();
        let width = modal_width(WIDTH, window);
        let height = sheet_height(viewport);
        let detail_width = (width * DETAIL_SHARE).clamp(px(DETAIL_MIN), px(DETAIL_MAX));
        let list_width = width - detail_width - px(1.);
        let scanning = self.scanning;
        let first_scan = self.sessions.is_none();
        let listed = matches!(&self.overlay, Some(Overlay::Library(l)) if !l.lines.is_empty());
        let detail = listed.then(|| self.library_detail(detail_width, &t, cx));
        let Some(Overlay::Library(library)) = &self.overlay else {
            return Empty.into_any_element();
        };
        let (view, agent) = (library.view, library.agent);
        let usage = (view == View::Usage && !library.inside).then_some(library.usage.days);
        let slides = [
            self.slide(SlideKey::LibraryView, Some(view as usize), window, cx),
            self.slide(
                SlideKey::LibraryAgent,
                AGENTS.iter().position(|(a, _)| *a == agent),
                window,
                cx,
            ),
        ];
        let days_slide = usage.map(|days| {
            let chosen = USAGE_DAYS.iter().position(|d| *d == days);
            self.slide(SlideKey::UsageDays, chosen, window, cx)
        });
        let Some(Overlay::Library(library)) = &self.overlay else {
            return Empty.into_any_element();
        };
        let busy = (scanning && !first_scan)
            || library.busy_shown()
            || library.usage.reading.is_some()
            || library.reading_file().is_some();
        let query = library.query(cx);
        let words = self.known().filter(&query);
        let chips = self.filter_chips(&words, Owner::Library, cx);
        let Some(Overlay::Library(library)) = &self.overlay else {
            return Empty.into_any_element();
        };
        let header = self.library_header(library, busy, &t, cx);
        // With no sessions at all there is nothing to group or narrow: the
        // views and agents stay out until there is.
        let none = self.sessions.as_ref().is_some_and(Vec::is_empty);
        let toolbar =
            (!none).then(|| self.library_toolbar(library, &slides, days_slide.as_ref(), &t, cx));
        let strip = days_slide
            .filter(|_| !none)
            .map(|_| usage_strip(&library.usage, &t));
        let body = if let Some(detail) = detail {
            let list = uniform_list(
                "library",
                library.lines.len(),
                cx.processor(move |this, range: Range<usize>, window, cx| {
                    this.library_rows(range, list_width, window, cx)
                }),
            )
            .track_scroll(&library.scroll)
            .size_full();
            div()
                .flex()
                .flex_1()
                .min_h_0()
                .child(
                    div()
                        .id("library-list")
                        .list_box("Sessions")
                        .relative()
                        .w(list_width)
                        .h_full()
                        .p(px(LIST_PAD))
                        .child(super::scroll::elastic(
                            "library-band-4",
                            &library.scroll,
                            list,
                        ))
                        .vertical_scrollbar(&library.scroll),
                )
                .child(divider(true, &t))
                .child(detail)
                .into_any_element()
        } else {
            div()
                .flex()
                .flex_1()
                .items_center()
                .justify_center()
                .child(self.library_empty(&query, &t, cx))
                .into_any_element()
        };
        let footer = self.library_footer(&query, &t);
        // While the copies' menu is open, a press anywhere else on the page
        // only shuts it, as with a menu. The menu is drawn later, above it.
        let catcher = library.copies.is_some().then(|| {
            div()
                .id("library-copies-catcher")
                .absolute()
                .inset_0()
                .occlude()
                .on_any_mouse_down(cx.listener(|this, _, _, cx| {
                    this.shut_copies(cx);
                    cx.stop_propagation();
                }))
        });
        let content = div()
            .relative()
            .flex()
            .flex_col()
            .w(width)
            .h(height)
            .child(header)
            .children(chips)
            .children(toolbar)
            .child(divider(false, &t))
            .children(strip)
            .child(body)
            .children(footer)
            .children(catcher);
        self.library_keys(content, cx).into_any_element()
    }

    // The page's top: the search, and by it what it narrows to and what it
    // searches, titles or what was said inside.
    fn library_header(
        &self,
        library: &Library,
        busy: bool,
        t: &Tokens,
        cx: &mut Context<Workspace>,
    ) -> Div {
        let spinner = busy.then(|| marks::spinner(t.text_muted).into_any_element());
        // Narrowed to a project: its name, a click away from every project.
        let folder = library.folder.as_ref().map(|folder| {
            let name = folder.file_name().map_or_else(
                || tilde(folder, &self.kennel.home),
                |n| n.to_string_lossy().into_owned(),
            );
            let label = format!("{name}, show every project");
            chip_sm("library-folder", label, t)
                .child(icon(IconName::Folder.path(), ICON_SM, t.text_muted))
                .child(name)
                .child(icon("icons/close.svg", ICON_SM, t.text_muted))
                .tooltip(action_tooltip("Every project", "library-folder"))
                .tooltip_show_delay(tooltip_delay())
                .on_click(cx.listener(|this, _, _, cx| this.library_folder(cx)))
                .into_any_element()
        });
        // What the field searches, by the field: lit while it searches what
        // was said, a click (or tab) back to titles.
        let tip = if library.inside {
            "Search titles and folders again"
        } else {
            INSIDE
        };
        let inside = scope_toggle(
            "library-scope",
            IconName::FileText.path(),
            "Search inside",
            library.inside,
            t,
        )
        .tooltip(tooltip(tip, Some("tab")))
        .tooltip_show_delay(tooltip_delay())
        .on_click(cx.listener(|this, _, window, cx| this.library_inside(window, cx)))
        .into_any_element();
        let right = spinner.into_iter().chain(folder).chain([inside]);
        search_row(&library.query, "Search sessions", right, t)
    }

    // Under the search: how the list is grouped (and in the usage view how
    // far back it goes) on the left, which agent's sessions on the right.
    fn library_toolbar(
        &self,
        library: &Library,
        [views_slide, agents_slide]: &[Slide; 2],
        days_slide: Option<&Slide>,
        t: &Tokens,
        cx: &mut Context<Workspace>,
    ) -> Div {
        let view = library.view;
        let views = segmented(
            VIEWS.map(|(v, label)| {
                segment(("library-view", v as usize), label, None, v == view, t)
                    .tooltip(action_tooltip(
                        "By project, by day or usage",
                        "library-days",
                    ))
                    .tooltip_show_delay(tooltip_delay())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let now = matches!(&this.overlay, Some(Overlay::Library(l)) if l.view == v);
                        if !now {
                            this.library_view(Some(v), cx);
                        }
                    }))
            }),
            views_slide,
            t,
        );
        let agent = library.agent;
        let agents = segmented(
            AGENTS.into_iter().enumerate().map(|(n, (a, label))| {
                let mark = a.map(|p| {
                    marks::provider_at(p, ICON_SM, t.text_secondary, t).into_any_element()
                });
                segment(("library-agent", n), label, mark, a == agent, t)
                    .tooltip(action_tooltip("One agent, or every one", "library-agent"))
                    .tooltip_show_delay(tooltip_delay())
                    .on_click(cx.listener(move |this, _, _, cx| this.library_agent(Some(a), cx)))
            }),
            agents_slide,
            t,
        );
        // Searching inside lists matches newest first, in no groups, so the
        // view's switch gives way to a line that says so.
        let left = if library.inside {
            div()
                .typ(Type::Small)
                .text_color(t.text_muted)
                .child("Matches in every project, newest first")
                .into_any_element()
        } else {
            views.into_any_element()
        };
        let days = days_slide.map(|slide| days_choice(&library.usage, slide, t, cx));
        div()
            .flex()
            .flex_none()
            .flex_wrap()
            .items_center()
            .gap(px(S8))
            .px(px(ROW_X))
            .pb(px(S12))
            .child(left)
            .children(days)
            .child(div().flex_1())
            .child(agents)
    }

    // What the page says with nothing to list: why, and what to do next.
    fn library_empty(&self, query: &str, t: &Tokens, cx: &mut Context<Workspace>) -> AnyElement {
        let Some(Overlay::Library(library)) = &self.overlay else {
            return Empty.into_any_element();
        };
        let query = query.trim();
        if self.sessions.is_none() {
            return loading_state(picker::LOOKING, Some(picker::LOOKING_LINE), t)
                .into_any_element();
        }
        if let Some(reading) = library.reading_file() {
            return busy_line(reading, true, t).into_any_element();
        }
        let inside_icon = IconName::FileText.path();
        let narrowed = library.folder.is_some() || library.agent.is_some();
        // No session on this computer yet: what the page is for, and the
        // one thing to do about it, a new tab, its key in the tooltip.
        let none = self.sessions.as_ref().is_some_and(Vec::is_empty);
        if none && query.is_empty() && !library.inside {
            let new_tab = key_button(
                "library-new-tab",
                "New tab",
                &keys::first("new-tab").unwrap_or_default(),
                Kind::Primary,
                t,
            )
            .mt(px(S16))
            .on_click(cx.listener(|this, _, window, cx| {
                this.close_overlay(window, cx);
                this.open_new_tab(window, cx);
            }));
            return empty_state(assets::HISTORY, picker::NO_SESSIONS, "", t)
                .child(new_tab)
                .into_any_element();
        }
        if library.view == View::Usage && !library.inside {
            let days = library.usage.days;
            if library.usage.history.is_none() {
                let title = format!("Reading the last {days} days of token counts…");
                return loading_state(title, None, t).into_any_element();
            }
            // The strip over the list already says the figures are
            // estimated, so the empty page doesn't say it again.
            if query.is_empty() && !narrowed {
                return empty_state(
                    "icons/chart-column.svg",
                    format!("No token counts in the last {days} days"),
                    "",
                    t,
                )
                .into_any_element();
            }
        }
        let said = filter::plain(query);
        let said = said.trim();
        let (path, title, line): (SharedString, String, String) =
            if library.inside && said.is_empty() {
                (
                    inside_icon,
                    "Search inside every session".into(),
                    "Type a word from the conversation".into(),
                )
            } else if library.inside && library.searching {
                let count = self.sessions.as_ref().map_or(0, Vec::len);
                (
                    inside_icon,
                    format!("Searching {count} sessions…"),
                    "Tool output and thinking are left out".into(),
                )
            } else if library.inside {
                (
                    inside_icon,
                    format!("Nothing said matches {}", quoted(said)),
                    picker::searched(library.end),
                )
            } else if library.file.is_some() {
                (
                    IconName::Search.path(),
                    format!("No session matches {}", quoted(query)),
                    "file: reads the sessions that worked in or around its folder".into(),
                )
            } else if !query.is_empty() {
                let line = if narrowed {
                    "In this folder and agent. esc twice shows every session"
                } else {
                    "tab searches inside every session"
                };
                // Only titles and folders were searched: a session may still
                // say it inside.
                (
                    IconName::Search.path(),
                    format!("No title or folder has {}", quoted(query)),
                    line.into(),
                )
            } else if narrowed {
                (
                    IconName::Search.path(),
                    "No sessions here".into(),
                    "esc shows every session".into(),
                )
            } else {
                (
                    "icons/inbox.svg".into(),
                    picker::NO_SESSIONS.into(),
                    picker::no_sessions_line(),
                )
            };
        empty_state(path, title, line, t).into_any_element()
    }

    fn library_rows(
        &mut self,
        range: Range<usize>,
        list_width: Pixels,
        _: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> Vec<AnyElement> {
        let t = theme::tokens(cx).clone();
        if let Some(Overlay::Library(library)) = &mut self.overlay {
            library.visible = range.clone();
        }
        self.want_facts(cx);
        let Some(Overlay::Library(library)) = self.listed_overlay() else {
            return Vec::new();
        };
        let list = self.sessions.as_deref().unwrap_or_default();
        let home = &self.kennel.home;
        let now = SystemTime::now();
        let inside = library.inside;
        let words: Vec<String> = match inside {
            true => Vec::new(),
            false => filter::parse(&library.query(cx)).words,
        };
        let edited = library.file.as_ref().and_then(FileLookup::found);
        let inner = list_width - px(2. * (LIST_PAD + INSET_X));
        let lengths = inner >= px(LENGTH_FROM);
        let by_day = library.view == View::Days && !inside;
        let usage = library.view == View::Usage && !inside;
        let folders = library.view == View::Days || inside;
        let folder_chars = ((FOLDER - S8) / MONO_AVG).floor() as usize;
        let today = local_day(now);
        // A row starts with its agent's mark only while the list can hold
        // more than one agent's sessions: otherwise the same mark down every
        // row says nothing.
        let mixed = library.agent.is_none()
            && list
                .first()
                .is_some_and(|first| list.iter().any(|s| s.provider != first.provider));
        range
            .filter_map(|ix| {
                let line = library.lines.get(ix)?;
                let selected = ix == library.selected;
                let i = match line {
                    Line::Heading { title, path, count } => {
                        return Some(
                            heading(title, path.as_deref(), *count, list_width, &t)
                                .into_any_element(),
                        );
                    }
                    Line::Spent {
                        title,
                        path,
                        share,
                        days,
                        ..
                    } => {
                        return Some(
                            spent_heading(title, path.as_deref(), *share, days, &t)
                                .into_any_element(),
                        );
                    }
                    Line::More { folder, count, .. } => {
                        let name = folder_name(folder, home);
                        return Some(
                            more_row(*count, &name, mixed, selected, &t)
                                .id(("library-row", ix))
                                .option(selected)
                                .on_click(
                                    cx.listener(move |this, _, _, cx| this.library_more(ix, cx)),
                                )
                                .into_any_element(),
                        );
                    }
                    Line::Session(i) => *i,
                };
                let s = list.get(i)?;
                // In the day view the groups are calendar days, so the time
                // reads as one too.
                let when = match (by_day, today, local_day(s.modified)) {
                    (true, Some(today), Some(day)) => day_stamp(s.modified, today - day),
                    _ => age(s.modified, now),
                };
                // Under a project's heading, where in the project it ran
                // when that is not the project's own folder. In the usage
                // view an account's heading says whose it is.
                let spent = usage.then(|| library.usage.rows.get(&i).copied());
                let folder = if folders {
                    Some(folder_name(&s.cwd, home))
                } else {
                    within(&s.cwd, self.shelf.project(&s.cwd), home)
                };
                let open = self
                    .kennel
                    .with_session(&s.id)
                    .and_then(|at| self.kennel.tabs.get(at))
                    .map(Shape::of);
                let facts = self.shelf.facts(s);
                let row = Row {
                    label: self.kennel.label(s).to_string(),
                    provider: mixed.then_some(s.provider),
                    folder: folder.map(|name| start(&name, folder_chars)),
                    // Beside its share, the model calls it made in the same
                    // days, not the turns of its whole life.
                    length: match spent {
                        Some(spent) => Some(spent.map(|s| calls(s.calls)).unwrap_or_default()),
                        None => lengths.then(|| facts.map(length).unwrap_or_default()),
                    },
                    share: spent.map(|s| s.map(|s| spend::percent(s.share)).unwrap_or_default()),
                    age: when,
                    age_width: if by_day { AGE_DAYS } else { AGE },
                    open,
                    live: open.is_none() && s.is_live(),
                    gone: open.is_none() && self.shelf.folder_gone(s),
                    unknown: edited.as_ref().is_some_and(|e| e.unknown(s)),
                    archived: s.archived(),
                    hit: library.hits.get(&i).filter(|_| inside),
                    words: &words,
                    selected,
                };
                Some(
                    row.render(&t)
                        .id(("library-row", ix))
                        .option(selected)
                        .on_click(cx.listener(move |this, e: &ClickEvent, window, cx| {
                            if let Some(Overlay::Library(library)) = &mut this.overlay {
                                library.keep = None;
                                library.chosen = true;
                                library.selected = ix;
                                cx.notify();
                            }
                            if e.click_count() == 2
                                && let Some(Overlay::Library(library)) = this.overlay.take()
                            {
                                this.submit_library(library, window, cx);
                            }
                        }))
                        .into_any_element(),
                )
            })
            .collect()
    }

    // The selected session: what it is, the way to open it, and what it
    // did, once its transcript has been read.
    fn library_detail(
        &mut self,
        width: Pixels,
        t: &Tokens,
        cx: &mut Context<Workspace>,
    ) -> AnyElement {
        let selected = match &self.overlay {
            Some(Overlay::Library(library)) => library
                .selected_session()
                .and_then(|i| self.sessions.as_ref()?.get(i).cloned()),
            _ => None,
        };
        if let Some(s) = &selected {
            self.want_chain(s, cx);
        }
        let list = self.sessions.as_deref().unwrap_or_default();
        let Some(Overlay::Library(library)) = &mut self.overlay else {
            return Empty.into_any_element();
        };
        let at = library.selected;
        if let Some(Line::More { folder, count, .. }) = library.lines.get(at) {
            let all = key_button("library-more", "Show all", "enter", Kind::Primary, t)
                .on_click(cx.listener(move |this, _, _, cx| this.library_more(at, cx)));
            return more_detail(folder, *count, &self.kennel.home, width, all, t)
                .into_any_element();
        }
        let Some(s) = library.selected_session().and_then(|i| list.get(i)) else {
            return div().w(width).into_any_element();
        };
        if library.detail_for.as_ref() != Some(&s.path) {
            library.detail_for = Some(s.path.clone());
            library.detail_scroll.set_offset(point(px(0.), px(0.)));
        }
        let scroll = library.detail_scroll.clone();
        let home = &self.kennel.home;
        let now = SystemTime::now();
        let tab = self
            .kennel
            .with_session(&s.id)
            .and_then(|at| self.kennel.tabs.get(at));
        let gone = tab.is_none() && self.shelf.folder_gone(s);
        let agent = s.provider.label();
        // Most titles are the first prompt cut short: then the title is the
        // whole prompt, up to three lines, and it isn't said twice below.
        let label = self.kennel.label(s);
        let title_text = self
            .shelf
            .facts(s)
            .and_then(|f| whole_title(label, s, f))
            .unwrap_or(label);
        // Clamped text hides its overflow, which would let the scrolling
        // column squeeze it to nothing: none of the blocks shrink.
        let title = div()
            .flex_1()
            .min_w_0()
            .typ(Type::Title)
            .text_color(t.text_primary)
            .line_clamp(3)
            .text_ellipsis()
            .child(title_text.to_string());
        // The ··· of copies at the title's end, level with its first line
        // and its glyph's edge on the column's. Laid over the title's room
        // rather than beside it, so the taller button doesn't push the
        // lines under the title down.
        let title_line = Type::Title.metrics().1;
        let copies = self
            .library_copies(t, cx)
            .absolute()
            .top(px((title_line - H_CTRL_SM) / 2.))
            .right(px(-(H_CTRL_SM - ICON) / 2.));
        let title = div()
            .relative()
            .flex_none()
            .flex()
            .child(title.pr(px(ICON + S8)))
            .child(copies);
        // How many turns it ran, once its transcript is read, after the
        // folder: what, where and how long, on one line.
        let turned = self.shelf.facts(s).map(turns);
        let chars = meta_path_chars(width, agent, turned.as_deref(), gone);
        let meta = div()
            .mt(px(S4))
            .flex()
            .items_center()
            .gap(px(S6))
            .typ(Type::Small)
            .text_color(t.text_muted)
            .child(marks::provider_at(s.provider, ICON_SM, t.text_secondary, t))
            .child(agent)
            .child("·")
            .child(shortened_path(
                "library-detail-folder",
                &tilde(&s.cwd, home),
                chars,
                t,
            ))
            .when_some(turned, |el, turned| {
                el.child("·").child(div().flex_none().child(turned))
            })
            .when(gone, |el| el.child(badge(FOLDER_GONE, Tone::Neutral, t)));
        let label = self.enter_label(s);
        // A session whose folder is gone can't start there: no button
        // offers to, and the pane says why.
        let button = (!gone).then(|| {
            key_button("library-open", label, "enter", Kind::Primary, t).on_click(cx.listener(
                |this, _, window, cx| {
                    if let Some(Overlay::Library(library)) = this.overlay.take() {
                        this.submit_library(library, window, cx);
                    }
                },
            ))
        });
        let gone_note = gone.then(|| note("Its folder isn't there any more, so it can't start", t));
        // The tab it is open in, as the sidebar marks it.
        let state = tab.map(|tab| {
            div()
                .flex()
                .items_center()
                .gap(px(S6))
                .typ(Type::Small)
                .text_color(t.text_secondary)
                .child(marks::status(Shape::of(tab), t))
                .child(Shape::describe(tab))
        });
        // Beside opening it, the other ways to go on from it: a fork (a
        // claude session's) and continuing in another agent or account,
        // both needing the folder. Under them, what can be copied, as one
        // group.
        let fork = (s.provider == Provider::Claude && !gone).then(|| {
            button_sized("library-fork", "Fork", Kind::Secondary, Size::Md, t)
                .tooltip(action_tooltip("Fork into a new tab", "session-fork"))
                .tooltip_show_delay(tooltip_delay())
                .on_click(cx.listener(|this, _, window, cx| {
                    if let Some(session) = this.highlighted_session() {
                        this.ask_fork(session, window, cx);
                    }
                }))
        });
        let hand_off =
            (!gone && s.provider != Provider::Shell).then(|| self.hand_off_button(t, cx));
        let actions = div()
            .mt(px(S16))
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(S8))
            .children(button)
            .children(fork)
            .children(hand_off)
            .children(gone_note);
        let more = state.map(|state| div().mt(px(S12)).child(state));
        let chain = self.chain_links(s, list, t, cx);
        let known = self.shelf.get(s).cloned();
        let said = match known {
            Some(Known::Read(facts, there)) => self.facts_blocks(s, &facts, &there, now, t, cx),
            Some(Known::Unreadable) => vec![
                note(
                    "Couldn't read this session's transcript. It may have moved or been cleaned up.",
                    t,
                )
                .into_any_element(),
            ],
            Some(Known::Big) | None => vec![
                busy_line("Reading the transcript…", true, t)
                    .mt(px(S24))
                    .into_any_element(),
            ],
        };
        div()
            .relative()
            .flex_none()
            .w(width)
            .h_full()
            .bg(t.bg_chrome)
            .child(super::scroll::elastic(
                "library-detail-band",
                &scroll,
                div()
                    .id("library-detail")
                    .size_full()
                    .flex()
                    .flex_col()
                    .px(px(S24))
                    .pt(px(S16))
                    .pb(px(S24))
                    .overflow_y_scroll()
                    .track_scroll(&scroll)
                    .child(title)
                    .child(meta)
                    .child(actions)
                    .children(more)
                    .children(chain)
                    .children(said),
            ))
            .vertical_scrollbar(&scroll)
            .into_any_element()
    }

    // The ··· button at the title's end and, while it is open, its menu
    // of what can be copied from the selected session: the agent's last
    // answer, the session's id and its transcript's path, each with its
    // key. A press opens it from the pointer, enter or space with its first
    // line lit, and enter or space then copies the lit line; a press
    // anywhere else shuts it (render_library).
    fn library_copies(&self, t: &Tokens, cx: &mut Context<Workspace>) -> Div {
        let Some(Overlay::Library(library)) = &self.overlay else {
            return div();
        };
        let open = library.copies;
        let button = icon_button_sized("library-copies", "icons/ellipsis.svg", "Copy", Size::Sm, t)
            .aria_expanded(open.is_some())
            .when(open.is_some(), |el| el.bg(t.hover))
            .tooltip(tooltip("Copy the answer, id or path", None))
            .tooltip_show_delay(tooltip_delay())
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.open_copies(None, cx);
                    cx.stop_propagation();
                }),
            )
            // Enter and space come here while the button has the keys, not
            // to submit_library: they open the menu, then copy the lit line.
            .on_click(cx.listener(|this, e: &ClickEvent, _, cx| {
                if !e.is_keyboard() {
                    return;
                }
                let open = match &this.overlay {
                    Some(Overlay::Library(library)) => library.copies,
                    _ => return,
                };
                match open {
                    Some(Some(at)) => this.copy_from_menu(at, cx),
                    Some(None) => this.shut_copies(cx),
                    None => this.open_copies(Some(0), cx),
                }
            }));
        let menu = open.map(|lit| {
            let lines = COPIES.iter().enumerate().map(|(at, &(label, path, key))| {
                copy_line(at, label, path, key, lit == Some(at), t)
                    .on_mouse_move(cx.listener(move |this, _, _, cx| {
                        if let Some(Overlay::Library(library)) = &mut this.overlay
                            && library.copies.is_some_and(|lit| lit != Some(at))
                        {
                            library.copies = Some(Some(at));
                            cx.notify();
                        }
                    }))
                    .on_click(cx.listener(move |this, _, _, cx| this.copy_from_menu(at, cx)))
            });
            // Under the button, their right edges together, as a pull-down
            // menu hangs, and moved in to stay in the window.
            div().absolute().top(px(H_CTRL_SM + S4)).right_0().child(
                deferred(
                    anchored()
                        .anchor(Anchor::TopRight)
                        .snap_to_window_with_margin(px(S8))
                        .child(
                            popover_surface(t)
                                .id("library-copies-menu")
                                .role(Role::Menu)
                                .aria_label("Copy")
                                .w(px(MENU_WIDTH))
                                .occlude()
                                .children(lines),
                        ),
                )
                .with_priority(1),
            )
        });
        div().relative().flex_none().child(button).children(menu)
    }

    // The copies' menu opens, with `lit` lit.
    fn open_copies(&mut self, lit: Option<usize>, cx: &mut Context<Workspace>) {
        if let Some(Overlay::Library(library)) = &mut self.overlay {
            library.copies = Some(lit);
            cx.notify();
        }
    }

    fn shut_copies(&mut self, cx: &mut Context<Workspace>) {
        if let Some(Overlay::Library(library)) = &mut self.overlay
            && library.copies.take().is_some()
        {
            cx.notify();
        }
    }

    // Line `at` of the copies' menu, picked: the menu shuts and the
    // selected session's answer, id or path goes onto the clipboard, as its
    // key would put it there.
    fn copy_from_menu(&mut self, at: usize, cx: &mut Context<Workspace>) {
        self.shut_copies(cx);
        let Some(session) = self.highlighted_session() else {
            return;
        };
        match at {
            0 => self.copy_session_answer(&session, cx),
            1 => self.copy_session_id(&session, cx),
            _ => self.copy_transcript_path(&session, cx),
        }
    }

    // "Continued from" the session before its /clear and "Continued in" the
    // one after, each a link that selects it. A session not on disk (the
    // one after a /clear before you typed in it) gets no line.
    fn chain_links(
        &self,
        s: &Session,
        list: &[Session],
        t: &Tokens,
        cx: &mut Context<Workspace>,
    ) -> Option<Div> {
        let chain = self.shelf.chain(s)?;
        let link = |words: &'static str, id: &Option<String>, cx: &mut Context<Workspace>| {
            let target = list.iter().find(|o| Some(&o.id) == id.as_ref())?;
            let title = self.kennel.label(target).to_string();
            let id = target.id.clone();
            let label = format!("{words} {title}");
            // Its fill hangs past the column so its words line up with it.
            Some(
                ghost_sm(
                    SharedString::from(format!("library-{words}")),
                    Role::Link,
                    label,
                    t,
                )
                .flex_shrink(1.)
                .min_w_0()
                .gap(px(S6))
                .mx(px(-S6))
                .child(div().flex_none().text_color(t.text_muted).child(words))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_color(t.accent_text)
                        .child(title),
                )
                .on_click(
                    cx.listener(move |this, _, window, cx| this.library_goto(&id, window, cx)),
                ),
            )
        };
        let from = link("Continued from", &chain.from, cx);
        let into = link("Continued in", &chain.into, cx);
        if from.is_none() && into.is_none() {
            return None;
        }
        Some(
            div()
                .mt(px(S12))
                .flex()
                .flex_col()
                .children(from)
                .children(into),
        )
    }

    // When it ran, what you asked first, how it ended, the files it changed
    // (a click on one that is still there shows who wrote its lines) and the
    // commands it ran.
    fn facts_blocks(
        &self,
        s: &Session,
        facts: &Facts,
        there: &[bool],
        now: SystemTime,
        t: &Tokens,
        cx: &mut Context<Workspace>,
    ) -> Vec<AnyElement> {
        let home = &self.kennel.home;
        let mut blocks = Vec::new();
        // Its turns are on the line under the title; how long it was worked
        // on and when it began are here, when there is either.
        let mut when: Vec<String> = worked(facts.active)
            .map(|time| format!("{time} of work"))
            .into_iter()
            .collect();
        if let Some(started) = facts.started.and_then(|at| u64::try_from(at).ok()) {
            when.push(format!(
                "Started {}",
                clock(UNIX_EPOCH + Duration::from_secs(started), now)
            ));
        }
        if !when.is_empty() {
            blocks.push(
                div()
                    .mt(px(S12))
                    .typ(Type::Small)
                    .text_color(t.text_secondary)
                    .child(when.join(" · "))
                    .into_any_element(),
            );
        }
        // Shown here only when the title is something else, such as a name
        // the tab was given.
        let label = self.kennel.label(s);
        if let Some(first) = facts
            .first
            .as_ref()
            .filter(|_| whole_title(label, s, facts).is_none())
        {
            blocks.push(section("First prompt", None, t).into_any_element());
            blocks.push(
                div()
                    .flex_none()
                    .typ(Type::Body)
                    .text_color(t.text_primary)
                    .line_clamp(6)
                    .text_ellipsis()
                    .child(first.clone())
                    .into_any_element(),
            );
        }
        // The last two exchanges, the agent's final answer given the most
        // room.
        if !facts.last.is_empty() {
            blocks.push(section("Where it stopped", None, t).into_any_element());
            let who = s.provider.label();
            let final_answer = facts.last.len() - 1;
            blocks.push(
                div()
                    .flex_none()
                    .flex()
                    .flex_col()
                    .gap(px(S8))
                    .children(facts.last.iter().enumerate().map(|(at, said)| {
                        let lines = if at == final_answer && !said.user {
                            FINAL_LINES
                        } else {
                            SAID_LINES
                        };
                        div()
                            .flex_none()
                            .flex()
                            .flex_col()
                            .gap(px(S2))
                            .child(
                                div()
                                    .typ(Type::Label)
                                    .text_color(t.text_muted)
                                    .child(if said.user { "You" } else { who }),
                            )
                            .child(
                                div()
                                    .flex_none()
                                    .typ(Type::Small)
                                    .text_color(if said.user {
                                        t.text_primary
                                    } else {
                                        t.text_secondary
                                    })
                                    .line_clamp(lines)
                                    .text_ellipsis()
                                    .child(said.text.clone()),
                            )
                    }))
                    .into_any_element(),
            );
        }
        // A session that changed no files or ran no commands has no
        // heading for them: an empty section says nothing.
        if facts.files_total > 0 {
            blocks.push(section("Files changed", Some(facts.files_total), t).into_any_element());
        }
        for (n, file) in facts.files.iter().take(FILES_SHOWN).enumerate() {
            let short = short_file(&file.what, &s.cwd, home);
            let row = counted(&short, file.times, t);
            let path = s.cwd.join(&file.what);
            if !there.get(n).copied().unwrap_or(false) {
                blocks.push(row.into_any_element());
                continue;
            }
            let hover = t.hover;
            let label = format!("Who wrote {short}");
            blocks.push(
                ringed(row.id(("library-file", n)), Role::Button, label, t)
                    .px(px(S4))
                    .mx(px(-S4))
                    .rounded(px(R_SM))
                    .hover(move |s| s.bg(hover))
                    .tooltip(action_tooltip("Who wrote it, line by line", "who-wrote"))
                    .tooltip_show_delay(tooltip_delay())
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.show_who(path.clone(), None, window, cx)
                    }))
                    .into_any_element(),
            );
        }
        if let Some(more) = facts
            .files_total
            .checked_sub(FILES_SHOWN)
            .filter(|n| *n > 0)
        {
            blocks.push(note(&format!("{more} more"), t).into_any_element());
        }
        if facts.commands_total > 0 {
            blocks.push(section("Commands", Some(facts.commands_total), t).into_any_element());
        }
        for command in facts.commands.iter().take(COMMANDS_SHOWN) {
            blocks.push(counted(&command.what, command.times, t).into_any_element());
        }
        if let Some(more) = facts
            .commands_total
            .checked_sub(COMMANDS_SHOWN)
            .filter(|n| *n > 0)
        {
            blocks.push(note(&format!("{more} more, latest first"), t).into_any_element());
        }
        if facts.partial {
            blocks.push(
                note(
                    "A very long session: what it did is counted from its last 256 MB",
                    t,
                )
                .mt(px(S16))
                .into_any_element(),
            );
        }
        blocks
    }

    // The foot: how many sessions are listed, and the keys that work here.
    fn library_footer(&self, query: &str, t: &Tokens) -> Option<Div> {
        let Some(Overlay::Library(library)) = &self.overlay else {
            return None;
        };
        let list = self.sessions.as_deref().unwrap_or_default();
        let narrowed =
            library.folder.is_some() || library.agent.is_some() || !query.trim().is_empty();
        // An empty list says so itself, so it has no count, and a foot
        // with nothing on it isn't drawn.
        if self.sessions.is_none() || library.lines.is_empty() {
            return None;
        }
        let found = library.inside.then_some(library.end);
        let count = listed_count(&library.lines, library.view, found, narrowed, list.len());
        // What tab flips the search to sits by the search, and the view,
        // project and agent keys are on the key sheet, so the foot is only
        // the count.
        Some(palette_footer(count, iter::empty(), t))
    }
}

#[cfg(debug_assertions)]
impl Workspace {
    // library opens the page, with library=api_fix typed (underscores for
    // spaces); library-days, library-folder and library-inside flip what
    // their keys flip; library-usage goes to the usage view, and
    // library-usage=14 to its last 14 days; library-agent=claude, codex or all picks the agent;
    // library-down=N moves the selection, and library-more puts it on the
    // first project's "N more" line; library-open is enter and
    // library-esc is esc; library-copies opens the ··· menu of copies,
    // and library-copies=N with its line N lit. pick-up offers what was worked on in the last
    // three days, whatever the settings and the day; pick-up-all and
    // pick-up-pick answer it as enter and p do; pick-up-key=e presses e.
    pub(super) fn library_demo(
        &mut self,
        name: &str,
        arg: &str,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        match name {
            "library" => {
                let view = self.shelf.view;
                self.show_library(&arg.replace('_', " "), view, None, window, cx);
            }
            "library-days" => self.library_view(None, cx),
            "library-usage" => {
                self.library_view(Some(View::Usage), cx);
                if let Ok(days) = arg.parse() {
                    self.library_usage_days(days, cx);
                }
            }
            "library-folder" => self.library_folder(cx),
            "library-copies" => self.open_copies(arg.parse().ok(), cx),
            "library-inside" => self.library_inside(window, cx),
            "library-agent" => {
                let agent = match arg {
                    "claude" => Some(Provider::Claude),
                    "codex" => Some(Provider::Codex),
                    _ => None,
                };
                self.library_agent(Some(agent), cx);
            }
            "library-down" => {
                if let Some(Overlay::Library(library)) = &mut self.overlay {
                    library.step(arg.parse().unwrap_or(1));
                }
            }
            "library-more" => {
                if let Some(Overlay::Library(library)) = &mut self.overlay
                    && let Some(at) =
                        (library.lines.iter()).position(|line| matches!(line, Line::More { .. }))
                {
                    library.keep = None;
                    library.chosen = true;
                    library.select(at);
                }
            }
            "library-open" => {
                if let Some(Overlay::Library(library)) = self.overlay.take() {
                    self.submit_library(library, window, cx);
                }
            }
            "library-esc" => {
                if !self.library_escape(window, cx) {
                    self.close_overlay(window, cx);
                }
            }
            "pick-up" => {
                let now = SystemTime::now();
                let since = now - Duration::from_secs(3 * 86_400);
                let accounts = self.kennel.accounts();
                let today = local_day(now).unwrap_or_default();
                let mut found = kennel::sessions::scan_since(&accounts, since);
                found.retain(|s| s.cwd.is_dir());
                self.show_pick_up(found, today, false, cx);
            }
            "pick-up-all" => self.pick_up_all(window, cx),
            "pick-up-pick" => self.pick_up_pick(window, cx),
            // A key pressed through the window, as a keyboard would, so
            // the capture that hands early keys on to the terminal runs.
            "pick-up-key" => {
                if let Ok(keystroke) = Keystroke::parse(arg) {
                    window.defer(cx, move |window, cx| {
                        window.dispatch_keystroke(keystroke, cx);
                    });
                }
            }
            _ => eprintln!("kennel-desktop: unknown demo step {name}"),
        }
        cx.notify();
    }
}

// How many characters of the folder fit in the detail pane's line under
// the title, after the agent's mark and name, and before its turns and a
// "Folder gone" badge. The turns' room is kept before they are read, as
// wide as a session of up to 99 turns needs, so the folder doesn't lose
// its start when they arrive.
fn meta_path_chars(width: Pixels, agent: &str, turned: Option<&str>, gone: bool) -> usize {
    let word = |text: &str| text_width(text, 6.5) + S6;
    let badge = match gone {
        true => small_width(FOLDER_GONE) + 2. * S6 + S6,
        false => 0.,
    };
    let turns = word("·") + word(turned.unwrap_or_default()).max(word(TURNS_ROOM));
    let room = width
        - px(2. * S24)
        - px(ICON_SM + S6)
        - px(word(agent))
        - px(word("·"))
        - px(turns)
        - px(badge);
    (room / px(MONO_AVG)).floor().max(0.) as usize
}

// What the line under the title keeps room for while its turns are read.
const TURNS_ROOM: &str = "99 turns";

// A path in `chars` characters, losing its start first as everywhere else
// so the last folder stays in view, and whole in a tooltip when cut.
fn shortened_path(id: &'static str, path: &str, chars: usize, t: &Tokens) -> Stateful<Div> {
    let shown = start(path, chars);
    let cut = shown != path;
    let path = path.to_string();
    div()
        .id(id)
        .min_w_0()
        .truncate()
        .typ(Type::Small)
        .text_color(t.text_muted)
        .child(shown)
        .when(cut, |el| {
            el.tooltip(tooltip(path, None))
                .tooltip_show_delay(tooltip_delay())
        })
}

// The fill under the pointer: a step past the row's own.
fn row_hover(selected: bool, t: &Tokens) -> Hsla {
    if selected { t.selected_hover } else { t.hover }
}

// The older sessions a project holds past its newest few; enter or a click
// lists them all.
fn more_row(count: usize, name: &str, marked: bool, selected: bool, t: &Tokens) -> Div {
    let hover = row_hover(selected, t);
    div()
        .relative()
        .flex()
        .items_center()
        .gap(px(S6))
        .w_full()
        .h(px(ROW))
        .px(px(INSET_X))
        .when(marked, |el| el.pl(px(INSET_X + MARK + MARK_GAP)))
        .rounded(px(R_SM))
        .hover(move |s| s.bg(hover))
        .typ(Type::Small)
        .text_color(t.text_muted)
        .when(selected, |el| lift(el, t).text_color(t.text_secondary))
        .child(format!("{count} more in {name}"))
}

// The detail pane while a project's "more" line is selected: what enter
// does there, in place of a session's details, and `all`, the button that
// does it, where a session's "Open" would be.
fn more_detail(
    folder: &Path,
    count: usize,
    home: &Path,
    width: Pixels,
    all: Stateful<Div>,
    t: &Tokens,
) -> Div {
    let older = match count {
        1 => "1 older session".to_string(),
        n => format!("{n} older sessions"),
    };
    div()
        .flex_none()
        .w(width)
        .h_full()
        .bg(t.bg_chrome)
        .flex()
        .flex_col()
        .px(px(S24))
        .pt(px(S16))
        .child(
            div()
                .typ(Type::Title)
                .text_color(t.text_primary)
                .child(folder_name(folder, home)),
        )
        .child(
            div()
                .mt(px(S4))
                .flex()
                .text_color(t.text_muted)
                .child(shortened_path(
                    "library-more-folder",
                    &tilde(folder, home),
                    (((width - px(2. * S24)) / px(MONO_AVG)).floor().max(0.)) as usize,
                    t,
                )),
        )
        .child(
            div()
                .mt(px(S16))
                .flex()
                .items_center()
                .gap(px(S12))
                .child(all)
                .child(note(&format!("{older} in this project"), t)),
        )
}

// A group's heading: a folder's name with its path, or a day, and how many
// sessions it holds.
fn heading(title: &str, path: Option<&str>, count: usize, list_width: Pixels, t: &Tokens) -> Div {
    let count = count.to_string();
    let room = list_width
        - px(2. * (LIST_PAD + INSET_X))
        - px(text_width(title, UI_AVG) + S8)
        - px(small_width(&count) + S8);
    let chars = (room / px(UI_AVG)).floor().max(0.) as usize;
    div()
        .flex()
        .items_end()
        .gap(px(S8))
        .w_full()
        .h(px(ROW))
        .px(px(INSET_X))
        .pb(px(S6))
        .child(
            div()
                .flex_none()
                .typ(Type::BodyStrong)
                .text_color(t.text_primary)
                .child(title.to_string()),
        )
        .child(quiet_path(path.map(|p| start(p, chars)), t))
        .child(
            div()
                .flex_none()
                .typ(Type::Small)
                .tabular_nums()
                .text_color(t.text_muted)
                .child(count),
        )
}

// The path a heading keeps when its name is shared: in the interface's
// small type, grey, cut at its end if it must be.
fn quiet_path(path: Option<String>, t: &Tokens) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .truncate()
        .typ(Type::Small)
        .text_color(t.text_muted)
        .children(path)
}

// A project's heading in the usage view: its name and path, a thin bar for
// each day, and its share, in the same row height as any heading.
fn spent_heading(title: &str, path: Option<&str>, share: f64, days: &[f64], t: &Tokens) -> Div {
    let bars = div()
        .flex()
        .flex_none()
        .items_end()
        .gap(px(S2))
        .h(px(H_DAY_BAR))
        .children(days.iter().map(|&part| {
            // A day that used anything shows at least a sliver.
            let fill = match part {
                p if p > 0. => (p as f32 * H_DAY_BAR).max(1.),
                _ => 0.,
            };
            div()
                .relative()
                .flex_none()
                .w(px(W_DAY_BAR))
                .h(px(H_DAY_BAR))
                .rounded(px(R_BAR))
                .overflow_hidden()
                .bg(t.divider)
                .child(
                    div()
                        .absolute()
                        .bottom_0()
                        .left_0()
                        .w_full()
                        .h(px(fill))
                        .bg(t.working),
                )
        }));
    div()
        .flex()
        .items_end()
        .gap(px(S8))
        .w_full()
        .h(px(ROW))
        .px(px(INSET_X))
        .pb(px(S6))
        .child(
            div()
                .flex_none()
                .typ(Type::BodyStrong)
                .text_color(t.text_primary)
                .child(title.to_string()),
        )
        .child(quiet_path(path.map(String::from), t))
        .child(bars)
        .child(
            div()
                .flex()
                .flex_none()
                .justify_end()
                .w(px(SHARE))
                .typ(Type::Small)
                .tabular_nums()
                .text_color(t.text_primary)
                .child(spend::percent(share)),
        )
}

// The usage view's choice of how far back it goes, in the toolbar.
fn days_choice(usage: &Usage, slide: &Slide, t: &Tokens, cx: &mut Context<Workspace>) -> Div {
    let days = usage.days;
    segmented(
        USAGE_DAYS.map(|d| {
            segment(
                ("usage-days", d as usize),
                format!("{d} days"),
                None,
                d == days,
                t,
            )
            .tooltip(action_tooltip("7, 14 or 30 days", "library-span"))
            .tooltip_show_delay(tooltip_delay())
            .on_click(cx.listener(move |this, _, _, cx| this.library_usage_days(d, cx)))
        }),
        slide,
        t,
    )
}

// Over the usage view's list: what its figures are, and the sessions in
// formats kennel can't count yet.
fn usage_strip(usage: &Usage, t: &Tokens) -> Div {
    let unread = usage
        .history
        .iter()
        .flat_map(|h| h.unread.iter())
        .map(|skipped| note(&skipped.message(), t));
    let strip = div()
        .flex()
        .flex_col()
        .gap(px(S4))
        .px(px(ROW_X))
        .py(px(S8))
        .child(note(spend::ESTIMATED, t))
        .children(unread);
    div().flex_none().child(strip).child(divider(false, t))
}

// A label over one part of the detail pane, with a count when it has one.
fn section(title: &'static str, count: Option<usize>, t: &Tokens) -> Div {
    div()
        .mt(px(S24))
        .mb(px(S6))
        .flex()
        .items_baseline()
        .gap(px(S6))
        .typ(Type::Small)
        .font_weight(FontWeight::MEDIUM)
        .text_color(t.text_muted)
        .child(title)
        .children(
            count
                .filter(|n| *n > 0)
                .map(|n| div().typ(Type::Caption).child(n.to_string())),
        )
}

// The copies' menu: each line's words, icon and key.
const COPIES: [(&str, &str, &str); 3] = [
    (
        "Copy last answer",
        "icons/message-square-text.svg",
        "copy-answer",
    ),
    ("Copy session id", "icons/tag.svg", "session-copy-id"),
    (
        "Copy transcript path",
        "icons/file-text.svg",
        "session-copy-path",
    ),
];

// A line of the copies' menu, drawn as the tab menu's lines are: lit, the
// menu's solid fill with everything on it in the color drawn there.
fn copy_line(
    at: usize,
    label: &'static str,
    path: &'static str,
    key: &str,
    lit: bool,
    t: &Tokens,
) -> Stateful<Div> {
    let (text, mark, quiet) = if lit {
        (t.accent_fg, t.accent_fg, t.accent_fg)
    } else {
        (t.text_primary, t.text_secondary, t.text_muted)
    };
    div()
        .id(("library-copy", at))
        .role(Role::MenuItem)
        .when(lit, |el| el.aria_active_descendant())
        .flex()
        .flex_none()
        .items_center()
        .gap(px(S10))
        .h(px(H_MENU_LINE))
        .px(px(S10))
        .rounded(px(R_XS))
        .typ(Type::Body)
        .text_color(text)
        .when(lit, |el| el.bg(t.accent))
        .child(icon(path, ICON, mark))
        .child(div().flex_1().min_w_0().truncate().pr(px(S8)).child(label))
        .children(keys::first(key).map(|combo| key_text(&combo, quiet)))
}

fn note(text: &str, t: &Tokens) -> Div {
    div()
        .typ(Type::Small)
        .text_color(t.text_muted)
        .child(text.to_string())
}

// A file or a command on one line, and how many times when more than once.
fn counted(what: &str, times: usize, t: &Tokens) -> Div {
    div()
        .flex_none()
        .flex()
        .items_center()
        .gap(px(S8))
        .h(px(H_CTRL_SM))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .typ(Type::Mono)
                .text_color(t.text_secondary)
                .child(what.to_string()),
        )
        .children((times > 1).then(|| {
            div()
                .flex_none()
                .typ(Type::Caption)
                .text_color(t.text_muted)
                .child(format!("{times}×"))
        }))
}

struct Row<'a> {
    label: String,
    // Its agent's mark, when the list holds more than one agent's.
    provider: Option<Provider>,
    // In the day view and when searching inside, where no heading names it.
    folder: Option<String>,
    // None where the list is too narrow for it; empty until read.
    length: Option<String>,
    // In the usage view: its share of what its account used.
    share: Option<String>,
    age: String,
    age_width: f32,
    open: Option<Shape>,
    // Another terminal is probably writing the session.
    live: bool,
    // Its folder is gone, so it can't start.
    gone: bool,
    // Under `file:`, kennel can't fully read it (picker.rs has the same).
    unknown: bool,
    // Archived in codex (picker.rs has the same).
    archived: bool,
    hit: Option<&'a Hit>,
    words: &'a [String],
    selected: bool,
}

impl Row<'_> {
    fn render(self, t: &Tokens) -> Div {
        // The row under the pointer lights as every list's does; a click
        // selects it, so its press is the selected one's.
        let hover = row_hover(self.selected, t);
        let height = if self.hit.is_some() { HIT_ROW } else { ROW };
        let tag = SessionTag::of(self.open, self.live, self.gone).map(|tag| tag.render(t));
        let unknown = self.unknown.then(|| {
            badge("Unknown", Tone::Warn, t)
                .id("unknown")
                .tooltip(tooltip(
                    "kennel can't fully read this session, so it may have edited the file",
                    None,
                ))
        });
        let archived = self.archived.then(|| {
            quiet_tag(marks::ARCHIVED, false, t)
                .id("archived")
                .tooltip(tooltip(marks::ARCHIVED_TIP, None))
        });
        let marks = word_marks(&self.label, self.words);
        let title = div()
            .flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .gap(px(S8))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .typ(Type::Body)
                    .text_color(t.text_primary)
                    .child(emphasized(self.label, marks, None)),
            )
            .children(unknown)
            .children(archived)
            .children(tag);
        let column = |width: f32, text: String| {
            div()
                .flex()
                .flex_none()
                .justify_end()
                .w(px(width))
                .truncate()
                .typ(Type::Small)
                .tabular_nums()
                .text_color(t.text_muted)
                .child(text)
        };
        let indent = if self.provider.is_some() {
            MARK + MARK_GAP
        } else {
            0.
        };
        let mark = self.provider.map(|provider| {
            div()
                .flex()
                .flex_none()
                .justify_center()
                .w(px(MARK))
                .mr(px(MARK_GAP))
                .child(marks::provider(provider, t.text_secondary, t))
        });
        let line = div()
            .flex()
            .items_center()
            .gap(px(S12))
            .w_full()
            .h(px(H_BADGE))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .children(mark)
                    .child(title),
            )
            .children(self.folder.map(|f| column(FOLDER, f).justify_start()))
            .children(self.length.map(|l| column(LENGTH, l)))
            .children(
                self.share
                    .map(|s| column(SHARE, s).text_color(t.text_secondary)),
            )
            .child(column(self.age_width, self.age));
        let snippet = self.hit.map(|hit| {
            let found = HighlightStyle {
                color: Some(t.text_primary),
                font_weight: Some(FontWeight::SEMIBOLD),
                background_color: Some(t.warn_soft),
                ..Default::default()
            };
            div()
                .w_full()
                .pl(px(indent))
                .truncate()
                .typ(Type::Small)
                .text_color(t.text_secondary)
                .child(
                    StyledText::new(hit.snippet.clone())
                        .with_highlights([(hit.mark.clone(), found)]),
                )
        });
        div()
            .relative()
            .flex()
            .flex_col()
            .justify_center()
            .gap(px(S2))
            .w_full()
            .h(px(height))
            .px(px(INSET_X))
            .rounded(px(R_SM))
            .hover(move |s| s.bg(hover))
            .when(self.selected, |el| lift(el, t))
            .child(line)
            .children(snippet)
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Known, Line, ROW_READ_CAP, SHELVED, Shelf, Spent, View, Want, arrange, arrange_usage,
        copies_step, count_sessions, day_title, length, listed_count, meta_path_chars, named_once,
        project_of, short_file, stamp, stepped, whole_title, within, worked,
    };
    use crate::ui::style::px;
    use kennel::share::{Account, History, Used};
    use std::path::PathBuf;

    use crate::platform::LocalTime;
    use kennel::facts::Facts;
    use kennel::provider::Provider;
    use kennel::sessions::Session;
    use std::path::Path;
    use std::sync::atomic::AtomicBool;
    use std::time::{Duration, SystemTime};

    fn session(id: &str, cwd: &str, days: u64) -> Session {
        Session {
            provider: Provider::Claude,
            id: id.into(),
            cwd: cwd.into(),
            title: id.into(),
            modified: SystemTime::UNIX_EPOCH + Duration::from_secs(100 * 86_400 - days * 86_400),
            config: "/home/me/.claude".into(),
            path: format!("/home/me/.claude/projects/x/{id}.jsonl").into(),
            headless: false,
            version: None,
        }
    }

    fn heading(title: &str, path: Option<&str>, count: usize) -> Line {
        Line::Heading {
            title: title.into(),
            path: path.map(String::from),
            count,
        }
    }

    // Newest first, as the scan hands them over.
    fn list() -> Vec<Session> {
        vec![
            session("a", "/home/me/api", 0),
            session("b", "/home/me/web", 1),
            session("c", "/home/me/api", 1),
            session("d", "/home/me/web", 4),
            session("e", "/home/me/api", 30),
        ]
    }

    fn days_ago(at: SystemTime) -> i64 {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(100 * 86_400);
        (now.duration_since(at).unwrap().as_secs() / 86_400) as i64
    }

    // Every folder its own project.
    fn same(cwd: &Path) -> &Path {
        cwd
    }

    #[test]
    fn the_copies_menu_goes_round_its_lines() {
        assert_eq!(copies_step(None, 1), 0);
        assert_eq!(copies_step(None, -1), 2);
        assert_eq!(copies_step(Some(0), 1), 1);
        assert_eq!(copies_step(Some(2), 1), 0);
        assert_eq!(copies_step(Some(0), -1), 2);
        // A page's step moves one line, as in a menu.
        assert_eq!(copies_step(Some(0), 10), 1);
    }

    #[test]
    fn the_detail_folder_is_budgeted_from_the_room_it_has() {
        let wide = meta_path_chars(px(420.), "claude", None, false);
        let narrow = meta_path_chars(px(300.), "claude", None, false);
        assert!(wide > narrow && narrow > 0);
        // The "Folder gone" badge takes its share of the line.
        assert!(meta_path_chars(px(420.), "claude", None, true) < wide);
        assert_eq!(meta_path_chars(px(40.), "claude", None, true), 0);
        // The turns' room is kept before they are read, so the folder
        // keeps its length when a short count lands; a long one takes more.
        assert_eq!(
            meta_path_chars(px(420.), "claude", Some("12 turns"), false),
            wide
        );
        assert!(meta_path_chars(px(420.), "claude", Some("1200+ turns"), false) < wide);
    }

    #[test]
    fn the_overview_lists_a_projects_newest_few_and_a_line_for_the_rest() {
        let home = Path::new("/home/me");
        let lines = arrange(
            &list(),
            |_| true,
            View::Projects,
            days_ago,
            same,
            Some(1),
            home,
        );
        assert_eq!(
            lines,
            [
                heading("api", None, 3),
                Line::Session(0),
                Line::More {
                    folder: "/home/me/api".into(),
                    count: 2,
                    next: 2,
                },
                // Never a line for just one more.
                heading("web", None, 2),
                Line::Session(1),
                Line::Session(3),
            ]
        );
        // The line can be selected, the heading can't.
        assert_eq!(stepped(&lines, 1, 1), 2);
        assert_eq!(stepped(&lines, 2, 1), 4);
    }

    #[test]
    fn a_repositorys_subfolders_and_worktrees_are_one_project() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let (repo, home) = (root.join("repo"), root.join("home"));
        let worktree = root.join("repo.worktrees/fix");
        let linked = repo.join(".git/worktrees/fix");
        for d in [&repo.join("src/ui"), &linked, &worktree, &home] {
            std::fs::create_dir_all(d).unwrap();
        }
        std::fs::write(linked.join("commondir"), "../..\n").unwrap();
        std::fs::write(
            worktree.join(".git"),
            format!("gitdir: {}\n", linked.display()),
        )
        .unwrap();
        assert_eq!(project_of(&repo.join("src/ui"), &home), repo);
        assert_eq!(project_of(&worktree, &home), repo);
        let plain = root.join("plain");
        assert_eq!(project_of(&plain, &home), plain);
        // Dotfiles kept in git at the home folder don't swallow every folder.
        std::fs::create_dir_all(home.join(".git")).unwrap();
        let notes = home.join("notes");
        assert_eq!(project_of(&notes, &home), notes);

        assert_eq!(within(&repo, &repo, &home), None);
        assert_eq!(
            within(&repo.join("src/ui"), &repo, &home).as_deref(),
            Some("src/ui")
        );
        assert_eq!(within(&worktree, &repo, &home).as_deref(), Some("fix"));
    }

    #[test]
    fn narrowing_to_a_folder_before_its_project_is_known_keeps_its_sessions() {
        let mut shelf = Shelf::default();
        let (repo, sub) = (PathBuf::from("/w/repo"), PathBuf::from("/w/repo/sub"));
        // This project, pressed while the folder's project is still worked out.
        let mut folder = Some(shelf.project(&sub).to_path_buf());
        assert_eq!(folder.as_ref(), Some(&sub));
        let found = vec![(sub.clone(), repo.clone()), (repo.clone(), repo.clone())];
        assert!(shelf.learn(found, &mut folder));
        assert_eq!(folder.as_ref(), Some(&repo));
        assert_eq!(shelf.project(&sub), repo);

        // The project was learned first, and the narrowed folder alone
        // comes in a later batch: the list widens and the search restarts.
        let mut shelf = Shelf::default();
        assert!(!shelf.learn(vec![(repo.clone(), repo.clone())], &mut None));
        let mut folder = Some(sub.clone());
        assert!(shelf.learn(vec![(sub.clone(), repo.clone())], &mut folder));
        assert_eq!(folder.as_ref(), Some(&repo));

        // A folder narrowed to once its project was known stays as it is,
        // and a search over it goes on while folders elsewhere are learned.
        let other = PathBuf::from("/w/other");
        let mut folder = Some(other.clone());
        assert!(!shelf.learn(Vec::new(), &mut folder));
        let elsewhere = PathBuf::from("/w/elsewhere");
        assert!(!shelf.learn(vec![(elsewhere.clone(), elsewhere)], &mut folder));
        assert_eq!(folder, Some(other.clone()));
        // One that turns out to be in it starts the search again.
        let inner = PathBuf::from("/w/other/inner");
        assert!(shelf.learn(vec![(inner, other)], &mut folder));
    }

    #[test]
    fn the_day_view_says_times_weekdays_and_dates() {
        let at = LocalTime {
            year: 2026,
            month: 10,
            day: 12,
            hour: 9,
            minute: 5,
            weekday: 1,
            day_of_year: 284,
        };
        assert_eq!(stamp(at, 0), "09:05");
        assert_eq!(stamp(at, 1), "09:05");
        assert_eq!(stamp(at, 3), "Mon");
        assert_eq!(stamp(at, 9), "Oct 12");
    }

    #[test]
    fn projects_group_by_folder_worked_in_last_first() {
        let home = Path::new("/home/me");
        let lines = arrange(
            &list(),
            |_| true,
            View::Projects,
            days_ago,
            same,
            None,
            home,
        );
        assert_eq!(
            lines,
            [
                heading("api", None, 3),
                Line::Session(0),
                Line::Session(2),
                Line::Session(4),
                heading("web", None, 2),
                Line::Session(1),
                Line::Session(3),
            ]
        );
        // Narrowed, a folder with nothing left has no heading.
        let lines = arrange(
            &list(),
            |i| i == 3,
            View::Projects,
            days_ago,
            same,
            None,
            home,
        );
        assert_eq!(lines, [heading("web", None, 1), Line::Session(3)]);
    }

    #[test]
    fn days_group_today_yesterday_this_week_and_older() {
        let home = Path::new("/home/me");
        let lines = arrange(&list(), |_| true, View::Days, days_ago, same, Some(1), home);
        assert_eq!(
            lines,
            [
                heading("Today", None, 1),
                Line::Session(0),
                heading("Yesterday", None, 2),
                Line::Session(1),
                Line::Session(2),
                heading("This week", None, 1),
                Line::Session(3),
                heading("Older", None, 1),
                Line::Session(4),
            ]
        );
        assert_eq!(day_title(-1), "Today");
        assert_eq!(day_title(7), "Older");
        assert!(arrange(&[], |_| true, View::Days, days_ago, same, None, home).is_empty());
    }

    #[test]
    fn stepping_skips_headings() {
        let lines = arrange(
            &list(),
            |_| true,
            View::Projects,
            days_ago,
            same,
            None,
            Path::new("/"),
        );
        assert_eq!(stepped(&lines, 0, 0), 1);
        assert_eq!(stepped(&lines, 3, 1), 5);
        assert_eq!(stepped(&lines, 5, -1), 3);
        assert_eq!(stepped(&lines, 1, -1), 1);
        assert_eq!(stepped(&lines, 1, 100), 6);
        assert_eq!(stepped(&[], 0, 1), 0);
    }

    #[test]
    fn lengths_read_plainly() {
        let facts = |turns, active, partial| Facts {
            turns,
            active,
            partial,
            ..Facts::default()
        };
        assert_eq!(length(&facts(1, 0, false)), "1 turn");
        assert_eq!(length(&facts(42, 4800, false)), "42 turns · 1h 20m");
        assert_eq!(length(&facts(900, 7200, true)), "900+ turns · 2h");
        assert_eq!(
            length(&facts(1400, 76 * 3600 + 39 * 60, false)),
            "1400 turns · 76h"
        );
        assert_eq!(worked(30).as_deref(), Some("<1m"));
        assert_eq!(worked(12 * 60).as_deref(), Some("12m"));
        assert_eq!(worked(0), None);
    }

    #[test]
    fn a_big_transcript_waits_for_its_selection_and_a_gone_folder_is_seen() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = session("a", "/nowhere/at/all", 0);
        s.path = dir.path().join("big.jsonl");
        std::fs::File::create(&s.path)
            .unwrap()
            .set_len(ROW_READ_CAP + 1)
            .unwrap();
        let stop = AtomicBool::new(false);
        let row = Want::of(&s, true).read(&stop);
        assert!(matches!(row, Some((Known::Big, true))));
        s.path = dir.path().join("small.jsonl");
        s.cwd = dir.path().to_path_buf();
        std::fs::write(
            &s.path,
            "{\"type\":\"user\",\"message\":{\"content\":\"hi\"}}\n",
        )
        .unwrap();
        let Some((Known::Read(facts, _), false)) = Want::of(&s, true).read(&stop) else {
            panic!("a small transcript in a folder that is there is read");
        };
        assert_eq!(facts.first.as_deref(), Some("hi"));
        // The files it changed are looked for as it is read, not as it is
        // drawn.
        std::fs::write(dir.path().join("here.rs"), "").unwrap();
        let write = |name: &str| {
            let path = dir.path().join(name).display().to_string();
            format!(
                "{{\"type\":\"assistant\",\"message\":{{\"content\":[{{\"type\":\"tool_use\",\"id\":\"{name}\",\"name\":\"Write\",\"input\":{{\"file_path\":{path:?}}}}}]}}}}\n"
            )
        };
        let text = "{\"type\":\"user\",\"message\":{\"content\":\"hi\"}}\n".to_string()
            + &write("here.rs")
            + &write("gone.rs");
        std::fs::write(&s.path, text).unwrap();
        let Some((Known::Read(facts, there), _)) = Want::of(&s, true).read(&stop) else {
            panic!("read");
        };
        assert_eq!(facts.files.len(), 2);
        let here = (facts.files.iter()).position(|f| f.what.ends_with("here.rs"));
        let gone = (facts.files.iter()).position(|f| f.what.ends_with("gone.rs"));
        assert_eq!((there[here.unwrap()], there[gone.unwrap()]), (true, false));
        // Told to stop, nothing comes back to be kept.
        s.path = dir.path().join("big.jsonl");
        assert!(Want::of(&s, false).read(&AtomicBool::new(true)).is_none());
    }

    #[test]
    fn the_shelf_lets_the_oldest_go() {
        let mut shelf = Shelf::default();
        let want = |n: usize| Want::of(&session(&n.to_string(), "/w", 0), true);
        for n in 0..=SHELVED {
            shelf.put(&want(n), Known::Unreadable, false);
        }
        assert_eq!(shelf.known.len(), SHELVED);
        assert!(!shelf.known.contains_key(&want(0).path));
        assert!(shelf.known.contains_key(&want(SHELVED).path));
    }

    #[test]
    fn a_title_cut_from_the_first_prompt_shows_it_whole() {
        let mut s = session("a", "/home/me/api", 0);
        s.title = "Replace moment with date-fns in the".into();
        let facts = Facts {
            first: Some("replace moment with date-fns in the web app".into()),
            ..Facts::default()
        };
        let whole = Some("replace moment with date-fns in the web app");
        assert_eq!(whole_title(&s.title, &s, &facts), whole);
        // A name given to the tab, or a title the agent wrote, stays.
        assert_eq!(whole_title("dates", &s, &facts), None);
        s.title = "Date library swap".into();
        assert_eq!(whole_title(&s.title, &s, &facts), None);
        assert_eq!(count_sessions(1), "1 session");
        assert_eq!(count_sessions(0), "0 sessions");
    }

    #[test]
    fn files_show_from_the_session_folder() {
        let home = &crate::whole("home/me");
        let cwd = &crate::under(home, "api");
        let at = |rel: &str| crate::under(home, rel).to_string_lossy().into_owned();
        let shown = crate::shown;
        assert_eq!(
            short_file(&at("api/src/a.rs"), cwd, home),
            shown("src/a.rs")
        );
        assert_eq!(short_file(&at("web/b.ts"), cwd, home), shown("~/web/b.ts"));
        assert_eq!(short_file("src/c.rs", cwd, home), "src/c.rs");
    }

    // What list() used over three days: the api sessions a, c and e, and
    // web's b, plus one the scan hasn't listed.
    fn used() -> History {
        let mut unlisted = session("z", "/home/me/web", 0);
        unlisted.path = "/elsewhere/z.jsonl".into();
        let one = |s: Session, by_day: [f64; 3]| Used {
            session: s,
            account: 0,
            weight: by_day.iter().sum(),
            calls: 1,
            by_day: by_day.to_vec(),
        };
        let all = list();
        History {
            since: 0,
            first_day: 0,
            days: 3,
            accounts: vec![Account {
                provider: Provider::Claude,
                config: "/home/me/.claude".into(),
                weight: 95.,
            }],
            sessions: vec![
                one(all[0].clone(), [0., 30., 20.]),
                one(unlisted, [0., 0., 25.]),
                one(all[1].clone(), [10., 0., 0.]),
                one(all[2].clone(), [0., 5., 0.]),
                one(all[4].clone(), [5., 0., 0.]),
            ],
            unread: Vec::new(),
        }
    }

    fn place(path: &Path) -> Option<usize> {
        list().iter().position(|s| s.path == path)
    }

    fn spent(title: &str, share: f64, days: [f64; 3], count: usize) -> Line {
        Line::Spent {
            title: title.into(),
            path: None,
            share,
            days: days.to_vec(),
            count,
        }
    }

    fn project(cwd: &Path) -> PathBuf {
        cwd.to_path_buf()
    }

    #[test]
    fn the_usage_view_lists_projects_by_their_share_with_their_hungriest_sessions_first() {
        let home = Path::new("/home/me");
        let (lines, rows) = arrange_usage(&used(), place, |_| true, false, project, None, home);
        // 95 in all: api 60, web 35 of which 25 from a session with no row,
        // which still counts in web's heading, as the command counts it.
        // The bars are against the busiest day of any project, api's 35.
        assert_eq!(
            lines,
            [
                spent("api", 60. / 95. * 100., [5. / 35., 1., 20. / 35.], 3),
                Line::Session(0),
                Line::Session(2),
                Line::Session(4),
                spent("web", 35. / 95. * 100., [10. / 35., 0., 25. / 35.], 2),
                Line::Session(1),
            ]
        );
        assert_eq!(
            rows[&0],
            Spent {
                share: 50. / 95. * 100.,
                calls: 1,
            }
        );
        assert_eq!(rows.len(), 4);
    }

    #[test]
    fn the_usage_view_folds_a_projects_smaller_sessions_and_follows_the_filter() {
        let home = Path::new("/home/me");
        let (lines, _) = arrange_usage(&used(), place, |_| true, false, project, Some(1), home);
        assert_eq!(
            lines[1..4],
            [
                Line::Session(0),
                Line::More {
                    folder: "/home/me/api".into(),
                    count: 2,
                    next: 2,
                },
                spent("web", 35. / 95. * 100., [10. / 35., 0., 25. / 35.], 2),
            ]
        );
        // Narrowed to the sessions other than a and e, the headings keep
        // each project's whole share, so they read as the command's.
        let keep = |i: usize| i != 0 && i != 4;
        let (lines, _) = arrange_usage(&used(), place, keep, true, project, None, home);
        assert_eq!(
            lines,
            [
                spent("api", 60. / 95. * 100., [5. / 35., 1., 20. / 35.], 3),
                Line::Session(2),
                spent("web", 35. / 95. * 100., [10. / 35., 0., 25. / 35.], 2),
                Line::Session(1),
            ]
        );
        // A project with no row left goes while narrowed.
        let (lines, _) = arrange_usage(&used(), place, |i| i == 0, true, project, None, home);
        assert_eq!(lines.len(), 2);
        let none = arrange_usage(
            &History::default(),
            place,
            |_| true,
            false,
            project,
            None,
            home,
        );
        assert!(none.0.is_empty());
    }

    // used() with a codex account beside it, whose one session, in api,
    // the list doesn't have.
    fn two_accounts() -> History {
        let mut history = used();
        let mut codex = session("x", "/home/me/api", 0);
        codex.provider = Provider::Codex;
        codex.config = "/home/me/.codex".into();
        codex.path = "/home/me/.codex/sessions/x.jsonl".into();
        history.accounts.push(Account {
            provider: Provider::Codex,
            config: "/home/me/.codex".into(),
            weight: 1000.,
        });
        history.sessions.push(Used {
            session: codex,
            account: 1,
            weight: 1000.,
            calls: 4,
            by_day: vec![0., 0., 1000.],
        });
        history
    }

    #[test]
    fn the_usage_view_heads_each_account_and_never_adds_them_together() {
        let home = Path::new("/home/me");
        let history = two_accounts();
        let (lines, _) = arrange_usage(&history, place, |_| true, false, project, None, home);
        // Claude's shares are what they were alone; codex's api is all of
        // codex's, with no row since the list doesn't have it.
        assert_eq!(lines[0], heading("Claude", None, 5));
        assert_eq!(
            lines[1],
            spent("api", 60. / 95. * 100., [5. / 35., 1., 20. / 35.], 3)
        );
        assert_eq!(
            lines[lines.len() - 2..],
            [
                heading("Codex", None, 1),
                spent("api", 100., [0., 0., 1.], 1),
            ]
        );
    }

    #[test]
    fn a_heading_keeps_its_path_only_when_its_name_is_shared() {
        let home = Path::new("/home/me");
        let at = |rel: &str| crate::under(home, rel).to_string_lossy().into_owned();
        let list = [
            session("a", &at("work/app"), 0),
            session("b", &at("play/app"), 1),
            session("c", &at("web"), 2),
        ];
        let lines = arrange(&list, |_| true, View::Projects, days_ago, same, None, home);
        assert_eq!(
            lines,
            [
                heading("app", Some(&crate::shown("~/work/app")), 1),
                Line::Session(0),
                heading("app", Some(&crate::shown("~/play/app")), 1),
                Line::Session(1),
                heading("web", None, 1),
                Line::Session(2),
            ]
        );
        // Two accounts of one agent are told apart by their folders, and a
        // project is named once under each account's heading.
        let api = || Line::Spent {
            title: "api".into(),
            path: Some("~/api".into()),
            share: 100.,
            days: vec![1.],
            count: 1,
        };
        let mut lines = vec![
            heading("Claude", Some("~/.claude"), 1),
            api(),
            heading("Claude", Some("~/.claude-work"), 1),
            api(),
        ];
        named_once(&mut lines);
        assert_eq!(lines[0], heading("Claude", Some("~/.claude"), 1));
        assert_eq!(lines[2], heading("Claude", Some("~/.claude-work"), 1));
        assert!(matches!(&lines[1], Line::Spent { path: None, .. }));
        assert!(matches!(&lines[3], Line::Spent { path: None, .. }));
    }

    #[test]
    fn the_usage_views_footer_counts_its_rows_and_projects_once() {
        let home = Path::new("/home/me");
        let history = two_accounts();
        let count = |lines: &[Line], narrowed| listed_count(lines, View::Usage, None, narrowed, 5);
        // Claude's 4 listed sessions in api and web, and codex's api, whose
        // session has no row: never an account counted as a project, nor a
        // session under both its account and its project.
        let (lines, _) = arrange_usage(&history, place, |_| true, false, project, None, home);
        assert_eq!(count(&lines, false), "4 sessions · 3 projects");
        // Folded into "more" lines, they still count.
        let (lines, _) = arrange_usage(&history, place, |_| true, false, project, Some(1), home);
        assert_eq!(count(&lines, false), "4 sessions · 3 projects");
        // Typed down to c, api's heading keeps its 3 sessions, but only c
        // matched.
        let (lines, _) = arrange_usage(&history, place, |i| i == 2, true, project, None, home);
        assert_eq!(count(&lines, true), "1 of 5 sessions");
        // The other views still count from their headings.
        let lines = [heading("api", Some("~/api"), 12), Line::Session(0)];
        assert_eq!(
            listed_count(&lines, View::Projects, None, false, 12),
            "12 sessions · 1 project"
        );
    }

    #[test]
    fn alt_d_goes_round_the_three_views() {
        assert_eq!(View::Projects.next(), View::Days);
        assert_eq!(View::Days.next(), View::Usage);
        assert_eq!(View::Usage.next(), View::Projects);
    }
}
