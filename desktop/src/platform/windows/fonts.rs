//! The terminal's fonts on Windows: JetBrains Mono where it is installed,
//! else Cascadia Mono (Windows 11 and Windows Terminal's), else Consolas,
//! which every Windows since Vista has. Nothing is bundled: Segoe UI Emoji
//! is there already, in color.

pub const MONO: &[&str] = &["JetBrains Mono", "Cascadia Mono", "Consolas"];

// The monospace fonts for box drawing and arrows the grid's font lacks,
// then Segoe UI Symbol for ⏺ ⎿ ✳ ⏵ and the like. Families that aren't
// installed are skipped, and DirectWrite goes on to the system's own list.
pub const SYMBOLS: &[&str] = &["Cascadia Mono", "Consolas", "Segoe UI Symbol"];

pub const EMOJI_FAMILY: &str = "Segoe UI Emoji";

pub const BUNDLED: &[&[u8]] = &[];
