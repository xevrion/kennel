//! Process groups and signals as on any unix. macOS has no PR_SET_PDEATHSIG,
//! and its folder for a process comes from libproc, not /proc.

use std::env;
use std::ffi::{OsStr, c_int};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{self, Command};
use std::{mem, ptr};

use crate::platform::{Ended, Running, ports, tree};

#[cfg(feature = "holder")]
pub use crate::platform::unix::spawn_detached;
#[cfg(test)]
pub use crate::platform::unix::{PROGRAM_EXTENSION, RUNS_SCRIPTS, make_executable};
pub use crate::platform::unix::{
    Tree, exit_on_cancel, hold_tree, program_path, spawn_in_group, stop_group, stop_on_cancel,
    wait_tab,
};

// `sh -c line`, as on Linux, and dying with the bridge as there, along with
// what it started: a watcher stands in for Linux's PR_SET_PDEATHSIG (see
// linux/process.rs for why).
pub fn status_line_command(line: &str) -> Command {
    let bridge = process::id() as libc::pid_t;
    // Counted before the fork, since sysconf isn't async-signal-safe.
    // SAFETY: sysconf only reads a limit.
    let files = unsafe { libc::sysconf(libc::_SC_OPEN_MAX) }.clamp(3, MOST_FILES) as libc::c_int;
    let mut command = Command::new("sh");
    // SAFETY: between fork and exec this calls getpid, fork, waitpid,
    // close, kqueue, kevent, kill and _exit, and reads errno. kqueue and
    // kevent are plain system calls. fork is the one POSIX no longer lists
    // as async-signal-safe, because it runs atfork handlers; it is assumed
    // safe here because the bridge registers none of its own and, when it
    // starts sh, has at most one other thread, which is done reading its
    // input.
    unsafe {
        command.pre_exec(move || {
            watch(bridge, files);
            Ok(())
        });
    }
    command.args(["-c", line]);
    command
}

// The most files a watcher closes: past the usual limits, short of a
// raised one that would take long to walk.
const MOST_FILES: libc::c_long = 65536;

fn interrupted() -> bool {
    // SAFETY: reads this thread's errno.
    unsafe { *libc::__error() == libc::EINTR }
}

// Starts a watcher for the process about to become sh, which ends sh and
// everything it started once the bridge is gone (or was already), and ends
// itself once sh is. The watcher is a grandchild that launchd adopts, so it
// is no child of your command's, which a command that waits for all its
// children would wait on. Without a fork, sh simply runs unwatched.
//
// SAFETY: only the calls status_line_command lists.
unsafe fn watch(bridge: libc::pid_t, files: libc::c_int) {
    unsafe {
        let shell = libc::getpid();
        let middle = libc::fork();
        if middle < 0 {
            return;
        }
        if middle > 0 {
            while libc::waitpid(middle, ptr::null_mut(), 0) < 0 && interrupted() {}
            return;
        }
        // The middle process: starts the watcher and leaves it to launchd.
        if libc::fork() != 0 {
            libc::_exit(0);
        }
        // A pipe the watcher kept open would keep your command's input or
        // output from ever ending.
        for fd in 0..files {
            libc::close(fd);
        }
        let queue = libc::kqueue();
        if queue < 0 {
            libc::_exit(0);
        }
        let exit_of = |pid: libc::pid_t| libc::kevent {
            ident: pid as libc::uintptr_t,
            filter: libc::EVFILT_PROC,
            flags: libc::EV_ADD | libc::EV_ONESHOT,
            fflags: libc::NOTE_EXIT,
            data: 0,
            udata: ptr::null_mut(),
        };
        let changes = [exit_of(bridge), exit_of(shell)];
        let mut heard: libc::kevent = mem::zeroed();
        // A bridge gone before this asks comes back as an error about it.
        // Adding the same events again after a signal changes nothing.
        let got = loop {
            let got = libc::kevent(queue, changes.as_ptr(), 2, &mut heard, 1, ptr::null());
            if got >= 0 || !interrupted() {
                break got;
            }
        };
        if got == 1 && heard.ident == bridge as libc::uintptr_t {
            // sh leads a process group of its own (spawn_in_group), so this
            // ends everything it started too, the watcher included.
            libc::kill(-shell, libc::SIGKILL);
        }
        libc::_exit(0);
    }
}

pub fn exe_path() -> Option<PathBuf> {
    env::current_exe().ok()
}

