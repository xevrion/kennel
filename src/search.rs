use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;

use memchr::memmem::Finder;
use serde::Deserialize;
use serde::de::{self, Deserializer, SeqAccess, Visitor};

use crate::provider::Provider;
use crate::sessions::{Block, CodexRecord, typed};

// Searching inside transcripts, for the picker. Only what you typed and what
// the agent wrote back are searched: tool calls and their output, thinking,
// pasted images and the rest of the file are skipped. Nothing is written
// anywhere; the text read stays in an Index, in memory, until the picker
// closes.

// A transcript can grow to hundreds of MB, nearly all of it tool output and
// images. Only its last this much is read, since the newest part is what
// you most likely remember.
const FILE_CAP: u64 = 256 * 1024 * 1024;
// The message text kept per session, the newest; whole weeks of chat stay
// well under it.
const TEXT_CAP: usize = 8 * 1024 * 1024;
// The text kept over every session. Past it the newest sessions that fit
// are searched, and the list says so.
const INDEX_CAP: usize = 256 * 1024 * 1024;
// Sessions listed at most for one query.
pub const MAX_HITS: usize = 200;
// Characters of a snippet before the match, and in all.
const BEFORE: usize = 32;
const SNIPPET: usize = 160;

// One session's messages as they are read, before they are folded.
#[derive(Default)]
struct Messages {
    // Every message with its whitespace collapsed, one per line.
    text: String,
    // Where each message starts in `text`, and whether you typed it.
    turns: Vec<(usize, bool)>,
    // Whether older messages were dropped to keep within the cap.
    trimmed: bool,
}

// One session's messages, ready to search. Only the folded text is kept,
// with what folding changed beside it, so a session costs little more than
// its text once instead of twice.
#[derive(Clone, Default)]
pub struct Doc {
    // The messages in lower case (see fold), byte for byte as long, so a
    // match found here is at the same place in the text as written.
    folded: String,
    // One bit per byte of `folded`, set where an ASCII capital was lowered.
    capitals: Vec<u64>,
    // The other letters folding lowered, by where they are, in order.
    lowered: Vec<(usize, char)>,
    turns: Vec<(usize, bool)>,
    // Whether the session's start was left out, by reading only the file's
    // end or dropping its oldest messages: its first message kept is then
    // not its first prompt.
    trimmed: bool,
}

// A session that matched: a line of the message around the match.
#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub snippet: String,
    // Where the match is in `snippet`, in bytes.
    pub mark: Range<usize>,
    // Whether the match is in the session's first prompt, which is most
    // often its title too.
    pub opening: bool,
}

impl Doc {
    // None when `stop` was set before the file was read to the end, so a
    // half read session is never kept as if it were whole.
    pub fn read(provider: Provider, path: &Path, stop: &AtomicBool) -> Option<Doc> {
        Doc::read_last(provider, path, stop, FILE_CAP, TEXT_CAP)
    }

    fn read_last(
        provider: Provider,
        path: &Path,
        stop: &AtomicBool,
        file_cap: u64,
        text_cap: usize,
    ) -> Option<Doc> {
        let mut doc = Doc::default();
        doc.read_on(provider, path, 0, stop, file_cap, text_cap)?;
        Some(doc)
    }

    // Adds the messages the file holds from byte `from` on, where an earlier
    // read of it ended (0 for all of it), and at most its last `file_cap`
    // bytes: when more than that was added, what was kept is older than the
    // part read, so it goes. Returns the file's length and where the last
    // whole line read ends, the place to read on from next time, or None
    // when stopped part way.
    fn read_on(
        &mut self,
        provider: Provider,
        path: &Path,
        from: u64,
        stop: &AtomicBool,
        file_cap: u64,
        text_cap: usize,
    ) -> Option<(u64, u64)> {
        let Some((len, start, lines)) = tail(path, from, file_cap) else {
            return Some((from, from));
        };
        if start > from {
            *self = Doc::default();
            self.trimmed = true;
        }
        let mut messages = Messages::default();
        let read = match provider {
            Provider::Claude => messages.fill(lines, &Claude::new(), stop, text_cap)?,
            Provider::Codex => messages.fill(lines, &Codex::new(), stop, text_cap)?,
            Provider::Shell => 0,
        };
        messages.keep_last(text_cap);
        self.append(messages);
        self.keep_last(text_cap);
        Some((len, start + read))
    }

    #[cfg(test)]
    fn new(messages: Messages) -> Doc {
        let mut doc = Doc::default();
        doc.append(messages);
        doc
    }

    fn append(
        &mut self,
        Messages {
            text,
            turns,
            trimmed,
        }: Messages,
    ) {
        // Messages read on past the cap push out everything kept before
        // them too, so a drop here always loses the session's start.
        self.trimmed |= trimmed;
        let base = self.folded.len();
        let folded = fold(&text);
        // Reading on adds to a doc whose buffers are exactly full, and
        // growing them the usual way could double each one; size() counts
        // what they take, so grow them by what is added and no more.
        let words = (base + text.len()).div_ceil(64);
        self.capitals
            .reserve_exact(words.saturating_sub(self.capitals.len()));
        self.capitals.resize(words, 0);
        self.turns.reserve_exact(turns.len());
        self.folded.reserve_exact(folded.len());
        for ((at, was), now) in text.char_indices().zip(folded.chars()) {
            if was == now {
                continue;
            }
            if was.is_ascii() {
                set_bit(&mut self.capitals, base + at);
            } else {
                self.lowered.push((base + at, was));
            }
        }
        self.lowered.shrink_to_fit();
        self.turns
            .extend(turns.into_iter().map(|(start, user)| (base + start, user)));
        self.folded.push_str(&folded);
    }

    // Drops the oldest messages until the rest fit in `cap`, as
    // Messages::keep_last does before folding. Run after every read on, so
    // it costs a copy of the text only for a session already at its cap.
    fn keep_last(&mut self, cap: usize) {
        let Some(first) = first_kept(&self.turns, self.folded.len(), cap) else {
            return;
        };
        self.trimmed = true;
        let cut = self.turns[first].0;
        self.folded.drain(..cut);
        self.folded.shrink_to_fit();
        self.turns.drain(..first);
        self.turns.shrink_to_fit();
        for turn in &mut self.turns {
            turn.0 -= cut;
        }
        let gone = self.lowered.partition_point(|&(at, _)| at < cut);
        self.lowered.drain(..gone);
        self.lowered.shrink_to_fit();
        for letter in &mut self.lowered {
            letter.0 -= cut;
        }
        let mut capitals = vec![0; self.folded.len().div_ceil(64)];
        for (word, &bits) in self.capitals.iter().enumerate() {
            let mut bits = bits;
            while bits != 0 {
                let at = word * 64 + bits.trailing_zeros() as usize;
                bits &= bits - 1;
                if at >= cut {
                    set_bit(&mut capitals, at - cut);
                }
            }
        }
        self.capitals = capitals;
    }

    // About the bytes it takes, to keep the Index within its cap. By
    // capacity, since that is what the memory is.
    fn size(&self) -> usize {
        self.folded.capacity()
            + self.capitals.capacity() * 8
            + self.lowered.capacity() * size_of::<(usize, char)>()
            + self.turns.capacity() * size_of::<(usize, bool)>()
    }

