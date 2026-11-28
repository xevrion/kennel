//! Which agent wrote each line of a file. The edits Claude Code and Codex
//! sessions made (Claude's Edit, MultiEdit and Write calls and the changes it
//! saw a shell command make, Codex's patches) are read from their
//! transcripts, kept in memory, and matched against the file as it is now.
//! Nothing is written anywhere, and nothing leaves the machine.
//!
//! A session counts when it was started in the project, in a folder inside
//! it, in one of its worktrees, or in a folder that holds it (an agent
//! started in ~ can edit ~/Coding/api), and only its edits to files inside
//! the project are kept. The agents a Claude session starts write their own
//! transcripts; their edits are the session's, since resuming the session
//! is how you ask about them.
//!
//! Where a line came from is worked out by replaying the edits in the order
//! they were made, from a copy of the file (the one Claude records before
//! an edit, or one an agent read whole, or the newest copy replayed before
//! a worktree's first edit), and comparing the result with the file on
//! disk. Edits with no copy to land on are matched by the lines they put
//! in. A first read goes through every transcript once; after that only the
//! lines holding copies of the file asked about are read again, and a
//! transcript that grew is read from where the last read stopped.

use std::collections::{HashMap, HashSet, VecDeque};
use std::fmt;
use std::fs::{self, File};
use std::hash::{BuildHasherDefault, DefaultHasher, Hash, Hasher};
use std::io::{self, BufRead, BufReader, Read as _, Seek, SeekFrom};
use std::marker::PhantomData;
use std::panic::{self, AssertUnwindSafe};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, SystemTime};

use memchr::memmem::{self, Finder};
use serde::Deserialize;
use serde::de::{self, DeserializeOwned, Deserializer, IgnoredAny, MapAccess, SeqAccess, Visitor};
use serde_json::Value;
use similar::{Algorithm, DiffOp, DiffTag};

use crate::facts::SHELLS;
use crate::formats::{self, Tally, Unread};
use crate::git::Checkout;
use crate::launch::Roots;
use crate::provider::Provider;
use crate::search::Texts;
use crate::sessions::{self, Session, typed};
use crate::text::{parse_iso_ms, unpasted};

// What is kept of a prompt: enough to recognise it.
const PROMPT_CHARS: usize = 400;
// A diff of two copies of a file gives up after this and settles for a
// rougher answer, so one huge rewrite can't stall a lookup.
const DIFF_TIME: Duration = Duration::from_millis(250);

// When a diff starting now has to give up. A test can make that at once,
// as on a long file with many changes (tests::OUT_OF_TIME).
fn diff_deadline() -> std::time::Instant {
    let start = std::time::Instant::now();
    #[cfg(test)]
    if tests::OUT_OF_TIME.with(std::cell::Cell::get) {
        return start;
    }
    start + DIFF_TIME
}
// Files read at once.
const THREADS: usize = 8;

const EDIT_TOOLS: [&str; 4] = ["Edit", "MultiEdit", "Write", "NotebookEdit"];

// How sure kennel is that a line came from the edit it names.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Confidence {
    // Replayed from the transcript: this edit put the line there, and the
    // line is unchanged since (whitespace aside).
    Exact,
    // The edit's text matches, but its place had to be guessed, or the line
    // was reformatted since.
    Likely,
    // Several sessions wrote the same text, or nothing kennel can see did,
    // or the session that did is one whose transcripts kennel can't fully
    // read (formats.rs).
    Unknown,
}

impl Confidence {
    pub fn label(self) -> &'static str {
        match self {
            Confidence::Exact => "exact",
            Confidence::Likely => "likely",
            Confidence::Unknown => "unknown",
        }
    }
}

// A session that edited files in the project, with what you typed in it.
#[derive(Clone, Debug)]
pub struct Seen {
    pub session: Session,
    // Its own transcript and its agents'.
    pub transcripts: usize,
    // Oldest first, with when, in unix milliseconds.
    prompts: Vec<(i64, String)>,
    // Set when its transcripts are in a format kennel wasn't checked on
    // and too many of their edit records were in shapes it doesn't know:
    // then every line it wrote is unknown.
    pub unread: Option<Unread>,
    // When turns began on messages kennel can't read (Read::untold).
    untold: Vec<i64>,
}

impl Seen {
    // What you typed in it, oldest first, with when, in unix milliseconds;
    // an edit's `prompt` counts in this.
    pub fn prompts(&self) -> &[(i64, String)] {
        &self.prompts
    }

    // Whether what asked for work at `asked` (unix milliseconds) is a
    // message kennel can't read: a turn began on one (Read::untold) after
    // the last prompt you typed before then.
    pub fn untold_at(&self, asked: i64) -> bool {
        let since = self
            .last_prompt(asked)
            .map_or(i64::MIN, |p| self.prompts[p].0);
        self.untold.iter().any(|&at| since <= at && at <= asked)
    }

    // The last prompt you typed before `asked`, unless what asked for the
    // work since is unknown (untold_at): then no prompt is named.
    fn prompt_at(&self, asked: i64) -> Option<usize> {
        self.last_prompt(asked).filter(|_| !self.untold_at(asked))
    }

    fn last_prompt(&self, asked: i64) -> Option<usize> {
        self.prompts
            .partition_point(|(at, _)| *at <= asked)
            .checked_sub(1)
    }
}

// One change to a file: lines taken out and lines put in their place.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Hunk {
    // Where the removed lines started in the file just before the edit,
    // counted from 0. None when the transcript does not say (a Codex patch,
    // an older Claude).
    pub at: Option<usize>,
    // The unchanged lines just above, from a patch with no line numbers, to
    // find its place by.
    pub above: Vec<String>,
    pub removed: Vec<String>,
    pub inserted: Vec<String>,
    // From a Codex patch, whose chunks apply_patch finds top down (see
    // `apply_chunks`): what is looked for in turn below the chunk before,
    // before this one's lines are. The text after each of its `@@`s, and
    // the lines of a chunk between that changes nothing.
    pub seek: Option<Vec<Vec<String>>>,
    // Also from a Codex patch, on the first run of a chunk: every other line
    // of the chunk below it, as the file reads before it. And whether the
    // chunk ends the file (`*** End of File`). A later run of the chunk is
    // `after` lines below where the run before it ended instead.
    pub below: Vec<String>,
    pub at_end: bool,
    pub after: Option<usize>,
    // From a unified patch: "\ No newline at end of file" came right after
    // the last removed line, so the file before ended with it bare.
    pub removed_bare: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    // Some lines changed.
    Patch,
    // The whole file written: the one hunk holds all of it.
    Whole,
    Deleted,
}

#[derive(Clone, Debug)]
pub struct Edit {
    pub session: usize,
    // When it reached the file, in unix milliseconds: when the tool's result
    // was logged, which is right after.
    pub at: i64,
    // The file as the transcript names it, made absolute.
    pub file: PathBuf,
    // The checkout it is in, and the path inside it. The same file in two
    // worktrees has the same `rel`.
    pub top: PathBuf,
    pub rel: PathBuf,
    pub change: Change,
    pub hunks: Vec<Hunk>,
    // The last thing you typed before it, in the session's prompts.
    pub prompt: Option<usize>,
    // The tool call it came from, so a session read twice (resumed into a
    // new id, say) counts it once.
    pub call: String,
    // From a substring edit with no patch of its own: its first and last
    // lines may be parts of lines.
    pub fragment: bool,
    // The text it swapped, as the agent sent it, for replaying a fragment
    // exactly on a known copy of the file.
    swaps: Vec<Swap>,
    // The transcript line Claude logged its outcome on, which holds the
    // whole file before it.
    spot: Option<Spot>,
    // Made by a shell command, which Claude saw change the file: a script,
    // a formatter, or git bringing in others' work (`carried`), whose lines
    // are not its own.
    shell: bool,
    carried: bool,
    // It made the file: a Write, an added file or a command's that found
    // none there, so it took nothing out.
    created: bool,
    // You changed it before Claude applied it: the text Claude sent, for
    // telling its lines from yours (`proposed`). Its lines are never more
    // than likely.
    amended: Option<Sent>,
    // A file a Codex patch moved: on the old path's deletion, the new
    // path, whose history goes on from this one.
    moved_to: Option<PathBuf>,
    transcript: usize,
    // The time its prompt is looked up by.
    asked: i64,
    before: Option<Before>,
    // The same call in the older sessions this one was resumed or forked
    // from, which are not given it: each one's session and prompt.
    older: Vec<(usize, Option<usize>)>,
}

impl Edit {
    // Brought in by git through one of the session's commands: others' work,
    // not the session's own.
    pub fn carried(&self) -> bool {
        self.carried
    }

    // It made the file, so nothing was there before it.
    pub fn created(&self) -> bool {
        self.created
    }

    // Its prompt in `session` when that is an older session holding the
    // same call, one it was resumed or forked from: Some(prompt) there.
    pub fn older_copy(&self, session: usize) -> Option<Option<usize>> {
        self.older
            .iter()
            .find(|(s, _)| *s == session)
            .map(|(_, p)| *p)
    }
}

#[derive(Clone, Debug)]
struct Swap {
    old: String,
    new: String,
    all: bool,
}

// The file just before an edit, as Claude recorded it: its hash always, and
// its lines when they could not be worked out from the same transcript's
// previous edit. Only kept for the file being looked up.
#[derive(Clone, Debug)]
struct Before {
    hash: u64,
    lines: Option<Arc<Vec<Line>>>,
}

#[derive(Clone, Debug)]
struct Line {
    text: Arc<str>,
    key: u64,
    by: Option<usize>,
    // Who wrote it was carried over by a diff that ran out of time (`same`),
    // so it is a guess.
    rough: bool,
}

// Where one line of the file came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Origin {
    // An index into the edits; None for a line no session kennel can see
    // wrote: a person's, or another agent's.
    pub edit: Option<usize>,
    pub confidence: Confidence,
    // Placed by a diff that ran out of time: with no edit, kennel couldn't
    // tell who wrote it, which is not saying no session did.
    pub rough: bool,
}

impl Origin {
    const NONE: Origin = Origin {
        edit: None,
        confidence: Confidence::Unknown,
        rough: false,
    };
}

// Lines in a row from the same session and prompt, counted from 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    pub start: usize,
    pub end: usize,
    // The newest edit among them.
    pub edit: Option<usize>,
    pub confidence: Confidence,
    // See Origin.
    pub rough: bool,
}

// What a session did to one file, for telling two sessions on one file
// apart and for taking one session's changes back.
#[derive(Clone, Debug, PartialEq)]
pub struct Touch {
    pub rel: PathBuf,
    // Where it last edited it.
    pub file: PathBuf,
    pub edits: usize,
    pub first: i64,
    pub last: i64,
    // Its changes in order, with a change it made to its own lines folded
    // into the first one, and one it took back left out.
    pub hunks: Vec<Hunk>,
}

// The project's folders, and how to tell whether a file is in it.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Scope {
    main: PathBuf,
    // The clone and its worktrees that are still there.
    tops: Vec<PathBuf>,
    // How those folders appear inside a line of JSON, to skip the rest.
    needles: Vec<Vec<u8>>,
}

impl Scope {
    fn new(dir: &Path) -> Scope {
        let (main, mut tops) = match Checkout::find(dir) {
            Some(checkout) => {
                let main = checkout.main();
                let mut tops = vec![main.clone()];
                tops.extend(checkout.worktrees());
                if !tops.contains(&checkout.top) {
                    tops.push(checkout.top.clone());
                }
                (main, tops)
            }
            None => (dir.to_path_buf(), vec![dir.to_path_buf()]),
        };
        tops.sort();
        tops.dedup();
        let mut needles: Vec<Vec<u8>> = Vec::new();
        for top in &tops {
            let text = json_text(top);
            // `main` also finds `main.worktrees/x` and anything inside it.
            if !needles.iter().any(|n| text.starts_with(n.as_slice())) {
                needles.push(text);
            }
        }
        Scope {
            main,
            tops,
            needles,
        }
    }

    // The folders whose sessions may have edited the project.
    fn folders(&self) -> Vec<PathBuf> {
        let mut folders = self.tops.clone();
        folders.extend(self.beside());
        folders
    }

    // Where worktrees beside the clone go (git::worktree_path).
    fn beside(&self) -> Option<PathBuf> {
        let name = self.main.file_name()?.to_string_lossy().into_owned();
        Some(self.main.parent()?.join(format!("{name}.worktrees")))
    }

    fn mentions(&self, line: &[u8]) -> bool {
        self.needles.iter().any(|n| memmem::find(line, n).is_some())
    }

    // The checkout `file` is in and its path there, or None outside the
    // project. A worktree that was removed after its work was merged is
    // still known by where worktrees go: `.claude/worktrees/NAME` (or any
    // `worktrees/NAME`) inside the clone, or `NAME` beside it.
    fn place(&self, file: &Path) -> Option<(PathBuf, PathBuf)> {
        let top = self
            .tops
            .iter()
            .filter(|t| file.starts_with(t))
            .max_by_key(|t| t.components().count());
        let (top, rel) = match top {
            Some(top) => (top.clone(), file.strip_prefix(top).ok()?.to_path_buf()),
            None => {
                let beside = self.beside()?;
                let name = file.strip_prefix(&beside).ok()?.components().next()?;
                let top = beside.join(name);
                let rel = file.strip_prefix(&top).ok()?.to_path_buf();
                (top, rel)
            }
        };
        let (top, rel) = gone_worktree(&top, &rel).unwrap_or((top, rel));
        (!rel.as_os_str().is_empty()).then_some((top, rel))
    }
}

fn gone_worktree(top: &Path, rel: &Path) -> Option<(PathBuf, PathBuf)> {
    let parts: Vec<Component> = rel.components().collect();
    let at = parts.iter().position(|c| c.as_os_str() == "worktrees")?;
    if at + 2 >= parts.len() {
        return None;
    }
    let root = top.join(parts[..=at + 1].iter().collect::<PathBuf>());
    // A real folder of the project, not a worktree.
    if root.exists() && !root.join(".git").is_file() {
        return None;
    }
    Some((root, parts[at + 2..].iter().collect()))
}

// A path as JSON writes it inside a string, without the quotes.
fn json_text(path: &Path) -> Vec<u8> {
    let text = serde_json::to_string(&path.to_string_lossy()).unwrap_or_default();
    text.as_bytes()[1..text.len().saturating_sub(1).max(1)].to_vec()
}

// What one transcript said, for the files in one scope.
#[derive(Clone, Debug, Default)]
struct Read {
    edits: Vec<Edit>,
    prompts: Vec<(i64, String)>,
    // When a turn began on a message kennel can't read: one of codex's
    // agents writing to this one encrypted (text::encrypted). An edit after
    // it was asked for there, not by the prompt you typed before.
    untold: Vec<i64>,
    // Where an agent read a file whole.
    looks: Vec<Look>,
    // The first record's time: when an agent's transcript began, which is
    // when the session started it.
    started: Option<i64>,
    // The CLI version its records name, the latest one read, and how many
    // of its edit records were in a shape the reader knows (formats.rs).
    version: Option<String>,
    tally: Tally,
}

// Where in a transcript a line is, to read it again on its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Spot {
    offset: u64,
    len: usize,
}

// An agent reading a file whole, and the line in the transcript its output
// is on: a copy of the file, read again when that file is looked up.
#[derive(Clone, Debug)]
struct Look {
    at: i64,
    top: PathBuf,
    rel: PathBuf,
    spot: Spot,
    call: String,
    transcript: usize,
}

// The file as an agent read it whole: a copy to replay from, for agents
// whose transcripts log no copy with their edits.
#[derive(Clone, Debug)]
struct View {
    at: i64,
    top: PathBuf,
    lines: Arc<Vec<Line>>,
    transcript: usize,
}

// Transcripts already read, by path, size and modified time, so a second
// lookup reads only what changed since. Lives as long as its owner keeps it.
#[derive(Default)]
pub struct Cache {
    reads: Mutex<HashMap<PathBuf, Cached>>,
    // Transcripts that tripped a bug in their reader, by size and modified
    // time: left out until they change, not read (and the panic printed)
    // on every lookup.
    broken: Mutex<HashMap<PathBuf, (u64, SystemTime)>>,
    // Transcripts read from disk so far, for telling a cached lookup apart.
    misses: AtomicUsize,
    // A transcript whose reader panics, planted by the test that such a
    // transcript is left out.
    #[cfg(test)]
    trip: Mutex<Option<PathBuf>>,
}

struct Cached {
    size: u64,
    modified: SystemTime,
    scope: Scope,
    // Where the next read starts, and the reader to go on with.
    offset: u64,
    reader: Reader,
}

impl Cache {
    // How many transcripts were read from disk, wholly or the part written
    // since, not taken from the cache.
    pub fn misses(&self) -> usize {
        self.misses.load(Ordering::Relaxed)
    }

    fn read(&self, t: &Transcript, scope: &Scope) -> Option<Arc<Read>> {
        let meta = fs::metadata(&t.path).ok()?;
        let (size, modified) = (meta.len(), meta.modified().ok()?);
        let broken = self.broken.lock().unwrap_or_else(PoisonError::into_inner);
        if broken.get(&t.path) == Some(&(size, modified)) {
            return None;
        }
        drop(broken);
        #[cfg(test)]
        if self.tripped(&t.path) {
            panic!("a bug planted in the reader of {}", t.path.display());
        }
        let earlier = {
            let mut reads = self.reads.lock().unwrap_or_else(PoisonError::into_inner);
            match reads.get(&t.path) {
                Some(c) if c.size == size && c.modified == modified && &c.scope == scope => {
                    return Some(c.reader.read());
                }
                // Grown since: go on from where the last read stopped.
                Some(c) if size >= c.offset && &c.scope == scope => reads.remove(&t.path),
                _ => None,
            }
        };
        self.misses.fetch_add(1, Ordering::Relaxed);
        let (mut reader, from) = match earlier {
            Some(c) => (c.reader, c.offset),
            None => (Reader::new(t)?, 0),
        };
        let offset = lines_from(&t.path, from, |spot, line| reader.line(spot, line, scope))?;
        let read = reader.read();
        let cached = Cached {
            size,
            modified,
            scope: scope.clone(),
            offset,
            reader,
        };
        self.reads
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(t.path.clone(), cached);
        Some(read)
    }

    #[cfg(test)]
    fn tripped(&self, path: &Path) -> bool {
        let trip = self.trip.lock().unwrap_or_else(PoisonError::into_inner);
        trip.as_deref() == Some(path)
    }

    // `path`'s reader panicked on it as it is now.
    fn broke(&self, path: &Path) {
        let Some((size, modified)) = fs::metadata(path)
            .ok()
            .and_then(|m| Some((m.len(), m.modified().ok()?)))
        else {
            return;
        };
        self.reads
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(path);
        self.broken
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(path.to_path_buf(), (size, modified));
    }
}

// How far a build has got: the transcripts it has read of those it will.
// Shared with a view that shows it while the build runs elsewhere, which
// stops it when nobody waits for it any more.
#[derive(Debug, Default)]
pub struct Progress {
    read: AtomicUsize,
    total: AtomicUsize,
    stopped: AtomicBool,
}

impl Progress {
    // Read so far, and in all; the total is 0 until the sessions are found.
    pub fn get(&self) -> (usize, usize) {
        (
            self.read.load(Ordering::Relaxed),
            self.total.load(Ordering::Relaxed),
        )
    }

    // No transcript is read after this; the index built is missing them,
    // so whoever stops a build drops what it returns.
    pub fn stop(&self) {
        self.stopped.store(true, Ordering::Relaxed);
    }

    pub fn stopped(&self) -> bool {
        self.stopped.load(Ordering::Relaxed)
    }
}

#[derive(Clone, Debug)]
struct Transcript {
    path: PathBuf,
    provider: Provider,
    session: usize,
    // The session's own transcript, not one of its agents'.
    own: bool,
    cwd: PathBuf,
}

// The edits to one file, by their index in the Index, with the copies of it
// the transcripts hold (see Index::focus).
pub struct Focus {
    top: PathBuf,
    global: Vec<usize>,
    edits: Vec<Edit>,
    views: Vec<View>,
}

impl Focus {
    // Each of the file's edits, by its index in the Index, with the hash
    // (see `copy_hash`) of the copy of the file it was made on, as Claude
    // recorded it. None when the transcript holds no such copy, or when you
    // changed the edit before it was applied, since then what it took out
    // may be yours (`Sent::took_out`).
    pub fn made_on(&self) -> Vec<(usize, Option<u64>)> {
        (self.global.iter().zip(&self.edits))
            .map(|(&i, e)| {
                let before = e.before.as_ref().filter(|_| e.amended.is_none());
                (i, before.map(|b| b.hash))
            })
            .collect()
    }
}

// Every edit sessions made to files in one project.
pub struct Index {
    scope: Scope,
    sessions: Vec<Seen>,
    // Oldest first.
    edits: Vec<Edit>,
    transcripts: Vec<Transcript>,
    // Where agents read files whole.
    looks: Vec<Look>,
}

impl Index {
    // The project `path` is in (a file or a folder in it), with every
    // account in `roots`.
    pub fn build(roots: &[Roots], path: &Path, cache: &Cache) -> Index {
        Index::build_with(roots, path, cache, &Progress::default())
    }

    // The same, counting the transcripts read in `progress` as it goes.
    pub fn build_with(roots: &[Roots], path: &Path, cache: &Cache, progress: &Progress) -> Index {
        let dir = if path.is_dir() {
            path
        } else {
            path.parent().unwrap_or(path)
        };
        let scope = Scope::new(dir);
        let found = sessions::near(roots, &scope.folders());
        let mut transcripts = Vec::new();
        for (i, s) in found.iter().enumerate() {
            transcripts.push(Transcript {
                path: s.path.clone(),
                provider: s.provider,
                session: i,
                own: true,
                cwd: s.cwd.clone(),
            });
            for path in sessions::subagent_transcripts(s) {
                transcripts.push(Transcript {
                    path,
                    provider: s.provider,
                    session: i,
                    own: false,
                    cwd: s.cwd.clone(),
                });
            }
        }
        progress.total.store(transcripts.len(), Ordering::Relaxed);
        let reads = read_all(&transcripts, &scope, cache, progress);
        let mut sessions: Vec<Seen> = found
            .into_iter()
            .map(|session| Seen {
                session,
                transcripts: 0,
                prompts: Vec::new(),
                unread: None,
                untold: Vec::new(),
            })
            .collect();
        let mut edits = Vec::new();
        let mut looks = Vec::new();
        // Each session's tally over its own transcript and its agents', and
        // the version they name: the session's own, else an agent's.
        let mut tallies = vec![(Tally::default(), None::<&str>); sessions.len()];
        for (j, (t, read)) in transcripts.iter().zip(&reads).enumerate() {
            let Some(read) = read else { continue };
            sessions[t.session].transcripts += 1;
            let (tally, version) = &mut tallies[t.session];
            tally.add(read.tally);
            if t.own || version.is_none() {
                *version = read.version.as_deref().or(*version);
            }
            if t.own {
                sessions[t.session].prompts = read.prompts.clone();
                sessions[t.session].untold = read.untold.clone();
            }
            // An agent's edits go down to what you asked before the
            // session started the agent, not to what you said while it
            // worked.
            let asked = (!t.own).then_some(read.started).flatten();
            edits.extend(read.edits.iter().cloned().map(|mut e| {
                e.session = t.session;
                e.transcript = j;
                e.asked = asked.unwrap_or(e.at);
                e
            }));
            looks.extend(read.looks.iter().map(|l| Look {
                transcript: j,
                ..l.clone()
            }));
        }
        for (seen, (tally, version)) in sessions.iter_mut().zip(tallies) {
            let version = version.or(seen.session.version.as_deref());
            seen.unread = formats::unread(seen.session.provider, version, tally, "edit");
        }
        let mut index = Index {
            scope,
            sessions,
            edits,
            transcripts,
            looks,
        };
        index.settle_edits();
        index
    }

    // Sorted by time, each counted once, and put down to its prompt.
    fn settle_edits(&mut self) {
        let sessions = &self.sessions;
        // A session resumed into a new id carries the old one's history:
        // the copy in the newest transcript is the one to wake.
        let mut newest: HashMap<&str, (SystemTime, usize)> = HashMap::new();
        for e in &self.edits {
            let modified = sessions[e.session].session.modified;
            let slot = newest
                .entry(e.call.as_str())
                .or_insert((modified, e.session));
            if modified > slot.0 {
                *slot = (modified, e.session);
            }
        }
        let mut kept: HashSet<&str> = HashSet::new();
        // The copies left out for a newer session's, so a turn of the older
        // session still shows what it changed (`older_copy`).
        let mut older: HashMap<String, Vec<(usize, Option<usize>)>> = HashMap::new();
        let prompt_in = |session: usize, asked: i64| sessions[session].prompt_at(asked);
        let keep: Vec<bool> = self
            .edits
            .iter()
            .map(|e| {
                let newest = newest.get(e.call.as_str()).is_none_or(|n| n.1 == e.session);
                if !newest {
                    let copies = older.entry(e.call.clone()).or_default();
                    if copies.iter().all(|(s, _)| *s != e.session) {
                        copies.push((e.session, prompt_in(e.session, e.asked)));
                    }
                }
                newest && kept.insert(&e.call)
            })
            .collect();
        let mut keep = keep.into_iter();
        self.edits.retain(|_| keep.next().unwrap_or(true));
        // Edits in one transcript stay in its order when their times tie.
        self.edits.sort_by_key(|e| e.at);
        for e in &mut self.edits {
            e.prompt = prompt_in(e.session, e.asked);
            if let Some(copies) = older.remove(&e.call) {
                e.older = copies;
            }
        }
    }

    pub fn sessions(&self) -> &[Seen] {
        &self.sessions
    }

    pub fn edits(&self) -> &[Edit] {
        &self.edits
    }

    // A hash of what answers about the project's lines are made from: the
    // sessions, their edits and the copies of files read whole, with where
    // each is in its transcript. Two reads with the same one answer alike,
    // so what an editor worked out from the first still holds (lsp.rs).
    pub fn fingerprint(&self) -> u64 {
        let mut h = DefaultHasher::new();
        for s in &self.sessions {
            (&s.session.id, &s.session.path, &s.unread).hash(&mut h);
        }
        for t in &self.transcripts {
            (&t.path, t.session).hash(&mut h);
        }
        for e in &self.edits {
            (e.session, e.at, &e.call, &e.rel, e.prompt, e.transcript).hash(&mut h);
            (e.hunks.len(), e.spot.map(|s| (s.offset, s.len))).hash(&mut h);
        }
        for l in &self.looks {
            (
                l.at,
                &l.call,
                &l.rel,
                l.transcript,
                l.spot.offset,
                l.spot.len,
            )
                .hash(&mut h);
        }
        h.finish()
    }

    // What you typed last before `edit`, in its session.
    pub fn prompt(&self, edit: &Edit) -> Option<&str> {
        let prompts = &self.sessions.get(edit.session)?.prompts;
        prompts.get(edit.prompt?).map(|(_, text)| text.as_str())
    }

    // The checkout `file` is in and its path inside it, when it is in the
    // project.
    pub fn place(&self, file: &Path) -> Option<(PathBuf, PathBuf)> {
        self.scope.place(file)
    }

    // Whether `dir` is the project, one of its worktrees, or a folder in
    // them: a session started there worked on the project, while one
    // started in a folder that holds it may have worked on anything.
    pub fn holds(&self, dir: &Path) -> bool {
        self.scope.tops.iter().any(|t| dir.starts_with(t)) || self.scope.place(dir).is_some()
    }

    // The project's clone and the worktrees of it that are still there.
    pub fn tops(&self) -> &[PathBuf] {
        &self.scope.tops
    }

    // The sessions that edited `file` (in any worktree), the latest to do
    // so first.
    pub fn touchers(&self, file: &Path) -> Vec<usize> {
        let Some((_, rel)) = self.scope.place(file) else {
            return Vec::new();
        };
        let history = self.history(&rel);
        let mut out: Vec<usize> = Vec::new();
        for (_, e) in self
            .edits
            .iter()
            .enumerate()
            .rev()
            .filter(|(n, e)| of_file(&history, *n, e) && !e.carried)
        {
            if !out.contains(&e.session) {
                out.push(e.session);
            }
        }
        out
    }

    // The edits `session` made to `file` (in any worktree), oldest first,
    // leaving out what git brought in through its commands.
    pub fn edits_by(&self, session: usize, file: &Path) -> Vec<usize> {
        let Some((_, rel)) = self.scope.place(file) else {
            return Vec::new();
        };
        let history = self.history(&rel);
        (0..self.edits.len())
            .filter(|&i| {
                let e = &self.edits[i];
                e.session == session && of_file(&history, i, e) && !e.carried
            })
            .collect()
    }

    // The files `session` edited, the latest first.
    pub fn touched(&self, session: usize) -> Vec<Touch> {
        let mut out: Vec<Touch> = Vec::new();
        // What git brought in is not the session's change.
        for e in self
            .edits
            .iter()
            .filter(|e| e.session == session && !e.carried)
        {
            let i = match out.iter().position(|t| t.rel == e.rel) {
                Some(i) => i,
                None => {
                    out.push(Touch {
                        rel: e.rel.clone(),
                        file: e.file.clone(),
                        edits: 0,
                        first: e.at,
                        last: e.at,
                        hunks: Vec::new(),
                    });
                    out.len() - 1
                }
            };
            let touch = &mut out[i];
            touch.edits += 1;
            touch.last = e.at;
            touch.file = e.file.clone();
            match e.change {
                Change::Deleted => touch.hunks.clear(),
                Change::Whole => touch.hunks = e.hunks.clone(),
                Change::Patch => fold(&mut touch.hunks, &e.hunks),
            }
        }
        out.sort_by_key(|t| std::cmp::Reverse(t.last));
        out
    }

    // Where each line of `file`, as it is on disk now, came from.
    pub fn origins(&self, file: &Path) -> io::Result<Vec<Origin>> {
        let text = fs::read(file)?;
        Ok(self.origins_in(file, &String::from_utf8_lossy(&text)))
    }

    // The same for `text`, a copy of `file` read once: what shows its lines
    // beside their sessions reads it only once, as an agent may change the
    // file while the transcripts are read.
    pub fn origins_in(&self, file: &Path, text: &str) -> Vec<Origin> {
        match self.focus(file) {
            Some(focus) => self.origins_by(&focus, text),
            None => vec![Origin::NONE; text.lines().count()],
        }
    }

    // What working out `file`'s origins needs from the transcripts, read
    // once: an editor asks again on every change to its copy, which only
    // the replay needs. None outside the project.
    pub fn focus(&self, file: &Path) -> Option<Focus> {
        let (top, rel) = self.scope.place(file)?;
        let (focused, views) = self.focused(&rel);
        let (global, edits) = focused.into_iter().unzip();
        Some(Focus {
            top,
            global,
            edits,
            views,
        })
    }

    // The origins of `text`, a copy of the file `focus` is for.
    pub fn origins_by(&self, focus: &Focus, text: &str) -> Vec<Origin> {
        let current = lines_of(text.lines(), None);
        let found = origins(&focus.edits, &focus.views, &focus.top, &current, None);
        self.global_origins(focus, found)
    }

    fn global_origins(&self, focus: &Focus, mut found: Vec<Origin>) -> Vec<Origin> {
        for o in &mut found {
            o.edit = o.edit.map(|i| focus.global[i]);
            if o.edit.and_then(|i| self.unread_of(i)).is_some() {
                o.confidence = Confidence::Unknown;
            }
        }
        found
    }

    // What edits took out of `file` that it no longer has, newest first,
    // read from disk now.
    pub fn gone(&self, file: &Path) -> io::Result<Vec<Gone>> {
        let text = fs::read(file)?;
        Ok(self.gone_in(file, &String::from_utf8_lossy(&text)))
    }

    // The same for `text`, a copy of `file` read once (see origins_in).
    pub fn gone_in(&self, file: &Path, text: &str) -> Vec<Gone> {
        self.both_in(file, text).1
    }

    // The origins of `text`, a copy of `file`, and what edits took out of
    // it, from one replay of its edits.
    pub fn both_in(&self, file: &Path, text: &str) -> (Vec<Origin>, Vec<Gone>) {
        match self.focus(file) {
            Some(focus) => self.both_by(&focus, text),
            None => (vec![Origin::NONE; text.lines().count()], Vec::new()),
        }
    }

    // The same, from what `focus` read of the transcripts.
    pub fn both_by(&self, focus: &Focus, text: &str) -> (Vec<Origin>, Vec<Gone>) {
        let current = lines_of(text.lines(), None);
        let mut track = Tracker::default();
        let found = origins(
            &focus.edits,
            &focus.views,
            &focus.top,
            &current,
            Some(&mut track),
        );
        let mut gone = gones(&focus.edits, track, &current);
        for g in &mut gone {
            g.edit = focus.global[g.edit];
            if self.unread_of(g.edit).is_some() {
                g.confidence = Confidence::Unknown;
            }
        }
        (self.global_origins(focus, found), gone)
    }

    // Why kennel can't fully read the transcripts of the session that made
    // `edit`, if it can't: what it says of that session is never more than
    // unknown, and what says so names this instead of "several sessions".
    pub fn unread_of(&self, edit: usize) -> Option<&Unread> {
        self.sessions[self.edits[edit].session].unread.as_ref()
    }

    // The sessions whose transcripts kennel can't fully read that may have
    // changed `file`, for saying so beside an answer about it: those with
    // an edit to it kennel did read, and those it read none of at all.
    pub fn unread_near(&self, file: &Path) -> Vec<&Seen> {
        let touchers = self.touchers(file);
        (self.sessions.iter().enumerate())
            .filter(|(_, s)| s.unread.is_some())
            .filter(|(n, _)| touchers.contains(n) || !self.edits.iter().any(|e| e.session == *n))
            .map(|(_, s)| s)
            .collect()
    }

    // The edits to `rel`, oldest first, by their index here, each with the
    // copy of the file before it that Claude recorded, and the whole reads
    // of it. The index has those when it was built for this file; otherwise
    // the transcripts that edited it are read again for them.
    fn focused(&self, rel: &Path) -> (Vec<(usize, Edit)>, Vec<View>) {
        let history = self.history(rel);
        let mut edits: Vec<(usize, Edit)> = self
            .edits
            .iter()
            .enumerate()
            .filter(|(i, e)| of_file(&history, *i, e))
            .map(|(i, e)| (i, e.clone()))
            .collect();
        // A read at the time of a move was before it.
        let looks: Vec<&Look> = self
            .looks
            .iter()
            .filter(|l| at_path(&history, &l.rel, (l.at, 0)))
            .collect();
        let mut views = Vec::new();
        let mut wanted: Vec<usize> = edits
            .iter()
            .filter(|(_, e)| e.spot.is_some())
            .map(|(_, e)| e.transcript)
            .chain(looks.iter().map(|l| l.transcript))
            .collect();
        wanted.sort_unstable();
        wanted.dedup();
        for j in wanted {
            // Only the lines that hold a copy of this file are read again.
            let mut spots: Vec<Spot> = edits
                .iter()
                .filter(|(_, e)| e.transcript == j)
                .filter_map(|(_, e)| e.spot)
                .chain(looks.iter().filter(|l| l.transcript == j).map(|l| l.spot))
                .collect();
            spots.sort_by_key(|s| s.offset);
            spots.dedup();
            let mut originals: HashMap<u64, String> = HashMap::new();
            lines_at(&self.transcripts[j].path, &spots, |spot, line| {
                for look in looks.iter().filter(|l| l.transcript == j && l.spot == spot) {
                    if let Some(lines) = read_output(line, &look.call) {
                        views.push(View {
                            at: look.at,
                            top: look.top.clone(),
                            lines: Arc::new(lines),
                            transcript: j,
                        });
                    }
                }
                let file = edits
                    .iter()
                    .find(|(_, e)| e.transcript == j && e.spot == Some(spot))
                    .map(|(_, e)| e.file.as_path());
                if let Some(file) = file
                    && let Some(original) = original_file(line, file)
                {
                    originals.insert(spot.offset, original);
                }
            });
            // In the transcript's order, so each copy that only repeats what
            // its previous edit left is kept once.
            let mut after: HashMap<PathBuf, u64> = HashMap::new();
            for (_, e) in edits.iter_mut().filter(|(_, e)| e.transcript == j) {
                let original = e.spot.and_then(|s| originals.remove(&s.offset));
                remember_before(e, original, &mut after);
            }
        }
        (edits, views)
    }

