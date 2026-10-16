use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Instant;

use alacritty_terminal::event::{Event, EventListener, WindowSize};
use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::index::{Column, Line, Point};
use alacritty_terminal::term::cell::{Cell, Flags};
use alacritty_terminal::term::{Config, Term, TermMode};
use alacritty_terminal::vte::ansi::{Color as AnsiColor, CursorShape, NamedColor, Processor};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier};

pub use alacritty_terminal::vte::ansi::Rgb;

const SCROLLBACK: usize = 2000;

// alacritty_terminal 0.26 loops forever allocating when a grid holding a wide
// char is resized to one column, and panics printing a wide char there.
const GRID_MIN_COLS: u16 = 2;
const GRID_MIN_ROWS: u16 = 1;

const PALETTE: [Color; 16] = [
    Color::Black,
    Color::Red,
    Color::Green,
    Color::Yellow,
    Color::Blue,
    Color::Magenta,
    Color::Cyan,
    Color::Gray,
    Color::DarkGray,
    Color::LightRed,
    Color::LightGreen,
    Color::LightYellow,
    Color::LightBlue,
    Color::LightMagenta,
    Color::LightCyan,
    Color::White,
];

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
}

impl Screen {
    pub fn new(cols: u16, rows: u16) -> Screen {
        let (cols, rows) = (cols.max(GRID_MIN_COLS), rows.max(GRID_MIN_ROWS));
        let (tx, events) = channel();
        let config = Config {
            scrolling_history: SCROLLBACK,
            ..Config::default()
        };
        let term = Term::new(config, &size(cols, rows), Events(tx));
        Screen {
            term,
            parser: Processor::new(),
            events,
            cols,
            rows,
        }
    }

