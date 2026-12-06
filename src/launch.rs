use std::collections::{HashMap, HashSet};
use std::env;
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use portable_pty::CommandBuilder;
use serde::Deserialize;
use uuid::Uuid;

use crate::agents::{self, Agent};
use crate::paths::expand_home;
use crate::platform;
use crate::provider::Provider;
use crate::sessions::CODEX_SESSIONS;
use crate::state::TabSpec;
use crate::text;

const TAIL_BYTES: u64 = 256 * 1024;
const MAX_HOPS: usize = 64;
// How far back a tab's menu lists the sessions before its /clears.
const EARLIER_STEPS: usize = 20;
const META_LIMIT: u64 = 1024 * 1024;

// Markers that describe the terminal or agent session kennel was started from,
// not the pane a tab runs in. Claude stops saving its transcript when it sees
// CLAUDE_CODE_CHILD_SESSION, which would make the tab impossible to resume.
// KENNEL_TAB, KENNEL_TAB_TOKEN and KENNEL_SOCKET name the tab of an outer
// kennel desktop, which sets them again on the tabs it starts itself. An editor's
// terminal names its window to claude (CLAUDE_CODE_SSE_PORT), which would
// send every tab's diffs and selections to that window, and names itself
// to the shell. The launcher's activation token (Wayland's
// XDG_ACTIVATION_TOKEN, X11's DESKTOP_STARTUP_ID) was for kennel's own
// window and is used up once it opens; a program in a tab that passed it on
// would ask to come to the front with a stale one. OSC7577_TOKEN is the
// resume token of an outer terminal that speaks OSC 7577; the protocol says
// a terminal must not pass on one from its own environment, or a program in
// the tab would sign its reports with another terminal's token. A tab that
// keeps resumes gets one of its own (resume.rs).
const INHERITED: &[&str] = &[
    "TMUX",
    "TMUX_PANE",
    "TERM_PROGRAM",
    "TERM_PROGRAM_VERSION",
    "AI_AGENT",
    "CLAUDECODE",
    "CLAUDE_PID",
    "CLAUDE_EFFORT",
    "CLAUDE_CODE_CHILD_SESSION",
    "CLAUDE_CODE_ENTRYPOINT",
    "CLAUDE_CODE_EXECPATH",
    "CLAUDE_CODE_MESSAGING_SOCKET",
    "CLAUDE_CODE_MESSAGING_TOKEN",
    "CLAUDE_CODE_SESSION_ATTENDED",
    "CLAUDE_CODE_SESSION_ID",
    "CLAUDE_CODE_SSE_PORT",
    "DESKTOP_STARTUP_ID",
    "ENABLE_IDE_INTEGRATION",
    "KENNEL_TAB",
    "KENNEL_TAB_TOKEN",
    "KENNEL_SOCKET",
    "OSC7577_TOKEN",
    "TERMINAL_EMULATOR",
    "XDG_ACTIVATION_TOKEN",
    "ZED_TERM",
];

// The same for the terminal kennel itself runs in, by prefix. A shell that
// sees GHOSTTY_RESOURCES_DIR thinks it is in Ghostty: fastfetch then draws its
// logo with the kitty image protocol, which kennel doesn't show, and prints
// its info over the lines above where the logo would have been. Editors'
// terminals set theirs on every system: VSCODE_GIT_IPC_HANDLE sends git's
// password prompts to the editor's window, which fail once it closes.
const INHERITED_PREFIXES: &[&str] = &[
    "GHOSTTY_",
    "KITTY_",
    "WEZTERM_",
    "ALACRITTY_",
    "KONSOLE_",
    "VTE_",
    "VSCODE_",
    "_INTELLIJ_",
    "__INTELLIJ_",
];

// The two lists above hold what every system shares. Variables only one
// system's terminals set go in platform::INHERITED_EXTRA and
// INHERITED_PREFIXES_EXTRA instead.
pub fn inherited(key: &str) -> bool {
    INHERITED.contains(&key)
        || platform::INHERITED_EXTRA.contains(&key)
        || INHERITED_PREFIXES
            .iter()
            .chain(platform::INHERITED_PREFIXES_EXTRA)
            .any(|p| key.starts_with(p))
}

// What git sets for a hook or a `!` alias, so what a kennel started from
// one (`kennel-desktop open` in a post-commit hook) holds. In a tab they
// would point git at that repository's index from every project, give each
// commit the hook commit's author and date, and make `git commit` without
// -m quit at once, since the editor is `:`.
const GIT_HOOK: &[&str] = &[
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_INDEX_FILE",
    "GIT_COMMON_DIR",
    "GIT_PREFIX",
    "GIT_CONFIG_PARAMETERS",
    "GIT_EXEC_PATH",
    "GIT_AUTHOR_DATE",
    "GIT_COMMITTER_DATE",
    "GIT_REFLOG_ACTION",
];

// The ones of those people also set themselves, in a profile: dropped only
// next to one of the above, when git is the one that set them.
const GIT_HOOK_OR_YOURS: &[&str] = &[
    "GIT_EDITOR",
    "GIT_AUTHOR_NAME",
    "GIT_AUTHOR_EMAIL",
    "GIT_COMMITTER_NAME",
    "GIT_COMMITTER_EMAIL",
];

// The variables of kennel's own environment, `keys`, that a tab must not
// get. GIT_ASKPASS can be yours, but next to VSCODE_GIT_ASKPASS_MAIN it is
// the editor's script, which can't work without the VSCODE_ ones dropped.
// A folder's own environment is set after these go, so a second account's
// GIT_AUTHOR_NAME there still reaches its tabs.
pub fn outer(keys: &[String]) -> Vec<&String> {
    let editors = keys.iter().any(|k| k.starts_with("VSCODE_GIT_ASKPASS"));
    let hook = keys.iter().any(|k| GIT_HOOK.contains(&k.as_str()));
    keys.iter()
        .filter(|k| {
            inherited(k)
                || GIT_HOOK.contains(&k.as_str())
                || (hook && GIT_HOOK_OR_YOURS.contains(&k.as_str()))
                || (editors && k.as_str() == "GIT_ASKPASS")
        })
        .collect()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Launch {
    pub program: String,
    pub args: Vec<String>,
    pub cwd: PathBuf,
    pub env: Vec<(String, String)>,
}

impl Launch {
    pub fn command(&self) -> CommandBuilder {
        let mut cmd = CommandBuilder::new(&self.program);
        cmd.args(&self.args);
        cmd.cwd(&self.cwd);
        let keys: Vec<String> = std::env::vars_os()
            .filter_map(|(key, _)| key.into_string().ok())
            .collect();
        for key in outer(&keys) {
            cmd.env_remove(key);
        }
        for (key, value) in &self.env {
            cmd.env(key, value);
        }
        // From a folder, a workspace or kennel's own environment alike.
        for key in ACCOUNT_VARS {
            if cmd
                .get_env(key)
                .is_some_and(|v| unset_when_empty(key, &v.to_string_lossy()))
            {
                cmd.env_remove(key);
            }
        }
        cmd
    }
}

// The variables that move claude or codex to another account.
pub const ACCOUNT_VARS: [&str; 2] = ["CLAUDE_CONFIG_DIR", "CODEX_HOME"];

// Whether `key=value` from a folder or workspace means the variable is not
// set at all: an empty account variable is how kennel writes its own
// account (Kennel::account_value), and kennel reads it as unset
// (Roots::with), but claude's code reads an empty CLAUDE_CONFIG_DIR as a
// path, not as unset, which would put its sessions under the tab's own
// folder. Only removing it makes "unset" true for every program in the
// tab.
pub fn unset_when_empty(key: &str, value: &str) -> bool {
    value.is_empty() && ACCOUNT_VARS.contains(&key)
}

pub fn home() -> PathBuf {
    platform::home_dir()
}

// Where claude and codex keep their sessions. Claude reads CLAUDE_CONFIG_DIR
// ("Override the configuration directory (default: ~/.claude). All settings,
// session history, and plugins are stored under this path", see
// https://code.claude.com/docs/en/env-vars) and codex CODEX_HOME ("Codex
// stores its local state under CODEX_HOME (defaults to ~/.codex)", see
// https://learn.chatgpt.com/docs/config-file/config-advanced). A second
// account is a second pair of these.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Roots {
    pub claude: PathBuf,
    pub codex: PathBuf,
}

impl Roots {
    // The defaults, ~/.claude and ~/.codex.
    pub fn home(home: &Path) -> Roots {
        Roots::with(home, |_| None)
    }

    // A folder's variables first, then kennel's own environment.
    pub fn new(home: &Path, vars: &[(String, String)]) -> Roots {
        Roots::with(home, |key| {
            vars.iter()
                .rev()
                .find(|(k, _)| k == key)
                .map(|(_, v)| v.clone())
                .or_else(|| env::var(key).ok())
        })
    }

    fn with(home: &Path, var: impl Fn(&str) -> Option<String>) -> Roots {
        // An empty value is read as unset, and a tab gets it unset
        // (Launch::command).
        let dir = |key: &str, default: &str| {
            var(key)
                .filter(|v| !v.is_empty())
                .map_or_else(|| home.join(default), |v| expand_home(&v, home))
        };
        let [claude, codex] = ACCOUNT_VARS;
        Roots {
            claude: dir(claude, ".claude"),
            codex: dir(codex, ".codex"),
        }
    }

    // As a tab in `cwd` sees them: claude and codex read a relative
    // CLAUDE_CONFIG_DIR or CODEX_HOME from the folder they run in, not from
    // kennel's. The folder dialog refuses one (folders::parse_env), but a
    // hand-edited tabs.json or kennel's own environment can still have it.
    pub fn at(self, cwd: &Path) -> Roots {
        Roots {
            claude: cwd.join(self.claude),
            codex: cwd.join(self.codex),
        }
    }

    pub fn dir(&self, provider: Provider) -> Option<&Path> {
        match provider {
            Provider::Claude => Some(&self.claude),
            Provider::Codex => Some(&self.codex),
            Provider::Shell => None,
        }
    }
}

// The command a tab starts or resumes with: its provider's, or its custom
// agent's, with its folder's variables (`vars`) on top. Fails when the tab
// names an agent that is no longer in agents.json.
pub fn for_tab(
    spec: &TabSpec,
    agents: &[Agent],
    vars: &[(String, String)],
    home: &Path,
    fresh: bool,
) -> Result<(Launch, Option<String>), String> {
    let (mut launch, session) = match &spec.agent {
        Some(name) => {
            let Some(agent) = agents::find(agents, name) else {
                return Err(format!(
                    "There is no agent called {name} any more. Add it again in settings, or close this tab."
                ));
            };
            run_agent(agent, &spec.cwd, spec.session.as_deref(), fresh, home)
        }
        None if fresh => start(spec.provider, &spec.cwd),
        None => {
            let roots = Roots::new(home, vars).at(&spec.cwd);
            match fork_pending(spec, &roots) {
                Some(launch) => (launch, spec.session.clone()),
                None => resume(spec.provider, &spec.cwd, spec.session.as_deref(), &roots),
            }
        }
    };
    launch.env.extend(vars.iter().cloned());
    Ok((launch, session))
}

// A new claude or codex session that starts on `task`, as its first prompt.
// Both take the prompt as their last argument and stay interactive. It goes
// after "--", so a task starting with "-" is not read as an option, and a
// task of one word gets a trailing space: claude still runs a subcommand
// ("doctor", "update") named as the first word after "--", and nobody means
// that by a task.
pub fn add_task(launch: &mut Launch, task: &str) {
    let task = task.trim();
    if task.is_empty() {
        return;
    }
    let task = if task.contains(char::is_whitespace) {
        task.to_string()
    } else {
        format!("{task} ")
    };
    launch.args.push("--".into());
    launch.args.push(task);
}

// The task on the command line of a new session, unless cmd would change
// it on its way to `program`, the path the tab's command was found at
// (platform::cmd_mangles: npm's claude.cmd and codex.cmd on Windows, with
// a quote, a line break or one of & | < > ^ ( ) in the task). Then it comes
// back, for kennel to type in once the agent is up (desktop queue.rs).
pub fn add_task_or_hold(launch: &mut Launch, program: Option<&Path>, task: &str) -> Option<String> {
    if program.is_some_and(|p| platform::cmd_mangles(p, task)) {
        return Some(task.trim().to_string()).filter(|t| !t.is_empty());
    }
    add_task(launch, task);
    None
}

// Whether a tab starting `spec` can be handed a task: only a new claude or
// codex session; other agents take their arguments their own way.
pub fn takes_task(spec: &TabSpec) -> bool {
    spec.agent.is_none() && matches!(spec.provider, Provider::Claude | Provider::Codex)
}

