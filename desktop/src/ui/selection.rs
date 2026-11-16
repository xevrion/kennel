// Several tabs picked in the sidebar to act on at once: sleep, wake, close
// or move them together. The open tab is something else: it is the one the
// pane shows, and a selection may hold it or not.

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::controls::{TOOLTIP_DELAY, ringed, tooltip};
use super::sidebar::Row;
use super::style::px;
use super::style::{R_SM, S2, S4, S6, Type, TypeExt};
use super::theme::Tokens;
use super::workspace::Workspace;
use crate::platform::System;
use crate::terminal::link_held;

// What a click on a row does to the selection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Click {
    // Opens the tab and clears the selection.
    Plain,
    // ctrl+click, cmd+click on a Mac: in or out of the selection.
    Toggle,
    // shift+click: every row from the last one clicked.
    Range,
}

// Toggling takes the same modifier as opening a link in a terminal: cmd on
// a Mac, where ctrl+click is a right click, and ctrl elsewhere. Shift wins
// when both are held, as in a file manager.
pub fn click_of(mods: Modifiers, system: System) -> Click {
    if mods.shift {
        Click::Range
    } else if link_held(mods, system) {
        Click::Toggle
    } else {
        Click::Plain
    }
}

#[derive(Default)]
pub struct Selection {
    // By tab id, since indexes shift as tabs move and close.
    ids: Vec<u64>,
    // The row clicked last, where a shift+click's range starts.
    anchor: Option<u64>,
}

impl Selection {
    // `rows` is the tabs with a row in the sidebar, top to bottom, and
    // `active` the open tab, where a range starts when nothing was clicked
    // yet. Returns whether the selection changed.
    pub fn click(&mut self, id: u64, how: Click, rows: &[u64], active: Option<u64>) -> bool {
        let before = self.ids.clone();
        match how {
            Click::Plain => {
                self.ids.clear();
                self.anchor = Some(id);
            }
            Click::Toggle => {
                match self.ids.iter().position(|&i| i == id) {
                    Some(at) => {
                        self.ids.remove(at);
                    }
                    None => self.ids.push(id),
                }
                self.anchor = Some(id);
            }
            // The anchor stays, so a second shift+click changes the range
            // from the same row instead of adding to it.
            Click::Range => {
                let from = self.anchor.or(active).unwrap_or(id);
                self.ids = range(rows, from, id);
                self.anchor = Some(from);
            }
        }
        self.ids != before
    }

    pub fn clear(&mut self) -> bool {
        let had = !self.ids.is_empty();
        self.ids.clear();
        had
    }

    pub fn contains(&self, id: u64) -> bool {
        self.ids.contains(&id)
    }

    pub fn len(&self) -> usize {
        self.ids.len()
    }

    pub fn is_empty(&self) -> bool {
        self.ids.is_empty()
    }

    // Tabs that closed, or lost their row to a folded folder or hidden
    // sleep, leave it: nothing acts on a tab you can't see picked.
    pub fn keep(&mut self, mut shown: impl FnMut(u64) -> bool) {
        self.ids.retain(|&id| shown(id));
        if self.anchor.is_some_and(|id| !shown(id)) {
            self.anchor = None;
        }
    }

    // The picked tabs in the order of `tabs`, the sidebar's, so what moves
    // together keeps its order.
    pub fn in_order(&self, tabs: impl IntoIterator<Item = u64>) -> Vec<u64> {
        tabs.into_iter().filter(|&id| self.contains(id)).collect()
    }
}

impl Workspace {
    // A click on the row of tab `id`. A selection takes the keys to the
    // list (focus_active), so esc clears it and enter wakes it.
    pub(super) fn select_row(
        &mut self,
        id: u64,
        how: Click,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let rows = self.row_tabs();
        let active = self.kennel.tab().map(|t| t.id);
        if self.selection.click(id, how, &rows, active) {
            self.focus_active(window, cx);
            cx.notify();
        }
    }

    // The caller says where the keys go.
    pub(super) fn clear_selection(&mut self, cx: &mut Context<Workspace>) -> bool {
        let had = self.selection.clear();
        if had {
            cx.notify();
        }
        had
    }

    // The selected tabs in sidebar order.
    pub(super) fn selected_tabs(&self) -> Vec<u64> {
        self.selection
            .in_order(self.kennel.tabs.iter().map(|t| t.id))
    }

    // What the tab keys act on: the selection, else the open tab.
    pub(super) fn key_targets(&self) -> Vec<u64> {
        match self.selection.is_empty() {
            true => self.kennel.tab().map(|t| t.id).into_iter().collect(),
            false => self.selected_tabs(),
        }
    }

    // Before each frame: tabs that closed or lost their row leave the
    // selection, and once it is gone the keys go back to the open tab.
    pub(super) fn keep_selection(&mut self, window: &mut Window, cx: &mut App) {
        if self.selection.is_empty() {
            return;
        }
        let k = &self.kennel;
        self.selection
            .keep(|id| k.index_of(id).is_some_and(|i| !k.hidden(i)));
        if self.selection.is_empty() && self.list_focus.is_focused(window) {
            self.focus_active(window, cx);
        }
    }

