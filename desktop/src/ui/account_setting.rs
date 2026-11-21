//! Settings › Accounts: every claude and codex account kennel knows, by
//! name, with what uses it and its last known usage; adding one by name,
//! renaming, running new tabs on one, opening a tab on one, and forgetting
//! one nothing uses. Below them, the account folders found in the home
//! folder that kennel doesn't know yet. kennel never reads a login and never
//! writes inside an account folder: signing in is the agent's own first run,
//! in a tab, typed by you.

use std::io;
use std::path::{Path, PathBuf};

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use kennel::accounts::{self, Added, Found};
use kennel::agents::Program;
use kennel::paths::tilde;
use kennel::provider::Provider;
use kennel::text::fit;

use super::controls::{
    Kind, Named, Size, Slide, Tone, badge, bare_input, button_off, button_sized, icon, icon_button,
    icon_button_slot, input_frame, segment, segmented, start, tooltip, tooltip_delay,
};
use super::fx::SlideKey;
use super::style::px;
use super::style::{
    H_INPUT_INNER, H_SETTING_ROW, ICON_SM, R_LG, S2, S4, S6, S8, S10, S12, S16, S24, Type, TypeExt,
};
use super::theme::{Elevation, Tokens};
use super::workspace::{Overlay, Workspace};
use crate::app::{AccountRow, Confirm, Keep};
use crate::assets;
use crate::usage::{self, Limits};

// Under 50% of both windows is room enough to go on with a task there
// (offers when an account runs low).
pub const ROOM: f64 = 50.;

// The form under the rows: a new account's name, or a new name for one.
pub struct AccountForm {
    pub input: Entity<InputState>,
    pub claude: bool,
    pub codex: bool,
    // Renaming this account instead of adding one.
    pub renaming: Option<AccountRow>,
    // What went wrong, kept with the name it was for.
    pub error: Option<(String, String)>,
    _enter: Subscription,
}

// The 5-hour and the highest other window's use of an account, from what
// kennel has; a window past its reset counts as 0%. None when kennel has no
// figures for it.
pub fn room(limits: Option<&Limits>, now: i64) -> Option<(f64, f64)> {
    let limits = limits?;
    if limits.limits.is_empty() {
        return None;
    }
    let used = |w: &usage::Window| match w.resets_at {
        Some(at) if at <= now => 0.,
        _ => w.used,
    };
    let five = (limits.limits.iter())
        .find(|l| l.name == super::brake::FIVE)
        .map_or(0., |l| used(&l.window));
    let rest = (limits.limits.iter())
        .filter(|l| l.name != super::brake::FIVE)
        .map(|l| used(&l.window))
        .fold(0., f64::max);
    Some((five, rest))
}

// Whether an account with this room can take a task on.
pub fn has_room(room: Option<(f64, f64)>) -> bool {
    room.is_some_and(|(five, rest)| five < ROOM && rest < ROOM)
}

// Of the candidates with room, the least used in the 5-hour window, then
// the week.
pub fn best<T: Clone>(candidates: &[(T, Option<(f64, f64)>)]) -> Option<(T, (f64, f64))> {
    candidates
        .iter()
        .filter(|(_, r)| has_room(*r))
        .filter_map(|(c, r)| Some((c.clone(), (*r)?)))
        .min_by(|a, b| (a.1.0.total_cmp(&b.1.0)).then(a.1.1.total_cmp(&b.1.1)))
}

// "5h 42% · week 12% · 20 min ago", or "No usage yet".
pub fn usage_words(limits: Option<&Limits>, now: i64) -> String {
    let Some(limits) = limits.filter(|l| !l.limits.is_empty()) else {
        return "No usage yet".into();
    };
    let used = |w: &usage::Window| match w.resets_at {
        Some(at) if at <= now => 0.,
        _ => w.used,
    };
    let mut parts: Vec<String> = Vec::new();
    for limit in &limits.limits {
        let n = used(&limit.window).round();
        if limit.name == super::brake::FIVE {
            parts.insert(0, format!("5h {n}%"));
        } else if limit.name == "Weekly" {
            parts.push(format!("week {n}%"));
        }
    }
    if parts.is_empty() {
        return "No usage yet".into();
    }
    parts.push(usage::ago(limits.as_of, now));
    parts.join(" · ")
}

// "12% used", from room.
pub fn used_words(room: (f64, f64)) -> String {
    format!("{}% used", room.0.max(room.1).round())
}

// Codex refuses to start on a CODEX_HOME that isn't there, so an account
// added for it gets that one folder, empty, only when it is missing. Never
// anything inside it, and never removed. Returns whether it was made.
pub fn make_codex_home(dir: &Path) -> io::Result<bool> {
    if dir.exists() {
        return Ok(false);
    }
    std::fs::create_dir(dir)?;
    Ok(true)
}

// The folders found that no account kennel knows uses yet.
pub fn found_new(found: &[Found], rows: &[AccountRow]) -> Vec<Found> {
    let known = |p: Provider, d: &Path| rows.iter().any(|r| r.dir(p) == Some(d));
    found
        .iter()
        .filter(|f| {
            !(f.claude
                .as_deref()
                .is_some_and(|d| known(Provider::Claude, d))
                || f.codex
                    .as_deref()
                    .is_some_and(|d| known(Provider::Codex, d)))
        })
        .cloned()
        .collect()
}

