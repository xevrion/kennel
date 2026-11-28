// `kennel-desktop log [FOLDER] [--since 2d] [--file F] [--json]`, or
// `--markdown` for receipts to paste into a pull request: what the
// claude and codex sessions on this machine did in a project, newest first,
// the way `git log` lists commits. Each entry is one thing you asked a
// session, with the files its answer changed and the commands it ran, read
// from their transcripts (kennel::edits for the edits, kennel::facts for the
// commands). Read only, like `why`.
//
// A command an agent ran is never left out for being one of many, long, or
// run by an agent the session started: what a destructive one did is what
// people come here to find.

use std::collections::HashMap;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::AtomicBool;
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

use kennel::edits::{Cache, Change, Index};
use kennel::facts::{self, Commands};
use kennel::launch::Roots;
use kennel::provider::Provider;
use kennel::receipt::{self, Did, Lines, Ran, Receipt};
use kennel::sessions;
use kennel::text::{self, mask_command, mask_secrets};
use kennel::{launch, paths, platform as core};
use serde_json::{Value, json};

use crate::platform;
use crate::why;

pub const ARG: &str = "log";

// The width a prompt is wrapped to, and the lines of it shown.
const WIDTH: usize = 76;
const PROMPT_LINES: usize = 3;
// Transcripts read at once for their commands.
const THREADS: usize = 8;

pub const USAGE: &str = "\
usage: kennel-desktop log [FOLDER] [--since TIME] [--until TIME] [--file FILE]
                          [--json | --markdown]

What the claude and codex sessions on this machine did in FOLDER's project
(default: the current folder), newest first: each thing you asked a session,
with the files its answer changed and every command it ran. Read from the
sessions' transcripts; nothing is changed.

--since TIME  only what happened since TIME: 90m, 6h, 2d or 1w ago, or a day
              such as 2026-11-01
--until TIME  only what happened before TIME, said the same way; a day
              means up to its start
--file FILE   only the changes to FILE, which may be gone by now, and the
              commands that name it or ran in the same answer; a relative
              FILE is from FOLDER when one is given
--json        the same as JSON, for scripts and editors
--markdown    the same as Markdown, a receipt for each thing you asked, to
              paste into a pull request";

#[derive(Debug, PartialEq)]
struct Ask {
    folder: Option<PathBuf>,
    since: Option<String>,
    until: Option<String>,
    file: Option<PathBuf>,
    json: bool,
    markdown: bool,
}

fn parse(args: impl IntoIterator<Item = String>) -> Result<Option<Ask>, String> {
    let mut ask = Ask {
        folder: None,
        since: None,
        until: None,
        file: None,
        json: false,
        markdown: false,
    };
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        let mut value = |name: &str, inline: Option<&str>| match inline {
            Some(v) => Ok(v.to_string()),
            None => args.next().ok_or(format!("{name} needs a value")),
        };
        let (name, inline) = match arg.split_once('=') {
            Some((name, v)) if name.starts_with("--") => (name, Some(v)),
            _ => (arg.as_str(), None),
        };
        match name {
            "-h" | "--help" => return Ok(None),
            "--json" if inline.is_none() => ask.json = true,
            "--markdown" if inline.is_none() => ask.markdown = true,
            "--since" => ask.since = Some(value(name, inline)?),
            "--until" => ask.until = Some(value(name, inline)?),
            "--file" => ask.file = Some(PathBuf::from(value(name, inline)?)),
            _ if arg.starts_with('-') => return Err(format!("unknown option {arg}")),
            _ if ask.folder.is_some() => return Err("one folder at a time".into()),
            _ => ask.folder = Some(PathBuf::from(arg)),
        }
    }
    if ask.json && ask.markdown {
        return Err("--json or --markdown, not both".into());
    }
    Ok(Some(ask))
}

// `--since` as unix milliseconds: a span back from `now`, or the start of a
// local day. `midnight` turns a day into its first second, by the system's
// clock rules.
pub(crate) fn since(
    text: &str,
    now: i64,
    midnight: impl Fn(i32, i32, i32) -> Option<i64>,
) -> Result<i64, String> {
    let bad = || format!("--since {text}: say 90m, 6h, 2d, 1w or a day like 2026-11-01");
    let mut day = text.splitn(3, '-').map(|n| n.parse::<i32>().ok());
    if let (Some(Some(y)), Some(Some(m)), Some(Some(d))) = (day.next(), day.next(), day.next()) {
        if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
            return Err(bad());
        }
        return midnight(y, m, d).map(|secs| secs * 1000).ok_or_else(bad);
    }
    let split = text.find(|c: char| !c.is_ascii_digit()).ok_or_else(bad)?;
    let (n, unit) = text.split_at(split);
    let n: i64 = n.parse().map_err(|_| bad())?;
    let minutes = match unit {
        "m" | "min" => 1,
        "h" => 60,
        "d" => 60 * 24,
        "w" => 60 * 24 * 7,
        _ => return Err(bad()),
    };
    Ok(now.saturating_sub(n.saturating_mul(minutes * 60_000)))
}

// What to list.
struct Filter {
    // Unix milliseconds; nothing before `from` or after `to`.
    from: i64,
    to: i64,
    // One session by its id: only what it did (the desktop's receipts).
    session: Option<String>,
    // Inside the project: the folder asked about, as a path from its
    // checkout's top, so the same folder in a worktree counts too.
    under: Option<PathBuf>,
    // One file, from its checkout's top: only edits to it.
    file: Option<PathBuf>,
    // Its home folder, as `~` in commands.
    home: PathBuf,
}

// One thing you asked a session, and what came of it.
#[derive(Debug)]
struct Entry {
    session: usize,
    // Into the session's prompts; None for work done before any prompt.
    prompt: Option<usize>,
    // When you asked, or when the first change came with no prompt.
    at: i64,
    // The last change or command in it.
    last: i64,
    files: Vec<Changed>,
    commands: Vec<Command>,
}

#[derive(Clone, Debug, PartialEq)]
struct Command {
    at: i64,
    what: String,
    // Run by an agent the session started.
    agent: bool,
    // Typed into a command that was still running.
    typed: bool,
}

struct History {
    // Newest first.
    entries: Vec<Entry>,
    // Transcripts whose commands could not be read to their end, so the
    // history is missing them and says so.
    unread: Vec<PathBuf>,
}

// A transcript read for its commands: a session's own, or one of the
// agents' it started.
struct Source {
    session: usize,
    provider: Provider,
    path: PathBuf,
    own: bool,
}

#[derive(Debug, PartialEq)]
struct Changed {
    // Where it was last changed.
    file: PathBuf,
    edits: usize,
    inserted: usize,
    removed: usize,
    // The last change wrote it whole or took it away.
    last: Change,
    // The first change made it.
    created: bool,
}

pub fn main(args: impl IntoIterator<Item = String>) -> ExitCode {
    let ask = match parse(args) {
        Ok(Some(ask)) => ask,
        Ok(None) => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        Err(err) => {
            eprintln!("kennel-desktop log: {err}\n\n{USAGE}");
            return ExitCode::FAILURE;
        }
    };
    let home = launch::home();
    let here = std::env::current_dir().unwrap_or_else(|_| home.clone());
    let (file, folder) = places(&ask, &here, &home);
    let file = file.as_deref().map(resolved);
    if !folder.is_dir() {
        eprintln!("kennel-desktop log: {} is not a folder", folder.display());
        return ExitCode::FAILURE;
    }
    let folder = core::canonical(&folder);
    let now = now_ms();
    let midnight = |y, m, d| platform::time::to_unix(y, m, d, 0, 0);
    let from = match ask.since.as_deref() {
        Some(text) => match since(text, now, midnight) {
            Ok(from) => from,
            Err(err) => {
                eprintln!("kennel-desktop log: {err}");
                return ExitCode::FAILURE;
            }
        },
        None => i64::MIN,
    };
    let to = match ask.until.as_deref() {
        Some(text) => match since(text, now, midnight) {
            Ok(to) => to,
            Err(err) => {
                eprintln!("kennel-desktop log: {}", err.replace("--since", "--until"));
                return ExitCode::FAILURE;
            }
        },
        None => i64::MAX,
    };
    let roots = why::accounts(&home);
    let index = Index::build(&roots, &folder, &Cache::default());
    let file = match file {
        Some(file) => match index.place(&file) {
            Some((_, rel)) => Some(rel),
            None => {
                eprintln!(
                    "kennel-desktop log: {} is not in {}'s project",
                    file.display(),
                    folder.display()
                );
                return ExitCode::FAILURE;
            }
        },
        None => None,
    };
    let filter = Filter {
        from,
        to,
        session: None,
        // The checkout's top is the whole project.
        under: index
            .place(&folder)
            .map(|(_, rel)| rel)
            .filter(|rel| !rel.as_os_str().is_empty()),
        file,
        home: home.clone(),
    };
    let history = history(&index, &filter, read_commands);
    let mut out = io::stdout().lock();
    // Output that stops being read (`| head`) ends it quietly, as `git log`.
    let _ = match (ask.json, ask.markdown) {
        (true, _) => writeln!(out, "{}", as_json(&index, &folder, &filter, &history)),
        (_, true) => write!(out, "{}", as_markdown(&index, &folder, &filter, &history)),
        _ => print(
            &mut out,
            &index,
            &folder,
            &filter,
            &history,
            SystemTime::now(),
        ),
    };
    ExitCode::SUCCESS
}

