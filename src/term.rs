use std::collections::BTreeMap;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use alacritty_terminal::event::{Event, EventListener, WindowSize};
use alacritty_terminal::grid::{Dimensions, Grid, Scroll};
use alacritty_terminal::index::{Boundary, Column, Direction, Line, Point, Side};
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::term::cell::{Cell, Flags};
use alacritty_terminal::term::search::{RegexIter, RegexSearch};
use alacritty_terminal::term::{ClipboardType, Config, Osc52, RenderableContent, Term, TermMode};
use alacritty_terminal::vte::ansi::{CursorShape, CursorStyle, NamedColor, Processor};

use crate::program_status::{self, Said};
use crate::resume::{self, Reports, Verdict};
use crate::search::{self, Hit};
use crate::text::{FirstLine, clean_copy};

pub use alacritty_terminal::term::search::Match;
pub use alacritty_terminal::vte::ansi::Rgb;

pub const SCROLLBACK: usize = 2000;

// Finding stops counting here: one common letter in a full scrollback would
// otherwise list most of its cells.
pub const FIND_LIMIT: usize = 1000;

// How many lines `find_first` has turned into text, so a test can tell it
// builds each line once, not once per match.
#[cfg(test)]
thread_local! {
    static LINES_BUILT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

// alacritty_terminal 0.26 loops forever allocating when a grid holding a wide
// char is resized to one column, and panics printing a wide char there.
pub const GRID_MIN_COLS: u16 = 2;
pub const GRID_MIN_ROWS: u16 = 1;

// Front ends that never learn the real cell size answer pixel queries with a
// typical one, which keeps the answers plausible.
const DEFAULT_CELL_PX: (u16, u16) = (8, 16);

// How many lines with text at the top of a scrolled back view mark the
// place, and how long after the scrollback was cleared kennel goes on
// looking for them in what the program prints again (see Hold).
const MARK_LINES: usize = 3;
const HOLD_FOR: Duration = Duration::from_secs(2);

// What Screen::reset_modes feeds the terminal, in this order: the main
// screen first, since the other one has modes and a cursor of its own. The
// scroll region and origin mode go inside a saved cursor, as setting the
// region moves the cursor to the top, and the charsets and colors after it,
// since restoring the cursor brings back its charsets and colors too.
const RESET_MODES: &[u8] = concat!(
    // The main screen.
    "\x1b[?1049l",
    // The whole screen scrolls, the cursor where it was.
    "\x1b7\x1b[r\x1b[?6l\x1b8",
    // No mouse reports, in no special encoding.
    "\x1b[?1000l\x1b[?1002l\x1b[?1003l\x1b[?1005l\x1b[?1006l",
    // No focus reports, and pastes arrive as typing.
    "\x1b[?1004l\x1b[?2004l",
    // Plain cursor keys and keypad.
    "\x1b[?1l\x1b>",
    // The cursor shown, in the shape from settings.
    "\x1b[?25h\x1b[0 q",
    // Lines wrap, typing doesn't insert, and the wheel on the other screen
    // sends arrows, as a new terminal starts.
    "\x1b[?7h\x1b[4l\x1b[?1007h",
    // The usual charset in every slot, and the first in use, so a stray
    // line-drawing charset stops turning letters into box corners.
    "\x1b(B\x1b)B\x1b*B\x1b+B\x0f",
    // Plain text, out of any link.
    "\x1b[0m\x1b]8;;\x1b\\",
    // The theme's colors back, for every one a program changed.
    "\x1b]104\x1b\\\x1b]110\x1b\\\x1b]111\x1b\\\x1b]112\x1b\\",
)
.as_bytes();

// The most text a program may put on the clipboard at once (OSC 52). More
// than this is a program gone wrong, not a yank, and is left out.
pub const COPY_LIMIT: usize = 1024 * 1024;

// What a program asked to put on the clipboard with OSC 52, as vim's "+y,
// tmux and codex do, also over ssh. The desktop app writes it to the
// clipboard when the setting allows (ui/tabs.rs).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProgramCopy {
    Text(String),
    // Over COPY_LIMIT, with its size in bytes.
    TooLarge(usize),
}

impl ProgramCopy {
    fn of(text: String) -> ProgramCopy {
        if text.len() > COPY_LIMIT {
            ProgramCopy::TooLarge(text.len())
        } else {
            ProgramCopy::Text(text)
        }
    }
}

#[derive(Clone)]
struct Events(Sender<Event>);

impl EventListener for Events {
    fn send_event(&self, event: Event) {
        let _ = self.0.send(event);
    }
}

#[derive(Clone, Copy)]
struct Size {
    cols: usize,
    rows: usize,
}

impl Dimensions for Size {
    fn total_lines(&self) -> usize {
        self.rows
    }

    fn screen_lines(&self) -> usize {
        self.rows
    }

