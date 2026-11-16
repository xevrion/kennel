//! A spike, behind the `holder` cargo feature, of agents that outlive the
//! window: a small process per kennel, `kennel-desktop holder serve`, owns
//! the tabs' terminals, so quitting, a crash or an upgrade of the app leaves
//! the agents running, and the next kennel attaches again and gets the
//! bytes that came while it was gone. docs/design/survive.md says why and
//! what is still to do; nothing in the app uses it yet.
//!
//! The holder listens on the doorbell's transport (platform::ipc) at its own
//! address, in the `holder` folder of the state folder, which only you can
//! open. One request per connection, in frames: a kind byte, a length (four
//! bytes, big-endian) and that many bytes, JSON where the request has
//! fields. An attach then stays open both ways: output from the holder,
//! input and resizes from the client (see `Frame`).

pub mod cli;
pub mod client;
mod ring;
pub mod serve;

use std::fs::{self, DirBuilder, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::platform::ipc;

// `kennel-desktop holder ...`.
pub const ARG: &str = "holder";
// Bumped whenever a frame changes meaning. An app finds out which holder it
// talks to from `Listing::protocol` before it attaches (docs/design/survive.md,
// "Upgrades").
pub const PROTOCOL: u32 = 1;
// What a holder that has decided to leave answers, so a client starts the
// next one instead of handing a tab to one about to go (holder/client.rs).
pub const QUITTING: &str = "the holder is quitting";
// Output is sent in pieces this big at most, and nothing longer than LONGEST
// is read, so a broken peer can't make either side hold a huge frame.
pub const CHUNK: usize = 64 * 1024;
const LONGEST: usize = 1024 * 1024;

// What each frame is. The holder sends Done, Refused, Tabs, Attached,
// Output, Exited and Gone; a client sends the rest.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Spawn,
    List,
    Attach,
    Kill,
    Quit,
    Input,
    Resize,
    Detach,
    Done,
    Refused,
    Tabs,
    Attached,
    Output,
    Exited,
    // This client is no longer the one attached: another took the tab, or
    // it read too slowly and missed output, which it can attach again for.
    Gone,
}

const KINDS: [(Kind, u8); 15] = [
    (Kind::Spawn, b's'),
    (Kind::List, b'l'),
    (Kind::Attach, b'a'),
    (Kind::Kill, b'k'),
    (Kind::Quit, b'q'),
    (Kind::Input, b'i'),
    (Kind::Resize, b'r'),
    (Kind::Detach, b'd'),
    (Kind::Done, b'K'),
    (Kind::Refused, b'E'),
    (Kind::Tabs, b'T'),
    (Kind::Attached, b'H'),
    (Kind::Output, b'O'),
    (Kind::Exited, b'X'),
    (Kind::Gone, b'G'),
];

impl Kind {
    fn byte(self) -> u8 {
        KINDS
            .iter()
            .find(|(kind, _)| *kind == self)
            .map_or(0, |k| k.1)
    }

