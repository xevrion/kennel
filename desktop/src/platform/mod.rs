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
//! library has its own `kennel::platform` for what it needs.
//!
//! | concern | Linux | macOS | Windows |
//! |---|---|---|---|
//! | ipc: the doorbell a second launch rings, and who rang | a unix socket in the state folder, answering only its user (`SO_PEERCRED`); the caller's parents, KENNEL variables and cgroup from `/proc` | the same, in the per-user temporary folder (confstr, never `$TMPDIR`) when the folder's path is too long for one (`getpeereid`); the caller (`LOCAL_PEERPID`), its parents from libproc, KENNEL variables from `KERN_PROCARGS2`, the process responsible for it | a named pipe for this user and state folder, closed to other machines and users; the caller (`GetNamedPipeClientProcessId`), its parents from Toolhelp, the tab job holding it |
//! | process: groups, stopping them, the status line command, a process's folder, a tab's tree, the user's processes, the files a tab holds open, what a shell tab runs, the ports it listens on, another process's exit | process groups, `killpg`, `sh -c` that dies with its parent, `/proc`, the terminal's hangup, `/proc/PID/fd`, the terminal's foreground group (tpgid) and its leader's `cmdline`, the tree's socket inodes in `/proc/PID/net/tcp` and `tcp6`, a pidfd and an eventfd | the same, dying with the parent through a watcher, libproc, the hangup, libproc and `KERN_PROCARGS2`, `PROC_PIDLISTFDS`, `e_tpgid` and `KERN_PROCARGS2`, `PROC_PIDFDSOCKETINFO`, kqueue's `NOTE_EXIT` and a user event | job objects, Git Bash or PowerShell, the PEB, a job object per tab that ends with it, Toolhelp and the PEB, not read yet, the newest program the shell started in the tab's job and its PEB, `GetExtendedTcpTable`'s listeners owned by the tab's job, the process handle and an event |
//! | console: what runs outside a terminal, and the command line's output | nothing to do | nothing to do | the parent's console for `open`, `quit` and `--help`; claude reaches the status line by name on PATH; npm's codex.cmd gives way to its codex.exe |
//! | memory: what a tab's programs use and their CPU time, whether it is busy, kennel's own CPU time, whether the machine is short of memory | `/proc`, PSS, `getrusage`, `/proc/pressure/memory` and `MemAvailable`, read with each sample | libproc, the physical footprint, `getrusage`, the kernel's memory pressure level and libdispatch's memory pressure source | the tab's job object and Toolhelp, the private working set, `GetProcessTimes`, `GlobalMemoryStatusEx`, read with each sample |
//! | notify: desktop notifications | the freedesktop server on the session bus | gpui's, through UNUserNotificationCenter, from Kennel.app only | gpui's toasts, under kennel's AppUserModelID |
//! | alert: a short sound, unless the system says not to disturb, and the count waiting on you on the app's icon | canberra-gtk-play's "complete" and "message-new-instant", not while the notification server's Inhibited or GNOME's show-banners says so; the launcher entry signal on the session bus | `NSSound` "Glass" and "Ping" (a Focus can't be asked); the Dock tile's badge | `PlaySound`'s "Notification.Default" and "Notification.IM", not in quiet time, a presentation or full screen (`SHQueryUserNotificationState`); the taskbar button flashing, with no number |
//! | clipboard: the primary selection | gpui's | none, by design | none, by design |
//! | window: how the window opens, its menus, its title bar's colors, its frame, dialog button order, a menu line's height, the mini window | server-side decorations, else kennel's own frame and buttons (client_frame.rs), `app_id` kennel, main button last, 28 px menu lines; the mini window an ordinary one the desktop stacks | the traffic lights in kennel's header, the app menu, main button last, 24 px menu lines; the mini window a non-activating pop-up panel on every Space | the native title bar and the window's edge, tinted to the theme through DWM, main button first, 28 px menu lines; the mini window a topmost tool window that clicks don't activate |
//! | window: when scroll bars show (`scroll_bars`) | while the pointer is over a list, as GNOME's overlay ones (not read) | as System Settings › Appearance says | as Settings › Accessibility › Visual effects says |
//! | a11y: the screen reader's view of the terminal (terminal/a11y.rs), the same code everywhere | AccessKit's AT-SPI adapter on the session bus; the terminal is an AT-SPI terminal | AccessKit's NSAccessibility; the terminal is a text area | AccessKit's UI Automation; the terminal is a document with a text pattern |
//! | motion: whether the system asks for less motion, and when that changes | The settings portal's reduced-motion, or GNOME's enable-animations through it, and its SettingChanged | `accessibilityDisplayShouldReduceMotion`, and NSWorkspace's display options notification | `SPI_GETCLIENTAREAANIMATION`, read again when kennel's window comes to the front |
//! | input: which Option key is held | not asked | `CGEventSourceFlagsState` | not asked |
//! | fonts: the terminal's font, its fallbacks, emoji | JetBrains Mono, the bundled emoji font | JetBrains Mono else Menlo, Apple Color Emoji | JetBrains Mono else Cascadia Mono else Consolas, Segoe UI Emoji |
//! | fonts: the interface's sans (`ui_families`) | the desktop's own (`XDG_CURRENT_DESKTOP`: Adwaita Sans or Cantarell on GNOME, Ubuntu Sans on Ubuntu, Noto Sans on KDE), then the common ones | the system font (SF Pro) | the system font (Segoe UI) |
//! | env: the environment tabs start with | kennel's own | the login shell's, when opened from Finder or the Dock | kennel's own |
//! | power: staying awake while agents work, hearing the machine wake, whether the screen is locked, the time since any input | logind, its LockedHint, not read | an IOKit power assertion, IOKit's system power notifications, `CGSessionCopyCurrentDictionary`, `CGEventSourceSecondsSinceLastEventType` | `SetThreadExecutionState`, suspend and resume notifications, not read, not read |
//! | time: the local wall clock, a named zone | the C library, /usr/share/zoneinfo | the C library, /usr/share/zoneinfo | the C runtime, none (read as local) |
//! | files: editors installed as apps, showing a file in its folder | PATH only, the folder | the editors' bundles in `/Applications` and `~/Applications`, `open -R` | PATH only, `explorer /select,` |
//! | `uri_path`: the file an editor's `file:` URI names (lsp.rs) | the path, no other host | the same | a drive (`file:///C:/a`) or a share (`file://host/share`) |
//! | `SYSTEM`: whose default keys and key labels keys.rs uses | `System::Linux` | `System::Mac` | `System::Windows` |
//!
//! "3b" and the like name the port task that fills a gap; until then the
//! gap is the plainest honest fallback (no reading, no notification), never
//! a crash.

use std::path::{Path, PathBuf};
use std::time::Duration;

#[cfg(any(target_os = "linux", target_os = "macos"))]
mod unix;

// Process trees, the busy rules and which PATH a tab's program is found on,
// as plain logic every system's memory and process files share.
mod tree;
// Which TCP ports a tab's processes listen on, from what each system reads
// its own way, as plain logic for the tests on Linux to cover.
mod ports;
pub use ports::shown as shown_ports;
// Notifications through gpui, which macOS and Windows use. Built on Linux
// too, for its tests.
#[cfg_attr(target_os = "linux", allow(dead_code))]
mod gpui_notify;
// The frame and window buttons kennel draws where the compositor leaves
// them to the app, which only happens on Linux. Built everywhere, for its
// tests and since the views ask it which buttons to draw.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
mod client_frame;
// A named time zone from the bytes of its tz database file, which Linux and
// macOS keep in /usr/share/zoneinfo. Built on Windows too, for its tests.
#[cfg_attr(windows, allow(dead_code))]
mod zone;
pub use client_frame::{FrameLook, buttons as client_buttons};
pub use zone::Zone;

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
//   It is `Sync`, and `shutdown(Shutdown)` wakes another thread blocked
//   reading or writing it: an `events` caller is watched by one thread and
//   written to by another.
// - `address(dir)`: where the kennel holding the lock on `dir` listens. It
//   is also handed to claude tabs as KENNEL_SOCKET.
// - `listen(address)`: clears what a crashed kennel left there and listens,
//   or None. What it returns has `incoming()`, yielding one
//   `io::Result<Stream>` per caller. `close(address)` clears it again on the
//   way out.
// - `connect(address)`: None when nobody listens.
// - `same_user(stream)`: whether the other end runs as the user kennel
//   runs as: on a stream the doorbell or the holder accepted, the caller;
//   on one the app connected to the holder, the holder. kennel hears
//   nobody else, before reading a word: a request can quit every tab, open
//   tabs, say what a tab's usage is, and `kennel-desktop tabs` tells what
//   your tabs are doing (api.rs). The holder answers nobody else, since it
//   starts any program it is asked to (holder/serve.rs), and the app tells
//   nobody else a tab's program, environment or keys (holder/client.rs).
// - `caller(stream) -> Option<Caller>`: what the system says of the process
//   that connected (SO_PEERCRED, LOCAL_PEERPID, the pipe's client), read
//   then, for doorbell::judge. None where it won't say who connected. The
//   system's own grouping (`Caller::held`) is measured against kennel as
//   it was when `listen` ran, so `listen` notes that first (Linux: whether
//   kennel's cgroup is its own, and not the terminal's it was started in).
// - `still_there(stream)`: whether the other end is still connected, asked
//   at once without sending or reading anything, for an `events` caller
//   that has closed its sending side (doorbell.rs, send_events).
// - `path_bytes` and `path_from_bytes`: how a folder's path crosses the wire.
// - `private_place(address)`: whether the folder `address` is in is this
//   user's and closed to everyone else, so nobody else can connect to the
//   socket. It says nothing of the folders above: someone who can write to
//   one of those can swap the folder for one of theirs, which only
//   `same_user` on the app's side catches. The holder won't listen
//   anywhere else.
// - Ringing hands the running kennel the right to bring its window to the
//   front, where the system asks for that (Windows).
pub use imp::ipc;

// What runs outside a terminal.
//
// - `attach_parent_console()`: lets what the command line prints reach the
//   terminal it was typed in, for the forms that print and exit. A Windows
//   GUI program has no console of its own. Never for the app that goes on
//   running, or closing that terminal would close kennel.
// - `BRIDGE`: how claude's status line command names kennel (see `Bridge`).
// - `program(name)`: what to start for a CLI kennel runs without a terminal
//   (`codex app-server`): the name as it is, or on Windows the program
//   behind npm's `.cmd` wrapper, whose arguments cmd would read again.
pub use imp::console;

// Child processes and their process groups.
//
// - A group, which `spawn_in_group` returns: a started child and whatever
//   its system needs to stop everything the child starts. It derefs to the
//   `Child`. On unix the
//   group's id is the child's pid, so there is nothing beside it; on Windows
//   it is where the job object the child is assigned to lives. Dropping a
//   group leaves its processes running, which statusline.rs counts on for
//   what your command sends to the background.
// - `spawn_in_group(command) -> io::Result<Group>`: starts the command in a
//   group of its own, so `stop_group` reaches everything it starts. On
//   Windows it also starts it without a console window.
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
// - `open_files(pid)`: the files the processes in the tab whose program runs
//   as `pid` hold open, so a codex tab learns the rollout its own codex
//   writes (launch::codex_held), and the look before a tab wakes learns
//   whether another codex has its rollout open (`wake_holder`). None where
//   they can't be read, and the tab goes by time alone
//   (launch::discover_codex).
// - `listening(roots) -> Vec<Option<Vec<u16>>>`: for each tab whose program
//   runs as one of `roots`, the TCP ports the processes in its tree listen
//   on, in any order and maybe twice (`shown_ports` makes them a row's), or
//   None where the tree can't be read. It reads the tab's processes and
//   the system's socket table, so it runs off the UI thread (ui/ports.rs).
// - `program_path(program, env)`: the full path a tab's program is started
//   by, where the PTY's own search of PATH could pick the wrong file; None
//   leaves the search to it. `env` is the tab's own variables.
// - `hold_tree(pid, program) -> Option<Tree>`: keeps the tab whose program
//   `program` runs as `pid` together, so dropping the `Tree` ends every
//   process still in it. None where closing the terminal reaches them
//   already (the hangup on unix).
// - `foreground(pid) -> Option<Vec<String>>`: the command line of what a
//   shell tab whose program runs as `pid` runs now in its place (`cargo
//   test`, `nvim notes.md`), for terminal/running.rs to name the tab by.
//   None while the shell is at its prompt, and where it can't be read.
//   Asked only after output, never on a timer.
// - `running() -> Option<Vec<Running>>`: the user's own processes, each
//   with what the system lets kennel read of its command line and folder,
//   for `holder` and `wake_holder` to tell whether a session is open
//   somewhere. None where the list itself can't be read.
// - `exit_of(pid) -> Option<Exit>`: the exit of one of those processes, for
//   "Open When It Quits" (ui/when_quits.rs). `Exit::wait() -> Ended`
//   blocks a thread of its own until the process quits, `Exit::stop()` is
//   called or the system's wait fails, with no timer. It holds the process,
//   not its number, so a pid reused later is never mistaken for it. None
//   when it is gone already or the system won't let kennel watch it.
// - `make_executable(path)`, for tests that stand a script in for a program,
//   with `RUNS_SCRIPTS` (whether one can: not on Windows) and
//   `PROGRAM_EXTENSION` (what a program file's name ends with to be found).
// - `in_background(work) -> T`: runs `work` at a lower priority and gives
//   back what it returns, so the copies kept for undo (undo.rs) give way
//   to the agents' own work. The thread that called it is at its usual
//   priority again after, for the next copy a starting tab waits on. Linux
//   lets no one without privileges raise a thread's priority back, so
//   there `work` runs on a short-lived thread of its own.
// - `spawn_detached(command)`, with the `holder` feature only: starts the
//   holder apart from kennel, so it outlives kennel, its terminal and its
//   process group or job (docs/design/survive.md).
pub use imp::process;

// The variable that makes this test binary a stand-in for a program in
// another terminal (stand_in).
#[cfg(test)]
const STAND_IN: &str = "KENNEL_TEST_STAND_IN";

// A process that runs until it is ended, for the tests of process::Exit:
// this test binary again, running only tests::a_stand_in_runs_until_ended,
// so it needs no program that differs by system and runs on Windows too.
#[cfg(test)]
pub fn stand_in() -> std::process::Child {
    use std::process::{Command, Stdio};
    Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "platform::tests::a_stand_in_runs_until_ended"])
        .args(["--test-threads=1", "--quiet"])
        .env(STAND_IN, "1")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap()
}

// How a wait on a process's exit (process::Exit::wait) ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ended {
    Quit,
    // Exit::stop() was called.
    Stopped,
    // The system's wait gave an error: nothing more will be heard.
    Failed,
}

// What a tab's programs use, read off the UI thread.
//
// - `sample(roots)`: a `Sample` for (tab id, pid) roots, with kennel's own
//   memory and the CPU time it has used so far, and whether the machine is
//   short of memory (`mac_tight` and the like below).
// - `tight_signals()`: a stream that yields each time the system says
//   memory got tight, or None where it doesn't say, so kennel looks
//   between its readings without a timer (ui/tight.rs).
// - `METHOD`: what the figures count, in words for the footprint card
//   (ui/footprint.rs) and the table it copies.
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
// - `show_with_quit`: `show` with a "Quit Kennel" button, heard as
//   `Heard::Quit`, where the system's notifications have buttons.
// - `identify(cx)`: tells the system who kennel is, before any window opens.
//   macOS and Windows share gpui_notify.rs.
pub use imp::notify;

// A short sound, and the count of tabs waiting on you on the app's icon
// (notify::say says when the sound plays, ui/badge.rs what the icon counts).
//
// - `chime(chime, bus)`: plays kennel's own sound for a finished turn or
//   for a tab that needs you (Chime::wav), without waiting for it to play,
//   and nothing while the system says not to disturb, where it says so.
//   Where that sound can't play, the system's nearest one does. `bus` is
//   notifications' own, None until connected.
// - `play(chime)`: the same sound, whatever the system says about
//   disturbing, for the settings page's buttons that let you hear it.
// - `show_count(waiting, grew, bus, window)`: shows `waiting` on the icon
//   where the system can; 0 takes it away. `grew` says the count just went
//   up. `window` is kennel's, None while it is closed. Returns false when it
//   could not be said yet (no bus yet on Linux), to be asked again.
// - `SOUND_IS`, `COUNT_IS` and `COUNT_SHOWS`: the settings page's words for
//   them on this system. `COUNT_IS` names the count's switch, since Windows
//   flashes the taskbar button and counts nothing.
pub use imp::alert;

// Which of the two sounds plays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Chime {
    // A turn finished where you weren't looking.
    Done,
    // A tab waits on you, or its turn ended on an error.
    NeedsYou,
}

impl Chime {
    // The sound as a WAV file, carried in the binary: 24 kHz mono 16-bit,
    // the same on every system. scripts/sounds.py makes them.
    pub fn wav(self) -> &'static [u8] {
        match self {
            Chime::Done => include_bytes!("../../assets/sounds/done.wav"),
            Chime::NeedsYou => include_bytes!("../../assets/sounds/needs-you.wav"),
        }
    }
}

