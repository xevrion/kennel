//! Project sets: a sidebar folder's tabs saved under a name, to open again
//! in any folder with one pick from the new tab dialog. A set keeps what
//! each tab runs, its name, note, brake and pin, the folder it works in
//! relative to the set's root, and the folder's environment, so a second
//! account comes along. It never keeps a session: every tab a set opens
//! starts a new one, and resumes by its own id from then on like any tab.
//!
//! Sets live in sets.json next to tabs.json, in a file of their own, so a
//! kennel from before sets never sees them and tabs.json only ever holds
//! ordinary tabs. Fields kennel doesn't know, from a newer kennel or a hand
//! edit, are kept when it writes the file again.

use std::collections::BTreeMap;
use std::io;
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::git::{self, Checkout};
use crate::paths::{expand_home, tilde};
use crate::provider::Provider;
use crate::state::{self, Brake, State, TabSpec, Trouble, lenient_brake};

const FILE: &str = "sets.json";
const VERSION: u64 = 1;
// A set's name is shown in a list row and becomes a folder's name.
pub const NAME_MAX: usize = 60;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Set {
    #[serde(default)]
    pub name: String,
    // The folder it was saved from, with your home as ~, which the new tab
    // dialog offers first when the set is picked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root: Option<String>,
    // The sidebar folder's variables, as typed (see folders::Folder::env).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub env: BTreeMap<String, String>,
    // Saved from a git worktree: picking the set turns "in a new worktree"
    // on, where the folder is in a checkout.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub worktree: bool,
    #[serde(default)]
    pub tabs: Vec<SetTab>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SetTab {
    // A tab that says nothing about what it runs is a shell: it runs
    // nothing you didn't type.
    #[serde(default = "shell")]
    pub provider: Provider,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
    // Where the tab works under the folder the set opens in, with / between
    // folders on every system; empty is that folder itself.
    #[serde(default, skip_serializing_if = "is_empty_path")]
    pub rel_cwd: PathBuf,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    // For claude and codex, the first prompt of the new session; for a
    // shell or another agent, a line typed in once it is up and never
    // entered, so nothing runs until you press enter.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task: Option<String>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "lenient_brake"
    )]
    pub brake: Option<Brake>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pinned: bool,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Default for SetTab {
    fn default() -> SetTab {
        SetTab {
            provider: Provider::Shell,
            agent: None,
            rel_cwd: PathBuf::new(),
            name: None,
            note: None,
            task: None,
            brake: None,
            pinned: false,
            extra: Map::new(),
        }
    }
}

fn shell() -> Provider {
    Provider::Shell
}

fn is_empty_path(path: &Path) -> bool {
    path.as_os_str().is_empty()
}

// sets.json as it is on disk: the sets, and whatever else a newer kennel
// put beside them.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SetFile {
    #[serde(default)]
    pub sets: Vec<Set>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Serialize)]
struct Disk<'a> {
    version: u64,
    #[serde(flatten)]
    file: &'a SetFile,
}

// A missing file is no sets. A broken one is moved aside like a broken
// tabs.json. One from a newer kennel stays where it is, unread, so nothing
// is saved over it.
pub fn load(dir: &Path) -> (SetFile, Option<Trouble>) {
    let path = dir.join(FILE);
    let text = match state::read(&path) {
        Ok(Some(text)) => text,
        Ok(None) => return (SetFile::default(), None),
        Err(trouble) => return (SetFile::default(), Some(trouble)),
    };
    let mut value: Value = match serde_json::from_str(&text) {
        Ok(value) => value,
        Err(err) => {
            return (
                SetFile::default(),
                Some(state::quarantine(&path, &err.to_string())),
            );
        }
    };
    match value.get("version").map(Value::as_u64) {
        Some(Some(VERSION)) | None => {}
        Some(other) => {
            let what = other.map_or("an unknown version".to_string(), |v| format!("version {v}"));
            let trouble = Trouble {
                text: format!(
                    "Couldn't load {FILE}: it is {what}, from a newer kennel. kennel leaves \
                     it as it is and saves no sets over it"
                ),
                unread: true,
            };
            return (SetFile::default(), Some(trouble));
        }
    }
    if let Some(map) = value.as_object_mut() {
        map.remove("version");
    }
    match serde_json::from_value::<SetFile>(value) {
        Ok(file) => (file, None),
        Err(err) => (
            SetFile::default(),
            Some(state::quarantine(&path, &err.to_string())),
        ),
    }
}

