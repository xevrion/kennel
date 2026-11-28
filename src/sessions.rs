use std::cmp::Reverse;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, SystemTime};

use serde::Deserialize;

use crate::launch::{self, Roots};
use crate::provider::Provider;
use crate::text::unpasted;

const CHUNK: usize = 64 * 1024;
const HEAD_CAP: usize = 2 * 1024 * 1024;
// How far past HEAD_CAP the head reads to get over one long first line
// (read_head).
const SKIP_CAP: usize = 16 * 1024 * 1024;
const TITLE_CHARS: usize = 120;
const UNTITLED: &str = "untitled";
// A transcript written this recently is probably still open somewhere else.
pub const LIVE: Duration = Duration::from_secs(120);

// Claude records these as user messages, but the user never typed them. The
// last is a compaction's summary, which newer versions also mark
// isCompactSummary.
const INJECTED: [&str; 7] = [
    "<command-name>",
    "<local-command",
    "<system-reminder>",
    "<task-notification>",
    "<bash-",
    "[Request interrupted",
    "This session is being continued from a previous conversation",
];

#[derive(Clone, Debug)]
pub struct Session {
    pub provider: Provider,
    pub id: String,
    pub cwd: PathBuf,
    pub title: String,
    pub modified: SystemTime,
    // The claude or codex directory it was found in, which says which
    // account resumes it (see Roots).
    pub config: PathBuf,
    // The transcript itself, for searching inside it.
    pub path: PathBuf,
    // Run by a program, not typed in: `claude -p`, the agent SDKs, `codex
    // exec`. Read from what the CLI records about how it was started.
    pub headless: bool,
    // The CLI version it started with, as its transcript names it (see
    // formats.rs).
    pub version: Option<String>,
}

impl Session {
    pub fn is_live(&self) -> bool {
        live(self.modified)
    }

    // A codex session someone archived (`codex archive`, or the archive
    // button of codex's other apps), which codex keeps in archived_sessions/
    // and won't resume until it is unarchived.
    pub fn archived(&self) -> bool {
        self.provider == Provider::Codex && self.path.starts_with(self.config.join(CODEX_ARCHIVED))
    }
}

// The folders under a codex folder (CODEX_HOME) that hold its rollouts:
// sessions/YYYY/MM/DD, and archived_sessions/, where codex moves the ones
// it archives under the same file names, all in one folder.
pub const CODEX_SESSIONS: &str = "sessions";
pub const CODEX_ARCHIVED: &str = "archived_sessions";

// Whether a transcript last written at `modified` is probably still open
// somewhere else.
pub fn live(modified: SystemTime) -> bool {
    SystemTime::now()
        .duration_since(modified)
        .is_ok_and(|age| age < LIVE)
}

// Every account's sessions; two roots that share a directory read it once.
pub fn scan(roots: &[Roots]) -> Vec<Session> {
    scan_since(roots, SystemTime::UNIX_EPOCH)
}

// Only the sessions written to since `since`. The rest cost a stat each,
// never a read, so this stays quick however many sessions there are.
pub fn scan_since(roots: &[Roots], since: SystemTime) -> Vec<Session> {
    scan_since_without(roots, since, &[])
}

// Like scan_since, leaving out the sessions in `skip` before reading them,
// by their file names: claude names a transcript `ID.jsonl`, codex a
// rollout `rollout-DATE-ID.jsonl`.
pub fn scan_since_without(roots: &[Roots], since: SystemTime, skip: &[String]) -> Vec<Session> {
    let mut files = Vec::new();
    let mut seen: Vec<&Path> = Vec::new();
    for r in roots {
        if !seen.contains(&r.claude.as_path()) {
            seen.push(&r.claude);
            files.extend(claude_files(&r.claude));
        }
        if !seen.contains(&r.codex.as_path()) {
            seen.push(&r.codex);
            codex_files(&r.codex, &mut files);
        }
    }
    files.retain(|t| t.modified >= since && !named_in(&t.path, skip));
    read_all(&files)
}

fn named_in(path: &Path, ids: &[String]) -> bool {
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
    let Some(stem) = name.strip_suffix(".jsonl") else {
        return false;
    };
    ids.iter().any(|id| {
        !id.is_empty()
            && (stem == id
                || stem
                    .strip_suffix(id.as_str())
                    .is_some_and(|s| s.ends_with('-')))
    })
}

// The sessions that may have changed files under `folders`: the ones started
// in one of them, in a folder inside one, or in a folder that holds one,
// since an agent started in ~ can still edit ~/Coding/api. Claude keeps each
// folder's sessions in a project folder named after it, so only those
// project folders are read; every Codex rollout costs a read of its head.
pub fn near(roots: &[Roots], folders: &[PathBuf]) -> Vec<Session> {
    // Each folder's own name, and for the folder and anything inside it the
    // start their names share. A folder inside one whose name is cut short
    // and hashed still starts that way; the folders the sessions say they
    // ran in sort out the rest.
    let mut names: Vec<(String, Option<String>)> = Vec::new();
    for folder in folders {
        let mut stem = dashed(&folder.to_string_lossy());
        stem.truncate(PROJECT_NAME);
        names.push((project_name(folder), Some(stem)));
        for up in folder.ancestors().skip(1) {
            names.push((project_name(up), None));
        }
    }
    let wanted = |name: &str| {
        names.iter().any(|(n, stem)| {
            name == n
                || stem.as_ref().is_some_and(|stem| {
                    name.strip_prefix(stem.as_str())
                        .is_some_and(|r| r.starts_with('-'))
                })
        })
    };
    let mut files = Vec::new();
    let mut seen: Vec<&Path> = Vec::new();
    for r in roots {
        if !seen.contains(&r.claude.as_path()) {
            seen.push(&r.claude);
            for project in entries(&r.claude.join("projects")) {
                let name = project.file_name().and_then(|n| n.to_str()).unwrap_or("");
                if !wanted(name) {
                    continue;
                }
                for path in entries(&project) {
                    if path.extension().is_some_and(|e| e == "jsonl") {
                        files.extend(transcript(Provider::Claude, &r.claude, path));
                    }
                }
            }
        }
        if !seen.contains(&r.codex.as_path()) {
            seen.push(&r.codex);
            codex_files(&r.codex, &mut files);
        }
    }
    let mut sessions = read_all(&files);
    sessions.retain(|s| {
        folders
            .iter()
            .any(|f| s.cwd.starts_with(f) || f.starts_with(&s.cwd))
    });
    sessions
}

// Claude cuts a project folder's name to this many characters, and adds a
// hash of the whole path after it.
const PROJECT_NAME: usize = 200;

// The folder Claude keeps a working folder's sessions in, under projects/:
// the path with every character but a letter or digit made a dash, so
// /home/me/my.app is -home-me-my-app. A name longer than PROJECT_NAME is cut
// there and ends in a dash and the path's hash, as Claude Code 2.1 names it.
pub fn project_name(folder: &Path) -> String {
    let path = folder.to_string_lossy();
    let mut name = dashed(&path);
    if name.len() > PROJECT_NAME {
        name.truncate(PROJECT_NAME);
        name.push('-');
        name.push_str(&base36(string_hash(&path).unsigned_abs()));
    }
    name
}

