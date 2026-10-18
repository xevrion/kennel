//! Which Option key is held, for "use option as meta" set to one side only.
//! GPUI's modifiers have one alt flag for both, so kennel reads the key
//! event AppKit is delivering, whose device-dependent flags tell them apart.
//! That event is the one being handled, however far behind the main thread
//! is, and reading it needs no permission.

use super::objc;

// NX_DEVICELALTKEYMASK and NX_DEVICERALTKEYMASK from IOKit's IOLLEvent.h,
// which NSEvent's modifierFlags carry below the device-independent ones.
const LEFT_OPTION: u64 = 0x20;
const RIGHT_OPTION: u64 = 0x40;

// None when neither side's flag is set though Option is held, which a
// keyboard that doesn't report sides would do: then either side counts.
// None too when there is no current event, which a key handler never sees.
pub fn alt_sides() -> Option<(bool, bool)> {
    let app = objc::application();
    // SAFETY: currentEvent takes nothing and returns the event being
    // dispatched or nil, modifierFlags takes nothing and returns an
    // NSUInteger; key handlers run on the main thread, inside keyDown.
    let flags = unsafe {
        let event = objc::ask(app, c"currentEvent");
        if event.is_null() {
            return None;
        }
        objc::ask_number(event, c"modifierFlags")
    };
    let (left, right) = (flags & LEFT_OPTION != 0, flags & RIGHT_OPTION != 0);
    (left || right).then_some((left, right))
}
