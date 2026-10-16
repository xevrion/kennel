//! Folders group tabs in the sidebar. The folders come first, in their own
//! order, and the tabs in no folder follow them. The tab list is kept in that
//! same order, so a folder's tabs always sit next to each other and the next
//! and previous tab keys walk the sidebar from top to bottom.

use serde::{Deserialize, Serialize};

use crate::state::TabSpec;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Folder {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub collapsed: bool,
}

impl Folder {
    pub fn new(name: &str) -> Folder {
        Folder {
            id: uuid::Uuid::new_v4().to_string(),
            name: name.to_string(),
            collapsed: false,
        }
    }
}

// The place of a tab's group in the sidebar: its folder's place, or after
// every folder for a tab in none.
pub fn rank(folders: &[Folder], folder: Option<&str>) -> usize {
    folder
        .and_then(|id| folders.iter().position(|f| f.id == id))
        .unwrap_or(folders.len())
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
            let rank = rank(folders, s.folder.as_deref());
            if rank == folders.len() {
                s.folder = None;
            }
            (rank, i, tab)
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
// None when it is already at the very top or bottom.
pub fn step<T>(
    tabs: &mut [T],
    folders: &[Folder],
    index: usize,
    down: bool,
    spec: impl Fn(&mut T) -> &mut TabSpec,
) -> Option<usize> {
    let rank_at = |tabs: &mut [T], i: usize| rank(folders, spec(&mut tabs[i]).folder.as_deref());
    let mine = rank_at(tabs, index);
    let neighbor = if down {
        Some(index + 1).filter(|&i| i < tabs.len())
    } else {
        index.checked_sub(1)
    };
    if let Some(neighbor) = neighbor
        && rank_at(tabs, neighbor) == mine
    {
        tabs.swap(index, neighbor);
        return Some(neighbor);
    }
    let next = if down { mine + 1 } else { mine.checked_sub(1)? };
    if next > folders.len() {
        return None;
    }
    spec(&mut tabs[index]).folder = folders.get(next).map(|f| f.id.clone());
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
        }
    }

    fn folder(id: &str) -> Folder {
        Folder {
            id: id.into(),
            name: id.into(),
            collapsed: false,
        }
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

    #[test]
    fn the_first_tab_can_still_climb_into_an_empty_folder() {
        let folders = [folder("empty")];
        let mut tabs = vec![tab("a", None)];
        assert_eq!(step(&mut tabs, &folders, 0, false, |t| t), Some(0));
        assert_eq!(layout(&tabs), ["empty/a"]);
        assert_eq!(step(&mut tabs, &folders, 0, false, |t| t), None);
    }
}
