// How much memory and CPU time a tab's programs use, and whether a shell is
// busy running something, read through platform::memory. A reading the
// system can't give is None, which callers take as "unknown", so no tab is
// ever slept on a guess.

use std::ffi::{OsStr, OsString};
use std::path::Path;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use kennel::platform::{find_program_on, is_program, names_a_path};

use crate::platform::memory;
pub use crate::platform::memory::METHOD;
pub use crate::platform::{Reading, Sample};
use crate::statusline;

// Reads every root's process tree. It reads the tabs' processes, which can
// mean every process on the system, so it runs off the UI thread. `roots` are (tab id, pid of the tab's program).
pub fn sample(roots: &[(u64, u32)]) -> Sample {
    memory::sample(roots)
}

// The ports each root's tab listens on that its row shows, lowest first
// without the ones the system picked (platform::shown_ports), or None where
// its processes can't be read. It reads the tabs' processes and the
// system's socket table, so it runs off the UI thread. `roots` as sample's.
pub fn ports(roots: &[(u64, u32)]) -> Vec<(u64, u32, Option<Vec<u16>>)> {
    let pids: Vec<u32> = roots.iter().map(|&(_, pid)| pid).collect();
    let found = crate::platform::process::listening(&pids);
    roots
        .iter()
        .zip(found)
        .map(|(&(tab, pid), ports)| (tab, pid, ports.map(crate::platform::shown_ports)))
        .collect()
}

// How long kennel took to start: from main, which calls `started`, to the
// first frame of its window on screen, after which `drawn` is called as the
// next frame starts (main.rs). Set once; a window opened again later never
// changes it.
static STARTED: OnceLock<Instant> = OnceLock::new();
static DRAWN: OnceLock<Duration> = OnceLock::new();

pub fn started() {
    let _ = STARTED.set(Instant::now());
}

pub fn drawn() {
    if let Some(at) = STARTED.get() {
        let _ = DRAWN.set(at.elapsed());
    }
}

pub fn startup() -> Option<Duration> {
    DRAWN.get().copied()
}

// "810 MB", "2.4 GB": two digits at most, so the few megabytes an agent's
// memory moves between readings neither flicker on screen nor redraw it.
pub fn size(bytes: u64) -> String {
    match shown(bytes) {
        Shown::Mb(mb) => format!("{mb} MB"),
        Shown::GbTenths(tenths) => format!("{}.{} GB", tenths / 10, tenths % 10),
        Shown::Gb(gb) => format!("{gb} GB"),
    }
}

// What `size` shows, in tenths of a megabyte, so a list sorted by it reads
// in order and two tabs that both show "810 MB" tie however many bytes
// apart they are.
pub fn shown_order(bytes: u64) -> u64 {
    match shown(bytes) {
        Shown::Mb(mb) => mb * 10,
        Shown::GbTenths(tenths) => tenths * 1024,
        Shown::Gb(gb) => gb * 10240,
    }
}

enum Shown {
    Mb(u64),
    GbTenths(u64),
    Gb(u64),
}

fn shown(bytes: u64) -> Shown {
    let mb = bytes as f64 / (1024.0 * 1024.0);
    if mb < 99.5 {
        Shown::Mb(mb.round().max(1.0) as u64)
    } else if mb < 995.0 {
        Shown::Mb((mb / 10.0).round() as u64 * 10)
    } else if mb < 9.95 * 1024.0 {
        Shown::GbTenths((mb / 1024.0 * 10.0).round() as u64)
    } else {
        Shown::Gb((mb / 1024.0).round() as u64)
    }
}

// The PATH a new tab starts with before its own variables, read again on
// every call. It is kennel's own on Linux and macOS, but on Windows
// portable-pty builds it from the registry, so a program installed after
// kennel started is on it. Reads the registry there, so off the UI thread.
pub fn tab_path() -> Option<OsString> {
    portable_pty::CommandBuilder::new_default_prog()
        .get_env("PATH")
        .map(OsStr::to_os_string)
}