// Whether the taskbar button starts flashing (Some(true)), stops
// (Some(false)) or stays as it is: it flashes when one more tab starts
// waiting on you while kennel is behind, so leaving kennel on a waiting tab
// flashes nothing, and stops once none waits. Only Windows flashes
// (windows/alert.rs).
#[cfg_attr(not(windows), allow(dead_code))]
pub fn flash(waiting: usize, grew: bool, front: bool) -> Option<bool> {
    if waiting == 0 {
        return Some(false);
    }
    (grew && !front).then_some(true)
}

// Whether Windows' notification state (SHQueryUserNotificationState) lets
// a sound play: only QUNS_ACCEPTS_NOTIFICATIONS does. Quiet time, a
// presentation, a full screen program, a locked or away screen and a
// Store app in front all say no.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn accepts_notifications(state: i32) -> bool {
    const QUNS_ACCEPTS_NOTIFICATIONS: i32 = 5;
    state == QUNS_ACCEPTS_NOTIFICATIONS
}

// Whether `gsettings get org.gnome.desktop.notifications show-banners`
// printed that GNOME's Do Not Disturb is on.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn banners_off(printed: &str) -> bool {
    printed.trim() == "false"
}

// How long a WAV file plays, from its byte rate and length: the 44 bytes
// of header scripts/sounds.py writes come first.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn wav_length(wav: &[u8]) -> Duration {
    let rate = wav
        .get(28..32)
        .map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
    if rate == 0 {
        return Duration::ZERO;
    }
    Duration::from_secs_f64(wav.len().saturating_sub(44) as f64 / f64::from(rate))
}

// Whether a Linux player that finished played the sound. One that failed
// before the sound's length can't have played all of it, so the next
// player tries; one that ran that long played it and only failed at the
// end, so the next would play it a second time.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn player_played(ok: bool, took: Duration, length: Duration) -> bool {
    ok || took >= length
}

// A chime's WAV as a file in `dir`, for Linux's players, which read a
// file: written once, whole or not at all, and again only when a newer
// kennel carries a different sound. Its path, or None when it can't be
// written.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn sound_file(dir: &Path, chime: Chime) -> Option<PathBuf> {
    let name = match chime {
        Chime::Done => "done.wav",
        Chime::NeedsYou => "needs-you.wav",
    };
    let file = dir.join(name);
    if std::fs::read(&file).is_ok_and(|held| held == chime.wav()) {
        return Some(file);
    }
    std::fs::create_dir_all(dir).ok()?;
    let partial = dir.join(format!(".{name}.{}.partial", std::process::id()));
    std::fs::write(&partial, chime.wav()).ok()?;
    if std::fs::rename(&partial, &file).is_err() {
        let _ = std::fs::remove_file(&partial);
        return None;
    }
    Some(file)
}

// The primary selection, which middle click pastes: `read_primary` and
// `write_primary`. Systems without one read None and write nothing.
pub use imp::clipboard;

// The window.
//
// - `window_options(Place)`: how it opens, where placement.rs says.
// - `mini_options(Place)`: how the mini window (ui/mini.rs) opens: above
//   other apps' windows without taking the keys where the system can do
//   that (a non-activating pop-up panel on macOS, a topmost tool window on
//   Windows), an ordinary window on Linux, where stacking is the desktop's.
// - `keep_up(window)`: whatever the mini window needs once open to stay up
//   while kennel is in the background without taking the keys (the Mac's
//   panel would hide; a click on Windows' would activate it).
// - `reopen_always()`: a click on kennel in the Dock reaches `on_reopen`
//   while the mini window is up too. Nothing elsewhere.
// - `app_menus(cx)`: the menu bar, where the system has one (the Mac's),
//   with whatever its items need to work. Nothing elsewhere.
// - `match_theme(window, TitleBar)`: a title bar the system draws takes the
//   theme's light or dark and, where it can, its colors. Called again when
//   the window comes to the front or goes behind, since the bar's text
//   quiets then.
// - `DOCK_MENU`: whether kennel fills the menu its icon has in the Dock
//   with the tray's items (ui/dock_menu.rs). The Mac only: Windows puts
//   GPUI's dock menu in the taskbar's jump list, where each item starts a
//   new kennel-desktop, and Linux has none.
// - `scroll_bars(cx)`: when scroll bars show, as the system's own lists
//   have them.
// - `PRIMARY_FIRST`: whether a dialog's main button comes before the others
//   in its footer, as on Windows, or last, as on macOS and GNOME.
// - `MENU_LINE`: a menu line's height in pixels, as the system's own menus
//   have it, for 14 px text: 26 on macOS, 28 elsewhere.
// - `title_inset(window)`: the room at the header's left that the system's
//   own window buttons take, in window pixels (the Mac's traffic lights,
//   which sit in kennel's header). Zero where they are elsewhere.
// - `double_click_title(window, position)`: what a double click on the
//   header's empty part does, as one on the system's title bar would.
// - `read_title_clicks(cx)`: reads, off the main thread, the desktop's
//   setting for that where GPUI doesn't (GNOME's, through the settings
//   portal). Nothing elsewhere.
// - `frame(window, FrameLook, content)`: the window's content inside the
//   frame kennel draws where the compositor asks it to (client_frame.rs),
//   or as it is where the system draws one.
// - `margins(window)`: the room that frame leaves on each side for its
//   shadow and resize zones, which the views take off the viewport. Zero
//   where the system draws the frame.
pub use imp::window;

// What a title bar the system draws takes from the theme, as colors so
// this module needs nothing of the views'. All opaque.
// Only Windows' bar takes its colors today; the others ignore them.
#[cfg_attr(not(windows), allow(dead_code))]
#[derive(Clone, Copy, Debug)]
pub struct TitleBar {
    pub dark: bool,
    // The bar itself, in the sidebar's color.
    pub caption: gpui_kit::Hsla,
    // Its text: the theme's, or the muted one while another window is in
    // front, as the system's own bars dim.
    pub text: gpui_kit::Hsla,
    // The window's one-pixel edge, instead of the system's gray or accent.
    pub border: gpui_kit::Hsla,
}

// Motion: whether the system asks apps to keep motion down (reduce motion,
// reduce animation, animation effects off), which gpui's reduce_motion
// carries to every view: springs snap, folds and fades go at once and
// spinners hold still (Workspace::calm, ui/motion.rs).
//
// - `reduced() -> Option<bool>`, async: the setting now, or None where
//   kennel can't tell.
// - `changes() -> Option<Boxed<()>>`, async: a stream that yields each time
//   the setting may have changed, or None where nobody says. Once a run.
pub use imp::motion;

// The system says when the setting changes (motion::changes gave a
// stream), so coming to the front needn't read it again.
static MOTION_FOLLOWED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

// Sets gpui's reduce_motion from the system's setting now, and again each
// time the system says it changed, for as long as kennel runs.
pub fn follow_motion(cx: &mut gpui_kit::App) {
    use futures_lite::StreamExt;
    cx.spawn(async move |cx| {
        if let Some(reduced) = motion::reduced().await {
            cx.update(|cx| cx.set_reduce_motion(reduced));
        }
        let Some(mut changes) = motion::changes().await else {
            return;
        };
        MOTION_FOLLOWED.store(true, std::sync::atomic::Ordering::Relaxed);
        while changes.next().await.is_some() {
            if let Some(reduced) = motion::reduced().await {
                cx.update(|cx| cx.set_reduce_motion(reduced));
            }
        }
    })
    .detach();
}

// The setting read again, as kennel's window comes to the front: where the
// system says nothing of a change (Windows), one made in its settings
// counts from then. Where it does, this reads nothing.
pub fn reread_motion(cx: &mut gpui_kit::App) {
    // Tests set it themselves, whatever this machine is set to.
    if cfg!(test) || MOTION_FOLLOWED.load(std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    cx.spawn(async move |cx| {
        if let Some(reduced) = motion::reduced().await {
            cx.update(|cx| cx.set_reduce_motion(reduced));
        }
    })
    .detach();
}

// Keys as the system reports them: `alt_sides()`, which Alt (Option) keys
// are held as (left, right), or None where the system doesn't say or kennel
// doesn't need to know. terminal/input.rs keeps the rules for every system.
pub use imp::input;

// The terminal's fonts.
//
// - `MONO`: the families to draw the grid in, best first. The first one
//   installed is used, else any installed family that says it is monospace,
//   else the last, so a grid never falls back to a sans. A family chosen in
//   the settings comes before all of them while it is installed.
// - `SYMBOLS`: fallbacks for the symbols claude and codex draw as text.
// - `EMOJI_FAMILY`: the color emoji family, first for wide characters.
// - `BUNDLED`: font files kennel carries and loads at start.
//
// And the interface's: `ui_families() -> Vec<&'static str>`, the sans
// families to set menus, rows and dialogs in, best first. `SYSTEM_UI` there
// is gpui's name for the system's own interface font, which is never in the
// list of installed families; any other name is used only when it is
// installed with real weights (theme::ui_font).
pub use imp::fonts;

// gpui's name for the system's interface font: SF Pro on a Mac, the font
// Windows draws its own windows in. It means nothing on Linux.
pub const SYSTEM_UI: &str = ".SystemUIFont";

// The sans a Linux desktop sets its own windows in, from
// `XDG_CURRENT_DESKTOP` (a colon-separated list such as "ubuntu:GNOME"),
// then the families most distributions have. Adwaita Sans and recent
// Cantarell ship as one variable file, which gpui draws in one weight, so
// theme::ui_font passes over them to the next.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn linux_sans(desktop: Option<&str>) -> Vec<&'static str> {
    let desktop = desktop.unwrap_or("").to_lowercase();
    let names: Vec<&str> = desktop.split(':').collect();
    let mut families: Vec<&'static str> = Vec::new();
    if names.contains(&"ubuntu") {
        families.extend(["Ubuntu Sans", "Ubuntu"]);
    }
    if names.contains(&"gnome") {
        families.extend(["Adwaita Sans", "Cantarell"]);
    }
    if names.contains(&"kde") {
        families.push("Noto Sans");
    }
    for family in [
        "Noto Sans",
        "Inter",
        "Cantarell",
        "Ubuntu Sans",
        "Liberation Sans",
        "DejaVu Sans",
    ] {
        if !families.contains(&family) {
            families.push(family);
        }
    }
    families
}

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
// - `locked()`: whether the screen is locked, or None where kennel can't
//   tell.
// - `idle()`: how long since the last key or pointer input in any app, or
//   None where kennel can't tell. Asked with `locked` when the brakes look,
//   never on a timer (ui/brake.rs, ask_lock).
pub use imp::power;

// The local wall clock: `local(unix_seconds) -> Option<LocalTime>`, and
// `to_unix(year, month, day, hour, minute) -> Option<i64>`, where a day past
// the month's end rolls over into the next, as C's mktime does. And
// `zone(name) -> Option<Zone>`, a named zone such as "America/New_York"
// that an agent printed beside a time, or None where the system keeps no
// tz database (Windows), so the time reads as local.
pub use imp::time;

// Files and folders in the user's other apps.
//
// - `editor_apps() -> Vec<EditorApp>`: the editors installed as apps whose
//   command line program is not on PATH, for open_file.rs to choose from.
//   Empty where editors are found on PATH alone.
// - `reveal(path) -> Option<Command>`: the command that shows `path` in the
//   file manager, picked out in its folder. None where there is no one way
//   to (Linux), and the caller opens the folder it is in instead.
pub use imp::files;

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

// What a button that opens a folder says, in the system's own words, where
// every machine has the same file manager. Linux's differs by desktop, so
// there the button keeps its own words about opening the folder.
pub fn show_folder(system: System) -> Option<&'static str> {
    match system {
        System::Mac => Some("Show in Finder"),
        System::Windows => Some("Open in File Explorer"),
        System::Linux => None,
    }
}

// What a double click on kennel's own title bar does, from GNOME's
// org.gnome.desktop.wm.preferences action-double-click-titlebar where the
// desktop says (Linux), else a zoom.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(dead_code)] // Only Linux reads the setting.
pub enum TitleClick {
    Zoom,
    Minimize,
    // The compositor's window menu, at the pointer.
    Menu,
    Nothing,
}

// GNOME's names for it. Lowering and shading a window are beyond what a
// window can ask its compositor, so those do nothing, like "none" and a
// name kennel doesn't know; GPUI maximizes both ways at once.
#[allow(dead_code)] // Only Linux reads the setting.
pub fn title_click(setting: Option<&str>) -> TitleClick {
    match setting {
        None => TitleClick::Zoom,
        Some("toggle-maximize" | "toggle-maximize-horizontally" | "toggle-maximize-vertically") => {
            TitleClick::Zoom
        }
        Some("minimize") => TitleClick::Minimize,
        Some("menu") => TitleClick::Menu,
        Some(_) => TitleClick::Nothing,
    }
}

// When scroll bars show, as the system's own lists do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(dead_code)] // Each system names only its own.
pub enum ScrollBars {
    Always,
    // While a list scrolls, fading after.
    Scrolling,
    // While the pointer is over a list.
    Hover,
}

impl ScrollBars {
    // The Mac's and Windows' one setting: hide them when idle, or don't.
    #[cfg_attr(target_os = "linux", allow(dead_code))]
    pub fn from_auto_hide(auto_hide: bool) -> ScrollBars {
        if auto_hide {
            ScrollBars::Scrolling
        } else {
            ScrollBars::Always
        }
    }
}

// The keys besides esc that cancel a dialog, a question or a menu: the
// Mac's cmd+. as every Mac dialog takes it. Spelled as keys.json spells
// keys.
pub fn cancel_keys(system: System) -> &'static [&'static str] {
    match system {
        System::Mac => &["cmd+."],
        System::Linux | System::Windows => &[],
    }
}

// What the menu line that shows a file in its folder says. Linux's file
// managers differ by desktop, so there it says what it does.
pub fn show_file(system: System) -> &'static str {
    match system {
        System::Mac => "Show in Finder",
        System::Windows => "Show in File Explorer",
        System::Linux => "Show in Folder",
    }
}

// An editor installed as an app, where a system keeps its apps in folders
// of their own (the Mac's .app bundles), found by `files::editor_apps`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditorApp {
    // The bundle's name, "Visual Studio Code".
    pub name: String,
    // The command that opens a file at a line, with {file}, {line} and {col}
    // still in it; the first word is the program inside the bundle.
    pub words: Vec<String>,
    // The name the same editor's command has on PATH when it is installed
    // there too, which is then used instead.
    pub on_path: &'static str,
}

// The arguments the editors in MAC_EDITORS take, as open_file.rs's KNOWN
// has them for the same programs.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
const VS_CODE: &[&str] = &["-g", "{file}:{line}:{col}"];
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
const AT_LINE: &[&str] = &["{file}:{line}:{col}"];
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
const JETBRAINS: &[&str] = &["--line", "{line}", "--column", "{col}", "{file}"];

// The editors kennel looks for in a Mac's application folders: the bundle,
// its command line program inside, that program's arguments, and its name
// on PATH. In the order a click prefers them when nothing names an editor.
// Xcode comes last, since it is there on many Macs only for its tools.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
const MAC_EDITORS: &[(&str, &str, &[&str], &str)] = &[
    ("Zed.app", "Contents/MacOS/cli", AT_LINE, "zed"),
    ("Zed Preview.app", "Contents/MacOS/cli", AT_LINE, "zed"),
    (
        "Visual Studio Code.app",
        "Contents/Resources/app/bin/code",
        VS_CODE,
        "code",
    ),
    (
        "Visual Studio Code - Insiders.app",
        "Contents/Resources/app/bin/code-insiders",
        VS_CODE,
        "code-insiders",
    ),
    (
        "Cursor.app",
        "Contents/Resources/app/bin/cursor",
        VS_CODE,
        "cursor",
    ),
    (
        "VSCodium.app",
        "Contents/Resources/app/bin/codium",
        VS_CODE,
        "codium",
    ),
    (
        "Windsurf.app",
        "Contents/Resources/app/bin/windsurf",
        VS_CODE,
        "windsurf",
    ),
    (
        "Sublime Text.app",
        "Contents/SharedSupport/bin/subl",
        AT_LINE,
        "subl",
    ),
    (
        "IntelliJ IDEA.app",
        "Contents/MacOS/idea",
        JETBRAINS,
        "idea",
    ),
    (
        "IntelliJ IDEA Ultimate.app",
        "Contents/MacOS/idea",
        JETBRAINS,
        "idea",
    ),
    (
        "IntelliJ IDEA CE.app",
        "Contents/MacOS/idea",
        JETBRAINS,
        "idea",
    ),
    (
        "PyCharm.app",
        "Contents/MacOS/pycharm",
        JETBRAINS,
        "pycharm",
    ),
    (
        "PyCharm CE.app",
        "Contents/MacOS/pycharm",
        JETBRAINS,
        "pycharm",
    ),
    (
        "WebStorm.app",
        "Contents/MacOS/webstorm",
        JETBRAINS,
        "webstorm",
    ),
    (
        "RustRover.app",
        "Contents/MacOS/rustrover",
        JETBRAINS,
        "rustrover",
    ),
    ("GoLand.app", "Contents/MacOS/goland", JETBRAINS, "goland"),
    ("CLion.app", "Contents/MacOS/clion", JETBRAINS, "clion"),
    (
        "PhpStorm.app",
        "Contents/MacOS/phpstorm",
        JETBRAINS,
        "phpstorm",
    ),
    (
        "RubyMine.app",
        "Contents/MacOS/rubymine",
        JETBRAINS,
        "rubymine",
    ),
    ("Rider.app", "Contents/MacOS/rider", JETBRAINS, "rider"),
    (
        "Android Studio.app",
        "Contents/MacOS/studio",
        JETBRAINS,
        "studio",
    ),
    (
        "Xcode.app",
        "Contents/Developer/usr/bin/xed",
        &["--line", "{line}", "{file}"],
        "xed",
    ),
];