// PROC_PIDVNODEPATHINFO: the process's current and root folders, as paths.
// Allowed for the user's own processes.
pub fn cwd(pid: u32) -> Option<PathBuf> {
    let pid = c_int::try_from(pid).ok()?;
    // SAFETY: an all-zero proc_vnodepathinfo is valid, and the pointer and
    // size describe it.
    let mut info: libc::proc_vnodepathinfo = unsafe { mem::zeroed() };
    let size = mem::size_of_val(&info) as c_int;
    let read = unsafe {
        libc::proc_pidinfo(
            pid,
            libc::PROC_PIDVNODEPATHINFO,
            0,
            std::ptr::from_mut(&mut info).cast(),
            size,
        )
    };
    if read != size {
        return None;
    }
    // vip_path is MAXPATHLEN chars, NUL-terminated, kept as rows of 32.
    let path: Vec<u8> = (info.pvi_cdir.vip_path.as_flattened().iter())
        .take_while(|&&c| c != 0)
        .map(|&c| c as u8)
        .collect();
    (!path.is_empty()).then(|| PathBuf::from(OsStr::from_bytes(&path)))
}

// The files the processes in a tab's tree hold open, from libproc: each
// one's descriptors (PROC_PIDLISTFDS), and for each that is a file its path
// (PROC_PIDFDVNODEPATHINFO). Allowed for the user's own processes.
pub fn open_files(pid: u32) -> Option<Vec<PathBuf>> {
    let pids = super::memory::tab_tree(pid);
    if pids.is_empty() {
        return None;
    }
    Some(pids.into_iter().flat_map(files_of).collect())
}

// struct vnode_fdinfowithpath from sys/proc_info.h, which libc leaves out:
// a proc_fileinfo (open flags, status, offset, type, guard flags), then the
// vnode and its path.
#[repr(C)]
struct VnodeWithPath {
    open_flags: u32,
    status: u32,
    offset: i64,
    kind: i32,
    guard_flags: u32,
    path: libc::vnode_info_path,
}

const PROC_PIDFDVNODEPATHINFO: c_int = 2;

fn files_of(pid: u32) -> Vec<PathBuf> {
    let Ok(pid) = c_int::try_from(pid) else {
        return Vec::new();
    };
    let fds = fds_of(pid);
    fds.iter()
        .filter(|fd| fd.proc_fdtype == libc::PROX_FDTYPE_VNODE as u32)
        .filter_map(|fd| {
            // SAFETY: an all-zero VnodeWithPath is valid, and the pointer
            // and size describe it.
            let mut info: VnodeWithPath = unsafe { mem::zeroed() };
            let size = mem::size_of_val(&info) as c_int;
            let read = unsafe {
                libc::proc_pidfdinfo(
                    pid,
                    fd.proc_fd,
                    PROC_PIDFDVNODEPATHINFO,
                    ptr::from_mut(&mut info).cast(),
                    size,
                )
            };
            if read != size {
                return None;
            }
            let path: Vec<u8> = (info.path.vip_path.as_flattened().iter())
                .take_while(|&&c| c != 0)
                .map(|&c| c as u8)
                .collect();
            (!path.is_empty()).then(|| PathBuf::from(OsStr::from_bytes(&path)))
        })
        .collect()
}

// A process's descriptors (PROC_PIDLISTFDS), none when it is gone.
fn fds_of(pid: c_int) -> Vec<libc::proc_fdinfo> {
    // SAFETY: a null buffer asks only for the size the list needs.
    let room = unsafe { libc::proc_pidinfo(pid, libc::PROC_PIDLISTFDS, 0, ptr::null_mut(), 0) };
    let Ok(room) = usize::try_from(room) else {
        return Vec::new();
    };
    // Room for a few more, opened since the size was read.
    let count = room / mem::size_of::<libc::proc_fdinfo>() + 16;
    let empty = libc::proc_fdinfo {
        proc_fd: 0,
        proc_fdtype: 0,
    };
    let mut fds = vec![empty; count];
    let bytes = mem::size_of_val(fds.as_slice()) as c_int;
    // SAFETY: the buffer is `bytes` long.
    let read = unsafe {
        libc::proc_pidinfo(
            pid,
            libc::PROC_PIDLISTFDS,
            0,
            fds.as_mut_ptr().cast(),
            bytes,
        )
    };
    let Ok(read) = usize::try_from(read) else {
        return Vec::new();
    };
    fds.truncate(read / mem::size_of::<libc::proc_fdinfo>());
    fds
}

