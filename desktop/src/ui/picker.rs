use std::collections::HashMap;
use std::iter;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime};

use gpui_kit::assets::IconNamed;
use gpui_kit::component::IconName;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use kennel::facts::{self, Preview};
use kennel::filter::{self, Facts, Filter};
use kennel::paths::tilde;
use kennel::provider::Provider;
use kennel::search::{self, End, Hit, Index};
use kennel::sessions::{self, Session};
use kennel::still;
use kennel::term::{self, Found, Screen};
use kennel::text::age;

use super::controls::{
    Kind, Size, Tone, action_tooltip, badge, badge_button, button_sized, divider, empty_state,
    grouped, icon_button, middle, quiet_tag, quoted, row, section_label, tooltip, tooltip_delay,
};
use super::filters::{FileLookup, Owner, TITLES};
use super::marks::{self, SessionTag, Shape};
use super::overlay::{
    LIST_PAD, MARK, MARK_GAP, ROW_X, busy_line, emphasized, footer_hint, loading_state,
    palette_empty, palette_footer, palette_list, picker_width, search_row, word_marks,
};
use super::style::px;
use super::style::{
    BUSY_DELAY, H_BADGE, H_CTRL_SM, H_HIT_ROW, H_ICON_BUTTON, H_PALETTE_ROW, ICON, INSET_X, S2, S4,
    S8, Type, TypeExt,
};
use super::theme::{self, Tokens, UI_AVG};
use super::workspace::{Overlay, Workspace};
use crate::actions::{CopyAnswer, CopySessionId, CopyTranscriptPath, ForkSession, HandOffSession};
use crate::app::{Kennel, Status, Tab};
use crate::keys;

const ROW: f32 = H_PALETTE_ROW;
// With the preview under them, nine rows stand about as tall as the twelve
// the palette had without it.
const MAX_ROWS: usize = 9;
// A row searched inside has a second line for the snippet; six of them
// stand as tall as nine plain rows.
const HIT_ROW: f32 = H_HIT_ROW;
const MAX_HIT_ROWS: usize = 6;
// The preview: a heading with the session's actions, then the first prompt
// and the last four messages, a line each.
const PREVIEW_LINES: usize = 1 + facts::LAST;
const PREVIEW_LINE: f32 = 18.;
const PREVIEW: f32 = H_CTRL_SM
    + S4
    + PREVIEW_LINES as f32 * PREVIEW_LINE
    + (PREVIEW_LINES - 1) as f32 * S2
    + 2. * S8;
// The column that says whose line it is: "First", "You", "claude".
const WHO: f32 = 48.;
// Previews kept while the picker is open; each is a few kilobytes.
const PREVIEWS_KEPT: usize = 500;
// The age column, right-aligned.
const AGE: f32 = 40.;
// The share of a row the path takes.
const PATH_SHARE: f32 = 0.3;
// Typing a word does not start a search per letter.
const DEBOUNCE: Duration = Duration::from_millis(120);
// Searching inside also lists lines the tabs printed, this many from each
// tab and this many in all, so a chatty dev server can't fill the list.
const PER_TAB: usize = 3;
const IN_TABS: usize = 30;
const INSIDE: &str = "Search what was said and what your tabs printed";
// What the picker and the library say before the first scan has listed
// anything.
pub(super) const LOOKING: &str = "Looking for sessions…";
pub(super) const LOOKING_LINE: &str = "Claude and Codex keep them on this machine";

// One row of the picker. The headings only show when there are closed tabs
// to list, and the selection steps over them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Item {
    Heading(&'static str),
    // An index into Kennel::closed.
    Closed(usize),
    // An index into Picker::printed.
    Printed(usize),
    // An index into Workspace::sessions.
    Session(usize),
}

// A line a tab printed that search inside found, in the tab's scrollback or,
// for a sleeping tab, in the last screen it kept (ui/screens.rs).
#[derive(Clone, Debug, PartialEq)]
struct Printed {
    tab: u64,
    name: String,
    asleep: bool,
    found: Found,
}

impl Item {
    fn selectable(self) -> bool {
        !matches!(self, Item::Heading(_))
    }
}

// The row the highlight is on, to find it again once the list changes.
pub(super) enum Keep {
    Closed(usize),
    Session(String),
}

// The session picker, as a command palette over every claude and codex
// session on disk, with the tabs closed lately on top. It opens with those
// and fills in the sessions from a background scan. Tab switches from titles
// to what was said inside the sessions.
pub struct Picker {
    pub query: Entity<InputState>,
    selected: usize,
    // Recomputed when the query or the list changes.
    matches: Vec<Item>,
    scroll: UniformListScrollHandle,
    // Searching inside the sessions instead of their titles and folders.
    pub(super) inside: bool,
    // In there, the snippet for each session in `matches`, in order.
    hits: Vec<Hit>,
    // And the lines the tabs printed, listed above the sessions.
    printed: Vec<Printed>,
    // Sleeping tabs' last screens read from disk to search, by file name,
    // or None when one couldn't be read. Kept while the picker is open, so
    // only the first search reads them.
    slept: HashMap<String, Option<Rc<Screen>>>,
    // The text of every transcript read so far. It lives as long as the
    // picker, so only the first search reads the disk.
    index: Arc<Index>,
    // A search inside is under way, its results not in yet.
    searching: bool,
    // When the search under way began reading, past the typing pause: its
    // spinner shows from BUSY_DELAY on (busy_shown), and `busy_wake` draws
    // the frame that shows it.
    busy_since: Option<Instant>,
    busy_wake: Option<Task<()>>,
    // The session to highlight again when the search under way finds it,
    // after the list was read again under the same query.
    keep: Option<String>,
    // How the last search inside ended: more sessions may have matched
    // than are listed, or only the newest could be searched.
    end: End,
    search: Option<Task<()>>,
    previews: Previews,
    // The sessions a `file:` in the query edited (ui/filters.rs).
    pub(super) file: Option<FileLookup>,
    _changes: Subscription,
}

// What the highlighted session said last, for the preview under the list.
// Each transcript is read once the highlight lands on it (facts::preview),
// off the UI thread, and kept until the picker closes; one written to
// since is read again. Nothing is read while the highlight holds still.
#[derive(Default)]
struct Previews {
    // By transcript: when it had been written as it was read, and what it
    // said, or None when it couldn't be read.
    read: HashMap<PathBuf, (SystemTime, Option<Preview>)>,
    // The one being read. Moving on drops it, which stops the read.
    reading: Option<(PathBuf, Task<()>, Stop)>,
}

impl Previews {
    // None while it is still to be read; Some(None) when it couldn't be.
    fn get(&self, s: &Session) -> Option<Option<&Preview>> {
        let (at, preview) = self.read.get(&s.path)?;
        (*at == s.modified).then_some(preview.as_ref())
    }

    fn put(&mut self, path: PathBuf, at: SystemTime, preview: Option<Preview>) {
        if self.read.len() >= PREVIEWS_KEPT {
            self.read.clear();
        }
        self.read.insert(path, (at, preview));
    }
}

impl Picker {
    pub fn new(window: &mut Window, cx: &mut Context<Workspace>) -> Picker {
        let query = cx.new(|cx| InputState::new(window, cx).placeholder(TITLES));
        let changes = cx.subscribe(&query, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.refilter(None, cx);
                cx.notify();
            }
        });
        Picker {
            query,
            selected: 0,
            matches: Vec::new(),
            scroll: UniformListScrollHandle::new(),
            inside: false,
            hits: Vec::new(),
            printed: Vec::new(),
            slept: HashMap::new(),
            index: Arc::default(),
            searching: false,
            busy_since: None,
            busy_wake: None,
            keep: None,
            end: End::All,
            search: None,
            previews: Previews::default(),
            file: None,
            _changes: changes,
        }
    }

    pub fn query(&self, cx: &App) -> String {
        self.query.read(cx).value().to_string()
    }

    // Searching inside long enough to say so, or reading which sessions
    // edited a `file:`: the spinner shows.
    pub fn searching(&self) -> bool {
        self.busy_shown(Instant::now()) || self.file.as_ref().is_some_and(|f| f.reading().is_some())
    }

    fn busy_shown(&self, now: Instant) -> bool {
        busy_shown(self.busy_since, now)
    }

    // A search inside stopped or finished: no spinner.
    fn not_busy(&mut self) {
        self.searching = false;
        self.busy_since = None;
        self.busy_wake = None;
    }

    pub fn inside(&self) -> bool {
        self.inside
    }

    pub fn step(&mut self, step: isize) {
        self.keep = None;
        self.select(stepped(&self.matches, self.selected, step));
    }

    fn select(&mut self, index: usize) {
        self.selected = index;
        // A heading right above the first row scrolls into view with it.
        let shown = match index.checked_sub(1) {
            Some(above) if !self.matches[above].selectable() => above,
            _ => index,
        };
        self.scroll.scroll_to_item(shown, ScrollStrategy::Nearest);
    }

    fn selected(&self) -> Option<Item> {
        self.matches
            .get(self.selected)
            .copied()
            .filter(|i| i.selectable())
    }

    // Searching inside, every row is a session; their places in the list.
    fn found(&self) -> Vec<usize> {
        self.matches
            .iter()
            .filter_map(|&item| match item {
                Item::Session(i) => Some(i),
                _ => None,
            })
            .collect()
    }

    fn clear_hits(&mut self) {
        self.matches.clear();
        self.hits.clear();
        self.printed.clear();
        self.end = End::All;
        self.select(0);
    }

    // The lines the tabs printed, at the top of a search inside that is
    // starting over, with the highlight on the first.
    fn set_printed(&mut self, printed: Vec<Printed>) {
        self.printed = printed;
        self.matches = inside_items(self.printed.len(), &[]);
        self.select(first_selectable(&self.matches, 0));
    }

    // Where the sessions start in `matches`, under the tabs' lines.
    fn lead(&self) -> usize {
        (self.matches.iter())
            .position(|item| matches!(item, Item::Session(_)))
            .unwrap_or(self.matches.len())
    }

    // session_of, and for a tab's line the session that tab runs.
    fn session_of<'a>(
        &self,
        item: Item,
        list: &'a [Session],
        kennel: &Kennel,
    ) -> Option<&'a Session> {
        let Item::Printed(at) = item else {
            return session_of(item, list, kennel);
        };
        let tab = kennel.by_id(self.printed.get(at)?.tab)?;
        let id = tab.spec.session.as_deref()?;
        (list.iter()).find(|s| s.provider == tab.spec.provider && s.id == id)
    }

    // The snippet for the session row at `ix`.
    fn session_hit(&self, ix: usize) -> Option<&Hit> {
        self.hits.get(ix.checked_sub(self.lead())?)
    }

    // The highlight among the sessions only, None while it is on a tab's
    // line, which stays where it is as sessions land under it.
    fn session_selected(&self) -> Option<usize> {
        self.selected.checked_sub(self.lead())
    }

    // Puts the rows back together around `found`, the sessions; `index`
    // is the highlighted one among them.
    fn set_found(&mut self, found: &[usize], index: Option<usize>) {
        let on_printed = self.selected;
        self.matches = inside_items(self.printed.len(), found);
        let index = match index {
            Some(index) => index + self.lead(),
            None => on_printed,
        };
        self.select(first_selectable(&self.matches, index));
    }

    fn add_hits(&mut self, batch: Vec<(usize, Hit)>, list: &[Session]) {
        let mut found = self.found();
        let selected = self.session_selected();
        let index = add_hits(&mut found, &mut self.hits, selected, batch);
        let mut index = selected.map(|_| index);
        let is_kept = |m: &usize| list.get(*m).map(|s| &s.id) == self.keep.as_ref();
        if self.keep.is_some()
            && let Some(at) = found.iter().position(is_kept)
        {
            index = Some(at);
            self.keep = None;
        }
        self.set_found(&found, index);
    }

    // The session list was read again, in a new order.
    fn follow(&mut self, old: &[Session], new: &[Session]) {
        let at: HashMap<&Path, usize> = new
            .iter()
            .enumerate()
            .map(|(i, s)| (s.path.as_path(), i))
            .collect();
        let moved = |m: usize| at.get(old.get(m)?.path.as_path()).copied();
        let mut found = self.found();
        let selected = self.session_selected();
        let index = follow(&mut found, &mut self.hits, selected, moved);
        self.set_found(&found, selected.map(|_| index));
    }
}

