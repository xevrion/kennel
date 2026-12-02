use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::assets::IconNamed;
use gpui_kit::component::IconName;
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::controls::{
    Named, action_tooltip, action_tooltip_noted, ghost_sm, icon, icon_button_bar,
    icon_button_tinted, last_key_tooltip, ringed, tooltip_delay,
};
use super::elsewhere;
use super::marks::{self, Shape};
use super::menu::Menu;
use super::motion::{self, CLOSE, Enter, OPEN};
use super::pane::{window_buttons, window_buttons_width};
use super::style::px;
use super::style::{
    H_BADGE, H_CTRL_MD, H_FOLDER_ROW, H_ICON_BUTTON, H_INPUT, H_PANE_HEADER, H_TAB_ROW,
    H_TAB_ROW_ONE, ICON, ISLAND_GAP, R_SM, S2, S4, S6, S8, S10, S12, Type, TypeExt, design,
    hairline, small_width,
};
use super::tab_row::{Renaming, status_slot};
use super::theme::{self, Elevation, Tokens, UI_AVG};
use super::workspace::{Overlay, SidebarMode, Workspace};
use crate::actions::{LIST, Quit};
use crate::app::{AccountChange, Confirm, Tab};
use crate::assets;
use kennel::folders::{self, FolderAt, Group, Slot, Top};

// The sidebar's widths, like every size here, are design pixels: px() puts
// them on screen at the interface size.
pub const DEFAULT_WIDTH: f32 = 300.;
const MIN_WIDTH: f32 = 220.;
const MAX_WIDTH: f32 = 440.;
pub const FOLDER_ROW: f32 = H_FOLDER_ROW;
pub const ROW_GAP: f32 = S2;
// Added to the gap where a new group starts, which indent alone does not
// make clear at a glance: 12 px between groups in all.
pub const GROUP_GAP: f32 = S10;
// Added again above a folder's header that opens onto its tabs or starts a
// group, so a long list of folders scans by its headers. A run of folded
// folders stays as close as the rows.
pub const FOLDER_GAP: f32 = S4;

// A tab's row: one line, or two while Settings › Tabs asks for its folder,
// branch and the rest under the name (Prefs::two_line_rows).
pub fn row_height(two_lines: bool) -> f32 {
    if two_lines { H_TAB_ROW } else { H_TAB_ROW_ONE }
}

// The room a folder's header gets above it besides the rows' gap: none at
// the top of the list.
fn folder_gap(first: bool, open: bool, starts_group: bool) -> f32 {
    match !first && (open || starts_group) {
        true => FOLDER_GAP,
        false => 0.,
    }
}

pub const LIST_PAD: f32 = S4;
// The list's left padding, and how much further in a folder's tabs sit.
pub const LIST_LEFT: f32 = S8;
pub const NEST: f32 = 14.;
// Room for the scrollbar thumb, which would otherwise sit on the rows.
pub const LIST_RIGHT: f32 = 10.;
// Where a row's content starts inside it. With the list's padding it puts
// every first glyph, the wordmark and the footer's search icon on one line.
pub const ROW_X: f32 = S12;
const EDGE_X: f32 = S8 + ROW_X;
// The drop line's thickness.
pub const LINE: f32 = 2.;
// The "3 more" cue's height, and how much of it fades in before it is
// solid: the words always sit on the solid part, never on a row's. It
// keeps one height, so the rows near it sink under the fade as they
// scroll, rather than a plate that grows and shrinks.
const CUE: f32 = H_CTRL_MD;
const CUE_FADE: f32 = S8;
// The "3 asleep" line under the list while sleeping tabs are hidden.
const ASLEEP: f32 = 28.;
// The footer's one row: the jump field and two icon buttons (three without
// a tray), 32 px hit areas with 8 px padding. Toasts sit just above it.
pub const FOOTER: f32 = 48.;
// The jump field says "jump to a tab" from this width on and just "jump"
// under it, so its words never get cut; its key is in its tooltip, as
// every button's is. The quit button takes QUIT_ROOM from it.
const JUMP_WORDS_FROM: f32 = 228.;
// The quit button's hit area, which the footer adds without a tray.
const QUIT_ROOM: f32 = HEADER_BUTTON;
// About how wide "kennel" is in the header's type. Window buttons kennel
// draws at the header's start, or the Mac's traffic lights, take its place.
const WORDMARK: f32 = 50.;
// An icon button's hit area, what the header gives up first when what sits
// at its start leaves it no room.
const HEADER_BUTTON: f32 = H_ICON_BUTTON + 2. * S2;
// How far the room for the Mac's lights shrinks when the header runs out of
// room: to the end of the third light and a little clear space after it.
const LIGHTS_SHRINK: f32 = 0.85;

// What the sidebar's header has room for beside what sits at its start and
// its new tab and hide buttons, which always show, and the inbox button,
// which shows while something is new.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct HeaderFit {
    word: bool,
    count: bool,
    // The badge saying how many tabs are selected, and its word.
    picked: bool,
    picked_word: bool,
}

// What the header holds, in design pixels, worked out before layout from
// average advances.
#[derive(Debug, Clone, Copy)]
struct HeaderRoom {
    // From the header's left edge to the count: the wordmark with the space
    // before it, the Mac's lights at the least their room shrinks to, or the
    // window buttons kennel draws with their padding and the gap after.
    start: f32,
    // The count's pill (none without one), and its word with the gap before it.
    count: f32,
    word: f32,
    // The selection's badge with its word and with its digits alone, and
    // the gap before it; none while nothing is selected.
    picked: f32,
    picked_short: f32,
    // The inbox button, wider while it shows how many are new; none while
    // nothing is.
    inbox: f32,
}

// The room at the header's start. `lights` is the Mac's, in design pixels
// at the interface size, since the lights themselves don't follow it.
fn start_room(lights: f32, buttons: usize) -> f32 {
    if lights <= 0. && buttons == 0 {
        return EDGE_X + WORDMARK;
    }
    let buttons = if buttons == 0 {
        0.
    } else {
        S6 + window_buttons_width(buttons) + S8
    };
    lights.max(0.) + buttons
}

// The count's pill with `digits` digits, in the interface font's figures of
// one width, 2 px after what is before it; none when there is no count.
fn count_room(digits: usize) -> f32 {
    if digits == 0 {
        return 0.;
    }
    S2 + 2. * S6 + theme::FIGURE_LABEL * digits as f32
}

// "awake" or "waiting" after the count's digits, in Small: Body's average
// advance scaled to its size.
fn word_room(word: &str) -> f32 {
    let (small, body) = (Type::Small.metrics().0, Type::Body.metrics().0);
    S4 + UI_AVG * small / body * word.len() as f32
}

// What the selection's badge says: "3 selected", or "3" when the header is
// short of room.
pub(super) fn picked_label(count: usize, word: bool) -> String {
    match word {
        true => format!("{count} selected"),
        false => count.to_string(),
    }
}

// The selection's badge, 2 px after the count's padding; none while nothing
// is selected.
fn picked_room(count: usize, word: bool) -> f32 {
    if count == 0 {
        return 0.;
    }
    S2 + 2. * S8 + small_width(&picked_label(count, word))
}

// What the header's count leads with: tabs waiting on you, else tabs at
// work, else how many are awake. The one that most wants you, so a glance
// at the top of the list says whether anything does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Lead {
    Waiting,
    Working,
    Awake,
}

impl Lead {
    fn word(self) -> &'static str {
        match self {
            Lead::Waiting => "waiting",
            Lead::Working => "working",
            Lead::Awake => "awake",
        }
    }
}

// A tab still starting is not at work yet: its agent hasn't been asked
// anything, so it counts only as awake.
fn lead(shapes: impl IntoIterator<Item = Shape>, awake: usize) -> (usize, Lead) {
    let (mut waiting, mut working) = (0, 0);
    for shape in shapes {
        match shape {
            Shape::Waiting => waiting += 1,
            Shape::Working => working += 1,
            _ => {}
        }
    }
    match (waiting, working) {
        (0, 0) => (awake, Lead::Awake),
        (0, n) => (n, Lead::Working),
        (n, _) => (n, Lead::Waiting),
    }
}

// The count's tooltip and spoken name: what it leads with, then the rest.
fn lead_words(count: usize, lead: Lead, awake: usize, total: usize) -> String {
    match lead {
        Lead::Awake => format!("{awake} of {total} tabs awake · usage"),
        Lead::Working => format!("{count} working, {awake} of {total} tabs awake · usage"),
        Lead::Waiting => format!("{count} waiting on you, {awake} of {total} tabs awake · usage"),
    }
}

// Everything the header shows with `fit`, left to right, in design pixels:
// what sits at its start, the count, the selection's badge, the inbox, the
// new tab and hide buttons and the 6 px before its right edge.
fn header_needs(fit: HeaderFit, room: HeaderRoom) -> f32 {
    let mut needs = room.start;
    if fit.count {
        needs += room.count;
        if fit.word {
            needs += room.word;
        }
    }
    if fit.picked {
        needs += if fit.picked_word {
            room.picked
        } else {
            room.picked_short
        };
    }
    needs + room.inbox + 2. * HEADER_BUTTON + S6
}

// When everything doesn't fit, the selection's word goes first (the rows
// show what is picked), then the count's word, then the selection's badge,
// then the count (the usage key still opens what it does), so the buttons
// that always show stay inside the header and "1 waiting" stays longest.
fn header_fit(width: f32, room: HeaderRoom) -> HeaderFit {
    let fit = |word, picked_word, picked, count| HeaderFit {
        word,
        count,
        picked,
        picked_word,
    };
    [
        fit(true, true, true, true),
        fit(true, false, true, true),
        fit(false, false, true, true),
        fit(false, false, false, true),
    ]
    .into_iter()
    .find(|&f| header_needs(f, room) <= width)
    .unwrap_or(fit(false, false, false, false))
}

// How long ctrl is held on its own before the rows show their numbers: long
// enough that ctrl+c and ctrl+1 never flash them.
const PEEK_DELAY: Duration = Duration::from_millis(400);

// How long a dragged tab rests on a folded folder before the folder opens.
const SPRING_LOAD: Duration = Duration::from_millis(600);

// The divider's drag payload; the root view resizes the sidebar as it moves.
pub struct ResizeSidebar;

// A row by what it shows. Motion keeps rows by it too, since indexes shift.
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum Dragged {
    Tab(u64),
    Folder(String),
}

