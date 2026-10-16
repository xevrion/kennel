use std::time::Duration;

use gpui_kit::component::ActiveTheme;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::theme::{self, MONO, Tokens};

pub const TOOLTIP_DELAY: Duration = Duration::from_millis(600);

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Primary,
    Danger,
    Ghost,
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
// the explicit Styled::h.
pub fn bare_input(state: &Entity<InputState>, size: f32, height: f32) -> Input {
    let input = Input::new(state)
        .appearance(false)
        .px_0()
        .py_0()
        .text_size(px(size));
    Styled::h(input, px(height))
}

// The 1 px accent border plus a soft ring outside it, for a focused field.
pub fn focus_glow(t: &Tokens) -> Vec<BoxShadow> {
    vec![BoxShadow {
        color: t.focus_ring.opacity(0.35),
        offset: point(px(0.), px(0.)),
        blur_radius: px(0.),
        spread_radius: px(2.),
        inset: false,
    }]
}

pub fn keycap(key: &str, t: &Tokens) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .h(px(18.))
        .px(px(5.))
        .rounded(px(4.))
        .border_1()
        .border_color(t.border)
        .bg(t.hover)
        .font_family(MONO)
        .text_size(px(11.))
        .line_height(px(14.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(t.text_secondary)
        .child(key.to_string())
}

// A keycap and what it does, for the footers of the palettes.
pub fn hint(key: &str, text: &'static str, t: &Tokens) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(6.))
        .text_size(px(12.))
        .text_color(t.text_muted)
        .child(keycap(key, t))
        .child(text)
}

// One keycap per key: "alt+n" draws [alt] [n].
pub fn keys(combo: &str, t: &Tokens) -> Div {
    div()
        .flex()
        .flex_none()
        .gap(px(4.))
        .children(combo.split('+').map(|key| keycap(key, t)))
}

// The keycap drawn on a filled button, in the button's own text color.
fn inline_key(key: &str, fg: Hsla) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .h(px(18.))
        .px(px(5.))
        .rounded(px(4.))
        .border_1()
        .border_color(fg.opacity(0.25))
        .font_family(MONO)
        .text_size(px(11.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(fg.opacity(0.7))
        .child(key.to_string())
}

pub fn button(id: impl Into<ElementId>, label: &str, kind: Kind, t: &Tokens) -> Stateful<Div> {
    let (bg, fg, hover, pressed) = match kind {
        Kind::Primary => (Some(t.accent), t.accent_fg, t.accent_hover, t.accent_hover),
        Kind::Danger => (Some(t.danger), t.danger_fg, t.danger.opacity(0.9), t.danger),
        Kind::Ghost => (None, t.text_secondary, t.hover, t.pressed),
    };
    div()
        .id(id)
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .gap(px(8.))
        .h(px(32.))
        .px(px(12.))
        .rounded(px(6.))
        .text_size(px(13.))
        .line_height(px(18.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(fg)
        .cursor_pointer()
        .when_some(bg, |el, bg| el.bg(bg))
        .hover(move |s| s.bg(hover))
        .active(move |s| {
            let s = s.bg(pressed);
            if matches!(kind, Kind::Primary | Kind::Danger) {
                s.opacity(0.92)
            } else {
                s
            }
        })
        .child(label.to_string())
}

// A button with the key that also triggers it: filled buttons draw it in
// their own color, the others as a regular keycap.
pub fn key_button(
    id: impl Into<ElementId>,
    label: &str,
    key: &str,
    kind: Kind,
    t: &Tokens,
) -> Stateful<Div> {
    let cap = match kind {
        Kind::Primary => inline_key(key, t.accent_fg),
        Kind::Danger => inline_key(key, t.danger_fg),
        Kind::Ghost => keycap(key, t),
    };
    button(id, label, kind, t).child(cap)
}

// Dialog titles carry themselves with size and weight, not color.
pub fn dialog_title(text: impl Into<SharedString>) -> Div {
    let text: SharedString = text.into();
    div()
        .text_size(px(15.))
        .line_height(px(20.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(text)
}

// The selection mark shared by every list: a 3 x 20 bar, centered on the row.
pub fn accent_bar(row_height: f32, t: &Tokens) -> Div {
    div()
        .absolute()
        .left(px(2.))
        .top(px((row_height - 20.) / 2.))
        .w(px(3.))
        .h(px(20.))
        .rounded(px(2.))
        .bg(t.accent)
}

// The 2 px keyboard focus ring, 2 px outside the element it surrounds.
pub fn focus_ring(radius: f32, t: &Tokens) -> Div {
    div()
        .absolute()
        .top(px(-4.))
        .left(px(-4.))
        .right(px(-4.))
        .bottom(px(-4.))
        .rounded(px(radius + 4.))
        .border_2()
        .border_color(t.focus_ring)
}

pub fn icon_button(
    id: impl Into<ElementId>,
    path: impl Into<SharedString>,
    t: &Tokens,
) -> Stateful<Div> {
    let (hover, pressed) = (t.hover, t.pressed);
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(24.))
        .rounded(px(6.))
        .cursor_pointer()
        .hover(move |s| s.bg(hover))
        .active(move |s| s.bg(pressed))
        // A press on the button is not also a press on what holds it, such
        // as the header that drags the window.
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(icon(path, 14., t.text_secondary))
}

pub fn tooltip(
    text: impl Into<SharedString>,
    keys: Option<&'static str>,
) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let text = text.into();
    move |_, cx| {
        let text = text.clone();
        cx.new(|_| Tip { text, keys }).into()
    }
}

struct Tip {
    text: SharedString,
    keys: Option<&'static str>,
}

impl Render for Tip {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Tip>) -> impl IntoElement {
        let t = theme::tokens(cx);
        div()
            .flex()
            .items_center()
            .gap(px(8.))
            .px(px(8.))
            .py(px(4.))
            .rounded(px(6.))
            .bg(t.bg_elevated)
            .border_1()
            .border_color(t.border)
            .shadow(t.popover_shadow())
            .font_family(cx.theme().font_family.clone())
            .text_size(px(12.))
            .line_height(px(16.))
            .text_color(t.text_secondary)
            .child(self.text.clone())
            .when_some(self.keys, |el, combo| el.child(keys(combo, t)))
    }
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

#[cfg(test)]
mod tests {
    use super::{middle, start};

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
}