// The row `step` rows away from `from`, kept inside the list. Landing on a
// heading goes on past it, or back the other way at the top.
fn stepped(items: &[Item], from: usize, step: isize) -> usize {
    let Some(last) = items.len().checked_sub(1) else {
        return 0;
    };
    let at = (from as isize + step).clamp(0, last as isize) as usize;
    let ok = |&i: &usize| items[i].selectable();
    let (ahead, behind) = if step < 0 {
        ((0..=at).rev().find(ok), (at..=last).find(ok))
    } else {
        ((at..=last).find(ok), (0..at).rev().find(ok))
    };
    ahead.or(behind).unwrap_or(from)
}

// `at` if a row can be selected there, else the first one that can.
fn first_selectable(items: &[Item], at: usize) -> usize {
    if items.get(at).is_some_and(|i| i.selectable()) {
        return at;
    }
    items.iter().position(|i| i.selectable()).unwrap_or(0)
}

// The rows of a search inside: what the tabs printed first, under their own
// heading, then the sessions. With no tab's line there are no headings, as
// before tabs were searched.
fn inside_items(printed: usize, sessions: &[usize]) -> Vec<Item> {
    let rows = sessions.iter().copied().map(Item::Session);
    if printed == 0 {
        return rows.collect();
    }
    let mut items = vec![Item::Heading("In Your Tabs")];
    items.extend((0..printed).map(Item::Printed));
    if !sessions.is_empty() {
        items.push(Item::Heading("Sessions"));
        items.extend(rows);
    }
    items
}

// Each tab's lines, in the sidebar's order, PER_TAB from a tab and IN_TABS
// in all at most.
fn printed_in(tabs: Vec<(u64, String, bool, Vec<Found>)>) -> Vec<Printed> {
    let lines = tabs.into_iter().flat_map(|(tab, name, asleep, found)| {
        found.into_iter().take(PER_TAB).map(move |found| Printed {
            tab,
            name: name.clone(),
            asleep,
            found,
        })
    });
    lines.take(IN_TABS).collect()
}

// The footer's word for `n` lines found in the tabs.
fn lines_in_tabs(n: usize) -> String {
    match n {
        1 => "1 line in your tabs".into(),
        n => format!("{n} lines in your tabs"),
    }
}

// Under the empty state of a title search, as the library says it.
pub(super) fn titles_line() -> String {
    format!("{} searches inside every session", keys::fixed("tab"))
}

// What a search inside that found nothing left out, under its title.
pub(super) fn searched(end: End) -> String {
    match end {
        End::Newest(0) => "The newest session is too big to search in memory".into(),
        End::Newest(1) => "Only the newest session fits in memory to search".into(),
        End::Newest(n) => format!("Only the newest {n} sessions fit in memory to search"),
        _ => "Tool output and thinking are left out".into(),
    }
}

// The picker and the library with no session on disk at all: where they
// come from, and the key that starts one.
pub(super) const NO_SESSIONS: &str = "No Claude or Codex sessions yet";

pub(super) fn no_sessions_line() -> String {
    keys::fill(
        "Claude and Codex save each session on this computer, and Kennel lists them here\
         [. {new-tab} starts one.]",
    )
}

// The footer's word for `n` sessions listed. How a search inside ended only
// Whether a search that began reading at `since` has run long enough for
// its spinner. The library's search goes by it too.
pub(super) fn busy_shown(since: Option<Instant>, now: Instant) -> bool {
    since.is_some_and(|since| now.duration_since(since) >= BUSY_DELAY)
}

// counts while searching inside: a title filter lists every session.
fn sessions_count(end: End, inside: bool, n: usize) -> String {
    let end = if inside { end } else { End::All };
    match (end, n) {
        (End::More, n) => format!("{n}+ sessions"),
        // A match came from a session searched, so `n` is at least 1.
        (End::Newest(1), _) => "1 session, the only one that fit".into(),
        (End::Newest(of), n) => format!("{n} of the newest {of} sessions"),
        (End::All, 1) => "1 session".into(),
        (End::All, n) => format!("{n} sessions"),
    }
}

// Each batch goes in among the rows by its place in the list, newest first.
// The highlight stays on the session under it, so a row landing above it as
// enter is pressed never swaps what opens. Returns the highlighted row.
fn add_hits(
    matches: &mut Vec<usize>,
    hits: &mut Vec<Hit>,
    selected: Option<usize>,
    batch: Vec<(usize, Hit)>,
) -> usize {
    let kept = selected.and_then(|at| matches.get(at)).copied();
    for (session, hit) in batch {
        let at = matches.partition_point(|&m| m < session);
        matches.insert(at, session);
        hits.insert(at, hit);
    }
    kept.and_then(|k| matches.iter().position(|&m| m == k))
        .unwrap_or(0)
}

// Rows found inside follow their sessions to the places `moved` gives them
// in a list read again, so none shows another session's snippet or opens
// the wrong one; the sessions gone are dropped. Returns the highlighted row.
fn follow(
    matches: &mut Vec<usize>,
    hits: &mut Vec<Hit>,
    selected: Option<usize>,
    moved: impl Fn(usize) -> Option<usize>,
) -> usize {
    let kept = selected.and_then(|at| matches.get(at)).copied();
    let mut rows: Vec<(usize, Hit, bool)> = matches
        .drain(..)
        .zip(hits.drain(..))
        .filter_map(|(m, hit)| Some((moved(m)?, hit, Some(m) == kept)))
        .collect();
    rows.sort_by_key(|row| row.0);
    let index = rows.iter().position(|row| row.2).unwrap_or(0);
    for (to, hit, _) in rows {
        matches.push(to);
        hits.push(hit);
    }
    index
}

// Tells a search still running in the background to give up once nobody
// waits for its results.
struct Stop(Arc<AtomicBool>);

impl Drop for Stop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

