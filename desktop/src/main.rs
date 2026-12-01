// No console window of its own on Windows; the command line's forms borrow
// the terminal's (platform::console). The one cfg outside the platform
// modules, since only the crate root can say it.
#![cfg_attr(all(windows, not(test)), windows_subsystem = "windows")]

mod actions;
mod api;
mod app;
mod assets;
mod attention;
mod awake;
mod brake;
mod clock;
mod commits;
mod doorbell;
mod drill;
#[cfg(feature = "holder")]
mod holder;
mod images;
mod keymap_file;
mod keys;
mod log;
mod lsp;
mod names;
mod notify;
mod open_file;
mod placement;
mod platform;
mod prefs;
mod procs;
mod profile;
mod prompts;
mod pty;
mod queue;
mod race;
mod receipt;
mod recover;
mod resume_at;
mod runaway;
mod spend;
mod statusline;
mod terminal;
mod tray;
mod tripwire;
mod turns;
mod ui;
mod undo;
mod usage;
mod why;
mod writes;

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::*;
use kennel::agents::{self, Program};
use kennel::provider::Provider;
use kennel::state::{self, Lock};
use kennel::{launch, paths};

use crate::app::Kennel;

use crate::doorbell::{Answer, Doorbell, Open, Quit, Quitting, Resume, Ring};
use crate::platform::console;
use crate::prefs::Prefs;
use crate::ui::locked::Locked;
use crate::ui::workspace::{Workspace, window_options};

const USAGE: &str = "\
kennel-desktop: a sidebar of named tabs for your Claude, Codex and shell sessions

usage: kennel-desktop [DIR]
       kennel-desktop open [DIR] [--claude | --codex | --shell | --agent NAME] [--name NAME]
                           [--folder NAME] [--task TEXT]
       kennel-desktop quit [--force]
       kennel-desktop why FILE[:LINE[-END]] [--open] [--json]
       kennel-desktop log [FOLDER] [--since TIME] [--file FILE] [--json]
       kennel-desktop usage [FOLDER] [--since 7d|14d|30d] [--by project|session|day] [--json]
       kennel-desktop commits [FOLDER] [--dry-run]
       kennel-desktop recover FOLDER [--since TIME]
       kennel-desktop drill [--keep]
       kennel-desktop lsp
       kennel-desktop tabs | waiting | events [--json]

DIR is where new tabs start (default: the current folder). With Kennel already
running, `kennel-desktop DIR` opens a new tab there instead.

open adds a tab in DIR to the running Kennel and shows its window, or starts
Kennel with that tab. It runs Claude, Codex, a shell or an agent you added in
Settings (--agent claude, codex, shell or its name; default: what the
settings page picked), named NAME in the sidebar. --folder NAME puts it in
the sidebar folder called NAME, made if there is none. --task starts a new Claude or Codex
session on TEXT as its first message; a shell or another agent gets TEXT
typed in on one line, without Enter.

quit asks the running Kennel to quit. While tabs run it asks in its window
first, as its quit key does, --force or not: anything running as you can send
it.

why says which Claude or Codex session wrote those lines of FILE, when, and
what you had asked it; --open opens that session in a tab, and --json is for
editors (kennel-desktop why --help says more).

log lists what the Claude and Codex sessions did in FOLDER's project, newest
first: each thing you asked, the files its answer changed and every command it
ran (kennel-desktop log --help says more).

usage says which project and which session used how much of what each account
used over the last 7, 14 or 30 days, as shares of the token counts in its
transcripts, not a percent of your plan (kennel-desktop usage --help says
more).

commits splits the uncommitted changes in FOLDER's Git checkout into one commit
per session that made them, and one for the lines no session wrote. It shows
the plan and commits only when you say yes; nothing is pushed (kennel-desktop
commits --help says more).

recover rebuilds files Claude sessions wrote in FOLDER's project that are gone
or differ now, byte for byte from what the sessions recorded, into a new folder
beside it, never into FOLDER (kennel-desktop recover --help says more).

drill shows undo and the brake working on this machine, on a throwaway project in
Kennel's state folder, and prints a report to paste into an issue.

lsp is a language server for editors: hover a line to see which session wrote
it. The editor starts it; it talks over its standard input and output.

tabs lists your tabs and what each is doing, waiting the ones waiting on you,
and events prints each change as it happens, for scripts with --json
(kennel-desktop tabs --help says more).

