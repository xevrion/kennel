use std::ops::Range;

use gpui_kit::assets::IconNamed;
use gpui_kit::component::IconName;
use gpui_kit::component::input::InputState;
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::controls::{Named, bare_input, divider, icon, modal_surface};
use super::fx::Presence;
use super::style::px;
use super::style::{
    H_FOOTER, H_SEARCH, H_SHEET, INSET_X, QUICK, QUICK_FROM, RISE_DIALOG, S6, S8, S10, S16,
    SHEET_VIEWPORT, TOP_PALETTE, TOP_SHEET, Type, TypeExt, W_CONFIRM, W_DIALOG, W_PALETTE, W_SHEET,
};
use super::theme::{self, Tokens};
use super::workspace::{Overlay, Workspace};
use crate::actions::{
    CONFIRM, INBOX, LIBRARY, NEW_TAB, OVERLAY, PICK_UP, PICKER, RACE, SPACES, TIMELINE,
};

// Every modal keeps this far from the window's sides, and is never narrower
// than MIN_WIDTH unless the window is.
const MARGIN: f32 = 64.;
const MIN_WIDTH: f32 = 400.;
// Room left under a modal that grows to fill the window.
const BOTTOM: f32 = 32.;
// In a short window (a laptop at a big interface size) a modal moves up,
// never past TOP_MIN, to keep this much room for itself, so the new tab
// dialog's buttons stay in the window.
const ROOM: f32 = 480.;
const TOP_MIN: f32 = S16;

// The palettes (the session picker and the quick switcher) share one
// anatomy: a search row, a padded list, a footer that teaches the keys.
// The list pads its rows so their corners nest in the palette's.
pub(super) const LIST_PAD: f32 = S6;
// Where a row's mark sits in from the palette's edge, and the footer's text.
pub(super) const ROW_X: f32 = LIST_PAD + INSET_X;
// A row's mark (provider or status), and the gap after it to the title.
pub(super) const MARK: f32 = 14.;
pub(super) const MARK_GAP: f32 = S10;
// The search icon sits 16 px in. With the same gap after it as after a
// row's mark, the query starts where the titles under it do: 16 + 16 + 10
// = 6 + 12 + 14 + 10.
pub(super) const SEARCH_X: f32 = S16;
const SEARCH_ICON: f32 = 16.;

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

// How an overlay comes and goes.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Pace {
    // Opened by a key, a hundred times a day: mostly there in the frame the
    // key lands and fully there a moment later, with the scrim. They fade
    // in place and leave as quickly as dialogs do.
    Quick,
    // Dialogs fade in while rising into place and fade out where they are,
    // the scrim with them.
    Dialog,
    // The menu and the usage popover draw their own way in and out.
    Popover,
}

