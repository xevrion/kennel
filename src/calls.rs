//! Whether an agent is stuck in a loop: the same tool call, with the same
//! input, failing turn after turn with nothing else between. Read from the
//! end of the session's own transcript as it grows, read-only and in memory,
//! like share.rs. Only a hash of each call is kept, never what it ran.
//!
//! It is meant to be hard to set off, since a stop that was not needed costs
//! you a turn: any other call, any call that works, any call whose result it
//! can't read, a failure that says something else than the last one, a
//! call that sleeps (an agent waiting on purpose) and anything typed into
//! the session (by you, by claude itself, or the "interrupted" note an esc
//! leaves) starts the count again. Several calls in one turn count once. A
//! Claude subagent's calls are not looked at.

use std::collections::VecDeque;
use std::fs;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::Path;

use memchr::memmem;
use serde::Deserialize;
use serde_json::Value;

use crate::provider::Provider;
use crate::share::lines_from;

// The first read of a transcript starts this far from its end: a loop is
// in its last turns, and a long session can be hundreds of MB.
const TAIL: u64 = 512 * 1024;
// Calls sent and not yet answered, at most. Claude and Codex answer each
// call in the next record or two, so this only matters for a transcript
// written by something else.
const PENDING_KEPT: usize = 256;
// Fields of a call's input that only describe it: claude writes a new
// "description" for the same command each time it tries again.
const ASIDES: [&str; 2] = ["description", "justification"];

// A run of the same failing call: where in the file it began, which tells
// one run from the next, and in how many turns it failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Run {
    pub began: u64,
    pub calls: u32,
}

#[derive(Default)]
pub struct Calls {
    read_to: Option<u64>,
    // Calls waiting for their result.
    pending: VecDeque<Sent>,
    run: Option<Streak>,
    // Codex writes no id for a model's reply, so its calls are put in
    // turns here: calls sent with no output between are one turn.
    codex_turn: u64,
    codex_answered: bool,
}

#[derive(Default)]
struct Sent {
    id: String,
    // What the call was (fingerprint).
    call: u64,
    // The turn it was sent in: the message, for Codex a count.
    turn: String,
    // It sleeps first: an agent waiting on something on purpose.
    waits: bool,
}

struct Streak {
    // The call and what it said as it failed.
    call: u64,
    began: u64,
    turns: u32,
    turn: String,
}

impl Calls {
    // Reads what the transcript gained since the last read. A file that got
    // shorter was rewritten, and is read again from its end.
    pub fn read(&mut self, provider: Provider, path: &Path) {
        let len = fs::metadata(path).map_or(0, |m| m.len());
        if self.read_to.is_some_and(|at| at > len) {
            *self = Calls::default();
        }
        let from = self.read_to.unwrap_or(len.saturating_sub(TAIL));
        // A read that starts in the middle of a line sees the rest of it
        // as one line, which is not JSON and so is passed over.
        let mut at = from;
        let read_to = lines_from(path, from, |line| {
            match provider {
                Provider::Claude => self.claude_line(line, at),
                Provider::Codex => self.codex_line(line, at),
                Provider::Shell => {}
            }
            at += line.len() as u64;
        });
        self.read_to = Some(read_to.unwrap_or(from));
    }

    // The run going on now, once it has failed in this many turns.
    pub fn stuck(&self, turns: u32) -> Option<Run> {
        let run = self.run.as_ref().filter(|r| r.turns >= turns)?;
        Some(Run {
            began: run.began,
            calls: run.turns,
        })
    }

    fn sent(&mut self, id: String, name: &str, input: Option<&Value>, turn: String) {
        if self.pending.len() >= PENDING_KEPT {
            self.pending.pop_front();
        }
        self.pending.push_back(Sent {
            id,
            call: fingerprint(name, input),
            turn,
            waits: input.is_some_and(sleeps),
        });
    }

    // A call's result came in. One that failed adds to the run if it is
    // the same call, in a new turn, and said the same as it failed; it
    // starts a run otherwise. Anything else ends the run, as does a call
    // that slept first: polling something not ready yet fails the same way
    // each time, and is no loop.
    fn answered(&mut self, id: &str, failed: bool, result: Option<&Value>, at: u64) {
        let Some(index) = self.pending.iter().position(|sent| sent.id == id) else {
            self.run = None;
            return;
        };
        let sent = self.pending.remove(index).unwrap_or_default();
        if !failed || sent.waits {
            self.run = None;
            return;
        }
        let call = said(sent.call, result);
        let turn = sent.turn;
        match &mut self.run {
            Some(run) if run.call == call => {
                if run.turn != turn {
                    run.turns += 1;
                    run.turn = turn;
                }
            }
            _ => {
                self.run = Some(Streak {
                    call,
                    began: at,
                    turns: 1,
                    turn,
                })
            }
        }
    }

