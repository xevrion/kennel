// The pieces every surface is built from: buttons, keycaps, inputs, rows,
// surfaces, badges and the rest. A view that needs something new adds it
// here rather than drawing its own, so the app keeps one look.

use gpui_kit::assets::IconNamed;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::{ActiveTheme, IconName};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use super::fx::{self, Laid, Rect, SlideKey};
use super::style::px;
use super::style::{
    DISABLED, EMPTY_WELL, H_BADGE, H_CTRL_LG, H_CTRL_MD, H_CTRL_SM, H_CTRL_XS, H_FIELD_TOGGLE,
    H_FOOTER_ACTIONS, H_ICON_BUTTON, H_INPUT, H_INPUT_INNER, H_KEYCAP, H_MENU_LINE, H_POPUP_LIST,
    H_SEARCH, H_SECTION, H_SEGMENT, H_SEGMENTED, H_SWITCH_ROW, ICON, ICON_EMPTY, ICON_LG, ICON_SM,
    ICON_XS, R_AREA, R_CHECK, R_KEYCAP, R_LG, R_PILL, R_POPOVER, R_SEGMENT, R_SM, R_XS, S2, S4, S6,
    S8, S10, S12, S16, SWITCH_H, SWITCH_KNOB, SWITCH_W, Type, TypeExt, W_EMPTY_LINE, design,
    hairline,
};
pub use super::style::{TOOLTIP_DELAY, TOOLTIP_DELAY_STATUS};
use super::style::{TOOLTIP_DROP, TOOLTIP_WARM, W_TOOLTIP};
use super::theme::{self, Elevation, Tokens};
use crate::actions::CONTROL;
use crate::keys;
use kennel::text::fit;

// What a button is for. Primary is the one filled action of a surface;
// Secondary sits beside it, raised off the surface by its edge; Ghost is
// everything quiet, its label lifting to the full text color under the
// pointer; Danger stays soft, a step deeper under the pointer, and goes solid
// only as the answer enter gives (the confirm dialog's).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Primary,
    Secondary,
    Ghost,
    Danger,
}

// The four steps every button, icon button, chip and field toggle comes in:
// extra small inside a field, small in chrome (the sidebar, the pane's
// header, chips), medium in dialogs, popovers, rows and forms, and large on
// the pane's cards.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Size {
    Xs,
    Sm,
    Md,
    Lg,
}

// One step's height, padding each side, gap between icon and label, label
// type and icon size.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Ladder {
    pub height: f32,
    pub pad: f32,
    pub gap: f32,
    pub text: Type,
    pub icon: f32,
}

impl Size {
    pub fn ladder(self) -> Ladder {
        let (height, pad, gap, text, icon) = match self {
            Size::Xs => (H_CTRL_XS, S8, S4, Type::Label, ICON_SM),
            Size::Sm => (H_CTRL_SM, S10, S6, Type::Control, ICON),
            Size::Md => (H_CTRL_MD, S12, S6, Type::Control, ICON),
            Size::Lg => (H_CTRL_LG, S16, S8, Type::BodyStrong, ICON_LG),
        };
        Ladder {
            height,
            pad,
            gap,
            text,
            icon,
        }
    }
}

// The color a badge or a progress bar speaks in.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tone {
    Neutral,
    // Fainter than Neutral, for a figure that is old: a bar that says what
    // was, not what is.
    Quiet,
    Accent,
    Ok,
    Warn,
    Danger,
}

impl Tone {
    // Fill and text.
    fn colors(self, t: &Tokens) -> (Hsla, Hsla) {
        match self {
            Tone::Neutral => (t.fill_rest, t.text_secondary),
            Tone::Quiet => (t.fill_rest, t.text_secondary),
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
            Tone::Quiet => t.text_placeholder,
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

// A ring `by` px wide hugging an element's edge, outside it or, `inside`,
// within it.
fn spread(color: Hsla, by: f32, inside: bool) -> BoxShadow {
    BoxShadow {
        color,
        offset: point(px(0.), px(0.)),
        blur_radius: px(0.),
        spread_radius: px(by),
        inset: inside,
    }
}

// The keyboard's ring: 2 px hugging the control, with no gap. Round a
// filled accent control, which the ring's own color would melt into, its
// first pixel is a line in the control's text color, so 2 px of ring still
// stand out past it (theme.rs tests both against every theme).
pub fn ring(gap: Option<Hsla>, t: &Tokens) -> Vec<BoxShadow> {
    // Drawn in order, so the gap goes last, over the inside of the ring.
    match gap {
        Some(gap) => vec![spread(t.focus_ring, S2 + 1., false), spread(gap, 1., false)],
        None => vec![spread(t.focus_ring, S2, false)],
    }
}

// The same ring drawn inside an element: for a control whose face sits
// 2 px in from where it takes the pointer (icon_button), the ring fills
// that margin, so it hugs the face as the ring above hugs a button, and
// round a clear face (ringed) it is the face's outline.
fn ring_inside(t: &Tokens) -> Vec<BoxShadow> {
    vec![spread(t.focus_ring, S2, true)]
}

// The ring round a face with fill `fill`: ring() hugging it outside when
// the fill is solid, and ring_inside() when it is clear or see-through,
// where a shadow spread under it would show through and fill the face.
fn ring_round(fill: Option<Hsla>, gap: Option<Hsla>, t: &Tokens) -> Vec<BoxShadow> {
    match fill {
        Some(fill) if fill.a >= 1. => ring(gap, t),
        _ => ring_inside(t),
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

// keyable with only the ring, for a control with a clear or faint face
// (a segment, a ghost button, a row): drawn inside its edge. GPUI paints a
// shadow under the element's own fill, so ring()'s spread would show
// through a clear face and fill all of it, and the words on it would sink
// into the ring's color. Inside, the ring lies over the face as an outline
// and never fills.
pub fn ringed(
    el: Stateful<Div>,
    role: Role,
    label: impl Into<SharedString>,
    t: &Tokens,
) -> Stateful<Div> {
    let shadow = ring_inside(t);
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

// A filter at the top of a sheet's list (the keys, settings): a field with
// the search icon.
pub fn filter_field(state: &Entity<InputState>, label: &str, focused: bool, t: &Tokens) -> Div {
    input_frame(t, focused)
        .child(icon(IconName::Search.path(), ICON_SM, t.text_muted))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(bare_input(state, label, Type::Body, H_INPUT_INNER)),
        )
}

// A field's edge: raised off the surface by the edge ring, and focused, a
// one-pixel ring of the focus color hugging it, in the key window only. No
// glow and no border swap, so nothing round it moves or changes size.
pub fn field_shadow(focused: bool, t: &Tokens) -> Vec<BoxShadow> {
    let mut layers = t.shadow(Elevation::Raised);
    if focused && in_key_window() {
        layers.push(spread(t.focus_ring, 1., false));
    }
    layers
}

// The frame around a bare_input: a pill on the field plane with the edge of
// anything raised, its focused ring only in the key window. Its 1 px border
// is clear, there for a caller to color (danger, for a value that won't do)
// without the text moving. Its text is Body.
pub fn input_frame(t: &Tokens, focused: bool) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(S6))
        .h(px(H_INPUT))
        .px(px(S12))
        .rounded(px(R_SM))
        .bg(t.field)
        .border_1()
        .border_color(transparent_black())
        .shadow(field_shadow(focused, t))
        .typ(Type::Body)
        .text_color(t.text_primary)
}

// An input_frame round a value that won't do: a one-pixel ring in the
// danger color takes the focus ring's place, in any window, since it says
// what is wrong rather than where the keys are. The error line under the
// field says why; nothing round the field moves.
pub fn input_frame_failed(t: &Tokens, focused: bool, failed: bool) -> Div {
    if !failed {
        return input_frame(t, focused);
    }
    let mut layers = t.shadow(Elevation::Raised);
    layers.push(spread(t.danger, 1., false));
    input_frame(t, false).shadow(layers)
}

// An input_frame for text over more than one line (the composer, a brief):
// as tall as its text, with corners a pill would cut off.
pub fn area_frame(t: &Tokens, focused: bool) -> Div {
    input_frame(t, focused).h_auto().rounded(px(R_AREA))
}

// The keys in a combo: "Alt+Shift+K" is Alt, Shift, K, and a Mac's "⇧⌘
// Down" is ⇧⌘ and Down, which draws as an arrow.
fn split_keys(combo: &str) -> Vec<&str> {
    keys::label_parts(combo)
}

// One key inside a cap: arrows are drawn, never typed as glyphs. An svg
// takes no color from its parent, so the cap's text color is passed in.
fn key_face(key: &str, color: Hsla) -> AnyElement {
    match arrow_icon(key) {
        Some(path) => svg()
            .path(path)
            .size(px(ICON_XS))
            .flex_none()
            .text_color(color)
            .into_any_element(),
        None => key.to_string().into_any_element(),
    }
}

// The icon an arrow key draws as. Labels write them Up and Down, and the
// keys a surface names itself up and down, so case doesn't count.
fn arrow_icon(key: &str) -> Option<&'static str> {
    match key.to_ascii_lowercase().as_str() {
        "up" => Some("icons/arrow-up.svg"),
        "down" => Some("icons/arrow-down.svg"),
        "left" => Some("icons/arrow-left.svg"),
        "right" => Some("icons/arrow-right.svg"),
        _ => None,
    }
}

// The parts of a combo as it is written in one chip, and what goes between
// them: "Alt+Shift+K" is Alt, Shift and K joined by its pluses, and a Mac's
// "⇧⌘T" is ⇧⌘ and T with nothing between, one run of glyphs.
fn combo_parts(combo: &str) -> (Vec<&str>, &'static str) {
    (split_keys(combo), key_joiner(combo))
}

// A combo's keys in one line, in the color given: no box, arrows drawn.
fn combo_run(combo: &str, color: Hsla) -> Div {
    let (parts, joiner) = combo_parts(combo);
    let mut run = div().flex().flex_none().items_center().text_color(color);
    for (i, part) in parts.into_iter().enumerate() {
        if i > 0 && !joiner.is_empty() {
            run = run.child(joiner);
        }
        run = run.child(key_face(part, color));
    }
    run
}

// One chip: a small quiet fill and no border, at least as wide as it is
// tall, its keys in the label type.
fn cap_face(key: AnyElement, fill: Option<Hsla>, text: Hsla, role: Type) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .gap(px(S4))
        .h(px(H_KEYCAP))
        .min_w(px(H_KEYCAP))
        .px(px(S6))
        .rounded(px(R_KEYCAP))
        .whitespace_nowrap()
        .when_some(fill, |el, fill| el.bg(fill))
        .typ(role)
        .text_color(text)
        .child(key)
}

// The one key chip: a whole combo in one quiet chip ("⇧⌘T", "Ctrl+Shift+K"),
// never a box per key, so a list of them reads as a column of short words.
// No combo, as for an action keys.json took every key from, draws nothing.
fn cap(combo: &str, fill: Option<Hsla>, text: Hsla) -> Div {
    if combo.is_empty() {
        return div().flex().flex_none();
    }
    cap_face(
        combo_run(combo, text).into_any_element(),
        fill,
        text,
        Type::Label,
    )
}

// "Alt+Shift+K" draws one chip with the three keys in it.
pub fn keycap(combo: &str, t: &Tokens) -> Div {
    cap(combo, Some(t.hover), t.text_secondary)
}

// The chip of something that can't be used now: no face, dimmed like its
// label.
pub fn keycap_disabled(combo: &str, t: &Tokens) -> Div {
    cap(combo, None, t.text_disabled)
}

// The same as keycap; most call sites read better as keys.
pub fn keys(combo: &str, t: &Tokens) -> Div {
    keycap(combo, t)
}

// A combo as plain text, the way native menus show keys at a line's right
// end: no box, Small in text_muted, arrows still drawn. "Alt+Shift+K" keeps
// its pluses and a Mac's "⇧⌘K" stays one run of glyphs.
pub fn key_text(combo: &str, color: Hsla) -> Div {
    combo_run(combo, color).typ(Type::Small)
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

// A keyboard hint's label over a terminal's text: one cap filled with the
// accent, so the text under it never shows through, its letters in mono
// like the grid they sit on.
pub fn keycap_label(label: &str, t: &Tokens) -> Div {
    cap_face(
        label.to_string().into_any_element(),
        Some(t.accent),
        t.accent_fg,
        Type::MonoSmall,
    )
}

// Keys pressed one after another, in one chip: "⌘T → ⇧⌘B". The arrow
// between is a muted glyph, apart from an arrow key, which is drawn in the
// keys' own tone.
pub fn chord(combos: &[&str], t: &Tokens) -> Div {
    let mut run = div().flex().flex_none().items_center().gap(px(S4));
    for (i, combo) in combos.iter().enumerate() {
        if i > 0 {
            run = run.child(div().text_color(t.text_muted).child(THEN_ARROW));
        }
        run = run.child(combo_run(combo, t.text_secondary));
    }
    cap_face(
        run.into_any_element(),
        Some(t.hover),
        t.text_secondary,
        Type::Label,
    )
}

// Arrow keys under one set of modifiers, as the panes' alt+shift with each
// arrow: the modifiers as written once and the arrows after them, or None
// when the combos differ in more than their arrow.
fn shared_arrows<'a>(combos: &[&'a str]) -> Option<(String, Vec<&'a str>)> {
    let arrow = |key: &str| arrow_icon(key).is_some();
    let (first, joiner) = combo_parts(combos.first()?);
    let (last, mods) = first.split_last()?;
    if combos.len() < 2 || mods.is_empty() || !arrow(last) {
        return None;
    }
    let mut arrows = Vec::new();
    for combo in combos {
        let (parts, own) = combo_parts(combo);
        let (key, rest) = parts.split_last()?;
        if own != joiner || rest != mods || !arrow(key) {
            return None;
        }
        arrows.push(*key);
    }
    Some((format!("{}{joiner}", mods.join(joiner)), arrows))
}

