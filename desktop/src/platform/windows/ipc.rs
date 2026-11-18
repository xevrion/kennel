//! The doorbell is a named pipe, `\\.\pipe\kennel-<user's SID>-<state
//! folder>` (see platform::pipe_name). Other machines can't reach it
//! (PIPE_REJECT_REMOTE_CLIENTS), and other users can't open it at all: its
//! ACL lets in only this user and SYSTEM (Security). Should Windows not say
//! who the user is, so that ACL can't be written, kennel runs without a
//! doorbell rather than make the pipe with the default ACL, which lets
//! anyone connect and read. The first kennel makes it with
//! FILE_FLAG_FIRST_PIPE_INSTANCE, so a pipe someone else made first is never
//! shared, and a caller checks the pipe it reached belongs to its own user
//! before saying anything. A pipe goes with the process that made it, so a
//! crash leaves nothing behind.
//!
//! Every read and write is overlapped and waited for with a deadline, which
//! gives a pipe the timeouts doorbell.rs counts on.

use std::collections::HashMap;
use std::io::{self, Read, Write};
use std::iter;
use std::mem;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::ptr;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::thread;
use std::time::Duration;

use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_ACCESS_DENIED, ERROR_BROKEN_PIPE, ERROR_IO_PENDING, ERROR_NO_DATA,
    ERROR_OPERATION_ABORTED, ERROR_PIPE_BUSY, ERROR_PIPE_CONNECTED, GENERIC_READ, GENERIC_WRITE,
    GetLastError, HANDLE, INVALID_HANDLE_VALUE, LocalFree, SetLastError,
};
use windows_sys::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, GetSecurityInfo,
    SDDL_REVISION_1, SE_KERNEL_OBJECT,
};
use windows_sys::Win32::Security::{
    EqualSid, GetTokenInformation, OWNER_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID,
    SECURITY_ATTRIBUTES, TOKEN_INFORMATION_CLASS, TOKEN_OWNER, TOKEN_QUERY, TOKEN_USER, TokenOwner,
    TokenUser,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAG_OVERLAPPED, OPEN_EXISTING,
    PIPE_ACCESS_DUPLEX, ReadFile, SECURITY_IDENTIFICATION, SECURITY_SQOS_PRESENT, WriteFile,
};
use windows_sys::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows_sys::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, GetNamedPipeClientProcessId,
    GetNamedPipeServerProcessId, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE,
    PIPE_UNLIMITED_INSTANCES, PIPE_WAIT, PeekNamedPipe, WaitNamedPipeW,
};
use windows_sys::Win32::System::Threading::{
    CreateEventW, GetCurrentProcess, INFINITE, OpenProcessToken, WaitForSingleObject,
};
use windows_sys::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow;
use windows_sys::core::BOOL;

use crate::platform::Caller;

// What each instance of the pipe buffers; the doorbell's lines are short.
const BUFFER: u32 = 4096;
// How long a caller waits for an instance when every one is taken: the
// listener makes the next as soon as it lets the last caller in.
const BUSY_WAIT_MS: u32 = 2000;
// No timeout, in a timeout's AtomicU64.
const FOREVER: u64 = u64::MAX;
// How long a new kennel waits for the one before it to let go of the pipe:
// about a second, in short steps (see listen).
const HANDOVER_TRIES: u32 = 20;
const HANDOVER_WAIT: Duration = Duration::from_millis(50);
// How often the listener tries again to make the next instance when
// Windows wouldn't, before it gives up the doorbell (see accept).
const REMAKE_TRIES: u32 = 5;
const REMAKE_WAIT: Duration = Duration::from_millis(100);

// A kernel handle, closed when dropped.
#[derive(Debug)]
struct Handle(HANDLE);

// SAFETY: a handle is a number the kernel looks up; any thread may use it.
unsafe impl Send for Handle {}
unsafe impl Sync for Handle {}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: the handle is this value's alone.
        unsafe { CloseHandle(self.0) };
    }
}

fn wide(path: &Path) -> Vec<u16> {
    path.as_os_str()
        .encode_wide()
        .chain(iter::once(0))
        .collect()
}