// Where and how wide each modal sits; tops are fractions of the window
// height. The settings sheet alone has a height of its own.
struct Frame {
    width: f32,
    top: f32,
    sheet: bool,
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
            Kind::NewTab => "New tab",
            Kind::Picker => "Open a session",
            Kind::Switcher => "Switch tab",
            Kind::Confirm => "Question",
            Kind::Help => "All keys",
            Kind::Menu => "Menu",
            Kind::Settings => "Settings",
            Kind::Agent => "Add an agent",
            Kind::Env => "Environment",
            Kind::SetName => "Save as a set",
            Kind::Watch => "Watch for text",
            Kind::Prompt => "Saved prompt",
            Kind::Usage => "Usage",
            Kind::Inbox => "Inbox",
            Kind::Library => "Library",
            Kind::PickUp => "Pick up where you left off",
            Kind::Who => "Who wrote this?",
            Kind::Timeline => "Timeline",
            Kind::Spaces => "Workspaces",
            Kind::Race => "Race",
            Kind::Accounts => "Accounts",
        }
    }

    fn pace(self) -> Pace {
        match self {
            Kind::Picker
            | Kind::Switcher
            | Kind::Help
            | Kind::Inbox
            | Kind::Library
            | Kind::Who
            | Kind::Timeline
            | Kind::Spaces
            | Kind::Race
            | Kind::Accounts => Pace::Quick,
            Kind::NewTab
            | Kind::Confirm
            | Kind::Settings
            | Kind::Agent
            | Kind::Env
            | Kind::SetName
            | Kind::Watch
            | Kind::Prompt
            | Kind::PickUp => Pace::Dialog,
            Kind::Menu | Kind::Usage => Pace::Popover,
        }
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
            Kind::Help
            | Kind::Settings
            | Kind::Library
            | Kind::Who
            | Kind::Timeline
            | Kind::Race => (W_SHEET, TOP_SHEET),
            // The menus that open over a sheet's place start where it does.
            Kind::Menu | Kind::Usage => (W_SHEET, TOP_SHEET),
            Kind::PickUp => (W_DIALOG, 0.18),
        };
        Frame {
            width,
            top,
            sheet: matches!(self, Kind::Settings | Kind::Library | Kind::Who),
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

// The palettes size their columns from this before layout.
pub(super) fn picker_width(window: &Window) -> Pixels {
    modal_width(Kind::Picker.frame().width, window)
}

pub(super) fn switcher_width(window: &Window) -> Pixels {
    modal_width(Kind::Switcher.frame().width, window)
}

impl Workspace {
    // `next` is about to open in place of what is open now. Over a scrim
    // already up nothing moves; a dialog on its own rises in, and a palette
    // fades in where it is; the one still fading out goes at once, though a
    // palette opened again over its own fade carries on from how visible
    // that fade had left it.
    pub(super) fn present(&mut self, next: &Overlay, cx: &App) {
        let calm = self.calm(cx);
        let over_modal = match &self.overlay {
            Some(open) => Kind::of(open).pace() != Pace::Popover,
            // Taken out by whatever is opening `next`, its scrim still up.
            None => self.fx.overlay.shown() && self.fx.overlay.opacity() > 0.,
        };
        self.leaving = None;
        self.fx.forget_lists();
        let fresh = match Kind::of(next).pace() {
            Pace::Popover => return,
            _ if over_modal => {
                self.fx.overlay.show(true);
                return;
            }
            Pace::Dialog => Presence::new(RISE_DIALOG, 0.),
            Pace::Quick => {
                let from = QUICK_FROM.max(self.fx.overlay.opacity());
                Presence::new(0., 0.).paced(QUICK, from)
            }
        };
        self.fx.overlay = fresh;
        self.fx.overlay.show(calm);
    }

    // The open overlay closes. A dialog or palette stays drawn while it
    // fades, taking no clicks and no keys; a menu or popover fades its own
    // way (render_popover_exit).
    pub(super) fn dismiss(&mut self, cx: &App) {
        let calm = self.calm(cx);
        match self.overlay.take() {
            Some(open) if Kind::of(&open).pace() != Pace::Popover => {
                self.fx.overlay.hide(calm);
                if self.fx.overlay.visible() {
                    self.leaving = Some(open);
                }
            }
            _ => self.fx.overlay.hide(true),
        }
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
        Some(match kind.pace() {
            Pace::Popover => self.overlay_focus.clone(),
            _ => self.modal_root(kind),
        })
    }

    // The overlay a palette's list lays out rows for: the open one, or the
    // one fading out, which render_leaving has put back in `leaving` by the
    // time the list asks.
    pub(super) fn listed_overlay(&self) -> Option<&Overlay> {
        self.overlay.as_ref().or(self.leaving.as_ref())
    }

    // A dialog taken out to act on goes the way esc would take it: back in
    // its place for a moment, then dismissed, so it fades.
    pub(super) fn leave(&mut self, closing: Overlay, cx: &App) {
        self.overlay = Some(closing);
        self.dismiss(cx);
    }

    pub(super) fn render_overlay(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> Option<AnyElement> {
        let Some(open) = self.overlay.as_ref() else {
            return self.render_leaving(window, cx);
        };
        let kind = Kind::of(open);
        let content = match kind {
            // Popovers: no scrim, no dialog frame.
            Kind::Usage => return Some(self.render_usage(window, cx)),
            Kind::Menu => return Some(self.render_menu(window, cx)),
            _ => self.overlay_content(kind, window, cx),
        };
        Some(self.modal(kind, content, true, window, cx))
    }

    // The dialog that closed, until its fade is over. It is drawn by the
    // same code as when it was open, which finds it in `overlay`.
    fn render_leaving(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> Option<AnyElement> {
        if !self.fx.overlay.visible() {
            self.leaving = None;
        }
        let leaving = self.leaving.take()?;
        let kind = Kind::of(&leaving);
        self.overlay = Some(leaving);
        let content = self.overlay_content(kind, window, cx);
        self.leaving = self.overlay.take();
        Some(self.modal(kind, content, false, window, cx))
    }

    fn overlay_content(
        &mut self,
        kind: Kind,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> AnyElement {
        match kind {
            Kind::NewTab => self.render_new_tab(window, cx),
            Kind::Picker => self.render_picker(window, cx),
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

    // The scrim and the surface on it. `live` is false for a dialog on its
    // way out: clicks go through it to the window and keys pass it by.
    fn modal(
        &self,
        kind: Kind,
        content: AnyElement,
        live: bool,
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
        let presence = &self.fx.overlay;
        let root = self.modal_root(kind);
        // A dialog to a screen reader, named by its title; a question it
        // has to answer is an alert.
        let (role, name) = match self.overlay.as_ref().or(self.leaving.as_ref()) {
            Some(Overlay::Confirm(dialog)) => (Role::AlertDialog, dialog.title(&self.kennel)),
            _ => (Role::Dialog, kind.name().to_string()),
        };
        let dialog = modal_surface(&t)
            .id("dialog")
            .role(role)
            .aria_label(name)
            .when(live, |el| {
                // Its stops together, in the order they are drawn, which is
                // reading order (keyboard.rs, tab_within).
                el.key_context(context.as_str())
                    .track_focus(&root)
                    .tab_group()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            })
            .flex_none()
            .w(modal_width(frame.width, window))
            .max_h(room)
            .when(frame.sheet, |el| el.h(sheet_height(size)))
            .child(content)
            // On its way out its own controls take no hover and no clicks,
            // so a second click cannot act on a dialog that has closed.
            .when(!live, |el| el.child(div().absolute().inset_0().occlude()));
        div()
            .id("scrim")
            .absolute()
            .inset_0()
            .flex()
            .flex_col()
            .items_center()
            .pt(top + px(presence.offset()))
            .bg(t.bg_scrim)
            .when(presence.moving(), |el| el.opacity(presence.opacity()))
            .when(live, |el| {
                el.occlude().on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, window, cx| this.close_overlay(window, cx)),
                )
            })
            .child(dialog)
            .into_any_element()
    }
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
            .child(list.track_scroll(scroll).h(px(height)))
            .vertical_scrollbar(scroll),
    )
}

// What the list says when it has nothing to list, in place of it, in a
// space of a fixed height that every palette's fits with 12 px above and
// below, its line wrapped to three lines at most (see
// every_empty_state_fits_a_palette).
const EMPTY_HEIGHT: f32 = 136.;

pub(super) fn palette_empty(content: impl IntoElement, t: &Tokens) -> Div {
    div().flex_none().child(divider(false, t)).child(
        div()
            .flex()
            .items_center()
            .justify_center()
            .h(px(EMPTY_HEIGHT))
            .px(px(ROW_X))
            .child(content),
    )
}

// The palette's foot: how many rows there are on the left, and on the right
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
        .typ(Type::Small)
        .text_color(t.text_muted)
        .children(digit_runs(&count).into_iter().map(|(run, digits)| {
            div()
                .flex_none()
                .when(digits, |el| el.typ(Type::Mono))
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

// "12 sessions" as ("12", true), (" sessions", false): counts set their
// digits in mono, so they hold still as they change.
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
    use super::super::style::{H_KEYCAP, ICON_EMPTY, S2, S12, Type, W_EMPTY_LINE};
    use super::super::style::{H_SHEET, TOP_SHEET, W_SHEET, px};
    use super::{
        BOTTOM, EMPTY_HEIGHT, Kind, Pace, digit_runs, join, sheet_height, top_in, word_marks,
    };
    use gpui_kit::size;

    #[test]
    fn every_sheet_starts_at_the_same_top_and_fills_the_same_height() {
        for kind in [
            Kind::Help,
            Kind::Settings,
            Kind::Library,
            Kind::Who,
            Kind::Timeline,
            Kind::Race,
        ] {
            let frame = kind.frame();
            assert_eq!(frame.width, W_SHEET);
            assert_eq!(frame.top, TOP_SHEET);
        }
        for kind in [Kind::Settings, Kind::Library, Kind::Who] {
            assert!(kind.frame().sheet);
        }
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

    #[test]
    fn palettes_fade_in_quickly_and_dialogs_rise() {
        let palettes = [
            Kind::Picker,
            Kind::Switcher,
            Kind::Help,
            Kind::Inbox,
            Kind::Library,
            Kind::Who,
            Kind::Timeline,
        ];
        assert!(palettes.iter().all(|k| k.pace() == Pace::Quick));
        let dialogs = [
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
        assert!(dialogs.iter().all(|k| k.pace() == Pace::Dialog));
        assert!(
            [Kind::Menu, Kind::Usage]
                .iter()
                .all(|k| k.pace() == Pace::Popover)
        );
    }

    // A palette's empty state is controls::empty_state's icon, Heading title
    // and Prose line (wrapped at W_EMPTY_LINE), and in the switcher with no
    // tabs a row with a keycap 12 px below. Every one has to fit the fixed
    // space with 12 px above and below. Lines are wrapped here at a generous
    // 0.55 em a character, wider than the system sans' lowercase runs, so a
    // line that grows into a third line fails here before it overflows.
    #[test]
    fn every_empty_state_fits_a_palette() {
        use super::super::controls::quoted;
        use super::super::picker::{NO_SESSIONS, no_sessions_line, searched};
        use super::super::{inbox, switcher};
        use kennel::search::End;

        let (size, line, _) = Type::Prose.metrics();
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
        let (heading, heading_line, _) = Type::Heading.metrics();
        let title_per_line = (W_EMPTY_LINE / (heading * 0.55)).floor() as usize;
        let long = quoted(&"x".repeat(200));
        let height = |title: &str, text: &str, hint: bool| {
            let hint = if hint { S12 + H_KEYCAP } else { 0. };
            let title = wrapped(title, title_per_line) as f32 * heading_line;
            ICON_EMPTY + S12 + title + S2 + lines(text) as f32 * line + hint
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
                format!("No session mentions {long}"),
                "tab searches inside every session".into(),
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
            assert!(tallest + 2. * S12 <= EMPTY_HEIGHT, "{tallest}: {text}");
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
