use std::fs;
use std::io;
use std::path::Path;
use std::time::Duration;

use kennel::provider::Provider;
use kennel::state::{self, Trouble};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::brake;
use crate::writes;

const FILE: &str = "desktop.json";

pub const FONT_DEFAULT: f32 = 14.;
pub const FONT_MIN: f32 = 8.;
pub const FONT_MAX: f32 = 32.;

// The terminal's rows as a multiple of the font's own height: the steps the
// settings offer. A hand-edited value lands on the nearest.
pub const LINE_HEIGHTS: [f32; 5] = [1.0, 1.1, 1.2, 1.3, 1.4];

// How many lines each tab keeps to scroll back through: the steps the
// settings offer, and the most and fewest a hand edit may ask for.
pub const SCROLLBACKS: [u32; 5] = [1_000, 2_000, 5_000, 10_000, 20_000];
pub const SCROLLBACK_DEFAULT: u32 = kennel::term::SCROLLBACK as u32;
const SCROLLBACK_LEAST: u32 = 100;
const SCROLLBACK_MOST: u32 = 100_000;

// The interface size, in percent of the app as designed: the steps the keys
// and the settings stepper move between.
pub const INTERFACE_SIZES: [u32; 8] = [80, 90, 100, 110, 120, 130, 140, 150];
pub const INTERFACE_DEFAULT: u32 = 100;

// kennel's own brand theme. A settings file that names another keeps it.
pub const THEME_DARK: &str = "kennel";
pub const THEME_LIGHT: &str = "kennel-light";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeChoice {
    // Follows the desktop's light or dark setting.
    #[default]
    System,
    Dark,
    Light,
}

impl ThemeChoice {
    #[cfg(debug_assertions)]
    pub const ALL: [ThemeChoice; 3] = [ThemeChoice::System, ThemeChoice::Dark, ThemeChoice::Light];

    pub fn label(self) -> &'static str {
        match self {
            ThemeChoice::System => "System",
            ThemeChoice::Dark => "Dark",
            ThemeChoice::Light => "Light",
        }
    }
}

// The terminal's cursor where the program in the tab doesn't ask for one of
// its own (most shells don't; claude hides it and draws its own).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CursorChoice {
    #[default]
    Block,
    Bar,
    Underline,
}

impl CursorChoice {
    pub const ALL: [CursorChoice; 3] = [
        CursorChoice::Block,
        CursorChoice::Bar,
        CursorChoice::Underline,
    ];

    pub fn label(self) -> &'static str {
        match self {
            CursorChoice::Block => "Block",
            CursorChoice::Bar => "Bar",
            CursorChoice::Underline => "Underline",
        }
    }
}

// An accent of your own instead of the theme's: one of the active theme's
// ANSI colors, so it always fits the theme, in light and in dark.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AccentChoice {
    Blue,
    Cyan,
    Green,
    Yellow,
    Red,
    Magenta,
}

impl AccentChoice {
    pub const ALL: [AccentChoice; 6] = [
        AccentChoice::Blue,
        AccentChoice::Cyan,
        AccentChoice::Green,
        AccentChoice::Yellow,
        AccentChoice::Red,
        AccentChoice::Magenta,
    ];

    pub fn label(self) -> &'static str {
        match self {
            AccentChoice::Blue => "Blue",
            AccentChoice::Cyan => "Cyan",
            AccentChoice::Green => "Green",
            AccentChoice::Yellow => "Yellow",
            AccentChoice::Red => "Red",
            AccentChoice::Magenta => "Magenta",
        }
    }

    // Its place among the 16 ANSI colors.
    pub fn ansi(self) -> usize {
        match self {
            AccentChoice::Blue => 4,
            AccentChoice::Cyan => 6,
            AccentChoice::Green => 2,
            AccentChoice::Yellow => 3,
            AccentChoice::Red => 1,
            AccentChoice::Magenta => 5,
        }
    }
}

// An accent this version doesn't know reads as the theme's own, instead of
// throwing away the whole file.
fn lenient_accent<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<AccentChoice>, D::Error> {
    let value = Option::<serde_json::Value>::deserialize(deserializer)?;
    Ok(value.and_then(|v| serde_json::from_value(v).ok()))
}

// How long a tab in the background sits idle before kennel puts it to
// sleep. Waking resumes the session, so this only gives memory back.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SleepAfter {
    #[default]
    #[serde(rename = "never")]
    Never,
    #[serde(rename = "15m")]
    Minutes15,
    #[serde(rename = "1h")]
    Hour,
    #[serde(rename = "4h")]
    Hours4,
}

impl SleepAfter {
    pub const ALL: [SleepAfter; 4] = [
        SleepAfter::Never,
        SleepAfter::Minutes15,
        SleepAfter::Hour,
        SleepAfter::Hours4,
    ];

    pub fn label(self) -> &'static str {
        match self {
            SleepAfter::Never => "Never",
            SleepAfter::Minutes15 => "15m",
            SleepAfter::Hour => "1h",
            SleepAfter::Hours4 => "4h",
        }
    }

    pub fn after(self) -> Option<Duration> {
        let minutes = match self {
            SleepAfter::Never => return None,
            SleepAfter::Minutes15 => 15,
            SleepAfter::Hour => 60,
            SleepAfter::Hours4 => 240,
        };
        Some(Duration::from_secs(minutes * 60))
    }
}

// How much memory a tab's programs may use before its row is marked and
// kennel says so once (runaway.rs). Off also stops the CPU warning.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum RunawayAt {
    #[serde(rename = "off")]
    Off,
    #[serde(rename = "2gb")]
    Gb2,
    #[default]
    #[serde(rename = "4gb")]
    Gb4,
    #[serde(rename = "8gb")]
    Gb8,
    #[serde(rename = "16gb")]
    Gb16,
}

impl RunawayAt {
    pub const ALL: [RunawayAt; 5] = [
        RunawayAt::Off,
        RunawayAt::Gb2,
        RunawayAt::Gb4,
        RunawayAt::Gb8,
        RunawayAt::Gb16,
    ];

    pub fn label(self) -> &'static str {
        match self {
            RunawayAt::Off => "Off",
            RunawayAt::Gb2 => "2 GB",
            RunawayAt::Gb4 => "4 GB",
            RunawayAt::Gb8 => "8 GB",
            RunawayAt::Gb16 => "16 GB",
        }
    }

    pub fn bytes(self) -> Option<u64> {
        const GB: u64 = 1024 * 1024 * 1024;
        match self {
            RunawayAt::Off => None,
            RunawayAt::Gb2 => Some(2 * GB),
            RunawayAt::Gb4 => Some(4 * GB),
            RunawayAt::Gb8 => Some(8 * GB),
            RunawayAt::Gb16 => Some(16 * GB),
        }
    }
}

// A limit this version doesn't know reads as the default.
fn lenient_runaway<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<RunawayAt, D::Error> {
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(serde_json::from_value(value).unwrap_or_default())
}

// The most the copies of one folder may take on disk, for undo (see
// kennel::snapshots). Older copies thin out first, then the oldest go.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum UndoCap {
    #[serde(rename = "500mb")]
    Mb500,
    #[serde(rename = "1gb")]
    Gb1,
    #[default]
    #[serde(rename = "2gb")]
    Gb2,
    #[serde(rename = "5gb")]
    Gb5,
    #[serde(rename = "10gb")]
    Gb10,
}

impl UndoCap {
    pub const ALL: [UndoCap; 5] = [
        UndoCap::Mb500,
        UndoCap::Gb1,
        UndoCap::Gb2,
        UndoCap::Gb5,
        UndoCap::Gb10,
    ];

    pub fn label(self) -> &'static str {
        match self {
            UndoCap::Mb500 => "500 MB",
            UndoCap::Gb1 => "1 GB",
            UndoCap::Gb2 => "2 GB",
            UndoCap::Gb5 => "5 GB",
            UndoCap::Gb10 => "10 GB",
        }
    }

    pub fn bytes(self) -> u64 {
        const MB: u64 = 1024 * 1024;
        match self {
            UndoCap::Mb500 => 500 * MB,
            UndoCap::Gb1 => 1024 * MB,
            UndoCap::Gb2 => 2048 * MB,
            UndoCap::Gb5 => 5120 * MB,
            UndoCap::Gb10 => 10240 * MB,
        }
    }
}

// A cap this version doesn't know reads as the default.
fn lenient_cap<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<UndoCap, D::Error> {
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(serde_json::from_value(value).unwrap_or_default())
}

