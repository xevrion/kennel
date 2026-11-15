//! The doorbell is a unix socket, `desktop.sock` in the state folder. Who
//! rang is asked of the socket itself (SO_PEERCRED).

use std::os::fd::AsRawFd;

pub use crate::platform::unix::{
    Stream, address, close, connect, listen, path_bytes, path_from_bytes,
};
// Only the holder spike asks these so far.
#[cfg_attr(not(feature = "holder"), allow(unused_imports))]
pub use crate::platform::unix::private_place;

pub fn same_user(stream: &Stream) -> bool {
    // SAFETY: an all-zero ucred is valid, and getsockopt writes at most
    // `len` bytes into it.
    let mut cred: libc::ucred = unsafe { std::mem::zeroed() };
    let mut len = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
    // SAFETY: the fd is the stream's own and open while it lives; cred and
    // len outlive the call.
    let asked = unsafe {
        libc::getsockopt(
            stream.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_PEERCRED,
            (&raw mut cred).cast(),
            &mut len,
        )
    };
    // SAFETY: getuid only reads the process's own user id.
    asked == 0 && cred.uid == unsafe { libc::getuid() }
}

// A send of nothing fails with EPIPE once the other end has closed (the
// kernel checks the shutdown before it counts bytes), and changes nothing
// for one still there.
pub fn still_there(stream: &Stream) -> bool {
    // SAFETY: sends zero bytes from an empty, valid buffer.
    let sent = unsafe {
        libc::send(
            stream.as_raw_fd(),
            [0u8; 0].as_ptr().cast(),
            0,
            libc::MSG_DONTWAIT | libc::MSG_NOSIGNAL,
        )
    };
    sent == 0
}