// What kennel will start the agent with, said as you type.
pub fn folder_line(added: &Added) -> String {
    let folders: Vec<&str> = [added.claude.as_deref(), added.codex.as_deref()]
        .into_iter()
        .flatten()
        .collect();
    let agents = match (&added.claude, &added.codex) {
        (Some(_), Some(_)) => "claude and codex",
        (None, Some(_)) => "codex",
        _ => "claude",
    };
    format!(
        "kennel will start {agents} with its settings in {}",
        folders.join(" and ")
    )
}

impl Workspace {
    // Looks for account folders in the home folder off the UI thread: when
    // the settings or the welcome open, never on a timer.
    pub(super) fn find_accounts(&mut self, cx: &mut Context<Workspace>) {
        if self.finding_accounts {
            return;
        }
        self.finding_accounts = true;
        let home = self.kennel.home.clone();
        cx.spawn(async move |this, cx| {
            let found = cx
                .background_spawn(async move { accounts::discover(&home) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.finding_accounts = false;
                this.found_accounts = Some(found);
                cx.notify();
            });
        })
        .detach();
    }

    // The accounts found that kennel doesn't know yet.
    pub(super) fn new_found(&self) -> Vec<Found> {
        let rows = self.kennel.account_rows();
        found_new(self.found_accounts.as_deref().unwrap_or_default(), &rows)
    }

    pub(super) fn account_usage(&self, row: &AccountRow) -> String {
        let now = usage::now();
        let limits = match (&row.claude, &row.codex) {
            (Some(dir), _) => self.claude_limits(dir),
            (None, Some(dir)) => self.usage.codex.get(dir),
            (None, None) => None,
        };
        usage_words(limits, now)
    }

    // The account's room for a new task, from what kennel has.
    pub(super) fn account_room(&self, provider: Provider, dir: &PathBuf) -> Option<(f64, f64)> {
        room(self.account_limits(provider, dir), usage::now())
    }

    // The form for a new account, or a new name for `renaming`.
    pub(super) fn open_account_form(
        &mut self,
        renaming: Option<AccountRow>,
        name: String,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let Some(Overlay::Settings(_)) = &self.overlay else {
            return;
        };
        let input = cx.new(|cx| {
            let mut input = InputState::new(window, cx).placeholder("Name, like work");
            input.set_value(name, window, cx);
            input
        });
        input.update(cx, |input, cx| input.focus(window, cx));
        let enter =
            cx.subscribe_in(
                &input,
                window,
                |this, _, event: &InputEvent, window, cx| match event {
                    InputEvent::PressEnter { .. } => this.submit_account_form(window, cx),
                    InputEvent::Change => cx.notify(),
                    _ => {}
                },
            );
        let form = AccountForm {
            input,
            claude: true,
            codex: false,
            renaming,
            error: None,
            _enter: enter,
        };
        if let Some(Overlay::Settings(page)) = &mut self.overlay {
            page.account_form = Some(form);
        }
        cx.notify();
    }

    fn close_account_form(&mut self, cx: &mut Context<Workspace>) {
        if let Some(Overlay::Settings(page)) = &mut self.overlay {
            page.account_form = None;
        }
        cx.notify();
    }

    fn account_form_text(&self, cx: &App) -> Option<String> {
        let Some(Overlay::Settings(page)) = &self.overlay else {
            return None;
        };
        let form = page.account_form.as_ref()?;
        Some(form.input.read(cx).value().to_string())
    }

    // Enter or "Add and sign in" in the form.
    pub(super) fn submit_account_form(&mut self, window: &mut Window, cx: &mut Context<Workspace>) {
        let Some(text) = self.account_form_text(cx) else {
            return;
        };
        let Some(Overlay::Settings(page)) = &self.overlay else {
            return;
        };
        let Some(form) = &page.account_form else {
            return;
        };
        let (claude, codex, renaming) = (form.claude, form.codex, form.renaming.clone());
        let result = match renaming {
            Some(row) => self.kennel.rename_account(&row, &text).map(|()| None),
            None => self.add_account_named(&text, claude, codex, true, window, cx),
        };
        match result {
            Ok(said) => {
                self.save_prefs();
                self.close_account_form(cx);
                if let Some(said) = said {
                    self.done(said, cx);
                }
            }
            Err(error) => {
                if let Some(Overlay::Settings(page)) = &mut self.overlay
                    && let Some(form) = &mut page.account_form
                {
                    form.error = Some((text, error));
                }
                cx.notify();
            }
        }
    }

