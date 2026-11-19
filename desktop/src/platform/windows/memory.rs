//! What a tab's programs use, and whether the tab is busy. A tab's
//! processes are the ones in its job object (process.rs), exactly what
//! sleeping it ends, named from a Toolhelp32 snapshot; a tab without a job
//! is followed down the snapshot's parent ids instead, for its memory only.
//! Memory is each process's private working set (tree.rs says why).

use std::collections::HashMap;
use std::mem;
use std::time::Duration;

use windows_sys::Win32::Foundation::{FILETIME, HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::ProcessStatus::{
    GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX,
    PROCESS_MEMORY_COUNTERS_EX2,
};
use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, GetProcessTimes, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_VM_READ,
};

use super::process::{self, Handle};
use crate::platform::tree::{self, Process};
use crate::platform::{Reading, Sample};

pub fn sample(roots: &[(u64, u32)]) -> Sample {
    // The jobs first and the snapshot after, so a process in a job that is
    // missing from the snapshot is one that ended in between.
    let jobs: Vec<Option<(Vec<u32>, bool)>> = roots
        .iter()
        .map(|&(_, pid)| {
            let (job, shell) = process::tree_of(pid)?;
            Some((job.pids()?, shell))
        })
        .collect();
    let rows = snapshot();
    let names: HashMap<u32, String> = rows.iter().map(|row| (row.pid, row.name.clone())).collect();
    let tabs = roots
        .iter()
        .zip(jobs)
        .map(|(&(tab, pid), job)| {
            let reading = match job {
                Some((members, shell)) => Reading {
                    bytes: tree::total(&members, memory),
                    cpu: tree::total(&members, cpu),
                    busy: tree::windows_busy(shell, pid, &members, &names),
                    procs: tree::fingerprint(&members),
                },
                // No job to say what sleeping would end: no guess either.
                None => {
                    let walked = tree::windows_walk(pid, &rows, created);
                    Reading {
                        bytes: tree::total(&walked, memory),
                        cpu: tree::total(&walked, cpu),
                        busy: None,
                        procs: tree::fingerprint(&walked),
                    }
                }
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

// Each root's processes as sample counts them: its job's, else those found
// down the snapshot's parent ids, taken only when some root has no job.
// None for a root that is gone.
pub(super) fn tab_members(roots: &[u32]) -> Vec<Option<Vec<u32>>> {
    let jobs: Vec<Option<Vec<u32>>> = roots
        .iter()
        .map(|&pid| process::tree_of(pid).and_then(|(job, _)| job.pids()))
        .collect();
    let rows = match jobs.iter().any(Option::is_none) {
        true => snapshot(),
        false => Vec::new(),
    };
    roots
        .iter()
        .zip(jobs)
        .map(|(&pid, job)| {
            job.or_else(|| {
                rows.iter()
                    .any(|row| row.pid == pid)
                    .then(|| tree::windows_walk(pid, &rows, created))
            })
        })
        .collect()
}

pub const METHOD: &str = "the private working set, what Task Manager shows";

// How much physical memory is left (platform::windows_tight).
fn tight() -> Option<bool> {
    // SAFETY: an all-zero MEMORYSTATUSEX is valid once dwLength says its
    // size, and GlobalMemoryStatusEx only writes the struct it is given.
    let mut status: MEMORYSTATUSEX = unsafe { mem::zeroed() };
    status.dwLength = mem::size_of::<MEMORYSTATUSEX>() as u32;
    let ok = unsafe { GlobalMemoryStatusEx(&mut status) } != 0;
    if !ok {
        return None;
    }
    crate::platform::windows_tight(status.ullAvailPhys, status.ullTotalPhys)
}

// Nothing says so between readings yet: a memory resource notification
// (CreateMemoryResourceNotification) could, waited on by a thread.
pub fn tight_signals() -> Option<futures_lite::stream::Boxed<()>> {
    None
}

// kennel's own CPU time, kernel and user, which Windows counts in 100 ns
// steps.
fn cpu_time() -> Option<Duration> {
    // SAFETY: GetCurrentProcess is a pseudo handle that is always open with
    // every right and needs no closing.
    times(unsafe { GetCurrentProcess() })
}

// A tab's process's CPU time, the same way.
fn cpu(pid: u32) -> Option<Duration> {
    let process = process::open(pid, PROCESS_QUERY_LIMITED_INFORMATION)?;
    times(process.raw())
}

// `process` must be open with at least PROCESS_QUERY_LIMITED_INFORMATION.
fn times(process: HANDLE) -> Option<Duration> {
    // SAFETY: all-zero FILETIMEs are valid, and the caller passes a handle
    // open with a right GetProcessTimes accepts.
    let mut times: [FILETIME; 4] = unsafe { mem::zeroed() };
    let [start, end, kernel, user] = &mut times;
    let ok = unsafe { GetProcessTimes(process, start, end, kernel, user) } != 0;
    let steps = |t: &FILETIME| (u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime);
    ok.then(|| Duration::from_nanos((steps(kernel) + steps(user)).saturating_mul(100)))
}

// Whether a process is still running.
#[cfg(test)]
pub fn alive(pid: u32) -> bool {
    use windows_sys::Win32::Foundation::WAIT_TIMEOUT;
    use windows_sys::Win32::System::Threading::{PROCESS_SYNCHRONIZE, WaitForSingleObject};

    process::open(pid, PROCESS_SYNCHRONIZE).is_some_and(|process| {
        // SAFETY: the handle is open with SYNCHRONIZE; a zero timeout only
        // polls.
        unsafe { WaitForSingleObject(process.raw(), 0) == WAIT_TIMEOUT }
    })
}

pub(super) fn snapshot() -> Vec<Process> {
    // SAFETY: a snapshot of every process takes no process id.
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snapshot == INVALID_HANDLE_VALUE || snapshot.is_null() {
        return Vec::new();
    }
    let snapshot = Handle::own(snapshot);
    let mut rows = Vec::new();
    // SAFETY: an all-zero PROCESSENTRY32W is valid once dwSize says its size.
    let mut entry: PROCESSENTRY32W = unsafe { mem::zeroed() };
    entry.dwSize = mem::size_of::<PROCESSENTRY32W>() as u32;
    // SAFETY: the snapshot is open and `entry` is sized as Windows expects.
    let mut more = unsafe { Process32FirstW(snapshot.raw(), &mut entry) } != 0;
    while more {
        let name = &entry.szExeFile;
        let end = name.iter().position(|&c| c == 0).unwrap_or(name.len());
        rows.push(Process {
            pid: entry.th32ProcessID,
            ppid: entry.th32ParentProcessID,
            name: String::from_utf16_lossy(&name[..end]),
        });
        // SAFETY: as above.
        more = unsafe { Process32NextW(snapshot.raw(), &mut entry) } != 0;
    }
    rows
}

// When the process started, in 100 ns steps since 1601.
pub(super) fn created(pid: u32) -> Option<u64> {
    let process = process::open(pid, PROCESS_QUERY_LIMITED_INFORMATION)?;
    // SAFETY: all-zero FILETIMEs are valid, and the handle is open with
    // PROCESS_QUERY_LIMITED_INFORMATION.
    let mut times: [FILETIME; 4] = unsafe { mem::zeroed() };
    let [start, end, kernel, user] = &mut times;
    let ok = unsafe { GetProcessTimes(process.raw(), start, end, kernel, user) } != 0;
    ok.then(|| (u64::from(start.dwHighDateTime) << 32) | u64::from(start.dwLowDateTime))
}

// In bytes, see tree::windows_bytes. A Windows older than
// PROCESS_MEMORY_COUNTERS_EX2 refuses its size, or leaves its new fields
// zero, and the older counters do then.
fn memory(pid: u32) -> Option<u64> {
    let process = process::open(pid, PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_VM_READ)?;
    // SAFETY: all-zero counters are valid; the pointer and size describe
    // them, and the handle is open with the rights Windows asks for.
    let mut counters: PROCESS_MEMORY_COUNTERS_EX2 = unsafe { mem::zeroed() };
    let size = mem::size_of_val(&counters) as u32;
    counters.cb = size;
    let ok = unsafe {
        GetProcessMemoryInfo(
            process.raw(),
            std::ptr::from_mut(&mut counters).cast::<PROCESS_MEMORY_COUNTERS>(),
            size,
        )
    } != 0;
    if ok {
        return tree::windows_bytes(counters.PrivateWorkingSetSize, counters.PrivateUsage);
    }
    // SAFETY: as above, for the older counters.
    let mut counters: PROCESS_MEMORY_COUNTERS_EX = unsafe { mem::zeroed() };
    let size = mem::size_of_val(&counters) as u32;
    counters.cb = size;
    let ok = unsafe {
        GetProcessMemoryInfo(
            process.raw(),
            std::ptr::from_mut(&mut counters).cast::<PROCESS_MEMORY_COUNTERS>(),
            size,
        )
    } != 0;
    if ok {
        tree::windows_bytes(0, counters.PrivateUsage)
    } else {
        None
    }
}