// The ports each tab's processes listen on, from libproc: each socket
// descriptor's socket_fdinfo (PROC_PIDFDSOCKETINFO). Allowed for the
// user's own processes.
pub fn listening(roots: &[u32]) -> Vec<Option<Vec<u16>>> {
    super::memory::tab_trees(roots)
        .into_iter()
        .map(|pids| (!pids.is_empty()).then(|| pids.into_iter().flat_map(ports_of).collect()))
        .collect()
}

// struct socket_fdinfo from sys/proc_info.h, which libc leaves out, kept
// to the fields read here: a proc_fileinfo and a socket_info, whose
// soi_kind says which member of its soi_proto union is filled in, and for
// SOCKINFO_TCP that union's tcp_sockinfo starts with an in_sockinfo
// (foreign port, local port, ...) and then the TCP state. The offsets are
// the header's (a test checks them); the tail is the rest of the union,
// which its unix socket member makes the largest.
#[repr(C)]
struct SocketFdInfo {
    head: [u64; 32],
    kind: i32,
    reserved: u32,
    foreign_port: i32,
    local_port: i32,
    in_rest: [u64; 9],
    state: i32,
    tail: [u8; 444],
}

const PROC_PIDFDSOCKETINFO: c_int = 3;

fn ports_of(pid: u32) -> Vec<u16> {
    let Ok(pid) = c_int::try_from(pid) else {
        return Vec::new();
    };
    fds_of(pid)
        .iter()
        .filter(|fd| fd.proc_fdtype == libc::PROX_FDTYPE_SOCKET as u32)
        .filter_map(|fd| {
            // SAFETY: an all-zero SocketFdInfo is valid, and the pointer
            // and size describe it.
            let mut info: SocketFdInfo = unsafe { mem::zeroed() };
            let size = mem::size_of_val(&info) as c_int;
            let read = unsafe {
                libc::proc_pidfdinfo(
                    pid,
                    fd.proc_fd,
                    PROC_PIDFDSOCKETINFO,
                    ptr::from_mut(&mut info).cast(),
                    size,
                )
            };
            if read != size {
                return None;
            }
            ports::mac_listening(info.kind, info.state, info.local_port)
        })
        .collect()
}

// The user's own processes, from libproc: each one's parent and name from
// proc_bsdinfo, its command line from KERN_PROCARGS2, its folder as cwd()
// reads it.
pub fn running() -> Option<Vec<Running>> {
    // SAFETY: getuid only returns a number.
    let uid = unsafe { libc::getuid() };
    let pids = all_pids()?;
    let mut buf = vec![0u8; arg_max().unwrap_or(0)];
    let running = pids
        .into_iter()
        .filter_map(|pid| {
            let info = super::memory::bsd_info(pid)?;
            (info.pbi_uid == uid).then(|| Running {
                pid,
                ppid: info.pbi_ppid,
                name: c_text(&info.pbi_name)
                    .filter(|name| !name.is_empty())
                    .or_else(|| c_text(&info.pbi_comm))
                    .unwrap_or_default(),
                args: args(pid, &mut buf),
                cwd: cwd(pid),
            })
        })
        .collect();
    Some(running)
}

// The command line of what runs in the foreground of the tab's terminal
// in place of its program (tree::foreground), from KERN_PROCARGS2. None
// while the tab's program has the terminal, or where it can't be read.
pub fn foreground(pid: u32) -> Option<Vec<String>> {
    let leader = tree::foreground(pid, super::memory::stat, || super::memory::tab_tree(pid))?;
    let mut buf = vec![0u8; arg_max()?];
    args(leader, &mut buf).filter(|args| !args.is_empty())
}

fn c_text(chars: &[libc::c_char]) -> Option<String> {
    let bytes: Vec<u8> = chars
        .iter()
        .take_while(|&&c| c != 0)
        .map(|&c| c as u8)
        .collect();
    String::from_utf8(bytes).ok()
}

// Every pid there is. The count comes back as pids, and a buffer that
// filled up may have left some out, so it grows until one doesn't.
fn all_pids() -> Option<Vec<u32>> {
    let mut room = 1024;
    loop {
        let mut pids = vec![0 as libc::pid_t; room];
        let bytes = mem::size_of_val(pids.as_slice()) as c_int;
        // SAFETY: the buffer is `bytes` long.
        let count = unsafe { libc::proc_listallpids(pids.as_mut_ptr().cast(), bytes) };
        let count = usize::try_from(count).ok().filter(|&n| n > 0)?;
        if count >= room && room < 256 * 1024 {
            room *= 4;
            continue;
        }
        return Some(
            pids.into_iter()
                .take(count)
                .filter_map(|pid| u32::try_from(pid).ok().filter(|&pid| pid != 0))
                .collect(),
        );
    }
}

