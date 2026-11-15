use alacritty_terminal::index::Side;
use gpui_kit::{
    Bounds, Font, FontFallbacks, FontFeatures, FontStyle, FontWeight, Pixels, Point, Size, Window,
    font, point, size,
};
use std::sync::OnceLock;

use kennel::term::{GRID_MIN_COLS, GRID_MIN_ROWS};

use crate::platform::fonts;
use crate::ui::style::px;

// Space between the pane's edge and the grid: the same 12 px the header and
// the sidebar inset their text by, so the prompt lines up under the name.
pub const PAD_X: f32 = 12.;
pub const PAD_Y: f32 = 8.;

static FAMILY: OnceLock<&'static str> = OnceLock::new();

// The grid's font family, picked once at start from the system's list.
pub fn pick_family(installed: impl FnOnce() -> Vec<String>) {
    let _ = FAMILY.set(first_installed(fonts::MONO, installed));
}

pub fn family() -> &'static str {
    FAMILY.get().copied().unwrap_or(fonts::MONO[0])
}

// The first of `choices` that is installed, else the last, which the system
// always has. GPUI would draw a family that is missing in a sans, so the
// grid would come apart. One choice is taken as it is, without asking.
fn first_installed(
    choices: &[&'static str],
    installed: impl FnOnce() -> Vec<String>,
) -> &'static str {
    let [rest @ .., last] = choices else {
        return "";
    };
    if rest.is_empty() {
        return last;
    }
    let installed = installed();
    rest.iter()
        .copied()
        .find(|family| installed.iter().any(|name| name == family))
        .unwrap_or(last)
}

// Regular, bold, italic and bold italic, built once. Ligatures stay off
// because the grid needs exactly one glyph per cell.
#[derive(Clone)]
pub struct TermFont {
    text: [Font; 4],
    // The same with the color emoji first, for wide chars and emoji
    // sequences; Symbola and the like have black and white emoji of their
    // own. Text-style symbols like ⏺ stay on the text chain.
    emoji: [Font; 4],
    pub size: Pixels,
}

impl TermFont {
    pub fn new(size: Pixels) -> TermFont {
        let family = family();
        let text_chain: Vec<String> = fonts::SYMBOLS.iter().map(|f| f.to_string()).collect();
        let mut emoji_chain = vec![fonts::EMOJI_FAMILY.to_string()];
        emoji_chain.extend(text_chain.iter().cloned());
        let variants = |chain: Vec<String>| {
            let fallbacks = FontFallbacks::from_fonts(chain);
            [
                (FontWeight::NORMAL, FontStyle::Normal),
                (FontWeight::BOLD, FontStyle::Normal),
                (FontWeight::NORMAL, FontStyle::Italic),
                (FontWeight::BOLD, FontStyle::Italic),
            ]
            .map(|(weight, style)| Font {
                features: FontFeatures::disable_ligatures(),
                fallbacks: Some(fallbacks.clone()),
                weight,
                style,
                ..font(family)
            })
        };
        TermFont {
            text: variants(text_chain),
            emoji: variants(emoji_chain),
            size,
        }
    }

    pub fn get(&self, variant: usize) -> &Font {
        &self.text[variant]
    }

    pub fn emoji(&self, variant: usize) -> &Font {
        &self.emoji[variant]
    }

    pub fn variant(bold: bool, italic: bool) -> usize {
        usize::from(bold) | usize::from(italic) << 1
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Metrics {
    pub cell_w: Pixels,
    pub line_h: Pixels,
    // Where the primary font's baseline sits below the top of a row.
    pub baseline: Pixels,
}

impl Metrics {
    pub fn measure(window: &Window, font: &TermFont) -> Metrics {
        let text = window.text_system();
        let id = text.resolve_font(font.get(0));
        let ascent = text.ascent(id, font.size);
        // The font reports descent as a negative offset from the baseline.
        let descent = -text.descent(id, font.size);
        let advance = text
            .advance(id, font.size, 'm')
            .map_or(font.size * 0.6, |advance| advance.width);
        let scale = window.scale_factor();
        // Whole device pixels, as native terminals lay out their cells: a
        // fractional width at 125% or 150% would start columns on uneven
        // pixels and leave seams between box drawing glyphs. Shaping forces
        // each glyph to this width (element.rs shape), so glyphs follow.
        let cell_w = on_pixels(advance, scale);
        // The font's own height, so box drawing glyphs meet from row to row.
        let line_h = ((ascent + descent) * scale).round() / scale;
        Metrics {
            cell_w,
            line_h,
            baseline: (line_h - ascent - descent) / 2. + ascent,
        }
    }

    pub fn grid(&self, size: Size<Pixels>) -> (u16, u16) {
        let fit = |space: Pixels, cell: Pixels, min: u16| {
            let n = (space / cell).floor().max(0.) as u16;
            n.max(min)
        };
        (
            fit(size.width - px(PAD_X * 2.), self.cell_w, GRID_MIN_COLS),
            fit(size.height - px(PAD_Y * 2.), self.line_h, GRID_MIN_ROWS),
        )
    }
}

// A length rounded to a whole number of device pixels, at least one, back in
// logical pixels. The one pixel is the screen's, never scaled.
fn on_pixels(length: Pixels, scale: f32) -> Pixels {
    (length * scale).round().max(gpui_kit::px(1.)) / scale
}

// Where the grid was last painted, for turning pointer positions into cells
// and placing the IME popup.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Geometry {
    pub origin: Point<Pixels>,
    pub metrics: Metrics,
    pub cols: u16,
    pub rows: u16,
}

impl Geometry {
    // The cell under a position, clamped to the grid, and which half of it.
    pub fn cell(&self, at: Point<Pixels>) -> (u16, u16, Side) {
        let x = (at.x - self.origin.x) / self.metrics.cell_w;
        let y = (at.y - self.origin.y) / self.metrics.line_h;
        let col = x.floor().clamp(0., f32::from(self.cols - 1));
        let row = y.floor().clamp(0., f32::from(self.rows - 1));
        let side = if x - col > 0.5 {
            Side::Right
        } else {
            Side::Left
        };
        (col as u16, row as u16, side)
    }

