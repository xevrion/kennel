//! "Continue in...": the task a new codex tab, or a claude tab on another
//! account, starts on, so a session goes on elsewhere without retyping it.
//! It is written from what facts.rs read of the transcript and typed into
//! the real CLI like any first prompt (launch::add_task); nothing is copied
//! or converted, and the transcript stays where it is, named in the text for
//! the agent to read. Pure: the caller reads the transcript and the branch
//! off the UI thread and hands them in.

use std::path::{Path, PathBuf};

use crate::facts::{Count, Facts};
use crate::launch::Roots;
use crate::provider::Provider;
use crate::text::{mask_command, mask_secrets};

// About as much as a prompt box shows at once. The transcript's path and
// the opening line are always there; what you asked, the agent's answer,
// the files and the commands give way, in that order of length, until the
// text fits (see LEVELS).
pub const CAP: usize = 1500;
const COMMAND_CHARS: usize = 100;
const FILE_CHARS: usize = 120;
const OPENING: &str = "Go on with a task another session started in this folder. What it did:";

// How much of each part a brief tries, from the most to the least: the
// first and last thing you asked, the agent's last answer, and how many
// files and commands. The first that fits is the brief.
const LEVELS: [(usize, usize, usize, usize); 7] = [
    (300, 600, 5, 5),
    (200, 400, 5, 4),
    (150, 300, 4, 3),
    (100, 200, 3, 2),
    (60, 120, 2, 1),
    (40, 60, 1, 0),
    (0, 0, 0, 0),
];

// The brief for the session whose facts were read from `transcript`, which
// ran in `folder` on `branch`. What you or the agent said goes through
// mask_secrets, commands and file names through mask_command, which leaves
// a long mixed-case path alone, and files inside the folder are named from
// it. Only the brief is masked: the transcript it names is not.
pub fn brief(facts: &Facts, transcript: &Path, folder: &Path, branch: Option<&str>) -> String {
    let mut text = String::new();
    for level in LEVELS {
        text = compose(facts, transcript, folder, branch, level);
        if text.chars().count() <= CAP {
            break;
        }
    }
    text
}

fn compose(
    facts: &Facts,
    transcript: &Path,
    folder: &Path,
    branch: Option<&str>,
    (ask, answer, files, commands): (usize, usize, usize, usize),
) -> String {
    let mut lines = vec![OPENING.to_string(), String::new()];
    let first = facts.first.as_deref().map(mask_secrets);
    let last_ask = facts
        .last
        .iter()
        .rev()
        .find(|s| s.user)
        .map(|s| mask_secrets(&s.text));
    let last_answer = facts
        .last
        .iter()
        .rev()
        .find(|s| !s.user)
        .map(|s| mask_secrets(&s.text));
    if ask > 0 {
        if let Some(first) = first.as_deref().filter(|t| !t.is_empty()) {
            lines.push(format!("Asked first: {}", clip(first, ask)));
        }
        // One prompt is both the first and the last.
        if let Some(last) = last_ask
            .as_deref()
            .filter(|t| !t.is_empty() && Some(*t) != first.as_deref())
        {
            lines.push(format!("Asked last: {}", clip(last, ask)));
        }
    }
    if answer > 0
        && let Some(said) = last_answer.as_deref().filter(|t| !t.is_empty())
    {
        lines.push(format!("Its last answer: {}", clip(said, answer)));
    }
    if files > 0 && !facts.files.is_empty() {
        let shown: Vec<String> = facts
            .files
            .iter()
            .take(files)
            .map(|c| edited(c, folder))
            .collect();
        let more = facts.files_total.saturating_sub(shown.len());
        let tail = match more {
            0 => String::new(),
            n => format!(", and {n} more"),
        };
        lines.push(format!("Files it edited most: {}{tail}", shown.join(", ")));
    }
    if commands > 0 && !facts.commands.is_empty() {
        let shown: Vec<String> = facts
            .commands
            .iter()
            .take(commands)
            .map(|c| clip(&one_line(&mask_command(&c.what)), COMMAND_CHARS))
            .collect();
        lines.push(format!(
            "Its last commands, latest first: {}",
            shown.join(" ; ")
        ));
    }
    if let Some(branch) = branch.filter(|b| !b.is_empty()) {
        lines.push(format!("Branch: {}", clip(branch, FILE_CHARS)));
    }
    lines.push(String::new());
    lines.push(format!(
        "The whole session is at {}: read it for detail.",
        transcript.display()
    ));
    lines.join("\n")
}

