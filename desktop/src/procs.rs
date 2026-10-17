// How much memory a tab's programs use, and whether a shell is busy running
// something, read from /proc. Linux only for now: elsewhere every reading is
// None, which callers take as "unknown", so no tab is ever slept on a guess.

// One tab's program and everything it started.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Reading {
    // In bytes: PSS where the kernel lets us read it, so libraries shared by
    // several processes count once, else RSS.
    pub bytes: Option<u64>,
    // Whether the terminal's foreground job is something other than the
    // tab's own program: a build or a server started from the shell.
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

// "812 MB", "2.4 GB": rough on purpose, so it changes only when it matters.
pub fn size(bytes: u64) -> String {
    const MB: u64 = 1024 * 1024;
    const GB: u64 = 1024 * MB;
    // Four digits of megabytes read worse than a gigabyte figure.
    if bytes >= 1000 * MB - MB / 2 {
        format!("{:.1} GB", bytes as f64 / GB as f64)
    } else {
        format!("{} MB", (bytes + MB / 2).div_euclid(MB).max(1))
    }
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

    pub struct Stat {
        pub ppid: u32,
        pub pgrp: i32,
        pub tpgid: i32,
    }

    pub fn sample(roots: &[(u64, u32)]) -> Sample {
        let table = processes();
        let mut children: HashMap<u32, Vec<u32>> = HashMap::new();
        for (&pid, stat) in &table {
            children.entry(stat.ppid).or_default().push(pid);
        }
        let tabs = roots
            .iter()
            .map(|&(tab, pid)| {
                let reading = Reading {
                    bytes: total(&tree(pid, &children)),
                    busy: table.get(&pid).and_then(busy),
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

    // The process and all its descendants, the process first.
    pub fn tree(root: u32, children: &HashMap<u32, Vec<u32>>) -> Vec<u32> {
        let mut found = vec![root];
        let mut next = 0;
        while let Some(&pid) = found.get(next) {
            next += 1;
            if let Some(kids) = children.get(&pid) {
                // A pid can't be its own ancestor, but a racy read of /proc
                // could make it look like one; never loop on it.
                found.extend(kids.iter().filter(|k| **k != root));
            }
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

    // A shell at its prompt is the terminal's foreground process group; a
    // command it runs gets a group of its own and the terminal with it.
    // Claude and codex never hand the terminal over. No terminal at all
    // (tpgid -1) says nothing either way.
    pub fn busy(stat: &Stat) -> Option<bool> {
        (stat.tpgid > 0).then_some(stat.tpgid != stat.pgrp)
    }

    // The command name sits in parentheses and can hold spaces and
    // parentheses itself, so the fields are counted from the last ')'.
    pub fn parse_stat(text: &str) -> Option<Stat> {
        let rest = &text[text.rfind(')')? + 1..];
        let mut fields = rest.split_whitespace();
        let _state = fields.next()?;
        let ppid = fields.next()?.parse().ok()?;
        let pgrp = fields.next()?.parse().ok()?;
        let _session = fields.next()?;
        let _tty = fields.next()?;
        let tpgid = fields.next()?.parse().ok()?;
        Some(Stat { ppid, pgrp, tpgid })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_read_like_a_person_would_say_them() {
        const MB: u64 = 1024 * 1024;
        assert_eq!(size(0), "1 MB");
        assert_eq!(size(812 * MB + 100), "812 MB");
        assert_eq!(size(999 * MB), "999 MB");
        assert_eq!(size(1000 * MB), "1.0 GB");
        assert_eq!(size(2458 * MB), "2.4 GB");
    }

    #[cfg(target_os = "linux")]
    mod linux {
        use std::collections::HashMap;
        use std::process::{Command, Stdio};

        use super::super::imp::{busy, kilobytes, parse_stat, tree};
        use super::super::*;

        #[test]
        fn stat_survives_odd_command_names() {
            let line = "4242 (my (odd) name) S 100 4242 4242 34817 4300 4194304 0";
            let stat = parse_stat(line).unwrap();
            assert_eq!((stat.ppid, stat.pgrp, stat.tpgid), (100, 4242, 4300));
            assert_eq!(busy(&stat), Some(true));
            let prompt = parse_stat("7 (zsh) S 1 7 7 34817 7 0").unwrap();
            assert_eq!(busy(&prompt), Some(false));
            let detached = parse_stat("7 (zsh) S 1 7 7 0 -1 0").unwrap();
            assert_eq!(busy(&detached), None);
            assert!(parse_stat("7 (zsh").is_none());
        }

        #[test]
        fn reads_the_kilobyte_lines() {
            let rollup = "55-77 ---p 0 00:00 0 [rollup]\nRss: 2160 kB\nPss:  149 kB\n";
            assert_eq!(kilobytes(rollup, "Pss:"), Some(149));
            assert_eq!(kilobytes(rollup, "Swap:"), None);
            assert_eq!(kilobytes("VmRSS:\t 7036 kB\n", "VmRSS:"), Some(7036));
        }

        #[test]
        fn a_tree_holds_every_descendant_once() {
            let children: HashMap<u32, Vec<u32>> =
                HashMap::from([(1, vec![2, 3]), (2, vec![4]), (4, vec![1]), (9, vec![10])]);
            assert_eq!(tree(1, &children), [1, 2, 3, 4]);
            assert_eq!(tree(5, &children), [5]);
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