// Waking an agent's tab resumes the session it holds when the agent can
// resume by id (agents.rs), else runs its resume command, which has only
// the folder to go on. A new session gets an id of kennel's making where
// the agent takes one, which the tab keeps. A tab from before that has no
// id keeps continuing the folder's latest session, its own until now.
fn run_agent(
    agent: &Agent,
    cwd: &Path,
    session: Option<&str>,
    fresh: bool,
    home: &Path,
) -> (Launch, Option<String>) {
    let session = session.filter(|id| is_session_id(id));
    let (words, id) = match (&agent.resume_with_id, session, &agent.resume) {
        (Some(line), Some(id), _) if !fresh => (agents::words_with_id(line, id), Some(id.into())),
        (_, _, Some(resume)) if !fresh => (agents::words(resume), None),
        _ => match &agent.command_with_id {
            Some(line) => {
                let id = Uuid::new_v4().to_string();
                (agents::words_with_id(line, &id), Some(id))
            }
            None => (agents::words(&agent.command), None),
        },
    };
    (agent_launch(words.unwrap_or_default(), cwd, home), id)
}

fn agent_launch(words: Vec<String>, cwd: &Path, home: &Path) -> Launch {
    let mut words = words.into_iter();
    // agents::check refuses an empty command; a hand-edited file may not.
    let program = words.next().unwrap_or_default();
    let program = expand_home(&program, home).to_string_lossy().into_owned();
    let args: Vec<String> = words.collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    launch(&program, &args, cwd)
}

// Starts a shell tab as the program that reported how to resume itself (OSC
// 7577), in the folder it reported, else the one the system saw it in, else
// the tab's own. sh runs it with each word of argv as an argument, never as
// shell text, then becomes the tab's shell, so the tab goes on as a shell
// when the program quits (platform::run_then_shell). False, and `launch` as
// it was, where that can't be done: no sh to do it (Windows), a program that
// isn't there, a folder that is gone, which the program said matters to it.
// The program is looked for on kennel's own PATH, which has the login
// shell's variables on a Mac, not on the PATH an interactive shell's rc
// files make.
pub fn resumed(launch: &mut Launch, record: &crate::resume::Record) -> bool {
    let program = record.program();
    if platform::names_a_path(program) && !platform::is_program(Path::new(program)) {
        return false;
    }
    if record.cwd.as_ref().is_some_and(|cwd| !cwd.is_dir()) {
        return false;
    }
    let shell = (&launch.program, &launch.args);
    let Some((program, args)) = platform::run_then_shell(shell.0, shell.1, &record.argv) else {
        return false;
    };
    launch.program = program;
    launch.args = args;
    // The folder it said matters is used, and the resume is skipped above
    // when it is gone; the one the system saw only if it is still there.
    let seen = record.seen_cwd.as_ref().filter(|cwd| cwd.is_dir());
    if let Some(cwd) = record.cwd.as_ref().or(seen) {
        launch.cwd = cwd.clone();
    }
    true
}

pub fn spawn_error(program: &str, err: &str) -> String {
    if !platform::names_a_path(program) && platform::find_program(program).is_none() {
        return format!(
            "{program} isn't on your PATH. Install it or add it to PATH, then try again."
        );
    }
    format!("Couldn't start {program}: {err}")
}

pub fn start(provider: Provider, cwd: &Path) -> (Launch, Option<String>) {
    match provider {
        Provider::Claude => {
            let id = Uuid::new_v4().to_string();
            (launch("claude", &["--session-id", &id], cwd), Some(id))
        }
        Provider::Codex => (launch("codex", &[], cwd), None),
        Provider::Shell => {
            let (shell, args) = platform::default_shell();
            let args: Vec<&str> = args.iter().map(String::as_str).collect();
            (launch(&shell, &args, cwd), None)
        }
    }
}

// The id a fork of a claude session will have, picked before it starts so
// its tab knows the session it runs from the start (see `fork`).
pub fn fork_id() -> String {
    Uuid::new_v4().to_string()
}

// A new claude session that starts as a copy of `from`'s conversation,
// under the id `id`. The original is only read, never written. claude takes
// --session-id together with --resume only when --fork-session is there too,
// which is the one way to name the copy up front; without it the tab would
// not know which session to resume after a restart.
pub fn fork(from: &str, id: &str, cwd: &Path) -> Option<Launch> {
    if !is_session_id(from) || !is_session_id(id) {
        return None;
    }
    let args = ["--resume", from, "--fork-session", "--session-id", id];
    Some(launch("claude", &args, cwd))
}

// A forked claude tab whose fork has no transcript of its own yet starts
// as a copy of the original again, under the id the tab already has.
// Resuming that id instead would start an empty session under it.
pub fn fork_pending(spec: &TabSpec, roots: &Roots) -> Option<Launch> {
    let from = spec.forked_from.as_deref()?;
    let id = spec.session.as_deref()?;
    if spec.provider != Provider::Claude || spec.agent.is_some() {
        return None;
    }
    if claude_transcript(roots, id).is_some() {
        return None;
    }
    fork(from, id, &spec.cwd)
}

pub fn resume(
    provider: Provider,
    cwd: &Path,
    session: Option<&str>,
    roots: &Roots,
) -> (Launch, Option<String>) {
    match (provider, session) {
        (Provider::Claude, Some(id)) if is_session_id(id) => {
            let latest = claude_latest(roots, id);
            let flag = match claude_transcript(roots, &latest) {
                Some(_) => "--resume",
                None => "--session-id",
            };
            (launch("claude", &[flag, &latest], cwd), Some(latest))
        }
        (Provider::Codex, Some(id)) => (launch("codex", &["resume", id], cwd), Some(id.into())),
        // A codex tab that never learned its id starts a new session, not
        // `codex resume --last`: the folder's latest can be another tab's,
        // or one open in a terminal, and two codex on one session both
        // write it.
        _ => start(provider, cwd),
    }
}

// Where a tab's saved claude or codex session is when the account its folder
// gives it (`roots`) doesn't have it: the account it last ran under, then
// any other kennel knows (`accounts`). Waking it under `roots` would start a
// blank session there, for claude under the very same id, and leave the
// conversation behind. None when the session is under `roots`, or nowhere.
// A fork whose own transcript isn't written yet goes by the session it
// copies (fork_pending), which has to be under the same account.
pub fn moved_from(spec: &TabSpec, roots: &Roots, accounts: &[PathBuf]) -> Option<PathBuf> {
    let walk = |dir: &Path, id: &str| Some(crate::sessions::rollout_in(dir, id).is_some());
    moved_from_with(spec, roots, accounts, walk).unwrap_or(None)
}

// A codex rollout moved_from_with has to walk a whole sessions/ folder for,
// which it leaves to its caller: under the codex folder `dir`, by `id`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Unknown {
    pub dir: PathBuf,
    pub id: String,
}

// moved_from, asking `rollout` whether a codex folder has the tab's rollout.
// It answers None when it doesn't know yet, and so does this, with the
// folder it needs walked: the desktop app walks it off the UI thread and
// asks again. Claude transcripts are always looked at here: a walk of the
// project folders the first time, one stat after (claude_transcript_in).
pub fn moved_from_with(
    spec: &TabSpec,
    roots: &Roots,
    accounts: &[PathBuf],
    mut rollout: impl FnMut(&Path, &str) -> Option<bool>,
) -> Result<Option<PathBuf>, Unknown> {
    let Some(id) = spec.session.as_deref().filter(|id| is_session_id(id)) else {
        return Ok(None);
    };
    if spec.agent.is_some() {
        return Ok(None);
    }
    let from = (spec.forked_from.as_deref()).filter(|_| spec.provider == Provider::Claude);
    let Some(here) = roots.dir(spec.provider) else {
        return Ok(None);
    };
    // Still where it ran: nothing to look for, and no rollouts to walk.
    if spec
        .account
        .as_deref()
        .is_some_and(|account| platform::same_path(account, here))
    {
        return Ok(None);
    }
    let mut has = |dir: &Path| match spec.provider {
        Provider::Claude => Ok(claude_transcript_in(dir, id).is_some()
            || from.is_some_and(|from| claude_transcript_in(dir, from).is_some())),
        Provider::Codex => rollout(dir, id).ok_or_else(|| Unknown {
            dir: dir.to_path_buf(),
            id: id.to_string(),
        }),
        Provider::Shell => Ok(false),
    };
    if has(here)? {
        return Ok(None);
    }
    for dir in (spec.account.iter().chain(accounts)).filter(|dir| !platform::same_path(dir, here)) {
        if has(dir)? {
            return Ok(Some(dir.clone()));
        }
    }
    Ok(None)
}

pub fn claude_transcript(roots: &Roots, id: &str) -> Option<PathBuf> {
    claude_transcript_in(&roots.claude, id)
}

// Finding a transcript means looking in every project folder until one
// has it, and a single wake asks for the same few several times on the
// window's thread (fork_pending, resume, claude_writes, moved_from). Claude
// never moves a transcript to another project, so where each was found is
// kept and asked first, one stat instead of the walk; one that has gone
// from there is walked for again. Only finds are kept: a session that has
// no transcript yet may write one at any moment.
static FOUND: Mutex<Vec<(PathBuf, String, PathBuf)>> = Mutex::new(Vec::new());
// Enough for every session one person wakes in a run; past it the oldest go.
const FOUND_KEPT: usize = 512;

fn claude_transcript_in(claude: &Path, id: &str) -> Option<PathBuf> {
    if !is_session_id(id) {
        return None;
    }
    let kept = (found_lock().iter())
        .find(|(root, kept, _)| kept == id && root == claude)
        .map(|(_, _, path)| path.clone());
    if let Some(path) = kept.filter(|path| path.is_file()) {
        return Some(path);
    }
    // Not held while walking, so a walk elsewhere never holds up this one.
    let name = format!("{id}.jsonl");
    let path = fs::read_dir(claude.join("projects"))
        .ok()?
        .flatten()
        .map(|entry| entry.path().join(&name))
        .find(|path| path.is_file());
    let mut found = found_lock();
    found.retain(|(root, kept, _)| kept != id || root != claude);
    if let Some(path) = &path {
        if found.len() >= FOUND_KEPT {
            found.remove(0);
        }
        found.push((claude.to_path_buf(), id.to_string(), path.clone()));
    }
    path
}

fn found_lock() -> MutexGuard<'static, Vec<(PathBuf, String, PathBuf)>> {
    FOUND.lock().unwrap_or_else(PoisonError::into_inner)
}

pub fn claude_latest(roots: &Roots, id: &str) -> String {
    let mut current = id.to_string();
    let mut seen = HashSet::new();
    for _ in 0..MAX_HOPS {
        seen.insert(current.clone());
        let next = claude_transcript(roots, &current).and_then(|path| continued_in(&path));
        match next {
            Some(next) if is_session_id(&next) && !seen.contains(&next) => current = next,
            _ => break,
        }
    }
    current
}

// The session a claude session went on in after its last /clear, one step
// of claude_latest's chain.
pub fn claude_next(roots: &Roots, id: &str) -> Option<String> {
    claude_transcript(roots, id)
        .and_then(|path| continued_in(&path))
        .filter(|next| is_session_id(next) && next != id)
}

// What keeps a claude tab on its own session instead of following /clear on
// to where it went on (claude_latest): it was opened on an earlier session
// while another tab runs the one after it. `from` is the session it was held
// back from; it stays while its own transcript still points on there, and
// typing in it ends that, as claude then writes after the record that points
// on. `others` are the sessions other tabs run: one at the end of the chain
// is theirs, and two claude on one transcript would both write it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Hold {
    pub from: Option<String>,
    pub others: Vec<String>,
}

// The session a claude tab on `id` writes to, and so the transcript to read
// for it: the end of claude_latest's chain, or `id` itself while `hold`
// keeps it there.
pub fn claude_writes(roots: &Roots, id: &str, hold: &Hold) -> String {
    let latest = claude_latest(roots, id);
    if latest == id {
        return latest;
    }
    let held = hold.from.is_some() && claude_next(roots, id) == hold.from;
    if held || hold.others.contains(&latest) {
        id.to_string()
    } else {
        latest
    }
}

