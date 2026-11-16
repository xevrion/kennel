//! Reading a project folder the way a snapshot sees it: every file and
//! link under it that git would not ignore, without following a link out of
//! it, leaving out `.git` folders, files over the size limit, anything that
//! isn't a file or a link (a socket, a pipe), and the store itself. A file
//! whose size, modified time and change stamp match the snapshot before is
//! taken to be unchanged and not read again.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::UNIX_EPOCH;

use ignore::WalkBuilder;
use ignore::gitignore::{Gitignore, GitignoreBuilder};
use serde::{Deserialize, Serialize};

use super::objects::{Hash, Objects, Written};
use super::{Error, Options};
use crate::platform;

// A file touched this close to the snapshot before it may have changed
// again within the same tick of its clock without its modified time
// showing it, so it is read again.
const RACY_NS: i64 = 2_000_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    File,
    Link,
}

// One file or link, by its path under the folder with `/` between parts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub kind: Kind,
    pub size: u64,
    pub mode: u32,
    // Nanoseconds since 1970, and the platform's change stamp: only for
    // telling an unchanged file without reading it.
    pub mtime: i64,
    pub stamp: i64,
    // A file's contents; empty for a link.
    pub hash: Hash,
    // Where a link points, as written; empty for a file.
    pub target: String,
}

impl Entry {
    // The same file to whoever opens it: kind, contents, permissions and
    // where a link points. Times don't count.
    pub fn same(&self, other: &Entry) -> bool {
        self.kind == other.kind
            && self.hash == other.hash
            && self.target == other.target
            && (self.kind == Kind::Link || self.mode == other.mode)
    }
}

pub type Files = BTreeMap<String, Entry>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Left {
    // Over the size limit.
    Large,
    // kennel may not read it.
    Unreadable,
    // A name kennel can't keep: not valid UTF-8.
    Name,
}

// A file a snapshot left out, and why, so the timeline can say so.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Skipped {
    pub path: String,
    #[serde(default)]
    pub size: u64,
    pub why: Left,
}

pub struct Walked {
    pub files: Files,
    pub skipped: Vec<Skipped>,
}

// Where the contents read go: into the store, or only hashed, to compare
// with a snapshot without keeping anything.
pub enum Keep<'a> {
    Store(&'a Objects, &'a mut Written),
    Look,
    // Only which files there are: nothing is read, hashes stay empty.
    List,
}

// The snapshot before, to skip reading files it already has: its files and
// when it was taken, in milliseconds since 1970.
pub type Before<'a> = Option<(&'a Files, u64)>;

pub fn walk(
    folder: &Path,
    options: &Options,
    before: Before,
    keep: &mut Keep,
    store: &Path,
) -> Result<Walked, Error> {
    let excluded = Arc::new(excludes(folder, &options.exclude));
    let mut walked = Walked {
        files: Files::new(),
        skipped: Vec::new(),
    };
    // A repository inside the folder (a vendored one, a worktree) keeps its
    // files by its own rules, not those of the folder around it, as git
    // does: each is walked from its own top.
    let mut roots = vec![(folder.to_path_buf(), repo_rules(folder))];
    while let Some((root, above)) = roots.pop() {
        let nested = Arc::new(Mutex::new(Vec::new()));
        let found = nested.clone();
        let excluded = excluded.clone();
        let store = store.to_path_buf();
        let mut walker = WalkBuilder::new(&root);
        // The ignore crate's own reading of parent folders would also take
        // the rules of a repository around the folder's own (a home folder
        // kept in git with "*" in its .gitignore, say), which git doesn't:
        // those come from repo_rules instead, up to the folder's own
        // repository.
        walker
            .hidden(false)
            .follow_links(false)
            .git_ignore(true)
            .git_exclude(true)
            .git_global(true)
            .ignore(true)
            .parents(false)
            .require_git(false)
            .filter_entry(move |entry| {
                if entry.depth() == 0 {
                    return true;
                }
                let is_dir = entry.file_type().is_some_and(|t| t.is_dir());
                if is_dir && entry.file_name() == ".git" {
                    return false;
                }
                if entry.path().starts_with(&store) {
                    return false;
                }
                let ignored = |rules: &Gitignore| {
                    rules
                        .matched_path_or_any_parents(entry.path(), is_dir)
                        .is_ignore()
                };
                if ignored(&excluded) || above.iter().any(ignored) {
                    return false;
                }
                if is_dir && entry.path().join(".git").exists() {
                    found
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .push(entry.path().to_path_buf());
                    return false;
                }
                true
            });
        walk_root(folder, walker, options, before, keep, &mut walked)?;
        let nested = std::mem::take(&mut *nested.lock().unwrap_or_else(PoisonError::into_inner));
        roots.extend(nested.into_iter().map(|root| (root, Vec::new())));
    }
    Ok(walked)
}

