//! Private copies of a project folder, so anything an agent (or a command)
//! did to its files can be undone: `rm -rf`, `git reset --hard`, a file
//! emptied or overwritten. kennel's own store in its state folder, not a git
//! repository, so it works the same in folders without git and on every
//! system.
//!
//! Each project folder has a store of its own in `snapshots/<key>/`:
//! - `objects/`: file contents and folder listings, each kept once under
//!   its SHA-256 (objects.rs, tree.rs), shared by every snapshot that has
//!   them;
//! - `snaps/<id>.json`: one record per snapshot, naming its top listing,
//!   when it was taken and which tab and session was about to work;
//! - `restore.json`: while a restore runs (restore.rs);
//! - `folder`: the folder's path, so the store can be found and cleared.
//!
//! Nothing a snapshot writes is visible before it is whole: objects go to
//! `tmp/` and are renamed into place, the new ones are synced, and only then
//! is the record written (the same way). A kennel stopped halfway leaves
//! objects no record names, which the next prune removes, and temporary
//! files, which the next lock clears. A record whose objects are damaged
//! fails its restore with an error instead of writing a wrong file.

mod objects;
pub mod refs;
mod restore;
mod tree;
mod turns;
mod walk;

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

pub use objects::Hash;
pub use restore::{Change, ChangeKind, Pick, Plan, Restored};
pub use turns::{CHANGED_SINCE, TurnPlan};
pub use walk::{Entry, Files, Kind, Left, Skipped};

use objects::{Objects, Written};
use walk::{Keep, Walked};

use crate::platform;

pub const DIR: &str = "snapshots";
const RECORDS: &str = "snaps";
const VERSION: u32 = 1;

// The settings' defaults.
pub const MAX_FILE: u64 = 50 * 1024 * 1024;
pub const CAP: u64 = 2 * 1024 * 1024 * 1024;
pub const MAX_FILES: usize = 300_000;
// Below this much free room on the disk the copies are on, no new copy is
// kept: the copies must never be what fills a disk an agent writes to.
pub const MIN_FREE: u64 = 1024 * 1024 * 1024;
// Folders full of what a package manager or a build can make again, left
// out even where no .gitignore says so (a folder that isn't a git repo).
// Then keys and the files tools keep tokens in, which a copy in kennel's
// folder would spread to wherever that folder is backed up. SSH keys are
// named one kind at a time, since `id_*` would also leave out a project's
// id_generator.rs; the last line takes their public halves back. `*.key`
// also leaves out a Mac slide deck saved as .key, which the settings row
// says.
pub const EXCLUDE: [&str; 14] = [
    "node_modules/",
    ".venv/",
    "__pycache__/",
    "id_rsa*",
    "id_dsa*",
    "id_ecdsa*",
    "id_ed25519*",
    "*.pem",
    "*.key",
    "*.p12",
    ".npmrc",
    ".netrc",
    ".pypirc",
    "!id_*.pub",
];
// What EXCLUDE was before the keys joined it. A desktop.json that still
// has exactly this list never had it changed, so it reads as EXCLUDE.
pub const EXCLUDE_BEFORE_KEYS: [&str; 3] = ["node_modules/", ".venv/", "__pycache__/"];
// Tells backup tools that follow the convention (https://bford.info/cachedir/)
// to pass the copies over. Its first line is the convention's, exactly.
const CACHEDIR_TAG: &str = "CACHEDIR.TAG";
const CACHEDIR_SIGNATURE: &str = "Signature: 8a477f597d28d172789f06886806bc55\n\
    # This file is a cache directory tag created by kennel for undo's copies.\n\
    # For information about cache directory tags see https://bford.info/cachedir/\n";

const MINUTE: u64 = 60 * 1000;
const HOUR: u64 = 60 * MINUTE;
const DAY: u64 = 24 * HOUR;
const WEEK: u64 = 7 * DAY;
// Every snapshot this young is kept; older ones thin out to one an hour,
// then one a day, then one a week.
const DENSE: u64 = 2 * HOUR;
// How long a store trusts its own count of the bytes it takes.
const RECOUNT: Duration = Duration::from_secs(10 * 60);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Options {
    // Files bigger than this are left out, and the snapshot says so.
    pub max_file: u64,
    // The most a folder's store may take; older snapshots go to stay under.
    pub cap: u64,
    // Lines like a .gitignore's, on top of the folder's own.
    pub exclude: Vec<String>,
    // A folder with more files than this is not kept at all.
    pub max_files: usize,
    // The free room a new copy leaves on the disk at least (MIN_FREE).
    pub min_free: u64,
}

