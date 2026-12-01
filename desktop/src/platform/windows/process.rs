//! Child processes. Windows has no process groups to signal, so a group is
//! a job object: everything the child starts lands in it too, and ending the
//! job ends them all. A tab's program gets a job of its own that ends with
//! the tab, since closing a pseudoconsole hangs up nobody the way closing a
//! unix terminal does. Your status line runs the way claude runs it on
//! Windows.

use std::env;
use std::ffi::{OsStr, OsString, c_void};
use std::io;
use std::mem;
use std::ops::{Deref, DerefMut};
use std::os::windows::ffi::OsStringExt;
use std::os::windows::io::AsRawHandle;
#[cfg(test)]
use std::path::Path;
use std::path::PathBuf;
use std::process::{Child, Command};
use std::ptr;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use windows_sys::Wdk::System::Threading::{NtQueryInformationProcess, ProcessBasicInformation};
use windows_sys::Win32::Foundation::{CloseHandle, ERROR_INSUFFICIENT_BUFFER, HANDLE, NO_ERROR};
use windows_sys::Win32::NetworkManagement::IpHelper::{
    GetExtendedTcpTable, MIB_TCP6ROW_OWNER_PID, MIB_TCPROW_OWNER_PID, TCP_TABLE_OWNER_PID_LISTENER,
};
use windows_sys::Win32::Networking::WinSock::{AF_INET, AF_INET6};
use windows_sys::Win32::System::Diagnostics::Debug::ReadProcessMemory;
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, IsProcessInJob, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOBOBJECT_BASIC_PROCESS_ID_LIST, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JobObjectBasicProcessIdList, JobObjectExtendedLimitInformation, QueryInformationJobObject,
    SetInformationJobObject, TerminateJobObject,
};
use windows_sys::Win32::System::Threading::{
    IsWow64Process, OpenProcess, PROCESS_ACCESS_RIGHTS, PROCESS_BASIC_INFORMATION,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SET_QUOTA, PROCESS_TERMINATE, PROCESS_VM_READ,
};

use crate::platform::{Ended, Running, ports, tree};

// A handle kennel opened, closed when dropped.
pub(super) struct Handle(HANDLE);

// SAFETY: a kernel handle is a number valid in the whole process; Windows
// lets any thread use or close it.
unsafe impl Send for Handle {}
unsafe impl Sync for Handle {}

impl Handle {
    // Takes over a handle Windows just returned, which must be valid.
    pub(super) fn own(handle: HANDLE) -> Handle {
        Handle(handle)
    }

    pub(super) fn raw(&self) -> HANDLE {
        self.0
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: the handle is kennel's own and closed only here.
        unsafe { CloseHandle(self.0) };
    }
}

// The process `pid`, for what `access` allows, or None when it is gone or
// Windows refuses.
pub(super) fn open(pid: u32, access: PROCESS_ACCESS_RIGHTS) -> Option<Handle> {
    // SAFETY: OpenProcess only reads its arguments.
    let handle = unsafe { OpenProcess(access, 0, pid) };
    (!handle.is_null()).then_some(Handle(handle))
}

// A job object. Processes a member starts join it, and none may break away.
// node and bun put each child they start in a job of their own that lets it
// break away silently, and a silent breakaway leaves every job above that
// allows breaking away too: were this one to allow it, an agent's commands
// and MCP servers would leave the tab's job and outlive it. The cost is that
// a program asking outright to break away (CREATE_BREAKAWAY_FROM_JOB) from
// inside a tab is refused with ERROR_ACCESS_DENIED; node, bun, Rust and
// Python never ask unless told to.
pub(super) struct Job(Handle);

impl Job {
    // With `kill_on_close`, closing the last handle to the job ends
    // everything in it, kennel exiting or crashing included.
    fn new(kill_on_close: bool) -> Option<Job> {
        // SAFETY: both arguments may be null: no security attributes, no name.
        let job = unsafe { CreateJobObjectW(ptr::null(), ptr::null()) };
        if job.is_null() {
            return None;
        }
        let job = Job(Handle(job));
        // SAFETY: an all-zero JOBOBJECT_EXTENDED_LIMIT_INFORMATION is valid.
        let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { mem::zeroed() };
        limits.BasicLimitInformation.LimitFlags = if kill_on_close {
            JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
        } else {
            0
        };
        // SAFETY: the pointer and size describe `limits`, which lives for
        // the call.
        let set = unsafe {
            SetInformationJobObject(
                job.0.raw(),
                JobObjectExtendedLimitInformation,
                ptr::from_ref(&limits).cast(),
                mem::size_of_val(&limits) as u32,
            )
        };
        (set != 0).then_some(job)
    }

