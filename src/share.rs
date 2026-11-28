//! How much of a plan's usage window each session took, from the token
//! counts in its own transcript. Claude Code writes `message.usage` on every
//! assistant message (repeated on each line of a message, so lines are
//! counted once per message id); Codex writes a `token_count` event after
//! each model call, with its totals so far and the account's rate limits.
//!
//! The plans don't publish how tokens turn into their percentages, so each
//! call is weighted like list prices (output costs more than input, cache
//! reads far less, bigger models more), and a session's share of a window is
//! its weight over the weight of every session of that account in the
//! window, times the percentage the account reports. Use from outside this
//! computer (the web, another machine) is in that percentage but in no
//! transcript here, which makes a share read high.
//!
//! History reads the same weights over the last 7 to 30 days, by project,
//! session and local day, for the library's usage view and `usage`.
//!
//! Read-only: transcripts are only ever opened for reading, and a file that
//! grew is read from where the last read stopped.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Seek, SeekFrom};
use std::iter;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use memchr::memmem;
use serde::de::IgnoredAny;
use serde::{Deserialize, Deserializer};
use serde_json::Value;

use crate::formats::{self, Tally, Unread};
use crate::launch::Roots;
use crate::provider::Provider;
use crate::sessions::{self, Session};
use crate::text::parse_iso;

pub const FIVE_HOURS: i64 = 5 * 3600;
pub const WEEK: i64 = 7 * 86_400;
// Calls older than this are not kept: no window kennel shows reaches back
// that far.
const KEEP: i64 = WEEK + 86_400;

// One model call, as of when it was made (unix seconds), weighed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spend {
    pub at: i64,
    pub weight: f64,
}

// The token counts of a call, as the CLIs write them.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Tokens {
    pub input: u64,
    pub cache_write: u64,
    pub cache_read: u64,
    pub output: u64,
}

impl Tokens {
    // Each count raised to the other's, for a message written on several
    // lines whose later lines know more.
    fn max(self, other: Tokens) -> Tokens {
        Tokens {
            input: self.input.max(other.input),
            cache_write: self.cache_write.max(other.cache_write),
            cache_read: self.cache_read.max(other.cache_read),
            output: self.output.max(other.output),
        }
    }
}

// What a call weighs: its tokens at list price ratios, input at 1. Claude
// writes cache at 1.25 and reads it at 0.1, output at 5, and its models cost
// about haiku 1 : sonnet 3 : opus 5. Codex reads cache at 0.1 and writes
// output at 8; its cache writes cost nothing extra, and its mini models cost
// a fifth of the full ones.
pub fn weight(provider: Provider, model: &str, tokens: Tokens) -> f64 {
    let t = tokens;
    match provider {
        Provider::Claude => {
            let model = model.to_ascii_lowercase();
            let size = if model.contains("haiku") {
                1. / 3.
            } else if model.contains("opus") {
                5. / 3.
            } else {
                1.
            };
            size * (t.input as f64
                + 1.25 * t.cache_write as f64
                + 0.1 * t.cache_read as f64
                + 5. * t.output as f64)
        }
        Provider::Codex => {
            let size = if model.to_ascii_lowercase().contains("mini") {
                1. / 5.
            } else {
                1.
            };
            let fresh = t.input.saturating_sub(t.cache_read);
            size * (fresh as f64 + 0.1 * t.cache_read as f64 + 8. * t.output as f64)
        }
        Provider::Shell => 0.,
    }
}

// When a window of `length` seconds that starts over at `resets_at` began.
// Once that time has passed, the next window began then at the earliest;
// with no reset time, the window is the last `length` seconds.
pub fn window_start(resets_at: Option<i64>, length: i64, now: i64) -> i64 {
    match resets_at {
        Some(at) if at > now => at - length,
        Some(at) => at,
        None => now - length,
    }
}

// A session's share of a window, in percent: its weight over the weight of
// every session of the account, times the account's percentage. None when
// nothing of the account's is on record, so there is nothing to divide.
pub fn share(part: f64, whole: f64, used: f64) -> Option<f64> {
    let counted = whole.is_finite() && whole > 0.;
    if !counted || !part.is_finite() || !used.is_finite() {
        return None;
    }
    let used = used.clamp(0., 100.);
    Some((part / whole * used).clamp(0., used))
}

// One transcript, as far as it has been read.
#[derive(Default)]
struct Ledger {
    // Where the next read starts, and how long the file was then.
    read_to: u64,
    spends: Vec<Spend>,
    // Claude: each message's place in `spends` and its counts so far.
    messages: HashMap<String, (usize, Tokens, String)>,
    // Claude: the time of the first call in the file, however old.
    first_at: Option<i64>,
    // Codex: the session's totals at its last token count, to skip one
    // written twice.
    last_total: Option<u64>,
    // Codex: the newest rate limits it carried, with their time.
    rate_limits: Option<(i64, Value)>,
    // Codex: the model the session's latest turn named, which its calls
    // after that are weighed by.
    model: Option<String>,
    // The CLI version its records name, the latest read, and how many of
    // its token counts were in a shape kennel knows (formats.rs).
    version: Option<String>,
    tally: Tally,
    // Claude: each message counted in `tally`, and whether as known, however
    // old: `messages` keeps only those since the window began.
    counted: HashMap<String, bool>,
}

// Every transcript read for one account (one CLAUDE_CONFIG_DIR or
// CODEX_HOME), so its sessions' shares add up over the same whole.
pub struct Book {
    provider: Provider,
    // How far back calls are kept, in seconds.
    keep: i64,
    files: HashMap<PathBuf, Ledger>,
    // A Claude message id seen in one file is not counted again in another:
    // a resumed or forked session can carry the turns it came from. It
    // belongs to the file whose first call is older, the one it came from.
    // A fork carries its first call over too, so the two often start at
    // the same second: then the file whose path sorts first gets it, never
    // the one read first, as the order files are read in differs between
    // file systems and between the brake and the history.
    owners: HashMap<String, PathBuf>,
}

impl Book {
    pub fn new(provider: Provider) -> Book {
        Book::keeping(provider, KEEP)
    }

    // One that keeps calls as far back as `keep` seconds, for a history
    // longer than the windows (History).
    pub fn keeping(provider: Provider, keep: i64) -> Book {
        Book {
            provider,
            keep,
            files: HashMap::new(),
            owners: HashMap::new(),
        }
    }

    // Reads what every transcript under the account's folder `root` gained
    // since the last look, skipping files untouched since `since` (unix
    // seconds). `now` decides which calls are too old to keep.
    pub fn refresh(&mut self, root: &Path, since: i64, now: i64) {
        let mut found = Vec::new();
        match self.provider {
            Provider::Claude => {
                for project in entries(&root.join("projects")) {
                    jsonl_under(&project, 4, &mut found);
                }
            }
            Provider::Codex => {
                jsonl_under(&root.join(sessions::CODEX_SESSIONS), 4, &mut found);
                // An archived session's turns still used the plan.
                jsonl_under(&root.join(sessions::CODEX_ARCHIVED), 0, &mut found);
            }
            Provider::Shell => {}
        }
        let since = UNIX_EPOCH + Duration::from_secs(since.max(0) as u64);
        for path in found {
            let Ok(meta) = fs::metadata(&path) else {
                continue;
            };
            let known = self.files.get(&path).map(|l| l.read_to);
            if known == Some(meta.len()) {
                continue;
            }
            if known.is_none() && meta.modified().is_ok_and(|m| m < since) {
                continue;
            }
            self.read(&path, now);
        }
    }