    fn claude_line(&mut self, line: &[u8], at: u64) {
        let worth = memmem::find(line, b"\"tool_use\"").is_some()
            || memmem::find(line, b"\"tool_result\"").is_some()
            || memmem::find(line, b"\"type\":\"user\"").is_some();
        if !worth {
            return;
        }
        let Ok(record) = serde_json::from_slice::<ClaudeLine>(line) else {
            return;
        };
        if record.is_sidechain {
            return;
        }
        let Some(message) = record.message else {
            return;
        };
        // A prompt's content is plain text; everything else is a list of
        // blocks.
        let blocks = match message.content {
            Some(list @ Value::Array(_)) => serde_json::from_value::<Vec<Block>>(list).ok(),
            _ => None,
        };
        match (record.kind.as_str(), blocks) {
            ("assistant", Some(blocks)) => {
                let turn = message.id.unwrap_or_default();
                for block in blocks {
                    if block.kind.as_deref() != Some("tool_use") {
                        continue;
                    }
                    let (Some(id), Some(name)) = (block.id, block.name) else {
                        continue;
                    };
                    self.sent(id, &name, block.input.as_ref(), turn.clone());
                }
            }
            ("user", Some(blocks)) => {
                let mut results = 0;
                for block in blocks {
                    if block.kind.as_deref() != Some("tool_result") {
                        continue;
                    }
                    results += 1;
                    let id = block.tool_use_id.unwrap_or_default();
                    let failed = block.is_error == Some(true);
                    self.answered(&id, failed, block.content.as_ref(), at);
                }
                // Text with no result: something typed into the session.
                if results == 0 {
                    self.run = None;
                }
            }
            ("user", _) => self.run = None,
            _ => {}
        }
    }

    fn codex_line(&mut self, line: &[u8], at: u64) {
        let item = memmem::find(line, b"\"response_item\"").is_some();
        if !item && memmem::find(line, b"\"turn_aborted\"").is_none() {
            return;
        }
        let Ok(record) = serde_json::from_slice::<CodexLine>(line) else {
            return;
        };
        let Some(p) = record.payload else {
            return;
        };
        // esc in codex writes this, not a message of its own.
        if record.kind == "event_msg" && p.kind.as_deref() == Some("turn_aborted") {
            self.run = None;
            return;
        }
        if record.kind != "response_item" {
            return;
        }
        match p.kind.as_deref() {
            Some("function_call") => {
                if p.encrypted_function_args
                    .is_some_and(|args| !args.is_empty())
                {
                    self.run = None;
                    return;
                }
                let (Some(id), Some(name)) = (p.call_id, p.name) else {
                    return;
                };
                let args = p.arguments.unwrap_or_default();
                let input = serde_json::from_str::<Value>(&args).unwrap_or(Value::String(args));
                let turn = self.codex_turn();
                self.sent(id, &name, Some(&input), turn);
            }
            Some("custom_tool_call") => {
                let (Some(id), Some(name)) = (p.call_id, p.name) else {
                    return;
                };
                let turn = self.codex_turn();
                self.sent(id, &name, p.input.as_ref(), turn);
            }
            Some("function_call_output" | "custom_tool_call_output") => {
                self.codex_answered = true;
                let id = p.call_id.unwrap_or_default();
                let output = p.output.as_ref();
                let failed = output.is_some_and(codex_failed);
                self.answered(&id, failed, output, at);
            }
            Some("message") if p.role.as_deref() == Some("user") => {
                self.codex_answered = true;
                self.run = None;
            }
            _ => {}
        }
    }

    // The turn a Codex call is in: a new one once an output or a message
    // came after the last call.
    fn codex_turn(&mut self) -> String {
        if std::mem::take(&mut self.codex_answered) {
            self.codex_turn += 1;
        }
        self.codex_turn.to_string()
    }
}

// The call together with what it said as it failed, with every digit left
// out: a loop prints the same error each time, but with a new duration or
// time in it ("finished in 0.31s", "Wall time: 3.1 seconds"), while
// something being waited on says something new as it gets along.
fn said(call: u64, result: Option<&Value>) -> u64 {
    let mut hasher = DefaultHasher::new();
    call.hash(&mut hasher);
    let text = match result {
        Some(Value::String(text)) => text.clone(),
        Some(other) => other.to_string(),
        None => String::new(),
    };
    for line in text.lines().filter(|l| !l.starts_with("Chunk ID:")) {
        line.chars()
            .filter(|c| !c.is_ascii_digit())
            .for_each(|c| c.hash(&mut hasher));
        b'\n'.hash(&mut hasher);
    }
    hasher.finish()
}

