use std::env;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Sender, SyncSender};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use portable_pty::{ChildKiller, CommandBuilder, MasterPty, PtySize, native_pty_system};

use crate::app::Event;
use crate::launch::Launch;
use crate::state::TabSpec;
use crate::term::{Activity, Screen};

const READ_BUF: usize = 64 * 1024;

// Markers that describe the terminal or agent session kennel was started from,
// not the pane a tab runs in. Claude stops saving its transcript when it sees
// CLAUDE_CODE_CHILD_SESSION, which would make the tab impossible to resume.
const INHERITED: [&str; 15] = [
    "TMUX",
    "TMUX_PANE",
    "TERM_PROGRAM",
    "TERM_PROGRAM_VERSION",
    "AI_AGENT",
    "CLAUDECODE",
    "CLAUDE_PID",
    "CLAUDE_EFFORT",
    "CLAUDE_CODE_CHILD_SESSION",
    "CLAUDE_CODE_ENTRYPOINT",
    "CLAUDE_CODE_EXECPATH",
    "CLAUDE_CODE_MESSAGING_SOCKET",
    "CLAUDE_CODE_MESSAGING_TOKEN",
    "CLAUDE_CODE_SESSION_ATTENDED",
    "CLAUDE_CODE_SESSION_ID",
];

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
        let mut cmd = CommandBuilder::new(&launch.program);
        cmd.args(&launch.args);
        cmd.cwd(&launch.cwd);
        for key in INHERITED {
            cmd.env_remove(key);
        }
        for (key, value) in &launch.env {
            cmd.env(key, value);
        }
        let mut child = pty
            .slave
            .spawn_command(cmd)
            .map_err(|e| spawn_error(&launch.program, &e.to_string()))?;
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

fn spawn_error(program: &str, err: &str) -> String {
    if !program.contains('/') && !on_path(program) {
        return format!(
            "{program} isn't on your PATH. install it or add it to PATH, then press enter."
        );
    }
    format!("could not start {program}: {err}")
}

fn on_path(program: &str) -> bool {
    env::var_os("PATH")
        .is_some_and(|path| env::split_paths(&path).any(|dir| dir.join(program).is_file()))
}

pub fn folder_name(path: &Path) -> String {
    path.file_name().map_or_else(
        || path.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    )
}

pub fn expand_home(text: &str, home: &Path) -> PathBuf {
    match text.strip_prefix('~') {
        Some("") => home.to_path_buf(),
        Some(rest) if rest.starts_with('/') => home.join(rest.trim_start_matches('/')),
        _ => PathBuf::from(text),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provider::Provider;

    fn spec(name: Option<&str>, cwd: &str) -> TabSpec {
        TabSpec {
            name: name.map(String::from),
            cwd: cwd.into(),
            provider: Provider::Claude,
            session: None,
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

    #[test]
    fn home_expansion() {
        let home = Path::new("/home/me");
        assert_eq!(expand_home("~", home), PathBuf::from("/home/me"));
        assert_eq!(expand_home("~/", home), PathBuf::from("/home/me/"));
        assert_eq!(expand_home("~/a/b", home), PathBuf::from("/home/me/a/b"));
        assert_eq!(expand_home("~bob/x", home), PathBuf::from("~bob/x"));
        assert_eq!(expand_home("/tmp", home), PathBuf::from("/tmp"));
    }

    #[test]
    fn missing_program_explains_path() {
        let msg = spawn_error("kennel-no-such-program", "boom");
        assert!(msg.starts_with("kennel-no-such-program isn't on your PATH"));
        assert_eq!(
            spawn_error("/bin/x", "boom"),
            "could not start /bin/x: boom"
        );
    }
}
