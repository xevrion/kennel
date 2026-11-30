//! Every reader of Claude Code and Codex transcripts (sessions, edits,
//! share, facts, search, turn) on hand-written transcripts of many shapes, kept in
//! tests/fixtures/transcripts with @ROOT@ standing for the project folder.
//! A line in a shape kennel doesn't know is skipped, never read as something
//! it isn't, and nothing in a transcript can make a reader panic. CRLF line
//! ends and bytes that aren't UTF-8 are made here from the fixtures, since
//! git keeps them as LF text.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::SystemTime;

use crate::edits::{Cache, Confidence, Index};
use crate::facts;
use crate::formats;
use crate::handoff;
use crate::launch::Roots;
use crate::provider::Provider;
use crate::search::Doc;
use crate::sessions;
use crate::share::{self, Book, History, Tokens};
use crate::text::parse_iso;
use crate::turn::{self, Turn};

const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/transcripts");

const E: Confidence = Confidence::Exact;
const L: Confidence = Confidence::Likely;
const U: Confidence = Confidence::Unknown;

// A fake home with a project folder in it, `app`.
struct Home {
    home: tempfile::TempDir,
    root: PathBuf,
}

impl Home {
    fn new() -> Home {
        let home = tempfile::tempdir().unwrap();
        let root = home.path().join("app");
        fs::create_dir_all(&root).unwrap();
        Home { home, root }
    }

    fn roots(&self) -> Vec<Roots> {
        vec![Roots::home(self.home.path())]
    }

    // A fixture's bytes, in this home. The root goes in as JSON string text,
    // and twice over inside a string that holds JSON itself (`\"@ROOT@`, a
    // Codex call's arguments), which a `\` in a Windows path needs.
    fn fixture(&self, name: &str) -> Vec<u8> {
        let raw = fs::read(Path::new(FIXTURES).join(name)).unwrap();
        let once = json_text(&self.root.to_string_lossy());
        let twice = format!("\\\"{}", json_text(&once));
        let raw = replace(&raw, b"\\\"@ROOT@", twice.as_bytes());
        replace(&raw, b"@ROOT@", once.as_bytes())
    }

    fn claude_path(&self, id: &str) -> PathBuf {
        let project = self
            .home
            .path()
            .join(".claude/projects")
            .join(sessions::project_name(&self.root));
        fs::create_dir_all(&project).unwrap();
        project.join(format!("{id}.jsonl"))
    }

    fn claude(&self, id: &str, bytes: &[u8]) -> PathBuf {
        let path = self.claude_path(id);
        fs::write(&path, bytes).unwrap();
        path
    }

    fn codex(&self, id: &str, bytes: &[u8]) -> PathBuf {
        let day = self.home.path().join(".codex/sessions/2026/10/01");
        fs::create_dir_all(&day).unwrap();
        let path = day.join(format!("rollout-2026-10-01T10-00-00-{id}.jsonl"));
        fs::write(&path, bytes).unwrap();
        path
    }

    fn write(&self, rel: &str, text: &str) -> PathBuf {
        let path = self.root.join(rel);
        fs::write(&path, text).unwrap();
        path
    }

    fn index(&self, rel: &str, cache: &Cache) -> Index {
        Index::build(&self.roots(), &self.root.join(rel), cache)
    }

    // Who wrote each line of `rel`: the prompt before the edit, or "-".
    fn authors(&self, rel: &str) -> Vec<(String, Confidence)> {
        authors(&self.index(rel, &Cache::default()), &self.root.join(rel))
    }
}

fn authors(index: &Index, file: &Path) -> Vec<(String, Confidence)> {
    index
        .origins(file)
        .unwrap()
        .into_iter()
        .map(|o| {
            let who = o.edit.map_or("-".to_string(), |i| {
                index.prompt(&index.edits()[i]).unwrap_or("?").to_string()
            });
            (who, o.confidence)
        })
        .collect()
}

fn rows(rows: &[(&str, Confidence)]) -> Vec<(String, Confidence)> {
    rows.iter().map(|(w, c)| (w.to_string(), *c)).collect()
}

// `text` as it goes between the quotes of a JSON string.
fn json_text(text: &str) -> String {
    let quoted = serde_json::to_string(text).unwrap();
    quoted[1..quoted.len() - 1].to_string()
}

fn replace(bytes: &[u8], from: &[u8], to: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len());
    let mut rest = bytes;
    while let Some(at) = memchr::memmem::find(rest, from) {
        out.extend_from_slice(&rest[..at]);
        out.extend_from_slice(to);
        rest = &rest[at + from.len()..];
    }
    out.extend_from_slice(rest);
    out
}

fn crlf(bytes: &[u8]) -> Vec<u8> {
    replace(bytes, b"\n", b"\r\n")
}

// The lines up to and including line `n` (from 0), the last of them cut in
// half with no newline, as a transcript still being written ends; and the
// rest of that line.
fn cut_after(bytes: &[u8], n: usize) -> (Vec<u8>, Vec<u8>) {
    let ends: Vec<usize> = bytes
        .iter()
        .enumerate()
        .filter(|(_, b)| **b == b'\n')
        .map(|(i, _)| i)
        .collect();
    let start = if n == 0 { 0 } else { ends[n - 1] + 1 };
    let half = start + (ends[n] - start) / 2;
    (bytes[..half].to_vec(), bytes[half..=ends[n]].to_vec())
}

fn append(path: &Path, bytes: &[u8]) {
    use std::io::Write;
    let mut f = fs::File::options().append(true).open(path).unwrap();
    f.write_all(bytes).unwrap();
}

const APP: &str = "def main():\n    begin()\n    serve()\n    stop()\n";
const NOTEBOOK: &str = "{\n \"cells\": [\n  {\n   \"cell_type\": \"code\",\n   \"id\": \"cell-1\",\n   \"source\": [\n    \"print('hello from the notebook')\"\n   ]\n  }\n ]\n}\n";

fn app_rows() -> Vec<(String, Confidence)> {
    rows(&[
        ("write the app", E),
        ("rename start", E),
        ("add serve", E),
        ("write it again with a stop", E),
    ])
}

