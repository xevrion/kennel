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

use super::controls::{Named, divider, icon, lit, on_lit, sheet_header};
use super::forms::{EnvFor, EnvForm};
use super::overlay::{LIST_PAD, MARK, MARK_GAP, ROW_X, palette_footer_with};
use super::style::px;
use super::style::{H_PALETTE_ROW, ICON, INSET_X, R_SM, S2, S4, S6, S8, Type, TypeExt};
use super::theme::{self, Tokens};
use super::workspace::{Overlay, Workspace};
use crate::app::{AccountChange, Confirm, Keep, KeepIn, Kennel, Pick, Shift};

const ROW: f32 = H_PALETTE_ROW;

// The account list: kennel's own, every other account kennel knows, the
// one in use marked, then "Add account…" and "Another account…" last.
pub struct AccountList {
    pub target: EnvFor,
    pub rows: Vec<(Pick, String)>,
    pub current: Pick,
    // A row by its place, rows.len() for "Add account…", or one more for
    // "Another account…".
    pub selected: usize,
    scroll: ScrollHandle,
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
            scroll: ScrollHandle::new(),
        }
    }

    pub fn step(&mut self, step: isize) {
        let last = self.rows.len() as isize + 1;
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
    let one = distinct_tabs(keeps) == 1;
    let mut parts: Vec<String> = Vec::new();
    for account in &accounts {
        let mine = keeps.iter().filter(|k| k.account == *account);
        let mut into: Vec<(String, bool, usize)> = Vec::new();
        let mut tops: Vec<String> = Vec::new();
        for keep in mine {
            let (name, made) = match &keep.into {
                KeepIn::Set(id) => {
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
            // One tab needs no count: "Kennel keeps it on work, in a folder
            // called work."
            parts.push(match one {
                true => format!("in {what} {name}"),
                false => format!("{n} in {what} {name}"),
            });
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
    if one {
        let sep = if list.starts_with("in ") { "," } else { ":" };
        return format!("Kennel keeps it {on}{sep} {list}.");
    }
    format!("Kennel keeps them {on}: {list}.")
}

// How many tabs the keeps are for.
fn distinct_tabs(keeps: &[Keep]) -> usize {
    let mut ids: Vec<u64> = keeps.iter().map(|k| k.tab).collect();
    ids.sort_unstable();
    ids.dedup();
    ids.len()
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

// Changing a workspace's account: its title and body.
pub(super) fn keep_accounts_words(
    kennel: &Kennel,
    space: &str,
    env: &BTreeMap<String, String>,
    keeps: &[Keep],
) -> (String, String) {
    let name = (kennel.spaces.iter().find(|s| s.id == space)).map_or("", |s| s.name.as_str());
    let new = new_account_name(kennel, space, env);
    let title = format!("Change {}'s account?", fit(name, 24));
    let body = format!(
        "{} {} New tabs in {} run on {new}. No tab closes.",
        kept_body(distinct_tabs(keeps), &on_words(keeps), &new),
        keep_words(kennel, keeps),
        fit(name, 24),
    );
    (title, body)
}

// Running new tabs on another account: its title and body.
pub(super) fn new_tabs_words(kennel: &Kennel, name: &str, keeps: &[Keep]) -> (String, String) {
    let name = fit(name, 24);
    let title = format!("Run new tabs on {name}?");
    let body = format!(
        "{} {} New tabs in every workspace that sets no account run on {name}. No tab closes.",
        kept_body(distinct_tabs(keeps), &on_words(keeps), &name),
        keep_words(kennel, keeps),
    );
    (title, body)
}

// The first sentence of keep_accounts_words, for `n` tabs on `on` (from
// on_words) that would not find their sessions on `new`.
pub(super) fn kept_body(n: usize, on: &str, new: &str) -> String {
    match n {
        1 => format!("1 tab has its session on {on}, and on {new} it would not find it."),
        n => {
            format!("{n} tabs have their sessions on {on}, and on {new} they would not find them.")
        }
    }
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
// launch until they are back on it (Kennel::moved).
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
    // The accounts they are on now, which they keep while they run and
    // wait for at their next start.
    let mut names: Vec<String> = Vec::new();
    for tab in tabs.iter().filter_map(|&id| kennel.by_id(id)) {
        if let Some(label) = kennel.tab_account(tab)
            && !names.contains(&label.name)
        {
            names.push(label.name);
        }
    }
    let on = match names.as_slice() {
        [one] => format!("the {one} account"),
        [] => "their account".to_string(),
        _ => "their own accounts".to_string(),
    };
    let n = tabs.len();
    let count = match n {
        1 => "1 tab".to_string(),
        n => format!("{n} tabs"),
    };
    match change {
        AccountChange::Tabs { .. } | AccountChange::Step { .. } | AccountChange::NewFolder(_) => {
            let title = match tabs {
                [one] => {
                    let name = kennel.by_id(*one).map(|t| t.name()).unwrap_or_default();
                    format!("Take “{}” out of its account?", fit(&name, 30))
                }
                _ => "Take these tabs out of their account?".to_string(),
            };
            (title, moved_body(n, &on), "Move Anyway")
        }
        AccountChange::FolderEnv { id, .. } => (
            format!("Change {}'s account?", folder(id)),
            changed_body(&format!("{count} in it"), n, &on, var),
            "Change Anyway",
        ),
        AccountChange::DeleteFolder(id) => (
            format!("Delete {}?", folder(id)),
            changed_body(
                &format!("{count} in it and in the folders inside it"),
                n,
                &on,
                var,
            ),
            "Delete Anyway",
        ),
        AccountChange::PlaceFolder { id, .. } => (
            format!("Move {} out of its account?", folder(id)),
            changed_body(&format!("{count} in it"), n, &on, var),
            "Move Anyway",
        ),
    }
}

// A folder's variable changing under `what`, `n` tabs on `on`.
pub(super) fn changed_body(what: &str, n: usize, on: &str, var: &str) -> String {
    match n {
        1 => format!(
            "{what} has its session on {on}. With {var} changed it would look for its \
             session under another account and not find it, so Kennel won't start it until \
             it is back on that account. The session stays on disk."
        ),
        _ => {
            let back = match on.starts_with("the ") {
                true => "that account",
                false => "their accounts",
            };
            format!(
                "{what} have their sessions on {on}. With {var} changed they would look for \
                 their sessions under another account and not find them, so Kennel won't \
                 start them until they are back on {back}. The sessions stay on disk."
            )
        }
    }
}

// `n` tabs on `on` moved, by a drag, a menu or the keys, to where they
// would run on another account: out of a folder that gives theirs, into
// one that gives another, or loose in a workspace on another.
pub(super) fn moved_body(n: usize, on: &str) -> String {
    match n {
        1 => format!(
            "Its session is on {on}. Where it goes it would run on another account and not \
             find its session, so Kennel won't start it until it is back. The session stays \
             on disk, and moving the tab back finds it again."
        ),
        _ => format!(
            "Their sessions are on {on}. Where they go they would run on another account \
             and not find their sessions, so Kennel won't start them until they are back. \
             The sessions stay on disk, and moving the tabs back finds them again."
        ),
    }
}

// The question "Move to new folder" asks first, if any: it names only the
// tabs whose account changes, and all of `tabs` move once you say.
pub(super) fn new_folder_ask(kennel: &mut Kennel, tabs: &[u64]) -> Option<Confirm> {
    let shifts = kennel.account_shifts(|k| {
        k.move_to_new_folder(tabs);
    });
    if shifts.is_empty() {
        return None;
    }
    let (leaving, var) = shift_ids(&shifts);
    Some(Confirm::LeaveAccount {
        tabs: leaving,
        var,
        change: AccountChange::NewFolder(tabs.to_vec()),
    })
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
        let list_add = list.selected == list.rows.len();
        let target = list.target.clone();
        self.overlay = Some(Overlay::Accounts(list));
        self.close_overlay(window, cx);
        // "Add account…": Settings › Accounts with the form open.
        if picked.is_none() && list_add {
            self.open_settings_at(super::settings::Section::Accounts, window, cx);
            self.open_account_form(None, String::new(), window, cx);
            return;
        }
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
                self.change_space_env(id, env, name, None, window, cx);
            }
            EnvFor::Folder(id) => {
                let env = self.kennel.folder_env_with(&id, &pick);
                self.change_folder_env(id, env, name, None, window, cx);
            }
        }
    }

    // A workspace's variables, from its list or its dialog: tabs whose
    // sessions are on the account it leaves are kept there, after one
    // question (Kennel::keeps_for). `typed` is the dialog's text, which
    // "Keep it" brings back, as for a folder.
    pub(super) fn change_space_env(
        &mut self,
        id: String,
        env: BTreeMap<String, String>,
        account: String,
        typed: Option<(String, String)>,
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
        let target = EnvFor::Space(id.clone());
        self.parked_env = typed.map(|(text, name)| (target, text, name));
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
        let target = EnvFor::Folder(id.clone());
        self.parked_env = typed.map(|(text, name)| (target, text, name));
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
            1 => "Saved 1 variable. New tabs in the folder get it.".to_string(),
            n => format!("Saved {n} variables. New tabs in the folder get them."),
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

    // A tab one place up or down, from the keys or its menu. At a folder's
    // edge it steps out of the folder or into the next, which asks first
    // when its session would be under another account there.
    pub(super) fn step_tab_asking(
        &mut self,
        id: u64,
        step: isize,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let shifts = self.kennel.account_shifts(move |k| {
            k.step_tab(id, step);
        });
        if shifts.is_empty() {
            if self.kennel.step_tab(id, step) {
                self.save(cx);
            }
            cx.notify();
            return;
        }
        let (tabs, var) = shift_ids(&shifts);
        let change = AccountChange::Step { tab: id, step };
        self.confirm(Confirm::LeaveAccount { tabs, var, change }, window, cx);
    }

    // The environment dialog back as it was typed before a question, when
    // it was asked from there for `target`.
    fn reopen_env(
        &mut self,
        target: EnvFor,
        parked: Option<(EnvFor, String, String)>,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let Some((from, text, name)) = parked.filter(|(from, ..)| *from == target) else {
            return;
        };
        let form = EnvForm::new(from, text, name, window, cx);
        self.open_overlay(Overlay::Env(form), window, cx);
    }

    // The answer to Confirm::KeepAccounts. "Keep it" changes nothing, and
    // brings the workspace's environment dialog back as it was typed.
    pub(super) fn answer_keep_accounts(
        &mut self,
        ask: Confirm,
        yes: bool,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let parked = self.parked_env.take();
        let Confirm::KeepAccounts {
            space,
            env,
            account,
            keeps,
        } = ask
        else {
            return;
        };
        if yes {
            self.set_space_env(&space, env, &account, &keeps, cx);
        } else {
            self.reopen_env(EnvFor::Space(space), parked, window, cx);
        }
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
            if let AccountChange::FolderEnv { id, .. } = &change {
                self.reopen_env(EnvFor::Folder(id.clone()), parked, window, cx);
            }
            return;
        }
        // Asked about already, so the save after the change doesn't say
        // they moved (Workspace::save).
        self.kennel.asked_off(&tabs);
        match change {
            AccountChange::Tabs {
                tabs: moved,
                group,
                before,
            } => {
                if self.kennel.place_all(&moved, group, before) {
                    self.save(cx);
                }
            }
            AccountChange::Step { tab, step } => {
                if self.kennel.step_tab(tab, step) {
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
            AccountChange::NewFolder(moved) => self.make_folder_now(&moved, window, cx),
        }
        cx.notify();
    }

    pub(super) fn render_accounts(&mut self, cx: &mut Context<Workspace>) -> AnyElement {
        let t = theme::tokens(cx).clone();
        let Some(Overlay::Accounts(list)) = &self.overlay else {
            return Empty.into_any_element();
        };
        let name = fit(&target_name(&self.kennel, &list.target), 30);
        let title = format!("Account for {name}");
        let selected = list.selected;
        let mut rows: Vec<AnyElement> = (list.rows.iter().enumerate())
            .map(|(i, (pick, name))| {
                let line = Line {
                    mark: crate::assets::USER,
                    name: name.clone(),
                    detail: AccountList::dirs(pick, &self.kennel),
                    path: true,
                    current: *pick == list.current,
                };
                self.account_row(i, line, i == selected, &t, cx)
            })
            .collect();
        // The two ways to an account the list doesn't have, set apart
        // from the accounts by a line.
        rows.push(
            div()
                .flex_none()
                .py(px(S4))
                .px(px(S6))
                .child(divider(false, &t))
                .into_any_element(),
        );
        let add = list.rows.len();
        rows.push(self.account_row(
            add,
            Line {
                mark: "icons/plus.svg",
                name: "Add Account…".into(),
                detail: "By name, signed in inside a tab".into(),
                path: false,
                current: false,
            },
            selected == add,
            &t,
            cx,
        ));
        let other = add + 1;
        rows.push(self.account_row(
            other,
            Line {
                mark: "icons/settings-2.svg",
                name: "Another Account…".into(),
                detail: "By its variables, like CLAUDE_CONFIG_DIR".into(),
                path: false,
                current: false,
            },
            selected == other,
            &t,
            cx,
        ));
        let kind = match list.target {
            EnvFor::Space(_) => "this workspace",
            EnvFor::Folder(_) => "this folder",
        };
        div()
            .flex()
            .flex_col()
            .min_h_0()
            .child(sheet_header(crate::assets::USER, title, &t).pr(px(ROW_X)))
            .child(
                div()
                    .flex_none()
                    .child(divider(false, &t))
                    .child(super::scroll::elastic(
                        "accounts-band",
                        &list.scroll,
                        div()
                            .id("accounts-list")
                            .track_scroll(&list.scroll)
                            .list_box("Accounts")
                            .flex()
                            .flex_col()
                            .gap(px(S2))
                            .p(px(LIST_PAD))
                            .max_h(px(ROW * 10.))
                            .overflow_y_scroll()
                            .children(rows),
                    )),
            )
            .child(palette_footer_with(
                div()
                    .truncate()
                    .typ(Type::Small)
                    .text_color(t.text_muted)
                    .child(format!("New tabs in {kind} run on the one you pick")),
                None,
                &t,
            ))
            .into_any_element()
    }

    // One row of the list: its mark, its name, where it keeps sessions or
    // what it does, and a check on the one in use, in a place every row
    // keeps so the words never move.
    fn account_row(
        &self,
        i: usize,
        line: Line,
        selected: bool,
        t: &Tokens,
        cx: &mut Context<Workspace>,
    ) -> AnyElement {
        let said = match line.current {
            true => format!("{}, in use", line.name),
            false => line.name.clone(),
        };
        let on = |rest: Hsla| on_lit(selected, rest, t);
        let detail = div()
            .min_w_0()
            .truncate()
            .text_color(on(t.text_muted))
            .map(|el| match line.path {
                true => el.typ(Type::Mono),
                false => el.typ(Type::Small),
            })
            .child(line.detail);
        // Lit in the accent where the keys or the pointer are, as the quick
        // switcher's and the workspaces' rows are.
        div()
            .id(("account-row", i))
            .option(selected)
            .aria_label(said)
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .w_full()
            .h(px(ROW))
            .gap(px(MARK_GAP))
            .px(px(INSET_X))
            .rounded(px(R_SM))
            .typ(Type::Small)
            .when(selected, |el| lit(el, t))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .justify_center()
                    .w(px(MARK))
                    .child(icon(line.mark, ICON, on(t.text_muted))),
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
                            .flex_none()
                            .max_w(relative(0.6))
                            .truncate()
                            .typ(Type::Body)
                            .text_color(on(t.text_primary))
                            .child(line.name),
                    )
                    .child(detail),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .justify_center()
                    .w(px(MARK))
                    .when(line.current, |el| {
                        el.child(icon("icons/check.svg", ICON, on(t.accent_text)))
                    }),
            )
            .on_mouse_move(cx.listener(move |this, _, _, cx| {
                if let Some(Overlay::Accounts(list)) = &mut this.overlay
                    && list.selected != i
                {
                    list.selected = i;
                    cx.notify();
                }
            }))
            .on_click(cx.listener(move |this, _, window, cx| {
                if let Some(Overlay::Accounts(mut list)) = this.overlay.take() {
                    list.selected = i;
                    this.submit_accounts(list, window, cx);
                }
            }))
            .into_any_element()
    }
}

// What a row of the account list shows.
struct Line {
    mark: &'static str,
    name: String,
    detail: String,
    // The detail is a path, set in mono.
    path: bool,
    current: bool,
}

#[cfg(test)]
mod tests {
    use super::{
        changed_body, keep_accounts_words, keep_words, kept_body, leave_words, moved_body,
        new_folder_ask,
    };
    use crate::app::{AccountChange, Confirm, Keep, KeepIn, Kennel};
    use kennel::state::TabSpec;
    use std::collections::BTreeMap;

    #[test]
    fn one_tab_is_it_and_more_are_they() {
        let var = "CLAUDE_CONFIG_DIR";
        assert_eq!(
            changed_body("1 tab in it", 1, "the work account", var),
            "1 tab in it has its session on the work account. With CLAUDE_CONFIG_DIR \
             changed it would look for its session under another account and not find it, \
             so Kennel won't start it until it is back on that account. The session stays \
             on disk."
        );
        assert_eq!(
            changed_body("2 tabs in it", 2, "their own accounts", var),
            "2 tabs in it have their sessions on their own accounts. With CLAUDE_CONFIG_DIR \
             changed they would look for their sessions under another account and not find \
             them, so Kennel won't start them until they are back on their accounts. The \
             sessions stay on disk."
        );
        assert_eq!(
            moved_body(1, "the work account"),
            "Its session is on the work account. Where it goes it would run on another \
             account and not find its session, so Kennel won't start it until it is back. \
             The session stays on disk, and moving the tab back finds it again."
        );
        assert!(moved_body(3, "the work account").starts_with("Their sessions are on"));
        assert_eq!(
            kept_body(1, "the default account", "work"),
            "1 tab has its session on the default account, and on work it would not find it."
        );
        assert_eq!(
            kept_body(2, "the default account", "work"),
            "2 tabs have their sessions on the default account, and on work they would not \
             find them."
        );
    }

    #[test]
    fn a_workspace_question_for_one_tab() {
        let missing = std::path::PathBuf::from("/nonexistent/kennel-state");
        let (mut k, _) = Kennel::load(missing, "/home/me".into(), "/".into());
        let keeps = [Keep {
            tab: 1,
            var: "CLAUDE_CONFIG_DIR",
            value: "~/.claude-work".into(),
            account: "work".into(),
            into: KeepIn::New("work".into()),
        }];
        assert_eq!(
            keep_words(&k, &keeps),
            "Kennel keeps it on work, in a folder called work."
        );
        let api = k.new_folder("api");
        let kept = |into| {
            [Keep {
                into,
                ..keeps[0].clone()
            }]
        };
        assert_eq!(
            keep_words(&k, &kept(KeepIn::Folder(api.clone()))),
            "Kennel keeps it on work, in the folder api."
        );
        assert_eq!(
            keep_words(&k, &kept(KeepIn::Set(api))),
            "Kennel keeps it on work: the folder api keeps work."
        );
        let space = k.spaces[0].id.clone();
        let (title, body) = keep_accounts_words(&k, &space, &BTreeMap::new(), &keeps);
        let name = &k.spaces[0].name;
        assert_eq!(title, format!("Change {name}'s account?"));
        assert_eq!(
            body,
            format!(
                "1 tab has its session on the work account, and on default it would not find \
                 it. Kennel keeps it on work, in a folder called work. New tabs in {name} run \
                 on default. No tab closes."
            )
        );
    }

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
            keep(3, KeepIn::Set(api)),
        ];
        assert_eq!(
            keep_words(&k, &keeps),
            "Kennel keeps them on default: 2 in a folder called default, and the folder \
             api keeps default too."
        );
    }

    // A claude tab whose folder gives it work, moved with a shell into a
    // new folder: only the claude tab is asked about, and both move.
    #[test]
    fn move_to_new_folder_asks_only_about_the_tabs_that_change_account() {
        let missing = std::path::PathBuf::from("/nonexistent/kennel-state");
        let (mut k, _) = Kennel::load(missing, "/home/me".into(), "/".into());
        let work = k.new_folder("work");
        let env = [(
            "CLAUDE_CONFIG_DIR".to_string(),
            "/home/me/.claude-work".to_string(),
        )];
        k.set_folder_env(&work, env.into_iter().collect());
        let mut tab = |name: &str, provider: &str, session: Option<&str>| {
            let spec: TabSpec = serde_json::from_value(serde_json::json!({
                "name": name,
                "cwd": "/",
                "provider": provider,
                "session": session,
                "folder": work,
            }))
            .unwrap();
            let index = k.insert(spec, None);
            k.tabs[index].id
        };
        let c = tab("c", "claude", Some("0b5c8f9e-1111-4222-8333-444455556666"));
        let sh = tab("sh", "shell", None);
        let Some(Confirm::LeaveAccount { tabs, var, change }) = new_folder_ask(&mut k, &[c, sh])
        else {
            panic!("no question");
        };
        assert_eq!(tabs, [c]);
        assert_eq!(change, AccountChange::NewFolder(vec![c, sh]));
        let (title, body, _) = leave_words(&k, &tabs, var, &change);
        assert_eq!(title, "Take “c” out of its account?");
        assert!(body.starts_with("Its session is on"), "{body}");
        // The shell alone has nothing to lose.
        assert!(new_folder_ask(&mut k, &[sh]).is_none());
    }
}
