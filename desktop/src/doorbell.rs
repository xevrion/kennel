use std::ffi::OsStr;
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

use async_channel::Receiver;
use kennel::provider::Provider;

use crate::usage::Report;

// Launching kennel again while it runs brings its window up, and
// `kennel-desktop open DIR` adds a tab to it. The flock on tabs.json decides
// which instance is first; this socket is only a doorbell the second one
// rings, so a socket left behind by a crash never blocks a start, it just
// goes unanswered.
//
// One line each way. The second instance sends `focus`, or
// `open<TAB>PROVIDER<TAB>NAME<TAB>DIR` with PROVIDER and NAME left empty for
// the defaults; the first answers `ok`, or `no` and why.
//
// A claude tab's status line command (see statusline.rs) also rings, with
// `usage<TAB>JSON`, to say what claude reported. It never waits for the
// answer.
const SOCKET: &str = "desktop.sock";
const FOCUS: &[u8] = b"focus";
const OPEN: &[u8] = b"open";
const USAGE: &[u8] = b"usage";
// A status line run is cancelled when the next update comes; telling kennel
// must not be what makes it slow.
const REPORT_WAIT: Duration = Duration::from_millis(500);
const ANSWER: &[u8] = b"ok\n";
const REFUSED: &[u8] = b"no ";
// A running kennel answers at once; one that does not is hung, and the second
// instance says kennel is already running instead.
const WAIT: Duration = Duration::from_secs(2);
// Room for the longest path Linux allows and a name.
const LONGEST: u64 = 8192;

// What the second instance asks for.
#[derive(Clone, Debug, PartialEq)]
pub enum Ring {
    Focus,
    Open(Open),
    // From a claude tab's status line, not from a second instance.
    Usage(Report),
}

// A new tab, from `kennel-desktop open`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Open {
    pub dir: PathBuf,
    // None runs what the settings page picked for new tabs.
    pub provider: Option<Provider>,
    pub name: Option<String>,
}

impl Open {
    // Why the running kennel would refuse it, said the same way on both
    // sides: the folder must be there, and the line must stay one line.
    pub fn check(&self) -> Result<(), String> {
        // Relative to which folder would be anyone's guess.
        if !self.dir.is_absolute() || !self.dir.is_dir() {
            return Err(format!("{} is not a folder", self.dir.display()));
        }
        if self
            .dir
            .as_os_str()
            .as_bytes()
            .iter()
            .any(|b| b.is_ascii_control())
        {
            return Err("the folder's path has a tab or newline in it".into());
        }
        if self
            .name
            .as_deref()
            .is_some_and(|n| n.chars().any(char::is_control))
        {
            return Err("the name has a tab or newline in it".into());
        }
        Ok(())
    }
}

// What the running kennel said.
#[derive(Debug, PartialEq, Eq)]
pub enum Answer {
    Done,
    Refused(String),
    // Nobody listens, or an older or hung kennel did not understand.
    Silent,
}

pub struct Doorbell {
    path: PathBuf,
    pub rings: Receiver<Ring>,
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
            // Checked here too: anything can write to the socket, and only
            // this side knows the answer in time to say it.
            let heard = parse(&read_line(&stream))
                .and_then(|r| r.ok_or_else(|| "kennel does not know that request".into()))
                .and_then(|r| match &r {
                    Ring::Open(open) => open.check().map(|_| r),
                    Ring::Focus | Ring::Usage(_) => Ok(r),
                });
            match heard {
                Ok(heard) => {
                    if ring.send_blocking(heard).is_err() {
                        break;
                    }
                    let _ = stream.write_all(ANSWER);
                }
                Err(why) => {
                    let _ = stream.write_all(&[REFUSED, why.as_bytes(), b"\n"].concat());
                }
            }
        }
    });
    Some(Doorbell { path, rings })
}

// Where the running kennel listens, for the tabs it starts.
pub fn socket(dir: &Path) -> PathBuf {
    dir.join(SOCKET)
}

// Tells the running kennel what a claude tab's status line said, at once or
// not at all: nobody listening, or a kennel too busy to read, is fine.
pub fn report(socket: &Path, report: &Report) {
    let Ok(mut stream) = UnixStream::connect(socket) else {
        return;
    };
    let _ = stream.set_write_timeout(Some(REPORT_WAIT));
    let _ = stream.write_all(&encode(&Ring::Usage(report.clone())));
}

