use std::path::PathBuf;
use std::time::Duration;

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::controls::{TOOLTIP_DELAY, icon, icon_button, tooltip};
use super::forms::{PATH_CHARS, prose};
use super::fx::Presence;
use super::style::{DROP_TOAST, H_TOAST, R_MD, RISE_TOAST, S2, S10, Type, TypeExt};
use super::theme::{Elevation, Tokens};
use super::workspace::Workspace;

const SHOW_FOR: Duration = Duration::from_secs(4);
// Errors say what went wrong and where, which takes longer to read.
const SHOW_ERROR_FOR: Duration = Duration::from_secs(12);
// Toasts on screen at once; a fourth sends the oldest on its way.
const MOST: usize = 3;
// Hovering a toast shows its close button; its insides follow the group.
const TOAST: &str = "toast";

// What a toast is about, which picks its icon. Only the icon says error:
// the text stays in the text colors.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Note {
    // Something you asked for happened.
    Done,
    // Passing word, like the font size as it steps.
    Info,
    Error,
    // Tabs were put to sleep.
    Slept,
}

// The one thing a toast offers to do.
#[derive(Clone, Debug)]
pub enum Act {
    // Reopens the tab that was closed then, from the closed list.
    Reopen { at: u64, cwd: PathBuf },
    // Wakes the tabs that were just put to sleep.
    Wake(Vec<u64>),
}

impl Act {
    fn label(&self) -> &'static str {
        match self {
            Act::Reopen { .. } => "undo",
            Act::Wake(_) => "wake them",
        }
    }
}

// One message at the window's bottom left, above the sidebar's footer
// (Workspace::render places the stack).
pub struct Toast {
    text: String,
    note: Note,
    act: Option<Act>,
    serial: u64,
    hovered: bool,
    // On its way out: drawn while it fades, but it takes no clicks.
    leaving: bool,
    _dismiss: Task<()>,
}

// The stack, oldest first, so the newest sits at the bottom where the eye
// already is.
#[derive(Default)]
pub struct Toasts {
    list: Vec<Toast>,
    serial: u64,
}

impl Workspace {
    pub(super) fn toast(&mut self, text: String, error: bool, cx: &mut Context<Workspace>) {
        let note = if error { Note::Error } else { Note::Info };
        self.notice(note, text, None, cx);
    }

    pub(super) fn done(&mut self, text: String, cx: &mut Context<Workspace>) {
        self.notice(Note::Done, text, None, cx);
    }

    pub(super) fn notice(
        &mut self,
        note: Note,
        text: String,
        act: Option<Act>,
        cx: &mut Context<Workspace>,
    ) {
        // The same words again, or newer passing word after passing word,
        // update the newest toast where it is instead of stacking.
        if let Some(last) = self.toasts.list.iter_mut().rev().find(|t| !t.leaving)
            && (last.text == text || (note == Note::Info && last.note == Note::Info))
        {
            last.text = text;
            last.note = note;
            last.act = act;
            last._dismiss = dismiss_later(last.serial, note, cx);
            cx.notify();
            return;
        }
        self.toasts.serial += 1;
        let serial = self.toasts.serial;
        self.toasts.list.push(Toast {
            text,
            note,
            act,
            serial,
            hovered: false,
            leaving: false,
            _dismiss: dismiss_later(serial, note, cx),
        });
        let mut presence = Presence::new(RISE_TOAST, DROP_TOAST);
        presence.show(self.calm(cx));
        self.fx.toasts.push((serial, presence));
        let showing: Vec<u64> = self
            .toasts
            .list
            .iter()
            .filter(|t| !t.leaving)
            .map(|t| t.serial)
            .collect();
        if showing.len() > MOST {
            self.dismiss_toast(showing[0], cx);
        }
        cx.notify();
    }

    fn dismiss_toast(&mut self, serial: u64, cx: &mut Context<Workspace>) {
        let calm = self.calm(cx);
        if let Some(toast) = self.toasts.list.iter_mut().find(|t| t.serial == serial) {
            toast.leaving = true;
            toast._dismiss = Task::ready(());
        }
        if let Some((_, presence)) = self.fx.toasts.iter_mut().find(|(s, _)| *s == serial) {
            presence.hide(calm);
        }
        cx.notify();
    }

    #[cfg(debug_assertions)]
    pub(super) fn dismiss_newest_toast(&mut self, cx: &mut Context<Workspace>) {
        let newest = self.toasts.list.iter().rev().find(|t| !t.leaving);
        if let Some(serial) = newest.map(|t| t.serial) {
            self.dismiss_toast(serial, cx);
        }
    }

    fn act(&mut self, serial: u64, window: &mut Window, cx: &mut Context<Workspace>) {
        let act = self
            .toasts
            .list
            .iter()
            .find(|t| t.serial == serial)
            .and_then(|t| t.act.clone());
        self.dismiss_toast(serial, cx);
        match act {
            Some(Act::Reopen { at, cwd }) => {
                let closed = self
                    .kennel
                    .closed
                    .iter()
                    .position(|c| c.at == at && c.tab.cwd == cwd);
                if let Some(index) = closed {
                    self.reopen_closed(index, window, cx);
                }
            }
            Some(Act::Wake(ids)) => {
                for id in ids {
                    if self.kennel.by_id(id).is_some_and(|t| !t.running()) {
                        self.wake(id, window, cx);
                    }
                }
            }
            None => {}
        }
    }

