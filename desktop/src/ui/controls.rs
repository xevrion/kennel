// The pieces every surface is built from: buttons, keycaps, inputs, rows,
// surfaces, badges and the rest. A view that needs something new adds it
// here rather than drawing its own, so the app keeps one look.

use gpui_kit::assets::IconNamed;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::{ActiveTheme, IconName};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use std::cell::Cell;
use std::time::{Duration, Instant};

use super::fx::{self, Laid, Rect, SlideKey};
use super::style::px;
use super::style::{
    H_BADGE, H_BUTTON, H_BUTTON_MD, H_FIELD_TOGGLE, H_FOOTER_ACTIONS, H_ICON_BUTTON, H_INPUT,
    H_KEYCAP, H_SEARCH, H_SECTION, H_SEGMENT, H_SEGMENTED, ICON, ICON_EMPTY, ICON_LG, ICON_XS,
    R_BAR, R_LG, R_MD, R_SEGMENT, R_SM, R_XS, S2, S4, S6, S8, S10, S12, S16, SWITCH_H, SWITCH_KNOB,
    SWITCH_PRESS, SWITCH_W, Type, TypeExt, W_EMPTY_LINE, design, hairline,
};
pub use super::style::{TOOLTIP_DELAY, TOOLTIP_DELAY_STATUS};
use super::style::{TOOLTIP_DROP, TOOLTIP_WARM};
use super::theme::{self, Elevation, Tokens};
use crate::actions::CONTROL;
use crate::keys;
use kennel::text::fit;

// What a button is for. Primary is the one filled action of a surface;
// Secondary sits beside it with an edge; Ghost is everything quiet; Danger
// stays soft until you point at it or it has the keyboard.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Primary,
    Secondary,
    Ghost,
    Danger,
}

// Large in dialog footers and cards, medium in rows, popovers and toasts.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Size {
    Lg,
    Md,
}

// The color a badge or a progress bar speaks in.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tone {
    Neutral,
    Accent,
    Ok,
    Warn,
    Danger,
}

impl Tone {
    // Fill and text.
    fn colors(self, t: &Tokens) -> (Hsla, Hsla) {
        match self {
            Tone::Neutral => (t.text_primary.opacity(0.08), t.text_secondary),
            Tone::Accent => (t.accent_soft, t.accent_text),
            Tone::Ok => (t.ok_soft, t.ok_text),
            Tone::Warn => (t.warn_soft, t.warn_text),
            Tone::Danger => (t.danger_soft, t.danger_text),
        }
    }

    // A solid fill, for bars.
    fn solid(self, t: &Tokens) -> Hsla {
        match self {
            Tone::Neutral => t.text_secondary,
            Tone::Accent => t.accent,
            Tone::Ok => t.ok,
            Tone::Warn => t.warn,
            Tone::Danger => t.danger,
        }
    }
}

// Buttons and icon buttons name their group so their insides can follow
// the pointer; nested groups of the same name resolve to the nearest.
const BUTTON: &str = "button";
const ICON_BUTTON: &str = "icon-button";

// The keyboard's ring, 2 px outside the control. On a filled accent
// button a 2 px gap in the button's text color comes first, so the ring
// never melts into the fill (theme.rs tests both against every theme).
pub fn ring(gap: Option<Hsla>, t: &Tokens) -> Vec<BoxShadow> {
    let spread = |color: Hsla, by: f32| BoxShadow {
        color,
        offset: point(px(0.), px(0.)),
        blur_radius: px(0.),
        spread_radius: px(by),
        inset: false,
    };
    // Drawn in order, so the gap goes last, over the inside of the ring.
    match gap {
        Some(gap) => vec![spread(t.focus_ring, S4), spread(gap, S2)],
        None => vec![spread(t.focus_ring, S2)],
    }
}

// Whether the window being built is the one the keys go to. Each window's
// root view sets it as it renders, before anything in it is built (on the
// one UI thread, so each window's frame sees its own): a control's ring and
// a field's focused edge then show only in the key window, as the system's
// own do, and behind another app the keys' place shows nothing.
thread_local! {
    static KEY_WINDOW: Cell<bool> = const { Cell::new(true) };
}

pub fn set_key_window(active: bool) {
    KEY_WINDOW.set(active);
}

pub fn in_key_window() -> bool {
    KEY_WINDOW.get()
}

// Whether a ring a control draws for itself shows now: the keyboard was
// the last thing used (focus_visible's own test) and the window has the
// keys.
pub fn ring_shows(window: &Window) -> bool {
    window.last_input_was_keyboard() && in_key_window()
}

// Makes a clickable element something the keys can reach: a tab stop with
// the ring while the keyboard brought it there and the window has the keys,
// a name and role for screen readers, and enter and space as a click
// (GPUI's own). A click with the mouse leaves the keys where they were, in
// the terminal or the field, as it always did. `focused` styles it then,
// with ring() and whatever else it shows for the keys.
pub fn keyable(
    el: Stateful<Div>,
    role: Role,
    label: impl Into<SharedString>,
    focused: impl FnOnce(StyleRefinement) -> StyleRefinement,
) -> Stateful<Div> {
    let label: SharedString = label.into();
    el.focusable()
        .tab_stop(true)
        .key_context(control_context(&label))
        .role(role)
        .aria_label(label)
        .when(in_key_window(), |el| el.focus_visible(focused))
        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
}

// The control's key context, with the name a screen reader would read:
// a dialog that comes back finds the control it was left on by that name
// (keyboard.rs, return_to_opener), and tests tell by it which control has
// the keys (ui/headless.rs).
fn control_context(label: &str) -> KeyContext {
    let mut context = KeyContext::default();
    context.add(CONTROL);
    context.set(CONTROL_NAME, label.to_string());
    context
}

// What a control's key context calls its name.
pub const CONTROL_NAME: &str = "name";

// keyable with only the ring.
pub fn ringed(
    el: Stateful<Div>,
    role: Role,
    label: impl Into<SharedString>,
    t: &Tokens,
) -> Stateful<Div> {
    let shadow = ring(None, t);
    keyable(el, role, label, move |s| s.shadow(shadow))
}

pub fn icon(path: impl Into<SharedString>, size: f32, color: Hsla) -> Svg {
    svg()
        .path(path)
        .size(px(size))
        .flex_none()
        .text_color(color)
}

// gpui-component's input with its frame and padding removed, so the field
// around it sets the look. Input has its own `h` for multi-line inputs, hence
// the explicit Styled::h. `label` names it for screen readers, which would
// otherwise read its placeholder, and that changes with the mode. Its text
// is `role`'s size, and mono for a mono role; the weight stays the parent's,
// so a rename keeps the name's own.
pub fn bare_input(state: &Entity<InputState>, label: &str, role: Type, height: f32) -> Input {
    let (size, _, _) = role.metrics();
    let input = Input::new(state)
        .aria_label(label.to_string())
        .appearance(false)
        .px_0()
        .py_0()
        .text_size(px(size))
        .when(role.mono(), |el| el.font_family(theme::mono()));
    Styled::h(input, px(height))
}

// A filter at the top of a sheet's list (the keys, settings): a field as
// tall as a medium button, with the search icon.
pub fn filter_field(state: &Entity<InputState>, label: &str, focused: bool, t: &Tokens) -> Div {
    input_frame(t, focused)
        .h(px(H_BUTTON_MD))
        .child(icon(IconName::Search.path(), ICON, t.text_muted))
        .child(div().flex_1().min_w_0().child(bare_input(
            state,
            label,
            Type::Body,
            H_BUTTON_MD - 4.,
        )))
}

// A soft ring outside a focused field's accent border.
pub fn focus_glow(t: &Tokens) -> Vec<BoxShadow> {
    vec![BoxShadow {
        color: t.accent.opacity(0.25),
        offset: point(px(0.), px(0.)),
        blur_radius: px(0.),
        spread_radius: px(3.),
        inset: false,
    }]
}

