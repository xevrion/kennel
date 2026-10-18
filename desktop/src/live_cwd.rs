// The folder a tab's program is in right now, which for a shell is wherever
// you cd'd to, so a relative path it printed resolves against that.
//
// Linux only: this reads /proc. It belongs in the platform module once the
// port lands; elsewhere it returns None and paths resolve against the tab's
// own folder.

use std::path::PathBuf;

#[cfg(target_os = "linux")]
pub fn of(pid: u32) -> Option<PathBuf> {
    std::fs::read_link(format!("/proc/{pid}/cwd")).ok()
}

#[cfg(not(target_os = "linux"))]
pub fn of(_pid: u32) -> Option<PathBuf> {
    None
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    #[test]
    fn our_own_folder_reads_back() {
        let here = std::env::current_dir().unwrap();
        assert_eq!(super::of(std::process::id()), Some(here));
    }
}
