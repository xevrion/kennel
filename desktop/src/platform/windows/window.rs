//! The window, in Windows' own title bar, tinted to the theme through DWM.
//! 3c brings it forward when a second launch asks.

use gpui_kit::*;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::Graphics::Dwm::{
    DWMWA_CAPTION_COLOR, DWMWA_TEXT_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute,
};

// A Windows dialog's main button comes first, before Cancel.
pub const PRIMARY_FIRST: bool = true;

// Where a window opens: at the size it last had, never below the minimum.
pub fn window_options(saved: Size<Pixels>) -> WindowOptions {
    let min = size(px(640.), px(400.));
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds {
            origin: point(px(0.), px(0.)),
            size: saved.max(&min),
        })),
        window_min_size: Some(min),
        titlebar: Some(TitlebarOptions {
            title: Some("kennel".into()),
            ..Default::default()
        }),
        ..Default::default()
    }
}

// The caption is Windows' own, above kennel's header, with its buttons.
pub fn title_inset(_: &Window) -> Pixels {
    px(0.)
}

// Windows takes a press in a drag area as one on the caption, double
// clicks included, and maximizes or restores by itself.
pub fn double_click_title(_: &Window) {}

// Windows apps have no menu bar of the app's own.
pub fn app_menus(_: &mut App) {}

// Dark mode for the title bar when the theme is dark, which Windows 10
// (20H1 and later, or 1809 to 1909 under the attribute's older number) and
// 11 both draw; on Windows 11 the bar also takes the sidebar's color and
// the theme's text, so window and frame read as one. Windows 10 refuses
// those two and keeps its own, which is fine.
//
// GPUI sets dark mode from the system's setting when the window opens and
// again when that setting changes, after telling kennel, which may still
// be on a theme of the other side; so this runs once more on the frame
// after, when GPUI is done.
pub fn match_theme(window: &mut Window, dark: bool, chrome: Hsla, text: Hsla) {
    tint(window, dark, chrome, text);
    window.on_next_frame(move |window, _| tint(window, dark, chrome, text));
}

// DWMWA_USE_IMMERSIVE_DARK_MODE's number on Windows 10 1809 to 1909, before
// it was documented as 20.
const DARK_MODE_BEFORE_20H1: u32 = 19;

fn tint(window: &Window, dark: bool, chrome: Hsla, text: Hsla) {
    let Some(hwnd) = handle(window) else {
        return;
    };
    let dark = i32::from(dark);
    let caption = crate::platform::colorref(chrome.into());
    let text = crate::platform::colorref(text.into());
    // SAFETY: the handle is this live window's, and each value is read from
    // the pointer for its size: a BOOL, then two COLORREFs. A failure (an
    // attribute this Windows doesn't know) changes nothing.
    unsafe {
        let set_dark = |attribute: u32| {
            DwmSetWindowAttribute(
                hwnd,
                attribute,
                (&raw const dark).cast(),
                size_of_val(&dark) as u32,
            )
        };
        if set_dark(DWMWA_USE_IMMERSIVE_DARK_MODE as u32) < 0 {
            set_dark(DARK_MODE_BEFORE_20H1);
        }
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_CAPTION_COLOR as u32,
            (&raw const caption).cast(),
            size_of_val(&caption) as u32,
        );
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_TEXT_COLOR as u32,
            (&raw const text).cast(),
            size_of_val(&text) as u32,
        );
    }
}

// The window's native handle, for what GPUI has no say in.
fn handle(window: &Window) -> Option<HWND> {
    // Spelled out: GPUI's Window has an inherent `window_handle` of its own.
    let handle = HasWindowHandle::window_handle(window).ok()?;
    let RawWindowHandle::Win32(handle) = handle.as_raw() else {
        return None;
    };
    Some(handle.hwnd.get() as HWND)
}
