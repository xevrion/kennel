//! Console programs. kennel-desktop is a GUI program, so Windows gives it no
//! console window, and nothing it prints reaches a terminal until it
//! borrows its parent's console. The console programs it starts itself (your
//! status line, codex app-server) get no window either, and your status line
//! runs in Git Bash or PowerShell, as claude runs it.

use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Once;
use std::sync::atomic::{AtomicU32, Ordering};

use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
use windows_sys::Win32::System::Console::{
    ATTACH_PARENT_PROCESS, AttachConsole, GetStdHandle, STD_ERROR_HANDLE, STD_OUTPUT_HANDLE,
    SetConsoleCtrlHandler,
};
use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_TERMINATE, TerminateProcess};
use windows_sys::core::BOOL;

use super::process::Group;
use crate::platform::Bridge;

// Only when neither output has somewhere to go already: a shell that
// redirects it (`kennel-desktop --help > help.txt`, or Git Bash's pipes)
// has handed its own handles over, and those stay. A shell does not wait for
// a GUI program, so the lines land after its next prompt.
pub fn attach_parent_console() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let none = |handle: HANDLE| handle.is_null() || handle as isize == -1;
        // SAFETY: GetStdHandle only reads this process's standard handles,
        // and AttachConsole fails harmlessly when there is no parent console.
        unsafe {
            if none(GetStdHandle(STD_OUTPUT_HANDLE)) && none(GetStdHandle(STD_ERROR_HANDLE)) {
                AttachConsole(ATTACH_PARENT_PROCESS);
            }
        }
    });
}

pub const BRIDGE: Bridge = Bridge::ByName;

pub fn program(name: &str) -> PathBuf {
    crate::platform::windows_program(
        name,
        kennel::platform::find_program(name),
        env::consts::ARCH,
        Path::is_file,
    )
}

// Your status line, the way claude on Windows runs one: with Git Bash when
// it finds one (see platform::git_bash), else with Windows PowerShell. It
// dies with the bridge only as far as its group does (3b's job object).
pub fn status_line_command(line: &str) -> Command {
    let bash = crate::platform::git_bash(
        env::var_os("CLAUDE_CODE_GIT_BASH_PATH").map(PathBuf::from),
        kennel::platform::find_program("git"),
        env::var_os("ProgramFiles").map(PathBuf::from),
        Path::is_file,
    );
    let mut command = match bash {
        Some(bash) => {
            let mut command = Command::new(bash);
            command.args(["-c", line]);
            command
        }
        None => {
            let mut command = Command::new("powershell");
            command.args(["-NoProfile", "-NonInteractive", "-Command", line]);
            command
        }
    };
    kennel::platform::hide_console(&mut command);
    command
}

// The child stop_on_cancel names, once there is one.
static CHILD: AtomicU32 = AtomicU32::new(0);

// Runs on a thread of its own that Windows starts for the console event.
unsafe extern "system" fn cancelled(_: u32) -> BOOL {
    let child = CHILD.load(Ordering::Relaxed);
    if child != 0 {
        // SAFETY: the handle is checked before use and closed after.
        unsafe {
            let process = OpenProcess(PROCESS_TERMINATE, 0, child);
            if !process.is_null() {
                TerminateProcess(process, 1);
                CloseHandle(process);
            }
        }
    }
    std::process::exit(0)
}

// Claude ends a status line run with TerminateProcess, which no handler
// hears; this covers ctrl+c and a closed console, when the bridge has one.
pub fn exit_on_cancel() {
    // SAFETY: registers a handler that lives as long as the program.
    unsafe { SetConsoleCtrlHandler(Some(cancelled), 1) };
}

pub fn stop_on_cancel(group: &Group) {
    CHILD.store(group.id(), Ordering::Relaxed);
}
