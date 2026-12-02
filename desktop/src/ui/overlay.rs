use std::ops::Range;

use gpui_kit::assets::IconNamed;
use gpui_kit::component::IconName;
use gpui_kit::component::input::InputState;
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::controls::{
    Named, bare_input, divider, empty_line, empty_title, empty_well, ghost_sm, icon, keycap,
    modal_surface, palette_surface,
};
use super::marks;
use super::style::px;
use super::style::{
    H_FOOTER, H_SEARCH, H_SHEET, ICON, ICON_LG, ICON_SM, INSET_X, ISLAND_GAP, S6, S8, S10, S16,
    S24, SHEET_VIEWPORT, TOP_PALETTE, TOP_SHEET, Type, TypeExt, W_CONFIRM, W_DIALOG, W_PALETTE,
    W_SHEET,
};
use super::theme::{self, Tokens};
use super::workspace::{Overlay, SidebarMode, Workspace};
use crate::actions::{
    CONFIRM, INBOX, LIBRARY, NEW_TAB, OVERLAY, PICK_UP, PICKER, RACE, SPACES, TIMELINE,
};

// Every modal keeps this far from the window's sides, and is never narrower
// than MIN_WIDTH unless the window is.
pub(super) const MARGIN: f32 = 64.;
const MIN_WIDTH: f32 = 400.;
// Room left under a modal that grows to fill the window.
const BOTTOM: f32 = 32.;
// In a short window (a laptop at a big interface size) a modal moves up,
// never past TOP_MIN, to keep this much room for itself, so the new tab
// dialog's buttons stay in the window.
const ROOM: f32 = 540.;
const TOP_MIN: f32 = S16;

// The palettes (the session picker and the quick switcher) share one
// anatomy: a search row, a padded list, a footer that teaches the keys.
// The list pads its rows so their corners nest in the palette's.
pub(super) const LIST_PAD: f32 = S6;
// Where a row's mark sits in from the palette's edge, and the footer's text.
pub(super) const ROW_X: f32 = LIST_PAD + INSET_X;
// A row's mark (provider or status), and the gap after it to the title.
pub(super) const MARK: f32 = ICON;
pub(super) const MARK_GAP: f32 = S10;
// The search icon sits 16 px in. With the same gap after it as after a
// row's mark, the query starts where the titles under it do: 16 + 18 + 10
// = 6 + 12 + 16 + 10.
pub(super) const SEARCH_X: f32 = S16;
const SEARCH_ICON: f32 = ICON_LG;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    NewTab,
    Picker,
    Switcher,
    Confirm,
    Help,
    Menu,
    Settings,
    Agent,
    Env,
    SetName,
    Watch,
    Prompt,
    Usage,
    Inbox,
    Library,
    PickUp,
    Who,
    Timeline,
    Spaces,
    Race,
    Accounts,
}

// Where and how wide each modal sits; tops are fractions of the window
// height. The settings sheet alone has a height of its own.
struct Frame {
    width: f32,
    top: f32,
    sheet: bool,
    // A page that takes the whole window, as a desktop's own settings do,
    // instead of a sheet over the panes with them showing round it.
    page: bool,
}

impl Kind {
    fn of(overlay: &Overlay) -> Kind {
        match overlay {
            Overlay::NewTab(_) => Kind::NewTab,
            Overlay::Picker(_) => Kind::Picker,
            Overlay::Switcher(_) => Kind::Switcher,
            Overlay::Confirm(_) => Kind::Confirm,
            Overlay::Help => Kind::Help,
            Overlay::Menu(_) => Kind::Menu,
            Overlay::Settings(_) => Kind::Settings,
            Overlay::Agent(_) => Kind::Agent,
            Overlay::Env(_) => Kind::Env,
            Overlay::SetName(_) => Kind::SetName,
            Overlay::Watch(_) => Kind::Watch,
            Overlay::Prompt(_) => Kind::Prompt,
            Overlay::Usage => Kind::Usage,
            Overlay::Inbox(_) => Kind::Inbox,
            Overlay::Library(_) => Kind::Library,
            Overlay::PickUp(_) => Kind::PickUp,
            Overlay::Who(_) => Kind::Who,
            Overlay::Timeline(_) => Kind::Timeline,
            Overlay::Spaces(_) => Kind::Spaces,
            Overlay::Race(_) => Kind::Race,
            Overlay::Accounts(_) => Kind::Accounts,
        }
    }

