//! The last screen of a tab that went to sleep, kept in the state folder so a
//! sleeping tab can show where it stopped. A screen is stored as the text and
//! colors of its cells, written back out as plain SGR escape codes, and read
//! back by feeding them to a fresh terminal grid of the same size. Names
//! colors by their ANSI number where the program did, so the screen follows
//! the theme.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Line};
use alacritty_terminal::term::cell::{Cell, Flags};
use alacritty_terminal::vte::ansi::{Color, NamedColor, Rgb};

use crate::term::{Colors, Screen};

pub const DIR: &str = "screens";
const MAGIC: &str = "kennel-screen 1";
// A screen bigger than this keeps its bottom rows and left columns: what a
// program printed last is at the bottom.
const MAX_COLS: usize = 400;
const MAX_ROWS: usize = 200;
const MAX_BYTES: usize = 512 * 1024;

// A cell's look, as far as the screen keeps it.
#[derive(Clone, Copy, PartialEq)]
struct Look {
    fg: Color,
    bg: Color,
    flags: Flags,
}

const DIM_BLACK: usize = NamedColor::DimBlack as usize;
const DIM_WHITE: usize = NamedColor::DimWhite as usize;

const KEPT: Flags = Flags::BOLD
    .union(Flags::DIM)
    .union(Flags::ITALIC)
    .union(Flags::ALL_UNDERLINES)
    .union(Flags::INVERSE)
    .union(Flags::HIDDEN)
    .union(Flags::STRIKEOUT);

impl Look {
    fn of(cell: &Cell) -> Look {
        Look {
            fg: cell.fg,
            bg: cell.bg,
            flags: cell.flags & KEPT,
        }
    }

    fn plain(&self) -> bool {
        self.bg == Color::Named(NamedColor::Background)
            && !self
                .flags
                .intersects(Flags::INVERSE | Flags::ALL_UNDERLINES | Flags::STRIKEOUT)
    }

    // The SGR sequence that sets this look from scratch.
    fn sgr(&self, out: &mut Vec<u8>) {
        let mut codes = vec!["0".to_string()];
        let f = self.flags;
        let mut dim = f.contains(Flags::DIM);
        let fg = match self.fg {
            // The dim named colors are SGR 2 on their bright-less base.
            Color::Named(n) if (DIM_BLACK..=DIM_WHITE).contains(&(n as usize)) => {
                dim = true;
                Some(format!("{}", 30 + n as usize - DIM_BLACK))
            }
            Color::Named(NamedColor::DimForeground) => {
                dim = true;
                None
            }
            color => color_code(color, 30),
        };
        for (flag, code) in [
            (Flags::BOLD, "1"),
            (Flags::ITALIC, "3"),
            (Flags::INVERSE, "7"),
            (Flags::HIDDEN, "8"),
            (Flags::STRIKEOUT, "9"),
        ] {
            if f.contains(flag) {
                codes.push(code.into());
            }
        }
        if dim {
            codes.push("2".into());
        }
        let underline = if f.contains(Flags::UNDERCURL) {
            Some("4:3")
        } else if f.contains(Flags::DOUBLE_UNDERLINE) {
            Some("4:2")
        } else if f.contains(Flags::DOTTED_UNDERLINE) {
            Some("4:4")
        } else if f.contains(Flags::DASHED_UNDERLINE) {
            Some("4:5")
        } else if f.contains(Flags::UNDERLINE) {
            Some("4")
        } else {
            None
        };
        codes.extend(underline.map(String::from));
        codes.extend(fg);
        codes.extend(color_code(self.bg, 40));
        out.extend_from_slice(format!("\x1b[{}m", codes.join(";")).as_bytes());
    }
}

// 30 for a foreground, 40 for a background. The default colors need no code.
fn color_code(color: Color, base: usize) -> Option<String> {
    match color {
        Color::Named(n) if (n as usize) < 8 => Some(format!("{}", base + n as usize)),
        Color::Named(n) if (n as usize) < 16 => Some(format!("{}", base + 60 + n as usize - 8)),
        Color::Named(_) => None,
        Color::Indexed(i) => Some(format!("{};5;{i}", base + 8)),
        Color::Spec(Rgb { r, g, b }) => Some(format!("{};2;{r};{g};{b}", base + 8)),
    }
}

// What the screen shows now, as the contents of a screen file: the visible
// grid only, without its scrollback.
pub fn capture(screen: &Screen) -> Vec<u8> {
    let grid = screen.grid();
    let cols = grid.columns().min(MAX_COLS);
    let first = grid.screen_lines().saturating_sub(MAX_ROWS);
    let mut rows: Vec<Vec<u8>> = (first..grid.screen_lines())
        .map(|y| {
            let row = &grid[Line(y as i32)];
            let cells: Vec<&Cell> = (0..cols).map(|x| &row[Column(x)]).collect();
            encode_row(&cells)
        })
        .collect();
    // Past the limit, the rows at the top are emptied first. They stay as
    // blank rows, so the rest sit where they were on the terminal.
    let mut total: usize = rows.iter().map(|r| r.len() + 2).sum();
    for row in &mut rows {
        if total <= MAX_BYTES {
            break;
        }
        total -= row.len();
        row.clear();
    }
    let mut out = format!("{MAGIC} {cols} {}\n", rows.len().max(1)).into_bytes();
    out.extend(rows.join(&b"\r\n"[..]));
    out
}

