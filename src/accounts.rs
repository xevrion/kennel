//! Accounts by name: the claude and codex folders someone added in kennel,
//! the one new tabs run on when nothing else sets an account, and finding
//! account folders in the home folder. An account is only the folder an
//! agent keeps its settings and sessions in (CLAUDE_CONFIG_DIR,
//! CODEX_HOME); kennel never reads a login, and never writes inside one.
//! Finding them reads folder names alone: the home folder's entries, and
//! whether a candidate holds `projects/` (claude) or `sessions/` (codex).

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::paths::expand_home;
use crate::platform::SEPARATORS;
use crate::provider::Provider;

// An account someone added in kennel, by its name: a claude folder, a codex
// folder or both, as written (`~` for home).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Added {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub claude: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub codex: Option<String>,
}

impl Added {
    // As written for `provider`.
    pub fn written(&self, provider: Provider) -> Option<&str> {
        match provider {
            Provider::Claude => self.claude.as_deref(),
            Provider::Codex => self.codex.as_deref(),
            Provider::Shell => None,
        }
    }

    pub fn dir(&self, provider: Provider, home: &Path) -> Option<PathBuf> {
        self.written(provider).map(|w| expand_home(w, home))
    }

    pub fn set(&mut self, provider: Provider, folder: Option<String>) {
        match provider {
            Provider::Claude => self.claude = folder,
            Provider::Codex => self.codex = folder,
            Provider::Shell => {}
        }
    }
}

// The account tabs run on that no workspace, folder or tab sets one for,
// per agent, as written. None is kennel's own environment, as before
// accounts had names.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewTabs {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub claude: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub codex: Option<String>,
}

impl NewTabs {
    pub fn written(&self, provider: Provider) -> Option<&str> {
        match provider {
            Provider::Claude => self.claude.as_deref(),
            Provider::Codex => self.codex.as_deref(),
            Provider::Shell => None,
        }
    }

    pub fn set(&mut self, provider: Provider, folder: Option<String>) {
        match provider {
            Provider::Claude => self.claude = folder,
            Provider::Codex => self.codex = folder,
            Provider::Shell => {}
        }
    }

    pub fn is_empty(&self) -> bool {
        self.claude.is_none() && self.codex.is_none()
    }
}

// What kennel knows about accounts beyond workspaces and folders, from
// desktop.json: the added ones and the one new tabs run on.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Book {
    pub added: Vec<Added>,
    pub new_tabs: NewTabs,
}

impl Book {
    // The variables `new_tabs` gives every tab, under the workspace's and
    // folders' own (folders::env_at).
    pub fn vars(&self) -> Vec<(String, String)> {
        [Provider::Claude, Provider::Codex]
            .into_iter()
            .filter_map(|p| {
                let key = crate::folders::account_key(p)?;
                Some((key.to_string(), self.new_tabs.written(p)?.to_string()))
            })
            .collect()
    }

    // The added account whose `provider` folder is `dir`, the first when a
    // hand edit gave two the same.
    pub fn named(&self, provider: Provider, dir: &Path, home: &Path) -> Option<&Added> {
        self.added
            .iter()
            .find(|a| a.dir(provider, home).is_some_and(|d| d == dir))
    }

    // Whether `dir` is the account new tabs of `provider` run on, set here.
    pub fn is_new_tabs(&self, provider: Provider, dir: &Path, home: &Path) -> bool {
        (self.new_tabs.written(provider)).is_some_and(|w| expand_home(w, home) == dir)
    }
}

// A folder kennel can hand an agent: `~/...` or a whole path. A relative
// one would be read from each tab's own folder.
pub fn usable(text: &str) -> bool {
    let text = text.trim();
    if text.is_empty() {
        return false;
    }
    match text.strip_prefix('~') {
        Some(rest) => {
            rest.starts_with(SEPARATORS) && !rest.trim_start_matches(SEPARATORS).is_empty()
        }
        None => Path::new(text).is_absolute(),
    }
}

