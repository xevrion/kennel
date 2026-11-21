//! The terminal's fonts on Linux. No one family is on every distribution:
//! JetBrains Mono where it is installed, else the monospace families the
//! big desktops ship (GNOME's Adwaita Mono, Noto, Liberation, Ubuntu's)
//! and DejaVu Sans Mono, in that order, else any installed family whose
//! name says it is monospace (terminal/metrics.rs pick), else DejaVu Sans
//! Mono anyway, which most have.

pub const MONO: &[&str] = &[
    "JetBrains Mono",
    "Adwaita Mono",
    "Noto Sans Mono",
    "Liberation Mono",
    "Ubuntu Mono",
    "DejaVu Sans Mono",
];

// Monospace fonts with the symbols claude and codex draw (⏺ ⎿ ✳ ⏵) as
// text. Families that are not installed are skipped.
pub const SYMBOLS: &[&str] = &["Adwaita Mono", "Noto Sans Symbols 2", "Symbola"];

// GPUI draws emoji in color from bitmap (CBDT) fonts, but draws the COLRv1
// build of Noto Color Emoji that Fedora and others ship blank or gray. This
// is the CBDT build under a family name of its own, so it can be asked for by
// name; assets/fonts/make-kennel-emoji.py says what changed and why.
pub const EMOJI_FAMILY: &str = "Kennel Emoji";

pub const BUNDLED: &[&[u8]] = &[include_bytes!("../../../assets/fonts/KennelEmoji.ttf")];

// The interface in the desktop's own sans (platform::linux_sans).
pub fn ui_families() -> Vec<&'static str> {
    crate::platform::linux_sans(std::env::var("XDG_CURRENT_DESKTOP").ok().as_deref())
}