// The editors of MAC_EDITORS installed in `folders` (/Applications and
// ~/Applications), first folder first. `is_program` says whether the
// command line program inside a bundle is there to run; a bundle without
// it (an old or broken install) is left out.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) fn mac_editor_apps(
    folders: &[PathBuf],
    is_program: impl Fn(&Path) -> bool,
) -> Vec<EditorApp> {
    let mut found = Vec::new();
    for &(bundle, program, args, on_path) in MAC_EDITORS {
        let Some(path) = folders
            .iter()
            // Joined with macOS's slash, whatever system the tests run on.
            .map(|folder| PathBuf::from(format!("{}/{bundle}/{program}", folder.display())))
            .find(|path| is_program(path))
        else {
            continue;
        };
        let words = std::iter::once(path.to_string_lossy().into_owned())
            .chain(args.iter().map(|a| a.to_string()))
            .collect();
        found.push(EditorApp {
            name: bundle.trim_end_matches(".app").to_string(),
            words,
            on_path,
        });
    }
    found
}

// A Windows path without the `\\?\` that canonicalize puts in front:
// File Explorer opens such a path but doesn't pick the file out in it.
// `\\?\UNC\server\share` is the share `\\server\share`.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub(crate) fn without_verbatim(path: &str) -> String {
    if let Some(share) = path.strip_prefix(r"\\?\UNC\") {
        return format!(r"\\{share}");
    }
    path.strip_prefix(r"\\?\").unwrap_or(path).to_string()
}

// What ctrl+c or a right click in a terminal tab does before the program
// in it hears of it. Windows' own terminals copy a selection with either,
// clearing it, and paste with a right click when nothing is selected, so
// people there press ctrl+c to copy. Elsewhere ctrl+c always interrupts
// and a right click is the program's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Console {
    Copy,
    Paste,
    Program,
}

// ctrl+c, with or without text `selected`. Without one it goes to the
// program everywhere, so claude's turn can still be stopped.
pub fn ctrl_c(system: System, selected: bool) -> Console {
    match (system, selected) {
        (System::Windows, true) => Console::Copy,
        _ => Console::Program,
    }
}

// A right click the program didn't ask for (it isn't reporting the mouse).
pub fn right_click(system: System, selected: bool) -> Console {
    match (system, selected) {
        (System::Windows, true) => Console::Copy,
        (System::Windows, false) => Console::Paste,
        _ => Console::Program,
    }
}

// A key a program reads an image off the clipboard with: what to send, and
// its name for the note a paste shows in other tabs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ImageKey {
    pub bytes: &'static [u8],
    pub name: &'static str,
}

const CTRL_V: ImageKey = ImageKey {
    bytes: b"\x16",
    name: "ctrl+v",
};
const ALT_V: ImageKey = ImageKey {
    bytes: b"\x1bv",
    name: "alt+v",
};

// The key a program presses to read an image off the clipboard itself,
// sent when you paste one (TerminalView::paste), or None when it has none.
// claude takes alt+v on Windows, where terminals keep ctrl+v for pasting
// text, and ctrl+v elsewhere. codex takes ctrl+v on Linux and macOS; on
// Windows ctrl+v reaches it too (kennel pastes with ctrl+shift+v there),
// but whether codex reads an image on it there is not checked yet.
pub fn image_paste_key(provider: kennel::provider::Provider, system: System) -> Option<ImageKey> {
    use kennel::provider::Provider;
    match (provider, system) {
        (Provider::Claude, System::Windows) => Some(ALT_V),
        (Provider::Claude | Provider::Codex, _) => Some(CTRL_V),
        (Provider::Shell, _) => None,
    }
}

// How claude's status line command names `kennel-desktop statusline`.
// A build makes only its own system's, and the tests not always the other.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(dead_code)]
pub enum Bridge {
    // The binary's full path, quoted for sh, with the settings inline on
    // claude's command line: claude runs the command with sh.
    Quoted,
    // The binary's bare name, with its folder on the tab's PATH, and
    // the settings in a file. Claude on Windows runs the command with Git
    // Bash, which eats a path's backslashes, or else PowerShell, which reads
    // a quoted path as a string and not a command; a bare name works in both.
    // A file keeps the JSON's quotes away from npm's claude.cmd, which cmd
    // reads again.
    ByName,
}

// FNV-1a, which stays the same across Rust versions and builds, so two
// kennels of different versions name the same doorbell and the same file.
pub fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, &b| {
        (hash ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    })
}

// The file a `file:` URI from an editor names (lsp.rs), or None for any
// other kind of document.
pub fn uri_path(uri: &str) -> Option<PathBuf> {
    uri_path_on(uri, SYSTEM == System::Windows).map(PathBuf::from)
}

// The same as text, for either kind of system. Windows writes its drive as
// `file:///C:/a` (or `c%3A`) and a share as `file://server/share`; elsewhere
// only `localhost`, or no host, is this machine.
fn uri_path_on(uri: &str, windows: bool) -> Option<String> {
    let rest = uri
        .strip_prefix("file://")
        .or_else(|| uri.strip_prefix("FILE://"))?;
    let rest = rest.split(['?', '#']).next().unwrap_or(rest);
    let (host, path) = rest.split_at(rest.find('/')?);
    let mut bytes = Vec::with_capacity(path.len());
    let mut raw = path.bytes();
    while let Some(b) = raw.next() {
        if b == b'%' {
            let hex = [raw.next()?, raw.next()?];
            bytes.push(u8::from_str_radix(std::str::from_utf8(&hex).ok()?, 16).ok()?);
        } else {
            bytes.push(b);
        }
    }
    let path = String::from_utf8(bytes).ok()?;
    let local = host.is_empty() || host.eq_ignore_ascii_case("localhost");
    if !windows {
        return local.then_some(path);
    }
    let drive = path.as_bytes();
    let path = if !local {
        format!("//{host}{path}")
    } else if drive.len() >= 3
        && drive[0] == b'/'
        && drive[1].is_ascii_alphabetic()
        && drive[2] == b':'
    {
        path[1..].to_string()
    } else {
        path
    };
    Some(path.replace('/', "\\"))
}

// A short name for a state folder, for a doorbell that cannot live inside
// it. Case and the kind of slash don't count, nor a slash at the end, so
// the same folder typed two ways rings the same kennel.
#[cfg_attr(target_os = "linux", allow(dead_code))]
fn state_key(dir: &Path) -> u64 {
    let text = dir.to_string_lossy().replace('\\', "/").to_lowercase();
    fnv1a(text.trim_end_matches('/').as_bytes())
}

// The Windows doorbell: a pipe named for the user and the state folder.
// The user, so another account's kennel never answers; the folder, so a
// kennel run with its own KENNEL_STATE_DIR (a test, say) does not ring the
// one you work in, as on unix where the socket is in the folder.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn pipe_name(user: &str, dir: &Path) -> PathBuf {
    let user = user.replace(['\\', '/'], "-");
    PathBuf::from(format!(r"\\.\pipe\kennel-{user}-{:016x}", state_key(dir)))
}

// What a macOS socket's path may take: sun_path is 104 bytes there, the
// last one for the NUL.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
const MAC_SOCKET_ROOM: usize = 103;

// The macOS doorbell's address (macos/ipc.rs), given the per-user
// temporary folder confstr names (None when it won't say) and the
// environment's TMPDIR. That TMPDIR is never used: it could name a folder
// others can open (`/tmp`), where they could reach the socket or put their
// own in its place, so with no answer from confstr the socket stays in the
// state folder. It is taken here only so a test on any system catches it
// coming back.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) fn mac_address(
    dir: &Path,
    confstr: Option<PathBuf>,
    _env_tmpdir: Option<PathBuf>,
    uid: u32,
) -> PathBuf {
    mac_socket(dir, confstr.as_deref(), uid)
}

// `desktop.sock` in the state folder, as on Linux, unless that path is too
// long for a socket (a deep KENNEL_STATE_DIR), and then one named for the
// user and the folder in `tmp`, which macOS keeps per user and short. If
// even that is too long the folder's path stays, and kennel runs without a
// doorbell rather than somewhere shared.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn mac_socket(dir: &Path, tmp: Option<&Path>, uid: u32) -> PathBuf {
    let inside = dir.join("desktop.sock");
    let fits = |path: &Path| path.as_os_str().len() <= MAC_SOCKET_ROOM;
    if fits(&inside) {
        return inside;
    }
    // has_root, not is_absolute: on Windows, where the tests run too, a
    // macOS path has no drive and so is never absolute.
    tmp.filter(|tmp| tmp.has_root())
        .map(|tmp| tmp.join(format!("kennel-{uid}-{:016x}.sock", state_key(dir))))
        .filter(|path| fits(path))
        .unwrap_or(inside)
}

// The Git Bash claude runs status lines with on Windows: the one
// CLAUDE_CODE_GIT_BASH_PATH names, else the bash.exe that comes with the
// git.exe on PATH (in `Git\cmd`, `Git\bin` or `Git\mingw64\bin`; bash is in
// `Git\bin`), else the one in Program Files. Never a bash.exe found on PATH
// by itself: System32's is WSL's.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn git_bash(
    named: Option<PathBuf>,
    git: Option<PathBuf>,
    program_files: Option<PathBuf>,
    is_file: impl Fn(&Path) -> bool,
) -> Option<PathBuf> {
    let beside_git = git
        .as_deref()
        .and_then(Path::parent)
        .into_iter()
        .flat_map(|dir| dir.ancestors().take(3))
        .map(|dir| dir.join("bin").join("bash.exe"));
    let installed = program_files.map(|dir| dir.join("Git").join("bin").join("bash.exe"));
    named
        .into_iter()
        .chain(beside_git)
        .chain(installed)
        .find(|bash| is_file(bash))
}

// Where npm keeps the native codex.exe that its `codex.cmd` (in `shims`)
// starts through node: in the platform package next to or under
// @openai/codex, or in @openai/codex itself in older releases.
#[cfg_attr(not(windows), allow(dead_code))]
fn npm_codex(shims: &Path, arch: &str) -> Vec<PathBuf> {
    let (triple, package) = match arch {
        "aarch64" => ("aarch64-pc-windows-msvc", "codex-win32-arm64"),
        _ => ("x86_64-pc-windows-msvc", "codex-win32-x64"),
    };
    let modules = shims.join("node_modules").join("@openai");
    let codex = modules.join("codex");
    let platform = [
        codex.join("node_modules").join("@openai").join(package),
        modules.join(package),
        codex.clone(),
    ];
    let mut found: Vec<PathBuf> = platform
        .iter()
        .map(|root| {
            root.join("vendor")
                .join(triple)
                .join("bin")
                .join("codex.exe")
        })
        .collect();
    found.push(
        codex
            .join("vendor")
            .join(triple)
            .join("codex")
            .join("codex.exe"),
    );
    found
}

// What Windows starts for a CLI kennel runs itself: what PATH found (by
// PATHEXT), except that npm's codex.cmd gives way to the codex.exe it would
// start, so codex's arguments reach it as they are and no node runs in
// between. The name as it was when PATH has nothing, so starting it fails
// the usual way.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn windows_program(
    name: &str,
    found: Option<PathBuf>,
    arch: &str,
    is_file: impl Fn(&Path) -> bool,
) -> PathBuf {
    let Some(found) = found else {
        return PathBuf::from(name);
    };
    let has = |ext: &str| {
        found
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case(ext))
    };
    let codex = found
        .file_stem()
        .is_some_and(|stem| stem.eq_ignore_ascii_case("codex"));
    if codex && (has("cmd") || has("bat")) {
        let native = found
            .parent()
            .map(|shims| npm_codex(shims, arch))
            .unwrap_or_default()
            .into_iter()
            .find(|exe| is_file(exe));
        if let Some(native) = native {
            return native;
        }
    }
    found
}

// Where one of the command line's outputs goes on Windows, by its handle's
// file type.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) enum Output {
    File,
    Pipe,
    // No handle, a console, or anything else.
    Other,
}

// Which of stdout and stderr the command line points at the parent's
// console: each one a shell didn't redirect to a file or a pipe. A GUI
// program started from a console gets no handle for those, or a console
// handle it can't write to until it attaches.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn to_console(outputs: [Output; 2]) -> [bool; 2] {
    outputs.map(|output| !matches!(output, Output::File | Output::Pipe))
}

// What the systems' implementations hand back, the same on every system.
// procs.rs and notify.rs re-export them for the rest of the app.

// One tab's program and everything it started.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Reading {
    // In bytes: PSS where the kernel lets us read it, so libraries shared by
    // several processes count once, else RSS. On macOS the physical
    // footprint, on Windows the private working set (see tree.rs).
    pub bytes: Option<u64>,
    // The CPU time its processes have used since each started, user and
    // system together. A process that ended takes its time with it, so the
    // total can go down between readings (runaway.rs skips those).
    pub cpu: Option<std::time::Duration>,
    // Whether sleeping the tab would kill something still at work: a job
    // its shell runs or has stopped, or a command its agent started.
    pub busy: Option<bool>,
    // Which processes the tree held, as a hash (tree::fingerprint), so a
    // program started or ended since the last reading shows (ui/ports.rs).
    pub procs: Option<u64>,
}

#[derive(Debug, Default)]
pub struct Sample {
    // kennel's own process, without the tabs.
    pub own: Option<u64>,
    // The CPU time kennel's own process has used since it started, user and
    // system together. Two of them make the share of a core it used between
    // them (ui/footprint.rs).
    pub cpu: Option<std::time::Duration>,
    // (tab id, pid, reading) for each root asked about.
    pub tabs: Vec<(u64, u32, Reading)>,
    // Whether the machine as a whole is short of memory now, or None where
    // the system didn't say (ui/tight.rs).
    pub tight: Option<bool>,
}

// What counts as short of memory on each system, as plain logic so the
// Linux tests cover all three. Each memory.rs reads the numbers.

// macOS: the kernel's own memory pressure level
// (kern.memorystatus_vm_pressure_level), 1 normal, 2 warning, 4 critical:
// the red of Activity Monitor's memory pressure graph. Only critical
// counts: a Mac with little memory can sit at warning for hours while it
// compresses and swaps without trouble.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn mac_tight(level: i64) -> Option<bool> {
    match level {
        1 | 2 => Some(false),
        4 => Some(true),
        _ => None,
    }
}

// Linux: /proc/pressure/memory, where the kernel has it, says how much of
// the last ten seconds programs spent waiting for memory. Every program
// held up 5% of the time ("full"), or some for 20% ("some"), is a machine
// that has started to thrash. Without it, or as well, MemAvailable under a
// twentieth of MemTotal in /proc/meminfo.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn linux_tight(psi: Option<&str>, meminfo: Option<&str>) -> Option<bool> {
    let avg10 = |kind: &str| {
        let line = psi?.lines().find(|l| l.starts_with(kind))?;
        let value = line
            .split_whitespace()
            .find_map(|f| f.strip_prefix("avg10="))?;
        value.parse::<f64>().ok()
    };
    let stalled = match (avg10("some"), avg10("full")) {
        (None, None) => None,
        (some, full) => Some(some.unwrap_or(0.) >= 20. || full.unwrap_or(0.) >= 5.),
    };
    let kb = |key: &str| {
        let line = meminfo?.lines().find_map(|l| l.strip_prefix(key))?;
        line.split_whitespace().next()?.parse::<u64>().ok()
    };
    let low = match (kb("MemAvailable:"), kb("MemTotal:")) {
        (Some(free), Some(total)) => windows_tight(free, total),
        _ => None,
    };
    match (stalled, low) {
        (None, None) => None,
        (a, b) => Some(a == Some(true) || b == Some(true)),
    }
}

// Windows: GlobalMemoryStatusEx's available physical memory under a
// twentieth of all of it, what Task Manager shows as 95% in use. Linux
// uses the same rule on its MemAvailable.
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub fn windows_tight(available: u64, total: u64) -> Option<bool> {
    (total > 0).then(|| available.saturating_mul(20) < total)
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

// What the notification server tells kennel. gpui says only what was
// clicked, so on macOS and Windows nothing is heard as closed or restarted.
#[derive(Debug, PartialEq, Eq)]
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub enum Heard {
    Clicked(u32),
    // The "Quit Kennel" button on the notification `show_with_quit` showed.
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

// One of the user's processes, as `process::running()` reads it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Running {
    pub pid: u32,
    pub ppid: u32,
    // The name the system keeps for it: comm on unix, the exe's file name
    // on Windows.
    pub name: String,
    // Its command line, None where it can't be read.
    pub args: Option<Vec<String>>,
    // The folder it is in now, None where it can't be read.
    pub cwd: Option<PathBuf>,
}

// What the system lets kennel learn of the process that rang the doorbell,
// for doorbell::judge to tell a program in one of kennel's tabs from you in
// a terminal of your own (`ipc::peer_pid` and `process::caller`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Caller {
    pub pid: u32,
    // The process was there to be looked at. A caller gone by then could
    // have been anything, so it counts as a tab's.
    pub seen: bool,
    // Its parent, that one's parent and so on, as far as they can be read.
    pub ancestors: Vec<u32>,
    // The KENNEL variables it started with (kennel_vars), where the system
    // lets kennel read another process's environment: Linux and macOS.
    pub env: Vec<(String, String)>,
    // The system itself keeps it with kennel's tabs, however it was started
    // and whatever its parents did: on macOS kennel is the process
    // responsible for it, on Linux it is in the cgroup kennel has to itself,
    // on Windows in a tab's job object.
    pub held: bool,
    // The program of the tab whose job holds it, where that says (Windows).
    pub tab_root: Option<u32>,
}

