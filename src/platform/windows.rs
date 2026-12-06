//! Windows: kennel's files in %LOCALAPPDATA%, PowerShell for shell tabs,
//! programs found on PATH by PATHEXT, and paths that ignore case and take
//! either slash.

use std::env;
use std::ffi::OsStr;
use std::fs::{self, DirBuilder, OpenOptions};
use std::io;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

pub const SEPARATORS: &[char] = &['\\', '/'];

pub const BACKSLASH_ESCAPES: bool = false;

// Windows Terminal names its session and profile, and ConEmu sets its own;
// a shell that sees them in a tab thinks it runs there.
pub const INHERITED_EXTRA: &[&str] = &["WT_SESSION", "WT_PROFILE_ID"];
pub const INHERITED_PREFIXES_EXTRA: &[&str] = &["ConEmu"];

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

// No sh to hand the words to. Starting the editor as the tab's program
// would end the tab when it quits, and a .cmd editor would go through
// cmd's own reading of its command line (see cmd_mangles).
pub fn run_then_shell(_: &str, _: &[String], _: &[String]) -> Option<(String, Vec<String>)> {
    None
}

pub fn absolute_text(text: &str) -> bool {
    super::windows_absolute(text)
}

// Kennel starts no program a report names here (there is no sh to hand the
// words to, see run_then_shell), so it keeps none either: a record that is
// never run would only be kept for nothing.
pub fn can_resume() -> bool {
    false
}

pub fn names_a_path(program: &str) -> bool {
    super::windows_names_a_path(program)
}

// Only the process's PATH, not the one in the registry that a sign-out
// would bring in: a program installed since kennel started is not on it.
// What a tab would find is searched with `find_program_on` over the PATH
// tabs get (the desktop's procs::tab_path).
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

// Git for Windows' access() ignores the exec check, so it runs any hook
// file that is there; one it can't start (a script with no "#!" line)
// makes `git commit` fail, and `git hook run` fails the same way here.
pub fn runs_as_hook(path: &Path) -> bool {
    path.is_file()
}

// The second name Git for Windows tries for a hook: commit-msg.exe.
pub const HOOK_EXTENSION: &str = ".exe";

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

// A user's own folders under their profile are closed to other users by
// their ACLs already, and the files made in them inherit that.
pub fn never_wait(_: &mut OpenOptions) {}

pub fn private(_: &mut DirBuilder, _: &mut OpenOptions) {}

pub fn make_private(_: &Path) -> io::Result<()> {
    Ok(())
}

// Windows has a read-only flag and no exec bit.
pub fn file_mode(meta: &fs::Metadata) -> u32 {
    if meta.permissions().readonly() {
        0o444
    } else {
        0o644
    }
}

pub fn set_file_mode(path: &Path, mode: u32) -> io::Result<()> {
    let mut permissions = fs::metadata(path)?.permissions();
    permissions.set_readonly(mode & 0o200 == 0);
    fs::set_permissions(path, permissions)
}

// A read-only file can be neither replaced by a rename nor deleted. The
// lint warns of unix, where this makes a file writable by everyone;
// Windows has the one flag.
#[allow(clippy::permissions_set_readonly_false)]
pub fn let_write(path: &Path) -> io::Result<()> {
    let meta = fs::symlink_metadata(path)?;
    let mut permissions = meta.permissions();
    if !permissions.readonly() {
        return Ok(());
    }
    permissions.set_readonly(false);
    fs::set_permissions(path, permissions)
}

// A link to a folder is a different kind of link on Windows, so the target
// decides, read from where the link will be.
pub fn make_link(target: &Path, link: &Path) -> io::Result<()> {
    let base = link.parent().unwrap_or(Path::new("."));
    if base.join(target).is_dir() {
        std::os::windows::fs::symlink_dir(target, link)
    } else {
        std::os::windows::fs::symlink_file(target, link)
    }
}

// NTFS's change time, which any write, rename or attribute change moves on
// and which copies that keep the modified time (Explorer, Copy-Item,
// robocopy) don't carry over. std doesn't read it, so the file is opened for
// its attributes only, whatever else has it open. 0 when it can't be read,
// which leaves the file to be read in full. NTFS counts in 100 nanoseconds
// since 1601; the stamp is nanoseconds since 1970, as on Linux and macOS,
// since undo compares it with when a turn began.
pub fn change_stamp(path: &Path, _: &fs::Metadata) -> i64 {
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_BASIC_INFO, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
        FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, FileBasicInfo,
        GetFileInformationByHandleEx,
    };
    let Ok(file) = OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
    else {
        return 0;
    };
    // SAFETY: FILE_BASIC_INFO is plain numbers, so all zeros is a valid one.
    let mut info: FILE_BASIC_INFO = unsafe { std::mem::zeroed() };
    // SAFETY: the handle is open for as long as `file` lives, and the
    // buffer is a FILE_BASIC_INFO of the size passed.
    let read = unsafe {
        GetFileInformationByHandleEx(
            file.as_raw_handle(),
            FileBasicInfo,
            (&raw mut info).cast(),
            std::mem::size_of::<FILE_BASIC_INFO>() as u32,
        )
    };
    if read == 0 || info.ChangeTime == 0 {
        return 0;
    }
    super::ntfs_stamp(info.ChangeTime)
}

pub fn free_space(path: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let mut free = 0u64;
    // SAFETY: the path is NUL-terminated, and the totals not asked for may
    // be null.
    let read = unsafe {
        GetDiskFreeSpaceExW(
            wide.as_ptr(),
            &mut free,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    (read != 0).then_some(free)
}

pub fn disk_size(meta: &fs::Metadata) -> u64 {
    meta.len().div_ceil(4096).saturating_mul(4096)
}

// FlushFileBuffers wants a handle open for writing; a folder can't be
// flushed.
pub fn sync_written(files: &[PathBuf]) -> io::Result<()> {
    for file in files {
        OpenOptions::new().write(true).open(file)?.sync_all()?;
    }
    Ok(())
}

// File History and the other backup tools keep lists of their own, which
// kennel doesn't touch, so nothing is set.
pub fn leave_out_of_backups(_: &Path) -> io::Result<()> {
    Ok(())
}

#[cfg(test)]
pub fn is_private(_: &Path) -> bool {
    true
}

// A folder under your own %LOCALAPPDATA% is yours alone already.
#[cfg(test)]
pub fn is_private_folder(_: &Path) -> bool {
    true
}

// Needs developer mode or an administrator, as every Windows symlink does.
#[cfg(test)]
pub fn symlink_dir(target: &Path, link: &Path) -> std::io::Result<()> {
    std::os::windows::fs::symlink_dir(target, link)
}

// Windows has no named pipes on the disk: none is made.
#[cfg(test)]
pub fn make_fifo(_: &Path) -> bool {
    false
}

// A path every Windows reads as whole, for tests that need one.
#[cfg(test)]
pub const ROOT: &str = r"C:\";

// What Windows says for a full disk: ERROR_DISK_FULL.
#[cfg(test)]
pub const DISK_FULL: i32 = 112;
