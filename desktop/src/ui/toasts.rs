use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use kennel::snapshots::Restored;

use super::controls::{TOOLTIP_DELAY, icon, keyable, ring, ringed, tooltip};
use super::forms::{PATH_CHARS, prose};
use super::fx::{Presence, ToastFx};
use super::spring::Spring;
use super::style::design;
use super::style::px;
use super::style::{
    DROP_TOAST, H_TOAST, ICON_LG, ICON_SM, R_MD, R_XS, RISE, RISE_TOAST, S2, S6, S8, S10, S12,
    Type, TypeExt,
};
use super::theme::{Elevation, Tokens};
use super::workspace::Workspace;

const SHOW_FOR: Duration = Duration::from_secs(4);
// Errors say what went wrong and where, which takes longer to read.
const SHOW_ERROR_FOR: Duration = Duration::from_secs(12);
// Toasts on screen at once; a fourth sends the oldest on its way, unless
// that one stays (pushed_out).
const MOST: usize = 3;
// Hovering a toast shows its close button; its insides follow the group.
const TOAST: &str = "toast";
const CLOSE_GROUP: &str = "toast-close";
// The round close button on a toast's corner.
const CLOSE: f32 = 20.;
// A lead line longer than this may be cut short beside an action; the
// tooltip then holds the whole text.
const LEAD_CHARS: usize = 18;
// How long an error's "copy" reads "copied" once clicked.
const COPIED: Duration = Duration::from_millis(1200);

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
    // What happened while the window was away; stays as long as an error.
    Away,
}

// The one thing a toast offers to do.
#[derive(Clone, Debug)]
pub enum Act {
    // Reopens the tabs closed then, from the closed list, by when each
    // closed and where it worked.
    Reopen(Vec<(u64, PathBuf)>),
    // Wakes the tabs that were just put to sleep.
    Wake(Vec<u64>),
    // Opens the inbox (alt+i).
    Inbox,
    // Takes back the sleeping tabs the pick-up offer just brought back.
    Unpick(Vec<u64>),
    // Types the question into the tab that has the session "Who wrote
    // this?" opened (by its id), without sending it.
    Ask(String, String),
    // Undoes a restore of a folder (timeline.rs): the folder, its name as
    // the toast says it, and what the restore did.
    Unrestore(Box<(PathBuf, String, Restored)>),
    // Wakes the tabs whose turns were cut off and continues them
    // (turns.rs).
    Continue(Vec<u64>),
    // Opens "Continue in..." for the tab stopped at its usage limit
    // (hand_off.rs).
    HandOff(u64),
}

