//! Keys on Linux need nothing beyond what GPUI reports: Alt never types
//! characters here (AltGr is a key of its own), so which Alt is held never
//! matters.

pub fn alt_sides() -> Option<(bool, bool)> {
    None
}
