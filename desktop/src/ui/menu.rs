use std::time::Duration;

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use kennel::launch;
use kennel::text::fit;

use super::branches::Branches;
use super::tab_row::Renaming;
use super::theme::{self, MONO, Tokens};
use super::workspace::{Overlay, Workspace};
use crate::actions::OVERLAY;
use crate::app::{Confirm, Kennel};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Item {
    Rename,
    Sleep,
    Wake,
    NewSession,
    MoveUp,
    MoveDown,
    // Into the folder at this place in the folder list.
    MoveTo(usize),
    MoveToNew,
    TakeOut,
    OpenFolder,
    CopyPath,
    CopyResume,
    NewWorktreeTab,
    RemoveWorktree,
    Close,
    NewTabHere,
    Environment,
    Fold,
    Unfold,
    FolderUp,
    FolderDown,
    DeleteFolder,
}

impl Item {
    fn label(self, kennel: &Kennel) -> String {
        let folder = |i: usize| kennel.folders.get(i).map_or("", |f| f.name.as_str());
        match self {
            Item::Rename => "rename".into(),
            Item::Sleep => "sleep".into(),
            Item::Wake => "wake".into(),
            Item::NewSession => "start a new session".into(),
            Item::MoveUp | Item::FolderUp => "move up".into(),
            Item::MoveDown | Item::FolderDown => "move down".into(),
            Item::MoveTo(i) => format!("move to {}", fit(folder(i), 24)),
            Item::MoveToNew => "move to a new folder".into(),
            Item::TakeOut => "take out of the folder".into(),
            Item::OpenFolder => "open folder".into(),
            Item::CopyPath => "copy folder path".into(),
            Item::CopyResume => "copy resume command".into(),
            Item::NewWorktreeTab => "new tab in a worktree of this folder".into(),
            Item::RemoveWorktree => "remove worktree...".into(),
            Item::Close => "close tab".into(),
            Item::NewTabHere => "new tab in this folder".into(),
            Item::Environment => "folder environment...".into(),
            Item::Fold => "collapse".into(),
            Item::Unfold => "expand".into(),
            Item::DeleteFolder => "delete folder".into(),
        }
    }

    fn keys(self) -> &'static str {
        match self {
            Item::Rename => "alt+e",
            Item::Sleep => "alt+z",
            Item::Wake => "enter",
            Item::MoveUp => "alt+shift+k",
            Item::MoveDown => "alt+shift+j",
            Item::Close => "alt+w",
            _ => "",
        }
    }

    fn danger(self) -> bool {
        matches!(
            self,
            Item::Close | Item::DeleteFolder | Item::RemoveWorktree
        )
    }
}

// None is a separator.
type Entry = Option<(Item, bool)>;

fn tab_entries(kennel: &Kennel, index: usize, branches: &Branches) -> Vec<Entry> {
    let tab = &kennel.tabs[index];
    let toggle = if tab.running() {
        Item::Sleep
    } else {
        Item::Wake
    };
    // A shell has no session to resume, ever, and an agent only with a
    // resume command.
    let agent = tab.spec.agent.as_deref();
    let resumes = match agent {
        Some(name) => kennel.agent(name).is_some_and(|a| a.resume.is_some()),
        None => !tab.spec.is_shell(),
    };
    let mut entries = vec![Some((Item::Rename, true)), Some((toggle, true))];
    // Waking an agent's tab always resumes, which a CLI with nothing to
    // resume in that folder may refuse; this is the way out.
    if agent.is_some() && resumes && !tab.running() {
        entries.push(Some((Item::NewSession, true)));
    }
    entries.extend([
        Some((Item::MoveUp, kennel.can_move(index, false))),
        Some((Item::MoveDown, kennel.can_move(index, true))),
        None,
    ]);
    let current = tab.spec.folder.as_deref();
    entries.extend(
        kennel
            .folders
            .iter()
            .enumerate()
            .filter(|(_, f)| Some(f.id.as_str()) != current)
            .map(|(i, _)| Some((Item::MoveTo(i), true))),
    );
    entries.push(Some((Item::MoveToNew, true)));
    if current.is_some() {
        entries.push(Some((Item::TakeOut, true)));
    }
    entries.extend([
        None,
        Some((Item::OpenFolder, tab.spec.cwd.is_dir())),
        Some((Item::CopyPath, true)),
    ]);
    if resumes {
        entries.push(Some((Item::CopyResume, true)));
    }
    // Only for a folder in a git checkout that isn't a submodule, and
    // removing only for one made with `git worktree add`, while nothing runs
    // in it.
    let place = branches.of(tab);
    if place.is_some_and(|p| !p.submodule) {
        entries.push(Some((Item::NewWorktreeTab, true)));
    }
    entries.push(None);
    if let Some(worktree) = place.and_then(|p| p.worktree.as_ref()) {
        let busy = kennel
            .tabs
            .iter()
            .any(|t| t.running() && t.spec.cwd.starts_with(&worktree.top));
        entries.push(Some((Item::RemoveWorktree, !busy)));
    }
    entries.push(Some((Item::Close, true)));
    entries
}

