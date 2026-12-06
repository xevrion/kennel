//! The holder itself: it starts tabs' programs in terminals it owns, keeps
//! the last of each one's output, and hands a tab to whichever client
//! attaches to it. Everything here waits on a socket, a terminal or a
//! channel; nothing runs on a timer, so a holder whose agents are quiet
//! uses no CPU.

use std::collections::HashMap;
use std::io;
use std::net::Shutdown;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, SyncSender, TrySendError};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::Duration;

use async_channel::Receiver;
use kennel::launch::Launch;
use kennel::state::{self, Lock};

use super::ring::Ring;
use super::{
    Attach, Attached, CHUNK, Frame, Held, Kind, Listing, PROTOCOL, QUITTING, Size, Spawn,
    read_frame, write_frame,
};
use crate::platform::ipc::{self, Stream};
use crate::pty::{Pty, PtyEvent};

// How much of each tab's output is kept for a client that comes back: a
// few full redraws of a big terminal, and far less than the app's own
// scrollback costs.
const RING: usize = 2 * 1024 * 1024;
// Frames waiting for a client. One that falls this far behind is let go and
// attaches again from where it got to, so a stuck client never holds an
// agent up or grows the holder's memory.
const QUEUE: usize = 256;
// A request arrives at once; a caller that says nothing is let go.
const REQUEST_WAIT: Duration = Duration::from_secs(2);
// A client that stops reading is let go after this, so its writer ends.
const WRITE_WAIT: Duration = Duration::from_secs(10);
const NOT_YOURS: &str = "this holder answers only the user it runs as";

struct Tab {
    // None once the program has ended.
    pty: Option<Pty>,
    pid: Option<u32>,
    ring: Ring,
    exited: Option<u32>,
    // Whether a client has heard that it ended. A tab that ended while
    // nobody was attached keeps the holder until one has.
    seen: bool,
    client: Option<Client>,
    // Tells this tab from an earlier one with the same id, whose output may
    // still be on its way.
    born: u64,
}

struct Client {
    serial: u64,
    out: SyncSender<Frame>,
}

struct Shared {
    tabs: Mutex<HashMap<String, Tab>>,
    serial: AtomicU64,
    done: Mutex<Option<mpsc::Sender<()>>>,
    // Set, only while `tabs` is locked, once the holder has decided to
    // leave. From then on no tab is added or attached, so nothing is
    // started that the leaving would end.
    leaving: AtomicBool,
}

impl Shared {
    fn tabs(&self) -> MutexGuard<'_, HashMap<String, Tab>> {
        self.tabs.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn next(&self) -> u64 {
        self.serial.fetch_add(1, Ordering::Relaxed)
    }

    // The holder leaves once nothing runs, nobody is attached and every
    // ending has been heard. A fresh holder waits for its first tab.
    fn leave_if_idle(&self, tabs: &HashMap<String, Tab>) {
        let idle = tabs
            .values()
            .all(|tab| tab.exited.is_some() && tab.seen && tab.client.is_none());
        if idle {
            self.leave(tabs);
        }
    }

    fn leaving(&self) -> bool {
        self.leaving.load(Ordering::Acquire)
    }

    // Takes the locked tabs so the decision lands between two requests,
    // never inside one (see start).
    fn leave(&self, _tabs: &HashMap<String, Tab>) {
        self.leaving.store(true, Ordering::Release);
        let done = self.done.lock().unwrap_or_else(|p| p.into_inner()).take();
        if let Some(done) = done {
            let _ = done.send(());
        }
    }
}

pub struct Server {
    shared: Arc<Shared>,
    done: mpsc::Receiver<()>,
    address: PathBuf,
    closing: Arc<AtomicBool>,
    _lock: Lock,
}

impl Server {
    // Until a client asks the holder to quit, or it has nothing left to
    // hold.
    pub fn wait(&self) {
        let _ = self.done.recv();
    }