impl Workspace {
    pub(super) fn scan(&mut self, cx: &mut Context<Workspace>) {
        if self.scanning {
            return;
        }
        self.scanning = true;
        let accounts = self.kennel.accounts();
        cx.spawn(async move |this, cx| {
            let list = cx
                .background_spawn(async move { sessions::scan(&accounts) })
                .await;
            let _ = this.update(cx, |this, cx| {
                // The highlight stays on its row while the rows under it move.
                let kept = this.highlighted();
                this.scanning = false;
                if let Some(Overlay::Picker(picker)) = &mut this.overlay
                    && picker.inside
                {
                    picker.follow(this.sessions.as_deref().unwrap_or_default(), &list);
                }
                this.library_follow(&list);
                this.sessions = Some(list);
                this.refilter(kept, cx);
                this.refilter_library(cx);
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn highlighted(&self) -> Option<Keep> {
        let Some(Overlay::Picker(picker)) = &self.overlay else {
            return None;
        };
        match picker.selected()? {
            Item::Closed(at) => Some(Keep::Closed(at)),
            Item::Session(i) => Some(Keep::Session(self.sessions.as_ref()?.get(i)?.id.clone())),
            Item::Printed(_) | Item::Heading(_) => None,
        }
    }

    // Searches what every tab printed for `query`: an awake tab's
    // scrollback and screen, a sleeping tab's last screen when it kept one.
    // Each awake tab's terminal is read for the moment its search takes, on
    // this thread, where its output lands too.
    fn search_tabs(
        &self,
        query: &str,
        slept: &HashMap<String, Option<Rc<Screen>>>,
        cx: &App,
    ) -> Vec<Printed> {
        let Some(mut regex) = term::search_query(query) else {
            return Vec::new();
        };
        let mut tabs = Vec::new();
        for tab in &self.kennel.tabs {
            let found = match &tab.status {
                Status::Running(run) => run.view.read(cx).find_first(&mut regex, PER_TAB),
                Status::Sleeping => match self.last_screen(tab, slept) {
                    Some(screen) => screen.find_first(&mut regex, PER_TAB),
                    None => Vec::new(),
                },
                _ => Vec::new(),
            };
            if !found.is_empty() {
                tabs.push((tab.id, tab.name(), !tab.running(), found));
            }
        }
        printed_in(tabs)
    }

    // A sleeping tab's last screen, in memory already for its card or read
    // for the picker.
    fn last_screen(
        &self,
        tab: &Tab,
        slept: &HashMap<String, Option<Rc<Screen>>>,
    ) -> Option<Rc<Screen>> {
        let name = tab
            .spec
            .screen
            .as_deref()
            .filter(|_| self.prefs.keep_screens)?;
        self.screens
            .kept(name)
            .or_else(|| slept.get(name).cloned().flatten())
    }

    // The sleeping tabs' screens neither a card nor an earlier search has
    // read yet.
    fn unread_screens(&self) -> Vec<String> {
        let Some(Overlay::Picker(picker)) = &self.overlay else {
            return Vec::new();
        };
        if !self.prefs.keep_screens {
            return Vec::new();
        }
        (self.kennel.tabs.iter())
            .filter(|tab| matches!(tab.status, Status::Sleeping))
            .filter_map(|tab| tab.spec.screen.clone())
            .filter(|name| self.screens.kept(name).is_none() && !picker.slept.contains_key(name))
            .collect()
    }

    // Selects the row `keep` names if it still matches, else the first.
    pub(super) fn refilter(&mut self, keep: Option<Keep>, cx: &mut Context<Workspace>) {
        let Some(Overlay::Picker(picker)) = &self.overlay else {
            return;
        };
        let query = picker.query(cx);
        let known = self.known();
        let words = known.filter(&query);
        let file = (words.file.as_deref())
            .map(|f| filter::resolve(f, &self.file_base(None), &self.kennel.home));
        self.want_file(Owner::Picker, file, cx);
        let Some(Overlay::Picker(picker)) = &mut self.overlay else {
            return;
        };
        if picker.inside {
            let keep = match keep {
                Some(Keep::Session(id)) => Some(id),
                _ => None,
            };
            self.search_inside(keep, cx);
            return;
        }
        picker.search = None;
        picker.not_busy();
        picker.hits.clear();
        picker.printed.clear();
        picker.end = End::All;
        let list = self.sessions.as_deref().unwrap_or_default();
        let edited = picker.file.as_ref().and_then(FileLookup::found);
        let facts = known.facts(&self.kennel.home, &self.cut_left, edited.as_deref());
        picker.matches = filter_with(list, &self.kennel, &words, &facts);
        let index = keep
            .and_then(|keep| {
                picker.matches.iter().position(|&item| match (&keep, item) {
                    (Keep::Closed(a), Item::Closed(b)) => *a == b,
                    (Keep::Session(id), Item::Session(i)) => list[i].id == *id,
                    _ => false,
                })
            })
            .unwrap_or(0);
        picker.select(first_selectable(&picker.matches, index));
    }

    pub(super) fn toggle_inside(&mut self, window: &mut Window, cx: &mut Context<Workspace>) {
        let Some(Overlay::Picker(picker)) = &mut self.overlay else {
            return;
        };
        picker.inside = !picker.inside;
        let placeholder = if picker.inside { INSIDE } else { TITLES };
        let query = picker.query.clone();
        query.update(cx, |query, cx| {
            query.set_placeholder(placeholder, window, cx)
        });
        self.refilter(None, cx);
        cx.notify();
    }

    // Starts the search for the current query over, once typing pauses. The
    // rows found for the last query stay until it starts, so they don't
    // blink away on every key. What the tabs printed is searched first, in
    // one go; matches in sessions stream in under it as files are read.
    // Filter words narrow the sessions searched, and leave out what the
    // tabs printed, which no session's words describe.
    fn search_inside(&mut self, keep: Option<String>, cx: &mut Context<Workspace>) {
        let known = self.known();
        let Some(Overlay::Picker(picker)) = &mut self.overlay else {
            return;
        };
        picker.keep = keep;
        let typed = picker.query(cx);
        let query = filter::plain(&typed);
        let list = self.sessions.as_deref().unwrap_or_default();
        if search::needle(&query).is_none() {
            picker.search = None;
            picker.not_busy();
            picker.clear_hits();
            return;
        }
        let words = known.filter(&typed);
        let edited = picker.file.as_ref().and_then(FileLookup::found);
        let facts = known.facts(&self.kennel.home, &self.cut_left, edited.as_deref());
        let places: Vec<usize> = (0..list.len())
            .filter(|&i| filter::keeps(&words, &list[i], &facts))
            .collect();
        let tabs_too = !words.narrows();
        let targets: Vec<_> = (places.iter())
            .map(|&i| (list[i].provider, list[i].path.clone()))
            .collect();
        let index = picker.index.clone();
        let dir = self.kennel.state_dir().to_path_buf();
        // Results not final, so an empty list says it is searching, not
        // that nothing matched; the spinner waits for the search itself.
        picker.searching = true;
        picker.busy_since = None;
        picker.busy_wake = None;
        picker.search = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(DEBOUNCE).await;
            let _ = this.update(cx, |this, cx| {
                if let Some(Overlay::Picker(picker)) = &mut this.overlay {
                    picker.busy_since = Some(Instant::now());
                    // One frame when the spinner is due, which the spinner's
                    // own steps don't give under reduced motion.
                    picker.busy_wake = Some(cx.spawn(async |this, cx| {
                        cx.background_executor().timer(BUSY_DELAY).await;
                        this.update(cx, |_, cx| cx.notify()).ok();
                    }));
                }
            });
            // Sleeping tabs' screens are read once, on the first search.
            let unread = (this.update(cx, |this, _| this.unread_screens())).unwrap_or_default();
            if !unread.is_empty() {
                let read = cx
                    .background_spawn(async move {
                        (unread.into_iter())
                            .map(|name| {
                                let screen = still::load(&dir, &name);
                                (name, screen)
                            })
                            .collect::<Vec<_>>()
                    })
                    .await;
                let _ = this.update(cx, |this, _| {
                    if let Some(Overlay::Picker(picker)) = &mut this.overlay {
                        for (name, screen) in read {
                            picker.slept.insert(name, screen.map(Rc::new));
                        }
                    }
                });
            }
            let tabs_query = query.clone();
            let stop = Arc::new(AtomicBool::new(false));
            let _stop = Stop(stop.clone());
            let (found, hits) = async_channel::unbounded();
            let work = cx.background_spawn(async move {
                search::search(&targets, &query, &index, &stop, &|at, hit| {
                    let _ = found.send_blocking((places[at], hit));
                })
            });
            // The last query's rows stay until the new ones replace them in
            // one frame: lines the tabs printed at once, else the first
            // sessions found, else the search's end. Never an empty list
            // between, which would shrink the palette and grow it again.
            let mut pending = this
                .update(cx, |this, cx| {
                    let printed = match &this.overlay {
                        Some(Overlay::Picker(picker)) if tabs_too => {
                            this.search_tabs(&tabs_query, &picker.slept, cx)
                        }
                        _ => Vec::new(),
                    };
                    if printed.is_empty() {
                        return Some(printed);
                    }
                    if let Some(Overlay::Picker(picker)) = &mut this.overlay {
                        picker.clear_hits();
                        picker.set_printed(printed);
                    }
                    cx.notify();
                    None
                })
                .ok()
                .flatten();
            while let Ok(first) = hits.recv().await {
                let batch = iter::once(first)
                    .chain(iter::from_fn(|| hits.try_recv().ok()))
                    .collect();
                let fresh = pending.take();
                let _ = this.update(cx, |this, cx| {
                    if let Some(Overlay::Picker(picker)) = &mut this.overlay {
                        if let Some(printed) = fresh {
                            picker.clear_hits();
                            picker.set_printed(printed);
                        }
                        picker.add_hits(batch, this.sessions.as_deref().unwrap_or_default());
                    }
                    cx.notify();
                });
            }
            let end = work.await;
            let _ = this.update(cx, |this, cx| {
                if let Some(Overlay::Picker(picker)) = &mut this.overlay {
                    if let Some(printed) = pending {
                        picker.clear_hits();
                        picker.set_printed(printed);
                    }
                    picker.not_busy();
                    picker.end = end;
                }
                cx.notify();
            });
        }));
    }

    pub(super) fn submit_picker(
        &mut self,
        picker: Picker,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let list = self.sessions.as_deref().unwrap_or_default();
        let session = match picker.selected() {
            Some(Item::Closed(at)) => {
                // Back in its place first, so it fades as esc would take it.
                self.overlay = Some(Overlay::Picker(picker));
                self.close_overlay(window, cx);
                self.reopen_closed(at, window, cx);
                self.locate_active();
                return;
            }
            Some(Item::Printed(at)) => {
                let printed = picker.printed.get(at).cloned();
                let query = search::needle(&filter::plain(&picker.query(cx))).unwrap_or_default();
                self.overlay = Some(Overlay::Picker(picker));
                self.close_overlay(window, cx);
                if let Some(printed) = printed {
                    self.go_to_printed(&printed, &query, window, cx);
                }
                return;
            }
            Some(Item::Session(i)) => list.get(i).cloned(),
            _ => None,
        };
        let Some(session) = session else {
            self.overlay = Some(Overlay::Picker(picker));
            return;
        };
        self.overlay = Some(Overlay::Picker(picker));
        self.close_overlay(window, cx);
        let then =
            |this: &mut Workspace, _: &mut Window, _: &mut Context<Workspace>| this.locate_active();
        self.open_looked(session, Some(Box::new(then)), window, cx);
    }

    // To the tab that printed the line, with its find bar open on the match,
    // the query in it as search inside took it. A sleeping tab shows its
    // last screen under its card, where the find bar has nothing to search,
    // so going there is all.
    fn go_to_printed(
        &mut self,
        printed: &Printed,
        query: &str,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let Some(index) = self.kennel.index_of(printed.tab) else {
            return;
        };
        self.show(index, window, cx);
        self.locate_active();
        let view = self.kennel.tabs.get(index).and_then(Tab::view).cloned();
        if let Some(view) = view.filter(|_| !printed.asleep) {
            view.update(cx, |view, cx| {
                view.open_at(query, &printed.found, window, cx)
            });
        }
    }

    // A ring on the row of the tab a session landed in, new or already
    // open, so the eye finds it in the sidebar.
    pub(super) fn locate_active(&mut self) {
        if let Some(id) = self.kennel.tab().map(|t| t.id) {
            self.fx.locate = Some((id, Instant::now()));
        }
    }

    pub(super) fn render_picker(&mut self, cx: &mut Context<Workspace>) -> AnyElement {
        let t = theme::tokens(cx).clone();
        self.want_preview(cx);
        let typed = match &self.overlay {
            Some(Overlay::Picker(picker)) => picker.query(cx),
            _ => return Empty.into_any_element(),
        };
        let words = self.known().filter(&typed);
        let chips = self.filter_chips(&words, Owner::Picker, cx);
        let Some(Overlay::Picker(picker)) = &self.overlay else {
            return Empty.into_any_element();
        };
        let count = picker.matches.len();
        let query = picker.query(cx);
        let scroll = picker.scroll.clone();
        let inside = picker.inside;
        let busy = self.scanning || picker.busy_shown(Instant::now());
        // Which way tab searches, and a click to switch for the mouse. Under
        // the pointer the badge's fill deepens, as a button's would.
        let (label, tone, flip) = if inside {
            ("Inside", Tone::Accent, "Search titles")
        } else {
            ("Titles", Tone::Neutral, "Search inside every session")
        };
        let scope = badge_button("scope", label, tone, &t)
            .tooltip(tooltip(flip, Some("tab")))
            .tooltip_show_delay(tooltip_delay())
            .on_click(cx.listener(|this, _, window, cx| this.toggle_inside(window, cx)));
        // While the first scan has nothing to list, the list says so with a
        // spinner of its own; one up here too would be twice.
        let first_scan = self.sessions.is_none() && count == 0;
        let spinner =
            (busy && !first_scan).then(|| marks::spinner(t.text_muted).into_any_element());
        let header = search_row(
            &picker.query,
            "Search sessions",
            spinner.into_iter().chain([scope.into_any_element()]),
            &t,
        );
        let body = if count > 0 {
            let (row, max) = if inside {
                (HIT_ROW, MAX_HIT_ROWS)
            } else {
                (ROW, MAX_ROWS)
            };
            let list = uniform_list(
                "sessions",
                count,
                cx.processor(|this, range: Range<usize>, window, cx| {
                    this.picker_rows(range, window, cx)
                }),
            );
            palette_list(list, &scroll, row * count.min(max) as f32, "Sessions", &t)
        } else {
            palette_empty(self.picker_empty(&query, &t), &t)
        };
        // The foot: the count, then the keys for what the list does, each
        // a quiet button for the mouse. The chip up in the search row says
        // which way it searches; tab here says where tab goes next.
        let open = footer_hint("picker-open", Some(keys::fixed("enter")), "Open", &t).on_click(
            cx.listener(|this, _, window, cx| {
                if let Some(Overlay::Picker(picker)) = this.overlay.take() {
                    this.submit_picker(picker, window, cx);
                }
            }),
        );
        let flip = if inside { "Titles" } else { "Inside" };
        let mode = footer_hint("search-mode", Some(keys::fixed("tab")), flip, &t)
            .on_click(cx.listener(|this, _, window, cx| this.toggle_inside(window, cx)));
        // The whole page, the query going along.
        let library = footer_hint("picker-library", keys::first("library"), "Library", &t)
            .on_click(cx.listener(|this, _, window, cx| {
                this.open_library(&crate::actions::OpenLibrary, window, cx)
            }));
        let open = (count > 0).then(|| open.into_any_element());
        let actions = open
            .into_iter()
            .chain([mode.into_any_element(), library.into_any_element()]);
        let footer = palette_footer(self.picker_count(&query), actions, &t);
        let preview = (count > 0).then(|| self.picker_preview(&t, cx));
        let content = div()
            .flex()
            .flex_col()
            .min_h_0()
            .child(header)
            .children(chips)
            .child(body)
            .children(preview)
            .child(footer);
        self.session_keys(content, cx).into_any_element()
    }

    // The session the picker's or the library's highlight is on, if it has
    // one: a closed shell tab has none.
    pub(super) fn highlighted_session(&self) -> Option<Session> {
        let list = self.sessions.as_deref().unwrap_or_default();
        match &self.overlay {
            Some(Overlay::Picker(picker)) => picker
                .selected()
                .and_then(|item| picker.session_of(item, list, &self.kennel))
                .cloned(),
            Some(Overlay::Library(library)) => library
                .selected_session()
                .and_then(|i| list.get(i))
                .cloned(),
            _ => None,
        }
    }

    // The keys that act on the highlighted session, in the picker and the
    // library alike. Without one they do nothing. The key that copies the
    // last answer is the window's, and copies this session's here instead
    // of the active tab's.
    pub(super) fn session_keys(&self, el: Div, cx: &mut Context<Workspace>) -> Div {
        el.on_action(cx.listener(|this, _: &ForkSession, window, cx| {
            if let Some(session) = this.highlighted_session() {
                this.ask_fork(session, window, cx);
            }
        }))
        .on_action(cx.listener(|this, _: &CopyAnswer, _, cx| {
            if let Some(session) = this.highlighted_session() {
                this.copy_session_answer(&session, cx);
            }
        }))
        .on_action(cx.listener(|this, _: &CopySessionId, _, cx| {
            if let Some(session) = this.highlighted_session() {
                this.copy_session_id(&session, cx);
            }
        }))
        .on_action(cx.listener(|this, _: &CopyTranscriptPath, _, cx| {
            if let Some(session) = this.highlighted_session() {
                this.copy_transcript_path(&session, cx);
            }
        }))
        .on_action(cx.listener(|this, _: &HandOffSession, window, cx| {
            if let Some(session) = this.highlighted_session() {
                this.hand_off_session(&session, window, cx);
            }
        }))
    }

    // What the preview offers the mouse: fork, as a quiet button, only
    // when `fork` (claude is the one agent kennel forks), and the agent's
    // last answer to copy, as an icon. The session's id and its
    // transcript's path keep their keys (session_keys) and the key sheet.
    pub(super) fn session_buttons(
        &self,
        fork: bool,
        prefix: &'static str,
        size: Size,
        t: &Tokens,
        cx: &mut Context<Workspace>,
    ) -> Vec<AnyElement> {
        let fork = fork.then(|| {
            button_sized(
                SharedString::from(format!("{prefix}-fork")),
                "Fork",
                Kind::Ghost,
                size,
                t,
            )
            .tooltip(action_tooltip("Fork into a new tab", "session-fork"))
            .tooltip_show_delay(tooltip_delay())
            .on_click(cx.listener(|this, _, window, cx| {
                if let Some(session) = this.highlighted_session() {
                    this.ask_fork(session, window, cx);
                }
            }))
            .into_any_element()
        });
        let answer = icon_button(
            SharedString::from(format!("{prefix}-copy-answer")),
            "icons/copy.svg",
            "Copy the agent's last answer",
            t,
        )
        .tooltip(action_tooltip(
            "Copy the agent's last answer",
            "copy-answer",
        ))
        .tooltip_show_delay(tooltip_delay())
        .on_click(cx.listener(|this, _, _, cx| {
            if let Some(session) = this.highlighted_session() {
                this.copy_session_answer(&session, cx);
            }
        }));
        fork.into_iter()
            .chain([answer.into_any_element()])
            .collect()
    }

    // Starts reading the highlighted session's preview, unless it is read
    // or being read already. A read for a row the highlight left stops.
    fn want_preview(&mut self, cx: &mut Context<Workspace>) {
        let list = self.sessions.as_deref().unwrap_or_default();
        let Some(Overlay::Picker(picker)) = &mut self.overlay else {
            return;
        };
        let Some(s) = picker
            .selected()
            .and_then(|item| picker.session_of(item, list, &self.kennel))
        else {
            picker.previews.reading = None;
            return;
        };
        let reading = picker.previews.reading.as_ref().map(|r| &r.0);
        if picker.previews.get(s).is_some() || reading == Some(&s.path) {
            return;
        }
        let (provider, path, at) = (s.provider, s.path.clone(), s.modified);
        let stop = Arc::new(AtomicBool::new(false));
        let (flag, file) = (stop.clone(), path.clone());
        let task = cx.spawn(async move |this, cx| {
            let preview = cx
                .background_spawn(async move { facts::preview(provider, &file, &flag) })
                .await;
            let _ = this.update(cx, |this, cx| {
                if let Some(Overlay::Picker(picker)) = &mut this.overlay {
                    picker.previews.reading = None;
                    picker.previews.put(path, at, preview);
                }
                cx.notify();
            });
        });
        picker.previews.reading = Some((s.path.clone(), task, Stop(stop)));
    }

    // Under the list, the highlighted session's first prompt and last
    // messages as plain lines of text, one each and cut to fit, with what
    // can be done with it. It stands the same height whatever the row, so
    // the palette never jumps as the highlight moves; while a transcript is
    // read, for a moment, its lines are blank.
    fn picker_preview(&self, t: &Tokens, cx: &mut Context<Workspace>) -> AnyElement {
        let list = self.sessions.as_deref().unwrap_or_default();
        let Some(Overlay::Picker(picker)) = &self.overlay else {
            return Empty.into_any_element();
        };
        let session = picker
            .selected()
            .and_then(|item| picker.session_of(item, list, &self.kennel));
        let note = |text: &'static str| {
            div()
                .h(px(PREVIEW_LINE))
                .typ(Type::Small)
                .text_color(t.text_muted)
                .child(text)
                .into_any_element()
        };
        let lines: Vec<AnyElement> = match session.map(|s| (s, picker.previews.get(s))) {
            None => vec![note("No transcript to show for this tab")],
            Some((_, None)) => Vec::new(),
            Some((_, Some(None))) => vec![note(
                "Couldn't read this session's transcript. It may have moved or been cleaned up.",
            )],
            Some((s, Some(Some(preview)))) => {
                let lines = preview_lines(preview);
                if lines.is_empty() {
                    vec![note("Nothing said in it yet")]
                } else {
                    lines
                        .into_iter()
                        .map(|(who, text)| said_line(who, s.provider, text, t))
                        .collect()
                }
            }
        };
        let buttons = session
            .map(|s| {
                let fork = s.provider == Provider::Claude;
                self.session_buttons(fork, "picker", Size::Sm, t, cx)
            })
            .unwrap_or_default();
        div()
            .flex_none()
            .child(divider(false, t))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(S4))
                    .h(px(PREVIEW))
                    .px(px(ROW_X))
                    .py(px(S8))
                    .overflow_hidden()
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .gap(px(S2))
                            .h(px(H_CTRL_SM))
                            // The copy button's face and hit area hang past
                            // the column, so its icon ends where the ages do.
                            .mr(px(-((H_ICON_BUTTON - ICON) / 2. + S2)))
                            .child(
                                div()
                                    .flex_1()
                                    .typ(Type::Small)
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(t.text_muted)
                                    .child("Where It Stopped"),
                            )
                            .children(buttons),
                    )
                    .child(div().flex().flex_col().gap(px(S2)).children(lines)),
            )
            .into_any_element()
    }

    // The tab a row's session is open in, if one is.
    fn open_tab_of(&self, item: Item) -> Option<&Tab> {
        let id = match item {
            Item::Closed(at) => self.kennel.closed.get(at)?.tab.session.as_deref()?,
            Item::Session(i) => self.sessions.as_ref()?.get(i)?.id.as_str(),
            Item::Printed(at) => {
                let Some(Overlay::Picker(picker)) = self.listed_overlay() else {
                    return None;
                };
                return self.kennel.by_id(picker.printed.get(at)?.tab);
            }
            Item::Heading(_) => return None,
        };
        self.kennel.tabs.get(self.kennel.with_session(id)?)
    }

    // The footer's count: "2 closed · 10 sessions", or searching inside,
    // how many sessions said it ("8+" when more did than are listed). An
    // empty list says so itself, so it has none.
    fn picker_count(&self, query: &str) -> String {
        let Some(Overlay::Picker(picker)) = &self.overlay else {
            return String::new();
        };
        if self.sessions.is_none() && !picker.matches.is_empty() {
            return "Reading sessions…".into();
        }
        if let Some(reading) = picker.file.as_ref().and_then(FileLookup::reading) {
            return reading;
        }
        // Titles searched and none found still count: "0 sessions" says the
        // list was read and came up empty, not that it is still coming.
        let typed = !query.trim().is_empty();
        if picker.matches.is_empty()
            && !picker.inside
            && typed
            && picker.file.is_none()
            && self.sessions.is_some()
        {
            return sessions_count(picker.end, false, 0);
        }
        if picker.matches.is_empty() || (picker.inside && !typed) {
            return String::new();
        }
        let of = |want: fn(&Item) -> bool| picker.matches.iter().filter(|i| want(i)).count();
        let closed = of(|i| matches!(i, Item::Closed(_)));
        let printed = of(|i| matches!(i, Item::Printed(_)));
        let sessions = of(|i| matches!(i, Item::Session(_)));
        let sessions = sessions_count(picker.end, picker.inside, sessions);
        if closed > 0 {
            format!("{closed} closed · {sessions}")
        } else if printed > 0 {
            format!("{} · {sessions}", lines_in_tabs(printed))
        } else {
            sessions
        }
    }

    // What the list says when it is empty: what this place is for, and what
    // to type next.
    fn picker_empty(&self, query: &str, t: &Tokens) -> AnyElement {
        let inside = matches!(&self.overlay, Some(Overlay::Picker(p)) if p.inside);
        let searching = matches!(&self.overlay, Some(Overlay::Picker(p)) if p.searching);
        let spins =
            matches!(&self.overlay, Some(Overlay::Picker(p)) if p.busy_shown(Instant::now()));
        let end = match &self.overlay {
            Some(Overlay::Picker(p)) => p.end,
            _ => End::All,
        };
        let query = query.trim();
        let busy = |what: String, spins: bool| busy_line(what, spins, t).into_any_element();
        // Only gpui-kit's bundled icons load, so a page of text stands for
        // what was said.
        let inside_icon = IconName::FileText.path();
        let said = filter::plain(query);
        let file = match &self.overlay {
            Some(Overlay::Picker(p)) => p.file.as_ref(),
            _ => None,
        };
        let reading = file.and_then(FileLookup::reading);
        if self.sessions.is_some()
            && let Some(reading) = reading
        {
            busy(reading, true)
        } else if self.sessions.is_none() {
            loading_state(LOOKING, Some(LOOKING_LINE), t).into_any_element()
        } else if inside && said.trim().is_empty() {
            let line = "Type a word from a conversation or from what a tab printed";
            empty_state(inside_icon, "Search inside every session", line, t).into_any_element()
        } else if inside && searching {
            let count = self.sessions.as_ref().map_or(0, Vec::len);
            busy(format!("Searching {count} sessions…"), spins)
        } else if inside {
            let title = format!("Nothing said or printed matches {}", quoted(&said));
            let line = searched(end);
            empty_state(inside_icon, title, line, t).into_any_element()
        } else if query.is_empty() {
            empty_state("icons/inbox.svg", NO_SESSIONS, no_sessions_line(), t).into_any_element()
        } else if file.is_some() {
            let title = format!("No session matches {}", quoted(query));
            let line = "file: reads the sessions that worked in or around its folder";
            empty_state(IconName::Search.path(), title, line, t).into_any_element()
        } else {
            // Only titles and folders were searched, as the library says it:
            // what was said may still have it, one key away.
            let title = format!("No title or folder has {}", quoted(query));
            empty_state(IconName::Search.path(), title, titles_line(), t).into_any_element()
        }
    }

    fn picker_rows(
        &mut self,
        range: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> Vec<AnyElement> {
        let t = theme::tokens(cx).clone();
        let Some(Overlay::Picker(picker)) = self.listed_overlay() else {
            return Vec::new();
        };
        let list = self.sessions.as_deref().unwrap_or_default();
        // The path column, a share of the row inside its padding and the
        // list's, in the UI font's chars.
        let row_width = picker_width(window) - px(2. * (LIST_PAD + INSET_X));
        let path_width = row_width * PATH_SHARE;
        let path_chars = (path_width / px(UI_AVG)).floor().max(6.) as usize;
        // Searching titles, the words typed show in bold where they matched.
        let words: Vec<String> = match picker.inside {
            true => Vec::new(),
            false => filter::parse(&picker.query(cx)).words,
        };
        let edited = picker.file.as_ref().and_then(FileLookup::found);
        let now = SystemTime::now();
        let home = &self.kennel.home;
        // No wider than the longest path listed needs, so short paths leave
        // the titles the room. Measured over every row, not the ones in
        // view, so the column holds still while the list scrolls.
        let paths: Vec<String> = picker
            .matches
            .iter()
            .filter_map(|&item| match item {
                Item::Closed(at) => self.kennel.closed.get(at).map(|c| tilde(&c.tab.cwd, home)),
                Item::Session(i) => list.get(i).map(|s| tilde(&s.cwd, home)),
                Item::Printed(at) => (picker.printed.get(at))
                    .and_then(|p| self.kennel.by_id(p.tab))
                    .map(|tab| tilde(&tab.spec.cwd, home)),
                Item::Heading(_) => None,
            })
            .collect();
        // Paths show only when they tell the rows apart: not when every
        // row listed worked in one folder, as under file: or a folder's
        // name typed.
        let varied = paths.iter().any(|p| *p != paths[0]);
        let longest = path_column(&paths, varied, path_chars);
        let path_width = path_width.min(px((UI_AVG * longest as f32).ceil()));
        let path = |cwd: &Path| quiet_path(&tilde(cwd, home), varied, path_chars);
        // A row starts with its program's mark only while the rows listed
        // ran more than one program, as in the library and the sidebar: the
        // same claude mark down every row said nothing.
        let programs: Vec<(Provider, Option<&str>)> = picker
            .matches
            .iter()
            .filter_map(|&item| {
                match item {
                    Item::Closed(at) => self.kennel.closed.get(at).map(|c| &c.tab),
                    Item::Printed(at) => (picker.printed.get(at))
                        .and_then(|p| self.kennel.by_id(p.tab))
                        .map(|tab| &tab.spec),
                    Item::Session(i) => return list.get(i).map(|s| (s.provider, None)),
                    Item::Heading(_) => None,
                }
                .map(|spec| (spec.provider, spec.agent.as_deref()))
            })
            .collect();
        let mixed = programs.iter().any(|p| *p != programs[0]);
        // Every row of a list stands as tall, headings too.
        let height = if picker.inside { HIT_ROW } else { ROW };
        range
            .filter_map(|ix| {
                let selected = ix == picker.selected;
                let item = *picker.matches.get(ix)?;
                let open = self.open_tab_of(item).map(Shape::of);
                // The marks' tint: a logo in one color sits a step above the
                // muted text, at the weight of the logos in their own colors.
                let ink = t.text_secondary;
                let row = match item {
                    Item::Heading(title) => {
                        return Some(heading(title, height, &t).into_any_element());
                    }
                    // "web dev · line 4,210", and the line under it. A
                    // sleeping tab's row says it is its last screen.
                    Item::Printed(at) => {
                        let printed = picker.printed.get(at)?;
                        let tab = self.kennel.by_id(printed.tab)?;
                        let place = if printed.asleep {
                            "last screen".to_string()
                        } else {
                            format!("line {}", grouped(printed.found.row))
                        };
                        Row {
                            label: format!("{} · {place}", printed.name),
                            mark: mixed.then(|| {
                                marks::tab(&tab.spec, &self.kennel.agents, ink, &t)
                                    .into_any_element()
                            }),
                            path: path(&tab.spec.cwd),
                            path_width,
                            open: None,
                            live: false,
                            unknown: false,
                            archived: false,
                            age: String::new(),
                            hit: Some(&printed.found.hit),
                            words: &words,
                            selected,
                        }
                    }
                    Item::Closed(at) => {
                        let closed = self.kennel.closed.get(at)?;
                        Row {
                            label: closed.name(),
                            mark: mixed.then(|| {
                                marks::tab(&closed.tab, &self.kennel.agents, ink, &t)
                                    .into_any_element()
                            }),
                            path: path(&closed.tab.cwd),
                            path_width,
                            open,
                            live: false,
                            unknown: false,
                            archived: false,
                            age: age(closed.closed_at(), now),
                            hit: None,
                            words: &words,
                            selected,
                        }
                    }
                    Item::Session(i) => {
                        let session = list.get(i)?;
                        Row {
                            label: self.kennel.label(session).to_string(),
                            mark: mixed.then(|| {
                                marks::provider(session.provider, ink, &t).into_any_element()
                            }),
                            path: path(&session.cwd),
                            path_width,
                            open,
                            // Probably still open in another terminal.
                            live: open.is_none() && session.is_live(),
                            unknown: edited.as_ref().is_some_and(|e| e.unknown(session)),
                            archived: session.archived(),
                            age: age(session.modified, now),
                            hit: picker.inside.then(|| picker.session_hit(ix)).flatten(),
                            words: &words,
                            selected,
                        }
                    }
                };
                Some(
                    row.render(("session", ix), &t)
                        .on_mouse_move(cx.listener(move |this, _, _, cx| {
                            if let Some(Overlay::Picker(picker)) = &mut this.overlay
                                && picker.selected != ix
                            {
                                picker.selected = ix;
                                picker.keep = None;
                                cx.notify();
                            }
                        }))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            if let Some(Overlay::Picker(mut picker)) = this.overlay.take() {
                                picker.selected = ix;
                                this.submit_picker(picker, window, cx);
                            }
                        }))
                        .into_any_element(),
                )
            })
            .collect()
    }
}

