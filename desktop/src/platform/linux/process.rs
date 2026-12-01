//! Process groups and signals as on any unix, plus PR_SET_PDEATHSIG so your
//! status line command dies with the bridge, and /proc's way of naming a
//! binary that was replaced while kennel ran and the folder a process is in.

use std::collections::HashSet;
use std::env;
use std::fs;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::fs::MetadataExt;
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{self, Command};

use crate::platform::{Ended, Running, ports, tree};

#[cfg(feature = "holder")]
pub use crate::platform::unix::spawn_detached;
#[cfg(test)]
pub use crate::platform::unix::{PROGRAM_EXTENSION, RUNS_SCRIPTS, make_executable};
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

// The files the processes in a tab's tree hold open: what each one's
// descriptors in /proc/PID/fd link to. Sockets and pipes link to names like
// "socket:[123]", which are no paths.
pub fn open_files(pid: u32) -> Option<Vec<PathBuf>> {
    let pids = super::memory::tab_tree(pid);
    if pids.is_empty() {
        return None;
    }
    let files = pids
        .into_iter()
        .filter_map(|pid| fs::read_dir(format!("/proc/{pid}/fd")).ok())
        .flat_map(|fds| fds.flatten().filter_map(|fd| fs::read_link(fd.path()).ok()))
        .filter(|path| path.is_absolute())
        .collect();
    Some(files)
}

// The command line of what runs in the foreground of the tab's terminal
// in place of its program (tree::foreground), from /proc/PID/cmdline: just
// its new name, for a program that renamed itself (npm does). None while
// the tab's program has the terminal, or where it can't be read.
pub fn foreground(pid: u32) -> Option<Vec<String>> {
    let leader = tree::foreground(pid, super::memory::stat, || super::memory::tab_tree(pid))?;
    let line = fs::read(format!("/proc/{leader}/cmdline")).ok()?;
    let args: Vec<String> = cmdline_args(&line);
    (!args.is_empty()).then_some(args)
}

fn cmdline_args(line: &[u8]) -> Vec<String> {
    line.split(|&b| b == 0)
        .filter(|arg| !arg.is_empty())
        .map(|arg| String::from_utf8_lossy(arg).into_owned())
        .collect()
}

// The ports each tab's processes listen on: the sockets their descriptors
// link to ("socket:[INODE]"), looked up in the TCP tables of the network
// namespace the tab's program is in (/proc/PID/net, which a tab in a
// container has its own of). The tables are read only for a tab holding a
// socket at all.
pub fn listening(roots: &[u32]) -> Vec<Option<Vec<u16>>> {
    let trees = super::memory::tab_trees(roots);
    roots
        .iter()
        .zip(trees)
        .map(|(&root, pids)| {
            if pids.is_empty() {
                return None;
            }
            let sockets: HashSet<u64> = pids
                .into_iter()
                .filter_map(|pid| fs::read_dir(format!("/proc/{pid}/fd")).ok())
                .flat_map(|fds| fds.flatten().filter_map(|fd| fs::read_link(fd.path()).ok()))
                .filter_map(|link| ports::linux_socket(link.to_str()?))
                .collect();
            if sockets.is_empty() {
                return Some(Vec::new());
            }
            let ports = ["tcp", "tcp6"]
                .iter()
                .filter_map(|table| fs::read_to_string(format!("/proc/{root}/net/{table}")).ok())
                .flat_map(|table| ports::linux_listening(&table, &sockets))
                .collect();
            Some(ports)
        })
        .collect()
}

// The user's own processes, from /proc: each one's owner from its folder
// there, its parent and name from `status`, its command line from
// `cmdline` (just its new name, for a program that renamed itself).
pub fn running() -> Option<Vec<Running>> {
    // SAFETY: getuid only returns a number.
    let uid = unsafe { libc::getuid() };
    let dir = fs::read_dir("/proc").ok()?;
    let running = dir
        .flatten()
        .filter_map(|entry| {
            let pid: u32 = entry.file_name().to_str()?.parse().ok()?;
            if entry.metadata().ok()?.uid() != uid {
                return None;
            }
            let status = fs::read_to_string(format!("/proc/{pid}/status")).ok()?;
            let field = |key: &str| {
                status
                    .lines()
                    .find_map(|line| line.strip_prefix(key))
                    .map(str::trim)
            };
            let name = field("Name:")?.to_string();
            let ppid = field("PPid:")?.parse().ok()?;
            let args = fs::read(format!("/proc/{pid}/cmdline"))
                .ok()
                .map(|line| cmdline_args(&line));
            Some(Running {
                pid,
                ppid,
                name,
                args,
                cwd: cwd(pid),
            })
        })
        .collect();
    Some(running)
}

