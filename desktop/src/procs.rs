// How much memory a tab's programs use, and whether a shell is busy running
// something, read from /proc. Linux only for now: elsewhere every reading is
// None, which callers take as "unknown", so no tab is ever slept on a guess.

use std::process::Child;
use std::thread;
use std::time::{Duration, Instant};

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

// Reads every root's process tree. It walks /proc, so it runs off the UI
// thread. `roots` are (tab id, pid of the tab's program).
pub fn sample(roots: &[(u64, u32)]) -> Sample {
    imp::sample(roots)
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

// Stops a child spawned with process_group(0) and whatever it started that
// is still in its group: a wrapper like npm's `codex` script, or `sh -c`,
// passes a kill to nobody, so killing only the child leaves the real work
// running. SIGTERM first so it can tidy up, SIGKILL once the child is gone
// or `grace` is up, then the child is reaped.
pub fn stop_group(child: &mut Child, grace: Duration) {
    let Ok(group) = i32::try_from(child.id()) else {
        let _ = child.kill();
        let _ = child.wait();
        return;
    };
    // SAFETY: killpg only sends a signal; the group is the child's own,
    // which its pid names while the child is not reaped yet.
    unsafe { libc::killpg(group, libc::SIGTERM) };
    let deadline = Instant::now() + grace;
    while Instant::now() < deadline && !matches!(child.try_wait(), Ok(Some(_))) {
        thread::sleep(Duration::from_millis(20));
    }
    // SAFETY: as above; a group keeps its id while anything in it lives.
    // Something in it that ignored SIGTERM, or outlived the child, goes now.
    unsafe { libc::killpg(group, libc::SIGKILL) };
    let _ = child.wait();
}

// Whether the program a command line starts is there to run: its first word
// as an executable file when it is a path, else found on PATH. It reads the
// disk, so it runs off the UI thread. For the welcome screen and the new tab
// dialog, which come after it.
#[allow(dead_code)]
pub fn installed(command_line: &str) -> bool {
    use std::os::unix::fs::PermissionsExt;
    use std::path::Path;
    let runnable = |path: &Path| {
        std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    };
    let Some(program) = command_line.split_whitespace().next() else {
        return false;
    };
    if program.contains('/') {
        return Path::new(program).is_absolute() && runnable(Path::new(program));
    }
    std::env::var_os("PATH")
        .is_some_and(|path| std::env::split_paths(&path).any(|dir| runnable(&dir.join(program))))
}

// Whether a process is still there and not just waiting to be reaped.
#[cfg(test)]
pub fn alive(pid: u32) -> bool {
    std::fs::read_to_string(format!("/proc/{pid}/stat")).is_ok_and(|stat| {
        stat.rsplit_once(')')
            .and_then(|(_, rest)| rest.split_whitespace().next())
            .is_some_and(|state| state != "Z")
    })
}

#[cfg(not(target_os = "linux"))]
mod imp {
    use super::{Reading, Sample};

    pub fn sample(roots: &[(u64, u32)]) -> Sample {
        Sample {
            own: None,
            tabs: roots
                .iter()
                .map(|&(tab, pid)| (tab, pid, Reading::default()))
                .collect(),
        }
    }
}

#[cfg(target_os = "linux")]
mod imp {
    use std::collections::HashMap;
    use std::fs;

    use super::{Reading, Sample};

    // The fields of /proc/PID/stat this module looks at.
    pub struct Stat {
        // Named sh, bash, zsh, fish or dash.
        pub shell: bool,
        // 'T' or 't' when stopped.
        pub state: char,
        pub ppid: u32,
        pub pgrp: i32,
        pub session: i32,
        // The controlling terminal, 0 for none.
        pub tty: i32,
        // The terminal's foreground process group.
        pub tpgid: i32,
    }

    pub fn sample(roots: &[(u64, u32)]) -> Sample {
        let table = processes();
        let children = children(&table);
        let tabs = roots
            .iter()
            .map(|&(tab, pid)| {
                let tree = tree(pid, &table, &children);
                let reading = Reading {
                    bytes: total(&tree),
                    busy: busy(pid, &tree, &table),
                };
                (tab, pid, reading)
            })
            .collect();
        Sample {
            own: memory(std::process::id()),
            tabs,
        }
    }

    fn processes() -> HashMap<u32, Stat> {
        let Ok(dir) = fs::read_dir("/proc") else {
            return HashMap::new();
        };
        dir.flatten()
            .filter_map(|entry| entry.file_name().to_str()?.parse::<u32>().ok())
            .filter_map(|pid| {
                let text = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
                Some((pid, parse_stat(&text)?))
            })
            .collect()
    }

    pub fn children(table: &HashMap<u32, Stat>) -> HashMap<u32, Vec<u32>> {
        let mut children: HashMap<u32, Vec<u32>> = HashMap::new();
        for (&pid, stat) in table {
            children.entry(stat.ppid).or_default().push(pid);
        }
        children
    }

    // The process and the descendants that end with it, the process first.
    // A child that started a session of its own (setsid) and is no shell is
    // a daemon, like `claude daemon run`: closing the tab's terminal does not
    // reach it, so neither its memory nor its children's count as the tab's.
    // A shell in a session of its own is a command an agent runs, which does
    // end with it.
    pub fn tree(
        root: u32,
        table: &HashMap<u32, Stat>,
        children: &HashMap<u32, Vec<u32>>,
    ) -> Vec<u32> {
        let session = |pid| table.get(&pid).map(|s: &Stat| s.session);
        let top = session(root);
        let mut found = vec![root];
        let mut next = 0;
        while let Some(&pid) = found.get(next) {
            next += 1;
            let Some(kids) = children.get(&pid) else {
                continue;
            };
            // A pid can't be its own ancestor, but a racy read of /proc
            // could make it look like one; never loop on it.
            found.extend(kids.iter().filter(|&&kid| {
                let Some(stat) = table.get(&kid) else {
                    return false;
                };
                kid != root
                    && (stat.shell
                        || Some(stat.session) == top
                        || Some(stat.session) == session(pid))
            }));
        }
        found
    }

    // Processes that went away mid-read count as nothing; a tree where none
    // could be read is unknown.
    fn total(pids: &[u32]) -> Option<u64> {
        pids.iter()
            .filter_map(|&pid| memory(pid))
            .reduce(|a, b| a + b)
    }

    fn memory(pid: u32) -> Option<u64> {
        let rollup = fs::read_to_string(format!("/proc/{pid}/smaps_rollup")).ok();
        rollup
            .and_then(|text| kilobytes(&text, "Pss:"))
            .or_else(|| {
                let status = fs::read_to_string(format!("/proc/{pid}/status")).ok()?;
                kilobytes(&status, "VmRSS:")
            })
            .map(|kb| kb * 1024)
    }

    pub fn kilobytes(text: &str, key: &str) -> Option<u64> {
        text.lines()
            .find_map(|line| line.strip_prefix(key))
            .and_then(|rest| rest.split_whitespace().next())
            .and_then(|n| n.parse().ok())
    }

    // Whether sleeping the tab rooted at `root` would kill work in progress.
    // `tree` is what tree() found under it. No terminal at all (tpgid -1)
    // says nothing either way.
    pub fn busy(root: u32, tree: &[u32], table: &HashMap<u32, Stat>) -> Option<bool> {
        let top = table.get(&root)?;
        if top.tpgid <= 0 {
            return None;
        }
        // A shell at its prompt is the terminal's foreground process group;
        // a command it runs gets a group of its own and the terminal with it.
        if top.tpgid != top.pgrp {
            return Some(true);
        }
        let shell_tab = top.shell;
        let mut below = tree.iter().skip(1).filter_map(|pid| table.get(pid));
        Some(below.any(|stat| {
            // A job stopped with ctrl+z, like an editor with unsaved work:
            // the hangup a sleeping tab sends would end it.
            matches!(stat.state, 'T' | 't')
                // A shell's background job (`bun run dev &`) keeps the
                // terminal but runs in a group of its own, and bash and zsh
                // pass their hangup on to it.
                || (shell_tab && stat.pgrp != top.pgrp && stat.tty == top.tty)
                // An agent runs each command through a shell, in the
                // background too: a dev server it started dies with it.
                || (!shell_tab && stat.shell)
        }))
    }

    pub fn is_shell(name: &str) -> bool {
        matches!(name, "sh" | "bash" | "zsh" | "fish" | "dash")
    }

    // The command name sits in parentheses and can hold spaces and
    // parentheses itself, so the fields are counted from the last ')'.
    pub fn parse_stat(text: &str) -> Option<Stat> {
        let close = text.rfind(')')?;
        let name = &text[text.find('(')? + 1..close];
        let mut fields = text[close + 1..].split_whitespace();
        let state = fields.next()?.chars().next()?;
        let ppid = fields.next()?.parse().ok()?;
        let pgrp = fields.next()?.parse().ok()?;
        let session = fields.next()?.parse().ok()?;
        let tty = fields.next()?.parse().ok()?;
        let tpgid = fields.next()?.parse().ok()?;
        Some(Stat {
            shell: is_shell(name),
            state,
            ppid,
            pgrp,
            session,
            tty,
            tpgid,
        })
    }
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

    #[cfg(target_os = "linux")]
    mod linux {
        use std::collections::HashMap;
        use std::process::{Command, Stdio};

        use super::super::imp::{Stat, busy, children, kilobytes, parse_stat, tree};
        use super::super::*;

        // Lines shaped like /proc/PID/stat, cut after tpgid:
        // pid (name) state ppid pgrp session tty tpgid.
        fn table(lines: &[&str]) -> HashMap<u32, Stat> {
            lines
                .iter()
                .map(|line| {
                    let pid = line.split_whitespace().next().unwrap().parse().unwrap();
                    (pid, parse_stat(line).unwrap())
                })
                .collect()
        }

        // tree(), its descendants sorted, since /proc lists in no order.
        fn tree_of(root: u32, table: &HashMap<u32, Stat>) -> Vec<u32> {
            let mut found = tree(root, table, &children(table));
            found[1..].sort_unstable();
            found
        }

        fn busy_of(lines: &[&str]) -> Option<bool> {
            let table = table(lines);
            let root = lines[0].split_whitespace().next()?.parse().ok()?;
            busy(root, &tree_of(root, &table), &table)
        }

        #[test]
        fn stat_survives_odd_command_names() {
            let line = "4242 (my (odd) name) T 100 4242 4243 34817 4300 4194304 0";
            let stat = parse_stat(line).unwrap();
            assert_eq!(
                (stat.state, stat.ppid, stat.pgrp, stat.session),
                ('T', 100, 4242, 4243)
            );
            assert_eq!((stat.tty, stat.tpgid, stat.shell), (34817, 4300, false));
            assert!(parse_stat("7 (zsh) S 1 7 7 0 -1 0").unwrap().shell);
            assert!(!parse_stat("7 (zsh2) S 1 7 7 0 -1 0").unwrap().shell);
            assert!(parse_stat("7 (zsh").is_none());
        }

        #[test]
        fn a_shell_is_busy_while_any_job_of_it_lives() {
            let prompt = "7 (zsh) S 1 7 7 34817 7 0";
            assert_eq!(busy_of(&[prompt]), Some(false));
            // `sleep 1000`, a build: the job holds the terminal.
            assert_eq!(
                busy_of(&["7 (zsh) S 1 7 7 34817 8 0", "8 (sleep) S 7 8 7 34817 8 0"]),
                Some(true)
            );
            // `bun run dev &`: back at the prompt, but the shell would hang
            // it up.
            assert_eq!(busy_of(&[prompt, "8 (bun) S 7 8 7 34817 7 0"]), Some(true));
            // ctrl+z on an editor.
            assert_eq!(busy_of(&[prompt, "8 (nvim) T 7 8 7 34817 7 0"]), Some(true));
            // The prompt's own `$(git ...)` runs in the shell's group.
            assert_eq!(busy_of(&[prompt, "8 (git) S 7 7 7 34817 7 0"]), Some(false));
            // Started with setsid: off the terminal, it outlives the tab.
            assert_eq!(busy_of(&[prompt, "8 (server) S 7 8 8 0 -1 0"]), Some(false));
            // No terminal, or gone: unknown.
            assert_eq!(busy_of(&["7 (zsh) S 1 7 7 0 -1 0"]), None);
            assert_eq!(busy(9, &[9], &table(&[prompt])), None);
        }

        #[test]
        fn an_agent_is_busy_while_a_command_it_started_runs() {
            let claude = "100 (claude) S 1 100 100 34817 100 0";
            // An MCP server in its group is part of it, not work.
            let mcp = "101 (node) S 100 100 100 34817 100 0";
            assert_eq!(busy_of(&[claude, mcp]), Some(false));
            // A command, even one sent to the background, runs in a shell.
            let command = "300 (zsh) S 100 300 300 0 -1 0";
            let server = "301 (bun) S 300 300 300 0 -1 0";
            assert_eq!(busy_of(&[claude, mcp, command, server]), Some(true));
            // Something stopped below it.
            assert_eq!(
                busy_of(&[claude, "101 (node) T 100 100 100 34817 100 0"]),
                Some(true)
            );
            // A daemon's shells are the daemon's, which outlives the tab.
            let daemon = "200 (claude) S 100 200 200 0 -1 0";
            let its_shell = "201 (zsh) S 200 200 200 0 -1 0";
            assert_eq!(busy_of(&[claude, mcp, daemon, its_shell]), Some(false));
        }

        #[test]
        fn a_tree_holds_every_descendant_once() {
            let t = table(&[
                // Its parent is its own grandchild: a racy read of /proc.
                "1 (zsh) S 4 1 1 34817 1 0",
                "2 (node) S 1 1 1 34817 1 0",
                "3 (node) S 1 1 1 34817 1 0",
                "4 (node) S 2 1 1 34817 1 0",
                "10 (node) S 9 9 9 0 -1 0",
            ]);
            assert_eq!(tree_of(1, &t), [1, 2, 3, 4]);
            assert_eq!(tree_of(5, &t), [5]);
        }

        #[test]
        fn a_tree_leaves_out_daemons_that_outlive_the_tab() {
            let t = table(&[
                "100 (claude) S 1 100 100 34817 100 0",
                "101 (node) S 100 100 100 34817 100 0",
                // `claude daemon run` and the session it hosts.
                "200 (claude) S 100 200 200 0 -1 0",
                "201 (claude) S 200 201 200 0 -1 0",
                "202 (zsh) S 201 202 202 0 -1 0",
                // A command the agent runs, its child and grandchild.
                "300 (zsh) S 100 300 300 0 -1 0",
                "301 (bun) S 300 300 300 0 -1 0",
                "302 (node) S 301 302 300 0 -1 0",
            ]);
            assert_eq!(tree_of(100, &t), [100, 101, 300, 301, 302]);
        }

        #[test]
        fn reads_the_kilobyte_lines() {
            let rollup = "55-77 ---p 0 00:00 0 [rollup]\nRss: 2160 kB\nPss:  149 kB\n";
            assert_eq!(kilobytes(rollup, "Pss:"), Some(149));
            assert_eq!(kilobytes(rollup, "Swap:"), None);
            assert_eq!(kilobytes("VmRSS:\t 7036 kB\n", "VmRSS:"), Some(7036));
        }

        // A real shell running a real child: the child's memory counts
        // toward the shell's tree, and kennel's own is measured too.
        #[test]
        fn measures_a_live_process_tree() {
            let mut shell = Command::new("sh")
                .args(["-c", "sleep 30; true"])
                .stdin(Stdio::null())
                .spawn()
                .unwrap();
            let pid = shell.id();
            // Give sh a moment to fork its sleep.
            let mut seen = None;
            for _ in 0..100 {
                std::thread::sleep(std::time::Duration::from_millis(20));
                let kids = children_of(pid);
                if !kids.is_empty() {
                    seen = Some((sample(&[(1, pid)]), sample(&[(1, kids[0])])));
                    break;
                }
            }
            let _ = shell.kill();
            let _ = shell.wait();
            let (whole, child) = seen.expect("never saw the shell's child");
            assert!(whole.own.is_some_and(|b| b > 0));
            let (whole, child) = (whole.tabs[0].2.bytes, child.tabs[0].2.bytes);
            assert!(child.is_some_and(|b| b > 0));
            assert!(whole > child, "{whole:?} should hold {child:?}");
            // Gone: nothing to read, and nothing known about it.
            assert_eq!(sample(&[(1, pid)]).tabs[0].2, Reading::default());
        }

        fn children_of(pid: u32) -> Vec<u32> {
            std::fs::read_to_string(format!("/proc/{pid}/task/{pid}/children"))
                .map(|s| {
                    s.split_whitespace()
                        .filter_map(|p| p.parse().ok())
                        .collect()
                })
                .unwrap_or_default()
        }
    }
}
