//! Coding agents you add beyond claude, codex and the shell. kennel can't
//! learn another CLI's session ids, so an agent is a command line that
//! starts a new session, and optionally one that continues its latest
//! session, run in the tab's folder. A CLI that takes a session id from its
//! caller gets two more, with `{id}` where the id goes: one that starts a
//! session under an id kennel makes, and one that resumes it, so its tab
//! wakes into its own session as claude's does. They live in agents.json
//! next to tabs.json, small enough to edit by hand, even while kennel runs:
//!
//! ```json
//! { "agents": [ { "name": "opencode", "command": "opencode", "resume": "opencode --continue" } ] }
//! ```

use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::launch;
use crate::platform;
use crate::provider::Provider;
use crate::state::{self, Trouble};

const FILE: &str = "agents.json";
const NAME_CHARS: usize = 24;

// Where a session id goes in command_with_id and resume_with_id.
pub const ID: &str = "{id}";

// The icons an agent's mark can name; anything else is drawn as text.
pub const ICONS: [&str; 5] = ["bot", "cpu", "star", "terminal", "globe"];
pub const DEFAULT_ICON: &str = "bot";

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Agent {
    pub name: String,
    pub command: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resume: Option<String>,
    // One of ICONS, or up to two characters. None draws DEFAULT_ICON.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mark: Option<String>,
    // A new session under the id kennel makes, in place of `command`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command_with_id: Option<String>,
    // That session again, in place of `resume`, once the tab has its id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resume_with_id: Option<String>,
}

impl Agent {
    fn new(name: &str, command: &str, resume: Option<&str>, mark: Option<&str>) -> Agent {
        Agent {
            name: name.into(),
            command: command.into(),
            resume: resume.map(String::from),
            mark: mark.map(String::from),
            ..Agent::default()
        }
    }

    // The two command lines that give a tab its own session, both or neither.
    fn with_ids(mut self, command: &str, resume: &str) -> Agent {
        self.command_with_id = Some(command.into());
        self.resume_with_id = Some(resume.into());
        self
    }

    // Whether waking a tab that holds `session` (None for one that never
    // had an id) goes on with a session, or starts a new one. An id that
    // isn't one, from a hand-edited tabs.json, never reaches the command
    // line (launch.rs), so it counts as none.
    pub fn resumes(&self, session: Option<&str>) -> bool {
        let id = session.is_some_and(launch::is_session_id);
        self.resume.is_some() || (self.resume_with_id.is_some() && id)
    }
}

// A command line's words with `id` put where it says {id}. The id goes in
// after the line is split, so it is always part of one word.
pub fn words_with_id(line: &str, id: &str) -> Option<Vec<String>> {
    let words = words(line)?;
    Some(words.into_iter().map(|w| w.replace(ID, id)).collect())
}

// What a tab runs, as the new tab dialog and the settings offer it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Program {
    Builtin(Provider),
    Agent(String),
}

impl Program {
    pub fn label(&self) -> &str {
        match self {
            Program::Builtin(provider) => provider.label(),
            Program::Agent(name) => name,
        }
    }

    // The built-ins, then your agents, in the order you added them.
    pub fn all(agents: &[Agent]) -> Vec<Program> {
        Provider::ALL
            .map(Program::Builtin)
            .into_iter()
            .chain(agents.iter().map(|a| Program::Agent(a.name.clone())))
            .collect()
    }
}

#[derive(Serialize, Deserialize)]
struct Disk {
    #[serde(default)]
    agents: Vec<Agent>,
}

pub fn find<'a>(agents: &'a [Agent], name: &str) -> Option<&'a Agent> {
    agents.iter().find(|a| a.name == name)
}

// How a preset's product is written, as its vendor writes it: the short
// name for tab rows and toasts, the whole one where it is introduced.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Brand {
    pub short: &'static str,
    pub full: &'static str,
}

// The brand of an agent whose name is still a preset's key. A name you
// gave an agent is yours and is shown as you wrote it, so anything else,
// "OpenCode" or "oc" included, has none.
pub fn brand(name: &str) -> Option<Brand> {
    BRANDS
        .iter()
        .find(|(key, _, _)| *key == name)
        .map(|&(_, short, full)| Brand { short, full })
}