fn folder_entries(kennel: &Kennel, index: usize) -> Vec<Entry> {
    let fold = if kennel.folders[index].collapsed {
        Item::Unfold
    } else {
        Item::Fold
    };
    vec![
        Some((Item::Rename, true)),
        Some((Item::NewTabHere, true)),
        Some((Item::Environment, true)),
        Some((fold, true)),
        Some((Item::FolderUp, index > 0)),
        Some((Item::FolderDown, index + 1 < kennel.folders.len())),
        None,
        Some((Item::DeleteFolder, true)),
    ]
}

#[derive(Clone)]
enum Target {
    Tab(u64),
    Folder(String),
}

// The menu for one tab or folder, from a right click on its row or the pane
// header's more button. It acts on that tab, which need not be the active one.
pub struct Menu {
    target: Target,
    position: Point<Pixels>,
    selected: Option<usize>,
}

impl Menu {
    pub fn new(tab: u64, position: Point<Pixels>) -> Menu {
        Menu {
            target: Target::Tab(tab),
            position,
            selected: None,
        }
    }

    pub fn folder(id: String, position: Point<Pixels>) -> Menu {
        Menu {
            target: Target::Folder(id),
            position,
            selected: None,
        }
    }

    fn entries(&self, kennel: &Kennel, branches: &Branches) -> Vec<Entry> {
        match &self.target {
            Target::Tab(id) => kennel
                .index_of(*id)
                .map(|index| tab_entries(kennel, index, branches)),
            Target::Folder(id) => kennel
                .folder_index(id)
                .map(|index| folder_entries(kennel, index)),
        }
        .unwrap_or_default()
    }

    // Skips separators and disabled items, wrapping at the ends.
    pub fn step(&mut self, step: isize, kennel: &Kennel, branches: &Branches) {
        let entries = self.entries(kennel, branches);
        let usable: Vec<usize> = (0..entries.len())
            .filter(|&i| matches!(entries[i], Some((_, true))))
            .collect();
        if usable.is_empty() {
            return;
        }
        let at = self
            .selected
            .and_then(|s| usable.iter().position(|&i| i == s));
        let n = usable.len() as isize;
        let next = match at {
            Some(at) => (at as isize + step.signum()).rem_euclid(n),
            None if step > 0 => 0,
            None => n - 1,
        };
        self.selected = Some(usable[next as usize]);
    }
}

impl Workspace {
    pub(super) fn activate_menu(
        &mut self,
        menu: Menu,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let entries = menu.entries(&self.kennel, &self.branches);
        let item = menu
            .selected
            .and_then(|i| entries.get(i).copied().flatten())
            .filter(|(_, enabled)| *enabled);
        self.close_overlay(window, cx);
        if let Some((item, _)) = item {
            match menu.target {
                Target::Tab(id) => self.run_item(id, item, window, cx),
                Target::Folder(id) => self.run_folder_item(id, item, window, cx),
            }
        }
    }

