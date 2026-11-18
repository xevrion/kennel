//! Which account a workspace or folder runs claude and codex on: the short
//! list the switcher's person button (and `a` there) and the folder menu's
//! "Account…" open, and the questions asked before a change would take a
//! tab off the account its session is on. The rules live in Kennel
//! (trial, keeps_for, apply_keeps); this is where they are asked and said.

use std::collections::BTreeMap;

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use kennel::folders::{FolderAt, OWN_ACCOUNT};
use kennel::paths::tilde;
use kennel::provider::Provider;
use kennel::text::fit;

use super::controls::{accent_bar, divider, hint, icon, sheet_header};
use super::forms::EnvFor;
use super::overlay::{LIST_PAD, MARK, MARK_GAP, ROW_X};
use super::style::px;
use super::style::{H_LIST_ROW, ICON_SM, INSET_X, R_SM, S8, S16, Type, TypeExt};
use super::theme::{self, Tokens};
use super::workspace::{Overlay, Workspace};
use crate::app::{AccountChange, Confirm, Keep, KeepIn, Kennel, Pick, Shift};

const ROW: f32 = H_LIST_ROW;
const FOOTER: f32 = 36.;

// The account list: kennel's own, every other account kennel knows, the
// one in use marked, and "Another account…" last.
pub struct AccountList {
    pub target: EnvFor,
    pub rows: Vec<(Pick, String)>,
    pub current: Pick,
    // A row by its place, or rows.len() for "Another account…".
    pub selected: usize,
}

impl AccountList {
    fn new(target: EnvFor, kennel: &Kennel) -> AccountList {
        let rows = kennel.accounts_to_pick();
        let current = match &target {
            EnvFor::Space(id) => {
                let space = kennel.spaces.iter().position(|s| s.id == *id).unwrap_or(0);
                kennel.space_pick(space)
            }
            EnvFor::Folder(id) => kennel.folder_pick(id),
        };
        let selected = rows.iter().position(|(p, _)| *p == current).unwrap_or(0);
        AccountList {
            target,
            rows,
            current,
            selected,
        }
    }

    pub fn step(&mut self, step: isize) {
        let last = self.rows.len() as isize;
        self.selected = (self.selected as isize + step).clamp(0, last) as usize;
    }

    // Where a row's account keeps sessions, as the list says it.
    fn dirs(pick: &Pick, kennel: &Kennel) -> String {
        let own = kennel::launch::Roots::new(&kennel.home, &[]);
        let roots = match pick {
            Pick::Own => &own,
            Pick::Account(roots) => roots,
        };
        let shown: Vec<String> = [Provider::Claude, Provider::Codex]
            .into_iter()
            .filter(|&p| *pick == Pick::Own || roots.dir(p) != own.dir(p))
            .filter_map(|p| roots.dir(p).map(|d| tilde(d, &kennel.home)))
            .collect();
        shown.join(", ")
    }
}

// The name a workspace or folder goes by in the list's title.
fn target_name(kennel: &Kennel, target: &EnvFor) -> String {
    match target {
        EnvFor::Space(id) => {
            (kennel.spaces.iter().find(|s| s.id == *id)).map_or(String::new(), |s| s.name.clone())
        }
        EnvFor::Folder(id) => kennel.folder(id).map_or(String::new(), |f| f.name.clone()),
    }
}

// "3 tabs", "1 tab".
fn tabs_count(n: usize) -> String {
    match n {
        1 => "1 tab".into(),
        n => format!("{n} tabs"),
    }
}

// How the tabs are kept, for a question: "2 in a folder called default,
// and the folder api keeps default too". Each account once.
pub(super) fn keep_words(kennel: &Kennel, keeps: &[Keep]) -> String {
    let mut accounts: Vec<&str> = Vec::new();
    for keep in keeps {
        if !accounts.contains(&keep.account.as_str()) {
            accounts.push(&keep.account);
        }
    }
    let folder_name = |id: &str| {
        kennel
            .folder(id)
            .map_or(String::new(), |f| fit(&f.name, 24))
    };
    let mut parts: Vec<String> = Vec::new();
    for account in &accounts {
        let mine = keeps.iter().filter(|k| k.account == *account);
        let mut into: Vec<(String, bool, usize)> = Vec::new();
        let mut tops: Vec<String> = Vec::new();
        for keep in mine {
            let (name, made) = match &keep.into {
                KeepIn::Top(id) => {
                    let name = folder_name(id);
                    if !tops.contains(&name) {
                        tops.push(name);
                    }
                    continue;
                }
                KeepIn::Folder(id) => (folder_name(id), false),
                KeepIn::New(name) => (fit(name, 24), true),
            };
            match into.iter_mut().find(|(n, m, _)| *n == name && *m == made) {
                Some(entry) => entry.2 += 1,
                None => into.push((name, made, 1)),
            }
        }
        for (name, made, n) in into {
            let what = if made {
                "a folder called"
            } else {
                "the folder"
            };
            parts.push(format!("{n} in {what} {name}"));
        }
        for top in tops {
            let too = if parts.is_empty() { "" } else { " too" };
            parts.push(format!("the folder {top} keeps {account}{too}"));
        }
    }
    let list = match parts.as_slice() {
        [] => String::new(),
        [one] => one.clone(),
        [first @ .., last] => format!("{}, and {last}", first.join(", ")),
    };
    let on = match accounts.as_slice() {
        [one] => format!("on {one}"),
        _ => "on their own accounts".into(),
    };
    format!("kennel keeps them {on}: {list}.")
}