    // Reads what one transcript gained. A file that got shorter was
    // rewritten, and is read again from the start.
    pub fn read(&mut self, path: &Path, now: i64) {
        let len = fs::metadata(path).map_or(0, |m| m.len());
        let from = match self.files.get(path) {
            Some(ledger) if ledger.read_to <= len => ledger.read_to,
            Some(_) => {
                self.forget(path);
                0
            }
            None => 0,
        };
        let mut ledger = self.files.remove(path).unwrap_or_default();
        let provider = self.provider;
        let (owners, files) = (&mut self.owners, &mut self.files);
        let keep_from = now - self.keep;
        let read_to = lines_from(path, from, |line| match provider {
            Provider::Claude => claude_line(line, path, keep_from, &mut ledger, owners, files),
            Provider::Codex => codex_line(line, keep_from, &mut ledger),
            Provider::Shell => {}
        });
        ledger.read_to = read_to.unwrap_or(from);
        self.files.insert(path.to_path_buf(), ledger);
    }

    fn forget(&mut self, path: &Path) {
        self.files.remove(path);
        self.owners.retain(|_, owner| owner != path);
    }

    // The weight of every call since `from`.
    pub fn spent(&self, from: i64) -> f64 {
        self.files
            .values()
            .map(|l| sum_since(&l.spends, from))
            .sum()
    }

    // The weight of one session's calls since `from`: its transcript and,
    // for Claude, the agents it started, kept in a folder beside it.
    pub fn spent_by(&self, transcript: &Path, from: i64) -> f64 {
        let own = transcript.with_extension("");
        self.files
            .iter()
            .filter(|(path, _)| *path == transcript || path.starts_with(&own))
            .map(|(_, l)| sum_since(&l.spends, from))
            .sum()
    }

    // One session's calls since `from`, as spent_by counts them. A turn a
    // fork carried that went back to where it came from weighs nothing.
    pub fn calls_by<'a>(
        &'a self,
        transcript: &'a Path,
        from: i64,
    ) -> impl Iterator<Item = Spend> + 'a {
        let own = transcript.with_extension("");
        self.files
            .iter()
            .filter(move |(path, _)| *path == transcript || path.starts_with(&own))
            .flat_map(|(_, l)| l.spends.iter().copied())
            .filter(move |s| s.at >= from)
    }

    // Set when the session's token counts are in a format kennel wasn't
    // checked on and too many of them were in shapes it doesn't know: its
    // share would be a guess, so there is none. Over the same files as
    // spent_by; the version is the transcript's own, else an agent's.
    pub fn unread_by(&self, transcript: &Path) -> Option<Unread> {
        let own = transcript.with_extension("");
        let mut tally = Tally::default();
        let mut version = None;
        for (path, l) in &self.files {
            if path != transcript && !path.starts_with(&own) {
                continue;
            }
            tally.add(l.tally);
            if path == transcript || version.is_none() {
                version = l.version.as_deref().or(version);
            }
        }
        formats::unread(self.provider, version, tally, "usage")
    }

    // Codex: the newest rate limits any of the account's sessions carried,
    // with their time, as Codex wrote them.
    pub fn rate_limits(&self) -> Option<(i64, &Value)> {
        self.files
            .values()
            .filter_map(|l| l.rate_limits.as_ref())
            .max_by_key(|(at, _)| *at)
            .map(|(at, value)| (*at, value))
    }
}

fn sum_since(spends: &[Spend], from: i64) -> f64 {
    spends
        .iter()
        .filter(|s| s.at >= from)
        .map(|s| s.weight)
        .sum()
}

// The model named on the messages claude writes without calling one.
const CLAUDE_OWN: &str = "<synthetic>";

#[derive(Deserialize)]
struct ClaudeLine {
    #[serde(rename = "type")]
    kind: String,
    timestamp: Option<String>,
    message: Option<ClaudeMessage>,
}

#[derive(Deserialize)]
struct ClaudeMessage {
    id: Option<String>,
    #[serde(default, deserialize_with = "or_default")]
    model: String,
    usage: Option<ClaudeUsage>,
}

#[derive(Deserialize)]
struct ClaudeUsage {
    #[serde(default, deserialize_with = "or_default")]
    input_tokens: u64,
    #[serde(default, deserialize_with = "or_default")]
    cache_creation_input_tokens: u64,
    #[serde(default, deserialize_with = "or_default")]
    cache_read_input_tokens: u64,
    #[serde(default, deserialize_with = "or_default")]
    output_tokens: u64,
}

// A field written as null counts as not written. Any other shape still
// fails the line, so a count kennel can't read is never taken for 0.
fn or_default<'de, D: Deserializer<'de>, T: Deserialize<'de> + Default>(
    d: D,
) -> Result<T, D::Error> {
    Option::<T>::deserialize(d).map(Option::unwrap_or_default)
}

fn claude_line(
    line: &[u8],
    path: &Path,
    keep_from: i64,
    ledger: &mut Ledger,
    owners: &mut HashMap<String, PathBuf>,
    files: &mut HashMap<PathBuf, Ledger>,
) {
    // A cheap look first: most lines are prompts and tool output.
    if memmem::find(line, b"\"usage\"").is_none() || memmem::find(line, b"\"assistant\"").is_none()
    {
        return;
    }
    if let Some(version) = formats::version_in(line, formats::CLAUDE_KEY) {
        ledger.version = Some(version);
    }
    // A count kennel can't read is skipped, and counted as unknown, which
    // past a point leaves the session with no share (unread_by).
    let Ok(record) = serde_json::from_slice::<ClaudeLine>(line) else {
        ledger.tally.unknown += 1;
        return;
    };
    if record.kind != "assistant" {
        return;
    }
    let (Some(message), Some(at)) = (
        record.message,
        record.timestamp.as_deref().and_then(parse_iso),
    ) else {
        ledger.tally.unknown += 1;
        return;
    };
    // What claude writes itself for an API error or no response names this
    // model and counts nothing, as no call was made: it is neither a count
    // kennel can read nor one it can't.
    if message.model == CLAUDE_OWN {
        return;
    }
    let (Some(id), Some(usage)) = (message.id, message.usage) else {
        ledger.tally.unknown += 1;
        return;
    };
    let tokens = Tokens {
        input: usage.input_tokens,
        cache_write: usage.cache_creation_input_tokens,
        cache_read: usage.cache_read_input_tokens,
        output: usage.output_tokens,
    };
    // Counts under names kennel doesn't know read as none at all, which no
    // call really costs. A message on several lines counts once, as one it
    // knows when any of its lines is.
    let known = tokens != Tokens::default();
    match ledger.counted.get_mut(&id) {
        None => {
            ledger.counted.insert(id.clone(), known);
            match known {
                true => ledger.tally.known += 1,
                false => ledger.tally.unknown += 1,
            }
        }
        Some(was) if known && !*was => {
            *was = true;
            ledger.tally.unknown -= 1;
            ledger.tally.known += 1;
        }
        Some(_) => {}
    }
    if let Some((index, before, model)) = ledger.messages.get_mut(&id) {
        *before = before.max(tokens);
        ledger.spends[*index].weight = weight(Provider::Claude, model, *before);
        return;
    }
    let first_at = *ledger.first_at.get_or_insert(at);
    if at < keep_from {
        return;
    }
    if let Some(owner) = owners.get(&id).filter(|owner| *owner != path) {
        let Some(other) = files.get_mut(owner) else {
            return;
        };
        // Another file took it first. It moves here only if this file's
        // first call is older, or as old and its path sorts first.
        if other
            .first_at
            .is_none_or(|theirs| (theirs, owner.as_path()) <= (first_at, path))
        {
            return;
        }
        if let Some((index, _, _)) = other.messages.remove(&id) {
            other.spends[index].weight = 0.;
        }
    }
    owners.insert(id.clone(), path.to_path_buf());
    let index = ledger.spends.len();
    ledger.spends.push(Spend {
        at,
        weight: weight(Provider::Claude, &message.model, tokens),
    });
    ledger.messages.insert(id, (index, tokens, message.model));
}