// The frame around a bare_input: an inset well that takes the accent when
// focused, in the key window only. Its text is Body.
pub fn input_frame(t: &Tokens, focused: bool) -> Div {
    let focused = focused && in_key_window();
    div()
        .flex()
        .items_center()
        .gap(px(S6))
        .h(px(H_INPUT))
        .px(px(S10))
        .rounded(px(R_SM))
        .bg(t.bg_inset)
        .border_1()
        .border_color(if focused { t.accent } else { t.border_strong })
        .when(focused, |el| el.shadow(focus_glow(t)))
        .typ(Type::Body)
        .text_color(t.text_primary)
}

// The keys in a combo: "alt+shift+k" is alt, shift, k, and a Mac's "⇧⌘
// down" is ⇧⌘ and down, which draws as an arrow.
fn split_keys(combo: &str) -> Vec<&str> {
    keys::label_parts(combo)
}

// One key inside a cap: arrows are drawn, never typed as glyphs. An svg
// takes no color from its parent, so the cap's text color is passed in.
fn key_face(key: &str, color: Hsla) -> AnyElement {
    let arrow = match key {
        "up" => Some("icons/arrow-up.svg"),
        "down" => Some("icons/arrow-down.svg"),
        "left" => Some("icons/arrow-left.svg"),
        "right" => Some("icons/arrow-right.svg"),
        _ => None,
    };
    match arrow {
        Some(path) => svg()
            .path(path)
            .size(px(ICON_XS))
            .flex_none()
            .text_color(color)
            .into_any_element(),
        None => key.to_string().into_any_element(),
    }
}

// The one keycap style: a single box per combo, its keys apart by 4 px. No
// combo, as for an action keys.json took every key from, draws nothing.
fn cap(combo: &str, border: Option<Hsla>, fill: Option<Hsla>, text: Hsla) -> Div {
    if combo.is_empty() {
        return div();
    }
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(S4))
        .h(px(H_KEYCAP))
        .px(px(S4))
        .rounded(px(R_XS))
        .when_some(border, |el, border| el.border_1().border_color(border))
        .when_some(fill, |el, fill| el.bg(fill))
        .typ(Type::MonoSmall)
        .text_color(text)
        .children(split_keys(combo).into_iter().map(|key| key_face(key, text)))
}

// "alt+shift+k" draws one cap reading alt shift k.
pub fn keycap(combo: &str, t: &Tokens) -> Div {
    cap(
        combo,
        Some(t.border),
        Some(t.text_primary.opacity(0.05)),
        t.text_secondary,
    )
}

// The keycap of something that can't be used now: no face, dimmed like its
// label.
pub fn keycap_disabled(combo: &str, t: &Tokens) -> Div {
    cap(combo, None, None, t.text_disabled)
}

// The same as keycap; most call sites read better as keys.
pub fn keys(combo: &str, t: &Tokens) -> Div {
    keycap(combo, t)
}

// The keycap drawn on a filled button, in the button's own text color.
pub fn keycap_on(combo: &str, fg: Hsla) -> Div {
    cap(combo, Some(fg.opacity(0.25)), None, fg.opacity(0.7))
}

// A combo as plain text, the way native menus show keys at a line's right
// end: no box, Small in text_muted, arrows still drawn. "alt+shift+k" keeps
// its pluses and a Mac's "⇧⌘K" stays one run of glyphs.
pub fn key_text(combo: &str, color: Hsla) -> Div {
    let parts = split_keys(combo);
    let joiner = key_joiner(combo);
    let mut text = div()
        .flex()
        .flex_none()
        .items_center()
        .typ(Type::Small)
        .text_color(color);
    for (i, part) in parts.into_iter().enumerate() {
        if i > 0 && !joiner.is_empty() {
            text = text.child(joiner);
        }
        text = text.child(key_face(part, color));
    }
    text
}

// What goes between a combo's keys when it is written out: the plus it was
// written with, or nothing for a Mac's glyphs.
fn key_joiner(combo: &str) -> &'static str {
    if split_keys(combo).join("+") == combo {
        "+"
    } else {
        ""
    }
}

// A keyboard hint's label over a terminal's text: filled with the accent,
// so the text under it never shows through.
pub fn keycap_label(label: &str, t: &Tokens) -> Div {
    cap(label, Some(t.accent), Some(t.accent), t.accent_fg)
}

// Keys pressed one after another: alt+n then alt+b.
pub fn chord(combos: &[&str], t: &Tokens) -> Div {
    let mut row = div().flex().flex_none().items_center().gap(px(S6));
    for (i, combo) in combos.iter().enumerate() {
        if i > 0 {
            row = row.child(
                div()
                    .typ(Type::Small)
                    .text_color(t.text_muted)
                    .child("then"),
            );
        }
        row = row.child(keycap(combo, t));
    }
    row
}

// A keycap and what it does, for footers, empty states and cards.
pub fn hint(combo: &str, label: &'static str, t: &Tokens) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(S6))
        .typ(Type::Small)
        .text_color(t.text_muted)
        .child(keycap(combo, t))
        .child(label)
}

// The hint for a keys.rs action, with the key it has now; None when
// keys.json left it without one, so no hint names a key that does nothing.
pub fn action_hint(id: &str, label: &'static str, t: &Tokens) -> Option<Div> {
    keys::first(id).map(|key| hint(&key, label, t))
}

// A quiet action in a palette's or sheet's foot: its words only, lit under
// the pointer, with its key (`combo`, None for an action with none) in its
// tooltip rather than drawn beside it.
pub fn quiet_action(
    id: impl Into<ElementId>,
    label: &'static str,
    combo: Option<String>,
    t: &Tokens,
) -> Stateful<Div> {
    let keys = combo.map(SharedString::from);
    ghost_sm(id, Role::Button, label, t)
        .child(label)
        .tooltip(move |window, cx| {
            let tip = Tip {
                text: label.into(),
                keys: keys.clone(),
            };
            tip_view(tip, window, cx)
        })
        .tooltip_show_delay(tooltip_delay())
}

pub fn button(id: impl Into<ElementId>, label: &str, kind: Kind, t: &Tokens) -> Stateful<Div> {
    button_with(id, label, kind, Size::Lg, false, t)
}

pub fn button_sized(
    id: impl Into<ElementId>,
    label: &str,
    kind: Kind,
    size: Size,
    t: &Tokens,
) -> Stateful<Div> {
    button_with(id, label, kind, size, false, t)
}

// `focused` is keyboard focus the caller tracks (the confirm dialog's
// choice): a danger button goes solid for it, as it does under the pointer.
pub fn button_with(
    id: impl Into<ElementId>,
    label: &str,
    kind: Kind,
    size: Size,
    focused: bool,
    t: &Tokens,
) -> Stateful<Div> {
    button_in(id, label, kind, size, focused, true, t)
}

// A button that does nothing now, like "Nothing to clear": its label dimmed,
// and no hover, press or pointer, so it never looks like it would answer.
pub fn button_off(
    id: impl Into<ElementId>,
    label: &str,
    kind: Kind,
    size: Size,
    t: &Tokens,
) -> Stateful<Div> {
    button_in(id, label, kind, size, false, false, t)
}