// Counted the way JavaScript counts a string: a character outside the basic
// plane is two, and makes two dashes.
fn dashed(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    for c in path.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else {
            out.extend(std::iter::repeat_n('-', c.len_utf16()));
        }
    }
    out
}

// The 32-bit hash Claude names long folders by: h * 31 + each UTF-16 unit,
// wrapping.
fn string_hash(text: &str) -> i32 {
    text.encode_utf16().fold(0i32, |h, unit| {
        h.wrapping_mul(31).wrapping_add(i32::from(unit))
    })
}

fn base36(mut n: u32) -> String {
    const DIGITS: &[u8; 36] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let mut out = Vec::new();
    loop {
        out.push(DIGITS[(n % 36) as usize]);
        n /= 36;
        if n == 0 {
            break;
        }
    }
    out.into_iter().rev().map(char::from).collect()
}

// The transcripts of the agents a Claude session started (its Task tool,
// workflows), kept in a folder named after the session beside its
// transcript, at any depth below `subagents`. Their edits are the session's.
pub fn subagent_transcripts(session: &Session) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if session.provider == Provider::Claude {
        walk_jsonl(&session.path.with_extension("").join("subagents"), &mut out);
    }
    out
}

fn walk_jsonl(dir: &Path, out: &mut Vec<PathBuf>) {
    for path in entries(dir) {
        if path.extension().is_some_and(|e| e == "jsonl") {
            out.push(path);
        } else if path.is_dir() {
            walk_jsonl(&path, out);
        }
    }
}

fn read_all(files: &[Transcript]) -> Vec<Session> {
    let threads = thread::available_parallelism().map_or(4, |n| n.get().min(8));
    let per_thread = files.len().div_ceil(threads).max(1);
    let mut sessions: Vec<Session> = thread::scope(|s| {
        let handles: Vec<_> = files
            .chunks(per_thread)
            .map(|chunk| s.spawn(|| chunk.iter().filter_map(read_session).collect::<Vec<_>>()))
            .collect();
        handles
            .into_iter()
            .flat_map(|h| h.join().unwrap_or_default())
            .collect()
    });
    // A rollout codex is moving to archived_sessions/ can be seen in both
    // folders for a moment: the copy still in sessions/ is the one listed.
    if sessions.iter().any(Session::archived) {
        let unarchived: std::collections::HashSet<(PathBuf, String)> = sessions
            .iter()
            .filter(|s| s.provider == Provider::Codex && !s.archived())
            .map(|s| (s.config.clone(), s.id.clone()))
            .collect();
        sessions
            .retain(|s| !s.archived() || !unarchived.contains(&(s.config.clone(), s.id.clone())));
    }
    sessions.sort_by_key(|s| Reverse(s.modified));
    sessions
}

pub fn title(roots: &Roots, provider: Provider, id: &str) -> Option<String> {
    let session = find(roots, provider, id)?;
    (session.title != UNTITLED).then_some(session.title)
}

// One session by its id, as scan would list it.
pub fn find(roots: &Roots, provider: Provider, id: &str) -> Option<Session> {
    if !launch::is_session_id(id) {
        return None;
    }
    let path = match provider {
        Provider::Claude => launch::claude_transcript(roots, id)?,
        Provider::Codex => rollout_anywhere(&roots.codex, id)?,
        Provider::Shell => return None,
    };
    let config = roots.dir(provider)?.to_path_buf();
    read_session(&transcript(provider, &config, path)?)
}

struct Transcript {
    provider: Provider,
    config: PathBuf,
    path: PathBuf,
    modified: SystemTime,
}

fn transcript(provider: Provider, config: &Path, path: PathBuf) -> Option<Transcript> {
    let meta = fs::metadata(&path).ok()?;
    if !meta.is_file() {
        return None;
    }
    let modified = meta.modified().ok()?;
    Some(Transcript {
        provider,
        config: config.to_path_buf(),
        path,
        modified,
    })
}

fn claude_files(config: &Path) -> Vec<Transcript> {
    let mut out = Vec::new();
    for project in entries(&config.join("projects")) {
        for path in entries(&project) {
            if path.extension().is_some_and(|e| e == "jsonl") {
                out.extend(transcript(Provider::Claude, config, path));
            }
        }
    }
    out
}

// Every rollout under a codex folder, archived ones last. Codex moves a
// rollout when it archives it, but one caught between the two folders is
// listed once, from sessions/ (read_all).
fn codex_files(config: &Path, out: &mut Vec<Transcript>) {
    walk_codex(config, &config.join(CODEX_SESSIONS), out);
    walk_codex(config, &config.join(CODEX_ARCHIVED), out);
}

fn walk_codex(config: &Path, dir: &Path, out: &mut Vec<Transcript>) {
    for path in entries(dir) {
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if name.starts_with("rollout-") && name.ends_with(".jsonl") {
            out.extend(transcript(Provider::Codex, config, path));
        } else if path.is_dir() {
            walk_codex(config, &path, out);
        }
    }
}

// A Codex session's rollout file, by its id.
pub fn rollout(roots: &Roots, id: &str) -> Option<PathBuf> {
    rollout_in(&roots.codex, id)
}

// The same, under one codex folder (CODEX_HOME): in the folders of the
// days its id names first (rollout_on_its_day), then anywhere.
pub fn rollout_in(codex: &Path, id: &str) -> Option<PathBuf> {
    rollout_on_its_day(codex, id).or_else(|| rollout_anywhere(codex, id))
}

// The whole walk of sessions/, then archived_sessions/, which takes tens
// of milliseconds on a big one (codex_find_bench): never on the UI thread
// for a tab that wakes.
pub fn rollout_anywhere(codex: &Path, id: &str) -> Option<PathBuf> {
    if !launch::is_session_id(id) {
        return None;
    }
    let suffix = format!("-{id}.jsonl");
    find_rollout(&codex.join(CODEX_SESSIONS), &suffix)
        .or_else(|| find_rollout(&codex.join(CODEX_ARCHIVED), &suffix))
}

// A rollout looked for only in the day folders its id's time names. codex
// files a rollout under sessions/YYYY/MM/DD for the local day it began, and
// its ids are UUIDv7, whose first 48 bits are that moment in milliseconds
// since 1970, in UTC. The local day is the UTC day or one either side of it,
// so three folders hold it, and looking costs three directory reads where
// the whole walk reads every day codex was used. An id of another version
// (older codex used random ones) names no time: None.
pub fn rollout_on_its_day(codex: &Path, id: &str) -> Option<PathBuf> {
    if !launch::is_session_id(id) {
        return None;
    }
    let suffix = format!("-{id}.jsonl");
    let sessions = codex.join(CODEX_SESSIONS);
    let day = id_day(id)?;
    (day - 1..=day + 1).find_map(|day| {
        let (year, month, date) = crate::text::civil_from_days(day);
        let dir = sessions.join(format!("{year:04}/{month:02}/{date:02}"));
        entries(&dir).find(|path| {
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            name.starts_with("rollout-") && name.ends_with(&suffix)
        })
    })
}

