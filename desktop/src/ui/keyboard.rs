//! Reaching every control from the keyboard. The buttons, switches and
//! segments in controls.rs are tab stops (controls::keyable); this is where
//! the keys move between them. In a dialog tab goes round its own controls
//! and never behind it; in the window, the focus-controls key moves the keys
//! from the terminal to the sidebar's and the pane's buttons, where tab goes
//! on and esc goes back. When an overlay closes, the keys go back to where
//! they were before it opened.

use std::mem::{Discriminant, discriminant};

use gpui_kit::*;

use super::quicklook::CloseLook;
use super::workspace::{Overlay, Workspace};
use crate::actions::{CONTROL, FocusControls, LeaveControl, NextControl, PrevControl};

// More than any surface has, so going round always ends.
const MOST_STOPS: usize = 512;

// Who takes tab before it goes on to the next control. One rule holds
// everywhere (tab and shift+tab go round the open surface's controls in
// reading order), and these are the only exceptions, checked in this order.
// docs/design/keyboard-focus.md has why each is there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum TabClaim {
    // Goes on to the next control.
    None,
    // A question asked from outside, still held: tab moves nothing, so a
    // tab and enter typed into a shell as it came up can't answer it.
    Held,
    // A field whose own key tab is, in its hints and the key sheet: the new
    // tab dialog's folder field completes, the picker's and the library's
    // search fields switch "search inside". Forward only; shift+tab from
    // them always goes back, so every control is still reached.
    Completes,
}

// The control a dialog was opened from, inside another dialog: which kind
// of dialog, the control's name and how many tabs from that dialog's home
// it is. Its own focus handle goes with it while the second dialog is up,
// since the first isn't drawn then, so it is found again by its name, and
// by its place in the order only when no control has that name any more.
// The place alone isn't enough: saving the agent form adds a row, with a
// button, ahead of "Your own…".
pub(super) struct Opener {
    surface: Discriminant<Overlay>,
    name: Option<String>,
    steps: usize,
}

// That dialog is back: once it has been drawn, the keys go to the control
// named `name`, or else `steps` tabs on from its home.
pub(super) struct Returning {
    name: Option<String>,
    steps: usize,
    drawn: bool,
}

impl Workspace {
    // Tab or shift+tab, wherever the keys are: every binding of tab comes
    // here (Complete and Back in a dialog's field, NextControl and
    // PrevControl on a control, Next and Prev in a confirm).
    pub(super) fn tab_key(
        &mut self,
        forward: bool,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        match self.tab_claim(forward, window, cx) {
            TabClaim::Held => return,
            TabClaim::Completes => return self.complete_field(window, cx),
            TabClaim::None => {}
        }
        match &mut self.overlay {
            // The confirm moves its own focus between its two answers
            // (confirm.rs), which are no tab stops.
            Some(Overlay::Confirm(dialog)) => {
                let moved = match forward {
                    true => dialog.focus_last(),
                    false => dialog.focus_first(),
                };
                if moved {
                    cx.notify();
                }
            }
            Some(Overlay::Settings(_)) => self.settings_tab(forward, window, cx),
            Some(_) => self.tab_within(forward, window, cx),
            // The inline rename has nothing else to go to.
            None if self.rename.is_some() => {}
            None => self.tab_within(forward, window, cx),
        }
    }

    // The one list of who takes tab before the next control does.
    pub(super) fn tab_claim(&self, forward: bool, window: &Window, cx: &App) -> TabClaim {
        match &self.overlay {
            Some(Overlay::Confirm(dialog)) if !dialog.settled() => TabClaim::Held,
            _ if !forward => TabClaim::None,
            Some(Overlay::Picker(picker)) if picker.query.focus_handle(cx).is_focused(window) => {
                TabClaim::Completes
            }
            Some(Overlay::Library(library))
                if library.query.focus_handle(cx).is_focused(window) =>
            {
                TabClaim::Completes
            }
            Some(Overlay::NewTab(dialog)) if dialog.completes_on_tab(window, cx) => {
                TabClaim::Completes
            }
            _ => TabClaim::None,
        }
    }

    // What a field that claims tab does with it.
    fn complete_field(&mut self, window: &mut Window, cx: &mut Context<Workspace>) {
        match &mut self.overlay {
            Some(Overlay::Picker(_)) => self.toggle_inside(window, cx),
            Some(Overlay::Library(_)) => self.library_inside(window, cx),
            Some(Overlay::NewTab(_)) => {
                self.complete_new_tab(window, cx);
                cx.notify();
            }
            _ => {}
        }
    }