    // The text at `range` of `folded` as it was written.
    fn written(&self, range: Range<usize>) -> String {
        let mut bytes = self.folded.as_bytes()[range.clone()].to_vec();
        for (i, byte) in bytes.iter_mut().enumerate() {
            let at = range.start + i;
            if self.capitals[at / 64] & (1 << (at % 64)) != 0 {
                byte.make_ascii_uppercase();
            }
        }
        let first = self.lowered.partition_point(|&(at, _)| at < range.start);
        for &(at, was) in self.lowered[first..].iter() {
            if at >= range.end {
                break;
            }
            // Folding kept every letter as long, so the letter fits back
            // in its place exactly.
            let at = at - range.start;
            was.encode_utf8(&mut bytes[at..at + was.len_utf8()]);
        }
        String::from_utf8_lossy(&bytes).into_owned()
    }

    // The first match in something you typed, since that is how you
    // remember a session; else the first match at all. Your first prompt
    // comes last: it is most often the session's title, which its row
    // already shows, so a match there would only say the title again. Of a
    // session read without its start, every message you typed counts the
    // same, since none of them is the first prompt.
    pub fn find(&self, needle: &Finder) -> Option<Hit> {
        let len = needle.needle().len();
        let opening = self.opening();
        let (mut later, mut opened) = (None, None);
        for at in needle.find_iter(self.folded.as_bytes()) {
            let turn = self.turns.partition_point(|&(start, _)| start <= at) - 1;
            if Some(turn) == opening {
                opened.get_or_insert((turn, at));
            } else if self.turns[turn].1 {
                return Some(self.snippet(turn, at..at + len));
            } else {
                later.get_or_insert((turn, at));
            }
        }
        later
            .or(opened)
            .map(|(turn, at)| self.snippet(turn, at..at + len))
    }

    // The turn that holds your first prompt, when it was read.
    fn opening(&self) -> Option<usize> {
        let first = self.turns.iter().position(|&(_, user)| user);
        first.filter(|_| !self.trimmed)
    }

    fn snippet(&self, turn: usize, hit: Range<usize>) -> Hit {
        let start = self.turns[turn].0;
        // Less the newline that ends every message.
        let end = self.turns.get(turn + 1).map_or(self.folded.len(), |t| t.0) - 1;
        Hit {
            opening: Some(turn) == self.opening(),
            ..snippet(
                &self.written(start..end),
                hit.start - start..hit.end - start,
            )
        }
    }
}

impl Messages {
    // The bytes read in whole lines, so a line still being written is read
    // again once it is done; None when stopped part way.
    fn fill(
        &mut self,
        mut lines: impl BufRead,
        format: &impl Format,
        stop: &AtomicBool,
        text_cap: usize,
    ) -> Option<u64> {
        let mut line = Vec::new();
        let mut whole = 0;
        loop {
            // Checked per line: a search typed over must not leave readers
            // going through the rest of a big transcript.
            if stop.load(Ordering::Relaxed) {
                return None;
            }
            line.clear();
            if lines.read_until(b'\n', &mut line).unwrap_or(0) == 0 {
                return Some(whole);
            }
            let message = format.message(&line);
            // A last line with no newline is whole only if it parses; else
            // it is still being written, and is read from its start later.
            let ended = line.last() == Some(&b'\n');
            if !ended && message.is_none() {
                return Some(whole);
            }
            whole += line.len() as u64;
            if let Some((user, text)) = message {
                self.push(user, &text);
                // Trimmed in steps, not on every message, so it stays cheap.
                if self.text.len() > 2 * text_cap {
                    self.keep_last(text_cap);
                }
            }
        }
    }

    fn push(&mut self, user: bool, text: &str) {
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        if text.is_empty() {
            return;
        }
        self.turns.push((self.text.len(), user));
        self.text.push_str(&text);
        self.text.push('\n');
    }

    // Drops the oldest messages until the rest fit in `cap`. The newest one
    // stays even when it alone is bigger.
    fn keep_last(&mut self, cap: usize) {
        let Some(first) = first_kept(&self.turns, self.text.len(), cap) else {
            return;
        };
        self.trimmed = true;
        let cut = self.turns[first].0;
        self.text.drain(..cut);
        self.turns.drain(..first);
        for turn in &mut self.turns {
            turn.0 -= cut;
        }
    }
}

// The first message to keep so that the text from it on, `len` bytes in all,
// fits in `cap`, or None when it all fits. The newest message stays even
// when it alone is bigger.
fn first_kept(turns: &[(usize, bool)], len: usize, cap: usize) -> Option<usize> {
    if len <= cap || turns.is_empty() {
        return None;
    }
    let first = turns
        .partition_point(|&(start, _)| start < len - cap)
        .min(turns.len() - 1);
    (turns[first].0 > 0).then_some(first)
}

fn set_bit(bits: &mut [u64], at: usize) {
    bits[at / 64] |= 1 << (at % 64);
}

// The file from byte `from`, a line's start, or its last `cap` bytes from
// the first whole line in them when more than that comes after `from`: its
// length, where the lines start, and the lines, up to the length it had.
fn tail(path: &Path, from: u64, cap: u64) -> Option<(u64, u64, impl BufRead)> {
    let mut file = File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    let skip = len.saturating_sub(from) > cap;
    // One byte early, so a line that starts right at the cut is kept.
    let mut start = if skip { len - cap - 1 } else { from.min(len) };
    file.seek(SeekFrom::Start(start)).ok()?;
    let mut lines = BufReader::with_capacity(256 * 1024, file.take(len - start));
    if skip {
        start += lines.read_until(b'\n', &mut Vec::new()).ok()? as u64;
    }
    Some((len, start, lines))
}

// The match and what is around it, starting at a word where one starts
// shortly before it. Lines a tab printed are cut the same way
// (term::Screen::find_first).
pub(crate) fn snippet(text: &str, hit: Range<usize>) -> Hit {
    let mut from = text[..hit.start]
        .char_indices()
        .rev()
        .nth(BEFORE - 1)
        .map_or(0, |(i, _)| i);
    if from > 0
        && let Some(space) = text[from..hit.start].find(' ')
    {
        from += space + 1;
    }
    let after = SNIPPET.saturating_sub(text[from..hit.end].chars().count());
    let to = text[hit.end..]
        .char_indices()
        .nth(after)
        .map_or(text.len(), |(i, _)| hit.end + i);
    let lead = if from > 0 { "…" } else { "" };
    let tail = if to < text.len() { "…" } else { "" };
    let shift = lead.len() + hit.start - from;
    Hit {
        snippet: format!("{lead}{}{tail}", &text[from..to]),
        mark: shift..shift + hit.len(),
        opening: false,
    }
}

// Lower case for matching without regard to case. A letter whose lower case
// has another length in UTF-8 (a few, like the Kelvin sign) stays as it is, so
// a byte offset means the same place before and after.
pub fn fold(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if c.is_ascii() {
            out.push(c.to_ascii_lowercase());
            continue;
        }
        let mut lower = c.to_lowercase();
        match (lower.next(), lower.next()) {
            (Some(l), None) if l.len_utf8() == c.len_utf8() => out.push(l),
            _ => out.push(c),
        }
    }
    out
}

