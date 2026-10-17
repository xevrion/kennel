use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::controls::{chord, hint, keycap, section_label};
use super::style::{INSET_X, S2, S4, S6, S8, S12, S16, S20, S32, Type, TypeExt};
use super::theme::{self, Tokens};
use super::workspace::Workspace;

// The same keys as the TUI, so muscle memory carries over. Each action lists
// its keys: alternatives side by side, and a chord as one entry with its
// combos joined by " then ".
type Keys = &'static [&'static str];

const TABS: [(&str, Keys); 16] = [
    ("new tab", &["alt+n"]),
    ("new tab in a git worktree", &["alt+n then alt+b"]),
    ("open a session", &["alt+g"]),
    ("there, search inside the sessions", &["tab"]),
    ("go to a tab or folder by name", &["ctrl+shift+k"]),
    ("go to the tab that needs you", &["alt+u"]),
    ("next and previous tab", &["alt+j", "alt+k"]),
    ("move the tab down and up", &["alt+shift+j", "alt+shift+k"]),
    ("jump to a tab", &["ctrl+1–9"]),
    ("hold to see each tab's number", &["ctrl"]),
    ("rename the tab", &["alt+e"]),
    ("sleep the tab", &["alt+z"]),
    ("sleep every idle tab but this one", &["alt+shift+z"]),
    ("wake a sleeping tab", &["enter"]),
    ("close the tab", &["alt+w"]),
    ("reopen the tab you closed", &["ctrl+shift+t"]),
];

const FOLDERS: [(&str, Keys); 1] = [("new folder", &["ctrl+shift+n"])];

const VIEW: [(&str, Keys); 7] = [
    ("show or hide the sidebar", &["alt+s"]),
    ("hide or show sleeping tabs", &["alt+shift+h"]),
    ("claude and codex usage, memory", &["alt+l"]),
    (
        "terminal font bigger, smaller, reset",
        &["ctrl+=", "ctrl+-", "ctrl+0"],
    ),
    ("scroll back", &["shift+pgup"]),
    ("find in the terminal", &["ctrl+shift+f"]),
    ("older and newer match", &["enter", "shift+enter"]),
];

const APP: [(&str, Keys); 3] = [
    ("settings", &["ctrl+,"]),
    ("this list", &["alt+/"]),
    ("quit", &["alt+q"]),
];

// What the mouse does that no key does.
const MOUSE: [&str; 8] = [
    "drag a tab onto a folder to put it there",
    "hold a dragged tab over a folded folder to open it",
    "click a folder's name to fold it open or shut",
    "double-click a tab, or its name over the pane, to rename it",
    "middle-click a tab to close it",
    "click the path over the pane to copy it",
    "drop files on a tab to paste their paths",
    "hold shift to select text in an app that uses the mouse",
];

// Below this window width the two columns stack and the sheet scrolls.
const TWO_COLUMNS: f32 = 760.;
const ROW: f32 = 26.;
// The fade over the bottom of the sheet, hinting at more below when the
// window is too short for it.
const FADE: f32 = 16.;

impl Workspace {
    pub(super) fn render_help(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> AnyElement {
        let t = theme::tokens(cx).clone();
        let wide = window.viewport_size().width >= px(TWO_COLUMNS);
        let title = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(S12))
            .px(px(INSET_X))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .items_baseline()
                    .gap(px(S8))
                    .child(div().typ(Type::Title).child("keys"))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .typ(Type::Small)
                            .text_color(t.text_muted)
                            .child("everything kennel does from the keyboard"),
                    ),
            )
            .child(hint("esc", "close", &t));
        let tabs = column(wide).child(group("tabs", &TABS, &t));
        let rest = column(wide)
            .gap(px(S16))
            .child(group("folders", &FOLDERS, &t))
            .child(group("view", &VIEW, &t))
            .child(group("app", &APP, &t))
            .child(mouse(&t))
            .children(self.render_replay(&t, cx));
        // Two columns fit a laptop screen; stacked, or in a window too short,
        // the list scrolls.
        let body = div()
            .id("keys")
            .flex()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .pb(px(FADE))
            .map(|el| {
                if wide {
                    el.gap(px(S32))
                } else {
                    el.flex_col().gap(px(S16))
                }
            })
            .child(tabs)
            .child(rest);
        let surface = t.bg_elevated;
        // Side by side the sheet keeps 20 px under it, the fade's 16 and
        // these 4; stacked, the list runs to the surface's edge.
        div()
            .relative()
            .flex()
            .flex_col()
            .min_h_0()
            .gap(px(S16))
            .pt(px(S20))
            .pb(px(if wide { S4 } else { 0. }))
            .px(px(S12))
            .child(title)
            .child(body)
            .child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .bottom_0()
                    .h(px(FADE))
                    .bg(linear_gradient(
                        180.,
                        linear_color_stop(surface.opacity(0.), 0.),
                        linear_color_stop(surface, 1.),
                    )),
            )
            .into_any_element()
    }
}

// Side by side the two columns share the width; stacked, each keeps its
// height and the list scrolls.
fn column(wide: bool) -> Div {
    let column = div().flex().flex_col().min_w_0();
    if wide {
        column.flex_1()
    } else {
        column.flex_none()
    }
}

fn group(name: &'static str, rows: &[(&'static str, Keys)], t: &Tokens) -> Div {
    div()
        .flex()
        .flex_col()
        .child(section_label(name, t))
        .children(rows.iter().map(|&(action, keys)| {
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(S16))
                .h(px(ROW))
                .px(px(INSET_X))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .typ(Type::Body)
                        .text_color(t.text_secondary)
                        .child(action),
                )
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap(px(S6))
                        .children(keys.iter().map(|combo| {
                            let steps: Vec<&str> = combo.split(" then ").collect();
                            if steps.len() > 1 {
                                chord(&steps, t)
                            } else {
                                keycap(combo, t)
                            }
                        })),
                )
        }))
}

fn mouse(t: &Tokens) -> Div {
    div()
        .flex()
        .flex_col()
        .child(section_label("mouse", t))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(S2))
                .px(px(INSET_X))
                .typ(Type::Small)
                .text_color(t.text_muted)
                .children(MOUSE),
        )
}
