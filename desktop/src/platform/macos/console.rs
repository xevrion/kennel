//! Nothing to do, as on Linux: the app writes to the terminal it was started
//! from, if any, and sh finds programs on PATH by name.

use std::path::PathBuf;

use crate::platform::Bridge;

pub fn attach_parent_console() {}

pub const BRIDGE: Bridge = Bridge::Quoted;

pub fn program(name: &str) -> PathBuf {
    PathBuf::from(name)
}
