//! Sleep, through IOKit. A PreventUserIdleSystemSleep power assertion keeps
//! the Mac from sleeping on its own while an agent works: the display still
//! sleeps and locks, and closing the lid or choosing Sleep still sleeps.
//! `pmset -g assertions` lists it while kennel holds it. The system power
//! notifications say when the Mac wakes. Whether you are at the Mac comes
//! from CoreGraphics: the time since any input, and the session's lock.

use std::ffi::{CStr, c_char, c_void};
use std::io;
use std::ptr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::thread;
use std::time::Duration;

use futures_lite::StreamExt;
use futures_lite::stream::Boxed;

type CFStringRef = *const c_void;
type IOReturn = i32;
// io_object_t, io_connect_t and io_service_t are all mach ports.
type Port = u32;

// IOPMLib.h: kIOPMAssertionLevelOn. The type is #defined as a string,
// not exported as a symbol, so it is made here.
const ASSERTION_ON: u32 = 255;
const PREVENT_IDLE_SLEEP: &CStr = c"PreventUserIdleSystemSleep";
const WHY: &CStr = c"agents are working";
// CFString.h: kCFStringEncodingUTF8.
const UTF8: u32 = 0x0800_0100;

// IOMessage.h: iokit_common_msg(0x270), (0x280) and (0x300).
const CAN_SYSTEM_SLEEP: u32 = 0xE000_0270;
const SYSTEM_WILL_SLEEP: u32 = 0xE000_0280;
const SYSTEM_HAS_POWERED_ON: u32 = 0xE000_0300;
// CFRunLoop.h: kCFRunLoopRunFinished, a run with no sources to wait on.
const RUN_FINISHED: i32 = 1;
// CGEventSource.h: kCGEventSourceStateCombinedSessionState, and
// CGEventTypes.h: kCGAnyInputEventType, which is ~0.
const COMBINED_SESSION: i32 = 0;
const ANY_INPUT: u32 = !0;
// The key CGSession.h documents for a locked screen.
const SCREEN_IS_LOCKED: &CStr = c"CGSSessionScreenIsLocked";

// An assertion, released when dropped. Unlike a thread's execution state on
// Windows, any thread may release it.
pub struct Lock {
    id: u32,
}

impl Drop for Lock {
    fn drop(&mut self) {
        // SAFETY: the id is an assertion kennel made and releases once.
        unsafe { IOPMAssertionRelease(self.id) };
    }
}

pub type Error = io::Error;

pub async fn inhibit() -> Result<Lock, Error> {
    let kind = cf_string(PREVENT_IDLE_SLEEP)?;
    let why = cf_string(WHY).inspect_err(|_| {
        // SAFETY: made above and not used after.
        unsafe { CFRelease(kind) };
    })?;
    let mut id = 0;
    // SAFETY: both strings are live CFStrings and `id` is written on success.
    let result = unsafe { IOPMAssertionCreateWithName(kind, ASSERTION_ON, why, &mut id) };
    // SAFETY: both were created above and are not used after.
    unsafe {
        CFRelease(kind);
        CFRelease(why);
    }
    if result != 0 {
        return Err(io::Error::other(format!(
            "IOKit refused a power assertion ({result:#x})"
        )));
    }
    Ok(Lock { id })
}

// A refusal may be a passing one; asked again when the wish starts over.
pub fn hopeless(err: &Error) -> bool {
    err.kind() == io::ErrorKind::Unsupported
}

// Whether the screen is locked: the login session's dictionary carries
// CGSSessionScreenIsLocked only while it is. None outside a login session,
// where there is no dictionary.
pub async fn locked() -> Option<bool> {
    // SAFETY: takes nothing; the dictionary it returns is ours to release.
    let session = unsafe { CGSessionCopyCurrentDictionary() };
    if session.is_null() {
        return None;
    }
    let locked = cf_string(SCREEN_IS_LOCKED).ok().map(|key| {
        // SAFETY: `session` is a live CFDictionary and `key` a live
        // CFString; the value is borrowed from the dictionary, checked to
        // be a CFBoolean before it is read, and not kept.
        let locked = unsafe {
            let value = CFDictionaryGetValue(session, key);
            !value.is_null()
                && CFGetTypeID(value) == CFBooleanGetTypeID()
                && CFBooleanGetValue(value) != 0
        };
        // SAFETY: made above and not used after.
        unsafe { CFRelease(key) };
        locked
    });
    // SAFETY: copied above and not used after.
    unsafe { CFRelease(session) };
    locked
}

