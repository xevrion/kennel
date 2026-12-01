//! Workspaces on screen: the strip of them under the sidebar's header, the
//! switcher (the workspaces key), making, renaming, ordering and deleting
//! them, moving tabs and folders between them, and the slide from one to
//! the next. What each one holds lives in kennel::spaces and Kennel.
//!
//! Switching moves the keys at once. What you see slides: the sidebar's
//! list and the panes of the one coming in glide in from its side, as one
//! spring (Fx::space_shift), at their final sizes, so no terminal resizes
//! and no program hears anything.

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use kennel::text::fit;

use super::controls::{
    action_tooltip, divider, icon, icon_button, icon_button_on_lit, key_text, lit, on_lit, segment,
    segmented, sheet_header, tooltip, tooltip_delay, tooltip_keyed,
};
use super::fx::SlideKey;
use super::overlay::{LIST_PAD, MARK, MARK_GAP, ROW_X, palette_footer};
use super::sets::{Naming, SetForm};
use super::sidebar::DragTab;
use super::style::px;
use super::style::{H_PALETTE_ROW, H_SEGMENTED, INSET_X, R_SM, S2, S4, S6, S8, S10, Type};
use super::style::{ICON as ICON_MD, ICON_SM, TypeExt, design, text_width};
use super::theme::{self, Tokens, UI_AVG};
use super::workspace::{Overlay, Workspace};
use crate::actions::{
    DeleteWorkspace, NewWorkspace, NextWorkspace, PickWorkspace, PrevWorkspace, RenameWorkspace,
    ShowWorkspaces, WorkspaceAccount, WorkspaceDown, WorkspaceUp,
};
use crate::app::{Confirm, Instead, Keep, Kennel, MoveAsked, SpaceCount, SpaceMove, SpaceTo};
use crate::keys;

pub const ICON: &str = "icons/layers.svg";
const ROW: f32 = H_PALETTE_ROW;
// More than this many workspaces, or names too long for the sidebar, and
// the strip shows only the one on screen, with a way to the switcher.
const STRIP_MAX: usize = 4;
// The dot on a segment that says a tab there needs you.
const DOT: f32 = 6.;
const STRIP_X: f32 = S8;

// The workspace switcher: every workspace with what it holds, the one on
// screen first selected, and a new one at the end.
pub struct SpaceList {
    // A workspace by its place, or the list's length for "New workspace".
    selected: usize,
    scroll: ScrollHandle,
}

impl SpaceList {
    fn new(kennel: &Kennel) -> SpaceList {
        SpaceList {
            selected: kennel.space,
            scroll: ScrollHandle::new(),
        }
    }

    pub fn step(&mut self, step: isize, kennel: &Kennel) {
        let last = kennel.spaces.len() as isize;
        self.selected = (self.selected as isize + step).clamp(0, last) as usize;
    }
}

// "3 tabs, 2 awake, 1 waiting"; "No tabs".
pub(super) fn count_words(count: SpaceCount) -> String {
    if count.tabs == 0 {
        return "No tabs".into();
    }
    let tabs = match count.tabs {
        1 => "1 tab".to_string(),
        n => format!("{n} tabs"),
    };
    let mut parts = vec![tabs];
    if count.awake > 0 {
        parts.push(format!("{} awake", count.awake));
    }
    if count.waiting > 0 {
        parts.push(format!("{} waiting", count.waiting));
    }
    if count.unseen > 0 {
        parts.push(format!("{} finished", count.unseen));
    }
    parts.join(", ")
}

// What the pane area says in a workspace with nothing in it yet.
pub(super) fn empty_words(kennel: &Kennel) -> (String, String) {
    let name = (kennel.spaces.get(kennel.space)).map_or("", |s| s.name.as_str());
    (
        format!("Nothing in {} yet", fit(name, 24)),
        "Open a tab here, or drag one onto this workspace's name".into(),
    )
}

// The question before deleting a workspace: its name, and where what it
// holds goes. Never a tab closed.
pub(super) fn delete_words(kennel: &Kennel, id: &str) -> (String, String) {
    let Some(space) = kennel.spaces.iter().position(|s| s.id == id) else {
        return (String::new(), "It is gone already.".into());
    };
    let to = if space == 0 { 1 } else { 0 };
    let to = kennel.spaces.get(to).map_or("", |s| s.name.as_str());
    let tabs = kennel.space_count(space).tabs;
    let folders = (0..kennel.folders.len())
        .filter(|&f| kennel.folders[f].parent.is_none())
        .filter(|&f| kennel::spaces::folder_space(&kennel.spaces, &kennel.folders, f) == space)
        .count();
    let what = match (tabs, folders) {
        (0, 0) => return (kennel.spaces[space].name.clone(), "It has no tabs.".into()),
        (1, 0) => "Its tab moves".to_string(),
        (t, 0) => format!("Its {t} tabs move"),
        (0, 1) => "Its folder moves".to_string(),
        (0, f) => format!("Its {f} folders move"),
        (t, f) => {
            let tabs = if t == 1 { "tab" } else { "tabs" };
            let folders = if f == 1 { "folder" } else { "folders" };
            format!("Its {t} {tabs} and {f} {folders} move")
        }
    };
    (
        kennel.spaces[space].name.clone(),
        format!("{what} to {}. No tab closes.", fit(to, 24)),
    )
}

// The workspace a move goes to, by name.
fn to_name<'a>(kennel: &'a Kennel, to: &'a SpaceTo) -> &'a str {
    match to {
        SpaceTo::Id(id) => (kennel.spaces.iter().find(|s| s.id == *id)).map_or("", |s| &s.name),
        SpaceTo::New(name) => name.as_str(),
    }
}

