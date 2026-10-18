//! Windows: not ported yet. The port adds one file per concern here, each
//! providing the items linux/ does.

compile_error!("kennel-desktop does not run on Windows yet: src/platform/windows is a stub");

pub const SYSTEM: super::System = super::System::Windows;