impl Act {
    fn label(&self) -> &'static str {
        match self {
            Act::Reopen(_) | Act::Unpick(_) | Act::Unrestore(_) => "Undo",
            Act::HandOff(_) => "Continue in…",
            Act::Wake(_) => "Wake them",
            Act::Inbox => "Open",
            Act::Ask(..) => "Ask why",
            Act::Continue(ids) if ids.len() == 1 => "Continue it",
            Act::Continue(_) => "Continue them",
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
    // An error's text was just copied: its action reads "copied" until
    // the task puts "copy" back.
    copied: Option<Task<()>>,
}

impl Toast {
    // The offer to continue cut-off turns stays until you take it or close
    // it, as nothing else offers it again (ui/turns.rs): no timer and no
    // newer toast sends it away.
    fn stays(&self) -> bool {
        matches!(self.act, Some(Act::Continue(_)))
    }
}

// With more than MOST showing, oldest first, the one a new toast sends on
// its way: the oldest that doesn't stay. `showing` is each one's serial
// and whether it stays.
fn pushed_out(showing: &[(u64, bool)]) -> Option<u64> {
    if showing.len() <= MOST {
        return None;
    }
    showing
        .iter()
        .find(|(_, stays)| !stays)
        .map(|(serial, _)| *serial)
}

// The stack, oldest first, so the newest sits at the bottom where the eye
// already is.
#[derive(Default)]
pub struct Toasts {
    list: Vec<Toast>,
    serial: u64,
    // Each toast's height as last laid out, by serial, which places the
    // ones above it. Written after layout (render_toasts).
    heights: Rc<RefCell<HashMap<u64, f32>>>,
    // The window is in the background, so no toast goes on a timer.
    away: bool,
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
            copied: None,
        });
        let mut presence = Presence::new(RISE_TOAST, DROP_TOAST);
        presence.show(self.calm(cx));
        self.fx.toasts.push(ToastFx {
            serial,
            presence,
            slot: None,
        });
        let showing: Vec<(u64, bool)> = self
            .toasts
            .list
            .iter()
            .filter(|t| !t.leaving)
            .map(|t| (t.serial, t.stays()))
            .collect();
        if let Some(serial) = pushed_out(&showing) {
            self.dismiss_toast(serial, cx);
        }
        cx.notify();
    }

    fn dismiss_toast(&mut self, serial: u64, cx: &mut Context<Workspace>) {
        let calm = self.calm(cx);
        if let Some(toast) = self.toasts.list.iter_mut().find(|t| t.serial == serial) {
            toast.leaving = true;
            toast._dismiss = Task::ready(());
        }
        if let Some(fx) = self.fx.toasts.iter_mut().find(|fx| fx.serial == serial) {
            fx.presence.hide(calm);
        }
        cx.notify();
    }

    // While the window is in the background no toast goes, so an undo is
    // still there when you come back; then each gets its full time again.
    pub(super) fn hold_toasts(&mut self, away: bool, cx: &mut Context<Workspace>) {
        if away == self.toasts.away {
            return;
        }
        self.toasts.away = away;
        if away {
            return;
        }
        for toast in &mut self.toasts.list {
            if !toast.leaving && !toast.hovered {
                toast._dismiss = dismiss_later(toast.serial, toast.note, cx);
            }
        }
    }

    #[cfg(debug_assertions)]
    pub(super) fn dismiss_newest_toast(&mut self, cx: &mut Context<Workspace>) {
        let newest = self.toasts.list.iter().rev().find(|t| !t.leaving);
        if let Some(serial) = newest.map(|t| t.serial) {
            self.dismiss_toast(serial, cx);
        }
    }

    #[cfg(debug_assertions)]
    pub(super) fn copy_newest_toast(&mut self, cx: &mut Context<Workspace>) {
        let newest = self.toasts.list.iter().rev().find(|t| !t.leaving);
        if let Some(serial) = newest.map(|t| t.serial) {
            self.copy_toast(serial, cx);
        }
    }

    // KENNEL_DEMO's toast-act: a click on the newest toast's action.
    #[cfg(debug_assertions)]
    pub(super) fn act_newest(&mut self, window: &mut Window, cx: &mut Context<Workspace>) {
        if let Some(serial) = self.toasts.list.last().map(|t| t.serial) {
            self.act(serial, window, cx);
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
            Some(Act::Reopen(closed)) => {
                for (at, cwd) in closed {
                    let index = self
                        .kennel
                        .closed
                        .iter()
                        .position(|c| c.at == at && c.tab.cwd == cwd);
                    if let Some(index) = index {
                        self.reopen_closed(index, window, cx);
                    }
                }
            }
            Some(Act::Wake(ids)) => {
                for id in ids {
                    if self.kennel.by_id(id).is_some_and(|t| !t.running()) {
                        self.wake(id, window, cx);
                    }
                }
            }
            Some(Act::Unpick(ids)) => self.unpick(ids, window, cx),
            Some(Act::Continue(ids)) => self.continue_cut_off(ids, window, cx),
            Some(Act::HandOff(id)) => {
                if self.overlay.is_some() {
                    self.close_overlay(window, cx);
                }
                self.hand_off_tab(id, window, cx);
            }
            Some(Act::Ask(session, text)) => self.ask_why(&session, text, cx),
            Some(Act::Unrestore(undo)) => {
                let (folder, name, done) = *undo;
                self.undo_restore(folder, name, done, cx);
            }
            // A click always answers: whatever else is open gives way.
            Some(Act::Inbox)
                if !matches!(self.overlay, Some(super::workspace::Overlay::Inbox(_))) =>
            {
                if self.overlay.is_some() {
                    self.close_overlay(window, cx);
                }
                self.open_inbox(window, cx);
            }
            Some(Act::Inbox) | None => {}
        }
    }

    // An error's whole text goes to the clipboard, to paste into an issue
    // or a search. The toast stays, and says so where you clicked.
    fn copy_toast(&mut self, serial: u64, cx: &mut Context<Workspace>) {
        let Some(toast) = self.toasts.list.iter_mut().find(|t| t.serial == serial) else {
            return;
        };
        cx.write_to_clipboard(ClipboardItem::new_string(toast.text.clone()));
        toast.copied = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(COPIED).await;
            let _ = this.update(cx, |this, cx| {
                if let Some(toast) = this.toasts.list.iter_mut().find(|t| t.serial == serial) {
                    toast.copied = None;
                    cx.notify();
                }
            });
        }));
        cx.notify();
    }

    // The stack, or None with nothing to say. Toasts whose fade out is over
    // are let go here. Each toast is placed by its slot, from the bottom;
    // the heights it is placed by are measured once laid out, and a change
    // draws again so the slots follow.
    pub(super) fn render_toasts(
        &mut self,
        t: &Tokens,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> Option<Div> {
        let fx = &self.fx.toasts;
        self.toasts.list.retain(|toast| {
            !toast.leaving
                || fx
                    .iter()
                    .any(|fx| fx.serial == toast.serial && fx.presence.visible())
        });
        let serials: Vec<u64> = self.toasts.list.iter().map(|t| t.serial).collect();
        self.toasts
            .heights
            .borrow_mut()
            .retain(|serial, _| serials.contains(serial));
        if serials.is_empty() {
            return None;
        }
        self.place_toasts(window, cx);
        let toasts: Vec<AnyElement> = self
            .toasts
            .list
            .iter()
            .map(|toast| {
                let fx = self.fx.toasts.iter().find(|fx| fx.serial == toast.serial);
                let (opacity, offset) =
                    fx.map_or((1., 0.), |fx| (fx.presence.opacity(), fx.presence.offset()));
                let slot = fx.and_then(|fx| fx.slot).map_or(0., |slot| slot.value);
                render_toast(toast, opacity, slot - offset, t, cx)
            })
            .collect();
        let heights = self.toasts.heights.clone();
        let me = cx.entity_id();
        Some(
            div()
                .relative()
                .w_full()
                .children(toasts)
                .on_children_prepainted(move |bounds, window, _| {
                    let mut known = heights.borrow_mut();
                    let mut changed = false;
                    for (serial, bounds) in serials.iter().zip(bounds) {
                        let height = design(bounds.size.height);
                        changed |= known.insert(*serial, height) != Some(height);
                    }
                    if changed {
                        window.on_next_frame(move |_, cx| cx.notify(me));
                    }
                }),
        )
    }

    // Each toast's slot: the newest lowest, each one above standing on the
    // ones below it and a gap. A leaving toast keeps its slot until it has
    // faded, then the ones above glide down into it.
    fn place_toasts(&mut self, window: &mut Window, cx: &App) {
        let calm = self.calm(cx);
        let heights = self.toasts.heights.borrow();
        let mut y = 0.;
        for toast in self.toasts.list.iter().rev() {
            if let Some(fx) = self
                .fx
                .toasts
                .iter_mut()
                .find(|fx| fx.serial == toast.serial)
            {
                let slot = fx.slot.get_or_insert_with(|| Spring::new(y, RISE, 1.));
                slot.set_target(y);
                if calm {
                    slot.snap();
                }
            }
            y += heights.get(&toast.serial).copied().unwrap_or(H_TOAST) + S8;
        }
        let gliding = self
            .fx
            .toasts
            .iter()
            .any(|fx| fx.slot.is_some_and(|slot| !slot.is_settled()));
        if gliding {
            window.request_animation_frame();
        }
    }
}

