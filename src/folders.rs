//! Folders group tabs in the sidebar. Pinned tabs come first, then the
//! folders and the tabs in no folder, mixed in any order: a tab in no folder
//! names the top-level folder it sits above, or none to come after them all.
//! A folder can sit inside another; its tabs come right under its header,
//! then the folders inside it. The tab list is kept in that same order, so a
//! folder's tabs always sit next to each other and the next and previous tab
//! keys walk the sidebar from top to bottom.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::accounts::{self, Book};
use crate::launch::Roots;
use crate::paths::expand_home;
use crate::provider::Provider;
use crate::spaces::{self, Space};
use crate::state::TabSpec;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Folder {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub collapsed: bool,
    // Variables the folder's tabs start with, as typed: a second claude or
    // codex account is CLAUDE_CONFIG_DIR or CODEX_HOME pointing elsewhere.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub env: BTreeMap<String, String>,
    // The folder this one sits in. A kennel from before folders inside
    // folders shows every folder at the top.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    // What the account the folder's environment sets goes by on its tabs'
    // rows (account_label). None goes by the folder's name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
    // The workspace a top-level folder is in; none for the first. One
    // inside another is in its top folder's (see kennel::spaces).
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::spaces::lenient_id"
    )]
    pub workspace: Option<String>,
    // The race the folder holds, when it is one (race.rs). An older kennel
    // ignores it; one that writes the file again drops it, and every tab,
    // worktree and branch is still there.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::race::lenient"
    )]
    pub race: Option<crate::race::Race>,
}

impl Folder {
    pub fn new(name: &str) -> Folder {
        Folder {
            id: uuid::Uuid::new_v4().to_string(),
            name: name.to_string(),
            collapsed: false,
            env: BTreeMap::new(),
            parent: None,
            account: None,
            workspace: None,
            race: None,
        }
    }
}

// The groups of tabs in the sidebar. Each tab is in one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Group {
    Pinned,
    // Tabs in no folder, right above this top-level folder, or after every
    // folder for None.
    Loose(Option<String>),
    In(String),
}

// A folder, or none for the end of the tabs in no folder: where moving a tab
// into a folder, or out of one, puts it.
impl From<Option<String>> for Group {
    fn from(folder: Option<String>) -> Group {
        match folder {
            Some(id) => Group::In(id),
            None => Group::Loose(None),
        }
    }
}

// One line of the sidebar's outline: a folder's header, by its place in the
// folder list, or a group's tabs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Slot {
    Header(usize),
    Tabs(Group),
}

// Where a dragged folder lands: at a place among the top level's folders
// and tabs in no folder (counted without the folder itself), right before
// another folder inside the same folder as it, or inside a folder, last.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FolderAt {
    Top(usize),
    Before(String),
    Into(String),
}

// One thing at the top level, below the pinned tabs: a top-level folder, or
// a tab in no folder by its index.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Top {
    Folder(String),
    Tab(usize),
}

fn index_of(folders: &[Folder], id: &str) -> Option<usize> {
    folders.iter().position(|f| f.id == id)
}

// The folder's parent, when it names a folder whose own parents end at the
// top. A hand-edited file can make a loop; every folder in one sits at the
// top instead.
pub fn parent(folders: &[Folder], index: usize) -> Option<usize> {
    let up = |i: usize| {
        folders[i]
            .parent
            .as_deref()
            .and_then(|p| index_of(folders, p))
    };
    let first = up(index)?;
    let mut at = first;
    for _ in 0..folders.len() {
        match up(at) {
            Some(next) => at = next,
            None => return Some(first),
        }
    }
    None
}

// The folder and the folders it sits in, innermost first.
pub fn ancestry(folders: &[Folder], index: usize) -> Vec<usize> {
    let mut out = vec![index];
    while let Some(up) = parent(folders, *out.last().unwrap_or(&index)) {
        out.push(up);
    }
    out
}

// How many folders the folder sits in.
pub fn depth(folders: &[Folder], index: usize) -> usize {
    ancestry(folders, index).len() - 1
}

// Whether the folder at `index` is `ancestor` or sits somewhere inside it.
pub fn within(folders: &[Folder], index: usize, ancestor: usize) -> bool {
    ancestry(folders, index).contains(&ancestor)
}

// Forgets parents that name no folder or make a loop, so the file says what
// the sidebar shows.
pub fn tidy(folders: &mut [Folder]) {
    let parents: Vec<Option<String>> = (0..folders.len())
        .map(|i| parent(folders, i).map(|p| folders[p].id.clone()))
        .collect();
    for (folder, parent) in folders.iter_mut().zip(parents) {
        folder.parent = parent;
    }
}

// The sidebar from top to bottom: the pinned tabs, then each top-level
// folder with the tabs in no folder above it, and last the tabs in no
// folder after every folder. A folder is its header, its tabs, then the
// folders inside it in their order.
pub fn outline(folders: &[Folder]) -> Vec<Slot> {
    let parents: Vec<Option<usize>> = (0..folders.len()).map(|i| parent(folders, i)).collect();
    fn add(folders: &[Folder], parents: &[Option<usize>], index: usize, out: &mut Vec<Slot>) {
        out.push(Slot::Header(index));
        out.push(Slot::Tabs(Group::In(folders[index].id.clone())));
        for child in (0..folders.len()).filter(|&c| parents[c] == Some(index)) {
            add(folders, parents, child, out);
        }
    }
    let mut out = vec![Slot::Tabs(Group::Pinned)];
    for top in (0..folders.len()).filter(|&i| parents[i].is_none()) {
        out.push(Slot::Tabs(Group::Loose(Some(folders[top].id.clone()))));
        add(folders, &parents, top, &mut out);
    }
    out.push(Slot::Tabs(Group::Loose(None)));
    out
}

// The groups in sidebar order.
pub fn groups(folders: &[Folder]) -> Vec<Group> {
    outline(folders)
        .into_iter()
        .filter_map(|slot| match slot {
            Slot::Tabs(group) => Some(group),
            Slot::Header(_) => None,
        })
        .collect()
}

// The group a tab is in. A folder that is gone counts as none, and a tab
// in no folder above a folder that sits inside another is above the
// top-level folder holding it.
pub fn group_of(folders: &[Folder], spec: &TabSpec) -> Group {
    group_from(
        folders,
        spec.folder.as_deref(),
        spec.pinned,
        spec.above.as_deref(),
    )
}

// The same from a tab's three fields.
pub fn group_from(
    folders: &[Folder],
    folder: Option<&str>,
    pinned: bool,
    above: Option<&str>,
) -> Group {
    if pinned {
        return Group::Pinned;
    }
    if let Some(id) = folder.filter(|id| index_of(folders, id).is_some()) {
        return Group::In(id.to_string());
    }
    Group::Loose(loose_above(folders, above))
}

// The top-level folder a tab in no folder sits above: the one named, or
// the one holding it, or none when it is gone.
fn loose_above(folders: &[Folder], above: Option<&str>) -> Option<String> {
    let index = above.and_then(|id| index_of(folders, id))?;
    let top = *ancestry(folders, index).last().unwrap_or(&index);
    Some(folders[top].id.clone())
}

// The place of a group in the sidebar; one that is not there goes last.
pub fn rank_of(groups: &[Group], group: &Group) -> usize {
    groups
        .iter()
        .position(|g| g == group)
        .unwrap_or(groups.len())
}

// Puts a tab in a group, as dropping or moving it there would.
pub fn join(spec: &mut TabSpec, group: &Group) {
    match group {
        Group::Pinned => spec.pinned = true,
        Group::Loose(above) => {
            spec.pinned = false;
            spec.folder = None;
            spec.above = above.clone();
        }
        Group::In(id) => {
            spec.pinned = false;
            spec.folder = Some(id.clone());
            spec.above = None;
        }
    }
}

// The top level in sidebar order. Each tab's place comes from its group, so
// the tabs need not be arranged yet; within a group they keep their order.
pub fn top_level<T>(tabs: &[T], folders: &[Folder], spec: impl Fn(&T) -> &TabSpec) -> Vec<Top> {
    let of: Vec<Group> = tabs.iter().map(|t| group_of(folders, spec(t))).collect();
    top_of(&of, folders)
}

// The same from each tab's group, by the tab's place in `of`.
pub fn top_of(of: &[Group], folders: &[Folder]) -> Vec<Top> {
    let mut out = Vec::new();
    for slot in outline(folders) {
        match slot {
            Slot::Header(i) if parent(folders, i).is_none() => {
                out.push(Top::Folder(folders[i].id.clone()));
            }
            Slot::Tabs(group @ Group::Loose(_)) => {
                out.extend((0..of.len()).filter(|&i| of[i] == group).map(Top::Tab));
            }
            _ => {}
        }
    }
    out
}