impl Default for Options {
    fn default() -> Options {
        Options {
            max_file: MAX_FILE,
            cap: CAP,
            exclude: EXCLUDE.iter().map(|s| s.to_string()).collect(),
            max_files: MAX_FILES,
            min_free: MIN_FREE,
        }
    }
}

// Why a snapshot was taken.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Why {
    // A tab started or woke.
    Started,
    // Its agent started working.
    Working,
    // Every few minutes while it kept working.
    StillWorking,
    // Right before a restore wrote anything, so it can be undone, and the
    // same for undoing a restore.
    BeforeRestore,
    BeforeUndo,
    // An agent queued a command that can destroy files (kennel::risk), and
    // this was taken before it ran, unless `late` says it ran meanwhile.
    BeforeCommand,
    // An agent's turn ended: what the turn left, for its receipt and for
    // undoing only that turn (turns.rs).
    TurnEnded,
    // From a newer kennel.
    #[default]
    #[serde(other)]
    Other,
}

impl Why {
    // Taken by a restore or its undo: what undoing that goes back to.
    pub fn restores(self) -> bool {
        matches!(self, Why::BeforeRestore | Why::BeforeUndo)
    }

    // The folder as an agent found it: what undoing its damage goes back to.
    pub fn starts_turn(self) -> bool {
        matches!(self, Why::Started | Why::Working)
    }
}

// What was about to work in the folder.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Label {
    pub why: Why,
    // The tab's name and what runs in it ("claude").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tab: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<String>,
    // Taken well after it was asked for, waiting behind another copy: the
    // tab had started, or its agent gone to work, before this was taken.
    #[serde(default, skip_serializing_if = "is_false")]
    pub late: bool,
    // For BeforeCommand: the command, secrets masked and cut short.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
}

fn is_false(b: &bool) -> bool {
    !b
}

impl Label {
    // Kept a day whatever else is near it (see `doomed`): a restore's own,
    // the folder as a tab or a turn found it, as it was just before a
    // command that can destroy files, and as a turn left it, which undoing
    // only that turn needs.
    fn marks(&self) -> bool {
        self.why.restores()
            || (self.why.starts_turn() && !self.late)
            || (self.why == Why::BeforeCommand && !self.late)
            || self.why == Why::TurnEnded
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Snapshot {
    pub version: u32,
    pub id: String,
    // Milliseconds since 1970, as it began reading the folder.
    pub at: u64,
    // And once it had read all of it: nothing done to the folder after this
    // is in the copy. None in a record from before kennel kept it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub done: Option<u64>,
    #[serde(flatten)]
    pub label: Label,
    // The top folder listing, and what the files hold (tree::content).
    pub root: Hash,
    pub content: Hash,
    pub files: u64,
    pub bytes: u64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skipped: Vec<Skipped>,
    // Where the repository's branches and stash pointed (refs.rs). None
    // outside a repository, and in a record from before kennel kept them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refs: Option<refs::Refs>,
}

// One line of a folder's timeline: a snapshot, and what changed since.
#[derive(Clone, Debug)]
pub struct Moment {
    pub snapshot: Snapshot,
    pub since: Diff,
}

pub enum Taken {
    New(Snapshot),
    // Nothing changed since this one, the newest.
    Unchanged(Snapshot),
}

impl Taken {
    pub fn snapshot(&self) -> &Snapshot {
        match self {
            Taken::New(s) | Taken::Unchanged(s) => s,
        }
    }
}

#[derive(Debug)]
pub enum Error {
    // The folder isn't there.
    Gone(PathBuf),
    // The home folder itself or the top of a disk: far too much to copy.
    TooBig,
    TooMany(usize),
    // The disk is full, or has less free room than the copies leave it
    // (MIN_FREE, in bytes).
    Full,
    LowDisk(u64),
    // What kennel was doing, and the error.
    Io(String, io::Error),
    // The snapshot asked for was pruned or never was.
    NoSnapshot(String),
    // A restore found something it won't replace (restore.rs).
    Blocked(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Error::Gone(folder) => write!(f, "{} isn't there", folder.display()),
            Error::TooBig => write!(
                f,
                "kennel doesn't keep copies of your whole home folder or a whole disk"
            ),
            Error::TooMany(n) => write!(f, "the folder has more than {n} files"),
            Error::Full => write!(f, "the disk is full"),
            Error::LowDisk(floor) => write!(
                f,
                "less than {} is free on the disk, so kennel keeps no copy until there is more",
                size(*floor)
            ),
            Error::Io(what, err) => write!(f, "couldn't {what}: {err}"),
            Error::NoSnapshot(_) => write!(f, "that snapshot is gone"),
            Error::Blocked(why) => write!(f, "{why}"),
        }
    }
}

impl std::error::Error for Error {}

// "1 GB", for what the errors say.
fn size(bytes: u64) -> String {
    const GB: u64 = 1024 * 1024 * 1024;
    const MB: u64 = 1024 * 1024;
    match bytes {
        b if b >= GB => format!("{} GB", b / GB),
        b => format!("{} MB", b.div_ceil(MB)),
    }
}

pub(crate) fn is_full(err: &io::Error) -> bool {
    matches!(
        err.kind(),
        io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded
    )
}

// An io error with what kennel was doing, or Full when that is what it is.
fn failed(what: &str) -> impl FnOnce(io::Error) -> Error + '_ {
    move |err| {
        if is_full(&err) {
            Error::Full
        } else {
            Error::Io(what.to_string(), err)
        }
    }
}

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