fn undo_exclude() -> Vec<String> {
    kennel::snapshots::EXCLUDE
        .iter()
        .map(|s| s.to_string())
        .collect()
}

// On a Mac, which Option keys a terminal reads as meta (Alt elsewhere):
// option+b sends esc b, so a shell moves back a word and claude and codex
// get their alt keys. Off, Option types characters (é, ü, @ on many
// layouts), as in Terminal.app; one side keeps the other for typing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OptionAsMeta {
    #[default]
    Off,
    Left,
    Right,
    Both,
}

impl OptionAsMeta {
    pub const ALL: [OptionAsMeta; 4] = [
        OptionAsMeta::Off,
        OptionAsMeta::Left,
        OptionAsMeta::Right,
        OptionAsMeta::Both,
    ];

    pub fn label(self) -> &'static str {
        match self {
            OptionAsMeta::Off => "Off",
            OptionAsMeta::Left => "Left",
            OptionAsMeta::Right => "Right",
            OptionAsMeta::Both => "Both",
        }
    }

    fn is_off(&self) -> bool {
        *self == OptionAsMeta::Off
    }
}

// A side this version doesn't know reads as off, so Option keeps typing.
fn lenient_option<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<OptionAsMeta, D::Error> {
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(serde_json::from_value(value).unwrap_or_default())
}

// Where the getting started list at the bottom of the sidebar stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ListState {
    #[default]
    Showing,
    // Put away with its x; the key sheet and the settings bring it back.
    Hidden,
    // Every item ticked.
    Finished,
}

// A state this version doesn't know reads as finished: the list never
// shows up uninvited.
fn lenient_list<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<ListState, D::Error> {
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(serde_json::from_value(value).unwrap_or(ListState::Finished))
}

// How the window was shown when kennel last saved it (placement.rs).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WindowShown {
    #[default]
    Windowed,
    Maximized,
    Fullscreen,
}

// The one-time tips, by the ids `seen` keeps.
pub const TIPS: [&str; 9] = [
    "waiting", "finished", "asleep", "folders", "switcher", "sessions", "brake", "sleep", "split",
];

// What someone new to kennel has learned so far: the getting started list
// and the one-time tips. Ids this version doesn't know are kept as they are.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Onboarding {
    #[serde(deserialize_with = "lenient_list")]
    pub list: ListState,
    // Folded down to its header.
    pub folded: bool,
    // The list's items ticked off.
    pub done: Vec<String>,
    // Whether a one-time tip shows when something new happens.
    pub tips: bool,
    // The tips already shown.
    pub seen: Vec<String>,
}

impl Default for Onboarding {
    fn default() -> Onboarding {
        Onboarding::fresh()
    }
}

impl Onboarding {
    // A brand-new install: the list shows and every tip is still to come.
    pub fn fresh() -> Onboarding {
        Onboarding {
            list: ListState::Showing,
            folded: false,
            done: Vec::new(),
            tips: true,
            seen: Vec::new(),
        }
    }

    // Someone who used kennel before this existed: no list and none of
    // today's tips, though a tip added later still shows once.
    pub fn veteran() -> Onboarding {
        Onboarding {
            list: ListState::Finished,
            seen: TIPS.iter().map(|id| id.to_string()).collect(),
            ..Onboarding::fresh()
        }
    }

    // The list shown again, unticked; the tips seen stay seen.
    pub fn start_over(&mut self) {
        self.list = ListState::Showing;
        self.done.clear();
        self.folded = false;
    }

    pub fn is_done(&self, id: &str) -> bool {
        self.done.iter().any(|d| d == id)
    }

    pub fn has_seen(&self, id: &str) -> bool {
        self.seen.iter().any(|s| s == id)
    }
}

