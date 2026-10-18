//! Which Option key is held, for "use option as meta" set to one side only.
//! GPUI's modifiers have one alt flag for both, so kennel asks the window
//! server for the device-dependent flags, which tell them apart.

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    // CGEventSourceStateID in, CGEventFlags out.
    fn CGEventSourceFlagsState(state: i32) -> u64;
}

// kCGEventSourceStateHIDSystemState: the keys as the hardware has them.
const HID_SYSTEM_STATE: i32 = 1;
// NX_DEVICELALTKEYMASK and NX_DEVICERALTKEYMASK from IOKit's IOLLEvent.h.
const LEFT_OPTION: u64 = 0x20;
const RIGHT_OPTION: u64 = 0x40;

// None when neither side's flag is set though Option is held, which a
// keyboard that doesn't report sides would do: then either side counts.
pub fn alt_sides() -> Option<(bool, bool)> {
    // SAFETY: a plain C call that takes a constant and only reads state.
    let flags = unsafe { CGEventSourceFlagsState(HID_SYSTEM_STATE) };
    let (left, right) = (flags & LEFT_OPTION != 0, flags & RIGHT_OPTION != 0);
    (left || right).then_some((left, right))
}