// The file and the folder asked about, in full: a relative FOLDER is from
// `here`, and a relative FILE from FOLDER when one is given, as `git -C`
// has it. With only a file named, its own folder says the project.
fn places(ask: &Ask, here: &Path, home: &Path) -> (Option<PathBuf>, PathBuf) {
    let absolute = |p: &Path, from: &Path| {
        let p = paths::expand_home(&p.to_string_lossy(), home);
        if p.is_relative() { from.join(p) } else { p }
    };
    let asked = ask.folder.as_deref().map(|f| absolute(f, here));
    let file = ask
        .file
        .as_deref()
        .map(|f| absolute(f, asked.as_deref().unwrap_or(here)));
    let folder = match (asked, &file) {
        (Some(folder), _) => folder,
        (None, Some(file)) => file.parent().unwrap_or(here).to_path_buf(),
        (None, None) => here.to_path_buf(),
    };
    (file, folder)
}

// A file that may be gone: its folder resolved the way the system resolves
// it, so it is named as the transcripts name it.
fn resolved(file: &Path) -> PathBuf {
    match (file.parent(), file.file_name()) {
        (Some(dir), Some(name)) if !file.exists() => core::canonical(dir).join(name),
        _ => core::canonical(file),
    }
}

pub(crate) fn now_ms() -> i64 {
    ms(SystemTime::now())
}

