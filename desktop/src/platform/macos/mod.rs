//! macOS, one file per concern. See ../mod.rs for what each provides, and
//! ../unix.rs for what macOS does the way Linux does.

pub mod clipboard;
pub mod env;
pub mod fonts;
pub mod input;
pub mod ipc;
pub mod memory;
pub mod notify;
pub mod power;
pub mod process;
pub mod time;
pub mod window;

pub const SYSTEM: super::System = super::System::Mac;
