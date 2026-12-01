use gpui_kit::component::ActiveTheme;
use gpui_kit::*;

use super::controls::{Kind, key_button};
use super::style::px;
use super::style::{H_PANE_HEADER, S8, S24, Type, TypeExt, W_NOTICE_LINE};
use super::theme;
use crate::keys;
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
        super::controls::set_key_window(window.is_window_active());
        let t = theme::tokens(cx).clone();
        div()
            .key_context("Locked")
            .track_focus(&self.focus)
            .on_action(|_: &Dismiss, _, cx| cx.quit())
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .p(px(S24))
            .bg(t.bg_pane)
            .font_family(cx.theme().font_family.clone())
            .typ(Type::Body)
            .text_color(t.text_primary)
            .child(div().typ(Type::Display).child("Kennel is already running"))
            .child(
                div()
                    .mt(px(S8))
                    .max_w(px(W_NOTICE_LINE))
                    .typ(Type::Prose)
                    .text_center()
                    .text_color(t.text_secondary)
                    .child(
                        "Kennel's old terminal UI or another Kennel window has your tabs open. \
                         Close it, then open Kennel again.",
                    ),
            )
            .child(
                div().mt(px(S24)).child(
                    key_button(
                        "locked-quit",
                        "Quit",
                        &keys::fixed("enter"),
                        Kind::Primary,
                        &t,
                    )
                    .on_click(|_, _, cx| cx.quit()),
                ),
            )
            // A title bar's worth at the top moves the window: on a Mac
            // kennel's windows move themselves (platform::window_options).
            // Nothing there takes a click, so it moves on the press.
            .child(
                div()
                    .id("locked-title")
                    .absolute()
                    .top_0()
                    .left_0()
                    .right_0()
                    .h(px(H_PANE_HEADER))
                    .window_control_area(WindowControlArea::Drag)
                    .on_mouse_down(MouseButton::Left, |e, window, _| {
                        if e.click_count == 2 {
                            crate::platform::window::double_click_title(window, e.position);
                        } else {
                            window.start_window_move();
                        }
                    }),
            )
    }
}