    // The stack, or None with nothing to say. Toasts whose fade out is over
    // are let go here.
    pub(super) fn render_toasts(&mut self, t: &Tokens, cx: &mut Context<Workspace>) -> Option<Div> {
        let fx = &self.fx.toasts;
        self.toasts.list.retain(|toast| {
            !toast.leaving || fx.iter().any(|(s, p)| *s == toast.serial && p.visible())
        });
        if self.toasts.list.is_empty() {
            return None;
        }
        let toasts: Vec<AnyElement> = self
            .toasts
            .list
            .iter()
            .map(|toast| {
                let presence = fx.iter().find(|(s, _)| *s == toast.serial).map(|(_, p)| p);
                let (opacity, offset) = presence.map_or((1., 0.), |p| (p.opacity(), p.offset()));
                render_toast(toast, opacity, offset, t, cx)
            })
            .collect();
        Some(div().flex().flex_col().gap(px(8.)).children(toasts))
    }
}

fn render_toast(
    toast: &Toast,
    opacity: f32,
    offset: f32,
    t: &Tokens,
    cx: &mut Context<Workspace>,
) -> AnyElement {
    let serial = toast.serial;
    let (path, color) = match toast.note {
        Note::Done => ("icons/check.svg", t.ok),
        Note::Info => ("icons/info.svg", t.text_muted),
        Note::Error => ("icons/circle-alert.svg", t.danger),
        Note::Slept => ("icons/moon.svg", t.text_muted),
    };
    let (first, rest) = split(&toast.text, toast.note == Note::Error);
    // A shortened path shows whole in the tooltip.
    let shortened = toast.text.split(' ').any(|word| {
        (word.starts_with("~/") || word.starts_with('/')) && word.chars().count() > PATH_CHARS
    });
    let accent = t.accent_text;
    let action = toast.act.as_ref().map(|act| {
        div()
            .id("toast-act")
            .flex_none()
            .flex()
            .items_center()
            .h(px(18.))
            .typ(Type::Small)
            .font_weight(FontWeight::MEDIUM)
            .text_color(accent)
            .cursor_pointer()
            .hover(|s| s.underline())
            .child(act.label())
            .when(!toast.leaving, |el| {
                el.on_click(cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.act(serial, window, cx);
                }))
            })
    });
    let close = icon_button(("toast-close", serial), "icons/close.svg", t)
        .m(px(-5.))
        .opacity(0.)
        .group_hover(TOAST, |s| s.opacity(1.))
        .when(!toast.leaving, |el| {
            el.on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.dismiss_toast(serial, cx);
            }))
        });
    div()
        .id(("toast", serial))
        .group(TOAST)
        .relative()
        .top(px(offset))
        .opacity(opacity)
        .flex()
        .flex_none()
        .items_start()
        .gap(px(S10))
        .min_h(px(H_TOAST))
        .px(px(14.))
        .py(px(S10))
        .rounded(px(R_MD))
        .bg(t.bg_elevated)
        .border_1()
        .border_color(t.border_float)
        .shadow(t.shadow(Elevation::Popover))
        .child(
            div()
                .flex_none()
                .flex()
                .items_center()
                .h(px(18.))
                .child(icon(path, 16., color)),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(S2))
                .child(prose(first, Type::Body, t.text_primary, t))
                .children(rest.map(|rest| prose(rest, Type::Small, t.text_secondary, t))),
        )
        .children(action)
        .child(close)
        .when(shortened, |el| {
            el.tooltip(tooltip(toast.text.clone(), None))
                .tooltip_show_delay(TOOLTIP_DELAY)
        })
        .when(!toast.leaving, |el| {
            el.cursor_pointer()
                .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                    if let Some(toast) = this.toasts.list.iter_mut().find(|t| t.serial == serial) {
                        toast.hovered = *hovered;
                        if !hovered {
                            toast._dismiss = dismiss_later(serial, toast.note, cx);
                        }
                    }
                }))
                .on_click(cx.listener(move |this, _, _, cx| this.dismiss_toast(serial, cx)))
        })
        .into_any_element()
}

// The first sentence leads in the body type; the rest follows smaller. An
// error's first clause leads, so "could not save tabs: <why>" reads as a
// heading and its reason.
fn split(text: &str, error: bool) -> (&str, Option<&str>) {
    let mut cut: Option<(usize, usize)> = None;
    for sep in [". ", "\n"].into_iter().chain(error.then_some(": ")) {
        if let Some(at) = text.find(sep)
            && cut.is_none_or(|(c, _)| at < c)
        {
            cut = Some((at, sep.len()));
        }
    }
    match cut {
        Some((at, len)) => {
            let rest = text[at + len..].trim();
            (&text[..at], Some(rest).filter(|r| !r.is_empty()))
        }
        None => (text, None),
    }
}

// Hovering the toast holds it; leaving starts the clock again.
fn dismiss_later(serial: u64, note: Note, cx: &mut Context<Workspace>) -> Task<()> {
    let wait = if note == Note::Error {
        SHOW_ERROR_FOR
    } else {
        SHOW_FOR
    };
    cx.spawn(async move |this, cx| {
        cx.background_executor().timer(wait).await;
        let _ = this.update(cx, |this, cx| {
            let still = this
                .toasts
                .list
                .iter()
                .any(|t| t.serial == serial && !t.hovered && !t.leaving);
            if still {
                this.dismiss_toast(serial, cx);
            }
        });
    })
}

#[cfg(test)]
mod tests {
    use super::split;

    #[test]
    fn the_first_sentence_leads() {
        assert_eq!(
            split("closed api. ctrl+shift+t reopens it", false),
            ("closed api", Some("ctrl+shift+t reopens it"))
        );
        assert_eq!(split("copied path", false), ("copied path", None));
        assert_eq!(
            split("could not save tabs: disk full", true),
            ("could not save tabs", Some("disk full"))
        );
        // Only an error splits at a colon.
        assert_eq!(split("note: hi", false), ("note: hi", None));
        assert_eq!(
            split("could not load a. b\nc: d", true),
            ("could not load a", Some("b\nc: d"))
        );
    }
}
