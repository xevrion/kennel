use std::ops::Range;

use gpui_kit::*;

use super::TerminalView;

// Text arrives here from the platform: plain typing, and input method
// commits and compositions. A terminal has no editable document, so the
// only text range it knows is the composition itself.
impl EntityInputHandler for TerminalView {
    fn text_for_range(
        &mut self,
        _: Range<usize>,
        _: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<TerminalView>,
    ) -> Option<String> {
        None
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<TerminalView>,
    ) -> Option<UTF16Selection> {
        let end = utf16_len(&self.preedit);
        Some(UTF16Selection {
            range: end..end,
            reversed: false,
        })
    }

    fn marked_text_range(
        &self,
        _: &mut Window,
        _: &mut Context<TerminalView>,
    ) -> Option<Range<usize>> {
        (!self.preedit.is_empty()).then(|| 0..utf16_len(&self.preedit))
    }

    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<TerminalView>) {
        self.preedit.clear();
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        text: &str,
        _: &mut Window,
        cx: &mut Context<TerminalView>,
    ) {
        self.preedit.clear();
        self.input(text.as_bytes().to_vec(), true, cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        text: &str,
        _: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<TerminalView>,
    ) {
        self.preedit = text.to_string();
        cx.notify();
    }

    // The input method puts its popup next to the cursor cell.
    fn bounds_for_range(
        &mut self,
        _: Range<usize>,
        _: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<TerminalView>,
    ) -> Option<Bounds<Pixels>> {
        let (col, row) = self.ime_cell;
        Some(self.geometry?.cell_bounds(col, row, 1))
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

fn utf16_len(text: &str) -> usize {
    text.encode_utf16().count()
}