// Folders under the home folder that hold keys, tokens or passwords, on any
// system. A copy of one would put them in a second place on the disk, and
// into every backup of kennel's state folder.
pub const SECRETS: [&str; 14] = [
    ".ssh",
    ".aws",
    ".gnupg",
    ".config/gcloud",
    ".kube",
    ".azure",
    ".docker",
    ".password-store",
    ".local/share/keyrings",
    ".config/gh",
    "Library/Keychains",
    "AppData/Roaming/Microsoft/Credentials",
    "AppData/Local/Microsoft/Credentials",
    "AppData/Roaming/Microsoft/Protect",
];

// Why kennel keeps no copies of a folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Uncovered {
    // The home folder itself or a folder holding it: a tab started in ~
    // would copy everything you have.
    Home,
    // The top of a disk, `/` or `C:\`.
    Disk,
    // One of SECRETS, a folder inside one, or a folder holding one (~/.config
    // holds gcloud's tokens).
    Secrets,
}

// Whether kennel keeps copies of this folder at all (see Uncovered).
pub fn covers(folder: &Path, home: &Path) -> bool {
    uncovered(folder, home).is_none()
}

pub fn uncovered(folder: &Path, home: &Path) -> Option<Uncovered> {
    let folder = real_path(folder);
    let home = platform::canonical(home);
    if folder.parent().is_none() {
        return Some(Uncovered::Disk);
    }
    if platform::same_path(&folder, &home) || home.starts_with(&folder) {
        return Some(Uncovered::Home);
    }
    let secret = SECRETS.iter().any(|rel| {
        let secret = platform::canonical(&home.join(rel));
        inside(&folder, &secret) || inside(&secret, &folder)
    });
    secret.then_some(Uncovered::Secrets)
}

// Whether `path` is `folder` or inside it, by name without case, so
// `~/.SSH` counts on a disk that ignores case. On one that doesn't it is
// another folder, and leaving it uncopied loses nothing that matters.
fn inside(path: &Path, folder: &Path) -> bool {
    let parts = |p: &Path| -> Vec<String> {
        p.components()
            .map(|c| c.as_os_str().to_string_lossy().to_lowercase())
            .collect()
    };
    let (path, folder) = (parts(path), parts(folder));
    path.len() >= folder.len() && path[..folder.len()] == folder[..]
}

// A folder's canonical path, also once an agent deleted it: the nearest
// folder above it that is still there, made canonical, and the rest of the
// way, so the folder still finds its copies to come back from.
fn real_path(folder: &Path) -> PathBuf {
    let Some(there) = folder.ancestors().find(|a| a.exists()) else {
        return folder.to_path_buf();
    };
    let rest = folder.strip_prefix(there).unwrap_or(Path::new(""));
    match rest.as_os_str().is_empty() {
        true => platform::canonical(there),
        false => platform::canonical(there).join(rest),
    }
}

// The store of one folder, in the state folder.
pub fn store_dir(state: &Path, folder: &Path) -> PathBuf {
    let folder = real_path(folder);
    let key = objects::hash(folder.to_string_lossy().as_bytes());
    state.join(DIR).join(&key[..16])
}

// Every store in the state folder, with the folder it keeps.
pub fn stores(state: &Path) -> Vec<(PathBuf, PathBuf)> {
    let Ok(entries) = fs::read_dir(state.join(DIR)) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter_map(|e| {
            let folder = fs::read_to_string(e.path().join("folder")).ok()?;
            Some((PathBuf::from(folder.trim_end_matches('\n')), e.path()))
        })
        .collect()
}

