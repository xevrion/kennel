//! macOS: a unix like Linux, with kennel's files in Application Support,
//! the shell started as a login shell the way Terminal.app starts it, and
//! file names that ignore case.

use std::env;
use std::ffi::CStr;
use std::path::{Path, PathBuf};

pub use super::unix::{
    BACKSLASH_ESCAPES, SEPARATORS, canonical, change_stamp, disk_size, file_mode, file_name,
    find_program, find_program_on, free_space, hide_console, is_program, let_write, make_link,
    make_private, names_a_path, private, run_then_shell, set_file_mode, sync_each as sync_written,
};
#[cfg(test)]
pub use super::unix::{is_private, is_private_folder, symlink_dir};

// Terminal.app and iTerm2 name the session they run in; a shell that sees
// them in a tab thinks it runs there.
pub const INHERITED_EXTRA: &[&str] = &["TERM_SESSION_ID", "LC_TERMINAL", "LC_TERMINAL_VERSION"];
pub const INHERITED_PREFIXES_EXTRA: &[&str] = &["ITERM_"];

pub fn home_dir() -> PathBuf {
    env::var_os("HOME").map_or_else(|| PathBuf::from("/"), PathBuf::from)
}

pub fn state_dir() -> PathBuf {
    super::mac_state_dir(env::var_os("XDG_STATE_HOME"), env::var_os("HOME"))
}

// $SHELL, which loginwindow sets for apps started from the Dock or Finder
// too; else the shell the user's account names; else zsh, the shell of new
// accounts since macOS 10.15. As a login shell it reads .zprofile, where
// Homebrew's installer puts its PATH, as every terminal on the Mac does.
pub fn default_shell() -> (String, Vec<String>) {
    let shell = env::var("SHELL")
        .ok()
        .filter(|s| !s.is_empty())
        .or_else(account_shell);
    (super::shell_or(shell, "/bin/zsh"), vec!["-l".into()])
}

// The login shell in the user database, as `chsh` last set it.
fn account_shell() -> Option<String> {
    // SAFETY: passwd is plain C data, for which all zeros is a valid value.
    let mut entry: libc::passwd = unsafe { std::mem::zeroed() };
    let mut buf = vec![0 as libc::c_char; 4096];
    let mut found = std::ptr::null_mut();
    // SAFETY: entry, buf and found outlive the call, and getpwuid_r writes
    // only within buf's length.
    let status = unsafe {
        libc::getpwuid_r(
            libc::getuid(),
            &raw mut entry,
            buf.as_mut_ptr(),
            buf.len(),
            &raw mut found,
        )
    };
    if status != 0 || found.is_null() || entry.pw_shell.is_null() {
        return None;
    }
    // SAFETY: pw_shell points to a NUL-terminated string inside buf, which
    // is still alive.
    let shell = unsafe { CStr::from_ptr(entry.pw_shell) };
    shell
        .to_str()
        .ok()
        .filter(|s| !s.is_empty())
        .map(String::from)
}

// APFS ignores case unless it was formatted not to, which few are, so
// `~/Coding/API` and `~/coding/api` are one folder.
pub fn same_path(a: &Path, b: &Path) -> bool {
    super::same_text(&canonical(a), &canonical(b), false)
}

pub fn same_folder_text(a: &Path, b: &Path) -> bool {
    super::same_text(a, b, false)
}
