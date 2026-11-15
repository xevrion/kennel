use gpui_kit::component::ActiveTheme;
use gpui_kit::*;

use super::controls::{Kind, key_button};
use super::style::px;
use super::theme;
use crate::prefs::Prefs;

gpui_kit::actions!(locked, [Dismiss]);

// Shown instead of the tabs when another kennel holds the lock on tabs.json,
// because two writers would undo each other's changes.
pub struct Locked {
    focus: FocusHandle,
    _appearance: Subscription,
}

impl Locked {
    // In your theme, read from the settings file; nothing here writes it.
    pub fn new(prefs: Prefs, window: &mut Window, cx: &mut Context<Locked>) -> Locked {
        cx.bind_keys([
            KeyBinding::new("enter", Dismiss, Some("Locked")),
            KeyBinding::new("escape", Dismiss, Some("Locked")),
        ]);
        theme::apply(&prefs, window.appearance(), cx);
        let appearance = cx.observe_window_appearance(window, move |_, window, cx| {
            theme::apply(&prefs, window.appearance(), cx);
            cx.notify();
        });
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        Locked {
            focus,
            _appearance: appearance,
        }
    }
}

impl Render for Locked {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Locked>) -> impl IntoElement {
        super::style::fit_rem(window);
        let t = theme::tokens(cx).clone();
        div()
            .key_context("Locked")
            .track_focus(&self.focus)
            .on_action(|_: &Dismiss, _, cx| cx.quit())
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .p(px(24.))
            .bg(t.bg_pane)
            .font_family(cx.theme().font_family.clone())
            .text_size(px(13.))
            .line_height(px(18.))
            .text_color(t.text_primary)
            .child(
                div()
                    .text_size(px(20.))
                    .line_height(px(26.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("kennel is already running"),
            )
            .child(
                div()
                    .mt(px(8.))
                    .max_w(px(420.))
                    .text_center()
                    .text_color(t.text_secondary)
                    .child(
                        "kennel's old terminal UI or another kennel window has your tabs open. \
                         Close it, then open kennel again.",
                    ),
            )
            .child(
                div().mt(px(24.)).child(
                    key_button("locked-quit", "Quit", "enter", Kind::Primary, &t)
                        .on_click(|_, _, cx| cx.quit()),
                ),
            )
    }
}