    fn from_byte(byte: u8) -> Option<Kind> {
        KINDS.iter().find(|(_, b)| *b == byte).map(|k| k.0)
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct Frame {
    pub kind: Kind,
    pub body: Vec<u8>,
}

impl Frame {
    pub fn new(kind: Kind, body: impl Into<Vec<u8>>) -> Frame {
        Frame {
            kind,
            body: body.into(),
        }
    }

    pub fn json(kind: Kind, what: &impl Serialize) -> Frame {
        Frame::new(kind, serde_json::to_vec(what).unwrap_or_default())
    }

    pub fn read_json<T: for<'de> Deserialize<'de>>(&self) -> Result<T, String> {
        serde_json::from_slice(&self.body).map_err(|e| format!("the holder sent {e}"))
    }

    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
}

pub fn write_frame(mut to: impl Write, frame: &Frame) -> io::Result<()> {
    let len = u32::try_from(frame.body.len()).map_err(|_| io::ErrorKind::InvalidInput)?;
    let mut bytes = Vec::with_capacity(5 + frame.body.len());
    bytes.push(frame.kind.byte());
    bytes.extend_from_slice(&len.to_be_bytes());
    bytes.extend_from_slice(&frame.body);
    to.write_all(&bytes)?;
    to.flush()
}

// None at a clean end of the stream, between frames.
pub fn read_frame(mut from: impl Read) -> io::Result<Option<Frame>> {
    let mut head = [0u8; 5];
    match from.read_exact(&mut head[..1]) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(e) => return Err(e),
    }
    from.read_exact(&mut head[1..])?;
    let kind = Kind::from_byte(head[0]).ok_or(io::ErrorKind::InvalidData)?;
    let len = u32::from_be_bytes([head[1], head[2], head[3], head[4]]) as usize;
    if len > LONGEST {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut body = vec![0; len];
    from.read_exact(&mut body)?;
    Ok(Some(Frame { kind, body }))
}

// A program to run in a held terminal, as a tab would start it
// (kennel::launch::Launch), and the terminal's size.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Spawn {
    pub id: String,
    pub program: String,
    pub args: Vec<String>,
    pub cwd: PathBuf,
    pub env: Vec<(String, String)>,
    pub size: Size,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Size {
    pub cols: u16,
    pub rows: u16,
}

impl Default for Size {
    fn default() -> Size {
        let grid = crate::terminal::GridSize::default();
        Size {
            cols: grid.cols,
            rows: grid.rows,
        }
    }
}

impl Size {
    pub fn grid(self) -> crate::terminal::GridSize {
        crate::terminal::GridSize {
            cols: self.cols,
            rows: self.rows,
            ..crate::terminal::GridSize::default()
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Attach {
    pub id: String,
    // Where the client's screen left off: the count of the tab's output
    // bytes it has seen. 0 for a client that has seen nothing, like an app
    // that just started.
    pub since: u64,
    // The client's terminal size, which the held one takes on.
    pub size: Option<Size>,
}

// The first frame of an attach, before the replay.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Attached {
    // The output the replay starts at. Later than `since` when the holder
    // no longer keeps what came between (`missed`).
    pub from: u64,
    pub missed: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Listing {
    pub protocol: u32,
    pub version: String,
    pub tabs: Vec<Held>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Held {
    pub id: String,
    pub pid: Option<u32>,
    // The exit code, once the program has ended.
    pub exited: Option<u32>,
    // How many bytes of output the program has written in all.
    pub written: u64,
    pub attached: bool,
}

// The holder's folder in the state folder: its lock and, on Linux and on a
// Mac whose state folder's path is short enough, its socket. Only you can
// open it, so only you can reach the socket inside.
pub fn folder(state_dir: &Path) -> io::Result<PathBuf> {
    let dir = state_dir.join("holder");
    let mut builder = DirBuilder::new();
    kennel::platform::private(&mut builder, &mut OpenOptions::new());
    match builder.recursive(true).create(&dir) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(e),
    }
    // A link is refused before anything follows it: closing one would
    // close whatever folder of yours it points at, such as ~/public_html.
    if !fs::symlink_metadata(&dir)?.is_dir() {
        return Err(io::ErrorKind::NotADirectory.into());
    }
    // One made by hand, or by an older spike, is closed now.
    kennel::platform::set_file_mode(&dir, 0o700)?;
    Ok(dir)
}

pub fn address(state_dir: &Path) -> PathBuf {
    ipc::address(&state_dir.join("holder"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_holder_folder_that_is_a_link_is_refused_and_its_target_left_alone() {
        let tmp = tempfile::tempdir().unwrap();
        let elsewhere = tmp.path().join("public_html");
        fs::create_dir(&elsewhere).unwrap();
        kennel::platform::set_file_mode(&elsewhere, 0o755).unwrap();
        let mode = |path: &Path| kennel::platform::file_mode(&fs::metadata(path).unwrap());
        let before = mode(&elsewhere);
        let state = tmp.path().join("state");
        fs::create_dir(&state).unwrap();
        kennel::platform::make_link(&elsewhere, &state.join("holder")).unwrap();
        assert!(folder(&state).is_err());
        assert_eq!(mode(&elsewhere), before);
    }

    #[test]
    fn a_frame_reads_back_as_it_was_written() {
        let mut wire = Vec::new();
        let sent = [
            Frame::new(Kind::Output, b"\x1b[31mred\x1b[0m".to_vec()),
            Frame::new(Kind::Detach, Vec::new()),
            Frame::json(Kind::Resize, &Size { cols: 80, rows: 24 }),
        ];
        for frame in &sent {
            write_frame(&mut wire, frame).unwrap();
        }
        let mut from = wire.as_slice();
        for frame in &sent {
            assert_eq!(read_frame(&mut from).unwrap().as_ref(), Some(frame));
        }
        assert_eq!(read_frame(&mut from).unwrap(), None);
    }

    #[test]
    fn a_broken_frame_is_an_error_not_a_wait() {
        let unknown = [b'?', 0, 0, 0, 0];
        assert!(read_frame(unknown.as_slice()).is_err());
        let huge = [b"O".as_slice(), &u32::MAX.to_be_bytes()].concat();
        assert!(read_frame(huge.as_slice()).is_err());
        let cut = [b'O', 0, 0, 0, 9, b'a'];
        assert!(read_frame(cut.as_slice()).is_err());
    }

    #[test]
    fn every_kind_has_its_own_byte() {
        let mut bytes: Vec<u8> = KINDS.iter().map(|k| k.1).collect();
        bytes.sort_unstable();
        bytes.dedup();
        assert_eq!(bytes.len(), KINDS.len());
        for (kind, byte) in KINDS {
            assert_eq!(Kind::from_byte(byte), Some(kind));
        }
    }
}