// The arrows a line's keys share their modifiers for, in one chip
// ("⌥⌘ ← → ↑ ↓"), so four keys read as one; None when they don't.
pub fn arrows_chip(combos: &[&str], t: &Tokens) -> Option<Div> {
    let (mods, arrows) = shared_arrows(combos)?;
    let color = t.text_secondary;
    let run = div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(S2))
        .child(mods)
        .children(arrows.into_iter().map(|key| key_face(key, color)));
    Some(cap_face(
        run.into_any_element(),
        Some(t.hover),
        color,
        Type::Label,
    ))
}

// What a chord's chip puts between its keys.
const THEN_ARROW: &str = "→";

// About how wide arrows_chip draws these combos, for the same tests.
#[cfg(test)]
pub fn arrows_chip_width(combos: &[&str]) -> Option<f32> {
    use super::style::small_width;
    let (mods, arrows) = shared_arrows(combos)?;
    let mods: f32 = mods
        .chars()
        .map(|c| {
            if c.is_ascii() {
                small_width(&c.to_string())
            } else {
                super::theme::WIDEST_LABEL
            }
        })
        .sum();
    let n = arrows.len() as f32;
    Some(mods + n * (ICON_XS + S2) + 2. * S6)
}

// About how wide a chip is drawn, before layout, for the key sheet's tests:
// "⌘T then ⇧⌘B" is a chord's one chip. A Mac's glyphs count as the widest
// letters, and an arrow key as its icon.
#[cfg(test)]
pub fn chip_width(shown: &str) -> f32 {
    use super::style::small_width;
    use super::theme::WIDEST_LABEL;
    let run = |combo: &str| -> f32 {
        let (parts, joiner) = combo_parts(combo);
        let joins = parts.len().saturating_sub(1) as f32 * small_width(joiner);
        let keys: f32 = parts
            .iter()
            .map(|part| match *part {
                "up" | "down" | "left" | "right" => ICON_XS,
                part => part
                    .chars()
                    .map(|c| {
                        if c.is_ascii() {
                            small_width(&c.to_string())
                        } else {
                            WIDEST_LABEL
                        }
                    })
                    .sum(),
            })
            .sum();
        joins + keys
    };
    let steps: Vec<&str> = shown.split(" then ").collect();
    let arrows = (steps.len() - 1) as f32 * (small_width(THEN_ARROW) + 2. * S4);
    let inner = steps.into_iter().map(run).sum::<f32>() + arrows;
    (inner + 2. * S6).max(H_KEYCAP)
}

// A key and what it does, beside a field or under an empty state: quiet
// text, the key a step brighter, never a keycap (those are for tooltips
// and the key sheet).
pub fn hint(combo: &str, label: &'static str, t: &Tokens) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(S4))
        .typ(Type::Small)
        .text_color(t.text_muted)
        .child(key_text(combo, t.text_secondary))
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
                note: None,
            };
            tip_view(tip, window, cx)
        })
        .tooltip_show_delay(tooltip_delay())
}

// A medium button, the size of dialogs, popovers and forms.
pub fn button(id: impl Into<ElementId>, label: &str, kind: Kind, t: &Tokens) -> Stateful<Div> {
    button_with(id, label, kind, Size::Md, false, t)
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
// choice): a danger button goes solid for it, as the answer enter gives.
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

// A button that does nothing now, like "Nothing to clear": the whole button
// at half strength, and no hover, so it never looks like it would answer.
pub fn button_off(
    id: impl Into<ElementId>,
    label: &str,
    kind: Kind,
    size: Size,
    t: &Tokens,
) -> Stateful<Div> {
    button_in(id, label, kind, size, false, false, t)
}

// How a kind of button is drawn: its fill, label and shadow at rest, and its
// fill and label under the pointer.
struct Face {
    fill: Option<Hsla>,
    text: Hsla,
    shadow: Vec<BoxShadow>,
    hover: Hsla,
    hover_text: Hsla,
}

fn face(kind: Kind, solid: bool, t: &Tokens) -> Face {
    match kind {
        Kind::Primary => Face {
            fill: Some(t.accent),
            text: t.accent_fg,
            shadow: Vec::new(),
            hover: t.accent_hover,
            hover_text: t.accent_fg,
        },
        Kind::Secondary => Face {
            fill: Some(t.raised),
            text: t.text_primary,
            shadow: t.shadow(Elevation::Raised),
            hover: t.raised.blend(t.hover),
            hover_text: t.text_primary,
        },
        Kind::Ghost => Face {
            fill: None,
            text: t.text_muted,
            shadow: Vec::new(),
            hover: t.track,
            hover_text: t.text_primary,
        },
        Kind::Danger if solid => Face {
            fill: Some(t.danger),
            text: t.danger_fg,
            shadow: Vec::new(),
            hover: t.danger,
            hover_text: t.danger_fg,
        },
        Kind::Danger => Face {
            fill: Some(t.danger_soft),
            text: t.danger_text,
            shadow: Vec::new(),
            hover: t.danger_hover,
            hover_text: t.danger_text,
        },
    }
}

// A pill on the size ladder. The arrow stays the arrow over it, as over the
// system's own buttons, and a press draws nothing of its own: the click
// shows in what it does.
fn button_in(
    id: impl Into<ElementId>,
    label: &str,
    kind: Kind,
    size: Size,
    focused: bool,
    enabled: bool,
    t: &Tokens,
) -> Stateful<Div> {
    let step = size.ladder();
    let solid = kind == Kind::Danger && focused;
    // A main or danger button that can't be used yet is the plain button at
    // half strength: half of the accent or the red over the surface reads
    // as a muddy color of its own rather than as off.
    let face = match (enabled, kind) {
        (false, Kind::Primary | Kind::Danger) => face(Kind::Secondary, false, t),
        _ => face(kind, solid, t),
    };
    // The ring follows the face's own layers, so a raised button keeps its
    // edge with the keys on it.
    let gap = (kind == Kind::Primary || solid).then_some(face.text);
    let mut with_keys = ring_round(face.fill, gap, t);
    with_keys.extend(face.shadow.iter().cloned());
    let el = div().id(id);
    let el = if enabled {
        keyable(el, Role::Button, label.to_string(), move |s| {
            s.shadow(with_keys)
        })
    } else {
        el
    };
    let (hover, hover_text) = (face.hover, face.hover_text);
    el.group(BUTTON)
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .gap(px(step.gap))
        .h(px(step.height))
        .px(px(step.pad))
        .rounded(px(R_SM))
        .typ(step.text)
        .text_color(face.text)
        .when_some(face.fill, |el, fill| el.bg(fill))
        .shadow(face.shadow)
        .when(enabled, |el| {
            el.hover(move |s| s.bg(hover).text_color(hover_text))
        })
        .when(!enabled, |el| el.opacity(DISABLED))
        .child(label.to_string())
}

// A button's tooltip naming the key that also presses it: the label, then
// the key. A key that keys.json took away leaves none.
fn key_tip(
    label: &str,
    combo: &str,
) -> Option<impl Fn(&mut Window, &mut App) -> AnyView + 'static> {
    if combo.is_empty() {
        return None;
    }
    let (text, keys) = (
        SharedString::from(label.to_string()),
        SharedString::from(combo.to_string()),
    );
    Some(move |_: &mut Window, cx: &mut App| {
        let (text, keys) = (text.clone(), Some(keys.clone()));
        cx.new(|_| Tip {
            text,
            keys,
            note: None,
        })
        .into()
    })
}