#[test]
fn every_claude_edit_tool_is_replayed_line_by_line() {
    let h = Home::new();
    h.claude("c1a0-0001", &h.fixture("claude/every-edit-tool.jsonl"));
    h.write("app.py", APP);
    let notebook = h.write("nb.ipynb", NOTEBOOK);
    assert_eq!(h.authors("app.py"), app_rows());

    let index = h.index("nb.ipynb", &Cache::default());
    assert_eq!(index.edits().len(), 5);
    // A notebook's cell is matched by its text inside the file's JSON: a
    // guess, never exact.
    let found = authors(&index, &notebook);
    assert_eq!(found[6], ("fill the notebook".to_string(), L));
    assert!(found.iter().all(|(_, c)| *c != E));
    let touched: Vec<PathBuf> = index.touched(0).into_iter().map(|t| t.rel).collect();
    assert_eq!(
        touched,
        [PathBuf::from("nb.ipynb"), PathBuf::from("app.py")]
    );
}

#[test]
fn crlf_line_ends_read_like_plain_ones() {
    let h = Home::new();
    h.claude(
        "c1a0-0001",
        &crlf(&h.fixture("claude/every-edit-tool.jsonl")),
    );
    h.codex("c3", &crlf(&h.fixture("codex/events.jsonl")));
    h.write("app.py", APP);
    h.write("items.txt", "one\nTWO\nTHREE\nfour\n");
    assert_eq!(h.authors("app.py"), app_rows());
    assert_eq!(h.authors("items.txt"), items_rows());
    // And the file asked about may have them too.
    h.write("app.py", &APP.replace('\n', "\r\n"));
    assert_eq!(h.authors("app.py"), app_rows());
}

#[test]
fn an_unknown_line_is_skipped_not_guessed() {
    let h = Home::new();
    // From a version kennel was checked on, so each odd line is skipped on
    // its own; from a newer one the session would be left unread.
    h.claude("c1a0-0002", &h.fixture("claude/unknown-lines.jsonl"));
    // The last line is a person's: the only call that wrote it used a tool
    // kennel doesn't know.
    h.write("lib.py", "limit = 200\nname = 'new name'\nsecret = 1\n");
    let index = h.index("lib.py", &Cache::default());
    // Content that isn't a list, a path that isn't a string, a call with no
    // id and a tool kennel doesn't know are left out; the third is to
    // other.py, at a line no file has.
    assert_eq!(index.edits().len(), 3);
    assert_eq!(
        authors(&index, &h.root.join("lib.py")),
        rows(&[("make the change", L), ("rename it", E), ("-", U)])
    );
}

#[test]
fn a_patch_in_a_shape_kennel_does_not_know_is_never_exact() {
    let h = Home::new();
    h.claude("c1a0-0002", &h.fixture("claude/unknown-lines.jsonl"));
    h.write("lib.py", "limit = 200\nname = 'old name'\n");
    // The edit's own text still finds its line, but only as a guess.
    assert_eq!(
        h.authors("lib.py"),
        rows(&[("make the change", L), ("-", U)])
    );
}

#[test]
fn a_failed_edit_counts_for_nothing_however_it_is_logged() {
    let h = Home::new();
    h.claude("c1a0-0003", &h.fixture("claude/failed-edits.jsonl"));
    h.write(
        "notes.txt",
        "a line nobody wrote here\nwritten by hand\nanother line the agent wanted\n",
    );
    let index = h.index("notes.txt", &Cache::default());
    assert!(index.edits().is_empty());
    assert_eq!(
        authors(&index, &h.root.join("notes.txt")),
        rows(&[("-", U), ("-", U), ("-", U)])
    );
}

#[test]
fn an_edit_you_changed_before_it_was_applied_is_never_exact() {
    let h = Home::new();
    h.claude("c1a0-0007", &h.fixture("claude/amended.jsonl"));
    h.write("config.toml", "name = \"api\"\ntimeout = 90\nretries = 5\n");
    // The agent sent `timeout = 30` and `retries = 5`; you made it 90. A
    // line it sent may still have been yours, so it is only likely, and
    // the one you wrote is not the agent's at all.
    assert_eq!(
        h.authors("config.toml"),
        rows(&[("-", U), ("-", U), ("set the timeout", L)])
    );
}

fn sidechain_home() -> Home {
    let h = Home::new();
    let main = h.claude(
        "c1a0-0004",
        &h.fixture("claude/sidechain-and-compaction.jsonl"),
    );
    let agent = main.with_extension("").join("subagents/agent-a1b2.jsonl");
    fs::create_dir_all(agent.parent().unwrap()).unwrap();
    fs::write(&agent, h.fixture("claude/subagent.jsonl")).unwrap();
    h.write(
        "parse.py",
        "def split_words(text):\n    return text.split()\n",
    );
    h.write(
        "test_parse.py",
        "def test_parse():\n    assert parse('a b') == ['a', 'b']\n",
    );
    h.write(
        "helpers.py",
        "def strip_all(words):\n    return [w.strip() for w in words]\n",
    );
    h
}

#[test]
fn a_sidechain_or_an_agents_edit_is_the_sessions_with_your_prompt() {
    let h = sidechain_home();
    assert_eq!(
        h.authors("parse.py"),
        rows(&[("now rename it", E), ("build the parser", E)])
    );
    // The prompt an agent was given is not one you typed.
    assert_eq!(
        h.authors("test_parse.py"),
        rows(&[("build the parser", E), ("build the parser", E)])
    );
    // What you said while the agent worked is not what it was asked.
    assert_eq!(
        h.authors("helpers.py"),
        rows(&[
            ("ask an agent for helpers", E),
            ("ask an agent for helpers", E)
        ])
    );
    let index = h.index("helpers.py", &Cache::default());
    assert_eq!(index.sessions().len(), 1);
    assert_eq!(index.sessions()[0].transcripts, 2);
}

#[test]
fn a_compaction_summary_is_not_a_prompt() {
    let h = sidechain_home();
    let found = sessions::scan(&h.roots());
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].title, "build the parser");
    let stop = AtomicBool::new(false);
    let f = facts::read(Provider::Claude, &found[0].path, &stop).unwrap();
    // The four you typed, not the agent's task or either summary.
    assert_eq!(f.turns, 4);
    assert_eq!(f.first.as_deref(), Some("build the parser"));
}