// How much every store in the state folder takes on disk.
pub fn total_size(state: &Path) -> u64 {
    fn size(path: &Path) -> u64 {
        let Ok(meta) = fs::symlink_metadata(path) else {
            return 0;
        };
        if !meta.is_dir() {
            return platform::disk_size(&meta);
        }
        fs::read_dir(path)
            .map(|entries| entries.flatten().map(|e| size(&e.path())).sum())
            .unwrap_or(0)
    }
    // The tag is kennel's, not a copy, and stays when they are cleared.
    let Ok(entries) = fs::read_dir(state.join(DIR)) else {
        return 0;
    };
    entries
        .flatten()
        .filter(|e| e.file_name() != CACHEDIR_TAG)
        .map(|e| size(&e.path()))
        .sum()
}

// Throws away every copy kennel keeps, of every folder.
pub fn clear_all(state: &Path) -> io::Result<()> {
    let Ok(entries) = fs::read_dir(state.join(DIR)) else {
        return Ok(());
    };
    for entry in entries.flatten() {
        if entry.file_type()?.is_dir() {
            empty_store(&entry.path())?;
        } else if entry.file_name() != CACHEDIR_TAG {
            fs::remove_file(entry.path())?;
        }
    }
    Ok(())
}

// Everything in a store but its lock, which is held meanwhile: a snapshot
// or a restore running now finishes first (a restore needs its own copy to
// finish, roll back or be undone). The lock file stays, so one waiting for
// it goes on to lock the same file another may open.
fn empty_store(root: &Path) -> io::Result<()> {
    let lock = open_lock(root)?;
    lock.lock()?;
    for entry in fs::read_dir(root)?.flatten() {
        if entry.file_name() == "lock" {
            continue;
        }
        if entry.file_type()?.is_dir() {
            fs::remove_dir_all(entry.path())?;
        } else {
            fs::remove_file(entry.path())?;
        }
    }
    Ok(())
}

fn open_lock(root: &Path) -> io::Result<File> {
    OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(root.join("lock"))
}

// Holding it keeps every other snapshot, restore and prune of the folder
// out, in this process or another.
pub struct Locked {
    _file: File,
}

pub struct Store {
    root: PathBuf,
    folder: PathBuf,
    objects: Objects,
    // Bytes on disk, and when they were last counted.
    usage: Mutex<Option<(u64, Instant)>>,
}

impl Store {
    pub fn open(state: &Path, folder: &Path) -> Result<Store, Error> {
        let folder = real_path(folder);
        let root = store_dir(state, &folder);
        make_store(&root, &folder).map_err(failed("make kennel's snapshot folder"))?;
        let root = platform::canonical(&root);
        Ok(Store {
            objects: Objects::new(&root),
            root,
            folder,
            usage: Mutex::new(None),
        })
    }

    pub fn folder(&self) -> &Path {
        &self.folder
    }

    pub fn lock(&self) -> Result<Locked, Error> {
        fs::create_dir_all(&self.root).map_err(failed("make kennel's snapshot folder"))?;
        let file = open_lock(&self.root).map_err(failed("open kennel's snapshot lock"))?;
        file.lock().map_err(failed("lock kennel's snapshots"))?;
        // Cleared from the settings since it was opened, perhaps while this
        // waited for the lock: made again.
        if !self.root.join(RECORDS).is_dir() {
            make_store(&self.root, &self.folder)
                .map_err(failed("make kennel's snapshot folder"))?;
            *self.usage.lock().unwrap_or_else(PoisonError::into_inner) = None;
        }
        self.objects
            .clear_temp()
            .map_err(failed("clear kennel's temporary files"))?;
        Ok(Locked { _file: file })
    }

    // Every snapshot, newest first. A record that can't be read is passed
    // over: it names nothing that could be restored.
    pub fn list(&self) -> Vec<Snapshot> {
        let Ok(entries) = fs::read_dir(self.root.join(RECORDS)) else {
            return Vec::new();
        };
        let mut found: Vec<Snapshot> = entries
            .flatten()
            .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
            .filter_map(|e| serde_json::from_slice(&fs::read(e.path()).ok()?).ok())
            .filter(|s: &Snapshot| s.version <= VERSION)
            .collect();
        found.sort_by(|a, b| b.at.cmp(&a.at).then_with(|| b.id.cmp(&a.id)));
        found
    }

    pub fn get(&self, id: &str) -> Result<Snapshot, Error> {
        self.list()
            .into_iter()
            .find(|s| s.id == id)
            .ok_or_else(|| Error::NoSnapshot(id.to_string()))
    }

    pub fn files(&self, snapshot: &Snapshot) -> Result<Files, Error> {
        tree::read(&self.objects, &snapshot.root).map_err(failed("read kennel's snapshot"))
    }

