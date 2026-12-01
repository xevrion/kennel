use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use gpui_kit::component::input::{InputEvent, Textarea, TextareaState};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use kennel::agents::Program;
use kennel::folders::Place;
use kennel::git::{self, Head};
use kennel::handoff::{self, Target};
use kennel::launch::{self, Hold, Roots};
use kennel::paths::tilde;
use kennel::provider::Provider;
use kennel::sessions::Session;
use kennel::text::fit;
use kennel::{facts, turn};

use super::controls::{
    Kind, Size, action_tooltip, area_frame, button_sized, chip, chip_lit, hint, icon, tooltip_delay,
};
use super::forms::field_label;
use super::new_tab::NewTab;
use super::style::px;
use super::style::{DISABLED, FIELD_GAP, H_KEYCAP, ICON_XS, S2, S6, Type, TypeExt};
use super::theme::Tokens;
use super::toasts::{Act, Note};
use super::workspace::{Overlay, Workspace};
use crate::actions::HandOffSession;
use crate::procs;

// "Continue in...": a claude or codex session goes on in a new codex tab,
// or a claude tab on another account, in the same project. The new tab
// dialog opens with the agent, the kennel folder that gives it its account
// and a brief already written (kennel::handoff), which you read and edit
// before anything starts. The brief is the new session's first prompt,
// typed into the real CLI like any task (ui/task.rs); nothing is copied
// or converted. Offered from the tab menu, the library's session panel and
// the toast a usage limit stop brings.

// The dialog's part of it: where the session can go, and the brief.
pub struct HandOff {
    pub places: Places,
    pub brief: Entity<TextareaState>,
    // The tab that has the session, if one does: once the new tab takes
    // the task, it no longer continues it at its limit's reset.
    pub from_tab: Option<u64>,
    // Enter in the brief opens the tab; shift+enter makes a new line.
    _enter: Subscription,
}

// Where the session can go on, which of them is chosen, and the kennel
// folder the session ran in (`own`). Which folder the new tab gets decides
// which account it runs on, so this part has its tests.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Places {
    pub targets: Vec<Target>,
    pub chosen: usize,
    pub own: Option<String>,
}

impl Places {
    pub fn target(&self) -> Option<&Target> {
        self.targets.get(self.chosen)
    }

    // The kennel folder the new tab goes in: the chosen place's when its
    // agent is what the dialog runs, else the session's own. None is no
    // folder at all, and the caller keeps it so (tabs::folder_for_tab).
    pub fn folder_for(&self, program: &Program) -> Option<String> {
        match self.target() {
            Some(t) if *program == Program::Builtin(t.provider) => t.folder.clone(),
            _ => self.own.clone(),
        }
    }

    // The account the new tab picks for itself, when the chosen place is
    // an account added by name that no folder gives.
    pub fn pick_for(&self, program: &Program) -> Option<PathBuf> {
        match self.target() {
            Some(t) if *program == Program::Builtin(t.provider) => t.pick.clone(),
            _ => None,
        }
    }

    // The workspace the new tab goes in loose, when the chosen place is a
    // workspace's account; None leaves it to the folder, or the one on
    // screen.
    pub fn space_for(&self, program: &Program) -> Option<String> {
        match self.target() {
            Some(t) if *program == Program::Builtin(t.provider) => t.workspace.clone(),
            _ => None,
        }
    }

    // Chooses the account asked for, `provider` on the folder `dir` named
    // `name`, adding it as the new tab's own pick when no place lists it,
    // so "Continue on X" never opens on another account or agent.
    // `dir_of` is the account folder a target's tab would run on.
    pub fn want(
        &mut self,
        provider: Provider,
        dir: &Path,
        name: &str,
        dir_of: impl Fn(&Target) -> Option<PathBuf>,
    ) {
        let found = self.targets.iter().position(|t| {
            t.provider == provider
                && dir_of(t).is_some_and(|d| kennel::platform::same_path(&d, dir))
        });
        self.chosen = found.unwrap_or_else(|| {
            self.targets.push(Target {
                provider,
                folder: self.own.clone(),
                workspace: None,
                label: format!("{} in {}", provider.label(), fit(name, 24)),
                pick: Some(dir.to_path_buf()),
            });
            self.targets.len() - 1
        });
    }