fn ms(t: SystemTime) -> i64 {
    t.duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

// Every command in each transcript, several at once, since a big project
// has hundreds. One that can't be read comes back None, and its part of
// the history says so (see print).
fn read_commands(sources: &[Source]) -> Vec<Option<Commands>> {
    let stop = AtomicBool::new(false);
    let chunk = sources.len().div_ceil(THREADS).max(1);
    thread::scope(|scope| {
        let parts: Vec<_> = sources
            .chunks(chunk)
            .map(|part| {
                let stop = &stop;
                scope.spawn(move || {
                    part.iter()
                        .map(|s| facts::commands(s.provider, &s.path, stop))
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        parts
            .into_iter()
            .zip(sources.chunks(chunk))
            .flat_map(|(p, part)| p.join().unwrap_or_else(|_| vec![None; part.len()]))
            .collect()
    })
}

// Whether `command` names `place`: it holds it with nothing but a path's
// end on either side, so `api` is in `cd api && make` and `rm -rf ./api/`
// but not in `rapid`.
fn names(command: &str, place: &str) -> bool {
    if place.is_empty() {
        return false;
    }
    let word = |c: char| c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | '/' | '\\');
    command.match_indices(place).any(|(i, _)| {
        let before = &command[..i];
        let after = &command[i + place.len()..];
        let starts = before.chars().next_back().is_none_or(|c| !word(c))
            || before.ends_with("./")
            || before.ends_with(".\\");
        // Or a path inside it.
        let ends = after
            .chars()
            .next()
            .is_none_or(|c| !word(c) || c == '/' || c == '\\');
        starts && ends
    })
}

// The ways a command run in `cwd` can name what `filter` asks about: its
// full path in each checkout, with `~` for the home folder, its path from
// `cwd`, and for a file its name.
fn spellings(index: &Index, filter: &Filter, cwd: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let rel = filter.file.as_ref().or(filter.under.as_ref());
    let targets: Vec<PathBuf> = match rel {
        Some(rel) => index.tops().iter().map(|t| t.join(rel)).collect(),
        None => index.tops().to_vec(),
    };
    for target in targets {
        out.push(target.display().to_string());
        out.push(paths::tilde(&target, &filter.home));
        if let Ok(from_cwd) = target.strip_prefix(cwd) {
            out.push(from_cwd.display().to_string());
        }
    }
    if let Some(name) = filter.file.as_ref().and_then(|f| f.file_name()) {
        out.push(name.to_string_lossy().into_owned());
    }
    out.retain(|s| !s.is_empty() && s != "~");
    out.sort();
    out.dedup();
    out
}

// Every entry that changed a file or ran a command within `filter`, newest
// first. `read` gives each transcript's commands.
fn history(
    index: &Index,
    filter: &Filter,
    read: impl FnOnce(&[Source]) -> Vec<Option<Commands>>,
) -> History {
    let mut entries: Vec<Entry> = Vec::new();
    let mut at: HashMap<(usize, Option<usize>), usize> = HashMap::new();
    let mut entry = |entries: &mut Vec<Entry>, session: usize, prompt: Option<usize>, when: i64| {
        let i = *at.entry((session, prompt)).or_insert_with(|| {
            let asked = prompt.map(|p| index.sessions()[session].prompts()[p].0);
            entries.push(Entry {
                session,
                prompt,
                at: asked.unwrap_or(when),
                last: when,
                files: Vec::new(),
                commands: Vec::new(),
            });
            entries.len() - 1
        });
        let e = &mut entries[i];
        if prompt.is_none() {
            e.at = e.at.min(when);
        }
        e.last = e.last.max(when);
        i
    };
    let wanted_session = |s: usize| {
        filter
            .session
            .as_ref()
            .is_none_or(|id| index.sessions()[s].session.id == *id)
    };
    // The sessions a filter by id names, to find their older copies of
    // edits in.
    let named: Vec<usize> = match &filter.session {
        Some(_) => (0..index.sessions().len())
            .filter(|&s| wanted_session(s))
            .collect(),
        None => Vec::new(),
    };
    for edit in index.edits() {
        // What git brought in is others' work.
        if edit.carried() || edit.at < filter.from || edit.at > filter.to {
            continue;
        }
        // A turn from before a fork or a resume keeps what it changed,
        // though the newer session holds the edit (edits::Edit::older_copy).
        let (session, prompt) = if wanted_session(edit.session) {
            (edit.session, edit.prompt)
        } else {
            let older = named
                .iter()
                .find_map(|&s| edit.older_copy(s).map(|p| (s, p)));
            match older {
                Some(older) => older,
                None => continue,
            }
        };
        let wanted = match (&filter.file, &filter.under) {
            (Some(file), _) => &edit.rel == file,
            (None, Some(under)) => edit.rel.starts_with(under),
            (None, None) => true,
        };
        if !wanted {
            continue;
        }
        let i = entry(&mut entries, session, prompt, edit.at);
        let files = &mut entries[i].files;
        let (inserted, removed) = edit.hunks.iter().fold((0, 0), |(a, r), h| {
            (a + h.inserted.len(), r + h.removed.len())
        });
        match files.iter_mut().find(|c| c.file == edit.file) {
            Some(c) => {
                c.edits += 1;
                c.inserted += inserted;
                c.removed += removed;
                c.last = edit.change;
            }
            None => files.push(Changed {
                file: edit.file.clone(),
                edits: 1,
                inserted,
                removed,
                last: edit.change,
                created: edit.created(),
            }),
        }
    }
    // A command can't be put down to a file the way an edit can, so one is
    // listed when the session was started in the folder asked about, when
    // it ran in an answer that changed a file listed here, or when it names
    // the folder or the file. A session started in a folder that holds the
    // project may have run the rest anywhere.
    let from = UNIX_EPOCH + std::time::Duration::from_millis(filter.from.max(0) as u64);
    let mut ran: Vec<usize> = (0..index.sessions().len())
        .filter(|&i| index.sessions()[i].session.modified >= from && wanted_session(i))
        .collect();
    // A session resumed into a new id carries the old one's history, so a
    // command is counted once, in the newest copy, as its edits are
    // (edits::Index::settle_edits).
    ran.sort_by_key(|&i| std::cmp::Reverse(index.sessions()[i].session.modified));
    let mut sources = Vec::new();
    for &s in &ran {
        let session = &index.sessions()[s].session;
        sources.push(Source {
            session: s,
            provider: session.provider,
            path: session.path.clone(),
            own: true,
        });
        for path in sessions::subagent_transcripts(session) {
            sources.push(Source {
                session: s,
                provider: session.provider,
                path,
                own: false,
            });
        }
    }
    let answered: HashMap<(usize, Option<usize>), bool> = entries
        .iter()
        .map(|e| ((e.session, e.prompt), !e.files.is_empty()))
        .collect();
    let mut unread = Vec::new();
    // How many times each command was listed from an earlier copy (see
    // copied).
    let mut listed: HashMap<Copied, usize> = HashMap::new();
    for (source, read) in sources.iter().zip(read(&sources)) {
        let s = source.session;
        let session = &index.sessions()[s].session;
        let Some(read) = read else {
            unread.push(source.path.clone());
            continue;
        };
        let prompts = index.sessions()[s].prompts();
        let started_here = filter.file.is_none()
            && match &filter.under {
                Some(under) => index
                    .place(&session.cwd)
                    .is_some_and(|(_, rel)| rel.starts_with(under)),
                None => index.holds(&session.cwd),
            };
        let spellings = spellings(index, filter, &session.cwd);
        // An agent's commands go down to what you asked before the session
        // started it, as its edits do.
        let asked = (!source.own).then_some(read.started).flatten();
        let mut here: HashMap<Copied, usize> = HashMap::new();
        for command in read.ran {
            let key = copied(&command, s);
            if source.own {
                let n = here.entry(key.clone()).or_default();
                *n += 1;
                if *n <= listed.get(&key).copied().unwrap_or(0) {
                    continue;
                }
            }
            // One with no time of its own came before the transcript's
            // first record with one, so it is put there, and --since can't
            // leave it out.
            let when = match command.at {
                Some(at) if at < filter.from => continue,
                Some(at) => at,
                None => read.started.unwrap_or_else(|| ms(session.modified)),
            };
            if when > filter.to {
                continue;
            }
            let anchor = asked.unwrap_or(when);
            let prompt = prompts
                .partition_point(|(t, _)| *t <= anchor)
                .checked_sub(1);
            let wanted = started_here
                || answered.get(&(s, prompt)).copied().unwrap_or(false)
                || spellings.iter().any(|p| names(&command.what, p));
            if !wanted {
                continue;
            }
            let i = entry(&mut entries, s, prompt, when);
            entries[i].commands.push(Command {
                at: when,
                what: command.what,
                agent: !source.own || command.agent,
                typed: command.typed,
            });
        }
        for (key, n) in here {
            let seen = listed.entry(key).or_default();
            *seen = (*seen).max(n);
        }
    }
    for e in &mut entries {
        e.commands.sort_by_key(|c| c.at);
    }
    entries.sort_by(|a, b| b.at.cmp(&a.at).then(b.session.cmp(&a.session)));
    History { entries, unread }
}

// What a command in a resumed copy of a session has in common with the
// same command in the transcript it was copied from.
#[derive(PartialEq, Eq, Hash, Clone)]
enum Copied {
    Call(String),
    At(i64, String),
    // With neither a call id nor a time, the same words in two sessions
    // may well be two commands, so only its own session can hold a copy.
    Bare(usize, String),
}

fn copied(command: &facts::Ran, session: usize) -> Copied {
    match (&command.call, command.at) {
        (Some(call), _) => Copied::Call(call.clone()),
        (None, Some(at)) => Copied::At(at, command.what.clone()),
        (None, None) => Copied::Bare(session, command.what.clone()),
    }
}

// The history as text for a terminal. Prompts and commands are as the
// transcripts hold them, so their control characters are shown rather
// than sent (text::visible).
fn print(
    out: &mut impl Write,
    index: &Index,
    folder: &Path,
    filter: &Filter,
    history: &History,
    now: SystemTime,
) -> io::Result<()> {
    let mut text = Vec::new();
    lines(&mut text, index, folder, filter, history, now)?;
    out.write_all(text::visible(&String::from_utf8_lossy(&text)).as_bytes())
}

fn lines(
    out: &mut impl Write,
    index: &Index,
    folder: &Path,
    filter: &Filter,
    history: &History,
    now: SystemTime,
) -> io::Result<()> {
    let home = &filter.home;
    let mut head = paths::tilde(folder, home);
    if let Some(file) = &filter.file {
        head.push_str(&format!(", {}", file.display()));
    }
    if filter.from > i64::MIN {
        head.push_str(&format!(", since {}", local(filter.from)));
    }
    writeln!(out, "{head}")?;
    for path in &history.unread {
        writeln!(
            out,
            "kennel couldn't read {}, so what it ran is missing here",
            paths::tilde(path, home)
        )?;
    }
    let entries = &history.entries;
    if entries.is_empty() {
        writeln!(
            out,
            "\nno session kennel can see changed files or ran commands here"
        )?;
        return Ok(());
    }
    for e in entries {
        let session = &index.sessions()[e.session].session;
        // A session started elsewhere says where, since its commands ran
        // from there.
        let started = match session.cwd.starts_with(folder) {
            true => String::new(),
            false => format!(", started in {}", paths::tilde(&session.cwd, home)),
        };
        writeln!(
            out,
            "\n{} {}  {}, {}{started}",
            session.provider.label(),
            session.id,
            local(e.at),
            why::ago(e.at, now)
        )?;
        let prompt = e
            .prompt
            .map(|p| mask_secrets(&index.sessions()[e.session].prompts()[p].1));
        match prompt {
            Some(prompt) => {
                let lines = text::wrap(&prompt, WIDTH);
                for line in lines.iter().take(PROMPT_LINES) {
                    writeln!(out, "    {line}")?;
                }
                if lines.len() > PROMPT_LINES {
                    writeln!(out, "    …")?;
                }
            }
            None if index.sessions()[e.session].untold_at(e.at) => {
                writeln!(out, "    (asked in a message codex encrypted)")?
            }
            None => writeln!(out, "    (before you asked it anything)")?,
        }
        let names: Vec<String> = e
            .files
            .iter()
            .map(|c| shown(&c.file, folder, home))
            .collect();
        let width = names.iter().map(|n| n.chars().count()).max().unwrap_or(0);
        if !e.files.is_empty() {
            writeln!(out)?;
        }
        for (c, name) in e.files.iter().zip(&names) {
            writeln!(out, "    {name:<width$}  {}", change(c))?;
        }
        if !e.commands.is_empty() {
            writeln!(out)?;
        }
        // Every one, whole: the terminal wraps a long one, and the lines
        // after a command's first (a heredoc's) line up under it.
        for c in &e.commands {
            let pad = " ".repeat(4 + before(c).chars().count());
            for (i, line) in command(c).split('\n').enumerate() {
                match (i, line.is_empty()) {
                    (0, _) => writeln!(out, "    {line}")?,
                    (_, true) => writeln!(out)?,
                    (_, false) => writeln!(out, "{pad}{line}")?,
                }
            }
        }
    }
    Ok(())
}

// `$ make`, or `agent $ make` for one an agent it started ran, and `typed:`
// for what it typed into a command still running.
fn command(c: &Command) -> String {
    format!("{}{}", before(c), mask_command(&c.what))
}

fn before(c: &Command) -> &'static str {
    match (c.agent, c.typed) {
        (false, false) => "$ ",
        (true, false) => "agent $ ",
        (false, true) => "typed: ",
        (true, true) => "agent typed: ",
    }
}

// A file inside the folder asked about from there, anything else (a
// worktree beside it) in full.
fn shown(file: &Path, folder: &Path, home: &Path) -> String {
    match file.strip_prefix(folder) {
        Ok(rel) => rel.display().to_string(),
        Err(_) => paths::tilde(file, home),
    }
}

fn change(c: &Changed) -> String {
    let edits = match c.edits {
        1 => String::new(),
        n => format!(", {n} edits"),
    };
    match c.last {
        Change::Deleted => format!("deleted{edits}"),
        Change::Whole if c.edits == 1 => format!("written, {} lines", c.inserted),
        _ => format!("+{} -{}{edits}", c.inserted, c.removed),
    }
}

// A time on the local clock, the way a person reads one.
pub(crate) fn local(ms: i64) -> String {
    match platform::time::local(ms.div_euclid(1000)) {
        Some(t) => format!(
            "{:04}-{:02}-{:02} {:02}:{:02}",
            t.year, t.month, t.day, t.hour, t.minute
        ),
        None => why::iso(ms),
    }
}

fn as_json(index: &Index, folder: &Path, filter: &Filter, history: &History) -> Value {
    let entries: Vec<Value> = history
        .entries
        .iter()
        .map(|e| {
            let seen = &index.sessions()[e.session];
            let session = &seen.session;
            let files: Vec<Value> = e
                .files
                .iter()
                .map(|c| {
                    json!({
                        "file": c.file,
                        "edits": c.edits,
                        "inserted": c.inserted,
                        "removed": c.removed,
                        "last": match c.last {
                            Change::Patch => "patch",
                            Change::Whole => "whole",
                            Change::Deleted => "deleted",
                        },
                    })
                })
                .collect();
            let commands: Vec<Value> = e
                .commands
                .iter()
                .map(|c| {
                    json!({"at": why::iso(c.at), "command": mask_command(&c.what),
                        "agent": c.agent, "typed": c.typed})
                })
                .collect();
            json!({
                "agent": session.provider.label(),
                "session": session.id,
                // Often the first prompt, so masked the same way.
                "title": mask_secrets(&session.title),
                "cwd": session.cwd,
                "at": why::iso(e.at),
                "prompt": e.prompt.map(|p| mask_secrets(&seen.prompts()[p].1)),
                "files": files,
                "commands": commands,
            })
        })
        .collect();
    json!({
        "folder": folder,
        "since": (filter.from > i64::MIN).then(|| why::iso(filter.from)),
        "file": filter.file,
        "entries": entries,
        // Transcripts whose commands are missing from the entries.
        "unread": history.unread,
    })
}

// The history as receipts under one heading (kennel::receipt).
fn as_markdown(index: &Index, folder: &Path, filter: &Filter, history: &History) -> String {
    let home = &filter.home;
    let mut heading = format!("What the agents did in {}", paths::tilde(folder, home));
    if let Some(file) = &filter.file {
        heading.push_str(&format!(", {}", file.display()));
    }
    match (filter.from > i64::MIN, filter.to < i64::MAX) {
        (true, true) => {
            heading.push_str(&format!(", {} to {}", local(filter.from), local(filter.to)))
        }
        (true, false) => heading.push_str(&format!(", since {}", local(filter.from))),
        (false, true) => heading.push_str(&format!(", until {}", local(filter.to))),
        (false, false) => {}
    }
    let notes: Vec<String> = history
        .unread
        .iter()
        .map(|path| {
            format!(
                "kennel couldn't read {}, so what it ran is missing here",
                paths::tilde(path, home)
            )
        })
        .collect();
    let receipts: Vec<Receipt> = history
        .entries
        .iter()
        .map(|e| entry_receipt(index, folder, home, e))
        .collect();
    receipt::markdown(&heading, &notes, &receipts)
}

// One entry as a receipt. The prompt and the commands go in as the
// transcript has them; kennel::receipt masks them.
fn entry_receipt(index: &Index, folder: &Path, home: &Path, e: &Entry) -> Receipt {
    let seen = &index.sessions()[e.session];
    let session = &seen.session;
    let files = e
        .files
        .iter()
        .map(|c| receipt::File {
            path: shown(&c.file, folder, home),
            did: match (c.last, c.created) {
                (Change::Deleted, _) => Did::Deleted,
                (_, true) => Did::Added,
                (_, false) => Did::Edited,
            },
            lines: Some(Lines {
                inserted: c.inserted,
                removed: c.removed,
                edits: c.edits,
            }),
        })
        .collect();
    let commands = e
        .commands
        .iter()
        .map(|c| Ran {
            command: c.what.clone(),
            agent: c.agent,
            typed: c.typed,
        })
        .collect();
    let id: String = session.id.chars().take(8).collect();
    Receipt {
        title: format!("{} {id}, {}", session.provider.label(), local(e.at)),
        agent: Some(session.provider.label().to_string()),
        session: Some(session.id.clone()),
        tab: None,
        folder: Some(paths::tilde(&session.cwd, home)),
        asked: Some(local(e.at)),
        prompt: e.prompt.map(|p| seen.prompts()[p].1.clone()),
        // From asking to the last thing the transcript says it did: the
        // answer's own words after that are not timed here.
        took: e.prompt.map(|_| e.last - e.at).filter(|ms| *ms >= 0),
        // `kennel-desktop usage` has the shares; one turn's is not kept.
        window: None,
        files: Some(files),
        commands: Some(commands),
        notes: Vec::new(),
    }
}

// Which of a session's turns a receipt is for, by a time in unix
// milliseconds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Which {
    // The turn that had ended by then: the inbox's finish.
    Ended(i64),
    // The turn under way then: a copy taken as the agent went to work,
    // which comes a moment after the prompt.
    During(i64),
    // The first turn after it: a copy taken as a tab started.
    After(i64),
}

// The receipt for one turn of `session` in `folder`, read from the
// transcripts the way `log` reads them, for the inbox and the timeline,
// with when it was asked in unix milliseconds. None when that session made
// no change and ran no command there.
pub fn turn_receipt(
    roots: &[Roots],
    folder: &Path,
    session: &str,
    which: Which,
) -> Option<(Receipt, i64)> {
    let home = launch::home();
    // As `main` does: a tab opened on a symlinked path names it so.
    let folder = &core::canonical(folder);
    let index = Index::build(roots, folder, &Cache::default());
    let filter = Filter {
        from: i64::MIN,
        to: i64::MAX,
        session: Some(session.to_string()),
        under: None,
        file: None,
        home: home.clone(),
    };
    let history = history(&index, &filter, read_commands);
    let s = history.entries.first()?.session;
    let entry = pick(&history.entries, index.sessions()[s].prompts(), which)?;
    let mut receipt = entry_receipt(&index, folder, &home, entry);
    if !history.unread.is_empty() {
        receipt
            .notes
            .push("kennel couldn't read all of this session, so commands may be missing".into());
    }
    Some((receipt, entry.at))
}

// An agent can say it went to work a moment before its transcript has
// the prompt, so a prompt this little after a copy is still the turn the
// copy was taken for. Short, so a next prompt sent right after is not.
const TAKEN_AFTER: i64 = 2_000;

// The entry of the prompt `which` names, from the session's `prompts` in
// time order. A turn that changed nothing and ran nothing has no entry, so
// it gets no receipt rather than the one of a turn before it.
fn pick<'a>(entries: &'a [Entry], prompts: &[(i64, String)], which: Which) -> Option<&'a Entry> {
    let before = |at: i64| prompts.partition_point(|(t, _)| *t <= at).checked_sub(1);
    let prompt = match which {
        Which::Ended(at) => before(at)?,
        Which::During(at) => before(at + TAKEN_AFTER)?,
        Which::After(at) => {
            let p = prompts.partition_point(|(t, _)| *t < at);
            (p < prompts.len()).then_some(p)?
        }
    };
    entries.iter().find(|e| e.prompt == Some(prompt))
}