    fn assign(&self, process: HANDLE) -> bool {
        // SAFETY: both handles are open; the process one needs
        // PROCESS_SET_QUOTA and PROCESS_TERMINATE.
        unsafe { AssignProcessToJobObject(self.0.raw(), process) != 0 }
    }

    fn terminate(&self) {
        // SAFETY: the job handle is open.
        unsafe { TerminateJobObject(self.0.raw(), 1) };
    }

    // The ids of every process in the job now, or None if Windows won't say.
    pub(super) fn pids(&self) -> Option<Vec<u32>> {
        // The list is a header and then one id per process, each as wide as
        // a pointer.
        let header = mem::offset_of!(JOBOBJECT_BASIC_PROCESS_ID_LIST, ProcessIdList)
            / mem::size_of::<usize>();
        let mut room = 64;
        loop {
            let mut buffer = vec![0usize; header + room];
            let bytes = mem::size_of_val(buffer.as_slice()) as u32;
            // SAFETY: the buffer is `bytes` long and aligned for the header.
            let ok = unsafe {
                QueryInformationJobObject(
                    self.0.raw(),
                    JobObjectBasicProcessIdList,
                    buffer.as_mut_ptr().cast::<c_void>(),
                    bytes,
                    ptr::null_mut(),
                )
            } != 0;
            // SAFETY: the buffer starts with the header, zeroed or filled in.
            let list = unsafe { &*buffer.as_ptr().cast::<JOBOBJECT_BASIC_PROCESS_ID_LIST>() };
            let (assigned, listed) = (
                list.NumberOfAssignedProcesses as usize,
                list.NumberOfProcessIdsInList as usize,
            );
            if ok && listed >= assigned {
                let ids = &buffer[header..header + listed.min(room)];
                return Some(ids.iter().map(|&id| id as u32).collect());
            }
            // Too many to fit: more room, up to a size no tab reaches.
            if assigned <= room || room >= 16 * 1024 {
                return None;
            }
            room = assigned + 16;
        }
    }
}

// Process groups.

pub struct Group {
    child: Child,
    // None if Windows wouldn't make or fill one; the child then stands alone.
    job: Option<Job>,
}

impl Deref for Group {
    type Target = Child;

    fn deref(&self) -> &Child {
        &self.child
    }
}

impl DerefMut for Group {
    fn deref_mut(&mut self) -> &mut Child {
        &mut self.child
    }
}

// The job ends its processes only when stopped, not when dropped, so what
// a status line command sends to the background is left to finish as on
// unix. kennel runs without a console of its own, so a console program it
// starts would open a window; the command gets none (this sets its creation
// flags). What the child starts before it joins the job, in the moment
// after it starts, stays out of it.
pub fn spawn_in_group(command: &mut Command) -> io::Result<Group> {
    kennel::platform::hide_console(command);
    let child = command.spawn()?;
    let job = Job::new(false).filter(|job| job.assign(child.as_raw_handle()));
    Ok(Group { child, job })
}

// No signal reaches a process in another console, so nothing asks first: a
// child given `grace` gets that long to end by itself (codex's app-server
// does once its input closes), then the whole job goes, then the child is
// reaped.
pub fn stop_group(group: &mut Group, grace: Duration) {
    let deadline = Instant::now() + grace;
    while Instant::now() < deadline && !matches!(group.child.try_wait(), Ok(Some(_))) {
        thread::sleep(Duration::from_millis(20));
    }
    match &group.job {
        Some(job) => job.terminate(),
        None => {
            let _ = group.child.kill();
        }
    }
    let _ = group.child.wait();
}

// Your status line runs in Git Bash or PowerShell, as claude runs it
// (console.rs).
pub use super::console::{exit_on_cancel, status_line_command, stop_on_cancel};

