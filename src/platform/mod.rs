//! Everything in the core library that depends on the operating system,
//! behind one interface shared by the TUI and the desktop app.
//!
//! The rest of the library calls what's re-exported here and never asks which
//! system it runs on. Each system has one file that provides every item below
//! with the same signature, so a port is a matter of writing that file, and
//! the compiler lists exactly what's still missing. No `cfg` on the target
//! system belongs anywhere else.
//!
//! What stays the same everywhere (searching a PATH, the XDG rules, which
//! shell a variable names) is written here as plain functions that take their
//! inputs as arguments, so the tests for every system run on any of them.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
use linux as imp;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
use macos as imp;

#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows as imp;

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
compile_error!(
    "kennel runs on Linux so far, with macOS and Windows on the way. A port means adding a \
     file next to linux.rs that provides the same items."
);

// Where the user's files are, and where kennel keeps its own: tabs.json, the
// lock, desktop.json and the rest. KENNEL_STATE_DIR outranks state_dir on
// every system; state.rs checks it first.
pub use imp::{home_dir, state_dir};

// The shell a new shell tab runs, with the arguments it starts with.
pub use imp::default_shell;

// Whether a program is there to run. `names_a_path` tells a path ("./x",
// "/usr/bin/x", and on Windows "C:\x" or "x\y") from a bare name; a path is
// checked with `is_program` as it is, and only a bare name is looked up on
// PATH by `find_program`, the way the system would when it starts it.
// `find_program` never searches for a path and returns None for one.
pub use imp::{find_program, is_program, names_a_path};

// Variables from the terminal kennel was started in that must not reach a
// tab, on top of the ones every system shares (see launch.rs).
pub use imp::{INHERITED_EXTRA, INHERITED_PREFIXES_EXTRA};

// The XDG base directory rule for the state folder: an absolute
// XDG_STATE_HOME, else `.local/state` in the home folder. The spec calls a
// relative XDG_STATE_HOME invalid, to be ignored.
pub(crate) fn xdg_state_dir(xdg: Option<OsString>, home: Option<OsString>) -> PathBuf {
    if let Some(xdg) = xdg.map(PathBuf::from).filter(|d| d.is_absolute()) {
        return xdg.join("kennel");
    }
    let home = home.map(PathBuf::from).unwrap_or_default();
    home.join(".local/state/kennel")
}

// The shell a variable like $SHELL names, or `fallback` when it is unset or
// empty.
pub(crate) fn shell_or(var: Option<String>, fallback: &str) -> String {
    var.filter(|s| !s.is_empty())
        .unwrap_or_else(|| fallback.into())
}

// The first of `names` in a PATH-style list of folders that `runnable`
// accepts, trying every name in one folder before the next folder, as a shell
// does. Several names are for systems that add extensions to a bare one.
pub(crate) fn search_path(
    names: &[&str],
    path: Option<&OsStr>,
    runnable: impl Fn(&Path) -> bool,
) -> Option<PathBuf> {
    std::env::split_paths(path?)
        .flat_map(|dir| names.iter().map(move |name| dir.join(name)))
        .find(|candidate| runnable(candidate))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn os(s: &str) -> Option<OsString> {
        Some(s.into())
    }

    #[test]
    fn the_xdg_state_folder_wins_only_when_absolute() {
        assert_eq!(
            xdg_state_dir(os("/x"), os("/h")),
            PathBuf::from("/x/kennel")
        );
        assert_eq!(
            xdg_state_dir(os("rel"), os("/h")),
            PathBuf::from("/h/.local/state/kennel")
        );
        assert_eq!(
            xdg_state_dir(None, os("/h")),
            PathBuf::from("/h/.local/state/kennel")
        );
    }

    #[test]
    fn shell_falls_back_when_unset_or_empty() {
        assert_eq!(shell_or(None, "/bin/sh"), "/bin/sh");
        assert_eq!(shell_or(Some(String::new()), "/bin/sh"), "/bin/sh");
        assert_eq!(
            shell_or(Some("/usr/bin/zsh".into()), "/bin/sh"),
            "/usr/bin/zsh"
        );
    }

    #[test]
    fn path_search_takes_the_first_folder_that_has_it() {
        let listing = ["/a/tool.cmd", "/b/tool", "/b/tool.exe", "/c/other"];
        let runnable = |p: &Path| listing.iter().any(|l| Path::new(l) == p);
        let path = std::env::join_paths(["/a", "/b", "/c"]).unwrap();
        let path = Some(path.as_os_str());
        assert_eq!(
            search_path(&["tool"], path, runnable),
            Some(PathBuf::from("/b/tool"))
        );
        // Every name in a folder before the next folder.
        assert_eq!(
            search_path(&["tool.exe", "tool.cmd"], path, runnable),
            Some(PathBuf::from("/a/tool.cmd"))
        );
        assert_eq!(search_path(&["nope"], path, runnable), None);
        assert_eq!(search_path(&["tool"], None, runnable), None);
    }
}
