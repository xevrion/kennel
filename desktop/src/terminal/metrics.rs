use alacritty_terminal::index::Side;
use alacritty_terminal::vte::ansi::CursorShape;
use gpui_kit::SharedString;
use gpui_kit::{
    Bounds, Font, FontFallbacks, FontFeatures, FontStyle, FontWeight, Pixels, Point, Size, Window,
    font, point, size,
};
use std::sync::{OnceLock, PoisonError, RwLock};

use kennel::spaces::Rect;
use kennel::term::{GRID_MIN_COLS, GRID_MIN_ROWS};

use super::GridSize;

use crate::platform::fonts;
use crate::prefs::{CursorChoice, Prefs};
use crate::ui::style::px;

// Space between the pane's edge and the grid: the same 12 px the header and
// the sidebar inset their text by, so the prompt lines up under the name.
pub const PAD_X: f32 = 12.;
pub const PAD_Y: f32 = 8.;

// How every terminal looks and keeps its lines, from the settings: one for
// all of them, so their grids stay the same. The family is set apart
// (set_family), since the still screens of sleeping tabs draw in it too.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub size: Pixels,
    pub line_height: f32,
    pub cursor: CursorShape,
    pub blink: bool,
    pub scrollback: usize,
}

impl Look {
    // `size` is the font size with the interface size already in it.
    pub fn of(prefs: &Prefs, size: Pixels) -> Look {
        Look {
            size,
            line_height: prefs.line_height(),
            cursor: match prefs.cursor {
                CursorChoice::Block => CursorShape::Block,
                CursorChoice::Bar => CursorShape::Beam,
                CursorChoice::Underline => CursorShape::Underline,
            },
            blink: prefs.cursor_blink,
            scrollback: prefs.scrollback(),
        }
    }
}

// Every family installed, listed once at start (assets::load_fonts), and
// the one the grid draws in now, which the settings can change.
static INSTALLED: OnceLock<Vec<String>> = OnceLock::new();
static FAMILY: RwLock<Option<SharedString>> = RwLock::new(None);

// The grid's font family at start: `wanted` (desktop.json's font_family)
// where it is installed, else kennel's own pick.
pub fn pick_family(wanted: &str, installed: impl FnOnce() -> Vec<String>) {
    let installed = INSTALLED.get_or_init(installed);
    set(pick(wanted, fonts::MONO, installed));
}

// A family chosen in the settings, or "" for kennel's own pick. True when
// the grid's family changed, so the terminals need their fonts again.
pub fn set_family(wanted: &str) -> bool {
    let installed = INSTALLED.get().map_or(&[][..], Vec::as_slice);
    let picked = pick(wanted, fonts::MONO, installed);
    if family() == picked.as_str() {
        return false;
    }
    set(picked);
    true
}

fn set(family: String) {
    *FAMILY.write().unwrap_or_else(PoisonError::into_inner) = Some(family.into());
}

pub fn family() -> SharedString {
    FAMILY
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
        .unwrap_or(SharedString::new_static(fonts::MONO[0]))
}

// What kennel picks with no family of yours: the first of the system's
// list that is installed.
pub fn own_family() -> String {
    let installed = INSTALLED.get().map_or(&[][..], Vec::as_slice);
    pick("", fonts::MONO, installed)
}

// The installed families the settings offer, in name order: those whose
// names say they are monospace, the system's own list, and `chosen`, the
// one in desktop.json, which may have been written in by hand.
// The settings ask on every redraw, so the list is worked out once.
pub fn monospace_families(chosen: &str) -> Vec<String> {
    static OFFERED: OnceLock<Vec<String>> = OnceLock::new();
    #[cfg(test)]
    if let Some(offered) = TEST_OFFERED.with_borrow(Clone::clone) {
        return offered;
    }
    let Some(installed) = INSTALLED.get() else {
        return Vec::new();
    };
    let offered = OFFERED.get_or_init(|| monospace(installed, fonts::MONO));
    with_chosen(offered, chosen, installed)
}

