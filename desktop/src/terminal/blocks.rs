// Block elements (U+2580..U+259F) are drawn as rectangles instead of glyphs,
// so they fill the cell edge to edge and tile without gaps whatever the
// line height. Claude's logo is made of them.
//
// So are the scan lines and corners of U+23BA..U+23BF. Claude hangs ⎿ under
// every tool call, and a font that has it at all draws it as a small "L"
// sitting on the baseline; drawn as a stroke from the top of the cell it
// joins the line above like a branch.

use gpui_kit::{Bounds, Pixels, point};

// A part of the cell as fractions of its width and height: x0, y0, x1, y1.
pub type Part = [f32; 4];

#[derive(Debug, PartialEq)]
pub struct Block {
    pub parts: Vec<Part>,
    // Shades are a full cell at partial opacity.
    pub alpha: f32,
    pub strokes: Vec<Stroke>,
}

// A light line through the cell, as fractions of it: across at a height
// from one x to another, or down at an x from one y to another. Its width
// is a stroke's, not a fraction, so it stays thin in a tall cell.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Stroke {
    Across { y: f32, from: f32, to: f32 },
    Down { x: f32, from: f32, to: f32 },
}

// A light stroke's width as a part of the cell's: about the text's own
// stems, as the font's box drawing lines are, so ⎿ sits as heavy as the
// └ and │ around it.
const STROKE: f32 = 0.1875;

const UPPER_LEFT: Part = [0., 0., 0.5, 0.5];
const UPPER_RIGHT: Part = [0.5, 0., 1., 0.5];
const LOWER_LEFT: Part = [0., 0.5, 0.5, 1.];
const LOWER_RIGHT: Part = [0.5, 0.5, 1., 1.];

const CORNER_ACROSS: Stroke = Stroke::Across {
    y: 0.5,
    from: 0.5,
    to: 1.,
};

pub fn is_block(c: char) -> bool {
    ('\u{2580}'..='\u{259f}').contains(&c) || ('\u{23ba}'..='\u{23bf}').contains(&c)
}

pub fn block(c: char) -> Option<Block> {
    let solid = |parts: &[Part]| {
        Some(Block {
            parts: parts.to_vec(),
            alpha: 1.,
            strokes: Vec::new(),
        })
    };
    let lines = |strokes: &[Stroke]| {
        Some(Block {
            parts: Vec::new(),
            alpha: 1.,
            strokes: strokes.to_vec(),
        })
    };
    let across = |y| Stroke::Across {
        y,
        from: 0.,
        to: 1.,
    };
    let n = c as u32;
    match c {
        '\u{2580}' => solid(&[[0., 0., 1., 0.5]]),
        // Lower one eighth up to the full block.
        '\u{2581}'..='\u{2588}' => solid(&[[0., 1. - (n - 0x2580) as f32 / 8., 1., 1.]]),
        // Left seven eighths down to one eighth.
        '\u{2589}'..='\u{258f}' => solid(&[[0., 0., (0x2590 - n) as f32 / 8., 1.]]),
        '\u{2590}' => solid(&[[0.5, 0., 1., 1.]]),
        '\u{2591}'..='\u{2593}' => Some(Block {
            parts: vec![[0., 0., 1., 1.]],
            alpha: (n - 0x2590) as f32 / 4.,
            strokes: Vec::new(),
        }),
        '\u{2594}' => solid(&[[0., 0., 1., 0.125]]),
        '\u{2595}' => solid(&[[0.875, 0., 1., 1.]]),
        '\u{2596}' => solid(&[LOWER_LEFT]),
        '\u{2597}' => solid(&[LOWER_RIGHT]),
        '\u{2598}' => solid(&[UPPER_LEFT]),
        '\u{2599}' => solid(&[UPPER_LEFT, LOWER_LEFT, LOWER_RIGHT]),
        '\u{259a}' => solid(&[UPPER_LEFT, LOWER_RIGHT]),
        '\u{259b}' => solid(&[UPPER_LEFT, UPPER_RIGHT, LOWER_LEFT]),
        '\u{259c}' => solid(&[UPPER_LEFT, UPPER_RIGHT, LOWER_RIGHT]),
        '\u{259d}' => solid(&[UPPER_RIGHT]),
        '\u{259e}' => solid(&[UPPER_RIGHT, LOWER_LEFT]),
        '\u{259f}' => solid(&[UPPER_RIGHT, LOWER_LEFT, LOWER_RIGHT]),
        // Horizontal scan lines 1, 3, 7 and 9 of nine, top to bottom; line
        // 5 is the box drawing ─.
        '\u{23ba}' => lines(&[across(0.)]),
        '\u{23bb}' => lines(&[across(0.25)]),
        '\u{23bc}' => lines(&[across(0.75)]),
        '\u{23bd}' => lines(&[across(1.)]),
        // ⎾ and ⎿: a corner at the cell's middle, running down or up to the
        // edge and across to the right, as ┌ and └ do.
        '\u{23be}' => lines(&[
            CORNER_ACROSS,
            Stroke::Down {
                x: 0.5,
                from: 0.5,
                to: 1.,
            },
        ]),
        '\u{23bf}' => lines(&[
            CORNER_ACROSS,
            Stroke::Down {
                x: 0.5,
                from: 0.,
                to: 0.5,
            },
        ]),
        _ => None,
    }
}

