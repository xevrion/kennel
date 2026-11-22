use std::ops::Range;

use gpui_kit::*;
use kennel::text::columns;

use super::TerminalView;

// What an input method is composing at the cursor: Pinyin letters before
// they become characters, kana before they are converted, a Hangul syllable
// still taking jamo, or a dead key's accent waiting for its letter. A
// program sees none of it until the input method commits, so a half typed
// syllable never reaches a shell or an agent's prompt.
#[derive(Default)]
pub(super) struct Composition {
    text: String,
    // The input method's caret, or the clause it is converting, inside
    // `text`, in UTF-16 units as the platform counts.
    selected: Range<usize>,
}

impl Composition {
    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    // The input method replaces the whole composition each time; a
    // terminal has no document for it to edit around. Without a
    // selection the caret sits at the end.
    fn mark(&mut self, text: &str, selected: Option<Range<usize>>) {
        self.text = text.to_string();
        let end = utf16_len(text);
        let selected = selected.unwrap_or(end..end);
        let start = selected.start.min(end);
        self.selected = start..selected.end.clamp(start, end);
    }

    // Text the input method committed, which goes to the program in place
    // of whatever was composing.
    fn commit(&mut self, text: &str) -> String {
        self.clear();
        text.to_string()
    }

    // The input method lets go and keeps the text as it stands (macOS's
    // unmarkText, a click away mid-syllable): it is committed as is.
    fn finish(&mut self) -> String {
        let text = std::mem::take(&mut self.text);
        self.clear();
        text
    }

    fn clear(&mut self) {
        self.text.clear();
        self.selected = 0..0;
    }

    // The pane lost the keys mid-composition (another tab, the switcher or
    // a dialog opened by a key). gpui doesn't tell the input method when
    // focus moves inside the window, so it composes on into whatever has
    // the keys now; text left here would keep holding back the keys it
    // passes on (enter, backspace, ctrl+c) once the pane is back. It is
    // dropped, never sent: the program sees only what was committed.
    pub(super) fn abandon(&mut self) {
        self.clear();
    }

    // While something is composing, keys the input method passes on stay
    // away from the program.
    pub(super) fn holds_keys(&self) -> bool {
        !self.is_empty()
    }

    fn marked(&self) -> Option<Range<usize>> {
        (!self.is_empty()).then(|| 0..utf16_len(&self.text))
    }

    // The caret or picked clause, as byte offsets into `text`, for drawing.
    pub fn selected_bytes(&self) -> Range<usize> {
        byte_at(&self.text, self.selected.start)..byte_at(&self.text, self.selected.end)
    }

    // Where the platform's `range` falls on the grid, starting from the
    // cursor's cell: the first column, the row and how many columns it
    // spans, at least one, kept inside a grid `cols` wide.
    pub fn cells(&self, range: Range<usize>, cursor: (u16, u16), cols: u16) -> (u16, u16, u16) {
        let (col, row) = cursor;
        let (from, to) = (
            byte_at(&self.text, range.start),
            byte_at(&self.text, range.end),
        );
        let before = columns(&self.text[..from]);
        let within = columns(&self.text[from..to.max(from)]);
        let cols = cols.max(1);
        let start = (usize::from(col) + before).min(usize::from(cols - 1)) as u16;
        let span = within.clamp(1, usize::from(cols - start)) as u16;
        (start, row, span)
    }
}

