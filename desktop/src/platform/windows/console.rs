//! Console programs. kennel-desktop is a GUI program, so Windows gives it no
//! console window, and nothing it prints reaches a terminal until it
//! borrows its parent's console. The console programs it starts itself (your
//! status line, codex app-server) get no window either, and your status line
//! runs in Git Bash or PowerShell, as claude runs it.

use std::env;
use std::iter;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::ptr;
use std::sync::Once;

use windows_sys::Win32::Foundation::{GENERIC_READ, GENERIC_WRITE, HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, FILE_TYPE_DISK, FILE_TYPE_PIPE, GetFileType,
    OPEN_EXISTING,
};
use windows_sys::Win32::System::Console::{
    ATTACH_PARENT_PROCESS, AttachConsole, GetStdHandle, STD_ERROR_HANDLE, STD_OUTPUT_HANDLE,
    SetStdHandle,
};

use super::process::Group;
use crate::platform::{Bridge, Output};

// Each output a shell redirected (`kennel-desktop --help > help.txt`, `2>`,
// or Git Bash's pipes) stays where it goes; the others, which have nowhere
// to go or are a console this program isn't attached to, go to the parent's
// console (platform::to_console). A shell does not wait for a GUI program,
// so the lines land after its next prompt.
pub fn attach_parent_console() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let streams = [STD_OUTPUT_HANDLE, STD_ERROR_HANDLE];
        // SAFETY: only reads this process's standard handles.
        let outputs = streams.map(|stream| output(unsafe { GetStdHandle(stream) }));
        let reopen = crate::platform::to_console(outputs);
        if !reopen.contains(&true) {
            return;
        }
        // SAFETY: fails harmlessly when there is no parent console.
        if unsafe { AttachConsole(ATTACH_PARENT_PROCESS) } == 0 {
            return;
        }
        let name: Vec<u16> = "CONOUT$".encode_utf16().chain(iter::once(0)).collect();
        // SAFETY: `name` ends in a NUL. The handle is kept open for as long
        // as the program runs, as standard handles are.
        let console = unsafe {
            CreateFileW(
                name.as_ptr(),
                GENERIC_READ | GENERIC_WRITE,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                ptr::null(),
                OPEN_EXISTING,
                0,
                ptr::null_mut(),
            )
        };
        if console == INVALID_HANDLE_VALUE {
            return;
        }
        for (stream, reopen) in streams.into_iter().zip(reopen) {
            if reopen {
                // SAFETY: sets this process's standard handle, which std
                // looks up on every write.
                unsafe { SetStdHandle(stream, console) };
            }
        }
    });
}

fn output(handle: HANDLE) -> Output {
    if handle.is_null() || handle == INVALID_HANDLE_VALUE {
        return Output::Other;
    }
    // SAFETY: only asks what kind of file the handle is.
    match unsafe { GetFileType(handle) } {
        FILE_TYPE_DISK => Output::File,
        FILE_TYPE_PIPE => Output::Pipe,
        _ => Output::Other,
    }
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

// Nothing to hear: claude ends a status line run with TerminateProcess,
// which no handler sees, and the bridge is a GUI program that never has a
// console, so no ctrl+c or console close reaches it either. Your status
// line goes with the bridge once 3b's job object (kill on close) holds it.
pub fn exit_on_cancel() {}

pub fn stop_on_cancel(_: &Group) {}
