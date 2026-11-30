//! Windows' notification and new message sounds, unless Windows says not
//! to disturb, and the
//! taskbar button flashing when one more tab starts waiting on you while
//! kennel is behind. The button has no number: an overlay icon with one
//! would need an icon drawn per count.

use gpui_kit::Window;
use windows_sys::Win32::Media::Audio::{
    PlaySoundW, SND_ALIAS, SND_ASYNC, SND_NODEFAULT, SND_SYSTEM,
};
use windows_sys::Win32::System::Diagnostics::Debug::MessageBeep;
use windows_sys::Win32::UI::Shell::SHQueryUserNotificationState;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    FLASHW_STOP, FLASHW_TIMERNOFG, FLASHW_TRAY, FLASHWINFO, FlashWindowEx, MB_OK,
};

use super::notify::Bus;
use crate::platform::Chime;

pub const SOUND_IS: &str = "Windows' notification and new message sounds. None in quiet time, a presentation or a full screen game";
pub const COUNT_IS: &str = "Flash the taskbar button when a tab waits on you";
pub const COUNT_SHOWS: &str =
    "Until you come back, with no number, and not while the window is closed";

// The sounds Sound settings names "Notification" and "Instant Message
// Notification", at the system sounds' volume, or the default beep where
// the scheme has none.
pub fn chime(chime: Chime, _bus: Option<&Bus>) {
    let mut state = 0;
    // SAFETY: the call fills in one QUERY_USER_NOTIFICATION_STATE, an i32.
    let asked = unsafe { SHQueryUserNotificationState(&mut state) };
    // A failed question is read as no word against it.
    if asked >= 0 && !crate::platform::accepts_notifications(state) {
        return;
    }
    let alias = match chime {
        Chime::Done => "Notification.Default",
        Chime::NeedsYou => "Notification.IM",
    };
    let alias: Vec<u16> = alias.encode_utf16().chain([0]).collect();
    let flags = SND_ALIAS | SND_ASYNC | SND_NODEFAULT | SND_SYSTEM;
    // SAFETY: the alias is a NUL-terminated UTF-16 string that outlives the
    // call, which copies what it needs to play without waiting; no module
    // goes with an alias. MessageBeep takes a sound type and plays it
    // without waiting.
    // Not tried yet: a sound set to (None) in Sound settings may fail here,
    // and the beep would then play a sound you silenced. Left as it is
    // until kennel's own sounds replace these aliases.
    unsafe {
        if PlaySoundW(alias.as_ptr(), std::ptr::null_mut(), flags) == 0 {
            MessageBeep(MB_OK);
        }
    }
}

// A window that is closed has no taskbar button, so nothing shows.
pub fn show_count(waiting: usize, grew: bool, _bus: Option<&Bus>, window: Option<&Window>) -> bool {
    let Some(window) = window else {
        return true;
    };
    let Some(flash) = crate::platform::flash(waiting, grew, window.is_window_active()) else {
        return true;
    };
    let Some(hwnd) = super::window::handle(window) else {
        return true;
    };
    // Until the window comes to the front, then it stops by itself.
    let flags = if flash {
        FLASHW_TRAY | FLASHW_TIMERNOFG
    } else {
        FLASHW_STOP
    };
    let info = FLASHWINFO {
        cbSize: size_of::<FLASHWINFO>() as u32,
        hwnd,
        dwFlags: flags,
        uCount: 0,
        dwTimeout: 0,
    };
    // SAFETY: the struct is filled in and sized as FlashWindowEx asks, and
    // hwnd is the live window GPUI gave us.
    unsafe {
        FlashWindowEx(&info);
    }
    true
}
