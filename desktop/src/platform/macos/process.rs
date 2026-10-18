//! Process groups and signals as on any unix. macOS has no PR_SET_PDEATHSIG,
//! and its folder for a process comes from libproc, not /proc.

use std::env;
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{self, Command};
use std::{mem, ptr};

#[cfg(test)]
pub use crate::platform::unix::make_executable;
pub use crate::platform::unix::{exit_on_cancel, spawn_in_group, stop_group, stop_on_cancel};

// `sh -c line`, as on Linux, and dying with the bridge as there: a watcher
// stands in for Linux's PR_SET_PDEATHSIG (see linux/process.rs for why).
pub fn status_line_command(line: &str) -> Command {
    let bridge = process::id() as libc::pid_t;
    let mut command = Command::new("sh");
    // SAFETY: between fork and exec only async-signal-safe calls run: getpid,
    // fork, sysconf, close, kqueue, kevent, kill and _exit.
    unsafe {
        command.pre_exec(move || {
            watch(bridge);
            Ok(())
        });
    }
    command.args(["-c", line]);
    command
}

// The most files a watcher closes: past the usual limits, short of a
// raised one that would take long to walk.
const MOST_FILES: libc::c_long = 65536;

// Forks a watcher off the process about to become sh, which ends it once
// the bridge is gone (or was already) and ends itself once sh is. Without
// a fork, sh simply runs unwatched.
//
// SAFETY: only async-signal-safe calls, as status_line_command needs.
unsafe fn watch(bridge: libc::pid_t) {
    unsafe {
        let shell = libc::getpid();
        if libc::fork() != 0 {
            return;
        }
        // A pipe the watcher kept open would keep your command's input or
        // output from ever ending.
        let files = libc::sysconf(libc::_SC_OPEN_MAX).clamp(3, MOST_FILES);
        for fd in 0..files as libc::c_int {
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
        let got = libc::kevent(queue, changes.as_ptr(), 2, &mut heard, 1, ptr::null());
        if got == 1 && heard.ident == bridge as libc::uintptr_t {
            libc::kill(shell, libc::SIGKILL);
        }
        libc::_exit(0);
    }
}

pub fn exe_path() -> Option<PathBuf> {
    env::current_exe().ok()
}

// 3b reads it with proc_pidinfo (PROC_PIDVNODEPATHINFO).
pub fn cwd(_: u32) -> Option<PathBuf> {
    None
}