// The window, the sidebar and the settings page, per machine, next to
// tabs.json. A missing file means defaults, and a field the file lacks, or
// has with a value this kennel can't read, gets its default (see load).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    pub sidebar_width: f32,
    // None shows the sidebar when the window is wide enough; the hide and
    // show buttons and alt+s pin it either way.
    pub sidebar: Option<bool>,
    pub window_width: f32,
    pub window_height: f32,
    // Where the window's top left was, as the system gives it: from the top
    // left of its display on a Mac, of the whole desktop elsewhere. None in
    // a file from before kennel kept it, and the window opens in the middle
    // of the main display (placement.rs).
    pub window_x: Option<f32>,
    pub window_y: Option<f32>,
    // The display it was on, by the id the system keeps for it across
    // restarts.
    pub window_display: Option<String>,
    // Whether it was maximized or full screen; the size and place above are
    // then where it goes back to.
    pub window_shown: WindowShown,
    pub font_size: f32,
    // The terminal's font family. Empty, or one that isn't installed, is
    // the one kennel picks (platform/*/fonts.rs MONO).
    pub font_family: String,
    // The terminal's rows as a multiple of the font's height (LINE_HEIGHTS).
    pub line_height: f32,
    // How many lines each tab keeps to scroll back through.
    pub scrollback: u32,
    // The cursor where the program doesn't set one, and whether it blinks
    // (terminal/blink.rs), which stops a while after the last key.
    pub cursor: CursorChoice,
    pub cursor_blink: bool,
    // How big everything is, in percent: the sidebar, dialogs, settings and
    // text, and the terminal on top of its own font size. A number, like
    // font_size, so a hand-edited 125.0 still loads.
    pub interface_size: f32,
    // The mode: follow the desktop, or always dark or light. The file has
    // always called it "theme".
    pub theme: ThemeChoice,
    // The theme ids used in dark and in light mode (palettes.rs). An id this
    // version doesn't have falls back to kennel's own when applied.
    pub theme_dark: String,
    pub theme_light: String,
    // None keeps the theme's own accent.
    #[serde(deserialize_with = "lenient_accent")]
    pub accent: Option<AccentChoice>,
    // What the new tab dialog starts on: one of your agents when `agent`
    // names one, else `provider`.
    pub provider: Provider,
    pub agent: Option<String>,
    // The agent the last tab opened from the new tab dialog ran (not
    // claude, codex or a shell), which takes the dialog's fourth tile.
    pub last_agent: Option<String>,
    // Whether closing a running tab asks first.
    pub confirm_close: bool,
    // Whether an agent finishing or waiting in a tab you are not looking at
    // sends a desktop notification.
    pub notify: bool,
    // Whether the same news, a finish or a wait on you, also plays one of
    // the system's sounds (platform::alert), notifications on or off. On
    // for a new file only: one from before it was on by default keeps the
    // choice it has, and one from before the setting existed had no sound.
    #[serde(default)]
    pub sound: bool,
    // Whether the app's icon counts the tabs waiting on you (ui/badge.rs).
    pub badge: bool,
    // After how many minutes of waiting on you a tab sends one more
    // notification (attention::Nudges). None is off.
    #[serde(deserialize_with = "lenient_remind")]
    pub remind_after_min: Option<u32>,
    // Whether closing the window while tabs run leaves them running, with
    // kennel out of sight until it is opened again. Off, closing asks to
    // quit like alt+q.
    pub keep_running: bool,
    pub sleep_idle: SleepAfter,
    // Whether idle tabs go to sleep, longest idle first, while the machine
    // is short of memory (ui/tight.rs).
    pub sleep_tight: bool,
    // When a tab counts as running away: its programs over this much
    // memory, or at high CPU for minutes while idle (runaway.rs).
    #[serde(deserialize_with = "lenient_runaway")]
    pub runaway: RunawayAt,
    // Whether sleeping and exited tabs leave the sidebar (alt+shift+h).
    pub hide_asleep: bool,
    // Whether claude tabs started from now on report their usage limits,
    // context and cost to kennel through claude's status line (see
    // statusline.rs). Your own status line still shows either way.
    pub claude_usage: bool,
    // Whether kennel puts an icon in the tray, where the panel has one. Read
    // at start.
    pub tray: bool,
    // A file from before this field is someone who knows kennel already.
    #[serde(default = "Onboarding::veteran")]
    pub onboarding: Onboarding,
    // Whether every tab that stops on the plan's usage limit gets
    // "continue" typed in once the limit resets (see resume_at.rs), instead
    // of only the ones you ask it for.
    pub auto_continue: bool,
    // Whether the machine is kept from suspending while an agent works
    // (awake.rs).
    pub keep_awake: bool,
    // Whether a tab going to sleep leaves its last screen in the state
    // folder, for its card to show (see kennel::still).
    pub keep_screens: bool,
    // The command a click on src/foo.rs:42 in a tab runs, with {file},
    // {line} and {col} filled in. Empty picks one (see open_file.rs).
    pub editor: String,
    // Whether a plain click on a link, a path with a line or an image in a
    // tab opens it, also in programs that use the mouse. Off, only
    // ctrl+click (cmd-click on a Mac) does (terminal/mouse.rs).
    pub plain_click: bool,
    // Whether a program in a tab may put text on the clipboard (OSC 52), as
    // vim's "+y does over ssh (ui/program_copy.rs). Never read back.
    pub program_copy: bool,
    // Whether a program in a shell tab that reports how to resume it (OSC
    // 7577) is started again when kennel starts that tab: kept with the tab
    // while it runs, started once after, and only if it is one of the
    // programs kennel trusts (kennel::resume::TRUSTED). Off keeps nothing.
    pub resume_programs: bool,
    // Only a Mac has the setting. Left out of the file while off, so the
    // file elsewhere stays as it was.
    #[serde(
        deserialize_with = "lenient_option",
        skip_serializing_if = "OptionAsMeta::is_off"
    )]
    pub option_as_meta: OptionAsMeta,
    // Whether kennel offers, once a day as it starts, the sessions worked
    // in since yesterday that no tab has (ui/pick_up.rs).
    pub pick_up: bool,
    // Whether the sidebar lists the sessions running outside kennel, under
    // "Elsewhere" (ui/elsewhere.rs), and whether that group is open.
    pub elsewhere: bool,
    pub elsewhere_open: bool,
    // Whether a claude or codex tab's row says what is left uncommitted in
    // its folder, "+120 −30, 4 files" (ui/changes.rs).
    pub row_changes: bool,
    // Whether a tab's row in the sidebar has a second line under its name
    // with its folder, branch, memory and the rest (ui/tab_row.rs). Off, a
    // row is one line. On for a file without it, a new one or one from
    // before the setting; a file that says false keeps one line.
    pub two_line_rows: bool,
    // When kennel last ran, as unix seconds: written with every save, read
    // at start. None until the first save, so a first run offers nothing.
    pub last_run: Option<u64>,
    // The local day the offer last showed on, as days since 1970.
    pub picked_up_on: Option<i64>,
    // The brake for while you're away (brake.rs): any tab that has used
    // this many percent of its account's 5-hour window is stopped. None is
    // off.
    #[serde(deserialize_with = "kennel::state::lenient_percent")]
    pub away_brake: Option<u8>,
    // How long without a key or a click counts as away, in minutes: in
    // kennel, or on a Mac in any app (platform::power::idle).
    #[serde(deserialize_with = "lenient_minutes")]
    pub away_after: u32,
    // The end of the 5-hour window kept for the tab you are in, in percent
    // (brake.rs): once the account has used the rest, kennel stops the
    // tabs working in the background. None is off.
    #[serde(deserialize_with = "lenient_reserve")]
    pub reserve: Option<u8>,
    // Whether kennel stops a tab whose agent fails the same call turn
    // after turn (kennel::calls).
    pub loop_stop: bool,
    // Whether kennel copies an agent tab's folder before the agent works,
    // so the tab's timeline can undo what it did (ui/timeline.rs). Off
    // unless you turn it on: while it is on, a tab's agent waits for the
    // first copy of its folder (undo::begin). Every kennel writes it, so a
    // file that has it keeps what it says.
    pub undo: bool,
    #[serde(deserialize_with = "lenient_cap")]
    pub undo_cap: UndoCap,
    // Lines like a .gitignore's, left out of the copies on top of what the
    // folder's own .gitignore says.
    pub undo_exclude: Vec<String>,
    // How many files a command the tripwire saw has to delete or empty
    // before kennel says so (ui/tripwire.rs). None is no alarm; the copy
    // before the command is taken either way.
    pub tripwire_alarm: Option<u32>,
    // Whether the mini window (ui/mini.rs) is up, and where it was, as for
    // the main window above. None opens it at the top right of the main
    // display.
    pub mini: bool,
    pub mini_x: Option<f32>,
    pub mini_y: Option<f32>,
    pub mini_display: Option<String>,
    // Accounts added by name in Settings › Accounts, each a claude folder,
    // a codex folder or both (kennel::accounts). A bad entry is left out,
    // and the list is saved back as written while nothing changed it.
    #[serde(
        deserialize_with = "kennel::accounts::lenient_added",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub accounts: Vec<kennel::accounts::Added>,
    // The account new tabs run on when no workspace, folder or tab sets
    // one. None of either is kennel's own environment, as before.
    #[serde(
        deserialize_with = "kennel::accounts::lenient_new_tabs",
        skip_serializing_if = "kennel::accounts::NewTabs::is_empty"
    )]
    pub default_account: kennel::accounts::NewTabs,
    // The prompts the tab's menu and its key type into a tab (prompts.rs),
    // in the order they are listed.
    #[serde(deserialize_with = "crate::prompts::lenient")]
    pub prompts: Vec<crate::prompts::SavedPrompt>,
    // Each setting the file had that this kennel read as something else (a
    // step a newer kennel added, or a hand edit) or doesn't know at all, as
    // written, and what it loaded as. Saving puts it back while the setting
    // is still at what it loaded as, so an older kennel doesn't cost a
    // newer one a setting you never touched here (see parse, save and keep).
    #[serde(skip)]
    pub unread: Vec<(String, Value, Option<Value>)>,
}

// Minutes from 1 to a day, or the default for anything else, so a
// hand-edited time away costs no other setting.
fn lenient_minutes<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<u32, D::Error> {
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(value
        .as_u64()
        .filter(|m| (1..=1440).contains(m))
        .map_or(Prefs::default().away_after, |m| m as u32))
}

// A reserve from 1 to brake::RESERVE_MOST, or off: a hand-edited 90 would
// stop every background tab a tenth of the way into a window.
fn lenient_reserve<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<u8>, D::Error> {
    let value = Option::<serde_json::Value>::deserialize(deserializer)?;
    Ok(value
        .and_then(|v| v.as_u64())
        .filter(|p| (1..=u64::from(brake::RESERVE_MOST)).contains(p))
        .map(|p| p as u8))
}

// What the settings offer for how long counts as away, in minutes.
pub const AWAY_AFTER: [u32; 4] = [15, 30, 60, 120];

// What the settings offer for the reminder, in minutes, besides off.
pub const REMIND_AFTER: [u32; 3] = [10, 20, 30];

// A reminder the settings offer, or off for null, or the default for
// anything else, so a hand edit costs no other setting.
fn lenient_remind<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<u32>, D::Error> {
    let value = Option::<serde_json::Value>::deserialize(deserializer)?;
    let Some(value) = value else {
        return Ok(None);
    };
    Ok(value
        .as_u64()
        .and_then(|m| REMIND_AFTER.into_iter().find(|r| u64::from(*r) == m))
        .or(Prefs::default().remind_after_min))
}

impl Default for Prefs {
    fn default() -> Prefs {
        Prefs {
            sidebar_width: 300.,
            sidebar: None,
            window_width: 1280.,
            window_height: 800.,
            window_x: None,
            window_y: None,
            window_display: None,
            window_shown: WindowShown::Windowed,
            font_size: FONT_DEFAULT,
            font_family: String::new(),
            line_height: LINE_HEIGHTS[0],
            scrollback: SCROLLBACK_DEFAULT,
            cursor: CursorChoice::Block,
            cursor_blink: false,
            interface_size: INTERFACE_DEFAULT as f32,
            theme: ThemeChoice::System,
            theme_dark: THEME_DARK.into(),
            theme_light: THEME_LIGHT.into(),
            accent: None,
            provider: Provider::Claude,
            agent: None,
            last_agent: None,
            confirm_close: true,
            notify: true,
            sound: true,
            badge: true,
            remind_after_min: Some(20),
            keep_running: true,
            sleep_idle: SleepAfter::Never,
            sleep_tight: true,
            runaway: RunawayAt::Gb4,
            hide_asleep: false,
            claude_usage: true,
            tray: true,
            onboarding: Onboarding::fresh(),
            auto_continue: false,
            keep_awake: true,
            keep_screens: true,
            editor: String::new(),
            plain_click: true,
            program_copy: true,
            resume_programs: true,
            option_as_meta: OptionAsMeta::Off,
            pick_up: true,
            elsewhere: true,
            elsewhere_open: true,
            row_changes: true,
            two_line_rows: true,
            last_run: None,
            picked_up_on: None,
            away_brake: None,
            away_after: 30,
            reserve: None,
            loop_stop: false,
            undo: false,
            undo_cap: UndoCap::Gb2,
            undo_exclude: undo_exclude(),
            tripwire_alarm: Some(crate::tripwire::ALARM),
            mini: false,
            mini_x: None,
            mini_y: None,
            mini_display: None,
            accounts: Vec::new(),
            default_account: kennel::accounts::NewTabs::default(),
            prompts: crate::prompts::defaults(),
            unread: Vec::new(),
        }
    }
}