// The most a command line and its environment take, which KERN_PROCARGS2
// needs room for.
fn arg_max() -> Option<usize> {
    let mut max: c_int = 0;
    let mut size = mem::size_of_val(&max);
    let mut name = [libc::CTL_KERN, libc::KERN_ARGMAX];
    // SAFETY: `max` is `size` bytes, and nothing is written to the kernel.
    let read = unsafe {
        libc::sysctl(
            name.as_mut_ptr(),
            2,
            ptr::from_mut(&mut max).cast(),
            &mut size,
            ptr::null_mut(),
            0,
        )
    };
    if read != 0 {
        return None;
    }
    usize::try_from(max).ok().filter(|&max| max > 0)
}

// A process's command line, read into `buf` (arg_max long, kept between
// processes). Allowed for the user's own processes.
fn args(pid: u32, buf: &mut [u8]) -> Option<Vec<String>> {
    let size = procargs_into(pid, buf)?;
    crate::platform::mac_args(buf.get(..size)?)
}

// A process's command line and environment as KERN_PROCARGS2 holds them,
// for the doorbell to read a caller's KENNEL variables (platform::mac_env).
pub(super) fn procargs(pid: u32) -> Option<Vec<u8>> {
    let mut buf = vec![0u8; arg_max()?];
    let size = procargs_into(pid, &mut buf)?;
    buf.truncate(size);
    Some(buf)
}

// KERN_PROCARGS2 into `buf`, and how much of it that took. Allowed for the
// user's own processes.
fn procargs_into(pid: u32, buf: &mut [u8]) -> Option<usize> {
    let pid = c_int::try_from(pid).ok()?;
    let mut size = buf.len();
    let mut name = [libc::CTL_KERN, libc::KERN_PROCARGS2, pid];
    // SAFETY: `buf` is `size` bytes, and nothing is written to the kernel.
    let read = unsafe {
        libc::sysctl(
            name.as_mut_ptr(),
            3,
            buf.as_mut_ptr().cast(),
            &mut size,
            ptr::null_mut(),
            0,
        )
    };
    (read == 0).then_some(size)
}

// Darwin's background band for the calling thread: lower CPU priority and
// throttled disk access, as Time Machine runs. The thread leaves it again
// once the work is done, panicking or not.
pub fn in_background<T: Send>(work: impl FnOnce() -> T + Send) -> T {
    struct Band;
    impl Drop for Band {
        fn drop(&mut self) {
            // SAFETY: setpriority only reads its arguments.
            unsafe {
                libc::setpriority(libc::PRIO_DARWIN_THREAD, 0, 0);
            }
        }
    }
    // SAFETY: setpriority only reads its arguments.
    unsafe {
        libc::setpriority(libc::PRIO_DARWIN_THREAD, 0, libc::PRIO_DARWIN_BG);
    }
    let _band = Band;
    work()
}

// A process kennel waits to see quit (ui/when_quits.rs): kqueue tells of
// its exit, and a user event on the same queue ends the wait early.
pub struct Exit {
    queue: c_int,
}

// SAFETY: a kqueue is a file descriptor, which any thread may use; kevent
// is safe to call on one queue from several threads.
unsafe impl Send for Exit {}
unsafe impl Sync for Exit {}

const STOP: libc::uintptr_t = 1;

fn change(ident: libc::uintptr_t, filter: i16, flags: u16, fflags: u32) -> libc::kevent {
    libc::kevent {
        ident,
        filter,
        flags,
        fflags,
        data: 0,
        udata: ptr::null_mut(),
    }
}

// The exit of `pid`, to wait for, or None when it is gone already. A queue
// holds the process itself, not its number, so a pid reused after it
// quits is never mistaken for it.
pub fn exit_of(pid: u32) -> Option<Exit> {
    // SAFETY: kqueue takes no arguments.
    let queue = unsafe { libc::kqueue() };
    if queue < 0 {
        return None;
    }
    let exit = Exit { queue };
    let changes = [
        change(
            pid as libc::uintptr_t,
            libc::EVFILT_PROC,
            libc::EV_ADD | libc::EV_ONESHOT,
            libc::NOTE_EXIT,
        ),
        change(STOP, libc::EVFILT_USER, libc::EV_ADD | libc::EV_CLEAR, 0),
    ];
    for c in &changes {
        // SAFETY: one change in, no events out, on kennel's own queue. A
        // process that is gone comes back as ESRCH.
        if unsafe { libc::kevent(queue, c, 1, ptr::null_mut(), 0, ptr::null()) } < 0 {
            return None;
        }
    }
    Some(exit)
}