fn last_error() -> u32 {
    // SAFETY: reads this thread's last error.
    unsafe { GetLastError() }
}

fn os_error(code: u32) -> io::Error {
    io::Error::from_raw_os_error(code as i32)
}

// Starts an overlapped call on `pipe` and waits for it, for at most `wait`
// when there is one. A call still going then is cancelled, and waited for
// anyway, since it writes into its OVERLAPPED until it ends. The number of
// bytes it moved, or the error it ended with: TimedOut when cancelled.
fn overlapped(
    pipe: HANDLE,
    wait: Option<Duration>,
    start: impl FnOnce(*mut OVERLAPPED) -> BOOL,
) -> io::Result<u32> {
    // SAFETY: an unnamed manual-reset event, owned by `event`.
    let event = unsafe { CreateEventW(ptr::null(), 1, 0, ptr::null()) };
    if event.is_null() {
        return Err(io::Error::last_os_error());
    }
    let event = Handle(event);
    // SAFETY: OVERLAPPED is plain data, for which zero is the start state.
    let mut call: OVERLAPPED = unsafe { mem::zeroed() };
    call.hEvent = event.0;
    if start(&mut call) == 0 {
        let error = last_error();
        if error != ERROR_IO_PENDING {
            return Err(os_error(error));
        }
        let ms = wait.map_or(INFINITE, |wait| {
            u32::try_from(wait.as_millis()).map_or(INFINITE - 1, |ms| ms.min(INFINITE - 1))
        });
        // SAFETY: the event lives until the call is over, below.
        if unsafe { WaitForSingleObject(event.0, ms) } != 0 {
            // SAFETY: cancels only this call, which `call` names.
            unsafe { CancelIoEx(pipe, &call) };
        }
    }
    let mut moved = 0;
    // SAFETY: waits for the call to be over, whichever way it went.
    if unsafe { GetOverlappedResult(pipe, &call, &mut moved, 1) } == 0 {
        return match last_error() {
            ERROR_OPERATION_ABORTED => Err(io::ErrorKind::TimedOut.into()),
            error => Err(os_error(error)),
        };
    }
    Ok(moved)
}

// One caller's connection, from either end.
#[derive(Debug)]
pub struct Stream {
    pipe: Handle,
    // In milliseconds, FOREVER for none.
    read_wait: AtomicU64,
    write_wait: AtomicU64,
    // Set by shutdown: every read and write from then on ends at once.
    shut: AtomicBool,
}

fn store(wait: &AtomicU64, to: Option<Duration>) {
    let ms = to.map_or(FOREVER, |to| {
        u64::try_from(to.as_millis()).unwrap_or(FOREVER - 1)
    });
    wait.store(ms, Ordering::Relaxed);
}

fn load(wait: &AtomicU64) -> Option<Duration> {
    match wait.load(Ordering::Relaxed) {
        FOREVER => None,
        ms => Some(Duration::from_millis(ms)),
    }
}

impl Stream {
    fn new(pipe: Handle) -> Stream {
        Stream {
            pipe,
            read_wait: AtomicU64::new(FOREVER),
            write_wait: AtomicU64::new(FOREVER),
            shut: AtomicBool::new(false),
        }
    }

    pub fn set_read_timeout(&self, wait: Option<Duration>) -> io::Result<()> {
        store(&self.read_wait, wait);
        Ok(())
    }

    pub fn set_write_timeout(&self, wait: Option<Duration>) -> io::Result<()> {
        store(&self.write_wait, wait);
        Ok(())
    }

    // As a socket's shutdown wakes a thread blocked reading it: cancels the
    // reads and writes going on, which then end in an error, and ends every
    // one after at once. CancelIoEx alone reaches only the calls already
    // going, so a thread between two reads would block on the next one for
    // good. A pipe can't be closed one way only, so `Write` alone leaves it
    // as it is. The pipe itself closes when the last owner drops it
    // (doorbell.rs, send_events).
    pub fn shutdown(&self, how: std::net::Shutdown) -> io::Result<()> {
        if how == std::net::Shutdown::Write {
            return Ok(());
        }
        self.shut.store(true, Ordering::SeqCst);
        // SAFETY: cancels only calls on this stream's own handle, and each
        // of them waits its call out (see overlapped).
        unsafe { CancelIoEx(self.pipe.0, ptr::null()) };
        Ok(())
    }

