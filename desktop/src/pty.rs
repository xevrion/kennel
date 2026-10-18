use std::io::{Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::Duration;

use async_channel::{Receiver, Sender};
use kennel::launch::{self, Launch};
use portable_pty::{ChildKiller, MasterPty, PtySize, native_pty_system};

use crate::platform::process;
use crate::terminal::GridSize;

const READ_BUF: usize = 64 * 1024;
// Bounded so a child flooding output waits for the UI instead of growing
// kennel's memory, the same as the TUI.
const QUEUE: usize = 256;

pub enum PtyEvent {
    Output(Vec<u8>),
    Exited(u32),
}

pub struct Pty {
    input: mpsc::Sender<Vec<u8>>,
    master: Box<dyn MasterPty + Send>,
    killer: Box<dyn ChildKiller + Send + Sync>,
    exited: Arc<AtomicBool>,
    pid: Option<u32>,
    // Ends what the program started when the tab stops or sleeps, where
    // the terminal closing wouldn't (Windows). Last, so it goes after the
    // terminal has closed.
    _tree: Option<process::Tree>,
}

impl Pty {
    pub fn spawn(launch: &Launch, size: GridSize) -> Result<(Pty, Receiver<PtyEvent>), String> {
        let pty = native_pty_system()
            .openpty(pty_size(size))
            .map_err(|e| format!("could not open a terminal: {e}"))?;
        // On Windows portable-pty's own lookup tries the bare name in each
        // PATH folder before PATHEXT, so it finds npm's extension-less
        // `claude` shim first, which CreateProcess can't start; there the
        // platform hands over the full path of `claude.cmd` instead, found
        // on the PATH the tab will see.
        let mut command = launch.command();
        let program = process::program_path(&launch.program, &launch.env);
        if let Some(program) = &program {
            command.get_argv_mut()[0] = program.clone().into_os_string();
        }
        let mut child = pty
            .slave
            .spawn_command(command)
            .map_err(|e| launch::spawn_error(&launch.program, &e.to_string()))?;
        drop(pty.slave);
        let pid = child.process_id();
        let program = program.map_or_else(
            || launch.program.clone(),
            |path| path.to_string_lossy().into_owned(),
        );
        let tree = pid.and_then(|pid| process::hold_tree(pid, &program));

        let master = pty.master;
        let mut killer = child.clone_killer();
        let io = master
            .try_clone_reader()
            .and_then(|reader| Ok((reader, master.take_writer()?)));
        let (reader, writer) = match io {
            Ok(io) => io,
            Err(err) => {
                let _ = killer.kill();
                return Err(err.to_string());
            }
        };
        let (events, received) = async_channel::bounded(QUEUE);

        let output = events.clone();
        let (drained, reader_done) = mpsc::channel::<()>();
        thread::spawn(move || {
            read_loop(reader, &output);
            let _ = drained.send(());
        });
        let exited = Arc::new(AtomicBool::new(false));
        let reaped = exited.clone();
        thread::spawn(move || {
            let code = child.wait().map_or(1, |status| status.exit_code());
            reaped.store(true, Ordering::Release);
            // Let the reader deliver the child's last words first. A grandchild
            // (codex's app-server) can hold the terminal open, so don't wait forever.
            let _ = reader_done.recv_timeout(Duration::from_millis(200));
            let _ = events.send_blocking(PtyEvent::Exited(code));
        });
        let (input, queue) = mpsc::channel::<Vec<u8>>();
        thread::spawn(move || write_loop(writer, &queue));

        let pty = Pty {
            input,
            master,
            killer,
            exited,
            pid,
            _tree: tree,
        };
        Ok((pty, received))
    }

    // The child's pid, for measuring it. None once it is reaped, when the
    // number can belong to another process.
    pub fn pid(&self) -> Option<u32> {
        self.pid.filter(|_| !self.exited.load(Ordering::Acquire))
    }

    pub fn send(&self, bytes: Vec<u8>) {
        if !bytes.is_empty() {
            let _ = self.input.send(bytes);
        }
    }

    pub fn resize(&self, size: GridSize) {
        let _ = self.master.resize(pty_size(size));
    }
}

impl Drop for Pty {
    // Once the child is reaped its pid can belong to another process.
    fn drop(&mut self) {
        if !self.exited.load(Ordering::Acquire) {
            let _ = self.killer.kill();
        }
    }
}

fn read_loop(mut reader: Box<dyn Read + Send>, events: &Sender<PtyEvent>) {
    let mut buf = vec![0; READ_BUF];
    loop {
        match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                if events
                    .send_blocking(PtyEvent::Output(buf[..n].to_vec()))
                    .is_err()
                {
                    break;
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => break,
        }
    }
}

// Writes happen off the main thread: a child that stops reading its input
// would otherwise block the UI while it waits on that child's output.
fn write_loop(mut writer: Box<dyn Write + Send>, queue: &mpsc::Receiver<Vec<u8>>) {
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

fn pty_size(size: GridSize) -> PtySize {
    PtySize {
        rows: size.rows,
        cols: size.cols,
        pixel_width: size.cols.saturating_mul(size.cell_width),
        pixel_height: size.rows.saturating_mul(size.cell_height),
    }
}