// The session a row stands for: its own, or for a closed tab the session it
// ran, once the scan has found it.
fn session_of<'a>(item: Item, list: &'a [Session], kennel: &Kennel) -> Option<&'a Session> {
    match item {
        Item::Session(i) => list.get(i),
        Item::Closed(at) => {
            let tab = &kennel.closed.get(at)?.tab;
            let id = tab.session.as_deref()?;
            list.iter()
                .find(|s| s.provider == tab.provider && s.id == id)
        }
        // Picker::session_of knows the tabs' lines.
        Item::Printed(_) | Item::Heading(_) => None,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Who {
    First,
    You,
    Agent,
}

// The preview's lines, oldest first: the first prompt, unless it is among
// the last messages already, then those.
fn preview_lines(preview: &Preview) -> Vec<(Who, &str)> {
    let mut lines = Vec::new();
    if let Some(first) = &preview.first {
        // The last messages are cut shorter than the first prompt is.
        let same = |text: &str| {
            text == first
                || text
                    .strip_suffix('…')
                    .is_some_and(|cut| first.starts_with(cut))
        };
        if !preview.last.iter().any(|s| s.user && same(&s.text)) {
            lines.push((Who::First, first.as_str()));
        }
    }
    lines.extend(preview.last.iter().map(|s| {
        let who = if s.user { Who::You } else { Who::Agent };
        (who, s.text.as_str())
    }));
    lines
}

// One line of the preview: whose words, then the words, cut at
// the edge. Yours read in the text color, the agent's a step quieter.
fn said_line(who: Who, provider: Provider, text: &str, t: &Tokens) -> AnyElement {
    let (label, color) = match who {
        Who::First => ("First", t.text_primary),
        Who::You => ("You", t.text_primary),
        Who::Agent => (provider.name(), t.text_secondary),
    };
    div()
        .flex()
        .items_center()
        .gap(px(S8))
        .h(px(PREVIEW_LINE))
        .child(
            div()
                .flex_none()
                .w(px(WHO))
                .typ(Type::Label)
                .text_color(t.text_muted)
                .child(label),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .typ(Type::Small)
                .text_color(color)
                .child(text.to_string()),
        )
        .into_any_element()
}

// A section's name. The list needs every row the same height, so the label
// sits at the bottom of a row's height, next to the rows it names.
fn heading(title: &'static str, height: f32, t: &Tokens) -> Div {
    div()
        .flex()
        .flex_col()
        .justify_end()
        .w_full()
        .h(px(height))
        .child(section_label(title, t))
}

struct Row<'a> {
    label: String,
    // Its program's mark, when the rows listed ran more than one program.
    mark: Option<AnyElement>,
    path: String,
    path_width: Pixels,
    // The status of the tab the session is open in.
    open: Option<Shape>,
    // Another terminal is probably writing the session.
    live: bool,
    // Under `file:`, kennel can't fully read the session, so it may have
    // edited the file or not.
    unknown: bool,
    // Archived in codex, which won't resume it until it is unarchived.
    archived: bool,
    age: String,
    // Searching inside: where the query was found.
    hit: Option<&'a Hit>,
    // Searching titles: the words to set in bold.
    words: &'a [String],
    selected: bool,
}