    // Adds the account `name` for the agents asked for, and with `sign_in`
    // opens a tab on it, where the agent asks you to sign in. kennel types
    // nothing there.
    pub(super) fn add_account_named(
        &mut self,
        name: &str,
        claude: bool,
        codex: bool,
        sign_in: bool,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> Result<Option<String>, String> {
        let Some(added) = crate::app::Kennel::account_folders(name, claude, codex) else {
            return Err("Type a name with a letter or a digit in it".into());
        };
        self.kennel.add_account(added.clone())?;
        if let Some(dir) = added.dir(Provider::Codex, &self.kennel.home)
            && let Err(e) = make_codex_home(&dir)
        {
            let at = tilde(&dir, &self.kennel.home);
            return Ok(Some(format!(
                "Added {}. Couldn't make {at} for codex: {e}. Run mkdir {at}",
                fit(&added.name, 24)
            )));
        }
        let first = match added.claude {
            Some(_) => Provider::Claude,
            None => Provider::Codex,
        };
        if sign_in && let Some(dir) = added.dir(first, &self.kennel.home) {
            self.open_tab_on(first, dir, window, cx);
            return Ok(None);
        }
        Ok(Some(format!("Added {}", fit(&added.name, 24))))
    }

    // A tab of `provider` on the account `dir`, in the home folder, loose
    // in the workspace on screen. One with no session yet says how to sign
    // in; the agent asks itself on its first run.
    pub(super) fn open_tab_on(
        &mut self,
        provider: Provider,
        dir: PathBuf,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let unsigned = !accounts::has_sessions(&dir, provider);
        let name = (self.kennel.labels().label(provider, &dir, None))
            .map_or_else(|| tilde(&dir, &self.kennel.home), |l| l.name);
        if self.overlay.is_some() {
            self.close_overlay(window, cx);
        }
        self.new_tab_folder = None;
        self.new_tab_exact = true;
        self.new_tab_account = Some(dir);
        let home = self.kennel.home.clone();
        self.create(home, Program::Builtin(provider), window, cx);
        if unsigned {
            let how = match provider {
                Provider::Codex => "codex asks the first time",
                _ => "claude asks the first time, or type /login",
            };
            self.toast(format!("Sign in to {}: {how}", fit(&name, 24)), false, cx);
        }
    }

    // "Use for new tabs": asks first when tabs with sessions would lose
    // them, the same way changing a workspace's account does.
    pub(super) fn use_for_new_tabs(
        &mut self,
        row: AccountRow,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let new_tabs = self.kennel.new_tabs_for(&row);
        let keeps = self.kennel.new_tabs_keeps(new_tabs.clone());
        if keeps.is_empty() {
            self.set_new_tabs(new_tabs, row.name, &[], cx);
            return;
        }
        let ask = Confirm::NewTabsAccount {
            new_tabs,
            name: row.name,
            keeps,
        };
        self.confirm(ask, window, cx);
    }

    pub(super) fn set_new_tabs(
        &mut self,
        new_tabs: accounts::NewTabs,
        name: String,
        keeps: &[Keep],
        cx: &mut Context<Workspace>,
    ) {
        self.kennel.set_new_tabs(new_tabs, keeps);
        self.save_prefs();
        self.save(cx);
        let kept = match keeps.len() {
            0 => String::new(),
            n => format!(
                ", and keeps {} on {}",
                if n == 1 {
                    "1 tab".into()
                } else {
                    format!("{n} tabs")
                },
                super::accounts::on_words(keeps)
            ),
        };
        self.done(format!("New tabs run on {}{kept}", fit(&name, 24)), cx);
        cx.notify();
    }

    fn forget_account_row(&mut self, row: &AccountRow, cx: &mut Context<Workspace>) {
        if let Some(said) = self.kennel.forget_account(row) {
            self.save_prefs();
            self.done(said, cx);
        }
        cx.notify();
    }

    // "Use for Work": the workspace on screen runs new tabs on it, after
    // the question its account list asks.
    fn use_for_space(
        &mut self,
        row: &AccountRow,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let space = self.kennel.space;
        let Some(id) = self.kennel.spaces.get(space).map(|s| s.id.clone()) else {
            return;
        };
        let own = kennel::launch::Roots::new(&self.kennel.home, &[]);
        let pick = match row.kennels {
            true => crate::app::Pick::Own,
            false => crate::app::Pick::Account(kennel::launch::Roots {
                claude: row.claude.clone().unwrap_or(own.claude),
                codex: row.codex.clone().unwrap_or(own.codex),
            }),
        };
        let env = self.kennel.space_env_with(space, &pick);
        let name = match row.kennels {
            true => String::new(),
            false => row.name.clone(),
        };
        if let Some(Overlay::Settings(_)) = &self.overlay {
            self.close_overlay(window, cx);
        }
        self.change_space_env(id, env, name, None, window, cx);
    }

    // Adds each account found, under the name its folder gives.
    pub(super) fn add_found_accounts(&mut self, found: &[Found], cx: &mut Context<Workspace>) {
        let mut added = 0;
        for f in found {
            let entry = Added {
                name: f.name.clone(),
                claude: f.claude.as_ref().map(|d| tilde(d, &self.kennel.home)),
                codex: f.codex.as_ref().map(|d| tilde(d, &self.kennel.home)),
            };
            if self.kennel.add_account(entry).is_ok() {
                added += 1;
            }
        }
        if added > 0 {
            self.save_prefs();
            let what = match added {
                1 => "1 account".to_string(),
                n => format!("{n} accounts"),
            };
            self.done(format!("Added {what}"), cx);
        }
        cx.notify();
    }

    // The rows of the Accounts section, then what was found, the form and
    // "Add account…".
    pub(super) fn account_setting_rows(
        &mut self,
        window: &mut Window,
        t: &Tokens,
        cx: &mut Context<Workspace>,
    ) -> Vec<AnyElement> {
        let rows = self.kennel.account_rows();
        // Every row keeps a place for each button any row has, so the
        // buttons line up down the card whichever a row leaves out.
        let room = Room {
            new_tabs: rows.iter().any(|r| !r.new_tabs),
            remove: rows.iter().any(|r| self.kennel.removable(r)),
        };
        let mut out: Vec<AnyElement> = (rows.iter().enumerate())
            .map(|(i, row)| self.account_setting_row(i, row, room, t, cx))
            .collect();
        let found = self.new_found();
        if !found.is_empty() {
            out.extend(self.found_rows(&found, t, cx));
        }
        let agents = self.account_form_agents();
        let slide = self.slide(SlideKey::AccountAgents, agents, window, cx);
        out.push(self.account_form_row(&slide, window, t, cx));
        out
    }

    // Which of Claude, Codex and Both the open form has, for its segments.
    fn account_form_agents(&self) -> Option<usize> {
        let Some(Overlay::Settings(page)) = &self.overlay else {
            return None;
        };
        let form = page.account_form.as_ref()?;
        Some(match (form.claude, form.codex) {
            (true, false) => 0,
            (false, true) => 1,
            _ => 2,
        })
    }

    fn account_setting_row(
        &self,
        i: usize,
        row: &AccountRow,
        room: Room,
        t: &Tokens,
        cx: &mut Context<Workspace>,
    ) -> AnyElement {
        let home = &self.kennel.home;
        let folders: Vec<String> = [&row.claude, &row.codex]
            .into_iter()
            .flatten()
            .map(|d| tilde(d, home))
            .collect();
        let signed = [Provider::Claude, Provider::Codex]
            .into_iter()
            .any(|p| row.dir(p).is_some_and(|d| accounts::has_sessions(d, p)));
        let uses = self.kennel.account_uses(row).words();
        // The folder's shape, never its login: one that never held a
        // session hasn't been signed in to from kennel's side of it.
        let state = if !signed {
            "Not signed in yet, open a tab to sign in".to_string()
        } else {
            self.account_usage(row)
        };
        let name_el = div()
            .flex()
            .items_center()
            .gap(px(S8))
            .min_w_0()
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .typ(Type::Body)
                    .text_color(t.text_primary)
                    .child(fit(&row.name, 30)),
            )
            .when(row.new_tabs, |el| {
                el.child(badge("New tabs", Tone::Accent, t))
            });
        let details = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .gap(px(S2))
            .child(name_el)
            .child(account_dirs(i, &folders, t))
            .child(
                div()
                    .truncate()
                    .typ(Type::Small)
                    .text_color(t.text_muted)
                    .child(format!("{uses} · {state}")),
            );
        let what = format!("Rename {}", row.name);
        let renamed = row.clone();
        let rename = icon_button(("account-rename", i), assets::PENCIL, &what, t)
            .tooltip(tooltip(what, None))
            .tooltip_show_delay(tooltip_delay())
            .on_click(cx.listener(move |this, _, window, cx| {
                let name = renamed.name.clone();
                this.open_account_form(Some(renamed.clone()), name, window, cx)
            }));
        let provider = row.first_agent();
        let dir = row.dir(provider).map(Path::to_path_buf);
        let open = button_sized(
            ("account-open", i),
            "Open a tab",
            Kind::Secondary,
            Size::Md,
            t,
        )
        .on_click(cx.listener(move |this, _, window, cx| {
            if let Some(dir) = dir.clone() {
                this.open_tab_on(provider, dir, window, cx);
            }
        }));
        // The account new tabs run on has the badge instead; its place is
        // kept, empty, and takes no keys.
        let for_new = room.new_tabs.then(|| match row.new_tabs {
            false => {
                let picked = row.clone();
                button_sized(
                    ("account-new-tabs", i),
                    "Use for new tabs",
                    Kind::Ghost,
                    Size::Md,
                    t,
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.use_for_new_tabs(picked.clone(), window, cx)
                }))
                .into_any_element()
            }
            true => button_off(
                ("account-new-tabs", i),
                "Use for new tabs",
                Kind::Ghost,
                Size::Md,
                t,
            )
            .invisible()
            .into_any_element(),
        });
        let space_name = (self.kennel.spaces.get(self.kennel.space)).map(|s| s.name.clone());
        let for_space = space_name
            .filter(|_| self.kennel.spaces.len() > 1)
            .map(|space| {
                let picked = row.clone();
                let what = format!(
                    "Run new tabs in {} on {}",
                    fit(&space, 20),
                    fit(&row.name, 20)
                );
                icon_button(("account-space", i), super::workspaces::ICON, &what, t)
                    .tooltip(tooltip(what, None))
                    .tooltip_show_delay(tooltip_delay())
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.use_for_space(&picked, window, cx)
                    }))
            });
        // kennel's own account and one in use can't be removed; their
        // place stays.
        let remove = room.remove.then(|| match self.kennel.removable(row) {
            true => {
                let what = format!("Remove {} from kennel", row.name);
                let gone = row.clone();
                icon_button(("account-remove", i), assets::TRASH, &what, t)
                    .tooltip(tooltip(
                        format!("{what}. Its folder and sessions stay"),
                        None,
                    ))
                    .tooltip_show_delay(tooltip_delay())
                    .on_click(cx.listener(move |this, _, _, cx| this.forget_account_row(&gone, cx)))
                    .into_any_element()
            }
            false => icon_button_slot().into_any_element(),
        });
        div()
            .id(("account-setting", i))
            .named_group(row.name.clone())
            .flex()
            .flex_none()
            .items_center()
            .gap(px(S10))
            .min_h(px(H_SETTING_ROW))
            .py(px(S10))
            // Under the section's own row, which says what accounts are.
            .border_t_1()
            .border_color(t.divider)
            // The mark sits level with the name.
            .child(
                div()
                    .flex()
                    .flex_none()
                    .self_start()
                    .items_center()
                    .h(px(LINE))
                    .child(icon(assets::USER, ICON_SM, t.text_muted)),
            )
            .child(details)
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(S6))
                    .children(for_new)
                    .child(open)
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .gap(px(S2))
                            .children(for_space)
                            .child(rename)
                            .children(remove),
                    ),
            )
            .into_any_element()
    }

    // The account folders found that kennel doesn't know: a row saying so,
    // with "Add all" when there is more than one, then a row for each.
    fn found_rows(
        &self,
        found: &[Found],
        t: &Tokens,
        cx: &mut Context<Workspace>,
    ) -> Vec<AnyElement> {
        let home = &self.kennel.home;
        let all = (found.len() > 1).then(|| {
            let every = found.to_vec();
            button_sized("account-found-all", "Add all", Kind::Ghost, Size::Md, t)
                .on_click(cx.listener(move |this, _, _, cx| this.add_found_accounts(&every, cx)))
        });
        let head = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(S24))
            .min_h(px(H_SETTING_ROW))
            .py(px(S10))
            .border_t_1()
            .border_color(t.divider)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .gap(px(S2))
                    .child(
                        div()
                            .typ(Type::Body)
                            .text_color(t.text_primary)
                            .child("Found on this computer"),
                    )
                    .child(div().typ(Type::Prose).text_color(t.text_muted).child(
                        "Account folders that have held sessions. kennel read only their names",
                    )),
            )
            .children(all)
            .into_any_element();
        let rows = found.iter().enumerate().map(|(i, f)| {
            let dirs: Vec<String> = [&f.claude, &f.codex]
                .into_iter()
                .flatten()
                .map(|d| tilde(d, home))
                .collect();
            let one = vec![f.clone()];
            let add = button_sized(("account-found", i), "Add", Kind::Secondary, Size::Md, t)
                .on_click(cx.listener(move |this, _, _, cx| this.add_found_accounts(&one, cx)));
            div()
                .id(("account-found-row", i))
                .named_group(f.name.clone())
                .flex()
                .flex_none()
                .items_center()
                .gap(px(S10))
                .min_h(px(H_SETTING_ROW))
                .py(px(S10))
                .border_t_1()
                .border_color(t.divider)
                .child(icon(assets::USER, ICON_SM, t.text_muted))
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
                                .typ(Type::Body)
                                .text_color(t.text_primary)
                                .child(fit(&f.name, 24)),
                        )
                        .child(account_dirs(found_id(i), &dirs, t)),
                )
                .child(add)
                .into_any_element()
        });
        std::iter::once(head).chain(rows).collect()
    }

    // "Add account…", or the form it opens.
    fn account_form_row(
        &self,
        slide: &Slide,
        window: &mut Window,
        t: &Tokens,
        cx: &mut Context<Workspace>,
    ) -> AnyElement {
        let base = div()
            .flex()
            .flex_none()
            .min_h(px(H_SETTING_ROW))
            .py(px(S10))
            .border_t_1()
            .border_color(t.divider);
        let Some(Overlay::Settings(page)) = &self.overlay else {
            return base.into_any_element();
        };
        let Some(form) = &page.account_form else {
            let add = button_sized("account-add", "Add account…", Kind::Secondary, Size::Md, t)
                .on_click(cx.listener(|this, _, window, cx| {
                    this.open_account_form(None, String::new(), window, cx)
                }));
            return base
                .items_center()
                .gap(px(S24))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .gap(px(S2))
                        .child(
                            div()
                                .typ(Type::Body)
                                .text_color(t.text_primary)
                                .child("Add an account"),
                        )
                        .child(div().typ(Type::Prose).text_color(t.text_muted).child(
                            "A second Claude plan or Codex login, by name. You sign in inside its tab",
                        )),
                )
                .child(add)
                .into_any_element();
        };
        let text = form.input.read(cx).value().to_string();
        let focused = form.input.focus_handle(cx).is_focused(window);
        let renaming = form.renaming.is_some();
        let error = (form.error.as_ref())
            .filter(|(was, _)| *was == text)
            .map(|(_, e)| e.clone());
        let added = crate::app::Kennel::account_folders(&text, form.claude, form.codex);
        // A name another account goes by already is said under the field
        // before enter, so the button waiting on it never needs a guess.
        let clash = match &form.renaming {
            Some(row) => (text.trim() != row.name)
                .then(|| self.kennel.rename_clash(row, &text))
                .flatten()
                .filter(|_| !text.trim().is_empty()),
            None => added.as_ref().and_then(|a| self.kennel.account_clash(a)),
        };
        let line = match (&form.renaming, &clash) {
            (_, Some(clash)) => clash.clone(),
            (Some(row), None) => format!("A new name for {}", fit(&row.name, 24)),
            (None, None) => added
                .as_ref()
                .map(folder_line)
                .unwrap_or_else(|| "Type a name, like work or acme".into()),
        };
        // Enter on a name that can't be one says why in red; the button
        // waits for one that can.
        let ready = clash.is_none()
            && match &form.renaming {
                Some(row) => !text.trim().is_empty() && text.trim() != row.name,
                None => added.is_some(),
            };
        let title = if renaming {
            "Rename account"
        } else {
            "Add an account"
        };
        let field = input_frame(t, focused)
            .w_full()
            .when(error.is_some(), |el| el.border_color(t.danger))
            .child(bare_input(
                &form.input,
                "Account name",
                Type::Body,
                H_INPUT_INNER,
            ));
        let agent = |i: usize, id: &'static str, label: &'static str, claude: bool, codex: bool| {
            segment(id, label, None, slide.chosen == Some(i), t).on_click(cx.listener(
                move |this, _, _, cx| {
                    if let Some(Overlay::Settings(page)) = &mut this.overlay
                        && let Some(form) = &mut page.account_form
                    {
                        form.claude = claude;
                        form.codex = codex;
                    }
                    cx.notify();
                },
            ))
        };
        let choice = (!renaming).then(|| {
            segmented(
                [
                    agent(0, "account-claude", "Claude", true, false),
                    agent(1, "account-codex", "Codex", false, true),
                    agent(2, "account-both", "Both", true, true),
                ],
                slide,
                t,
            )
        });
        let go = if renaming {
            "Rename"
        } else {
            "Add and sign in"
        };
        let submit = match ready {
            true => button_sized("account-submit", go, Kind::Primary, Size::Md, t)
                .on_click(cx.listener(|this, _, window, cx| this.submit_account_form(window, cx))),
            false => button_off("account-submit", go, Kind::Primary, Size::Md, t),
        };
        let cancel = button_sized("account-cancel", "Cancel", Kind::Ghost, Size::Md, t)
            .on_click(cx.listener(|this, _, _, cx| this.close_account_form(cx)));
        base.flex_col()
            .gap(px(S8))
            .child(
                div()
                    .typ(Type::BodyStrong)
                    .text_color(t.text_primary)
                    .child(title),
            )
            .child(field)
            .child(
                div()
                    .typ(Type::Prose)
                    .text_color(if error.is_some() {
                        t.danger_text
                    } else {
                        t.text_muted
                    })
                    .child(error.unwrap_or(line)),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(S8))
                    .mt(px(S4))
                    .children(choice)
                    .child(
                        super::forms::dialog_footer()
                            .mt(px(0.))
                            .flex_1()
                            .child(cancel)
                            .child(submit),
                    ),
            )
            .into_any_element()
    }
}

