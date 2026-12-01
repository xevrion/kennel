//! Switching a tab's account: the "Account" submenu of a tab's menu, which
//! the badge in the pane header, the account on its row and the
//! switch-account key open too. A session never moves accounts: going on
//! elsewhere is a new tab on the other account, handed the task the way
//! "Continue in..." does, and nothing starts until you press enter there.

use std::path::PathBuf;

use gpui_kit::*;
use kennel::folders::{self, Place};
use kennel::provider::Provider;
use kennel::text::fit;
use std::path::Path;

use super::menu::Menu;
use super::settings::Section;
use super::style::px;
use super::style::{H_PANE_HEADER, S24};
use super::toasts::{Act, Note};
use super::workspace::{Overlay, Workspace};
use crate::actions::SwitchAccount;
use crate::app::{Confirm, Kennel, Other, Tab};

// Where a tab's account comes from, which the menu offers to change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    // Its own pick.
    Own,
    // The innermost folder around it whose variables set the agent's.
    Folder(String),
    // Its workspace, which sets it, or sets none and runs new tabs on the
    // one kennel runs them on.
    Space(String),
}

// Where a claude or codex tab's account comes from now.
pub fn source(kennel: &Kennel, tab: &Tab) -> Source {
    if Place::of(&tab.spec).chosen.is_some() {
        return Source::Own;
    }
    place_source(kennel, tab)
}

// Where it would come from without the tab's own pick: its folder or its
// workspace.
pub fn place_source(kennel: &Kennel, tab: &Tab) -> Source {
    let spec = &tab.spec;
    let key = folders::account_key(spec.provider);
    let folder = (spec.folder.as_deref())
        .and_then(|id| kennel.folder_index(id))
        .and_then(|f| {
            (folders::ancestry(&kennel.folders, f).into_iter())
                .find(|&i| key.is_some_and(|k| kennel.folders[i].env.contains_key(k)))
        });
    match folder {
        Some(f) => Source::Folder(kennel.folders[f].id.clone()),
        None => {
            let space = kennel.space_of_id(tab.id).unwrap_or(kennel.space);
            Source::Space(spaces_id(kennel, space))
        }
    }
}

fn spaces_id(kennel: &Kennel, space: usize) -> String {
    kennel
        .spaces
        .get(space)
        .map_or_else(String::new, |s| s.id.clone())
}

// What the source goes by in the menu.
pub fn source_name(kennel: &Kennel, source: &Source) -> String {
    match source {
        Source::Own => String::new(),
        Source::Folder(id) => kennel
            .folder(id)
            .map_or_else(String::new, |f| fit(&f.name, 20)),
        Source::Space(id) => (kennel.spaces.iter())
            .find(|s| s.id == *id)
            .map_or_else(String::new, |s| fit(&s.name, 20)),
    }
}

// Whether a tab has an account menu: a claude or codex tab, not a custom
// agent, once its agent has more than one account.
pub fn has_menu(kennel: &Kennel, tab: &Tab) -> bool {
    tab.spec.agent.is_none()
        && folders::account_key(tab.spec.provider).is_some()
        && !kennel.others_for(tab).is_empty()
}

// Whether the tab has a session to go on with elsewhere; one that never ran
// is just put on another account before it starts.
pub fn continues(tab: &Tab) -> bool {
    tab.spec.session.is_some() || tab.awake()
}

// The question before a tab follows its place's account, which doesn't
// have its session.
pub fn follow_words(kennel: &Kennel, id: u64) -> (String, String) {
    let tab = kennel.by_id(id);
    let name = tab.map(|t| fit(&t.name(), 30)).unwrap_or_default();
    let on = (tab.and_then(|t| kennel.tab_account(t))).map_or_else(
        || "its account".to_string(),
        |l| format!("the {} account", l.name),
    );
    // The title names the place in Title Case, the body in a sentence.
    let (place, title_place) = match tab.map(|t| place_source(kennel, t)) {
        Some(Source::Space(_)) => ("workspace", "Workspace"),
        _ => ("folder", "Folder"),
    };
    (
        format!("Put “{name}” Back on Its {title_place}'s Account?"),
        format!(
            "Its session is on {on}. On its {place}'s account it would not find it, so Kennel \
             won't start it until it is back. The session stays on disk."
        ),
    )
}