pub fn save(dir: &Path, file: &SetFile) -> io::Result<()> {
    state::make_dir(dir)?;
    let mut json = serde_json::to_vec_pretty(&Disk {
        version: VERSION,
        file,
    })?;
    json.push(b'\n');
    state::write_whole(&dir.join(FILE), &json)
}

pub fn find<'a>(sets: &'a [Set], name: &str) -> Option<&'a Set> {
    sets.iter().find(|s| same_name(&s.name, name))
}

fn same_name(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

// The name a set is saved under: trimmed, on one line, and not one another
// set has already, whatever the case. `renaming` is the set's own old name,
// which it may keep.
pub fn check_name(name: &str, sets: &[Set], renaming: Option<&str>) -> Result<String, String> {
    let name: String = name
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .filter(|c| !c.is_control())
        .collect();
    if name.is_empty() {
        return Err("Name the set".into());
    }
    if name.chars().count() > NAME_MAX {
        return Err(format!("Keep the name under {NAME_MAX} characters"));
    }
    let taken = sets
        .iter()
        .filter(|s| renaming.is_none_or(|old| !same_name(&s.name, old)))
        .any(|s| same_name(&s.name, &name));
    if taken {
        return Err(format!("There is a set named {name} already"));
    }
    Ok(name)
}

// The tabs of a sidebar folder as a set, in sidebar order, with each tab's
// folder relative to the deepest folder they all share. The set's name is
// left for the caller. Tabs in folders inside it are its own folders' to
// save.
pub fn from_folder(state: &State, folder_id: &str, home: &Path) -> Set {
    let tabs: Vec<&TabSpec> = state
        .tabs
        .iter()
        .filter(|t| t.folder.as_deref() == Some(folder_id))
        .collect();
    let root = common_root(tabs.iter().map(|t| t.cwd.as_path()));
    let set_tabs = tabs
        .iter()
        .map(|t| SetTab {
            provider: t.provider,
            agent: t.agent.clone(),
            rel_cwd: relative(&t.cwd, root.as_deref()),
            name: t.name.clone(),
            note: t.note.clone(),
            task: None,
            brake: t.brake,
            pinned: t.pinned,
            extra: Map::new(),
        })
        .collect();
    let worktree = root
        .as_deref()
        .and_then(Checkout::find)
        .is_some_and(|c| c.is_linked());
    Set {
        name: String::new(),
        root: root.as_deref().map(|r| tilde(r, home)),
        env: folder_env(state, folder_id),
        worktree,
        tabs: set_tabs,
        extra: Map::new(),
    }
}

// The environment the folder's tabs start with, as typed, so a ~ stays a ~
// for whoever opens the set: its workspace's variables, then those of the
// folders it sits in, then its own. A set saved in a workspace on another
// account opens on that account anywhere.
fn folder_env(state: &State, folder_id: &str) -> BTreeMap<String, String> {
    let Some(index) = state.folders.iter().position(|f| f.id == folder_id) else {
        return BTreeMap::new();
    };
    let mut env = BTreeMap::new();
    let space = crate::spaces::folder_space(&state.workspaces, &state.folders, index);
    if let Some(space) = state.workspaces.get(space) {
        env.extend(space.env.clone());
    }
    for i in crate::folders::ancestry(&state.folders, index)
        .into_iter()
        .rev()
    {
        env.extend(state.folders[i].env.clone());
    }
    env
}

// The deepest folder every path is in; None for no paths.
fn common_root<'a>(mut paths: impl Iterator<Item = &'a Path>) -> Option<PathBuf> {
    let mut root = paths.next()?.to_path_buf();
    for path in paths {
        while !path.starts_with(&root) {
            if !root.pop() {
                break;
            }
        }
    }
    Some(root)
}

