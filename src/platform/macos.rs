//! macOS: a unix like Linux, with kennel's files in Application Support,
//! the shell started as a login shell the way Terminal.app starts it, and
//! file names that ignore case.

use std::env;
use std::path::{Path, PathBuf};

pub use super::unix::{
    BACKSLASH_ESCAPES, NO_TUI, SEPARATORS, canonical, file_name, find_program, hide_console,
    is_program, names_a_path, private, stdin_ready,
};
#[cfg(test)]
pub use super::unix::{is_private, symlink_dir};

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

// zsh has been the shell of new accounts since macOS 10.15. As a login
// shell it reads .zprofile, where Homebrew's installer puts its PATH, as
// every terminal on the Mac does.
pub fn default_shell() -> (String, Vec<String>) {
    (
        super::shell_or(env::var("SHELL").ok(), "/bin/zsh"),
        vec!["-l".into()],
    )
}

// APFS ignores case unless it was formatted not to, which few are, so
// `~/Coding/API` and `~/coding/api` are one folder.
pub fn same_path(a: &Path, b: &Path) -> bool {
    super::same_text(&canonical(a), &canonical(b), false)
}

pub fn same_folder_text(a: &Path, b: &Path) -> bool {
    super::same_text(a, b, false)
}