// Lays the top level out as `order` says: the top-level folders in its
// order, each tab in no folder above the folder after it. Folders inside
// others keep their places. Arrange the tabs after.
pub fn set_top<T>(
    tabs: &mut [T],
    folders: &mut [Folder],
    order: &[Top],
    spec: impl Fn(&mut T) -> &mut TabSpec,
) {
    let wanted: Vec<&str> = order
        .iter()
        .filter_map(|top| match top {
            Top::Folder(id) => Some(id.as_str()),
            Top::Tab(_) => None,
        })
        .collect();
    let places: Vec<usize> = (0..folders.len())
        .filter(|&i| wanted.contains(&folders[i].id.as_str()))
        .collect();
    let mut moved: Vec<Folder> = wanted
        .iter()
        .filter_map(|id| index_of(folders, id).map(|i| folders[i].clone()))
        .collect();
    for (&place, folder) in places.iter().zip(moved.drain(..)) {
        folders[place] = folder;
    }
    let mut above = None;
    for top in order.iter().rev() {
        match top {
            Top::Folder(id) => above = Some(id.clone()),
            Top::Tab(i) => {
                if let Some(tab) = tabs.get_mut(*i) {
                    spec(tab).above = above.clone();
                }
            }
        }
    }
}

// Moves a folder, with everything in it, to `at`. A folder never goes
// inside itself or a folder inside it. Arrange the tabs after.
pub fn place_folder<T>(
    tabs: &mut [T],
    folders: &mut Vec<Folder>,
    id: &str,
    at: &FolderAt,
    spec: impl Fn(&mut T) -> &mut TabSpec + Copy,
) {
    let Some(from) = index_of(folders, id) else {
        return;
    };
    let target = match at {
        FolderAt::Top(_) => None,
        FolderAt::Before(other) | FolderAt::Into(other) => match index_of(folders, other) {
            Some(i) if !within(folders, i, from) => Some(i),
            _ => return,
        },
    };
    // Where it lands inside a folder, or at the top when the folder it
    // goes before is at the top itself.
    let (inside, before) = match (at, target) {
        (FolderAt::Into(_), Some(t)) => (Some(t), None),
        (FolderAt::Before(_), Some(t)) => (parent(folders, t), Some(t)),
        _ => (None, None),
    };
    if inside.is_none() {
        let mut order = top_now(tabs, folders, spec);
        order.retain(|top| *top != Top::Folder(id.to_string()));
        let at = match (at, before) {
            (FolderAt::Top(n), _) => (*n).min(order.len()),
            (_, Some(b)) => {
                let other = Top::Folder(folders[b].id.clone());
                order
                    .iter()
                    .position(|top| *top == other)
                    .unwrap_or(order.len())
            }
            _ => order.len(),
        };
        order.insert(at, Top::Folder(id.to_string()));
        folders[from].parent = None;
        set_top(tabs, folders, &order, spec);
        return;
    }
    // Into a folder: the top level closes up around where it was first.
    if parent(folders, from).is_none() {
        let mut order = top_now(tabs, folders, spec);
        order.retain(|top| *top != Top::Folder(id.to_string()));
        set_top(tabs, folders, &order, spec);
    }
    let mut folder = folders.remove(from);
    folder.parent = inside.map(|i| folders_id(folders, i, from));
    let at = match before {
        Some(b) => {
            let b = if b > from { b - 1 } else { b };
            b.min(folders.len())
        }
        None => folders.len(),
    };
    folders.insert(at, folder);
}

// The id of the folder that was at `index` before the one at `removed`
// came out of the list.
fn folders_id(folders: &[Folder], index: usize, removed: usize) -> String {
    let index = if index > removed { index - 1 } else { index };
    folders[index].id.clone()
}

fn top_now<T>(
    tabs: &mut [T],
    folders: &[Folder],
    spec: impl Fn(&mut T) -> &mut TabSpec,
) -> Vec<Top> {
    let of: Vec<Group> = tabs
        .iter_mut()
        .map(|t| group_of(folders, spec(t)))
        .collect();
    top_of(&of, folders)
}

// The folder environment dialog's text: one KEY=VALUE per line. Blank lines
// and lines starting with # are skipped, and quotes around a value go.
pub fn parse_env(text: &str) -> Result<BTreeMap<String, String>, String> {
    let mut env = BTreeMap::new();
    for (i, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let line = line.strip_prefix("export ").unwrap_or(line);
        let parsed = line.split_once('=').filter(|(key, _)| is_key(key.trim()));
        let Some((key, value)) = parsed else {
            return Err(format!(
                "Line {}: write KEY=VALUE, like CODEX_HOME=~/.codex-work",
                i + 1
            ));
        };
        let (key, value) = (key.trim(), unquote(value.trim()));
        // claude and codex would read a relative account from each tab's
        // folder, and kennel couldn't list its sessions in one place. Only
        // `~` and `~/` are expanded (expand_home), so `~other/x` is relative.
        let account = key == "CLAUDE_CONFIG_DIR" || key == "CODEX_HOME";
        let full = expand_home(value, Path::new("/")).has_root();
        if account && !value.is_empty() && !full {
            let rest = value.strip_prefix('~').unwrap_or(value);
            return Err(format!(
                "Line {}: {key} needs a full path, like ~/{rest}",
                i + 1
            ));
        }
        env.insert(key.to_string(), value.to_string());
    }
    Ok(env)
}

pub fn env_text(env: &BTreeMap<String, String>) -> String {
    env.iter().map(|(k, v)| format!("{k}={v}\n")).collect()
}

fn is_key(key: &str) -> bool {
    let mut chars = key.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn unquote(value: &str) -> &str {
    for quote in ['"', '\''] {
        if let Some(inner) = value
            .strip_prefix(quote)
            .and_then(|v| v.strip_suffix(quote))
        {
            return inner;
        }
    }
    value
}

fn expanded(env: BTreeMap<&String, &String>, home: &Path) -> Vec<(String, String)> {
    env.into_iter()
        .map(|(k, v)| {
            let value = expand_home(v, home).to_string_lossy().into_owned();
            (k.clone(), value)
        })
        .collect()
}

// Where a tab's variables come from: a folder, which is in one workspace
// (its top folder's), or loose in a workspace, by id, none for the first.
// A folder that is gone counts as loose in `space`, the tab's workspace.
// `chosen` is the account a tab picked for itself (TabSpec::chosen_account),
// which wins over its place's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place<'a> {
    pub folder: Option<&'a str>,
    pub space: Option<&'a str>,
    pub chosen: Option<(Provider, &'a Path)>,
}

impl<'a> Place<'a> {
    // Where the tab runs, with the account it picked, if it did. A custom
    // agent's account is its own business, so it never has one.
    pub fn of(spec: &'a TabSpec) -> Place<'a> {
        let chosen = (spec.chosen_account.as_deref())
            .filter(|_| spec.agent.is_none() && account_key(spec.provider).is_some())
            .map(|dir| (spec.provider, dir));
        Place {
            folder: spec.folder.as_deref(),
            space: spec.workspace.as_deref(),
            chosen,
        }
    }

    // In `folder`, or loose in the first workspace for none.
    pub fn at(folder: Option<&'a str>) -> Place<'a> {
        Place {
            folder,
            space: None,
            chosen: None,
        }
    }

    pub fn loose(space: Option<&'a str>) -> Place<'a> {
        Place {
            folder: None,
            space,
            chosen: None,
        }
    }

    // In a folder, or loose in a workspace, by id, with no account of its
    // own.
    pub fn in_space(folder: Option<&'a str>, space: Option<&'a str>) -> Place<'a> {
        Place {
            folder,
            space,
            chosen: None,
        }
    }

    // The same place without the tab's own pick: where the account would
    // come from if it followed its folder or workspace.
    pub fn followed(self) -> Place<'a> {
        Place {
            chosen: None,
            ..self
        }
    }

    // The workspace, by its place in the list, whose variables a tab here
    // starts from.
    pub fn space_index(&self, folders: &[Folder], spaces: &[Space]) -> usize {
        match self.folder.and_then(|id| index_of(folders, id)) {
            Some(f) => spaces::folder_space(spaces, folders, f),
            None => spaces::index_of(spaces, self.space),
        }
    }
}

// What a tab at `place` starts with on top of kennel's own environment:
// the account new tabs run on (`book`), its workspace's variables, then its
// folders', outermost first, then the account the tab picked for itself,
// each winning over the one before. An empty CLAUDE_CONFIG_DIR on a
// workspace or folder still means kennel's own account under another
// default.
pub fn env_at(
    book: &Book,
    folders: &[Folder],
    spaces: &[Space],
    place: Place,
    home: &Path,
) -> Vec<(String, String)> {
    let base = book.vars();
    let mut env: BTreeMap<&String, &String> = base.iter().map(|(k, v)| (k, v)).collect();
    if let Some(space) = spaces.get(place.space_index(folders, spaces)) {
        env.extend(space.env.iter());
    }
    if let Some(index) = place.folder.and_then(|id| index_of(folders, id)) {
        for i in ancestry(folders, index).into_iter().rev() {
            env.extend(folders[i].env.iter());
        }
    }
    let mut out = expanded(env, home);
    if let Some((provider, dir)) = place.chosen
        && let Some(key) = account_key(provider)
    {
        let value = expand_home(&dir.to_string_lossy(), home);
        out.retain(|(k, _)| k != key);
        out.push((key.to_string(), pick_value(provider, &value, home)));
        out.sort();
    }
    out
}

// What a tab's pick of `dir` sets its agent's variable to: empty for the
// default folder (~/.claude, ~/.codex) while kennel's own environment
// sets none, since claude keys its login to the variable's text and the
// folder written out would be another login. An empty value reaches the
// tab unset (launch::Roots).
fn pick_value(provider: Provider, dir: &Path, home: &Path) -> String {
    let default = Roots::home(home).dir(provider) == Some(dir);
    let set = (account_key(provider))
        .and_then(|key| std::env::var(key).ok())
        .is_some_and(|v| !v.is_empty());
    match default && !set {
        true => String::new(),
        false => dir.to_string_lossy().into_owned(),
    }
}

// Every claude and codex account kennel's tabs use: kennel's own, then the
// one new tabs run on, the ones workspaces point to, then the ones folders
// do, the ones tabs picked for themselves, and the added ones, each once.
// An added account is listed with kennel's own folder for the agent it has
// none for, so its sessions are read once.
pub fn accounts(
    book: &Book,
    folders: &[Folder],
    spaces: &[Space],
    tabs: &[&TabSpec],
    home: &Path,
) -> Vec<Roots> {
    let own = Roots::new(home, &[]);
    let mut out = vec![own.clone()];
    let mut add = |roots: Roots| {
        if !out.contains(&roots) {
            out.push(roots);
        }
    };
    if !book.new_tabs.is_empty() {
        add(Roots::new(
            home,
            &env_at(book, &[], &[], Place::at(None), home),
        ));
    }
    let places = (spaces.iter())
        .map(|s| Place::loose(Some(&s.id)))
        .chain(folders.iter().map(|f| Place::at(Some(&f.id))));
    for place in places {
        let env = env_at(book, folders, spaces, place, home);
        if !env.is_empty() {
            add(Roots::new(home, &env));
        }
    }
    // A relative account, from kennel's own environment or a hand-edited
    // tabs.json, is one per tab folder, as claude and codex read it there
    // (Roots::at).
    for tab in tabs {
        let place = Place::of(tab);
        let roots = Roots::new(home, &env_at(book, folders, spaces, place, home));
        if roots.claude.is_relative() || roots.codex.is_relative() {
            add(roots.at(&tab.cwd));
        } else if place.chosen.is_some() {
            add(roots);
        }
    }
    for added in &book.added {
        let mut roots = own.clone();
        if let Some(dir) = added.dir(Provider::Claude, home) {
            roots.claude = dir;
        }
        if let Some(dir) = added.dir(Provider::Codex, home) {
            roots.codex = dir;
        }
        add(roots);
    }
    out
}

// The name kennel's own account goes by, once a folder points an agent at
// another one.
pub const OWN_ACCOUNT: &str = "default";

// Which account a tab's agent runs on, named so it can be told from the
// others.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccountLabel {
    pub name: String,
    // kennel's own, the one tabs in no folder use.
    pub own: bool,
    // Where the agent keeps its sessions on it.
    pub dir: PathBuf,
}

// The variable that sends `provider` to another account.
pub fn account_key(provider: Provider) -> Option<&'static str> {
    match provider {
        Provider::Claude => Some("CLAUDE_CONFIG_DIR"),
        Provider::Codex => Some("CODEX_HOME"),
        Provider::Shell => None,
    }
}