// A claude launch from `resume` that followed /clear on to `latest`, aimed
// back at `id` itself: for a tab opened on an earlier session while another
// tab runs the one it went on in. `id`'s transcript is there, since the
// record that pointed on was read from it, so it is still --resume.
// The other tab's session may have no transcript yet, which made the flag
// --session-id; `id` has one either way.
pub fn hold_back(launch: &mut Launch, latest: &str, id: &str) {
    for at in 0..launch.args.len() {
        if launch.args[at] == latest {
            launch.args[at] = id.to_string();
            if at > 0 && launch.args[at - 1] == "--session-id" {
                launch.args[at - 1] = "--resume".to_string();
            }
        }
    }
}

// The sessions a claude session went through before each /clear, newest
// first: claude_latest's chain walked back from `id`. claude writes the
// continued-in record into the old session's transcript, so this reads the
// tail of each transcript in the project folder `id` is in, as
// continued_in does, and nothing else. A session in another project never
// continued in this one, and a gap in the chain (a transcript deleted
// since) ends it there. A big project folder takes a moment, so callers run
// it off the UI thread.
pub fn claude_earlier(roots: &Roots, id: &str) -> Vec<String> {
    match claude_project(roots, id) {
        Some(dir) => earlier_in(&dir, id, EARLIER_STEPS),
        None => Vec::new(),
    }
}

// The session a claude transcript continued from before a /clear, and the
// one it went on in after one, as the library's detail links them: one
// step of claude_earlier back and of claude_next forward, from the
// transcript's own path. Off the UI thread, as claude_earlier is.
pub fn claude_around(transcript: &Path) -> (Option<String>, Option<String>) {
    let Some(id) = transcript
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|id| is_session_id(id))
    else {
        return (None, None);
    };
    let from = transcript
        .parent()
        .and_then(|dir| earlier_in(dir, id, 1).pop());
    let into = continued_in(transcript).filter(|next| is_session_id(next) && next != id);
    (from, into)
}

// claude_earlier's walk, at most `steps` back, over the transcripts in `dir`.
fn earlier_in(dir: &Path, id: &str, steps: usize) -> Vec<String> {
    Clears::read(dir, None).walk(id, steps)
}

// The project folder a claude session's transcript is in: what
// Clears::read is asked for, once for every tab working there.
pub fn claude_project(roots: &Roots, id: &str) -> Option<PathBuf> {
    claude_transcript(roots, id).and_then(|path| path.parent().map(Path::to_owned))
}

// The /clears in one claude project folder, read once for as many sessions
// as are walked back from in it: each session that went on in another, by
// the one it went on in.
pub struct Clears {
    before: HashMap<String, String>,
}

impl Clears {
    // Reads the tail of each transcript in `dir`. With `since`, only those
    // claude wrote to at or after it: a folder of a thousand old sessions
    // then costs a listing, not a thousand reads. A chain walked back
    // through it stops at the first session last written before `since`,
    // as one through a deleted transcript does.
    pub fn read(dir: &Path, since: Option<SystemTime>) -> Clears {
        let mut paths: Vec<PathBuf> = fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path.extension().is_some_and(|e| e == "jsonl") && path.is_file())
            .filter(|path| since.is_none_or(|since| modified(path).is_some_and(|at| at >= since)))
            .collect();
        // Two sessions that both say they went on in one would be a claude
        // bug; sorted, the same one wins every time.
        paths.sort();
        let mut before: HashMap<String, String> = HashMap::new();
        for path in paths {
            let Some(old) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            if !is_session_id(old) {
                continue;
            }
            if let Some(next) = continued_in(&path).filter(|next| is_session_id(next)) {
                before.entry(next).or_insert_with(|| old.to_string());
            }
        }
        Clears { before }
    }

    // The sessions `id` went through before its /clears, newest first, as
    // claude_earlier gives them.
    pub fn earlier(&self, id: &str) -> Vec<String> {
        self.walk(id, EARLIER_STEPS)
    }

    fn walk(&self, id: &str, steps: usize) -> Vec<String> {
        let mut earlier = Vec::new();
        let mut seen = HashSet::from([id.to_string()]);
        let mut current = id;
        while earlier.len() < steps {
            match self.before.get(current) {
                Some(prev) if seen.insert(prev.clone()) => {
                    earlier.push(prev.clone());
                    current = prev;
                }
                _ => break,
            }
        }
        earlier
    }
}

// The session a codex tab started in `cwd` at `since` writes, once there is
// no doubt which it is. Nothing but the folder and the time ties a rollout
// to a tab, so it takes the one unclaimed rollout in its folder that began
// after it started, and none while there are two: the other could be
// another tab's or a terminal's, and which began first says nothing, since
// each codex writes its start time a varying moment after it launches. The
// caller asks only once this tab's codex has been at work (app.rs,
// `look_again`), since before its first prompt codex may have written no
// rollout, and the one there would be someone else's. A wrong id would
// resume someone else's conversation in this tab; none starts a new one and
// says so.
pub fn discover_codex(
    roots: &Roots,
    cwd: &Path,
    since: SystemTime,
    taken: &[String],
) -> Option<String> {
    let cutoff = since
        .checked_sub(Duration::from_secs(2))
        .unwrap_or(UNIX_EPOCH);
    // Day dirs use the local date; starting two UTC days back covers any offset.
    let first = since
        .checked_sub(Duration::from_secs(2 * 86_400))
        .unwrap_or(UNIX_EPOCH);
    // The mtime check only skips old files cheaply. A session open in another
    // terminal is recent by mtime too, so the start time in its first line is
    // what proves it began after this tab did.
    let started = iso_utc(cutoff);
    let found: Vec<Meta> = day_dirs(&roots.codex.join(CODEX_SESSIONS), utc_date(first))
        .iter()
        .filter_map(|dir| fs::read_dir(dir).ok())
        .flat_map(|entries| entries.flatten().map(|entry| entry.path()))
        .filter(|path| is_rollout(path) && modified(path).is_some_and(|t| t >= cutoff))
        .filter_map(|path| session_meta(&path))
        .filter(|meta| meta.timestamp >= started && !meta.child())
        .filter(|meta| !taken.contains(&meta.id) && platform::same_path(&meta.cwd, cwd))
        .collect();
    match found.as_slice() {
        [meta] => Some(meta.id.clone()),
        _ => None,
    }
}

// The codex session a tab's own codex writes: the rollout under its account
// that a process of the tab holds open (`open`, from the desktop app's
// platform::process::open_files), when it is one rollout no other tab has
// (`taken`). Unlike discover_codex's match by time, a second codex started
// in the same folder at the same moment can't confuse it, and it follows
// codex's /new and /resume, which write another rollout.
//
// The tree also holds what its codex starts: a `codex exec` run as a tool
// call, or a sub-agent, each writing a rollout of its own, which is never
// the tab's conversation (Meta::child). And a tab that knows its session
// (`current`) keeps it while that rollout is still held open, so a child
// codex nobody can tell apart never takes the tab from it.
pub fn codex_held(
    roots: &Roots,
    open: &[PathBuf],
    current: Option<&str>,
    taken: &[String],
) -> Option<String> {
    let sessions = roots.codex.join(CODEX_SESSIONS);
    let real = platform::canonical(&sessions);
    let mut ids: Vec<String> = open
        .iter()
        .filter(|path| is_rollout(path) && (path.starts_with(&real) || path.starts_with(&sessions)))
        .filter_map(|path| session_meta(path))
        .filter(|meta| !meta.child())
        .map(|meta| meta.id)
        .filter(|id| is_session_id(id))
        .collect();
    if current.is_some_and(|current| ids.iter().any(|id| id == current)) {
        return None;
    }
    ids.retain(|id| !taken.contains(id));
    ids.sort();
    ids.dedup();
    match ids.as_slice() {
        [id] => Some(id.clone()),
        _ => None,
    }
}

// Whether a codex tab's own open files (`open`) can't name its rollout,
// since codex's shared server writes it. From 0.157 codex starts one
// server per account (`codex app-server --managed-daemon`, one per
// CODEX_HOME, with its pid in CODEX_HOME/app-server-daemon), and every
// codex that account runs, in any tab or terminal, is a client of it: the
// server writes all their rollouts. It starts a session of its own, so it
// is in no tab's tree (platform::tree), and a tab's tree holds no rollout.
// The tab then goes by time (discover_codex), as on Windows. A tree that
// holds a rollout is a codex that writes its own: `--no-daemon`, an older
// codex, or one that couldn't reach the server.
pub fn codex_served(roots: &Roots, open: &[PathBuf]) -> bool {
    let sessions = roots.codex.join(CODEX_SESSIONS);
    let real = platform::canonical(&sessions);
    let holds = open
        .iter()
        .any(|path| is_rollout(path) && (path.starts_with(&real) || path.starts_with(&sessions)));
    let server = roots.codex.join("app-server-daemon");
    !holds
        && CODEX_SERVER_PIDS
            .iter()
            .any(|name| server.join(name).is_file())
}

// The pid files codex's shared server writes: daemon.pid, and
// app-server.pid when codex was installed by its standalone installer.
const CODEX_SERVER_PIDS: [&str; 2] = ["daemon.pid", "app-server.pid"];

fn launch(program: &str, args: &[&str], cwd: &Path) -> Launch {
    let env = [
        ("TERM", "xterm-256color"),
        ("COLORTERM", "truecolor"),
        ("KENNEL", "1"),
    ];
    Launch {
        program: program.into(),
        args: args.iter().map(|arg| arg.to_string()).collect(),
        cwd: cwd.to_path_buf(),
        env: env
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect(),
    }
}

pub fn is_session_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-')
}

#[derive(Deserialize)]
struct Record {
    #[serde(rename = "type")]
    kind: String,
    #[serde(rename = "continuedInSessionId")]
    next: Option<String>,
}

fn continued_in(path: &Path) -> Option<String> {
    let tail = read_tail(path, TAIL_BYTES).ok()?;
    let mut next = None;
    for line in tail.split(|&b| b == b'\n') {
        let Ok(record) = serde_json::from_slice::<Record>(line) else {
            continue;
        };
        match record.kind.as_str() {
            "continued-in" => next = record.next,
            // The old session was resumed and used again after the /clear.
            "user" | "assistant" => next = None,
            _ => {}
        }
    }
    next
}

fn read_tail(path: &Path, max: u64) -> io::Result<Vec<u8>> {
    let mut file = File::open(path)?;
    let start = file.metadata()?.len().saturating_sub(max);
    if start > 0 {
        file.seek(SeekFrom::Start(start - 1))?;
    }
    let mut buf = Vec::new();
    file.take(max + 1).read_to_end(&mut buf)?;
    if start > 0 {
        let cut = buf
            .iter()
            .position(|&b| b == b'\n')
            .map_or(buf.len(), |i| i + 1);
        buf.drain(..cut);
    }
    Ok(buf)
}

#[derive(Deserialize)]
struct MetaLine {
    #[serde(rename = "type")]
    kind: String,
    payload: Meta,
}

#[derive(Deserialize)]
struct Meta {
    id: String,
    cwd: PathBuf,
    #[serde(default)]
    timestamp: String,
    #[serde(default)]
    originator: String,
    #[serde(default)]
    source: serde_json::Value,
}

impl Meta {
    // Whether another program or codex itself started this session rather
    // than someone typing in a tab: `codex exec` (originator "codex_exec",
    // source "exec"), codex serving an MCP client (source "mcp"), or a
    // sub-agent, whose source is an object naming what spawned it. Its
    // rollout is never a tab's conversation.
    fn child(&self) -> bool {
        self.originator.contains("exec")
            || match &self.source {
                serde_json::Value::String(source) => source == "exec" || source == "mcp",
                serde_json::Value::Object(_) => true,
                _ => false,
            }
    }
}

fn session_meta(path: &Path) -> Option<Meta> {
    let file = File::open(path).ok()?;
    let mut line = Vec::new();
    BufReader::new(file.take(META_LIMIT))
        .read_until(b'\n', &mut line)
        .ok()?;
    let record: MetaLine = serde_json::from_slice(&line).ok()?;
    (record.kind == "session_meta").then_some(record.payload)
}

fn is_rollout(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.starts_with("rollout-") && name.ends_with(".jsonl"))
}

fn modified(path: &Path) -> Option<SystemTime> {
    fs::metadata(path).and_then(|meta| meta.modified()).ok()
}

fn day_dirs(root: &Path, from: (u32, u32, u32)) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    for (year, year_dir) in numbered(root) {
        if year < from.0 {
            continue;
        }
        for (month, month_dir) in numbered(&year_dir) {
            if (year, month) < (from.0, from.1) {
                continue;
            }
            for (day, day_dir) in numbered(&month_dir) {
                if (year, month, day) >= from {
                    dirs.push(day_dir);
                }
            }
        }
    }
    dirs
}