// What a query looks for: the words in order, matched as one literal string,
// the way messages are kept. None when there is nothing to look for.
pub fn needle(query: &str) -> Option<String> {
    let words = query.split_whitespace().collect::<Vec<_>>().join(" ");
    (!words.is_empty()).then(|| fold(&words))
}

// The transcripts read so far, kept while the picker is open, so every key
// after the first searches memory instead of the disk. A transcript that
// grew since has only what it added read, so what a live session just said
// is found too.
pub struct Index {
    // One lock per session, held while its file is read, so a search
    // started over waits for a read already going instead of reading the
    // same big file a second time beside it.
    reading: Mutex<HashMap<PathBuf, Arc<Mutex<()>>>>,
    room: Mutex<Room>,
    // The bytes the kept sessions may take in all.
    cap: usize,
}

impl Default for Index {
    fn default() -> Index {
        Index::new(INDEX_CAP)
    }
}

// The sessions kept, and the ones there was no room for. The kept ones are
// always the newest that fit: a session read for a search pushes out the
// ones after it in that search's order, oldest first, so a session started
// while the page is open is searched and the oldest kept one goes instead.
#[derive(Default)]
struct Room {
    kept: HashMap<PathBuf, Kept>,
    // The bytes they take.
    size: usize,
    // Sessions there was no room for, with their file's length and the
    // bytes they took, so they aren't read again on every key.
    refused: HashMap<PathBuf, (u64, usize)>,
}

#[derive(Clone)]
struct Kept {
    doc: Arc<Doc>,
    size: usize,
    // The file's length when it was read, and where its last whole line
    // ends, to read on from when it grows.
    len: u64,
    read_to: u64,
}

// One search's view of the Index: each target's place in its order, and
// the first target there was no room for.
struct Pass<'a> {
    rank: HashMap<&'a Path, usize>,
    // Changed only with the Index's room locked.
    cut: AtomicUsize,
    stop: &'a AtomicBool,
}

impl<'a> Pass<'a> {
    fn new(targets: &'a [(Provider, PathBuf)], stop: &'a AtomicBool) -> Pass<'a> {
        let mut rank = HashMap::with_capacity(targets.len());
        for (i, (_, path)) in targets.iter().enumerate() {
            rank.entry(path.as_path()).or_insert(i);
        }
        Pass {
            rank,
            cut: AtomicUsize::new(usize::MAX),
            stop,
        }
    }

    // A session not in this search comes after all of it.
    fn rank(&self, path: &Path) -> usize {
        self.rank.get(path).copied().unwrap_or(usize::MAX)
    }

    fn cut(&self) -> usize {
        self.cut.load(Ordering::Relaxed)
    }

    fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }
}

// What looking a session up in the Index came to.
enum Lookup {
    Doc(Arc<Doc>),
    // It isn't kept and there is no room for it.
    Full,
    Stopped,
}

impl Index {
    fn new(cap: usize) -> Index {
        Index {
            reading: Mutex::default(),
            room: Mutex::default(),
            cap,
        }
    }

    fn room(&self) -> MutexGuard<'_, Room> {
        self.room.lock().unwrap_or_else(PoisonError::into_inner)
    }

    // The session at place `i` of the pass's targets.
    fn doc(&self, pass: &Pass, i: usize, provider: Provider, path: &Path) -> Lookup {
        let reading = self
            .reading
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .entry(path.to_path_buf())
            .or_default()
            .clone();
        let _reading = reading.lock().unwrap_or_else(PoisonError::into_inner);
        // A length that moved means new messages. One gone since is
        // searched as it was read.
        let len = fs::metadata(path).map(|m| m.len()).ok();
        let kept = {
            let mut room = self.room();
            match room.kept.get(path) {
                Some(kept) if len.is_none_or(|len| len == kept.len) => {
                    return Lookup::Doc(kept.doc.clone());
                }
                Some(kept) => Some(kept.clone()),
                // Past the first that didn't fit, nothing is listed.
                None if i > pass.cut() => return Lookup::Full,
                None if room.still_no_room(self.cap, pass, i, path, len) => {
                    if pass.stopped() {
                        return Lookup::Stopped;
                    }
                    room.refuse(pass, i);
                    return Lookup::Full;
                }
                None => None,
            }
        };
        // Transcripts only grow, so only what was added is read; one that
        // was written over from the start is read again whole.
        let (mut doc, from) = match kept {
            Some(kept) if len.is_some_and(|len| len >= kept.read_to) => {
                (Doc::clone(&kept.doc), kept.read_to)
            }
            _ => (Doc::default(), 0),
        };
        let Some((len, read_to)) = doc.read_on(provider, path, from, pass.stop, FILE_CAP, TEXT_CAP)
        else {
            return Lookup::Stopped;
        };
        let mut room = self.room();
        // A search typed over leaves the room to the one after it, which
        // starts only once this flag is set.
        if pass.stopped() {
            return Lookup::Stopped;
        }
        let size = doc.size();
        let kept = Kept {
            doc: Arc::new(doc),
            size,
            len,
            read_to,
        };
        room.admit(self.cap, pass, i, path, kept)
    }
}

impl Room {
    // Keeps the session at place `i` if there is room, or room can be made
    // by pushing out sessions after it.
    fn admit(&mut self, cap: usize, pass: &Pass, i: usize, path: &Path, kept: Kept) -> Lookup {
        if let Some(old) = self.kept.remove(path) {
            self.size -= old.size;
        }
        if i < pass.cut() && self.make_room(cap, pass, i, kept.size) {
            self.refused.remove(path);
            self.size += kept.size;
            let doc = kept.doc.clone();
            self.kept.insert(path.to_path_buf(), kept);
            return Lookup::Doc(doc);
        }
        self.refused
            .insert(path.to_path_buf(), (kept.len, kept.size));
        self.refuse(pass, i);
        Lookup::Full
    }

    // The sessions that may go to make room for the one at place `i`: those
    // after it, or not in the search at all. The oldest are first.
    fn after(&self, pass: &Pass, i: usize) -> Vec<(usize, PathBuf)> {
        let mut after: Vec<_> = self
            .kept
            .keys()
            .map(|path| (pass.rank(path), path.clone()))
            .filter(|&(rank, _)| rank > i)
            .collect();
        after.sort_unstable_by_key(|&(rank, _)| Reverse(rank));
        after
    }

    fn make_room(&mut self, cap: usize, pass: &Pass, i: usize, size: usize) -> bool {
        if self.size + size <= cap {
            return true;
        }
        for (_, path) in self.after(pass, i) {
            self.evict(&path);
            if self.size + size <= cap {
                return true;
            }
        }
        false
    }

    // There is no room for the session at place `i`, so the search ends
    // there, and nothing after it stays kept unsearched.
    fn refuse(&mut self, pass: &Pass, i: usize) {
        pass.cut.fetch_min(i, Ordering::Relaxed);
        for (_, path) in self.after(pass, i) {
            self.evict(&path);
        }
    }