// The accounts the kept tabs' sessions are on, said once: "the default
// account", "the work and default accounts".
pub(super) fn on_words(keeps: &[Keep]) -> String {
    let mut names: Vec<&str> = Vec::new();
    for keep in keeps {
        if !names.contains(&keep.account.as_str()) {
            names.push(&keep.account);
        }
    }
    match names.as_slice() {
        [one] => format!("the {one} account"),
        [first @ .., last] => format!("the {} and {last} accounts", first.join(", ")),
        [] => String::new(),
    }
}

// Changing a workspace's account: its title, body and yes button.
pub(super) fn keep_accounts_words(
    kennel: &Kennel,
    space: &str,
    env: &BTreeMap<String, String>,
    keeps: &[Keep],
) -> (String, String) {
    let name = (kennel.spaces.iter().find(|s| s.id == space)).map_or("", |s| s.name.as_str());
    let tabs = {
        let mut ids: Vec<u64> = keeps.iter().map(|k| k.tab).collect();
        ids.dedup();
        ids.len()
    };
    let new = new_account_name(kennel, space, env);
    let title = match on_words(keeps).strip_prefix("the ") {
        Some(rest) if keeps.iter().all(|k| k.account == keeps[0].account) => {
            let account = rest.trim_end_matches(" account");
            format!("Keep {} on {account}?", tabs_count(tabs))
        }
        _ => format!("Keep {} on their accounts?", tabs_count(tabs)),
    };
    let (their, them) = match tabs {
        1 => ("Its session is", "it"),
        _ => ("Their sessions are", "them"),
    };
    let body = format!(
        "{their} on {}, and on {new} they would not find {them}. {} New tabs in {} run on \
         {new}. No tab closes.",
        on_words(keeps),
        keep_words(kennel, keeps),
        fit(name, 24),
    );
    (title, body)
}

// What a workspace's account would be called with these variables: the
// name the account goes by already, else the workspace's.
fn new_account_name(kennel: &Kennel, space: &str, env: &BTreeMap<String, String>) -> String {
    let index = kennel.spaces.iter().position(|s| s.id == space);
    let own = kennel::launch::Roots::new(&kennel.home, &[]);
    let vars: Vec<(String, String)> = (env.iter())
        .map(|(k, v)| {
            (
                k.clone(),
                kennel::paths::expand_home(v, &kennel.home)
                    .display()
                    .to_string(),
            )
        })
        .collect();
    let roots = kennel::launch::Roots::new(&kennel.home, &vars);
    if roots == own {
        return OWN_ACCOUNT.into();
    }
    kennel
        .pick_name(&Pick::Account(roots))
        .or_else(|| index.map(|i| kennel.spaces[i].name.clone()))
        .unwrap_or_default()
}