fn button_in(
    id: impl Into<ElementId>,
    label: &str,
    kind: Kind,
    size: Size,
    focused: bool,
    enabled: bool,
    t: &Tokens,
) -> Stateful<Div> {
    let (height, pad) = match size {
        Size::Lg => (H_BUTTON, S12),
        Size::Md => (H_BUTTON_MD, S10),
    };
    let solid_danger = kind == Kind::Danger && focused;
    // Rest fill, text, edge; then hover fill, hover edge, pressed fill.
    let (bg, fg, edge, hover, hover_edge, pressed) = match kind {
        Kind::Primary => (
            Some(t.accent),
            t.accent_fg,
            None,
            t.accent_hover,
            None,
            t.accent_pressed,
        ),
        Kind::Secondary => (
            Some(t.text_primary.opacity(0.04)),
            t.text_primary,
            Some(t.border),
            t.hover,
            Some(t.border_strong),
            t.pressed,
        ),
        Kind::Ghost => (None, t.text_secondary, None, t.hover, None, t.pressed),
        Kind::Danger if solid_danger => (
            Some(t.danger),
            t.danger_fg,
            Some(t.danger),
            t.danger,
            Some(t.danger),
            t.danger,
        ),
        Kind::Danger => (
            Some(t.danger_soft),
            t.danger_text,
            Some(t.danger.opacity(0.35)),
            t.danger,
            Some(t.danger),
            t.danger,
        ),
    };
    let hover_fg = if kind == Kind::Danger {
        t.danger_fg
    } else {
        fg
    };
    let gap = (kind == Kind::Primary).then_some(t.accent_fg);
    // With the keys on it a danger button goes solid, as under the pointer.
    let (shadow, danger, danger_fg) = (ring(gap, t), t.danger, t.danger_fg);
    let focused = move |s: StyleRefinement| {
        let s = s.shadow(shadow);
        if kind == Kind::Danger {
            s.bg(danger).text_color(danger_fg).border_color(danger)
        } else {
            s
        }
    };
    let el = div().id(id);
    let el = if enabled {
        keyable(el, Role::Button, label.to_string(), focused)
    } else {
        el
    };
    el.group(BUTTON)
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .gap(px(S8))
        .h(px(height))
        .px(px(pad))
        .rounded(px(R_SM))
        .typ(Type::BodyStrong)
        .text_color(if enabled { fg } else { t.text_disabled })
        .when_some(bg, |el, bg| el.bg(bg))
        .when_some(edge, |el, edge| el.border_1().border_color(edge))
        .when(enabled, |el| {
            el.cursor_pointer()
                .hover(move |s| {
                    let s = s.bg(hover).text_color(hover_fg);
                    match hover_edge {
                        Some(edge) => s.border_color(edge),
                        None => s,
                    }
                })
                .active(move |s| s.bg(pressed))
        })
        .child(label.to_string())
}

// key_button_with for an answer that can't be given yet: dimmed with its
// key, and no fill under the pointer, so it never looks like it would act.
pub fn key_button_off(
    id: impl Into<ElementId>,
    label: &str,
    combo: &str,
    kind: Kind,
    size: Size,
    t: &Tokens,
) -> Stateful<Div> {
    button_in(id, label, kind, size, false, false, t).child(keycap_disabled(combo, t))
}

// A button with the key that also triggers it, after its label. Filled
// buttons draw the key in their own text color.
pub fn key_button(
    id: impl Into<ElementId>,
    label: &str,
    combo: &str,
    kind: Kind,
    t: &Tokens,
) -> Stateful<Div> {
    key_button_with(id, label, combo, kind, Size::Lg, false, t)
}

pub fn key_button_with(
    id: impl Into<ElementId>,
    label: &str,
    combo: &str,
    kind: Kind,
    size: Size,
    focused: bool,
    t: &Tokens,
) -> Stateful<Div> {
    let cap = match kind {
        Kind::Primary => keycap_on(combo, t.accent_fg),
        Kind::Danger if focused => keycap_on(combo, t.danger_fg),
        // Soft until hovered, then solid: the cap follows the button.
        Kind::Danger => {
            let solid = t.danger_fg;
            keycap_on(combo, t.danger_text).group_hover(BUTTON, move |s| {
                s.text_color(solid.opacity(0.7))
                    .border_color(solid.opacity(0.25))
            })
        }
        Kind::Secondary | Kind::Ghost => keycap(combo, t),
    };
    button_with(id, label, kind, size, focused, t).child(cap)
}

// Dialog titles carry themselves with size and weight, not color.
pub fn dialog_title(text: impl Into<SharedString>) -> Div {
    let text: SharedString = text.into();
    div().typ(Type::Title).child(text)
}

// The line under a dialog's title.
pub fn dialog_description(text: impl Into<SharedString>, t: &Tokens) -> Div {
    let text: SharedString = text.into();
    div()
        .mt(px(S6))
        .typ(Type::Prose)
        .text_color(t.text_muted)
        .child(text)
}

// The top of every sheet and palette that isn't a search: its icon and
// title, 44 px tall like a palette's search row, so they all start the same
// way. Add what goes on the right (a path, a filter, hints) as a further
// child.
pub fn sheet_header(
    path: impl Into<SharedString>,
    title: impl Into<SharedString>,
    t: &Tokens,
) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(S10))
        .h(px(H_SEARCH))
        .pl(px(S16))
        .child(icon(path, ICON_LG, t.text_muted))
        .child(sheet_title(title, t))
}

// A sheet_header with a short note after the title, on the title's
// baseline, that takes the room left and is cut off where there is none.
pub fn sheet_header_noted(
    path: impl Into<SharedString>,
    title: impl Into<SharedString>,
    note: impl Into<SharedString>,
    t: &Tokens,
) -> Div {
    let note: SharedString = note.into();
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(S10))
        .h(px(H_SEARCH))
        .pl(px(S16))
        .child(icon(path, ICON_LG, t.text_muted))
        .child(
            div()
                .flex()
                .flex_1()
                .min_w_0()
                .items_baseline()
                .gap(px(S8))
                .child(sheet_title(title, t))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .typ(Type::Small)
                        .text_color(t.text_muted)
                        .child(note),
                ),
        )
}

// A sheet_header whose title carries a name someone chose (a tab's, a
// race's task), which can be any length. It ends in "…" where the row runs
// out, and shows whole in a tooltip when the sheet, `width` wide, is too
// narrow for it.
pub fn sheet_header_named(
    id: impl Into<ElementId>,
    path: impl Into<SharedString>,
    title: impl Into<SharedString>,
    width: Pixels,
    t: &Tokens,
) -> Div {
    let title: SharedString = title.into();
    let cut = title_cut(&title, width);
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(S10))
        .h(px(H_SEARCH))
        .pl(px(S16))
        .child(icon(path, ICON_LG, t.text_muted))
        .child(sheet_title(title.clone(), t).id(id).when(cut, |el| {
            el.tooltip(tooltip(title, None))
                .tooltip_show_delay(tooltip_delay())
        }))
}

// The share of a sheet's top row a title may take, so what goes on its
// right (the folder) keeps some room.
const TITLE_SHARE: f32 = 0.6;

// About the average advance of Type::Title's semibold 15 px.
const TITLE_AVG: f32 = 8.5;

// Whether a sheet `width` wide cuts `title` off, estimated before layout.
fn title_cut(title: &str, width: Pixels) -> bool {
    let room = width * TITLE_SHARE - px(S16 + ICON_LG + S10);
    px(super::style::text_width(title, TITLE_AVG)) > room
}

// A title shrinks only when its row is out of room, and then is cut with
// "…" rather than running past the sheet's edge.
fn sheet_title(title: impl Into<SharedString>, t: &Tokens) -> Div {
    let title: SharedString = title.into();
    div()
        .min_w_0()
        .max_w(relative(TITLE_SHARE))
        .truncate()
        .typ(Type::Title)
        .text_color(t.text_primary)
        .child(title)
}

// The bottom of a sheet with buttons: a line or hints on the left that
// take the room, and the buttons on the right, passed with the main one
// last. Where the system puts the main button first
// (platform::window::PRIMARY_FIRST) they are drawn the other way round, as
// in a dialog, and `tab` follows them as drawn.
pub fn sheet_footer(lead: impl IntoElement, buttons: Vec<AnyElement>) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(S16))
        .h(px(H_FOOTER_ACTIONS))
        .px(px(S16))
        .child(div().flex_1().min_w_0().child(lead))
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(S8))
                .children(button_order(
                    buttons,
                    crate::platform::window::PRIMARY_FIRST,
                )),
        )
}

// Buttons given with the main one last, in the order they are drawn.
fn button_order<T>(mut buttons: Vec<T>, primary_first: bool) -> Vec<T> {
    if primary_first {
        buttons.reverse();
    }
    buttons
}

// "You are here", shared by every list: the chosen row lifted out of the
// list as a segment's knob is out of its track, the selected fill with an
// edge of light and a shade along its foot. Neutral, never tinted with the
// accent (selected_focused): under a name in nord, or the muted words of a
// palette's row in kennel's dark themes, the tint drops below the contrast
// floors. Rows picked to act on together carry the accent instead.
pub fn lift<E: Styled>(el: E, t: &Tokens) -> E {
    el.bg(t.selected).shadow(t.shadow(Elevation::Inset))
}

// The keyboard focus ring: a 2 px ring with a 2 px gap between it and the
// element it surrounds, so it sits 4 px out.
pub fn focus_ring(radius: f32, t: &Tokens) -> Div {
    focus_ring_at(radius, S4, t.focus_ring)
}

