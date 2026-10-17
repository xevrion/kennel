//! The doorbell is a unix socket, `desktop.sock` in the state folder.

pub use crate::platform::unix::{
    Stream, address, close, connect, listen, path_bytes, path_from_bytes,
};