// Whether a folder's variables send claude or codex to an account of their
// own, which is what a name typed for the folder's account names.
pub fn sets_account(env: &BTreeMap<String, String>) -> bool {
    [Provider::Claude, Provider::Codex]
        .into_iter()
        .filter_map(account_key)
        .any(|key| env.contains_key(key))
}

// Where a tab runs an agent, as AccountLabels keeps it: in a folder, by
// id, or loose in a workspace, by its place in the list.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Spot {
    Folder(String),
    Loose(usize),
}

// One agent's accounts under one set of workspaces and folders.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Accounts {
    // Where a tab runs the agent when nothing sets an account: the one new
    // tabs run on (accounts::Book), else kennel's own.
    own: PathBuf,
    // Every account a tab in some place runs the agent on, kennel's own
    // first, each with the one name it goes by, none of them alike.
    names: Vec<(PathBuf, String)>,
    // Where a tab in each place runs it.
    places: Vec<(Spot, PathBuf)>,
    provider: Provider,
}

impl Accounts {
    fn new(
        book: &Book,
        folders: &[Folder],
        spaces: &[Space],
        provider: Provider,
        home: &Path,
    ) -> Option<Accounts> {
        let key = account_key(provider)?;
        let dir_of = |place: Place| {
            Roots::new(home, &env_at(book, folders, spaces, place, home))
                .dir(provider)
                .map(Path::to_path_buf)
        };
        let kennels = Roots::new(home, &[]).dir(provider)?.to_path_buf();
        let own = Roots::new(home, &book.vars()).dir(provider)?.to_path_buf();
        // The first workspace is there even when the list is empty, as
        // every tab's place counts it so.
        let loose = (0..spaces.len().max(1)).map(|i| {
            let id = spaces.get(i).map(|s| s.id.as_str());
            (Spot::Loose(i), Place::loose(id))
        });
        let inside = (folders.iter()).map(|f| (Spot::Folder(f.id.clone()), Place::at(Some(&f.id))));
        let places: Vec<(Spot, PathBuf)> = loose
            .chain(inside)
            .filter_map(|(spot, place)| dir_of(place).map(|dir| (spot, dir)))
            .collect();
        // What names an account: a workspace or folder whose own
        // variables send the agent there, workspaces first, in switcher
        // order, then folders, in sidebar order.
        let setters: Vec<(Option<String>, &str, PathBuf)> = (spaces.iter())
            .filter(|s| s.env.contains_key(key))
            .filter_map(|s| {
                let dir = dir_of(Place::loose(Some(&s.id)))?;
                Some((typed(s.account.as_deref()), s.name.as_str(), dir))
            })
            .chain(
                (folders.iter())
                    .filter(|f| f.env.contains_key(key))
                    .filter_map(|f| {
                        let dir = dir_of(Place::at(Some(&f.id)))?;
                        Some((typed(f.account.as_deref()), f.name.as_str(), dir))
                    }),
            )
            .collect();
        // kennel's own and the one new tabs run on come first, then where
        // places send the agent, then the added accounts.
        let added = (book.added.iter()).filter_map(|a| a.dir(provider, home));
        let mut dirs = vec![kennels.clone()];
        for dir in std::iter::once(own.clone())
            .chain(places.iter().map(|(_, d)| d.clone()))
            .chain(added)
        {
            if !dirs.contains(&dir) {
                dirs.push(dir);
            }
        }
        let mut names: Vec<(PathBuf, String)> = Vec::new();
        for dir in dirs {
            let at = || setters.iter().filter(|(_, _, d)| *d == dir);
            // The name it was added under, then a name typed on any
            // workspace or folder that sends the agent here, else the first
            // one's own name. kennel's own is "default" while new tabs run
            // on it.
            let name = (book.named(provider, &dir, home))
                .map(|a| a.name.clone())
                .or_else(|| at().find_map(|(typed, _, _)| typed.clone()))
                .unwrap_or_else(|| {
                    if dir == kennels && dir == own {
                        OWN_ACCOUNT.to_string()
                    } else if dir == kennels {
                        accounts::folder_name(&dir, provider)
                    } else {
                        at().next().map_or_else(
                            || accounts::folder_name(&dir, provider),
                            |(_, name, _)| name.to_string(),
                        )
                    }
                });
            let name = unique(&names, name);
            names.push((dir, name));
        }
        Some(Accounts {
            own,
            names,
            places,
            provider,
        })
    }

    fn label(&self, dir: &Path, fallback: Option<&str>) -> AccountLabel {
        let name = match self.names.iter().find(|(d, _)| d == dir) {
            Some((_, name)) => name.clone(),
            None => unique(
                &self.names,
                fallback.map_or_else(|| accounts::folder_name(dir, self.provider), str::to_string),
            ),
        };
        AccountLabel {
            name,
            own: dir == self.own,
            dir: dir.to_path_buf(),
        }
    }
}

fn typed(name: Option<&str>) -> Option<String> {
    name.map(str::trim)
        .filter(|n| !n.is_empty())
        .map(str::to_string)
}

// `name`, with a number after it when another account goes by it already,
// so two folders named "work", or one named "default", still read apart.
fn unique(names: &[(PathBuf, String)], name: String) -> String {
    let taken = |n: &str| {
        names
            .iter()
            .any(|(_, m)| m.to_lowercase() == n.to_lowercase())
    };
    if !taken(&name) {
        return name;
    }
    (2..)
        .map(|i| format!("{name} {i}"))
        .find(|n| !taken(n))
        .unwrap_or(name)
}

// Every account claude and codex run on for one set of workspaces and
// folders, and where each place's tabs run them: the sidebar draws its rows
// many times a second while something moves, and working a label out looks
// at every folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccountLabels {
    claude: Option<Accounts>,
    codex: Option<Accounts>,
    // The workspaces' ids, for finding a loose place's.
    spaces: Vec<String>,
    // For a tab's own pick written with ~.
    home: PathBuf,
}

impl AccountLabels {
    pub fn new(book: &Book, folders: &[Folder], spaces: &[Space], home: &Path) -> AccountLabels {
        AccountLabels {
            claude: Accounts::new(book, folders, spaces, Provider::Claude, home),
            codex: Accounts::new(book, folders, spaces, Provider::Codex, home),
            spaces: spaces.iter().map(|s| s.id.clone()).collect(),
            home: home.to_path_buf(),
        }
    }