// Checked on each vendor's site or README on 2026-12-01. goose, omp and fx
// are lowercase by their own brand.
const BRANDS: [(&str, &str, &str); 30] = [
    ("opencode", "OpenCode", "OpenCode"),
    ("gemini", "Gemini", "Gemini CLI"),
    ("aider", "Aider", "Aider"),
    ("cursor", "Cursor", "Cursor CLI (legacy)"),
    ("copilot", "Copilot", "GitHub Copilot CLI"),
    ("grok", "Grok", "Grok Build"),
    ("agy", "Antigravity", "Antigravity CLI"),
    ("amp", "Amp", "Amp"),
    ("droid", "Droid", "Droid CLI"),
    ("kimi", "Kimi", "Kimi Code CLI"),
    ("kilo", "Kilo", "Kilo Code CLI"),
    ("crush", "Crush", "Crush"),
    ("qwen", "Qwen", "Qwen Code"),
    ("pi", "Pi", "Pi"),
    ("omp", "omp", "omp"),
    ("devin", "Devin", "Devin CLI"),
    ("hermes", "Hermes", "Hermes Agent"),
    ("goose", "goose", "goose"),
    ("cline", "Cline", "Cline CLI"),
    ("openhands", "OpenHands", "OpenHands CLI"),
    ("kiro", "Kiro", "Kiro CLI"),
    ("codewhale", "Codewhale", "Codewhale"),
    ("openclaude", "OpenClaude", "OpenClaude"),
    ("qoder", "Qoder", "Qoder CLI"),
    ("vibe", "Vibe", "Mistral Vibe"),
    ("auggie", "Auggie", "Auggie CLI"),
    ("command-code", "Command Code", "Command Code"),
    ("maki", "Maki", "Maki"),
    ("fx", "fx", "fx"),
    ("rovodev", "Rovo Dev", "Rovo Dev CLI"),
];

// A missing file is no agents. A broken one is moved aside like a broken
// tabs.json, so saving from the settings page never writes over your edit.
pub fn load(dir: &Path) -> (Vec<Agent>, Option<Trouble>) {
    let path = dir.join(FILE);
    let text = match state::read(&path) {
        Ok(Some(text)) => text,
        Ok(None) => return (Vec::new(), None),
        Err(trouble) => return (Vec::new(), Some(trouble)),
    };
    match serde_json::from_str::<Disk>(&text) {
        Ok(disk) => (with_preset_ids(disk.agents), None),
        Err(err) => (Vec::new(), Some(state::quarantine(&path, &err.to_string()))),
    }
}

// The agents as agents.json has them, read the way a second kennel must
// read a running one's files: a broken file is no agents and stays where
// it is, for the running kennel to move aside.
pub fn peek(dir: &Path) -> Vec<Agent> {
    std::fs::read_to_string(dir.join(FILE))
        .ok()
        .and_then(|text| serde_json::from_str::<Disk>(state::without_bom(&text)).ok())
        .map_or_else(Vec::new, |disk| disk.agents)
}

// The preset with id lines whose name and commands `agent` still has.
fn id_preset<'a>(presets: &'a [Agent], agent: &Agent) -> Option<&'a Agent> {
    presets.iter().find(|p| {
        p.command_with_id.is_some()
            && p.name == agent.name
            && p.command == agent.command
            && p.resume == agent.resume
    })
}

// A preset's id lines are never written to agents.json: they come from
// presets() each time it loads, and only while the agent's name, command
// and resume are still the preset's. So an edit to `command` or `resume`
// in the file takes over from them, instead of being passed over for id
// lines kennel wrote there. A file with id lines of its own keeps them.
fn with_preset_ids(agents: Vec<Agent>) -> Vec<Agent> {
    let presets = presets();
    agents
        .into_iter()
        .map(|agent| {
            let untouched = agent.command_with_id.is_none() && agent.resume_with_id.is_none();
            match id_preset(&presets, &agent) {
                Some(preset) if untouched => Agent {
                    command_with_id: preset.command_with_id.clone(),
                    resume_with_id: preset.resume_with_id.clone(),
                    ..agent
                },
                _ => agent,
            }
        })
        .collect()
}

fn without_preset_ids(agents: &[Agent]) -> Vec<Agent> {
    let presets = presets();
    agents
        .iter()
        .map(|agent| match id_preset(&presets, agent) {
            Some(preset)
                if preset.command_with_id == agent.command_with_id
                    && preset.resume_with_id == agent.resume_with_id =>
            {
                Agent {
                    command_with_id: None,
                    resume_with_id: None,
                    ..agent.clone()
                }
            }
            _ => agent.clone(),
        })
        .collect()
}

pub fn save(dir: &Path, agents: &[Agent]) -> io::Result<()> {
    state::make_dir(dir)?;
    let disk = Disk {
        agents: without_preset_ids(agents),
    };
    let mut json = serde_json::to_vec_pretty(&disk)?;
    json.push(b'\n');
    state::write_whole(&dir.join(FILE), &json)
}