#[derive(Deserialize)]
struct CodexLine {
    timestamp: Option<String>,
    payload: Option<CodexPayload>,
}

#[derive(Deserialize)]
struct CodexPayload {
    #[serde(rename = "type")]
    kind: Option<String>,
    info: Option<CodexInfo>,
    rate_limits: Option<Value>,
}

// A turn_context or session_meta record, for the model it names.
#[derive(Deserialize)]
struct CodexContext {
    #[serde(rename = "type")]
    kind: Option<String>,
    payload: Option<CodexModel>,
}

#[derive(Deserialize)]
struct CodexModel {
    model: Option<String>,
}

#[derive(Deserialize)]
struct CodexInfo {
    total_token_usage: Option<CodexUsage>,
    last_token_usage: Option<CodexUsage>,
}

#[derive(Clone, Copy, Deserialize)]
struct CodexUsage {
    #[serde(default, deserialize_with = "or_default")]
    input_tokens: u64,
    #[serde(default, deserialize_with = "or_default")]
    cached_input_tokens: u64,
    #[serde(default, deserialize_with = "or_default")]
    output_tokens: u64,
    #[serde(default, deserialize_with = "or_default")]
    total_tokens: u64,
}

impl CodexUsage {
    fn tokens(self) -> Tokens {
        Tokens {
            input: self.input_tokens,
            cache_write: 0,
            cache_read: self.cached_input_tokens,
            output: self.output_tokens,
        }
    }
}

fn codex_line(line: &[u8], keep_from: i64, ledger: &mut Ledger) {
    if memmem::find(line, b"\"session_meta\"").is_some()
        && let Some(version) = formats::version_in(line, formats::CODEX_KEY)
    {
        ledger.version = Some(version);
    }
    let context = memmem::find(line, b"\"turn_context\"").is_some()
        || memmem::find(line, b"\"session_meta\"").is_some();
    if context
        && let Ok(record) = serde_json::from_slice::<CodexContext>(line)
        && matches!(
            record.kind.as_deref(),
            Some("turn_context" | "session_meta")
        )
        && let Some(model) = record.payload.and_then(|p| p.model)
    {
        ledger.model = Some(model);
        return;
    }
    if memmem::find(line, b"\"token_count\"").is_none() {
        return;
    }
    let Ok(record) = serde_json::from_slice::<CodexLine>(line) else {
        ledger.tally.unknown += 1;
        return;
    };
    let (Some(payload), Some(at)) = (
        record.payload,
        record.timestamp.as_deref().and_then(parse_iso),
    ) else {
        ledger.tally.unknown += 1;
        return;
    };
    if payload.kind.as_deref() != Some("token_count") {
        return;
    }
    if let Some(limits) = payload.rate_limits.filter(Value::is_object) {
        let newer = ledger
            .rate_limits
            .as_ref()
            .is_none_or(|(was, _)| *was <= at);
        if newer {
            ledger.rate_limits = Some((at, limits));
        }
    }
    let Some(info) = payload.info else {
        return;
    };
    let total = info.total_token_usage.map(|u| u.total_tokens);
    // A total written as null (read as 0) can't tell this line from the same
    // call told again, so the line counts for nothing, as one kennel can't
    // read at all.
    if total == Some(0) {
        ledger.tally.unknown += 1;
        return;
    }
    // The same totals again is the same call told twice.
    if total.is_some() && total == ledger.last_total {
        return;
    }
    if total.is_none() && info.last_token_usage.is_none() {
        ledger.tally.unknown += 1;
        return;
    }
    ledger.tally.known += 1;
    let before = ledger.last_total;
    if total.is_some() {
        ledger.last_total = total;
    }
    let tokens = match (info.last_token_usage, info.total_token_usage) {
        (Some(last), _) => last.tokens(),
        // Without the last call's own counts, what the totals grew by.
        (None, Some(total)) => Tokens {
            input: total
                .total_tokens
                .saturating_sub(before.unwrap_or(0))
                .saturating_sub(total.output_tokens),
            output: 0,
            ..Tokens::default()
        },
        (None, None) => return,
    };
    if at < keep_from {
        return;
    }
    ledger.spends.push(Spend {
        at,
        weight: weight(
            Provider::Codex,
            ledger.model.as_deref().unwrap_or(""),
            tokens,
        ),
    });
}

// Hands each whole line from byte `from` on to `visit`, and says where the
// next read starts: after the last line that ended, since a transcript that
// is being written can end part way through one.
pub(crate) fn lines_from(path: &Path, from: u64, mut visit: impl FnMut(&[u8])) -> Option<u64> {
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
        visit(&line);
        at += n as u64;
    }
}

fn entries(dir: &Path) -> impl Iterator<Item = PathBuf> {
    fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
}

// The .jsonl files under `dir`, down to `depth` folders: Claude keeps a
// session's agents in <session>/subagents/, Codex its rollouts by date.
fn jsonl_under(dir: &Path, depth: u32, out: &mut Vec<PathBuf>) {
    for path in entries(dir) {
        if path.extension().is_some_and(|e| e == "jsonl") {
            out.push(path);
        } else if depth > 0 && path.is_dir() {
            jsonl_under(&path, depth - 1, out);
        }
    }
}

// The longest history kennel shows, in days, and how far back its Books
// keep calls for it: a day more, for the time zones east of UTC.
pub const HISTORY_DAYS: i64 = 30;
const HISTORY_KEEP: i64 = (HISTORY_DAYS + 1) * 86_400;

// What the sessions on this computer used over the last days, by account,
// session and local day, weighed as the shares are. A weight only means
// something next to others of the same account: a Codex token and a Claude
// one are weighed in different units, and two accounts are two plans. So
// every share is of one account's whole, as the brake's are. Nothing of it
// is kept: it is read when asked for, off the UI thread, and given up when
// `stop` is set.
#[derive(Clone, Debug, Default)]
pub struct History {
    // The first second counted, and the local day it falls on (days since
    // 1970), so `by_day[0]` of each session is that day.
    pub since: i64,
    pub first_day: i64,
    pub days: usize,
    // Every account that used something, claude's before codex's.
    pub accounts: Vec<Account>,
    // Every session that used something, by account, most first in each.
    pub sessions: Vec<Used>,
    // Sessions left out because formats.rs doesn't know their token counts,
    // by agent and version, most first.
    pub unread: Vec<Skipped>,
}

// One agent's config folder, and what all its sessions weighed together.
#[derive(Clone, Debug, PartialEq)]
pub struct Account {
    pub provider: Provider,
    pub config: PathBuf,
    pub weight: f64,
}

#[derive(Clone, Debug)]
pub struct Used {
    pub session: Session,
    // Into History::accounts.
    pub account: usize,
    pub weight: f64,
    // Model calls since `since`, its agents' included.
    pub calls: usize,
    pub by_day: Vec<f64>,
}

// Sessions of one agent and version left out of a History.
#[derive(Clone, Debug, PartialEq)]
pub struct Skipped {
    pub provider: Provider,
    // major.minor, or None for transcripts that name none.
    pub version: Option<String>,
    pub sessions: usize,
}

impl Skipped {
    // "3 sessions from claude 3.0 aren't read yet".
    pub fn message(&self) -> String {
        let agent = self.provider.label();
        let (n, verb) = match self.sessions {
            1 => ("1 session".to_string(), "isn't"),
            n => (format!("{n} sessions"), "aren't"),
        };
        match &self.version {
            Some(version) => format!("{n} from {agent} {version} {verb} read yet"),
            None => format!("{n} from {agent} without a version {verb} read yet"),
        }
    }
}

