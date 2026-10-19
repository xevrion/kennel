//! Coding agents you add beyond claude, codex and the shell. kennel can't
//! learn another CLI's session ids, so an agent is two command lines: one
//! that starts a new session, and optionally one that continues its latest
//! session, run in the tab's folder. They live in agents.json next to
//! tabs.json, small enough to edit by hand, even while kennel runs:
//!
//! ```json
//! { "agents": [ { "name": "opencode", "command": "opencode", "resume": "opencode --continue" } ] }
//! ```

use std::fs;
use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::platform;
use crate::provider::Provider;
use crate::state;

const FILE: &str = "agents.json";
const NAME_CHARS: usize = 24;

// The icons an agent's mark can name; anything else is drawn as text.
pub const ICONS: [&str; 5] = ["bot", "cpu", "star", "terminal", "globe"];
pub const DEFAULT_ICON: &str = "bot";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Agent {
    pub name: String,
    pub command: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resume: Option<String>,
    // One of ICONS, or up to two characters. None draws DEFAULT_ICON.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mark: Option<String>,
}

impl Agent {
    fn new(name: &str, command: &str, resume: Option<&str>, mark: Option<&str>) -> Agent {
        Agent {
            name: name.into(),
            command: command.into(),
            resume: resume.map(String::from),
            mark: mark.map(String::from),
        }
    }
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

// A missing file is no agents. A broken one is moved aside like a broken
// tabs.json, so saving from the settings page never writes over your edit.
pub fn load(dir: &Path) -> (Vec<Agent>, Option<String>) {
    let path = dir.join(FILE);
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return (Vec::new(), None),
        Err(err) => return (Vec::new(), Some(state::quarantine(&path, &err.to_string()))),
    };
    match serde_json::from_str::<Disk>(&text) {
        Ok(disk) => (disk.agents, None),
        Err(err) => (Vec::new(), Some(state::quarantine(&path, &err.to_string()))),
    }
}

pub fn save(dir: &Path, agents: &[Agent]) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    let disk = Disk {
        agents: agents.to_vec(),
    };
    let mut json = serde_json::to_vec_pretty(&disk)?;
    json.push(b'\n');
    let tmp = dir.join(format!("{FILE}.tmp"));
    fs::write(&tmp, json)?;
    fs::rename(tmp, dir.join(FILE))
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
        return Err("The mark is bot, cpu, star, terminal, globe or up to two characters");
    }
    Ok(Agent {
        name,
        command,
        resume,
        mark,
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
// 2026-10-19). A resume runs the CLI's own continue-latest flag, and only
// where its docs say that latest is this folder's (directory, workspace or
// project): gemini, pi, crush and most of the newer ones say so; aider
// keeps its history in a file named by a relative path; opencode and qwen
// just say "last" or "most recent". The rest get no resume, because their
// docs read as the latest session anywhere (cursor, copilot), say nothing
// about where (droid, goose, openhands, qoder, vibe, auggie), or need an
// id kennel can't learn (amp, cline): waking such a tab into another
// folder's conversation would be worse than starting a new one. Long flags
// throughout, since several CLIs give -c another meaning. The new tab
// dialog offers every one whose command is on PATH; the order is roughly
// how widely they're used.
pub fn presets() -> Vec<Agent> {
    vec![
        // https://opencode.ai/docs/cli/ : `opencode` starts the TUI,
        // `--continue` / `-c` "Continue the last session".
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
        // https://cursor.com/docs/cli/overview : the binary is `agent`.
        // `agent resume` "resumes the latest conversation", folder unsaid.
        Agent::new("cursor", "agent", None, Some("cpu")),
        // https://docs.github.com/en/copilot/reference/copilot-cli-reference/cli-command-reference :
        // `copilot` starts it. `--continue` resumes "the most recent session
        // in the current working directory, falling back to the globally
        // most recent session": that fallback could be any folder's.
        Agent::new("copilot", "copilot", None, None),
        // https://docs.x.ai/build/features/sessions : `grok` starts Grok
        // Build; `--continue` takes "the most recent session in the current
        // directory".
        Agent::new("grok", "grok", Some("grok --continue"), None),
        // https://antigravity.google/docs/cli/conversations.md : Google's
        // Antigravity CLI, `agy`; `--continue` resumes "the single most
        // recent conversation associated with your active workspace".
        Agent::new("agy", "agy", Some("agy --continue"), Some("star")),
        // https://ampcode.com/docs/cli : `amp` starts it; continuing a thread
        // needs its id (`amp threads continue T-…`), which kennel can't learn.
        Agent::new("amp", "amp", None, None),
        // https://docs.factory.com/cli/configuration/cli-reference : `droid`;
        // `--resume` with no id takes the last modified session, folder unsaid.
        Agent::new("droid", "droid", None, None),
        // https://www.kimi.com/code/docs/en/kimi-code-cli/reference/kimi-command :
        // `kimi`; `--continue` "Continue the most recent session in the
        // current working directory".
        Agent::new("kimi", "kimi", Some("kimi --continue"), None),
        // https://kilo.ai/docs/cli : `kilo`; `--continue` "Resume your last
        // conversation from the current workspace".
        Agent::new("kilo", "kilo", Some("kilo --continue"), None),
        // https://github.com/charmbracelet/crush (internal/cmd/root.go, the
        // CLI's own help): `--continue` "Continue the most recent session";
        // its README keys sessions to the project's folder. (-c is --cwd.)
        Agent::new("crush", "crush", Some("crush --continue"), None),
        // https://github.com/QwenLM/qwen-code/blob/main/docs/users/common-workflow.md :
        // `qwen --continue` continues the most recent conversation.
        Agent::new("qwen", "qwen", Some("qwen --continue"), None),
        // https://github.com/earendil-works/pi/blob/main/packages/coding-agent/docs/usage.md :
        // `pi --continue` from the same folder resumes its most recent session.
        Agent::new("pi", "pi", Some("pi --continue"), Some("π")),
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
        Agent::new("goose", "goose session", None, None),
        // https://docs.cline.bot/cline-cli/cli-reference : `cline`; there is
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
        // https://github.com/mistralai/mistral-vibe : `vibe`; `--continue`
        // "Continue from the most recent saved session", folder unsaid.
        Agent::new("vibe", "vibe", None, None),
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
        assert!(marked("abc").is_err());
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
            taken.push(checked);
        }
        assert!(presets().len() >= 30);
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
        assert!(msg.unwrap().contains("agents.json.bad"));
        assert!(tmp.path().join("agents.json.bad").exists());
    }

    #[test]
    fn programs_list_builtins_first() {
        let all = Program::all(&[agent("oc", "opencode")]);
        let labels: Vec<&str> = all.iter().map(Program::label).collect();
        assert_eq!(labels, ["claude", "codex", "shell", "oc"]);
    }
}
