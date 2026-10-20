//! Folders group tabs in the sidebar. Pinned tabs come first, then the
//! folders in their own order, and the tabs in no folder follow them. The
//! tab list is kept in that same order, so a folder's tabs always sit next
//! to each other and the next and previous tab keys walk the sidebar from
//! top to bottom.

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::launch::Roots;
use crate::paths::expand_home;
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
}

impl Folder {
    pub fn new(name: &str) -> Folder {
        Folder {
            id: uuid::Uuid::new_v4().to_string(),
            name: name.to_string(),
            collapsed: false,
            env: BTreeMap::new(),
        }
    }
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
        env.insert(key.trim().to_string(), unquote(value.trim()).to_string());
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

// What a tab in `folder` starts with on top of kennel's own environment,
// with a leading ~ expanded. Nothing else is: no $VARS.
pub fn env_of(folders: &[Folder], folder: Option<&str>, home: &Path) -> Vec<(String, String)> {
    folder
        .and_then(|id| folders.iter().find(|f| f.id == id))
        .map(|f| {
            f.env
                .iter()
                .map(|(k, v)| {
                    let value = expand_home(v, home).to_string_lossy().into_owned();
                    (k.clone(), value)
                })
                .collect()
        })
        .unwrap_or_default()
}

// Every claude and codex account kennel's tabs use: kennel's own, then the
// ones folders point to with their variables, each once.
pub fn accounts(folders: &[Folder], home: &Path) -> Vec<Roots> {
    let mut out = vec![Roots::new(home, &[])];
    for folder in folders.iter().filter(|f| !f.env.is_empty()) {
        let roots = Roots::new(home, &env_of(folders, Some(&folder.id), home));
        if !out.contains(&roots) {
            out.push(roots);
        }
    }
    out
}

// The place of a tab's group in the sidebar: its folder's place, or after
// every folder for a tab in none.
pub fn rank(folders: &[Folder], folder: Option<&str>) -> usize {
    folder
        .and_then(|id| folders.iter().position(|f| f.id == id))
        .unwrap_or(folders.len())
}

// The place of a tab's group in the sidebar: the pinned tabs come first,
// then each folder's tabs, then the tabs in no folder.
pub fn group(folders: &[Folder], spec: &TabSpec) -> usize {
    if spec.pinned {
        0
    } else {
        1 + rank(folders, spec.folder.as_deref())
    }
}

// Puts the tabs in sidebar order, keeping their order within each group, and
// forgets folder ids that name no folder. Returns where the tab at `active`
// ended up.
pub fn arrange<T>(
    tabs: &mut Vec<T>,
    folders: &[Folder],
    active: usize,
    spec: impl Fn(&mut T) -> &mut TabSpec,
) -> usize {
    let mut keyed: Vec<(usize, usize, T)> = tabs
        .drain(..)
        .enumerate()
        .map(|(i, mut tab)| {
            let s = spec(&mut tab);
            if rank(folders, s.folder.as_deref()) == folders.len() {
                s.folder = None;
            }
            (group(folders, s), i, tab)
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
// folder, and going up works the same way. Returns the tab's new index, or
// None when it is already at the very top or bottom. Pinned tabs only move
// among themselves, and moving never pins a tab: that takes pinning it.
pub fn step<T>(
    tabs: &mut [T],
    folders: &[Folder],
    index: usize,
    down: bool,
    spec: impl Fn(&mut T) -> &mut TabSpec,
) -> Option<usize> {
    let group_at = |tabs: &mut [T], i: usize| group(folders, spec(&mut tabs[i]));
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
    if next == 0 || next > folders.len() + 1 {
        return None;
    }
    spec(&mut tabs[index]).folder = folders.get(next - 1).map(|f| f.id.clone());
    Some(index)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provider::Provider;

    fn tab(name: &str, folder: Option<&str>) -> TabSpec {
        TabSpec {
            name: Some(name.into()),
            cwd: "/".into(),
            provider: Provider::Shell,
            session: None,
            folder: folder.map(String::from),
            agent: None,
            note: None,
            pinned: false,
            screen: None,
            brake: None,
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

        let mut work = folder("work");
        work.env = env;
        let folders = [work, folder("plain")];
        let home = Path::new("/home/me");
        let vars = env_of(&folders, Some("work"), home);
        assert!(vars.contains(&("CLAUDE_CONFIG_DIR".into(), "/home/me/.claude-work".into())));
        assert!(vars.contains(&("A".into(), "b=c".into())));
        assert!(env_of(&folders, Some("plain"), home).is_empty());
        assert!(env_of(&folders, None, home).is_empty());

        // A second folder on the same account adds no account.
        let mut again = folders[0].clone();
        again.id = "again".into();
        let folders = [folders[0].clone(), again, folders[1].clone()];
        let accounts = accounts(&folders, home);
        assert_eq!(accounts.len(), 2);
        assert_eq!(accounts[1].claude, Path::new("/home/me/.claude-work"));
        assert_eq!(accounts[1].codex, Path::new("/home/me/.codex-work"));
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
        assert_eq!(step(&mut tabs, &folders, 1, true, |t| t), Some(1));
        assert_eq!(layout(&tabs), ["work/b", "empty/a", "c"]);
        assert_eq!(step(&mut tabs, &folders, 1, true, |t| t), Some(1));
        assert_eq!(layout(&tabs), ["work/b", "a", "c"]);
        assert_eq!(step(&mut tabs, &folders, 2, true, |t| t), None);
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
        // tab under it: moving up never pins it.
        assert_eq!(step(&mut tabs, &folders, 1, true, |t| t), None);
        assert_eq!(step(&mut tabs, &folders, 0, false, |t| t), None);
        assert_eq!(step(&mut tabs, &folders, 2, false, |t| t), None);
        assert_eq!(layout(&tabs), ["work/q", "p", "work/a"]);
        assert!(!tabs[2].pinned);
    }

    #[test]
    fn the_first_tab_can_still_climb_into_an_empty_folder() {
        let folders = [folder("empty")];
        let mut tabs = vec![tab("a", None)];
        assert_eq!(step(&mut tabs, &folders, 0, false, |t| t), Some(0));
        assert_eq!(layout(&tabs), ["empty/a"]);
        assert_eq!(step(&mut tabs, &folders, 0, false, |t| t), None);
    }
}