    fn columns(&self) -> usize {
        self.cols
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mouse {
    Off,
    Click,
    Drag,
    Motion,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Modes {
    pub app_cursor: bool,
    pub bracketed_paste: bool,
    pub mouse: Mouse,
    pub sgr_mouse: bool,
    pub alt_screen: bool,
    pub alt_scroll: bool,
    pub focus: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Colors {
    pub fg: Rgb,
    pub bg: Rgb,
}

pub struct Screen {
    term: Term<Events>,
    parser: Processor,
    events: Receiver<Event>,
    cols: u16,
    rows: u16,
    cell_px: (u16, u16),
    hold: Option<Hold>,
    // The most lines the scrollback keeps (configure).
    scrollback: usize,
    // Bells rung since `take_bells` last looked (kennel::signs). Counted
    // here, as alacritty parses them, so the BEL that ends an OSC string,
    // like a window title, is never taken for one.
    bells: usize,
    // The last copy a program asked for since `take_copy` looked; one
    // read's later copy replaces an earlier one, as the clipboard would.
    copy: Option<ProgramCopy>,
}

// A program that redraws everything (claude does at times) clears the
// scrollback with CSI 3 J and prints it all again. alacritty then puts the view back at the bottom, so someone
// reading back is thrown to the end. Before output lands kennel notes the
// lines at the top of a scrolled back view; when the scrollback is cleared
// under it, it finds those lines in what comes back and scrolls there.
// If they don't come back in time (a /clear, a different screen), the view
// stays at the bottom, as it would have.
struct Hold {
    // The marking lines' text, each with its row in the view.
    marks: Vec<(usize, String)>,
    // How far back the view was, to choose among copies of the same lines.
    offset: usize,
    since: Instant,
}

impl Screen {
    pub fn new(cols: u16, rows: u16) -> Screen {
        let (cols, rows) = (cols.max(GRID_MIN_COLS), rows.max(GRID_MIN_ROWS));
        let (tx, events) = channel();
        // Programs may write the clipboard but never read it: a read would
        // hand whatever you copied last, a password even, to any program
        // in any tab, or to a machine at the other end of ssh.
        let config = Config {
            scrolling_history: SCROLLBACK,
            osc52: Osc52::OnlyCopy,
            ..Config::default()
        };
        let term = Term::new(config, &size(cols, rows), Events(tx));
        Screen {
            term,
            parser: Processor::new(),
            events,
            cols,
            rows,
            cell_px: DEFAULT_CELL_PX,
            hold: None,
            scrollback: SCROLLBACK,
            bells: 0,
            copy: None,
        }
    }

    pub fn take_bells(&mut self) -> usize {
        std::mem::take(&mut self.bells)
    }

    pub fn take_copy(&mut self) -> Option<ProgramCopy> {
        self.copy.take()
    }

    pub fn feed(&mut self, bytes: &[u8], colors: &Colors) -> Vec<u8> {
        let before = self.view_marks();
        self.parser.advance(&mut self.term, bytes);
        self.keep_view(before);
        let mut reply = xtversion_reply(bytes);
        if contains(bytes, b"\x1b]7501;?") {
            reply.extend_from_slice(b"\x1b]7501;?\x1b\\");
        }
        while let Ok(event) = self.events.try_recv() {
            match event {
                Event::PtyWrite(text) => reply.extend_from_slice(text.as_bytes()),
                Event::ColorRequest(index, format) => {
                    let fallback = if index == NamedColor::Background as usize {
                        colors.bg
                    } else {
                        colors.fg
                    };
                    let rgb = self.term.colors()[index].unwrap_or(fallback);
                    reply.extend_from_slice(format(rgb).as_bytes());
                }
                Event::TextAreaSizeRequest(format) => {
                    let size = WindowSize {
                        num_lines: self.rows,
                        num_cols: self.cols,
                        cell_width: self.cell_px.0,
                        cell_height: self.cell_px.1,
                    };
                    reply.extend_from_slice(format(size).as_bytes());
                }
                Event::Bell => self.bells += 1,
                // The primary selection ('p' or 's') is left alone: it is
                // what you last selected in kennel, for a middle click.
                Event::ClipboardStore(ClipboardType::Clipboard, text) => {
                    self.copy = Some(ProgramCopy::of(text))
                }
                _ => {}
            }
        }
        reply
    }

    // Inside a synchronized update alacritty holds the frame back until the
    // end marker or this deadline, whichever comes first.
    pub fn sync_deadline(&self) -> Option<Instant> {
        self.parser.sync_timeout().sync_timeout()
    }

    pub fn flush(&mut self) {
        if self.sync_deadline().is_some_and(|at| at <= Instant::now()) {
            let before = self.view_marks();
            self.parser.stop_sync(&mut self.term);
            self.keep_view(before);
        }
    }

    // The view's place, while it is scrolled back: the first lines with
    // text from its top, and how far back it is.
    fn view_marks(&self) -> Option<(Vec<(usize, String)>, usize)> {
        let offset = self.scrolled();
        if offset == 0 {
            return None;
        }
        let top = -(offset as i32);
        let marks: Vec<(usize, String)> = (0..usize::from(self.rows))
            .map(|row| (row, self.row_text(Line(top + row as i32))))
            .filter(|(_, text)| !text.is_empty())
            .take(MARK_LINES)
            .collect();
        (!marks.is_empty()).then_some((marks, offset))
    }

    fn row_text(&self, line: Line) -> String {
        let row = &self.term.grid()[line];
        let text: String = (0..self.term.columns()).map(|x| row[Column(x)].c).collect();
        text.trim_end_matches(' ').to_string()
    }

    // Whether a row reads `text`, compared cell by cell without building
    // it: looking for a place reads the whole scrollback after each read.
    fn row_is(&self, line: Line, text: &str) -> bool {
        let row = &self.term.grid()[line];
        let mut chars = text.chars();
        (0..self.term.columns()).all(|x| match chars.next() {
            Some(c) => row[Column(x)].c == c,
            None => row[Column(x)].c == ' ',
        }) && chars.next().is_none()
    }

    // After output: if it cleared the scrollback under a view that was
    // scrolled back, look for the view's place until it comes back.
    fn keep_view(&mut self, before: Option<(Vec<(usize, String)>, usize)>) {
        let alt = self.term.mode().contains(TermMode::ALT_SCREEN);
        if let Some((marks, offset)) = before
            && self.scrolled() == 0
            && !alt
        {
            self.hold = Some(Hold {
                marks,
                offset,
                since: Instant::now(),
            });
        }
        let Some(hold) = &self.hold else {
            return;
        };
        if alt || hold.since.elapsed() > HOLD_FOR {
            self.hold = None;
            return;
        }
        if let Some(offset) = self.find_marks(hold) {
            self.hold = None;
            self.term.scroll_display(Scroll::Delta(offset as i32));
        }
    }

    // The offset that puts the held lines back where they were in the view,
    // of all the places they appear the one nearest how far back it was.
    // None while they aren't all there.
    fn find_marks(&self, hold: &Hold) -> Option<usize> {
        let grid = self.term.grid();
        let (first_row, first) = hold.marks.first()?;
        let top = grid.topmost_line().0;
        let bottom = grid.bottommost_line().0;
        (top..=bottom)
            .filter(|&at| self.row_is(Line(at), first))
            .filter_map(|at| {
                // Where the view's top would be, and whether the rest match.
                let view_top = at - *first_row as i32;
                let all = hold.marks.iter().all(|(row, text)| {
                    let line = view_top + *row as i32;
                    line <= bottom && self.row_is(Line(line), text)
                });
                // At the live screen's top or below it they may still move
                // up as more comes, and showing them there needs no scroll.
                (all && view_top < 0).then_some((-view_top) as usize)
            })
            .min_by_key(|offset| offset.abs_diff(hold.offset))
    }

    pub fn resize(&mut self, cols: u16, rows: u16) {
        self.cols = cols.max(GRID_MIN_COLS);
        self.rows = rows.max(GRID_MIN_ROWS);
        self.term.resize(size(self.cols, self.rows));
    }

    pub fn size(&self) -> (u16, u16) {
        (self.cols, self.rows)
    }

    pub fn set_cell_px(&mut self, width: u16, height: u16) {
        self.cell_px = (width, height);
    }

    // How many lines the scrollback keeps and the cursor shown where the
    // program sets none. Fewer lines than it holds drops the oldest; a
    // cursor the program chose (CSI q) stays until it resets it.
    pub fn configure(&mut self, scrollback: usize, cursor: CursorShape) {
        let config = Config {
            scrolling_history: scrollback,
            default_cursor_style: CursorStyle {
                shape: cursor,
                blinking: false,
            },
            ..Config::default()
        };
        self.term.set_options(config);
        self.scrollback = scrollback;
    }

    // The most lines the scrollback keeps.
    pub fn scrollback(&self) -> usize {
        self.scrollback
    }

    // A scroll of your own ends any looking for where you were.
    pub fn scroll(&mut self, lines: i32) {
        self.hold = None;
        self.term.scroll_display(Scroll::Delta(lines));
    }

    pub fn scroll_to_bottom(&mut self) {
        self.hold = None;
        self.term.scroll_display(Scroll::Bottom);
    }

    pub fn scrolled(&self) -> usize {
        self.term.grid().display_offset()
    }

    // How many lines there are above the screen to scroll back through.
    pub fn history(&self) -> usize {
        self.term.grid().history_size()
    }

    // Where the query `find_query` compiled appears in the scrollback and on
    // screen, top to bottom, following lines that wrap. Past FIND_LIMIT the
    // oldest matches are the ones left out: the newest are where you look.
    // Matches never overlap. RegexIter would go on from one cell left of a
    // match's end, so `\d+` over 42 would find 42 and then 4 as well; each
    // search here goes on from left of the last match's start.
    pub fn find(&self, query: &mut RegexSearch) -> Vec<Match> {
        let grid = self.term.grid();
        let top = Point::new(grid.topmost_line(), Column(0));
        let mut at = Point::new(grid.bottommost_line(), grid.last_column());
        let mut found: Vec<Match> = Vec::new();
        while found.len() < FIND_LIMIT {
            let Some(next) = self.term.regex_search_left(query, at, top) else {
                break;
            };
            let start = *next.start();
            found.push(next);
            if start <= top {
                break;
            }
            at = self
                .term
                .expand_wide(start, Direction::Left)
                .sub(&self.term, Boundary::None, 1);
        }
        found.reverse();
        found
    }

    // The newest `cap` lines the query `search_query` compiled appears in,
    // looking back from the end, each with its last match: what a program
    // printed last is what you are looking for. A line that wraps is one
    // line. Gives up after FIND_LIMIT matches, as `find` does.
    pub fn find_first(&self, query: &mut RegexSearch, cap: usize) -> Vec<Found> {
        let grid = self.term.grid();
        let top = Point::new(grid.topmost_line(), Column(0));
        let bottom = Point::new(grid.bottommost_line(), grid.last_column());
        let mut found: Vec<Found> = Vec::new();
        // The rows of the line found last. Matches come newest first, so the
        // rest of that line's matches follow and are skipped before any text
        // is built: one line wrapped across the whole scrollback would
        // otherwise be rebuilt for each of its matches.
        let mut seen: Option<(Line, Line)> = None;
        for at in RegexIter::new(bottom, top, Direction::Left, &self.term, query).take(FIND_LIMIT) {
            if found.len() >= cap {
                break;
            }
            let row = at.start().line;
            if seen.is_some_and(|(first, last)| (first..=last).contains(&row)) {
                continue;
            }
            let rows = self.line_rows(row);
            seen = Some(rows);
            let (text, cells) = self.line_text(rows);
            let line = text.trim().to_string();
            let start = cells.iter().find(|(p, _)| p >= at.start());
            let end = cells.iter().rev().find(|(p, _)| p <= at.end());
            let (Some(&(point, start)), Some(&(_, end))) = (start, end) else {
                continue;
            };
            let end = end + text[end..].chars().next().map_or(0, char::len_utf8);
            // The indent and the padding to the edge only take room.
            let lead = text.len() - text.trim_start().len();
            let text = &text[lead.min(start)..text.trim_end().len().max(end)];
            let shift = lead.min(start);
            found.push(Found {
                at: point,
                row: (point.line.0 - grid.topmost_line().0) as usize + 1,
                hit: search::snippet(text, start - shift..end - shift),
                mark: (grid.display_offset(), grid.history_size()),
                line,
            });
        }
        found
    }

    // The text of the line a row is part of, following the rows it wraps
    // from and onto, without the indent and the padding to the edge: what
    // Found's `line` holds.
    pub fn line_at(&self, row: Line) -> String {
        self.line_text(self.line_rows(row)).0.trim().to_string()
    }

    // The first and last rows of the logical line a row is part of, following
    // the rows it wraps from and onto.
    fn line_rows(&self, line: Line) -> (Line, Line) {
        let grid = self.term.grid();
        let cols = grid.columns();
        let wraps = |y: i32| {
            grid[Line(y)][Column(cols - 1)]
                .flags
                .contains(Flags::WRAPLINE)
        };
        let (mut first, mut last) = (line.0, line.0);
        while first > grid.topmost_line().0 && wraps(first - 1) {
            first -= 1;
        }
        while last < grid.bottommost_line().0 && wraps(last) {
            last += 1;
        }
        (Line(first), Line(last))
    }

    // A logical line's rows as text, with where each cell's char starts in it.
    fn line_text(&self, (first, last): (Line, Line)) -> (String, Vec<(Point, usize)>) {
        #[cfg(test)]
        LINES_BUILT.with(|n| n.set(n.get() + 1));
        let grid = self.term.grid();
        let cols = grid.columns();
        let mut text = String::new();
        let mut cells = Vec::new();
        for y in first.0..=last.0 {
            let row = &grid[Line(y)];
            for x in 0..cols {
                let cell = &row[Column(x)];
                if cell
                    .flags
                    .intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)
                {
                    continue;
                }
                cells.push((Point::new(Line(y), Column(x)), text.len()));
                text.push(cell.c);
            }
        }
        (text, cells)
    }

    // Scrolls the view so `line` is on screen. A line that was off screen
    // lands in the middle, with the lines around it for context.
    pub fn reveal(&mut self, line: Line) {
        let offset = self.scrolled() as i32;
        let rows = i32::from(self.rows);
        if (0..rows).contains(&(line.0 + offset)) {
            return;
        }
        let wanted = rows / 2 - line.0;
        self.hold = None;
        self.term.scroll_display(Scroll::Delta(wanted - offset));
    }

    pub fn grid(&self) -> &Grid<Cell> {
        self.term.grid()
    }

    // Visible cells with their points, plus the selection, cursor, color
    // overrides and modes a renderer needs.
    pub fn content(&self) -> RenderableContent<'_> {
        self.term.renderable_content()
    }

    pub fn start_selection(&mut self, ty: SelectionType, point: Point, side: Side) {
        self.term.selection = Some(Selection::new(ty, point, side));
    }

    pub fn update_selection(&mut self, point: Point, side: Side) {
        if let Some(selection) = &mut self.term.selection {
            selection.update(point, side);
        }
    }

    pub fn clear_selection(&mut self) {
        self.term.selection = None;
    }

    pub fn selection_text(&self) -> Option<String> {
        self.term.selection_to_string()
    }

    // Everything there is to copy: the scrollback and the screen.
    pub fn select_all(&mut self) {
        let grid = self.term.grid();
        let top = Point::new(grid.topmost_line(), Column(0));
        let bottom = Point::new(grid.bottommost_line(), grid.last_column());
        let mut selection = Selection::new(SelectionType::Simple, top, Side::Left);
        selection.update(bottom, Side::Right);
        self.term.selection = Some(selection);
    }

    // Clears as a Mac's Terminal does with cmd+k: the scrollback goes, and
    // the cursor's line moves to the top with what is below it, so a
    // shell's prompt stays where you can type. Nothing reaches the program.
    // A program on the other screen (an editor, htop) owns every cell of it
    // and would draw over a change at once, so there only the scrollback
    // goes, which that screen has none of.
    pub fn clear(&mut self) {
        self.hold = None;
        self.term.selection = None;
        let alt = self.term.mode().contains(TermMode::ALT_SCREEN);
        let grid = self.term.grid_mut();
        let up = usize::try_from(grid.cursor.point.line.0).unwrap_or(0);
        if !alt && up > 0 {
            let rows = grid.screen_lines() as i32;
            grid.scroll_up(&(Line(0)..Line(rows)), up);
            grid.cursor.point.line = Line(0);
        }
        grid.clear_history();
    }

    // Puts back the modes a program that crashed or was killed left on, as
    // `reset` would, without touching the program or the scrollback: back
    // to the main screen, no mouse reports, no bracketed paste, the cursor
    // shown, plain text in the usual charset. Nothing reaches the program,
    // and what it printed stays. A synchronized update it never ended is
    // drawn first; the escape the reset starts with ends any sequence the
    // program left half sent, so that can't swallow what comes next.
    pub fn reset_modes(&mut self) {
        self.hold = None;
        self.parser.stop_sync(&mut self.term);
        self.parser.advance(&mut self.term, RESET_MODES);
    }

    // The selection as copy and the primary selection take it: see
    // text::clean_copy. `dedent` is for a program whose layout indents what
    // it prints (claude). A plain selection that began after the first
    // column cut its first line; a block selection cuts every line at the
    // same column, and a line selection none, so theirs count as whole.
    pub fn copy_text(&self, dedent: bool) -> Option<String> {
        let text = self.selection_text()?;
        let selection = self.term.selection.as_ref()?;
        let mut first = FirstLine::default();
        if !matches!(selection.ty, SelectionType::Block | SelectionType::Lines)
            && let Some(range) = selection.to_range(&self.term)
        {
            let row = &self.term.grid()[range.start.line];
            let spaces = (0..self.term.columns())
                .take_while(|&x| row[Column(x)].c == ' ')
                .count();
            first = FirstLine {
                column: range.start.column.0,
                indent: (spaces > 0 && spaces < self.term.columns()).then_some(spaces),
            };
        }
        Some(clean_copy(&text, dedent, first))
    }

    pub fn last_lines(&self, n: usize) -> Vec<String> {
        let grid = self.term.grid();
        let mut lines: Vec<String> = (0..grid.screen_lines())
            .map(|y| {
                let row = &grid[Line(y as i32)];
                let text: String = (0..grid.columns()).map(|x| row[Column(x)].c).collect();
                text.trim_end().to_string()
            })
            .collect();
        while lines.last().is_some_and(String::is_empty) {
            lines.pop();
        }
        let start = lines.len().saturating_sub(n);
        lines.split_off(start)
    }

    // The link under a visible cell: a hyperlink the program marked (OSC 8),
    // else a URL written out in the text, which may wrap onto more rows.
    pub fn link_at(&self, col: u16, row: u16) -> Option<Link> {
        let line = self.logical_line(row);
        let at = line.iter().position(|c| (c.col, c.row) == (col, row))?;
        let link = match &line[at].link {
            Some(url) => {
                let same = |c: &LineCell| c.link.as_ref() == Some(url);
                let start = line[..at]
                    .iter()
                    .rposition(|c| !same(c))
                    .map_or(0, |i| i + 1);
                let end = line[at..]
                    .iter()
                    .position(|c| !same(c))
                    .map_or(line.len(), |i| at + i);
                Some((url.clone(), start, end))
            }
            None => {
                let text: Vec<char> = line.iter().map(|c| c.c).collect();
                find_urls(&text)
                    .into_iter()
                    .find(|&(start, end)| (start..end).contains(&at))
                    .map(|(start, end)| (text[start..end].iter().collect(), start, end))
            }
        };
        let (url, start, end) = link.filter(|(url, _, _)| openable(url))?;
        let spans = spans(&line[start..end]);
        Some(Link { url, spans })
    }

    // Whether a visible cell is part of a hyperlink the program marked
    // (OSC 8), not only text that reads as a link.
    pub fn marked_at(&self, col: u16, row: u16) -> bool {
        self.logical_line(row)
            .iter()
            .any(|c| (c.col, c.row) == (col, row) && c.link.is_some())
    }

    // Like link_at, for whatever `find` picks out of the text of a logical
    // line (char ranges, end exclusive): the one under a visible cell, and
    // the cells it covers.
    pub fn find_at<T>(
        &self,
        col: u16,
        row: u16,
        find: impl Fn(&[char]) -> Vec<(usize, usize, T)>,
    ) -> Option<(T, Spans)> {
        let line = self.logical_line(row);
        let at = line.iter().position(|c| (c.col, c.row) == (col, row))?;
        let text: Vec<char> = line.iter().map(|c| c.c).collect();
        let (start, end, item) = find(&text)
            .into_iter()
            .find(|(start, end, _)| (*start..*end).contains(&at))?;
        Some((item, spans(&line[start..end.min(line.len())])))
    }

    // Every logical line in view, top first, with wrapped rows joined: what
    // the keyboard hints (crate::hints) label.
    pub fn shown_lines(&self) -> Vec<ShownLine> {
        let mut lines = Vec::new();
        let mut row = 0;
        while row < self.rows {
            let cells = self.logical_line(row);
            let last = cells.last().map_or(row, |c| c.row);
            lines.push(ShownLine {
                text: cells.iter().map(|c| c.c).collect(),
                links: cells.iter().map(|c| c.link.clone()).collect(),
                cells,
            });
            row = last + 1;
        }
        lines
    }

    // The text of every logical line, the scrollback's and the screen's,
    // oldest first, with wrapped rows joined.
    pub fn all_lines(&self) -> Vec<String> {
        let grid = self.term.grid();
        let cols = grid.columns();
        let mut lines = Vec::new();
        let mut text = String::new();
        for y in grid.topmost_line().0..grid.screen_lines() as i32 {
            let row = &grid[Line(y)];
            for x in 0..cols {
                let cell = &row[Column(x)];
                if !cell
                    .flags
                    .intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)
                {
                    text.push(cell.c);
                }
            }
            if !row[Column(cols - 1)].flags.contains(Flags::WRAPLINE) {
                lines.push(text.trim_end().to_string());
                text.clear();
            }
        }
        if !text.is_empty() {
            lines.push(text.trim_end().to_string());
        }
        lines
    }

    // The visible row and the rows it wraps from and onto, cell by cell,
    // without the spacer cells after wide chars. None past the last row: a
    // pointer kept from before a resize may be there.
    fn logical_line(&self, row: u16) -> Vec<LineCell> {
        if row >= self.rows {
            return Vec::new();
        }
        let grid = self.term.grid();
        let offset = grid.display_offset() as i32;
        let cols = grid.columns();
        let wraps = |y: i32| {
            let line = Line(y - offset);
            grid[line][Column(cols - 1)].flags.contains(Flags::WRAPLINE)
        };
        let rows = i32::from(self.rows);
        let mut first = i32::from(row);
        while first > 0 && wraps(first - 1) {
            first -= 1;
        }
        let mut last = i32::from(row);
        while last + 1 < rows && wraps(last) {
            last += 1;
        }
        let mut cells = Vec::new();
        for y in first..=last {
            let line = &grid[Line(y - offset)];
            for x in 0..cols {
                let cell = &line[Column(x)];
                if cell
                    .flags
                    .intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)
                {
                    continue;
                }
                cells.push(LineCell {
                    c: cell.c,
                    col: x as u16,
                    row: y as u16,
                    width: if cell.flags.contains(Flags::WIDE_CHAR) {
                        2
                    } else {
                        1
                    },
                    link: cell.hyperlink().map(|h| h.uri().to_string()),
                });
            }
        }
        cells
    }

    pub fn cursor(&self) -> Option<(u16, u16)> {
        let content = self.term.renderable_content();
        if content.cursor.shape == CursorShape::Hidden {
            return None;
        }
        let Point { line, column } = content.cursor.point;
        let row = line.0 + content.display_offset as i32;
        let visible = (0..i32::from(self.rows)).contains(&row) && column.0 < usize::from(self.cols);
        visible.then_some((column.0 as u16, row as u16))
    }

    pub fn modes(&self) -> Modes {
        let mode = *self.term.mode();
        let mouse = if mode.contains(TermMode::MOUSE_MOTION) {
            Mouse::Motion
        } else if mode.contains(TermMode::MOUSE_DRAG) {
            Mouse::Drag
        } else if mode.contains(TermMode::MOUSE_REPORT_CLICK) {
            Mouse::Click
        } else {
            Mouse::Off
        };
        Modes {
            app_cursor: mode.contains(TermMode::APP_CURSOR),
            bracketed_paste: mode.contains(TermMode::BRACKETED_PASTE),
            mouse,
            sgr_mouse: mode.contains(TermMode::SGR_MOUSE),
            alt_screen: mode.contains(TermMode::ALT_SCREEN),
            alt_scroll: mode.contains(TermMode::ALTERNATE_SCROLL),
            focus: mode.contains(TermMode::FOCUS_IN_OUT),
        }
    }
}

fn size(cols: u16, rows: u16) -> Size {
    Size {
        cols: usize::from(cols),
        rows: usize::from(rows),
    }
}