// Each row starts from the default look, so any row reads on its own.
fn encode_row(cells: &[&Cell]) -> Vec<u8> {
    let end = cells
        .iter()
        .rposition(|c| c.c != ' ' || !Look::of(c).plain())
        .map_or(0, |i| i + 1);
    let mut out = Vec::new();
    let mut look: Option<Look> = None;
    for cell in &cells[..end] {
        if cell.flags.contains(Flags::WIDE_CHAR_SPACER) {
            continue;
        }
        let this = Look::of(cell);
        if look != Some(this) && !(look.is_none() && this == DEFAULT) {
            this.sgr(&mut out);
        }
        look = Some(this);
        let c = if cell.flags.contains(Flags::LEADING_WIDE_CHAR_SPACER) || cell.c.is_control() {
            ' '
        } else {
            cell.c
        };
        let mut buf = [0; 4];
        out.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
        for extra in cell.zerowidth().into_iter().flatten() {
            if !extra.is_control() {
                out.extend_from_slice(extra.encode_utf8(&mut buf).as_bytes());
            }
        }
    }
    if look.is_some_and(|l| l != DEFAULT) {
        out.extend_from_slice(b"\x1b[0m");
    }
    out
}

const DEFAULT: Look = Look {
    fg: Color::Named(NamedColor::Foreground),
    bg: Color::Named(NamedColor::Background),
    flags: Flags::empty(),
};

// A screen file back as a terminal grid to draw, with no cursor. None when it
// isn't one.
pub fn restore(file: &[u8]) -> Option<Screen> {
    let newline = file.iter().position(|&b| b == b'\n')?;
    let header = std::str::from_utf8(&file[..newline]).ok()?;
    let size = header.strip_prefix(MAGIC)?.trim();
    let (cols, rows) = size.split_once(' ')?;
    let cols: u16 = cols
        .parse()
        .ok()
        .filter(|&c| (1..=MAX_COLS as u16).contains(&c))?;
    let rows: u16 = rows
        .parse()
        .ok()
        .filter(|&r| (1..=MAX_ROWS as u16).contains(&r))?;
    let mut screen = Screen::new(cols, rows);
    // Only replies come of these, and nothing hears them.
    let colors = Colors {
        fg: Rgb { r: 0, g: 0, b: 0 },
        bg: Rgb { r: 0, g: 0, b: 0 },
    };
    screen.feed(&file[newline + 1..], &colors);
    screen.feed(b"\x1b[0m\x1b[?25l", &colors);
    Some(screen)
}

// A new name for a tab's screen file.
pub fn new_name() -> String {
    uuid::Uuid::new_v4().simple().to_string()
}

// Where a screen file lives. A name from a hand-edited tabs.json that could
// reach outside the folder gives None.
pub fn path(state: &Path, name: &str) -> Option<PathBuf> {
    let fits = !name.is_empty()
        && name.len() <= 64
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
    fits.then(|| state.join(DIR).join(name))
}

// Written to a temporary file and renamed, readable only by you: it holds
// whatever the tab printed.
pub fn save(state: &Path, name: &str, contents: &[u8]) -> io::Result<()> {
    let path = path(state, name).ok_or_else(|| io::Error::other("bad screen name"))?;
    let dir = state.join(DIR);
    let mut builder = fs::DirBuilder::new();
    let mut options = OpenOptions::new();
    // Unix permission bits; this belongs in the platform module once it
    // has a place for private files.
    #[cfg(unix)]
    {
        use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
        builder.mode(0o700);
        options.mode(0o600);
    }
    builder.recursive(true).create(&dir)?;
    let tmp = dir.join(format!("{name}.tmp"));
    let mut file = options.write(true).create(true).truncate(true).open(&tmp)?;
    file.write_all(contents)?;
    fs::rename(tmp, path)
}

// A screen file's contents, no more than a screen file can hold.
pub fn read(state: &Path, name: &str) -> Option<Vec<u8>> {
    let file = File::open(path(state, name)?).ok()?;
    let mut bytes = Vec::new();
    file.take(MAX_BYTES as u64 + 1024)
        .read_to_end(&mut bytes)
        .ok()?;
    Some(bytes)
}

pub fn load(state: &Path, name: &str) -> Option<Screen> {
    restore(&read(state, name)?)
}

pub fn remove(state: &Path, name: &str) {
    if let Some(path) = path(state, name) {
        let _ = fs::remove_file(path);
    }
}