    // Starts a read or write, and cancels it when a shutdown came while it
    // started: the shutdown's CancelIoEx may have run before the call was
    // going (Listener::accept does the same for a close). Once `shut` is
    // set, a call either sees it here or was going when CancelIoEx ran.
    fn start(&self, call: *mut OVERLAPPED, begin: impl FnOnce() -> BOOL) -> BOOL {
        let started = begin();
        if started == 0 {
            let error = last_error();
            if error == ERROR_IO_PENDING && self.shut.load(Ordering::SeqCst) {
                // SAFETY: cancels only this call, which `call` names.
                unsafe { CancelIoEx(self.pipe.0, call) };
            }
            // What overlapped reads next, whatever ran in between.
            // SAFETY: sets this thread's last error.
            unsafe { SetLastError(error) };
        }
        started
    }

    fn read_into(&self, buf: &mut [u8]) -> io::Result<usize> {
        if self.shut.load(Ordering::SeqCst) {
            return Ok(0);
        }
        let pipe = self.pipe.0;
        let len = u32::try_from(buf.len()).unwrap_or(u32::MAX);
        let read = overlapped(pipe, load(&self.read_wait), |call| {
            self.start(call, || {
                // SAFETY: `buf` outlives the call, which overlapped waits out.
                unsafe { ReadFile(pipe, buf.as_mut_ptr(), len, ptr::null_mut(), call) }
            })
        });
        match read {
            Ok(read) => Ok(read as usize),
            // The other end closed: the end of what it sent.
            Err(e) if e.raw_os_error() == Some(ERROR_BROKEN_PIPE as i32) => Ok(0),
            // Shut from this end, as a socket's read then ends.
            Err(_) if self.shut.load(Ordering::SeqCst) => Ok(0),
            Err(e) => Err(e),
        }
    }

    fn write_from(&self, buf: &[u8]) -> io::Result<usize> {
        if self.shut.load(Ordering::SeqCst) {
            return Err(io::ErrorKind::BrokenPipe.into());
        }
        let pipe = self.pipe.0;
        let len = u32::try_from(buf.len()).unwrap_or(u32::MAX);
        let written = overlapped(pipe, load(&self.write_wait), |call| {
            self.start(call, || {
                // SAFETY: as in read_into.
                unsafe { WriteFile(pipe, buf.as_ptr(), len, ptr::null_mut(), call) }
            })
        });
        match written {
            Ok(written) => Ok(written as usize),
            Err(e)
                if [ERROR_BROKEN_PIPE, ERROR_NO_DATA]
                    .map(|c| Some(c as i32))
                    .contains(&e.raw_os_error()) =>
            {
                Err(io::ErrorKind::BrokenPipe.into())
            }
            Err(e) => Err(e),
        }
    }
}

impl Read for Stream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.read_into(buf)
    }
}

impl Read for &Stream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.read_into(buf)
    }
}