// The variables a question names, and the verb that follows them.
fn vars_words(vars: &[&str]) -> (String, &'static str) {
    match vars {
        [] | [_] => (vars.join(""), "says"),
        [first @ .., last] => (format!("{} and {last}", first.join(", ")), "say"),
    }
}

// The question before moving whole folders instead of what was asked,
// which would leave its account: its title, body and yes button.
pub(super) fn instead_words(
    kennel: &Kennel,
    asked: &MoveAsked,
    instead: &Instead,
    to: &SpaceTo,
) -> (String, String, &'static str) {
    if instead.vars.is_empty() {
        return keep_move_words(kennel, asked, instead, to);
    }
    let (title, body, yes) = folder_move_words(kennel, asked, instead, to);
    match instead.keep.is_empty() {
        true => (title, body, yes),
        false => {
            let kept = super::accounts::keep_words(kennel, &instead.keep);
            (title, format!("{body} {kept}"), yes)
        }
    }
}

// A move that takes no tab out of its folder's account but into a
// workspace on another one: the tabs are kept on theirs.
fn keep_move_words(
    kennel: &Kennel,
    asked: &MoveAsked,
    instead: &Instead,
    to: &SpaceTo,
) -> (String, String, &'static str) {
    let keeps = &instead.keep;
    let name = |id: u64| kennel.by_id(id).map(|t| t.name()).unwrap_or_default();
    let title = match asked {
        MoveAsked::Tabs(tabs) => match tabs.as_slice() {
            [one] => format!("Move “{}” with its account?", fit(&name(*one), 30)),
            many => format!("Move these {} tabs with their accounts?", many.len()),
        },
        MoveAsked::Folder(id) => {
            let folder = kennel.folder(id).map_or(String::new(), |f| f.name.clone());
            format!("Move “{}” with its account?", fit(&folder, 30))
        }
    };
    let space = match to {
        SpaceTo::Id(id) => kennel.spaces.iter().position(|s| s.id == *id),
        SpaceTo::New(_) => None,
    };
    let on = space
        .and_then(|s| kennel.space_account_name(s))
        .unwrap_or_else(|| kennel::folders::OWN_ACCOUNT.to_string());
    let mut ids: Vec<u64> = keeps.iter().map(|k| k.tab).collect();
    ids.dedup();
    let (their, they, them) = match ids.len() {
        1 => ("Its session is", "it", "it"),
        _ => ("Their sessions are", "they", "them"),
    };
    let body = format!(
        "{their} on {}, and {} runs tabs on {on}, where {they} would not find {them}. {} No \
         tab closes.",
        super::accounts::on_words(keeps),
        fit(to_name(kennel, to), 24),
        super::accounts::keep_words(kennel, keeps),
    );
    (title, body, "Move")
}

// The question before moving whole folders instead of what was asked.
fn folder_move_words(
    kennel: &Kennel,
    asked: &MoveAsked,
    instead: &Instead,
    to: &SpaceTo,
) -> (String, String, &'static str) {
    let (var, says) = vars_words(&instead.vars);
    let to = fit(to_name(kennel, to), 24);
    let folder_name = |id: &str| {
        kennel
            .folder(id)
            .map_or(String::new(), |f| fit(&f.name, 24))
    };
    let first = instead
        .folders
        .first()
        .map_or(String::new(), |f| folder_name(f));
    let many = instead.folders.len() > 1;
    let yes = if many { "Move Folders" } else { "Move Folder" };
    let rest = match instead.rest.len() {
        0 => "",
        1 => " The other tab you picked moves too.",
        _ => " The other tabs you picked move too.",
    };
    let (title, body) = match asked {
        MoveAsked::Folder(id) => (
            format!("Move “{}” with the folder it is in?", folder_name(id)),
            format!(
                "A folder above it sets {var}, which {says} which account its tabs' \
                 sessions are in. Moved on its own, they would look for their sessions \
                 under another account and not find them. Move {first}, the folder it is \
                 in, to {to} whole instead. No tab closes."
            ),
        ),
        MoveAsked::Tabs(tabs) if many => (
            format!("Move these {} tabs with their folders?", tabs.len()),
            format!(
                "Their folders set {var}, which {says} which account each tab's session \
                 is in. Moved out of them, the tabs would look for their sessions under \
                 another account and not find them. Move the {} folders to {to} whole, \
                 with all their tabs, instead.{rest} No tab closes.",
                instead.folders.len()
            ),
        ),
        MoveAsked::Tabs(tabs) => {
            let title = match tabs.as_slice() {
                [one] => {
                    let name = kennel.by_id(*one).map(|t| t.name()).unwrap_or_default();
                    format!("Move “{}” with its folder?", fit(&name, 30))
                }
                _ => format!("Move these {} tabs with their folder?", tabs.len()),
            };
            let (who, what, it) = match tabs.len() {
                1 => ("the tab", "its session", "it"),
                _ => ("they", "their sessions", "them"),
            };
            (
                title,
                format!(
                    "The folder {first} sets {var}, which {says} which account a tab's \
                     session is in. Moved out of it, {who} would look for {what} under \
                     another account and not find {it}. Move the whole folder to {to}, \
                     with all its tabs, instead.{rest} No tab closes."
                ),
            )
        }
    };
    (title, body, yes)
}