// The UTC day, counted from 1970, a UUIDv7 id was made on.
fn id_day(id: &str) -> Option<i64> {
    let hex: String = id.chars().filter(|c| *c != '-').collect();
    if hex.len() != 32 || hex.as_bytes()[12] != b'7' {
        return None;
    }
    let millis = i64::from_str_radix(&hex[..12], 16).ok()?;
    Some(millis / 86_400_000)
}

// Matches on the file name first, so finding one rollout never stats the rest.
fn find_rollout(dir: &Path, suffix: &str) -> Option<PathBuf> {
    for path in entries(dir) {
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if name.starts_with("rollout-") && name.ends_with(suffix) {
            return Some(path);
        }
        if !name.ends_with(".jsonl")
            && path.is_dir()
            && let Some(found) = find_rollout(&path, suffix)
        {
            return Some(found);
        }
    }
    None
}

fn entries(dir: &Path) -> impl Iterator<Item = PathBuf> {
    fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
}

fn read_session(t: &Transcript) -> Option<Session> {
    let mut file = File::open(&t.path).ok()?;
    let (id, cwd, title, started, version) = match t.provider {
        Provider::Claude => {
            let id = t.path.file_stem()?.to_str()?.to_string();
            let (cwd, title, entrypoint, version) = claude(&mut file)?;
            (id, cwd, title, entrypoint, version)
        }
        _ => codex(&mut file)?,
    };
    Some(Session {
        provider: t.provider,
        id,
        cwd: PathBuf::from(cwd),
        title: clean(&title).unwrap_or_else(|| UNTITLED.into()),
        modified: t.modified,
        config: t.config.clone(),
        path: t.path.clone(),
        headless: started.as_deref().is_some_and(headless),
        version,
    })
}

// Claude records how it was started as its `entrypoint`: "cli" typed in,
// "sdk-cli" for `claude -p` and "sdk-ts" or "sdk-py" for the SDKs. Codex
// records its `originator`: "codex_exec" for `codex exec`, and its SDK
// runs exec too. A session with neither counts as typed in.
fn headless(started: &str) -> bool {
    started.contains("sdk") || started.contains("exec")
}

#[derive(Default)]
struct Titles {
    custom: Option<String>,
    ai: Option<String>,
}

impl Titles {
    fn take(&mut self, line: &str) {
        if !line.contains("-title\"") {
            return;
        }
        let Ok(r) = serde_json::from_str::<ClaudeRecord>(line) else {
            return;
        };
        match r.kind.as_deref() {
            Some("custom-title") if r.custom_title.is_some() => self.custom = r.custom_title,
            Some("ai-title") if r.ai_title.is_some() => self.ai = r.ai_title,
            _ => {}
        }
    }