// key_button_with for an answer that can't be given yet: at half strength
// like any button that can't be used. Its key is left out: the caller's
// tooltip says why it waits.
pub fn key_button_off(
    id: impl Into<ElementId>,
    label: &str,
    _combo: &str,
    kind: Kind,
    size: Size,
    t: &Tokens,
) -> Stateful<Div> {
    button_in(id, label, kind, size, false, false, t)
}

// A button with a key that also presses it, which its tooltip names: keys
// show in tooltips and menus, never inside the button.
pub fn key_button(
    id: impl Into<ElementId>,
    label: &str,
    combo: &str,
    kind: Kind,
    t: &Tokens,
) -> Stateful<Div> {
    key_button_with(id, label, combo, kind, Size::Md, false, t)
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
    let button = button_with(id, label, kind, size, focused, t);
    match key_tip(label, combo) {
        Some(tip) => button.tooltip(tip).tooltip_show_delay(tooltip_delay()),
        None => button,
    }
}

// Dialog titles carry themselves with size and weight: 17 px semibold in
// the brightest tone, over 14 px text, so the question is read first.
pub fn dialog_title(text: impl Into<SharedString>, t: &Tokens) -> Div {
    let text: SharedString = text.into();
    div()
        .typ(Type::Dialog)
        .text_color(t.text_primary)
        .child(text)
}

// The line under a dialog's title, read rather than scanned.
pub fn dialog_description(text: impl Into<SharedString>, t: &Tokens) -> Div {
    let text: SharedString = text.into();
    div()
        .mt(px(S6))
        .typ(Type::Reading)
        .text_color(t.text_secondary)
        .child(text)
}

// The top of every sheet and palette that isn't a search: its icon and
// title, 48 px tall like a palette's search row, so they all start the same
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

// About the average advance of Type::Title's semibold 16 px, so a title
// the row cuts short is one the tooltip shows whole.
const TITLE_AVG: f32 = 8.8;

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

// A small quiet word after a name, "Current" or a folder's name: the label
// type in the secondary tone on the faint fill, or accent_fg on a faint
// wash of itself once the row is lit.
pub fn quiet_tag(text: impl Into<SharedString>, lit: bool, t: &Tokens) -> Div {
    let text: SharedString = text.into();
    let (fill, fg) = match lit {
        true => (t.accent_fg.opacity(0.18), t.accent_fg),
        false => (t.fill_rest, t.text_secondary),
    };
    div()
        .flex()
        .flex_none()
        .items_center()
        .h(px(H_BADGE))
        .px(px(S8))
        .rounded_full()
        .bg(fill)
        .typ(Type::Label)
        .text_color(fg)
        .whitespace_nowrap()
        .overflow_hidden()
        .child(text)
}

// The keyboard focus ring drawn over an element with corners of `radius`
// (R_SM round a button): 2 px hugging its edge, with no gap, as ring()
// draws it round an unfilled face. Round a filled button, button_ring.
pub fn focus_ring(radius: f32, t: &Tokens) -> Div {
    focus_ring_at(radius, S2, t.focus_ring)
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

// The keys' ring for a button that is drawn separately from it, as confirm's
// answers and the key changer's reset are: the same ring keyable() gives a
// button, so a filled face (Primary, or Danger made solid by `focused`) gets
// a 1 px line in its label's color between it and the ring, which would
// otherwise run into a fill of the same accent.
pub fn button_ring(kind: Kind, focused: bool, t: &Tokens) -> Div {
    let solid = kind == Kind::Danger && focused;
    let face = face(kind, solid, t);
    if !ring_needs_line(kind, focused) {
        return focus_ring(R_SM, t);
    }
    // An absolute child sits inside its parent's border, so the line hugs
    // the face and the ring sits 1 px out from it, as ring()'s shadows do.
    focus_ring_at(R_SM, S2 + 1., t.focus_ring).child(
        div()
            .absolute()
            .inset_0()
            .rounded(px(R_SM))
            .border_1()
            .border_color(face.text),
    )
}

// Whether a button's face is filled, so its ring needs button_ring's line.
fn ring_needs_line(kind: Kind, focused: bool) -> bool {
    kind == Kind::Primary || (kind == Kind::Danger && focused)
}

// A round button with only an icon: a small step's 28 px face and 16 px
// icon (icon_button_sized for the others) inside a hit area 2 px bigger
// each way, so a near miss still lands. Quiet at rest, its face fills and
// its icon lifts to the full text color under the pointer, together. `label`
// is what a screen reader calls it, as its tooltip would.
pub fn icon_button(
    id: impl Into<ElementId>,
    path: impl Into<SharedString>,
    label: &str,
    t: &Tokens,
) -> Stateful<Div> {
    icon_button_in(id, path, label, Size::Sm, t.text_muted, t)
}

pub fn icon_button_sized(
    id: impl Into<ElementId>,
    path: impl Into<SharedString>,
    label: &str,
    size: Size,
    t: &Tokens,
) -> Stateful<Div> {
    icon_button_in(id, path, label, size, t.text_muted, t)
}

// A button on a bar: the pane's header and the sidebar's top and bottom.
// The small step's face with the bars' 18 px icon, in a 32 px hit area, so
// the few buttons there read at a glance.
pub fn icon_button_bar(
    id: impl Into<ElementId>,
    path: impl Into<SharedString>,
    label: &str,
    t: &Tokens,
) -> Stateful<Div> {
    icon_button_tinted(id, path, label, t.text_secondary, t)
}

// The same with the icon in `rest` until the pointer comes, like the
// sidebar header's while the window is in the background.
pub fn icon_button_tinted(
    id: impl Into<ElementId>,
    path: impl Into<SharedString>,
    label: &str,
    rest: Hsla,
    t: &Tokens,
) -> Stateful<Div> {
    icon_button_glyph(id, path, label, Size::Sm, ICON_LG, rest, t)
}

// An icon button that keeps its place but shows only while the pointer is
// over `group` (what it belongs to, like a toast) or the keys are on it,
// when it also wears the ring: a close button that waits in its corner, so
// nothing moves when it appears.
pub fn icon_button_revealed(
    id: impl Into<ElementId>,
    path: impl Into<SharedString>,
    label: &str,
    size: Size,
    group: &'static str,
    t: &Tokens,
) -> Stateful<Div> {
    let shadow = ring_inside(t);
    icon_button_in(id, path, label, size, t.text_muted, t)
        .opacity(0.)
        .group_hover(group, |s| s.opacity(1.))
        .when(in_key_window(), |el| {
            el.focus_visible(move |s| s.opacity(1.).shadow(shadow))
        })
}

// An icon button's face is square: as wide as its step is tall.
fn icon_face(size: Size) -> (f32, f32) {
    let step = size.ladder();
    (step.height, step.icon)
}

fn icon_button_in(
    id: impl Into<ElementId>,
    path: impl Into<SharedString>,
    label: &str,
    size: Size,
    rest: Hsla,
    t: &Tokens,
) -> Stateful<Div> {
    let glyph = icon_face(size).1;
    icon_button_glyph(id, path, label, size, glyph, rest, t)
}

fn icon_button_glyph(
    id: impl Into<ElementId>,
    path: impl Into<SharedString>,
    label: &str,
    size: Size,
    glyph: f32,
    rest: Hsla,
    t: &Tokens,
) -> Stateful<Div> {
    let face = icon_face(size).0;
    icon_button_face(
        id,
        path,
        label,
        face,
        glyph,
        (rest, t.track, t.text_primary),
        t,
    )
}

// The icon at rest, the face's fill under the pointer, and the icon there.
fn icon_button_face(
    id: impl Into<ElementId>,
    path: impl Into<SharedString>,
    label: &str,
    face: f32,
    glyph: f32,
    (rest, hover, lit): (Hsla, Hsla, Hsla),
    t: &Tokens,
) -> Stateful<Div> {
    // The ring fills the hit area's margin, so it hugs the face.
    let shadow = ring_inside(t);
    keyable(div().id(id), Role::Button, label.to_string(), move |s| {
        s.shadow(shadow)
    })
    .rounded(px(R_SM))
    .group(ICON_BUTTON)
    .flex()
    .flex_none()
    .items_center()
    .justify_center()
    .size(px(face + 2. * S2))
    .p(px(S2))
    // A press on the button is not also a press on what holds it, such
    // as the header that drags the window.
    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
    .child(
        div()
            .id("face")
            .flex()
            .items_center()
            .justify_center()
            .size(px(face))
            .rounded(px(R_SM))
            .group_hover(ICON_BUTTON, move |s| s.bg(hover))
            .child(icon(path, glyph, rest).group_hover(ICON_BUTTON, move |s| s.text_color(lit))),
    )
}

// A small button inside a field that turns a way of reading it on and off,
// as find's "Aa" for matching case: the extra small step. `glyph` is its
// face, in mono; `label` is what a screen reader and its tooltip call it.
// Lit in the accent while on, quiet while off until the pointer comes.
pub fn field_toggle(
    id: impl Into<ElementId>,
    glyph: &'static str,
    label: &str,
    on: bool,
    t: &Tokens,
) -> Stateful<Div> {
    let (hover, lit) = (t.track, t.text_primary);
    let toggled = if on { Toggled::True } else { Toggled::False };
    ringed(div().id(id), Role::Button, label.to_string(), t)
        .aria_toggled(toggled)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(H_FIELD_TOGGLE))
        .rounded(px(R_SM))
        .typ(Type::MonoSmall)
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .when(on, |el| el.bg(t.accent_soft).text_color(t.accent_text))
        .when(!on, |el| {
            el.text_color(t.text_muted)
                .hover(move |s| s.bg(hover).text_color(lit))
        })
        .child(glyph)
}