    // `rel` first, and the paths it had before patches moved it there, each
    // with when it moved on from there: the move's time and its place
    // here. A path it was at twice is here twice, once for each move away.
    fn history(&self, rel: &Path) -> Vec<(PathBuf, Option<Moved>)> {
        const MOVES: usize = 16;
        let mut out = vec![(rel.to_path_buf(), None)];
        let mut i = 0;
        while i < out.len() && out.len() < MOVES {
            let (to, until) = out[i].clone();
            for (n, e) in self.edits.iter().enumerate() {
                let moved_here = e.moved_to.as_deref() == Some(to.as_path());
                let step = (e.rel.clone(), Some((e.at, n)));
                if moved_here && until.is_none_or(|u| (e.at, n) <= u) && !out.contains(&step) {
                    out.push(step);
                }
            }
            i += 1;
        }
        out
    }

    // `origins` grouped into spans of lines, within `lines` (from 1) when
    // given.
    pub fn spans(&self, origins: &[Origin], lines: Option<(usize, usize)>) -> Vec<Span> {
        let (from, to) = lines.unwrap_or((1, origins.len()));
        let mut out: Vec<Span> = Vec::new();
        for n in from.max(1)..=to.min(origins.len()) {
            let o = origins[n - 1];
            let who =
                |edit: Option<usize>| edit.map(|i| (self.edits[i].session, self.edits[i].prompt));
            if let Some(last) = out.last_mut()
                && last.end + 1 == n
                && last.confidence == o.confidence
                && last.rough == o.rough
                && who(last.edit) == who(o.edit)
            {
                last.end = n;
                if o.edit > last.edit {
                    last.edit = o.edit;
                }
                continue;
            }
            out.push(Span {
                start: n,
                end: n,
                edit: o.edit,
                confidence: o.confidence,
                rough: o.rough,
            });
        }
        out
    }
}

// When a file moved on from a path: the move's time, and its place in
// `Index::edits`, which keeps a patch's files in the patch's order.
type Moved = (i64, usize);

// Whether what happened at `path` at `when` happened to the file whose
// history this is (`Index::history`): at its path now, or at a path it had
// before, up to the move that took it on from there. `when` is a time and
// a place in `Index::edits`, so that a file the moving patch adds at the
// old path after it (a stub left behind) is not the moved one.
fn at_path(history: &[(PathBuf, Option<Moved>)], path: &Path, when: Moved) -> bool {
    path == history[0].0
        || history
            .iter()
            .any(|(p, until)| p == path && until.is_some_and(|u| when <= u))
}

// Whether `e`, at `n` in `Index::edits`, is part of that history. The
// deletion a move makes is only when the file left it: one that moved it
// along (to b.txt and back, say) would wipe out what it held.
fn of_file(history: &[(PathBuf, Option<Moved>)], n: usize, e: &Edit) -> bool {
    match &e.moved_to {
        Some(to) => e.rel == history[0].0 && !history.iter().any(|(p, _)| p == to),
        None => at_path(history, &e.rel, (e.at, n)),
    }
}

// A change to lines this session put in itself is folded into the change
// that put them there, and one that puts back what it took out goes.
fn fold(net: &mut Vec<Hunk>, hunks: &[Hunk]) {
    for h in hunks {
        let keys = keys(&h.removed);
        let mine = net
            .iter()
            .rposition(|n| !n.inserted.is_empty() && self::keys(&n.inserted) == keys);
        match mine {
            Some(i) => {
                net[i].inserted = h.inserted.clone();
                if self::keys(&net[i].removed) == self::keys(&net[i].inserted) {
                    net.remove(i);
                }
            }
            None => net.push(h.clone()),
        }
    }
}

fn read_all(
    transcripts: &[Transcript],
    scope: &Scope,
    cache: &Cache,
    progress: &Progress,
) -> Vec<Option<Arc<Read>>> {
    // The biggest first, so one huge transcript doesn't start last.
    let mut order: Vec<(u64, usize)> = transcripts
        .iter()
        .enumerate()
        .map(|(i, t)| (fs::metadata(&t.path).map_or(0, |m| m.len()), i))
        .collect();
    order.sort_by(|a, b| b.cmp(a));
    let next = AtomicUsize::new(0);
    let out: Mutex<Vec<Option<Arc<Read>>>> = Mutex::new(vec![None; transcripts.len()]);
    let threads = thread::available_parallelism().map_or(4, |n| n.get().min(THREADS));
    thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                while !progress.stopped() {
                    let n = next.fetch_add(1, Ordering::Relaxed);
                    let Some(&(_, i)) = order.get(n) else { break };
                    // A transcript that trips a bug in its reader is left
                    // out, not the whole lookup with it. Tests still see
                    // the panic, so it gets fixed, all but the one a test
                    // planted to see it left out.
                    let read = panic::catch_unwind(AssertUnwindSafe(|| {
                        cache.read(&transcripts[i], scope)
                    }))
                    .unwrap_or_else(|_panic| {
                        #[cfg(test)]
                        if !cache.tripped(&transcripts[i].path) {
                            panic::resume_unwind(_panic)
                        }
                        cache.broke(&transcripts[i].path);
                        None
                    });
                    out.lock().unwrap_or_else(PoisonError::into_inner)[i] = read;
                    progress.read.fetch_add(1, Ordering::Relaxed);
                }
            });
        }
    });
    out.into_inner().unwrap_or_else(PoisonError::into_inner)
}

// --- Claude Code ---

struct ClaudeFind {
    tool_use: Finder<'static>,
    tools: Vec<Finder<'static>>,
    read: Finder<'static>,
    bash: Finder<'static>,
    bash_diff: Finder<'static>,
    tool_result: Finder<'static>,
    user: Finder<'static>,
    text: Finder<'static>,
}