pub fn exe_path() -> Option<PathBuf> {
    env::current_exe().ok()
}

// The holder (holder/client.rs): no console, a process group of its own so
// a ctrl+c in the terminal that started kennel misses it, and out of any
// job kennel was started in (a terminal's or an IDE's), whose end would
// take it along. A job that allows no breakaway refuses that flag, and the
// holder then starts inside it. Not built or tried on Windows yet.
#[cfg(feature = "holder")]
pub fn spawn_detached(command: &mut Command) -> io::Result<()> {
    use std::os::windows::process::CommandExt;
    use windows_sys::Win32::System::Threading::{
        CREATE_BREAKAWAY_FROM_JOB, CREATE_NEW_PROCESS_GROUP, DETACHED_PROCESS,
    };
    let apart = DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP;
    command.creation_flags(apart | CREATE_BREAKAWAY_FROM_JOB);
    if command.spawn().is_ok() {
        return Ok(());
    }
    command.creation_flags(apart);
    command.spawn().map(drop)
}

// A tab's programs.

// The PATH the tab's program will see, its own when its variables set one
// (a folder's settings, or the status line putting kennel's folder first),
// else the one portable-pty reads from the registry for every tab
// (procs::tab_path), so a program installed since kennel started starts as
// the new tab dialog said it would. Searched by PATHEXT so npm's
// extension-less shim is never picked (see pty.rs).
pub fn program_path(program: &str, env: &[(String, String)]) -> Option<PathBuf> {
    if kennel::platform::names_a_path(program) {
        return None;
    }
    match tree::windows_tab_path(env) {
        Some(path) => kennel::platform::find_program_on(program, Some(OsStr::new(path))),
        None => kennel::platform::find_program_on(program, crate::procs::tab_path().as_deref()),
    }
}

// The tab's job object, which ends everything in it when the tab's `Tree`
// drops. Registered by the program's pid, so memory.rs can list the tab's
// processes by it.
pub struct Tree {
    pid: u32,
    job: Arc<Job>,
}

impl Drop for Tree {
    fn drop(&mut self) {
        let mut trees = TREES.lock().unwrap_or_else(|e| e.into_inner());
        trees.retain(|tree| !(tree.pid == self.pid && Arc::ptr_eq(&tree.job, &self.job)));
        // The last handle to the job closes with `self.job`, or with the
        // copy memory.rs holds while it reads it, ending the processes.
    }
}

struct Held {
    pid: u32,
    job: Arc<Job>,
    // The tab runs a shell rather than an agent, for the busy rule.
    shell: bool,
}

static TREES: Mutex<Vec<Held>> = Mutex::new(Vec::new());

// Waits for a tab's program to end and gives its exit code. Nothing stops
// a program on Windows the way ctrl+z does on unix, so there is nothing to
// continue.
pub fn wait_tab(child: &mut dyn portable_pty::Child, _: Option<u32>) -> u32 {
    child.wait().map_or(1, |status| status.exit_code())
}

// Puts the program in a job that ends with the tab. Whatever the program
// started in the moment before this ran stays out, as with spawn_in_group.
pub fn hold_tree(pid: u32, program: &str) -> Option<Tree> {
    let job = Job::new(true)?;
    let process = open(pid, PROCESS_SET_QUOTA | PROCESS_TERMINATE)?;
    if !job.assign(process.raw()) {
        return None;
    }
    let job = Arc::new(job);
    let held = Held {
        pid,
        job: job.clone(),
        shell: tree::windows_shell(program),
    };
    TREES.lock().unwrap_or_else(|e| e.into_inner()).push(held);
    Some(Tree { pid, job })
}

// The job holding the tab whose program is `pid`, and whether that program
// is a shell. The newest registration wins: a pid Windows reused while an
// older tab still held its exited program's job is the new tab's.
pub(super) fn tree_of(pid: u32) -> Option<(Arc<Job>, bool)> {
    let trees = TREES.lock().unwrap_or_else(|e| e.into_inner());
    let held = trees.iter().rev().find(|held| held.pid == pid)?;
    Some((held.job.clone(), held.shell))
}

