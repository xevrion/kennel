//! A tab's process tree, what it uses, and whether sleeping the tab would
//! stop work in progress: the rules, as plain functions over what each
//! system reads its own way (/proc on Linux, libproc on macOS, Toolhelp and
//! job objects on Windows), so the tests on Linux cover all three.

use std::collections::{HashMap, HashSet};

// What the unix rules look at for one process: /proc/PID/stat on Linux,
// proc_pidinfo and getsid on macOS.
#[cfg_attr(windows, allow(dead_code))]
pub struct Stat {
    // Named sh, bash, zsh, fish or dash.
    pub shell: bool,
    // Stopped, by ctrl+z say.
    pub stopped: bool,
    // For children(); macOS asks for each process's children instead.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub ppid: u32,
    pub pgrp: i32,
    pub session: i32,
    // The controlling terminal: 0 for none on Linux, -1 (NODEV) on macOS.
    pub tty: i32,
    // The terminal's foreground process group, 0 or less for none.
    pub tpgid: i32,
}

#[cfg_attr(windows, allow(dead_code))]
pub fn unix_shell(name: &str) -> bool {
    matches!(name, "sh" | "bash" | "zsh" | "fish" | "dash")
}

// Each process's children, from every process's parent.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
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
#[cfg_attr(windows, allow(dead_code))]
pub fn tree(root: u32, table: &HashMap<u32, Stat>, children: &HashMap<u32, Vec<u32>>) -> Vec<u32> {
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
                && (stat.shell || Some(stat.session) == top || Some(stat.session) == session(pid))
        }));
    }
    found
}

// Processes that went away mid-read count as nothing; a tree where none
// could be read is unknown. For memory in bytes and CPU time alike.
pub fn total<T: std::ops::Add<Output = T>>(
    pids: &[u32],
    read: impl Fn(u32) -> Option<T>,
) -> Option<T> {
    pids.iter()
        .filter_map(|&pid| read(pid))
        .reduce(|a, b| a + b)
}

// Which processes a tree holds, as one number that changes when a process
// starts or ends in it, whatever order they were found in. None for a
// tree with nothing in it.
pub fn fingerprint(pids: &[u32]) -> Option<u64> {
    use std::hash::{Hash, Hasher};
    if pids.is_empty() {
        return None;
    }
    let mut sorted = pids.to_vec();
    sorted.sort_unstable();
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    sorted.hash(&mut hasher);
    Some(hasher.finish())
}

// Whether sleeping the tab rooted at `root` would kill work in progress.
// `tree` is what tree() found under it. No terminal at all (tpgid -1)
// says nothing either way.
#[cfg_attr(windows, allow(dead_code))]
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
        stat.stopped
            // A shell's background job (`bun run dev &`) keeps the
            // terminal but runs in a group of its own, and bash and zsh
            // pass their hangup on to it.
            || (shell_tab && stat.pgrp != top.pgrp && stat.tty == top.tty)
            // An agent runs each command through a shell, in the
            // background too: a dev server it started dies with it.
            || (!shell_tab && stat.shell)
    }))
}

// The process a shell tab is named by while a command runs in it
// (terminal/running.rs): the leader of the process group that has the
// tab's terminal, when that group is not the tab's own program's, so a
// shell at its prompt names nothing. A pipeline's leader can exit while the
// rest of it runs (`cat log | less`); then another process of that group in
// the tab's tree (`members`, only read in that case). Only a process in the
// tab's own session counts, so a pid reused since names nothing. No
// terminal at all (tpgid 0 or less) names nothing either.
#[cfg_attr(windows, allow(dead_code))]
pub fn foreground(
    root: u32,
    stat_of: impl Fn(u32) -> Option<Stat>,
    members: impl FnOnce() -> Vec<u32>,
) -> Option<u32> {
    let top = stat_of(root)?;
    if top.tpgid <= 0 || top.tpgid == top.pgrp {
        return None;
    }
    let group = top.tpgid;
    let in_group =
        |pid: u32| stat_of(pid).is_some_and(|s| s.pgrp == group && s.session == top.session);
    let leader = u32::try_from(group).ok()?;
    if in_group(leader) {
        return Some(leader);
    }
    members()
        .into_iter()
        .find(|&pid| pid != root && in_group(pid))
}

// macOS.

