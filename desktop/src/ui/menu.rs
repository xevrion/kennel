use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use kennel::launch;
use kennel::text::fit;

use super::branches::Branches;
use super::controls::{icon, keycap, popover_surface};
use super::style::{H_MENU_ITEM, R_SM, S4, S8, Type, TypeExt};
use super::tab_row::Renaming;
use super::theme::{self, Tokens};
use super::workspace::{Overlay, Workspace};
use crate::actions::OVERLAY;
use crate::app::{Confirm, Kennel};
use crate::assets;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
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
    // "move to", which opens the folders as a submenu.
    MoveMenu,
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

// Past this many folders to move a tab to, they go in a submenu.
const INLINE_FOLDERS: usize = 3;
// The narrowest a menu is drawn, and a submenu.
const MENU_WIDTH: f32 = 220.;
const SUB_WIDTH: f32 = 180.;
// A separator: the hairline and 4 px above and below it.
const SEPARATOR: f32 = 1. + 2. * S4;

impl Item {
    // In the submenu a folder is just its name.
    fn label(self, kennel: &Kennel, sub: bool) -> String {
        let folder = |i: usize| kennel.folders.get(i).map_or("", |f| f.name.as_str());
        match self {
            Item::Rename => "rename".into(),
            Item::Sleep => "sleep".into(),
            Item::Wake => "wake".into(),
            Item::NewSession => "start a new session".into(),
            Item::MoveUp | Item::FolderUp => "move up".into(),
            Item::MoveDown | Item::FolderDown => "move down".into(),
            Item::MoveTo(i) if sub => fit(folder(i), 24),
            Item::MoveTo(i) => format!("move to {}", fit(folder(i), 24)),
            Item::MoveToNew if sub => "new folder…".into(),
            Item::MoveToNew => "move to a new folder…".into(),
            Item::MoveMenu => "move to".into(),
            Item::TakeOut => "take out of the folder".into(),
            Item::OpenFolder => "open folder".into(),
            Item::CopyPath => "copy folder path".into(),
            Item::CopyResume => "copy resume command".into(),
            Item::NewWorktreeTab => "new tab in a worktree…".into(),
            Item::RemoveWorktree => "remove worktree…".into(),
            Item::Close => "close tab".into(),
            Item::NewTabHere => "new tab in this folder…".into(),
            Item::Environment => "folder environment…".into(),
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

    fn icon(self) -> &'static str {
        match self {
            Item::Rename => assets::PENCIL,
            Item::Sleep => "icons/moon.svg",
            Item::Wake => "icons/play.svg",
            Item::NewSession => "icons/rotate-cw.svg",
            Item::MoveUp | Item::FolderUp => "icons/arrow-up.svg",
            Item::MoveDown | Item::FolderDown => "icons/arrow-down.svg",
            Item::MoveTo(_) | Item::MoveMenu => "icons/folder.svg",
            Item::MoveToNew => assets::FOLDER_PLUS,
            Item::TakeOut => assets::FOLDER_OUTPUT,
            Item::OpenFolder => "icons/folder-open.svg",
            Item::CopyPath => "icons/copy.svg",
            Item::CopyResume => "icons/square-terminal.svg",
            Item::NewWorktreeTab => assets::GIT_BRANCH,
            Item::RemoveWorktree | Item::DeleteFolder => assets::TRASH,
            Item::Close => "icons/close.svg",
            Item::NewTabHere => "icons/plus.svg",
            Item::Environment => "icons/settings-2.svg",
            Item::Fold => "icons/chevron-up.svg",
            Item::Unfold => "icons/chevron-down.svg",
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
    let moves = move_entries(kennel, index);
    if moves.len() > INLINE_FOLDERS {
        entries.push(Some((Item::MoveMenu, true)));
    } else {
        entries.extend(moves);
        entries.push(Some((Item::MoveToNew, true)));
    }
    if tab.spec.folder.is_some() {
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

// The folders a tab can move into: every one but its own.
fn move_entries(kennel: &Kennel, index: usize) -> Vec<Entry> {
    let current = kennel.tabs[index].spec.folder.as_deref();
    kennel
        .folders
        .iter()
        .enumerate()
        .filter(|(_, f)| Some(f.id.as_str()) != current)
        .map(|(i, _)| Some((Item::MoveTo(i), true)))
        .collect()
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
    // "move to" opened, and the folder highlighted in it.
    sub_open: bool,
    sub_selected: Option<usize>,
}

impl Menu {
    pub fn new(tab: u64, position: Point<Pixels>) -> Menu {
        Menu::at(Target::Tab(tab), position)
    }

    pub fn folder(id: String, position: Point<Pixels>) -> Menu {
        Menu::at(Target::Folder(id), position)
    }

    fn at(target: Target, position: Point<Pixels>) -> Menu {
        Menu {
            target,
            position,
            selected: None,
            sub_open: false,
            sub_selected: None,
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

    // The folders under "move to", then a new one.
    fn sub_entries(&self, kennel: &Kennel) -> Vec<Entry> {
        let Target::Tab(id) = &self.target else {
            return Vec::new();
        };
        let Some(index) = kennel.index_of(*id) else {
            return Vec::new();
        };
        let mut entries = move_entries(kennel, index);
        entries.extend([None, Some((Item::MoveToNew, true))]);
        entries
    }

    // Skips separators and disabled items, wrapping at the ends. In an open
    // submenu it moves there.
    pub fn step(&mut self, step: isize, kennel: &Kennel, branches: &Branches) {
        if self.sub_open {
            let entries = self.sub_entries(kennel);
            self.sub_selected = next_usable(&entries, self.sub_selected, step);
        } else {
            let entries = self.entries(kennel, branches);
            self.selected = next_usable(&entries, self.selected, step).or(self.selected);
        }
    }

    // Esc closes an open submenu before the menu.
    pub fn close_sub(&mut self) -> bool {
        let open = self.sub_open;
        self.sub_open = false;
        self.sub_selected = None;
        open
    }
}

fn next_usable(entries: &[Entry], at: Option<usize>, step: isize) -> Option<usize> {
    let usable: Vec<usize> = (0..entries.len())
        .filter(|&i| matches!(entries[i], Some((_, true))))
        .collect();
    if usable.is_empty() {
        return None;
    }
    let at = at.and_then(|s| usable.iter().position(|&i| i == s));
    let n = usable.len() as isize;
    let next = match at {
        Some(at) => (at as isize + step.signum()).rem_euclid(n),
        None if step > 0 => 0,
        None => n - 1,
    };
    Some(usable[next as usize])
}

// What a menu draws: kept when it closes, so it can fade out after the
// tab it was for is gone.
#[derive(Clone)]
pub(super) struct MenuLook {
    position: Point<Pixels>,
    lines: Vec<Line>,
    // The submenu, beside the line that opened it.
    sub: Option<(usize, Vec<Line>)>,
    // The submenu opens to the left when there is no room on the right.
    flip: bool,
}

#[derive(Clone)]
struct Line {
    // None is a separator.
    item: Option<Item>,
    label: String,
    enabled: bool,
    selected: bool,
}

fn lines(entries: &[Entry], selected: Option<usize>, sub: bool, kennel: &Kennel) -> Vec<Line> {
    entries
        .iter()
        .enumerate()
        .map(|(i, entry)| match entry {
            Some((item, enabled)) => Line {
                item: Some(*item),
                label: item.label(kennel, sub),
                enabled: *enabled,
                selected: selected == Some(i),
            },
            None => Line {
                item: None,
                label: String::new(),
                enabled: false,
                selected: false,
            },
        })
        .collect()
}

// A popover on its way out: the menu as it last looked, or the usage
// popover, drawn from what it shows now.
pub(super) enum Leaving {
    Menu(MenuLook),
    Usage,
}

impl Workspace {
    pub(super) fn activate_menu(
        &mut self,
        mut menu: Menu,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let item = if menu.sub_open {
            let entries = menu.sub_entries(&self.kennel);
            menu.sub_selected
                .and_then(|i| entries.get(i).copied().flatten())
        } else {
            let entries = menu.entries(&self.kennel, &self.branches);
            menu.selected
                .and_then(|i| entries.get(i).copied().flatten())
        }
        .filter(|(_, enabled)| *enabled);
        // "move to" opens its folders and the menu stays.
        if let Some((Item::MoveMenu, _)) = item {
            menu.sub_open = true;
            let entries = menu.sub_entries(&self.kennel);
            menu.sub_selected = next_usable(&entries, None, 1);
            self.overlay = Some(Overlay::Menu(menu));
            cx.notify();
            return;
        }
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
                self.done("copied path".into(), cx);
            }
            Item::CopyResume => {
                let command = self.resume_command(index);
                cx.write_to_clipboard(ClipboardItem::new_string(command));
                self.done("copied resume command".into(), cx);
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
                self.done(format!("deleted {}{tabs}", fit(&name, 24)), cx);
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

    // Opens at once where it was asked for; it only fades on the way out
    // (render_popover_exit).
    pub(super) fn render_menu(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> AnyElement {
        let t = theme::tokens(cx).clone();
        let Some(Overlay::Menu(menu)) = &self.overlay else {
            return Empty.into_any_element();
        };
        let entries = menu.entries(&self.kennel, &self.branches);
        let main = lines(&entries, menu.selected, false, &self.kennel);
        let sub = menu
            .sub_open
            .then(|| {
                let at = entries
                    .iter()
                    .position(|e| matches!(e, Some((Item::MoveMenu, _))))?;
                let sub = menu.sub_entries(&self.kennel);
                Some((at, lines(&sub, menu.sub_selected, true, &self.kennel)))
            })
            .flatten();
        let room = window.viewport_size().width - menu.position.x;
        let look = MenuLook {
            position: menu.position,
            lines: main,
            sub,
            flip: room < px(MENU_WIDTH + SUB_WIDTH + 16.),
        };
        self.fx.popover.show(true);
        self.popover_out = Some(Leaving::Menu(look.clone()));
        let menu = draw_menu(&look, &t, Some(cx))
            .id("menu")
            .key_context(OVERLAY)
            .track_focus(&self.overlay_focus)
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
        div()
            .id("menu-catcher")
            .absolute()
            .inset_0()
            .on_any_mouse_down(cx.listener(|this, _, window, cx| this.close_overlay(window, cx)))
            .child(deferred(
                anchored()
                    .position(look.position)
                    .snap_to_window_with_margin(px(8.))
                    .child(menu),
            ))
            .into_any_element()
    }

    // A menu or the usage popover that just closed, fading out. It takes no
    // clicks, and one opened meanwhile takes its place at once.
    pub(super) fn render_popover_exit(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> Option<AnyElement> {
        if matches!(self.overlay, Some(Overlay::Menu(_) | Overlay::Usage)) {
            return None;
        }
        self.popover_out.as_ref()?;
        if self.fx.popover.shown() {
            self.fx.popover.hide(self.calm(cx));
            window.request_animation_frame();
        }
        if !self.fx.popover.visible() {
            self.popover_out = None;
            return None;
        }
        let t = theme::tokens(cx).clone();
        let opacity = self.fx.popover.opacity();
        let drawn = match self.popover_out.as_ref()? {
            Leaving::Menu(look) => anchored()
                .position(look.position)
                .snap_to_window_with_margin(px(8.))
                .child(draw_menu(look, &t, None))
                .into_any_element(),
            Leaving::Usage => self.usage_popover(&t, false, cx),
        };
        Some(
            div()
                .absolute()
                .inset_0()
                .opacity(opacity)
                .child(drawn)
                .into_any_element(),
        )
    }
}

// The menu's surface with its submenu beside it. With `cx` it is the open
// menu and its lines take the pointer; without, a picture of it fading out.
fn draw_menu(look: &MenuLook, t: &Tokens, mut cx: Option<&mut Context<Workspace>>) -> Div {
    let main: Vec<AnyElement> = look
        .lines
        .iter()
        .enumerate()
        .map(|(i, line)| draw_line(i, line, false, look.sub.is_some(), t, cx.as_deref_mut()))
        .collect();
    let sub = look.sub.as_ref().map(|(at, lines)| {
        // Lined up so its first folder sits level with "move to".
        let top: f32 = look.lines[..*at]
            .iter()
            .map(|l| {
                if l.item.is_some() {
                    H_MENU_ITEM
                } else {
                    SEPARATOR
                }
            })
            .sum();
        let rows: Vec<AnyElement> = lines
            .iter()
            .enumerate()
            .map(|(i, line)| draw_line(i, line, true, false, t, cx.as_deref_mut()))
            .collect();
        let surface = popover_surface(t).min_w(px(SUB_WIDTH)).children(rows);
        let place = div().absolute().top(px(top));
        if look.flip {
            place.right(relative(1.)).mr(px(-S4)).child(surface)
        } else {
            place.left(relative(1.)).ml(px(-S4)).child(surface)
        }
    });
    div()
        .relative()
        .occlude()
        .child(popover_surface(t).min_w(px(MENU_WIDTH)).children(main))
        .children(sub)
}

fn draw_line(
    index: usize,
    line: &Line,
    sub: bool,
    sub_open: bool,
    t: &Tokens,
    cx: Option<&mut Context<Workspace>>,
) -> AnyElement {
    let Some(item) = line.item else {
        return div()
            .my(px(S4))
            .mx(px(-S4))
            .h(px(1.))
            .bg(t.divider)
            .into_any_element();
    };
    let (text, mark) = match (line.enabled, item.danger()) {
        (false, _) => (t.text_disabled, t.text_disabled),
        (true, true) => (t.danger_text, t.danger_text),
        (true, false) => (t.text_primary, t.text_muted),
    };
    // The highlighted line; "move to" stays lit while its submenu is open.
    let lit = line.selected || (item == Item::MoveMenu && sub_open);
    let fill = if item.danger() {
        t.danger_soft
    } else {
        t.selected
    };
    let keys = item.keys();
    let id = if sub { "sub-item" } else { "menu-item" };
    let el = div()
        .id((id, index))
        .flex()
        .flex_none()
        .items_center()
        .gap(px(S8))
        .h(px(H_MENU_ITEM))
        .px(px(S8))
        .rounded(px(R_SM))
        .typ(Type::Body)
        .text_color(text)
        .when(lit && line.enabled, |el| el.bg(fill))
        .child(icon(item.icon(), 14., if lit { text } else { mark }))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .pr(px(S8))
                .child(line.label.clone()),
        )
        .when(!keys.is_empty(), |el| el.child(keycap(keys, t)))
        .when(item == Item::MoveMenu, |el| {
            el.child(icon("icons/chevron-right.svg", 14., t.text_muted))
        });
    let Some(cx) = cx.filter(|_| line.enabled) else {
        return el.into_any_element();
    };
    el.cursor_pointer()
        .on_mouse_move(cx.listener(move |this, _, _, cx| {
            let Some(Overlay::Menu(menu)) = &mut this.overlay else {
                return;
            };
            let before = (menu.selected, menu.sub_open, menu.sub_selected);
            if sub {
                menu.sub_selected = Some(index);
            } else {
                // Pointing at "move to" opens its folders; any other line
                // closes them.
                menu.selected = Some(index);
                menu.sub_open = item == Item::MoveMenu;
                if !menu.sub_open {
                    menu.sub_selected = None;
                }
            }
            if before != (menu.selected, menu.sub_open, menu.sub_selected) {
                cx.notify();
            }
        }))
        .on_click(cx.listener(move |this, _, window, cx| {
            if let Some(Overlay::Menu(mut menu)) = this.overlay.take() {
                if sub {
                    menu.sub_selected = Some(index);
                } else {
                    menu.selected = Some(index);
                    menu.sub_open = false;
                }
                this.activate_menu(menu, window, cx);
            }
        }))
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
    use super::{Entry, Item, next_usable, quote};

    #[test]
    fn quotes_only_what_the_shell_would_split() {
        assert_eq!(quote("/home/me/Coding/kennel"), "/home/me/Coding/kennel");
        assert_eq!(quote("/home/me/Open Source"), "'/home/me/Open Source'");
        assert_eq!(quote("it's"), r"'it'\''s'");
    }

    #[test]
    fn the_keys_skip_separators_and_disabled_lines() {
        let entries: Vec<Entry> = vec![
            Some((Item::Rename, true)),
            None,
            Some((Item::MoveUp, false)),
            Some((Item::Close, true)),
        ];
        assert_eq!(next_usable(&entries, None, 1), Some(0));
        assert_eq!(next_usable(&entries, Some(0), 1), Some(3));
        assert_eq!(next_usable(&entries, Some(3), 1), Some(0));
        assert_eq!(next_usable(&entries, None, -1), Some(3));
        assert_eq!(next_usable(&[None], None, 1), None);
    }
}