// `bottom` is how many px above the stack's bottom the toast is drawn.
fn render_toast(
    toast: &Toast,
    opacity: f32,
    bottom: f32,
    t: &Tokens,
    cx: &mut Context<Workspace>,
) -> AnyElement {
    let serial = toast.serial;
    let (path, color) = match toast.note {
        Note::Done => ("icons/check.svg", t.ok),
        Note::Info => ("icons/info.svg", t.text_muted),
        Note::Error => ("icons/circle-alert.svg", t.danger),
        Note::Slept => ("icons/moon.svg", t.text_muted),
        Note::Away => ("icons/inbox.svg", t.text_muted),
    };
    let error = toast.note == Note::Error;
    let (first, rest) = split(&toast.text, error);
    // An error with nothing else to offer offers its own text.
    let copies = error && toast.act.is_none();
    let has_action = toast.act.is_some() || copies;
    // A shortened path, or a lead cut short beside the action, shows whole
    // in the tooltip.
    let shortened = toast.text.split(' ').any(|word| {
        (word.starts_with("~/") || word.starts_with('/')) && word.chars().count() > PATH_CHARS
    }) || (has_action && first.chars().count() > LEAD_CHARS);
    // Pressed, an action reads in the primary text: accent_pressed is a
    // fill, and nothing checks it as text on the toast.
    let (accent, pressed_text) = (t.accent_text, t.text_primary);
    let action_look = |label: &'static str| {
        div()
            .id("toast-act")
            .flex_none()
            .flex()
            .items_center()
            .h(px(18.))
            .typ(Type::Small)
            .font_weight(FontWeight::MEDIUM)
            .text_color(accent)
            .child(label)
    };
    let action = if let Some(act) = &toast.act {
        Some(
            ringed(action_look(act.label()), Role::Button, act.label(), t)
                .rounded(px(R_XS))
                .cursor_pointer()
                .hover(|s| s.underline())
                .active(move |s| s.text_color(pressed_text))
                .when(!toast.leaving, |el| {
                    el.on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.act(serial, window, cx);
                    }))
                }),
        )
    } else if copies && toast.copied.is_some() {
        // Done: said in place, in the quieter text color, for a moment.
        Some(action_look("Copied").text_color(t.text_secondary))
    } else if copies {
        Some(
            ringed(action_look("Copy"), Role::Button, "Copy", t)
                .rounded(px(R_XS))
                .cursor_pointer()
                .hover(|s| s.underline())
                .active(move |s| s.text_color(pressed_text))
                .when(!toast.leaving, |el| {
                    el.on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.copy_toast(serial, cx);
                    }))
                }),
        )
    } else {
        None
    };
    // On hover a small round close button sits on the top left corner, half
    // over the edge, where it covers neither the text nor the action. Its
    // face lays the usual hover and press fills over the raised surface.
    let (hover, pressed, lit) = (t.hover, t.pressed, t.text_primary);
    // With the keys on it, it shows as under the pointer, with the ring.
    let shadow: Vec<BoxShadow> = t
        .shadow(Elevation::Raised)
        .into_iter()
        .chain(ring(None, t))
        .collect();
    let close = keyable(
        div().id(("toast-close", serial)),
        Role::Button,
        "Dismiss",
        move |s| s.opacity(1.).shadow(shadow),
    )
    .group(CLOSE_GROUP)
    .absolute()
    .top(px(-S6))
    .left(px(-S6))
    .flex()
    .items_center()
    .justify_center()
    .size(px(CLOSE))
    .rounded_full()
    .bg(t.bg_elevated)
    .border_1()
    .border_color(t.border_float)
    .shadow(t.shadow(Elevation::Raised))
    .opacity(0.)
    .group_hover(TOAST, |s| s.opacity(1.))
    .child(
        div()
            .id("face")
            .flex()
            .items_center()
            .justify_center()
            .size_full()
            .rounded_full()
            .group_hover(CLOSE_GROUP, move |s| s.bg(hover))
            .group_active(CLOSE_GROUP, move |s| s.bg(pressed))
            .child(
                icon("icons/close.svg", ICON_SM, t.text_secondary)
                    .group_hover(CLOSE_GROUP, move |s| s.text_color(lit)),
            ),
    )
    .when(!toast.leaving, |el| {
        el.cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.dismiss_toast(serial, cx);
            }))
    });
    let lead = prose(first, Type::Body, t.text_primary, t).when(has_action, |el| el.truncate());
    div()
        .id(("toast", serial))
        .group(TOAST)
        .absolute()
        .left_0()
        .right_0()
        .bottom(px(bottom))
        .opacity(opacity)
        .flex()
        .flex_none()
        .items_start()
        .gap(px(S10))
        .min_h(px(H_TOAST))
        .px(px(S12))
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
                .child(icon(path, ICON_LG, color)),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(S2))
                .child(lead)
                .children(rest.map(|rest| prose(rest, Type::Prose, t.text_secondary, t))),
        )
        .children(action)
        .child(close)
        .when(shortened, |el| {
            el.tooltip(tooltip(toast.text.clone(), None))
                .tooltip_show_delay(TOOLTIP_DELAY)
        })
        // The toast itself is no button: clicking its text to read it, or
        // a path, keeps it. The close button, the action and the timer let
        // it go.
        .when(!toast.leaving, |el| {
            el.occlude()
                .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                    if let Some(toast) = this.toasts.list.iter_mut().find(|t| t.serial == serial) {
                        toast.hovered = *hovered;
                        if !hovered {
                            toast._dismiss = dismiss_later(serial, toast.note, cx);
                        }
                    }
                }))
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

