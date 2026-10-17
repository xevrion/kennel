use gpui_kit::*;

use super::controls::{dialog_title, keys};
use super::theme::{self, Tokens};
use super::workspace::Workspace;

// The same keys as the TUI, so muscle memory carries over. Alternatives for
// one action sit side by side.
const TABS: [(&str, &[&str]); 15] = [
    ("new tab", &["alt+n"]),
    ("new tab in a git worktree", &["alt+n, then alt+b"]),
    ("open a session", &["alt+g"]),
    ("there, search inside the sessions", &["tab"]),
    ("go to a tab or folder by name", &["ctrl+shift+k"]),
    ("go to the tab that needs you", &["alt+u"]),
    ("next and previous tab", &["alt+j", "alt+k"]),
    ("move the tab down and up", &["alt+shift+j", "alt+shift+k"]),
    ("jump to a tab", &["ctrl+1–9"]),
    ("rename the tab", &["alt+e"]),
    ("sleep the tab", &["alt+z"]),
    ("sleep every idle tab but this one", &["alt+shift+z"]),
    ("wake a sleeping tab", &["enter"]),
    ("close the tab", &["alt+w"]),
    ("reopen the tab you closed", &["ctrl+shift+t"]),
];

const FOLDERS: [(&str, &[&str]); 3] = [
    ("new folder", &["ctrl+shift+n"]),
    ("put a tab in a folder", &["drag it onto the folder"]),
    ("fold a folder open or shut", &["click its name"]),
];

const VIEW: [(&str, &[&str]); 10] = [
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
    ("settings", &["ctrl+,"]),
    ("this list", &["alt+/"]),
    ("quit", &["alt+q"]),
];

impl Workspace {
    pub(super) fn render_help(
        &mut self,
        _: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> AnyElement {
        let t = theme::tokens(cx).clone();
        div()
            .id("help")
            .flex()
            .flex_col()
            .p(px(20.))
            .overflow_y_scroll()
            .child(dialog_title("keys"))
            .child(group("tabs", &TABS, &t).mt(px(16.)))
            .child(group("folders", &FOLDERS, &t).mt(px(16.)))
            .child(group("view", &VIEW, &t).mt(px(16.)))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .mt(px(16.))
                    .text_size(px(12.))
                    .line_height(px(16.))
                    .text_color(t.text_muted)
                    .child("drop files on a tab to paste their paths")
                    .child("shift+drag selects text when the app uses the mouse"),
            )
            .into_any_element()
    }
}

fn group(name: &'static str, rows: &[(&'static str, &[&'static str])], t: &Tokens) -> Div {
    div()
        .flex()
        .flex_col()
        .child(
            div()
                .mb(px(4.))
                .text_size(px(12.))
                .line_height(px(16.))
                .text_color(t.text_muted)
                .child(name),
        )
        .children(rows.iter().map(|(action, combos)| {
            div()
                .flex()
                .items_center()
                .h(px(28.))
                .child(div().flex_1().text_color(t.text_secondary).child(*action))
                .child(
                    div()
                        .flex()
                        .gap(px(12.))
                        // Mouse gestures are words, not keycaps.
                        .children(combos.iter().map(|combo| {
                            if combo.contains(' ') {
                                div()
                                    .text_size(px(12.))
                                    .text_color(t.text_muted)
                                    .child(*combo)
                            } else {
                                keys(combo, t)
                            }
                        })),
                )
        }))
}