    // What a screen reader calls the dialog, as its title says.
    fn name(self) -> &'static str {
        match self {
            Kind::NewTab => "New Tab",
            Kind::Picker => "Open a Session",
            Kind::Switcher => "Switch Tab",
            Kind::Confirm => "Question",
            Kind::Help => "All Keys",
            Kind::Menu => "Menu",
            Kind::Settings => "Settings",
            Kind::Agent => "Add Your Own Agent",
            Kind::Env => "Environment",
            Kind::SetName => "Save Tabs as a Set",
            Kind::Watch => "Watch for Text",
            Kind::Prompt => "Saved Prompt",
            Kind::Usage => "Usage",
            Kind::Inbox => "Inbox",
            Kind::Library => "Library",
            Kind::PickUp => "Pick Up Where You Left Off",
            Kind::Who => "Who Wrote This?",
            Kind::Timeline => "Timeline",
            Kind::Spaces => "Workspaces",
            Kind::Race => "Race",
            Kind::Accounts => "Accounts",
        }
    }

    // The palettes and the library, which list what the sidebar lists:
    // beside a docked sidebar they sit over the panes, as the panes' own
    // things do, and leave every row of the sidebar readable.
    fn over_panes(self) -> bool {
        matches!(
            self,
            Kind::Picker | Kind::Switcher | Kind::Inbox | Kind::Library
        )
    }

    // The menu and the usage popover: no scrim, no dialog frame, and the
    // keys stay with the popover's own focus.
    fn popover(self) -> bool {
        matches!(self, Kind::Menu | Kind::Usage)
    }

    fn frame(self) -> Frame {
        let (width, top) = match self {
            Kind::Picker | Kind::Switcher | Kind::Inbox => (W_PALETTE, TOP_PALETTE),
            Kind::Spaces | Kind::Accounts => (W_DIALOG, TOP_PALETTE),
            Kind::NewTab => (W_DIALOG, 0.18),
            Kind::Confirm => (W_CONFIRM, 0.22),
            Kind::Agent | Kind::Env | Kind::SetName | Kind::Watch | Kind::Prompt => {
                (W_DIALOG, 0.18)
            }
            Kind::Help | Kind::Library | Kind::Who | Kind::Timeline | Kind::Race => {
                (W_SHEET, TOP_SHEET)
            }
            Kind::Settings => (W_SHEET, 0.),
            // The menus that open over a sheet's place start where it does.
            Kind::Menu | Kind::Usage => (W_SHEET, TOP_SHEET),
            Kind::PickUp => (W_DIALOG, 0.18),
        };
        Frame {
            width,
            top,
            sheet: matches!(self, Kind::Library | Kind::Who | Kind::Timeline),
            page: self == Kind::Settings,
        }
    }
}

// A modal's width in this window: its own, kept MARGIN from the sides.
pub(super) fn modal_width(width: f32, window: &Window) -> Pixels {
    let room = window.viewport_size().width - px(MARGIN);
    px(width).min(room).max(px(MIN_WIDTH).min(room))
}

// Where a modal whose frame starts `share` of the way down sits in a window
// `height` tall.
fn top_in(share: f32, height: Pixels) -> Pixels {
    (height * share)
        .min(height - px(BOTTOM + ROOM))
        .max(px(TOP_MIN))
}

// How tall a sheet that fills its frame is in this window: H_SHEET at most,
// less in a short window, and never past the room under its top.
pub(super) fn sheet_height(viewport: Size<Pixels>) -> Pixels {
    let room = viewport.height - top_in(TOP_SHEET, viewport.height) - px(BOTTOM);
    px(H_SHEET).min(viewport.height * SHEET_VIEWPORT).min(room)
}

// Where an overlay that sits over the panes is centered, from the
// window's left, and how wide it may be: the island's middle and its width
// less S24, so S12 of pane shows each side. None when that leaves less than
// the overlay's own width or W_PALETTE, whichever is less, where it centers
// on the window as every other overlay does.
fn pane_room(island: Option<(Pixels, Pixels)>, width: f32) -> Option<(Pixels, Pixels)> {
    let (left, wide) = island?;
    let room = wide - px(S24);
    (room >= px(width.min(W_PALETTE))).then_some((left + wide / 2., room))
}