// A ring of the same shape `gap` out from an element with corners of
// `radius`, in `color`: a chosen card's accent ring, or a focus ring around
// that one.
pub fn focus_ring_at(radius: f32, gap: f32, color: Hsla) -> Div {
    div()
        .absolute()
        .top(px(-gap))
        .left(px(-gap))
        .right(px(-gap))
        .bottom(px(-gap))
        .rounded(px(radius + gap))
        .border_2()
        .border_color(color)
}

// A 24 px button with a 14 px icon, inside a 28 px hit area. `label` is
// what a screen reader calls it, as its tooltip would.
pub fn icon_button(
    id: impl Into<ElementId>,
    path: impl Into<SharedString>,
    label: &str,
    t: &Tokens,
) -> Stateful<Div> {
    icon_button_tinted(id, path, label, t.text_secondary, t)
}

// The same with the icon in `rest` until the pointer comes, like the
// sidebar header's in text_muted while the window is in the background.
pub fn icon_button_tinted(
    id: impl Into<ElementId>,
    path: impl Into<SharedString>,
    label: &str,
    rest: Hsla,
    t: &Tokens,
) -> Stateful<Div> {
    let (hover, pressed, lit) = (t.hover, t.pressed, t.text_primary);
    // The ring goes round the hit area, 2 px clear of the face and with
    // corners that follow its.
    ringed(div().id(id), Role::Button, label.to_string(), t)
        .rounded(px(R_SM + S2))
        .group(ICON_BUTTON)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(H_ICON_BUTTON + 4.))
        .p(px(S2))
        .cursor_pointer()
        // A press on the button is not also a press on what holds it, such
        // as the header that drags the window.
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(
            div()
                .id("face")
                .flex()
                .items_center()
                .justify_center()
                .size(px(H_ICON_BUTTON))
                .rounded(px(R_SM))
                .group_hover(ICON_BUTTON, move |s| s.bg(hover))
                .group_active(ICON_BUTTON, move |s| s.bg(pressed))
                .child(icon(path, ICON, rest).group_hover(ICON_BUTTON, move |s| s.text_color(lit))),
        )
}

// A small button inside a field that turns a way of reading it on and off,
// as find's "Aa" for matching case. `glyph` is its face, in mono; `label`
// is what a screen reader and its tooltip call it. Lit in the accent while
// on, quiet while off until the pointer comes.
pub fn field_toggle(
    id: impl Into<ElementId>,
    glyph: &'static str,
    label: &str,
    on: bool,
    t: &Tokens,
) -> Stateful<Div> {
    let (hover, pressed, lit) = (t.hover, t.pressed, t.text_primary);
    let toggled = if on { Toggled::True } else { Toggled::False };
    ringed(div().id(id), Role::Button, label.to_string(), t)
        .aria_toggled(toggled)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(H_FIELD_TOGGLE))
        .rounded(px(R_XS))
        .typ(Type::MonoSmall)
        .cursor_pointer()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .when(on, |el| el.bg(t.accent_soft).text_color(t.accent_text))
        .when(!on, |el| {
            el.text_color(t.text_muted)
                .hover(move |s| s.bg(hover).text_color(lit))
        })
        .active(move |s| s.bg(pressed))
        .child(glyph)
}

// A window button kennel draws where the compositor leaves them to it: a
// 24 px circle with a faint fill even at rest, as the desktop's own are on
// GNOME, in the 28 px hit area of an icon button. The keys reach it like
// any button; the hit area is round so the ring follows the face, and its
// 2 px spread fits in the 2 px between buttons, where nothing is drawn.
pub fn caption_button(
    id: impl Into<ElementId>,
    path: impl Into<SharedString>,
    label: impl Into<SharedString>,
    t: &Tokens,
) -> Stateful<Div> {
    let rest = t.fill_rest;
    let (hover, pressed, lit) = (rest.blend(t.hover), rest.blend(t.pressed), t.text_primary);
    ringed(div().id(id), Role::Button, label, t)
        .group(ICON_BUTTON)
        .rounded_full()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(H_ICON_BUTTON + 4.))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
        .child(
            div()
                .id("face")
                .flex()
                .items_center()
                .justify_center()
                .size(px(H_ICON_BUTTON))
                .rounded_full()
                .bg(rest)
                .group_hover(ICON_BUTTON, move |s| s.bg(hover))
                .group_active(ICON_BUTTON, move |s| s.bg(pressed))
                .child(
                    icon(path, ICON, t.text_secondary)
                        .group_hover(ICON_BUTTON, move |s| s.text_color(lit)),
                ),
        )
}

// A list row, `height` tall (H_ROW unless the list has its own): the base
// of palette rows, file lists and the settings nav. The selected one is
// lifted (see lift). As on the desktop, the pointer stays an arrow and a
// press adds nothing to the hover.
pub fn row(id: impl Into<ElementId>, selected: bool, height: f32, t: &Tokens) -> Stateful<Div> {
    let hover = if selected { t.selected_hover } else { t.hover };
    let el = div()
        .id(id)
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(S4))
        .h(px(height))
        .px(px(S6))
        .rounded(px(R_SM))
        .typ(Type::Small)
        .hover(move |s| s.bg(hover))
        .option(selected);
    if selected { lift(el, t) } else { el }
}

// The screen reader's names for the parts of a surface: a list, an option
// of it, and a group of controls that belong together, such as a settings
// row's label and its control. gpui's test window builds no accessibility
// tree (its a11y_init does nothing), so these are checked by reading.
pub trait Named: StatefulInteractiveElement + Sized {
    // A list of options, named like the field that searches it.
    fn list_box(self, name: impl Into<SharedString>) -> Self {
        self.role(Role::ListBox).aria_label(name)
    }

    // An option of its list; the selected one is read as focused while
    // the keys stay in the field or on the surface above it.
    fn option(self, selected: bool) -> Self {
        let el = self.role(Role::ListBoxOption).aria_selected(selected);
        if selected {
            el.aria_active_descendant()
        } else {
            el
        }
    }

    // Controls read together under one name.
    fn named_group(self, name: impl Into<SharedString>) -> Self {
        self.role(Role::Group).aria_label(name)
    }
}

impl<E: StatefulInteractiveElement + Sized> Named for E {}

// A heading over a group of rows, in sentence case: 12 px medium, muted,
// 24 px tall. Add a right side (a badge, a ghost action) as a further child.
pub fn section_label(text: impl Into<SharedString>, t: &Tokens) -> Div {
    let text: SharedString = text.into();
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_between()
        .h(px(H_SECTION))
        .pl(px(S12))
        .typ(Type::Small)
        .font_weight(FontWeight::MEDIUM)
        .text_color(t.text_muted)
        .child(text)
}

// Menus, popovers, toasts, the find bar: level 2.
pub fn popover_surface(t: &Tokens) -> Div {
    div()
        .relative()
        .flex()
        .flex_col()
        .p(px(S4))
        .rounded(px(R_MD))
        .bg(t.overlay)
        .shadow(t.shadow(Elevation::Popover))
        .overflow_hidden()
}

// Dialogs, the palettes, help and settings: level 3, no padding.
pub fn modal_surface(t: &Tokens) -> Div {
    div()
        .relative()
        .flex()
        .flex_col()
        .rounded(px(R_LG))
        .bg(t.overlay)
        .shadow(t.shadow(Elevation::Modal))
        .overflow_hidden()
}

// A small count or tag.
pub fn badge(text: impl Into<SharedString>, tone: Tone, t: &Tokens) -> Div {
    let text: SharedString = text.into();
    badge_face(tone, t).child(text)
}

fn badge_face(tone: Tone, t: &Tokens) -> Div {
    let (fill, fg) = tone.colors(t);
    div()
        .flex()
        .flex_none()
        .items_center()
        .h(px(H_BADGE))
        .px(px(S6))
        .rounded_full()
        .bg(fill)
        .typ(Type::MonoSmall)
        .text_color(fg)
}

const BADGE: &str = "badge";