// A match only in your first prompt (search found nothing said after it)
// whose words the title shows too, as it does when the title is that
// prompt, long or short: where to mark it in the title, with no second line
// saying it again. The row keeps its height, as every row of the list does.
fn title_marks(label: &str, hit: &Hit) -> Option<Vec<Range<usize>>> {
    if !hit.opening {
        return None;
    }
    let found = hit.snippet[hit.mark.clone()].to_string();
    let marks = word_marks(label, &[found]);
    (!marks.is_empty()).then_some(marks)
}

impl Row<'_> {
    fn render(self, id: impl Into<ElementId>, t: &Tokens) -> Stateful<Div> {
        let height = if self.hit.is_some() { HIT_ROW } else { ROW };
        // The snippet lines up under the title, past the mark if any.
        let indent = if self.mark.is_some() {
            MARK + MARK_GAP
        } else {
            0.
        };
        let tag = SessionTag::of(self.open, self.live, false).map(|tag| tag.render(t));
        let unknown = self.unknown.then(|| {
            badge("Unknown", Tone::Warn, t)
                .id("unknown")
                .tooltip(tooltip(
                    "Kennel can't fully read this session, so it may have edited the file",
                    None,
                ))
        });
        let archived = self.archived.then(|| {
            quiet_tag(marks::ARCHIVED, false, t)
                .id("archived")
                .tooltip(tooltip(marks::ARCHIVED_TIP, None))
        });
        let in_title = self.hit.and_then(|hit| title_marks(&self.label, hit));
        let hit = self.hit.filter(|_| in_title.is_none());
        let label = match in_title {
            Some(marks) => StyledText::new(self.label.clone())
                .with_highlights(marks.into_iter().map(|m| (m, found_style(t)))),
            None => emphasized(
                self.label.clone(),
                word_marks(&self.label, self.words),
                None,
            ),
        };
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
                    .child(label),
            )
            .children(unknown)
            .children(archived)
            .children(tag);
        let line = div()
            .flex()
            .items_center()
            .gap(px(MARK_GAP))
            .w_full()
            .h(px(H_BADGE))
            .children(self.mark.map(|mark| {
                div()
                    .flex()
                    .flex_none()
                    .justify_center()
                    .w(px(MARK))
                    .child(mark)
            }))
            .child(title)
            // No column at all when no row shows a path, so the titles
            // get its room and its gap back.
            .when(self.path_width > px(0.), |line| {
                line.child(
                    div()
                        .flex_none()
                        .w(self.path_width)
                        .flex()
                        .justify_end()
                        .truncate()
                        .typ(Type::Small)
                        .text_color(t.text_secondary)
                        .child(self.path),
                )
            })
            .child(
                div()
                    .flex()
                    .flex_none()
                    .justify_end()
                    .w(px(AGE))
                    .typ(Type::Caption)
                    .text_color(t.text_muted)
                    .child(self.age),
            );
        // The words around the match, under the title, and the match itself.
        let snippet = hit.map(|hit| {
            let found = found_style(t);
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
        // The palette's one selection style, the neutral lifted row
        // (controls::row): every mark, tag and match keeps its own color on
        // it, so a waiting tab or a match still reads on the row enter takes.
        row(id, self.selected, height, t)
            .flex_col()
            .items_stretch()
            .justify_center()
            .gap(px(S2))
            .w_full()
            .px(px(INSET_X))
            .typ(Type::Body)
            .child(line)
            .children(snippet)
    }
}