// Asks the running kennel, if there is one, and says what it answered.
pub fn ring(dir: &Path, what: &Ring) -> Answer {
    let Ok(mut stream) = UnixStream::connect(dir.join(SOCKET)) else {
        return Answer::Silent;
    };
    let _ = stream.set_write_timeout(Some(WAIT));
    if stream.write_all(&encode(what)).is_err() {
        return Answer::Silent;
    }
    let line = read_line(&stream);
    if line == ANSWER {
        return Answer::Done;
    }
    match line.strip_prefix(REFUSED) {
        Some(why) => Answer::Refused(String::from_utf8_lossy(why).trim_end().to_string()),
        None => Answer::Silent,
    }
}

fn encode(what: &Ring) -> Vec<u8> {
    match what {
        Ring::Focus => [FOCUS, b"\n"].concat(),
        Ring::Open(open) => [
            OPEN,
            b"\t",
            open.provider.map_or("", |p| p.label()).as_bytes(),
            b"\t",
            open.name.as_deref().unwrap_or("").as_bytes(),
            b"\t",
            open.dir.as_os_str().as_bytes(),
            b"\n",
        ]
        .concat(),
        // serde_json escapes newlines inside strings, so this stays one line.
        Ring::Usage(report) => [
            USAGE,
            b"\t",
            &serde_json::to_vec(report).unwrap_or_default(),
            b"\n",
        ]
        .concat(),
    }
}

// Ok(None) for a line that is not a request at all (an empty read included),
// Err for an open request that does not make sense.
fn parse(line: &[u8]) -> Result<Option<Ring>, String> {
    let Some(line) = line.strip_suffix(b"\n") else {
        return Ok(None);
    };
    if line == FOCUS {
        return Ok(Some(Ring::Focus));
    }
    if let Some(json) = line
        .strip_prefix(USAGE)
        .and_then(|rest| rest.strip_prefix(b"\t"))
    {
        return serde_json::from_slice(json)
            .map(|report| Some(Ring::Usage(report)))
            .map_err(|_| "the usage report is not one kennel reads".into());
    }
    let mut fields = line.splitn(4, |&b| b == b'\t');
    if fields.next() != Some(OPEN) {
        return Ok(None);
    }
    let (Some(provider), Some(name), Some(dir)) = (fields.next(), fields.next(), fields.next())
    else {
        return Err("the open request is missing a field".into());
    };
    let provider = match provider {
        b"" => None,
        p => Some(
            Provider::ALL
                .into_iter()
                .find(|known| known.label().as_bytes() == p)
                .ok_or("kennel runs claude, codex or shell")?,
        ),
    };
    let name = std::str::from_utf8(name).map_err(|_| "the name is not text")?;
    let name = (!name.trim().is_empty()).then(|| name.trim().to_string());
    if dir.is_empty() {
        return Err("the open request names no folder".into());
    }
    Ok(Some(Ring::Open(Open {
        dir: PathBuf::from(OsStr::from_bytes(dir)),
        provider,
        name,
    })))
}