Closing the window leaves running tabs running (a switch in Settings); open
Kennel again to see them, and quit with Alt+Q or Ctrl+Shift+Q on Linux,
Ctrl+Shift+Q on Windows or ⌘Q on a Mac. Only one Kennel runs at a time, its
old terminal UI included.";

// How long `quit` waits for kennel to be gone before saying it is.
const QUIT_WAIT: Duration = Duration::from_secs(5);

// What the command line asks for.
#[derive(Debug, Default, PartialEq)]
struct Args {
    dir: Option<PathBuf>,
    // `open`: a new tab, whether kennel is running or not.
    open: bool,
    program: Option<Program>,
    name: Option<String>,
    // The sidebar folder, by name, and the task the tab starts on.
    folder: Option<String>,
    task: Option<String>,
}

enum Parsed {
    Run(Args),
    // `quit`, and whether to skip the question.
    Quit(bool),
    Help,
    Version,
}

fn parse_args(args: impl IntoIterator<Item = String>) -> Result<Parsed, String> {
    let mut parsed = Args::default();
    let mut args = args.into_iter().peekable();
    if args.peek().is_some_and(|a| a == "quit") {
        args.next();
        let mut force = false;
        for arg in args {
            match arg.as_str() {
                "-h" | "--help" => return Ok(Parsed::Help),
                "--force" => force = true,
                _ => return Err(format!("quit takes --force and nothing else, not {arg}")),
            }
        }
        return Ok(Parsed::Quit(force));
    }
    if args.peek().is_some_and(|a| a == "open") {
        args.next();
        parsed.open = true;
    }
    while let Some(arg) = args.next() {
        let provider = match arg.as_str() {
            "-h" | "--help" => return Ok(Parsed::Help),
            "-V" | "--version" => return Ok(Parsed::Version),
            "--claude" => Some(Provider::Claude),
            "--codex" => Some(Provider::Codex),
            "--shell" => Some(Provider::Shell),
            _ => None,
        };
        let valued = ["--name", "--agent", "--folder", "--task"]
            .into_iter()
            .find_map(|option| {
                let value = match arg.strip_prefix(option)?.strip_prefix('=') {
                    Some(value) => Some(value.to_string()),
                    None if arg == option => args.next(),
                    None => return None,
                };
                Some((option, value))
            });
        if (provider.is_some() || valued.is_some()) && !parsed.open {
            return Err(format!(
                "{arg} goes with open: kennel-desktop open DIR {arg}"
            ));
        }
        if let Some(provider) = provider {
            parsed.set_program(Program::Builtin(provider))?;
        } else if let Some((option, value)) = valued {
            let value = value.ok_or_else(|| format!("{option} needs a value"))?;
            let value = Some(value.trim().to_string()).filter(|v| !v.is_empty());
            match (option, value) {
                ("--agent", None) => return Err("--agent needs an agent's name".into()),
                ("--agent", Some(agent)) => parsed.set_program(program_named(agent))?,
                ("--folder", folder) => parsed.folder = folder,
                ("--task", task) => parsed.task = task,
                (_, name) => parsed.name = name,
            }
        } else if arg.starts_with('-') {
            return Err(format!("unknown option {arg}"));
        } else if parsed.dir.replace(PathBuf::from(&arg)).is_some() {
            return Err("one folder at a time".into());
        }
    }
    Ok(Parsed::Run(parsed))
}

// claude, codex and shell by name, else an agent added in settings.
fn program_named(name: String) -> Program {
    Provider::ALL
        .into_iter()
        .find(|p| p.label() == name)
        .map_or(Program::Agent(name), Program::Builtin)
}

impl Args {
    fn set_program(&mut self, program: Program) -> Result<(), String> {
        match self.program.replace(program.clone()) {
            Some(before) if before != program => Err("one agent at a time".into()),
            _ => Ok(()),
        }
    }
}

// What a refusal before any ring says about `open --agent NAME`: the
// running kennel would only refuse it later, where no script sees why.
fn check_agent(program: Option<&Program>, state_dir: &Path) -> Result<(), String> {
    let Some(Program::Agent(name)) = program else {
        return Ok(());
    };
    if agents::find(&agents::peek(state_dir), name).is_some() {
        return Ok(());
    }
    Err(format!(
        "Kennel has no agent called {name}: use claude, codex or shell, \
         or add {name} in Settings › Agents first"
    ))
}