#[test]
fn a_truncated_last_line_is_left_for_later() {
    let h = Home::new();
    let text = h.fixture("claude/every-edit-tool.jsonl");
    // Cut in the middle of the second Write's result.
    let (head, rest) = cut_after(&text, 13);
    let path = h.claude("c1a0-0001", &head);
    h.write("app.py", APP);
    let cache = Cache::default();
    let index = h.index("app.py", &cache);
    let mut want = app_rows();
    want[3] = ("-".into(), U);
    assert_eq!(authors(&index, &h.root.join("app.py")), want);
    assert_eq!(sessions::scan(&h.roots())[0].title, "write the app");

    append(&path, &rest);
    let index = h.index("app.py", &cache);
    assert_eq!(authors(&index, &h.root.join("app.py")), app_rows());
    assert_eq!(cache.misses(), 2);
}

#[test]
fn bytes_that_are_not_utf8_skip_only_their_line() {
    let h = Home::new();
    let text = replace(
        &h.fixture("claude/bad-bytes.jsonl"),
        b"@BAD@",
        b"\xff\xfe\xc3",
    );
    let path = h.claude("c1a0-0006", &text);
    // The edit whose call and result hold the bad bytes is not read, so the
    // line it changed stays as the Write left it.
    h.write(
        "summary.md",
        "# What the log says\nThe server restarted twice.\n",
    );
    assert_eq!(
        h.authors("summary.md"),
        rows(&[("read the log", E), ("read the log", E)])
    );
    let found = sessions::scan(&h.roots());
    assert_eq!(found[0].title, "read the log");
    let stop = AtomicBool::new(false);
    let f = facts::read(Provider::Claude, &path, &stop).unwrap();
    assert_eq!(f.first.as_deref(), Some("read the log"));
    assert!(Doc::read(Provider::Claude, &path, &stop).is_some());
}

const CLI: &str = "import sys\n\ndef main():\n    log(sys.argv)\n";

#[test]
fn a_codex_patch_that_moves_a_file_blames_the_new_path() {
    let h = Home::new();
    h.codex("c1", &h.fixture("codex/custom-tool-call.jsonl"));
    h.write("cli.py", CLI);
    // What tool.py had goes on in cli.py, and the change the move made is
    // the move's.
    assert_eq!(
        h.authors("cli.py"),
        rows(&[
            ("add the tool", E),
            ("add the tool", E),
            ("add the tool", E),
            ("log instead, and call it cli.py", E),
        ])
    );
    let index = h.index("cli.py", &Cache::default());
    assert_eq!(index.touchers(&h.root.join("cli.py")), [0]);
    // The old path's last change is that it went away.
    let touched = index.touched(0);
    let tool = touched
        .iter()
        .find(|t| t.rel == Path::new("tool.py"))
        .unwrap();
    assert!(tool.hunks.is_empty());
}

#[test]
fn a_tool_that_only_holds_a_patch_wrote_nothing() {
    let h = Home::new();
    h.codex("c1", &h.fixture("codex/custom-tool-call.jsonl"));
    // A person wrote it, though another tool's input, a message and an
    // answer all hold a patch that adds it.
    h.write("memo.txt", "a memo nobody applied\n");
    assert_eq!(h.authors("memo.txt"), rows(&[("-", U)]));
}

#[test]
fn codex_patches_count_in_every_call_form_and_other_commands_do_not() {
    let h = Home::new();
    h.codex("c2", &h.fixture("codex/function-call.jsonl"));
    // sed changed the port after the last patch, which kennel can't see.
    h.write(
        "server.js",
        "const http = require('node:http');\nhttp.createServer(handle).listen(4000);\n",
    );
    h.write("README.md", "# The server\nRun it with node server.js.\n");
    let last = "run the tests, then use the node: prefix";
    assert_eq!(h.authors("server.js"), rows(&[(last, E), ("-", U)]));
    assert_eq!(h.authors("README.md"), rows(&[(last, E), (last, E)]));
    // The port before sed is the one patch's.
    h.write(
        "server.js",
        "const http = require('node:http');\nhttp.createServer(handle).listen(3000);\n",
    );
    assert_eq!(
        h.authors("server.js"),
        rows(&[(last, E), ("use port 3000", E)])
    );
}

fn items_rows() -> Vec<(String, Confidence)> {
    rows(&[
        ("make the list", E),
        ("fix two", E),
        ("shout three and call it items", E),
        // From an event kennel can't read: no one's, rather than a guess.
        ("-", U),
    ])
}

#[test]
fn codex_patch_events_in_either_shape_count_and_unknown_ones_do_not() {
    let h = Home::new();
    h.codex("c3", &h.fixture("codex/events.jsonl"));
    h.write("items.txt", "one\nTWO\nTHREE\nfour\n");
    assert_eq!(h.authors("items.txt"), items_rows());
}

#[test]
fn a_codex_rollout_in_a_format_kennel_does_not_know_is_not_a_session() {
    let h = Home::new();
    h.codex("c4", &h.fixture("codex/oldest-format.jsonl"));
    h.write("early.txt", "from an early codex\n");
    assert!(sessions::scan(&h.roots()).is_empty());
    assert_eq!(h.authors("early.txt"), rows(&[("-", U)]));
}

#[test]
fn sessions_are_found_with_their_titles_in_every_fixture() {
    let h = Home::new();
    for (id, name) in [
        ("c1a0-0001", "every-edit-tool"),
        ("c1a0-0002", "unknown-lines"),
        ("c1a0-0003", "failed-edits"),
        ("c1a0-0005", "usage"),
    ] {
        h.claude(id, &h.fixture(&format!("claude/{name}.jsonl")));
    }
    for (id, name) in [
        ("c1", "custom-tool-call"),
        ("c2", "function-call"),
        ("c3", "events"),
        ("c4", "oldest-format"),
    ] {
        h.codex(id, &h.fixture(&format!("codex/{name}.jsonl")));
    }
    let mut found: Vec<(String, String, bool)> = sessions::scan(&h.roots())
        .into_iter()
        .map(|s| {
            assert_eq!(s.cwd, h.root);
            (s.id, s.title, s.headless)
        })
        .collect();
    found.sort();
    let want = [
        (
            "019a0000-0000-7000-8000-000000000001",
            "add the tool",
            false,
        ),
        (
            "019a0000-0000-7000-8000-000000000002",
            "start the server file",
            false,
        ),
        (
            "019a0000-0000-7000-8000-000000000003",
            "make the list",
            true,
        ),
        ("c1a0-0001", "Build a small app", false),
        ("c1a0-0002", "make the change", false),
        ("c1a0-0003", "try some edits", false),
        (
            "c1a0-0005",
            "what does \"usage\" mean for an \"assistant\"?",
            false,
        ),
    ];
    let want: Vec<(String, String, bool)> = want
        .iter()
        .map(|(id, title, headless)| (id.to_string(), title.to_string(), *headless))
        .collect();
    assert_eq!(found, want);
}

