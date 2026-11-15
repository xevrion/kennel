//! How a session's last turn stands, read from the end of its transcript:
//! what the agent waits on you for (`pending`), and whether the turn was
//! over or cut off when its program stopped (`ending`). Only the last
//! TAIL bytes are read, nothing is written, and anything unclear gives no
//! answer, so the callers fall back to what they said before: a plain
//! "waiting on you", and no offer to continue.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde_json::Value;

use crate::launch::{self, Roots};
use crate::provider::Provider;
use crate::sessions::{self, typed};
use crate::text::{mask_secrets, parse_iso};

// The end of a transcript that is read. A turn's last records are short
// next to this, and a single record bigger than it (a whole file written
// at once) leaves nothing complete to judge by, which is no answer.
const TAIL: u64 = 1024 * 1024;
// A tool call written longer ago than this is not what a question that
// comes now is about: it was let through and still runs, and something
// else, such as a background agent, asks.
const FRESH: i64 = 60;
// How much of a command, a path or a question is kept.
const CHARS: usize = 160;

// What a tool call does, by the tool claude names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Tool {
    // Bash: `what` is the command.
    Run,
    // Edit, MultiEdit and NotebookEdit: `what` is the file.
    Edit,
    Write,
    Read,
    // WebFetch: `what` is the address.
    Fetch,
    // WebSearch: `what` is the query.
    Search,
    // AskUserQuestion: `what` is the (first) question.
    Question,
    // ExitPlanMode: the plan waits for your yes.
    Plan,
    // Task: a subagent, which asks and works in a transcript of its own.
    Subagent,
    // Any other tool, such as an MCP server's, by its name.
    Other(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Call {
    pub tool: Tool,
    // Secrets masked, whitespace collapsed, cut to CHARS. Empty for a plan,
    // a subagent and other tools.
    pub what: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ending {
    // The agent had its say, or you stopped it (esc, /exit, a rejected
    // tool): nothing to continue.
    Finished,
    // Mid-turn: a tool still running, which is the call when it is known,
    // or a prompt or a tool's output with no answer after it yet.
    CutOff(Option<Call>),
    // It had asked you something (a question or its plan); continue would
    // be the wrong answer.
    Asked(Call),
    // The end is unclear: torn, empty, or something this doesn't know.
    Unknown,
}

// The transcript a tab's session writes to now: for claude the newest one
// after any /clear, as resuming would pick.
pub fn transcript(roots: &Roots, provider: Provider, session: &str) -> Option<PathBuf> {
    match provider {
        Provider::Claude => {
            launch::claude_transcript(roots, &launch::claude_latest(roots, session))
        }
        Provider::Codex => sessions::rollout(roots, session),
        Provider::Shell => None,
    }
}

// The one tool call a session waits on you for, when it is clear: the last
// thing written is a call with no result, the only open one, written within
// FRESH seconds of `now` (unix seconds), and of a tool that asks. Codex is
// not read yet: when it logs an approval is unchecked against its rollouts.
pub fn pending(provider: Provider, path: &Path, now: i64) -> Option<Call> {
    if provider != Provider::Claude {
        return None;
    }
    let tail = read(path)?;
    let [open] = tail.open.as_slice() else {
        return None;
    };
    let call = open.call.clone()?;
    let fresh = open.at.is_some_and(|at| (now - at).abs() <= FRESH);
    let asks = match &call.tool {
        Tool::Subagent => false,
        Tool::Other(name) => name.starts_with("mcp__"),
        _ => true,
    };
    (tail.last == Last::Call && fresh && asks).then_some(call)
}

// How the session's last turn ended. Codex is always Unknown for now, for
// the same reason as in `pending`.
pub fn ending(provider: Provider, path: &Path) -> Ending {
    if provider != Provider::Claude {
        return Ending::Unknown;
    }
    let Some(tail) = read(path) else {
        return Ending::Unknown;
    };
    if let Some(asked) = tail.open.iter().rev().find_map(|o| {
        o.call
            .clone()
            .filter(|c| matches!(c.tool, Tool::Question | Tool::Plan))
    }) {
        return Ending::Asked(asked);
    }
    if let Some(latest) = tail.open.last() {
        return Ending::CutOff(latest.call.clone());
    }
    match tail.last {
        Last::Prompt | Last::Result | Last::Thinking => Ending::CutOff(None),
        Last::Said | Last::Stopped => Ending::Finished,
        Last::Nothing | Last::Unclear | Last::Call => Ending::Unknown,
    }
}

// The last kind of record that counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Last {
    Nothing,
    // Something you typed, a custom command's prompt or an image.
    Prompt,
    // The agent's words.
    Said,
    Thinking,
    Call,
    // A tool's output.
    Result,
    // Interrupted, or a command of claude's own (/exit, `!` shell input)
    // that the model never answers.
    Stopped,
    // A compaction, a built-in command or a background task's note: what
    // follows is not known.
    Unclear,
}

struct Open {
    id: String,
    call: Option<Call>,
    at: Option<i64>,
}

struct Tail {
    // Tool calls of the open turn with no result yet, oldest first.
    open: Vec<Open>,
    last: Last,
}

// None when the file can't be read or its last line is still being
// written: what comes next is not known.
fn read(path: &Path) -> Option<Tail> {
    let mut file = File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    let start = len.saturating_sub(TAIL);
    file.seek(SeekFrom::Start(start)).ok()?;
    let mut bytes = Vec::with_capacity((len - start) as usize);
    file.read_to_end(&mut bytes).ok()?;
    let mut lines = bytes.split(|&b| b == b'\n');
    // A tail that starts inside a record skips to the next one. The byte
    // before the cut is not checked: a whole first line is lost at worst,
    // which only makes the answer rarer, never wrong.
    if start > 0 {
        lines.next();
    }
    let lines: Vec<&[u8]> = lines.collect();
    let (torn, whole) = lines.split_last()?;
    if !torn.is_empty() {
        return None;
    }
    let mut tail = Tail {
        open: Vec::new(),
        last: Last::Nothing,
    };
    for line in whole {
        tail.feed(line);
    }
    Some(tail)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Record {
    #[serde(rename = "type")]
    kind: Option<String>,
    #[serde(default)]
    is_sidechain: bool,
    #[serde(default)]
    is_meta: bool,
    #[serde(default)]
    is_compact_summary: bool,
    timestamp: Option<String>,
    message: Option<Message>,
}

#[derive(Deserialize)]
struct Message {
    content: Option<Value>,
}

impl Tail {
    fn feed(&mut self, line: &[u8]) {
        // Most lines are tool output; only these two kinds are parsed.
        let looks = |kind: &[u8]| memchr::memmem::find(line, kind).is_some();
        if !looks(br#""type":"user""#) && !looks(br#""type":"assistant""#) {
            return;
        }
        let Ok(record) = serde_json::from_slice::<Record>(line) else {
            return;
        };
        // A subagent's records belong to its own turn.
        if record.is_sidechain || record.is_meta {
            return;
        }
        let at = record.timestamp.as_deref().and_then(parse_iso);
        let content = record.message.and_then(|m| m.content);
        match record.kind.as_deref() {
            Some("assistant") => self.answer(content, at),
            Some("user") if record.is_compact_summary => {
                self.open.clear();
                self.last = Last::Unclear;
            }
            Some("user") => self.user(content),
            _ => {}
        }
    }

    fn answer(&mut self, content: Option<Value>, at: Option<i64>) {
        let blocks = match content {
            Some(Value::String(text)) if !text.trim().is_empty() => {
                self.last = Last::Said;
                return;
            }
            Some(Value::Array(blocks)) => blocks,
            _ => return,
        };
        for block in blocks {
            let field = |key: &str| block.get(key).and_then(Value::as_str);
            match field("type") {
                Some("tool_use") => {
                    let Some(id) = field("id") else {
                        continue;
                    };
                    let call = call(field("name").unwrap_or(""), block.get("input"));
                    self.open.push(Open {
                        id: id.to_string(),
                        call,
                        at,
                    });
                    self.last = Last::Call;
                }
                Some("text") if field("text").is_some_and(|t| !t.trim().is_empty()) => {
                    self.last = Last::Said;
                }
                Some("thinking" | "redacted_thinking") => self.last = Last::Thinking,
                _ => {}
            }
        }
    }

    fn user(&mut self, content: Option<Value>) {
        let blocks = match content {
            Some(Value::String(text)) => vec![Value::String(text)],
            Some(Value::Array(blocks)) => blocks,
            _ => return,
        };
        for block in blocks {
            let (kind, text) = match &block {
                Value::String(text) => ("text", Some(text.as_str())),
                _ => (
                    block.get("type").and_then(Value::as_str).unwrap_or(""),
                    block.get("text").and_then(Value::as_str),
                ),
            };
            match kind {
                "tool_result" => {
                    let id = block.get("tool_use_id").and_then(Value::as_str);
                    // A result for a call from before the tail has nothing
                    // open to close, but the agent still owes an answer.
                    self.open.retain(|o| Some(o.id.as_str()) != id);
                    self.last = Last::Result;
                }
                "text" => self.said(text.unwrap_or("")),
                "image" => {
                    self.open.clear();
                    self.last = Last::Prompt;
                }
                _ => {}
            }
        }
    }

    // Text in a user record: a prompt, or one of the notes claude writes
    // there itself.
    fn said(&mut self, text: &str) {
        let text = text.trim();
        let last = if typed(text).is_some() {
            Last::Prompt
        } else if text.starts_with("[Request interrupted")
            || text.starts_with("<local-command")
            || text.starts_with("<bash-")
        {
            Last::Stopped
        } else if text.starts_with("<command-name>") || text.starts_with("<task-notification>") {
            Last::Unclear
        } else {
            // A system reminder or nothing: changes nothing.
            return;
        };
        self.open.clear();
        self.last = last;
    }
}

// What a tool call does, from its name and input. None when a tool that
// should say what it works on doesn't.
fn call(name: &str, input: Option<&Value>) -> Option<Call> {
    let field = |key: &str| input?.get(key).and_then(Value::as_str);
    let (tool, what) = match name {
        "Bash" => (Tool::Run, field("command")?),
        "Edit" | "MultiEdit" => (Tool::Edit, field("file_path")?),
        "NotebookEdit" => (Tool::Edit, field("notebook_path")?),
        "Write" => (Tool::Write, field("file_path")?),
        "Read" => (Tool::Read, field("file_path")?),
        "WebFetch" => (Tool::Fetch, field("url")?),
        "WebSearch" => (Tool::Search, field("query")?),
        "AskUserQuestion" => {
            let questions = input?.get("questions")?.as_array()?;
            let first = questions.first()?.get("question")?.as_str()?;
            let what = match questions.len() {
                1 => first.to_string(),
                n => format!("{first} (and {} more)", n - 1),
            };
            return Some(Call {
                tool: Tool::Question,
                what: clean(&what),
            });
        }
        "ExitPlanMode" => (Tool::Plan, ""),
        "Task" | "Agent" => (Tool::Subagent, ""),
        "" => return None,
        other => (Tool::Other(other.to_string()), ""),
    };
    let what = clean(what);
    // A blank command or path says nothing.
    if what.is_empty() && !matches!(tool, Tool::Plan | Tool::Subagent | Tool::Other(_)) {
        return None;
    }
    Some(Call { tool, what })
}

// One line, with anything that looks like a secret masked, at most CHARS
// characters.
fn clean(text: &str) -> String {
    let text = mask_secrets(text);
    match text.char_indices().nth(CHARS) {
        Some((cut, _)) => format!("{}…", text[..cut].trim_end()),
        None => text,
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use serde_json::json;

    use super::*;

    const NOW: i64 = 1_790_000_000;

    fn stamp(secs_before_now: i64) -> String {
        let (days, rest) = (
            (NOW - secs_before_now) / 86_400,
            (NOW - secs_before_now) % 86_400,
        );
        let (y, m, d) = crate::text::civil_from_days(days);
        format!(
            "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.000Z",
            rest / 3600,
            rest % 3600 / 60,
            rest % 60
        )
    }

    fn prompt(text: &str) -> Value {
        json!({"type": "user", "timestamp": stamp(100), "message": {"role": "user", "content": text}})
    }

    fn said(text: &str) -> Value {
        json!({"type": "assistant", "timestamp": stamp(90),
            "message": {"content": [{"type": "text", "text": text}]}})
    }

    fn thought() -> Value {
        json!({"type": "assistant", "timestamp": stamp(90),
            "message": {"content": [{"type": "thinking", "thinking": "hmm", "signature": "x"}]}})
    }

    fn tool(id: &str, name: &str, input: Value, ago: i64) -> Value {
        json!({"type": "assistant", "timestamp": stamp(ago), "message": {"content": [
            {"type": "tool_use", "id": id, "name": name, "input": input}]}})
    }

    fn result(id: &str) -> Value {
        json!({"type": "user", "timestamp": stamp(5), "message": {"content": [
            {"type": "tool_result", "tool_use_id": id, "content": "ok \"type\":\"assistant\""}]}})
    }

    fn bash(id: &str, command: &str) -> Value {
        tool(
            id,
            "Bash",
            json!({"command": command, "description": "x"}),
            3,
        )
    }

    fn write(dir: &Path, lines: &[Value]) -> PathBuf {
        let path = dir.join("s.jsonl");
        let text: String = lines.iter().map(|l| format!("{l}\n")).collect();
        fs::write(&path, text).unwrap();
        path
    }

    fn pending_in(lines: &[Value]) -> Option<Call> {
        let dir = tempfile::tempdir().unwrap();
        pending(Provider::Claude, &write(dir.path(), lines), NOW)
    }

    fn ending_of(lines: &[Value]) -> Ending {
        let dir = tempfile::tempdir().unwrap();
        ending(Provider::Claude, &write(dir.path(), lines))
    }

    fn run(what: &str) -> Call {
        Call {
            tool: Tool::Run,
            what: what.into(),
        }
    }

    #[test]
    fn a_command_waiting_for_permission_is_quoted() {
        let lines = [
            prompt("push it"),
            said("Pushing."),
            bash("t1", "git push\n  --force origin main"),
        ];
        assert_eq!(
            pending_in(&lines),
            Some(run("git push --force origin main"))
        );
    }

    #[test]
    fn each_tool_that_asks_says_what_it_works_on() {
        let cases = [
            (
                "Edit",
                json!({"file_path": "/w/src/auth.rs"}),
                Tool::Edit,
                "/w/src/auth.rs",
            ),
            (
                "Write",
                json!({"file_path": "/w/new.rs"}),
                Tool::Write,
                "/w/new.rs",
            ),
            (
                "Read",
                json!({"file_path": "/etc/hosts"}),
                Tool::Read,
                "/etc/hosts",
            ),
            (
                "WebFetch",
                json!({"url": "https://example.com/a", "prompt": "p"}),
                Tool::Fetch,
                "https://example.com/a",
            ),
            (
                "WebSearch",
                json!({"query": "rust 1.95"}),
                Tool::Search,
                "rust 1.95",
            ),
            ("ExitPlanMode", json!({"plan": "1. do it"}), Tool::Plan, ""),
            (
                "mcp__db__query",
                json!({"sql": "drop"}),
                Tool::Other("mcp__db__query".into()),
                "",
            ),
            (
                "AskUserQuestion",
                json!({"questions": [{"question": "Postgres or SQLite?", "header": "DB",
                    "options": [{"label": "Postgres"}, {"label": "SQLite"}], "multiSelect": false}]}),
                Tool::Question,
                "Postgres or SQLite?",
            ),
        ];
        for (name, input, tool_kind, what) in cases {
            let lines = [prompt("go"), tool("t1", name, input, 2)];
            let want = Call {
                tool: tool_kind,
                what: what.into(),
            };
            assert_eq!(pending_in(&lines), Some(want), "{name}");
        }
    }

    #[test]
    fn several_questions_say_how_many_more() {
        let input = json!({"questions": [{"question": "Which db?"}, {"question": "Which port?"},
            {"question": "Docker?"}]});
        let lines = [prompt("go"), tool("t1", "AskUserQuestion", input, 2)];
        assert_eq!(
            pending_in(&lines).map(|c| c.what),
            Some("Which db? (and 2 more)".into())
        );
    }

    #[test]
    fn a_secret_in_a_command_is_masked() {
        let lines = [
            prompt("go"),
            bash("t1", "curl -H 'Authorization: Bearer abc123' x"),
        ];
        let call = pending_in(&lines).unwrap();
        assert!(!call.what.contains("abc123"), "{}", call.what);
        assert!(call.what.contains("[secret]"));
    }

    #[test]
    fn a_long_command_is_cut_short() {
        let long = format!("echo {}", "a".repeat(500));
        let call = pending_in(&[prompt("go"), bash("t1", &long)]).unwrap();
        assert!(call.what.ends_with('…'));
        assert_eq!(call.what.chars().count(), CHARS + 1);
    }

    #[test]
    fn anything_unclear_is_no_answer() {
        let open = |id: &str| bash(id, "cargo test");
        let cases: Vec<(&str, Vec<Value>)> = vec![
            (
                "nothing open",
                vec![prompt("go"), bash("t1", "ls"), result("t1")],
            ),
            (
                "two open at once",
                vec![prompt("go"), open("t1"), open("t2")],
            ),
            (
                "words after the call",
                vec![prompt("go"), open("t1"), said("Running it.")],
            ),
            (
                "a subagent",
                vec![prompt("go"), tool("t1", "Task", json!({"prompt": "x"}), 2)],
            ),
            (
                "a tool that never asks",
                vec![prompt("go"), tool("t1", "TodoWrite", json!({}), 2)],
            ),
            (
                "a call long ago",
                vec![
                    prompt("go"),
                    tool("t1", "Bash", json!({"command": "make"}), 600),
                ],
            ),
            (
                "a call with no command",
                vec![prompt("go"), tool("t1", "Bash", json!({}), 2)],
            ),
            (
                "a call with no time",
                vec![
                    prompt("go"),
                    json!({"type": "assistant", "message": {"content": [
                    {"type": "tool_use", "id": "t1", "name": "Bash", "input": {"command": "ls"}}]}}),
                ],
            ),
            (
                "a subagent's own call",
                vec![
                    prompt("go"),
                    json!({"type": "assistant", "isSidechain": true, "timestamp": stamp(2), "message": {"content": [
                    {"type": "tool_use", "id": "t9", "name": "Bash", "input": {"command": "rm -rf x"}}]}}),
                ],
            ),
            (
                "interrupted",
                vec![
                    prompt("go"),
                    open("t1"),
                    prompt("[Request interrupted by user for tool use]"),
                ],
            ),
            ("empty", vec![]),
        ];
        for (case, lines) in cases {
            assert_eq!(pending_in(&lines), None, "{case}");
        }
    }

    #[test]
    fn a_last_line_still_being_written_is_no_answer() {
        let dir = tempfile::tempdir().unwrap();
        let path = write(dir.path(), &[prompt("go"), bash("t1", "make")]);
        let mut text = fs::read_to_string(&path).unwrap();
        text.push_str(r#"{"type":"user","message":{"content":[{"type":"tool_res"#);
        fs::write(&path, text).unwrap();
        assert_eq!(pending(Provider::Claude, &path, NOW), None);
        assert_eq!(ending(Provider::Claude, &path), Ending::Unknown);
    }

    #[test]
    fn a_missing_file_and_codex_are_no_answer() {
        let dir = tempfile::tempdir().unwrap();
        let gone = dir.path().join("gone.jsonl");
        assert_eq!(pending(Provider::Claude, &gone, NOW), None);
        assert_eq!(ending(Provider::Claude, &gone), Ending::Unknown);
        let path = write(dir.path(), &[prompt("go"), bash("t1", "make")]);
        assert_eq!(pending(Provider::Codex, &path, NOW), None);
        assert_eq!(ending(Provider::Codex, &path), Ending::Unknown);
        assert_eq!(ending(Provider::Shell, &path), Ending::Unknown);
    }

    // One session's whole life, and how it reads when the transcript stops
    // after each of its records: a crash can come between any two.
    #[test]
    fn a_transcript_cut_at_every_record_reads_right() {
        use Ending::*;
        let lines = vec![
            json!({"type": "file-history-snapshot", "snapshot": {}}),
            prompt("fix the login bug"),
            json!({"type": "user", "isMeta": true, "message": {"content": "<system-reminder>r</system-reminder>"}}),
            thought(),
            said("Looking at auth.rs."),
            bash("t1", "cargo test login"),
            result("t1"),
            tool("t2", "Edit", json!({"file_path": "/w/src/auth.rs"}), 3),
            result("t2"),
            said("Fixed: the token was compared before trimming."),
            json!({"type": "system", "subtype": "turn_duration"}),
            prompt("now push it"),
            bash("t3", "git push"),
            result("t3"),
            prompt("[Request interrupted by user]"),
            prompt("<command-name>/exit</command-name>\n<command-message>exit</command-message>"),
            prompt("<local-command-stdout>Bye!</local-command-stdout>"),
        ];
        let want = [
            Unknown,
            CutOff(None),
            CutOff(None),
            CutOff(None),
            Finished,
            CutOff(Some(run("cargo test login"))),
            CutOff(None),
            CutOff(Some(Call {
                tool: Tool::Edit,
                what: "/w/src/auth.rs".into(),
            })),
            CutOff(None),
            Finished,
            Finished,
            CutOff(None),
            CutOff(Some(run("git push"))),
            CutOff(None),
            Finished,
            // A built-in command may or may not start a turn; /exit's own
            // output, next, says it didn't.
            Unknown,
            Finished,
        ];
        assert_eq!(lines.len(), want.len());
        for (n, want) in want.into_iter().enumerate() {
            assert_eq!(ending_of(&lines[..=n]), want, "after record {n}");
        }
    }

    #[test]
    fn a_question_or_a_plan_left_open_was_asked_not_cut_off() {
        let ask = tool(
            "t1",
            "AskUserQuestion",
            json!({"questions": [{"question": "Postgres or SQLite?"}]}),
            2,
        );
        assert!(
            matches!(ending_of(&[prompt("go"), ask]), Ending::Asked(c) if c.tool == Tool::Question)
        );
        let plan = tool("t1", "ExitPlanMode", json!({"plan": "1."}), 2);
        assert!(
            matches!(ending_of(&[prompt("go"), plan]), Ending::Asked(c) if c.tool == Tool::Plan)
        );
        // Answered, the turn goes on.
        let ask = tool("t1", "ExitPlanMode", json!({"plan": "1."}), 2);
        assert_eq!(
            ending_of(&[prompt("go"), ask, result("t1")]),
            Ending::CutOff(None)
        );
    }

    #[test]
    fn a_rejected_tool_that_stopped_the_turn_is_finished() {
        let lines = [
            prompt("go"),
            bash("t1", "rm -rf build"),
            json!({"type": "user", "message": {"content": [
                {"type": "tool_result", "tool_use_id": "t1", "is_error": true,
                    "content": "The user doesn't want to proceed with this tool use."},
                {"type": "text", "text": "[Request interrupted by user for tool use]"}]}}),
        ];
        assert_eq!(ending_of(&lines), Ending::Finished);
    }

    #[test]
    fn a_compaction_a_builtin_command_or_a_task_note_is_unknown() {
        let compact = json!({"type": "user", "isCompactSummary": true,
            "message": {"content": "This session is being continued"}});
        assert_eq!(ending_of(&[prompt("go"), compact]), Ending::Unknown);
        assert_eq!(
            ending_of(&[
                said("Done."),
                prompt("<command-name>/compact</command-name>")
            ]),
            Ending::Unknown
        );
        assert_eq!(
            ending_of(&[
                said("Done."),
                prompt("<task-notification>x</task-notification>")
            ]),
            Ending::Unknown
        );
    }

    #[test]
    fn a_pasted_image_alone_is_a_prompt() {
        let image = json!({"type": "user", "message": {"content": [
            {"type": "image", "source": {"type": "base64", "data": "AAAA"}}]}});
        assert_eq!(ending_of(&[said("Done."), image]), Ending::CutOff(None));
    }

    #[test]
    fn a_subagent_running_is_cut_off_but_never_quoted() {
        let lines = [
            prompt("go"),
            tool("t1", "Task", json!({"prompt": "look"}), 2),
        ];
        let subagent = Call {
            tool: Tool::Subagent,
            what: String::new(),
        };
        assert_eq!(ending_of(&lines), Ending::CutOff(Some(subagent)));
        assert_eq!(pending_in(&lines), None);
    }

    #[test]
    fn a_tabs_transcript_is_found_under_its_own_account_only() {
        let claude = tempfile::tempdir().unwrap();
        let id = "0b1c2d3e-4f50-6172-8394-a5b6c7d8e9f0";
        let project = claude.path().join("projects").join("-w");
        fs::create_dir_all(&project).unwrap();
        fs::write(project.join(format!("{id}.jsonl")), "").unwrap();
        let roots = Roots {
            claude: claude.path().to_path_buf(),
            codex: claude.path().join("no-codex"),
        };
        assert_eq!(
            transcript(&roots, Provider::Claude, id),
            Some(project.join(format!("{id}.jsonl")))
        );
        // A second account, whose folders don't have it, finds nothing.
        let other = tempfile::tempdir().unwrap();
        fs::create_dir_all(other.path().join("projects").join("-w")).unwrap();
        let other_roots = Roots {
            claude: other.path().to_path_buf(),
            codex: other.path().join("no-codex"),
        };
        assert_eq!(transcript(&other_roots, Provider::Claude, id), None);
        assert_eq!(
            transcript(&roots, Provider::Claude, "../../etc/passwd"),
            None
        );
        assert_eq!(transcript(&roots, Provider::Codex, id), None);
        assert_eq!(transcript(&roots, Provider::Shell, id), None);
    }

    #[test]
    fn only_the_tail_of_a_big_transcript_is_read() {
        let dir = tempfile::tempdir().unwrap();
        // An old turn, open, far before the tail; the end is a finished one.
        let mut lines = vec![prompt("old"), bash("t0", "sleep 1000")];
        let filler = said(&"x".repeat(1000));
        lines.extend((0..(TAIL / 1000 + 50)).map(|_| filler.clone()));
        lines.push(prompt("new"));
        lines.push(bash("t1", "make"));
        let path = write(dir.path(), &lines);
        assert!(fs::metadata(&path).unwrap().len() > TAIL);
        assert_eq!(pending(Provider::Claude, &path, NOW), Some(run("make")));
        // One record bigger than the tail leaves nothing to judge by.
        let huge = json!({"type": "user", "message": {"content": [
            {"type": "tool_result", "tool_use_id": "t1", "content": "y".repeat(TAIL as usize + 10)}]}});
        let path = write(dir.path(), &[prompt("go"), bash("t1", "make"), huge]);
        assert_eq!(ending(Provider::Claude, &path), Ending::Unknown);
    }
}