// The most parents a caller's line is followed through, past any real
// process tree's depth.
const MOST_ANCESTORS: usize = 128;

// A process's parents in order, from `parent`, which says a process's
// parent or None where it can't be read. Ends at the first process, at one
// already seen (a pid reused into a loop) or after MOST_ANCESTORS.
pub(crate) fn ancestors(pid: u32, parent: impl Fn(u32) -> Option<u32>) -> Vec<u32> {
    let mut line = Vec::new();
    let mut at = pid;
    while line.len() < MOST_ANCESTORS {
        let Some(up) = parent(at).filter(|&up| up != 0 && up != at && up != pid) else {
            break;
        };
        if line.contains(&up) {
            break;
        }
        line.push(up);
        at = up;
    }
    line
}

// The variables kennel sets on its tabs, and only those: KENNEL_STATE_DIR,
// KENNEL_JOBS and the like are yours to set in a terminal of your own, and
// a caller that has one is still you.
pub(crate) const TAB_VARS: [&str; 4] =
    ["KENNEL", "KENNEL_TAB", "KENNEL_TAB_TOKEN", "KENNEL_SOCKET"];

// The variables kennel sets on its tabs (TAB_VARS), out of a process's
// environment as its NAME=VALUE entries. Nothing else of it is kept.
#[cfg_attr(windows, allow(dead_code))]
pub(crate) fn kennel_vars<'a>(entries: impl Iterator<Item = &'a [u8]>) -> Vec<(String, String)> {
    entries
        .filter(|entry| entry.starts_with(b"KENNEL"))
        .filter_map(|entry| {
            let entry = std::str::from_utf8(entry).ok()?;
            let (name, value) = entry.split_once('=')?;
            TAB_VARS
                .contains(&name)
                .then(|| (name.to_string(), value.to_string()))
        })
        .collect()
}

// The cgroup a Linux kennel has to itself, from /proc/self/cgroup and its
// parent's, read as it starts: its own when its parent is in another one
// (a desktop that starts each app in a scope of its own), else None, since
// a kennel started from a terminal shares the terminal's cgroup with
// everything else run there.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(crate) fn own_cgroup(own: Option<&str>, parent: Option<&str>) -> Option<String> {
    let own = own.filter(|own| !own.trim().is_empty())?;
    (parent != Some(own)).then(|| own.to_string())
}

// The environment `KERN_PROCARGS2` holds on macOS after the command line
// (mac_args), as its entries.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) fn mac_env(buf: &[u8]) -> Vec<&[u8]> {
    let Some(count) = buf
        .get(..4)
        .and_then(|b| usize::try_from(i32::from_ne_bytes(b.try_into().ok()?)).ok())
    else {
        return Vec::new();
    };
    let rest = &buf[4..];
    let Some(path_end) = rest.iter().position(|&b| b == 0) else {
        return Vec::new();
    };
    let Some(start) = rest[path_end..].iter().position(|&b| b != 0) else {
        return Vec::new();
    };
    // The arguments, then the environment until an empty entry.
    rest[path_end + start..]
        .split(|&b| b == 0)
        .skip(count)
        .take_while(|entry| !entry.is_empty())
        .collect()
}

// What the processes say about who has a session open (ui/elsewhere.rs).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Holder {
    // A claude or codex whose command line names the session.
    Named(Holding),
    // One in the session's folder whose command line doesn't name it: it
    // may have the session open whatever id its command line gives, since
    // claude's /clear, /resume and --fork-session and codex's /new and
    // /resume move to another session without changing it.
    Folder(Holding),
    // One in another folder whose /resume can reach the session all the
    // same: any codex, whose /resume can offer every folder's sessions, and
    // a claude in another worktree of the session's Git repository.
    Reach(Holding),
    // Something that may be one but can't be read well enough to tell, or
    // no list at all. `maybe` is the process when there is just one.
    Unsure { maybe: Option<Holding> },
    // Nothing that could be.
    Free,
}

// The process that has, or may have, a session open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Holding {
    pub pid: u32,
    // When it runs in one of kennel's own tabs, that tab's first process
    // (the one kennel started), which says which tab.
    pub tab: Option<u32>,
    // The program it runs in, as the system names it: the first of its
    // parents that isn't a shell or the agent's own launcher, like a
    // terminal, a terminal multiplexer or an editor. None when the parents
    // run out first.
    pub terminal: Option<String>,
    // The folder it runs in, where that could be read.
    pub cwd: Option<PathBuf>,
    // Its command line takes the folder's newest session (`claude
    // --continue`, `codex resume --last`) rather than naming one.
    pub newest: bool,
}

// kennel's own process and what it knows of its tabs, for `holder`.
#[derive(Clone, Debug, Default)]
pub struct OwnTabs {
    pub kennel: u32,
    // A tab's first process (the one kennel started), and the session the
    // tab's claude last reported from its status line, since that process
    // started. Tabs that report nothing aren't here.
    pub on: std::collections::HashMap<u32, String>,
    // The tabs in `on` whose report came well after anything was last
    // typed into them. Only /resume, which takes keys, moves claude onto a
    // session it had before, so such a tab is still on the one it reported.
    pub settled: std::collections::HashSet<u32>,
    // Every running tab's first process, reporting or not, for
    // `wake_holder` to tell a tab from something else under kennel: where
    // a parent's id outlives it (Windows), a stranger can seem to be.
    pub firsts: std::collections::HashSet<u32>,
}

// How sure a process is to have the session, best first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
    Named,
    Folder,
    Reach,
    Unreadable,
}

// What sits between a terminal and the claude or codex it runs, and what
// starts the terminals themselves.
const BETWEEN: [&str; 23] = [
    "sh",
    "bash",
    "zsh",
    "fish",
    "dash",
    "ksh",
    "tcsh",
    "csh",
    "nu",
    "pwsh",
    "powershell",
    "cmd",
    "login",
    "sudo",
    "env",
    "npm",
    "npx",
    "claude",
    "codex",
    "conhost",
    "openconsole",
    "systemd",
    "explorer",
];

// The programs claude and codex run under when started from a script.
const SCRIPT_RUNTIMES: [&str; 3] = ["node", "bun", "deno"];

// A program's file name, lowercase, without its folder or the extensions
// a launcher or script has.
fn program_stem(path: &str) -> String {
    let name = path
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(path)
        .to_lowercase();
    [".exe", ".cmd", ".js", ".mjs", ".cjs"]
        .iter()
        .find_map(|ext| name.strip_suffix(ext))
        .map_or(name.clone(), str::to_string)
}

// Whether a name the system gives a process may be a claude or codex,
// which on Windows is worth reading its command line for.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn may_run_agent(name: &str) -> bool {
    let stem = program_stem(name);
    stem == "claude" || stem == "codex" || SCRIPT_RUNTIMES.contains(&stem.as_str())
}

// Whether `p` runs `program` (claude or codex); None when it may and its
// command line can't be read to tell. npm's claude is node running
// @anthropic-ai/claude-code/cli.js, its codex node running
// @openai/codex/bin/codex.js; a native claude is claude/versions/<version>,
// started as `claude`; claude names its process `claude` once it runs.
fn runs(p: &Running, program: &str) -> Option<bool> {
    if program_stem(&p.name) == program {
        return Some(true);
    }
    let runtime = |path: &str| SCRIPT_RUNTIMES.contains(&program_stem(path).as_str());
    let Some(args) = &p.args else {
        return if runtime(&p.name) { None } else { Some(false) };
    };
    let in_folder_named = |path: &str| {
        let code = format!("{program}-code");
        path.split(['/', '\\']).any(|part| {
            let part = part.to_lowercase();
            part == program || part == code
        })
    };
    let names = |path: &str| program_stem(path) == program || in_folder_named(path);
    Some(match args.first() {
        Some(first) if runtime(first) => args.get(1).is_some_and(|script| names(script)),
        Some(first) => names(first),
        None => false,
    })
}

// Who has `session` open among `running`, for a claude or codex
// (`program`) that started in `folder`. A process under `tabs.kennel` runs
// in a tab; a claude tab's own claude that reports the session has it, and
// one that reports another, with nothing typed into it since (`settled`),
// hasn't. Any other report clears nothing: it may be older than a /resume,
// so that claude may have this one all the same, and the claudes and
// codexes a tab's agent starts report nothing. `same` says
// whether two folders are one (kennel::platform::same_path, which on
// Windows ignores case and the slashes), and `reaches` whether a claude in another folder may list the
// session in its /resume all the same (another worktree of its
// repository). Anything kennel can't read counts against opening, never
// for it, and so does any id a command line names: the session may have
// changed since it started. Of several, the one named is the surest, and
// a program outside kennel comes before a tab of the same kind, since a
// tab can't hide a terminal you would have to go and quit.
pub fn holder(
    running: Option<&[Running]>,
    tabs: &OwnTabs,
    program: &str,
    session: &str,
    folder: &Path,
    same: impl Fn(&Path, &Path) -> bool,
    reaches: impl Fn(&Path) -> bool,
) -> Holder {
    let Some(running) = running else {
        return Holder::Unsure { maybe: None };
    };
    let own = tabs.kennel;
    let by_pid: std::collections::HashMap<u32, &Running> =
        running.iter().map(|p| (p.pid, p)).collect();
    // The tab's first process, if `pid` runs in a tab.
    let tab_of = |pid: u32| {
        by_pid
            .get(&pid)
            .into_iter()
            .copied()
            .chain(parents(&by_pid, pid))
            .find(|p| p.ppid == own)
            .map(|p| p.pid)
    };
    let holding = |p: &Running| Holding {
        pid: p.pid,
        tab: tab_of(p.pid),
        terminal: terminal_of(&by_pid, own, p.pid),
        cwd: p.cwd.clone(),
        newest: false,
    };
    // The session `p`'s tab reports, if `p` is the claude that reports it:
    // the tab's agent, the first claude down from the tab's first process,
    // not one that agent started (from its Bash tool, say).
    let reported = |p: &Running| -> Option<(u32, &String)> {
        if program != "claude" {
            return None;
        }
        let tab = tab_of(p.pid)?;
        let outermost = parents(&by_pid, p.pid)
            .take_while(|q| q.pid != own)
            .all(|q| runs(q, program) == Some(false));
        if !outermost {
            return None;
        }
        tabs.on.get(&tab).map(|on| (tab, on))
    };
    let mut found: Vec<(Kind, Holding)> = Vec::new();
    for p in running.iter().filter(|p| p.pid != own) {
        let runs = runs(p, program);
        if runs == Some(false) || shared_server(p) {
            continue;
        }
        if runs == Some(true)
            && let Some((tab, on)) = reported(p)
        {
            if on == session {
                found.push((Kind::Named, holding(p)));
                continue;
            }
            if tabs.settled.contains(&tab) {
                continue;
            }
        }
        let kind = match runs {
            None => Kind::Unreadable,
            _ => match kind_of(p, program, session, folder, &same, &reaches) {
                Some(kind) => kind,
                None => continue,
            },
        };
        let newest = kind == Kind::Folder && takes_newest(p, program);
        found.push((
            kind,
            Holding {
                newest,
                ..holding(p)
            },
        ));
    }
    // npm's codex is node running codex.js, which runs the native codex
    // with the same arguments and quits once it has: of two found that are
    // one inside the other, the outer one comes first, so a wait for it to
    // quit (ui/when_quits.rs) ends only once both have. The system lists
    // them in any order (macOS newest first).
    let pids: std::collections::HashSet<u32> = found.iter().map(|(_, h)| h.pid).collect();
    let inner = |pid: u32| parents(&by_pid, pid).any(|q| pids.contains(&q.pid));
    let rank = |(kind, h): &(Kind, Holding)| match kind {
        // A tab that has it comes first: it stays there, whatever else may.
        Kind::Named => (Kind::Named, h.tab.is_none(), inner(h.pid)),
        kind => (*kind, h.tab.is_some(), inner(h.pid)),
    };
    found.sort_by_key(rank);
    let unreadable = found
        .iter()
        .filter(|(kind, _)| *kind == Kind::Unreadable)
        .count();
    match found.into_iter().next() {
        None => Holder::Free,
        Some((Kind::Named, h)) => Holder::Named(h),
        Some((Kind::Folder, h)) => Holder::Folder(h),
        Some((Kind::Reach, h)) => Holder::Reach(h),
        Some((Kind::Unreadable, _)) if unreadable > 1 => Holder::Unsure { maybe: None },
        Some((Kind::Unreadable, h)) => Holder::Unsure { maybe: Some(h) },
    }
}

// codex's shared server (`codex app-server --managed-daemon`, from 0.157,
// src/launch.rs codex_served), started apart from any terminal. It writes
// the rollouts of every codex the account runs, but it opens a session
// only for one of them, a codex `holder` sees for itself, and it runs
// until the account goes idle, so it never counts as having the session.
fn shared_server(p: &Running) -> bool {
    let args = p.args.as_deref().unwrap_or_default();
    args.iter().any(|a| a == "app-server") && args.iter().any(|a| a == "--managed-daemon")
}

// How a claude or codex may have the session, None when it can't: its
// command line names it, it runs in its folder, or its /resume can reach
// it from another one. Without a command line, one elsewhere may have been
// given the id where kennel can't see it.
fn kind_of(
    p: &Running,
    program: &str,
    session: &str,
    folder: &Path,
    same: impl Fn(&Path, &Path) -> bool,
    reaches: impl Fn(&Path) -> bool,
) -> Option<Kind> {
    let named = p
        .args
        .as_ref()
        .is_some_and(|args| args.iter().any(|arg| arg.contains(session)));
    if named {
        return Some(Kind::Named);
    }
    match &p.cwd {
        Some(cwd) if same(folder, cwd) => Some(Kind::Folder),
        Some(_) if p.args.is_none() => Some(Kind::Unreadable),
        Some(_) if program == "codex" => Some(Kind::Reach),
        Some(cwd) if reaches(cwd) => Some(Kind::Reach),
        Some(_) => None,
        None => Some(Kind::Unreadable),
    }
}

// The program `pid` runs in (Holding::terminal), from its parents.
fn terminal_of(
    by_pid: &std::collections::HashMap<u32, &Running>,
    own: u32,
    pid: u32,
) -> Option<String> {
    parents(by_pid, pid)
        .take_while(|p| p.pid != own && p.ppid != 0)
        .find(|p| {
            let stem = program_stem(&p.name);
            !BETWEEN.contains(&stem.as_str()) && !SCRIPT_RUNTIMES.contains(&stem.as_str())
        })
        .map(|p| p.name.strip_suffix(".exe").unwrap_or(&p.name).to_string())
}

// The session a sleeping tab is about to wake on, for `wake_holder`.
pub struct Waking<'a> {
    // claude or codex.
    pub program: &'a str,
    // The ids its command line may name: the tab's, and for claude the one
    // it will write to when that is another (launch::claude_writes).
    pub ids: &'a [String],
    pub folder: &'a Path,
    // Its transcript was written since the tab last ran (or since kennel
    // started, for one that hasn't run in this run): something else is at
    // work on it.
    pub written: bool,
    // The tab's own first process when it last ran in this run, which may
    // still be on its way out after a sleep.
    pub was: Option<u32>,
}

// Whether `p` is kennel's codex usage probe (usage::ask_codex), from the
// command line it is started with.
fn usage_probe(p: &Running) -> bool {
    p.args.as_ref().is_some_and(|args| {
        args.iter().any(|a| a == "app-server") && args.iter().any(|a| a == "features.plugins=false")
    })
}

// Whether `p`'s command line takes its folder's newest session rather than
// naming one: `claude --continue`, `codex resume --last`.
fn takes_newest(p: &Running, program: &str) -> bool {
    let flags: &[&str] = match program {
        "codex" => &["--last"],
        _ => &["-c", "--continue"],
    };
    p.args
        .as_ref()
        .is_some_and(|args| args.iter().any(|a| flags.contains(&a.as_str())))
}

