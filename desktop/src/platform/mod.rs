//! Everything in the desktop app that depends on the operating system, behind
//! one interface.
//!
//! The rest of the app calls what's re-exported here and never asks which
//! system it runs on. Each system has a folder with one file per concern
//! (`ipc.rs`, `process.rs`, ...), each providing the same items with the same
//! signatures, so a port is a matter of filling those files, and the compiler
//! lists exactly what's still missing. Helpers that Linux and macOS share
//! (process groups, signals, unix sockets) live in `unix.rs`, used only by
//! those two. No `cfg` on the target system belongs anywhere else; the core
//! library has its own `kennel::platform` for what the TUI shares.
//!
//! | concern | Linux | macOS | Windows |
//! |---|---|---|---|
//! | ipc: the doorbell a second launch rings | a unix socket in the state folder | the same | none yet (3c: a named pipe), so with no tray either, closing the window with agents running asks to quit |
//! | process: groups, stopping them, the status line command, a process's folder | process groups, `killpg`, `sh -c` that dies with its parent, `/proc` | the same without dying with the parent (3c), no folder (3b) | the child alone (3b: job objects), `cmd /C` (3c), no folder (3b) |
//! | memory: what a tab's programs use, and whether it is busy | `/proc` | unknown (3b: libproc) | unknown (3b: Toolhelp) |
//! | notify: desktop notifications | the freedesktop server on the session bus | none yet (3e) | none yet (3e) |
//! | clipboard: the primary selection | gpui's | none, by design | none, by design |
//! | window: how the window opens, its menus, its title bar's colors | server-side decorations, `app_id` kennel | the native title bar, the app menu | the native title bar, tinted to the theme through DWM |
//! | input: which Option key is held | not asked | `CGEventSourceFlagsState` | not asked |
//! | fonts: the terminal's font, its fallbacks, emoji | JetBrains Mono, the bundled emoji font | JetBrains Mono else Menlo, Apple Color Emoji | JetBrains Mono else Cascadia Mono else Consolas, Segoe UI Emoji |
//! | env: the environment tabs start with | kennel's own | the login shell's, when opened from Finder or the Dock | kennel's own |
//! | power: staying awake while agents work, hearing the machine wake | logind | not yet (3b: an IOKit power assertion) | not yet (3b: `SetThreadExecutionState`) |
//! | time: the local wall clock | the C library | the C library | the C runtime |
//! | `SYSTEM`: whose default keys and key labels keys.rs uses | `System::Linux` | `System::Mac` | `System::Windows` |
//!
//! "3b" and the like name the port task that fills a gap; until then the
//! gap is the plainest honest fallback (no reading, no notification), never
//! a crash.

#[cfg(any(target_os = "linux", target_os = "macos"))]
mod unix;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
use linux as imp;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
use macos as imp;

#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows as imp;

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
compile_error!(
    "kennel-desktop builds for Linux, macOS and Windows. A port to another system means \
     adding a folder next to linux/ that provides the same items."
);

// The doorbell's transport (see doorbell.rs, which owns the protocol).
//
// - `Stream`, readable and writable through `&Stream`, with
//   `set_read_timeout` and `set_write_timeout`. doorbell.rs counts on them
//   so a silent peer never hangs it, so a system without native timeouts
//   must emulate them (on Windows, a named pipe read overlapped and
//   cancelled with `CancelIoEx`, say). It is `Send` and `Debug`: a quit
//   request carries the caller's stream to the UI thread, which answers it.
// - `address(dir)`: where the kennel holding the lock on `dir` listens. It
//   is also handed to claude tabs as KENNEL_SOCKET.
// - `listen(address)`: clears what a crashed kennel left there and listens,
//   or None. What it returns has `incoming()`, yielding one
//   `io::Result<Stream>` per caller. `close(address)` clears it again on the
//   way out.
// - `connect(address)`: None when nobody listens.
// - `path_bytes` and `path_from_bytes`: how a folder's path crosses the wire.
pub use imp::ipc;