    // Tab and shift+tab. In an overlay the keys stay inside it, wrapping at
    // its ends; elsewhere they go through the window's controls.
    pub(super) fn tab_within(&mut self, forward: bool, window: &mut Window, cx: &mut App) {
        let root = self.overlay_root().or_else(|| self.look_root());
        if let Some(end) = window
            .focused(cx)
            .and_then(|focused| self.fx.segments_end(&focused, forward))
        {
            window.focus(&end, cx);
        }
        let start = window.focused(cx);
        // GPUI's tab order is the whole window's, so step until a stop
        // inside lands. Only the last focus counts for anything: nothing
        // hears of the ones passed on the way, since focus is only looked
        // at when the window next draws.
        for _ in 0..MOST_STOPS {
            if forward {
                window.focus_next(cx);
            } else {
                window.focus_prev(cx);
            }
            let Some(now) = window.focused(cx) else {
                break;
            };
            match &root {
                Some(root) if root.contains(&now, window) => return,
                None => return,
                _ => {}
            }
            if start.as_ref() == Some(&now) {
                break;
            }
        }
        // Round and back with nothing to stop at: the keys stay put.
        match start {
            Some(start) => window.focus(&start, cx),
            None => self.focus_active(window, cx),
        }
    }

    // The quick look over the window holds the keys like a dialog does.
    fn look_root(&self) -> Option<FocusHandle> {
        self.look.as_ref().map(|look| look.focus_handle())
    }

    // Whether the keys are on a control (controls::keyable) right now.
    pub(super) fn on_control(&self, window: &Window) -> bool {
        window
            .context_stack()
            .iter()
            .any(|context| context.contains(CONTROL))
    }

    // From the terminal to the first of the window's controls, and back.
    pub(super) fn focus_controls(
        &mut self,
        _: &FocusControls,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        // A confirm's keys are its own: tab, left and right move between
        // its answers and enter gives the one it marks. In other dialogs it
        // goes on to the next control, never doing a field's own tab.
        if let Some(Overlay::Confirm(_)) = &self.overlay {
            return;
        }
        if self.overlay.is_some() || self.look.is_some() {
            return self.tab_within(true, window, cx);
        }
        // From a toast it goes on to the window's buttons, so they are a
        // press away while toasts come and go; from those, back.
        let on_toast = self.keys_on_toast(window, cx);
        if self.on_control(window) && !on_toast {
            self.focus_active(window, cx);
            return;
        }
        // A toast first, while one is up: it goes on a timer.
        if !on_toast && self.focus_newest_toast(window, cx) {
            return;
        }
        // From nothing, the next stop is the window's first.
        window.blur(cx);
        window.focus_next(cx);
        if window.focused(cx).is_none() {
            self.focus_active(window, cx);
        }
        cx.notify();
    }

    pub(super) fn next_control(
        &mut self,
        _: &NextControl,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        self.tab_key(true, window, cx);
    }

    pub(super) fn prev_control(
        &mut self,
        _: &PrevControl,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        self.tab_key(false, window, cx);
    }

    // Esc on a control: in a dialog or the image viewer, what esc does
    // there; in the window, back to the terminal.
    pub(super) fn leave_control(
        &mut self,
        _: &LeaveControl,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        if self.overlay.is_some() {
            self.cancel(&crate::actions::Cancel, window, cx);
        } else if self.look.is_some() {
            self.close_look(&CloseLook, window, cx);
        } else {
            self.focus_active(window, cx);
        }
    }

    // `next` is opening. Over another kind of dialog, it remembers the
    // control there that had the keys; back to the dialog it was opened
    // from, the keys go to that control again (return_to_opener). Every
    // switch between two kinds is noted, nested or not: one that never
    // comes back leaves a note nothing reads, and the next switch or
    // closing the last dialog drops it.
    pub(super) fn note_opener(&mut self, next: &Overlay, window: &mut Window, cx: &mut App) {
        let next = discriminant(next);
        if let Some(opener) = self.opened_from.take_if(|opener| opener.surface == next) {
            self.returning = Some(Returning {
                name: opener.name,
                steps: opener.steps,
                drawn: false,
            });
            return;
        }
        let Some(open) = &self.overlay else {
            self.opened_from = None;
            return;
        };
        let surface = discriminant(open);
        if surface != next {
            let name = focused_name(window);
            let steps = self.steps_from_home(window, cx);
            self.opened_from = Some(Opener {
                surface,
                name,
                steps,
            });
        }
    }

    // The dialog coming back renamed the control it was opened from
    // ("Rename api" is "Rename web" once saved): the keys go to `name`.
    pub(super) fn return_to_control(&mut self, name: String) {
        if let Some(returning) = &mut self.returning {
            returning.name = Some(name);
        }
    }