// The program of the tab whose job holds `pid`, if one does. A job keeps
// everything started inside it, however it was started and whatever its
// parent did, and kennel's jobs let nothing break away, so this is what
// tells a program in a tab from one of yours on Windows (ipc::caller).
pub(super) fn tab_holding(pid: u32) -> Option<u32> {
    let process = open(pid, PROCESS_QUERY_LIMITED_INFORMATION)?;
    let trees = TREES.lock().unwrap_or_else(|e| e.into_inner());
    let holder = trees.iter().rev().find(|held| {
        let mut inside: windows_sys::core::BOOL = 0;
        // SAFETY: both handles are open, the process's with
        // PROCESS_QUERY_LIMITED_INFORMATION, and `inside` outlives the call.
        let asked = unsafe { IsProcessInJob(process.raw(), held.job.0.raw(), &mut inside) };
        asked != 0 && inside != 0
    });
    holder.map(|held| held.pid)
}

// A process's folder.

// Where a 64-bit process keeps its current folder, which is what Windows
// changes when it cds: the PEB's ProcessParameters pointer, and in those
// parameters CurrentDirectory.DosPath, a UNICODE_STRING (length in bytes,
// then the address of its UTF-16 text). Not in Microsoft's documented
// structures, but the same since Windows XP x64; debuggers and process
// explorers read it the same way. CommandLine, another UNICODE_STRING, sits
// in the same parameters.
const PEB_PARAMETERS: usize = 0x20;
const PARAMETERS_CURRENT_DIRECTORY: usize = 0x38;
const PARAMETERS_COMMAND_LINE: usize = 0x70;
const STRING_BUFFER: usize = 8;

// PowerShell keeps its location to itself and leaves the process's folder
// where it started, so in a PowerShell tab this is the tab's folder, as if
// unknown; cmd and Git Bash move it.
pub fn cwd(pid: u32) -> Option<PathBuf> {
    let wide = parameter_text(pid, PARAMETERS_CURRENT_DIRECTORY)?;
    // NTFS allows names that aren't valid UTF-16, so the text is kept as
    // Windows gave it.
    let path = PathBuf::from(OsString::from_wide(&wide));
    Some(kennel::platform::canonical(&path))
}

// Not read yet: Windows names a process's open files only through its
// handle table (NtQuerySystemInformation), and a codex tab then learns its
// session by time alone (launch::discover_codex).
pub fn open_files(_: u32) -> Option<Vec<PathBuf>> {
    None
}

// The ports each tab's processes listen on: Windows' table of TCP
// listeners with the process owning each (GetExtendedTcpTable), IPv4 and
// IPv6, kept to the processes in the tab's job.
pub fn listening(roots: &[u32]) -> Vec<Option<Vec<u16>>> {
    let members = super::memory::tab_members(roots);
    if members.iter().all(Option::is_none) {
        return vec![None; roots.len()];
    }
    let rows: Vec<(u32, u32)> = [
        listeners::<MIB_TCPROW_OWNER_PID>(AF_INET, |row| (row.dwOwningPid, row.dwLocalPort)),
        listeners::<MIB_TCP6ROW_OWNER_PID>(AF_INET6, |row| (row.dwOwningPid, row.dwLocalPort)),
    ]
    .concat();
    members
        .into_iter()
        .map(|members| members.map(|members| ports::windows_listening(&rows, &members)))
        .collect()
}

