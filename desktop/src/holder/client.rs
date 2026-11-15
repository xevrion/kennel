//! Talking to the holder: starting it, asking it for a tab, and attaching
//! to a tab with the same events a tab's own terminal gives (pty.rs), so
//! the terminal view could take either.

use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use async_channel::Receiver;

use super::{Attach, Attached, Frame, Kind, Listing, Size, Spawn, read_frame, write_frame};
use crate::platform::ipc::{self, Stream};
use crate::platform::process;
use crate::pty::PtyEvent;

// A holder answers at once; one that does not is hung.
const ANSWER_WAIT: Duration = Duration::from_secs(5);
// How long a holder just started gets to start listening.
const START_WAIT: Duration = Duration::from_secs(5);

fn connect(state_dir: &Path) -> Result<Stream, String> {
    ipc::connect(&super::address(state_dir)).ok_or_else(|| "no holder is running".into())
}

fn ask(state_dir: &Path, request: &Frame) -> Result<Frame, String> {
    let stream = connect(state_dir)?;
    let _ = stream.set_read_timeout(Some(ANSWER_WAIT));
    let _ = stream.set_write_timeout(Some(ANSWER_WAIT));
    write_frame(&stream, request).map_err(|e| format!("could not ask the holder: {e}"))?;
    match read_frame(&stream) {
        Ok(Some(frame)) if frame.kind == Kind::Refused => Err(frame.text()),
        Ok(Some(frame)) => Ok(frame),
        Ok(None) | Err(_) => Err("the holder did not answer".into()),
    }
}

pub fn running(state_dir: &Path) -> bool {
    ipc::connect(&super::address(state_dir)).is_some()
}

// Starts this kennel's holder unless one runs, apart from this process so
// it stays when this one ends, and waits until it listens. Waiting here is
// a loop with a short sleep, as a start is; nothing waits like this once
// the holder is up.
pub fn ensure(state_dir: &Path) -> Result<(), String> {
    if running(state_dir) {
        return Ok(());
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
    while !running(state_dir) {
        if started.elapsed() > START_WAIT {
            return Err("the holder did not start".into());
        }
        thread::sleep(Duration::from_millis(20));
    }
    Ok(())
}

pub fn spawn(state_dir: &Path, spawn: &Spawn) -> Result<(), String> {
    ask(state_dir, &Frame::json(Kind::Spawn, spawn)).map(drop)
}

pub fn list(state_dir: &Path) -> Result<Listing, String> {
    ask(state_dir, &Frame::new(Kind::List, Vec::new()))?.read_json()
}

pub fn kill(state_dir: &Path, id: &str) -> Result<(), String> {
    ask(state_dir, &Frame::new(Kind::Kill, id)).map(drop)
}

pub fn quit(state_dir: &Path) -> Result<(), String> {
    ask(state_dir, &Frame::new(Kind::Quit, Vec::new())).map(drop)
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
    let stream = connect(state_dir)?;
    let _ = stream.set_read_timeout(Some(ANSWER_WAIT));
    let _ = stream.set_write_timeout(Some(ANSWER_WAIT));
    let request = Attach {
        id: id.into(),
        since,
        size,
    };
    write_frame(&stream, &Frame::json(Kind::Attach, &request))
        .map_err(|e| format!("could not ask the holder: {e}"))?;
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
