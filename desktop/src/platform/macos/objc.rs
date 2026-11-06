//! The few Objective-C messages kennel sends AppKit itself, for what GPUI
//! has no say in. objc_msgSend has no type of its own: each helper calls it
//! through the exact C signature of the methods it is meant for, which is
//! sound on arm64 and x86_64 as long as none returns a struct or a float.

use std::ffi::{CStr, c_char, c_void};

pub type Id = *mut c_void;

#[link(name = "objc", kind = "dylib")]
unsafe extern "C" {
    fn objc_getClass(name: *const c_char) -> Id;
    fn sel_registerName(name: *const c_char) -> Id;
    fn objc_msgSend();
}

// A class by name, null when there is none.
pub fn class(name: &CStr) -> Id {
    // SAFETY: a lookup by a NUL-terminated name, which changes nothing.
    unsafe { objc_getClass(name.as_ptr()) }
}

// `[receiver selector]` for a method that takes nothing and returns an
// object. A null receiver answers null, as messages to nil do.
//
// SAFETY: `selector` must name such a method of `receiver`, sent from the
// main thread when it is an AppKit object.
pub unsafe fn ask(receiver: Id, selector: &CStr) -> Id {
    type Message = unsafe extern "C" fn(Id, Id) -> Id;
    unsafe {
        let message = std::mem::transmute::<unsafe extern "C" fn(), Message>(objc_msgSend);
        message(receiver, sel_registerName(selector.as_ptr()))
    }
}

// `[receiver selector]` for a method that takes nothing and returns an
// NSUInteger, such as a bit mask. A null receiver answers 0.
//
// SAFETY: as for `ask`.
pub unsafe fn ask_number(receiver: Id, selector: &CStr) -> u64 {
    type Message = unsafe extern "C" fn(Id, Id) -> u64;
    unsafe {
        let message = std::mem::transmute::<unsafe extern "C" fn(), Message>(objc_msgSend);
        message(receiver, sel_registerName(selector.as_ptr()))
    }
}

// `[receiver selector:argument]` for a method that takes one object (nil
// allowed) and returns nothing.
//
// SAFETY: as for `ask`.
pub unsafe fn tell(receiver: Id, selector: &CStr, argument: Id) {
    type Message = unsafe extern "C" fn(Id, Id, Id);
    unsafe {
        let message = std::mem::transmute::<unsafe extern "C" fn(), Message>(objc_msgSend);
        message(receiver, sel_registerName(selector.as_ptr()), argument);
    }
}

// A rectangle as AppKit takes one, in points from the bottom left.
#[repr(C)]
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

// `[receiver selector]` for a method that takes and returns nothing.
//
// SAFETY: as for `ask`.
pub unsafe fn send(receiver: Id, selector: &CStr) {
    type Message = unsafe extern "C" fn(Id, Id);
    unsafe {
        let message = std::mem::transmute::<unsafe extern "C" fn(), Message>(objc_msgSend);
        message(receiver, sel_registerName(selector.as_ptr()));
    }
}

// `[receiver selector:rect]` for a method that takes a rectangle and returns
// an object (initWithFrame:) or nothing (setFrame:, whose answer is unread).
//
// SAFETY: as for `ask`.
pub unsafe fn with_rect(receiver: Id, selector: &CStr, rect: Rect) -> Id {
    type Message = unsafe extern "C" fn(Id, Id, Rect) -> Id;
    unsafe {
        let message = std::mem::transmute::<unsafe extern "C" fn(), Message>(objc_msgSend);
        message(receiver, sel_registerName(selector.as_ptr()), rect)
    }
}

// `[receiver selector:value]` for a method that takes a CGFloat and returns
// nothing.
//
// SAFETY: as for `ask`.
pub unsafe fn tell_float(receiver: Id, selector: &CStr, value: f64) {
    type Message = unsafe extern "C" fn(Id, Id, f64);
    unsafe {
        let message = std::mem::transmute::<unsafe extern "C" fn(), Message>(objc_msgSend);
        message(receiver, sel_registerName(selector.as_ptr()), value);
    }
}

// `[receiver selector:value]` for a method that takes an NSInteger or a BOOL
// (as 0 or 1) and returns nothing.
//
// SAFETY: as for `ask`.
pub unsafe fn tell_int(receiver: Id, selector: &CStr, value: isize) {
    type Message = unsafe extern "C" fn(Id, Id, isize);
    unsafe {
        let message = std::mem::transmute::<unsafe extern "C" fn(), Message>(objc_msgSend);
        message(receiver, sel_registerName(selector.as_ptr()), value);
    }
}

// `[class instancesRespondToSelector:selector]`: whether this system's
// version of the class has the method. False for a null class.
pub fn instances_respond(class: Id, selector: &CStr) -> bool {
    type Message = unsafe extern "C" fn(Id, Id, Id) -> i8;
    if class.is_null() {
        return false;
    }
    // SAFETY: the class method takes a selector and returns a BOOL.
    unsafe {
        let message = std::mem::transmute::<unsafe extern "C" fn(), Message>(objc_msgSend);
        message(
            class,
            sel_registerName(c"instancesRespondToSelector:".as_ptr()),
            sel_registerName(selector.as_ptr()),
        ) != 0
    }
}

// `[parent addSubview:child positioned:NSWindowBelow relativeTo:sibling]`.
//
// SAFETY: as for `ask`, with `sibling` a subview of `parent`.
pub unsafe fn add_below(parent: Id, child: Id, sibling: Id) {
    type Message = unsafe extern "C" fn(Id, Id, Id, isize, Id);
    const BELOW: isize = -1;
    unsafe {
        let message = std::mem::transmute::<unsafe extern "C" fn(), Message>(objc_msgSend);
        message(
            parent,
            sel_registerName(c"addSubview:positioned:relativeTo:".as_ptr()),
            child,
            BELOW,
            sibling,
        );
    }
}

// `[NSColor colorWithSRGBRed:green:blue:alpha:]`, autoreleased.
pub fn color(red: f64, green: f64, blue: f64, alpha: f64) -> Id {
    type Message = unsafe extern "C" fn(Id, Id, f64, f64, f64, f64) -> Id;
    let class = class(c"NSColor");
    if class.is_null() {
        return std::ptr::null_mut();
    }
    // SAFETY: the class method takes four CGFloats and returns a color.
    unsafe {
        let message = std::mem::transmute::<unsafe extern "C" fn(), Message>(objc_msgSend);
        message(
            class,
            sel_registerName(c"colorWithSRGBRed:green:blue:alpha:".as_ptr()),
            red,
            green,
            blue,
            alpha,
        )
    }
}

// `[NSApplication sharedApplication]`, the one application object, or null
// when AppKit isn't there.
pub fn application() -> Id {
    let class = class(c"NSApplication");
    if class.is_null() {
        return std::ptr::null_mut();
    }
    // SAFETY: sharedApplication takes nothing and returns the application.
    unsafe { ask(class, c"sharedApplication") }
}