#[cfg(test)]
mod tests {
    use std::fs;

    use kennel::launch::Roots;
    use kennel::sessions;

    use super::*;

    fn ask(line: &str) -> Result<Option<Ask>, String> {
        parse(line.split_whitespace().map(String::from))
    }

    #[test]
    fn folders_and_options_are_read() {
        let a = ask("~/api --since 2d --file src/a.rs --json")
            .unwrap()
            .unwrap();
        assert_eq!(a.folder, Some(PathBuf::from("~/api")));
        assert_eq!(a.since.as_deref(), Some("2d"));
        assert_eq!(a.file, Some(PathBuf::from("src/a.rs")));
        assert!(a.json);
        let b = ask("--since=6h").unwrap().unwrap();
        assert_eq!((b.folder, b.since.as_deref()), (None, Some("6h")));
        assert!(ask("a b").is_err());
        assert!(ask("--since").is_err());
        assert!(ask("--json=yes").is_err());
        assert!(ask("--vim").is_err());
        assert!(ask("--help").unwrap().is_none());
    }

    #[test]
    fn since_takes_a_span_back_or_a_local_day() {
        let now = 10_000_000_000;
        let none = |_, _, _| None;
        assert_eq!(since("90m", now, none), Ok(now - 90 * 60_000));
        assert_eq!(since("6h", now, none), Ok(now - 6 * 3_600_000));
        assert_eq!(since("2d", now, none), Ok(now - 2 * 86_400_000));
        assert_eq!(since("1w", now, none), Ok(now - 7 * 86_400_000));
        let day = |y, m, d| Some(i64::from(y * 10_000 + m * 100 + d));
        assert_eq!(since("2026-11-01", now, day), Ok(20_261_101_000));
        for bad in ["", "2", "d", "2x", "-2d", "2026-13-01", "2026-11"] {
            assert!(since(bad, now, day).is_err(), "{bad}");
        }
    }