// Text arrives here from the platform: plain typing, and input method
// commits and compositions. A terminal has no editable document, so the
// only text range it knows is the composition itself.
impl EntityInputHandler for TerminalView {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        adjusted: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<TerminalView>,
    ) -> Option<String> {
        let text = self.composition.text();
        let end = utf16_len(text);
        let start = range.start.min(end);
        let range = start..range.end.clamp(start, end);
        *adjusted = Some(range.clone());
        Some(text[byte_at(text, range.start)..byte_at(text, range.end)].to_string())
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<TerminalView>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.composition.selected.clone(),
            reversed: false,
        })
    }

    fn marked_text_range(
        &self,
        _: &mut Window,
        _: &mut Context<TerminalView>,
    ) -> Option<Range<usize>> {
        self.composition.marked()
    }

    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<TerminalView>) {
        let text = self.composition.finish();
        self.composed(text, cx);
    }

    fn replace_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        text: &str,
        _: &mut Window,
        cx: &mut Context<TerminalView>,
    ) {
        let text = self.composition.commit(text);
        self.composed(text, cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        text: &str,
        selected: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<TerminalView>,
    ) {
        self.composition.mark(text, selected);
        self.wake_blink(cx);
        cx.notify();
    }

    // The input method puts its candidates under the caret, or under the
    // clause it is converting, inside the composition.
    fn bounds_for_range(
        &mut self,
        range: Range<usize>,
        _: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<TerminalView>,
    ) -> Option<Bounds<Pixels>> {
        let geometry = self.geometry?;
        let (col, row, span) = self.composition.cells(range, self.ime_cell, geometry.cols);
        Some(geometry.cell_bounds(col, row, span))
    }

    fn character_index_for_point(
        &mut self,
        _: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<TerminalView>,
    ) -> Option<usize> {
        None
    }
}

impl TerminalView {
    // Committed text goes to the program as typed; an empty commit (the
    // input method cancelled with esc or backspace) sends nothing.
    fn composed(&mut self, text: String, cx: &mut Context<TerminalView>) {
        if text.is_empty() {
            cx.notify();
            return;
        }
        self.typed(text.into_bytes(), true, cx);
    }

    // Keys the input method passes on while it composes (an arrow it
    // doesn't use, say) stay away from the program, which would act on
    // them at a cursor the composition is drawn over.
    pub(super) fn composing(&self) -> bool {
        self.composition.holds_keys()
    }
}

fn utf16_len(text: &str) -> usize {
    text.encode_utf16().count()
}

// The byte offset of UTF-16 offset `at`, at most the end of `text`, and
// never inside a character.
fn byte_at(text: &str, at: usize) -> usize {
    let mut units = 0;
    for (i, c) in text.char_indices() {
        if units >= at {
            return i;
        }
        units += c.len_utf16();
    }
    text.len()
}

#[cfg(test)]
mod tests {
    use super::{Composition, Range};

    // What the program would be sent, and what is drawn, after each step.
    #[derive(Default)]
    struct Ime {
        composition: Composition,
        sent: String,
    }

    impl Ime {
        fn mark(&mut self, text: &str, selected: Option<std::ops::Range<usize>>) -> &mut Self {
            self.composition.mark(text, selected);
            self
        }

        fn commit(&mut self, text: &str) -> &mut Self {
            let text = self.composition.commit(text);
            self.sent.push_str(&text);
            self
        }

        fn finish(&mut self) -> &mut Self {
            let text = self.composition.finish();
            self.sent.push_str(&text);
            self
        }

        fn shows(&self) -> &str {
            self.composition.text()
        }
    }

    #[test]
    fn leaving_the_pane_mid_composition_drops_it_and_frees_the_keys() {
        let mut ime = Ime::default();
        ime.mark("ni", None);
        assert!(ime.composition.holds_keys());
        // What the pane's blur does.
        ime.composition.abandon();
        assert_eq!(ime.composition.marked(), None);
        assert!(
            !ime.composition.holds_keys(),
            "enter and ctrl+c reach the program again"
        );
        assert_eq!(ime.shows(), "");
        assert_eq!(ime.sent, "", "nothing half composed is sent");
        // The input method may still commit what it carried on composing.
        ime.mark("nihao", None).commit("你好");
        assert_eq!(ime.sent, "你好");
    }

    #[test]
    fn pinyin_sends_only_the_characters_picked() {
        let mut ime = Ime::default();
        for letters in ["n", "ni", "ni h", "ni ha", "ni hao"] {
            ime.mark(letters, None);
            assert_eq!(ime.shows(), letters);
            assert_eq!(ime.sent, "", "nothing reaches the program while composing");
        }
        assert_eq!(ime.composition.marked(), Some(0..6));
        ime.commit("你好");
        assert_eq!(ime.sent, "你好");
        assert!(ime.composition.is_empty());
        assert_eq!(ime.composition.marked(), None);
    }

