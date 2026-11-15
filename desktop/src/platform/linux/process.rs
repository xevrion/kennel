//! Process groups and signals as on any unix, plus PR_SET_PDEATHSIG so your
//! status line command dies with the bridge, and /proc's way of naming a
//! binary that was replaced while kennel ran and the folder a process is in.

use std::env;
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{self, Command};

#[cfg(test)]
pub use crate::platform::unix::make_executable;
#[cfg(feature = "holder")]
pub use crate::platform::unix::spawn_detached;
pub use crate::platform::unix::{
    Tree, exit_on_cancel, hold_tree, program_path, spawn_in_group, stop_group, stop_on_cancel,
    wait_tab,
};

// `sh -c line`: the status line docs only say the command "runs in a shell";
// sh is what the hooks docs name for hook commands on Linux, and the status
// line runs under the same rules as hooks, so claude most likely uses it too.
// Not confirmed for the status line itself.
//
// It dies with the bridge, the way it would have died with claude's own
// cancel: claude cancels a run when the next update comes, which now stops
// the bridge and not your command, and without this slow status lines would
// pile up while claude streams. spawn_in_group puts it in a group of its own
// before this runs, whatever order they are set up in.
pub fn status_line_command(line: &str) -> Command {
    let bridge = process::id();
    let mut command = Command::new("sh");
    // SAFETY: between fork and exec only prctl, getppid and _exit run, all
    // safe to call there.
    unsafe {
        command.pre_exec(move || {
            libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL);
            // The bridge was gone before prctl took hold.
            if libc::getppid() as u32 != bridge {
                libc::_exit(0);
            }
            Ok(())
        });
    }
    command.args(["-c", line]);
    command
}

// A binary replaced while kennel runs reads as "path (deleted)", and the path
// then holds the new one.
pub fn exe_path() -> Option<PathBuf> {
    let exe = env::current_exe().ok()?;
    let text = exe.to_string_lossy();
    Some(match text.strip_suffix(" (deleted)") {
        Some(path) => PathBuf::from(path),
        None => exe,
    })
}

pub fn cwd(pid: u32) -> Option<PathBuf> {
    std::fs::read_link(format!("/proc/{pid}/cwd")).ok()
}

// Linux gives each thread a nice value of its own, and setpriority with a
// who of 0 sets the calling thread's. The I/O scheduler follows it.
pub fn background_thread() {
    // SAFETY: setpriority only reads its arguments.
    unsafe {
        libc::setpriority(libc::PRIO_PROCESS, 0, 10);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn our_own_folder_reads_back() {
        let here = std::env::current_dir().unwrap();
        assert_eq!(super::cwd(std::process::id()), Some(here));
    }
}
