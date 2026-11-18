//! Sleep. SetThreadExecutionState keeps the machine from sleeping on its
//! own while an agent works: ES_SYSTEM_REQUIRED without ES_DISPLAY_REQUIRED,
//! so the screen still turns off and locks, and closing the lid or choosing
//! sleep still sleeps. `powercfg /requests` lists kennel-desktop.exe under
//! SYSTEM while it holds it. A suspend and resume notification says when the
//! machine wakes, with no window needed.

use std::ffi::c_void;
use std::io;
use std::ptr;
use std::thread;

use futures_lite::StreamExt;
use futures_lite::stream::Boxed;
use windows_sys::Win32::System::Power::{
    DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS, ES_CONTINUOUS, ES_SYSTEM_REQUIRED,
    PowerRegisterSuspendResumeNotification, PowerUnregisterSuspendResumeNotification,
    SetThreadExecutionState,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{DEVICE_NOTIFY_CALLBACK, PBT_APMRESUMEAUTOMATIC};

// The state belongs to the thread that set it and ends with that thread, so
// a thread of its own holds it and outlives whichever task asked: dropping
// the Lock closes `release`, and the thread clears the state and ends.
pub struct Lock {
    _release: async_channel::Sender<()>,
}

pub type Error = io::Error;

pub async fn inhibit() -> Result<Lock, Error> {
    let (release, released) = async_channel::bounded::<()>(1);
    let (answer, answered) = async_channel::bounded::<bool>(1);
    thread::Builder::new()
        .name("kennel-awake".into())
        .spawn(move || {
            // SAFETY: SetThreadExecutionState only changes this thread's
            // state; it returns 0 when it fails.
            let held = unsafe { SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED) } != 0;
            let _ = answer.send_blocking(held);
            if held {
                // Nothing is ever sent: this returns once the Lock drops.
                let _ = released.recv_blocking();
                // SAFETY: as above.
                unsafe { SetThreadExecutionState(ES_CONTINUOUS) };
            }
        })?;
    match answered.recv().await {
        Ok(true) => Ok(Lock { _release: release }),
        _ => Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "Windows refused to keep the machine awake",
        )),
    }
}

// SetThreadExecutionState has no reason to refuse twice. A thread that
// could not start may be a passing shortage, asked again when the wish
// starts over.
pub fn hopeless(err: &Error) -> bool {
    err.kind() == io::ErrorKind::Unsupported
}

// Whether the screen is locked. Not read on Windows yet, so being away is
// only the time without a key or a click in kennel.
pub async fn locked() -> Option<bool> {
    None
}

// How long since the last key or pointer input in any app. Not read here
// yet, so being away is only the time without a key or a click in kennel.
pub async fn idle() -> Option<std::time::Duration> {
    None
}

// Windows calls `resumed` on a thread of its own for each suspend and
// resume. PBT_APMRESUMEAUTOMATIC comes with every wake, whether or not
// someone is at the keyboard.
pub async fn wakes() -> Option<Boxed<()>> {
    let (woke, wakes) = async_channel::unbounded::<()>();
    let context = Box::into_raw(Box::new(woke));
    let parameters = Box::into_raw(Box::new(DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS {
        Callback: Some(resumed),
        Context: context.cast(),
    }));
    let mut registration = ptr::null_mut();
    // SAFETY: with DEVICE_NOTIFY_CALLBACK the recipient is the parameters,
    // which stay allocated from here on.
    let failed = unsafe {
        PowerRegisterSuspendResumeNotification(
            DEVICE_NOTIFY_CALLBACK,
            parameters.cast(),
            &mut registration,
        )
    } != 0;
    if failed {
        // SAFETY: both were made by Box::into_raw above, and nothing was
        // registered to read them.
        unsafe {
            drop(Box::from_raw(parameters));
            drop(Box::from_raw(context));
        }
        return None;
    }
    // Once registered, the parameters and the Sender are never freed:
    // Windows doesn't say that undoing the registration waits for a call
    // already running on another thread, and they are a few hundred bytes
    // each time kennel starts listening (when a tab's resume is armed).
    let watch = Watch {
        registration: registration as usize,
    };
    // The stream owns the registration: dropping it unregisters.
    Some(
        wakes
            .map(move |()| {
                let _ = &watch;
            })
            .boxed(),
    )
}

unsafe extern "system" fn resumed(context: *const c_void, kind: u32, _: *const c_void) -> u32 {
    if kind == PBT_APMRESUMEAUTOMATIC {
        // SAFETY: the context is the Sender wakes() boxed, which is never
        // freed once registered.
        let woke = unsafe { &*context.cast::<async_channel::Sender<()>>() };
        let _ = woke.try_send(());
    }
    0
}

// A registration, as a number so the stream is Send.
struct Watch {
    registration: usize,
}

impl Drop for Watch {
    fn drop(&mut self) {
        // SAFETY: the registration is undone once, here.
        unsafe { PowerUnregisterSuspendResumeNotification(self.registration as _) };
    }
}