fn walk_root(
    folder: &Path,
    walker: WalkBuilder,
    options: &Options,
    before: Before,
    keep: &mut Keep,
    walked: &mut Walked,
) -> Result<(), Error> {
    for entry in walker.build() {
        let entry = match entry {
            Ok(entry) => entry,
            Err(err) if gone(&err) => continue,
            Err(err) => {
                if let Some(path) = error_path(&err).and_then(|p| relative(folder, &p)) {
                    walked.skipped.push(Skipped {
                        path,
                        size: 0,
                        why: Left::Unreadable,
                    });
                }
                continue;
            }
        };
        let Some(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() || !(kind.is_file() || kind.is_symlink()) {
            continue;
        }
        if walked.files.len() >= options.max_files {
            return Err(Error::TooMany(options.max_files));
        }
        let Some(path) = relative(folder, entry.path()) else {
            walked.skipped.push(Skipped {
                path: entry.path().to_string_lossy().into_owned(),
                size: 0,
                why: Left::Name,
            });
            continue;
        };
        read_one(folder, path, options.max_file, before, keep, walked)?;
    }
    Ok(())
}

// One path, read even when the walk would leave it out (ignored, or over
// the size limit): a restore keeps what it is about to replace, whatever it
// is. A folder or something gone is not added.
pub fn force(
    folder: &Path,
    path: &str,
    before: Before,
    keep: &mut Keep,
    walked: &mut Walked,
) -> Result<(), Error> {
    walked.skipped.retain(|s| s.path != path);
    // On a disk that ignores case, `Readme.md` finds the `README.md` there:
    // it is kept once, under the name the disk gives it.
    let there = fs::symlink_metadata(join(folder, path)).is_ok();
    let real = match there {
        true => on_disk(folder, path).unwrap_or_else(|| path.to_string()),
        false => path.to_string(),
    };
    if real != path {
        if walked.files.contains_key(&real) {
            return Ok(());
        }
        walked.skipped.retain(|s| s.path != real);
    }
    read_one(folder, real, u64::MAX, before, keep, walked)
}

// A path the walk left out (git ignores it now, or it is too big now) as it
// is on disk, read up to `limit` bytes: None when it isn't there, is bigger,
// or can't be read. For telling whether it still holds what a snapshot kept.
pub fn look_at(folder: &Path, path: &str, limit: u64) -> Option<Entry> {
    let mut walked = Walked {
        files: Files::new(),
        skipped: Vec::new(),
    };
    read_one(
        folder,
        path.to_string(),
        limit,
        None,
        &mut Keep::Look,
        &mut walked,
    )
    .ok()?;
    walked.files.remove(path)
}

// A path that is there, as the folders' listings name it: itself, or where
// the disk ignores case, the names it found it by. None when a listing
// can't be read.
pub fn on_disk(folder: &Path, path: &str) -> Option<String> {
    let mut at = folder.to_path_buf();
    let mut real = Vec::new();
    for part in path.split('/') {
        let names: Vec<String> = fs::read_dir(&at)
            .ok()?
            .flatten()
            .filter_map(|e| e.file_name().into_string().ok())
            .collect();
        let name = match names.iter().any(|n| n == part) {
            true => part.to_string(),
            false => {
                let lower = part.to_lowercase();
                names.into_iter().find(|n| n.to_lowercase() == lower)?
            }
        };
        at.push(&name);
        real.push(name);
    }
    Some(real.join("/"))
}

fn read_one(
    folder: &Path,
    path: String,
    limit: u64,
    before: Before,
    keep: &mut Keep,
    walked: &mut Walked,
) -> Result<(), Error> {
    let full = join(folder, &path);
    let meta = match fs::symlink_metadata(&full) {
        Ok(meta) => meta,
        // Gone between being listed and read, or a path a restore asked
        // for under what is a file now: nothing there to keep.
        Err(err)
            if matches!(
                err.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
            ) =>
        {
            return Ok(());
        }
        Err(_) => {
            walked.skipped.push(Skipped {
                path,
                size: 0,
                why: Left::Unreadable,
            });
            return Ok(());
        }
    };
    let (mtime, stamp) = (mtime(&meta), platform::change_stamp(&full, &meta));
    if meta.file_type().is_symlink() {
        let target = match fs::read_link(&full).map(|t| t.into_os_string().into_string()) {
            Ok(Ok(target)) => target,
            Ok(Err(_)) => {
                walked.skipped.push(Skipped {
                    path,
                    size: 0,
                    why: Left::Name,
                });
                return Ok(());
            }
            Err(_) => {
                walked.skipped.push(Skipped {
                    path,
                    size: 0,
                    why: Left::Unreadable,
                });
                return Ok(());
            }
        };
        let entry = Entry {
            kind: Kind::Link,
            size: 0,
            mode: 0,
            mtime,
            stamp,
            hash: Hash::new(),
            target,
        };
        walked.files.insert(path, entry);
        return Ok(());
    }
    if !meta.is_file() {
        return Ok(());
    }
    let size = meta.len();
    if size > limit {
        walked.skipped.push(Skipped {
            path,
            size,
            why: Left::Large,
        });
        return Ok(());
    }
    let mode = platform::file_mode(&meta);
    let known = before.and_then(|(files, at)| {
        let old = files.get(&path)?;
        unchanged(old, size, mtime, stamp, at).then(|| old.hash.clone())
    });
    let read = match known {
        Some(hash) => Ok(Some((hash, size))),
        None => match keep {
            Keep::Store(objects, written) => {
                let stored = objects.put_file(&full, limit, written);
                #[cfg(test)]
                super::tests::stored(&full);
                stored
            }
            Keep::Look => look(&full, limit),
            Keep::List => Ok(Some((Hash::new(), size))),
        },
    };
    let (hash, size) = match read {
        Ok(Some(read)) => read,
        Ok(None) => {
            walked.skipped.push(Skipped {
                path,
                size,
                why: Left::Large,
            });
            return Ok(());
        }
        Err(err) if super::is_full(&err) => return Err(Error::Full),
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(_) => {
            walked.skipped.push(Skipped {
                path,
                size,
                why: Left::Unreadable,
            });
            return Ok(());
        }
    };
    // Written to while it was read: what was read is kept, and the next
    // snapshot reads it again.
    let after = fs::symlink_metadata(&full).ok();
    let still = after.is_some_and(|m| m.len() == size && self::mtime(&m) == mtime);
    let entry = Entry {
        kind: Kind::File,
        size,
        mode,
        mtime: if still { mtime } else { 0 },
        stamp,
        hash,
        target: String::new(),
    };
    walked.files.insert(path, entry);
    Ok(())
}

// Whether a file of this size, modified time and change stamp is still the
// one `old` describes, a snapshot taken at `at` (milliseconds since 1970)
// having read it, so it needn't be read again: all three match, and it was
// last changed well before that snapshot. A change stamp of 0 is none (what
// std reads on Windows has none), and a modified time of 0 was a file read
// while it was being written: either way only reading it tells.
pub fn unchanged(old: &Entry, size: u64, mtime: i64, stamp: i64, at: u64) -> bool {
    let settled = mtime < (at as i64).saturating_mul(1_000_000) - RACY_NS;
    old.kind == Kind::File
        && old.size == size
        && old.mtime == mtime
        && old.stamp == stamp
        && mtime != 0
        && stamp != 0
        && settled
}

fn look(path: &Path, limit: u64) -> io::Result<Option<(Hash, u64)>> {
    use sha2::{Digest, Sha256};
    use std::io::Read;
    let mut file = fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0; super::objects::READ];
    let mut total = 0u64;
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        total += n as u64;
        if total > limit {
            return Ok(None);
        }
        hasher.update(&buf[..n]);
    }
    Ok(Some((super::objects::hex(&hasher.finalize()), total)))
}