// Who else may have the session a sleeping tab wakes on (ui/wake_look.rs).
// Unlike `holder`, for a session no tab has, the session is the tab's, so
// only firm signs count, and a wake asks only on one:
// - Of kennel's own processes, only the tab's own last program (`was`),
//   still dying after a sleep, and its codex usage probe never count.
//   Another tab whose claude reports the session (`tabs.on`) has it, and
//   that tab shows instead; a claude tab settled on another session
//   (`tabs.settled`) hasn't it. Anything else in a tab, as a claude you
//   typed into a shell tab, goes by the rules below, as that tab's
//   (`firsts`) or, under kennel but in no tab it knows, as a stranger's.
// - A claude or codex whose command line names the session has it.
// - One that may have moved onto it without its command line saying so
//   (claude's /resume, codex's /resume or a codex app-server) counts only
//   once the transcript was written since the tab last ran, or, for codex,
//   while it holds the rollout open (`holds`: Some(true) or Some(false)
//   where its open files can be read, None where not). Open files that say
//   it hasn't the rollout clear it only while nothing was written: a read
//   that failed comes back empty. A claude counts that way only in the
//   session's folder or another worktree of its repository (`reaches`);
//   `claude --continue` there counts at once, as it takes the folder's
//   newest session, and so does `codex resume --last` where its open
//   files can't be read.
// - One kennel can't read counts only once the transcript was written.
// A `codex app-server` (an editor's, or one started with `--listen`) holds
// the rollouts its clients have open, the tab's own last one among them,
// so holding it counts only once it was written too. The account's shared
// server (`--managed-daemon`, shared_server) never counts, as in `holder`.
// A claude in the folder that resumed the session and has written nothing
// since the tab ran isn't counted: that would ask about every claude in
// the folder each time (TODO.md).
pub fn wake_holder(
    running: Option<&[Running]>,
    tabs: &OwnTabs,
    waking: &Waking,
    same: impl Fn(&Path, &Path) -> bool,
    reaches: impl Fn(&Path) -> bool,
    holds: impl Fn(u32) -> Option<bool>,
) -> Holder {
    let ids = waking.ids;
    if let Some((&first, _)) = tabs.on.iter().find(|(_, on)| ids.contains(on)) {
        return Holder::Named(Holding {
            pid: first,
            tab: Some(first),
            terminal: None,
            cwd: None,
            newest: false,
        });
    }
    let Some(running) = running else {
        return match waking.written {
            true => Holder::Unsure { maybe: None },
            false => Holder::Free,
        };
    };
    let (own, program, written) = (tabs.kennel, waking.program, waking.written);
    let by_pid: std::collections::HashMap<u32, &Running> =
        running.iter().map(|p| (p.pid, p)).collect();
    // The process kennel started that `p` runs under, if any.
    let top = |p: &Running| {
        std::iter::once(p)
            .chain(parents(&by_pid, p.pid))
            .find(|q| q.ppid == own)
            .map(|q| (q.pid, usage_probe(q)))
    };
    let has = |p: &Running, flags: &[&str]| {
        p.args
            .as_ref()
            .is_some_and(|args| args.iter().any(|a| flags.contains(&a.as_str())))
    };
    let mut found: Vec<(Kind, Holding)> = Vec::new();
    for p in running.iter().filter(|p| p.pid != own) {
        let is = runs(p, program);
        if is == Some(false) || shared_server(p) {
            continue;
        }
        // Once another tab has the dying program's pid, it is that tab's.
        let top = top(p);
        let dying = |first| Some(first) == waking.was && !tabs.firsts.contains(&first);
        if top.is_some_and(|(first, probe)| probe || dying(first)) {
            continue;
        }
        let tab = top
            .map(|(first, _)| first)
            .filter(|first| tabs.firsts.contains(first));
        // The tab's own claude, not one its agent started, settled on
        // another session.
        let agent = || {
            parents(&by_pid, p.pid)
                .take_while(|q| q.pid != own)
                .all(|q| runs(q, program) == Some(false))
        };
        if program == "claude"
            && is == Some(true)
            && tab.is_some_and(|first| tabs.settled.contains(&first))
            && agent()
        {
            continue;
        }
        let named = p.args.as_ref().is_some_and(|args| {
            args.iter()
                .any(|a| ids.iter().any(|id| a.contains(id.as_str())))
        });
        let here = p.cwd.as_deref().is_some_and(|cwd| same(waking.folder, cwd));
        let newest = here && takes_newest(p, program);
        let kind = match (&p.cwd, is) {
            _ if named => Some(Kind::Named),
            (None, _) | (_, None) => written.then_some(Kind::Unreadable),
            _ if program == "codex" => {
                let server = has(p, &["app-server"]);
                let near = if here { Kind::Folder } else { Kind::Reach };
                match holds(p.pid) {
                    Some(true) if !server || written => Some(Kind::Named),
                    Some(_) if !written => None,
                    Some(_) => Some(near),
                    None if newest => Some(Kind::Folder),
                    None => written.then_some(near),
                }
            }
            _ if newest => Some(Kind::Folder),
            _ if here => written.then_some(Kind::Folder),
            (Some(cwd), _) if reaches(cwd) => written.then_some(Kind::Reach),
            _ => None,
        };
        let Some(kind) = kind else { continue };
        let holding = Holding {
            pid: p.pid,
            tab,
            terminal: terminal_of(&by_pid, own, p.pid),
            cwd: p.cwd.clone(),
            newest: newest && kind == Kind::Folder,
        };
        found.push((kind, holding));
    }
    // As in `holder`: a tab that names it comes first, since it stays
    // there whatever else may; otherwise one outside kennel, which you
    // would have to go and quit.
    let rank = |(kind, h): &(Kind, Holding)| match kind {
        Kind::Named => (Kind::Named, h.tab.is_none()),
        kind => (*kind, h.tab.is_some()),
    };
    found.sort_by_key(rank);
    let unreadable = found
        .iter()
        .filter(|(kind, _)| *kind == Kind::Unreadable)
        .count();
    match found.into_iter().next() {
        None => Holder::Free,
        Some((Kind::Named, h)) => Holder::Named(h),
        Some((Kind::Folder, h)) => Holder::Folder(h),
        Some((Kind::Reach, h)) => Holder::Reach(h),
        Some((Kind::Unreadable, _)) if unreadable > 1 => Holder::Unsure { maybe: None },
        Some((Kind::Unreadable, h)) => Holder::Unsure { maybe: Some(h) },
    }
}

// `pid`'s parents in `by_pid`, nearest first: a few dozen at most, so a
// loop the list was read in the middle of can't hold it.
fn parents<'a>(
    by_pid: &'a std::collections::HashMap<u32, &'a Running>,
    pid: u32,
) -> impl Iterator<Item = &'a Running> + 'a {
    let mut at = by_pid.get(&pid).copied();
    std::iter::from_fn(move || {
        let child = at?;
        let parent = by_pid
            .get(&child.ppid)
            .copied()
            .filter(|p| p.pid != child.pid);
        at = parent;
        parent
    })
    .take(64)
}

// A command line from `KERN_PROCARGS2` on macOS: the argument count, the
// path that was run, NULs up to the arguments, then each argument ending
// in a NUL.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) fn mac_args(buf: &[u8]) -> Option<Vec<String>> {
    let count = usize::try_from(i32::from_ne_bytes(buf.get(..4)?.try_into().ok()?)).ok()?;
    let rest = &buf[4..];
    let path_end = rest.iter().position(|&b| b == 0)?;
    let start = rest[path_end..].iter().position(|&b| b != 0)? + path_end;
    let args: Vec<String> = rest[start..]
        .split(|&b| b == 0)
        .take(count)
        .map(|arg| String::from_utf8_lossy(arg).into_owned())
        .collect();
    (args.len() == count).then_some(args)
}

// A Windows command line split into its words the way programs read
// theirs: spaces outside quotes split, quotes go. Backslashes stay as they
// are, which is all telling a program and a session id apart needs.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn windows_args(line: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut word = String::new();
    let (mut quoted, mut any) = (false, false);
    for c in line.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                any = true;
            }
            ' ' | '\t' if !quoted => {
                if any {
                    args.push(std::mem::take(&mut word));
                }
                any = false;
            }
            _ => {
                word.push(c);
                any = true;
            }
        }
    }
    if any {
        args.push(word);
    }
    args
}

// A color as Windows' COLORREF: 0x00BBGGRR.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn colorref(color: gpui_kit::Rgba) -> u32 {
    let byte = |c: f32| (c.clamp(0., 1.) * 255.).round() as u32;
    byte(color.r) | byte(color.g) << 8 | byte(color.b) << 16
}

#[cfg(test)]
mod tests {
    use super::*;

    // The stand-in stand_in starts: idle until it is ended, and done at
    // once in an ordinary run.
    #[test]
    fn a_stand_in_runs_until_ended() {
        if std::env::var_os(STAND_IN).is_some() {
            std::thread::sleep(Duration::from_secs(60));
        }
    }

