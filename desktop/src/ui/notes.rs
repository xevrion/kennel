// A line of your own on a tab, for remembering what it was for after a
// restart. It shows under the name on the tab's row, in the pane header and
// on a sleeping tab's card, and is edited in place on the row (or in the
// header while the sidebar is hidden), like a rename. An empty note clears.

use gpui_kit::component::input::InputState;
use gpui_kit::*;

use super::controls::{TOOLTIP_DELAY, icon, tooltip};
use super::marks;
use super::sidebar::ROW_X;
use super::style::{S2, S4, S8, S12, Type, TypeExt};
use super::tab_row::{Renaming, rename_input};
use super::theme::{self, Tokens};
use super::workspace::{SidebarMode, Workspace};
use crate::actions::NoteTab;
use crate::app::{Tab, tidy_note};
use crate::assets::NOTE;

// The longest a note is drawn in the pane header; the path gives way first.
const HEADER_NOTE: f32 = 280.;
// The least of it left in a narrow pane: a word and an ellipsis.
const NOTE_MIN: f32 = 64.;
// About how wide a character of Small text is, to size the header before
// layout.
const SMALL_ADVANCE: f32 = 6.5;

impl Workspace {
    // alt+shift+e: the active tab's note.
    pub(super) fn note_tab(&mut self, _: &NoteTab, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = (self.kennel.tab().map(|t| t.id)).filter(|_| self.overlay.is_none()) {
            self.start_note(id, window, cx);
        }
    }

    pub(super) fn start_note(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        self.start_rename(Renaming::Note(id), window, cx);
        if let Some(rename) = &self.rename {
            rename.input.update(cx, |input, cx| {
                input.set_placeholder("a note for this tab", window, cx);
            });
        }
    }

    // What the note field starts with.
    pub(super) fn note_text(&self, id: u64) -> Option<String> {
        let tab = self.kennel.by_id(id)?;
        Some(tab.spec.note.clone().unwrap_or_default())
    }

    fn note_input(&self, id: u64) -> Option<&Entity<InputState>> {
        self.rename
            .as_ref()
            .filter(|r| r.target == Renaming::Note(id))
            .map(|r| &r.input)
    }

    // The row's second line while the tab has a note.
    pub(super) fn row_note(&self, tab: &Tab, color: Hsla) -> Option<AnyElement> {
        let note = shown_note(tab)?;
        Some(
            div()
                .id(("row-note", tab.id))
                .flex_1()
                .min_w_0()
                .truncate()
                .typ(Type::Small)
                .text_color(color)
                .tooltip(tooltip(note.clone(), None))
                .tooltip_show_delay(TOOLTIP_DELAY)
                .child(note)
                .into_any_element(),
        )
    }

    // The field the note is written in, over the row's second line: its text
    // starts where the line's does, and its frame spills over the edges,
    // like a rename's. Laid over the row, so nothing under it moves.
    pub(super) fn row_note_field(&self, tab: &Tab, cx: &App) -> Option<Div> {
        let input = self.note_input(tab.id)?;
        let t = theme::tokens(cx);
        Some(
            div()
                .absolute()
                .left(px(ROW_X + marks::GLYPH + S8))
                .right(px(S8))
                // The second line ends 6 px above the row's bottom. Centered
                // on it the 24 px field would cut into the name, so it sits
                // a pixel lower.
                .bottom(px(1.))
                .flex()
                .typ(Type::Small)
                .child(rename_input(input, Type::Small, FontWeight::NORMAL, t)),
        )
    }

    // The note in the pane header, after the name, with about how wide it
    // is. While the sidebar is hidden the note is written here.
    pub(super) fn header_note(
        &self,
        tab: &Tab,
        mode: SidebarMode,
        t: &Tokens,
    ) -> Option<(AnyElement, Pixels)> {
        if mode == SidebarMode::Hidden
            && let Some(input) = self.note_input(tab.id)
        {
            // A little in from the name, which the frame would touch.
            let field = div()
                .flex()
                .ml(px(S4))
                .w(px(HEADER_NOTE))
                .typ(Type::Small)
                .child(rename_input(input, Type::Small, FontWeight::NORMAL, t));
            return Some((field.into_any_element(), px(HEADER_NOTE + S4)));
        }
        let note = shown_note(tab)?;
        let width = px((SMALL_ADVANCE * note.chars().count() as f32).min(HEADER_NOTE));
        // Shrinks in a narrow pane, once the path has given way.
        let el = div()
            .id("pane-note")
            .flex_shrink_1()
            .min_w(px(NOTE_MIN))
            .max_w(px(HEADER_NOTE))
            .truncate()
            .typ(Type::Small)
            .text_color(t.text_secondary)
            .tooltip(tooltip(note.clone(), None))
            .tooltip_show_delay(TOOLTIP_DELAY)
            .child(note);
        Some((el.into_any_element(), width))
    }

    // On a sleeping or exited tab's card, under what and where it is: the
    // first thing you read about a tab after a restart.
    pub(super) fn card_note(&self, tab: &Tab, glyph: f32, t: &Tokens) -> Option<Div> {
        let note = shown_note(tab)?;
        Some(
            div()
                .mt(px(S12))
                .pl(px(glyph + S8))
                .flex()
                .items_start()
                .gap(px(S8))
                // Centered on the first line of the note.
                .child(div().pt(px(S2)).child(icon(NOTE, 14., t.text_muted)))
                .child(
                    div()
                        .id("card-note")
                        .min_w_0()
                        .line_clamp(2)
                        .text_ellipsis()
                        .typ(Type::Body)
                        .text_color(t.text_secondary)
                        .tooltip(tooltip(note.clone(), None))
                        .tooltip_show_delay(TOOLTIP_DELAY)
                        .child(note),
                ),
        )
    }
}

// A note as it is drawn: one line, however tabs.json was edited.
fn shown_note(tab: &Tab) -> Option<String> {
    tab.spec.note.as_deref().and_then(tidy_note)
}