    // "3 selected" in the sidebar's header, or just the number when it is
    // narrow; a click clears the selection, as esc does.
    pub(super) fn render_selected_count(
        &self,
        words: bool,
        t: &Tokens,
        cx: &mut Context<Workspace>,
    ) -> Stateful<Div> {
        let count = self.selection.len();
        let (hover, pressed) = (t.hover, t.pressed);
        let label = format!("{count} selected, clear the selection");
        ringed(div().id("selected-count"), Role::Button, label, t)
            .flex()
            .flex_none()
            .items_center()
            .gap(px(S4))
            .h(px(24.))
            // Where the awake count sits, 8 px after the wordmark.
            .ml(px(S2))
            .px(px(S6))
            .rounded(px(R_SM))
            .typ(Type::Small)
            .text_color(t.text_secondary)
            .cursor_pointer()
            .hover(move |s| s.bg(hover))
            .active(move |s| s.bg(pressed))
            .tooltip(tooltip("Clear the selection", Some("esc")))
            .tooltip_show_delay(TOOLTIP_DELAY)
            .on_click(cx.listener(|this, _, window, cx| {
                if this.clear_selection(cx) {
                    this.focus_active(window, cx);
                }
            }))
            .child(div().typ(Type::Mono).child(count.to_string()))
            .when(words, |el| el.child("selected"))
    }

    // The tabs with a row in the sidebar, top to bottom.
    fn row_tabs(&self) -> Vec<u64> {
        self.rows()
            .iter()
            .filter_map(|p| match p.row {
                Row::Tab(i) => Some(self.kennel.tabs[i].id),
                Row::Folder(_) => None,
            })
            .collect()
    }
}

// The rows from `from` to `to`, both in, whichever comes first. Just `to`
// when `from` has no row any more.
fn range(rows: &[u64], from: u64, to: u64) -> Vec<u64> {
    let at = |id: u64| rows.iter().position(|&r| r == id);
    match (at(from), at(to)) {
        (Some(a), Some(b)) => rows[a.min(b)..=a.max(b)].to_vec(),
        _ => vec![to],
    }
}

#[cfg(test)]
mod tests {
    use super::{Click, Selection, click_of};
    use crate::platform::System;
    use gpui_kit::Modifiers;

    const ROWS: [u64; 5] = [10, 11, 12, 13, 14];

    #[test]
    fn ctrl_click_adds_and_takes_away() {
        let mut s = Selection::default();
        assert!(s.click(11, Click::Toggle, &ROWS, Some(10)));
        assert!(s.click(13, Click::Toggle, &ROWS, Some(10)));
        assert_eq!(s.in_order(ROWS), [11, 13]);
        // The open tab is not picked by being open.
        assert!(!s.contains(10));
        assert!(s.click(11, Click::Toggle, &ROWS, Some(10)));
        assert_eq!(s.in_order(ROWS), [13]);
    }

    #[test]
    fn shift_click_picks_the_rows_between() {
        let mut s = Selection::default();
        // Nothing clicked yet: the range starts at the open tab.
        s.click(13, Click::Range, &ROWS, Some(11));
        assert_eq!(s.in_order(ROWS), [11, 12, 13]);
        // Again from the same start, upwards this time.
        s.click(10, Click::Range, &ROWS, Some(11));
        assert_eq!(s.in_order(ROWS), [10, 11]);
        // From the row ctrl+clicked last.
        s.click(14, Click::Toggle, &ROWS, Some(11));
        s.click(12, Click::Range, &ROWS, Some(11));
        assert_eq!(s.in_order(ROWS), [12, 13, 14]);
    }

    #[test]
    fn a_plain_click_clears_it_and_starts_the_next_range() {
        let mut s = Selection::default();
        s.click(10, Click::Toggle, &ROWS, None);
        s.click(11, Click::Toggle, &ROWS, None);
        assert!(s.click(13, Click::Plain, &ROWS, None));
        assert!(s.is_empty());
        s.click(14, Click::Range, &ROWS, Some(10));
        assert_eq!(s.in_order(ROWS), [13, 14]);
        assert!(s.clear());
        assert!(!s.clear());
    }

    #[test]
    fn tabs_that_go_leave_it() {
        let mut s = Selection::default();
        for id in [10, 12, 14] {
            s.click(id, Click::Toggle, &ROWS, None);
        }
        s.keep(|id| id != 12 && id != 14);
        assert_eq!(s.in_order(ROWS), [10]);
        assert_eq!(s.len(), 1);
        // The anchor went with 14, so a range starts at the open tab.
        s.click(11, Click::Range, &ROWS, Some(13));
        assert_eq!(s.in_order(ROWS), [11, 12, 13]);
        // A range to a row that has no start any more is just that row.
        s.keep(|id| id != 13);
        s.click(14, Click::Range, &[10, 11, 12, 14], None);
        assert_eq!(s.in_order(ROWS), [14]);
    }

    #[test]
    fn the_toggling_modifier_is_the_systems_own() {
        let ctrl = Modifiers::control();
        let cmd = Modifiers::command();
        let shift = Modifiers::shift();
        assert_eq!(click_of(ctrl, System::Linux), Click::Toggle);
        assert_eq!(click_of(ctrl, System::Windows), Click::Toggle);
        assert_eq!(click_of(cmd, System::Linux), Click::Plain);
        assert_eq!(click_of(cmd, System::Mac), Click::Toggle);
        // On a Mac ctrl+click is a right click, not a toggle.
        assert_eq!(click_of(ctrl, System::Mac), Click::Plain);
        for system in [System::Linux, System::Mac, System::Windows] {
            assert_eq!(click_of(shift, system), Click::Range);
            assert_eq!(click_of(Modifiers::none(), system), Click::Plain);
        }
    }
}
