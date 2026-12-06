use std::env;
use std::ffi::OsString;
use std::fs::{self, DirBuilder, File, OpenOptions, TryLockError};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::folders::{self, Folder};
use crate::platform;
use crate::provider::Provider;
use crate::resume::Record;
use crate::spaces::{self, Space};

const VERSION: u64 = 1;
pub const FILE: &str = "tabs.json";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TabSpec {
    // Only set when the user renamed the tab; otherwise the UI shows the session's own title.
    #[serde(default)]
    pub name: Option<String>,
    pub cwd: PathBuf,
    pub provider: Provider,
    pub session: Option<String>,
    // The id of the sidebar folder the tab sits in, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    // A tab in no folder sits right above this top-level folder; none puts
    // it after every folder, where a kennel from before this shows them all.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub above: Option<String>,
    // The name of the custom agent the tab runs (see agents.rs). Its
    // provider stays "shell", so a kennel from before agents opens a shell
    // in that folder instead of refusing the whole file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
    // A line of your own about what the tab is for, shown under its name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    // Pinned tabs sit above the folders. The tab keeps its folder, so its
    // folder's environment still applies and unpinning puts it back there.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pinned: bool,
    // The file in the state folder's screens/ that holds what the tab showed
    // when it last went to sleep (see kennel::still).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub screen: Option<String>,
    // The tab's brake: the desktop app stops its agent once it has used
    // about this many percent of one of the account's windows (Brake).
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "lenient_brake"
    )]
    pub brake: Option<Brake>,
    // The claude session this tab's session was forked from. Kept until
    // claude has written the fork's own transcript, so a tab that quits or
    // closes before that forks again instead of starting empty under the
    // fork's id (see launch::fork_pending).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub forked_from: Option<String>,
    // A new session whose agent never ran: it waited for undo's copy of
    // the folder when the tab was put to sleep or kennel stopped (the
    // desktop app's ui/tabs.rs). Waking the tab starts it new again, with
    // the task typed for it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub not_run: Option<NotRun>,
    // The id of the workspace the tab is in; none for the first (see
    // kennel::spaces). A tab in a folder is in its folder's.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "spaces::lenient_id"
    )]
    pub workspace: Option<String>,
    // Its pane in its workspace's layout, while it is on screen. The active
    // tab is in the current workspace's focused pane and never names it.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "spaces::lenient_pane"
    )]
    pub pane: Option<u8>,
    // The claude or codex folder (CLAUDE_CONFIG_DIR, CODEX_HOME) the tab's
    // session last ran under. A tab moved to a folder with another account
    // is woken there only after the session is looked for here too, so it
    // never starts blank under the other account (launch::moved_from).
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "lenient_path"
    )]
    pub account: Option<PathBuf>,
    // The claude or codex folder picked for this tab alone, which wins over
    // its folder's and workspace's (folders::Place::of). Written only when
    // it differs from theirs, so a tab with none follows where it sits. An
    // empty or relative value loads as none. A kennel from before it drops
    // it when it saves; `account` above then stops the tab at launch rather
    // than starting an empty session on its place's account.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "lenient_account"
    )]
    pub chosen_account: Option<PathBuf>,
    // How to bring back the program that reported how to resume itself in
    // this shell tab (OSC 7577, see resume.rs), which kennel runs once when
    // it starts the tab again. It may hold the program's arguments, so
    // PRIVACY.md says so. A kennel from before it drops it when it saves; a
    // record that would not pass what a report must hold loads as none.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "lenient_resume"
    )]
    pub resume: Option<Record>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotRun {
    // What the new tab dialog's task field held, if anything.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task: Option<String>,
}

// A percent from 1 to 100, or None for anything else, so a hand-edited
// brake of 0, 250 or "20" turns the brake off instead of costing the file.
pub fn lenient_percent<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<u8>, D::Error> {
    let value = Option::<serde_json::Value>::deserialize(deserializer)?;
    Ok(value
        .and_then(|v| v.as_u64())
        .filter(|p| (1..=100).contains(p))
        .map(|p| p as u8))
}

// A tab's brake: a percent of one of its account's windows. One on the
// 5-hour window is written as the bare number every kennel has written
// since brakes came, so files stay as they were; one on the weekly window
// as {"at": 20, "window": "weekly"}, which a kennel from before it reads
// as no brake rather than as a brake on another window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Brake {
    pub at: u8,
    pub window: BrakeWindow,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BrakeWindow {
    FiveHour,
    Weekly,
}

impl Brake {
    pub fn five_hour(at: u8) -> Brake {
        Brake {
            at,
            window: BrakeWindow::FiveHour,
        }
    }
}

impl Serialize for Brake {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self.window {
            BrakeWindow::FiveHour => serializer.serialize_u8(self.at),
            BrakeWindow::Weekly => {
                use serde::ser::SerializeMap;
                let mut map = serializer.serialize_map(Some(2))?;
                map.serialize_entry("at", &self.at)?;
                map.serialize_entry("window", &self.window)?;
                map.end()
            }
        }
    }
}

// A brake as lenient_percent reads one, or the weekly shape. Anything else
// (a window no kennel writes, a percent out of range) turns the brake off
// instead of costing the file.
pub fn lenient_brake<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<Brake>, D::Error> {
    let value = Option::<serde_json::Value>::deserialize(deserializer)?;
    let percent = |v: &serde_json::Value| {
        v.as_u64()
            .filter(|p| (1..=100).contains(p))
            .map(|p| p as u8)
    };
    Ok(value.and_then(|v| match &v {
        serde_json::Value::Object(map) => {
            let window = map.get("window").cloned()?;
            Some(Brake {
                at: percent(map.get("at")?)?,
                window: serde_json::from_value(window).ok()?,
            })
        }
        v => percent(v).map(Brake::five_hour),
    }))
}

impl TabSpec {
    // A plain shell: never anything to resume.
    pub fn is_shell(&self) -> bool {
        self.provider == Provider::Shell && self.agent.is_none()
    }

    // What runs in it: the agent's name or the provider's.
    pub fn label(&self) -> &str {
        self.agent.as_deref().unwrap_or(self.provider.label())
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    pub active: usize,
    pub tabs: Vec<TabSpec>,
    pub folders: Vec<Folder>,
    // Empty for a file without workspaces: one, Main, with one pane.
    pub workspaces: Vec<Space>,
    // The workspace on screen; none for the first.
    pub workspace: Option<String>,
    // Each tab's snooze, by its place in `tabs`; empty while none is
    // snoozed, and a tab past the end has none.
    pub snoozes: Vec<Snooze>,
}

// A tab's snooze (the desktop app's attention.rs), so a restart keeps it.
// It sits beside the tab's fields in tabs.json but outside TabSpec, since
// closed.json and sets.json keep tabs too and a snooze belongs in neither.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Snooze {
    // Until when, in seconds since 1970 on the wall clock.
    #[serde(
        default,
        rename = "snoozed_until",
        skip_serializing_if = "Option::is_none",
        deserialize_with = "lenient_secs"
    )]
    pub until: Option<i64>,
    // Until you next switch to the tab.
    #[serde(
        default,
        rename = "snoozed_until_opened",
        skip_serializing_if = "std::ops::Not::not",
        deserialize_with = "lenient_flag"
    )]
    pub until_opened: bool,
}

// A hand-edited snooze that isn't a number or true costs the snooze, not
// the file (see lenient_percent).
fn lenient_secs<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<i64>, D::Error> {
    let value = Option::<serde_json::Value>::deserialize(deserializer)?;
    Ok(value.and_then(|v| v.as_i64()))
}

// A hand-edited account that isn't a path costs the tab its record of where
// it ran, not the file: the launch then looks under every account.
fn lenient_path<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<PathBuf>, D::Error> {
    let value = Option::<serde_json::Value>::deserialize(deserializer)?;
    Ok(value.and_then(|v| v.as_str().filter(|s| !s.is_empty()).map(PathBuf::from)))
}

// A tab's own account: a whole path, or one from home with ~.
fn lenient_account<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<PathBuf>, D::Error> {
    let value = Option::<serde_json::Value>::deserialize(deserializer)?;
    Ok(value
        .and_then(|v| v.as_str().map(str::trim).map(str::to_string))
        .filter(|s| crate::accounts::usable(s))
        .map(PathBuf::from))
}

// A record a hand edit may have broken or filled with what no report could
// hold: it is run later, so it is checked again, and is none if it fails.
fn lenient_resume<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<Record>, D::Error> {
    let value = Option::<serde_json::Value>::deserialize(deserializer)?;
    Ok(value
        .and_then(|v| serde_json::from_value::<Record>(v).ok())
        .filter(Record::usable))
}

fn lenient_flag<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<bool, D::Error> {
    let value = Option::<serde_json::Value>::deserialize(deserializer)?;
    Ok(value.and_then(|v| v.as_bool()).unwrap_or(false))
}

// Holding the open file holds the lock; dropping it releases it.
pub struct Lock {
    _file: File,
}

// A tab as tabs.json has it: its fields and its snooze side by side.
#[derive(Clone, Serialize, Deserialize)]
struct DiskTab {
    #[serde(flatten)]
    spec: TabSpec,
    #[serde(flatten)]
    snooze: Snooze,
}