fn at(iso: &str) -> i64 {
    parse_iso(iso).unwrap()
}

#[test]
fn usage_counts_each_message_once_and_skips_counts_it_cannot_read() {
    let h = Home::new();
    let text = h.fixture("claude/usage.jsonl");
    let lines = text.iter().filter(|b| **b == b'\n').count();
    let (head, rest) = cut_after(&text, lines - 1);
    let path = h.claude("c1a0-0005", &head);
    let now = at("2026-10-01T12:00:00Z");
    let mut book = Book::new(Provider::Claude);
    let claude = h.home.path().join(".claude");
    book.refresh(&claude, 0, now);
    let sonnet = |input, output| {
        share::weight(
            Provider::Claude,
            "claude-sonnet-4-5",
            Tokens {
                input,
                output,
                ..Tokens::default()
            },
        )
    };
    // One message on two lines counts once, at its largest; a null count is
    // none; a count written as text, a message with no id or no time and
    // the line still being written are left out.
    let want = sonnet(100, 10) + sonnet(200, 20) + sonnet(50, 0) + sonnet(30, 0);
    assert_eq!(book.spent(0), want);
    append(&path, &rest);
    book.refresh(&claude, 0, now);
    assert_eq!(book.spent(0), want + sonnet(1000, 1000));
}

#[test]
fn codex_usage_skips_repeats_and_counts_it_cannot_read() {
    let h = Home::new();
    h.codex("c1", &h.fixture("codex/custom-tool-call.jsonl"));
    let mut book = Book::new(Provider::Codex);
    book.refresh(&h.home.path().join(".codex"), 0, at("2026-10-01T12:00:00Z"));
    let codex = |input, cache_read, output| {
        share::weight(
            Provider::Codex,
            "",
            Tokens {
                input,
                cache_read,
                output,
                ..Tokens::default()
            },
        )
    };
    assert_eq!(book.spent(0), codex(1000, 200, 50) + codex(500, 0, 10));
    let (when, limits) = book.rate_limits().unwrap();
    assert_eq!(when, at("2026-10-01T10:01:02Z"));
    assert_eq!(limits["primary"]["used_percent"], 25.0);
}

#[test]
fn claudes_own_error_messages_count_neither_way_toward_the_share() {
    let message = |id: &str, model: &str, input: u64, output: u64, second: u32| {
        format!(
            r#"{{"cwd":"/p","sessionId":"c1a0-0011","version":"3.0.0","type":"assistant","message":{{"id":"{id}","model":"{model}","role":"assistant","content":[{{"type":"text","text":"API Error: overloaded"}}],"usage":{{"input_tokens":{input},"cache_creation_input_tokens":0,"cache_read_input_tokens":0,"output_tokens":{output}}}}},"timestamp":"2026-10-01T10:00:{second:02}.000Z"}}"#
        )
    };
    let now = at("2026-10-01T12:00:00Z");
    // A session from a newer claude with one real call and three of
    // claude's own messages for errors, which count nothing.
    for (model, unread) in [("<synthetic>", false), ("claude-sonnet-4-5", true)] {
        let mut text = message("msg_1", "claude-sonnet-4-5", 100, 10, 1) + "\n";
        for n in 2..5 {
            text += &(message(&format!("msg_{n}"), model, 0, 0, n) + "\n");
        }
        let h = Home::new();
        let path = h.claude("c1a0-0011", text.as_bytes());
        let mut book = Book::new(Provider::Claude);
        book.refresh(&h.home.path().join(".claude"), 0, now);
        // The same counts of nothing from a real model are counts kennel
        // can't read.
        assert_eq!(book.unread_by(&path).is_some(), unread, "{model}");
    }
}

// The fixture's bytes with the CLI version it names swapped for `version`,
// one kennel was checked on.
fn as_version(bytes: &[u8], from: &str, version: &str) -> Vec<u8> {
    let quoted = |v: &str| format!("\"{v}\"");
    replace(bytes, quoted(from).as_bytes(), quoted(version).as_bytes())
}

#[test]
fn a_newer_claude_whose_edits_kennel_cant_read_says_unknown_not_a_guess() {
    let h = Home::new();
    let text = h.fixture("claude/newer-format.jsonl");
    h.claude("c1a0-0009", &text);
    h.write("config.py", "limit = 20\nname = 'web'\n");
    let found = sessions::scan(&h.roots());
    assert_eq!(found[0].version.as_deref(), Some("3.0.0"));
    let index = h.index("config.py", &Cache::default());
    // The write and the second edit are read; the first edit's input and
    // the second's patch are in shapes kennel doesn't know.
    assert_eq!(index.edits().len(), 2);
    let unread = index.sessions()[0].unread.as_ref().unwrap();
    assert_eq!(
        unread.message(),
        "claude 3.0.0 transcripts aren't fully read yet"
    );
    // Each edit counts once, its call and its outcome together: the write
    // is read, and the two others are not.
    assert_eq!((unread.tally.known, unread.tally.unknown), (1, 2));
    assert_eq!(
        authors(&index, &h.root.join("config.py")),
        rows(&[("-", U), ("raise the limit", U)])
    );
    assert_eq!(index.unread_near(&h.root.join("config.py")).len(), 1);
    // A file it didn't touch says nothing of it.
    assert!(index.unread_near(&h.root.join("other.py")).is_empty());

    // The same records from a version kennel was checked on are read one
    // by one, what it can't read skipped: the second edit's own text puts
    // it on the written copy, exactly.
    let h = Home::new();
    let text = h.fixture("claude/newer-format.jsonl");
    h.claude("c1a0-0009", &as_version(&text, "3.0.0", "2.1.3"));
    h.write("config.py", "limit = 20\nname = 'web'\n");
    let index = h.index("config.py", &Cache::default());
    assert!(index.sessions()[0].unread.is_none());
    assert_eq!(
        authors(&index, &h.root.join("config.py")),
        rows(&[("-", U), ("raise the limit", E)])
    );
}

