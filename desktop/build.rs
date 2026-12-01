//! On Windows, gives kennel-desktop.exe the kennel icon and the name and
//! version that Explorer, Task Manager and Apps show. GPUI loads icon 1 from
//! the running program for its window and taskbar button, so that id
//! matters. Every other system skips all of this.
//!
//! The resource script is written out here with absolute paths rather than
//! kept as a file, because llvm-rc (cross-building from Linux) and rc.exe
//! look for relative paths in different places.

use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/kennel.ico");
    // The target's system, not the one running this script: a Windows build
    // cross-compiled on Linux needs the resources too.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let env = |key: &str| std::env::var(key).unwrap();
    let icon = PathBuf::from(env("CARGO_MANIFEST_DIR")).join("assets/kennel.ico");
    let version = env("CARGO_PKG_VERSION");
    let numbers = format!(
        "{},{},{},0",
        env("CARGO_PKG_VERSION_MAJOR"),
        env("CARGO_PKG_VERSION_MINOR"),
        env("CARGO_PKG_VERSION_PATCH"),
    );
    let name = env("CARGO_PKG_NAME");
    let script = format!(
        r#"1 ICON "{icon}"

1 VERSIONINFO
FILEVERSION {numbers}
PRODUCTVERSION {numbers}
FILEOS 0x40004
FILETYPE 0x1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904b0"
    BEGIN
      VALUE "CompanyName", "Kennel"
      VALUE "FileDescription", "Kennel"
      VALUE "FileVersion", "{version}"
      VALUE "InternalName", "{name}"
      VALUE "LegalCopyright", "Copyright Yash Bavadiya, {license} license"
      VALUE "OriginalFilename", "{name}.exe"
      VALUE "ProductName", "Kennel"
      VALUE "ProductVersion", "{version}"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
"#,
        // Forward slashes work for both compilers and need no escaping.
        icon = icon.display().to_string().replace('\\', "/"),
        license = env("CARGO_PKG_LICENSE"),
    );
    let rc = PathBuf::from(env("OUT_DIR")).join("kennel.rc");
    std::fs::write(&rc, script).unwrap();
    embed_resource::compile(&rc, embed_resource::NONE)
        .manifest_required()
        .unwrap();
}
