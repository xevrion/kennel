use alacritty_terminal::term::color::{COUNT, Colors};
use alacritty_terminal::vte::ansi::{Color, NamedColor, Rgb};
use gpui_kit::{Hsla, rgb};

use crate::ui::theme::TerminalColors;

// SGR 2 text, and the dim named colors, draw at this opacity over their
// background, which reads like alacritty's two-thirds brightness.
pub const DIM_ALPHA: f32 = 0.66;

// Every color a cell can name, by alacritty's index: the 16 ANSI colors, the
// 6x6x6 cube, the gray ramp, then the named foreground, background, cursor
// and dim colors.
pub struct Palette {
    colors: Vec<Hsla>,
    pub cursor_text: Hsla,
    pub selection_bg: Hsla,
    pub selection_fg: Hsla,
    // The find bar's current match, solid, and its text.
    pub find_current: Hsla,
    pub find_current_fg: Hsla,
}

impl Palette {
    pub fn new(theme: &TerminalColors) -> Palette {
        let mut colors = Vec::with_capacity(COUNT);
        colors.extend(theme.ansi);
        colors.extend((16..=255).map(|i| hsla(indexed(i))));
        colors.extend([theme.foreground, theme.background, theme.cursor]);
        colors.extend(theme.ansi[..8].iter().map(|c| c.opacity(DIM_ALPHA)));
        colors.extend([theme.foreground, theme.foreground.opacity(DIM_ALPHA)]);
        debug_assert_eq!(colors.len(), COUNT);
        Palette {
            colors,
            cursor_text: theme.cursor_text,
            selection_bg: theme.selection_bg,
            selection_fg: theme.selection_fg,
            find_current: theme.find_current,
            find_current_fg: theme.find_current_fg,
        }
    }

    pub fn foreground(&self) -> Hsla {
        self.colors[NamedColor::Foreground as usize]
    }

    pub fn background(&self) -> Hsla {
        self.colors[NamedColor::Background as usize]
    }

    pub fn cursor(&self) -> Hsla {
        self.colors[NamedColor::Cursor as usize]
    }

    // Programs can override any entry with OSC 4, 10, 11 or 12; those win.
    pub fn resolve(&self, color: Color, overrides: &Colors) -> Hsla {
        match color {
            Color::Spec(c) => hsla(c),
            Color::Named(name) => self.lookup(name as usize, overrides),
            Color::Indexed(i) => self.lookup(usize::from(i), overrides),
        }
    }

    fn lookup(&self, index: usize, overrides: &Colors) -> Hsla {
        overrides[index].map_or(self.colors[index], hsla)
    }
}

fn hsla(c: Rgb) -> Hsla {
    rgb(u32::from_be_bytes([0, c.r, c.g, c.b])).into()
}

// xterm's 256-color table beyond the first 16.
fn indexed(i: u8) -> Rgb {
    if i >= 232 {
        let v = 8 + 10 * (i - 232);
        return Rgb { r: v, g: v, b: v };
    }
    let i = i - 16;
    let level = |v: u8| if v == 0 { 0 } else { 40 * v + 55 };
    Rgb {
        r: level(i / 36),
        g: level(i / 6 % 6),
        b: level(i % 6),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::theme;

    fn c(r: u8, g: u8, b: u8) -> Rgb {
        Rgb { r, g, b }
    }

    #[test]
    fn xterm_cube_and_ramp() {
        assert_eq!(indexed(16), c(0, 0, 0));
        assert_eq!(indexed(196), c(255, 0, 0));
        assert_eq!(indexed(110), c(135, 175, 215));
        assert_eq!(indexed(231), c(255, 255, 255));
        assert_eq!(indexed(232), c(8, 8, 8));
        assert_eq!(indexed(255), c(238, 238, 238));
    }

    #[test]
    fn overrides_win_over_the_theme() {
        let tokens = theme::dark();
        let palette = Palette::new(&tokens.terminal);
        let mut overrides = Colors::default();
        let red = Color::Named(NamedColor::Red);
        assert_eq!(palette.resolve(red, &overrides), tokens.terminal.ansi[1]);
        let bg = Color::Named(NamedColor::Background);
        assert_eq!(palette.resolve(bg, &overrides), tokens.terminal.background);
        overrides[NamedColor::Background] = Some(c(255, 0, 0));
        assert_eq!(palette.resolve(bg, &overrides), hsla(c(255, 0, 0)));
        let spec = Color::Spec(c(1, 2, 3));
        assert_eq!(palette.resolve(spec, &overrides), hsla(c(1, 2, 3)));
    }
}