    fn or(self, other: Titles) -> Titles {
        Titles {
            custom: self.custom.or(other.custom),
            ai: self.ai.or(other.ai),
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ClaudeRecord {
    #[serde(rename = "type")]
    kind: Option<String>,
    cwd: Option<String>,
    #[serde(default)]
    is_meta: bool,
    #[serde(default)]
    is_sidechain: bool,
    #[serde(default)]
    is_compact_summary: bool,
    message: Option<Message>,
    custom_title: Option<String>,
    ai_title: Option<String>,
    entrypoint: Option<String>,
    version: Option<String>,
}

#[derive(Deserialize)]
struct Message {
    content: Option<Content>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Content {
    Text(String),
    Blocks(Vec<Block>),
}

// Only text blocks carry `text`; tool calls, tool output, thinking and images
// keep theirs under other names, which are skipped unread.
#[derive(Deserialize)]
pub(crate) struct Block {
    #[serde(rename = "type")]
    pub(crate) kind: Option<String>,
    pub(crate) text: Option<String>,
}

// The folder, the title, the entrypoint and the version.
type ClaudeHead = (String, String, Option<String>, Option<String>);

fn claude(file: &mut File) -> Option<ClaudeHead> {
    let mut cwd = None;
    let mut prompt = None;
    let mut entrypoint = None;
    let mut version = None;
    let mut head = Titles::default();
    let read = read_head(file, |line| {
        head.take(line);
        let wanted = cwd.is_none() || (prompt.is_none() && line.contains("\"user\""));
        if wanted && let Ok(r) = serde_json::from_str::<ClaudeRecord>(line) {
            if cwd.is_none() {
                cwd = r.cwd.clone();
            }
            if entrypoint.is_none() {
                entrypoint = r.entrypoint.clone();
            }
            if version.is_none() {
                version = r.version.clone();
            }
            if prompt.is_none() {
                prompt = user_prompt(r);
            }
        }
        cwd.is_some() && prompt.is_some()
    });

    let titles = if read.whole {
        head
    } else {
        let mut tail = Titles::default();
        for line in tail_lines(file).lines() {
            tail.take(line);
            // The last resort: the tail's folder can be one the agent went
            // into later.
            if cwd.is_none() && line.contains("\"cwd\"") {
                cwd = serde_json::from_str::<ClaudeRecord>(line)
                    .ok()
                    .and_then(|r| r.cwd);
            }
        }
        tail.or(head)
    };
    // A line too long to read that starts as your own prompt is one with
    // pasted images, which counts as one with no words, as a prompt of only
    // images does. Any other long record says nothing about a prompt.
    if prompt.is_none() && read.skipped.as_deref().is_some_and(starts_a_prompt) {
        prompt = Some(String::new());
    }
    if prompt.is_none() && titles.custom.is_none() && titles.ai.is_none() {
        return None;
    }
    let title = titles.custom.or(titles.ai).or(prompt).unwrap_or_default();
    Some((cwd?, title, entrypoint, version))
}

// Whether the start of a record cut short is a prompt you typed. A flag
// written as a bare key can't be inside a string, where quotes are escaped,
// so one anywhere in the start rules it out. A flag claude writes after the
// message is past the cut, so the start must also hold an image: pasted
// images are what make a prompt that long, while a meta or summary record
// is text.
fn starts_a_prompt(start: &str) -> bool {
    let (fields, message) = start.split_once("\"message\"").unwrap_or((start, ""));
    fields.contains("\"type\":\"user\"")
        && message.contains("\"type\":\"image\"")
        && ![
            "\"isMeta\":true",
            "\"isSidechain\":true",
            "\"isCompactSummary\":true",
        ]
        .iter()
        .any(|flag| start.contains(flag))
}

fn user_prompt(r: ClaudeRecord) -> Option<String> {
    if r.kind.as_deref() != Some("user") || r.is_meta || r.is_sidechain || r.is_compact_summary {
        return None;
    }
    match r.message?.content? {
        Content::Text(text) => typed(&text),
        Content::Blocks(blocks) => {
            let text = blocks
                .iter()
                .filter(|b| b.kind.as_deref() == Some("text"))
                .find_map(|b| typed(b.text.as_deref()?));
            let image = blocks.iter().any(|b| b.kind.as_deref() == Some("image"));
            text.or_else(|| image.then(String::new))
        }
    }
}

pub(crate) fn typed(text: &str) -> Option<String> {
    let text = text.trim();
    // Skills and custom slash commands arrive wrapped in tags, but they do send a prompt.
    if text.starts_with("<command-message>") {
        let name = tag(text, "command-name")?;
        let args = tag(text, "command-args").unwrap_or("");
        return Some(format!("{name} {args}"));
    }
    if text.is_empty() || INJECTED.iter().any(|p| text.starts_with(p)) {
        return None;
    }
    Some(text.to_string())
}

fn tag<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    let start = text.find(&format!("<{name}>"))? + name.len() + 2;
    let len = text[start..].find(&format!("</{name}>"))?;
    Some(&text[start..start + len])
}

#[derive(Deserialize)]
pub(crate) struct CodexRecord {
    #[serde(rename = "type")]
    pub(crate) kind: String,
    pub(crate) payload: CodexPayload,
}

#[derive(Deserialize)]
pub(crate) struct CodexPayload {
    #[serde(rename = "type")]
    pub(crate) kind: Option<String>,
    id: Option<String>,
    cwd: Option<String>,
    pub(crate) message: Option<String>,
    originator: Option<String>,
    cli_version: Option<String>,
}

// The id, the folder, the title, the originator and the version.
type CodexHead = (String, String, String, Option<String>, Option<String>);

fn codex(file: &mut File) -> Option<CodexHead> {
    let mut meta = None;
    let mut originator = None;
    let mut version = None;
    let mut prompt = None;
    read_head(file, |line| {
        if prompt.is_some() {
            return true;
        }
        let wanted = if meta.is_none() {
            "\"session_meta\""
        } else {
            "\"user_message\""
        };
        if !line.contains(wanted) {
            return false;
        }
        let Ok(r) = serde_json::from_str::<CodexRecord>(line) else {
            return false;
        };
        match (r.kind.as_str(), r.payload.kind.as_deref()) {
            ("session_meta", _) => {
                originator = r.payload.originator;
                version = r.payload.cli_version;
                meta = r.payload.id.zip(r.payload.cwd);
            }
            // A task codex sent encrypted is no title (text::encrypted).
            ("event_msg", Some("user_message")) => {
                prompt = (r.payload.message)
                    .filter(|m| !m.trim().is_empty() && !crate::text::encrypted(m));
            }
            _ => {}
        }
        prompt.is_some()
    });
    let (id, cwd) = meta?;
    Some((id, cwd, prompt?, originator, version))
}

// What read_head saw: every line but a skipped one (`whole`), and the start
// of the one it skipped for being too long to keep, if any.
struct Head {
    whole: bool,
    skipped: Option<String>,
}

/// Feeds lines from the start of the file to `visit`, one chunk at a time,
/// until it returns true. The rest of the chunk is still offered, since it is
/// already in memory. Stops after HEAD_CAP bytes, but a first prompt with
/// pasted images can be one line longer than that: such a line is read past
/// once, unseen, up to SKIP_CAP, so the small records after it, which say
/// where the session ran, still are.
fn read_head(file: &mut File, mut visit: impl FnMut(&str) -> bool) -> Head {
    let mut buf = Vec::with_capacity(CHUNK);
    let mut line_start = 0;
    let mut searched = 0;
    let mut done = false;
    let mut skipped = None;
    loop {
        if done {
            return Head {
                whole: false,
                skipped,
            };
        }
        if buf.len() >= HEAD_CAP {
            // A line that long holds images, never a title.
            let long = buf.len() - line_start > HEAD_CAP / 2;
            let after = (long && skipped.is_none())
                .then(|| after_line(file))
                .flatten();
            if long && skipped.is_none() {
                let start = &buf[line_start..(line_start + CHUNK).min(buf.len())];
                skipped = Some(String::from_utf8_lossy(start).into_owned());
            }
            let Some(after) = after else {
                return Head {
                    whole: false,
                    skipped,
                };
            };
            buf = after;
            (line_start, searched) = (0, 0);
        }
        let len = buf.len();
        buf.resize(len + CHUNK, 0);
        let n = file.read(&mut buf[len..]).unwrap_or(0);
        buf.truncate(len + n);

        let mut from = searched;
        while let Some(i) = buf[from..].iter().position(|&b| b == b'\n') {
            let end = from + i;
            done |= std::str::from_utf8(&buf[line_start..end]).is_ok_and(&mut visit);
            line_start = end + 1;
            from = line_start;
        }
        searched = buf.len();

        if n == 0 {
            if let Ok(last) = std::str::from_utf8(&buf[line_start..]) {
                visit(last);
            }
            return Head {
                whole: true,
                skipped,
            };
        }
    }
}

// Reads on to the end of the line the file is in, and returns what came
// after it in the last chunk read. None past SKIP_CAP: every scan reads
// this again, so a line longer than that costs no more than the tail.
fn after_line(file: &mut File) -> Option<Vec<u8>> {
    let mut chunk = vec![0; CHUNK];
    let mut read = 0;
    while read < SKIP_CAP {
        let n = file.read(&mut chunk).unwrap_or(0);
        if n == 0 {
            return Some(Vec::new());
        }
        if let Some(i) = chunk[..n].iter().position(|&b| b == b'\n') {
            return Some(chunk[i + 1..n].to_vec());
        }
        read += n;
    }
    None
}

fn tail_lines(file: &mut File) -> String {
    let mut buf = Vec::with_capacity(CHUNK);
    let Ok(len) = file.seek(SeekFrom::End(0)) else {
        return String::new();
    };
    let start = len.saturating_sub(CHUNK as u64);
    if file.seek(SeekFrom::Start(start)).is_err()
        || file.take(CHUNK as u64).read_to_end(&mut buf).is_err()
    {
        return String::new();
    }
    let skip = if start == 0 {
        0
    } else {
        buf.iter()
            .position(|&b| b == b'\n')
            .map_or(buf.len(), |i| i + 1)
    };
    String::from_utf8_lossy(&buf[skip..]).into_owned()
}

// Cut last, so what isn't drawn doesn't use up TITLE_CHARS.
fn clean(text: &str) -> Option<String> {
    let text = crate::text::shown_title(&unpasted(text));
    let mut title = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if let Some((i, _)) = title.char_indices().nth(TITLE_CHARS) {
        title.truncate(i);
        title.truncate(title.trim_end().len());
    }
    (!title.is_empty()).then_some(title)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    const CWD: &str = r#"{"type":"mode","cwd":"/work/app","sessionId":"x"}"#;

    // Most tests keep one fake home with the default ~/.claude and ~/.codex.
    fn scan(home: &Path) -> Vec<Session> {
        super::scan(&[Roots::home(home)])
    }

    fn title(home: &Path, provider: Provider, id: &str) -> Option<String> {
        super::title(&Roots::home(home), provider, id)
    }

    #[test]
    fn a_second_account_is_scanned_once_and_remembered() {
        let home = tempfile::tempdir().unwrap();
        claude_session(home.path(), "aaaa-01", &[user("default account")], 20);
        let work = home.path().join(".claude-work");
        write(
            &work.join("projects/-work-app/bbbb-02.jsonl"),
            &[user("work account")],
            10,
        );
        let default = Roots::home(home.path());
        let other = Roots {
            claude: work.clone(),
            ..default.clone()
        };
        let found = super::scan(&[default.clone(), other.clone(), other.clone()]);
        let homes: Vec<(&str, &Path)> = found
            .iter()
            .map(|s| (s.id.as_str(), s.config.as_path()))
            .collect();
        assert_eq!(
            homes,
            [
                ("bbbb-02", work.as_path()),
                ("aaaa-01", home.path().join(".claude").as_path())
            ]
        );
        assert_eq!(
            super::title(&other, Provider::Claude, "bbbb-02").as_deref(),
            Some("work account")
        );
        assert_eq!(super::title(&default, Provider::Claude, "bbbb-02"), None);
    }

    fn user(text: &str) -> String {
        serde_json::json!({
            "type": "user",
            "cwd": "/work/app",
            "message": {"role": "user", "content": text},
        })
        .to_string()
    }

    fn custom(title: &str) -> String {
        serde_json::json!({"type": "custom-title", "customTitle": title}).to_string()
    }

    fn ai(title: &str) -> String {
        serde_json::json!({"type": "ai-title", "aiTitle": title}).to_string()
    }

    fn write(path: &Path, lines: &[String], age: u64) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, lines.join("\n") + "\n").unwrap();
        let mtime = SystemTime::now() - Duration::from_secs(age);
        File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(mtime)
            .unwrap();
    }

    fn claude_session(home: &Path, id: &str, lines: &[String], age: u64) {
        let path = home.join(format!(".claude/projects/-work-app/{id}.jsonl"));
        write(&path, lines, age);
    }

    fn title_of(lines: &[String]) -> Option<String> {
        let home = tempfile::tempdir().unwrap();
        claude_session(home.path(), "s", lines, 0);
        scan(home.path()).pop().map(|s| s.title)
    }

    #[test]
    fn title_priority() {
        let all = [user("fix the bug"), ai("Bug fix"), custom("mine")];
        assert_eq!(title_of(&all).as_deref(), Some("mine"));
        assert_eq!(title_of(&all[..2]).as_deref(), Some("Bug fix"));
        assert_eq!(title_of(&all[..1]).as_deref(), Some("fix the bug"));

        let image = serde_json::json!({
            "type": "user",
            "cwd": "/work/app",
            "message": {"content": [{"type": "image", "source": {}}]},
        });
        assert_eq!(title_of(&[image.to_string()]).as_deref(), Some("untitled"));
    }

    #[test]
    fn last_custom_title_wins() {
        let lines = [
            user("hello"),
            custom("first"),
            ai("generated"),
            custom("second"),
            ai("regenerated"),
        ];
        assert_eq!(title_of(&lines).as_deref(), Some("second"));
    }

    #[test]
    fn title_from_head_when_tail_has_none() {
        let mut lines = vec![user("hello"), custom("early name")];
        let filler = ai("x").replace("ai-title", "filler") + &" ".repeat(1000);
        lines.extend(std::iter::repeat_n(filler, 200));
        assert_eq!(title_of(&lines).as_deref(), Some("early name"));
    }

    #[test]
    fn tail_title_beats_head_title() {
        let mut lines = vec![user("hello"), custom("old")];
        let filler = user("more") + &" ".repeat(1000);
        lines.extend(std::iter::repeat_n(filler, 200));
        lines.push(custom("new"));
        assert_eq!(title_of(&lines).as_deref(), Some("new"));
    }

    #[test]
    fn injected_prompts_skipped() {
        let meta = serde_json::json!({
            "type": "user",
            "isMeta": true,
            "cwd": "/work/app",
            "message": {"content": "Caveat: generated by local commands"},
        });
        let reminder = serde_json::json!({
            "type": "user",
            "cwd": "/work/app",
            "message": {"content": [
                {"type": "text", "text": "<system-reminder>\nctx\n</system-reminder>"},
                {"type": "text", "text": "the real one"},
            ]},
        });
        let lines = [
            CWD.to_string(),
            meta.to_string(),
            user("<command-name>/model</command-name>\n<command-args></command-args>"),
            user("<local-command-stdout>Set model</local-command-stdout>"),
            user("[Request interrupted by user]"),
            reminder.to_string(),
        ];
        assert_eq!(title_of(&lines).as_deref(), Some("the real one"));
    }

    #[test]
    fn skill_command_counts_as_prompt() {
        let skill = "<command-message>lm:start</command-message>\n\
            <command-name>/lm:start</command-name>\n\
            <command-args>plan the launch</command-args>";
        assert_eq!(
            title_of(&[user(skill)]).as_deref(),
            Some("/lm:start plan the launch")
        );
    }

    #[test]
    fn empty_sessions_dropped() {
        let home = tempfile::tempdir().unwrap();
        let quit = [
            CWD.to_string(),
            user("<command-name>/model</command-name>"),
            user("<local-command-stdout>Bye!</local-command-stdout>"),
        ];
        claude_session(home.path(), "quit", &quit, 0);
        claude_session(home.path(), "nocwd", &[ai("title only")], 0);
        claude_session(home.path(), "blank", &[], 0);
        assert!(scan(home.path()).is_empty());
    }

    #[test]
    fn huge_first_line() {
        let big = serde_json::json!({"type": "summary", "blob": "x".repeat(200 * 1024)});
        let lines = [big.to_string(), user("after the blob")];
        assert_eq!(title_of(&lines).as_deref(), Some("after the blob"));
    }

    #[test]
    fn first_prompt_beyond_head_cap() {
        let pasted = serde_json::json!({
            "type": "user",
            "cwd": "/work/app",
            "message": {"content": [
                {"type": "text", "text": "look at these"},
                {"type": "image", "source": {"data": "A".repeat(HEAD_CAP + 1)}},
            ]},
        });
        let lines = [
            r#"{"type":"mode","mode":"normal"}"#.to_string(),
            pasted.to_string(),
            ai("Screenshot review"),
            user("next"),
        ];
        let home = tempfile::tempdir().unwrap();
        claude_session(home.path(), "s", &lines, 0);
        let s = &scan(home.path())[0];
        assert_eq!(s.title, "Screenshot review");
        assert_eq!(s.cwd, PathBuf::from("/work/app"));
    }

    #[test]
    fn a_first_prompt_too_long_to_read_still_lists_the_session_where_it_began() {
        // In the order claude writes the fields: what the record is, then
        // the message.
        let image = "A".repeat(HEAD_CAP + 1);
        let pasted = format!(
            r#"{{"isSidechain":false,"cwd":"/work/app","type":"user","message":{{"content":[{{"type":"image","source":{{"data":"{image}"}}}}]}}}}"#
        );
        let mut lines = vec![
            pasted.clone(),
            r#"{"type":"assistant","cwd":"/work/app"}"#.to_string(),
        ];
        // The agent went into a subfolder later, for longer than the tail.
        let later = format!(
            r#"{{"type":"system","cwd":"/work/app/desktop","pad":"{}"}}"#,
            "x".repeat(100)
        );
        lines.extend(std::iter::repeat_n(later, 1000));
        let home = tempfile::tempdir().unwrap();
        claude_session(home.path(), "s", &lines, 0);
        let found = scan(home.path());
        assert_eq!(found.len(), 1, "listed although it has no title record");
        assert_eq!(found[0].cwd, PathBuf::from("/work/app"));
        assert_eq!(found[0].title, UNTITLED);

        // A long record that isn't your prompt proves no session, whether
        // it says so before the message or, as a long summary of text with
        // its flag past the cut, not at all.
        let summary = format!(
            r#"{{"cwd":"/work/app","type":"user","message":{{"content":"{}"}},"isCompactSummary":true}}"#,
            "words ".repeat(HEAD_CAP / 5)
        );
        let meta = pasted.replace(r#""isSidechain":false"#, r#""isMeta":true"#);
        let other = pasted.replace(r#""type":"user""#, r#""type":"attachment""#);
        for first in [other, meta, summary] {
            let home = tempfile::tempdir().unwrap();
            claude_session(home.path(), "s", &[first, lines[1].clone()], 0);
            assert!(scan(home.path()).is_empty());
        }
    }

    #[test]
    fn a_line_longer_than_the_skip_cap_is_left_to_the_tail() {
        let image = "A".repeat(HEAD_CAP + SKIP_CAP);
        let pasted = format!(
            r#"{{"cwd":"/work/app","type":"user","message":{{"content":[{{"type":"image","source":{{"data":"{image}"}}}}]}}}}"#
        );
        let lines = [pasted, r#"{"type":"assistant","cwd":"/work/later"}"#.into()];
        let home = tempfile::tempdir().unwrap();
        claude_session(home.path(), "s", &lines, 0);
        let found = scan(home.path());
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].cwd, PathBuf::from("/work/later"));
    }

    #[test]
    fn subagent_transcripts_ignored() {
        let home = tempfile::tempdir().unwrap();
        let path = home
            .path()
            .join(".claude/projects/-work-app/s/subagents/agent-1.jsonl");
        write(&path, &[user("sub task")], 0);
        claude_session(home.path(), "main", &[user("main task")], 0);
        let sessions = scan(home.path());
        assert_eq!(sessions.len(), 1);
        assert_eq!(sessions[0].id, "main");
    }

    #[test]
    fn near_finds_sessions_in_inside_and_above_a_folder() {
        let home = tempfile::tempdir().unwrap();
        let in_dir = |cwd: &str, text: &str| {
            serde_json::json!({"type": "user", "cwd": cwd, "message": {"content": text}})
                .to_string()
        };
        let put = |cwd: &str, id: &str| {
            let dir = home
                .path()
                .join(".claude/projects")
                .join(project_name(Path::new(cwd)));
            write(&dir.join(format!("{id}.jsonl")), &[in_dir(cwd, id)], 0);
        };
        put("/work/api", "same");
        put("/work/api/src", "inside");
        put("/work", "above");
        put("/work/api-v2", "beside");
        put("/elsewhere", "other");
        let agent = home
            .path()
            .join(".claude/projects/-work-api/same/subagents/workflows/w/agent-1.jsonl");
        write(&agent, &[in_dir("/work/api", "sub")], 0);
        let found = super::near(&[Roots::home(home.path())], &[PathBuf::from("/work/api")]);
        let mut ids: Vec<&str> = found.iter().map(|s| s.id.as_str()).collect();
        ids.sort();
        assert_eq!(ids, ["above", "inside", "same"]);
        let same = found.iter().find(|s| s.id == "same").unwrap();
        assert_eq!(subagent_transcripts(same), [agent]);
        assert_eq!(
            project_name(Path::new("/home/me/my.app")),
            "-home-me-my-app"
        );
    }

    #[test]
    fn long_project_folders_are_named_as_claude_names_them() {
        // Worked out with Claude Code's own function.
        let long = format!("/home/me/{}app", "a-very-long-folder-name/".repeat(9));
        let want = format!(
            "-home-me-{}a-very-long-folder-name-ecvilk",
            "a-very-long-folder-name-".repeat(7)
        );
        assert_eq!(project_name(Path::new(&long)), want);
        assert_eq!(project_name(Path::new("/tmp/é😀x")), "-tmp----x");
        assert_eq!(base36(string_hash("/home/me/a").unsigned_abs()), "nlviq3");
        assert_eq!(base36(0), "0");

        // Sessions in a folder whose name is that long, and in one inside it.
        let home = tempfile::tempdir().unwrap();
        let project = home
            .path()
            .join("Coding")
            .join("x".repeat(120))
            .join("y".repeat(100));
        let inside = project.join("src");
        for (cwd, id) in [(&project, "long"), (&inside, "long-inside")] {
            let line = serde_json::json!({"type": "user", "cwd": cwd, "message": {"content": id}});
            let dir = home.path().join(".claude/projects").join(project_name(cwd));
            assert!(dir.file_name().unwrap().len() > PROJECT_NAME);
            write(&dir.join(format!("{id}.jsonl")), &[line.to_string()], 0);
        }
        let found = super::near(&[Roots::home(home.path())], std::slice::from_ref(&project));
        let mut ids: Vec<&str> = found.iter().map(|s| s.id.as_str()).collect();
        ids.sort();
        assert_eq!(ids, ["long", "long-inside"]);
    }

    #[test]
    fn claude_fields() {
        let home = tempfile::tempdir().unwrap();
        claude_session(home.path(), "abc-123", &[CWD.to_string(), user("hi")], 0);
        let s = &scan(home.path())[0];
        assert_eq!(s.provider, Provider::Claude);
        assert_eq!(s.id, "abc-123");
        assert_eq!(s.cwd, PathBuf::from("/work/app"));
        assert!(!s.headless);
    }

    #[test]
    fn sessions_a_program_ran_are_told_apart() {
        let home = tempfile::tempdir().unwrap();
        let started = |entrypoint: &str| {
            serde_json::json!({
                "type": "user",
                "cwd": "/work/app",
                "entrypoint": entrypoint,
                "message": {"role": "user", "content": "hi"},
            })
            .to_string()
        };
        claude_session(home.path(), "typed", &[started("cli")], 0);
        claude_session(home.path(), "printed", &[started("sdk-cli")], 10);
        let day = home.path().join(".codex/sessions/2026/01/01");
        let meta = |id: &str, originator: &str| {
            serde_json::json!({
                "type": "session_meta",
                "payload": {"id": id, "cwd": "/work/cli", "originator": originator},
            })
            .to_string()
        };
        let exec = [meta("exec", "codex_exec"), codex_user("c")];
        write(&day.join("rollout-exec.jsonl"), &exec, 20);
        let tui = [meta("tui", "codex-tui"), codex_user("c")];
        write(&day.join("rollout-tui.jsonl"), &tui, 30);
        let headless: Vec<_> = scan(home.path())
            .into_iter()
            .map(|s| (s.id, s.headless))
            .collect();
        assert_eq!(
            headless,
            [
                ("typed".to_string(), false),
                ("printed".to_string(), true),
                ("exec".to_string(), true),
                ("tui".to_string(), false),
            ]
        );
    }

    fn codex_meta(id: &str) -> String {
        serde_json::json!({
            "type": "session_meta",
            "payload": {
                "id": id,
                "cwd": "/work/cli",
                "base_instructions": {"text": "You are Codex."},
            },
        })
        .to_string()
    }

    fn codex_user(text: &str) -> String {
        serde_json::json!({
            "type": "event_msg",
            "payload": {"type": "user_message", "message": text, "images": []},
        })
        .to_string()
    }

    #[test]
    fn codex_sessions() {
        let home = tempfile::tempdir().unwrap();
        let day = home.path().join(".codex/sessions/2026/08/22");
        let env = serde_json::json!({
            "type": "response_item",
            "payload": {
                "type": "message",
                "role": "user",
                "content": [{"type": "input_text", "text": "<environment_context>"}],
            },
        });
        let lines = [
            codex_meta("019d-aaaa"),
            env.to_string(),
            codex_user("  "),
            codex_user("clean the\n  metadata"),
            codex_user("second"),
        ];
        write(
            &day.join("rollout-2026-08-22T08-04-05-019d-aaaa.jsonl"),
            &lines,
            0,
        );
        write(
            &day.join("rollout-empty.jsonl"),
            &[codex_meta("019d-bbbb")],
            0,
        );
        write(&day.join("notes.jsonl"), &lines, 0);

        let sessions = scan(home.path());
        assert_eq!(sessions.len(), 1);
        let s = &sessions[0];
        assert_eq!(s.provider, Provider::Codex);
        assert_eq!(s.id, "019d-aaaa");
        assert_eq!(s.cwd, PathBuf::from("/work/cli"));
        assert_eq!(s.title, "clean the metadata");
    }

    #[test]
    fn newest_first() {
        let home = tempfile::tempdir().unwrap();
        claude_session(home.path(), "old", &[user("a")], 300);
        claude_session(home.path(), "new", &[user("b")], 10);
        let codex = home
            .path()
            .join(".codex/sessions/2026/01/01/rollout-x.jsonl");
        write(&codex, &[codex_meta("mid"), codex_user("c")], 100);
        let ids: Vec<_> = scan(home.path()).into_iter().map(|s| s.id).collect();
        assert_eq!(ids, ["new", "mid", "old"]);
    }

    #[test]
    fn scan_since_leaves_older_sessions_out() {
        let home = tempfile::tempdir().unwrap();
        claude_session(home.path(), "old", &[user("a")], 3 * 86_400);
        claude_session(home.path(), "new", &[user("b")], 60);
        let since = SystemTime::now() - Duration::from_secs(86_400);
        let found = super::scan_since(&[Roots::home(home.path())], since);
        let ids: Vec<_> = found.into_iter().map(|s| s.id).collect();
        assert_eq!(ids, ["new"]);
        assert_eq!(scan(home.path()).len(), 2);
    }

    #[test]
    fn sessions_left_out_by_id_are_never_read() {
        let home = tempfile::tempdir().unwrap();
        claude_session(home.path(), "mine", &[user("a")], 60);
        claude_session(home.path(), "theirs", &[user("b")], 60);
        let day = home.path().join(".codex/sessions/2026/08/22");
        for id in ["019d-aaaa", "019d-bbbb"] {
            write(
                &day.join(format!("rollout-2026-08-22T08-04-05-{id}.jsonl")),
                &[codex_meta(id), codex_user("make it fast")],
                60,
            );
        }
        let since = SystemTime::now() - Duration::from_secs(86_400);
        let skip = ["mine".to_string(), "019d-aaaa".to_string()];
        let found = super::scan_since_without(&[Roots::home(home.path())], since, &skip);
        let mut ids: Vec<_> = found.into_iter().map(|s| s.id).collect();
        ids.sort();
        assert_eq!(ids, ["019d-bbbb", "theirs"]);
    }

    // A UUIDv7 id made at noon UTC on the day given, as codex makes them.
    fn v7_on(year: i64, month: i64, day: i64) -> String {
        let millis = (crate::text::days_from_civil(year, month, day) * 86_400 + 43_200) * 1000;
        format!(
            "{:08x}-{:04x}-7abc-8def-0123456789ab",
            millis >> 16,
            millis & 0xffff
        )
    }

    fn file_rollout(codex: &Path, day: &str, id: &str) -> PathBuf {
        let dir = codex.join("sessions").join(day);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join(format!("rollout-2026-01-02T12-00-00-{id}.jsonl"));
        fs::write(&path, codex_meta(id) + "\n").unwrap();
        path
    }

    // The day folders the id's time names are looked in alone, and before
    // the whole walk: the UTC day and one either side, as codex files a
    // rollout by the local day.
    #[test]
    fn a_rollout_is_found_in_the_day_folder_its_id_names() {
        let home = tempfile::tempdir().unwrap();
        let codex = home.path().join(".codex");
        let id = v7_on(2026, 1, 2);
        assert_eq!(id_day(&id), Some(crate::text::days_from_civil(2026, 1, 2)));
        let path = file_rollout(&codex, "2026/01/02", &id);
        assert_eq!(rollout_on_its_day(&codex, &id), Some(path.clone()));
        assert_eq!(rollout_in(&codex, &id), Some(path));
        // Filed on the local day before or after, west or east of UTC.
        for (day, id) in [
            ("2026/02/28", v7_on(2026, 3, 1)),
            ("2026/06/11", v7_on(2026, 6, 10)),
        ] {
            let path = file_rollout(&codex, day, &id);
            assert_eq!(rollout_on_its_day(&codex, &id), Some(path));
        }
        // Somewhere its time doesn't name (a clock that was wrong, a copied
        // folder): only the whole walk finds it.
        let id = v7_on(2025, 6, 1);
        let path = file_rollout(&codex, "2024/01/01", &id);
        assert_eq!(rollout_on_its_day(&codex, &id), None);
        assert_eq!(rollout_anywhere(&codex, &id), Some(path.clone()));
        assert_eq!(rollout_in(&codex, &id), Some(path));
        // An older codex's random id names no day at all.
        let old = "0aaaaaaa-0000-4000-8000-00000000000a";
        let path = file_rollout(&codex, "2026/01/02", old);
        assert_eq!(id_day(old), None);
        assert_eq!(rollout_on_its_day(&codex, old), None);
        assert_eq!(rollout_in(&codex, old), Some(path));
        assert_eq!(rollout_on_its_day(&codex, &v7_on(2026, 5, 5)), None);
    }

    // codex moves a rollout it archives from sessions/YYYY/MM/DD to
    // archived_sessions/, keeping its name, and the session goes on being
    // listed, found by id and near its folder, marked archived. One seen in
    // both folders while codex moves it is listed once, unarchived.
    #[test]
    fn archived_codex_sessions_are_listed_and_found_marked_archived() {
        let home = tempfile::tempdir().unwrap();
        let codex = home.path().join(".codex");
        let day = codex.join("sessions/2026/08/22");
        let archived = codex.join("archived_sessions");
        let name = |id: &str| format!("rollout-2026-08-22T08-04-05-{id}.jsonl");
        write(
            &day.join(name("019d-aaaa")),
            &[codex_meta("019d-aaaa"), codex_user("kept")],
            60,
        );
        write(
            &archived.join(name("019d-bbbb")),
            &[codex_meta("019d-bbbb"), codex_user("put away")],
            120,
        );
        for dir in [&day, &archived] {
            write(
                &dir.join(name("019d-cccc")),
                &[codex_meta("019d-cccc"), codex_user("moving")],
                30,
            );
        }
        let found: Vec<_> = scan(home.path())
            .into_iter()
            .map(|s| (s.id.clone(), s.title.clone(), s.archived()))
            .collect();
        assert_eq!(
            found,
            [
                ("019d-cccc".into(), "moving".into(), false),
                ("019d-aaaa".into(), "kept".into(), false),
                ("019d-bbbb".into(), "put away".into(), true),
            ]
        );
        let roots = Roots::home(home.path());
        let one = super::find(&roots, Provider::Codex, "019d-bbbb").unwrap();
        assert!(one.archived());
        assert_eq!(one.path, archived.join(name("019d-bbbb")));
        assert_eq!(
            rollout(&roots, "019d-bbbb"),
            Some(archived.join(name("019d-bbbb")))
        );
        assert_eq!(
            title(home.path(), Provider::Codex, "019d-bbbb").as_deref(),
            Some("put away")
        );
        let near: Vec<_> = super::near(std::slice::from_ref(&roots), &[PathBuf::from("/work/cli")])
            .into_iter()
            .map(|s| s.id)
            .collect();
        assert_eq!(near, ["019d-cccc", "019d-aaaa", "019d-bbbb"]);
        let since = SystemTime::now() - Duration::from_secs(90);
        let recent: Vec<_> = super::scan_since(&[roots], since)
            .into_iter()
            .map(|s| s.id)
            .collect();
        assert_eq!(recent, ["019d-cccc", "019d-aaaa"]);
    }

    #[test]
    fn bad_lines_skipped() {
        let lines = ["{not json".to_string(), "\u{0}".to_string(), user("ok")];
        assert_eq!(title_of(&lines).as_deref(), Some("ok"));
        assert!(scan(Path::new("/nonexistent/kennel-home")).is_empty());
    }

    #[test]
    fn title_by_id() {
        let home = tempfile::tempdir().unwrap();
        let id = "da7e08a2-7f5e";
        claude_session(home.path(), id, &[user("first"), ai("Psdlift")], 0);
        let day = home.path().join(".codex/sessions/2026/08/22");
        write(
            &day.join("rollout-2026-08-22T08-04-05-019d-aaaa.jsonl"),
            &[codex_meta("019d-aaaa"), codex_user("make it fast")],
            0,
        );

        let title = |p, id| title(home.path(), p, id);
        assert_eq!(title(Provider::Claude, id).as_deref(), Some("Psdlift"));
        assert_eq!(
            title(Provider::Codex, "019d-aaaa").as_deref(),
            Some("make it fast")
        );
        assert_eq!(title(Provider::Claude, "0000-missing"), None);
        assert_eq!(title(Provider::Claude, "../-work-app/x"), None);
        assert_eq!(title(Provider::Shell, id), None);
    }

    #[test]
    fn clean_titles() {
        assert_eq!(clean(" a\n\tb   c ").as_deref(), Some("a b c"));
        assert_eq!(clean(" \n "), None);
        let long = "é".repeat(130);
        assert_eq!(clean(&long).unwrap().chars().count(), TITLE_CHARS);
        let spaced = format!("{} b", "a".repeat(TITLE_CHARS - 1));
        assert_eq!(clean(&spaced).unwrap(), "a".repeat(TITLE_CHARS - 1));
    }

    // A title drawn in the sidebar and the lists: no escape sequences,
    // controls or characters that turn text round or hide it.
    #[test]
    fn titles_lose_what_would_not_draw() {
        assert_eq!(
            clean("\x1b[31mred\x1b[0m text").as_deref(),
            Some("red text")
        );
        assert_eq!(clean("\x1b]0;title\x07fix it").as_deref(), Some("fix it"));
        assert_eq!(clean("\x1b]8;;http://x\x1b\\link").as_deref(), Some("link"));
        assert_eq!(clean("\u{9b}1mbold").as_deref(), Some("bold"));
        assert_eq!(clean("a\u{202E}b").as_deref(), Some("ab"));
        assert_eq!(clean("x\u{200B}y").as_deref(), Some("xy"));
        assert_eq!(clean("hi\u{E0041}\u{E0042}").as_deref(), Some("hi"));
        assert_eq!(clean("a\x07b").as_deref(), Some("a b"));
        // Joiners and selectors that make an emoji stay.
        let family = "👩\u{200D}👩\u{200D}👧";
        assert_eq!(clean(family).as_deref(), Some(family));
        assert_eq!(clean("❤\u{FE0F} it").as_deref(), Some("❤\u{FE0F} it"));
        // Nothing left to show: no title, so the tab says it is untitled.
        assert_eq!(clean("\x1b[0m\u{200B}\x07"), None);
        // What isn't drawn doesn't use up the length.
        let hidden = format!("{}{}", "\u{200B}".repeat(50), "a".repeat(TITLE_CHARS));
        assert_eq!(clean(&hidden).unwrap(), "a".repeat(TITLE_CHARS));
    }

    // How long the launch check's codex lookup (find, which walks
    // sessions/YYYY/MM/DD) takes on a big ~/.codex: KENNEL_CODEX_FIND_BENCH
    // rollouts, 20 a day, in a throwaway home. The id that is nowhere is
    // the worst case, a whole walk; the check does one per account kennel
    // knows. Run with --release --ignored --nocapture.
    #[test]
    #[ignore]
    fn codex_find_bench() {
        let Some(n) = std::env::var("KENNEL_CODEX_FIND_BENCH")
            .ok()
            .and_then(|n| n.parse::<usize>().ok())
        else {
            return;
        };
        let home = tempfile::tempdir().unwrap();
        let roots = Roots::home(home.path());
        let sessions = roots.codex.join("sessions");
        let id = |i: usize| format!("0199a000-0000-7000-8000-{i:012x}");
        for i in 0..n {
            let day = i / 20;
            let dir = sessions
                .join(format!("{}", 2024 + day / 336))
                .join(format!("{:02}", 1 + day / 28 % 12))
                .join(format!("{:02}", 1 + day % 28));
            fs::create_dir_all(&dir).unwrap();
            let meta = format!(
                r#"{{"type":"session_meta","payload":{{"id":"{}","cwd":"/p"}}}}"#,
                id(i)
            );
            let name = format!("rollout-2024-01-01T00-00-00-{}.jsonl", id(i));
            fs::write(dir.join(name), meta + "\n").unwrap();
        }
        let time = |what: &str, id: &str| {
            let runs = 20;
            let start = std::time::Instant::now();
            let mut found = false;
            for _ in 0..runs {
                found = find(&roots, Provider::Codex, id).is_some()
                    || find_rollout(&sessions, &format!("-{id}.jsonl")).is_some();
            }
            let each = start.elapsed() / runs;
            println!("{n} rollouts, {what}: {each:?} a lookup (found: {found})");
        };
        time("the newest", &id(n - 1));
        time(
            "one that is nowhere",
            "0199a000-0000-7000-8000-ffffffffffff",
        );
    }
}
