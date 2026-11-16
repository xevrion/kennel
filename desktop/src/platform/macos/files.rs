//! Editors installed as apps, and Finder. An app dragged into Applications
//! puts nothing on PATH, so its command line program is looked for inside
//! its bundle (platform::mac_editor_apps has the list).

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::platform::{EditorApp, mac_editor_apps};

pub fn editor_apps() -> Vec<EditorApp> {
    let mut folders = vec![PathBuf::from("/Applications")];
    if let Some(home) = std::env::var_os("HOME") {
        folders.push(PathBuf::from(home).join("Applications"));
    }
    mac_editor_apps(&folders, kennel::platform::is_program)
}

// Finder opens the folder with the file picked out in it.
pub fn reveal(path: &Path) -> Option<Command> {
    let mut command = Command::new("/usr/bin/open");
    command.arg("-R").arg(path);
    Some(command)
}