    // Once it is known which places' agent is on the PATH of the folder it
    // would run in (`there`, one for each place): only those stay, the
    // chosen one if it can. Returns the agent to run.
    pub fn retarget(&mut self, there: &[bool]) -> Option<Provider> {
        let chosen = self.target().cloned();
        let mut keep = there.iter();
        self.targets
            .retain(|_| keep.next().copied().unwrap_or(false));
        self.chosen = chosen
            .and_then(|c| self.targets.iter().position(|t| *t == c))
            .unwrap_or(0);
        self.target().map(|t| t.provider)
    }
}

// The session being handed on and where it ran. A tab's transcript is
// looked up when it is read, off the UI thread.
#[derive(Clone)]
struct Source {
    // The tab that has the session, if any.
    tab: Option<u64>,
    provider: Provider,
    session: Option<String>,
    transcript: Option<PathBuf>,
    cwd: PathBuf,
    folder: Option<String>,
    roots: Roots,
    // A tab opened on an earlier session reads its own transcript, not the
    // one its /clear went on in (launch::Hold).
    hold: Hold,
}

impl Workspace {
    // The key: the active tab's session. In the library and the picker the
    // highlighted one takes it first (session_keys).
    pub(super) fn hand_off_key(
        &mut self,
        _: &HandOffSession,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        if self.overlay.is_some() {
            return;
        }
        if let Some(id) = self.kennel.tab().map(|t| t.id) {
            self.hand_off_tab(id, window, cx);
        }
    }

    // From the tab menu, the key and the limit stop's toast.
    pub(super) fn hand_off_tab(
        &mut self,
        id: u64,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        self.hand_off_tab_on(id, None, window, cx);
    }

    // The same with the account `want` (an agent and its folder) picked,
    // from the account menu and the offers when an account runs low.
    pub(super) fn hand_off_tab_on(
        &mut self,
        id: u64,
        want: Option<(Provider, PathBuf)>,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let Some(tab) = self.kennel.by_id(id) else {
            return;
        };
        if !launch::takes_task(&tab.spec) {
            let text = "Only a Claude or Codex session can continue in another agent";
            self.toast(text.into(), false, cx);
            return;
        }
        let Some(source) = self.tab_source(id) else {
            let text = "This tab has no session yet. Send it something first.";
            self.toast(text.into(), false, cx);
            return;
        };
        self.read_hand_off(source, want, window, cx);
    }

    // From the library's session panel and the key there.
    pub(super) fn hand_off_session(
        &mut self,
        session: &Session,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        if session.provider == Provider::Shell {
            return;
        }
        if !session.cwd.is_dir() {
            let text = "Its folder isn't there any more, so it can't start";
            self.toast(text.into(), false, cx);
            return;
        }
        let opening = self.kennel.place_for(session, None);
        let place = Place::in_space(opening.folder.as_deref(), opening.workspace.as_deref());
        let roots = self.kennel.roots(place).at(&session.cwd);
        let folder = opening.folder;
        let tab = self.kennel.tabs.iter().find(|t| {
            t.spec.provider == session.provider && t.spec.session.as_ref() == Some(&session.id)
        });
        let source = Source {
            tab: tab.map(|t| t.id),
            provider: session.provider,
            session: Some(session.id.clone()),
            transcript: Some(session.path.clone()),
            cwd: session.cwd.clone(),
            folder,
            roots,
            hold: Hold::default(),
        };
        self.read_hand_off(source, None, window, cx);
    }

    fn tab_source(&self, id: u64) -> Option<Source> {
        let tab = self.kennel.by_id(id)?;
        let session = tab.spec.session.clone()?;
        let folder = tab.spec.folder.clone();
        let roots = self.kennel.tab_roots(tab);
        Some(Source {
            tab: Some(id),
            provider: tab.spec.provider,
            session: Some(session),
            transcript: None,
            cwd: tab.spec.cwd.clone(),
            folder,
            roots,
            hold: self.kennel.hold(id),
        })
    }

