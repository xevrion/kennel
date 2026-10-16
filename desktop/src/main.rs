mod actions;
mod app;
mod assets;
mod doorbell;
mod notify;
mod prefs;
mod pty;
mod terminal;
mod ui;

use std::path::PathBuf;
use std::process::ExitCode;

use gpui_kit::*;
use kennel::state::{self, Lock};
use kennel::{launch, paths};

use crate::app::Kennel;
use crate::doorbell::Doorbell;
use crate::prefs::Prefs;
use crate::ui::locked::Locked;
use crate::ui::workspace::Workspace;

const USAGE: &str = "\
kennel-desktop: a sidebar of named tabs for your claude, codex and shell sessions

usage: kennel-desktop [DIR]

DIR is where new tabs start (default: the current folder).
Tabs are shared with the kennel TUI, so only one of them runs at a time.";

fn main() -> ExitCode {
    let mut dir = None;
    for arg in std::env::args().skip(1) {
        match arg.as_str() {
            "-h" | "--help" => {
                println!("{USAGE}");
                return ExitCode::SUCCESS;
            }
            "-V" | "--version" => {
                println!("kennel-desktop {}", env!("CARGO_PKG_VERSION"));
                return ExitCode::SUCCESS;
            }
            _ if arg.starts_with('-') => {
                eprintln!("kennel-desktop: unknown option {arg}\n\n{USAGE}");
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
        eprintln!("kennel-desktop: {} is not a folder", default_dir.display());
        return ExitCode::FAILURE;
    }
    let default_dir = default_dir.canonicalize().unwrap_or(default_dir);

    let state_dir = state::dir();
    let lock = match state::lock(&state_dir) {
        Ok(lock) => lock,
        Err(err) => {
            eprintln!(
                "kennel-desktop: could not lock {}: {err}",
                state_dir.display()
            );
            return ExitCode::FAILURE;
        }
    };
    // A kennel window that is already open comes to the front instead. DIR
    // only says where a new window's tabs start, so it has nothing to do.
    if lock.is_none() && doorbell::ring(&state_dir) {
        // The compositor has the last word on raising it, so say what
        // happened for anyone who ran this from a terminal.
        eprintln!("kennel is already running, asked its window to come to the front");
        return ExitCode::SUCCESS;
    }
    let doorbell = lock.as_ref().and_then(|_| doorbell::listen(&state_dir));
    let prefs = prefs::load(&state_dir);
    // Only the instance holding the lock reads tabs.json: loading can move a
    // broken file aside, which must not happen under a running kennel.
    let loaded = match &lock {
        Some(_) => Some(Kennel::load(state_dir, home, default_dir)),
        None => {
            // Launched from a desktop menu nobody sees stderr, so the window
            // says it too.
            eprintln!("kennel is already running");
            None
        }
    };
    run(lock, doorbell, loaded, prefs);
    ExitCode::SUCCESS
}

// The lock is held until run returns, which is when the app quits.
fn run(
    lock: Option<Lock>,
    doorbell: Option<Doorbell>,
    loaded: Option<(Kennel, Option<String>)>,
    prefs: Prefs,
) {
    let rings = doorbell.as_ref().map(|bell| bell.rings.clone());
    gpui_kit::application()
        .with_assets(assets::Assets)
        .run(move |cx| {
            gpui_kit::init(cx);
            assets::load_fonts(cx);
            ui::theme::init(cx);
            actions::bind(cx);
            terminal::bind(cx);
            // Not gpui_kit::open_window: its Root binds tab to focus the next
            // element, and tab belongs to the program in the terminal.
            let opened = match loaded {
                Some((kennel, warning)) => cx
                    .open_window(window_options(&prefs), |window, cx| {
                        cx.new(|cx| Workspace::new(kennel, warning, prefs, window, cx))
                    })
                    .map(|handle| {
                        if let Some(rings) = rings {
                            cx.spawn(async move |cx| {
                                while rings.recv().await.is_ok() {
                                    // On Wayland GPUI makes its own activation
                                    // token, which niri only honors with
                                    // debug { honor-xdg-activation-with-invalid-serial }.
                                    let _ = handle.update(cx, |_, window, _| {
                                        window.activate_window();
                                    });
                                }
                            })
                            .detach();
                        }
                    }),
                None => cx
                    .open_window(window_options(&prefs), |window, cx| {
                        cx.new(|cx| Locked::new(window, cx))
                    })
                    .map(drop),
            };
            if let Err(err) = opened {
                eprintln!("kennel-desktop: could not open a window: {err}");
                cx.quit();
            }
            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();
        });
    // The socket goes first, while the lock still says nobody else listens.
    drop(doorbell);
    drop(lock);
}

fn window_options(prefs: &Prefs) -> WindowOptions {
    let min = size(px(640.), px(400.));
    let saved = size(px(prefs.window_width), px(prefs.window_height));
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds {
            origin: point(px(0.), px(0.)),
            size: saved.max(&min),
        })),
        window_min_size: Some(min),
        titlebar: Some(TitlebarOptions {
            title: Some("kennel".into()),
            ..Default::default()
        }),
        app_id: Some("kennel".into()),
        window_decorations: Some(WindowDecorations::Server),
        ..Default::default()
    }
}