    // 1 above the grid, -1 below it, 0 inside: the way a drag scrolls.
    pub fn outside(&self, at: Point<Pixels>) -> i32 {
        let bottom = self.origin.y + self.metrics.line_h * f32::from(self.rows);
        if at.y < self.origin.y {
            1
        } else if at.y >= bottom {
            -1
        } else {
            0
        }
    }

    pub fn cell_bounds(&self, col: u16, row: u16, cells: u16) -> Bounds<Pixels> {
        let m = self.metrics;
        Bounds {
            origin: point(
                self.origin.x + m.cell_w * f32::from(col),
                self.origin.y + m.line_h * f32::from(row),
            ),
            size: size(m.cell_w * f32::from(cells), m.line_h),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn geometry() -> Geometry {
        Geometry {
            origin: point(px(10.), px(6.)),
            metrics: Metrics {
                cell_w: px(8.4),
                line_h: px(18.),
                baseline: px(14.),
            },
            cols: 80,
            rows: 24,
        }
    }

    #[test]
    fn the_grid_takes_the_first_font_installed() {
        let windows = &["JetBrains Mono", "Cascadia Mono", "Consolas"];
        let have = |names: &[&str]| {
            let names: Vec<String> = names.iter().map(|n| n.to_string()).collect();
            move || names
        };
        assert_eq!(
            first_installed(windows, have(&["Arial", "Cascadia Mono", "Consolas"])),
            "Cascadia Mono"
        );
        assert_eq!(
            first_installed(windows, have(&["JetBrains Mono", "Consolas"])),
            "JetBrains Mono"
        );
        // Nothing found: the one every system of that kind has.
        assert_eq!(first_installed(windows, have(&[])), "Consolas");
        // Linux names one and never asks what is installed.
        assert_eq!(
            first_installed(&["JetBrains Mono"], || panic!("asked")),
            "JetBrains Mono"
        );
    }

    #[test]
    fn cells_are_a_whole_number_of_screen_pixels_wide() {
        let device = |cell: Pixels, scale: f32| f32::from(cell) * scale;
        // A 7.8 px advance at 125% is 9.75 screen pixels; the cell takes 10.
        for scale in [1., 1.25, 1.5, 2.] {
            let cell = on_pixels(gpui_kit::px(7.8), scale);
            let wide = device(cell, scale);
            assert!((wide - wide.round()).abs() < 1e-4, "{scale}: {wide}");
            assert!((f32::from(cell) - 7.8).abs() <= 0.5 / scale + 1e-4);
        }
        assert_eq!(on_pixels(gpui_kit::px(7.8), 1.25), gpui_kit::px(8.));
        assert_eq!(on_pixels(gpui_kit::px(0.1), 1.), gpui_kit::px(1.));
    }

    #[test]
    fn grid_fits_whole_cells_inside_the_padding() {
        let m = geometry().metrics;
        assert_eq!(
            m.grid(size(
                px(PAD_X * 2.) + px(8.4) * 80.5,
                px(PAD_Y * 2.) + px(18.) * 24.9
            )),
            (80, 24)
        );
        assert_eq!(m.grid(size(px(0.), px(0.))), (GRID_MIN_COLS, GRID_MIN_ROWS));
    }

    #[test]
    fn positions_map_to_cells_with_float_maths() {
        let g = geometry();
        // Column 9 starts at 10 + 9 * 8.4 = 85.6; an integer cell width
        // would put this point in column 10.
        assert_eq!(g.cell(point(px(86.), px(7.))), (9, 0, Side::Left));
        assert_eq!(g.cell(point(px(90.5), px(25.))), (9, 1, Side::Right));
        assert_eq!(g.cell(point(px(-50.), px(-50.))), (0, 0, Side::Left));
        assert_eq!(g.cell(point(px(5000.), px(5000.))).0, 79);
        assert_eq!(g.cell(point(px(5000.), px(5000.))).1, 23);
    }

    #[test]
    fn drags_outside_the_grid_scroll() {
        let g = geometry();
        assert_eq!(g.outside(point(px(20.), px(2.))), 1);
        assert_eq!(g.outside(point(px(20.), px(100.))), 0);
        assert_eq!(g.outside(point(px(20.), px(6.) + px(18.) * 24.)), -1);
    }
}