// A query for Screen::find, compiled once and kept while it stays the same,
// since building the search automata costs more than a search. The text is
// plain, not a pattern, and ignores case unless it has a capital letter
// (RegexSearch decides that). An empty query finds nothing.
pub fn find_query(text: &str) -> Option<RegexSearch> {
    if text.is_empty() {
        return None;
    }
    RegexSearch::new(&literal(text)).ok()
}

// How the find bar reads what is typed into it: matching case or ignoring
// it, and as plain text or as a regex.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FindMode {
    pub case: bool,
    pub regex: bool,
}

// Why the find bar can't search for a regex, which it then says rather
// than finding nothing: the pattern doesn't parse, or it does but is too big
// for the terminal's search engine (a long repeat of a Unicode class, like
// `\w{50}`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BadPattern {
    Invalid,
    TooComplex,
}

// The find bar's query for Screen::find, read as `mode` says. Unlike
// find_query, a capital doesn't turn case on: the mode alone says. An empty
// query finds nothing.
pub fn find_query_as(text: &str, mode: FindMode) -> Result<Option<RegexSearch>, BadPattern> {
    if text.is_empty() {
        return Ok(None);
    }
    // An inline flag, since RegexSearch would turn case on for any capital
    // in the pattern, the one in `\S` too.
    let flag = if mode.case { "(?-i)" } else { "(?i)" };
    if !mode.regex {
        return RegexSearch::new(&format!("{flag}{}", literal(text)))
            .map(Some)
            .map_err(|_| BadPattern::TooComplex);
    }
    let pattern = format!("{flag}{text}");
    if regex_syntax::Parser::new().parse(&pattern).is_err() {
        return Err(BadPattern::Invalid);
    }
    RegexSearch::new(&format!("{flag}{}", ascii_word_boundaries(text)))
        .map(Some)
        .map_err(|_| BadPattern::TooComplex)
}

// The search engine refuses Unicode word boundaries, which is what `\b` and
// `\B` mean by default, so they become ASCII ones: the same wherever words
// are ASCII, as in logs and code. `\b{start}` and the like keep their braces.
// An escaped backslash is left as it is.
fn ascii_word_boundaries(pattern: &str) -> String {
    let mut out = String::with_capacity(pattern.len());
    let mut chars = pattern.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some(b @ ('b' | 'B')) => {
                out.push_str("(?-u:\\");
                out.push(b);
                if chars.peek() == Some(&'{') {
                    for c in chars.by_ref() {
                        out.push(c);
                        if c == '}' {
                            break;
                        }
                    }
                }
                out.push(')');
            }
            Some(next) => {
                out.push(c);
                out.push(next);
            }
            None => out.push(c),
        }
    }
    out
}

// A query for Screen::find_first, taken the way search inside takes one
// (search::needle): the words in order, one space apart, in lower case, so
// RegexSearch ignores case. None when there is nothing to look for.
pub fn search_query(text: &str) -> Option<RegexSearch> {
    find_query(&search::needle(text)?)
}

// A line `find_first` found: where its match starts, which row that is
// counted from the top of the scrollback (the oldest row kept is 1), and the
// line around the match.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub at: Point,
    pub row: usize,
    pub hit: Hit,
    // Where the view and the scrollback stood then, as (display offset,
    // history lines), to tell later how far output has moved `at` (see
    // open_at in the desktop app's terminal/find.rs).
    pub mark: (usize, usize),
    // The whole line, as line_at gives it, to know it again once the
    // scrollback is full and `mark` can't tell how far it moved.
    pub line: String,
}

// The regex that matches `text` and nothing else: every char with a meaning
// in regex syntax is escaped, as regex_syntax::escape does.
fn literal(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if "\\.+*?()|[]{}^$#&-~".contains(c) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

// alacritty_terminal leaves XTVERSION to the embedder. A query split across two
// reads is missed; claude only uses the answer to pick workarounds.
fn xtversion_reply(bytes: &[u8]) -> Vec<u8> {
    let asked = contains(bytes, b"\x1b[>q") || contains(bytes, b"\x1b[>0q");
    if asked {
        format!("\x1bP>|kennel {}\x1b\\", env!("CARGO_PKG_VERSION")).into_bytes()
    } else {
        Vec::new()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Activity {
    Idle,
    Working,
    Blocked,
}

// How a program that reports its status said its own turn ended: done, an
// error, or idle straight from working or waiting, which is an interrupt
// (esc) and no finish.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ended {
    Done,
    Error,
    Stopped,
}

// Claude and codex report what they are doing with OSC 7501
// ("state=working:app=claude-code" and so on); claude only does it after the
// terminal answers its "?" probe. Both end a turn with "done", "error" when
// it failed or "idle" when it was interrupted, and codex goes from "done" to
// "idle" on your next key. Each report is (state, id): claude keeps one
// status per id, its own turn without one and one for each background
// agent, and sends "state=clear:id=X" when that one is gone. Only reports
// that have their terminator are read; the rest waits in ActivityScan's
// carry.
fn reports(bytes: &[u8]) -> Vec<program_status::Status> {
    sequences(bytes, b"\x1b]7501;")
        .into_iter()
        .filter_map(|(body, length)| program_status::read(&body, length))
        .collect()
}

// What follows `start` up to its terminator, BEL or ST, in each OSC sequence
// that has one.
fn bodies(bytes: &[u8], start: &[u8]) -> Vec<String> {
    sequences(bytes, start)
        .into_iter()
        .map(|(body, _)| body)
        .collect()
}

// The same with how long each sequence is as a whole, from its ESC to its
// terminator, which the status and resume protocols limit. An ESC that
// isn't the start of ST ends a sequence unfinished, as in any terminal, so
// one that was cut off doesn't take the next report in with it.
fn sequences(bytes: &[u8], start: &[u8]) -> Vec<(String, usize)> {
    let mut found = Vec::new();
    let mut rest = bytes;
    while let Some(i) = find(rest, start) {
        rest = &rest[i + start.len()..];
        let Some(end) = rest.iter().position(|&b| b == 0x07 || b == 0x1b) else {
            break;
        };
        let ender = match (rest[end], rest.get(end + 1)) {
            (0x07, _) => 1,
            (_, Some(b'\\')) => 2,
            // The start of ST, or of something else, still to come.
            (_, None) => break,
            _ => {
                rest = &rest[end..];
                continue;
            }
        };
        let body = String::from_utf8_lossy(&rest[..end]).into_owned();
        found.push((body, start.len() + end + ender));
        rest = &rest[end..];
    }
    found
}

// How many desktop notifications a program asks the terminal for in
// `bytes`, the ways terminals take them: OSC 9 with the message (not the
// numbered OSC 9 commands, like 9;4 for a progress bar), OSC 777 notify,
// and OSC 99, counting only a notification's last piece and not its
// queries ("p=?"), closes or other parts. kennel shows none of them; they
// say the program wants you (kennel::signs).
fn notices(bytes: &[u8]) -> usize {
    let nine = bodies(bytes, b"\x1b]9;")
        .into_iter()
        .filter(|body| !numbered(body))
        .count();
    let urxvt = bodies(bytes, b"\x1b]777;")
        .into_iter()
        .filter(|body| body == "notify" || body.starts_with("notify;"))
        .count();
    let kitty = bodies(bytes, b"\x1b]99;")
        .into_iter()
        .filter(|body| {
            let meta = body.split(';').next().unwrap_or_default();
            let field = |key: &str| meta.split(':').find_map(|f| f.strip_prefix(key));
            let shown = matches!(field("p="), None | Some("title" | "body"));
            shown && field("d=") != Some("0")
        })
        .count();
    nine + urxvt + kitty
}

// "4;3" or "1;500": a command of the numbered OSC 9 family, not a message.
fn numbered(body: &str) -> bool {
    let head = body.split(';').next().unwrap_or_default();
    !head.is_empty() && head.bytes().all(|b| b.is_ascii_digit())
}

// A link on screen and the cells it covers: (row, first col, last col) for
// each visible row it is on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    pub url: String,
    pub spans: Vec<(u16, u16, u16)>,
}

struct LineCell {
    c: char,
    col: u16,
    row: u16,
    width: u16,
    link: Option<String>,
}

// One logical line in view (Screen::shown_lines): its chars, the hyperlink
// a program marked on each, and the cells they are drawn in.
pub struct ShownLine {
    pub text: Vec<char>,
    pub links: Vec<Option<String>>,
    cells: Vec<LineCell>,
}

impl ShownLine {
    // The cells chars `start..end` of the line cover.
    pub fn spans(&self, start: usize, end: usize) -> Spans {
        let end = end.min(self.cells.len());
        spans(&self.cells[start.min(end)..end])
    }
}

// The (row, first col, last col) runs a stretch of a logical line covers.
pub type Spans = Vec<(u16, u16, u16)>;

fn spans(cells: &[LineCell]) -> Spans {
    let mut spans: Spans = Vec::new();
    for cell in cells {
        match spans.last_mut() {
            Some((row, _, last)) if *row == cell.row => *last = cell.col + cell.width - 1,
            _ => spans.push((cell.row, cell.col, cell.col + cell.width - 1)),
        }
    }
    spans
}

const SCHEMES: [&str; 4] = ["https://", "http://", "file://", "mailto:"];

// Only these ever reach the browser: a program's hyperlink could name any
// scheme, and the desktop opens whatever it is given. Compared as bytes,
// since the program's text may have a wide char where the scheme ends.
pub fn openable(url: &str) -> bool {
    let url = url.as_bytes();
    SCHEMES
        .iter()
        .any(|s| url.len() > s.len() && url[..s.len()].eq_ignore_ascii_case(s.as_bytes()))
}

// The URLs written in a line of text, as char ranges. A URL runs to the next
// space or quote; trailing punctuation is the sentence's, not the URL's,
// except a closing bracket that pairs with one inside it.
pub fn find_urls(text: &[char]) -> Vec<(usize, usize)> {
    let lower: String = text.iter().map(|c| c.to_ascii_lowercase()).collect();
    let chars: Vec<char> = lower.chars().collect();
    let mut found = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let scheme = SCHEMES.iter().find(|s| {
            let s: Vec<char> = s.chars().collect();
            chars[i..].starts_with(&s)
        });
        // A scheme in the middle of a word is not the start of a URL.
        let starts = i == 0 || !chars[i - 1].is_alphanumeric();
        let Some(scheme) = scheme.filter(|_| starts) else {
            i += 1;
            continue;
        };
        let mut end = i + scheme.len();
        while end < text.len() && !ends_url(text[end]) {
            end += 1;
        }
        while end > i + scheme.len() {
            let last = text[end - 1];
            let open = match last {
                ')' => '(',
                ']' => '[',
                '}' => '{',
                _ => '\0',
            };
            let paired = open != '\0'
                && text[i..end - 1].iter().filter(|&&c| c == open).count()
                    >= text[i..end].iter().filter(|&&c| c == last).count();
            if paired || !".,;:!?)]}'\"".contains(last) {
                break;
            }
            end -= 1;
        }
        if end > i + scheme.len() {
            found.push((i, end));
        }
        i = end.max(i + 1);
    }
    found
}

fn ends_url(c: char) -> bool {
    c.is_whitespace() || c.is_control() || "<>\"'`│".contains(c)
}

// The longest unfinished sequence carried over: the longest report the
// status and resume protocols allow (4096 bytes whole), which a program's
// output may split anywhere. A notification's title and body are shorter.
// Anything longer is no report.
const CARRY_MAX: usize = 4096;

// What a program in a tab says it is doing, read from its output as it
// arrives. The pty hands output over in whatever pieces it likes, so the
// unfinished tail of each chunk is kept and read again with the next one: a
// report cut in two must neither be missed nor read half way.
#[derive(Default)]
pub struct ActivityScan {
    carry: Vec<u8>,
    // Each id's last state; "" is the program's own.
    states: BTreeMap<String, Activity>,
    // When each id's state last arrived.
    heard: BTreeMap<String, Instant>,
    // Which report each id's record came from last, counting from the first,
    // to tell the one updated least recently when there are too many.
    updated: BTreeMap<String, u64>,
    reports_read: u64,
    // The program's own turn has worked since it started (or last cleared
    // everything).
    own_worked: bool,
    // Background agents said to work before that: carried over from before
    // the program started again, since one just started has none running
    // yet. They count once the program says something new about them.
    carried: std::collections::BTreeSet<String>,
    // Notifications asked for since `take_notices` last looked.
    notices: usize,
    // How the program's own turn last ended, None while it works or before
    // it has ended one.
    ended: Option<Ended>,
    // What each blocked id said about its wait; an id that isn't blocked
    // has none.
    said: BTreeMap<String, Said>,
    // The tab's OSC7577_TOKEN, once it has one, and what its output
    // reported with it (see resume.rs).
    token: Option<String>,
    reports: Reports,
    resumes: Vec<Verdict>,
    // The program has ended a turn with done or error since it started (or
    // last cleared everything). Only then is idle straight from working
    // an interrupt: an older claude or codex, or another program, ends
    // every turn with idle.
    says_done: bool,
}

// How long a background agent may say it works, with the program's own
// turn over and nothing new from that agent, before it stops keeping the
// tab working. A program restarted mid-task can carry over an agent that
// is gone and never clears it, which would spin the tab forever; one that
// is really at work keeps sending its progress.
pub const STALE_AGENT: Duration = Duration::from_secs(10 * 60);

// The most records (ids) of OSC 7501 a tab holds: the spec asks for at least
// 64 and at most 256, since a program can name as many as it writes. Past it
// the record updated least recently goes.
const MOST_RECORDS: usize = 256;

// The most reports of OSC 7577 held until the tab looks at them: a program
// that floods them gets the first few.
const RESUMES_KEPT: usize = 256;

impl ActivityScan {
    // The tab's activity after this output, when it held any report.
    pub fn feed(&mut self, bytes: &[u8]) -> Option<Activity> {
        self.feed_at(bytes, Instant::now())
    }

