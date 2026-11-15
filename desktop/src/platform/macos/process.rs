//! Process groups and signals as on any unix. macOS has no PR_SET_PDEATHSIG,
//! and its folder for a process comes from libproc, not /proc.

use std::env;
use std::ffi::{OsStr, c_int};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{self, Command};
use std::{mem, ptr};

#[cfg(test)]
pub use crate::platform::unix::make_executable;
#[cfg(feature = "holder")]
pub use crate::platform::unix::spawn_detached;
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
}
