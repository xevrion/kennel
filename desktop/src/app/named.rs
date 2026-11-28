// Accounts by name (kennel::accounts): the ones added in Settings ›
// Accounts, the one new tabs run on, and a tab's own pick. What the
// settings rows, the account menu, the new tab dialog and the offers when
// an account runs low read and change.

use super::*;
use kennel::accounts::{self, Added, NewTabs};
use kennel::text::fit;

// One account as the settings list it: its name and its claude and codex
// folders (kennel's own has both), what kind it is, and whether new tabs
// run on it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccountRow {
    pub name: String,
    pub claude: Option<PathBuf>,
    pub codex: Option<PathBuf>,
    // Its place in the added list, for one added by name.
    pub added: Option<usize>,
    // kennel's own environment's.
    pub kennels: bool,
    pub new_tabs: bool,
}

impl AccountRow {
    pub fn dir(&self, provider: Provider) -> Option<&Path> {
        match provider {
            Provider::Claude => self.claude.as_deref(),
            Provider::Codex => self.codex.as_deref(),
            Provider::Shell => None,
        }
    }

    // The agent "Open a tab" starts on it: claude, codex when it has only
    // that.
    pub fn first_agent(&self) -> Provider {
        match (&self.claude, &self.codex) {
            (None, Some(_)) => Provider::Codex,
            _ => Provider::Claude,
        }
    }
}

// What uses an account: the workspaces and folders whose own variables
// send an agent there, and the tabs that run on it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Uses {
    pub spaces: Vec<String>,
    pub folders: Vec<String>,
    pub tabs: usize,
}

impl Uses {
    pub fn is_empty(&self) -> bool {
        self.spaces.is_empty() && self.folders.is_empty() && self.tabs == 0
    }

    // "Workspace Work · folder api · 3 tabs", or "Not used yet".
    pub fn words(&self) -> String {
        let mut parts: Vec<String> = Vec::new();
        let list = |names: &[String]| {
            let shown: Vec<String> = names.iter().take(2).map(|n| fit(n, 20)).collect();
            match names.len() {
                n if n > 2 => format!("{} and {} more", shown.join(", "), n - 2),
                _ => shown.join(", "),
            }
        };
        match self.spaces.len() {
            0 => {}
            1 => parts.push(format!("Workspace {}", list(&self.spaces))),
            _ => parts.push(format!("Workspaces {}", list(&self.spaces))),
        }
        match self.folders.len() {
            0 => {}
            1 => parts.push(format!("folder {}", list(&self.folders))),
            _ => parts.push(format!("folders {}", list(&self.folders))),
        }
        match self.tabs {
            0 => {}
            1 => parts.push("1 tab".into()),
            n => parts.push(format!("{n} tabs")),
        }
        if parts.is_empty() {
            return "Not used yet".into();
        }
        let mut text = parts.join(" · ");
        // Sentence case: the first word takes the capital.
        if let Some(first) = text.get(..1) {
            text = first.to_uppercase() + &text[1..];
        }
        text
    }
}

// Where an account can take a session on from a tab, as the account menu
// and the low account offer list it: the agent, its folder there and its
// name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Other {
    pub provider: Provider,
    pub dir: PathBuf,
    pub name: String,
}

impl Kennel {
    // What a tab runs with on top of kennel's environment: its place's
    // variables with the account it picked over them (folders::env_at).
    // Every check of where a tab runs reads this, so they never disagree.
    pub fn tab_env(&self, spec: &TabSpec) -> Vec<(String, String)> {
        self.vars(Place::of(spec))
    }

    // Where a tab of `spec`'s agent would run following its folder or
    // workspace, without its own pick.
    pub fn place_dir(&self, spec: &TabSpec) -> Option<PathBuf> {
        let roots = self.roots(Place::of(spec).followed()).at(&spec.cwd);
        roots.dir(spec.provider).map(Path::to_path_buf)
    }