    fn of(&self, provider: Provider) -> Option<&Accounts> {
        match provider {
            Provider::Claude => self.claude.as_ref(),
            Provider::Codex => self.codex.as_ref(),
            Provider::Shell => None,
        }
    }

    // Where the agent runs when nothing sets an account: the one new tabs
    // run on, else kennel's own.
    pub fn own(&self, provider: Provider) -> Option<&Path> {
        self.of(provider).map(|a| a.own.as_path())
    }

    // Where a tab of `provider` at `place` runs it now: the account it
    // picked, else its place's; a folder that is gone counts as loose in
    // the place's workspace.
    pub fn dir(&self, place: Place, provider: Provider) -> Option<PathBuf> {
        let accounts = self.of(provider)?;
        if let Some((p, dir)) = place.chosen
            && p == provider
        {
            return Some(expand_home(&dir.to_string_lossy(), &self.home));
        }
        let find = |spot: &Spot| {
            (accounts.places.iter())
                .find(|(s, _)| s == spot)
                .map(|(_, dir)| dir)
        };
        let folder = place
            .folder
            .and_then(|id| find(&Spot::Folder(id.to_string())));
        let space = (place.space)
            .and_then(|id| self.spaces.iter().position(|s| s == id))
            .unwrap_or(0);
        let dir = folder.or_else(|| find(&Spot::Loose(space)));
        Some(dir.unwrap_or(&accounts.own).clone())
    }

    // Whether the workspaces and folders give the agent more than one
    // account, when the labels have something to tell apart.
    pub fn several(&self, provider: Provider) -> bool {
        self.of(provider).is_some_and(|a| a.names.len() > 1)
    }

    // The account at `dir`, named as the workspaces and folders name it.
    // One nothing sends the agent to any more, which a tab started there
    // before still runs on, goes by `fallback`, else by its folder's name.
    pub fn label(
        &self,
        provider: Provider,
        dir: &Path,
        fallback: Option<&str>,
    ) -> Option<AccountLabel> {
        Some(self.of(provider)?.label(dir, fallback))
    }

    // The account a tab of `provider` started at `place` now runs on, or
    // None while there is only one.
    pub fn get(&self, place: Place, provider: Provider) -> Option<AccountLabel> {
        if !self.several(provider) {
            return None;
        }
        let dir = self.dir(place, provider)?;
        self.label(provider, &dir, None)
    }

    // Every account's name and where it keeps sessions, for agents with
    // more than one.
    pub fn names(&self) -> Vec<(String, PathBuf)> {
        [&self.claude, &self.codex]
            .into_iter()
            .flatten()
            .filter(|a| a.names.len() > 1)
            .flat_map(|a| {
                a.names
                    .iter()
                    .map(|(dir, name)| (name.clone(), dir.clone()))
            })
            .collect()
    }

    // The name the account at `dir` goes by for `provider`, if anything
    // sends the agent there.
    pub fn name_of(&self, provider: Provider, dir: &Path) -> Option<&str> {
        let accounts = self.of(provider)?;
        (accounts.names.iter())
            .find(|(d, _)| d == dir)
            .map(|(_, name)| name.as_str())
    }
}

// The account a tab of `provider` at `place` runs on, or None while every
// workspace and folder leaves that agent on kennel's own, when there is
// nothing to tell apart (AccountLabels::get).
pub fn account_label(
    book: &Book,
    folders: &[Folder],
    spaces: &[Space],
    place: Place,
    provider: Provider,
    home: &Path,
) -> Option<AccountLabel> {
    AccountLabels::new(book, folders, spaces, home).get(place, provider)
}

// The place of a tab's group in the sidebar, top to bottom (see outline).
pub fn group(folders: &[Folder], spec: &TabSpec) -> usize {
    rank_of(&groups(folders), &group_of(folders, spec))
}

// Puts the tabs in sidebar order, keeping their order within each group,
// forgets folder ids that name no folder, and says which top-level folder a
// tab in no folder sits above. Returns where the tab at `active` ended up.
pub fn arrange<T>(
    tabs: &mut Vec<T>,
    folders: &[Folder],
    active: usize,
    spec: impl Fn(&mut T) -> &mut TabSpec,
) -> usize {
    let groups = groups(folders);
    let mut keyed: Vec<(usize, usize, T)> = tabs
        .drain(..)
        .enumerate()
        .map(|(i, mut tab)| {
            let s = spec(&mut tab);
            if s.folder
                .as_deref()
                .is_some_and(|id| index_of(folders, id).is_none())
            {
                s.folder = None;
            }
            // A pinned tab keeps where it goes back to when unpinned.
            s.above = match s.folder {
                Some(_) => None,
                None => loose_above(folders, s.above.as_deref()),
            };
            (rank_of(&groups, &group_of(folders, s)), i, tab)
        })
        .collect();
    keyed.sort_by_key(|&(rank, i, _)| (rank, i));
    let mut moved = 0;
    for (place, (_, i, tab)) in keyed.into_iter().enumerate() {
        if i == active {
            moved = place;
        }
        tabs.push(tab);
    }
    moved
}

