//! The window, in Windows' own title bar, tinted to the theme through DWM.
//! 3c brings it forward when a second launch asks.

use gpui_kit::*;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::Graphics::Dwm::{
    DWMWA_BORDER_COLOR, DWMWA_CAPTION_COLOR, DWMWA_TEXT_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE,
    DwmSetWindowAttribute,
};

use crate::platform::TitleBar;

// A Windows dialog's main button comes first, before Cancel.
pub const PRIMARY_FIRST: bool = true;

// Where a window opens: where placement.rs says, on that display, and
// maximized or full screen again if it was.
pub fn window_options(place: crate::placement::Place) -> WindowOptions {
    WindowOptions {
        window_bounds: Some(place.bounds),
        display_id: place.display,
        window_min_size: Some(crate::placement::min_size()),
        titlebar: Some(TitlebarOptions {
            title: Some("kennel".into()),
            ..Default::default()
        }),
        ..Default::default()
    }
}

// The mini window (ui/mini.rs): a pop-up, which GPUI makes a topmost tool
// window, above other apps' windows and without a taskbar button, shown
// without taking the keys. Its header is a drag area, which Windows moves
// without activating it.
pub fn mini_options(place: crate::placement::Place) -> WindowOptions {
    WindowOptions {
        window_bounds: Some(place.bounds),
        display_id: place.display,
        titlebar: Some(TitlebarOptions {
            title: Some(crate::ui::mini::TITLE.into()),
            ..Default::default()
        }),
        focus: false,
        kind: WindowKind::PopUp,
        is_resizable: false,
        is_minimizable: false,
        ..Default::default()
    }
}

// Topmost already: nothing more to ask.
pub fn keep_up(_: &Window) {}

// The caption is Windows' own, above kennel's header, with its buttons.
pub fn title_inset(_: &Window) -> Pixels {
    px(0.)
}

// Windows draws the window's edge, shadow and corners.
pub fn frame(_: &mut Window, _: crate::platform::FrameLook, content: AnyElement) -> AnyElement {
    content
}

// Windows' shadow is outside the window, so the content fills it.
pub fn margins(_: &Window) -> Edges<Pixels> {
    Edges::default()
}

// Windows takes a press in a drag area as one on the caption, double
// clicks included, and maximizes or restores by itself.
pub fn double_click_title(_: &Window) {}

// Windows apps have no menu bar of the app's own.
pub fn app_menus(_: &mut App) {}

// Dark mode for the title bar when the theme is dark, which Windows 10
// (20H1 and later, or 1809 to 1909 under the attribute's older number) and
// 11 both draw; on Windows 11 the bar also takes the sidebar's color, the
// theme's text (muted while another window is in front) and a one-pixel
// edge of the theme's instead of the system's gray or accent, so window
// and frame read as one. Windows 10 refuses those three and keeps its own,
// which is fine.
//
// GPUI sets dark mode from the system's setting when the window opens and
// again when that setting changes, after telling kennel, which may still
// be on a theme of the other side; so this runs once more on the frame
// after, when GPUI is done.
pub fn match_theme(window: &mut Window, bar: TitleBar) {
    tint(window, bar);
    window.on_next_frame(move |window, _| tint(window, bar));
}

// DWMWA_USE_IMMERSIVE_DARK_MODE's number on Windows 10 1809 to 1909, before
// it was documented as 20.
const DARK_MODE_BEFORE_20H1: u32 = 19;

fn tint(window: &Window, bar: TitleBar) {
    let Some(hwnd) = handle(window) else {
        return;
    };
    let dark = i32::from(bar.dark);
    let caption = crate::platform::colorref(bar.caption.into());
    let text = crate::platform::colorref(bar.text.into());
    let border = crate::platform::colorref(bar.border.into());
    // SAFETY: the handle is this live window's, and each value is read from
    // the pointer for its size: a BOOL, then three COLORREFs. A failure (an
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
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR as u32,
            (&raw const border).cast(),
            size_of_val(&border) as u32,
        );
    }
}

// The window's native handle, for what GPUI has no say in (here and in
// alert.rs).
pub(super) fn handle(window: &Window) -> Option<HWND> {
    // Spelled out: GPUI's Window has an inherent `window_handle` of its own.
    let handle = HasWindowHandle::window_handle(window).ok()?;
    let RawWindowHandle::Win32(handle) = handle.as_raw() else {
        return None;
    };
    Some(handle.hwnd.get() as HWND)
}
