mod app;
mod input;
mod render;
mod tab;
mod theme;
mod ui;

use std::io::{self, Read, Write};
use std::os::fd::AsRawFd;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::mpsc::{RecvTimeoutError, sync_channel};
use std::thread;
use std::time::{Duration, Instant};

use crossterm::event::{
    DisableBracketedPaste, DisableFocusChange, DisableMouseCapture, EnableBracketedPaste,
    EnableFocusChange, EnableMouseCapture,
};
use crossterm::execute;
use crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, SetTitle, disable_raw_mode, enable_raw_mode,
};
use kennel::term::{Colors, Rgb};
use kennel::{launch, paths, state};
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;

use crate::app::{App, Event};

const USAGE: &str = "\
kennel: a sidebar of named tabs for your claude, codex and shell sessions

usage: kennel [DIR]

DIR is where new tabs start (default: the current folder).
Tabs are saved in $XDG_STATE_HOME/kennel and come back after every restart.
Press alt+/ inside kennel for the keys.";

const MAX_BATCH: usize = 512;

// Used when the outer terminal doesn't answer the color query.
const FALLBACK: Colors = Colors {
    fg: Rgb {
        r: 0xd0,
        g: 0xd0,
        b: 0xd0,
    },
    bg: Rgb {
        r: 0x1c,
        g: 0x1c,
        b: 0x1c,
    },
};

fn main() -> ExitCode {
    let mut dir = None;
    for arg in std::env::args().skip(1) {
        match arg.as_str() {
            "-h" | "--help" => {
                println!("{USAGE}");
                return ExitCode::SUCCESS;
            }
            "-V" | "--version" => {
                println!("kennel {}", env!("CARGO_PKG_VERSION"));
                return ExitCode::SUCCESS;
            }
            _ if arg.starts_with('-') => {
                eprintln!("kennel: unknown option {arg}\n\n{USAGE}");
                return ExitCode::FAILURE;
            }
            _ => dir = Some(PathBuf::from(arg)),
        }
    }
    let home = launch::home();
    let default_dir = match dir {
        Some(d) => paths::expand_home(&d.to_string_lossy(), &home),
        None => std::env::current_dir().unwrap_or_else(|_| home.clone()),
    };
    if !default_dir.is_dir() {
        eprintln!("kennel: {} is not a folder", default_dir.display());
        return ExitCode::FAILURE;
    }
    let default_dir = default_dir.canonicalize().unwrap_or(default_dir);

    let state_dir = state::dir();
    let _lock = match state::lock(&state_dir) {
        Ok(Some(lock)) => lock,
        Ok(None) => {
            // kennel-desktop keeps running with its window closed, so the
            // other kennel may be nowhere on screen.
            eprintln!(
                "kennel is already running (kennel-desktop may be running with its window closed: \
                 run kennel-desktop to show it, alt+q there to quit)"
            );
            return ExitCode::FAILURE;
        }
        Err(err) => {
            eprintln!("kennel: could not lock {}: {err}", state_dir.display());
            return ExitCode::FAILURE;
        }
    };

    match run(state_dir, home, default_dir) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("kennel: {err}");
            ExitCode::FAILURE
        }
    }
}

fn run(state_dir: PathBuf, home: PathBuf, default_dir: PathBuf) -> io::Result<()> {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        restore();
        default_hook(info);
    }));

    enable_raw_mode()?;
    let _restore = Restore;
    let (colors, typed) = outer_colors();
    let colors = colors.unwrap_or(FALLBACK);
    let mut out = io::stdout();
    execute!(
        out,
        EnterAlternateScreen,
        EnableMouseCapture,
        EnableBracketedPaste,
        EnableFocusChange
    )?;
    let mut terminal = Terminal::new(CrosstermBackend::new(out))?;
    terminal.clear()?;
    let size = terminal.size()?;

    // Bounded so a child flooding output can't grow kennel's memory; readers
    // simply wait until the main loop catches up.
    let (tx, rx) = sync_channel::<Event>(256);
    let input = tx.clone();
    thread::spawn(move || {
        while let Ok(event) = crossterm::event::read() {
            if input.send(Event::Input(event)).is_err() {
                break;
            }
        }
    });

    let mut app = App::new(
        state_dir,
        home,
        default_dir,
        colors,
        (size.width, size.height),
        tx,
    );
    app.type_ahead(typed);
    let result = event_loop(&mut terminal, &mut app, &rx);
    app.stop_all();
    result
}

// Restores the terminal on every way out of run(), including early `?` returns.
struct Restore;

impl Drop for Restore {
    fn drop(&mut self) {
        restore();
    }
}

fn event_loop(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    app: &mut App,
    rx: &std::sync::mpsc::Receiver<Event>,
) -> io::Result<()> {
    let mut title = String::new();
    loop {
        let now = Instant::now();
        if app.should_draw(now) {
            terminal.draw(|frame| ui::draw(frame, app))?;
            app.drew(now);
            let next = app.window_title();
            if next != title {
                execute!(terminal.backend_mut(), SetTitle(&next))?;
                title = next;
            }
        }
        let first = match app.deadline() {
            Some(at) => match rx.recv_timeout(at.saturating_duration_since(Instant::now())) {
                Ok(event) => Some(event),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return Ok(()),
            },
            None => match rx.recv() {
                Ok(event) => Some(event),
                Err(_) => return Ok(()),
            },
        };
        // Drain what is already queued, but stop now and then so a busy child
        // can't keep the screen from updating.
        for event in first.into_iter().chain(rx.try_iter().take(MAX_BATCH)) {
            handle(app, event);
        }
        app.tick(Instant::now());
        if app.quit {
            return Ok(());
        }
    }
}