// A question about tabs a sidebar change would take off their account:
// title, body and the yes button. Nothing is kept for them; they wait at
// launch until they are back on it (Kennel::account_check).
pub(super) fn leave_words(
    kennel: &Kennel,
    tabs: &[u64],
    var: &str,
    change: &AccountChange,
) -> (String, String, &'static str) {
    let folder = |id: &str| {
        kennel
            .folder(id)
            .map_or(String::new(), |f| fit(&f.name, 24))
    };
    // The account the first of them is on now, which they keep while
    // they run and wait for at their next start.
    let old = (tabs.first())
        .and_then(|&id| kennel.by_id(id))
        .and_then(|tab| kennel.tab_account(tab))
        .map_or_else(|| "their".to_string(), |l| format!("the {}", l.name));
    let (has, it, they) = match tabs.len() {
        1 => ("has its session", "it", "it"),
        _ => ("have their sessions", "them", "they"),
    };
    let shifts_body = |what: String| {
        format!(
            "{what} {has} on {old} account. With {var} changed {they} would look for \
             {it} on another account and not find {it}, so kennel won't start {it} until \
             {they} are back on it. The sessions stay on disk."
        )
    };
    let count = match tabs.len() {
        1 => "1 tab".to_string(),
        n => format!("{n} tabs"),
    };
    match change {
        AccountChange::Tabs { .. } => {
            let title = match tabs {
                [one] => {
                    let name = kennel.by_id(*one).map(|t| t.name()).unwrap_or_default();
                    format!("Take “{}” out of its account?", fit(&name, 30))
                }
                _ => "Take these tabs out of their account?".to_string(),
            };
            (
                title,
                format!(
                    "Its folder sets {var}, which says which account its session is in. \
                     Out of it, the tab would look for its session under another account \
                     and not find it. The session stays on disk, and moving the tab back \
                     finds it again."
                ),
                "Move anyway",
            )
        }
        AccountChange::FolderEnv { id, .. } => (
            format!("Change {}'s account?", folder(id)),
            shifts_body(format!("{count} in it")),
            "Change anyway",
        ),
        AccountChange::DeleteFolder(id) => (
            format!("Delete {}?", folder(id)),
            shifts_body(format!("{count} in it and in the folders inside it")),
            "Delete anyway",
        ),
        AccountChange::PlaceFolder { id, .. } => (
            format!("Move {} out of its account?", folder(id)),
            shifts_body(format!("{count} in it")),
            "Move anyway",
        ),
    }
}

// The tabs and the first variable of shifts.
fn shift_ids(shifts: &[Shift]) -> (Vec<u64>, &'static str) {
    let ids = shifts.iter().map(|s| s.tab).collect();
    (ids, shifts.first().map_or("", |s| s.var))
}

impl Workspace {
    pub(super) fn open_accounts(
        &mut self,
        target: EnvFor,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let list = AccountList::new(target, &self.kennel);
        self.open_overlay(Overlay::Accounts(list), window, cx);
    }

    // The switcher's person button and `a` there: the highlighted
    // workspace's list.
    pub(super) fn open_space_accounts(
        &mut self,
        space: usize,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        if let Some(id) = self.kennel.spaces.get(space).map(|s| s.id.clone()) {
            self.open_accounts(EnvFor::Space(id), window, cx);
        }
    }

    // Enter or a click on a row: its account, or the environment dialog
    // for "Another account…".
    pub(super) fn submit_accounts(
        &mut self,
        list: AccountList,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let picked = list.rows.get(list.selected).map(|(p, _)| p.clone());
        let target = list.target.clone();
        self.overlay = Some(Overlay::Accounts(list));
        self.close_overlay(window, cx);
        let Some(pick) = picked else {
            match target {
                EnvFor::Space(id) => {
                    if let Some(space) = self.kennel.spaces.iter().position(|s| s.id == id) {
                        self.open_space_env(space, window, cx);
                    }
                }
                EnvFor::Folder(id) => self.open_env(id, window, cx),
            }
            return;
        };
        let name = self.kennel.pick_name(&pick).unwrap_or_default();
        match target {
            EnvFor::Space(id) => {
                let Some(space) = self.kennel.spaces.iter().position(|s| s.id == id) else {
                    return;
                };
                let env = self.kennel.space_env_with(space, &pick);
                self.change_space_env(id, env, name, window, cx);
            }
            EnvFor::Folder(id) => {
                let env = self.kennel.folder_env_with(&id, &pick);
                self.change_folder_env(id, env, name, None, window, cx);
            }
        }
    }

    // A workspace's variables, from its list or its dialog: tabs whose
    // sessions are on the account it leaves are kept there, after one
    // question (Kennel::keeps_for).
    pub(super) fn change_space_env(
        &mut self,
        id: String,
        env: BTreeMap<String, String>,
        account: String,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let Some(space) = self.kennel.spaces.iter().position(|s| s.id == id) else {
            return;
        };
        let keeps = {
            let (env, account) = (env.clone(), account.clone());
            self.kennel
                .keeps_for(move |k| k.set_space_env(space, env, &account))
        };
        if keeps.is_empty() {
            self.set_space_env(&id, env, &account, &[], cx);
            return;
        }
        let ask = Confirm::KeepAccounts {
            space: id,
            env,
            account,
            keeps,
        };
        self.confirm(ask, window, cx);
    }