// Which buttons any account row has, so every row keeps their places.
#[derive(Clone, Copy)]
struct Room {
    new_tabs: bool,
    remove: bool,
}

// The height of a row's first line, where its mark sits.
const LINE: f32 = 16.;

// The ids a found row's folders use, clear of the accounts' own.
fn found_id(i: usize) -> usize {
    usize::MAX / 2 + i
}

// The one-time tip id of the first run's card.
pub const FOUND_TIP: &str = "accounts-found";

// "kennel found 2 more Claude accounts on this computer".
pub fn found_words(found: &[Found]) -> String {
    let agent = match (
        found.iter().all(|f| f.codex.is_none()),
        found.iter().all(|f| f.claude.is_none()),
    ) {
        (true, _) => "Claude ",
        (_, true) => "Codex ",
        _ => "",
    };
    match found.len() {
        1 => format!("kennel found one more {agent}account on this computer"),
        n => format!("kennel found {n} more {agent}accounts on this computer"),
    }
}

impl Workspace {
    // Whether the welcome offers the accounts found: on a first run only,
    // and once. People who used kennel before get Settings › Accounts.
    pub(super) fn offers_found_accounts(&self) -> bool {
        self.prefs.last_run.is_none() && !self.prefs.onboarding.has_seen(FOUND_TIP)
    }