    // The contents a snapshot kept of one file, checked against its hash.
    pub fn contents(&self, entry: &Entry) -> Result<Vec<u8>, Error> {
        self.objects
            .get(&entry.hash)
            .map_err(failed("read kennel's copy"))
    }

    // A copy of the folder for its timeline. A restore's own copy is taken
    // by restore, whatever room the disk has left: a restore never runs
    // without one.
    pub fn take(&self, label: Label, options: &Options) -> Result<Taken, Error> {
        self.take_before(&Mutex::new(label), options)
    }

    // A copy for an agent that waits for it to start (the desktop's undo.rs).
    // The label is read only once the copy has read the whole folder, so it
    // says what happened while it read: the agent let go early, which may
    // have changed files the copy had not reached yet (`late`), or the tab
    // it was for put to sleep, leaving it to another tab.
    pub fn take_before(&self, label: &Mutex<Label>, options: &Options) -> Result<Taken, Error> {
        let _lock = self.lock()?;
        if platform::free_space(&self.root).is_some_and(|free| free < options.min_free) {
            return Err(Error::LowDisk(options.min_free));
        }
        let taken = self.take_locked(label, options, &[])?;
        // The snapshot is kept either way; a prune that fails (a damaged
        // listing it can't read) only means nothing old went this time.
        if matches!(taken, Taken::New(_)) {
            let _ = self.prune_locked(options, now_ms());
        }
        Ok(taken)
    }

    // A snapshot of the folder as it is, plus `extra` paths whatever the
    // rules would say about them.
    fn take_locked(
        &self,
        label: &Mutex<Label>,
        options: &Options,
        extra: &[String],
    ) -> Result<Taken, Error> {
        let mut written = Written::default();
        let taken = self.take_into(label, options, extra, &mut written);
        // What a snapshot that failed (a full disk) wrote is named by no
        // record, so it goes at once: on a full disk it is the room the
        // next try needs.
        if taken.is_err() {
            for path in &written.paths {
                let _ = fs::remove_file(path);
            }
        }
        taken
    }

    fn take_into(
        &self,
        label: &Mutex<Label>,
        options: &Options,
        extra: &[String],
        written: &mut Written,
    ) -> Result<Taken, Error> {
        if !self.folder.is_dir() {
            return Err(Error::Gone(self.folder.clone()));
        }
        let at = now_ms();
        let newest = self.list().into_iter().next();
        let before = newest
            .as_ref()
            .and_then(|s| Some((self.files(s).ok()?, s.at)));
        let mut keep = Keep::Store(&self.objects, written);
        let before = before.as_ref().map(|(files, at)| (files, *at));
        // The branches and stash as the copy begins, like the files: a
        // `git branch -D` run while it reads the folder is after it.
        let refs = refs::read(&self.folder);
        let mut walked = walk::walk(&self.folder, options, before, &mut keep, &self.root)?;
        for path in extra {
            if !walked.files.contains_key(path) {
                walk::force(&self.folder, path, before, &mut keep, &mut walked)?;
            }
        }
        // Read whole by now, so nothing the agent does from here on is in
        // it, and what the label says from here on is too late to matter.
        let label = label.lock().unwrap_or_else(PoisonError::into_inner).clone();
        let done = now_ms();
        let content = tree::content(&walked.files);
        // The same files as the newest are no new snapshot, unless this one
        // marks something the newest doesn't (a restore's own, an agent's
        // turn after copies taken while one worked), or the branches or the
        // stash moved (a `git branch -D` changes no file): then a record of
        // its own names the same listing, so pruning keeps it as long as
        // such a mark is kept.
        let root = match newest.filter(|s| s.content == content) {
            Some(newest) if !marks_more(&label, &newest.label) && newest.refs == refs => {
                return Ok(Taken::Unchanged(newest));
            }
            Some(newest) => newest.root,
            None => tree::write(&walked.files, &self.objects, written)
                .map_err(failed("keep a copy of the folder"))?,
        };
        platform::sync_written(&written.paths).map_err(failed("keep a copy of the folder"))?;
        let random = uuid::Uuid::new_v4().simple().to_string();
        let snapshot = Snapshot {
            version: VERSION,
            id: format!("{at:015}-{}", &random[..6]),
            at,
            done: Some(done),
            label,
            root,
            content,
            files: walked.files.len() as u64,
            bytes: walked.files.values().map(|e| e.size).sum(),
            skipped: walked.skipped,
            refs,
        };
        let record = serde_json::to_vec_pretty(&snapshot).map_err(io::Error::other);
        let record = record.map_err(failed("write the snapshot's record"))?;
        let path = self
            .root
            .join(RECORDS)
            .join(format!("{}.json", snapshot.id));
        write_atomic(&path, &record, &self.root.join("tmp"))
            .map_err(failed("write the snapshot's record"))?;
        if let Some((usage, _)) = self
            .usage
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_mut()
        {
            *usage += written.bytes + record.len() as u64;
        }
        Ok(Taken::New(snapshot))
    }

