//! A snapshot's files as a tree of folder listings, each an object of its
//! own, like git's trees: a folder nothing changed in has the same listing,
//! so a snapshot of a big project that changed three files writes only the
//! listings on the way to those three.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::io;
use std::path::Path;
use std::rc::Rc;

use serde::{Deserialize, Serialize};

use super::Diff;
use super::objects::{self, Hash, Objects, Written};
use super::walk::{Entry, Files, Kind};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum NodeKind {
    File,
    Link,
    Dir,
}

// One line of a folder's listing: its name, what it is, and for a file its
// size, permissions, times and contents; for a folder, its own listing.
#[derive(Clone, Serialize, Deserialize)]
pub struct Node {
    name: String,
    #[serde(rename = "type")]
    kind: NodeKind,
    #[serde(default, skip_serializing_if = "is_zero")]
    size: u64,
    #[serde(default, skip_serializing_if = "is_zero")]
    mode: u32,
    #[serde(default, skip_serializing_if = "is_zero")]
    mtime: i64,
    #[serde(default, skip_serializing_if = "is_zero")]
    stamp: i64,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    hash: Hash,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    target: String,
}

fn is_zero<T: Default + PartialEq>(n: &T) -> bool {
    *n == T::default()
}

#[derive(Default)]
struct Folder<'a> {
    files: Vec<(&'a str, &'a Entry)>,
    folders: BTreeMap<&'a str, Folder<'a>>,
}

fn folders(files: &Files) -> Folder<'_> {
    let mut top = Folder::default();
    for (path, entry) in files {
        let mut folder = &mut top;
        let mut parts: Vec<&str> = path.split('/').collect();
        let name = parts.pop().unwrap_or_default();
        for part in parts {
            folder = folder.folders.entry(part).or_default();
        }
        folder.files.push((name, entry));
    }
    top
}

// Writes the listings of every folder and returns the top one's hash.
pub fn write(files: &Files, objects: &Objects, written: &mut Written) -> io::Result<Hash> {
    write_folder(&folders(files), objects, written)
}

fn write_folder(folder: &Folder, objects: &Objects, written: &mut Written) -> io::Result<Hash> {
    let bytes = listing(folder, |_, sub| write_folder(sub, objects, written))?;
    objects.put(&bytes, written)
}

// A folder's listing as it is kept, with `sub` giving each folder in it its
// listing's hash.
fn listing<'a>(
    folder: &Folder<'a>,
    mut sub: impl FnMut(&'a str, &Folder<'a>) -> io::Result<Hash>,
) -> io::Result<Vec<u8>> {
    let mut nodes = Vec::with_capacity(folder.files.len() + folder.folders.len());
    for (name, entry) in &folder.files {
        nodes.push(Node {
            name: name.to_string(),
            kind: match entry.kind {
                Kind::File => NodeKind::File,
                Kind::Link => NodeKind::Link,
            },
            size: entry.size,
            mode: entry.mode,
            mtime: entry.mtime,
            stamp: entry.stamp,
            hash: entry.hash.clone(),
            target: entry.target.clone(),
        });
    }
    for (&name, folder) in &folder.folders {
        nodes.push(Node {
            name: name.to_string(),
            kind: NodeKind::Dir,
            size: 0,
            mode: 0,
            mtime: 0,
            stamp: 0,
            hash: sub(name, folder)?,
            target: String::new(),
        });
    }
    nodes.sort_by(|a, b| a.name.cmp(&b.name));
    serde_json::to_vec(&nodes).map_err(io::Error::other)
}

// The folder as it is now, with the hash each of its folders' listings
// would be kept under, so comparing it with a snapshot passes over every
// folder the two share without reading it.
pub struct Now<'a> {
    hash: Hash,
    files: HashMap<&'a str, &'a Entry>,
    folders: HashMap<&'a str, Now<'a>>,
}

pub fn now(files: &Files) -> Now<'_> {
    now_folder(&folders(files))
}

fn now_folder<'a>(folder: &Folder<'a>) -> Now<'a> {
    let mut folders = HashMap::new();
    let bytes = listing(folder, |name, sub| {
        let sub = now_folder(sub);
        let hash = sub.hash.clone();
        folders.insert(name, sub);
        Ok(hash)
    });
    Now {
        // Only serializing can fail, which a listing of plain fields doesn't;
        // a hash no listing has then makes every folder be compared.
        hash: bytes.map(|b| objects::hash(&b)).unwrap_or_default(),
        files: folder.files.iter().copied().collect(),
        folders,
    }
}

