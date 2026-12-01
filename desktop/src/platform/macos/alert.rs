//! kennel's own two sounds, through NSSound, and the count of tabs waiting
//! on you as a badge on the Dock icon. The badge belongs to the running app,
//! so it goes when kennel quits. macOS has no public way to ask whether a
//! Focus is on, so the sound plays through one.

use std::cell::OnceCell;
use std::ffi::CString;

use gpui_kit::Window;

use super::notify::Bus;
use super::objc;
use crate::platform::Chime;

pub const SOUND_IS: &str =
    "Kennel's own, three rising notes when it finishes and two when it needs you";
pub const COUNT_IS: &str = "Count the tabs waiting on you on the app icon";
pub const COUNT_SHOWS: &str = "A number on the Dock icon";

#[link(name = "AppKit", kind = "framework")]
unsafe extern "C" {
    fn NSBeep();
}

thread_local! {
    // Each sound, made the first time it plays and kept for as long as
    // kennel runs, so it is never let go while it plays. Null when it
    // couldn't be made. Only the main thread plays them.
    static SOUNDS: [OnceCell<objc::Id>; 2] = const { [OnceCell::new(), OnceCell::new()] };
}

pub fn chime(chime: Chime, _bus: Option<&Bus>) {
    play(chime);
}

// Starts the sound over when it is still playing. Called on the main
// thread, as AppKit wants.
pub fn play(chime: Chime) {
    let sound = SOUNDS.with(|sounds| *sounds[chime as usize].get_or_init(|| own(chime)));
    // SAFETY: isPlaying, stop and play take nothing and return a BOOL, and
    // play starts the sound without waiting; a null sound answers false.
    let played = unsafe {
        if objc::ask_flag(sound, c"isPlaying") {
            objc::ask_flag(sound, c"stop");
        }
        objc::ask_flag(sound, c"play")
    };
    if !played {
        system(chime);
    }
}

// `[[NSSound alloc] initWithData:]` over the sound's WAV. alloc and init
// hand over one reference, which SOUNDS keeps and never releases. The data
// is autoreleased and NSSound doesn't retain it, which is safe: NSSound
// reads it only in init, and it wraps the 'static bytes without freeing
// them (freeWhenDone:NO).
fn own(chime: Chime) -> objc::Id {
    let (class, data) = (objc::class(c"NSSound"), objc::data(chime.wav()));
    if class.is_null() || data.is_null() {
        return std::ptr::null_mut();
    }
    // SAFETY: alloc takes nothing and returns an object, and initWithData:
    // takes one NSData and returns the sound, or nil (releasing what alloc
    // made) when it can't read it.
    unsafe { objc::ask_with(objc::ask(class, c"alloc"), c"initWithData:", data) }
}

// The system's Glass and Ping, where kennel's own won't play. Never
// NSBeep's alert sound, which macOS plays for errors, unless the named
// sound is missing too.
fn system(chime: Chime) {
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
    // nothing.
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