    // After the question, or with nothing to ask.
    pub(super) fn set_space_env(
        &mut self,
        id: &str,
        env: BTreeMap<String, String>,
        account: &str,
        keeps: &[Keep],
        cx: &mut Context<Workspace>,
    ) {
        let Some(space) = self.kennel.spaces.iter().position(|s| s.id == id) else {
            return;
        };
        self.kennel.set_space_env(space, env, account);
        self.kennel.apply_keeps(keeps);
        self.save(cx);
        let name = fit(&self.kennel.spaces[space].name, 24);
        let on = match self.kennel.space_pick(space) {
            Pick::Own => OWN_ACCOUNT.to_string(),
            pick => self.kennel.pick_name(&pick).unwrap_or_default(),
        };
        let kept = match keeps.len() {
            0 => String::new(),
            n => format!(", and keeps {} on {}", tabs_count(n), on_words(keeps)),
        };
        self.done(format!("{name} runs new tabs on {on}{kept}"), cx);
        cx.notify();
    }

    // A folder's variables and account name, from its dialog or its list.
    // A claude or codex tab that would look for its session under another
    // account asks first; `typed` is the dialog's text, which "Keep it"
    // brings back.
    pub(super) fn change_folder_env(
        &mut self,
        id: String,
        env: BTreeMap<String, String>,
        account: String,
        typed: Option<(String, String)>,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let shifts = {
            let (id, env) = (id.clone(), env.clone());
            self.kennel
                .account_shifts(move |k| k.set_folder_env(&id, env))
        };
        if shifts.is_empty() {
            self.set_folder_env(&id, env, &account, cx);
            return;
        }
        let (tabs, var) = shift_ids(&shifts);
        self.parked_env = typed.map(|(text, name)| (id.clone(), text, name));
        let change = AccountChange::FolderEnv { id, env, account };
        self.confirm(Confirm::LeaveAccount { tabs, var, change }, window, cx);
    }

    fn set_folder_env(
        &mut self,
        id: &str,
        env: BTreeMap<String, String>,
        account: &str,
        cx: &mut Context<Workspace>,
    ) {
        let count = env.len();
        self.kennel.set_folder_env(id, env);
        self.kennel.set_folder_account(id, account);
        self.save(cx);
        let saved = match count {
            0 => "Folder environment cleared".to_string(),
            1 => "Saved 1 variable. New tabs in the folder get it".to_string(),
            n => format!("Saved {n} variables. New tabs in the folder get them"),
        };
        self.done(saved, cx);
        cx.notify();
    }

    // The folder menu's delete. Deleting closes nothing, so it asks only
    // when a tab in it would look for its session under another account.
    pub(super) fn ask_delete_folder(
        &mut self,
        id: String,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let shifts = {
            let id = id.clone();
            self.kennel.account_shifts(move |k| {
                k.delete_folder(&id);
            })
        };
        if shifts.is_empty() {
            self.delete_folder_now(&id, cx);
            return;
        }
        let (tabs, var) = shift_ids(&shifts);
        let change = AccountChange::DeleteFolder(id);
        self.confirm(Confirm::LeaveAccount { tabs, var, change }, window, cx);
    }