// A folder's files deleted whole, the same for every snapshot that has its
// listing: how many, and the first LISTED of them, by their path under it.
struct Gone {
    count: usize,
    first: Vec<String>,
}

// What a timeline's comparisons have read so far, shared by all of them:
// listings, the folders gone whole, and which folders are still on disk.
#[derive(Default)]
pub struct Seen {
    listings: HashMap<Hash, Rc<Vec<Node>>>,
    gone: HashMap<Hash, Rc<Gone>>,
    on_disk: HashMap<String, bool>,
}

// Of the files under a folder that is gone from the disk, the most a
// timeline lists by name for each snapshot; it counts the rest. An rm -rf
// of a big project leaves every snapshot with the same tens of thousands.
pub const LISTED: usize = 1000;

// What changed between a snapshot and the folder now (`top`), as `diff` of
// the two would say, reading only the snapshot's listings that differ from
// the folder's; and the snapshot's entries for what it calls deleted, but
// for what is under a folder gone from the disk whole, which is counted in
// `more_deleted` past the first LISTED.
pub fn diff_now(
    objects: &Objects,
    root: &str,
    now: &Now,
    top: &Path,
    seen: &mut Seen,
) -> io::Result<(Diff, Files)> {
    let mut found = Found::default();
    compare(objects, root, "", Some(now), top, seen, &mut found)?;
    let mut diff = found.diff;
    let listed = found.bulk.len().min(LISTED);
    diff.more_deleted = found.bulk_count - listed;
    found.bulk.truncate(listed);
    diff.deleted.extend(found.bulk);
    diff.changed.sort();
    diff.added.sort();
    diff.deleted.sort();
    Ok((diff, found.gone))
}

#[derive(Default)]
struct Found {
    diff: Diff,
    gone: Files,
    // Under folders gone whole: the first of them by name, and how many.
    bulk: Vec<String>,
    bulk_count: usize,
}

fn compare(
    objects: &Objects,
    hash: &str,
    prefix: &str,
    now: Option<&Now>,
    top: &Path,
    seen: &mut Seen,
    found: &mut Found,
) -> io::Result<()> {
    if now.is_some_and(|now| now.hash == hash) {
        return Ok(());
    }
    let listing = cached(objects, hash, &mut seen.listings)?;
    let mut files = HashSet::new();
    let mut dirs = HashSet::new();
    for node in listing.iter() {
        check(&node.name)?;
        let path = under(prefix, &node.name);
        if node.kind == NodeKind::Dir {
            dirs.insert(node.name.as_str());
            let there = now.and_then(|now| now.folders.get(node.name.as_str()));
            // Not in the walk and not on the disk: nothing under it can be
            // there in another case or left out by the walk.
            if there.is_none() && !seen.is_on_disk(top, &path) {
                let gone = gone_under(objects, &node.hash, seen)?;
                found.bulk_count += gone.count;
                let room = LISTED.saturating_sub(found.bulk.len());
                let named = gone.first.iter().take(room);
                found.bulk.extend(named.map(|rel| under(&path, rel)));
                continue;
            }
            compare(objects, &node.hash, &path, there, top, seen, found)?;
            continue;
        }
        files.insert(node.name.as_str());
        let entry = entry(node.clone());
        match now.and_then(|now| now.files.get(node.name.as_str())) {
            Some(there) if there.same(&entry) => {}
            Some(_) => found.diff.changed.push(path),
            None => {
                found.diff.deleted.push(path.clone());
                found.gone.insert(path, entry);
            }
        }
    }
    let Some(now) = now else {
        return Ok(());
    };
    let diff = &mut found.diff;
    for name in now.files.keys().filter(|name| !files.contains(*name)) {
        diff.added.push(under(prefix, name));
    }
    for (name, folder) in now.folders.iter().filter(|(name, _)| !dirs.contains(*name)) {
        added_under(folder, &under(prefix, name), &mut diff.added);
    }
    Ok(())
}

impl Seen {
    fn is_on_disk(&mut self, top: &Path, path: &str) -> bool {
        *self
            .on_disk
            .entry(path.to_string())
            .or_insert_with(|| fs::symlink_metadata(super::walk::join(top, path)).is_ok())
    }
}