// One project's part of a History.
#[derive(Clone, Debug, PartialEq)]
pub struct Project {
    pub account: usize,
    pub folder: PathBuf,
    pub weight: f64,
    pub by_day: Vec<f64>,
    // Into History::sessions, most first.
    pub sessions: Vec<usize>,
}

// The local day a moment falls on, as days since 1970. `offset` says how far
// the local clock is ahead of UTC at a moment, in seconds. It is asked once
// an hour, so a call after a change of clocks lands on its own day.
struct Days<'a> {
    offset: &'a dyn Fn(i64) -> i64,
    hours: HashMap<i64, i64>,
}

impl Days<'_> {
    fn of(&mut self, at: i64) -> i64 {
        let offset = *self
            .hours
            .entry(at.div_euclid(3600))
            .or_insert_with(|| (self.offset)(at));
        (at + offset).div_euclid(86_400)
    }
}

// The first second of the local day `days - 1` days before the one `now`
// falls on, so the last `days` days include today. `offset` is how far the
// local clock is ahead of UTC at a moment, in seconds, taken at that
// midnight and not now, in case the clocks changed in between.
pub fn days_back(days: i64, now: i64, offset: &dyn Fn(i64) -> i64) -> i64 {
    let today = (now + offset(now)).div_euclid(86_400);
    let midnight = (today - (days.max(1) - 1)) * 86_400;
    midnight - offset(midnight - offset(now))
}

impl History {
    // Every session of every account in `roots` written to since `since`.
    pub fn read(
        roots: &[Roots],
        since: i64,
        now: i64,
        offset: &dyn Fn(i64) -> i64,
        stop: &AtomicBool,
    ) -> Option<History> {
        let from = UNIX_EPOCH + Duration::from_secs(since.max(0) as u64);
        let found = sessions::scan_since(roots, from);
        History::of(&found, since, now, offset, stop)
    }

    // The same over sessions already found. Each account's transcripts go
    // through one Book, as the brake's do, so a turn a resumed or forked
    // Claude session carried over counts once, for the session it came
    // from, and every weight here is the one the brake would give. None
    // when stopped.
    pub fn of(
        found: &[Session],
        since: i64,
        now: i64,
        offset: &dyn Fn(i64) -> i64,
        stop: &AtomicBool,
    ) -> Option<History> {
        let mut local = Days {
            offset,
            hours: HashMap::new(),
        };
        let first_day = local.of(since);
        let last_day = local.of(now);
        let days = usize::try_from(last_day - first_day + 1)
            .unwrap_or(0)
            .max(1);
        let mut books: HashMap<(Provider, &Path), Book> = HashMap::new();
        for s in found {
            let book = books
                .entry((s.provider, s.config.as_path()))
                .or_insert_with(|| Book::keeping(s.provider, HISTORY_KEEP));
            for path in iter::once(s.path.clone()).chain(sessions::subagent_transcripts(s)) {
                if stop.load(Ordering::Relaxed) {
                    return None;
                }
                book.read(&path, now);
            }
        }
        let mut history = History {
            since,
            first_day,
            days,
            ..History::default()
        };
        for s in found {
            let Some(book) = books.get(&(s.provider, s.config.as_path())) else {
                continue;
            };
            if let Some(unread) = book.unread_by(&s.path) {
                history.skip(s.provider, unread.version.as_deref());
                continue;
            }
            let mut used = Used {
                session: s.clone(),
                account: 0,
                weight: 0.,
                calls: 0,
                by_day: vec![0.; days],
            };
            for call in book.calls_by(&s.path, since).filter(|c| c.at <= now) {
                let day = local.of(call.at) - first_day;
                let slot = usize::try_from(day)
                    .ok()
                    .and_then(|d| used.by_day.get_mut(d));
                let (Some(slot), true) = (slot, call.weight > 0.) else {
                    continue;
                };
                *slot += call.weight;
                used.weight += call.weight;
                used.calls += 1;
            }
            if used.calls > 0 {
                history.sessions.push(used);
            }
        }
        let mut accounts: Vec<(Provider, PathBuf)> = history
            .sessions
            .iter()
            .map(|u| (u.session.provider, u.session.config.clone()))
            .collect();
        accounts.sort_by(|a, b| (a.0.label(), &a.1).cmp(&(b.0.label(), &b.1)));
        accounts.dedup();
        history.accounts = accounts
            .into_iter()
            .map(|(provider, config)| Account {
                provider,
                config,
                weight: 0.,
            })
            .collect();
        for used in &mut history.sessions {
            let s = &used.session;
            used.account = history
                .accounts
                .iter()
                .position(|a| a.provider == s.provider && a.config == s.config)
                .unwrap_or(0);
            history.accounts[used.account].weight += used.weight;
        }
        history.sessions.sort_by(|a, b| {
            a.account
                .cmp(&b.account)
                .then(b.weight.total_cmp(&a.weight))
        });
        history
            .unread
            .sort_by_key(|k| std::cmp::Reverse(k.sessions));
        Some(history)
    }

    fn skip(&mut self, provider: Provider, version: Option<&str>) {
        let version = version
            .and_then(formats::major_minor)
            .map(|(major, minor)| format!("{major}.{minor}"));
        match self
            .unread
            .iter_mut()
            .find(|k| k.provider == provider && k.version == version)
        {
            Some(k) => k.sessions += 1,
            None => self.unread.push(Skipped {
                provider,
                version,
                sessions: 1,
            }),
        }
    }

    // The weight of every session of an account.
    pub fn total(&self, account: usize) -> f64 {
        self.accounts.get(account).map_or(0., |a| a.weight)
    }

    // `part` of an account's use as a percent of all of that account's, 0
    // when it used nothing.
    pub fn percent(&self, account: usize, part: f64) -> f64 {
        let total = self.total(account);
        if total > 0. && part.is_finite() {
            (part / total * 100.).clamp(0., 100.)
        } else {
            0.
        }
    }

    // Each day's weight, every session of an account's together.
    pub fn by_day(&self, account: usize) -> Vec<f64> {
        let mut days = vec![0.; self.days];
        for used in self.sessions.iter().filter(|u| u.account == account) {
            for (day, w) in days.iter_mut().zip(&used.by_day) {
                *day += w;
            }
        }
        days
    }

    // Each account's sessions by project: the accounts in their order, and
    // in each the project that used most first. `project` says which
    // project a folder sessions ran in belongs to. A project two accounts
    // worked in is there once for each.
    pub fn projects(&self, project: impl Fn(&Path) -> PathBuf) -> Vec<Project> {
        let mut out: Vec<Project> = Vec::new();
        let mut at: HashMap<(usize, PathBuf), usize> = HashMap::new();
        for (i, used) in self.sessions.iter().enumerate() {
            let folder = project(&used.session.cwd);
            let key = (used.account, folder.clone());
            let n = *at.entry(key).or_insert_with(|| {
                out.push(Project {
                    account: used.account,
                    folder,
                    weight: 0.,
                    by_day: vec![0.; self.days],
                    sessions: Vec::new(),
                });
                out.len() - 1
            });
            let p = &mut out[n];
            p.weight += used.weight;
            for (day, w) in p.by_day.iter_mut().zip(&used.by_day) {
                *day += w;
            }
            p.sessions.push(i);
        }
        out.sort_by(|a, b| {
            a.account
                .cmp(&b.account)
                .then(b.weight.total_cmp(&a.weight))
        });
        out
    }
}