    // A folder moved inside its workspace (up, down, out, dragged), asking
    // first when that takes a tab off its account. Returns whether it
    // moved now.
    pub(super) fn place_folder_asking(
        &mut self,
        id: String,
        at: FolderAt,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> bool {
        let shifts = {
            let (id, at) = (id.clone(), at.clone());
            self.kennel.account_shifts(move |k| {
                k.place_folder(&id, &at);
            })
        };
        if shifts.is_empty() {
            return self.kennel.place_folder(&id, &at);
        }
        let (tabs, var) = shift_ids(&shifts);
        let change = AccountChange::PlaceFolder { id, at };
        self.confirm(Confirm::LeaveAccount { tabs, var, change }, window, cx);
        false
    }

    // The answer to Confirm::LeaveAccount. "Keep it" changes nothing, and
    // brings the environment dialog back as it was typed.
    pub(super) fn answer_leave_account(
        &mut self,
        tabs: Vec<u64>,
        change: AccountChange,
        yes: bool,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let parked = self.parked_env.take();
        if !yes {
            if let (AccountChange::FolderEnv { id, .. }, Some((folder, text, name))) =
                (&change, parked)
                && *id == folder
            {
                self.open_env_with(folder, text, name, window, cx);
            }
            return;
        }
        match change {
            AccountChange::Tabs { group, before } => {
                if self.kennel.place_all(&tabs, group, before) {
                    self.save(cx);
                }
            }
            AccountChange::FolderEnv { id, env, account } => {
                self.set_folder_env(&id, env, &account, cx);
            }
            AccountChange::DeleteFolder(id) => self.delete_folder_now(&id, cx),
            AccountChange::PlaceFolder { id, at } => {
                if self.kennel.place_folder(&id, &at) {
                    self.save(cx);
                }
            }
        }
        cx.notify();
    }

    pub(super) fn render_accounts(&mut self, cx: &mut Context<Workspace>) -> AnyElement {
        let t = theme::tokens(cx).clone();
        let Some(Overlay::Accounts(list)) = &self.overlay else {
            return Empty.into_any_element();
        };
        let title = format!(
            "Account for {}",
            fit(&target_name(&self.kennel, &list.target), 30)
        );
        let selected = list.selected;
        let mut rows: Vec<AnyElement> = (list.rows.iter().enumerate())
            .map(|(i, (pick, name))| {
                let dirs = AccountList::dirs(pick, &self.kennel);
                let current = *pick == list.current;
                self.account_row(i, name.clone(), dirs, current, i == selected, &t, cx)
            })
            .collect();
        let other = list.rows.len();
        rows.push(self.account_row(
            other,
            "Another account…".into(),
            String::new(),
            false,
            selected == other,
            &t,
            cx,
        ));
        let hints = [hint("enter", "Pick", &t), hint("esc", "Close", &t)]
            .map(IntoElement::into_any_element);
        div()
            .flex()
            .flex_col()
            .min_h_0()
            .child(sheet_header(crate::assets::USER, title, &t).pr(px(ROW_X)))
            .child(
                div().flex_none().child(divider(false, &t)).child(
                    div()
                        .id("accounts-list")
                        .flex()
                        .flex_col()
                        .p(px(LIST_PAD))
                        .max_h(px(ROW * 10.))
                        .overflow_y_scroll()
                        .children(rows),
                ),
            )
            .child(
                div().flex_none().child(divider(false, &t)).child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(S16))
                        .h(px(FOOTER))
                        .px(px(ROW_X))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .typ(Type::Small)
                                .text_color(t.text_muted)
                                .child("New tabs here run on the one you pick"),
                        )
                        .children(hints),
                ),
            )
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn account_row(
        &self,
        i: usize,
        name: String,
        dirs: String,
        current: bool,
        selected: bool,
        t: &Tokens,
        cx: &mut Context<Workspace>,
    ) -> AnyElement {
        let pressed = t.selected_hover;
        div()
            .id(("account-row", i))
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(MARK_GAP))
            .w_full()
            .h(px(ROW))
            .px(px(INSET_X))
            .rounded(px(R_SM))
            .cursor_pointer()
            .when(selected, |el| el.bg(t.selected).child(accent_bar(ROW, t)))
            .active(move |s| s.bg(pressed))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .justify_center()
                    .w(px(MARK))
                    .child(icon(crate::assets::USER, ICON_SM, t.text_muted)),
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
                            .text_color(t.text_primary)
                            .when(current, |el| el.font_weight(FontWeight::SEMIBOLD))
                            .child(name),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .typ(Type::Small)
                            .text_color(t.text_muted)
                            .child(dirs),
                    ),
            )
            .when(current, |el| {
                el.child(
                    div()
                        .flex_none()
                        .typ(Type::Small)
                        .text_color(t.text_muted)
                        .child("In use"),
                )
            })
            .on_click(cx.listener(move |this, _, window, cx| {
                if let Some(Overlay::Accounts(mut list)) = this.overlay.take() {
                    list.selected = i;
                    this.submit_accounts(list, window, cx);
                }
            }))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::keep_words;
    use crate::app::{Keep, KeepIn, Kennel};

    #[test]
    fn the_question_says_how_each_tab_is_kept() {
        let missing = std::path::PathBuf::from("/nonexistent/kennel-state");
        let (mut k, _) = Kennel::load(missing, "/home/me".into(), "/".into());
        let api = k.new_folder("api");
        let keep = |tab, into| Keep {
            tab,
            var: "CLAUDE_CONFIG_DIR",
            value: String::new(),
            account: "default".into(),
            into,
        };
        let keeps = [
            keep(1, KeepIn::New("default".into())),
            keep(2, KeepIn::New("default".into())),
            keep(3, KeepIn::Top(api)),
        ];
        assert_eq!(
            keep_words(&k, &keeps),
            "kennel keeps them on default: 2 in a folder called default, and the folder \
             api keeps default too."
        );
    }
}
