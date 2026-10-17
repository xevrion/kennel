use std::time::Duration;

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::theme;
use super::workspace::{Overlay, Workspace};
use crate::actions::{CONFIRM, NEW_TAB, OVERLAY};

#[derive(Clone, Copy)]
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
}

// Where and how wide each modal sits; tops are fractions of the window height.
struct Frame {
    width: f32,
    min_width: f32,
    top: f32,
    fade: Duration,
}

impl Kind {
    fn frame(self) -> Frame {
        let (width, min_width, top, fade) = match self {
            Kind::NewTab | Kind::Agent | Kind::Env => (520., 400., 0.18, 140),
            // The palette is the most used surface, so it gets the shortest fade.
            Kind::Picker => (680., 480., 0.12, 120),
            Kind::Switcher => (560., 400., 0.12, 120),
            Kind::Confirm => (480., 360., 0.22, 140),
            Kind::Help | Kind::Menu => (560., 400., 0.1, 140),
            // The sheet draws its own height (settings.rs).
            Kind::Settings => (880., 400., 0.07, 140),
        };
        Frame {
            width,
            min_width,
            top,
            fade: Duration::from_millis(fade),
        }
    }
}

impl Workspace {
    pub(super) fn render_overlay(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> Option<AnyElement> {
        let kind = match self.overlay.as_ref()? {
            // A popover, like the menu: no scrim, no dialog frame.
            Overlay::Usage => return Some(self.render_usage(window, cx)),
            Overlay::NewTab(_) => Kind::NewTab,
            Overlay::Picker(_) => Kind::Picker,
            Overlay::Switcher(_) => Kind::Switcher,
            Overlay::Confirm(_) => Kind::Confirm,
            Overlay::Help => Kind::Help,
            Overlay::Menu(_) => Kind::Menu,
            Overlay::Settings(_) => Kind::Settings,
            Overlay::Agent(_) => Kind::Agent,
            Overlay::Env(_) => Kind::Env,
        };
        let content = match kind {
            Kind::NewTab => self.render_new_tab(window, cx),
            Kind::Picker => self.render_picker(window, cx),
            Kind::Switcher => self.render_switcher(cx),
            Kind::Confirm => self.render_confirm(window, cx),
            Kind::Help => self.render_help(window, cx),
            Kind::Settings => self.render_settings(window, cx),
            Kind::Agent => self.render_agent_form(window, cx),
            Kind::Env => self.render_env_form(window, cx),
            Kind::Menu => return Some(self.render_menu(window, cx)),
        };
        Some(self.modal(kind, content, window, cx))
    }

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
            _ => OVERLAY.to_string(),
        };
        let own_focus = matches!(kind, Kind::Confirm | Kind::Help | Kind::Settings);
        let dialog = div()
            .id("dialog")
            .key_context(context.as_str())
            .when(own_focus, |el| el.track_focus(&self.overlay_focus))
            .flex()
            .flex_col()
            .w(px(frame.width))
            .min_w(px(frame.min_width).min(size.width - px(32.)))
            .max_w(size.width - px(64.))
            .max_h(size.height * 0.8)
            .bg(t.bg_elevated)
            .border_1()
            .border_color(t.border)
            .rounded(px(10.))
            .shadow(t.popover_shadow())
            .overflow_hidden()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(content);
        div()
            .id("scrim")
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .flex_col()
            .items_center()
            .pt(size.height * frame.top)
            .bg(t.bg_scrim)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| this.close_overlay(window, cx)),
            )
            .child(dialog)
            .with_animation(
                ("overlay", self.opened),
                Animation::new(frame.fade).with_easing(ease_out_quint()),
                |el, delta| el.opacity(delta),
            )
            .into_any_element()
    }
}