// A process as proc_pidinfo's PROC_PIDTBSDINFO describes it: its short
// name (pbi_comm), p_stat (pbi_status), parent, group, terminal (e_tdev,
// NODEV when it has none) and that terminal's foreground group (e_tpgid,
// 0 then), plus the session getsid gives.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn mac_stat(
    comm: &[u8],
    status: u32,
    ppid: u32,
    pgid: u32,
    tdev: u32,
    tpgid: u32,
    session: i32,
) -> Stat {
    // SSTOP in sys/proc.h.
    const STOPPED: u32 = 4;
    let end = comm.iter().position(|&b| b == 0).unwrap_or(comm.len());
    let name = String::from_utf8_lossy(&comm[..end]);
    Stat {
        shell: unix_shell(&name),
        stopped: status == STOPPED,
        ppid,
        pgrp: pgid as i32,
        session,
        tty: tdev as i32,
        tpgid: tpgid as i32,
    }
}

// Every descendant of the roots, asking each process for its children the
// way libproc answers (proc_listchildpids), so only the tabs' own processes
// are read rather than every process on the machine. A process that went
// away mid-walk is left out. The table and children are tree()'s and busy()'s.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn walk(
    roots: impl IntoIterator<Item = u32>,
    children_of: impl Fn(u32) -> Vec<u32>,
    stat_of: impl Fn(u32) -> Option<Stat>,
) -> (HashMap<u32, Stat>, HashMap<u32, Vec<u32>>) {
    let mut table = HashMap::new();
    let mut children = HashMap::new();
    let mut queue: Vec<u32> = roots.into_iter().collect();
    let mut seen: HashSet<u32> = queue.iter().copied().collect();
    while let Some(pid) = queue.pop() {
        let Some(stat) = stat_of(pid) else {
            continue;
        };
        table.insert(pid, stat);
        let kids = children_of(pid);
        queue.extend(kids.iter().filter(|&&kid| seen.insert(kid)));
        children.insert(pid, kids);
    }
    (table, children)
}

// Windows.

// One row of a Toolhelp32 process snapshot.
#[cfg_attr(not(windows), allow(dead_code))]
pub struct Process {
    pub pid: u32,
    pub ppid: u32,
    pub name: String,
}

// The shells a tab or an agent runs on Windows, by file name with or
// without its folder and `.exe`, ignoring case.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn windows_shell(program: &str) -> bool {
    let name = program
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    let stem = name.strip_suffix(".exe").unwrap_or(&name);
    matches!(
        stem,
        "cmd" | "pwsh" | "powershell" | "bash" | "sh" | "zsh" | "fish" | "dash" | "nu"
    )
}

// The console host Windows starts for a console that has none to show,
// which runs as long as that console and does no work of its own.
#[cfg_attr(not(windows), allow(dead_code))]
fn console_host(name: &str) -> bool {
    name.eq_ignore_ascii_case("conhost.exe") || name.eq_ignore_ascii_case("openconsole.exe")
}

// Whether sleeping a Windows tab would kill work in progress, from every
// process in the tab's job object (`members`: exactly what sleeping it
// ends) and their names (`names`, from a snapshot taken after the job was
// read, so a member missing from it has exited since). Windows has no
// process groups and no terminal foreground to tell a prompt from a running
// command, so the rule is coarser than on unix and leans to busy:
//
// - a shell tab is busy while anything but a shell runs, a background job
//   or a program it opened included. Other shells don't count: Git Bash's
//   bash.exe is a stub that runs the real one and waits, so it always has
//   a second shell, and a command a shell runs is a program of its own
//   (make, node, ssh). A nested shell at its own prompt reads as idle;
// - an agent is busy while a shell runs anywhere below it, since it runs
//   each command through one. An MCP server started through `cmd /c` looks
//   the same, so such an agent never counts as idle.
//
// None when the tab's program is not in the job.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn windows_busy(
    shell_tab: bool,
    root: u32,
    members: &[u32],
    names: &HashMap<u32, String>,
) -> Option<bool> {
    if !members.contains(&root) {
        return None;
    }
    let mut others = members
        .iter()
        .filter(|&&pid| pid != root)
        .filter_map(|pid| names.get(pid))
        .filter(|name| !console_host(name));
    Some(if shell_tab {
        others.any(|name| !windows_shell(name))
    } else {
        others.any(|name| windows_shell(name))
    })
}