    fn evict(&mut self, path: &Path) {
        if let Some(kept) = self.kept.remove(path) {
            self.size -= kept.size;
            self.refused
                .insert(path.to_path_buf(), (kept.len, kept.size));
        }
    }

    // Whether a session there was no room for still has none, judged by
    // the room it took, without reading it again.
    fn still_no_room(
        &self,
        cap: usize,
        pass: &Pass,
        i: usize,
        path: &Path,
        len: Option<u64>,
    ) -> bool {
        let Some(&(was, size)) = self.refused.get(path) else {
            return false;
        };
        // One that grew needs at least what it took, up to what is kept of
        // any one session.
        let need = if len.is_none_or(|len| len == was) {
            size
        } else {
            size.min(TEXT_CAP)
        };
        let after: usize = self
            .kept
            .iter()
            .filter(|(path, _)| pass.rank(path) > i)
            .map(|(_, kept)| kept.size)
            .sum();
        self.size - after + need > cap
    }
}

// How a search ended.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum End {
    // Every target was searched and every match listed.
    All,
    // More than MAX_HITS matched; the first MAX_HITS are listed.
    More,
    // Only the first this many targets fit in memory and were searched.
    Newest(usize),
}

// What reading one target came to.
enum Outcome {
    Miss,
    Hit(Hit),
    Full,
}

// The targets read so far, handed on in their order, so the hits listed
// are always those of the first targets, however the threads go.
struct Queue {
    next: usize,
    waiting: BTreeMap<usize, Outcome>,
    listed: usize,
    end: Option<End>,
}

impl Queue {
    fn read(&mut self, i: usize, read: Outcome, found: &dyn Fn(usize, Hit)) {
        self.waiting.insert(i, read);
        while self.end.is_none()
            && let Some(read) = self.waiting.remove(&self.next)
        {
            match read {
                Outcome::Miss => {}
                Outcome::Full => self.end = Some(End::Newest(self.next)),
                Outcome::Hit(_) if self.listed == MAX_HITS => self.end = Some(End::More),
                Outcome::Hit(hit) => {
                    self.listed += 1;
                    found(self.next, hit);
                }
            }
            self.next += 1;
        }
    }
}

// Looks for `query` inside every transcript in `targets`, several files at
// a time, earlier targets first, and hands each match to `found` with its
// target's position, in the targets' order, as soon as every target before
// it is read. Gives up early once `stop` is set, and stops at MAX_HITS or at
// the first target there is no more room in memory for.
pub fn search(
    targets: &[(Provider, PathBuf)],
    query: &str,
    index: &Index,
    stop: &AtomicBool,
    found: &(dyn Fn(usize, Hit) + Sync),
) -> End {
    let Some(needle) = needle(query) else {
        return End::All;
    };
    let needle = Finder::new(needle.as_bytes());
    let pass = Pass::new(targets, stop);
    let next = AtomicUsize::new(0);
    let hits = AtomicUsize::new(0);
    // The targets handed out so far are enough to say how it ends: past
    // MAX_HITS matches, or one that doesn't fit, among them.
    let enough = AtomicBool::new(false);
    let queue = Mutex::new(Queue {
        next: 0,
        waiting: BTreeMap::new(),
        listed: 0,
        end: None,
    });
    let threads = thread::available_parallelism().map_or(4, |n| n.get().min(8));
    thread::scope(|s| {
        for _ in 0..threads.min(targets.len()) {
            s.spawn(|| {
                while !stop.load(Ordering::Relaxed) && !enough.load(Ordering::Relaxed) {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some((provider, path)) = targets.get(i) else {
                        return;
                    };
                    let read = match index.doc(&pass, i, *provider, path) {
                        Lookup::Stopped => return,
                        Lookup::Full => Outcome::Full,
                        Lookup::Doc(doc) => doc.find(&needle).map_or(Outcome::Miss, Outcome::Hit),
                    };
                    let last = match read {
                        Outcome::Miss => false,
                        Outcome::Hit(_) => hits.fetch_add(1, Ordering::Relaxed) >= MAX_HITS,
                        Outcome::Full => true,
                    };
                    if last {
                        enough.store(true, Ordering::Relaxed);
                    }
                    let mut queue = queue.lock().unwrap_or_else(PoisonError::into_inner);
                    queue.read(i, read, found);
                }
            });
        }
    });
    let queue = queue.into_inner().unwrap_or_else(PoisonError::into_inner);
    queue.end.unwrap_or(End::All)
}

trait Format {
    // The message on one line of the file, and whether you typed it.
    fn message(&self, line: &[u8]) -> Option<(bool, String)>;
}

struct Claude {
    user: Finder<'static>,
    assistant: Finder<'static>,
}