impl Workspace {
    // The panes' island beside a docked sidebar: where it starts from the
    // window's left and how wide it is. None with no sidebar docked, where
    // the island is the window less its gaps.
    fn island(&self, window: &Window) -> Option<(Pixels, Pixels)> {
        let mode = self.sidebar_mode(window);
        (mode == SidebarMode::Docked).then(|| {
            let margin = crate::platform::window::margins(window);
            let left = margin.left + px(self.sidebar.width + ISLAND_GAP);
            (left, self.area_width(mode, window))
        })
    }

    // How wide `kind` is drawn: its own width in the window, and no wider
    // than the panes' island when it sits over them.
    fn overlay_width(&self, kind: Kind, window: &Window) -> Pixels {
        let width = modal_width(kind.frame().width, window);
        match kind.over_panes() {
            true => pane_room(self.island(window), kind.frame().width)
                .map_or(width, |(_, room)| width.min(room)),
            false => width,
        }
    }

    // The palettes and the library size their columns from these before
    // layout.
    pub(super) fn picker_width(&self, window: &Window) -> Pixels {
        self.overlay_width(Kind::Picker, window)
    }

    pub(super) fn switcher_width(&self, window: &Window) -> Pixels {
        self.overlay_width(Kind::Switcher, window)
    }

    pub(super) fn library_width(&self, window: &Window) -> Pixels {
        self.overlay_width(Kind::Library, window)
    }
}

impl Workspace {
    // The open overlay closes, in one frame with its scrim, as a desktop's
    // own do. Dialogs and sheets open that way too; menus, popovers and
    // palettes come in on a short fade (Fx::pop).
    pub(super) fn dismiss(&mut self) {
        self.overlay = None;
    }

    // What a modal's surface tracks: overlay_focus for those that have the
    // keys themselves, modal_focus for those whose input has them, so tab
    // can tell either way what is inside (keyboard.rs). "Who wrote this?"
    // showing a file's lines, or the commits by session, has no field to
    // type in.
    fn modal_root(&self, kind: Kind) -> FocusHandle {
        let own = matches!(
            kind,
            Kind::Confirm
                | Kind::Help
                | Kind::Settings
                | Kind::Inbox
                | Kind::PickUp
                | Kind::Timeline
                | Kind::Spaces
                | Kind::Race
        ) || matches!(&self.overlay, Some(Overlay::Who(view))
            if view.look.is_some() || view.commits.is_some());
        if own {
            self.overlay_focus.clone()
        } else {
            self.modal_focus.clone()
        }
    }

    // What holds everything tab may go to while an overlay is open: the
    // modal's surface, or a popover's own focus, which it tracks itself.
    pub(super) fn overlay_root(&self) -> Option<FocusHandle> {
        let kind = Kind::of(self.overlay.as_ref()?);
        Some(match kind.popover() {
            true => self.overlay_focus.clone(),
            false => self.modal_root(kind),
        })
    }

    // The overlay a palette's list lays out rows for.
    pub(super) fn listed_overlay(&self) -> Option<&Overlay> {
        self.overlay.as_ref()
    }

