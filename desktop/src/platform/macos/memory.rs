//! What a tab's programs use, and whether its shell is busy, read through
//! libproc: each tab's processes found by asking for children
//! (proc_listchildpids), each one described by proc_pidinfo, and its memory
//! and CPU time from proc_pid_rusage. The rules are Linux's (tree.rs).
//! Whether memory is tight is the kernel's pressure level, and libdispatch
//! says when it turns critical.

use std::ffi::{c_int, c_void};
use std::mem;
use std::time::Duration;

use futures_lite::StreamExt;
use futures_lite::stream::Boxed;

use crate::platform::tree::{self, Stat};
use crate::platform::unix::cpu_time;
use crate::platform::{Reading, Sample, mac_tight};

// Each root's processes, as tab_tree finds them, from one walk; empty for a
// root that is gone.
pub(super) fn tab_trees(roots: &[u32]) -> Vec<Vec<u32>> {
    let (table, children) = tree::walk(roots.iter().copied(), children, stat);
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
    let (table, children) = tree::walk([pid], children, stat);
    match table.contains_key(&pid) {
        true => tree::tree(pid, &table, &children),
        false => Vec::new(),
    }
}

pub fn sample(roots: &[(u64, u32)]) -> Sample {
    let (table, children) = tree::walk(roots.iter().map(|&(_, pid)| pid), children, stat);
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
        tight: pressure_level().and_then(mac_tight),
    }
}

pub const METHOD: &str = "the physical footprint, what Activity Monitor shows";

// The level Activity Monitor's memory pressure graph shows, which any user
// may read.
fn pressure_level() -> Option<i64> {
    let mut level: c_int = 0;
    let mut size = mem::size_of_val(&level);
    // SAFETY: the name is a C string, and the pointer and size describe an
    // int, which is what this sysctl gives.
    let done = unsafe {
        libc::sysctlbyname(
            c"kern.memorystatus_vm_pressure_level".as_ptr(),
            std::ptr::from_mut(&mut level).cast(),
            &mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    (done == 0 && size == mem::size_of_val(&level)).then_some(i64::from(level))
}

// dispatch/source.h: DISPATCH_MEMORYPRESSURE_CRITICAL, the level mac_tight
// counts as tight.
const PRESSURE_CRITICAL: usize = 0x04;

// A libdispatch memory pressure source on a global queue, which runs its
// handler only when the level rises to critical. It holds no
// thread and wakes nothing in between.
pub fn tight_signals() -> Option<Boxed<()>> {
    // Room for one: signals that come while kennel is still looking are
    // the same news.
    let (told, signals) = async_channel::bounded::<()>(1);
    let context = Box::into_raw(Box::new(told));
    // SAFETY: the source type is libdispatch's own static, and a global
    // queue is never released. The context is the Sender boxed above,
    // freed by `forget` once the source is cancelled and done with it.
    let source = unsafe {
        let queue = dispatch_get_global_queue(0, 0);
        let source = dispatch_source_create(
            &raw const _dispatch_source_type_memorypressure,
            0,
            PRESSURE_CRITICAL,
            queue,
        );
        if source.is_null() {
            drop(Box::from_raw(context));
            return None;
        }
        dispatch_set_context(source, context.cast());
        dispatch_set_finalizer_f(source, forget);
        dispatch_source_set_event_handler_f(source, heard);
        dispatch_resume(source);
        source
    };
    let source = Source(source as usize);
    // The stream owns the source: dropping it cancels the source.
    Some(
        signals
            .map(move |()| {
                let _ = &source;
            })
            .boxed(),
    )
}

extern "C" fn heard(context: *mut c_void) {
    // SAFETY: the context is the Sender tight_signals() boxed, alive until
    // the finalizer runs, which is after the last handler.
    let told = unsafe { &*context.cast::<async_channel::Sender<()>>() };
    let _ = told.try_send(());
}

extern "C" fn forget(context: *mut c_void) {
    // SAFETY: the finalizer runs once, after the last handler, on the
    // Sender boxed in tight_signals().
    drop(unsafe { Box::from_raw(context.cast::<async_channel::Sender<()>>()) });
}

// The source, as a number so the stream is Send.
struct Source(usize);

impl Drop for Source {
    fn drop(&mut self) {
        let source = self.0 as *mut c_void;
        // SAFETY: the source was made by tight_signals() and is cancelled
        // and released once, here. libdispatch keeps it alive for a handler
        // already running, and runs the finalizer after it.
        unsafe {
            dispatch_source_cancel(source);
            dispatch_release(source);
        }
    }
}

// libdispatch, part of libSystem.
unsafe extern "C" {
    static _dispatch_source_type_memorypressure: u8;
    fn dispatch_get_global_queue(identifier: isize, flags: usize) -> *mut c_void;
    fn dispatch_source_create(
        kind: *const u8,
        handle: usize,
        mask: usize,
        queue: *mut c_void,
    ) -> *mut c_void;
    fn dispatch_set_context(object: *mut c_void, context: *mut c_void);
    fn dispatch_set_finalizer_f(object: *mut c_void, finalizer: extern "C" fn(*mut c_void));
    fn dispatch_source_set_event_handler_f(
        source: *mut c_void,
        handler: extern "C" fn(*mut c_void),
    );
    fn dispatch_resume(object: *mut c_void);
    fn dispatch_source_cancel(source: *mut c_void);
    fn dispatch_release(object: *mut c_void);
}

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

pub(super) fn stat(pid: u32) -> Option<Stat> {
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

    // Any user reads the level, and it is one the rules know.
    #[test]
    fn the_pressure_level_is_read_and_known() {
        let level = pressure_level().expect("no pressure level");
        assert!(mac_tight(level).is_some(), "{level}");
        assert!(sample(&[]).tight.is_some());
    }

    // Made and dropped again, the source goes without a signal ever having
    // come, and a second one can be made after.
    #[test]
    fn the_pressure_source_is_made_and_let_go() {
        for _ in 0..2 {
            let signals = tight_signals().expect("no memory pressure source");
            drop(signals);
        }
    }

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