// The tab an offer for an account at its limit is for: the open tab if it
// runs on it, else the one there with the biggest share of the window.
pub fn tab_for_offer(active: Option<u64>, on_it: &[(u64, f64)]) -> Option<u64> {
    if let Some(id) = active.filter(|a| on_it.iter().any(|(id, _)| id == a)) {
        return Some(id);
    }
    (on_it.iter())
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(id, _)| *id)
}

impl Workspace {
    // The account of `provider` with the most room, other than `from`, when
    // one has room (account_setting::best).
    pub(super) fn better_account(
        &self,
        provider: Provider,
        from: &Path,
    ) -> Option<(Other, (f64, f64))> {
        let candidates: Vec<(Other, Option<(f64, f64)>)> =
            (self.kennel.accounts_of(provider).into_iter())
                .filter(|o| !kennel::platform::same_path(&o.dir, from))
                .filter(|o| o.dir.exists())
                .map(|o| {
                    let room = self.account_room(provider, &o.dir);
                    (o, room)
                })
                .collect();
        super::account_setting::best(&candidates)
    }

    // "Continue fix login on personal (12% used)" and the toast's action,
    // for a claude or codex tab whose account another one has room beside.
    pub(super) fn offer_for_tab(&self, id: u64) -> Option<(String, Act)> {
        let tab = self.kennel.by_id(id)?;
        if !has_menu(&self.kennel, tab) || !continues(tab) || tab.spec.session.is_none() {
            return None;
        }
        let provider = tab.spec.provider;
        let from = self.kennel.tab_dir(tab)?;
        let (other, room) = self.better_account(provider, &from)?;
        let words = format!(
            "Continue {} on {} ({})",
            fit(&tab.name(), 24),
            fit(&other.name, 20),
            super::account_setting::used_words(room)
        );
        Some((words, Act::ContinueOn(id, provider, other.dir)))
    }

    // The same for an account that reached 80% of a window: for the tab at
    // work on it.
    pub(super) fn offer_for_account(
        &self,
        provider: Provider,
        root: &Path,
    ) -> Option<(String, Act)> {
        let now = crate::usage::now();
        let on_it: Vec<(u64, f64)> = (self.kennel.tabs.iter())
            .filter(|t| t.spec.provider == provider && t.spec.agent.is_none() && t.awake())
            .filter(|t| t.spec.session.is_some())
            .filter(|t| {
                self.kennel
                    .tab_dir(t)
                    .is_some_and(|d| kennel::platform::same_path(&d, root))
            })
            .map(|t| {
                let share = self
                    .shown_shares(t.id, now)
                    .and_then(|s| s.five)
                    .unwrap_or(0.);
                (t.id, share)
            })
            .collect();
        let active = self.kennel.tab().map(|t| t.id);
        let id = tab_for_offer(active, &on_it)?;
        self.offer_for_tab(id)
    }

    // The key: the active tab's account menu, in the middle of its pane's
    // top. A tab with nothing to switch to says so.
    pub(super) fn switch_account_key(
        &mut self,
        _: &SwitchAccount,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        if !self.make_way(window, cx) {
            return;
        }
        let Some(id) = self.kennel.tab().map(|t| t.id) else {
            return;
        };
        // Just under the pane's header, where its badge is.
        let at = point(window.viewport_size().width / 2., px(H_PANE_HEADER + S24));
        self.open_account_menu(id, at, window, cx);
    }

    // The tab's menu with "Account" open, at `at`.
    pub(super) fn open_account_menu(
        &mut self,
        id: u64,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let Some(tab) = self.kennel.by_id(id) else {
            return;
        };
        if !has_menu(&self.kennel, tab) {
            // The one that points to settings opens it, as every such toast does.
            let (text, act) = match tab.spec.agent.is_none()
                && folders::account_key(tab.spec.provider).is_some()
            {
                true => (
                    "There is one account for this agent. Settings › Accounts adds another.",
                    Some(Act::Settings(Section::Accounts)),
                ),
                false => ("Only a Claude or Codex tab runs on an account", None),
            };
            self.notice(Note::Info, text.into(), act, cx);
            return;
        }
        let menu = Menu::account(id, at, &self.kennel, self.prefs.undo);
        self.open_overlay(Overlay::Menu(menu), window, cx);
    }

