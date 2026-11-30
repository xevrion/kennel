// A line of your own on a tab, for remembering what it was for after a
// restart. It shows under the name on the tab's row, in the pane header and
// on a sleeping tab's card, and is edited in place on the row (or in the
// header while the sidebar is hidden), like a rename. An empty note clears.

use gpui_kit::component::input::InputState;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::controls::{icon, tooltip, tooltip_delay};
use super::sidebar::ROW_X;
use super::style::px;
use super::style::{ICON, S2, S4, S8, S12, Type, TypeExt, advance};
use super::tab_row::{LINE_2, Renaming, rename_input};
use super::theme::{self, Tokens};
use super::workspace::{SidebarMode, Workspace};
use crate::actions::NoteTab;
use crate::app::{Tab, tidy_note};
use crate::assets::NOTE;

// The longest a note is drawn in the pane header; the path gives way first.
const HEADER_NOTE: f32 = 280.;
// The least of it shown in a narrow pane, in characters: a word and an
// ellipsis. With less room the note is left out.
const NOTE_MIN: usize = 8;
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
                input.set_placeholder("A note for this tab", window, cx);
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
                .tooltip_show_delay(tooltip_delay())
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
                .left(px(ROW_X
                    + LINE_2
                    + super::tab_row::lead(tab, &self.kennel.tabs)))
                .right(px(S8))
                // The second line ends 6 px above the row's bottom. Centered
                // on it the 24 px field would cut into the name, so it sits
                // a pixel lower. A row of one line has it over the name.
                .when(self.prefs.two_line_rows, |el| el.bottom(px(1.)))
                .when(!self.prefs.two_line_rows, |el| {
                    el.top_0().bottom_0().items_center()
                })
                .flex()
                .typ(Type::Small)
                .child(rename_input(input, Type::Small, FontWeight::NORMAL, t)),
        )
    }

    // The note in the pane header, after the name. While the sidebar is
    // hidden the note is written here.
    pub(super) fn header_note(
        &self,
        tab: &Tab,
        mode: SidebarMode,
        t: &Tokens,
    ) -> Option<HeaderNote> {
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
            return Some(HeaderNote::Field(field.into_any_element()));
        }
        Some(HeaderNote::Text(shown_note(tab)?, t.text_secondary))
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
                .child(div().pt(px(S2)).child(icon(NOTE, ICON, t.text_muted)))
                .child(
                    div()
                        .id("card-note")
                        .min_w_0()
                        .line_clamp(2)
                        .text_ellipsis()
                        .typ(Type::Body)
                        .text_color(t.text_secondary)
                        .tooltip(tooltip(note.clone(), None))
                        .tooltip_show_delay(tooltip_delay())
                        .child(note),
                ),
        )
    }
}

// A note as it is drawn: one line, however tabs.json was edited.
fn shown_note(tab: &Tab) -> Option<String> {
    tab.spec.note.as_deref().and_then(tidy_note)
}

// The note in the pane header, before the header knows how much room is
// left for it.
pub(super) enum HeaderNote {
    // Being written, while the sidebar is hidden.
    Field(AnyElement),
    Text(String, Hsla),
}

impl HeaderNote {
    // The note in at most `room`, with about how wide it is. Cut by
    // characters with an ellipsis, like the path: text that only clips
    // would end mid-letter. None when not even a word would show.
    pub(super) fn fit(self, room: Pixels) -> Option<(AnyElement, Pixels)> {
        let (note, color) = match self {
            HeaderNote::Field(field) => return Some((field, px(HEADER_NOTE + S4))),
            HeaderNote::Text(note, color) => (note, color),
        };
        let most = (room.min(px(HEADER_NOTE)) / px(SMALL_ADVANCE))
            .floor()
            .max(0.) as usize;
        if most < NOTE_MIN {
            return None;
        }
        let (shown, used) = cut(&note, most);
        let el = div()
            .id("pane-note")
            .flex_none()
            .whitespace_nowrap()
            .typ(Type::Small)
            .text_color(color)
            .when(shown != note, |el| {
                el.tooltip(tooltip(note.clone(), None))
                    .tooltip_show_delay(tooltip_delay())
            })
            .child(shown);
        Some((el.into_any_element(), px(SMALL_ADVANCE * used as f32)))
    }
}

// The text in at most `most` characters' width, ending in an ellipsis
// when cut, and the width it takes.
fn cut(text: &str, most: usize) -> (String, usize) {
    let all: usize = text.chars().map(advance).sum();
    if all <= most {
        return (text.to_string(), all);
    }
    // One for the ellipsis.
    let mut used = 1;
    let mut kept = String::new();
    for c in text.chars() {
        if used + advance(c) > most {
            break;
        }
        used += advance(c);
        kept.push(c);
    }
    let trimmed = kept.trim_end();
    used -= kept.chars().count() - trimmed.chars().count();
    (format!("{trimmed}…"), used)
}

#[cfg(test)]
mod tests {
    use super::cut;

    #[test]
    fn a_long_note_is_cut_with_an_ellipsis() {
        assert_eq!(cut("waiting on ci", 20), ("waiting on ci".into(), 13));
        assert_eq!(cut("waiting on ci", 9).0, "waiting…");
        assert_eq!(cut("日本語のメモ", 7), ("日本語…".into(), 7));
    }
}
