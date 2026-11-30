// Turns the visible grid into what the element paints: merged background
// rects, block elements, and text segments that each become one shaped line.
// Pure, so it is tested without a window.

use alacritty_terminal::grid::Indexed;
use alacritty_terminal::index::Point;
use alacritty_terminal::selection::SelectionRange;
use alacritty_terminal::term::RenderableContent;
use alacritty_terminal::term::cell::{Cell, Flags};
use alacritty_terminal::term::color::Colors;
use alacritty_terminal::vte::ansi::{Color, CursorShape, NamedColor};
use gpui_kit::{Font, Hsla, StrikethroughStyle, TextRun, UnderlineStyle};

use super::blocks;
use super::find::Hit;
use super::metrics::TermFont;
use super::palette::{DIM_ALPHA, Palette};
use crate::ui::style::px;

pub struct BgRect {
    pub row: u16,
    pub col: u16,
    pub cells: u16,
    pub color: Hsla,
}

pub struct BlockCell {
    pub row: u16,
    pub col: u16,
    pub c: char,
    pub color: Hsla,
}

// Text starting at a cell. With `snap`, glyph n is placed at column col + n;
// wide chars and combining sequences get a segment of their own instead,
// because snapping counts glyphs, not columns.
pub struct Segment {
    pub row: u16,
    pub col: u16,
    pub text: String,
    pub runs: Vec<TextRun>,
    pub snap: bool,
}

pub struct CursorLayout {
    pub row: u16,
    pub col: u16,
    pub cells: u16,
    pub shape: CursorShape,
    pub color: Hsla,
    // The char under a block cursor, redrawn in the cursor text color.
    pub glyph: Option<Segment>,
}

#[derive(Default)]
pub struct GridLayout {
    pub bgs: Vec<BgRect>,
    pub blocks: Vec<BlockCell>,
    pub segments: Vec<Segment>,
    pub cursor: Option<CursorLayout>,
}

// How a cell's text is drawn; cells with equal ink share a run. The
// background is not part of it because the runs never paint one.
#[derive(Clone, PartialEq)]
struct Ink {
    fg: Hsla,
    font: usize,
    underline: Option<UnderlineStyle>,
    strike: bool,
}

impl Ink {
    fn decorated(&self) -> bool {
        self.underline.is_some() || self.strike
    }

    fn undecorated(&self) -> Ink {
        Ink {
            underline: None,
            strike: false,
            ..self.clone()
        }
    }

    fn run(&self, len: usize, font: &Font) -> TextRun {
        TextRun {
            len,
            font: font.clone(),
            color: self.fg,
            background_color: None,
            underline: self.underline,
            strikethrough: self.strike.then_some(StrikethroughStyle {
                thickness: px(1.),
                color: Some(self.fg),
            }),
        }
    }
}

struct UnderCursor {
    c: char,
    wide: bool,
    font: usize,
    // Blanks and block elements need no redrawn glyph.
    glyph: bool,
}

struct Builder<'a> {
    palette: &'a Palette,
    font: &'a TermFont,
    overrides: &'a Colors,
    selection: Option<SelectionRange>,
    // The find bar's current match on screen, drawn solid with its own text
    // color so it reads whatever the text under it was.
    current: &'a [Hit],
    default_bg: Hsla,
    out: GridLayout,
    open: Option<Segment>,
    open_ink: Option<Ink>,
    // Blanks seen after the open segment's last visible char. They join the
    // segment only if more text follows on the row, so rows end trimmed.
    blanks: usize,
    cursor: Point,
    under_cursor: Option<UnderCursor>,
}