// Hovering the toast holds it, and so does the window being in the
// background; leaving, or coming back (hold_toasts), starts the clock again.
// A toast that stays (Toast::stays) never goes on its own.
fn dismiss_later(serial: u64, note: Note, cx: &mut Context<Workspace>) -> Task<()> {
    let wait = if matches!(note, Note::Error | Note::Away) {
        SHOW_ERROR_FOR
    } else {
        SHOW_FOR
    };
    cx.spawn(async move |this, cx| {
        cx.background_executor().timer(wait).await;
        let _ = this.update(cx, |this, cx| {
            let still = !this.toasts.away
                && this
                    .toasts
                    .list
                    .iter()
                    .any(|t| t.serial == serial && !t.hovered && !t.leaving && !t.stays());
            if still {
                this.dismiss_toast(serial, cx);
            }
        });
    })
}

#[cfg(test)]
mod tests {
    use super::{pushed_out, split};

    #[test]
    fn newer_toasts_never_push_out_the_offer_to_continue() {
        assert_eq!(pushed_out(&[(1, false), (2, false), (3, false)]), None);
        assert_eq!(
            pushed_out(&[(1, false), (2, false), (3, false), (4, false)]),
            Some(1)
        );
        // The offer is oldest: the next one goes instead, however many come.
        assert_eq!(
            pushed_out(&[(1, true), (2, false), (3, false), (4, false)]),
            Some(2)
        );
        assert_eq!(
            pushed_out(&[(1, true), (3, false), (4, false), (5, false)]),
            Some(3)
        );
    }

    #[test]
    fn the_first_sentence_leads() {
        assert_eq!(
            split("Closed api. ctrl+shift+t reopens it", false),
            ("Closed api", Some("ctrl+shift+t reopens it"))
        );
        assert_eq!(split("Copied path", false), ("Copied path", None));
        assert_eq!(
            split("Could not save tabs: disk full", true),
            ("Could not save tabs", Some("disk full"))
        );
        // Only an error splits at a colon.
        assert_eq!(split("Note: hi", false), ("Note: hi", None));
        assert_eq!(
            split("Slept 2 idle tabs. Freed 1.6 GB", false),
            ("Slept 2 idle tabs", Some("Freed 1.6 GB"))
        );
        assert_eq!(
            split("Could not load tabs.json: bad. Moved it to ~/x.bad", true),
            ("Could not load tabs.json", Some("bad. Moved it to ~/x.bad"))
        );
        assert_eq!(
            split("Could not load a. b\nc: d", true),
            ("Could not load a", Some("b\nc: d"))
        );
    }
}