#[test]
fn a_newer_codex_whose_patches_kennel_cant_read_says_unknown_not_a_guess() {
    let h = Home::new();
    let text = h.fixture("codex/newer-format.jsonl");
    h.codex("c9", &text);
    h.write("notes.txt", "one\nTWO\n");
    let index = h.index("notes.txt", &Cache::default());
    let unread = index.sessions()[0].unread.as_ref().unwrap();
    assert_eq!(
        unread.message(),
        "codex 9.0.0 transcripts aren't fully read yet"
    );
    assert_eq!(
        authors(&index, &h.root.join("notes.txt")),
        rows(&[("make the notes", U), ("-", U)])
    );

    let h = Home::new();
    let text = h.fixture("codex/newer-format.jsonl");
    h.codex("c9", &as_version(&text, "9.0.0", "0.60.0"));
    h.write("notes.txt", "one\nTWO\n");
    let index = h.index("notes.txt", &Cache::default());
    assert!(index.sessions()[0].unread.is_none());
    assert_eq!(
        authors(&index, &h.root.join("notes.txt")),
        rows(&[("make the notes", E), ("-", U)])
    );
}

#[test]
fn the_usage_history_reads_the_fixtures_as_the_brake_does_and_counts_the_unread_out() {
    let h = Home::new();
    let known = h.claude("c1a0-0001", &h.fixture("claude/every-edit-tool.jsonl"));
    // Its odd counts and no version leave it out, as the brake leaves it
    // with no share; so do the newer CLI's.
    h.claude("c1a0-0005", &h.fixture("claude/usage.jsonl"));
    h.claude("c1a0-0009", &h.fixture("claude/newer-format.jsonl"));
    let rollout = h.codex("c1", &h.fixture("codex/custom-tool-call.jsonl"));
    let now = at("2026-10-01T12:00:00Z");
    let since = share::days_back(7, now, &|_| 0);
    let history = History::read(&h.roots(), since, now, &|_| 0, &AtomicBool::new(false)).unwrap();
    let weight = |id: &str| {
        history
            .sessions
            .iter()
            .find(|u| u.session.id == id)
            .map(|u| u.weight)
    };
    let mut claude = Book::new(Provider::Claude);
    claude.refresh(&h.home.path().join(".claude"), 0, now);
    let mut codex = Book::new(Provider::Codex);
    codex.refresh(&h.home.path().join(".codex"), 0, now);
    let mine = claude.spent_by(&known, since);
    assert!(mine > 0.);
    assert_eq!(weight("c1a0-0001"), Some(mine));
    assert_eq!(
        weight("019a0000-0000-7000-8000-000000000001"),
        Some(codex.spent_by(&rollout, since))
    );
    assert_eq!(weight("c1a0-0005"), None);
    assert_eq!(weight("c1a0-0009"), None);
    let mut unread: Vec<String> = history.unread.iter().map(|k| k.message()).collect();
    unread.sort();
    assert_eq!(
        unread,
        [
            "1 session from claude 3.0 isn't read yet",
            "1 session from claude without a version isn't read yet"
        ]
    );
    // A claude account and a codex one, each its own whole, and every
    // call fell on the one day, today.
    assert_eq!(history.accounts.len(), 2);
    for account in 0..history.accounts.len() {
        let by_day = history.by_day(account);
        assert_eq!(by_day[..6], [0.; 6]);
        assert_eq!(by_day[6], history.total(account));
    }
}

#[test]
fn a_newer_cli_whose_token_counts_kennel_cant_read_has_no_share() {
    let now = at("2026-10-01T12:00:00Z");
    for (provider, name, newer, checked) in [
        (
            Provider::Claude,
            "claude/newer-format.jsonl",
            "3.0.0",
            "2.1.3",
        ),
        (
            Provider::Codex,
            "codex/newer-format.jsonl",
            "9.0.0",
            "0.60.0",
        ),
    ] {
        let h = Home::new();
        let text = h.fixture(name);
        let (path, root) = match provider {
            Provider::Codex => (h.codex("c9", &text), h.home.path().join(".codex")),
            _ => (h.claude("c1a0-0009", &text), h.home.path().join(".claude")),
        };
        let mut book = Book::new(provider);
        book.refresh(&root, 0, now);
        let unread = book.unread_by(&path).unwrap();
        assert_eq!(unread.version.as_deref(), Some(newer));
        assert_eq!(unread.what, "usage");

        fs::write(&path, as_version(&text, newer, checked)).unwrap();
        let mut book = Book::new(provider);
        book.refresh(&root, 0, now);
        assert_eq!(book.unread_by(&path), None);
    }
}

