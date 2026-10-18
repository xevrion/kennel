//! macOS: not ported yet. The port adds one file per concern here, each
//! providing the items linux/ does, and uses ../unix.rs where macOS behaves
//! like Linux.

compile_error!("kennel-desktop does not run on macOS yet: src/platform/macos is a stub");

pub const SYSTEM: super::System = super::System::Mac;