fn main() -> ExitCode {
    // What claude tabs run as their status line; it starts no window and
    // takes no lock, and must be quick.
    if std::env::args().nth(1).as_deref() == Some(statusline::ARG) {
        return statusline::run();
    }
    // An editor's language server: it talks over the pipes the editor gave
    // it, so it borrows no console.
    if std::env::args().nth(1).as_deref() == Some(lsp::ARG) {
        return lsp::main(std::env::args().skip(2));
    }
    if std::env::args().nth(1).as_deref() == Some(log::ARG) {
        console::attach_parent_console();
        return log::main(std::env::args().skip(2));
    }
    if std::env::args().nth(1).as_deref() == Some(spend::ARG) {
        console::attach_parent_console();
        return spend::main(std::env::args().skip(2));
    }
    if std::env::args().nth(1).as_deref() == Some(recover::ARG) {
        console::attach_parent_console();
        return recover::main(std::env::args().skip(2));
    }
    if std::env::args().nth(1).as_deref() == Some(drill::ARG) {
        console::attach_parent_console();
        return drill::main(std::env::args().skip(2));
    }
    // `tabs`, `waiting` and `events` only read, print and exit, and are
    // quick enough for a status bar to run every few seconds.
    let read = [api::TABS, api::WAITING, api::EVENTS]
        .into_iter()
        .find(|&what| std::env::args().nth(1).as_deref() == Some(what));
    if let Some(what) = read {
        console::attach_parent_console();
        return api::main(what, std::env::args().skip(2));
    }
    // The holder spike: no window, no lock on tabs.json, none of the app's
    // startup. Only the forms that print borrow the terminal's console, so
    // closing that terminal can't take the holder along.
    #[cfg(feature = "holder")]
    if std::env::args().nth(1).as_deref() == Some(holder::ARG) {
        if std::env::args().nth(2).as_deref() != Some("serve") {
            console::attach_parent_console();
        }
        return holder::cli::run(std::env::args().skip(2));
    }
    if std::env::args().nth(1).as_deref() == Some(commits::ARG) {
        console::attach_parent_console();
        return commits::main(std::env::args().skip(2));
    }
    // Startup is timed from here to the window's first frame, for the
    // footprint card in settings. It reads the clock and starts no thread.
    procs::started();
    profile::begin();
    // `why` prints and exits, or with --open goes on as `open` does, with a
    // session for the tab.
    let mut resume: Option<Resume> = None;
    let parsed = if std::env::args().nth(1).as_deref() == Some(why::ARG) {
        console::attach_parent_console();
        match why::main(std::env::args().skip(2)) {
            why::Outcome::Done(code) => return code,
            why::Outcome::Open(asked) => {
                let args = Args {
                    dir: Some(asked.dir.clone()),
                    ..Args::default()
                };
                resume = Some(asked);
                Ok(Parsed::Run(args))
            }
        }
    } else {
        parse_args(std::env::args().skip(1))
    };
    // Every form but starting the app prints and exits.
    if !matches!(parsed, Ok(Parsed::Run(_))) {
        console::attach_parent_console();
    }
    let args = match parsed {
        Ok(Parsed::Run(args)) => args,
        Ok(Parsed::Quit(force)) => return quit(force),
        Ok(Parsed::Help) => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        Ok(Parsed::Version) => {
            println!("kennel-desktop {}", env!("CARGO_PKG_VERSION"));
            return ExitCode::SUCCESS;
        }
        Err(err) => {
            eprintln!("kennel-desktop: {err}\n\n{USAGE}");
            return ExitCode::FAILURE;
        }
    };
    // Before anything reads the environment or starts a thread.
    profile::step("command line");
    platform::env::adopt_login_environment();
    profile::step("login shell's environment");
    let home = launch::home();
    let default_dir = match &args.dir {
        Some(d) => paths::expand_home(&d.to_string_lossy(), &home),
        None => std::env::current_dir().unwrap_or_else(|_| home.clone()),
    };
    if !default_dir.is_dir() {
        console::attach_parent_console();
        eprintln!("kennel-desktop: {} is not a folder", default_dir.display());
        return ExitCode::FAILURE;
    }
    let default_dir = kennel::platform::canonical(&default_dir);
    let open = Open {
        dir: default_dir.clone(),
        program: args.program.clone(),
        name: args.name.clone(),
        folder: args.folder.clone(),
        task: args.task.clone(),
    };

    let state_dir = state::dir();
    let lock = match state::lock_at_start(&state_dir) {
        Ok(lock) => lock,
        Err(err) => {
            console::attach_parent_console();
            eprintln!(
                "kennel-desktop: couldn't lock {}: {err}",
                state_dir.display()
            );
            return ExitCode::FAILURE;
        }
    };
    profile::step("folder and lock");
    // A kennel that is already running shows its window instead, with a new
    // tab in DIR if one was named.
    let asks_for_tab = args.open || resume.is_some() || (lock.is_none() && args.dir.is_some());
    let checked = match &resume {
        Some(resume) => resume.check(),
        None => open
            .check()
            .and_then(|()| check_agent(open.program.as_ref(), &state_dir)),
    };
    if let (true, Err(err)) = (asks_for_tab, checked) {
        console::attach_parent_console();
        eprintln!("kennel-desktop: {err}");
        return ExitCode::FAILURE;
    }
    // A profiling run against the state folder of a kennel that is running
    // would only bring that kennel's window up; say so and leave it be.
    if lock.is_none() && profile::on() {
        console::attach_parent_console();
        eprintln!(
            "kennel-desktop: Kennel is running with this state folder; \
             profile with KENNEL_STATE_DIR set to a throwaway folder"
        );
        return ExitCode::FAILURE;
    }
    if lock.is_none() {
        let ask = match &resume {
            Some(resume) => Ring::Session(resume.clone()),
            None if asks_for_tab => Ring::Open(open.clone()),
            None => Ring::Focus,
        };
        // The compositor has the last word on raising the window, so say
        // what happened for anyone who ran this from a terminal.
        let answer = doorbell::ring(&state_dir, &ask);
        if matches!(answer, Answer::Done | Answer::AsksYou | Answer::Refused(_)) {
            console::attach_parent_console();
        }
        match answer {
            Answer::Done => {
                match ask {
                    Ring::Focus => {
                        eprintln!("Kennel is already running, asked it to show its window")
                    }
                    Ring::Open(open) if open.task.is_some() => eprintln!(
                        "asked the running Kennel to open a tab in {} with the task",
                        default_dir.display()
                    ),
                    Ring::Open(_) => eprintln!(
                        "asked the running Kennel to open a tab in {}",
                        default_dir.display()
                    ),
                    Ring::Session(resume) => {
                        eprintln!("asked the running Kennel to open session {}", resume.id)
                    }
                    Ring::Usage(..) | Ring::Quit(_) | Ring::Asked(_) => {}
                }
                return ExitCode::SUCCESS;
            }
            // Rung from a program in one of kennel's own tabs.
            Answer::AsksYou => {
                eprintln!(
                    "this runs in one of Kennel's tabs, so Kennel asks in its window before \
                     it opens anything"
                );
                return ExitCode::SUCCESS;
            }
            // Only a kennel-desktop from before `why` refuses a session.
            Answer::Refused(why) if why == doorbell::UNKNOWN && resume.is_some() => {
                eprintln!(
                    "kennel-desktop: the running Kennel is older than why --open; \
                     resume the session with “Open a session” there"
                );
                return ExitCode::FAILURE;
            }
            // Nor a tab with a task, a folder or an agent of your own.
            Answer::Refused(why) if why == doorbell::UNKNOWN && matches!(ask, Ring::Open(_)) => {
                eprintln!(
                    "kennel-desktop: the running Kennel is older than open --task, \
                     --folder and --agent; quit it and start it again"
                );
                return ExitCode::FAILURE;
            }
            Answer::Refused(why) => {
                eprintln!("kennel-desktop: the running Kennel said: {why}");
                return ExitCode::FAILURE;
            }
            Answer::Nobody | Answer::Silent | Answer::Quit(_) => {}
        }
    }
    profile::step("doorbell ring");
    let doorbell = lock.as_ref().and_then(|_| doorbell::listen(&state_dir));
    profile::step("doorbell listen");
    // Only the instance holding the lock loads desktop.json and tabs.json:
    // loading can move a broken file aside, which must not happen under a
    // running kennel.
    let (prefs, prefs_trouble) = match &lock {
        Some(_) => prefs::load(&state_dir),
        None => (prefs::peek(&state_dir), None),
    };
    profile::step("desktop.json");
    keys::load(&state_dir);
    profile::step("keys.json");
    let loaded = match &lock {
        Some(_) => {
            let (mut kennel, warning) = Kennel::load(state_dir, home, default_dir);
            kennel.prefs_unread = prefs_trouble.as_ref().is_some_and(|t| t.unread);
            let warnings: Vec<String> = prefs_trouble
                .map(|t| t.text)
                .into_iter()
                .chain(warning)
                .collect();
            Some((kennel, (!warnings.is_empty()).then(|| warnings.join("\n"))))
        }
        None => {
            // Launched from a desktop menu nobody sees stderr, so the window
            // says it too.
            eprintln!("Kennel is already running");
            None
        }
    };
    profile::step("tabs.json, agents and closed tabs");
    run(
        lock,
        doorbell,
        loaded,
        prefs,
        args.open.then_some(open),
        resume,
    );
    ExitCode::SUCCESS
}

