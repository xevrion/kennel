//! Process groups and signals as on any unix. macOS has no PR_SET_PDEATHSIG,
//! and its folder for a process comes from libproc, not /proc.

use std::env;
use std::path::PathBuf;
use std::process::Command;

#[cfg(test)]
pub use crate::platform::unix::make_executable;
pub use crate::platform::unix::{exit_on_cancel, spawn_in_group, stop_group, stop_on_cancel};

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

// 3b reads it with proc_pidinfo (PROC_PIDVNODEPATHINFO).
pub fn cwd(_: u32) -> Option<PathBuf> {
    None
}
