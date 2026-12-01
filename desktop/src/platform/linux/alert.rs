//! kennel's own two sounds, and the count of tabs waiting on you on the
//! icon, through the launcher entry signal that docks and panels listen for
//! on the session bus kennel already holds for notifications. A dock that
//! doesn't listen shows nothing.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use futures_lite::future::block_on;
use gpui_kit::Window;
use kennel::state;
use zbus::zvariant::{OwnedValue, Value};

use super::notify::Bus;
use crate::platform::Chime;

pub const SOUND_IS: &str = "Kennel's own, three rising notes when it finishes and two when it needs you. None while notifications are paused.";
pub const COUNT_IS: &str = "Count the tabs waiting on you on the app icon";
pub const COUNT_SHOWS: &str = "A number on the icon, in docks and panels that show one";

// The launcher entry names the app by its desktop file, kennel.desktop.
const APP: &str = "application://kennel.desktop";
const INTERFACE: &str = "com.canonical.Unity.LauncherEntry";
const PATH: &str = "/io/github/xevrion/kennel";
const SERVER: &str = "org.freedesktop.Notifications";
const SERVER_PATH: &str = "/org/freedesktop/Notifications";

// Linux has no one sound API, so a file is played by the first of these
// that is installed and plays it: PipeWire's, PulseAudio's, ALSA's, then
// libcanberra's. The first two say it is a notification, so the desktop's
// alert volume and event sound settings apply to it.
const PLAYERS: &[(&str, &[&str])] = &[
    ("pw-play", &["--media-role=Notification"]),
    ("paplay", &["--property=media.role=event"]),
    ("aplay", &["-q"]),
    ("canberra-gtk-play", &["-d", "kennel", "-f"]),
];

// On a thread of its own so the UI never waits for the bus, gsettings or
// the sound. Nothing plays while the desktop says not to disturb.
pub fn chime(chime: Chime, bus: Option<&Bus>) {
    let bus = bus.cloned();
    on_own_thread(move || {
        if bus.as_ref().is_some_and(inhibited) || banners_off() {
            return;
        }
        sound(chime);
    });
}

pub fn play(chime: Chime) {
    on_own_thread(move || sound(chime));
}

fn on_own_thread(work: impl FnOnce() + Send + 'static) {
    let _ = std::thread::Builder::new()
        .name("kennel-chime".into())
        .spawn(work);
}

// kennel's own sound, from its file in the state folder's sounds/, written
// the first time it plays. Where no player plays it, the sound theme's
// "message-new-instant" or "complete" through canberra-gtk-play, at the
// desktop's own volume; a theme without the new message sound plays
// "complete" for both.
fn sound(chime: Chime) {
    static FILES: [OnceLock<Option<PathBuf>>; 2] = [OnceLock::new(), OnceLock::new()];
    let file = FILES[chime as usize]
        .get_or_init(|| crate::platform::sound_file(&state::dir().join("sounds"), chime));
    let length = crate::platform::wav_length(chime.wav());
    if file.as_deref().is_some_and(|file| played(file, length)) {
        return;
    }
    let themed = match chime {
        Chime::Done => false,
        Chime::NeedsYou => theme("message-new-instant"),
    };
    if !themed {
        theme("complete");
    }
}

fn played(file: &Path, length: Duration) -> bool {
    PLAYERS.iter().any(|(program, args)| {
        run(Command::new(program).args(*args).arg(file))
            .is_some_and(|(ok, took)| crate::platform::player_played(ok, took, length))
    })
}

// Whether canberra-gtk-play found the theme's sound and played it.
fn theme(id: &str) -> bool {
    run(Command::new("canberra-gtk-play").args(["-i", id, "-d", "kennel"]))
        .is_some_and(|(ok, _)| ok)
}

// How long a player may take before it is taken for stuck: pw-play waits
// for ever for an audio device that isn't there.
const STUCK: Duration = Duration::from_secs(3);

// Whether the program finished without an error, and how long it ran.
// None when it isn't installed, or was stuck and has been stopped.
fn run(command: &mut Command) -> Option<(bool, Duration)> {
    let started = Instant::now();
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Some((status.success(), started.elapsed())),
            Ok(None) if started.elapsed() < STUCK => std::thread::sleep(Duration::from_millis(50)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
}

// KDE's notification server, and others that follow it, say whether Do Not
// Disturb is on as the Inhibited property. Servers without it answer with
// an error, read as not inhibited.
fn inhibited(bus: &Bus) -> bool {
    let get = bus.call_method(
        Some(SERVER),
        SERVER_PATH,
        Some("org.freedesktop.DBus.Properties"),
        "Get",
        &(SERVER, "Inhibited"),
    );
    let Ok(reply) = block_on(get) else {
        return false;
    };
    let Ok(value) = reply.body().deserialize::<OwnedValue>() else {
        return false;
    };
    Value::from(value).downcast_ref::<bool>().unwrap_or(false)
}

// GNOME keeps Do Not Disturb as its notifications' show-banners setting.
// Elsewhere gsettings is missing or has no such key, read as not paused.
fn banners_off() -> bool {
    let read = Command::new("gsettings")
        .args(["get", "org.gnome.desktop.notifications", "show-banners"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output();
    read.is_ok_and(|read| {
        read.status.success()
            && crate::platform::banners_off(&String::from_utf8_lossy(&read.stdout))
    })
}

// Hands the count to a thread that sends only the newest on the bus, so the
// UI never waits on it. The thread sleeps on its channel between counts.
// Without the bus yet, nothing is sent and the count is asked again later.
pub fn show_count(
    waiting: usize,
    _grew: bool,
    bus: Option<&Bus>,
    _window: Option<&Window>,
) -> bool {
    static COUNTS: OnceLock<Option<Sender<(Bus, usize)>>> = OnceLock::new();
    let Some(bus) = bus else {
        return false;
    };
    let counts = COUNTS.get_or_init(|| {
        let (send, heard) = channel();
        std::thread::Builder::new()
            .name("kennel-badge".into())
            .spawn(move || announce(heard))
            .ok()
            .map(|_| send)
    });
    counts
        .as_ref()
        .is_some_and(|counts| counts.send((bus.clone(), waiting)).is_ok())
}

fn announce(heard: Receiver<(Bus, usize)>) {
    while let Ok(mut newest) = heard.recv() {
        while let Ok(newer) = heard.try_recv() {
            newest = newer;
        }
        let (bus, waiting) = newest;
        let properties = HashMap::from([
            ("count", Value::from(waiting as i64)),
            ("count-visible", Value::from(waiting > 0)),
        ]);
        let body = (APP, properties);
        let _ = block_on(bus.emit_signal(None::<&str>, PATH, INTERFACE, "Update", &body));
    }
}
