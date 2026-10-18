//! Keys on Windows. AltGr arrives as ctrl+alt, which GPUI marks as typing a
//! character when it does (terminal/input.rs reads that), so which Alt is
//! held never matters.

pub fn alt_sides() -> Option<(bool, bool)> {
    None
}