    pub(super) fn render_overlay(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> Option<AnyElement> {
        // A menu, popover or palette that just opened comes in.
        let which = self.overlay.as_ref().and_then(entrance);
        if self.fx.pop(which, self.calm(cx)) {
            window.request_animation_frame();
        }
        let open = self.overlay.as_ref()?;
        let kind = Kind::of(open);
        let content = match kind {
            // Popovers: no scrim, no dialog frame.
            Kind::Usage => return Some(self.render_usage(window, cx)),
            Kind::Menu => return Some(self.render_menu(window, cx)),
            _ => self.overlay_content(kind, window, cx),
        };
        Some(self.modal(kind, content, window, cx))
    }

    // `el`, a menu, popover or palette, as far into its entrance as it is:
    // faded, and drawn short of its place on the side it comes from, `from`
    // -1 above it (it hangs down from its anchor) or 1 below (it stands on
    // it). Relative, so nothing around it moves.
    pub(super) fn popped_in<E: Styled>(&self, el: E, from: f32) -> E {
        let pop = &self.fx.popover;
        el.relative()
            .top(px(from * pop.offset()))
            .opacity(pop.opacity())
    }

    fn overlay_content(
        &mut self,
        kind: Kind,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> AnyElement {
        match kind {
            Kind::NewTab => self.render_new_tab(window, cx),
            Kind::Picker => self.render_picker(cx),
            Kind::Switcher => self.render_switcher(cx),
            Kind::Confirm => self.render_confirm(window, cx),
            Kind::Help => self.render_help(window, cx),
            Kind::Settings => self.render_settings(window, cx),
            Kind::Agent => self.render_agent_form(window, cx),
            Kind::Env => self.render_env_form(window, cx),
            Kind::SetName => self.render_set_form(window, cx),
            Kind::Watch => self.render_watch_form(window, cx),
            Kind::Prompt => self.render_prompt_form(window, cx),
            Kind::Inbox => self.render_inbox(cx),
            Kind::Library => self.render_library(window, cx),
            Kind::PickUp => self.render_pick_up(cx),
            Kind::Who => self.render_who(window, cx),
            Kind::Timeline => self.render_timeline(window, cx),
            Kind::Spaces => self.render_spaces(cx),
            Kind::Race => self.render_race(window, cx),
            Kind::Accounts => self.render_accounts(cx),
            Kind::Menu | Kind::Usage => Empty.into_any_element(),
        }
    }

    // The scrim and the surface on it.
    fn modal(
        &self,
        kind: Kind,
        content: AnyElement,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> AnyElement {
        let t = theme::tokens(cx).clone();
        let frame = kind.frame();
        let size = window.viewport_size();
        let context = match kind {
            Kind::Confirm => format!("{OVERLAY} {CONFIRM}"),
            Kind::NewTab => format!("{OVERLAY} {NEW_TAB}"),
            Kind::Inbox => format!("{OVERLAY} {INBOX}"),
            Kind::Library => format!("{OVERLAY} {LIBRARY}"),
            Kind::Picker => format!("{OVERLAY} {PICKER}"),
            Kind::PickUp => format!("{OVERLAY} {PICK_UP}"),
            Kind::Timeline => format!("{OVERLAY} {TIMELINE}"),
            Kind::Spaces => format!("{OVERLAY} {SPACES}"),
            Kind::Race => format!("{OVERLAY} {RACE}"),
            _ => OVERLAY.to_string(),
        };
        let top = top_in(frame.top, size.height);
        let room = size.height - top - px(BOTTOM);
        let root = self.modal_root(kind);
        // A dialog to a screen reader, named by its title; a question it
        // has to answer is an alert.
        // Its body is read after the name, as gpui makes no node of plain
        // text.
        let (role, name, body) = match self.overlay.as_ref() {
            Some(Overlay::Confirm(dialog)) => (
                Role::AlertDialog,
                dialog.title(&self.kennel),
                Some(dialog.description(&self.kennel)),
            ),
            _ => (Role::Dialog, kind.name().to_string(), None),
        };
        // The page: the whole window on the sidebar's plane, nothing of the
        // panes showing round or under it.
        if frame.page {
            return div()
                .id("scrim")
                .absolute()
                .inset_0()
                .flex()
                .bg(t.bg_chrome)
                .occlude()
                .child(
                    div()
                        .id("dialog")
                        .role(role)
                        .aria_label(name)
                        .when_some(body, |el, body| el.aria_description(body))
                        .key_context(context.as_str())
                        .track_focus(&root)
                        .tab_group()
                        .size_full()
                        .flex()
                        .child(content),
                )
                .into_any_element();
        }
        let surface = match kind {
            Kind::Picker | Kind::Switcher | Kind::Inbox => palette_surface(&t),
            _ => modal_surface(&t),
        };
        let dialog = surface
            .id("dialog")
            .role(role)
            .aria_label(name)
            .when_some(body, |el, body| el.aria_description(body))
            // Its stops together, in the order they are drawn, which is
            // reading order (keyboard.rs, tab_within).
            .key_context(context.as_str())
            .track_focus(&root)
            .tab_group()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .flex_none()
            .w(self.overlay_width(kind, window))
            .max_h(room)
            .when(frame.sheet, |el| el.h(sheet_height(size)))
            .child(content);
        // A palette comes down into place as its scrim fades up with it.
        let palette = matches!(kind, Kind::Picker | Kind::Switcher | Kind::Inbox);
        let dialog = match palette {
            true => self.popped_in(dialog, -1.),
            false => dialog,
        };
        let scrim = match palette {
            true => t.bg_scrim.opacity(t.bg_scrim.a * self.fx.popover.opacity()),
            false => t.bg_scrim,
        };
        // Over the panes: the scrim still covers the window, and the
        // surface is centered on the island instead of on it.
        let middle = kind
            .over_panes()
            .then(|| pane_room(self.island(window), frame.width))
            .flatten()
            .map(|(middle, _)| middle);
        let shift = middle.map(|middle| middle * 2. - size.width);
        div()
            .id("scrim")
            .absolute()
            .inset_0()
            .flex()
            .flex_col()
            .items_center()
            .pt(top)
            .when_some(shift, |el, shift| match shift > Pixels::ZERO {
                true => el.pl(shift),
                false => el.pr(-shift),
            })
            .bg(scrim)
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| this.close_overlay(window, cx)),
            )
            .child(dialog)
            .into_any_element()
    }
}

// Which floating surface `open` is, for its entrance (Fx::pop): None for
// the dialogs and sheets, which don't move. A menu opened somewhere else is
// another one, and comes in again.
fn entrance(open: &Overlay) -> Option<u64> {
    Some(match open {
        Overlay::Menu(menu) => menu.entrance(),
        Overlay::Usage => 1,
        Overlay::Picker(_) => 2,
        Overlay::Switcher(_) => 3,
        Overlay::Inbox(_) => 4,
        _ => return None,
    })
}

// The palette's top: a search icon, the query in Type::Search, and whatever
// the palette shows on the right (a spinner, the search's scope).
pub(super) fn search_row(
    query: &Entity<InputState>,
    label: &str,
    right: impl IntoIterator<Item = AnyElement>,
    t: &Tokens,
) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(MARK_GAP))
        .h(px(H_SEARCH))
        .pl(px(SEARCH_X))
        .pr(px(ROW_X))
        .child(icon(IconName::Search.path(), SEARCH_ICON, t.text_muted))
        .child(div().flex_1().min_w_0().child({
            let (_, line, _) = Type::Search.metrics();
            bare_input(query, label, Type::Search, line)
        }))
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(S8))
                .children(right),
        )
}

