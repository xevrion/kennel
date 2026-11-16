//! Putting files back as a snapshot had them: one file, a folder or the
//! whole project. A plan says first exactly what will change; a restore
//! does that and nothing else.
//!
//! Nothing a restore replaces is lost: before it writes anything it takes a
//! "before restore" snapshot that holds every file it is about to replace
//! or remove, ignored or big ones included, and that snapshot is what its
//! undo goes back to. New contents are written next to their file, synced,
//! and renamed over it, so a file is the old one or the new one, never part
//! of each. A note in the store (`restore.json`) says a restore is under
//! way; when kennel stops before it is done, `finish` completes it the next
//! time, and the project ends up fully restored, never half.
//!
//! Names are matched the way the folder's disk matches them: on one that
//! ignores case (macOS and Windows by default), `Readme.md` in a snapshot is
//! the `README.md` there now, and restoring renames it back.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use super::objects::{self, Objects};
use super::walk::{self, Entry, Files, Keep, Kind};
use super::{Error, Label, Options, Snapshot, Store, Why, failed};
use crate::platform;

const JOURNAL: &str = "restore.json";

// What to restore: everything, or these files and folders (by their path
// under the project, `/` between parts).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Pick {
    All,
    Paths(Vec<String>),
}

impl Pick {
    pub fn has(&self, path: &str) -> bool {
        Picked::new(self).has(path)
    }
}

// A pick ready to ask about many paths: a path is in it when it, or a
// folder it is in, was picked. An undo picks every path its restore
// touched, tens of thousands of them, so this looks each one up.
pub(super) struct Picked<'a>(Option<HashSet<&'a str>>);