// Whether a call sleeps, in any string of its input: `sleep 30 && gh pr
// checks`, `["bash", "-lc", "sleep 5; curl ..."]`. An agent that sleeps
// before a try is waiting on purpose.
fn sleeps(input: &Value) -> bool {
    match input {
        Value::String(text) => text
            .split(|c: char| !c.is_ascii_alphanumeric())
            .any(|w| w == "sleep"),
        Value::Array(items) => items.iter().any(sleeps),
        Value::Object(fields) => fields
            .iter()
            .filter(|(k, _)| !ASIDES.contains(&k.as_str()))
            .any(|(_, v)| sleeps(v)),
        _ => false,
    }
}

// What a call was: its tool and its input, with object keys in order and
// the fields that only describe it left out.
fn fingerprint(name: &str, input: Option<&Value>) -> u64 {
    let mut hasher = DefaultHasher::new();
    name.hash(&mut hasher);
    match input {
        Some(Value::Object(fields)) => {
            let mut keys: Vec<&String> = fields
                .keys()
                .filter(|k| !ASIDES.contains(&k.as_str()))
                .collect();
            keys.sort();
            for key in keys {
                key.hash(&mut hasher);
                feed(&fields[key], &mut hasher);
            }
        }
        Some(other) => feed(other, &mut hasher),
        None => {}
    }
    hasher.finish()
}

fn feed(value: &Value, hasher: &mut DefaultHasher) {
    match value {
        Value::Object(fields) => {
            let mut keys: Vec<&String> = fields.keys().collect();
            keys.sort();
            b'{'.hash(hasher);
            for key in keys {
                key.hash(hasher);
                feed(&fields[key], hasher);
            }
        }
        Value::Array(items) => {
            b'['.hash(hasher);
            items.len().hash(hasher);
            for item in items {
                feed(item, hasher);
            }
        }
        other => other.to_string().hash(hasher),
    }
}