// The list under the search row, `height` tall without its padding, named
// `name` for screen readers.
pub(super) fn palette_list(
    list: UniformList,
    scroll: &UniformListScrollHandle,
    height: f32,
    name: &'static str,
    t: &Tokens,
) -> Div {
    div().flex_none().child(divider(false, t)).child(
        div()
            .id("palette-list")
            .list_box(name)
            .relative()
            .p(px(LIST_PAD))
            .child(super::scroll::elastic(
                "palette-band",
                scroll,
                list.track_scroll(scroll).h(px(height)),
            ))
            .vertical_scrollbar(scroll),
    )
}

// What the list says when it has nothing to list, in place of it, in a
// space of a fixed height that every palette's fits with 24 px above and
// below, its line wrapped to three lines at most (see
// every_empty_state_fits_a_palette): room enough that an empty palette
// reads as calm, not as a list that is still coming.
const EMPTY_HEIGHT: f32 = 280.;
const EMPTY_PAD: f32 = 24.;

pub(super) fn palette_empty(content: impl IntoElement, t: &Tokens) -> Div {
    div().flex_none().child(divider(false, t)).child(
        div()
            .flex()
            .items_center()
            .justify_center()
            .h(px(EMPTY_HEIGHT))
            .px(px(ROW_X))
            .py(px(EMPTY_PAD))
            .child(content),
    )
}

// What a palette or a sheet says while it reads what it will list: the
// empty state's anatomy (controls::empty_state), with a spinner centered
// in the icon's place, so when the read turns out to have found nothing
// its title and line land where these were.
pub(super) fn loading_state(
    title: impl Into<SharedString>,
    line: Option<&'static str>,
    t: &Tokens,
) -> Div {
    div()
        .flex()
        .flex_col()
        .items_center()
        .text_center()
        .child(empty_well(t).child(marks::spinner(t.text_muted).size(px(ICON_LG))))
        .child(empty_title(title, t))
        .children(line.map(|line| empty_line(line, t)))
}