#[derive(Serialize, Deserialize)]
struct Disk {
    version: u64,
    active: usize,
    // Workspaces came later still, the same way: a file with one workspace,
    // Main, showing one pane, is written exactly as before. An older kennel
    // reads a newer file whole, as nothing here refuses fields it doesn't
    // know, and shows every workspace's tabs in its one list.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "spaces::lenient_id"
    )]
    workspace: Option<String>,
    tabs: Vec<DiskTab>,
    // Added after version 1 shipped. Older files have none, and a file
    // without folders is written exactly as before.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    folders: Vec<Folder>,
    #[serde(
        default,
        skip_serializing_if = "Vec::is_empty",
        deserialize_with = "spaces::lenient_list"
    )]
    workspaces: Vec<Space>,
}

pub fn dir() -> PathBuf {
    resolve_dir(env::var_os("KENNEL_STATE_DIR"), platform::state_dir)
}

fn resolve_dir(kennel: Option<OsString>, system: impl FnOnce() -> PathBuf) -> PathBuf {
    match kennel.filter(|d| !d.is_empty()) {
        Some(dir) => dir.into(),
        None => system(),
    }
}

// Why one of kennel's files could not be loaded, for the warning. With
// `unread` the file is still where it was and kennel never read it, so
// nothing may be saved over it until kennel starts again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Trouble {
    pub text: String,
    pub unread: bool,
}

pub fn load(dir: &Path) -> (State, Option<Trouble>) {
    let path = dir.join(FILE);
    let text = match read(&path) {
        Ok(Some(text)) => text,
        Ok(None) => return (State::default(), None),
        Err(trouble) => return (State::default(), Some(trouble)),
    };
    match parse(&text) {
        Ok(state) => (state, None),
        Err(reason) => (State::default(), Some(quarantine(&path, &reason))),
    }
}

// One of kennel's files as text, without the byte order mark some Windows
// editors put first; None when there is no file. Text that isn't UTF-8 is
// broken and moved aside like bad JSON. Any other error, a disk that
// failed for a moment or a file another program holds open, leaves the
// file where it is, since it may read fine next time.
pub fn read(path: &Path) -> Result<Option<String>, Trouble> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(Some(without_bom(&text).to_string())),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(err) if err.kind() == io::ErrorKind::InvalidData => {
            Err(quarantine(path, &err.to_string()))
        }
        Err(err) => Err(Trouble {
            text: format!(
                "Couldn't read {}: {err}. kennel leaves it as it is and saves nothing over \
                 it until it starts again",
                name_of(path)
            ),
            unread: true,
        }),
    }
}

// Every reader of kennel's files goes through this, so a file a Windows
// editor saved reads the same wherever it is read (see read and peek).
pub fn without_bom(text: &str) -> &str {
    text.strip_prefix('\u{feff}').unwrap_or(text)
}

fn name_of(path: &Path) -> String {
    path.file_name().map_or_else(
        || path.display().to_string(),
        |n| n.to_string_lossy().into(),
    )
}

// tabs.json as it is, for a command that only looks (`kennel-desktop why`):
// a missing or broken file is no tabs and no folders, and stays where it is
// for the app to deal with.
pub fn peek(dir: &Path) -> State {
    fs::read_to_string(dir.join(FILE))
        .ok()
        .and_then(|text| parse(without_bom(&text)).ok())
        .unwrap_or_default()
}

pub(crate) fn parse(text: &str) -> Result<State, String> {
    let value: serde_json::Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
    match value.get("version").and_then(serde_json::Value::as_u64) {
        Some(VERSION) => {}
        Some(v) => return Err(format!("unknown version {v}")),
        None => return Err("no version field".to_string()),
    }
    let mut disk: Disk = serde_json::from_value(value).map_err(|e| e.to_string())?;
    let active = disk.active.min(disk.tabs.len().saturating_sub(1));
    // A hand-edited file may have a folder's tabs apart, name a folder that
    // is gone, or put folders inside each other in a loop, and the same for
    // workspaces and their layouts (spaces::tidy).
    folders::tidy(&mut disk.folders);
    let (tabs, snoozes): (Vec<TabSpec>, Vec<Snooze>) =
        disk.tabs.into_iter().map(|t| (t.spec, t.snooze)).unzip();
    let mut state = State {
        active,
        tabs,
        folders: disk.folders,
        workspaces: disk.workspaces,
        workspace: disk.workspace,
        snoozes: Vec::new(),
    };
    // Tidying moves tabs, and each snooze goes along with its tab.
    let order = spaces::tidy(&mut state);
    if snoozes.iter().any(|s| *s != Snooze::default()) {
        state.snoozes = (order.iter())
            .map(|&i| snoozes.get(i).copied().unwrap_or_default())
            .collect();
    }
    Ok(state)
}

// The warning leads with the file's name and says why after a colon, so
// the desktop app shows the name as the toast's heading; where the file went
// says the rest of its path.
//
// A file that can't be moved aside stays unread: saving would put the only
// copy under a new file.
pub fn quarantine(path: &Path, reason: &str) -> Trouble {
    let bad = bad_path(path);
    let name = name_of(path);
    match fs::rename(path, &bad) {
        Ok(()) => Trouble {
            text: format!(
                "Couldn't load {name}: {reason}. Moved it to {}",
                bad.display()
            ),
            unread: false,
        },
        Err(err) => Trouble {
            text: format!(
                "Couldn't load {name}: {reason}. Couldn't move it aside either ({err}), so \
                 kennel saves nothing over {} until it starts again",
                path.display()
            ),
            unread: true,
        },
    }
}

fn bad_path(path: &Path) -> PathBuf {
    let bad = with_suffix(path, ".bad");
    if !bad.exists() {
        return bad;
    }
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let stamped = with_suffix(path, &format!(".bad.{secs}"));
    let mut candidate = stamped.clone();
    let mut n = 1;
    while candidate.exists() {
        candidate = with_suffix(&stamped, &format!(".{n}"));
        n += 1;
    }
    candidate
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    name.into()
}

pub fn save(dir: &Path, state: &State) -> io::Result<()> {
    make_dir(dir)?;
    write_whole(&dir.join(FILE), &encode(state)?)
}

// tabs.json's text for a state.
pub fn encode(state: &State) -> io::Result<Vec<u8>> {
    // The first workspace is never named, so its tabs and folders say
    // nothing, whichever workspace comes first now.
    let first = state.workspaces.first().map(|s| s.id.clone());
    let unless_first = |id: &Option<String>| id.clone().filter(|_| *id != first);
    let disk = Disk {
        version: VERSION,
        active: state.active,
        workspace: unless_first(&state.workspace),
        // Each tab's snooze sits beside its fields.
        tabs: (state.tabs.iter().enumerate())
            .map(|(i, t)| DiskTab {
                spec: TabSpec {
                    workspace: unless_first(&t.workspace),
                    ..t.clone()
                },
                snooze: state.snoozes.get(i).copied().unwrap_or_default(),
            })
            .collect(),
        folders: (state.folders.iter())
            .map(|f| Folder {
                workspace: unless_first(&f.workspace),
                ..f.clone()
            })
            .collect(),
        workspaces: if spaces::only_main(&state.workspaces) {
            Vec::new()
        } else {
            state.workspaces.clone()
        },
    };
    let mut json = serde_json::to_vec_pretty(&disk)?;
    json.push(b'\n');
    Ok(json)
}

// Writes the whole file or leaves the old one, for every file kennel keeps:
// the text goes to a .tmp beside it, reaches the disk, and only then takes
// the file's name. A rename alone doesn't wait for the text, so a power cut
// soon after could leave an empty file under the name on a disk that
// doesn't order the two. Only you may read what it writes (see make_dir):
// a .tmp a crash left is removed first, since opening it again would keep
// the permissions it had.
pub fn write_whole(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let tmp = with_suffix(path, ".tmp");
    let _ = fs::remove_file(&tmp);
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    platform::private(&mut DirBuilder::new(), &mut options);
    let mut file = options.open(&tmp)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    fs::rename(&tmp, path)?;
    if let Some(dir) = path.parent() {
        sync_dir(dir);
    }
    Ok(())
}

// Without syncing the directory, a power cut can lose a rename or a
// removal in it.
fn sync_dir(dir: &Path) {
    if let Ok(dir) = File::open(dir) {
        let _ = dir.sync_all();
    }
}

// The state folder, and any folder above it that isn't there yet, made so
// only you can open it: tabs.json holds the variables folders give their
// tabs, which can be API keys, and the doorbell's socket is in it too.
pub fn make_dir(dir: &Path) -> io::Result<()> {
    let mut folder = DirBuilder::new();
    folder.recursive(true);
    platform::private(&mut folder, &mut OpenOptions::new());
    folder.create(dir)
}

// Taken once as kennel starts, which is also when a state folder an older
// kennel left open to others is closed (close_up).
pub fn lock(dir: &Path) -> io::Result<Option<Lock>> {
    make_dir(dir)?;
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(dir.join("lock"))?;
    // On Linux and macOS this is flock(2), the same lock older kennels take,
    // so they still keep each other out.
    match file.try_lock() {
        Ok(()) => {
            close_up(dir);
            Ok(Some(Lock { _file: file }))
        }
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(err)) => Err(err),
    }
}