// `kennel-desktop quit`: rings the running kennel and says what it does.
fn quit(force: bool) -> ExitCode {
    let state_dir = state::dir();
    // Without a lock file kennel has never run here, and taking the lock
    // just to find that out would create the state folder.
    if !state_dir.join("lock").exists() {
        eprintln!("Kennel is not running");
        return ExitCode::SUCCESS;
    }
    match state::held(&state_dir) {
        Ok(false) => {
            eprintln!("Kennel is not running");
            return ExitCode::SUCCESS;
        }
        Ok(true) => {}
        Err(err) => {
            eprintln!(
                "kennel-desktop: couldn't lock {}: {err}",
                state_dir.display()
            );
            return ExitCode::FAILURE;
        }
    }
    match doorbell::ring(&state_dir, &Ring::Quit(Quit::new(force))) {
        Answer::Quit(Quitting::Now) => {
            if gone(&state_dir) {
                eprintln!("Kennel quit");
            } else {
                eprintln!("asked Kennel to quit, and it is still stopping its tabs");
            }
            ExitCode::SUCCESS
        }
        Answer::Quit(Quitting::AsksFirst(tabs)) => {
            let tabs = match tabs {
                1 => "1 tab is".to_string(),
                n => format!("{n} tabs are"),
            };
            eprintln!("{tabs} running, so Kennel asks in its window first");
            ExitCode::SUCCESS
        }
        Answer::Done | Answer::AsksYou => {
            eprintln!("asked Kennel to quit");
            ExitCode::SUCCESS
        }
        // Only a kennel-desktop from before this command refuses a quit.
        Answer::Refused(why) if why == doorbell::UNKNOWN => {
            eprintln!(
                "kennel-desktop: the running Kennel is older than the quit command, \
                 so quit it from its window"
            );
            ExitCode::FAILURE
        }
        Answer::Refused(why) => {
            eprintln!("kennel-desktop: the running Kennel said: {why}");
            ExitCode::FAILURE
        }
        // The lock is held and nothing listens: kennel's old terminal UI, or a
        // kennel-desktop that could not open its socket.
        Answer::Nobody => {
            eprintln!(
                "kennel-desktop: Kennel is running but does not listen for commands. \
                 If it is Kennel's old terminal UI, quit it there."
            );
            ExitCode::FAILURE
        }
        // It listened but did not answer: busy or hung. If busy, the request
        // is still queued and kennel acts on it later.
        Answer::Silent => {
            eprintln!("kennel-desktop: Kennel did not answer in time");
            ExitCode::FAILURE
        }
    }
}