// Whether the program a command line starts is there to run: its first word
// as an executable file when it is a path, else found on `path`, which is
// `tab_path()` for what a tab would find. It reads the disk, so it runs off
// the UI thread. For the welcome screen and the new tab dialog.
pub fn installed(command_line: &str, path: Option<&OsStr>) -> bool {
    let Some(program) = command_line.split_whitespace().next() else {
        return false;
    };
    if names_a_path(program) {
        return Path::new(program).is_absolute() && is_program(Path::new(program));
    }
    find_program_on(program, path).is_some()
}

// As `installed`, for a tab in a folder whose variables are `vars`: the last
// PATH they set is the one the tab searches, else `path`.
pub fn installed_with(command_line: &str, vars: &[(String, String)], path: Option<&OsStr>) -> bool {
    match vars.iter().rev().find(|(key, _)| statusline::is_path(key)) {
        Some((_, own)) => installed(command_line, Some(OsStr::new(own))),
        None => installed(command_line, path),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_that_sets_path_is_searched_on_its_own_path() {
        let tmp = tempfile::tempdir().unwrap();
        let bin = tmp.path().join("bin");
        std::fs::create_dir(&bin).unwrap();
        let name = "kennel-test-agent";
        let file = bin.join(format!(
            "{name}{}",
            crate::platform::process::PROGRAM_EXTENSION
        ));
        std::fs::write(&file, "#!/bin/sh\n").unwrap();
        crate::platform::process::make_executable(&file);
        let path = std::env::join_paths([&bin]).unwrap();
        let vars = vec![("PATH".to_string(), path.into_string().unwrap())];
        let tabs = tab_path();
        let tabs = tabs.as_deref();
        assert!(!installed(name, tabs));
        assert!(installed_with(name, &vars, tabs));
        assert!(!installed_with(name, &[], tabs));
        // A PATH without it hides what a tab's own has.
        let empty = vec![("PATH".to_string(), tmp.path().display().to_string())];
        assert!(installed_with("sh", &[], tabs));
        assert!(!installed_with("sh", &empty, tabs));
    }

    // On Windows the PATH a tab gets comes from the registry, so a program
    // installed while kennel runs is on it and not on kennel's own: the
    // check goes by the PATH it is given, never kennel's.
    #[test]
    fn a_program_on_the_path_a_tab_gets_counts_though_kennel_never_saw_it() {
        let tmp = tempfile::tempdir().unwrap();
        let bin = tmp.path().join("new");
        std::fs::create_dir(&bin).unwrap();
        let name = "kennel-test-just-installed";
        let file = bin.join(format!(
            "{name}{}",
            crate::platform::process::PROGRAM_EXTENSION
        ));
        std::fs::write(&file, "#!/bin/sh\n").unwrap();
        crate::platform::process::make_executable(&file);
        let fresh = std::env::join_paths([&bin]).unwrap();
        assert!(std::env::var_os("PATH").is_none_or(|own| own != fresh));
        assert!(installed(name, Some(&fresh)));
        assert!(installed(&format!("{name} --flag"), Some(&fresh)));
        assert!(installed_with(name, &[], Some(&fresh)));
        assert!(!installed(name, None));
        // And kennel's own PATH no longer counts when the tab's lacks it.
        assert!(!installed("sh", Some(tmp.path().as_os_str())));
    }

    #[test]
    fn a_tab_starts_with_kennels_own_path_on_linux_and_macos() {
        if crate::platform::SYSTEM != crate::platform::System::Windows {
            assert_eq!(tab_path(), std::env::var_os("PATH"));
        }
    }

    #[test]
    fn installed_programs_are_found_by_path_or_on_path() {
        let tabs = tab_path();
        let installed = |line: &str| installed(line, tabs.as_deref());
        assert!(installed("sh -c 'exit 0'"));
        // A whole path to a program, as this system has one.
        let this = std::env::current_exe().unwrap();
        assert!(installed(this.to_str().unwrap()));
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
    fn kennel_reads_its_own_memory_and_cpu_time_on_every_system() {
        let before = sample(&[]);
        assert!(before.own.is_some_and(|bytes| bytes > 0));
        assert!(before.tabs.is_empty());
        let cpu = before
            .cpu
            .expect("the system says how much CPU kennel used");
        // Work for a while, so the system's clock for this process moves on
        // however coarse it is.
        let until = Instant::now() + Duration::from_millis(150);
        let mut spin = 0u64;
        while Instant::now() < until {
            spin = std::hint::black_box(spin.wrapping_add(1));
        }
        let after = sample(&[]).cpu.unwrap();
        assert!(after > cpu, "{after:?} after {cpu:?}");
    }

    // A tab's CPU time, read the way runaway.rs reads it, with this very
    // process standing in for the tab's program: it grows by about the time
    // spent working, in time and not in some clock's ticks.
    #[test]
    fn a_tab_reads_the_cpu_time_its_programs_used_on_every_system() {
        let me = std::process::id();
        let cpu = |s: Sample| s.tabs[0].2.cpu.expect("the system says a tab's CPU time");
        let before = cpu(sample(&[(1, me)]));
        let until = Instant::now() + Duration::from_millis(300);
        let mut spin = 0u64;
        while Instant::now() < until {
            spin = std::hint::black_box(spin.wrapping_add(1));
        }
        let used = cpu(sample(&[(1, me)])) - before;
        assert!(used >= Duration::from_millis(150), "{used:?}");
    }

    // A dev server standing in for one a tab starts: a child listening on a
    // port of its own, which this process stands in for the tab's program
    // of. Port 0 would be one the system picks, which a row leaves out.
    #[test]
    fn a_tab_reads_the_port_its_dev_server_listens_on_on_every_system() {
        let listener = (3100..3200)
            .find_map(|port| std::net::TcpListener::bind(("127.0.0.1", port)).ok())
            .expect("a free port between 3100 and 3199");
        let port = listener.local_addr().unwrap().port();
        let found = ports(&[(1, std::process::id()), (2, u32::MAX)]);
        drop(listener);
        assert_eq!(found[0].0, 1);
        assert!(found[0].2.as_ref().unwrap().contains(&port), "{found:?}");
        assert_eq!(found[1].2, None);
        let after = ports(&[(1, std::process::id())]);
        assert!(!after[0].2.as_ref().unwrap().contains(&port), "{after:?}");
    }

    #[test]
    fn startup_is_unknown_until_the_first_frame_and_then_never_changes() {
        // Tests share the process, so this one owns both marks.
        assert_eq!(startup(), None);
        drawn();
        assert_eq!(startup(), None, "a frame before main is not a startup");
        started();
        std::thread::sleep(Duration::from_millis(5));
        drawn();
        let first = startup().unwrap();
        assert!(first >= Duration::from_millis(5));
        std::thread::sleep(Duration::from_millis(5));
        drawn();
        started();
        assert_eq!(startup(), Some(first));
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

    #[test]
    fn sizes_that_read_the_same_tie_and_the_rest_sort_as_they_read() {
        const MB: u64 = 1024 * 1024;
        assert_eq!(shown_order(812 * MB + 100), shown_order(808 * MB));
        let ladder = [
            0,
            42 * MB,
            99 * MB,
            100 * MB,
            990 * MB,
            999 * MB,
            2458 * MB,
            9 * 1024 * MB + 1000 * MB,
            12 * 1024 * MB,
        ];
        for pair in ladder.windows(2) {
            assert!(
                shown_order(pair[0]) < shown_order(pair[1]),
                "{} before {}",
                size(pair[0]),
                size(pair[1])
            );
        }
    }
}
