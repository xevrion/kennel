//! Linux, one file per concern. See ../mod.rs for what each provides.

pub mod clipboard;
pub mod ipc;
pub mod memory;
pub mod notify;
pub mod process;
pub mod window;

pub const SYSTEM: super::System = super::System::Linux;
