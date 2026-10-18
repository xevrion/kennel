//! Sleep. Not written for macOS yet; 3b, which has processes and the
//! machine, writes it: an IOKit power assertion keeps the machine awake, and
//! NSWorkspace's didWakeNotification says when it woke. Until then kennel
//! says once that it can't keep the machine awake, and a timer counts only
//! time awake.

use std::io;

use futures_lite::stream::Boxed;

// Never made: `inhibit` always fails for now.
pub enum Lock {}

pub type Error = io::Error;

pub async fn inhibit() -> Result<Lock, Error> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "keeping a Mac awake is not written yet",
    ))
}

pub fn hopeless(_: &Error) -> bool {
    true
}

pub async fn wakes() -> Option<Boxed<()>> {
    None
}