// The added accounts as desktop.json has them, each entry read alone: one
// with no name, neither folder, a folder that isn't usable or one an
// earlier entry has is left out, so a hand edit costs only itself (and
// prefs keeps the list as written, for an untouched save).
pub fn lenient_added<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<Added>, D::Error> {
    let value = Option::<Value>::deserialize(deserializer)?;
    let Some(Value::Array(items)) = value else {
        return Ok(Vec::new());
    };
    let mut out: Vec<Added> = Vec::new();
    for item in items {
        let Ok(mut added) = serde_json::from_value::<Added>(item) else {
            continue;
        };
        added.name = added.name.trim().to_string();
        for provider in [Provider::Claude, Provider::Codex] {
            let kept = (added.written(provider))
                .map(str::trim)
                .filter(|w| usable(w))
                .map(str::to_string);
            added.set(provider, kept);
        }
        let home = Path::new("~");
        let taken = |provider: Provider| {
            added.written(provider).is_some_and(|w| {
                out.iter().any(|a| {
                    a.written(provider)
                        .is_some_and(|o| expand_home(o, home) == expand_home(w, home))
                })
            })
        };
        let none = added.claude.is_none() && added.codex.is_none();
        if added.name.is_empty() || none || taken(Provider::Claude) || taken(Provider::Codex) {
            continue;
        }
        out.push(added);
    }
    Ok(out)
}

// The account new tabs run on, a folder that isn't usable read as none.
pub fn lenient_new_tabs<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<NewTabs, D::Error> {
    let value = Option::<Value>::deserialize(deserializer)?;
    let field = |name: &str| {
        (value.as_ref())
            .and_then(|v| v.get(name))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|w| usable(w))
            .map(str::to_string)
    };
    Ok(NewTabs {
        claude: field("claude"),
        codex: field("codex"),
    })
}

// A name as the end of a folder's name: lowercase, spaces as `-`, and only
// letters, digits, `-` and `_` kept. Empty when nothing is left.
pub fn slug(name: &str) -> String {
    let joined: String = name
        .trim()
        .to_lowercase()
        .chars()
        .map(|c| if c.is_whitespace() { '-' } else { c })
        .filter(|c| c.is_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    joined.trim_matches(['-', '_']).to_string()
}

// The folder an account added by `name` uses for `provider`, as written:
// `~/.claude-work`, `~/.codex-work`. None when the name leaves nothing.
pub fn folder_for(provider: Provider, name: &str) -> Option<String> {
    let slug = slug(name);
    if slug.is_empty() {
        return None;
    }
    let prefix = prefix(provider)?;
    Some(format!("~{}{prefix}-{slug}", SEPARATORS[0]))
}

// What an agent's account folders start with in the home folder.
fn prefix(provider: Provider) -> Option<&'static str> {
    match provider {
        Provider::Claude => Some(".claude"),
        Provider::Codex => Some(".codex"),
        Provider::Shell => None,
    }
}

// The folder an agent keeps its sessions in, inside its account folder.
fn sessions_folder(provider: Provider) -> Option<&'static str> {
    match provider {
        Provider::Claude => Some("projects"),
        Provider::Codex => Some("sessions"),
        Provider::Shell => None,
    }
}

// Whether the account folder has ever held a session: its shape, never its
// login. No file in it is opened.
pub fn has_sessions(dir: &Path, provider: Provider) -> bool {
    sessions_folder(provider).is_some_and(|s| dir.join(s).is_dir())
}

// What an account folder goes by when nothing names it: its name without
// the dot and the agent's prefix, so `~/.claude-work` is "work". kennel's
// own `~/.claude` is "claude".
pub fn folder_name(dir: &Path, provider: Provider) -> String {
    let name = dir
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let bare = name.trim_start_matches('.');
    let suffix = prefix(provider)
        .map(|p| p.trim_start_matches('.'))
        .and_then(|p| bare.strip_prefix(p))
        .and_then(|rest| rest.strip_prefix(['-', '_']))
        .filter(|rest| !rest.is_empty());
    match suffix {
        Some(rest) => rest.to_string(),
        None if !bare.is_empty() => bare.to_string(),
        None => dir.display().to_string(),
    }
}

// Account folders found in the home folder: a claude and a codex folder
// with the same suffix are one account.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub name: String,
    pub claude: Option<PathBuf>,
    pub codex: Option<PathBuf>,
}