// Deletes every screen file no tab names any more, and leftovers of a write
// cut short. Returns how many went.
pub fn prune<'a>(state: &Path, keep: impl IntoIterator<Item = &'a str>) -> usize {
    let keep: Vec<&str> = keep.into_iter().collect();
    let Ok(entries) = fs::read_dir(state.join(DIR)) else {
        return 0;
    };
    let mut removed = 0;
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if !keep.contains(&name.as_ref()) && fs::remove_file(entry.path()).is_ok() {
            removed += 1;
        }
    }
    removed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn colors() -> Colors {
        Colors {
            fg: Rgb {
                r: 255,
                g: 255,
                b: 255,
            },
            bg: Rgb { r: 0, g: 0, b: 0 },
        }
    }

    fn screen(cols: u16, rows: u16, bytes: &str) -> Screen {
        let mut screen = Screen::new(cols, rows);
        screen.feed(bytes.as_bytes(), &colors());
        screen
    }

    fn cell(screen: &Screen, row: i32, col: usize) -> Cell {
        screen.grid()[Line(row)][Column(col)].clone()
    }

    #[test]
    fn text_and_colors_come_back() {
        let shown = "plain \x1b[1;31mbold red\x1b[0m \x1b[38;5;110mindexed\x1b[0m\r\n\
            \x1b[48;2;10;20;30m rgb bg \x1b[0m \x1b[3;4mitalic\x1b[0m \x1b[2mdim\x1b[0m\r\n\
            \x1b[7minverse\x1b[0m wide 日本 ok";
        let before = screen(40, 4, shown);
        let file = capture(&before);
        assert!(file.starts_with(b"kennel-screen 1 40 4\n"));
        let after = restore(&file).unwrap();
        assert_eq!(after.last_lines(4), before.last_lines(4));
        for (row, col) in [(0, 6), (0, 15), (1, 1), (1, 10), (1, 17), (2, 0), (2, 14)] {
            let (a, b) = (cell(&before, row, col), cell(&after, row, col));
            assert_eq!(
                (a.c, a.fg, a.bg, a.flags),
                (b.c, b.fg, b.bg, b.flags),
                "{row} {col}"
            );
        }
        assert_eq!(after.cursor(), None);
    }

    #[test]
    fn blank_rows_and_trailing_blanks_cost_nothing() {
        let file = capture(&screen(80, 24, "$ ls\r\n"));
        let body = &file[file.iter().position(|&b| b == b'\n').unwrap() + 1..];
        let mut want = b"$ ls".to_vec();
        want.extend("\r\n".repeat(23).bytes());
        assert_eq!(body, want);
    }

    #[test]
    fn a_huge_screen_keeps_its_bottom() {
        let mut text = String::new();
        for i in 0..300 {
            text.push_str(&format!("line {i}\r\n"));
        }
        text.push_str("last");
        let file = capture(&screen(500, 300, &text));
        let after = restore(&file).unwrap();
        assert_eq!(after.size(), (MAX_COLS as u16, MAX_ROWS as u16));
        assert_eq!(after.last_lines(1), ["last"]);
    }

    #[test]
    fn a_heavy_screen_empties_its_top_rows_in_place() {
        // Every cell a different true color: far past the byte limit.
        let mut text = String::new();
        for y in 0..160 {
            for x in 0..200 {
                text.push_str(&format!("\x1b[48;2;{x};{y};7m#"));
            }
            text.push_str("\x1b[0m\r\n");
        }
        text.push_str("last");
        let file = capture(&screen(200, 161, &text));
        assert!(file.len() <= MAX_BYTES + 64);
        let after = restore(&file).unwrap();
        assert_eq!(after.size(), (200, 161));
        let lines = after.last_lines(161);
        assert_eq!(lines.len(), 161);
        assert!(lines[0].is_empty());
        assert_eq!(lines[159], "#".repeat(200));
        assert_eq!(lines[160], "last");
    }

    #[test]
    fn junk_is_not_a_screen() {
        assert!(restore(b"").is_none());
        assert!(restore(b"hello\nworld").is_none());
        assert!(restore(b"kennel-screen 1 0 5\nx").is_none());
        assert!(restore(b"kennel-screen 1 99999 5\nx").is_none());
        assert!(restore(b"kennel-screen 1 10 2\n\x1b]52;c;aGk=\x07hi").is_some());
    }

    #[test]
    fn names_stay_inside_the_folder() {
        let state = Path::new("/state");
        assert_eq!(
            path(state, "abc-12"),
            Some(PathBuf::from("/state/screens/abc-12"))
        );
        for bad in ["", "../tabs.json", "a/b", ".", "x.tmp"] {
            assert_eq!(path(state, bad), None, "{bad}");
        }
    }

    #[test]
    fn save_load_remove_and_prune() {
        let tmp = tempfile::tempdir().unwrap();
        let state = tmp.path();
        let file = capture(&screen(20, 3, "hello"));
        save(state, "aa", &file).unwrap();
        save(state, "bb", &file).unwrap();
        fs::write(state.join(DIR).join("cc.tmp"), "half").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let meta = fs::metadata(state.join(DIR).join("aa")).unwrap();
            assert_eq!(meta.permissions().mode() & 0o777, 0o600);
        }
        assert_eq!(load(state, "aa").unwrap().last_lines(1), ["hello"]);
        assert_eq!(prune(state, ["aa"]), 2);
        assert!(load(state, "bb").is_none());
        remove(state, "aa");
        assert!(load(state, "aa").is_none());
        assert!(save(state, "../x", &file).is_err());
    }
}
