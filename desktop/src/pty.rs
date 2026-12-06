use std::io::{Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::Duration;

use async_channel::{Receiver, Sender};
use kennel::launch::{self, Launch};
use kennel::resume::{self, Token};
use portable_pty::{ChildKiller, MasterPty, PtySize, native_pty_system};

use crate::platform::process;
use crate::terminal::GridSize;

const READ_BUF: usize = 64 * 1024;
// Bounded so a child flooding output waits for the UI instead of growing
// kennel's memory.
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
    // The OSC7577_TOKEN the first process was started with, which proves a
    // report to resume it came from a program and not from printed text
    // (kennel::resume). Only here and in the status reader, never stored.
    token: Option<Token>,
    // Ends what the program started when the tab stops or sleeps, where
    // the terminal closing wouldn't (Windows). Last, so it goes after the
    // terminal has closed.
    _tree: Option<process::Tree>,
}

impl Pty {
    // `resumes` says a program in the tab may report how to resume it (OSC
    // 7577): only then does the first process get a token, which tells its
    // programs that a terminal is listening. A tab that keeps no reports
    // (an agent's, the setting off, kennel as root) has none, and a token
    // from kennel's own environment or a folder's is taken out.
    pub fn spawn(
        launch: &Launch,
        size: GridSize,
        resumes: bool,
    ) -> Result<(Pty, Receiver<PtyEvent>), String> {
        let pty = native_pty_system()
            .openpty(pty_size(size))
            .map_err(|e| format!("Couldn't open a terminal: {e}"))?;
        // On Windows portable-pty's own lookup tries the bare name in each
        // PATH folder before PATHEXT, so it finds npm's extension-less
        // `claude` shim first, which CreateProcess can't start; there the
        // platform hands over the full path of `claude.cmd` instead, found
        // on the PATH the tab will see.
        let mut command = launch.command();
        // Each such tab has a token of its own, new at every start, set last
        // so neither kennel's environment nor a folder's can name another. A
        // system with no random source gives the tab none, which tells its
        // programs that nothing is listening.
        let token = resumes.then(Token::generate).flatten();
        match &token {
            Some(token) => command.env(resume::TOKEN_VAR, token.as_str()),
            None => command.env_remove(resume::TOKEN_VAR),
        }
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
            let code = process::wait_tab(&mut *child, pid);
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
            token,
            _tree: tree,
        };
        Ok((pty, received))
    }

    // The token the first process was given, for the status reader.
    pub fn token(&self) -> Option<&str> {
        self.token.as_ref().map(Token::as_str)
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

#[cfg(test)]
mod tests {
    use std::fs;
    use std::time::Instant;

    use kennel::signs::{Listen, Reader, Source, Told};
    use kennel::term::{Activity, Colors, Rgb, Screen};

    use super::*;

    const COLORS: Colors = Colors {
        fg: Rgb { r: 0, g: 0, b: 0 },
        bg: Rgb {
            r: 255,
            g: 255,
            b: 255,
        },
    };

    // A tab's terminal without the window, with the same Reader the
    // terminal view keeps, fed the way it feeds it (terminal/mod.rs
    // `write`, `input` and `output`).
    struct Tab {
        pty: Pty,
        events: Receiver<PtyEvent>,
        screen: Screen,
        status: Reader,
        text: String,
        heard: Vec<Told>,
    }

    impl Tab {
        fn typed(&mut self, line: &str) {
            self.status.sent(Instant::now());
            self.pty.send(format!("{line}\r").into_bytes());
            self.heard.extend(self.status.typed(Instant::now()));
        }

        fn activities(&self) -> Vec<Activity> {
            self.heard.iter().map(|told| told.0).collect()
        }

        // Reads until `until` holds or ten seconds pass.
        fn read_until(&mut self, until: impl Fn(&Tab) -> bool) {
            let started = Instant::now();
            while !until(self) {
                assert!(started.elapsed() < Duration::from_secs(10), "{}", self.text);
                let Ok(PtyEvent::Output(bytes)) = self.events.try_recv() else {
                    thread::sleep(Duration::from_millis(5));
                    continue;
                };
                let now = Instant::now();
                self.screen.feed(&bytes, &COLORS);
                let bells = self.screen.take_bells();
                self.text.push_str(&String::from_utf8_lossy(&bytes));
                self.heard.extend(self.status.output(&bytes, bells, now));
            }
        }
    }

    // A stand-in agent in a real terminal: it waits for a prompt, draws a
    // spinner for three seconds, answers, waits again, and after the next
    // prompt rings its bell to ask you something.
    #[test]
    fn a_stand_in_agent_reads_as_working_then_finished_then_waiting_on_you() {
        if !process::RUNS_SCRIPTS {
            return;
        }
        let tmp = tempfile::tempdir().unwrap();
        let script = tmp.path().join("agent");
        fs::write(
            &script,
            r#"#!/bin/sh
read -r prompt
i=0
while [ $i -lt 30 ]; do printf '\r%s' "$i"; sleep 0.1; i=$((i+1)); done
printf '\r\nall done\n'
read -r next
sleep 1
printf 'allow? \007'
read -r answer
"#,
        )
        .unwrap();
        process::make_executable(&script);
        let launch = Launch {
            program: script.to_string_lossy().into_owned(),
            args: Vec::new(),
            cwd: tmp.path().to_path_buf(),
            env: Vec::new(),
        };
        let (pty, events) = Pty::spawn(&launch, GridSize::default(), false).unwrap();
        let mut tab = Tab {
            pty,
            events,
            screen: Screen::new(80, 24),
            status: Reader::new(Listen::All),
            text: String::new(),
            heard: Vec::new(),
        };
        tab.typed("fix the tests");
        tab.read_until(|tab| tab.text.contains("all done"));
        assert_eq!(tab.heard, [(Activity::Working, Some(Source::Output))]);
        // Its frames have stopped: the turn ends once they have been quiet
        // long enough, which the view looks at the deadline for.
        let at = tab.status.deadline().unwrap();
        assert!(at > Instant::now());
        tab.heard.extend(tab.status.check(at));
        assert_eq!(tab.activities(), [Activity::Working, Activity::Idle]);
        tab.typed("and the docs");
        tab.read_until(|tab| tab.heard.len() == 3);
        assert_eq!(tab.heard[2], (Activity::Blocked, Some(Source::Bell)));
        assert!(tab.text.contains("allow?"));
        tab.typed("y");
        assert_eq!(tab.heard[3..], [(Activity::Idle, None)]);
    }

    // The token a tab's first process finds in its environment is the one
    // the status reader checks reports against: a stand-in program signs a
    // report to resume itself the way the spec's wrapper does, with only
    // shell tools, and the reader hears it. A token a folder's environment
    // names, or kennel's own, is not the tab's.
    #[test]
    fn a_program_in_the_tab_can_report_how_to_resume_with_the_tabs_token() {
        if !process::RUNS_SCRIPTS {
            return;
        }
        let tmp = tempfile::tempdir().unwrap();
        let script = tmp.path().join("program");
        fs::write(
            &script,
            r#"#!/bin/sh
args=$(for a in nvim -S /s/1.vim; do printf '%s' "$a" | base64 | tr -d '\n'; echo; done | paste -sd, -)
body=$(printf 'pid=%s:time=%s:argv=%s' "$$" "$(date +%s)" "$args")
mac=$(printf '%s:%s' "$body" "$OSC7577_TOKEN" | { sha256sum 2>/dev/null || shasum -a 256; } | cut -c1-64)
printf '\033]7577;%s:mac=%s\033\\' "$body" "$mac"
printf 'reported\n'
read -r line
"#,
        )
        .unwrap();
        process::make_executable(&script);
        let launch = Launch {
            program: script.to_string_lossy().into_owned(),
            args: Vec::new(),
            cwd: tmp.path().to_path_buf(),
            env: vec![(resume::TOKEN_VAR.into(), "a-folders-own-token".into())],
        };
        let (pty, events) = Pty::spawn(&launch, GridSize::default(), true).unwrap();
        let (other, _) = Pty::spawn(&launch, GridSize::default(), true).unwrap();
        let token = pty.token().unwrap().to_string();
        assert_ne!(token, other.token().unwrap());
        assert_ne!(token, "a-folders-own-token");
        let mut status = Reader::new(Listen::Notices);
        status.set_token(&token);
        let first = pty.pid().unwrap();
        let mut tab = Tab {
            pty,
            events,
            screen: Screen::new(80, 24),
            status,
            text: String::new(),
            heard: Vec::new(),
        };
        tab.read_until(|tab| tab.text.contains("reported"));
        let Some(resume::Verdict::Set { pid, record }) = tab.status.take_resumes().pop() else {
            panic!("the program's report was not heard: {}", tab.text);
        };
        assert_eq!(pid, first);
        assert_eq!(record.argv, ["nvim", "-S", "/s/1.vim"]);
        // Another tab's token hears nothing of it.
        let mut stranger = Reader::new(Listen::Notices);
        stranger.set_token(other.token().unwrap());
        stranger.output(tab.text.as_bytes(), 0, Instant::now());
        assert!(stranger.take_resumes().is_empty());
    }

    // A tab that keeps no reports (an agent's, the setting off, kennel as
    // root) has no token for its programs to find, whatever kennel's
    // environment or a folder's names, so none of them signs a report nobody
    // keeps.
    #[test]
    fn a_tab_that_keeps_no_reports_has_no_token_in_its_environment() {
        if !process::RUNS_SCRIPTS {
            return;
        }
        let tmp = tempfile::tempdir().unwrap();
        let script = tmp.path().join("program");
        fs::write(
            &script,
            "#!/bin/sh\nprintf 'token:%s:\\n' \"${OSC7577_TOKEN-unset}\"\nread -r line\n",
        )
        .unwrap();
        process::make_executable(&script);
        let launch = Launch {
            program: script.to_string_lossy().into_owned(),
            args: Vec::new(),
            cwd: tmp.path().to_path_buf(),
            env: vec![(resume::TOKEN_VAR.into(), "a-folders-own-token".into())],
        };
        for (resumes, shows) in [(false, "token:unset:"), (true, "token:")] {
            let (pty, events) = Pty::spawn(&launch, GridSize::default(), resumes).unwrap();
            assert_eq!(pty.token().is_some(), resumes);
            let mut tab = Tab {
                pty,
                events,
                screen: Screen::new(80, 24),
                status: Reader::new(Listen::Notices),
                text: String::new(),
                heard: Vec::new(),
            };
            tab.read_until(|tab| tab.text.contains(shows));
            assert!(!tab.text.contains("a-folders-own-token"), "{}", tab.text);
            assert_eq!(tab.text.contains("unset"), !resumes, "{}", tab.text);
        }
    }

    // Sleeping a tab drops its terminal and waking it starts the program
    // again, many times a day. A child process does that a hundred times
    // with a stand-in agent that has a job of its own running, as an agent
    // runs a tool, and checks after each sleep that both are gone, and at
    // the end that kennel holds no more open files and no more memory than
    // after the first few. It runs alone in its process, so no other test's
    // files or threads count.
    const CYCLES: &str = "KENNEL_PTY_CYCLES";

    // What a run leaves if a check fails: nothing of it outlives the test.
    struct Reap(Vec<u32>);

    impl Drop for Reap {
        fn drop(&mut self) {
            for pid in &self.0 {
                let _ = std::process::Command::new("kill")
                    .args(["-9", &pid.to_string()])
                    .status();
            }
        }
    }

    fn open_files() -> usize {
        fs::read_dir("/dev/fd").map_or(0, Iterator::count)
    }

    fn within(what: &str, mut until: impl FnMut() -> bool) {
        let started = Instant::now();
        while !until() {
            assert!(started.elapsed() < Duration::from_secs(10), "{what}");
            thread::sleep(Duration::from_millis(2));
        }
    }

    #[test]
    fn cycles_at_work() {
        let Ok(dir) = std::env::var(CYCLES) else {
            return;
        };
        let dir = std::path::Path::new(&dir);
        let script = dir.join("agent");
        fs::write(
            &script,
            "#!/bin/sh\nsleep 600 &\necho \"$$ $!\" > \"$1.tmp\" && mv \"$1.tmp\" \"$1\"\n\
             printf 'ready\\n'\nread -r line\n",
        )
        .unwrap();
        process::make_executable(&script);
        let mut reap = Reap(Vec::new());
        let mut first = None;
        for cycle in 0..100 {
            let pids = dir.join(format!("pids-{cycle}"));
            let launch = Launch {
                program: script.to_string_lossy().into_owned(),
                args: vec![pids.to_string_lossy().into_owned()],
                cwd: dir.to_path_buf(),
                env: Vec::new(),
            };
            let (pty, events) = Pty::spawn(&launch, GridSize::default(), false).unwrap();
            let mut text = String::new();
            within("the agent never started", || {
                while let Ok(PtyEvent::Output(bytes)) = events.try_recv() {
                    text.push_str(&String::from_utf8_lossy(&bytes));
                }
                text.contains("ready")
            });
            let read = fs::read_to_string(&pids).unwrap();
            let both: Vec<u32> = read
                .split_whitespace()
                .map(|p| p.parse().unwrap())
                .collect();
            reap.0.extend(&both);
            assert!(both.iter().all(|&pid| crate::platform::memory::alive(pid)));
            drop(pty);
            drop(events);
            for pid in both {
                within(&format!("cycle {cycle}: {pid} outlived its sleep"), || {
                    !crate::platform::memory::alive(pid)
                });
            }
            if cycle == 9 {
                // The threads of the last sleep have a moment to end.
                thread::sleep(Duration::from_millis(300));
                first = Some((open_files(), process_memory()));
            }
        }
        thread::sleep(Duration::from_millis(300));
        let (files, memory) = first.unwrap();
        assert!(
            open_files() <= files + 2,
            "{files} open files became {}",
            open_files()
        );
        let (now, then) = (process_memory(), memory);
        assert!(now <= then + (16 << 20), "{then} bytes became {now}");
        reap.0.clear();
    }

    fn process_memory() -> u64 {
        crate::platform::memory::sample(&[]).own.unwrap_or(0)
    }

    #[test]
    fn a_hundred_sleeps_and_wakes_leave_no_process_open_file_or_memory_behind() {
        if !process::RUNS_SCRIPTS {
            return;
        }
        let tmp = tempfile::tempdir().unwrap();
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "pty::tests::cycles_at_work",
                "--nocapture",
                "--test-threads=1",
            ])
            .env(CYCLES, tmp.path())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let started = Instant::now();
        while child.try_wait().unwrap().is_none() {
            if started.elapsed() > Duration::from_secs(300) {
                let _ = child.kill();
                panic!("the cycles never ended");
            }
            thread::sleep(Duration::from_millis(20));
        }
        let out = child.wait_with_output().unwrap();
        let said = String::from_utf8_lossy(&out.stdout);
        assert!(
            out.status.success(),
            "{said}{}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(said.contains("1 passed"), "{said}");
    }
}