fn relative(path: &Path, root: Option<&Path>) -> PathBuf {
    let rest = root.and_then(|r| path.strip_prefix(r).ok());
    let parts: Vec<String> = rest
        .into_iter()
        .flat_map(Path::components)
        .filter_map(|c| match c {
            Component::Normal(part) => Some(part.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect();
    PathBuf::from(parts.join("/"))
}

// The set's root on this computer, or None when it was saved without one.
pub fn root_dir(set: &Set, home: &Path) -> Option<PathBuf> {
    set.root.as_deref().map(|r| expand_home(r, home))
}

// The tabs a set opens under `base`, in its order, each without a session
// so it starts a new one, and in no folder yet: the caller makes one. A
// folder that would leave `base`, through a `..` or a path of its own from
// a hand-edited file, refuses the whole set before any tab opens.
pub fn open(set: &Set, base: &Path) -> Result<Vec<TabSpec>, String> {
    set.tabs
        .iter()
        .map(|tab| {
            let cwd = inside(base, &tab.rel_cwd).ok_or_else(|| {
                format!(
                    "The set {} has a tab in {}, which is outside the folder it opens in",
                    set.name,
                    tab.rel_cwd.display()
                )
            })?;
            Ok(TabSpec {
                chosen_account: None,
                resume: None,
                name: tab.name.clone(),
                cwd,
                provider: tab.provider,
                session: None,
                folder: None,
                above: None,
                agent: tab.agent.clone(),
                note: tab.note.clone(),
                pinned: tab.pinned,
                screen: None,
                brake: tab.brake,
                forked_from: None,
                not_run: None,
                workspace: None,
                pane: None,
                account: None,
            })
        })
        .collect()
}

// `rel` under `base`, or None when it has a root, a drive or a `..`. Read
// as text with / and the system's own separators, so a set saved on one
// system opens on another.
fn inside(base: &Path, rel: &Path) -> Option<PathBuf> {
    let text = rel.to_string_lossy();
    let mut cwd = base.to_path_buf();
    for part in text.split(['/', '\\']) {
        match part {
            "" | "." => {}
            ".." => return None,
            part => {
                let piece = Path::new(part);
                if piece.has_root() || piece.components().count() != 1 {
                    return None;
                }
                match piece.components().next() {
                    Some(Component::Normal(_)) => cwd.push(part),
                    _ => return None,
                }
            }
        }
    }
    if rel.has_root() || rel.is_absolute() {
        return None;
    }
    Some(cwd)
}

// One new git worktree for a whole set: a branch named `branch` made from
// what the checkout `from` is in has out, beside the clone like every
// worktree kennel makes (git::worktree_path). Returns the folder the set
// opens in there: the same folder under the checkout's top that `from`
// is, when the new worktree has it. Slow on a big repo, so never on the UI
// thread. The error is git's own message, or why no worktree could be made.
pub fn worktree(from: &Path, branch: &str) -> Result<PathBuf, String> {
    let checkout = Checkout::find(from).ok_or(Checkout::NOT_A_REPO)?;
    if checkout.is_submodule() {
        return Err(Checkout::IN_SUBMODULE.into());
    }
    git::check_branch(branch).map_err(str::to_string)?;
    let target = git::worktree_path(&checkout.main(), branch);
    git::add_worktree(from, branch, &target, "HEAD")?;
    let below = from.strip_prefix(&checkout.top).unwrap_or(Path::new(""));
    let start = target.join(below);
    Ok(if below.as_os_str().is_empty() || !start.is_dir() {
        target
    } else {
        start
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::folders::Folder;
    use std::fs;
    use std::process::Command;

    fn spec(cwd: &str, provider: Provider, folder: Option<&str>) -> TabSpec {
        TabSpec {
            chosen_account: None,
            resume: None,
            name: None,
            cwd: cwd.into(),
            provider,
            session: Some("aaaa-1111".into()),
            folder: folder.map(String::from),
            above: None,
            agent: None,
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

    fn api_state() -> State {
        let mut folder = Folder::new("api");
        folder.id = "f1".into();
        folder
            .env
            .insert("CLAUDE_CONFIG_DIR".into(), "~/.claude-work".into());
        let mut claude = spec("/home/me/api", Provider::Claude, Some("f1"));
        claude.name = Some("server".into());
        claude.note = Some("the endpoints".into());
        claude.brake = Some(Brake::five_hour(40));
        let mut codex = spec("/home/me/api/tests", Provider::Codex, Some("f1"));
        codex.pinned = true;
        let shell = spec("/home/me/api/web", Provider::Shell, Some("f1"));
        let elsewhere = spec("/home/me/notes", Provider::Shell, None);
        State {
            active: 0,
            tabs: vec![claude, codex, shell, elsewhere],
            folders: vec![folder],
            workspaces: Vec::new(),
            workspace: None,
            snoozes: Vec::new(),
        }
    }

    fn sample() -> Set {
        let mut set = from_folder(&api_state(), "f1", Path::new("/home/me"));
        set.name = "api".into();
        set.tabs[2].task = Some("bun run dev".into());
        set
    }

    #[test]
    fn a_folder_is_saved_relative_to_the_folder_its_tabs_share() {
        let set = from_folder(&api_state(), "f1", Path::new("/home/me"));
        // As `~` shows it on this system: `~\api` on Windows.
        let root = format!("~{}api", crate::platform::SEPARATORS[0]);
        assert_eq!(set.root.as_deref(), Some(root.as_str()));
        assert_eq!(set.env["CLAUDE_CONFIG_DIR"], "~/.claude-work");
        let rel: Vec<&Path> = set.tabs.iter().map(|t| t.rel_cwd.as_path()).collect();
        assert_eq!(rel, [Path::new(""), Path::new("tests"), Path::new("web")]);
        assert_eq!(set.tabs[0].name.as_deref(), Some("server"));
        assert_eq!(set.tabs[0].note.as_deref(), Some("the endpoints"));
        assert_eq!(set.tabs[0].brake, Some(Brake::five_hour(40)));
        assert!(set.tabs[1].pinned);
        assert_eq!(set.tabs[2].provider, Provider::Shell);
    }

    #[test]
    fn a_set_keeps_the_environment_of_its_folders_workspace() {
        let mut state = api_state();
        let mut work = crate::spaces::Space::new("Work");
        work.env.insert("CODEX_HOME".into(), "~/.codex-work".into());
        work.env
            .insert("CLAUDE_CONFIG_DIR".into(), "~/.claude-outer".into());
        state.folders[0].workspace = Some(work.id.clone());
        state.workspaces = vec![crate::spaces::Space::main(), work];
        let set = from_folder(&state, "f1", Path::new("/home/me"));
        // The workspace's come along, and the folder's own win.
        assert_eq!(set.env["CODEX_HOME"], "~/.codex-work");
        assert_eq!(set.env["CLAUDE_CONFIG_DIR"], "~/.claude-work");
        // A folder set back to kennel's own keeps the empty variable, so the
        // set opens on the default account anywhere.
        state.folders[0]
            .env
            .insert("CODEX_HOME".into(), String::new());
        let set = from_folder(&state, "f1", Path::new("/home/me"));
        assert_eq!(set.env["CODEX_HOME"], "");
        // In the first workspace with nothing set, only the folder's.
        state.folders[0].workspace = None;
        let set = from_folder(&state, "f1", Path::new("/home/me"));
        let own: BTreeMap<String, String> = [
            (
                "CLAUDE_CONFIG_DIR".to_string(),
                "~/.claude-work".to_string(),
            ),
            ("CODEX_HOME".to_string(), String::new()),
        ]
        .into();
        assert_eq!(set.env, own);
    }

    #[test]
    fn sets_come_back_as_they_were_saved() {
        let tmp = tempfile::tempdir().unwrap();
        let file = SetFile {
            sets: vec![sample()],
            extra: Map::new(),
        };
        save(tmp.path(), &file).unwrap();
        assert_eq!(load(tmp.path()), (file, None));
        let text = fs::read_to_string(tmp.path().join(FILE)).unwrap();
        assert!(text.starts_with("{\n  \"version\": 1,"));
        // Never a session id: every tab a set opens starts a new one.
        assert!(!text.contains("aaaa-1111"));
    }

    #[test]
    fn only_you_can_read_the_sets() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("state");
        save(&dir, &SetFile::default()).unwrap();
        assert!(crate::platform::is_private_folder(&dir));
        assert!(crate::platform::is_private(&dir.join(FILE)));
    }

    #[test]
    fn no_file_is_no_sets() {
        let tmp = tempfile::tempdir().unwrap();
        assert_eq!(load(tmp.path()), (SetFile::default(), None));
    }

    #[test]
    fn a_byte_order_mark_reads_fine() {
        let tmp = tempfile::tempdir().unwrap();
        let text = "\u{feff}{\"version\":1,\"sets\":[{\"name\":\"api\",\"tabs\":[{}]}]}";
        fs::write(tmp.path().join(FILE), text).unwrap();
        let (file, trouble) = load(tmp.path());
        assert_eq!(trouble, None);
        assert_eq!(file.sets[0].name, "api");
        // A tab that says nothing is a shell in the folder the set opens in.
        assert_eq!(file.sets[0].tabs[0], SetTab::default());
    }

    #[test]
    fn a_broken_file_is_moved_aside_and_never_saved_over() {
        let tmp = tempfile::tempdir().unwrap();
        fs::write(tmp.path().join(FILE), "{\"sets\": [").unwrap();
        let (file, trouble) = load(tmp.path());
        assert_eq!(file, SetFile::default());
        let trouble = trouble.unwrap();
        assert!(!trouble.unread);
        assert!(trouble.text.starts_with("Couldn't load sets.json"));
        assert_eq!(
            fs::read_to_string(tmp.path().join("sets.json.bad")).unwrap(),
            "{\"sets\": ["
        );
    }

    #[test]
    fn a_file_from_a_newer_kennel_stays_where_it_is() {
        let tmp = tempfile::tempdir().unwrap();
        let text = "{\"version\":2,\"sets\":[]}";
        fs::write(tmp.path().join(FILE), text).unwrap();
        let (_, trouble) = load(tmp.path());
        assert!(trouble.unwrap().unread);
        assert_eq!(fs::read_to_string(tmp.path().join(FILE)).unwrap(), text);
    }

    #[test]
    fn fields_kennel_does_not_know_are_kept() {
        let tmp = tempfile::tempdir().unwrap();
        let text = r#"{"version":1,"color":"blue","sets":[{"name":"api","icon":"x","tabs":[{"provider":"claude","split":true}]}]}"#;
        fs::write(tmp.path().join(FILE), text).unwrap();
        let (file, trouble) = load(tmp.path());
        assert_eq!(trouble, None);
        save(tmp.path(), &file).unwrap();
        let again: Value =
            serde_json::from_str(&fs::read_to_string(tmp.path().join(FILE)).unwrap()).unwrap();
        assert_eq!(again["color"], "blue");
        assert_eq!(again["sets"][0]["icon"], "x");
        assert_eq!(again["sets"][0]["tabs"][0]["split"], true);
        assert_eq!(again["version"], 1);
    }

    #[test]
    fn a_folder_that_leaves_the_base_refuses_the_whole_set() {
        let base = Path::new("/work/api");
        for bad in ["../secrets", "web/../../x", "/etc", "a/../../b"] {
            let mut set = sample();
            set.tabs[1].rel_cwd = bad.into();
            assert!(open(&set, base).is_err(), "{bad}");
        }
        let mut set = sample();
        set.tabs[1].rel_cwd = "./web/app".into();
        assert_eq!(
            open(&set, base).unwrap()[1].cwd,
            base.join("web").join("app")
        );
    }

    #[test]
    fn a_set_opens_its_tabs_under_any_folder_with_no_sessions() {
        let tabs = open(&sample(), Path::new("/elsewhere/api-copy")).unwrap();
        let cwds: Vec<&Path> = tabs.iter().map(|t| t.cwd.as_path()).collect();
        assert_eq!(
            cwds,
            [
                Path::new("/elsewhere/api-copy"),
                Path::new("/elsewhere/api-copy/tests"),
                Path::new("/elsewhere/api-copy/web"),
            ]
        );
        assert!(
            tabs.iter()
                .all(|t| t.session.is_none() && t.folder.is_none())
        );
        assert_eq!(tabs[0].brake, Some(Brake::five_hour(40)));
        assert_eq!(tabs[0].note.as_deref(), Some("the endpoints"));
        assert!(tabs[1].pinned);
    }

    #[test]
    fn names_are_one_line_and_never_taken_twice() {
        let sets = vec![sample()];
        assert_eq!(check_name("  my\n set ", &sets, None).unwrap(), "my set");
        assert!(check_name("API", &sets, None).is_err());
        assert_eq!(check_name("API", &sets, Some("api")).unwrap(), "API");
        assert!(check_name("   ", &sets, None).is_err());
        assert!(check_name(&"x".repeat(NAME_MAX + 1), &sets, None).is_err());
    }

    #[test]
    fn sets_leave_an_older_tabs_json_as_it_was() {
        let tmp = tempfile::tempdir().unwrap();
        let older = "{\"version\":1,\"active\":0,\"tabs\":[{\"cwd\":\"/\",\"provider\":\"claude\",\"session\":null}]}";
        fs::write(tmp.path().join("tabs.json"), older).unwrap();
        save(
            tmp.path(),
            &SetFile {
                sets: vec![sample()],
                extra: Map::new(),
            },
        )
        .unwrap();
        assert_eq!(
            fs::read_to_string(tmp.path().join("tabs.json")).unwrap(),
            older
        );
        let (state, trouble) = state::load(tmp.path());
        assert_eq!(trouble, None);
        assert_eq!(state.tabs.len(), 1);
    }

    // The real git, when there is one: one worktree and one branch for the
    // whole set, opened in the same subfolder.
    #[test]
    fn a_set_gets_one_new_worktree_from_git() {
        let tmp = tempfile::tempdir().unwrap();
        let repo = crate::platform::canonical(tmp.path()).join("api");
        fs::create_dir_all(repo.join("web")).unwrap();
        let sh = |args: &[&str]| {
            Command::new("git")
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
                .map(|o| o.status.success())
                .unwrap_or(false)
        };
        if !sh(&["init", "-q"]) {
            return;
        }
        fs::write(repo.join("web").join("a"), "a").unwrap();
        assert!(sh(&["add", "."]));
        assert!(sh(&["commit", "-qm", "a"]));

        let made = worktree(&repo.join("web"), "try-set").unwrap();
        let top = git::worktree_path(&repo, "try-set");
        assert_eq!(made, top.join("web"));
        assert_eq!(git::head(&made), Some(git::Head::Branch("try-set".into())));
        let tabs = open(&sample(), &top).unwrap();
        assert_eq!(tabs[2].cwd, top.join("web"));
        // The branch is taken now: a second try says what git said.
        assert!(worktree(&repo, "try-set").is_err());
        assert!(worktree(tmp.path(), "x").is_err());
    }
}