#[test]
fn the_versions_kennel_says_it_checked_are_the_ones_in_the_fixtures() {
    let mut seen: Vec<(Provider, (u32, u32))> = Vec::new();
    for (provider, dir, key) in [
        (Provider::Claude, "claude", br#""version":""#.as_slice()),
        (Provider::Codex, "codex", br#""cli_version":""#.as_slice()),
    ] {
        for entry in fs::read_dir(Path::new(FIXTURES).join(dir)).unwrap() {
            let path = entry.unwrap().path();
            // Made on purpose from a version past the range.
            if path.file_stem().is_some_and(|s| s == "newer-format") {
                continue;
            }
            let bytes = fs::read(&path).unwrap();
            for line in bytes.split(|b| *b == b'\n') {
                let Some(at) = memchr::memmem::find(line, key) else {
                    continue;
                };
                let rest = &line[at + key.len()..];
                let end = memchr::memchr(b'"', rest).unwrap();
                let version = std::str::from_utf8(&rest[..end]).unwrap();
                seen.push((provider, formats::major_minor(version).unwrap()));
            }
        }
    }
    for (provider, (oldest, newest)) in [
        (Provider::Claude, formats::CLAUDE),
        (Provider::Codex, formats::CODEX),
    ] {
        let versions: Vec<(u32, u32)> = seen
            .iter()
            .filter(|(p, _)| *p == provider)
            .map(|(_, v)| *v)
            .collect();
        assert_eq!(versions.iter().min(), formats::major_minor(oldest).as_ref());
        assert_eq!(versions.iter().max(), formats::major_minor(newest).as_ref());
    }
}

// The state an Elsewhere row shows for the one session in `bytes`, written
// just now.
fn turn_of(provider: Provider, bytes: &[u8]) -> Option<Turn> {
    let h = Home::new();
    match provider {
        Provider::Codex => h.codex("x", bytes),
        _ => h.claude("x", bytes),
    };
    let found = sessions::scan(&h.roots());
    assert_eq!(found.len(), 1);
    turn::turn(&found[0], SystemTime::now())
}

#[test]
fn a_turn_is_told_only_for_a_cli_version_kennel_was_checked_on() {
    let h = Home::new();
    // It ends on a tool's output, so its turn is at work while written.
    let deletes = h.fixture("claude/deletes.jsonl");
    assert_eq!(turn_of(Provider::Claude, &deletes), Some(Turn::Working));
    // From a version past the range, the same records tell nothing, since
    // the marks they are read by may mean something else there.
    let text = h.fixture("claude/newer-format.jsonl");
    assert_eq!(turn_of(Provider::Claude, &text), None);
    assert_eq!(
        turn_of(Provider::Claude, &as_version(&text, "3.0.0", "2.1.3")),
        Some(Turn::Working)
    );
    // A codex rollout names its version only in its first record, which a
    // resumed codex doesn't write again, so none tells a turn.
    for name in ["codex/function-call.jsonl", "codex/newer-format.jsonl"] {
        assert_eq!(turn_of(Provider::Codex, &h.fixture(name)), None, "{name}");
    }
}

#[test]
fn a_session_resumed_on_a_claude_kennel_was_not_checked_on_tells_no_turn() {
    // Started on 2.1.3, kennel's range, and resumed after claude updated
    // to 3.0.0: the session's head names 2.1.3, but the records that say
    // how its turn stands are 3.0.0's.
    let h = Home::new();
    let text = h.fixture("claude/newer-format.jsonl");
    let first = memchr::memchr(b'\n', &text).unwrap() + 1;
    let mixed = [
        as_version(&text[..first], "3.0.0", "2.1.3"),
        text[first..].to_vec(),
    ]
    .concat();
    h.claude("x", &mixed);
    let found = sessions::scan(&h.roots());
    assert_eq!(found[0].version.as_deref(), Some("2.1.3"));
    assert_eq!(turn_of(Provider::Claude, &mixed), None);
}

// What edits took out of `file`, newest first: the prompt, the lines, the
// line they were above now, how many put in their place are still there,
// and how sure.
fn gone_rows(index: &Index, file: &Path) -> Vec<(String, Vec<String>, usize, usize, Confidence)> {
    index
        .gone(file)
        .unwrap()
        .into_iter()
        .map(|g| {
            let prompt = index.prompt(&index.edits()[g.edit]).unwrap_or("?");
            (
                prompt.to_string(),
                g.lines,
                g.line,
                g.put.len(),
                g.confidence,
            )
        })
        .collect()
}

fn texts(lines: &[&str]) -> Vec<String> {
    lines.iter().map(|l| l.to_string()).collect()
}

const RETRY: &str = "def fetch(url):\n    # Fetch with retries.\n    for attempt in range(5):\n        try:\n            return get(url)\n        except Timeout:\n            pass\n";

#[test]
fn lines_an_agent_deleted_are_found_where_they_were() {
    let h = Home::new();
    h.claude("c1a0-0010", &h.fixture("claude/deletes.jsonl"));
    let file = h.write("retry.py", RETRY);
    let index = h.index("retry.py", &Cache::default());
    let guard = texts(&["        if attempt > 3:", "            raise TooMany(url)"]);
    // Above the `try:` it was above, which the comment put in later moved
    // down a line; the lines on both sides are as they were, so exact.
    assert_eq!(
        gone_rows(&index, &file),
        [("simplify retry logic".to_string(), guard.clone(), 4, 0, E)]
    );
    let gone = &index.gone(&file).unwrap()[0];
    assert!(gone.near(3, 3) && gone.near(4, 4) && gone.near(1, 10));
    assert!(!gone.near(2, 2) && !gone.near(5, 5));
    // Put back by hand, or moved elsewhere, they are not gone.
    let back = RETRY.replace(
        "        try:\n",
        "        if attempt > 3:\n            raise TooMany(url)\n        try:\n",
    );
    h.write("retry.py", &back);
    assert!(gone_rows(&index, &file).is_empty());
    let moved = format!("{RETRY}if attempt > 3:\n    raise TooMany(url)\n");
    h.write("retry.py", &moved);
    assert!(gone_rows(&index, &file).is_empty());
    // A line you changed beside the place leaves it only likely.
    let near = RETRY.replace("        try:", "        try:  # once");
    h.write("retry.py", &near);
    assert_eq!(
        gone_rows(&index, &file),
        [("simplify retry logic".to_string(), guard, 4, 0, L)]
    );
}

#[test]
fn lines_a_codex_patch_deleted_are_found_by_its_text() {
    let h = Home::new();
    h.codex("c10", &h.fixture("codex/deletes.jsonl"));
    let file = h.write("list.txt", "alpha\ndelta\n");
    let index = h.index("list.txt", &Cache::default());
    // The patch has no line numbers, so its place is only likely. Its own
    // lines, from an earlier prompt, count.
    assert_eq!(
        gone_rows(&index, &file),
        [(
            "trim the list".to_string(),
            texts(&["beta", "gamma"]),
            2,
            0,
            L
        )]
    );
}

#[test]
fn what_a_session_kennel_cant_read_took_out_is_unknown() {
    let h = Home::new();
    let text = as_version(&h.fixture("claude/deletes.jsonl"), "2.1.3", "3.0.0");
    // Two records in a shape kennel doesn't know, from a newer claude.
    let odd = r#"{"cwd":"@ROOT@","version":"3.0.0","type":"assistant","message":{"content":{"type":"tool_use","name":"Edit"}},"timestamp":"2026-10-01T10:02:00.000Z"}"#;
    let odd = odd.replace("@ROOT@", &json_text(&h.root.to_string_lossy()));
    let text = [text, format!("{odd}\n{odd}\n").into_bytes()].concat();
    h.claude("c1a0-0010", &text);
    let file = h.write("retry.py", RETRY);
    let index = h.index("retry.py", &Cache::default());
    assert!(index.sessions()[0].unread.is_some());
    let rows = gone_rows(&index, &file);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].4, U);
}