// "src/app.rs (3 edits)", from the folder when the file is in it.
fn edited(count: &Count, folder: &Path) -> String {
    let path = Path::new(&count.what);
    let shown = match path.strip_prefix(folder) {
        Ok(rel) if !rel.as_os_str().is_empty() => rel.to_string_lossy().into_owned(),
        _ => count.what.clone(),
    };
    let shown = clip(&one_line(&mask_command(&shown)), FILE_CHARS);
    match count.times {
        1 => format!("{shown} (1 edit)"),
        n => format!("{shown} ({n} edits)"),
    }
}

// mask_command keeps a command's lines, which the brief's one line per
// part can't.
fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

// At most `max` characters, the last of them an ellipsis when cut.
fn clip(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let mut out: String = text.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}

// Where a session can go on: an agent, in the kennel folder whose variables
// give it its account (None leaves the tab where new tabs go), or loose in
// the workspace, by id, whose variables do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub provider: Provider,
    pub folder: Option<String>,
    pub workspace: Option<String>,
    pub label: String,
    // An account added by name, which no place gives: the new tab opens in
    // the session's own folder and picks this account for itself
    // (TabSpec::chosen_account), so it finds the edits the session left.
    pub pick: Option<PathBuf>,
}

// A kennel workspace or folder that sets an account for its tabs: the
// config folder it gives claude (CLAUDE_CONFIG_DIR) and codex (CODEX_HOME),
// None for one it leaves alone. A workspace's has no folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Account {
    pub folder: Option<String>,
    pub workspace: Option<String>,
    pub name: String,
    pub claude: Option<PathBuf>,
    pub codex: Option<PathBuf>,
    // Added by name, with no place of its own: a tab goes on there by
    // picking it (Target::pick).
    pub added: bool,
}