    // The folder as it is now, compared without keeping anything: for
    // saying what changed since each snapshot.
    pub fn current(&self, options: &Options) -> Result<Walked, Error> {
        let _lock = self.lock()?;
        self.current_locked(options)
    }

    fn current_locked(&self, options: &Options) -> Result<Walked, Error> {
        if !self.folder.is_dir() {
            return Err(Error::Gone(self.folder.clone()));
        }
        let newest = self.list().into_iter().next();
        let before = newest
            .as_ref()
            .and_then(|s| Some((self.files(s).ok()?, s.at)));
        let before = before.as_ref().map(|(files, at)| (files, *at));
        walk::walk(&self.folder, options, before, &mut Keep::Look, &self.root)
    }

    // Every snapshot, newest first, with what changed in the folder since
    // it was taken, and the folder as it is now. Only the listings that
    // differ from the folder's are read, each once.
    pub fn timeline(&self, options: &Options) -> Result<(Vec<Moment>, Files), Error> {
        let _lock = self.lock()?;
        // A folder an agent deleted whole is everything deleted.
        let now = match self.folder.is_dir() {
            true => self.current_locked(options)?.files,
            false => Files::new(),
        };
        let level = tree::now(&now);
        let mut seen = tree::Seen::default();
        let mut looked = HashMap::new();
        let mut moments = Vec::new();
        for snapshot in self.list() {
            let (mut since, gone) = tree::diff_now(
                &self.objects,
                &snapshot.root,
                &level,
                &self.folder,
                &mut seen,
            )
            .map_err(failed("read kennel's snapshot"))?;
            self.still_there(&mut since, &gone, &now, &mut looked);
            let left_out = restore::Picked::left_out(&snapshot);
            since.added.retain(|path| !left_out.has(path));
            moments.push(Moment { snapshot, since });
        }
        Ok((moments, now))
    }

    // What `diff` calls deleted that is still on disk, only left out by the
    // walk: a file git ignores now or that is too big now, or where the
    // disk ignores case, one under another case. It changed if it holds
    // something else now, or its own name changed case, and it is no change
    // when only a folder on the way did, which a restore leaves as it is.
    // `looked` keeps what each path was found to be, and for a copy of what
    // size, for the next snapshot: an rm -rf leaves every snapshot with the
    // same tens of thousands deleted.
    fn still_there(
        &self,
        diff: &mut Diff,
        old: &Files,
        now: &Files,
        looked: &mut HashMap<String, (u64, There)>,
    ) {
        let mut twins = HashSet::new();
        let mut changed = Vec::new();
        diff.deleted.retain(|path| {
            // Not in `old`: under a folder gone from the disk whole.
            let Some(entry) = old.get(path) else {
                return true;
            };
            if looked.get(path).is_none_or(|(size, _)| *size != entry.size) {
                let there = self.there(path, entry.size, now);
                looked.insert(path.clone(), (entry.size, there));
            }
            let Some((_, there)) = looked.get(path) else {
                return true;
            };
            let same = match there {
                There::Gone => return true,
                There::Twin(real) => {
                    twins.insert(real.clone());
                    entry.same(&now[real.as_str()]) && walk::last(path) == walk::last(real)
                }
                There::Left(now) => now.as_ref().is_some_and(|now| entry.same(now)),
            };
            if !same {
                changed.push(path.clone());
            }
            false
        });
        diff.added.retain(|path| !twins.contains(path));
        diff.changed.extend(changed);
        diff.changed.sort();
    }

    fn there(&self, path: &str, size: u64, now: &Files) -> There {
        if fs::symlink_metadata(walk::join(&self.folder, path)).is_err() {
            return There::Gone;
        }
        let real = walk::on_disk(&self.folder, path).unwrap_or_else(|| path.to_string());
        if real != path && now.contains_key(&real) {
            return There::Twin(real);
        }
        There::Left(walk::look_at(&self.folder, &real, size))
    }