// The lock, for a kennel starting: tried again for a moment before another
// kennel is taken to hold it, since `kennel-desktop tabs` and the like look
// at it (held) for an instant, and a status bar runs those every few
// seconds.
pub fn lock_at_start(dir: &Path) -> io::Result<Option<Lock>> {
    let mut waits = 0;
    lock_retrying(dir, || {
        waits += 1;
        if waits > 5 {
            return false;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
        true
    })
}

// The lock, tried again for as long as `again` waits and says to.
fn lock_retrying(dir: &Path, mut again: impl FnMut() -> bool) -> io::Result<Option<Lock>> {
    loop {
        if let Some(lock) = lock(dir)? {
            return Ok(Some(lock));
        }
        if !again() {
            return Ok(None);
        }
    }
}

// Whether a kennel holds the lock, found without taking it: a shared lock
// keeps a starting kennel out only for as long as this takes, and no file
// is touched. The lock file must be there already.
pub fn held(dir: &Path) -> io::Result<bool> {
    let file = File::open(dir.join("lock"))?;
    match file.try_lock_shared() {
        Ok(()) => Ok(false),
        Err(TryLockError::WouldBlock) => Ok(true),
        Err(TryLockError::Error(err)) => Err(err),
    }
}

// Older kennels made the state folder and its files with the umask, often
// readable by everyone. The folder and kennel's own files in it (each .json,
// and the .bad and .tmp copies beside them) become yours alone; anything
// else someone put there, and any link, stays as it is. Best effort: a file
// that can't be changed is no reason not to start.
fn close_up(dir: &Path) {
    let _ = platform::make_private(dir);
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        let kennels = name.ends_with(".json") || name.contains(".json.");
        if kennels && entry.file_type().is_ok_and(|t| t.is_file()) {
            let _ = platform::make_private(&entry.path());
        }
    }
}

// The sessions whose agents were in the middle of a turn, kept in a file
// of its own beside tabs.json so that file never changes for it. The
// desktop app writes it whenever that set changes and leaves it alone as it
// quits, so after a crash, a power cut or a quit with agents at work the
// next start knows which turns were cut off (src/turn.rs says whether each
// really was). With none mid-turn there is no file.
const MID_TURN: &str = "mid-turn.json";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MidTurn {
    pub provider: Provider,
    pub session: String,
    // Waiting on you rather than at work: the call it is about was asked
    // for, never run, and the next start must not say it was running.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub waiting: bool,
}

#[derive(Serialize, Deserialize)]
struct MidTurnDisk {
    version: u64,
    sessions: Vec<MidTurn>,
}

pub fn save_mid_turn(dir: &Path, sessions: &[MidTurn]) -> io::Result<()> {
    let path = dir.join(MID_TURN);
    if sessions.is_empty() {
        return match fs::remove_file(&path) {
            Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(err) => Err(err),
            Ok(()) => {
                sync_dir(dir);
                Ok(())
            }
        };
    }
    make_dir(dir)?;
    let disk = MidTurnDisk {
        version: VERSION,
        sessions: sessions.to_vec(),
    };
    // Written whole and synced, file and folder, as it is there for the
    // power cut.
    write_whole(&path, &serde_json::to_vec(&disk)?)
}

