use std::io::{Read, Write};
use std::sync::mpsc::{self, Sender, SyncSender};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use kennel::launch::{self, Launch};
use kennel::paths::folder_name;
use kennel::state::TabSpec;
use kennel::term::{Activity, ActivityScan, Screen};
use portable_pty::{ChildKiller, MasterPty, PtySize, native_pty_system};

use crate::app::Event;

const READ_BUF: usize = 64 * 1024;

pub enum Status {
    Running(Box<Proc>),
    Sleeping,
    Exited(u32, Vec<String>),
    Failed(String),
}

pub struct Discovery {
    pub since: SystemTime,
    pub until: Instant,
    pub next: Instant,
}

pub struct Tab {
    pub id: u64,
    pub spec: TabSpec,
    pub title: Option<String>,
    pub status: Status,
    pub activity: Activity,
    pub unseen: bool,
    pub discovery: Option<Discovery>,
    pub title_due: Option<Instant>,
}

pub struct Proc {
    pub run: u64,
    pub screen: Screen,
    pub started: bool,
    pub scan: ActivityScan,
    input: Sender<Vec<u8>>,
    master: Box<dyn MasterPty + Send>,
    killer: Box<dyn ChildKiller + Send + Sync>,
}

impl Tab {
    pub fn new(id: u64, spec: TabSpec) -> Tab {
        Tab {
            id,
            spec,
            title: None,
            status: Status::Sleeping,
            activity: Activity::Idle,
            unseen: false,
            discovery: None,
            title_due: None,
        }
    }

    pub fn proc(&self) -> Option<&Proc> {
        match &self.status {
            Status::Running(proc) => Some(proc),
            _ => None,
        }
    }

    pub fn proc_mut(&mut self) -> Option<&mut Proc> {
        match &mut self.status {
            Status::Running(proc) => Some(proc),
            _ => None,
        }
    }

    pub fn running(&self) -> bool {
        self.proc().is_some()
    }

    pub fn name(&self) -> String {
        if let Some(name) = self.spec.name.as_ref().or(self.title.as_ref()) {
            return name.clone();
        }
        folder_name(&self.spec.cwd)
    }

    pub fn stop(&mut self) {
        if let Status::Running(proc) = std::mem::replace(&mut self.status, Status::Sleeping) {
            proc.stop();
        }
        self.activity = Activity::Idle;
        self.discovery = None;
        self.title_due = None;
    }
}

impl Proc {
    pub fn spawn(
        launch: &Launch,
        run: u64,
        (cols, rows): (u16, u16),
        events: SyncSender<Event>,
    ) -> Result<Proc, String> {
        let pty = native_pty_system()
            .openpty(pty_size(cols, rows))
            .map_err(|e| format!("could not open a terminal: {e}"))?;
        let mut child = pty
            .slave
            .spawn_command(launch.command())
            .map_err(|e| launch::spawn_error(&launch.program, &e.to_string()))?;
        drop(pty.slave);

        let master = pty.master;
        let reader = master.try_clone_reader().map_err(|e| e.to_string())?;
        let writer = master.take_writer().map_err(|e| e.to_string())?;
        let killer = child.clone_killer();

        let output = events.clone();
        let (drained, reader_done) = mpsc::channel::<()>();
        thread::spawn(move || {
            read_loop(reader, run, output);
            let _ = drained.send(());
        });
        thread::spawn(move || {
            let code = child.wait().map_or(1, |status| status.exit_code());
            // Let the reader deliver the child's last words first. A grandchild
            // (codex's app-server) can hold the terminal open, so don't wait forever.
            let _ = reader_done.recv_timeout(Duration::from_millis(200));
            let _ = events.send(Event::Exited(run, code));
        });
        let (input, queue) = mpsc::channel::<Vec<u8>>();
        thread::spawn(move || write_loop(writer, queue));

        Ok(Proc {
            run,
            screen: Screen::new(cols, rows),
            started: false,
            scan: ActivityScan::default(),
            input,
            master,
            killer,
        })
    }

    pub fn send(&self, bytes: Vec<u8>) {
        if !bytes.is_empty() {
            let _ = self.input.send(bytes);
        }
    }

    pub fn resize(&mut self, cols: u16, rows: u16) {
        if self.screen.size() == (cols, rows) {
            return;
        }
        self.screen.resize(cols, rows);
        let _ = self.master.resize(pty_size(cols, rows));
    }

    fn stop(mut self) {
        let _ = self.killer.kill();
    }
}

fn read_loop(mut reader: Box<dyn Read + Send>, run: u64, events: SyncSender<Event>) {
    let mut buf = vec![0; READ_BUF];
    loop {
        match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                if events.send(Event::Output(run, buf[..n].to_vec())).is_err() {
                    break;
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => break,
        }
    }
}

// Writes happen off the main thread: a child that stops reading its input
// would otherwise block kennel while it waits on that child's output.
fn write_loop(mut writer: Box<dyn Write + Send>, queue: mpsc::Receiver<Vec<u8>>) {
    while let Ok(bytes) = queue.recv() {
        if writer
            .write_all(&bytes)
            .and_then(|()| writer.flush())
            .is_err()
        {
            break;
        }
    }
}

fn pty_size(cols: u16, rows: u16) -> PtySize {
    PtySize {
        rows,
        cols,
        pixel_width: 0,
        pixel_height: 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kennel::provider::Provider;

    fn spec(name: Option<&str>, cwd: &str) -> TabSpec {
        TabSpec {
            name: name.map(String::from),
            cwd: cwd.into(),
            provider: Provider::Claude,
            session: None,
            folder: None,
            above: None,
            agent: None,
            note: None,
            pinned: false,
            screen: None,
            brake: None,
        }
    }

    #[test]
    fn name_prefers_kennel_name_then_title_then_folder() {
        let mut tab = Tab::new(1, spec(None, "/home/me/Coding/psdlift"));
        assert_eq!(tab.name(), "psdlift");
        tab.title = Some("fix the parser".into());
        assert_eq!(tab.name(), "fix the parser");
        tab.spec.name = Some("mine".into());
        assert_eq!(tab.name(), "mine");
        assert_eq!(Tab::new(2, spec(None, "/")).name(), "/");
    }
}