// The word search inside found, in a snippet: the text color in bold on a
// soft highlight, which reads on the plain row and the selected one alike.
pub(crate) fn found_style(t: &Tokens) -> HighlightStyle {
    HighlightStyle {
        color: Some(t.text_primary),
        font_weight: Some(FontWeight::SEMIBOLD),
        background_color: Some(t.warn_soft),
        ..Default::default()
    }
}

/// The chars the path column needs: none when the paths don't tell the
/// rows apart, and "~", which shows as nothing, never counts.
fn path_column(paths: &[String], varied: bool, chars: usize) -> usize {
    match varied {
        false => 0,
        true => paths
            .iter()
            .filter(|path| *path != "~")
            .map(|path| path.chars().count().min(chars))
            .max()
            .unwrap_or(0),
    }
}

// A row's path, cut in the middle so both its root and its last folder
// show: nothing when the rows all share one, or for the home folder alone.
fn quiet_path(path: &str, varied: bool, chars: usize) -> String {
    match varied && path != "~" {
        true => middle(path, chars),
        false => String::new(),
    }
}

// Every plain word of the query has to appear in the title, the folder or
// the provider; no fuzzy matching, so results never surprise. Filter words
// (kennel::filter) narrow the sessions further, and a closed tab by the
// session it ran. Closed tabs that match come first, under their own
// heading, and a session listed there is not listed again below.
fn filter_with(list: &[Session], kennel: &Kennel, words: &Filter, facts: &Facts) -> Vec<Item> {
    let fits = |label: &str, cwd: &Path, program: &str| {
        let hay = format!(
            "{} {} {}",
            label.to_lowercase(),
            tilde(cwd, &kennel.home).to_lowercase(),
            program.to_lowercase()
        );
        filter::fits(&words.words, &hay)
    };
    let narrows = words.narrows();
    // A closed tab matches on its own name and its session's title both: a
    // renamed tab is still found by the title its plain session row shows.
    let closed: Vec<usize> = (0..kennel.closed.len())
        .filter(|&i| {
            let c = &kennel.closed[i];
            let label = format!("{} {}", c.name(), c.title.as_deref().unwrap_or(""));
            fits(&label, &c.tab.cwd, c.tab.label())
                && (!narrows
                    || session_of(Item::Closed(i), list, kennel)
                        .is_some_and(|s| filter::keeps(words, s, facts)))
        })
        .collect();
    let listed: Vec<&str> = closed
        .iter()
        .filter_map(|&i| kennel.closed[i].tab.session.as_deref())
        .collect();
    let sessions = (0..list.len()).filter(|&i| {
        let s = &list[i];
        !listed.contains(&s.id.as_str())
            && fits(kennel.label(s), &s.cwd, s.provider.label())
            && filter::keeps(words, s, facts)
    });
    if closed.is_empty() {
        return sessions.map(Item::Session).collect();
    }
    let mut items = vec![Item::Heading("Recently Closed")];
    items.extend(closed.into_iter().map(Item::Closed));
    let sessions: Vec<Item> = sessions.map(Item::Session).collect();
    if !sessions.is_empty() {
        items.push(Item::Heading("Sessions"));
        items.extend(sessions);
    }
    items
}