// A window button kennel draws where the compositor leaves them to it: a
// 24 px circle with a faint fill even at rest, as the desktop's own are on
// GNOME, in the 28 px hit area of an icon button. The keys reach it like
// any button, and its ring fills the hit area's margin round the face.
pub fn caption_button(
    id: impl Into<ElementId>,
    path: impl Into<SharedString>,
    label: impl Into<SharedString>,
    t: &Tokens,
) -> Stateful<Div> {
    let rest = t.fill_rest;
    let (hover, lit) = (rest.blend(t.hover), t.text_primary);
    let shadow = ring_inside(t);
    keyable(div().id(id), Role::Button, label, move |s| s.shadow(shadow))
        .group(ICON_BUTTON)
        .rounded(px(R_SM))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(H_ICON_BUTTON + 2. * S2))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
        .child(
            div()
                .id("face")
                .flex()
                .items_center()
                .justify_center()
                .size(px(H_ICON_BUTTON))
                .rounded(px(R_SM))
                .bg(rest)
                .group_hover(ICON_BUTTON, move |s| s.bg(hover))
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
    let el = row_face(id, height, hover).option(selected);
    if selected { lift(el, t) } else { el }
}

// A row that is never chosen, on a wash of its own (a tab waiting on you
// keeps the sidebar's warm one, `plane` the color it lies on): the
// pointer's fill lies over the wash rather than in its place.
pub fn washed_row(
    id: impl Into<ElementId>,
    wash: Hsla,
    plane: Hsla,
    height: f32,
    t: &Tokens,
) -> Stateful<Div> {
    let fill = plane.blend(wash);
    row_face(id, height, fill.blend(t.hover))
        .option(false)
        .bg(fill)
}

