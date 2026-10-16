use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Line};
use alacritty_terminal::term::cell::{Cell, Flags};
use alacritty_terminal::vte::ansi::{Color as AnsiColor, NamedColor};
use kennel::term::Screen;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier};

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

pub fn screen(screen: &Screen, area: Rect, buf: &mut Buffer) {
    let grid = screen.grid();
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
    use kennel::term::{Colors, Rgb};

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

    fn draw(s: &Screen) -> Buffer {
        let (cols, rows) = s.size();
        let area = Rect::new(0, 0, cols, rows);
        let mut buf = Buffer::empty(area);
        screen(s, area, &mut buf);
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
    fn render_clips_to_area() {
        let mut s = Screen::new(10, 3);
        s.feed(b"abcdefghij\r\nsecond", &COLORS);
        let area = Rect::new(2, 1, 4, 1);
        let mut buf = Buffer::empty(Rect::new(0, 0, 8, 3));
        screen(&s, area, &mut buf);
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