impl Prefs {
    pub fn font_size(&self) -> f32 {
        self.font_size.round().clamp(FONT_MIN, FONT_MAX)
    }

    // The step nearest what the file says.
    pub fn line_height(&self) -> f32 {
        let wanted = self.line_height;
        LINE_HEIGHTS
            .into_iter()
            .min_by(|a, b| (a - wanted).abs().total_cmp(&(b - wanted).abs()))
            .unwrap_or(LINE_HEIGHTS[0])
    }

    // As written, inside what a tab can sensibly keep: a hand-written 3000
    // stays 3000, a million is held to the most.
    pub fn scrollback(&self) -> usize {
        self.scrollback.clamp(SCROLLBACK_LEAST, SCROLLBACK_MOST) as usize
    }

    // The step nearest what the file says, so a hand-written 117 or 300
    // still lands on a size the stepper shows.
    pub fn interface_size(&self) -> u32 {
        let wanted = self.interface_size;
        INTERFACE_SIZES
            .into_iter()
            .min_by(|a, b| {
                (*a as f32 - wanted)
                    .abs()
                    .total_cmp(&(*b as f32 - wanted).abs())
            })
            .unwrap_or(INTERFACE_DEFAULT)
    }

    // As a factor of the design's sizes, for style::set_scale.
    pub fn interface_scale(&self) -> f32 {
        self.interface_size() as f32 / 100.
    }

    // The accounts kennel knows by name, for Kennel::book.
    pub fn book(&self) -> kennel::accounts::Book {
        kennel::accounts::Book {
            added: self.accounts.clone(),
            new_tabs: self.default_account.clone(),
        }
    }

    // What the copies for undo leave out and how big they may get.
    pub fn undo_options(&self) -> kennel::snapshots::Options {
        kennel::snapshots::Options {
            cap: self.undo_cap.bytes(),
            exclude: self.undo_exclude.clone(),
            ..kennel::snapshots::Options::default()
        }
    }
}

// The interface size `by` steps up (or down, when negative) from `size`,
// staying on the ends.
pub fn interface_step(size: u32, by: i32) -> u32 {
    let last = INTERFACE_SIZES.len() - 1;
    let at = INTERFACE_SIZES
        .iter()
        .position(|&s| s >= size)
        .unwrap_or(last);
    let to = (at as i32 + by).clamp(0, last as i32);
    INTERFACE_SIZES[to as usize]
}

// desktop.json as it is. A value this kennel can't read, a step a newer
// kennel added or a hand edit, costs only its own setting; a file that
// isn't JSON at all is moved aside like a broken tabs.json, so the next
// save can't erase it.
pub fn load(dir: &Path) -> (Prefs, Option<Trouble>) {
    let path = dir.join(FILE);
    let text = match state::read(&path) {
        Ok(Some(text)) => text,
        Ok(None) => return (Prefs::default(), None),
        Err(trouble) => return (Prefs::default(), Some(at_defaults(trouble))),
    };
    match parse(&text) {
        Ok(prefs) => (prefs, None),
        Err(reason) => {
            let trouble = state::quarantine(&path, &reason);
            (Prefs::default(), Some(at_defaults(trouble)))
        }
    }
}

// Without the file every setting is at its default, which turns undo and
// the brake for while you're away off. The warning says so plainly: someone
// who had undo on would otherwise learn it kept no copies only when they
// went to restore.
fn at_defaults(mut trouble: Trouble) -> Trouble {
    trouble.text.push_str(if trouble.unread {
        ". Until then every setting is at its default, so undo is off and keeps no copies, \
         and the brake for while you're away is off"
    } else {
        ". Every setting is back at its default, so undo is off and keeps no copies until \
         you turn it on again, and the brake for while you're away is off"
    });
    trouble
}

// desktop.json for a kennel that doesn't hold the lock: a broken file is
// the defaults, and stays where it is for the kennel that does.
pub fn peek(dir: &Path) -> Prefs {
    fs::read_to_string(dir.join(FILE))
        .ok()
        .and_then(|text| parse(state::without_bom(&text)).ok())
        .unwrap_or_default()
}

// Each setting the file has that doesn't read on its own is left out, so
// it gets its default and the rest stay as written. Every setting that
// loaded as something other than the file says, left out here or turned
// into its default by a lenient reader (lenient_cap, lenient_accent and
// the others), and every name this kennel doesn't know, is kept in
// `unread` for the next save.
fn parse(text: &str) -> Result<Prefs, String> {
    let value: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
    let Value::Object(written) = value else {
        return Err("it holds no settings".to_string());
    };
    let mut prefs: Prefs = match serde_json::from_value(Value::Object(written.clone())) {
        Ok(prefs) => prefs,
        Err(_) => {
            let mut fields = written.clone();
            fields.retain(|name, value| {
                let alone = serde_json::Map::from_iter([(name.clone(), value.clone())]);
                serde_json::from_value::<Prefs>(Value::Object(alone)).is_ok()
            });
            serde_json::from_value(Value::Object(fields)).map_err(|e| e.to_string())?
        }
    };
    let loaded = serde_json::to_value(&prefs).map_err(|e| e.to_string())?;
    prefs.unread = written
        .into_iter()
        .filter_map(|(name, written)| {
            let loaded_as = loaded.get(&name).cloned();
            let read = loaded_as.as_ref().is_some_and(|l| same(&written, l));
            (!read).then_some((name, written, loaded_as))
        })
        .collect();
    // The list kennel wrote before keys and token files joined it, never
    // changed since: it gets them too. After `unread`, so saving writes
    // the new list instead of putting the old one back.
    if prefs.undo_exclude == kennel::snapshots::EXCLUDE_BEFORE_KEYS {
        prefs.undo_exclude = undo_exclude();
    }
    Ok(prefs)
}

// Equal as JSON, with 16 and 16.0 the same number, since a hand-edited
// file has the one and kennel writes the other.
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(a), Value::Number(b)) => a.as_f64() == b.as_f64(),
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same(a, b))
        }
        (Value::Object(a), Value::Object(b)) => {
            a.len() == b.len() && a.iter().all(|(k, v)| b.get(k).is_some_and(|w| same(v, w)))
        }
        _ => a == b,
    }
}

// Written at once, for tests; kennel itself saves with save_soon.
#[cfg(test)]
pub fn save(dir: &Path, prefs: &Prefs) -> io::Result<()> {
    state::make_dir(dir)?;
    state::write_whole(&dir.join(FILE), &encode(prefs)?)
}

fn encode(prefs: &Prefs) -> io::Result<Vec<u8>> {
    let mut value = serde_json::to_value(prefs)?;
    if let Value::Object(fields) = &mut value {
        for (name, written, loaded_as) in &prefs.unread {
            keep(fields, name, written, loaded_as.as_ref());
        }
    }
    let mut json = serde_json::to_vec_pretty(&value)?;
    json.push(b'\n');
    Ok(json)
}

// Puts back what the file had for `name` while the setting is still at
// what it loaded as, and a name this kennel doesn't write at all. Inside a
// setting made of several, like onboarding, each part is kept the same
// way, so ticking an item keeps the list's state a newer kennel wrote.
fn keep(
    fields: &mut serde_json::Map<String, Value>,
    name: &str,
    written: &Value,
    loaded_as: Option<&Value>,
) {
    let Some(now) = fields.get_mut(name) else {
        if loaded_as.is_none() {
            fields.insert(name.to_string(), written.clone());
        }
        return;
    };
    match (now, loaded_as, written) {
        (now, Some(loaded), _) if same(now, loaded) => *now = written.clone(),
        (Value::Object(now), Some(Value::Object(loaded)), Value::Object(written)) => {
            for (part, w) in written {
                keep(now, part, w, loaded.get(part));
            }
        }
        _ => {}
    }
}

// desktop.json is saved on every step of a size key held down and every
// change on the settings page, so it is written off the window's thread
// (writes::soon). Best effort, as before it moved there
// (Workspace::save_prefs).
pub fn save_soon(dir: &Path, prefs: &Prefs) {
    if let Ok(text) = encode(prefs) {
        let _ = writes::soon(dir, FILE, text);
    }
}

