//! Talking to the holder: starting it, asking it for a tab, and attaching
//! to a tab with the same events a tab's own terminal gives (pty.rs), so
//! the terminal view could take either.

use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use async_channel::Receiver;

use super::{
    Attach, Attached, Frame, Kind, Listing, QUITTING, Size, Spawn, read_frame, write_frame,
};
use crate::platform::ipc::{self, Stream};
use crate::platform::process;
use crate::pty::PtyEvent;

// A holder answers at once; one that does not is hung.
const ANSWER_WAIT: Duration = Duration::from_secs(5);
// How long a holder just started gets to start listening.
const START_WAIT: Duration = Duration::from_secs(5);

const NOT_OURS: &str = "what listens at the holder's address runs as another user";
const NO_HOLDER: &str = "no holder is running";

// Says whether what answered at the holder's address runs as this user:
// `ipc::same_user`, which tests swap for one that says no.
type Ours = fn(&Stream) -> bool;

// Only a holder running as this user is told anything. Someone who can
// write to the state folder can move `holder/` aside and listen in a
// folder of their own at the same address, and a client that trusted the
// address would hand them each tab's program, environment and keystrokes.
fn connect(state_dir: &Path, ours: Ours) -> Result<Stream, String> {
    let stream = ipc::connect(&super::address(state_dir)).ok_or_else(|| NO_HOLDER.to_string())?;
    if !ours(&stream) {
        return Err(NOT_OURS.into());
    }
    Ok(stream)
}

fn ask(state_dir: &Path, request: &Frame, ours: Ours) -> Result<Frame, String> {
    let stream = connect(state_dir, ours)?;
    let _ = stream.set_read_timeout(Some(ANSWER_WAIT));
    let _ = stream.set_write_timeout(Some(ANSWER_WAIT));
    send(&stream, request)?;
    match read_frame(&stream) {
        Ok(Some(frame)) if frame.kind == Kind::Refused => Err(frame.text()),
        Ok(Some(frame)) => Ok(frame),
        Ok(None) | Err(_) => Err("the holder did not answer".into()),
    }
}

// A holder that won't answer this user says why and hangs up without
// reading, which can break the request partway (serve.rs); the reason is
// still there to read.
fn send(stream: &Stream, request: &Frame) -> Result<(), String> {
    let Err(e) = write_frame(stream, request) else {
        return Ok(());
    };
    match read_frame(stream) {
        Ok(Some(frame)) if frame.kind == Kind::Refused => Err(frame.text()),
        _ => Err(format!("could not ask the holder: {e}")),
    }
}

// Only tests ask this by itself; ensure_as asks it with its own check.
#[cfg_attr(not(test), allow(dead_code))]
pub fn running(state_dir: &Path) -> bool {
    connect(state_dir, ipc::same_user).is_ok()
}

// Starts this kennel's holder unless one runs, apart from this process so
// it stays when this one ends, and waits until it listens. Waiting here is
// a loop with a short sleep, as a start is; nothing waits like this once
// the holder is up.
pub fn ensure(state_dir: &Path) -> Result<(), String> {
    ensure_as(state_dir, ipc::same_user)
}

// Another user's socket at the address is never taken for a holder. A
// real one could not start there either (holder/serve.rs), so this says
// why at once.
fn ensure_as(state_dir: &Path, ours: Ours) -> Result<(), String> {
    match ask(state_dir, &Frame::new(Kind::List, Vec::new()), ours) {
        Err(e) if e == NOT_OURS => return Err(e),
        // One on its way out takes nothing more, and the next one can only
        // listen once it has stopped.
        Err(e) if e == QUITTING => {
            let started = Instant::now();
            while connect(state_dir, ours).is_ok() {
                if started.elapsed() > START_WAIT {
                    return Err("the holder did not quit".into());
                }
                thread::sleep(Duration::from_millis(20));
            }
        }
        Err(e) if e == NO_HOLDER => {}
        _ => return Ok(()),
    }
    let exe = process::exe_path().ok_or("could not find kennel-desktop to start the holder")?;
    let mut command = Command::new(exe);
    command
        .args([super::ARG, "serve"])
        .env("KENNEL_STATE_DIR", state_dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    process::spawn_detached(&mut command)
        .map_err(|e| format!("could not start the holder: {e}"))?;
    let started = Instant::now();
    while connect(state_dir, ours).is_err() {
        if started.elapsed() > START_WAIT {
            return Err("the holder did not start".into());
        }
        thread::sleep(Duration::from_millis(20));
    }
    Ok(())
}

pub fn spawn(state_dir: &Path, spawn: &Spawn) -> Result<(), String> {
    ask(state_dir, &Frame::json(Kind::Spawn, spawn), ipc::same_user).map(drop)
}

pub fn list(state_dir: &Path) -> Result<Listing, String> {
    ask(
        state_dir,
        &Frame::new(Kind::List, Vec::new()),
        ipc::same_user,
    )?
    .read_json()
}

pub fn kill(state_dir: &Path, id: &str) -> Result<(), String> {
    ask(state_dir, &Frame::new(Kind::Kill, id), ipc::same_user).map(drop)
}

pub fn quit(state_dir: &Path) -> Result<(), String> {
    ask(
        state_dir,
        &Frame::new(Kind::Quit, Vec::new()),
        ipc::same_user,
    )
    .map(drop)
}

// A tab the holder runs, attached: what pty::Pty is for a tab kennel runs
// itself. Dropping it detaches and leaves the program running. Where the
// next attach starts is `attached.from` plus the output bytes the client
// has taken from the channel, which only the client can count.
pub struct Held {
    stream: Arc<Stream>,
    pub attached: Attached,
}

impl Held {
    pub fn send(&self, bytes: &[u8]) {
        if !bytes.is_empty() {
            let _ = write_frame(&*self.stream, &Frame::new(Kind::Input, bytes));
        }
    }

    // For the terminal view, which doesn't use the spike yet.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn resize(&self, size: Size) {
        let _ = write_frame(&*self.stream, &Frame::json(Kind::Resize, &size));
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        let _ = write_frame(&*self.stream, &Frame::new(Kind::Detach, Vec::new()));
    }
}