pub fn mtime(meta: &fs::Metadata) -> i64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_nanos().min(i64::MAX as u128) as i64)
}

// The settings' exclude list, read like lines of a .gitignore at the top
// of the folder. A line that isn't a pattern is passed over.
pub fn excludes(folder: &Path, lines: &[String]) -> Gitignore {
    let mut builder = GitignoreBuilder::new(folder);
    for line in lines {
        let _ = builder.add_line(None, line.trim());
    }
    builder.build().unwrap_or_else(|_| Gitignore::empty())
}

// For a folder inside a git repository but not at its top: the .gitignore
// files of the folders above it up to the top, and the repository's own
// .git/info/exclude, each read from where it is. Nothing for the top of a
// repository (the walk reads its rules) or a folder in none.
fn repo_rules(folder: &Path) -> Vec<Gitignore> {
    if folder.join(".git").exists() {
        return Vec::new();
    }
    let Some(top) = folder.ancestors().skip(1).find(|d| d.join(".git").exists()) else {
        return Vec::new();
    };
    let mut rules = Vec::new();
    for dir in folder.ancestors().skip(1) {
        let file = dir.join(".gitignore");
        if file.is_file() {
            let mut builder = GitignoreBuilder::new(dir);
            if builder.add(&file).is_none()
                && let Ok(built) = builder.build()
            {
                rules.push(built);
            }
        }
        if dir == top {
            break;
        }
    }
    let exclude = top.join(".git/info/exclude");
    if exclude.is_file() {
        let mut builder = GitignoreBuilder::new(top);
        if builder.add(&exclude).is_none()
            && let Ok(built) = builder.build()
        {
            rules.push(built);
        }
    }
    rules
}