// Whether every workspace's name fits the strip side by side, in design px,
// with the person mark of each one on another account.
fn strip_fits(names: &[(&str, bool)], width: f32) -> bool {
    if names.len() > STRIP_MAX {
        return false;
    }
    let room = width - 2. * STRIP_X - 2. * S2;
    let need: f32 = names
        .iter()
        .map(|&(name, account)| {
            let mark = if account { ICON_SM + S4 } else { 0. };
            text_width(name, UI_AVG) + 2. * S10 + DOT + S6 + mark
        })
        .sum::<f32>()
        + S2 * names.len().saturating_sub(1) as f32;
    need <= room
}

impl Workspace {
    // The workspaces key opens the switcher, and closes it again.
    pub(super) fn show_workspaces(
        &mut self,
        _: &ShowWorkspaces,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        match &self.overlay {
            Some(Overlay::Spaces(_)) => self.close_overlay(window, cx),
            _ => {
                if self.make_way(window, cx) {
                    self.open_workspaces(window, cx);
                }
            }
        }
    }

    pub(super) fn open_workspaces(&mut self, window: &mut Window, cx: &mut Context<Workspace>) {
        let list = SpaceList::new(&self.kennel);
        self.open_overlay(Overlay::Spaces(list), window, cx);
    }

    pub(super) fn next_workspace(
        &mut self,
        _: &NextWorkspace,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        self.step_workspace(1, window, cx);
    }

    pub(super) fn prev_workspace(
        &mut self,
        _: &PrevWorkspace,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        self.step_workspace(-1, window, cx);
    }

    // Round from the last to the first. With one workspace the key goes
    // on to the program in the tab.
    fn step_workspace(&mut self, step: isize, window: &mut Window, cx: &mut Context<Workspace>) {
        let n = self.kennel.spaces.len() as isize;
        if n < 2 {
            cx.propagate();
            return;
        }
        if self.make_way(window, cx) {
            let to = (self.kennel.space as isize + step).rem_euclid(n) as usize;
            self.go_to_space(to, window, cx);
        }
    }

    // The keys go to the other workspace's focused pane in this frame, and
    // its programs hear they have them; the slide starts when it is drawn
    // (watch_space).
    pub(super) fn go_to_space(
        &mut self,
        space: usize,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let before = self.kennel.tab().map(|t| t.id);
        if !self.kennel.switch_workspace(space) {
            return;
        }
        self.hand_focus(before, cx);
        self.clear_selection(cx);
        self.save(cx);
        self.focus_active(window, cx);
        cx.notify();
    }

    // The keys went from tab `before` to the one shown now, in another
    // workspace, after one was deleted or after the tab on screen moved to
    // another: the program in the old one hears
    // it lost them, the new one hears it has them and counts as seen.
    pub(super) fn hand_focus(&mut self, before: Option<u64>, cx: &mut Context<Workspace>) {
        let now = self.kennel.tab().map(|t| t.id);
        if now == before {
            return;
        }
        let old = before.and_then(|id| self.kennel.by_id(id));
        if let Some(view) = old.and_then(|t| t.view().cloned()) {
            view.read(cx).report_focus(false);
        }
        if let Some(tab) = self.kennel.tab() {
            let id = tab.id;
            if let Some(view) = tab.view() {
                view.read(cx).report_focus(true);
            }
            self.attention.seen_tab(id);
            self.shown.seen(id);
        }
    }

    // Called each frame before drawing: a workspace on screen that wasn't
    // last frame slides in from the side it sits on in the strip, whatever
    // brought it (a key, the strip, a notification, the tab that needs you).
    pub(super) fn watch_space(&mut self, calm: bool) {
        let k = &self.kennel;
        let now = k.spaces.get(k.space).map(|s| s.id.clone());
        if now == self.fx.space_seen {
            return;
        }
        let was = self.fx.space_seen.replace(now.unwrap_or_default());
        let Some(was) = was else {
            return;
        };
        if let Some(now) = k.spaces.get(k.space) {
            self.sidebar.switch_list(&was, &now.id);
        }
        let side = match k.spaces.iter().position(|s| s.id == was) {
            Some(old) if old > k.space => -1.,
            _ => 1.,
        };
        self.fx.slide_space(side, calm);
    }

    pub(super) fn pick_workspace(
        &mut self,
        pick: &PickWorkspace,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let space = pick.0.saturating_sub(1);
        if matches!(self.overlay, Some(Overlay::Spaces(_))) && space < self.kennel.spaces.len() {
            self.close_overlay(window, cx);
            self.go_to_space(space, window, cx);
        }
    }

    // Enter: the selected workspace, or a new one.
    pub(super) fn submit_workspaces(
        &mut self,
        list: SpaceList,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        self.overlay = Some(Overlay::Spaces(list));
        let selected = self.selected_space();
        self.close_overlay(window, cx);
        match selected {
            Some(space) => self.go_to_space(space, window, cx),
            None => self.ask_new_workspace(Vec::new(), None, window, cx),
        }
    }

    fn selected_space(&self) -> Option<usize> {
        match &self.overlay {
            Some(Overlay::Spaces(list)) => {
                Some(list.selected).filter(|&s| s < self.kennel.spaces.len())
            }
            _ => None,
        }
    }

    pub(super) fn new_workspace_key(
        &mut self,
        _: &NewWorkspace,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        if matches!(self.overlay, Some(Overlay::Spaces(_))) {
            self.ask_new_workspace(Vec::new(), None, window, cx);
        }
    }

    pub(super) fn rename_workspace_key(
        &mut self,
        _: &RenameWorkspace,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        if let Some(space) = self.selected_space() {
            self.ask_rename_workspace(space, window, cx);
        }
    }

    pub(super) fn workspace_account_key(
        &mut self,
        _: &WorkspaceAccount,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        if let Some(space) = self.selected_space() {
            self.open_space_accounts(space, window, cx);
        }
    }