impl<'a> Picked<'a> {
    fn new(pick: &'a Pick) -> Picked<'a> {
        match pick {
            Pick::All => Picked(None),
            Pick::Paths(paths) => Picked(Some(paths.iter().map(String::as_str).collect())),
        }
    }

    // What a snapshot left out (too big, unreadable): those files were there
    // when it was taken, so they are never new since, nor removed as such.
    pub(super) fn left_out(snapshot: &'a Snapshot) -> Picked<'a> {
        Picked(Some(
            snapshot.skipped.iter().map(|s| s.path.as_str()).collect(),
        ))
    }

    pub(super) fn has(&self, path: &str) -> bool {
        let Some(paths) = &self.0 else {
            return true;
        };
        paths.contains(path)
            || path
                .match_indices('/')
                .any(|(at, _)| paths.contains(&path[..at]))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ChangeKind {
    // There now, but not as the snapshot had it.
    Restore,
    // Gone now.
    Recreate,
    // There now and not in the snapshot; only when asked to.
    Remove,
    // A file or link where the snapshot has a folder: it goes to make room.
    Clear,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub path: String,
    pub kind: ChangeKind,
    // The name it has now, when that differs from the snapshot's only in
    // case, on a disk that ignores case.
    pub now: Option<String>,
}

impl Change {
    // The path as it is on disk now.
    fn here(&self) -> &str {
        self.now.as_deref().unwrap_or(&self.path)
    }
}

#[derive(Clone, Debug)]
pub struct Plan {
    pub snapshot: Snapshot,
    pub pick: Pick,
    pub remove: bool,
    pub changes: Vec<Change>,
    pub unchanged: usize,
    // What it won't touch, and why.
    pub blocked: Vec<(String, String)>,
    // For "Undo this turn", the copy that ended the turn: the restore checks
    // again which paths are still as the turn left them.
    pub turn: Option<String>,
}

impl Plan {
    pub fn count(&self, kind: ChangeKind) -> usize {
        self.changes.iter().filter(|c| c.kind == kind).count()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Restored {
    // The snapshot taken just before, which undoing goes back to, and the
    // paths the restore wrote or removed.
    pub before: String,
    pub touched: Vec<String>,
    pub restored: usize,
    pub recreated: usize,
    pub removed: usize,
}

impl Restored {
    // What undoing it restores: the same paths, from the snapshot before,
    // removing what the restore brought back.
    pub fn undo(&self) -> (String, Pick, bool) {
        (self.before.clone(), Pick::Paths(self.touched.clone()), true)
    }
}

// What a path is on disk now, from the snapshot's point of view.
enum Now {
    Missing,
    // A file or link sits where the snapshot has a folder (its real path).
    InTheWay(String),
    There { real: String, meta: fs::Metadata },
    Blocked(String),
}

// What a restore carries over into its note: the snapshot its undo goes
// back to, when it finishes one cut short, and for "Undo this turn" the
// copy that ended the turn.
struct Resume {
    before: Option<String>,
    turn: Option<String>,
}

// The note a restore leaves while it runs.
#[derive(Serialize, Deserialize)]
pub(super) struct Journal {
    pub snapshot: String,
    pub pick: Pick,
    pub remove: bool,
    pub before: String,
    // Only these were in the plan; see `Store::restore`.
    pub paths: Vec<String>,
    // For "Undo this turn", the copy that ended the turn, so finishing it
    // checks again which paths are still as the turn left them. None in a
    // note from before kennel kept it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn: Option<String>,
}

impl Store {
    pub fn plan(
        &self,
        snapshot: &str,
        pick: &Pick,
        remove: bool,
        options: &Options,
    ) -> Result<Plan, Error> {
        let _lock = self.lock()?;
        self.plan_locked(snapshot, pick, remove, options)
    }

    pub(super) fn plan_locked(
        &self,
        id: &str,
        pick: &Pick,
        remove: bool,
        options: &Options,
    ) -> Result<Plan, Error> {
        // A folder an agent deleted whole comes back with everything in it.
        let gone = !self.folder.is_dir();
        let snapshot = self.get(id)?;
        let wanted = self.files(&snapshot)?;
        let newest = self.list().into_iter().next();
        let cache = newest
            .as_ref()
            .and_then(|s| Some((self.files(s).ok()?, s.at)));
        let mut plan = Plan {
            snapshot,
            pick: pick.clone(),
            remove,
            changes: Vec::new(),
            unchanged: 0,
            blocked: Vec::new(),
            turn: None,
        };
        // What removal would take: only what a snapshot would keep, never
        // what git ignores.
        let there = match remove && !gone {
            true => walk::walk(&self.folder, options, None, &mut Keep::List, &self.root)?.files,
            false => Files::new(),
        };
        let picked = Picked::new(pick);
        let mut listings = Listings::default();
        let mut cleared = BTreeSet::new();
        let mut claimed = HashSet::new();
        for (path, entry) in wanted.iter().filter(|(p, _)| picked.has(p)) {
            match now(&self.folder, path, &mut listings) {
                Now::Missing => plan.changes.push(change(path, ChangeKind::Recreate, None)),
                Now::InTheWay(real) => {
                    cleared.insert(real);
                    plan.changes.push(change(path, ChangeKind::Recreate, None));
                }
                Now::Blocked(why) => plan.blocked.push((path.clone(), why)),
                Now::There { real, meta } => {
                    claimed.insert(real.clone());
                    let full = walk::join(&self.folder, &real);
                    // A folder where the snapshot has a file goes only when
                    // nothing is left in it once the removals are done.
                    if meta.is_dir() {
                        let inside = everything_under(&full, &real);
                        let goes = inside.is_some_and(|inside| {
                            inside
                                .iter()
                                .all(|p| there.contains_key(p) && !wanted.contains_key(p))
                        });
                        if !goes {
                            let why = "a folder with files is there now".to_string();
                            plan.blocked.push((path.clone(), why));
                            continue;
                        }
                    }
                    // Only the file's own name: a folder on the way that
                    // differs in case keeps it, as kennel renames no
                    // folders, so a restore leaves nothing to do again.
                    let renamed = (walk::last(&real) != walk::last(path)).then_some(real.clone());
                    let at = plan.snapshot.at;
                    let cached = cache
                        .as_ref()
                        .and_then(|(c, at)| Some((c.get(&real)?, *at)));
                    if renamed.is_none() && same_now(entry, &meta, &full, at, cached) {
                        plan.unchanged += 1;
                    } else {
                        plan.changes
                            .push(change(path, ChangeKind::Restore, renamed));
                    }
                }
            }
        }
        let blocked = Pick::Paths(plan.blocked.iter().map(|(p, _)| p.clone()).collect());
        let blocked = Picked::new(&blocked);
        let left_out = Picked::left_out(&plan.snapshot);
        for path in there.keys().filter(|p| picked.has(p)) {
            let kept =
                wanted.contains_key(path) || claimed.contains(path) || cleared.contains(path);
            if !kept && !blocked.has(path) && !left_out.has(path) {
                plan.changes.push(change(path, ChangeKind::Remove, None));
            }
        }
        for path in cleared {
            plan.changes.push(change(&path, ChangeKind::Clear, None));
        }
        plan.changes
            .sort_by(|a, b| a.path.cmp(&b.path).then(a.kind.cmp(&b.kind)));
        Ok(plan)
    }

    // Does what `plan` previewed. Files that changed again since then are
    // dealt with as they are now, but only the paths the preview listed are
    // touched, and the snapshot taken first keeps whatever they hold. For
    // "Undo this turn", a path changed again since the preview, by an agent
    // still at work or by you, is left as it is now.
    pub fn restore(&self, plan: &Plan, label: Label, options: &Options) -> Result<Restored, Error> {
        let _lock = self.lock()?;
        let mut paths: Vec<String> = plan.changes.iter().map(|c| c.path.clone()).collect();
        let mut pick = plan.pick.clone();
        if let Some(end) = &plan.turn {
            let again = self.turn_plan_locked(&plan.snapshot.id, end, options)?.plan;
            let still: HashSet<&str> = again.changes.iter().map(|c| c.path.as_str()).collect();
            paths.retain(|p| still.contains(p.as_str()));
            pick = again.pick;
        }
        let resume = Resume {
            before: None,
            turn: plan.turn.clone(),
        };
        self.restore_locked(
            &plan.snapshot.id,
            &pick,
            plan.remove,
            &paths,
            label,
            options,
            resume,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn restore_locked(
        &self,
        id: &str,
        pick: &Pick,
        remove: bool,
        paths: &[String],
        label: Label,
        options: &Options,
        resume: Resume,
    ) -> Result<Restored, Error> {
        let Resume { before, turn } = resume;
        let mut fresh = self.plan_locked(id, pick, remove, options)?;
        let previewed: HashSet<&str> = paths.iter().map(String::as_str).collect();
        fresh
            .changes
            .retain(|c| previewed.contains(c.path.as_str()));
        let touched = touched(&fresh.changes);
        // Whatever the caller says it is, the snapshot taken first is a
        // restore's own: the one an undo goes back to.
        let why = match label.why {
            Why::BeforeUndo => Why::BeforeUndo,
            _ => Why::BeforeRestore,
        };
        let label = Label { why, ..label };
        let mut restored = Restored {
            before: String::new(),
            touched: touched.clone(),
            restored: fresh.count(ChangeKind::Restore),
            recreated: fresh.count(ChangeKind::Recreate),
            removed: fresh.count(ChangeKind::Remove) + fresh.count(ChangeKind::Clear),
        };
        if fresh.changes.is_empty() {
            restored.before = before.unwrap_or_default();
            return Ok(restored);
        }
        // Deleted whole: made again, empty, which the snapshot taken first
        // keeps as it is, for the undo.
        fs::create_dir_all(&self.folder).map_err(failed("make the folder again"))?;
        let kept = self.take_locked(&Mutex::new(label), options, &touched)?;
        let undo_to = before.unwrap_or_else(|| kept.snapshot().id.clone());
        restored.before = undo_to.clone();
        let journal = Journal {
            snapshot: id.to_string(),
            pick: pick.clone(),
            remove,
            before: undo_to,
            paths: paths.to_vec(),
            turn,
        };
        let note = serde_json::to_vec_pretty(&journal).map_err(io::Error::other);
        let note = note.map_err(failed("start the restore"))?;
        super::write_atomic(&self.root.join(JOURNAL), &note, &self.root.join("tmp"))
            .map_err(failed("start the restore"))?;
        let wanted = self.files(&fresh.snapshot)?;
        if let Err(err) = apply(&self.folder, &self.objects, &fresh.changes, &wanted) {
            // Put back what was replaced so far, from the snapshot just
            // taken. If even that fails, the note stays and the restore is
            // finished next time.
            let back = self.plan_locked(
                &journal.before,
                &Pick::Paths(touched.clone()),
                true,
                options,
            );
            let back = back.and_then(|back| {
                let kept = self.files(&back.snapshot)?;
                apply(&self.folder, &self.objects, &back.changes, &kept)
            });
            if back.is_ok() {
                let _ = fs::remove_file(self.root.join(JOURNAL));
            }
            return Err(err);
        }
        fs::remove_file(self.root.join(JOURNAL)).map_err(failed("finish the restore"))?;
        Ok(restored)
    }

    // Whether a restore was cut short, and the snapshot it was restoring.
    pub fn pending(&self) -> Option<String> {
        self.journal().map(|journal| journal.snapshot)
    }

    pub(super) fn journal(&self) -> Option<Journal> {
        let note = fs::read(self.root.join(JOURNAL)).ok()?;
        serde_json::from_slice(&note).ok()
    }

    // Completes a restore that was cut short, if there is one. Its undo
    // still goes back to the files before it began.
    pub fn finish(&self, label: Label, options: &Options) -> Result<Option<Restored>, Error> {
        let _lock = self.lock()?;
        let Ok(note) = fs::read(self.root.join(JOURNAL)) else {
            return Ok(None);
        };
        let Ok(journal) = serde_json::from_slice::<Journal>(&note) else {
            let _ = fs::remove_file(self.root.join(JOURNAL));
            return Ok(None);
        };
        clear_temps(&self.folder, &journal.paths);
        let (mut paths, mut pick) = (journal.paths.clone(), journal.pick.clone());
        // "Undo this turn" is checked again, as at `enter`: a file changed
        // since, between the stop and now, is left as it is. What the cut
        // short undo already put back no longer is as the turn left it, so
        // it drops out here too, with nothing left to do for it.
        if let Some(end) = &journal.turn {
            match self.turn_plan_locked(&journal.snapshot, end, options) {
                Ok(again) => {
                    let still: HashSet<&str> = (again.plan.changes.iter())
                        .map(|c| c.path.as_str())
                        .collect();
                    paths.retain(|p| still.contains(p.as_str()));
                    pick = again.plan.pick;
                }
                Err(Error::Blocked(_)) => paths.clear(),
                Err(Error::NoSnapshot(_)) => {
                    let _ = fs::remove_file(self.root.join(JOURNAL));
                    return Ok(None);
                }
                Err(err) => return Err(err),
            }
        }
        let resume = Resume {
            before: Some(journal.before.clone()),
            turn: journal.turn.clone(),
        };
        let done = self.restore_locked(
            &journal.snapshot,
            &pick,
            journal.remove,
            &paths,
            label,
            options,
            resume,
        );
        // A restore with nothing left to do writes no note of its own.
        if done.as_ref().is_ok_and(|d| d.touched.is_empty()) {
            let _ = fs::remove_file(self.root.join(JOURNAL));
        }
        match done {
            Ok(done) => Ok(Some(done)),
            Err(Error::NoSnapshot(_)) => {
                let _ = fs::remove_file(self.root.join(JOURNAL));
                Ok(None)
            }
            Err(err) => Err(err),
        }
    }
}

fn change(path: &str, kind: ChangeKind, now: Option<String>) -> Change {
    Change {
        path: path.to_string(),
        kind,
        now,
    }
}

// Every path a restore writes or removes, under both names when a rename
// only changes case.
fn touched(changes: &[Change]) -> Vec<String> {
    let mut paths: Vec<String> = changes
        .iter()
        .flat_map(|c| [Some(c.path.clone()), c.now.clone()])
        .flatten()
        .collect();
    paths.sort();
    paths.dedup();
    paths
}

// Folder listings read while planning, by real path ("" for the top).
#[derive(Default)]
struct Listings(HashMap<String, Vec<String>>);

impl Listings {
    // The name the disk gave `name` in `folder`, which it found by that
    // name: itself, or one that differs only in case where the disk
    // ignores case.
    fn real(&mut self, top: &Path, folder: &str, name: &str) -> String {
        let names = self.0.entry(folder.to_string()).or_insert_with(|| {
            fs::read_dir(walk::join(top, folder))
                .map(|d| {
                    d.flatten()
                        .filter_map(|e| e.file_name().into_string().ok())
                        .collect()
                })
                .unwrap_or_default()
        });
        if names.iter().any(|n| n == name) {
            return name.to_string();
        }
        let lower = name.to_lowercase();
        names
            .iter()
            .find(|n| n.to_lowercase() == lower)
            .cloned()
            .unwrap_or_else(|| name.to_string())
    }
}

fn now(top: &Path, path: &str, listings: &mut Listings) -> Now {
    let parts: Vec<&str> = path.split('/').collect();
    let mut real = String::new();
    for (i, part) in parts.iter().enumerate() {
        let asked = walk::join(&walk::join(top, &real), part);
        // By the snapshot's name, the way the disk looks names up: a disk
        // that tells case apart finds no `Readme.md` beside `README.md`.
        let meta = match fs::symlink_metadata(&asked) {
            Ok(meta) => meta,
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Now::Missing,
            Err(err) => return Now::Blocked(format!("kennel can't look at it: {err}")),
        };
        let name = listings.real(top, &real, part);
        let next = if real.is_empty() {
            name
        } else {
            format!("{real}/{name}")
        };
        if i + 1 == parts.len() {
            let kind = meta.file_type();
            if !(kind.is_file() || kind.is_symlink() || kind.is_dir()) {
                return Now::Blocked("something that isn't a file is there now".into());
            }
            return Now::There { real: next, meta };
        }
        if meta.is_dir() {
            real = next;
            continue;
        }
        if meta.is_file() || meta.file_type().is_symlink() {
            return Now::InTheWay(next);
        }
        return Now::Blocked("something that isn't a folder is in its way".into());
    }
    Now::Missing
}

// Whether the file on disk is what the snapshot kept, read only when its
// size and times leave room for doubt. `cache` is the newest snapshot's
// entry for it and when that was taken, whose hash a file unchanged since
// can borrow.
fn same_now(
    wanted: &Entry,
    meta: &fs::Metadata,
    full: &Path,
    at: u64,
    cache: Option<(&Entry, u64)>,
) -> bool {
    let kind = meta.file_type();
    match wanted.kind {
        Kind::Link => {
            kind.is_symlink()
                && fs::read_link(full).is_ok_and(|t| t.as_os_str() == wanted.target.as_str())
        }
        Kind::File => {
            if !kind.is_file()
                || meta.len() != wanted.size
                || platform::file_mode(meta) != wanted.mode
            {
                return false;
            }
            let (mtime, stamp) = (walk::mtime(meta), platform::change_stamp(full, meta));
            let size = meta.len();
            if walk::unchanged(wanted, size, mtime, stamp, at) {
                return true;
            }
            if let Some((cache, newest)) = cache
                && walk::unchanged(cache, size, mtime, stamp, newest)
            {
                return cache.hash == wanted.hash;
            }
            hash_of(full).is_some_and(|h| h == wanted.hash)
        }
    }
}

// Every file and link under a folder, by its path under the project, with
// no rule leaving anything out. None when part of it can't be read.
fn everything_under(full: &Path, rel: &str) -> Option<Vec<String>> {
    let mut found = Vec::new();
    for entry in fs::read_dir(full).ok()? {
        let entry = entry.ok()?;
        let name = entry.file_name().into_string().ok()?;
        let path = format!("{rel}/{name}");
        if entry.file_type().ok()?.is_dir() {
            found.extend(everything_under(&entry.path(), &path)?);
        } else {
            found.push(path);
        }
    }
    Some(found)
}

// A folder whose files are all gone, with the empty folders in it.
fn remove_empty(folder: &Path) -> io::Result<()> {
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            remove_empty(&entry.path())?;
        }
    }
    fs::remove_dir(folder)
}

fn hash_of(path: &Path) -> Option<String> {
    use sha2::{Digest, Sha256};
    let mut file = File::open(path).ok()?;
    let mut hasher = Sha256::new();
    io::copy(&mut file, &mut hasher).ok()?;
    Some(objects::hex(&hasher.finalize()))
}

// The temporary name a file is written under before it is renamed over its
// place: fixed for a path, so a restore that was cut short finds and
// removes what it left.
pub(super) fn temp_path(top: &Path, path: &str) -> PathBuf {
    let full = walk::join(top, path);
    let tag = &objects::hash(path.as_bytes())[..16];
    full.with_file_name(format!(".kennel-restore-{tag}"))
}

fn clear_temps(top: &Path, paths: &[String]) {
    for path in paths {
        let _ = fs::remove_file(temp_path(top, path));
    }
}

// Makes the folders on the way to `path`, refusing to go through a link
// or a file: one could have appeared since the plan, and writing through a
// link would write outside the project.
fn make_parents(top: &Path, path: &str) -> io::Result<()> {
    let parts: Vec<&str> = path.split('/').collect();
    let mut at = top.to_path_buf();
    for part in &parts[..parts.len() - 1] {
        at.push(part);
        match fs::symlink_metadata(&at) {
            Ok(meta) if meta.is_dir() => {}
            Ok(_) => {
                return Err(io::Error::other(format!(
                    "{} is in the way",
                    at.strip_prefix(top).unwrap_or(&at).display()
                )));
            }
            Err(err) if err.kind() == io::ErrorKind::NotFound => fs::create_dir(&at)?,
            Err(err) => return Err(err),
        }
    }
    Ok(())
}

fn remove_one(path: &Path) -> io::Result<()> {
    let _ = platform::let_write(path);
    match fs::remove_file(path) {
        // A link to a folder is a folder to Windows.
        Err(err) if err.kind() != io::ErrorKind::NotFound => fs::remove_dir(path).map_err(|_| err),
        _ => Ok(()),
    }
}

// The changes of a plan, in an order that never needs a folder before it
// is there: what's in the way first, then every new file written beside its
// place and synced, then all of them renamed into place, then removals.
fn apply(top: &Path, objects: &Objects, changes: &[Change], wanted: &Files) -> Result<(), Error> {
    let io = |path: &str| {
        let what = format!("restore {path}");
        move |err: io::Error| failed(&what)(err)
    };
    for change in changes.iter().filter(|c| c.kind == ChangeKind::Clear) {
        remove_one(&walk::join(top, &change.path)).map_err(io(&change.path))?;
    }
    let writes: Vec<&Change> = changes
        .iter()
        .filter(|c| matches!(c.kind, ChangeKind::Restore | ChangeKind::Recreate))
        .collect();
    let mut temps = Vec::new();
    let result = (|| {
        for change in &writes {
            let Some(entry) = wanted.get(&change.path) else {
                continue;
            };
            make_parents(top, &change.path).map_err(io(&change.path))?;
            let temp = temp_path(top, &change.path);
            let _ = remove_one(&temp);
            temps.push(temp.clone());
            match entry.kind {
                Kind::File => {
                    let mut out = File::create(&temp).map_err(io(&change.path))?;
                    objects
                        .copy(&entry.hash, &mut out)
                        .map_err(io(&change.path))?;
                }
                Kind::Link => {
                    platform::make_link(Path::new(&entry.target), &temp)
                        .map_err(io(&change.path))?;
                }
            }
        }
        let files: Vec<PathBuf> = writes
            .iter()
            .filter(|c| wanted.get(&c.path).is_some_and(|e| e.kind == Kind::File))
            .map(|c| temp_path(top, &c.path))
            .collect();
        platform::sync_written(&files).map_err(failed("restore the files"))?;
        Ok(())
    })();
    if let Err(err) = result {
        for temp in &temps {
            let _ = remove_one(temp);
        }
        return Err(err);
    }
    // Removals before the renames, deepest first: a folder that must make
    // way for a file is emptied by them.
    let mut removals: Vec<&Change> = changes
        .iter()
        .filter(|c| c.kind == ChangeKind::Remove)
        .collect();
    removals.sort_by(|a, b| b.path.cmp(&a.path));
    let result = (|| {
        for change in removals {
            let removed = walk::join(top, &change.path);
            remove_one(&removed).map_err(io(&change.path))?;
            // The folders it leaves empty go too, as a rm -rf took them:
            // one a file still goes into holds that file's temporary copy.
            for parent in removed.ancestors().skip(1) {
                if parent == top || fs::remove_dir(parent).is_err() {
                    break;
                }
            }
        }
        for change in &writes {
            let Some(entry) = wanted.get(&change.path) else {
                continue;
            };
            let temp = temp_path(top, &change.path);
            let place = walk::join(top, &change.path);
            if entry.kind == Kind::File {
                platform::set_file_mode(&temp, entry.mode).map_err(io(&change.path))?;
            }
            // A name that only changes case: moved off it first, so the
            // rename below gives it the snapshot's case.
            if change.now.is_some() {
                remove_one(&walk::join(top, change.here())).map_err(io(&change.path))?;
            }
            if let Ok(meta) = fs::symlink_metadata(&place) {
                if meta.is_dir() {
                    remove_empty(&place).map_err(io(&change.path))?;
                } else {
                    let _ = platform::let_write(&place);
                }
            }
            fs::rename(&temp, &place).map_err(io(&change.path))?;
        }
        Ok(())
    })();
    if result.is_err() {
        for temp in &temps {
            let _ = remove_one(temp);
        }
    }
    result
}