// One line, or nothing if the other side is silent for WAIT.
fn read_line(stream: &UnixStream) -> Vec<u8> {
    let _ = stream.set_read_timeout(Some(WAIT));
    let mut line = Vec::new();
    let _ = BufReader::new(stream.take(LONGEST)).read_until(b'\n', &mut line);
    line
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open(dir: &Path) -> Open {
        Open {
            dir: dir.to_path_buf(),
            provider: Some(Provider::Codex),
            name: Some("api fix".into()),
        }
    }

    #[test]
    fn ringing_reaches_the_running_instance() {
        let tmp = tempfile::tempdir().unwrap();
        assert_eq!(ring(tmp.path(), &Ring::Focus), Answer::Silent);
        let bell = listen(tmp.path()).unwrap();
        assert_eq!(ring(tmp.path(), &Ring::Focus), Answer::Done);
        assert_eq!(bell.rings.try_recv(), Ok(Ring::Focus));
        drop(bell);
        assert!(!tmp.path().join(SOCKET).exists());
    }

    #[test]
    fn a_dead_socket_neither_answers_nor_blocks_the_next_start() {
        let tmp = tempfile::tempdir().unwrap();
        // What a crash leaves: the file, with nobody listening.
        drop(UnixListener::bind(tmp.path().join(SOCKET)).unwrap());
        assert_eq!(ring(tmp.path(), &Ring::Focus), Answer::Silent);
        let bell = listen(tmp.path()).unwrap();
        assert_eq!(ring(tmp.path(), &Ring::Focus), Answer::Done);
        assert!(bell.rings.try_recv().is_ok());
    }

    #[test]
    fn anything_but_a_request_is_refused() {
        let tmp = tempfile::tempdir().unwrap();
        let bell = listen(tmp.path()).unwrap();
        let mut stream = UnixStream::connect(tmp.path().join(SOCKET)).unwrap();
        stream.write_all(b"hello\n").unwrap();
        assert!(read_line(&stream).starts_with(REFUSED));
        assert_eq!(ring(tmp.path(), &Ring::Focus), Answer::Done);
        assert_eq!(bell.rings.try_recv(), Ok(Ring::Focus));
        assert!(bell.rings.try_recv().is_err());
    }

    #[test]
    fn an_open_request_arrives_whole() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("my project");
        fs::create_dir(&dir).unwrap();
        let bell = listen(tmp.path()).unwrap();
        let asked = Ring::Open(open(&dir));
        assert_eq!(ring(tmp.path(), &asked), Answer::Done);
        assert_eq!(bell.rings.try_recv(), Ok(asked));
        let plain = Ring::Open(Open {
            dir: dir.clone(),
            provider: None,
            name: None,
        });
        assert_eq!(ring(tmp.path(), &plain), Answer::Done);
        assert_eq!(bell.rings.try_recv(), Ok(plain));
    }

    #[test]
    fn a_missing_folder_is_refused_with_a_reason() {
        let tmp = tempfile::tempdir().unwrap();
        let bell = listen(tmp.path()).unwrap();
        let gone = tmp.path().join("gone");
        let answer = ring(tmp.path(), &Ring::Open(open(&gone)));
        assert_eq!(
            answer,
            Answer::Refused(format!("{} is not a folder", gone.display()))
        );
        assert!(bell.rings.try_recv().is_err());
    }

    #[test]
    fn requests_are_read_strictly() {
        assert_eq!(parse(b""), Ok(None));
        assert_eq!(parse(b"focus"), Ok(None));
        assert_eq!(parse(b"focus\n"), Ok(Some(Ring::Focus)));
        assert!(parse(b"open\tclaude\n").is_err());
        assert!(parse(b"open\tvim\t\t/tmp\n").is_err());
        assert!(parse(b"open\t\t\t\n").is_err());
        let Ok(Some(Ring::Open(open))) = parse(b"open\tshell\t  \t/a\tb\n") else {
            panic!("not read");
        };
        assert_eq!(open.provider, Some(Provider::Shell));
        assert_eq!(open.name, None);
        assert_eq!(open.dir, PathBuf::from("/a\tb"));
    }

    #[test]
    fn a_usage_report_arrives_without_waiting_for_an_answer() {
        let tmp = tempfile::tempdir().unwrap();
        let sent = Report {
            tab: 3,
            config: Some("/home/me/.claude-work\nx".into()),
            context: Some(12.5),
            ..Report::default()
        };
        // Nobody listening: nothing happens, quickly.
        report(&socket(tmp.path()), &sent);
        let bell = listen(tmp.path()).unwrap();
        report(&socket(tmp.path()), &sent);
        let heard = bell.rings.recv_blocking().unwrap();
        assert_eq!(heard, Ring::Usage(sent));
        assert!(parse(b"usage\t{not json\n").is_err());
        assert_eq!(parse(b"usagex\n"), Ok(None));
    }

    #[test]
    fn a_path_or_name_that_would_break_the_line_is_refused() {
        let tmp = tempfile::tempdir().unwrap();
        let odd = tmp.path().join("a\nb");
        fs::create_dir(&odd).unwrap();
        assert!(open(&odd).check().is_err());
        let mut named = open(tmp.path());
        assert!(named.check().is_ok());
        named.name = Some("two\tparts".into());
        assert!(named.check().is_err());
    }
}
