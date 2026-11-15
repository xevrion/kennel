// A theme drawn small, for the gallery and anywhere else a theme is shown:
// a window in miniature with its sidebar, status dots and a few terminal
// lines, then the theme's ANSI colors. Each one is drawn from the palette and
// tokens it is given, never the active theme, so every card shows its own.
// Only divs: no text, no images.

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::color::hex;
use super::palettes::Palette;
use super::style::px;
use super::style::{R_SM, hairline};
use super::theme::Tokens;

// The 8 normal ANSI colors side by side, edge to edge.
pub fn ansi_strip(p: &Palette, height: f32) -> Div {
    div().flex().flex_none().w_full().h(px(height)).children(
        p.term.ansi[..8]
            .iter()
            .map(|&c| div().flex_1().h_full().bg(hex(c))),
    )
}

// A bar standing in for a run of text.
fn bar(width: Length, color: Hsla) -> Div {
    div()
        .flex_none()
        .w(width)
        .h(px(3.))
        .rounded(px(1.))
        .bg(color)
}

pub fn mini_window(p: &Palette, t: &Tokens, width: f32, height: f32) -> Div {
    let text = t.text_secondary.opacity(0.5);
    // Running, working, waiting on you, asleep; the second is selected.
    let rows = [
        (t.ok, 0.62),
        (t.working, 0.48),
        (t.warn, 0.7),
        (t.asleep_muted, 0.4),
    ];
    let sidebar = div()
        .flex()
        .flex_col()
        .flex_none()
        .gap(px(2.))
        .w(relative(0.34))
        .h_full()
        .p(px(3.))
        .bg(t.bg_chrome)
        .children(rows.iter().enumerate().map(|(i, &(dot, length))| {
            let selected = i == 1;
            div()
                .relative()
                .flex()
                .items_center()
                .gap(px(3.))
                .h(px(10.))
                .px(px(4.))
                .rounded(px(2.))
                .when(selected, |el| {
                    el.bg(t.selected).child(
                        div()
                            .absolute()
                            .left_0()
                            .top(px(3.))
                            .w(px(2.))
                            .h(px(4.))
                            .rounded(px(1.))
                            .bg(t.accent),
                    )
                })
                .child(div().flex_none().size(px(4.)).rounded_full().bg(dot))
                .child(bar(relative(length).into(), text))
        }));
    let term = &t.terminal;
    let line = || div().flex().items_center().gap(px(3.));
    let pane = div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .h_full()
        .child(
            div()
                .flex_none()
                .h(px(6.))
                .bg(t.bg_chrome)
                .border_b_1()
                .border_color(t.divider),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(4.))
                .p(px(5.))
                .child(
                    line()
                        .child(bar(px(6.).into(), term.ansi[2]))
                        .child(bar(relative(0.42).into(), term.foreground)),
                )
                .child(
                    line()
                        .child(bar(relative(0.2).into(), term.ansi[4]))
                        .child(bar(relative(0.26).into(), term.ansi[5])),
                )
                .child(line().child(bar(relative(0.56).into(), term.foreground)))
                .child(line().child(bar(relative(0.34).into(), term.ansi[8])))
                .child(
                    line()
                        .child(bar(px(6.).into(), term.ansi[2]))
                        .child(bar(relative(0.18).into(), term.ansi[3]))
                        .child(bar(relative(0.22).into(), term.ansi[6])),
                )
                // A prompt waiting, with the theme's cursor.
                .child(
                    line()
                        .child(bar(px(6.).into(), term.ansi[2]))
                        .child(div().flex_none().w(px(3.)).h(px(5.)).bg(term.cursor)),
                ),
        );
    div()
        .flex()
        .flex_col()
        .flex_none()
        .w(px(width))
        .h(px(height))
        .rounded(px(R_SM))
        .overflow_hidden()
        .bg(t.bg_pane)
        .child(
            div()
                .flex()
                .flex_1()
                .min_h_0()
                .child(sidebar)
                .child(div().flex_none().w(hairline()).h_full().bg(t.divider))
                .child(pane),
        )
        .child(ansi_strip(p, 4.))
}