// Every reader, on one transcript, to the end.
fn read_everything(h: &Home, provider: Provider, path: &Path, file: &str) {
    for session in sessions::scan(&h.roots()) {
        turn::turn(&session, SystemTime::now());
    }
    turn::pending(provider, path, at("2026-10-01T12:00:00Z"));
    turn::ending(provider, path);
    let index = h.index(file, &Cache::default());
    let origins = index.origins_in(&h.root.join(file), "one\ntwo\nthree\n");
    index.spans(&origins, None);
    index.gone_in(&h.root.join(file), "one\ntwo\nthree\n");
    for s in 0..index.sessions().len() {
        index.touched(s);
    }
    let root = match provider {
        Provider::Codex => h.home.path().join(".codex"),
        _ => h.home.path().join(".claude"),
    };
    let mut book = Book::new(provider);
    book.refresh(&root, 0, at("2026-10-01T12:00:00Z"));
    book.spent(0);
    book.rate_limits();
    let stop = AtomicBool::new(false);
    facts::read(provider, path, &stop);
    Doc::read(provider, path, &stop);
}

#[test]
fn no_transcript_cut_short_or_garbled_makes_a_reader_panic() {
    let fixtures = [
        (Provider::Claude, "claude/every-edit-tool.jsonl", "app.py"),
        (Provider::Claude, "claude/unknown-lines.jsonl", "lib.py"),
        (Provider::Claude, "claude/failed-edits.jsonl", "notes.txt"),
        (
            Provider::Claude,
            "claude/sidechain-and-compaction.jsonl",
            "parse.py",
        ),
        (Provider::Claude, "claude/usage.jsonl", "x.txt"),
        (Provider::Claude, "claude/bad-bytes.jsonl", "summary.md"),
        (Provider::Claude, "claude/amended.jsonl", "config.toml"),
        (Provider::Claude, "claude/subagent.jsonl", "helpers.py"),
        (Provider::Claude, "claude/newer-format.jsonl", "config.py"),
        (Provider::Codex, "codex/custom-tool-call.jsonl", "cli.py"),
        (Provider::Codex, "codex/function-call.jsonl", "server.js"),
        (Provider::Codex, "codex/events.jsonl", "items.txt"),
        (Provider::Codex, "codex/oldest-format.jsonl", "early.txt"),
        (Provider::Codex, "codex/newer-format.jsonl", "notes.txt"),
        (Provider::Claude, "claude/deletes.jsonl", "retry.py"),
        (Provider::Codex, "codex/deletes.jsonl", "list.txt"),
        (Provider::Codex, "codex/encrypted-parent.jsonl", "notes.txt"),
        (Provider::Codex, "codex/encrypted-child.jsonl", "helper.txt"),
    ];
    for (provider, name, file) in fixtures {
        let h = Home::new();
        h.write(file, "one\ntwo\nthree\n");
        let text = replace(&h.fixture(name), b"@BAD@", b"\xff");
        let install = |bytes: &[u8]| match provider {
            Provider::Codex => h.codex("x", bytes),
            _ => h.claude("x", bytes),
        };
        let mut variants: Vec<Vec<u8>> = vec![crlf(&text)];
        // Cut short anywhere.
        variants.extend((0..text.len()).step_by(37).map(|n| text[..n].to_vec()));
        // A byte in the middle of a value turned into one that breaks it,
        // or into bytes that aren't text.
        for (n, junk) in (0..text.len())
            .step_by(53)
            .zip([b'"', b'{', b']', b'\\', 0xff, b'\n', b'0'].iter().cycle())
        {
            let mut bad = text.clone();
            bad[n] = *junk;
            variants.push(bad);
        }
        for bytes in variants {
            let path = install(&bytes);
            read_everything(&h, provider, &path, file);
        }
    }
}

// Codex encrypts what its agents send each other (openai/codex#28058): a
// sub-agent's task, follow-ups and answers. No reader shows that ciphertext
// as words, makes it a title or a prompt, or guesses what it asked for:
// an edit made after it names no prompt, and the sub-agent, whose only
// task is encrypted, is no session kennel lists, so the lines it wrote
// are unknown rather than put down to the session that started it.
#[test]
fn codexs_encrypted_agent_messages_are_never_read_as_words() {
    let h = Home::new();
    let parent = h.codex("p", &h.fixture("codex/encrypted-parent.jsonl"));
    let child = h.codex("c", &h.fixture("codex/encrypted-child.jsonl"));
    h.write("notes.txt", "alpha\nBETA\ngamma\n");
    h.write("helper.txt", "from the helper\n");
    let found: Vec<(String, String)> = sessions::scan(&h.roots())
        .into_iter()
        .map(|s| (s.id, s.title))
        .collect();
    assert_eq!(
        found,
        [(
            "019a0000-0000-7000-8000-000000000010".to_string(),
            "start the notes and get a helper on it".to_string()
        )]
    );
    assert_eq!(
        h.authors("notes.txt"),
        rows(&[
            ("start the notes and get a helper on it", E),
            ("?", E),
            ("?", E)
        ])
    );
    assert_eq!(h.authors("helper.txt"), rows(&[("-", U)]));
    let stop = AtomicBool::new(false);
    let sealed = |text: &str| text.contains("gAAAAA") || text.contains("encrypted_content");
    for path in [&parent, &child] {
        if let Some(f) = facts::read(Provider::Codex, path, &stop) {
            assert!(f.first.as_deref().is_none_or(|t| !sealed(t)), "{f:?}");
            assert!(f.last.iter().all(|s| !sealed(&s.text)), "{f:?}");
        }
        let doc = Doc::read(Provider::Codex, path, &stop).unwrap();
        let needle = memchr::memmem::Finder::new(b"gaaaaa");
        assert_eq!(doc.find(&needle), None);
        assert_eq!(turn::ending(Provider::Codex, path), turn::Ending::Unknown);
    }
    let f = facts::read(Provider::Codex, &parent, &stop).unwrap();
    assert_eq!(f.turns, 1);
    // The turn's last words, after the encrypted answer that came between.
    let said: Vec<&str> = f.last.iter().map(|s| s.text.as_str()).collect();
    assert_eq!(
        said,
        [
            "start the notes and get a helper on it",
            "Done: the notes have a third line."
        ]
    );
    let brief = brief_of(&h, Provider::Codex, &parent);
    assert!(!sealed(&brief), "{brief}");
}