impl Exit {
    // Blocks until the process quits, stop() is called or kevent fails.
    pub fn wait(&self) -> Ended {
        // SAFETY: an empty kevent is valid; it is only written.
        let mut heard: libc::kevent = unsafe { mem::zeroed() };
        loop {
            // SAFETY: no changes in, one event out, no timeout.
            let got =
                unsafe { libc::kevent(self.queue, ptr::null(), 0, &mut heard, 1, ptr::null()) };
            if got == 1 {
                return match heard.filter {
                    _ if heard.flags & libc::EV_ERROR != 0 => Ended::Failed,
                    libc::EVFILT_PROC => Ended::Quit,
                    _ => Ended::Stopped,
                };
            }
            if got < 0 && !interrupted() {
                return Ended::Failed;
            }
        }
    }

    // Ends a wait under way, or the next one, without the process quitting.
    pub fn stop(&self) {
        let c = change(STOP, libc::EVFILT_USER, 0, libc::NOTE_TRIGGER);
        // SAFETY: one change in, no events out, on kennel's own queue.
        unsafe { libc::kevent(self.queue, &c, 1, ptr::null_mut(), 0, ptr::null()) };
    }
}

impl Drop for Exit {
    fn drop(&mut self) {
        // SAFETY: the queue is this Exit's own and closed only here.
        unsafe { libc::close(self.queue) };
    }
}

#[cfg(test)]
mod tests {
    // Whether the calling thread is in the background band.
    fn background() -> bool {
        // SAFETY: getpriority only reads its arguments.
        unsafe { libc::getpriority(libc::PRIO_DARWIN_THREAD, 0) != 0 }
    }

    #[test]
    fn background_work_leaves_the_thread_as_it_was() {
        assert!(!background());
        assert!(super::in_background(background));
        assert!(!background());
    }

    #[test]
    fn our_own_process_is_listed_with_its_command_line_and_folder() {
        let running = super::running().unwrap();
        let me = running
            .iter()
            .find(|p| p.pid == std::process::id())
            .unwrap();
        let args: Vec<String> = std::env::args().collect();
        assert_eq!(me.args.as_ref(), Some(&args));
        let here = std::fs::canonicalize(std::env::current_dir().unwrap()).unwrap();
        assert_eq!(me.cwd, Some(here));
        assert_eq!(me.ppid, std::os::unix::process::parent_id());
    }

    // The file is only the child's: the test lets go of its own copy.
    #[test]
    fn a_file_a_child_holds_open_is_the_tabs() {
        let dir = tempfile::TempDir::new().unwrap();
        let path = dir.path().join("rollout-held.jsonl");
        let file = std::fs::File::create(&path).unwrap();
        let mut child = std::process::Command::new("sleep")
            .arg("5")
            .stdout(file)
            .spawn()
            .unwrap();
        let open = super::open_files(std::process::id()).unwrap();
        let _ = child.kill();
        let _ = child.wait();
        assert!(
            open.contains(&std::fs::canonicalize(&path).unwrap()),
            "{open:?}"
        );
        assert_eq!(super::open_files(u32::MAX), None);
    }

    // As sys/proc_info.h lays out struct socket_fdinfo in the SDK.
    #[test]
    fn socket_info_has_the_headers_layout() {
        use super::SocketFdInfo;
        assert_eq!(std::mem::size_of::<SocketFdInfo>(), 792);
        assert_eq!(std::mem::offset_of!(SocketFdInfo, kind), 256);
        assert_eq!(std::mem::offset_of!(SocketFdInfo, local_port), 268);
        assert_eq!(std::mem::offset_of!(SocketFdInfo, state), 344);
    }

    // The port is only the child's: the test's own copy of the listener
    // is closed before it looks.
    #[test]
    fn a_port_a_child_listens_on_is_the_tabs() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let mut child = std::process::Command::new("sleep")
            .arg("5")
            .stdin(std::os::fd::OwnedFd::from(listener))
            .spawn()
            .unwrap();
        let found = super::listening(&[std::process::id(), u32::MAX]);
        let _ = child.kill();
        let _ = child.wait();
        assert!(found[0].as_ref().unwrap().contains(&port), "{found:?}");
        assert_eq!(found[1], None);
    }
}