    // Reads the transcript, its facts and the branch off the UI thread, and
    // looks for each place's agent, then opens the dialog with the brief.
    // Not over a dialog you opened in the meantime.
    fn read_hand_off(
        &mut self,
        source: Source,
        want: Option<(Provider, PathBuf)>,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let read = source.clone();
        let mut places = Places {
            targets: self.hand_off_targets(&source),
            chosen: 0,
            own: source.folder.clone(),
        };
        // The account asked for, which must stay the one chosen.
        let wanted = want.map(|(provider, dir)| {
            let name = (self.kennel.accounts_of(provider).into_iter())
                .find(|o| kennel::platform::same_path(&o.dir, &dir))
                .map_or_else(|| tilde(&dir, &self.kennel.home), |o| o.name);
            places.want(provider, &dir, &name, |t| self.target_dir(t, &source));
            places.target().cloned()
        });
        let looks = self.hand_off_looks(&places.targets);
        let opened = self.opened;
        cx.spawn_in(window, async move |this, cx| {
            let (brief, there) = cx
                .background_spawn(async move {
                    let there = agents_there(&looks);
                    let path = match read.transcript {
                        Some(path) => Some(path),
                        None => read
                            .session
                            .as_deref()
                            .and_then(|id| {
                                turn::transcript(&read.roots, read.provider, id, &read.hold)
                            }),
                    };
                    let facts = path.as_ref().and_then(|path| {
                        facts::read(read.provider, path, &AtomicBool::new(false))
                    });
                    let brief = path.zip(facts).map(|(path, facts)| {
                        let branch = match git::head(&read.cwd) {
                            Some(Head::Branch(name)) => Some(name),
                            _ => None,
                        };
                        handoff::brief(&facts, &path, &read.cwd, branch.as_deref())
                    });
                    (brief, there)
                })
                .await;
            let _ = this.update_in(cx, |this, window, cx| {
                if this.opened != opened {
                    return;
                }
                let Some(brief) = brief else {
                    let text = "Couldn't read this session's transcript. It may have moved or been cleaned up.";
                    this.toast(text.into(), true, cx);
                    return;
                };
                if places.retarget(&there).is_none() {
                    let text = "Nowhere to continue: the other agent isn't installed and no folder sets another account";
                    this.toast(text.into(), false, cx);
                    return;
                }
                if let Some(Some(wanted)) = &wanted
                    && places.target() != Some(wanted)
                {
                    let text = format!("{} isn't on the PATH there", wanted.provider.label());
                    this.toast(text, false, cx);
                    return;
                }
                this.open_hand_off(source, brief, places, window, cx);
            });
        })
        .detach();
    }