    fn run_item(&mut self, id: u64, item: Item, window: &mut Window, cx: &mut Context<Workspace>) {
        let Some(index) = self.kennel.index_of(id) else {
            return;
        };
        let cwd = self.kennel.tabs[index].spec.cwd.clone();
        match item {
            Item::Rename => self.start_rename(Renaming::Tab(id), window, cx),
            Item::Sleep => self.sleep(id, window, cx),
            Item::Wake => self.wake(id, window, cx),
            Item::NewSession => self.start(index, true, window, cx),
            Item::MoveUp | Item::MoveDown => {
                // move_tab moves the active tab, which this one may not be.
                let active = self.kennel.tab().map(|t| t.id);
                self.kennel.active = index;
                let moved = self
                    .kennel
                    .move_tab(if item == Item::MoveUp { -1 } else { 1 });
                if let Some(active) = active.and_then(|a| self.kennel.index_of(a)) {
                    self.kennel.active = active;
                }
                if moved {
                    self.save(cx);
                }
            }
            Item::MoveTo(folder) => {
                let folder = self.kennel.folders.get(folder).map(|f| f.id.clone());
                if folder.is_some() && self.kennel.place(id, folder, None) {
                    self.save(cx);
                }
            }
            Item::MoveToNew => self.make_folder(Some(id), window, cx),
            Item::TakeOut if self.kennel.place(id, None, None) => self.save(cx),
            Item::OpenFolder => cx.open_with_system(&cwd),
            Item::CopyPath => {
                cx.write_to_clipboard(ClipboardItem::new_string(cwd.display().to_string()));
                self.toast("copied path".into(), false, cx);
            }
            Item::CopyResume => {
                let command = self.resume_command(index);
                cx.write_to_clipboard(ClipboardItem::new_string(command));
                self.toast("copied resume command".into(), false, cx);
            }
            Item::NewWorktreeTab => self.open_worktree_tab(id, window, cx),
            Item::RemoveWorktree => {
                let worktree = self.kennel.by_id(id).and_then(|tab| {
                    let worktree = self.branches.of(tab)?.worktree.as_ref()?;
                    Some((worktree.top.clone(), worktree.main.clone()))
                });
                if let Some((top, main)) = worktree {
                    self.confirm(Confirm::RemoveWorktree { top, main }, window, cx);
                }
            }
            Item::Close => self.ask_close(id, window, cx),
            _ => {}
        }
        cx.notify();
    }

    fn run_folder_item(
        &mut self,
        id: String,
        item: Item,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let Some(index) = self.kennel.folder_index(&id) else {
            return;
        };
        match item {
            Item::Rename => self.start_rename(Renaming::Folder(id), window, cx),
            Item::NewTabHere => self.open_new_tab_in(id, window, cx),
            Item::Environment => self.open_env(id, window, cx),
            Item::Fold | Item::Unfold => {
                self.kennel.toggle_folder(&id);
                self.save(cx);
            }
            Item::FolderUp | Item::FolderDown => {
                let to = if item == Item::FolderUp {
                    index.saturating_sub(1)
                } else {
                    index + 1
                };
                if self.kennel.move_folder(&id, to) {
                    self.save(cx);
                }
            }
            // Deleting a folder closes nothing, so it needs no question.
            Item::DeleteFolder => {
                let name = self.kennel.folders[index].name.clone();
                let held = self.kennel.delete_folder(&id);
                self.save(cx);
                let tabs = match held {
                    0 => String::new(),
                    1 => ", its tab stays".into(),
                    n => format!(", its {n} tabs stay"),
                };
                self.toast(format!("deleted {}{tabs}", fit(&name, 24)), false, cx);
            }
            _ => {}
        }
        cx.notify();
    }

    // What you would type in another terminal to get this session back,
    // with the folder's variables in front.
    fn resume_command(&self, index: usize) -> String {
        let spec = &self.kennel.tabs[index].spec;
        let vars = self.kennel.vars(spec.folder.as_deref());
        let Ok((launch, _)) =
            launch::for_tab(spec, &self.kennel.agents, &vars, &self.kennel.home, false)
        else {
            return String::new();
        };
        let mut words: Vec<String> = vars
            .iter()
            .map(|(k, v)| format!("{k}={}", quote(v)))
            .collect();
        words.push(quote(&launch.program));
        words.extend(launch.args.iter().map(|w| quote(w)));
        let command = words;
        format!(
            "cd {} && {}",
            quote(&spec.cwd.to_string_lossy()),
            command.join(" ")
        )
    }