fn handle(app: &mut App, event: Event) {
    match event {
        Event::Input(e) => input::handle(app, e),
        Event::Output(run, bytes) => app.output(run, &bytes),
        Event::Exited(run, code) => app.exited(run, code),
        Event::Sessions(list) => app.sessions_loaded(list),
    }
}

fn restore() {
    let _ = execute!(
        io::stdout(),
        DisableFocusChange,
        DisableBracketedPaste,
        DisableMouseCapture,
        LeaveAlternateScreen,
        crossterm::cursor::Show
    );
    let _ = disable_raw_mode();
}

// Children ask kennel for the terminal's colors (codex tints its input box
// with the background), so kennel asks the real terminal once at startup.
// Returns the colors, if the terminal answered, and any keys typed while
// waiting, which belong to the first tab rather than to this query.
fn outer_colors() -> (Option<Colors>, Vec<u8>) {
    let mut out = io::stdout();
    if out
        .write_all(b"\x1b]10;?\x1b\\\x1b]11;?\x1b\\\x1b[c")
        .and_then(|()| out.flush())
        .is_err()
    {
        return (None, Vec::new());
    }
    let mut stdin = io::stdin();
    let fd = stdin.as_raw_fd();
    let deadline = Instant::now() + Duration::from_millis(300);
    let mut raw = Vec::new();
    let mut buf = [0u8; 256];
    loop {
        // The device-attributes answer comes last, so it marks the end of the reply.
        let (replies, _) = split_replies(&raw);
        if replies.ends_with(b"c") || raw.len() > 4096 {
            break;
        }
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() || !readable(fd, left) {
            break;
        }
        match stdin.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => raw.extend_from_slice(&buf[..n]),
        }
    }
    let (replies, typed) = split_replies(&raw);
    let text = String::from_utf8_lossy(&replies);
    let colors = osc_color(&text, "]10;").zip(osc_color(&text, "]11;"));
    (colors.map(|(fg, bg)| Colors { fg, bg }), typed)
}

// Separates the terminal's OSC and device-attribute answers from keystrokes.
fn split_replies(raw: &[u8]) -> (Vec<u8>, Vec<u8>) {
    let (mut replies, mut typed) = (Vec::new(), Vec::new());
    let mut i = 0;
    while i < raw.len() {
        let rest = &raw[i..];
        let end = if rest.starts_with(b"\x1b]") {
            let bel = rest.iter().position(|&b| b == 0x07).map(|p| p + 1);
            let st = rest.windows(2).position(|w| w == b"\x1b\\").map(|p| p + 2);
            bel.into_iter().chain(st).min()
        } else if rest.starts_with(b"\x1b[?") {
            rest.iter()
                .skip(3)
                .position(|&b| (0x40..=0x7e).contains(&b))
                .map(|p| p + 4)
                .filter(|&n| rest[n - 1] == b'c')
        } else {
            None
        };
        match end {
            Some(n) => {
                replies.extend_from_slice(&rest[..n]);
                i += n;
            }
            None => {
                typed.push(raw[i]);
                i += 1;
            }
        }
    }
    (replies, typed)
}

fn readable(fd: i32, timeout: Duration) -> bool {
    let mut pfd = libc::pollfd {
        fd,
        events: libc::POLLIN,
        revents: 0,
    };
    let ms = timeout.as_millis().min(i32::MAX as u128) as i32;
    // SAFETY: pfd is a valid pollfd that outlives the call, and nfds is 1.
    unsafe { libc::poll(&raw mut pfd, 1, ms) > 0 }
}

fn osc_color(text: &str, prefix: &str) -> Option<Rgb> {
    let start = text.find(prefix)? + prefix.len();
    let spec = text[start..].strip_prefix("rgb:")?;
    let end = spec
        .find(|c: char| !(c.is_ascii_hexdigit() || c == '/'))
        .unwrap_or(spec.len());
    let mut parts = spec[..end].split('/').map(channel);
    Some(Rgb {
        r: parts.next()??,
        g: parts.next()??,
        b: parts.next()??,
    })
}

// X11 color specs use 1 to 4 hex digits per channel; keep the top 8 bits.
fn channel(hex: &str) -> Option<u8> {
    let v = u32::from_str_radix(hex, 16).ok()?;
    match hex.len() {
        1 => Some((v * 17) as u8),
        2 => Some(v as u8),
        3 => Some((v >> 4) as u8),
        4 => Some((v >> 8) as u8),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_terminal_color_replies() {
        let reply = "\x1b]10;rgb:cdcd/d6d6/f4f4\x1b\\\x1b]11;rgb:1e/1e/2e\x07\x1b[?62;22c";
        assert_eq!(
            osc_color(reply, "]10;"),
            Some(Rgb {
                r: 0xcd,
                g: 0xd6,
                b: 0xf4
            })
        );
        assert_eq!(
            osc_color(reply, "]11;"),
            Some(Rgb {
                r: 0x1e,
                g: 0x1e,
                b: 0x2e
            })
        );
        assert_eq!(
            osc_color("\x1b]11;rgb:f/0/8\x07", "]11;"),
            Some(Rgb {
                r: 255,
                g: 0,
                b: 136
            })
        );
        assert_eq!(osc_color("\x1b[?62c", "]10;"), None);
    }

    #[test]
    fn keys_typed_during_the_query_are_kept() {
        let raw = b"hi\x1b]10;rgb:cd/d6/f4\x1b\\x\x1b]11;rgb:1e/1e/2e\x07\x1b[?62;22cy";
        let (replies, typed) = split_replies(raw);
        assert_eq!(typed, b"hixy");
        assert!(replies.ends_with(b"c"));
        assert_eq!(split_replies(b"\x1b[A").1, b"\x1b[A");
        assert_eq!(split_replies(b"\x1b]10;rgb:1").1, b"\x1b]10;rgb:1");
    }
}