    // How many tabs from the open dialog's home the keys are, by going
    // round from there; 0 when they are on the home or nowhere in it.
    fn steps_from_home(&mut self, window: &mut Window, cx: &mut App) -> usize {
        let Some(open) = &self.overlay else {
            return 0;
        };
        let home = self.overlay_home(open, cx);
        let Some(now) = window.focused(cx) else {
            return 0;
        };
        if now == home {
            return 0;
        }
        window.focus(&home, cx);
        let mut steps = 0;
        for step in 1..MOST_STOPS {
            self.tab_within(true, window, cx);
            match window.focused(cx) {
                Some(f) if f == now => {
                    steps = step;
                    break;
                }
                Some(f) if f == home => break,
                None => break,
                _ => {}
            }
        }
        window.focus(&now, cx);
        steps
    }

    // In render: the dialog that came back has been drawn once, so its
    // controls are in the tab order and the keys can go on to the opener.
    pub(super) fn return_to_opener(&mut self, window: &mut Window, cx: &mut Context<Workspace>) {
        let Some(returning) = &mut self.returning else {
            return;
        };
        if !returning.drawn {
            returning.drawn = true;
            window.request_animation_frame();
            return;
        }
        let Some(returning) = self.returning.take() else {
            return;
        };
        let Some(open) = &self.overlay else {
            return;
        };
        let home = self.overlay_home(open, cx);
        window.focus(&home, cx);
        // Once round from the home: the control by that name, else the
        // one at the place it had.
        let mut at_place = (returning.steps == 0).then(|| home.clone());
        let mut named = None;
        for step in 1..MOST_STOPS {
            self.tab_within(true, window, cx);
            let Some(now) = window.focused(cx) else {
                break;
            };
            if now == home {
                break;
            }
            if step == returning.steps {
                at_place = Some(now.clone());
            }
            if returning.name.is_some() && focused_name(window) == returning.name {
                named = Some(now);
                break;
            }
            if returning.name.is_none() && at_place.is_some() {
                break;
            }
        }
        if let Some(target) = named.or(at_place) {
            window.focus(&target, cx);
        }
        if let Some(Overlay::Settings(page)) = &self.overlay {
            page.reveal_focused(window);
        }
    }

    // Kept as the first overlay opens. Weak, so a tab closed meanwhile
    // lets its terminal go.
    pub(super) fn remember_keys(&mut self, window: &Window, cx: &App) {
        let tab = self.kennel.tab().map(|t| t.id);
        self.return_to = window.focused(cx).map(|h| (h.downgrade(), tab));
    }

    // After an overlay closes: back where the keys were, a find bar's field
    // or the button that opened it, as long as the same tab is open. An
    // overlay that went to another tab leaves them where focus_active put
    // them.
    pub(super) fn give_keys_back(&mut self, window: &mut Window, cx: &mut App) {
        let Some((handle, tab)) = self.return_to.take() else {
            return;
        };
        if self.overlay.is_some() || self.rename.is_some() || self.look.is_some() {
            return;
        }
        if tab != self.kennel.tab().map(|t| t.id) || !self.selection.is_empty() {
            return;
        }
        if let Some(handle) = handle.upgrade() {
            window.focus(&handle, cx);
        }
    }

    // What had the keys is gone (a toast's button timed out, a step at its
    // end, the sidebar hidden from its own button): they go to the open
    // overlay, or to the tab, instead of nowhere.
    pub(super) fn keys_lost(&mut self, window: &mut Window, cx: &mut Context<Workspace>) {
        if self.rename.is_some() {
            return;
        }
        match &self.overlay {
            Some(overlay) => {
                let home = self.overlay_home(overlay, cx);
                window.focus(&home, cx);
            }
            None => self.focus_active(window, cx),
        }
    }
}

// The name of the control that has the keys, as a screen reader reads it;
// None in a field or on nothing.
fn focused_name(window: &Window) -> Option<String> {
    window
        .context_stack()
        .into_iter()
        .rev()
        .find(|context| context.contains(crate::actions::CONTROL))
        .and_then(|control| {
            control
                .get(super::controls::CONTROL_NAME)
                .map(|n| n.to_string())
        })
}

#[cfg(test)]
mod tests {
    use crate::keys::ENTRIES;

    // The key that moves the keys to the buttons is one you can change,
    // and only works where a terminal could have them.
    #[test]
    fn the_buttons_have_a_key_of_their_own() {
        let entry = ENTRIES.iter().find(|e| e.id == "focus-controls").unwrap();
        assert!(entry.in_terminal());
        for system in [
            crate::platform::System::Linux,
            crate::platform::System::Windows,
            crate::platform::System::Mac,
        ] {
            assert!(!crate::keys::defaults(system, "focus-controls").is_empty());
        }
    }
}
