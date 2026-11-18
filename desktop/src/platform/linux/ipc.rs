//! The doorbell is a unix socket, `desktop.sock` in the state folder. Who
//! rang is asked of the socket itself (SO_PEERCRED), and then of `/proc`.

use std::fs;
use std::os::fd::AsRawFd;
use std::path::Path;
use std::sync::OnceLock;

use crate::platform::Caller;
use crate::platform::unix::Listener;
pub use crate::platform::unix::{Stream, address, close, connect, path_bytes, path_from_bytes};
// Only the holder spike asks these so far.
#[cfg_attr(not(feature = "holder"), allow(unused_imports))]
pub use crate::platform::unix::private_place;

// The cgroup kennel has to itself, noted as it starts listening, while its
// parent is still the one that started it (see caller).
static OWN_GROUP: OnceLock<Option<String>> = OnceLock::new();

pub fn listen(address: &Path) -> Option<Listener> {
    OWN_GROUP.get_or_init(|| {
        let parent = std::os::unix::process::parent_id();
        crate::platform::own_cgroup(
            fs::read_to_string("/proc/self/cgroup").ok().as_deref(),
            fs::read_to_string(format!("/proc/{parent}/cgroup"))
                .ok()
                .as_deref(),
        )
    });
    crate::platform::unix::listen(address)
}

fn peer(stream: &Stream) -> Option<libc::ucred> {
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
    (asked == 0).then_some(cred)
}

pub fn same_user(stream: &Stream) -> bool {
    // SAFETY: getuid only reads the process's own user id.
    peer(stream).is_some_and(|cred| cred.uid == unsafe { libc::getuid() })
}

// The process that connected, from SO_PEERCRED, then its parents, its
// KENNEL variables (`environ`, which holds what it started with) and its
// cgroup from /proc. Every process a tab starts stays in kennel's cgroup
// whatever its parents do, unless it moves itself into another one, and a
// desktop that starts apps in a cgroup each (systemd's app scopes, as GNOME
// and KDE do) gives kennel one of its own. Started from a terminal, kennel
// shares the terminal's, and so does everything you run there: then the
// cgroup says nothing, which kennel knows from its parent being in it too.
pub fn caller(stream: &Stream) -> Option<Caller> {
    let pid = u32::try_from(peer(stream)?.pid)
        .ok()
        .filter(|&pid| pid != 0)?;
    if !Path::new(&format!("/proc/{pid}")).exists() {
        return Some(Caller {
            pid,
            ..Caller::default()
        });
    }
    let env = fs::read(format!("/proc/{pid}/environ"))
        .map(|environ| crate::platform::kennel_vars(environ.split(|&b| b == 0)))
        .unwrap_or_default();
    let group = fs::read_to_string(format!("/proc/{pid}/cgroup")).ok();
    let held = matches!(
        (OWN_GROUP.get(), group),
        (Some(Some(own)), Some(theirs)) if *own == theirs
    );
    let parent_of = |pid: u32| parent(&fs::read_to_string(format!("/proc/{pid}/status")).ok()?);
    Some(Caller {
        pid,
        seen: true,
        ancestors: crate::platform::ancestors(pid, parent_of),
        env,
        held,
        tab_root: None,
    })
}

// The PPid line of /proc/PID/status.
fn parent(status: &str) -> Option<u32> {
    status
        .lines()
        .find_map(|line| line.strip_prefix("PPid:"))?
        .trim()
        .parse()
        .ok()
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

#[cfg(test)]
mod tests {
    use std::io::Read;
    use std::process::{Command, Stdio};

    use super::*;

    // Where the child below connects, which also tells it it is the child.
    const CONNECT: &str = "KENNEL_TEST_CONNECT";

    // Not a test of its own: this test binary run again as a program in a
    // tab, connecting and waiting until it is let go.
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
                "platform::linux::ipc::tests::child_that_connects",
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
        assert_eq!(caller.pid, child.id());
        assert!(caller.seen);
        assert_eq!(caller.ancestors.first(), Some(&std::process::id()));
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
        drop(stream);
        assert!(child.wait().unwrap().success());
    }
}