    // The pick to write for a tab that should run on `dir`: none when its
    // place gives it that already, so it follows its place again.
    pub fn pick_for(&self, spec: &TabSpec, dir: Option<PathBuf>) -> Option<PathBuf> {
        let dir = dir?;
        if spec.agent.is_some() || folders::account_key(spec.provider).is_none() {
            return None;
        }
        let same = (self.place_dir(spec)).is_some_and(|p| kennel::platform::same_path(&p, &dir));
        (!same).then_some(dir)
    }

    // Puts tab `id` on `dir` alone (none follows its place). Returns
    // whether anything changed. The caller asks first when the tab has a
    // session there (Kennel::account_shifts).
    pub fn pick_account(&mut self, id: u64, dir: Option<PathBuf>) -> bool {
        let Some(tab) = self.by_id(id) else {
            return false;
        };
        let pick = self.pick_for(&tab.spec, dir);
        let Some(tab) = self.by_id_mut(id) else {
            return false;
        };
        if tab.spec.chosen_account == pick {
            return false;
        }
        tab.spec.chosen_account = pick;
        true
    }

    // For a tab stopped because its session is on another account than its
    // place gives it (Tab::moved): that account, when the tab can pick it
    // for itself and resume there.
    pub fn resume_account(&self, id: u64) -> Option<Other> {
        let tab = self.by_id(id)?;
        let dir = tab.moved.as_ref()?.account.clone();
        self.pick_for(&tab.spec, Some(dir.clone()))?;
        let provider = tab.spec.provider;
        let name = (self.labels().label(provider, &dir, None)).map(|l| l.name);
        let name = name.unwrap_or_else(|| kennel::paths::tilde(&dir, &self.home));
        Some(Other {
            provider,
            dir,
            name,
        })
    }

    // Puts such a tab on its session's account (resume_account), so it
    // wakes into its session. Returns whether it is on it now.
    pub fn resume_on_own(&mut self, id: u64) -> bool {
        let Some(other) = self.resume_account(id) else {
            return false;
        };
        self.pick_account(id, Some(other.dir));
        let Some(tab) = self.by_id_mut(id) else {
            return false;
        };
        tab.moved = None;
        true
    }

    // Every account of `provider` kennel knows, named as its rows say,
    // with the one new tabs run on first among the others' order.
    pub fn accounts_of(&self, provider: Provider) -> Vec<Other> {
        let labels = self.labels();
        let mut out: Vec<Other> = Vec::new();
        for roots in self.accounts() {
            let Some(dir) = roots.dir(provider) else {
                continue;
            };
            if dir.is_relative() || out.iter().any(|o| o.dir == dir) {
                continue;
            }
            let Some(label) = labels.label(provider, dir, None) else {
                continue;
            };
            out.push(Other {
                provider,
                dir: dir.to_path_buf(),
                name: label.name,
            });
        }
        out
    }

    // The account a tab runs on now, as a folder: the one it started on
    // while it runs, else where its place and pick send it.
    pub fn tab_dir(&self, tab: &Tab) -> Option<PathBuf> {
        self.tab_roots(tab)
            .dir(tab.spec.provider)
            .map(Path::to_path_buf)
    }

    // The accounts a claude or codex tab could go on with, all but its own.
    pub fn others_for(&self, tab: &Tab) -> Vec<Other> {
        if tab.spec.agent.is_some() {
            return Vec::new();
        }
        let here = self.tab_dir(tab);
        (self.accounts_of(tab.spec.provider).into_iter())
            .filter(|o| {
                here.as_deref()
                    .is_none_or(|h| !kennel::platform::same_path(h, &o.dir))
            })
            .collect()
    }