// A row being dragged to a new place. `y` is the pointer in list content
// coordinates, `grab` where on the row it was picked up. `tabs` is every
// tab that moves, in sidebar order: the one grabbed, or with it the rest of
// the selection it is in. `out` is a tab held outside the list, over the
// panes (panes.rs): the rows close up behind it and nothing in the list
// says where it lands.
pub struct RowDrag {
    pub what: Dragged,
    pub tabs: Vec<u64>,
    pub grab: Pixels,
    pub y: Option<Pixels>,
    pub out: bool,
}

impl RowDrag {
    pub fn tab(id: u64, tabs: Vec<u64>, grab: Pixels) -> RowDrag {
        RowDrag {
            what: Dragged::Tab(id),
            tabs,
            grab,
            y: None,
            out: false,
        }
    }

    pub fn folder(id: String, grab: Pixels) -> RowDrag {
        RowDrag {
            what: Dragged::Folder(id),
            tabs: Vec::new(),
            grab,
            y: None,
            out: false,
        }
    }

    // Lifted out of the list and drawn at the pointer.
    pub fn held(&self) -> Option<Pixels> {
        self.y.filter(|_| !self.out)
    }

    pub fn lifted(&self, what: &Dragged) -> bool {
        let moving = match what {
            Dragged::Tab(id) => self.tabs.contains(id),
            Dragged::Folder(_) => self.what == *what,
        };
        self.held().is_some() && moving
    }
}

pub struct DragTab;
pub struct DragFolder;

// Nothing follows the pointer: the list draws the lifted row itself, so it
// can track the pointer on y only.
pub struct Ghost;

impl Render for Ghost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Ghost>) -> impl IntoElement {
        Empty
    }
}

// One row of the sidebar list: a folder's header or a tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row {
    Folder(usize),
    Tab(usize),
}

// A row and where it sits in the list's content.
pub struct Placed {
    pub row: Row,
    pub top: Pixels,
    pub height: Pixels,
}

impl Placed {
    fn bottom(&self) -> Pixels {
        self.top + self.height
    }
}

// What letting go of the dragged row does. `indent` is how far in the drop
// line starts, in design pixels.
pub enum Drop {
    // The tab lands in `group` before `before`, or at the group's end.
    Tab {
        group: Group,
        before: Option<u64>,
        line: Pixels,
        indent: f32,
    },
    // Dropped on a folder's header, or a folder among its tabs: it goes in
    // at the end.
    IntoFolder(String),
    // Among the pinned tabs: pinned there, before `before` or last.
    Pinned {
        before: Option<u64>,
        line: Pixels,
    },
    Folder {
        at: FolderAt,
        line: Pixels,
        indent: f32,
    },
}

// A press on `row` opened its tab in place of `before`. A tab dragged
// from the row onto the panes lands beside what was there, so while it is
// over them `before` is back on screen (`back`); over the list again the
// row's tab is, as it is for a drag that never left the list.
pub struct Press {
    pub row: u64,
    pub before: u64,
    pub back: bool,
}

pub struct SidebarState {
    // In design pixels, so it keeps its place in the design when the
    // interface size changes.
    pub width: f32,
    // None follows the window width; alt+s and the buttons pin it either way.
    pub pinned: Option<bool>,
    pub scroll: ScrollHandle,
    // Where each workspace's list was scrolled to, by its id, so coming
    // back to one finds it where you left it. Kept while kennel runs.
    kept: HashMap<String, Point<Pixels>>,
    pub drag: Option<RowDrag>,
    pub press: Option<Press>,
    // The active tab and the switcher's ring the list last scrolled for, so
    // it scrolls once for each and leaves the rest to you.
    revealed: Option<u64>,
    rang: Option<Instant>,
    // ctrl held on its own: the rows show the numbers ctrl+1 to ctrl+9
    // reach, once the wait for them is over.
    pub peek: bool,
    peek_wait: Option<Task<()>>,
    // The folded folder a dragged tab is held over, until it opens, and the
    // folders that opened so, folded again when the drag ends unless the
    // tab lands in one.
    spring: Option<(String, Task<()>)>,
    sprung: Vec<String>,
    // Where the list was painted last, while the sidebar shows: a tab or
    // pane held over it is over the sidebar, not the panes.
    pub list: Rc<Cell<Option<Bounds<Pixels>>>>,
    // Whether the drag going on is the divider's, which draws its line in
    // the accent; it is let go when no drag goes on.
    pub resizing: bool,
}

impl SidebarState {
    pub fn new(width: f32, pinned: Option<bool>) -> SidebarState {
        SidebarState {
            width: width.clamp(MIN_WIDTH, MAX_WIDTH),
            pinned,
            scroll: ScrollHandle::new(),
            kept: HashMap::new(),
            drag: None,
            press: None,
            revealed: None,
            rang: None,
            peek: false,
            peek_wait: None,
            spring: None,
            sprung: Vec::new(),
            list: Rc::default(),
            resizing: false,
        }
    }

    // The list now shows workspace `to` in place of `from`: `from`'s place
    // is kept, and `to`'s comes back, or the top for one not seen yet.
    pub fn switch_list(&mut self, from: &str, to: &str) {
        self.kept.insert(from.to_string(), self.scroll.offset());
        let back = self.kept.get(to).copied().unwrap_or_default();
        self.scroll.set_offset(back);
    }

    // `most` is the room the window leaves, when it leaves less than
    // MAX_WIDTH; never below MIN_WIDTH.
    pub fn resize_to(&mut self, width: f32, most: Option<f32>) {
        let most = most.map_or(MAX_WIDTH, |m| m.min(MAX_WIDTH)).max(MIN_WIDTH);
        self.width = width.clamp(MIN_WIDTH, most).round();
    }

    // A drag released outside the list never reaches its drop handler.
    pub fn forget_finished_drag(&mut self, cx: &App) {
        // The demo's drag has no real one behind it.
        #[cfg(debug_assertions)]
        if super::demo::HOLD_DRAG.load(std::sync::atomic::Ordering::Relaxed) {
            return;
        }
        if self.drag.is_some() && !cx.has_active_drag() {
            self.drag = None;
            self.spring = None;
        }
    }

    pub fn cancel_drag(&mut self, window: &mut Window, cx: &mut App) -> bool {
        self.spring = None;
        self.drag.take().is_some() && cx.stop_active_drag(window)
    }

    // The visible part of the list, in the list's own coordinates, and
    // `margin` viewports more on each side. None until it is laid out.
    pub(super) fn view(&self, margin: f32) -> Option<(Pixels, Pixels)> {
        let height = self.scroll.bounds().size.height;
        if height <= px(0.) {
            return None;
        }
        let top = -self.scroll.offset().y;
        Some((top - height * margin, top + height * (1. + margin)))
    }

    // The rows out of sight above and below the visible part of the list.
    fn hidden(&self, spans: impl Iterator<Item = Span>) -> [Edge; 2] {
        under_cues(
            -self.scroll.offset().y,
            self.scroll.bounds().size.height,
            self.scroll.max_offset().y,
            spans,
        )
    }

    // The part of the list worth building rows for, in the list's own
    // coordinates: what shows, and a screenful above and below so a scroll
    // never finds a gap. None, for all of it, until the list is laid out
    // and while it fits.
    fn built_window(&self) -> Option<(Pixels, Pixels)> {
        if self.scroll.max_offset().y <= px(0.) {
            return None;
        }
        self.view(1.)
    }

    // Scrolls just enough to bring `row` a cue's height inside the visible
    // part of the list, clear of the "3 more" lines.
    fn reveal(&self, row: &Placed) {
        let height = self.scroll.bounds().size.height;
        let mut offset = self.scroll.offset();
        let top = -offset.y;
        let cue = px(CUE);
        if row.top < top + cue {
            offset.y = cue - row.top;
        } else if row.bottom() > top + height - cue {
            offset.y = height - cue - row.bottom();
        } else {
            return;
        }
        // The list keeps the offset within its content when it lays out.
        offset.y = offset.y.min(px(0.));
        self.scroll.set_offset(offset);
    }

    fn scroll_page(&self, down: bool) {
        let page = (self.scroll.bounds().size.height - px(CUE * 2.)).max(px(H_TAB_ROW));
        let mut offset = self.scroll.offset();
        offset.y = if down {
            (offset.y - page).max(-self.scroll.max_offset().y)
        } else {
            (offset.y + page).min(px(0.))
        };
        self.scroll.set_offset(offset);
    }
}

// A row's top and bottom in the list's content, and whether it (or, for a
// folded folder, a tab inside it) waits on you.
type Span = (Pixels, Pixels, bool);

// What the "3 more" cue at one edge of the list says: how many rows are out
// of sight past it, and whether one of them waits on you.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
struct Edge {
    count: usize,
    waiting: bool,
}

// The rows out of sight above and below a list scrolled `top` down, `view`
// tall and able to scroll `max`: those past the edge, and those the cue
// itself would cover most of, as their middle is under it. An edge the list
// is scrolled all the way to has no cue, so nothing is hidden there.
fn under_cues(
    top: Pixels,
    view: Pixels,
    max: Pixels,
    spans: impl Iterator<Item = Span>,
) -> [Edge; 2] {
    let mut edges = [Edge::default(); 2];
    if max <= px(0.) {
        return edges;
    }
    let bottom = top + view;
    let (at_top, at_end) = (top <= px(1.), top >= max - px(1.));
    let cue = px(CUE);
    for (from, to, waiting) in spans {
        let middle = (from + to) / 2.;
        let edge = match () {
            _ if !at_top && middle < top + cue => &mut edges[0],
            _ if !at_end && middle > bottom - cue => &mut edges[1],
            _ => continue,
        };
        edge.count += 1;
        edge.waiting |= waiting;
    }
    edges
}

// Whether a row from `span.0` to `span.1` reaches into `view`.
fn overlaps(span: (Pixels, Pixels), view: (Pixels, Pixels)) -> bool {
    span.1 > view.0 && span.0 < view.1
}

impl Workspace {
    pub(super) fn row_height(&self) -> f32 {
        row_height(self.prefs.two_line_rows)
    }