    fn open_hand_off(
        &mut self,
        source: Source,
        brief: String,
        places: Places,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        if places.targets.is_empty() {
            return;
        }
        let input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(6, 12)
                .submit_on_enter(true)
                .default_value(brief)
        });
        let enter = cx.subscribe_in(&input, window, |this, _, event: &InputEvent, window, cx| {
            if matches!(event, InputEvent::PressEnter { shift: false, .. })
                && matches!(this.overlay, Some(Overlay::NewTab(_)))
                && let Some(Overlay::NewTab(dialog)) = this.overlay.take()
            {
                this.submit_new_tab(dialog, window, cx);
            }
        });
        let handoff = HandOff {
            places,
            brief: input,
            from_tab: source.tab,
            _enter: enter,
        };
        self.reload_agents(cx);
        let mut dialog = NewTab::handing_off(&source.cwd, &self.kennel.home, handoff, window, cx);
        dialog.fourth = self.prefs.last_agent.clone();
        self.open_overlay(Overlay::NewTab(Box::new(dialog)), window, cx);
    }

    // The account folder a target's tab would run its agent on.
    fn target_dir(&self, target: &Target, source: &Source) -> Option<PathBuf> {
        if let Some(pick) = &target.pick {
            return Some(pick.clone());
        }
        let place = Place::in_space(target.folder.as_deref(), target.workspace.as_deref());
        let roots = self.kennel.roots(place).at(&source.cwd);
        roots.dir(target.provider).map(PathBuf::from)
    }

    // Where the source can go on (Kennel::account_places).
    fn hand_off_targets(&self, source: &Source) -> Vec<Target> {
        let accounts = self.kennel.hand_off_accounts();
        handoff::targets(
            source.provider,
            &source.roots,
            source.folder.as_deref(),
            &accounts,
        )
    }

    // What to look for to know each place's agent is there: its command,
    // and the variables of the folder its tab would run in, whose PATH it
    // searches (procs::installed_with).
    fn hand_off_looks(&self, targets: &[Target]) -> Vec<(String, Vec<(String, String)>)> {
        targets
            .iter()
            .map(|t| {
                let place = Place {
                    chosen: t.pick.as_deref().map(|d| (t.provider, d)),
                    ..Place::in_space(t.folder.as_deref(), t.workspace.as_deref())
                };
                let vars = self.kennel.vars(place);
                (t.provider.label().to_string(), vars)
            })
            .collect()
    }

    // When a claude or codex tab stops at its usage limit: a toast that
    // offers to go on elsewhere meanwhile, only when a place's agent is
    // there, as the dialog would list it, which is looked up off the UI
    // thread.
    pub(super) fn offer_hand_off(&mut self, id: u64, cx: &mut Context<Workspace>) {
        let Some(source) = self.tab_source(id) else {
            return;
        };
        let Some(name) = self.kennel.by_id(id).map(|t| fit(&t.name(), 24)) else {
            return;
        };
        // Another account of the agent with room: it says which.
        if let Some((words, act)) = self.offer_for_tab(id) {
            let text = format!("{name} stopped at its usage limit · {words}");
            self.notice(Note::Info, text, Some(act), cx);
            return;
        }
        let looks = self.hand_off_looks(&self.hand_off_targets(&source));
        cx.spawn(async move |this, cx| {
            let there = cx
                .background_spawn(async move { agents_there(&looks).contains(&true) })
                .await;
            if there {
                let _ = this.update(cx, |this, cx| {
                    let text = format!("{name} stopped at its usage limit");
                    this.notice(Note::Info, text, Some(Act::HandOff(id)), cx);
                });
            }
        })
        .detach();
    }

    // A place in the dialog's "Continue in" row was clicked.
    fn choose_hand_off(&mut self, index: usize, cx: &mut Context<Workspace>) {
        let Some(Overlay::NewTab(dialog)) = &mut self.overlay else {
            return;
        };
        let Some(handoff) = &mut dialog.handoff else {
            return;
        };
        let Some(provider) = handoff.places.targets.get(index).map(|t| t.provider) else {
            return;
        };
        handoff.places.chosen = index;
        dialog.choose(Program::Builtin(provider));
        cx.notify();
    }

    // Beside Fork on the library's session panel.
    pub(super) fn hand_off_button(&self, t: &Tokens, cx: &mut Context<Workspace>) -> Stateful<Div> {
        button_sized(
            "library-hand-off",
            "Continue in…",
            Kind::Secondary,
            Size::Md,
            t,
        )
        .tooltip(action_tooltip(
            "Continue in another agent or account",
            "hand-off",
        ))
        .tooltip_show_delay(tooltip_delay())
        .on_click(cx.listener(|this, _, window, cx| {
            if let Some(session) = this.highlighted_session() {
                this.hand_off_session(&session, window, cx);
            }
        }))
    }

    // Debug builds' demo step hand-off=codex: the dialog for the active
    // tab, with a brief from made-up facts and that place chosen.
    #[cfg(debug_assertions)]
    pub(super) fn demo_hand_off(
        &mut self,
        place: &str,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let Some(tab) = self.kennel.tab() else {
            return;
        };
        let cwd = tab.spec.cwd.clone();
        let folder = tab.spec.folder.clone();
        let source = Source {
            tab: Some(tab.id),
            provider: Provider::Claude,
            session: None,
            transcript: None,
            roots: self.kennel.tab_roots(tab),
            cwd: cwd.clone(),
            folder,
            hold: Hold::default(),
        };
        let said = |user: bool, text: &str| facts::Said {
            user,
            text: text.into(),
        };
        let count = |what: String, times: usize| facts::Count { what, times };
        let facts = facts::Facts {
            first: Some("fix the login redirect after the session expires".into()),
            last: vec![
                said(true, "now add a test for it"),
                said(
                    false,
                    "Added a test in tests/login.rs. It fails until the redirect keeps the page you were on.",
                ),
            ],
            files: vec![
                count(cwd.join("src/login.rs").display().to_string(), 4),
                count(cwd.join("tests/login.rs").display().to_string(), 1),
            ],
            files_total: 2,
            commands: vec![count("cargo test login".into(), 3)],
            commands_total: 1,
            ..facts::Facts::default()
        };
        let transcript = PathBuf::from("/tmp/.claude/projects/-tmp/demo.jsonl");
        let brief = handoff::brief(&facts, &transcript, &cwd, Some("fix-login"));
        let places = Places {
            targets: self.hand_off_targets(&source),
            chosen: 0,
            own: source.folder.clone(),
        };
        self.open_hand_off(source, brief, places, window, cx);
        let index = match &self.overlay {
            Some(Overlay::NewTab(dialog)) => dialog.handoff.as_ref().and_then(|h| {
                h.places
                    .targets
                    .iter()
                    .position(|t| t.label == place || t.provider.label() == place)
            }),
            _ => None,
        };
        if let Some(index) = index {
            self.choose_hand_off(index, cx);
        }
    }
}

