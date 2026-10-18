//! Windows: kennel's files in %LOCALAPPDATA%, PowerShell for shell tabs,
//! programs found on PATH by PATHEXT, and paths that ignore case and take
//! either slash.

use std::env;
use std::ffi::OsStr;
use std::fs::{DirBuilder, OpenOptions};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

pub const SEPARATORS: &[char] = &['\\', '/'];

pub const BACKSLASH_ESCAPES: bool = false;

// The TUI waits on the terminal with poll(2) and reads its answers as unix
// terminals send them; nobody has made it work in a Windows console.
pub const NO_TUI: Option<&str> =
    Some("the terminal UI runs on Linux and macOS only. On Windows, run kennel-desktop.");

// Windows Terminal names its session and profile, and ConEmu and VS Code's
// terminal set their own; a shell that sees them in a tab thinks it runs
// there.
pub const INHERITED_EXTRA: &[&str] = &["WT_SESSION", "WT_PROFILE_ID"];
pub const INHERITED_PREFIXES_EXTRA: &[&str] = &["ConEmu", "VSCODE_"];

// std reads USERPROFILE, as Windows itself does, since Rust 1.86.
pub fn home_dir() -> PathBuf {
    env::home_dir().unwrap_or_else(|| PathBuf::from(r"C:\"))
}

pub fn state_dir() -> PathBuf {
    super::windows_state_dir(env::var_os("LOCALAPPDATA"), &home_dir())
}

// No arguments: both PowerShells and cmd start interactive on their own.
pub fn default_shell() -> (String, Vec<String>) {
    let shell = super::windows_shell(find_program, env::var("ComSpec").ok());
    (shell, Vec::new())
}

pub fn names_a_path(program: &str) -> bool {
    super::windows_names_a_path(program)
}

// Only the process's PATH, not the one in the registry that a sign-out
// would bring in: a program installed since kennel started is found once
// kennel restarts.
pub fn find_program(name: &str) -> Option<PathBuf> {
    find_program_on(name, env::var_os("PATH").as_deref())
}

// The same search over another PATH, such as one a tab sets for itself.
pub fn find_program_on(name: &str, path: Option<&OsStr>) -> Option<PathBuf> {
    super::windows_find(name, path, env::var_os("PATHEXT").as_deref(), Path::is_file)
}

// Windows has no exec bit: what it starts is a file with an extension from
// PATHEXT.
pub fn is_program(path: &Path) -> bool {
    let named = path
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| super::has_pathext(name, env::var_os("PATHEXT").as_deref()));
    named && path.is_file()
}

// std's canonicalize gives `\\?\C:\...`, which Windows reads but nobody
// writes; dunce drops the prefix whenever the path means the same without
// it.
pub fn canonical(path: &Path) -> PathBuf {
    dunce::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

// NTFS ignores case, and a transcript may hold either slash.
pub fn same_path(a: &Path, b: &Path) -> bool {
    super::same_text(&canonical(a), &canonical(b), true)
}

pub fn same_folder_text(a: &Path, b: &Path) -> bool {
    super::same_text(a, b, true)
}

pub fn file_name(text: &str) -> String {
    super::windows_file_name(text)
}

// CREATE_NO_WINDOW, from the Windows SDK's WinBase.h.
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub fn hide_console(command: &mut Command) {
    command.creation_flags(CREATE_NO_WINDOW);
}

// Never asked: main stops at NO_TUI before the TUI starts.
pub fn stdin_ready(_: Duration) -> bool {
    false
}

// A user's own folders under their profile are closed to other users by
// their ACLs already, and the files made in them inherit that.
pub fn private(_: &mut DirBuilder, _: &mut OpenOptions) {}

#[cfg(test)]
pub fn is_private(_: &Path) -> bool {
    true
}

// Needs developer mode or an administrator, as every Windows symlink does.
#[cfg(test)]
pub fn symlink_dir(target: &Path, link: &Path) -> std::io::Result<()> {
    std::os::windows::fs::symlink_dir(target, link)
}