    // Every account the settings list, each once: kennel's own, then the
    // rest in the order kennel finds them (the one new tabs run on, the
    // workspaces', the folders', the tabs' own, the added ones).
    pub fn account_rows(&self) -> Vec<AccountRow> {
        let own = Roots::new(&self.home, &[]);
        let base = Roots::new(&self.home, &self.book.vars());
        let labels = self.labels();
        let mut rows: Vec<AccountRow> = Vec::new();
        for roots in self.accounts() {
            if roots.claude.is_relative() || roots.codex.is_relative() {
                continue;
            }
            let kennels = roots == own;
            let claude = (kennels || roots.claude != own.claude).then(|| roots.claude.clone());
            let codex = (kennels || roots.codex != own.codex).then(|| roots.codex.clone());
            let added = (self.book.added.iter()).position(|a| {
                [Provider::Claude, Provider::Codex].into_iter().any(|p| {
                    let dir = match p {
                        Provider::Claude => claude.as_ref(),
                        _ => codex.as_ref(),
                    };
                    dir.is_some_and(|d| a.dir(p, &self.home).as_ref() == Some(d))
                })
            });
            let (claude, codex) = match added.map(|i| &self.book.added[i]) {
                Some(a) if !kennels => (
                    a.dir(Provider::Claude, &self.home),
                    a.dir(Provider::Codex, &self.home),
                ),
                _ => (claude, codex),
            };
            if claude.is_none() && codex.is_none() {
                continue;
            }
            let taken = |row: &AccountRow| {
                (claude.is_some() && row.claude == claude)
                    || (codex.is_some() && row.codex == codex)
            };
            if rows.iter().any(taken) {
                continue;
            }
            let name = [(Provider::Claude, &claude), (Provider::Codex, &codex)]
                .into_iter()
                .find_map(|(p, d)| labels.name_of(p, d.as_ref()?).map(str::to_string))
                .unwrap_or_else(|| folders::OWN_ACCOUNT.to_string());
            let new_tabs = match (&claude, &codex) {
                (Some(c), _) => *c == base.claude,
                (None, Some(x)) => *x == base.codex,
                (None, None) => false,
            };
            rows.push(AccountRow {
                name,
                claude,
                codex,
                added,
                kennels,
                new_tabs,
            });
        }
        rows
    }

    // What uses the account in `row`.
    pub fn account_uses(&self, row: &AccountRow) -> Uses {
        let mut uses = Uses::default();
        let sends = |env: &BTreeMap<String, String>, place: Place| {
            [Provider::Claude, Provider::Codex].into_iter().any(|p| {
                let (Some(key), Some(dir)) = (folders::account_key(p), row.dir(p)) else {
                    return false;
                };
                env.contains_key(key) && self.roots(place).dir(p) == Some(dir)
            })
        };
        for space in &self.spaces {
            if sends(&space.env, Place::loose(Some(&space.id))) {
                uses.spaces.push(space.name.clone());
            }
        }
        for folder in &self.folders {
            if sends(&folder.env, Place::at(Some(&folder.id))) {
                uses.folders.push(folder.name.clone());
            }
        }
        uses.tabs = (self.tabs.iter())
            .filter(|t| t.spec.agent.is_none())
            .filter(|t| {
                let provider = t.spec.provider;
                (row.dir(provider)).is_some_and(|d| self.tab_dir(t).as_deref() == Some(d))
            })
            .count();
        uses
    }

    // The folders an account added as `name` would use, as written, for
    // the agents asked for.
    pub fn account_folders(name: &str, claude: bool, codex: bool) -> Option<Added> {
        let folder = |on: bool, p: Provider| on.then(|| accounts::folder_for(p, name)).flatten();
        let added = Added {
            name: name.trim().to_string(),
            claude: folder(claude, Provider::Claude),
            codex: folder(codex, Provider::Codex),
        };
        (added.claude.is_some() || added.codex.is_some()).then_some(added)
    }

    // Why an account added as `added` can't be: another already goes by
    // its name, or already uses one of its folders.
    pub fn account_clash(&self, added: &Added) -> Option<String> {
        let rows = self.account_rows();
        for p in [Provider::Claude, Provider::Codex] {
            let Some(dir) = added.dir(p, &self.home) else {
                continue;
            };
            if let Some(row) = rows.iter().find(|r| r.dir(p) == Some(dir.as_path())) {
                let written = tilde(&dir, &self.home);
                return Some(format!("{} already uses {written}", fit(&row.name, 24)));
            }
        }
        let lower = added.name.to_lowercase();
        (rows.iter())
            .find(|r| r.name.to_lowercase() == lower)
            .map(|r| format!("There is an account called {} already", fit(&r.name, 24)))
    }

