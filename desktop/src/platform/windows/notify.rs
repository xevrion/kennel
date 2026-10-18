//! Desktop notifications. 3e shows them as toasts through gpui's system
//! notifications, a tag per tab; until then there is nothing to connect to,
//! so kennel shows none and the rest of the app carries on without them.
//!
//! gpui shows and dismisses those only through the App on the main thread,
//! while `close` runs on a background thread. So 3e's `connect` spawns a
//! foreground task with the `cx` it is given, and `Bus` is a `Send` handle
//! to it, an `async_channel::Sender` of what to show or dismiss, say.

use std::io;

use futures_lite::stream::Empty;
use gpui_kit::AsyncApp;

use crate::platform::Heard;

// Never made: `connect` always fails for now.
#[derive(Clone, Debug)]
pub enum Bus {}

// Nothing is ever heard.
#[derive(Debug)]
pub enum Signal {}

fn missing() -> io::Error {
    io::Error::new(
        io::ErrorKind::Unsupported,
        "notifications are not written for Windows yet",
    )
}

pub async fn connect(_: &AsyncApp) -> io::Result<Bus> {
    Err(missing())
}

pub async fn show(bus: &Bus, _: u32, _: &str, _: &str) -> io::Result<u32> {
    match *bus {}
}

pub async fn show_with_quit(bus: &Bus, _: u32, _: &str, _: &str) -> io::Result<u32> {
    match *bus {}
}

pub async fn close(bus: &Bus, _: u32) -> io::Result<()> {
    match *bus {}
}

pub async fn signals(bus: &Bus) -> io::Result<Empty<io::Result<Signal>>> {
    match *bus {}
}

pub fn heard(signal: &Signal) -> Option<Heard> {
    match *signal {}
}