    // Whether a spinning mark is in the visible part of the sidebar: a
    // tab's row, or a folded folder's header standing for its tabs. Before
    // the list is laid out, any of the workspace's tabs counts.
    pub(super) fn spins_in_sidebar(&self, spins: impl Fn(&Tab) -> bool) -> bool {
        let k = &self.kennel;
        let any = (0..k.tabs.len())
            .filter(|&i| k.space_of(i) == k.space)
            .any(|i| spins(&k.tabs[i]));
        let Some(view) = self.sidebar.view(0.).filter(|_| any) else {
            return any;
        };
        self.rows()
            .iter()
            .filter(|p| overlaps((p.top, p.bottom()), view))
            .any(|p| match p.row {
                Row::Tab(i) => spins(&k.tabs[i]),
                Row::Folder(f) => {
                    let folder = &k.folders[f];
                    folder.collapsed && k.in_tree(&folder.id).any(&spins)
                }
            })
    }

    // The list from top to bottom, as folders::outline lays it out: the
    // pinned tabs, then the folders and the tabs in no folder in their
    // order, each folder's header with its tabs and then the folders inside
    // it. A collapsed folder shows only the active tab, and nothing of the
    // folders inside it; a folder being dragged keeps only its header's
    // place. Hidden sleeping tabs have no row either.
    pub(super) fn rows(&self) -> Vec<Placed> {
        let k = &self.kennel;
        let lifted = match &self.sidebar.drag {
            Some(drag) if drag.held().is_some() => match &drag.what {
                Dragged::Folder(id) => k.folder_index(id),
                Dragged::Tab(_) => None,
            },
            _ => None,
        };
        let in_lifted = |f: usize| lifted.is_some_and(|l| folders::within(&k.folders, f, l));
        let pinned = |i: usize| k.tabs[i].spec.pinned;
        let groups: Vec<Group> = (0..k.tabs.len()).map(|i| k.group_at(i)).collect();
        let mut rows = Vec::new();
        for slot in folders::outline(&k.folders) {
            match slot {
                Slot::Header(f) => {
                    if lifted == Some(f) || !in_lifted(f) && !k.shut(f, false) {
                        rows.push(Row::Folder(f));
                    }
                }
                Slot::Tabs(group) => {
                    let gone = match &group {
                        Group::In(id) => k.folder_index(id).is_some_and(in_lifted),
                        _ => false,
                    };
                    if !gone {
                        rows.extend(
                            (0..k.tabs.len())
                                .filter(|&i| groups[i] == group && !k.hidden(i))
                                .map(Row::Tab),
                        );
                    }
                }
            }
        }
        let mut top = px(LIST_PAD);
        // Whether the row above is a tab under the pins, or anything of a
        // folder's, or a pinned tab.
        let (mut after_tab, mut after_folder, mut after_pin) = (false, false, false);
        rows.into_iter()
            .map(|row| {
                let height = match row {
                    Row::Folder(_) => px(FOLDER_ROW),
                    Row::Tab(_) => px(self.row_height()),
                };
                // A group starts with more room above it: a folder's header
                // after any tab, the tabs in no folder after any folder,
                // folded or not, and anything after the pins.
                let pin = matches!(row, Row::Tab(i) if pinned(i));
                let nested = matches!(row, Row::Tab(i) if k.tabs[i].spec.folder.is_some()) && !pin;
                let starts_group = match row {
                    Row::Folder(_) => after_tab,
                    Row::Tab(_) => after_folder && !nested,
                } || after_pin && !pin;
                after_pin = pin;
                after_tab = matches!(row, Row::Tab(_)) && !pin;
                after_folder = nested || matches!(row, Row::Folder(_));
                if starts_group {
                    top += px(GROUP_GAP);
                }
                if let Row::Folder(f) = row {
                    let open = !k.folders[f].collapsed;
                    top += px(folder_gap(top == px(LIST_PAD), open, starts_group));
                }
                let placed = Placed { row, top, height };
                top += height + px(ROW_GAP);
                placed
            })
            .collect()
    }

    fn key(&self, row: Row) -> Dragged {
        match row {
            Row::Folder(f) => Dragged::Folder(self.kennel.folders[f].id.clone()),
            Row::Tab(i) => Dragged::Tab(self.kennel.tabs[i].id),
        }
    }

    // Tells motion where every row rests this frame, so the ones that rested
    // elsewhere last frame glide over. Tabs showing up under a folder that
    // was folded (or lifted by a drag) last frame come from under its header.
    pub(super) fn lay_out_rows(&mut self, calm: bool) {
        let k = &self.kennel;
        // A tab that just started waiting on you gets its halo.
        let shapes = k.tabs.iter().map(|tab| (tab.id, Shape::of(tab)));
        let now = Instant::now();
        for id in self.motion.started_waiting(shapes) {
            self.fx.pulse(id, now);
        }
        let lifted = match &self.sidebar.drag {
            Some(RowDrag {
                what: Dragged::Folder(id),
                y: Some(_),
                ..
            }) => Some(id.as_str()),
            _ => None,
        };
        let shut_now = |id: &str| k.folder(id).is_some_and(|f| f.collapsed) || lifted == Some(id);
        // Rows closing up after a fold move at closing speed.
        let folding = k
            .folders
            .iter()
            .any(|f| f.collapsed && !self.motion.shut.contains(&f.id));
        let response = (!calm).then_some(if folding { CLOSE } else { OPEN });
        self.motion.show_asleep(k.hidden_asleep() > 0);
        // The headers placed so far this frame. A row showing up because a
        // folder holding it opened comes out from under the outermost one,
        // clipped below it until it rests.
        let mut headers: Vec<usize> = Vec::new();
        let opened: Vec<usize> = (0..k.folders.len())
            .filter(|&f| {
                let id = k.folders[f].id.as_str();
                self.motion.shut.contains(id) && !shut_now(id)
            })
            .collect();
        let under = |headers: &[usize], f: usize, own: bool| {
            folders::ancestry(&k.folders, f)
                .into_iter()
                .skip(usize::from(!own))
                .rev()
                .filter(|a| opened.contains(a))
                .find(|a| headers.contains(a))
                .map_or(Enter::Ease, |a| {
                    Enter::Under(Dragged::Folder(k.folders[a].id.clone()))
                })
        };
        let rows = self.rows();
        for placed in &rows {
            let top = design(placed.top);
            let key = self.key(placed.row);
            match placed.row {
                Row::Folder(f) => {
                    let id = k.folders[f].id.as_str();
                    self.motion.turn(id, !k.folders[f].collapsed, response);
                    let enter = under(&headers, f, false);
                    self.motion.rows.place(key, top, enter, response);
                    headers.push(f);
                }
                Row::Tab(i) => {
                    let folder = k.tabs[i]
                        .spec
                        .folder
                        .as_deref()
                        .and_then(|id| k.folder_index(id));
                    let enter = match folder {
                        Some(f) if !k.tabs[i].spec.pinned => under(&headers, f, true),
                        _ => Enter::Ease,
                    };
                    self.motion.rows.place(key, top, enter, response);
                }
            }
        }
        // A folder that just folded takes its rows back under its header,
        // the outermost one that folded, as they came out.
        let closed: Vec<usize> = (0..k.folders.len())
            .filter(|&f| k.folders[f].collapsed && !self.motion.shut.contains(&k.folders[f].id))
            .collect();
        if response.is_some() && !closed.is_empty() {
            let header = |key: &Dragged| {
                let (f, own) = match key {
                    Dragged::Tab(id) => {
                        let tab = &k.tabs[k.index_of(*id)?];
                        let folder = tab.spec.folder.as_deref().filter(|_| !tab.spec.pinned)?;
                        (k.folder_index(folder)?, true)
                    }
                    Dragged::Folder(id) => (k.folder_index(id)?, false),
                };
                folders::ancestry(&k.folders, f)
                    .into_iter()
                    .skip(usize::from(!own))
                    .rev()
                    .filter(|a| closed.contains(a))
                    .find(|a| headers.contains(a))
                    .map(|a| Dragged::Folder(k.folders[a].id.clone()))
            };
            self.motion.rows.fold_away(header);
        }
        self.motion.rows.finish();
        // The drop line of a drag, gliding from gap to gap.
        let line = match self.drop_target(&rows).filter(|drop| self.drop_moves(drop)) {
            Some(Drop::Tab { line, indent, .. } | Drop::Folder { line, indent, .. }) => {
                Some((design(line), indent))
            }
            Some(Drop::Pinned { line, .. }) => Some((design(line), 0.)),
            _ => None,
        };
        self.motion.aim_line(line, calm);
        self.motion
            .forget_folders(|id| id == elsewhere::CHEVRON || k.folder(id).is_some());
        self.motion.shut = k
            .folders
            .iter()
            .filter(|f| shut_now(&f.id))
            .map(|f| f.id.clone())
            .collect();
        // A new active tab, or the switcher's ring on a tab, brings that row
        // into view once; the rest of the time the scrolling is yours.
        // A ring fading out is not a new one.
        let active = k.tabs.get(k.active).map(|tab| tab.id);
        let rang = self
            .fx
            .locate
            .filter(|(_, at)| self.sidebar.rang != Some(*at));
        // Before its first paint the list has no height to scroll in.
        let painted = self.sidebar.scroll.bounds().size.height > px(0.);
        if !painted || (active == self.sidebar.revealed && rang.is_none()) {
            return;
        }
        let target = rang.map(|(id, _)| id).or(active);
        self.sidebar.revealed = active;
        if let Some((_, at)) = rang {
            self.sidebar.rang = Some(at);
        }
        let row = rows
            .iter()
            .find(|p| matches!(p.row, Row::Tab(i) if Some(k.tabs[i].id) == target));
        if let Some(row) = row {
            self.sidebar.reveal(row);
        }
    }

    pub(super) fn drop_target(&self, rows: &[Placed]) -> Option<Drop> {
        let drag = self.sidebar.drag.as_ref()?;
        let y = drag.held()?;
        match &drag.what {
            Dragged::Tab(_) => {
                let middle = y - drag.grab + px(self.row_height() / 2.);
                self.tab_drop(&drag.tabs, middle, rows)
            }
            Dragged::Folder(id) => self.folder_drop(id, y - drag.grab + px(FOLDER_ROW / 2.), rows),
        }
    }

