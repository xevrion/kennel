//! Linux: the home folder from $HOME, state under XDG_STATE_HOME, the shell
//! $SHELL names, and programs found on PATH by their exec bit.

use std::env;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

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

pub fn names_a_path(program: &str) -> bool {
    program.contains('/')
}

pub fn find_program(name: &str) -> Option<PathBuf> {
    if names_a_path(name) {
        return None;
    }
    super::search_path(&[name], env::var_os("PATH").as_deref(), is_program)
}

// A file someone may execute. Whether this user may is for exec to say; a
// file without any exec bit is never a program.
pub fn is_program(path: &Path) -> bool {
    fs::metadata(path).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

#[cfg(test)]
mod tests {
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
}