// Tidies an agent typed into the settings page, or says what is wrong with it.
pub fn check(agent: Agent, others: &[Agent]) -> Result<Agent, &'static str> {
    let name = agent.name.trim().to_string();
    let command = agent.command.trim().to_string();
    let resume = agent
        .resume
        .map(|r| r.trim().to_string())
        .filter(|r| !r.is_empty());
    let mark = agent
        .mark
        .map(|m| m.trim().to_string())
        .filter(|m| !m.is_empty());
    let tidy = |line: Option<String>| line.map(|l| l.trim().to_string()).filter(|l| !l.is_empty());
    let command_with_id = tidy(agent.command_with_id);
    let resume_with_id = tidy(agent.resume_with_id);
    if name.is_empty() {
        return Err("Give it a name");
    }
    if name.chars().count() > NAME_CHARS || name.chars().any(char::is_control) {
        return Err("Keep the name short, up to 24 characters");
    }
    if Provider::ALL.iter().any(|p| p.label() == name) || find(others, &name).is_some() {
        return Err("That name is taken");
    }
    match words(&command) {
        None => return Err("The command has a quote that never closes"),
        Some(words) if words.is_empty() => return Err("Say which command starts it"),
        Some(_) => {}
    }
    if resume.as_deref().is_some_and(|r| words(r).is_none()) {
        return Err("The resume command has a quote that never closes");
    }
    if let Some(mark) = &mark
        && !ICONS.contains(&mark.as_str())
        && mark.chars().count() > 2
    {
        return Err("The icon is bot, cpu, star, terminal, globe or up to two characters");
    }
    if command_with_id.is_some() != resume_with_id.is_some() {
        return Err("Starting and resuming by id go together: give both or neither");
    }
    for line in [&command_with_id, &resume_with_id].into_iter().flatten() {
        match words(line) {
            None => return Err("A command with an id has a quote that never closes"),
            Some(words) if !words.iter().any(|w| w.contains(ID)) => {
                return Err("A command with an id says where it goes, with {id}");
            }
            Some(_) => {}
        }
    }
    Ok(Agent {
        name,
        command,
        resume,
        mark,
        command_with_id,
        resume_with_id,
    })
}

// Splits a command line into words like a shell would for a simple
// command: spaces separate, quotes group, a backslash keeps the next
// character. No variables, globs or pipes: the first word is the program.
// None when a quote never closes. On Windows a backslash is only part of a
// path, so `C:\tools\aider.exe` stays whole.
pub fn words(line: &str) -> Option<Vec<String>> {
    split(line, platform::BACKSLASH_ESCAPES)
}

fn split(line: &str, escapes: bool) -> Option<Vec<String>> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut started = false;
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        match c {
            ' ' | '\t' | '\n' => {
                if started {
                    words.push(std::mem::take(&mut word));
                    started = false;
                }
            }
            '\'' => {
                started = true;
                loop {
                    match chars.next()? {
                        '\'' => break,
                        c => word.push(c),
                    }
                }
            }
            '"' => {
                started = true;
                loop {
                    match chars.next()? {
                        '"' => break,
                        '\\' if escapes => word.push(chars.next()?),
                        c => word.push(c),
                    }
                }
            }
            '\\' if escapes => {
                started = true;
                word.push(chars.next()?);
            }
            c => {
                started = true;
                word.push(c);
            }
        }
    }
    if started {
        words.push(word);
    }
    Some(words)
}

