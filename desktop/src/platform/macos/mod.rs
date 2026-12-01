//! macOS, one file per concern. See ../mod.rs for what each provides, and
//! ../unix.rs for what macOS does the way Linux does.

pub mod alert;
pub mod clipboard;
pub mod console;
pub mod env;
pub mod files;
pub mod fonts;
pub mod input;
pub mod ipc;
pub mod memory;
pub mod motion;
pub mod notify;
mod objc;
pub mod power;
pub mod process;
pub mod time;
pub mod window;

pub const SYSTEM: super::System = super::System::Mac;