    // Decided by the row under the middle of the lifted tab: its upper half
    // puts the tabs before that row, the lower half after it, and a folder's
    // header takes them in, but for the top of a top-level folder's header,
    // which puts them in no folder right above it. Over one of the tabs that
    // move, nothing changes.
    fn tab_drop(&self, ids: &[u64], middle: Pixels, rows: &[Placed]) -> Option<Drop> {
        let k = &self.kennel;
        let Some(under) = rows.iter().find(|p| middle < p.bottom() + px(ROW_GAP / 2.)) else {
            // Below everything: the end of the tabs in no folder.
            let line = rows.last().map_or(px(LIST_PAD), line_below);
            return Some(Drop::Tab {
                group: Group::Loose(None),
                before: None,
                line,
                indent: 0.,
            });
        };
        let i = match under.row {
            Row::Folder(f) if k.depth(f) == 0 && upper_third(under, middle) => {
                return Some(Drop::Tab {
                    group: Group::Loose(Some(k.folders[f].id.clone())),
                    before: None,
                    line: line_above(under),
                    indent: 0.,
                });
            }
            Row::Folder(f) => return Some(Drop::IntoFolder(k.folders[f].id.clone())),
            Row::Tab(i) => i,
        };
        let tab = &k.tabs[i];
        if ids.contains(&tab.id) {
            return None;
        }
        if tab.spec.pinned {
            return Some(self.pin_drop(ids, i, middle, under));
        }
        let group = k.group_at(i);
        let indent = NEST * k.tab_depth(i) as f32;
        if middle < under.top + under.height / 2. {
            return Some(Drop::Tab {
                group,
                before: Some(tab.id),
                line: line_above(under),
                indent,
            });
        }
        let before = (i + 1..k.tabs.len())
            .take_while(|&j| k.group_at(j) == group)
            .map(|j| k.tabs[j].id)
            .find(|id| !ids.contains(id));
        Some(Drop::Tab {
            group,
            before,
            line: line_below(under),
            indent,
        })
    }

    // Decided by the row under the middle of the lifted folder: the top of
    // a header puts it right before that folder, beside it, and the rest of
    // the header puts it inside, last, as does a folder's tab. A tab in no
    // folder puts it right above or below that tab, and below everything is
    // last at the top level.
    fn folder_drop(&self, id: &str, middle: Pixels, rows: &[Placed]) -> Option<Drop> {
        let k = &self.kennel;
        let from = k.folder_index(id)?;
        let Some(under) = rows.iter().find(|p| middle < p.bottom() + px(ROW_GAP / 2.)) else {
            let line = rows.last().map_or(px(LIST_PAD), line_below);
            return Some(Drop::Folder {
                at: FolderAt::Top(usize::MAX),
                line,
                indent: 0.,
            });
        };
        match under.row {
            Row::Folder(f) if f == from => None,
            Row::Folder(f) if upper_third(under, middle) => Some(Drop::Folder {
                at: FolderAt::Before(k.folders[f].id.clone()),
                line: line_above(under),
                indent: NEST * k.depth(f) as f32,
            }),
            Row::Folder(f) => Some(Drop::IntoFolder(k.folders[f].id.clone())),
            Row::Tab(i) => match k.group_at(i) {
                Group::In(folder) => Some(Drop::IntoFolder(folder)),
                Group::Pinned => None,
                Group::Loose(_) => {
                    let lifted = Top::Folder(id.to_string());
                    let order: Vec<Top> =
                        k.top_level().into_iter().filter(|t| *t != lifted).collect();
                    let at = order.iter().position(|t| *t == Top::Tab(i))?;
                    let (at, line) = if middle < under.top + under.height / 2. {
                        (at, line_above(under))
                    } else {
                        (at + 1, line_below(under))
                    };
                    Some(Drop::Folder {
                        at: FolderAt::Top(at),
                        line,
                        indent: 0.,
                    })
                }
            },
        }
    }

    // Whether the drop would change anything; nothing is drawn otherwise.
    pub(super) fn drop_moves(&self, drop: &Drop) -> bool {
        let k = &self.kennel;
        let Some(drag) = &self.sidebar.drag else {
            return false;
        };
        let tabs = &drag.tabs;
        match (&drag.what, drop) {
            (Dragged::Tab(_), Drop::Tab { group, before, .. }) => {
                k.would_place_all(tabs, group.clone(), *before)
            }
            (Dragged::Tab(_), Drop::IntoFolder(folder)) => {
                k.would_place_all(tabs, Group::In(folder.clone()), None)
            }
            (Dragged::Folder(id), Drop::Folder { at, .. }) => k.would_place_folder(id, at),
            (Dragged::Folder(id), Drop::IntoFolder(folder)) => {
                k.would_place_folder(id, &FolderAt::Into(folder.clone()))
            }
            (Dragged::Tab(_), Drop::Pinned { before, .. }) => k.would_pin_all(tabs, *before),
            _ => false,
        }
    }

    // A tab held over a folded folder's header opens the folder after a
    // moment, so it can land among that folder's tabs; moving off first
    // leaves it folded.
    pub(super) fn spring_load(&mut self, cx: &mut Context<Workspace>) {
        let rows = self.rows();
        let over = match self.drop_target(&rows) {
            Some(Drop::IntoFolder(id)) if self.kennel.folder(&id).is_some_and(|f| f.collapsed) => {
                Some(id)
            }
            _ => None,
        };
        if over.as_deref() == self.sidebar.spring.as_ref().map(|(id, _)| id.as_str()) {
            return;
        }
        self.sidebar.spring = over.map(|id| {
            let folder = id.clone();
            let open = cx.spawn(async move |this, cx| {
                cx.background_executor().timer(SPRING_LOAD).await;
                let _ = this.update(cx, |this, cx| {
                    this.sidebar.spring = None;
                    let shut = this.kennel.folder(&folder).is_some_and(|f| f.collapsed);
                    // Not saved: it folds again unless the tab lands in it.
                    if this.sidebar.drag.is_some() && shut {
                        this.kennel.toggle_folder(&folder);
                        this.sidebar.sprung.push(folder.clone());
                        cx.notify();
                    }
                });
            });
            (id, open)
        });
    }

    // The drag is over: the folders it opened fold again, all but `kept`,
    // where the tab landed. Returns whether any did.
    pub(super) fn fold_sprung(&mut self, kept: Option<&str>) -> bool {
        let mut folded = false;
        for id in std::mem::take(&mut self.sidebar.sprung) {
            let open = self.kennel.folder(&id).is_some_and(|f| !f.collapsed);
            if open && kept != Some(id.as_str()) {
                self.kennel.toggle_folder(&id);
                folded = true;
            }
        }
        folded
    }

