//! Editors put their command on PATH when they install (code.cmd and the
//! like, found through PATHEXT), so none are looked for elsewhere. File
//! Explorer shows a file picked out in its folder.

use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::Command;

use crate::platform::EditorApp;

pub fn editor_apps() -> Vec<EditorApp> {
    Vec::new()
}

// explorer reads its command line itself and wants the path quoted after
// the comma, which Rust's quoting of one argument would not do. A Windows
// path can't hold a `"`, so the quotes can't be broken out of. A
// `\\?\` path would open its folder without picking the file out.
pub fn reveal(path: &Path) -> Option<Command> {
    let path = crate::platform::without_verbatim(path.to_str()?);
    if path.contains('"') {
        return None;
    }
    let mut command = Command::new("explorer.exe");
    command.raw_arg(format!("/select,\"{path}\""));
    Some(command)
}