    pub(super) fn delete_workspace_key(
        &mut self,
        _: &DeleteWorkspace,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        if let Some(space) = self.selected_space() {
            self.ask_delete_workspace(space, window, cx);
        }
    }

    pub(super) fn workspace_up(
        &mut self,
        _: &WorkspaceUp,
        _: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        self.reorder_selected(false, cx);
    }

    pub(super) fn workspace_down(
        &mut self,
        _: &WorkspaceDown,
        _: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        self.reorder_selected(true, cx);
    }

    // The selected workspace one place up or down; the selection goes with
    // it. The strip's thumb follows the one on screen.
    fn reorder_selected(&mut self, down: bool, cx: &mut Context<Workspace>) {
        let Some(space) = self.selected_space() else {
            return;
        };
        if !self.kennel.move_workspace(space, down) {
            return;
        }
        // The one on screen keeps its place in the strip, so the slide
        // must not mistake the move for a switch.
        self.fx.space_seen = self
            .kennel
            .spaces
            .get(self.kennel.space)
            .map(|s| s.id.clone());
        if let Some(Overlay::Spaces(list)) = &mut self.overlay {
            list.selected = if down { space + 1 } else { space - 1 };
        }
        self.save(cx);
        cx.notify();
    }

    // The name dialog for a new workspace. `tabs` or `folder` move there
    // once it is made, and it comes on screen.
    pub(super) fn ask_new_workspace(
        &mut self,
        tabs: Vec<u64>,
        folder: Option<String>,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let naming = Naming::NewSpace { tabs, folder };
        let form = SetForm::named(naming, String::new(), window, cx);
        self.open_overlay(Overlay::SetName(form), window, cx);
    }

    pub(super) fn ask_rename_workspace(
        &mut self,
        space: usize,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let Some(s) = self.kennel.spaces.get(space) else {
            return;
        };
        let naming = Naming::RenameSpace { id: s.id.clone() };
        let form = SetForm::named(naming, s.name.clone(), window, cx);
        self.open_overlay(Overlay::SetName(form), window, cx);
    }

    // The last workspace can't go, so there is nothing to ask.
    pub(super) fn ask_delete_workspace(
        &mut self,
        space: usize,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        if self.kennel.spaces.len() < 2 {
            self.toast("The last workspace stays".into(), false, cx);
            return;
        }
        if let Some(id) = self.kennel.spaces.get(space).map(|s| s.id.clone()) {
            let keep = self.kennel.delete_keeps(space);
            self.confirm(Confirm::DeleteWorkspace(id, keep), window, cx);
        }
    }

    // After the question: its tabs and folders move, and none closes.
    pub(super) fn delete_workspace(
        &mut self,
        id: &str,
        keep: &[Keep],
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let Some(space) = self.kennel.spaces.iter().position(|s| s.id == id) else {
            return;
        };
        let (name, said) = delete_words(&self.kennel, id);
        let before = self.kennel.tab().map(|t| t.id);
        if !self.kennel.delete_workspace(space) {
            return;
        }
        self.kennel.apply_keeps(keep);
        self.hand_focus(before, cx);
        self.save(cx);
        self.done(format!("Deleted {}. {said}", fit(&name, 24)), cx);
        self.focus_active(window, cx);
        cx.notify();
    }