    fn found_seen(&mut self, cx: &mut Context<Workspace>) {
        if !self.prefs.onboarding.has_seen(FOUND_TIP) {
            self.prefs.onboarding.seen.push(FOUND_TIP.into());
        }
        self.save_prefs();
        cx.notify();
    }

    // The welcome's card for the accounts found: each by its name and
    // folder, then "Add them" and "Not now".
    pub(super) fn accounts_found_card(
        &self,
        t: &Tokens,
        cx: &mut Context<Workspace>,
    ) -> Option<Div> {
        if !self.offers_found_accounts() {
            return None;
        }
        let found = self.new_found();
        if found.is_empty() {
            return None;
        }
        let home = &self.kennel.home;
        let lines = found.iter().map(|f| {
            let dirs: Vec<String> = [&f.claude, &f.codex]
                .into_iter()
                .flatten()
                .map(|d| tilde(d, home))
                .collect();
            div()
                .flex()
                .gap(px(S8))
                .child(
                    div()
                        .flex_none()
                        .typ(Type::Body)
                        .text_color(t.text_primary)
                        .child(fit(&f.name, 24)),
                )
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .typ(Type::Mono)
                        .text_color(t.text_muted)
                        .child(dirs.join(", ")),
                )
        });
        let all = found.clone();
        let add = button_sized("found-add", "Add them", Kind::Primary, Size::Md, t).on_click(
            cx.listener(move |this, _, _, cx| {
                this.add_found_accounts(&all, cx);
                this.found_seen(cx);
            }),
        );
        let later = button_sized("found-later", "Not now", Kind::Ghost, Size::Md, t)
            .on_click(cx.listener(|this, _, _, cx| this.found_seen(cx)));
        Some(
            div()
                .mt(px(S24))
                .w_full()
                .flex()
                .flex_col()
                .gap(px(S12))
                .p(px(S16))
                .rounded(px(R_LG))
                .bg(t.raised)
                .shadow(t.shadow(Elevation::Raised))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(S2))
                        .child(
                            div()
                                .typ(Type::BodyStrong)
                                .text_color(t.text_primary)
                                .child(found_words(&found)),
                        )
                        .child(
                            div().typ(Type::Prose).text_color(t.text_muted).child(
                                "Each is a folder of its own. kennel reads only the names, and you can rename them in Settings › Accounts",
                            ),
                        ),
                )
                .child(div().flex().flex_col().gap(px(S4)).children(lines))
                .child(
                    super::forms::dialog_footer()
                        .mt(px(S4))
                        .child(later)
                        .child(add),
                ),
        )
    }
}

