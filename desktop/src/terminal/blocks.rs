// Block elements (U+2580..U+259F) are drawn as rectangles instead of glyphs,
// so they fill the cell edge to edge and tile without gaps whatever the
// line height. Claude's logo is made of them.

// A part of the cell as fractions of its width and height: x0, y0, x1, y1.
pub type Part = [f32; 4];

#[derive(Debug, PartialEq)]
pub struct Block {
    pub parts: Vec<Part>,
    // Shades are a full cell at partial opacity.
    pub alpha: f32,
}

const UPPER_LEFT: Part = [0., 0., 0.5, 0.5];
const UPPER_RIGHT: Part = [0.5, 0., 1., 0.5];
const LOWER_LEFT: Part = [0., 0.5, 0.5, 1.];
const LOWER_RIGHT: Part = [0.5, 0.5, 1., 1.];

pub fn is_block(c: char) -> bool {
    ('\u{2580}'..='\u{259f}').contains(&c)
}

pub fn block(c: char) -> Option<Block> {
    let solid = |parts: &[Part]| {
        Some(Block {
            parts: parts.to_vec(),
            alpha: 1.,
        })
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
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_block_element_has_a_shape() {
        for c in '\u{2580}'..='\u{259f}' {
            let b = block(c).unwrap_or_else(|| panic!("{c:?}"));
            assert!(!b.parts.is_empty() && b.alpha > 0.);
            for [x0, y0, x1, y1] in b.parts {
                assert!((0. ..=1.).contains(&x0) && x0 < x1 && x1 <= 1., "{c}");
                assert!((0. ..=1.).contains(&y0) && y0 < y1 && y1 <= 1., "{c}");
            }
        }
        assert_eq!(block('\u{257f}'), None);
        assert_eq!(block('\u{25a0}'), None);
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
