// `kennel-desktop lsp`: a language server, so any editor that speaks the
// Language Server Protocol shows which claude or codex session wrote a line.
// The editor starts it and talks JSON-RPC over its standard input and
// output; it opens no socket and no network connection, and changes
// nothing. A hover says who wrote the line, when, how sure kennel is and
// what you had asked; a code lens over each run of lines a session wrote
// opens that session in kennel (`kennel.open`), as `why --open` does.
//
// Answers come from the same kennel::edits::Index as `why`, one per project,
// built on a thread of its own so the editor never waits on the
// transcripts, and matched against the editor's own copy of the file, saved
// or not. Nothing ticks: an index is read again only when a file in it is
// saved, or when a request finds it older than FRESH, and then from where
// the last read stopped (edits::Cache).

use std::borrow::Cow;
use std::collections::HashMap;
use std::io::{self, BufRead, BufReader, Write};
use std::panic::{self, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::mpsc::{self, Sender};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use kennel::edits::{Cache, Focus, Index, Origin, Progress};
use kennel::git::Checkout;
use kennel::launch::{self, Roots};
use kennel::text::{self, mask_secrets};
use kennel::{paths, platform as core, state};
use serde_json::{Value, json};

use crate::doorbell::{self, Answer, Resume, Ring};
use crate::platform::{self, console};
use crate::why;

pub const ARG: &str = "lsp";

pub const USAGE: &str = "\
usage: kennel-desktop lsp

A language server for your editor: hover a line to see which claude or codex
session wrote it, when, and what you had asked it, and open that session in
kennel from the code lens above it. The editor starts it and talks to it over
standard input and output; desktop/README.md has the setup for a few editors.";

// How long an index answers before a request has it read again.
const FRESH: Duration = Duration::from_secs(30);
// A message far past this is not one.
const MESSAGE_MAX: usize = 64 << 20;
// Characters of a prompt in a hover, and in a code lens.
const PROMPT: usize = 200;
const LENS_PROMPT: usize = 60;
pub const OPEN: &str = "kennel.open";

// JSON-RPC's error codes.
const PARSE_ERROR: i64 = -32700;
const INVALID_REQUEST: i64 = -32600;
const METHOD_NOT_FOUND: i64 = -32601;
const INVALID_PARAMS: i64 = -32602;
const NOT_INITIALIZED: i64 = -32002;
const CANCELLED: i64 = -32800;

// What the server needs from outside: whose sessions to read, and how to
// ask kennel to open one (the doorbell, or a stand-in in tests).
pub struct Setup {
    pub roots: Vec<Roots>,
    pub home: PathBuf,
    pub open: Arc<dyn Fn(&Resume) -> Answer + Send + Sync>,
    // How a project's sessions are read (Index::build_with, or one that
    // fails in tests).
    pub build: fn(&[Roots], &Path, &Cache, &Progress) -> Index,
}

pub fn main(args: impl IntoIterator<Item = String>) -> ExitCode {
    for arg in args {
        match arg.as_str() {
            "-h" | "--help" => {
                console::attach_parent_console();
                println!("{USAGE}");
                return ExitCode::SUCCESS;
            }
            // What some editors' clients add to say how to talk; this is
            // the only way there is.
            "--stdio" => {}
            _ => {
                console::attach_parent_console();
                eprintln!("kennel-desktop lsp: unknown option {arg}\n\n{USAGE}");
                return ExitCode::FAILURE;
            }
        }
    }
    let home = launch::home();
    let setup = Setup {
        roots: why::accounts(&home),
        home,
        open: Arc::new(|resume| doorbell::ring(&state::dir(), &Ring::Session(resume.clone()))),
        build: Index::build_with,
    };
    if serve(BufReader::new(io::stdin()), io::stdout(), setup) {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

enum Event {
    Message(Result<Value, String>),
    // None when the read failed (it panicked).
    Built(PathBuf, Option<Index>),
    // What came of a `kennel.open` request: its id and the message to show.
    Opened(Value, Result<String, String>),
    // The editor closed our input.
    Gone,
}

// Runs until the editor says exit or closes the input; true when it asked
// to shut down first, as the protocol has it.
pub fn serve(input: impl BufRead + Send + 'static, output: impl Write, setup: Setup) -> bool {
    let (tx, rx) = mpsc::channel();
    let reader = tx.clone();
    thread::spawn(move || {
        let mut input = input;
        loop {
            match read_message(&mut input) {
                Ok(Some(message)) => {
                    if reader.send(Event::Message(message)).is_err() {
                        return;
                    }
                }
                Ok(None) | Err(_) => {
                    let _ = reader.send(Event::Gone);
                    return;
                }
            }
        }
    });
    let mut server = Server::new(output, setup, tx);
    for event in rx {
        match event {
            Event::Message(Ok(message)) => {
                if !server.message(message) {
                    break;
                }
            }
            Event::Message(Err(err)) => server.error(Value::Null, PARSE_ERROR, &err),
            Event::Built(key, index) => server.built(key, index),
            Event::Opened(id, outcome) => server.opened(id, outcome),
            Event::Gone => break,
        }
    }
    server.shut_down
}

// One message: headers, a blank line, then Content-Length bytes of JSON.
// None at the end of the input. A message that is not JSON is an Err inside,
// so the server can say so and go on.
fn read_message(input: &mut impl BufRead) -> io::Result<Option<Result<Value, String>>> {
    let mut length: Option<usize> = None;
    let mut line = String::new();
    loop {
        line.clear();
        if input.read_line(&mut line)? == 0 {
            return Ok(None);
        }
        let header = line.trim_end_matches(['\r', '\n']);
        if header.is_empty() {
            if length.is_some() {
                break;
            }
            continue;
        }
        if let Some((name, value)) = header.split_once(':')
            && name.trim().eq_ignore_ascii_case("content-length")
        {
            length = value.trim().parse().ok();
        }
    }
    let length = length.unwrap_or(0);
    if length > MESSAGE_MAX {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "message too big",
        ));
    }
    let mut body = vec![0; length];
    input.read_exact(&mut body)?;
    Ok(Some(
        serde_json::from_slice(&body).map_err(|e| e.to_string()),
    ))
}

fn write_message(output: &mut impl Write, message: &Value) -> io::Result<()> {
    let body = message.to_string();
    write!(output, "Content-Length: {}\r\n\r\n{body}", body.len())?;
    output.flush()
}

// A file the editor has open, with its text as the editor has it.
struct Doc {
    path: PathBuf,
    text: String,
}

// One project's index, kept while the server runs.
#[derive(Default)]
struct Project {
    index: Option<Arc<Index>>,
    // When the read that made `index` started.
    read_at: Option<Instant>,
    building: Option<Arc<Progress>>,
    // The last read failed; the next request after FRESH tries again.
    failed: bool,
    // Code lens requests waiting for the first index: (id, uri).
    waiting: Vec<(Value, String)>,
    // Counts the builds that changed the index, so a file's origins are
    // worked out again after one.
    generation: u64,
    // The index's Index::fingerprint.
    fingerprint: u64,
}

// What a request about one file goes on.
struct Found {
    path: PathBuf,
    // Where each of its lines came from; empty until the index is read.
    origins: Arc<Vec<Origin>>,
    index: Option<Arc<Index>>,
}

// A file's origins, kept until its text or its project's index
// changes, and what the transcripts hold about it, kept until the index
// changes: reading that again on every keystroke would stall the server.
struct Known {
    generation: u64,
    // None outside the project.
    focus: Option<Arc<Focus>>,
    // A hash of the text `origins` are for.
    text: u64,
    origins: Arc<Vec<Origin>>,
}

struct Server<W: Write> {
    out: W,
    setup: Setup,
    tx: Sender<Event>,
    cache: Arc<Cache>,
    docs: HashMap<String, Doc>,
    projects: HashMap<PathBuf, Project>,
    known: HashMap<String, Known>,
    initialized: bool,
    shut_down: bool,
    // The editor can be asked to fetch its code lenses again.
    refresh: bool,
    asked: u64,
}

impl<W: Write> Server<W> {
    fn new(out: W, setup: Setup, tx: Sender<Event>) -> Server<W> {
        Server {
            out,
            setup,
            tx,
            cache: Arc::new(Cache::default()),
            docs: HashMap::new(),
            projects: HashMap::new(),
            known: HashMap::new(),
            initialized: false,
            shut_down: false,
            refresh: false,
            asked: 0,
        }
    }

    fn send(&mut self, message: Value) {
        // An editor that went away closes our input too, which ends the
        // loop; nothing to do here.
        let _ = write_message(&mut self.out, &message);
    }

    fn reply(&mut self, id: Value, result: Value) {
        self.send(json!({"jsonrpc": "2.0", "id": id, "result": result}));
    }

    fn error(&mut self, id: Value, code: i64, message: &str) {
        self.send(json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}}));
    }

    fn show(&mut self, error: bool, message: &str) {
        let kind = if error { 1 } else { 3 };
        self.send(json!({"jsonrpc": "2.0", "method": "window/showMessage",
            "params": {"type": kind, "message": message}}));
    }

    // False once the editor says exit.
    fn message(&mut self, message: Value) -> bool {
        let method = message
            .get("method")
            .and_then(Value::as_str)
            .map(String::from);
        let params = message.get("params").cloned().unwrap_or(Value::Null);
        match (method, message.get("id").cloned()) {
            (Some(method), Some(id)) => self.request(&method, id, &params),
            (Some(method), None) => return self.notification(&method, &params),
            // The editor's answer to a refresh we asked for.
            (None, _) => {}
        }
        true
    }

    fn request(&mut self, method: &str, id: Value, params: &Value) {
        if self.shut_down {
            return self.error(id, INVALID_REQUEST, "the server is shutting down");
        }
        if !self.initialized && method != "initialize" {
            return self.error(id, NOT_INITIALIZED, "initialize comes first");
        }
        match method {
            "initialize" => self.initialize(id, params),
            "shutdown" => {
                self.shut_down = true;
                for project in self.projects.values() {
                    if let Some(progress) = &project.building {
                        progress.stop();
                    }
                }
                self.reply(id, Value::Null);
            }
            "textDocument/hover" => self.hover(id, params),
            "textDocument/codeLens" => self.code_lens(id, params),
            "workspace/executeCommand" => self.execute(id, params),
            _ => self.error(
                id,
                METHOD_NOT_FOUND,
                &format!("kennel does not know {method}"),
            ),
        }
    }

    fn notification(&mut self, method: &str, params: &Value) -> bool {
        let uri = params["textDocument"]["uri"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        match method {
            "exit" => return false,
            "textDocument/didOpen" => {
                let text = params["textDocument"]["text"].as_str().unwrap_or_default();
                if let Some(path) = file_of(&uri) {
                    self.warm(&path);
                    let text = text.to_string();
                    self.docs.insert(uri, Doc { path, text });
                }
            }
            "textDocument/didChange" => {
                // The whole text each time, as initialize asked.
                let text = params["contentChanges"]
                    .as_array()
                    .and_then(|c| c.last())
                    .and_then(|c| c["text"].as_str());
                if let (Some(doc), Some(text)) = (self.docs.get_mut(&uri), text) {
                    doc.text = text.to_string();
                }
            }
            "textDocument/didSave" => {
                // The agent may have just changed it too: read again.
                if let Some(path) = file_of(&uri) {
                    let key = project_of(&path);
                    // During a read, which may have missed the change, the
                    // next one starts when it is done (see built).
                    if let Some(project) = self.projects.get_mut(&key) {
                        project.read_at = None;
                    }
                    self.warm(&path);
                }
            }
            "textDocument/didClose" => {
                self.docs.remove(&uri);
                self.known.remove(&uri);
            }
            "$/cancelRequest" => {
                let id = params["id"].clone();
                let mut found = false;
                for project in self.projects.values_mut() {
                    let before = project.waiting.len();
                    project.waiting.retain(|(waiting, _)| *waiting != id);
                    found |= project.waiting.len() != before;
                }
                if found {
                    self.error(id, CANCELLED, "cancelled");
                }
            }
            _ => {}
        }
        true
    }

    fn initialize(&mut self, id: Value, params: &Value) {
        self.initialized = true;
        self.refresh = params["capabilities"]["workspace"]["codeLens"]["refreshSupport"]
            .as_bool()
            .unwrap_or(false);
        // Start reading the workspace's sessions now, so the first hover
        // has them.
        let mut roots: Vec<String> = params["workspaceFolders"]
            .as_array()
            .map(|f| {
                f.iter()
                    .filter_map(|f| f["uri"].as_str().map(String::from))
                    .collect()
            })
            .unwrap_or_default();
        roots.extend(params["rootUri"].as_str().map(String::from));
        for uri in roots {
            if let Some(dir) = file_of(&uri).filter(|d| d.is_dir()) {
                self.warm_project(project_in(&dir));
            }
        }
        self.reply(
            id,
            json!({
                "capabilities": {
                    "textDocumentSync": {"openClose": true, "change": 1, "save": true},
                    "hoverProvider": true,
                    "codeLensProvider": {"resolveProvider": false},
                    "executeCommandProvider": {"commands": [OPEN]},
                },
                "serverInfo": {"name": "kennel", "version": env!("CARGO_PKG_VERSION")},
            }),
        );
    }

    // Starts reading the transcripts for `path`'s project, unless that is
    // under way or was done less than FRESH ago.
    fn warm(&mut self, path: &Path) {
        self.warm_project(project_of(path));
    }

    fn warm_project(&mut self, key: PathBuf) {
        let project = self.projects.entry(key.clone()).or_default();
        let fresh = project.read_at.is_some_and(|at| at.elapsed() < FRESH);
        if fresh || project.building.is_some() || self.shut_down {
            return;
        }
        let progress = Arc::new(Progress::default());
        project.building = Some(progress.clone());
        let started = Instant::now();
        project.read_at = Some(started);
        let (roots, cache, tx, build) = (
            self.setup.roots.clone(),
            self.cache.clone(),
            self.tx.clone(),
            self.setup.build,
        );
        thread::spawn(move || {
            // A read that panics still answers, so the server never waits
            // on it for good.
            let index =
                panic::catch_unwind(AssertUnwindSafe(|| build(&roots, &key, &cache, &progress)))
                    .ok();
            if !progress.stopped() {
                let _ = tx.send(Event::Built(key, index));
            }
        });
    }

    fn built(&mut self, key: PathBuf, index: Option<Index>) {
        let Some(project) = self.projects.get_mut(&key) else {
            return;
        };
        project.building = None;
        let Some(index) = index else {
            // The old index, if there is one, goes on answering.
            project.failed = project.index.is_none();
            let waiting = std::mem::take(&mut project.waiting);
            for (id, _) in waiting {
                self.reply(id, json!([]));
            }
            if self.projects[&key].read_at.is_none() {
                self.warm_project(key);
            }
            return;
        };
        project.failed = false;
        // A read that found nothing new (the one every FRESH, mostly) keeps
        // the old index, so what was worked out from it for each file is
        // kept too: working it out again reads the transcripts, which would
        // hold up the next hover. Otherwise the code lenses an editor
        // already shows may be out of date.
        let fingerprint = index.fingerprint();
        let same = project.index.is_some() && project.fingerprint == fingerprint;
        let changed = project.index.is_some() && !same;
        if !same {
            project.index = Some(Arc::new(index));
            project.fingerprint = fingerprint;
            project.generation += 1;
        }
        let waiting = std::mem::take(&mut project.waiting);
        for (id, uri) in waiting {
            let lenses = self.lenses(&uri);
            self.reply(id, lenses);
        }
        if changed && self.refresh {
            self.asked += 1;
            let id = format!("kennel-refresh-{}", self.asked);
            self.send(json!({"jsonrpc": "2.0", "id": id, "method": "workspace/codeLens/refresh"}));
        }
        // A save during the read.
        if self.projects[&key].read_at.is_none() {
            self.warm_project(key);
        }
    }

    // The file a request names, its text as the editor has it (or as it is
    // on disk when the editor did not send it), and its project's index.
    // The index is None until the first read is done; reading again when
    // it is old happens beside the answer, which uses the old one.
    fn lookup(&mut self, uri: &str) -> Option<Found> {
        let path = match self.docs.get(uri) {
            Some(doc) => doc.path.clone(),
            None => file_of(uri)?,
        };
        self.warm(&path);
        let project = self.projects.get(&project_of(&path))?;
        let Some(index) = project.index.clone() else {
            return Some(Found {
                path,
                origins: Arc::default(),
                index: None,
            });
        };
        let generation = project.generation;
        // A file not open in the editor is answered from disk, and kept
        // the same way, since an editor may ask about one again and again.
        let text: Cow<str> = match self.docs.get(uri) {
            Some(doc) => Cow::Borrowed(&doc.text),
            None => Cow::Owned(String::from_utf8_lossy(&std::fs::read(&path).ok()?).into_owned()),
        };
        let hash = platform::fnv1a(text.as_bytes());
        let known = self.known.get(uri).filter(|k| k.generation == generation);
        let origins = match known {
            Some(known) if known.text == hash => known.origins.clone(),
            _ => {
                let focus = match known {
                    Some(known) => known.focus.clone(),
                    None => index.focus(&path).map(Arc::new),
                };
                let origins = Arc::new(match &focus {
                    Some(focus) => index.origins_by(focus, &text),
                    None => index.origins_in(&path, &text),
                });
                let kept = Known {
                    generation,
                    focus,
                    text: hash,
                    origins: origins.clone(),
                };
                self.known.insert(uri.to_string(), kept);
                origins
            }
        };
        let index = Some(index);
        Some(Found {
            path,
            origins,
            index,
        })
    }

    fn hover(&mut self, id: Value, params: &Value) {
        let uri = params["textDocument"]["uri"].as_str().unwrap_or_default();
        let line = params["position"]["line"].as_u64();
        let (
            Some(line),
            Some(Found {
                path,
                origins,
                index,
            }),
        ) = (line, self.lookup(uri))
        else {
            return self.reply(id, Value::Null);
        };
        let Some(index) = index else {
            let project = self.projects.get(&project_of(&path));
            let reading = project.and_then(|p| p.building.as_ref()).map(|p| p.get());
            let failed = project.is_some_and(|p| p.failed);
            let text = match reading {
                Some((read, total)) if total > 0 => {
                    format!("kennel is reading your sessions ({read} of {total}).")
                }
                None if failed => {
                    "kennel couldn't read your sessions. It tries again on a hover half a minute from now, or when you save."
                        .to_string()
                }
                _ => "kennel is reading your sessions.".to_string(),
            };
            return self.reply(id, markdown(&text));
        };
        let answer = origins
            .get(line as usize)
            .and_then(|o| said(&index, o, &self.setup.home, SystemTime::now()));
        self.reply(id, answer.map_or(Value::Null, |text| markdown(&text)));
    }

    fn code_lens(&mut self, id: Value, params: &Value) {
        let uri = params["textDocument"]["uri"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        let Some(Found { path, index, .. }) = self.lookup(&uri) else {
            return self.reply(id, json!([]));
        };
        if index.is_none() {
            // Answered once the sessions are read (see built), or now when
            // no read is under way: the last one failed.
            match self.projects.get_mut(&project_of(&path)) {
                Some(project) if project.building.is_some() => project.waiting.push((id, uri)),
                _ => self.reply(id, json!([])),
            }
            return;
        }
        let lenses = self.lenses(&uri);
        self.reply(id, lenses);
    }

    // One lens over the first line of each run of lines a session wrote,
    // when kennel is sure which.
    fn lenses(&mut self, uri: &str) -> Value {
        let Some(Found {
            origins,
            index: Some(index),
            ..
        }) = self.lookup(uri)
        else {
            return json!([]);
        };
        let now = SystemTime::now();
        let lenses: Vec<Value> = index
            .spans(&origins, None)
            .iter()
            .filter(|s| why::sure(s.confidence))
            .filter_map(|span| {
                let edit = &index.edits()[span.edit?];
                let session = &index.sessions()[edit.session].session;
                let mut title = format!("{} {}", session.provider.label(), why::ago(edit.at, now));
                if let Some(prompt) = index.prompt(edit) {
                    title.push_str(": ");
                    title.push_str(&text::fit(&mask_secrets(prompt), LENS_PROMPT));
                }
                let line = span.start - 1;
                Some(json!({
                    "range": {"start": {"line": line, "character": 0},
                              "end": {"line": line, "character": 0}},
                    "command": {"title": title, "command": OPEN, "arguments": [uri, line]},
                }))
            })
            .collect();
        Value::Array(lenses)
    }

    // `kennel.open URI LINE`: the session that wrote that line, opened in
    // the running kennel. Which session is worked out here again, never
    // taken from the editor, so the command can't open anything else.
    fn execute(&mut self, id: Value, params: &Value) {
        if params["command"].as_str() != Some(OPEN) {
            return self.error(id, INVALID_PARAMS, "kennel only knows kennel.open");
        }
        let args = &params["arguments"];
        let (Some(uri), Some(line)) = (args[0].as_str(), args[1].as_u64()) else {
            return self.error(
                id,
                INVALID_PARAMS,
                "kennel.open takes a file's uri and a line",
            );
        };
        let uri = uri.to_string();
        let (resume, place) = match self.session_at(&uri, line as usize) {
            Ok(found) => found,
            Err(message) => return self.opened(id, Err(message)),
        };
        // The doorbell can wait a while on a kennel that is stuck, so it is
        // rung beside the loop, which goes on answering the editor.
        let open = self.setup.open.clone();
        let tx = self.tx.clone();
        thread::spawn(move || {
            let outcome = match open(&resume) {
                Answer::Done => Ok(format!("Opened session {} in kennel.", resume.id)),
                Answer::AsksYou => Ok(format!(
                    "kennel asks in its window before it opens session {}, since this editor \
                     runs in one of its tabs.",
                    resume.id
                )),
                Answer::Refused(why) if why == doorbell::UNKNOWN => Err(
                    "The running kennel is older than this. Resume the session with Open a session there."
                        .into(),
                ),
                Answer::Refused(why) => Err(format!("kennel said: {why}")),
                Answer::Nobody => Err(format!(
                    "kennel is not running. Start it and try again, or run kennel-desktop why {place} --open"
                )),
                Answer::Silent | Answer::Quit(_) => Err("kennel did not answer in time.".into()),
            };
            let _ = tx.send(Event::Opened(id, outcome));
        });
    }

    // What came of opening a session: shown before the answer, so an editor
    // that waits on the answer has it by then.
    fn opened(&mut self, id: Value, outcome: Result<String, String>) {
        let (error, message) = match outcome {
            Ok(message) => (false, message),
            Err(message) => (true, message),
        };
        self.show(error, &message);
        self.reply(id, Value::Null);
    }

    // The session that wrote line `line` of `uri`, checked, and the line as
    // `why` takes it.
    fn session_at(&mut self, uri: &str, line: usize) -> Result<(Resume, String), String> {
        let Some(Found {
            path,
            origins,
            index: Some(index),
        }) = self.lookup(uri)
        else {
            return Err("kennel is still reading your sessions. Try again in a moment.".into());
        };
        let edit = origins
            .get(line)
            .filter(|o| why::sure(o.confidence))
            .and_then(|o| o.edit)
            .ok_or("kennel can't tell which session wrote that line.")?;
        let resume = why::resume(&index, edit);
        resume
            .check()
            .map_err(|err| format!("kennel can't open that session: {err}."))?;
        let place = format!("{}:{}", paths::tilde(&path, &self.setup.home), line + 1);
        Ok((resume, place))
    }
}

// The file a `file:` URI names, resolved as the transcripts name it.
fn file_of(uri: &str) -> Option<PathBuf> {
    platform::uri_path(uri).map(|p| core::canonical(&p))
}

// The folder a file's index is built for: its clone, so the clone and all
// its worktrees share one, or its own folder outside a git checkout.
fn project_of(path: &Path) -> PathBuf {
    project_in(path.parent().unwrap_or(path))
}

fn project_in(dir: &Path) -> PathBuf {
    Checkout::find(dir).map_or_else(|| dir.to_path_buf(), |c| c.main())
}

// A hover's words for one line: None when no session kennel can see wrote
// it, "unknown" when kennel isn't sure enough to name one or couldn't tell.
fn said(index: &Index, origin: &Origin, home: &Path, now: SystemTime) -> Option<String> {
    let Some(i) = origin.edit else {
        return origin.rough.then(|| {
            "kennel: unknown. This long file's diff ran out of time, so kennel couldn't tell which session wrote this."
                .to_string()
        });
    };
    let edit = &index.edits()[i];
    if let Some(unread) = origin.edit.and_then(|i| index.unread_of(i)) {
        return Some(format!(
            "kennel: unknown. {}, so kennel won't say which session wrote this.",
            unread.message()
        ));
    }
    if !why::sure(origin.confidence) {
        return Some(
            "kennel: unknown. More than one session wrote this text, so kennel won't guess which."
                .to_string(),
        );
    }
    let session = &index.sessions()[edit.session].session;
    let mut text = format!(
        "**{}** wrote this {} ({})",
        session.provider.label(),
        why::ago(edit.at, now),
        origin.confidence.label()
    );
    if let Some(prompt) = index.prompt(edit) {
        let prompt = text::fit(&mask_secrets(prompt), PROMPT);
        text.push_str(&format!("\n\nYou asked: {}", escape(&prompt)));
    }
    text.push_str(&format!(
        "\n\nSession {} in {}",
        escape(&session.id),
        escape(&paths::tilde(&session.cwd, home))
    ));
    Some(text)
}

fn markdown(text: &str) -> Value {
    json!({"contents": {"kind": "markdown", "value": text}})
}

// Text from a transcript, shown as itself: every mark markdown reads is
// escaped, so a prompt can't make a link or an image in the editor.
fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if c.is_ascii_punctuation() {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::io::{PipeReader, PipeWriter};
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    use kennel::provider::Provider;
    use kennel::sessions;

    use super::*;

    // An editor on the other end of two pipes.
    struct Editor {
        to: PipeWriter,
        from: BufReader<PipeReader>,
        server: thread::JoinHandle<bool>,
        next: i64,
        // What the server sent that was not an answer: messages to show,
        // requests to refresh.
        heard: Vec<Value>,
    }

    impl Editor {
        fn start(setup: Setup) -> Editor {
            let (input, to) = io::pipe().unwrap();
            let (from, output) = io::pipe().unwrap();
            let server = thread::spawn(move || serve(BufReader::new(input), output, setup));
            Editor {
                to,
                from: BufReader::new(from),
                server,
                next: 0,
                heard: Vec::new(),
            }
        }

        fn write(&mut self, message: Value) {
            write_message(&mut self.to, &message).unwrap();
        }

        fn notify(&mut self, method: &str, params: Value) {
            self.write(json!({"jsonrpc": "2.0", "method": method, "params": params}));
        }

        fn send(&mut self, method: &str, params: Value) -> i64 {
            self.next += 1;
            let id = self.next;
            self.write(json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
            id
        }

        // The answer to request `id`, keeping what else came first.
        fn answer(&mut self, id: i64) -> Value {
            loop {
                let message = read_message(&mut self.from).unwrap().unwrap().unwrap();
                if message["id"] == json!(id) && message.get("method").is_none() {
                    return message;
                }
                self.heard.push(message);
            }
        }

        fn ask(&mut self, method: &str, params: Value) -> Value {
            let id = self.send(method, params);
            self.answer(id)
        }

        fn initialize(&mut self, root: &Path) {
            let answer = self.ask(
                "initialize",
                json!({"rootUri": uri(root), "capabilities": {}}),
            );
            assert_eq!(answer["result"]["capabilities"]["hoverProvider"], true);
            self.notify("initialized", json!({}));
        }

        fn open(&mut self, file: &Path, text: &str) {
            self.notify(
                "textDocument/didOpen",
                json!({"textDocument": {"uri": uri(file), "languageId": "rust", "version": 1, "text": text}}),
            );
        }

        // A hover, asked until the first read of the sessions is done.
        fn hover(&mut self, file: &Path, line: u64) -> Value {
            for _ in 0..500 {
                let answer = self.ask(
                    "textDocument/hover",
                    json!({"textDocument": {"uri": uri(file)}, "position": {"line": line, "character": 0}}),
                );
                let text = answer["result"]["contents"]["value"].as_str().unwrap_or("");
                if !text.contains("reading your sessions") {
                    return answer["result"].clone();
                }
                thread::sleep(Duration::from_millis(10));
            }
            panic!("the sessions were never read");
        }

        fn hover_text(&mut self, file: &Path, line: u64) -> String {
            self.hover(file, line)["contents"]["value"]
                .as_str()
                .unwrap_or("")
                .to_string()
        }

        fn stop(mut self) -> bool {
            let answer = self.ask("shutdown", Value::Null);
            assert_eq!(answer["result"], Value::Null);
            self.notify("exit", Value::Null);
            self.server.join().unwrap()
        }
    }

    // As an editor writes it: `/` between names, and on Windows a slash
    // before the drive (`file:///C:/a`).
    fn uri(path: &Path) -> String {
        let text = (path.components())
            .filter(|c| !matches!(c, std::path::Component::RootDir))
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join("/")
            .replace('%', "%25")
            .replace(' ', "%20");
        format!("file:///{text}")
    }

    // A fake home with a project and hand-written Claude sessions.
    struct Home {
        dir: tempfile::TempDir,
        clock: i64,
    }

    impl Home {
        fn new() -> Home {
            Home {
                dir: tempfile::tempdir().unwrap(),
                clock: 0,
            }
        }

        fn folder(&self, name: &str) -> PathBuf {
            let dir = self.dir.path().join(name);
            fs::create_dir_all(&dir).unwrap();
            core::canonical(&dir)
        }

        fn setup(&self, opened: Arc<Mutex<Vec<Resume>>>, answer: fn() -> Answer) -> Setup {
            Setup {
                roots: vec![Roots::home(self.dir.path())],
                home: core::canonical(self.dir.path()),
                open: Arc::new(move |resume| {
                    opened.lock().unwrap().push(resume.clone());
                    answer()
                }),
                build: Index::build_with,
            }
        }

        fn tick(&mut self) -> String {
            self.clock += 1;
            why::iso((1_790_000_000 + self.clock) * 1000)
        }

        // A claude session in `cwd` that, asked `prompt`, wrote `content` to
        // `file`.
        fn wrote(&mut self, cwd: &Path, id: &str, prompt: &str, file: &Path, content: &str) {
            fs::write(file, content).unwrap();
            let input = json!({"file_path": file, "content": content});
            let outcome = json!({"type": "create", "filePath": file, "content": content,
                "structuredPatch": [], "originalFile": null});
            self.call(cwd, id, prompt, "Write", input, outcome);
        }

        // An edit as an older Claude logged it: only that it worked, so it
        // is found by the text it put in.
        fn edited(
            &mut self,
            cwd: &Path,
            id: &str,
            prompt: &str,
            file: &Path,
            old: &str,
            new: &str,
        ) {
            let input = json!({"file_path": file, "old_string": old, "new_string": new});
            self.call(cwd, id, prompt, "Edit", input, json!("ok"));
        }

        fn call(
            &mut self,
            cwd: &Path,
            id: &str,
            prompt: &str,
            tool: &str,
            input: Value,
            outcome: Value,
        ) {
            let project = self
                .dir
                .path()
                .join(".claude/projects")
                .join(sessions::project_name(cwd));
            fs::create_dir_all(&project).unwrap();
            let call = format!("{id}-{}", self.clock);
            let lines = [
                json!({"type": "user", "timestamp": self.tick(), "cwd": cwd,
                    "message": {"role": "user", "content": prompt}}),
                json!({"type": "assistant", "timestamp": self.tick(), "cwd": cwd,
                    "message": {"role": "assistant", "content": [{"type": "tool_use", "id": call,
                        "name": tool, "input": input}]}}),
                json!({"type": "user", "timestamp": self.tick(), "message": {"role": "user",
                    "content": [{"type": "tool_result", "tool_use_id": call, "content": "ok"}]},
                    "toolUseResult": outcome}),
            ];
            let text: Vec<String> = lines.iter().map(Value::to_string).collect();
            let path = project.join(format!("{id}.jsonl"));
            let mut old = fs::read_to_string(&path).unwrap_or_default();
            old.push_str(&(text.join("\n") + "\n"));
            fs::write(path, old).unwrap();
        }
    }

    fn quiet() -> Answer {
        Answer::Done
    }

    #[test]
    fn a_hover_says_which_session_wrote_the_line_and_what_you_asked() {
        let mut home = Home::new();
        let api = home.folder("api");
        let file = api.join("router.rs");
        home.wrote(
            &api,
            "aaaa-0001",
            "add a router",
            &file,
            "fn route() {\n    serve();\n}\n",
        );
        let mut editor = Editor::start(home.setup(Arc::default(), quiet));
        editor.initialize(&api);
        editor.open(&file, "fn route() {\n    serve();\n}\n");
        let text = editor.hover_text(&file, 1);
        assert!(text.starts_with("**claude** wrote this "), "{text}");
        assert!(text.contains("(exact)"), "{text}");
        assert!(text.contains("You asked: add a router"), "{text}");
        assert!(text.contains("aaaa\\-0001"), "{text}");
        assert!(editor.stop());
    }

    #[test]
    fn a_line_kennel_couldnt_place_says_so_rather_than_nothing() {
        let home = Home::new();
        let index = Index::build(&[], home.dir.path(), &Cache::default());
        let origin = |rough| Origin {
            edit: None,
            confidence: kennel::edits::Confidence::Unknown,
            rough,
        };
        let (path, now) = (home.dir.path(), SystemTime::now());
        assert_eq!(said(&index, &origin(false), path, now), None);
        let hover = said(&index, &origin(true), path, now).unwrap();
        assert!(hover.contains("couldn't tell which session"), "{hover}");
    }

    #[test]
    fn a_line_you_typed_in_the_editor_gets_no_hover() {
        let mut home = Home::new();
        let api = home.folder("api");
        let file = api.join("a.rs");
        home.wrote(&api, "aaaa-0001", "write a", &file, "fn a() {}\n");
        let mut editor = Editor::start(home.setup(Arc::default(), quiet));
        editor.initialize(&api);
        // Not saved: the editor's copy is what counts.
        editor.open(&file, "// mine, not saved yet\nfn a() {}\n");
        assert_eq!(editor.hover(&file, 0), Value::Null);
        assert!(editor.hover_text(&file, 1).contains("You asked: write a"));
        // A line past the end, and a document that is not a file.
        assert_eq!(editor.hover(&file, 40), Value::Null);
        let answer = editor.ask(
            "textDocument/hover",
            json!({"textDocument": {"uri": "untitled:1"}, "position": {"line": 0, "character": 0}}),
        );
        assert_eq!(answer["result"], Value::Null);
        assert!(editor.stop());
    }

    #[test]
    fn text_two_sessions_both_wrote_is_unknown_not_a_guess() {
        let mut home = Home::new();
        let api = home.folder("api");
        let file = api.join("lib.rs");
        let handler = "pub fn handle_request(req: Request) {";
        fs::write(
            &file,
            format!("pub fn old() {{}}\n{handler}\n    route(req);\n}}\n"),
        )
        .unwrap();
        // Two sessions put in the same handler, and neither logged where.
        let new = format!("pub fn old() {{}}\n{handler}\n    route(req);\n}}");
        home.edited(&api, "aaaa-0001", "first", &file, "pub fn old() {}", &new);
        home.edited(&api, "bbbb-0002", "second", &file, "pub fn old() {}", &new);
        let opened: Arc<Mutex<Vec<Resume>>> = Arc::default();
        let mut editor = Editor::start(home.setup(opened.clone(), quiet));
        editor.initialize(&api);
        let text = editor.hover_text(&file, 1);
        assert!(text.starts_with("kennel: unknown."), "{text}");
        assert!(
            !text.contains("first") && !text.contains("second"),
            "{text}"
        );
        let lenses = editor.ask(
            "textDocument/codeLens",
            json!({"textDocument": {"uri": uri(&file)}}),
        );
        assert_eq!(lenses["result"], json!([]));
        editor.ask(
            "workspace/executeCommand",
            json!({"command": OPEN, "arguments": [uri(&file), 1]}),
        );
        assert!(opened.lock().unwrap().is_empty());
        assert!(editor.stop());
    }

    #[test]
    fn code_lenses_open_the_session_that_wrote_each_run_of_lines() {
        let mut home = Home::new();
        let api = home.folder("api");
        let file = api.join("lib.rs");
        let text = "fn a() {}\nfn b() {}\n";
        home.wrote(&api, "aaaa-0001", "write lib", &file, text);
        let opened: Arc<Mutex<Vec<Resume>>> = Arc::default();
        let mut editor = Editor::start(home.setup(opened.clone(), quiet));
        editor.initialize(&api);
        editor.open(&file, text);
        // Asked before the sessions are read, it is answered once they are.
        let lenses = editor.ask(
            "textDocument/codeLens",
            json!({"textDocument": {"uri": uri(&file)}}),
        );
        let lenses = lenses["result"].as_array().unwrap().clone();
        assert_eq!(lenses.len(), 1, "{lenses:?}");
        let command = &lenses[0]["command"];
        let title = command["title"].as_str().unwrap();
        assert!(
            title.starts_with("claude ") && title.ends_with(": write lib"),
            "{title}"
        );
        assert_eq!(command["command"], OPEN);
        let answer = editor.ask(
            "workspace/executeCommand",
            json!({"command": OPEN, "arguments": command["arguments"]}),
        );
        assert_eq!(answer["result"], Value::Null);
        let opened = opened.lock().unwrap().clone();
        assert_eq!(opened.len(), 1);
        assert_eq!(opened[0].provider, Provider::Claude);
        assert_eq!(opened[0].id, "aaaa-0001");
        assert_eq!(opened[0].dir, api);
        let shown = editor.heard.last().unwrap();
        assert_eq!(shown["method"], "window/showMessage");
        assert_eq!(
            shown["params"]["message"],
            "Opened session aaaa-0001 in kennel."
        );
        assert!(editor.stop());
    }

    #[test]
    fn opening_a_line_nobody_wrote_opens_nothing() {
        let mut home = Home::new();
        let api = home.folder("api");
        let file = api.join("lib.rs");
        home.wrote(&api, "aaaa-0001", "write lib", &file, "fn a() {}\n");
        let opened: Arc<Mutex<Vec<Resume>>> = Arc::default();
        let mut editor = Editor::start(home.setup(opened.clone(), quiet));
        editor.initialize(&api);
        editor.open(&file, "// mine\nfn a() {}\n");
        editor.hover(&file, 1);
        editor.ask(
            "workspace/executeCommand",
            json!({"command": OPEN, "arguments": [uri(&file), 0]}),
        );
        assert!(opened.lock().unwrap().is_empty());
        let shown = editor.heard.last().unwrap();
        assert_eq!(shown["params"]["type"], 1);
        assert_eq!(
            shown["params"]["message"],
            "kennel can't tell which session wrote that line."
        );
        // Arguments that are not a file and a line are refused outright.
        let answer = editor.ask(
            "workspace/executeCommand",
            json!({"command": OPEN, "arguments": [{"id": "aaaa-0001"}]}),
        );
        assert_eq!(answer["error"]["code"], INVALID_PARAMS);
        assert!(opened.lock().unwrap().is_empty());
        assert!(editor.stop());
    }

    #[test]
    fn with_kennel_not_running_opening_says_how_to_start_it() {
        let mut home = Home::new();
        let api = home.folder("api");
        let file = api.join("lib.rs");
        home.wrote(&api, "aaaa-0001", "write lib", &file, "fn a() {}\n");
        let mut editor = Editor::start(home.setup(Arc::default(), || Answer::Nobody));
        editor.initialize(&api);
        editor.hover(&file, 0);
        editor.ask(
            "workspace/executeCommand",
            json!({"command": OPEN, "arguments": [uri(&file), 0]}),
        );
        let message = editor.heard.last().unwrap()["params"]["message"]
            .as_str()
            .unwrap()
            .to_string();
        assert!(message.starts_with("kennel is not running."), "{message}");
        assert!(
            message.ends_with(&crate::shown("why ~/api/lib.rs:1 --open")),
            "{message}"
        );
        assert!(editor.stop());
    }

    #[test]
    fn a_save_reads_the_sessions_again() {
        let mut home = Home::new();
        let api = home.folder("api");
        let file = api.join("lib.rs");
        home.wrote(&api, "aaaa-0001", "first", &file, "fn a() {}\n");
        let mut editor = Editor::start(home.setup(Arc::default(), quiet));
        editor.initialize(&api);
        editor.open(&file, "fn a() {}\n");
        assert!(editor.hover_text(&file, 0).contains("You asked: first"));
        // The agent writes the file again, and the editor saves its copy.
        let text = "fn a() {}\nfn b() {}\n";
        home.wrote(&api, "aaaa-0001", "add b", &file, text);
        editor.notify(
            "textDocument/didChange",
            json!({"textDocument": {"uri": uri(&file), "version": 2}, "contentChanges": [{"text": text}]}),
        );
        editor.notify(
            "textDocument/didSave",
            json!({"textDocument": {"uri": uri(&file)}}),
        );
        let mut said = String::new();
        for _ in 0..500 {
            said = editor.hover_text(&file, 1);
            if said.contains("You asked: add b") {
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }
        assert!(said.contains("You asked: add b"), "{said}");
        assert!(editor.stop());
    }

    #[test]
    fn a_read_that_finds_nothing_new_keeps_what_was_worked_out() {
        let mut home = Home::new();
        let api = home.folder("api");
        let file = api.join("lib.rs");
        home.wrote(&api, "aaaa-0001", "first", &file, "fn a() {}\n");
        // The server driven by hand, so this test decides when each read
        // lands. Fresh, so a lookup starts no read of its own.
        let (tx, _rx) = mpsc::channel();
        let mut server = Server::new(Vec::new(), home.setup(Arc::default(), quiet), tx);
        server.refresh = true;
        let key = project_of(&file);
        let project = Project {
            read_at: Some(Instant::now()),
            ..Project::default()
        };
        server.projects.insert(key.clone(), project);
        let roots = vec![Roots::home(home.dir.path())];
        let read = |key: &Path| Some(Index::build(&roots, key, &Cache::default()));
        let uri = uri(&file);
        server.built(key.clone(), read(&key));
        let first = server.lookup(&uri).unwrap().origins;
        // The read every FRESH, which finds the same sessions.
        server.built(key.clone(), read(&key));
        let again = server.lookup(&uri).unwrap().origins;
        assert!(Arc::ptr_eq(&again, &first), "the file was worked out again");
        assert!(server.out.is_empty(), "the editor was asked to refresh");
        // A read that finds a new edit works the file out again and asks
        // the editor for its code lenses again.
        home.wrote(&api, "aaaa-0001", "add b", &file, "fn a() {}\nfn b() {}\n");
        server.built(key.clone(), read(&key));
        let sent = String::from_utf8(server.out.clone()).unwrap();
        assert!(sent.contains("workspace/codeLens/refresh"), "{sent}");
        let after = server.lookup(&uri).unwrap().origins;
        assert!(!Arc::ptr_eq(&after, &first));
    }

    // The hover on `line` once it says `want`, or the last one.
    fn hover_until(editor: &mut Editor, file: &Path, line: u64, want: &str) -> String {
        let mut said = String::new();
        for _ in 0..500 {
            said = editor.hover_text(file, line);
            if said.contains(want) {
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }
        said
    }

    static READS: AtomicUsize = AtomicUsize::new(0);
    static LET_GO: AtomicBool = AtomicBool::new(false);

    // The first read is done but held back until LET_GO, as a slow one is.
    fn held_back(roots: &[Roots], key: &Path, cache: &Cache, progress: &Progress) -> Index {
        let index = Index::build_with(roots, key, cache, progress);
        if READS.fetch_add(1, Ordering::SeqCst) == 0 {
            while !LET_GO.load(Ordering::SeqCst) {
                thread::sleep(Duration::from_millis(5));
            }
        }
        index
    }

    #[test]
    fn a_save_while_the_sessions_are_read_reads_them_again_after() {
        let mut home = Home::new();
        let api = home.folder("api");
        let file = api.join("lib.rs");
        home.wrote(&api, "aaaa-0001", "first", &file, "fn a() {}\n");
        let setup = Setup {
            build: held_back,
            ..home.setup(Arc::default(), quiet)
        };
        let mut editor = Editor::start(setup);
        editor.initialize(&api);
        for _ in 0..2000 {
            if READS.load(Ordering::SeqCst) > 0 {
                break;
            }
            thread::sleep(Duration::from_millis(5));
        }
        assert!(
            READS.load(Ordering::SeqCst) > 0,
            "the first read never began"
        );
        // The first read is past the transcripts when the agent writes
        // again and the editor saves.
        let text = "fn a() {}\nfn b() {}\n";
        home.wrote(&api, "aaaa-0001", "add b", &file, text);
        editor.open(&file, text);
        editor.notify(
            "textDocument/didSave",
            json!({"textDocument": {"uri": uri(&file)}}),
        );
        LET_GO.store(true, Ordering::SeqCst);
        // The second read starts as soon as the first is done, with no
        // request to set it off.
        for _ in 0..500 {
            if READS.load(Ordering::SeqCst) == 2 {
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(READS.load(Ordering::SeqCst), 2);
        let said = hover_until(&mut editor, &file, 1, "You asked: add b");
        assert!(said.contains("You asked: add b"), "{said}");
        assert!(editor.stop());
    }

    static FAILED: AtomicBool = AtomicBool::new(false);

    // Panics the first time, as a read that hits a bug would.
    fn fails_once(roots: &[Roots], key: &Path, cache: &Cache, progress: &Progress) -> Index {
        if !FAILED.swap(true, Ordering::SeqCst) {
            panic!("a read that went wrong");
        }
        Index::build_with(roots, key, cache, progress)
    }

    #[test]
    fn a_read_that_fails_says_so_and_a_save_tries_again() {
        let mut home = Home::new();
        let api = home.folder("api");
        let file = api.join("lib.rs");
        home.wrote(&api, "aaaa-0001", "write lib", &file, "fn a() {}\n");
        let setup = Setup {
            build: fails_once,
            ..home.setup(Arc::default(), quiet)
        };
        let mut editor = Editor::start(setup);
        editor.initialize(&api);
        editor.open(&file, "fn a() {}\n");
        let said = editor.hover_text(&file, 0);
        assert!(said.contains("couldn't read your sessions"), "{said}");
        // Code lenses are answered, not kept waiting for a read that ended.
        let lenses = editor.ask(
            "textDocument/codeLens",
            json!({"textDocument": {"uri": uri(&file)}}),
        );
        assert_eq!(lenses["result"], json!([]));
        editor.notify(
            "textDocument/didSave",
            json!({"textDocument": {"uri": uri(&file)}}),
        );
        let said = hover_until(&mut editor, &file, 0, "You asked: write lib");
        assert!(said.contains("You asked: write lib"), "{said}");
        assert!(editor.stop());
    }

    static ANSWER: AtomicBool = AtomicBool::new(false);

    fn slow() -> Answer {
        while !ANSWER.load(Ordering::SeqCst) {
            thread::sleep(Duration::from_millis(5));
        }
        Answer::Done
    }

    #[test]
    fn a_slow_kennel_does_not_hold_up_the_editor() {
        let mut home = Home::new();
        let api = home.folder("api");
        let file = api.join("lib.rs");
        home.wrote(&api, "aaaa-0001", "write lib", &file, "fn a() {}\n");
        let mut editor = Editor::start(home.setup(Arc::default(), slow));
        editor.initialize(&api);
        editor.open(&file, "fn a() {}\n");
        editor.hover(&file, 0);
        let open = editor.send(
            "workspace/executeCommand",
            json!({"command": OPEN, "arguments": [uri(&file), 0]}),
        );
        // A hover is answered while kennel has yet to.
        assert!(editor.hover_text(&file, 0).contains("You asked: write lib"));
        assert!(!editor.heard.iter().any(|m| m["id"] == json!(open)));
        ANSWER.store(true, Ordering::SeqCst);
        assert_eq!(editor.answer(open)["result"], Value::Null);
        assert!(editor.stop());
    }

    #[test]
    fn the_protocol_is_kept_before_and_after_the_work() {
        let home = Home::new();
        let mut editor = Editor::start(home.setup(Arc::default(), quiet));
        let early = editor.ask("textDocument/hover", json!({}));
        assert_eq!(early["error"]["code"], NOT_INITIALIZED);
        // Not JSON: said so, and the server goes on.
        editor
            .to
            .write_all(b"Content-Length: 5\r\n\r\n{nope")
            .unwrap();
        let answer = read_message(&mut editor.from).unwrap().unwrap().unwrap();
        assert_eq!(answer["error"]["code"], PARSE_ERROR);
        editor.initialize(home.dir.path());
        let unknown = editor.ask("textDocument/definition", json!({}));
        assert_eq!(unknown["error"]["code"], METHOD_NOT_FOUND);
        let shut = editor.ask("shutdown", Value::Null);
        assert_eq!(shut["result"], Value::Null);
        let late = editor.ask("textDocument/hover", json!({}));
        assert_eq!(late["error"]["code"], INVALID_REQUEST);
        editor.notify("exit", Value::Null);
        assert!(editor.server.join().unwrap());
    }

    #[test]
    fn exit_without_shutdown_or_a_closed_input_is_not_clean() {
        let home = Home::new();
        let mut editor = Editor::start(home.setup(Arc::default(), quiet));
        editor.initialize(home.dir.path());
        editor.notify("exit", Value::Null);
        assert!(!editor.server.join().unwrap());
        let editor = Editor::start(home.setup(Arc::default(), quiet));
        drop(editor.to);
        assert!(!editor.server.join().unwrap());
    }

    #[test]
    fn prompts_show_as_text_and_secrets_stay_hidden() {
        let mut home = Home::new();
        let api = home.folder("api");
        let file = api.join("a.rs");
        let key = "sk-ant-api03-abcdefghijklmnopqrstuvwxyz0123456789";
        let prompt = format!("use [this](https://example.com) and ![x](y) with {key}");
        home.wrote(&api, "aaaa-0001", &prompt, &file, "fn a() {}\n");
        let mut editor = Editor::start(home.setup(Arc::default(), quiet));
        editor.initialize(&api);
        let text = editor.hover_text(&file, 0);
        assert!(!text.contains(key), "{text}");
        assert!(
            text.contains(r"\[this\]\(https\:\/\/example\.com\)"),
            "{text}"
        );
        assert!(text.contains(r"\!\[x\]\(y\)"), "{text}");
        assert!(editor.stop());
    }

    #[test]
    fn headers_are_read_in_any_case_and_order() {
        let body = br#"{"jsonrpc":"2.0","method":"exit"}"#;
        let message = format!(
            "content-type: application/vscode-jsonrpc; charset=utf-8\r\ncontent-length: {}\r\n\r\n",
            body.len()
        );
        let mut input = io::Cursor::new([message.as_bytes(), body].concat());
        let read = read_message(&mut input).unwrap().unwrap().unwrap();
        assert_eq!(read["method"], "exit");
        assert!(read_message(&mut input).unwrap().is_none());
    }
}
