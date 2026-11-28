//! What a tab's programs use, and whether its shell is busy, read from /proc.

use std::collections::HashMap;
use std::fs;
use std::time::Duration;

use crate::platform::tree::{self, Stat};
use crate::platform::unix::cpu_time;
use crate::platform::{Reading, Sample};

pub fn sample(roots: &[(u64, u32)]) -> Sample {
    let table = processes();
    let children = tree::children(&table);
    // SAFETY: sysconf only reads its argument.
    let ticks = unsafe { libc::sysconf(libc::_SC_CLK_TCK) };
    let cpu = |pid| cpu(pid, ticks);
    let tabs = roots
        .iter()
        .map(|&(tab, pid)| {
            // A root that is gone holds nothing, as tab_trees has it.
            let tree = match table.contains_key(&pid) {
                true => tree::tree(pid, &table, &children),
                false => Vec::new(),
            };
            let reading = Reading {
                bytes: tree::total(&tree, memory),
                cpu: tree::total(&tree, cpu),
                busy: tree::busy(pid, &tree, &table),
                procs: tree::fingerprint(&tree),
            };
            (tab, pid, reading)
        })
        .collect();
    Sample {
        own: memory(std::process::id()),
        cpu: cpu_time(),
        tabs,
        tight: tight(),
    }
}

pub const METHOD: &str = "PSS, which counts a library shared by several processes once";

// How long programs waited for memory lately, and how much is left
// (platform::linux_tight).
fn tight() -> Option<bool> {
    let psi = fs::read_to_string("/proc/pressure/memory").ok();
    let meminfo = fs::read_to_string("/proc/meminfo").ok();
    crate::platform::linux_tight(psi.as_deref(), meminfo.as_deref())
}

// Nothing says so between readings yet: a pressure trigger on
// /proc/pressure/memory could, where the kernel lets a user set one.
pub fn tight_signals() -> Option<futures_lite::stream::Boxed<()>> {
    None
}

// Whether a process is still there and not just waiting to be reaped.
#[cfg(test)]
pub fn alive(pid: u32) -> bool {
    fs::read_to_string(format!("/proc/{pid}/stat")).is_ok_and(|stat| {
        stat.rsplit_once(')')
            .and_then(|(_, rest)| rest.split_whitespace().next())
            .is_some_and(|state| state != "Z")
    })
}

// Each root's processes, as tab_tree finds them, from one read of /proc;
// empty for a root that is gone.
pub(super) fn tab_trees(roots: &[u32]) -> Vec<Vec<u32>> {
    let table = processes();
    let children = tree::children(&table);
    roots
        .iter()
        .map(|&pid| match table.contains_key(&pid) {
            true => tree::tree(pid, &table, &children),
            false => Vec::new(),
        })
        .collect()
}

// The tab's processes, its program first, by the rules sample counts them by.
pub(super) fn tab_tree(pid: u32) -> Vec<u32> {
    let table = processes();
    match table.contains_key(&pid) {
        true => tree::tree(pid, &table, &tree::children(&table)),
        false => Vec::new(),
    }
}

// One process's /proc/PID/stat, None once it is gone.
pub(super) fn stat(pid: u32) -> Option<Stat> {
    parse_stat(&fs::read_to_string(format!("/proc/{pid}/stat")).ok()?)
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

// In bytes: PSS where the kernel lets us read it, so libraries shared by
// several processes count once, else RSS.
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

// The CPU time a process has used, from utime and stime in its stat, which
// count clock ticks of `ticks` a second.
fn cpu(pid: u32, ticks: libc::c_long) -> Option<Duration> {
    let text = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    cpu_of(&text, ticks)
}

fn cpu_of(text: &str, ticks: libc::c_long) -> Option<Duration> {
    let per_second = u64::try_from(ticks).ok().filter(|&t| t > 0)?;
    // utime and stime are fields 14 and 15, the 12th and 13th after the name.
    let mut fields = text[text.rfind(')')? + 1..].split_whitespace().skip(11);
    let user: u64 = fields.next()?.parse().ok()?;
    let system: u64 = fields.next()?.parse().ok()?;
    let used = user.checked_add(system)?;
    Some(
        Duration::from_secs(used / per_second)
            + Duration::from_nanos(used % per_second * 1_000_000_000 / per_second),
    )
}

fn kilobytes(text: &str, key: &str) -> Option<u64> {
    text.lines()
        .find_map(|line| line.strip_prefix(key))
        .and_then(|rest| rest.split_whitespace().next())
        .and_then(|n| n.parse().ok())
}

// The command name sits in parentheses and can hold spaces and
// parentheses itself, so the fields are counted from the last ')'.
fn parse_stat(text: &str) -> Option<Stat> {
    let close = text.rfind(')')?;
    let name = &text[text.find('(')? + 1..close];
    let mut fields = text[close + 1..].split_whitespace();
    // 'T' or 't' when stopped.
    let state = fields.next()?.chars().next()?;
    let ppid = fields.next()?.parse().ok()?;
    let pgrp = fields.next()?.parse().ok()?;
    let session = fields.next()?.parse().ok()?;
    let tty = fields.next()?.parse().ok()?;
    let tpgid = fields.next()?.parse().ok()?;
    Some(Stat {
        shell: tree::unix_shell(name),
        stopped: matches!(state, 'T' | 't'),
        ppid,
        pgrp,
        session,
        tty,
        tpgid,
    })
}

#[cfg(test)]
mod tests {
    use std::process::{Command, Stdio};

    use super::*;
    use crate::platform::tree::{busy, children, tree};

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
            (stat.stopped, stat.ppid, stat.pgrp, stat.session),
            (true, 100, 4242, 4243)
        );
        assert!(parse_stat("7 (vim) t 1 7 7 0 -1 0").unwrap().stopped);
        assert!(!parse_stat("7 (vim) S 1 7 7 0 -1 0").unwrap().stopped);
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

    #[test]
    fn reads_the_cpu_time_from_utime_and_stime() {
        // 250 ticks of user time and 50 of system, at 100 a second.
        let line = "4242 (my (odd) name) S 1 4242 4242 0 -1 4194304 10 0 0 0 250 50 0 0 20 0 1";
        assert_eq!(cpu_of(line, 100), Some(Duration::from_secs(3)));
        assert_eq!(cpu_of(line, 1000), Some(Duration::from_millis(300)));
        assert_eq!(cpu_of(line, 0), None);
        assert_eq!(cpu_of("7 (vim) S 1 7 7 0 -1 0", 100), None);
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