// The files under a folder's listing, counted, and the first LISTED named.
fn gone_under(objects: &Objects, hash: &str, seen: &mut Seen) -> io::Result<Rc<Gone>> {
    if let Some(gone) = seen.gone.get(hash) {
        return Ok(gone.clone());
    }
    let listing = cached(objects, hash, &mut seen.listings)?;
    let mut gone = Gone {
        count: 0,
        first: Vec::new(),
    };
    for node in listing.iter() {
        check(&node.name)?;
        if node.kind == NodeKind::Dir {
            let sub = gone_under(objects, &node.hash, seen)?;
            gone.count += sub.count;
            let room = LISTED.saturating_sub(gone.first.len());
            let named = sub.first.iter().take(room);
            gone.first.extend(named.map(|rel| under(&node.name, rel)));
        } else {
            gone.count += 1;
            if gone.first.len() < LISTED {
                gone.first.push(node.name.clone());
            }
        }
    }
    let gone = Rc::new(gone);
    seen.gone.insert(hash.to_string(), gone.clone());
    Ok(gone)
}

fn added_under(folder: &Now, prefix: &str, added: &mut Vec<String>) {
    added.extend(folder.files.keys().map(|name| under(prefix, name)));
    for (name, sub) in &folder.folders {
        added_under(sub, &under(prefix, name), added);
    }
}

fn under(prefix: &str, name: &str) -> String {
    match prefix.is_empty() {
        true => name.to_string(),
        false => format!("{prefix}/{name}"),
    }
}

fn read_listing(objects: &Objects, hash: &str) -> io::Result<Vec<Node>> {
    let bytes = objects.get(hash)?;
    serde_json::from_slice(&bytes).map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))
}

// Every file of a snapshot, by its path.
pub fn read(objects: &Objects, root: &str) -> io::Result<Files> {
    read_with(objects, root, &mut HashMap::new())
}

// The same, reading each listing once for any number of snapshots: those
// a snapshot shares with one read before come from `listings`.
pub fn read_with(
    objects: &Objects,
    root: &str,
    listings: &mut HashMap<Hash, Rc<Vec<Node>>>,
) -> io::Result<Files> {
    let mut files = Files::new();
    read_into(objects, root, "", &mut files, listings)?;
    Ok(files)
}

fn read_into(
    objects: &Objects,
    hash: &str,
    prefix: &str,
    files: &mut Files,
    listings: &mut HashMap<Hash, Rc<Vec<Node>>>,
) -> io::Result<()> {
    let listing = cached(objects, hash, listings)?;
    for node in listing.iter() {
        check(&node.name)?;
        let path = under(prefix, &node.name);
        if node.kind == NodeKind::Dir {
            read_into(objects, &node.hash, &path, files, listings)?;
            continue;
        }
        files.insert(path, entry(node.clone()));
    }
    Ok(())
}

fn cached(
    objects: &Objects,
    hash: &str,
    listings: &mut HashMap<Hash, Rc<Vec<Node>>>,
) -> io::Result<Rc<Vec<Node>>> {
    if let Some(listing) = listings.get(hash) {
        return Ok(listing.clone());
    }
    let listing = Rc::new(read_listing(objects, hash)?);
    listings.insert(hash.to_string(), listing.clone());
    Ok(listing)
}

// A name a damaged listing could hold that would lead out of the folder.
fn check(name: &str) -> io::Result<()> {
    if name.is_empty() || name.contains('/') || name == ".." {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "a bad name"));
    }
    Ok(())
}

// A file's or a link's line of a listing as an entry.
fn entry(node: Node) -> Entry {
    Entry {
        kind: match node.kind {
            NodeKind::Link => Kind::Link,
            _ => Kind::File,
        },
        size: node.size,
        mode: node.mode,
        mtime: node.mtime,
        stamp: node.stamp,
        hash: node.hash,
        target: node.target,
    }
}

// Every object a snapshot needs, added to `marked`. A listing already
// marked was reached from another snapshot, and so was all under it.
pub fn mark(objects: &Objects, root: &str, marked: &mut HashSet<Hash>) -> io::Result<()> {
    if !marked.insert(root.to_string()) {
        return Ok(());
    }
    for node in read_listing(objects, root)? {
        match node.kind {
            NodeKind::Dir => mark(objects, &node.hash, marked)?,
            NodeKind::File => {
                marked.insert(node.hash);
            }
            NodeKind::Link => {}
        }
    }
    Ok(())
}

// What a snapshot holds, apart from times: equal for two snapshots of the
// same files, so a snapshot that would change nothing isn't kept.
pub fn content(files: &Files) -> Hash {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    for (path, entry) in files {
        let (kind, what) = match entry.kind {
            Kind::File => ("f", &entry.hash),
            Kind::Link => ("l", &entry.target),
        };
        let mode = if entry.kind == Kind::File {
            entry.mode
        } else {
            0
        };
        hasher.update(format!("{path}\0{kind}\0{mode:o}\0{what}\n").as_bytes());
    }
    objects::hex(&hasher.finalize())
}