// What the settings offer in this test's thread instead of the installed
// families, since a headless window has none and the list's keys need
// more than Default to step through.
#[cfg(test)]
thread_local! {
    static TEST_OFFERED: std::cell::RefCell<Option<Vec<String>>> =
        const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
pub fn offer_for_test(families: &[&str]) {
    let families = families.iter().map(|f| f.to_string()).collect();
    TEST_OFFERED.with_borrow_mut(|offered| *offered = Some(families));
}

// `offered` with `chosen` in its place by name, where it is installed.
fn with_chosen(offered: &[String], chosen: &str, installed: &[String]) -> Vec<String> {
    let mut families = offered.to_vec();
    let chosen = chosen.trim();
    if !chosen.is_empty()
        && installed.iter().any(|name| name == chosen)
        && !families.iter().any(|name| name == chosen)
    {
        let at = families.partition_point(|name| name.to_lowercase() < chosen.to_lowercase());
        families.insert(at, chosen.to_string());
    }
    families
}

// Whole words in a family's name that mark it as monospace, and "Nerd
// Font". GPUI doesn't say which fonts are, and measuring each would load
// every font on the system. Whole words, so a Times clone named Termes or
// a barcode font doesn't pass for one.
const MONO_WORDS: [&str; 15] = [
    "mono",
    "monospace",
    "code",
    "consolas",
    "console",
    "courier",
    "menlo",
    "monaco",
    "fixed",
    "fixedsys",
    "hack",
    "iosevka",
    "inconsolata",
    "terminus",
    "term",
];

// Parts of a name that make a family not monospace even with one of those
// words: the proportional builds of monospace families, emoji and symbol
// fonts, and names that only look close to one.
const NOT_MONO: [&str; 8] = [
    "propo", "aile", "etoile", "barcode", "termes", "encode", "emoji", "symbol",
];

fn looks_monospace(name: &str) -> bool {
    let name = name.to_lowercase();
    if NOT_MONO.iter().any(|part| name.contains(part)) {
        return false;
    }
    let words: Vec<&str> = name
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect();
    words.iter().any(|word| MONO_WORDS.contains(word))
        || words.windows(2).any(|pair| pair == ["nerd", "font"])
}

fn monospace(installed: &[String], own: &[&str]) -> Vec<String> {
    let mut found: Vec<String> = installed
        .iter()
        .filter(|name| looks_monospace(name) || own.contains(&name.as_str()))
        .cloned()
        .collect();
    found.sort_by_key(|name| name.to_lowercase());
    found.dedup();
    found
}

// `wanted` where it is installed; else the first of `own` that is; else
// the first installed family whose name says it is monospace; else the
// last of `own`, which that system nearly always has. GPUI would draw a
// family that is missing in a sans, so the grid would come apart.
fn pick(wanted: &str, own: &[&str], installed: &[String]) -> String {
    let has = |family: &str| installed.iter().any(|name| name == family);
    let wanted = wanted.trim();
    if !wanted.is_empty() && has(wanted) {
        return wanted.to_string();
    }
    if let Some(family) = own.iter().find(|family| has(family)) {
        return family.to_string();
    }
    if let Some(family) = monospace(installed, &[]).into_iter().next() {
        return family;
    }
    own.last()
        .map_or_else(String::new, |family| family.to_string())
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
    // Rows as a multiple of the font's own height.
    pub line_height: f32,
    pub family: SharedString,
}

impl TermFont {
    pub fn new(size: Pixels, line_height: f32) -> TermFont {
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
                ..font(family.clone())
            })
        };
        TermFont {
            text: variants(text_chain),
            emoji: variants(emoji_chain),
            size,
            line_height,
            family,
        }
    }

    // Whether it was built from `look` and the family the grid has now.
    pub fn matches(&self, look: &Look) -> bool {
        self.size == look.size && self.line_height == look.line_height && self.family == family()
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
        // The font's own height, so box drawing glyphs meet from row to row,
        // unless you asked for more room between rows. The baseline below
        // keeps the text in the middle of the taller row.
        let line_h = ((ascent + descent) * font.line_height * scale).round() / scale;
        Metrics {
            cell_w,
            line_h,
            baseline: (line_h - ascent - descent) / 2. + ascent,
        }
    }

    // The grid a terminal of `size` lays out, with its cells in device
    // pixels for programs that ask for them (they draw images in those).
    // What a terminal takes on each draw (TerminalView::prepare), and what
    // a tab that has not drawn yet starts at (Room::grid), so the two agree.
    pub fn size(&self, size: Size<Pixels>, scale: f32) -> GridSize {
        let (cols, rows) = self.grid(size);
        let device = |v: Pixels| (f32::from(v) * scale).round() as u16;
        GridSize {
            cols,
            rows,
            cell_width: device(self.cell_w),
            cell_height: device(self.line_h),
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

// The pane area as the window last laid it out, and the cells the
// terminals' font has at its scale: a tab that has not drawn yet works out
// from these the grid its pane will measure, and its program starts at
// that size rather than one it is told about only after its first screen.
// zsh marks a last line without an end (PROMPT_SP) with a "%" and a row of
// spaces as wide as it was told, which wraps in a narrower grid and leaves
// the "%" above the prompt.
#[derive(Clone, Debug, PartialEq)]
pub struct Room {
    // In design pixels, as kennel::spaces lays panes out in it.
    pub area: Rect,
    // A pane's header above its terminal, and the smallest pane the area
    // draws (spaces::fitted), in design pixels.
    pub header: f32,
    pub min: (f32, f32),
    look: Look,
    family: SharedString,
    scale: f32,
    metrics: Metrics,
}

impl Room {
    // The font is measured again only when the settings or the screen's
    // scale changed since `last`.
    pub fn at(
        last: Option<Room>,
        area: Rect,
        header: f32,
        min: (f32, f32),
        look: Look,
        window: &Window,
    ) -> Room {
        let scale = window.scale_factor();
        let family = family();
        let metrics = match last {
            Some(last) if last.look == look && last.family == family && last.scale == scale => {
                last.metrics
            }
            _ => Metrics::measure(window, &TermFont::new(look.size, look.line_height)),
        };
        Room {
            area,
            header,
            min,
            look,
            family,
            scale,
            metrics,
        }
    }

    // A room with cells `cell_w` by `line_h` wide and high, for tests that
    // have no window to measure a font in.
    #[cfg(test)]
    pub fn sized(area: Rect, header: f32, min: (f32, f32), cells: (f32, f32), scale: f32) -> Room {
        let (cell_w, line_h) = (gpui_kit::px(cells.0), gpui_kit::px(cells.1));
        Room {
            area,
            header,
            min,
            look: Look {
                size: gpui_kit::px(13.),
                line_height: 1.,
                cursor: CursorShape::Block,
                blink: false,
                scrollback: 0,
            },
            family: SharedString::new_static(""),
            scale,
            metrics: Metrics {
                cell_w,
                line_h,
                baseline: line_h,
            },
        }
    }

    // The grid of the terminal in the pane at `pane`, below its header.
    pub fn grid(&self, pane: Rect) -> GridSize {
        let body = size(px(pane.w), px(pane.h - self.header));
        self.metrics.size(body, self.scale)
    }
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

    fn have(names: &[&str]) -> Vec<String> {
        names.iter().map(|n| n.to_string()).collect()
    }

    #[test]
    fn the_grid_takes_the_first_font_installed() {
        let windows = &["JetBrains Mono", "Cascadia Mono", "Consolas"];
        assert_eq!(
            pick("", windows, &have(&["Arial", "Cascadia Mono", "Consolas"])),
            "Cascadia Mono"
        );
        assert_eq!(
            pick("", windows, &have(&["JetBrains Mono", "Consolas"])),
            "JetBrains Mono"
        );
        // Nothing found: the one every system of that kind has.
        assert_eq!(pick("", windows, &[]), "Consolas");
    }

    #[test]
    fn a_family_you_chose_is_used_where_it_is_installed() {
        let own = &["JetBrains Mono", "Menlo"];
        let installed = have(&["Menlo", "Fira Code", "Helvetica"]);
        assert_eq!(pick("Fira Code", own, &installed), "Fira Code");
        assert_eq!(pick(" Fira Code ", own, &installed), "Fira Code");
        // Uninstalled since, or never there: kennel's own pick.
        assert_eq!(pick("Iosevka", own, &installed), "Menlo");
        assert_eq!(pick("", own, &installed), "Menlo");
    }

    // A Linux without any of the families kennel names still gets a
    // monospace grid, from whatever monospace family it has.
    #[test]
    fn with_none_of_its_own_the_grid_takes_any_monospace_family() {
        let linux = &["JetBrains Mono", "Adwaita Mono", "DejaVu Sans Mono"];
        let installed = have(&["Cantarell", "Noto Sans", "Source Code Pro", "Hack"]);
        assert_eq!(pick("", linux, &installed), "Hack");
        assert_eq!(pick("", linux, &have(&["Cantarell"])), "DejaVu Sans Mono");
        // DejaVu Sans Mono is on the list, so where it is installed it
        // comes before any family picked by its name.
        let installed = have(&["Hack", "Fira Code", "DejaVu Sans Mono", "Cantarell"]);
        assert_eq!(pick("", linux, &installed), "DejaVu Sans Mono");
        // A name that only looks monospace is never the grid's font.
        let installed = have(&["Encode Sans", "Libre Barcode 39", "TeX Gyre Termes"]);
        assert_eq!(pick("", linux, &installed), "DejaVu Sans Mono");
    }

    #[test]
    fn the_settings_offer_the_monospace_families_installed() {
        let installed = have(&[
            "Helvetica",
            "Menlo",
            "Fira Code",
            "Noto Sans Mono",
            "Noto Color Emoji",
            "Noto Sans Symbols 2",
            "Kennel Emoji",
            "Iosevka Term",
            "Courier New",
            "Funnel Sans",
            "Fira Code",
            // Not monospace, though parts of their names are.
            "TeX Gyre Termes",
            "Encode Sans",
            "Libre Barcode 39",
            "Monotype Corsiva",
            "Monoton",
            "Iosevka Aile",
            "Iosevka Etoile",
            "JetBrainsMono Nerd Font Propo",
            // Monospace by a whole word, or as a Nerd Font.
            "Hack Nerd Font",
            "Lucida Console",
            "xos4 Terminus",
        ]);
        assert_eq!(
            monospace(&installed, &["Menlo"]),
            [
                "Courier New",
                "Fira Code",
                "Hack Nerd Font",
                "Iosevka Term",
                "Lucida Console",
                "Menlo",
                "Noto Sans Mono",
                "xos4 Terminus"
            ]
        );
        // One written into desktop.json by hand is offered where it is
        // installed, in its place by name, and only once.
        let offered = monospace(&installed, &["Menlo"]);
        let with = with_chosen(&offered, " Funnel Sans ", &installed);
        assert_eq!(with[1..4], ["Fira Code", "Funnel Sans", "Hack Nerd Font"]);
        assert_eq!(with_chosen(&offered, "Menlo", &installed), offered);
        assert_eq!(with_chosen(&offered, "Gone Mono", &installed), offered);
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