// A badge that takes a click, like a palette's search scope. Hover and
// press lay the usual fills over the tone's own, so every tone answers the
// pointer the same way.
pub fn badge_button(
    id: impl Into<ElementId>,
    text: impl Into<SharedString>,
    tone: Tone,
    t: &Tokens,
) -> Stateful<Div> {
    let text: SharedString = text.into();
    let (hover, pressed) = (t.hover, t.pressed);
    ringed(badge_face(tone, t).id(id), Role::Button, text.clone(), t)
        .group(BADGE)
        .relative()
        .cursor_pointer()
        .child(
            div()
                .id("face")
                .absolute()
                .inset_0()
                .rounded_full()
                .group_hover(BADGE, move |s| s.bg(hover))
                .group_active(BADGE, move |s| s.bg(pressed)),
        )
        .child(div().relative().child(text))
}

// A badge with an x after its text: a click anywhere on it takes it away,
// as the filter words under a search field do (ui/filters.rs). `label` is
// what a screen reader calls the click.
pub fn drop_badge(
    id: impl Into<ElementId>,
    text: impl Into<SharedString>,
    label: impl Into<SharedString>,
    tone: Tone,
    t: &Tokens,
) -> Stateful<Div> {
    let (hover, pressed) = (t.hover, t.pressed);
    let (_, fg) = tone.colors(t);
    ringed(badge_face(tone, t).id(id), Role::Button, label.into(), t)
        .group(BADGE)
        .relative()
        .gap(px(S4))
        .cursor_pointer()
        .child(
            div()
                .id("face")
                .absolute()
                .inset_0()
                .rounded_full()
                .group_hover(BADGE, move |s| s.bg(hover))
                .group_active(BADGE, move |s| s.bg(pressed)),
        )
        .child(div().relative().child(text.into()))
        .child(icon(IconName::Close.path(), ICON_XS, fg).relative())
}

// A thin bar, `fraction` of it filled.
pub fn progress(fraction: f32, tone: Tone, t: &Tokens) -> Div {
    let fraction = if fraction.is_finite() {
        fraction.clamp(0., 1.)
    } else {
        0.
    };
    div()
        .flex_none()
        .w_full()
        .h(px(S4))
        .rounded(px(R_BAR))
        .bg(t.text_primary.opacity(0.08))
        .overflow_hidden()
        .child(
            div()
                .h_full()
                .w(relative(fraction))
                .rounded(px(R_BAR))
                .bg(tone.solid(t)),
        )
}

// What you typed, in quotes, for an empty state's title: cut to
// QUOTED_COLUMNS, so a pasted error or path can't push the title past its
// room.
pub const QUOTED_COLUMNS: usize = 32;

pub fn quoted(query: &str) -> String {
    format!("“{}”", fit(query.trim(), QUOTED_COLUMNS))
}

// What a list or a surface says when it has nothing to show, and what to
// do next. Add a row of hints, or at most one action, as a further child.
// The line wraps at W_EMPTY_LINE, so a wide sheet doesn't stretch it into
// one long row.
pub fn empty_state(
    path: impl Into<SharedString>,
    title: impl Into<SharedString>,
    line: impl Into<SharedString>,
    t: &Tokens,
) -> Div {
    let (title, line): (SharedString, SharedString) = (title.into(), line.into());
    div()
        .flex()
        .flex_col()
        .items_center()
        .text_center()
        .child(icon(path, ICON_EMPTY, t.text_muted))
        .child(
            div()
                .mt(px(S12))
                .max_w(px(W_EMPTY_LINE))
                .typ(Type::Heading)
                .text_color(t.text_primary)
                .child(title),
        )
        .child(
            div()
                .mt(px(S2))
                .max_w(px(W_EMPTY_LINE))
                .typ(Type::Prose)
                .text_color(t.text_muted)
                .child(line),
        )
}

// A 1 px hairline across, or with `vertical`, down.
pub fn divider(vertical: bool, t: &Tokens) -> Div {
    let line = div().flex_none().bg(t.divider);
    if vertical {
        line.w(hairline()).h_full()
    } else {
        line.h(hairline()).w_full()
    }
}

// Which segment of a segmented control is chosen, and the thumb under it.
// `key` is the control's own (fx::SlideKey says why it can't be shared);
// `at` from Fx::thumb, None until the control has been laid out once. The
// control tells `laid` where its segments went, and when they moved, draws
// `me` again so the thumb follows.
pub struct Slide {
    pub key: SlideKey,
    pub chosen: Option<usize>,
    pub at: Option<Rect>,
    pub laid: Laid,
    pub me: EntityId,
}

// The segmented control: its segments side by side, wrapping onto more rows
// when they run out of room, with one thumb that glides to the chosen one.
pub fn segmented(items: impl IntoIterator<Item = Stateful<Div>>, slide: &Slide, t: &Tokens) -> Div {
    slid(
        div().flex().flex_wrap().flex_none().min_h(px(H_SEGMENTED)),
        items,
        slide,
        t,
    )
    .gap(px(S2))
    .rounded(px(R_SEGMENT))
    .bg(t.bg_inset)
    .border_1()
    .border_color(t.divider)
}

// Fills `well`, a 2 px padded box (a row, or a grid like the new tab
// dialog's run choice), with segments and the thumb under the chosen one.
pub fn slid(
    well: Div,
    items: impl IntoIterator<Item = Stateful<Div>>,
    slide: &Slide,
    t: &Tokens,
) -> Div {
    let lifted = shadowed(t.bg_elevated, t);
    // Before the first layout there is nowhere to glide from, so the
    // chosen segment is lifted where it stands, as the thumb would draw it.
    let items = items.into_iter().enumerate().map(|(i, item)| {
        if slide.at.is_none() && slide.chosen == Some(i) {
            lifted(item)
        } else {
            item
        }
    });
    let thumb = slide.at.map(|at| {
        shadowed(t.bg_elevated, t)(
            div()
                .absolute()
                .left(px(S2 + at.x))
                .top(px(S2 + at.y))
                .w(px(at.w))
                .h(px(at.h))
                .rounded(px(R_SM)),
        )
    });
    let drawn = thumb.is_some();
    let (key, laid, me) = (slide.key, slide.laid.clone(), slide.me);
    well.relative()
        .p(px(S2))
        .children(thumb)
        .children(items)
        .on_children_prepainted(move |bounds, window, _| {
            let segments = &bounds[usize::from(drawn).min(bounds.len())..];
            let Some(first) = segments.first().map(|b| b.origin) else {
                return;
            };
            let rects: Vec<Rect> = segments
                .iter()
                .map(|b| Rect {
                    x: design(b.origin.x - first.x),
                    y: design(b.origin.y - first.y),
                    w: design(b.size.width),
                    h: design(b.size.height),
                })
                .collect();
            if fx::landed(&laid, key, rects) {
                window.on_next_frame(move |_, cx| cx.notify(me));
            }
        })
}

// The chosen segment's raised surface.
fn shadowed<E: Styled>(fill: Hsla, t: &Tokens) -> impl Fn(E) -> E {
    let shadow = t.shadow(Elevation::Raised);
    move |el| el.bg(fill).shadow(shadow.clone())
}

// One segment. The chosen one reads in the primary text over the thumb;
// the others show a fill under the pointer and a stronger one when pressed.
// Every segment keeps one weight: a bolder chosen one would be wider, and
// picking would move the segments beside it under the gliding thumb.
pub fn segment(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    mark: Option<AnyElement>,
    chosen: bool,
    t: &Tokens,
) -> Stateful<Div> {
    let (hover, pressed, lit) = (t.hover, t.pressed, t.text_primary);
    let label: SharedString = label.into();
    let toggled = if chosen {
        Toggled::True
    } else {
        Toggled::False
    };
    ringed(div().id(id), Role::RadioButton, label.clone(), t)
        .aria_toggled(toggled)
        .flex()
        .h(px(H_SEGMENT))
        .items_center()
        .justify_center()
        .gap(px(S6))
        .px(px(S10))
        .rounded(px(R_SM))
        .typ(Type::Small)
        .cursor_pointer()
        .when(chosen, |el| el.text_color(t.text_primary))
        .when(!chosen, |el| {
            el.text_color(t.text_muted)
                .hover(move |s| s.bg(hover).text_color(lit))
                .active(move |s| s.bg(pressed).text_color(lit))
        })
        .children(mark)
        .child(label)
}