// Whether a Codex tool's output says it failed: an exit code other than 0,
// in the JSON older versions write or the text newer ones do. Output that
// says neither counts as working, which ends a run.
fn codex_failed(output: &Value) -> bool {
    let exit_code = |v: &Value| v.get("metadata")?.get("exit_code")?.as_i64();
    let text = match output {
        Value::String(text) => text,
        Value::Object(_) => return exit_code(output).is_some_and(|c| c != 0),
        _ => return false,
    };
    if let Ok(v) = serde_json::from_str::<Value>(text)
        && v.is_object()
    {
        return exit_code(&v).is_some_and(|c| c != 0);
    }
    text.lines()
        .take(6)
        .find_map(|line| {
            let code = line
                .strip_prefix("Exit code: ")
                .or_else(|| line.strip_prefix("Process exited with code "))?;
            code.trim().parse::<i64>().ok()
        })
        .is_some_and(|c| c != 0)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ClaudeLine {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    is_sidechain: bool,
    message: Option<ClaudeMessage>,
}

#[derive(Deserialize)]
struct ClaudeMessage {
    id: Option<String>,
    content: Option<Value>,
}

#[derive(Deserialize)]
struct Block {
    #[serde(rename = "type")]
    kind: Option<String>,
    id: Option<String>,
    name: Option<String>,
    input: Option<Value>,
    tool_use_id: Option<String>,
    content: Option<Value>,
    is_error: Option<bool>,
}

#[derive(Deserialize)]
struct CodexLine {
    #[serde(rename = "type")]
    kind: String,
    payload: Option<CodexPayload>,
}

#[derive(Deserialize)]
struct CodexPayload {
    #[serde(rename = "type")]
    kind: Option<String>,
    name: Option<String>,
    arguments: Option<String>,
    input: Option<Value>,
    call_id: Option<String>,
    output: Option<Value>,
    role: Option<String>,
    // The arguments codex sent encrypted (a message to one of its agents):
    // a call kennel can't read.
    encrypted_function_args: Option<Vec<String>>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::io::Write;

    const LOOP: u32 = 8;
    // What a failing call says, the same each time.
    const FAILED: &str = "Exit code 1\nerror[E0425]: cannot find value `x`";

    // A Claude transcript written a record at a time, as claude does.
    struct Claude {
        file: tempfile::NamedTempFile,
        turn: u32,
        call: u32,
    }

    impl Claude {
        fn new() -> Claude {
            Claude {
                file: tempfile::NamedTempFile::new().unwrap(),
                turn: 0,
                call: 0,
            }
        }

        fn write(&mut self, record: Value) {
            writeln!(self.file, "{record}").unwrap();
        }

        // One assistant turn that makes these calls, each answered with
        // whether it failed.
        fn turn(&mut self, calls: &[(&str, Value, bool)]) {
            self.turn += 1;
            let msg = format!("msg_{}", self.turn);
            self.write(json!({"type": "assistant", "isSidechain": false,
                "message": {"id": msg, "role": "assistant",
                    "content": [{"type": "text", "text": "Let me try that."}]}}));
            let mut ids = Vec::new();
            // Claude writes each block of a message on a line of its own.
            for (name, input, _) in calls {
                self.call += 1;
                let id = format!("toolu_{}", self.call);
                self.write(json!({"type": "assistant", "isSidechain": false,
                    "message": {"id": msg, "role": "assistant",
                        "content": [{"type": "tool_use", "id": id, "name": name, "input": input}]}}));
                ids.push(id);
            }
            for (id, (_, _, failed)) in ids.iter().zip(calls) {
                let text = if *failed { FAILED } else { "ok" };
                self.write(json!({"type": "user", "isSidechain": false,
                    "message": {"role": "user", "content": [
                        {"type": "tool_result", "tool_use_id": id, "content": text, "is_error": failed}]},
                    "toolUseResult": {"stdout": "", "stderr": text}}));
            }
        }

        fn bash(&mut self, command: &str, description: &str, failed: bool) {
            let input = json!({"command": command, "description": description});
            self.turn(&[("Bash", input, failed)]);
        }

        fn prompt(&mut self, text: &str) {
            self.write(json!({"type": "user", "message": {"role": "user", "content": text}}));
        }

        fn stuck(&self, calls: &mut Calls) -> Option<Run> {
            calls.read(Provider::Claude, self.file.path());
            calls.stuck(LOOP)
        }
    }

    #[test]
    fn the_same_failing_command_eight_turns_running_is_a_loop() {
        let mut t = Claude::new();
        let mut calls = Calls::default();
        // A new description each time, as claude writes them.
        let says = [
            "Run the tests",
            "Run the tests again",
            "Retry the tests",
            "Run tests",
            "Try the tests once more",
            "Run the test suite",
            "Run the tests again to check",
        ];
        for say in says {
            t.bash("cargo test", say, true);
            assert_eq!(t.stuck(&mut calls), None);
        }
        t.bash("cargo test", "Run the tests one more time", true);
        let run = t.stuck(&mut calls).expect("eight failures in a row");
        assert_eq!(run.calls, 8);
        // It stays the same run as it goes on.
        t.bash("cargo test", "Again", true);
        let later = t.stuck(&mut calls).unwrap();
        assert_eq!((later.began, later.calls), (run.began, 9));
    }

    #[test]
    fn fixing_the_code_between_failing_runs_is_not_a_loop() {
        let mut t = Claude::new();
        let mut calls = Calls::default();
        for i in 0..20 {
            t.bash("cargo test", "Run the tests", true);
            let edit = json!({"file_path": "/p/src/lib.rs", "old_string": format!("v{i}"),
                "new_string": format!("v{}", i + 1)});
            t.turn(&[("Edit", edit, false)]);
            assert_eq!(t.stuck(&mut calls), None);
        }
        // A failed edit between the tries is another call, and ends the run
        // too.
        for _ in 0..20 {
            t.bash("cargo test", "Run the tests", true);
            let edit = json!({"file_path": "/p/src/lib.rs", "old_string": "x", "new_string": "y"});
            t.turn(&[("Edit", edit, true)]);
        }
        assert_eq!(t.stuck(&mut calls), None);
    }

    #[test]
    fn polling_a_command_that_works_is_not_a_loop() {
        let mut t = Claude::new();
        let mut calls = Calls::default();
        for _ in 0..40 {
            t.bash("gh run view 123 --json status", "Check the CI run", false);
        }
        assert_eq!(t.stuck(&mut calls), None);
        // Nor waiting on a server that answers now and then.
        for i in 0..40 {
            t.bash("curl -sf localhost:3000/health", "Is it up", i % 5 != 0);
        }
        assert_eq!(t.stuck(&mut calls), None);
    }

    // One assistant turn whose single call fails saying `text`.
    fn failing(t: &mut Claude, input: Value, text: &str) {
        t.turn += 1;
        t.call += 1;
        let (msg, id) = (format!("msg_{}", t.turn), format!("toolu_{}", t.call));
        t.write(json!({"type": "assistant", "message": {"id": msg,
            "content": [{"type": "tool_use", "id": id, "name": "Bash", "input": input}]}}));
        t.write(json!({"type": "user", "message": {"content": [
            {"type": "tool_result", "tool_use_id": id, "content": text, "is_error": true}]}}));
    }

    #[test]
    fn polling_something_not_ready_yet_is_not_a_loop() {
        let mut t = Claude::new();
        let mut calls = Calls::default();
        // Waiting on CI that stays pending, and fails the same way each
        // time: it sleeps first, so it waits on purpose.
        for _ in 0..20 {
            let input =
                json!({"command": "sleep 60 && gh pr checks 123", "description": "Wait for CI"});
            failing(
                &mut t,
                input,
                "Exit code 8\nbuild\tpending\t0\thttps://ci/1",
            );
        }
        assert_eq!(t.stuck(&mut calls), None);
        // Waiting on a server that says how far along its build is.
        let steps = [
            "resolving",
            "downloading",
            "compiling",
            "bundling",
            "minifying",
        ];
        for i in 0..20 {
            let input = json!({"command": "curl -s localhost:3000/health"});
            let text = format!(
                "Exit code 22\n{{\"status\":\"{}\"}}",
                steps[i % steps.len()]
            );
            failing(&mut t, input, &text);
        }
        assert_eq!(t.stuck(&mut calls), None);
    }

    #[test]
    fn a_failure_that_differs_only_in_its_timings_is_still_the_same() {
        let mut t = Claude::new();
        let mut calls = Calls::default();
        for i in 0..8 {
            let text = format!(
                "Exit code 101\ntest parse ... FAILED\ntest result: FAILED. 0 passed; 1 failed; finished in 0.{i}3s"
            );
            failing(&mut t, json!({"command": "cargo test parse"}), &text);
        }
        assert_eq!(t.stuck(&mut calls).map(|r| r.calls), Some(8));
        // A new error from the same command starts a new count.
        failing(
            &mut t,
            json!({"command": "cargo test parse"}),
            "Exit code 101\nerror[E0308]: mismatched types",
        );
        assert_eq!(t.stuck(&mut calls), None);
        assert!(calls.stuck(1).is_some());
    }

    #[test]
    fn a_call_that_sleeps_is_told_in_any_of_its_strings() {
        assert!(sleeps(&json!({"command": "sleep 30 && gh run view"})));
        assert!(sleeps(
            &json!({"command": ["bash", "-lc", "sleep 5; curl -sf x"]})
        ));
        assert!(sleeps(&json!("python -c 'import time; time.sleep(2)'")));
        assert!(!sleeps(&json!({"command": "cargo test sleepy_tabs"})));
        assert!(!sleeps(
            &json!({"command": "make", "description": "Sleep on it, then build"})
        ));
        assert!(!sleeps(&json!({"timeout": 60})));
    }

    #[test]
    fn a_command_changed_each_try_is_not_a_loop() {
        let mut t = Claude::new();
        let mut calls = Calls::default();
        for i in 0..20 {
            t.bash(
                &format!("cargo test parse -- --test-threads={i}"),
                "Run it",
                true,
            );
        }
        assert_eq!(t.stuck(&mut calls), None);
        // A different timeout is a different try too.
        for i in 0..20 {
            let input = json!({"command": "npm test", "timeout": 60_000 + i});
            t.turn(&[("Bash", input, true)]);
        }
        assert_eq!(t.stuck(&mut calls), None);
    }

    #[test]
    fn anything_typed_into_the_session_starts_the_count_again() {
        let mut t = Claude::new();
        let mut calls = Calls::default();
        for _ in 0..7 {
            t.bash("make", "Build", true);
        }
        t.prompt("try with the debug flag off");
        for _ in 0..7 {
            t.bash("make", "Build", true);
        }
        assert_eq!(t.stuck(&mut calls), None);
        // The note an esc leaves is typed into the session as text, so a
        // stopped loop starts over once it is let go.
        t.write(json!({"type": "user", "message": {"role": "user",
            "content": [{"type": "text", "text": "[Request interrupted by user for tool use]"}]}}));
        for _ in 0..7 {
            t.bash("make", "Build", true);
        }
        assert_eq!(t.stuck(&mut calls), None);
        t.bash("make", "Build", true);
        assert_eq!(t.stuck(&mut calls).map(|r| r.calls), Some(8));
    }

    #[test]
    fn calls_made_together_in_one_turn_count_once() {
        let mut t = Claude::new();
        let mut calls = Calls::default();
        let same = || ("Bash", json!({"command": "pytest"}), true);
        t.turn(&[
            same(),
            same(),
            same(),
            same(),
            same(),
            same(),
            same(),
            same(),
        ]);
        assert_eq!(t.stuck(&mut calls), None);
        // Two different calls a turn, both failing every time, are not the
        // same call in a row.
        for _ in 0..20 {
            t.turn(&[same(), ("Bash", json!({"command": "ruff check"}), true)]);
        }
        assert_eq!(t.stuck(&mut calls), None);
    }

    #[test]
    fn the_order_of_an_inputs_fields_does_not_make_it_another_call() {
        let a = json!({"command": "ls", "timeout": 5});
        let b: Value = serde_json::from_str(r#"{"timeout": 5, "command": "ls"}"#).unwrap();
        assert_eq!(fingerprint("Bash", Some(&a)), fingerprint("Bash", Some(&b)));
        assert_ne!(fingerprint("Bash", Some(&a)), fingerprint("Read", Some(&a)));
        let deeper = json!({"edits": [{"old": "a", "new": "b"}]});
        let swapped: Value =
            serde_json::from_str(r#"{"edits": [{"new": "b", "old": "a"}]}"#).unwrap();
        assert_eq!(
            fingerprint("MultiEdit", Some(&deeper)),
            fingerprint("MultiEdit", Some(&swapped))
        );
        let other = json!({"edits": [{"old": "a", "new": "c"}]});
        assert_ne!(
            fingerprint("MultiEdit", Some(&deeper)),
            fingerprint("MultiEdit", Some(&other))
        );
    }

    #[test]
    fn a_subagents_calls_neither_count_nor_end_the_run() {
        let mut t = Claude::new();
        let mut calls = Calls::default();
        for i in 0..8 {
            t.bash("cargo build", "Build", true);
            // An older claude wrote its subagents into the same file.
            t.write(json!({"type": "assistant", "isSidechain": true,
                "message": {"id": format!("side_{i}"), "content": [
                    {"type": "tool_use", "id": format!("side_t{i}"), "name": "Grep", "input": {"pattern": "x"}}]}}));
            t.write(json!({"type": "user", "isSidechain": true,
                "message": {"content": [{"type": "tool_result", "tool_use_id": format!("side_t{i}"), "content": "ok"}]}}));
            t.write(json!({"type": "user", "isSidechain": true,
                "message": {"content": "search for x"}}));
        }
        assert_eq!(t.stuck(&mut calls).map(|r| r.calls), Some(8));
    }

    #[test]
    fn a_loop_is_found_as_the_file_grows_and_a_half_written_line_waits() {
        let mut t = Claude::new();
        let mut calls = Calls::default();
        for _ in 0..4 {
            t.bash("go test ./...", "Test", true);
        }
        assert_eq!(t.stuck(&mut calls), None);
        for _ in 0..3 {
            t.bash("go test ./...", "Test", true);
        }
        // The eighth call and the first half of its result.
        t.turn(&[]);
        t.write(json!({"type": "assistant", "message": {"id": "msg_last",
            "content": [{"type": "tool_use", "id": "toolu_last", "name": "Bash",
                "input": {"command": "go test ./..."}}]}}));
        let result = json!({"type": "user", "message": {"content": [
            {"type": "tool_result", "tool_use_id": "toolu_last", "content": FAILED, "is_error": true}]}})
        .to_string();
        let (head, rest) = result.split_at(result.len() / 2);
        write!(t.file, "{head}").unwrap();
        assert_eq!(t.stuck(&mut calls), None);
        writeln!(t.file, "{rest}").unwrap();
        assert_eq!(t.stuck(&mut calls).map(|r| r.calls), Some(8));
    }

    // A megabyte and more of the agent talking, which neither counts nor
    // ends a run.
    fn chatter(t: &mut Claude) {
        let big = "x".repeat(4096);
        for i in 0..300 {
            t.write(
                json!({"type": "assistant", "message": {"id": format!("chat_{i}"),
                "content": [{"type": "text", "text": big}]}}),
            );
        }
    }

    #[test]
    fn only_the_end_of_a_long_session_is_read() {
        let mut t = Claude::new();
        let mut along = Calls::default();
        for _ in 0..8 {
            t.bash("npm run build", "Build", true);
        }
        assert!(t.stuck(&mut along).is_some());
        chatter(&mut t);
        // Read as it was written, the run is known; read for the first time
        // now, only the end is, and there is none in it.
        assert_eq!(t.stuck(&mut along).map(|r| r.calls), Some(8));
        assert_eq!(t.stuck(&mut Calls::default()), None);
        // A call sent before where the read starts and answered after it
        // can't be told apart from another call, so it ends the run.
        let mut t = Claude::new();
        t.write(json!({"type": "assistant", "message": {"id": "early",
            "content": [{"type": "tool_use", "id": "toolu_early", "name": "Bash",
                "input": {"command": "npm run build"}}]}}));
        chatter(&mut t);
        t.write(json!({"type": "user", "message": {"content": [
            {"type": "tool_result", "tool_use_id": "toolu_early", "content": "x", "is_error": true}]}}));
        for _ in 0..7 {
            t.bash("npm run build", "Build", true);
        }
        assert_eq!(t.stuck(&mut Calls::default()), None);
    }

    #[test]
    fn a_rewritten_transcript_is_read_again() {
        use std::io::Seek;
        let mut t = Claude::new();
        let mut calls = Calls::default();
        for _ in 0..8 {
            t.bash("make", "Build", true);
        }
        assert!(t.stuck(&mut calls).is_some());
        t.file.as_file().set_len(0).unwrap();
        t.file.as_file_mut().rewind().unwrap();
        for _ in 0..3 {
            t.bash("make", "Build", true);
        }
        assert_eq!(t.stuck(&mut calls), None);
    }

    // A Codex rollout: a shell call and its output, at one time per turn.
    fn codex(file: &mut tempfile::NamedTempFile, n: u32, command: &str, output: Value) {
        let at = format!("2026-11-15T10:{:02}:{:02}.000Z", n / 60, n % 60);
        let id = format!("call_{n}");
        let args = json!({"command": ["bash", "-lc", command], "workdir": "/p"}).to_string();
        let lines = [
            json!({"timestamp": at, "type": "response_item", "payload": {"type": "reasoning", "summary": []}}),
            json!({"timestamp": at, "type": "response_item",
                "payload": {"type": "function_call", "name": "shell", "arguments": args, "call_id": id}}),
            json!({"timestamp": at, "type": "event_msg", "payload": {"type": "token_count"}}),
            json!({"timestamp": at, "type": "response_item",
                "payload": {"type": "function_call_output", "call_id": id, "output": output}}),
        ];
        for line in lines {
            writeln!(file, "{line}").unwrap();
        }
    }

    #[test]
    fn a_codex_command_failing_eight_turns_running_is_a_loop() {
        let mut file = tempfile::NamedTempFile::new().unwrap();
        let mut calls = Calls::default();
        // Each try takes its own time, which doesn't make it another failure.
        let failed = |n: u32| {
            let output = json!({"output": "error: no such file",
                "metadata": {"exit_code": 1, "duration_seconds": f64::from(n) / 10.}});
            Value::String(output.to_string())
        };
        for n in 0..7 {
            codex(&mut file, n, "cargo build", failed(n));
        }
        calls.read(Provider::Codex, file.path());
        assert_eq!(calls.stuck(LOOP), None);
        codex(&mut file, 7, "cargo build", failed(7));
        calls.read(Provider::Codex, file.path());
        assert_eq!(calls.stuck(LOOP).map(|r| r.calls), Some(8));
        // Newer versions say it in text.
        let mut file = tempfile::NamedTempFile::new().unwrap();
        let mut calls = Calls::default();
        for n in 0..8 {
            let text = format!(
                "Chunk ID: {n:x}a\nExit code: 101\nWall time: 3.{n} seconds\nOutput:\nerror: could not compile"
            );
            codex(&mut file, n, "cargo build", Value::String(text));
        }
        calls.read(Provider::Codex, file.path());
        assert_eq!(calls.stuck(LOOP).map(|r| r.calls), Some(8));
    }

    // A message codex sends one of its agents encrypted, between the tries,
    // is a call kennel can't read, and so is its encrypted answer: either
    // starts the count again, never adds to it.
    #[test]
    fn codexs_encrypted_agent_messages_start_the_count_again() {
        let mut file = tempfile::NamedTempFile::new().unwrap();
        let failed =
            |n: u32| Value::String(format!("Exit code: 1\nWall time: 0.{n}s\nOutput:\nnope"));
        for n in 0..7 {
            codex(&mut file, n, "make", failed(n));
        }
        let at = "2026-11-15T10:00:07.500Z";
        let args = json!({"task_name": "fixer", "message": crate::text::tests::FERNET}).to_string();
        let lines = [
            json!({"timestamp": at, "type": "response_item", "payload": {"type": "function_call",
                "name": "spawn_agent", "namespace": "collaboration", "arguments": args,
                "encrypted_function_args": ["message"], "call_id": "spawn"}}),
            json!({"timestamp": at, "type": "response_item", "payload": {"type": "function_call_output",
                "call_id": "spawn", "output": [{"type": "encrypted_content",
                    "encrypted_content": crate::text::tests::FERNET}]}}),
        ];
        for line in lines {
            writeln!(file, "{line}").unwrap();
        }
        for n in 8..15 {
            codex(&mut file, n, "make", failed(n));
        }
        let mut calls = Calls::default();
        calls.read(Provider::Codex, file.path());
        assert_eq!(calls.stuck(LOOP), None);
        codex(&mut file, 15, "make", failed(15));
        calls.read(Provider::Codex, file.path());
        assert_eq!(calls.stuck(LOOP).map(|r| r.calls), Some(8));
    }

    #[test]
    fn identical_codex_calls_made_together_count_once() {
        let mut file = tempfile::NamedTempFile::new().unwrap();
        let failed = Value::String("Exit code: 1\nOutput:\nnope".into());
        let args = json!({"command": ["bash", "-lc", "make"]}).to_string();
        // Eight calls in one reply, each with its own time, then their
        // outputs.
        for n in 0..8 {
            let call = json!({"timestamp": format!("2026-11-15T10:00:0{n}.000Z"), "type": "response_item",
                "payload": {"type": "function_call", "name": "shell", "arguments": args, "call_id": format!("p{n}")}});
            writeln!(file, "{call}").unwrap();
        }
        for n in 0..8 {
            let out = json!({"type": "response_item",
                "payload": {"type": "function_call_output", "call_id": format!("p{n}"), "output": failed}});
            writeln!(file, "{out}").unwrap();
        }
        let mut calls = Calls::default();
        calls.read(Provider::Codex, file.path());
        assert_eq!(calls.stuck(1).map(|r| r.calls), Some(1));
    }

    #[test]
    fn esc_in_codex_starts_the_count_again() {
        let mut file = tempfile::NamedTempFile::new().unwrap();
        let failed = Value::String("Exit code: 2\nOutput:\nnope".into());
        for n in 0..7 {
            codex(&mut file, n, "make", failed.clone());
        }
        let aborted = json!({"timestamp": "2026-11-15T10:59:00.000Z", "type": "event_msg",
            "payload": {"type": "turn_aborted", "reason": "interrupted"}});
        writeln!(file, "{aborted}").unwrap();
        for n in 7..14 {
            codex(&mut file, n, "make", failed.clone());
        }
        let mut calls = Calls::default();
        calls.read(Provider::Codex, file.path());
        assert_eq!(calls.stuck(LOOP), None);
        codex(&mut file, 14, "make", failed);
        calls.read(Provider::Codex, file.path());
        assert_eq!(calls.stuck(LOOP).map(|r| r.calls), Some(8));
    }

    #[test]
    fn a_codex_command_that_works_or_says_nothing_of_its_exit_ends_the_run() {
        let mut file = tempfile::NamedTempFile::new().unwrap();
        let mut calls = Calls::default();
        let failed = Value::String("Process exited with code 2\nOutput:\nnope".into());
        let worked = json!({"output": "", "metadata": {"exit_code": 0}}).to_string();
        for n in 0..30 {
            let output = match n % 4 {
                3 => Value::String(worked.clone()),
                _ => failed.clone(),
            };
            codex(&mut file, n, "make", output);
        }
        for n in 30..60 {
            let output = match n % 5 {
                4 => Value::String("Success. Updated the following files".into()),
                _ => failed.clone(),
            };
            codex(&mut file, n, "make", output);
        }
        calls.read(Provider::Codex, file.path());
        assert_eq!(calls.stuck(LOOP), None);
        // Something you typed in between starts the count again too.
        for n in 60..67 {
            codex(&mut file, n, "make", failed.clone());
        }
        let you = json!({"timestamp": "2026-11-15T11:10:00.000Z", "type": "response_item",
            "payload": {"type": "message", "role": "user", "content": [{"type": "input_text", "text": "stop"}]}});
        writeln!(file, "{you}").unwrap();
        codex(&mut file, 68, "make", failed.clone());
        calls.read(Provider::Codex, file.path());
        assert_eq!(calls.stuck(LOOP), None);
    }

    #[test]
    fn codex_failures_are_read_from_its_exit_code_only() {
        let s = |text: &str| Value::String(text.into());
        assert!(codex_failed(&s(
            r#"{"output":"x","metadata":{"exit_code":1}}"#
        )));
        assert!(!codex_failed(&s(
            r#"{"output":"x","metadata":{"exit_code":0}}"#
        )));
        assert!(codex_failed(&json!({"metadata": {"exit_code": 127}})));
        assert!(codex_failed(&s("Exit code: 1\nOutput:\n")));
        assert!(!codex_failed(&s("Exit code: 0\nOutput:\n")));
        assert!(codex_failed(&s(
            "Chunk ID: 1\nWall time: 0 s\nProcess exited with code 3\n"
        )));
        // An error word in the output is not an exit code.
        assert!(!codex_failed(&s("error: failed to compile")));
        assert!(!codex_failed(&s(r#"{"output":"failed"}"#)));
        assert!(!codex_failed(&Value::Null));
    }
}
