//! Child processes. Windows has no process groups to signal: 3b puts each
//! group in a job object that ends together. Until then a group is its
//! child alone.

use std::env;
use std::io;
use std::ops::{Deref, DerefMut};
#[cfg(test)]
use std::path::Path;
use std::path::PathBuf;
use std::process::{Child, Command};
use std::time::Duration;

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
    command.spawn().map(|child| Group { child })
}

// TerminateProcess on the child alone: what it started lives on until 3b's
// job object takes the whole tree with it.
pub fn stop_group(group: &mut Group, _: Duration) {
    let _ = group.child.kill();
    let _ = group.child.wait();
}

// Your status line runs in Git Bash or PowerShell, as claude runs it, and a
// console event stops it (console.rs).
pub use super::console::{exit_on_cancel, status_line_command, stop_on_cancel};

pub fn exe_path() -> Option<PathBuf> {
    env::current_exe().ok()
}

// 3b: NtQueryInformationProcess and ReadProcessMemory of the PEB's
// CurrentDirectory, which needs only PROCESS_QUERY_INFORMATION and
// PROCESS_VM_READ on a process of the same user.
pub fn cwd(_: u32) -> Option<PathBuf> {
    None
}

// Windows runs a file by its extension, not a mode bit.
#[cfg(test)]
pub fn make_executable(_: &Path) {}