    // From the name dialog. Returns what the toast says, nothing while a
    // move that would leave an account asks first: the workspace is made
    // only once you say yes, so cancelling leaves none behind.
    pub(super) fn make_workspace(
        &mut self,
        name: &str,
        tabs: &[u64],
        folder: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> String {
        // A workspace one past the last stands for the one this makes.
        let new = self.kennel.spaces.len();
        let plan = match folder {
            Some(folder) => self.kennel.plan_folder_move(folder, new),
            None if !tabs.is_empty() => self.kennel.plan_tabs_move(tabs, new),
            None => SpaceMove::Nothing,
        };
        if let SpaceMove::Ask(_, instead) = plan {
            let asked = match folder {
                Some(folder) => MoveAsked::Folder(folder.to_string()),
                None => MoveAsked::Tabs(tabs.to_vec()),
            };
            let to = SpaceTo::New(name.trim().to_string());
            self.confirm(
                Confirm::MoveFolderInstead { asked, instead, to },
                window,
                cx,
            );
            return String::new();
        }
        let space = self.kennel.new_workspace(name);
        let name = self.kennel.spaces[space].name.clone();
        let to = self.kennel.spaces[space].id.clone();
        match folder {
            Some(folder) => self.move_folder_to_space(folder, &to, window, cx),
            None if !tabs.is_empty() => self.move_tabs_to_space(tabs, space, window, cx),
            None => {}
        }
        self.go_to_space(space, window, cx);
        self.save(cx);
        format!("Made the workspace {}", fit(&name, 24))
    }

    // Moves tabs to another workspace, each alone: it leaves its pane and
    // its folder and keeps running. A claude or codex tab whose folder gives
    // it its account would not find its session moved alone, so that asks
    // to move the whole folders instead, naming every such tab's, and moves
    // nothing until you say.
    pub(super) fn move_tabs_to_space(
        &mut self,
        ids: &[u64],
        space: usize,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let Some(to) = self.kennel.spaces.get(space).map(|s| s.id.clone()) else {
            return;
        };
        // Tabs already there stay out of it, both of the question and of
        // the toast.
        let ids = match self.kennel.plan_tabs_move(ids, space) {
            SpaceMove::Nothing => return,
            SpaceMove::Ask(ids, instead) => {
                let ask = Confirm::MoveFolderInstead {
                    asked: MoveAsked::Tabs(ids),
                    instead,
                    to: SpaceTo::Id(to),
                };
                self.confirm(ask, window, cx);
                return;
            }
            SpaceMove::Alone(ids) => ids,
        };
        let before = self.kennel.tab().map(|t| t.id);
        let mut moved = Vec::new();
        for &id in &ids {
            if self.kennel.move_to_workspace(id, space).is_some() {
                moved.push(id);
            }
        }
        if moved.is_empty() {
            return;
        }
        self.clear_selection(cx);
        self.save(cx);
        let name = fit(&self.kennel.spaces[space].name, 24);
        let what = match moved.as_slice() {
            [one] => self
                .kennel
                .by_id(*one)
                .map(|t| t.name())
                .unwrap_or_default(),
            many => format!("{} tabs", many.len()),
        };
        self.done(format!("Moved {} to {name}", fit(&what, 24)), cx);
        if self.kennel.tab().map(|t| t.id) != before {
            self.hand_focus(before, cx);
            self.focus_active(window, cx);
        }
        cx.notify();
    }

    // A folder, the folders inside it and all their tabs, which keep their
    // variables and so their accounts. A folder inside another leaves it
    // for the top, and the variables the outer one gives: when that would
    // take a tab out of its account, it asks to move the top folder.
    pub(super) fn move_folder_to_space(
        &mut self,
        folder: &str,
        to: &str,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let Some(space) = self.kennel.spaces.iter().position(|s| s.id == to) else {
            return;
        };
        let Some(name) = self.kennel.folder(folder).map(|f| f.name.clone()) else {
            return;
        };
        // A folder already there moves nothing, so asks nothing.
        match self.kennel.plan_folder_move(folder, space) {
            SpaceMove::Nothing => return,
            SpaceMove::Ask(_, instead) => {
                let ask = Confirm::MoveFolderInstead {
                    asked: MoveAsked::Folder(folder.to_string()),
                    instead,
                    to: SpaceTo::Id(to.to_string()),
                };
                self.confirm(ask, window, cx);
                return;
            }
            SpaceMove::Alone(_) => {}
        }
        let before = self.kennel.tab().map(|t| t.id);
        self.kennel.move_folder_to_workspace(folder, space);
        self.save(cx);
        let to = fit(&self.kennel.spaces[space].name, 24);
        self.done(format!("Moved {} to {to}", fit(&name, 24)), cx);
        if self.kennel.tab().map(|t| t.id) != before {
            self.hand_focus(before, cx);
            self.focus_active(window, cx);
        }
        cx.notify();
    }

    // After the question: the top folders move whole, and what else was
    // picked alone. A workspace made for the move is made now, and comes
    // on screen.
    pub(super) fn move_instead(
        &mut self,
        instead: &Instead,
        to: SpaceTo,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let (space, made) = match &to {
            SpaceTo::Id(id) => match self.kennel.spaces.iter().position(|s| s.id == *id) {
                Some(space) => (space, false),
                None => return,
            },
            SpaceTo::New(name) => (self.kennel.new_workspace(name), true),
        };
        let before = self.kennel.tab().map(|t| t.id);
        let moved = self.kennel.move_instead(instead, space);
        self.clear_selection(cx);
        self.save(cx);
        let name = fit(&self.kennel.spaces[space].name, 24);
        let what = match instead.folders.as_slice() {
            [one] => self
                .kennel
                .folder(one)
                .map_or(String::new(), |f| fit(&f.name, 24)),
            many => format!("{} folders", many.len()),
        };
        let tabs = match moved {
            1 => "1 tab".to_string(),
            n => format!("{n} tabs"),
        };
        let said = if made {
            format!("Made the workspace {name} and moved {what} there, {tabs}")
        } else {
            format!("Moved {what} to {name}, {tabs}")
        };
        self.done(said, cx);
        if made {
            self.go_to_space(space, window, cx);
        } else if self.kennel.tab().map(|t| t.id) != before {
            self.hand_focus(before, cx);
            self.focus_active(window, cx);
        }
        cx.notify();
    }

    // Tabs dragged from the list onto a workspace's segment in the strip.
    fn drop_on_space(&mut self, space: usize, window: &mut Window, cx: &mut Context<Workspace>) {
        let Some(drag) = self.sidebar.drag.take() else {
            return;
        };
        // The lifted row glides back from where it was let go, as a drop
        // in the list lets it (drop_row).
        if let Some(y) = drag.y {
            self.motion.rows.release(&drag.what, design(y - drag.grab));
        }
        if drag.tabs.is_empty() {
            return;
        }
        self.move_tabs_to_space(&drag.tabs, space, window, cx);
    }

    // The strip under the sidebar's header, once there are two workspaces:
    // a segmented control of them by name, its thumb gliding to the one on
    // screen, each with a dot while a tab there needs you or finished
    // unseen. Too many or too long for the sidebar, it is the one on
    // screen alone, which opens the switcher.
    pub(super) fn render_space_strip(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> Option<AnyElement> {
        if self.kennel.spaces.len() < 2 {
            return None;
        }
        let t = theme::tokens(cx).clone();
        let accounts: Vec<Option<String>> = (0..self.kennel.spaces.len())
            .map(|s| self.kennel.space_account_name(s))
            .collect();
        let names: Vec<(&str, bool)> = (self.kennel.spaces.iter().zip(&accounts))
            .map(|(s, a)| (s.name.as_str(), a.is_some()))
            .collect();
        let fits = strip_fits(&names, self.sidebar.width);
        let strip = div().flex().flex_none().px(px(STRIP_X)).pb(px(S6));
        if !fits {
            return Some(
                strip
                    .child(self.render_space_button(&t, cx))
                    .into_any_element(),
            );
        }
        let chosen = Some(self.kennel.space);
        let slide = self.slide(SlideKey::Workspaces, chosen, window, cx);
        let counts: Vec<SpaceCount> = (0..self.kennel.spaces.len())
            .map(|s| self.kennel.space_count(s))
            .collect();
        let accent = t.accent_soft;
        let segments = (self.kennel.spaces.iter().enumerate()).map(|(s, space)| {
            let count = counts[s];
            let dot = space_dot(count, false, &t);
            let words = match &accounts[s] {
                Some(account) => format!(
                    "{}, on the {account} account ({}): {}",
                    space.name,
                    self.kennel.space_account_dirs(s),
                    count_words(count)
                ),
                None => format!("{}: {}", space.name, count_words(count)),
            };
            let chosen = s == self.kennel.space;
            let person = accounts[s].as_ref().map(|_| {
                let color = if chosen { t.text_primary } else { t.text_muted };
                icon(crate::assets::USER, ICON_SM, color)
            });
            let mark = match (person, dot) {
                (None, dot) => dot,
                (Some(person), dot) => Some(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(S4))
                        .child(person)
                        .children(dot)
                        .into_any_element(),
                ),
            };
            segment(("space", s), space.name.clone(), mark, chosen, &t)
                .flex_1()
                .min_w_0()
                .tooltip(tooltip(words, None))
                .tooltip_show_delay(tooltip_delay())
                .drag_over::<DragTab>(move |s, _, _, _| s.bg(accent))
                .on_drop(cx.listener(move |this, _: &DragTab, window, cx| {
                    this.drop_on_space(s, window, cx)
                }))
                .on_click(cx.listener(move |this, e: &ClickEvent, window, cx| {
                    if !this.idle() {
                        return;
                    }
                    if e.click_count() == 2 {
                        this.ask_rename_workspace(s, window, cx);
                    } else {
                        this.go_to_space(s, window, cx);
                    }
                }))
        });
        Some(
            strip
                .child(segmented(segments, &slide, &t).flex_1().min_w_0())
                .into_any_element(),
        )
    }

    // The strip with no room for every name: the one on screen, a dot while
    // another needs you, and a chevron, which opens the switcher.
    fn render_space_button(&self, t: &Tokens, cx: &mut Context<Workspace>) -> AnyElement {
        let k = &self.kennel;
        let name = k.spaces[k.space].name.clone();
        let elsewhere = (0..k.spaces.len())
            .filter(|&s| s != k.space)
            .map(|s| k.space_count(s))
            .fold(SpaceCount::default(), |a, c| SpaceCount {
                waiting: a.waiting + c.waiting,
                unseen: a.unseen + c.unseen,
                ..a
            });
        let label = format!("Workspace {name}. Every workspace");
        // A pop-up button, as Settings' font choice is: a raised pill.
        super::controls::raised_pill("space-button", Role::Button, label, t)
            .flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .gap(px(S6))
            .h(px(H_SEGMENTED))
            .px(px(S8))
            .tooltip(action_tooltip("Every workspace", "workspaces"))
            .tooltip_show_delay(tooltip_delay())
            .on_click(cx.listener(|this, _, window, cx| {
                if this.idle() {
                    this.open_workspaces(window, cx);
                }
            }))
            .child(icon(ICON, ICON_SM, t.text_muted))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .typ(Type::Small)
                    .text_color(t.text_primary)
                    .child(name),
            )
            .children(space_dot(elsewhere, false, t))
            .child(icon("icons/chevron-down.svg", ICON_SM, t.text_muted))
            .into_any_element()
    }