// Child processes and their process groups.
//
// - A group, which `spawn_in_group` returns: a started child and whatever
//   its system needs to stop everything the child starts. It derefs to the
//   `Child`. On unix the
//   group's id is the child's pid, so there is nothing beside it; on Windows
//   it is where the job object the child is assigned to lives. Dropping a
//   group leaves its processes running on unix, which statusline.rs counts
//   on for what your command sends to the background.
// - `spawn_in_group(command) -> io::Result<Group>`: starts the command in a
//   group of its own, so `stop_group` reaches everything it starts.
// - `stop_group(group, grace)`: asks the group to stop, then makes it, once
//   the child is gone or `grace` is up, then reaps the child.
// - `status_line_command(line)`: your own status line command, run the way
//   claude would run it, dying with the bridge. Start it with
//   `spawn_in_group`.
// - `exit_on_cancel()` and `stop_on_cancel(group)`: when claude cancels the
//   bridge, the group is stopped and the bridge exits.
// - `exe_path()`: the running binary, for the command claude runs.
// - `cwd(pid)`: the folder a process is in now, which for a shell is where
//   you cd'd to, so a relative path it printed resolves against that. None
//   where the system won't say, and paths resolve against the tab's folder.
// - `make_executable(path)`, for tests that stand a script in for a program.
pub use imp::process;

// What a tab's programs use, read off the UI thread.
//
// - `sample(roots)`: a `Sample` for (tab id, pid) roots.
// - `alive(pid)`, for tests: whether a process is there and not a zombie.
pub use imp::memory;

// Desktop notifications.
//
// - `Bus`, from `connect(cx)`; `show`, `close`, `signals` and `heard` (which
//   turns a signal into a `Heard`) as in notify.rs, which owns what is said
//   and when. `Bus` is `Clone` and `Send`, since `close` runs on a
//   background thread. Where only the App on the main thread can show a
//   notification (gpui's, on macOS and Windows), `connect` spawns a
//   foreground task with `cx` and `Bus` is a channel to it.
// - `show_with_quit`: `show` with a "quit kennel" button, heard as
//   `Heard::Quit`, where the system's notifications have buttons.
pub use imp::notify;

// The primary selection, which middle click pastes: `read_primary` and
// `write_primary`. Systems without one read None and write nothing.
pub use imp::clipboard;

// The window.
//
// - `window_options(saved_size)`: how it opens.
// - `app_menus(cx)`: the menu bar, where the system has one (the Mac's),
//   with whatever its items need to work. Nothing elsewhere.
// - `match_theme(window, dark, chrome, text)`: a title bar the system draws
//   takes the theme's light or dark and, where it can, its colors.
pub use imp::window;

// Keys as the system reports them: `alt_sides()`, which Alt (Option) keys
// are held as (left, right), or None where the system doesn't say or kennel
// doesn't need to know. terminal/input.rs keeps the rules for every system.
pub use imp::input;

// The terminal's fonts.
//
// - `MONO`: the families to draw the grid in, best first. The first one
//   installed is used, and the last is always there, so a grid never falls
//   back to a sans; a list of one is used as it is.
// - `SYMBOLS`: fallbacks for the symbols claude and codex draw as text.
// - `EMOJI_FAMILY`: the color emoji family, first for wide characters.
// - `BUNDLED`: font files kennel carries and loads at start.
pub use imp::fonts;

// The environment kennel starts tabs with: `adopt_login_environment()`
// copies the login shell's variables into kennel's own, once, before any
// thread starts, where a launch from the desktop doesn't get them.
pub use imp::env;

// Sleep.
//
// - `inhibit()`: a `Lock` that keeps the machine from suspending for as
//   long as it is held, or an `Error` that says why not; `hopeless(error)`
//   when asking again could never work (nothing to ask), so kennel stops.
// - `wakes()`: a stream that yields once each time the machine wakes from
//   sleep, or None where nobody says.
pub use imp::power;

// The local wall clock: `local(unix_seconds) -> Option<LocalTime>`, and
// `to_unix(year, month, day, hour, minute) -> Option<i64>`, where a day past
// the month's end rolls over into the next, as C's mktime does.
pub use imp::time;

// Which system this is, for what keys.rs keeps as plain data for all three:
// the default keys, how a key is written, and the keys the system takes for
// itself. Kept as data there, rather than a table per folder here, so the
// tests on Linux cover the macOS and Windows tables too.
pub use imp::SYSTEM;

// A build runs on one system, so the others are only compared against, and
// built by the tests.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(not(test), allow(dead_code))]
pub enum System {
    Linux,
    Mac,
    Windows,
}

// What the systems' implementations hand back, the same on every system.
// procs.rs and notify.rs re-export them for the rest of the app.

// One tab's program and everything it started.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Reading {
    // In bytes: PSS where the kernel lets us read it, so libraries shared by
    // several processes count once, else RSS.
    pub bytes: Option<u64>,
    // Whether sleeping the tab would kill something still at work: a job
    // its shell runs or has stopped, or a command its agent started.
    pub busy: Option<bool>,
}

