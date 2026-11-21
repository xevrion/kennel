//! The terminal's fonts on the Mac: JetBrains Mono where it is installed,
//! else Menlo, which every Mac has. SF Mono lives inside Terminal.app and
//! isn't offered to other apps by name. Nothing is bundled: CoreText may not
//! draw the bitmap (CBDT) emoji font Linux needs, and Apple Color Emoji is
//! there already.

pub const MONO: &[&str] = &["JetBrains Mono", "Menlo"];

// Menlo for box drawing and arrows when JetBrains Mono is the grid's font,
// and Apple Symbols for ⏺ ⎿ ✳ ⏵ and the like. CoreText goes on to the
// system's own list after these.
pub const SYMBOLS: &[&str] = &["Menlo", "Apple Symbols"];

pub const EMOJI_FAMILY: &str = "Apple Color Emoji";

pub const BUNDLED: &[&[u8]] = &[];

// The interface in the system font, SF Pro, which CoreText picks the text
// or display cut of by size.
pub fn ui_families() -> Vec<&'static str> {
    vec![crate::platform::SYSTEM_UI]
}