    // Adds an account by name. Nothing is made on disk here: claude makes
    // its folder on its first run (and codex's empty one is made by the
    // dialog, Workspace::add_account_named in ui/account_setting.rs).
    pub fn add_account(&mut self, added: Added) -> Result<(), String> {
        if let Some(clash) = self.account_clash(&added) {
            return Err(clash);
        }
        self.book.added.push(added);
        Ok(())
    }

    // Why the account in `row` can't be called `name`: it is empty, or
    // another account goes by it already.
    pub fn rename_clash(&self, row: &AccountRow, name: &str) -> Option<String> {
        let name = name.trim();
        if name.is_empty() {
            return Some("Give it a name".into());
        }
        let lower = name.to_lowercase();
        let taken = (self.account_rows().iter()).any(|r| {
            r.name.to_lowercase() == lower && (r.claude != row.claude || r.codex != row.codex)
        });
        taken.then(|| format!("There is an account called {} already", fit(name, 24)))
    }

    // Names the account in `row`: its added entry, or a new one for an
    // account only a workspace or folder points to.
    pub fn rename_account(&mut self, row: &AccountRow, name: &str) -> Result<(), String> {
        if let Some(clash) = self.rename_clash(row, name) {
            return Err(clash);
        }
        let name = name.trim();
        match row.added.and_then(|i| self.book.added.get_mut(i)) {
            Some(added) => added.name = name.to_string(),
            None => {
                let written = |d: &Option<PathBuf>| d.as_ref().map(|d| tilde(d, &self.home));
                let added = Added {
                    name: name.to_string(),
                    claude: written(&row.claude),
                    codex: written(&row.codex),
                };
                self.book.added.push(added);
            }
        }
        Ok(())
    }

    // Whether `row` can be removed from kennel: one added by name that no
    // workspace, folder or tab uses and that new tabs don't run on.
    pub fn removable(&self, row: &AccountRow) -> bool {
        row.added.is_some() && !row.kennels && !row.new_tabs && self.account_uses(row).is_empty()
    }

    // Forgets an added account. Its folder and sessions stay where they
    // are; the message says where.
    pub fn forget_account(&mut self, row: &AccountRow) -> Option<String> {
        if !self.removable(row) {
            return None;
        }
        let index = row.added?;
        let gone = self.book.added.remove(index);
        let dir = (gone.written(Provider::Claude)).or(gone.written(Provider::Codex));
        Some(format!(
            "kennel forgets {}. Its folder and sessions stay in {}",
            fit(&gone.name, 24),
            dir.unwrap_or_default()
        ))
    }

    // What `default_account` becomes to run new tabs on `row`.
    pub fn new_tabs_for(&self, row: &AccountRow) -> NewTabs {
        if row.kennels {
            return NewTabs::default();
        }
        let written = |p: Provider| row.dir(p).map(|d| tilde(d, &self.home));
        NewTabs {
            claude: written(Provider::Claude),
            codex: written(Provider::Codex),
        }
    }

    // How the tabs that would lose their sessions when new tabs move to
    // `new_tabs` stay on their accounts: every workspace that sets none
    // changes with it (Kennel::keeps_for).
    pub fn new_tabs_keeps(&mut self, new_tabs: NewTabs) -> Vec<Keep> {
        self.keeps_for(move |k| k.book.new_tabs = new_tabs)
    }

    // After the question, or with nothing to ask.
    pub fn set_new_tabs(&mut self, new_tabs: NewTabs, keeps: &[Keep]) {
        self.book.new_tabs = new_tabs;
        self.apply_keeps(keeps);
    }