// An account's folders on one line, each losing its start first as paths
// do everywhere, so the folder's own name stays in view, and whole in a
// tooltip when one is cut.
fn account_dirs(i: usize, folders: &[String], t: &Tokens) -> Stateful<Div> {
    let shown: Vec<String> = folders.iter().map(|f| start(f, DIR_CHARS)).collect();
    let cut = shown.iter().zip(folders).any(|(a, b)| a != b);
    let whole = folders.join("\n");
    div()
        .id(("account-dirs", i))
        .min_w_0()
        .truncate()
        .typ(Type::Mono)
        .text_color(t.text_muted)
        .child(shown.join("  ·  "))
        .when(cut, |el| {
            el.tooltip(tooltip(whole, None))
                .tooltip_show_delay(tooltip_delay())
        })
}

// The characters each of an account's folders gets on its row, two to a
// line beside the row's buttons.
const DIR_CHARS: usize = 32;

#[cfg(test)]
mod tests {
    use super::{
        best, folder_line, found_new, found_words, has_room, make_codex_home, room, usage_words,
        used_words,
    };
    use crate::app::AccountRow;
    use crate::ui::headless::Headless;
    use crate::usage::{Limit, Limits, Window as Span};
    use kennel::accounts::Found;

    fn limits(five: f64, week: f64, resets: Option<i64>) -> Limits {
        Limits {
            limits: vec![
                Limit {
                    name: crate::ui::brake::FIVE.into(),
                    window: Span {
                        used: five,
                        resets_at: resets,
                    },
                },
                Limit {
                    name: "Weekly".into(),
                    window: Span {
                        used: week,
                        resets_at: None,
                    },
                },
            ],
            as_of: 1_000,
            plan: None,
            stale: false,
        }
    }