pub fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    // 2026-10-20T12:00:00Z
    const NOON: i64 = 1_792_497_600;

    fn iso(at: i64) -> String {
        let days = at.div_euclid(86_400);
        let secs = at.rem_euclid(86_400);
        let (y, m, d) = crate::text::civil_from_days(days);
        format!(
            "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.000Z",
            secs / 3600,
            secs % 3600 / 60,
            secs % 60
        )
    }

    fn claude(id: &str, at: i64, input: u64, output: u64) -> String {
        format!(
            r#"{{"parentUuid":"p","type":"assistant","timestamp":"{}","message":{{"id":"{id}","model":"claude-sonnet-4-5","role":"assistant","content":[{{"type":"text","text":"hi"}}],"usage":{{"input_tokens":{input},"cache_creation_input_tokens":0,"cache_read_input_tokens":0,"output_tokens":{output}}}}}}}"#,
            iso(at)
        )
    }

    fn codex(at: i64, total: u64, last: u64, used: f64) -> String {
        format!(
            r#"{{"timestamp":"{}","type":"event_msg","payload":{{"type":"token_count","info":{{"total_token_usage":{{"input_tokens":{total},"cached_input_tokens":0,"output_tokens":0,"total_tokens":{total}}},"last_token_usage":{{"input_tokens":{last},"cached_input_tokens":0,"output_tokens":0,"total_tokens":{last}}}}},"rate_limits":{{"primary":{{"used_percent":{used},"window_minutes":300,"resets_at":{}}},"plan_type":"plus"}}}}}}"#,
            iso(at),
            NOON + 3600
        )
    }

    fn append(path: &Path, lines: &[String]) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut file = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .unwrap();
        for line in lines {
            writeln!(file, "{line}").unwrap();
        }
    }

    #[test]
    fn weights_follow_list_price_ratios() {
        let input = Tokens {
            input: 100,
            ..Tokens::default()
        };
        let output = Tokens {
            output: 100,
            ..Tokens::default()
        };
        let read = Tokens {
            cache_read: 1000,
            ..Tokens::default()
        };
        let c = |model, t| weight(Provider::Claude, model, t);
        assert_eq!(c("claude-sonnet-4-5", input), 100.);
        assert_eq!(c("claude-sonnet-4-5", output), 500.);
        assert_eq!(c("claude-sonnet-4-5", read), 100.);
        assert!((c("claude-opus-5-5", input) - 500. / 3.).abs() < 1e-9);
        assert!((c("claude-haiku-4-5", input) - 100. / 3.).abs() < 1e-9);
        // Codex counts cached input inside input.
        let cached = Tokens {
            input: 1000,
            cache_read: 900,
            output: 10,
            ..Tokens::default()
        };
        assert_eq!(weight(Provider::Codex, "", cached), 100. + 90. + 80.);
        assert_eq!(weight(Provider::Shell, "", cached), 0.);
    }

    #[test]
    fn windows_start_where_the_reset_says() {
        assert_eq!(
            window_start(Some(NOON + 600), FIVE_HOURS, NOON),
            NOON + 600 - FIVE_HOURS
        );
        // Past its reset, the next window began then at the earliest.
        assert_eq!(window_start(Some(NOON - 60), FIVE_HOURS, NOON), NOON - 60);
        assert_eq!(window_start(None, WEEK, NOON), NOON - WEEK);
    }

    #[test]
    fn a_share_is_the_part_of_the_account_percentage() {
        assert_eq!(share(25., 100., 40.), Some(10.));
        assert_eq!(share(100., 100., 40.), Some(40.));
        // Never more than the account used, nor less than nothing.
        assert_eq!(share(150., 100., 40.), Some(40.));
        assert_eq!(share(1., 100., 140.), Some(1.));
        assert_eq!(share(1., 0., 40.), None);
        assert_eq!(share(1., f64::NAN, 40.), None);
        assert_eq!(share(1., 10., f64::NAN), None);
    }

    #[test]
    fn claude_messages_count_once_however_many_lines_they_take() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("projects/-p/a.jsonl");
        // One message on three lines, the last knowing the final output.
        append(
            &file,
            &[
                claude("m1", NOON, 100, 10),
                claude("m1", NOON + 1, 100, 10),
                claude("m1", NOON + 2, 100, 40),
                r#"{"type":"user","message":{"content":"\"usage\" \"assistant\""}}"#.into(),
                claude("m2", NOON + 60, 50, 0),
            ],
        );
        let mut book = Book::new(Provider::Claude);
        book.refresh(tmp.path(), NOON - 10, NOON + 100);
        // m1: 100 + 5 * 40, m2: 50.
        assert_eq!(book.spent(0), 350.);
        assert_eq!(book.spent_by(&file, 0), 350.);
        // Its time is the first line's.
        assert_eq!(book.spent(NOON + 1), 50.);
    }

    #[test]
    fn a_message_on_many_lines_counts_once_toward_whether_its_counts_are_read() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("projects/-p/a.jsonl");
        // From a claude kennel wasn't checked on: three messages it reads,
        // each on four lines, and two whose counts are under names it
        // doesn't know, which is too many of five.
        let newer = |line: String| line.replacen(r#""type""#, r#""version":"99.0.0","type""#, 1);
        let mut lines = Vec::new();
        for (n, id) in ["m1", "m2", "m3"].into_iter().enumerate() {
            for k in 0..4 {
                lines.push(newer(claude(id, NOON + 10 * n as i64 + k, 100, 10)));
            }
        }
        for (n, id) in ["u1", "u2"].into_iter().enumerate() {
            let odd = claude(id, NOON + 60 + n as i64, 0, 0).replace("_tokens", "_count");
            lines.push(newer(odd));
        }
        append(&file, &lines);
        let mut book = Book::new(Provider::Claude);
        book.refresh(tmp.path(), NOON - 10, NOON + 100);
        let unread = book.unread_by(&file).unwrap();
        assert_eq!((unread.tally.known, unread.tally.unknown), (3, 2));
    }

    // An archived codex session's turns used the plan all the same: its
    // rollout in archived_sessions/ counts in the account's whole.
    #[test]
    fn archived_codex_rollouts_count_toward_the_account() {
        let tmp = tempfile::tempdir().unwrap();
        let open = tmp.path().join("sessions/2026/10/18/rollout-a.jsonl");
        let archived = tmp.path().join("archived_sessions/rollout-b.jsonl");
        append(&open, &[codex(NOON, 1000, 1000, 1.)]);
        append(&archived, &[codex(NOON + 5, 500, 500, 2.)]);
        let mut book = Book::new(Provider::Codex);
        book.refresh(tmp.path(), NOON - 10, NOON + 100);
        assert!(book.spent_by(&archived, NOON - 10) > 0.);
        assert_eq!(
            book.spent(NOON - 10),
            book.spent_by(&open, NOON - 10) + book.spent_by(&archived, NOON - 10)
        );
    }

    #[test]
    fn a_growing_transcript_is_read_from_where_it_stopped() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("projects/-p/a.jsonl");
        append(&file, &[claude("m1", NOON, 100, 0)]);
        // A line still being written is left for the next read.
        let mut half = claude("m2", NOON + 5, 100, 0);
        half.truncate(40);
        fs::OpenOptions::new()
            .append(true)
            .open(&file)
            .unwrap()
            .write_all(half.as_bytes())
            .unwrap();
        let mut book = Book::new(Provider::Claude);
        book.refresh(tmp.path(), 0, NOON);
        assert_eq!(book.spent(0), 100.);
        let rest = &claude("m2", NOON + 5, 100, 0)[40..];
        append(&file, &[rest.to_string(), claude("m3", NOON + 9, 1, 0)]);
        book.refresh(tmp.path(), 0, NOON);
        assert_eq!(book.spent(0), 201.);
        // Rewritten shorter: read again from the start, nothing doubled.
        fs::write(&file, claude("m9", NOON, 7, 0) + "\n").unwrap();
        book.refresh(tmp.path(), 0, NOON);
        assert_eq!(book.spent(0), 7.);
    }

    #[test]
    fn a_session_counts_its_agents_and_not_turns_it_carried_over() {
        let tmp = tempfile::tempdir().unwrap();
        let first = tmp.path().join("projects/-p/a.jsonl");
        let agent = tmp.path().join("projects/-p/a/subagents/agent-1.jsonl");
        let forked = tmp.path().join("projects/-p/b.jsonl");
        append(&first, &[claude("m1", NOON, 100, 0)]);
        append(&agent, &[claude("s1", NOON + 1, 30, 0)]);
        // A fork that starts with the first session's turn.
        append(
            &forked,
            &[claude("m1", NOON, 100, 0), claude("m2", NOON + 2, 5, 0)],
        );
        let mut book = Book::new(Provider::Claude);
        book.read(&first, NOON);
        book.refresh(tmp.path(), 0, NOON);
        assert_eq!(book.spent_by(&first, 0), 130.);
        assert_eq!(book.spent_by(&forked, 0), 5.);
        assert_eq!(book.spent(0), 135.);
    }

    #[test]
    fn a_fork_read_first_gives_back_the_turns_it_carried() {
        let tmp = tempfile::tempdir().unwrap();
        let first = tmp.path().join("projects/-p/a.jsonl");
        let forked = tmp.path().join("projects/-p/b.jsonl");
        append(
            &first,
            &[claude("m0", NOON - 3600, 10, 0), claude("m1", NOON, 100, 0)],
        );
        // The fork carries m1 from the session it came from, then its own.
        append(
            &forked,
            &[claude("m1", NOON, 100, 0), claude("m2", NOON + 2, 5, 0)],
        );
        let mut book = Book::new(Provider::Claude);
        book.read(&forked, NOON);
        book.read(&first, NOON);
        assert_eq!(book.spent_by(&first, 0), 110.);
        assert_eq!(book.spent_by(&forked, 0), 5.);
        assert_eq!(book.spent(0), 115.);
        // A later line of the message still lands with its owner.
        append(&forked, &[claude("m1", NOON + 1, 100, 20)]);
        append(&first, &[claude("m1", NOON + 1, 100, 20)]);
        book.read(&forked, NOON);
        book.read(&first, NOON);
        assert_eq!(book.spent_by(&first, 0), 210.);
        assert_eq!(book.spent(0), 215.);
    }

    // A fork whose first call is the turn it carried is as old as where it
    // came from: the turn goes to the same file whichever is read first, as
    // the folder's listing order differs between systems.
    #[test]
    fn a_turn_two_files_start_with_has_one_owner_in_any_order() {
        let tmp = tempfile::tempdir().unwrap();
        let first = tmp.path().join("projects/-p/a.jsonl");
        let forked = tmp.path().join("projects/-p/b.jsonl");
        append(&first, &[claude("m1", NOON, 100, 0)]);
        append(
            &forked,
            &[claude("m1", NOON, 100, 0), claude("m2", NOON + 2, 5, 0)],
        );
        for order in [[&first, &forked], [&forked, &first]] {
            let mut book = Book::new(Provider::Claude);
            for file in order {
                book.read(file, NOON);
            }
            assert_eq!(book.spent_by(&first, 0), 100.);
            assert_eq!(book.spent_by(&forked, 0), 5.);
            assert_eq!(book.spent(0), 105.);
        }
    }

    #[test]
    fn old_and_untouched_files_are_skipped() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("projects/-p/a.jsonl");
        append(
            &file,
            &[
                claude("old", NOON - KEEP - 10, 1000, 0),
                claude("new", NOON, 1, 0),
            ],
        );
        let mut book = Book::new(Provider::Claude);
        // Modified before `since`: not read at all.
        book.refresh(tmp.path(), now() + 3600, NOON);
        assert_eq!(book.spent(0), 0.);
        book.refresh(tmp.path(), 0, NOON);
        // Calls from before any window are not kept.
        assert_eq!(book.spent(0), 1.);
    }

    #[test]
    fn a_codex_total_written_as_null_counts_for_nothing() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("sessions/2026/10/20/rollout-x.jsonl");
        let unread =
            |at| codex(at, 0, 50, 1.).replacen("\"total_tokens\":0", "\"total_tokens\":null", 1);
        append(
            &file,
            &[
                codex(NOON, 100, 100, 1.),
                unread(NOON + 1),
                unread(NOON + 2),
                codex(NOON + 3, 250, 150, 3.),
            ],
        );
        let mut book = Book::new(Provider::Codex);
        book.refresh(tmp.path(), 0, NOON);
        assert_eq!(book.spent(0), 250.);
    }

    #[test]
    fn codex_counts_each_call_once_and_keeps_its_limits() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("sessions/2026/10/20/rollout-x.jsonl");
        append(
            &file,
            &[
                codex(NOON, 100, 100, 1.),
                // Told twice.
                codex(NOON + 1, 100, 100, 1.),
                codex(NOON + 2, 250, 150, 3.),
                r#"{"timestamp":"2026-10-20T12:00:03.000Z","type":"event_msg","payload":{"type":"token_count","info":null,"rate_limits":null}}"#.into(),
            ],
        );
        let mut book = Book::new(Provider::Codex);
        book.refresh(tmp.path(), 0, NOON);
        assert_eq!(book.spent(0), 250.);
        assert_eq!(book.spent_by(&file, NOON + 1), 150.);
        let (at, limits) = book.rate_limits().unwrap();
        assert_eq!(at, NOON + 2);
        let used = limits
            .pointer("/primary/used_percent")
            .and_then(Value::as_f64);
        assert_eq!(used, Some(3.));
    }

    #[test]
    fn a_codex_mini_model_weighs_less_than_a_full_one() {
        let tokens = Tokens {
            input: 1000,
            cache_read: 500,
            output: 100,
            ..Tokens::default()
        };
        let full = weight(Provider::Codex, "gpt-5-codex", tokens);
        let mini = weight(Provider::Codex, "gpt-5-codex-mini", tokens);
        assert_eq!(full, 500. + 50. + 800.);
        assert!((mini - full / 5.).abs() < 1e-9);
    }

    #[test]
    fn a_codex_session_that_changes_model_weighs_each_call_by_its_own() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("sessions/2026/10/20/rollout-x.jsonl");
        let context = |at, model: &str| {
            format!(
                r#"{{"timestamp":"{}","type":"turn_context","payload":{{"cwd":"/p","model":"{model}"}}}}"#,
                iso(at)
            )
        };
        append(
            &file,
            &[
                format!(
                    r#"{{"timestamp":"{}","type":"session_meta","payload":{{"id":"x","cwd":"/p","cli_version":"0.50.0"}}}}"#,
                    iso(NOON)
                ),
                context(NOON, "gpt-5-codex-mini"),
                codex(NOON + 1, 1000, 1000, 1.),
                context(NOON + 2, "gpt-5-codex"),
                codex(NOON + 3, 2000, 1000, 2.),
            ],
        );
        let mut book = Book::new(Provider::Codex);
        book.refresh(tmp.path(), 0, NOON);
        assert!((book.spent_by(&file, NOON) - (200. + 1000.)).abs() < 1e-9);
        assert!((book.spent_by(&file, NOON + 2) - 1000.).abs() < 1e-9);
    }

    #[test]
    fn two_accounts_keep_their_own_wholes() {
        let tmp = tempfile::tempdir().unwrap();
        let (home, work) = (tmp.path().join("home"), tmp.path().join("work"));
        let mine = home.join("projects/-p/a.jsonl");
        let theirs = work.join("projects/-p/b.jsonl");
        append(&mine, &[claude("a1", NOON, 300, 0)]);
        append(
            &home.join("projects/-q/c.jsonl"),
            &[claude("c1", NOON, 100, 0)],
        );
        append(&theirs, &[claude("b1", NOON, 50, 0)]);
        let (mut a, mut b) = (Book::new(Provider::Claude), Book::new(Provider::Claude));
        a.refresh(&home, 0, NOON);
        b.refresh(&work, 0, NOON);
        let start = window_start(Some(NOON + 3600), FIVE_HOURS, NOON);
        // 300 of 400 at 40% used is 30%; alone on its account, all of it.
        assert_eq!(
            share(a.spent_by(&mine, start), a.spent(start), 40.),
            Some(30.)
        );
        assert_eq!(
            share(b.spent_by(&theirs, start), b.spent(start), 12.),
            Some(12.)
        );
        // Last week's calls are not in this window.
        append(&mine, &[claude("a0", NOON - 2 * 86_400, 1000, 0)]);
        a.refresh(&home, 0, NOON);
        assert_eq!(a.spent_by(&mine, start), 300.);
        assert_eq!(a.spent_by(&mine, NOON - WEEK), 1300.);
    }

    fn session(provider: Provider, id: &str, cwd: &str, config: &Path, path: &Path) -> Session {
        Session {
            provider,
            id: id.into(),
            cwd: cwd.into(),
            title: format!("{id}'s first prompt"),
            modified: SystemTime::now(),
            config: config.to_path_buf(),
            path: path.to_path_buf(),
            headless: false,
            version: None,
        }
    }

    fn history(found: &[Session], days: i64, now: i64, tz: i64) -> History {
        let since = days_back(days, now, &|_| tz);
        History::of(found, since, now, &|_| tz, &AtomicBool::new(false)).unwrap()
    }

    fn weight_of(h: &History, id: &str) -> f64 {
        h.sessions
            .iter()
            .find(|u| u.session.id == id)
            .map_or(0., |u| u.weight)
    }

    #[test]
    fn the_history_spreads_two_agents_and_two_accounts_over_their_days() {
        let tmp = tempfile::tempdir().unwrap();
        let (work, own) = (tmp.path().join("work"), tmp.path().join("own"));
        let codex_home = tmp.path().join("codex");
        let api = work.join("projects/-api/a.jsonl");
        let web = own.join("projects/-web/b.jsonl");
        let rollout = codex_home.join("sessions/2026/10/18/rollout-c.jsonl");
        // Today, yesterday and three days back, at noon UTC.
        append(
            &api,
            &[
                claude("m1", NOON - 3 * 86_400, 100, 0),
                claude("m2", NOON, 200, 0),
            ],
        );
        append(&web, &[claude("m3", NOON - 86_400, 50, 0)]);
        append(
            &rollout,
            &[
                codex(NOON - 2 * 86_400, 1000, 1000, 1.),
                codex(NOON, 1300, 300, 2.),
            ],
        );
        let found = [
            session(Provider::Claude, "a", "/api", &work, &api),
            session(Provider::Claude, "b", "/web", &own, &web),
            session(Provider::Codex, "c", "/api", &codex_home, &rollout),
        ];
        let h = history(&found, 7, NOON, 0);
        assert_eq!(h.days, 7);
        assert_eq!(weight_of(&h, "a"), 300.);
        assert_eq!(weight_of(&h, "b"), 50.);
        assert_eq!(weight_of(&h, "c"), 1300.);
        // Three accounts, claude's first, each its own whole: a Codex
        // weight and a Claude one are not the same unit, and two Claude
        // accounts are two plans.
        let accounts: Vec<(Provider, &Path, f64)> = h
            .accounts
            .iter()
            .map(|a| (a.provider, a.config.as_path(), a.weight))
            .collect();
        assert_eq!(
            accounts,
            [
                (Provider::Claude, own.as_path(), 50.),
                (Provider::Claude, work.as_path(), 300.),
                (Provider::Codex, codex_home.as_path(), 1300.),
            ]
        );
        let order: Vec<(&str, usize)> = h
            .sessions
            .iter()
            .map(|u| (u.session.id.as_str(), u.account))
            .collect();
        assert_eq!(order, [("b", 0), ("a", 1), ("c", 2)]);
        // Each day where its calls were.
        assert_eq!(h.by_day(1), [0., 0., 0., 100., 0., 0., 200.]);
        assert_eq!(h.by_day(2), [0., 0., 0., 0., 1000., 0., 300.]);
        assert_eq!(h.sessions[1].calls, 2);
        // By project, within each account: /api is all of what work's
        // account and codex used, though codex weighed far more.
        let projects = h.projects(|cwd| cwd.to_path_buf());
        let shares: Vec<(usize, PathBuf, f64)> = projects
            .iter()
            .map(|p| (p.account, p.folder.clone(), h.percent(p.account, p.weight)))
            .collect();
        assert_eq!(
            shares,
            [
                (0, PathBuf::from("/web"), 100.),
                (1, PathBuf::from("/api"), 100.),
                (2, PathBuf::from("/api"), 100.),
            ]
        );
        assert_eq!(projects[1].sessions, [1]);
        // Three days only reaches back to the day before yesterday.
        let h = history(&found, 3, NOON, 0);
        assert_eq!(weight_of(&h, "a"), 200.);
        assert_eq!(h.by_day(2), [1000., 0., 300.]);
    }

    #[test]
    fn a_projects_share_is_of_its_own_accounts_use() {
        let tmp = tempfile::tempdir().unwrap();
        let codex_home = tmp.path().join("codex");
        let api = tmp.path().join("projects/-api/a.jsonl");
        let web = tmp.path().join("projects/-web/b.jsonl");
        let rollout = codex_home.join("sessions/2026/10/20/rollout-c.jsonl");
        append(&api, &[claude("m1", NOON, 300, 0)]);
        append(&web, &[claude("m2", NOON, 700, 0)]);
        // A codex session that read a great deal, all in api.
        append(&rollout, &[codex(NOON, 100_000, 100_000, 1.)]);
        let found = [
            session(Provider::Claude, "a", "/api", tmp.path(), &api),
            session(Provider::Claude, "b", "/web", tmp.path(), &web),
            session(Provider::Codex, "c", "/api", &codex_home, &rollout),
        ];
        let h = history(&found, 7, NOON + 60, 0);
        let projects = h.projects(|cwd| cwd.to_path_buf());
        let shares: Vec<(Provider, PathBuf, f64)> = projects
            .iter()
            .map(|p| {
                let a = &h.accounts[p.account];
                let share = h.percent(p.account, p.weight).round();
                (a.provider, p.folder.clone(), share)
            })
            .collect();
        // web ate claude's week, whatever codex did in api.
        assert_eq!(
            shares,
            [
                (Provider::Claude, PathBuf::from("/web"), 70.),
                (Provider::Claude, PathBuf::from("/api"), 30.),
                (Provider::Codex, PathBuf::from("/api"), 100.),
            ]
        );
    }

    #[test]
    fn a_day_across_a_change_of_clocks_ends_at_its_own_midnight() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("projects/-p/a.jsonl");
        // An hour ahead of UTC until NOON, two hours after it, as a clock
        // put forward. 22:30 UTC the day before NOON's is 23:30 there, so
        // that day's, though the offset now would put it on the next one;
        // 22:30 UTC on NOON's day is 00:30 the day after there.
        let midnight = NOON + 12 * 3600;
        append(
            &file,
            &[
                claude("m1", midnight - 86_400 - 5400, 1, 0),
                claude("m2", midnight - 5400, 2, 0),
            ],
        );
        let found = [session(Provider::Claude, "a", "/p", tmp.path(), &file)];
        let offset = |at: i64| if at < NOON { 3600 } else { 7200 };
        let now = midnight + 3600;
        let since = days_back(3, now, &offset);
        // Local midnight two days back, an hour ahead of UTC then.
        assert_eq!(since, midnight - 2 * 86_400 - 3600);
        let h = History::of(&found, since, now, &offset, &AtomicBool::new(false)).unwrap();
        assert_eq!(h.by_day(0), [1., 0., 2.]);
    }

    #[test]
    fn a_fork_in_the_history_counts_the_turns_it_carried_once() {
        let tmp = tempfile::tempdir().unwrap();
        let first = tmp.path().join("projects/-p/a.jsonl");
        let forked = tmp.path().join("projects/-p/b.jsonl");
        append(
            &first,
            &[claude("m0", NOON - 3600, 10, 0), claude("m1", NOON, 100, 0)],
        );
        append(
            &forked,
            &[claude("m1", NOON, 100, 0), claude("m2", NOON + 2, 5, 0)],
        );
        // The fork first, as a newest-first scan lists it.
        let found = [
            session(Provider::Claude, "b", "/p", tmp.path(), &forked),
            session(Provider::Claude, "a", "/p", tmp.path(), &first),
        ];
        let h = history(&found, 7, NOON + 60, 0);
        assert_eq!(weight_of(&h, "a"), 110.);
        assert_eq!(weight_of(&h, "b"), 5.);
        assert_eq!(h.total(0), 115.);
        assert_eq!(h.sessions[1].calls, 1);
    }

    #[test]
    fn a_message_on_several_lines_counts_once_in_the_history() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("projects/-p/a.jsonl");
        append(
            &file,
            &[
                claude("m1", NOON, 100, 10),
                claude("m1", NOON + 1, 100, 10),
                claude("m1", NOON + 2, 100, 40),
            ],
        );
        let found = [session(Provider::Claude, "a", "/p", tmp.path(), &file)];
        let h = history(&found, 7, NOON + 60, 0);
        assert_eq!(h.sessions[0].weight, 300.);
        assert_eq!(h.sessions[0].calls, 1);
    }

    #[test]
    fn a_session_in_a_format_kennel_doesnt_know_is_left_out_and_counted() {
        let tmp = tempfile::tempdir().unwrap();
        let known = tmp.path().join("projects/-p/a.jsonl");
        let newer = tmp.path().join("projects/-p/b.jsonl");
        let newer_too = tmp.path().join("projects/-p/c.jsonl");
        append(&known, &[claude("m1", NOON, 100, 0)]);
        // Counts under names kennel doesn't know, from a version it wasn't
        // checked on.
        let odd = |id: &str| {
            format!(
                r#"{{"type":"assistant","version":"3.0.1","timestamp":"{}","message":{{"id":"{id}","model":"claude-sonnet-5","usage":{{"in":10,"out":2}}}}}}"#,
                iso(NOON)
            )
        };
        append(&newer, &[odd("n1"), odd("n2")]);
        append(&newer_too, &[odd("n3"), odd("n4")]);
        let found = [
            session(Provider::Claude, "a", "/p", tmp.path(), &known),
            session(Provider::Claude, "b", "/p", tmp.path(), &newer),
            session(Provider::Claude, "c", "/p", tmp.path(), &newer_too),
        ];
        let h = history(&found, 7, NOON + 60, 0);
        assert_eq!(h.sessions.len(), 1);
        assert_eq!(
            h.unread,
            [Skipped {
                provider: Provider::Claude,
                version: Some("3.0".into()),
                sessions: 2,
            }]
        );
        assert_eq!(
            h.unread[0].message(),
            "2 sessions from claude 3.0 aren't read yet"
        );
    }

    #[test]
    fn days_start_at_local_midnight() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("projects/-p/a.jsonl");
        // 23:30 and 00:30 UTC, either side of midnight there.
        let midnight = NOON + 12 * 3600;
        append(
            &file,
            &[
                claude("m1", midnight - 1800, 1, 0),
                claude("m2", midnight + 1800, 2, 0),
            ],
        );
        let found = [session(Provider::Claude, "a", "/p", tmp.path(), &file)];
        let now = midnight + 3 * 3600;
        assert_eq!(history(&found, 2, now, 0).by_day(0), [1., 2.]);
        // An hour ahead of UTC both fall on the later day.
        assert_eq!(history(&found, 2, now, 3600).by_day(0), [0., 3.]);
        // Two hours behind, both on the earlier one, yesterday there, so
        // today alone has none.
        assert_eq!(history(&found, 2, now, -2 * 3600).by_day(0), [3., 0.]);
        assert_eq!(history(&found, 1, now, -2 * 3600).total(0), 0.);
        assert_eq!(days_back(1, now, &|_| 3600), midnight - 3600);
    }

    #[test]
    fn the_history_weighs_each_session_as_the_brake_does() {
        let tmp = tempfile::tempdir().unwrap();
        let first = tmp.path().join("projects/-p/a.jsonl");
        let agent = tmp.path().join("projects/-p/a/subagents/agent-1.jsonl");
        let forked = tmp.path().join("projects/-p/b.jsonl");
        append(
            &first,
            &[
                claude("m1", NOON - 86_400, 100, 3),
                claude("m1", NOON - 86_400, 100, 9),
            ],
        );
        append(&agent, &[claude("s1", NOON - 60, 30, 1)]);
        append(
            &forked,
            &[
                claude("m1", NOON - 86_400, 100, 9),
                claude("m2", NOON, 5, 2),
            ],
        );
        let found = [
            session(Provider::Claude, "b", "/p", tmp.path(), &forked),
            session(Provider::Claude, "a", "/p", tmp.path(), &first),
        ];
        let now = NOON + 60;
        let mut book = Book::new(Provider::Claude);
        book.refresh(tmp.path(), 0, now);
        // Both started on m1 at the same second, so neither the order the
        // sessions were found in nor the one the folder lists them in may
        // decide whose it is.
        for found in [found.clone(), [found[1].clone(), found[0].clone()]] {
            let h = history(&found, 7, now, 0);
            let since = h.since;
            assert_eq!(weight_of(&h, "a"), book.spent_by(&first, since));
            assert_eq!(weight_of(&h, "b"), book.spent_by(&forked, since));
            assert_eq!(h.total(0), book.spent(since));
        }
        let mut backwards = Book::new(Provider::Claude);
        for path in [&forked, &agent, &first] {
            backwards.read(path, now);
        }
        for path in [&first, &forked] {
            assert_eq!(backwards.spent_by(path, 0), book.spent_by(path, 0));
        }
    }

    #[test]
    fn a_stopped_history_gives_up() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("projects/-p/a.jsonl");
        append(&file, &[claude("m1", NOON, 1, 0)]);
        let found = [session(Provider::Claude, "a", "/p", tmp.path(), &file)];
        let stop = AtomicBool::new(true);
        assert!(History::of(&found, NOON - WEEK, NOON, &|_| 0, &stop).is_none());
    }

    // How long reading a real account takes, the first time and again:
    // KENNEL_SHARE_ROOT=~/.claude cargo test -p kennel share::tests::timing
    // -- --ignored --nocapture. Read-only, like everything here.
    #[test]
    #[ignore]
    fn timing() {
        let Some(root) = std::env::var_os("KENNEL_SHARE_ROOT") else {
            return;
        };
        let root = PathBuf::from(root);
        let provider = if root.join("projects").is_dir() {
            Provider::Claude
        } else {
            Provider::Codex
        };
        let now = now();
        for (window, since) in [("5 hours", now - FIVE_HOURS), ("week", now - WEEK)] {
            let mut book = Book::new(provider);
            let first = std::time::Instant::now();
            book.refresh(&root, since, now);
            let first = first.elapsed();
            let again = std::time::Instant::now();
            book.refresh(&root, since, now);
            let again = again.elapsed();
            println!(
                "{window}: {} files, first read {first:?}, again {again:?}, weight {:.0}",
                book.files.len(),
                book.spent(since)
            );
        }
    }
}