    pub(super) fn render_spaces(&mut self, cx: &mut Context<Workspace>) -> AnyElement {
        let t = theme::tokens(cx).clone();
        let Some(Overlay::Spaces(list)) = &self.overlay else {
            return Empty.into_any_element();
        };
        let selected = list.selected;
        let mut rows: Vec<AnyElement> = (0..self.kennel.spaces.len())
            .map(|s| self.space_row(s, s == selected, &t, cx))
            .collect();
        rows.push(self.new_space_row(selected == self.kennel.spaces.len(), &t, cx));
        div()
            .flex()
            .flex_col()
            .min_h_0()
            .child(sheet_header(ICON, "Workspaces", &t).pr(px(ROW_X)))
            .child(
                div()
                    .flex_none()
                    .child(divider(false, &t))
                    .child(super::scroll::elastic(
                        "spaces-band",
                        &list.scroll,
                        div()
                            .id("spaces-list")
                            .track_scroll(&list.scroll)
                            .flex()
                            .flex_col()
                            .p(px(LIST_PAD))
                            .max_h(px(ROW * 10.))
                            .overflow_y_scroll()
                            .children(rows),
                    )),
            )
            // Its keys (n, r, a, delete, shift with an arrow) are on the key
            // sheet and the rows' buttons; the foot says how many there are.
            .child(palette_footer(
                spaces_count(self.kennel.spaces.len()),
                None,
                &t,
            ))
            .into_any_element()
    }

