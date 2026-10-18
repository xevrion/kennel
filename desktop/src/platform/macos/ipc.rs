//! The doorbell is a unix socket, `desktop.sock` in the state folder, as on
//! Linux. macOS limits a socket's path to 104 bytes; the default state folder
//! fits, and a long KENNEL_STATE_DIR moves the socket to $TMPDIR.

use std::env;
use std::path::{Path, PathBuf};

pub use crate::platform::unix::{Stream, close, connect, listen, path_bytes, path_from_bytes};

pub fn address(dir: &Path) -> PathBuf {
    let tmp = env::var_os("TMPDIR").map(PathBuf::from);
    // SAFETY: getuid only reads the process's own user id.
    let uid = unsafe { libc::getuid() };
    crate::platform::mac_socket(dir, tmp.as_deref(), uid)
}