// The program a Windows shell tab is named by while a command runs in it,
// from the processes in the tab's job (`members`) and a snapshot's parent
// ids. Windows has no terminal foreground, so this is the newest program
// the shell started that is still in the job, past any shell it went
// through (Git Bash's stub, or cmd running npm's `.cmd`). A shell with
// nothing below it is at its prompt, nested or not, and names nothing. A
// child counts only when it was created after its parent (`created`), as
// in windows_walk.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn windows_foreground(
    root: u32,
    members: &[u32],
    rows: &[Process],
    created: impl Fn(u32) -> Option<u64>,
) -> Option<u32> {
    // Deeper than any shell starts shells, and never a loop.
    const MOST_SHELLS: usize = 16;
    if !members.contains(&root) {
        return None;
    }
    let mut at = root;
    for _ in 0..MOST_SHELLS {
        let born = created(at)?;
        let newest = rows
            .iter()
            .filter(|row| row.ppid == at && row.pid != at && row.pid != root)
            .filter(|row| members.contains(&row.pid) && !console_host(&row.name))
            .filter_map(|row| Some((created(row.pid).filter(|&kid| kid >= born)?, row)))
            .max_by_key(|&(kid, _)| kid)
            .map(|(_, row)| row)?;
        if !windows_shell(&newest.name) {
            return Some(newest.pid);
        }
        at = newest.pid;
    }
    None
}

// The PATH a tab's program is looked up on: the tab's own when its variables
// set one, else None for kennel's. Windows reads `Path` and `PATH` as one
// variable, and the last one set is what the program gets.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn windows_tab_path(env: &[(String, String)]) -> Option<&str> {
    env.iter()
        .rev()
        .find(|(key, _)| key.eq_ignore_ascii_case("PATH"))
        .map(|(_, path)| path.as_str())
}

// The root and its descendants by the parent ids in a snapshot, for a tab
// whose program could not be put in a job. Windows hands an exited
// process's id to the next process that starts, and its children keep
// naming it as their parent, so a parent id can point at an unrelated newer
// process: a child only counts when it was created after its parent
// (`created`, in any unit that only goes up).
#[cfg_attr(not(windows), allow(dead_code))]
pub fn windows_walk(root: u32, rows: &[Process], created: impl Fn(u32) -> Option<u64>) -> Vec<u32> {
    let mut found = vec![root];
    let mut next = 0;
    while let Some(&pid) = found.get(next) {
        next += 1;
        let Some(born) = created(pid) else {
            continue;
        };
        let kids: Vec<u32> = rows
            .iter()
            .filter(|row| row.ppid == pid && row.pid != pid && !found.contains(&row.pid))
            .filter(|row| created(row.pid).is_some_and(|kid| kid >= born))
            .map(|row| row.pid)
            .collect();
        found.extend(kids);
    }
    found
}