impl Write for Stream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.write_from(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Write for &Stream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.write_from(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

// What a listener and `close` share: whether it is closed, and the instance
// it waits on, so `close` can cancel that wait. Held while cancelling, so
// the instance can't be closed under it.
struct Waiting {
    closed: bool,
    pipe: Option<Handle>,
}

type Shared = Arc<Mutex<Waiting>>;

fn lock(shared: &Shared) -> MutexGuard<'_, Waiting> {
    shared
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

// The listeners of this process, by address, for `close`.
static LISTENING: Mutex<Vec<(PathBuf, Shared)>> = Mutex::new(Vec::new());

pub struct Listener {
    name: Vec<u16>,
    // Every instance is made with it, so it lives as long as this.
    security: Security,
    shared: Shared,
}

impl Drop for Listener {
    fn drop(&mut self) {
        let mut waiting = lock(&self.shared);
        waiting.closed = true;
        waiting.pipe = None;
    }
}

impl Listener {
    pub fn incoming(&self) -> Incoming<'_> {
        Incoming { listener: self }
    }

    // Waits for the next caller on the instance there is, then makes the
    // next instance before handing this one over, so a caller never finds
    // none. None once closed, or when the pipe fails or Windows won't make
    // another.
    fn accept(&self) -> Option<io::Result<Stream>> {
        loop {
            let pipe = {
                let waiting = lock(&self.shared);
                if waiting.closed {
                    return None;
                }
                waiting.pipe.as_ref().map(|pipe| pipe.0)
            };
            let Some(pipe) = pipe else {
                self.remake()?;
                continue;
            };
            let connected = overlapped(pipe, None, |call| {
                // SAFETY: the instance stays open until `closed` is set and
                // this loop sees it.
                let started = unsafe { ConnectNamedPipe(pipe, call) };
                if started == 0 {
                    let error = last_error();
                    // A close that came before the wait started cancels it
                    // here; one after cancels it itself.
                    if error == ERROR_IO_PENDING && lock(&self.shared).closed {
                        // SAFETY: as above.
                        unsafe { CancelIoEx(pipe, call) };
                    }
                    // What overlapped reads next, whatever ran in between.
                    // SAFETY: sets this thread's last error.
                    unsafe { SetLastError(error) };
                }
                started
            });
            if lock(&self.shared).closed {
                return None;
            }
            match connected {
                Ok(_) => {}
                Err(e) if e.raw_os_error() == Some(ERROR_PIPE_CONNECTED as i32) => {}
                // A caller that came and went before it was let in.
                Err(e)
                    if [ERROR_NO_DATA, ERROR_BROKEN_PIPE]
                        .map(|code| Some(code as i32))
                        .contains(&e.raw_os_error()) =>
                {
                    // SAFETY: as above.
                    unsafe { DisconnectNamedPipe(pipe) };
                    continue;
                }
                // Anything else would fail the same way again at once, so
                // kennel goes on without a doorbell instead of spinning.
                Err(_) => return None,
            }
            // When Windows won't make the next one now, the next accept
            // tries again (remake) before giving up.
            let next = self.create().ok();
            let mut waiting = lock(&self.shared);
            let caller = mem::replace(&mut waiting.pipe, next)?;
            return Some(Ok(Stream::new(caller)));
        }
    }

    fn create(&self) -> io::Result<Handle> {
        create(&self.name, false, &self.security)
    }

    // Makes the instance to wait on when there was none, trying a few times
    // before the doorbell goes for the rest of the session. None when it
    // still can't, or the listener closed meanwhile.
    fn remake(&self) -> Option<()> {
        for _ in 0..REMAKE_TRIES {
            if let Ok(pipe) = self.create() {
                let mut waiting = lock(&self.shared);
                if waiting.closed {
                    return None;
                }
                waiting.pipe = Some(pipe);
                return Some(());
            }
            thread::sleep(REMAKE_WAIT);
            if lock(&self.shared).closed {
                return None;
            }
        }
        None
    }
}

pub struct Incoming<'a> {
    listener: &'a Listener,
}

impl Iterator for Incoming<'_> {
    type Item = io::Result<Stream>;

    fn next(&mut self) -> Option<io::Result<Stream>> {
        self.listener.accept()
    }
}

fn create(name: &[u16], first: bool, security: &Security) -> io::Result<Handle> {
    let mut open = PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED;
    if first {
        open |= FILE_FLAG_FIRST_PIPE_INSTANCE;
    }
    let mode = PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS;
    let attributes = SECURITY_ATTRIBUTES {
        nLength: mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: security.0,
        bInheritHandle: 0,
    };
    // SAFETY: `name` ends in a NUL, and the descriptor lives as long as the
    // listener.
    let pipe = unsafe {
        CreateNamedPipeW(
            name.as_ptr(),
            open,
            mode,
            PIPE_UNLIMITED_INSTANCES,
            BUFFER,
            BUFFER,
            0,
            &attributes,
        )
    };
    if pipe == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    Ok(Handle(pipe))
}