    // Bytes the store takes on disk: counted once, then kept up to date by
    // what this store writes, and counted again now and then for what
    // another one (a restore's) wrote.
    pub fn usage(&self) -> u64 {
        let mut usage = self.usage.lock().unwrap_or_else(PoisonError::into_inner);
        match *usage {
            Some((bytes, counted)) if counted.elapsed() < RECOUNT => bytes,
            _ => {
                let bytes = self.count(None);
                *usage = Some((bytes, Instant::now()));
                bytes
            }
        }
    }

    // The objects' sizes, when they are known already, and the records'.
    fn count(&self, objects: Option<u64>) -> u64 {
        let objects = objects.unwrap_or_else(|| {
            self.objects
                .all()
                .map_or(0, |all| all.iter().map(|o| o.1).sum())
        });
        let records: u64 = fs::read_dir(self.root.join(RECORDS))
            .map(|e| {
                e.flatten()
                    .filter_map(|e| e.metadata().ok())
                    .map(|m| platform::disk_size(&m))
                    .sum()
            })
            .unwrap_or(0);
        objects + records
    }

    pub fn prune(&self, options: &Options) -> Result<usize, Error> {
        let _lock = self.lock()?;
        self.prune_locked(options, now_ms())
            .map_err(failed("prune old snapshots"))
    }

    // Thins old snapshots out (see `doomed`), then drops the oldest until
    // the store is under its cap, always keeping the newest, and what a
    // restore that was cut short needs until it is finished: the snapshot
    // it restores and the one its undo goes back to, and for "Undo this
    // turn" the copy that ended the turn, which finishing it checks against.
    // Returns how many went.
    fn prune_locked(&self, options: &Options, now: u64) -> io::Result<usize> {
        let needed = self.journal().map_or_else(Vec::new, |j| {
            [j.snapshot, j.before].into_iter().chain(j.turn).collect()
        });
        let mut list = self.list();
        let mut doomed = doomed(&list, now);
        doomed.retain(|id| !needed.contains(id));
        let mut dropped = 0;
        for id in &doomed {
            self.drop_record(id)?;
            dropped += 1;
        }
        list.retain(|s| !doomed.contains(&s.id));
        if dropped > 0 {
            self.sweep(&list)?;
        }
        while self.usage() > options.cap {
            let Some(oldest) = list.iter().rposition(|s| !needed.contains(&s.id)) else {
                break;
            };
            if oldest == 0 {
                break;
            }
            let oldest = list.remove(oldest);
            self.drop_record(&oldest.id)?;
            dropped += 1;
            self.sweep(&list)?;
        }
        Ok(dropped)
    }

    fn drop_record(&self, id: &str) -> io::Result<()> {
        match fs::remove_file(self.root.join(RECORDS).join(format!("{id}.json"))) {
            Err(err) if err.kind() != io::ErrorKind::NotFound => Err(err),
            _ => Ok(()),
        }
    }

    // Removes every object no snapshot in `kept` needs, and counts what is
    // left. A snapshot whose objects can't be read keeps everything, so a
    // damaged listing never costs the files under it.
    fn sweep(&self, kept: &[Snapshot]) -> io::Result<()> {
        let mut marked = HashSet::new();
        for snapshot in kept {
            tree::mark(&self.objects, &snapshot.root, &mut marked)?;
        }
        let mut left = 0;
        for (hash, size) in self.objects.all()? {
            if marked.contains(&hash) {
                left += size;
            } else {
                self.objects.remove(&hash)?;
            }
        }
        let bytes = self.count(Some(left));
        *self.usage.lock().unwrap_or_else(PoisonError::into_inner) = Some((bytes, Instant::now()));
        Ok(())
    }

    // Throws away every copy kept of this folder.
    pub fn clear(self) -> io::Result<()> {
        empty_store(&self.root)
    }
}

// Whether a snapshot taken for `new` needs a record of its own when the
// newest, taken for `newest`, has the same files: a restore's undo needs a
// restore point, and an agent's turn the folder as it found it, which a
// copy taken while an agent worked would not keep a day. A turn's first
// and last copies are each session's own (turns.rs finds a turn by them),
// so another session's mark, or the other end of a turn, doesn't stand in
// for one. A late first copy keeps its record too: without it, turns.rs
// would go back to an older start of that session and count what was done
// in between as the turn's, where the late one is refused.
fn marks_more(new: &Label, newest: &Label) -> bool {
    let turn_end = |l: &Label| l.why == Why::TurnEnded;
    let ends = (new.why.starts_turn() || (turn_end(new) && !new.late))
        && (turn_end(new) != turn_end(newest) || !same_owner(new, newest));
    (new.why.restores() && !newest.why.restores()) || (new.marks() && !newest.marks()) || ends
}

