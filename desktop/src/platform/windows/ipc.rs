//! The doorbell. 3c makes it a named pipe that only this machine reaches;
//! until then nothing listens, so a second launch finds kennel running by
//! its lock and says so, and a claude tab's status line reports to nobody.
//! Nothing could bring a closed window back either, so the workspace asks
//! to quit instead of running on hidden (`Workspace::keeps_running`).

use std::io::{self, Read, Write};
use std::iter::{self, Empty};
use std::path::{Path, PathBuf};
use std::time::Duration;

// Neither is made until 3c: nothing listens, and `connect` finds nobody.
// Were one made anyway, it would hear nothing and fail every write.
#[allow(dead_code)]
#[derive(Debug)]
pub struct Stream(());

#[allow(dead_code)]
pub struct Listener {
    address: PathBuf,
}

impl Listener {
    pub fn incoming(&self) -> Empty<io::Result<Stream>> {
        iter::empty()
    }
}

impl Stream {
    pub fn set_read_timeout(&self, _: Option<Duration>) -> io::Result<()> {
        Ok(())
    }

    pub fn set_write_timeout(&self, _: Option<Duration>) -> io::Result<()> {
        Ok(())
    }
}

fn nobody() -> io::Error {
    io::Error::from(io::ErrorKind::NotConnected)
}

impl Read for Stream {
    fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
        Ok(0)
    }
}

impl Read for &Stream {
    fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
        Ok(0)
    }
}

impl Write for Stream {
    fn write(&mut self, _: &[u8]) -> io::Result<usize> {
        Err(nobody())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Write for &Stream {
    fn write(&mut self, _: &[u8]) -> io::Result<usize> {
        Err(nobody())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

// 3c: the pipe's name, from the state folder.
pub fn address(dir: &Path) -> PathBuf {
    dir.join("desktop.sock")
}

pub fn listen(_: &Path) -> Option<Listener> {
    None
}

pub fn connect(_: &Path) -> Option<Stream> {
    None
}

pub fn close(_: &Path) {}

// A path crosses as UTF-8. Windows paths are UTF-16 and can hold what UTF-8
// can't (a lone surrogate); such a path arrives unreadable and is refused.
pub fn path_bytes(path: &Path) -> &[u8] {
    path.as_os_str().as_encoded_bytes()
}

pub fn path_from_bytes(bytes: &[u8]) -> Option<PathBuf> {
    std::str::from_utf8(bytes).ok().map(PathBuf::from)
}
