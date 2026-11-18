//! The doorbell is a unix socket, `desktop.sock` in the state folder, as on
//! Linux. macOS limits a socket's path to 104 bytes; the default state folder
//! fits, and a long KENNEL_STATE_DIR moves the socket to the user's
//! temporary folder. Who rang is asked of the socket itself (getpeereid,
//! LOCAL_PEERPID).

use std::ffi::OsString;
use std::os::fd::AsRawFd;
use std::os::unix::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::process;

use super::{memory, process as procs};
use crate::platform::Caller;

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

// Asks the socket which process connected (LOCAL_PEERPID), then libproc and
// KERN_PROCARGS2 about it. macOS keeps, for every process, the app that is
// responsible for it, which it asks for permissions by; a process a tab
// started stays kennel's however it was started and wherever its parents
// went (setsid, a double fork, `script`). That says something only while
// kennel is responsible for itself, as when opened from Finder or the Dock:
// started from a terminal, the terminal is responsible for kennel and for
// everything you run in it alike.
pub fn caller(stream: &Stream) -> Option<Caller> {
    let mut pid: libc::pid_t = 0;
    let mut len = std::mem::size_of::<libc::pid_t>() as libc::socklen_t;
    // SAFETY: the fd is the stream's own and open while it lives; pid and
    // len outlive the call.
    let asked = unsafe {
        libc::getsockopt(
            stream.as_raw_fd(),
            libc::SOL_LOCAL,
            libc::LOCAL_PEERPID,
            (&raw mut pid).cast(),
            &mut len,
        )
    };
    let pid = u32::try_from(pid)
        .ok()
        .filter(|&pid| asked == 0 && pid != 0)?;
    if memory::bsd_info(pid).is_none() {
        return Some(Caller {
            pid,
            ..Caller::default()
        });
    }
    let parent = |pid| memory::bsd_info(pid).map(|info| info.pbi_ppid);
    let env = procs::procargs(pid)
        .map(|buf| crate::platform::kennel_vars(crate::platform::mac_env(&buf).into_iter()))
        .unwrap_or_default();
    let ours = process::id();
    Some(Caller {
        pid,
        seen: true,
        ancestors: crate::platform::ancestors(pid, parent),
        env,
        held: responsible_for(pid) == Some(ours) && responsible_for(ours) == Some(ours),
        tab_root: None,
    })
}

unsafe extern "C" {
    // In libSystem since macOS 10.14, and what Activity Monitor and the
    // permission prompts go by. Not in Apple's headers; -1 for a pid it
    // can't look up.
    fn responsibility_get_pid_responsible_for_pid(pid: libc::pid_t) -> libc::pid_t;
}

fn responsible_for(pid: u32) -> Option<u32> {
    let pid = libc::pid_t::try_from(pid).ok()?;
    // SAFETY: only looks the pid up.
    let by = unsafe { responsibility_get_pid_responsible_for_pid(pid) };
    u32::try_from(by).ok().filter(|&by| by != 0)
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

pub fn address(dir: &Path) -> PathBuf {
    // SAFETY: getuid only reads the process's own user id.
    let uid = unsafe { libc::getuid() };
    let env_tmpdir = std::env::var_os("TMPDIR").map(PathBuf::from);
    crate::platform::mac_address(dir, user_temp_dir(), env_tmpdir, uid)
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

#[cfg(test)]
mod tests {
    use std::io::Read;
    use std::process::{Command, Stdio};

    use super::*;

    // Where the child below connects, which also tells it it is the child.
    const CONNECT: &str = "KENNEL_TEST_CONNECT";

    // Not a test of its own: this test binary run again as a program in a
    // tab, connecting and waiting until it is let go. macOS keeps its own
    // programs' environments (nc's, sh's) to themselves, so the child is
    // this binary, which is not one of them.
    #[test]
    #[ignore]
    fn child_that_connects() {
        if let Some(address) = std::env::var_os(CONNECT) {
            let mut stream = connect(Path::new(&address)).unwrap();
            let _ = stream.read(&mut [0; 1]);
        }
    }

    #[test]
    fn a_caller_is_known_by_its_parents_and_its_kennel_variables() {
        let tmp = tempfile::tempdir().unwrap();
        let address = tmp.path().join("t.sock");
        let listener = listen(&address).unwrap();
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "platform::macos::ipc::tests::child_that_connects",
            ])
            .args(["--ignored", "--test-threads=1"])
            .env(CONNECT, &address)
            .env("KENNEL", "1")
            .env("KENNEL_TAB_TOKEN", "c0ffee")
            .env("NOT_KENNELS", "x")
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let stream = listener.incoming().next().unwrap().unwrap();
        let caller = caller(&stream).unwrap();
        // The harness runs a test on a thread of the same process.
        assert_eq!(caller.pid, child.id());
        assert!(caller.seen);
        assert_eq!(caller.ancestors.first(), Some(&process::id()));
        assert!(
            caller
                .env
                .contains(&("KENNEL_TAB_TOKEN".into(), "c0ffee".into()))
        );
        assert!(
            caller
                .env
                .iter()
                .all(|(name, _)| name.starts_with("KENNEL"))
        );
        // This test is responsible for itself only when nothing macOS counts
        // started it, and then for the child too.
        let ours = process::id();
        assert_eq!(caller.held, responsible_for(ours) == Some(ours));
        assert_eq!(responsible_for(child.id()), responsible_for(ours));
        drop(stream);
        assert!(child.wait().unwrap().success());
    }
}
