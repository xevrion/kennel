//! The system's Glass and Ping sounds, and the count of tabs waiting on
//! you as a badge on the Dock icon. The badge belongs to the running app,
//! so it goes when kennel quits. macOS has no public way to ask whether a
//! Focus is on, so the sound plays through one.

use std::ffi::CString;

use gpui_kit::Window;

use super::notify::Bus;
use super::objc;
use crate::platform::Chime;

pub const SOUND_IS: &str = "Glass when it finishes, Ping when it needs you";
pub const COUNT_IS: &str = "Count the tabs waiting on you on the app icon";
pub const COUNT_SHOWS: &str = "A number on the Dock icon";

#[link(name = "AppKit", kind = "framework")]
unsafe extern "C" {
    fn NSBeep();
}

// Never NSBeep's alert sound, which macOS plays for errors, unless the
// named sound is missing.
pub fn chime(chime: Chime, _bus: Option<&Bus>) {
    let name = match chime {
        Chime::Done => c"Glass",
        Chime::NeedsYou => c"Ping",
    };
    let (class, name) = (objc::class(c"NSSound"), objc::string(name));
    if class.is_null() || name.is_null() {
        return;
    }
    // SAFETY: soundNamed: takes one string and returns a sound or nil, and
    // play takes nothing and starts it without waiting; NSBeep takes
    // nothing. Called on the main thread, as AppKit wants.
    unsafe {
        let sound = objc::ask_with(class, c"soundNamed:", name);
        if sound.is_null() || !objc::ask_flag(sound, c"play") {
            NSBeep();
        }
    }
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
