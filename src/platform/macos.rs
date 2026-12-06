//! macOS: a unix like Linux, with kennel's files in Application Support,
//! the shell started as a login shell the way Terminal.app starts it, and
//! file names that ignore case.

use std::env;
use std::ffi::{CStr, CString};
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

pub use super::unix::{
    BACKSLASH_ESCAPES, HOOK_EXTENSION, SEPARATORS, absolute_text, can_resume, canonical,
    change_stamp, disk_size, file_mode, file_name, find_program, find_program_on, free_space,
    hide_console, is_program, let_write, make_link, make_private, names_a_path, never_wait,
    private, run_then_shell, runs_as_hook, set_file_mode, sync_each as sync_written,
};
#[cfg(test)]
pub use super::unix::{DISK_FULL, ROOT, is_private, is_private_folder, make_fifo, symlink_dir};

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

// The mark `tmutil addexclusion` sets, which Time Machine reads: an
// attribute on the folder whose value is a binary plist holding the string
// "com.apple.backupd". It goes with the folder when it moves, and needs no
// admin rights. Other backup apps may not read it.
const BACKUP_EXCLUDE: &CStr = c"com.apple.metadata:com_apple_backup_excludeItem";

// bplist00, the string (0x5F, then its length 17 as a one-byte int), the
// offset table pointing at byte 8, and the 32-byte trailer: one-byte offsets
// and refs, one object, the top object 0, the table at byte 28.
const BACKUPD_PLIST: [u8; 61] = *b"bplist00\x5f\x10\x11com.apple.backupd\x08\
    \0\0\0\0\0\0\x01\x01\0\0\0\0\0\0\0\x01\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\x1c";

pub fn leave_out_of_backups(folder: &Path) -> io::Result<()> {
    let path = CString::new(folder.as_os_str().as_bytes())?;
    // SAFETY: both names are NUL-terminated and alive for the call, and the
    // value is read only within its length.
    let status = unsafe {
        libc::setxattr(
            path.as_ptr(),
            BACKUP_EXCLUDE.as_ptr(),
            BACKUPD_PLIST.as_ptr().cast(),
            BACKUPD_PLIST.len(),
            0,
            0,
        )
    };
    if status != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(test)]
fn left_out_of_backups(folder: &Path) -> bool {
    let path = CString::new(folder.as_os_str().as_bytes()).unwrap();
    let mut value = [0u8; 64];
    // SAFETY: as above; getxattr writes only within value's length.
    let read = unsafe {
        libc::getxattr(
            path.as_ptr(),
            BACKUP_EXCLUDE.as_ptr(),
            value.as_mut_ptr().cast(),
            value.len(),
            0,
            0,
        )
    };
    read >= 0 && value[..read as usize] == BACKUPD_PLIST
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_left_out_of_backups_carries_time_machines_mark() {
        let dir = tempfile::tempdir().unwrap();
        assert!(!left_out_of_backups(dir.path()));
        leave_out_of_backups(dir.path()).unwrap();
        assert!(left_out_of_backups(dir.path()));
    }

    #[test]
    fn undos_copies_are_left_out_of_time_machine() {
        let state = tempfile::tempdir().unwrap();
        let folder = tempfile::tempdir().unwrap();
        crate::snapshots::Store::open(state.path(), folder.path()).unwrap();
        assert!(left_out_of_backups(
            &state.path().join(crate::snapshots::DIR)
        ));
    }
}