    // ctrl pressed on its own starts the wait for the tab numbers; any other
    // modifier, or letting go, puts them away at once. Nothing animates:
    // this is the keyboard's, and it is used too often to wait for.
    //
    // Only while the window has the keyboard: one that lost it hears no
    // more about ctrl, so it would never see the key let go.
    pub(super) fn peek_modifiers(
        &mut self,
        modifiers: Modifiers,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        if modifiers != Modifiers::control() || self.overlay.is_some() {
            self.end_peek(cx);
            return;
        }
        if self.sidebar.peek || self.sidebar.peek_wait.is_some() {
            return;
        }
        self.sidebar.peek_wait = Some(cx.spawn_in(window, async |this, cx| {
            cx.background_executor().timer(PEEK_DELAY).await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.sidebar.peek_wait = None;
                if window.is_window_active() {
                    this.sidebar.peek = true;
                    cx.notify();
                }
            });
        }));
    }

    // Any key, ctrl+1 included, ends the peek or the wait for it, and so
    // does the mouse: ctrl with a click opens a link, and a hand on the
    // mouse isn't looking for keys.
    pub(super) fn end_peek(&mut self, cx: &mut Context<Workspace>) {
        self.sidebar.peek_wait = None;
        if std::mem::take(&mut self.sidebar.peek) {
            cx.notify();
        }
    }

    // The number ctrl+N takes you to the tab at `index` with, while ctrl is
    // held: its place among the tabs with a row, or 9 for the last of them
    // when it is past the eighth.
    pub(super) fn peek_digit(&self, index: usize) -> Option<usize> {
        if !self.sidebar.peek {
            return None;
        }
        (1..=9).find(|&n| self.kennel.nth_visible(n - 1, n == 9) == Some(index))
    }

    // `strip` is the workspaces' strip (workspaces.rs), drawn under the
    // header once there are two of them.
    pub(super) fn render_sidebar(
        &self,
        mode: SidebarMode,
        strip: Option<AnyElement>,
        cx: &mut Context<Workspace>,
    ) -> AnyElement {
        let t = theme::tokens(cx).clone();
        let floating = mode == SidebarMode::Floating;
        // Slid out by the part not yet shown. Docked, the negative margin
        // pulls the pane along with it, and the gap after the sidebar stays
        // as the island's left gutter, so the island lands where it rests
        // with the sidebar hidden.
        let shown_part = 1. - self.motion.sidebar.value;
        let out = match floating {
            true => -(px(self.sidebar.width) + hairline()) * shown_part,
            false => -px(self.sidebar.width) * shown_part,
        };
        let list = self.sidebar.list.clone();
        let list_at = 1 + usize::from(strip.is_some());
        // A workspace coming on screen: its rows slide in with its panes.
        // Clipped to the sidebar, so the rows never spill into the panes,
        // and measured where they land, so drops aim true mid-slide.
        let (shift, shown) = self.fx.space_shift();
        let panel = div()
            .on_children_prepainted(move |children, _, _| {
                let at = children.get(list_at);
                list.set(at.map(|&b| super::panes::unshifted(b, shift)))
            })
            .overflow_hidden()
            .flex()
            .flex_col()
            .flex_none()
            .w(px(self.sidebar.width))
            .h_full()
            .bg(t.bg_chrome)
            // The header sits as far down as the island's (chrome::island),
            // and the gap above it is the title bar too.
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_none()
                    .child(drag_area("sidebar-top", cx).h(px(ISLAND_GAP)))
                    .child(self.render_sidebar_header(&t, cx)),
            )
            .children(strip)
            .child(
                self.render_list(cx)
                    .relative()
                    .left(px(shift))
                    .opacity(shown),
            )
            .children(self.render_corner(cx))
            .children(self.render_usage_meter(&t, cx))
            .child(self.render_sidebar_footer(&t, cx));
        div()
            .flex()
            .flex_none()
            .h_full()
            .when(floating, |el| {
                el.absolute()
                    .top_0()
                    .left(out)
                    .bottom_0()
                    .shadow(t.outer_shadow(Elevation::Popover))
            })
            .when(!floating, |el| el.ml(out))
            .child(panel)
            .child(self.render_divider(floating, &t, cx))
            .into_any_element()
    }

    fn render_sidebar_header(&self, t: &Tokens, cx: &mut Context<Workspace>) -> Div {
        let awake = self.kennel.running_count();
        let total = self.kennel.tabs.len();
        let scrolled = self.sidebar.scroll.offset().y < px(0.);
        // Quieter while another app is in front, as a native title bar is.
        let (wordmark, buttons) = if self.front {
            (t.text_primary, t.text_secondary)
        } else {
            (t.text_muted, t.text_muted)
        };
        // Where the window's buttons sit in this header (the Mac's traffic
        // lights, or the ones kennel draws where the desktop puts them
        // first) they take the wordmark's place: the header has no room for
        // both at the sidebar's narrowest.
        let lights = self.title_inset > Pixels::ZERO;
        let start = &self.caption.start;
        let wordmark_shown = !lights && start.is_empty();
        // The count the header shows, and its word. Selecting tabs never
        // takes its place: how many wait on you is the one glance at the
        // top of the list that says something needs you.
        let (count, lead) = lead(self.kennel.tabs.iter().map(Shape::of), awake);
        let shown = (total > 0).then_some((count, lead.word()));
        let picked = self.selection.len();
        let fit = header_fit(
            self.sidebar.width,
            HeaderRoom {
                start: start_room(design(self.title_inset * LIGHTS_SHRINK), start.len()),
                count: shown.map_or(0., |(n, _)| count_room(n.to_string().len())),
                word: shown.map_or(0., |(_, word)| word_room(word)),
                picked: picked_room(picked, true),
                picked_short: picked_room(picked, false),
                inbox: self.inbox_button_width(),
            },
        );
        div()
            .flex()
            .flex_none()
            .items_center()
            .h(px(H_PANE_HEADER))
            .when(wordmark_shown, |el| el.pl(px(EDGE_X)))
            // The buttons' faces sit 8 px from the edge, inside their hit
            // area.
            .when(!start.is_empty(), |el| el.pl(px(S6)))
            .pr(px(S6))
            .border_b_1()
            .border_color(if scrolled { t.divider } else { t.bg_chrome })
            // The lights end 66 px in; the rest of their 80 is clear space,
            // part of which gives way before the header drops anything.
            .when(lights, |el| {
                el.child(
                    drag_area("sidebar-lights", cx)
                        .flex_shrink(1.)
                        .w(self.title_inset)
                        .min_w(self.title_inset * LIGHTS_SHRINK)
                        .h_full(),
                )
            })
            .when(!start.is_empty(), |el| {
                el.child(window_buttons(start, self.caption.maximized, t))
                    .child(drag_area("sidebar-after-buttons", cx).w(px(S8)).h_full())
            })
            .when(wordmark_shown, |el| {
                // The wordmark is the logo's lettering, lowercase by the
                // owner's choice, not the name written in a sentence.
                el.child(
                    drag_area("sidebar-wordmark", cx)
                        .typ(Type::Wordmark)
                        .text_color(wordmark)
                        .child("kennel"),
                )
            })
            .when(fit.count && total > 0, |el| {
                // How many tabs cost memory right now; a click shows what
                // they cost, the usage limits and a way to sleep idle tabs.
                let words = lead_words(count, lead, awake, total);
                // Waiting is the one count in the warning's text color.
                let color = match lead {
                    Lead::Waiting => t.warn_text,
                    Lead::Working => t.text_secondary,
                    Lead::Awake => t.text_muted,
                };
                el.child(
                    ghost_sm("awake-count", Role::Button, words.clone(), t)
                        // The text sits 8 px after the wordmark.
                        .ml(px(S2))
                        .text_color(color)
                        .tooltip(action_tooltip(words, "show-usage"))
                        .tooltip_show_delay(tooltip_delay())
                        .on_click(cx.listener(|this, _, window, cx| {
                            if this.overlay.is_none() {
                                this.open_usage(window, cx);
                            }
                        }))
                        // The digits, one width each so the word holds still
                        // as the count changes, and the word on one baseline.
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(S4))
                                .child(div().tabular_nums().child(count.to_string()))
                                .when(fit.word, |el| el.child(lead.word())),
                        ),
                )
            })
            // How many tabs are selected, beside the count; a click clears
            // the selection, as esc does.
            .when(fit.picked && picked > 0, |el| {
                el.child(self.render_selected_count(fit.picked_word, t, cx))
            })
            .child(drag_area("sidebar-drag", cx).flex_1().h_full())
            // Only while something is new: an empty inbox has nothing to
            // say, and its key and the tray still open it.
            .children((self.attention.unread() > 0).then(|| self.render_inbox_button(t, cx)))
            // A right click offers a folder too, which the header no longer
            // has a button of its own for.
            .child(
                icon_button_tinted("sidebar-new", IconName::Plus.path(), "New tab", buttons, t)
                    .tooltip(action_tooltip_noted(
                        "New tab",
                        "new-tab",
                        "Right-click for a new folder",
                    ))
                    .tooltip_show_delay(tooltip_delay())
                    .on_click(cx.listener(|this, _, window, cx| {
                        if this.overlay.is_none() {
                            this.open_new_tab(window, cx);
                        }
                    }))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(|this, e: &MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            if this.overlay.is_none() {
                                let menu =
                                    Menu::new_things(e.position).pressed(e.button, e.position);
                                this.open_overlay(Overlay::Menu(menu), window, cx);
                            }
                        }),
                    ),
            )
            .child(
                icon_button_tinted(
                    "sidebar-hide",
                    IconName::PanelLeftClose.path(),
                    "Hide sidebar",
                    buttons,
                    t,
                )
                .tooltip(action_tooltip("Hide sidebar", "toggle-sidebar"))
                .tooltip_show_delay(tooltip_delay())
                .on_click(cx.listener(|this, _, _, cx| this.set_sidebar(false, cx))),
            )
    }

    // The rows of a folder that just folded, sliding up under its header
    // (Flip::fold_away), clipped below it as they go. Under every row, so
    // the rows closing up below pass over them.
    fn render_folding_away(
        &self,
        window: Option<(Pixels, Pixels)>,
        cx: &mut Context<Workspace>,
    ) -> Vec<Div> {
        let mut out = Vec::new();
        for (key, top) in self.motion.rows.leaving() {
            let (row, height) = match &key {
                Dragged::Tab(id) => match self.kennel.index_of(*id) {
                    Some(i) => (Row::Tab(i), self.row_height()),
                    None => continue,
                },
                Dragged::Folder(id) => match self.kennel.folder_index(id) {
                    Some(f) => (Row::Folder(f), FOLDER_ROW),
                    None => continue,
                },
            };
            let (offset, opacity) = self.motion.rows.at(&key);
            let drawn = top + offset;
            let cut = self
                .motion
                .rows
                .clip(&key, FOLDER_ROW)
                .map_or(0., |clip| motion::cut(drawn, height, clip));
            let span = (px(drawn), px(drawn + height));
            if cut >= height || window.is_some_and(|window| !overlaps(span, window)) {
                continue;
            }
            let element = match row {
                Row::Folder(f) => self.render_folder(f, false, cx),
                Row::Tab(i) => self.render_row(i, cx),
            };
            out.push(
                div()
                    .absolute()
                    .left(px(LIST_LEFT))
                    .right(px(LIST_RIGHT))
                    .top(px(drawn + cut))
                    .h(px(height - cut))
                    .overflow_hidden()
                    .opacity(opacity)
                    .child(div().flex().flex_col().mt(px(-cut)).child(element)),
            );
        }
        out
    }

    fn render_list(&self, cx: &mut Context<Workspace>) -> Stateful<Div> {
        let t = theme::tokens(cx).clone();
        // The panes are drawn after the list, and a row's fill says its pane
        // is drawn: when they leave a different set drawn than the rows were
        // filled for, as a window narrowed enough to hide one, the rows are
        // filled again.
        if self.kennel.places() > 1 {
            let filled = self.kennel.drawn.clone();
            let this = cx.entity().downgrade();
            cx.defer(move |cx| {
                let _ = this.update(cx, |this, cx| {
                    if this.kennel.drawn != filled {
                        cx.notify();
                    }
                });
            });
        }
        let rows = self.rows();
        let drop = self.drop_target(&rows).filter(|drop| self.drop_moves(drop));
        let into = match &drop {
            Some(Drop::IntoFolder(id)) => Some(id.as_str()),
            _ => None,
        };
        // Each row sits at its own top, so it can be drawn away from it while
        // it glides. The active tab is drawn over the other tabs it passes,
        // and headers over all tabs: rows unfolding come out from under them.
        let mut tabs = Vec::new();
        let mut active = None;
        let mut headers = Vec::new();
        // The folder a dragged tab would drop into is drawn over the tab,
        // which covers its header otherwise: the tab goes in under it.
        let mut target = None;
        // Rows far out of sight aren't built: a long list costs a frame what
        // a screenful does. The active tab, the folder a drag would drop
        // into and a row being renamed, whose input has the keys, always are.
        let window = self.sidebar.built_window();
        let renaming = self.rename.as_ref().map(|r| &r.target);
        let dragged = self.sidebar.drag.as_ref();
        for placed in &rows {
            let key = self.key(placed.row);
            let (offset, opacity) = self.motion.rows.at(&key);
            // A row coming out from under its folder's header shows only
            // below the header: its top is cut off until it is clear.
            let drawn = placed.top + px(offset);
            let kept = match placed.row {
                Row::Folder(f) => {
                    let id = self.kennel.folders[f].id.as_str();
                    into == Some(id)
                        || matches!(renaming, Some(Renaming::Folder(r)) if r == id)
                        || dragged.is_some_and(|d| matches!(&d.what, Dragged::Folder(r) if r == id))
                }
                Row::Tab(i) => {
                    let id = self.kennel.tabs[i].id;
                    i == self.kennel.active
                        || matches!(renaming, Some(Renaming::Tab(r) | Renaming::Note(r)) if *r == id)
                        || dragged.is_some_and(|d| d.tabs.contains(&id))
                }
            };
            if !kept
                && window.is_some_and(|window| !overlaps((drawn, drawn + placed.height), window))
            {
                continue;
            }
            let cut = self.motion.rows.clip(&key, FOLDER_ROW).map_or(0., |clip| {
                motion::cut(design(drawn), design(placed.height), clip)
            });
            let element = match placed.row {
                Row::Folder(f) => {
                    let highlight = into == Some(self.kennel.folders[f].id.as_str());
                    self.render_folder(f, highlight, cx)
                }
                Row::Tab(i) => self.render_row(i, cx),
            };
            let row = div()
                .absolute()
                .left(px(LIST_LEFT))
                .right(px(LIST_RIGHT))
                .top(drawn + px(cut))
                .flex()
                .flex_col()
                .when(opacity < 1., |el| el.opacity(opacity));
            let row = if cut > 0. {
                row.h(placed.height - px(cut)).overflow_hidden().child(
                    div()
                        .flex_shrink_0()
                        .flex()
                        .flex_col()
                        .mt(px(-cut))
                        .child(element),
                )
            } else {
                row.child(element)
            };
            match placed.row {
                Row::Folder(f) if into == Some(self.kennel.folders[f].id.as_str()) => {
                    target = Some(row)
                }
                Row::Folder(_) => headers.push(row),
                Row::Tab(i) if i == self.kennel.active => active = Some(row),
                Row::Tab(_) => tabs.push(row),
            }
        }
        let going = self.render_folding_away(window, cx);
        let mut height = rows.last().map_or(px(LIST_PAD), Placed::bottom) + px(LIST_PAD);
        // Under the last row as it is drawn, so it moves along while the
        // rows glide.
        let asleep = self.kennel.hidden_asleep();
        let mut next = rows.last().map_or(px(LIST_PAD), |p| {
            p.bottom() + px(self.motion.rows.at(&self.key(p.row)).0 + ROW_GAP)
        });
        let mut asleep_span = None;
        let asleep = (asleep > 0).then(|| {
            let top = next;
            asleep_span = Some((top, top + px(ASLEEP), false));
            next += px(ASLEEP + ROW_GAP);
            height += px(ASLEEP + ROW_GAP);
            self.render_asleep(asleep, top, &t, cx)
        });
        // The sessions running outside kennel, at the foot; under the
        // empty list's words when there are no tabs.
        if rows.is_empty() && asleep.is_none() {
            next = px(S12 + ASLEEP);
        }
        let elsewhere = self.render_elsewhere(next, &t, cx).map(|(group, tall)| {
            height = height.max(next + px(tall + LIST_PAD));
            group
        });
        let k = &self.kennel;
        let waits = |row: Row| match row {
            Row::Tab(i) => Shape::of(&k.tabs[i]) == Shape::Waiting,
            Row::Folder(f) => {
                k.folders[f].collapsed
                    && k.in_tree(&k.folders[f].id)
                        .any(|tab| Shape::of(tab) == Shape::Waiting)
            }
        };
        let spans = rows.iter().map(|p| (p.top, p.bottom(), waits(p.row)));
        let outside = self
            .elsewhere_spans(next)
            .into_iter()
            .map(|(from, to)| (from, to, false));
        let [above, below] = self.sidebar.hidden(spans.chain(asleep_span).chain(outside));
        let lifted = self.render_lifted(drop.as_ref(), cx);
        // The tabs and folders are read as one tree, "Tabs"; the line of
        // sleeping tabs and the sessions elsewhere are read after it, on
        // their own. A folder that is a drop's target is drawn above the
        // lifted row, out of the tree while the drag lasts.
        let tree = div()
            .id("tab-tree")
            .tree("Tabs")
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .children(going)
            .children(tabs)
            .children(active)
            .children(headers);
        let content = div()
            .relative()
            .w_full()
            .h(height)
            .child(tree)
            .children(asleep)
            .children(elsewhere)
            .children(lifted)
            .children(target);
        let track = |this: &mut Workspace, bounds: Bounds<Pixels>, y: Pixels| {
            let top = bounds.top() + this.sidebar.scroll.offset().y;
            if let Some(drag) = &mut this.sidebar.drag {
                drag.y = Some(y - top);
                true
            } else {
                false
            }
        };
        let empty = empty_line(rows.is_empty(), self.kennel.tabs.len()).map(|line| {
            div()
                .absolute()
                .top(px(S12))
                .left(px(EDGE_X))
                .typ(Type::Small)
                .text_color(t.text_muted)
                .child(line)
        });
        // Holds the keys while tabs are selected (focus_active). It takes
        // no room, so a click never focuses it the way it would a row.
        let keys = div()
            .id("tab-list-keys")
            .absolute()
            .size_0()
            .key_context(LIST)
            .track_focus(&self.list_focus);
        div()
            .id("tab-list")
            .relative()
            .flex_1()
            .min_h_0()
            .child(keys)
            .children(empty)
            .child(super::scroll::elastic(
                "tab-band",
                &self.sidebar.scroll,
                div()
                    .id("tab-scroll")
                    .size_full()
                    .overflow_y_scroll()
                    .track_scroll(&self.sidebar.scroll)
                    .on_drag_move(cx.listener(move |this, e: &DragMoveEvent<DragTab>, _, cx| {
                        if track(this, e.bounds, e.event.position.y) {
                            this.spring_load(cx);
                            cx.notify();
                        }
                    }))
                    .on_drag_move(cx.listener(
                        move |this, e: &DragMoveEvent<DragFolder>, window, cx| {
                            super::controls::grabbing(window, cx);
                            if track(this, e.bounds, e.event.position.y) {
                                cx.notify();
                            }
                        },
                    ))
                    .on_drop(cx.listener(|this, _: &DragTab, window, cx| this.drop_row(window, cx)))
                    .on_drop(
                        cx.listener(|this, _: &DragFolder, window, cx| this.drop_row(window, cx)),
                    )
                    .child(content),
            ))
            .vertical_scrollbar(&self.sidebar.scroll)
            .when(above.count > 0, |el| {
                el.child(more_cue(above, false, &t, cx))
            })
            .when(below.count > 0, |el| {
                el.child(more_cue(below, true, &t, cx))
            })
    }

    // Quiet, with the sleeping tabs' own ring lined up under the rows' marks;
    // a click brings them back.
    fn render_asleep(
        &self,
        count: usize,
        top: Pixels,
        t: &Tokens,
        cx: &mut Context<Workspace>,
    ) -> Stateful<Div> {
        let hover = t.hover;
        ringed(div().id("asleep"), Role::Button, "Show sleeping tabs", t)
            .absolute()
            .left(px(LIST_LEFT))
            .right(px(LIST_RIGHT))
            .top(top)
            .flex()
            .items_center()
            .gap(px(S8))
            .h(px(ASLEEP))
            .pl(px(ROW_X))
            .rounded(px(R_SM))
            .typ(Type::Small)
            .text_color(t.text_muted)
            .hover(move |s| s.bg(hover))
            .when(self.motion.asleep.value < 1., |el| {
                el.opacity(self.motion.asleep.value)
            })
            .tooltip(action_tooltip("Show sleeping tabs", "hide-sleeping"))
            .tooltip_show_delay(tooltip_delay())
            .on_click(cx.listener(|this, _, _, cx| {
                if this.overlay.is_none() {
                    this.set_hide_asleep(false, false, cx);
                }
            }))
            .child(status_slot(marks::status(Shape::Sleeping, t)))
            .child(format!("{count} asleep"))
    }

    // Worked out from the rows as they were drawn during the drag, before the
    // drag is cleared and the lifted folder's tabs come back.
    pub(super) fn drop_row(&mut self, window: &mut Window, cx: &mut Context<Workspace>) {
        let rows = self.rows();
        let drop = self.drop_target(&rows);
        self.sidebar.spring = None;
        let kept = match &drop {
            Some(Drop::IntoFolder(id)) => Some(id.clone()),
            Some(Drop::Tab {
                group: Group::In(id),
                ..
            }) => Some(id.clone()),
            _ => None,
        };
        let folded = self.fold_sprung(kept.as_deref());
        let Some(drag) = self.sidebar.drag.take() else {
            if folded {
                self.save(cx);
            }
            return;
        };
        if let Some(y) = drag.y {
            self.motion.rows.release(&drag.what, design(y - drag.grab));
        }
        // By id: a tab closed or moved during the drag shifts the indexes.
        let tabs = &drag.tabs;
        // Out of a folder that gives a claude or codex tab its account, the
        // tab would look for its session under another one: ask first.
        let going = match &drop {
            Some(Drop::Tab { group, before, .. }) => Some((group.clone(), *before)),
            Some(Drop::IntoFolder(folder)) => Some((Group::In(folder.clone()), None)),
            _ => None,
        };
        if let (Dragged::Tab(_), Some((group, before))) = (&drag.what, going)
            && self.kennel.place_leaves_account(tabs, &group).is_some()
        {
            if folded {
                self.save(cx);
            }
            self.place_tabs(tabs.clone(), group, before, window, cx);
            return;
        }
        let moved = match (drag.what, drop) {
            (Dragged::Tab(_), Some(Drop::Tab { group, before, .. })) => {
                self.kennel.place_all(tabs, group, before)
            }
            (Dragged::Tab(_), Some(Drop::IntoFolder(folder))) => {
                self.kennel.place_all(tabs, Group::In(folder), None)
            }
            (Dragged::Folder(id), Some(Drop::Folder { at, .. })) => {
                self.place_folder_asking(id, at, window, cx)
            }
            (Dragged::Folder(id), Some(Drop::IntoFolder(folder))) => {
                self.place_folder_asking(id, FolderAt::Into(folder), window, cx)
            }
            (Dragged::Tab(_), Some(Drop::Pinned { before, .. })) => {
                self.kennel.pin_all(tabs, before)
            }
            _ => false,
        };
        if moved || folded {
            self.save(cx);
        }
        cx.notify();
    }

    // Puts tabs in a folder, or out of one, from a drag or a menu. Out of
    // a folder that gives a claude or codex tab its account, the tab would
    // look for its session under another one, so that asks first.
    pub(super) fn place_tabs(
        &mut self,
        tabs: Vec<u64>,
        group: Group,
        before: Option<u64>,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        if !self.kennel.would_place_all(&tabs, group.clone(), before) {
            return;
        }
        if let Some(var) = self.kennel.place_leaves_account(&tabs, &group) {
            let ask = Confirm::LeaveAccount {
                tabs: self.kennel.place_leavers(&tabs, &group),
                var,
                change: AccountChange::Tabs {
                    tabs,
                    group,
                    before,
                },
            };
            self.confirm(ask, window, cx);
        } else if self.kennel.place_all(&tabs, group, before) {
            self.save(cx);
        }
        cx.notify();
    }

    // One row: a field that jumps to a tab (the switcher), then sessions and
    // settings. New tab lives in the header; All keys has its key, the Help menu
    // and settings.
    fn render_sidebar_footer(&self, t: &Tokens, cx: &mut Context<Workspace>) -> Div {
        let lit = t.text_secondary;
        // With no tray to quit from, quitting gets a button here too, and
        // the jump field gives up the room for it.
        let quit = (!self.tray).then(|| quit_button(t, cx));
        let width = self.sidebar.width - if quit.is_some() { QUIT_ROOM } else { 0. };
        let label = if width >= JUMP_WORDS_FROM {
            "Jump to a tab"
        } else {
            "Jump"
        };
        let jump = ringed(div().id("footer-jump"), Role::Button, "Jump to a tab", t)
            .flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .gap(px(S6))
            .h(px(H_INPUT))
            // The search icon centers on the rows' glyphs above it.
            .pl(px(ROW_X - S2))
            .pr(px(S8))
            // Drawn as a field, which is what it opens: on the field
            // plane with the edge ring, its words lifting under the pointer.
            .rounded(px(R_SM))
            .bg(t.field)
            .shadow(t.shadow(Elevation::Raised))
            .group("footer-jump")
            .tooltip(action_tooltip("Jump to a tab", "quick-switch"))
            .tooltip_show_delay(tooltip_delay())
            .on_click(cx.listener(|this, _, window, cx| {
                if this.overlay.is_none() {
                    this.open_switcher(window, cx);
                }
            }))
            .child(icon(IconName::Search.path(), ICON, t.text_muted))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .typ(Type::Small)
                    .text_color(t.text_muted)
                    .group_hover("footer-jump", move |s| s.text_color(lit))
                    .child(label),
            );
        // The mouse's way to every session: the library, where a click
        // shows what one did before it opens.
        let sessions = icon_button_bar("footer-sessions", assets::HISTORY, "Your sessions", t)
            .tooltip(action_tooltip("Your sessions", "library"))
            .tooltip_show_delay(tooltip_delay())
            .on_click(cx.listener(|this, _, window, cx| {
                if this.overlay.is_none() {
                    this.open_library(&crate::actions::OpenLibrary, window, cx);
                }
            }));
        let settings = icon_button_bar("footer-settings", IconName::Settings.path(), "Settings", t)
            .tooltip(action_tooltip("Settings", "settings"))
            .tooltip_show_delay(tooltip_delay())
            .on_click(cx.listener(|this, _, window, cx| {
                if this.overlay.is_none() {
                    this.open_settings(window, cx);
                }
            }));
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(S4))
            .h(px(FOOTER))
            .pl(px(S8))
            .pr(px(S6))
            .child(jump)
            .child(
                div()
                    .flex()
                    .flex_none()
                    .child(sessions)
                    .child(settings)
                    .children(quit),
            )
    }

    // Docked, the gap between the sidebar and the island is the handle,
    // with a line in it only while the pointer is over it, strong, and in
    // the accent while it is dragged. Floating over the pane, the sidebar
    // keeps a hairline edge with the handle on it.
    fn render_divider(&self, floating: bool, t: &Tokens, cx: &mut Context<Workspace>) -> Div {
        let strong = t.border_strong;
        let dragging = cx.has_active_drag() && self.sidebar.resizing;
        let gap = px(ISLAND_GAP);
        // The line, in the middle of the handle.
        let line = div()
            .absolute()
            .left(px(ISLAND_GAP / 2.))
            .w(hairline())
            .when(dragging, |el| el.bg(t.accent))
            .when(!dragging, |el| {
                el.group_hover("divider", move |s| s.bg(strong))
            });
        let line = match floating {
            true => line.top_0().bottom_0(),
            // As tall as the island beside it.
            false => line.top(gap).bottom(gap),
        };
        div()
            .relative()
            .flex_none()
            .h_full()
            .map(|el| match floating {
                true => el.w(hairline()).bg(t.divider),
                false => el.w(gap),
            })
            .group("divider")
            .child(
                div()
                    .id("divider-handle")
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .map(|el| match floating {
                        true => el.left(px(-ISLAND_GAP / 2.)),
                        false => el.left_0(),
                    })
                    .w(gap)
                    .cursor_col_resize()
                    .on_drag(ResizeSidebar, |_, _, _, cx| cx.new(|_| Ghost))
                    .on_click(cx.listener(|this, e: &ClickEvent, _, cx| {
                        if e.click_count() == 2 {
                            this.sidebar.width = DEFAULT_WIDTH;
                            cx.notify();
                        }
                    }))
                    .child(line),
            )
    }
}