    // A fake home with hand-written Claude transcripts and a project in it.
    struct Home {
        dir: tempfile::TempDir,
        clock: i64,
    }

    // 2026-09-21T14:13:20Z, and a second later each tick.
    const START: i64 = 1_790_000_000;

    impl Home {
        fn new() -> Home {
            Home {
                dir: tempfile::tempdir().unwrap(),
                clock: 0,
            }
        }

        fn roots(&self) -> Vec<Roots> {
            vec![Roots::home(self.dir.path())]
        }

        fn folder(&self, name: &str) -> PathBuf {
            let dir = self.dir.path().join(name);
            fs::create_dir_all(&dir).unwrap();
            core::canonical(&dir)
        }

        fn tick(&mut self) -> String {
            self.clock += 1;
            why::iso((START + self.clock) * 1000)
        }

        // A claude session in `cwd`: lines are ("prompt", text), ("bash",
        // command), or ("write", path, content).
        fn claude(&mut self, cwd: &Path, id: &str, steps: &[(&str, &str, &str)]) {
            let lines = self.steps(cwd, id, steps);
            self.save(cwd, &format!("{id}.jsonl"), &lines);
        }

        // The transcript of an agent session `id` started, as Claude Code
        // keeps it beside the session's own.
        fn agent(&mut self, cwd: &Path, id: &str, steps: &[(&str, &str, &str)]) {
            let lines = self.steps(cwd, &format!("{id}-agent"), steps);
            self.save(cwd, &format!("{id}/subagents/agent-a1.jsonl"), &lines);
        }

        fn save(&self, cwd: &Path, name: &str, lines: &[Value]) {
            let path = self
                .dir
                .path()
                .join(".claude/projects")
                .join(sessions::project_name(cwd))
                .join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            let text: Vec<String> = lines.iter().map(Value::to_string).collect();
            fs::write(path, text.join("\n") + "\n").unwrap();
        }

        fn steps(&mut self, cwd: &Path, id: &str, steps: &[(&str, &str, &str)]) -> Vec<Value> {
            let mut lines = Vec::new();
            for (n, (kind, a, b)) in steps.iter().enumerate() {
                let call = format!("{id}-{n}");
                match *kind {
                    "prompt" => lines.push(json!({"type": "user", "timestamp": self.tick(),
                        "cwd": cwd, "message": {"role": "user", "content": a}})),
                    "bash" => {
                        lines.push(self.tool(cwd, &call, "Bash", json!({"command": a})));
                        lines.push(self.done(&call, json!({"stdout": "", "stderr": ""})));
                    }
                    // The same command twice in one record, so at the
                    // same time.
                    "bash twice" => {
                        let mut record = self.tool(cwd, &call, "Bash", json!({"command": a}));
                        let content = &mut record["message"]["content"];
                        let again = content[0].clone();
                        content.as_array_mut().unwrap().push(again);
                        lines.push(record);
                    }
                    _ => {
                        let file = cwd.join(a);
                        fs::write(&file, b).unwrap();
                        lines.push(self.tool(
                            cwd,
                            &call,
                            "Write",
                            json!({"file_path": file, "content": b}),
                        ));
                        lines.push(self.done(
                            &call,
                            json!({"type": "create", "filePath": file,
                            "content": b, "structuredPatch": [], "originalFile": null}),
                        ));
                    }
                }
            }
            lines
        }

        fn tool(&mut self, cwd: &Path, id: &str, name: &str, input: Value) -> Value {
            json!({"type": "assistant", "timestamp": self.tick(), "cwd": cwd,
                "message": {"role": "assistant", "content": [
                    {"type": "tool_use", "id": id, "name": name, "input": input}]}})
        }

        fn done(&mut self, id: &str, outcome: Value) -> Value {
            json!({"type": "user", "timestamp": self.tick(), "message": {"role": "user",
                "content": [{"type": "tool_result", "tool_use_id": id, "content": "ok"}]},
                "toolUseResult": outcome})
        }
    }

    fn everything() -> Filter {
        Filter {
            from: i64::MIN,
            to: i64::MAX,
            session: None,
            under: None,
            file: None,
            home: PathBuf::from("/nowhere"),
        }
    }

    // Each entry as (prompt, files by name, commands as printed, without
    // the `$ ` before a session's own).
    fn listed(index: &Index, entries: &[Entry]) -> Vec<(String, Vec<String>, Vec<String>)> {
        entries
            .iter()
            .map(|e| {
                let prompt = e
                    .prompt
                    .map(|p| index.sessions()[e.session].prompts()[p].1.clone())
                    .unwrap_or_else(|| "-".into());
                let files = e
                    .files
                    .iter()
                    .map(|c| c.file.file_name().unwrap().to_string_lossy().into_owned())
                    .collect();
                let commands = e
                    .commands
                    .iter()
                    .map(|c| {
                        let shown = command(c);
                        shown.strip_prefix("$ ").map(String::from).unwrap_or(shown)
                    })
                    .collect();
                (prompt, files, commands)
            })
            .collect()
    }

    fn run(index: &Index, filter: &Filter) -> Vec<(String, Vec<String>, Vec<String>)> {
        let history = history(index, filter, read_commands);
        assert!(history.unread.is_empty(), "{:?}", history.unread);
        listed(index, &history.entries)
    }

    fn row(prompt: &str, files: &[&str], commands: &[&str]) -> (String, Vec<String>, Vec<String>) {
        (
            prompt.into(),
            files.iter().map(|s| s.to_string()).collect(),
            commands.iter().map(|s| s.to_string()).collect(),
        )
    }

    #[test]
    fn each_prompt_lists_its_files_and_commands_newest_first() {
        let mut home = Home::new();
        let api = home.folder("api");
        home.claude(
            &api,
            "aaaa-0001",
            &[
                ("prompt", "add the router", ""),
                ("write", "router.rs", "fn route() {}\n"),
                ("bash", "cargo test", ""),
                ("prompt", "just explain it", ""),
                ("prompt", "now the docs", ""),
                ("write", "README.md", "# api\n"),
            ],
        );
        let index = Index::build(&home.roots(), &api, &Cache::default());
        // The prompt that changed nothing is left out.
        assert_eq!(
            run(&index, &everything()),
            [
                row("now the docs", &["README.md"], &[]),
                row("add the router", &["router.rs"], &["cargo test"]),
            ]
        );
    }

