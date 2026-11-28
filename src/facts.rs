use std::cmp::Reverse;
use std::collections::{HashMap, VecDeque};
use std::fmt;
use std::fs::File;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use memchr::memmem::Finder;
use serde::Deserialize;
use serde::de::{self, Deserializer, SeqAccess, Visitor};
use serde_json::Value;

use crate::provider::Provider;
use crate::search::Texts;
use crate::sessions::typed;
use crate::text::{parse_iso_ms, unpasted};

// What one session did, for the session library: how long it went on, what
// you asked first, its last few messages, the files it changed and the
// commands it ran. Read from the transcript when the library asks for it;
// the caller keeps it in memory, and nothing is ever written.

// Past this, only a transcript's head (for the first prompt) and its last
// this much are read: nearly all of a huge one is tool output, and the end
// is what you remember.
const FILE_CAP: u64 = 256 * 1024 * 1024;
const HEAD_CAP: u64 = 2 * 1024 * 1024;
// Messages kept from the end, and how much of each: the last two
// exchanges.
pub const LAST: usize = 4;
const CHARS: usize = 600;
const FIRST_CHARS: usize = 1200;
const COMMAND_CHARS: usize = 240;
// Different files and commands counted at most, for a session that ran
// thousands of them, and how many of those are handed over; the rest are
// only counted.
const KEEP: usize = 500;
const LISTED: usize = 32;
// The tools Codex runs commands with. Others, such as MCP tools, may also
// take a `command` that is not one. Its patches are read from them too
// (edits.rs).
pub(crate) const SHELLS: [&str; 5] = [
    "shell",
    "shell_command",
    "exec_command",
    "container.exec",
    "local_shell",
];
// A longer quiet stretch between two records is a break, not work.
const BREAK: i64 = 15 * 60;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Facts {
    // The first thing you typed.
    pub first: Option<String>,
    // How many prompts you typed.
    pub turns: usize,
    // The last few messages, yours and the agent's, oldest first, with the
    // last thing the agent said in each turn. Text only: tool calls, their
    // output and thinking are left out.
    pub last: Vec<Said>,
    // The files its edits touched, the most edited first, and how many
    // different ones there were.
    pub files: Vec<Count>,
    pub files_total: usize,
    // The commands it ran, the latest first, and how many different ones.
    pub commands: Vec<Count>,
    pub commands_total: usize,
    // The first and last record's time, as unix seconds.
    pub started: Option<i64>,
    pub ended: Option<i64>,
    // Seconds between records, leaving out breaks: about how long it was
    // worked on.
    pub active: u64,
    // The transcript was too big to read whole: what is counted comes from
    // its end.
    pub partial: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Said {
    pub user: bool,
    pub text: String,
}

// Every command one transcript ran, for `kennel-desktop log`, which must
// never leave one out: the whole file is read however big it is, and each
// command is kept whole, each time it ran.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Commands {
    // The first record's time, in unix milliseconds.
    pub started: Option<i64>,
    // Oldest first.
    pub ran: Vec<Ran>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Ran {
    // The time of the record it was in, or of the last record before it
    // that had one, in unix milliseconds; None before any record had one.
    pub at: Option<i64>,
    // As the agent wrote it, every line of it.
    pub what: String,
    // Run by an agent the session started, in the session's own transcript
    // (older Claude Code logged them there).
    pub agent: bool,
    // Typed into a command that was still running (Codex's write_stdin),
    // rather than started.
    pub typed: bool,
    // The tool call it came from, which a resumed copy of the session
    // keeps, so the copy's command can be told from the same command run
    // again elsewhere.
    pub call: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Count {
    pub what: String,
    pub times: usize,
}

// None when `stop` was set first, so a half read session never passes for
// a whole one.
pub fn read(provider: Provider, path: &Path, stop: &AtomicBool) -> Option<Facts> {
    read_capped(provider, path, stop, FILE_CAP)
}

// Every command in the transcript at `path` (see Commands). None when
// `stop` was set first or the file could not be read to its end.
pub fn commands(provider: Provider, path: &Path, stop: &AtomicBool) -> Option<Commands> {
    let file = File::open(path).ok()?;
    let mut reader = Reader::new(provider);
    reader.every = Some(Vec::new());
    if !reader.feed(BufReader::with_capacity(256 * 1024, file), stop, false) {
        return None;
    }
    Some(Commands {
        started: reader.first,
        ran: reader.every.take().unwrap_or_default(),
    })
}

// What one turn did, for its receipt (undo's turn copies): what you asked
// last before it ended, and the commands it ran, in order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Turn {
    pub prompt: Option<String>,
    pub commands: Vec<String>,
}

// A turn's records are near the end of its transcript: only this much of
// it is read.
const TURN_TAIL: u64 = 8 * 1024 * 1024;

// The turn from `from` to `to` (unix milliseconds) in the transcript at
// `path`. None when `stop` was set first or the file can't be read.
pub fn turn(
    provider: Provider,
    path: &Path,
    from: i64,
    to: i64,
    stop: &AtomicBool,
) -> Option<Turn> {
    let mut file = File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    let start = len.saturating_sub(TURN_TAIL);
    file.seek(SeekFrom::Start(start.saturating_sub(1))).ok()?;
    let mut lines = BufReader::with_capacity(256 * 1024, file);
    // One byte early, so a line that starts right at the cut is kept.
    if start > 0 {
        lines.read_until(b'\n', &mut Vec::new()).ok()?;
    }
    let mut reader = Reader::new(provider);
    reader.every = Some(Vec::new());
    reader.prompts = Some(Vec::new());
    if !reader.feed(lines, stop, false) {
        return None;
    }
    let prompt = (reader.prompts.take().unwrap_or_default().into_iter())
        .rfind(|(at, _)| at.is_some_and(|at| at <= to))
        .map(|(_, text)| text);
    let commands = (reader.every.take().unwrap_or_default().into_iter())
        .filter(|ran| !ran.typed && ran.at.is_some_and(|at| at >= from && at <= to))
        .map(|ran| ran.what)
        .collect();
    Some(Turn { prompt, commands })
}

// What the picker shows of the session its highlight is on: the first
// prompt and the last few messages, nothing counted. Only the head, up to
// that first prompt, and the last PREVIEW_TAIL are read, so a session of a
// gigabyte costs what a short one does. None when `stop` was set first.
pub fn preview(provider: Provider, path: &Path, stop: &AtomicBool) -> Option<Preview> {
    preview_capped(provider, path, stop, PREVIEW_TAIL)
}

const PREVIEW_TAIL: u64 = 2 * 1024 * 1024;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Preview {
    pub first: Option<String>,
    // As in Facts: oldest first, the agent's last words in each turn.
    pub last: Vec<Said>,
}

fn preview_capped(provider: Provider, path: &Path, stop: &AtomicBool, cap: u64) -> Option<Preview> {
    let facts = read_capped(provider, path, stop, cap)?;
    Some(Preview {
        first: facts.first,
        last: facts.last,
    })
}

// The agent's latest reply as the model wrote it, for "Copy the last
// answer": the final text of the last turn, every byte of it, Markdown and
// code fences as they are, with nothing the terminal drew around it. A turn
// that is still going (`working`, or a tool call after its last words) has
// no answer yet, so the turn before gives it. Read like a preview, from the
// head and the last PREVIEW_TAIL; only when that end holds no answer, as
// when one turn's tool output alone is bigger, is it read again up to
// FILE_CAP. None when `stop` was set first, the file can't be read, or no
// turn has answered yet.
pub fn last_answer(
    provider: Provider,
    path: &Path,
    stop: &AtomicBool,
    working: bool,
) -> Option<Answer> {
    let len = std::fs::metadata(path).ok()?.len();
    answer_capped(provider, path, stop, working, PREVIEW_TAIL).or_else(|| {
        if len > PREVIEW_TAIL {
            answer_capped(provider, path, stop, working, FILE_CAP)
        } else {
            None
        }
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct Answer {
    pub text: String,
    // The time of the record its last words were in, in unix milliseconds.
    pub at: Option<i64>,
    // From the turn before the last one, which is still going or ended
    // without an answer.
    pub earlier_turn: bool,
}

// A user block claude replies to: what you typed, or a background task's
// report, which claude starts a turn of its own to tell you about. Local
// commands, shell escapes and the interrupt marker get no reply, so the
// answer before them is still the last one.
fn answered(text: &str) -> bool {
    typed(text).is_some() || text.trim_start().starts_with("<task-notification>")
}

fn answer_capped(
    provider: Provider,
    path: &Path,
    stop: &AtomicBool,
    working: bool,
    cap: u64,
) -> Option<Answer> {
    let mut reader = Reader::new(provider);
    reader.answers = Some(Answers::default());
    feed_capped(&mut reader, path, stop, cap)?;
    reader.answers?.pick(working)
}

// The final text of each turn, kept whole, for `last_answer`.
#[derive(Default)]
struct Answers {
    // What the turn being read said since its last tool call, its blocks
    // apart by a blank line, and the time of the last one.
    text: String,
    at: Option<i64>,
    // A tool call came after that text, so it was the agent narrating ("Let
    // me look at the tests."), not its answer.
    called: bool,
    // The answer of the latest turn before this one that had one.
    before: Option<(String, Option<i64>)>,
}

impl Answers {
    fn prompt(&mut self) {
        let before = self.done().or(self.before.take());
        *self = Answers {
            before,
            ..Answers::default()
        };
    }

    fn said(&mut self, text: &str, at: Option<i64>) {
        if text.trim().is_empty() {
            return;
        }
        if self.called {
            self.text.clear();
            self.called = false;
        }
        if !self.text.is_empty() {
            self.text.push_str("\n\n");
        }
        self.text.push_str(text);
        self.at = at;
    }

    fn done(&self) -> Option<(String, Option<i64>)> {
        (!self.called && !self.text.is_empty()).then(|| (self.text.clone(), self.at))
    }

    fn pick(self, working: bool) -> Option<Answer> {
        let last = if working { None } else { self.done() };
        let earlier_turn = last.is_none();
        let (text, at) = last.or(self.before)?;
        Some(Answer {
            text,
            at,
            earlier_turn,
        })
    }
}

fn read_capped(provider: Provider, path: &Path, stop: &AtomicBool, cap: u64) -> Option<Facts> {
    let mut reader = Reader::new(provider);
    feed_capped(&mut reader, path, stop, cap)?;
    Some(reader.finish())
}

// The whole file, or past `cap` its head up to the first prompt and its
// last `cap` bytes. None when stopped or cut short.
fn feed_capped(reader: &mut Reader, path: &Path, stop: &AtomicBool, cap: u64) -> Option<()> {
    let mut file = File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    if len > cap {
        reader.facts.partial = true;
        let head = BufReader::new(file.by_ref().take(HEAD_CAP.min(cap)));
        if !reader.feed(head, stop, true) {
            return None;
        }
        // One byte early, so a line that starts right at the cut is kept.
        file.seek(SeekFrom::Start(len - cap - 1)).ok()?;
        let mut tail = BufReader::with_capacity(256 * 1024, file.take(cap + 1));
        tail.read_until(b'\n', &mut Vec::new()).ok()?;
        if !reader.feed(tail, stop, false) {
            return None;
        }
    } else if !reader.feed(BufReader::with_capacity(256 * 1024, file), stop, false) {
        return None;
    }
    Some(())
}

struct Reader {
    provider: Provider,
    facts: Facts,
    last: VecDeque<Said>,
    files: Tally,
    commands: Tally,
    // Every command, when `commands` asked for them.
    every: Option<Vec<Ran>>,
    // Every prompt with its time, when `turn` asked for them.
    prompts: Option<Vec<(Option<i64>, String)>>,
    // The latest record's time so far, which the next one's gap is
    // measured from.
    latest: Option<i64>,
    // The time of the record being read, or of the last one before it that
    // had one, and the first record's, in milliseconds.
    now: Option<i64>,
    first: Option<i64>,
    // The record being read is an agent's (Claude's isSidechain).
    sidechain: bool,
    // The id of the tool call being read.
    call: Option<String>,
    // Each turn's final text, when `last_answer` asked for it.
    answers: Option<Answers>,
    find: Finders,
}

// Most lines are tool output; these pick out the few worth parsing.
struct Finders {
    stamp: Finder<'static>,
    user: Finder<'static>,
    assistant: Finder<'static>,
    tool_result: Finder<'static>,
    text: Finder<'static>,
    image: Finder<'static>,
    user_message: Finder<'static>,
    agent_message: Finder<'static>,
    calls: [Finder<'static>; 3],
}

const STAMP: &[u8] = br#""timestamp":""#;

impl Reader {
    fn new(provider: Provider) -> Reader {
        Reader {
            provider,
            facts: Facts::default(),
            last: VecDeque::new(),
            files: Tally::default(),
            commands: Tally::default(),
            every: None,
            prompts: None,
            latest: None,
            now: None,
            first: None,
            sidechain: false,
            call: None,
            answers: None,
            find: Finders {
                stamp: Finder::new(STAMP),
                user: Finder::new(br#""type":"user""#),
                assistant: Finder::new(br#""type":"assistant""#),
                tool_result: Finder::new(br#""tool_result""#),
                text: Finder::new(br#""type":"text""#),
                image: Finder::new(br#""type":"image""#),
                user_message: Finder::new(br#""user_message""#),
                agent_message: Finder::new(br#""agent_message""#),
                calls: [
                    Finder::new(br#""function_call""#),
                    Finder::new(br#""custom_tool_call""#),
                    Finder::new(br#""local_shell_call""#),
                ],
            },
        }
    }

    // False when stopped part way, or when the file could not be read to
    // its end, so a cut short read never passes for a whole one. The head
    // of a big file is read only up to its first prompt.
    fn feed(&mut self, mut lines: impl BufRead, stop: &AtomicBool, head: bool) -> bool {
        let mut line = Vec::new();
        loop {
            if stop.load(Ordering::Relaxed) {
                return false;
            }
            line.clear();
            match lines.read_until(b'\n', &mut line) {
                Ok(0) => return true,
                Ok(_) => {}
                Err(_) => return false,
            }
            if let Some(at) = self.stamp(&line) {
                self.now = Some(at);
                self.first.get_or_insert(at);
                self.time(at.div_euclid(1000), head);
            }
            match self.provider {
                Provider::Claude => self.claude(&line, head),
                Provider::Codex => self.codex(&line, head),
                Provider::Shell => {}
            }
            if head && self.facts.first.is_some() {
                return true;
            }
        }
    }

    // The record's own time. Claude and Codex both write it compact, and a
    // timestamp inside a string (a tool's output) has its quotes escaped,
    // so it never matches.
    fn stamp(&self, line: &[u8]) -> Option<i64> {
        let at = self.find.stamp.find(line)? + STAMP.len();
        let rest = &line[at..];
        let end = memchr::memchr(b'"', rest)?;
        parse_iso_ms(std::str::from_utf8(&rest[..end]).ok()?)
    }

    fn time(&mut self, at: i64, head: bool) {
        let facts = &mut self.facts;
        facts.started = Some(facts.started.map_or(at, |s| s.min(at)));
        if head {
            return;
        }
        facts.ended = Some(facts.ended.map_or(at, |e| e.max(at)));
        if let Some(latest) = self.latest {
            let gap = at - latest;
            if gap > 0 && gap <= BREAK {
                facts.active += gap as u64;
            }
        }
        self.latest = Some(self.latest.map_or(at, |l| l.max(at)));
    }

    fn said(&mut self, user: bool, text: &str, head: bool) {
        let text = unpasted(text);
        let text = text.as_ref();
        if user && self.facts.first.is_none() {
            self.facts.first = Some(clip(text, FIRST_CHARS)).filter(|t| !t.is_empty());
        }
        if head {
            return;
        }
        let text = clip(text, CHARS);
        if text.is_empty() {
            return;
        }
        if user {
            self.facts.turns += 1;
            if let Some(prompts) = &mut self.prompts {
                prompts.push((self.now, text.clone()));
            }
        }
        // An answer comes in several records, and an agent narrates before
        // its tool calls ("Let me look at the tests."): only the last thing
        // it said in a turn is kept, so your prompts never drop out.
        if !user && let Some(previous) = self.last.back_mut().filter(|p| !p.user) {
            previous.text = text;
            return;
        }
        self.last.push_back(Said { user, text });
        if self.last.len() > LAST {
            self.last.pop_front();
        }
    }

    fn claude(&mut self, line: &[u8], head: bool) {
        if self.find.user.find(line).is_some() {
            // A tool's output comes back as a user message with nothing you
            // typed in it.
            if self.find.tool_result.find(line).is_some() && self.find.text.find(line).is_none() {
                return;
            }
            let Ok(r) = serde_json::from_slice::<ClaudeUser>(line) else {
                return;
            };
            if r.kind.as_deref() != Some("user")
                || r.is_meta
                || r.is_sidechain
                || r.is_compact_summary
            {
                return;
            }
            let Some(Texts(parts)) = r.message.and_then(|m| m.content) else {
                return;
            };
            // A new turn starts at whatever claude goes on to answer, which
            // is more than what you typed: a prompt that is only an image
            // (an image block and no text blocks), or a background task's
            // report. Without that, its reply is joined to the turn before.
            // A record with neither, of a kind not seen yet, starts none, nor
            // does a tool's output with an image in it.
            let image = parts.is_empty()
                && self.find.image.find(line).is_some()
                && self.find.tool_result.find(line).is_none();
            if !head
                && (image || parts.iter().any(|p| answered(p)))
                && let Some(answers) = &mut self.answers
            {
                answers.prompt();
            }
            let typed: Vec<String> = parts.iter().filter_map(|p| typed(p)).collect();
            self.said(true, &typed.join(" "), head);
        } else if !head && self.find.assistant.find(line).is_some() {
            let Ok(r) = serde_json::from_slice::<ClaudeAssistant>(line) else {
                return;
            };
            // An agent's records are its own, except for the commands it
            // ran, which `commands` keeps too.
            if r.kind.as_deref() != Some("assistant")
                || (r.is_sidechain && self.every.is_none())
                || r.synthetic()
            {
                return;
            }
            let Some(AssistantMessage {
                content: Some(Parts(parts)),
                ..
            }) = r.message
            else {
                return;
            };
            self.sidechain = r.is_sidechain;
            let answers = self.answers.as_mut().filter(|_| !r.is_sidechain);
            if let Some(answers) = answers {
                for part in &parts {
                    match part.kind.as_deref() {
                        Some("text") => answers.said(part.text.as_deref().unwrap_or(""), self.now),
                        Some("tool_use") => answers.called = true,
                        _ => {}
                    }
                }
            }
            let mut text = Vec::new();
            for part in parts {
                self.call = part.id.clone();
                match part.kind.as_deref() {
                    Some("text") => text.extend(part.text),
                    Some("tool_use") if self.sidechain => {
                        if part.name.as_deref() == Some("Bash")
                            && let Some(command) =
                                part.input.as_ref().and_then(|i| i["command"].as_str())
                        {
                            self.command(command);
                        }
                    }
                    Some("tool_use") => self.claude_tool(part.name.as_deref(), part.input),
                    _ => {}
                }
            }
            self.call = None;
            if self.sidechain {
                self.sidechain = false;
                return;
            }
            self.said(false, &text.join(" "), head);
        }
    }

    fn claude_tool(&mut self, name: Option<&str>, input: Option<Value>) {
        let Some(input) = input else {
            return;
        };
        let field = |key: &str| input.get(key).and_then(Value::as_str);
        match name {
            Some("Edit" | "MultiEdit" | "Write") => {
                if let Some(path) = field("file_path") {
                    self.files.add(path);
                }
            }
            Some("NotebookEdit") => {
                if let Some(path) = field("notebook_path") {
                    self.files.add(path);
                }
            }
            Some("Bash") => {
                if let Some(command) = field("command") {
                    self.command(command);
                }
            }
            _ => {}
        }
    }

    // Codex writes each message twice; its events hold just what you typed
    // and what it answered. Tool calls are response items.
    fn codex(&mut self, line: &[u8], head: bool) {
        if self.find.user_message.find(line).is_some()
            || self.find.agent_message.find(line).is_some()
        {
            let Ok(r) = serde_json::from_slice::<CodexLine>(line) else {
                return;
            };
            if r.kind != "event_msg" {
                return;
            }
            let user = match r.payload.kind.as_deref() {
                Some("user_message") => true,
                Some("agent_message") => false,
                _ => return,
            };
            // A prompt that is only an image has an empty message and the
            // image beside it. Codex answers it, so it starts a turn too.
            let image = [&r.payload.images, &r.payload.local_images]
                .iter()
                .any(|list| list.as_ref().is_some_and(|l| !l.is_empty()));
            let message = r.payload.message.unwrap_or_default();
            // What codex's agents sent each other encrypted is neither a
            // prompt you typed nor an answer to show (text::encrypted).
            if crate::text::encrypted(&message) {
                return;
            }
            if !head && let Some(answers) = &mut self.answers {
                match user {
                    true if image || !message.trim().is_empty() => answers.prompt(),
                    true => {}
                    false => answers.said(&message, self.now),
                }
            }
            self.said(user, &message, head);
        } else if !head && self.find.calls.iter().any(|f| f.find(line).is_some()) {
            let Ok(r) = serde_json::from_slice::<CodexLine>(line) else {
                return;
            };
            if r.kind == "response_item" {
                if let Some(answers) = &mut self.answers {
                    answers.called = true;
                }
                self.codex_call(r.payload);
            }
        }
    }

    fn codex_call(&mut self, mut call: CodexPayload) {
        self.call = call.call_id.take();
        let name = call.name.as_deref().unwrap_or("");
        match call.kind.as_deref() {
            Some("custom_tool_call") if name == "apply_patch" => {
                if let Some(patch) = call.input {
                    self.patch(&patch);
                }
            }
            // What it typed into a command still running, such as a shell
            // or a prompt asking "are you sure?".
            Some("function_call") if name == "write_stdin" && self.every.is_some() => {
                let chars = call
                    .arguments
                    .and_then(|a| serde_json::from_str::<CodexArgs>(&a).ok())
                    .and_then(|args| args.chars);
                if let Some(chars) = chars {
                    self.ran(&chars, true);
                }
            }
            Some("function_call") if name == "apply_patch" || SHELLS.contains(&name) => {
                let Some(args) = call
                    .arguments
                    .and_then(|a| serde_json::from_str::<CodexArgs>(&a).ok())
                else {
                    return;
                };
                if name == "apply_patch" {
                    if let Some(patch) = args.input {
                        self.patch(&patch);
                    }
                    return;
                }
                match (args.command, args.cmd) {
                    (Some(command), _) => self.codex_command(command),
                    (None, Some(cmd)) => self.script(&cmd),
                    (None, None) => {}
                }
            }
            Some("local_shell_call") => {
                if let Some(command) = call.action.and_then(|a| a.get("command").cloned()) {
                    self.codex_command(command);
                }
            }
            _ => {}
        }
    }

    // A command as Codex hands it to its shell: a list of words, or one
    // string.
    fn codex_command(&mut self, command: Value) {
        let words: Vec<String> = match command {
            Value::String(text) => vec![text],
            Value::Array(list) => list
                .into_iter()
                .filter_map(|w| w.as_str().map(String::from))
                .collect(),
            _ => return,
        };
        if !words.is_empty() {
            self.script(&command_line(&words));
        }
    }

    // What a shell ran. A patch sent through it, as `apply_patch` with the
    // patch after it or in a heredoc, changes files instead.
    fn script(&mut self, script: &str) {
        if script.trim_start().starts_with("apply_patch") || script.contains("*** Begin Patch") {
            self.patch(script);
        } else {
            self.command(script);
        }
    }

    fn command(&mut self, command: &str) {
        self.ran(command, false);
        if !self.sidechain {
            self.commands.add(&clip(command, COMMAND_CHARS));
        }
    }

    fn ran(&mut self, command: &str, typed: bool) {
        if let Some(every) = &mut self.every
            && !command.trim().is_empty()
        {
            every.push(Ran {
                at: self.now,
                what: command.trim_end().to_string(),
                agent: self.sidechain,
                typed,
                call: self.call.clone(),
            });
        }
    }

    fn patch(&mut self, patch: &str) {
        for line in patch.lines() {
            let path = ["Add File: ", "Update File: ", "Delete File: ", "Move to: "]
                .iter()
                .find_map(|head| line.strip_prefix("*** ")?.strip_prefix(head));
            if let Some(path) = path.map(str::trim).filter(|p| !p.is_empty()) {
                self.files.add(path);
            }
        }
    }

    fn finish(mut self) -> Facts {
        self.facts.last = self.last.into();
        self.facts.files_total = self.files.counts.len();
        self.facts.commands_total = self.commands.counts.len();
        self.facts.files = self.files.most_first();
        self.facts.commands = self.commands.latest_first();
        self.facts
    }
}

// `bash -lc 'cargo test'` is the command `cargo test`, and so is
// `powershell.exe -NoProfile -Command "cargo test"` or `cmd /c "cargo test"`.
pub(crate) fn command_line(words: &[String]) -> String {
    if let [shell, flags @ .., script] = words {
        // By its file name, wherever it lives and on whichever system.
        let name = shell.rsplit(['/', '\\']).next().unwrap_or(shell);
        let name = name.to_lowercase();
        let name = name.strip_suffix(".exe").unwrap_or(&name);
        let is =
            |flag: &String, options: &[&str]| options.iter().any(|o| flag.eq_ignore_ascii_case(o));
        let wrapped = match (name, flags) {
            ("bash" | "sh" | "zsh" | "fish" | "dash", [flag]) => is(flag, &["-c", "-lc"]),
            ("bash" | "sh" | "zsh" | "fish" | "dash", [login, flag]) => {
                is(login, &["-l", "--login"]) && is(flag, &["-c"])
            }
            ("powershell" | "pwsh", [options @ .., flag]) => {
                is(flag, &["-command", "-c"]) && options.iter().all(|o| o.starts_with('-'))
            }
            ("cmd", [flag]) => is(flag, &["/c"]),
            _ => false,
        };
        if wrapped {
            return script.clone();
        }
    }
    words.join(" ")
}

// Whitespace collapsed and at most `max` characters, with an ellipsis when
// cut.
fn clip(text: &str, max: usize) -> String {
    let mut out = String::new();
    for (i, word) in text.split_whitespace().enumerate() {
        if i > 0 {
            out.push(' ');
        }
        out.push_str(word);
        if out.len() > max * 4 {
            break;
        }
    }
    if let Some((cut, _)) = out.char_indices().nth(max) {
        out.truncate(cut);
        out.truncate(out.trim_end().len());
        out.push('…');
    }
    out
}

// How many times each thing came up, and when it last did.
#[derive(Default)]
struct Tally {
    counts: HashMap<String, (usize, u64)>,
    seen: u64,
}

impl Tally {
    fn add(&mut self, what: &str) {
        if what.is_empty() || (self.counts.len() >= KEEP && !self.counts.contains_key(what)) {
            return;
        }
        self.seen += 1;
        let entry = self.counts.entry(what.to_string()).or_default();
        entry.0 += 1;
        entry.1 = self.seen;
    }

    fn most_first(self) -> Vec<Count> {
        let mut all: Vec<(String, (usize, u64))> = self.counts.into_iter().collect();
        all.sort_by(|a, b| b.1.0.cmp(&a.1.0).then(b.1.1.cmp(&a.1.1)));
        counts(all)
    }

    fn latest_first(self) -> Vec<Count> {
        let mut all: Vec<(String, (usize, u64))> = self.counts.into_iter().collect();
        all.sort_by_key(|(_, (_, last))| Reverse(*last));
        counts(all)
    }
}

// The first LISTED, which is all a reader keeps in memory per session.
fn counts(all: Vec<(String, (usize, u64))>) -> Vec<Count> {
    all.into_iter()
        .take(LISTED)
        .map(|(what, (times, _))| Count { what, times })
        .collect()
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ClaudeUser {
    #[serde(rename = "type")]
    kind: Option<String>,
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

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ClaudeAssistant {
    #[serde(rename = "type")]
    kind: Option<String>,
    #[serde(default)]
    is_sidechain: bool,
    // Claude Code's own error in the agent's place, such as the usage limit
    // stop: no model wrote it.
    #[serde(default)]
    is_api_error_message: bool,
    message: Option<AssistantMessage>,
}

impl ClaudeAssistant {
    // Written by Claude Code, not the model: an API error, or another
    // message it makes up (model "<synthetic>"). Not the agent's answer.
    fn synthetic(&self) -> bool {
        self.is_api_error_message
            || self
                .message
                .as_ref()
                .is_some_and(|m| m.model.as_deref() == Some("<synthetic>"))
    }
}

#[derive(Deserialize)]
struct AssistantMessage {
    model: Option<String>,
    content: Option<Parts>,
}

// One block of an answer: text, a tool call with its input, or something
// else (thinking), whose fields are skipped.
#[derive(Deserialize)]
struct Part {
    #[serde(rename = "type")]
    kind: Option<String>,
    id: Option<String>,
    text: Option<String>,
    name: Option<String>,
    input: Option<Value>,
}

// An answer's content: a plain string, or a list of blocks.
struct Parts(Vec<Part>);

impl<'de> Deserialize<'de> for Parts {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Parts, D::Error> {
        struct Visit;
        impl<'de> Visitor<'de> for Visit {
            type Value = Parts;

            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("a string or a list of blocks")
            }

            fn visit_str<E: de::Error>(self, text: &str) -> Result<Parts, E> {
                Ok(Parts(vec![Part {
                    kind: Some("text".into()),
                    id: None,
                    text: Some(text.to_string()),
                    name: None,
                    input: None,
                }]))
            }

            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Parts, A::Error> {
                let mut parts = Vec::new();
                while let Some(part) = seq.next_element::<Part>()? {
                    parts.push(part);
                }
                Ok(Parts(parts))
            }
        }
        d.deserialize_any(Visit)
    }
}

#[derive(Deserialize)]
struct CodexLine {
    #[serde(rename = "type")]
    kind: String,
    payload: CodexPayload,
}

#[derive(Deserialize)]
struct CodexPayload {
    #[serde(rename = "type")]
    kind: Option<String>,
    message: Option<String>,
    // A user message's images: inline ones, and files from the disk.
    images: Option<Vec<Value>>,
    local_images: Option<Vec<Value>>,
    name: Option<String>,
    call_id: Option<String>,
    // A function call's arguments, as a JSON string.
    arguments: Option<String>,
    // A custom tool's input, such as a patch.
    input: Option<String>,
    // A local shell call's command.
    action: Option<Value>,
}

#[derive(Deserialize)]
struct CodexArgs {
    command: Option<Value>,
    cmd: Option<String>,
    input: Option<String>,
    chars: Option<String>,
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use serde_json::json;

    use super::*;
    use crate::text::parse_iso;

    fn write(dir: &Path, name: &str, lines: &[Value]) -> PathBuf {
        let path = dir.join(name);
        let text: Vec<String> = lines.iter().map(|l| l.to_string()).collect();
        fs::write(&path, text.join("\n") + "\n").unwrap();
        path
    }

    fn facts(provider: Provider, path: &Path) -> Facts {
        read(provider, path, &AtomicBool::new(false)).unwrap()
    }

    fn whats(counts: &[Count]) -> Vec<(&str, usize)> {
        counts.iter().map(|c| (c.what.as_str(), c.times)).collect()
    }

    fn claude_fixture() -> Vec<Value> {
        let tool =
            |name: &str, input: Value| json!({"type": "tool_use", "name": name, "input": input});
        vec![
            json!({"type": "mode", "cwd": "/w", "timestamp": "2026-10-17T10:00:00.000Z"}),
            json!({"type": "user", "timestamp": "2026-10-17T10:00:00.000Z",
                "message": {"content": "fix the\n  login bug"}}),
            json!({"type": "user", "isMeta": true, "timestamp": "2026-10-17T10:00:01.000Z",
                "message": {"content": "<system-reminder>x</system-reminder>"}}),
            json!({"type": "assistant", "timestamp": "2026-10-17T10:01:00.000Z", "message": {"content": [
                {"type": "thinking", "thinking": "secret"},
                {"type": "text", "text": "Looking at auth.rs."},
                tool("Bash", json!({"command": "cargo test\n  login"})),
                tool("Edit", json!({"file_path": "/w/src/auth.rs", "old_string": "a", "new_string": "b"})),
                tool("Read", json!({"file_path": "/w/src/main.rs"})),
            ]}}),
            json!({"type": "user", "timestamp": "2026-10-17T10:02:00.000Z",
                "message": {"content": [{"type": "tool_result", "tool_use_id": "t", "content": "ok \"timestamp\":\"x\""}]}}),
            json!({"type": "assistant", "isSidechain": true, "timestamp": "2026-10-17T10:03:00.000Z",
                "message": {"content": [tool("Bash", json!({"command": "rm -rf sub"})), {"type": "text", "text": "sub says"}]}}),
            // An hour's break: not counted as work.
            json!({"type": "user", "timestamp": "2026-10-17T11:03:00.000Z",
                "message": {"content": [{"type": "text", "text": "<system-reminder>r</system-reminder>"},
                    {"type": "text", "text": "now the tests"}]}}),
            json!({"type": "assistant", "timestamp": "2026-10-17T11:05:00.000Z", "message": {"content": [
                tool("Write", json!({"file_path": "/w/tests/login.rs", "content": "fn t() {}"})),
                tool("MultiEdit", json!({"file_path": "/w/src/auth.rs", "edits": []})),
                tool("NotebookEdit", json!({"notebook_path": "/w/n.ipynb"})),
                tool("Bash", json!({"command": "git status"})),
                tool("Bash", json!({"command": "cargo test login"})),
                {"type": "text", "text": "All green."},
            ]}}),
            json!({"type": "ai-title", "aiTitle": "Login fix"}),
        ]
    }

    #[test]
    fn claude_says_what_it_did() {
        let dir = tempfile::tempdir().unwrap();
        let path = write(dir.path(), "s.jsonl", &claude_fixture());
        let f = facts(Provider::Claude, &path);
        assert_eq!(f.first.as_deref(), Some("fix the login bug"));
        assert_eq!(f.turns, 2);
        let last: Vec<(bool, &str)> = f.last.iter().map(|s| (s.user, s.text.as_str())).collect();
        assert_eq!(
            last,
            [
                (true, "fix the login bug"),
                (false, "Looking at auth.rs."),
                (true, "now the tests"),
                (false, "All green."),
            ]
        );
        assert_eq!(
            whats(&f.files),
            [
                ("/w/src/auth.rs", 2),
                ("/w/n.ipynb", 1),
                ("/w/tests/login.rs", 1)
            ]
        );
        assert_eq!(
            whats(&f.commands),
            [("cargo test login", 2), ("git status", 1)]
        );
        // 10:00 to 10:03, then 11:03 to 11:05; the hour between is a break.
        assert_eq!(f.active, 5 * 60);
        assert_eq!(f.started, parse_iso("2026-10-17T10:00:00Z"));
        assert_eq!(f.ended, parse_iso("2026-10-17T11:05:00Z"));
        assert!(!f.partial);
    }

    fn every(provider: Provider, path: &Path) -> Commands {
        commands(provider, path, &AtomicBool::new(false)).unwrap()
    }

    #[test]
    fn every_command_run_is_kept_whole_in_order_with_its_time() {
        let dir = tempfile::tempdir().unwrap();
        let path = write(dir.path(), "s.jsonl", &claude_fixture());
        let c = every(Provider::Claude, &path);
        let ran: Vec<(Option<i64>, &str, bool)> = c
            .ran
            .iter()
            .map(|r| (r.at, r.what.as_str(), r.agent))
            .collect();
        let at = |t: &str| parse_iso_ms(t);
        // Its lines as written, an agent's `rm -rf sub` from the same
        // transcript, and a command run twice there twice.
        assert_eq!(
            ran,
            [
                (at("2026-10-17T10:01:00.000Z"), "cargo test\n  login", false),
                (at("2026-10-17T10:03:00.000Z"), "rm -rf sub", true),
                (at("2026-10-17T11:05:00.000Z"), "git status", false),
                (at("2026-10-17T11:05:00.000Z"), "cargo test login", false),
            ]
        );
        assert_eq!(c.started, at("2026-10-17T10:00:00.000Z"));
        // The library's facts still leave the agent's command to it.
        assert_eq!(
            whats(&facts(Provider::Claude, &path).commands),
            [("cargo test login", 2), ("git status", 1)]
        );
    }

    #[test]
    fn a_turn_says_what_you_asked_last_and_the_commands_it_ran() {
        let dir = tempfile::tempdir().unwrap();
        let path = write(dir.path(), "s.jsonl", &claude_fixture());
        let at = |t: &str| parse_iso_ms(t).unwrap();
        let stop = AtomicBool::new(false);
        let second = turn(
            Provider::Claude,
            &path,
            at("2026-10-17T11:03:00.000Z"),
            at("2026-10-17T11:06:00.000Z"),
            &stop,
        )
        .unwrap();
        assert_eq!(second.prompt.as_deref(), Some("now the tests"));
        assert_eq!(second.commands, ["git status", "cargo test login"]);
        let first = turn(
            Provider::Claude,
            &path,
            at("2026-10-17T10:00:00.000Z"),
            at("2026-10-17T10:30:00.000Z"),
            &stop,
        )
        .unwrap();
        assert_eq!(first.prompt.as_deref(), Some("fix the login bug"));
        // An agent the session started is part of its turn.
        assert_eq!(first.commands, ["cargo test\n  login", "rm -rf sub"]);
        stop.store(true, Ordering::Relaxed);
        assert_eq!(turn(Provider::Claude, &path, 0, i64::MAX, &stop), None);
    }

    #[test]
    fn no_command_is_left_out_however_many_or_long() {
        let dir = tempfile::tempdir().unwrap();
        let long = format!("{} && rm -rf build", "echo a ".repeat(100));
        let mut lines = vec![
            json!({"type": "assistant", "timestamp": "2026-10-17T10:00:00.000Z",
            "message": {"content": [{"type": "tool_use", "name": "Bash", "input": {"command": long}}]}}),
        ];
        // Records with no time of their own take the last one's.
        lines.extend((0..KEEP * 2).map(|i| {
            json!({"type": "assistant", "message": {"content": [
                {"type": "tool_use", "name": "Bash", "input": {"command": format!("cat f{i}")}}]}})
        }));
        let path = write(dir.path(), "s.jsonl", &lines);
        let c = every(Provider::Claude, &path);
        assert_eq!(c.ran.len(), 1 + KEEP * 2);
        assert_eq!(c.ran[0].what, long);
        assert!(
            c.ran
                .iter()
                .all(|r| r.at == parse_iso_ms("2026-10-17T10:00:00.000Z"))
        );
    }

    #[test]
    fn what_codex_types_into_a_running_command_is_kept_too() {
        let dir = tempfile::tempdir().unwrap();
        let call = |name: &str, args: Value| {
            json!({"timestamp": "2026-10-17T10:01:00Z", "type": "response_item",
                "payload": {"type": "function_call", "name": name, "arguments": args.to_string()}})
        };
        let lines = [
            call("exec_command", json!({"cmd": "bash"})),
            call(
                "write_stdin",
                json!({"session_id": 1, "chars": "rm -rf target\n"}),
            ),
            call("write_stdin", json!({"session_id": 1, "chars": ""})),
        ];
        let path = write(dir.path(), "rollout-x.jsonl", &lines);
        let c = every(Provider::Codex, &path);
        let ran: Vec<(&str, bool)> = c.ran.iter().map(|r| (r.what.as_str(), r.typed)).collect();
        assert_eq!(ran, [("bash", false), ("rm -rf target", true)]);
    }

    #[test]
    fn codex_says_what_it_did() {
        let dir = tempfile::tempdir().unwrap();
        let call = |name: &str, args: Value| {
            json!({"timestamp": "2026-10-17T10:01:00Z", "type": "response_item",
                "payload": {"type": "function_call", "name": name, "arguments": args.to_string()}})
        };
        let lines = [
            json!({"timestamp": "2026-10-17T10:00:00Z", "type": "session_meta",
                "payload": {"id": "019d", "cwd": "/w", "base_instructions": {"text": "user_message"}}}),
            json!({"timestamp": "2026-10-17T10:00:00Z", "type": "event_msg",
                "payload": {"type": "user_message", "message": "make the build fast", "images": []}}),
            call(
                "shell",
                json!({"command": ["bash", "-lc", "cargo build"], "workdir": "/w"}),
            ),
            json!({"timestamp": "2026-10-17T10:01:00Z", "type": "response_item",
                "payload": {"type": "function_call_output", "call_id": "c", "output": "function_call"}}),
            call(
                "shell",
                json!({"command": ["apply_patch", "*** Begin Patch\n*** Update File: src/a.rs\n@@\n*** End Patch"]}),
            ),
            call("exec_command", json!({"cmd": "rg needle"})),
            call("shell", json!({"command": ["ls", "-la"]})),
            // A patch through the shell, in a heredoc, as a list and as one
            // string.
            call(
                "shell",
                json!({"command": ["bash", "-lc", "apply_patch <<'EOF'\n*** Begin Patch\n*** Update File: src/d.rs\n@@\n-a\n+b\n*** End Patch\nEOF\n"]}),
            ),
            call(
                "shell_command",
                json!({"command": "apply_patch <<'EOF'\n*** Begin Patch\n*** Delete File: old.rs\n*** End Patch\nEOF"}),
            ),
            // Not a shell, though it takes a command.
            call("mcp__db__query", json!({"command": "select 1"})),
            json!({"timestamp": "2026-10-17T10:02:00Z", "type": "response_item",
                "payload": {"type": "custom_tool_call", "name": "apply_patch",
                    "input": "*** Begin Patch\n*** Add File: b.rs\n+x\n*** Update File: src/a.rs\n*** Move to: src/c.rs\n*** End Patch"}}),
            json!({"timestamp": "2026-10-17T10:02:30Z", "type": "response_item",
                "payload": {"type": "local_shell_call", "action": {"type": "exec", "command": ["bash", "-lc", "cargo build"]}}}),
            json!({"timestamp": "2026-10-17T10:03:00Z", "type": "event_msg",
                "payload": {"type": "agent_message", "message": "Cached the deps."}}),
        ];
        let path = write(dir.path(), "rollout-x.jsonl", &lines);
        let f = facts(Provider::Codex, &path);
        assert_eq!(f.first.as_deref(), Some("make the build fast"));
        assert_eq!(f.turns, 1);
        assert_eq!(f.last.len(), 2);
        assert_eq!(
            whats(&f.files),
            [
                ("src/a.rs", 2),
                ("src/c.rs", 1),
                ("b.rs", 1),
                ("old.rs", 1),
                ("src/d.rs", 1)
            ]
        );
        assert_eq!(
            whats(&f.commands),
            [("cargo build", 2), ("ls -la", 1), ("rg needle", 1)]
        );
        assert_eq!((f.files_total, f.commands_total), (5, 3));
        assert_eq!(f.active, 3 * 60);
    }

    #[test]
    fn an_answer_in_many_records_keeps_its_last_words() {
        let dir = tempfile::tempdir().unwrap();
        let answer = |text: &str| json!({"type": "assistant", "message": {"content": [{"type": "text", "text": text}]}});
        let tool = json!({"type": "assistant", "message": {"content": [
            {"type": "tool_use", "name": "Bash", "input": {"command": "cargo test"}}]}});
        let lines = [
            json!({"type": "user", "message": {"content": "first"}}),
            answer("Done with that."),
            json!({"type": "user", "message": {"content": "now the tests"}}),
            answer("Let me look at the code first."),
            tool.clone(),
            answer("Now the tests."),
            tool,
            answer("All green: 12 passed."),
        ];
        let path = write(dir.path(), "s.jsonl", &lines);
        let f = facts(Provider::Claude, &path);
        let last: Vec<(bool, &str)> = f.last.iter().map(|s| (s.user, s.text.as_str())).collect();
        assert_eq!(
            last,
            [
                (true, "first"),
                (false, "Done with that."),
                (true, "now the tests"),
                (false, "All green: 12 passed."),
            ]
        );
    }

    #[test]
    fn a_busy_session_counts_more_than_it_lists() {
        let dir = tempfile::tempdir().unwrap();
        let lines: Vec<Value> = (0..KEEP + 10)
            .map(|i| {
                json!({"type": "assistant", "message": {"content": [
                    {"type": "tool_use", "name": "Bash", "input": {"command": format!("echo {i}")}}]}})
            })
            .collect();
        let path = write(dir.path(), "s.jsonl", &lines);
        let f = facts(Provider::Claude, &path);
        assert_eq!(f.commands_total, KEEP);
        assert_eq!(f.commands.len(), LISTED);
        // The latest of the ones counted comes first.
        assert_eq!(f.commands[0].what, format!("echo {}", KEEP - 1));
    }

    #[test]
    fn only_the_last_messages_are_kept_and_long_ones_are_cut() {
        let dir = tempfile::tempdir().unwrap();
        let long = "word ".repeat(400);
        let mut lines: Vec<Value> = (0..10)
            .map(|i| json!({"type": "user", "message": {"content": format!("prompt {i}")}}))
            .collect();
        lines.push(json!({"type": "user", "message": {"content": long}}));
        let path = write(dir.path(), "s.jsonl", &lines);
        let f = facts(Provider::Claude, &path);
        assert_eq!(f.turns, 11);
        assert_eq!(f.last.len(), LAST);
        assert_eq!(f.last[0].text, "prompt 7");
        let cut = &f.last[LAST - 1].text;
        assert!(cut.ends_with('…') && cut.chars().count() <= CHARS + 1);
        assert_eq!(f.first.as_deref(), Some("prompt 0"));
        assert_eq!((f.started, f.active), (None, 0));
    }

    #[test]
    fn a_big_transcript_is_read_from_its_head_and_end() {
        let dir = tempfile::tempdir().unwrap();
        let lines: Vec<Value> = (0..40)
            .map(|i| json!({"type": "user", "message": {"content": format!("message {i:02}")}}))
            .collect();
        let path = write(dir.path(), "s.jsonl", &lines);
        let line = lines[0].to_string().len() as u64 + 1;
        let f = read_capped(Provider::Claude, &path, &AtomicBool::new(false), 10 * line).unwrap();
        assert!(f.partial);
        assert_eq!(f.first.as_deref(), Some("message 00"));
        assert_eq!(f.turns, 10);
        assert_eq!(f.last.last().map(|s| s.text.as_str()), Some("message 39"));
    }

    #[test]
    fn a_preview_reads_the_first_prompt_and_the_end_of_a_long_session() {
        let dir = tempfile::tempdir().unwrap();
        let mut lines: Vec<Value> =
            vec![json!({"type": "user", "message": {"content": "start here"}})];
        for i in 0..200 {
            lines.push(json!({"type": "assistant", "message": {"content": [
                {"type": "text", "text": format!("answer {i:03}")}
            ]}}));
            lines.push(json!({"type": "user", "message": {"content": format!("prompt {i:03}")}}));
        }
        lines.push(json!({"type": "assistant", "message": {"content": [
            {"type": "thinking", "thinking": "secret"},
            {"type": "text", "text": "done"}
        ]}}));
        let path = write(dir.path(), "s.jsonl", &lines);
        let stop = AtomicBool::new(false);
        // Only the end fits, as with a transcript far over the tail read.
        let p = preview_capped(Provider::Claude, &path, &stop, 2048).unwrap();
        assert_eq!(p.first.as_deref(), Some("start here"));
        let said: Vec<(bool, &str)> = p.last.iter().map(|s| (s.user, s.text.as_str())).collect();
        assert_eq!(
            said,
            [
                (true, "prompt 198"),
                (false, "answer 199"),
                (true, "prompt 199"),
                (false, "done"),
            ]
        );
        // Read whole, a short one gives the same.
        assert_eq!(preview(Provider::Claude, &path, &stop).unwrap(), p);
        assert!(preview(Provider::Claude, &path, &AtomicBool::new(true)).is_none());
        assert!(preview(Provider::Claude, &dir.path().join("gone.jsonl"), &stop).is_none());
    }

    #[test]
    fn a_codex_preview_takes_each_message_once() {
        let dir = tempfile::tempdir().unwrap();
        let event = |kind: &str, message: &str| json!({"type": "event_msg", "payload": {"type": kind, "message": message}});
        let lines = vec![
            json!({"type": "session_meta", "payload": {"id": "019a", "cwd": "/w"}}),
            event("user_message", "rename the flag"),
            json!({"type": "response_item", "payload": {"type": "message", "role": "user",
                "content": [{"type": "input_text", "text": "rename the flag"}]}}),
            event("agent_message", "Renamed it in three files."),
        ];
        let path = write(dir.path(), "rollout.jsonl", &lines);
        let p = preview(Provider::Codex, &path, &AtomicBool::new(false)).unwrap();
        assert_eq!(p.first.as_deref(), Some("rename the flag"));
        let said: Vec<(bool, &str)> = p.last.iter().map(|s| (s.user, s.text.as_str())).collect();
        assert_eq!(
            said,
            [
                (true, "rename the flag"),
                (false, "Renamed it in three files.")
            ]
        );
    }

    #[test]
    fn a_stopped_or_missing_read_is_none_and_junk_is_empty() {
        let dir = tempfile::tempdir().unwrap();
        let path = write(dir.path(), "s.jsonl", &claude_fixture());
        assert!(read(Provider::Claude, &path, &AtomicBool::new(true)).is_none());
        assert!(
            read(
                Provider::Claude,
                &dir.path().join("gone"),
                &AtomicBool::new(false)
            )
            .is_none()
        );
        fs::write(&path, "{\"type\":\"user\",\n\u{0}\n{not json\n").unwrap();
        assert_eq!(facts(Provider::Claude, &path), Facts::default());
    }

    // An answer with everything a terminal would redraw: a fence, a table,
    // a long line, trailing spaces, tabs, unicode and a CRLF.
    const MARKDOWN: &str = "Fixed it.\n\n```rust\nfn main() {\n\tprintln!(\"hi\");  \n}\n```\n\n| a | b |\n|---|---|\n| é | 🐕 |\n\nA line long enough to wrap in any terminal pane, and then some more words after it.\r\n";

    fn answer(provider: Provider, path: &Path, working: bool) -> Option<Answer> {
        last_answer(provider, path, &AtomicBool::new(false), working)
    }

    fn claude_text(text: &str, at: &str) -> Value {
        json!({"type": "assistant", "timestamp": at,
            "message": {"content": [{"type": "text", "text": text}]}})
    }

    fn claude_tool(name: &str, at: &str) -> Value {
        json!({"type": "assistant", "timestamp": at, "message": {"content": [
            {"type": "tool_use", "id": "t1", "name": name, "input": {"command": "cargo test"}}
        ]}})
    }

    fn claude_result(at: &str) -> Value {
        json!({"type": "user", "timestamp": at, "message": {"content": [
            {"type": "tool_result", "tool_use_id": "t1", "content": "ok"}
        ]}})
    }

    fn claude_prompt(text: &str, at: &str) -> Value {
        json!({"type": "user", "timestamp": at, "message": {"content": text}})
    }

    #[test]
    fn the_answer_is_copied_byte_for_byte() {
        let dir = tempfile::tempdir().unwrap();
        let lines = vec![
            claude_prompt("fix it", "2026-10-17T10:00:00.000Z"),
            claude_text(MARKDOWN, "2026-10-17T10:00:05.000Z"),
        ];
        let path = write(dir.path(), "s.jsonl", &lines);
        let a = answer(Provider::Claude, &path, false).unwrap();
        assert_eq!(a.text.as_bytes(), MARKDOWN.as_bytes());
        assert!(!a.earlier_turn);
        assert_eq!(a.at, parse_iso_ms("2026-10-17T10:00:05.000Z"));
    }

    #[test]
    fn an_answer_split_around_tool_calls_is_only_what_came_after_the_last() {
        let dir = tempfile::tempdir().unwrap();
        let lines = vec![
            claude_prompt("fix the tests", "2026-10-17T10:00:00.000Z"),
            claude_text("Let me look at the tests.", "2026-10-17T10:00:01.000Z"),
            claude_tool("Bash", "2026-10-17T10:00:02.000Z"),
            claude_result("2026-10-17T10:00:03.000Z"),
            // Thinking, then text and a call in one record: still narration.
            json!({"type": "assistant", "timestamp": "2026-10-17T10:00:04.000Z", "message": {"content": [
                {"type": "thinking", "thinking": "secret"},
                {"type": "text", "text": "Now the fix."},
                {"type": "tool_use", "id": "t2", "name": "Edit", "input": {"file_path": "/w/a.rs"}}
            ]}}),
            claude_result("2026-10-17T10:00:05.000Z"),
            // A subagent's words and an error Claude Code wrote are not it.
            json!({"type": "assistant", "isSidechain": true, "timestamp": "2026-10-17T10:00:06.000Z",
                "message": {"content": [{"type": "text", "text": "sub says"}]}}),
            claude_text(
                "## Done\n\n```sh\ncargo test\n```",
                "2026-10-17T10:00:07.000Z",
            ),
            claude_text("All green.", "2026-10-17T10:00:08.000Z"),
            json!({"type": "assistant", "timestamp": "2026-10-17T10:00:09.000Z",
                "message": {"model": "<synthetic>", "content": [{"type": "text", "text": "API Error"}]}}),
        ];
        let path = write(dir.path(), "s.jsonl", &lines);
        let a = answer(Provider::Claude, &path, false).unwrap();
        assert_eq!(a.text, "## Done\n\n```sh\ncargo test\n```\n\nAll green.");
        assert_eq!(a.at, parse_iso_ms("2026-10-17T10:00:08.000Z"));
        assert!(!a.earlier_turn);
    }

    #[test]
    fn a_turn_still_going_gives_the_answer_from_the_turn_before() {
        let dir = tempfile::tempdir().unwrap();
        let mut lines = vec![
            claude_prompt("first", "2026-10-17T10:00:00.000Z"),
            claude_text("First answer.", "2026-10-17T10:00:01.000Z"),
            claude_prompt("second", "2026-10-17T10:01:00.000Z"),
            claude_text("Looking.", "2026-10-17T10:01:01.000Z"),
            claude_tool("Bash", "2026-10-17T10:01:02.000Z"),
        ];
        let path = write(dir.path(), "s.jsonl", &lines);
        // A call with no words after it: the turn has no answer yet.
        let a = answer(Provider::Claude, &path, false).unwrap();
        assert_eq!(a.text, "First answer.");
        assert!(a.earlier_turn);
        // Words after the call, but the tab says it is still working.
        lines.push(claude_result("2026-10-17T10:01:03.000Z"));
        lines.push(claude_text("Second answer.", "2026-10-17T10:01:04.000Z"));
        let path = write(dir.path(), "s.jsonl", &lines);
        let a = answer(Provider::Claude, &path, true).unwrap();
        assert_eq!((a.text.as_str(), a.earlier_turn), ("First answer.", true));
        let a = answer(Provider::Claude, &path, false).unwrap();
        assert_eq!((a.text.as_str(), a.earlier_turn), ("Second answer.", false));
        // A prompt with nothing after it yet, while working.
        lines.push(claude_prompt("third", "2026-10-17T10:02:00.000Z"));
        let path = write(dir.path(), "s.jsonl", &lines);
        let a = answer(Provider::Claude, &path, true).unwrap();
        assert_eq!((a.text.as_str(), a.earlier_turn), ("Second answer.", true));
    }

    #[test]
    fn a_background_task_report_starts_a_turn_of_its_own() {
        let dir = tempfile::tempdir().unwrap();
        let mut lines = vec![
            claude_prompt("run it in the background", "2026-10-17T10:00:00.000Z"),
            claude_text("Started it.", "2026-10-17T10:00:01.000Z"),
            claude_prompt(
                "<task-notification>\n<task-id>b1</task-id>\n<status>completed</status>\n</task-notification>",
                "2026-10-17T10:05:00.000Z",
            ),
        ];
        let path = write(dir.path(), "s.jsonl", &lines);
        let a = answer(Provider::Claude, &path, true).unwrap();
        assert_eq!((a.text.as_str(), a.earlier_turn), ("Started it.", true));
        lines.push(claude_text(
            "The background run passed.",
            "2026-10-17T10:05:01.000Z",
        ));
        let path = write(dir.path(), "s.jsonl", &lines);
        let a = answer(Provider::Claude, &path, false).unwrap();
        assert_eq!(
            (a.text.as_str(), a.earlier_turn),
            ("The background run passed.", false)
        );
    }

    #[test]
    fn a_prompt_that_is_only_an_image_starts_a_turn() {
        let dir = tempfile::tempdir().unwrap();
        let lines = vec![
            claude_prompt("first", "2026-10-17T10:00:00.000Z"),
            claude_text("First answer.", "2026-10-17T10:00:01.000Z"),
            json!({"type": "user", "timestamp": "2026-10-17T10:01:00.000Z", "message": {"content": [
                {"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": "iVBORw0KGgo="}}
            ]}}),
            claude_text(
                "That screenshot shows an error.",
                "2026-10-17T10:01:01.000Z",
            ),
        ];
        let path = write(dir.path(), "s.jsonl", &lines);
        let a = answer(Provider::Claude, &path, false).unwrap();
        assert_eq!(
            (a.text.as_str(), a.earlier_turn),
            ("That screenshot shows an error.", false)
        );
    }

    #[test]
    fn a_user_record_with_no_text_and_no_image_starts_no_turn() {
        let dir = tempfile::tempdir().unwrap();
        let lines = vec![
            claude_prompt("first", "2026-10-17T10:00:00.000Z"),
            claude_text("Looking.", "2026-10-17T10:00:01.000Z"),
            // Nothing claude answers: no blocks, or one of a kind not seen.
            json!({"type": "user", "timestamp": "2026-10-17T10:00:02.000Z",
                "message": {"content": []}}),
            json!({"type": "user", "timestamp": "2026-10-17T10:00:03.000Z",
                "message": {"content": [{"type": "something_new"}]}}),
            // A tool's output that is a screenshot.
            claude_tool("Screenshot", "2026-10-17T10:00:04.000Z"),
            json!({"type": "user", "timestamp": "2026-10-17T10:00:05.000Z", "message": {"content": [
                {"type": "tool_result", "tool_use_id": "t1", "content": [
                    {"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": "iVBORw0KGgo="}}
                ]}
            ]}}),
            // And one that is a screenshot with a caption.
            claude_tool("Screenshot", "2026-10-17T10:00:05.500Z"),
            json!({"type": "user", "timestamp": "2026-10-17T10:00:05.700Z", "message": {"content": [
                {"type": "tool_result", "tool_use_id": "t1", "content": [
                    {"type": "text", "text": "Captured the window"},
                    {"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": "iVBORw0KGgo="}}
                ]}
            ]}}),
            claude_text("Done.", "2026-10-17T10:00:06.000Z"),
        ];
        let path = write(dir.path(), "s.jsonl", &lines);
        // Still one turn, still going: the turn before has no answer.
        assert_eq!(answer(Provider::Claude, &path, true), None);
        let a = answer(Provider::Claude, &path, false).unwrap();
        assert_eq!((a.text.as_str(), a.earlier_turn), ("Done.", false));
    }

    #[test]
    fn records_claude_does_not_reply_to_leave_the_last_answer_alone() {
        let dir = tempfile::tempdir().unwrap();
        let lines = vec![
            claude_prompt("first", "2026-10-17T10:00:00.000Z"),
            claude_text("First answer.", "2026-10-17T10:00:01.000Z"),
            json!({"type": "user", "isMeta": true, "timestamp": "2026-10-17T10:01:00.000Z",
                "message": {"content": "<local-command-caveat>Caveat</local-command-caveat>"}}),
            claude_prompt(
                "<command-name>/model</command-name>",
                "2026-10-17T10:01:00.000Z",
            ),
            claude_prompt(
                "<local-command-stdout>Set model</local-command-stdout>",
                "2026-10-17T10:01:01.000Z",
            ),
            claude_prompt("<bash-input>ls</bash-input>", "2026-10-17T10:01:02.000Z"),
            claude_result("2026-10-17T10:01:03.000Z"),
        ];
        let path = write(dir.path(), "s.jsonl", &lines);
        let a = answer(Provider::Claude, &path, false).unwrap();
        assert_eq!((a.text.as_str(), a.earlier_turn), ("First answer.", false));
    }

    #[test]
    fn no_answer_yet_is_none() {
        let dir = tempfile::tempdir().unwrap();
        let path = write(
            dir.path(),
            "s.jsonl",
            &[claude_prompt("hello", "2026-10-17T10:00:00.000Z")],
        );
        assert_eq!(answer(Provider::Claude, &path, false), None);
        assert_eq!(
            answer(Provider::Claude, &dir.path().join("gone"), false),
            None
        );
        let text = claude_text("Hi.", "2026-10-17T10:00:01.000Z");
        let path = write(dir.path(), "s.jsonl", &[text]);
        assert!(last_answer(Provider::Claude, &path, &AtomicBool::new(true), false).is_none());
    }

    #[test]
    fn a_codex_answer_is_its_last_agent_message_after_its_calls() {
        let dir = tempfile::tempdir().unwrap();
        let event = |kind: &str, message: &str| json!({"type": "event_msg", "timestamp": "2026-10-17T10:00:00.000Z", "payload": {"type": kind, "message": message}});
        let lines = vec![
            json!({"type": "session_meta", "payload": {"id": "019a", "cwd": "/w"}}),
            event("user_message", "rename the flag"),
            event("agent_message", "Looking for it."),
            json!({"type": "response_item", "payload": {"type": "function_call", "name": "shell",
                "call_id": "c1", "arguments": "{\"command\":[\"rg\",\"flag\"]}"}}),
            json!({"type": "response_item", "payload": {"type": "function_call_output", "call_id": "c1", "output": "a.rs"}}),
            // The same answer again as a response item, which is skipped.
            json!({"type": "response_item", "payload": {"type": "message", "role": "assistant",
                "content": [{"type": "output_text", "text": MARKDOWN}]}}),
            event("agent_message", MARKDOWN),
        ];
        let path = write(dir.path(), "rollout.jsonl", &lines);
        let a = answer(Provider::Codex, &path, false).unwrap();
        assert_eq!(a.text.as_bytes(), MARKDOWN.as_bytes());
        assert!(!a.earlier_turn);
        let a = answer(Provider::Codex, &path, true);
        assert_eq!(a, None);
    }

    #[test]
    fn a_codex_prompt_that_is_only_an_image_starts_a_turn() {
        let dir = tempfile::tempdir().unwrap();
        let event = |payload: Value| json!({"type": "event_msg", "timestamp": "2026-10-17T10:00:00.000Z", "payload": payload});
        let said = |message: &str| event(json!({"type": "agent_message", "message": message}));
        let mut lines = vec![
            json!({"type": "session_meta", "payload": {"id": "019a", "cwd": "/w"}}),
            event(json!({"type": "user_message", "message": "first", "images": []})),
            said("First answer."),
            // Empty and without images, it is not a prompt.
            event(json!({"type": "user_message", "message": "", "images": []})),
            said("More of the first answer."),
        ];
        let path = write(dir.path(), "rollout.jsonl", &lines);
        let a = answer(Provider::Codex, &path, false).unwrap();
        assert_eq!(a.text, "First answer.\n\nMore of the first answer.");
        for image in [
            json!({"type": "user_message", "message": "", "images": ["data:image/png;base64,iVBORw0KGgo="]}),
            json!({"type": "user_message", "message": "", "local_images": ["/w/shot.png"]}),
        ] {
            lines.push(event(image));
            lines.push(said("That screenshot shows an error."));
            let path = write(dir.path(), "rollout.jsonl", &lines);
            let a = answer(Provider::Codex, &path, false).unwrap();
            assert_eq!(
                (a.text.as_str(), a.earlier_turn),
                ("That screenshot shows an error.", false)
            );
        }
    }

    #[test]
    fn a_tool_output_made_of_text_blocks_is_not_a_prompt() {
        let dir = tempfile::tempdir().unwrap();
        let lines = vec![
            claude_prompt("first", "2026-10-17T10:00:00.000Z"),
            claude_text("First answer.", "2026-10-17T10:00:01.000Z"),
            claude_prompt("second", "2026-10-17T10:01:00.000Z"),
            // Words after a call in the same record, then the call's output
            // as text blocks: still the second turn, not yet answered.
            json!({"type": "assistant", "timestamp": "2026-10-17T10:01:01.000Z", "message": {"content": [
                {"type": "tool_use", "id": "t1", "name": "Bash", "input": {"command": "ls"}},
                {"type": "text", "text": "Running it."}
            ]}}),
            json!({"type": "user", "timestamp": "2026-10-17T10:01:02.000Z", "message": {"content": [
                {"type": "tool_result", "tool_use_id": "t1", "content": [{"type": "text", "text": "a.rs"}]}
            ]}}),
        ];
        let path = write(dir.path(), "s.jsonl", &lines);
        let a = answer(Provider::Claude, &path, true).unwrap();
        assert_eq!((a.text.as_str(), a.earlier_turn), ("First answer.", true));
    }

    #[test]
    fn a_tail_cut_in_the_middle_of_a_record_skips_only_that_record() {
        let dir = tempfile::tempdir().unwrap();
        let big = "x".repeat(4000);
        let lines = vec![
            claude_prompt("start", "2026-10-17T10:00:00.000Z"),
            claude_text("Old answer.", "2026-10-17T10:00:01.000Z"),
            claude_prompt("again", "2026-10-17T10:01:00.000Z"),
            claude_text(&big, "2026-10-17T10:01:01.000Z"),
            claude_tool("Bash", "2026-10-17T10:01:02.000Z"),
            claude_result("2026-10-17T10:01:03.000Z"),
            claude_text(MARKDOWN, "2026-10-17T10:01:04.000Z"),
        ];
        let path = write(dir.path(), "s.jsonl", &lines);
        let stop = AtomicBool::new(false);
        // The cut falls inside the long narration, half a record of JSON.
        let tail = (MARKDOWN.len() + big.len() / 2 + 600) as u64;
        let a = answer_capped(Provider::Claude, &path, &stop, false, tail).unwrap();
        assert_eq!(a.text.as_bytes(), MARKDOWN.as_bytes());
        // Working, the turn before is not in that tail, so nothing comes of
        // it; last_answer would read further back then.
        assert_eq!(
            answer_capped(Provider::Claude, &path, &stop, true, tail),
            None
        );
    }

    #[test]
    fn a_huge_transcript_reads_only_its_end_unless_the_turn_is_longer() {
        let dir = tempfile::tempdir().unwrap();
        let output = "y".repeat(64 * 1024);
        let mut lines = vec![
            claude_prompt("start", "2026-10-17T10:00:00.000Z"),
            claude_text("Before the long turn.", "2026-10-17T10:00:01.000Z"),
            claude_prompt("go", "2026-10-17T10:00:02.000Z"),
        ];
        // About 4 MB of tool output in one turn, over the 2 MB tail.
        for _ in 0..64 {
            lines.push(claude_tool("Bash", "2026-10-17T10:00:03.000Z"));
            lines.push(json!({"type": "user", "timestamp": "2026-10-17T10:00:04.000Z", "message": {"content": [
                {"type": "tool_result", "tool_use_id": "t1", "content": output}
            ]}}));
        }
        lines.push(claude_text(MARKDOWN, "2026-10-17T10:00:05.000Z"));
        let path = write(dir.path(), "s.jsonl", &lines);
        assert!(fs::metadata(&path).unwrap().len() > 2 * PREVIEW_TAIL);
        let a = answer(Provider::Claude, &path, false).unwrap();
        assert_eq!(a.text.as_bytes(), MARKDOWN.as_bytes());
        // Working, the turn before starts outside the tail: read again
        // from further back, it is found.
        let a = answer(Provider::Claude, &path, true).unwrap();
        assert_eq!(a.text, "Before the long turn.");
        assert!(a.earlier_turn);
    }

    #[test]
    fn clipping_collapses_and_cuts_on_characters() {
        assert_eq!(clip("  a\n\tb  ", 10), "a b");
        assert_eq!(clip("ééééé", 3), "ééé…");
        assert_eq!(clip("abc def", 4), "abc…");
        assert_eq!(clip("", 4), "");
        let line = |words: &[&str]| {
            let words: Vec<String> = words.iter().map(|w| w.to_string()).collect();
            command_line(&words)
        };
        assert_eq!(line(&["bash", "-lc", "make"]), "make");
        assert_eq!(line(&["/usr/bin/zsh", "-lc", "make"]), "make");
        assert_eq!(line(&["bash", "-l", "-c", "make"]), "make");
        assert_eq!(
            line(&["powershell.exe", "-NoProfile", "-Command", "cargo test"]),
            "cargo test"
        );
        assert_eq!(
            line(&[
                r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe",
                "-Command",
                "dir"
            ]),
            "dir"
        );
        assert_eq!(line(&["pwsh", "-c", "dir"]), "dir");
        assert_eq!(line(&["cmd.exe", "/C", "dir"]), "dir");
        assert_eq!(line(&["git", "status"]), "git status");
        assert_eq!(line(&["bash", "script.sh"]), "bash script.sh");
        assert_eq!(
            line(&["powershell", "notes.ps1", "-c"]),
            "powershell notes.ps1 -c"
        );
    }
}
