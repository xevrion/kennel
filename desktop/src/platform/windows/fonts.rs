//! The terminal's fonts on Windows: JetBrains Mono where it is installed,
//! else Cascadia Mono, a system font since Windows 11, else Consolas, which
//! every Windows since Vista has. Windows Terminal's own Cascadia Mono on
//! Windows 10 is private to it, so there Consolas is what kennel gets. Nothing is bundled: Segoe UI Emoji
//! is there already, in color.

pub const MONO: &[&str] = &["JetBrains Mono", "Cascadia Mono", "Consolas"];

// The monospace fonts for box drawing and arrows the grid's font lacks,
// then Segoe UI Symbol for ⏺ ⎿ ✳ ⏵ and the like. Families that aren't
// installed are skipped, and DirectWrite goes on to the system's own list.
pub const SYMBOLS: &[&str] = &["Cascadia Mono", "Consolas", "Segoe UI Symbol"];

pub const EMOJI_FAMILY: &str = "Segoe UI Emoji";

pub const BUNDLED: &[&[u8]] = &[];

// The interface in the font Windows draws its own windows in (Segoe UI),
// with Segoe UI by name in case the system's answer has no weights.
pub fn ui_families() -> Vec<&'static str> {
    vec![crate::platform::SYSTEM_UI, "Segoe UI"]
}