// Who may open the pipe: this user and SYSTEM, and nobody else, not even to
// read. The default ACL lets everyone read, so another user could connect
// and keep the doorbell's places waiting on lines that never come.
struct Security(PSECURITY_DESCRIPTOR);

// SAFETY: the descriptor is memory only this value frees, and Windows only
// reads it.
unsafe impl Send for Security {}
unsafe impl Sync for Security {}

impl Drop for Security {
    fn drop(&mut self) {
        // SAFETY: allocated by ConvertStringSecurityDescriptorToSecurityDescriptorW.
        unsafe { LocalFree(self.0) };
    }
}

impl Security {
    // None when Windows won't say who this is, and kennel doesn't listen.
    fn for_user() -> Option<Security> {
        let user = Sid::of_token(TokenUser)?.text()?;
        // A protected DACL (P: nothing inherited) granting all access (GA)
        // to the user and to SYSTEM (SY).
        let sddl: Vec<u16> = format!("D:P(A;;GA;;;{user})(A;;GA;;;SY)")
            .encode_utf16()
            .chain(iter::once(0))
            .collect();
        let mut descriptor = ptr::null_mut();
        // SAFETY: `sddl` ends in a NUL; Windows allocates the descriptor,
        // which the returned value frees.
        let made = unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                sddl.as_ptr(),
                SDDL_REVISION_1,
                &mut descriptor,
                ptr::null_mut(),
            )
        };
        (made != 0).then_some(Security(descriptor))
    }
}

// A SID out of this process's token, kept in the buffer the token wrote it
// to.
struct Sid {
    buffer: Vec<u64>,
    class: TOKEN_INFORMATION_CLASS,
}

impl Sid {
    // TokenUser: who runs kennel. TokenOwner: who owns what it makes, which
    // is the administrators group in an elevated kennel.
    fn of_token(class: TOKEN_INFORMATION_CLASS) -> Option<Sid> {
        let mut token = ptr::null_mut();
        // SAFETY: opens this process's own token to read it.
        if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 {
            return None;
        }
        let token = Handle(token);
        let mut size = 0;
        // SAFETY: the first call only asks how big the answer is.
        unsafe { GetTokenInformation(token.0, class, ptr::null_mut(), 0, &mut size) };
        let mut buffer = vec![0u64; (size as usize).div_ceil(8).max(1)];
        // SAFETY: the buffer holds `size` bytes, aligned for the struct.
        let read = unsafe {
            GetTokenInformation(token.0, class, buffer.as_mut_ptr().cast(), size, &mut size)
        };
        (read != 0).then_some(Sid { buffer, class })
    }

    fn as_ptr(&self) -> PSID {
        // SAFETY: the token wrote a TOKEN_USER or TOKEN_OWNER at the start
        // of the buffer, whose SID points further into it.
        unsafe {
            if self.class == TokenUser {
                (*self.buffer.as_ptr().cast::<TOKEN_USER>()).User.Sid
            } else {
                (*self.buffer.as_ptr().cast::<TOKEN_OWNER>()).Owner
            }
        }
    }

    fn text(&self) -> Option<String> {
        let mut text = ptr::null_mut();
        // SAFETY: Windows allocates the text, freed below.
        if unsafe { ConvertSidToStringSidW(self.as_ptr(), &mut text) } == 0 {
            return None;
        }
        // SAFETY: the text ends in a NUL.
        let len = (0..).take_while(|&i| unsafe { *text.add(i) } != 0).count();
        // SAFETY: `len` characters were read just now.
        let found = String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(text, len) });
        // SAFETY: allocated by ConvertSidToStringSidW.
        unsafe { LocalFree(text.cast()) };
        Some(found)
    }
}

// The user's SID as text, or their name if Windows won't say.
fn user() -> &'static str {
    static USER: OnceLock<String> = OnceLock::new();
    USER.get_or_init(|| {
        Sid::of_token(TokenUser)
            .and_then(|sid| sid.text())
            .or_else(|| std::env::var("USERNAME").ok())
            .unwrap_or_else(|| "user".into())
    })
}

