use std::collections::HashMap;
use std::fmt;
use std::fs::File;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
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
// Sessions listed at most for one query.
pub const MAX_HITS: usize = 200;
// Characters of a snippet before the match, and in all.
const BEFORE: usize = 32;
const SNIPPET: usize = 160;

// One session's messages, ready to search.
#[derive(Default)]
pub struct Doc {
    // Every message with its whitespace collapsed, one per line.
    text: String,
    // `text` in lower case, byte for byte as long, so a match found here is
    // at the same place in `text`.
    folded: String,
    // Where each message starts in `text`, and whether you typed it.
    turns: Vec<(usize, bool)>,
}

// A session that matched: a line of the message around the match.
#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub snippet: String,
    // Where the match is in `snippet`, in bytes.
    pub mark: Range<usize>,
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
        if let Some(lines) = tail(path, file_cap) {
            let whole = match provider {
                Provider::Claude => doc.fill(lines, &Claude::new(), stop, text_cap),
                Provider::Codex => doc.fill(lines, &Codex::new(), stop, text_cap),
                Provider::Shell => true,
            };
            if !whole {
                return None;
            }
        }
        doc.keep_last(text_cap);
        doc.folded = fold(&doc.text);
        Some(doc)
    }

    // False when stopped part way.
    fn fill(
        &mut self,
        mut lines: impl BufRead,
        format: &impl Format,
        stop: &AtomicBool,
        text_cap: usize,
    ) -> bool {
        let mut line = Vec::new();
        loop {
            // Checked per line: a search typed over must not leave readers
            // going through the rest of a big transcript.
            if stop.load(Ordering::Relaxed) {
                return false;
            }
            line.clear();
            if lines.read_until(b'\n', &mut line).unwrap_or(0) == 0 {
                return true;
            }
            if let Some((user, text)) = format.message(&line) {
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
        if self.text.len() <= cap || self.turns.is_empty() {
            return;
        }
        let from = self.text.len() - cap;
        let first = self
            .turns
            .partition_point(|&(start, _)| start < from)
            .min(self.turns.len() - 1);
        let cut = self.turns[first].0;
        self.text.drain(..cut);
        self.turns.drain(..first);
        for turn in &mut self.turns {
            turn.0 -= cut;
        }
    }

    // The first match in something you typed, since that is how you
    // remember a session; else the first match at all.
    pub fn find(&self, needle: &Finder) -> Option<Hit> {
        let len = needle.needle().len();
        let mut first = None;
        for at in needle.find_iter(self.folded.as_bytes()) {
            let turn = self.turns.partition_point(|&(start, _)| start <= at) - 1;
            if self.turns[turn].1 {
                return Some(self.snippet(turn, at..at + len));
            }
            first.get_or_insert((turn, at));
        }
        first.map(|(turn, at)| self.snippet(turn, at..at + len))
    }

    fn snippet(&self, turn: usize, hit: Range<usize>) -> Hit {
        let start = self.turns[turn].0;
        // Less the newline that ends every message.
        let end = self.turns.get(turn + 1).map_or(self.text.len(), |t| t.0) - 1;
        snippet(&self.text[start..end], hit.start - start..hit.end - start)
    }
}

// The last `cap` bytes of a file, from the first whole line in them. A line
// cut at the end, as a live session writes it, just fails to parse.
fn tail(path: &Path, cap: u64) -> Option<impl BufRead> {
    let mut file = File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    let skip = len > cap;
    if skip {
        // One byte early, so a line that starts right at the cut is kept.
        file.seek(SeekFrom::Start(len - cap - 1)).ok()?;
    }
    let mut lines = BufReader::with_capacity(256 * 1024, file.take(cap + 1));
    if skip {
        lines.read_until(b'\n', &mut Vec::new()).ok()?;
    }
    Some(lines)
}

// The match and what is around it, starting at a word where one starts
// shortly before it.
fn snippet(text: &str, hit: Range<usize>) -> Hit {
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
// after the first searches memory instead of the disk.
#[derive(Default)]
pub struct Index {
    docs: Mutex<HashMap<PathBuf, Slot>>,
}

// One session's place in the Index. Its lock is held while the file is
// read, so a search started over waits for a read already going instead of
// reading the same big file a second time beside it.
type Slot = Arc<Mutex<Option<Arc<Doc>>>>;

impl Index {
    // None when stopped first.
    fn doc(&self, provider: Provider, path: &Path, stop: &AtomicBool) -> Option<Arc<Doc>> {
        let slot = self
            .docs
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .entry(path.to_path_buf())
            .or_default()
            .clone();
        let mut slot = slot.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(doc) = &*slot {
            return Some(doc.clone());
        }
        let doc = Arc::new(Doc::read(provider, path, stop)?);
        *slot = Some(doc.clone());
        Some(doc)
    }
}

// Looks for `query` inside every transcript in `targets`, several files at
// a time, earlier targets first, and hands each match to `found` with its
// target's position as soon as it is found. Gives up early once `stop` is
// set, and stops at MAX_HITS. Returns true when there were more.
pub fn search(
    targets: &[(Provider, PathBuf)],
    query: &str,
    index: &Index,
    stop: &AtomicBool,
    found: &(dyn Fn(usize, Hit) + Sync),
) -> bool {
    let Some(needle) = needle(query) else {
        return false;
    };
    let needle = Finder::new(needle.as_bytes());
    let next = AtomicUsize::new(0);
    let hits = AtomicUsize::new(0);
    let full = AtomicBool::new(false);
    let threads = thread::available_parallelism().map_or(4, |n| n.get().min(8));
    thread::scope(|s| {
        for _ in 0..threads.min(targets.len()) {
            s.spawn(|| {
                while !stop.load(Ordering::Relaxed) && !full.load(Ordering::Relaxed) {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some((provider, path)) = targets.get(i) else {
                        return;
                    };
                    let Some(doc) = index.doc(*provider, path, stop) else {
                        return;
                    };
                    let Some(hit) = doc.find(&needle) else {
                        continue;
                    };
                    if hits.fetch_add(1, Ordering::Relaxed) >= MAX_HITS {
                        full.store(true, Ordering::Relaxed);
                        return;
                    }
                    found(i, hit);
                }
            });
        }
    });
    full.load(Ordering::Relaxed)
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
        Some((user, r.payload.message?))
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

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

    fn messages(doc: &Doc) -> Vec<(bool, &str)> {
        doc.turns
            .iter()
            .enumerate()
            .map(|(i, &(start, user))| {
                let end = doc.turns.get(i + 1).map_or(doc.text.len(), |t| t.0) - 1;
                (user, &doc.text[start..end])
            })
            .collect()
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
            [
                (true, "fix the login bug"),
                (false, "Looking at auth.rs now."),
                (true, "also check logout"),
                (true, "/review the PR"),
                (false, "Done, the Login works."),
            ]
        );
        assert_eq!(doc.folded.len(), doc.text.len());
        assert!(!doc.text.contains("noise") && !doc.text.contains("QUFB"));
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
            [(true, "make the build fast"), (false, "Cached the deps.")]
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
        assert_eq!(texts.first(), Some(&"message 40"));
        assert_eq!(texts.len(), 10);

        // A cut inside a line drops just that line.
        let doc = Doc::read_last(Provider::Claude, &path, &stop, 10 * line - 3, TEXT_CAP).unwrap();
        let texts: Vec<_> = messages(&doc).into_iter().map(|(_, t)| t).collect();
        assert_eq!(
            (texts.len(), texts[0], texts[8]),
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
            doc.text,
            "message 95\nmessage 96\nmessage 97\nmessage 98\nmessage 99\n"
        );
        assert_eq!(doc.folded.len(), doc.text.len());
        let hit = find(&doc, "message 97").unwrap();
        assert_eq!(hit.snippet, "message 97");

        // A single message over the cap is still kept.
        let mut doc = Doc::default();
        doc.push(true, "short");
        doc.push(false, &"long ".repeat(20));
        doc.keep_last(10);
        assert_eq!(messages(&doc), [(false, "long ".repeat(20).trim_end())]);
    }

    #[test]
    fn a_stopped_read_is_not_kept() {
        let dir = tempfile::tempdir().unwrap();
        let path = write(dir.path(), "s.jsonl", &[said("deploy")]);
        let stop = AtomicBool::new(true);
        assert!(Doc::read(Provider::Claude, &path, &stop).is_none());

        let index = Index::default();
        assert!(index.doc(Provider::Claude, &path, &stop).is_none());
        // A later search reads it after all.
        let go = AtomicBool::new(false);
        let doc = index.doc(Provider::Claude, &path, &go).unwrap();
        assert_eq!(messages(&doc), [(true, "deploy")]);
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

        // "login" is first said by you; the agent's "Login" comes later.
        let hit = find(&doc, "LOGIN").unwrap();
        assert_eq!(hit.snippet, "fix the login bug");
        assert_eq!(marked(&hit), "login");

        // Only the agent said it.
        let hit = find(&doc, "auth.RS").unwrap();
        assert_eq!(marked(&hit), "auth.rs");

        // Whitespace in the query matches any whitespace in the message, but
        // a match never runs from one message into the next.
        assert_eq!(marked(&find(&doc, "the\tlogin").unwrap()), "the login");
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

        let mut doc = Doc::default();
        doc.push(true, "née à ÉCOLE, \u{212A} then école");
        doc.folded = fold(&doc.text);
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
        let more = search(&targets, "Deploy", &index, &stop, &|i, hit| {
            found.lock().unwrap().push((i, hit));
        });
        let mut found = found.into_inner().unwrap();
        found.sort_by_key(|(i, _)| *i);
        assert!(!more);
        assert_eq!(found.len(), (MAX_HITS + 5).div_ceil(2));
        assert!(
            found
                .iter()
                .all(|(i, hit)| i % 2 == 0 && marked(hit) == "deploy")
        );

        // Everything is in memory now: the files can go.
        drop(dir);
        let count = AtomicUsize::new(0);
        let more = search(&targets, "o", &index, &stop, &|_, _| {
            count.fetch_add(1, Ordering::Relaxed);
        });
        assert!(more);
        assert_eq!(count.into_inner(), MAX_HITS);

        stop.store(true, Ordering::Relaxed);
        let more = search(&targets, "o", &index, &stop, &|_, _| panic!("stopped"));
        assert!(!more);
    }
}