// How long since the last key, click or pointer move anywhere in this
// login session, in any app.
pub async fn idle() -> Option<Duration> {
    // SAFETY: plain values in, a number of seconds out.
    let seconds = unsafe { CGEventSourceSecondsSinceLastEventType(COMBINED_SESSION, ANY_INPUT) };
    (seconds.is_finite() && seconds >= 0.).then(|| Duration::from_secs_f64(seconds))
}

fn cf_string(text: &CStr) -> io::Result<CFStringRef> {
    // SAFETY: the text is NUL-terminated UTF-8; null means it failed.
    let string = unsafe { CFStringCreateWithCString(ptr::null(), text.as_ptr(), UTF8) };
    if string.is_null() {
        return Err(io::Error::other("could not make a CFString"));
    }
    Ok(string)
}

// IORegisterForSystemPower delivers its messages on a run loop, so a thread
// runs one for as long as the stream lives. Registered for power messages,
// kennel must answer the two that ask before sleep, or the Mac waits 30
// seconds for it; it never objects.
pub async fn wakes() -> Option<Boxed<()>> {
    let (woke, wakes) = async_channel::unbounded::<()>();
    let (started, answer) = async_channel::bounded::<Option<usize>>(1);
    let stop = Arc::new(AtomicBool::new(false));
    let stopped = stop.clone();
    thread::Builder::new()
        .name("kennel-wakes".into())
        .spawn(move || listen(woke, &started, &stopped))
        .ok()?;
    let run_loop = answer.recv().await.ok().flatten()?;
    let watch = Watch { run_loop, stop };
    // The stream owns the thread: dropping it stops the run loop.
    Some(
        wakes
            .map(move |()| {
                let _ = &watch;
            })
            .boxed(),
    )
}

struct Listener {
    // The root power domain's connection, which IOAllowPowerChange answers.
    root: AtomicU32,
    woke: async_channel::Sender<()>,
}

fn listen(
    woke: async_channel::Sender<()>,
    started: &async_channel::Sender<Option<usize>>,
    stop: &AtomicBool,
) {
    let listener = Box::into_raw(Box::new(Listener {
        root: AtomicU32::new(0),
        woke,
    }));
    let mut port = ptr::null_mut();
    let mut notifier: Port = 0;
    // SAFETY: the listener stays allocated until after the registration is
    // undone below; messages only arrive while the run loop runs.
    let root =
        unsafe { IORegisterForSystemPower(listener.cast(), &mut port, heard, &mut notifier) };
    if root == 0 {
        // SAFETY: made above, never shared.
        drop(unsafe { Box::from_raw(listener) });
        let _ = started.send_blocking(None);
        return;
    }
    // SAFETY: the listener is live; heard() reads it only from this thread.
    unsafe { (*listener).root.store(root, Ordering::Relaxed) };
    // SAFETY: the port and its source are live, and this thread's run loop
    // is its own. Watch holds a reference, so stopping it never reaches a
    // run loop that went with its thread.
    let run_loop = unsafe {
        let run_loop = CFRunLoopGetCurrent();
        CFRunLoopAddSource(
            run_loop,
            IONotificationPortGetRunLoopSource(port),
            kCFRunLoopDefaultMode,
        );
        CFRetain(run_loop);
        run_loop
    };
    let _ = started.send_blocking(Some(run_loop as usize));
    // A run that starts after Watch's CFRunLoopStop forgets it, so Watch
    // also sets `stop`, and each run lasts at most a minute: a stop that
    // came too early costs one minute at most. A run that finds nothing to
    // wait on returns at once, and would only spin.
    while !stop.load(Ordering::Acquire) {
        // SAFETY: runs this thread's own run loop.
        let result = unsafe { CFRunLoopRunInMode(kCFRunLoopDefaultMode, 60.0, 0) };
        if result == RUN_FINISHED {
            break;
        }
    }
    // SAFETY: undone once, in the order Apple's sample code does, after
    // which nothing calls heard() and the listener can go.
    unsafe {
        IODeregisterForSystemPower(&mut notifier);
        IOServiceClose(root);
        IONotificationPortDestroy(port);
        drop(Box::from_raw(listener));
    }
}