    pub fn feed_at(&mut self, bytes: &[u8], now: Instant) -> Option<Activity> {
        let mut data = std::mem::take(&mut self.carry);
        data.extend_from_slice(bytes);
        if !data.contains(&0x1b) {
            return None;
        }
        let found = reports(&data);
        self.notices += notices(&data);
        self.read_resumes(&data);
        self.carry = unfinished(&data).to_vec();
        let mut heard = false;
        for program_status::Status { state, id, said } in &found {
            // The turn is over either way: an error waits on you only in
            // what kennel says about it (ended), so the tab is free for a
            // queued prompt or continue after a limit, as after any turn.
            let activity = match state.as_str() {
                "working" => Activity::Working,
                "blocked" => Activity::Blocked,
                "idle" | "done" | "error" => Activity::Idle,
                "clear" if id.is_empty() => {
                    self.said.clear();
                    self.states.clear();
                    self.heard.clear();
                    self.updated.clear();
                    self.carried.clear();
                    self.own_worked = false;
                    self.ended = None;
                    self.says_done = false;
                    heard = true;
                    continue;
                }
                // The record and every one beneath it (`a/b` is below `a`).
                "clear" => {
                    self.forget_below(id);
                    heard = true;
                    continue;
                }
                // claude's "?" probe, sent before it reports anything, says
                // nothing about what it does.
                _ => continue,
            };
            self.make_room(id);
            if id.is_empty() {
                self.own_worked |= activity == Activity::Working;
                self.says_done |= matches!(state.as_str(), "done" | "error");
                self.ended = match state.as_str() {
                    "done" => Some(Ended::Done),
                    "error" => Some(Ended::Error),
                    "idle" if self.own() != Activity::Idle && self.says_done => {
                        Some(Ended::Stopped)
                    }
                    // Codex's idle after done, on your next key, keeps how
                    // the turn ended.
                    "idle" => self.ended,
                    _ => None,
                };
            } else if !self.own_worked && activity == Activity::Working {
                self.carried.insert(id.clone());
            } else {
                self.carried.remove(id);
            }
            // Each report replaces its record whole, so a wait that now says
            // nothing, or isn't one, has nothing left to say.
            match said {
                Some(said) => self.said.insert(id.clone(), said.clone()),
                None => self.said.remove(id),
            };
            self.states.insert(id.clone(), activity);
            self.heard.insert(id.clone(), now);
            self.reports_read += 1;
            self.updated.insert(id.clone(), self.reports_read);
            heard = true;
        }
        heard.then(|| self.overall(now))
    }

    // Takes `id` out of every place a record is kept.
    fn forget(&mut self, id: &str) {
        self.said.remove(id);
        self.states.remove(id);
        self.heard.remove(id);
        self.updated.remove(id);
        self.carried.remove(id);
    }

    // `clear` of an id: the record and every record beneath it.
    fn forget_below(&mut self, id: &str) {
        let below = |other: &str| {
            other == id
                || other
                    .strip_prefix(id)
                    .is_some_and(|rest| rest.starts_with('/'))
        };
        let ids: Vec<String> = self.states.keys().filter(|k| below(k)).cloned().collect();
        for id in ids {
            self.forget(&id);
        }
    }

    // Room for a record of `id`, which a report is about to make: when the
    // tab holds as many as it may and this is a new one, the record updated
    // least recently goes.
    fn make_room(&mut self, id: &str) {
        if self.states.len() < MOST_RECORDS || self.states.contains_key(id) {
            return;
        }
        let oldest = (self.updated.iter())
            .min_by_key(|(_, at)| **at)
            .map(|(id, _)| id.clone());
        if let Some(oldest) = oldest {
            self.forget(&oldest);
        }
    }

    // The tab's activity once a background agent that said it works has
    // gone quiet past STALE_AGENT (see stale_at), when that changes it.
    pub fn recheck(&self, was: Activity, now: Instant) -> Option<Activity> {
        let now = self.overall(now);
        (now != was).then_some(now)
    }

    // When a background agent's "working" stops counting: the soonest one
    // goes stale while the program's own turn isn't working. None while
    // nothing would change.
    pub fn stale_at(&self) -> Option<Instant> {
        if self.own() == Activity::Working {
            return None;
        }
        (self.states.iter())
            .filter(|(id, state)| {
                !id.is_empty() && **state == Activity::Working && !self.carried.contains(*id)
            })
            .filter_map(|(id, _)| self.heard.get(id))
            .map(|at| *at + STALE_AGENT)
            .min()
    }

    // What the program's own turn is doing, apart from its background
    // agents: idle until it has said.
    pub fn own(&self) -> Activity {
        self.states.get("").copied().unwrap_or(Activity::Idle)
    }

    // How the program's own turn last ended, while it isn't at work again.
    pub fn ended(&self) -> Option<Ended> {
        self.ended
    }

    pub fn take_notices(&mut self) -> usize {
        std::mem::take(&mut self.notices)
    }

    // What the program said about the wait that blocks the tab: its own
    // turn's, else a background agent's.
    pub fn said(&self) -> Option<&Said> {
        self.said.get("").or_else(|| self.said.values().next())
    }

    // The tab's token, the one in its first process's environment. Reports
    // are read for OSC 7577 only from now on, and only with a mac made with it.
    pub fn set_token(&mut self, token: &str) {
        self.token = Some(token.to_string());
    }

    // What the OSC 7577 reports that weren't ignored came to since last
    // asked, in the order they came.
    pub fn take_resumes(&mut self) -> Vec<Verdict> {
        std::mem::take(&mut self.resumes)
    }

    fn read_resumes(&mut self, data: &[u8]) {
        let Some(token) = &self.token else {
            return;
        };
        let now = resume::unix_now();
        for (body, length) in sequences(data, resume::OSC) {
            if length > resume::LONGEST || self.resumes.len() >= RESUMES_KEPT {
                continue;
            }
            if let Some(verdict) = self.reports.judge(&body, token, now) {
                self.resumes.push(verdict);
            }
        }
    }

    // Waiting on you beats working, which beats idle: a finished turn with a
    // background agent still going is still working.
    // A background agent's work counts while the program's own turn works
    // too, or while that agent was heard from in the last STALE_AGENT and
    // wasn't carried over from before the program started.
    fn overall(&self, now: Instant) -> Activity {
        let any = |a: Activity| self.states.values().any(|&s| s == a);
        let own = self.own() == Activity::Working;
        let working = (self.states.iter()).any(|(id, &state)| {
            state == Activity::Working
                && (own
                    || id.is_empty()
                    || !self.carried.contains(id)
                        && (self.heard.get(id))
                            .is_some_and(|at| now.saturating_duration_since(*at) < STALE_AGENT))
        });
        if any(Activity::Blocked) {
            Activity::Blocked
        } else if working {
            Activity::Working
        } else {
            Activity::Idle
        }
    }
}

