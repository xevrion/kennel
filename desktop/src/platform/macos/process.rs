//! Process groups and signals as on any unix. macOS has no PR_SET_PDEATHSIG,
//! and its folder for a process comes from libproc, not /proc.

use std::env;
use std::ffi::{OsStr, c_int};
use std::mem;
use std::os::unix::ffi::OsStrExt;
use std::path::PathBuf;
use std::process::Command;

#[cfg(test)]
pub use crate::platform::unix::make_executable;
pub use crate::platform::unix::{
    Tree, exit_on_cancel, hold_tree, program_path, spawn_in_group, stop_group, stop_on_cancel,
};

// `sh -c line`, as on Linux. A bridge that is cancelled stops it through
// stop_on_cancel; one that dies any other way leaves it running until 3c
// adds a watcher in place of Linux's PR_SET_PDEATHSIG.
pub fn status_line_command(line: &str) -> Command {
    let mut command = Command::new("sh");
    command.args(["-c", line]);
    command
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