// Linux gives each thread a nice value of its own, and setpriority with a
// who of 0 sets the calling thread's. The I/O scheduler follows it. Only a
// privileged thread may lower its nice value again, so the work runs on a
// thread that is niced and then ends; with no thread to be had, it runs
// here at the usual priority.
pub fn in_background<T: Send>(work: impl FnOnce() -> T + Send) -> T {
    let mut work = Some(work);
    let done = std::thread::scope(|scope| {
        let niced = std::thread::Builder::new()
            .name("kennel-background".into())
            .spawn_scoped(scope, || {
                // SAFETY: setpriority only reads its arguments.
                unsafe {
                    libc::setpriority(libc::PRIO_PROCESS, 0, 10);
                }
                work.take().map(|work| work())
            });
        niced.ok().map(|niced| match niced.join() {
            Ok(done) => done,
            Err(panic) => std::panic::resume_unwind(panic),
        })
    });
    match done.flatten() {
        Some(done) => done,
        None => work.take().expect("the work ran or is still here")(),
    }
}

// A process kennel waits to see quit (ui/when_quits.rs): a pidfd, which
// becomes readable when it exits, and an eventfd that ends the wait early.
// A pidfd holds the process itself, not its number, so a pid reused after
// it quits is never mistaken for it.
pub struct Exit {
    process: OwnedFd,
    stop: OwnedFd,
}

// The exit of `pid`, to wait for, or None when it is gone already (or the
// kernel is older than 5.3, which has no pidfd).
pub fn exit_of(pid: u32) -> Option<Exit> {
    // SAFETY: pidfd_open takes a pid and no flags, and returns a new fd.
    let fd = unsafe { libc::syscall(libc::SYS_pidfd_open, pid as libc::pid_t, 0) };
    if fd < 0 {
        return None;
    }
    // SAFETY: the fd was just opened and nothing else owns it.
    let process = unsafe { OwnedFd::from_raw_fd(fd as RawFd) };
    // SAFETY: eventfd only reads its arguments and returns a new fd.
    let stop = unsafe { libc::eventfd(0, libc::EFD_CLOEXEC) };
    if stop < 0 {
        return None;
    }
    // SAFETY: the same.
    let stop = unsafe { OwnedFd::from_raw_fd(stop) };
    Some(Exit { process, stop })
}

// What poll's answer for the pidfd and the stop eventfd says. A pidfd is
// readable once its process quit; an error or a closed fd on it means the
// wait can't go on.
fn ended(process: libc::c_short, stop: libc::c_short) -> Ended {
    if stop != 0 {
        Ended::Stopped
    } else if process & libc::POLLIN != 0 {
        Ended::Quit
    } else {
        Ended::Failed
    }
}

impl Exit {
    // Blocks until the process quits, stop() is called or poll fails.
    pub fn wait(&self) -> Ended {
        let mut fds = [self.process.as_raw_fd(), self.stop.as_raw_fd()].map(|fd| libc::pollfd {
            fd,
            events: libc::POLLIN,
            revents: 0,
        });
        loop {
            // SAFETY: two pollfds kennel owns, no timeout.
            let got = unsafe { libc::poll(fds.as_mut_ptr(), 2, -1) };
            if got > 0 {
                return ended(fds[0].revents, fds[1].revents);
            }
            if got < 0 && std::io::Error::last_os_error().kind() != std::io::ErrorKind::Interrupted
            {
                return Ended::Failed;
            }
        }
    }

    // Ends a wait under way, or the next one, without the process quitting.
    pub fn stop(&self) {
        let one: u64 = 1;
        // SAFETY: eight bytes into kennel's own eventfd.
        unsafe { libc::write(self.stop.as_raw_fd(), (&raw const one).cast(), 8) };
    }
}

#[cfg(test)]
mod tests {
    fn nice() -> i32 {
        // SAFETY: getpriority only reads its arguments.
        unsafe { libc::getpriority(libc::PRIO_PROCESS, 0) }
    }

    #[test]
    fn background_work_is_niced_and_the_caller_is_not() {
        let before = nice();
        let during = super::in_background(nice);
        assert_eq!(during, before.max(10));
        assert_eq!(nice(), before);
    }

    #[test]
    fn our_own_folder_reads_back() {
        let here = std::env::current_dir().unwrap();
        assert_eq!(super::cwd(std::process::id()), Some(here));
    }

    #[test]
    fn our_own_process_is_listed_with_its_command_line_and_folder() {
        let running = super::running().unwrap();
        let me = running
            .iter()
            .find(|p| p.pid == std::process::id())
            .unwrap();
        let args: Vec<String> = std::env::args().filter(|a| !a.is_empty()).collect();
        assert_eq!(me.args.as_ref(), Some(&args));
        assert_eq!(me.cwd, Some(std::env::current_dir().unwrap()));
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