    #[test]
    fn kotoeri_converts_a_clause_at_a_time() {
        let mut ime = Ime::default();
        ime.mark("k", None)
            .mark("か", None)
            .mark("かn", None)
            .mark("かな", None);
        // Space converts, with the first clause picked for the candidates.
        ime.mark("仮名", Some(0..2));
        assert_eq!(ime.composition.selected_bytes(), 0..6);
        assert_eq!(ime.sent, "");
        // The candidates sit under the picked clause: two wide characters
        // from the cursor at column 10.
        assert_eq!(ime.composition.cells(0..2, (10, 3), 80), (10, 3, 4));
        ime.commit("仮名");
        assert_eq!(ime.sent, "仮名");
    }

    #[test]
    fn korean_jamo_build_a_syllable_and_the_next_one_starts_composing() {
        let mut ime = Ime::default();
        ime.mark("ㅎ", None).mark("하", None).mark("한", None);
        assert_eq!(ime.sent, "");
        // ㄱ can't join 한, so 한 is committed and ㄱ starts the next one.
        ime.commit("한").mark("ㄱ", None);
        assert_eq!(ime.sent, "한");
        assert_eq!(ime.shows(), "ㄱ");
        ime.mark("그", None).mark("글", None);
        // Clicking away keeps the syllable as it stands.
        ime.finish();
        assert_eq!(ime.sent, "한글");
        assert!(ime.composition.is_empty());
    }

    #[test]
    fn a_dead_key_waits_for_its_letter() {
        let mut ime = Ime::default();
        ime.mark("´", Some(1..1));
        assert_eq!(ime.sent, "");
        ime.commit("é");
        assert_eq!(ime.sent, "é");
        // A dead key followed by one it doesn't combine with sends both.
        ime.mark("¨", None).commit("¨x");
        assert_eq!(ime.sent, "é¨x");
    }

    #[test]
    fn cancelling_a_composition_sends_nothing() {
        let mut ime = Ime::default();
        ime.mark("ni", None).mark("", None);
        assert!(ime.composition.is_empty());
        ime.finish();
        assert_eq!(ime.sent, "");
    }

    #[test]
    fn the_caret_follows_the_input_method_inside_the_composition() {
        let mut c = Composition::default();
        c.mark("ni hao", Some(2..2));
        assert_eq!(c.selected_bytes(), 2..2);
        assert_eq!(c.cells(2..2, (0, 0), 80), (2, 0, 1));
        // Past the end, and backwards, are kept inside the text.
        c.mark("ab", Some(5..9));
        assert_eq!(c.selected, 2..2);
        c.mark("abc", Some(Range { start: 2, end: 1 }));
        assert_eq!(c.selected, 2..2);
    }

    #[test]
    fn offsets_count_utf16_and_never_split_a_character() {
        let mut c = Composition::default();
        // 𠀋 takes two UTF-16 units and four bytes.
        c.mark("𠀋a", Some(2..3));
        assert_eq!(c.selected_bytes(), 4..5);
        assert_eq!(c.cells(2..3, (0, 0), 80), (2, 0, 1));
        // An offset in the middle of the pair lands after it.
        c.mark("𠀋a", Some(1..1));
        assert_eq!(c.selected_bytes(), 4..4);
    }

    #[test]
    fn the_candidates_stay_on_the_grid_at_its_right_edge() {
        let mut c = Composition::default();
        c.mark("你好", None);
        assert_eq!(c.cells(0..2, (78, 5), 80), (78, 5, 2));
        assert_eq!(c.cells(2..2, (78, 5), 80), (79, 5, 1));
        assert_eq!(c.cells(0..0, (0, 0), 0), (0, 0, 1));
    }
}