    // Its number, its name, what it holds, and buttons to rename and delete
    // it; the one on screen says so.
    fn space_row(
        &self,
        s: usize,
        selected: bool,
        t: &Tokens,
        cx: &mut Context<Workspace>,
    ) -> AnyElement {
        let space = &self.kennel.spaces[s];
        let count = self.kennel.space_count(s);
        let here = s == self.kennel.space;
        // The number that jumps to it, as quiet text the way a menu names a key.
        let on = |rest: Hsla| on_lit(selected, rest, t);
        let number = (s < 9).then(|| key_text(&(s + 1).to_string(), on(t.text_muted)));
        // On the lit row its buttons wear the accent's ink too.
        let button =
            |id: (&'static str, usize), path: &'static str, label: &'static str| match selected {
                true => icon_button_on_lit(id, path, label, t),
                false => icon_button(id, path, label, t),
            };
        let group = SharedString::from(format!("space-row-{s}"));
        let last = self.kennel.spaces.len() < 2;
        div()
            .id(("space-row", s))
            .group(group.clone())
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(MARK_GAP))
            .w_full()
            .h(px(ROW))
            .px(px(INSET_X))
            .rounded(px(R_SM))
            .when(selected, |el| lit(el, t))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .justify_center()
                    .w(px(MARK + S6))
                    .children(number),
            )
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .items_baseline()
                    .gap(px(S8))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .typ(Type::Body)
                            .text_color(on(t.text_primary))
                            .when(here, |el| el.font_weight(FontWeight::MEDIUM))
                            .child(space.name.clone()),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .typ(Type::Small)
                            .text_color(on(t.text_muted))
                            .child(count_words(count)),
                    )
                    .children(self.kennel.space_account_name(s).map(|name| {
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .gap(px(S4))
                            .typ(Type::Small)
                            .text_color(on(t.text_muted))
                            .child("·")
                            .child(icon(crate::assets::USER, ICON_SM, on(t.text_muted)))
                            .child(fit(&name, 16))
                    })),
            )
            .children(space_dot(count, selected, t))
            .when(here, |el| {
                el.child(
                    div()
                        .flex_none()
                        .typ(Type::Small)
                        .text_color(on(t.text_muted))
                        .child("On screen"),
                )
            })
            .child(
                div()
                    .flex()
                    .flex_none()
                    .gap(px(S2))
                    .invisible()
                    .when(selected, |el| el.visible())
                    .group_hover(group, |s| s.visible())
                    .child(
                        button(("space-account", s), crate::assets::USER, "Account")
                            .tooltip(tooltip_keyed("Account", keys::fixed("a")))
                            .tooltip_show_delay(tooltip_delay())
                            .on_click(cx.listener(move |this, _, window, cx| {
                                cx.stop_propagation();
                                this.open_space_accounts(s, window, cx);
                            })),
                    )
                    .child(
                        button(("space-rename", s), crate::assets::PENCIL, "Rename")
                            .tooltip(tooltip_keyed("Rename", keys::fixed("r")))
                            .tooltip_show_delay(tooltip_delay())
                            .on_click(cx.listener(move |this, _, window, cx| {
                                cx.stop_propagation();
                                this.ask_rename_workspace(s, window, cx);
                            })),
                    )
                    .when(!last, |el| {
                        el.child(
                            button(("space-delete", s), crate::assets::TRASH, "Delete")
                                .tooltip(tooltip_keyed("Delete", keys::fixed("delete")))
                                .tooltip_show_delay(tooltip_delay())
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    cx.stop_propagation();
                                    this.ask_delete_workspace(s, window, cx);
                                })),
                        )
                    }),
            )
            .on_mouse_move(cx.listener(move |this, _, _, cx| {
                if let Some(Overlay::Spaces(list)) = &mut this.overlay
                    && list.selected != s
                {
                    list.selected = s;
                    cx.notify();
                }
            }))
            .on_click(cx.listener(move |this, _, window, cx| {
                if let Some(Overlay::Spaces(mut list)) = this.overlay.take() {
                    list.selected = s;
                    this.submit_workspaces(list, window, cx);
                }
            }))
            .into_any_element()
    }

    fn new_space_row(&self, selected: bool, t: &Tokens, cx: &mut Context<Workspace>) -> AnyElement {
        let at = self.kennel.spaces.len();
        div()
            .id("space-new")
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(MARK_GAP))
            .w_full()
            .h(px(ROW))
            .px(px(INSET_X))
            .rounded(px(R_SM))
            .when(selected, |el| lit(el, t))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .justify_center()
                    .w(px(MARK + S6))
                    .child(icon(
                        "icons/plus.svg",
                        ICON_MD,
                        on_lit(selected, t.text_muted, t),
                    )),
            )
            .child(
                div()
                    .flex_1()
                    .typ(Type::Body)
                    .text_color(on_lit(selected, t.text_secondary, t))
                    .child("New Workspace"),
            )
            .on_mouse_move(cx.listener(move |this, _, _, cx| {
                if let Some(Overlay::Spaces(list)) = &mut this.overlay
                    && list.selected != at
                {
                    list.selected = at;
                    cx.notify();
                }
            }))
            .on_click(cx.listener(|this, _, window, cx| {
                this.close_overlay(window, cx);
                this.ask_new_workspace(Vec::new(), None, window, cx);
            }))
            .into_any_element()
    }
}

// The dot on a workspace: amber while a tab there waits on you, muted while
// one finished unseen, none otherwise. Amber means only waiting.
fn space_dot(count: SpaceCount, lit: bool, t: &Tokens) -> Option<AnyElement> {
    let color = if count.waiting == 0 && count.unseen == 0 {
        return None;
    } else if lit {
        // Amber and the unseen tone both sink into the accent.
        t.accent_fg
    } else if count.waiting > 0 {
        t.warn
    } else {
        t.done
    };
    Some(
        div()
            .flex_none()
            .size(px(DOT))
            .rounded_full()
            .bg(color)
            .ml(px(S4 - S2))
            .into_any_element(),
    )
}

// "1 workspace", "3 workspaces": the workspaces palette's foot.
fn spaces_count(n: usize) -> String {
    match n {
        1 => "1 workspace".into(),
        n => format!("{n} workspaces"),
    }
}