    // The wait ends as the process quits, and on its own thread, so the
    // caller is never held.
    #[test]
    fn a_wait_ends_when_the_process_quits() {
        let mut child = stand_in();
        let exit = std::sync::Arc::new(process::exit_of(child.id()).unwrap());
        let waiting = exit.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || tx.send(waiting.wait()).unwrap());
        assert!(rx.recv_timeout(Duration::from_millis(200)).is_err());
        let quit = std::time::Instant::now();
        child.kill().unwrap();
        assert_eq!(rx.recv_timeout(Duration::from_secs(5)), Ok(Ended::Quit));
        eprintln!("heard the exit {:?} after it", quit.elapsed());
        child.wait().unwrap();
    }

    // Stopped, the wait ends saying the process didn't quit, and it still
    // runs.
    #[test]
    fn a_stopped_wait_ends_without_the_process_quitting() {
        let mut child = stand_in();
        let exit = std::sync::Arc::new(process::exit_of(child.id()).unwrap());
        let waiting = exit.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || tx.send(waiting.wait()).unwrap());
        exit.stop();
        assert_eq!(rx.recv_timeout(Duration::from_secs(5)), Ok(Ended::Stopped));
        assert!(child.try_wait().unwrap().is_none());
        child.kill().unwrap();
        child.wait().unwrap();
    }

    // The watch hears the process itself quit, not its number come free: a
    // process that quit but wasn't reaped yet still has its pid taken, so a
    // watch that asked the system whether the pid is there (kill(pid, 0),
    // OpenProcess by number) would wait on. A pid reused after that can't
    // be mistaken for it either, since the watch never looks at the number
    // again; one reused before the watch began is what the look after it
    // catches (ui/when_quits.rs, still_holds).
    #[test]
    fn a_watch_is_of_the_process_not_its_pid() {
        let mut child = stand_in();
        let exit = std::sync::Arc::new(process::exit_of(child.id()).unwrap());
        let waiting = exit.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || tx.send(waiting.wait()).unwrap());
        child.kill().unwrap();
        // Not reaped: the pid is still the quit process's.
        assert_eq!(rx.recv_timeout(Duration::from_secs(5)), Ok(Ended::Quit));
        child.wait().unwrap();
        // And once it is free, a watch begun before still says it quit.
        let mut child = stand_in();
        let exit = process::exit_of(child.id()).unwrap();
        child.kill().unwrap();
        child.wait().unwrap();
        assert_eq!(exit.wait(), Ended::Quit);
    }

    #[test]
    fn the_taskbar_flashes_only_for_one_more_wait_while_kennel_is_behind() {
        assert_eq!(flash(1, true, false), Some(true));
        assert_eq!(flash(2, true, false), Some(true));
        // In front, you see the sidebar already.
        assert_eq!(flash(1, true, true), None);
        // One answered of two: what flashes keeps on, nothing new starts.
        assert_eq!(flash(1, false, false), None);
        assert_eq!(flash(0, false, false), Some(false));
        assert_eq!(flash(0, false, true), Some(false));
    }

    #[test]
    fn windows_plays_the_sound_only_while_it_takes_notifications() {
        assert!(accepts_notifications(5));
        // Not present, busy, full screen Direct3D, presentation, quiet
        // time, a Store app.
        for state in [1, 2, 3, 4, 6, 7] {
            assert!(!accepts_notifications(state), "{state}");
        }
    }

    #[test]
    fn gnome_do_not_disturb_is_banners_off() {
        assert!(banners_off("false\n"));
        assert!(!banners_off("true\n"));
        assert!(!banners_off(""));
    }

    #[test]
    fn a_sound_file_is_written_once_and_again_when_it_changed() {
        let dir = tempfile::tempdir().unwrap();
        let sounds = dir.path().join("sounds");
        let done = sound_file(&sounds, Chime::Done).unwrap();
        assert_eq!(done, sounds.join("done.wav"));
        assert_eq!(std::fs::read(&done).unwrap(), Chime::Done.wav());
        let needs_you = sound_file(&sounds, Chime::NeedsYou).unwrap();
        assert_eq!(std::fs::read(&needs_you).unwrap(), Chime::NeedsYou.wav());
        std::fs::write(&done, b"an older sound").unwrap();
        assert_eq!(sound_file(&sounds, Chime::Done), Some(done.clone()));
        assert_eq!(std::fs::read(&done).unwrap(), Chime::Done.wav());
        // Nothing left over from writing them.
        assert_eq!(std::fs::read_dir(&sounds).unwrap().count(), 2);
    }

    #[test]
    fn a_player_that_failed_at_once_hands_on_and_one_that_played_does_not() {
        let length = wav_length(Chime::Done.wav());
        assert!((length.as_secs_f64() - 0.76).abs() < 0.01, "{length:?}");
        assert_eq!(wav_length(b"short"), Duration::ZERO);
        assert!(player_played(true, Duration::from_millis(10), length));
        assert!(!player_played(false, Duration::from_millis(10), length));
        assert!(player_played(false, length, length));
    }

    #[test]
    fn the_sounds_are_kennels_own_small_wavs() {
        for chime in [Chime::Done, Chime::NeedsYou] {
            let wav = chime.wav();
            assert_eq!(&wav[..4], b"RIFF");
            assert_eq!(&wav[8..16], b"WAVEfmt ");
            // Mono, 24 kHz, 16-bit.
            assert_eq!(u16::from_le_bytes([wav[22], wav[23]]), 1);
            assert_eq!(
                u32::from_le_bytes([wav[24], wav[25], wav[26], wav[27]]),
                24_000
            );
            assert_eq!(u16::from_le_bytes([wav[34], wav[35]]), 16);
            assert!(wav.len() < 48_000, "{chime:?}: {}", wav.len());
        }
        assert_ne!(Chime::Done.wav(), Chime::NeedsYou.wav());
    }

    #[test]
    fn memory_is_tight_by_each_systems_own_measure() {
        assert_eq!(mac_tight(1), Some(false));
        assert_eq!(mac_tight(2), Some(false));
        assert_eq!(mac_tight(4), Some(true));
        assert_eq!(mac_tight(0), None);

        assert_eq!(windows_tight(4 << 30, 16 << 30), Some(false));
        assert_eq!(windows_tight(700 << 20, 16 << 30), Some(true));
        assert_eq!(windows_tight(0, 0), None);

        let calm = "some avg10=0.00 avg60=0.00 avg300=0.00 total=0\n\
                    full avg10=0.00 avg60=0.00 avg300=0.00 total=0\n";
        let stalled = "some avg10=31.20 avg60=12.00 avg300=3.00 total=99\n\
                       full avg10=2.10 avg60=1.00 avg300=0.20 total=12\n";
        let thrashing = "some avg10=8.00 avg60=1.00 avg300=0.00 total=9\n\
                         full avg10=6.50 avg60=1.00 avg300=0.00 total=7\n";
        let roomy = "MemTotal:       16000000 kB\nMemFree: 100 kB\nMemAvailable:    9000000 kB\n";
        let short = "MemTotal:       16000000 kB\nMemAvailable:     500000 kB\n";
        assert_eq!(linux_tight(Some(calm), Some(roomy)), Some(false));
        assert_eq!(linux_tight(Some(stalled), Some(roomy)), Some(true));
        assert_eq!(linux_tight(Some(thrashing), Some(roomy)), Some(true));
        // Little left even before anything stalls, or without pressure
        // files at all (an older kernel, or one built without them).
        assert_eq!(linux_tight(Some(calm), Some(short)), Some(true));
        assert_eq!(linux_tight(None, Some(short)), Some(true));
        assert_eq!(linux_tight(None, Some(roomy)), Some(false));
        assert_eq!(linux_tight(Some(calm), None), Some(false));
        assert_eq!(linux_tight(None, None), None);
        assert_eq!(linux_tight(Some("garbage"), Some("nothing")), None);
    }

    #[test]
    fn explorer_gets_windows_paths_without_their_verbatim_prefix() {
        assert_eq!(without_verbatim(r"\\?\C:\w\a.rs"), r"C:\w\a.rs");
        assert_eq!(
            without_verbatim(r"\\?\UNC\server\share\a.rs"),
            r"\\server\share\a.rs"
        );
        assert_eq!(without_verbatim(r"C:\w\a.rs"), r"C:\w\a.rs");
        assert_eq!(without_verbatim(r"\\server\share"), r"\\server\share");
    }

    #[test]
    fn folders_open_in_the_systems_own_file_manager_by_name() {
        assert_eq!(show_folder(System::Mac), Some("Show in Finder"));
        assert_eq!(show_folder(System::Windows), Some("Open in File Explorer"));
        assert_eq!(show_folder(System::Linux), None);
    }

    #[test]
    fn a_title_bar_double_click_does_what_gnome_is_set_to() {
        assert_eq!(title_click(None), TitleClick::Zoom);
        assert_eq!(title_click(Some("toggle-maximize")), TitleClick::Zoom);
        assert_eq!(
            title_click(Some("toggle-maximize-vertically")),
            TitleClick::Zoom
        );
        assert_eq!(title_click(Some("minimize")), TitleClick::Minimize);
        assert_eq!(title_click(Some("menu")), TitleClick::Menu);
        assert_eq!(title_click(Some("none")), TitleClick::Nothing);
        assert_eq!(title_click(Some("lower")), TitleClick::Nothing);
        assert_eq!(title_click(Some("toggle-shade")), TitleClick::Nothing);
    }

    #[test]
    fn the_interface_is_set_in_the_desktops_own_sans_first() {
        let ubuntu = linux_sans(Some("ubuntu:GNOME"));
        assert_eq!(
            ubuntu[..4],
            ["Ubuntu Sans", "Ubuntu", "Adwaita Sans", "Cantarell"]
        );
        assert_eq!(
            linux_sans(Some("GNOME"))[..2],
            ["Adwaita Sans", "Cantarell"]
        );
        assert_eq!(linux_sans(Some("KDE"))[0], "Noto Sans");
        // Any other desktop, or none, gets the common families.
        assert_eq!(linux_sans(Some("XFCE"))[0], "Noto Sans");
        assert_eq!(linux_sans(None), linux_sans(Some("")));
        // Never a family twice, and DejaVu Sans, which most have, last.
        for desktop in ["ubuntu:GNOME", "GNOME", "KDE", "X-Cinnamon"] {
            let families = linux_sans(Some(desktop));
            let mut unique = families.clone();
            unique.sort();
            unique.dedup();
            assert_eq!(unique.len(), families.len(), "{desktop}");
            assert_eq!(families.last(), Some(&"DejaVu Sans"));
        }
        // gpui's virtual name is never offered on Linux, where it means a
        // family few have.
        assert!(!linux_sans(Some("GNOME")).contains(&SYSTEM_UI));
    }

    #[test]
    fn scroll_bars_hidden_when_idle_show_while_scrolling() {
        assert_eq!(ScrollBars::from_auto_hide(true), ScrollBars::Scrolling);
        assert_eq!(ScrollBars::from_auto_hide(false), ScrollBars::Always);
    }

    #[test]
    fn only_the_mac_has_a_second_cancel_key() {
        assert_eq!(cancel_keys(System::Mac), &["cmd+."]);
        assert!(cancel_keys(System::Linux).is_empty());
        assert!(cancel_keys(System::Windows).is_empty());
    }

    #[test]
    fn files_show_in_the_systems_own_file_manager_by_name() {
        assert_eq!(show_file(System::Mac), "Show in Finder");
        assert_eq!(show_file(System::Windows), "Show in File Explorer");
        assert_eq!(show_file(System::Linux), "Show in Folder");
    }

    #[test]
    fn mac_editors_are_found_by_the_program_inside_their_bundle() {
        let folders = [
            PathBuf::from("/Applications"),
            PathBuf::from("/Users/u/Applications"),
        ];
        let there = [
            "/Users/u/Applications/Zed.app/Contents/MacOS/cli",
            "/Applications/Zed.app/Contents/MacOS/cli",
            "/Applications/Visual Studio Code.app/Contents/Resources/app/bin/code",
            "/Users/u/Applications/RustRover.app/Contents/MacOS/rustrover",
            "/Applications/Xcode.app/Contents/Developer/usr/bin/xed",
        ];
        let found = mac_editor_apps(&folders, |p| there.iter().any(|t| Path::new(t) == p));
        let names: Vec<&str> = found.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(names, ["Zed", "Visual Studio Code", "RustRover", "Xcode"]);
        // /Applications comes first, once for each editor.
        assert_eq!(
            found[0].words,
            [
                "/Applications/Zed.app/Contents/MacOS/cli",
                "{file}:{line}:{col}"
            ]
        );
        assert_eq!(found[1].words[1..], ["-g", "{file}:{line}:{col}"]);
        assert_eq!(found[1].on_path, "code");
        assert_eq!(found[3].words[1..], ["--line", "{line}", "{file}"]);
        // A bundle without its command line program is not an editor here.
        assert!(mac_editor_apps(&folders, |_| false).is_empty());
    }

    #[test]
    fn on_windows_ctrl_c_copies_a_selection_and_interrupts_without_one() {
        assert_eq!(ctrl_c(System::Windows, true), Console::Copy);
        assert_eq!(ctrl_c(System::Windows, false), Console::Program);
        for system in [System::Linux, System::Mac] {
            assert_eq!(ctrl_c(system, true), Console::Program);
            assert_eq!(ctrl_c(system, false), Console::Program);
        }
    }

    #[test]
    fn on_windows_a_right_click_copies_a_selection_and_pastes_without_one() {
        assert_eq!(right_click(System::Windows, true), Console::Copy);
        assert_eq!(right_click(System::Windows, false), Console::Paste);
        for system in [System::Linux, System::Mac] {
            assert_eq!(right_click(system, true), Console::Program);
            assert_eq!(right_click(system, false), Console::Program);
        }
    }

    #[test]
    fn a_pasted_image_presses_the_key_the_agent_reads_images_with() {
        use kennel::provider::Provider;
        let key = |provider, system| image_paste_key(provider, system).map(|key| key.bytes);
        assert_eq!(key(Provider::Claude, System::Mac), Some(&b"\x16"[..]));
        assert_eq!(key(Provider::Claude, System::Linux), Some(&b"\x16"[..]));
        assert_eq!(key(Provider::Claude, System::Windows), Some(&b"\x1bv"[..]));
        for system in [System::Linux, System::Mac, System::Windows] {
            assert_eq!(key(Provider::Codex, system), Some(&b"\x16"[..]));
            assert_eq!(key(Provider::Shell, system), None);
        }
    }

    #[test]
    fn the_hash_is_fnv1a() {
        // The published test vectors, so it never changes under kennel.
        assert_eq!(fnv1a(b""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(fnv1a(b"a"), 0xaf63_dc4c_8601_ec8c);
        assert_eq!(fnv1a(b"foobar"), 0x85944171f73967e8);
    }

    #[test]
    fn file_uris_name_the_path_each_system_writes() {
        let unix = |uri| uri_path_on(uri, false);
        let windows = |uri| uri_path_on(uri, true);
        assert_eq!(
            unix("file:///home/me/my%20app/a.rs").as_deref(),
            Some("/home/me/my app/a.rs")
        );
        assert_eq!(
            unix("file://localhost/srv/a.rs").as_deref(),
            Some("/srv/a.rs")
        );
        assert_eq!(
            unix("file:///a/%C3%A9t%C3%A9.rs").as_deref(),
            Some("/a/été.rs")
        );
        assert_eq!(unix("file://server/share/a.rs"), None);
        assert_eq!(unix("untitled:Untitled-1"), None);
        assert_eq!(unix("file:///a/%zz"), None);
        assert_eq!(unix("file:///a/%2"), None);
        assert_eq!(
            windows("file:///C:/Users/me/a.rs").as_deref(),
            Some(r"C:\Users\me\a.rs")
        );
        assert_eq!(
            windows("file:///c%3A/Users/me/a.rs").as_deref(),
            Some(r"c:\Users\me\a.rs")
        );
        assert_eq!(
            windows("file://server/share/a.rs").as_deref(),
            Some(r"\\server\share\a.rs")
        );
    }

    #[test]
    fn a_pipe_is_named_for_the_user_and_the_state_folder() {
        let sid = "S-1-5-21-1004336348-1177238915-682003330-1001";
        let dir = Path::new(r"C:\Users\me\AppData\Local\kennel");
        let name = pipe_name(sid, dir);
        let text = name.to_str().unwrap();
        assert!(text.starts_with(&format!(r"\\.\pipe\kennel-{sid}-")));
        assert_eq!(text.len(), r"\\.\pipe\kennel-".len() + sid.len() + 17);
        // The same folder typed another way is the same doorbell.
        for same in [
            r"c:\users\me\appdata\local\kennel",
            r"C:/Users/me/AppData/Local/kennel/",
        ] {
            assert_eq!(pipe_name(sid, Path::new(same)), name);
        }
        // Another folder or another user is another one.
        assert_ne!(pipe_name(sid, Path::new(r"C:\kennel-test")), name);
        assert_ne!(pipe_name("S-1-5-21-1-2-3-1002", dir), name);
        // A name the user picked can't add a level to the pipe's name.
        let odd = pipe_name(r"DOMAIN\me", dir);
        assert!(!odd.to_str().unwrap()[r"\\.\pipe\".len()..].contains('\\'));
    }

    #[test]
    fn a_mac_socket_moves_to_tmpdir_only_when_it_must() {
        let tmp = Path::new("/var/folders/x1/abcdefgh/T");
        let short = Path::new("/Users/me/Library/Application Support/kennel");
        assert_eq!(
            mac_socket(short, Some(tmp), 501),
            short.join("desktop.sock")
        );
        let deep = PathBuf::from(format!(
            "/Users/me/{}/kennel",
            "very-long-folder/".repeat(6)
        ));
        let moved = mac_socket(&deep, Some(tmp), 501);
        assert_eq!(moved.parent(), Some(tmp));
        let name = moved.file_name().unwrap().to_str().unwrap();
        assert!(name.starts_with("kennel-501-") && name.ends_with(".sock"));
        assert!(moved.as_os_str().len() <= MAC_SOCKET_ROOM);
        // Two deep folders don't share one.
        let other = deep.join("other");
        assert_ne!(mac_socket(&other, Some(tmp), 501), moved);
        // With no usable TMPDIR, or one too long itself, it stays put and
        // binding it fails, so kennel runs without a doorbell.
        assert_eq!(mac_socket(&deep, None, 501), deep.join("desktop.sock"));
        assert_eq!(
            mac_socket(&deep, Some(Path::new("relative")), 501),
            deep.join("desktop.sock")
        );
        assert_eq!(
            mac_socket(&deep, Some(&deep), 501),
            deep.join("desktop.sock")
        );
        // Exactly 103 bytes still fits.
        let edge = PathBuf::from(format!("/{}", "a".repeat(103 - "/desktop.sock".len() - 1)));
        assert_eq!(edge.join("desktop.sock").as_os_str().len(), 103);
        assert_eq!(mac_socket(&edge, Some(tmp), 1), edge.join("desktop.sock"));
    }

    #[test]
    fn a_mac_socket_never_moves_to_a_tmpdir_from_the_environment() {
        let deep = PathBuf::from(format!(
            "/Users/me/{}/kennel",
            "very-long-folder/".repeat(6)
        ));
        let tmp = PathBuf::from("/var/folders/x1/abcdefgh/T");
        let shared = Some(PathBuf::from("/tmp"));
        assert_eq!(
            mac_address(&deep, Some(tmp.clone()), shared.clone(), 501).parent(),
            Some(tmp.as_path())
        );
        // With no answer from confstr, a TMPDIR that would fit is still not
        // used.
        assert_eq!(
            mac_address(&deep, None, shared, 501),
            deep.join("desktop.sock")
        );
        assert_eq!(
            mac_address(&deep, None, None, 501),
            deep.join("desktop.sock")
        );
    }

    #[test]
    fn only_what_a_shell_did_not_redirect_goes_to_the_console() {
        use Output::{File, Other, Pipe};
        assert_eq!(to_console([Other, Other]), [true, true]);
        // `2> err.txt`: the help still reaches the terminal.
        assert_eq!(to_console([Other, File]), [true, false]);
        assert_eq!(to_console([Pipe, Other]), [false, true]);
        assert_eq!(to_console([File, Pipe]), [false, false]);
    }

    #[test]
    fn git_bash_is_found_the_way_claude_finds_it() {
        let files = [
            "/c/Git/bin/bash.exe",
            "/c/Program Files/Git/bin/bash.exe",
            "/d/tools/bash.exe",
        ];
        let is_file = |path: &Path| files.iter().any(|f| Path::new(f) == path);
        let program_files = Some(PathBuf::from("/c/Program Files"));
        let find = |named: Option<&str>, git: Option<&str>| {
            git_bash(
                named.map(PathBuf::from),
                git.map(PathBuf::from),
                program_files.clone(),
                is_file,
            )
        };
        let bash = Some(PathBuf::from("/c/Git/bin/bash.exe"));
        for git in [
            "/c/Git/cmd/git.exe",
            "/c/Git/bin/git.exe",
            "/c/Git/mingw64/bin/git.exe",
        ] {
            assert_eq!(find(None, Some(git)), bash, "{git}");
        }
        // The variable wins, when it names a file.
        assert_eq!(
            find(Some("/d/tools/bash.exe"), Some("/c/Git/cmd/git.exe")),
            Some(PathBuf::from("/d/tools/bash.exe"))
        );
        assert_eq!(
            find(Some("/d/none/bash.exe"), Some("/c/Git/cmd/git.exe")),
            bash
        );
        // No git on PATH: the usual install, else nothing.
        assert_eq!(
            find(None, None),
            Some(PathBuf::from("/c/Program Files/Git/bin/bash.exe"))
        );
        assert_eq!(git_bash(None, None, None, is_file), None);
    }

    #[test]
    fn npm_codex_gives_way_to_its_native_binary() {
        let shims = Path::new("/c/Users/me/AppData/Roaming/npm");
        let nested = shims.join(
            "node_modules/@openai/codex/node_modules/@openai/codex-win32-x64/vendor/x86_64-pc-windows-msvc/bin/codex.exe",
        );
        let cmd = shims.join("codex.cmd");
        let only = |file: PathBuf| move |path: &Path| path == file;
        assert_eq!(
            windows_program("codex", Some(cmd.clone()), "x86_64", only(nested.clone())),
            nested
        );
        // Hoisted, on arm, and the older layouts.
        for (arch, file) in [
            (
                "x86_64",
                "node_modules/@openai/codex-win32-x64/vendor/x86_64-pc-windows-msvc/bin/codex.exe",
            ),
            (
                "aarch64",
                "node_modules/@openai/codex/node_modules/@openai/codex-win32-arm64/vendor/aarch64-pc-windows-msvc/bin/codex.exe",
            ),
            (
                "x86_64",
                "node_modules/@openai/codex/vendor/x86_64-pc-windows-msvc/bin/codex.exe",
            ),
            (
                "x86_64",
                "node_modules/@openai/codex/vendor/x86_64-pc-windows-msvc/codex/codex.exe",
            ),
        ] {
            let file = shims.join(file);
            assert_eq!(
                windows_program("codex", Some(cmd.clone()), arch, only(file.clone())),
                file
            );
        }
        // Without the binary the wrapper is all there is.
        assert_eq!(
            windows_program("codex", Some(cmd.clone()), "x86_64", |_| false),
            cmd
        );
        // A native install, or another program, is started as found.
        let exe = PathBuf::from("/c/Users/me/.local/bin/codex.exe");
        assert_eq!(
            windows_program("codex", Some(exe.clone()), "x86_64", |_| true),
            exe
        );
        let claude = shims.join("claude.cmd");
        assert_eq!(
            windows_program("claude", Some(claude.clone()), "x86_64", |_| true),
            claude
        );
        assert_eq!(
            windows_program("codex", None, "x86_64", |_| true),
            PathBuf::from("codex")
        );
    }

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

    const SESSION: &str = "0b9c2f1e-6a4d-4c3b-9e8f-1a2b3c4d5e6f";
    const OTHER: &str = "7f0e1d2c-3b4a-4958-8a7b-6c5d4e3f2a1b";
    const KENNEL: u32 = 10;

    fn proc(pid: u32, ppid: u32, name: &str, args: Option<&[&str]>, cwd: Option<&str>) -> Running {
        Running {
            pid,
            ppid,
            name: name.into(),
            args: args.map(|a| a.iter().map(|s| s.to_string()).collect()),
            cwd: cwd.map(PathBuf::from),
        }
    }

    // /private/work/app is where the link /work/app leads, as macOS has
    // /tmp in /private/tmp.
    fn same(a: &Path, b: &Path) -> bool {
        let real = |p: &Path| match p.strip_prefix("/private") {
            Ok(rest) => Path::new("/").join(rest),
            Err(_) => p.to_path_buf(),
        };
        real(a) == real(b)
    }

    fn tabs(on: &[(u32, &str)]) -> OwnTabs {
        OwnTabs {
            kennel: KENNEL,
            on: on.iter().map(|(pid, id)| (*pid, id.to_string())).collect(),
            ..OwnTabs::default()
        }
    }

    // /work/app-2 is another worktree of /work/app's repository.
    fn reaches(cwd: &Path) -> bool {
        cwd == Path::new("/work/app-2")
    }

    fn held_with(program: &str, running: &[Running], tabs: &OwnTabs) -> Holder {
        holder(
            Some(running),
            tabs,
            program,
            SESSION,
            Path::new("/work/app"),
            same,
            reaches,
        )
    }

    fn held(program: &str, running: &[Running]) -> Holder {
        who(held_with(program, running, &tabs(&[])))
    }

    // The holder found, as `by` would make it: which process, whether it
    // runs in a tab, without the terminal and folder.
    fn who(holder: Holder) -> Holder {
        let plain = |h: Holding| Holding {
            terminal: None,
            cwd: None,
            ..h
        };
        match holder {
            Holder::Named(h) => Holder::Named(plain(h)),
            Holder::Folder(h) => Holder::Folder(plain(h)),
            Holder::Reach(h) => Holder::Reach(plain(h)),
            Holder::Unsure { maybe } => Holder::Unsure {
                maybe: maybe.map(plain),
            },
            Holder::Free => Holder::Free,
        }
    }

    // A holder whose command line takes the folder's newest session.
    fn newest(pid: u32) -> Holding {
        Holding {
            newest: true,
            ..by(pid)
        }
    }

    fn by(pid: u32) -> Holding {
        Holding {
            pid,
            tab: None,
            terminal: None,
            cwd: None,
            newest: false,
        }
    }

    // The look before a tab wakes on SESSION in /work/app, the transcript
    // `written` since the tab last ran or not, with `holds` saying which
    // processes have the rollout open. The waking tab last ran as 20.
    fn waking_with(
        program: &str,
        running: Option<&[Running]>,
        tabs: &OwnTabs,
        written: bool,
        holds: impl Fn(u32) -> Option<bool>,
    ) -> Holder {
        let ids = [SESSION.to_string()];
        let waking = Waking {
            program,
            ids: &ids,
            folder: Path::new("/work/app"),
            written,
            was: Some(20),
        };
        who(wake_holder(running, tabs, &waking, same, reaches, holds))
    }

    fn waking(program: &str, running: &[Running], written: bool) -> Holder {
        waking_with(program, Some(running), &tabs(&[]), written, |_| None)
    }

    fn kennel_itself() -> Running {
        proc(
            KENNEL,
            1,
            "kennel-desktop",
            Some(&["kennel-desktop"]),
            Some("/"),
        )
    }

    // kennel's tabs here run as 30, 40 and 60; 20 was the waking tab's.
    fn running_tabs(settled: &[(u32, &str)]) -> OwnTabs {
        let mut own = tabs(settled);
        own.settled = settled.iter().map(|(pid, _)| *pid).collect();
        own.firsts = [30, 40, 60].into();
        own
    }

    #[test]
    fn the_tabs_own_dying_program_and_the_usage_probe_never_count() {
        let resume = ["claude", "--resume", SESSION];
        let probe = [
            "node",
            "/n/@openai/codex/bin/codex.js",
            "-c",
            "approval_policy=\"never\"",
            "-c",
            "features.plugins=false",
            "app-server",
        ];
        let running = [
            kennel_itself(),
            // The tab's own claude, slept a moment ago and still exiting,
            // and what it started.
            proc(20, KENNEL, "claude", Some(&resume), Some("/work/app")),
            proc(21, 20, "claude", Some(&["claude"]), Some("/work/app")),
            // The usage probe through npm's wrapper.
            proc(50, KENNEL, "node", Some(&probe), Some("/")),
            proc(51, 50, "codex", Some(&["codex", "app-server"]), Some("/")),
        ];
        for written in [false, true] {
            assert_eq!(waking("claude", &running, written), Holder::Free);
            let open = |_| Some(true);
            let held = waking_with("codex", Some(&running), &running_tabs(&[]), written, open);
            assert_eq!(held, Holder::Free);
        }
    }

    // A claude you started in a shell tab, or a codex tab that /resumed the
    // session, is that tab's: kennel shows it rather than start a second.
    #[test]
    fn a_program_in_another_tab_counts_as_that_tabs() {
        let shell = [
            kennel_itself(),
            proc(30, KENNEL, "zsh", Some(&["zsh"]), Some("/work/app")),
            proc(
                31,
                30,
                "claude",
                Some(&["claude", "--resume", SESSION]),
                Some("/work/app"),
            ),
        ];
        let in_tab = |pid, tab| Holding {
            tab: Some(tab),
            ..by(pid)
        };
        let own = running_tabs(&[]);
        let held = waking_with("claude", Some(&shell), &own, false, |_| None);
        assert_eq!(held, Holder::Named(in_tab(31, 30)));
        let codex = [
            kennel_itself(),
            proc(
                40,
                KENNEL,
                "codex",
                Some(&["codex", "resume", OTHER]),
                Some("/work/web"),
            ),
        ];
        let holds = |pid| Some(pid == 40);
        let held = waking_with("codex", Some(&codex), &own, true, holds);
        assert_eq!(held, Holder::Named(in_tab(40, 40)));
        // Under kennel but in no tab it knows: a stranger whose parent's id
        // kennel's happens to have (Windows keeps a dead parent's id).
        let stray = [
            kennel_itself(),
            proc(
                70,
                KENNEL,
                "claude",
                Some(&["claude", "--resume", SESSION]),
                Some("/work/app"),
            ),
        ];
        let held = waking_with("claude", Some(&stray), &own, false, |_| None);
        assert_eq!(held, Holder::Named(by(70)));
        // The waking tab's old pid, taken by a tab started since.
        let reused = [
            kennel_itself(),
            proc(
                20,
                KENNEL,
                "claude",
                Some(&["claude", "--resume", SESSION]),
                Some("/work/app"),
            ),
        ];
        let mut since = running_tabs(&[]);
        since.firsts.insert(20);
        let held = waking_with("claude", Some(&reused), &since, false, |_| None);
        assert_eq!(held, Holder::Named(in_tab(20, 20)));
    }

    #[test]
    fn a_claude_tab_settled_on_another_session_hasnt_it() {
        let running = [
            kennel_itself(),
            proc(60, KENNEL, "claude", Some(&["claude"]), Some("/work/app")),
        ];
        let settled = running_tabs(&[(60, OTHER)]);
        assert_eq!(
            waking_with("claude", Some(&running), &settled, true, |_| None),
            Holder::Free
        );
        // Typed into since its report, it may have /resumed onto this one.
        let mut typed = settled.clone();
        typed.settled.clear();
        let held = waking_with("claude", Some(&running), &typed, true, |_| None);
        let tab = Holding {
            tab: Some(60),
            ..by(60)
        };
        assert_eq!(held, Holder::Folder(tab));
        assert_eq!(
            waking_with("claude", Some(&running), &typed, false, |_| None),
            Holder::Free
        );
    }

    #[test]
    fn a_command_line_naming_the_session_holds_it_anywhere() {
        let running = [
            kennel_itself(),
            proc(
                7,
                1,
                "claude",
                Some(&["claude", "--resume", SESSION]),
                Some("/elsewhere"),
            ),
        ];
        assert_eq!(waking("claude", &running, false), Holder::Named(by(7)));
        // A codex that outlived kennel's crash, reparented, still names it.
        let codex = [proc(
            8,
            1,
            "codex",
            Some(&["codex", "resume", SESSION]),
            Some("/work/app"),
        )];
        assert_eq!(waking("codex", &codex, false), Holder::Named(by(8)));
    }

    #[test]
    fn a_claude_in_the_folder_counts_only_on_firm_signs() {
        let plain = [proc(7, 1, "claude", Some(&["claude"]), Some("/work/app"))];
        assert_eq!(waking("claude", &plain, false), Holder::Free);
        // Its transcript was written since the tab ran: that claude may be
        // the one writing it, after a /resume.
        assert_eq!(waking("claude", &plain, true), Holder::Folder(by(7)));
        // --continue takes the folder's newest session, which may be this.
        for flag in ["-c", "--continue"] {
            let cont = [proc(
                7,
                1,
                "claude",
                Some(&["claude", flag]),
                Some("/private/work/app"),
            )];
            assert_eq!(waking("claude", &cont, false), Holder::Folder(newest(7)));
        }
        // Another session named on its command line clears nothing once
        // the transcript was written: a /resume moves it on.
        let other = [proc(
            7,
            1,
            "claude",
            Some(&["claude", "-r", OTHER]),
            Some("/work/app"),
        )];
        assert_eq!(waking("claude", &other, false), Holder::Free);
        assert_eq!(waking("claude", &other, true), Holder::Folder(by(7)));
    }

    #[test]
    fn a_claude_elsewhere_counts_only_from_a_worktree_once_written() {
        let apart = [proc(7, 1, "claude", Some(&["claude"]), Some("/work/web"))];
        assert_eq!(waking("claude", &apart, true), Holder::Free);
        let worktree = [proc(7, 1, "claude", Some(&["claude"]), Some("/work/app-2"))];
        assert_eq!(waking("claude", &worktree, false), Holder::Free);
        assert_eq!(waking("claude", &worktree, true), Holder::Reach(by(7)));
    }

    #[test]
    fn a_codex_counts_by_the_rollout_it_holds_open_where_that_can_be_read() {
        let client = [proc(7, 1, "codex", Some(&["codex"]), Some("/work/web"))];
        let run = |written, holds: Option<bool>| {
            waking_with("codex", Some(&client), &tabs(&[]), written, move |_| holds)
        };
        assert_eq!(run(false, Some(true)), Holder::Named(by(7)));
        // Its open files say it hasn't it, while nothing was written.
        assert_eq!(run(false, Some(false)), Holder::Free);
        // Written since, an empty list clears nothing: a read of its
        // descriptors that failed comes back as one.
        assert_eq!(run(true, Some(false)), Holder::Reach(by(7)));
        // Unread (Windows): its /resume reaches every folder, so a write
        // since says it may be the one.
        assert_eq!(run(false, None), Holder::Free);
        assert_eq!(run(true, None), Holder::Reach(by(7)));
        let last = [proc(
            7,
            1,
            "codex",
            Some(&["codex", "resume", "--last"]),
            Some("/work/app"),
        )];
        let held = waking_with("codex", Some(&last), &tabs(&[]), false, |_| None);
        assert_eq!(held, Holder::Folder(newest(7)));
        // Where its open files can be read, they say which it took.
        let read = |holds| waking_with("codex", Some(&last), &tabs(&[]), false, move |_| holds);
        assert_eq!(read(Some(false)), Holder::Free);
        assert_eq!(read(Some(true)), Holder::Named(by(7)));
    }

    // A codex app-server holds the rollouts its clients had, the tab's own
    // last one among them: only a write since the tab ran says another
    // client is on it. The account's shared server never counts, even
    // then: the client on it is seen for itself.
    #[test]
    fn a_codex_app_server_counts_only_once_the_rollout_was_written() {
        let server = [proc(
            9,
            1,
            "codex",
            Some(&["codex", "app-server", "--listen"]),
            Some("/"),
        )];
        let run =
            |written| waking_with("codex", Some(&server), &tabs(&[]), written, |_| Some(true));
        assert_eq!(run(false), Holder::Free);
        assert_eq!(run(true), Holder::Named(by(9)));
        let daemon = [proc(
            9,
            1,
            "codex",
            Some(&["codex", "app-server", "--managed-daemon"]),
            Some("/"),
        )];
        for written in [false, true] {
            let held = waking_with("codex", Some(&daemon), &tabs(&[]), written, |_| Some(true));
            assert_eq!(held, Holder::Free);
        }
    }

    #[test]
    fn another_tab_that_reports_the_session_has_it() {
        let held = waking_with("claude", Some(&[]), &tabs(&[(60, SESSION)]), false, |_| {
            None
        });
        let tab = Holding {
            tab: Some(60),
            ..by(60)
        };
        assert_eq!(held, Holder::Named(tab));
        let other = waking_with("claude", Some(&[]), &tabs(&[(60, OTHER)]), false, |_| None);
        assert_eq!(other, Holder::Free);
    }

    #[test]
    fn what_kennel_cant_read_counts_only_once_the_transcript_was_written() {
        let unread = [
            proc(7, 1, "node", None, Some("/work/app")),
            proc(8, 1, "claude", Some(&["claude"]), None),
        ];
        assert_eq!(waking("claude", &unread[..1], false), Holder::Free);
        let maybe = Holder::Unsure { maybe: Some(by(7)) };
        assert_eq!(waking("claude", &unread[..1], true), maybe);
        assert_eq!(
            waking("claude", &unread, true),
            Holder::Unsure { maybe: None }
        );
        // No list at all.
        let none = |written| waking_with("claude", None, &tabs(&[]), written, |_| None);
        assert_eq!(none(false), Holder::Free);
        assert_eq!(none(true), Holder::Unsure { maybe: None });
    }

    // Each tab's first process here is a multiple of ten, and what runs in
    // it comes right after: tab 20 runs 21, which runs 22.
    fn in_tab(pid: u32) -> Holding {
        Holding {
            tab: Some(pid / 10 * 10),
            ..by(pid)
        }
    }

    #[test]
    fn a_claude_or_codex_naming_the_session_holds_it() {
        let resumed = proc(
            40,
            1,
            "claude",
            Some(&["claude", "--resume", SESSION]),
            Some("/work/app"),
        );
        assert_eq!(held("claude", &[resumed]), Holder::Named(by(40)));
        // The id given with the flag in one argument names it too, from
        // another folder, where nothing else would.
        let equals = format!("--resume={SESSION}");
        let joined = proc(
            42,
            1,
            "claude",
            Some(&["claude", &equals]),
            Some("/elsewhere"),
        );
        assert_eq!(held("claude", &[joined]), Holder::Named(by(42)));
        // npm's codex, a script node runs, resumed from another folder.
        let codex = proc(
            41,
            1,
            "node",
            Some(&[
                "node",
                "/usr/lib/node_modules/@openai/codex/bin/codex.js",
                "resume",
                SESSION,
            ]),
            Some("/elsewhere"),
        );
        assert_eq!(held("codex", &[codex]), Holder::Named(by(41)));
        // In a tab: a shell under kennel runs it.
        let tab = [
            proc(20, KENNEL, "zsh", Some(&["-zsh"]), Some("/work/app")),
            proc(
                21,
                20,
                "node",
                Some(&[
                    "node",
                    "/opt/lib/@anthropic-ai/claude-code/cli.js",
                    "-r",
                    SESSION,
                ]),
                Some("/work/app"),
            ),
        ];
        assert_eq!(held("claude", &tab), Holder::Named(in_tab(21)));
    }

    #[test]
    fn the_holder_is_named_with_the_terminal_it_runs_in() {
        let running = [
            proc(1, 0, "launchd", None, None),
            proc(30, 1, "term", Some(&["term"]), Some("/")),
            proc(31, 30, "login", Some(&["login", "-fp", "me"]), Some("/")),
            proc(32, 31, "zsh", Some(&["-zsh"]), Some("/work/app")),
            proc(33, 32, "claude", Some(&["claude"]), Some("/work/app")),
        ];
        let terminal = |running: &[Running]| match held_with("claude", running, &tabs(&[])) {
            Holder::Folder(h) => h.terminal,
            other => panic!("{other:?}"),
        };
        assert_eq!(terminal(&running), Some("term".into()));
        // Windows: the terminal, its console host, PowerShell, then node.
        let windows = [
            proc(4, 0, "System", None, None),
            proc(500, 4, "explorer.exe", None, None),
            proc(600, 500, "term.exe", None, None),
            proc(610, 600, "OpenConsole.exe", None, None),
            proc(620, 610, "pwsh.exe", None, None),
            proc(
                630,
                620,
                "node.exe",
                Some(&[
                    "node",
                    r"C:\npm\node_modules\@anthropic-ai\claude-code\cli.js",
                ]),
                Some("/work/app"),
            ),
        ];
        assert_eq!(terminal(&windows), Some("term".into()));
        // A shell whose parent is gone leaves it unknown.
        let orphan = [
            proc(40, 999, "bash", Some(&["bash"]), Some("/work/app")),
            proc(41, 40, "claude", Some(&["claude"]), Some("/work/app")),
        ];
        assert_eq!(terminal(&orphan), None);
    }

    #[test]
    fn one_in_the_sessions_folder_may_hold_it() {
        // A native claude, named claude once it runs, with its arguments
        // gone (as Linux shows a renamed process).
        let native = proc(50, 1, "2.1.3", Some(&["claude"]), Some("/private/work/app"));
        assert_eq!(held("claude", &[native]), Holder::Folder(by(50)));
        let installed = proc(
            51,
            1,
            "2.1.3",
            Some(&["/home/me/.local/share/claude/versions/2.1.3", "--continue"]),
            Some("/work/app"),
        );
        // --continue took the folder's newest session, and the tooltip
        // says so (ui/elsewhere.rs why_may_hold).
        assert_eq!(held("claude", &[installed]), Holder::Folder(newest(51)));
        // Started on another session by its id, it may have moved to this
        // one since: /clear, /resume and --fork-session change the session
        // and leave the command line as it was.
        let resumed = proc(
            52,
            1,
            "claude",
            Some(&["claude", "--resume", OTHER]),
            Some("/work/app"),
        );
        assert_eq!(held("claude", &[resumed]), Holder::Folder(by(52)));
        let equals = format!("--resume={OTHER}");
        let forked = proc(
            53,
            1,
            "claude",
            Some(&["claude", &equals, "--fork-session"]),
            Some("/work/app"),
        );
        assert_eq!(held("claude", &[forked]), Holder::Folder(by(53)));
        // The same for a codex that went to /new or /resume.
        let codex = proc(
            54,
            1,
            "codex",
            Some(&["codex", "resume", OTHER]),
            Some("/private/work/app"),
        );
        assert_eq!(held("codex", &[codex]), Holder::Folder(by(54)));
    }

    #[test]
    fn a_codex_in_any_folder_may_hold_it() {
        let elsewhere = proc(
            55,
            1,
            "codex",
            Some(&["codex", "resume", OTHER]),
            Some("/other"),
        );
        assert_eq!(held("codex", &[elsewhere]), Holder::Reach(by(55)));
        // With more than one, the first is named: each was read.
        let two = [
            proc(56, 1, "codex", Some(&["codex"]), Some("/other")),
            proc(57, 1, "codex", Some(&["codex"]), Some("/more")),
        ];
        assert_eq!(held("codex", &two), Holder::Reach(by(56)));
        // Its picker can resume any folder's session.
        let picker = proc(63, 1, "codex", Some(&["codex", "resume"]), Some("/other"));
        let found = held_with("codex", &[picker], &tabs(&[]));
        let Holder::Reach(h) = found else {
            panic!("{found:?}");
        };
        assert_eq!(h.cwd.as_deref(), Some(Path::new("/other")));
    }

    // codex 0.157 and later run one shared server per account, apart from
    // any terminal. It opens a session only for a codex client, which is
    // seen for itself, so the server never holds one: once the client
    // quits, the session is free, not held by a server that may never quit.
    #[test]
    fn codexs_shared_server_never_holds_a_session() {
        let server = |pid, program: &str| {
            proc(
                pid,
                1,
                "codex",
                Some(&[program, "app-server", "--managed-daemon"]),
                Some("/"),
            )
        };
        let client = proc(
            102,
            101,
            "codex",
            Some(&["codex", "resume", SESSION]),
            Some("/elsewhere"),
        );
        let running = [
            proc(100, 1, "ghostty", Some(&["ghostty"]), Some("/")),
            proc(101, 100, "zsh", Some(&["-zsh"]), Some("/elsewhere")),
            client,
            server(200, "codex"),
        ];
        assert_eq!(held("codex", &running), Holder::Named(by(102)));
        // The client quit.
        let quit = [running[0].clone(), running[1].clone(), server(200, "codex")];
        assert_eq!(held("codex", &quit), Holder::Free);
        // npm's, node running codex.js.
        let npm = server(201, "/usr/lib/node_modules/@openai/codex/bin/codex.js");
        assert_eq!(held("codex", &[npm]), Holder::Free);
        // A codex app-server an editor runs for itself is the editor's
        // codex, which may resume any session.
        let editor = proc(
            202,
            1,
            "codex",
            Some(&["codex", "app-server"]),
            Some("/other"),
        );
        assert_eq!(held("codex", &[editor]), Holder::Reach(by(202)));
    }

    // npm's codex is node running codex.js, which runs the native codex
    // with the same arguments: both name the session. The outer one is the
    // one named, which quits last, however the system orders them (macOS
    // lists the newest first).
    #[test]
    fn of_a_codex_and_the_one_it_runs_the_outer_one_is_named() {
        let node = proc(
            102,
            101,
            "node",
            Some(&[
                "node",
                "/usr/lib/node_modules/@openai/codex/bin/codex.js",
                "resume",
                SESSION,
            ]),
            Some("/work/app"),
        );
        let native = proc(
            103,
            102,
            "codex",
            Some(&[
                "/usr/lib/node_modules/@openai/codex/vendor/codex",
                "resume",
                SESSION,
            ]),
            Some("/work/app"),
        );
        let shell = proc(101, 1, "zsh", Some(&["-zsh"]), Some("/work/app"));
        let newest_first = [native.clone(), node.clone(), shell.clone()];
        assert_eq!(held("codex", &newest_first), Holder::Named(by(102)));
        let oldest_first = [shell, node, native];
        assert_eq!(held("codex", &oldest_first), Holder::Named(by(102)));
    }

    #[test]
    fn a_claude_in_another_worktree_of_the_repository_may_hold_it() {
        let worktree = proc(58, 1, "claude", Some(&["claude"]), Some("/work/app-2"));
        assert_eq!(held("claude", &[worktree]), Holder::Reach(by(58)));
    }

    #[test]
    fn what_cant_be_read_never_counts_as_free() {
        let folder = Path::new("/work/app");
        assert_eq!(
            holder(None, &tabs(&[]), "claude", SESSION, folder, same, reaches),
            Holder::Unsure { maybe: None }
        );
        let unsure = |pid| Holder::Unsure {
            maybe: Some(by(pid)),
        };
        // A node whose command line is hidden may be either.
        let hidden = proc(60, 1, "node.exe", None, None);
        let hidden = [hidden];
        assert_eq!(held("claude", &hidden), unsure(60));
        assert_eq!(held("codex", &hidden), unsure(60));
        // A claude whose folder can't be read, or one elsewhere whose
        // command line can't.
        let no_folder = proc(61, 1, "claude", Some(&["claude"]), None);
        assert_eq!(held("claude", &[no_folder]), unsure(61));
        let no_args = proc(62, 1, "claude.exe", None, Some("/other"));
        assert_eq!(held("claude", &[no_args]), unsure(62));
        // With two that can't be read, neither is named.
        let two = [
            proc(66, 1, "node", None, None),
            proc(67, 1, "node", None, None),
        ];
        assert_eq!(held("claude", &two), Holder::Unsure { maybe: None });
        // A folder match still wins over not knowing about another one.
        let both = [
            proc(64, 1, "node", None, None),
            proc(65, 1, "claude", Some(&["claude"]), Some("/work/app")),
        ];
        assert_eq!(held("claude", &both), Holder::Folder(by(65)));
    }

    // kennel's tab processes: a shell under kennel (20, 30) running a
    // claude (21, 31) in the session's folder.
    fn two_tabs() -> Vec<Running> {
        vec![
            proc(20, KENNEL, "zsh", Some(&["-zsh"]), Some("/work/app")),
            proc(21, 20, "claude", Some(&["claude"]), Some("/work/app")),
            proc(30, KENNEL, "zsh", Some(&["-zsh"]), Some("/work/app")),
            proc(
                31,
                30,
                "claude",
                Some(&["claude", "-r", OTHER]),
                Some("/work/app"),
            ),
        ]
    }

    #[test]
    fn a_tab_that_reports_another_session_holds_it_only_if_typed_into_since() {
        let running = two_tabs();
        // Typed into since, its report may be older than a /resume.
        let both = tabs(&[(20, OTHER), (30, "another")]);
        assert_eq!(
            who(held_with("claude", &running, &both)),
            Holder::Folder(in_tab(21))
        );
        // With nothing typed since, it is on the session it reported, since
        // only /resume, which takes keys, moves claude onto an older one.
        let mut settled = both.clone();
        settled.settled = [20, 30].into();
        assert_eq!(held_with("claude", &running, &settled), Holder::Free);
        // Only those two: one typed into since still counts.
        settled.settled = [30].into();
        assert_eq!(
            who(held_with("claude", &running, &settled)),
            Holder::Folder(in_tab(21))
        );
        // A claude outside kennel in the folder counts whatever the tabs say.
        let mut outside = running.clone();
        outside.push(proc(40, 1, "claude", Some(&["claude"]), Some("/work/app")));
        settled.settled = [20, 30].into();
        assert_eq!(held("claude", &outside[4..]), Holder::Folder(by(40)));
        assert_eq!(
            who(held_with("claude", &outside, &settled)),
            Holder::Folder(by(40))
        );
        // So does what a settled tab's claude starts: its report is its own.
        let mut child = running.clone();
        child.push(proc(
            22,
            21,
            "claude",
            Some(&["claude", "-p"]),
            Some("/work/app"),
        ));
        assert_eq!(
            who(held_with("claude", &child, &settled)),
            Holder::Folder(in_tab(22))
        );
        // A tab that reports this one has it, even started on another.
        let one = tabs(&[(20, OTHER), (30, SESSION)]);
        assert_eq!(
            who(held_with("claude", &running, &one)),
            Holder::Named(in_tab(31))
        );
        // One that reports nothing yet may, like any claude in the folder.
        let quiet = tabs(&[(20, OTHER)]);
        assert_eq!(
            who(held_with("claude", &running, &quiet)),
            Holder::Folder(in_tab(21))
        );
    }

    // A claude tab (20, 21) whose claude reports another session, and has
    // started `child` (22) from its Bash tool.
    fn tab_running(child: Running) -> (Vec<Running>, OwnTabs) {
        let mut running = two_tabs();
        running.truncate(2);
        running.push(child);
        (running, tabs(&[(20, OTHER)]))
    }

    #[test]
    fn what_a_tabs_claude_starts_holds_the_session_its_command_line_names() {
        let (running, on) = tab_running(proc(
            22,
            21,
            "claude",
            Some(&["claude", "-p", "--resume", SESSION]),
            Some("/elsewhere"),
        ));
        assert_eq!(
            who(held_with("claude", &running, &on)),
            Holder::Named(in_tab(22))
        );
        let (running, on) = tab_running(proc(
            22,
            21,
            "codex",
            Some(&["codex", "resume", SESSION]),
            Some("/elsewhere"),
        ));
        assert_eq!(
            who(held_with("codex", &running, &on)),
            Holder::Named(in_tab(22))
        );
        // The tab's report is its own claude's, not the child's.
        let (running, on) = tab_running(proc(
            22,
            21,
            "claude",
            Some(&["claude", "-p"]),
            Some("/elsewhere"),
        ));
        let reports = tabs(&[(20, SESSION)]);
        assert_eq!(
            who(held_with("claude", &running, &reports)),
            Holder::Named(in_tab(21))
        );
        // Listed before its parent, the child still doesn't take the report.
        let child_first: Vec<Running> = running.iter().rev().cloned().collect();
        assert_eq!(
            who(held_with("claude", &child_first, &reports)),
            Holder::Named(in_tab(21))
        );
        assert_eq!(
            who(held_with("claude", &running[..2], &on)),
            Holder::Folder(in_tab(21))
        );
        // A claude under a program kennel can't read may not be the one the
        // tab started, so the tab's report is not its own: alone, in
        // another folder, it would be Named.
        let running = [
            proc(20, KENNEL, "zsh", Some(&["zsh"]), Some("/elsewhere")),
            proc(21, 20, "node", None, Some("/elsewhere")),
            proc(22, 21, "claude", Some(&["claude"]), Some("/elsewhere")),
        ];
        assert!(matches!(
            held_with("claude", &running, &reports),
            Holder::Unsure { maybe: Some(h) } if h.pid == 21
        ));
        assert_eq!(
            who(held_with(
                "claude",
                &[
                    running[0].clone(),
                    proc(22, 20, "claude", Some(&["claude"]), Some("/elsewhere"))
                ],
                &reports
            )),
            Holder::Named(in_tab(22))
        );
    }

    #[test]
    fn a_program_outside_kennel_is_named_before_a_tab() {
        let mut running = two_tabs();
        running.push(proc(40, 1, "claude", Some(&["claude"]), Some("/work/app")));
        assert_eq!(held("claude", &running), Holder::Folder(by(40)));
        // A tab in the folder still comes before one that may reach it.
        running.pop();
        running.push(proc(
            41,
            1,
            "claude",
            Some(&["claude"]),
            Some("/work/app-2"),
        ));
        assert_eq!(held("claude", &running), Holder::Folder(in_tab(21)));
        // And one outside that names it before a tab that has it.
        running.push(proc(
            42,
            1,
            "claude",
            Some(&["claude", "--resume", SESSION]),
            Some("/elsewhere"),
        ));
        assert_eq!(held("claude", &running), Holder::Named(by(42)));
        let has = tabs(&[(20, SESSION)]);
        assert_eq!(
            who(held_with("claude", &running, &has)),
            Holder::Named(in_tab(21))
        );
        // codex tabs anywhere may hold a codex session, after one outside.
        let codex = [
            proc(50, KENNEL, "codex", Some(&["codex"]), Some("/other")),
            proc(51, 1, "codex", Some(&["codex"]), Some("/more")),
        ];
        assert_eq!(held("codex", &codex), Holder::Reach(by(51)));
        assert_eq!(held("codex", &codex[..1]), Holder::Reach(in_tab(50)));
    }

    #[test]
    fn other_programs_and_other_folders_leave_it_free() {
        let running = [
            proc(
                KENNEL,
                1,
                "kennel-desktop",
                Some(&["kennel-desktop"]),
                Some("/"),
            ),
            proc(70, 1, "vim", Some(&["vim", SESSION]), Some("/work/app")),
            proc(
                71,
                1,
                "node",
                Some(&["node", "server.js"]),
                Some("/work/app"),
            ),
            proc(72, 1, "claude", Some(&["claude"]), Some("/other")),
            proc(73, 1, "launchd", None, None),
        ];
        assert_eq!(held("claude", &running), Holder::Free);
        // A codex only counts for codex sessions.
        let codex = proc(74, 1, "codex", Some(&["codex"]), Some("/work/app"));
        assert_eq!(held("claude", &[codex]), Holder::Free);
    }

    #[test]
    fn command_lines_read_as_their_words() {
        let mut buf = 3i32.to_ne_bytes().to_vec();
        buf.extend_from_slice(b"/usr/local/bin/node\0\0\0\0node\0cli.js\0--resume\0PATH=/bin\0");
        assert_eq!(mac_args(&buf).unwrap(), ["node", "cli.js", "--resume"]);
        assert_eq!(mac_args(&buf[..10]), None);
        // Cut off before the last argument: two words where it says three.
        let cut = buf.len() - "\0--resume\0PATH=/bin\0".len();
        assert_eq!(mac_args(&buf[..cut]), None);
        assert_eq!(
            windows_args(r#""C:\Program Files\nodejs\node.exe" C:\npm\codex.js resume "" x"#),
            [
                r"C:\Program Files\nodejs\node.exe",
                r"C:\npm\codex.js",
                "resume",
                "",
                "x"
            ]
        );
        assert!(may_run_agent("Claude.exe") && may_run_agent("node.exe"));
        assert!(!may_run_agent("explorer.exe"));
    }

    #[test]
    fn a_macs_environment_follows_its_command_line() {
        let mut buf = 2i32.to_ne_bytes().to_vec();
        buf.extend_from_slice(
            b"/bin/sh\0\0\0sh\0-c\0HOME=/h\0KENNEL=1\0KENNEL_TAB_TOKEN=ab12\0\0junk\0",
        );
        let env = mac_env(&buf);
        assert_eq!(
            env,
            [&b"HOME=/h"[..], b"KENNEL=1", b"KENNEL_TAB_TOKEN=ab12"]
        );
        assert_eq!(
            kennel_vars(env.into_iter()),
            [
                ("KENNEL".to_string(), "1".to_string()),
                ("KENNEL_TAB_TOKEN".to_string(), "ab12".to_string())
            ]
        );
        assert!(mac_env(&buf[..3]).is_empty());
    }

    #[test]
    fn only_kennels_own_variables_are_kept() {
        // Your own KENNEL_STATE_DIR, KENNEL_JOBS or KENNEL_DEMO don't count:
        // kennel never sets them on a tab.
        let entries: [&[u8]; 9] = [
            b"PATH=/bin",
            b"KENNELS=3",
            b"KENNEL_SOCKET=/run/k.sock",
            b"KENNEL",
            b"MY_KENNEL=1",
            b"KENNEL_STATE_DIR=/tmp/k",
            b"KENNEL_JOBS=3",
            b"KENNEL_DEMO=picker",
            b"KENNEL_TAB=4",
        ];
        assert_eq!(
            kennel_vars(entries.into_iter()),
            [
                ("KENNEL_SOCKET".to_string(), "/run/k.sock".to_string()),
                ("KENNEL_TAB".to_string(), "4".to_string())
            ]
        );
    }

    #[test]
    fn a_cgroup_counts_as_kennels_own_only_apart_from_its_parent() {
        let app =
            "0::/user.slice/user-1000.slice/user@1000.service/app.slice/app-kennel-81.scope\n";
        let shell =
            "0::/user.slice/user-1000.slice/user@1000.service/app.slice/vte-spawn-2.scope\n";
        assert_eq!(own_cgroup(Some(app), Some(shell)), Some(app.to_string()));
        assert_eq!(own_cgroup(Some(app), None), Some(app.to_string()));
        // Started from that terminal: its cgroup is the terminal's.
        assert_eq!(own_cgroup(Some(shell), Some(shell)), None);
        assert_eq!(own_cgroup(None, Some(shell)), None);
        assert_eq!(own_cgroup(Some(""), Some(shell)), None);
    }

    #[test]
    fn a_callers_parents_end_at_the_first_process_or_a_loop() {
        let parents: std::collections::HashMap<u32, u32> =
            [(50, 40), (40, 30), (30, 1), (1, 0)].into();
        let line = ancestors(50, |pid| parents.get(&pid).copied());
        assert_eq!(line, [40, 30, 1]);
        // A parent that can't be read ends the line there.
        assert_eq!(ancestors(40, |pid| (pid == 40).then_some(30)), [30]);
        // A pid reused into a loop is followed once.
        let looped: std::collections::HashMap<u32, u32> = [(9, 8), (8, 7), (7, 8)].into();
        assert_eq!(ancestors(9, |pid| looped.get(&pid).copied()), [8, 7]);
        assert_eq!(ancestors(5, |_| Some(5)), Vec::<u32>::new());
        assert_eq!(ancestors(5, |pid| Some(pid + 1)).len(), MOST_ANCESTORS);
    }
}