    #[test]
    fn two_sessions_interleave_by_when_you_asked() {
        let mut home = Home::new();
        let api = home.folder("api");
        home.claude(
            &api,
            "aaaa-0001",
            &[("prompt", "first", ""), ("write", "a.rs", "a\n")],
        );
        home.claude(
            &api,
            "bbbb-0002",
            &[("prompt", "second", ""), ("bash", "make", "")],
        );
        home.claude(
            &api,
            "aaaa-0003",
            &[("prompt", "third", ""), ("write", "c.rs", "c\n")],
        );
        let index = Index::build(&home.roots(), &api, &Cache::default());
        assert_eq!(
            run(&index, &everything()),
            [
                row("third", &["c.rs"], &[]),
                row("second", &[], &["make"]),
                row("first", &["a.rs"], &[]),
            ]
        );
    }

    #[test]
    fn since_leaves_out_what_came_before_it() {
        let mut home = Home::new();
        let api = home.folder("api");
        home.claude(
            &api,
            "aaaa-0001",
            &[
                ("prompt", "old work", ""),
                ("write", "old.rs", "o\n"),
                ("bash", "old command", ""),
                ("prompt", "new work", ""),
                ("bash", "new command", ""),
            ],
        );
        let index = Index::build(&home.roots(), &api, &Cache::default());
        // Ticks 1 to 5 are the old work and 6 asks for the new; its
        // command is logged at tick 7, the first one kept.
        let filter = Filter {
            from: (START + 7) * 1000,
            ..everything()
        };
        assert_eq!(
            run(&index, &filter),
            [row("new work", &[], &["new command"])]
        );
    }

    #[test]
    fn file_lists_only_the_changes_to_that_file_even_once_it_is_gone() {
        let mut home = Home::new();
        let api = home.folder("api");
        home.claude(
            &api,
            "aaaa-0001",
            &[
                ("prompt", "both", ""),
                ("write", "a.rs", "a\n"),
                ("write", "b.rs", "b\n"),
                ("bash", "cargo test", ""),
            ],
        );
        fs::remove_file(api.join("a.rs")).unwrap();
        let index = Index::build(&home.roots(), &api, &Cache::default());
        let filter = Filter {
            file: index.place(&api.join("a.rs")).map(|(_, rel)| rel),
            ..everything()
        };
        // b.rs is left out; the command ran in the answer that changed a.rs.
        assert_eq!(
            run(&index, &filter),
            [row("both", &["a.rs"], &["cargo test"])]
        );
    }

    #[test]
    fn a_session_started_above_the_project_lists_the_commands_that_touched_it() {
        let mut home = Home::new();
        let api = home.folder("Coding/api");
        let coding = home.folder("Coding");
        home.claude(
            &coding,
            "aaaa-0001",
            &[
                ("prompt", "tidy everything", ""),
                ("write", "api/a.rs", "a\n"),
                ("bash", "rm -rf ../web/dist", ""),
                ("prompt", "clean the web app", ""),
                ("bash", "cd web && make clean", ""),
                ("prompt", "start over", ""),
                ("bash", "rm -rf api", ""),
                ("bash", "rm -rf rapid", ""),
            ],
        );
        let index = Index::build(&home.roots(), &api, &Cache::default());
        // The answer that changed a.rs ran its command here, wherever it
        // pointed; `rm -rf api` names the project; the rest may have run
        // anywhere.
        assert_eq!(
            run(&index, &everything()),
            [
                row("start over", &[], &["rm -rf api"]),
                row("tidy everything", &["a.rs"], &["rm -rf ../web/dist"]),
            ]
        );
    }