#[cfg(test)]
mod tests {
    use super::{
        DOT, S2, S6, S10, STRIP_X, SpaceCount, UI_AVG, count_words, instead_words, strip_fits,
    };
    use crate::app::{Instead, Kennel, MoveAsked, SpaceTo};

    #[test]
    fn the_question_names_every_variable_and_folder_it_is_about() {
        let missing = std::path::PathBuf::from("/nonexistent/kennel-state");
        let (mut k, _) = Kennel::load(missing, "/home/me".into(), "/".into());
        let work = k.new_folder("work");
        let play = k.new_folder("play");
        let to = SpaceTo::New("Side".into());
        let one = Instead {
            folders: vec![work.clone()],
            rest: vec![9],
            vars: vec!["CLAUDE_CONFIG_DIR"],
            keep: Vec::new(),
        };
        let (title, body, yes) = instead_words(&k, &MoveAsked::Tabs(vec![1, 9]), &one, &to);
        assert_eq!(title, "Move these 2 tabs with their folder?");
        assert!(body.starts_with("The folder work sets CLAUDE_CONFIG_DIR, which says"));
        assert!(body.contains("to Side"), "{body}");
        assert!(
            body.contains("The other tab you picked moves too."),
            "{body}"
        );
        assert_eq!(yes, "Move Folder");
        let both = Instead {
            folders: vec![work, play.clone()],
            rest: Vec::new(),
            vars: vec!["CLAUDE_CONFIG_DIR", "CODEX_HOME"],
            keep: Vec::new(),
        };
        let (title, body, yes) = instead_words(&k, &MoveAsked::Tabs(vec![1, 2]), &both, &to);
        assert_eq!(title, "Move these 2 tabs with their folders?");
        assert!(
            body.starts_with("Their folders set CLAUDE_CONFIG_DIR and CODEX_HOME, which say"),
            "{body}"
        );
        assert!(body.contains("Move the 2 folders to Side"), "{body}");
        assert_eq!(yes, "Move Folders");
        let (title, _, _) = instead_words(&k, &MoveAsked::Folder(play), &one, &to);
        assert_eq!(title, "Move “play” with the folder it is in?");
    }

    // The moves are decided by Kennel::plan_tabs_move and plan_folder_move
    // (tested in app.rs); no test can drive the window, so this holds the
    // UI to asking them, and to doing nothing when they say so.
    #[test]
    fn moves_to_a_workspace_go_by_what_kennel_plans() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/ui/workspaces.rs");
        let text = std::fs::read_to_string(path).unwrap();
        let code = &text[..text.find("#[cfg(test)]").unwrap()];
        let body = |name: &str| {
            let at = code.find(name).unwrap_or_else(|| panic!("no {name}"));
            let rest = &code[at..];
            rest[..rest.find("\n    }\n").unwrap()].to_string()
        };
        let tabs = body("pub(super) fn move_tabs_to_space(");
        assert!(tabs.contains("match self.kennel.plan_tabs_move(ids, space) {"));
        assert!(tabs.contains("SpaceMove::Nothing => return,"));
        assert!(!tabs.contains("tabs_instead"));
        let folder = body("pub(super) fn move_folder_to_space(");
        assert!(folder.contains("match self.kennel.plan_folder_move(folder, space) {"));
        assert!(folder.contains("SpaceMove::Nothing => return,"));
        assert!(!folder.contains("folder_instead"));
        let drop = body("fn drop_on_space(");
        assert!(drop.contains("self.move_tabs_to_space(&drag.tabs, space, window, cx);"));
        // Window › Next workspace closes a sheet that gives way instead of
        // doing nothing, and with one workspace the key goes on.
        let step = body("fn step_workspace(");
        assert!(step.contains("if n < 2 {\n            cx.propagate();"));
        assert!(step.contains("if self.make_way(window, cx) {"));
        assert!(!step.contains("self.idle()"));
    }

    #[test]
    fn a_workspace_says_what_it_holds() {
        assert_eq!(count_words(SpaceCount::default()), "No tabs");
        let count = SpaceCount {
            tabs: 3,
            awake: 2,
            waiting: 1,
            unseen: 0,
        };
        assert_eq!(count_words(count), "3 tabs, 2 awake, 1 waiting");
        let one = SpaceCount {
            tabs: 1,
            ..SpaceCount::default()
        };
        assert_eq!(count_words(one), "1 tab");
    }

    #[test]
    fn the_strip_shows_names_side_by_side_only_while_they_fit() {
        let plain = |names: &[&'static str]| -> Vec<(&'static str, bool)> {
            names.iter().map(|&n| (n, false)).collect()
        };
        assert!(strip_fits(&plain(&["Main", "Side"]), 248.));
        assert!(!strip_fits(
            &plain(&["Main", "A much longer name", "Another long one"]),
            248.
        ));
        assert!(!strip_fits(&plain(&["a", "b", "c", "d", "e"]), 600.));
        // The person mark of a workspace on another account takes room too.
        let room = 2. * STRIP_X + 2. * S2 + 2. * (UI_AVG * 7. + 2. * S10 + DOT + S6) + S2;
        assert!(strip_fits(&plain(&["Personal", "Company"]), room + UI_AVG));
        // CJK names as many characters long draw twice as wide.
        assert!(!strip_fits(
            &plain(&["個人の仕事の場所", "会社の仕事場"]),
            room + UI_AVG
        ));
        assert!(!strip_fits(
            &[("Personal", false), ("Company", true)],
            room + UI_AVG
        ));
    }
}