    #[test]
    fn room_means_both_windows_under_half_and_a_reset_window_is_empty() {
        let now = 2_000;
        assert_eq!(room(None, now), None);
        assert_eq!(
            room(Some(&limits(12., 30., Some(5_000))), now),
            Some((12., 30.))
        );
        assert!(has_room(room(Some(&limits(12., 30., None)), now)));
        assert!(!has_room(room(Some(&limits(50., 10., None)), now)));
        assert!(!has_room(room(Some(&limits(10., 55., None)), now)));
        // Past its reset, the 5-hour window counts as 0%.
        assert_eq!(
            room(Some(&limits(90., 10., Some(1_500))), now),
            Some((0., 10.))
        );
        assert!(has_room(room(Some(&limits(90., 10., Some(1_500))), now)));
        // No figures is no room: kennel can't tell.
        assert!(!has_room(None));
        let empty = Limits {
            limits: Vec::new(),
            ..limits(0., 0., None)
        };
        assert_eq!(room(Some(&empty), now), None);
    }

    #[test]
    fn the_best_account_is_least_used_in_five_hours_then_the_week() {
        let picks = [
            ("full", Some((80., 10.))),
            ("unknown", None),
            ("b", Some((10., 40.))),
            ("a", Some((10., 20.))),
            ("c", Some((30., 0.))),
        ];
        assert_eq!(best(&picks), Some(("a", (10., 20.))));
        assert_eq!(best(&picks[..2]), None);
    }