// One family's listeners as (owning pid, dwLocalPort). The table is a
// count and then that many rows of `Row`; it can grow between asking for
// its size and reading it, so a few tries.
fn listeners<Row: Copy>(family: u16, of: impl Fn(&Row) -> (u32, u32)) -> Vec<(u32, u32)> {
    let mut size: u32 = 0;
    for _ in 0..4 {
        // u64s, so the rows are aligned however the table lays them out.
        let mut buffer = vec![0u64; (size as usize).div_ceil(8).max(1)];
        let mut room = (buffer.len() * 8) as u32;
        // SAFETY: the buffer is `room` bytes long, and `room` outlives the
        // call.
        let done = unsafe {
            GetExtendedTcpTable(
                buffer.as_mut_ptr().cast::<c_void>(),
                &mut room,
                0,
                u32::from(family),
                TCP_TABLE_OWNER_PID_LISTENER,
                0,
            )
        };
        if done == ERROR_INSUFFICIENT_BUFFER {
            // A little more, for listeners opened since.
            size = room + 16 * mem::size_of::<Row>() as u32;
            continue;
        }
        if done != NO_ERROR {
            return Vec::new();
        }
        let bytes = buffer.len() * 8;
        let count = buffer[0] as u32 as usize;
        // dwNumEntries, then the rows from the first one's alignment.
        let start = mem::align_of::<Row>().max(mem::size_of::<u32>());
        let fits = (bytes.saturating_sub(start)) / mem::size_of::<Row>();
        // SAFETY: the rows start `start` bytes in, within the buffer, which
        // the call filled with `count` of them; no more than fit are read.
        let rows = unsafe {
            std::slice::from_raw_parts(
                buffer.as_ptr().cast::<u8>().add(start).cast::<Row>(),
                count.min(fits),
            )
        };
        return rows.iter().map(&of).collect();
    }
    Vec::new()
}

// The processes running now, from a Toolhelp snapshot. Only one that may
// be a claude or codex by its name (platform::may_run_agent) has its
// command line and folder read, from its PEB; other users' processes
// refuse that, and are left without them.
pub fn running() -> Option<Vec<Running>> {
    let rows = super::memory::snapshot();
    if rows.is_empty() {
        return None;
    }
    let running = rows
        .into_iter()
        .map(|row| {
            let agent = crate::platform::may_run_agent(&row.name);
            Running {
                pid: row.pid,
                ppid: row.ppid,
                args: agent
                    .then(|| parameter_text(row.pid, PARAMETERS_COMMAND_LINE))
                    .flatten()
                    .map(|wide| crate::platform::windows_args(&String::from_utf16_lossy(&wide))),
                cwd: agent.then(|| cwd(row.pid)).flatten(),
                name: row.name,
            }
        })
        .collect();
    Some(running)
}

// The command line of the program a shell tab runs now
// (tree::windows_foreground), from the tab's job and a Toolhelp snapshot,
// and that program's PEB. None while the shell is at its prompt, for a tab
// with no job, or where it can't be read.
pub fn foreground(pid: u32) -> Option<Vec<String>> {
    let (job, _) = tree_of(pid)?;
    let members = job.pids()?;
    let rows = super::memory::snapshot();
    let program = tree::windows_foreground(pid, &members, &rows, super::memory::created)?;
    let wide = parameter_text(program, PARAMETERS_COMMAND_LINE)?;
    let args = crate::platform::windows_args(&String::from_utf16_lossy(&wide));
    (!args.is_empty()).then_some(args)
}

// A UNICODE_STRING `at` bytes into a process's ProcessParameters, as
// UTF-16.
fn parameter_text(pid: u32, at: usize) -> Option<Vec<u16>> {
    // The offsets above are a 64-bit process's.
    if mem::size_of::<usize>() != 8 {
        return None;
    }
    let process = open(pid, PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_VM_READ)?;
    let mut wow64 = 0;
    // SAFETY: the handle is open with PROCESS_QUERY_LIMITED_INFORMATION.
    // A 32-bit process keeps its folder in its own 32-bit PEB.
    if unsafe { IsWow64Process(process.raw(), &mut wow64) } == 0 || wow64 != 0 {
        return None;
    }
    // SAFETY: an all-zero PROCESS_BASIC_INFORMATION is valid, and the
    // pointer and size describe it.
    let mut info: PROCESS_BASIC_INFORMATION = unsafe { mem::zeroed() };
    let status = unsafe {
        NtQueryInformationProcess(
            process.raw(),
            ProcessBasicInformation,
            ptr::from_mut(&mut info).cast(),
            mem::size_of_val(&info) as u32,
            ptr::null_mut(),
        )
    };
    let peb = info.PebBaseAddress as usize;
    if status < 0 || peb == 0 {
        return None;
    }
    let parameters: usize = read(&process, peb + PEB_PARAMETERS)?;
    let string = parameters + at;
    let length: u16 = read(&process, string)?;
    let text: usize = read(&process, string + STRING_BUFFER)?;
    let mut wide = vec![0u16; usize::from(length) / 2];
    if wide.is_empty() || text == 0 || !read_into(&process, text, &mut wide) {
        return None;
    }
    Some(wide)
}