const SWITCH: &str = "switch";

// An on/off switch. `knob` is where its knob is, 0 off to 1 on (a spring in
// Fx::knob, or `on` as a number to just be there). Under the pointer its
// track changes shade, and pressed, its knob stretches towards where it
// will go; it travels there when the press lets go.
// A switch that can't be used (`enabled` false) does neither, and the
// keys pass it by. `label` names the setting it turns on and off.
// A switch as a whole row in a form: its words, the key that flips it when
// it has one, and the switch, with the row as what the keys stop at and
// the pointer lights. Padded out past the column's edges, so its fill has
// room around the label and the switch while the label stays in line with
// the fields above; the 6 px it pulls out sits inside dialog_body's 20 px
// padding, and nothing between clips, so the fill is never cut off. Not
// `usable`, it is drawn disabled and takes no keys; the caller adds a
// tooltip saying why. The caller adds what a click does.
#[allow(clippy::too_many_arguments)]
pub fn switch_row(
    id: impl Into<ElementId>,
    words: impl Into<SharedString>,
    name: &str,
    key: Option<&str>,
    on: bool,
    knob: f32,
    usable: bool,
    t: &Tokens,
) -> Stateful<Div> {
    let words: SharedString = words.into();
    let row = div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(S8))
        .h(px(H_INPUT))
        .px(px(S6))
        .mx(px(-S6))
        .rounded(px(R_SM))
        .typ(Type::Body)
        .text_color(if usable {
            t.text_primary
        } else {
            t.text_disabled
        })
        .child(div().flex_1().child(words))
        .children(key.map(|key| {
            if usable {
                keycap(key, t)
            } else {
                keycap_disabled(key, t)
            }
        }))
        // The row is what the keys stop at, so the switch in it is not.
        .child(
            switch(
                SharedString::from(format!("{name} switch")),
                name,
                on,
                knob,
                usable,
                t,
            )
            .tab_stop(false)
            .when(!usable, |el| el.opacity(0.4)),
        );
    if !usable {
        return row;
    }
    let (hover, pressed) = (t.hover, t.pressed);
    let toggled = if on { Toggled::True } else { Toggled::False };
    ringed(row, Role::Switch, name.to_string(), t)
        .aria_toggled(toggled)
        .cursor_pointer()
        .hover(move |s| s.bg(hover))
        .active(move |s| s.bg(pressed))
}

pub fn switch(
    id: impl Into<ElementId>,
    label: &str,
    on: bool,
    knob: f32,
    enabled: bool,
    t: &Tokens,
) -> Stateful<Div> {
    let knob = knob.clamp(0., 1.);
    // The track's color goes with the knob, not the moment you click: the
    // accent fades in over the off track as the knob travels, and the off
    // track's edge fades out. Under calm the knob is already at its end.
    let off_edge = BoxShadow {
        color: t.switch_off_edge.opacity(t.switch_off_edge.a * (1. - knob)),
        offset: point(px(0.), px(0.)),
        blur_radius: px(0.),
        // An edge, as thin as the borders.
        spread_radius: hairline(),
        inset: true,
    };
    let travel = SWITCH_W - 2. * S2 - SWITCH_KNOB;
    let (track_hover, off_hover) = (t.accent_hover, t.switch_off_hover);
    // Pressed, the knob is wider and travels less, so it stays in the track.
    let pressed_at = knob * (travel - SWITCH_PRESS);
    let el = div().id(id);
    let el = if enabled {
        // Mostly on, the track is the accent, so the ring keeps a gap from it.
        let mut shadow = ring((knob > 0.5).then_some(t.accent_fg), t);
        shadow.push(off_edge.clone());
        let toggled = if on { Toggled::True } else { Toggled::False };
        keyable(el, Role::Switch, label.to_string(), move |s| {
            s.shadow(shadow)
        })
        .aria_toggled(toggled)
    } else {
        el
    };
    el.group(SWITCH)
        .flex()
        .flex_none()
        .items_center()
        .w(px(SWITCH_W))
        .h(px(SWITCH_H))
        .px(px(S2))
        .relative()
        .rounded_full()
        .bg(t.switch_off)
        .shadow(vec![off_edge])
        .when(enabled, |el| {
            el.cursor_pointer().hover(move |s| s.bg(off_hover))
        })
        .child(
            div()
                .absolute()
                .top_0()
                .left_0()
                .w(px(SWITCH_W))
                .h(px(SWITCH_H))
                .rounded_full()
                .bg(t.accent)
                .opacity(knob)
                .when(enabled, |el| {
                    el.group_hover(SWITCH, move |s| s.bg(track_hover))
                }),
        )
        .child(
            div()
                .id("knob")
                .ml(px(knob * travel))
                .when(enabled, |el| {
                    el.group_active(SWITCH, move |s| {
                        s.ml(px(pressed_at)).w(px(SWITCH_KNOB + SWITCH_PRESS))
                    })
                })
                .h(px(SWITCH_KNOB))
                .w(px(SWITCH_KNOB))
                .rounded_full()
                .bg(t.switch_knob)
                .shadow(vec![BoxShadow {
                    color: t.switch_knob_shadow,
                    offset: point(px(0.), px(1.)),
                    blur_radius: px(2.),
                    spread_radius: px(0.),
                    inset: false,
                }]),
        )
}

// A tab, folder or pane being moved shows a closed hand, wherever it is.
// While a drag is on gpui takes the cursor from the drag alone and ignores
// each element's own, and the drag only exists once it has started, so
// each move handler calls this first.
pub fn grabbing(window: &mut Window, cx: &mut App) {
    if cx.active_drag_cursor_style() != Some(CursorStyle::ClosedHand) {
        cx.set_active_drag_cursor_style(CursorStyle::ClosedHand, window);
    }
}

// The group a row that ticks a checkbox joins (check_row), so the box
// lights under the pointer anywhere on the row and deepens as it is pressed.
pub const CHECK: &str = "check";

// A box to tick, filled with the accent once ticked. The row it sits in
// takes the click, so its label can be clicked too; in the CHECK group it
// answers the pointer.
pub fn checkbox(on: bool, t: &Tokens) -> Stateful<Div> {
    let check = icon("icons/check.svg", ICON_XS, t.accent_fg);
    let (lit, pressed, accent_hover) = (t.text_muted, t.pressed, t.accent_hover);
    div()
        .id("checkbox")
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(14.))
        .rounded(px(R_XS))
        .border_1()
        .when(on, |el| {
            el.bg(t.accent)
                .border_color(t.accent)
                .group_hover(CHECK, move |s| {
                    s.bg(accent_hover).border_color(accent_hover)
                })
                .child(check)
        })
        .when(!on, |el| {
            el.bg(t.bg_inset)
                .border_color(t.border_strong)
                .group_hover(CHECK, move |s| s.border_color(lit))
                .group_active(CHECK, move |s| s.bg(pressed).border_color(lit))
        })
}

// A checkbox with its label: a row that takes the click and the keys, and
// while it can be ticked, lights its box under the pointer.
pub fn check_row(
    el: Stateful<Div>,
    label: impl Into<SharedString>,
    on: bool,
    enabled: bool,
    t: &Tokens,
) -> Stateful<Div> {
    let ticked = if on { Toggled::True } else { Toggled::False };
    ringed(el, Role::CheckBox, label, t)
        .aria_toggled(ticked)
        .rounded(px(R_XS))
        .flex()
        .items_center()
        .gap(px(S8))
        .when(enabled, |el| el.group(CHECK).cursor_pointer())
        .child(checkbox(on, t))
}

pub fn tooltip(
    text: impl Into<SharedString>,
    keys: Option<&'static str>,
) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let text = text.into();
    move |window, cx| {
        let text = text.clone();
        let keys = keys.map(SharedString::from);
        tip_view(Tip { text, keys }, window, cx)
    }
}

// A tooltip with a key worked out when it was drawn.
pub fn tooltip_keyed(
    text: impl Into<SharedString>,
    combo: impl Into<SharedString>,
) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let (text, keys) = (text.into(), combo.into());
    move |window, cx| {
        let tip = Tip {
            text: text.clone(),
            keys: Some(keys.clone()),
        };
        tip_view(tip, window, cx)
    }
}