    pub(super) fn render_menu(
        &mut self,
        _: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> AnyElement {
        let t = theme::tokens(cx).clone();
        let Some(Overlay::Menu(menu)) = &self.overlay else {
            return Empty.into_any_element();
        };
        let selected = menu.selected;
        let position = menu.position;
        let items: Vec<AnyElement> = menu
            .entries(&self.kennel, &self.branches)
            .into_iter()
            .enumerate()
            .map(|(i, entry)| match entry {
                Some((item, enabled)) => {
                    let label = item.label(&self.kennel);
                    menu_item(i, item, label, enabled, selected == Some(i), &t, cx)
                }
                None => div().my(px(4.)).h(px(1.)).bg(t.border).into_any_element(),
            })
            .collect();
        let menu = div()
            .id("menu")
            .key_context(OVERLAY)
            .track_focus(&self.overlay_focus)
            .occlude()
            .flex()
            .flex_col()
            .min_w(px(220.))
            .p(px(4.))
            .rounded(px(8.))
            .bg(t.bg_elevated)
            .border_1()
            .border_color(t.border)
            .shadow(t.popover_shadow())
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .children(items)
            .with_animation(
                ("menu", self.opened),
                Animation::new(Duration::from_millis(120)).with_easing(ease_out_quint()),
                |el, delta| el.opacity(delta),
            );
        div()
            .id("menu-catcher")
            .absolute()
            .inset_0()
            .on_any_mouse_down(cx.listener(|this, _, window, cx| this.close_overlay(window, cx)))
            .child(deferred(
                anchored()
                    .position(position)
                    .snap_to_window_with_margin(px(8.))
                    .child(menu),
            ))
            .into_any_element()
    }
}

fn menu_item(
    index: usize,
    item: Item,
    label: String,
    enabled: bool,
    selected: bool,
    t: &Tokens,
    cx: &mut Context<Workspace>,
) -> AnyElement {
    let color = if item.danger() {
        t.danger
    } else {
        t.text_secondary
    };
    let color = if enabled {
        color
    } else {
        t.text_muted.opacity(0.5)
    };
    div()
        .id(("menu-item", index))
        .flex()
        .items_center()
        .gap(px(16.))
        .h(px(28.))
        .px(px(8.))
        .rounded(px(6.))
        .text_color(color)
        .when(selected, |el| el.bg(t.selected))
        .child(div().flex_1().child(label))
        .child(
            div()
                .font_family(MONO)
                .text_size(px(11.))
                .text_color(t.text_muted)
                .child(item.keys()),
        )
        .when(enabled, |el| {
            el.cursor_pointer()
                .on_mouse_move(cx.listener(move |this, _, _, cx| {
                    if let Some(Overlay::Menu(menu)) = &mut this.overlay
                        && menu.selected != Some(index)
                    {
                        menu.selected = Some(index);
                        cx.notify();
                    }
                }))
                .on_click(cx.listener(move |this, _, window, cx| {
                    if let Some(Overlay::Menu(mut menu)) = this.overlay.take() {
                        menu.selected = Some(index);
                        this.activate_menu(menu, window, cx);
                    }
                }))
        })
        .into_any_element()
}

fn quote(word: &str) -> String {
    let plain = word
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || "/._-=:@+".contains(c));
    if plain && !word.is_empty() {
        word.to_string()
    } else {
        format!("'{}'", word.replace('\'', r"'\''"))
    }
}

#[cfg(test)]
mod tests {
    use super::quote;

    #[test]
    fn quotes_only_what_the_shell_would_split() {
        assert_eq!(quote("/home/me/Coding/kennel"), "/home/me/Coding/kennel");
        assert_eq!(quote("/home/me/Open Source"), "'/home/me/Open Source'");
        assert_eq!(quote("it's"), r"'it'\''s'");
    }
}
