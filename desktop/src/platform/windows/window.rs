//! The window, in Windows' own title bar, tinted to the theme through DWM.
//! 3c brings it forward when a second launch asks.

use gpui_kit::*;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::sync::atomic::{AtomicUsize, Ordering};

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::{
    DWMWA_BORDER_COLOR, DWMWA_CAPTION_COLOR, DWMWA_TEXT_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE,
    DwmSetWindowAttribute,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallWindowProcW, GWL_EXSTYLE, GWL_STYLE, GWLP_WNDPROC, GetWindowLongPtrW, MA_NOACTIVATE,
    PostMessageW, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOOWNERZORDER, SWP_NOSIZE,
    SWP_NOZORDER, SetWindowLongPtrW, SetWindowPos, WM_APP, WM_MOUSEACTIVATE, WNDPROC, WS_CAPTION,
    WS_EX_NOACTIVATE, WS_POPUP, WS_SYSMENU, WS_THICKFRAME,
};

use crate::platform::{ScrollBars, TitleBar};

// A Windows dialog's main button comes first, before Cancel.
pub const PRIMARY_FIRST: bool = true;
// A line of a menu: Windows 11's context menus are roomier than a Mac's.
pub const MENU_LINE: f32 = 28.;
// GPUI's dock menu is the taskbar's jump list here, each item a new
// `kennel-desktop --dock-action N` that the running kennel would have to
// be handed through the doorbell; not built yet.
pub const DOCK_MENU: bool = false;

// Where a window opens: where placement.rs says, on that display, and
// maximized or full screen again if it was.
pub fn window_options(place: crate::placement::Place) -> WindowOptions {
    WindowOptions {
        window_bounds: Some(place.bounds),
        display_id: place.display,
        window_min_size: Some(crate::placement::min_size()),
        titlebar: Some(TitlebarOptions {
            title: Some("Kennel".into()),
            ..Default::default()
        }),
        ..Default::default()
    }
}

// The mini window (ui/mini.rs): a pop-up, which GPUI makes a topmost tool
// window, above other apps' windows and without a taskbar button, shown
// without taking the keys. No title bar options: with them GPUI leaves the
// caption Windows gives a pop-up of its style, a bare one above kennel's
// header that the window's height doesn't count; `set_window_title` names
// it instead. `keep_up` sees that clicks don't take the keys either.
pub fn mini_options(place: crate::placement::Place) -> WindowOptions {
    WindowOptions {
        window_bounds: Some(place.bounds),
        display_id: place.display,
        titlebar: None,
        focus: false,
        kind: WindowKind::PopUp,
        is_resizable: false,
        is_minimizable: false,
        ..Default::default()
    }
}

// Topmost already, but GPUI answers every click on a window that isn't
// active with "activate", so a drag of the header or a press of its x would
// pull the keys from the app you are typing in. So the mini window's
// messages pass through `mini_procedure` first, which answers "don't", and
// it gets WS_EX_NOACTIVATE, which keeps a drag by the header from
// activating it too. Its style also loses the caption Windows gives a
// window of GPUI's pop-up style (0, an overlapped one), so its client area
// is all of it. The frame is redrawn from the message loop, since doing it
// now would resize the window inside GPUI's open_window.
pub fn keep_up(window: &Window) {
    let Some(hwnd) = handle(window) else {
        return;
    };
    // SAFETY: the handle is this live window's, on the thread that owns it.
    // GWLP_WNDPROC is read before it is replaced, and every GPUI window
    // has the same procedure, so the one kept is right for any of them.
    unsafe {
        let procedure: Procedure = mini_procedure;
        let ours = procedure as usize as isize;
        let previous = GetWindowLongPtrW(hwnd, GWLP_WNDPROC);
        if previous != ours {
            PREVIOUS.store(previous as usize, Ordering::Relaxed);
            SetWindowLongPtrW(hwnd, GWLP_WNDPROC, ours);
        }
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
        SetWindowLongPtrW(hwnd, GWL_STYLE, mini_style(style) as isize);
        let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, (ex_style | WS_EX_NOACTIVATE) as isize);
        PostMessageW(hwnd, REFRAME, 0, 0);
    }
}