extern "C" fn heard(listener: *mut c_void, _: Port, message: u32, argument: *mut c_void) {
    // SAFETY: the refcon is the Listener listen() keeps alive while
    // registered.
    let listener = unsafe { &*listener.cast::<Listener>() };
    match message {
        CAN_SYSTEM_SLEEP | SYSTEM_WILL_SLEEP => {
            let root = listener.root.load(Ordering::Relaxed);
            // SAFETY: the argument is the notification id to answer.
            unsafe { IOAllowPowerChange(root, argument as isize) };
        }
        SYSTEM_HAS_POWERED_ON => {
            let _ = listener.woke.try_send(());
        }
        _ => {}
    }
}

// The listening thread's run loop, as a number so the stream is Send, and
// the flag that tells it to stop.
struct Watch {
    run_loop: usize,
    stop: Arc<AtomicBool>,
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        // SAFETY: CFRunLoopStop may be called from any thread, and the
        // reference listen() took keeps the run loop alive until released.
        unsafe {
            CFRunLoopStop(self.run_loop as *mut c_void);
            CFRelease(self.run_loop as *const c_void);
        }
    }
}

#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {
    fn IOPMAssertionCreateWithName(
        kind: CFStringRef,
        level: u32,
        name: CFStringRef,
        id: *mut u32,
    ) -> IOReturn;
    fn IOPMAssertionRelease(id: u32) -> IOReturn;
    fn IORegisterForSystemPower(
        refcon: *mut c_void,
        port: *mut *mut c_void,
        callback: extern "C" fn(*mut c_void, Port, u32, *mut c_void),
        notifier: *mut Port,
    ) -> Port;
    fn IODeregisterForSystemPower(notifier: *mut Port) -> IOReturn;
    fn IOAllowPowerChange(root: Port, notification: isize) -> IOReturn;
    fn IONotificationPortGetRunLoopSource(port: *mut c_void) -> *mut c_void;
    fn IONotificationPortDestroy(port: *mut c_void);
    fn IOServiceClose(connection: Port) -> IOReturn;
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGSessionCopyCurrentDictionary() -> *const c_void;
    fn CGEventSourceSecondsSinceLastEventType(state: i32, event: u32) -> f64;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    static kCFRunLoopDefaultMode: CFStringRef;
    fn CFStringCreateWithCString(
        allocator: *const c_void,
        text: *const c_char,
        encoding: u32,
    ) -> CFStringRef;
    fn CFRetain(object: *const c_void) -> *const c_void;
    fn CFRelease(object: *const c_void);
    fn CFDictionaryGetValue(dictionary: *const c_void, key: *const c_void) -> *const c_void;
    fn CFGetTypeID(object: *const c_void) -> usize;
    fn CFBooleanGetTypeID() -> usize;
    fn CFBooleanGetValue(boolean: *const c_void) -> u8;
    fn CFRunLoopGetCurrent() -> *mut c_void;
    fn CFRunLoopAddSource(run_loop: *mut c_void, source: *mut c_void, mode: CFStringRef);
    fn CFRunLoopRunInMode(mode: CFStringRef, seconds: f64, return_after_source: u8) -> i32;
    fn CFRunLoopStop(run_loop: *mut c_void);
}

#[cfg(test)]
mod tests {
    use futures_lite::future::block_on;

    // Only reads: no window, no event, nothing changed.
    #[test]
    fn the_mac_says_how_long_since_any_input() {
        let idle = block_on(super::idle()).expect("CoreGraphics answers in a login session");
        assert!(idle.as_secs() < 100 * 24 * 3600);
        // In a login session the lock is known, either way.
        if block_on(super::locked()).is_none() {
            eprintln!("no login session dictionary here");
        }
    }
}
