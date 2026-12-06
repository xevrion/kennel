//! Linux: the home folder from $HOME, state under XDG_STATE_HOME, the shell
//! $SHELL names, and programs found on PATH by their exec bit.

use std::env;
use std::fs::File;
use std::io;
use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};

pub use super::unix::{
    BACKSLASH_ESCAPES, HOOK_EXTENSION, SEPARATORS, absolute_text, can_resume, canonical,
    change_stamp, disk_size, file_mode, file_name, find_program, find_program_on, free_space,
    hide_console, is_program, let_write, make_link, make_private, names_a_path, never_wait,
    private, run_then_shell, runs_as_hook, set_file_mode,
};
#[cfg(test)]
pub use super::unix::{DISK_FULL, ROOT, is_private, is_private_folder, make_fifo, symlink_dir};

pub const INHERITED_EXTRA: &[&str] = &[];
pub const INHERITED_PREFIXES_EXTRA: &[&str] = &[];

pub fn home_dir() -> PathBuf {
    env::var_os("HOME").map_or_else(|| PathBuf::from("/"), PathBuf::from)
}

pub fn state_dir() -> PathBuf {
    super::xdg_state_dir(env::var_os("XDG_STATE_HOME"), env::var_os("HOME"))
}

pub fn default_shell() -> (String, Vec<String>) {
    (
        super::shell_or(env::var("SHELL").ok(), "/bin/sh"),
        Vec::new(),
    )
}

// Linux file names keep their case, so two paths are the same folder only
// when they resolve to the very same bytes.
pub fn same_path(a: &Path, b: &Path) -> bool {
    canonical(a) == canonical(b)
}

pub fn same_folder_text(a: &Path, b: &Path) -> bool {
    a == b
}

// Past this many files one syncfs is cheaper than a sync each: the first
// snapshot of a project writes thousands.
const SYNC_EACH_UP_TO: usize = 64;

pub fn sync_written(files: &[PathBuf]) -> io::Result<()> {
    let Some(first) = files.first().filter(|_| files.len() > SYNC_EACH_UP_TO) else {
        return super::unix::sync_each(files);
    };
    let file = File::open(first)?;
    // SAFETY: the descriptor is open for as long as `file` lives.
    if unsafe { libc::syncfs(file.as_raw_fd()) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

// Linux has no one mark every backup tool reads, so nothing is set.
pub fn leave_out_of_backups(_: &Path) -> io::Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    #[test]
    fn programs_need_the_exec_bit() {
        assert!(find_program("sh").is_some_and(|p| p.is_absolute()));
        assert!(find_program("kennel-no-such-program").is_none());
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("script");
        fs::write(&file, "#!/bin/sh\n").unwrap();
        assert!(!is_program(&file));
        fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(is_program(&file));
        assert!(!is_program(tmp.path()));
        // Only on the PATH it is given.
        let path = tmp.path().as_os_str();
        assert_eq!(find_program_on("script", Some(path)), Some(file));
        assert_eq!(find_program_on("script", None), None);
        assert_eq!(find_program_on("sh", Some(path)), None);
    }

    #[test]
    fn a_path_is_never_looked_up_on_path() {
        assert!(names_a_path("./sh"));
        assert!(names_a_path("/bin/sh"));
        assert!(names_a_path("bin/sh"));
        assert!(!names_a_path("sh"));
        // Joined onto each PATH folder, "./sh" would turn up as /usr/bin/./sh.
        assert_eq!(find_program("./sh"), None);
        assert_eq!(find_program("bin/sh"), None);
    }

    #[test]
    fn paths_are_the_same_through_links_and_dots_but_not_case() {
        let tmp = tempfile::tempdir().unwrap();
        let work = tmp.path().join("Work");
        fs::create_dir(&work).unwrap();
        let link = tmp.path().join("link");
        symlink_dir(&work, &link).unwrap();
        assert!(same_path(&work, &link));
        assert!(same_path(&work, &tmp.path().join("Work/../Work")));
        assert!(!same_path(&work, &tmp.path().join("work")));
        // A folder that is gone compares as written.
        let gone = Path::new("/kennel-no-such-folder/x");
        assert!(same_path(gone, gone));
        assert_eq!(canonical(gone), gone);
    }
}