// Whether the pipe a caller reached was made by its own user, and not by
// someone who took the name first.
fn ours(pipe: HANDLE) -> bool {
    let mut owner: PSID = ptr::null_mut();
    let mut descriptor: PSECURITY_DESCRIPTOR = ptr::null_mut();
    // SAFETY: the owner points into the descriptor, freed below.
    let read = unsafe {
        GetSecurityInfo(
            pipe,
            SE_KERNEL_OBJECT,
            OWNER_SECURITY_INFORMATION,
            &mut owner,
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null_mut(),
            &mut descriptor,
        )
    };
    if read != 0 {
        return false;
    }
    let mine = [TokenUser, TokenOwner]
        .into_iter()
        .filter_map(Sid::of_token)
        // SAFETY: both SIDs live for the call.
        .any(|sid| unsafe { EqualSid(owner, sid.as_ptr()) } != 0);
    // SAFETY: allocated by GetSecurityInfo.
    unsafe { LocalFree(descriptor) };
    mine
}

pub fn address(dir: &Path) -> PathBuf {
    crate::platform::pipe_name(user(), dir)
}

// A pipe left by a crash went with its process, so there is nothing to
// clear. Only the kennel holding the lock listens, and main.rs lets go of
// the lock as it quits, before Windows has closed the pipe it served
// (`kennel-desktop quit && kennel-desktop` can land there), so a pipe that
// is there is almost always that kennel's, about to go: this waits for it
// for a moment. One still there after that belongs to someone else, and
// kennel runs without a doorbell.
pub fn listen(address: &Path) -> Option<Listener> {
    let name = wide(address);
    // Without the user-only ACL anyone could connect (same_user says why
    // that matters), so then there is no doorbell at all.
    let security = Security::for_user()?;
    let mut tries = 0;
    let pipe = loop {
        match create(&name, true, &security) {
            Ok(pipe) => break pipe,
            Err(e)
                if tries < HANDOVER_TRIES
                    && [ERROR_ACCESS_DENIED, ERROR_PIPE_BUSY]
                        .map(|code| Some(code as i32))
                        .contains(&e.raw_os_error()) =>
            {
                tries += 1;
                thread::sleep(HANDOVER_WAIT);
            }
            Err(_) => return None,
        }
    };
    let shared = Shared::new(Mutex::new(Waiting {
        closed: false,
        pipe: Some(pipe),
    }));
    let mut listening = LISTENING.lock().unwrap_or_else(|p| p.into_inner());
    listening.push((address.to_path_buf(), shared.clone()));
    Some(Listener {
        name,
        security,
        shared,
    })
}

// Stops the listener at `address` in this process, whichever thread waits
// on it, so the name is free for the next kennel as this one quits.
pub fn close(address: &Path) {
    let mut listening = LISTENING.lock().unwrap_or_else(|p| p.into_inner());
    listening.retain(|(at, shared)| {
        if at != address {
            return true;
        }
        let mut waiting = lock(shared);
        waiting.closed = true;
        if let Some(pipe) = &waiting.pipe {
            // SAFETY: the instance is open while the lock is held.
            unsafe { CancelIoEx(pipe.0, ptr::null()) };
        }
        false
    });
}

// The caller's SID isn't looked up, because the pipe already lets in only
// this user. listen makes every instance with the ACL from Security, a
// protected DACL granting access to this user's SID and SYSTEM and to
// nobody else, not even to read, and doesn't listen at all when it can't
// make one. Windows checks that ACL when a caller opens the pipe, so any
// caller kennel hears opened it as this user or as SYSTEM, which can
// already read and change everything this user has. The default ACL
// would not do: under it anyone can open the pipe to read, and while such
// a caller can't send a request, it takes one of the doorbell's places
// for WAIT each time it connects, enough to keep this user's own rings
// answered "busy". On the app's side, `connect` has already turned away a
// pipe another user made.
pub fn same_user(_: &Stream) -> bool {
    true
}