// The start of an OSC sequence at the end of `data` that has no terminator
// yet, or a lone ESC that may begin one.
fn unfinished(data: &[u8]) -> &[u8] {
    let window = &data[data.len().saturating_sub(CARRY_MAX)..];
    if let Some(start) = window.windows(2).rposition(|w| w == b"\x1b]") {
        let rest = &window[start..];
        let ended = rest[2..].contains(&0x07) || rest[2..].windows(2).any(|w| w == b"\x1b\\");
        if !ended {
            return rest;
        }
    }
    if window.ends_with(b"\x1b") {
        return &window[window.len() - 1..];
    }
    &[]
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    find(haystack, needle).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    const COLORS: Colors = Colors {
        fg: Rgb {
            r: 0xcd,
            g: 0xd6,
            b: 0xf4,
        },
        bg: Rgb {
            r: 0x1e,
            g: 0x1e,
            b: 0x2e,
        },
    };

    fn at(line: i32, col: usize) -> Point {
        Point::new(Line(line), Column(col))
    }

    #[test]
    fn clearing_keeps_the_prompt_line_at_the_top_and_drops_the_scrollback() {
        let mut s = Screen::new(20, 4);
        s.feed(b"one\r\ntwo\r\nthree\r\nfour\r\nfive\r\n$ ls", &COLORS);
        assert!(s.grid().history_size() > 0);
        s.clear();
        assert_eq!(s.grid().history_size(), 0);
        assert_eq!(s.last_lines(4), ["$ ls"]);
        assert_eq!(s.cursor(), Some((4, 0)));
        // What comes next lands under the prompt line, as it would have.
        s.feed(b"\r\nout", &COLORS);
        assert_eq!(s.last_lines(4), ["$ ls", "out"]);
    }

    #[test]
    fn clearing_leaves_a_full_screen_program_alone() {
        let mut s = Screen::new(20, 4);
        s.feed(b"\x1b[?1049h\x1b[2;1Hmenu", &COLORS);
        s.clear();
        assert_eq!(s.last_lines(4), ["", "menu"]);
    }

    const PLAIN: Modes = Modes {
        app_cursor: false,
        bracketed_paste: false,
        mouse: Mouse::Off,
        sgr_mouse: false,
        alt_screen: false,
        alt_scroll: true,
        focus: false,
    };

    // A program that died on the other screen with every mode on, as a
    // crashed editor or a killed TUI leaves a tab.
    const CRASHED: &[u8] = b"\x1b[?1049h\x1b[?25l\x1b[?1h\x1b=\x1b[?2004h\x1b[?1000h\x1b[?1002h\
        \x1b[?1003h\x1b[?1006h\x1b[?1004h\x1b[?1007l\x1b[2;3r\x1b(0\x1b[1;31m\x1b[5 q";

    #[test]
    fn a_new_screen_has_the_plain_modes() {
        assert_eq!(Screen::new(20, 4).modes(), PLAIN);
    }

    #[test]
    fn reset_puts_back_every_mode_a_crashed_program_left() {
        let mut s = Screen::new(20, 4);
        s.feed(CRASHED, &COLORS);
        assert_ne!(s.modes(), PLAIN);
        assert_eq!(s.cursor(), None);
        s.reset_modes();
        assert_eq!(s.modes(), PLAIN);
        assert!(!s.term.mode().contains(TermMode::APP_KEYPAD));
        assert!(s.term.mode().contains(TermMode::LINE_WRAP));
        assert!(s.cursor().is_some());
        assert_eq!(
            s.term.cursor_style(),
            Screen::new(20, 4).term.cursor_style()
        );
    }

    #[test]
    fn reset_keeps_the_scrollback_and_the_main_screen() {
        let mut s = Screen::new(20, 4);
        s.feed(b"one\r\ntwo\r\nthree\r\nfour\r\nfive\r\n$ vim", &COLORS);
        let history = s.grid().history_size();
        assert!(history > 0);
        s.feed(CRASHED, &COLORS);
        s.feed(b"\x1b[1;1Hlqqk", &COLORS);
        s.reset_modes();
        assert_eq!(s.grid().history_size(), history);
        assert_eq!(s.last_lines(2), ["five", "$ vim"]);
        // The cursor is where the program on the main screen left it.
        assert_eq!(s.cursor(), Some((5, 3)));
    }

    #[test]
    fn reset_leaves_the_cursor_where_it_was_and_the_whole_screen_scrolling() {
        let mut s = Screen::new(20, 4);
        s.feed(b"\x1b[3;4r\x1b[1;1H$ ls\r\n\x1b(0\x1b[7m", &COLORS);
        s.reset_modes();
        assert_eq!(s.cursor(), Some((0, 1)));
        // Letters are letters again, not box corners, and not inverted.
        s.feed(b"qx", &COLORS);
        assert_eq!(s.row_text(Line(1)), "qx");
        assert!(!s.grid()[Line(1)][Column(0)].flags.contains(Flags::INVERSE));
        // The prompt scrolls off the top into the scrollback, which a
        // region below the first line would have kept it out of.
        s.feed(b"\r\n\r\n\r\nend", &COLORS);
        assert_eq!(s.grid().history_size(), 1);
        assert_eq!(s.row_text(Line(-1)), "$ ls");
    }

    #[test]
    fn reset_ends_a_half_sent_sequence_and_draws_an_unended_update() {
        let mut s = Screen::new(20, 4);
        s.feed(b"\x1b[?2026hheld", &COLORS);
        assert_eq!(s.row_text(Line(0)), "");
        s.reset_modes();
        assert_eq!(s.row_text(Line(0)), "held");
        s.feed(b"\r\n\x1b]0;a title that never ends", &COLORS);
        s.reset_modes();
        s.feed(b"ok", &COLORS);
        assert_eq!(s.row_text(Line(1)), "ok");
    }

    #[test]
    fn reset_brings_the_theme_colors_back() {
        let mut s = Screen::new(20, 4);
        s.feed(
            b"\x1b]11;rgb:ff/00/00\x1b\\\x1b]4;1;rgb:00/ff/00\x1b\\",
            &COLORS,
        );
        let bg = NamedColor::Background as usize;
        assert!(s.term.colors()[bg].is_some() && s.term.colors()[1].is_some());
        s.reset_modes();
        assert_eq!(s.term.colors()[bg], None);
        assert_eq!(s.term.colors()[1], None);
    }

    #[test]
    fn select_all_takes_the_scrollback_and_the_screen() {
        let mut s = Screen::new(20, 3);
        s.feed(b"one\r\ntwo\r\nthree\r\nfour", &COLORS);
        s.select_all();
        assert_eq!(s.selection_text().as_deref(), Some("one\ntwo\nthree\nfour"));
    }

    #[test]
    fn cursor_visibility_and_modes() {
        let mut s = Screen::new(20, 4);
        s.feed(
            b"\x1b[?25l\x1b[?1h\x1b[?2004h\x1b[?1003h\x1b[?1006h\x1b[?1049h\x1b[?1004h",
            &COLORS,
        );
        assert_eq!(s.cursor(), None);
        let m = s.modes();
        assert!(m.app_cursor && m.bracketed_paste && m.sgr_mouse && m.alt_screen && m.focus);
        assert_eq!(m.mouse, Mouse::Motion);
        s.feed(b"\x1b[?1049l\x1b[?1003l\x1b[?25h", &COLORS);
        assert_eq!(s.modes().mouse, Mouse::Off);
        assert!(s.cursor().is_some());
    }

    #[test]
    fn queries_get_answers() {
        let mut s = Screen::new(120, 40);
        s.feed(b"\x1b[3;7H", &COLORS);
        let reply = s.feed(
            b"\x1b[6n\x1b]10;?\x1b\\\x1b]11;?\x07\x1b[c\x1b[?2026$p\x1b[>0q",
            &COLORS,
        );
        let reply = String::from_utf8(reply).unwrap();
        let version = env!("CARGO_PKG_VERSION");
        assert_eq!(
            reply,
            format!(
                "\x1bP>|kennel {version}\x1b\\\x1b[3;7R\x1b]10;rgb:cdcd/d6d6/f4f4\x1b\\\
                 \x1b]11;rgb:1e1e/1e1e/2e2e\x07\x1b[?6c\x1b[?2026;2$y"
            )
        );
        assert!(s.feed(b"\x1b[?u", &COLORS).is_empty());
    }

    #[test]
    fn pixel_size_answers_use_the_cell_size() {
        let mut s = Screen::new(80, 24);
        assert_eq!(s.feed(b"\x1b[14t", &COLORS), b"\x1b[4;384;640t");
        s.set_cell_px(9, 19);
        assert_eq!(s.feed(b"\x1b[14t", &COLORS), b"\x1b[4;456;720t");
    }

    fn activity(bytes: &[u8]) -> Option<Activity> {
        ActivityScan::default().feed(bytes)
    }

    #[test]
    fn background_agents_keep_a_finished_turn_working() {
        let mut scan = ActivityScan::default();
        let report = |body: &str| format!("\x1b]7501;{body}\x07").into_bytes();
        scan.feed(&report("state=working:app=claude-code"));
        scan.feed(&report("state=working:app=claude-code:id=agent-1"));
        assert_eq!(
            scan.feed(&report("state=idle:app=claude-code")),
            Some(Activity::Working)
        );
        assert_eq!(
            scan.feed(&report("state=blocked:app=claude-code:id=agent-2")),
            Some(Activity::Blocked)
        );
        scan.feed(&report("state=clear:id=agent-2"));
        assert_eq!(
            scan.feed(&report("state=clear:id=agent-1")),
            Some(Activity::Idle)
        );
        scan.feed(&report("state=working:id=agent-3"));
        assert_eq!(scan.feed(&report("state=clear")), Some(Activity::Idle));
    }

    #[test]
    fn claudes_probe_is_no_report() {
        let mut scan = ActivityScan::default();
        assert_eq!(scan.feed(b"\x1b]7501;?\x1b\\"), None);
        assert_eq!(scan.feed(b"\x1b]7501;app=claude-code\x07"), None);
        assert_eq!(
            scan.feed(b"\x1b]7501;?\x1b\\\x1b]7501;state=working\x07"),
            Some(Activity::Working)
        );
    }

    #[test]
    fn a_background_agent_waiting_leaves_the_programs_own_turn_as_it_was() {
        let mut scan = ActivityScan::default();
        assert_eq!(scan.own(), Activity::Idle);
        scan.feed(b"\x1b]7501;state=working\x07");
        assert_eq!(
            scan.feed(b"\x1b]7501;state=blocked:id=agent-2\x07"),
            Some(Activity::Blocked)
        );
        assert_eq!(scan.own(), Activity::Working);
        scan.feed(b"\x1b]7501;state=blocked\x07");
        assert_eq!(scan.own(), Activity::Blocked);
    }

    // A background agent still going after the turn keeps the tab working
    // while it is heard from; one carried over from before a restart that
    // never clears stops spinning the tab after STALE_AGENT.
    #[test]
    fn a_background_agent_that_goes_quiet_stops_keeping_the_tab_working() {
        let mut scan = ActivityScan::default();
        let t0 = Instant::now();
        scan.feed_at(b"\x1b]7501;state=working\x07", t0);
        scan.feed_at(b"\x1b]7501;state=working:id=agent-1\x07", t0);
        assert_eq!(
            scan.feed_at(b"\x1b]7501;state=idle\x07", t0),
            Some(Activity::Working)
        );
        assert_eq!(scan.stale_at(), Some(t0 + STALE_AGENT));
        let soon = t0 + STALE_AGENT / 2;
        assert_eq!(scan.recheck(Activity::Working, soon), None);
        // Its progress refreshes it.
        scan.feed_at(b"\x1b]7501;state=working:id=agent-1:progress=40\x07", soon);
        assert_eq!(scan.stale_at(), Some(soon + STALE_AGENT));
        let later = soon + STALE_AGENT;
        assert_eq!(scan.recheck(Activity::Working, later), Some(Activity::Idle));
        // A new turn of the program's own counts it again, and nothing goes
        // stale while that turn works.
        assert_eq!(
            scan.feed_at(b"\x1b]7501;state=working\x07", later),
            Some(Activity::Working)
        );
        assert_eq!(scan.stale_at(), None);
    }

    // A program that has just started has no background agent running yet,
    // so one it says works before its own first turn is carried over from
    // before the restart, and leaves the tab idle at once. Something new
    // about it makes it count.
    #[test]
    fn a_background_agent_said_to_work_before_the_first_turn_is_carried_over() {
        let mut scan = ActivityScan::default();
        let t0 = Instant::now();
        assert_eq!(
            scan.feed_at(
                b"\x1b]7501;state=idle\x07\x1b]7501;state=working:id=old-task\x07",
                t0
            ),
            Some(Activity::Idle)
        );
        assert_eq!(scan.stale_at(), None);
        // While its own turn works the tab works, and after it the carried
        // agent still doesn't count.
        assert_eq!(
            scan.feed_at(b"\x1b]7501;state=working\x07", t0),
            Some(Activity::Working)
        );
        assert_eq!(
            scan.feed_at(b"\x1b]7501;state=idle\x07", t0),
            Some(Activity::Idle)
        );
        // New progress from it, after a turn of its own, means it runs.
        assert_eq!(
            scan.feed_at(b"\x1b]7501;state=working:id=old-task:progress=10\x07", t0),
            Some(Activity::Working)
        );
    }

    // A background agent waiting on you is never dropped: it needs you.
    #[test]
    fn a_quiet_background_agent_waiting_on_you_still_asks() {
        let mut scan = ActivityScan::default();
        let t0 = Instant::now();
        scan.feed_at(b"\x1b]7501;state=blocked:id=agent-1\x07", t0);
        scan.feed_at(b"\x1b]7501;state=idle\x07", t0);
        assert_eq!(scan.stale_at(), None);
        assert_eq!(scan.recheck(Activity::Blocked, t0 + STALE_AGENT * 2), None);
    }

    #[test]
    fn a_report_cut_inside_its_id_is_read_once_whole() {
        let mut scan = ActivityScan::default();
        // A turn of its own first: an agent said to work before one is
        // carried over (see a_background_agent_said_to_work_before_...).
        scan.feed(b"\x1b]7501;state=working\x07\x1b]7501;state=idle\x07");
        assert_eq!(scan.feed(b"\x1b]7501;state=working:id=ab"), None);
        assert_eq!(scan.feed(b"c\x07"), Some(Activity::Working));
        assert_eq!(
            scan.feed(b"\x1b]7501;state=clear:id=abc\x07"),
            Some(Activity::Idle)
        );
    }

    #[test]
    fn program_status() {
        let mut s = Screen::new(20, 2);
        assert_eq!(s.feed(b"\x1b]7501;?\x1b\\", &COLORS), b"\x1b]7501;?\x1b\\");
        assert_eq!(
            activity(b"x\x1b]7501;state=working:app=codex\x07"),
            Some(Activity::Working)
        );
        assert_eq!(
            activity(b"\x1b]7501;state=working\x1b\\\x1b]7501;state=blocked\x1b\\"),
            Some(Activity::Blocked)
        );
        assert_eq!(
            activity(b"\x1b]7501;app=claude-code:state=idle\x07"),
            Some(Activity::Idle)
        );
        assert_eq!(activity(b"\x1b]7501;state=clear\x07"), Some(Activity::Idle));
        assert_eq!(activity(b"plain output"), None);
    }

    const TOKEN: &str = "dummy-token-replace-me";

    // A report as a program that knows the tab's token sends it, made now.
    fn resume_report(pairs: &str, end: &str) -> Vec<u8> {
        let pairs = pairs.replace("TIME", &resume::unix_now().to_string());
        let mac = resume::mac(&pairs, TOKEN);
        format!("\x1b]7577;{pairs}:mac={mac}{end}").into_bytes()
    }

    fn run(pid: u32, argv: &str) -> Verdict {
        Verdict::Set {
            pid,
            record: resume::Record {
                argv: argv.split(' ').map(String::from).collect(),
                cwd: None,
                seen_cwd: None,
            },
        }
    }

    #[test]
    fn a_report_of_osc_7577_is_read_with_the_tabs_token_and_only_with_it() {
        let nvim = resume_report("pid=7:time=TIME:argv=bnZpbQ==,LVM=,L2EvYg==", "\x07");
        let mut scan = ActivityScan::default();
        scan.feed(&nvim);
        assert_eq!(scan.take_resumes(), vec![]);
        scan.set_token(TOKEN);
        scan.feed(&nvim);
        assert_eq!(scan.take_resumes(), vec![run(7, "nvim -S /a/b")]);
        // Asked for once.
        assert_eq!(scan.take_resumes(), vec![]);
        // Both terminators, between other output and other reports.
        let mut chunk = b"text\x1b]7501;state=working\x07".to_vec();
        chunk.extend(resume_report("pid=7:time=TIME:argv=aHRvcA==", "\x1b\\"));
        chunk.extend(resume_report("pid=7:time=TIME:clear=1", "\x07"));
        assert_eq!(scan.feed(&chunk), Some(Activity::Working));
        assert_eq!(
            scan.take_resumes(),
            vec![run(7, "htop"), Verdict::Clear { pid: 7 }]
        );
        // Text that was printed, with the wrong token's mac, or none.
        let mut other = ActivityScan::default();
        other.set_token("another-token-of-another-tab");
        other.feed(&nvim);
        other.feed(b"\x1b]7577;pid=7:time=1:argv=bnZpbQ==\x07");
        assert_eq!(other.take_resumes(), vec![]);
    }

    #[test]
    fn a_report_of_osc_7577_cut_in_pieces_is_read_once_it_is_whole() {
        let report = resume_report("pid=9:time=TIME:argv=bGF6eWdpdA==", "\x1b\\");
        let mut scan = ActivityScan::default();
        scan.set_token(TOKEN);
        for piece in report.chunks(7) {
            assert_eq!(scan.take_resumes(), vec![]);
            scan.feed(piece);
        }
        assert_eq!(scan.take_resumes(), vec![run(9, "lazygit")]);
        // One that stops short is no report, and what follows is read.
        scan.feed(&report[..report.len() - 5]);
        scan.feed(&resume_report("pid=9:time=TIME:clear=1", "\x07"));
        assert_eq!(scan.take_resumes(), vec![Verdict::Clear { pid: 9 }]);
    }

    #[test]
    fn osc_7577_takes_a_report_of_more_than_two_thousand_bytes_and_not_one_past_the_limit() {
        let argv = |n: usize| {
            let first = "bnZpbQ==".to_string();
            let rest = std::iter::repeat_n("YWJjZGVmZ2hpamtsbW5vcHFyc3R1dnd4eXo=", n);
            std::iter::once(first.as_str())
                .chain(rest)
                .collect::<Vec<_>>()
                .join(",")
        };
        let mut scan = ActivityScan::default();
        scan.set_token(TOKEN);
        // About 2400 bytes, in one piece and in two.
        let big = resume_report(&format!("pid=9:time=TIME:argv={}", argv(60)), "\x07");
        assert!((2048..4096).contains(&big.len()), "{}", big.len());
        scan.feed(&big);
        assert_eq!(scan.take_resumes().len(), 1);
        scan.feed(&big[..1500]);
        scan.feed(&big[1500..]);
        assert_eq!(scan.take_resumes().len(), 1);
        // Past 4096 bytes whole: nothing, and nothing removed.
        let huge = resume_report(&format!("pid=9:time=TIME:argv={}", argv(120)), "\x07");
        assert!(huge.len() > resume::LONGEST);
        scan.feed(&huge);
        assert_eq!(scan.take_resumes(), vec![]);
    }

    #[test]
    fn what_a_blocked_program_says_is_kept_until_it_says_something_else() {
        let mut scan = ActivityScan::default();
        assert_eq!(scan.said(), None);
        scan.feed(
            b"\x1b]7501;state=blocked:app=claude-code:kind=permission:msg=QXBwcm92ZSBlZGl0IHRvIG1haW4ucnM=\x07",
        );
        let said = scan.said().unwrap();
        assert_eq!(
            said.words(),
            "Waiting for permission: Approve edit to main.rs"
        );
        // A background agent's wait doesn't hide its own turn's.
        scan.feed(b"\x1b]7501;state=blocked:id=a1:kind=question:msg=T2s=\x07");
        assert_eq!(
            scan.said().unwrap().words(),
            "Waiting for permission: Approve edit to main.rs"
        );
        scan.feed(b"\x1b]7501;state=working\x07");
        assert_eq!(scan.said().unwrap().words(), "Waiting for your answer: Ok");
        scan.feed(b"\x1b]7501;state=idle:id=a1\x07");
        assert_eq!(scan.said(), None);
        scan.feed(b"\x1b]7501;state=blocked:kind=auth\x07");
        assert_eq!(scan.said().unwrap().words(), "Waiting for a login");
        scan.feed(b"\x1b]7501;state=clear\x07");
        assert_eq!(scan.said(), None);
    }

    #[test]
    fn a_report_with_a_message_that_isnt_one_line_changes_nothing() {
        let mut scan = ActivityScan::default();
        scan.feed(b"\x1b]7501;state=working\x07");
        // "a\nb" and "a<ESC>[31m" as the message.
        assert_eq!(scan.feed(b"\x1b]7501;state=blocked:msg=YQpi\x07"), None);
        assert_eq!(scan.feed(b"\x1b]7501;state=blocked:msg=YRtbMzFt\x07"), None);
        assert_eq!(scan.said(), None);
        assert_eq!(scan.own(), Activity::Working);
        // A report past 4096 bytes whole is discarded too.
        let long = format!("\x1b]7501;state=blocked:app={}\x07", "a".repeat(4100));
        assert_eq!(scan.feed(long.as_bytes()), None);
        assert_eq!(scan.own(), Activity::Working);
    }

    #[test]
    fn a_tab_holds_at_most_256_records_and_drops_the_one_updated_longest_ago() {
        let mut scan = ActivityScan::default();
        let report = |id: &str| format!("\x1b]7501;state=blocked:id={id}:msg=aGk=\x07");
        for n in 0..MOST_RECORDS {
            scan.feed(report(&format!("a{n}")).as_bytes());
        }
        assert_eq!(scan.states.len(), MOST_RECORDS);
        // Updating one makes it the newest; a new one pushes out the oldest.
        scan.feed(report("a0").as_bytes());
        scan.feed(report("fresh").as_bytes());
        assert_eq!(scan.states.len(), MOST_RECORDS);
        assert!(scan.states.contains_key("a0"));
        assert!(scan.states.contains_key("fresh"));
        assert!(!scan.states.contains_key("a1"));
        // Every place a record is kept lets go of it together.
        for map in [scan.said.len(), scan.heard.len(), scan.updated.len()] {
            assert_eq!(map, MOST_RECORDS);
        }
        // A flood of ids, in one piece and many, stays at the cap.
        let flood: String = (0..5000).map(|n| report(&format!("i{n}"))).collect();
        scan.feed(flood.as_bytes());
        assert_eq!(scan.states.len(), MOST_RECORDS);
        assert_eq!(scan.said.len(), MOST_RECORDS);
        assert_eq!(scan.heard.len(), MOST_RECORDS);
        assert_eq!(scan.updated.len(), MOST_RECORDS);
        assert!(scan.states.contains_key("i4999"));
        assert!(!scan.states.contains_key("i0"));
    }

    #[test]
    fn clearing_an_id_takes_away_the_records_beneath_it() {
        let mut scan = ActivityScan::default();
        for id in ["build", "build/test", "build/test/deep", "buildx", "other"] {
            scan.feed(format!("\x1b]7501;state=blocked:id={id}:msg=aGk=\x07").as_bytes());
        }
        scan.feed(b"\x1b]7501;state=clear:id=build\x07");
        let left: Vec<&str> = scan.states.keys().map(String::as_str).collect();
        assert_eq!(left, ["buildx", "other"]);
        assert_eq!(scan.said.len(), 2);
        assert_eq!(scan.heard.len(), 2);
        assert_eq!(scan.updated.len(), 2);
        // A child alone leaves its parent.
        scan.feed(b"\x1b]7501;state=working:id=other/sub\x07");
        scan.feed(b"\x1b]7501;state=clear:id=other/sub\x07");
        assert!(scan.states.contains_key("other"));
        assert!(!scan.states.contains_key("other/sub"));
    }

    #[test]
    fn a_report_with_an_id_outside_the_grammar_changes_nothing() {
        let mut scan = ActivityScan::default();
        scan.feed(b"\x1b]7501;state=working\x07");
        let long = format!("\x1b]7501;state=blocked:id={}\x07", "a".repeat(200));
        for bad in [
            long.as_bytes(),
            b"\x1b]7501;state=blocked:id=a//b\x07",
            b"\x1b]7501;state=blocked:id=a%20b\x07",
            b"\x1b]7501;state=blocked:id=\x07",
        ] {
            assert_eq!(scan.feed(bad), None);
        }
        assert_eq!(scan.states.len(), 1);
        assert_eq!(scan.own(), Activity::Working);
    }

    // Turns as claude 2.1.326 reports them (BEL ends its reports, msg is
    // base64), and as codex 0.169 does (ST ends them).
    #[test]
    fn a_turn_that_reports_done_or_error_is_over() {
        let claude: [&[u8]; 4] = [
            b"\x1b]7501;state=working:app=claude-code:msg=UmVhZGluZyBzcmMvdGVybS5ycw==\x07",
            b"\x1b]7501;state=blocked:app=claude-code:kind=permission:msg=YWxsb3cgQmFzaA==\x07",
            b"\x1b]7501;state=working:app=claude-code\x07",
            b"\x1b]7501;state=done:app=claude-code:msg=Rml4ZWQgdGhlIHRlc3Q=\x07",
        ];
        let mut scan = ActivityScan::default();
        let told: Vec<_> = claude.iter().map(|b| scan.feed(b)).collect();
        use Activity::*;
        assert_eq!(
            told,
            [Some(Working), Some(Blocked), Some(Working), Some(Idle)]
        );
        assert_eq!(scan.own(), Idle);
        for end in ["error", "idle"] {
            scan.feed(b"\x1b]7501;state=working:app=claude-code\x07");
            let report = format!("\x1b]7501;state={end}:app=claude-code\x07");
            assert_eq!(scan.feed(report.as_bytes()), Some(Idle), "{end}");
        }
        // A login that failed waits on you.
        assert_eq!(
            scan.feed(b"\x1b]7501;state=blocked:app=claude-code:kind=auth\x07"),
            Some(Blocked)
        );
        // A state kennel doesn't know says nothing.
        assert_eq!(
            scan.feed(b"\x1b]7501;state=later:app=claude-code\x07"),
            None
        );

        let mut scan = ActivityScan::default();
        let codex = |body: &str| format!("\x1b]7501;{body}\x1b\\").into_bytes();
        let told: Vec<_> = [
            "state=working:app=codex",
            "state=blocked:app=codex:kind=permission",
            "state=working:app=codex",
            "state=done:app=codex",
            "state=idle:app=codex",
            "state=working:app=codex",
            "state=error:app=codex",
            "state=clear",
        ]
        .iter()
        .map(|body| scan.feed(&codex(body)))
        .collect();
        assert_eq!(
            told,
            [
                Some(Working),
                Some(Blocked),
                Some(Working),
                Some(Idle),
                Some(Idle),
                Some(Working),
                Some(Idle),
                Some(Idle)
            ]
        );
    }

    // Done finishes, error finishes and wants you, and idle straight from
    // working or waiting is esc, once the program has shown it says done:
    // kennel says nothing about that one.
    #[test]
    fn a_turn_says_how_it_ended() {
        let mut scan = ActivityScan::default();
        let report = |body: &str| format!("\x1b]7501;{body}:app=claude-code\x07").into_bytes();
        assert_eq!(scan.ended(), None);
        for (end, ended) in [
            ("done", Ended::Done),
            ("error", Ended::Error),
            ("idle", Ended::Stopped),
        ] {
            scan.feed(&report("state=working"));
            assert_eq!(scan.ended(), None, "{end}");
            assert_eq!(
                scan.feed(&report(&format!("state={end}"))),
                Some(Activity::Idle)
            );
            assert_eq!(scan.ended(), Some(ended), "{end}");
        }
        // Esc on a permission prompt stops the turn too.
        scan.feed(&report("state=working"));
        scan.feed(&report("state=blocked:kind=permission"));
        scan.feed(&report("state=idle"));
        assert_eq!(scan.ended(), Some(Ended::Stopped));
        // Codex's idle on your next key after done or an error keeps it.
        let mut scan = ActivityScan::default();
        let codex = |body: &str| format!("\x1b]7501;{body}:app=codex\x1b\\").into_bytes();
        for (end, ended) in [("done", Ended::Done), ("error", Ended::Error)] {
            scan.feed(&codex("state=working"));
            scan.feed(&codex(&format!("state={end}")));
            scan.feed(&codex("state=idle"));
            assert_eq!(scan.ended(), Some(ended), "{end}");
        }
        // A background agent's end is not the turn's.
        let mut scan = ActivityScan::default();
        scan.feed(&report("state=working"));
        scan.feed(&report("state=working:id=a1b2c3"));
        scan.feed(&report("state=done"));
        assert_eq!(
            scan.feed(&report("state=error:id=a1b2c3")),
            Some(Activity::Idle)
        );
        assert_eq!(scan.ended(), Some(Ended::Done));
        // Gone, the program has ended nothing.
        scan.feed(b"\x1b]7501;state=clear\x07");
        assert_eq!(scan.ended(), None);
        // Started again, it has to say done again before idle is esc.
        scan.feed(&report("state=working"));
        scan.feed(&report("state=idle"));
        assert_eq!(scan.ended(), None);
    }

    // A program that never says done ends every turn with idle, as older
    // claude and codex versions did: that is a finish, not an interrupt.
    #[test]
    fn idle_is_a_finish_from_a_program_that_never_says_done() {
        let mut scan = ActivityScan::default();
        let report = |body: &str| format!("\x1b]7501;{body}:app=claude-code\x07").into_bytes();
        for _ in 0..2 {
            scan.feed(&report("state=working"));
            assert_eq!(scan.feed(&report("state=idle")), Some(Activity::Idle));
            assert_eq!(scan.ended(), None);
        }
        scan.feed(&report("state=working"));
        scan.feed(&report("state=done"));
        scan.feed(&report("state=working"));
        scan.feed(&report("state=idle"));
        assert_eq!(scan.ended(), Some(Ended::Stopped));
    }

    // Esc on the program's own turn while a background agent works: the
    // tab works on, and when the agent is done the turn is still the one
    // you stopped (see Kennel::set_activity_as).
    #[test]
    fn a_background_agent_finishing_after_esc_keeps_the_turn_stopped() {
        let mut scan = ActivityScan::default();
        let report = |body: &str| format!("\x1b]7501;{body}:app=claude-code\x07").into_bytes();
        scan.feed(&report("state=working"));
        scan.feed(&report("state=done"));
        scan.feed(&report("state=working"));
        scan.feed(&report("state=working:id=a1b2c3"));
        assert_eq!(scan.feed(&report("state=idle")), Some(Activity::Working));
        assert_eq!(scan.ended(), Some(Ended::Stopped));
        assert_eq!(
            scan.feed(&report("state=done:id=a1b2c3")),
            Some(Activity::Idle)
        );
        assert_eq!(scan.ended(), Some(Ended::Stopped));
    }

    // claude's own turn done, with a background agent it still says works:
    // the tab works on, and stops when the agent is done.
    #[test]
    fn a_background_agent_done_ends_the_work_it_kept_going() {
        let mut scan = ActivityScan::default();
        let report = |body: &str| format!("\x1b]7501;{body}:app=claude-code\x07").into_bytes();
        scan.feed(&report("state=working"));
        scan.feed(&report("state=working:id=a1b2c3"));
        assert_eq!(scan.feed(&report("state=done")), Some(Activity::Working));
        assert_eq!(
            scan.feed(&report("state=done:id=a1b2c3")),
            Some(Activity::Idle)
        );
    }

    fn urls(text: &str) -> Vec<String> {
        let chars: Vec<char> = text.chars().collect();
        find_urls(&chars)
            .into_iter()
            .map(|(a, b)| chars[a..b].iter().collect())
            .collect()
    }

    #[test]
    fn urls_end_where_the_sentence_takes_over() {
        assert_eq!(
            urls("see https://kennel.dev/docs."),
            ["https://kennel.dev/docs"]
        );
        assert_eq!(urls("(at https://x.com/a)"), ["https://x.com/a"]);
        assert_eq!(
            urls("https://en.wikipedia.org/wiki/Rust_(language), ok"),
            ["https://en.wikipedia.org/wiki/Rust_(language)"]
        );
        assert_eq!(
            urls("\"HTTP://A.b/c?d=1&e=2\" and file:///tmp/x"),
            ["HTTP://A.b/c?d=1&e=2", "file:///tmp/x"]
        );
        assert!(urls("xhttps://nope and https:// alone").is_empty());
    }

    #[test]
    fn links_are_found_across_wrapped_rows() {
        let mut s = Screen::new(20, 3);
        s.feed(b"go to https://example.com/long/path now", &COLORS);
        let link = s.link_at(2, 1).unwrap();
        assert_eq!(link.url, "https://example.com/long/path");
        // "https://exampl" ends the first row, "e.com/long/path" starts the next.
        assert_eq!(link.spans, [(0, 6, 19), (1, 0, 14)]);
        assert_eq!(s.link_at(0, 0), None);
    }

    #[test]
    fn found_items_cover_their_cells_across_wraps() {
        let mut s = Screen::new(12, 3);
        s.feed(b"see src/main.rs:42 ok", &COLORS);
        let paths = |text: &[char]| {
            crate::file_links::find(text)
                .into_iter()
                .map(|f| (f.start, f.end, f.spot))
                .collect()
        };
        let (spot, spans) = s.find_at(2, 1, paths).unwrap();
        assert_eq!(
            spot,
            crate::file_links::Spot::File {
                path: "src/main.rs".into(),
                line: Some(42),
                col: None
            }
        );
        // "see src/main" fills the first row, ".rs:42" starts the next.
        assert_eq!(spans, [(0, 4, 11), (1, 0, 5)]);
        assert!(s.find_at(0, 0, paths).is_none());
    }

    #[test]
    fn all_lines_joins_wraps_and_reaches_the_scrollback() {
        let mut s = Screen::new(10, 2);
        s.feed(b"one\r\ntwo\r\nthree is long\r\nfour", &COLORS);
        assert_eq!(s.all_lines(), ["one", "two", "three is long", "four"]);
    }

    #[test]
    fn marked_hyperlinks_win_and_odd_schemes_never_open() {
        let mut s = Screen::new(40, 2);
        s.feed(
            b"\x1b]8;;https://kennel.dev\x1b\\docs\x1b]8;;\x1b\\ \x1b]8;;javascript:x\x1b\\bad\x1b]8;;\x1b\\",
            &COLORS,
        );
        let link = s.link_at(1, 0).unwrap();
        assert_eq!(
            (link.url.as_str(), link.spans.as_slice()),
            ("https://kennel.dev", &[(0, 0, 3)][..])
        );
        assert_eq!(s.link_at(6, 0), None);
    }

    #[test]
    fn only_a_link_the_program_marked_counts_as_marked() {
        let mut s = Screen::new(40, 2);
        s.feed(
            b"\x1b]8;;https://kennel.dev\x1b\\docs\x1b]8;;\x1b\\ https://kennel.dev",
            &COLORS,
        );
        assert!(s.marked_at(1, 0));
        // Written out in the text: a link all the same, but not a marked one.
        assert!(s.link_at(10, 0).is_some());
        assert!(!s.marked_at(10, 0));
        assert!(!s.marked_at(4, 0));
    }

    fn notices_in(chunks: &[&[u8]]) -> usize {
        let mut scan = ActivityScan::default();
        chunks
            .iter()
            .map(|chunk| {
                scan.feed(chunk);
                scan.take_notices()
            })
            .sum()
    }

    #[test]
    fn notifications_are_counted_in_each_way_terminals_take_them() {
        assert_eq!(notices_in(&[b"\x1b]9;Build done\x07"]), 1);
        assert_eq!(notices_in(&[b"\x1b]777;notify;opencode;Done\x1b\\"]), 1);
        assert_eq!(notices_in(&[b"\x1b]99;;Needs approval\x1b\\"]), 1);
        assert_eq!(notices_in(&[b"\x1b]99;i=1:p=body;Run the tests?\x07"]), 1);
        // Two at once, a title around them, and a report beside them.
        assert_eq!(
            notices_in(&[
                b"\x1b]0;t\x07\x1b]9;a\x07x\x1b]777;notify;b;c\x07\x1b]7501;state=idle\x07"
            ]),
            2
        );
    }

    #[test]
    fn what_only_looks_like_a_notification_is_not_one() {
        // A progress bar, and other numbered OSC 9 commands.
        assert_eq!(
            notices_in(&[b"\x1b]9;4;3;\x07\x1b]9;4;0\x1b\\\x1b]9;1;500\x07"]),
            0
        );
        // OSC 777 for something else, OSC 99 asking what kennel supports,
        // closing one, and the first piece of one that goes on (d=0).
        assert_eq!(notices_in(&[b"\x1b]777;preexec\x07"]), 0);
        assert_eq!(notices_in(&[b"\x1b]99;i=a:p=?;\x1b\\"]), 0);
        assert_eq!(notices_in(&[b"\x1b]99;i=a:p=close;\x1b\\"]), 0);
        assert_eq!(notices_in(&[b"\x1b]99;i=a:d=0;Title\x1b\\"]), 0);
        assert_eq!(
            notices_in(&[b"\x1b]99;i=a:d=0;Title\x1b\\\x1b]99;i=a:p=body;Body\x1b\\"]),
            1
        );
        // A title, a hyperlink and plain text.
        assert_eq!(
            notices_in(&[b"\x1b]0;9;x\x07\x1b]8;;https://a/9;\x07plain 9;"]),
            0
        );
    }

    #[test]
    fn a_notification_cut_between_reads_is_counted_once() {
        assert_eq!(notices_in(&[b"x\x1b]9;Build", b" done", b"\x07y"]), 1);
        assert_eq!(notices_in(&[b"\x1b", b"]777;notify;a;b\x1b", b"\\"]), 1);
        let long = format!("\x1b]9;{}", "word ".repeat(150));
        assert_eq!(notices_in(&[long.as_bytes(), b"\x07"]), 1);
    }

    #[test]
    fn a_bell_is_counted_but_the_bel_ending_a_title_is_not() {
        let mut s = Screen::new(20, 2);
        s.feed(b"\x1b]0;title\x07\x1b]9;note\x07text", &COLORS);
        assert_eq!(s.take_bells(), 0);
        s.feed(b"done\x07", &COLORS);
        s.feed(b"\x07\x1b]2;cut", &COLORS);
        assert_eq!(s.take_bells(), 2);
        s.feed(b" in two\x07", &COLORS);
        assert_eq!(s.take_bells(), 0);
    }

    #[test]
    fn a_program_can_copy_to_the_clipboard_but_never_read_it() {
        let mut s = Screen::new(20, 2);
        // "hello", as vim's "+y and tmux send it; no clipboard named is
        // the clipboard.
        s.feed(b"\x1b]52;c;aGVsbG8=\x07", &COLORS);
        assert_eq!(s.take_copy(), Some(ProgramCopy::Text("hello".into())));
        assert_eq!(s.take_copy(), None);
        s.feed(b"\x1b]52;;aGk=\x1b\\", &COLORS);
        assert_eq!(s.take_copy(), Some(ProgramCopy::Text("hi".into())));
        // Cut between reads, the later of two copies wins.
        s.feed(b"\x1b]52;c;aGVs", &COLORS);
        s.feed(b"bG8=\x07\x1b]52;c;aGk=\x07", &COLORS);
        assert_eq!(s.take_copy(), Some(ProgramCopy::Text("hi".into())));
        // The primary selection is kennel's own.
        s.feed(b"\x1b]52;p;aGVsbG8=\x07", &COLORS);
        assert_eq!(s.take_copy(), None);
        // A request to read the clipboard gets no answer.
        let reply = s.feed(b"\x1b]52;c;?\x07", &COLORS);
        assert!(reply.is_empty(), "{reply:?}");
        assert_eq!(s.take_copy(), None);
    }

    #[test]
    fn a_copy_over_the_limit_is_left_out_with_its_size() {
        let mut s = Screen::new(20, 2);
        // "AAA" for every "QUFB": one group past the limit.
        let groups = COPY_LIMIT / 3 + 1;
        let osc = format!("\x1b]52;c;{}\x07", "QUFB".repeat(groups));
        s.feed(osc.as_bytes(), &COLORS);
        assert_eq!(s.take_copy(), Some(ProgramCopy::TooLarge(groups * 3)));
        let fits = format!("\x1b]52;c;{}\x07", "QUFB".repeat(COPY_LIMIT / 3));
        s.feed(fits.as_bytes(), &COLORS);
        assert!(
            matches!(s.take_copy(), Some(ProgramCopy::Text(t)) if t.len() == COPY_LIMIT / 3 * 3)
        );
    }

    #[test]
    fn cells_past_a_shrunk_grid_hold_no_link() {
        // A hidden tab keeps the pointer it had; a resize may then leave it
        // below the last row or past the last column.
        for scrollback in [0, 30, 3000] {
            let mut s = Screen::new(80, 40);
            let text = "see https://kennel.dev src/main.rs:42\r\n".repeat(scrollback + 40);
            s.feed(text.as_bytes(), &COLORS);
            s.resize(60, 20);
            for (col, row) in [(5, 20), (5, 39), (70, 3), (60, 19), (u16::MAX, u16::MAX)] {
                assert_eq!(s.link_at(col, row), None, "{scrollback} {col},{row}");
                let any = |text: &[char]| vec![(0, text.len(), ())];
                assert!(
                    s.find_at(col, row, any).is_none(),
                    "{scrollback} {col},{row}"
                );
            }
        }
    }

    #[test]
    fn hyperlinks_to_any_text_never_panic() {
        // Multi-byte characters across the 7th and 8th bytes, where the
        // scheme check stops, and other oddities a program may send.
        let odd = [
            "日本語のリンク",
            "abcdef€x",
            "abcdefg€",
            "https:/€",
            "http://",
            "https://例え.jp",
            "file://",
            "mailto:",
            "mailto:é",
            "€",
            "",
            "\u{301}https://x",
            "HTTPS://KENNEL.DEV",
        ];
        for uri in odd {
            let mut s = Screen::new(20, 2);
            let mut bytes = format!("\x1b]8;;{uri}\x1b\\link\x1b]8;;\x1b\\").into_bytes();
            bytes.extend_from_slice(b" ");
            s.feed(&bytes, &COLORS);
            for col in 0..20 {
                for row in 0..2 {
                    let _ = s.link_at(col, row);
                }
            }
        }
        assert!(!openable("日本語のリンク"));
        assert!(!openable("abcdef€x"));
        assert!(!openable("http://"));
        assert!(openable("https://例え.jp"));
        assert!(openable("HTTPS://KENNEL.DEV"));
    }

    #[test]
    fn status_cut_between_reads_is_still_seen() {
        let mut scan = ActivityScan::default();
        assert_eq!(
            scan.feed(b"\x1b]7501;state=working\x07"),
            Some(Activity::Working)
        );
        assert_eq!(scan.feed(b"done\x1b]75"), None);
        assert_eq!(scan.feed(b"01;state=id"), None);
        assert_eq!(scan.feed(b"le\x07more"), Some(Activity::Idle));
        assert!(scan.carry.is_empty());
        assert_eq!(scan.feed(b"\x1b"), None);
        assert_eq!(
            scan.feed(b"]7501;state=blocked\x1b\\"),
            Some(Activity::Blocked)
        );
        assert_eq!(scan.feed(b"\x1b]0;title\x07plain"), None);
        assert!(scan.carry.is_empty());
    }

    #[test]
    fn resize_never_goes_below_two_columns() {
        let mut s = Screen::new(80, 24);
        s.feed("x你y\r\n".as_bytes(), &COLORS);
        s.resize(0, 0);
        assert_eq!(s.size(), (2, 1));
        s.feed("你".as_bytes(), &COLORS);
        s.resize(30, 5);
        assert_eq!(s.size(), (30, 5));
    }

    #[test]
    fn selection_reads_back_text() {
        let mut s = Screen::new(20, 3);
        s.feed(b"hello world\r\nsecond", &COLORS);
        s.start_selection(SelectionType::Simple, at(0, 0), Side::Left);
        s.update_selection(at(0, 4), Side::Right);
        assert_eq!(s.selection_text().as_deref(), Some("hello"));
        s.start_selection(SelectionType::Semantic, at(0, 7), Side::Left);
        assert_eq!(s.selection_text().as_deref(), Some("world"));
        s.start_selection(SelectionType::Lines, at(1, 2), Side::Left);
        assert_eq!(s.selection_text().as_deref(), Some("second\n"));
        s.clear_selection();
        assert_eq!(s.selection_text(), None);
    }

    // Lines `from..to` of a transcript, as a program prints them.
    fn transcript(from: usize, to: usize) -> Vec<u8> {
        (from..to)
            .map(|i| format!("turn {i}: the agent said something\r\n"))
            .collect::<String>()
            .into_bytes()
    }

    // How claude redraws everything: clear the screen and the scrollback,
    // home, and print it all again.
    const CLEAR_ALL: &[u8] = b"\x1b[2J\x1b[3J\x1b[H";

    fn view_top(s: &Screen) -> String {
        s.row_text(Line(-(s.scrolled() as i32)))
    }

    #[test]
    fn the_scrollback_keeps_as_many_lines_as_configured() {
        let mut s = Screen::new(40, 5);
        assert_eq!(s.scrollback(), SCROLLBACK);
        s.configure(300, CursorShape::Block);
        s.feed(&transcript(0, 1000), &COLORS);
        assert_eq!(s.grid().history_size(), 300);
        // Fewer drops the oldest, and the newest lines are still there.
        s.configure(100, CursorShape::Block);
        assert_eq!((s.grid().history_size(), s.scrollback()), (100, 100));
        assert!(s.last_lines(6).iter().any(|l| l.contains("turn 999")));
        s.scroll(1000);
        assert_eq!(s.scrolled(), 100);
    }

    #[test]
    fn the_cursor_is_the_configured_one_until_a_program_picks_its_own() {
        let mut s = Screen::new(20, 3);
        let shape = |s: &Screen| s.content().cursor.shape;
        assert_eq!(shape(&s), CursorShape::Block);
        s.configure(SCROLLBACK, CursorShape::Beam);
        assert_eq!(shape(&s), CursorShape::Beam);
        // CSI 4 SP q: a steady underline, by the program's own choice.
        s.feed(b"\x1b[4 q", &COLORS);
        assert_eq!(shape(&s), CursorShape::Underline);
        s.configure(SCROLLBACK, CursorShape::Block);
        assert_eq!(shape(&s), CursorShape::Underline);
        // CSI 0 SP q goes back to the configured one.
        s.feed(b"\x1b[0 q", &COLORS);
        assert_eq!(shape(&s), CursorShape::Block);
    }

    // The settings say what a full scrollback costs (desktop/src/ui/
    // settings.rs, Setting::Scrollback): a cell is this big, so 10,000
    // lines of a 200 column tab are about 48 MB.
    #[test]
    fn a_cell_is_24_bytes_as_the_scrollback_note_says() {
        assert_eq!(std::mem::size_of::<Cell>(), 24);
    }

    // What alacritty does by itself, which kennel's Screen sets right: a
    // view scrolled back goes to the bottom when the scrollback is cleared.
    #[test]
    fn alacritty_alone_throws_a_scrolled_view_to_the_bottom() {
        let (tx, _events) = channel();
        let config = Config {
            scrolling_history: SCROLLBACK,
            ..Config::default()
        };
        let mut term = Term::new(config, &size(60, 20), Events(tx));
        let mut parser: Processor = Processor::new();
        parser.advance(&mut term, &transcript(0, 200));
        term.scroll_display(Scroll::Delta(50));
        assert_eq!(term.grid().display_offset(), 50);
        parser.advance(&mut term, CLEAR_ALL);
        parser.advance(&mut term, &transcript(0, 200));
        assert_eq!(term.grid().display_offset(), 0);
    }

    #[test]
    fn a_redraw_that_clears_the_scrollback_keeps_the_view_where_it_was() {
        let mut s = Screen::new(60, 20);
        s.feed(&transcript(0, 200), &COLORS);
        s.scroll(50);
        let reading = view_top(&s);
        assert_eq!(reading, "turn 131: the agent said something");
        // All at once, then in pieces as a pty hands it over, then with a
        // new turn printed under it: the same lines stay at the top.
        let mut all = CLEAR_ALL.to_vec();
        all.extend(transcript(0, 200));
        s.feed(&all, &COLORS);
        assert_eq!((view_top(&s), s.scrolled()), (reading.clone(), 50));
        // However the pieces fall, one byte at a time included.
        for size in [1, 7, 33, 34, 35, 36, 37, 64, 512, 4096] {
            s.feed(CLEAR_ALL, &COLORS);
            for piece in transcript(0, 200).chunks(size) {
                s.feed(piece, &COLORS);
            }
            assert_eq!(
                (view_top(&s), s.scrolled()),
                (reading.clone(), 50),
                "{size}"
            );
        }
        s.feed(CLEAR_ALL, &COLORS);
        s.feed(&transcript(0, 205), &COLORS);
        assert_eq!((view_top(&s), s.scrolled()), (reading.clone(), 55));
    }

    // claude can wrap a redraw in a synchronized update (mode 2026), which
    // alacritty holds back until it ends: nothing in between ever shows.
    #[test]
    fn a_synchronized_redraw_shows_only_when_done_and_keeps_the_view() {
        let mut s = Screen::new(60, 20);
        s.feed(&transcript(0, 200), &COLORS);
        s.scroll(50);
        let reading = view_top(&s);
        let mut first = b"\x1b[?2026h".to_vec();
        first.extend(CLEAR_ALL);
        first.extend(transcript(0, 100));
        s.feed(&first, &COLORS);
        // Half the redraw is in, and the screen still shows the old frame.
        assert!(s.sync_deadline().is_some());
        assert_eq!((view_top(&s), s.scrolled()), (reading.clone(), 50));
        let mut rest = transcript(100, 200);
        rest.extend(b"\x1b[?2026l");
        s.feed(&rest, &COLORS);
        assert!(s.sync_deadline().is_none());
        assert_eq!((view_top(&s), s.scrolled()), (reading, 50));
    }

    #[test]
    fn a_view_whose_lines_never_come_back_stays_at_the_bottom() {
        let mut s = Screen::new(60, 20);
        s.feed(&transcript(0, 200), &COLORS);
        s.scroll(50);
        // A /clear: the scrollback goes and something else is printed.
        let mut cleared = CLEAR_ALL.to_vec();
        cleared.extend(b"fresh start\r\n");
        s.feed(&cleared, &COLORS);
        assert_eq!(s.scrolled(), 0);
        // Scrolling yourself, or typing (which goes to the bottom), ends
        // the looking: the old lines printed later don't pull the view up.
        s.scroll_to_bottom();
        s.feed(&transcript(0, 200), &COLORS);
        assert_eq!(s.scrolled(), 0);
        // At the bottom already, a redraw leaves it there.
        s.feed(CLEAR_ALL, &COLORS);
        s.feed(&transcript(0, 200), &COLORS);
        assert_eq!(s.scrolled(), 0);
    }

    #[test]
    fn a_full_screen_program_is_left_alone() {
        let mut s = Screen::new(60, 20);
        s.feed(&transcript(0, 200), &COLORS);
        s.scroll(30);
        // An alternate screen has no scrollback to keep a place in.
        s.feed(b"\x1b[?1049h\x1b[2J\x1b[3J\x1b[Hfull screen", &COLORS);
        assert!(s.modes().alt_screen);
        assert!(s.hold.is_none());
    }

    // alacritty leaves out the spaces at the end of a screen line, but not
    // the ones a selection ends in when text sits further right (a border,
    // a right-hand column). kennel's copy drops those too, and in a claude
    // tab the two columns its layout indents by.
    #[test]
    fn copies_drop_padding_and_claudes_indent() {
        let mut s = Screen::new(30, 4);
        s.feed(
            b"\x1b[38;5;246m  def go():\x1b[0m\r\n      return 1             |\r\n",
            &COLORS,
        );
        s.start_selection(SelectionType::Simple, at(0, 0), Side::Left);
        s.update_selection(at(1, 22), Side::Right);
        let raw = s.selection_text().unwrap();
        assert_eq!(raw, "  def go():\n      return 1         ");
        assert_eq!(
            s.copy_text(false).as_deref(),
            Some("  def go():\n      return 1")
        );
        assert_eq!(
            s.copy_text(true).as_deref(),
            Some("def go():\n    return 1")
        );
        // Begun at go, the line under it stays four past def.
        s.start_selection(SelectionType::Simple, at(0, 6), Side::Left);
        s.update_selection(at(1, 22), Side::Right);
        assert_eq!(s.copy_text(true).as_deref(), Some("go():\n    return 1"));
        // A block from column 2 cuts every line there alike.
        s.start_selection(SelectionType::Block, at(0, 2), Side::Left);
        s.update_selection(at(1, 22), Side::Right);
        assert_eq!(
            s.copy_text(true).as_deref(),
            Some("def go():\n    return 1")
        );
        s.clear_selection();
        assert_eq!(s.copy_text(true), None);
    }

    fn found(s: &Screen, query: &str) -> Vec<((i32, usize), (i32, usize))> {
        let Some(mut query) = find_query(query) else {
            return Vec::new();
        };
        s.find(&mut query)
            .iter()
            .map(|m| {
                let (a, b) = (m.start(), m.end());
                ((a.line.0, a.column.0), (b.line.0, b.column.0))
            })
            .collect()
    }

    #[test]
    fn find_reaches_into_the_scrollback() {
        let mut s = Screen::new(10, 3);
        for i in 0..8 {
            s.feed(format!("row {i}\r\n").as_bytes(), &COLORS);
        }
        // Rows 0 to 5 scrolled off; the screen holds row 6, row 7 and the prompt line.
        assert_eq!(found(&s, "row 1"), [((-5, 0), (-5, 4))]);
        assert_eq!(found(&s, "row").len(), 8);
        assert_eq!(found(&s, "row 7"), [((1, 0), (1, 4))]);
        assert!(found(&s, "").is_empty());
        assert!(found(&s, "nothing").is_empty());
    }

    #[test]
    fn find_keeps_the_newest_matches_past_the_limit() {
        let mut s = Screen::new(10, 3);
        for i in 0..FIND_LIMIT + 5 {
            s.feed(format!("x {i}\r\n").as_bytes(), &COLORS);
        }
        let all = found(&s, "x");
        assert_eq!(all.len(), FIND_LIMIT);
        // The last line printed is on screen, just above the prompt line.
        assert_eq!(all.last(), Some(&((1, 0), (1, 0))));
        assert!(all.windows(2).all(|w| w[0].0 < w[1].0));
        // A match on the very last cell is found too.
        let mut s = Screen::new(4, 2);
        s.feed(b"ab\r\nxyab", &COLORS);
        assert_eq!(found(&s, "ab"), [((0, 0), (0, 1)), ((1, 2), (1, 3))]);
    }

    #[test]
    fn find_ignores_case_until_a_capital_is_typed() {
        let mut s = Screen::new(30, 2);
        s.feed(b"Hello hello HELLO", &COLORS);
        assert_eq!(found(&s, "hello").len(), 3);
        assert_eq!(found(&s, "Hello"), [((0, 0), (0, 4))]);
    }

    fn found_as(s: &Screen, query: &str, mode: FindMode) -> Vec<((i32, usize), (i32, usize))> {
        let Ok(Some(mut query)) = find_query_as(query, mode) else {
            return Vec::new();
        };
        s.find(&mut query)
            .iter()
            .map(|m| {
                let (a, b) = (m.start(), m.end());
                ((a.line.0, a.column.0), (b.line.0, b.column.0))
            })
            .collect()
    }

    const PLAIN_FIND: FindMode = FindMode {
        case: false,
        regex: false,
    };

    #[test]
    fn the_find_bar_matches_case_only_when_asked() {
        let mut s = Screen::new(30, 2);
        s.feed(b"Hello hello HELLO", &COLORS);
        assert_eq!(found_as(&s, "hello", PLAIN_FIND).len(), 3);
        // A capital alone no longer turns case on.
        assert_eq!(found_as(&s, "Hello", PLAIN_FIND).len(), 3);
        let case = FindMode {
            case: true,
            ..PLAIN_FIND
        };
        assert_eq!(found_as(&s, "Hello", case), [((0, 0), (0, 4))]);
        assert_eq!(found_as(&s, "hello", case), [((0, 6), (0, 10))]);
        assert!(found_as(&s, "hELLO", case).is_empty());
    }

    #[test]
    fn the_find_bar_reads_a_regex_when_asked() {
        let mut s = Screen::new(40, 2);
        s.feed(b"a.b axb error: 42 Error: 7", &COLORS);
        // Plain text keeps a dot a dot.
        assert_eq!(found_as(&s, "a.b", PLAIN_FIND), [((0, 0), (0, 2))]);
        let regex = FindMode {
            regex: true,
            ..PLAIN_FIND
        };
        assert_eq!(found_as(&s, "a.b", regex).len(), 2);
        assert_eq!(
            found_as(&s, r"error: \d+", regex),
            [((0, 8), (0, 16)), ((0, 18), (0, 25))]
        );
        // Matches don't overlap: 42 is one match, not 42 and 4.
        assert_eq!(
            found_as(&s, r"\d+", regex),
            [((0, 15), (0, 16)), ((0, 25), (0, 25))]
        );
        assert_eq!(found(&s, "x"), [((0, 5), (0, 5))]);
        // \S has a capital, which must not turn case on by itself.
        assert_eq!(found_as(&s, r"e\S+r:", regex).len(), 2);
        let both = FindMode {
            case: true,
            regex: true,
        };
        assert_eq!(found_as(&s, r"E\w+:", both), [((0, 18), (0, 23))]);
        // The search engine never reports an empty match, so a pattern that
        // can match nothing finds only where it matches something: x* finds
        // the one x, and ^ alone finds nothing.
        assert_eq!(found_as(&s, "x*", regex), [((0, 5), (0, 5))]);
        assert!(found_as(&s, "^", regex).is_empty());
    }

    #[test]
    fn the_find_bar_takes_word_boundaries() {
        let mut s = Screen::new(40, 2);
        s.feed(b"ERROR xERROR ERRORS error", &COLORS);
        let regex = FindMode {
            case: false,
            regex: true,
        };
        assert_eq!(
            found_as(&s, r"\bERROR\b", regex),
            [((0, 0), (0, 4)), ((0, 20), (0, 24))]
        );
        assert_eq!(found_as(&s, r"ERROR\b", regex).len(), 3);
        assert!(found_as(&s, r"\bRROR", regex).is_empty());
        assert_eq!(found_as(&s, r"x\BERROR", regex), [((0, 6), (0, 11))]);
        assert_eq!(found_as(&s, r"RRO\B", regex).len(), 4);
        // The terminal's search engine never finds a \B that starts the
        // pattern, though it is valid; this shows when an upgrade fixes it.
        assert!(found_as(&s, r"\BRROR", regex).is_empty());
        assert_eq!(found_as(&s, r"\b{start}ERRORS", regex).len(), 1);
        let both = FindMode {
            case: true,
            regex: true,
        };
        assert_eq!(found_as(&s, r"\bERROR\b", both), [((0, 0), (0, 4))]);
    }

    #[test]
    fn only_unescaped_word_boundaries_are_made_ascii() {
        assert_eq!(
            ascii_word_boundaries(r"\bERROR\b"),
            r"(?-u:\b)ERROR(?-u:\b)"
        );
        assert_eq!(ascii_word_boundaries(r"\Bx"), r"(?-u:\B)x");
        assert_eq!(ascii_word_boundaries(r"\b{start}x"), r"(?-u:\b{start})x");
        assert_eq!(ascii_word_boundaries(r"\\b\d"), r"\\b\d");
        assert_eq!(ascii_word_boundaries(r"a\"), r"a\");
    }

    #[test]
    fn a_regex_too_big_to_search_says_so() {
        let regex = FindMode {
            case: false,
            regex: true,
        };
        assert_eq!(
            find_query_as(r"\w{50}", regex).err(),
            Some(BadPattern::TooComplex)
        );
        // An escaped backslash before b is a backslash and a b.
        let mut s = Screen::new(20, 2);
        s.feed(b"a\\bc", &COLORS);
        assert_eq!(found_as(&s, r"\\b", regex), [((0, 1), (0, 2))]);
    }

    #[test]
    fn a_broken_regex_is_told_apart_from_no_match() {
        let regex = FindMode {
            case: false,
            regex: true,
        };
        let invalid = Some(BadPattern::Invalid);
        assert_eq!(find_query_as("(unclosed", regex).err(), invalid);
        assert_eq!(find_query_as("[a-", regex).err(), invalid);
        assert_eq!(find_query_as(r"\b{nope}", regex).err(), invalid);
        // The same text as plain text is fine.
        assert!(matches!(
            find_query_as("(unclosed", PLAIN_FIND),
            Ok(Some(_))
        ));
        assert!(matches!(find_query_as("", regex), Ok(None)));
    }

    #[test]
    fn find_takes_the_query_literally_and_follows_wraps() {
        let mut s = Screen::new(10, 3);
        s.feed(b"a.b axb (x) wrapped", &COLORS);
        assert_eq!(found(&s, "a.b"), [((0, 0), (0, 2))]);
        assert_eq!(found(&s, "(x)"), [((0, 8), (1, 0))]);
        assert_eq!(found(&s, "x)"), [((0, 9), (1, 0))]);
        // Two in a row are two, not three that overlap.
        let mut s = Screen::new(10, 2);
        s.feed(b"aaaa", &COLORS);
        assert_eq!(found(&s, "aa"), [((0, 0), (0, 1)), ((0, 2), (0, 3))]);
    }

    #[test]
    fn reveal_centers_a_line_that_was_off_screen() {
        let mut s = Screen::new(10, 4);
        for i in 0..20 {
            s.feed(format!("{i}\r\n").as_bytes(), &COLORS);
        }
        s.reveal(Line(2));
        assert_eq!(s.scrolled(), 0);
        s.reveal(Line(-10));
        // Line -10 now shows on row 2 of 4.
        assert_eq!(s.scrolled(), 12);
        s.reveal(Line(-9));
        assert_eq!(s.scrolled(), 12);
        s.reveal(Line(3));
        assert_eq!(s.scrolled(), 0);
    }

    #[test]
    fn content_walks_the_visible_grid() {
        let mut s = Screen::new(4, 2);
        s.feed(b"ab\r\ncd", &COLORS);
        let text: String = s.content().display_iter.map(|cell| cell.c).collect();
        assert_eq!(text, "ab  cd  ");
        assert_eq!(s.grid()[Line(1)][Column(1)].c, 'd');
    }

    // What find_first gives for `query`: each line's row, where its match
    // starts and the match as the snippet marks it.
    fn first(s: &Screen, query: &str, cap: usize) -> Vec<(usize, (i32, usize), String)> {
        let Some(mut query) = search_query(query) else {
            return Vec::new();
        };
        s.find_first(&mut query, cap)
            .into_iter()
            .map(|f| {
                let marked = f.hit.snippet[f.hit.mark.clone()].to_string();
                (f.row, (f.at.line.0, f.at.column.0), marked)
            })
            .collect()
    }

    #[test]
    fn what_a_tab_printed_is_found_in_its_scrollback_newest_first() {
        let mut s = Screen::new(40, 4);
        s.feed(b"error: listen EADDRINUSE :::3000\r\n", &COLORS);
        for i in 0..30 {
            s.feed(format!("GET /page/{i} 200\r\n").as_bytes(), &COLORS);
        }
        s.feed(b"  Error: address already in use", &COLORS);
        // The first line has gone up into the scrollback, row 1 of 32.
        assert_eq!(
            first(&s, "eaddrinuse", 3),
            [(1, (-28, 14), "EADDRINUSE".to_string())]
        );
        // Case is ignored either way, the newest line comes first, and the
        // indent is left out of the snippet.
        let found = first(&s, "ERROR:", 3);
        assert_eq!(found[0], (32, (3, 2), "Error:".to_string()));
        assert_eq!(found[1].0, 1);
        let Some(mut query) = search_query("address") else {
            panic!("no query");
        };
        let hit = &s.find_first(&mut query, 1)[0].hit;
        assert_eq!(hit.snippet, "Error: address already in use");
        assert!(first(&s, "not printed", 3).is_empty());
        assert!(first(&s, "   ", 3).is_empty());
    }

    #[test]
    fn a_line_that_wraps_is_found_once_and_whole() {
        let mut s = Screen::new(10, 4);
        // "address already in use" wraps from the first row onto the next
        // two, with the match cut across them.
        s.feed(b"x: address already in use\r\nok", &COLORS);
        let Some(mut query) = search_query("already in") else {
            panic!("no query");
        };
        let found = s.find_first(&mut query, 3);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].hit.snippet, "x: address already in use");
        assert_eq!(
            &found[0].hit.snippet[found[0].hit.mark.clone()],
            "already in"
        );
        assert_eq!((found[0].at.line.0, found[0].at.column.0), (1, 1));
        // Two matches on one line count as one.
        s.feed(b"\r\nuse use use", &COLORS);
        assert_eq!(first(&s, "use", 3).len(), 2);
    }

    #[test]
    fn a_line_wrapped_across_the_scrollback_is_built_once() {
        // Minified output from one command: a single line wrapped over every
        // row the scrollback keeps, with a match every 300 chars.
        let cols = 200;
        let mut s = Screen::new(cols, 24);
        let chunk = format!("needle{}", "x".repeat(294));
        let line = chunk.repeat(usize::from(cols) * (SCROLLBACK + 24) / 300);
        s.feed(line.as_bytes(), &COLORS);
        let Some(mut query) = search_query("needle") else {
            panic!("no query");
        };
        LINES_BUILT.with(|n| n.set(0));
        let found = s.find_first(&mut query, 3);
        assert_eq!(found.len(), 1);
        assert!(found[0].hit.snippet.contains("needle"));
        assert_eq!(LINES_BUILT.with(|n| n.get()), 1);
        // A line printed below it is still found, and the long one once more.
        s.feed(b"\r\nneedle again", &COLORS);
        LINES_BUILT.with(|n| n.set(0));
        assert_eq!(s.find_first(&mut query, 3).len(), 2);
        assert_eq!(LINES_BUILT.with(|n| n.get()), 2);
    }

    #[test]
    fn finding_stops_at_the_cap() {
        let mut s = Screen::new(20, 5);
        for i in 0..50 {
            s.feed(format!("fail {i}\r\n").as_bytes(), &COLORS);
        }
        let found = first(&s, "fail", 3);
        assert_eq!(found.len(), 3);
        let rows: Vec<usize> = found.iter().map(|f| f.0).collect();
        // The newest three, counted from the top of the scrollback.
        assert_eq!(rows, [50, 49, 48]);
        assert!(first(&s, "fail", 0).is_empty());
    }

    #[test]
    fn a_cleared_screen_and_scrollback_find_nothing_of_before() {
        let mut s = Screen::new(30, 4);
        for i in 0..10 {
            s.feed(format!("EADDRINUSE {i}\r\n").as_bytes(), &COLORS);
        }
        assert_eq!(first(&s, "eaddrinuse", 30).len(), 10);
        // What clear prints: home, erase the screen, erase the scrollback.
        s.feed(b"\x1b[H\x1b[2J\x1b[3J$ ", &COLORS);
        assert!(first(&s, "eaddrinuse", 30).is_empty());
        s.feed(b"EADDRINUSE again", &COLORS);
        assert_eq!(
            first(&s, "eaddrinuse", 30),
            [(1, (0, 2), "EADDRINUSE".to_string())]
        );
    }
}