    fn stop(&self) {
        if self.closing.swap(true, Ordering::AcqRel) {
            return;
        }
        // Dropping a running tab's terminal ends its program.
        let tabs: Vec<Tab> = {
            let mut tabs = self.shared.tabs();
            self.shared.leaving.store(true, Ordering::Release);
            tabs.drain().map(|(_, tab)| tab).collect()
        };
        drop(tabs);
        // Wakes the listening thread so it sees `closing`, then clears the
        // address for the next holder.
        drop(ipc::connect(&self.address));
        ipc::close(&self.address);
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop();
    }
}

// The holder for `state_dir`, listening. None when another one already
// holds it, which a client that started a holder at the same moment as
// another finds out this way.
pub fn serve(state_dir: &Path) -> io::Result<Option<Server>> {
    serve_for(state_dir, super::address(state_dir), ipc::same_user)
}

// `yours` says whether a caller runs as this user. Anyone else is refused
// before the holder reads a word, since it starts whatever it is asked to.
// `address` is where to listen, which tests move.
fn serve_for(
    state_dir: &Path,
    address: PathBuf,
    yours: fn(&Stream) -> bool,
) -> io::Result<Option<Server>> {
    let folder = super::folder(state_dir)?;
    let Some(lock) = state::lock(&folder)? else {
        return Ok(None);
    };
    // In a folder others can open, they could connect to the socket. It
    // does not stop someone who can write to a folder above it from
    // swapping that folder for theirs, which is why the app checks who
    // answers too (holder/client.rs).
    if !ipc::private_place(&address) {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let listener = ipc::listen(&address).ok_or(io::ErrorKind::AddrNotAvailable)?;
    let (done, finished) = mpsc::channel();
    let shared = Arc::new(Shared {
        tabs: Mutex::new(HashMap::new()),
        serial: AtomicU64::new(1),
        done: Mutex::new(Some(done)),
        leaving: AtomicBool::new(false),
    });
    let closing = Arc::new(AtomicBool::new(false));
    let listening = (shared.clone(), closing.clone());
    thread::spawn(move || {
        let (shared, closing) = listening;
        for stream in listener.incoming() {
            if closing.load(Ordering::Acquire) {
                break;
            }
            let Ok(stream) = stream else {
                continue;
            };
            if !yours(&stream) {
                let _ = stream.set_write_timeout(Some(REQUEST_WAIT));
                let _ = write_frame(&stream, &Frame::new(Kind::Refused, NOT_YOURS));
                continue;
            }
            let shared = shared.clone();
            thread::spawn(move || answer(&shared, stream));
        }
    });
    Ok(Some(Server {
        shared,
        done: finished,
        address,
        closing,
        _lock: lock,
    }))
}

fn answer(shared: &Arc<Shared>, stream: Stream) {
    let _ = stream.set_read_timeout(Some(REQUEST_WAIT));
    let _ = stream.set_write_timeout(Some(WRITE_WAIT));
    let Ok(Some(request)) = read_frame(&stream) else {
        return;
    };
    let reply = match request.kind {
        Kind::Quit => {
            let _ = write_frame(&stream, &Frame::new(Kind::Done, Vec::new()));
            shared.leave(&shared.tabs());
            return;
        }
        // Checked again under the lock where it matters (start,
        // attach_client); here it only answers the rest at once.
        _ if shared.leaving() => Err(QUITTING.into()),
        Kind::Spawn => request.read_json().and_then(|spawn| start(shared, spawn)),
        Kind::List => Ok(list(shared)),
        Kind::Kill => kill(shared, &request.text()),
        Kind::Attach => match request.read_json() {
            Ok(attach) => return attach_client(shared, stream, attach),
            Err(e) => Err(e),
        },
        _ => Err("the holder does not take that request".into()),
    };
    let frame = reply.unwrap_or_else(|why| Frame::new(Kind::Refused, why));
    let _ = write_frame(&stream, &frame);
}

fn start(shared: &Arc<Shared>, spawn: Spawn) -> Result<Frame, String> {
    if spawn.id.is_empty() || spawn.id.chars().any(char::is_control) {
        return Err("a tab's id is one line of text".into());
    }
    let running =
        |tabs: &HashMap<String, Tab>| tabs.get(&spawn.id).is_some_and(|t| t.pty.is_some());
    if running(&shared.tabs()) {
        return Err(format!("tab {} is already running here", spawn.id));
    }
    let launch = Launch {
        program: spawn.program,
        args: spawn.args,
        cwd: spawn.cwd,
        env: spawn.env,
    };
    let (pty, events) = Pty::spawn(&launch, spawn.size.grid(), false)?;
    let mut tabs = shared.tabs();
    // A holder that decided to leave while this program started would end
    // it with the rest, so it goes now and the client starts a new holder.
    if shared.leaving() {
        return Err(QUITTING.into());
    }
    // Two spawns of one id at once: the second one's program goes.
    if running(&tabs) {
        return Err(format!("tab {} is already running here", spawn.id));
    }
    let born = shared.next();
    tabs.insert(
        spawn.id.clone(),
        Tab {
            pid: pty.pid(),
            pty: Some(pty),
            ring: Ring::new(RING),
            exited: None,
            seen: false,
            client: None,
            born,
        },
    );
    drop(tabs);
    let pumping = shared.clone();
    thread::spawn(move || pump(&pumping, &spawn.id, born, &events));
    Ok(Frame::new(Kind::Done, Vec::new()))
}

// Keeps a tab's output and passes it on to the client attached, if any.
fn pump(shared: &Shared, id: &str, born: u64, events: &Receiver<PtyEvent>) {
    while let Ok(event) = events.recv_blocking() {
        let mut tabs = shared.tabs();
        let Some(tab) = tabs.get_mut(id).filter(|tab| tab.born == born) else {
            return;
        };
        match event {
            PtyEvent::Output(bytes) => {
                tab.ring.push(&bytes);
                for piece in bytes.chunks(CHUNK) {
                    tell(tab, Frame::new(Kind::Output, piece));
                }
            }
            PtyEvent::Exited(code) => {
                tab.exited = Some(code);
                tab.pty = None;
                tab.pid = None;
                tell(tab, Frame::new(Kind::Exited, code.to_be_bytes()));
                tab.seen = tab.client.is_some();
                shared.leave_if_idle(&tabs);
                return;
            }
        }
    }
}

// A client that is gone, or too far behind, is let go; its writer then says
// so (attach_client).
fn tell(tab: &mut Tab, frame: Frame) {
    let Some(client) = &tab.client else {
        return;
    };
    match client.out.try_send(frame) {
        Ok(()) => {}
        Err(TrySendError::Full(_) | TrySendError::Disconnected(_)) => tab.client = None,
    }
}

fn list(shared: &Shared) -> Frame {
    let tabs = shared.tabs();
    let mut held: Vec<Held> = tabs
        .iter()
        .map(|(id, tab)| Held {
            id: id.clone(),
            pid: tab.pid,
            exited: tab.exited,
            written: tab.ring.end(),
            attached: tab.client.is_some(),
        })
        .collect();
    held.sort_by(|a, b| a.id.cmp(&b.id));
    Frame::json(
        Kind::Tabs,
        &Listing {
            protocol: PROTOCOL,
            version: env!("CARGO_PKG_VERSION").into(),
            tabs: held,
        },
    )
}

// Ends the tab's program if it runs and forgets the tab.
fn kill(shared: &Shared, id: &str) -> Result<Frame, String> {
    let mut tabs = shared.tabs();
    let tab = tabs
        .remove(id)
        .ok_or_else(|| format!("the holder has no tab {id}"))?;
    drop(tab);
    shared.leave_if_idle(&tabs);
    Ok(Frame::new(Kind::Done, Vec::new()))
}

fn attach_client(shared: &Arc<Shared>, stream: Stream, attach: Attach) {
    let (out, queue) = mpsc::sync_channel(QUEUE);
    let serial = shared.next();
    {
        let mut tabs = shared.tabs();
        if shared.leaving() {
            let _ = write_frame(&stream, &Frame::new(Kind::Refused, QUITTING));
            return;
        }
        let Some(tab) = tabs.get_mut(&attach.id) else {
            let why = format!("the holder has no tab {}", attach.id);
            let _ = write_frame(&stream, &Frame::new(Kind::Refused, why));
            return;
        };
        // All under the lock, so no output slips between the replay and
        // what follows it, and none comes twice.
        let (from, missed, replay) = tab.ring.since(attach.since);
        let _ = out.try_send(Frame::json(Kind::Attached, &Attached { from, missed }));
        for piece in replay.chunks(CHUNK) {
            let _ = out.try_send(Frame::new(Kind::Output, piece));
        }
        if let Some(code) = tab.exited {
            let _ = out.try_send(Frame::new(Kind::Exited, code.to_be_bytes()));
            tab.seen = true;
        }
        if let (Some(pty), Some(size)) = (&tab.pty, attach.size) {
            pty.resize(size.grid());
        }
        // The client before, if any, hears it is gone from its writer.
        tab.client = Some(Client { serial, out });
    }
    let stream = Arc::new(stream);
    let _ = stream.set_read_timeout(None);
    let writing = (shared.clone(), attach.id.clone(), stream.clone());
    thread::spawn(move || {
        let (shared, id, stream) = writing;
        write_out(&shared, &id, serial, &stream, &queue);
    });
    while let Ok(Some(frame)) = read_frame(&*stream) {
        let mut tabs = shared.tabs();
        let Some(tab) = tabs
            .get_mut(&attach.id)
            .filter(|tab| tab.client.as_ref().is_some_and(|c| c.serial == serial))
        else {
            break;
        };
        match frame.kind {
            Kind::Input => {
                if let Some(pty) = &tab.pty {
                    pty.send(frame.body);
                }
            }
            Kind::Resize => {
                if let (Some(pty), Ok(size)) = (&tab.pty, frame.read_json::<Size>()) {
                    pty.resize(size.grid());
                }
            }
            _ => break,
        }
    }
    let mut tabs = shared.tabs();
    if let Some(tab) = tabs.get_mut(&attach.id)
        && tab.client.as_ref().is_some_and(|c| c.serial == serial)
    {
        tab.client = None;
    }
    shared.leave_if_idle(&tabs);
}

// Passes a client its frames until it is let go. One that stopped reading
// for WRITE_WAIT, maybe partway through a frame, is let go here: the shut
// stream gives it the end it would otherwise wait for forever, and ends the
// reader in attach_client, so it attaches again from where it got to.
fn write_out(
    shared: &Shared,
    id: &str,
    serial: u64,
    stream: &Stream,
    queue: &mpsc::Receiver<Frame>,
) {
    while let Ok(frame) = queue.recv() {
        if write_frame(stream, &frame).is_err() {
            if let Some(tab) = shared.tabs().get_mut(id)
                && tab.client.as_ref().is_some_and(|c| c.serial == serial)
            {
                tab.client = None;
            }
            let _ = stream.shutdown(Shutdown::Both);
            return;
        }
    }
    let _ = write_frame(stream, &Frame::new(Kind::Gone, Vec::new()));
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::super::client;
    use super::*;
    use crate::platform::memory;

    // A stand-in agent: a shell script in a held terminal.
    fn spawn(dir: &Path, id: &str, script: &str) {
        let spawn = Spawn {
            id: id.into(),
            program: "sh".into(),
            args: vec!["-c".into(), script.into()],
            cwd: dir.to_path_buf(),
            env: Vec::new(),
            size: Size::default(),
        };
        client::spawn(dir, &spawn).unwrap();
    }

    // What a client reads, until `text` has come or ten seconds pass. The
    // bytes taken are kept, as the terminal view would feed them.
    struct Seen {
        bytes: Vec<u8>,
        exited: Option<u32>,
        closed: bool,
    }

    impl Seen {
        fn text(&self) -> String {
            String::from_utf8_lossy(&self.bytes).into_owned()
        }
    }

    fn read(events: &Receiver<PtyEvent>, until: impl Fn(&Seen) -> bool) -> Seen {
        let mut seen = Seen {
            bytes: Vec::new(),
            exited: None,
            closed: false,
        };
        let started = Instant::now();
        while !until(&seen) {
            assert!(
                started.elapsed() < Duration::from_secs(10),
                "only saw {:?}",
                seen.text()
            );
            match events.try_recv() {
                Ok(PtyEvent::Output(bytes)) => seen.bytes.extend(bytes),
                Ok(PtyEvent::Exited(code)) => seen.exited = Some(code),
                Err(async_channel::TryRecvError::Closed) => seen.closed = true,
                Err(async_channel::TryRecvError::Empty) => thread::sleep(Duration::from_millis(5)),
            }
        }
        seen
    }

    fn wait_for(what: impl Fn() -> bool) {
        let started = Instant::now();
        while !what() {
            assert!(
                started.elapsed() < Duration::from_secs(10),
                "never happened"
            );
            thread::sleep(Duration::from_millis(10));
        }
    }

    fn tab(dir: &Path, id: &str) -> Held {
        let listing = client::list(dir).unwrap();
        assert_eq!(listing.protocol, PROTOCOL);
        listing.tabs.into_iter().find(|tab| tab.id == id).unwrap()
    }

    #[test]
    fn a_client_that_comes_back_gets_what_the_agent_wrote_while_it_was_gone() {
        let tmp = tempfile::tempdir().unwrap();
        let _holder = serve(tmp.path()).unwrap().unwrap();
        spawn(
            tmp.path(),
            "t1",
            "printf 'ready\\n'; read -r go; i=1; \
             while [ $i -le 5 ]; do printf 'tick %s\\n' $i; sleep 0.1; i=$((i+1)); done; \
             printf 'finished\\n'; read -r end",
        );
        let (held, events) = client::attach(tmp.path(), "t1", 0, None).unwrap();
        assert_eq!(
            held.attached,
            Attached {
                from: 0,
                missed: false
            }
        );
        let ready = read(&events, |seen| seen.text().contains("ready"));
        held.send(b"go\r");
        let first = read(&events, |seen| seen.text().contains("tick 1"));
        drop(held);
        // The rest comes out while nobody is attached.
        wait_for(|| !tab(tmp.path(), "t1").attached);
        thread::sleep(Duration::from_millis(1000));
        let alone = tab(tmp.path(), "t1");
        assert!(alone.pid.is_some_and(memory::alive));
        assert_eq!(alone.exited, None);

        // What the first client read was everything up to "tick 1", typed
        // input echoed included; the second asks for what came after.
        let at = (ready.bytes.len() + first.bytes.len()) as u64;
        let (again, events) = client::attach(tmp.path(), "t1", at, None).unwrap();
        assert_eq!(
            again.attached,
            Attached {
                from: at,
                missed: false
            }
        );
        let missed = read(&events, |seen| seen.text().contains("finished"));
        let text = missed.text();
        assert!(text.contains("tick 2") && text.contains("tick 5"), "{text}");
        assert!(
            !text.contains("tick 1") && !text.contains("ready"),
            "{text}"
        );
        drop(again);

        // An app that lost everything asks from the start.
        let (whole, events) = client::attach(tmp.path(), "t1", 0, None).unwrap();
        let all = read(&events, |seen| seen.text().contains("finished"));
        assert!(all.text().starts_with("ready"), "{}", all.text());
        drop(whole);
    }

    #[test]
    fn an_agent_that_ends_while_nobody_watches_is_heard_by_the_next_client() {
        let tmp = tempfile::tempdir().unwrap();
        let holder = serve(tmp.path()).unwrap().unwrap();
        spawn(tmp.path(), "t1", "read -r go; printf 'bye\\n'; exit 3");
        let (held, _) = client::attach(tmp.path(), "t1", 0, None).unwrap();
        held.send(b"go\r");
        drop(held);
        wait_for(|| tab(tmp.path(), "t1").exited == Some(3));
        // Nobody has heard it end yet, so the holder stays.
        assert!(holder.done.try_recv().is_err());
        let (held, events) = client::attach(tmp.path(), "t1", 0, None).unwrap();
        let seen = read(&events, |seen| seen.exited.is_some());
        assert!(seen.text().contains("bye"));
        assert_eq!(seen.exited, Some(3));
        drop(held);
        // Nothing runs and nobody is attached: the holder leaves.
        assert!(holder.done.recv_timeout(Duration::from_secs(10)).is_ok());
    }

    #[test]
    fn a_holder_that_decided_to_leave_starts_and_attaches_nothing_more() {
        let tmp = tempfile::tempdir().unwrap();
        let holder = serve(tmp.path()).unwrap().unwrap();
        spawn(tmp.path(), "t1", "exit 0");
        wait_for(|| tab(tmp.path(), "t1").exited == Some(0));
        let (held, events) = client::attach(tmp.path(), "t1", 0, None).unwrap();
        read(&events, |seen| seen.exited.is_some());
        drop(held);
        assert!(holder.done.recv_timeout(Duration::from_secs(10)).is_ok());
        // Its main thread is about to stop it. A tab asked for now would be
        // started and then ended with the holder, so it is refused, and the
        // client knows to start the next holder.
        let again = Spawn {
            id: "t2".into(),
            program: "sh".into(),
            args: vec!["-c".into(), "read -r never".into()],
            cwd: tmp.path().to_path_buf(),
            env: Vec::new(),
            size: Size::default(),
        };
        assert_eq!(client::spawn(tmp.path(), &again), Err(QUITTING.into()));
        assert_eq!(
            client::attach(tmp.path(), "t1", 0, None).err(),
            Some(QUITTING.into())
        );
    }

    // Both ends of a connection to a holder's address, the client's first.
    fn connection(dir: &Path) -> (Stream, Stream) {
        let address = super::super::address(dir);
        super::super::folder(dir).unwrap();
        let listener = ipc::listen(&address).unwrap();
        let theirs = ipc::connect(&address).unwrap();
        let ours = listener.incoming().next().unwrap().unwrap();
        (theirs, ours)
    }

    fn quiet_tab(client: Option<Client>) -> Tab {
        Tab {
            pty: None,
            pid: None,
            ring: Ring::new(RING),
            exited: None,
            seen: false,
            client,
            born: 1,
        }
    }

    fn shared_with(tabs: HashMap<String, Tab>, leaving: bool) -> Shared {
        Shared {
            tabs: Mutex::new(tabs),
            serial: AtomicU64::new(8),
            done: Mutex::new(None),
            leaving: AtomicBool::new(leaving),
        }
    }

    #[test]
    fn a_client_the_holder_cannot_write_to_is_let_go_and_reads_the_end() {
        let tmp = tempfile::tempdir().unwrap();
        let (theirs, ours) = connection(tmp.path());
        // A client that reads nothing: far more than the socket holds is
        // waiting for it, so a write times out partway.
        ours.set_write_timeout(Some(Duration::from_millis(200)))
            .unwrap();
        let (out, queue) = mpsc::sync_channel(QUEUE);
        for _ in 0..QUEUE {
            out.send(Frame::new(Kind::Output, vec![b'x'; CHUNK]))
                .unwrap();
        }
        let tab = quiet_tab(Some(Client { serial: 7, out }));
        let shared = shared_with(HashMap::from([("t1".to_string(), tab)]), false);
        write_out(&shared, "t1", 7, &ours, &queue);
        assert!(shared.tabs()["t1"].client.is_none());
        // What got through is there to read, and then the end, not a wait.
        theirs
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        assert!(io::copy(&mut &theirs, &mut io::sink()).is_ok());
    }

    #[test]
    fn a_holder_leaving_while_a_program_starts_ends_it_and_says_so() {
        let tmp = tempfile::tempdir().unwrap();
        // The leaving was decided after the first look (answer), while the
        // program was starting.
        let shared = Arc::new(shared_with(HashMap::new(), true));
        let spawn = Spawn {
            id: "t1".into(),
            program: "sh".into(),
            args: vec!["-c".into(), "read -r never".into()],
            cwd: tmp.path().to_path_buf(),
            env: Vec::new(),
            size: Size::default(),
        };
        assert_eq!(start(&shared, spawn), Err(QUITTING.into()));
        assert!(shared.tabs().is_empty());
    }

    #[test]
    fn a_holder_leaving_while_a_client_attaches_says_so() {
        let tmp = tempfile::tempdir().unwrap();
        let (theirs, ours) = connection(tmp.path());
        let tabs = HashMap::from([("t1".to_string(), quiet_tab(None))]);
        let shared = Arc::new(shared_with(tabs, true));
        // Were it attached, its reader would end at once.
        theirs.shutdown(Shutdown::Write).unwrap();
        let attach = Attach {
            id: "t1".into(),
            since: 0,
            size: None,
        };
        attach_client(&shared, ours, attach);
        let refused = read_frame(&theirs).unwrap().unwrap();
        assert_eq!(refused.kind, Kind::Refused);
        assert_eq!(refused.text(), QUITTING);
        assert!(shared.tabs()["t1"].client.is_none());
    }

    #[test]
    fn a_second_client_takes_the_tab_and_the_first_hears_it_is_gone() {
        let tmp = tempfile::tempdir().unwrap();
        let _holder = serve(tmp.path()).unwrap().unwrap();
        spawn(
            tmp.path(),
            "t1",
            "while read -r line; do echo \"got $line\"; done",
        );
        let (first, first_events) = client::attach(tmp.path(), "t1", 0, None).unwrap();
        let (second, events) = client::attach(tmp.path(), "t1", 0, None).unwrap();
        read(&first_events, |seen| seen.closed);
        // The first one's typing no longer reaches the agent.
        first.send(b"lost\r");
        second.send(b"kept\r");
        let seen = read(&events, |seen| seen.text().contains("got kept"));
        assert!(!seen.text().contains("got lost"), "{}", seen.text());
        assert!(tab(tmp.path(), "t1").attached);
    }

    #[test]
    fn a_resize_reaches_the_agent() {
        let tmp = tempfile::tempdir().unwrap();
        let _holder = serve(tmp.path()).unwrap().unwrap();
        spawn(tmp.path(), "t1", "while read -r line; do stty size; done");
        let small = Size { cols: 70, rows: 20 };
        let (held, events) = client::attach(tmp.path(), "t1", 0, Some(small)).unwrap();
        held.send(b"\r");
        read(&events, |seen| seen.text().contains("20 70"));
        held.resize(Size { cols: 90, rows: 30 });
        held.send(b"\r");
        read(&events, |seen| seen.text().contains("30 90"));
    }

    #[test]
    fn only_one_holder_listens_for_a_kennel() {
        let tmp = tempfile::tempdir().unwrap();
        let first = serve(tmp.path()).unwrap();
        assert!(first.is_some());
        assert!(serve(tmp.path()).unwrap().is_none());
        assert!(client::running(tmp.path()));
        drop(first);
        assert!(!client::running(tmp.path()));
        // Another test forking a terminal's program at that moment shares
        // the lock until its exec closes it, so the next holder may wait
        // for a moment, as a real one never has to.
        wait_for(|| serve(tmp.path()).unwrap().is_some());
    }

    #[test]
    fn quitting_the_holder_ends_its_agents() {
        let tmp = tempfile::tempdir().unwrap();
        let holder = serve(tmp.path()).unwrap().unwrap();
        spawn(tmp.path(), "t1", "read -r never");
        let pid = tab(tmp.path(), "t1").pid.unwrap();
        assert!(memory::alive(pid));
        client::quit(tmp.path()).unwrap();
        holder.wait();
        drop(holder);
        wait_for(|| !memory::alive(pid));
    }

    #[test]
    fn another_user_is_refused_and_nothing_starts() {
        let tmp = tempfile::tempdir().unwrap();
        // Another user can't be had in a test, so the holder is told every
        // caller is one.
        let address = super::super::address(tmp.path());
        let _holder = serve_for(tmp.path(), address, |_| false).unwrap().unwrap();
        let ran = tmp.path().join("ran");
        let spawn = Spawn {
            id: "t1".into(),
            program: "sh".into(),
            args: vec!["-c".into(), format!("echo > '{}'", ran.display())],
            cwd: tmp.path().to_path_buf(),
            env: Vec::new(),
            size: Size::default(),
        };
        assert_eq!(client::spawn(tmp.path(), &spawn), Err(NOT_YOURS.into()));
        assert_eq!(client::list(tmp.path()), Err(NOT_YOURS.into()));
        assert_eq!(client::quit(tmp.path()), Err(NOT_YOURS.into()));
        thread::sleep(Duration::from_millis(200));
        assert!(!ran.exists());
        assert!(client::running(tmp.path()));
    }

    #[test]
    fn another_user_sending_more_than_the_socket_holds_still_hears_why() {
        let tmp = tempfile::tempdir().unwrap();
        let address = super::super::address(tmp.path());
        let _holder = serve_for(tmp.path(), address, |_| false).unwrap().unwrap();
        // The holder hangs up without reading, so writing a request this big
        // fails partway.
        let spawn = Spawn {
            id: "t1".into(),
            program: "sh".into(),
            args: Vec::new(),
            cwd: tmp.path().to_path_buf(),
            env: vec![("BIG".into(), "x".repeat(1 << 20))],
            size: Size::default(),
        };
        assert_eq!(client::spawn(tmp.path(), &spawn), Err(NOT_YOURS.into()));
    }

    #[test]
    fn the_holder_listens_where_only_you_can_reach_it() {
        let tmp = tempfile::tempdir().unwrap();
        let _holder = serve(tmp.path()).unwrap().unwrap();
        assert!(ipc::private_place(&super::super::address(tmp.path())));
    }

    #[test]
    fn the_holder_wont_listen_in_a_folder_others_can_open() {
        let tmp = tempfile::tempdir().unwrap();
        let open = tmp.path().join("open");
        std::fs::create_dir(&open).unwrap();
        kennel::platform::set_file_mode(&open, 0o755).unwrap();
        let address = open.join("holder.sock");
        let refused = serve_for(tmp.path(), address.clone(), ipc::same_user).err();
        assert_eq!(
            refused.map(|e| e.kind()),
            Some(io::ErrorKind::PermissionDenied)
        );
        assert!(!address.exists());
    }

    #[test]
    fn requests_that_make_no_sense_are_refused() {
        let tmp = tempfile::tempdir().unwrap();
        let _holder = serve(tmp.path()).unwrap().unwrap();
        assert!(client::attach(tmp.path(), "nope", 0, None).is_err());
        assert!(client::kill(tmp.path(), "nope").is_err());
        spawn(tmp.path(), "t1", "read -r never");
        let again = Spawn {
            id: "t1".into(),
            program: "sh".into(),
            args: Vec::new(),
            cwd: tmp.path().to_path_buf(),
            env: Vec::new(),
            size: Size::default(),
        };
        assert!(client::spawn(tmp.path(), &again).is_err());
        let blank = Spawn {
            id: "a\nb".into(),
            ..again
        };
        assert!(client::spawn(tmp.path(), &blank).is_err());
        client::kill(tmp.path(), "t1").unwrap();
        // That was its last tab, so it is on its way out.
        assert_eq!(client::list(tmp.path()).err(), Some(QUITTING.into()));
    }
}