#[derive(Debug, Default)]
pub struct Sample {
    // kennel's own process, without the tabs.
    pub own: Option<u64>,
    // (tab id, pid, reading) for each root asked about.
    pub tabs: Vec<(u64, u32, Reading)>,
}

// A moment on the local wall clock, in the machine's time zone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LocalTime {
    pub year: i32,
    // 1 to 12.
    pub month: i32,
    pub day: i32,
    pub hour: i32,
    pub minute: i32,
    // 0 is Sunday.
    pub weekday: i32,
    // 0 is January 1st.
    pub day_of_year: i32,
}

// What the notification server tells kennel. Only Linux hears anything
// until 3e.
#[derive(Debug, PartialEq, Eq)]
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub enum Heard {
    Clicked(u32),
    // The "quit kennel" button on the notification `show_with_quit` showed.
    Quit(u32),
    Closed(u32),
    // The server stopped or started, so the ids kennel holds mean nothing.
    Restarted,
}

// Rules only one system follows, written as plain functions of their inputs
// so the tests on Linux cover them.

// The variables a login shell printed with `env -0` after `marker`: what
// comes before the marker is whatever the shell's startup files printed,
// and a last entry without its NUL was cut short. Names that only describe
// that shell (its folder, its depth, its terminal) are left out, and so is
// anything that isn't UTF-8.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn login_variables(output: &[u8], marker: &str) -> Vec<(String, String)> {
    const SHELLS_OWN: [&str; 9] = [
        "_",
        "PWD",
        "OLDPWD",
        "SHLVL",
        "TERM",
        "TERM_PROGRAM",
        "TERM_PROGRAM_VERSION",
        "COLUMNS",
        "LINES",
    ];
    let marker = marker.as_bytes();
    let Some(at) = output
        .windows(marker.len())
        .rposition(|window| window == marker)
    else {
        return Vec::new();
    };
    let mut entries: Vec<&[u8]> = output[at + marker.len()..].split(|&b| b == 0).collect();
    // The piece after the last NUL is never a whole entry.
    entries.pop();
    entries
        .into_iter()
        .filter_map(|entry| {
            let entry = std::str::from_utf8(entry).ok()?;
            let (name, value) = entry.split_once('=')?;
            (!name.is_empty() && !SHELLS_OWN.contains(&name))
                .then(|| (name.to_string(), value.to_string()))
        })
        .collect()
}

// A color as Windows' COLORREF: 0x00BBGGRR.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn colorref(color: gpui_kit::Rgba) -> u32 {
    let byte = |c: f32| (c.clamp(0., 1.) * 255.).round() as u32;
    byte(color.r) | byte(color.g) << 8 | byte(color.b) << 16
}

#[cfg(test)]
mod tests {
    use super::{colorref, login_variables};

    #[test]
    fn a_login_shells_variables_come_after_its_chatter() {
        let output = b"welcome back\n__K__PATH=/opt/homebrew/bin:/usr/bin\0\
            HOME=/Users/me\0PWD=/Users/me\0SHLVL=2\0EMPTY=\0EQ=a=b\0bad\0=x\0cut";
        assert_eq!(
            login_variables(output, "__K__"),
            [
                ("PATH", "/opt/homebrew/bin:/usr/bin"),
                ("HOME", "/Users/me"),
                ("EMPTY", ""),
                ("EQ", "a=b"),
            ]
            .map(|(n, v)| (n.to_string(), v.to_string()))
        );
        // A startup file that prints the marker itself comes before the
        // real one, which is the last.
        let echoed = b"__K__junk\0__K__A=1\0";
        assert_eq!(
            login_variables(echoed, "__K__"),
            [("A".to_string(), "1".to_string())]
        );
        assert!(login_variables(b"no marker A=1\0", "__K__").is_empty());
        assert!(login_variables(b"__K__A=\xff\0", "__K__").is_empty());
    }

    #[test]
    fn colors_are_written_blue_green_red() {
        let rgba = |r, g, b| gpui_kit::Rgba { r, g, b, a: 1. };
        assert_eq!(colorref(rgba(1., 0., 0.)), 0x0000_00ff);
        assert_eq!(colorref(rgba(0., 1., 0.)), 0x0000_ff00);
        assert_eq!(colorref(rgba(0., 0., 1.)), 0x00ff_0000);
        assert_eq!(colorref(rgba(0.5, 2., -1.)), 0x0000_ff80);
    }
}