    // The tabs a change of `id`'s own pick to `dir` would take off the
    // account their session is on.
    pub fn pick_shifts(&mut self, id: u64, dir: Option<PathBuf>) -> Vec<Shift> {
        self.account_shifts(move |k| {
            k.pick_account(id, dir);
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn kennel_at(home: &Path) -> Kennel {
        let missing = PathBuf::from("/nonexistent/kennel-state");
        let (k, _) = Kennel::load(missing, home.into(), "/".into());
        k
    }

    fn claude_tab(k: &mut Kennel, cwd: &Path, session: Option<&str>) -> u64 {
        let spec: TabSpec = serde_json::from_value(serde_json::json!({
            "cwd": cwd, "provider": "claude", "session": session,
        }))
        .unwrap();
        let index = k.insert(spec, None);
        k.tabs[index].id
    }

    fn work() -> Added {
        Added {
            name: "work".into(),
            claude: Some("~/.claude-work".into()),
            codex: None,
        }
    }

    const ID: &str = "0b5c8f9e-1111-4222-8333-444455556666";

    fn transcript(config: &Path, id: &str) {
        let project = config.join("projects").join("-p");
        fs::create_dir_all(&project).unwrap();
        fs::write(project.join(format!("{id}.jsonl")), "{}\n").unwrap();
    }

    #[test]
    fn adding_an_account_sets_names_and_folders_and_makes_nothing() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path().to_path_buf();
        let mut k = kennel_at(&home);
        let added = Kennel::account_folders("Work", true, false).unwrap();
        assert_eq!(added.name, "Work");
        k.add_account(added).unwrap();
        // Nothing was made: claude makes its folder on its first run.
        assert_eq!(fs::read_dir(&home).unwrap().count(), 0);
        // Its folder and its name are both taken now.
        let again = Kennel::account_folders("work", true, true).unwrap();
        assert_eq!(
            k.account_clash(&again).as_deref(),
            Some(crate::shown("Work already uses ~/.claude-work").as_str())
        );
        let mut renamed = Kennel::account_folders("job", true, false).unwrap();
        renamed.name = "WORK".into();
        assert_eq!(
            k.account_clash(&renamed).as_deref(),
            Some("There is an account called Work already")
        );
        // Renaming checks the same before the form's button lights: a
        // name another account has, or none at all, can't be one, and the
        // account's own name in other letters can.
        k.add_account(Kennel::account_folders("acme", true, false).unwrap())
            .unwrap();
        let rows = k.account_rows();
        let acme = rows.iter().find(|r| r.name == "acme").unwrap();
        assert_eq!(
            k.rename_clash(acme, " work ").as_deref(),
            Some("There is an account called work already")
        );
        assert_eq!(
            k.rename_clash(acme, "  ").as_deref(),
            Some("Give it a name")
        );
        assert_eq!(k.rename_clash(acme, "ACME"), None);
        assert_eq!(k.rename_clash(acme, "job"), None);
        assert!(k.rename_account(acme, "work").is_err());
        let acme = acme.clone();
        k.forget_account(&acme).unwrap();
        assert!(Kennel::account_folders("?!", true, true).is_none());
        assert!(Kennel::account_folders("x", false, false).is_none());
        // The rows: kennel's own, then the added one, which new tabs don't
        // run on yet.
        let rows = k.account_rows();
        let names: Vec<(&str, bool)> = rows.iter().map(|r| (r.name.as_str(), r.new_tabs)).collect();
        assert_eq!(names, [("default", true), ("Work", false)]);
        assert_eq!(rows[1].claude, Some(home.join(".claude-work")));
        assert_eq!(rows[1].codex, None);
        assert!(rows[0].kennels && rows[0].codex.is_some());
        assert_eq!(k.account_uses(&rows[1]).words(), "Not used yet");
    }

    #[test]
    fn a_tabs_pick_is_kept_only_while_it_differs_from_its_place() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path().to_path_buf();
        let mut k = kennel_at(&home);
        k.add_account(work()).unwrap();
        let id = claude_tab(&mut k, &home, None);
        let work_dir = home.join(".claude-work");
        assert!(k.pick_account(id, Some(work_dir.clone())));
        assert_eq!(
            k.by_id(id).unwrap().spec.chosen_account,
            Some(work_dir.clone())
        );
        assert!(!k.pick_account(id, Some(work_dir.clone())));
        let tab = k.by_id(id).unwrap();
        assert_eq!(k.tab_dir(tab), Some(work_dir.clone()));
        assert_eq!(k.tab_account(tab).map(|l| l.name), Some("work".into()));
        // Its place's own account clears the pick.
        assert!(k.pick_account(id, Some(home.join(".claude"))));
        assert_eq!(k.by_id(id).unwrap().spec.chosen_account, None);
        // A new tab on the place's account writes nothing.
        let spec = k.by_id(id).unwrap().spec.clone();
        assert_eq!(k.pick_for(&spec, Some(home.join(".claude"))), None);
        assert_eq!(k.pick_for(&spec, Some(work_dir.clone())), Some(work_dir));
    }

    // A tab with its own account goes anywhere without a question: its
    // account goes with it.
    #[test]
    fn moving_a_tab_with_its_own_account_asks_nothing() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path().to_path_buf();
        let mut k = kennel_at(&home);
        k.add_account(work()).unwrap();
        let work_dir = home.join(".claude-work");
        transcript(&work_dir, ID);
        let id = claude_tab(&mut k, &home, Some(ID));
        k.pick_account(id, Some(work_dir.clone()));
        let acme = k.new_folder("acme");
        let env: BTreeMap<String, String> = [(
            "CLAUDE_CONFIG_DIR".to_string(),
            "~/.claude-acme".to_string(),
        )]
        .into();
        k.set_folder_env(&acme, env);
        let index = k.index_of(id).unwrap();
        assert_eq!(k.account_moves(index, Some(&acme)), None);
        let shifts = k.account_shifts(|k| {
            k.place(id, Group::from(Some(acme.clone())), None);
        });
        assert!(shifts.is_empty());
        // Following the folder now would lose the session, which is asked.
        k.place(id, Group::from(Some(acme.clone())), None);
        let shifts = k.pick_shifts(id, None);
        assert_eq!(shifts.iter().map(|s| s.tab).collect::<Vec<_>>(), [id]);
        // Its own account wins at launch too.
        let spec = &k.by_id(id).unwrap().spec;
        let roots = Roots::new(&home, &k.tab_env(spec));
        assert_eq!(roots.claude, work_dir);
    }

