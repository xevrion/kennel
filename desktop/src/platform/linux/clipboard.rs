//! The primary selection, as other X11 and Wayland terminals use it.

use gpui_kit::{App, ClipboardItem};

pub fn read_primary(cx: &App) -> Option<String> {
    cx.read_from_primary().and_then(|item| item.text())
}

pub fn write_primary(cx: &App, text: String) {
    cx.write_to_primary(ClipboardItem::new_string(text));
}