fn numbered(dir: &Path) -> Vec<(u32, PathBuf)> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter_map(|entry| {
            let n = entry.file_name().to_str()?.parse().ok()?;
            Some((n, entry.path()))
        })
        .collect()
}

// The UTC calendar date of a moment after 1970.
fn utc_date(t: SystemTime) -> (u32, u32, u32) {
    let days = t
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() / 86_400);
    let (year, month, day) = text::civil_from_days(days as i64);
    (year as u32, month as u32, day as u32)
}

// Same shape codex writes ("2026-08-22T02:34:05.188Z"), so the two compare as text.
fn iso_utc(t: SystemTime) -> String {
    let (year, month, day) = utc_date(t);
    let secs = t.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs()) % 86_400;
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}",
        secs / 3600,
        secs / 60 % 60,
        secs % 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::FileTimes;
    use tempfile::TempDir;

    const A: &str = "aaaaaaaa-0000-4000-8000-000000000001";
    const B: &str = "bbbbbbbb-0000-4000-8000-000000000002";
    const C: &str = "cccccccc-0000-4000-8000-000000000003";
    const D: &str = "dddddddd-0000-4000-8000-000000000004";

    // The tests keep a whole fake home; these read it at its default roots.
    fn claude_latest(home: &Path, id: &str) -> String {
        super::claude_latest(&Roots::home(home), id)
    }

    fn claude_transcript(home: &Path, id: &str) -> Option<PathBuf> {
        super::claude_transcript(&Roots::home(home), id)
    }

    fn resume(p: Provider, cwd: &Path, s: Option<&str>, home: &Path) -> (Launch, Option<String>) {
        super::resume(p, cwd, s, &Roots::home(home))
    }

    fn discover_codex(home: &Path, cwd: &Path, t: SystemTime, taken: &[String]) -> Option<String> {
        super::discover_codex(&Roots::home(home), cwd, t, taken)
    }

    fn spec(cwd: &Path, agent: Option<&str>) -> TabSpec {
        TabSpec {
            chosen_account: None,
            resume: None,
            name: None,
            cwd: cwd.into(),
            provider: Provider::Shell,
            session: None,
            folder: None,
            above: None,
            agent: agent.map(String::from),
            note: None,
            pinned: false,
            screen: None,
            brake: None,
            forked_from: None,
            not_run: None,
            workspace: None,
            pane: None,
            account: None,
        }
    }

    #[test]
    fn roots_follow_the_folder_then_kennel() {
        let home = Path::new("/home/me");
        let env = |key: &str| match key {
            "CLAUDE_CONFIG_DIR" => Some("~/.claude-work".to_string()),
            "CODEX_HOME" => Some(String::new()),
            _ => None,
        };
        let roots = Roots::with(home, env);
        assert_eq!(roots.claude, Path::new("/home/me/.claude-work"));
        assert_eq!(roots.codex, Path::new("/home/me/.codex"));
        assert_eq!(roots.dir(Provider::Shell), None);
        let vars = [("CODEX_HOME".to_string(), "/srv/codex".to_string())];
        assert_eq!(Roots::new(home, &vars).codex, Path::new("/srv/codex"));
    }

    #[test]
    fn a_folders_claude_account_is_where_resume_looks() {
        let home = TempDir::new().unwrap();
        let work = home.path().join(".claude-work");
        let dir = work.join("projects/-w");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join(format!("{A}.jsonl")), user(A) + "\n").unwrap();
        let mut tab = spec(Path::new("/w"), None);
        tab.provider = Provider::Claude;
        tab.session = Some(A.into());
        let vars = [(
            "CLAUDE_CONFIG_DIR".to_string(),
            work.to_string_lossy().into_owned(),
        )];
        let (launch, _) = for_tab(&tab, &[], &vars, home.path(), false).unwrap();
        assert_eq!(launch.args, ["--resume", A]);
        assert!(launch.env.contains(&vars[0]));
        // Under the default account the same id has no transcript, and
        // waking it there would start it blank: the desktop app asks
        // moved_from first and fails the tab instead.
        let roots = Roots::home(home.path());
        assert_eq!(
            moved_from(&tab, &roots, std::slice::from_ref(&work)),
            Some(work)
        );
    }

    #[test]
    fn a_relative_account_is_read_from_the_tabs_folder_as_claude_reads_it() {
        let home = TempDir::new().unwrap();
        let project = TempDir::new().unwrap();
        let dir = project.path().join(".claude-local/projects/-p");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join(format!("{A}.jsonl")), user(A) + "\n").unwrap();
        let mut tab = spec(project.path(), None);
        tab.provider = Provider::Claude;
        tab.session = Some(A.into());
        let vars = [("CLAUDE_CONFIG_DIR".to_string(), ".claude-local".to_string())];
        let (launch, _) = for_tab(&tab, &[], &vars, home.path(), false).unwrap();
        assert_eq!(launch.args, ["--resume", A]);
    }

    #[test]
    fn agents_start_resume_and_go_missing() {
        let home = Path::new("/home/me");
        let oc = Agent {
            name: "oc".into(),
            command: "opencode --model 'big one'".into(),
            resume: Some("opencode --continue".into()),
            ..Agent::default()
        };
        let bare = Agent {
            name: "bare".into(),
            command: "~/bin/bare".into(),
            ..Agent::default()
        };
        let agents = [oc, bare];
        let words = |agent, fresh| {
            let (launch, session) = for_tab(
                &spec(Path::new("/w"), Some(agent)),
                &agents,
                &[],
                home,
                fresh,
            )
            .unwrap();
            assert_eq!(session, None);
            assert_eq!(launch.cwd, Path::new("/w"));
            let mut words = vec![launch.program];
            words.extend(launch.args);
            words
        };
        assert_eq!(words("oc", true), ["opencode", "--model", "big one"]);
        assert_eq!(words("oc", false), ["opencode", "--continue"]);
        let bare = home.join("bin/bare").display().to_string();
        assert_eq!(words("bare", false), [bare]);
        let gone = for_tab(&spec(Path::new("/w"), Some("x")), &agents, &[], home, true);
        assert!(gone.unwrap_err().starts_with("There is no agent called x"));
        let shell = for_tab(&spec(Path::new("/w"), None), &agents, &[], home, true).unwrap();
        assert_eq!(shell.0.args, platform::default_shell().1);
    }

    #[test]
    fn an_agent_that_takes_an_id_wakes_into_its_own_session() {
        let home = Path::new("/home/me");
        let qwen = agents::presets()
            .into_iter()
            .find(|p| p.name == "qwen")
            .unwrap();
        let agents = [qwen];
        let run = |session: Option<&str>, fresh| {
            let mut tab = spec(Path::new("/w"), Some("qwen"));
            tab.session = session.map(String::from);
            let (launch, id) = for_tab(&tab, &agents, &[], home, fresh).unwrap();
            let mut words = vec![launch.program];
            words.extend(launch.args);
            (words, id)
        };
        // A new tab starts under an id kennel makes, and keeps it.
        let (words, id) = run(None, true);
        let id = id.unwrap();
        assert!(is_session_id(&id));
        assert_eq!(words, ["qwen", "--session-id", id.as_str()]);
        // Woken, it resumes that one, not the folder's latest.
        let (words, kept) = run(Some(&id), false);
        assert_eq!(words, ["qwen", "--resume", id.as_str()]);
        assert_eq!(kept.as_deref(), Some(id.as_str()));
        // A new session from its menu gets a new id.
        let (_, other) = run(Some(&id), true);
        assert_ne!(other.as_deref(), Some(id.as_str()));
        // A tab from before ids has none, and goes on with the latest.
        assert_eq!(
            run(None, false),
            (vec!["qwen".into(), "--continue".into()], None)
        );
        // An id from a hand-edited tabs.json that isn't one never reaches
        // the command line.
        let (words, _) = run(Some("x --yolo"), false);
        assert_eq!(words, ["qwen", "--continue"]);
    }

    #[test]
    fn an_agent_with_ids_and_no_resume_starts_its_own_session_when_it_has_none() {
        let home = Path::new("/home/me");
        let goose = agents::presets()
            .into_iter()
            .find(|p| p.name == "goose")
            .unwrap();
        assert_eq!(goose.resume, None);
        let agents = [goose];
        let (launch, id) = for_tab(
            &spec(Path::new("/w"), Some("goose")),
            &agents,
            &[],
            home,
            false,
        )
        .unwrap();
        let id = id.unwrap();
        assert_eq!(launch.args, ["session", "--name", &format!("kennel-{id}")]);
        let mut tab = spec(Path::new("/w"), Some("goose"));
        tab.session = Some(id.clone());
        let (launch, kept) = for_tab(&tab, &agents, &[], home, false).unwrap();
        assert_eq!(
            launch.args,
            ["session", "--resume", "--name", &format!("kennel-{id}")]
        );
        assert_eq!(kept, Some(id));
    }

    // Where a transcript was found is asked first next time, and a kept
    // place that no longer has it is never the answer.
    #[test]
    fn a_found_transcript_is_found_again_wherever_it_goes() {
        let home = TempDir::new().unwrap();
        assert_eq!(claude_transcript(home.path(), A), None);
        write_claude(home.path(), A, &[user(A)]);
        let first = home.path().join(".claude/projects/-home-me-proj");
        assert_eq!(
            claude_transcript(home.path(), A),
            Some(first.join(format!("{A}.jsonl")))
        );
        assert!(claude_transcript(home.path(), A).is_some());
        let other = home.path().join(".claude/projects/-home-me-other");
        fs::create_dir_all(&other).unwrap();
        fs::rename(
            first.join(format!("{A}.jsonl")),
            other.join(format!("{A}.jsonl")),
        )
        .unwrap();
        assert_eq!(
            claude_transcript(home.path(), A),
            Some(other.join(format!("{A}.jsonl")))
        );
        fs::remove_file(other.join(format!("{A}.jsonl"))).unwrap();
        assert_eq!(claude_transcript(home.path(), A), None);
        // Another account's folder is its own question.
        let elsewhere = TempDir::new().unwrap();
        write_claude(home.path(), A, &[user(A)]);
        assert!(claude_transcript(home.path(), A).is_some());
        assert_eq!(claude_transcript(elsewhere.path(), A), None);
    }

    fn write_claude(home: &Path, id: &str, lines: &[String]) {
        let dir = home.join(".claude/projects/-home-me-proj");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join(format!("{id}.jsonl")), lines.join("\n") + "\n").unwrap();
    }

    fn user(id: &str) -> String {
        format!(
            r#"{{"type":"user","sessionId":"{id}","message":{{"role":"user","content":"hi"}}}}"#
        )
    }

    fn cont(old: &str, new: &str) -> String {
        format!(r#"{{"type":"continued-in","sessionId":"{old}","continuedInSessionId":"{new}"}}"#)
    }

    #[test]
    fn missing_program_explains_path() {
        let msg = spawn_error("kennel-no-such-program", "boom");
        assert!(msg.starts_with("kennel-no-such-program isn't on your PATH"));
        // The key that retries is the app's to name; this text names none.
        assert!(msg.ends_with("then try again."));
        assert_eq!(spawn_error("/bin/x", "boom"), "Couldn't start /bin/x: boom");
        // A relative path is a path too, not a name PATH could fix.
        assert_eq!(
            spawn_error("./kennel-no-such-program", "boom"),
            "Couldn't start ./kennel-no-such-program: boom"
        );
    }

    #[test]
    fn command_drops_the_outer_session_markers() {
        let (launch, _) = start(Provider::Codex, Path::new("/tmp"));
        let cmd = launch.command();
        assert_eq!(cmd.get_env("CLAUDE_CODE_CHILD_SESSION"), None);
        assert_eq!(cmd.get_env("TMUX"), None);
        assert_eq!(cmd.get_env("KENNEL").and_then(|v| v.to_str()), Some("1"));
        assert_eq!(cmd.get_cwd().and_then(|v| v.to_str()), Some("/tmp"));
    }

    #[test]
    fn an_outer_terminals_resume_token_never_reaches_a_tab() {
        assert!(inherited("OSC7577_TOKEN"));
    }

    #[test]
    fn the_outer_terminal_stays_outside() {
        for key in [
            "GHOSTTY_RESOURCES_DIR",
            "KITTY_WINDOW_ID",
            "VTE_VERSION",
            "TMUX",
        ] {
            assert!(inherited(key), "{key}");
        }
        for key in ["HOME", "PATH", "TERM", "COLORTERM", "GHOST"] {
            assert!(!inherited(key), "{key}");
        }
    }

    #[test]
    fn an_outer_terminals_resume_token_never_reaches_a_tab() {
        assert!(inherited(crate::resume::TOKEN_VAR));
        let keys = vec![crate::resume::TOKEN_VAR.to_string(), "HOME".to_string()];
        assert_eq!(outer(&keys), vec![&keys[0]]);
    }

    // The words of a record reach the program as they are, in the folder it
    // reported, and the shell comes after it. A shell that is echo and a
    // program that is printf show what each got.
    #[test]
    fn a_resumed_program_gets_its_words_as_arguments_and_then_the_shell_runs() {
        let tmp = TempDir::new().unwrap();
        let record = crate::resume::Record {
            argv: ["printf", "%s|", "$(touch pwned)", "a b;c", "`id`", ""]
                .map(String::from)
                .to_vec(),
            cwd: Some(tmp.path().to_path_buf()),
            seen_cwd: None,
        };
        let mut launch = Launch {
            program: "/bin/echo".into(),
            args: vec!["-done".into()],
            cwd: "/".into(),
            env: vec![("KEEP".into(), "1".into())],
        };
        if !resumed(&mut launch, &record) {
            // Windows has no sh to hand the words to.
            return;
        }
        assert_eq!(launch.cwd, tmp.path());
        assert_eq!(launch.env, vec![("KEEP".to_string(), "1".to_string())]);
        let out = std::process::Command::new(&launch.program)
            .args(&launch.args)
            .current_dir(&launch.cwd)
            .output()
            .unwrap();
        assert_eq!(
            String::from_utf8_lossy(&out.stdout),
            "$(touch pwned)|a b;c|`id`||-done\n"
        );
        assert!(!tmp.path().join("pwned").exists());
    }

    #[test]
    fn a_program_that_is_gone_or_a_folder_that_is_gone_is_not_resumed() {
        let tmp = TempDir::new().unwrap();
        let shell = Launch {
            program: "/bin/zsh".into(),
            args: vec!["-l".into()],
            cwd: tmp.path().into(),
            env: Vec::new(),
        };
        let record = |argv: &[&str], cwd: Option<PathBuf>| crate::resume::Record {
            argv: argv.iter().map(|a| a.to_string()).collect(),
            cwd,
            seen_cwd: None,
        };
        let mut launch = shell.clone();
        let there = record(&["/no/such/folder/nvim"], None);
        assert!(!resumed(&mut launch, &there));
        let gone = record(&["nvim"], Some(tmp.path().join("deleted")));
        assert!(!resumed(&mut launch, &gone));
        // Neither touched the command the tab starts with.
        assert_eq!(launch, shell);
    }

    // Where the program runs again: the folder it reported, else where the
    // system saw it, else the tab's own. Only the first one stops the resume
    // when it is gone.
    #[test]
    fn a_resumed_program_goes_to_the_folder_it_said_or_was_seen_in_or_the_tabs() {
        let tmp = TempDir::new().unwrap();
        let folder = |name: &str| tmp.path().join(name);
        let (tab, said, seen) = (folder("tab"), folder("said"), folder("seen"));
        for dir in [&tab, &said, &seen] {
            std::fs::create_dir(dir).unwrap();
        }
        let shell = Launch {
            program: "/bin/zsh".into(),
            args: vec!["-l".into()],
            cwd: tab.clone(),
            env: Vec::new(),
        };
        let record = |cwd: Option<&Path>, seen_cwd: Option<&Path>| crate::resume::Record {
            argv: vec!["nvim".into()],
            cwd: cwd.map(Path::to_path_buf),
            seen_cwd: seen_cwd.map(Path::to_path_buf),
        };
        let at = |record: &crate::resume::Record| {
            let mut launch = shell.clone();
            resumed(&mut launch, record).then_some(launch.cwd)
        };
        if at(&record(None, None)).is_none() {
            // Windows has no sh to hand the words to.
            return;
        }
        assert_eq!(at(&record(None, None)), Some(tab.clone()));
        assert_eq!(at(&record(None, Some(&seen))), Some(seen.clone()));
        assert_eq!(at(&record(Some(&said), Some(&seen))), Some(said.clone()));
        // Where it was seen is gone: the tab's folder, and it still resumes.
        let gone = folder("deleted");
        assert_eq!(at(&record(None, Some(&gone))), Some(tab));
        // Where it said it must run is gone: it does not resume at all.
        assert_eq!(at(&record(Some(&gone), Some(&seen))), None);
    }

    #[test]
    fn the_launchers_activation_token_never_reaches_a_tab() {
        for key in ["XDG_ACTIVATION_TOKEN", "DESKTOP_STARTUP_ID"] {
            assert!(inherited(key), "{key}");
        }
    }

    #[test]
    fn an_editors_terminal_stays_outside_on_every_system() {
        let keys = |list: &[&str]| list.iter().map(|k| k.to_string()).collect::<Vec<_>>();
        let editor = keys(&[
            "VSCODE_GIT_IPC_HANDLE",
            "VSCODE_GIT_ASKPASS_MAIN",
            "GIT_ASKPASS",
            "CLAUDE_CODE_SSE_PORT",
            "ENABLE_IDE_INTEGRATION",
            "TERMINAL_EMULATOR",
            "__INTELLIJ_COMMAND_HISTFILE__",
            "PATH",
        ]);
        assert_eq!(outer(&editor).len(), editor.len() - 1);
        // Your own askpass helper, with no editor around, stays.
        let yours = keys(&["GIT_ASKPASS", "PATH"]);
        assert!(outer(&yours).is_empty());
    }

    #[test]
    fn a_git_hooks_variables_stay_outside() {
        let keys = |list: &[&str]| list.iter().map(|k| k.to_string()).collect::<Vec<_>>();
        // What git gave a post-commit hook that ran `kennel-desktop open`.
        let hook = keys(&[
            "GIT_INDEX_FILE",
            "GIT_AUTHOR_DATE",
            "GIT_AUTHOR_NAME",
            "GIT_AUTHOR_EMAIL",
            "GIT_EDITOR",
            "GIT_CONFIG_PARAMETERS",
            "GIT_PREFIX",
            "GIT_EXEC_PATH",
            "GIT_DIR",
            "GIT_WORK_TREE",
            "GIT_COMMON_DIR",
            "GIT_COMMITTER_NAME",
            "GIT_COMMITTER_EMAIL",
            "GIT_COMMITTER_DATE",
            "HOME",
            "PATH",
        ]);
        let dropped: Vec<&str> = outer(&hook).iter().map(|k| k.as_str()).collect();
        assert_eq!(dropped.len(), hook.len() - 2, "{dropped:?}");
        assert!(!dropped.contains(&"HOME") && !dropped.contains(&"PATH"));
        // Your own editor and name, from a profile, with no hook around, stay.
        let yours = keys(&[
            "GIT_EDITOR",
            "GIT_AUTHOR_NAME",
            "GIT_COMMITTER_EMAIL",
            "PATH",
        ]);
        assert!(outer(&yours).is_empty());
    }

    #[test]
    fn a_folders_git_name_still_reaches_its_tabs() {
        let (mut launch, _) = start(Provider::Codex, Path::new("/tmp"));
        launch
            .env
            .push(("GIT_AUTHOR_NAME".to_string(), "Work".to_string()));
        let cmd = launch.command();
        assert_eq!(
            cmd.get_env("GIT_AUTHOR_NAME").and_then(|v| v.to_str()),
            Some("Work")
        );
    }

    #[test]
    fn an_empty_account_variable_is_unset_for_the_tab() {
        let (mut launch, _) = start(Provider::Claude, Path::new("/tmp"));
        // Set further out, as kennel itself may have been started with it.
        launch
            .env
            .push(("CLAUDE_CONFIG_DIR".into(), "/home/me/.claude-work".into()));
        launch.env.push(("CLAUDE_CONFIG_DIR".into(), String::new()));
        launch.env.push(("CODEX_HOME".into(), String::new()));
        launch.env.push(("GIT_AUTHOR_NAME".into(), String::new()));
        let cmd = launch.command();
        assert_eq!(cmd.get_env("CLAUDE_CONFIG_DIR"), None);
        assert_eq!(cmd.get_env("CODEX_HOME"), None);
        // Any other empty variable is passed on as typed.
        assert_eq!(
            cmd.get_env("GIT_AUTHOR_NAME").and_then(|v| v.to_str()),
            Some("")
        );
        // The last one set wins, as it does for kennel (Roots::new).
        launch
            .env
            .push(("CLAUDE_CONFIG_DIR".into(), "/home/me/.claude-b".into()));
        let cmd = launch.command();
        assert_eq!(
            cmd.get_env("CLAUDE_CONFIG_DIR").and_then(|v| v.to_str()),
            Some("/home/me/.claude-b")
        );
    }

    fn cost(id: &str) -> String {
        format!(r#"{{"type":"cost-state","sessionId":"{id}"}}"#)
    }

    #[test]
    fn latest_without_record_is_input() {
        let home = TempDir::new().unwrap();
        write_claude(home.path(), A, &[user(A)]);
        assert_eq!(claude_latest(home.path(), A), A);
    }

    #[test]
    fn latest_follows_one_hop() {
        let home = TempDir::new().unwrap();
        write_claude(home.path(), A, &[user(A), cont(A, B), cost(A)]);
        write_claude(home.path(), B, &[user(B)]);
        assert_eq!(claude_latest(home.path(), A), B);
    }

    #[test]
    fn latest_follows_three_hops() {
        let home = TempDir::new().unwrap();
        write_claude(home.path(), A, &[user(A), cont(A, B)]);
        write_claude(home.path(), B, &[user(B), cont(B, C)]);
        write_claude(home.path(), C, &[user(C), cont(C, D)]);
        write_claude(home.path(), D, &[user(D)]);
        assert_eq!(claude_latest(home.path(), A), D);
        assert_eq!(claude_latest(home.path(), C), D);
    }

    #[test]
    fn latest_stops_on_cycle() {
        let home = TempDir::new().unwrap();
        write_claude(home.path(), A, &[cont(A, B)]);
        write_claude(home.path(), B, &[cont(B, A)]);
        assert_eq!(claude_latest(home.path(), A), B);
    }

    #[test]
    fn latest_stops_after_max_hops() {
        let home = TempDir::new().unwrap();
        let ids: Vec<String> = (0..80)
            .map(|i| format!("{i:08x}-0000-4000-8000-000000000000"))
            .collect();
        for pair in ids.windows(2) {
            write_claude(home.path(), &pair[0], &[cont(&pair[0], &pair[1])]);
        }
        assert_eq!(claude_latest(home.path(), &ids[0]), ids[MAX_HOPS]);
    }

    #[test]
    fn latest_keeps_target_without_transcript() {
        let home = TempDir::new().unwrap();
        write_claude(home.path(), A, &[user(A), cont(A, B)]);
        assert_eq!(claude_latest(home.path(), A), B);
    }

    fn claude_earlier(home: &Path, id: &str) -> Vec<String> {
        super::claude_earlier(&Roots::home(home), id)
    }

    #[test]
    fn earlier_walks_three_clears_back_newest_first() {
        let home = TempDir::new().unwrap();
        write_claude(home.path(), A, &[user(A), cont(A, B), cost(A)]);
        write_claude(home.path(), B, &[user(B), cont(B, C)]);
        write_claude(home.path(), C, &[user(C), cont(C, D)]);
        write_claude(home.path(), D, &[user(D)]);
        assert_eq!(claude_earlier(home.path(), D), [C, B, A]);
        assert_eq!(claude_earlier(home.path(), B), [A]);
        assert!(claude_earlier(home.path(), A).is_empty());
    }

    // One read of a project folder serves every session in it, and with a
    // time leaves out what claude last wrote before it: here A, written
    // long ago, ends the chain as a deleted transcript would.
    #[test]
    fn clears_read_once_walk_back_any_session_and_skip_old_transcripts() {
        let home = TempDir::new().unwrap();
        write_claude(home.path(), A, &[user(A), cont(A, B)]);
        write_claude(home.path(), B, &[user(B), cont(B, C)]);
        write_claude(home.path(), C, &[user(C), cont(C, D)]);
        write_claude(home.path(), D, &[user(D)]);
        let dir = super::claude_project(&Roots::home(home.path()), D).unwrap();
        let old = SystemTime::now() - Duration::from_secs(6 * 3600);
        let stale = File::options()
            .write(true)
            .open(dir.join(format!("{A}.jsonl")))
            .unwrap();
        stale.set_modified(old).unwrap();
        let all = super::Clears::read(&dir, None);
        assert_eq!(all.earlier(D), [C, B, A]);
        assert_eq!(all.earlier(B), [A]);
        let since = SystemTime::now() - Duration::from_secs(5 * 3600);
        let recent = super::Clears::read(&dir, Some(since));
        assert_eq!(recent.earlier(D), [C, B]);
        assert_eq!(recent.earlier(C), [B]);
        assert!(recent.earlier(B).is_empty());
        assert!(super::claude_project(&Roots::home(home.path()), "nope").is_none());
    }

    #[test]
    fn earlier_reads_the_folder_claude_config_dir_names() {
        let home = TempDir::new().unwrap();
        let config = home.path().join("work-account");
        let dir = config.join("projects/-home-me-proj");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join(format!("{A}.jsonl")), cont(A, B) + "\n").unwrap();
        fs::write(dir.join(format!("{B}.jsonl")), user(B) + "\n").unwrap();
        let vars = [(
            "CLAUDE_CONFIG_DIR".to_string(),
            config.display().to_string(),
        )];
        assert_eq!(
            super::claude_earlier(&Roots::new(home.path(), &vars), B),
            [A]
        );
        assert!(claude_earlier(home.path(), B).is_empty());
    }

    #[test]
    fn earlier_drops_a_session_resumed_and_used_after_its_clear() {
        let home = TempDir::new().unwrap();
        write_claude(home.path(), A, &[user(A), cont(A, B)]);
        write_claude(home.path(), B, &[user(B), cont(B, C), user(B)]);
        write_claude(home.path(), C, &[user(C)]);
        // B was used again after its /clear, so C did not come from it, and
        // B still came from A.
        assert!(claude_earlier(home.path(), C).is_empty());
        assert_eq!(claude_earlier(home.path(), B), [A]);
    }

    #[test]
    fn earlier_stops_at_a_cycle() {
        let home = TempDir::new().unwrap();
        write_claude(home.path(), A, &[cont(A, B)]);
        write_claude(home.path(), B, &[cont(B, C)]);
        write_claude(home.path(), C, &[cont(C, A)]);
        assert_eq!(claude_earlier(home.path(), A), [C, B]);
        assert_eq!(claude_earlier(home.path(), C), [B, A]);
    }

    #[test]
    fn earlier_ends_at_a_deleted_transcript() {
        let home = TempDir::new().unwrap();
        // B's transcript, which said it went on in C, is gone.
        write_claude(home.path(), A, &[user(A), cont(A, B)]);
        write_claude(home.path(), C, &[user(C)]);
        assert!(claude_earlier(home.path(), C).is_empty());
        assert!(claude_earlier(home.path(), B).is_empty());
    }

    #[test]
    fn earlier_never_matches_a_session_in_another_project() {
        let home = TempDir::new().unwrap();
        write_claude(home.path(), B, &[user(B)]);
        // The same id prefix, and even the same id, in another project.
        let other = home.path().join(".claude/projects/-home-me-proj-two");
        fs::create_dir_all(&other).unwrap();
        fs::write(other.join(format!("{A}.jsonl")), cont(A, B) + "\n").unwrap();
        let twin = "bbbbbbbb-0000-4000-8000-000000000009";
        fs::write(other.join(format!("{twin}.jsonl")), cont(twin, B) + "\n").unwrap();
        assert!(claude_earlier(home.path(), B).is_empty());
    }

    #[test]
    fn earlier_finds_the_record_in_the_tail_of_a_long_transcript() {
        let home = TempDir::new().unwrap();
        let filler = format!(
            r#"{{"type":"user","sessionId":"{A}","message":{{"content":"{}"}}}}"#,
            "x".repeat(4096)
        );
        let mut lines = vec![filler; (TAIL_BYTES as usize / 4096) * 3];
        lines.push(cont(A, B));
        write_claude(home.path(), A, &lines);
        write_claude(home.path(), B, &[user(B)]);
        let size = fs::metadata(claude_transcript(home.path(), A).unwrap())
            .unwrap()
            .len();
        assert!(size > TAIL_BYTES * 2);
        assert_eq!(claude_earlier(home.path(), B), [A]);
    }

    #[test]
    fn earlier_takes_only_session_ids() {
        let home = TempDir::new().unwrap();
        write_claude(home.path(), A, &[user(A)]);
        write_claude(home.path(), "notes", &[cont("notes", A)]);
        write_claude(home.path(), B, &[cont(B, "../../etc")]);
        assert!(claude_earlier(home.path(), A).is_empty());
        assert!(claude_earlier(home.path(), "../-home-me-proj/x").is_empty());
    }

    #[test]
    fn earlier_stops_after_twenty_steps() {
        let home = TempDir::new().unwrap();
        let ids: Vec<String> = (0..30)
            .map(|i| format!("{i:08x}-0000-4000-8000-000000000000"))
            .collect();
        for pair in ids.windows(2) {
            write_claude(home.path(), &pair[0], &[cont(&pair[0], &pair[1])]);
        }
        write_claude(home.path(), &ids[29], &[user(&ids[29])]);
        let earlier = claude_earlier(home.path(), &ids[29]);
        assert_eq!(earlier.len(), EARLIER_STEPS);
        assert_eq!(earlier[0], ids[28]);
        assert_eq!(earlier[19], ids[9]);
    }

    #[test]
    fn holding_back_resumes_the_session_itself_and_not_the_one_after_its_clear() {
        let home = TempDir::new().unwrap();
        write_claude(home.path(), A, &[user(A), cont(A, B)]);
        write_claude(home.path(), B, &[user(B)]);
        let (mut launch, id) = resume(Provider::Claude, Path::new("/w"), Some(A), home.path());
        assert_eq!(id.as_deref(), Some(B));
        hold_back(&mut launch, B, A);
        assert_eq!(launch.args, ["--resume", A]);
    }

    #[test]
    fn holding_back_resumes_even_when_the_session_after_has_no_transcript_yet() {
        let home = TempDir::new().unwrap();
        write_claude(home.path(), A, &[user(A), cont(A, B)]);
        let (mut launch, id) = resume(Provider::Claude, Path::new("/w"), Some(A), home.path());
        assert_eq!(id.as_deref(), Some(B));
        assert_eq!(launch.args, ["--session-id", B]);
        hold_back(&mut launch, B, A);
        assert_eq!(launch.args, ["--resume", A]);
    }

    #[test]
    fn a_held_session_writes_to_itself_until_it_is_used_again() {
        let home = TempDir::new().unwrap();
        let roots = Roots::home(home.path());
        write_claude(home.path(), A, &[user(A), cont(A, B)]);
        write_claude(home.path(), B, &[user(B), cont(B, C)]);
        write_claude(home.path(), C, &[user(C)]);
        let writes = |hold: &Hold| super::claude_writes(&roots, A, hold);
        assert_eq!(writes(&Hold::default()), C);
        // Held back from B, it stays on A, even with no tab on B or C.
        let from_b = Hold {
            from: Some(B.into()),
            others: Vec::new(),
        };
        assert_eq!(writes(&from_b), A);
        // A tab on the end of the chain holds it too.
        let others = Hold {
            from: None,
            others: vec![C.into()],
        };
        assert_eq!(writes(&others), A);
        // Used again and cleared into D, it follows its own /clear.
        write_claude(home.path(), A, &[user(A), cont(A, B), user(A), cont(A, D)]);
        assert_eq!(writes(&from_b), D);
        // Used again and not cleared, it is itself.
        write_claude(home.path(), A, &[user(A), cont(A, B), user(A)]);
        assert_eq!(writes(&from_b), A);
        assert_eq!(super::claude_next(&roots, A), None);
    }

    #[test]
    fn around_is_one_step_back_and_one_step_forward() {
        let home = TempDir::new().unwrap();
        write_claude(home.path(), A, &[user(A), cont(A, B)]);
        write_claude(home.path(), B, &[user(B), cont(B, C)]);
        write_claude(home.path(), C, &[user(C), cont(C, D), user(C)]);
        let at = |id| super::claude_around(&claude_transcript(home.path(), id).unwrap());
        assert_eq!(at(A), (None, Some(B.to_string())));
        assert_eq!(at(B), (Some(A.to_string()), Some(C.to_string())));
        // C was used again after its /clear: it went on in nothing.
        assert_eq!(at(C), (Some(B.to_string()), None));
        assert_eq!(
            super::claude_around(Path::new("/nowhere/notes.jsonl")),
            (None, None)
        );
    }

    #[test]
    fn latest_ignores_record_when_old_session_was_reused() {
        let home = TempDir::new().unwrap();
        write_claude(home.path(), A, &[cont(A, B), user(A), cost(A)]);
        write_claude(home.path(), B, &[cost(B)]);
        assert_eq!(claude_latest(home.path(), A), A);
    }

    #[test]
    fn latest_reads_only_the_tail() {
        let home = TempDir::new().unwrap();
        let mut lines = vec![cont(A, B)];
        lines.extend(
            (0..4000).map(|_| format!(r#"{{"type":"system","pad":"{}"}}"#, "x".repeat(100))),
        );
        write_claude(home.path(), A, &lines);
        assert_eq!(claude_latest(home.path(), A), A);
    }

    #[test]
    fn tail_drops_partial_first_line() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("t.jsonl");
        fs::write(&path, "first line\nsecond\nthird\n").unwrap();
        assert_eq!(read_tail(&path, 13).unwrap(), b"second\nthird\n");
        assert_eq!(read_tail(&path, 10).unwrap(), b"third\n");
        assert_eq!(
            read_tail(&path, 100).unwrap(),
            b"first line\nsecond\nthird\n"
        );
    }

    #[test]
    fn transcript_rejects_bad_ids() {
        let home = TempDir::new().unwrap();
        write_claude(home.path(), A, &[user(A)]);
        fs::write(home.path().join(".claude/secret.jsonl"), "x").unwrap();
        assert!(claude_transcript(home.path(), A).is_some());
        assert!(claude_transcript(home.path(), "../secret").is_none());
        assert!(claude_transcript(home.path(), "a/b").is_none());
        assert!(claude_transcript(home.path(), "").is_none());
        assert!(claude_transcript(home.path(), B).is_none());
    }

    #[test]
    fn resume_claude_with_transcript() {
        let home = TempDir::new().unwrap();
        write_claude(home.path(), A, &[user(A), cont(A, B)]);
        write_claude(home.path(), B, &[user(B)]);
        let (launch, id) = resume(Provider::Claude, Path::new("/w"), Some(A), home.path());
        assert_eq!(launch.program, "claude");
        assert_eq!(launch.args, ["--resume", B]);
        assert_eq!(id.as_deref(), Some(B));
    }

    #[test]
    fn resume_claude_without_transcript_reuses_id() {
        let home = TempDir::new().unwrap();
        let (launch, id) = resume(Provider::Claude, Path::new("/w"), Some(A), home.path());
        assert_eq!(launch.args, ["--session-id", A]);
        assert_eq!(id.as_deref(), Some(A));
    }

    #[test]
    fn resume_claude_bad_id_starts_fresh() {
        let home = TempDir::new().unwrap();
        let (launch, id) = resume(Provider::Claude, Path::new("/w"), Some("../x"), home.path());
        let id = id.unwrap();
        assert!(Uuid::parse_str(&id).is_ok());
        assert_eq!(launch.args, ["--session-id", id.as_str()]);
    }

    #[test]
    fn a_fork_resumes_the_original_under_a_new_id_it_names() {
        let id = fork_id();
        assert!(Uuid::parse_str(&id).is_ok() && id != A);
        let launch = fork(A, &id, Path::new("/w")).unwrap();
        assert_eq!(launch.program, "claude");
        assert_eq!(
            launch.args,
            ["--resume", A, "--fork-session", "--session-id", id.as_str()]
        );
        assert_eq!(launch.cwd, Path::new("/w"));
        // Nothing that could pass for an option or a path goes on the line.
        assert!(fork("--help", &id, Path::new("/w")).is_none());
        assert!(fork(A, "../x", Path::new("/w")).is_none());
    }

    #[test]
    fn a_fork_without_its_own_transcript_forks_again_after_a_restart() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path();
        let cwd = home.join("w");
        fs::create_dir_all(&cwd).unwrap();
        // Named, so the test never reads kennel's own environment.
        let claude = home.join("claude");
        let vars = [(
            "CLAUDE_CONFIG_DIR".to_string(),
            claude.display().to_string(),
        )];
        let id = fork_id();
        let mut spec = spec(&cwd, None);
        spec.provider = Provider::Claude;
        spec.session = Some(id.clone());
        spec.forked_from = Some(A.into());
        // What a later kennel reads back from tabs.json.
        let json = serde_json::to_string(&spec).unwrap();
        let spec: TabSpec = serde_json::from_str(&json).unwrap();
        assert_eq!(spec.forked_from.as_deref(), Some(A));

        let (launch, session) = for_tab(&spec, &[], &vars, home, false).unwrap();
        let fork = ["--resume", A, "--fork-session", "--session-id", id.as_str()];
        assert_eq!(launch.args, fork);
        assert_eq!(session.as_deref(), Some(id.as_str()));
        // A new session in the tab is not a fork.
        let (launch, _) = for_tab(&spec, &[], &vars, home, true).unwrap();
        assert!(!launch.args.iter().any(|a| a == "--fork-session"));

        // Once claude has written the fork, the tab resumes it like any other.
        let project = claude.join("projects").join("-w");
        fs::create_dir_all(&project).unwrap();
        fs::write(project.join(format!("{id}.jsonl")), "{}\n").unwrap();
        let (launch, _) = for_tab(&spec, &[], &vars, home, false).unwrap();
        assert_eq!(launch.args, ["--resume", id.as_str()]);

        // An older tabs.json, without the field, loads as no fork.
        let old = json.replace(&format!(",\"forked_from\":\"{A}\""), "");
        assert!(!old.contains("forked_from"));
        let spec: TabSpec = serde_json::from_str(&old).unwrap();
        assert_eq!(spec.forked_from, None);
    }

    #[test]
    fn a_task_goes_last_after_the_options() {
        let (mut launch, id) = start(Provider::Claude, Path::new("/w"));
        let id = id.unwrap();
        add_task(&mut launch, "  fix the login bug\n");
        assert_eq!(
            launch.args,
            ["--session-id", id.as_str(), "--", "fix the login bug"]
        );
        let (mut launch, _) = start(Provider::Codex, Path::new("/w"));
        add_task(&mut launch, "-v explains");
        assert_eq!(launch.args, ["--", "-v explains"]);
        // One word could name a subcommand; blank adds nothing.
        add_task(&mut launch, "doctor");
        assert_eq!(launch.args.last().unwrap(), "doctor ");
        let before = launch.args.clone();
        add_task(&mut launch, "  \n ");
        assert_eq!(launch.args, before);
    }

    #[test]
    fn a_brief_windows_would_cut_is_held_for_typing_and_others_go_on_the_line() {
        let brief = "Go on with a task.\n\nAsked first: fix \"login\" & signup (both)";
        let (mut launch, _) = start(Provider::Codex, Path::new("/w"));
        let shim = Path::new(r"C:\npm\codex.cmd");
        assert_eq!(
            add_task_or_hold(&mut launch, Some(shim), brief).as_deref(),
            Some(brief)
        );
        assert!(!launch.args.contains(&"--".to_string()));
        // An exe, or a program kennel couldn't find, takes it as it is.
        let exe = Path::new(r"C:\bin\codex.exe");
        assert_eq!(add_task_or_hold(&mut launch, Some(exe), brief), None);
        assert_eq!(launch.args, ["--", brief]);
        let (mut launch, _) = start(Provider::Codex, Path::new("/w"));
        assert_eq!(add_task_or_hold(&mut launch, None, "-v first"), None);
        assert_eq!(launch.args, ["--", "-v first"]);
        // A shim with a plain task needs no typing.
        let (mut launch, _) = start(Provider::Codex, Path::new("/w"));
        assert_eq!(
            add_task_or_hold(&mut launch, Some(shim), "fix the test"),
            None
        );
        assert_eq!(launch.args, ["--", "fix the test"]);
    }

    #[test]
    fn only_claude_and_codex_take_a_task() {
        let mut s = spec(Path::new("/w"), None);
        assert!(!takes_task(&s));
        s.provider = Provider::Claude;
        assert!(takes_task(&s));
        s.provider = Provider::Codex;
        assert!(takes_task(&s));
        s.agent = Some("opencode".into());
        assert!(!takes_task(&s));
    }

    #[test]
    fn start_claude_uses_new_uuid() {
        let (launch, id) = start(Provider::Claude, Path::new("/w"));
        let id = id.unwrap();
        assert!(Uuid::parse_str(&id).is_ok());
        assert_eq!(launch.args, ["--session-id", id.as_str()]);
        assert_eq!(launch.cwd, Path::new("/w"));
    }

    #[test]
    fn resume_codex() {
        let home = TempDir::new().unwrap();
        let cwd = Path::new("/w");
        let (launch, id) = resume(Provider::Codex, cwd, Some(A), home.path());
        assert_eq!(
            (launch.program.as_str(), launch.args.as_slice()),
            ("codex", &["resume".to_string(), A.to_string()][..])
        );
        assert_eq!(id.as_deref(), Some(A));
        let (launch, id) = start(Provider::Codex, cwd);
        assert!(launch.args.is_empty());
        assert_eq!(id, None);
    }

    #[test]
    fn a_codex_tab_with_no_session_id_starts_a_new_session_not_the_folders_last() {
        let home = TempDir::new().unwrap();
        let mut tab = spec(Path::new("/w"), None);
        tab.provider = Provider::Codex;
        let (launch, id) = for_tab(&tab, &[], &[], home.path(), false).unwrap();
        assert_eq!(launch.program, "codex");
        assert!(launch.args.is_empty(), "{:?}", launch.args);
        assert_eq!(id, None);
    }

    #[test]
    fn a_shell_tab_starts_the_system_shell_fresh() {
        let home = TempDir::new().unwrap();
        let (launch, id) = resume(Provider::Shell, Path::new("/w"), Some(A), home.path());
        // Whatever the system's shell starts with, never the session.
        assert!(
            !launch
                .args
                .iter()
                .any(|a| a.contains(A) || a.contains("resume"))
        );
        assert_eq!((launch.program, launch.args), platform::default_shell());
        assert_eq!(id, None);
    }

    #[test]
    fn every_launch_sets_env() {
        let home = TempDir::new().unwrap();
        for provider in Provider::ALL {
            let (launch, _) = resume(provider, Path::new("/w"), None, home.path());
            let env: Vec<(&str, &str)> = launch
                .env
                .iter()
                .map(|(k, v)| (k.as_str(), v.as_str()))
                .collect();
            assert_eq!(
                env,
                [
                    ("TERM", "xterm-256color"),
                    ("COLORTERM", "truecolor"),
                    ("KENNEL", "1")
                ]
            );
        }
    }

    #[test]
    fn utc_date_known_days() {
        let at = |secs| UNIX_EPOCH + Duration::from_secs(secs);
        assert_eq!(utc_date(at(0)), (1970, 1, 1));
        assert_eq!(utc_date(at(951_782_400)), (2000, 2, 29));
        assert_eq!(utc_date(at(1_792_108_800 + 86_399)), (2026, 10, 16));
    }

    fn write_rollout(
        home: &Path,
        day: (u32, u32, u32),
        id: &str,
        cwd: &Path,
        stamp: &str,
    ) -> PathBuf {
        let dir = home.join(format!(
            ".codex/sessions/{:04}/{:02}/{:02}",
            day.0, day.1, day.2
        ));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join(format!("rollout-2026-10-16T10-00-00-{id}.jsonl"));
        let meta = serde_json::json!({
            "timestamp": stamp,
            "type": "session_meta",
            "payload": { "id": id, "timestamp": stamp, "cwd": cwd, "originator": "codex-tui" },
        });
        fs::write(&path, format!("{meta}\n{{\"type\":\"event_msg\"}}\n")).unwrap();
        path
    }

    fn set_mtime(path: &Path, t: SystemTime) {
        let file = File::options().write(true).open(path).unwrap();
        file.set_times(FileTimes::new().set_modified(t)).unwrap();
    }

    #[test]
    fn discover_codex_picks_the_right_rollout() {
        let home = TempDir::new().unwrap();
        let work = TempDir::new().unwrap();
        let other = TempDir::new().unwrap();
        let now = SystemTime::now();
        let today = utc_date(now);
        let since = now - Duration::from_secs(60);
        let at = |secs: i64| {
            let t = if secs < 0 {
                since - Duration::from_secs(secs.unsigned_abs())
            } else {
                since + Duration::from_secs(secs as u64)
            };
            format!("{}.000Z", iso_utc(t))
        };

        write_rollout(home.path(), today, A, other.path(), &at(1));
        let old = write_rollout(home.path(), today, B, work.path(), &at(-3600));
        set_mtime(&old, since - Duration::from_secs(3600));
        write_rollout(home.path(), today, C, work.path(), &at(2));
        // Started before this tab and still being written in another terminal.
        let elsewhere = "ffffffff-0000-4000-8000-000000000006";
        write_rollout(home.path(), today, elsewhere, work.path(), &at(-600));
        write_rollout(
            home.path(),
            (2020, 1, 1),
            "0000-ancient",
            work.path(),
            "2020-01-01T00:00:00Z",
        );
        write_rollout(home.path(), today, D, work.path(), &at(3));
        let late = "eeeeeeee-0000-4000-8000-000000000005";
        write_rollout(home.path(), today, late, work.path(), &at(9));

        let taken = [C.to_string(), late.to_string()];
        assert_eq!(
            discover_codex(home.path(), work.path(), since, &taken).as_deref(),
            Some(D)
        );
        let taken = [C.to_string(), D.to_string(), late.to_string()];
        assert_eq!(
            discover_codex(home.path(), work.path(), since, &taken),
            None
        );
    }

    #[test]
    fn discover_codex_takes_no_rollout_that_could_be_another_ones() {
        let home = TempDir::new().unwrap();
        let work = TempDir::new().unwrap();
        let now = SystemTime::now();
        let since = now - Duration::from_secs(60);
        let at = |secs| format!("{}.000Z", iso_utc(since + Duration::from_secs(secs)));
        let find = |since, taken: &[&str]| {
            let taken: Vec<String> = taken.iter().map(|s| s.to_string()).collect();
            super::discover_codex(&Roots::home(home.path()), work.path(), since, &taken)
        };
        // Started in this folder after the tab did, in another terminal or
        // another tab: either could be this tab's.
        write_rollout(home.path(), utc_date(now), C, work.path(), &at(2));
        write_rollout(home.path(), utc_date(now), D, work.path(), &at(9));
        assert_eq!(find(since, &[]), None);
        assert_eq!(find(since, &[D]).as_deref(), Some(C));
        // Another codex tab started 7 s later: it sees only D, which began
        // after it, and the earlier tab waits until that one has taken D.
        let other = since + Duration::from_secs(7);
        assert_eq!(find(other, &[]).as_deref(), Some(D));
        assert_eq!(find(other, &[D]), None);
        assert_eq!(find(since, &[D]).as_deref(), Some(C));
    }

    #[test]
    fn discover_codex_matches_canonical_cwd() {
        let home = TempDir::new().unwrap();
        let work = TempDir::new().unwrap();
        let link = home.path().join("link");
        platform::symlink_dir(work.path(), &link).unwrap();
        let since = SystemTime::now() - Duration::from_secs(60);
        let stamp = format!("{}.000Z", iso_utc(since + Duration::from_secs(1)));
        write_rollout(
            home.path(),
            utc_date(SystemTime::now()),
            A,
            work.path(),
            &stamp,
        );
        assert_eq!(
            discover_codex(home.path(), &link, since, &[]).as_deref(),
            Some(A)
        );
    }

    #[test]
    fn iso_timestamps_sort_like_codex_ones() {
        let t = UNIX_EPOCH + Duration::from_secs(1_792_141_745);
        assert_eq!(iso_utc(t), "2026-10-16T09:09:05");
        assert!("2026-10-16T09:09:05.188Z" >= iso_utc(t).as_str());
        assert!("2026-10-16T09:09:04.999Z" < iso_utc(t).as_str());
        // A start time written with no fraction sorts with the same second.
        assert!("2026-10-16T09:09:05Z" >= iso_utc(t).as_str());
    }

    #[test]
    fn discover_codex_without_sessions_dir() {
        let home = TempDir::new().unwrap();
        assert_eq!(
            discover_codex(home.path(), Path::new("/w"), SystemTime::now(), &[]),
            None
        );
    }

    // Two codex tabs opened a second apart in one folder: by time alone
    // neither can tell which rollout is its own, but each codex holds its
    // own open.
    #[test]
    fn two_codex_tabs_a_second_apart_learn_their_sessions_from_what_they_hold_open() {
        let home = TempDir::new().unwrap();
        let work = TempDir::new().unwrap();
        let now = SystemTime::now();
        let since = now - Duration::from_secs(60);
        let at = |secs| format!("{}.000Z", iso_utc(since + Duration::from_secs(secs)));
        let first = write_rollout(home.path(), utc_date(now), C, work.path(), &at(2));
        let second = write_rollout(home.path(), utc_date(now), D, work.path(), &at(3));
        let later = since + Duration::from_secs(1);
        assert_eq!(discover_codex(home.path(), work.path(), since, &[]), None);
        assert_eq!(discover_codex(home.path(), work.path(), later, &[]), None);
        let roots = Roots::home(home.path());
        let socket = PathBuf::from("/dev/null");
        let open = [socket.clone(), first.clone()];
        assert_eq!(codex_held(&roots, &open, None, &[]).as_deref(), Some(C));
        assert_eq!(
            codex_held(&roots, std::slice::from_ref(&second), None, &[]).as_deref(),
            Some(D)
        );
        // Its own session, once known, is not news; one another tab has
        // is not this tab's.
        assert_eq!(codex_held(&roots, &open, Some(C), &[C.into()]), None);
        assert_eq!(codex_held(&roots, &open, None, &[C.into()]), None);
        // Holding two at once says nothing for sure.
        assert_eq!(
            codex_held(&roots, &[first, second.clone()], None, &[]),
            None
        );
        // A rollout under another account is another codex's.
        let other = Roots::home(work.path());
        assert_eq!(codex_held(&other, &[second], None, &[]), None);
    }

    // codex's shared server (0.157 and later) writes every rollout of its
    // account, so a tab's tree that holds none says nothing about which is
    // the tab's: then, and only then, the tab goes by time.
    #[test]
    fn a_tree_that_holds_no_rollout_under_codexs_shared_server_is_served() {
        let home = tempfile::tempdir().unwrap();
        let roots = Roots::home(home.path());
        let codex = home.path().join(".codex");
        let rollout = codex.join("sessions/2026/11/01/rollout-2026-11-01T10-00-00-c.jsonl");
        fs::create_dir_all(rollout.parent().unwrap()).unwrap();
        fs::write(&rollout, "").unwrap();
        let terminal = [PathBuf::from("/dev/null")];
        let own = [PathBuf::from("/dev/null"), rollout.clone()];
        assert!(!codex_served(&roots, &terminal));
        for pid in ["daemon.pid", "app-server.pid"] {
            let server = codex.join("app-server-daemon");
            fs::create_dir_all(&server).unwrap();
            fs::write(server.join(pid), "{}").unwrap();
            assert!(codex_served(&roots, &terminal), "{pid}");
            // A codex that writes its own (--no-daemon, an older one).
            assert!(!codex_served(&roots, &own), "{pid}");
            fs::remove_file(server.join(pid)).unwrap();
        }
        // Another account's server is not this one's.
        let work = Roots {
            codex: home.path().join(".codex-work"),
            ..roots.clone()
        };
        fs::write(codex.join("app-server-daemon/daemon.pid"), "{}").unwrap();
        assert!(!codex_served(&work, &terminal));
    }

    // A rollout whose session_meta says another program or codex itself
    // started it, with the rest as write_rollout writes it.
    fn write_child_rollout(
        home: &Path,
        id: &str,
        cwd: &Path,
        started: serde_json::Value,
    ) -> PathBuf {
        let path = write_rollout(home, (2026, 1, 2), id, cwd, "2026-01-02T00:00:00Z");
        let mut payload =
            serde_json::json!({ "id": id, "timestamp": "2026-01-02T00:00:00Z", "cwd": cwd });
        for (key, value) in started.as_object().unwrap() {
            payload[key] = value.clone();
        }
        let meta = serde_json::json!({ "type": "session_meta", "payload": payload });
        fs::write(&path, format!("{meta}\n")).unwrap();
        path
    }

    // The agent in a tab runs `codex exec` as a tool call, or codex starts
    // a sub-agent: the tab's tree then holds that rollout beside its own.
    // The tab keeps its conversation, and a new tab never takes the child's.
    #[test]
    fn a_codex_tab_never_takes_the_rollout_of_a_codex_its_own_codex_started() {
        let home = TempDir::new().unwrap();
        let work = TempDir::new().unwrap();
        let roots = Roots::home(home.path());
        let own = write_rollout(
            home.path(),
            (2026, 1, 2),
            C,
            work.path(),
            "2026-01-02T00:00:00Z",
        );
        let exec = write_child_rollout(
            home.path(),
            "0eeeeeee-0000-4000-8000-0000000000e1",
            work.path(),
            serde_json::json!({ "originator": "codex_exec", "source": "exec" }),
        );
        let agent = write_child_rollout(
            home.path(),
            "0eeeeeee-0000-4000-8000-0000000000e2",
            work.path(),
            serde_json::json!({ "originator": "codex_cli_rs", "source": { "subagent": "review" } }),
        );
        let mcp = write_child_rollout(
            home.path(),
            "0eeeeeee-0000-4000-8000-0000000000e3",
            work.path(),
            serde_json::json!({ "source": "mcp" }),
        );
        let taken = [C.to_string()];
        for child in [&exec, &agent, &mcp] {
            let open = [own.clone(), child.clone()];
            assert_eq!(codex_held(&roots, &open, Some(C), &taken), None);
            assert_eq!(codex_held(&roots, &open, None, &[]).as_deref(), Some(C));
            // Between the tab's codex closing its rollout and opening the
            // next, the child's is all it holds, and still not the tab's.
            assert_eq!(
                codex_held(&roots, std::slice::from_ref(child), Some(C), &taken),
                None
            );
        }
        // A session typed in, under codex's own originator, is a tab's.
        let typed = write_child_rollout(
            home.path(),
            D,
            work.path(),
            serde_json::json!({ "originator": "codex_cli_rs", "source": "cli" }),
        );
        assert_eq!(
            codex_held(&roots, &[typed], Some(C), &taken).as_deref(),
            Some(D)
        );
    }

    // While the tab's codex still holds the rollout the tab knows, a second
    // one it holds (say, one a child codex of an unknown kind writes) never
    // moves the tab.
    #[test]
    fn a_codex_tab_keeps_its_session_while_its_codex_still_holds_it() {
        let home = TempDir::new().unwrap();
        let work = TempDir::new().unwrap();
        let roots = Roots::home(home.path());
        let own = write_rollout(
            home.path(),
            (2026, 1, 2),
            C,
            work.path(),
            "2026-01-02T00:00:00Z",
        );
        let other = write_rollout(
            home.path(),
            (2026, 1, 2),
            D,
            work.path(),
            "2026-01-02T00:00:01Z",
        );
        let taken = [C.to_string()];
        assert_eq!(
            codex_held(&roots, &[own.clone(), other.clone()], Some(C), &taken),
            None
        );
        assert_eq!(
            codex_held(&roots, &[other], Some(C), &taken).as_deref(),
            Some(D)
        );
    }

    // After codex's /resume or /new the tab's codex holds another rollout,
    // and the tab follows it.
    #[test]
    fn a_codex_tab_follows_the_rollout_its_codex_moved_to() {
        let home = TempDir::new().unwrap();
        let work = TempDir::new().unwrap();
        let old = "0aaaaaaa-0000-4000-8000-00000000000a";
        let resumed = write_rollout(
            home.path(),
            (2026, 1, 2),
            old,
            work.path(),
            "2026-01-02T00:00:00Z",
        );
        let roots = Roots::home(home.path());
        let taken = [C.to_string()];
        assert_eq!(
            codex_held(&roots, &[resumed], Some(C), &taken).as_deref(),
            Some(old)
        );
    }

    fn claude_tab(id: &str) -> TabSpec {
        let mut tab = spec(Path::new("/w"), None);
        tab.provider = Provider::Claude;
        tab.session = Some(id.into());
        tab
    }

    // The tab was dragged out of a folder whose CLAUDE_CONFIG_DIR is
    // ~/.claude-acme, its folder was deleted, or the variable was edited:
    // its conversation is still in ~/.claude-acme.
    #[test]
    fn a_tab_moved_off_its_account_finds_its_session_there_instead_of_starting_blank() {
        let home = TempDir::new().unwrap();
        let other = TempDir::new().unwrap();
        write_claude(other.path(), A, &[user(A)]);
        let acme = other.path().join(".claude");
        let here = Roots::home(home.path());
        let mut tab = claude_tab(A);
        let accounts = [here.claude.clone(), acme.clone()];
        assert_eq!(moved_from(&tab, &here, &accounts), Some(acme.clone()));
        // Known by the account it last ran under, even with no folder
        // pointing there any more.
        tab.account = Some(acme.clone());
        assert_eq!(moved_from(&tab, &here, &[]), Some(acme.clone()));
        // Back under its own account it resumes.
        let acme_roots = Roots {
            claude: acme.clone(),
            codex: here.codex.clone(),
        };
        assert_eq!(moved_from(&tab, &acme_roots, &accounts), None);
        // A session written nowhere yet starts under the account it has.
        assert_eq!(moved_from(&claude_tab(B), &here, &accounts), None);
        // A custom agent keeps its sessions its own way.
        tab.agent = Some("x".into());
        assert_eq!(moved_from(&tab, &here, &accounts), None);
    }

    // A fork not written yet copies its original when it starts, so it is
    // moved when the original is under another account.
    #[test]
    fn a_fork_not_written_yet_is_moved_with_the_session_it_copies() {
        let home = TempDir::new().unwrap();
        let other = TempDir::new().unwrap();
        write_claude(other.path(), A, &[user(A)]);
        let acme = other.path().join(".claude");
        let here = Roots::home(home.path());
        let mut fork = claude_tab(B);
        fork.forked_from = Some(A.into());
        let accounts = [acme.clone()];
        assert_eq!(moved_from(&fork, &here, &accounts), Some(acme.clone()));
        let acme_roots = Roots {
            claude: acme.clone(),
            codex: here.codex.clone(),
        };
        assert_eq!(moved_from(&fork, &acme_roots, &accounts), None);
    }

    #[test]
    fn a_codex_tab_moved_off_its_account_finds_its_rollout_there() {
        let home = TempDir::new().unwrap();
        let work = TempDir::new().unwrap();
        let acme = TempDir::new().unwrap();
        write_rollout(
            acme.path(),
            (2026, 1, 2),
            C,
            work.path(),
            "2026-01-02T00:00:00Z",
        );
        let acme_codex = acme.path().join(".codex");
        let here = Roots::home(home.path());
        let mut tab = claude_tab(C);
        tab.provider = Provider::Codex;
        assert_eq!(
            moved_from(&tab, &here, std::slice::from_ref(&acme_codex)),
            Some(acme_codex.clone())
        );
        let acme_roots = Roots {
            claude: here.claude.clone(),
            codex: acme_codex.clone(),
        };
        assert_eq!(moved_from(&tab, &acme_roots, &[acme_codex]), None);
    }

    // The desktop app walks codex's sessions/ off the UI thread: until it
    // has, moved_from_with names the folder to walk and decides nothing.
    #[test]
    fn a_codex_rollout_not_looked_for_yet_is_left_to_the_caller() {
        let home = TempDir::new().unwrap();
        let acme = TempDir::new().unwrap().path().join(".codex");
        let here = Roots::home(home.path());
        let mut tab = claude_tab(C);
        tab.provider = Provider::Codex;
        let accounts = [acme.clone()];
        let unknown = |dir: &Path| Unknown {
            dir: dir.to_path_buf(),
            id: C.to_string(),
        };
        let none = |_: &Path, _: &str| None;
        assert_eq!(
            moved_from_with(&tab, &here, &accounts, none),
            Err(unknown(&here.codex))
        );
        // Not under its place's account: the next one is asked about.
        let not_here = |dir: &Path, _: &str| (dir == here.codex).then_some(false);
        assert_eq!(
            moved_from_with(&tab, &here, &accounts, not_here),
            Err(unknown(&acme))
        );
        let there = |dir: &Path, _: &str| Some(dir == acme);
        assert_eq!(
            moved_from_with(&tab, &here, &accounts, there),
            Ok(Some(acme.clone()))
        );
        // Claude transcripts are found by name and never left to it.
        let tab = claude_tab(A);
        assert_eq!(moved_from_with(&tab, &here, &accounts, none), Ok(None));
    }

    #[test]
    fn an_older_tabs_file_has_no_account_and_loads_as_it_did() {
        let old =
            r#"{"cwd":"/w","provider":"claude","session":"aaaaaaaa-0000-4000-8000-000000000001"}"#;
        let tab: TabSpec = serde_json::from_str(old).unwrap();
        assert_eq!(tab.account, None);
        assert!(!serde_json::to_string(&tab).unwrap().contains("account"));
    }
}