// Quitting for good, for when no panel shows the tray. It asks first while
// tabs run, as the quit key does, which its tooltip names as settings does.
// With a tray, quit lives in its menu instead: the footer is short of room,
// and a button there would take the jump field's keys at the default width.
// A visible quit everywhere means the tray menu where there is a tray, and
// this button where there is none.
// The drop line in the gap above a row, and below it.
fn line_above(row: &Placed) -> Pixels {
    row.top - px((ROW_GAP + LINE) / 2.)
}

fn line_below(row: &Placed) -> Pixels {
    row.bottom() + px((ROW_GAP - LINE) / 2.)
}

// The top third of a folder's header puts what is dropped there before the
// folder instead of inside it.
fn upper_third(row: &Placed, middle: Pixels) -> bool {
    middle < row.top + row.height / 3.
}

// The header's empty part moves the window, as a title bar does
// (chrome::moves_window), and under client decorations a right click opens
// the compositor's window menu, as on the pane's header.
fn drag_area(id: &'static str, cx: &mut Context<Workspace>) -> Stateful<Div> {
    super::chrome::moves_window(div().id(id), cx).on_mouse_down(
        MouseButton::Right,
        |e, window, _| {
            let csd = matches!(window.window_decorations(), Decorations::Client { .. });
            if csd && window.window_controls().window_menu {
                window.show_window_menu(e.position);
            }
        },
    )
}