fn row_face(id: impl Into<ElementId>, height: f32, hover: Hsla) -> Stateful<Div> {
    div()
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

    // A list whose items can hold others, as the sidebar's folders hold
    // tabs, named like a list box.
    fn tree(self, name: impl Into<SharedString>) -> Self {
        self.role(Role::Tree).aria_label(name)
    }

    // An item of a tree, `level` deep from 1 at the top; the selected one is
    // read as focused, as an option is. A folder adds aria_expanded.
    fn tree_item(self, selected: bool, level: usize) -> Self {
        let el = (self.role(Role::TreeItem))
            .aria_selected(selected)
            .aria_level(level);
        if selected {
            el.aria_active_descendant()
        } else {
            el
        }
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
        .rounded(px(R_POPOVER))
        .bg(t.overlay)
        .shadow(t.shadow(Elevation::Popover))
        .overflow_hidden()
}

// The palettes (the session picker, the quick switcher, the inbox): the
// popover's frame, its radius, edge, top light and shade, with no padding,
// since their rows bring their own. One frame for everything that floats
// and lists, over the scrim or not.
pub fn palette_surface(t: &Tokens) -> Div {
    div()
        .relative()
        .flex()
        .flex_col()
        .rounded(px(R_POPOVER))
        .bg(t.overlay)
        .shadow(t.shadow(Elevation::Popover))
        .overflow_hidden()
}

// Dialogs, help and settings: level 3, no padding.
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

// What waits on you at a sidebar row's end, the waiting time, a limit stop
// or "Braked": a warn badge a step shorter than the name's line, so it sits
// inside that line and the row's height and baselines stay.
pub fn warn_pill(text: impl Into<SharedString>, t: &Tokens) -> Div {
    let (_, line, _) = Type::Small.metrics();
    badge(text, Tone::Warn, t)
        .text_color(t.warn_pill_text)
        .h(px(line))
        .px(px(S4))
        .rounded(px(R_XS))
}

// A pill in the tone's soft fill with its text in the tone, in the label
// type: a count or a tag is words, not machine text.
fn badge_face(tone: Tone, t: &Tokens) -> Div {
    let (fill, fg) = tone.colors(t);
    div()
        .flex()
        .flex_none()
        .items_center()
        .h(px(H_BADGE))
        .px(px(S8))
        .rounded_full()
        .bg(fill)
        .typ(Type::Label)
        .text_color(fg)
}

const BADGE: &str = "badge";

// A badge that takes a click, like a palette's search scope. Hover lays the
// usual fill over the tone's own, so every tone answers the pointer the
// same way.
pub fn badge_button(
    id: impl Into<ElementId>,
    text: impl Into<SharedString>,
    tone: Tone,
    t: &Tokens,
) -> Stateful<Div> {
    let text: SharedString = text.into();
    named_badge_button(id, text.clone(), text, tone, t)
}

// The same with `label` for a screen reader, when the text alone doesn't
// say what a click does.
pub fn named_badge_button(
    id: impl Into<ElementId>,
    text: impl Into<SharedString>,
    label: impl Into<SharedString>,
    tone: Tone,
    t: &Tokens,
) -> Stateful<Div> {
    let text: SharedString = text.into();
    let hover = t.hover;
    ringed(badge_face(tone, t).id(id), Role::Button, label.into(), t)
        .group(BADGE)
        .relative()
        .child(
            div()
                .id("face")
                .absolute()
                .inset_0()
                .rounded_full()
                .group_hover(BADGE, move |s| s.bg(hover)),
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
    let hover = t.hover;
    let (_, fg) = tone.colors(t);
    ringed(badge_face(tone, t).id(id), Role::Button, label.into(), t)
        .group(BADGE)
        .relative()
        .gap(px(S4))
        .child(
            div()
                .id("face")
                .absolute()
                .inset_0()
                .rounded_full()
                .group_hover(BADGE, move |s| s.bg(hover)),
        )
        .child(div().relative().child(text.into()))
        .child(icon(IconName::Close.path(), ICON_XS, fg).relative())
}

// A thin bar, `fraction` of it filled.
pub fn progress(fraction: f32, tone: Tone, t: &Tokens) -> Div {
    progress_bar(fraction, tone, S4, t)
}

// The same at `height`: H_BAR for a usage limit's line in the usage
// popover.
pub fn progress_bar(fraction: f32, tone: Tone, height: f32, t: &Tokens) -> Div {
    let fraction = if fraction.is_finite() {
        fraction.clamp(0., 1.)
    } else {
        0.
    };
    div()
        .flex_none()
        .w_full()
        .h(px(height))
        .rounded(px(R_PILL))
        // The recessed groove a value fills, like a segment's.
        .bg(t.track)
        .overflow_hidden()
        .child(
            div()
                .h_full()
                .w(relative(fraction))
                .rounded(px(R_PILL))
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
// Its icon sits in a soft round well, the title is 16 px semibold and the
// line 14 px, with room between them, so an empty place reads as calm and
// meant, not as a list that failed to draw. The line wraps at W_EMPTY_LINE,
// so a wide sheet doesn't stretch it into one long row.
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
        .child(empty_well(t).child(icon(path, ICON_EMPTY, t.text_muted)))
        .child(empty_title(title, t))
        .when(!line.is_empty(), |el| el.child(empty_line(line, t)))
}

// The round well an empty state's icon sits in, also holding the spinner
// while a list loads, so the title lands in the same place either way. A
// hairline ring around it, drawn outside its box so nothing below moves,
// gives an empty place a mark of its own rather than a lone glyph.
pub fn empty_well(t: &Tokens) -> Div {
    div()
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(EMPTY_WELL))
        .rounded_full()
        .bg(t.fill_rest)
        .child(
            div()
                .absolute()
                .top(px(-S8))
                .left(px(-S8))
                .size(px(EMPTY_WELL + 2. * S8))
                .rounded_full()
                .border_1()
                .border_color(t.border_subtle),
        )
}

pub fn empty_title(title: impl Into<SharedString>, t: &Tokens) -> Div {
    let title: SharedString = title.into();
    div()
        .mt(px(S16))
        .max_w(px(W_EMPTY_LINE))
        .typ(Type::Title)
        .text_color(t.text_primary)
        .child(title)
}

pub fn empty_line(line: impl Into<SharedString>, t: &Tokens) -> Div {
    let line: SharedString = line.into();
    div()
        .mt(px(S6))
        .max_w(px(W_EMPTY_LINE))
        .typ(Type::Reading)
        .text_color(t.text_secondary)
        .child(line)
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
    // A focus handle for each segment (Fx::stops), and the segment that
    // has the keys while its ring shows.
    pub stops: Vec<FocusHandle>,
    pub ring: Option<usize>,
    pub me: EntityId,
}

// The recessed groove a segmented control, a stepper or the new tab
// dialog's run choice sits in: the track plane, 2 px round what it holds,
// a pill unless the caller gives it corners (a grid of choices).
pub fn track_well(well: Div, t: &Tokens) -> Div {
    well.p(px(S2)).rounded(px(R_SEGMENT)).bg(t.track)
}

// The segmented control: its segments side by side, wrapping onto more rows
// when they run out of room, with one thumb that glides to the chosen one.
// Wrapped (as last laid out), the well is one rounded rectangle with a
// single row's pill radius on its corners, rather than going round as a
// whole, which would cut into its rows. Its sides between the rows, and a
// shorter last row's end, stay straight.
pub fn segmented(items: impl IntoIterator<Item = Stateful<Div>>, slide: &Slide, t: &Tokens) -> Div {
    let well = div().flex().flex_wrap().flex_none().min_h(px(H_SEGMENTED));
    let wrapped = wraps(slide.laid.borrow().get(&slide.key).map(Vec::as_slice));
    slid_in(well, items, slide, true, t)
        .gap(px(S2))
        .when(wrapped, |el| el.rounded(px(H_SEGMENT / 2. + S2)))
}

// Whether segments laid out at `rects` took more than one row.
fn wraps(rects: Option<&[Rect]>) -> bool {
    rects.is_some_and(|rects| rects.iter().any(|r| r.y > 0.5))
}

// Fills `well`, a grid like the new tab dialog's run choice, with segments
// and the thumb under the chosen one, in a track_well with the corners the
// caller gives it. The thumb's corners are a segment's, R_SM.
pub fn slid(
    well: Div,
    items: impl IntoIterator<Item = Stateful<Div>>,
    slide: &Slide,
    t: &Tokens,
) -> Div {
    slid_in(well, items, slide, false, t)
}

fn slid_in(
    well: Div,
    items: impl IntoIterator<Item = Stateful<Div>>,
    slide: &Slide,
    pill: bool,
    t: &Tokens,
) -> Div {
    let lifted = knob(pill, t);
    let items: Vec<Stateful<Div>> = items.into_iter().collect();
    let stops = Rc::new(slide.stops.clone());
    // One tab stop for the whole control, on the chosen segment (the first
    // while none is), as a radio group has: the arrows move between the
    // segments and space or enter picks one, as on the system's own.
    let count = items.len();
    let stop = slide.chosen.filter(|&c| c < count).unwrap_or(0);
    let items = items.into_iter().enumerate().map(|(i, item)| {
        // Before the first layout there is nowhere to glide from, so the
        // chosen segment is lifted where it stands, as the thumb would
        // draw it.
        let item = if slide.at.is_none() && slide.chosen == Some(i) {
            lifted(item)
        } else {
            item
        };
        let Some(handle) = stops.get(i) else {
            return item;
        };
        let stops = stops.clone();
        // The ring goes round the segment, over the track, rather than
        // inside it (ringed), where it would lie on the chosen one's knob.
        item.track_focus(&handle.clone().tab_stop(i == stop))
            .focus_visible(|s| s)
            .relative()
            .when(slide.ring == Some(i), |el| el.child(focus_ring(R_SM, t)))
            .on_key_down(move |event, window, cx| {
                // Only the segments drawn this frame: a control that just
                // lost some still has their handles until it is laid out.
                if let Some(to) = segment_step(&event.keystroke, i, count.min(stops.len())) {
                    window.focus(&stops[to], cx);
                    cx.stop_propagation();
                }
            })
    });
    let thumb = slide.at.map(|at| {
        knob(pill, t)(
            div()
                .absolute()
                .left(px(S2 + at.x))
                .top(px(S2 + at.y))
                .w(px(at.w))
                .h(px(at.h)),
        )
    });
    let drawn = thumb.is_some();
    let (key, laid, me) = (slide.key, slide.laid.clone(), slide.me);
    track_well(well, t)
        .when(!pill, |el| el.rounded(px(R_SEGMENT)))
        .relative()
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

// The segment the arrows take the keys to from segment `at` of `count`:
// left and right step along them, stopping at the ends, and home and end
// go to the first and the last.
fn segment_step(key: &Keystroke, at: usize, count: usize) -> Option<usize> {
    if key.modifiers.modified() || count == 0 {
        return None;
    }
    let to = match key.key.as_str() {
        "left" => at.saturating_sub(1),
        "right" => (at + 1).min(count - 1),
        "home" => 0,
        "end" => count - 1,
        _ => return None,
    };
    Some(to)
}

// The chosen segment's knob, lifted out of the track: the knob plane with
// its rim (knob_edge, which shows on the groove in every theme) and the
// shade along its foot. A pill in a pill well, a segment's corners in a
// grid.
fn knob<E: Styled>(_pill: bool, t: &Tokens) -> impl Fn(E) -> E {
    let mut shadow = t.shadow(Elevation::Inset);
    if let Some(rim) = shadow.first_mut() {
        rim.color = t.knob_edge;
    }
    let fill = t.knob;
    move |el| {
        // Inside a well with S2 of padding, so its corner is the well's
        // R_SEGMENT less that, the same R_SM a grid's cell has.
        el.bg(fill).shadow(shadow.clone()).rounded(px(R_SM))
    }
}

// One segment, the small step. The chosen one reads in the primary text
// over the knob; the others show a fill under the pointer. Every segment
// keeps one weight: a bolder chosen one would be wider, and picking would
// move the segments beside it under the gliding knob.
pub fn segment(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    mark: Option<AnyElement>,
    chosen: bool,
    t: &Tokens,
) -> Stateful<Div> {
    let (hover, lit) = (t.hover, t.text_primary);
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
        .px(px(S12))
        .rounded(px(R_SM))
        .typ(Type::Control)
        .when(chosen, |el| el.text_color(t.text_primary))
        .when(!chosen, |el| {
            el.text_color(t.text_muted)
                .hover(move |s| s.bg(hover).text_color(lit))
        })
        .children(mark)
        .child(label)
}

const SWITCH: &str = "switch";

// An on/off switch. `knob` is where its knob is, 0 off to 1 on (a spring in
// Fx::knob, or `on` as a number to just be there). Under the pointer its
// track changes shade; the knob travels when the click lands, a short slide
// as the system's own switches make, and a press alone moves nothing.
// A switch that can't be used (`enabled` false) is at half strength, takes
// no pointer and the keys pass it by. `label` names the setting it turns on
// and off.
// A switch as a whole row in a form: its words and the switch, with the row
// as what the keys stop at and the pointer lights. The key that flips it,
// when it has one, is in the row's tooltip. Padded out past the column's edges, so its fill has
// room around the label and the switch while the label stays in line with
// the fields above; the 8 px it pulls out sits inside dialog_body's 24 px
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
        .gap(px(S12))
        .h(px(H_SWITCH_ROW))
        .px(px(S8))
        .mx(px(-S8))
        .rounded(px(R_SM))
        .typ(Type::Body)
        .text_color(t.text_primary)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .when(!usable, |el| el.opacity(DISABLED))
                .child(words),
        )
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
            .tab_stop(false),
        );
    if !usable {
        return row;
    }
    let hover = t.hover;
    let toggled = if on { Toggled::True } else { Toggled::False };
    let row = ringed(row, Role::Switch, name.to_string(), t)
        .aria_toggled(toggled)
        .hover(move |s| s.bg(hover));
    match key.and_then(|key| key_tip(name, key)) {
        Some(tip) => row.tooltip(tip).tooltip_show_delay(tooltip_delay()),
        None => row,
    }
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
    // on color fades in over the off track as the knob travels, and the off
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
    // The on color is laid over the off track as the knob's share, in the
    // track's own fill rather than a layer on it, so the keys' ring, drawn
    // inside the track's edge, lies over the fill and under nothing.
    let (on_track, on_hover) = switch_on(t);
    let toward = |off: Hsla, on: Hsla| super::color::layered(on.opacity(on.a * knob), off);
    let (rest, hover) = (
        toward(t.switch_off, on_track),
        toward(t.switch_off_hover, on_hover),
    );
    let el = div().id(id);
    let el = if enabled {
        let mut shadow = vec![off_edge.clone()];
        shadow.extend(switch_ring(knob > 0.5, t));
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
        .rounded_full()
        .bg(rest)
        .shadow(vec![off_edge])
        .when(enabled, |el| el.hover(move |s| s.bg(hover)))
        .when(!enabled, |el| el.opacity(DISABLED))
        .child(
            div()
                .id("knob")
                .ml(px(knob * travel))
                .size(px(SWITCH_KNOB))
                .rounded_full()
                .bg(t.switch_knob)
                .shadow(t.shadow(Elevation::Raised)),
        )
}

// The keys' ring round a switch. Off, it is the track's outline, 2 px
// inside its edge, where the knob never goes: drawn outside, it would show
// through the off track's faint fill and fill all of it. On, the track is
// solid, and an outline inside it could melt into it (the accent) or be
// hard to tell from it (the text color), so the ring hugs it from outside,
// with a gap in accent_fg between where the track is the accent, as round
// a filled accent button.
fn switch_ring(on: bool, t: &Tokens) -> Vec<BoxShadow> {
    match (on, accent_waits(t)) {
        (false, _) => ring_inside(t),
        (true, false) => ring(Some(t.accent_fg), t),
        (true, true) => ring(None, t),
    }
}

// An on switch's track and its shade under the pointer: the accent, as
// the systems' own switches are, except where the accent is the waiting
// color (kennel's porchlight, where the marker turns to the text color):
// there a row of on switches would read as a row of things waiting on
// you, so the track is the text color, part way, with the white knob
// still standing out on it.
fn switch_on(t: &Tokens) -> (Hsla, Hsla) {
    if !accent_waits(t) {
        return (t.accent, t.accent_hover);
    }
    // Solid, laid over the raised plane switches sit on, so the keys'
    // ring can hug it from outside without showing through it.
    let share = if t.dark { 0.6 } else { 0.75 };
    let solid = |share: f32| super::color::over(t.text_primary.opacity(share), t.bg_elevated);
    (solid(share), solid(share + 0.1))
}

// A ticked box's fill and its shade under the pointer. Unlike a switch's
// track there is no white knob to stand out on it, so the text color goes
// in full, and the tick cut out of it reads in every theme.
fn check_fill(t: &Tokens) -> (Hsla, Hsla) {
    if accent_waits(t) {
        (t.text_primary, t.text_primary.opacity(0.85))
    } else {
        (t.accent, t.accent_hover)
    }
}

// The tick on a ticked checkbox: accent_fg on the accent, and the plane's
// own color on the text color, so it reads as a cut-out.
fn check_ink(t: &Tokens) -> Hsla {
    if accent_waits(t) {
        t.bg_elevated
    } else {
        t.accent_fg
    }
}

// Whether the theme's accent is the waiting color's hue: theme.rs then
// gives the marker the text color in its place.
fn accent_waits(t: &Tokens) -> bool {
    t.marker != t.accent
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
// lights under the pointer anywhere on the row.
pub const CHECK: &str = "check";

// A box to tick, filled with the accent once ticked, or with the text color
// where the accent says waiting, as an on switch is (switch_on). The row it sits in
// takes the click, so its label can be clicked too; in the CHECK group its
// edge firms to the text color under the pointer.
pub fn checkbox(on: bool, t: &Tokens) -> Stateful<Div> {
    let (fill, accent_hover) = check_fill(t);
    let check = icon("icons/check.svg", ICON_XS, check_ink(t));
    let lit = t.text_secondary;
    div()
        .id("checkbox")
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(H_KEYCAP))
        .rounded(px(R_CHECK))
        .border_1()
        .when(on, |el| {
            el.bg(fill)
                .border_color(fill)
                .group_hover(CHECK, move |s| {
                    s.bg(accent_hover).border_color(accent_hover)
                })
                .child(check)
        })
        .when(!on, |el| {
            el.bg(t.field)
                .border_color(t.border_strong)
                .group_hover(CHECK, move |s| s.border_color(lit))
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
    // Padded out past its box and words, so ringed's ring, drawn inside
    // the row, clears the box. Not taken back with a negative margin:
    // inside a row sized by what it holds, that throws the row's width off
    // and pushes what follows out of place.
    ringed(el, Role::CheckBox, label, t)
        .aria_toggled(ticked)
        .px(px(S4))
        .py(px(S2))
        .rounded(px(R_SM))
        .flex()
        .items_center()
        .gap(px(S8))
        .when(enabled, |el| el.group(CHECK))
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
        tip_view(
            Tip {
                text,
                keys,
                note: None,
            },
            window,
            cx,
        )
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
            note: None,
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

// An action's tooltip with a muted line under its text: "Right-click for
// a new folder" under + in the sidebar.
pub fn action_tooltip_noted(
    text: impl Into<SharedString>,
    id: &'static str,
    note: impl Into<SharedString>,
) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let (text, note) = (text.into(), note.into());
    move |window, cx| {
        let tip = Tip {
            text: text.clone(),
            keys: keys::first(id).map(SharedString::from),
            note: Some(note.clone()),
        };
        tip_view(tip, window, cx)
    }
}

// The same without a key: a tab's full name over the folder it works in.
pub fn tooltip_noted(
    text: impl Into<SharedString>,
    note: impl Into<SharedString>,
) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let (text, note) = (text.into(), note.into());
    move |window, cx| {
        let tip = Tip {
            text: text.clone(),
            keys: None,
            note: Some(note.clone()),
        };
        tip_view(tip, window, cx)
    }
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
        tip_view(
            Tip {
                text,
                keys,
                note: None,
            },
            window,
            cx,
        )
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

// When the last tooltip went. Only that warms the next one: counting the
// tooltips that are up kept the count above zero whenever a tooltip's view
// was built and never shown or dropped late, and then every tooltip in the
// app opened at once, on the first hover.
#[derive(Clone, Copy, Default, Debug)]
struct Tips {
    closed: Option<Instant>,
}

impl Tips {
    fn warm(self, now: Instant) -> bool {
        self.closed
            .is_some_and(|at| now.saturating_duration_since(at) < TOOLTIP_WARM)
    }
}

thread_local! {
    static TIPS: Cell<Tips> = Cell::new(Tips::default());
}

// A tooltip's view. When it goes, the window is
// drawn once more as the warm spell ends, so the controls drawn during it
// stop opening theirs at once; nothing else waits on a clock.
fn tip_view<V: Render>(tip: V, window: &mut Window, cx: &mut App) -> AnyView {
    let view = cx.new(|_| tip);
    let handle = window.window_handle();
    cx.observe_release(&view, move |_, cx| {
        TIPS.with(|tips| {
            tips.set(Tips {
                closed: Some(Instant::now()),
            });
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
    // A muted line under the text, for what the pointer can do besides a
    // click.
    note: Option<SharedString>,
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
// A tooltip's type; its key is centered on the first line of it.
const TIP_TYPE: Type = Type::Small;

fn tip_surface(t: &Tokens, cx: &App) -> Div {
    div()
        .px(px(S8))
        .py(px(S4))
        .rounded(px(R_SM))
        .bg(t.overlay)
        .shadow(t.shadow(Elevation::Popover))
        .font_family(cx.theme().font_family.clone())
        .typ(TIP_TYPE)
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
        // A long line (a toast's whole text, a path) wraps instead of
        // running the box across the window. The row is laid out from the
        // top and the key centered on the first line, so it stays on that
        // line's right however many lines follow.
        let nudge = px((TIP_TYPE.metrics().1 - H_KEYCAP) / 2.);
        tip_place(
            tip_surface(t, cx)
                .flex()
                .items_start()
                .gap(px(S8))
                .max_w(px(W_TOOLTIP))
                .child(
                    div()
                        .min_w_0()
                        .child(self.text.clone())
                        .when_some(self.note.clone(), |el, note| {
                            el.child(div().text_color(t.text_muted).child(note))
                        }),
                )
                .when_some(self.keys.clone(), |el, combo| {
                    el.child(keycap(&combo, t).flex_none().my(nudge))
                }),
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
// a link's words and title): a pill on the small step, in the small type,
// lit under the pointer. Callers add the children, the margins and what a
// click does. `label` is what a screen reader calls it.
pub fn ghost_sm(
    id: impl Into<ElementId>,
    role: Role,
    label: impl Into<SharedString>,
    t: &Tokens,
) -> Stateful<Div> {
    let hover = t.hover;
    let step = Size::Sm.ladder();
    ringed(div().id(id), role, label, t)
        .flex()
        .flex_none()
        .items_center()
        .gap(px(step.gap))
        .h(px(step.height))
        .px(px(S6))
        .rounded(px(R_SM))
        .typ(Type::Small)
        .text_color(t.text_secondary)
        .hover(move |s| s.bg(hover))
}

// A toggle with words that sits by a search field and says what the field
// searches, like the library's "Search inside": quiet at rest, lit in the
// accent's soft fill while on, and `icon_path` before its words. A click
// flips it; the caller says what that does.
pub fn scope_toggle(
    id: impl Into<ElementId>,
    icon_path: impl Into<SharedString>,
    label: &'static str,
    on: bool,
    t: &Tokens,
) -> Stateful<Div> {
    let toggled = if on { Toggled::True } else { Toggled::False };
    let (fill, fg, hover) = if on {
        (Some(t.accent_soft), t.accent_text, t.picked_hover)
    } else {
        (None, t.text_secondary, t.hover)
    };
    let step = Size::Sm.ladder();
    ringed(div().id(id), Role::Button, label, t)
        .aria_toggled(toggled)
        .flex()
        .flex_none()
        .items_center()
        .gap(px(step.gap))
        .h(px(step.height))
        .px(px(step.pad))
        .rounded(px(R_SM))
        .typ(step.text)
        .text_color(fg)
        .when_some(fill, |el, fill| el.bg(fill))
        .hover(move |s| s.bg(hover))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(icon(icon_path, step.icon, fg))
        .child(label)
}

// A row of buttons joined in one raised pill as tall as a medium button
// (small parts in its 2 px), with a hairline between them, for a few
// actions on one thing that belong together (the library's copies of a
// session): one control to the eye instead of a run of loose words. Each
// part is a group_part.
pub fn button_group(parts: impl IntoIterator<Item = Stateful<Div>>, t: &Tokens) -> Div {
    let mut row = div()
        .flex()
        .flex_none()
        .items_center()
        .p(px(S2))
        .rounded(px(R_SEGMENT))
        .bg(t.raised)
        .shadow(t.shadow(Elevation::Raised));
    for (n, part) in parts.into_iter().enumerate() {
        if n > 0 {
            row = row.child(div().flex_none().w(hairline()).h(px(ICON_SM)).bg(t.divider));
        }
        row = row.child(part);
    }
    row
}

// One part of a button_group: `text` on the small step, lit under the
// pointer, named `label` for screen readers and its tooltip, which can say
// more than the few words on it ("Copy id" over "Id").
pub fn group_part(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    text: impl Into<SharedString>,
    t: &Tokens,
) -> Stateful<Div> {
    let text: SharedString = text.into();
    let (hover, lit) = (t.raised.blend(t.hover), t.text_primary);
    let step = Size::Sm.ladder();
    ringed(div().id(id), Role::Button, label, t)
        .flex()
        .flex_none()
        .items_center()
        .h(px(step.height))
        .px(px(step.pad))
        .rounded(px(R_SM))
        .typ(step.text)
        .text_color(t.text_secondary)
        .hover(move |s| s.bg(hover).text_color(lit))
        .child(text)
}

// A chip at ghost_sm's size, for one that sits in a row of small controls,
// like the library's folder filter: raised like a secondary button.
pub fn chip_sm(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    t: &Tokens,
) -> Stateful<Div> {
    let hover = t.raised.blend(t.hover);
    let step = Size::Sm.ladder();
    let (shadow, with_keys) = raised_shadow(t);
    keyable(div().id(id), Role::Button, label, move |s| {
        s.shadow(with_keys)
    })
    .flex()
    .flex_none()
    .items_center()
    .gap(px(step.gap))
    .h(px(step.height))
    .px(px(step.pad))
    .rounded_full()
    .bg(t.raised)
    .shadow(shadow)
    .typ(Type::Small)
    .text_color(t.text_secondary)
    .hover(move |s| s.bg(hover))
}

// A raised pill a surface lays out itself, like the workspace button in
// the sidebar's foot: the raised plane, its shadow joined to the keyboard's
// ring, and the hover a secondary button has.
pub fn raised_pill(
    id: impl Into<ElementId>,
    role: Role,
    label: impl Into<SharedString>,
    t: &Tokens,
) -> Stateful<Div> {
    let hover = t.raised.blend(t.hover);
    let (shadow, with_keys) = raised_shadow(t);
    keyable(div().id(id), role, label, move |s| s.shadow(with_keys))
        .rounded(px(R_SM))
        .bg(t.raised)
        .shadow(shadow)
        .hover(move |s| s.bg(hover))
}

// A raised control's shadow, and the same with the keyboard's ring.
fn raised_shadow(t: &Tokens) -> (Vec<BoxShadow>, Vec<BoxShadow>) {
    let shadow = t.shadow(Elevation::Raised);
    let mut with_keys = ring(None, t);
    with_keys.extend(shadow.iter().cloned());
    (shadow, with_keys)
}

// A chip is a pill on the small step: raised like a secondary button, or
// in the accent's soft fill when lit.
fn chip_in(
    id: impl Into<ElementId>,
    label: String,
    mark: Option<Div>,
    lit: bool,
    t: &Tokens,
) -> Stateful<Div> {
    let step = Size::Sm.ladder();
    let (raised, with_keys) = raised_shadow(t);
    let (fill, fg, shadow, hover) = if lit {
        (t.accent_soft, t.accent_text, Vec::new(), t.picked_hover)
    } else {
        (t.raised, t.text_secondary, raised, t.raised.blend(t.hover))
    };
    let with_keys = if lit {
        ring_round(Some(fill), None, t)
    } else {
        with_keys
    };
    keyable(div().id(id), Role::Button, label.clone(), move |s| {
        s.shadow(with_keys)
    })
    .flex()
    .items_center()
    .gap(px(step.gap))
    .h(px(step.height))
    .px(px(step.pad))
    .rounded_full()
    .bg(fill)
    .shadow(shadow)
    .typ(Type::Small)
    .text_color(fg)
    .hover(move |s| s.bg(hover))
    .children(mark)
    .child(label)
}

// A pop-up button, for a choice among more than a segmented control holds
// (the terminal's font): the choice it holds, cut off at its end, and the
// up and down arrows that say a list opens from it, on the raised plane
// like a secondary button, `width` wide. `label` names it for screen
// readers; `open` says whether its list is showing. The caller opens the
// list on the press, as the system's own pop-up buttons do.
pub fn popup_button(
    id: impl Into<ElementId>,
    label: &str,
    value: impl Into<SharedString>,
    open: bool,
    width: f32,
    t: &Tokens,
) -> Stateful<Div> {
    let value: SharedString = value.into();
    let step = Size::Md.ladder();
    let hover = t.raised.blend(t.hover);
    let (shadow, with_keys) = raised_shadow(t);
    keyable(div().id(id), Role::ComboBox, label.to_string(), move |s| {
        s.shadow(with_keys)
    })
    .aria_expanded(open)
    .flex()
    .flex_none()
    .items_center()
    .gap(px(step.gap))
    .w(px(width))
    .h(px(step.height))
    .pl(px(S12))
    .pr(px(S8))
    .rounded(px(R_SM))
    .bg(if open { hover } else { t.raised })
    .shadow(shadow)
    .typ(Type::Body)
    .text_color(t.text_primary)
    .hover(move |s| s.bg(hover))
    .child(div().flex_1().min_w_0().truncate().child(value))
    .child(icon("icons/chevrons-up-down.svg", ICON_SM, t.text_muted))
}

// The list a pop-up button opens: a popover `width` wide that scrolls once
// it is H_POPUP_LIST tall. `label` names it for screen readers. The caller
// adds the lines (popup_line) and places it.
pub fn popup_list(
    id: impl Into<ElementId>,
    label: &str,
    width: f32,
    scroll: &ScrollHandle,
    t: &Tokens,
) -> Stateful<Div> {
    popover_surface(t)
        .id(id)
        .list_box(label.to_string())
        .w(px(width))
        .max_h(px(H_POPUP_LIST))
        .overflow_y_scroll()
        .track_scroll(scroll)
        .occlude()
}

// One line of a pop-up button's list, a menu line tall: a check in its
// slot by the choice held, and lit where the keys or the pointer are, with
// a list's lifted fill (lift), never the accent, which says waiting in
// kennel's own theme.
pub fn popup_line(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    chosen: bool,
    lit: bool,
    t: &Tokens,
) -> Stateful<Div> {
    let text = popup_ink(t);
    let check = div()
        .flex()
        .flex_none()
        .justify_center()
        .w(px(ICON_SM))
        .when(chosen, |el| {
            el.child(icon("icons/check.svg", ICON_SM, text))
        });
    popup_line_led(id, label, chosen, lit, check, t)
}

// The color a pop-up line's words and marks are drawn in, lit or not.
pub fn popup_ink(t: &Tokens) -> Hsla {
    t.text_primary
}

// A pop-up line that opens on `lead`, a mark like an agent's logo, in
// place of the check slot, for a list of things to add rather than a
// choice held.
pub fn popup_line_led(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    chosen: bool,
    lit: bool,
    lead: impl IntoElement,
    t: &Tokens,
) -> Stateful<Div> {
    let label: SharedString = label.into();
    let text = popup_ink(t);
    let el = div()
        .id(id)
        .option(lit)
        .aria_toggled(if chosen {
            Toggled::True
        } else {
            Toggled::False
        })
        .flex()
        .flex_none()
        .items_center()
        .gap(px(S6))
        .h(px(H_MENU_LINE))
        .px(px(S8))
        .rounded(px(R_XS))
        .typ(Type::Small)
        .text_color(text)
        .child(lead)
        .child(div().flex_1().min_w_0().truncate().child(label));
    if lit { lift(el, t) } else { el }
}

// One step of a stepper, a segment tall, inside a track_well like a
// segmented control's: the terminal font's minus and plus. `label` says
// what a step does, for screen readers ("Smaller").
pub fn step_button(
    id: impl Into<ElementId>,
    path: impl Into<SharedString>,
    label: &str,
    enabled: bool,
    t: &Tokens,
) -> Stateful<Div> {
    let hover = t.hover;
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
        .when(enabled, |el| el.hover(move |s| s.bg(hover)))
        .when(!enabled, |el| el.opacity(DISABLED))
        .child(icon(path, ICON_SM, t.text_secondary))
}

// A button that steps through a short list of choices in place, as a
// race lane's agent does: the chosen one's mark and name on a raised pill
// of the medium step, like a secondary button, with the up and down
// chevrons after it saying a click changes it. It opens no menu. `label` is
// what a screen reader and the keys call it; the caller adds what a click
// does.
pub fn cycle_button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    mark: impl IntoElement,
    name: impl Into<SharedString>,
    t: &Tokens,
) -> Stateful<Div> {
    let step = Size::Md.ladder();
    let (shadow, with_keys) = raised_shadow(t);
    let hover = t.raised.blend(t.hover);
    let name: SharedString = name.into();
    keyable(div().id(id), Role::Button, label, move |s| {
        s.shadow(with_keys)
    })
    .flex()
    .flex_none()
    .items_center()
    .gap(px(step.gap))
    .h(px(step.height))
    .pl(px(step.pad))
    .pr(px(S8))
    .rounded(px(R_SM))
    .bg(t.raised)
    .shadow(shadow)
    .typ(step.text)
    .text_color(t.text_primary)
    .hover(move |s| s.bg(hover))
    .child(mark)
    .child(name)
    .child(icon("icons/chevrons-up-down.svg", ICON_SM, t.text_muted))
}

// An empty place the size of an icon button, held where one shows on some
// rows and not others, so what sits beside it stays put from row to row.
pub fn icon_button_slot() -> Div {
    let (face, _) = icon_face(Size::Sm);
    div().flex_none().size(px(face + 2. * S2))
}

#[cfg(test)]
mod tests {
    use super::{
        Kind, Named, Rect, Size, TIP_TYPE, Tips, Tone, accent_waits, button_order, check_fill,
        check_ink, combo_parts, icon_face, key_joiner, key_tip, middle, ring_needs_line,
        ring_round, segment_step, shared_arrows, split_keys, start, switch_on, switch_ring,
        title_cut, wraps,
    };
    use crate::prefs::AccentChoice;
    use crate::ui::color::{contrast, layered, over};
    use crate::ui::palettes::PALETTES;
    use crate::ui::style::TOOLTIP_WARM;
    use crate::ui::style::px;
    use crate::ui::style::{H_INPUT, ICON, ICON_LG, ICON_SM, Type};
    use crate::ui::style::{H_KEYCAP, S4};
    use crate::ui::theme::derive;
    use gpui_kit::Keystroke;
    use gpui_kit::{Element, InteractiveElement, Role, accesskit, div};
    use std::time::{Duration, Instant};

    // A quiet bar (old figures) must look unlike a neutral one (new
    // figures under 80%) in every theme, and still show on its groove.
    #[test]
    fn a_quiet_bar_is_fainter_than_a_neutral_one_in_every_theme() {
        use crate::ui::color::contrast;
        use crate::ui::palettes::PALETTES;
        use crate::ui::theme::derive;
        for p in PALETTES {
            let t = derive(p, None);
            let (neutral, quiet) = (Tone::Neutral.solid(&t), Tone::Quiet.solid(&t));
            assert_ne!(neutral, quiet, "{}", p.id);
            assert!(
                contrast(quiet, t.bg_elevated) < contrast(neutral, t.bg_elevated),
                "{}",
                p.id
            );
            assert!(contrast(quiet, t.bg_elevated) >= 3. - 1e-3, "{}", p.id);
        }
    }

    // A wrapped tooltip's key is centered on the first line. Should the
    // keycap ever be taller than that line, it may hang into the padding
    // above and below, but no further.
    #[test]
    fn tooltip_key_fits_its_first_line() {
        let line = TIP_TYPE.metrics().1;
        let hang = (H_KEYCAP - line) / 2.;
        assert!(hang <= S4, "the key hangs {hang} past a {line} line");
    }

    // What an element would hand the accessibility tree: its role and the
    // node gpui fills in. The tree itself can't be read in a test, since
    // gpui's test window never turns accessibility on (a11y_init does
    // nothing there), but each element's part of it can.
    fn node(el: &impl Element) -> (Option<Role>, accesskit::Node) {
        let mut node = accesskit::Node::new(Role::Unknown);
        el.write_a11y_info(&mut node);
        (el.a11y_role(), node)
    }

    // A row of segments is a pill; one that wrapped is a rounded rectangle
    // with a single row's pill radius on its corners.
    #[test]
    fn a_segmented_control_knows_when_it_wrapped() {
        let at = |x: f32, y: f32| Rect {
            x,
            y,
            w: 40.,
            h: 24.,
        };
        assert!(!wraps(None));
        assert!(!wraps(Some(&[at(0., 0.), at(42., 0.)])));
        assert!(wraps(Some(&[at(0., 0.), at(42., 0.), at(0., 26.)])));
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

        let (role, tree) = node(&div().id("tree").tree("Tabs"));
        assert_eq!(role, Some(Role::Tree));
        assert_eq!(tree.label(), Some("Tabs"));
        let (role, item) = node(&div().id("t").tree_item(true, 2));
        assert_eq!(role, Some(Role::TreeItem));
        assert_eq!(item.is_selected(), Some(true));
        assert_eq!(item.level(), Some(2));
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
    fn buttons_come_in_four_steps() {
        let steps = [Size::Xs, Size::Sm, Size::Md, Size::Lg].map(|size| {
            let step = size.ladder();
            (step.height, step.pad, step.gap, step.text, step.icon)
        });
        assert_eq!(
            steps,
            [
                (22., 8., 4., Type::Label, ICON_SM),
                (28., 10., 6., Type::Control, ICON),
                (32., 12., 6., Type::Control, ICON),
                (36., 16., 8., Type::BodyStrong, ICON_LG),
            ]
        );
        // The label sizes the steps name: 12, 13, 13 and 14.
        let sizes = steps.map(|(_, _, _, text, _)| text.metrics().0);
        assert_eq!(sizes, [12., 13., 13., 14.]);
        // Icons are 16 px in rows and buttons, 18 px on the bars.
        assert_eq!((ICON, ICON_LG), (16., 18.));
        // A field sits beside a medium button at its height.
        assert_eq!(H_INPUT, Size::Md.ladder().height);
    }

    #[test]
    fn an_icon_button_is_as_wide_as_it_is_tall() {
        for size in [Size::Xs, Size::Sm, Size::Md, Size::Lg] {
            let (face, glyph) = icon_face(size);
            assert_eq!(face, size.ladder().height, "{size:?}");
            assert!(glyph < face, "{size:?}");
        }
    }

    #[test]
    fn a_filled_button_rings_with_a_line_between() {
        assert!(ring_needs_line(Kind::Primary, false));
        assert!(ring_needs_line(Kind::Primary, true));
        // Confirm's strong answer is the one solid danger face.
        assert!(ring_needs_line(Kind::Danger, true));
        assert!(!ring_needs_line(Kind::Danger, false));
        assert!(!ring_needs_line(Kind::Secondary, true));
        assert!(!ring_needs_line(Kind::Ghost, true));
    }

    #[test]
    fn a_chip_holds_a_whole_combo_as_it_is_written() {
        assert_eq!(combo_parts("alt+shift+k"), (vec!["alt", "shift", "k"], "+"));
        assert_eq!(combo_parts("⇧⌘T"), (vec!["⇧⌘", "T"], ""));
        assert_eq!(combo_parts("⌃⌥⇧⌘ down"), (vec!["⌃⌥⇧⌘", "down"], ""));
        assert_eq!(combo_parts("⌘+"), (vec!["⌘", "+"], ""));
        assert_eq!(combo_parts("ctrl++"), (vec!["ctrl", "+"], "+"));
        assert_eq!(combo_parts("enter"), (vec!["enter"], "+"));
        assert!(combo_parts("").0.is_empty());
    }

    #[test]
    fn arrows_under_one_set_of_modifiers_share_a_chip() {
        let panes = ["alt+shift+left", "alt+shift+right", "alt+shift+up"];
        let (mods, arrows) = shared_arrows(&panes).expect("shared");
        assert_eq!(mods, "alt+shift+");
        assert_eq!(arrows, ["left", "right", "up"]);
        let (mods, _) = shared_arrows(&["⌥⌘ left", "⌥⌘ right"]).expect("shared");
        assert_eq!(mods, "⌥⌘");
        // Another modifier, a letter, a lone combo or a bare arrow don't.
        assert!(shared_arrows(&["alt+left", "ctrl+right"]).is_none());
        assert!(shared_arrows(&["alt+j", "alt+k"]).is_none());
        assert!(shared_arrows(&["alt+left"]).is_none());
        assert!(shared_arrows(&["left", "right"]).is_none());
    }

    #[test]
    fn a_button_without_a_key_has_no_key_tooltip() {
        assert!(key_tip("Save", "").is_none());
        assert!(key_tip("Save", "enter").is_some());
    }

    #[test]
    fn tooltips_open_at_once_only_just_after_one_went() {
        let now = Instant::now();
        assert!(!Tips::default().warm(now), "the first waits");
        let just = Tips { closed: Some(now) };
        assert!(just.warm(now + TOOLTIP_WARM - Duration::from_millis(1)));
        assert!(
            !just.warm(now + TOOLTIP_WARM),
            "cold again once the spell ends"
        );
    }

    // The arrows inside a segmented control: a step each way, stopping at
    // the ends, home and end to them, and nothing with a modifier held.
    #[test]
    fn the_arrows_step_along_a_segmented_control() {
        let step = |key: &str, at: usize| segment_step(&Keystroke::parse(key).unwrap(), at, 3);
        assert_eq!(step("right", 0), Some(1));
        assert_eq!(step("right", 2), Some(2));
        assert_eq!(step("left", 1), Some(0));
        assert_eq!(step("left", 0), Some(0));
        assert_eq!(step("home", 2), Some(0));
        assert_eq!(step("end", 0), Some(2));
        assert_eq!(step("up", 1), None);
        assert_eq!(step("shift-right", 1), None);
        assert_eq!(
            segment_step(&Keystroke::parse("right").unwrap(), 0, 0),
            None
        );
    }

    // Every accent with every theme, the theme's own first.
    fn every_theme() -> impl Iterator<Item = (&'static str, crate::ui::theme::Tokens)> {
        [None]
            .into_iter()
            .chain(AccentChoice::ALL.iter().copied().map(Some))
            .flat_map(|accent| PALETTES.iter().map(move |p| (p.id, derive(p, accent))))
    }

    // An on switch where the accent says waiting is the text color, part
    // way: it stands off the planes a switch sits on, the white knob stands
    // off it, and on reads apart from off. Elsewhere it is the accent.
    #[test]
    fn an_on_switch_is_neutral_where_the_accent_says_waiting() {
        let mut neutral = 0;
        for (id, t) in every_theme() {
            let (on, hover) = switch_on(&t);
            if !accent_waits(&t) {
                assert_eq!((on, hover), (t.accent, t.accent_hover), "{id}");
                continue;
            }
            neutral += 1;
            for plane in [t.bg_chrome, t.bg_pane, t.bg_elevated, t.overlay] {
                for track in [on, hover] {
                    let track = over(track, plane);
                    let knob = contrast(t.switch_knob, track);
                    assert!(knob >= 1.5, "{id}: knob {knob:.2} on the track");
                    let edge = contrast(track, plane);
                    assert!(edge >= 3., "{id}: on track {edge:.2} on its plane");
                }
                let apart = contrast(over(on, plane), over(t.switch_off, plane));
                assert!(apart >= 2., "{id}: on {apart:.2} from off");
            }
        }
        assert!(neutral > 0, "kennel's own theme says waiting in its accent");
    }

    // The keys' ring on a switch can be told from the switch, on or off,
    // on every plane a switch sits on. On, the track is solid and the ring
    // is outside it, on the plane, never on the track it would melt into,
    // with a gap in accent_fg standing off an accent track. Off, it lies
    // inside the faint track, its outer edge on the plane.
    #[test]
    fn the_ring_on_a_switch_shows_in_every_theme() {
        for (id, t) in every_theme() {
            let (on, hover) = switch_on(&t);
            assert!(on.a >= 1. && hover.a >= 1., "{id}: see-through on track");
            assert!(
                switch_ring(false, &t).iter().all(|s| s.inset),
                "{id}: off ring"
            );
            assert!(
                switch_ring(true, &t).iter().all(|s| !s.inset),
                "{id}: on ring"
            );
            for plane in [t.bg_chrome, t.bg_pane, t.bg_elevated, t.overlay] {
                // Inside the off track or outside the on one, the ring's
                // outer edge meets the plane.
                let edge = contrast(t.focus_ring, plane);
                assert!(edge >= 3., "{id}: ring {edge:.2} on the plane");
            }
            if !accent_waits(&t) {
                let gap = contrast(t.accent_fg, on);
                assert!(gap >= 3., "{id}: gap {gap:.2} on the on track");
            }
        }
    }

    // A ticked box's tick stands off its fill on every plane a box sits on,
    // whether the fill is the accent or the text color.
    #[test]
    fn a_ticked_box_shows_its_tick_in_every_theme() {
        for (id, t) in every_theme() {
            let (fill, hover) = check_fill(&t);
            for plane in [t.bg_pane, t.bg_elevated, t.overlay] {
                for face in [fill, hover] {
                    let face = over(face, plane);
                    let tick = contrast(check_ink(&t), face);
                    assert!(tick >= 3., "{id}: tick {tick:.2} on its box");
                }
            }
        }
    }

    // Two see-through layers as one color look the same over any plane as
    // the two painted one after the other.
    #[test]
    fn layered_colors_match_painting_them_in_turn() {
        let t = derive(&PALETTES[0], None);
        let (top, under) = (t.accent.opacity(0.4), t.switch_off);
        for plane in [t.bg_pane, t.bg_elevated, t.overlay] {
            let one = over(layered(top, under), plane).to_rgb();
            let two = over(top, over(under, plane)).to_rgb();
            for (a, b) in [(one.r, two.r), (one.g, two.g), (one.b, two.b)] {
                assert!((a - b).abs() < 1e-3, "{a} {b}");
            }
        }
    }

    // The keys' ring hugs a solid face from outside, and lies inside one
    // that is clear or see-through, where a shadow under it would fill it.
    #[test]
    fn the_ring_never_fills_a_clear_face() {
        let t = derive(&PALETTES[0], None);
        let outside = |ring: &[gpui_kit::BoxShadow]| ring.iter().all(|s| !s.inset);
        assert!(outside(&ring_round(Some(t.raised), None, &t)));
        assert!(!outside(&ring_round(None, None, &t)));
        assert!(!outside(&ring_round(Some(t.accent_soft), None, &t)));
    }
}