pub fn build(
    content: RenderableContent<'_>,
    palette: &Palette,
    font: &TermFont,
    focused: bool,
    current: &[Hit],
) -> GridLayout {
    let mut b = Builder {
        palette,
        font,
        overrides: content.colors,
        selection: content.selection,
        current,
        default_bg: palette.background(),
        out: GridLayout::default(),
        open: None,
        open_ink: None,
        blanks: 0,
        cursor: content.cursor.point,
        under_cursor: None,
    };
    let offset = content.display_offset as i32;
    let mut row = None;
    for cell in content.display_iter {
        let y = (cell.point.line.0 + offset) as u16;
        if row != Some(y) {
            b.close();
            row = Some(y);
        }
        b.cell(y, &cell);
    }
    b.close();
    let rows = row.map_or(0, |r| i32::from(r) + 1);
    let cursor_row = content.cursor.point.line.0 + offset;
    if content.cursor.shape != CursorShape::Hidden && (0..rows).contains(&cursor_row) {
        b.out.cursor = Some(b.cursor(cursor_row as u16, content.cursor.shape, focused));
    }
    b.out
}

impl Builder<'_> {
    fn cell(&mut self, row: u16, cell: &Indexed<&Cell>) {
        let flags = cell.flags;
        if flags.contains(Flags::WIDE_CHAR_SPACER) {
            return;
        }
        let col = cell.point.column.0 as u16;
        let wide = flags.contains(Flags::WIDE_CHAR);
        let (ink, bg) = self.style(row, cell);
        self.background(row, col, if wide { 2 } else { 1 }, bg);

        let c = if flags.contains(Flags::LEADING_WIDE_CHAR_SPACER) {
            ' '
        } else {
            cell.c
        };
        // A space shows nothing but its background, which is drawn above.
        let shows = !flags.contains(Flags::HIDDEN) && (c != ' ' || ink.decorated());
        let block = blocks::is_block(c);
        if cell.point == self.cursor {
            self.under_cursor = Some(UnderCursor {
                c,
                wide,
                font: ink.font,
                glyph: shows && !block,
            });
        }
        if !shows {
            if self.open.is_some() {
                self.blanks += 1;
            }
        } else if block {
            self.close();
            self.out.blocks.push(BlockCell {
                row,
                col,
                c,
                color: ink.fg,
            });
        } else if let Some(extra) = cell.zerowidth() {
            let mut text = String::from(c);
            text.extend(extra);
            self.lone(row, col, text, &ink);
        } else if wide {
            self.lone(row, col, String::from(c), &ink);
        } else {
            self.push(row, col, c, ink);
        }
    }

    fn style(&self, row: u16, cell: &Indexed<&Cell>) -> (Ink, Hsla) {
        let flags = cell.flags;
        let mut fg = self.color(cell.fg);
        let mut bg = self.color(cell.bg);
        if flags.contains(Flags::DIM) {
            fg = fg.opacity(DIM_ALPHA);
        }
        if flags.contains(Flags::INVERSE) {
            std::mem::swap(&mut fg, &mut bg);
        }
        let col = cell.point.column.0 as u16;
        if (self.current.iter()).any(|hit| hit.row == row && (hit.first..=hit.last).contains(&col))
        {
            fg = self.palette.find_current_fg;
            bg = self.palette.find_current;
        }
        // A selection wins over a match: it is what a copy would take.
        if self.selection.is_some_and(|s| s.contains(cell.point)) {
            fg = self.palette.selection_fg;
            bg = self.palette.selection_bg;
        }
        let underline = flags
            .intersects(Flags::ALL_UNDERLINES)
            .then(|| UnderlineStyle {
                thickness: px(1.),
                color: Some(cell.underline_color().map_or(fg, |c| self.color(c))),
                wavy: flags.contains(Flags::UNDERCURL),
            });
        let ink = Ink {
            fg,
            font: TermFont::variant(flags.contains(Flags::BOLD), flags.contains(Flags::ITALIC)),
            underline,
            strike: flags.contains(Flags::STRIKEOUT),
        };
        (ink, bg)
    }

    fn color(&self, color: Color) -> Hsla {
        self.palette.resolve(color, self.overrides)
    }

    fn background(&mut self, row: u16, col: u16, cells: u16, color: Hsla) {
        if color == self.default_bg {
            return;
        }
        if let Some(last) = self.out.bgs.last_mut()
            && last.row == row
            && last.col + last.cells == col
            && last.color == color
        {
            last.cells += cells;
            return;
        }
        self.out.bgs.push(BgRect {
            row,
            col,
            cells,
            color,
        });
    }

    fn push(&mut self, row: u16, col: u16, c: char, ink: Ink) {
        if self.open.is_none() {
            self.open = Some(Segment {
                row,
                col,
                text: String::new(),
                runs: Vec::new(),
                snap: true,
            });
        }
        let blanks = std::mem::take(&mut self.blanks);
        if blanks > 0 {
            // A space looks the same in any color, so blanks extend the
            // current run instead of starting their own, unless that run
            // would underline or strike them.
            let last = self.open_ink.as_ref().filter(|last| last.decorated());
            let plain = last.map(Ink::undecorated);
            self.extend(&" ".repeat(blanks), plain);
        }
        let mut buf = [0; 4];
        self.extend(c.encode_utf8(&mut buf), Some(ink));
    }

    // Adds text to the open segment, in a new run when `ink` differs from
    // the last one; None keeps the last run.
    fn extend(&mut self, text: &str, ink: Option<Ink>) {
        let Some(segment) = &mut self.open else {
            return;
        };
        segment.text.push_str(text);
        match ink {
            Some(ink) if self.open_ink.as_ref() != Some(&ink) => {
                segment
                    .runs
                    .push(ink.run(text.len(), self.font.get(ink.font)));
                self.open_ink = Some(ink);
            }
            _ => {
                if let Some(run) = segment.runs.last_mut() {
                    run.len += text.len();
                }
            }
        }
    }

    // Emoji sequences and wide chars prefer color emoji.
    fn lone(&mut self, row: u16, col: u16, text: String, ink: &Ink) {
        self.close();
        let runs = vec![ink.run(text.len(), self.font.emoji(ink.font))];
        self.out.segments.push(Segment {
            row,
            col,
            text,
            runs,
            snap: false,
        });
    }

    fn close(&mut self) {
        if let Some(segment) = self.open.take() {
            self.out.segments.push(segment);
        }
        self.open_ink = None;
        self.blanks = 0;
    }

    fn cursor(&mut self, row: u16, shape: CursorShape, focused: bool) -> CursorLayout {
        let col = self.cursor.column.0 as u16;
        let shape = if focused {
            shape
        } else {
            CursorShape::HollowBlock
        };
        let color = self.color(Color::Named(NamedColor::Cursor));
        let under = self.under_cursor.take();
        let glyph = under
            .as_ref()
            .filter(|u| u.glyph && shape == CursorShape::Block)
            .map(|u| {
                let ink = Ink {
                    fg: self.palette.cursor_text,
                    font: u.font,
                    underline: None,
                    strike: false,
                };
                Segment {
                    row,
                    col,
                    text: String::from(u.c),
                    runs: vec![ink.run(u.c.len_utf8(), self.font.get(u.font))],
                    snap: false,
                }
            });
        CursorLayout {
            row,
            col,
            cells: if under.is_some_and(|u| u.wide) { 2 } else { 1 },
            shape,
            color,
            glyph,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::theme;
    use alacritty_terminal::index::{Column, Line, Side};
    use alacritty_terminal::selection::SelectionType;
    use kennel::term::Screen;

    struct Fixture {
        screen: Screen,
        palette: Palette,
        font: TermFont,
        ansi: [Hsla; 16],
    }

    fn fixture(cols: u16, rows: u16, bytes: &str) -> Fixture {
        let tokens = theme::dark();
        let mut screen = Screen::new(cols, rows);
        screen.feed(bytes.as_bytes(), &tokens.terminal.query);
        Fixture {
            screen,
            palette: Palette::new(&tokens.terminal),
            font: TermFont::new(px(14.), 1.),
            ansi: tokens.terminal.ansi,
        }
    }

    impl Fixture {
        fn layout(&self, focused: bool) -> GridLayout {
            build(
                self.screen.content(),
                &self.palette,
                &self.font,
                focused,
                &[],
            )
        }
    }

    fn texts(layout: &GridLayout) -> Vec<(u16, u16, &str, bool)> {
        let segments = layout.segments.iter();
        segments
            .map(|s| (s.row, s.col, s.text.as_str(), s.snap))
            .collect()
    }

    fn run_lens(segment: &Segment) -> Vec<usize> {
        segment.runs.iter().map(|r| r.len).collect()
    }

    #[test]
    fn plain_rows_are_one_trimmed_segment_each() {
        let f = fixture(20, 3, "hello world   \r\n   indented");
        let layout = f.layout(true);
        assert_eq!(
            texts(&layout),
            [(0, 0, "hello world", true), (1, 3, "indented", true)]
        );
        assert_eq!(run_lens(&layout.segments[0]), [11]);
        assert!(layout.bgs.is_empty() && layout.blocks.is_empty());
    }

    #[test]
    fn style_changes_start_runs_but_blanks_do_not() {
        let f = fixture(
            30,
            2,
            "\x1b[31mred\x1b[0m \x1b[32m \x1b[0mplain \x1b[1mbold",
        );
        let layout = f.layout(true);
        assert_eq!(texts(&layout), [(0, 0, "red  plain bold", true)]);
        let segment = &layout.segments[0];
        assert_eq!(run_lens(segment), [5, 6, 4]);
        assert_eq!(segment.runs[0].color, f.ansi[1]);
        assert_eq!(segment.runs[2].font.weight, gpui_kit::FontWeight::BOLD);
        assert_eq!(segment.runs[1].font, segment.runs[0].font);
    }

    #[test]
    fn wide_and_combining_chars_stand_alone() {
        let f = fixture(20, 2, "a你b e\u{301}x");
        let layout = f.layout(true);
        assert_eq!(
            texts(&layout),
            [
                (0, 0, "a", true),
                (0, 1, "你", false),
                (0, 3, "b", true),
                (0, 5, "e\u{301}", false),
                (0, 6, "x", true),
            ]
        );
    }

    #[test]
    fn backgrounds_merge_along_a_row() {
        let f = fixture(20, 3, "\x1b[44m  ab\x1b[0m x\r\n\x1b[44m你\x1b[41mz");
        let layout = f.layout(true);
        let bgs: Vec<_> = layout.bgs.iter().map(|b| (b.row, b.col, b.cells)).collect();
        assert_eq!(bgs, [(0, 0, 4), (1, 0, 2), (1, 2, 1)]);
        assert_eq!(layout.bgs[0].color, f.ansi[4]);
        assert_eq!(texts(&layout)[0], (0, 2, "ab x", true));
    }

    #[test]
    fn inverse_dim_and_hidden() {
        let f = fixture(20, 2, "\x1b[7mI\x1b[0m\x1b[2mD\x1b[0m\x1b[8mH\x1b[0m");
        let layout = f.layout(true);
        assert_eq!(layout.bgs.len(), 1);
        assert_eq!(layout.bgs[0].color, theme::dark().terminal.foreground);
        assert_eq!(texts(&layout), [(0, 0, "ID", true)]);
        let runs = &layout.segments[0].runs;
        assert_eq!(runs[0].color, theme::dark().terminal.background);
        assert_eq!(runs[1].color.a, DIM_ALPHA);
    }

    #[test]
    fn block_elements_become_quads() {
        let f = fixture(20, 2, "x\u{2590}\u{259b}\u{2588}y");
        let layout = f.layout(true);
        assert_eq!(texts(&layout), [(0, 0, "x", true), (0, 4, "y", true)]);
        let blocks: Vec<_> = layout.blocks.iter().map(|b| (b.col, b.c)).collect();
        assert_eq!(blocks, [(1, '\u{2590}'), (2, '\u{259b}'), (3, '\u{2588}')]);
    }

    #[test]
    fn claudes_corner_becomes_a_quad() {
        // As Claude prints a tool's result: "  ⎿  Read 142 lines".
        let f = fixture(20, 2, "  \u{23bf}  Read");
        let layout = f.layout(true);
        assert_eq!(texts(&layout), [(0, 5, "Read", true)]);
        let blocks: Vec<_> = layout.blocks.iter().map(|b| (b.col, b.c)).collect();
        assert_eq!(blocks, [(2, '\u{23bf}')]);
    }

    #[test]
    fn underlines_and_strikeout() {
        let f = fixture(
            20,
            2,
            "\x1b[4mu\x1b[4:3mc\x1b[0m\x1b[9ms\x1b[0m\x1b[4m \x1b[0m",
        );
        let layout = f.layout(true);
        assert_eq!(texts(&layout), [(0, 0, "ucs ", true)]);
        let runs = &layout.segments[0].runs;
        assert!(runs[0].underline.is_some_and(|u| !u.wavy));
        assert!(runs[1].underline.is_some_and(|u| u.wavy));
        assert!(runs[2].strikethrough.is_some() && runs[2].underline.is_none());

        // Blanks between words do not carry the decoration across.
        let f = fixture(20, 2, "\x1b[4mab\x1b[0m  c");
        let layout = f.layout(true);
        assert_eq!(texts(&layout), [(0, 0, "ab  c", true)]);
        let runs = &layout.segments[0].runs;
        assert_eq!(run_lens(&layout.segments[0]), [2, 3]);
        assert!(runs[0].underline.is_some() && runs[1].underline.is_none());
    }

    #[test]
    fn cursor_shapes_and_glyph() {
        let mut f = fixture(20, 2, "ab\x1b[1D");
        let cursor = f.layout(true).cursor.unwrap();
        assert_eq!(
            (cursor.row, cursor.col, cursor.shape),
            (0, 1, CursorShape::Block)
        );
        assert_eq!(cursor.glyph.map(|g| g.text).as_deref(), Some("b"));
        let unfocused = f.layout(false).cursor.unwrap();
        assert_eq!(unfocused.shape, CursorShape::HollowBlock);
        assert!(unfocused.glyph.is_none());

        f.screen
            .feed("\x1b[C你\x1b[2D".as_bytes(), &theme::dark().terminal.query);
        assert_eq!(f.layout(true).cursor.unwrap().cells, 2);
        f.screen.feed(b"\x1b[?25l", &theme::dark().terminal.query);
        assert!(f.layout(true).cursor.is_none());
    }

    #[test]
    fn selection_paints_its_own_colors() {
        let mut f = fixture(20, 2, "hello world");
        let at = |col| Point::new(Line(0), Column(col));
        f.screen
            .start_selection(SelectionType::Simple, at(0), Side::Left);
        f.screen.update_selection(at(4), Side::Right);
        let layout = f.layout(true);
        let bgs: Vec<_> = layout.bgs.iter().map(|b| (b.col, b.cells)).collect();
        assert_eq!(bgs, [(0, 5)]);
        assert_eq!(layout.bgs[0].color, f.palette.selection_bg);
        assert_eq!(layout.segments[0].runs[0].color, f.palette.selection_fg);
    }

    #[test]
    fn the_current_match_is_solid_with_its_own_text() {
        let f = fixture(20, 2, "say \x1b[31mhello\x1b[0m there");
        let current = [Hit {
            row: 0,
            first: 4,
            last: 8,
            current: true,
        }];
        let layout = build(f.screen.content(), &f.palette, &f.font, true, &current);
        let bgs: Vec<_> = layout.bgs.iter().map(|b| (b.col, b.cells)).collect();
        assert_eq!(bgs, [(4, 5)]);
        assert_eq!(layout.bgs[0].color, f.palette.find_current);
        let runs = &layout.segments[0].runs;
        assert_eq!(run_lens(&layout.segments[0]), [4, 6, 5]);
        assert_eq!(runs[1].color, f.palette.find_current_fg);
        assert_ne!(runs[1].color, f.ansi[1]);
    }

    #[test]
    fn scrolled_view_hides_the_cursor() {
        let mut f = fixture(10, 3, "");
        for i in 0..20 {
            f.screen.feed(
                format!("line{i}\r\n").as_bytes(),
                &theme::dark().terminal.query,
            );
        }
        f.screen.scroll(5);
        let layout = f.layout(true);
        assert_eq!(texts(&layout)[0], (0, 0, "line13", true));
        assert!(layout.cursor.is_none());
    }
}