// Where a stroke is drawn in `cell`, on whole device pixels at `scale` so
// it never blurs across two. Its band is centred on its line and kept
// inside the cell; an end inside the cell runs on to the far side of the
// band it meets there, so a corner closes square.
pub fn stroke_bounds(stroke: Stroke, cell: Bounds<Pixels>, scale: f32) -> Bounds<Pixels> {
    let snap = |v: f32| (v * scale).round() / scale;
    let (left, top) = (f32::from(cell.origin.x), f32::from(cell.origin.y));
    let (w, h) = (f32::from(cell.size.width), f32::from(cell.size.height));
    let width = snap(w * STROKE).max(1. / scale);
    // The band of a line `at` a fraction of `len` from `start`.
    let band = |start: f32, len: f32, at: f32| {
        let from = snap(start + len * at - width / 2.).clamp(start, start + len - width);
        (from, from + width)
    };
    // How far a stroke along `len` from `start` runs, from one fraction to
    // the other.
    let run = |start: f32, len: f32, from: f32, to: f32| {
        let a = if from <= 0. {
            start
        } else {
            band(start, len, from).0
        };
        let b = if to >= 1. {
            start + len
        } else {
            band(start, len, to).1
        };
        (a, b)
    };
    let ((x0, x1), (y0, y1)) = match stroke {
        Stroke::Across { y, from, to } => (run(left, w, from, to), band(top, h, y)),
        Stroke::Down { x, from, to } => (band(left, w, x), run(top, h, from, to)),
    };
    // In the window's own pixels, as the cell is: it was scaled already.
    Bounds::from_corners(
        point(Pixels::from(x0), Pixels::from(y0)),
        point(Pixels::from(x1), Pixels::from(y1)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_block_element_has_a_shape() {
        for c in '\u{2580}'..='\u{259f}' {
            let b = block(c).unwrap_or_else(|| panic!("{c:?}"));
            assert!(!b.parts.is_empty() && b.strokes.is_empty() && b.alpha > 0.);
            for [x0, y0, x1, y1] in b.parts {
                assert!((0. ..=1.).contains(&x0) && x0 < x1 && x1 <= 1., "{c}");
                assert!((0. ..=1.).contains(&y0) && y0 < y1 && y1 <= 1., "{c}");
            }
        }
        assert_eq!(block('\u{257f}'), None);
        assert_eq!(block('\u{25a0}'), None);
        // Box drawing stays with the font.
        assert!(!is_block('─') && !is_block('└'));
    }

    fn cell(x: f32, y: f32, w: f32, h: f32) -> Bounds<Pixels> {
        Bounds::new(
            point(Pixels::from(x), Pixels::from(y)),
            gpui_kit::size(Pixels::from(w), Pixels::from(h)),
        )
    }

    // A glyph's strokes as x0, y0, x1, y1 in px, in an 8 by 17 cell at
    // (100, 34), as a 13 px font lays one out at 1x.
    fn drawn(c: char) -> Vec<[f32; 4]> {
        drawn_in(c, cell(100., 34., 8., 17.), 1.)
    }

    fn drawn_in(c: char, cell: Bounds<Pixels>, scale: f32) -> Vec<[f32; 4]> {
        let b = block(c).unwrap_or_else(|| panic!("{c:?}"));
        assert!(b.parts.is_empty() && b.alpha == 1.);
        (b.strokes.into_iter())
            .map(|s| {
                let r = stroke_bounds(s, cell, scale);
                [r.origin.x, r.origin.y, r.right(), r.bottom()].map(f32::from)
            })
            .collect()
    }

    #[test]
    fn scan_lines_cross_the_cell_at_their_height() {
        assert!(is_block('⎺') && is_block('⎽'));
        // Two pixels thick at 1x, the top and bottom ones kept inside.
        assert_eq!(drawn('⎺'), [[100., 34., 108., 36.]]);
        assert_eq!(drawn('⎻'), [[100., 37., 108., 39.]]);
        assert_eq!(drawn('⎼'), [[100., 46., 108., 48.]]);
        assert_eq!(drawn('⎽'), [[100., 49., 108., 51.]]);
    }

    #[test]
    fn claudes_corner_hangs_from_the_top_of_the_cell() {
        assert!(is_block('⎿'));
        // Down from the top edge to the middle, then across to the right
        // edge, the two meeting square.
        assert_eq!(drawn('⎿'), [[103., 42., 108., 44.], [103., 34., 105., 44.]]);
        // ⎾ is the same corner turned down to the bottom edge.
        assert_eq!(drawn('⎾'), [[103., 42., 108., 44.], [103., 42., 105., 51.]]);
    }

    #[test]
    fn strokes_land_on_whole_device_pixels() {
        // Cells on whole device pixels at each scale, as metrics.rs lays
        // them out: 8 by 16 at 1.25 and 1.5, 8.5 by 17.5 at 2. The pane
        // snaps the grid's origin to a device pixel, which at 1.25 is a
        // fraction of a window pixel, as 12.8 by 6.4 is.
        for (scale, x, y, w, h) in [
            (1., 100., 32., 8., 17.),
            (1.25, 100., 32., 8., 16.),
            (1.25, 12.8, 6.4, 8., 16.),
            (1.5, 100., 32., 8., 16.),
            (2., 100., 32., 8.5, 17.5),
        ] {
            let area = cell(x, y, w, h);
            for c in '\u{23ba}'..='\u{23bf}' {
                for edges in drawn_in(c, area, scale) {
                    for v in edges {
                        assert!(
                            ((v * scale).round() - v * scale).abs() < 1e-3,
                            "{c} {scale} {v}"
                        );
                    }
                    let [x0, y0, x1, y1] = edges;
                    let near = 1e-3;
                    assert!(
                        x0 >= x - near
                            && x1 <= x + w + near
                            && y0 >= y - near
                            && y1 <= y + h + near,
                        "{c} {scale}"
                    );
                    assert!(x0 < x1 && y0 < y1, "{c} {scale}");
                }
            }
        }
        // Three device pixels on a Retina screen, as the text's stems are.
        let [_, y0, _, y1] = drawn_in('⎼', cell(100., 32., 8.5, 17.5), 2.)[0];
        assert_eq!(y1 - y0, 1.5);
    }

    #[test]
    fn eighths_and_shades() {
        assert_eq!(block('▁').unwrap().parts, [[0., 0.875, 1., 1.]]);
        assert_eq!(block('█').unwrap().parts, [[0., 0., 1., 1.]]);
        assert_eq!(block('▉').unwrap().parts, [[0., 0., 0.875, 1.]]);
        assert_eq!(block('▏').unwrap().parts, [[0., 0., 0.125, 1.]]);
        assert_eq!(block('▒').unwrap().alpha, 0.5);
        assert_eq!(block('▛').unwrap().parts.len(), 3);
    }
}