#[cfg(test)]
mod tests {
    // Not super::*: gpui_kit's glob brings in a `test` macro that shadows
    // the built-in one.
    use super::{
        BUSY_DELAY, Item, PREVIEWS_KEPT, Previews, Who, busy_shown, filter_with, first_selectable,
        preview_lines, session_of, stepped,
    };
    use crate::app::Kennel;
    use kennel::filter::{self, Facts};
    use kennel::paths::tilde;
    use std::path::Path;

    // The picker's list for `query` with nothing more to go on: no
    // accounts, no turns cut off, no file read.
    fn filter(list: &[Session], kennel: &Kennel, query: &str) -> Vec<Item> {
        let facts = Facts {
            now: SystemTime::now(),
            today: SystemTime::UNIX_EPOCH,
            home: &kennel.home,
            accounts: &[],
            cut: &[],
            edited: None,
        };
        filter_with(list, kennel, &filter::parse(query), &facts)
    }

    // The picker's filter as it was before filter words, word for word.
    fn as_before(list: &[Session], kennel: &Kennel, query: &str) -> Vec<Item> {
        let words: Vec<String> = query
            .to_lowercase()
            .split_whitespace()
            .map(String::from)
            .collect();
        let fits = |label: &str, cwd: &Path, program: &str| {
            let hay = format!(
                "{} {} {}",
                label.to_lowercase(),
                tilde(cwd, &kennel.home).to_lowercase(),
                program.to_lowercase()
            );
            words.iter().all(|w| hay.contains(w.as_str()))
        };
        let closed: Vec<usize> = (0..kennel.closed.len())
            .filter(|&i| {
                let c = &kennel.closed[i];
                let label = format!("{} {}", c.name(), c.title.as_deref().unwrap_or(""));
                fits(&label, &c.tab.cwd, c.tab.label())
            })
            .collect();
        let listed: Vec<&str> = closed
            .iter()
            .filter_map(|&i| kennel.closed[i].tab.session.as_deref())
            .collect();
        let sessions = (0..list.len()).filter(|&i| {
            let s = &list[i];
            !listed.contains(&s.id.as_str()) && fits(kennel.label(s), &s.cwd, s.provider.label())
        });
        if closed.is_empty() {
            return sessions.map(Item::Session).collect();
        }
        let mut items = vec![Item::Heading("Recently Closed")];
        items.extend(closed.into_iter().map(Item::Closed));
        let sessions: Vec<Item> = sessions.map(Item::Session).collect();
        if !sessions.is_empty() {
            items.push(Item::Heading("Sessions"));
            items.extend(sessions);
        }
        items
    }

    // A search done before BUSY_DELAY never shows a spinner, and none
    // shows while typing pauses, before the search starts reading.
    #[test]
    fn a_quick_search_shows_no_spinner() {
        let since = std::time::Instant::now();
        assert!(!busy_shown(None, since + BUSY_DELAY * 2));
        assert!(!busy_shown(Some(since), since + BUSY_DELAY / 2));
        assert!(busy_shown(Some(since), since + BUSY_DELAY));
    }