// A Windows process's memory in bytes: its private working set, the
// private pages it holds in RAM, which is what Task Manager shows as its
// memory; where Windows doesn't report that (before PROCESS_MEMORY_COUNTERS_EX2),
// its private bytes, which also count what was paged out. Shared DLL pages
// count in neither, unlike PSS, which gives each process a share of them.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn windows_bytes(private_working_set: usize, private_bytes: usize) -> Option<u64> {
    [private_working_set, private_bytes]
        .into_iter()
        .find(|&bytes| bytes > 0)
        .map(|bytes| bytes as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stat(ppid: u32, pgrp: i32, session: i32, tty: i32, tpgid: i32) -> Stat {
        Stat {
            shell: false,
            stopped: false,
            ppid,
            pgrp,
            session,
            tty,
            tpgid,
        }
    }

    fn names(rows: &[(u32, &str)]) -> HashMap<u32, String> {
        rows.iter().map(|&(pid, n)| (pid, n.to_string())).collect()
    }

    #[test]
    fn a_trees_fingerprint_changes_with_its_processes_and_not_their_order() {
        let dev = fingerprint(&[10, 11, 12]);
        assert!(dev.is_some());
        assert_eq!(fingerprint(&[12, 10, 11]), dev);
        assert_ne!(fingerprint(&[10, 11]), dev);
        assert_ne!(fingerprint(&[10, 11, 13]), dev);
        assert_eq!(fingerprint(&[]), None);
    }

    #[test]
    fn mac_rows_read_like_linux_ones() {
        let zsh = mac_stat(b"zsh\0\0\0\0\0\0\0\0\0\0\0\0\0", 2, 1, 7, 0x1000_0003, 7, 7);
        assert!(zsh.shell && !zsh.stopped);
        assert_eq!((zsh.ppid, zsh.pgrp, zsh.session), (1, 7, 7));
        assert_eq!((zsh.tty, zsh.tpgid), (0x1000_0003, 7));
        // No terminal: NODEV and no foreground group.
        let daemon = mac_stat(b"node", 2, 1, 9, u32::MAX, 0, 9);
        assert!(!daemon.shell);
        assert_eq!((daemon.tty, daemon.tpgid), (-1, 0));
        // SSTOP.
        assert!(mac_stat(b"nvim", 4, 7, 8, 3, 7, 7).stopped);
        // A full 16-byte name has no NUL.
        assert!(!mac_stat(b"zshzshzshzshzshz", 2, 1, 1, 0, 0, 1).shell);
    }

    #[test]
    fn a_mac_shell_with_a_background_job_is_busy() {
        // zsh at its prompt (it holds the terminal) with `bun run dev &`.
        let rows: HashMap<u32, (&[u8], u32)> =
            HashMap::from([(7, (&b"zsh"[..], 7)), (8, (&b"bun"[..], 8))]);
        let kids = HashMap::from([(7, vec![8]), (8, vec![])]);
        let (mut table, children) = walk(
            [7],
            |pid| kids[&pid].clone(),
            |pid| {
                let (comm, pgid) = rows.get(&pid)?;
                Some(mac_stat(comm, 2, 7, *pgid, 3, 7, 7))
            },
        );
        let tree = tree(7, &table, &children);
        assert_eq!(tree, [7, 8]);
        assert_eq!(busy(7, &tree, &table), Some(true));
        // With no terminal, macOS reports tpgid 0: unknown.
        table.get_mut(&7).unwrap().tpgid = 0;
        assert_eq!(busy(7, &tree, &table), None);
    }

    #[test]
    fn a_walk_reads_each_descendant_once_and_skips_the_gone() {
        let kids = HashMap::from([(1, vec![2, 3]), (2, vec![4, 1]), (3, vec![]), (4, vec![])]);
        let (table, children) = walk(
            [1],
            |pid| kids.get(&pid).cloned().unwrap_or_default(),
            // 3 exited between the listing and the read.
            |pid| (pid != 3).then(|| stat(1, 1, 1, 0, -1)),
        );
        let mut read: Vec<u32> = table.keys().copied().collect();
        read.sort_unstable();
        assert_eq!(read, [1, 2, 4]);
        assert_eq!(children[&1], [2, 3]);
        assert!(!children.contains_key(&3));
        // A root that is gone reads as nothing.
        let (table, _) = walk([9], |_| Vec::new(), |_| None);
        assert!(table.is_empty());
    }

    #[test]
    fn a_tree_follows_sessions_through_a_walk() {
        let kids = HashMap::from([
            (100, vec![101, 200]),
            (101, vec![]),
            (200, vec![201]),
            (201, vec![]),
        ]);
        let stats = HashMap::from([
            (100, (1, 100, 100)),
            // An MCP server in the agent's group.
            (101, (100, 100, 100)),
            // A daemon in a session of its own, and its child.
            (200, (100, 200, 200)),
            (201, (200, 200, 200)),
        ]);
        let (table, children) = walk(
            [100],
            |pid| kids[&pid].clone(),
            |pid| {
                stats
                    .get(&pid)
                    .map(|&(ppid, pgrp, session)| stat(ppid, pgrp, session, 3, 100))
            },
        );
        let mut found = tree(100, &table, &children);
        found[1..].sort_unstable();
        assert_eq!(found, [100, 101]);
    }

    #[test]
    fn totals_skip_what_could_not_be_read() {
        let memory = |pid| (pid != 2).then_some(u64::from(pid) * 10);
        assert_eq!(total(&[1, 2, 3], memory), Some(40));
        assert_eq!(total(&[2], memory), None);
        assert_eq!(total(&[], memory), None);
    }

    #[test]
    fn windows_shells_are_known_by_file_name() {
        for shell in [
            "cmd.exe",
            "C:\\Windows\\System32\\cmd.exe",
            "C:/Program Files/PowerShell/7/pwsh.exe",
            "pwsh",
            "PowerShell.EXE",
            "C:\\Program Files\\Git\\usr\\bin\\bash.exe",
            "nu.exe",
        ] {
            assert!(windows_shell(shell), "{shell}");
        }
        for program in [
            "claude.exe",
            "C:\\Users\\me\\AppData\\Roaming\\npm\\claude.cmd",
            "node.exe",
            "cmd.cmd",
            "bashful.exe",
            "",
        ] {
            assert!(!windows_shell(program), "{program}");
        }
    }

    #[test]
    fn a_windows_shell_tab_is_busy_while_anything_else_runs() {
        let n = names(&[(10, "pwsh.exe"), (11, "node.exe"), (12, "conhost.exe")]);
        assert_eq!(windows_busy(true, 10, &[10], &n), Some(false));
        assert_eq!(windows_busy(true, 10, &[10, 11], &n), Some(true));
        // The console host is no work.
        assert_eq!(windows_busy(true, 10, &[10, 12], &n), Some(false));
        // A member gone by the time of the snapshot.
        assert_eq!(windows_busy(true, 10, &[10, 13], &n), Some(false));
        // The shell itself is not in the job: nothing known.
        assert_eq!(windows_busy(true, 10, &[11], &n), None);
        assert_eq!(windows_busy(true, 10, &[], &n), None);
    }

    #[test]
    fn a_git_bash_tab_is_idle_at_its_prompt() {
        // Git\bin\bash.exe runs usr\bin\bash.exe and waits for it.
        let n = names(&[(40, "bash.exe"), (41, "bash.exe"), (42, "node.exe")]);
        assert_eq!(windows_busy(true, 40, &[40, 41], &n), Some(false));
        assert_eq!(windows_busy(true, 40, &[40, 41, 42], &n), Some(true));
    }

    #[test]
    fn a_windows_agent_is_busy_while_a_shell_runs_below_it() {
        let n = names(&[
            (20, "cmd.exe"),
            (21, "node.exe"),
            (22, "node.exe"),
            (23, "bash.exe"),
            (24, "conhost.exe"),
        ]);
        // npm's claude.cmd: cmd runs node, and node an MCP server.
        assert_eq!(windows_busy(false, 20, &[20, 21, 22, 24], &n), Some(false));
        // A command through Git Bash.
        assert_eq!(windows_busy(false, 20, &[20, 21, 22, 23], &n), Some(true));
        let n = names(&[(30, "claude.exe"), (31, "pwsh.exe")]);
        assert_eq!(windows_busy(false, 30, &[30], &n), Some(false));
        assert_eq!(windows_busy(false, 30, &[30, 31], &n), Some(true));
    }

    #[test]
    fn a_windows_tab_finds_its_program_on_its_own_path() {
        let vars = |pairs: &[(&str, &str)]| -> Vec<(String, String)> {
            pairs
                .iter()
                .map(|&(k, v)| (k.to_string(), v.to_string()))
                .collect()
        };
        assert_eq!(windows_tab_path(&vars(&[])), None);
        assert_eq!(windows_tab_path(&vars(&[("PATHEXT", ".EXE")])), None);
        assert_eq!(
            windows_tab_path(&vars(&[("Path", r"C:\a"), ("TERM", "x")])),
            Some(r"C:\a")
        );
        // The last one set wins, in any case.
        assert_eq!(
            windows_tab_path(&vars(&[("PATH", r"C:\a"), ("path", r"C:\kennel;C:\a")])),
            Some(r"C:\kennel;C:\a")
        );
    }

    #[test]
    fn a_windows_walk_skips_children_older_than_their_parent() {
        let row = |pid, ppid, name: &str| Process {
            pid,
            ppid,
            name: name.into(),
        };
        let rows = [
            row(10, 4, "pwsh.exe"),
            row(11, 10, "node.exe"),
            row(12, 11, "node.exe"),
            // Its parent, an earlier process 10, exited long ago.
            row(13, 10, "svchost.exe"),
            // Names itself as its parent.
            row(14, 14, "odd.exe"),
            row(15, 99, "other.exe"),
        ];
        let born = HashMap::from([
            (10, 100),
            (11, 110),
            (12, 120),
            (13, 50),
            (14, 130),
            (15, 1),
        ]);
        let created = |pid| born.get(&pid).copied();
        assert_eq!(windows_walk(10, &rows, created), [10, 11, 12]);
        assert_eq!(windows_walk(14, &rows, created), [14]);
        // A root that is gone has nothing known below it.
        assert_eq!(windows_walk(42, &rows, created), [42]);
    }

    // One process for foreground(): (ppid, pgrp, session, tty, tpgid).
    type Row = (u32, i32, i32, i32, i32);

    // A stat_of for foreground() from each pid's row.
    fn reader(rows: &[(u32, Row)]) -> impl Fn(u32) -> Option<Stat> + use<> {
        let rows: HashMap<u32, Row> = rows.iter().copied().collect();
        move |pid| {
            rows.get(&pid)
                .map(|&(ppid, pgrp, session, tty, tpgid)| stat(ppid, pgrp, session, tty, tpgid))
        }
    }

    #[test]
    fn a_shell_at_its_prompt_names_nothing() {
        // zsh holds its terminal.
        let read = reader(&[(7, (1, 7, 7, 3, 7))]);
        assert_eq!(foreground(7, read, Vec::new), None);
        // No terminal at all.
        let read = reader(&[(7, (1, 7, 7, 0, 0))]);
        assert_eq!(foreground(7, read, Vec::new), None);
        // Gone.
        assert_eq!(foreground(7, |_| None, Vec::new), None);
    }

    #[test]
    fn a_command_with_the_terminal_names_the_tab() {
        // zsh runs `cargo test`, whose group has the terminal, beside a
        // background job (`bun run dev &`) in a group of its own.
        let read = reader(&[
            (7, (1, 7, 7, 3, 20)),
            (9, (7, 9, 7, 3, 20)),
            (20, (7, 20, 7, 3, 20)),
            (21, (20, 20, 7, 3, 20)),
        ]);
        let never = || -> Vec<u32> { panic!("the leader was there") };
        assert_eq!(foreground(7, read, never), Some(20));
    }

    #[test]
    fn a_pipeline_whose_leader_exited_names_the_rest_of_it() {
        // `cat log | less`: cat (30) is gone, less (31) still runs in its
        // group. 40 has the group's number but another session: a process
        // that only took a pid like it.
        let rows = [
            (7, (1, 7, 7, 3, 30)),
            (31, (7, 30, 7, 3, 30)),
            (40, (1, 30, 40, 0, 0)),
        ];
        assert_eq!(foreground(7, reader(&rows), || vec![7, 40, 31]), Some(31));
        assert_eq!(foreground(7, reader(&rows), || vec![7, 40]), None);
        // A leader in another session is no leader of the tab's.
        let read = reader(&[(7, (1, 7, 7, 3, 30)), (30, (1, 30, 30, 0, 0))]);
        assert_eq!(foreground(7, read, || vec![7]), None);
    }

    #[test]
    fn a_windows_shell_tab_is_named_by_the_newest_program_it_started() {
        let row = |pid, ppid, name: &str| Process {
            pid,
            ppid,
            name: name.into(),
        };
        let rows = [
            row(10, 4, "pwsh.exe"),
            row(11, 10, "conhost.exe"),
            row(12, 10, "node.exe"),
            row(13, 12, "node.exe"),
            row(14, 10, "cargo.exe"),
            // A process 10 that exited long ago started this one.
            row(15, 10, "svchost.exe"),
        ];
        let born = HashMap::from([
            (10, 100),
            (11, 101),
            (12, 110),
            (13, 111),
            (14, 120),
            (15, 5),
        ]);
        let created = |pid| born.get(&pid).copied();
        let all = [10, 11, 12, 13, 14, 15];
        assert_eq!(windows_foreground(10, &all, &rows, created), Some(14));
        assert_eq!(
            windows_foreground(10, &[10, 11, 12, 13], &rows, created),
            Some(12)
        );
        // At its prompt, beside its console host only.
        assert_eq!(windows_foreground(10, &[10, 11], &rows, created), None);
        // Not in the job: nothing known.
        assert_eq!(windows_foreground(10, &[11, 12], &rows, created), None);
    }

    #[test]
    fn a_windows_shell_tab_looks_past_the_shells_it_went_through() {
        let row = |pid, ppid, name: &str| Process {
            pid,
            ppid,
            name: name.into(),
        };
        // Git Bash's stub runs the real bash, at its prompt; then the real
        // bash runs `npm run dev`, which is cmd running node.
        let rows = [
            row(40, 4, "bash.exe"),
            row(41, 40, "bash.exe"),
            row(42, 41, "cmd.exe"),
            row(43, 42, "node.exe"),
        ];
        let born = HashMap::from([(40, 1), (41, 2), (42, 3), (43, 4)]);
        let created = |pid| born.get(&pid).copied();
        assert_eq!(windows_foreground(40, &[40, 41], &rows, created), None);
        assert_eq!(
            windows_foreground(40, &[40, 41, 42, 43], &rows, created),
            Some(43)
        );
        // A cmd that has not started node yet names nothing.
        assert_eq!(windows_foreground(40, &[40, 41, 42], &rows, created), None);
    }

    #[test]
    fn windows_memory_is_the_private_working_set_when_there_is_one() {
        assert_eq!(windows_bytes(4096, 8192), Some(4096));
        assert_eq!(windows_bytes(0, 8192), Some(8192));
        assert_eq!(windows_bytes(0, 0), None);
    }
}
