//! Child processes. Windows has no process groups to signal: 3b puts each
//! group in a job object that ends together, and 3c runs your status line
//! the way claude does on Windows. Until then a group is its child alone.

use std::env;
use std::io;
use std::ops::{Deref, DerefMut};
use std::os::windows::process::CommandExt;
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

// cmd.exe, which every Windows has. The line goes to it as it is, since cmd
// reads its command line its own way and not by C's quoting rules. In one
// pair of quotes with /S, cmd takes off exactly that pair, so a line like
// `"C:\Program Files\x.exe" "--arg"` keeps its own; /D skips the AutoRun
// commands in the registry, which could print into the status line. 3c runs
// it through Git Bash or PowerShell, as claude does.
pub fn status_line_command(line: &str) -> Command {
    let mut command = Command::new("cmd");
    command
        .args(["/D", "/S", "/C"])
        .raw_arg(format!("\"{line}\""));
    command
}

// 3c: SetConsoleCtrlHandler.
pub fn exit_on_cancel() {}

pub fn stop_on_cancel(_: &Group) {}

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
