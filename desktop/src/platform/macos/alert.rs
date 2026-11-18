//! The alert sound picked in System Settings, and the count of tabs waiting
//! on you as a badge on the Dock icon. The badge belongs to the running app,
//! so it goes when kennel quits. macOS has no public way to ask whether a
//! Focus is on, so the sound plays through one; the alert volume in Sound
//! settings still applies.

use std::ffi::CString;

use gpui_kit::Window;

use super::notify::Bus;
use super::objc;

pub const SOUND_IS: &str =
    "Or when it waits on you: the alert sound picked in System Settings, at its volume";
pub const COUNT_IS: &str = "Count the tabs waiting on you on the app icon";
pub const COUNT_SHOWS: &str = "A number on the Dock icon";

#[link(name = "AppKit", kind = "framework")]
unsafe extern "C" {
    fn NSBeep();
}

pub fn chime(_bus: Option<&Bus>) {
    // SAFETY: NSBeep takes nothing and plays the alert sound without
    // waiting for it; called on the main thread, as AppKit wants.
    unsafe { NSBeep() }
}

// `[[NSApp dockTile] setBadgeLabel:@"2"]`, or nil to take it away.
pub fn show_count(
    waiting: usize,
    _grew: bool,
    _bus: Option<&Bus>,
    _window: Option<&Window>,
) -> bool {
    let app = objc::application();
    if app.is_null() {
        return true;
    }
    let label = match waiting {
        0 => std::ptr::null_mut(),
        n => CString::new(n.to_string()).map_or(std::ptr::null_mut(), |s| objc::string(&s)),
    };
    // SAFETY: dockTile takes nothing and returns the app's tile, and
    // setBadgeLabel: takes one string (nil allowed) and returns nothing;
    // ui/badge.rs calls this on the main thread.
    unsafe {
        let tile = objc::ask(app, c"dockTile");
        objc::tell(tile, c"setBadgeLabel:", label);
    }
    true
}