    // "Continue on X": the hand-off dialog for the tab's session with X
    // picked. Nothing starts until enter.
    pub(super) fn continue_on(
        &mut self,
        id: u64,
        other: Other,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        self.hand_off_tab_on(id, Some((other.provider, other.dir)), window, cx);
    }

    // "Run on X", for a tab that never ran: it starts there.
    pub(super) fn run_on(&mut self, id: u64, dir: PathBuf, cx: &mut Context<Workspace>) {
        if self.kennel.pick_account(id, Some(dir)) {
            self.save(cx);
        }
        cx.notify();
    }

    // "New tab on X": an empty tab of the same agent in the same folder.
    pub(super) fn new_tab_on(
        &mut self,
        id: u64,
        other: Other,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let Some(tab) = self.kennel.by_id(id) else {
            return;
        };
        let cwd = tab.spec.cwd.clone();
        self.new_tab_folder = tab.spec.folder.clone();
        self.new_tab_exact = true;
        self.new_tab_space = tab.spec.workspace.clone();
        self.new_tab_account = Some(other.dir);
        let program = kennel::agents::Program::Builtin(other.provider);
        self.create(cwd, program, window, cx);
    }

    // "Follow api's account": the tab gives up its own pick, after a
    // question when its session isn't on its place's account.
    pub(super) fn follow_place(
        &mut self,
        id: u64,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let shifts = self.kennel.pick_shifts(id, None);
        if shifts.is_empty() {
            self.follow_place_now(id, cx);
            return;
        }
        self.confirm(Confirm::FollowPlace(id), window, cx);
    }

    pub(super) fn follow_place_now(&mut self, id: u64, cx: &mut Context<Workspace>) {
        if self.kennel.pick_account(id, None) {
            self.save(cx);
        }
        cx.notify();
    }

    // "Move api to another account…" and "Put Work on another account…":
    // the folder's or workspace's account list, with its questions.
    pub(super) fn account_of_place(
        &mut self,
        id: u64,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let Some(tab) = self.kennel.by_id(id) else {
            return;
        };
        let target = match source(&self.kennel, tab) {
            Source::Own => return,
            Source::Folder(f) => super::forms::EnvFor::Folder(f),
            Source::Space(s) => super::forms::EnvFor::Space(s),
        };
        self.open_accounts(target, window, cx);
    }
}

#[cfg(test)]
mod tests {
    // Not super::*: gpui's own test attribute would come with it.
    use super::follow_words;
    use crate::app::Kennel;
    use std::collections::BTreeMap;

    // The question before a tab follows its place again names the place
    // its account would come from: its folder, or its workspace.
    #[test]
    fn following_again_says_whose_account_it_would_be() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path().to_path_buf();
        let missing = "/nonexistent/kennel-state".into();
        let (mut k, _) = Kennel::load(missing, home.clone(), "/".into());
        let tab = |k: &mut Kennel, folder: Option<&str>| {
            let mut spec: kennel::state::TabSpec = serde_json::from_value(serde_json::json!({
                "cwd": home, "provider": "claude", "session": "s",
                "chosen_account": home.join(".claude-mine"),
            }))
            .unwrap();
            spec.folder = folder.map(str::to_string);
            let index = k.insert(spec, None);
            k.tabs[index].id
        };
        let loose = tab(&mut k, None);
        let (title, body) = follow_words(&k, loose);
        assert!(
            title.ends_with("Back on Its Workspace's Account?"),
            "{title}"
        );
        assert!(body.contains("On its workspace's account"), "{body}");
        let api = k.new_folder("api");
        let env: BTreeMap<String, String> =
            [("CLAUDE_CONFIG_DIR".to_string(), "~/.claude-api".to_string())].into();
        k.set_folder_env(&api, env);
        let inside = tab(&mut k, Some(&api));
        let (title, body) = follow_words(&k, inside);
        assert!(title.ends_with("Back on Its Folder's Account?"), "{title}");
        assert!(body.contains("On its folder's account"), "{body}");
    }
}