    #[test]
    fn plain_queries_list_exactly_what_they_did_before_filter_words() {
        let missing = "/nonexistent/kennel-state".into();
        let (mut k, _) = Kennel::load(missing, "/home/me".into(), "/".into());
        let mut codex = session("s3", "Port the CLI");
        codex.provider = Provider::Codex;
        codex.cwd = "/srv/tools".into();
        let mut web = session("s4", "http://localhost fix");
        web.cwd = "/home/me/web".into();
        let list = [
            session("s1", "fix the parser"),
            session("s2", "write docs"),
            codex,
            web,
        ];
        let tab = TabSpec {
            chosen_account: None,
            name: Some("parser work".into()),
            cwd: "/home/me/api".into(),
            provider: Provider::Claude,
            session: Some("s1".into()),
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
        closed::remember(
            &mut k.closed,
            Closed::new(tab, Some("fix the parser".into())),
        );
        for query in [
            "",
            "   ",
            "fix",
            "FIX The",
            "parser work",
            "api",
            "~/api",
            "/srv",
            "codex",
            "claude",
            "docs  write",
            "http://localhost",
            "a:b",
            "zzz",
            "me",
        ] {
            assert_eq!(
                filter(&list, &k, query),
                as_before(&list, &k, query),
                "{query:?}"
            );
        }
    }

    #[test]
    fn filter_words_narrow_sessions_and_closed_tabs_by_their_session() {
        let missing = "/nonexistent/kennel-state".into();
        let (mut k, _) = Kennel::load(missing, "/home/me".into(), "/".into());
        let mut codex = session("s2", "fix the cli");
        codex.provider = Provider::Codex;
        let list = [session("s1", "fix the parser"), codex];
        assert_eq!(filter(&list, &k, "agent:codex"), [Item::Session(1)]);
        assert_eq!(filter(&list, &k, "fix agent:claude"), [Item::Session(0)]);
        // A word kennel can't read filters nothing.
        assert_eq!(
            filter(&list, &k, "since:soon"),
            [Item::Session(0), Item::Session(1)]
        );
        let tab = TabSpec {
            chosen_account: None,
            name: None,
            cwd: "/home/me/api".into(),
            provider: Provider::Claude,
            session: Some("s1".into()),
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
        closed::remember(&mut k.closed, Closed::new(tab, None));
        assert_eq!(filter(&list, &k, "agent:codex"), [Item::Session(1)]);
        assert_eq!(
            filter(&list, &k, "agent:claude"),
            [Item::Heading("Recently Closed"), Item::Closed(0)]
        );
    }
    use kennel::closed::{self, Closed};
    use kennel::facts::{Preview, Said};
    use kennel::provider::Provider;
    use kennel::sessions::Session;
    use kennel::state::TabSpec;
    use std::time::{Duration, SystemTime};

    fn said(user: bool, text: &str) -> Said {
        Said {
            user,
            text: text.into(),
        }
    }

    #[test]
    fn the_preview_says_the_first_prompt_once() {
        let preview = Preview {
            first: Some("fix the parser".into()),
            last: vec![said(true, "now the tests"), said(false, "All green.")],
        };
        assert_eq!(
            preview_lines(&preview),
            [
                (Who::First, "fix the parser"),
                (Who::You, "now the tests"),
                (Who::Agent, "All green."),
            ]
        );
        // A short session: the first prompt is among the last messages.
        let short = Preview {
            first: Some("fix the parser".into()),
            last: vec![said(true, "fix the parser"), said(false, "Done.")],
        };
        assert_eq!(
            preview_lines(&short),
            [(Who::You, "fix the parser"), (Who::Agent, "Done.")]
        );
        // The last messages are cut shorter than the first prompt.
        let long = "word ".repeat(200);
        let cut = format!("{}…", long[..40].trim_end());
        let cut_short = Preview {
            first: Some(long.trim_end().into()),
            last: vec![said(true, &cut)],
        };
        assert_eq!(preview_lines(&cut_short), [(Who::You, cut.as_str())]);
        assert!(preview_lines(&Preview::default()).is_empty());
    }

    #[test]
    fn a_preview_is_read_again_once_its_session_was_written_to() {
        let mut previews = Previews::default();
        let s = session("s1", "fix the parser");
        assert!(previews.get(&s).is_none(), "not read yet");
        let preview = Preview {
            first: Some("fix the parser".into()),
            last: vec![said(false, "Done.")],
        };
        previews.put(s.path.clone(), s.modified, Some(preview.clone()));
        assert_eq!(previews.get(&s), Some(Some(&preview)));

        // Written to since it was read: read it again.
        let later = Session {
            modified: s.modified + Duration::from_secs(1),
            ..s.clone()
        };
        assert!(previews.get(&later).is_none());

        // One that couldn't be read is not read again until it changes.
        previews.put(later.path.clone(), later.modified, None);
        assert_eq!(previews.get(&later), Some(None));
        assert!(previews.get(&s).is_none());

        // Full, it starts over rather than growing.
        for i in 0..PREVIEWS_KEPT {
            let other = session(&format!("x{i}"), "");
            previews.put(other.path, s.modified, None);
        }
        assert!(previews.read.len() <= PREVIEWS_KEPT);
    }

    #[test]
    fn a_closed_tab_previews_the_session_it_ran() {
        let missing = "/nonexistent/kennel-state".into();
        let (mut k, _) = Kennel::load(missing, "/home/me".into(), "/".into());
        let list = [session("s1", "fix the parser"), session("s2", "write docs")];
        let mut tab = TabSpec {
            chosen_account: None,
            name: None,
            cwd: "/home/me/api".into(),
            provider: Provider::Claude,
            session: Some("s2".into()),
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
        closed::remember(&mut k.closed, Closed::new(tab.clone(), None));
        let found = session_of(Item::Closed(0), &list, &k).map(|s| s.id.as_str());
        assert_eq!(found, Some("s2"));
        assert_eq!(
            session_of(Item::Session(0), &list, &k).map(|s| s.id.as_str()),
            Some("s1")
        );
        // The same id from another agent is not this session.
        tab.provider = Provider::Codex;
        closed::remember(&mut k.closed, Closed::new(tab, None));
        assert!(session_of(Item::Closed(0), &list, &k).is_none());
        assert!(session_of(Item::Heading("Sessions"), &list, &k).is_none());
    }

    fn session(id: &str, title: &str) -> Session {
        Session {
            provider: Provider::Claude,
            id: id.into(),
            cwd: "/home/me/api".into(),
            title: title.into(),
            modified: SystemTime::now(),
            config: "/home/me/.claude".into(),
            path: format!("/home/me/.claude/projects/api/{id}.jsonl").into(),
            headless: false,
            version: None,
        }
    }

    #[test]
    fn closed_tabs_come_first_and_are_not_listed_twice() {
        let missing = "/nonexistent/kennel-state".into();
        let (mut k, _) = Kennel::load(missing, "/home/me".into(), "/".into());
        let list = [session("s1", "fix the parser"), session("s2", "write docs")];
        assert_eq!(filter(&list, &k, ""), [Item::Session(0), Item::Session(1)]);
        let tab = TabSpec {
            chosen_account: None,
            name: None,
            cwd: "/home/me/api".into(),
            provider: Provider::Claude,
            session: Some("s1".into()),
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
        let title = Some("fix the parser".into());
        closed::remember(&mut k.closed, Closed::new(tab, title));
        assert_eq!(
            filter(&list, &k, ""),
            [
                Item::Heading("Recently Closed"),
                Item::Closed(0),
                Item::Heading("Sessions"),
                Item::Session(1),
            ]
        );
        assert_eq!(
            filter(&list, &k, "parser"),
            [Item::Heading("Recently Closed"), Item::Closed(0)]
        );
        // Only sessions match: no headings at all.
        assert_eq!(filter(&list, &k, "docs"), [Item::Session(1)]);

        // Renamed, it is still found by its session's title, so the plain
        // session row never shows in its place.
        k.closed[0].tab.name = Some("parser work".into());
        assert_eq!(
            filter(&list, &k, "fix the"),
            [Item::Heading("Recently Closed"), Item::Closed(0)]
        );
    }

    const LIST: [Item; 6] = [
        Item::Heading("Recently Closed"),
        Item::Closed(0),
        Item::Closed(1),
        Item::Heading("Sessions"),
        Item::Session(0),
        Item::Session(1),
    ];

    #[test]
    fn stepping_skips_headings() {
        assert_eq!(stepped(&LIST, 2, 1), 4);
        assert_eq!(stepped(&LIST, 4, -1), 2);
        // Nothing above the first row: it stays.
        assert_eq!(stepped(&LIST, 1, -1), 1);
        // A page up from far below lands on the first row, not a heading.
        assert_eq!(stepped(&LIST, 5, -10), 1);
        assert_eq!(stepped(&LIST, 1, 10), 5);
        assert_eq!(stepped(&[], 0, 1), 0);
        let plain = [Item::Session(0), Item::Session(1)];
        assert_eq!(stepped(&plain, 0, 1), 1);
        assert_eq!(stepped(&plain, 1, 1), 1);
    }

    #[test]
    fn the_first_row_is_never_a_heading() {
        assert_eq!(first_selectable(&LIST, 0), 1);
        assert_eq!(first_selectable(&LIST, 4), 4);
        assert_eq!(first_selectable(&LIST, 3), 1);
        assert_eq!(first_selectable(&[], 0), 0);
    }
}

#[cfg(test)]
mod search_tests {
    use super::{
        End, Hit, add_hits, follow, grouped, inside_items, lines_in_tabs, no_sessions_line,
        path_column, printed_in, sessions_count, title_marks,
    };

    #[test]
    fn going_back_to_titles_counts_every_session_listed() {
        // Searching inside past the memory cap, the count says how many were searched.
        assert_eq!(
            sessions_count(End::Newest(40), true, 3),
            "3 of the newest 40 sessions"
        );
        assert_eq!(
            sessions_count(End::Newest(1), true, 1),
            "1 session, the only one that fit"
        );
        assert_eq!(sessions_count(End::More, true, 200), "200+ sessions");
        // Back on titles, a search inside that ended short says nothing about the list.
        assert_eq!(sessions_count(End::Newest(40), false, 312), "312 sessions");
        assert_eq!(sessions_count(End::Newest(1), false, 312), "312 sessions");
        assert_eq!(sessions_count(End::More, false, 1), "1 session");
    }

    fn hit(text: &str) -> Hit {
        Hit {
            snippet: text.to_string(),
            mark: 0..text.len(),
            opening: false,
        }
    }

    // A match in your first prompt is marked in the title when the title
    // shows it, short prompt or long; anywhere else it gets its own line.
    #[test]
    #[allow(clippy::single_range_in_vec_init)]
    fn a_match_in_the_first_prompt_is_marked_in_the_title() {
        let opening = |snippet: &str, word: &str| {
            let at = snippet.find(word).unwrap();
            Hit {
                snippet: snippet.to_string(),
                mark: at..at + word.len(),
                opening: true,
            }
        };
        // The title is the whole prompt.
        let short = opening("fix the login bug", "login");
        assert_eq!(title_marks("fix the login bug", &short), Some(vec![8..13]));
        // The title is a long prompt's start, and the snippet a cut of it.
        let long = opening("…the Login page and the session store", "Login");
        let title = "Rework the login page and the session store so that…";
        assert_eq!(title_marks(title, &long), Some(vec![11..16]));
        // A title that doesn't show the word: the snippet says where it was.
        assert_eq!(title_marks("Session cleanup", &long), None);
        // The agent's words, or something you typed later, are never the title.
        let later = Hit {
            opening: false,
            ..opening("fix the login bug", "login")
        };
        assert_eq!(title_marks("fix the login bug", &later), None);
    }

    fn snippets(hits: &[Hit]) -> Vec<&str> {
        hits.iter().map(|h| h.snippet.as_str()).collect()
    }

    #[test]
    fn the_highlight_stays_on_its_session_as_rows_land() {
        let (mut matches, mut hits) = (Vec::new(), Vec::new());
        // The first batch: the top row is highlighted.
        let selected = add_hits(&mut matches, &mut hits, Some(0), vec![(5, hit("five"))]);
        assert_eq!((selected, matches.as_slice()), (0, [5].as_slice()));
        // A newer session lands above it: the highlight moves down with it.
        let selected = add_hits(
            &mut matches,
            &mut hits,
            Some(selected),
            vec![(2, hit("two")), (9, hit("nine"))],
        );
        assert_eq!(matches, [2, 5, 9]);
        assert_eq!(snippets(&hits), ["two", "five", "nine"]);
        assert_eq!(matches[selected], 5);
    }

    #[test]
    fn rows_follow_their_sessions_into_a_new_list() {
        let mut matches = vec![0, 1, 3];
        let mut hits = vec![hit("a"), hit("b"), hit("d")];
        // Session 0 is now 2, 1 is gone, 3 is now 0; "a" was highlighted.
        let moved = |m| match m {
            0 => Some(2),
            3 => Some(0),
            _ => None,
        };
        let selected = follow(&mut matches, &mut hits, Some(0), moved);
        assert_eq!(matches, [0, 2]);
        assert_eq!(snippets(&hits), ["d", "a"]);
        assert_eq!(selected, 1);

        // With the highlighted one gone it goes back to the top.
        let selected = follow(&mut matches, &mut hits, Some(1), |m| (m == 0).then_some(4));
        assert_eq!((matches.as_slice(), selected), ([4].as_slice(), 0));
        assert_eq!(snippets(&hits), ["d"]);
    }

    #[test]
    fn an_empty_list_reads_without_a_key() {
        let with =
            "Claude and Codex save each session on this computer, and Kennel lists them here";
        assert_eq!(no_sessions_line(), format!("{with}. Alt+N starts one."));
        crate::keys::set_for_test("new-tab", &[]);
        let line = no_sessions_line();
        assert_eq!(line, with);
        assert!(!line.contains("no key") && !line.ends_with('.'));
    }

    // A tab's terminal that printed `lines`.
    fn printed(lines: &[&str]) -> kennel::term::Screen {
        let mut screen = kennel::term::Screen::new(40, 5);
        let black = kennel::term::Rgb { r: 0, g: 0, b: 0 };
        let colors = kennel::term::Colors {
            fg: black,
            bg: black,
        };
        for line in lines {
            screen.feed(format!("{line}\r\n").as_bytes(), &colors);
        }
        screen
    }

    #[test]
    fn what_the_tabs_printed_comes_before_the_sessions() {
        use super::Item::{Heading, Printed, Session};
        assert_eq!(
            inside_items(2, &[4, 7]),
            [
                Heading("In Your Tabs"),
                Printed(0),
                Printed(1),
                Heading("Sessions"),
                Session(4),
                Session(7)
            ]
        );
        // Before any session matched, and with no tab's line at all.
        assert_eq!(inside_items(1, &[]), [Heading("In Your Tabs"), Printed(0)]);
        assert_eq!(inside_items(0, &[3]), [Session(3)]);
        // The highlight starts on the first tab's line, past the heading.
        assert_eq!(super::first_selectable(&inside_items(1, &[3]), 0), 1);
    }

    #[test]
    fn each_tab_gives_three_lines_and_all_of_them_thirty_in_the_sidebars_order() {
        let mut query = kennel::term::search_query("EADDRINUSE").unwrap();
        let tabs: Vec<_> = (0..12)
            .map(|id| {
                let lines: Vec<String> = (0..5).map(|i| format!("eaddrinuse {id} {i}")).collect();
                let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
                let screen = if id == 0 {
                    printed(&["ok", "error: listen EADDRINUSE :::3000"])
                } else {
                    printed(&lines)
                };
                (
                    id,
                    format!("tab {id}"),
                    false,
                    screen.find_first(&mut query, 99),
                )
            })
            .collect();
        let found = printed_in(tabs);
        assert_eq!(found.len(), 30);
        // The first tab printed it once; each of the rest gives its newest
        // three, newest first.
        assert_eq!(found[0].name, "tab 0");
        assert_eq!(
            found[0].found.hit.snippet,
            "error: listen EADDRINUSE :::3000"
        );
        let second: Vec<&str> = found[1..4]
            .iter()
            .map(|p| p.found.hit.snippet.as_str())
            .collect();
        assert_eq!(
            second,
            ["eaddrinuse 1 4", "eaddrinuse 1 3", "eaddrinuse 1 2"]
        );
        let ids: Vec<u64> = found.iter().map(|p| p.tab).collect();
        assert!(ids.is_sorted());
        assert_eq!(found[29].tab, 10);
    }

    #[test]
    fn row_numbers_and_the_footer_read_as_people_write_them() {
        assert_eq!(grouped(7), "7");
        assert_eq!(grouped(4210), "4,210");
        assert_eq!(grouped(1_234_567), "1,234,567");
        assert_eq!(lines_in_tabs(1), "1 line in your tabs");
        assert_eq!(lines_in_tabs(30), "30 lines in your tabs");
    }

    #[test]
    fn path_column_is_empty_when_paths_tell_nothing_apart() {
        let paths = |list: &[&str]| list.iter().map(|p| p.to_string()).collect::<Vec<_>>();
        // One folder for every row: no column at all.
        assert_eq!(
            path_column(&paths(&["~/code/api", "~/code/api"]), false, 40),
            0
        );
        // "~" shows as nothing, so it never widens the column.
        assert_eq!(path_column(&paths(&["~", "~/a"]), true, 40), 3);
        assert_eq!(path_column(&paths(&["~", "~"]), true, 40), 0);
        // A long path takes no more than the column's share.
        assert_eq!(
            path_column(&paths(&["~/a", "~/a/very/long/path"]), true, 6),
            6
        );
    }
}
