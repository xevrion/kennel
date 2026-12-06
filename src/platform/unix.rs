//! What Linux and macOS do the same way: programs found on PATH by their
//! exec bit, paths resolved by realpath, and file modes.

use std::env;
use std::ffi::OsStr;
use std::fs::{self, DirBuilder, OpenOptions};
use std::io;
use std::os::fd::AsRawFd;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::Command;

pub const SEPARATORS: &[char] = &['/'];

pub const BACKSLASH_ESCAPES: bool = true;

pub fn names_a_path(program: &str) -> bool {
    program.contains('/')
}

pub fn find_program(name: &str) -> Option<PathBuf> {
    find_program_on(name, env::var_os("PATH").as_deref())
}

pub fn find_program_on(name: &str, path: Option<&OsStr>) -> Option<PathBuf> {
    if names_a_path(name) {
        return None;
    }
    super::search_path(&[name], path, is_program)
}

// A file someone may execute. Whether this user may is for exec to say; a
// file without any exec bit is never a program.
pub fn is_program(path: &Path) -> bool {
    fs::metadata(path).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

// Git runs a hook only with an exec bit, as any program, and tries no
// other name for it.
pub fn runs_as_hook(path: &Path) -> bool {
    is_program(path)
}

pub const HOOK_EXTENSION: &str = "";

pub fn canonical(path: &Path) -> PathBuf {
    fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

pub fn file_name(text: &str) -> String {
    text.to_string()
}

// Only a program without a terminal could open a window, and a unix one has
// none to open.
pub fn hide_console(_: &mut Command) {}

// A path as a report from a program writes it (resume.rs): it starts at
// the root.
pub fn absolute_text(text: &str) -> bool {
    super::posix_absolute(text)
}

// Whether kennel keeps and starts programs that reported how to resume
// (resume.rs): not as root, whose rights a resumed program would be given.
pub fn can_resume() -> bool {
    // SAFETY: geteuid only returns a number.
    unsafe { libc::geteuid() != 0 }
}

pub fn run_then_shell(
    shell: &str,
    shell_args: &[String],
    words: &[String],
) -> Option<(String, Vec<String>)> {
    let found = |program: &str| names_a_path(program) || find_program(program).is_some();
    super::sh_then_shell(shell, shell_args, words, found)
}

pub fn never_wait(file: &mut OpenOptions) {
    file.custom_flags(libc::O_NONBLOCK);
}

pub fn private(folder: &mut DirBuilder, file: &mut OpenOptions) {
    folder.mode(0o700);
    file.mode(0o600);
}

// Takes away what the group and everyone else may do, and keeps the
// owner's own bits. Never through a link: chmod would change what it
// names.
pub fn make_private(path: &Path) -> io::Result<()> {
    let meta = fs::symlink_metadata(path)?;
    let mode = meta.permissions().mode() & 0o7777;
    if meta.file_type().is_symlink() || mode & 0o077 == 0 {
        return Ok(());
    }
    fs::set_permissions(path, fs::Permissions::from_mode(mode & !0o077))
}

pub fn file_mode(meta: &fs::Metadata) -> u32 {
    meta.permissions().mode() & 0o7777
}

pub fn set_file_mode(path: &Path, mode: u32) -> io::Result<()> {
    fs::set_permissions(path, fs::Permissions::from_mode(mode & 0o7777))
}

// Replacing or removing a file is up to its folder here, read-only or not.
pub fn let_write(_: &Path) -> io::Result<()> {
    Ok(())
}

pub fn make_link(target: &Path, link: &Path) -> io::Result<()> {
    std::os::unix::fs::symlink(target, link)
}

pub fn disk_size(meta: &fs::Metadata) -> u64 {
    meta.blocks().saturating_mul(512)
}

// statvfs's counts are 64-bit on Linux and 32-bit on macOS, hence the casts.
#[allow(clippy::unnecessary_cast)]
pub fn free_space(path: &Path) -> Option<u64> {
    use std::os::unix::ffi::OsStrExt;
    let path = std::ffi::CString::new(path.as_os_str().as_bytes()).ok()?;
    // SAFETY: statvfs is plain numbers, so all zeros is a valid one.
    let mut stat: libc::statvfs = unsafe { std::mem::zeroed() };
    // SAFETY: the path is NUL-terminated and stat is a statvfs to fill.
    if unsafe { libc::statvfs(path.as_ptr(), &mut stat) } != 0 {
        return None;
    }
    Some((stat.f_bavail as u64).saturating_mul(stat.f_frsize as u64))
}

pub fn change_stamp(_: &Path, meta: &fs::Metadata) -> i64 {
    meta.ctime()
        .saturating_mul(1_000_000_000)
        .saturating_add(meta.ctime_nsec())
}

// Each file, then each folder they were renamed into. fsync, not std's
// sync_all: on macOS that is F_FULLFSYNC, which waits on the drive's own
// cache and costs ten times more for each of thousands of files.
pub fn sync_each(files: &[PathBuf]) -> io::Result<()> {
    let mut folders: Vec<&Path> = Vec::new();
    for file in files {
        fsync(file)?;
        if let Some(parent) = file.parent()
            && !folders.contains(&parent)
        {
            folders.push(parent);
        }
    }
    for folder in folders {
        fsync(folder)?;
    }
    Ok(())
}

fn fsync(path: &Path) -> io::Result<()> {
    let file = fs::File::open(path)?;
    // SAFETY: the descriptor is open for as long as `file` lives.
    if unsafe { libc::fsync(file.as_raw_fd()) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(test)]
pub fn is_private(path: &Path) -> bool {
    fs::metadata(path).is_ok_and(|m| m.permissions().mode() & 0o777 == 0o600)
}

#[cfg(test)]
pub fn is_private_folder(path: &Path) -> bool {
    fs::metadata(path).is_ok_and(|m| m.permissions().mode() & 0o777 == 0o700)
}

#[cfg(test)]
pub fn symlink_dir(target: &Path, link: &Path) -> std::io::Result<()> {
    std::os::unix::fs::symlink(target, link)
}

// A named pipe at `path`, which reading would wait on forever, or false
// when it couldn't be made.
#[cfg(test)]
pub fn make_fifo(path: &Path) -> bool {
    use std::os::unix::ffi::OsStrExt;
    let Ok(path) = std::ffi::CString::new(path.as_os_str().as_bytes()) else {
        return false;
    };
    // SAFETY: the path is NUL-terminated.
    unsafe { libc::mkfifo(path.as_ptr(), 0o644) == 0 }
}

#[cfg(test)]
pub const ROOT: &str = "/";

// ENOSPC.
#[cfg(test)]
pub const DISK_FULL: i32 = 28;