// A tooltip with the main key of a keys.rs action, looked up as it shows,
// so it is the key you have now. With none, it is only the text.
pub fn action_tooltip(
    text: impl Into<SharedString>,
    id: &'static str,
) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    looked_up_tooltip(text, id, keys::first)
}

// The same with the action's last key, for one whose last is the key other
// apps use: quit's ctrl+shift+q.
pub fn last_key_tooltip(
    text: impl Into<SharedString>,
    id: &'static str,
) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    looked_up_tooltip(text, id, keys::last)
}

fn looked_up_tooltip(
    text: impl Into<SharedString>,
    id: &'static str,
    look_up: fn(&str) -> Option<String>,
) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let text = text.into();
    move |window, cx| {
        let text = text.clone();
        let keys = look_up(id).map(SharedString::from);
        tip_view(Tip { text, keys }, window, cx)
    }
}

// How long the pointer rests on a control before its tooltip shows: none
// while another tooltip is up or for TOOLTIP_WARM after the last one went,
// else TOOLTIP_DELAY. gpui reads it when the control is drawn, and every
// tooltip that opens or closes draws the window again, so it is current.
pub fn tooltip_delay() -> Duration {
    if TIPS.with(|tips| tips.get().warm(Instant::now())) {
        Duration::ZERO
    } else {
        TOOLTIP_DELAY
    }
}

// How many tooltips are up, and when the last one went.
#[derive(Clone, Copy, Default, Debug)]
struct Tips {
    open: usize,
    closed: Option<Instant>,
}

impl Tips {
    fn warm(self, now: Instant) -> bool {
        self.open > 0
            || self
                .closed
                .is_some_and(|at| now.saturating_duration_since(at) < TOOLTIP_WARM)
    }
}

thread_local! {
    static TIPS: Cell<Tips> = Cell::new(Tips::default());
}

// A tooltip's view, counted while it is up. When it goes, the window is
// drawn once more as the warm spell ends, so the controls drawn during it
// stop opening theirs at once; nothing else waits on a clock.
fn tip_view<V: Render>(tip: V, window: &mut Window, cx: &mut App) -> AnyView {
    let view = cx.new(|_| tip);
    TIPS.with(|tips| {
        let mut now = tips.get();
        now.open += 1;
        tips.set(now);
    });
    let handle = window.window_handle();
    cx.observe_release(&view, move |_, cx| {
        TIPS.with(|tips| {
            let mut now = tips.get();
            now.open = now.open.saturating_sub(1);
            now.closed = Some(Instant::now());
            tips.set(now);
        });
        cx.spawn(async move |cx| {
            cx.background_executor().timer(TOOLTIP_WARM).await;
            handle.update(cx, |_, window, _| window.refresh()).ok();
        })
        .detach();
    })
    .detach();
    view.into()
}

struct Tip {
    text: SharedString,
    keys: Option<SharedString>,
}

// A tooltip with a line of text over a list in mono, one item a line: the
// files a row's change count is made of.
pub fn list_tooltip(
    text: impl Into<SharedString>,
    items: Vec<String>,
) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let text = text.into();
    let items: Vec<SharedString> = items.into_iter().map(SharedString::from).collect();
    move |window, cx| {
        let (text, items) = (text.clone(), items.clone());
        tip_view(ListTip { text, items }, window, cx)
    }
}

struct ListTip {
    text: SharedString,
    items: Vec<SharedString>,
}

// gpui hangs a tooltip from the pointer's tip; the box starts TOOLTIP_DROP
// below it, clear of the arrow. Where it would run off the window's foot,
// gpui puts it above the pointer instead, and the room is then above the
// box, where it covers nothing.
fn tip_place(tip: Div) -> Div {
    div().pt(px(TOOLTIP_DROP)).child(tip)
}

// A small floating surface like a menu's, not an inverted block, so a dark
// theme doesn't flash near-white under the pointer. The popover shadow's
// edge ring keeps it apart from the surface under it. Its text is the full
// text color, as a menu's lines are.
fn tip_surface(t: &Tokens, cx: &App) -> Div {
    div()
        .px(px(S8))
        .py(px(S4))
        .rounded(px(R_SM))
        .bg(t.overlay)
        .shadow(t.shadow(Elevation::Popover))
        .font_family(cx.theme().font_family.clone())
        .typ(Type::Small)
        .text_color(t.text_primary)
}

impl Render for ListTip {
    fn render(&mut self, _: &mut Window, cx: &mut Context<ListTip>) -> impl IntoElement {
        let t = theme::tokens(cx);
        tip_place(
            tip_surface(t, cx)
                .flex()
                .flex_col()
                .gap(px(S4))
                .py(px(S6))
                .child(self.text.clone())
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .typ(Type::Mono)
                        .text_color(t.text_muted)
                        .whitespace_nowrap()
                        .children(self.items.iter().cloned()),
                ),
        )
    }
}

impl Render for Tip {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Tip>) -> impl IntoElement {
        let t = theme::tokens(cx);
        tip_place(
            tip_surface(t, cx)
                .flex()
                .items_center()
                .gap(px(S8))
                .child(self.text.clone())
                .when_some(self.keys.clone(), |el, combo| el.child(keycap(&combo, t))),
        )
    }
}