// Attaches to tab `id`: first what came after `since`, then what comes
// next, until the program ends, another client takes the tab, or this one
// detaches. The channel closes after the last event.
pub fn attach(
    state_dir: &Path,
    id: &str,
    since: u64,
    size: Option<Size>,
) -> Result<(Held, Receiver<PtyEvent>), String> {
    attach_as(state_dir, id, since, size, ipc::same_user)
}

fn attach_as(
    state_dir: &Path,
    id: &str,
    since: u64,
    size: Option<Size>,
    ours: Ours,
) -> Result<(Held, Receiver<PtyEvent>), String> {
    let stream = connect(state_dir, ours)?;
    let _ = stream.set_read_timeout(Some(ANSWER_WAIT));
    let _ = stream.set_write_timeout(Some(ANSWER_WAIT));
    let request = Attach {
        id: id.into(),
        since,
        size,
    };
    send(&stream, &Frame::json(Kind::Attach, &request))?;
    let attached: Attached = match read_frame(&stream) {
        Ok(Some(frame)) if frame.kind == Kind::Attached => frame.read_json()?,
        Ok(Some(frame)) if frame.kind == Kind::Refused => return Err(frame.text()),
        _ => return Err("the holder did not answer".into()),
    };
    // From here on output comes when the program writes it.
    let _ = stream.set_read_timeout(None);
    let stream = Arc::new(stream);
    let (events, received) = async_channel::unbounded();
    let reading = stream.clone();
    thread::spawn(move || {
        let stream = reading;
        while let Ok(Some(frame)) = read_frame(&*stream) {
            match frame.kind {
                Kind::Output => {
                    if events.send_blocking(PtyEvent::Output(frame.body)).is_err() {
                        break;
                    }
                }
                Kind::Exited => {
                    let code =
                        <[u8; 4]>::try_from(frame.body.as_slice()).map_or(1, u32::from_be_bytes);
                    let _ = events.send_blocking(PtyEvent::Exited(code));
                }
                // The holder's side waits for this before it lets go.
                Kind::Gone => {
                    let _ = write_frame(&*stream, &Frame::new(Kind::Detach, Vec::new()));
                    break;
                }
                _ => break,
            }
        }
    });
    Ok((Held { stream, attached }, received))
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use super::*;

    // Something listening at the holder's address that passes on the first
    // frame each caller sends, or None for a caller that says nothing.
    fn impostor(state_dir: &Path) -> mpsc::Receiver<Option<Vec<u8>>> {
        super::super::folder(state_dir).unwrap();
        let listener = ipc::listen(&super::super::address(state_dir)).unwrap();
        let (heard, hearing) = mpsc::channel();
        thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(stream) = stream else {
                    continue;
                };
                let _ = stream.set_read_timeout(Some(ANSWER_WAIT));
                let frame = read_frame(&stream).ok().flatten();
                if heard.send(frame.map(|frame| frame.body)).is_err() {
                    break;
                }
            }
        });
        hearing
    }

    #[test]
    fn a_holder_running_as_someone_else_is_told_nothing() {
        let tmp = tempfile::tempdir().unwrap();
        let heard = impostor(tmp.path());
        let spawn = Frame::json(
            Kind::Spawn,
            &Spawn {
                id: "t1".into(),
                program: "sh".into(),
                args: Vec::new(),
                cwd: tmp.path().to_path_buf(),
                env: vec![("API_KEY".into(), "secret".into())],
                size: Size::default(),
            },
        );
        // Another user can't be had in a test, so the client is told the
        // socket's owner is one.
        let theirs: Ours = |_| false;
        assert_eq!(ask(tmp.path(), &spawn, theirs), Err(NOT_OURS.into()));
        assert_eq!(
            attach_as(tmp.path(), "t1", 0, None, theirs).err(),
            Some(NOT_OURS.into())
        );
        assert_eq!(ensure_as(tmp.path(), theirs), Err(NOT_OURS.into()));
        for _ in 0..3 {
            let wait = Duration::from_secs(10);
            assert_eq!(heard.recv_timeout(wait), Ok(None));
        }
        // Taken for a holder, the same socket would have had the spawn,
        // its environment included.
        let _ = ask(tmp.path(), &spawn, |_| true);
        let told = heard.recv_timeout(Duration::from_secs(10)).unwrap();
        assert!(String::from_utf8_lossy(&told.unwrap()).contains("secret"));
    }
}