// `a/b/c.txt` for a path under the folder, or None for a name that isn't
// UTF-8 or a path outside it.
pub fn relative(folder: &Path, path: &Path) -> Option<String> {
    let rest = path.strip_prefix(folder).ok()?;
    let mut parts = Vec::new();
    for part in rest.components() {
        match part {
            Component::Normal(name) => parts.push(name.to_str()?),
            _ => return None,
        }
    }
    (!parts.is_empty()).then(|| parts.join("/"))
}

// The file's own name in `a/b/c.txt`.
pub fn last(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

// The folder itself for "".
pub fn join(folder: &Path, path: &str) -> PathBuf {
    let mut full = folder.to_path_buf();
    full.extend(path.split('/').filter(|part| !part.is_empty()));
    full
}

// A file or folder removed after its folder was listed and before the walk
// looked at it, as an agent at work does: nothing to keep, and nothing
// kennel couldn't read.
pub fn gone(err: &ignore::Error) -> bool {
    err.io_error().is_some_and(|err| {
        matches!(
            err.kind(),
            io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
        )
    })
}

fn error_path(err: &ignore::Error) -> Option<PathBuf> {
    match err {
        ignore::Error::WithPath { path, .. } => Some(path.clone()),
        ignore::Error::WithDepth { err, .. } | ignore::Error::WithLineNumber { err, .. } => {
            error_path(err)
        }
        _ => None,
    }
}