    pub fn feed(&mut self, bytes: &[u8], colors: &Colors) -> Vec<u8> {
        self.parser.advance(&mut self.term, bytes);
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
                    // kennel never knows the outer terminal's pixel size; a
                    // typical cell keeps pixel answers plausible.
                    let size = WindowSize {
                        num_lines: self.rows,
                        num_cols: self.cols,
                        cell_width: 8,
                        cell_height: 16,
                    };
                    reply.extend_from_slice(format(size).as_bytes());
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
            self.parser.stop_sync(&mut self.term);
        }
    }

    pub fn resize(&mut self, cols: u16, rows: u16) {
        self.cols = cols.max(GRID_MIN_COLS);
        self.rows = rows.max(GRID_MIN_ROWS);
        self.term.resize(size(self.cols, self.rows));
    }

    pub fn size(&self) -> (u16, u16) {
        (self.cols, self.rows)
    }

    pub fn scroll(&mut self, lines: i32) {
        self.term.scroll_display(Scroll::Delta(lines));
    }

    pub fn scroll_to_bottom(&mut self) {
        self.term.scroll_display(Scroll::Bottom);
    }

    pub fn scrolled(&self) -> usize {
        self.term.grid().display_offset()
    }

    pub fn render(&self, area: Rect, buf: &mut Buffer) {
        let grid = self.term.grid();
        let offset = grid.display_offset() as i32;
        let rows = grid.screen_lines().min(usize::from(area.height));
        let cols = grid.columns().min(usize::from(area.width));
        let spacer = Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER;
        for y in 0..rows {
            let row = &grid[Line(y as i32 - offset)];
            for x in 0..cols {
                let cell = &row[Column(x)];
                if cell.flags.intersects(spacer) {
                    continue;
                }
                let wide = cell.flags.contains(Flags::WIDE_CHAR);
                if wide && x + 1 >= cols {
                    continue;
                }
                let out = &mut buf[(area.x + x as u16, area.y + y as u16)];
                paint(cell, wide, out);
            }
        }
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

// Claude and codex report what they are doing with OSC 7501 ("state=working"
// and so on); claude only does it after the terminal answers its "?" probe.
pub fn activity(bytes: &[u8]) -> Option<Activity> {
    let mut last = None;
    let mut rest = bytes;
    while let Some(i) = find(rest, b"\x1b]7501;") {
        rest = &rest[i + 7..];
        let end = rest
            .iter()
            .position(|&b| b == 0x07 || b == 0x1b)
            .unwrap_or(rest.len());
        let body = String::from_utf8_lossy(&rest[..end]);
        for field in body.split(':') {
            last = match field {
                "state=working" => Some(Activity::Working),
                "state=blocked" => Some(Activity::Blocked),
                "state=idle" | "state=clear" => Some(Activity::Idle),
                _ => last,
            };
        }
    }
    last
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    find(haystack, needle).is_some()
}

fn paint(cell: &Cell, wide: bool, out: &mut ratatui::buffer::Cell) {
    match cell.zerowidth() {
        Some(extra) => {
            let mut text = String::from(cell.c);
            // The outer terminal widens a narrow cell followed by VS16 or ZWJ,
            // which would shift the rest of the line by one column.
            text.extend(
                extra
                    .iter()
                    .filter(|&&c| c != '\u{200d}' && (wide || c != '\u{fe0f}')),
            );
            out.set_symbol(&text);
        }
        None => {
            out.set_char(cell.c);
        }
    }
    let f = cell.flags;
    let mut modifier = Modifier::empty();
    for (flag, m) in [
        (Flags::BOLD, Modifier::BOLD),
        (Flags::DIM, Modifier::DIM),
        (Flags::ITALIC, Modifier::ITALIC),
        (Flags::INVERSE, Modifier::REVERSED),
        (Flags::HIDDEN, Modifier::HIDDEN),
        (Flags::STRIKEOUT, Modifier::CROSSED_OUT),
    ] {
        if f.contains(flag) {
            modifier |= m;
        }
    }
    if f.intersects(Flags::ALL_UNDERLINES) {
        modifier |= Modifier::UNDERLINED;
    }
    out.fg = color(cell.fg);
    out.bg = color(cell.bg);
    out.modifier = modifier;
}

fn color(color: AnsiColor) -> Color {
    match color {
        AnsiColor::Spec(rgb) => Color::Rgb(rgb.r, rgb.g, rgb.b),
        AnsiColor::Indexed(i) => PALETTE
            .get(usize::from(i))
            .copied()
            .unwrap_or(Color::Indexed(i)),
        AnsiColor::Named(name) => {
            let i = name as usize;
            let dim = NamedColor::DimBlack as usize..=NamedColor::DimWhite as usize;
            if i < 16 {
                PALETTE[i]
            } else if dim.contains(&i) {
                PALETTE[i - NamedColor::DimBlack as usize]
            } else {
                Color::Reset
            }
        }
    }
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

    fn draw(screen: &Screen) -> Buffer {
        let (cols, rows) = screen.size();
        let area = Rect::new(0, 0, cols, rows);
        let mut buf = Buffer::empty(area);
        screen.render(area, &mut buf);
        buf
    }

    fn line(buf: &Buffer, y: u16) -> String {
        let mut text = String::new();
        let mut skip = 0;
        for x in 0..buf.area.width {
            if skip > 0 {
                skip -= 1;
                continue;
            }
            let symbol = buf[(x, y)].symbol();
            skip = unicode_width::UnicodeWidthStr::width(symbol).saturating_sub(1);
            text.push_str(symbol);
        }
        text.trim_end().to_string()
    }

    #[test]
    fn cells_and_attributes() {
        let mut s = Screen::new(20, 4);
        s.feed(
            "\x1b[1;3;4;7;38;5;196;48;2;1;2;3mA\x1b[0m\x1b[2;31mb你c".as_bytes(),
            &COLORS,
        );
        let buf = draw(&s);
        let a = &buf[(0, 0)];
        assert_eq!(a.symbol(), "A");
        let want = Modifier::BOLD | Modifier::ITALIC | Modifier::UNDERLINED | Modifier::REVERSED;
        assert_eq!(a.modifier, want);
        assert_eq!((a.fg, a.bg), (Color::Indexed(196), Color::Rgb(1, 2, 3)));
        assert_eq!(buf[(1, 0)].modifier, Modifier::DIM);
        assert_eq!(buf[(1, 0)].fg, Color::Red);
        assert_eq!(buf[(2, 0)].symbol(), "你");
        assert_eq!(buf[(4, 0)].symbol(), "c");
        assert_eq!(buf[(5, 0)].fg, Color::Reset);
        assert_eq!(line(&buf, 0), "Ab你c");
        assert_eq!(s.cursor(), Some((5, 0)));
    }

    #[test]
    fn narrow_cells_drop_presentation_selectors() {
        let mut s = Screen::new(20, 2);
        s.feed("\u{2764}\u{fe0f}x".as_bytes(), &COLORS);
        let buf = draw(&s);
        assert_eq!(buf[(0, 0)].symbol(), "\u{2764}");
        assert_eq!(buf[(1, 0)].symbol(), "x");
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

    #[test]
    fn scrollback_view() {
        let mut s = Screen::new(10, 3);
        for i in 0..50 {
            s.feed(format!("line{i}\r\n").as_bytes(), &COLORS);
        }
        assert_eq!(line(&draw(&s), 1), "line49");
        s.scroll(10);
        assert_eq!((s.scrolled(), line(&draw(&s), 1).as_str()), (10, "line39"));
        assert_eq!(s.cursor(), None);
        s.scroll(10_000);
        assert_eq!(s.scrolled(), 48);
        s.scroll_to_bottom();
        assert_eq!(s.scrolled(), 0);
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
    fn render_clips_to_area() {
        let mut s = Screen::new(10, 3);
        s.feed(b"abcdefghij\r\nsecond", &COLORS);
        let area = Rect::new(2, 1, 4, 1);
        let mut buf = Buffer::empty(Rect::new(0, 0, 8, 3));
        s.render(area, &mut buf);
        assert_eq!(line(&buf, 1), "  abcd");
        assert_eq!(line(&buf, 2), "");
    }

    #[test]
    fn synchronized_output_is_held_until_end() {
        let mut s = Screen::new(10, 3);
        s.feed(b"\x1b[?2026hhidden", &COLORS);
        assert_eq!(line(&draw(&s), 0), "");
        assert!(s.sync_deadline().is_some());
        s.feed(b"\x1b[?2026l", &COLORS);
        assert_eq!(line(&draw(&s), 0), "hidden");
    }
}