    #[test]
    fn changing_where_new_tabs_run_asks_and_keeps() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path().to_path_buf();
        let mut k = kennel_at(&home);
        k.add_account(work()).unwrap();
        transcript(&home.join(".claude"), ID);
        let id = claude_tab(&mut k, &home, Some(ID));
        let fresh = claude_tab(&mut k, &home, None);
        let rows = k.account_rows();
        let new_tabs = k.new_tabs_for(&rows[1]);
        assert_eq!(new_tabs.claude, Some(crate::shown("~/.claude-work")));
        assert_eq!(new_tabs.codex, None);
        let keeps = k.new_tabs_keeps(new_tabs.clone());
        // Only the tab with a session on kennel's own is kept on it, and
        // nothing has changed yet.
        assert_eq!(keeps.iter().map(|k| k.tab).collect::<Vec<_>>(), [id]);
        assert_eq!(keeps[0].value, "");
        assert!(k.book.new_tabs.is_empty());
        k.set_new_tabs(new_tabs, &keeps);
        let tab = |id| k.by_id(id).unwrap();
        assert_eq!(k.tab_dir(tab(id)), Some(home.join(".claude")));
        assert_eq!(k.tab_dir(tab(fresh)), Some(home.join(".claude-work")));
        // Names follow: work is where new tabs run, kennel's own goes by
        // its folder.
        let rows = k.account_rows();
        let names: Vec<(&str, bool)> = rows.iter().map(|r| (r.name.as_str(), r.new_tabs)).collect();
        assert_eq!(names, [("claude", false), ("work", true)]);
        // Back to kennel's own.
        let back = k.new_tabs_for(&rows[0]);
        assert!(back.is_empty());
    }

    #[test]
    fn an_account_is_removed_only_while_nothing_uses_it() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path().to_path_buf();
        let mut k = kennel_at(&home);
        k.add_account(work()).unwrap();
        let id = claude_tab(&mut k, &home, None);
        k.pick_account(id, Some(home.join(".claude-work")));
        let row = k.account_rows()[1].clone();
        assert_eq!(k.account_uses(&row).words(), "1 tab");
        assert!(!k.removable(&row));
        assert!(k.forget_account(&row).is_none());
        k.pick_account(id, None);
        let api = k.new_folder("api");
        let env: BTreeMap<String, String> = [(
            "CLAUDE_CONFIG_DIR".to_string(),
            "~/.claude-work".to_string(),
        )]
        .into();
        k.set_folder_env(&api, env.clone());
        k.set_space_env(0, env, "");
        let name = k.spaces[0].name.clone();
        assert_eq!(
            k.account_uses(&row).words(),
            // The loose tab runs on it too, through its workspace.
            format!("Workspace {name} · folder api · 1 tab")
        );
        k.set_folder_env(&api, BTreeMap::new());
        k.set_space_env(0, BTreeMap::new(), "");
        assert!(k.removable(&row));
        assert_eq!(
            k.forget_account(&row).as_deref(),
            Some("kennel forgets work. Its folder and sessions stay in ~/.claude-work")
        );
        assert!(k.book.added.is_empty());
        // kennel's own is never removed.
        assert!(!k.removable(&k.account_rows()[0]));
    }

    #[test]
    fn renaming_names_an_account_only_a_folder_points_to() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path().to_path_buf();
        let mut k = kennel_at(&home);
        let api = k.new_folder("api");
        let env: BTreeMap<String, String> = [(
            "CLAUDE_CONFIG_DIR".to_string(),
            "~/.claude-acme".to_string(),
        )]
        .into();
        k.set_folder_env(&api, env);
        let row = k.account_rows()[1].clone();
        assert_eq!(row.name, "api");
        assert_eq!(row.added, None);
        k.rename_account(&row, "Acme").unwrap();
        assert_eq!(k.book.added[0].claude, Some(crate::shown("~/.claude-acme")));
        let row = k.account_rows()[1].clone();
        assert_eq!((row.name.as_str(), row.added), ("Acme", Some(0)));
        k.rename_account(&row, "client").unwrap();
        assert_eq!(k.account_rows()[1].name, "client");
        assert!(k.rename_account(&row, " ").is_err());
        assert!(k.rename_account(&row, "Default").is_err());
    }

    // The account menu and the offers list every account of the tab's
    // agent but its own, and the library sees added ones with no tab open.
    #[test]
    fn every_reader_sees_added_accounts() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path().to_path_buf();
        let mut k = kennel_at(&home);
        k.add_account(work()).unwrap();
        k.add_account(Added {
            name: "acme".into(),
            claude: None,
            codex: Some("~/.codex-acme".into()),
        })
        .unwrap();
        let claude: Vec<String> = k
            .accounts_of(Provider::Claude)
            .into_iter()
            .map(|o| o.name)
            .collect();
        assert_eq!(claude, ["default", "work"]);
        let codex: Vec<String> = k
            .accounts_of(Provider::Codex)
            .into_iter()
            .map(|o| o.name)
            .collect();
        assert_eq!(codex, ["default", "acme"]);
        let id = claude_tab(&mut k, &home, None);
        let others: Vec<String> = (k.others_for(k.by_id(id).unwrap()).into_iter())
            .map(|o| o.name)
            .collect();
        assert_eq!(others, ["work"]);
        let roots = k.accounts();
        assert!(roots.iter().any(|r| r.claude == home.join(".claude-work")));
        assert!(roots.iter().any(|r| r.codex == home.join(".codex-acme")));
        let names = k.account_names();
        assert!(
            names
                .iter()
                .any(|(n, d)| n == "work" && *d == home.join(".claude-work"))
        );
        let picks: Vec<String> = k.accounts_to_pick().into_iter().map(|(_, n)| n).collect();
        assert_eq!(picks, ["default", "work", "acme"]);
    }

    // A kennel from before tabs had their own account drops the pick when
    // it saves. The tab then sits on its place's account, where its session
    // isn't, and the check at launch stops it instead of starting it empty.
    #[test]
    fn an_older_kennel_dropping_the_pick_stops_the_tab_at_launch() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path().to_path_buf();
        let mut k = kennel_at(&home);
        k.add_account(work()).unwrap();
        let work_dir = home.join(".claude-work");
        transcript(&work_dir, ID);
        let id = claude_tab(&mut k, &home, Some(ID));
        k.pick_account(id, Some(work_dir.clone()));
        let index = k.index_of(id).unwrap();
        // What a launch writes: the account it ran on.
        k.tabs[index].spec.account = Some(work_dir.clone());
        assert_eq!(k.moved(index).map(|m| m.account), None);
        // An older kennel's save: the same tab without the field.
        let mut text = serde_json::to_value(&k.tabs[index].spec).unwrap();
        text.as_object_mut().unwrap().remove("chosen_account");
        k.tabs[index].spec = serde_json::from_value(text).unwrap();
        assert_eq!(k.tabs[index].spec.chosen_account, None);
        let moved = k.moved(index).expect("stopped at launch");
        assert_eq!(moved.account, work_dir);
        // Its card and account menu put it back on work, where it resumes.
        assert!(k.launch(index, false).is_none());
        assert_eq!(k.tabs[index].moved.as_ref().unwrap().back, None);
        let resume = k.resume_account(id).unwrap();
        assert_eq!((resume.name.as_str(), &resume.dir), ("work", &work_dir));
        assert!(k.resume_on_own(id));
        assert_eq!(k.tabs[index].spec.chosen_account, Some(work_dir.clone()));
        assert_eq!(k.resume_account(id), None);
        k.tabs[index].status = Status::Sleeping;
        assert_eq!(k.launch(index, false).unwrap().args, ["--resume", ID]);
    }

    // "Continue on X" from the account menu or an offer lists every account
    // it may ask for, kennel's own among them, so the dialog has it to pick.
    #[test]
    fn every_account_the_menu_offers_is_somewhere_to_continue() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path().to_path_buf();
        let mut k = kennel_at(&home);
        k.add_account(work()).unwrap();
        k.book.new_tabs.claude = Some("~/.claude-work".into());
        let id = claude_tab(&mut k, &home, Some(ID));
        let tab = k.by_id(id).unwrap();
        let others = k.others_for(tab);
        let dirs: Vec<&Path> = others.iter().map(|o| o.dir.as_path()).collect();
        assert_eq!(dirs, [home.join(".claude")]);
        let accounts = k.hand_off_accounts();
        let roots = k.tab_roots(tab);
        assert_eq!(roots.claude, home.join(".claude-work"));
        let targets = kennel::handoff::targets(Provider::Claude, &roots, None, &accounts);
        for other in &others {
            let target = targets
                .iter()
                .find(|t| t.provider == Provider::Claude && t.pick.as_ref() == Some(&other.dir))
                .unwrap_or_else(|| panic!("no place for {other:?} in {targets:?}"));
            // Named as the menu's "Continue on" line names it.
            assert_eq!(target.label, format!("claude in {}", other.name));
        }
        // The tab's own account is never one, and each is listed once.
        assert!(
            !targets
                .iter()
                .any(|t| t.pick == Some(home.join(".claude-work")))
        );
        let claude = targets
            .iter()
            .filter(|t| t.provider == Provider::Claude)
            .count();
        assert_eq!(claude, 1);
    }
}
