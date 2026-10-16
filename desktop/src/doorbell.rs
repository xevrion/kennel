use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

use async_channel::Receiver;

// Launching kennel again while it runs focuses the open window. The flock on
// tabs.json decides which instance is first; this socket is only a doorbell
// the second one rings, so a socket left behind by a crash never blocks a
// start, it just goes unanswered.
const SOCKET: &str = "desktop.sock";
const RING: &[u8] = b"focus\n";
const ANSWER: &[u8] = b"ok\n";
// A running kennel answers at once; one that does not is hung, and the second
// instance says kennel is already running instead.
const WAIT: Duration = Duration::from_secs(2);

pub struct Doorbell {
    path: PathBuf,
    pub rings: Receiver<()>,
}

impl Drop for Doorbell {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

// Only the instance holding the lock listens, so any socket already there is
// a dead one. None when it cannot listen: the app still runs, and a second
// launch falls back to the "already running" window.
pub fn listen(dir: &Path) -> Option<Doorbell> {
    let path = dir.join(SOCKET);
    let _ = fs::remove_file(&path);
    let listener = UnixListener::bind(&path).ok()?;
    let (ring, rings) = async_channel::unbounded();
    thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else {
                continue;
            };
            if read_line(&stream) != RING {
                continue;
            }
            if ring.send_blocking(()).is_err() {
                break;
            }
            let _ = stream.write_all(ANSWER);
        }
    });
    Some(Doorbell { path, rings })
}

// Whether a running kennel heard the ring and is bringing its window up.
pub fn ring(dir: &Path) -> bool {
    let Ok(mut stream) = UnixStream::connect(dir.join(SOCKET)) else {
        return false;
    };
    let _ = stream.set_write_timeout(Some(WAIT));
    stream.write_all(RING).is_ok() && read_line(&stream) == ANSWER
}

// One short line, or nothing if the other side is silent for WAIT.
fn read_line(stream: &UnixStream) -> Vec<u8> {
    let _ = stream.set_read_timeout(Some(WAIT));
    let mut line = Vec::new();
    let _ = BufReader::new(stream.take(64)).read_until(b'\n', &mut line);
    line
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ringing_reaches_the_running_instance() {
        let tmp = tempfile::tempdir().unwrap();
        assert!(!ring(tmp.path()));
        let bell = listen(tmp.path()).unwrap();
        assert!(ring(tmp.path()));
        assert!(bell.rings.try_recv().is_ok());
        drop(bell);
        assert!(!tmp.path().join(SOCKET).exists());
    }

    #[test]
    fn a_dead_socket_neither_answers_nor_blocks_the_next_start() {
        let tmp = tempfile::tempdir().unwrap();
        // What a crash leaves: the file, with nobody listening.
        drop(UnixListener::bind(tmp.path().join(SOCKET)).unwrap());
        assert!(!ring(tmp.path()));
        let bell = listen(tmp.path()).unwrap();
        assert!(ring(tmp.path()));
        assert!(bell.rings.try_recv().is_ok());
    }

    #[test]
    fn anything_but_a_ring_is_ignored() {
        let tmp = tempfile::tempdir().unwrap();
        let bell = listen(tmp.path()).unwrap();
        let mut stream = UnixStream::connect(tmp.path().join(SOCKET)).unwrap();
        stream.write_all(b"hello\n").unwrap();
        assert!(read_line(&stream).is_empty());
        assert!(ring(tmp.path()));
        assert_eq!(bell.rings.try_recv(), Ok(()));
        assert!(bell.rings.try_recv().is_err());
    }
}