// A number as people write it: 4,210.
pub fn grouped(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

// Shortens text in the middle so both ends stay readable, counting chars;
// used for paths in a fixed mono column.
pub fn middle(text: &str, max: usize) -> String {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= max {
        return text.to_string();
    }
    if max < 2 {
        return "…".repeat(max);
    }
    let tail = (max - 1) / 2;
    let head = max - 1 - tail;
    let mut out: String = chars[..head].iter().collect();
    out.push('…');
    out.extend(&chars[chars.len() - tail..]);
    out
}

// Keeps the end of the text, for full paths where the folder matters most.
pub fn start(text: &str, max: usize) -> String {
    let count = text.chars().count();
    if count <= max {
        return text.to_string();
    }
    let mut out = String::from("…");
    out.extend(text.chars().skip(count + 1 - max.max(1)));
    out
}

// A small button in a row that wraps, an optional mark before its label:
// a preset agent to add.
pub fn chip(
    id: impl Into<ElementId>,
    label: String,
    mark: Option<Div>,
    t: &Tokens,
) -> Stateful<Div> {
    chip_in(id, label, mark, false, t)
}

// A chip in the accent, for something kennel will do by itself: a tab
// that continues once its usage limit resets.
pub fn chip_lit(id: impl Into<ElementId>, label: String, t: &Tokens) -> Stateful<Div> {
    chip_in(id, label, None, true, t)
}

// A small quiet button whose content varies (a count, a keycap and a word,
// a link's words and title): 24 px tall, in the small type, lit under the
// pointer and when pressed. Callers add the children, the margins and what
// a click does. `label` is what a screen reader calls it.
pub fn ghost_sm(
    id: impl Into<ElementId>,
    role: Role,
    label: impl Into<SharedString>,
    t: &Tokens,
) -> Stateful<Div> {
    let (hover, pressed) = (t.hover, t.pressed);
    ringed(div().id(id), role, label, t)
        .flex()
        .flex_none()
        .items_center()
        .gap(px(S4))
        .h(px(H_ICON_BUTTON))
        .px(px(S6))
        .rounded(px(R_SM))
        .typ(Type::Small)
        .text_color(t.text_secondary)
        .cursor_pointer()
        .hover(move |s| s.bg(hover))
        .active(move |s| s.bg(pressed))
}

// A chip at ghost_sm's size, for one that sits in a row of small controls,
// like the library's folder filter. Its edge firms under the pointer as a
// chip's does.
pub fn chip_sm(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    t: &Tokens,
) -> Stateful<Div> {
    let (hover, strong) = (t.hover, t.border_strong);
    ghost_sm(id, Role::Button, label, t)
        .px(px(S8))
        .border_1()
        .border_color(t.border)
        .hover(move |s| s.bg(hover).border_color(strong))
}

fn chip_in(
    id: impl Into<ElementId>,
    label: String,
    mark: Option<Div>,
    lit: bool,
    t: &Tokens,
) -> Stateful<Div> {
    let (fill, fg, edge, hover, strong) = if lit {
        let soft = t.accent_soft;
        let edge = t.accent.opacity(0.35);
        (Some(soft), t.accent_text, edge, soft, t.accent.opacity(0.6))
    } else {
        (None, t.text_secondary, t.border, t.hover, t.border_strong)
    };
    let pressed = t.pressed;
    ringed(div().id(id), Role::Button, label.clone(), t)
        .flex()
        .items_center()
        .gap(px(S6))
        .h(px(H_BUTTON_MD))
        .px(px(S10))
        .rounded(px(R_SM))
        .border_1()
        .border_color(edge)
        .when_some(fill, |el, fill| el.bg(fill))
        .typ(Type::Small)
        .text_color(fg)
        .cursor_pointer()
        .hover(move |s| s.bg(hover).border_color(strong))
        .active(move |s| s.bg(pressed))
        .children(mark)
        .child(label)
}

// One step of a stepper, a segment tall, inside a well like a segmented
// control's: the terminal font's minus and plus. `label` says what a step
// does, for screen readers ("Smaller").
pub fn step_button(
    id: impl Into<ElementId>,
    path: impl Into<SharedString>,
    label: &str,
    enabled: bool,
    t: &Tokens,
) -> Stateful<Div> {
    let (hover, pressed) = (t.hover, t.pressed);
    let color = if enabled {
        t.text_secondary
    } else {
        t.text_disabled
    };
    let el = div().id(id);
    let el = if enabled {
        ringed(el, Role::Button, label.to_string(), t)
    } else {
        el
    };
    el.flex()
        .items_center()
        .justify_center()
        .size(px(H_SEGMENT))
        .rounded(px(R_SM))
        .when(enabled, |el| {
            el.cursor_pointer()
                .hover(move |s| s.bg(hover))
                .active(move |s| s.bg(pressed))
        })
        .child(icon(path, ICON, color))
}

#[cfg(test)]
mod tests {
    use super::{Named, Tips, button_order, key_joiner, middle, split_keys, start, title_cut};
    use crate::ui::style::TOOLTIP_WARM;
    use crate::ui::style::px;
    use gpui_kit::{Element, InteractiveElement, Role, accesskit, div};
    use std::time::{Duration, Instant};

    // What an element would hand the accessibility tree: its role and the
    // node gpui fills in. The tree itself can't be read in a test, since
    // gpui's test window never turns accessibility on (a11y_init does
    // nothing there), but each element's part of it can.
    fn node(el: &impl Element) -> (Option<Role>, accesskit::Node) {
        let mut node = accesskit::Node::new(Role::Unknown);
        el.write_a11y_info(&mut node);
        (el.a11y_role(), node)
    }

    #[test]
    fn a_list_box_a_group_and_an_option_carry_their_role_and_name() {
        let (role, list) = node(&div().id("list").list_box("Sessions"));
        assert_eq!(role, Some(Role::ListBox));
        assert_eq!(list.label(), Some("Sessions"));

        let (role, group) = node(&div().id("row").named_group("Font size"));
        assert_eq!(role, Some(Role::Group));
        assert_eq!(group.label(), Some("Font size"));

        let (role, picked) = node(&div().id("a").option(true));
        assert_eq!(role, Some(Role::ListBoxOption));
        assert_eq!(picked.is_selected(), Some(true));
        let (_, other) = node(&div().id("b").option(false));
        assert_eq!(other.is_selected(), Some(false));
    }

    // The chosen row of a list stands out from every plane a list sits on,
    // the sidebar's, the pane's and a palette's, and the words on it still
    // read, in every theme.
    #[test]
    fn a_lifted_row_shows_and_its_words_read_in_every_theme() {
        use crate::ui::color::{contrast, over};
        use crate::ui::palettes::PALETTES;
        for p in PALETTES {
            let t = crate::ui::theme::derive(p, None);
            let id = p.id;
            for under in [t.bg_chrome, t.bg_pane, t.overlay] {
                let pill = over(t.selected, under);
                assert!(contrast(pill, under) > 1.1, "{id}: pill melts");
                let words = contrast(t.text_primary, pill);
                assert!(words >= 4.5, "{id}: name {words:.2}");
                // Held to 3:1, the bar for secondary text on a fill.
                let marks = contrast(t.text_muted, pill);
                assert!(marks >= 3., "{id}: marks {marks:.2}");
            }
        }
    }

    #[test]
    fn a_list_row_is_an_option_of_its_list() {
        let t = crate::ui::theme::derived("kennel");
        let (role, row) = node(&super::row("r", true, 30., t));
        assert_eq!(role, Some(Role::ListBoxOption));
        assert_eq!(row.is_selected(), Some(true));
    }

    #[test]
    fn a_sheet_footers_main_button_goes_where_the_system_puts_it() {
        assert_eq!(button_order(vec!["Back", "Keep"], false), ["Back", "Keep"]);
        assert_eq!(button_order(vec!["Back", "Keep"], true), ["Keep", "Back"]);
        assert_eq!(button_order(vec!["Copy"], true), ["Copy"]);
    }

    #[test]
    fn a_long_sheet_title_is_cut_and_a_short_one_is_not() {
        let sheet = px(960.);
        assert!(!title_cut("Undo changes in api", sheet));
        assert!(title_cut(
            &format!("Undo changes in {}", "a very long session title ".repeat(4)),
            sheet
        ));
        // The same title fits a full sheet and not one in a narrow window.
        let title = "Race: rewrite the parser so errors carry spans";
        assert!(!title_cut(title, sheet));
        assert!(title_cut(title, px(480.)));
    }

    #[test]
    fn keys_written_out_keep_their_pluses_and_mac_glyphs_stay_together() {
        assert_eq!(key_joiner("alt+shift+k"), "+");
        assert_eq!(key_joiner("ctrl++"), "+");
        assert_eq!(key_joiner("f2"), "+");
        assert_eq!(key_joiner("⇧⌘K"), "");
        assert_eq!(key_joiner("⇧⌘ down"), "");
    }

    #[test]
    fn truncation_keeps_the_ends() {
        assert_eq!(middle("~/Coding/psdlift", 20), "~/Coding/psdlift");
        assert_eq!(middle("~/C/iitj/operating-systems", 12), "~/C/ii…stems");
        assert_eq!(start("~/Coding/Open Source/ghostty", 10), "…e/ghostty");
        assert_eq!(
            start("~/Coding/Open Source/ghostty", 10).chars().count(),
            10
        );
        assert_eq!(start("abc", 10), "abc");
    }

    #[test]
    fn combos_split_into_their_keys() {
        assert_eq!(split_keys("alt+shift+k"), ["alt", "shift", "k"]);
        assert_eq!(split_keys("ctrl+-"), ["ctrl", "-"]);
        assert_eq!(split_keys("ctrl+="), ["ctrl", "="]);
        assert_eq!(split_keys("ctrl++"), ["ctrl", "+"]);
        assert_eq!(split_keys("enter"), ["enter"]);
        assert_eq!(split_keys("ctrl+1–9"), ["ctrl", "1–9"]);
        // A Mac label keeps its glyphs together, and an arrow is a word.
        assert_eq!(split_keys("⇧⌘T"), ["⇧⌘", "T"]);
        assert_eq!(split_keys("⌘+"), ["⌘", "+"]);
        assert_eq!(split_keys("⇧⌘ down"), ["⇧⌘", "down"]);
        assert_eq!(split_keys("⌘1–9"), ["⌘", "1–9"]);
        assert_eq!(split_keys("↩"), ["↩"]);
    }

    #[test]
    fn tooltips_open_at_once_only_while_one_is_up_or_just_went() {
        let now = Instant::now();
        assert!(!Tips::default().warm(now), "the first waits");
        let up = Tips {
            open: 1,
            closed: None,
        };
        assert!(up.warm(now), "the next one, from a tooltip that is up");
        let just = Tips {
            open: 0,
            closed: Some(now),
        };
        assert!(just.warm(now + TOOLTIP_WARM - Duration::from_millis(1)));
        assert!(
            !just.warm(now + TOOLTIP_WARM),
            "cold again once the spell ends"
        );
    }
}