// For each place, whether its agent is there. Reads the disk, so off the UI
// thread.
fn agents_there(looks: &[(String, Vec<(String, String)>)]) -> Vec<bool> {
    let path = procs::tab_path();
    looks
        .iter()
        .map(|(command, vars)| procs::installed_with(command, vars, path.as_deref()))
        .collect()
}

// Under the run choice: each place the session can go on, the chosen one
// lit. Picking one picks its agent too.
pub(super) fn targets_section(
    dialog: &NewTab,
    t: &Tokens,
    cx: &mut Context<Workspace>,
) -> Option<Div> {
    let handoff = dialog.handoff.as_ref()?;
    let places = &handoff.places;
    let chips: Vec<Stateful<Div>> = places
        .targets
        .iter()
        .enumerate()
        .map(|(i, target)| {
            let id = SharedString::from(format!("hand-off-{i}"));
            let lit = i == places.chosen && dialog.program == Program::Builtin(target.provider);
            let chip = if lit {
                chip_lit(id, target.label.clone(), t)
            } else {
                chip(id, target.label.clone(), None, t)
            };
            chip.on_click(cx.listener(move |this, _, _, cx| this.choose_hand_off(i, cx)))
        })
        .collect();
    Some(
        div()
            .flex()
            .flex_col()
            .mt(px(FIELD_GAP))
            .child(field_label("Continue in", t))
            .child(div().flex().flex_wrap().gap(px(S6)).children(chips)),
    )
}

// In the task field's place: the brief, as kennel will type it, to read
// and change before the tab starts.
pub(super) fn brief_section(
    handoff: &HandOff,
    usable: bool,
    t: &Tokens,
    window: &Window,
    cx: &mut Context<Workspace>,
) -> Div {
    let focused = usable && handoff.brief.focus_handle(cx).is_focused(window);
    let aside = if usable {
        hint("shift+enter", "New line", t)
    } else {
        div()
            .typ(Type::Small)
            .text_color(t.text_muted)
            .child("Claude and Codex only")
    };
    let row = div()
        .flex()
        .items_end()
        .justify_between()
        .min_h(px(H_KEYCAP))
        .mb(px(S6))
        .child(field_label("Task, as the new tab gets it", t).mb_0())
        .child(aside);
    let field = area_frame(t, focused)
        .px(px(S2))
        .py(px(0.))
        .when(!usable, |el| el.opacity(DISABLED))
        .child(
            Textarea::new(&handoff.brief)
                .aria_label("Task")
                .appearance(false)
                .px_0()
                .py_0()
                .typ(Type::Body),
        );
    // What masking covers, with a mark so it reads as a note on the field
    // rather than more of its text.
    let note = div()
        .flex()
        .items_start()
        .gap(px(S6))
        .mt(px(S6))
        .typ(Type::Small)
        .text_color(t.text_muted)
        .child(
            div()
                .flex_none()
                .pt(px(S2))
                .child(icon("icons/eye-off.svg", ICON_XS, t.text_muted)),
        )
        .child("Keys and passwords are masked here only. The new agent can still read the transcript it names");
    div()
        .flex()
        .flex_col()
        .mt(px(FIELD_GAP))
        .child(row)
        .child(field)
        .child(note)
}

