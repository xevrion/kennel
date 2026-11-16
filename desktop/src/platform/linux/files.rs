//! Editors are found on PATH alone, and the file managers differ by
//! desktop, so a file is shown by opening the folder it is in.

use std::path::Path;
use std::process::Command;

use crate::platform::EditorApp;

pub fn editor_apps() -> Vec<EditorApp> {
    Vec::new()
}

pub fn reveal(_: &Path) -> Option<Command> {
    None
}