// The brief "Continue in..." types into the new tab (handoff.rs), from
// what facts.rs reads of each agent's transcript.
fn brief_of(h: &Home, provider: Provider, path: &Path) -> String {
    let stop = AtomicBool::new(false);
    let f = facts::read(provider, path, &stop).unwrap();
    handoff::brief(&f, path, &h.root, Some("main"))
}

#[test]
fn a_claude_brief_names_its_files_from_the_folder_and_its_transcript_whole() {
    let h = Home::new();
    let path = h.claude("c1a0-0001", &h.fixture("claude/every-edit-tool.jsonl"));
    let text = brief_of(&h, Provider::Claude, &path);
    assert!(text.contains("Asked first: write the app"), "{text}");
    assert!(text.contains("Files it edited most: app.py ("), "{text}");
    assert!(!text.contains(&h.root.join("app.py").display().to_string()));
    assert!(text.contains("Branch: main"));
    assert!(text.ends_with(&format!("{}: read it for detail.", path.display())));
    assert!(text.chars().count() <= handoff::CAP);
}

// The limit stop's toast is the way most hand-offs start, so the session
// ends on Claude Code's own limit message, which no model wrote.
#[test]
fn a_brief_after_the_usage_limit_gives_the_agents_last_answer_not_the_limit() {
    let h = Home::new();
    let mut bytes = h.fixture("claude/every-edit-tool.jsonl");
    for line in [
        r#"{"parentUuid":"u10","isSidechain":false,"userType":"external","cwd":"@ROOT@","sessionId":"c1a0-0001","version":"2.1.3","type":"user","message":{"role":"user","content":"now add a stop button"},"uuid":"u11","timestamp":"2026-10-01T10:05:00.000Z"}"#,
        r#"{"parentUuid":"u11","isSidechain":false,"userType":"external","cwd":"@ROOT@","sessionId":"c1a0-0001","version":"2.1.3","type":"assistant","uuid":"a6b","timestamp":"2026-10-01T10:05:01.000Z","message":{"id":"msg_06","type":"message","role":"assistant","model":"claude-opus-5-5","content":[{"type":"text","text":"The stop button goes in app.py, next to serve."}]}}"#,
        r#"{"parentUuid":"a6b","isSidechain":false,"userType":"external","cwd":"@ROOT@","sessionId":"c1a0-0001","version":"2.1.3","type":"assistant","uuid":"a7","timestamp":"2026-10-01T10:05:01.000Z","message":{"id":"msg_x","type":"message","role":"assistant","model":"<synthetic>","content":[{"type":"text","text":"Claude AI usage limit reached|1759316400"}],"usage":{"input_tokens":0,"output_tokens":0}},"isApiErrorMessage":true}"#,
        r#"{"parentUuid":"a7","isSidechain":false,"userType":"external","cwd":"@ROOT@","sessionId":"c1a0-0001","version":"2.1.3","type":"assistant","uuid":"a8","timestamp":"2026-10-01T10:05:02.000Z","message":{"id":"msg_y","type":"message","role":"assistant","model":"<synthetic>","content":[{"type":"text","text":"No response requested."}]}}"#,
    ] {
        bytes.extend_from_slice(line.as_bytes());
        bytes.push(b'\n');
    }
    let path = h.claude("c1a0-0001", &bytes);
    let text = brief_of(&h, Provider::Claude, &path);
    assert!(text.contains("Asked last: now add a stop button"), "{text}");
    assert!(
        text.contains("Its last answer: The stop button goes in app.py, next to serve."),
        "{text}"
    );
    assert!(!text.contains("usage limit"), "{text}");
    assert!(!text.contains("No response requested"), "{text}");
}

#[test]
fn a_codex_brief_names_its_files_commands_and_prompts() {
    let h = Home::new();
    let path = h.codex("c2", &h.fixture("codex/function-call.jsonl"));
    let text = brief_of(&h, Provider::Codex, &path);
    assert!(
        text.contains("Asked first: start the server file"),
        "{text}"
    );
    assert!(
        text.contains("Asked last: run the tests, then use the node: prefix"),
        "{text}"
    );
    assert!(text.contains("server.js ("), "{text}");
    assert!(text.contains("npm test"), "{text}");
    assert!(text.ends_with(&format!("{}: read it for detail.", path.display())));
}

#[test]
fn a_brief_never_carries_a_secret_typed_into_the_session() {
    let h = Home::new();
    let key = "sk-ant-api03-abcdefghijklmnopqrstuvwxyz0123456789";
    let claude = replace(
        &h.fixture("claude/every-edit-tool.jsonl"),
        b"write the app",
        format!("write the app with {key}").as_bytes(),
    );
    let path = h.claude("c1a0-0001", &claude);
    let text = brief_of(&h, Provider::Claude, &path);
    assert!(text.contains("Asked first: write the app with"), "{text}");
    assert!(!text.contains(key), "{text}");
    let codex = replace(
        &h.fixture("codex/function-call.jsonl"),
        b"npm test",
        format!("API_TOKEN={key} npm test").as_bytes(),
    );
    let path = h.codex("c2", &codex);
    let text = brief_of(&h, Provider::Codex, &path);
    assert!(text.contains("npm test"), "{text}");
    assert!(!text.contains(key), "{text}");
}