impl ClaudeFind {
    fn new() -> ClaudeFind {
        ClaudeFind {
            tool_use: Finder::new(br#""type":"tool_use""#),
            tools: EDIT_TOOLS
                .iter()
                .map(|t| Finder::new(format!(r#""name":"{t}""#).as_bytes()).into_owned())
                .collect(),
            read: Finder::new(br#""name":"Read""#),
            bash: Finder::new(br#""name":"Bash""#),
            bash_diff: Finder::new(br#""bashEditDiff""#),
            tool_result: Finder::new(br#""tool_result""#),
            user: Finder::new(br#""type":"user""#),
            text: Finder::new(br#""type":"text""#),
        }
    }
}

// An edit tool call waiting for its result.
struct Pending {
    name: String,
    input: EditInput,
    file: PathBuf,
    top: PathBuf,
    rel: PathBuf,
    // When it was sent, for a result logged with no time of its own.
    at: Option<i64>,
}

// A transcript read so far, with what its reader still waits for (a tool
// call's result, say), so that only the lines written since are read the
// next time. Claude and Codex only ever append to a transcript.
enum Reader {
    Claude(Box<ClaudeReader>),
    Codex(Box<CodexReader>),
}

impl Reader {
    fn new(t: &Transcript) -> Option<Reader> {
        match t.provider {
            Provider::Claude => Some(Reader::Claude(Box::new(ClaudeReader {
                own: t.own,
                find: ClaudeFind::new(),
                read: Arc::default(),
                pending: HashMap::new(),
                commands: VecDeque::new(),
            }))),
            Provider::Codex => Some(Reader::Codex(Box::new(CodexReader {
                cwd: t.cwd.clone(),
                find: CodexFind::new(),
                read: Read::default(),
                pending: HashMap::new(),
                worked: Vec::new(),
                ended: HashSet::new(),
                counted: HashSet::new(),
                latest: None,
            }))),
            Provider::Shell => None,
        }
    }

    fn line(&mut self, spot: Spot, line: &[u8], scope: &Scope) {
        match self {
            Reader::Claude(r) => r.line(spot, line, scope),
            Reader::Codex(r) => r.line(line, scope),
        }
    }

    // What it read so far. Shared with whoever holds it until the reader
    // goes on, which copies it then.
    fn read(&self) -> Arc<Read> {
        match self {
            Reader::Claude(r) => r.read.clone(),
            Reader::Codex(r) => Arc::new(r.read()),
        }
    }
}

// Shell commands remembered until their result, which comes right after
// them.
const COMMANDS: usize = 64;

// Hands each whole line from byte `from` on to `visit`, and says where the
// next read starts: after the last line that ended, since a transcript that
// is being written can end part way through one.
fn lines_from(path: &Path, from: u64, mut visit: impl FnMut(Spot, &[u8])) -> Option<u64> {
    let mut file = File::open(path).ok()?;
    file.seek(SeekFrom::Start(from)).ok()?;
    let mut lines = BufReader::with_capacity(256 * 1024, file);
    let mut at = from;
    let mut line = Vec::new();
    loop {
        line.clear();
        let n = lines.read_until(b'\n', &mut line).ok()?;
        // A last line with no newline counts once it is whole JSON.
        let whole =
            line.last() == Some(&b'\n') || serde_json::from_slice::<IgnoredAny>(&line).is_ok();
        if n == 0 || !whole {
            return Some(at);
        }
        visit(Spot { offset: at, len: n }, &line);
        at += n as u64;
    }
}

// The lines at `spots`, read again on their own, in order.
fn lines_at(path: &Path, spots: &[Spot], mut visit: impl FnMut(Spot, &[u8])) {
    let Ok(mut file) = File::open(path) else {
        return;
    };
    let mut line = Vec::new();
    for &spot in spots {
        line.resize(spot.len, 0);
        if file.seek(SeekFrom::Start(spot.offset)).is_ok() && file.read_exact(&mut line).is_ok() {
            visit(spot, &line);
        }
    }
}

struct ClaudeReader {
    own: bool,
    find: ClaudeFind,
    read: Arc<Read>,
    pending: HashMap<String, Pending>,
    // The latest shell commands.
    commands: VecDeque<Ran>,
}

impl ClaudeReader {
    fn line(&mut self, spot: Spot, line: &[u8], scope: &Scope) {
        let find = &self.find;
        if self.read.started.is_none() {
            Arc::make_mut(&mut self.read).started = stamp(line);
        }
        // A session resumed after an update names the newer version from
        // then on.
        if let Some(version) = formats::version_in(line, formats::CLAUDE_KEY)
            && self.read.version.as_deref() != Some(version.as_str())
        {
            Arc::make_mut(&mut self.read).version = Some(version);
        }
        if find.tool_use.find(line).is_some() {
            let wanted =
                find.tools.iter().any(|t| t.find(line).is_some()) || find.read.find(line).is_some();
            if wanted && scope.mentions(line) {
                let tally = &mut Arc::make_mut(&mut self.read).tally;
                claude_calls(line, scope, &mut self.pending, tally);
            }
            if find.bash.find(line).is_some() {
                bash_calls(line, &mut self.commands);
            }
            return;
        }
        if find.tool_result.find(line).is_some() {
            if self
                .pending
                .keys()
                .any(|id| memmem::find(line, id.as_bytes()).is_some())
            {
                claude_results(line, spot, &mut self.pending, Arc::make_mut(&mut self.read));
            }
            if find.bash_diff.find(line).is_some() && scope.mentions(line) {
                let edits = &mut Arc::make_mut(&mut self.read).edits;
                bash_results(line, scope, &mut self.commands, edits);
            }
            // A command whose result came without a diff is done. Kept, it
            // would push out one still running, whose diff then could not
            // be told from git's.
            self.commands
                .retain(|c| memmem::find(line, c.call.as_bytes()).is_none());
            if find.text.find(line).is_none() {
                return;
            }
        }
        if self.own && find.user.find(line).is_some() {
            claude_prompt(line, &mut Arc::make_mut(&mut self.read).prompts);
        }
    }
}

#[derive(Deserialize)]
struct ClaudeCall {
    cwd: Option<String>,
    // Only a fallback for a result with no time, so read in any shape: one
    // kennel can't read must not lose the call.
    timestamp: Option<Value>,
    message: Option<CallMessage>,
}

impl ClaudeCall {
    fn at(&self) -> Option<i64> {
        self.timestamp
            .as_ref()
            .and_then(Value::as_str)
            .and_then(parse_iso_ms)
    }
}

#[derive(Deserialize)]
struct CallMessage {
    content: Option<Blocks<CallPart>>,
}

#[derive(Deserialize)]
struct CallPart {
    #[serde(rename = "type")]
    kind: Option<String>,
    id: Option<String>,
    name: Option<String>,
    input: Option<Value>,
}

#[derive(Default, Deserialize)]
struct EditInput {
    file_path: Option<String>,
    notebook_path: Option<String>,
    old_string: Option<String>,
    new_string: Option<String>,
    replace_all: Option<bool>,
    content: Option<String>,
    new_source: Option<String>,
    edits: Option<Vec<OneEdit>>,
    // A Read's window.
    offset: Option<Value>,
    limit: Option<Value>,
}

#[derive(Deserialize)]
struct OneEdit {
    old_string: Option<String>,
    new_string: Option<String>,
    replace_all: Option<bool>,
}

// The edit and whole-file read calls on `line`, waiting for their results.
// An edit call kennel can't read (no id, an input in another shape, no file
// named) counts in `tally` as unknown, and so does a line of calls that
// isn't the shape kennel knows at all.
fn claude_calls(
    line: &[u8],
    scope: &Scope,
    pending: &mut HashMap<String, Pending>,
    tally: &mut Tally,
) {
    let Ok(call) = serde_json::from_slice::<ClaudeCall>(line) else {
        tally.unknown += 1;
        return;
    };
    let at = call.at();
    let cwd = call.cwd.map(PathBuf::from);
    let Some(Blocks(parts)) = call.message.and_then(|m| m.content) else {
        tally.unknown += 1;
        return;
    };
    for part in parts {
        if part.kind.as_deref() != Some("tool_use") {
            continue;
        }
        let edits = part
            .name
            .as_deref()
            .is_some_and(|n| EDIT_TOOLS.contains(&n));
        let (Some(id), Some(name), Some(input)) = (part.id, part.name, part.input) else {
            tally.unknown += usize::from(edits);
            continue;
        };
        let reads = name == "Read";
        if !reads && !edits {
            continue;
        }
        let Ok(input) = serde_json::from_value::<EditInput>(input) else {
            tally.unknown += usize::from(edits);
            continue;
        };
        let named = input
            .file_path
            .as_deref()
            .or(input.notebook_path.as_deref());
        let Some(file) = named.and_then(|p| absolute(p, cwd.as_deref())) else {
            tally.unknown += usize::from(edits);
            continue;
        };
        let Some((top, rel)) = scope.place(&file) else {
            continue;
        };
        tally.known += usize::from(edits);
        // A read of a whole file is a copy of it, as the agent saw it just
        // before its next edit.
        let whole = input.limit.is_none()
            && input
                .offset
                .as_ref()
                .is_none_or(|o| o.as_u64().is_some_and(|o| o <= 1));
        if reads && !whole {
            continue;
        }
        pending.insert(
            id,
            Pending {
                name,
                input,
                file,
                top,
                rel,
                at,
            },
        );
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", bound = "R: DeserializeOwned")]
struct ClaudeResult<R> {
    timestamp: Option<String>,
    message: Option<ResultMessage>,
    #[serde(default = "Object::none")]
    tool_use_result: Object<R>,
}

#[derive(Deserialize)]
struct ResultMessage {
    content: Option<Blocks<ResultPart>>,
}

#[derive(Deserialize)]
struct ResultPart {
    #[serde(rename = "type")]
    kind: Option<String>,
    tool_use_id: Option<String>,
    is_error: Option<bool>,
    // What the tool said; for a Read, the file with line numbers.
    content: Option<Texts>,
}

impl ResultPart {
    // Claude marks a failed call with is_error, and says why inside
    // <tool_use_error>; either is enough, so a result that lost its flag
    // still counts for nothing.
    fn failed(&self) -> bool {
        self.is_error == Some(true)
            || self.content.as_ref().is_some_and(|Texts(texts)| {
                texts
                    .iter()
                    .any(|t| t.trim_start().starts_with("<tool_use_error>"))
            })
    }
}

// What Claude logs about a finished edit beside its result: the patch it
// applied, with line numbers, and (in the second form, read only for the
// file being looked up) the whole file before it.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Outcome {
    file_path: Option<String>,
    #[serde(rename = "type")]
    kind: Option<String>,
    // Read as it comes and checked after, so a patch in a shape kennel
    // doesn't know is no patch, not a line that can't be read.
    structured_patch: Option<Value>,
    // You changed the edit before it was applied: the patch has your lines
    // as well as the agent's.
    user_modified: Option<bool>,
}

impl Outcome {
    fn patch(&self) -> Option<Vec<PatchHunk>> {
        patch_of(self.structured_patch.as_ref()?)
    }
}

// A patch as Claude logs it, when every hunk of it is one kennel knows how
// to read.
fn patch_of(hunks: &Value) -> Option<Vec<PatchHunk>> {
    hunks
        .as_array()?
        .iter()
        .map(|h| PatchHunk::deserialize(h).ok().filter(PatchHunk::sound))
        .collect()
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct OutcomeWithFile {
    file_path: Option<String>,
    original_file: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PatchHunk {
    old_start: usize,
    old_lines: usize,
    lines: Vec<String>,
}

impl PatchHunk {
    // Every line marked as a unified diff marks it, and as many old lines
    // as the hunk says it has: anything else is a shape kennel would only
    // misread.
    fn sound(&self) -> bool {
        let mut old = 0;
        for line in &self.lines {
            match line.as_bytes().first() {
                Some(b' ' | b'-') => old += 1,
                Some(b'+' | b'\\') => {}
                _ => return false,
            }
        }
        old == self.old_lines
    }
}

fn claude_results(
    line: &[u8],
    spot: Spot,
    pending: &mut HashMap<String, Pending>,
    read: &mut Read,
) {
    let Ok(r) = serde_json::from_slice::<ClaudeResult<Outcome>>(line) else {
        read.tally.unknown += 1;
        return;
    };
    let failed = r.tool_use_result.failed;
    let mut outcome = r.tool_use_result.value;
    let logged = r.timestamp.as_deref().and_then(parse_iso_ms);
    let Some(Blocks(parts)) = r.message.and_then(|m| m.content) else {
        read.tally.unknown += 1;
        return;
    };
    let results: Vec<ResultPart> = parts
        .into_iter()
        .filter(|p| p.kind.as_deref() == Some("tool_result"))
        .collect();
    let single = results.len() == 1;
    for part in results {
        let failed = part.failed() || (single && failed);
        let Some(call) = part.tool_use_id.and_then(|id| pending.remove_entry(&id)) else {
            continue;
        };
        let (id, call) = call;
        // With no time, the edit can't be put in order with the others.
        let Some(at) = logged.or(call.at) else {
            continue;
        };
        if failed {
            continue;
        }
        if call.name == "Read" {
            read.looks.push(Look {
                at,
                top: call.top,
                rel: call.rel,
                spot,
                call: id,
                transcript: 0,
            });
            continue;
        }
        // With several results on one line, the outcome is only known to be
        // this call's by its file.
        let fits = |o: &Outcome| {
            single
                || o.file_path
                    .as_deref()
                    .is_some_and(|p| Path::new(p) == call.file)
        };
        let mine = if outcome.as_ref().is_some_and(fits) {
            outcome.take()
        } else {
            None
        };
        // A patch logged in a shape kennel doesn't know still leaves the
        // edit's own text to match by, but says the format may have moved.
        let odd = mine
            .as_ref()
            .is_some_and(|o| o.structured_patch.is_some() && o.patch().is_none());
        // The call counted as one read (claude_calls); an outcome kennel
        // can't read makes it one it couldn't, so each edit counts once.
        let edit = claude_edit(id, call, at, mine, spot);
        if odd || edit.is_none() {
            read.tally.known = read.tally.known.saturating_sub(1);
            read.tally.unknown += 1;
        }
        read.edits.extend(edit);
    }
}

// The whole file before an edit, from the line Claude logged its outcome
// on, when that outcome is about `file`.
fn original_file(line: &[u8], file: &Path) -> Option<String> {
    let r = serde_json::from_slice::<ClaudeResult<OutcomeWithFile>>(line).ok()?;
    let o = r.tool_use_result.value?;
    let same = o.file_path.as_deref().is_none_or(|p| Path::new(p) == file);
    same.then_some(o.original_file).flatten()
}

// A whole Read's output, from the line its result is on, as the file's
// lines.
fn read_output(line: &[u8], call: &str) -> Option<Vec<Line>> {
    let r = serde_json::from_slice::<ClaudeResult<IgnoredAny>>(line).ok()?;
    let Blocks(parts) = r.message?.content?;
    let part = parts
        .into_iter()
        .find(|p| p.tool_use_id.as_deref() == Some(call))?;
    let Texts(texts) = part.content?;
    numbered(&texts.concat())
}

// A record's own time, found without parsing it: Claude writes it compact,
// and one inside a string has its quotes escaped.
fn stamp(line: &[u8]) -> Option<i64> {
    const STAMP: &[u8] = br#""timestamp":""#;
    let at = memmem::find(line, STAMP)? + STAMP.len();
    let end = memchr::memchr(b'"', &line[at..])?;
    parse_iso_ms(std::str::from_utf8(&line[at..at + end]).ok()?)
}

// A Read's output, `1<TAB>first line` and on (or with an arrow, from an
// older Claude), as the file's lines. None when it was cut at Read's
// default length, so it may not be the whole file.
fn numbered(text: &str) -> Option<Vec<Line>> {
    const READ_LIMIT: usize = 2000;
    let mut out: Vec<&str> = Vec::new();
    for line in text.split('\n') {
        let t = line.trim_start_matches(' ');
        let digits = t.bytes().take_while(u8::is_ascii_digit).count();
        if digits == 0 || t[..digits].parse::<usize>().ok() != Some(out.len() + 1) {
            break;
        }
        let rest = &t[digits..];
        let Some(body) = rest.strip_prefix('\t').or_else(|| rest.strip_prefix('→')) else {
            break;
        };
        out.push(body);
    }
    (!out.is_empty() && out.len() < READ_LIMIT).then(|| lines_of(out.into_iter(), None))
}

fn claude_edit(
    call: String,
    p: Pending,
    at: i64,
    outcome: Option<Outcome>,
    spot: Spot,
) -> Option<Edit> {
    // Only an outcome holds the file before the edit.
    let spot = outcome.as_ref().map(|_| spot);
    let make = |change, hunks, fragment| Edit {
        session: 0,
        at,
        file: p.file.clone(),
        top: p.top.clone(),
        rel: p.rel.clone(),
        change,
        hunks,
        prompt: None,
        call: call.clone(),
        fragment,
        swaps: Vec::new(),
        shell: false,
        carried: false,
        created: false,
        amended: None,
        moved_to: None,
        transcript: 0,
        asked: at,
        spot,
        before: None,
        older: Vec::new(),
    };
    let swap = |old: &Option<String>, new: &Option<String>, all: Option<bool>| Swap {
        old: old.clone().unwrap_or_default(),
        new: new.clone().unwrap_or_default(),
        all: all.unwrap_or(false),
    };
    let patch = outcome.as_ref().and_then(Outcome::patch);
    let patch = patch.as_ref();
    let created = outcome.as_ref().and_then(|o| o.kind.as_deref()) == Some("create");
    let amended = (outcome.as_ref().and_then(|o| o.user_modified) == Some(true)).then(|| {
        let i = &p.input;
        let mut sent = Sent::default();
        let each = i.edits.iter().flatten().map(|e| &e.new_string);
        for text in std::iter::once(&i.new_string).chain(each).flatten() {
            sent.add_part(text);
        }
        if let Some(text) = &i.content {
            sent.add_file(text);
        }
        if let Some(text) = &i.new_source {
            sent.add_cell(text);
        }
        // An edit names the text it takes out; anything else that went is
        // yours. A file written whole takes out all it doesn't send.
        if matches!(p.name.as_str(), "Edit" | "MultiEdit") {
            let mut old = Sent::default();
            let each = i.edits.iter().flatten().map(|e| &e.old_string);
            for text in std::iter::once(&i.old_string).chain(each).flatten() {
                old.add_part(text);
            }
            sent.old = Some(Box::new(old));
        }
        sent
    });
    let edit = match (p.name.as_str(), patch) {
        ("Write", _) if created || patch.is_none_or(Vec::is_empty) => {
            let content = p.input.content.as_deref()?;
            Edit {
                created,
                ..make(Change::Whole, vec![whole(content)], false)
            }
        }
        ("NotebookEdit", _) => {
            let source = p.input.new_source.as_deref()?;
            make(Change::Patch, vec![fragment("", source)], true)
        }
        (_, Some(patch)) => make(Change::Patch, hunks_from_patch(patch), false),
        ("MultiEdit", None) => {
            let hunks = p
                .input
                .edits
                .iter()
                .flatten()
                .map(|e| {
                    fragment(
                        e.old_string.as_deref().unwrap_or(""),
                        e.new_string.as_deref().unwrap_or(""),
                    )
                })
                .collect();
            let swaps = p
                .input
                .edits
                .iter()
                .flatten()
                .map(|e| swap(&e.old_string, &e.new_string, e.replace_all))
                .collect();
            Edit {
                swaps,
                ..make(Change::Patch, hunks, true)
            }
        }
        (_, None) => {
            let old = p.input.old_string.as_deref().unwrap_or("");
            let new = p.input.new_string.as_deref()?;
            let i = &p.input;
            Edit {
                swaps: vec![swap(&i.old_string, &i.new_string, i.replace_all)],
                ..make(Change::Patch, vec![fragment(old, new)], true)
            }
        }
    };
    Some(Edit { amended, ..edit })
}

// The copy of the file before an edit to the file looked up: its hash, and
// its lines unless they are what this transcript's previous edit left,
// which replaying works out without keeping them twice.
fn remember_before(edit: &mut Edit, original: Option<String>, after: &mut HashMap<PathBuf, u64>) {
    match (edit.change, original) {
        (Change::Whole, original) => {
            // The file a write replaced, for what it took out (see `replay`).
            if let Some(original) = original.filter(|_| !edit.created) {
                let lines = lines_of(original.lines(), None);
                let hash = hash_lines(&lines);
                let known = after.get(&edit.file) == Some(&hash);
                edit.before = Some(Before {
                    hash,
                    lines: (!known).then(|| Arc::new(lines)),
                });
            }
            let lines = lines_of(edit.hunks[0].inserted.iter().map(String::as_str), None);
            after.insert(edit.file.clone(), hash_lines(&lines));
        }
        (Change::Patch, Some(original)) if !edit.fragment => {
            let lines = lines_of(original.lines(), None);
            let hash = hash_lines(&lines);
            let mut post = lines.clone();
            let placed = apply(&mut post, &edit.hunks, None);
            let known = after.get(&edit.file) == Some(&hash);
            edit.before = Some(Before {
                hash,
                lines: (!known).then(|| Arc::new(lines)),
            });
            if placed {
                after.insert(edit.file.clone(), hash_lines(&post));
            } else {
                after.remove(&edit.file);
            }
        }
        _ => {
            after.remove(&edit.file);
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ClaudeUser {
    #[serde(rename = "type")]
    kind: Option<String>,
    timestamp: Option<String>,
    #[serde(default)]
    is_meta: bool,
    #[serde(default)]
    is_sidechain: bool,
    #[serde(default)]
    is_compact_summary: bool,
    message: Option<UserMessage>,
}

#[derive(Deserialize)]
struct UserMessage {
    content: Option<Texts>,
}

fn claude_prompt(line: &[u8], prompts: &mut Vec<(i64, String)>) {
    let Ok(r) = serde_json::from_slice::<ClaudeUser>(line) else {
        return;
    };
    if r.kind.as_deref() != Some("user") || r.is_meta || r.is_sidechain || r.is_compact_summary {
        return;
    }
    let Some(Texts(parts)) = r.message.and_then(|m| m.content) else {
        return;
    };
    let text: Vec<String> = parts.iter().filter_map(|p| typed(p)).collect();
    let at = r.timestamp.as_deref().and_then(parse_iso_ms);
    if let (Some(at), Some(text)) = (at, clip(&unpasted(&text.join(" ")))) {
        prompts.push((at, text));
    }
}

// A shell command Claude ran, until its result.
struct Ran {
    call: String,
    // It runs git to bring in other work.
    git: bool,
    at: Option<i64>,
}

fn bash_calls(line: &[u8], commands: &mut VecDeque<Ran>) {
    let Ok(call) = serde_json::from_slice::<ClaudeCall>(line) else {
        return;
    };
    let at = call.at();
    let Some(Blocks(parts)) = call.message.and_then(|m| m.content) else {
        return;
    };
    for part in parts {
        if let (Some("tool_use"), Some("Bash"), Some(id), Some(input)) = (
            part.kind.as_deref(),
            part.name.as_deref(),
            part.id,
            part.input,
        ) {
            let command = input.get("command").and_then(Value::as_str).unwrap_or("");
            commands.push_back(Ran {
                call: id,
                git: carries(command),
                at,
            });
            if commands.len() > COMMANDS {
                commands.pop_front();
            }
        }
    }
}

// `git merge`, `git checkout` and the like change files with lines someone
// else wrote.
fn carries(command: &str) -> bool {
    const BRINGS: [&str; 12] = [
        "merge",
        "cherry-pick",
        "rebase",
        "pull",
        "checkout",
        "switch",
        "restore",
        "reset",
        "stash",
        "am",
        "apply",
        "revert",
    ];
    let words: Vec<&str> = command
        .split(|c: char| c.is_whitespace() || ";&|()".contains(c))
        .filter(|w| !w.is_empty())
        .collect();
    words.iter().enumerate().any(|(i, w)| {
        if *w != "git" && !w.ends_with("/git") {
            return false;
        }
        let mut rest = words[i + 1..].iter();
        while let Some(next) = rest.next() {
            match *next {
                // These take a value.
                "-C" | "-c" | "--git-dir" | "--work-tree" => {
                    rest.next();
                }
                option if option.starts_with('-') => {}
                sub => return BRINGS.contains(&sub),
            }
        }
        false
    })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct BashOutcome {
    bash_edit_diff: Option<BashDiff>,
}

#[derive(Deserialize)]
struct BashDiff {
    #[serde(default)]
    files: Vec<BashFile>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct BashFile {
    file_path: Option<String>,
    // Checked as an edit's patch is (patch_of).
    hunks: Option<Value>,
    created: Option<bool>,
}

// What a shell command changed, as Claude logs it beside the command's
// output: each file with its hunks. Kept even when the command failed, since
// the files changed all the same.
fn bash_results(line: &[u8], scope: &Scope, commands: &mut VecDeque<Ran>, out: &mut Vec<Edit>) {
    let Ok(r) = serde_json::from_slice::<ClaudeResult<BashOutcome>>(line) else {
        return;
    };
    let Some(diff) = r.tool_use_result.value.and_then(|o| o.bash_edit_diff) else {
        return;
    };
    let Some(id) = r
        .message
        .and_then(|m| m.content)
        .and_then(|Blocks(parts)| parts.into_iter().find_map(|p| p.tool_use_id))
    else {
        return;
    };
    let ran = commands
        .iter()
        .position(|c| c.call == id)
        .and_then(|i| commands.remove(i));
    // A command kennel didn't see may have been git's: its lines are not
    // claimed for the session.
    let carried = ran.as_ref().is_none_or(|c| c.git);
    let Some(at) = r
        .timestamp
        .as_deref()
        .and_then(parse_iso_ms)
        .or(ran.and_then(|c| c.at))
    else {
        return;
    };
    for (n, f) in diff.files.into_iter().enumerate() {
        let Some(file) = f.file_path.as_deref().and_then(|p| absolute(p, None)) else {
            continue;
        };
        let Some((top, rel)) = scope.place(&file) else {
            continue;
        };
        let Some(patch) = f.hunks.as_ref().map_or(Some(Vec::new()), patch_of) else {
            continue;
        };
        let (change, hunks) = if f.created == Some(true) {
            let inserted = patch
                .iter()
                .flat_map(|h| h.lines.iter())
                .filter_map(|l| l.strip_prefix('+').map(String::from))
                .collect();
            let all = Hunk {
                at: Some(0),
                inserted,
                ..Hunk::default()
            };
            (Change::Whole, vec![all])
        } else {
            (Change::Patch, hunks_from_patch(&patch))
        };
        out.push(Edit {
            session: 0,
            at,
            file,
            top,
            rel,
            change,
            hunks,
            prompt: None,
            call: format!("{id}#{n}"),
            fragment: false,
            swaps: Vec::new(),
            shell: true,
            carried,
            created: change == Change::Whole,
            amended: None,
            moved_to: None,
            transcript: 0,
            asked: at,
            spot: None,
            before: None,
            older: Vec::new(),
        });
    }
}

// --- Codex ---

struct CodexFind {
    user: Finder<'static>,
    turn: Finder<'static>,
    end: Finder<'static>,
    begin: Finder<'static>,
    output: Finder<'static>,
    meta: Finder<'static>,
    sealed: Finder<'static>,
}

impl CodexFind {
    fn new() -> CodexFind {
        CodexFind {
            meta: Finder::new(br#""session_meta""#),
            user: Finder::new(br#""user_message""#),
            turn: Finder::new(br#""turn_context""#),
            end: Finder::new(br#""patch_apply_end""#),
            begin: Finder::new(b"*** Begin Patch"),
            output: Finder::new(br#"_call_output""#),
            // Unquoted: inside a message's text it is written escaped.
            sealed: Finder::new(b"encrypted_content"),
        }
    }
}

struct CodexReader {
    cwd: PathBuf,
    find: CodexFind,
    read: Read,
    // Patches sent, by call, until their outcome comes.
    pending: HashMap<String, Vec<Edit>>,
    // Patches that worked by their output; kept unless a patch_apply_end
    // event, which says exactly what changed, covers the same call.
    worked: Vec<(String, Vec<Edit>)>,
    ended: HashSet<String>,
    // The calls counted as read in the tally, so a patch's call and its
    // outcome count once between them.
    counted: HashSet<String>,
    // The time of the latest record, for one written without its own.
    latest: Option<i64>,
}

impl CodexReader {
    fn line(&mut self, line: &[u8], scope: &Scope) {
        // Codex writes the time first, so this finds it at once.
        let at = stamp(line).or(self.latest);
        self.latest = at;
        let find = &self.find;
        if find.meta.find(line).is_some()
            && let Some(version) = formats::version_in(line, formats::CODEX_KEY)
        {
            self.read.version = Some(version);
        }
        let ends = find.end.find(line).is_some();
        let applied = ends
            .then(|| codex_applied(line, &self.cwd, scope, at))
            .flatten();
        // A patch counts once, whether kennel read its call, its outcome or
        // both; an outcome it can't read makes the call it ends one kennel
        // couldn't read either.
        if ends {
            let tally = &mut self.read.tally;
            match &applied {
                Some((call, _)) if self.counted.insert(call.clone()) => {
                    tally.known += 1;
                }
                Some(_) => {}
                None if patch_end(line) => {
                    if let Some(call) = loose_call_id(line)
                        && self.counted.remove(&call)
                    {
                        tally.known = tally.known.saturating_sub(1);
                    }
                    tally.unknown += 1;
                }
                None => {}
            }
        }
        // Each look is only a guess at what the line is; one whose record
        // turns out to be something else goes on to the next.
        if let Some((call, edits)) = applied {
            self.ended.insert(call);
            self.read.edits.extend(edits);
        } else if find.begin.find(line).is_some()
            && let Some((call, edits)) = codex_call(line, &self.cwd, scope, at)
        {
            if self.counted.insert(call.clone()) {
                self.read.tally.known += 1;
            }
            self.pending.insert(call, edits);
        } else if find.output.find(line).is_some() && !self.pending.is_empty() {
            if let Ok(r) = serde_json::from_slice::<CodexLine>(line)
                && r.kind == "response_item"
                && let Some(call) = r.payload.call_id
                && let Some(edits) = self.pending.remove(&call)
                && r.payload.output.as_ref().is_some_and(patch_worked)
            {
                self.worked.push((call, edits));
            }
        } else if find.turn.find(line).is_some() {
            if let Ok(r) = serde_json::from_slice::<CodexLine>(line)
                && r.kind == "turn_context"
                && let Some(dir) = r.payload.cwd
            {
                self.cwd = PathBuf::from(dir);
            }
        } else if find.sealed.find(line).is_some() && codex_untold(line) {
            if let Some(at) = at {
                self.read.untold.push(at);
            }
        } else if find.user.find(line).is_some()
            && let Ok(r) = serde_json::from_slice::<CodexLine>(line)
            && r.kind == "event_msg"
            && r.payload.kind.as_deref() == Some("user_message")
            && let (Some(at), Some(text)) = (
                r.timestamp.as_deref().and_then(parse_iso_ms),
                r.payload
                    .message
                    .as_deref()
                    .and_then(|m| clip(&unpasted(m))),
            )
        {
            // Read whole: a token cut to a prompt's length reads as words.
            let sealed = (r.payload.message.as_deref()).is_some_and(crate::text::encrypted);
            match sealed {
                true => self.read.untold.push(at),
                false => self.read.prompts.push((at, text)),
            }
        }
    }

    fn read(&self) -> Read {
        let mut read = self.read.clone();
        for (call, edits) in &self.worked {
            if !self.ended.contains(call) {
                read.edits.extend(edits.iter().cloned());
            }
        }
        read.edits.sort_by_key(|e| e.at);
        read
    }
}

#[derive(Deserialize)]
struct CodexLine {
    #[serde(rename = "type")]
    kind: String,
    timestamp: Option<String>,
    payload: CodexPayload,
}

// Whether a record is a message from another of codex's agents that kennel
// can't read: an `agent_message` item with a part of `encrypted_content`,
// as a sub-agent's task comes in, or a message whose text is the message
// between agents written out with its `encrypted_content`, as an agent's
// answer comes back to the one that started it.
fn codex_untold(line: &[u8]) -> bool {
    let Ok(v) = serde_json::from_slice::<Value>(line) else {
        return false;
    };
    if v.get("type").and_then(Value::as_str) != Some("response_item") {
        return false;
    }
    let parts = v.pointer("/payload/content").and_then(Value::as_array);
    let parts = parts.map(Vec::as_slice).unwrap_or_default();
    match v.pointer("/payload/type").and_then(Value::as_str) {
        Some("agent_message") => parts
            .iter()
            .any(|part| part.get("type").and_then(Value::as_str) == Some("encrypted_content")),
        Some("message") => parts.iter().any(|part| {
            part.get("text")
                .and_then(Value::as_str)
                .is_some_and(crate::text::encrypted)
        }),
        _ => false,
    }
}

#[derive(Deserialize)]
struct CodexPayload {
    #[serde(rename = "type")]
    kind: Option<String>,
    message: Option<String>,
    cwd: Option<String>,
    call_id: Option<String>,
    name: Option<String>,
    input: Option<String>,
    arguments: Option<String>,
    output: Option<Value>,
    success: Option<bool>,
    changes: Option<HashMap<String, Value>>,
    // A local shell call's command.
    action: Option<Value>,
}

#[derive(Deserialize)]
struct CodexChange {
    content: Option<String>,
    unified_diff: Option<String>,
    move_path: Option<String>,
}

// One file of a patch_apply_end event, in either shape Codex has written:
// `{"type": "update", "unified_diff": ...}`, or `{"update": {...}}` in
// older ones. None for any other.
fn codex_change(change: &Value) -> Option<(&str, CodexChange)> {
    let (kind, fields) = match change.get("type").and_then(Value::as_str) {
        Some(kind) => (kind, change),
        None => {
            let only = change.as_object().filter(|o| o.len() == 1)?;
            let (kind, fields) = only.iter().next()?;
            (kind.as_str(), fields)
        }
    };
    if !["add", "delete", "update"].contains(&kind) {
        return None;
    }
    Some((kind, CodexChange::deserialize(fields).ok()?))
}

#[derive(Deserialize)]
struct CodexArgs {
    input: Option<String>,
    cmd: Option<String>,
    command: Option<Value>,
    // The folder a shell command ran in, which its patch's paths are in.
    workdir: Option<String>,
}

// A patch_apply_end event: what a patch changed, file by file, with line
// numbers. Failed ones change nothing. None when the event is in a shape
// kennel doesn't know (no success, a change of an unknown kind), so that
// the patch the call sent counts instead.
fn codex_applied(
    line: &[u8],
    cwd: &Path,
    scope: &Scope,
    at: Option<i64>,
) -> Option<(String, Vec<Edit>)> {
    let r = serde_json::from_slice::<CodexLine>(line).ok()?;
    if r.kind != "event_msg" || r.payload.kind.as_deref() != Some("patch_apply_end") {
        return None;
    }
    let call = r.payload.call_id?;
    let at = r.timestamp.as_deref().and_then(parse_iso_ms).or(at)?;
    if !r.payload.success? {
        return Some((call, Vec::new()));
    }
    let mut changes: Vec<(String, Value)> = r.payload.changes?.into_iter().collect();
    changes.sort_by(|a, b| a.0.cmp(&b.0));
    let mut files = Vec::new();
    for (path, change) in &changes {
        let (kind, change) = codex_change(change)?;
        let patch = match kind {
            "add" => FilePatch {
                path: path.clone(),
                change: Change::Whole,
                hunks: vec![whole(change.content.as_deref().unwrap_or(""))],
                moved_to: None,
            },
            "delete" => FilePatch {
                path: path.clone(),
                change: Change::Deleted,
                hunks: Vec::new(),
                moved_to: None,
            },
            _ => {
                let hunks = hunks_from_unified(change.unified_diff.as_deref()?);
                match change.move_path {
                    Some(to) => {
                        files.push(FilePatch {
                            path: path.clone(),
                            change: Change::Deleted,
                            hunks: Vec::new(),
                            moved_to: Some(to.clone()),
                        });
                        FilePatch {
                            path: to,
                            change: Change::Patch,
                            hunks,
                            moved_to: None,
                        }
                    }
                    None => FilePatch {
                        path: path.clone(),
                        change: Change::Patch,
                        hunks,
                        moved_to: None,
                    },
                }
            }
        };
        files.push(patch);
    }
    Some((call.clone(), codex_edits(&call, files, cwd, scope, at)))
}

// Whether a line codex_applied could not read is a patch_apply_end event
// all the same: one in a shape kennel doesn't know. The word unquoted is
// only ever a field's name or value, so a line that isn't JSON kennel can
// read at all counts too.
fn patch_end(line: &[u8]) -> bool {
    match serde_json::from_slice::<CodexLine>(line) {
        Ok(r) => r.kind == "event_msg" && r.payload.kind.as_deref() == Some("patch_apply_end"),
        Err(_) => true,
    }
}

// The call a record in a shape kennel doesn't know names, if it still
// reads as JSON with the call where Codex has always put it.
fn loose_call_id(line: &[u8]) -> Option<String> {
    let v: Value = serde_json::from_slice(line).ok()?;
    Some(v.pointer("/payload/call_id")?.as_str()?.to_string())
}

// A patch sent as a tool call: apply_patch itself, or a shell command that
// runs it with the patch after it.
fn codex_call(
    line: &[u8],
    cwd: &Path,
    scope: &Scope,
    at: Option<i64>,
) -> Option<(String, Vec<Edit>)> {
    let r = serde_json::from_slice::<CodexLine>(line).ok()?;
    if r.kind != "response_item" {
        return None;
    }
    let p = r.payload;
    let name = p.name.as_deref();
    let words = |command: Value| match command {
        Value::String(cmd) => Some(cmd),
        Value::Array(words) => Some(
            words
                .iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join("\n"),
        ),
        _ => None,
    };
    let (patch, workdir) = match p.kind.as_deref() {
        // Another tool's input that holds a patch is not one applied.
        Some("custom_tool_call") if name.is_none_or(|n| n == "apply_patch") => (p.input?, None),
        Some("function_call") => {
            let args = serde_json::from_str::<CodexArgs>(p.arguments.as_deref()?).ok()?;
            let patch = match (name, args.input, args.cmd, args.command) {
                (Some("apply_patch"), Some(input), _, _) => input,
                (Some(shell), _, cmd, command) if SHELLS.contains(&shell) => {
                    cmd.or_else(|| command.and_then(words))?
                }
                _ => return None,
            };
            (patch, args.workdir)
        }
        Some("local_shell_call") => {
            let action = p.action?;
            let dir = action.get("working_directory").and_then(Value::as_str);
            (
                words(action.get("command")?.clone())?,
                dir.map(String::from),
            )
        }
        _ => return None,
    };
    let call = p.call_id?;
    let at = r.timestamp.as_deref().and_then(parse_iso_ms).or(at)?;
    // Codex runs the command in its folder, so the patch's paths are there.
    let dir = workdir.and_then(|d| absolute(&d, Some(cwd)));
    let edits = codex_edits(
        &call,
        parse_patch(&patch),
        dir.as_deref().unwrap_or(cwd),
        scope,
        at,
    );
    Some((call, edits))
}

// A patch's files as edits, those inside the project.
fn codex_edits(call: &str, files: Vec<FilePatch>, cwd: &Path, scope: &Scope, at: i64) -> Vec<Edit> {
    let mut edits = Vec::new();
    for (n, f) in files.into_iter().enumerate() {
        let call = format!("{call}#{n}");
        let Some(mut edit) = codex_edit(&call, &f.path, cwd, scope, at, f.change, f.hunks) else {
            continue;
        };
        // Moved out of the checkout, its history ends here.
        edit.moved_to = f
            .moved_to
            .and_then(|to| absolute(&to, Some(cwd)))
            .and_then(|to| scope.place(&to))
            .filter(|(top, _)| *top == edit.top)
            .map(|(_, rel)| rel);
        edits.push(edit);
    }
    edits
}

fn codex_edit(
    call: &str,
    file: &str,
    cwd: &Path,
    scope: &Scope,
    at: i64,
    change: Change,
    hunks: Vec<Hunk>,
) -> Option<Edit> {
    let file = absolute(file, Some(cwd))?;
    let (top, rel) = scope.place(&file)?;
    Some(Edit {
        session: 0,
        at,
        file,
        top,
        rel,
        change,
        hunks,
        prompt: None,
        call: call.to_string(),
        fragment: false,
        swaps: Vec::new(),
        shell: false,
        carried: false,
        // Codex writes a whole file only when it adds one.
        created: change == Change::Whole,
        amended: None,
        moved_to: None,
        transcript: 0,
        asked: at,
        spot: None,
        before: None,
        older: Vec::new(),
    })
}

// apply_patch says "Success. Updated the following files" when it worked,
// inside a JSON envelope or a shell's output.
fn patch_worked(output: &Value) -> bool {
    let text = match output {
        Value::String(text) => text.as_str(),
        other => other.get("output").and_then(Value::as_str).unwrap_or(""),
    };
    text.contains("Success. Updated the following files")
}

// Codex's patch format: `*** Update File: PATH` and its hunks after `@@`
// lines, each line marked with a space, - or +, `*** Add File: PATH` with
// every line marked +, `*** Delete File: PATH`, and `*** Move to: PATH`
// after an update that renames. No line numbers.
fn parse_patch(text: &str) -> Vec<FilePatch> {
    let Some(start) = text.find("*** Begin Patch") else {
        return Vec::new();
    };
    let mut files: Vec<FilePatch> = Vec::new();
    let mut run = Hunk::default();
    // The unchanged lines of the chunk being read, above its first run.
    let mut context: Vec<String> = Vec::new();
    // What the next run seeks first: the text of each `@@` line since the
    // run before, and the lines of each chunk since then with no run.
    let mut anchors: Vec<Vec<String>> = Vec::new();
    // Where the runs of the chunk being read start in its file's hunks.
    // apply_patch finds a chunk by all its lines that are in the file
    // before it, so the first run keeps the ones above and below it.
    let mut chunk = 0;
    // The unchanged lines since the run before, in the same chunk: a later
    // run is that many lines below where the one before it ended.
    let mut gap = 0;
    let close = |run: &mut Hunk,
                 files: &mut Vec<FilePatch>,
                 context: &mut Vec<String>,
                 chunk: usize,
                 gap: &mut usize| {
        if run.removed.is_empty() && run.inserted.is_empty() {
            return;
        }
        let mut done = std::mem::take(run);
        let Some(last) = files.last_mut() else {
            return;
        };
        match last.change {
            Change::Patch => {
                if last.hunks.len() == chunk {
                    done.above = std::mem::take(context);
                } else {
                    done.after = Some(*gap);
                }
                *gap = 0;
                last.hunks.push(done);
            }
            Change::Whole => last.hunks[0].inserted.extend(done.inserted),
            Change::Deleted => {}
        }
    };
    let next_chunk = |files: &Vec<FilePatch>| files.last().map_or(0, |f| f.hunks.len());
    for line in text[start..].lines() {
        if let Some(rest) = line.strip_prefix("*** ") {
            if rest.starts_with("Begin Patch") {
                continue;
            }
            close(&mut run, &mut files, &mut context, chunk, &mut gap);
            if rest.starts_with("End of File") {
                // The chunk ends where the file does.
                for h in closed(&mut files, chunk) {
                    h.at_end = true;
                }
            }
            context.clear();
            anchors.clear();
            let file = |path: &str, change, hunks| FilePatch {
                path: path.trim().into(),
                change,
                hunks,
                moved_to: None,
            };
            if let Some(path) = rest.strip_prefix("Add File: ") {
                let all = Hunk {
                    at: Some(0),
                    ..Hunk::default()
                };
                files.push(file(path, Change::Whole, vec![all]));
            } else if let Some(path) = rest.strip_prefix("Update File: ") {
                files.push(file(path, Change::Patch, Vec::new()));
            } else if let Some(path) = rest.strip_prefix("Delete File: ") {
                files.push(file(path, Change::Deleted, Vec::new()));
            } else if let Some(path) = rest.strip_prefix("Move to: ") {
                // Only an update moves a file; anywhere else the patch is
                // not one Codex would have applied.
                let to: String = path.trim().into();
                match files.pop() {
                    Some(old) if old.change == Change::Patch => {
                        files.push(FilePatch {
                            moved_to: Some(to.clone()),
                            ..file(&old.path, Change::Deleted, Vec::new())
                        });
                        files.push(FilePatch { path: to, ..old });
                    }
                    _ => return Vec::new(),
                }
            } else if rest.starts_with("End Patch") {
                break;
            }
            chunk = next_chunk(&files);
            continue;
        }
        if let Some(anchor) = line.strip_prefix("@@") {
            close(&mut run, &mut files, &mut context, chunk, &mut gap);
            // A chunk that changes nothing still moves where apply_patch
            // looks for the next one.
            if !context.is_empty() && next_chunk(&files) == chunk {
                anchors.push(std::mem::take(&mut context));
            }
            context.clear();
            chunk = next_chunk(&files);
            if !anchor.trim().is_empty() {
                anchors.push(vec![anchor.trim().to_string()]);
            }
            continue;
        }
        // An empty line in an update is an empty line of the file, as
        // apply_patch reads it, though the space that marks it is missing.
        let in_update = files.last().is_some_and(|f| f.change == Change::Patch);
        let (mark, body) = match line.chars().next() {
            Some(mark) => (mark, line[mark.len_utf8()..].to_string()),
            None if in_update => (' ', String::new()),
            None => continue,
        };
        if matches!(mark, '+' | '-') && run.seek.is_none() {
            run.seek = Some(std::mem::take(&mut anchors));
        }
        match mark {
            '+' => run.inserted.push(body),
            '-' => {
                if !run.inserted.is_empty() {
                    close(&mut run, &mut files, &mut context, chunk, &mut gap);
                    run.seek = Some(Vec::new());
                }
                below(&mut files, chunk, &body);
                run.removed.push(body);
            }
            ' ' => {
                close(&mut run, &mut files, &mut context, chunk, &mut gap);
                below(&mut files, chunk, &body);
                if next_chunk(&files) == chunk {
                    context.push(body);
                }
                gap += 1;
            }
            _ => {}
        }
    }
    close(&mut run, &mut files, &mut context, chunk, &mut gap);
    files
}

// The runs of the chunk from `chunk` closed so far, which a line read now
// is below.
fn closed(files: &mut [FilePatch], chunk: usize) -> &mut [Hunk] {
    match files.last_mut() {
        Some(f) if f.change == Change::Patch => f.hunks.get_mut(chunk..).unwrap_or_default(),
        _ => &mut [],
    }
}

// A line of the file below the first run of the chunk from `chunk`, once
// that run is closed.
fn below(files: &mut [FilePatch], chunk: usize, line: &str) {
    if let Some(h) = closed(files, chunk).first_mut() {
        h.below.push(line.to_string());
    }
}

// One file's part of a Codex patch.
#[derive(Debug)]
struct FilePatch {
    path: String,
    change: Change,
    hunks: Vec<Hunk>,
    // On the deletion a move makes: where the file went.
    moved_to: Option<String>,
}

// A unified diff, as in Codex's patch_apply_end events.
fn hunks_from_unified(diff: &str) -> Vec<Hunk> {
    let mut out = Vec::new();
    let mut lines: Vec<String> = Vec::new();
    let mut start = None;
    for line in diff.lines() {
        if let Some(rest) = line.strip_prefix("@@ -") {
            if let Some((old_start, old_lines)) = start.take() {
                out.extend(runs(old_start, old_lines, &lines));
            }
            lines.clear();
            let old = rest.split_whitespace().next().unwrap_or("");
            let (first, count) = old.split_once(',').unwrap_or((old, "1"));
            start = Some((first.parse().unwrap_or(1), count.parse().unwrap_or(1)));
        } else if start.is_some() {
            // Inside a hunk, `---` and `+++` are lines taken out or put in
            // (a `-- comment`, `++i;`); the file headers come before the
            // first `@@`.
            lines.push(line.to_string());
        }
    }
    if let Some((old_start, old_lines)) = start {
        out.extend(runs(old_start, old_lines, &lines));
    }
    out
}

fn hunks_from_patch(patch: &[PatchHunk]) -> Vec<Hunk> {
    patch
        .iter()
        .flat_map(|h| runs(h.old_start, h.old_lines, &h.lines))
        .collect()
}

// A hunk's lines (marked with a space, - or +) as the runs of changed lines
// in it, each with its place in the file before. A hunk with no old lines
// goes after line `old_start`, as in a unified diff.
fn runs(old_start: usize, old_lines: usize, lines: &[String]) -> Vec<Hunk> {
    let mut at = if old_lines == 0 {
        old_start
    } else {
        old_start.saturating_sub(1)
    };
    let mut out = Vec::new();
    let mut run = Hunk::default();
    let mut last = ' ';
    for line in lines {
        let Some(mark) = line.chars().next() else {
            continue;
        };
        let body = line[mark.len_utf8()..].to_string();
        let before = std::mem::replace(&mut last, mark);
        match mark {
            '-' | '+' => {
                if run.at.is_none() {
                    run.at = Some(at);
                }
                if mark == '-' {
                    run.removed.push(body);
                    // A line number no file has stays out of reach,
                    // never wraps.
                    at = at.saturating_add(1);
                } else {
                    run.inserted.push(body);
                }
            }
            ' ' => {
                if run.at.is_some() {
                    out.push(std::mem::take(&mut run));
                }
                at = at.saturating_add(1);
            }
            // "\ No newline at end of file", about the line just above.
            _ => run.removed_bare |= before == '-',
        }
    }
    if run.at.is_some() {
        out.push(run);
    }
    out
}

fn whole(content: &str) -> Hunk {
    Hunk {
        at: Some(0),
        inserted: content.lines().map(String::from).collect(),
        ..Hunk::default()
    }
}

fn fragment(old: &str, new: &str) -> Hunk {
    Hunk {
        at: None,
        above: Vec::new(),
        removed: old.lines().map(String::from).collect(),
        inserted: new.lines().map(String::from).collect(),
        ..Hunk::default()
    }
}

// --- Where each line came from ---

// With `track`, this checkout's own replay also follows what each edit
// took out (see `gones`), so one replay answers both.
fn origins(
    edits: &[Edit],
    views: &[View],
    top: &Path,
    current: &[Line],
    mut track: Option<&mut Tracker>,
) -> Vec<Origin> {
    let mut result = vec![Origin::NONE; current.len()];
    // Each checkout's edits replay on their own: worktrees hold different
    // copies of the file until they are merged. This checkout's first.
    let mut tops: Vec<&Path> = Vec::new();
    for e in edits {
        if !tops.contains(&e.top.as_path()) {
            tops.push(&e.top);
        }
    }
    tops.sort_by_key(|t| *t != top);
    let mut unplaced: Vec<usize> = Vec::new();
    // Lines this checkout's own replay explains, which nothing replaces.
    let mut settled = vec![false; current.len()];
    let mut groups: Vec<(&Path, Vec<(i64, Step)>)> = tops
        .into_iter()
        .map(|t| {
            let mut steps: Vec<(i64, Step)> = (0..edits.len())
                .filter(|&i| edits[i].top == t)
                .map(|i| (edits[i].at, Step::Edit(i)))
                .chain(
                    views
                        .iter()
                        .filter(|v| v.top == t)
                        .map(|v| (v.at, Step::View(v))),
                )
                .collect();
            steps.sort_by_key(|(at, _)| *at);
            (t, steps)
        })
        .collect();
    // This checkout first, then the others in the order they started: a
    // worktree starts as a copy of the clone, so one whose transcripts hold
    // no copy of the file starts from the newest copy replayed before it
    // that its first edit fits.
    groups.sort_by_key(|(t, steps)| (*t != top, steps.first().map(|s| s.0)));
    let mut known: Vec<(i64, Vec<Line>)> = Vec::new();
    for (t, steps) in groups {
        let own = t == top;
        let tracked = track.as_deref_mut().filter(|_| own);
        let tracking = tracked.is_some();
        let replayed = replay(edits, &steps, &known, tracked);
        if tracking && let Some(track) = track.as_deref_mut() {
            match &replayed.state {
                Some(state) => track.moved(state, current),
                None => track.taken.clear(),
            }
        }
        known.extend(replayed.copies);
        known.sort_by_key(|(at, _)| *at);
        thin(&mut known);
        unplaced.extend(replayed.unplaced);
        let Some(state) = replayed.state else {
            continue;
        };
        for (j, by, exact, rough) in aligned(current, &state) {
            if settled[j] {
                continue;
            }
            let o = &mut result[j];
            let Some(by) = by else {
                if o.edit.is_none() {
                    o.rough |= rough;
                }
                continue;
            };
            // From another checkout, merged in: the newest edit to have
            // written the line wins.
            if own || o.edit.is_none_or(|old| edits[by].at > edits[old].at) {
                let e = &edits[by];
                *o = if !proposed(e, &current[j].text) {
                    Origin {
                        rough,
                        ..Origin::NONE
                    }
                } else if exact && !rough && e.amended.is_none() {
                    Origin {
                        edit: Some(by),
                        confidence: Confidence::Exact,
                        rough,
                    }
                } else {
                    Origin {
                        edit: Some(by),
                        confidence: Confidence::Likely,
                        rough,
                    }
                };
                settled[j] = own;
            }
        }
    }
    match_inserted(edits, &unplaced, current, &mut result);
    result
}

struct Replayed {
    state: Option<Vec<Line>>,
    unplaced: Vec<usize>,
    // The file after each step, with when.
    copies: Vec<(i64, Vec<Line>)>,
}

enum Step<'a> {
    Edit(usize),
    View(&'a View),
}

// Copies of the file kept from earlier replays, at most: enough to find the
// one a worktree started from, without keeping every step of a long file's
// history.
const KNOWN: usize = 256;
// Copies kept from one checkout's replay, at most, spread over its steps.
const COPIES: usize = 64;
// Earlier copies tried for an edit with no copy of its own, newest first.
const BORROWS: usize = 64;

// Every other copy goes, oldest first, once there are too many.
fn thin(known: &mut Vec<(i64, Vec<Line>)>) {
    while known.len() > KNOWN {
        let mut n = 0;
        known.retain(|_| {
            n += 1;
            n % 2 == 0
        });
    }
}

// The newest copy from before `at` that `fits` changes as the edit asks,
// changed.
fn borrow(
    known: &[(i64, Vec<Line>)],
    at: i64,
    fits: impl Fn(&mut Vec<Line>) -> bool,
) -> Option<Vec<Line>> {
    known
        .iter()
        .rev()
        .filter(|(when, _)| *when <= at)
        .take(BORROWS)
        .find_map(|(_, copy)| {
            let mut copy = copy.clone();
            fits(&mut copy).then_some(copy)
        })
}

// With `track`, also follows the lines each edit took out to where they
// would be after every later step (see `gones`).
fn replay(
    edits: &[Edit],
    steps: &[(i64, Step)],
    known: &[(i64, Vec<Line>)],
    mut track: Option<&mut Tracker>,
) -> Replayed {
    let mut state: Option<Vec<Line>> = None;
    // Each transcript's copy of the file right after its last edit, which
    // is the copy before its next one unless the transcript says otherwise.
    let mut chains: HashMap<usize, Vec<Line>> = HashMap::new();
    let mut unplaced = Vec::new();
    let mut copies = Vec::new();
    let mut last: Option<i64> = None;
    let every = steps.len().div_ceil(COPIES).max(1);
    for (n, (at, step)) in steps.iter().enumerate() {
        if let (Some(last), Some(s), 0) = (last, &state, n % every) {
            copies.push((last, s.clone()));
        }
        last = Some(*at);
        // The copy before this step, and the one the edit was put in on
        // when that was this replay's own: what it took out is only known
        // then, not on a borrowed copy. A patch's is kept below, only when
        // its own copy of the file is not the replay's: otherwise it is the
        // copy the patch went in on, and copying it on every step of a long
        // file's history would add up.
        let patch = matches!(step, Step::Edit(i) if edits[*i].change == Change::Patch && !edits[*i].fragment);
        let mut before = track
            .as_ref()
            .filter(|_| !patch)
            .and_then(|_| state.clone());
        let mut base: Option<Vec<Line>> = None;
        let mut guessed = false;
        let i = match step {
            Step::Edit(i) => *i,
            // The file as the agent read it: what it is, whoever changed it.
            Step::View(view) => {
                let seen = view.lines.as_ref().clone();
                let synced = match state.take() {
                    Some(old) => carry(&old, seen),
                    None => seen,
                };
                chains.insert(view.transcript, synced.clone());
                state = Some(synced);
                if let Some(track) = track.as_deref_mut() {
                    track.step(edits, before, None, state.as_deref());
                }
                continue;
            }
        };
        let e = &edits[i];
        let tracking = track.is_some();
        match e.change {
            Change::Deleted => state = None,
            Change::Whole => {
                // What a write took out is what the file it replaced had,
                // as Claude recorded it, not what this replay's copy has:
                // that may still hold lines you deleted by hand. Without
                // that copy, the replay's is only a guess.
                let own = e
                    .before
                    .as_ref()
                    .filter(|_| tracking)
                    .and_then(|own| match &own.lines {
                        Some(lines) => Some(lines.as_ref().clone()),
                        None => (chains.get(&e.transcript))
                            .filter(|c| hash_lines(c) == own.hash)
                            .cloned(),
                    });
                guessed = own.is_none() && !e.created;
                base = own.or_else(|| before.clone());
                let new = lines_of(
                    e.hunks
                        .iter()
                        .flat_map(|h| h.inserted.iter().map(String::as_str)),
                    (!e.carried).then_some(i),
                );
                let new = match state.take() {
                    Some(old) => carry(&old, new),
                    None => new,
                };
                chains.insert(e.transcript, new.clone());
                state = Some(new);
            }
            Change::Patch if e.fragment => {
                // Claude makes an edit only when its old text is in the
                // file once, so on a copy known to be right it lands
                // exactly where it did.
                let mut placed =
                    !e.swaps.is_empty() && state.as_mut().is_some_and(|s| swap_in(s, &e.swaps, i));
                if placed {
                    base = before.clone();
                }
                if !placed
                    && !e.swaps.is_empty()
                    && let Some(copy) = borrow(known, *at, |c| swap_in(c, &e.swaps, i))
                {
                    state = Some(match state.take() {
                        Some(old) => merge(&old, copy),
                        None => copy,
                    });
                    placed = true;
                }
                if placed {
                    if let Some(s) = &state {
                        chains.insert(e.transcript, s.clone());
                    }
                } else {
                    unplaced.push(i);
                }
            }
            Change::Patch => {
                if let Some(own) = &e.before {
                    let in_sync = state.as_ref().is_some_and(|s| hash_lines(s) == own.hash);
                    let base = match &own.lines {
                        Some(lines) => Some(lines.as_ref().clone()),
                        None => chains.get(&e.transcript).cloned(),
                    };
                    if !in_sync && let Some(base) = base {
                        if tracking {
                            before = state.clone();
                        }
                        state = Some(match state.take() {
                            Some(old) => carry(&old, base),
                            None => base,
                        });
                    }
                }
                // A shell command's lines that only moved or were
                // reformatted keep who wrote them, and git's are not its.
                // On a borrowed copy as much as on this one.
                let by = (!e.carried).then_some(i);
                let change = |s: &mut Vec<Line>| {
                    let old = e.shell.then(|| s.clone());
                    let placed = apply(s, &e.hunks, by);
                    if placed && let Some(old) = old {
                        *s = carry(&old, std::mem::take(s));
                    }
                    placed
                };
                let rebased = tracking.then(|| state.clone()).flatten();
                let mut placed = state.as_mut().is_some_and(change);
                if placed {
                    base = rebased;
                } else if before.is_none() {
                    // Not on this copy: what changes it is only followed.
                    before = rebased;
                }
                if !placed
                    && e.before.is_none()
                    && !e.carried
                    && let Some(copy) = borrow(known, *at, change)
                {
                    state = Some(match state.take() {
                        Some(old) => merge(&old, copy),
                        None => copy,
                    });
                    placed = true;
                }
                if !placed {
                    unplaced.push(i);
                }
                if let (Some(_), Some(s)) = (&e.before, &state) {
                    chains.insert(e.transcript, s.clone());
                }
            }
        }
        if let Some(track) = track.as_deref_mut() {
            let edited = base.map(|base| (i, base, guessed));
            track.step(edits, before, edited, state.as_deref());
        }
    }
    if let (Some((at, _)), Some(s)) = (steps.last(), &state) {
        copies.push((*at, s.clone()));
    }
    Replayed {
        state,
        unplaced,
        copies,
    }
}

// A borrowed copy, with what this checkout's own replay knew about the
// lines the two share.
fn merge(old: &[Line], mut new: Vec<Line>) -> Vec<Line> {
    for (i, j, guessed) in same(old, &new).pairs {
        if old[i].by.is_some() {
            new[j].by = old[i].by;
            new[j].rough = old[i].rough || guessed;
        }
    }
    new
}

// Replaces each swap's old text with its new text in the file, as the agent
// asked; the lines that changed are the edit's. False when an old text is
// not there (the copy is wrong, or someone changed the file first), and
// then nothing changes.
fn swap_in(lines: &mut Vec<Line>, swaps: &[Swap], by: usize) -> bool {
    let mut text = lines
        .iter()
        .map(|l| l.text.as_ref())
        .collect::<Vec<_>>()
        .join("\n");
    for s in swaps {
        if s.old.is_empty() {
            return false;
        }
        if s.all {
            if !text.contains(&s.old) {
                return false;
            }
            text = text.replace(&s.old, &s.new);
        } else {
            let Some(at) = text.find(&s.old) else {
                return false;
            };
            text.replace_range(at..at + s.old.len(), &s.new);
        }
    }
    let new = lines_of(text.split('\n'), Some(by));
    *lines = carry(lines, new);
    true
}

// Puts each hunk in, bottom up so the places of the ones above hold. A hunk
// whose removed lines are not where it says is looked for by its context.
// False when one could not be placed at all, and then nothing changes: half
// an edit on a copy that isn't the one it was made on would leave lines it
// took out beside the ones it put in.
fn apply(lines: &mut Vec<Line>, hunks: &[Hunk], by: Option<usize>) -> bool {
    if hunks.iter().any(|h| h.seek.is_some()) {
        return apply_chunks(lines, hunks, by);
    }
    let mut order: Vec<&Hunk> = hunks.iter().collect();
    order.sort_by_key(|h| std::cmp::Reverse(h.at));
    let mut done = lines.clone();
    for h in order {
        let lines = &mut done;
        let removed = keys(&h.removed);
        let fits = |at: usize| {
            at + removed.len() <= lines.len()
                && lines[at..at + removed.len()]
                    .iter()
                    .map(|l| l.key)
                    .eq(removed.iter().copied())
        };
        let at = match h.at.map(|at| at.min(lines.len())) {
            Some(at) if fits(at) => Some(at),
            hint => find(lines, &keys(&h.above), &removed, hint),
        };
        let Some(at) = at else {
            return false;
        };
        put(lines, at, h, by);
    }
    *lines = done;
    true
}

// Puts `h` in at `at`, where its removed lines are, and says how many lines
// it put in. A line the hunk only reindented keeps who wrote it, as it does
// when Claude's own copy of the file is replayed.
fn put(lines: &mut Vec<Line>, at: usize, h: &Hunk, by: Option<usize>) -> usize {
    let old = at..at + h.removed.len();
    let new = lines_of(h.inserted.iter().map(String::as_str), by);
    let new = carry(&lines[old.clone()], new);
    let n = new.len();
    lines.splice(old, new);
    n
}

// Puts a Codex patch in as apply_patch does. It finds every chunk in the
// file as it was before the patch, top down: below where the chunk before
// it ended, past each line or chunk its `seek` names, the first place all
// the chunk's lines that are in the file already are (only at the very
// end, for one that ends the file). A chunk with no such lines goes at the
// end of the file, above a last empty line. Going top down here instead,
// what is below a chunk once it is in has only moved by the lines it
// added, so looking below where it now ends finds the same place.
//
// False wherever the copy here can't be the one Codex patched (a chunk not
// found, or found above the one before it, which apply_patch would not
// have put in cleanly): a wrong place would be read as exact.
fn apply_chunks(lines: &mut Vec<Line>, hunks: &[Hunk], by: Option<usize>) -> bool {
    let mut done = lines.clone();
    // Where the next chunk is looked for from, and where the last one put
    // in ends.
    let mut from = 0;
    let mut reach = 0;
    let mut added: Vec<Line> = Vec::new();
    let mut rest = hunks;
    while let Some((first, more)) = rest.split_first() {
        let n = more.iter().take_while(|h| h.after.is_some()).count();
        let runs = &rest[..=n];
        rest = &more[n..];
        for sought in first.seek.iter().flatten() {
            let sought: Vec<&str> = sought.iter().map(String::as_str).collect();
            let Some((at, len)) = seek_chunk(&done, &sought, from, false, true) else {
                return false;
            };
            from = at + len;
        }
        let old: Vec<&str> = (first.above.iter())
            .chain(&first.removed)
            .chain(&first.below)
            .map(String::as_str)
            .collect();
        if old.is_empty() {
            added.extend(lines_of(first.inserted.iter().map(String::as_str), by));
            continue;
        }
        // The unchanged lines the chunk ends with.
        let inside: usize = runs
            .iter()
            .map(|h| h.removed.len() + h.after.unwrap_or(0))
            .sum();
        let Some(trailing) = old.len().checked_sub(first.above.len() + inside) else {
            return false;
        };
        let Some((start, len)) = seek_chunk(&done, &old, from, first.at_end, trailing > 0) else {
            return false;
        };
        if start < reach {
            return false;
        }
        let mut at = start + first.above.len();
        let mut end = start + len;
        for h in runs {
            at += h.after.unwrap_or(0);
            if at + h.removed.len() > done.len() {
                return false;
            }
            let n = put(&mut done, at, h, by);
            end = end + n - h.removed.len();
            at += n;
        }
        from = end;
        reach = end;
    }
    if !added.is_empty() {
        let blank = lines.last().is_some_and(|l| l.text.is_empty());
        let at = done.len() - usize::from(blank);
        if reach > at {
            return false;
        }
        done.splice(at..at, added);
    }
    *lines = done;
    true
}

// Where a chunk whose lines already in the file are `old` is, from `from`
// on, and how many of those lines it covers. Like apply_patch, when they
// are not all there and the last is empty, standing for the file's final
// newline, it looks again without it; here only when that line is one the
// chunk keeps (`may_drop`), since one it takes out would change what it
// does.
fn seek_chunk(
    lines: &[Line],
    old: &[&str],
    from: usize,
    eof: bool,
    may_drop: bool,
) -> Option<(usize, usize)> {
    if let Some(at) = seek_lines(lines, old, from, eof) {
        return Some((at, old.len()));
    }
    match old.split_last() {
        Some((&"", rest)) if may_drop => {
            seek_lines(lines, rest, from, eof).map(|at| (at, rest.len()))
        }
        _ => None,
    }
}

// Where `pattern` is in `lines` from `start` on, as apply_patch's
// seek_sequence finds it: the first place it is exactly, else the first
// with spaces at the ends of lines left out, then at both ends, then with
// typographic dashes, quotes and spaces read as plain ones. With `eof`, only
// at the very end of the file, wherever `start` is.
fn seek_lines(lines: &[Line], pattern: &[&str], start: usize, eof: bool) -> Option<usize> {
    if pattern.is_empty() {
        return Some(start);
    }
    let last = lines.len().checked_sub(pattern.len())?;
    let first = if eof { last } else { start };
    let same = |a: &str, b: &str, pass: usize| match pass {
        0 => a == b,
        1 => a.trim_end() == b.trim_end(),
        2 => a.trim() == b.trim(),
        _ => plain(a) == plain(b),
    };
    (0..4).find_map(|pass| {
        (first..=last)
            .find(|&i| (pattern.iter().zip(&lines[i..])).all(|(p, l)| same(&l.text, p, pass)))
    })
}

// `text` trimmed, with the dashes, quotes and spaces apply_patch reads as
// plain ones made plain.
fn plain(text: &str) -> String {
    text.trim()
        .chars()
        .map(|c| match c {
            '\u{2010}'..='\u{2015}' | '\u{2212}' => '-',
            '\u{2018}'..='\u{201B}' => '\'',
            '\u{201C}'..='\u{201F}' => '"',
            '\u{00A0}' | '\u{2002}'..='\u{200A}' | '\u{202F}' | '\u{205F}' | '\u{3000}' => ' ',
            other => other,
        })
        .collect()
}

// Where `above` followed by `removed` are in `lines`, nearest `hint`: the
// place of the removed lines.
fn find(lines: &[Line], above: &[u64], removed: &[u64], hint: Option<usize>) -> Option<usize> {
    let want: Vec<u64> = above.iter().chain(removed).copied().collect();
    if want.is_empty() || want.len() > lines.len() {
        return None;
    }
    let keys: Vec<u64> = lines.iter().map(|l| l.key).collect();
    let hint = hint.unwrap_or(0);
    keys.windows(want.len())
        .enumerate()
        .filter(|(_, w)| *w == want.as_slice())
        .map(|(i, _)| i + above.len())
        .min_by_key(|i| i.abs_diff(hint))
}

// `new`, with the lines it shares with `old` keeping where they came from.
fn carry(old: &[Line], mut new: Vec<Line>) -> Vec<Line> {
    let same = same(old, &new);
    for (i, j, guessed) in same.pairs {
        new[j].by = old[i].by;
        new[j].rough = old[i].rough || guessed;
    }
    for j in same.unsure {
        new[j].rough = true;
    }
    new
}

// For each line of `current` that `state` has too: its index, the edit
// that wrote it in `state`, whether it is unchanged to the character (not
// just whitespace aside), and whether that is a guess (`Line::rough`). A
// line a diff that ran out of time couldn't place comes with no edit, as a
// guess.
fn aligned(current: &[Line], state: &[Line]) -> Vec<(usize, Option<usize>, bool, bool)> {
    let same = same(state, current);
    let paired = same.pairs.into_iter().map(|(i, j, guessed)| {
        (
            j,
            state[i].by,
            state[i].text.trim_end() == current[j].text.trim_end(),
            state[i].rough || guessed,
        )
    });
    let unsure = same.unsure.into_iter().map(|j| (j, None, false, true));
    paired.chain(unsure).collect()
}

// The lines two copies share, by a line diff of their keys: pairs of their
// places, each with whether it is only a guess, and the places in `new` of
// lines a diff that ran out of time couldn't say anything of.
struct Same {
    pairs: Vec<(usize, usize, bool)>,
    unsure: Vec<usize>,
}

fn same(old: &[Line], new: &[Line]) -> Same {
    let a: Vec<u64> = old.iter().map(|l| l.key).collect();
    let b: Vec<u64> = new.iter().map(|l| l.key).collect();
    if a == b {
        return Same {
            pairs: (0..a.len()).map(|i| (i, i, false)).collect(),
            unsure: Vec::new(),
        };
    }
    let deadline = diff_deadline();
    let ops = similar::capture_diff_slices_deadline(Algorithm::Myers, &a, &b, Some(deadline));
    if std::time::Instant::now() >= deadline {
        // The same deadline, so one call never takes twice DIFF_TIME.
        return same_roughly(old, new, deadline);
    }
    let mut pairs = Vec::new();
    for op in ops {
        let (tag, old, new) = op.as_tag_tuple();
        if tag == DiffTag::Equal {
            pairs.extend(old.zip(new).map(|(i, j)| (i, j, false)));
        }
    }
    Same {
        pairs,
        unsure: Vec::new(),
    }
}

// `same` for a plain diff that ran out of time, which takes all it didn't
// get to out and puts it all in again: who wrote every line between two
// changes far apart would be lost. The anchored `diff` keeps what it can,
// and a rough block between is paired by place (`by_place`), as most such
// blocks are lines kept with a few changed, put in or taken out.
fn same_roughly(old: &[Line], new: &[Line], deadline: std::time::Instant) -> Same {
    let diff = diff_until(old, new, deadline);
    let mut out = Same {
        pairs: Vec::new(),
        unsure: Vec::new(),
    };
    // The rough steps in a row not yet paired: where they start in each
    // copy, and how long they are.
    let mut block: Option<(usize, usize, usize, usize)> = None;
    let end_block = |block: &mut Option<(usize, usize, usize, usize)>, out: &mut Same| {
        let Some((i, j, old_len, new_len)) = block.take() else {
            return;
        };
        let (olds, news) = (&old[i..i + old_len], &new[j..j + new_len]);
        let mut placed = vec![false; new_len];
        for (x, y) in by_place(olds, news) {
            if olds[x].key == news[y].key {
                out.pairs.push((i + x, j + y, true));
                placed[y] = true;
            }
        }
        out.unsure
            .extend((0..new_len).filter(|&y| !placed[y]).map(|y| j + y));
    };
    for (op, &rough) in diff.ops.iter().zip(&diff.rough) {
        let (tag, olds, news) = op.as_tag_tuple();
        if !rough {
            end_block(&mut block, &mut out);
            if tag == DiffTag::Equal {
                out.pairs.extend(olds.zip(news).map(|(i, j)| (i, j, false)));
            }
            continue;
        }
        let b = block.get_or_insert((olds.start, news.start, 0, 0));
        b.2 += olds.len();
        b.3 += news.len();
    }
    end_block(&mut block, &mut out);
    out
}

// The places of `old` and `new` that go together when the longer one has
// its extra lines in one run: those above it from the top, those below it
// from the bottom. Of all the places that run could be, the one that pairs
// the most lines alike, so a line put in or taken out by hand among lines
// kept costs only that line, and lines changed in place cost only
// themselves.
fn by_place(old: &[Line], new: &[Line]) -> Vec<(usize, usize)> {
    let n = old.len().min(new.len());
    let (da, db) = (old.len() - n, new.len() - n);
    let alike = |k: usize, top: bool| {
        let (x, y) = if top { (k, k) } else { (k + da, k + db) };
        old[x].key == new[y].key
    };
    // `below[k]`: the lines from k on alike when paired from the bottom.
    let mut below = vec![0; n + 1];
    for k in (0..n).rev() {
        below[k] = below[k + 1] + usize::from(alike(k, false));
    }
    // Where the run of extra lines goes: after the first `split` lines.
    let (mut split, mut best, mut above) = (0, below[0], 0);
    for k in 0..n {
        above += usize::from(alike(k, true));
        if above + below[k + 1] > best {
            (split, best) = (k + 1, above + below[k + 1]);
        }
    }
    (0..n)
        .map(|k| if k < split { (k, k) } else { (k + da, k + db) })
        .collect()
}

// The steps from `old` to `new`, by a line diff of their keys: what was
// kept, taken out, put in or put in place of others, each starting where
// the one before it ended in both copies (see `in_order`).
//
// Lines found once in each copy, in the same order in both, anchor it
// (patience), and only the gaps between them are diffed line by line. An
// edit changing thousands of lines scattered through a long file is then
// quick, where a plain diff of the whole ran into DIFF_TIME on every edit
// and settled for a rough answer each time. It still can, on a gap of many
// changes among lines that repeat: then that gap's steps are `rough`.
fn diff(old: &[Line], new: &[Line]) -> Diff {
    diff_until(old, new, diff_deadline())
}

fn diff_until(old: &[Line], new: &[Line], deadline: std::time::Instant) -> Diff {
    if old.len() == new.len() && old.iter().zip(new).all(|(x, y)| x.key == y.key) {
        let all = DiffOp::Equal {
            old_index: 0,
            new_index: 0,
            len: old.len(),
        };
        let ops = if old.is_empty() {
            Vec::new()
        } else {
            vec![all]
        };
        return Diff {
            rough: vec![false; ops.len()],
            ops,
        };
    }
    let a: Vec<u64> = old.iter().map(|l| l.key).collect();
    let b: Vec<u64> = new.iter().map(|l| l.key).collect();
    // What both copies start and end with is kept as it is.
    let top = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let end = (a[top..].iter().rev())
        .zip(b[top..].iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    let equal = |old_index, new_index, len| DiffOp::Equal {
        old_index,
        new_index,
        len,
    };
    let mut ops = vec![(equal(0, 0, top), false)];
    let (a_end, b_end) = (a.len() - end, b.len() - end);
    let middle = anchors(&a[top..a_end], &b[top..b_end]);
    let (mut i, mut j) = (top, top);
    for (x, y) in (middle.into_iter())
        .map(|(x, y)| (x + top, y + top))
        .chain([(a_end, b_end)])
    {
        let (old, new) = (&a[i..x], &b[j..y]);
        // Most anchors are next to each other, with nothing to diff.
        if !old.is_empty() || !new.is_empty() {
            let gap =
                similar::capture_diff_slices_deadline(Algorithm::Myers, old, new, Some(deadline));
            // Out of time, similar takes all it didn't get to out and puts
            // it all in again, lines kept among them. Only a gap with lines
            // on one side alone is sure then.
            let rough = !old.is_empty() && !new.is_empty() && std::time::Instant::now() >= deadline;
            ops.extend(gap.into_iter().map(|op| (op, rough)));
        }
        // An anchor, or what both end with.
        let len = if x < a_end { 1 } else { end };
        ops.push((equal(x, y, len), false));
        (i, j) = (x + 1, y + 1);
    }
    in_order(ops)
}

// The steps of a diff, in order, and for each whether it is rough: from a
// diff that ran out of time, so lines it says were taken out or put in
// may have been kept. A kept step is never rough.
struct Diff {
    ops: Vec<DiffOp>,
    rough: Vec<bool>,
}

// The places of the lines found once in `a` and once in `b`, the most of
// them that are in the same order in both (a longest rising run of their
// places in `b`, found by patience sorting).
fn anchors(a: &[u64], b: &[u64]) -> Vec<(usize, usize)> {
    // How many times each line is in each copy, and where it last is in
    // `b`. This runs on every step of a replay, so the keys, hashes
    // already, are used as they are.
    let mut seen: HashMap<u64, (u32, u32, usize), BuildHasherDefault<KeyHasher>> =
        HashMap::with_capacity_and_hasher(a.len(), BuildHasherDefault::default());
    for k in a {
        seen.entry(*k).or_default().0 += 1;
    }
    for (j, k) in b.iter().enumerate() {
        if let Some(s) = seen.get_mut(k) {
            s.1 += 1;
            s.2 = j;
        }
    }
    // In the order of `a`.
    let pairs: Vec<(usize, usize)> = (a.iter().enumerate())
        .filter_map(|(i, k)| match seen[k] {
            (1, 1, j) => Some((i, j)),
            _ => None,
        })
        .collect();
    // `tops[n]` is the pair ending the best run of n + 1 found so far, and
    // `back` the one before each pair in its run.
    let mut tops: Vec<usize> = Vec::new();
    let mut back: Vec<Option<usize>> = vec![None; pairs.len()];
    for (p, &(_, j)) in pairs.iter().enumerate() {
        // Most lines keep their order, and then go on the longest run.
        let n = match tops.last() {
            Some(&t) if pairs[t].1 < j => tops.len(),
            _ => tops.partition_point(|&t| pairs[t].1 < j),
        };
        back[p] = n.checked_sub(1).map(|m| tops[m]);
        if n == tops.len() {
            tops.push(p);
        } else {
            tops[n] = p;
        }
    }
    let mut run = Vec::with_capacity(tops.len());
    let mut at = tops.last().copied();
    while let Some(p) = at {
        run.push(pairs[p]);
        at = back[p];
    }
    run.reverse();
    run
}

// Hashes a line's key, itself a hash, to itself (see `anchors`).
#[derive(Default)]
struct KeyHasher(u64);

impl Hasher for KeyHasher {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        for b in bytes {
            self.0 = self.0.rotate_left(8) ^ u64::from(*b);
        }
    }

    fn write_u64(&mut self, n: u64) {
        self.0 = n;
    }
}

// `ops`, from the gaps `diff` diffed one by one, with each one starting
// where the one before it ended and kept runs next to each other made one.
// similar can give a line put in, or one taken out, the other copy's place
// off by the lines next to it, which would put a place followed through it
// a line off and break looking one up by halving (`follow`, `kept_at`).
fn in_order(ops: Vec<(DiffOp, bool)>) -> Diff {
    let (mut old_index, mut new_index) = (0, 0);
    let mut out: Vec<DiffOp> = Vec::with_capacity(ops.len());
    let mut rough: Vec<bool> = Vec::with_capacity(ops.len());
    for (op, guessed) in ops {
        let (old_len, new_len) = (op.old_range().len(), op.new_range().len());
        if old_len + new_len == 0 {
            continue;
        }
        if let (DiffTag::Equal, Some(DiffOp::Equal { len, .. })) = (op.tag(), out.last_mut()) {
            *len += old_len;
        } else {
            rough.push(guessed && op.tag() != DiffTag::Equal);
            out.push(match op.tag() {
                DiffTag::Equal => DiffOp::Equal {
                    old_index,
                    new_index,
                    len: old_len,
                },
                DiffTag::Delete => DiffOp::Delete {
                    old_index,
                    old_len,
                    new_index,
                },
                DiffTag::Insert => DiffOp::Insert {
                    old_index,
                    new_index,
                    new_len,
                },
                DiffTag::Replace => DiffOp::Replace {
                    old_index,
                    old_len,
                    new_index,
                    new_len,
                },
            });
        }
        old_index += old_len;
        new_index += new_len;
    }
    Diff { ops: out, rough }
}

// Lines an edit took out that the file no longer has, and where they were.
#[derive(Clone, Debug, PartialEq)]
pub struct Gone {
    pub edit: usize,
    pub lines: Vec<String>,
    // The lines of the file now, from 1, that the edit put in their place
    // and that are still there as it wrote them, in order. Lines put in
    // between them later aren't among them.
    pub put: Vec<usize>,
    // The line of the file now, from 1, that they were just above: the
    // first of those put in their place, if any. One past the last line
    // when they were at the end.
    pub line: usize,
    // Exact: a patch with line numbers on Claude's own copy of the file,
    // with the lines on both sides of the place, and those put in it,
    // unchanged since. Likely: its place was found by text (a Codex patch,
    // an edit matched by its old text, a file written whole), the edit was
    // one you changed before it was applied, or the lines around it
    // changed since. Unknown: the session's transcripts aren't fully read.
    pub confidence: Confidence,
}

impl Gone {
    // Whether it was at lines `from` to `to` (from 1): among the lines put
    // in its place, or right above or below the place, when none are left.
    pub fn near(&self, from: usize, to: usize) -> bool {
        if self.put.is_empty() {
            return self.line.saturating_sub(1) <= to && from <= self.line;
        }
        self.put.iter().any(|&n| from <= n && n <= to)
    }
}

// Lines edits took out, as a replay goes, each at its place in the copy
// being replayed now (see `gones`).
#[derive(Default)]
struct Tracker {
    taken: Vec<Taken>,
}

struct Taken {
    edit: usize,
    lines: Vec<String>,
    // The keys of those that aren't trivial, for knowing them again.
    run: Vec<u64>,
    // How many lines with each of those keys the copy the edit went in on
    // had, these among them: one is gone only while the file has fewer
    // (see `gones`).
    had: Vec<(u64, usize)>,
    // The copy's lines, from 0, that the edit put in their place, while
    // they are as it wrote them (see `Gone::put`).
    put: Vec<usize>,
    // Before the copy's line `at`, from 0.
    at: usize,
    confidence: Confidence,
}

impl Tracker {
    // One step of the replay, from `before` to `after`. `edited` is the
    // edit and the copy it was put in on, when it went in on this
    // replay's own copy, and whether that copy is only the replay's guess
    // at the file it replaced (a file written whole with no copy of the
    // file before it); any other change only moves what is followed.
    fn step(
        &mut self,
        edits: &[Edit],
        before: Option<Vec<Line>>,
        edited: Option<(usize, Vec<Line>, bool)>,
        after: Option<&[Line]>,
    ) {
        let Some(after) = after else {
            // Deleted: what it held went with it.
            self.taken.clear();
            return;
        };
        match (before, edited) {
            (before, Some((i, base, guessed))) => {
                if let Some(before) = before {
                    self.moved(&before, &base);
                }
                self.edited(edits, i, &base, after, guessed);
            }
            (Some(before), None) => self.moved(&before, after),
            (None, None) => self.taken.clear(),
        }
    }

    fn moved(&mut self, old: &[Line], new: &[Line]) {
        if !self.taken.is_empty() {
            self.shift(&diff(old, new), new);
        }
    }

    // Each place, and the lines put in it, where they are after `diff`,
    // which made `new`. A place is no longer sure once a line on either
    // side of it changed, or one of those put in it did, or others went in
    // between them, and is unknown once a rough diff moved it. Lines put
    // back at their place weren't taken out by the edit that took them
    // before: if they are missing now, a later change took them (one a
    // later edit made is followed on its own).
    fn shift(&mut self, diff: &Diff, new: &[Line]) {
        let ops = diff.ops.as_slice();
        let rough = |i: usize| diff.rough.get(i).copied().unwrap_or(false);
        // Places are kept in order (see `edited`), so many at one place,
        // as a line changed again and again leaves, are followed once.
        let mut last: Option<(usize, usize, (usize, bool))> = None;
        self.taken.retain_mut(|t| {
            let (i, (at, kept)) = match last {
                Some((was, i, followed)) if was == t.at => (i, followed),
                _ => {
                    let i = place_op(ops, t.at);
                    let followed = follow_from(ops, i, t.at);
                    last = Some((t.at, i, followed));
                    (i, followed)
                }
            };
            if let Some(op) = ops.get(i)
                && op.tag() != DiffTag::Equal
                && holds_run(&new[op.new_range()], &t.run)
            {
                return false;
            }
            let mut moved_roughly = rough(i);
            t.at = at;
            let had = t.put.len();
            t.put.retain_mut(|n| {
                let j = line_op(ops, *n);
                moved_roughly |= rough(j);
                match kept_from(ops, j, *n) {
                    Some(now) => {
                        *n = now;
                        true
                    }
                    None => false,
                }
            });
            let together = t.put.windows(2).all(|w| w[1] == w[0] + 1);
            if moved_roughly {
                t.confidence = Confidence::Unknown;
            } else if (!kept || t.put.len() < had || !together) && t.confidence == Confidence::Exact
            {
                t.confidence = Confidence::Likely;
            }
            true
        });
    }

    // Edit `i` made `new` of `old`: what it took out is followed from here.
    // Lines its session put in for the same prompt are left out (an agent
    // reworking what it just wrote takes nothing away), and so are blank
    // ones. What it wrote for an earlier prompt counts. In an edit you
    // changed before it was applied, a line the text Claude sent still has,
    // or one outside the text it asked to take out, was taken out by you,
    // not by it (`Sent::took_out`).
    //
    // Only what was in the agent's own copy counts: an edit that made the
    // file anew had nothing in it to take out, even when the replay still
    // has lines there (you deleted the file by hand), and what was taken
    // out before went with that file. A rough diff (see `Diff`) may say a
    // line was taken out that was only moved or kept: of a rough step,
    // only lines the new copy hasn't anywhere count, and never as sure. Nor
    // is a file written whole on a `guessed` copy: you may have deleted
    // lines from it by hand before the write.
    fn edited(&mut self, edits: &[Edit], i: usize, old: &[Line], new: &[Line], guessed: bool) {
        let e = &edits[i];
        if e.created {
            self.taken.clear();
            return;
        }
        let diff = diff(old, new);
        self.shift(&diff, new);
        if e.carried {
            return;
        }
        let sure = e.change == Change::Patch
            && !e.fragment
            && e.before.is_some()
            && e.amended.is_none()
            && e.hunks.iter().all(|h| h.at.is_some() && h.seek.is_none());
        let confidence = if sure {
            Confidence::Exact
        } else if guessed {
            Confidence::Unknown
        } else {
            Confidence::Likely
        };
        let first = self.taken.len();
        let mut still: Option<HashSet<u64>> = None;
        for (op, &rough) in diff.ops.iter().zip(&diff.rough) {
            let (tag, from, to) = op.as_tag_tuple();
            if !matches!(tag, DiffTag::Delete | DiffTag::Replace) {
                continue;
            }
            let still = match rough {
                true => Some(&*still.get_or_insert_with(|| new.iter().map(|l| l.key).collect())),
                false => None,
            };
            let lines: Vec<&Line> = (old[from].iter())
                .filter(|l| e.amended.as_ref().is_none_or(|s| s.took_out(&l.text)))
                .filter(|l| still.is_none_or(|s| !s.contains(&l.key)))
                .collect();
            let ask = |b: usize| (edits[b].session, edits[b].prompt);
            let own = lines.iter().all(|l| l.by.is_some_and(|b| ask(b) == ask(i)));
            if own || lines.iter().all(|l| trivial(&l.text)) {
                continue;
            }
            self.taken.push(Taken {
                edit: i,
                lines: lines.iter().map(|l| l.text.to_string()).collect(),
                run: (lines.iter())
                    .filter(|l| !trivial(&l.text))
                    .map(|l| l.key)
                    .collect(),
                had: Vec::new(),
                put: to.clone().collect(),
                at: to.start,
                confidence: match rough {
                    true => Confidence::Unknown,
                    false => confidence,
                },
            });
        }
        count_had(&mut self.taken[first..], old);
        // Following keeps places in order, and these are two runs in order
        // already, which a stable sort merges in one pass.
        self.taken.sort_by_key(|t| t.at);
    }
}

// How many lines of `old`, the copy an edit went in on, have each key of
// what it took out (`Taken::had`), in one pass over the copy for them all.
fn count_had(taken: &mut [Taken], old: &[Line]) {
    if taken.is_empty() {
        return;
    }
    let mut had: HashMap<u64, usize, BuildHasherDefault<KeyHasher>> = HashMap::default();
    for k in taken.iter().flat_map(|t| &t.run) {
        had.insert(*k, 0);
    }
    for l in old {
        if let Some(n) = had.get_mut(&l.key) {
            *n += 1;
        }
    }
    for t in taken {
        // Sorted, for `still_gone` to look them up by halving.
        t.had = t.run.iter().map(|k| (*k, had[k])).collect();
        if t.had.len() > 1 {
            t.had.sort_unstable();
            t.had.dedup();
        }
    }
}

// Whether `lines` hold the non-trivial lines whose keys are `run`, one
// after another (trivial ones between them aside).
fn holds_run(lines: &[Line], run: &[u64]) -> bool {
    let Some(&first) = run.first() else {
        return false;
    };
    if lines.len() < run.len() {
        return false;
    }
    let keys = || (lines.iter()).filter(|l| !trivial(&l.text)).map(|l| l.key);
    (keys().enumerate())
        .any(|(n, k)| k == first && keys().skip(n).take(run.len()).eq(run.iter().copied()))
}

// The first of `ops` that the place before the old copy's line `at` is in:
// an Insert holds the place at its start, any other op the places before
// each of its old lines.
fn place_op(ops: &[DiffOp], at: usize) -> usize {
    ops.partition_point(|op| reach(op) <= at)
}

fn reach(op: &DiffOp) -> usize {
    let (tag, old, _) = op.as_tag_tuple();
    if tag == DiffTag::Equal {
        old.end
    } else {
        old.end.max(old.start + 1)
    }
}

// Where the place before line `at` of the old copy is in the new one, by
// the diff `ops` between them, and whether the lines on both sides of it
// are still beside it. A place inside lines that were taken out or
// replaced goes to where they were.
//
// The ops cover the old copy in order, so the one the place falls in is
// found by halving, not by walking them all: a file with many places
// followed through many scattered edits would otherwise take seconds.
// `Tracker::shift` finds the op itself, once for many places, and calls
// `follow_from`.
#[cfg(test)]
fn follow(ops: &[DiffOp], at: usize) -> (usize, bool) {
    follow_from(ops, place_op(ops, at), at)
}

// The same, with `i` the op the place is in (`place_op`).
fn follow_from(ops: &[DiffOp], i: usize, at: usize) -> (usize, bool) {
    // Whether the line above the place was kept: the top has none to lose.
    let above_kept = i == 0 || ops[i - 1].tag() == DiffTag::Equal;
    let Some(op) = ops.get(i) else {
        let end = ops.last().map_or(0, |op| op.new_range().end);
        return (end, above_kept);
    };
    let (tag, old, new) = op.as_tag_tuple();
    match tag {
        DiffTag::Equal if old.start < at => (new.start + at - old.start, true),
        DiffTag::Equal => (new.start, above_kept),
        _ => (new.start, false),
    }
}

// Where line `n` of the old copy is in the new one, by the diff `ops`
// between them, when it was kept as it was.
#[cfg(test)]
fn kept_at(ops: &[DiffOp], n: usize) -> Option<usize> {
    kept_from(ops, line_op(ops, n), n)
}

// The op that holds line `n` of the old copy.
fn line_op(ops: &[DiffOp], n: usize) -> usize {
    ops.partition_point(|op| op.old_range().end <= n)
}

// The same as `kept_at`, with `i` the op that holds the line (`line_op`).
fn kept_from(ops: &[DiffOp], i: usize, n: usize) -> Option<usize> {
    let (tag, old, new) = ops.get(i)?.as_tag_tuple();
    (tag == DiffTag::Equal && old.contains(&n)).then(|| new.start + n - old.start)
}

// What edits to the file took out that is not in it now, newest first,
// from what `track` followed through this checkout's own replay in
// `origins` (worktrees' edits merged in are not followed). `edit` in each
// is an index into `edits`.
fn gones(edits: &[Edit], track: Tracker, current: &[Line]) -> Vec<Gone> {
    // Lines put back, or moved elsewhere in the file, aren't gone.
    let kept: Vec<u64> = (current.iter())
        .filter(|l| !trivial(&l.text))
        .map(|l| l.key)
        .collect();
    // Where each line is, so a run is looked for only where its first
    // line is, not across the whole file for every place followed.
    let mut starts: HashMap<u64, Vec<usize>> = HashMap::new();
    for (n, k) in kept.iter().enumerate() {
        starts.entry(*k).or_default().push(n);
    }
    let found = |run: &[u64]| {
        (starts.get(&run[0]).into_iter().flatten())
            .any(|&n| kept.get(n..n + run.len()) == Some(run))
    };
    let mut now: HashMap<u64, usize, BuildHasherDefault<KeyHasher>> = HashMap::default();
    for k in &kept {
        *now.entry(*k).or_default() += 1;
    }
    let mut out: Vec<Gone> = track
        .taken
        .into_iter()
        .filter(|t| !t.run.is_empty() && !found(&t.run))
        .filter_map(|mut t| {
            let put = std::mem::take(&mut t.put);
            let (edit, at, confidence) = (t.edit, t.at, t.confidence);
            let (lines, all) = still_gone(t, &now)?;
            Some(Gone {
                edit,
                lines,
                put: put.iter().map(|n| n + 1).collect(),
                // The first of those put in their place, which went in at
                // it, even when lines went in above them since.
                line: put.first().map_or(at.min(current.len()), |&n| n) + 1,
                // Some of what it took out is in the file again: which of
                // the copies of those lines is its own is a guess.
                confidence: match (all, confidence) {
                    (false, Confidence::Exact) => Confidence::Likely,
                    (_, c) => c,
                },
            })
        })
        .collect();
    // Lines taken out, put back and taken out again were dropped when they
    // were put back (Tracker::shift), so each left is a removal of its own.
    out.sort_by_key(|g| std::cmp::Reverse((edits[g.edit].at, g.edit)));
    out
}

// The lines of `t` the file no longer has, and whether that is all of
// them, or None when it has them all. A line is gone while the file has
// fewer lines like it than the copy the edit went in on had (`now` counts
// the file's), so a line put back or moved elsewhere, alone or with
// others, isn't, and two copies taken out are two lines. Of the trivial
// lines, only those between two lines still gone go with them.
fn still_gone(
    t: Taken,
    now: &HashMap<u64, usize, BuildHasherDefault<KeyHasher>>,
) -> Option<(Vec<String>, bool)> {
    let missing_of = |k: u64, had: usize| had.saturating_sub(now.get(&k).copied().unwrap_or(0));
    // Most edits take out one line, or lines all alike, at a place.
    if let [(k, had)] = t.had[..] {
        match missing_of(k, had) {
            0 => return None,
            n if n >= t.run.len() => return Some((t.lines, true)),
            _ => {}
        }
    }
    // In the order of the keys, as `count_had` left them.
    let mut missing: Vec<usize> = (t.had.iter()).map(|&(k, had)| missing_of(k, had)).collect();
    // `run` holds the keys of the lines that aren't trivial, in order.
    let mut keys = t.run.iter();
    let gone: Vec<bool> = (t.lines.iter())
        .map(|l| {
            if trivial(l) {
                return false;
            }
            let k = keys.next();
            let at = k.and_then(|k| t.had.binary_search_by_key(k, |&(had, _)| had).ok());
            match at.map(|i| &mut missing[i]) {
                Some(n) if *n > 0 => {
                    *n -= 1;
                    true
                }
                _ => false,
            }
        })
        .collect();
    let count = gone.iter().filter(|&&g| g).count();
    if count == 0 {
        return None;
    }
    if count == t.run.len() {
        return Some((t.lines, true));
    }
    let mut out = Vec::new();
    let mut between: Vec<&String> = Vec::new();
    let mut last_gone = false;
    for (l, &g) in t.lines.iter().zip(&gone) {
        if g {
            if last_gone {
                out.extend(between.iter().map(|l| l.to_string()));
            }
            between.clear();
            out.push(l.clone());
            last_gone = true;
        } else if trivial(l) {
            between.push(l);
        } else {
            between.clear();
            last_gone = false;
        }
    }
    Some((out, false))
}

// Lines the replay could not explain, matched against what the edits it
// could not place put in, newest first. A line several sessions wrote is
// a guess. Trivial lines (blank, a lone brace) are never matched; they go
// with the lines around them.
fn match_inserted(edits: &[Edit], unplaced: &[usize], current: &[Line], result: &mut [Origin]) {
    if unplaced.is_empty() {
        return;
    }
    let mut by_key: HashMap<u64, Vec<usize>> = HashMap::new();
    let mut parts: Vec<(usize, String)> = Vec::new();
    for &i in unplaced {
        let e = &edits[i];
        if e.carried {
            continue;
        }
        // A line an edit took out and put back, reindented or somewhere else
        // in the file, is not its own.
        let kept: HashSet<u64> = e.hunks.iter().flat_map(|h| keys(&h.removed)).collect();
        for h in &e.hunks {
            for (n, text) in h.inserted.iter().enumerate() {
                if trivial(text) || kept.contains(&key(text)) || !proposed(e, text) {
                    continue;
                }
                let edge = n == 0 || n + 1 == h.inserted.len();
                if e.fragment && edge {
                    // Maybe only part of a line: matched by what it holds.
                    if text.trim().len() >= 8 {
                        parts.push((i, text.trim().to_string()));
                    }
                    continue;
                }
                by_key.entry(key(text)).or_default().push(i);
            }
        }
    }
    let mut matched = vec![false; current.len()];
    for (n, line) in current.iter().enumerate() {
        if result[n].edit.is_some() || trivial(&line.text) {
            continue;
        }
        let mut found: Vec<usize> = by_key.get(&line.key).cloned().unwrap_or_default();
        found.extend(
            parts
                .iter()
                .filter(|(_, p)| line.text.contains(p.as_str()))
                .map(|(i, _)| *i),
        );
        let Some(&newest) = found.iter().max_by_key(|&&i| edits[i].at) else {
            continue;
        };
        let sessions: HashSet<usize> = found.iter().map(|&i| edits[i].session).collect();
        result[n] = Origin {
            edit: Some(newest),
            confidence: if sessions.len() == 1 {
                Confidence::Likely
            } else {
                Confidence::Unknown
            },
            rough: false,
        };
        matched[n] = true;
    }
    // A trivial line goes with the matched lines around it when they agree,
    // or with the one there is at the top or the end of the file.
    for n in 0..current.len() {
        if result[n].edit.is_some() || !trivial(&current[n].text) {
            continue;
        }
        let up = (0..n).rev().find(|&i| !trivial(&current[i].text));
        let down = (n + 1..current.len()).find(|&i| !trivial(&current[i].text));
        let like = match (up, down) {
            (Some(up), Some(down)) => (result[up].edit == result[down].edit).then_some(up),
            (one, None) | (None, one) => one,
        };
        if let Some(like) = like
            && matched[like]
        {
            result[n] = result[like];
        }
    }
}

// Whether `e` put `line` in as Claude sent it: always, unless you changed
// the edit before it was applied. Then only a line of what Claude sent
// counts, or a line holding the part of one that its text starts or ends
// with (see `Sent`); a line only you wrote is yours, not the session's.
fn proposed(e: &Edit, line: &str) -> bool {
    match &e.amended {
        Some(sent) => sent.holds(line),
        None => true,
    }
}

// What Claude sent in an edit you changed before it was applied, made once
// so each line of a long file is checked against it quickly.
#[derive(Clone, Debug, Default)]
struct Sent {
    keys: HashSet<u64>,
    // The parts of lines it sent, at least 8 characters long. A text put in
    // the middle of a line starts with the end of a file line (`ends`) and
    // ends with the start of one (`starts`); one of a single line, or a
    // line of a notebook cell, which the notebook's file holds quoted, can
    // be anywhere in it (`inside`). Text you added on the far side of such
    // a part can't be told from the file's own, so that line still counts.
    ends: Vec<String>,
    starts: Vec<String>,
    inside: Vec<String>,
    // The text it asked to take out, for an edit that names it (see
    // `took_out`).
    old: Option<Box<Sent>>,
}

impl Sent {
    // A whole file: whole lines only.
    fn add_file(&mut self, text: &str) {
        self.keys.extend(text.lines().map(key));
    }

    // Text put in place of part of the file.
    fn add_part(&mut self, text: &str) {
        self.add_file(text);
        let lines: Vec<&str> = text.lines().collect();
        match lines[..] {
            [] => {}
            [one] => self.inside.extend(long(one)),
            [first, .., last] => {
                self.ends.extend(long(first));
                self.starts.extend(long(last));
            }
        }
    }

    fn add_cell(&mut self, text: &str) {
        self.add_file(text);
        let lines: Vec<&str> = text.lines().collect();
        if let (Some(first), Some(last)) = (lines.first(), lines.last()) {
            self.inside.extend(long(first));
            if lines.len() > 1 {
                self.inside.extend(long(last));
            }
        }
    }

    fn holds(&self, line: &str) -> bool {
        let line = line.trim();
        self.keys.contains(&key(line))
            || self.ends.iter().any(|p| line.ends_with(p.as_str()))
            || self.starts.iter().any(|p| line.starts_with(p.as_str()))
            || self.inside.iter().any(|p| line.contains(p.as_str()))
    }

    // Whether Claude took `line` out: what it sent doesn't have it, and
    // the text it asked to take out does, when it named one. A line you
    // deleted elsewhere in the same edit is yours.
    fn took_out(&self, line: &str) -> bool {
        !self.holds(line) && self.old.as_ref().is_none_or(|old| old.holds(line))
    }
}

// Part of a line, trimmed, when it is long enough to tell apart.
fn long(part: &str) -> Option<String> {
    let part = part.trim();
    (part.len() >= 8).then(|| part.to_string())
}

// --- Small helpers ---

fn lines_of<'a>(texts: impl Iterator<Item = &'a str>, by: Option<usize>) -> Vec<Line> {
    texts
        .map(|text| Line {
            key: key(text),
            text: Arc::from(text.strip_suffix('\r').unwrap_or(text)),
            by,
            rough: false,
        })
        .collect()
}

// A line's text with all whitespace left out, hashed: reindenting or
// reformatting a line keeps it the same line.
fn key(text: &str) -> u64 {
    let mut h = DefaultHasher::new();
    for part in text.split_whitespace() {
        h.write(part.as_bytes());
    }
    h.finish()
}

fn keys(texts: &[String]) -> Vec<u64> {
    texts.iter().map(|t| key(t)).collect()
}

fn hash_lines(lines: &[Line]) -> u64 {
    let mut h = DefaultHasher::new();
    for l in lines {
        h.write_u64(l.key);
    }
    h.write_usize(lines.len());
    h.finish()
}

// The hash of a copy of a file, given line by line, as `Focus::made_on`
// gives it: spaces and line endings aside.
pub fn copy_hash<'a>(lines: impl Iterator<Item = &'a str>) -> u64 {
    hash_lines(&lines_of(lines, None))
}

fn trivial(text: &str) -> bool {
    let t = text.trim();
    t.len() <= 3 && !t.chars().any(char::is_alphanumeric)
}

// A path a transcript names, made absolute against the folder the agent was
// in, with `.` and `..` folded.
fn absolute(path: &str, cwd: Option<&Path>) -> Option<PathBuf> {
    let path = Path::new(path.trim());
    let joined = if path.is_absolute() {
        path.to_path_buf()
    } else {
        cwd?.join(path)
    };
    let mut out = PathBuf::new();
    for part in joined.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out.is_absolute().then_some(out)
}

fn clip(text: &str) -> Option<String> {
    let mut out = String::new();
    for word in text.split_whitespace() {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(word);
        if out.len() > PROMPT_CHARS * 4 {
            break;
        }
    }
    if let Some((cut, _)) = out.char_indices().nth(PROMPT_CHARS) {
        out.truncate(cut);
        out.push('…');
    }
    (!out.is_empty()).then_some(out)
}

// A message's content: a list of blocks, or a plain string, which holds no
// tool calls.
struct Blocks<T>(Vec<T>);

impl<'de, T: Deserialize<'de>> Deserialize<'de> for Blocks<T> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Blocks<T>, D::Error> {
        struct Visit<T>(PhantomData<T>);
        impl<'de, T: Deserialize<'de>> Visitor<'de> for Visit<T> {
            type Value = Blocks<T>;

            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("a string or a list of blocks")
            }

            fn visit_str<E: de::Error>(self, _: &str) -> Result<Blocks<T>, E> {
                Ok(Blocks(Vec::new()))
            }

            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Blocks<T>, A::Error> {
                let mut blocks = Vec::new();
                while let Some(block) = seq.next_element::<T>()? {
                    blocks.push(block);
                }
                Ok(Blocks(blocks))
            }
        }
        d.deserialize_any(Visit(PhantomData))
    }
}

// An object of `T`, or anything else as None. Claude logs a failed tool's
// result as a plain string, "Error: String to replace not found in file.",
// which `failed` says.
struct Object<T> {
    value: Option<T>,
    failed: bool,
}

impl<T> Object<T> {
    fn none() -> Object<T> {
        Object {
            value: None,
            failed: false,
        }
    }
}

impl<'de, T: DeserializeOwned> Deserialize<'de> for Object<T> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Object<T>, D::Error> {
        struct Visit<T>(PhantomData<T>);
        impl<'de, T: DeserializeOwned> Visitor<'de> for Visit<T> {
            type Value = Object<T>;

            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("anything")
            }

            fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<Object<T>, A::Error> {
                T::deserialize(de::value::MapAccessDeserializer::new(map)).map(|v| Object {
                    value: Some(v),
                    failed: false,
                })
            }

            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Object<T>, A::Error> {
                while seq.next_element::<IgnoredAny>()?.is_some() {}
                Ok(Object::none())
            }

            fn visit_str<E: de::Error>(self, text: &str) -> Result<Object<T>, E> {
                Ok(Object {
                    value: None,
                    failed: text.starts_with("Error"),
                })
            }

            fn visit_bool<E: de::Error>(self, _: bool) -> Result<Object<T>, E> {
                Ok(Object::none())
            }

            fn visit_i64<E: de::Error>(self, _: i64) -> Result<Object<T>, E> {
                Ok(Object::none())
            }

            fn visit_u64<E: de::Error>(self, _: u64) -> Result<Object<T>, E> {
                Ok(Object::none())
            }

            fn visit_f64<E: de::Error>(self, _: f64) -> Result<Object<T>, E> {
                Ok(Object::none())
            }

            fn visit_unit<E: de::Error>(self) -> Result<Object<T>, E> {
                Ok(Object::none())
            }
        }
        d.deserialize_any(Visit(PhantomData))
    }
}

// A file as its last edit by a session left it, rebuilt from the copy of
// the file Claude logged with that edit, for `kennel-desktop recover`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Rebuilt {
    // Byte for byte what the edit at this index into the edits wrote.
    Exact { bytes: Vec<u8>, edit: usize },
    // Why it can't be had byte for byte. A wrong file is worse than none,
    // so nothing is guessed.
    Refused(String),
}

impl Index {
    // Every file in the project that sessions edited, oldest edit first,
    // each once.
    pub fn edited_files(&self) -> Vec<PathBuf> {
        let mut seen = HashSet::new();
        (self.edits.iter())
            .filter(|e| seen.insert(e.file.clone()))
            .map(|e| e.file.clone())
            .collect()
    }

    // `file` as the newest edit any session made to it left it. That edit
    // must be claude's own Edit, MultiEdit or Write (not a command's, not a
    // patch from codex, which logs no whole file), with the whole file
    // before it in its outcome: a Write's content is the file, and an
    // edit's patch, applied to the file before it, has to agree with the
    // text it swapped, line endings and the last newline included.
    // A command that took every line out last, as claude logs an `rm` it
    // saw, is passed over: the file is the one the edit before it left, if
    // that is exactly the lines the command took out.
    pub fn rebuild(&self, file: &Path) -> Rebuilt {
        let Some(last) = self.edits.iter().rposition(|e| e.file == file) else {
            return Rebuilt::Refused("no session edited it".into());
        };
        let removal = &self.edits[last];
        if !(removal.shell && !removal.carried && takes_all_out(removal)) {
            return self.rebuild_at(file, last);
        }
        let Some(before) = self.edits[..last].iter().rposition(|e| e.file == file) else {
            return Rebuilt::Refused("a command changed it last".into());
        };
        match self.rebuild_at(file, before) {
            Rebuilt::Exact { bytes, edit } if took_out(&removal.hunks, &bytes) => {
                Rebuilt::Exact { bytes, edit }
            }
            Rebuilt::Exact { .. } => Rebuilt::Refused(
                "a command changed it last, and what it took out isn't the file before it".into(),
            ),
            refused => refused,
        }
    }

    // The file as edit `at` left it.
    fn rebuild_at(&self, file: &Path, at: usize) -> Rebuilt {
        let refuse = |why: &str| Rebuilt::Refused(why.to_string());
        let moved = |e: &Edit| {
            (e.file == file && e.moved_to.is_some()) || e.moved_to.as_deref() == Some(file)
        };
        if self.edits.iter().any(moved) {
            return refuse("a patch moved it");
        }
        let e = &self.edits[at];
        if e.shell || e.carried {
            return refuse("a command changed it last");
        }
        if e.change == Change::Deleted {
            return refuse("its last edit deleted it");
        }
        if e.amended.is_some() {
            return refuse("you changed its last edit before it was applied");
        }
        let transcript = &self.transcripts[e.transcript];
        if transcript.provider != Provider::Claude {
            return refuse("codex logs a patch, not the whole file");
        }
        let Some(spot) = e.spot else {
            return refuse("its last edit logged no copy of the file");
        };
        let mut found = None;
        lines_at(&transcript.path, &[spot], |_, line| {
            found = Some(line.to_vec())
        });
        let outcome = found
            .and_then(|line| serde_json::from_slice::<Value>(&line).ok())
            .map(|mut record| record["toolUseResult"].take());
        let Some(outcome) = outcome else {
            return refuse("its transcript changed since it was read");
        };
        match rebuilt_from(&outcome, file) {
            Ok(bytes) => Rebuilt::Exact { bytes, edit: at },
            Err(why) => refuse(why),
        }
    }
}

// A command's edit that only took lines out, from the top: how claude logs
// a file a command deleted or emptied.
fn takes_all_out(e: &Edit) -> bool {
    matches!(&e.hunks[..], [hunk] if hunk.at == Some(0) && hunk.inserted.is_empty() && !hunk.removed.is_empty())
}

// Whether what such an edit took out is every line of `bytes`, in order,
// and the file it took them from ended the same way: with a newline or
// without one, as "\ No newline at end of file" says. A patch that kept
// a line's \r must match it too, so line endings changed by hand before
// the command are not rebuilt as the edit before left them. A patch with
// no \r in it at all can't tell them apart and is taken as it reads.
fn took_out(hunks: &[Hunk], bytes: &[u8]) -> bool {
    let (Ok(text), [hunk]) = (std::str::from_utf8(bytes), hunks) else {
        return false;
    };
    let (body, bare) = match text.strip_suffix('\n') {
        Some(body) => (body, false),
        None => (text, true),
    };
    let lines: Vec<&str> = body.split('\n').collect();
    let cr = hunk.removed.iter().any(|line| line.ends_with('\r'));
    let same = |a: &str, b: &str| match cr {
        true => a == b,
        false => a.trim_end_matches('\r') == b,
    };
    !text.is_empty()
        && bare == hunk.removed_bare
        && lines.len() == hunk.removed.len()
        && (lines.iter().zip(&hunk.removed)).all(|(a, b)| same(a, b))
}

// The file after an edit, from what Claude logged as its outcome.
fn rebuilt_from(outcome: &Value, file: &Path) -> Result<Vec<u8>, &'static str> {
    let named = outcome["filePath"].as_str().map(Path::new);
    if named.is_some_and(|p| p != file) {
        return Err("its last edit's outcome is about another file");
    }
    let original = outcome["originalFile"].as_str();
    let patch = patch_of(&outcome["structuredPatch"]);
    if let Some(content) = outcome["content"].as_str()
        && matches!(outcome["type"].as_str(), Some("create" | "update"))
    {
        // A file written over: its patch from the old one must say the same.
        if let (Some(original), Some(patch)) = (original, &patch)
            && !patch.is_empty()
            && apply_patch_exactly(original, patch)? != content
        {
            return Err("its last write's record doesn't agree with itself");
        }
        return Ok(content.as_bytes().to_vec());
    }
    let original = (original.or(outcome["originalFileContents"].as_str()))
        .ok_or("its last edit logged no copy of the file before it")?;
    let patch = patch.ok_or("its last edit's change is in a shape kennel doesn't read")?;
    let after = apply_patch_exactly(original, &patch)?;
    // The text it swapped, done again on the file before it, must give the
    // same file as the patch: two records of one change that agree.
    let swapped = match (outcome["oldString"].as_str(), outcome["newString"].as_str()) {
        (Some(old), Some(new)) => {
            let all = outcome["replaceAll"].as_bool().unwrap_or(false);
            swap_exactly(original, old, new, all)?
        }
        _ => {
            let edits = (outcome["edits"].as_array())
                .ok_or("its last edit logged nothing to check its patch against")?;
            let mut text = original.to_string();
            for edit in edits {
                let (Some(old), Some(new)) =
                    (edit["old_string"].as_str(), edit["new_string"].as_str())
                else {
                    return Err("its last edit logged nothing to check its patch against");
                };
                let all = edit["replace_all"].as_bool().unwrap_or(false);
                text = swap_exactly(&text, old, new, all)?;
            }
            text
        }
    };
    if swapped != after {
        return Err("its last edit's record doesn't agree with itself");
    }
    Ok(after.into_bytes())
}

// A unified patch applied to the whole file it was made on, byte for byte:
// every line it keeps or takes out has to be there, new lines get the
// file's own line ending, and "\ No newline at end of file" is honoured.
fn apply_patch_exactly(original: &str, patch: &[PatchHunk]) -> Result<String, &'static str> {
    let crlf = original.matches("\r\n").count();
    let ending = match crlf {
        0 => "\n",
        n if n == original.matches('\n').count() => "\r\n",
        _ => return Err("the file mixes line endings"),
    };
    let lines: Vec<&str> = original.split_inclusive('\n').collect();
    let body = |line: &str| {
        let line = line.strip_suffix('\n').unwrap_or(line);
        line.strip_suffix('\r').unwrap_or(line).to_string()
    };
    let mut out = String::with_capacity(original.len());
    let mut at = 0;
    for hunk in patch {
        // A hunk that only adds says the line it goes after.
        let start = match hunk.old_lines {
            0 => hunk.old_start,
            _ => hunk.old_start.saturating_sub(1),
        };
        if start < at || start > lines.len() {
            return Err("its patch doesn't fit the file before it");
        }
        out.extend(lines[at..start].iter().copied());
        at = start;
        let mut added_last = false;
        for line in &hunk.lines {
            let (mark, text) = line.split_at(line.len().min(1));
            match mark {
                " " | "-" => {
                    let Some(old) = lines.get(at) else {
                        return Err("its patch doesn't fit the file before it");
                    };
                    if body(old) != text {
                        return Err("its patch doesn't fit the file before it");
                    }
                    if mark == " " {
                        out.push_str(old);
                    }
                    at += 1;
                    added_last = false;
                }
                "+" => {
                    out.push_str(text);
                    out.push_str(ending);
                    added_last = true;
                }
                "\\" if added_last => {
                    let cut = out.len() - ending.len();
                    out.truncate(cut);
                }
                _ => {}
            }
        }
    }
    out.extend(lines[at..].iter().copied());
    Ok(out)
}

// Claude's Edit as it works: `old` must be in the file once, or with
// `all`, at least once.
fn swap_exactly(original: &str, old: &str, new: &str, all: bool) -> Result<String, &'static str> {
    let found = if old.is_empty() {
        0
    } else {
        original.matches(old).count()
    };
    match (found, all) {
        (0, _) => Err("its last edit's text isn't in the file before it"),
        (_, true) => Ok(original.replace(old, new)),
        (1, false) => Ok(original.replacen(old, new, 1)),
        _ => Err("its last edit's text is in the file more than once"),
    }
}

#[cfg(test)]
// The fixture is shared with commits.rs's tests.
pub(crate) mod tests {
    use std::process::Command;

    use serde_json::json;

    use super::*;

    thread_local! {
        // Set, every diff on this thread gives up at once (diff_deadline).
        pub(crate) static OUT_OF_TIME: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }

    // A fake home with Claude and Codex sessions written by hand, and a
    // project folder in it.
    pub(crate) struct Fixture {
        pub(crate) home: tempfile::TempDir,
        clock: i64,
    }

    impl Fixture {
        pub(crate) fn new() -> Fixture {
            Fixture {
                home: tempfile::tempdir().unwrap(),
                clock: 0,
            }
        }

        pub(crate) fn roots(&self) -> Vec<Roots> {
            vec![Roots::home(self.home.path())]
        }

        pub(crate) fn dir(&self, name: &str) -> PathBuf {
            let dir = self.home.path().join(name);
            fs::create_dir_all(&dir).unwrap();
            dir
        }

        // A second later each time, as ISO text.
        pub(crate) fn tick(&mut self) -> String {
            self.clock += 1;
            let secs = 1_790_000_000 + self.clock;
            let (y, m, d) = crate::text::civil_from_days(secs.div_euclid(86_400));
            let s = secs.rem_euclid(86_400);
            format!(
                "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.000Z",
                s / 3600,
                s / 60 % 60,
                s % 60
            )
        }

        pub(crate) fn claude(&self, cwd: &Path, id: &str) -> PathBuf {
            let project = self
                .home
                .path()
                .join(".claude/projects")
                .join(sessions::project_name(cwd));
            fs::create_dir_all(&project).unwrap();
            project.join(format!("{id}.jsonl"))
        }

        // The second the next tick takes, as unix seconds, for dating a
        // commit between two edits.
        pub(crate) fn tick_secs(&mut self) -> i64 {
            self.tick();
            1_790_000_000 + self.clock
        }

        pub(crate) fn codex(&self, id: &str) -> PathBuf {
            let day = self.home.path().join(".codex/sessions/2026/10/01");
            fs::create_dir_all(&day).unwrap();
            day.join(format!("rollout-2026-10-01T10-00-00-{id}.jsonl"))
        }

        fn build(&self, file: &Path, cache: &Cache) -> Index {
            Index::build(&self.roots(), file, cache)
        }
    }

    pub(crate) fn append(path: &Path, lines: &[Value]) {
        use std::io::Write;
        let mut f = File::options()
            .create(true)
            .append(true)
            .open(path)
            .unwrap();
        for l in lines {
            writeln!(f, "{l}").unwrap();
        }
    }

    pub(crate) fn prompt(f: &mut Fixture, cwd: &Path, text: &str) -> Value {
        json!({
            "type": "user",
            "timestamp": f.tick(),
            "cwd": cwd,
            "message": {"role": "user", "content": text},
        })
    }

    pub(crate) fn call(f: &mut Fixture, cwd: &Path, id: &str, name: &str, input: Value) -> Value {
        json!({
            "type": "assistant",
            "timestamp": f.tick(),
            "cwd": cwd,
            "message": {"role": "assistant", "content": [
                {"type": "text", "text": "editing"},
                {"type": "tool_use", "id": id, "name": name, "input": input},
            ]},
        })
    }

    pub(crate) fn result(f: &mut Fixture, id: &str, outcome: Value, error: bool) -> Value {
        json!({
            "type": "user",
            "timestamp": f.tick(),
            "message": {"role": "user", "content": [
                {"type": "tool_result", "tool_use_id": id, "content": "done", "is_error": error},
            ]},
            "toolUseResult": outcome,
        })
    }

    // What Claude logs for an edit: the file before, and the change as one
    // hunk that spans the whole file.
    pub(crate) fn outcome(file: &Path, old: &str, new: &str) -> Value {
        let a: Vec<&str> = old.lines().collect();
        let b: Vec<&str> = new.lines().collect();
        let mut lines = Vec::new();
        for op in similar::capture_diff_slices(Algorithm::Myers, &a, &b) {
            let (tag, old, new) = op.as_tag_tuple();
            match tag {
                DiffTag::Equal => lines.extend(old.map(|i| format!(" {}", a[i]))),
                DiffTag::Delete => lines.extend(old.map(|i| format!("-{}", a[i]))),
                DiffTag::Insert => lines.extend(new.map(|j| format!("+{}", b[j]))),
                DiffTag::Replace => {
                    lines.extend(old.map(|i| format!("-{}", a[i])));
                    lines.extend(new.map(|j| format!("+{}", b[j])));
                }
            }
        }
        json!({
            "filePath": file,
            "originalFile": old,
            "structuredPatch": [{
                "oldStart": 1, "oldLines": a.len(), "newStart": 1, "newLines": b.len(), "lines": lines,
            }],
            "userModified": false,
        })
    }

    pub(crate) fn created(file: &Path, content: &str) -> Value {
        json!({"type": "create", "filePath": file, "content": content, "structuredPatch": [], "originalFile": null})
    }

    // Who wrote each line, as (prompt, confidence), with "-" for nobody.
    fn authors(index: &Index, file: &Path) -> Vec<(String, Confidence)> {
        index
            .origins(file)
            .unwrap()
            .into_iter()
            .map(|o| {
                let who = o
                    .edit
                    .map(|i| index.prompt(&index.edits()[i]).unwrap_or("?").to_string())
                    .unwrap_or_else(|| "-".into());
                (who, o.confidence)
            })
            .collect()
    }

    const E: Confidence = Confidence::Exact;
    const L: Confidence = Confidence::Likely;
    const U: Confidence = Confidence::Unknown;

    fn row(who: &str, c: Confidence) -> (String, Confidence) {
        (who.to_string(), c)
    }

    #[test]
    fn claude_write_edit_and_multiedit_are_replayed_line_by_line() {
        let mut f = Fixture::new();
        let app = f.dir("app");
        let file = app.join("main.rs");
        let s = f.claude(&app, "aaaa-1111");
        let v1 = "fn main() {\n    start();\n}\n";
        let v2 = "fn main() {\n    start();\n    serve();\n}\n";
        let v3 = "fn main() {\n    begin();\n    serve();\n}\n";
        let lines = [
            prompt(&mut f, &app, "write main"),
            call(
                &mut f,
                &app,
                "t1",
                "Write",
                json!({"file_path": file, "content": v1}),
            ),
            result(&mut f, "t1", created(&file, v1), false),
            prompt(&mut f, &app, "add serve"),
            call(
                &mut f,
                &app,
                "t2",
                "Edit",
                json!({"file_path": file, "old_string": "start();", "new_string": "start();\n    serve();"}),
            ),
            result(&mut f, "t2", outcome(&file, v1, v2), false),
            prompt(&mut f, &app, "rename start"),
            call(
                &mut f,
                &app,
                "t3",
                "MultiEdit",
                json!({"file_path": file, "edits": [{"old_string": "start", "new_string": "begin"}]}),
            ),
            result(&mut f, "t3", outcome(&file, v2, v3), false),
        ];
        append(&s, &lines);
        fs::write(&file, v3).unwrap();

        let cache = Cache::default();
        let index = f.build(&file, &cache);
        assert_eq!(index.sessions().len(), 1);
        assert_eq!(index.edits().len(), 3);
        assert_eq!(
            authors(&index, &file),
            [
                row("write main", E),
                row("rename start", E),
                row("add serve", E),
                row("write main", E),
            ]
        );
        let spans = index.spans(&index.origins(&file).unwrap(), Some((2, 4)));
        let ranges: Vec<(usize, usize)> = spans.iter().map(|s| (s.start, s.end)).collect();
        assert_eq!(ranges, [(2, 2), (3, 3), (4, 4)]);
    }

    #[test]
    fn an_edit_without_its_patch_is_matched_by_its_text() {
        let mut f = Fixture::new();
        let app = f.dir("app");
        let file = app.join("lib.rs");
        fs::write(
            &file,
            "pub fn old() {}\npub fn handle_request(req: Request) {\n    route(req);\n}\n",
        )
        .unwrap();
        let s = f.claude(&app, "bbbb-2222");
        let lines = [
            prompt(&mut f, &app, "add a handler"),
            call(
                &mut f,
                &app,
                "t1",
                "Edit",
                json!({
                    "file_path": file,
                    "old_string": "pub fn old() {}",
                    "new_string": "pub fn old() {}\npub fn handle_request(req: Request) {\n    route(req);\n}",
                }),
            ),
            // An older Claude: no patch logged, only that it worked.
            result(&mut f, "t1", json!("ok"), false),
        ];
        append(&s, &lines);
        let cache = Cache::default();
        let index = f.build(&file, &cache);
        assert_eq!(
            authors(&index, &file),
            [
                row("-", U),
                row("add a handler", L),
                row("add a handler", L),
                row("add a handler", L),
            ]
        );
    }

    #[test]
    fn edits_with_no_patch_replay_on_what_the_agent_read() {
        let mut f = Fixture::new();
        let app = f.dir("app");
        let file = app.join("lib.rs");
        let before = "fn a() {\n    one();\n}\n\nfn b() {\n    one();\n}\n";
        let s = f.claude(&app, "baba-0001");
        let shown: String = before
            .lines()
            .enumerate()
            .map(|(n, l)| format!("{}\t{l}\n", n + 1))
            .collect();
        let read = json!({
            "type": "user",
            "timestamp": f.tick(),
            "message": {"role": "user", "content": [{
                "type": "tool_result", "tool_use_id": "r1",
                "content": format!("{shown}\n<system-reminder>\nnote\n</system-reminder>"),
            }]},
        });
        let lines = [
            prompt(&mut f, &app, "make b call two"),
            call(&mut f, &app, "r1", "Read", json!({"file_path": file})),
            read,
            // No toolUseResult at all, as agents' transcripts log them.
            call(
                &mut f,
                &app,
                "t1",
                "Edit",
                json!({
                    "file_path": file,
                    "old_string": "fn b() {\n    one();",
                    "new_string": "fn b() {\n    two();",
                }),
            ),
            json!({
                "type": "user",
                "timestamp": f.tick(),
                "message": {"role": "user", "content": [
                    {"type": "tool_result", "tool_use_id": "t1", "content": "updated"},
                ]},
            }),
            prompt(&mut f, &app, "rename both"),
            call(
                &mut f,
                &app,
                "t2",
                "Edit",
                json!({
                    "file_path": file, "old_string": "fn ", "new_string": "pub fn ", "replace_all": true,
                }),
            ),
            json!({
                "type": "user",
                "timestamp": f.tick(),
                "message": {"role": "user", "content": [
                    {"type": "tool_result", "tool_use_id": "t2", "content": "updated"},
                ]},
            }),
        ];
        append(&s, &lines);
        fs::write(
            &file,
            "pub fn a() {\n    one();\n}\n\npub fn b() {\n    two();\n}\n",
        )
        .unwrap();
        let cache = Cache::default();
        let index = f.build(&file, &cache);
        assert_eq!(
            authors(&index, &file),
            [
                row("rename both", E),
                row("-", U),
                row("-", U),
                row("-", U),
                row("rename both", E),
                row("make b call two", E),
                row("-", U),
            ]
        );
        // A read of part of the file is no copy of it.
        assert_eq!(numbered("1\tonly\n2\tthis").map(|l| l.len()), Some(2));
        assert!(numbered("5\tfrom the middle").is_none());
        assert!(numbered("no numbers").is_none());
    }

    #[test]
    fn shell_commands_that_change_files_count_but_git_brings_others_work() {
        let mut f = Fixture::new();
        let app = f.dir("app");
        let file = app.join("list.txt");
        let v1 = "alpha\nbeta\ngamma\n";
        let s = f.claude(&app, "cdcd-0001");
        let bash = |f: &mut Fixture, id: &str, command: &str| {
            call(f, &app, id, "Bash", json!({"command": command}))
        };
        let diff = |f: &mut Fixture, id: &str, lines: &[&str]| {
            json!({
                "type": "user",
                "timestamp": f.tick(),
                "message": {"role": "user", "content": [
                    {"type": "tool_result", "tool_use_id": id, "content": "", "is_error": false},
                ]},
                "toolUseResult": {"stdout": "", "bashEditDiff": {"files": [{
                    "filePath": file,
                    "hunks": [{"oldStart": 1, "oldLines": 3, "newStart": 1, "newLines": lines.len(), "lines": lines}],
                }], "moreFiles": 0}},
            })
        };
        let lines = [
            prompt(&mut f, &app, "write the list"),
            call(
                &mut f,
                &app,
                "w1",
                "Write",
                json!({"file_path": file, "content": v1}),
            ),
            result(&mut f, "w1", created(&file, v1), false),
            prompt(&mut f, &app, "shout beta with a script"),
            bash(&mut f, "b1", "python3 fix.py"),
            diff(
                &mut f,
                "b1",
                &[" alpha", "-beta", "-gamma", "+BETA", "+  gamma"],
            ),
            prompt(&mut f, &app, "merge the branch"),
            bash(&mut f, "b2", "cd app && git -C . merge feature"),
            diff(&mut f, "b2", &[" alpha", " BETA", "   gamma", "+delta"]),
        ];
        append(&s, &lines);
        fs::write(&file, "alpha\nBETA\n  gamma\ndelta\n").unwrap();
        let cache = Cache::default();
        let index = f.build(&file, &cache);
        assert_eq!(
            authors(&index, &file),
            [
                row("write the list", E),
                row("shout beta with a script", E),
                // Only reindented by the script.
                row("write the list", E),
                row("-", U),
            ]
        );
        assert_eq!(index.touched(0)[0].edits, 2);
        // The merge is the session's command but not its edit.
        assert_eq!(index.edits().len(), 3);
        let own = index.edits_by(0, &file);
        assert_eq!(own.len(), 2);
        assert_eq!(
            index.prompt(&index.edits()[own[1]]),
            Some("shout beta with a script")
        );
        assert!(carries("git merge main"));
        assert!(carries("cd x && /usr/bin/git -c a=b checkout -- f"));
        assert!(!carries("git status && git diff"));
        assert!(!carries("cargo fmt"));
    }

    #[test]
    fn a_line_you_typed_into_an_edit_is_not_the_agents_even_by_its_text() {
        let mut f = Fixture::new();
        let app = f.dir("app");
        let file = app.join("config.toml");
        let s = f.claude(&app, "cccc-4444");
        let sent = "name = \"api\"\ntimeout = 30\nretries = 5";
        let mut applied = outcome(
            &file,
            "name = \"api\"\n",
            "name = \"api\"\ntimeout = 90\nretries = 5\n",
        );
        // With no copy of the file to replay on, only the text matches.
        applied["originalFile"] = Value::Null;
        applied["userModified"] = json!(true);
        let lines = [
            prompt(&mut f, &app, "set the timeout"),
            call(
                &mut f,
                &app,
                "t1",
                "Edit",
                json!({"file_path": file, "old_string": "name = \"api\"", "new_string": sent}),
            ),
            result(&mut f, "t1", applied, false),
        ];
        append(&s, &lines);
        fs::write(&file, "name = \"api\"\ntimeout = 90\nretries = 5\n").unwrap();
        let index = f.build(&file, &Cache::default());
        assert_eq!(
            authors(&index, &file),
            [row("-", U), row("-", U), row("set the timeout", L)]
        );
    }

    #[test]
    fn a_line_you_lengthened_in_an_edit_is_not_the_agents() {
        let mut sent = Sent::default();
        sent.add_part("timeout = 30\nretries = 5\nname = \"api\"");
        // The first line of the text ends a line of the file, after what
        // was there before it; the last starts one.
        assert!(sent.holds("    timeout = 30"));
        assert!(sent.holds("let timeout = 30"));
        assert!(!sent.holds("timeout = 300"));
        assert!(sent.holds("retries = 5"));
        assert!(!sent.holds("retries = 50"));
        // What follows the last line is the file's own, or yours: it counts.
        assert!(sent.holds("name = \"api\" # yours"));
        let mut file = Sent::default();
        file.add_file("timeout = 30\nname = \"api\"");
        assert!(!file.holds("timeout = 300"));
        assert!(!file.holds("name = \"api\" # yours"));
    }

    // A long file written with a line you changed first, looked up: each
    // line is checked against what was sent once, not by reading all of it
    // again.
    #[test]
    #[ignore]
    fn amended_write_bench() {
        for new_file in [true, false] {
            for amended in [true, false] {
                amended_write(new_file, amended);
            }
        }
    }

    fn amended_write(new_file: bool, amended: bool) {
        let mut f = Fixture::new();
        let app = f.dir("app");
        let file = app.join("big.txt");
        let s = f.claude(&app, "bbbb-6000");
        let old: String = (0..6000).map(|n| format!("old line {n}\n")).collect();
        let new: String = (0..6000).map(|n| format!("new line {n}\n")).collect();
        let mut applied = if new_file {
            created(&file, &new)
        } else {
            outcome(&file, &old, &new)
        };
        applied["userModified"] = json!(amended);
        let lines = [
            prompt(&mut f, &app, "rewrite it"),
            call(
                &mut f,
                &app,
                "t1",
                "Write",
                json!({"file_path": file, "content": new}),
            ),
            result(&mut f, "t1", applied, false),
        ];
        append(&s, &lines);
        fs::write(&file, new.replace("new line 3000\n", "my line 3000\n")).unwrap();
        let index = f.build(&file, &Cache::default());
        let started = std::time::Instant::now();
        let who = authors(&index, &file);
        let took = started.elapsed();
        assert_eq!(who[0].0, "rewrite it");
        assert_eq!(who[3000].0, "-");
        println!("6000 lines, new file {new_file}, amended {amended}: looked up in {took:?}");
    }

    #[test]
    fn a_failed_edit_counts_for_nothing() {
        let mut f = Fixture::new();
        let app = f.dir("app");
        let file = app.join("a.txt");
        fs::write(&file, "one\n").unwrap();
        let s = f.claude(&app, "cccc-3333");
        let lines = [
            prompt(&mut f, &app, "try it"),
            call(
                &mut f,
                &app,
                "t1",
                "Edit",
                json!({"file_path": file, "old_string": "two", "new_string": "one"}),
            ),
            result(
                &mut f,
                "t1",
                json!("String to replace not found in file."),
                true,
            ),
        ];
        append(&s, &lines);
        let cache = Cache::default();
        let index = f.build(&file, &cache);
        assert!(index.edits().is_empty());
        assert_eq!(authors(&index, &file), [row("-", U)]);
        assert!(index.touchers(&file).is_empty());
    }

    #[test]
    fn two_sessions_on_one_file_each_keep_their_lines() {
        let mut f = Fixture::new();
        let app = f.dir("app");
        let file = app.join("notes.md");
        let v1 = "alpha line\nbeta line\ngamma line\ndelta line\n";
        let v2 = "alpha line\nbeta line\ngamma changed by the second\ndelta line\n";
        let first = f.claude(&app, "dddd-0001");
        let lines = [
            prompt(&mut f, &app, "first writes"),
            call(
                &mut f,
                &app,
                "w1",
                "Write",
                json!({"file_path": file, "content": v1}),
            ),
            result(&mut f, "w1", created(&file, v1), false),
        ];
        append(&first, &lines);
        let second = f.claude(&app, "dddd-0002");
        let lines = [
            prompt(&mut f, &app, "second edits"),
            call(
                &mut f,
                &app,
                "e1",
                "Edit",
                json!({"file_path": file, "old_string": "gamma line", "new_string": "gamma changed by the second"}),
            ),
            result(&mut f, "e1", outcome(&file, v1, v2), false),
        ];
        append(&second, &lines);
        // Then a person changes a line by hand.
        fs::write(&file, v2.replace("beta line", "beta, by hand")).unwrap();

        let cache = Cache::default();
        let index = f.build(&file, &cache);
        assert_eq!(
            authors(&index, &file),
            [
                row("first writes", E),
                row("-", U),
                row("second edits", E),
                row("first writes", E),
            ]
        );
        let names = |list: Vec<usize>| -> Vec<String> {
            list.into_iter()
                .map(|s| index.sessions()[s].session.id.clone())
                .collect()
        };
        assert_eq!(names(index.touchers(&file)), ["dddd-0002", "dddd-0001"]);
    }

    #[test]
    fn codex_patches_count_when_they_worked() {
        let mut f = Fixture::new();
        let app = f.dir("app");
        let file = app.join("tool.py");
        let r = f.codex("019a-cccc");
        let meta = json!({"timestamp": f.tick(), "type": "session_meta", "payload": {"id": "019a-cccc", "cwd": app}});
        let user = |f: &mut Fixture, text: &str| json!({"timestamp": f.tick(), "type": "event_msg", "payload": {"type": "user_message", "message": text}});
        let patch = |f: &mut Fixture, id: &str, body: &str| {
            json!({"timestamp": f.tick(), "type": "response_item", "payload": {
                "type": "custom_tool_call", "status": "completed", "call_id": id, "name": "apply_patch",
                "input": format!("*** Begin Patch\n{body}\n*** End Patch"),
            }})
        };
        let output = |f: &mut Fixture, id: &str, text: &str| {
            json!({"timestamp": f.tick(), "type": "response_item", "payload": {
                "type": "custom_tool_call_output", "call_id": id,
                "output": json!({"output": text, "metadata": {"exit_code": 0}}).to_string(),
            }})
        };
        let lines = [
            meta,
            user(&mut f, "make the tool"),
            patch(
                &mut f,
                "c1",
                "*** Add File: tool.py\n+import sys\n+\n+def main():\n+    print(sys.argv)",
            ),
            output(
                &mut f,
                "c1",
                "Success. Updated the following files:\nA tool.py\n",
            ),
            user(&mut f, "log instead"),
            patch(
                &mut f,
                "c2",
                "*** Update File: tool.py\n@@\n def main():\n-    print(sys.argv)\n+    log(sys.argv)",
            ),
            output(
                &mut f,
                "c2",
                "Success. Updated the following files:\nM tool.py\n",
            ),
            user(&mut f, "this one fails"),
            patch(
                &mut f,
                "c3",
                "*** Update File: tool.py\n@@\n-    nothing here\n+    never written",
            ),
            output(
                &mut f,
                "c3",
                "apply_patch verification failed: Failed to find expected lines",
            ),
        ];
        append(&r, &lines);
        fs::write(&file, "import sys\n\ndef main():\n    log(sys.argv)\n").unwrap();

        let cache = Cache::default();
        let index = f.build(&file, &cache);
        assert_eq!(index.edits().len(), 2);
        assert_eq!(index.sessions()[0].session.provider, Provider::Codex);
        assert_eq!(
            authors(&index, &file),
            [
                row("make the tool", E),
                row("make the tool", E),
                row("make the tool", E),
                row("log instead", E),
            ]
        );
    }

    #[test]
    fn codex_patch_events_say_exactly_what_changed() {
        let mut f = Fixture::new();
        let app = f.dir("app");
        let file = app.join("x.txt");
        let r = f.codex("019a-dddd");
        let abs = file.to_string_lossy().into_owned();
        let lines = [
            json!({"timestamp": f.tick(), "type": "session_meta", "payload": {"id": "019a-dddd", "cwd": app}}),
            json!({"timestamp": f.tick(), "type": "event_msg", "payload": {"type": "user_message", "message": "start it"}}),
            json!({"timestamp": f.tick(), "type": "event_msg", "payload": {
                "type": "patch_apply_end", "call_id": "p1", "success": true,
                "changes": {abs.clone(): {"type": "add", "content": "one\ntwo\nthree\n"}},
            }}),
            json!({"timestamp": f.tick(), "type": "event_msg", "payload": {"type": "user_message", "message": "fix two"}}),
            json!({"timestamp": f.tick(), "type": "event_msg", "payload": {
                "type": "patch_apply_end", "call_id": "p2", "success": true,
                "changes": {abs.clone(): {"type": "update", "unified_diff": "@@ -1,3 +1,3 @@\n one\n-two\n+TWO\n three\n", "move_path": null}},
            }}),
            json!({"timestamp": f.tick(), "type": "event_msg", "payload": {
                "type": "patch_apply_end", "call_id": "p3", "success": false,
                "changes": {abs.clone(): {"type": "update", "unified_diff": "@@ -1 +1 @@\n-one\n+ONE\n", "move_path": null}},
            }}),
        ];
        append(&r, &lines);
        fs::write(&file, "one\nTWO\nthree\n").unwrap();
        let cache = Cache::default();
        let index = f.build(&file, &cache);
        assert_eq!(
            authors(&index, &file),
            [row("start it", E), row("fix two", E), row("start it", E)]
        );
    }

    fn codex_meta(f: &mut Fixture, id: &str, cwd: &Path) -> Value {
        json!({"timestamp": f.tick(), "type": "session_meta", "payload": {"id": id, "cwd": cwd}})
    }

    fn codex_user(f: &mut Fixture, text: &str) -> Value {
        json!({"timestamp": f.tick(), "type": "event_msg", "payload": {"type": "user_message", "message": text}})
    }

    fn codex_function(f: &mut Fixture, id: &str, name: &str, args: Value) -> Value {
        json!({"timestamp": f.tick(), "type": "response_item", "payload": {
            "type": "function_call", "name": name, "call_id": id, "arguments": args.to_string(),
        }})
    }

    fn codex_output(f: &mut Fixture, id: &str, text: &str) -> Value {
        json!({"timestamp": f.tick(), "type": "response_item", "payload": {
            "type": "function_call_output", "call_id": id, "output": text,
        }})
    }

    const WORKED: &str = "Success. Updated the following files:\nA a.py\n";

    #[test]
    fn a_codex_patch_run_in_another_folder_is_on_the_file_there() {
        let mut f = Fixture::new();
        let app = f.dir("app");
        let sub = f.dir("app/sub");
        let r = f.codex("019a-eeee");
        let add = |name: &str, line: &str| {
            format!("*** Begin Patch\n*** Add File: {name}\n+{line}\n*** End Patch\n")
        };
        let lines = [
            codex_meta(&mut f, "019a-eeee", &app),
            codex_user(&mut f, "add a"),
            codex_function(
                &mut f,
                "c1",
                "shell",
                json!({"command": ["apply_patch", add("a.py", "hello")], "workdir": sub}),
            ),
            codex_output(&mut f, "c1", WORKED),
            codex_user(&mut f, "add b"),
            codex_function(
                &mut f,
                "c2",
                "exec_command",
                json!({"cmd": format!("apply_patch <<'EOF'\n{}EOF", add("b.py", "world")), "workdir": "sub"}),
            ),
            codex_output(&mut f, "c2", WORKED),
            codex_user(&mut f, "add c"),
            json!({"timestamp": f.tick(), "type": "response_item", "payload": {
                "type": "local_shell_call", "call_id": "c3", "status": "completed",
                "action": {"type": "exec", "command": ["apply_patch", add("c.py", "again")], "working_directory": sub},
            }}),
            codex_output(&mut f, "c3", WORKED),
        ];
        append(&r, &lines);
        for (name, line) in [("a.py", "hello"), ("b.py", "world"), ("c.py", "again")] {
            fs::write(sub.join(name), format!("{line}\n")).unwrap();
            fs::write(app.join(name), format!("{line}\n")).unwrap();
        }
        let cache = Cache::default();
        for (name, asked) in [("a.py", "add a"), ("b.py", "add b"), ("c.py", "add c")] {
            let there = sub.join(name);
            let index = f.build(&there, &cache);
            assert_eq!(authors(&index, &there), [row(asked, E)], "{name}");
            // Not the file of that name in the session's own folder.
            let here = app.join(name);
            let index = f.build(&here, &cache);
            assert_eq!(authors(&index, &here), [row("-", U)], "{name}");
        }
    }

    #[test]
    fn a_prompt_that_holds_a_patch_is_still_a_prompt() {
        let mut f = Fixture::new();
        let app = f.dir("app");
        let other = f.dir("app/other");
        let file = other.join("x.txt");
        let r = f.codex("019a-ffff");
        let patch = "*** Begin Patch\n*** Add File: x.txt\n+one\n*** End Patch";
        let lines = [
            codex_meta(&mut f, "019a-ffff", &app),
            codex_user(&mut f, "first"),
            codex_user(&mut f, &format!("apply this:\n{patch}")),
            // Its instructions name the format too; its folder still counts.
            json!({"timestamp": f.tick(), "type": "turn_context", "payload": {
                "cwd": other, "user_instructions": format!("Patches look like {patch}"),
            }}),
            codex_function(&mut f, "c1", "apply_patch", json!({"input": patch})),
            codex_output(&mut f, "c1", WORKED),
        ];
        append(&r, &lines);
        fs::write(&file, "one\n").unwrap();
        let index = f.build(&file, &Cache::default());
        assert_eq!(
            authors(&index, &file),
            [row(&format!("apply this: {patch}").replace('\n', " "), E)]
        );
    }

    // A patch_apply_end event that worked.
    fn codex_applied_event(f: &mut Fixture, id: &str, changes: Value) -> Value {
        json!({"timestamp": f.tick(), "type": "event_msg", "payload": {
            "type": "patch_apply_end", "call_id": id, "success": true, "changes": changes,
        }})
    }

    fn text_of(path: &Path) -> String {
        path.to_string_lossy().into_owned()
    }

    fn codex_moved(f: &mut Fixture, id: &str, from: &Path, to: &Path, diff: &str) -> Value {
        codex_applied_event(
            f,
            id,
            json!({text_of(from): {"type": "update", "unified_diff": diff, "move_path": to}}),
        )
    }

    #[test]
    fn the_sessions_that_wrote_a_moved_file_are_found_at_its_new_path() {
        let mut f = Fixture::new();
        let app = f.dir("app");
        let (tool, cli) = (app.join("tool.py"), app.join("cli.py"));
        let first = f.codex("019a-0001");
        let lines = [
            codex_meta(&mut f, "019a-0001", &app),
            codex_user(&mut f, "make the tool"),
            codex_applied_event(
                &mut f,
                "p1",
                json!({text_of(&tool): {"type": "add", "content": "a\nb\nc\n"}}),
            ),
        ];
        append(&first, &lines);
        let second = f.codex("019a-0002");
        let lines = [
            codex_meta(&mut f, "019a-0002", &app),
            codex_user(&mut f, "rename it"),
            codex_moved(&mut f, "p2", &tool, &cli, "@@ -3 +3,2 @@\n c\n+d\n"),
        ];
        append(&second, &lines);
        fs::write(&cli, "a\nb\nc\nd\n").unwrap();
        let index = f.build(&cli, &Cache::default());
        assert_eq!(
            authors(&index, &cli),
            [
                row("make the tool", E),
                row("make the tool", E),
                row("make the tool", E),
                row("rename it", E),
            ]
        );
        let touchers = index.touchers(&cli);
        assert_eq!(touchers.len(), 2);
        for s in touchers {
            assert!(!index.edits_by(s, &cli).is_empty());
        }
    }

    #[test]
    fn a_file_moved_away_and_back_keeps_who_wrote_it() {
        let mut f = Fixture::new();
        let app = f.dir("app");
        let (a, b) = (app.join("a.txt"), app.join("b.txt"));
        let r = f.codex("019a-0003");
        let lines = [
            codex_meta(&mut f, "019a-0003", &app),
            codex_user(&mut f, "start"),
            codex_applied_event(
                &mut f,
                "p1",
                json!({text_of(&a): {"type": "add", "content": "one\n"}}),
            ),
            codex_user(&mut f, "to b"),
            codex_moved(&mut f, "p2", &a, &b, "@@ -1 +1,2 @@\n one\n+two\n"),
            codex_user(&mut f, "back to a"),
            codex_moved(
                &mut f,
                "p3",
                &b,
                &a,
                "@@ -1,2 +1,3 @@\n one\n two\n+three\n",
            ),
        ];
        append(&r, &lines);
        fs::write(&a, "one\ntwo\nthree\n").unwrap();
        let index = f.build(&a, &Cache::default());
        assert_eq!(
            authors(&index, &a),
            [row("start", E), row("to b", E), row("back to a", E)]
        );
        // Changed there, then moved on again: what it got both times it
        // was at a.txt counts.
        let lines = [
            codex_user(&mut f, "add four"),
            codex_applied_event(
                &mut f,
                "p4",
                json!({text_of(&a): {"type": "update", "unified_diff": "@@ -3 +3,2 @@\n three\n+four\n", "move_path": null}}),
            ),
            codex_user(&mut f, "to b again"),
            codex_moved(&mut f, "p5", &a, &b, "@@ -4 +4,2 @@\n four\n+five\n"),
        ];
        append(&r, &lines);
        fs::remove_file(&a).unwrap();
        fs::write(&b, "one\ntwo\nthree\nfour\nfive\n").unwrap();
        let index = f.build(&b, &Cache::default());
        assert_eq!(
            authors(&index, &b),
            [
                row("start", E),
                row("to b", E),
                row("back to a", E),
                row("add four", E),
                row("to b again", E),
            ]
        );
    }

    #[test]
    fn a_stub_left_where_a_file_moved_from_is_not_the_moved_file() {
        let mut f = Fixture::new();
        let app = f.dir("app");
        let (a, b) = (app.join("a.py"), app.join("b.py"));
        let r = f.codex("019a-0004");
        let add = "*** Begin Patch\n*** Add File: a.py\n+one\n+two\n*** End Patch";
        let moved = "*** Begin Patch\n*** Update File: a.py\n*** Move to: b.py\n@@\n one\n-two\n+TWO\n*** Add File: a.py\n+from b import *\n*** End Patch";
        let lines = [
            codex_meta(&mut f, "019a-0004", &app),
            codex_user(&mut f, "write it"),
            codex_function(&mut f, "c1", "apply_patch", json!({"input": add})),
            codex_output(&mut f, "c1", WORKED),
            codex_user(&mut f, "move it"),
            codex_function(&mut f, "c2", "apply_patch", json!({"input": moved})),
            codex_output(&mut f, "c2", WORKED),
        ];
        append(&r, &lines);
        fs::write(&a, "from b import *\n").unwrap();
        fs::write(&b, "one\nTWO\n").unwrap();
        let cache = Cache::default();
        let index = f.build(&b, &cache);
        assert_eq!(authors(&index, &b), [row("write it", E), row("move it", E)]);
        let index = f.build(&a, &cache);
        assert_eq!(authors(&index, &a), [row("move it", E)]);
    }

    #[test]
    fn what_an_agent_read_before_a_move_is_a_copy_of_the_moved_file() {
        let mut f = Fixture::new();
        let app = f.dir("app");
        let (lib, main) = (app.join("lib.rs"), app.join("main.rs"));
        let shown = "1\tfn a() {\n2\t    one();\n3\t}\n";
        let s = f.claude(&app, "baba-0002");
        let lines = [
            prompt(&mut f, &app, "make a call two"),
            call(&mut f, &app, "r1", "Read", json!({"file_path": lib})),
            json!({
                "type": "user",
                "timestamp": f.tick(),
                "message": {"role": "user", "content": [
                    {"type": "tool_result", "tool_use_id": "r1", "content": shown},
                ]},
            }),
            // No patch: only the copy it read places it.
            call(
                &mut f,
                &app,
                "t1",
                "Edit",
                json!({"file_path": lib, "old_string": "one();", "new_string": "two();"}),
            ),
            json!({
                "type": "user",
                "timestamp": f.tick(),
                "message": {"role": "user", "content": [
                    {"type": "tool_result", "tool_use_id": "t1", "content": "updated"},
                ]},
            }),
        ];
        append(&s, &lines);
        let r = f.codex("019a-0004");
        let lines = [
            codex_meta(&mut f, "019a-0004", &app),
            codex_user(&mut f, "move it"),
            codex_moved(&mut f, "p1", &lib, &main, "@@ -3 +3,2 @@\n }\n+// main\n"),
        ];
        append(&r, &lines);
        fs::write(&main, "fn a() {\n    two();\n}\n// main\n").unwrap();
        let index = f.build(&main, &Cache::default());
        assert_eq!(
            authors(&index, &main),
            [
                row("-", U),
                row("make a call two", E),
                row("-", U),
                row("move it", E),
            ]
        );
    }

    #[test]
    fn an_agents_edits_are_its_sessions_with_your_prompt() {
        let mut f = Fixture::new();
        let home = f.home.path().to_path_buf();
        let app = f.dir("Coding/app");
        let file = app.join("lib.rs");
        // Started in ~, it ran an agent that worked in the project.
        let main = f.claude(&home, "eeee-0001");
        append(
            &main,
            &[prompt(&mut f, &home, "have an agent write lib.rs")],
        );
        let agent = main
            .with_extension("")
            .join("subagents/workflows/wf_1/agent-a1.jsonl");
        fs::create_dir_all(agent.parent().unwrap()).unwrap();
        let content = "pub fn lib() {}\n";
        append(
            &agent,
            &[prompt(&mut f, &app, "a task the agent was given")],
        );
        // You go on talking to the session while its agent works.
        append(&main, &[prompt(&mut f, &home, "meanwhile, something else")]);
        let lines = [
            call(
                &mut f,
                &app,
                "t1",
                "Write",
                json!({"file_path": file, "content": content}),
            ),
            result(&mut f, "t1", created(&file, content), false),
        ];
        append(&agent, &lines);
        fs::write(&file, content).unwrap();
        let cache = Cache::default();
        let index = f.build(&file, &cache);
        assert_eq!(index.sessions()[0].session.id, "eeee-0001");
        assert_eq!(index.sessions()[0].transcripts, 2);
        assert_eq!(
            authors(&index, &file),
            [row("have an agent write lib.rs", E)]
        );
    }

    pub(crate) fn git(dir: &Path, args: &[&str]) -> bool {
        Command::new("git")
            .arg("-C")
            .arg(dir)
            .args([
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "-c",
                "init.defaultBranch=main",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(args)
            .output()
            .is_ok_and(|o| o.status.success())
    }

    #[test]
    fn work_done_in_worktrees_is_found_in_the_clone() {
        let mut f = Fixture::new();
        let repo = f.dir("api");
        if !git(&repo, &["init", "-q"]) {
            return;
        }
        fs::write(repo.join("a.rs"), "base\n").unwrap();
        assert!(git(&repo, &["add", "a.rs"]));
        assert!(git(&repo, &["commit", "-qm", "a"]));
        let live = crate::git::worktree_path(&repo, "fix");
        crate::git::add_worktree(&repo, "fix", &live, "HEAD").unwrap();
        // One worktree still there, one removed after its work was merged.
        let gone = repo.join(".claude/worktrees/old");
        let v_live = "base\nfrom the live worktree\n";
        let v_gone = "base\nfrom the live worktree\nfrom the gone worktree\n";
        let s = f.claude(&live, "ffff-0001");
        let lines = [
            prompt(&mut f, &live, "live work"),
            call(
                &mut f,
                &live,
                "t1",
                "Edit",
                json!({"file_path": live.join("a.rs"), "old_string": "base", "new_string": "base\nfrom the live worktree"}),
            ),
            result(
                &mut f,
                "t1",
                outcome(&live.join("a.rs"), "base\n", v_live),
                false,
            ),
        ];
        append(&s, &lines);
        let s = f.claude(&gone, "ffff-0002");
        let lines = [
            prompt(&mut f, &gone, "gone work"),
            call(
                &mut f,
                &gone,
                "t2",
                "Edit",
                json!({"file_path": gone.join("a.rs"), "old_string": "x", "new_string": "y"}),
            ),
            result(
                &mut f,
                "t2",
                outcome(&gone.join("a.rs"), v_live, v_gone),
                false,
            ),
        ];
        append(&s, &lines);
        // Both merged into the clone, which a person then added to.
        fs::write(repo.join("a.rs"), format!("{v_gone}by hand\n")).unwrap();

        let cache = Cache::default();
        let index = f.build(&repo.join("a.rs"), &cache);
        assert_eq!(
            index.place(&gone.join("a.rs")),
            Some((gone.clone(), PathBuf::from("a.rs")))
        );
        assert_eq!(
            authors(&index, &repo.join("a.rs")),
            [
                row("-", U),
                row("live work", E),
                row("gone work", E),
                row("-", U)
            ]
        );
    }

    #[test]
    fn a_second_lookup_reads_only_what_changed() {
        let mut f = Fixture::new();
        let app = f.dir("app");
        let file = app.join("a.txt");
        let s = f.claude(&app, "abab-0001");
        let lines = [
            prompt(&mut f, &app, "write a"),
            call(
                &mut f,
                &app,
                "t1",
                "Write",
                json!({"file_path": file, "content": "a\n"}),
            ),
            result(&mut f, "t1", created(&file, "a\n"), false),
        ];
        append(&s, &lines);
        let other = f.claude(&app, "abab-0002");
        append(&other, &[prompt(&mut f, &app, "just talk")]);
        fs::write(&file, "a\n").unwrap();
        let cache = Cache::default();
        f.build(&file, &cache);
        assert_eq!(cache.misses(), 2);
        let index = f.build(&file, &cache);
        assert_eq!(cache.misses(), 2);
        assert_eq!(index.edits().len(), 1);
        // A transcript that grew is read again from where the last read
        // stopped; the one that did not is not read at all.
        let b = app.join("b.txt");
        let lines = [
            call(
                &mut f,
                &app,
                "t2",
                "Write",
                json!({"file_path": b, "content": "b\n"}),
            ),
            result(&mut f, "t2", created(&b, "b\n"), false),
        ];
        append(&s, &lines);
        fs::write(&b, "b\n").unwrap();
        let index = f.build(&b, &cache);
        assert_eq!(cache.misses(), 3);
        assert_eq!(authors(&index, &b), [row("write a", E)]);
        assert_eq!(authors(&index, &file), [row("write a", E)]);

        // A transcript caught part way through a line: that line waits for
        // the next read, which reads only what came after the last one.
        let c = app.join("c.txt");
        let call = call(
            &mut f,
            &app,
            "t3",
            "Write",
            json!({"file_path": c, "content": "c\n"}),
        );
        let done = result(&mut f, "t3", created(&c, "c\n"), false).to_string();
        append(&s, &[call]);
        let (head, tail) = done.split_at(done.len() / 2);
        File::options()
            .append(true)
            .open(&s)
            .and_then(|mut file| std::io::Write::write_all(&mut file, head.as_bytes()))
            .unwrap();
        fs::write(&c, "c\n").unwrap();
        let index = f.build(&b, &cache);
        assert!(index.edits().iter().all(|e| e.call != "t3"));
        File::options()
            .append(true)
            .open(&s)
            .and_then(|mut file| {
                std::io::Write::write_all(&mut file, format!("{tail}\n").as_bytes())
            })
            .unwrap();
        let before = cache.misses();
        let index = f.build(&b, &cache);
        assert_eq!(cache.misses(), before + 1);
        assert!(index.edits().iter().any(|e| e.call == "t3"));
        assert_eq!(authors(&index, &c), [row("write a", E)]);
    }

    #[test]
    fn a_session_folds_its_own_changes_together() {
        let mut f = Fixture::new();
        let app = f.dir("app");
        let file = app.join("a.txt");
        let v1 = "one\ntwo\n";
        let v2 = "one\nTWO\n";
        let v3 = "one\nTwo!\n";
        let s = f.claude(&app, "acac-0001");
        let lines = [
            prompt(&mut f, &app, "shout"),
            call(
                &mut f,
                &app,
                "t1",
                "Edit",
                json!({"file_path": file, "old_string": "two", "new_string": "TWO"}),
            ),
            result(&mut f, "t1", outcome(&file, v1, v2), false),
            call(
                &mut f,
                &app,
                "t2",
                "Edit",
                json!({"file_path": file, "old_string": "TWO", "new_string": "Two!"}),
            ),
            result(&mut f, "t2", outcome(&file, v2, v3), false),
        ];
        append(&s, &lines);
        fs::write(&file, v3).unwrap();
        let cache = Cache::default();
        let index = f.build(&file, &cache);
        let touched = index.touched(0);
        assert_eq!(touched.len(), 1);
        assert_eq!(touched[0].edits, 2);
        assert_eq!(
            touched[0].hunks,
            [Hunk {
                at: Some(1),
                above: Vec::new(),
                removed: vec!["two".into()],
                inserted: vec!["Two!".into()],
                ..Hunk::default()
            }]
        );
    }

    #[test]
    fn patches_parse_into_their_changes() {
        let patch = "*** Begin Patch\n*** Update File: src/a.rs\n@@ fn a\n keep\n-old\n+new\n+more\n tail\n*** Add File: b.txt\n+b1\n+b2\n*** Delete File: c.txt\n*** End Patch";
        let files = parse_patch(patch);
        assert_eq!(files.len(), 3);
        assert_eq!(files[0].path, "src/a.rs");
        assert_eq!(
            files[0].hunks,
            [Hunk {
                at: None,
                above: vec!["keep".into()],
                removed: vec!["old".into()],
                inserted: vec!["new".into(), "more".into()],
                seek: Some(vec![vec!["fn a".into()]]),
                below: vec!["tail".into()],
                ..Hunk::default()
            }]
        );
        assert_eq!(
            (files[1].change, files[1].hunks[0].inserted.len()),
            (Change::Whole, 2)
        );
        assert_eq!(files[2].change, Change::Deleted);

        // Two changes in one chunk: the second is found below what the
        // first put in.
        let patch = "*** Begin Patch\n*** Update File: x\n@@\n a\n-b\n+B\n c\n-d\n+D\n-e\n+E\n*** End Patch";
        let files = parse_patch(patch);
        let mut lines = lines_of(["a", "b", "c", "d", "e", "c", "d"].into_iter(), None);
        assert!(apply(&mut lines, &files[0].hunks, Some(0)));
        let text: Vec<&str> = lines.iter().map(|l| l.text.as_ref()).collect();
        assert_eq!(text, ["a", "B", "c", "D", "E", "c", "d"]);
        // A move only follows an update.
        assert!(parse_patch("*** Begin Patch\n*** Add File: a\n+x\n*** Move to: b\n").is_empty());

        let hunks = hunks_from_unified("@@ -2,3 +2,3 @@\n a\n-b\n+B\n c\n@@ -9,0 +10,1 @@\n+z\n");
        assert_eq!(hunks[0].at, Some(2));
        assert_eq!(hunks[1].at, Some(9));
        assert_eq!(hunks[1].inserted, ["z"]);
    }

    fn texts(lines: &[Line]) -> Vec<&str> {
        lines.iter().map(|l| l.text.as_ref()).collect()
    }

    // `patch`'s one file, put in `file`.
    fn patched(file: &[&str], patch: &str) -> Vec<String> {
        let files = parse_patch(&format!(
            "*** Begin Patch\n*** Update File: x\n{patch}\n*** End Patch"
        ));
        let mut lines = lines_of(file.iter().copied(), None);
        assert!(apply(&mut lines, &files[0].hunks, None), "{patch}");
        texts(&lines).into_iter().map(String::from).collect()
    }

    #[test]
    fn a_blank_line_in_a_patch_is_an_empty_line_of_the_file() {
        // Models often leave an empty context line with no space, and
        // apply_patch takes it as one. The "a", "b" lower down has no blank
        // line between them.
        assert_eq!(
            patched(&["x", "a", "", "b", "c", "a", "b"], "@@\n a\n\n-b\n+B"),
            ["x", "a", "", "B", "c", "a", "b"]
        );
        assert_eq!(patched(&["a", "", "b"], "@@\n a\n\n-b\n+B"), ["a", "", "B"]);
    }

    #[test]
    fn a_patch_goes_below_the_line_its_at_at_names() {
        let three = [
            "fn first() {",
            "    let x = 1;",
            "    x",
            "}",
            "fn second() {",
            "    let x = 1;",
            "    x",
            "}",
            "fn third() {",
            "    let x = 1;",
            "    x",
            "}",
        ];
        let after = patched(
            &three,
            "@@ fn second() {\n     let x = 1;\n-    x\n+    x + 1",
        );
        assert_eq!(
            (&*after[2], &*after[6], &*after[10]),
            ("    x", "    x + 1", "    x")
        );
        // A chunk with no line of its own is looked for below the one
        // before it, as apply_patch does.
        let after = patched(
            &three,
            "@@ fn second() {\n     let x = 1;\n-    x\n+    x + 1\n@@\n     let x = 1;\n-    x\n+    x + 2",
        );
        assert_eq!(
            (&*after[2], &*after[6], &*after[10]),
            ("    x", "    x + 1", "    x + 2")
        );
        // Several `@@` lines narrow it down in turn.
        let blocks = [
            "impl A {",
            "    fn f() {",
            "        x",
            "    }",
            "}",
            "impl B {",
            "    fn f() {",
            "        x",
            "    }",
            "}",
        ];
        let after = patched(
            &blocks,
            "@@ impl B {\n@@     fn f() {\n-        x\n+        y",
        );
        assert_eq!((&*after[2], &*after[7]), ("        x", "        y"));
    }

    #[test]
    fn a_patch_goes_where_every_line_of_its_chunk_is_as_apply_patch_puts_it() {
        // Five lines of context: only the second "old" has all of them.
        let file = ["a", "b", "c", "old", "p", "q", "a", "b", "c", "old"];
        let after = patched(&file, "@@\n p\n q\n a\n b\n c\n-old\n+new");
        assert_eq!((&*after[3], &*after[9]), ("old", "new"));
        // And the lines below it: the first "old" is followed by "p".
        let file = ["a", "old", "p", "a", "old", "z"];
        assert_eq!(
            patched(&file, "@@\n a\n-old\n+new\n z"),
            ["a", "old", "p", "a", "new", "z"]
        );
        // A later run of the chunk stays in it, even where the file further
        // down reads as the chunk does once its first run is in.
        let file = ["a", "b", "c", "d", "e", "a", "B", "c", "d", "e"];
        assert_eq!(
            patched(&file, "@@\n a\n-b\n+B\n c\n-d\n+D\n e"),
            ["a", "B", "c", "D", "e", "a", "B", "c", "d", "e"]
        );
        // A chunk that ends the file goes at its end.
        let file = ["x", "end", "x", "end"];
        assert_eq!(
            patched(&file, "@@\n x\n-end\n+END\n*** End of File"),
            ["x", "end", "x", "END"]
        );
    }

    // `patch` put in `file`, or None where kennel leaves it unplaced.
    fn placed(file: &[&str], patch: &str) -> Option<Vec<String>> {
        let files = parse_patch(&format!(
            "*** Begin Patch\n*** Update File: x\n{patch}\n*** End Patch"
        ));
        let mut lines = lines_of(file.iter().copied(), None);
        apply(&mut lines, &files[0].hunks, None)
            .then(|| texts(&lines).into_iter().map(String::from).collect())
    }

    #[test]
    fn the_next_chunk_of_a_patch_is_looked_for_below_all_of_the_one_before() {
        // The first chunk's last line, "c", is not where the second is
        // looked for.
        assert_eq!(
            patched(
                &["a", "b", "c", "d", "c", "d"],
                "@@\n a\n-b\n+B\n c\n@@\n c\n-d\n+D"
            ),
            ["a", "B", "c", "d", "c", "D"]
        );
        // A chunk that changes nothing still moves where the next one is
        // looked for.
        assert_eq!(
            patched(&["a", "x", "b", "x"], "@@\n a\n@@\n b\n-x\n+X"),
            ["a", "x", "b", "X"]
        );
        assert_eq!(
            patched(&["x", "a", "x"], "@@\n a\n@@\n-x\n+X"),
            ["x", "a", "X"]
        );
    }

    #[test]
    fn a_chunk_with_only_new_lines_goes_at_the_end_of_the_file() {
        // Wherever its `@@` line is, and above a last empty line.
        assert_eq!(
            patched(&["fn a() {", "}", "fn b() {", "}"], "@@ fn a() {\n+// new"),
            ["fn a() {", "}", "fn b() {", "}", "// new"]
        );
        assert_eq!(
            patched(&["a", "b", ""], "@@\n+c\n+d"),
            ["a", "b", "c", "d", ""]
        );
        // Its `@@` line must still be in the file.
        assert_eq!(placed(&["a"], "@@ nowhere\n+b"), None);
        // With a chunk before it that changes the last line.
        assert_eq!(
            patched(&["a", "b"], "@@\n a\n-b\n+B\n@@\n+c"),
            ["a", "B", "c"]
        );
        assert_eq!(placed(&["a", ""], "@@\n a\n-\n+x\n@@\n+c"), None);
    }

    #[test]
    fn a_patch_is_matched_exactly_before_it_is_matched_loosely() {
        // apply_patch looks for the lines as they are everywhere first,
        // then with spaces at their ends left out, and so on.
        assert_eq!(
            patched(&["a ", "2", "a", "2"], "@@\n a\n-2\n+3"),
            ["a ", "2", "a", "3"]
        );
        assert_eq!(
            patched(&["a ", "2", "b"], "@@\n a\n-2\n+3"),
            ["a ", "3", "b"]
        );
        // Typographic quotes and dashes read as plain ones, last.
        assert_eq!(
            patched(
                &["say \u{201C}hi\u{201D} \u{2014} ok", "x"],
                "@@\n say \"hi\" - ok\n-x\n+y"
            ),
            ["say \u{201C}hi\u{201D} \u{2014} ok", "y"]
        );
    }

    #[test]
    fn a_patch_that_cant_have_been_made_on_this_copy_is_left_unplaced() {
        // Its lines are not all here: kennel doesn't guess where it went.
        assert_eq!(placed(&["a", "b", "z"], "@@\n a\n-b\n+B\n c"), None);
        // A chunk that ends the file is looked for only at its end.
        assert_eq!(
            placed(&["x", "end", "y"], "@@\n x\n-end\n+END\n*** End of File"),
            None
        );
        // One that ends the file but starts above where the chunk before it
        // ended: apply_patch changes the lines they share twice.
        assert_eq!(
            placed(
                &["a", "b", "c"],
                "@@\n-a\n+A\n b\n@@\n b\n-c\n+D\n*** End of File"
            ),
            None
        );
        // A last empty line stands for the file's final newline: apply_patch
        // looks again without it.
        assert_eq!(patched(&["a", "b"], "@@\n a\n-b\n+B\n"), ["a", "B"]);
        // Unless it is one the chunk takes out, which would change what it
        // does: then kennel can't tell where it went.
        assert_eq!(placed(&["a", "b"], "@@\n a\n-b\n-"), None);
    }

    #[test]
    fn a_place_between_lines_follows_the_lines_around_it() {
        let copy = |texts: &[&str]| lines_of(texts.iter().copied(), None);
        let old = copy(&["a", "b", "c", "d"]);
        // Two lines put in at the top: every place moves down two, and the
        // top itself is now beside lines that weren't there.
        let ops = diff(&old, &copy(&["x", "y", "a", "b", "c", "d"])).ops;
        assert_eq!(follow(&ops, 2), (4, true));
        assert_eq!(follow(&ops, 4), (6, true));
        assert_eq!(follow(&ops, 0), (0, false));
        // `b` changed: the places on either side of it stay, but loose.
        let ops = diff(&old, &copy(&["a", "B", "c", "d"])).ops;
        assert_eq!(follow(&ops, 1), (1, false));
        assert_eq!(follow(&ops, 2), (2, false));
        assert_eq!(follow(&ops, 3), (3, true));
        // `b` and `c` taken out: a place between them goes to where they
        // were.
        let ops = diff(&old, &copy(&["a", "d"])).ops;
        assert_eq!(follow(&ops, 2), (1, false));
        assert_eq!(follow(&ops, 4), (2, true));
    }

    #[test]
    fn a_unified_diff_keeps_lines_that_start_like_its_headers() {
        // Taking out a `---` rule or a `-- comment`, putting in `++i;`.
        let hunks =
            hunks_from_unified("@@ -1,4 +1,4 @@\n title\n----\n--- comment\n+++i;\n body\n");
        assert_eq!(hunks.len(), 1);
        assert_eq!(hunks[0].at, Some(1));
        assert_eq!(hunks[0].removed, ["---", "-- comment"]);
        assert_eq!(hunks[0].inserted, ["++i;"]);
    }

    #[test]
    fn lines_another_edit_only_reindented_keep_who_wrote_them() {
        let mut f = Fixture::new();
        let app = f.dir("app");
        let file = app.join("a.rs");
        let v1 = "fn a() {\n    one();\n    two();\n}\n";
        let v2 = "fn a() {\n    if ready() {\n        one();\n        two();\n    }\n}\n";
        let first = f.claude(&app, "aeae-0001");
        let lines = [
            prompt(&mut f, &app, "write a"),
            call(
                &mut f,
                &app,
                "t1",
                "Write",
                json!({"file_path": file, "content": v1}),
            ),
            result(&mut f, "t1", created(&file, v1), false),
        ];
        append(&first, &lines);
        let second = f.claude(&app, "aeae-0002");
        let lines = [
            prompt(&mut f, &app, "only when ready"),
            call(
                &mut f,
                &app,
                "t2",
                "Edit",
                json!({"file_path": file, "old_string": "    one();\n    two();", "new_string": "    if ready() {\n        one();\n        two();\n    }"}),
            ),
            result(&mut f, "t2", outcome(&file, v1, v2), false),
        ];
        append(&second, &lines);
        fs::write(&file, v2).unwrap();
        let index = f.build(&file, &Cache::default());
        assert_eq!(
            authors(&index, &file),
            [
                row("write a", E),
                row("only when ready", E),
                row("write a", E),
                row("write a", E),
                row("only when ready", E),
                row("write a", E),
            ]
        );

        // Codex's patches have no copy to replay on: matched by text, a
        // line the patch took out somewhere and put back is not the
        // patch's.
        let mut f = Fixture::new();
        let app = f.dir("app");
        let file = app.join("b.rs");
        fs::write(&file, "fn b() {\n    let total = sum(items);\n}\n").unwrap();
        let s = f.codex("019a-0001");
        let patch = "*** Begin Patch\n*** Update File: b.rs\n@@\n-let total = sum(items);\n fn b() {\n+    let total = sum(items);\n }\n*** End Patch";
        let lines = [
            json!({"type": "session_meta", "timestamp": f.tick(), "payload": {"id": "019a-0001", "cwd": app}}),
            json!({"type": "event_msg", "timestamp": f.tick(), "payload": {"type": "user_message", "message": "move it in"}}),
            json!({"type": "response_item", "timestamp": f.tick(), "payload": {"type": "custom_tool_call", "call_id": "c1", "name": "apply_patch", "input": patch}}),
            json!({"type": "response_item", "timestamp": f.tick(), "payload": {"type": "custom_tool_call_output", "call_id": "c1", "output": "Success. Updated the following files:\nM b.rs"}}),
        ];
        append(&s, &lines);
        let index = f.build(&file, &Cache::default());
        assert_eq!(index.edits().len(), 1);
        assert_eq!(authors(&index, &file)[1], row("-", U));
    }

    #[test]
    fn a_stopped_build_reads_no_more_transcripts() {
        let mut f = Fixture::new();
        let app = f.dir("app");
        let file = app.join("a.txt");
        fs::write(&file, "a\n").unwrap();
        for (id, call_id) in [("abab-0001", "t1"), ("abab-0002", "t2")] {
            let s = f.claude(&app, id);
            let lines = [
                prompt(&mut f, &app, "write a"),
                call(
                    &mut f,
                    &app,
                    call_id,
                    "Write",
                    json!({"file_path": file, "content": "a\n"}),
                ),
                result(&mut f, call_id, created(&file, "a\n"), false),
            ];
            append(&s, &lines);
        }
        let progress = Progress::default();
        progress.stop();
        let cache = Cache::default();
        Index::build_with(&f.roots(), &file, &cache, &progress);
        assert_eq!(progress.get(), (0, 2));
        // A build nobody stopped reads them all.
        let progress = Progress::default();
        let index = Index::build_with(&f.roots(), &file, &cache, &progress);
        assert_eq!(progress.get(), (2, 2));
        assert_eq!(index.edits().len(), 2);
    }

    #[test]
    fn origins_are_of_the_text_read_not_of_the_file_changed_since() {
        let mut f = Fixture::new();
        let app = f.dir("app");
        let file = app.join("a.rs");
        let v1 = "fn a() {\n    one();\n}\n";
        let s = f.claude(&app, "acac-0001");
        let lines = [
            prompt(&mut f, &app, "write a"),
            call(
                &mut f,
                &app,
                "t1",
                "Write",
                json!({"file_path": file, "content": v1}),
            ),
            result(&mut f, "t1", created(&file, v1), false),
        ];
        append(&s, &lines);
        fs::write(&file, v1).unwrap();
        let index = f.build(&file, &Cache::default());
        // Another agent puts two lines on top after the copy shown was
        // read: the answer is for the lines shown.
        fs::write(&file, format!("// mine\n// mine\n{v1}")).unwrap();
        let origins = index.origins_in(&file, v1);
        assert_eq!(origins.len(), 3);
        assert!(origins.iter().all(|o| o.confidence == E));
        assert!(origins.iter().all(|o| o.edit.is_some()));
    }

    #[test]
    fn an_edit_that_does_not_fit_changes_nothing() {
        let hunk = |at: usize, old: &[&str], new: &[&str]| Hunk {
            at: Some(at),
            above: Vec::new(),
            removed: old.iter().map(|s| s.to_string()).collect(),
            inserted: new.iter().map(|s| s.to_string()).collect(),
            ..Hunk::default()
        };
        // Its second hunk is not in this copy: the first does not go in
        // alone.
        let mut lines = lines_of(["a", "b", "c", "d"].into_iter(), None);
        let hunks = [hunk(0, &["a"], &["A"]), hunk(3, &["x"], &["X"])];
        assert!(!apply(&mut lines, &hunks, Some(7)));
        let text: Vec<&str> = lines.iter().map(|l| l.text.as_ref()).collect();
        assert_eq!(text, ["a", "b", "c", "d"]);
        assert!(lines.iter().all(|l| l.by.is_none()));

        // A line a hunk only reindents keeps who wrote it.
        let mut lines = lines_of(["fn a() {", "one();", "}"].into_iter(), Some(1));
        let wrap = hunk(1, &["one();"], &["if x {", "    one();", "}"]);
        assert!(apply(&mut lines, &[wrap], Some(2)));
        let by: Vec<Option<usize>> = lines.iter().map(|l| l.by).collect();
        assert_eq!(by, [Some(1), Some(2), Some(1), Some(2), Some(1)]);
    }

    #[test]
    fn pasted_blocks_show_as_a_short_mark() {
        let pasted =
            "fix this\n\n<pasted_content id=\"1e2d\">\nerror: a\n  at b\n</pasted_content>\nplease";
        assert_eq!(
            clip(&unpasted(pasted)).as_deref(),
            Some("fix this [pasted text] please")
        );
        let cut = "look <pasted_content id=\"9\">\nlong output that never ends";
        assert_eq!(clip(&unpasted(cut)).as_deref(), Some("look [pasted text]"));
        assert_eq!(unpasted("no tags here"), "no tags here");

        let mut f = Fixture::new();
        let app = f.dir("app");
        let file = app.join("a.txt");
        let s = f.claude(&app, "adad-0001");
        let lines = [
            prompt(&mut f, &app, pasted),
            call(
                &mut f,
                &app,
                "t1",
                "Write",
                json!({"file_path": file, "content": "a\n"}),
            ),
            result(&mut f, "t1", created(&file, "a\n"), false),
        ];
        append(&s, &lines);
        fs::write(&file, "a\n").unwrap();
        let index = f.build(&file, &Cache::default());
        assert_eq!(
            authors(&index, &file),
            [row("fix this [pasted text] please", E)]
        );
    }

    #[test]
    fn an_edit_takes_whichever_time_it_can_read() {
        let mut f = Fixture::new();
        let app = f.dir("app");
        let (a, b) = (app.join("a.txt"), app.join("b.txt"));
        let s = f.claude(&app, "abab-0001");
        // A call whose time is not text, and a result with no time at all.
        let mut lines = vec![prompt(&mut f, &app, "write a")];
        let mut first = call(
            &mut f,
            &app,
            "w1",
            "Write",
            json!({"file_path": a, "content": "one\n"}),
        );
        first["timestamp"] = json!(1_790_000_000);
        lines.push(first);
        lines.push(result(&mut f, "w1", created(&a, "one\n"), false));
        lines.push(prompt(&mut f, &app, "write b"));
        lines.push(call(
            &mut f,
            &app,
            "w2",
            "Write",
            json!({"file_path": b, "content": "two\n"}),
        ));
        let mut done = result(&mut f, "w2", created(&b, "two\n"), false);
        done.as_object_mut().unwrap().remove("timestamp");
        lines.push(done);
        append(&s, &lines);
        fs::write(&a, "one\n").unwrap();
        fs::write(&b, "two\n").unwrap();
        let cache = Cache::default();
        assert_eq!(authors(&f.build(&a, &cache), &a), [row("write a", E)]);
        assert_eq!(authors(&f.build(&b, &cache), &b), [row("write b", E)]);
    }

    #[test]
    fn a_shell_diff_counts_for_its_command_however_long_it_ran() {
        let mut f = Fixture::new();
        let app = f.dir("app");
        let (out, other) = (app.join("out.txt"), app.join("other.txt"));
        let s = f.claude(&app, "acac-0001");
        let bash =
            |f: &mut Fixture, id: &str| call(f, &app, id, "Bash", json!({"command": "make"}));
        let ran = |f: &mut Fixture, id: &str, outcome: Value| {
            json!({
                "type": "user",
                "timestamp": f.tick(),
                "message": {"role": "user", "content": [
                    {"type": "tool_result", "tool_use_id": id, "content": "ok", "is_error": false},
                ]},
                "toolUseResult": outcome,
            })
        };
        let made = |file: &Path, line: &str| {
            json!({"stdout": "", "bashEditDiff": {"files": [{
                "filePath": file, "created": true,
                "hunks": [{"oldStart": 0, "oldLines": 0, "newStart": 1, "newLines": 1, "lines": [format!("+{line}")]}],
            }]}})
        };
        let mut lines = vec![prompt(&mut f, &app, "build it"), bash(&mut f, "long")];
        // More commands than are kept, each done before the long one.
        for n in 0..COMMANDS + 8 {
            let id = format!("b{n}");
            lines.push(bash(&mut f, &id));
            lines.push(ran(&mut f, &id, json!({"stdout": "ok"})));
        }
        lines.push(ran(&mut f, "long", made(&out, "built")));
        // A command kennel never saw may have been git's.
        lines.push(ran(&mut f, "unseen", made(&other, "brought in")));
        append(&s, &lines);
        fs::write(&out, "built\n").unwrap();
        fs::write(&other, "brought in\n").unwrap();
        let cache = Cache::default();
        assert_eq!(authors(&f.build(&out, &cache), &out), [row("build it", E)]);
        assert_eq!(authors(&f.build(&other, &cache), &other), [row("-", U)]);
    }

    #[test]
    fn a_codex_patch_event_that_says_no_outcome_leaves_the_calls_patch() {
        let mut f = Fixture::new();
        let app = f.dir("app");
        let file = app.join("x.txt");
        let r = f.codex("019a-0005");
        let patch = "*** Begin Patch\n*** Add File: x.txt\n+one\n*** End Patch";
        let lines = [
            codex_meta(&mut f, "019a-0005", &app),
            codex_user(&mut f, "add it"),
            codex_function(&mut f, "c1", "apply_patch", json!({"input": patch})),
            json!({"timestamp": f.tick(), "type": "event_msg", "payload": {
                "type": "patch_apply_end", "call_id": "c1", "changes": {},
            }}),
            codex_output(&mut f, "c1", WORKED),
        ];
        append(&r, &lines);
        fs::write(&file, "one\n").unwrap();
        let index = f.build(&file, &Cache::default());
        assert_eq!(authors(&index, &file), [row("add it", E)]);
    }

    #[test]
    fn only_a_codex_calls_own_output_says_its_patch_worked() {
        let mut f = Fixture::new();
        let app = f.dir("app");
        let file = app.join("x.txt");
        let r = f.codex("019a-0006");
        let patch = "*** Begin Patch\n*** Add File: x.txt\n+one\n*** End Patch";
        let lines = [
            codex_meta(&mut f, "019a-0006", &app),
            codex_user(&mut f, "add it"),
            codex_function(&mut f, "c1", "apply_patch", json!({"input": patch})),
            // Shaped like an output, but not a response item.
            json!({"timestamp": f.tick(), "type": "event_msg", "payload": {
                "type": "function_call_output", "call_id": "c1", "output": WORKED,
            }}),
            codex_output(&mut f, "c1", "apply_patch verification failed"),
        ];
        append(&r, &lines);
        fs::write(&file, "one\n").unwrap();
        let index = f.build(&file, &Cache::default());
        assert_eq!(authors(&index, &file), [row("-", U)]);
    }

    #[test]
    fn only_an_event_says_what_a_codex_patch_changed() {
        let mut f = Fixture::new();
        let app = f.dir("app");
        let file = app.join("x.txt");
        let r = f.codex("019a-0007");
        let patch = "*** Begin Patch\n*** Add File: x.txt\n+one\n*** End Patch";
        let lines = [
            codex_meta(&mut f, "019a-0007", &app),
            codex_user(&mut f, "add it"),
            codex_function(&mut f, "c1", "apply_patch", json!({"input": patch})),
            codex_output(&mut f, "c1", WORKED),
            // Shaped like a patch_apply_end that failed, but not an event.
            json!({"timestamp": f.tick(), "type": "response_item", "payload": {
                "type": "patch_apply_end", "call_id": "c1", "success": false,
            }}),
        ];
        append(&r, &lines);
        fs::write(&file, "one\n").unwrap();
        let index = f.build(&file, &Cache::default());
        assert_eq!(authors(&index, &file), [row("add it", E)]);
    }

    #[test]
    fn a_patch_hunk_that_miscounts_its_old_lines_is_no_patch() {
        let hunk = |old: usize| json!([{"oldStart": 1, "oldLines": old, "newStart": 1, "newLines": 2, "lines": [" a", "-b", "+B"]}]);
        assert!(patch_of(&hunk(2)).is_some());
        assert!(patch_of(&hunk(0)).is_none());
        assert!(patch_of(&hunk(3)).is_none());
    }

    #[test]
    fn a_transcript_its_reader_broke_on_is_left_out_until_it_changes() {
        let mut f = Fixture::new();
        let app = f.dir("app");
        let file = app.join("a.txt");
        let s = f.claude(&app, "adad-0001");
        let lines = [
            prompt(&mut f, &app, "write it"),
            call(
                &mut f,
                &app,
                "w1",
                "Write",
                json!({"file_path": file, "content": "one\n"}),
            ),
            result(&mut f, "w1", created(&file, "one\n"), false),
        ];
        append(&s, &lines);
        fs::write(&file, "one\n").unwrap();
        let cache = Cache::default();
        f.build(&file, &cache);
        assert_eq!(cache.misses(), 1);
        // Its reader panics on it: the lookup goes on without it.
        *cache.trip.lock().unwrap() = Some(s.clone());
        let index = f.build(&file, &cache);
        assert_eq!(authors(&index, &file), [row("-", U)]);
        // Fixed, but the transcript is the same: still left out.
        *cache.trip.lock().unwrap() = None;
        let index = f.build(&file, &cache);
        assert_eq!(cache.misses(), 1);
        assert_eq!(authors(&index, &file), [row("-", U)]);
        let more = prompt(&mut f, &app, "thanks");
        append(&s, &[more]);
        let index = f.build(&file, &cache);
        assert_eq!(cache.misses(), 2);
        assert_eq!(authors(&index, &file), [row("write it", E)]);
    }

    // What edits took out of `file`, newest first: the prompt, the lines,
    // the lines put in their place now, and how sure.
    fn gone_of(index: &Index, file: &Path) -> Vec<(String, Vec<String>, Vec<usize>, Confidence)> {
        (index.gone(file).unwrap().into_iter())
            .map(|g| {
                let who = index.prompt(&index.edits()[g.edit]).unwrap_or("?");
                (who.to_string(), g.lines, g.put, g.confidence)
            })
            .collect()
    }

    fn strings(lines: &[&str]) -> Vec<String> {
        lines.iter().map(|l| l.to_string()).collect()
    }

    // Claude writes `v1` whole for "write it", then makes it `v2` with an
    // Edit from `old` to `new` for `ask`, whose outcome is `patch`.
    fn written_then_edited(
        f: &mut Fixture,
        file: &Path,
        v1: &str,
        ask: &str,
        (old, new): (&str, &str),
        patch: Value,
    ) -> Vec<Value> {
        let app = file.parent().unwrap().to_path_buf();
        let edit = json!({"file_path": file, "old_string": old, "new_string": new});
        vec![
            prompt(f, &app, "write it"),
            call(
                f,
                &app,
                "w1",
                "Write",
                json!({"file_path": file, "content": v1}),
            ),
            result(f, "w1", created(file, v1), false),
            prompt(f, &app, ask),
            call(f, &app, "e1", "Edit", edit),
            result(f, "e1", patch, false),
        ]
    }

    #[test]
    fn a_line_you_took_out_of_an_edit_before_it_was_applied_is_not_the_agents() {
        let mut f = Fixture::new();
        let app = f.dir("app");
        let file = app.join("config.toml");
        let v1 = "name = 1\ntimeout = 30\nretries = 5\nport = 1\n";
        // Claude only changed the timeout; you also took out the retries.
        let v2 = "name = 1\ntimeout = 60\nport = 1\n";
        let mut patch = outcome(&file, v1, v2);
        patch["userModified"] = json!(true);
        let change = ("timeout = 30\nretries = 5", "timeout = 60\nretries = 5");
        let lines = written_then_edited(&mut f, &file, v1, "bump it", change, patch);
        append(&f.claude(&app, "cdcd-0201"), &lines);
        fs::write(&file, v2).unwrap();
        let index = f.build(&file, &Cache::default());
        assert_eq!(
            gone_of(&index, &file),
            [(
                "bump it".to_string(),
                strings(&["timeout = 30"]),
                vec![2],
                L
            )]
        );
    }

    #[test]
    fn a_line_you_deleted_outside_an_edits_old_text_is_not_the_agents() {
        let mut f = Fixture::new();
        let app = f.dir("app");
        let file = app.join("config.toml");
        let v1 = "name = 1\ntimeout = 30\nretries = 5\nport = 8080\n";
        // Claude only changed the timeout; you also deleted the port, which
        // its old text doesn't hold.
        let v2 = "name = 1\ntimeout = 60\nretries = 5\n";
        let mut patch = outcome(&file, v1, v2);
        patch["userModified"] = json!(true);
        let change = ("timeout = 30", "timeout = 60");
        let lines = written_then_edited(&mut f, &file, v1, "bump it", change, patch);
        append(&f.claude(&app, "cdcd-0203"), &lines);
        fs::write(&file, v2).unwrap();
        let index = f.build(&file, &Cache::default());
        assert_eq!(
            gone_of(&index, &file),
            [(
                "bump it".to_string(),
                strings(&["timeout = 30"]),
                vec![2],
                L
            )]
        );
    }

    #[test]
    fn a_line_you_deleted_outside_a_multi_edits_old_texts_is_not_the_agents() {
        let mut f = Fixture::new();
        let app = f.dir("app");
        let file = app.join("config.toml");
        let v1 = "name = 1\ntimeout = 30\nretries = 5\nport = 8080\n";
        let v2 = "name = 2\ntimeout = 60\nretries = 5\n";
        let mut patch = outcome(&file, v1, v2);
        patch["userModified"] = json!(true);
        let edits = json!([
            {"old_string": "name = 1", "new_string": "name = 2"},
            {"old_string": "timeout = 30", "new_string": "timeout = 60"},
        ]);
        let lines = vec![
            prompt(&mut f, &app, "write it"),
            call(
                &mut f,
                &app,
                "w1",
                "Write",
                json!({"file_path": file, "content": v1}),
            ),
            result(&mut f, "w1", created(&file, v1), false),
            prompt(&mut f, &app, "bump both"),
            call(
                &mut f,
                &app,
                "m1",
                "MultiEdit",
                json!({"file_path": file, "edits": edits}),
            ),
            result(&mut f, "m1", patch, false),
        ];
        append(&f.claude(&app, "cdcd-0204"), &lines);
        fs::write(&file, v2).unwrap();
        let index = f.build(&file, &Cache::default());
        let gone = gone_of(&index, &file);
        assert!(
            gone.iter()
                .all(|g| !g.1.contains(&"port = 8080".to_string())),
            "{gone:?}"
        );
        let taken: Vec<String> = gone.into_iter().flat_map(|g| g.1).collect();
        assert_eq!(taken.len(), 2, "{taken:?}");
        assert!(taken.contains(&"name = 1".to_string()));
        assert!(taken.contains(&"timeout = 30".to_string()));
    }

    // `follow` and `kept_at` as they were, walking every op, to check the
    // quicker ones against.
    fn follow_by_walking(ops: &[DiffOp], at: usize) -> (usize, bool) {
        let mut above_kept = true;
        let mut end = 0;
        for op in ops {
            let (tag, old, new) = op.as_tag_tuple();
            end = new.end;
            if tag == DiffTag::Equal {
                if old.start < at && at < old.end {
                    return (new.start + at - old.start, true);
                }
                if old.start == at && !old.is_empty() {
                    return (new.start, above_kept);
                }
                above_kept = true;
                continue;
            }
            if old.start <= at && at < old.end.max(old.start + 1) {
                return (new.start, false);
            }
            above_kept = false;
        }
        (end, above_kept)
    }

    fn kept_at_by_walking(ops: &[DiffOp], n: usize) -> Option<usize> {
        ops.iter().find_map(|op| {
            let (tag, old, new) = op.as_tag_tuple();
            (tag == DiffTag::Equal && old.contains(&n)).then(|| new.start + n - old.start)
        })
    }

    #[test]
    fn places_are_followed_through_a_diff_as_walking_every_step_would() {
        let mut seed: u64 = 7;
        let mut next = |m: u64| {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 33) % m
        };
        for _ in 0..400 {
            let a: Vec<u64> = (0..next(30)).map(|_| next(6)).collect();
            let mut b = a.clone();
            for _ in 0..next(8) {
                match next(3) {
                    0 if !b.is_empty() => {
                        let at = next(b.len() as u64) as usize;
                        b.remove(at);
                    }
                    1 => {
                        let at = next(b.len() as u64 + 1) as usize;
                        b.insert(at, 10 + next(4));
                    }
                    _ if !b.is_empty() => {
                        let at = next(b.len() as u64) as usize;
                        b[at] = next(12);
                    }
                    _ => {}
                }
            }
            let copy = |v: &[u64]| {
                let texts: Vec<String> = v.iter().map(|n| format!("l{n}")).collect();
                lines_of(texts.iter().map(String::as_str), None)
            };
            let (old, new) = (copy(&a), copy(&b));
            let ops = diff(&old, &new).ops;
            // Each step starts where the one before ended, kept lines are
            // the same on both sides, and the steps cover both copies.
            let (mut o, mut n) = (0, 0);
            for op in &ops {
                let (tag, from, to) = op.as_tag_tuple();
                assert_eq!((from.start, to.start), (o, n), "{a:?} {b:?} {ops:?}");
                if tag == DiffTag::Equal {
                    assert_eq!(a[from.clone()], b[to.clone()], "{a:?} {b:?} {ops:?}");
                }
                (o, n) = (from.end, to.end);
            }
            assert_eq!((o, n), (a.len(), b.len()), "{a:?} {b:?} {ops:?}");
            for at in 0..=a.len() + 1 {
                assert_eq!(
                    follow(&ops, at),
                    follow_by_walking(&ops, at),
                    "{a:?} {b:?} {at}"
                );
                assert_eq!(
                    kept_at(&ops, at),
                    kept_at_by_walking(&ops, at),
                    "{a:?} {b:?}"
                );
            }
        }
    }

    #[test]
    fn a_place_before_a_line_taken_out_after_others_stays_on_its_line() {
        // similar names the line taken out here as if it were in the new
        // copy at 9, past the two kept lines after it at 8 and 9, and the
        // line put in after them at 10 of the old copy, inside them.
        let copy = |v: &[u64]| {
            let texts: Vec<String> = v.iter().map(|n| format!("l{n}")).collect();
            lines_of(texts.iter().map(String::as_str), None)
        };
        let old = copy(&[3, 5, 2, 4, 4, 2, 3, 3, 4, 0, 0, 1, 5, 5]);
        let new = copy(&[3, 5, 2, 4, 4, 2, 3, 3, 0, 0, 0, 1, 5, 5]);
        // As `diff` gets it from similar for the copies whole, which it now
        // only does when they share no first and last lines.
        let keys = |v: &[Line]| v.iter().map(|l| l.key).collect::<Vec<_>>();
        let raw = similar::capture_diff_slices(Algorithm::Myers, &keys(&old), &keys(&new));
        let ops = in_order(raw.into_iter().map(|op| (op, false)).collect()).ops;
        // The place before the line taken out is above the kept `0`s.
        assert_eq!(follow(&ops, 8).0, 8);
        assert_eq!(kept_at(&ops, 9), Some(8));
        assert_eq!(kept_at(&ops, 10), Some(9));
        assert_eq!(kept_at(&ops, 11), Some(11));
        // `diff` itself keeps what both start and end with, and changes
        // the one line between.
        let ops = diff(&old, &new).ops;
        assert_eq!(follow(&ops, 8), (8, false));
        assert_eq!(kept_at(&ops, 8), None);
        assert_eq!(kept_at(&ops, 9), Some(9));
    }

    // Long files with many places followed through many edits, looked up
    // with what was removed and without: what "Removed or changed here"
    // adds to a lookup. desktop/README.md gives the numbers.
    #[test]
    #[ignore]
    fn many_scattered_edits_bench() {
        // Lines, edits, and how many lines each edit changes, spread
        // through the file: a few, as most edits do, or hundreds.
        let cases = [
            (834, 2000, 3),
            (19934, 200, 3),
            (5000, 60, 500),
            (5000, 150, 1000),
            (20000, 40, 5000),
        ];
        for (n, rounds, per) in cases {
            let mut f = Fixture::new();
            let app = f.dir("app");
            let file = app.join("big.txt");
            let s = f.claude(&app, "bbbb-7000");
            let mut cur: Vec<String> = (0..n).map(|i| format!("line {i} v0")).collect();
            let text = |v: &[String]| v.iter().map(|l| format!("{l}\n")).collect::<String>();
            let v0 = text(&cur);
            let mut lines = vec![
                prompt(&mut f, &app, "write it"),
                call(
                    &mut f,
                    &app,
                    "w0",
                    "Write",
                    json!({"file_path": file, "content": v0}),
                ),
                result(&mut f, "w0", created(&file, &v0), false),
            ];
            for r in 1..=rounds {
                let before = text(&cur);
                for k in 0..per {
                    let i = (r * 7919 + k * (n / per).max(1)) % n;
                    cur[i] = format!("line {i} v{r}");
                }
                let after = text(&cur);
                let id = format!("e{r}");
                let edit = json!({"file_path": file, "old_string": "x", "new_string": "y"});
                lines.push(prompt(&mut f, &app, &format!("round {r}")));
                lines.push(call(&mut f, &app, &id, "Edit", edit));
                lines.push(result(
                    &mut f,
                    &id,
                    small_outcome(&file, &before, &after),
                    false,
                ));
            }
            append(&s, &lines);
            let now = text(&cur);
            fs::write(&file, &now).unwrap();
            let index = f.build(&file, &Cache::default());
            // The quickest of five of each, so other work on the machine
            // counts less.
            let best = |look: &dyn Fn() -> usize| {
                (0..5)
                    .map(|_| {
                        let t = std::time::Instant::now();
                        let found = look();
                        (t.elapsed(), found)
                    })
                    .min()
                    .unwrap()
            };
            let (origins, _) = best(&|| index.origins_in(&file, &now).len());
            let (both, gone) = best(&|| index.both_in(&file, &now).1.len());
            println!(
                "{n} lines, {rounds} edits of {per} lines: who wrote {origins:?}, with what was \
                 removed {both:?}, {:?} more ({gone} removed)",
                both.saturating_sub(origins)
            );
        }
    }

    // An edit's outcome as Claude logs it: the file before, and a patch of
    // hunks with three lines around each change.
    fn small_outcome(file: &Path, old: &str, new: &str) -> Value {
        let a: Vec<&str> = old.lines().collect();
        let b: Vec<&str> = new.lines().collect();
        let ops = similar::capture_diff_slices(Algorithm::Myers, &a, &b);
        let hunks: Vec<Value> = (similar::group_diff_ops(ops, 3).into_iter())
            .map(|group| {
                let mut lines = Vec::new();
                for op in &group {
                    let (tag, old, new) = op.as_tag_tuple();
                    match tag {
                        DiffTag::Equal => lines.extend(old.map(|i| format!(" {}", a[i]))),
                        DiffTag::Delete => lines.extend(old.map(|i| format!("-{}", a[i]))),
                        DiffTag::Insert => lines.extend(new.map(|j| format!("+{}", b[j]))),
                        DiffTag::Replace => {
                            lines.extend(old.map(|i| format!("-{}", a[i])));
                            lines.extend(new.map(|j| format!("+{}", b[j])));
                        }
                    }
                }
                let from = group[0].old_range().start;
                let to = group.last().unwrap().old_range().end;
                let (start, end) = (
                    group[0].new_range().start,
                    group.last().unwrap().new_range().end,
                );
                json!({
                    "oldStart": from + 1, "oldLines": to - from,
                    "newStart": start + 1, "newLines": end - start, "lines": lines,
                })
            })
            .collect();
        json!({
            "filePath": file,
            "originalFile": old,
            "structuredPatch": hunks,
            "userModified": false,
        })
    }

    #[test]
    fn the_lines_put_in_a_place_are_followed_one_by_one() {
        let mut f = Fixture::new();
        let app = f.dir("app");
        let file = app.join("a.py");
        let v1 = "head()\nold_one()\ntail()\n";
        let v2 = "head()\nnew_a()\nnew_b()\ntail()\n";
        let v3 = "head()\nnew_a()\nx1()\nx2()\nx3()\nnew_b()\ntail()\n";
        let change = ("old_one()", "new_a()\nnew_b()");
        let mut lines = written_then_edited(
            &mut f,
            &file,
            v1,
            "split it",
            change,
            outcome(&file, v1, v2),
        );
        let between = json!({"file_path": file, "old_string": "new_a()", "new_string": "new_a()\nx1()\nx2()\nx3()"});
        lines.extend([
            prompt(&mut f, &app, "add the steps"),
            call(&mut f, &app, "e2", "Edit", between),
            result(&mut f, "e2", outcome(&file, v2, v3), false),
        ]);
        append(&f.claude(&app, "cdcd-0202"), &lines);
        fs::write(&file, v3).unwrap();
        let index = f.build(&file, &Cache::default());
        // Lines went in between those put in its place, so the place is
        // only likely; the ones written later aren't among them.
        assert_eq!(
            gone_of(&index, &file),
            [(
                "split it".to_string(),
                strings(&["old_one()"]),
                vec![2, 6],
                L
            )]
        );
        let gone = &index.gone(&file).unwrap()[0];
        assert!(gone.near(6, 6) && gone.near(2, 2));
        assert!(!gone.near(3, 5) && !gone.near(7, 7));
    }

    #[test]
    fn lines_taken_out_again_after_they_were_put_back_show_once() {
        let mut f = Fixture::new();
        let app = f.dir("app");
        let file = app.join("b.py");
        let v1 = "a()\ncheck_auth()\nb()\n";
        let v2 = "a()\nb()\n";
        let change = ("a()\ncheck_auth()", "a()");
        let mut lines = written_then_edited(
            &mut f,
            &file,
            v1,
            "drop auth",
            change,
            outcome(&file, v1, v2),
        );
        // You put it back; the next edit's copy of the file has it.
        let again =
            json!({"file_path": file, "old_string": "a()\ncheck_auth()", "new_string": "a()"});
        lines.extend([
            prompt(&mut f, &app, "clean up"),
            call(&mut f, &app, "e2", "Edit", again),
            result(&mut f, "e2", outcome(&file, v1, v2), false),
        ]);
        append(&f.claude(&app, "cdcd-0203"), &lines);
        fs::write(&file, v2).unwrap();
        let index = f.build(&file, &Cache::default());
        assert_eq!(
            gone_of(&index, &file),
            [(
                "clean up".to_string(),
                strings(&["check_auth()"]),
                vec![],
                E
            )]
        );
    }

    #[test]
    fn the_same_line_taken_out_twice_in_one_place_shows_twice() {
        let mut f = Fixture::new();
        let app = f.dir("app");
        let file = app.join("b.py");
        // Two copies of the same call: one edit takes out one, the next the
        // other. Neither was put back, so both are missing now.
        let v1 = "a()\nretry()\nretry()\nb()\n";
        let v2 = "a()\nretry()\nb()\n";
        let v3 = "a()\nb()\n";
        let change = ("a()\nretry()\nretry()", "a()\nretry()");
        let mut lines = written_then_edited(
            &mut f,
            &file,
            v1,
            "retry once",
            change,
            outcome(&file, v1, v2),
        );
        let again = json!({"file_path": file, "old_string": "a()\nretry()", "new_string": "a()"});
        lines.extend([
            prompt(&mut f, &app, "no retries"),
            call(&mut f, &app, "e2", "Edit", again),
            result(&mut f, "e2", outcome(&file, v2, v3), false),
        ]);
        append(&f.claude(&app, "cdcd-0205"), &lines);
        fs::write(&file, v3).unwrap();
        let index = f.build(&file, &Cache::default());
        // The first is only likely: the line beside its place went since.
        assert_eq!(
            gone_of(&index, &file),
            [
                ("no retries".to_string(), strings(&["retry()"]), vec![], E),
                ("retry once".to_string(), strings(&["retry()"]), vec![], L),
            ]
        );
    }

    #[test]
    fn the_line_of_what_was_changed_is_the_first_line_put_in_its_place() {
        let mut f = Fixture::new();
        let app = f.dir("app");
        let file = app.join("c.py");
        let v1 = "a()\nb()\nc()\n";
        let v2 = "a()\nB()\nc()\n";
        // A line goes in right above the one put in place of `b()`.
        let v3 = "a()\nx()\nB()\nc()\n";
        let mut lines = written_then_edited(
            &mut f,
            &file,
            v1,
            "rename b",
            ("b()", "B()"),
            outcome(&file, v1, v2),
        );
        let above = json!({"file_path": file, "old_string": "a()", "new_string": "a()\nx()"});
        lines.extend([
            prompt(&mut f, &app, "add x"),
            call(&mut f, &app, "e2", "Edit", above),
            result(&mut f, "e2", outcome(&file, v2, v3), false),
        ]);
        append(&f.claude(&app, "cdcd-0206"), &lines);
        fs::write(&file, v3).unwrap();
        let index = f.build(&file, &Cache::default());
        let gone = index.gone(&file).unwrap();
        assert_eq!(gone.len(), 1, "{gone:?}");
        assert_eq!((gone[0].line, gone[0].put.clone()), (3, vec![3]));
    }

    #[test]
    fn a_file_you_deleted_and_an_agent_made_again_had_nothing_for_it_to_take_out() {
        let mut f = Fixture::new();
        let app = f.dir("app");
        let file = app.join("d.py");
        let v1 = "first()\nsecond()\n";
        let v2 = "fresh()\n";
        // You deleted the file by hand; the next Write made it anew.
        let lines = [
            prompt(&mut f, &app, "write it"),
            call(
                &mut f,
                &app,
                "w1",
                "Write",
                json!({"file_path": file, "content": v1}),
            ),
            result(&mut f, "w1", created(&file, v1), false),
            prompt(&mut f, &app, "make it again"),
            call(
                &mut f,
                &app,
                "w2",
                "Write",
                json!({"file_path": file, "content": v2}),
            ),
            result(&mut f, "w2", created(&file, v2), false),
        ];
        append(&f.claude(&app, "cdcd-0207"), &lines);
        fs::write(&file, v2).unwrap();
        let index = f.build(&file, &Cache::default());
        assert_eq!(gone_of(&index, &file), []);
        assert_eq!(authors(&index, &file), [row("make it again", E)]);
    }

    #[test]
    fn a_diff_that_runs_out_of_time_never_says_a_line_still_there_was_taken_out() {
        let mut f = Fixture::new();
        let app = f.dir("app");
        let file = app.join("big.txt");
        // 40,000 lines that repeat, so none anchors the diff, with a line
        // changed near each end: given no time, the diff settles for one
        // block in place of all the lines between them.
        let text = |top: &str, end: &str| {
            let mut lines: Vec<String> = (0..40_000).map(|n| format!("x{}", n % 50)).collect();
            lines[10] = top.to_string();
            lines[39_990] = end.to_string();
            lines.iter().map(|l| format!("{l}\n")).collect::<String>()
        };
        let v1 = text("only top", "only end");
        let v2 = text("new top", "new end");
        let lines = written_then_edited(
            &mut f,
            &file,
            &v1,
            "change both",
            ("only top", "new top"),
            outcome(&file, &v1, &v2),
        );
        append(&f.claude(&app, "cdcd-0208"), &lines);
        fs::write(&file, &v2).unwrap();
        let index = f.build(&file, &Cache::default());
        OUT_OF_TIME.with(|t| t.set(true));
        let gone = index.gone(&file).unwrap();
        OUT_OF_TIME.with(|t| t.set(false));
        let taken: Vec<&str> = (gone.iter())
            .flat_map(|g| &g.lines)
            .map(String::as_str)
            .collect();
        assert_eq!(taken, ["only top", "only end"]);
        assert!(gone.iter().all(|g| g.confidence == U), "{gone:?}");
    }

    // `n` lines that repeat, so none anchors a diff, with a line near each
    // end as given.
    fn repeating(n: usize, top: &str, end: &str) -> Vec<String> {
        let mut lines: Vec<String> = (0..n).map(|k| format!("x{}", k % 50)).collect();
        lines[10] = top.to_string();
        lines[n - 10] = end.to_string();
        lines
    }

    fn joined(lines: &[String]) -> String {
        lines.iter().map(|l| format!("{l}\n")).collect()
    }

    // A session writes `v1` whole, then, when `read`, reads the file as you
    // left it.
    fn written_then_changed(v1: &[String], v2: &[String], read: bool) -> (Fixture, PathBuf) {
        let mut f = Fixture::new();
        let app = f.dir("app");
        let file = app.join("big.txt");
        let (v1, v2) = (joined(v1), joined(v2));
        let mut lines = vec![
            prompt(&mut f, &app, "write it"),
            call(
                &mut f,
                &app,
                "w1",
                "Write",
                json!({"file_path": file, "content": v1}),
            ),
            result(&mut f, "w1", created(&file, &v1), false),
        ];
        if read {
            let shown: String = (v2.lines().enumerate())
                .map(|(n, l)| format!("{}\t{l}\n", n + 1))
                .collect();
            lines.push(prompt(&mut f, &app, "look at it"));
            lines.push(call(&mut f, &app, "r1", "Read", json!({"file_path": file})));
            lines.push(json!({
                "type": "user",
                "timestamp": f.tick(),
                "message": {"role": "user", "content": [
                    {"type": "tool_result", "tool_use_id": "r1", "content": shown},
                ]},
            }));
        }
        append(&f.claude(&app, "cdcd-0209"), &lines);
        fs::write(&file, v2).unwrap();
        (f, file)
    }

    // Who wrote each line of `file`, with all the time a diff needs and
    // with none.
    fn in_time_and_late(f: &Fixture, file: &Path) -> (Vec<Origin>, Vec<Origin>) {
        let index = f.build(file, &Cache::default());
        let found = index.origins(file).unwrap();
        assert!(found.iter().all(|o| !o.rough));
        OUT_OF_TIME.with(|t| t.set(true));
        let late = index.origins(file).unwrap();
        OUT_OF_TIME.with(|t| t.set(false));
        // What a rough diff paired is only likely, and what it couldn't
        // pair kennel couldn't tell. It says no session wrote a line only
        // where it is sure of that, as for a line put in among others.
        for (k, o) in late.iter().enumerate() {
            match o.edit {
                Some(_) => assert_ne!(o.confidence, U),
                None => assert!(o.rough || found[k].edit.is_none(), "line {}", k + 1),
            }
            if o.rough {
                assert_ne!(o.confidence, E);
            }
        }
        (found, late)
    }

    fn count(origins: &[Origin], what: impl Fn(&Origin) -> bool) -> usize {
        origins.iter().filter(|o| what(o)).count()
    }

    fn nobody(o: &Origin) -> bool {
        o.edit.is_none()
    }

    #[test]
    fn a_diff_that_runs_out_of_time_still_says_which_lines_a_session_wrote() {
        // You change a line near each end by hand.
        let (f, file) = written_then_changed(
            &repeating(40_000, "only top", "only end"),
            &repeating(40_000, "my top", "my end"),
            false,
        );
        let (found, late) = in_time_and_late(&f, &file);
        assert_eq!(count(&found, nobody), 2);
        assert_eq!(count(&late, nobody), 2);
        let likely = count(&late, |o| o.confidence == L);
        assert!(likely > 39_000, "{likely} likely");
    }

    #[test]
    fn a_read_followed_by_a_diff_that_runs_out_of_time_keeps_who_wrote_its_lines() {
        // You change a line near each end by hand, then the agent reads it:
        // under 2,000 lines, so the read counts in full (`numbered`).
        let (f, file) = written_then_changed(
            &repeating(1_900, "only top", "only end"),
            &repeating(1_900, "my top", "my end"),
            true,
        );
        let (found, late) = in_time_and_late(&f, &file);
        assert_eq!(count(&found, nobody), 2);
        assert_eq!(count(&found, |o| o.confidence == E), 1_898);
        assert_eq!(count(&late, nobody), 2);
        // Only the lines the two copies start and end with alike are sure.
        let exact = count(&late, |o| o.confidence == E);
        assert!(exact < 20, "{exact} exact");
        assert_eq!(count(&late, |o| o.confidence == L), 1_898 - exact);
    }

    #[test]
    fn a_line_put_in_or_taken_out_by_hand_costs_a_diff_out_of_time_only_that_line() {
        for (n, read) in [(40_000, false), (1_900, true)] {
            for at in [0, 12, n / 2, n - 3] {
                let v1 = repeating(n, "only top", "only end");
                // A line near each end changed, so no line between anchors
                // a diff, and one put in or taken out.
                let changed = repeating(n, "my top", "my end");
                let mut added = changed.clone();
                added.insert(at, "mine".to_string());
                let mut taken = changed;
                taken.remove(at);
                for (v2, mine) in [(added, 3), (taken, 2)] {
                    let (f, file) = written_then_changed(&v1, &v2, read);
                    let (found, late) = in_time_and_late(&f, &file);
                    let says = format!("{n} lines, at {at}, read {read}, {mine} yours");
                    assert_eq!(count(&found, nobody), mine, "{says}");
                    assert_eq!(count(&late, nobody), mine, "{says}");
                }
            }
        }
    }

    #[test]
    fn scattered_changes_out_of_time_never_call_a_sessions_lines_yours() {
        for (n, read) in [(40_000, false), (1_900, true)] {
            // Changes all over the file, so a rough diff can't pair every
            // line in place: the ones it can't must say kennel couldn't
            // tell, never that you wrote them.
            let v1 = repeating(n, "only top", "only end");
            let mut v2 = repeating(n, "my top", "my end");
            v2.insert(n / 3, "mine a".to_string());
            v2.insert(2 * n / 3, "mine b".to_string());
            v2.remove(n / 2);
            v2[n / 4] = "mine c".to_string();
            let (f, file) = written_then_changed(&v1, &v2, read);
            let (found, late) = in_time_and_late(&f, &file);
            let says = format!("{n} lines, read {read}");
            assert_eq!(count(&found, nobody), 5, "{says}");
            assert!(count(&late, |o| nobody(o) && o.rough) > 0, "{says}");
        }
    }

    #[test]
    fn lines_kennel_couldnt_place_are_a_span_of_their_own() {
        let f = Fixture::new();
        let index = f.build(&f.home.path().join("none.txt"), &Cache::default());
        let origin = |rough| Origin {
            rough,
            ..Origin::NONE
        };
        let origins = [origin(false), origin(true), origin(true), origin(false)];
        let spans = index.spans(&origins, None);
        let got: Vec<(usize, usize, bool)> =
            spans.iter().map(|s| (s.start, s.end, s.rough)).collect();
        assert_eq!(got, [(1, 1, false), (2, 3, true), (4, 4, false)]);
    }

    #[test]
    fn what_git_takes_out_is_not_a_sessions_but_a_scripts_is() {
        for (command, gone) in [("git merge feature", false), ("python3 trim.py", true)] {
            let mut f = Fixture::new();
            let app = f.dir("app");
            let file = app.join("list.txt");
            let v1 = "alpha\nbeta\ngamma\n";
            let diff = json!({"stdout": "", "bashEditDiff": {"files": [{
                "filePath": file,
                "hunks": [{"oldStart": 1, "oldLines": 3, "newStart": 1, "newLines": 2,
                    "lines": [" alpha", "-beta", " gamma"]}],
            }], "moreFiles": 0}});
            let lines = [
                prompt(&mut f, &app, "write it"),
                call(
                    &mut f,
                    &app,
                    "w1",
                    "Write",
                    json!({"file_path": file, "content": v1}),
                ),
                result(&mut f, "w1", created(&file, v1), false),
                prompt(&mut f, &app, "run it"),
                call(&mut f, &app, "b1", "Bash", json!({"command": command})),
                result(&mut f, "b1", diff, false),
            ];
            append(&f.claude(&app, "cdcd-0204"), &lines);
            fs::write(&file, "alpha\ngamma\n").unwrap();
            let index = f.build(&file, &Cache::default());
            let rows = gone_of(&index, &file);
            assert_eq!(rows.len(), usize::from(gone), "{command}");
            if gone {
                assert_eq!(rows[0].0, "run it");
                assert_eq!(rows[0].1, strings(&["beta"]));
            }
        }
    }

    #[test]
    fn reworking_what_the_same_prompt_wrote_or_a_blank_line_takes_nothing_out() {
        let mut f = Fixture::new();
        let app = f.dir("app");
        let file = app.join("c.py");
        let v1 = "keep()\ntmp()\n\nold()\n";
        let v2 = "keep()\n\nold()\n";
        let v3 = "keep()\nold()\n";
        let v4 = "keep()\n";
        let edit =
            |old: &str, new: &str| json!({"file_path": file, "old_string": old, "new_string": new});
        let lines = [
            prompt(&mut f, &app, "write it"),
            call(
                &mut f,
                &app,
                "w1",
                "Write",
                json!({"file_path": file, "content": v1}),
            ),
            result(&mut f, "w1", created(&file, v1), false),
            // The same prompt takes out a line it wrote.
            call(&mut f, &app, "e1", "Edit", edit("keep()\ntmp()", "keep()")),
            result(&mut f, "e1", outcome(&file, v1, v2), false),
            prompt(&mut f, &app, "tidy"),
            call(
                &mut f,
                &app,
                "e2",
                "Edit",
                edit("keep()\n\nold()", "keep()\nold()"),
            ),
            result(&mut f, "e2", outcome(&file, v2, v3), false),
            prompt(&mut f, &app, "drop old"),
            call(&mut f, &app, "e3", "Edit", edit("keep()\nold()", "keep()")),
            result(&mut f, "e3", outcome(&file, v3, v4), false),
        ];
        append(&f.claude(&app, "cdcd-0205"), &lines);
        fs::write(&file, v4).unwrap();
        let index = f.build(&file, &Cache::default());
        // What an earlier prompt wrote counts.
        assert_eq!(
            gone_of(&index, &file),
            [("drop old".to_string(), strings(&["old()"]), vec![], E)]
        );
    }

    #[test]
    fn lines_a_file_written_whole_took_out_are_found() {
        let mut f = Fixture::new();
        let app = f.dir("app");
        let file = app.join("d.py");
        let v1 = "one()\ntwo()\nthree()\n";
        let v2 = "one()\nthree()\n";
        let rewrote = json!({"type": "update", "filePath": file, "content": v2, "structuredPatch": [], "originalFile": v1});
        let lines = [
            prompt(&mut f, &app, "write it"),
            call(
                &mut f,
                &app,
                "w1",
                "Write",
                json!({"file_path": file, "content": v1}),
            ),
            result(&mut f, "w1", created(&file, v1), false),
            prompt(&mut f, &app, "rewrite it"),
            call(
                &mut f,
                &app,
                "w2",
                "Write",
                json!({"file_path": file, "content": v2}),
            ),
            result(&mut f, "w2", rewrote, false),
        ];
        append(&f.claude(&app, "cdcd-0206"), &lines);
        fs::write(&file, v2).unwrap();
        let index = f.build(&file, &Cache::default());
        assert_eq!(
            gone_of(&index, &file),
            [("rewrite it".to_string(), strings(&["two()"]), vec![], L)]
        );
    }

    #[test]
    fn of_a_block_moved_with_one_line_changed_only_the_changed_line_is_gone() {
        let mut f = Fixture::new();
        let app = f.dir("app");
        let file = app.join("m.py");
        let block = "alpha_one()\nalpha_two()\nalpha_three()\n";
        let filler: String = (1..=10).map(|n| format!("filler_{n}()\n")).collect();
        let v1 = format!("{block}{filler}");
        let v2 = format!("{filler}alpha_one()\nalpha_two(changed)\nalpha_three()\n");
        let lines = written_then_edited(
            &mut f,
            &file,
            &v1,
            "move it",
            (block, "x"),
            outcome(&file, &v1, &v2),
        );
        append(&f.claude(&app, "cdcd-0301"), &lines);
        fs::write(&file, &v2).unwrap();
        let index = f.build(&file, &Cache::default());
        // The other two are in the file, below: which copy is the one it
        // took out is a guess, so this is only likely.
        assert_eq!(
            gone_of(&index, &file),
            [("move it".to_string(), strings(&["alpha_two()"]), vec![], L)]
        );
    }

    #[test]
    fn a_line_you_put_back_after_an_edit_took_it_out_is_not_listed() {
        let mut f = Fixture::new();
        let app = f.dir("app");
        let file = app.join("k.py");
        let v1 = "a()\nkeep_b()\nkeep_c()\nkeep_d()\nz()\n";
        let v2 = "a()\nz()\n";
        let lines = written_then_edited(
            &mut f,
            &file,
            v1,
            "drop them",
            ("keep_b()\nkeep_c()\nkeep_d()\n", ""),
            outcome(&file, v1, v2),
        );
        append(&f.claude(&app, "cdcd-0302"), &lines);
        // You put one of them back by hand.
        fs::write(&file, "a()\nkeep_c()\nz()\n").unwrap();
        let index = f.build(&file, &Cache::default());
        assert_eq!(
            gone_of(&index, &file),
            [(
                "drop them".to_string(),
                strings(&["keep_b()", "keep_d()"]),
                vec![],
                L
            )]
        );
    }

    #[test]
    fn blank_lines_go_with_a_part_of_a_block_only_between_lines_still_gone() {
        // As `Tracker::edited` and `count_had` leave it, with each line in
        // the copy the edit went in on once.
        let taken = |lines: &[&str]| {
            let run: Vec<u64> = (lines.iter())
                .filter(|l| !trivial(l))
                .map(|l| key(l))
                .collect();
            let mut taken = [Taken {
                edit: 0,
                lines: strings(lines),
                run,
                had: Vec::new(),
                put: vec![],
                at: 0,
                confidence: E,
            }];
            count_had(&mut taken, &lines_of(lines.iter().copied(), None));
            let [t] = taken;
            t
        };
        let block = ["", "one()", "", "two()", "}", "back()", "", "three()", ""];
        let mut now: HashMap<u64, usize, BuildHasherDefault<KeyHasher>> = HashMap::default();
        now.insert(key("back()"), 1);
        assert_eq!(
            still_gone(taken(&block), &now),
            Some((strings(&["one()", "", "two()", "three()"]), false))
        );
        now.clear();
        assert_eq!(
            still_gone(taken(&block), &now),
            Some((strings(&block), true))
        );
        for l in ["one()", "two()", "back()", "three()"] {
            now.insert(key(l), 1);
        }
        assert_eq!(still_gone(taken(&block), &now), None);
        // Two copies of a line taken out, and one of them back.
        now.clear();
        now.insert(key("again()"), 1);
        assert_eq!(
            still_gone(taken(&["again()", "again()"]), &now),
            Some((strings(&["again()"]), false))
        );
    }

    // Claude writes `v1` whole, you delete a line of it by hand, and Claude
    // writes it whole again as `v2`, logged with `original` as the file it
    // replaced and no patch.
    fn rewritten_after_you_deleted_a_line(
        original: Option<&str>,
    ) -> Vec<(String, Vec<String>, Vec<usize>, Confidence)> {
        let mut f = Fixture::new();
        let app = f.dir("app");
        let file = app.join("w.py");
        let v1 = "keep()\nmine_to_delete()\nend()\n";
        let v2 = "keep()\nend()\nnew_one()\n";
        let rewrote = json!({"type": "update", "filePath": file, "content": v2,
            "structuredPatch": [], "originalFile": original});
        let lines = [
            prompt(&mut f, &app, "write it"),
            call(
                &mut f,
                &app,
                "w1",
                "Write",
                json!({"file_path": file, "content": v1}),
            ),
            result(&mut f, "w1", created(&file, v1), false),
            prompt(&mut f, &app, "add one"),
            call(
                &mut f,
                &app,
                "w2",
                "Write",
                json!({"file_path": file, "content": v2}),
            ),
            result(&mut f, "w2", rewrote, false),
        ];
        append(&f.claude(&app, "cdcd-0303"), &lines);
        fs::write(&file, v2).unwrap();
        let index = f.build(&file, &Cache::default());
        gone_of(&index, &file)
    }

    #[test]
    fn a_line_you_deleted_before_a_file_was_written_whole_is_not_the_agents() {
        assert_eq!(
            rewritten_after_you_deleted_a_line(Some("keep()\nend()\n")),
            []
        );
        // With no copy of the file it replaced, kennel can't tell.
        assert_eq!(
            rewritten_after_you_deleted_a_line(None),
            [(
                "add one".to_string(),
                strings(&["mine_to_delete()"]),
                vec![],
                U
            )]
        );
    }

    #[test]
    fn outcomes_in_a_shape_kennel_doesnt_know_count_toward_leaving_a_session_unread() {
        let mut f = Fixture::new();
        let app = f.dir("app");
        let file = app.join("e.py");
        let edit = |old: &str| json!({"file_path": file, "old_string": old, "new_string": "x"});
        let lines = [
            prompt(&mut f, &app, "change it"),
            call(&mut f, &app, "e1", "Edit", edit("a")),
            // A result whose message holds no content kennel can read, and
            // one that isn't the shape of a result at all.
            json!({"type": "user", "timestamp": f.tick(), "message": {"role": "user"},
                "result": {"type": "tool_result", "tool_use_id": "e1"}}),
            call(&mut f, &app, "e2", "Edit", edit("b")),
            json!({"type": "user", "timestamp": f.tick(), "message": 5,
                "result": {"type": "tool_result", "tool_use_id": "e2"}}),
        ];
        append(&f.claude(&app, "cdcd-0207"), &lines);
        fs::write(&file, "x\n").unwrap();
        let index = f.build(&file, &Cache::default());
        let unread = index.sessions()[0].unread.as_ref().unwrap();
        assert_eq!((unread.tally.known, unread.tally.unknown), (2, 2));
    }

    #[test]
    fn a_session_kennel_read_no_edit_of_is_named_beside_every_file() {
        let mut f = Fixture::new();
        let app = f.dir("app");
        let file = app.join("f.py");
        let odd = json!({"target": {"path": file}, "find": "a", "replace": "b"});
        let lines = [
            prompt(&mut f, &app, "change it"),
            call(&mut f, &app, "e1", "Edit", odd.clone()),
            call(&mut f, &app, "e2", "Edit", odd),
        ];
        append(&f.claude(&app, "cdcd-0208"), &lines);
        fs::write(&file, "a\n").unwrap();
        let index = f.build(&file, &Cache::default());
        assert!(index.edits().is_empty());
        // kennel can't tell which files it edited, so it says so for any.
        assert_eq!(index.unread_near(&file).len(), 1);
        assert_eq!(index.unread_near(&app.join("other.py")).len(), 1);
    }

    #[test]
    fn a_codex_patch_counts_once_for_its_call_and_its_outcome() {
        let mut f = Fixture::new();
        let app = f.dir("app");
        let file = app.join("g.txt");
        let abs = text_of(&file);
        let r = f.codex("019a-eeee");
        let patch = |f: &mut Fixture, id: &str| {
            let body = format!("*** Begin Patch\n*** Add File: {abs}\n+one\n*** End Patch");
            codex_function(f, id, "apply_patch", json!({"input": body}))
        };
        // An outcome in a shape kennel doesn't know: changes as a list.
        let odd = |f: &mut Fixture, id: &str| {
            json!({"timestamp": f.tick(), "type": "event_msg", "payload": {
                "type": "patch_apply_end", "call_id": id, "success": true,
                "changes": [{"path": abs, "kind": "add"}],
            }})
        };
        let lines = [
            codex_meta(&mut f, "019a-eeee", &app),
            codex_user(&mut f, "make it"),
            patch(&mut f, "c1"),
            codex_applied_event(
                &mut f,
                "c1",
                json!({abs.clone(): {"type": "add", "content": "one\n"}}),
            ),
            patch(&mut f, "c2"),
            odd(&mut f, "c2"),
            odd(&mut f, "c3"),
        ];
        append(&r, &lines);
        fs::write(&file, "one\n").unwrap();
        let index = f.build(&file, &Cache::default());
        let unread = index.sessions()[0].unread.as_ref().unwrap();
        assert_eq!((unread.tally.known, unread.tally.unknown), (1, 2));
    }

    #[test]
    fn trivial_lines_go_with_the_lines_around_them() {
        assert!(trivial("   }"));
        assert!(trivial(""));
        assert!(trivial("});"));
        assert!(!trivial("x"));
        assert_eq!(key("  let a = 1;"), key("let a=1;"));
    }

    // A unified patch from `old` to `new` as Claude logs one (jsdiff's
    // structuredPatch), as one hunk over the whole file, with "\ No newline
    // at end of file" after a last line that has none.
    fn structured_patch(old: &str, new: &str) -> Value {
        let a: Vec<&str> = old.split_inclusive('\n').collect();
        let b: Vec<&str> = new.split_inclusive('\n').collect();
        let mut lines = Vec::new();
        let mut push = |mark: char, line: &str| {
            let text = line.strip_suffix('\n').unwrap_or(line);
            let text = text.strip_suffix('\r').unwrap_or(text);
            lines.push(format!("{mark}{text}"));
            if !line.ends_with('\n') {
                lines.push("\\ No newline at end of file".to_string());
            }
        };
        for op in similar::capture_diff_slices(Algorithm::Myers, &a, &b) {
            let (tag, old, new) = op.as_tag_tuple();
            match tag {
                DiffTag::Equal => old.for_each(|i| push(' ', a[i])),
                DiffTag::Delete => old.for_each(|i| push('-', a[i])),
                DiffTag::Insert => new.for_each(|j| push('+', b[j])),
                DiffTag::Replace => {
                    old.for_each(|i| push('-', a[i]));
                    new.for_each(|j| push('+', b[j]));
                }
            }
        }
        let old_start = usize::from(!a.is_empty());
        json!([{
            "oldStart": old_start, "oldLines": a.len(),
            "newStart": 1, "newLines": b.len(), "lines": lines,
        }])
    }

    // What a real Claude Edit logs: the file before, the patch, and the
    // text it swapped.
    fn edit_outcome(file: &Path, old: &str, swap: (&str, &str)) -> Value {
        let new = old.replacen(swap.0, swap.1, 1);
        json!({
            "filePath": file, "oldString": swap.0, "newString": swap.1, "replaceAll": false,
            "originalFile": old, "structuredPatch": structured_patch(old, &new), "userModified": false,
        })
    }

    #[test]
    fn a_deleted_file_is_rebuilt_byte_for_byte_from_its_last_edit() {
        let mut f = Fixture::new();
        let app = f.dir("app");
        let file = app.join("main.rs");
        let s = f.claude(&app, "rbld-0001");
        // Windows line endings and no newline at the end, kept as they are.
        let v1 = "fn main() {\r\n    start();\r\n}";
        let v2 = "fn main() {\r\n    start();\r\n    serve();\r\n}";
        let lines = [
            prompt(&mut f, &app, "write main"),
            call(
                &mut f,
                &app,
                "t1",
                "Write",
                json!({"file_path": file, "content": v1}),
            ),
            result(&mut f, "t1", created(&file, v1), false),
            prompt(&mut f, &app, "add serve"),
            call(
                &mut f,
                &app,
                "t2",
                "Edit",
                json!({"file_path": file, "old_string": "start();", "new_string": "start();\r\n    serve();"}),
            ),
            result(
                &mut f,
                "t2",
                edit_outcome(&file, v1, ("start();", "start();\r\n    serve();")),
                false,
            ),
        ];
        append(&s, &lines);
        let index = f.build(&app.join("x"), &Cache::default());
        assert_eq!(index.edited_files(), vec![file.clone()]);
        match index.rebuild(&file) {
            Rebuilt::Exact { bytes, edit } => {
                assert_eq!(bytes, v2.as_bytes());
                assert_eq!(index.prompt(&index.edits()[edit]), Some("add serve"));
            }
            refused => panic!("{refused:?}"),
        }
    }

    // What a logged `rm` took out has to be the rebuilt file to the byte
    // where its patch can tell: the last newline always, and the \r of
    // each line when the patch kept them.
    #[test]
    fn what_a_logged_rm_took_out_must_end_as_the_rebuilt_file_does() {
        let taken = |lines: &[&str]| {
            runs(
                1,
                lines.len(),
                &lines.iter().map(|l| l.to_string()).collect::<Vec<_>>(),
            )
        };
        let plain = taken(&["-one", "-two"]);
        assert!(took_out(&plain, b"one\ntwo\n"));
        assert!(!took_out(&plain, b"one\ntwo"));
        assert!(!took_out(&plain, b"one\ntwo\n\n"));
        let bare = taken(&["-one", "-two", "\\ No newline at end of file"]);
        assert!(bare[0].removed_bare);
        assert!(took_out(&bare, b"one\ntwo"));
        assert!(!took_out(&bare, b"one\ntwo\n"));
        // You changed the line endings by hand before the command.
        let crlf = taken(&["-one\r", "-two\r"]);
        assert!(took_out(&crlf, b"one\r\ntwo\r\n"));
        assert!(!took_out(&crlf, b"one\ntwo\n"));
        assert!(!took_out(&crlf, b"one\r\ntwo\n"));
        // A patch with no \r at all reads the same either way.
        assert!(took_out(&plain, b"one\r\ntwo\r\n"));
        assert!(!took_out(&plain, b""));
    }

    #[test]
    fn a_file_whose_record_cant_be_checked_is_refused() {
        let mut f = Fixture::new();
        let app = f.dir("app");
        let file = app.join("a.txt");
        let s = f.claude(&app, "rbld-0002");
        let v1 = "one\ntwo\n";
        // The fixtures' own outcome logs no swapped text to check by.
        let lines = [
            prompt(&mut f, &app, "p"),
            call(
                &mut f,
                &app,
                "t1",
                "Edit",
                json!({"file_path": file, "old_string": "two", "new_string": "2"}),
            ),
            result(&mut f, "t1", outcome(&file, v1, "one\n2\n"), false),
        ];
        append(&s, &lines);
        let index = f.build(&file, &Cache::default());
        assert!(matches!(index.rebuild(&file), Rebuilt::Refused(_)));
        // A record whose patch and swapped text disagree.
        let mut lying = edit_outcome(&file, v1, ("two", "2"));
        lying["newString"] = json!("3");
        assert!(rebuilt_from(&lying, &file).is_err());
        // A patch made on another file before it.
        let mut other = edit_outcome(&file, v1, ("two", "2"));
        other["originalFile"] = json!("zero\none\ntwo\n");
        assert!(rebuilt_from(&other, &file).is_err());
        // Text in the file twice, which Claude's Edit refuses too.
        assert!(rebuilt_from(&edit_outcome(&file, "x\nx\n", ("x", "y")), &file).is_err());
        // Mixed line endings.
        let mixed = edit_outcome(&file, "a\r\nb\nc\n", ("b", "B"));
        assert!(rebuilt_from(&mixed, &file).is_err());
        // About another file.
        assert!(
            rebuilt_from(
                &edit_outcome(Path::new("/w/b.txt"), v1, ("two", "2")),
                &file
            )
            .is_err()
        );
        // A codex patch logs no whole file.
        let mut f = Fixture::new();
        let w = f.dir("w");
        let codex_file = w.join("c.txt");
        let c = f.codex("rbld-cx");
        let patch = format!(
            "*** Begin Patch\n*** Add File: {}\n+hi\n*** End Patch",
            codex_file.display()
        );
        append(
            &c,
            &[
                codex_meta(&mut f, "rbld-cx", &w),
                codex_user(&mut f, "add c"),
                codex_function(&mut f, "p1", "apply_patch", json!({"input": patch})),
                codex_output(&mut f, "p1", "Success"),
            ],
        );
        let index = f.build(&codex_file, &Cache::default());
        if index.edited_files().contains(&codex_file) {
            assert!(matches!(index.rebuild(&codex_file), Rebuilt::Refused(_)));
        }
    }

    // Random files, with either line ending, with or without a last
    // newline, and random edits of them, logged as Claude logs them, some
    // with their record damaged: every rebuild is the file the edit really
    // wrote, byte for byte, or refused. Never a different file.
    #[test]
    fn every_rebuild_is_byte_exact_or_refused() {
        let file = Path::new("/w/f.txt");
        let mut seed = 0x2545_f491_4f6c_dd1du64;
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        let (mut exact, mut refused) = (0, 0);
        for _ in 0..2000 {
            let ending = if next() % 3 == 0 { "\r\n" } else { "\n" };
            let words = ["a", "b", "fn x", "", "  }", "let y = 1;", "ünï"];
            let count = 1 + next() as usize % 8;
            let mut old: String = (0..count)
                .map(|i| format!("{}{i}", words[next() as usize % words.len()]))
                .collect::<Vec<_>>()
                .join(ending);
            if next() % 2 == 0 {
                old.push_str(ending);
            }
            let lines: Vec<&str> = old.split(ending).filter(|l| !l.is_empty()).collect();
            let Some(&target) = lines.get(next() as usize % lines.len().max(1)) else {
                continue;
            };
            let replacement = match next() % 4 {
                0 => String::new(),
                1 => format!("{target}{ending}added"),
                2 => format!("changed{}", next() % 10),
                _ => format!("{target}{ending}"),
            };
            let truth = match old.matches(target).count() {
                1 => old.replacen(target, &replacement, 1),
                _ => String::new(),
            };
            let mut outcome = edit_outcome(file, &old, (target, &replacement));
            match next() % 6 {
                0 => outcome["newString"] = json!(format!("{replacement}!")),
                // A copy before that isn't the one the patch was made on
                // where the patch reads it.
                1 => outcome["originalFile"] = json!(old.replacen(target, "zz", 1)),
                2 => {
                    if let Some(hunk) = outcome["structuredPatch"][0]["lines"].as_array_mut() {
                        hunk.pop();
                    }
                }
                _ => {}
            }
            match rebuilt_from(&outcome, file) {
                Ok(bytes) => {
                    assert_eq!(
                        String::from_utf8(bytes).unwrap(),
                        truth,
                        "{old:?} {target:?}"
                    );
                    exact += 1;
                }
                Err(_) => refused += 1,
            }
        }
        // Both happen, so the test checks something either way.
        assert!(
            exact > 500 && refused > 300,
            "{exact} exact, {refused} refused"
        );
    }
}