impl Found {
    pub fn dir(&self, provider: Provider) -> Option<&Path> {
        match provider {
            Provider::Claude => self.claude.as_deref(),
            Provider::Codex => self.codex.as_deref(),
            Provider::Shell => None,
        }
    }
}

// Every `.claude-*`, `.claude_*`, `.codex-*` and `.codex_*` folder in
// `home` that holds `projects/` (claude) or `sessions/` (codex), sorted by
// name. Reads the home folder's entries and asks whether that one folder is
// there in each: no file is opened. A file, or a link to nothing, isn't
// one. Slow disks make it worth calling off the UI thread.
pub fn discover(home: &Path) -> Vec<Found> {
    let Ok(entries) = fs::read_dir(home) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .collect();
    names.sort();
    let mut out: Vec<Found> = Vec::new();
    for name in names {
        for provider in [Provider::Claude, Provider::Codex] {
            let Some(prefix) = prefix(provider) else {
                continue;
            };
            let Some(suffix) = name
                .strip_prefix(prefix)
                .and_then(|rest| rest.strip_prefix(['-', '_']))
                .filter(|rest| !rest.is_empty())
            else {
                continue;
            };
            let dir = home.join(&name);
            if !has_sessions(&dir, provider) {
                continue;
            }
            let key = suffix.to_string();
            match out.iter_mut().find(|f| f.name == key) {
                Some(found) if found.dir(provider).is_none() => match provider {
                    Provider::Claude => found.claude = Some(dir),
                    _ => found.codex = Some(dir),
                },
                Some(_) => {}
                None => out.push(Found {
                    name: key,
                    claude: (provider == Provider::Claude).then(|| dir.clone()),
                    codex: (provider == Provider::Codex).then_some(dir),
                }),
            }
        }
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_becomes_a_folder_name() {
        assert_eq!(slug("Work"), "work");
        assert_eq!(slug("  Acme Corp  "), "acme-corp");
        assert_eq!(slug("client/../x"), "clientx");
        assert_eq!(slug("my_team!"), "my_team");
        assert_eq!(slug("!!!"), "");
        assert_eq!(slug(" - "), "");
        let sep = SEPARATORS[0];
        assert_eq!(
            folder_for(Provider::Claude, "Work"),
            Some(format!("~{sep}.claude-work"))
        );
        assert_eq!(
            folder_for(Provider::Codex, "Acme Corp"),
            Some(format!("~{sep}.codex-acme-corp"))
        );
        assert_eq!(folder_for(Provider::Claude, "?"), None);
        assert_eq!(folder_for(Provider::Shell, "work"), None);
    }

    #[test]
    fn a_folder_nothing_names_goes_by_its_suffix() {
        let name = |p: &str, provider| folder_name(Path::new(p), provider);
        assert_eq!(name("/home/me/.claude-work", Provider::Claude), "work");
        assert_eq!(name("/home/me/.claude_acme", Provider::Claude), "acme");
        assert_eq!(name("/home/me/.codex-work", Provider::Codex), "work");
        assert_eq!(name("/home/me/.claude", Provider::Claude), "claude");
        assert_eq!(name("/home/me/.codex", Provider::Codex), "codex");
        // Another agent's prefix, or none, keeps the whole name.
        assert_eq!(name("/home/me/.codex-work", Provider::Claude), "codex-work");
        assert_eq!(name("/srv/accounts/team", Provider::Claude), "team");
    }

    #[test]
    fn bad_entries_are_left_out_and_the_first_of_a_folder_wins() {
        #[derive(Deserialize)]
        struct File {
            #[serde(default, deserialize_with = "lenient_added")]
            accounts: Vec<Added>,
            #[serde(default, deserialize_with = "lenient_new_tabs")]
            default_account: NewTabs,
        }
        let acme = format!("{}abs/.claude-acme", crate::platform::ROOT);
        let file: File = serde_json::from_value(serde_json::json!({
            "accounts": [
                { "name": "work", "claude": "~/.claude-work", "codex": "~/.codex-work" },
                { "name": "", "claude": "~/.claude-x" },
                { "name": "nothing" },
                { "name": "relative", "claude": "claude-rel" },
                { "name": "again", "claude": "~/.claude-work" },
                { "name": " acme ", "claude": acme, "codex": "here" },
                "not an object",
                { "name": 4 },
            ],
            "default_account": { "claude": "~/.claude-work", "codex": "rel" },
        }))
        .unwrap();
        let names: Vec<&str> = file.accounts.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(names, ["work", "acme"]);
        assert_eq!(file.accounts[1].codex, None);
        assert_eq!(
            file.default_account,
            NewTabs {
                claude: Some("~/.claude-work".into()),
                codex: None
            }
        );
        let none: File = serde_json::from_value(serde_json::json!({
            "accounts": "x", "default_account": 3
        }))
        .unwrap();
        assert!(none.accounts.is_empty() && none.default_account.is_empty());
    }

    #[test]
    fn the_book_gives_new_tabs_their_account_and_finds_names() {
        let home = Path::new("/home/me");
        let book = Book {
            added: vec![Added {
                name: "work".into(),
                claude: Some("~/.claude-work".into()),
                codex: None,
            }],
            new_tabs: NewTabs {
                claude: Some("~/.claude-work".into()),
                codex: None,
            },
        };
        assert_eq!(
            book.vars(),
            [(
                "CLAUDE_CONFIG_DIR".to_string(),
                "~/.claude-work".to_string()
            )]
        );
        let work = Path::new("/home/me/.claude-work");
        assert_eq!(
            book.named(Provider::Claude, work, home)
                .map(|a| a.name.as_str()),
            Some("work")
        );
        assert!(book.named(Provider::Codex, work, home).is_none());
        assert!(book.is_new_tabs(Provider::Claude, work, home));
        assert!(!book.is_new_tabs(Provider::Codex, work, home));
        assert!(Book::default().vars().is_empty());
    }

    // A made-up home folder: accounts with and without sessions, a file
    // with an account's name, a link to an account and one to nothing, and
    // a claude and codex pair.
    #[test]
    fn finding_accounts_reads_folder_names_only() {
        let home = tempfile::tempdir().unwrap();
        let h = home.path();
        let mk = |p: &str| fs::create_dir_all(h.join(p)).unwrap();
        mk(".claude/projects");
        mk(".claude-work/projects");
        mk(".codex-work/sessions");
        mk(".claude_acme/projects");
        mk(".claude-empty");
        mk(".codex-wrong/projects");
        mk(".claudex/projects");
        mk(".claude-/projects");
        fs::write(h.join(".claude-file"), "not a folder").unwrap();
        // A file where the sessions folder would be isn't one either.
        mk(".claude-fake");
        fs::write(h.join(".claude-fake/projects"), "").unwrap();
        mk("elsewhere/.claude-real/projects");
        // Windows makes links only in developer mode or for an
        // administrator, so a link that can't be made is left out.
        let linked = crate::platform::symlink_dir(
            &h.join("elsewhere/.claude-real"),
            &h.join(".claude-linked"),
        )
        .is_ok();
        let _ = crate::platform::symlink_dir(&h.join("gone"), &h.join(".claude-dangling"));
        let found = discover(h);
        let names: Vec<&str> = found.iter().map(|f| f.name.as_str()).collect();
        match linked {
            true => assert_eq!(names, ["acme", "linked", "work"]),
            false => assert_eq!(names, ["acme", "work"]),
        }
        let work = found.iter().find(|f| f.name == "work").unwrap();
        assert_eq!(
            work.claude.as_deref(),
            Some(h.join(".claude-work").as_path())
        );
        assert_eq!(work.codex.as_deref(), Some(h.join(".codex-work").as_path()));
        let acme = found.iter().find(|f| f.name == "acme").unwrap();
        assert_eq!(acme.codex, None);
        assert!(discover(&h.join("missing")).is_empty());
    }

    #[test]
    fn usable_folders_are_whole_or_from_home() {
        assert!(usable("~/.claude-work"));
        assert!(usable(&format!("{}abs/x", crate::platform::ROOT)));
        assert!(!usable(""));
        assert!(!usable("  "));
        assert!(!usable("rel/x"));
        assert!(!usable("~"));
        assert!(!usable("~other/x"));
    }
}
