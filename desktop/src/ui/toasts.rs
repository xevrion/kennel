use std::time::Duration;

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::controls::icon;
use super::theme::{Elevation, Tokens};
use super::workspace::Workspace;
use crate::assets;

const SHOW_FOR: Duration = Duration::from_secs(4);
// Errors say what went wrong and where, which takes longer to read.
const SHOW_ERROR_FOR: Duration = Duration::from_secs(12);
const FADE_IN: Duration = Duration::from_millis(160);

// One message at a time, at the window's bottom left above the sidebar's
// footer (Workspace::render places it).
pub struct Toast {
    pub text: String,
    pub error: bool,
    serial: u64,
    hovered: bool,
    _dismiss: Task<()>,
}

impl Workspace {
    pub(super) fn toast(&mut self, text: String, error: bool, cx: &mut Context<Workspace>) {
        let serial = self.toast.as_ref().map_or(0, |t| t.serial) + 1;
        self.toast = Some(Toast {
            text,
            error,
            serial,
            hovered: false,
            _dismiss: dismiss_later(serial, error, cx),
        });
        cx.notify();
    }

    pub(super) fn render_toast(&self, t: &Tokens, cx: &mut Context<Workspace>) -> AnyElement {
        let Some(toast) = &self.toast else {
            return Empty.into_any_element();
        };
        let color = if toast.error {
            t.danger
        } else {
            t.text_secondary
        };
        div()
            .id(("toast", toast.serial))
            .flex()
            .flex_none()
            .items_start()
            .gap(px(8.))
            .px(px(12.))
            .py(px(8.))
            .rounded(px(8.))
            .bg(t.bg_elevated)
            .border_1()
            .border_color(t.border_float)
            .shadow(t.shadow(Elevation::Popover))
            .text_size(px(12.))
            .line_height(px(16.))
            .text_color(color)
            .cursor_pointer()
            .when(toast.error, |el| {
                el.child(
                    div()
                        .flex_none()
                        .pt(px(4.))
                        .child(icon(assets::CROSS, 8., t.danger)),
                )
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    // Room for two broken state files at once, each with
                    // the place it was moved to.
                    .line_clamp(if toast.error { 12 } else { 3 })
                    .child(toast.text.clone()),
            )
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                if let Some(toast) = &mut this.toast {
                    toast.hovered = *hovered;
                    if !hovered {
                        toast._dismiss = dismiss_later(toast.serial, toast.error, cx);
                    }
                }
            }))
            .on_click(cx.listener(|this, _, _, cx| {
                this.toast = None;
                cx.notify();
            }))
            .with_animation(
                ("toast-in", toast.serial),
                Animation::new(FADE_IN),
                |el, delta| el.opacity(delta),
            )
            .into_any_element()
    }
}

// Hovering the toast holds it; leaving starts the clock again.
fn dismiss_later(serial: u64, error: bool, cx: &mut Context<Workspace>) -> Task<()> {
    let wait = if error { SHOW_ERROR_FOR } else { SHOW_FOR };
    cx.spawn(async move |this, cx| {
        cx.background_executor().timer(wait).await;
        let _ = this.update(cx, |this, cx| {
            if this
                .toast
                .as_ref()
                .is_some_and(|t| t.serial == serial && !t.hovered)
            {
                this.toast = None;
                cx.notify();
            }
        });
    })
}