// One quiet line of work under way, "Searching 120 sessions…", with its
// spinner before it once `spins`. The spinner's place is kept, and one as
// wide after the words, so the words stay centered and don't move when
// the spinner shows after BUSY_DELAY.
pub(super) fn busy_line(text: impl Into<SharedString>, spins: bool, t: &Tokens) -> Div {
    let text: SharedString = text.into();
    let slot = || {
        div()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(ICON_SM))
    };
    div()
        .flex()
        .items_center()
        .gap(px(S8))
        .typ(Type::Small)
        .text_color(t.text_muted)
        .child(slot().when(spins, |el| el.child(marks::spinner(t.text_muted))))
        .child(div().min_w_0().child(text))
        .child(slot())
}

// The palette's foot: how many rows there are on the left, in the caption
// type so it stays under the rows, and on the right
// the few actions that have no other place (each a quiet_action, its key in
// its tooltip). The keys that work on the rows are on the key sheet and in
// the rows' menus, not spelled out here.
pub(super) fn palette_footer(
    count: impl Into<SharedString>,
    actions: impl IntoIterator<Item = AnyElement>,
    t: &Tokens,
) -> Div {
    let count: SharedString = count.into();
    let tally = div()
        .flex()
        .items_baseline()
        .whitespace_nowrap()
        .typ(Type::Caption)
        .text_color(t.text_muted)
        .children(digit_runs(&count).into_iter().map(|(run, digits)| {
            div()
                .flex_none()
                .when(digits, |el| el.tabular_nums())
                .child(run)
        }));
    palette_footer_with(tally, actions, t)
}

// The same with a tally made of parts, like the inbox's.
pub(super) fn palette_footer_with(
    tally: Div,
    actions: impl IntoIterator<Item = AnyElement>,
    t: &Tokens,
) -> Div {
    div().flex_none().child(divider(false, t)).child(
        div()
            .flex()
            .items_center()
            .gap(px(S8))
            .h(px(H_FOOTER))
            .px(px(ROW_X))
            .child(tally.flex_1().min_w_0().overflow_hidden())
            .children(actions),
    )
}

// A hint in a palette's foot: a key as a keycap and what it does, a quiet
// button that does it too for the mouse. `combo` None (a key keys.json took
// away) leaves the words alone.
pub(super) fn footer_hint(
    id: &'static str,
    combo: Option<String>,
    label: &'static str,
    t: &Tokens,
) -> Stateful<Div> {
    ghost_sm(id, Role::Button, label, t)
        .text_color(t.text_muted)
        .children(combo.map(|combo| keycap(&combo, t)))
        .child(label)
}

// "12 sessions" as ("12", true), (" sessions", false): counts set their
// digits one width each, so they hold still as they change.
fn digit_runs(text: &str) -> Vec<(String, bool)> {
    let mut runs: Vec<(String, bool)> = Vec::new();
    for c in text.chars() {
        let digit = c.is_ascii_digit();
        match runs.last_mut() {
            Some((run, d)) if *d == digit => run.push(c),
            _ => runs.push((c.to_string(), digit)),
        }
    }
    runs
}

// `text` with the parts in `marks` set in 600: what the query matched, so
// the eye finds why a row is there. Whole words read in the same color;
// single letters scattered by a fuzzy match need `color` to show at all.
pub(super) fn emphasized(
    text: String,
    marks: Vec<Range<usize>>,
    color: Option<Hsla>,
) -> StyledText {
    let bold = HighlightStyle {
        color,
        font_weight: Some(FontWeight::SEMIBOLD),
        ..Default::default()
    };
    StyledText::new(text).with_highlights(marks.into_iter().map(|m| (m, bold)))
}

// Where each of `words` turns up in `text`, ignoring case, as byte ranges
// in order with overlaps joined.
pub(super) fn word_marks(text: &str, words: &[String]) -> Vec<Range<usize>> {
    let mut marks: Vec<Range<usize>> = Vec::new();
    for word in words.iter().filter(|w| !w.is_empty()) {
        for (at, _) in text.char_indices() {
            if let Some(len) = starts_with_word(&text[at..], word) {
                marks.push(at..at + len);
            }
        }
    }
    join(marks)
}

// The byte length of `word` at the start of `text`, compared without case.
fn starts_with_word(text: &str, word: &str) -> Option<usize> {
    let mut len = 0;
    let mut chars = text.chars();
    for w in word.chars() {
        let c = chars.next()?;
        if !c.to_lowercase().eq(w.to_lowercase()) {
            return None;
        }
        len += c.len_utf8();
    }
    Some(len)
}