#[cfg(test)]
pub fn written_on(dir: &Path) -> Vec<Option<String>> {
    writes::written_on(&dir.join(FILE))
}

#[cfg(test)]
mod tests {
    use super::*;

    // A build from before the sidebar went back to opaque wrote "glass"; the
    // field is skipped and the rest of the file keeps its values.
    #[test]
    fn an_old_file_with_glass_on_still_loads() {
        let tmp = tempfile::tempdir().unwrap();
        fs::write(
            tmp.path().join(FILE),
            r#"{"glass": true, "sidebar_width": 320, "tray": false}"#,
        )
        .unwrap();
        let prefs = load(tmp.path()).0;
        assert_eq!(prefs.sidebar_width, 320.);
        assert!(!prefs.tray);
    }

    // A file from before the mini window opens without it, and its place
    // comes back as it was saved.
    #[test]
    fn the_mini_window_is_off_in_an_older_file_and_keeps_its_place() {
        let tmp = tempfile::tempdir().unwrap();
        fs::write(tmp.path().join(FILE), r#"{"sidebar_width": 320}"#).unwrap();
        let old = load(tmp.path()).0;
        assert!(!old.mini);
        assert_eq!(
            (old.mini_x, old.mini_y, old.mini_display),
            (None, None, None)
        );
        let prefs = Prefs {
            mini: true,
            mini_x: Some(1200.),
            mini_y: Some(16.),
            mini_display: Some("display-1".into()),
            ..Prefs::default()
        };
        save(tmp.path(), &prefs).unwrap();
        assert_eq!(load(tmp.path()).0, prefs);
        // A hand edit that breaks one field costs only that one.
        fs::write(
            tmp.path().join(FILE),
            r#"{"mini": true, "mini_x": "left", "mini_y": 16}"#,
        )
        .unwrap();
        let edited = load(tmp.path()).0;
        assert!(edited.mini);
        assert_eq!((edited.mini_x, edited.mini_y), (None, Some(16.)));
    }

    // Rows have two lines in a new file and in one that doesn't say, and
    // a file that asked for one line keeps it, through a save too.
    #[test]
    fn rows_have_two_lines_unless_the_file_says_one() {
        let tmp = tempfile::tempdir().unwrap();
        assert!(load(tmp.path()).0.two_line_rows);
        fs::write(tmp.path().join(FILE), r#"{"sidebar_width": 320}"#).unwrap();
        assert!(load(tmp.path()).0.two_line_rows);
        fs::write(tmp.path().join(FILE), r#"{"two_line_rows": false}"#).unwrap();
        let one = load(tmp.path()).0;
        assert!(!one.two_line_rows);
        save(tmp.path(), &one).unwrap();
        let text = fs::read_to_string(tmp.path().join(FILE)).unwrap();
        assert!(text.contains(r#""two_line_rows": false"#), "{text}");
        assert!(!load(tmp.path()).0.two_line_rows);
        fs::write(tmp.path().join(FILE), r#"{"two_line_rows": true}"#).unwrap();
        assert!(load(tmp.path()).0.two_line_rows);
    }

    #[test]
    fn round_trip_and_fallbacks() {
        let tmp = tempfile::tempdir().unwrap();
        assert_eq!(load(tmp.path()).0, Prefs::default());
        let prefs = Prefs {
            sidebar_width: 300.,
            sidebar: Some(false),
            font_size: 16.,
            theme: ThemeChoice::Light,
            provider: Provider::Codex,
            agent: Some("opencode".into()),
            confirm_close: false,
            notify: false,
            sound: false,
            badge: false,
            keep_running: false,
            sleep_idle: SleepAfter::Hour,
            sleep_tight: false,
            hide_asleep: true,
            claude_usage: false,
            tray: false,
            auto_continue: true,
            keep_awake: false,
            editor: "zed {file}:{line}".into(),
            pick_up: false,
            elsewhere: false,
            elsewhere_open: false,
            row_changes: false,
            two_line_rows: false,
            last_run: Some(1_792_108_800),
            picked_up_on: Some(20_744),
            ..Prefs::default()
        };
        save(tmp.path(), &prefs).unwrap();
        assert_eq!(load(tmp.path()).0, prefs);
        let text = fs::read_to_string(tmp.path().join(FILE)).unwrap();
        assert!(text.contains(r#""sleep_idle": "1h""#), "{text}");
        assert!(text.contains(r#""keep_awake": false"#), "{text}");
        assert!(text.contains(r#""sleep_tight": false"#), "{text}");
        // A file from before the setting existed never sleeps anything.
        fs::write(tmp.path().join(FILE), r#"{"sidebar_width": 320}"#).unwrap();
        assert_eq!(load(tmp.path()).0.sidebar_width, 320.);
        assert!(load(tmp.path()).0.confirm_close);
        assert!(load(tmp.path()).0.notify);
        // Nor plays a sound, which only a new file has on.
        assert!(!load(tmp.path()).0.sound);
        assert!(Prefs::default().sound);
        assert!(load(tmp.path()).0.badge);
        assert!(load(tmp.path()).0.keep_running);
        assert_eq!(load(tmp.path()).0.sleep_idle, SleepAfter::Never);
        // It does sleep idle tabs when memory is low, as a new one would.
        assert!(load(tmp.path()).0.sleep_tight);
        assert!(!load(tmp.path()).0.hide_asleep);
        assert!(load(tmp.path()).0.claude_usage);
        assert!(load(tmp.path()).0.tray);
        assert!(!load(tmp.path()).0.auto_continue);
        assert!(load(tmp.path()).0.keep_awake);
        assert!(load(tmp.path()).0.keep_screens);
        assert_eq!(load(tmp.path()).0.editor, "");
        assert!(load(tmp.path()).0.plain_click);
        assert!(load(tmp.path()).0.program_copy);
        // A file from before programs could say how to resume brings them
        // back, as a new one does.
        assert!(load(tmp.path()).0.resume_programs);
        fs::write(tmp.path().join(FILE), r#"{"resume_programs": false}"#).unwrap();
        assert!(!load(tmp.path()).0.resume_programs);
        fs::write(tmp.path().join(FILE), r#"{"sidebar_width": 320}"#).unwrap();
        // Nor offers yesterday's sessions before it knows when it last ran.
        assert!(load(tmp.path()).0.pick_up);
        // The sessions running elsewhere show, in an open group.
        assert!(load(tmp.path()).0.elsewhere);
        assert!(load(tmp.path()).0.elsewhere_open);
        // Rows say what an agent left uncommitted.
        assert!(load(tmp.path()).0.row_changes);
        // And rows of two lines, as a new file has.
        assert!(load(tmp.path()).0.two_line_rows);
        assert_eq!(load(tmp.path()).0.last_run, None);
        assert_eq!(load(tmp.path()).0.picked_up_on, None);
        // Nor brakes anything while you're away.
        assert_eq!(load(tmp.path()).0.away_brake, None);
        assert_eq!(load(tmp.path()).0.away_after, 30);
        let away = Prefs {
            away_brake: Some(25),
            away_after: 60,
            ..Prefs::default()
        };
        save(tmp.path(), &away).unwrap();
        assert_eq!(load(tmp.path()).0, away);
        // A brake no kennel writes is off, and costs nothing else.
        fs::write(
            tmp.path().join(FILE),
            r#"{"away_brake": 400, "font_size": 16}"#,
        )
        .unwrap();
        assert_eq!(load(tmp.path()).0.away_brake, None);
        assert_eq!(load(tmp.path()).0.font_size, 16.);
        // Nor does a time away no kennel writes.
        for odd in ["-5", "\"30\"", "0", "null", "1e12"] {
            let text = format!(r#"{{"away_after": {odd}, "font_size": 16}}"#);
            fs::write(tmp.path().join(FILE), text).unwrap();
            let loaded = load(tmp.path()).0;
            assert_eq!((loaded.away_after, loaded.font_size), (30, 16.), "{odd}");
        }
        // A file from before reminders gets the 20 minute one, and reads
        // with nothing left over.
        fs::write(tmp.path().join(FILE), r#"{"sidebar_width": 320}"#).unwrap();
        let older = load(tmp.path()).0;
        assert_eq!(older.remind_after_min, Some(20));
        assert!(older.unread.is_empty(), "{:?}", older.unread);
        for (written, loaded) in [("null", None), ("10", Some(10)), ("15", Some(20))] {
            let text = format!(r#"{{"remind_after_min": {written}}}"#);
            fs::write(tmp.path().join(FILE), text).unwrap();
            assert_eq!(load(tmp.path()).0.remind_after_min, loaded, "{written}");
        }
        let off = Prefs {
            remind_after_min: None,
            ..Prefs::default()
        };
        save(tmp.path(), &off).unwrap();
        assert_eq!(load(tmp.path()).0, off);
        // A file from before the reserve and the loop stop keeps neither.
        fs::write(tmp.path().join(FILE), r#"{"sidebar_width": 320}"#).unwrap();
        assert_eq!(load(tmp.path()).0.reserve, None);
        assert!(!load(tmp.path()).0.loop_stop);
        let kept = Prefs {
            reserve: Some(20),
            loop_stop: true,
            ..Prefs::default()
        };
        save(tmp.path(), &kept).unwrap();
        assert_eq!(load(tmp.path()).0, kept);
        // A reserve no kennel writes is off, since a big one would stop
        // every background tab early; it costs nothing else.
        for odd in ["0", "51", "100", "400", "-5", "\"20\"", "null"] {
            let text = format!(r#"{{"reserve": {odd}, "loop_stop": true}}"#);
            fs::write(tmp.path().join(FILE), text).unwrap();
            let loaded = load(tmp.path()).0;
            assert_eq!((loaded.reserve, loaded.loop_stop), (None, true), "{odd}");
        }
        // Undo is off for a file without it, as for a new install, with
        // the default cap and the default folders left out.
        assert!(!load(tmp.path()).0.undo);
        assert_eq!(load(tmp.path()).0.undo_cap, UndoCap::Gb2);
        assert_eq!(load(tmp.path()).0.undo_exclude, undo_exclude());
        // A file that says undo is on, as every earlier kennel wrote it,
        // keeps it on.
        fs::write(tmp.path().join(FILE), r#"{"undo": true}"#).unwrap();
        assert!(load(tmp.path()).0.undo);
        assert!(!Prefs::default().undo);
    }

    // The list an older kennel wrote and you never changed gains the keys
    // and token files, and saving writes them; a list you changed stays.
    #[test]
    fn an_untouched_leave_out_list_gains_keys_and_tokens() {
        let tmp = tempfile::tempdir().unwrap();
        let old = r#"{"undo_exclude": ["node_modules/", ".venv/", "__pycache__/"]}"#;
        fs::write(tmp.path().join(FILE), old).unwrap();
        let loaded = load(tmp.path()).0;
        assert_eq!(loaded.undo_exclude, undo_exclude());
        assert!(loaded.undo_exclude.iter().any(|p| p == "id_rsa*"));
        save(tmp.path(), &loaded).unwrap();
        let written = fs::read_to_string(tmp.path().join(FILE)).unwrap();
        assert!(written.contains("id_rsa*"), "{written}");
        let changed = r#"{"undo_exclude": ["node_modules/", "*.sqlite"]}"#;
        fs::write(tmp.path().join(FILE), changed).unwrap();
        assert_eq!(
            load(tmp.path()).0.undo_exclude,
            ["node_modules/", "*.sqlite"]
        );
    }

    // A step a newer kennel added, or a hand edit, costs only its own
    // setting: the brake and undo stay as you set them.
    #[test]
    fn one_setting_kennel_cannot_read_costs_no_other() {
        let tmp = tempfile::tempdir().unwrap();
        let prefs = Prefs {
            away_brake: Some(25),
            undo: true,
            onboarding: Onboarding::veteran(),
            ..Prefs::default()
        };
        save(tmp.path(), &prefs).unwrap();
        let text = fs::read_to_string(tmp.path().join(FILE)).unwrap();
        for (setting, odd) in [
            ("sleep_idle", "\"30m\""),
            ("theme", "\"auto\""),
            ("font_size", "\"16\""),
            ("sidebar_width", "null"),
            ("provider", "\"gemini\""),
        ] {
            let mut value: Value = serde_json::from_str(&text).unwrap();
            let written: Value = serde_json::from_str(odd).unwrap();
            value[setting] = written.clone();
            fs::write(tmp.path().join(FILE), value.to_string()).unwrap();
            let (loaded, trouble) = load(tmp.path());
            assert_eq!(trouble, None, "{setting}: {odd}");
            assert_eq!(loaded.unread.len(), 1, "{setting}: {odd}");
            let read = Prefs {
                unread: Vec::new(),
                ..loaded.clone()
            };
            assert_eq!(read, prefs, "{setting}: {odd}");
            // Saved again, it is still there as written for the kennel that
            // reads it.
            save(tmp.path(), &loaded).unwrap();
            let saved: Value =
                serde_json::from_str(&fs::read_to_string(tmp.path().join(FILE)).unwrap()).unwrap();
            assert_eq!(saved[setting], written, "{setting}: {odd}");
            assert_eq!(saved["away_brake"], 25, "{setting}: {odd}");
        }
        // Once you change that setting here, what you chose is saved.
        let mut value: Value = serde_json::from_str(&text).unwrap();
        value["font_size"] = "16".into();
        fs::write(tmp.path().join(FILE), value.to_string()).unwrap();
        let loaded = Prefs {
            font_size: 18.,
            ..load(tmp.path()).0
        };
        save(tmp.path(), &loaded).unwrap();
        assert_eq!(load(tmp.path()).0.font_size, 18.);
        assert!(load(tmp.path()).0.unread.is_empty());
        // A byte order mark from a Windows editor costs nothing either.
        fs::write(tmp.path().join(FILE), format!("\u{feff}{text}")).unwrap();
        assert_eq!(load(tmp.path()), (prefs.clone(), None));
        assert_eq!(peek(tmp.path()), prefs);
    }

    #[test]
    fn a_broken_file_is_moved_aside_and_said() {
        let tmp = tempfile::tempdir().unwrap();
        for broken in ["{ broken", "[1, 2]"] {
            fs::write(tmp.path().join(FILE), broken).unwrap();
            assert_eq!(peek(tmp.path()), Prefs::default());
            assert!(tmp.path().join(FILE).exists());
            let (prefs, trouble) = load(tmp.path());
            assert_eq!(prefs, Prefs::default());
            let trouble = trouble.unwrap();
            assert!(!trouble.unread);
            assert!(trouble.text.starts_with("Couldn't load desktop.json: "));
            assert!(!tmp.path().join(FILE).exists());
            assert!(trouble.text.contains("desktop.json.bad"), "{trouble:?}");
            assert!(
                trouble.text.ends_with(
                    "Every setting is back at its default, so undo is off and keeps no \
                     copies until you turn it on again, and the brake for while you're away \
                     is off"
                ),
                "{trouble:?}"
            );
        }
        // The warning's words hold only while both are off by default.
        assert!(!Prefs::default().undo && Prefs::default().away_brake.is_none());
        // One that can't be read at all stays, unread, for nothing to save
        // over, and the warning says the settings are at their defaults.
        let tmp = tempfile::tempdir().unwrap();
        fs::create_dir(tmp.path().join(FILE)).unwrap();
        let (prefs, trouble) = load(tmp.path());
        assert_eq!(prefs, Prefs::default());
        let trouble = trouble.unwrap();
        assert!(trouble.unread);
        assert!(
            trouble.text.contains(
                "saves nothing over it until it starts again. Until then every setting is at \
                 its default, so undo is off and keeps no copies, and the brake for while \
                 you're away is off"
            ),
            "{trouble:?}"
        );
        assert!(tmp.path().join(FILE).is_dir());
    }

    #[test]
    fn theme_picks_round_trip_and_old_files_keep_their_look() {
        let tmp = tempfile::tempdir().unwrap();
        // A file from before themes: the mode it named, kennel's own themes.
        fs::write(tmp.path().join(FILE), r#"{"theme": "dark"}"#).unwrap();
        let old = load(tmp.path()).0;
        assert_eq!(old.theme, ThemeChoice::Dark);
        assert_eq!(old.theme_dark, THEME_DARK);
        assert_eq!(old.theme_light, THEME_LIGHT);
        assert_eq!(old.accent, None);
        let prefs = Prefs {
            theme: ThemeChoice::System,
            theme_dark: "nord".into(),
            theme_light: "gruvbox-light".into(),
            accent: Some(AccentChoice::Cyan),
            ..Prefs::default()
        };
        save(tmp.path(), &prefs).unwrap();
        assert_eq!(load(tmp.path()).0, prefs);
        let text = fs::read_to_string(tmp.path().join(FILE)).unwrap();
        assert!(text.contains(r#""accent": "cyan""#), "{text}");
        // Ids and accents from a later version load as they are, or as the
        // theme's own accent, and never cost the rest of the file.
        fs::write(
            tmp.path().join(FILE),
            r#"{"theme": "light", "theme_light": "paper-2030", "accent": "teal", "font_size": 16}"#,
        )
        .unwrap();
        let newer = load(tmp.path()).0;
        assert_eq!(newer.theme, ThemeChoice::Light);
        assert_eq!(newer.theme_light, "paper-2030");
        assert_eq!(newer.accent, None);
        assert_eq!(newer.font_size, 16.);
    }

    // A list an earlier kennel finished, with only the five basics it had,
    // stays finished.
    #[test]
    fn a_finished_list_from_an_earlier_kennel_stays_finished() {
        let tmp = tempfile::tempdir().unwrap();
        fs::write(
            tmp.path().join(FILE),
            r#"{"onboarding": {"list": "finished", "folded": false,
                "done": ["new-tab", "sessions", "next", "needs-you", "keys"],
                "tips": true, "seen": ["waiting"]}}"#,
        )
        .unwrap();
        let old = load(tmp.path()).0.onboarding;
        assert_eq!(old.list, ListState::Finished);
        assert_eq!(old.done.len(), 5);
        assert!(old.has_seen("waiting") && !old.has_seen("copy"));
    }

    // A file from before onboarding gets none of the tips, the ones added
    // since included; one that has onboarding sees each new tip once.
    #[test]
    fn a_file_from_before_onboarding_shows_no_new_tip() {
        let tmp = tempfile::tempdir().unwrap();
        fs::write(tmp.path().join(FILE), r#"{"theme":"dark"}"#).unwrap();
        let old = load(tmp.path()).0.onboarding;
        for id in ["brake", "sleep", "split"] {
            assert!(old.has_seen(id), "{id}");
        }
        fs::write(
            tmp.path().join(FILE),
            r#"{"onboarding": {"list": "finished", "seen": ["waiting", "finished", "asleep",
                "folders", "switcher", "sessions"]}}"#,
        )
        .unwrap();
        let since = load(tmp.path()).0.onboarding;
        assert!(
            ["brake", "sleep", "split"]
                .iter()
                .all(|id| !since.has_seen(id))
        );
    }

    #[test]
    fn only_a_new_install_starts_out_learning() {
        let tmp = tempfile::tempdir().unwrap();
        // No file at all: everything is still to learn.
        assert_eq!(load(tmp.path()).0.onboarding, Onboarding::fresh());
        // A file from before onboarding: nothing shows.
        fs::write(tmp.path().join(FILE), r#"{"theme":"dark"}"#).unwrap();
        let old = load(tmp.path()).0.onboarding;
        assert_eq!(old, Onboarding::veteran());
        assert_eq!(old.list, ListState::Finished);
        assert!(old.tips && TIPS.iter().all(|id| old.has_seen(id)));
        // Ids and states from a later version are kept, or read as finished.
        fs::write(
            tmp.path().join(FILE),
            r#"{"onboarding": {"list": "paused", "done": ["new-tab", "zoom"], "seen": ["themes"]}}"#,
        )
        .unwrap();
        let newer = load(tmp.path()).0;
        assert_eq!(newer.onboarding.list, ListState::Finished);
        assert!(newer.onboarding.is_done("zoom") && newer.onboarding.tips);
        save(tmp.path(), &newer).unwrap();
        let back = load(tmp.path()).0.onboarding;
        assert_eq!(back.done, ["new-tab", "zoom"]);
        assert_eq!(back.seen, ["themes"]);
        let showing = Prefs {
            onboarding: Onboarding {
                folded: true,
                ..Onboarding::fresh()
            },
            ..Prefs::default()
        };
        save(tmp.path(), &showing).unwrap();
        assert_eq!(load(tmp.path()).0, showing);
    }

    #[test]
    fn option_as_meta_is_written_only_when_on() {
        let tmp = tempfile::tempdir().unwrap();
        save(tmp.path(), &Prefs::default()).unwrap();
        let text = fs::read_to_string(tmp.path().join(FILE)).unwrap();
        assert!(!text.contains("option_as_meta"), "{text}");
        let left = Prefs {
            option_as_meta: OptionAsMeta::Left,
            ..Prefs::default()
        };
        save(tmp.path(), &left).unwrap();
        let text = fs::read_to_string(tmp.path().join(FILE)).unwrap();
        assert!(text.contains(r#""option_as_meta": "left""#), "{text}");
        assert_eq!(load(tmp.path()).0, left);
        // A side from a later version types characters, and costs nothing else.
        fs::write(
            tmp.path().join(FILE),
            r#"{"option_as_meta": "middle", "font_size": 16}"#,
        )
        .unwrap();
        let newer = load(tmp.path()).0;
        assert_eq!(newer.option_as_meta, OptionAsMeta::Off);
        assert_eq!(newer.font_size, 16.);
    }

    #[test]
    fn undo_settings_round_trip_and_an_unknown_cap_is_the_default() {
        let tmp = tempfile::tempdir().unwrap();
        let prefs = Prefs {
            undo: true,
            undo_cap: UndoCap::Gb5,
            undo_exclude: vec!["*.sqlite".into()],
            ..Prefs::default()
        };
        save(tmp.path(), &prefs).unwrap();
        assert_eq!(load(tmp.path()).0, prefs);
        let text = fs::read_to_string(tmp.path().join(FILE)).unwrap();
        assert!(text.contains(r#""undo_cap": "5gb""#), "{text}");
        assert_eq!(prefs.undo_options().cap, 5 * 1024 * 1024 * 1024);
        fs::write(
            tmp.path().join(FILE),
            r#"{"undo_cap": "1tb", "font_size": 16}"#,
        )
        .unwrap();
        let newer = load(tmp.path()).0;
        assert_eq!(newer.undo_cap, UndoCap::Gb2);
        assert_eq!(newer.font_size, 16.);
    }

    // A file from before the setting warns at 4 GB; off is kept as off, and
    // a limit this kennel doesn't offer reads as 4 GB.
    #[test]
    fn the_runaway_limit_round_trips_and_an_older_file_gets_4_gb() {
        let tmp = tempfile::tempdir().unwrap();
        fs::write(tmp.path().join(FILE), r#"{"font_size": 16}"#).unwrap();
        assert_eq!(load(tmp.path()).0.runaway, RunawayAt::Gb4);
        let prefs = Prefs {
            runaway: RunawayAt::Off,
            ..Prefs::default()
        };
        save(tmp.path(), &prefs).unwrap();
        let text = fs::read_to_string(tmp.path().join(FILE)).unwrap();
        assert!(text.contains(r#""runaway": "off""#), "{text}");
        assert_eq!(load(tmp.path()).0.runaway, RunawayAt::Off);
        fs::write(tmp.path().join(FILE), r#"{"runaway": "64gb"}"#).unwrap();
        assert_eq!(load(tmp.path()).0.runaway, RunawayAt::Gb4);
        assert_eq!(RunawayAt::Off.bytes(), None);
        assert_eq!(RunawayAt::Gb4.bytes(), Some(4 << 30));
    }

    // The added accounts and the one new tabs run on are written only once
    // there are any, round trip, and an older file loads without them.
    #[test]
    fn accounts_round_trip_and_an_older_file_has_none() {
        use kennel::accounts::{Added, NewTabs};
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join(FILE);
        fs::write(&file, r#"{"font_size": 16, "theme": "dark"}"#).unwrap();
        let older = load(tmp.path()).0;
        assert!(older.accounts.is_empty() && older.default_account.is_empty());
        assert!(older.unread.is_empty(), "{:?}", older.unread);
        save(tmp.path(), &older).unwrap();
        let text = fs::read_to_string(&file).unwrap();
        assert!(!text.contains("accounts") && !text.contains("default_account"));
        let prefs = Prefs {
            accounts: vec![Added {
                name: "work".into(),
                claude: Some("~/.claude-work".into()),
                codex: Some("~/.codex-work".into()),
            }],
            default_account: NewTabs {
                claude: Some("~/.claude-work".into()),
                codex: None,
            },
            ..older
        };
        save(tmp.path(), &prefs).unwrap();
        let back = load(tmp.path()).0;
        assert_eq!(back.accounts, prefs.accounts);
        assert_eq!(back.default_account, prefs.default_account);
        assert_eq!(back.book().vars().len(), 1);
    }

    // A hand-edited entry kennel can't use is left out, and the list goes
    // back as written while nothing here changed it.
    #[test]
    fn a_bad_account_entry_is_left_out_and_saved_back_as_written() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join(FILE);
        let written = r#"{
            "accounts": [
                {"name": "work", "claude": "~/.claude-work"},
                {"name": "", "claude": "relative"}
            ],
            "default_account": {"claude": "nowhere"}
        }"#;
        fs::write(&file, written).unwrap();
        let loaded = load(tmp.path()).0;
        assert_eq!(loaded.accounts.len(), 1);
        assert!(loaded.default_account.is_empty());
        save(tmp.path(), &loaded).unwrap();
        let saved: Value = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
        let was: Value = serde_json::from_str(written).unwrap();
        assert_eq!(saved["accounts"], was["accounts"]);
        assert_eq!(saved["default_account"], was["default_account"]);
    }

    // A value read as its default by a lenient reader, and a setting only a
    // newer kennel knows, are saved back as written until you change them
    // here. A number written 16 is read as it is and needs nothing kept.
    #[test]
    fn values_read_as_their_default_and_unknown_settings_survive_a_save() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join(FILE);
        let newer = r#"{
            "undo_cap": "1tb",
            "accent": "teal",
            "option_as_meta": "middle",
            "away_brake": 400,
            "away_after": 0,
            "onboarding": {"list": "paused", "done": ["new-tab"], "seen": []},
            "a_later_setting": {"on": true},
            "font_size": 16
        }"#;
        fs::write(&file, newer).unwrap();
        let mut loaded = load(tmp.path()).0;
        assert_eq!(loaded.undo_cap, UndoCap::Gb2);
        assert_eq!(loaded.onboarding.list, ListState::Finished);
        assert!(!loaded.unread.iter().any(|(name, ..)| name == "font_size"));
        // Ticking an item changes onboarding but not its list's state.
        loaded.onboarding.done.push("zoom".into());
        save(tmp.path(), &loaded).unwrap();
        let saved: Value = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
        let written: Value = serde_json::from_str(newer).unwrap();
        for name in [
            "undo_cap",
            "accent",
            "option_as_meta",
            "away_brake",
            "away_after",
            "a_later_setting",
        ] {
            assert_eq!(saved[name], written[name], "{name}");
        }
        assert_eq!(saved["onboarding"]["list"], "paused");
        assert_eq!(
            saved["onboarding"]["done"],
            serde_json::json!(["new-tab", "zoom"])
        );
        // What you choose here is saved over it.
        let chosen = Prefs {
            undo_cap: UndoCap::Gb5,
            away_brake: Some(50),
            ..load(tmp.path()).0
        };
        save(tmp.path(), &chosen).unwrap();
        let saved: Value = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(saved["undo_cap"], "5gb");
        assert_eq!(saved["away_brake"], 50);
        assert_eq!(saved["accent"], "teal");
    }

    #[test]
    fn font_size_stays_in_range() {
        let prefs = |font_size| Prefs {
            font_size,
            ..Prefs::default()
        };
        assert_eq!(prefs(3.).font_size(), FONT_MIN);
        assert_eq!(prefs(99.).font_size(), FONT_MAX);
        assert_eq!(prefs(15.4).font_size(), 15.);
    }

    #[test]
    fn interface_size_loads_old_files_and_lands_on_a_step() {
        let tmp = tempfile::tempdir().unwrap();
        // A file from before the setting is the app as designed.
        fs::write(tmp.path().join(FILE), r#"{"font_size": 16}"#).unwrap();
        assert_eq!(load(tmp.path()).0.interface_size(), 100);
        fs::write(tmp.path().join(FILE), r#"{"interface_size": 125.0}"#).unwrap();
        let loaded = load(tmp.path()).0;
        assert_eq!(loaded.font_size, FONT_DEFAULT);
        assert_eq!(loaded.interface_size(), 120);
        let prefs = |interface_size| Prefs {
            interface_size,
            ..Prefs::default()
        };
        assert_eq!(prefs(10.).interface_size(), 80);
        assert_eq!(prefs(300.).interface_size(), 150);
        assert_eq!(prefs(140.).interface_scale(), 1.4);
        let saved = prefs(90.);
        save(tmp.path(), &saved).unwrap();
        assert_eq!(load(tmp.path()).0, saved);
    }

    #[test]
    fn interface_steps_stop_at_the_ends() {
        assert_eq!(interface_step(100, 1), 110);
        assert_eq!(interface_step(100, -1), 90);
        assert_eq!(interface_step(150, 1), 150);
        assert_eq!(interface_step(80, -1), 80);
        assert_eq!(interface_step(80, 7), 150);
    }

    // A file from before the terminal settings draws the terminal as it
    // always did, and what you choose comes back as chosen.
    #[test]
    fn terminal_settings_load_old_files_and_round_trip() {
        let tmp = tempfile::tempdir().unwrap();
        fs::write(tmp.path().join(FILE), r#"{"font_size": 16}"#).unwrap();
        let older = load(tmp.path()).0;
        assert_eq!(older.font_family, "");
        assert_eq!(older.line_height(), 1.0);
        assert_eq!(older.scrollback(), kennel::term::SCROLLBACK);
        assert_eq!(older.cursor, CursorChoice::Block);
        assert!(!older.cursor_blink);
        assert!(older.unread.is_empty(), "{:?}", older.unread);
        let chosen = Prefs {
            font_family: "Fira Code".into(),
            line_height: 1.2,
            scrollback: 10_000,
            cursor: CursorChoice::Bar,
            cursor_blink: true,
            ..Prefs::default()
        };
        save(tmp.path(), &chosen).unwrap();
        assert_eq!(load(tmp.path()).0, chosen);
        let text = fs::read_to_string(tmp.path().join(FILE)).unwrap();
        assert!(text.contains(r#""cursor": "bar""#), "{text}");
        // A cursor this version doesn't know costs only itself.
        fs::write(
            tmp.path().join(FILE),
            r#"{"cursor": "hollow", "scrollback": 5000}"#,
        )
        .unwrap();
        let loaded = load(tmp.path()).0;
        assert_eq!(
            (loaded.cursor, loaded.scrollback()),
            (CursorChoice::Block, 5000)
        );
    }

    #[test]
    fn line_height_and_scrollback_stay_in_range() {
        let prefs = |line_height, scrollback| Prefs {
            line_height,
            scrollback,
            ..Prefs::default()
        };
        assert_eq!(prefs(1.17, 3_000).line_height(), 1.2);
        assert_eq!(prefs(9., 3_000).line_height(), 1.4);
        assert_eq!(prefs(0., 3_000).line_height(), 1.0);
        assert_eq!(prefs(1., 3_000).scrollback(), 3_000);
        assert_eq!(prefs(1., 0).scrollback(), 100);
        assert_eq!(prefs(1., u32::MAX).scrollback(), 100_000);
    }
    #[test]
    fn saved_prompts_load_leniently_and_a_list_kennel_read_around_is_kept() {
        use crate::prompts::{SavedPrompt, defaults};
        let tmp = tempfile::tempdir().unwrap();
        // A file from before saved prompts starts with the defaults, and
        // reads with nothing left over.
        fs::write(tmp.path().join(FILE), r#"{"sidebar_width": 320}"#).unwrap();
        let older = load(tmp.path()).0;
        assert_eq!(older.prompts, defaults());
        assert!(older.unread.is_empty(), "{:?}", older.unread);
        let mine = Prefs {
            prompts: vec![SavedPrompt::new("/compact", true)],
            ..Prefs::default()
        };
        save(tmp.path(), &mine).unwrap();
        assert_eq!(load(tmp.path()).0, mine);
        // Deleting every one stays deleted.
        let none = Prefs {
            prompts: Vec::new(),
            ..Prefs::default()
        };
        save(tmp.path(), &none).unwrap();
        assert_eq!(load(tmp.path()).0.prompts, vec![]);
        // An entry this kennel can't read costs only itself, and saving
        // the list unchanged writes it back as it was.
        let written = r#"{"prompts": [{"text": "fix it"}, {"text": 5}], "font_size": 16}"#;
        fs::write(tmp.path().join(FILE), written).unwrap();
        let loaded = load(tmp.path()).0;
        assert_eq!(loaded.prompts, vec![SavedPrompt::new("fix it", false)]);
        assert_eq!(loaded.font_size, 16.);
        save(tmp.path(), &loaded).unwrap();
        let text = fs::read_to_string(tmp.path().join(FILE)).unwrap();
        assert!(text.contains(r#""text": 5"#), "{text}");
    }
}
