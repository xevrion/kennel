use std::collections::HashMap;
use std::path::{Path, PathBuf};

use gpui_kit::*;
use kennel::git::{self, Checkout, Head};
use kennel::paths::folder_name;
use kennel::text::fit;

use super::workspace::Workspace;
use crate::app::Tab;

// What git says about a tab's folder: its branch for the row's second line,
// and for the tab's menu whether it is a worktree that can be removed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub head: Head,
    pub worktree: Option<Worktree>,
    // A submodule gets no worktree menu items: see Checkout::is_submodule.
    pub submodule: bool,
}

// A worktree made with `git worktree add`: its top folder and the clone it
// belongs to, where `git worktree remove` runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Worktree {
    pub top: PathBuf,
    pub main: PathBuf,
}

// Read from git's own files, never by running git, and off the UI thread:
// with every memory reading while the window shows, and when you switch or
// add a tab. A branch changed in a terminal shows a few seconds later.
#[derive(Default)]
pub struct Branches {
    by_dir: HashMap<PathBuf, Place>,
    reading: Option<Task<()>>,
    // Asked for again while a read was going: the tabs may have changed.
    again: bool,
}

impl Branches {
    pub fn of(&self, tab: &Tab) -> Option<&Place> {
        self.by_dir.get(&tab.spec.cwd)
    }
}

fn place(dir: &Path) -> Option<Place> {
    let checkout = Checkout::find(dir)?;
    let head = checkout.head()?;
    let submodule = checkout.is_submodule();
    let worktree = (checkout.is_linked() && !submodule).then(|| Worktree {
        main: checkout.main(),
        top: checkout.top,
    });
    Some(Place {
        head,
        worktree,
        submodule,
    })
}

impl Workspace {
    // `git worktree remove`, after the confirm, off the UI thread. git
    // refuses a worktree with changes and its message says why. The tabs in
    // it stay, like closing a tab never deletes anything.
    pub(super) fn remove_worktree(
        &mut self,
        top: PathBuf,
        main: PathBuf,
        cx: &mut Context<Workspace>,
    ) {
        // Asked again: a tab may have woken in it since the menu showed.
        let running = self
            .kennel
            .tabs
            .iter()
            .any(|t| t.awake() && t.spec.cwd.starts_with(&top));
        if running {
            self.toast("Sleep the tabs in that worktree first".into(), true, cx);
            return;
        }
        let name = folder_name(&top);
        let home = format!("{}/", self.kennel.home.display());
        cx.spawn(async move |this, cx| {
            let removed = cx
                .background_spawn(async move { git::remove_worktree(&main, &top) })
                .await;
            let _ = this.update(cx, |this, cx| {
                match removed {
                    Ok(()) => this.done(format!("Removed worktree {}", fit(&name, 24)), cx),
                    Err(message) => this.toast(message.replace(&home, "~/"), true, cx),
                }
                this.read_branches(cx);
            });
        })
        .detach();
    }

    pub(super) fn read_branches(&mut self, cx: &mut Context<Workspace>) {
        if self.branches.reading.is_some() {
            self.branches.again = true;
            return;
        }
        let mut dirs: Vec<PathBuf> = self
            .kennel
            .tabs
            .iter()
            .map(|t| t.spec.cwd.clone())
            .collect();
        dirs.sort();
        dirs.dedup();
        self.branches.reading = Some(cx.spawn(async move |this, cx| {
            let found: HashMap<PathBuf, Place> = cx
                .background_spawn(async move {
                    dirs.into_iter()
                        .filter_map(|dir| place(&dir).map(|place| (dir, place)))
                        .collect()
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.branches.reading = None;
                if found != this.branches.by_dir {
                    // A folder seen for the first time, or on another
                    // branch, has its changes read too (ui/changes.rs).
                    let moved: Vec<PathBuf> = (found.iter())
                        .filter(|(dir, place)| this.branches.by_dir.get(*dir) != Some(place))
                        .map(|(dir, _)| dir.clone())
                        .collect();
                    this.branches.by_dir = found;
                    this.read_changes(moved, cx);
                    cx.notify();
                }
                if std::mem::take(&mut this.branches.again) {
                    this.read_branches(cx);
                }
            });
        }));
    }
}
