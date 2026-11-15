//! Reaching every control from the keyboard. The buttons, switches and
//! segments in controls.rs are tab stops (controls::keyable); this is where
//! the keys move between them. In a dialog tab goes round its own controls
//! and never behind it; in the window, the focus-controls key moves the keys
//! from the terminal to the sidebar's and the pane's buttons, where tab goes
//! on and esc goes back. When an overlay closes, the keys go back to where
//! they were before it opened.

use gpui_kit::*;

use super::quicklook::CloseLook;
use super::workspace::{Overlay, Workspace};
use crate::actions::{CONTROL, FocusControls, LeaveControl, NextControl, PrevControl};

// More than any surface has, so going round always ends.
const MOST_STOPS: usize = 512;

impl Workspace {
    // Tab and shift+tab. In an overlay the keys stay inside it, wrapping at
    // its ends; elsewhere they go through the window's controls.
    pub(super) fn tab_within(&mut self, forward: bool, window: &mut Window, cx: &mut App) {
        let root = self.overlay_root().or_else(|| self.look_root());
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
        // its answers and enter gives the one it marks.
        if let Some(Overlay::Confirm(_)) = &self.overlay {
            return;
        }
        if self.overlay.is_some() || self.look.is_some() {
            return self.tab_within(true, window, cx);
        }
        if self.on_control(window) {
            self.focus_active(window, cx);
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
        self.tab_within(true, window, cx);
    }

    pub(super) fn prev_control(
        &mut self,
        _: &PrevControl,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        self.tab_within(false, window, cx);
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