#[cfg(test)]
mod tests {
    // Not super::*: gpui's own test attribute would come with it.
    use super::Places;
    use crate::ui::tabs::folder_for_tab;
    use kennel::agents::Program;
    use kennel::handoff::{self, Account};
    use kennel::launch::Roots;
    use kennel::provider::Provider;
    use std::path::PathBuf;

    fn account(id: &str, claude: &str) -> Account {
        Account {
            folder: Some(id.into()),
            workspace: None,
            name: id.into(),
            claude: Some(PathBuf::from(claude)),
            codex: None,
            added: false,
        }
    }

    fn accounts() -> Vec<Account> {
        vec![
            account("work", "/h/.claude-work"),
            account("personal", "/h/.claude-personal"),
        ]
    }

    // The dialog's places for a claude session that ran in `own`.
    fn places(own: Option<&str>, claude: &str) -> Places {
        let roots = Roots {
            claude: claude.into(),
            codex: "/h/.codex".into(),
        };
        Places {
            targets: handoff::targets(Provider::Claude, &roots, own, &accounts()),
            chosen: 0,
            own: own.map(str::to_string),
        }
    }

    fn chosen(places: &Places) -> (Provider, Option<String>) {
        let t = places.target().expect("a place is chosen");
        (t.provider, t.folder.clone())
    }

    // What the new tab ends up in, as submit_new_tab and add go: the
    // folder the dialog picks, kept exactly, with `active` the folder the
    // active tab sits in.
    fn lands_in(places: &Places, program: Program, active: Option<&str>) -> Option<String> {
        let known = ["work", "personal"];
        folder_for_tab(
            places.folder_for(&program),
            true,
            |f| known.contains(&f),
            active.map(str::to_string),
        )
    }

    const CLAUDE: Program = Program::Builtin(Provider::Claude);
    const CODEX: Program = Program::Builtin(Provider::Codex);

    #[test]
    fn each_place_gives_the_new_tab_the_folder_of_its_account() {
        let mut p = places(Some("work"), "/h/.claude-work");
        // Codex beside the session, in its own folder.
        assert_eq!(chosen(&p), (Provider::Codex, Some("work".into())));
        assert_eq!(lands_in(&p, CODEX, Some("personal")), Some("work".into()));
        // Claude on the other account goes in that account's folder.
        p.chosen = 1;
        assert_eq!(chosen(&p), (Provider::Claude, Some("personal".into())));
        assert_eq!(lands_in(&p, CLAUDE, Some("work")), Some("personal".into()));
        // Another tile than the chosen place's agent: the session's own.
        assert_eq!(
            lands_in(&p, Program::Builtin(Provider::Shell), None),
            Some("work".into())
        );
        assert_eq!(lands_in(&p, CODEX, None), Some("work".into()));
    }