    #[test]
    fn a_long_session_loses_no_command_however_many_came_after() {
        let mut home = Home::new();
        let api = home.folder("api");
        let mut steps = vec![
            ("prompt", "early: run the migration", ""),
            ("bash", "rm -rf build/ && ./migrate.sh", ""),
            ("prompt", "read everything", ""),
        ];
        let cats: Vec<String> = (0..600).map(|i| format!("cat f{i}")).collect();
        steps.extend(cats.iter().map(|c| ("bash", c.as_str(), "")));
        home.claude(&api, "aaaa-0001", &steps);
        let index = Index::build(&home.roots(), &api, &Cache::default());
        let rows = run(&index, &everything());
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].2.len(), 600);
        // Printed, every one of them too.
        let mut out = Vec::new();
        let history = history(&index, &everything(), read_commands);
        print(
            &mut out,
            &index,
            &api,
            &everything(),
            &history,
            SystemTime::now(),
        )
        .unwrap();
        let out = String::from_utf8(out).unwrap();
        assert_eq!(out.matches("\n    $ cat f").count(), 600);
        assert!(
            out.contains("\n    $ rm -rf build/ && ./migrate.sh\n"),
            "{out}"
        );
        assert_eq!(
            rows[1],
            row(
                "early: run the migration",
                &[],
                &["rm -rf build/ && ./migrate.sh"]
            )
        );
    }

    #[test]
    fn the_same_command_run_twice_at_once_is_listed_twice() {
        let mut home = Home::new();
        let api = home.folder("api");
        home.claude(
            &api,
            "aaaa-0001",
            &[("prompt", "test it", ""), ("bash twice", "make test", "")],
        );
        let index = Index::build(&home.roots(), &api, &Cache::default());
        assert_eq!(
            run(&index, &everything()),
            [row("test it", &[], &["make test", "make test"])]
        );
    }

    #[test]
    fn what_an_agent_the_session_started_ran_is_listed_as_the_agents() {
        let mut home = Home::new();
        let api = home.folder("api");
        home.claude(
            &api,
            "aaaa-0001",
            &[("prompt", "clean up with an agent", ""), ("bash", "ls", "")],
        );
        home.agent(&api, "aaaa-0001", &[("bash", "git reset --hard", "")]);
        let index = Index::build(&home.roots(), &api, &Cache::default());
        assert_eq!(
            run(&index, &everything()),
            [row(
                "clean up with an agent",
                &[],
                &["ls", "agent $ git reset --hard"]
            )]
        );
    }

    #[test]
    fn file_lists_the_commands_that_name_it_or_ran_beside_its_changes() {
        let mut home = Home::new();
        let api = home.folder("api");
        home.claude(
            &api,
            "aaaa-0001",
            &[
                ("prompt", "write a", ""),
                ("write", "a.rs", "a\n"),
                ("bash", "cargo fmt", ""),
                ("prompt", "drop it", ""),
                ("bash", "git rm -f a.rs", ""),
                ("prompt", "other work", ""),
                ("bash", "make", ""),
            ],
        );
        let index = Index::build(&home.roots(), &api, &Cache::default());
        let filter = Filter {
            file: index.place(&api.join("a.rs")).map(|(_, rel)| rel),
            ..everything()
        };
        assert_eq!(
            run(&index, &filter),
            [
                row("drop it", &[], &["git rm -f a.rs"]),
                row("write a", &["a.rs"], &["cargo fmt"]),
            ]
        );
    }

    #[test]
    fn names_finds_a_path_only_where_a_path_can_end() {
        for yes in [
            "rm -rf api",
            "cd api && make",
            "rm -rf ./api/",
            "ls 'api'",
            "x=api",
        ] {
            assert!(names(yes, "api"), "{yes}");
        }
        for no in [
            "rm -rf rapid",
            "ls api.rs",
            "ls /other/api",
            "cd api-old",
            "",
        ] {
            assert!(!names(no, "api"), "{no}");
        }
        assert!(!names("anything", ""));
    }

    #[test]
    fn a_relative_file_is_from_the_folder_asked_about() {
        let home = Path::new("/home/me");
        let here = Path::new("/elsewhere");
        let ask = |folder: Option<&str>, file: &str| Ask {
            folder: folder.map(PathBuf::from),
            since: None,
            until: None,
            file: Some(PathBuf::from(file)),
            json: false,
            markdown: false,
        };
        assert_eq!(
            places(&ask(Some("~/api"), "src/a.rs"), here, home),
            (
                Some(PathBuf::from("/home/me/api/src/a.rs")),
                PathBuf::from("/home/me/api")
            )
        );
        assert_eq!(
            places(&ask(None, "src/a.rs"), here, home),
            (
                Some(PathBuf::from("/elsewhere/src/a.rs")),
                PathBuf::from("/elsewhere/src")
            )
        );
        assert_eq!(
            places(&ask(Some("api"), "/tmp/b.rs"), here, home).0,
            Some(PathBuf::from("/tmp/b.rs"))
        );
    }

    // A git clone with a worktree, or None where git can't make one.
    fn clone_with_worktree(home: &Home) -> Option<(PathBuf, PathBuf)> {
        let repo = home.folder("api");
        let git = |args: &[&str]| {
            std::process::Command::new("git")
                .arg("-C")
                .arg(&repo)
                .args(["-c", "user.name=t", "-c", "user.email=t@t"])
                .args([
                    "-c",
                    "init.defaultBranch=main",
                    "-c",
                    "commit.gpgsign=false",
                ])
                .args(args)
                .output()
                .is_ok_and(|o| o.status.success())
        };
        if !git(&["init", "-q"]) {
            return None;
        }
        fs::create_dir_all(repo.join("src")).unwrap();
        fs::write(repo.join("src/lib.rs"), "base\n").unwrap();
        assert!(git(&["add", "."]));
        assert!(git(&["commit", "-qm", "base"]));
        let live = kennel::git::worktree_path(&repo, "fix");
        kennel::git::add_worktree(&repo, "fix", &live, "HEAD").unwrap();
        Some((repo, core::canonical(&live)))
    }

    #[test]
    fn a_worktrees_sessions_and_their_commands_count_for_the_clone() {
        let mut home = Home::new();
        let Some((repo, live)) = clone_with_worktree(&home) else {
            return;
        };
        home.claude(
            &live,
            "aaaa-0001",
            &[
                ("prompt", "fix it in the worktree", ""),
                ("bash", "cargo test", ""),
            ],
        );
        let index = Index::build(&home.roots(), &repo, &Cache::default());
        let filter = Filter {
            under: index
                .place(&repo)
                .map(|(_, rel)| rel)
                .filter(|rel| !rel.as_os_str().is_empty()),
            ..everything()
        };
        assert_eq!(
            run(&index, &filter),
            [row("fix it in the worktree", &[], &["cargo test"])]
        );
    }

    #[test]
    fn a_subfolder_of_a_clone_lists_what_happened_in_it_in_every_worktree() {
        let mut home = Home::new();
        let Some((repo, live)) = clone_with_worktree(&home) else {
            return;
        };
        home.claude(
            &repo,
            "aaaa-0001",
            &[
                ("prompt", "root work", ""),
                ("write", "README.md", "r\n"),
                ("bash", "make", ""),
                ("prompt", "wipe the sources", ""),
                ("bash", "rm -rf src/", ""),
            ],
        );
        home.claude(
            &live.join("src"),
            "bbbb-0002",
            &[("prompt", "src work", ""), ("bash", "cargo check", "")],
        );
        let src = repo.join("src");
        let index = Index::build(&home.roots(), &src, &Cache::default());
        let filter = Filter {
            under: index.place(&src).map(|(_, rel)| rel),
            ..everything()
        };
        assert_eq!(filter.under, Some(PathBuf::from("src")));
        // The session in the worktree's src started there; the clone's
        // `rm -rf src/` names it; its `make` and README are elsewhere.
        assert_eq!(
            run(&index, &filter),
            [
                row("src work", &[], &["cargo check"]),
                row("wipe the sources", &[], &["rm -rf src/"]),
            ]
        );
    }

    #[test]
    fn a_folder_outside_git_lists_only_what_happened_in_it() {
        let mut home = Home::new();
        let api = home.folder("api");
        let src = home.folder("api/src");
        home.claude(
            &api,
            "aaaa-0001",
            &[
                ("prompt", "root work", ""),
                ("write", "README.md", "r\n"),
                ("bash", "make", ""),
                ("prompt", "src work", ""),
                ("write", "src/lib.rs", "l\n"),
            ],
        );
        let index = Index::build(&home.roots(), &src, &Cache::default());
        let filter = Filter {
            under: index.place(&src).map(|(_, rel)| rel),
            ..everything()
        };
        // Not a git checkout, so the folder asked about is the project.
        assert_eq!(filter.under, None);
        assert_eq!(run(&index, &filter), [row("src work", &["lib.rs"], &[])]);
    }

    #[test]
    fn a_resumed_session_counts_each_command_once() {
        let mut home = Home::new();
        let api = home.folder("api");
        home.claude(
            &api,
            "aaaa-0001",
            &[("prompt", "build it", ""), ("bash", "make", "")],
        );
        let old = home
            .dir
            .path()
            .join(".claude/projects")
            .join(sessions::project_name(&api));
        // The resumed copy holds the old history, written later.
        let text = fs::read_to_string(old.join("aaaa-0001.jsonl")).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        fs::write(old.join("bbbb-0002.jsonl"), text).unwrap();
        let index = Index::build(&home.roots(), &api, &Cache::default());
        let entries = history(&index, &everything(), read_commands).entries;
        assert_eq!(listed(&index, &entries), [row("build it", &[], &["make"])]);
        assert_eq!(index.sessions()[entries[0].session].session.id, "bbbb-0002");
    }

    #[test]
    fn a_turn_from_before_a_fork_keeps_its_files() {
        let mut home = Home::new();
        let api = home.folder("api");
        home.claude(
            &api,
            "aaaa-0001",
            &[
                ("prompt", "add the router", ""),
                ("write", "router.rs", "fn route() {}\n"),
                ("bash", "make", ""),
            ],
        );
        let old = home
            .dir
            .path()
            .join(".claude/projects")
            .join(sessions::project_name(&api));
        // The fork holds the same calls, written later.
        let text = fs::read_to_string(old.join("aaaa-0001.jsonl")).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        fs::write(old.join("bbbb-0002.jsonl"), text).unwrap();
        let index = Index::build(&home.roots(), &api, &Cache::default());
        for id in ["aaaa-0001", "bbbb-0002"] {
            let filter = Filter {
                session: Some(id.into()),
                ..everything()
            };
            assert_eq!(
                run(&index, &filter),
                [row("add the router", &["router.rs"], &["make"])],
                "{id}"
            );
        }
        // Unfiltered, each is still counted once, in the newest copy.
        let entries = history(&index, &everything(), read_commands).entries;
        assert_eq!(entries.len(), 1);
        assert_eq!(index.sessions()[entries[0].session].session.id, "bbbb-0002");
        let (receipt, _) = turn_receipt(
            &home.roots(),
            &api,
            "aaaa-0001",
            Which::Ended((START + 100) * 1000),
        )
        .unwrap();
        assert_eq!(receipt.files.map(|f| f.len()), Some(1));
    }

    #[test]
    fn the_same_command_with_no_time_in_two_sessions_is_listed_in_both() {
        let home = Home::new();
        let api = home.folder("api");
        // Two with call ids and, as an older agent may have logged them,
        // two without.
        for (id, call) in [
            ("aaaa-0001", Some("t1")),
            ("bbbb-0002", Some("t2")),
            ("cccc-0003", None),
            ("dddd-0004", None),
        ] {
            let mut tool =
                json!({"type": "tool_use", "name": "Bash", "input": {"command": "cat foo"}});
            if let Some(call) = call {
                tool["id"] = json!(call);
            }
            let lines = [
                json!({"type": "user", "cwd": &api, "message": {"role": "user", "content": "look"}}),
                json!({"type": "assistant", "cwd": &api, "message": {"role": "assistant",
                    "content": [tool]}}),
            ];
            home.save(&api, &format!("{id}.jsonl"), &lines);
        }
        let index = Index::build(&home.roots(), &api, &Cache::default());
        let commands: usize = run(&index, &everything())
            .iter()
            .map(|(_, _, commands)| commands.iter().filter(|c| *c == "cat foo").count())
            .sum();
        assert_eq!(commands, 4);
    }

    // `log` as printed, and as JSON, for a session in `api` that ran
    // `commands`.
    fn shown_both_ways(commands: &[&str]) -> (String, String) {
        let mut home = Home::new();
        let api = home.folder("api");
        let mut steps = vec![("prompt", "clean up", "")];
        steps.extend(commands.iter().map(|c| ("bash", *c, "")));
        home.claude(&api, "aaaa-0001", &steps);
        let index = Index::build(&home.roots(), &api, &Cache::default());
        let filter = everything();
        let history = history(&index, &filter, read_commands);
        let mut out = Vec::new();
        print(&mut out, &index, &api, &filter, &history, SystemTime::now()).unwrap();
        let json = as_json(&index, &api, &filter, &history);
        let json: Vec<String> = json["entries"][0]["commands"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["command"].as_str().unwrap().to_string())
            .collect();
        (String::from_utf8(out).unwrap(), json.join("\n---\n"))
    }

    #[test]
    fn every_command_is_shown_whole_with_its_lines_spaces_and_paths() {
        let heredoc = "cat <<EOF > run.sh\nrm -rf build\n\n  echo  done\nEOF";
        let path = "rm -rf desktop/src/ui/ThemeGallery2Preview.rs";
        let (text, json) = shown_both_ways(&[heredoc, path, "printf 'a  b'"]);
        assert!(
            text.contains(
                "\n    $ cat <<EOF > run.sh\n      rm -rf build\n\n        echo  done\n      EOF\n"
            ),
            "{text}"
        );
        assert!(text.contains(&format!("\n    $ {path}\n")), "{text}");
        assert!(text.contains("\n    $ printf 'a  b'\n"), "{text}");
        assert_eq!(json, format!("{heredoc}\n---\n{path}\n---\nprintf 'a  b'"));
    }

    #[test]
    fn control_characters_in_a_command_are_shown_not_sent_to_the_terminal() {
        let (text, json) = shown_both_ways(&["printf '\u{1b}]52;c;aGk=\u{7}'"]);
        assert!(
            !text.contains('\u{1b}') && !text.contains('\u{7}'),
            "{text}"
        );
        assert!(text.contains("$ printf '^[]52;c;aGk=^G'"), "{text}");
        // JSON escapes them itself, and keeps the command as it was.
        assert_eq!(json, "printf '\u{1b}]52;c;aGk=\u{7}'");
    }

    #[test]
    fn changes_read_as_lines_added_and_removed() {
        let c = |edits, inserted, removed, last| Changed {
            file: PathBuf::from("a"),
            edits,
            inserted,
            removed,
            last,
            created: false,
        };
        assert_eq!(change(&c(1, 40, 0, Change::Whole)), "written, 40 lines");
        assert_eq!(change(&c(3, 12, 3, Change::Patch)), "+12 -3, 3 edits");
        assert_eq!(change(&c(1, 2, 1, Change::Patch)), "+2 -1");
        assert_eq!(change(&c(2, 5, 0, Change::Deleted)), "deleted, 2 edits");
    }

    #[test]
    fn secrets_in_prompts_and_commands_stay_out_of_the_json() {
        let mut home = Home::new();
        let api = home.folder("api");
        let key = "sk-ant-api03-abcdefghijklmnopqrstuvwxyz0123456789";
        home.claude(
            &api,
            "aaaa-0001",
            &[
                ("prompt", &format!("use the key {key}"), ""),
                ("bash", &format!("ANTHROPIC_API_KEY={key} make"), ""),
            ],
        );
        let index = Index::build(&home.roots(), &api, &Cache::default());
        let filter = everything();
        let history = history(&index, &filter, read_commands);
        let out = as_json(&index, &api, &filter, &history).to_string();
        assert!(!out.contains(key), "{out}");
        assert!(out.contains("make"));
        let md = as_markdown(&index, &api, &filter, &history);
        assert!(!md.contains(key), "{md}");
        assert!(md.contains("make"));
    }

    #[test]
    fn markdown_and_json_are_one_or_the_other() {
        let a = ask("--markdown --until 2026-11-01").unwrap().unwrap();
        assert!(a.markdown && !a.json);
        assert_eq!(a.until.as_deref(), Some("2026-11-01"));
        assert!(ask("--markdown --json").is_err());
        assert!(ask("--markdown=yes").is_err());
    }

    #[test]
    fn a_receipt_says_what_each_prompt_added_ran_and_how_long_it_took() {
        let mut home = Home::new();
        let api = home.folder("api");
        home.claude(
            &api,
            "aaaa-0001",
            &[
                ("prompt", "add the router", ""),
                ("write", "router.rs", "fn route() {}\n"),
                ("bash", "cargo test", ""),
            ],
        );
        let index = Index::build(&home.roots(), &api, &Cache::default());
        let filter = everything();
        let history = history(&index, &filter, read_commands);
        let md = as_markdown(&index, &api, &filter, &history);
        assert!(md.starts_with("## What the agents did in "), "{md}");
        assert!(md.contains("- Session: `aaaa-0001`"), "{md}");
        assert!(md.contains("> add the router\n"), "{md}");
        assert!(md.contains("**Files:** 1 file: 1 added"), "{md}");
        assert!(md.contains("- `router.rs` added, 1 line\n"), "{md}");
        assert!(md.contains("```console\n$ cargo test\n```"), "{md}");
        // Asked at one tick, the command run three ticks after.
        assert!(md.contains("- Took: 3 s, from the prompt"), "{md}");
        // `log` keeps no share of the window for one turn.
        assert!(md.contains("- Usage window: unknown"), "{md}");
    }

    #[test]
    fn until_leaves_out_what_came_after_it() {
        let mut home = Home::new();
        let api = home.folder("api");
        home.claude(
            &api,
            "aaaa-0001",
            &[
                ("prompt", "old work", ""),
                ("bash", "old command", ""),
                ("write", "early.rs", "a\n"),
                ("prompt", "new work", ""),
                ("bash", "new command", ""),
                ("write", "late.rs", "b\n"),
            ],
        );
        let index = Index::build(&home.roots(), &api, &Cache::default());
        // Up to the second prompt, before its command and its file.
        let filter = Filter {
            to: (START + 6) * 1000,
            ..everything()
        };
        assert_eq!(
            run(&index, &filter),
            [row("old work", &["early.rs"], &["old command"])]
        );
    }

    #[test]
    fn a_receipt_is_for_the_turn_a_copy_was_taken_in_or_before() {
        let mut home = Home::new();
        let api = home.folder("api");
        home.claude(
            &api,
            "aaaa-0001",
            &[
                ("prompt", "first", ""),
                ("bash", "one", ""),
                ("prompt", "second", ""),
                ("bash", "two", ""),
                ("prompt", "just explain it", ""),
            ],
        );
        home.claude(
            &api,
            "bbbb-0002",
            &[("prompt", "other", ""), ("bash", "x", "")],
        );
        let index = Index::build(&home.roots(), &api, &Cache::default());
        let filter = Filter {
            session: Some("aaaa-0001".into()),
            ..everything()
        };
        let entries = history(&index, &filter, read_commands).entries;
        // Only the one session's turns.
        assert_eq!(entries.len(), 2);
        let prompts = index.sessions()[entries[0].session].prompts();
        let asked = |p: usize| prompts[p].0;
        let prompt = |which| {
            pick(&entries, prompts, which)
                .and_then(|e| e.prompt)
                .map(|p| prompts[p].1.clone())
        };
        let second = asked(1);
        assert_eq!(prompt(Which::Ended(second + 1)).as_deref(), Some("second"));
        // A copy taken a moment before the transcript has the prompt is
        // still that turn's.
        assert_eq!(prompt(Which::During(second - 1)).as_deref(), Some("second"));
        assert_eq!(prompt(Which::After(second)).as_deref(), Some("second"));
        assert_eq!(prompt(Which::After(0)).as_deref(), Some("first"));
        assert_eq!(prompt(Which::Ended(asked(0) - 1)), None);
        // The turn that only explained has nothing to show, not the one
        // before it.
        assert_eq!(prompt(Which::Ended(asked(2) + 1)), None);
    }
}