// The process that opened this end of the pipe, its parents from a Toolhelp
// snapshot, and the tab job holding it (process::tab_holding), which is
// what says it is a tab's: Windows keeps a parent's id after the parent
// exits, so the parents end where one was made after its child. kennel
// doesn't read another process's environment here.
pub fn caller(stream: &Stream) -> Option<Caller> {
    let mut pid = 0;
    // SAFETY: reads which process is at the other end of this pipe.
    let asked = unsafe { GetNamedPipeClientProcessId(stream.pipe.0, &mut pid) };
    if asked == 0 || pid == 0 {
        return None;
    }
    let parents: HashMap<u32, u32> = super::memory::snapshot()
        .into_iter()
        .map(|row| (row.pid, row.ppid))
        .collect();
    if !parents.contains_key(&pid) {
        return Some(Caller {
            pid,
            ..Caller::default()
        });
    }
    let parent = |child: u32| {
        let up = *parents.get(&child)?;
        let made = super::memory::created;
        (made(up)? <= made(child)?).then_some(up)
    };
    let tab_root = super::process::tab_holding(pid);
    Some(Caller {
        pid,
        seen: true,
        ancestors: crate::platform::ancestors(pid, parent),
        env: Vec::new(),
        held: tab_root.is_some(),
        tab_root,
    })
}

pub fn connect(address: &Path) -> Option<Stream> {
    let name = wide(address);
    for _ in 0..2 {
        // SAFETY: `name` ends in a NUL. SECURITY_IDENTIFICATION lets the
        // other end learn who called and nothing more: it can't act as us.
        let pipe = unsafe {
            CreateFileW(
                name.as_ptr(),
                GENERIC_READ | GENERIC_WRITE,
                0,
                ptr::null(),
                OPEN_EXISTING,
                FILE_FLAG_OVERLAPPED | SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION,
                ptr::null_mut(),
            )
        };
        if pipe != INVALID_HANDLE_VALUE {
            let pipe = Handle(pipe);
            if !ours(pipe.0) {
                return None;
            }
            let_forward(pipe.0);
            return Some(Stream::new(pipe));
        }
        if last_error() != ERROR_PIPE_BUSY {
            return None;
        }
        // SAFETY: as above.
        unsafe { WaitNamedPipeW(name.as_ptr(), BUSY_WAIT_MS) };
    }
    None
}

// A pipe can't be closed one way, so a caller is either connected or gone;
// peeking at nothing fails with ERROR_BROKEN_PIPE once it has gone, and
// neither reads nor waits.
pub fn still_there(stream: &Stream) -> bool {
    if stream.shut.load(Ordering::SeqCst) {
        return false;
    }
    // SAFETY: a zero-byte peek on this stream's own handle, with no buffers.
    let peeked = unsafe {
        PeekNamedPipe(
            stream.pipe.0,
            ptr::null_mut(),
            0,
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null_mut(),
        )
    };
    peeked != 0
}

// A pipe is in no folder; its ACL and FILE_FLAG_FIRST_PIPE_INSTANCE keep
// it to this user (see the top of this file).
#[cfg_attr(not(feature = "holder"), allow(dead_code))]
pub fn private_place(_: &Path) -> bool {
    true
}

// Windows lets only the program you are using bring a window to the front,
// and a second launch is that program, so it hands the right to the running
// kennel before asking it to show its window. A status line run has no such
// right to give, and asking changes nothing.
fn let_forward(pipe: HANDLE) {
    let mut kennel = 0;
    // SAFETY: reads which process made the pipe.
    if unsafe { GetNamedPipeServerProcessId(pipe, &mut kennel) } != 0 {
        // SAFETY: only grants a right; it fails harmlessly without one.
        unsafe { AllowSetForegroundWindow(kennel) };
    }
}

// A path crosses as UTF-8. Windows paths are UTF-16 and can hold what UTF-8
// can't (a lone surrogate); such a path arrives unreadable and is refused.
pub fn path_bytes(path: &Path) -> &[u8] {
    path.as_os_str().as_encoded_bytes()
}

pub fn path_from_bytes(bytes: &[u8]) -> Option<PathBuf> {
    std::str::from_utf8(bytes).ok().map(PathBuf::from)
}