    #[test]
    fn usage_is_said_in_short() {
        let now = 1_000 + 20 * 60;
        assert_eq!(usage_words(None, now), "No usage yet");
        assert_eq!(
            usage_words(Some(&limits(42.4, 12., None)), now),
            "5h 42% · week 12% · 20 min ago"
        );
        assert_eq!(used_words((12., 3.)), "12% used");
    }

    #[test]
    fn codex_gets_its_one_empty_folder_and_claude_none() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join(".codex-work");
        assert!(make_codex_home(&dir).unwrap());
        assert!(dir.is_dir());
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
        // Already there: left alone, whatever is inside.
        std::fs::write(dir.join("auth.json"), "x").unwrap();
        assert!(!make_codex_home(&dir).unwrap());
        assert_eq!(std::fs::read_to_string(dir.join("auth.json")).unwrap(), "x");
    }

    #[test]
    fn what_kennel_will_start_is_said_as_you_type() {
        let added = crate::app::Kennel::account_folders("Work", true, false).unwrap();
        let sep = kennel::platform::SEPARATORS[0];
        assert_eq!(
            folder_line(&added),
            format!("kennel will start claude with its settings in ~{sep}.claude-work")
        );
        let both = crate::app::Kennel::account_folders("Work", true, true).unwrap();
        assert!(folder_line(&both).starts_with("kennel will start claude and codex"));
    }

    #[test]
    fn the_first_run_card_says_how_many_and_of_which_agent() {
        let one = |claude: bool, codex: bool| Found {
            name: "x".into(),
            claude: claude.then(|| "/h/.claude-x".into()),
            codex: codex.then(|| "/h/.codex-x".into()),
        };
        assert_eq!(
            found_words(&[one(true, false), one(true, false)]),
            "kennel found 2 more Claude accounts on this computer"
        );
        assert_eq!(
            found_words(&[one(false, true)]),
            "kennel found one more Codex account on this computer"
        );
        assert_eq!(
            found_words(&[one(true, false), one(true, true)]),
            "kennel found 2 more accounts on this computer"
        );
    }

    // The form's main button takes the keys only once the name can be an
    // account's; until then it is drawn as any button that can't be used.
    // A row whose "Use for new tabs" is its badge keeps the place empty,
    // with nothing there for the keys.
    #[test]
    fn the_form_waits_for_a_name_and_empty_places_take_no_keys() {
        // From the name field: on to the form's buttons, and back to the
        // rows above it.
        let ahead = |h: &mut Headless| h.round("tab", 6);
        let mut h = Headless::new();
        h.steps("account-add=work,account-add-form=");
        let empty = ahead(&mut h);
        assert!(empty.iter().any(|s| s == "control:Cancel"), "{empty:?}");
        assert!(
            !empty.iter().any(|s| s == "control:Add and sign in"),
            "{empty:?}"
        );
        h.steps("account-add-form=");
        let above = h.round("shift-tab", 12);
        let used = (above.iter())
            .filter(|s| *s == "control:Use for new tabs")
            .count();
        assert_eq!(used, 1, "{above:?}");
        h.steps("account-add-form=acme");
        let named = ahead(&mut h);
        assert!(
            named.iter().any(|s| s == "control:Add and sign in"),
            "{named:?}"
        );
        // A name with nothing to make a folder of says why on enter.
        h.steps("account-add-form=!,account-submit");
        let said = h.read(|this, _, _| match &this.overlay {
            Some(crate::ui::workspace::Overlay::Settings(page)) => {
                page.account_form.as_ref().and_then(|f| f.error.clone())
            }
            _ => None,
        });
        assert_eq!(
            said.map(|(_, e)| e),
            Some("Type a name with a letter or a digit in it".to_string())
        );
    }

    #[test]
    fn found_folders_kennel_knows_are_left_out() {
        let found = vec![
            Found {
                name: "work".into(),
                claude: Some("/h/.claude-work".into()),
                codex: None,
            },
            Found {
                name: "acme".into(),
                claude: Some("/h/.claude-acme".into()),
                codex: None,
            },
        ];
        let rows = vec![AccountRow {
            name: "work".into(),
            claude: Some("/h/.claude-work".into()),
            codex: None,
            added: Some(0),
            kennels: false,
            new_tabs: false,
        }];
        let left: Vec<String> = found_new(&found, &rows)
            .into_iter()
            .map(|f| f.name)
            .collect();
        assert_eq!(left, ["acme"]);
    }
}
