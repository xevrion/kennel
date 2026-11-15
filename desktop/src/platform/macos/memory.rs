//! What a tab's programs use, and whether its shell is busy, read through
//! libproc: each tab's processes found by asking for children
//! (proc_listchildpids), each one described by proc_pidinfo, and its memory
//! and CPU time from proc_pid_rusage. The rules are Linux's (tree.rs).

use std::ffi::c_int;
use std::mem;
use std::time::Duration;

use crate::platform::tree::{self, Stat};
use crate::platform::unix::cpu_time;
use crate::platform::{Reading, Sample};

pub fn sample(roots: &[(u64, u32)]) -> Sample {
    let (table, children) = tree::walk(roots.iter().map(|&(_, pid)| pid), children, stat);
    let tabs = roots
        .iter()
        .map(|&(tab, pid)| {
            let tree = tree::tree(pid, &table, &children);
            let reading = Reading {
                bytes: tree::total(&tree, memory),
                cpu: tree::total(&tree, cpu),
                busy: tree::busy(pid, &tree, &table),
            };
            (tab, pid, reading)
        })
        .collect();
    Sample {
        own: memory(std::process::id()),
        cpu: cpu_time(),
        tabs,
    }
}

pub const METHOD: &str = "the physical footprint, what Activity Monitor shows";

// Whether a process is still there and not just waiting to be reaped.
#[cfg(test)]
pub fn alive(pid: u32) -> bool {
    // SZOMB in sys/proc.h.
    const ZOMBIE: u32 = 5;
    bsd_info(pid).is_some_and(|info| info.pbi_status != ZOMBIE)
}

pub(super) fn bsd_info(pid: u32) -> Option<libc::proc_bsdinfo> {
    let pid = c_int::try_from(pid).ok()?;
    // SAFETY: an all-zero proc_bsdinfo is valid, and the pointer and size
    // describe it.
    let mut info: libc::proc_bsdinfo = unsafe { mem::zeroed() };
    let size = mem::size_of_val(&info) as c_int;
    let read = unsafe {
        libc::proc_pidinfo(
            pid,
            libc::PROC_PIDTBSDINFO,
            0,
            std::ptr::from_mut(&mut info).cast(),
            size,
        )
    };
    (read == size).then_some(info)
}

fn stat(pid: u32) -> Option<Stat> {
    let info = bsd_info(pid)?;
    // proc_bsdinfo has no session, which tells a daemon from the tab's own.
    // SAFETY: getsid only reads its argument.
    let session = unsafe { libc::getsid(pid as libc::pid_t) };
    if session < 0 {
        return None;
    }
    let comm: Vec<u8> = info.pbi_comm.iter().map(|&c| c as u8).collect();
    Some(tree::mac_stat(
        &comm,
        info.pbi_status,
        info.pbi_ppid,
        info.pbi_pgid,
        info.e_tdev,
        info.e_tpgid,
        session,
    ))
}

// The pids whose parent is `pid`. libproc's count has been the number of
// pids on some releases and of bytes on others, so the buffer starts zeroed
// and what reads as zero is no pid (0 is the kernel, nobody's child).
fn children(pid: u32) -> Vec<u32> {
    let Ok(pid) = libc::pid_t::try_from(pid) else {
        return Vec::new();
    };
    let mut room = 64;
    loop {
        let mut pids = vec![0 as libc::pid_t; room];
        let bytes = mem::size_of_val(pids.as_slice()) as c_int;
        // SAFETY: the buffer is `bytes` long.
        let count = unsafe { libc::proc_listchildpids(pid, pids.as_mut_ptr().cast(), bytes) };
        let Ok(count) = usize::try_from(count) else {
            return Vec::new();
        };
        // A full buffer may have left some out: ask again with more room.
        if count >= room && room < 16 * 1024 {
            room *= 4;
            continue;
        }
        return pids
            .into_iter()
            .take(count)
            .filter_map(|kid| u32::try_from(kid).ok().filter(|&kid| kid != 0))
            .collect();
    }
}

// In bytes: the physical footprint, what Activity Monitor shows as a
// process's memory. It counts the process's own pages, compressed ones
// included, and not the shared libraries' pages that PSS gives each a share
// of. Allowed for the user's own processes.
fn memory(pid: u32) -> Option<u64> {
    let usage = usage(pid)?;
    (usage.ri_phys_footprint > 0).then_some(usage.ri_phys_footprint)
}

// The CPU time a process has used, user and system. proc_pid_rusage gives
// it in mach absolute time units, which are nanoseconds on Intel and
// ticks of a slower clock on Apple silicon, so it is scaled by the
// timebase.
fn cpu(pid: u32) -> Option<Duration> {
    let usage = usage(pid)?;
    let ticks = usage.ri_user_time.checked_add(usage.ri_system_time)?;
    Some(Duration::from_nanos(nanos(ticks, timebase()?)))
}

fn nanos(ticks: u64, (numer, denom): (u32, u32)) -> u64 {
    let nanos = u128::from(ticks) * u128::from(numer) / u128::from(denom.max(1));
    u64::try_from(nanos).unwrap_or(u64::MAX)
}

// mach_timebase_info's numer and denom. Declared here rather than taken
// from libc, which marks its own copy deprecated.
fn timebase() -> Option<(u32, u32)> {
    #[repr(C)]
    struct Timebase {
        numer: u32,
        denom: u32,
    }
    unsafe extern "C" {
        fn mach_timebase_info(info: *mut Timebase) -> c_int;
    }
    let mut info = Timebase { numer: 0, denom: 0 };
    // SAFETY: mach_timebase_info only writes the struct it is given, which
    // has the layout mach/mach_time.h declares.
    let done = unsafe { mach_timebase_info(&mut info) };
    (done == 0 && info.numer > 0 && info.denom > 0).then_some((info.numer, info.denom))
}

fn usage(pid: u32) -> Option<libc::rusage_info_v4> {
    let pid = c_int::try_from(pid).ok()?;
    // SAFETY: an all-zero rusage_info_v4 is valid; proc_pid_rusage writes
    // one for RUSAGE_INFO_V4 into the pointer it is given.
    let mut usage: libc::rusage_info_v4 = unsafe { mem::zeroed() };
    let done = unsafe {
        libc::proc_pid_rusage(
            pid,
            libc::RUSAGE_INFO_V4,
            std::ptr::from_mut(&mut usage).cast(),
        )
    };
    (done == 0).then_some(usage)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn apple_silicon_ticks_become_nanoseconds() {
        // 24 MHz: 125/3 ns a tick.
        assert_eq!(nanos(24_000_000, (125, 3)), 1_000_000_000);
        assert_eq!(nanos(7, (1, 1)), 7);
        assert_eq!(nanos(u64::MAX, (125, 3)), u64::MAX);
    }

    // A process that spins for a moment has used at least that much CPU,
    // counted in time and not in the timebase's ticks, which on Apple
    // silicon would read about forty times too low.
    #[test]
    fn a_busy_process_reads_its_own_cpu_time() {
        let before = cpu(std::process::id()).unwrap();
        let start = std::time::Instant::now();
        let mut n: u64 = 0;
        while start.elapsed() < Duration::from_millis(300) {
            n = std::hint::black_box(n.wrapping_add(1));
        }
        let used = cpu(std::process::id()).unwrap() - before;
        assert!(used >= Duration::from_millis(200), "{used:?}");
    }
}
