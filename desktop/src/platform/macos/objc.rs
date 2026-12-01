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
    fn class_getInstanceMethod(class: Id, selector: Id) -> Id;
    fn method_getImplementation(method: Id) -> Option<unsafe extern "C" fn()>;
    fn objc_allocateClassPair(superclass: Id, name: *const c_char, extra: usize) -> Id;
    fn objc_registerClassPair(class: Id);
    fn class_addMethod(
        class: Id,
        selector: Id,
        implementation: unsafe extern "C" fn(),
        types: *const c_char,
    ) -> bool;
    fn method_setImplementation(
        method: Id,
        implementation: unsafe extern "C" fn(),
    ) -> Option<unsafe extern "C" fn()>;
}

// Puts `implementation` in place of the instance method `selector` of the
// class `name`, and returns the one it replaced: None when there is no such
// class or method, or when `implementation` is already there.
//
// SAFETY: `implementation` must have the exact C signature of the method it
// replaces, and must be set from the main thread before anything sends it.
pub unsafe fn replace_method(
    name: &CStr,
    selector: &CStr,
    implementation: unsafe extern "C" fn(),
) -> Option<unsafe extern "C" fn()> {
    let class = class(name);
    if class.is_null() {
        return None;
    }
    unsafe {
        let method = class_getInstanceMethod(class, sel_registerName(selector.as_ptr()));
        if method.is_null()
            || method_getImplementation(method).map(|f| f as usize) == Some(implementation as usize)
        {
            return None;
        }
        method_setImplementation(method, implementation)
    }
}

// A subclass of NSObject named `name` with one instance method,
// `selector`, that takes one object and returns nothing ("v@:@"), such as
// a notification's observer. The class already made when there is one by
// that name; null when the runtime won't make it.
//
// SAFETY: `implementation` must take (self, _cmd, object) and return
// nothing.
pub unsafe fn observer_class(
    name: &CStr,
    selector: &CStr,
    implementation: extern "C" fn(Id, Id, Id),
) -> Id {
    let made = class(name);
    if !made.is_null() {
        return made;
    }
    unsafe {
        let new = objc_allocateClassPair(class(c"NSObject"), name.as_ptr(), 0);
        if new.is_null() {
            return new;
        }
        let implementation = std::mem::transmute::<extern "C" fn(Id, Id, Id), unsafe extern "C" fn()>(
            implementation,
        );
        class_addMethod(
            new,
            sel_registerName(selector.as_ptr()),
            implementation,
            c"v@:@".as_ptr(),
        );
        objc_registerClassPair(new);
        new
    }
}

// `[center addObserver:observer selector:selector name:name object:nil]`.
//
// SAFETY: `center` must be an NSNotificationCenter, `observer` an object
// with the method `selector` taking the notification, and `name` an
// NSString. The center doesn't keep the observer: it has to live as long
// as it observes.
pub unsafe fn observe(center: Id, observer: Id, selector: &CStr, name: Id) {
    if center.is_null() || observer.is_null() {
        return;
    }
    type Message = unsafe extern "C" fn(Id, Id, Id, Id, Id, Id);
    unsafe {
        let message = std::mem::transmute::<unsafe extern "C" fn(), Message>(objc_msgSend);
        message(
            center,
            sel_registerName(c"addObserver:selector:name:object:".as_ptr()),
            observer,
            sel_registerName(selector.as_ptr()),
            name,
            std::ptr::null_mut(),
        );
    }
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
// allowed) and returns an object. A null receiver answers null.
//
// SAFETY: as for `ask`.
pub unsafe fn ask_with(receiver: Id, selector: &CStr, argument: Id) -> Id {
    type Message = unsafe extern "C" fn(Id, Id, Id) -> Id;
    unsafe {
        let message = std::mem::transmute::<unsafe extern "C" fn(), Message>(objc_msgSend);
        message(receiver, sel_registerName(selector.as_ptr()), argument)
    }
}

// `[receiver selector]` for a method that takes nothing and returns a
// BOOL. A null receiver answers false.
//
// SAFETY: as for `ask`.
pub unsafe fn ask_flag(receiver: Id, selector: &CStr) -> bool {
    if receiver.is_null() {
        return false;
    }
    // One byte either way, as in tell_flag.
    type Message = unsafe extern "C" fn(Id, Id) -> i8;
    unsafe {
        let message = std::mem::transmute::<unsafe extern "C" fn(), Message>(objc_msgSend);
        message(receiver, sel_registerName(selector.as_ptr())) != 0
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

// `[receiver selector:flag]` for a method that takes one BOOL and returns
// nothing. A null receiver does nothing, as messages to nil do.
//
// SAFETY: as for `ask`.
pub unsafe fn tell_flag(receiver: Id, selector: &CStr, flag: bool) {
    if receiver.is_null() {
        return;
    }
    // BOOL is a C bool on arm64 and a signed char on x86_64: one byte,
    // passed in a register either way.
    type Message = unsafe extern "C" fn(Id, Id, i8);
    unsafe {
        let message = std::mem::transmute::<unsafe extern "C" fn(), Message>(objc_msgSend);
        message(
            receiver,
            sel_registerName(selector.as_ptr()),
            i8::from(flag),
        );
    }
}

// `[NSString stringWithUTF8String:text]`: an autoreleased string, or null
// when Foundation isn't there.
pub fn string(text: &CStr) -> Id {
    let class = class(c"NSString");
    if class.is_null() {
        return std::ptr::null_mut();
    }
    type Message = unsafe extern "C" fn(Id, Id, *const c_char) -> Id;
    // SAFETY: stringWithUTF8String: takes a NUL-terminated UTF-8 string and
    // returns an object.
    unsafe {
        let message = std::mem::transmute::<unsafe extern "C" fn(), Message>(objc_msgSend);
        message(
            class,
            sel_registerName(c"stringWithUTF8String:".as_ptr()),
            text.as_ptr(),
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

// `[NSData dataWithBytesNoCopy:length:freeWhenDone:NO]`: an autoreleased
// NSData over `bytes`, which it reads in place and never frees, hence
// 'static. Null when Foundation isn't there.
pub fn data(bytes: &'static [u8]) -> Id {
    let class = class(c"NSData");
    if class.is_null() {
        return std::ptr::null_mut();
    }
    type Message = unsafe extern "C" fn(Id, Id, *const c_void, u64, i8) -> Id;
    // SAFETY: the method takes a pointer, an NSUInteger and a BOOL (one
    // byte, as in tell_flag) and returns an object. The bytes outlive it.
    unsafe {
        let message = std::mem::transmute::<unsafe extern "C" fn(), Message>(objc_msgSend);
        message(
            class,
            sel_registerName(c"dataWithBytesNoCopy:length:freeWhenDone:".as_ptr()),
            bytes.as_ptr().cast(),
            bytes.len() as u64,
            0,
        )
    }
}
