//! What Linux and macOS do the same way: process groups and the signals that
//! stop them, the doorbell's unix socket, and the C library's clock.

use std::ffi::OsStr;
use std::fs;
use std::io;
use std::ops::{Deref, DerefMut};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::atomic::{AtomicI32, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use super::LocalTime;

// Process groups.

// A child that leads a process group of its own, whose id is the child's
// pid, so the group needs nothing kept beside the child.
pub struct Group {
    child: Child,
}

impl Deref for Group {
    type Target = Child;

    fn deref(&self) -> &Child {
        &self.child
    }
}

impl DerefMut for Group {
    fn deref_mut(&mut self) -> &mut Child {
        &mut self.child
    }
}

pub fn spawn_in_group(command: &mut Command) -> io::Result<Group> {
    command.process_group(0);
    command.spawn().map(|child| Group { child })
}

// A wrapper like npm's `codex` script, or `sh -c`, passes a kill to nobody,
// so killing only the child leaves the real work running. SIGTERM first so it
// can tidy up, SIGKILL once the child is gone or `grace` is up, then the
// child is reaped.
pub fn stop_group(group: &mut Group, grace: Duration) {
    let child = &mut group.child;
    let Ok(group) = i32::try_from(child.id()) else {
        let _ = child.kill();
        let _ = child.wait();
        return;
    };
    // SAFETY: killpg only sends a signal; the group is the child's own,
    // which its pid names while the child is not reaped yet.
    unsafe { libc::killpg(group, libc::SIGTERM) };
    let deadline = Instant::now() + grace;
    while Instant::now() < deadline && !matches!(child.try_wait(), Ok(Some(_))) {
        thread::sleep(Duration::from_millis(20));
    }
    // SAFETY: as above; a group keeps its id while anything in it lives.
    // Something in it that ignored SIGTERM, or outlived the child, goes now.
    unsafe { libc::killpg(group, libc::SIGKILL) };
    let _ = child.wait();
}

// The holder (holder/client.rs): a session of its own, so neither a closed
// terminal's hangup nor a signal to kennel's process group reaches it, and
// forked once more so that it is not kennel's child: launchd or init reaps
// it when it ends, not a kennel that may be gone. What is waited on here is
// the go-between, which ends at once.
#[cfg(feature = "holder")]
pub fn spawn_detached(command: &mut Command) -> io::Result<()> {
    // SAFETY: between fork and exec only setsid, fork and _exit run, which
    // are async-signal-safe.
    unsafe {
        command.pre_exec(|| {
            if libc::setsid() == -1 {
                return Err(io::Error::last_os_error());
            }
            match libc::fork() {
                -1 => Err(io::Error::last_os_error()),
                0 => Ok(()),
                _ => libc::_exit(0),
            }
        });
    }
    command.spawn()?.wait().map(drop)
}

// The process group stop_on_cancel names, once there is one.
static GROUP: AtomicI32 = AtomicI32::new(0);

// Being cancelled: the group goes, then this process. Only async-signal-safe
// calls here.
extern "C" fn cancelled(_: libc::c_int) {
    let group = GROUP.load(Ordering::Relaxed);
    // SAFETY: killpg and _exit are async-signal-safe.
    unsafe {
        if group > 0 {
            libc::killpg(group, libc::SIGKILL);
        }
        libc::_exit(0);
    }
}

pub fn exit_on_cancel() {
    for signal in [libc::SIGTERM, libc::SIGINT, libc::SIGHUP] {
        // SAFETY: the handler only makes async-signal-safe calls.
        unsafe {
            libc::signal(
                signal,
                cancelled as extern "C" fn(libc::c_int) as libc::sighandler_t,
            )
        };
    }
}

pub fn stop_on_cancel(group: &Group) {
    GROUP.store(group.child.id() as i32, Ordering::Relaxed);
}

// A tab's programs. The PTY's own search of PATH honours the exec bit and
// the tab's PATH, so a bare name is left to it, and the tab's processes need
// nothing held: closing the terminal hangs up its session, and the shell
// passes that on to its jobs.

pub enum Tree {}

pub fn program_path(_: &str, _: &[(String, String)]) -> Option<PathBuf> {
    None
}

pub fn hold_tree(_: u32, _: &str) -> Option<Tree> {
    None
}

// Waits for a tab's program to end and gives its exit code. The program is
// the first thing in its terminal, with no shell above it to `fg` it, so if
// it stops itself (claude takes ctrl+z as "suspend") its tab would freeze
// for good. It is continued at once instead, which makes ctrl+z there do
// nothing. A program a shell tab runs is the shell's to stop and resume.
pub fn wait_tab(child: &mut dyn portable_pty::Child, pid: Option<u32>) -> u32 {
    let Some(pid) = pid.and_then(|pid| libc::pid_t::try_from(pid).ok()) else {
        return child.wait().map_or(1, |status| status.exit_code());
    };
    loop {
        let mut status = 0;
        // SAFETY: waits on this process's own child, into a local.
        let got = unsafe { libc::waitpid(pid, &mut status, libc::WUNTRACED) };
        if got == -1 {
            if io::Error::last_os_error().kind() == io::ErrorKind::Interrupted {
                continue;
            }
            return 1;
        }
        if libc::WIFSTOPPED(status) {
            // The program leads its own group, which it may have stopped
            // whole.
            // SAFETY: a signal to the group of the child that just stopped.
            unsafe { libc::killpg(pid, libc::SIGCONT) };
            continue;
        }
        // As portable-pty counts it: a signal is 1.
        return if libc::WIFEXITED(status) {
            libc::WEXITSTATUS(status) as u32
        } else {
            1
        };
    }
}

// A script with `#!` and its exec bit runs as a program, by its name alone,
// and hears signals: what tests that stand one in for an agent need.
#[cfg(test)]
pub const RUNS_SCRIPTS: bool = true;
#[cfg(test)]
pub const PROGRAM_EXTENSION: &str = "";

// For tests that stand a script in for a program.
#[cfg(test)]
pub fn make_executable(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

// The doorbell's socket.

pub type Listener = UnixListener;
pub type Stream = UnixStream;

const SOCKET: &str = "desktop.sock";

// macOS moves it out of a folder whose path is too long (macos/ipc.rs).
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub fn address(dir: &Path) -> PathBuf {
    dir.join(SOCKET)
}

// Only the instance holding the lock listens, so any socket already there is
// a dead one.
pub fn listen(address: &Path) -> Option<Listener> {
    let _ = fs::remove_file(address);
    UnixListener::bind(address).ok()
}

pub fn connect(address: &Path) -> Option<Stream> {
    UnixStream::connect(address).ok()
}

pub fn close(address: &Path) {
    let _ = fs::remove_file(address);
}

// Whether the folder the socket is in is yours and closed to everyone
// else, so nobody else can connect to it or put a socket of their own there.
#[cfg_attr(not(feature = "holder"), allow(dead_code))]
pub fn private_place(address: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    let Some(folder) = address.parent() else {
        return false;
    };
    // SAFETY: getuid only reads the process's own user id.
    let uid = unsafe { libc::getuid() };
    fs::metadata(folder).is_ok_and(|m| m.is_dir() && m.uid() == uid && m.mode() & 0o077 == 0)
}

// A path is bytes here, and crosses the socket as they are.
pub fn path_bytes(path: &Path) -> &[u8] {
    path.as_os_str().as_bytes()
}

pub fn path_from_bytes(bytes: &[u8]) -> Option<PathBuf> {
    Some(PathBuf::from(OsStr::from_bytes(bytes)))
}

// The CPU time this process has used, user and system, as the C library
// counts it.

pub fn cpu_time() -> Option<Duration> {
    // SAFETY: an all-zero rusage is valid, and getrusage only writes the one
    // it is given.
    let mut usage: libc::rusage = unsafe { std::mem::zeroed() };
    if unsafe { libc::getrusage(libc::RUSAGE_SELF, &mut usage) } != 0 {
        return None;
    }
    let time = |t: libc::timeval| {
        let secs = u64::try_from(t.tv_sec).ok()?;
        let micros = u64::try_from(t.tv_usec).ok()?;
        Some(Duration::from_secs(secs) + Duration::from_micros(micros))
    };
    Some(time(usage.ru_utime)? + time(usage.ru_stime)?)
}

// The local wall clock, by the C library's time zone rules.

pub fn local(unix: i64) -> Option<LocalTime> {
    let time: libc::time_t = unix;
    // SAFETY: localtime_r only writes the tm it is given, and both pointers
    // live for the call.
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    let done = unsafe { libc::localtime_r(&time, &mut tm) };
    (!done.is_null()).then_some(LocalTime {
        year: tm.tm_year + 1900,
        month: tm.tm_mon + 1,
        day: tm.tm_mday,
        hour: tm.tm_hour,
        minute: tm.tm_min,
        weekday: tm.tm_wday,
        day_of_year: tm.tm_yday,
    })
}

pub fn to_unix(year: i32, month: i32, day: i32, hour: i32, minute: i32) -> Option<i64> {
    // SAFETY: mktime reads and normalizes the tm it is given.
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    tm.tm_year = year - 1900;
    tm.tm_mon = month - 1;
    tm.tm_mday = day;
    tm.tm_hour = hour;
    tm.tm_min = minute;
    tm.tm_isdst = -1;
    let at = unsafe { libc::mktime(&mut tm) };
    (at != -1).then_some(at)
}

// Both keep the tz database here.
pub fn zone(name: &str) -> Option<super::Zone> {
    if !super::zone::valid_name(name) {
        return None;
    }
    let bytes = fs::read(Path::new("/usr/share/zoneinfo").join(name)).ok()?;
    super::Zone::from_tzif(&bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use portable_pty::{CommandBuilder, PtySize, native_pty_system};
    use std::sync::mpsc;

    #[test]
    fn a_tab_program_that_stops_itself_is_continued() {
        let pty = native_pty_system().openpty(PtySize::default()).unwrap();
        let mut command = CommandBuilder::new("sh");
        command.args(["-c", "kill -STOP $$; exit 7"]);
        let mut child = pty.slave.spawn_command(command).unwrap();
        let pid = child.process_id();
        let (done, code) = mpsc::channel();
        thread::spawn(move || done.send(wait_tab(&mut *child, pid)));
        // Stopped for good, this would never answer.
        assert_eq!(code.recv_timeout(Duration::from_secs(10)), Ok(7));
    }

    // An interactive sh in a terminal of its own runs `sleep 30`, which gets
    // the terminal while it runs, and gives it back at ctrl+c.
    #[test]
    fn a_shell_tab_names_the_command_that_has_its_terminal() {
        use std::io::{Read, Write};
        let home = tempfile::tempdir().unwrap();
        let pty = native_pty_system().openpty(PtySize::default()).unwrap();
        let mut command = CommandBuilder::new("sh");
        command.arg("-i");
        command.env("HOME", home.path());
        command.env("ENV", "");
        command.env_remove("BASH_ENV");
        let mut child = pty.slave.spawn_command(command).unwrap();
        let pid = child.process_id().unwrap();
        let mut reader = pty.master.try_clone_reader().unwrap();
        thread::spawn(move || {
            let mut buf = [0u8; 4096];
            while reader.read(&mut buf).is_ok_and(|n| n > 0) {}
        });
        let mut writer = pty.master.take_writer().unwrap();
        let foreground = super::super::process::foreground;
        let until = |want: &dyn Fn(&Option<Vec<String>>) -> bool| {
            let end = Instant::now() + Duration::from_secs(10);
            loop {
                let read = foreground(pid);
                if want(&read) || Instant::now() > end {
                    return read;
                }
                thread::sleep(Duration::from_millis(20));
            }
        };
        assert_eq!(until(&|read| read.is_none()), None);
        writer.write_all(b"sleep 30\n").unwrap();
        let running = until(&|read| read.is_some());
        assert_eq!(running, Some(vec!["sleep".to_string(), "30".to_string()]));
        writer.write_all(b"\x03").unwrap();
        assert_eq!(until(&|read| read.is_none()), None);
        writer.write_all(b"exit\n").unwrap();
        let _ = child.wait();
    }

    #[test]
    fn a_socket_is_private_only_in_a_folder_closed_to_others() {
        use std::os::unix::fs::PermissionsExt;
        let tmp = tempfile::tempdir().unwrap();
        let socket = tmp.path().join("desktop.sock");
        let mode = |mode| fs::set_permissions(tmp.path(), fs::Permissions::from_mode(mode));
        mode(0o700).unwrap();
        assert!(private_place(&socket));
        // Such as `/tmp`, or a folder a group shares.
        for open in [0o755, 0o770, 0o1777] {
            mode(open).unwrap();
            assert!(!private_place(&socket), "{open:o}");
        }
        assert!(!private_place(
            &tmp.path().join("gone").join("desktop.sock")
        ));
        assert!(!private_place(Path::new("desktop.sock")));
        mode(0o700).unwrap();
    }

    #[test]
    fn the_doorbell_hears_its_own_user() {
        let tmp = tempfile::tempdir().unwrap();
        let address = tmp.path().join("desktop.sock");
        let listener = listen(&address).unwrap();
        let _caller = connect(&address).unwrap();
        let (heard, _) = listener.accept().unwrap();
        assert!(super::super::ipc::same_user(&heard));
    }
}