// Only a Mac has a Dock click to answer.
pub fn reopen_always() {}

type Procedure = unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT;

// GPUI's window procedure, which the mini window's hands the rest to.
static PREVIOUS: AtomicUsize = AtomicUsize::new(0);

// kennel's own message to the mini window: redraw your frame. WM_APP's
// range (up to 0xBFFF) is the app's; GPUI's own are WM_USER ones, and from
// 0xC000 on Windows hands out to RegisterWindowMessage.
const REFRAME: u32 = WM_APP + 0x6b;

// The window's style without a caption, its menu or a sizing edge: a
// pop-up, drawn only by kennel.
fn mini_style(style: u32) -> u32 {
    (style & !(WS_CAPTION | WS_SYSMENU | WS_THICKFRAME)) | WS_POPUP
}

// What the mini window answers before GPUI sees a message, if anything: a
// click activates nothing, but still reaches GPUI as a click.
fn mini_answer(msg: u32) -> Option<LRESULT> {
    (msg == WM_MOUSEACTIVATE).then_some(MA_NOACTIVATE as LRESULT)
}

unsafe extern "system" fn mini_procedure(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if let Some(answer) = mini_answer(msg) {
        return answer;
    }
    // SAFETY: called by Windows for this live window on its own thread.
    // PREVIOUS was stored before this procedure was set, and is a WNDPROC.
    unsafe {
        if msg == REFRAME {
            let flags = SWP_FRAMECHANGED
                | SWP_NOMOVE
                | SWP_NOSIZE
                | SWP_NOZORDER
                | SWP_NOOWNERZORDER
                | SWP_NOACTIVATE;
            SetWindowPos(hwnd, std::ptr::null_mut(), 0, 0, 0, 0, flags);
            return 0;
        }
        let previous: WNDPROC = std::mem::transmute(PREVIOUS.load(Ordering::Relaxed));
        CallWindowProcW(previous, hwnd, msg, wparam, lparam)
    }
}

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
pub fn double_click_title(_: &Window, _: Point<Pixels>) {}

// Windows does what it does with a double click on its caption itself.
pub fn read_title_clicks(_: &App) {}

// Settings › Accessibility › Visual effects › "Always show scrollbars"
// (Windows 10's "Automatically hide scroll bars", off) keeps them up.
pub fn scroll_bars(cx: &App) -> ScrollBars {
    ScrollBars::from_auto_hide(cx.should_auto_hide_scrollbars())
}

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

#[cfg(test)]
mod tests {
    // Not super::*: that brings in GPUI's own test attribute.
    use super::{
        LRESULT, MA_NOACTIVATE, REFRAME, WM_APP, WM_MOUSEACTIVATE, WS_CAPTION, WS_POPUP,
        WS_SYSMENU, mini_answer, mini_style,
    };

    // A click on the mini window reaches GPUI but takes no keys.
    #[test]
    fn a_click_activates_nothing_and_everything_else_goes_to_gpui() {
        assert_eq!(
            mini_answer(WM_MOUSEACTIVATE),
            Some(MA_NOACTIVATE as LRESULT)
        );
        assert_eq!(mini_answer(REFRAME), None);
    }

    // GPUI's pop-up style, 0, gets a caption from Windows; the mini window's
    // has none, and keeps whatever else it had.
    #[test]
    fn the_style_loses_its_caption() {
        let visible = 0x1000_0000;
        let style = mini_style(WS_CAPTION | WS_SYSMENU | visible);
        assert_eq!(style, WS_POPUP | visible);
        assert_eq!(style & WS_CAPTION, 0);
        assert!((WM_APP..0xC000).contains(&REFRAME));
    }
}
