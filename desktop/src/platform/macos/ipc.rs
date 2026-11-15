//! The doorbell is a unix socket, `desktop.sock` in the state folder, as on
//! Linux. macOS limits a socket's path to 104 bytes; the default state folder
//! fits, and a long KENNEL_STATE_DIR moves the socket to the user's
//! temporary folder. Who rang is asked of the socket itself (getpeereid).

use std::ffi::OsString;
use std::os::fd::AsRawFd;
use std::os::unix::ffi::OsStringExt;
use std::path::{Path, PathBuf};

pub use crate::platform::unix::{Stream, close, connect, listen, path_bytes, path_from_bytes};
// Only the holder spike asks these so far.
#[cfg_attr(not(feature = "holder"), allow(unused_imports))]
pub use crate::platform::unix::private_place;

pub fn same_user(stream: &Stream) -> bool {
    let (mut uid, mut gid) = (0, 0);
    // SAFETY: the fd is the stream's own and open while it lives, and
    // getpeereid only writes the two ids it is given.
    let asked = unsafe { libc::getpeereid(stream.as_raw_fd(), &mut uid, &mut gid) };
    // SAFETY: getuid only reads the process's own user id.
    asked == 0 && uid == unsafe { libc::getuid() }
}

// A send of nothing fails once the other end has closed, and changes nothing
// for one still there. Rust ignores SIGPIPE, so a failure is only an error.
pub fn still_there(stream: &Stream) -> bool {
    // SAFETY: sends zero bytes from an empty, valid buffer.
    let sent = unsafe {
        libc::send(
            stream.as_raw_fd(),
            [0u8; 0].as_ptr().cast(),
            0,
            libc::MSG_DONTWAIT,
        )
    };
    sent == 0
}

// Only ever the folder confstr names, which is yours alone. A TMPDIR from
// the environment could name a folder others can open (`/tmp`), where they
// could reach the socket or put their own in its place.
pub fn address(dir: &Path) -> PathBuf {
    let tmp = user_temp_dir();
    // SAFETY: getuid only reads the process's own user id.
    let uid = unsafe { libc::getuid() };
    crate::platform::mac_socket(dir, tmp.as_deref(), uid)
}

// The per-user folder launchd sets TMPDIR from, asked for directly: a launch
// whose environment has no TMPDIR or another one (over ssh, `env -i`, some
// scripts) still finds the same socket. None when the system won't say.
fn user_temp_dir() -> Option<PathBuf> {
    let mut buf = vec![0u8; libc::PATH_MAX as usize];
    // SAFETY: confstr writes at most `buf.len()` bytes, its NUL included,
    // and returns the size the whole value needs.
    let len = unsafe {
        libc::confstr(
            libc::_CS_DARWIN_USER_TEMP_DIR,
            buf.as_mut_ptr().cast(),
            buf.len(),
        )
    };
    if len <= 1 || len > buf.len() {
        return None;
    }
    buf.truncate(len - 1);
    Some(PathBuf::from(OsString::from_vec(buf)))
}