fn quit_button(t: &Tokens, cx: &mut Context<Workspace>) -> Stateful<Div> {
    icon_button_bar("footer-quit", assets::POWER, "Quit Kennel", t)
        .tooltip(last_key_tooltip("Quit Kennel", "quit"))
        .tooltip_show_delay(tooltip_delay())
        .on_click(cx.listener(|this, _, window, cx| this.quit(&Quit, window, cx)))
}

// "2 more ↓" at a clipped edge of the list, centered over a fade from the
// sidebar's own color, so the rows sink under it instead of meeting a bar;
// in the waiting color with its ring while a row out of sight waits on you.
// A click on the words scrolls a page that way; the fade around them
// passes clicks to the rows under it. Under the pointer the words sit on
// the hover fill, which shows in the waiting color too, where the text
// can't lift any further.
fn more_cue(edge: Edge, down: bool, t: &Tokens, cx: &mut Context<Workspace>) -> Div {
    let (arrow, angle) = if down { ("↓", 180.) } else { ("↑", 0.) };
    let (ink, lifted) = match edge.waiting {
        true => (t.warn_text, t.warn_text),
        false => (t.text_muted, t.text_secondary),
    };
    let (plane, hover) = (t.bg_chrome, t.hover);
    div()
        .absolute()
        .left_0()
        .right_0()
        .when(down, |el| el.bottom_0().items_end().pb(px(S4)))
        .when(!down, |el| el.top_0().items_start().pt(px(S4)))
        .flex()
        .justify_center()
        .h(px(CUE))
        // Solid after a short fade from the rows, well before the words, so
        // they never sit on a row's.
        .bg(linear_gradient(
            angle,
            linear_color_stop(plane.opacity(0.), 0.),
            linear_color_stop(plane, CUE_FADE / CUE),
        ))
        .typ(Type::Caption)
        .text_color(ink)
        // The ring centered on the words' line, as it is on a row's.
        .child(
            div()
                .id(if down { "more-below" } else { "more-above" })
                .flex()
                .items_center()
                .gap(px(S4))
                .h(px(H_BADGE))
                .px(px(S8))
                .rounded_full()
                .when(edge.waiting, |el| {
                    el.child(marks::status(Shape::Waiting, t))
                })
                .child(div().tabular_nums().child(edge.count.to_string()))
                .child(format!("more {arrow}"))
                .hover(move |s| s.bg(hover).text_color(lifted))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.sidebar.scroll_page(down);
                    cx.notify();
                })),
        )
}

// What the list says with no rows: the pane says what to do next, so a
// first launch's list says nothing, and a workspace with none while others
// have tabs says it is this one.
fn empty_line(no_rows: bool, tabs: usize) -> Option<&'static str> {
    (no_rows && tabs > 0).then_some("No tabs in this workspace yet")
}

#[cfg(test)]
mod tests {
    // Not super::*: that brings in GPUI's own test attribute.
    use super::{
        CUE, DEFAULT_WIDTH, Edge, HEADER_BUTTON, HeaderFit, HeaderRoom, LIGHTS_SHRINK, Lead,
        MAX_WIDTH, MIN_WIDTH, S6, count_room, empty_line, header_fit, header_needs, lead,
        lead_words, overlaps, picked_label, picked_room, px, start_room, under_cues, word_room,
    };

    #[test]
    fn an_empty_list_speaks_only_for_a_workspace_with_none() {
        // A first launch: the pane says how to start, the list nothing.
        assert_eq!(empty_line(true, 0), None);
        // Tabs elsewhere, none here.
        assert_eq!(empty_line(true, 3), Some("No tabs in this workspace yet"));
        // Rows to show.
        assert_eq!(empty_line(false, 3), None);
    }

    #[test]
    fn each_workspace_keeps_its_own_place_in_the_list() {
        use gpui_kit::point;
        let mut s = super::SidebarState::new(DEFAULT_WIDTH, None);
        s.scroll.set_offset(point(px(0.), px(-300.)));
        s.switch_list("a", "b");
        assert_eq!(s.scroll.offset().y, px(0.), "a new one starts at the top");
        s.scroll.set_offset(point(px(0.), px(-40.)));
        s.switch_list("b", "a");
        assert_eq!(s.scroll.offset().y, px(-300.));
        s.switch_list("a", "b");
        assert_eq!(s.scroll.offset().y, px(-40.));
    }