// Where a `from` session, on the account `roots`, in the kennel folder
// `folder`, can go on: the other agent first, in the same folder, then
// each account another folder sets for either agent, once per config
// folder, in the order given (places before added accounts, so an account
// a place gives opens there). The caller leaves out what isn't on PATH.
pub fn targets(
    from: Provider,
    roots: &Roots,
    folder: Option<&str>,
    accounts: &[Account],
) -> Vec<Target> {
    let other = match from {
        Provider::Claude => Provider::Codex,
        Provider::Codex => Provider::Claude,
        Provider::Shell => return Vec::new(),
    };
    let mut out = vec![Target {
        provider: other,
        folder: folder.map(str::to_string),
        workspace: None,
        label: other.label().to_string(),
        pick: None,
    }];
    let mut seen: Vec<(Provider, PathBuf)> = [from, other]
        .iter()
        .filter_map(|&p| Some((p, roots.dir(p)?.to_path_buf())))
        .collect();
    for provider in [from, other] {
        for account in accounts
            .iter()
            .filter(|a| a.folder.is_none() || a.folder.as_deref() != folder)
        {
            let dir = match provider {
                Provider::Claude => account.claude.as_ref(),
                Provider::Codex => account.codex.as_ref(),
                Provider::Shell => None,
            };
            let Some(dir) = dir else {
                continue;
            };
            if seen.iter().any(|(p, d)| *p == provider && d == dir) {
                continue;
            }
            seen.push((provider, dir.clone()));
            let (place, pick) = match account.added {
                true => (folder.map(str::to_string), Some(dir.clone())),
                false => (account.folder.clone(), None),
            };
            out.push(Target {
                provider,
                folder: place,
                workspace: account.workspace.clone(),
                label: format!("{} in {}", provider.label(), account.name),
                pick,
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::facts::Said;

    fn said(user: bool, text: &str) -> Said {
        Said {
            user,
            text: text.into(),
        }
    }

    fn count(what: &str, times: usize) -> Count {
        Count {
            what: what.into(),
            times,
        }
    }

    fn facts() -> Facts {
        Facts {
            first: Some("fix the login bug".into()),
            turns: 2,
            last: vec![
                said(true, "fix the login bug"),
                said(false, "Found it in auth.rs."),
                said(true, "now add a test"),
                said(false, "Added tests/login.rs, and it passes."),
            ],
            files: vec![
                count("/w/app/src/auth.rs", 3),
                count("/elsewhere/notes.md", 1),
            ],
            files_total: 2,
            commands: vec![count("cargo test login", 2), count("git status", 1)],
            commands_total: 2,
            ..Facts::default()
        }
    }

    #[test]
    fn a_brief_says_what_was_asked_answered_edited_and_run_and_where_the_rest_is() {
        let text = brief(
            &facts(),
            Path::new("/home/me/.claude/projects/-w-app/s1.jsonl"),
            Path::new("/w/app"),
            Some("fix-login"),
        );
        assert_eq!(
            text,
            "Go on with a task another session started in this folder. What it did:\n\
             \n\
             Asked first: fix the login bug\n\
             Asked last: now add a test\n\
             Its last answer: Added tests/login.rs, and it passes.\n\
             Files it edited most: src/auth.rs (3 edits), /elsewhere/notes.md (1 edit)\n\
             Its last commands, latest first: cargo test login ; git status\n\
             Branch: fix-login\n\
             \n\
             The whole session is at /home/me/.claude/projects/-w-app/s1.jsonl: read it for detail."
        );
    }

    #[test]
    fn one_prompt_is_said_once_and_missing_parts_are_left_out() {
        let f = Facts {
            first: Some("hello".into()),
            last: vec![said(true, "hello")],
            ..Facts::default()
        };
        let text = brief(&f, Path::new("/t.jsonl"), Path::new("/w"), None);
        assert!(text.contains("Asked first: hello"));
        assert!(!text.contains("Asked last"));
        assert!(!text.contains("answer"));
        assert!(!text.contains("Files"));
        assert!(!text.contains("Branch"));
        assert!(text.ends_with("/t.jsonl: read it for detail."));
    }

    #[test]
    fn secrets_are_masked_in_every_part() {
        let key = "sk-ant-api03-abcdefghijklmnopqrstuvwxyz0123456789";
        let mut f = facts();
        f.first = Some(format!("use {key} for it"));
        f.last
            .push(said(false, &format!("Set ANTHROPIC_API_KEY={key}")));
        f.commands
            .insert(0, count(&format!("curl -H 'x-api-key: {key}' api"), 1));
        let text = brief(&f, Path::new("/t.jsonl"), Path::new("/w/app"), None);
        assert!(!text.contains(key), "{text}");
    }

    #[test]
    fn commands_and_files_keep_long_mixed_case_paths_but_not_keys() {
        let path = "src/ThemeGalleryPreviewPanel2Component.tsx";
        let mut f = facts();
        f.files = vec![count(&format!("/w/app/{path}"), 2)];
        f.commands = vec![
            count(&format!("rm -rf {path}\n&& git status"), 1),
            count(
                "API_TOKEN=sk-ant-api03-abcdefghijklmnopqrstuvwxyz0123456789 npm test",
                1,
            ),
        ];
        let text = brief(&f, Path::new("/t.jsonl"), Path::new("/w/app"), None);
        assert!(
            text.contains(&format!("Files it edited most: {path} (2 edits)")),
            "{text}"
        );
        assert!(
            text.contains(&format!("rm -rf {path} && git status ; ")),
            "{text}"
        );
        assert!(!text.contains("sk-ant-api03"), "{text}");
        assert!(text.contains("npm test"), "{text}");
    }

    #[test]
    fn a_long_session_is_cut_to_the_cap_and_keeps_its_path() {
        let long = "word ".repeat(2000);
        let mut f = facts();
        f.first = Some(long.clone());
        f.last = vec![said(true, &long), said(false, &long)];
        f.files = (0..40)
            .map(|i| count(&format!("/w/app/src/f{i}.rs"), 40 - i))
            .collect();
        f.files_total = 40;
        f.commands = (0..40)
            .map(|i| count(&format!("make step-{i} {long}"), 1))
            .collect();
        let path = Path::new("/home/me/.codex/sessions/2026/10/01/rollout-x.jsonl");
        let text = brief(&f, path, Path::new("/w/app"), Some("main"));
        assert!(text.chars().count() <= CAP, "{}", text.chars().count());
        assert!(text.contains("Asked first: word word"));
        assert!(text.contains("src/f0.rs (40 edits)"));
        assert!(text.contains(", and "));
        assert!(text.ends_with("rollout-x.jsonl: read it for detail."));
    }

    #[test]
    fn quotes_and_a_leading_dash_are_kept_as_typed() {
        let mut f = facts();
        f.first = Some("-v say \"hi\" and 'bye'".into());
        let text = brief(&f, Path::new("/t.jsonl"), Path::new("/w/app"), None);
        assert!(text.contains("Asked first: -v say \"hi\" and 'bye'"));
        assert!(text.starts_with("Go on"));
    }

    fn account(id: &str, claude: Option<&str>, codex: Option<&str>) -> Account {
        Account {
            folder: Some(id.into()),
            workspace: None,
            name: format!("{id} name"),
            claude: claude.map(PathBuf::from),
            codex: codex.map(PathBuf::from),
            added: false,
        }
    }

    #[test]
    fn the_other_agent_comes_first_then_each_other_account_once() {
        let roots = Roots::home(Path::new("/h"));
        let accounts = [
            account("work", Some("/h/.claude-work"), None),
            account("same", Some("/h/.claude-work"), None),
            account("plain", Some("/h/.claude"), None),
            account("codex2", None, Some("/h/.codex-2")),
        ];
        let got: Vec<(Provider, Option<String>)> =
            targets(Provider::Claude, &roots, Some("home"), &accounts)
                .into_iter()
                .map(|t| (t.provider, t.folder))
                .collect();
        assert_eq!(
            got,
            [
                (Provider::Codex, Some("home".into())),
                (Provider::Claude, Some("work".into())),
                (Provider::Codex, Some("codex2".into())),
            ]
        );
        let labels: Vec<String> = targets(Provider::Codex, &roots, None, &accounts)
            .into_iter()
            .map(|t| t.label)
            .collect();
        assert_eq!(
            labels,
            ["claude", "codex in codex2 name", "claude in work name"]
        );
        assert!(targets(Provider::Shell, &roots, None, &accounts).is_empty());
    }

    #[test]
    fn a_workspaces_account_comes_once_before_a_folders_on_it() {
        let roots = Roots::home(Path::new("/h"));
        let work = Account {
            folder: None,
            workspace: Some("w".into()),
            name: "Work".into(),
            claude: Some("/h/.claude-work".into()),
            codex: None,
            added: false,
        };
        let accounts = [work, account("job", Some("/h/.claude-work"), None)];
        let got = targets(Provider::Claude, &roots, None, &accounts);
        assert_eq!(got.len(), 2);
        assert_eq!(got[1].workspace.as_deref(), Some("w"));
        assert_eq!(got[1].folder, None);
        assert_eq!(got[1].label, "claude in Work");
    }

    #[test]
    fn a_folder_is_never_a_target_for_its_own_session() {
        let roots = Roots {
            claude: "/h/.claude-work".into(),
            codex: "/h/.codex".into(),
        };
        let accounts = [account("work", Some("/h/.claude-work"), None)];
        let got = targets(Provider::Claude, &roots, Some("work"), &accounts);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].provider, Provider::Codex);
    }

    // An account added by name opens beside the session, in its folder,
    // with the account picked for the tab; one a place gives comes first
    // and opens there.
    #[test]
    fn an_added_account_goes_on_in_the_sessions_own_folder() {
        let roots = Roots::home(Path::new("/h"));
        let added = |name: &str, claude: &str| Account {
            folder: None,
            workspace: None,
            name: name.into(),
            claude: Some(claude.into()),
            codex: None,
            added: true,
        };
        let accounts = [
            account("job", Some("/h/.claude-work"), None),
            added("work", "/h/.claude-work"),
            added("personal", "/h/.claude-personal"),
        ];
        let got = targets(Provider::Claude, &roots, Some("api"), &accounts);
        let seen: Vec<(Option<&str>, Option<&Path>, &str)> = got
            .iter()
            .map(|t| (t.folder.as_deref(), t.pick.as_deref(), t.label.as_str()))
            .collect();
        assert_eq!(
            seen,
            [
                (Some("api"), None, "codex"),
                (Some("job"), None, "claude in job name"),
                (
                    Some("api"),
                    Some(Path::new("/h/.claude-personal")),
                    "claude in personal"
                ),
            ]
        );
    }
}
