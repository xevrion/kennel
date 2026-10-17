// How much memory a tab's programs use, and whether a shell is busy running
// something, read through platform::memory. A reading the system can't give
// is None, which callers take as "unknown", so no tab is ever slept on a
// guess.

use std::path::Path;

use kennel::platform::{find_program, is_program, names_a_path};

use crate::platform::memory;

// One tab's program and everything it started.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Reading {
    // In bytes: PSS where the kernel lets us read it, so libraries shared by
    // several processes count once, else RSS.
    pub bytes: Option<u64>,
    // Whether sleeping the tab would kill something still at work: a job
    // its shell runs or has stopped, or a command its agent started.
    pub busy: Option<bool>,
}

#[derive(Debug, Default)]
pub struct Sample {
    // kennel's own process, without the tabs.
    pub own: Option<u64>,
    // (tab id, pid, reading) for each root asked about.
    pub tabs: Vec<(u64, u32, Reading)>,
}

// Reads every root's process tree. It walks every process on the system, so
// it runs off the UI thread. `roots` are (tab id, pid of the tab's program).
pub fn sample(roots: &[(u64, u32)]) -> Sample {
    memory::sample(roots)
}

// "810 MB", "2.4 GB": two digits at most, so the few megabytes an agent's
// memory moves between readings neither flicker on screen nor redraw it.
pub fn size(bytes: u64) -> String {
    let mb = bytes as f64 / (1024.0 * 1024.0);
    if mb < 99.5 {
        format!("{} MB", mb.round().max(1.0))
    } else if mb < 995.0 {
        format!("{} MB", (mb / 10.0).round() * 10.0)
    } else if mb < 9.95 * 1024.0 {
        format!("{:.1} GB", mb / 1024.0)
    } else {
        format!("{:.0} GB", mb / 1024.0)
    }
}

// Whether the program a command line starts is there to run: its first word
// as an executable file when it is a path, else found on PATH. It reads the
// disk, so it runs off the UI thread. For the welcome screen and the new tab
// dialog, which come after it.
#[allow(dead_code)]
pub fn installed(command_line: &str) -> bool {
    let Some(program) = command_line.split_whitespace().next() else {
        return false;
    };
    if names_a_path(program) {
        return Path::new(program).is_absolute() && is_program(Path::new(program));
    }
    find_program(program).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn installed_programs_are_found_by_path_or_on_path() {
        assert!(installed("sh -c 'exit 0'"));
        assert!(installed("/bin/sh"));
        assert!(!installed("kennel-no-such-program --flag"));
        assert!(!installed(""));
        // A relative path depends on where it runs from, so it never counts.
        assert!(!installed("./sh"));
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("not-runnable");
        std::fs::write(&file, "#!/bin/sh\n").unwrap();
        assert!(!installed(file.to_str().unwrap()));
    }

    #[test]
    fn sizes_read_like_a_person_would_say_them() {
        const MB: u64 = 1024 * 1024;
        assert_eq!(size(0), "1 MB");
        assert_eq!(size(42 * MB + 100), "42 MB");
        // A few megabytes either way, as an agent's memory moves between
        // readings, reads the same.
        assert_eq!(size(812 * MB + 100), "810 MB");
        assert_eq!(size(808 * MB), "810 MB");
        assert_eq!(size(99 * MB + MB / 2 + 1), "100 MB");
        assert_eq!(size(990 * MB), "990 MB");
        assert_eq!(size(999 * MB), "1.0 GB");
        assert_eq!(size(2458 * MB), "2.4 GB");
        assert_eq!(size(12 * 1024 * MB), "12 GB");
    }
}