    #[test]
    fn a_session_in_no_folder_goes_on_in_none_even_beside_an_account_folder() {
        // The session ran on kennel's own account, and the tab you are on
        // sits in "work", whose variables set another claude account.
        let p = places(None, "/h/.claude");
        assert_eq!(chosen(&p), (Provider::Codex, None));
        assert_eq!(lands_in(&p, CODEX, Some("work")), None);
        assert_eq!(lands_in(&p, CLAUDE, Some("work")), None);
        // A folder removed while the dialog was open is not swapped for
        // the active tab's either.
        assert_eq!(
            folder_for_tab(Some("gone".into()), true, |_| false, Some("work".into())),
            None
        );
        // A plain new tab still joins the active tab's folder.
        assert_eq!(
            folder_for_tab(None, false, |_| true, Some("work".into())),
            Some("work".into())
        );
        assert_eq!(
            folder_for_tab(Some("gone".into()), false, |_| false, Some("work".into())),
            Some("work".into())
        );
    }

    #[test]
    fn only_places_whose_agent_is_on_path_stay_and_the_choice_follows() {
        // Codex missing: the codex place goes, the claude account stays.
        let mut p = places(Some("work"), "/h/.claude-work");
        assert_eq!(p.targets[0].provider, Provider::Codex);
        assert_eq!(p.retarget(&[false, true]), Some(Provider::Claude));
        assert_eq!(chosen(&p), (Provider::Claude, Some("personal".into())));
        assert!(p.targets.iter().all(|t| t.provider != Provider::Codex));
        // The place you chose stays chosen when its agent is there.
        let mut p = places(Some("work"), "/h/.claude-work");
        p.chosen = 1;
        assert_eq!(p.retarget(&[true, true]), Some(Provider::Claude));
        assert_eq!(p.targets.len(), 2);
        assert_eq!(chosen(&p), (Provider::Claude, Some("personal".into())));
        // Nothing there, or nothing said: nowhere to go.
        let mut p = places(Some("work"), "/h/.claude-work");
        assert_eq!(p.retarget(&[false, false]), None);
        assert!(p.targets.is_empty());
        assert_eq!(p.target(), None);
        let mut p = places(Some("work"), "/h/.claude-work");
        assert_eq!(p.retarget(&[]), None);
    }

    // "Continue on X" picks X, a place's or one the new tab picks for
    // itself, never the first place, which is the other agent.
    #[test]
    fn the_account_asked_for_is_the_one_chosen() {
        let dir_of = |t: &kennel::handoff::Target| -> Option<PathBuf> {
            if let Some(pick) = &t.pick {
                return Some(pick.clone());
            }
            Some(PathBuf::from(match (t.provider, t.folder.as_deref()) {
                (Provider::Codex, _) => "/h/.codex",
                (_, Some("work")) => "/h/.claude-work",
                (_, Some("personal")) => "/h/.claude-personal",
                _ => "/h/.claude",
            }))
        };
        let mut p = places(Some("work"), "/h/.claude-work");
        let listed = p.targets.len();
        p.want(
            Provider::Claude,
            "/h/.claude-personal".as_ref(),
            "personal",
            dir_of,
        );
        assert_eq!(chosen(&p), (Provider::Claude, Some("personal".into())));
        assert_eq!(p.targets.len(), listed);
        // Kennel's own, which no place lists here: added as a pick of its
        // own, in the session's folder.
        p.want(Provider::Claude, "/h/.claude".as_ref(), "default", dir_of);
        assert_eq!(p.targets.len(), listed + 1);
        let t = p.target().unwrap();
        assert_eq!(t.provider, Provider::Claude);
        assert_eq!(t.pick.as_deref(), Some("/h/.claude".as_ref()));
        assert_eq!(t.label, "claude in default");
        assert_eq!(p.folder_for(&CLAUDE), Some("work".into()));
        assert_eq!(p.pick_for(&CLAUDE), Some(PathBuf::from("/h/.claude")));
        // Asked again, it is found, not added twice.
        p.want(Provider::Claude, "/h/.claude".as_ref(), "default", dir_of);
        assert_eq!(p.targets.len(), listed + 1);
        // With every agent there it stays chosen.
        let there = vec![true; p.targets.len()];
        assert_eq!(p.retarget(&there), Some(Provider::Claude));
        assert_eq!(
            p.target().unwrap().pick.as_deref(),
            Some("/h/.claude".as_ref())
        );
    }
}