// Agents whose start and resume commands were checked against their own
// docs (the first eight on 2026-10-17, the rest and a re-check of those on
// 2026-10-19, all again on 2026-12-01). A resume runs the CLI's own
// continue-latest flag, and only where its docs say that latest is this
// folder's (directory, workspace or project): gemini, pi, qwen, vibe, crush
// and most of the newer ones say so; aider keeps its history in a file
// named by a relative path; opencode's docs just say "last", though its
// code lists the folder's sessions. The rest get no resume, because their
// docs read as the latest session anywhere (cursor), say nothing about
// where (droid, goose, openhands, qoder, auggie), or need an id kennel
// can't learn (amp, cline): waking such a tab into another folder's
// conversation would be worse than starting a new one. Long flags
// throughout, since several CLIs give -c another meaning. The new tab
// dialog offers every one whose command is on PATH; the order is roughly
// how widely they're used.
//
// Exact resume (checked 2026-11-16, grok and copilot 2026-12-01): qwen, pi,
// goose, grok and copilot take a session id or name from their caller, so
// kennel makes one and the tab wakes into that session; their id flags are
// cited beside each. kennel reads none of their files for it. The others
// can resume an id but only one the CLI made, which kennel would have to
// read out of its store: opencode 1.x's is a database (2.x makes a session
// for an unknown id, untried here), gemini's moved between versions (its
// docs name a folder by a hash of the project, its code names one by a
// short id from a registry), and cursor's isn't documented. amp keeps
// threads on its server, crush documents no id flag, and aider has no
// sessions, only a history file in the folder. Those keep the resume they
// had.
pub fn presets() -> Vec<Agent> {
    vec![
        // https://opencode.ai/docs/ : `opencode` starts the TUI (2.x installs
        // as `@opencode/cli`, the command unchanged). `--continue` / `-c`
        // "Continue the last session", from the folder's sessions in its
        // code (packages/cli/src/commands/commands.ts).
        Agent::new("opencode", "opencode", Some("opencode --continue"), None),
        // https://github.com/google-gemini/gemini-cli/blob/main/docs/cli/session-management.md :
        // `--resume` / `-r` "loads the most recent session", per project.
        Agent::new("gemini", "gemini", Some("gemini --resume"), Some("star")),
        // https://aider.chat/docs/config/options.html : `--restore-chat-history`
        // "Restore the previous chat history messages (default: False)",
        // from `--chat-history-file`, by default `.aider.chat.history.md`.
        Agent::new(
            "aider",
            "aider",
            Some("aider --restore-chat-history"),
            Some("terminal"),
        ),
        // https://docs.grok.com/build/whats-new.md : the legacy Cursor CLI,
        // `agent`, now a channel of Grok Build (`cursor-agent update
        // --channel grok` moves to `grok`, the grok preset). Kept so an
        // agents.json naming it still loads. `agent resume` "resumes the
        // latest conversation", folder unsaid.
        Agent::new("cursor", "agent", None, Some("cpu")),
        // https://docs.github.com/en/copilot/reference/copilot-cli-reference/cli-command-reference :
        // `copilot` starts it. `--continue` falls back in the end to "the
        // globally most recent session", which could be any folder's.
        // `--session-id ID`: "If the ID matches an existing session ...
        // that session ... is resumed. If nothing matches, a new session is
        // created only when the value is a valid UUID", so one line does both.
        Agent::new("copilot", "copilot", None, None)
            .with_ids("copilot --session-id {id}", "copilot --session-id {id}"),
        // https://docs.grok.com/build/cli/reference.md : `grok` starts Grok
        // Build; `--continue` "Continue the most recent session for the
        // current directory". `--session-id <UUID>` "Use a specific UUID for
        // a new session", `--resume [<ID>]` "Resume a session by ID".
        Agent::new("grok", "grok", Some("grok --continue"), None)
            .with_ids("grok --session-id {id}", "grok --resume {id}"),
        // https://antigravity.google/docs/cli/conversations.md : Google's
        // Antigravity CLI, `agy`; `--continue` resumes "the single most
        // recent conversation associated with your active workspace".
        Agent::new("agy", "agy", Some("agy --continue"), Some("star")),
        // https://ampcode.com/docs/cli : `amp` starts it; continuing a thread
        // needs its id (`amp threads continue T-…`), which kennel can't learn.
        Agent::new("amp", "amp", None, None),
        // https://docs.factory.com/droid-cli/cli-reference : `droid`;
        // `--resume` with no id takes the last modified session, folder unsaid.
        Agent::new("droid", "droid", None, None),
        // https://www.kimi.com/code/docs/en/kimi-code-cli/reference/kimi-command :
        // `kimi`; `--continue` "Continue the most recent session in the
        // current working directory".
        Agent::new("kimi", "kimi", Some("kimi --continue"), None),
        // https://kilo.ai/docs/code-with-ai/platforms/cli : `kilo`;
        // `--continue` "Resume your last conversation from the current
        // workspace".
        Agent::new("kilo", "kilo", Some("kilo --continue"), None),
        // https://github.com/charmbracelet/crush (internal/cmd/root.go, the
        // CLI's own help): `--continue` "Continue the most recent session";
        // its README keys sessions to the project's folder. (-c is --cwd.)
        Agent::new("crush", "crush", Some("crush --continue"), None),
        // https://github.com/QwenLM/qwen-code/blob/main/packages/cli/src/config/top-level-options.ts :
        // `--continue` "Resume the most recent session for the current project."
        // https://qwenlm.github.io/qwen-code-docs/1.x/en/users/cli-reference/ :
        // `--session-id <id>` "Use a specific session ID", `--resume [id]`
        // "Resume a previous session by identifier".
        Agent::new("qwen", "qwen", Some("qwen --continue"), None)
            .with_ids("qwen --session-id {id}", "qwen --resume {id}"),
        // https://github.com/earendil-works/pi/blob/main/packages/coding-agent/docs/usage.md :
        // `pi --continue` from the same folder resumes its most recent session.
        // https://github.com/earendil-works/pi/blob/main/packages/coding-agent/docs/cli.md :
        // `--session-id <id>` "Opens the current directory's existing session
        // with the ID, or creates it otherwise", so one line does both.
        Agent::new("pi", "pi", Some("pi --continue"), Some("π"))
            .with_ids("pi --session-id {id}", "pi --session-id {id}"),
        // https://github.com/can1357/oh-my-pi (docs/cli-reference.md): `omp`;
        // `--continue` falls back to the newest session for this folder.
        Agent::new("omp", "omp", Some("omp --continue"), None),
        // https://docs.devin.ai/cli/reference/commands : `devin`; `--continue`
        // "Resume the most recent session in the current directory".
        Agent::new("devin", "devin", Some("devin --continue"), None),
        // https://hermes-agent.nousresearch.com/docs/reference/cli-commands :
        // `hermes`; `--continue` resumes the most recent session, scoped to
        // the workspace like `--resume latest`.
        Agent::new("hermes", "hermes", Some("hermes --continue"), None),
        // https://goose-docs.ai/docs/guides/goose-cli-commands : `goose
        // session` starts one; `-r` resumes "your last session", folder unsaid.
        // `--name` "Give the session a name", and `--resume --name` resumes
        // the session of that name, so kennel names it after the id it makes.
        Agent::new("goose", "goose session", None, None).with_ids(
            "goose session --name kennel-{id}",
            "goose session --resume --name kennel-{id}",
        ),
        // https://docs.cline.bot/cli/cli-reference : `cline`; there is
        // no continue flag, only `--id <session-id>`.
        Agent::new("cline", "cline", None, None),
        // https://docs.openhands.dev/openhands/usage/cli/resume : `openhands`;
        // `--resume --last` is the most recent conversation, from one store
        // for every folder.
        Agent::new("openhands", "openhands", None, None),
        // https://kiro.dev/docs/reference/cli-commands/ : `kiro-cli`;
        // `--resume` "Resume the previous conversation from this directory".
        Agent::new("kiro", "kiro-cli", Some("kiro-cli --resume"), None),
        // https://github.com/codewhale-hq/Codewhale (docs/MODES.md): `codewhale`;
        // `--continue` "resume the most recent session in this workspace".
        Agent::new("codewhale", "codewhale", Some("codewhale --continue"), None),
        // https://github.com/Twigpine/openclaude : `openclaude`; `--continue`
        // "most recent conversation in the current directory".
        Agent::new(
            "openclaude",
            "openclaude",
            Some("openclaude --continue"),
            None,
        ),
        // https://docs.qoder.com/cli/cli-reference : `qoder`; `--continue`
        // "Resume the most recent session.", folder unsaid.
        Agent::new("qoder", "qoder", None, None),
        // https://docs.mistral.ai/vibe/code/cli/work-with-cli : `vibe`; "The
        // picker, --continue, and --resume without an ID only list sessions
        // started in the current directory."
        Agent::new("vibe", "vibe", Some("vibe --continue"), None),
        // https://docs.augmentcode.com/cli/reference.md : `auggie`;
        // `--continue` "Resume the most recent conversation", folder unsaid.
        Agent::new("auggie", "auggie", None, None),
        // https://commandcode.ai/docs/reference/cli : `command-code` (its
        // `cmd` alias would be cmd.exe on Windows); `--continue` "Continue
        // the most recent session in the current directory".
        Agent::new(
            "command-code",
            "command-code",
            Some("command-code --continue"),
            None,
        ),
        // https://maki.sh/docs/cli/ : `maki`; `--continue` "Resume the most
        // recent session in this directory".
        Agent::new("maki", "maki", Some("maki --continue"), None),
        // https://fx.sh/docs/using-fx/cli : `fx`; `--continue` "Continue the
        // conversation remembered for this workspace".
        Agent::new("fx", "fx", Some("fx --continue"), None),
        // https://support.atlassian.com/rovo/docs/rovo-dev-cli-commands/ :
        // Rovo Dev runs as `acli rovodev run`; `--restore` "restore the last
        // session from the current workspace".
        Agent::new(
            "rovodev",
            "acli rovodev run",
            Some("acli rovodev run --restore"),
            None,
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn agent(name: &str, command: &str) -> Agent {
        Agent::new(name, command, None, None)
    }

    #[test]
    fn words_split_like_a_shell() {
        let unix = |s| split(s, true);
        let words = |s| unix(s).unwrap();
        assert_eq!(words("opencode --continue"), ["opencode", "--continue"]);
        assert_eq!(words("  a   b "), ["a", "b"]);
        assert_eq!(
            words(r#"run "two words" 'it''s' x\ y"#),
            ["run", "two words", "its", "x y"]
        );
        assert_eq!(words(r#"a "" b"#), ["a", "", "b"]);
        assert_eq!(words(r#""say \"hi\"""#), [r#"say "hi""#]);
        assert!(words("").is_empty());
        assert_eq!(unix("a 'open"), None);
        assert_eq!(unix(r"a \"), None);
    }

    #[test]
    fn backslashes_stay_in_windows_paths() {
        let windows = |s| split(s, false);
        assert_eq!(
            windows(r"C:\tools\aider.exe --model x").unwrap(),
            [r"C:\tools\aider.exe", "--model", "x"]
        );
        // Quotes still group, around a path with a space in it.
        assert_eq!(
            windows(r#""C:\Program Files\pi\pi.exe" --continue"#).unwrap(),
            [r"C:\Program Files\pi\pi.exe", "--continue"]
        );
        assert_eq!(windows(r"a \").unwrap(), ["a", r"\"]);
        assert_eq!(windows(r#"a "open\"#), None);
    }

    #[test]
    fn check_tidies_and_refuses() {
        let typed = Agent::new(" oc ", " opencode ", Some("  "), Some(" "));
        assert_eq!(check(typed, &[]), Ok(agent("oc", "opencode")));
        assert!(check(agent("", "x"), &[]).is_err());
        assert!(check(agent("claude", "x"), &[]).is_err());
        assert!(check(agent("oc", "x"), &[agent("oc", "y")]).is_err());
        assert!(check(agent("oc", "  "), &[]).is_err());
        assert!(check(agent("oc", "x 'y"), &[]).is_err());
        assert!(check(agent(&"n".repeat(25), "x"), &[]).is_err());
        let marked = |mark| check(Agent::new("oc", "x", None, Some(mark)), &[]);
        assert!(marked("cpu").is_ok());
        assert!(marked("π").is_ok());
        // The form calls it an icon, and so does what it says back.
        assert_eq!(
            marked("abc"),
            Err("The icon is bot, cpu, star, terminal, globe or up to two characters")
        );
    }

    #[test]
    fn presets_are_valid_and_distinct() {
        let mut taken = Vec::new();
        for preset in presets() {
            let checked = check(preset.clone(), &taken).unwrap();
            assert_eq!(checked, preset);
            // A resume runs the same program it starts, with long flags only:
            // several CLIs give -c another meaning (crush's --cwd, say).
            if let Some(resume) = &preset.resume {
                let program = |line: &str| words(line).unwrap()[0].clone();
                assert_eq!(program(resume), program(&preset.command), "{}", preset.name);
                let short = words(resume)
                    .unwrap()
                    .into_iter()
                    .any(|w| w.starts_with('-') && !w.starts_with("--") && w.len() == 2);
                assert!(!short, "{} resumes with a short flag", preset.name);
            }
            // Its id lines run the same program too, and put the id in.
            for line in [&preset.command_with_id, &preset.resume_with_id]
                .into_iter()
                .flatten()
            {
                let program = |line: &str| words(line).unwrap()[0].clone();
                assert_eq!(program(line), program(&preset.command), "{}", preset.name);
                assert!(line.contains(ID), "{}", preset.name);
            }
            taken.push(checked);
        }
        assert!(presets().len() >= 30);
    }

    #[test]
    fn every_preset_has_a_brand_and_only_its_own_key_finds_it() {
        let names: Vec<String> = presets().into_iter().map(|p| p.name).collect();
        for name in &names {
            let brand = brand(name).unwrap_or_else(|| panic!("{name} has no brand"));
            assert!(!brand.short.is_empty() && brand.full.contains(brand.short));
        }
        assert_eq!(BRANDS.len(), names.len());
        assert!(
            BRANDS
                .iter()
                .all(|(key, _, _)| names.iter().any(|n| n == key))
        );
        let opencode = brand("opencode").unwrap();
        assert_eq!((opencode.short, opencode.full), ("OpenCode", "OpenCode"));
        let copilot = brand("copilot").unwrap();
        assert_eq!(
            (copilot.short, copilot.full),
            ("Copilot", "GitHub Copilot CLI")
        );
        assert_eq!(brand("goose").unwrap().short, "goose");
        // A name you changed, or your own agent's, is shown as you wrote it.
        for mine in ["OpenCode", "opencode ", "oc", "my-cli", "claude", ""] {
            assert_eq!(brand(mine), None, "{mine:?}");
        }
    }

    // The presets changed by the check against each vendor's docs on
    // 2026-12-01, as their docs give them.
    #[test]
    fn presets_follow_their_vendors_docs() {
        let find = |name: &str| presets().into_iter().find(|p| p.name == name).unwrap();
        let lines = |p: Agent| (p.command, p.resume, p.command_with_id, p.resume_with_id);
        let some = |s: &str| Some(s.to_string());
        assert_eq!(
            lines(find("copilot")),
            (
                "copilot".into(),
                None,
                some("copilot --session-id {id}"),
                some("copilot --session-id {id}")
            )
        );
        assert_eq!(
            lines(find("grok")),
            (
                "grok".into(),
                some("grok --continue"),
                some("grok --session-id {id}"),
                some("grok --resume {id}")
            )
        );
        assert_eq!(
            lines(find("vibe")),
            ("vibe".into(), some("vibe --continue"), None, None)
        );
        assert_eq!(
            lines(find("opencode")),
            ("opencode".into(), some("opencode --continue"), None, None)
        );
        // Cursor's CLI is now a channel of Grok Build. Its key stays, so an
        // agents.json naming it loads, and its brand says it is the old one.
        assert_eq!(lines(find("cursor")), ("agent".into(), None, None, None));
        let cursor = brand("cursor").unwrap();
        assert_eq!(
            (cursor.short, cursor.full),
            ("Cursor", "Cursor CLI (legacy)")
        );
        assert_eq!(brand("grok").unwrap().full, "Grok Build");

        // A tab of each wakes into its own session once it has an id.
        let id = "0b5c1f4e-1d2a-4c3b-9e8f-7a6b5c4d3e2f";
        assert!(find("copilot").resumes(Some(id)));
        assert!(!find("copilot").resumes(None));
        assert!(find("grok").resumes(Some(id)));
        assert!(find("vibe").resumes(None));
    }

    #[test]
    fn a_copilot_or_grok_saved_before_it_had_ids_takes_them() {
        let tmp = tempfile::tempdir().unwrap();
        let old: Vec<Agent> = ["copilot", "grok"]
            .iter()
            .map(|name| Agent {
                command_with_id: None,
                resume_with_id: None,
                ..presets().into_iter().find(|p| p.name == *name).unwrap()
            })
            .collect();
        save(tmp.path(), &old).unwrap();
        let (loaded, trouble) = load(tmp.path());
        assert!(trouble.is_none());
        assert_eq!(
            loaded[0].command_with_id.as_deref(),
            Some("copilot --session-id {id}")
        );
        assert_eq!(
            loaded[1].resume_with_id.as_deref(),
            Some("grok --resume {id}")
        );
        // A vibe saved with no resume, as the preset was, keeps none.
        let vibe = agent("vibe", "vibe");
        save(tmp.path(), std::slice::from_ref(&vibe)).unwrap();
        assert_eq!(load(tmp.path()).0, [vibe]);
    }

    #[test]
    fn load_save_and_broken_files() {
        let tmp = tempfile::tempdir().unwrap();
        assert_eq!(load(tmp.path()), (Vec::new(), None));
        let agents = vec![presets()[0].clone(), agent("mine", "my-cli --fast")];
        save(tmp.path(), &agents).unwrap();
        assert_eq!(load(tmp.path()), (agents, None));

        let hand = r#"{"agents":[{"name":"x","command":"x","future":1}]}"#;
        fs::write(tmp.path().join(FILE), hand).unwrap();
        assert_eq!(load(tmp.path()).0, [agent("x", "x")]);

        fs::write(tmp.path().join(FILE), "{ nope").unwrap();
        let (agents, msg) = load(tmp.path());
        assert!(agents.is_empty());
        assert!(msg.unwrap().text.contains("agents.json.bad"));
        assert!(tmp.path().join("agents.json.bad").exists());
    }

    #[test]
    fn a_peek_reads_the_names_and_leaves_a_broken_file_where_it_is() {
        let tmp = tempfile::tempdir().unwrap();
        assert!(peek(tmp.path()).is_empty());
        save(tmp.path(), &[agent("mine", "my-cli")]).unwrap();
        assert_eq!(peek(tmp.path())[0].name, "mine");
        fs::write(tmp.path().join(FILE), "{ nope").unwrap();
        assert!(peek(tmp.path()).is_empty());
        assert!(tmp.path().join(FILE).exists());
        assert!(!tmp.path().join("agents.json.bad").exists());
    }

    #[test]
    fn id_lines_come_in_pairs_and_say_where_the_id_goes() {
        let with = |start: Option<&str>, resume: Option<&str>| {
            let agent = Agent {
                command_with_id: start.map(String::from),
                resume_with_id: resume.map(String::from),
                ..agent("x", "x")
            };
            check(agent, &[])
        };
        let ok = with(Some(" x --id {id} "), Some("x --resume={id}")).unwrap();
        assert_eq!(ok.command_with_id.as_deref(), Some("x --id {id}"));
        assert!(with(Some("x --id {id}"), None).is_err());
        assert!(with(None, Some("x --resume {id}")).is_err());
        assert!(with(Some("x --id"), Some("x --resume {id}")).is_err());
        assert!(with(Some("x '{id}"), Some("x --resume {id}")).is_err());
        assert_eq!(with(Some(" "), Some("")), Ok(agent("x", "x")));
    }

    #[test]
    fn the_id_is_always_one_word() {
        let words = words_with_id("x --session-id {id} --name=kennel-{id}", "a b").unwrap();
        assert_eq!(words, ["x", "--session-id", "a b", "--name=kennel-a b"]);
    }

    #[test]
    fn a_preset_added_before_it_had_ids_takes_them_until_you_change_it() {
        let tmp = tempfile::tempdir().unwrap();
        let pi = presets().into_iter().find(|p| p.name == "pi").unwrap();
        let old = Agent {
            command_with_id: None,
            resume_with_id: None,
            ..pi.clone()
        };
        let changed = Agent {
            command: "pi --model big".into(),
            ..old.clone()
        };
        let mine = Agent {
            command_with_id: Some("pi --mine {id}".into()),
            resume_with_id: Some("pi --mine {id}".into()),
            ..pi.clone()
        };
        save(tmp.path(), &[old, changed.clone(), mine.clone()]).unwrap();
        let (loaded, trouble) = load(tmp.path());
        assert!(trouble.is_none());
        assert_eq!(loaded, [pi, changed, mine]);
    }

    #[test]
    fn a_preset_whose_resume_you_changed_takes_no_ids() {
        let tmp = tempfile::tempdir().unwrap();
        let qwen = presets().into_iter().find(|p| p.name == "qwen").unwrap();
        let mine = Agent {
            resume: Some("qwen --continue --model big".into()),
            command_with_id: None,
            resume_with_id: None,
            ..qwen
        };
        save(tmp.path(), std::slice::from_ref(&mine)).unwrap();
        assert_eq!(load(tmp.path()).0, [mine]);
    }

    #[test]
    fn a_preset_is_saved_without_its_id_lines_so_a_hand_edit_wins() {
        let tmp = tempfile::tempdir().unwrap();
        let qwen = presets().into_iter().find(|p| p.name == "qwen").unwrap();
        // Saved as settings saves it, after adding any agent.
        save(tmp.path(), std::slice::from_ref(&qwen)).unwrap();
        let text = fs::read_to_string(tmp.path().join(FILE)).unwrap();
        assert!(!text.contains("with_id"), "{text}");
        assert_eq!(load(tmp.path()).0, std::slice::from_ref(&qwen));
        // Then its command is edited by hand: that command runs.
        let edited = text.replace(r#""command": "qwen""#, r#""command": "qwen --model big""#);
        assert_ne!(edited, text);
        fs::write(tmp.path().join(FILE), edited).unwrap();
        let (loaded, _) = load(tmp.path());
        assert_eq!(loaded[0].command, "qwen --model big");
        assert_eq!(loaded[0].command_with_id, None);
        assert_eq!(loaded[0].resume_with_id, None);
        // Id lines a user wrote for a preset's name are theirs, and saved.
        let own = Agent {
            command_with_id: Some("qwen --session-id {id} --model big".into()),
            ..qwen
        };
        save(tmp.path(), std::slice::from_ref(&own)).unwrap();
        assert_eq!(load(tmp.path()).0, [own]);
    }

    #[test]
    fn only_a_tab_with_a_session_id_resumes_by_id() {
        let goose = presets().into_iter().find(|p| p.name == "goose").unwrap();
        assert_eq!(goose.resume, None);
        let id = "0b5c1f4e-1d2a-4c3b-9e8f-7a6b5c4d3e2f";
        assert!(goose.resumes(Some(id)));
        assert!(!goose.resumes(None));
        // One run_agent throws away, from a hand-edited tabs.json.
        assert!(!goose.resumes(Some("x --yolo")));
        assert!(!goose.resumes(Some("")));
        let qwen = presets().into_iter().find(|p| p.name == "qwen").unwrap();
        assert!(qwen.resumes(None));
        assert!(!agent("x", "x").resumes(Some(id)));
    }

    #[test]
    fn an_agents_file_from_before_ids_loads_unchanged() {
        let tmp = tempfile::tempdir().unwrap();
        let hand =
            r#"{"agents":[{"name":"oc","command":"opencode","resume":"opencode --continue"}]}"#;
        fs::write(tmp.path().join(FILE), hand).unwrap();
        let (loaded, _) = load(tmp.path());
        assert_eq!(
            loaded,
            [Agent::new(
                "oc",
                "opencode",
                Some("opencode --continue"),
                None
            )]
        );
        // And one written now reads the same to a kennel from before.
        save(tmp.path(), &loaded).unwrap();
        let text = fs::read_to_string(tmp.path().join(FILE)).unwrap();
        assert!(!text.contains("with_id"));
    }

    #[test]
    fn programs_list_builtins_first() {
        let all = Program::all(&[agent("oc", "opencode")]);
        let labels: Vec<&str> = all.iter().map(Program::label).collect();
        assert_eq!(labels, ["claude", "codex", "shell", "oc"]);
    }
}