// A plain value from another process's memory.
fn read<T: Copy + Default>(process: &Handle, at: usize) -> Option<T> {
    let mut value = [T::default()];
    read_into(process, at, &mut value).then_some(value[0])
}

fn read_into<T: Copy>(process: &Handle, at: usize, into: &mut [T]) -> bool {
    let size = mem::size_of_val(into);
    let mut done = 0;
    // SAFETY: `into` is `size` bytes kennel owns; Windows checks the other
    // process's side and fails rather than reading what isn't mapped.
    let ok = unsafe {
        ReadProcessMemory(
            process.raw(),
            at as *const c_void,
            into.as_mut_ptr().cast(),
            size,
            &mut done,
        )
    };
    ok != 0 && done == size
}

// Windows runs a file by its extension, not a mode bit.
#[cfg(test)]
pub fn make_executable(_: &Path) {}

// A shell script doesn't run as a program here, and nothing has the
// signals such a stand-in agent counts on: tests that need one stop short.
#[cfg(test)]
pub const RUNS_SCRIPTS: bool = false;
// A name PATHEXT has, so a test's stand-in program is found by its name.
#[cfg(test)]
pub const PROGRAM_EXTENSION: &str = ".cmd";

// Background mode lowers the thread's CPU, disk and memory priority. The
// thread leaves it again once the work is done, panicking or not.
pub fn in_background<T: Send>(work: impl FnOnce() -> T + Send) -> T {
    use windows_sys::Win32::System::Threading::{
        GetCurrentThread, SetThreadPriority, THREAD_MODE_BACKGROUND_BEGIN,
        THREAD_MODE_BACKGROUND_END,
    };
    struct Mode;
    impl Drop for Mode {
        fn drop(&mut self) {
            // SAFETY: as below.
            unsafe {
                SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_END);
            }
        }
    }
    // SAFETY: GetCurrentThread returns a pseudo handle that needs no
    // closing, and SetThreadPriority only reads its arguments.
    unsafe {
        SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_BEGIN);
    }
    let _mode = Mode;
    work()
}

// A process kennel waits to see quit (ui/when_quits.rs): its handle, which
// is signaled when it exits, and an event that ends the wait early. A
// handle holds the process itself, not its number, so a pid reused after
// it quits is never mistaken for it.
pub struct Exit {
    process: Handle,
    stop: Handle,
}

// The exit of `pid`, to wait for, or None when it is gone already or
// Windows refuses.
pub fn exit_of(pid: u32) -> Option<Exit> {
    use windows_sys::Win32::System::Threading::{CreateEventW, PROCESS_SYNCHRONIZE};

    let process = open(pid, PROCESS_SYNCHRONIZE)?;
    // SAFETY: an unnamed manual-reset event, not set, with default security.
    let stop = unsafe { CreateEventW(ptr::null(), 1, 0, ptr::null()) };
    (!stop.is_null()).then(|| Exit {
        process,
        stop: Handle(stop),
    })
}

impl Exit {
    // Blocks until the process quits, stop() is called or the wait fails.
    pub fn wait(&self) -> Ended {
        use windows_sys::Win32::Foundation::WAIT_OBJECT_0;
        use windows_sys::Win32::System::Threading::{INFINITE, WaitForMultipleObjects};

        let handles = [self.stop.raw(), self.process.raw()];
        // SAFETY: two handles kennel owns, open with SYNCHRONIZE. The stop
        // event comes first, so it wins when both are signaled.
        let got = unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, INFINITE) };
        match got {
            WAIT_OBJECT_0 => Ended::Stopped,
            _ if got == WAIT_OBJECT_0 + 1 => Ended::Quit,
            _ => Ended::Failed,
        }
    }

    // Ends a wait under way, or the next one, without the process quitting.
    pub fn stop(&self) {
        use windows_sys::Win32::System::Threading::SetEvent;

        // SAFETY: the event is kennel's own.
        unsafe { SetEvent(self.stop.raw()) };
    }
}
