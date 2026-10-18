//! The doorbell is a unix socket, `desktop.sock` in the state folder, as on
//! Linux. macOS limits a socket's path to 104 bytes; the default state folder
//! fits, and 3c adds a fallback in $TMPDIR for a long KENNEL_STATE_DIR.

pub use crate::platform::unix::{
    Stream, address, close, connect, listen, path_bytes, path_from_bytes,
};