// Sorted, with touching and overlapping ranges merged.
pub(super) fn join(mut marks: Vec<Range<usize>>) -> Vec<Range<usize>> {
    marks.sort_by_key(|m| m.start);
    let mut out: Vec<Range<usize>> = Vec::new();
    for m in marks {
        match out.last_mut() {
            Some(last) if m.start <= last.end => last.end = last.end.max(m.end),
            _ => out.push(m),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::super::style::{EMPTY_WELL, H_KEYCAP, S6, S12, S16, Type, W_EMPTY_LINE};
    use super::super::style::{H_SHEET, TOP_SHEET, W_SHEET, px};
    use super::{
        BOTTOM, EMPTY_HEIGHT, EMPTY_PAD, Kind, digit_runs, join, sheet_height, top_in, word_marks,
    };
    use gpui_kit::size;

    #[test]
    fn every_sheet_starts_at_the_same_top_and_fills_the_same_height() {
        for kind in [
            Kind::Help,
            Kind::Library,
            Kind::Who,
            Kind::Timeline,
            Kind::Race,
        ] {
            let frame = kind.frame();
            assert_eq!(frame.width, W_SHEET);
            assert_eq!(frame.top, TOP_SHEET);
        }
        for kind in [Kind::Library, Kind::Who, Kind::Timeline] {
            assert!(kind.frame().sheet);
        }
        // Settings is a page of the window, never a sheet over the panes.
        assert!(Kind::Settings.frame().page);
        assert!(!Kind::Settings.frame().sheet);
        // Tall, the sheet is H_SHEET; short, it shrinks and stays in the
        // room under its top.
        assert_eq!(sheet_height(size(px(1600.), px(1100.))), px(H_SHEET));
        for tall in [300., 400., 600., 700., 800.] {
            let height = sheet_height(size(px(1200.), px(tall)));
            assert!(height < px(H_SHEET), "{tall}");
            assert!(
                height <= px(tall) - top_in(TOP_SHEET, px(tall)) - px(BOTTOM),
                "{tall}"
            );
        }
    }

    // Beside a docked sidebar the palettes and the library are centered on
    // the panes and kept S12 inside them; with too little room, or no
    // sidebar docked, they center on the window.
    #[test]
    fn the_palettes_and_the_library_center_on_the_panes() {
        use super::super::style::{S24, W_PALETTE};
        use super::pane_room;
        for kind in [Kind::Picker, Kind::Switcher, Kind::Inbox, Kind::Library] {
            assert!(kind.over_panes(), "{}", kind.name());
        }
        for kind in [Kind::NewTab, Kind::Confirm, Kind::Help, Kind::Settings] {
            assert!(!kind.over_panes(), "{}", kind.name());
        }
        // A 1280 px window with a 236 px sidebar: the island starts at 242.
        let island = Some((px(242.), px(1032.)));
        let (middle, room) = pane_room(island, W_SHEET).unwrap();
        assert_eq!(middle, px(242. + 1032. / 2.));
        assert_eq!(room, px(1032. - S24));
        // Too narrow for a palette: the window's middle instead.
        let narrow = Some((px(242.), px(W_PALETTE + S24 - 1.)));
        assert!(pane_room(narrow, W_PALETTE).is_none());
        assert!(pane_room(None, W_PALETTE).is_none());
    }

    #[test]
    fn only_the_menu_and_the_usage_popover_go_without_a_scrim() {
        let modals = [
            Kind::Picker,
            Kind::Switcher,
            Kind::Help,
            Kind::Inbox,
            Kind::Library,
            Kind::Who,
            Kind::Timeline,
            Kind::NewTab,
            Kind::Confirm,
            Kind::Settings,
            Kind::Agent,
            Kind::Env,
            Kind::SetName,
            Kind::Watch,
            Kind::Prompt,
            Kind::PickUp,
        ];
        assert!(!modals.iter().any(|k| k.popover()));
        assert!([Kind::Menu, Kind::Usage].iter().all(|k| k.popover()));
    }

    // A palette's empty state is controls::empty_state's icon (or
    // loading_state's spinner in a box as big), Heading title
    // and Prose line (wrapped at W_EMPTY_LINE), and in the switcher with no
    // tabs a row with a keycap 12 px below. Every one has to fit the fixed
    // space with 12 px above and below. Lines are wrapped here at a generous
    // 0.55 em a character, wider than the system sans' lowercase runs, so a
    // line that grows into a third line fails here before it overflows.
    #[test]
    fn every_empty_state_fits_a_palette() {
        use super::super::controls::quoted;
        use super::super::picker::{
            LOOKING, LOOKING_LINE, NO_SESSIONS, no_sessions_line, searched,
        };
        use super::super::{inbox, switcher};
        use kennel::search::End;

        let (size, line, _) = Type::Reading.metrics();
        let per_line = (W_EMPTY_LINE / (size * 0.55)).floor() as usize;
        let wrapped = |text: &str, per_line: usize| {
            let mut count = 1;
            let mut used = 0;
            for word in text.split(' ') {
                let need = if used == 0 {
                    word.chars().count()
                } else {
                    used + 1 + word.chars().count()
                };
                if need > per_line && used > 0 {
                    count += 1;
                    used = word.chars().count();
                } else {
                    used = need;
                }
            }
            count
        };
        let lines = |text: &str| wrapped(text, per_line);
        // A title that quotes what you typed has the longest query it can:
        // a pasted word with no spaces, cut to QUOTED_COLUMNS.
        let (heading, heading_line, _) = Type::Title.metrics();
        let title_per_line = (W_EMPTY_LINE / (heading * 0.55)).floor() as usize;
        let long = quoted(&"x".repeat(200));
        let height = |title: &str, text: &str, hint: bool| {
            let hint = if hint { S12 + H_KEYCAP } else { 0. };
            let title = wrapped(title, title_per_line) as f32 * heading_line;
            EMPTY_WELL + S16 + title + S6 + lines(text) as f32 * line + hint
        };
        let states = [
            (
                "No tabs yet".into(),
                switcher::NO_TABS_LINE.to_string(),
                true,
            ),
            (
                format!("Nothing matches {long}"),
                "Names, folders and paths are searched".into(),
                false,
            ),
            ("Nothing yet".into(), inbox::empty_line(), false),
            (NO_SESSIONS.into(), no_sessions_line(), false),
            // loading_state stands as tall as an empty state.
            (LOOKING.into(), LOOKING_LINE.into(), false),
            (
                format!("Nothing said or printed matches {long}"),
                searched(End::Newest(100_000)),
                false,
            ),
            (
                format!("Nothing said or printed matches {long}"),
                searched(End::All),
                false,
            ),
            (
                "Search inside every session".into(),
                "Type a word from the conversation".into(),
                false,
            ),
            (
                format!("No title or folder has {long}"),
                super::super::picker::titles_line(),
                false,
            ),
            (
                format!("No session matches {long}"),
                "file: reads the sessions that worked in or around its folder".into(),
                false,
            ),
        ];
        for (title, text, hint) in states {
            let tallest = height(&title, &text, hint);
            assert!(
                tallest + 2. * EMPTY_PAD <= EMPTY_HEIGHT,
                "{tallest}: {text}"
            );
        }
    }

    #[test]
    fn counts_split_into_digits_and_words() {
        assert_eq!(
            digit_runs("2 closed · 10 sessions"),
            [
                ("2".to_string(), true),
                (" closed · ".into(), false),
                ("10".into(), true),
                (" sessions".into(), false),
            ]
        );
        assert_eq!(digit_runs("8+ sessions")[0], ("8".to_string(), true));
        assert!(digit_runs("").is_empty());
    }

    #[test]
    fn words_are_found_anywhere_without_case() {
        let words = vec!["the".to_string(), "COOK".to_string()];
        assert_eq!(
            word_marks("fix the cookie, then the Cookbook", &words),
            [4..7, 8..12, 16..19, 21..24, 25..29]
        );
        assert!(word_marks("nothing here", &["zzz".into()]).is_empty());
        assert!(word_marks("anything", &[String::new()]).is_empty());
    }

    #[test]
    fn marks_stay_on_char_boundaries() {
        // é is two bytes; the match after it starts on a boundary.
        assert_eq!(word_marks("café api", &["api".into()]), vec![6..9]);
        assert_eq!(word_marks("CAFÉ", &["é".into()]), vec![3..5]);
    }

    #[test]
    fn overlaps_join() {
        assert_eq!(join(vec![5..8, 0..2, 1..3, 8..9]), [0..3, 5..9]);
    }
}