impl Claude {
    fn new() -> Claude {
        Claude {
            user: Finder::new(br#""type":"user""#),
            assistant: Finder::new(br#""type":"assistant""#),
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ClaudeLine {
    #[serde(rename = "type")]
    kind: Option<String>,
    #[serde(default)]
    is_meta: bool,
    #[serde(default)]
    is_sidechain: bool,
    #[serde(default)]
    is_compact_summary: bool,
    message: Option<ClaudeMessage>,
}

#[derive(Deserialize)]
struct ClaudeMessage {
    content: Option<Texts>,
}

impl Format for Claude {
    fn message(&self, line: &[u8]) -> Option<(bool, String)> {
        // Most lines are something else; JSON is only parsed for messages.
        if self.user.find(line).is_none() && self.assistant.find(line).is_none() {
            return None;
        }
        let r: ClaudeLine = serde_json::from_slice(line).ok()?;
        let user = match r.kind.as_deref() {
            Some("user") => true,
            Some("assistant") => false,
            _ => return None,
        };
        // Meta lines and compaction summaries are claude talking to itself,
        // sidechains are a subagent's.
        if r.is_meta || r.is_sidechain || r.is_compact_summary {
            return None;
        }
        let Texts(parts) = r.message?.content?;
        // What claude adds to your messages (reminders, command output)
        // isn't yours.
        let parts: Vec<String> = if user {
            parts.iter().filter_map(|p| typed(p)).collect()
        } else {
            parts
        };
        Some((user, parts.join(" ")))
    }
}

// A message's text: a plain string, or the text blocks of a list. Read by
// hand so the rest of the list, tool output and images, is skipped as it is
// parsed instead of copied first, which is what an untagged enum does.
pub(crate) struct Texts(pub(crate) Vec<String>);

impl<'de> Deserialize<'de> for Texts {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Texts, D::Error> {
        struct Visit;
        impl<'de> Visitor<'de> for Visit {
            type Value = Texts;

            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("a string or a list of blocks")
            }

            fn visit_str<E: de::Error>(self, text: &str) -> Result<Texts, E> {
                Ok(Texts(vec![text.to_string()]))
            }

            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Texts, A::Error> {
                let mut texts = Vec::new();
                while let Some(block) = seq.next_element::<Block>()? {
                    if block.kind.as_deref() == Some("text")
                        && let Some(text) = block.text
                    {
                        texts.push(text);
                    }
                }
                Ok(Texts(texts))
            }
        }
        d.deserialize_any(Visit)
    }
}

// Codex writes each message twice, as a response item and as an event. The
// events hold just what you typed (no environment or instructions) and what
// it answered, so only they are read.
struct Codex {
    user: Finder<'static>,
    agent: Finder<'static>,
}

impl Codex {
    fn new() -> Codex {
        Codex {
            user: Finder::new(br#""user_message""#),
            agent: Finder::new(br#""agent_message""#),
        }
    }
}

impl Format for Codex {
    fn message(&self, line: &[u8]) -> Option<(bool, String)> {
        if self.user.find(line).is_none() && self.agent.find(line).is_none() {
            return None;
        }
        let r: CodexRecord = serde_json::from_slice(line).ok()?;
        if r.kind != "event_msg" {
            return None;
        }
        let user = match r.payload.kind.as_deref() {
            Some("user_message") => true,
            Some("agent_message") => false,
            _ => return None,
        };
        // Ciphertext between codex's agents says nothing to search for.
        let message = r.payload.message.filter(|m| !crate::text::encrypted(m))?;
        Some((user, message))
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write;
    use std::sync::mpsc;
    use std::time::Duration;

    use serde_json::json;

    use super::*;

    fn write(dir: &Path, name: &str, lines: &[serde_json::Value]) -> PathBuf {
        let path = dir.join(name);
        let text: Vec<String> = lines.iter().map(|l| l.to_string()).collect();
        fs::write(&path, text.join("\n") + "\n").unwrap();
        path
    }

    fn read(provider: Provider, path: &Path) -> Doc {
        Doc::read(provider, path, &AtomicBool::new(false)).unwrap()
    }

    fn messages(doc: &Doc) -> Vec<(bool, String)> {
        doc.turns
            .iter()
            .enumerate()
            .map(|(i, &(start, user))| {
                let end = doc.turns.get(i + 1).map_or(doc.folded.len(), |t| t.0) - 1;
                (user, doc.written(start..end))
            })
            .collect()
    }

    fn owned(messages: &[(bool, &str)]) -> Vec<(bool, String)> {
        messages.iter().map(|&(u, t)| (u, t.to_string())).collect()
    }

    fn claude_fixture() -> Vec<serde_json::Value> {
        vec![
            json!({"type": "mode", "cwd": "/work/app"}),
            json!({"type": "user", "message": {"role": "user", "content": "fix the\n  login bug"}}),
            json!({"type": "assistant", "message": {"role": "assistant", "content": [
                {"type": "thinking", "thinking": "secret plan"},
                {"type": "text", "text": "Looking at auth.rs now."},
                {"type": "tool_use", "name": "Read", "input": {"file_path": "auth.rs"}},
            ]}}),
            json!({"type": "user", "toolUseResult": {"stdout": "tool noise"},
                "message": {"role": "user", "content": [
                    {"type": "tool_result", "content": "fn login() { tool noise }"},
            ]}}),
            json!({"type": "user", "message": {"content": [
                {"type": "text", "text": "<system-reminder>ctx</system-reminder>"},
                {"type": "text", "text": "also check logout"},
                {"type": "image", "source": {"data": "QUFB".repeat(1000)}},
            ]}}),
            json!({"type": "user", "isMeta": true, "message": {"content": "Caveat: meta"}}),
            json!({"type": "assistant", "isSidechain": true,
                "message": {"content": [{"type": "text", "text": "subagent says"}]}}),
            json!({"type": "user", "message": {"content": "<local-command-stdout>out</local-command-stdout>"}}),
            json!({"type": "attachment", "message": {"content": "not a message"}}),
            json!({"type": "user", "message": {"content":
                "<command-message>review</command-message>\n<command-name>/review</command-name>\n<command-args>the PR</command-args>"}}),
            json!({"type": "assistant", "message": {"content": [{"type": "text", "text": "Done, the Login works."}]}}),
        ]
    }

    #[test]
    fn claude_text_is_what_was_said() {
        let dir = tempfile::tempdir().unwrap();
        let path = write(dir.path(), "s.jsonl", &claude_fixture());
        let doc = read(Provider::Claude, &path);
        assert_eq!(
            messages(&doc),
            owned(&[
                (true, "fix the login bug"),
                (false, "Looking at auth.rs now."),
                (true, "also check logout"),
                (true, "/review the PR"),
                (false, "Done, the Login works."),
            ])
        );
        assert!(!doc.folded.contains("noise") && !doc.folded.contains("qufb"));
    }

    #[test]
    fn codex_text_is_what_was_said() {
        let dir = tempfile::tempdir().unwrap();
        let lines = [
            json!({"type": "session_meta", "payload": {"id": "019d", "cwd": "/w",
                "base_instructions": {"text": "You are Codex. user_message"}}}),
            json!({"type": "response_item", "payload": {"type": "message", "role": "user",
                "content": [{"type": "input_text", "text": "<environment_context>"}]}}),
            json!({"type": "event_msg", "payload": {"type": "user_message",
                "message": "make the build fast", "images": []}}),
            json!({"type": "response_item", "payload": {"type": "function_call_output",
                "output": "agent_message in tool output"}}),
            json!({"type": "event_msg", "payload": {"type": "agent_reasoning", "text": "hmm"}}),
            json!({"type": "event_msg", "payload": {"type": "agent_message",
                "message": "Cached the deps."}}),
            json!({"type": "response_item", "payload": {"type": "message", "role": "assistant",
                "content": [{"type": "output_text", "text": "Cached the deps."}]}}),
        ];
        let path = write(dir.path(), "rollout-x.jsonl", &lines);
        let doc = read(Provider::Codex, &path);
        assert_eq!(
            messages(&doc),
            owned(&[(true, "make the build fast"), (false, "Cached the deps.")])
        );
    }

    #[test]
    fn broken_and_missing_files_are_empty() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bad.jsonl");
        fs::write(&path, "{\"type\":\"user\",\n\u{0}\u{1}\n").unwrap();
        assert!(read(Provider::Claude, &path).turns.is_empty());
        let missing = dir.path().join("gone.jsonl");
        assert!(read(Provider::Codex, &missing).turns.is_empty());
    }

    fn said(text: &str) -> serde_json::Value {
        json!({"type": "user", "message": {"content": text}})
    }

    #[test]
    fn a_big_file_is_read_from_its_end() {
        let dir = tempfile::tempdir().unwrap();
        let lines: Vec<_> = (0..50).map(|i| said(&format!("message {i:02}"))).collect();
        let path = write(dir.path(), "s.jsonl", &lines);
        let stop = AtomicBool::new(false);
        let line = said("message 00").to_string().len() as u64 + 1;

        // Exactly the last ten lines: the one the cut lands on is kept whole.
        let doc = Doc::read_last(Provider::Claude, &path, &stop, 10 * line, TEXT_CAP).unwrap();
        let texts: Vec<_> = messages(&doc).into_iter().map(|(_, t)| t).collect();
        assert_eq!(texts.first().map(String::as_str), Some("message 40"));
        assert_eq!(texts.len(), 10);

        // A cut inside a line drops just that line.
        let doc = Doc::read_last(Provider::Claude, &path, &stop, 10 * line - 3, TEXT_CAP).unwrap();
        let texts: Vec<_> = messages(&doc).into_iter().map(|(_, t)| t).collect();
        assert_eq!(
            (texts.len(), texts[0].as_str(), texts[8].as_str()),
            (9, "message 41", "message 49")
        );
    }

    #[test]
    fn past_the_text_cap_the_oldest_messages_go() {
        let dir = tempfile::tempdir().unwrap();
        let lines: Vec<_> = (0..100).map(|i| said(&format!("message {i:02}"))).collect();
        let path = write(dir.path(), "s.jsonl", &lines);
        let stop = AtomicBool::new(false);
        // "message 00\n" is 11 bytes: room for the last five.
        let doc = Doc::read_last(Provider::Claude, &path, &stop, FILE_CAP, 55).unwrap();
        assert_eq!(
            doc.folded,
            "message 95\nmessage 96\nmessage 97\nmessage 98\nmessage 99\n"
        );
        let hit = find(&doc, "message 97").unwrap();
        assert_eq!(hit.snippet, "message 97");

        // A single message over the cap is still kept.
        let mut kept = Messages::default();
        kept.push(true, "short");
        kept.push(false, &"long ".repeat(20));
        kept.keep_last(10);
        let doc = Doc::new(kept);
        assert_eq!(messages(&doc), [(false, "long ".repeat(19) + "long")]);
    }

    fn answered(text: &str) -> serde_json::Value {
        json!({"type": "assistant", "message": {"content": [{"type": "text", "text": text}]}})
    }

    // Only the session's real first prompt goes behind the agent's words:
    // of a session read without its start, the first prompt kept is any
    // other thing you typed, and wins as they do.
    #[test]
    fn only_the_real_first_prompt_waits_behind_the_agent() {
        let dir = tempfile::tempdir().unwrap();
        let lines = [
            said("start the deploy"),
            answered("ok"),
            said("then check the cache"),
            answered("the cache is warm"),
        ];
        let path = write(dir.path(), "s.jsonl", &lines);
        let stop = AtomicBool::new(false);

        let whole = Doc::read_last(Provider::Claude, &path, &stop, FILE_CAP, TEXT_CAP).unwrap();
        let hit = find(&whole, "deploy").unwrap();
        assert!(hit.opening);
        let hit = find(&whole, "cache").unwrap();
        assert_eq!(
            (hit.snippet.as_str(), hit.opening),
            ("then check the cache", false)
        );

        // Room for the last two messages only: "then check the cache" is
        // the first prompt kept, and is not the session's first.
        let cut = Doc::read_last(Provider::Claude, &path, &stop, FILE_CAP, 40).unwrap();
        assert_eq!(
            messages(&cut)[0],
            (true, "then check the cache".to_string())
        );
        let hit = find(&cut, "cache").unwrap();
        assert_eq!(
            (hit.snippet.as_str(), hit.opening),
            ("then check the cache", false)
        );

        // The same when only the file's end was read.
        let tail = Doc::read_last(Provider::Claude, &path, &stop, 120, TEXT_CAP).unwrap();
        assert!(tail.trimmed);
        let hit = find(&tail, "cache").unwrap();
        assert!(!hit.opening);
    }

    #[test]
    fn a_session_is_kept_once_and_shown_as_written() {
        let mut kept = Messages::default();
        kept.push(
            true,
            "Deploy the API to Fly, ÉCOLE Straße ΣΑΣ, then \u{212A} and İ.",
        );
        kept.push(false, "DONE: Ü");
        let doc = Doc::new(kept);
        assert_eq!(
            messages(&doc),
            owned(&[
                (
                    true,
                    "Deploy the API to Fly, ÉCOLE Straße ΣΑΣ, then \u{212A} and İ."
                ),
                (false, "DONE: Ü"),
            ])
        );
        // ASCII capitals are a bit each; only the other letters folding
        // changed are kept one by one.
        assert_eq!(doc.capitals.len(), doc.folded.len().div_ceil(64));
        assert_eq!(doc.lowered.len(), 5);
        assert_eq!(marked(&find(&doc, "the api").unwrap()), "the API");
        assert_eq!(marked(&find(&doc, "done: ü").unwrap()), "DONE: Ü");
    }

    #[test]
    fn a_stopped_read_is_not_kept() {
        let dir = tempfile::tempdir().unwrap();
        let path = write(dir.path(), "s.jsonl", &[said("deploy")]);
        let stop = AtomicBool::new(true);
        assert!(Doc::read(Provider::Claude, &path, &stop).is_none());

        let index = Index::default();
        let targets = [(Provider::Claude, path.clone())];
        let pass = Pass::new(&targets, &stop);
        assert!(matches!(
            index.doc(&pass, 0, Provider::Claude, &path),
            Lookup::Stopped
        ));
        assert!(index.room().kept.is_empty());
        // A later search reads it after all.
        let found = AtomicUsize::new(0);
        search(
            &targets,
            "deploy",
            &index,
            &AtomicBool::new(false),
            &|_, _| {
                found.fetch_add(1, Ordering::Relaxed);
            },
        );
        assert_eq!(found.into_inner(), 1);
    }

    fn append(path: &Path, line: &serde_json::Value) {
        let mut file = fs::OpenOptions::new().append(true).open(path).unwrap();
        writeln!(file, "{line}").unwrap();
    }

    // What a search lists, by target, and how it ended.
    fn listed(targets: &[(Provider, PathBuf)], query: &str, index: &Index) -> (Vec<usize>, End) {
        let found = Mutex::new(Vec::new());
        let end = search(targets, query, index, &AtomicBool::new(false), &|i, _| {
            found.lock().unwrap().push(i);
        });
        (found.into_inner().unwrap(), end)
    }

    #[test]
    fn what_a_live_session_says_next_is_found() {
        let dir = tempfile::tempdir().unwrap();
        let path = write(dir.path(), "s.jsonl", &[said("run the migration")]);
        let index = Index::default();
        let stop = AtomicBool::new(false);
        let targets = [(Provider::Claude, path.clone())];
        assert_eq!(listed(&targets, "rollback", &index), (vec![], End::All));

        // The agent answers while the page stays open.
        append(&path, &said("now the rollback"));
        let found = Mutex::new(Vec::new());
        search(&targets, "rollback", &index, &stop, &|i, hit| {
            found.lock().unwrap().push((i, hit.snippet));
        });
        let found = found.into_inner().unwrap();
        assert_eq!(found, [(0, "now the rollback".to_string())]);
    }

    #[test]
    fn a_growing_session_has_only_what_it_added_read() {
        let dir = tempfile::tempdir().unwrap();
        let path = write(dir.path(), "s.jsonl", &[said("run the migration")]);
        let index = Index::default();
        let targets = [(Provider::Claude, path.clone())];
        assert_eq!(listed(&targets, "migration", &index), (vec![0], End::All));

        // The part read already is changed in place, as a transcript never
        // is: what was read stays as it was, so it wasn't read again.
        let text = fs::read_to_string(&path).unwrap();
        fs::write(&path, text.replace("migration", "megration")).unwrap();
        append(&path, &said("then seed it"));
        assert_eq!(listed(&targets, "migration", &index), (vec![0], End::All));
        assert_eq!(listed(&targets, "seed it", &index), (vec![0], End::All));

        // A line written in two goes is found once it is whole, and once.
        let line = said("and the rollback").to_string();
        let (first, rest) = line.split_at(10);
        let mut file = fs::OpenOptions::new().append(true).open(&path).unwrap();
        write!(file, "{first}").unwrap();
        assert_eq!(listed(&targets, "rollback", &index), (vec![], End::All));
        writeln!(file, "{rest}").unwrap();
        assert_eq!(listed(&targets, "rollback", &index), (vec![0], End::All));
        let room = index.room();
        let texts: Vec<_> = messages(&room.kept[&path].doc)
            .into_iter()
            .map(|(_, t)| t)
            .collect();
        assert_eq!(
            texts,
            ["run the migration", "then seed it", "and the rollback"]
        );
    }

    #[test]
    fn reading_on_keeps_what_a_fresh_read_keeps() {
        let dir = tempfile::tempdir().unwrap();
        let line = |i: usize| said(&format!("Message {i:03} ÉCOLE Straße DONE"));
        let path = write(
            dir.path(),
            "s.jsonl",
            &(0..40).map(line).collect::<Vec<_>>(),
        );
        let stop = AtomicBool::new(false);
        // Room for a dozen messages, so reading on drops the oldest and
        // the capitals move across their 64 bit words.
        let cap = 12 * "message 000 école straße done\n".len();
        let mut doc = Doc::default();
        let (_, mut to) = doc
            .read_on(Provider::Claude, &path, 0, &stop, FILE_CAP, cap)
            .unwrap();
        for i in 40..55 {
            append(&path, &line(i));
            (_, to) = doc
                .read_on(Provider::Claude, &path, to, &stop, FILE_CAP, cap)
                .unwrap();
        }
        let fresh = Doc::read_last(Provider::Claude, &path, &stop, FILE_CAP, cap).unwrap();
        assert_eq!(messages(&doc), messages(&fresh));
        assert_eq!(messages(&doc)[0].1, "Message 043 ÉCOLE Straße DONE");
        assert_eq!(doc.size(), fresh.size());
    }

    #[test]
    fn a_growing_session_is_counted_for_the_memory_it_takes() {
        let dir = tempfile::tempdir().unwrap();
        let line = |i: usize| said(&format!("Message {i:03} ÉCOLE Straße DONE"));
        let path = write(dir.path(), "s.jsonl", &[line(0)]);
        let stop = AtomicBool::new(false);
        let mut doc = Doc::default();
        let (_, mut to) = doc
            .read_on(Provider::Claude, &path, 0, &stop, FILE_CAP, TEXT_CAP)
            .unwrap();
        // Each read on starts from a copy of what was kept, as Index does.
        for i in 1..30 {
            append(&path, &line(i));
            let mut next = doc.clone();
            (_, to) = next
                .read_on(Provider::Claude, &path, to, &stop, FILE_CAP, TEXT_CAP)
                .unwrap();
            doc = next;
        }
        assert_eq!(doc.folded.capacity(), doc.folded.len());
        assert_eq!(doc.turns.capacity(), doc.turns.len());
        let fresh = Doc::read_last(Provider::Claude, &path, &stop, FILE_CAP, TEXT_CAP).unwrap();
        assert_eq!(doc.size(), fresh.size());
    }

    fn sessions(dir: &Path, names: impl Iterator<Item = usize>) -> Vec<(Provider, PathBuf)> {
        names
            .map(|i| {
                let path = write(dir, &format!("{i}.jsonl"), &[said("deploy it")]);
                (Provider::Claude, path)
            })
            .collect()
    }

    fn searched_upto(end: End, targets: usize) -> usize {
        match end {
            End::Newest(n) => n,
            _ => targets,
        }
    }

    // Which targets the Index keeps, by place.
    fn kept_places(index: &Index, targets: &[(Provider, PathBuf)]) -> Vec<usize> {
        let room = index.room();
        let mut places: Vec<_> = (0..targets.len())
            .filter(|&i| room.kept.contains_key(&targets[i].1))
            .collect();
        places.sort_unstable();
        places
    }

    #[test]
    fn past_the_memory_cap_only_the_newest_sessions_are_searched() {
        let dir = tempfile::tempdir().unwrap();
        let targets = sessions(dir.path(), 0..10);
        // Room for exactly four sessions.
        let one = read(Provider::Claude, &targets[0].1).size();
        let index = Index::new(4 * one);
        // The first search may list more than it keeps, when the threads
        // read later sessions first: those were searched, then pushed out.
        let (found, end) = listed(&targets, "deploy", &index);
        let upto = searched_upto(end, targets.len());
        assert!(upto >= 4);
        assert_eq!(found, (0..upto).collect::<Vec<_>>());
        // What it keeps is the newest four, nothing it didn't search.
        assert_eq!(kept_places(&index, &targets), [0, 1, 2, 3]);

        // From then on each search says the same without reading the rest
        // again.
        assert_eq!(
            listed(&targets, "deploy", &index),
            (vec![0, 1, 2, 3], End::Newest(4))
        );

        // A kept session still grows, and the oldest kept one makes room
        // for what it added (after this search, if it was searched first).
        append(&targets[0].1, &said("and the rollback"));
        let (found, end) = listed(&targets, "rollback", &index);
        assert_eq!(found, [0]);
        assert!(matches!(end, End::Newest(3 | 4)));
        assert_eq!(kept_places(&index, &targets), [0, 1, 2]);
        assert_eq!(
            listed(&targets, "rollback", &index),
            (vec![0], End::Newest(3))
        );
    }

    #[test]
    fn a_new_session_pushes_out_the_oldest_kept_one() {
        let dir = tempfile::tempdir().unwrap();
        let old = sessions(dir.path(), 1..8);
        let one = read(Provider::Claude, &old[0].1).size();
        let index = Index::new(3 * one);
        listed(&old, "deploy", &index);
        assert_eq!(
            listed(&old, "deploy", &index),
            (vec![0, 1, 2], End::Newest(3))
        );

        // A session starts while the page is open, and comes first. It is
        // searched and kept; the oldest kept one goes instead. The search
        // may still list that one too, if it was read before it went.
        let mut targets = sessions(dir.path(), 0..1);
        targets.extend(old);
        let (found, end) = listed(&targets, "deploy", &index);
        let upto = searched_upto(end, targets.len());
        assert!(upto >= 3);
        assert_eq!(found, (0..upto).collect::<Vec<_>>());
        assert_eq!(kept_places(&index, &targets), [0, 1, 2]);
        assert_eq!(
            listed(&targets, "deploy", &index),
            (vec![0, 1, 2], End::Newest(3))
        );

        // Narrowed to the older ones, they come back in as there is room.
        let older = &targets[2..];
        listed(older, "deploy", &index);
        assert_eq!(
            listed(older, "deploy", &index),
            (vec![0, 1, 2], End::Newest(3))
        );
        assert_eq!(kept_places(&index, older), [0, 1, 2]);
    }

    fn find(doc: &Doc, query: &str) -> Option<Hit> {
        doc.find(&Finder::new(needle(query)?.as_bytes()))
    }

    fn marked(hit: &Hit) -> &str {
        &hit.snippet[hit.mark.clone()]
    }

    #[test]
    fn matching_ignores_case_and_prefers_what_you_typed() {
        let dir = tempfile::tempdir().unwrap();
        let path = write(dir.path(), "s.jsonl", &claude_fixture());
        let doc = read(Provider::Claude, &path);

        // What you typed after your first prompt comes first.
        let hit = find(&doc, "LOGOUT").unwrap();
        assert_eq!(hit.snippet, "also check logout");
        assert_eq!(marked(&hit), "logout");
        // Your first prompt is the session's title: the next match shows,
        // the agent's "Login", and the prompt only when nothing else has it.
        let hit = find(&doc, "LOGIN").unwrap();
        assert_eq!(hit.snippet, "Done, the Login works.");
        assert_eq!(marked(&hit), "Login");
        let hit = find(&doc, "bug").unwrap();
        assert_eq!(hit.snippet, "fix the login bug");
        assert_eq!(marked(&hit), "bug");

        // Only the agent said it.
        let hit = find(&doc, "auth.RS").unwrap();
        assert_eq!(marked(&hit), "auth.rs");

        // Whitespace in the query matches any whitespace in the message, but
        // a match never runs from one message into the next.
        assert_eq!(marked(&find(&doc, "login\tbug").unwrap()), "login bug");
        assert_eq!(find(&doc, "bug Looking"), None);
        assert_eq!(find(&doc, "tool noise"), None);
        assert_eq!(find(&doc, "secret plan"), None);
        assert_eq!(find(&doc, "   "), None);
    }

    #[test]
    fn folding_keeps_byte_offsets() {
        assert_eq!(fold("École ÄÖÜ ΣΑΣ Straße"), "école äöü σασ straße");
        // The Kelvin sign lowers to a plain k, one byte shorter: it stays.
        let odd = "\u{212A}elvin İstanbul";
        assert_eq!(fold(odd).len(), odd.len());

        let mut kept = Messages::default();
        kept.push(true, "née à ÉCOLE, \u{212A} then école");
        let doc = Doc::new(kept);
        let hit = find(&doc, "école").unwrap();
        assert_eq!(marked(&hit), "ÉCOLE");
    }

    #[test]
    fn snippets_center_on_the_match() {
        let words: Vec<String> = (0..80).map(|i| format!("w{i}")).collect();
        let text = words.join(" ");
        let at = text.find("w40").unwrap();
        let hit = snippet(&text, at..at + 3);
        assert_eq!(marked(&hit), "w40");
        assert!(hit.snippet.starts_with('…') && hit.snippet.ends_with('…'));
        // It starts on a whole word, at most BEFORE characters back.
        let before = &hit.snippet["…".len()..hit.mark.start];
        assert!(before.starts_with('w') && before.chars().count() <= BEFORE);
        assert!(hit.snippet.chars().count() <= SNIPPET + 2);

        let short = snippet("hello there", 6..11);
        assert_eq!((short.snippet.as_str(), short.mark), ("hello there", 6..11));

        // Multibyte text is cut on character boundaries.
        let wide = "é".repeat(200);
        let hit = snippet(&wide, 200..204);
        assert_eq!(marked(&hit), "éé");
    }

    #[test]
    fn search_streams_every_match_and_stops_at_the_cap() {
        let dir = tempfile::tempdir().unwrap();
        let mut targets = Vec::new();
        for i in 0..MAX_HITS + 5 {
            let said = if i % 2 == 0 {
                "deploy to fly"
            } else {
                "nothing here"
            };
            let line = json!({"type": "user", "message": {"content": said}});
            targets.push((
                Provider::Claude,
                write(dir.path(), &format!("{i}.jsonl"), &[line]),
            ));
        }
        let index = Index::default();
        let stop = AtomicBool::new(false);
        let found = Mutex::new(Vec::new());
        let end = search(&targets, "Deploy", &index, &stop, &|i, hit| {
            found.lock().unwrap().push((i, hit));
        });
        let found = found.into_inner().unwrap();
        assert!(found.is_sorted_by_key(|(i, _)| *i));
        assert_eq!(end, End::All);
        assert_eq!(found.len(), (MAX_HITS + 5).div_ceil(2));
        assert!(
            found
                .iter()
                .all(|(i, hit)| i % 2 == 0 && marked(hit) == "deploy")
        );

        // Everything is in memory now: the files can go.
        drop(dir);
        let count = AtomicUsize::new(0);
        let end = search(&targets, "o", &index, &stop, &|_, _| {
            count.fetch_add(1, Ordering::Relaxed);
        });
        assert_eq!(end, End::More);
        assert_eq!(count.into_inner(), MAX_HITS);

        stop.store(true, Ordering::Relaxed);
        let end = search(&targets, "o", &index, &stop, &|_, _| panic!("stopped"));
        assert_eq!(end, End::All);
    }

    #[test]
    fn past_the_cap_the_newest_matches_are_listed_whichever_is_read_last() {
        let dir = tempfile::tempdir().unwrap();
        let targets: Vec<_> = (0..2 * MAX_HITS)
            .map(|i| {
                let path = write(dir.path(), &format!("{i}.jsonl"), &[said("deploy")]);
                (Provider::Claude, path)
            })
            .collect();
        let index = Index::default();
        // The newest session is read last: its reading lock is held until
        // every other thread has found what it could.
        let reading = Arc::<Mutex<()>>::default();
        index
            .reading
            .lock()
            .unwrap()
            .insert(targets[0].1.clone(), reading.clone());
        let held = reading.lock().unwrap();
        let (tell, told) = mpsc::channel();
        let found = Mutex::new(Vec::new());
        let stop = AtomicBool::new(false);
        let end = thread::scope(|s| {
            let search = s.spawn(|| {
                search(&targets, "deploy", &index, &stop, &|i, _| {
                    found.lock().unwrap().push(i);
                    let _ = tell.send(());
                })
            });
            // Until the others listed a full page, or a while if none is
            // listed before the newest is.
            for _ in 0..MAX_HITS {
                if told.recv_timeout(Duration::from_millis(300)).is_err() {
                    break;
                }
            }
            drop(held);
            search.join().unwrap()
        });
        assert_eq!(end, End::More);
        let found = found.into_inner().unwrap();
        assert_eq!(found, (0..MAX_HITS).collect::<Vec<_>>());
    }

    // What a search that reads every session keeps in memory, on 1,500
    // generated sessions of 200 KB of chat each: run the test binary under
    // `/usr/bin/time -l` (or `-v` on Linux) and read the peak.
    #[test]
    #[ignore]
    fn search_memory_bench() {
        let dir = tempfile::tempdir().unwrap();
        let words = "Fixed the Login flow and the Deploy script, then ran every test again. ";
        let targets: Vec<_> = (0..1500)
            .map(|i| {
                let lines: Vec<_> = (0..200)
                    .map(|j| said(&format!("{i} {j} {}", words.repeat(14))))
                    .collect();
                let path = write(dir.path(), &format!("{i}.jsonl"), &lines);
                (Provider::Claude, path)
            })
            .collect();
        let index = Index::default();
        let end = search(
            &targets,
            "zebra",
            &index,
            &AtomicBool::new(false),
            &|_, _| {},
        );
        println!("{end:?}");
    }
}