// What the last run left, read once as kennel starts and taken away, so
// turns that are not continued now are not offered again on every start.
// A missing or unreadable file is none, and a half-written copy left by a
// crash before its rename goes too.
pub fn take_mid_turn(dir: &Path) -> Vec<MidTurn> {
    let path = dir.join(MID_TURN);
    let sessions = fs::read(&path)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<MidTurnDisk>(&bytes).ok())
        .map(|disk| disk.sessions)
        .unwrap_or_default();
    let _ = fs::remove_file(&path);
    let _ = fs::remove_file(with_suffix(&path, ".tmp"));
    sessions
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder_with_a_token() -> State {
        let mut state = State::default();
        state.folders.push(Folder {
            id: "f1".into(),
            name: "work".into(),
            collapsed: false,
            env: [("ANTHROPIC_API_KEY".into(), "sk-ant-secret".into())].into(),
            parent: None,
            account: None,
            workspace: None,
            race: None,
        });
        state
    }

    #[test]
    fn only_you_can_read_the_folders_variables() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("state/kennel");
        save(&dir, &folder_with_a_token()).unwrap();
        assert!(platform::is_private_folder(&dir));
        assert!(platform::is_private_folder(dir.parent().unwrap()));
        assert!(platform::is_private(&dir.join(FILE)));
        // A .tmp a crash left open to others is not written into as it is.
        let tmp_file = with_suffix(&dir.join(FILE), ".tmp");
        fs::write(&tmp_file, "half").unwrap();
        platform::set_file_mode(&tmp_file, 0o644).unwrap();
        save(&dir, &folder_with_a_token()).unwrap();
        assert!(platform::is_private(&dir.join(FILE)));
    }

    #[test]
    fn a_state_folder_an_older_kennel_left_open_is_closed_at_start() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let open = |name: &str| {
            let path = dir.join(name);
            fs::write(&path, "{}").unwrap();
            platform::set_file_mode(&path, 0o644).unwrap();
            path
        };
        let kennels = [
            open(FILE),
            open("desktop.json"),
            open("tabs.json.bad.1700000000"),
            open("keys.json.tmp"),
        ];
        let theirs = open("notes.txt");
        platform::set_file_mode(dir, 0o755).unwrap();
        let _lock = lock(dir).unwrap().unwrap();
        assert!(platform::is_private_folder(dir));
        for path in &kennels {
            assert!(platform::is_private(path), "{}", path.display());
        }
        assert_eq!(platform::file_mode(&fs::metadata(&theirs).unwrap()), 0o644);
    }

    #[test]
    fn the_turns_in_progress_are_kept_until_the_next_start_takes_them() {
        let tmp = tempfile::tempdir().unwrap();
        let turn = |id: &str| MidTurn {
            provider: Provider::Claude,
            session: id.into(),
            waiting: false,
        };
        assert!(take_mid_turn(tmp.path()).is_empty());
        save_mid_turn(tmp.path(), &[turn("a"), turn("b")]).unwrap();
        save_mid_turn(tmp.path(), &[turn("b")]).unwrap();
        assert_eq!(take_mid_turn(tmp.path()), [turn("b")]);
        // Taken: the start after that has nothing.
        assert!(take_mid_turn(tmp.path()).is_empty());
        // None left mid-turn leaves no file at all, and tabs.json is not
        // touched by any of it.
        save_mid_turn(tmp.path(), &[turn("c")]).unwrap();
        save_mid_turn(tmp.path(), &[]).unwrap();
        save_mid_turn(tmp.path(), &[]).unwrap();
        assert!(!tmp.path().join(MID_TURN).exists());
        assert!(!tmp.path().join(FILE).exists());
        // A broken file is nothing to offer, and goes.
        fs::write(tmp.path().join(MID_TURN), "{not json").unwrap();
        assert!(take_mid_turn(tmp.path()).is_empty());
        assert!(!tmp.path().join(MID_TURN).exists());
        // A copy a crash left before its rename goes at the next start.
        let half = with_suffix(&tmp.path().join(MID_TURN), ".tmp");
        fs::write(&half, "{\"version\":1,\"sess").unwrap();
        assert!(take_mid_turn(tmp.path()).is_empty());
        assert!(!half.exists());
    }

    #[test]
    fn a_turn_waiting_on_you_is_noted_as_waiting() {
        let tmp = tempfile::tempdir().unwrap();
        let waiting = MidTurn {
            provider: Provider::Claude,
            session: "w".into(),
            waiting: true,
        };
        save_mid_turn(tmp.path(), std::slice::from_ref(&waiting)).unwrap();
        assert_eq!(take_mid_turn(tmp.path()), [waiting]);
        // An entry without the field reads as at work.
        fs::write(
            tmp.path().join(MID_TURN),
            r#"{"version":1,"sessions":[{"provider":"claude","session":"a"}]}"#,
        )
        .unwrap();
        assert!(!take_mid_turn(tmp.path())[0].waiting);
    }

    fn sample() -> State {
        State {
            active: 1,
            tabs: vec![
                TabSpec {
                    chosen_account: None,
                    resume: None,
                    name: Some("psdlift".into()),
                    cwd: "/home/me/Coding/psdlift".into(),
                    provider: Provider::Claude,
                    session: Some("da7e08a2-7f5e-4155-8d7d-ae2a7bee9911".into()),
                    folder: None,
                    above: None,
                    agent: None,
                    note: None,
                    pinned: false,
                    screen: None,
                    brake: None,
                    forked_from: None,
                    not_run: None,
                    workspace: None,
                    pane: None,
                    account: None,
                },
                TabSpec {
                    chosen_account: None,
                    resume: None,
                    name: None,
                    cwd: "/home/me/os-lab".into(),
                    provider: Provider::Codex,
                    session: None,
                    folder: None,
                    above: None,
                    agent: None,
                    note: None,
                    pinned: false,
                    screen: None,
                    brake: None,
                    forked_from: None,
                    not_run: None,
                    workspace: None,
                    pane: None,
                    account: None,
                },
            ],
            ..State::default()
        }
    }

    // Loading puts each workspace's tabs together, and a snooze moves with
    // its tab, also across a save and a load.
    #[test]
    fn a_snooze_stays_with_its_tab_when_workspaces_put_the_tabs_in_order() {
        let tmp = tempfile::tempdir().unwrap();
        let text = r#"{"version":1,"active":0,"tabs":[
            {"cwd":"/","provider":"shell","session":null,"name":"b1","workspace":"b",
             "snoozed_until":1800000000},
            {"cwd":"/","provider":"shell","session":null,"name":"a1"},
            {"cwd":"/","provider":"shell","session":null,"name":"b2","workspace":"b",
             "snoozed_until_opened":true}],
            "workspaces":[{"id":"a","name":"Main"},{"id":"b","name":"Side"}]}"#;
        fs::write(tmp.path().join(FILE), text).unwrap();
        for _ in 0..2 {
            let (state, msg) = load(tmp.path());
            assert_eq!(msg, None);
            let snooze = |name: &str| {
                let i = (state.tabs.iter())
                    .position(|t| t.name.as_deref() == Some(name))
                    .unwrap();
                state.snoozes.get(i).copied().unwrap_or_default()
            };
            assert_eq!(snooze("b1").until, Some(1_800_000_000));
            assert!(snooze("b2").until_opened);
            assert_eq!(snooze("a1"), Snooze::default());
            save(tmp.path(), &state).unwrap();
        }
    }

    #[test]
    fn a_snooze_is_kept_with_its_tab_and_older_files_have_none() {
        let tmp = tempfile::tempdir().unwrap();
        let mut state = sample();
        // Pinned tabs load first, so the second tab moves to the top and
        // its snooze has to move with it.
        state.tabs[1].pinned = true;
        let snoozed = Snooze {
            until: Some(1_800_000_000),
            until_opened: false,
        };
        state.snoozes = vec![Snooze::default(), snoozed];
        save(tmp.path(), &state).unwrap();
        let text = fs::read_to_string(tmp.path().join(FILE)).unwrap();
        let value: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(value["tabs"][1]["snoozed_until"], 1_800_000_000);
        let plain = value["tabs"][0].as_object().unwrap();
        assert!(!plain.keys().any(|k| k.starts_with("snoozed")), "{text}");
        let (loaded, msg) = load(tmp.path());
        assert_eq!(msg, None);
        assert_eq!(loaded.tabs[0].cwd, state.tabs[1].cwd);
        assert_eq!(loaded.snoozes, [snoozed, Snooze::default()]);

        // Until you open it, and a hand-edited snooze that makes no sense
        // costs only the snooze.
        let file = r#"{"version":1,"active":0,"tabs":[
            {"cwd":"/a","provider":"shell","session":null,"snoozed_until_opened":true},
            {"cwd":"/b","provider":"shell","session":null,"snoozed_until":"soon",
             "snoozed_until_opened":"yes"}]}"#;
        fs::write(tmp.path().join(FILE), file).unwrap();
        let (loaded, msg) = load(tmp.path());
        assert_eq!((loaded.tabs.len(), msg), (2, None));
        let opened = Snooze {
            until: None,
            until_opened: true,
        };
        assert_eq!(loaded.snoozes, [opened, Snooze::default()]);

        // A file from before snoozes were kept loads as it did.
        let old = r#"{"version":1,"active":0,"tabs":[
            {"name":null,"cwd":"/","provider":"shell","session":null}]}"#;
        fs::write(tmp.path().join(FILE), old).unwrap();
        let (loaded, msg) = load(tmp.path());
        assert_eq!((loaded.tabs.len(), loaded.snoozes.len(), msg), (1, 0, None));
    }

    fn entries(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn round_trip() {
        let tmp = tempfile::tempdir().unwrap();
        let state = sample();
        save(tmp.path(), &state).unwrap();
        assert_eq!(load(tmp.path()), (state, None));
    }

    #[test]
    fn folders_round_trip_and_old_files_still_load() {
        let tmp = tempfile::tempdir().unwrap();
        let mut state = sample();
        let folder = Folder::new("college");
        state.tabs[0].folder = Some(folder.id.clone());
        state.folders.push(Folder {
            collapsed: true,
            ..folder
        });
        save(tmp.path(), &state).unwrap();
        assert_eq!(load(tmp.path()), (state, None));

        let old = r#"{"version":1,"active":0,"tabs":[
            {"name":null,"cwd":"/","provider":"shell","session":null}]}"#;
        fs::write(tmp.path().join(FILE), old).unwrap();
        let (state, msg) = load(tmp.path());
        assert_eq!((state.tabs[0].folder.as_ref(), msg), (None, None));
        assert!(state.folders.is_empty());
    }

    #[test]
    fn an_agent_tab_is_a_shell_to_older_builds() {
        let tmp = tempfile::tempdir().unwrap();
        let mut state = sample();
        state.tabs[1].provider = Provider::Shell;
        state.tabs[1].agent = Some("opencode".into());
        assert!(!state.tabs[1].is_shell());
        save(tmp.path(), &state).unwrap();
        let text = fs::read_to_string(tmp.path().join(FILE)).unwrap();
        let value: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(value["tabs"][1]["provider"], "shell");
        assert_eq!(value["tabs"][1]["agent"], "opencode");
        assert!(!text.contains("\"agent\": null"), "{text}");
        assert_eq!(load(tmp.path()), (state, None));
    }

    #[test]
    fn notes_pins_and_screens_round_trip_and_stay_out_of_plain_tabs() {
        let tmp = tempfile::tempdir().unwrap();
        let mut state = sample();
        state.tabs[1].note = Some("waiting on ci, then merge".into());
        state.tabs[1].pinned = true;
        state.tabs[1].screen = Some("0f1e".into());
        save(tmp.path(), &state).unwrap();
        let text = fs::read_to_string(tmp.path().join(FILE)).unwrap();
        let value: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(value["tabs"][1]["note"], "waiting on ci, then merge");
        assert_eq!(value["tabs"][1]["pinned"], true);
        let plain = value["tabs"][0].as_object().unwrap();
        assert!(!plain.contains_key("note") && !plain.contains_key("pinned"));
        assert!(!plain.contains_key("screen"), "{text}");
        // Pinned tabs come first when loaded.
        let (loaded, _) = load(tmp.path());
        assert_eq!(loaded.tabs[0], state.tabs[1]);
        assert_eq!(loaded.active, 0);
    }

    #[test]
    fn a_resume_record_round_trips_and_older_files_load_without_one() {
        let tmp = tempfile::tempdir().unwrap();
        let mut state = sample();
        state.tabs[0].resume = Some(Record {
            argv: vec!["nvim".into(), "-S".into(), "/s/1.vim".into()],
            cwd: Some("/home/me/Coding/psdlift".into()),
            seen_cwd: None,
        });
        save(tmp.path(), &state).unwrap();
        let text = fs::read_to_string(tmp.path().join(FILE)).unwrap();
        let value: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(
            value["tabs"][0]["resume"],
            serde_json::json!({"argv":["nvim","-S","/s/1.vim"],"cwd":"/home/me/Coding/psdlift"})
        );
        assert!(!value["tabs"][1].as_object().unwrap().contains_key("resume"));
        assert_eq!(load(tmp.path()), (state, None));
        // Written before resuming: every tab loads with none.
        let old = r#"{"version":1,"active":0,"tabs":[{"name":null,"cwd":"/a","provider":"shell","session":null}]}"#;
        fs::write(tmp.path().join(FILE), old).unwrap();
        let (loaded, warning) = load(tmp.path());
        assert_eq!((loaded.tabs[0].resume.clone(), warning), (None, None));
        // What no report could hold is none, and the file still loads: it
        // would otherwise be run later.
        let odds = [
            "null",
            "5",
            r#""nvim""#,
            r#"{}"#,
            r#"{"argv":[]}"#,
            r#"{"argv":["./run.sh"]}"#,
            r#"{"argv":["nvim","a\nb"]}"#,
            r#"{"argv":["nvim"],"cwd":"rel"}"#,
            r#"{"argv":[1]}"#,
        ];
        for odd in odds {
            let text = old.replace(
                r#""session":null"#,
                &format!(r#""session":null,"resume":{odd}"#),
            );
            fs::write(tmp.path().join(FILE), text).unwrap();
            let (loaded, warning) = load(tmp.path());
            assert_eq!(
                (loaded.tabs[0].resume.clone(), warning),
                (None, None),
                "{odd}"
            );
        }
    }

    #[test]
    fn brakes_round_trip_and_older_files_load_without_one() {
        let tmp = tempfile::tempdir().unwrap();
        let mut state = sample();
        state.tabs[0].brake = Some(Brake::five_hour(20));
        save(tmp.path(), &state).unwrap();
        let text = fs::read_to_string(tmp.path().join(FILE)).unwrap();
        let value: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(value["tabs"][0]["brake"], 20);
        assert!(!value["tabs"][1].as_object().unwrap().contains_key("brake"));
        assert_eq!(load(tmp.path()), (state, None));
        // Written before brakes: every tab loads with none.
        let old = r#"{"version":1,"active":0,"tabs":[{"name":null,"cwd":"/a","provider":"claude","session":null}]}"#;
        fs::write(tmp.path().join(FILE), old).unwrap();
        let (loaded, warning) = load(tmp.path());
        assert_eq!((loaded.tabs[0].brake, warning), (None, None));
        // A brake no kennel writes turns off, and the file still loads.
        let odds = [
            "0",
            "250",
            "\"20\"",
            "-5",
            "null",
            "12.5",
            r#"{"at":20}"#,
            r#"{"at":0,"window":"weekly"}"#,
            r#"{"at":20,"window":"monthly"}"#,
            r#"{"window":"weekly"}"#,
        ];
        for odd in odds {
            let text = old.replace(
                r#""session":null"#,
                &format!(r#""session":null,"brake":{odd}"#),
            );
            fs::write(tmp.path().join(FILE), text).unwrap();
            let (loaded, warning) = load(tmp.path());
            assert_eq!(
                (loaded.tabs.len(), loaded.tabs[0].brake, warning),
                (1, None, None),
                "{odd}"
            );
        }
    }

    // A brake on the weekly window is written as an object, read back as
    // it was, and the 5-hour one as the bare number it always was, so a
    // file with one loads unchanged in this kennel and the ones before.
    #[test]
    fn a_weekly_brake_round_trips_beside_a_five_hour_one() {
        let tmp = tempfile::tempdir().unwrap();
        let mut state = sample();
        state.tabs[0].brake = Some(Brake {
            at: 30,
            window: BrakeWindow::Weekly,
        });
        state.tabs[1].brake = Some(Brake::five_hour(20));
        save(tmp.path(), &state).unwrap();
        let text = fs::read_to_string(tmp.path().join(FILE)).unwrap();
        let value: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(
            value["tabs"][0]["brake"],
            serde_json::json!({"at": 30, "window": "weekly"})
        );
        assert_eq!(value["tabs"][1]["brake"], 20);
        assert_eq!(load(tmp.path()), (state, None));
        // Written out by hand as an object, the 5-hour one loads too.
        let old = r#"{"version":1,"active":0,"tabs":[{"name":null,"cwd":"/a","provider":"claude","session":null,"brake":{"at":40,"window":"five_hour"}}]}"#;
        fs::write(tmp.path().join(FILE), old).unwrap();
        let (loaded, warning) = load(tmp.path());
        assert_eq!(
            (loaded.tabs[0].brake, warning),
            (Some(Brake::five_hour(40)), None)
        );
    }

    // tabs.json as the kennel before workspaces knew it, field for field, to
    // stand for that kennel reading and writing a newer file.
    mod before_workspaces {
        use super::*;

        #[derive(Serialize, Deserialize)]
        pub struct Disk {
            pub version: u64,
            pub active: usize,
            pub tabs: Vec<Tab>,
            #[serde(default, skip_serializing_if = "Vec::is_empty")]
            pub folders: Vec<Folder>,
        }

        #[derive(Serialize, Deserialize)]
        pub struct Tab {
            #[serde(default)]
            pub name: Option<String>,
            pub cwd: PathBuf,
            pub provider: Provider,
            pub session: Option<String>,
            #[serde(default, skip_serializing_if = "Option::is_none")]
            pub folder: Option<String>,
            #[serde(default, skip_serializing_if = "Option::is_none")]
            pub above: Option<String>,
            #[serde(default, skip_serializing_if = "Option::is_none")]
            pub agent: Option<String>,
            #[serde(default, skip_serializing_if = "Option::is_none")]
            pub note: Option<String>,
            #[serde(default, skip_serializing_if = "std::ops::Not::not")]
            pub pinned: bool,
            #[serde(default, skip_serializing_if = "Option::is_none")]
            pub screen: Option<String>,
            #[serde(default, skip_serializing_if = "Option::is_none")]
            pub brake: Option<u8>,
            #[serde(default, skip_serializing_if = "Option::is_none")]
            pub forked_from: Option<String>,
            #[serde(default, skip_serializing_if = "Option::is_none")]
            pub not_run: Option<NotRun>,
        }

        #[derive(Serialize, Deserialize)]
        pub struct Folder {
            pub id: String,
            pub name: String,
            #[serde(default)]
            pub collapsed: bool,
            #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
            pub env: std::collections::BTreeMap<String, String>,
            #[serde(default, skip_serializing_if = "Option::is_none")]
            pub parent: Option<String>,
        }

        // The bytes that kennel wrote.
        pub fn write(state: &State) -> Vec<u8> {
            let disk = Disk {
                version: VERSION,
                active: state.active,
                tabs: (state.tabs.iter())
                    .map(|t| Tab {
                        name: t.name.clone(),
                        cwd: t.cwd.clone(),
                        provider: t.provider,
                        session: t.session.clone(),
                        folder: t.folder.clone(),
                        above: t.above.clone(),
                        agent: t.agent.clone(),
                        note: t.note.clone(),
                        pinned: t.pinned,
                        screen: t.screen.clone(),
                        brake: t
                            .brake
                            .filter(|b| b.window == BrakeWindow::FiveHour)
                            .map(|b| b.at),
                        forked_from: t.forked_from.clone(),
                        not_run: t.not_run.clone(),
                    })
                    .collect(),
                folders: (state.folders.iter())
                    .map(|f| Folder {
                        id: f.id.clone(),
                        name: f.name.clone(),
                        collapsed: f.collapsed,
                        env: f.env.clone(),
                        parent: f.parent.clone(),
                    })
                    .collect(),
            };
            let mut json = serde_json::to_vec_pretty(&disk).unwrap();
            json.push(b'\n');
            json
        }
    }

    // Two workspaces: Main with the api tab beside a shell, and Client
    // work with a folder of its own holding a codex tab.
    fn with_workspaces() -> State {
        let mut state = sample();
        let main = Space {
            columns: vec![
                spaces::Column {
                    width: 0.6,
                    split: None,
                },
                spaces::Column {
                    width: 0.4,
                    split: None,
                },
            ],
            ..Space::main()
        };
        let client = Space::new("Client work");
        let mut folder = Folder::new("Client");
        folder.workspace = Some(client.id.clone());
        folder
            .env
            .insert("CODEX_HOME".into(), "~/.codex-client".into());
        state.tabs[0].pane = Some(1);
        state.active = 1;
        state.tabs.push(TabSpec {
            name: Some("site".into()),
            cwd: "/home/me/site".into(),
            folder: Some(folder.id.clone()),
            workspace: Some(client.id.clone()),
            pane: Some(0),
            ..state.tabs[1].clone()
        });
        state.folders.push(folder);
        state.workspaces = vec![main, client];
        state
    }

    #[test]
    fn a_file_from_before_workspaces_loads_into_main_with_one_pane() {
        let tmp = tempfile::tempdir().unwrap();
        let mut old = sample();
        old.tabs[0].folder = Some("f".into());
        old.folders.push(Folder {
            id: "f".into(),
            ..Folder::new("work")
        });
        fs::write(tmp.path().join(FILE), before_workspaces::write(&old)).unwrap();
        let (loaded, warning) = load(tmp.path());
        assert_eq!(warning, None);
        // Exactly as it was: one workspace, Main, with nothing to say, every
        // tab in it and none naming a pane, the active one in its one pane.
        assert_eq!(loaded, old);
        assert!(loaded.workspaces.is_empty() && loaded.workspace.is_none());
    }

    #[test]
    fn one_workspace_with_one_pane_is_written_exactly_as_before() {
        let mut state = sample();
        state.tabs[0].folder = Some("f".into());
        state.folders.push(Folder {
            id: "f".into(),
            ..Folder::new("work")
        });
        let before = before_workspaces::write(&state);
        assert_eq!(encode(&state).unwrap(), before);
        // The same with Main written out, as the desktop app keeps it, and
        // its tabs naming it.
        let main = Space::main();
        state.workspaces = vec![main.clone()];
        state.workspace = Some(main.id.clone());
        for tab in &mut state.tabs {
            tab.workspace = Some(main.id.clone());
        }
        state.folders[0].workspace = Some(main.id.clone());
        assert_eq!(encode(&state).unwrap(), before);
    }

    #[test]
    fn workspaces_panes_and_widths_round_trip() {
        let tmp = tempfile::tempdir().unwrap();
        let state = with_workspaces();
        save(tmp.path(), &state).unwrap();
        let text = fs::read_to_string(tmp.path().join(FILE)).unwrap();
        let value: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(value["workspaces"][0]["columns"][0]["width"], 0.6);
        assert_eq!(value["workspaces"][1]["name"], "Client work");
        assert_eq!(value["tabs"][0]["pane"], 1);
        // Main's tabs and the active tab name nothing they don't need to.
        let active = value["tabs"][1].as_object().unwrap();
        assert!(!active.contains_key("pane") && !active.contains_key("workspace"));
        assert!(!text.contains("\"workspace\": null"), "{text}");
        assert_eq!(load(tmp.path()), (state.clone(), None));
        // Loaded and saved again by a kennel that changes nothing, the file
        // is the same to the byte.
        save(tmp.path(), &load(tmp.path()).0).unwrap();
        assert_eq!(fs::read_to_string(tmp.path().join(FILE)).unwrap(), text);
    }

    #[test]
    fn an_older_kennel_keeps_every_tab_of_a_newer_file() {
        let tmp = tempfile::tempdir().unwrap();
        let newer = with_workspaces();
        save(tmp.path(), &newer).unwrap();
        let text = fs::read_to_string(tmp.path().join(FILE)).unwrap();
        // It reads the whole file: every tab of every workspace, every
        // session, every folder with its variables.
        let old: before_workspaces::Disk = serde_json::from_str(&text).unwrap();
        assert_eq!(old.tabs.len(), 3);
        let sessions: Vec<_> = old.tabs.iter().map(|t| t.session.clone()).collect();
        let wanted: Vec<_> = newer.tabs.iter().map(|t| t.session.clone()).collect();
        assert_eq!(sessions, wanted);
        assert_eq!(old.folders[0].env["CODEX_HOME"], "~/.codex-client");
        // What it writes back forgets workspaces and splits, never a tab:
        // this kennel then finds them all in Main with one pane.
        let mut written = newer.clone();
        written.workspaces.clear();
        written.folders[0].workspace = None;
        for tab in &mut written.tabs {
            tab.workspace = None;
            tab.pane = None;
        }
        fs::write(tmp.path().join(FILE), before_workspaces::write(&written)).unwrap();
        let (loaded, warning) = load(tmp.path());
        assert_eq!(warning, None);
        assert_eq!(loaded.tabs.len(), 3);
        assert!(loaded.workspaces.is_empty());
        assert!(
            loaded
                .tabs
                .iter()
                .all(|t| t.workspace.is_none() && t.pane.is_none())
        );
        // The folder's tab now comes first in the one list.
        let mut sessions: Vec<_> = loaded.tabs.iter().map(|t| t.session.clone()).collect();
        let mut wanted = wanted;
        sessions.sort();
        wanted.sort();
        assert_eq!(sessions, wanted);
    }

    // There is no TUI in this checkout any more; what it stood for is any
    // reader that loads tabs.json through this module and saves it again
    // without looking at workspaces, which keeps them all.
    #[test]
    fn a_reader_that_ignores_workspaces_still_saves_them() {
        let tmp = tempfile::tempdir().unwrap();
        let newer = with_workspaces();
        save(tmp.path(), &newer).unwrap();
        let (mut state, _) = load(tmp.path());
        // It renames a tab and saves, as any change does.
        state.tabs[0].name = Some("renamed".into());
        save(tmp.path(), &state).unwrap();
        let (again, _) = load(tmp.path());
        assert_eq!(again.workspaces, newer.workspaces);
        assert_eq!(again.tabs[2].workspace, newer.tabs[2].workspace);
        assert_eq!(again.tabs[0].pane, Some(1));
    }

    // A file as a kennel with workspaces but without their accounts writes
    // it: this one loads it whole and, changing nothing, writes it back to
    // the byte.
    #[test]
    fn a_file_from_before_workspace_accounts_saves_unchanged() {
        let tmp = tempfile::tempdir().unwrap();
        let text = r#"{
  "version": 1,
  "active": 1,
  "workspace": "6f1d",
  "tabs": [
    {
      "name": null,
      "cwd": "/home/me/site",
      "provider": "codex",
      "session": null,
      "folder": "f",
      "workspace": "6f1d",
      "pane": 0
    },
    {
      "name": "api",
      "cwd": "/home/me/api",
      "provider": "claude",
      "session": "11111111-1111-4111-8111-111111111111",
      "workspace": "6f1d"
    }
  ],
  "folders": [
    {
      "id": "f",
      "name": "Client",
      "collapsed": false,
      "env": {
        "CODEX_HOME": "~/.codex-client"
      },
      "workspace": "6f1d"
    }
  ],
  "workspaces": [
    {
      "id": "0b7e",
      "name": "Main"
    },
    {
      "id": "6f1d",
      "name": "Work",
      "columns": [
        {
          "width": 0.5
        },
        {
          "width": 0.5
        }
      ],
      "focus": 1
    }
  ]
}
"#;
        fs::write(tmp.path().join(FILE), text).unwrap();
        let (state, warning) = load(tmp.path());
        assert_eq!(warning, None);
        assert!(
            state
                .workspaces
                .iter()
                .all(|s| s.env.is_empty() && s.account.is_none())
        );
        assert!(state.tabs.iter().all(|t| t.account.is_none()));
        save(tmp.path(), &state).unwrap();
        assert_eq!(fs::read_to_string(tmp.path().join(FILE)).unwrap(), text);
    }

    #[test]
    fn a_workspace_account_round_trips_even_on_a_lone_main() {
        let tmp = tempfile::tempdir().unwrap();
        let mut state = sample();
        let mut main = Space::main();
        main.env
            .insert("CLAUDE_CONFIG_DIR".into(), "~/.claude-work".into());
        main.account = Some("work".into());
        state.workspaces = vec![main.clone()];
        // A lone Main on another account is written, or the account would
        // be lost.
        let text = String::from_utf8(encode(&state).unwrap()).unwrap();
        assert!(text.contains("\"account\": \"work\""), "{text}");
        save(tmp.path(), &state).unwrap();
        let (loaded, _) = load(tmp.path());
        assert_eq!(loaded.workspaces, vec![main]);
        // Main back on kennel's own goes back to writing nothing.
        state.workspaces[0].env.clear();
        state.workspaces[0].account = None;
        assert!(
            !String::from_utf8(encode(&state).unwrap())
                .unwrap()
                .contains("workspaces")
        );
    }

    #[test]
    fn a_hand_edited_workspace_environment_never_costs_the_file() {
        let tmp = tempfile::tempdir().unwrap();
        let text = r#"{"version":1,"active":0,"tabs":[],"workspaces":[
            {"id":"a","name":"Main","env":"CLAUDE_CONFIG_DIR=~/.x","account":7},
            {"id":"b","name":"Work","env":{"CODEX_HOME":"~/.codex-work","N":3,"L":["x"]},"account":"  "},
            {"id":"c","name":"Play","env":null,"account":" play "}
        ]}"#;
        fs::write(tmp.path().join(FILE), text).unwrap();
        let (state, warning) = load(tmp.path());
        assert_eq!(warning, None);
        assert_eq!(state.workspaces.len(), 3);
        assert!(state.workspaces[0].env.is_empty());
        assert_eq!(state.workspaces[0].account, None);
        let env: Vec<_> = state.workspaces[1].env.iter().collect();
        assert_eq!(
            env,
            [(&"CODEX_HOME".to_string(), &"~/.codex-work".to_string())]
        );
        assert_eq!(state.workspaces[1].account, None);
        assert!(state.workspaces[2].env.is_empty());
        assert_eq!(state.workspaces[2].account.as_deref(), Some("play"));
    }

    #[test]
    fn the_account_a_tab_ran_on_round_trips_and_stays_out_of_plain_tabs() {
        let tmp = tempfile::tempdir().unwrap();
        let mut state = sample();
        state.tabs[0].account = Some("/home/me/.claude-work".into());
        save(tmp.path(), &state).unwrap();
        let text = fs::read_to_string(tmp.path().join(FILE)).unwrap();
        assert_eq!(text.matches("\"account\"").count(), 1, "{text}");
        assert_eq!(load(tmp.path()).0, state);
        // Anything but a path, by hand, is not known.
        let edited = text.replace("\"/home/me/.claude-work\"", "42");
        fs::write(tmp.path().join(FILE), edited).unwrap();
        let (loaded, warning) = load(tmp.path());
        assert_eq!(warning, None);
        assert_eq!(loaded.tabs[0].account, None);
    }

    #[test]
    fn a_session_that_never_ran_keeps_its_task_and_older_files_load_without_one() {
        let tmp = tempfile::tempdir().unwrap();
        let mut state = sample();
        state.tabs[0].not_run = Some(NotRun {
            task: Some("fix the login test".into()),
        });
        state.tabs[1].not_run = Some(NotRun::default());
        save(tmp.path(), &state).unwrap();
        let text = fs::read_to_string(tmp.path().join(FILE)).unwrap();
        let value: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(value["tabs"][0]["not_run"]["task"], "fix the login test");
        assert_eq!(value["tabs"][1]["not_run"], serde_json::json!({}));
        assert_eq!(load(tmp.path()), (state, None));
        let old = r#"{"version":1,"active":0,"tabs":[{"name":null,"cwd":"/a","provider":"claude","session":null}]}"#;
        fs::write(tmp.path().join(FILE), old).unwrap();
        let (loaded, warning) = load(tmp.path());
        assert_eq!((loaded.tabs[0].not_run.clone(), warning), (None, None));
        // A tab that ran writes nothing of it.
        save(tmp.path(), &sample()).unwrap();
        let text = fs::read_to_string(tmp.path().join(FILE)).unwrap();
        assert!(!text.contains("not_run"));
    }

    #[test]
    fn a_file_without_folders_keeps_its_old_shape() {
        let tmp = tempfile::tempdir().unwrap();
        save(tmp.path(), &sample()).unwrap();
        let text = fs::read_to_string(tmp.path().join(FILE)).unwrap();
        assert!(!text.contains("folder"), "{text}");
    }

    #[test]
    fn file_shape_matches_spec() {
        let tmp = tempfile::tempdir().unwrap();
        save(tmp.path(), &sample()).unwrap();
        let text = fs::read_to_string(tmp.path().join(FILE)).unwrap();
        let value: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(value["version"], 1);
        assert_eq!(value["active"], 1);
        assert_eq!(value["tabs"][0]["provider"], "claude");
        assert_eq!(value["tabs"][1]["session"], serde_json::Value::Null);
        assert!(text.contains("\n  \"tabs\""));
    }

    #[test]
    fn save_creates_dir() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("a/b");
        save(&dir, &sample()).unwrap();
        assert_eq!(load(&dir).0, sample());
    }

    #[test]
    fn save_overwrites_and_leaves_no_tmp() {
        let tmp = tempfile::tempdir().unwrap();
        save(tmp.path(), &sample()).unwrap();
        save(tmp.path(), &State::default()).unwrap();
        assert_eq!(entries(tmp.path()), [FILE]);
        assert_eq!(load(tmp.path()), (State::default(), None));
    }

    #[test]
    fn missing_file() {
        let tmp = tempfile::tempdir().unwrap();
        assert_eq!(load(tmp.path()), (State::default(), None));
        assert!(entries(tmp.path()).is_empty());
    }

    #[test]
    fn missing_dir() {
        let tmp = tempfile::tempdir().unwrap();
        assert_eq!(load(&tmp.path().join("nope")), (State::default(), None));
    }

    #[test]
    fn broken_file_is_moved_aside() {
        let tmp = tempfile::tempdir().unwrap();
        fs::write(tmp.path().join(FILE), "{ not json").unwrap();
        let (state, msg) = load(tmp.path());
        assert_eq!(state, State::default());
        let msg = msg.unwrap();
        assert!(!msg.unread);
        let msg = msg.text;
        assert!(msg.contains("tabs.json.bad"), "{msg}");
        assert_eq!(entries(tmp.path()), ["tabs.json.bad"]);
        let kept = fs::read_to_string(tmp.path().join("tabs.json.bad")).unwrap();
        assert_eq!(kept, "{ not json");
    }

    // A read that fails for another reason (here tabs.json is a folder) may
    // work next time, so the file stays and nothing is saved over it.
    #[test]
    fn a_file_that_cannot_be_read_stays_where_it_is_unread() {
        let tmp = tempfile::tempdir().unwrap();
        fs::create_dir(tmp.path().join(FILE)).unwrap();
        let (state, trouble) = load(tmp.path());
        assert_eq!(state, State::default());
        let trouble = trouble.unwrap();
        assert!(trouble.unread, "{trouble:?}");
        assert!(trouble.text.starts_with("Couldn't read tabs.json: "));
        assert!(
            trouble.text.contains("saves nothing over it"),
            "{trouble:?}"
        );
        assert_eq!(entries(tmp.path()), [FILE]);
    }

    #[test]
    fn a_file_that_is_not_utf8_is_moved_aside() {
        let tmp = tempfile::tempdir().unwrap();
        fs::write(tmp.path().join(FILE), b"{\"version\": 1, \xff}").unwrap();
        let (state, trouble) = load(tmp.path());
        assert_eq!(state, State::default());
        assert!(!trouble.unwrap().unread);
        assert_eq!(entries(tmp.path()), ["tabs.json.bad"]);
    }

    #[test]
    fn a_byte_order_mark_from_a_windows_editor_costs_nothing() {
        let tmp = tempfile::tempdir().unwrap();
        save(tmp.path(), &sample()).unwrap();
        let text = fs::read_to_string(tmp.path().join(FILE)).unwrap();
        fs::write(tmp.path().join(FILE), format!("\u{feff}{text}")).unwrap();
        // `kennel-desktop why` sees the same tabs the app loads.
        assert_eq!(peek(tmp.path()), sample());
        assert_eq!(load(tmp.path()), (sample(), None));
    }

    #[test]
    fn bad_collision_gets_timestamp() {
        let tmp = tempfile::tempdir().unwrap();
        fs::write(tmp.path().join("tabs.json.bad"), "older").unwrap();
        fs::write(tmp.path().join(FILE), "[]").unwrap();
        let (state, msg) = load(tmp.path());
        assert_eq!(state, State::default());

        let names = entries(tmp.path());
        assert_eq!(names.len(), 2);
        assert_eq!(names[0], "tabs.json.bad");
        let stamp = names[1].strip_prefix("tabs.json.bad.").unwrap();
        assert!(stamp.parse::<u64>().unwrap() > 1_700_000_000);
        assert!(msg.unwrap().text.contains(&names[1]));
        assert_eq!(
            fs::read_to_string(tmp.path().join("tabs.json.bad")).unwrap(),
            "older"
        );
    }

    #[test]
    fn stamped_collision_never_overwrites() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join(FILE);
        fs::write(with_suffix(&path, ".bad"), "a").unwrap();
        let first = bad_path(&path);
        fs::write(&first, "b").unwrap();
        let second = bad_path(&path);
        assert_ne!(first, second);
        assert!(!second.exists());
    }

    #[test]
    fn unknown_version_is_moved_aside() {
        let tmp = tempfile::tempdir().unwrap();
        fs::write(
            tmp.path().join(FILE),
            r#"{"version":2,"active":0,"tabs":[]}"#,
        )
        .unwrap();
        let (state, msg) = load(tmp.path());
        assert_eq!(state, State::default());
        assert!(msg.unwrap().text.contains("unknown version 2"));
        assert_eq!(entries(tmp.path()), ["tabs.json.bad"]);
    }

    #[test]
    fn unknown_provider_is_moved_aside() {
        let tmp = tempfile::tempdir().unwrap();
        let text = r#"{"version":1,"active":0,"tabs":[
            {"name":"x","cwd":"/","provider":"gemini","session":null}]}"#;
        fs::write(tmp.path().join(FILE), text).unwrap();
        let (state, msg) = load(tmp.path());
        assert_eq!(state, State::default());
        assert!(msg.is_some());
        assert_eq!(entries(tmp.path()), ["tabs.json.bad"]);
    }

    #[test]
    fn active_is_clamped() {
        let tmp = tempfile::tempdir().unwrap();
        let mut state = sample();
        state.active = 9;
        save(tmp.path(), &state).unwrap();
        assert_eq!(load(tmp.path()).0.active, 1);

        save(
            tmp.path(),
            &State {
                active: 3,
                ..State::default()
            },
        )
        .unwrap();
        assert_eq!(load(tmp.path()).0.active, 0);
    }

    #[test]
    fn lock_is_exclusive() {
        let tmp = tempfile::tempdir().unwrap();
        let first = lock(tmp.path()).unwrap();
        assert!(first.is_some());
        assert!(lock(tmp.path()).unwrap().is_none());
        drop(first);
        let _again = soon(|| lock(tmp.path()).unwrap());
    }

    // A lock let go is free once no process holds a copy of it. A child
    // another test starts holds a copy of every open file from its fork
    // until its program starts, which a busy machine can make take a long
    // while, so the tests wait for the lock to come free rather than expect
    // it at once. One that never does fails the test.
    fn soon<T>(mut get: impl FnMut() -> Option<T>) -> T {
        let until = std::time::Instant::now() + std::time::Duration::from_secs(30);
        loop {
            if let Some(got) = get() {
                return got;
            }
            assert!(
                std::time::Instant::now() < until,
                "the lock never came free"
            );
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    #[test]
    fn looking_at_the_lock_never_keeps_a_starting_kennel_out() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().to_path_buf();
        drop(lock(&dir).unwrap());
        soon(|| (!held(&dir).unwrap()).then_some(()));
        // A probe that holds the lock as kennel starts, and lets go while
        // kennel waits to try again.
        let mut probe = Some(soon(|| lock(&dir).unwrap()));
        let until = std::time::Instant::now() + std::time::Duration::from_secs(30);
        let started = lock_retrying(&dir, || {
            if probe.take().is_none() {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            std::time::Instant::now() < until
        })
        .unwrap();
        assert!(probe.is_none(), "the first try found the lock free");
        assert!(started.is_some());
        assert!(held(&dir).unwrap());
        // Held by another kennel for good, it still says so.
        assert!(lock_at_start(&dir).unwrap().is_none());
    }

    // The system's own folder is platform::state_dir, tested there.
    #[test]
    fn dir_precedence() {
        let os = |s: &str| Some(OsString::from(s));
        let system = || PathBuf::from("/h/.local/state/kennel");
        assert_eq!(resolve_dir(os("/k"), system), PathBuf::from("/k"));
        assert_eq!(resolve_dir(os(""), system), system());
        assert_eq!(resolve_dir(None, system), system());
    }

    #[test]
    fn a_tabs_own_account_loads_leniently_and_is_left_out_while_none() {
        let spec = |extra: serde_json::Value| {
            let mut v = serde_json::json!({ "cwd": "/", "provider": "claude", "session": null });
            if let serde_json::Value::Object(m) = extra {
                v.as_object_mut().unwrap().extend(m);
            }
            serde_json::from_value::<TabSpec>(v).unwrap()
        };
        assert_eq!(spec(serde_json::json!({})).chosen_account, None);
        for bad in [
            serde_json::json!(""),
            serde_json::json!("relative/x"),
            serde_json::json!(3),
            serde_json::json!(null),
        ] {
            let s = spec(serde_json::json!({ "chosen_account": bad }));
            assert_eq!(s.chosen_account, None);
        }
        let s = spec(serde_json::json!({ "chosen_account": "~/.claude-work" }));
        assert_eq!(s.chosen_account, Some(PathBuf::from("~/.claude-work")));
        let whole = format!("{}home/me/.claude-work", crate::platform::ROOT);
        let s = spec(serde_json::json!({ "chosen_account": whole }));
        let text = serde_json::to_string(&s).unwrap();
        let written = serde_json::json!({ "chosen_account": whole }).to_string();
        assert!(text.contains(&written[1..written.len() - 1]), "{text}");
        let back: TabSpec = serde_json::from_str(&text).unwrap();
        assert_eq!(back, s);
        // None writes nothing, so a file without picks reads as before.
        let plain = serde_json::to_string(&spec(serde_json::json!({}))).unwrap();
        assert!(!plain.contains("chosen_account"));
    }

    // tabs.json as each kennel before this one wrote it, oldest first, one
    // field more each time. Each loads with every session it names, and
    // saved again by this kennel, changing nothing, it is the same file.
    const SHAPES: [(&str, &str); 7] = [
        (
            "the first",
            r#"{
  "version": 1,
  "active": 1,
  "tabs": [
    {
      "name": "api",
      "cwd": "/home/me/api",
      "provider": "claude",
      "session": "11111111-1111-4111-8111-111111111111"
    },
    {
      "name": null,
      "cwd": "/home/me/cli",
      "provider": "codex",
      "session": "019a0000-2222-7222-8222-222222222222"
    },
    {
      "name": null,
      "cwd": "/home/me",
      "provider": "shell",
      "session": null
    }
  ]
}
"#,
        ),
        (
            "folders",
            r#"{
  "version": 1,
  "active": 1,
  "tabs": [
    {
      "name": null,
      "cwd": "/home/me/cli",
      "provider": "codex",
      "session": null,
      "above": "f1"
    },
    {
      "name": null,
      "cwd": "/home/me/api",
      "provider": "claude",
      "session": "11111111-1111-4111-8111-111111111111",
      "folder": "f1"
    }
  ],
  "folders": [
    {
      "id": "f1",
      "name": "work",
      "collapsed": true,
      "env": {
        "CLAUDE_CONFIG_DIR": "~/.claude-work"
      }
    }
  ]
}
"#,
        ),
        (
            "folders in folders",
            r#"{
  "version": 1,
  "active": 0,
  "tabs": [
    {
      "name": null,
      "cwd": "/home/me/api",
      "provider": "claude",
      "session": "11111111-1111-4111-8111-111111111111",
      "folder": "f2"
    }
  ],
  "folders": [
    {
      "id": "f1",
      "name": "work",
      "collapsed": false
    },
    {
      "id": "f2",
      "name": "api",
      "collapsed": false,
      "parent": "f1",
      "account": "work"
    }
  ]
}
"#,
        ),
        (
            "agents, notes, pins and screens",
            r#"{
  "version": 1,
  "active": 0,
  "tabs": [
    {
      "name": null,
      "cwd": "/home/me/api",
      "provider": "claude",
      "session": "11111111-1111-4111-8111-111111111111",
      "note": "waiting on ci",
      "pinned": true,
      "screen": "0f1e"
    },
    {
      "name": null,
      "cwd": "/home/me/site",
      "provider": "shell",
      "session": "ses_opencode_1",
      "agent": "opencode"
    }
  ]
}
"#,
        ),
        (
            "brakes, forks and sessions that never ran",
            r#"{
  "version": 1,
  "active": 0,
  "tabs": [
    {
      "name": null,
      "cwd": "/home/me/api",
      "provider": "claude",
      "session": "33333333-3333-4333-8333-333333333333",
      "brake": 20,
      "forked_from": "11111111-1111-4111-8111-111111111111"
    },
    {
      "name": null,
      "cwd": "/home/me/api",
      "provider": "claude",
      "session": "44444444-4444-4444-8444-444444444444",
      "not_run": {
        "task": "fix the login test"
      }
    }
  ]
}
"#,
        ),
        (
            "workspaces and panes",
            r#"{
  "version": 1,
  "active": 1,
  "tabs": [
    {
      "name": null,
      "cwd": "/home/me/api",
      "provider": "claude",
      "session": "11111111-1111-4111-8111-111111111111",
      "pane": 1
    },
    {
      "name": null,
      "cwd": "/home/me/cli",
      "provider": "codex",
      "session": "019a0000-2222-7222-8222-222222222222"
    },
    {
      "name": null,
      "cwd": "/home/me/site",
      "provider": "claude",
      "session": "55555555-5555-4555-8555-555555555555",
      "workspace": "w2",
      "pane": 0
    }
  ],
  "workspaces": [
    {
      "id": "w1",
      "name": "Main",
      "columns": [
        {
          "width": 0.6
        },
        {
          "width": 0.4
        }
      ]
    },
    {
      "id": "w2",
      "name": "Client"
    }
  ]
}
"#,
        ),
        (
            "accounts and snoozes",
            r#"{
  "version": 1,
  "active": 0,
  "tabs": [
    {
      "name": null,
      "cwd": "/home/me/api",
      "provider": "claude",
      "session": "11111111-1111-4111-8111-111111111111",
      "account": "/home/me/.claude-work",
      "chosen_account": "~/.claude-work",
      "snoozed_until": 1800000000
    },
    {
      "name": null,
      "cwd": "/home/me/cli",
      "provider": "codex",
      "session": "019a0000-2222-7222-8222-222222222222",
      "account": "/home/me/.codex",
      "snoozed_until_opened": true
    }
  ]
}
"#,
        ),
    ];

    fn sessions_in(text: &str) -> Vec<String> {
        let value: serde_json::Value = serde_json::from_str(text).unwrap();
        let mut ids: Vec<String> = (value["tabs"].as_array().unwrap().iter())
            .filter_map(|t| t["session"].as_str().map(str::to_string))
            .collect();
        ids.sort();
        ids
    }

    #[test]
    fn every_shape_tabs_json_ever_had_loads_unchanged_and_saves_back_to_the_byte() {
        for (shape, text) in SHAPES {
            let tmp = tempfile::tempdir().unwrap();
            fs::write(tmp.path().join(FILE), text).unwrap();
            let (state, trouble) = load(tmp.path());
            assert_eq!(trouble, None, "{shape}");
            let mut ids: Vec<String> = (state.tabs.iter())
                .filter_map(|t| t.session.clone())
                .collect();
            ids.sort();
            assert_eq!(ids, sessions_in(text), "{shape}");
            save(tmp.path(), &state).unwrap();
            let again = fs::read_to_string(tmp.path().join(FILE)).unwrap();
            assert_eq!(again, text, "{shape}");
            assert_eq!(load(tmp.path()), (state, None), "{shape}");
        }
    }

    // A newer kennel may add fields anywhere. This one loads the file
    // without a warning and keeps every tab and session in it.
    #[test]
    fn a_file_from_a_newer_kennel_with_fields_this_one_has_never_seen_still_loads() {
        let tmp = tempfile::tempdir().unwrap();
        let text = r#"{"version":1,"active":1,"theme_of_the_day":"nord",
            "tabs":[
              {"name":null,"cwd":"/a","provider":"claude",
               "session":"11111111-1111-4111-8111-111111111111","colour":"red",
               "later":{"nested":[1,2,3]}},
              {"name":"b","cwd":"/b","provider":"codex",
               "session":"019a0000-2222-7222-8222-222222222222","pinned_at":12}],
            "folders":[{"id":"f","name":"work","icon":"star"}],
            "workspaces":[{"id":"w","name":"Main","wallpaper":"x"}],
            "groups":[{"id":"g"}]}"#;
        fs::write(tmp.path().join(FILE), text).unwrap();
        let (state, trouble) = load(tmp.path());
        assert_eq!(trouble, None);
        assert_eq!(entries(tmp.path()), [FILE], "nothing was moved aside");
        let ids: Vec<_> = state.tabs.iter().map(|t| t.session.as_deref()).collect();
        assert_eq!(
            ids,
            [
                Some("11111111-1111-4111-8111-111111111111"),
                Some("019a0000-2222-7222-8222-222222222222")
            ]
        );
        assert_eq!(state.active, 1);
        assert_eq!(state.folders[0].name, "work");
    }

    // Kill tests, as undo's are (snapshots/tests.rs): a child process saves
    // tabs.json over and over, a long list and a short one in turn, and is
    // killed at a random moment, many times. What is left always loads
    // whole, as one list or the other and never a mix or nothing, without
    // a warning, and the next save tidies whatever the kill left.
    const SAVER: &str = "KENNEL_STATE_SAVER";

    // `n` claude tabs, each on a session of its own.
    fn tabs_on_sessions(n: usize) -> State {
        let mut state = sample();
        let tab = state.tabs[0].clone();
        state.tabs = (0..n)
            .map(|i| TabSpec {
                name: Some(format!("tab {i}")),
                session: Some(format!("{i:08x}-0000-4000-8000-{n:012x}")),
                ..tab.clone()
            })
            .collect();
        state.active = n - 1;
        state
    }

    #[test]
    fn saver_at_work() {
        let Ok(work) = std::env::var(SAVER) else {
            return;
        };
        let (dir, began) = work.split_once('\n').unwrap();
        let (long, short) = (tabs_on_sessions(50), tabs_on_sessions(3));
        save(Path::new(dir), &long).unwrap();
        fs::write(began, b"").unwrap();
        loop {
            let _ = save(Path::new(dir), &short);
            let _ = save(Path::new(dir), &long);
        }
    }

    #[test]
    fn killed_in_the_middle_of_a_save_never_loses_the_tab_list() {
        let (long, short) = (tabs_on_sessions(50), tabs_on_sessions(3));
        let mut seed: u64 = 0x5eed_7ab5;
        for _ in 0..20 {
            let tmp = tempfile::tempdir().unwrap();
            let dir = tmp.path().join("kennel");
            let began = tmp.path().join("began");
            let mut child = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "state::tests::saver_at_work",
                    "--nocapture",
                    "--test-threads=1",
                ])
                .env(SAVER, format!("{}\n{}", dir.display(), began.display()))
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn()
                .unwrap();
            let until = std::time::Instant::now() + std::time::Duration::from_secs(60);
            while !began.exists() {
                assert!(std::time::Instant::now() < until, "the saver never began");
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            std::thread::sleep(std::time::Duration::from_millis(seed % 60));
            child.kill().unwrap();
            child.wait().unwrap();
            let (state, trouble) = load(&dir);
            assert_eq!(trouble, None);
            assert!(
                state == long || state == short,
                "the list is neither one saved"
            );
            let left: Vec<String> = entries(&dir)
                .into_iter()
                .filter(|name| name != FILE && name != &format!("{FILE}.tmp"))
                .collect();
            assert!(left.is_empty(), "{left:?}");
            save(&dir, &state).unwrap();
            assert_eq!(entries(&dir), [FILE]);
            assert_eq!(load(&dir), (state, None));
        }
    }
}