    // A tab's row is one line unless the setting asks for two, and the
    // gaps add up to 12 px between groups.
    #[test]
    fn rows_are_one_line_unless_asked_for_two() {
        assert_eq!(super::row_height(false), 36.);
        assert_eq!(super::row_height(true), 52.);
        assert_eq!(super::ROW_GAP + super::GROUP_GAP, 12.);
    }

    // A folder's header has a little more room above it when it opens onto
    // its tabs or starts a group; folded folders in a run stay close, and
    // the first row of the list gets nothing extra.
    #[test]
    fn open_folders_get_room_above_and_folded_ones_stay_close() {
        use super::{FOLDER_GAP, folder_gap};
        assert_eq!(FOLDER_GAP, 4.);
        assert_eq!(folder_gap(false, true, false), FOLDER_GAP);
        assert_eq!(folder_gap(false, false, true), FOLDER_GAP);
        assert_eq!(folder_gap(false, true, true), FOLDER_GAP);
        assert_eq!(folder_gap(false, false, false), 0.);
        assert_eq!(folder_gap(true, true, false), 0.);
    }

    #[test]
    fn a_row_is_built_only_when_it_reaches_into_view() {
        let view = (px(100.), px(300.));
        let row = |top: f32| (px(top), px(top + 32.));
        assert!(overlaps(row(150.), view));
        // Cut by either edge, it still shows a part.
        assert!(overlaps(row(80.), view));
        assert!(overlaps(row(290.), view));
        // Touching an edge shows nothing of it.
        assert!(!overlaps(row(68.), view));
        assert!(!overlaps(row(300.), view));
        assert!(!overlaps(row(1000.), view));
    }
    use crate::prefs::INTERFACE_SIZES;
    use crate::ui::inbox::inbox_button_width;

    // The Mac's lights take 80 window pixels, so more design pixels the
    // smaller the interface is.
    fn lights(percent: u32) -> f32 {
        80. * LIGHTS_SHRINK * 100. / percent as f32
    }

    fn room(start: f32, count: Option<(usize, &str)>, picked: usize, inbox: f32) -> HeaderRoom {
        HeaderRoom {
            start,
            count: count.map_or(0., |(n, _)| count_room(n.to_string().len())),
            word: count.map_or(0., |(_, word)| word_room(word)),
            picked: picked_room(picked, true),
            picked_short: picked_room(picked, false),
            inbox,
        }
    }

    #[test]
    fn the_room_at_the_start_is_what_sits_there() {
        // 20 px in, then "kennel".
        assert_eq!(start_room(0., 0), 70.);
        // 6 px in, the buttons 2 px apart, 8 px after them.
        assert_eq!(start_room(0., 1), 46.);
        assert_eq!(start_room(0., 2), 80.);
        assert_eq!(start_room(0., 3), 114.);
        assert_eq!(lights(100), 68.);
        assert_eq!(start_room(lights(100), 0), 68.);
        assert_eq!(count_room(0), 0.);
        assert!((count_room(2) - 29.8).abs() < 0.01);
        assert_eq!(picked_room(0, true), 0.);
        assert_eq!(picked_label(3, true), "3 selected");
        assert_eq!(picked_label(3, false), "3");
    }

    // Starting is not at work yet: a tab only starting counts as awake.
    #[test]
    fn the_header_count_leads_with_what_wants_you() {
        use super::Shape::*;
        assert_eq!(lead([Running, Sleeping], 1), (1, Lead::Awake));
        assert_eq!(lead([Working, Starting, Running], 3), (1, Lead::Working));
        assert_eq!(lead([Starting, Starting], 2), (2, Lead::Awake));
        assert_eq!(lead([Working, Waiting, Running], 3), (1, Lead::Waiting));
        assert_eq!(lead([], 0), (0, Lead::Awake));
        assert_eq!(
            lead_words(1, Lead::Waiting, 3, 5),
            "1 waiting on you, 3 of 5 tabs awake · usage"
        );
    }

    #[test]
    fn the_sidebar_header_never_holds_more_than_it_has_room_for() {
        let mut starts = vec![start_room(0., 0)];
        starts.extend((1..=3).map(|buttons| start_room(0., buttons)));
        starts.extend(INTERFACE_SIZES.iter().map(|&p| start_room(lights(p), 0)));
        let counts = [
            None,
            Some((3, "awake")),
            Some((12, "awake")),
            Some((120, "awake")),
            Some((12, "waiting")),
            Some((12, "working")),
        ];
        for start in starts {
            for count in counts {
                for picked in [0, 3, 40] {
                    // Only tabs are selected, so a count shows with them.
                    if count.is_none() && picked > 0 {
                        continue;
                    }
                    for unread in [0, 5, 140] {
                        let mut width = MIN_WIDTH;
                        while width <= MAX_WIDTH {
                            let inbox = inbox_button_width(unread, width);
                            let room = room(start, count, picked, inbox);
                            let fit = header_fit(width, room);
                            let needs = header_needs(fit, room);
                            assert!(needs <= width, "{room:?} at {width} px: {fit:?}");
                            // The selection's word goes first, then the
                            // count's, then the badge, then the count.
                            let order = match picked {
                                0 => vec![fit.word, fit.count],
                                _ => vec![fit.picked_word, fit.word, fit.picked, fit.count],
                            };
                            assert!(order.is_sorted(), "{room:?} at {width} px: {fit:?}");
                            width += 1.;
                        }
                    }
                }
            }
        }
    }

    // With nothing new the header holds the count, + and hide sidebar.
    #[test]
    fn an_empty_inbox_takes_no_room_in_the_header() {
        assert_eq!(inbox_button_width(0, DEFAULT_WIDTH), 0.);
        let calm = room(start_room(lights(100), 0), Some((12, "awake")), 0, 0.);
        // The lights, "12 awake", two buttons and 6 px fit the narrowest.
        let needs = 68. + count_room(2) + word_room("awake") + 2. * HEADER_BUTTON + S6;
        assert!(header_fit(MIN_WIDTH, calm).word);
        assert!((header_needs(header_fit(MIN_WIDTH, calm), calm) - needs).abs() < 0.01);
    }

    // On a Mac at the default width, "1 waiting" and "3 selected" fit
    // side by side; narrower, the selection's word goes before "waiting".
    #[test]
    fn selecting_keeps_the_waiting_count() {
        let mac = room(start_room(lights(100), 0), Some((1, "waiting")), 3, 0.);
        assert_eq!(
            header_fit(DEFAULT_WIDTH, mac),
            HeaderFit {
                word: true,
                count: true,
                picked: true,
                picked_word: true
            }
        );
        let narrow = header_fit(260., mac);
        assert!(narrow.word && narrow.picked && !narrow.picked_word);
        let narrowest = header_fit(MIN_WIDTH, mac);
        assert!(narrowest.count && narrowest.picked && !narrowest.word);
    }

    #[test]
    fn three_window_buttons_at_the_start_give_up_the_word_then_the_count() {
        let three = room(start_room(0., 3), Some((12, "awake")), 0, 32.);
        let needs = 114. + count_room(2) + 32. + 2. * HEADER_BUTTON + S6;
        let word = needs + word_room("awake");
        assert!(header_fit(word.ceil(), three).word);
        assert!(!header_fit(word.ceil() - 1., three).word);
        assert!(header_fit(needs.ceil(), three).count);
        assert!(!header_fit(needs.ceil() - 1., three).count);
    }

    fn edges(top: f32, view: f32, max: f32, spans: &[(f32, f32, bool)]) -> [Edge; 2] {
        let spans = spans.iter().map(|&(a, b, w)| (px(a), px(b), w));
        under_cues(px(top), px(view), px(max), spans)
    }

    fn edge(count: usize, waiting: bool) -> Edge {
        Edge { count, waiting }
    }

    // Rows 36 tall with 2 px between, from 4 px down: ten of them, 386 px
    // of list in a 200 px view, which scrolls 186.
    fn ten(waiting: usize) -> Vec<(f32, f32, bool)> {
        (0..10)
            .map(|i| {
                let top = 4. + 38. * i as f32;
                (top, top + 36., i == waiting)
            })
            .collect()
    }

    // "N more" counts the rows the cue covers too, not only those past the
    // edge, and none at an edge the list is scrolled to.
    #[test]
    fn the_more_cue_counts_every_row_it_hides() {
        let rows = ten(usize::MAX);
        // At the top: rows 0 to 3 show; the fifth, 156 to 192, has its
        // middle under the cue from 168 to 200, so six are hidden below.
        assert_eq!(
            edges(0., 200., 186., &rows),
            [edge(0, false), edge(6, false)]
        );
        // Scrolled to the end, nothing is hidden below.
        assert_eq!(
            edges(186., 200., 186., &rows),
            [edge(6, false), edge(0, false)]
        );
        // A list that fits has no cue.
        assert_eq!(edges(0., 400., 0., &rows), [edge(0, false); 2]);
        // In between: the first two above (the second's middle, 60, is under
        // the cue from 40 to 72), the last five below (the sixth's, 212, is
        // under the one from 208).
        assert_eq!(
            edges(40., 200., 186., &rows),
            [edge(2, false), edge(5, false)]
        );
    }

    // However a scroll leaves the rows, each one either has its middle
    // clear of both cues or is counted by one, never both.
    #[test]
    fn every_row_shows_or_is_counted_once() {
        let rows = ten(usize::MAX);
        for top in 0..=186 {
            let top = top as f32;
            let [above, below] = edges(top, 200., 186., &rows);
            let above_reach = if top <= 1. { 0. } else { CUE };
            let below_reach = if top >= 185. { 0. } else { CUE };
            let shown = rows
                .iter()
                .filter(|&&(from, to, _)| {
                    let middle = (from + to) / 2.;
                    middle >= top + above_reach && middle <= top + 200. - below_reach
                })
                .count();
            assert_eq!(shown + above.count + below.count, rows.len(), "at {top}");
        }
    }

    #[test]
    fn the_more_cue_says_when_a_hidden_row_waits() {
        assert_eq!(edges(0., 200., 186., &ten(8))[1], edge(6, true));
        assert_eq!(edges(0., 200., 186., &ten(2))[1], edge(6, false));
        assert_eq!(edges(186., 200., 186., &ten(0))[0], edge(6, true));
    }
}