// Moves the tab at `index` one place up or down the sidebar. At the edge of
// its group it changes group instead of place: going down past a folder's
// last tab makes it the first tab of the next group, which can be an empty
// folder or the place between two folders, and going up works the same
// way. Returns the tab's new index, or None when it is already at the very
// top or bottom. Pinned tabs only move among themselves, and moving never
// pins a tab: that takes pinning it.
pub fn step<T>(
    tabs: &mut [T],
    folders: &[Folder],
    index: usize,
    down: bool,
    spec: impl Fn(&mut T) -> &mut TabSpec,
) -> Option<usize> {
    let groups = groups(folders);
    let group_at =
        |tabs: &mut [T], i: usize| rank_of(&groups, &group_of(folders, spec(&mut tabs[i])));
    let mine = group_at(tabs, index);
    let neighbor = if down {
        Some(index + 1).filter(|&i| i < tabs.len())
    } else {
        index.checked_sub(1)
    };
    if let Some(neighbor) = neighbor
        && group_at(tabs, neighbor) == mine
    {
        tabs.swap(index, neighbor);
        return Some(neighbor);
    }
    if mine == 0 {
        return None;
    }
    let next = if down { mine + 1 } else { mine - 1 };
    if next == 0 || next >= groups.len() {
        return None;
    }
    join(spec(&mut tabs[index]), &groups[next]);
    Some(index)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accounts::Book;
    use crate::provider::Provider;

    // A tab in `folder` where no workspace sets anything: its folders'
    // variables alone.
    fn env_of(folders: &[Folder], folder: Option<&str>, home: &Path) -> Vec<(String, String)> {
        env_at(&Book::default(), folders, &[], Place::at(folder), home)
    }

    fn tab(name: &str, folder: Option<&str>) -> TabSpec {
        TabSpec {
            name: Some(name.into()),
            cwd: "/".into(),
            provider: Provider::Shell,
            session: None,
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
            chosen_account: None,
            resume: None,
        }
    }

    fn folder(id: &str) -> Folder {
        Folder {
            id: id.into(),
            ..Folder::new(id)
        }
    }

    #[test]
    fn env_lines_parse_and_expand() {
        let text = "\n# work account\nCLAUDE_CONFIG_DIR=~/.claude-work\n\
            export CODEX_HOME=\"~/.codex-work\"\n  EMPTY=  \nA=b=c\n";
        let env = parse_env(text).unwrap();
        assert_eq!(
            env_text(&env),
            "A=b=c\nCLAUDE_CONFIG_DIR=~/.claude-work\nCODEX_HOME=~/.codex-work\nEMPTY=\n"
        );
        assert_eq!(parse_env(&env_text(&env)).unwrap(), env);
        assert!(
            parse_env("ok=1\nnot a var")
                .unwrap_err()
                .starts_with("Line 2:")
        );
        assert!(parse_env("1X=y").is_err());
        assert!(parse_env("=y").is_err());
        assert_eq!(
            parse_env("A=b\nCODEX_HOME=.codex-local").unwrap_err(),
            "Line 2: CODEX_HOME needs a full path, like ~/.codex-local"
        );
        assert_eq!(
            parse_env("CODEX_HOME=~other/.codex").unwrap_err(),
            "Line 1: CODEX_HOME needs a full path, like ~/other/.codex"
        );
        assert!(parse_env("CLAUDE_CONFIG_DIR=/srv/claude\nOTHER=rel").is_ok());
        assert!(parse_env("CODEX_HOME=~").is_ok());

        let mut work = folder("work");
        work.env = env;
        let folders = [work, folder("plain")];
        let home = Path::new("/home/me");
        let vars = env_of(&folders, Some("work"), home);
        let work = home.join(".claude-work").display().to_string();
        assert!(vars.contains(&("CLAUDE_CONFIG_DIR".into(), work)));
        assert!(vars.contains(&("A".into(), "b=c".into())));
        assert!(env_of(&folders, Some("plain"), home).is_empty());
        assert!(env_of(&folders, None, home).is_empty());

        // A second folder on the same account adds no account.
        let mut again = folders[0].clone();
        again.id = "again".into();
        let folders = [folders[0].clone(), again, folders[1].clone()];
        let accounts = accounts(&Book::default(), &folders, &[], &[], home);
        assert_eq!(accounts.len(), 2);
        assert_eq!(accounts[1].claude, Path::new("/home/me/.claude-work"));
        assert_eq!(accounts[1].codex, Path::new("/home/me/.codex-work"));
    }

    #[test]
    fn a_relative_account_is_one_per_tab_folder() {
        // As a tabs.json edited by hand can have it; the dialog refuses one.
        let mut local = folder("local");
        local.env.insert("CODEX_HOME".into(), ".codex-local".into());
        local
            .env
            .insert("CLAUDE_CONFIG_DIR".into(), "/srv/claude".into());
        let home = Path::new("/home/me");
        let mut a = tab("a", Some("local"));
        a.cwd = "/p/a".into();
        let mut b = tab("b", Some("local"));
        b.cwd = "/p/b".into();
        let again = a.clone();
        let accounts = accounts(&Book::default(), &[local], &[], &[&a, &b, &again], home);
        let codex: Vec<&Path> = accounts.iter().map(|r| r.codex.as_path()).collect();
        assert!(codex.contains(&Path::new("/p/a/.codex-local")));
        assert!(codex.contains(&Path::new("/p/b/.codex-local")));
        assert_eq!(accounts.len(), 4, "{codex:?}");
        assert!(
            accounts
                .iter()
                .skip(2)
                .all(|r| r.claude == Path::new("/srv/claude"))
        );
    }

    fn layout(tabs: &[TabSpec]) -> Vec<String> {
        tabs.iter()
            .map(|t| {
                let name = t.name.clone().unwrap();
                match &t.folder {
                    Some(f) => format!("{f}/{name}"),
                    None => name,
                }
            })
            .collect()
    }

    #[test]
    fn arrange_groups_tabs_and_follows_the_active_one() {
        let folders = [folder("work"), folder("fun")];
        let mut tabs = vec![
            tab("a", None),
            tab("b", Some("fun")),
            tab("c", Some("work")),
            tab("d", Some("gone")),
            tab("e", Some("fun")),
        ];
        let active = arrange(&mut tabs, &folders, 1, |t| t);
        assert_eq!(layout(&tabs), ["work/c", "fun/b", "fun/e", "a", "d"]);
        assert_eq!(active, 1);
    }

    #[test]
    fn stepping_crosses_into_the_next_group_at_the_edge() {
        let folders = [folder("work"), folder("empty")];
        let mut tabs = vec![
            tab("a", Some("work")),
            tab("b", Some("work")),
            tab("c", None),
        ];
        assert_eq!(step(&mut tabs, &folders, 0, true, |t| t), Some(1));
        assert_eq!(layout(&tabs), ["work/b", "work/a", "c"]);
        // Out of work, it sits between the two folders first.
        assert_eq!(step(&mut tabs, &folders, 1, true, |t| t), Some(1));
        assert_eq!(layout(&tabs), ["work/b", "a", "c"]);
        assert_eq!(tabs[1].above.as_deref(), Some("empty"));
        assert_eq!(step(&mut tabs, &folders, 1, true, |t| t), Some(1));
        assert_eq!(layout(&tabs), ["work/b", "empty/a", "c"]);
        assert_eq!(step(&mut tabs, &folders, 1, true, |t| t), Some(1));
        assert_eq!(layout(&tabs), ["work/b", "a", "c"]);
        assert_eq!(tabs[1].above, None);
        assert_eq!(step(&mut tabs, &folders, 2, true, |t| t), None);
        // Up out of the first folder: above it, the first row under the pins.
        assert_eq!(step(&mut tabs, &folders, 0, false, |t| t), Some(0));
        assert_eq!(layout(&tabs), ["b", "a", "c"]);
        assert_eq!(tabs[0].above.as_deref(), Some("work"));
        assert_eq!(step(&mut tabs, &folders, 0, false, |t| t), None);
    }

    fn pinned(name: &str, folder: Option<&str>) -> TabSpec {
        TabSpec {
            pinned: true,
            ..tab(name, folder)
        }
    }

    #[test]
    fn pinned_tabs_come_first_and_keep_their_folder() {
        let folders = [folder("work")];
        let mut tabs = vec![
            tab("a", Some("work")),
            pinned("p", Some("work")),
            tab("b", None),
            pinned("q", None),
        ];
        let active = arrange(&mut tabs, &folders, 2, |t| t);
        assert_eq!(layout(&tabs), ["work/p", "q", "work/a", "b"]);
        assert!(tabs[0].pinned && tabs[1].pinned);
        assert_eq!(active, 3);
    }

    #[test]
    fn pinned_tabs_move_among_themselves_only() {
        let folders = [folder("work")];
        let mut tabs = vec![
            pinned("p", None),
            pinned("q", Some("work")),
            tab("a", Some("work")),
        ];
        assert_eq!(step(&mut tabs, &folders, 0, true, |t| t), Some(1));
        assert_eq!(layout(&tabs), ["work/q", "p", "work/a"]);
        // At the pinned group's edge they stay put, and so does the first
        // tab under it, once it is out above its folder: moving up never
        // pins it.
        assert_eq!(step(&mut tabs, &folders, 1, true, |t| t), None);
        assert_eq!(step(&mut tabs, &folders, 0, false, |t| t), None);
        assert_eq!(step(&mut tabs, &folders, 2, false, |t| t), Some(2));
        assert_eq!(step(&mut tabs, &folders, 2, false, |t| t), None);
        assert_eq!(layout(&tabs), ["work/q", "p", "a"]);
        assert!(!tabs[2].pinned);
        assert_eq!(tabs[2].above.as_deref(), Some("work"));
    }

    #[test]
    fn the_first_tab_can_still_climb_into_an_empty_folder() {
        let folders = [folder("empty")];
        let mut tabs = vec![tab("a", None)];
        assert_eq!(step(&mut tabs, &folders, 0, false, |t| t), Some(0));
        assert_eq!(layout(&tabs), ["empty/a"]);
        assert_eq!(step(&mut tabs, &folders, 0, false, |t| t), Some(0));
        assert_eq!(layout(&tabs), ["a"]);
        assert_eq!(tabs[0].above.as_deref(), Some("empty"));
        assert_eq!(step(&mut tabs, &folders, 0, false, |t| t), None);
    }

    fn loose_above(name: &str, above: &str) -> TabSpec {
        TabSpec {
            above: Some(above.into()),
            ..tab(name, None)
        }
    }

    fn inside(id: &str, parent: &str) -> Folder {
        Folder {
            parent: Some(parent.into()),
            ..folder(id)
        }
    }

    // The outline as text: headers indented by depth, then each group.
    fn sketch(folders: &[Folder]) -> Vec<String> {
        outline(folders)
            .into_iter()
            .map(|slot| match slot {
                Slot::Header(i) => format!("{}[{}]", "  ".repeat(depth(folders, i)), folders[i].id),
                Slot::Tabs(Group::Pinned) => "pinned".into(),
                Slot::Tabs(Group::Loose(None)) => "loose".into(),
                Slot::Tabs(Group::Loose(Some(f))) => format!("loose above {f}"),
                Slot::Tabs(Group::In(f)) => format!("in {f}"),
            })
            .collect()
    }

    #[test]
    fn tabs_in_no_folder_can_sit_between_folders() {
        let folders = [folder("work"), folder("fun")];
        let mut tabs = vec![
            tab("end", None),
            tab("b", Some("fun")),
            loose_above("first", "work"),
            tab("c", Some("work")),
            loose_above("middle", "fun"),
            loose_above("gone", "nowhere"),
        ];
        let active = arrange(&mut tabs, &folders, 0, |t| t);
        assert_eq!(
            layout(&tabs),
            ["first", "work/c", "middle", "fun/b", "end", "gone"]
        );
        assert_eq!(active, 4);
        // A folder that is gone puts its tabs after every folder, as before.
        assert_eq!(tabs[5].above, None);
        let top = top_level(&tabs, &folders, |t| t);
        assert_eq!(
            top,
            [
                Top::Tab(0),
                Top::Folder("work".into()),
                Top::Tab(2),
                Top::Folder("fun".into()),
                Top::Tab(4),
                Top::Tab(5),
            ]
        );
    }

    #[test]
    fn folders_inside_folders_show_their_tabs_then_their_folders() {
        let folders = [
            inside("api", "work"),
            folder("work"),
            inside("db", "api"),
            folder("fun"),
            inside("web", "work"),
        ];
        assert_eq!(
            sketch(&folders),
            [
                "pinned",
                "loose above work",
                "[work]",
                "in work",
                "  [api]",
                "in api",
                "    [db]",
                "in db",
                "  [web]",
                "in web",
                "loose above fun",
                "[fun]",
                "in fun",
                "loose",
            ]
        );
        let mut tabs = vec![
            tab("x", Some("db")),
            tab("y", Some("work")),
            tab("z", Some("web")),
            loose_above("w", "api"),
            tab("v", Some("api")),
        ];
        arrange(&mut tabs, &folders, 0, |t| t);
        assert_eq!(layout(&tabs), ["w", "work/y", "api/v", "db/x", "web/z"]);
        // Above a folder inside another means above the top-level one.
        assert_eq!(tabs[0].above.as_deref(), Some("work"));
        assert_eq!(depth(&folders, 2), 2);
        assert!(within(&folders, 2, 1) && !within(&folders, 1, 2));
    }

    #[test]
    fn a_loop_of_parents_puts_its_folders_at_the_top() {
        let mut folders = vec![
            inside("a", "b"),
            inside("b", "c"),
            inside("c", "b"),
            inside("d", "gone"),
        ];
        assert_eq!(
            (0..4).map(|i| parent(&folders, i)).collect::<Vec<_>>(),
            [None, None, None, None]
        );
        // Every folder still shows, once.
        let headers = outline(&folders)
            .iter()
            .filter(|s| matches!(s, Slot::Header(_)))
            .count();
        assert_eq!(headers, 4);
        tidy(&mut folders);
        assert!(folders.iter().all(|f| f.parent.is_none()));
        let mut folders = vec![folder("top"), inside("kept", "top")];
        tidy(&mut folders);
        assert_eq!(folders[1].parent.as_deref(), Some("top"));
    }

    #[test]
    fn a_folder_inside_another_starts_from_its_environment() {
        let mut work = folder("work");
        work.env = parse_env("CLAUDE_CONFIG_DIR=~/.claude-work\nA=outer").unwrap();
        let mut api = inside("api", "work");
        api.env = parse_env("A=inner").unwrap();
        let folders = [work, api, inside("plain", "api")];
        let home = Path::new("/home/me");
        let vars = env_of(&folders, Some("plain"), home);
        let work = home.join(".claude-work").display().to_string();
        assert!(vars.contains(&("CLAUDE_CONFIG_DIR".into(), work)));
        assert!(vars.contains(&("A".into(), "inner".into())));
        assert_eq!(env_of(&folders, Some("work"), home).len(), 2);
        // One account, however many folders lead to it.
        assert_eq!(
            accounts(&Book::default(), &folders, &[], &[], home).len(),
            2
        );
    }

    fn space(name: &str, env: &str) -> Space {
        Space {
            id: name.to_lowercase(),
            env: parse_env(env).unwrap(),
            ..Space::new(name)
        }
    }

    fn in_space(id: &str, space: &str) -> Folder {
        Folder {
            workspace: Some(space.into()),
            ..folder(id)
        }
    }

    #[test]
    fn a_workspaces_variables_reach_its_loose_tabs_and_its_folders_tabs() {
        let home = Path::new("/home/me");
        let spaces = [
            space("Main", ""),
            space("Work", "CLAUDE_CONFIG_DIR=~/.claude-work\nA=space"),
        ];
        let mut api = in_space("api", "work");
        api.env = parse_env("A=folder").unwrap();
        let mut back = in_space("back", "work");
        back.env = parse_env("CLAUDE_CONFIG_DIR=").unwrap();
        let folders = [api, inside("deep", "api"), back, folder("home")];
        let env = |place| env_at(&Book::default(), &folders, &spaces, place, home);
        let get = |place, key: &str| {
            env(place)
                .into_iter()
                .find(|(k, _)| k == key)
                .map(|(_, v)| v)
        };
        let work = Some(home.join(".claude-work").display().to_string());
        // Loose in Work, in a folder of Work, and in a folder inside that.
        assert_eq!(get(Place::loose(Some("work")), "CLAUDE_CONFIG_DIR"), work);
        assert_eq!(get(Place::at(Some("api")), "CLAUDE_CONFIG_DIR"), work);
        assert_eq!(get(Place::at(Some("deep")), "CLAUDE_CONFIG_DIR"), work);
        // A folder's own win over its workspace's, an empty one too.
        assert_eq!(get(Place::at(Some("deep")), "A").as_deref(), Some("folder"));
        assert_eq!(
            get(Place::loose(Some("work")), "A").as_deref(),
            Some("space")
        );
        assert_eq!(
            get(Place::at(Some("back")), "CLAUDE_CONFIG_DIR").as_deref(),
            Some("")
        );
        assert_eq!(
            Roots::new(home, &env(Place::at(Some("back")))).claude,
            Roots::new(home, &[]).claude
        );
        // Main and its folders have nothing; a folder that is gone is loose
        // in the tab's workspace.
        assert!(env(Place::loose(None)).is_empty());
        assert!(env(Place::at(Some("home"))).is_empty());
        let gone = Place::in_space(Some("gone"), Some("work"));
        assert_eq!(get(gone, "CLAUDE_CONFIG_DIR"), work);
    }

    #[test]
    fn accounts_list_each_workspaces_once_after_kennels_own() {
        let home = Path::new("/home/me");
        let spaces = [
            space("Main", ""),
            space("Work", "CLAUDE_CONFIG_DIR=~/.claude-work"),
            space("Also", "CLAUDE_CONFIG_DIR=~/.claude-work"),
        ];
        let mut codex = folder("codex");
        codex.env = parse_env("CODEX_HOME=~/.codex-x").unwrap();
        let folders = [in_space("w", "work"), codex];
        let list = accounts(&Book::default(), &folders, &spaces, &[], home);
        let claude: Vec<&Path> = list.iter().map(|r| r.claude.as_path()).collect();
        assert_eq!(list[0], Roots::new(home, &[]));
        assert_eq!(list.len(), 3, "{list:?}");
        assert_eq!(claude[1], Path::new("/home/me/.claude-work"));
        assert_eq!(list[2].codex, Path::new("/home/me/.codex-x"));
        // A tab loose in Work reads Work's account.
        let mut tab = tab("t", None);
        tab.workspace = Some("work".into());
        tab.provider = Provider::Claude;
        let labels = AccountLabels::new(&Book::default(), &folders, &spaces, home);
        assert_eq!(
            labels.dir(Place::of(&tab), Provider::Claude),
            Some(PathBuf::from("/home/me/.claude-work"))
        );
    }

    #[test]
    fn an_account_is_named_by_a_typed_name_then_its_workspace_then_its_folder() {
        let home = Path::new("/home/me");
        let mut spaces = [
            space("Main", ""),
            space("Work", "CLAUDE_CONFIG_DIR=~/.claude-work"),
        ];
        let mut f = folder("f");
        f.name = "acme".into();
        f.env = parse_env("CLAUDE_CONFIG_DIR=~/.claude-work").unwrap();
        let mut folders = vec![f];
        let name = |folders: &[Folder], spaces: &[Space], place| {
            account_label(
                &Book::default(),
                folders,
                spaces,
                place,
                Provider::Claude,
                home,
            )
            .unwrap()
            .name
        };
        // The workspace's name before the folder's.
        assert_eq!(name(&folders, &spaces, Place::at(Some("f"))), "Work");
        assert_eq!(name(&folders, &spaces, Place::loose(Some("work"))), "Work");
        // A name typed on the folder beats the workspace's own name.
        folders[0].account = Some("acme co".into());
        assert_eq!(
            name(&folders, &spaces, Place::loose(Some("work"))),
            "acme co"
        );
        // One typed on the workspace beats both.
        spaces[1].account = Some("job".into());
        assert_eq!(name(&folders, &spaces, Place::at(Some("f"))), "job");
        // Two accounts never read alike: a workspace named like kennel's own.
        let spaces = [
            space("Main", ""),
            space("default", "CLAUDE_CONFIG_DIR=/srv/a"),
        ];
        assert_eq!(name(&[], &spaces, Place::loose(None)), OWN_ACCOUNT);
        assert_eq!(
            name(&[], &spaces, Place::loose(Some("default"))),
            "default 2"
        );
        // A workspace that sets only claude's account leaves codex alone.
        let labels = AccountLabels::new(&Book::default(), &[], &spaces, home);
        assert!(labels.several(Provider::Claude) && !labels.several(Provider::Codex));
        assert_eq!(
            labels.name_of(Provider::Claude, Path::new("/srv/a")),
            Some("default 2")
        );
    }

    #[test]
    fn one_account_needs_no_label() {
        let home = Path::new("/home/me");
        let mut notes = folder("notes");
        notes.env = parse_env("A=b").unwrap();
        let folders = [notes, folder("plain")];
        for id in [None, Some("notes"), Some("plain")] {
            assert_eq!(
                account_label(
                    &Book::default(),
                    &folders,
                    &[],
                    Place::at(id),
                    Provider::Claude,
                    home
                ),
                None
            );
        }
        let labels = AccountLabels::new(&Book::default(), &folders, &[], home);
        assert!(!labels.several(Provider::Claude) && !labels.several(Provider::Codex));
        assert!(labels.names().is_empty());
    }

    #[test]
    fn a_folder_that_sets_an_account_names_it() {
        let home = Path::new("/home/me");
        let mut work = folder("work");
        work.env = parse_env("CLAUDE_CONFIG_DIR=/srv/claude-work").unwrap();
        let folders = [work, inside("api", "work"), folder("plain")];
        let label = |id, provider| {
            account_label(
                &Book::default(),
                &folders,
                &[],
                Place::at(id),
                provider,
                home,
            )
        };
        let work = label(Some("work"), Provider::Claude).unwrap();
        assert_eq!((work.name.as_str(), work.own), ("work", false));
        assert_eq!(work.dir, Path::new("/srv/claude-work"));
        // A folder inside it is on the same account, named for the one
        // that sets it.
        assert_eq!(label(Some("api"), Provider::Claude), Some(work));
        // Everywhere else claude is on kennel's own, which now says so.
        let own = label(Some("plain"), Provider::Claude).unwrap();
        assert_eq!((own.name.as_str(), own.own), (OWN_ACCOUNT, true));
        assert_eq!(label(None, Provider::Claude), Some(own));
        // codex has one account still, and a shell none.
        assert_eq!(label(Some("work"), Provider::Codex), None);
        assert_eq!(label(Some("work"), Provider::Shell), None);
        let labels = AccountLabels::new(&Book::default(), &folders, &[], home);
        assert_eq!(
            labels
                .get(Place::at(Some("api")), Provider::Claude)
                .unwrap()
                .name,
            "work"
        );
        assert_eq!(labels.get(Place::at(Some("api")), Provider::Codex), None);
    }

    #[test]
    fn a_name_set_on_a_folder_goes_with_its_account() {
        let home = Path::new("/home/me");
        let mut acme = folder("acme-api");
        acme.env = parse_env("CODEX_HOME=~/.codex-acme").unwrap();
        let mut web = folder("acme-web");
        web.env = parse_env("CODEX_HOME=~/.codex-acme").unwrap();
        web.account = Some("  acme  ".into());
        // Pointing at kennel's own account by hand, with a name for it.
        let mut mine = folder("mine");
        mine.env = parse_env("CODEX_HOME=~/.codex").unwrap();
        mine.account = Some("personal".into());
        let blank = Folder {
            account: Some(" ".into()),
            ..folder("blank")
        };
        let folders = [acme, web, mine, blank];
        let name = |id| {
            account_label(
                &Book::default(),
                &folders,
                &[],
                Place::at(id),
                Provider::Codex,
                home,
            )
            .unwrap()
            .name
        };
        // The same account reads the same in both folders.
        assert_eq!(name(Some("acme-api")), "acme");
        assert_eq!(name(Some("acme-web")), "acme");
        // kennel's own takes the name a folder that sets it gives,
        // everywhere it is used; a blank name is no name.
        assert_eq!(name(Some("mine")), "personal");
        assert_eq!(name(None), "personal");
        assert_eq!(name(Some("blank")), "personal");
        let folders = [folders[0].clone(), folders[3].clone()];
        let name = |id| {
            account_label(
                &Book::default(),
                &folders,
                &[],
                Place::at(id),
                Provider::Codex,
                home,
            )
            .unwrap()
            .name
        };
        assert_eq!(name(None), OWN_ACCOUNT);
        assert_eq!(name(Some("blank")), OWN_ACCOUNT);
    }

    #[test]
    fn a_folder_from_before_account_names_loads_and_saves_without_one() {
        let old = r#"{"id":"w","name":"work","env":{"CODEX_HOME":"~/.codex-work"}}"#;
        let folder: Folder = serde_json::from_str(old).unwrap();
        assert_eq!(folder.account, None);
        assert!(!serde_json::to_string(&folder).unwrap().contains("account"));
        let named = Folder {
            account: Some("work".into()),
            ..folder
        };
        let back: Folder = serde_json::from_str(&serde_json::to_string(&named).unwrap()).unwrap();
        assert_eq!(back, named);
    }

    #[test]
    fn two_accounts_never_go_by_one_name() {
        let home = Path::new("/home/me");
        let mut a = folder("a");
        a.name = "work".into();
        a.env = parse_env("CLAUDE_CONFIG_DIR=/srv/a").unwrap();
        let mut b = folder("b");
        b.name = "Work".into();
        b.env = parse_env("CLAUDE_CONFIG_DIR=/srv/b").unwrap();
        // Named like kennel's own, and pointing elsewhere.
        let mut c = folder("c");
        c.name = "default".into();
        c.env = parse_env("CLAUDE_CONFIG_DIR=/srv/c").unwrap();
        let folders = [a, b, c];
        let name = |id| {
            account_label(
                &Book::default(),
                &folders,
                &[],
                Place::at(id),
                Provider::Claude,
                home,
            )
            .unwrap()
            .name
        };
        assert_eq!(name(None), OWN_ACCOUNT);
        assert_eq!(name(Some("a")), "work");
        assert_eq!(name(Some("b")), "Work 2");
        assert_eq!(name(Some("c")), "default 2");
        let labels = AccountLabels::new(&Book::default(), &folders, &[], home);
        let names: Vec<String> = labels.names().into_iter().map(|(n, _)| n).collect();
        assert_eq!(names, ["default", "work", "Work 2", "default 2"]);
    }

    #[test]
    fn an_account_no_folder_names_any_more_keeps_a_name() {
        let home = Path::new("/home/me");
        let mut work = folder("work");
        work.env = parse_env("CLAUDE_CONFIG_DIR=/srv/claude-work").unwrap();
        let labels = AccountLabels::new(&Book::default(), &[work], &[], home);
        let gone = Path::new("/srv/.claude-old");
        let label = |fallback| labels.label(Provider::Claude, gone, fallback).unwrap();
        assert_eq!(label(Some("old")).name, "old");
        // Its folder without the agent's prefix.
        assert_eq!(label(None).name, "old");
        assert!(!label(None).own);
        // Still not alike any name the folders give.
        assert_eq!(label(Some("work")).name, "work 2");
        // A folder that is gone runs on kennel's own.
        assert_eq!(
            labels
                .dir(Place::at(Some("gone")), Provider::Claude)
                .as_deref(),
            labels.own(Provider::Claude)
        );
    }

    #[test]
    fn only_a_folder_that_sets_an_account_can_name_one() {
        assert!(!sets_account(&parse_env("A=b").unwrap()));
        assert!(sets_account(
            &parse_env("CODEX_HOME=~/.codex-work").unwrap()
        ));
        assert!(sets_account(
            &parse_env("CLAUDE_CONFIG_DIR=/srv/c").unwrap()
        ));
    }

    fn moved(folders: &mut Vec<Folder>, tabs: &mut Vec<TabSpec>, id: &str, at: FolderAt) {
        place_folder(tabs, folders, id, &at, |t| t);
        arrange(tabs, folders, 0, |t| t);
    }

    fn tree(folders: &[Folder], tabs: &[TabSpec]) -> Vec<String> {
        let mut out = Vec::new();
        for slot in outline(folders) {
            match slot {
                Slot::Header(i) => out.push(format!(
                    "{}[{}]",
                    "  ".repeat(depth(folders, i)),
                    folders[i].id
                )),
                Slot::Tabs(group) => out.extend(
                    tabs.iter()
                        .filter(|t| group_of(folders, t) == group)
                        .map(|t| t.name.clone().unwrap()),
                ),
            }
        }
        out
    }

    #[test]
    fn a_folder_lands_anywhere_with_everything_in_it() {
        let mut folders = vec![folder("work"), folder("fun"), inside("api", "work")];
        let mut tabs = vec![
            tab("w", Some("work")),
            tab("a", Some("api")),
            tab("f", Some("fun")),
            tab("x", None),
            tab("y", None),
        ];
        arrange(&mut tabs, &folders, 0, |t| t);
        assert_eq!(
            tree(&folders, &tabs),
            ["[work]", "w", "  [api]", "a", "[fun]", "f", "x", "y"]
        );
        // Between the two tabs in no folder, at the top level's 3rd place
        // (work, x, then it).
        moved(&mut folders, &mut tabs, "fun", FolderAt::Top(2));
        assert_eq!(
            tree(&folders, &tabs),
            ["[work]", "w", "  [api]", "a", "x", "[fun]", "f", "y"]
        );
        // First of all.
        moved(&mut folders, &mut tabs, "fun", FolderAt::Top(0));
        assert_eq!(
            tree(&folders, &tabs),
            ["[fun]", "f", "[work]", "w", "  [api]", "a", "x", "y"]
        );
        // Last of all.
        moved(&mut folders, &mut tabs, "work", FolderAt::Top(9));
        assert_eq!(
            tree(&folders, &tabs),
            ["[fun]", "f", "x", "y", "[work]", "w", "  [api]", "a"]
        );
        // Into another folder, with the folder inside it; the tabs around
        // where it was stay put.
        moved(
            &mut folders,
            &mut tabs,
            "work",
            FolderAt::Into("fun".into()),
        );
        assert_eq!(
            tree(&folders, &tabs),
            ["[fun]", "f", "  [work]", "w", "    [api]", "a", "x", "y"]
        );
        // Never into itself or a folder inside it.
        moved(
            &mut folders,
            &mut tabs,
            "work",
            FolderAt::Into("api".into()),
        );
        moved(&mut folders, &mut tabs, "fun", FolderAt::Into("fun".into()));
        moved(
            &mut folders,
            &mut tabs,
            "fun",
            FolderAt::Before("api".into()),
        );
        assert_eq!(
            tree(&folders, &tabs),
            ["[fun]", "f", "  [work]", "w", "    [api]", "a", "x", "y"]
        );
        // Before a folder inside the same one: a sibling, in that place.
        moved(
            &mut folders,
            &mut tabs,
            "api",
            FolderAt::Before("work".into()),
        );
        assert_eq!(
            tree(&folders, &tabs),
            ["[fun]", "f", "  [api]", "a", "  [work]", "w", "x", "y"]
        );
        // And back out to the top, between x and y.
        moved(&mut folders, &mut tabs, "work", FolderAt::Top(2));
        assert_eq!(
            tree(&folders, &tabs),
            ["[fun]", "f", "  [api]", "a", "x", "[work]", "w", "y"]
        );
        // Before a top-level folder is a place at the top level too.
        moved(
            &mut folders,
            &mut tabs,
            "api",
            FolderAt::Before("fun".into()),
        );
        assert_eq!(
            tree(&folders, &tabs),
            ["[api]", "a", "[fun]", "f", "x", "[work]", "w", "y"]
        );
    }

    #[test]
    fn new_fields_stay_out_of_a_file_that_does_not_use_them() {
        let text = serde_json::to_string(&(folder("work"), tab("a", Some("work")))).unwrap();
        assert!(
            !text.contains("parent") && !text.contains("above"),
            "{text}"
        );
        let text =
            serde_json::to_string(&(inside("api", "work"), loose_above("a", "work"))).unwrap();
        assert!(
            text.contains("\"parent\":\"work\"") && text.contains("\"above\":\"work\""),
            "{text}"
        );
    }

    fn work_book(new_tabs: bool) -> Book {
        Book {
            added: vec![accounts::Added {
                name: "work".into(),
                claude: Some("~/.claude-work".into()),
                codex: Some("~/.codex-work".into()),
            }],
            new_tabs: accounts::NewTabs {
                claude: new_tabs.then(|| "~/.claude-work".into()),
                codex: None,
            },
        }
    }

    fn claude_tab(folder: Option<&str>, chosen: Option<&str>) -> TabSpec {
        TabSpec {
            provider: Provider::Claude,
            chosen_account: chosen.map(PathBuf::from),
            resume: None,
            ..tab("t", folder)
        }
    }

    // Each layer wins over the one before: the account new tabs run on,
    // the workspace's, the folders', then the tab's own pick.
    #[test]
    fn a_tabs_own_account_wins_over_every_layer_under_it() {
        let home = Path::new("/home/me");
        let claude = |book: &Book, folders: &[Folder], spaces: &[Space], spec: &TabSpec| {
            Roots::new(home, &env_at(book, folders, spaces, Place::of(spec), home)).claude
        };
        let p = PathBuf::from;
        let none = Book::default();
        let new_tabs = work_book(true);
        let bare = claude_tab(None, None);
        assert_eq!(claude(&none, &[], &[], &bare), p("/home/me/.claude"));
        assert_eq!(
            claude(&new_tabs, &[], &[], &bare),
            p("/home/me/.claude-work")
        );
        // The workspace over the default, an empty value being kennel's own.
        let spaces = [space("Main", "CLAUDE_CONFIG_DIR=~/.claude-acme")];
        let mut tab = bare.clone();
        tab.workspace = Some("main".into());
        assert_eq!(
            claude(&new_tabs, &[], &spaces, &tab),
            p("/home/me/.claude-acme")
        );
        let own = [space("Main", "CLAUDE_CONFIG_DIR=")];
        assert_eq!(claude(&new_tabs, &[], &own, &tab), p("/home/me/.claude"));
        // A folder over the workspace.
        let mut api = folder("api");
        api.env = parse_env("CLAUDE_CONFIG_DIR=~/.claude-client").unwrap();
        let folders = [api];
        let mut inside = claude_tab(Some("api"), None);
        inside.workspace = Some("main".into());
        assert_eq!(
            claude(&new_tabs, &folders, &spaces, &inside),
            p("/home/me/.claude-client")
        );
        // The tab's pick over all of them, with ~ for home.
        inside.chosen_account = Some(p("~/.claude-mine"));
        assert_eq!(
            claude(&new_tabs, &folders, &spaces, &inside),
            p("/home/me/.claude-mine")
        );
        // Following its place again takes the pick away.
        let followed = Place::of(&inside).followed();
        let env = env_at(&new_tabs, &folders, &spaces, followed, home);
        assert_eq!(Roots::new(home, &env).claude, p("/home/me/.claude-client"));
        // A codex tab's pick is CODEX_HOME, and leaves claude's alone.
        let mut codex = claude_tab(None, Some("/srv/codex-x"));
        codex.provider = Provider::Codex;
        let env = env_at(&none, &[], &[], Place::of(&codex), home);
        assert_eq!(Roots::new(home, &env).codex, p("/srv/codex-x"));
        assert_eq!(Roots::new(home, &env).claude, p("/home/me/.claude"));
        // Picking the default folder, with kennel's own environment
        // setting none, writes the empty value, not ~/.claude written out,
        // which claude would take for another login.
        if std::env::var("CLAUDE_CONFIG_DIR").is_err() {
            let mine = claude_tab(Some("api"), Some("~/.claude"));
            let env = env_at(&new_tabs, &folders, &spaces, Place::of(&mine), home);
            assert!(env.contains(&("CLAUDE_CONFIG_DIR".into(), String::new())));
            assert_eq!(Roots::new(home, &env).claude, p("/home/me/.claude"));
        }
        // A shell or a custom agent never has a pick.
        let mut shell = claude_tab(None, Some("/srv/x"));
        shell.provider = Provider::Shell;
        assert_eq!(Place::of(&shell).chosen, None);
        let mut agent = claude_tab(None, Some("/srv/x"));
        agent.agent = Some("aider".into());
        assert_eq!(Place::of(&agent).chosen, None);
    }

    #[test]
    fn labels_use_added_names_and_the_prefix_rule() {
        let home = Path::new("/home/me");
        let mut acme = folder("acme");
        acme.env = parse_env("CLAUDE_CONFIG_DIR=~/.claude-acme").unwrap();
        let mut client = folder("client");
        client.env = parse_env("CLAUDE_CONFIG_DIR=~/.claude-work").unwrap();
        client.account = Some("typed".into());
        let folders = [acme, client];
        let name = |book: &Book, dir: &str| {
            let labels = AccountLabels::new(book, &folders, &[], home);
            labels
                .label(Provider::Claude, Path::new(dir), None)
                .map(|l| (l.name, l.own))
                .unwrap()
        };
        let none = Book::default();
        // Without a default, kennel's own is "default", and a typed name
        // names the folder's account.
        assert_eq!(name(&none, "/home/me/.claude"), ("default".into(), true));
        assert_eq!(
            name(&none, "/home/me/.claude-work"),
            ("typed".into(), false)
        );
        // The folder's own name goes for an account nothing typed for.
        assert_eq!(name(&none, "/home/me/.claude-acme"), ("acme".into(), false));
        // The added name wins over a typed one.
        let added = work_book(false);
        assert_eq!(
            name(&added, "/home/me/.claude-work"),
            ("work".into(), false)
        );
        assert_eq!(name(&added, "/home/me/.claude"), ("default".into(), true));
        // While new tabs run on work, kennel's own goes by its folder and
        // work is the one tabs with nothing set run on.
        let new_tabs = work_book(true);
        assert_eq!(
            name(&new_tabs, "/home/me/.claude"),
            ("claude".into(), false)
        );
        assert_eq!(
            name(&new_tabs, "/home/me/.claude-work"),
            ("work".into(), true)
        );
        // An added account nothing uses still makes two to tell apart, and
        // counts for codex too.
        let labels = AccountLabels::new(&added, &[], &[], home);
        assert!(labels.several(Provider::Claude));
        assert!(labels.several(Provider::Codex));
        assert_eq!(
            labels.name_of(Provider::Codex, Path::new("/home/me/.codex-work")),
            Some("work")
        );
        assert!(!AccountLabels::new(&none, &[], &[], home).several(Provider::Claude));
        // A tab's pick is where it runs, whatever its folder says.
        let labels = AccountLabels::new(&added, &folders, &[], home);
        let picked = claude_tab(Some("acme"), Some("/home/me/.claude-work"));
        assert_eq!(
            labels
                .get(Place::of(&picked), Provider::Claude)
                .map(|l| l.name),
            Some("work".into())
        );
    }

    #[test]
    fn every_reader_of_accounts_sees_added_and_picked_ones() {
        let home = Path::new("/home/me");
        let p = PathBuf::from;
        let book = work_book(false);
        let picked = claude_tab(None, Some("/srv/.claude-x"));
        let list = accounts(&book, &[], &[], &[&picked], home);
        let claude: Vec<PathBuf> = list.iter().map(|r| r.claude.clone()).collect();
        assert_eq!(
            claude,
            [
                p("/home/me/.claude"),
                p("/srv/.claude-x"),
                p("/home/me/.claude-work")
            ]
        );
        // The added one has both its folders together.
        assert_eq!(list[2].codex, p("/home/me/.codex-work"));
        // The one new tabs run on comes right after kennel's own.
        let list = accounts(&work_book(true), &[], &[], &[], home);
        assert_eq!(list.len(), 3);
        assert_eq!(list[1].claude, p("/home/me/.claude-work"));
        assert_eq!(list[1].codex, p("/home/me/.codex"));
    }
}