// Taken for the same session, or with none named, the same tab.
fn same_owner(a: &Label, b: &Label) -> bool {
    match (&a.session, &b.session) {
        (Some(x), Some(y)) => x == y,
        _ => a.tab == b.tab,
    }
}

// Which snapshots to let go of, `list` newest first: the newest always
// stays, and so does every one younger than two hours, and for a day every
// "before a restore" and every one taken as a tab started or its agent went
// to work, so the folder as an overnight run found it is still there in the
// morning. Older ones keep the newest of each hour up to a day old, of each
// day up to a week, and of each week after that.
pub fn doomed(list: &[Snapshot], now: u64) -> Vec<String> {
    let mut kept = HashSet::new();
    let mut doomed = Vec::new();
    for (i, snapshot) in list.iter().enumerate() {
        let age = now.saturating_sub(snapshot.at);
        if i == 0 || age < DENSE || (snapshot.label.marks() && age < DAY) {
            continue;
        }
        let width = if age < DAY {
            HOUR
        } else if age < WEEK {
            DAY
        } else {
            WEEK
        };
        if !kept.insert((width, snapshot.at / width)) {
            doomed.push(snapshot.id.clone());
        }
    }
    doomed
}

// A path a snapshot had that the walk of the folder doesn't list now.
enum There {
    Gone,
    // Under another case, which the walk lists, on a disk that ignores it.
    Twin(String),
    // Left out by the walk, as it is on disk: None when it is bigger than
    // the snapshot's copy or can't be read.
    Left(Option<Entry>),
}

// What changed between two sets of files: in both but different, only in
// the newer one, only in the older one.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Diff {
    pub changed: Vec<String>,
    pub added: Vec<String>,
    pub deleted: Vec<String>,
    // Deleted besides those in `deleted`: the timeline names only the first
    // of the files under a folder that is gone whole (tree::LISTED).
    pub more_deleted: usize,
}

impl Diff {
    pub fn is_empty(&self) -> bool {
        self.changed.is_empty()
            && self.added.is_empty()
            && self.deleted.is_empty()
            && self.more_deleted == 0
    }
}

pub fn diff(old: &Files, new: &Files) -> Diff {
    let mut diff = Diff::default();
    for (path, entry) in old {
        match new.get(path) {
            Some(now) if now.same(entry) => {}
            Some(_) => diff.changed.push(path.clone()),
            None => diff.deleted.push(path.clone()),
        }
    }
    diff.added = new
        .keys()
        .filter(|path| !old.contains_key(*path))
        .cloned()
        .collect();
    diff
}

// A store's folders, and the file naming the project folder it keeps.
fn make_store(root: &Path, folder: &Path) -> io::Result<()> {
    fs::create_dir_all(root.join(RECORDS))?;
    // The copies can hold files git doesn't track, a .env among them, so
    // only you may open the folder that has them all: made so, and stores an
    // older kennel left readable are closed too.
    if let Some(all) = root.parent() {
        platform::set_file_mode(all, 0o700)?;
        // Kept out of backups too, where the system has a mark for it: a
        // backup would carry those files on to another disk. Best effort,
        // since the copies work as well without it.
        let _ = platform::leave_out_of_backups(all);
        // The tag says the same to backup tools on every system, and is
        // best effort for the same reason.
        let tag = all.join(CACHEDIR_TAG);
        if !tag.is_file() {
            let _ = write_atomic(&tag, CACHEDIR_SIGNATURE.as_bytes(), &root.join("tmp"));
        }
    }
    platform::set_file_mode(root, 0o700)?;
    let named = root.join("folder");
    if !named.is_file() {
        let text = format!("{}\n", folder.display());
        write_atomic(&named, text.as_bytes(), &root.join("tmp"))?;
    }
    Ok(())
}

// Written whole or not at all: a temporary file, synced, renamed over the
// old one, and the folder synced for the rename.
fn write_atomic(path: &Path, bytes: &[u8], tmp: &Path) -> io::Result<()> {
    fs::create_dir_all(tmp)?;
    let temp = tmp.join(objects::temp_name());
    let result = (|| {
        let mut file = File::create(&temp)?;
        file.write_all(bytes)?;
        drop(file);
        platform::sync_written(std::slice::from_ref(&temp))?;
        fs::rename(&temp, path)?;
        if let Some(parent) = path.parent() {
            sync_folder(parent);
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

// Best effort: Windows has no way to sync a folder.
fn sync_folder(folder: &Path) {
    if let Ok(file) = File::open(folder) {
        let _ = file.sync_all();
    }
}

#[cfg(test)]
mod tests;