// Whether the running kennel let go of its lock within QUIT_WAIT.
fn gone(state_dir: &Path) -> bool {
    let start = Instant::now();
    while start.elapsed() < QUIT_WAIT {
        if let Ok(false) = state::held(state_dir) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    false
}

// The lock is held until run returns, which is when the app quits.
fn run(
    lock: Option<Lock>,
    doorbell: Option<Doorbell>,
    loaded: Option<(Kennel, Option<String>)>,
    prefs: Prefs,
    open: Option<Open>,
    // From `why --open`: opened once the window is up.
    resume: Option<Resume>,
) {
    let rings = doorbell.as_ref().map(|bell| bell.rings.clone());
    let board = doorbell.as_ref().map(|bell| bell.board.clone());
    let listens = doorbell.is_some();
    // kennel decides when to quit: closing the last window can leave tabs
    // running.
    let mut app = gpui_kit::application()
        .with_quit_mode(QuitMode::Explicit)
        .with_assets(assets::Assets);
    // Timing startup opens no window, nor on a Mac a Dock icon (profile.rs).
    if profile::on() {
        app = app.with_windowing(WindowingRequest::Headless);
    }
    // A click on kennel in the Dock opens its window again when it is
    // closed, as `kennel-desktop` from a terminal does, and brings it
    // forward when it isn't. Only the Mac asks.
    let reopens: Rc<RefCell<Option<WeakEntity<Workspace>>>> = Rc::default();
    app.on_reopen({
        let reopens = reopens.clone();
        move |cx| {
            let workspace = reopens.borrow().as_ref().and_then(|w| w.upgrade());
            if let Some(workspace) = workspace {
                Workspace::reveal(&workspace, cx, |_, _, _| {});
            }
        }
    });
    // Also while the mini window is up, which AppKit counts as visible.
    platform::window::reopen_always();
    profile::step("gpui's application");
    app.run(move |cx| {
        profile::step("gpui's launch");
        // First, so the installed fonts are listed while gpui-kit starts.
        let mut installed = assets::load_fonts(cx);
        profile::step("fonts kennel carries");
        gpui_kit::init(cx);
        profile::step("gpui-kit init");
        // Before any window, which on Windows takes its taskbar
        // grouping from the identity its toasts go by.
        notify::identify(cx);
        assets::pick_terminal_family(&prefs.font_family, &mut installed);
        profile::step("terminal font family");
        // Before the theme, which hands gpui-component sizes at it.
        ui::style::set_scale(prefs.interface_scale());
        ui::theme::init(&prefs, &mut installed, cx);
        profile::step("theme");
        actions::bind(cx);
        terminal::bind(cx);
        ui::quicklook::bind(cx);
        profile::step("keys bound");
        // After the keys, so the menus show them.
        platform::window::app_menus(cx);
        platform::window::read_title_clicks(cx);
        profile::step("menus");
        // Before the window, so its first frame already moves as the
        // system asks.
        platform::follow_motion(cx);
        if profile::on() {
            profile::report();
            eprintln!(
                "terminal font {}, interface font {}",
                terminal::family(),
                component::theme::Theme::global(cx).font_family
            );
            cx.quit();
            return;
        }
        let saved = placement::Saved::from_prefs(&prefs);
        let options = window_options(placement::place(&saved, cx));
        let tray = prefs.tray;
        // Not gpui_kit::open_window: its Root binds tab to focus the next
        // element, and tab belongs to the program in the terminal.
        let opened = match loaded {
            Some((kennel, warning)) => cx
                .open_window(options, |window, cx| {
                    // gpui runs these as a frame starts, before drawing it.
                    // The first runs as the first frame starts, so the one
                    // it sets runs as the second starts, once the first has
                    // been presented.
                    window.on_next_frame(|window, _| window.on_next_frame(|_, _| procs::drawn()));
                    cx.new(|cx| Workspace::new(kennel, warning, prefs, open, listens, window, cx))
                })
                .and_then(|handle| handle.entity(cx))
                .map(Some),
            None => cx
                .open_window(options, |window, cx| {
                    cx.new(|cx| Locked::new(prefs, window, cx))
                })
                .map(|_| None),
        };
        let workspace = match opened {
            Ok(workspace) => workspace,
            Err(err) => {
                eprintln!("kennel-desktop: couldn't open a window: {err}");
                cx.quit();
                return;
            }
        };
        if let (Some(workspace), true) = (&workspace, tray) {
            ui::tray_model::start(workspace, cx);
        }
        if let (Some(workspace), Some(board)) = (&workspace, board) {
            ui::api_model::start(workspace, board, cx);
        }
        if let Some(workspace) = &workspace {
            ui::badge::start(workspace, cx);
            // With the tray or without it: the Dock is always there.
            ui::dock_menu::start(workspace, cx);
            // After the main window, which keeps the keys.
            Workspace::open_mini_at_start(workspace, cx);
            *reopens.borrow_mut() = Some(workspace.downgrade());
            when_windowless(workspace, cx);
            // Finding its transcript can walk all of ~/.codex/sessions, so
            // off this thread and after the window is up, as for a ring.
            if let Some(resume) = resume {
                let workspace = workspace.clone();
                cx.spawn(async move |cx| {
                    let session = cx.background_spawn(async move { resume.session() }).await;
                    cx.update(|cx| {
                        Workspace::reveal(&workspace, cx, move |this, window, cx| {
                            this.open_asked(session, window, cx)
                        })
                    })
                })
                .detach();
            }
        }
        if let (Some(workspace), Some(rings)) = (workspace.clone(), rings) {
            cx.spawn(async move |cx| {
                while let Ok(ring) = rings.recv().await {
                    cx.update(|cx| match ring {
                        Ring::Focus => Workspace::reveal(&workspace, cx, |_, _, _| {}),
                        Ring::Open(open) => {
                            Workspace::reveal(&workspace, cx, move |this, window, cx| {
                                this.open_dir(open, window, cx)
                            })
                        }
                        // The tab that has the session, or a new one for it.
                        // Finding its transcript can walk all of
                        // ~/.codex/sessions, so not on this thread.
                        Ring::Session(resume) => {
                            let workspace = workspace.clone();
                            cx.spawn(async move |cx| {
                                let session =
                                    cx.background_spawn(async move { resume.session() }).await;
                                cx.update(|cx| {
                                    Workspace::reveal(&workspace, cx, move |this, window, cx| {
                                        this.open_asked(session, window, cx)
                                    })
                                })
                            })
                            .detach()
                        }
                        // Heard quietly: a status line never brings the
                        // window up.
                        Ring::Usage(token, report) => {
                            workspace.update(cx, |this, cx| this.heard_usage(&token, report, cx))
                        }
                        Ring::Quit(quit) => Workspace::asked_to_quit(&workspace, quit, cx),
                        Ring::Asked(asked) => Workspace::asked_from_tab(&workspace, asked, cx),
                    });
                }
            })
            .detach();
        }
        // This keeps the workspace alive with no window open, and quits
        // once the last window closes with nothing left running.
        // The mini window alone keeps nothing running: it goes too.
        cx.on_window_closed(move |cx, _| {
            let keeps_running = workspace
                .as_ref()
                .is_some_and(|w| w.read(cx).keeps_running());
            let only_mini = cx.windows().iter().all(|w| {
                workspace
                    .as_ref()
                    .is_some_and(|ws| ws.read(cx).is_mini(w.window_id()))
            });
            if only_mini && !keeps_running {
                cx.quit();
            }
        })
        .detach();
    });
    // The socket goes first, while the lock still says nobody else listens.
    drop(doorbell);
    drop(lock);
}

// Quit and settings from the Mac's menu bar while the window is closed,
// when no window is there to take them: quit as `kennel-desktop quit` does,
// asking in the window while tabs run, and settings in the window brought
// back. With the window open, its own handlers run instead. The mini window
// has no handler in any window, so its key and menu item always end here.
fn when_windowless(workspace: &Entity<Workspace>, cx: &mut App) {
    let weak = workspace.downgrade();
    cx.on_action(move |_: &actions::Quit, cx| {
        if let Some(workspace) = weak.upgrade() {
            Workspace::asked_to_quit(&workspace, Quit::new(false), cx);
        }
    });
    let weak = workspace.downgrade();
    cx.on_action(move |_: &actions::ToggleMini, cx| {
        if let Some(workspace) = weak.upgrade() {
            Workspace::toggle_mini(&workspace, cx);
        }
    });
    let weak = workspace.downgrade();
    cx.on_action(move |_: &actions::Settings, cx| {
        if let Some(workspace) = weak.upgrade() {
            Workspace::reveal(&workspace, cx, |this, window, cx| {
                this.settings(&actions::Settings, window, cx)
            });
        }
    });
}

// Text a test writes with `/` as this system shows it: `~/a/b` reads
// `~\a\b` on Windows, as paths::tilde writes it there.
#[cfg(test)]
fn shown(text: &str) -> String {
    text.replace('/', &kennel::platform::SEPARATORS[0].to_string())
}

// `rel`, written with `/`, from the root of the system's disk: a path
// every system reads as whole (on Windows /home has no drive).
#[cfg(test)]
fn whole(rel: &str) -> PathBuf {
    let temp = std::env::temp_dir();
    let root = temp.ancestors().last().unwrap_or(Path::new("/"));
    under(root, rel)
}

// `rel`, written with `/`, under `base` the way this system joins paths.
#[cfg(test)]
fn under(base: &Path, rel: &str) -> PathBuf {
    rel.split('/')
        .fold(base.to_path_buf(), |path, part| path.join(part))
}

#[cfg(test)]
mod tests {
    // Not super::*: that brings in GPUI's own test attribute.
    use super::{Args, Parsed, PathBuf, Program, Provider, check_agent, parse_args};

    fn parse(line: &str) -> Result<Args, String> {
        match parse_args(line.split_whitespace().map(String::from))? {
            Parsed::Run(args) => Ok(args),
            _ => Err("not a run".into()),
        }
    }

    #[test]
    fn plain_and_open_forms_are_read() {
        assert_eq!(parse(""), Ok(Args::default()));
        let dir = parse("~/Coding").unwrap();
        assert_eq!(dir.dir, Some(PathBuf::from("~/Coding")));
        assert!(!dir.open);
        let open = parse("open --codex --name api ~/Coding").unwrap();
        assert!(open.open);
        assert_eq!(open.program, Some(Program::Builtin(Provider::Codex)));
        assert_eq!(open.name.as_deref(), Some("api"));
        assert_eq!(open.dir, Some(PathBuf::from("~/Coding")));
        let bare = parse("open --name=x").unwrap();
        assert_eq!((bare.dir, bare.name.as_deref()), (None, Some("x")));
        // Only the first word is the command: a folder can be called open.
        assert_eq!(parse("open open").unwrap().dir, Some(PathBuf::from("open")));
    }

    #[test]
    fn open_takes_a_task_a_folder_and_an_agent() {
        let words = [
            "open",
            "~/api",
            "--task",
            "fix the login test",
            "--folder=acme",
        ];
        let Ok(Parsed::Run(args)) = parse_args(words.map(String::from)) else {
            panic!("not read");
        };
        assert_eq!(args.task.as_deref(), Some("fix the login test"));
        assert_eq!(args.folder.as_deref(), Some("acme"));
        assert_eq!(args.dir, Some(PathBuf::from("~/api")));
        assert_eq!(args.program, None);
        let mine = parse("open --agent opencode").unwrap();
        assert_eq!(mine.program, Some(Program::Agent("opencode".into())));
        // The built-ins by name too, and the same one twice is still one.
        let codex = parse("open --agent codex --codex").unwrap();
        assert_eq!(codex.program, Some(Program::Builtin(Provider::Codex)));
        assert!(parse("open --agent opencode --claude").is_err());
        assert!(parse("open --agent=").is_err());
        assert!(parse("open --task").is_err());
        // A blank task is no task.
        assert_eq!(parse("open --task=").unwrap().task, None);
        assert!(parse("--task go").is_err());
        assert!(parse("--folder acme").is_err());
    }

    #[test]
    fn an_agent_kennel_does_not_have_is_refused_before_any_ring() {
        let tmp = tempfile::tempdir().unwrap();
        let mine = Program::Agent("opencode".into());
        assert!(check_agent(None, tmp.path()).is_ok());
        assert!(check_agent(Some(&Program::Builtin(Provider::Shell)), tmp.path()).is_ok());
        let refused = check_agent(Some(&mine), tmp.path()).unwrap_err();
        assert!(refused.contains("no agent called opencode"));
        let added = kennel::agents::Agent {
            name: "opencode".into(),
            command: "opencode".into(),
            ..Default::default()
        };
        kennel::agents::save(tmp.path(), &[added]).unwrap();
        assert!(check_agent(Some(&mine), tmp.path()).is_ok());
    }

    #[test]
    fn quit_takes_only_force() {
        let words = |line: &str| {
            line.split_whitespace()
                .map(String::from)
                .collect::<Vec<_>>()
        };
        assert!(matches!(parse_args(words("quit")), Ok(Parsed::Quit(false))));
        assert!(matches!(
            parse_args(words("quit --force")),
            Ok(Parsed::Quit(true))
        ));
        assert!(parse_args(words("quit ~/a")).is_err());
        assert!(parse_args(words("quit --codex")).is_err());
        // A folder called quit still opens with open.
        assert_eq!(parse("open quit").unwrap().dir, Some(PathBuf::from("quit")));
    }

    #[test]
    fn mistakes_are_refused() {
        assert!(parse("--codex ~/a").is_err());
        assert!(parse("open --name").is_err());
        assert!(parse("open --vim").is_err());
        assert!(parse("open a b").is_err());
        assert!(matches!(
            parse_args(["open".into(), "-h".into()]),
            Ok(Parsed::Help)
        ));
    }
}
