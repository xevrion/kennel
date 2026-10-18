//! Windows has no primary selection: middle click pastes nothing, and a
//! selection reaches the clipboard only when you copy it.

use gpui_kit::App;

pub fn read_primary(_: &App) -> Option<String> {
    None
}

pub fn write_primary(_: &App, _: String) {}
