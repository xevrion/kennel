use std::cell::Cell;
use std::rc::Rc;
use std::time::SystemTime;

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use kennel::paths::{expand_home, tilde};
use kennel::provider::Provider;
use kennel::sessions::Session;
use kennel::text::{age, fit};

use super::app_mark;
use super::controls::{
    Kind, Named, Size, Tone, action_tooltip, badge, button_sized, ghost_sm, icon, key_button_with,
    middle, row, section_label, tooltip, tooltip_delay, tooltip_keyed,
};
use super::marks;
use super::settings::Section;
use super::style::px;
use super::style::{
    H_BUTTON_MD, H_LIST_ROW, ICON, ICON_EMPTY, ICON_SM, R_LG, R_MD, S2, S4, S6, S8, S12, S16, S24,
    S32, Type, TypeExt, W_EMPTY_LINE, text_width,
};
use super::theme::{self, Elevation, Tokens, UI_AVG, UI_LABEL};
use super::workspace::{SidebarMode, Workspace};
use crate::actions::{RetryTab, WakeTab};
use crate::app::{Slept, Status, Tab, folder_gone_text};
use crate::keys;
use crate::procs;

// The widest the state bar and the card grow, and the welcome column's
// width, which widens for the recent sessions' titles.
pub(super) const CARD: f32 = 480.;
// The state bar's height: a medium button with room round it, the same
// with buttons or only words.
const BAR_H: f32 = H_BUTTON_MD + 2. * S8;
// The most characters of state the narrowest pane's bar always shows whole.
const BAR_SHORT: usize = 20;
const WELCOME: f32 = 440.;
const WELCOME_WIDE: f32 = 480.;
// The welcome's height, near enough for the pane to place it before
// layout: from its mark to a full recent list, with the line saying what
// kennel found.
const FOUND_GAP: f32 = S8;
const FOUND_LINE: f32 = 16.;
pub(super) const WELCOME_HEIGHT: f32 = 474. + FOUND_GAP + FOUND_LINE;
// How many sessions the welcome offers to reopen, and from how many on it
// says how many there are in all.
const RECENT: usize = 5;
const COUNT_FROM: usize = 6;
// Lines of an exited program's last output a card shows.
const LAST_LINES: usize = 8;
// The age column on a recent session's row.
const AGE: f32 = 40.;
// About how wide a character of the sans is at Small's 13 px, a step over
// the 12 px label's average.
const SMALL_AVG: f32 = UI_LABEL * 13. / 12.;
// The share of a recent session's row its folder may take before it is cut:
// a folder is short and says where, so it shows whole and the title gives
// way, down to the rest of the row.
const PATH_SHARE: f32 = 0.55;

// The mark's size on the welcome.
const MARK_SIZE: f32 = 40.;

// What the welcome keeps while it shows: which agents are installed and the
// recent session the arrow keys are on.
#[derive(Default)]
pub struct Welcome {
    // claude, then codex, once the check off the UI thread is back.
    agents: Option<[bool; 2]>,
    checking: bool,
    // Something since the last check may have changed what it would find:
    // the window came back, or the agents changed. The old answer shows
    // until the new one is in, so nothing on the welcome blinks.
    stale: bool,
    // "Open Session…" was on screen, so it stays (offers_open).
    open_shown: bool,
    selected: Option<usize>,
    // The arrow keys moved in the recent sessions, so the one they are on
    // is highlighted. Until then nothing in the list looks chosen.
    keyed: bool,
    // A frame went by before the recent sessions were known, so they fade
    // in when they come.
    waited: bool,
    // What the welcome-agents demo step says the check found, which every
    // real check that comes back after it gives way to.
    #[cfg(debug_assertions)]
    pretend: Option<[bool; 2]>,
}

// The buttons of a card in the pane are the state bar's: the same size, in
// the same place at its foot, so the way back never moves between a tab
// that is asleep and one that exited. Their keys are in their tooltips.
fn card_button(
    id: impl Into<ElementId>,
    label: &str,
    combo: &str,
    kind: Kind,
    t: &Tokens,
) -> Stateful<Div> {
    key_button_with(id, label, combo, kind, Size::Md, false, t)
}

impl Welcome {
    // The recent list holds `count` sessions now. The newest is chosen as
    // soon as the list is there, so enter picks it up at once, and a check
    // that found an agent gone shortens the list under the choice.
    fn recent_listed(&mut self, count: usize) {
        if count > 0 && self.selected.is_none() {
            self.selected = Some(0);
        }
        if let Some(i) = self.selected
            && i >= count
        {
            self.selected = count.checked_sub(1);
        }
    }

    // An arrow pressed in a list of `count` recent sessions.
    fn recent_step(&mut self, step: isize, count: usize) {
        self.selected = Some(next_recent(self.selected, self.keyed, step, count));
        self.keyed = true;
    }

    // A recent session was opened, so the next welcome starts afresh.
    fn recent_opened(&mut self) {
        self.selected = None;
        self.keyed = false;
    }

    // How row `i` of the recent list draws: highlighted only once the arrow
    // keys are in the list, and, before that, whether it is the one enter
    // reopens, which a screen reader is told since nothing shows it.
    fn recent_row(&self, i: usize) -> (bool, bool) {
        let chosen = self.selected == Some(i);
        (chosen && self.keyed, chosen && !self.keyed)
    }

    // Looks for the agents again the next time the welcome draws. A check
    // that is already out runs once more after it, so its answer, from
    // before, is never the last word.
    pub fn recheck(&mut self) {
        self.stale = true;
    }

    // Coming back to the window looks again only for an agent that wasn't
    // there, which may have been installed meanwhile.
    pub fn recheck_missing(&mut self) {
        if self.agents.is_some_and(|f| !f[0] || !f[1]) {
            self.recheck();
        }
    }

    // Whether the welcome's next frame starts a check, and marks it started.
    fn start_check(&mut self) -> bool {
        if self.checking || (self.agents.is_some() && !self.stale) {
            return false;
        }
        self.checking = true;
        self.stale = false;
        true
    }

    fn checked(&mut self, found: [bool; 2]) {
        self.agents = Some(found);
        #[cfg(debug_assertions)]
        if let Some(pretend) = self.pretend {
            self.agents = Some(pretend);
        }
        self.checking = false;
    }

    // The welcome-agents demo step: the check answers this from now on,
    // and the welcome shows what it would have with this answer from its
    // first frame.
    #[cfg(debug_assertions)]
    pub fn pretend(&mut self, found: [bool; 2]) {
        self.pretend = Some(found);
        self.agents = Some(found);
        self.open_shown = false;
    }
}

impl Workspace {
    // Whether a sleeping tab's folder is gone, for its card. A look at the
    // disk on a hung network folder would freeze the window, so it is read
    // off the UI thread the first time the card draws, and again once you
    // switch to the tab or wake it (forget_folder); until then the card
    // says nothing of it.
    fn folder_gone(&self, tab: &Tab, cx: &mut Context<Workspace>) -> bool {
        if !matches!(tab.status, Status::Sleeping) {
            return false;
        }
        let id = tab.id;
        let known = self.folders.borrow().get(&id).copied();
        if let Some(there) = known {
            return folder_gone(&tab.status, there);
        }
        self.folders.borrow_mut().insert(id, None);
        let cwd = tab.spec.cwd.clone();
        cx.spawn(async move |this, cx| {
            let there = cx.background_spawn(async move { cwd.is_dir() }).await;
            let _ = this.update(cx, |this, cx| {
                this.folders.borrow_mut().insert(id, Some(there));
                if !there {
                    cx.notify();
                }
            });
        })
        .detach();
        false
    }

    pub(super) fn forget_folder(&self, id: u64) {
        self.folders.borrow_mut().remove(&id);
    }

    // What a pane shows over a tab that isn't running: the bar for the
    // plain cases, the card for the ones with more to tell.
    pub(super) fn shows(&self, tab: &Tab, cx: &mut Context<Workspace>) -> Shows {
        let moved = tab.moved.is_some() || self.kennel.resume_account(tab.id).is_some();
        shows(&tab.status, self.folder_gone(tab, cx), moved)
    }

    // The way back for a tab that isn't running, as its button says it. An
    // agent that can't resume this tab's session starts over too.
    fn wake_label(&self, tab: &Tab) -> &'static str {
        let session = tab.spec.session.as_deref();
        let fresh = tab.spec.is_shell()
            || (tab.spec.agent.as_deref())
                .is_some_and(|name| self.kennel.agent(name).is_none_or(|a| !a.resumes(session)));
        match &tab.status {
            Status::Exited { .. } if fresh => "Start Again",
            Status::Exited { .. } => "Resume",
            Status::Failed(_) => "Retry",
            _ => "Wake",
        }
    }

    // The bar at the foot of a pane whose tab is asleep or exited, over its
    // last screen: what state it is in, the way back and Close.
    // The filled button, which takes enter, is only in the pane with the
    // keys; another pane's bar is the same with a quieter button, and
    // `spared` is where its buttons are drawn, so a press on them leaves
    // the keys to their click. A tab on its way has no bar: its pane
    // header says "Starting", the one place that does.
    pub(super) fn render_state_bar(
        &self,
        index: usize,
        focused: bool,
        spared: Option<Rc<Cell<Option<Bounds<Pixels>>>>>,
        t: &Tokens,
        cx: &mut Context<Workspace>,
    ) -> Div {
        let Some(tab) = self.kennel.tabs.get(index) else {
            return div();
        };
        let id = tab.id;
        // Starting, or looked at before it does: the header says so.
        if tab.holding() || tab.waking {
            return div();
        }
        let gone = self.folder_gone(tab, cx);
        let words = match state_words(&tab.status, tab.slept, gone, true) {
            (words, true) => (words, t.danger_text),
            (words, false) => (words, t.text_secondary),
        };
        let label = self.wake_label(tab);
        let wake = match focused {
            true => key_button_with(
                "bar-wake",
                label,
                &keys::key("wake-tab"),
                Kind::Primary,
                Size::Md,
                false,
                t,
            )
            .on_click(cx.listener(move |this, _, window, cx| this.wake(id, window, cx))),
            false => button_sized(("side-wake", id), label, Kind::Secondary, Size::Md, t).on_click(
                cx.listener(move |this, _, window, cx| {
                    this.focus_pane_by_press(id, window, cx);
                    this.wake(id, window, cx);
                }),
            ),
        };
        // The close key closes the focused pane's tab, so only that pane's
        // button names it.
        let close = match focused {
            true => key_button_with(
                ("bar-close", id),
                "Close Tab",
                &keys::key("close-tab"),
                Kind::Ghost,
                Size::Md,
                false,
                t,
            ),
            false => button_sized(("bar-close", id), "Close Tab", Kind::Ghost, Size::Md, t),
        }
        .on_click(cx.listener(move |this, _, window, cx| this.ask_close(id, window, cx)));
        let buttons = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(S4))
            .child(wake)
            .child(close)
            .when_some(spared, |el, spared| {
                el.on_children_prepainted(move |children, _, _| {
                    let first = children.first().copied();
                    spared.set(first.zip(children.last()).map(|(a, b)| a.union(b)));
                })
            });
        state_bar(None, words, Some(buttons.into_any_element()), t)
    }

    // A sleeping, exited or failed tab with more to say than the bar has
    // room for: what happened, its last output or why, and the way back.
    // The header already names the tab, its program, its folder and its
    // note, so the card doesn't say them again. It is the state bar grown
    // upward: as wide, on the same foot (card_dock), with its buttons on
    // the right where the bar's are. Never more than one filled button.
    pub(super) fn render_card(&self, cx: &mut Context<Workspace>) -> AnyElement {
        let t = theme::tokens(cx).clone();
        let Some(tab) = self.kennel.tab() else {
            return Empty.into_any_element();
        };
        let id = tab.id;
        let action = self.wake_label(tab);
        let gone = self.folder_gone(tab, cx);
        let state = match state_words(&tab.status, tab.slept, gone, false) {
            (words, true) => (words, t.danger_text),
            (words, false) => (words, t.text_primary),
        };
        let missing = match &tab.status {
            Status::Failed(message) => missing_program(message),
            _ => None,
        };
        let detail = match &tab.status {
            Status::Exited { last_lines, .. } => last_output(last_lines, &t),
            Status::Failed(message) => Some(failure(message, &t)),
            _ if gone => Some(failure(
                &folder_gone_text(&tab.spec.cwd, &self.kennel.home),
                &t,
            )),
            _ => None,
        };
        // A retry can only fail while the program is missing, so then
        // setting up agents is the filled button and takes enter.
        let (kind, key) = match missing {
            Some(_) => (Kind::Secondary, "retry-tab"),
            None if gone => (Kind::Secondary, "wake-tab"),
            None => (Kind::Primary, "wake-tab"),
        };
        // A session under another account than the tab's place gives it:
        // enter moves the tab back there, and it can start over here
        // instead (Kennel::launch). With no place to move back to, enter
        // puts the tab on its session's account itself, and with one it
        // can also stay here on that account.
        let moved = tab.moved.clone();
        let back = moved.as_ref().is_some_and(|m| m.back.is_some());
        let resume = (self.kennel.resume_account(id))
            .map(|other| format!("Resume on {}", fit(&other.name, 20)));
        let wake = match (back, &resume) {
            (true, _) => card_button("card-wake", "Move Back", &keys::key(key), kind, &t)
                .on_click(cx.listener(move |this, _, window, cx| this.move_back(id, window, cx))),
            (false, Some(label)) => card_button("card-wake", label, &keys::key(key), kind, &t)
                .on_click(
                    cx.listener(move |this, _, window, cx| this.resume_on_own(id, window, cx)),
                ),
            (false, None) => card_button("card-wake", action, &keys::key(key), kind, &t)
                .on_click(cx.listener(move |this, _, window, cx| this.wake(id, window, cx))),
        };
        let stay = resume.filter(|_| back).map(|label| {
            button_sized("card-resume", &label, Kind::Secondary, Size::Md, &t).on_click(
                cx.listener(move |this, _, window, cx| this.resume_on_own(id, window, cx)),
            )
        });
        let start_over = moved.is_some().then(|| {
            let key = keys::key("retry-tab");
            card_button("card-new", "New Session", &key, Kind::Secondary, &t)
                .on_click(cx.listener(move |this, _, window, cx| this.start_over(id, window, cx)))
        });
        let close = card_button(
            "card-close",
            "Close Tab",
            &keys::key("close-tab"),
            Kind::Ghost,
            &t,
        )
        .on_click(cx.listener(move |this, _, window, cx| this.ask_close(id, window, cx)));
        let setup = missing.is_some().then(|| {
            let key = keys::key("wake-tab");
            card_button("card-agents", "Set Up Agents", &key, Kind::Primary, &t)
                .on_click(cx.listener(|this, _, window, cx| this.open_settings(window, cx)))
        });
        div()
            .flex()
            .flex_col()
            .flex_none()
            .w_full()
            .max_w(px(CARD))
            .pt(px(S16))
            .pl(px(S16))
            .pr(px(S8))
            .rounded(px(R_LG))
            .bg(t.overlay)
            .shadow(t.shadow(Elevation::Popover))
            .child(
                // The words keep S16 from both edges, as the bar's do; the
                // buttons below sit S8 from the right, as the bar's do.
                div()
                    .flex()
                    .flex_col()
                    .pr(px(S8))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .typ(Type::BodyStrong)
                            .text_color(state.1)
                            .child(state.0),
                    )
                    // Asleep without you asking: say so, so it doesn't look
                    // like a crash.
                    .when_some(tab.slept.map(|s| s.describe()), |el, slept| {
                        el.child(
                            div()
                                .mt(px(S4))
                                .typ(Type::Small)
                                .text_color(t.text_secondary)
                                .child(slept),
                        )
                    })
                    .when_some(detail, |el, detail| {
                        el.child(div().mt(px(S12)).child(detail))
                    }),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_end()
                    .gap(px(S4))
                    .min_h(px(BAR_H))
                    .py(px(S8))
                    .children(setup)
                    .child(wake)
                    .children(stay)
                    .children(start_over)
                    .child(close),
            )
            .into_any_element()
    }

    // Enter does what the card's filled button does: for a program that
    // isn't installed that is setting up agents, and alt+r retries anyway;
    // for a session under another account, moving the tab back (or putting
    // it on that account when nothing points there), and alt+r starts a new
    // session instead. Otherwise enter goes on to wake the tab.
    pub(super) fn card_keys(
        &self,
        el: Stateful<Div>,
        cx: &mut Context<Workspace>,
    ) -> Stateful<Div> {
        el.on_action(cx.listener(|this, _: &WakeTab, window, cx| {
            let missing = this.kennel.tab().is_some_and(|tab| match &tab.status {
                Status::Failed(message) => missing_program(message).is_some(),
                _ => false,
            });
            let back = (this.kennel.tab())
                .filter(|tab| tab.moved.as_ref().is_some_and(|m| m.back.is_some()))
                .map(|tab| tab.id);
            let resume = (this.kennel.tab())
                .map(|tab| tab.id)
                .filter(|&id| back.is_none() && this.kennel.resume_account(id).is_some());
            if !missing && back.is_none() && resume.is_none() {
                cx.propagate();
                return;
            }
            if this.overlay.is_some() {
                return;
            }
            match (back, resume) {
                (Some(id), _) => this.move_back(id, window, cx),
                (None, Some(id)) => this.resume_on_own(id, window, cx),
                (None, None) => this.open_settings(window, cx),
            }
        }))
        .on_action(cx.listener(|this, _: &RetryTab, window, cx| {
            let idle = this.overlay.is_none();
            let Some(tab) = this.kennel.tab().filter(|_| idle) else {
                return;
            };
            let id = tab.id;
            match tab.moved.is_some() {
                true => this.start_over(id, window, cx),
                false => this.wake(id, window, cx),
            }
        }))
    }

    // Puts a tab whose session is under another account back where that
    // account is, and wakes it there.
    pub(super) fn move_back(&mut self, id: u64, window: &mut Window, cx: &mut Context<Workspace>) {
        let before = self.kennel.tab().map(|t| t.id);
        if !self.kennel.move_back(id) {
            return;
        }
        self.save(cx);
        // Moving back to a folder in another workspace brought that one
        // on screen.
        if self.kennel.tab().map(|t| t.id) != before {
            self.hand_focus(before, cx);
            self.focus_active(window, cx);
        }
        self.wake(id, window, cx);
    }

    // Puts a tab whose session is under an account no place here gives on
    // that account by its own pick, and wakes it there.
    pub(super) fn resume_on_own(
        &mut self,
        id: u64,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        if !self.kennel.resume_on_own(id) {
            return;
        }
        self.save(cx);
        self.wake(id, window, cx);
    }

    // A new session for a tab whose own is under another account, which
    // stays there for the picker to open.
    pub(super) fn start_over(&mut self, id: u64, window: &mut Window, cx: &mut Context<Workspace>) {
        if let Some(index) = self.kennel.index_of(id) {
            self.start(index, true, window, cx);
        }
    }

    // The window with no tabs: what kennel is, whether it can find your
    // agents, the two ways in, and the sessions you could pick up again.
    // It is there in one frame, as a native window's content is. What
    // comes back later from the disk only fills in or adds below, so
    // nothing above it moves. A workspace with nothing in it while others
    // have tabs is an empty state instead: which one this is and how tabs
    // get here, with the same ways in and no first-run news.
    pub(super) fn render_empty(
        &mut self,
        mode: SidebarMode,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> AnyElement {
        let t = theme::tokens(cx).clone();
        self.prepare_welcome(window, cx);
        let count = self.recent().len();
        let listed = count > 0;
        self.welcome.recent_listed(count);
        let column = if listed { WELCOME_WIDE } else { WELCOME };
        let width = px(column).min(self.pane_width(mode, window) - px(2. * S24));
        let scanned = self.sessions.as_deref().map(<[Session]>::len);
        let agent = self.welcome.agents.is_some_and(|f| f[0] || f[1]);
        let recent = match below(listed, scanned, agent) {
            Below::Recent => self.render_recent(width, &t, cx),
            Below::NoSessions => Some(self.render_no_sessions(&t)),
            Below::Nothing => None,
        };
        let first_run = self.kennel.tabs.is_empty();
        let providers = self
            .sessions
            .as_deref()
            .map(|s| s.iter().map(|s| s.provider));
        let found_line = found(self.welcome.agents.is_some(), providers).filter(|_| first_run);
        // A list the welcome's first frame already has is just there; one
        // the scan brings later fades in where it lands.
        let arrived = recent.is_some() || found_line.is_some();
        if arrived && !self.fx.recent.shown() {
            let snap = self.calm(cx) || !self.welcome.waited;
            self.fx.recent.show(snap);
            window.request_animation_frame();
        } else if !arrived {
            self.welcome.waited = true;
        }
        let recent = recent.map(|list| list.opacity(self.fx.recent.opacity()));
        let found_opacity = found_opacity(found_line.is_some(), self.fx.recent.opacity());
        let found = self.welcome.agents;
        // Neither agent on PATH and none of your own: say what kennel needs
        // and where to add one, instead of leaving only a shell.
        let none_found = found == Some([false, false]) && self.kennel.agents.is_empty();
        // With no session to open or no agent to open it, "Open Session…"
        // would lead to a picker that only says so again. Once on screen
        // it stays, so "New Tab…" never moves under you.
        let dead_end = none_found || below(listed, scanned, agent) == Below::NoSessions;
        let pending = found.is_none() || scanned.is_none();
        let offer_open = offers_open(self.welcome.open_shown, dead_end, pending);
        self.welcome.open_shown |= offer_open;
        let add_agent = |cx: &mut Context<Workspace>, size: Size| {
            button_sized("empty-agents", "Add an Agent", Kind::Secondary, size, &t).on_click(
                cx.listener(|this, _, window, cx| {
                    if this.overlay.is_none() {
                        this.open_settings_at(Section::Agents, window, cx);
                    }
                }),
            )
        };
        // In the place of "Open Session…" when that would lead nowhere.
        let add_in_actions = (none_found && !offer_open).then(|| add_agent(cx, Size::Lg));
        let no_agents = none_found.then(|| {
            div()
                .flex()
                .flex_col()
                .items_center()
                .child(
                    div()
                        .mt(px(S12))
                        .max_w(px(W_EMPTY_LINE))
                        .text_center()
                        .typ(Type::Prose)
                        .text_color(t.text_muted)
                        .child(
                            "Kennel runs the agents installed on your PATH. Install Claude Code \
                             or Codex, or add your own.",
                        ),
                )
                .when(offer_open, |el| {
                    el.child(div().mt(px(S12)).child(add_agent(cx, Size::Md)))
                })
        });
        let new = card_button(
            "empty-new",
            "New Tab…",
            &keys::key("new-tab"),
            Kind::Primary,
            &t,
        )
        .on_click(cx.listener(|this, _, window, cx| {
            if this.overlay.is_none() {
                this.open_new_tab(window, cx);
            }
        }));
        let open_key = keys::key("open-session");
        let open = offer_open.then(|| {
            card_button(
                "empty-open",
                "Open Session…",
                &open_key,
                Kind::Secondary,
                &t,
            )
            .on_click(cx.listener(|this, _, window, cx| {
                if this.overlay.is_none() {
                    this.open_picker(window, cx);
                }
            }))
        });
        let header = match first_run {
            true => self.welcome_header(width, found_line, found_opacity, window, &t),
            false => empty_space_header(&self.kennel, &t),
        };
        let actions = div().mt(px(S24)).flex().flex_col().items_center().child(
            div()
                .flex()
                .flex_wrap()
                .justify_center()
                .gap(px(S8))
                .child(new)
                .children(open)
                .children(add_in_actions),
        );
        div()
            .flex()
            .flex_col()
            .flex_none()
            .items_center()
            .w(width)
            .child(header.children(no_agents))
            .child(actions)
            .child(div().w_full().children(recent))
            .children(self.accounts_found_card(&t, cx))
            .into_any_element()
    }

    // The first run's top: the mark, the name and what it is, the line
    // saying what kennel found on this computer, and which agents are on
    // PATH. The found line and the badges keep their room, unseen, while
    // the scan and the check run, so nothing below moves when they fill in.
    fn welcome_header(
        &self,
        width: Pixels,
        found_line: Option<String>,
        found_opacity: f32,
        window: &Window,
        t: &Tokens,
    ) -> Div {
        let found = self.welcome.agents;
        let agents = [(Provider::Claude.name(), 0), (Provider::Codex.name(), 1)]
            .map(|(name, i)| agent_badge(name, found.map(|f| f[i]), t));
        div()
            .flex()
            .flex_col()
            .items_center()
            .child(
                img(app_mark::mark(MARK_SIZE, window.scale_factor()))
                    .size(px(MARK_SIZE))
                    .flex_none(),
            )
            .child(
                div()
                    .mt(px(S12))
                    .typ(Type::Display)
                    .text_color(t.text_primary)
                    .child("Kennel"),
            )
            .child(
                div()
                    .mt(px(S4))
                    .typ(Type::Small)
                    .text_color(t.text_muted)
                    .child("A quiet home for your coding agents"),
            )
            .child(
                div()
                    .mt(px(FOUND_GAP))
                    .h(px(FOUND_LINE))
                    .max_w(width)
                    .truncate()
                    .typ(Type::Small)
                    .text_color(t.text_secondary)
                    .opacity(found_opacity)
                    .children(found_line),
            )
            .child(
                div()
                    .mt(px(S16))
                    .flex()
                    .gap(px(S6))
                    .when(found.is_none(), |el| el.opacity(0.))
                    .children(agents),
            )
    }

    // The welcome's one-time work, started from its first frame and never
    // holding it up: the agent check and the session scan.
    fn prepare_welcome(&mut self, window: &mut Window, cx: &mut Context<Workspace>) {
        if self.welcome.start_check() {
            // The commands the agents are set up with, which may be paths.
            let commands = ["claude", "codex"].map(|name| {
                let command = self.kennel.agent(name).map_or(name, |a| a.command.as_str());
                expand_home(command, &self.kennel.home)
                    .to_string_lossy()
                    .into_owned()
            });
            cx.spawn(async move |this, cx| {
                let found = cx
                    .background_spawn(async move {
                        let path = procs::tab_path();
                        commands.map(|c| procs::installed(&c, path.as_deref()))
                    })
                    .await;
                let _ = this.update(cx, |this, cx| {
                    this.welcome.checked(found);
                    cx.notify();
                });
            })
            .detach();
        }
        if self.sessions.is_none() && !self.scanning {
            cx.on_next_frame(window, |this, _, cx| this.scan(cx));
        }
        // A first run looks for more accounts on this computer, once.
        if self.offers_found_accounts() && self.found_accounts.is_none() {
            self.find_accounts(cx);
        }
    }

    // The sessions the welcome offers, newest first. None until both the
    // scan and the agent check are back, so the list arrives once, whole;
    // and none for an agent that isn't installed, which could only fail to
    // start.
    pub(super) fn recent(&self) -> Vec<&Session> {
        self.reopenable().take(RECENT).collect()
    }

    // Every session an installed agent could pick up again, newest first.
    fn reopenable(&self) -> impl Iterator<Item = &Session> {
        let found = self.welcome.agents;
        let list = found.and(self.sessions.as_deref()).unwrap_or_default();
        list.iter()
            .filter(move |session| match (session.provider, found) {
                (Provider::Claude, Some(found)) => found[0],
                (Provider::Codex, Some(found)) => found[1],
                _ => true,
            })
    }

    // The recent sessions in rows like the picker's. Nothing at all while
    // they aren't known or when there are none. A row's tooltip has its
    // whole title, which the row may cut, and the key that reopens it.
    fn render_recent(&self, width: Pixels, t: &Tokens, cx: &mut Context<Workspace>) -> Option<Div> {
        let list = self.recent();
        if list.is_empty() {
            return None;
        }
        let now = SystemTime::now();
        // Title and path share what the card's padding, the row's, the
        // mark, the gaps and the age leave. The path is a place, so it is
        // in the interface's sans, as in the picker. It takes what its
        // title leaves and at least PATH_SHARE of the row, and is cut in
        // the middle only past that; the title gives way at its end.
        let text = width - px(2. * S6 + 2. * S12 + ICON + 3. * S8 + AGE);
        let reopen = keys::first("wake-tab");
        // The highlight shows once the arrow keys are in the list; before
        // that enter still reopens the newest (welcome_keys), and its row
        // tells a screen reader so.
        let rows = list.into_iter().enumerate().map(|(i, session)| {
            let (selected, reopens) = self.welcome.recent_row(i);
            let path = tilde(&session.cwd, &self.kennel.home);
            let label = self.kennel.label(session).to_string();
            let room = (text - px(text_width(&label, UI_AVG))).max(text * PATH_SHARE);
            let path_chars = (room / px(SMALL_AVG)).floor().max(6.) as usize;
            let row = row(("recent", i), selected, H_LIST_ROW, t)
                .w_full()
                .px(px(S12))
                .gap(px(S8))
                .child(marks::provider(session.provider, t.text_secondary, t))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .typ(Type::Body)
                        .text_color(t.text_primary)
                        .child(label.clone()),
                )
                .child(
                    div()
                        .flex_none()
                        .typ(Type::Small)
                        .text_color(t.text_muted)
                        .child(middle(&path, path_chars)),
                )
                .child(
                    div()
                        .flex_none()
                        .w(px(AGE))
                        .text_right()
                        .typ(Type::Caption)
                        .text_color(t.text_muted)
                        .child(age(session.modified, now)),
                )
                .on_click(cx.listener(move |this, _, window, cx| this.open_recent(i, window, cx)))
                .when_some(reopen.as_ref().filter(|_| reopens), |row, key| {
                    row.aria_description(format!("{key} reopens it"))
                });
            match &reopen {
                Some(key) => row.tooltip(tooltip_keyed(label, key.clone())),
                None => row.tooltip(tooltip(label, None)),
            }
            .tooltip_show_delay(tooltip_delay())
        });
        // With more on disk than the list shows, the way to all of them.
        let total = self.reopenable().count();
        let all = (total >= COUNT_FROM).then(|| {
            ghost_sm("recent-all", Role::Button, "Every Session", t)
                .gap(px(S6))
                .on_click(cx.listener(|this, _, window, cx| {
                    if this.overlay.is_none() {
                        this.open_picker(window, cx);
                    }
                }))
                .tooltip(action_tooltip("Every session", "open-session"))
                .tooltip_show_delay(tooltip_delay())
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(S4))
                        .typ(Type::Small)
                        .text_color(t.text_muted)
                        .child("All")
                        .child(div().tabular_nums().child(total.to_string())),
                )
        });
        // The count's last digit lines up with the ages below.
        Some(
            recent_card(t)
                .child(section_label("Recent", t).pr(px(S6)).children(all))
                .child(
                    div()
                        .id("recent-list")
                        .list_box("Recent")
                        .flex()
                        .flex_col()
                        .gap(px(S2))
                        .children(rows),
                ),
        )
    }

    // In the recent sessions' place once the scan found none on disk (see
    // `below`): the same card, saying where they will come from, so the
    // welcome keeps its shape from the first run to the next.
    fn render_no_sessions(&self, t: &Tokens) -> Div {
        recent_card(t).child(section_label("Recent", t)).child(
            div()
                .flex()
                .flex_col()
                .items_center()
                .px(px(S16))
                .pt(px(S8))
                .pb(px(S16))
                .text_center()
                .child(
                    div()
                        .typ(Type::BodyStrong)
                        .text_color(t.text_primary)
                        .child(super::picker::NO_SESSIONS),
                )
                .child(
                    div()
                        .mt(px(S2))
                        .max_w(px(W_EMPTY_LINE))
                        .typ(Type::Prose)
                        .text_color(t.text_muted)
                        .child("Once you've worked in one, it shows up here, ready to reopen"),
                ),
        )
    }

    // A recent session from the welcome opens like one from the picker: in
    // its tab if it has one, after asking if another terminal may have it.
    fn open_recent(&mut self, index: usize, window: &mut Window, cx: &mut Context<Workspace>) {
        let Some(session) = self.recent().get(index).map(|s| (*s).clone()) else {
            return;
        };
        self.welcome.recent_opened();
        self.open_looked(session, None, window, cx);
    }

    // Up and down move through the recent sessions and enter opens the one
    // they are on; the welcome holds focus while there are no tabs.
    pub(super) fn welcome_keys(
        &self,
        el: Stateful<Div>,
        cx: &mut Context<Workspace>,
    ) -> Stateful<Div> {
        el.on_key_down(cx.listener(|this, e: &KeyDownEvent, _, cx| {
            let count = this.recent().len();
            let step: isize = match e.keystroke.key.as_str() {
                "down" => 1,
                "up" => -1,
                _ => return,
            };
            if count == 0 || e.keystroke.modifiers.modified() {
                return;
            }
            this.welcome.recent_step(step, count);
            cx.stop_propagation();
            cx.notify();
        }))
        .on_action(cx.listener(|this, _: &WakeTab, window, cx| {
            if let Some(i) = this.welcome.selected {
                this.open_recent(i, window, cx);
            }
        }))
    }
}

// Where an arrow press takes the welcome's highlight among `count` recent
// sessions. The first one lands on the newest, down, or on the oldest, up,
// whatever enter would have reopened before it; after that it steps, round
// at the ends.
fn next_recent(selected: Option<usize>, keyed: bool, step: isize, count: usize) -> usize {
    match (selected, keyed) {
        (_, false) if step > 0 => 0,
        (None, _) | (_, false) => count - 1,
        (Some(i), true) => (i as isize + step).rem_euclid(count as isize) as usize,
    }
}

// The card the recent sessions sit on: raised a step off the pane, padded
// like the palette's list so the rows' corners sit concentric inside it.
fn recent_card(t: &Tokens) -> Div {
    div()
        .mt(px(S32))
        .flex()
        .flex_col()
        .w_full()
        .p(px(S6))
        .gap(px(S2))
        .rounded(px(R_LG))
        .bg(t.raised)
        .shadow(t.shadow(Elevation::Raised))
}

// A workspace with no tabs while others have some: the empty state's
// shape, under the workspaces' own icon, naming this one and how tabs get
// here.
fn empty_space_header(kennel: &crate::app::Kennel, t: &Tokens) -> Div {
    let (title, line) = super::workspaces::empty_words(kennel);
    div()
        .flex()
        .flex_col()
        .items_center()
        .text_center()
        .child(icon(super::workspaces::ICON, ICON_EMPTY, t.text_muted))
        .child(
            div()
                .mt(px(S12))
                .typ(Type::Title)
                .text_color(t.text_primary)
                .child(title),
        )
        .child(
            div()
                .mt(px(S4))
                .max_w(px(W_EMPTY_LINE))
                .typ(Type::Prose)
                .text_color(t.text_muted)
                .child(line),
        )
}

// What the welcome shows under its title: the recent sessions once there
// are some, a note that there are none yet once the scan (`scanned`, how
// many it found) came back empty and an agent is installed, else nothing.
// Without an agent the note about installing one says enough.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Below {
    Recent,
    NoSessions,
    Nothing,
}

// Whether the welcome offers "Open Session…": while what's on disk and
// installed isn't known yet, while it would lead somewhere, and always
// once it has been on screen.
fn offers_open(shown: bool, dead_end: bool, pending: bool) -> bool {
    shown || pending || !dead_end
}

fn below(listed: bool, scanned: Option<usize>, agent: bool) -> Below {
    match (listed, scanned, agent) {
        (true, _, _) => Below::Recent,
        (false, Some(0), true) => Below::NoSessions,
        _ => Below::Nothing,
    }
}

// How many Claude and Codex sessions there are among these.
fn counts(providers: impl Iterator<Item = Provider>) -> (usize, usize) {
    providers.fold((0, 0), |(a, b), p| match p {
        Provider::Claude => (a + 1, b),
        Provider::Codex => (a, b + 1),
        _ => (a, b),
    })
}

// The found line, from every session on disk once the check for agents is
// in, so it comes with the recent ones, and counting an agent's not on
// PATH.
fn found(checked: bool, providers: Option<impl Iterator<Item = Provider>>) -> Option<String> {
    let (claude, codex) = counts(providers.filter(|_| checked)?);
    found_line(claude, codex)
}

// The found line fades in with the recent sessions, and keeps its room
// unseen while there is nothing to say.
fn found_opacity(found: bool, recent: f32) -> f32 {
    if found { recent } else { 0. }
}

// "Kennel found 182 Claude and 32 Codex sessions on this computer", naming
// only the agents it found any of, or nothing when it found none.
fn found_line(claude: usize, codex: usize) -> Option<String> {
    let named: Vec<String> = [(claude, "Claude"), (codex, "Codex")]
        .into_iter()
        .filter(|(count, _)| *count > 0)
        .map(|(count, name)| format!("{count} {name}"))
        .collect();
    let noun = match claude + codex {
        0 => return None,
        1 => "session",
        _ => "sessions",
    };
    Some(format!(
        "Kennel found {} {noun} on this computer",
        named.join(" and ")
    ))
}

// "Claude" with a check when it is on PATH, "Codex not found" when it is
// not, and plain while the check runs.
fn agent_badge(name: &'static str, found: Option<bool>, t: &Tokens) -> Div {
    match found {
        Some(true) => {
            badge(name, Tone::Ok, t)
                .gap(px(S4))
                .child(icon("icons/check.svg", ICON_SM, t.ok_text))
        }
        Some(false) => badge(format!("{name} not found"), Tone::Neutral, t),
        None => badge(name, Tone::Neutral, t),
    }
}

// The program a failed start could not find, from its message.
pub(super) fn missing_program(message: &str) -> Option<&str> {
    message
        .split_once(" isn't on your PATH")
        .map(|(program, _)| program)
}

// What a pane shows over a tab that isn't running.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Shows {
    // The bar at its foot, over the last screen: asleep, or exited with
    // nothing to show for it.
    Bar,
    // The whole card: a failed start, exited with its last lines, a folder
    // that went, or a session under another account.
    Card,
}

fn shows(status: &Status, gone: bool, moved: bool) -> Shows {
    match status {
        _ if gone || moved => Shows::Card,
        Status::Failed(_) => Shows::Card,
        Status::Exited { last_lines, .. } if last_lines.iter().any(|l| !l.trim().is_empty()) => {
            Shows::Card
        }
        _ => Shows::Bar,
    }
}

// A tab's state in words, and whether it went wrong. A tab kennel put to
// sleep says why, so it doesn't look like a crash, when `why` (the card
// says it on a line of its own).
fn state_words(status: &Status, slept: Option<Slept>, gone: bool, why: bool) -> (String, bool) {
    match status {
        _ if gone => ("Folder missing".into(), true),
        Status::Failed(_) => ("Couldn't start".into(), true),
        Status::Exited { code, .. } if *code != 0 => (format!("Exited with code {code}"), true),
        Status::Exited { .. } => ("Exited".into(), false),
        Status::Holding { .. } => ("Starting".into(), false),
        _ => match slept.filter(|_| why) {
            Some(slept) => (slept.describe(), false),
            None => ("Asleep".into(), false),
        },
    }
}

// One bar for every state a pane can be in without its program: S16 above
// the pane's foot, as wide as a card at most, floating as a menu does. It
// keeps its height with or without buttons, so waking a tab changes only
// what it says.
fn state_bar(
    lead: Option<AnyElement>,
    words: (String, Hsla),
    buttons: Option<AnyElement>,
    t: &Tokens,
) -> Div {
    // Words that may not fit a narrow pane's bar keep all of them in a
    // tooltip; "Asleep" needs none.
    let tip = (words.0.chars().count() > BAR_SHORT).then(|| words.0.clone());
    let bar = div()
        .flex()
        .items_center()
        .gap(px(S12))
        .w_full()
        .max_w(px(CARD))
        .h(px(BAR_H))
        .pl(px(S16))
        .pr(px(if buttons.is_some() { S8 } else { S16 }))
        .rounded(px(R_LG))
        .bg(t.overlay)
        .shadow(t.shadow(Elevation::Popover))
        .child(
            div()
                .id("state-words")
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .gap(px(S8))
                .typ(Type::Body)
                .text_color(words.1)
                .when_some(tip, |el, tip| {
                    el.tooltip(tooltip(tip, None))
                        .tooltip_show_delay(tooltip_delay())
                })
                .children(lead)
                .child(div().min_w_0().truncate().child(words.0)),
        )
        .children(buttons);
    div()
        .absolute()
        .left_0()
        .right_0()
        .bottom(px(S16))
        .px(px(S16))
        .flex()
        .justify_center()
        .child(bar)
}

// A sleeping tab whose folder went can't wake until it is back, so its card
// says so before you press Wake, not after (Kennel::launch). `there` is
// what the last read found, None before it.
fn folder_gone(status: &Status, there: Option<bool>) -> bool {
    matches!(status, Status::Sleeping) && there == Some(false)
}

// Why a start failed. A missing program is set in mono, at the head of its
// own short sentence, with what to do about it on the line below. Enter
// sets up agents on this card, so that line names no key: the Retry button
// beside it shows its own.
fn failure(message: &str, t: &Tokens) -> AnyElement {
    let text = div().typ(Type::Small).text_color(t.text_secondary);
    let Some(program) = missing_program(message) else {
        return text.child(message.to_string()).into_any_element();
    };
    let rest = &message[program.len()..];
    let (first, then) = rest.split_once(". ").unwrap_or((rest, ""));
    text.flex()
        .flex_col()
        .gap(px(S2))
        .child(
            div()
                .flex()
                .items_baseline()
                .child(
                    div()
                        .typ(Type::Mono)
                        .text_color(t.text_primary)
                        .child(program.to_string()),
                )
                .child(format!("{first}.")),
        )
        .when(!then.is_empty(), |el| el.child(then.to_string()))
        .into_any_element()
}

// Where a card stands in its pane: on the state bar's foot, S16 above the
// pane's bottom, growing upward as it has more to say. A card taller than
// the pane scrolls, from its top.
pub(super) fn card_dock(card: AnyElement) -> Stateful<Div> {
    div()
        .id("card-dock")
        .absolute()
        .inset_0()
        .overflow_y_scroll()
        .child(
            div()
                .min_h_full()
                .flex()
                .flex_col()
                .justify_end()
                .items_center()
                .pt(px(S24))
                .pb(px(S16))
                .px(px(S16))
                .child(card),
        )
}

// The last lines a program printed before it exited, in an inset well. A
// program quit on purpose with nothing to say gets no well. Its hairline
// keeps it from melting into the card in light themes, where the inset
// tone sits close to the card's own.
fn last_output(last_lines: &[String], t: &Tokens) -> Option<AnyElement> {
    let lines: Vec<&String> = last_lines.iter().filter(|l| !l.trim().is_empty()).collect();
    if lines.is_empty() {
        return None;
    }
    let shown = lines.len().saturating_sub(LAST_LINES);
    Some(
        div()
            .flex()
            .flex_col()
            .p(px(S12))
            .rounded(px(R_MD))
            .bg(t.bg_inset)
            .typ(Type::Mono)
            .text_color(t.text_secondary)
            .children(
                lines[shown..]
                    .iter()
                    .map(|line| div().truncate().child(line.trim_end().to_string())),
            )
            .into_any_element(),
    )
}

#[cfg(test)]
mod tests {
    use super::{
        Below, Shows, Welcome, below, counts, folder_gone, found, found_line, found_opacity,
        next_recent, offers_open, shows, state_words,
    };
    use crate::app::{Slept, Status};
    use std::time::Duration;

    #[test]
    fn the_plain_states_get_the_bar_and_the_rest_the_card() {
        let exited = |lines: &[&str]| Status::Exited {
            code: 1,
            last_lines: lines.iter().map(|l| l.to_string()).collect(),
        };
        // Asleep, or exited with nothing to show for it: the bar over the
        // last screen.
        assert_eq!(shows(&Status::Sleeping, false, false), Shows::Bar);
        assert_eq!(shows(&exited(&[]), false, false), Shows::Bar);
        assert_eq!(shows(&exited(&["", "  "]), false, false), Shows::Bar);
        // Anything with more to tell: the card.
        assert_eq!(
            shows(&exited(&["error: lost connection"]), false, false),
            Shows::Card
        );
        assert_eq!(
            shows(&Status::Failed("gone".into()), false, false),
            Shows::Card
        );
        assert_eq!(shows(&Status::Sleeping, true, false), Shows::Card);
        assert_eq!(shows(&Status::Sleeping, false, true), Shows::Card);
    }

    #[test]
    fn the_bar_and_the_card_say_what_happened() {
        let words = |status: &Status, slept: Option<Slept>, gone: bool, why: bool| {
            state_words(status, slept, gone, why)
        };
        let exited = |code: u32| Status::Exited {
            code,
            last_lines: Vec::new(),
        };
        let slept = Some(Slept {
            after: Duration::from_secs(3600),
            freed: None,
            tight: false,
        });
        assert_eq!(
            words(&exited(1), None, false, false),
            ("Exited with code 1".into(), true)
        );
        assert_eq!(
            words(&exited(0), None, false, false),
            ("Exited".into(), false)
        );
        assert_eq!(
            words(&Status::Failed("gone".into()), None, false, false),
            ("Couldn't start".into(), true)
        );
        assert_eq!(
            words(&Status::Sleeping, None, true, true),
            ("Folder missing".into(), true)
        );
        // The bar says why kennel put a tab to sleep; the card says it on
        // a line of its own, so its headline stays "Asleep".
        assert_eq!(
            words(&Status::Sleeping, slept, false, true),
            ("Slept after 1 h idle".into(), false)
        );
        assert_eq!(
            words(&Status::Sleeping, slept, false, false),
            ("Asleep".into(), false)
        );
        assert_eq!(
            words(&Status::Sleeping, None, false, true),
            ("Asleep".into(), false)
        );
    }

    #[test]
    fn a_sleeping_tab_whose_folder_went_says_so_before_you_wake_it() {
        let sleeping = crate::app::Status::Sleeping;
        assert!(folder_gone(&sleeping, Some(false)));
        assert!(!folder_gone(&sleeping, Some(true)));
        // Not read yet, or still being read: nothing said.
        assert!(!folder_gone(&sleeping, None));
        // A failed start says it already, in its own words.
        let failed = crate::app::Status::Failed("gone".into());
        assert!(!folder_gone(&failed, Some(false)));
        // The card never looks at the disk itself, and the read is done
        // again when you switch to the tab or wake it.
        let cards = include_str!("cards.rs");
        let card = &cards[cards.find("pub(super) fn render_card(").unwrap()..];
        let card = &card[..card.find("\n    }\n").unwrap()];
        assert!(!card.contains(".is_dir()"));
        let tabs = include_str!("tabs.rs");
        for sig in ["pub(super) fn start(", "pub(super) fn show_quietly("] {
            let body = &tabs[tabs.find(sig).unwrap()..];
            let body = &body[..body.find("\n    }\n").unwrap()];
            assert!(body.contains("self.forget_folder("), "{sig}");
        }
        let home = std::path::Path::new("/home/me");
        let text = crate::app::folder_gone_text(std::path::Path::new("/home/me/api"), home);
        let says = format!(
            "{} isn't there any more. Move it back",
            crate::shown("~/api")
        );
        assert!(text.starts_with(&says), "{text}");
    }

    #[test]
    fn the_welcome_offers_open_a_session_only_where_it_leads() {
        // Not known yet: offered, so a first run with sessions never blinks.
        assert!(offers_open(false, false, true));
        assert!(offers_open(false, true, true));
        // Known: offered only when there is a session to open.
        assert!(offers_open(false, false, false));
        assert!(!offers_open(false, true, false));
        // Once on screen it stays.
        assert!(offers_open(true, true, false));
        // The dead ends: no sessions found with an agent installed.
        assert_eq!(below(false, Some(0), true), Below::NoSessions);
        assert_eq!(below(false, None, true), Below::Nothing);
    }
    use kennel::provider::Provider;

    use crate::ui::headless::Headless;

    // The welcome in a window that never reaches a screen, after these
    // demo steps: whether it offered "Open Session…", and how many
    // recent sessions it lists.
    fn welcome_after(steps: &str) -> (bool, usize) {
        let mut h = Headless::new();
        h.steps(steps);
        h.read(|this, _, _| (this.welcome.open_shown, this.recent().len()))
    }

    #[test]
    fn the_welcome_lists_five_recent_sessions_and_offers_the_picker_for_the_rest() {
        assert_eq!(
            welcome_after("welcome-agents=both,welcome-sessions=8"),
            (true, 5)
        );
        // Only claude on PATH: codex's sessions could only fail to start.
        assert_eq!(
            welcome_after("welcome-agents=claude,welcome-sessions=3"),
            (true, 2)
        );
    }

    #[test]
    fn with_no_agent_or_no_session_the_welcome_leads_nowhere_it_cant_go() {
        assert_eq!(
            welcome_after("welcome-agents=none,welcome-sessions=0"),
            (false, 0)
        );
        assert_eq!(
            welcome_after("welcome-agents=both,welcome-sessions=0"),
            (false, 0)
        );
    }

    #[test]
    fn a_real_check_never_undoes_the_demos_answer() {
        let mut welcome = Welcome::default();
        welcome.pretend([false, false]);
        welcome.checked([true, true]);
        assert_eq!(welcome.agents, Some([false, false]));
    }

    #[test]
    fn the_welcome_looks_for_agents_again_when_asked() {
        let mut welcome = Welcome::default();
        assert!(welcome.start_check());
        assert!(!welcome.start_check(), "one check at a time");
        welcome.checked([false, true]);
        assert!(!welcome.start_check(), "an answer stands until asked again");
        // Back at the window with claude missing: look again, keeping the
        // old answer on screen until the new one is in.
        welcome.recheck_missing();
        assert!(welcome.start_check());
        assert_eq!(welcome.agents, Some([false, true]));
        // Asked again while that check is out: one more after it.
        welcome.recheck();
        assert!(!welcome.start_check());
        welcome.checked([true, true]);
        assert!(welcome.start_check());
        welcome.checked([true, true]);
        // Both found: coming back looks for nothing.
        welcome.recheck_missing();
        assert!(!welcome.start_check());
        // A changed agent can lose one, so that always looks again.
        welcome.recheck();
        assert!(welcome.start_check());
    }

    #[test]
    fn the_welcome_says_how_many_sessions_it_found() {
        assert_eq!(
            found_line(182, 32).as_deref(),
            Some("Kennel found 182 Claude and 32 Codex sessions on this computer")
        );
        assert_eq!(
            found_line(0, 7).as_deref(),
            Some("Kennel found 7 Codex sessions on this computer")
        );
        assert_eq!(
            found_line(1, 0).as_deref(),
            Some("Kennel found 1 Claude session on this computer")
        );
        assert_eq!(found_line(0, 0), None);
    }

    // Nothing in the welcome's list looks chosen until an arrow moves into
    // it: the first press down lands on the newest, the one enter reopens
    // before any key, and up on the oldest; then they step round.
    #[test]
    fn the_first_arrow_lands_on_the_newest_recent_session() {
        assert_eq!(next_recent(Some(0), false, 1, 5), 0);
        assert_eq!(next_recent(Some(0), false, -1, 5), 4);
        assert_eq!(next_recent(None, false, 1, 5), 0);
        assert_eq!(next_recent(Some(0), true, 1, 5), 1);
        assert_eq!(next_recent(Some(4), true, 1, 5), 0);
        assert_eq!(next_recent(Some(0), true, -1, 5), 4);
        assert_eq!(next_recent(None, true, -1, 5), 4);
    }

    // Before any arrow, no row is lit but the newest is the one enter
    // reopens and says so; opening a session starts the next welcome
    // afresh; a shorter list keeps the choice on it.
    #[test]
    fn enter_reopens_the_newest_until_an_arrow_and_opening_starts_afresh() {
        let mut welcome = Welcome::default();
        welcome.recent_listed(3);
        assert_eq!(welcome.selected, Some(0));
        assert_eq!(welcome.recent_row(0), (false, true));
        assert_eq!(welcome.recent_row(1), (false, false));
        welcome.recent_step(1, 3);
        welcome.recent_step(1, 3);
        assert_eq!(welcome.recent_row(1), (true, false));
        assert_eq!(welcome.recent_row(0), (false, false));
        // An agent gone takes two rows away: the choice moves onto what is
        // left and stays lit.
        welcome.recent_listed(1);
        assert_eq!(welcome.selected, Some(0));
        assert_eq!(welcome.recent_row(0), (true, false));
        welcome.recent_opened();
        assert_eq!((welcome.selected, welcome.keyed), (None, false));
        welcome.recent_listed(2);
        assert_eq!(welcome.recent_row(0), (false, true));
        // No sessions left: nothing to reopen.
        welcome.recent_listed(0);
        assert_eq!(welcome.selected, None);
        assert_eq!(welcome.recent_row(0), (false, false));
    }

    #[test]
    fn the_welcome_says_none_yet_only_once_the_scan_found_none() {
        assert_eq!(below(true, Some(4), true), Below::Recent);
        // Scanned, empty, and claude or codex installed: where they'll come
        // from.
        assert_eq!(below(false, Some(0), true), Below::NoSessions);
        // Still scanning, nothing installed, or sessions only of an agent
        // that isn't on PATH: nothing there.
        assert_eq!(below(false, None, true), Below::Nothing);
        assert_eq!(below(false, Some(0), false), Below::Nothing);
        assert_eq!(below(false, Some(3), true), Below::Nothing);
    }

    #[test]
    fn the_found_line_waits_for_the_agent_check() {
        let on_disk = || Some([Provider::Claude, Provider::Codex, Provider::Claude].into_iter());
        assert_eq!(found(false, on_disk()), None);
        assert_eq!(
            found(true, on_disk()).as_deref(),
            Some("Kennel found 2 Claude and 1 Codex sessions on this computer")
        );
        // The scan not in yet says nothing either.
        assert_eq!(found(true, None::<std::iter::Empty<Provider>>), None);
    }

    #[test]
    fn the_found_line_counts_every_session_and_fades_in_with_the_list() {
        let found = [Provider::Claude, Provider::Codex, Provider::Claude];
        assert_eq!(counts(found.into_iter()), (2, 1));
        assert_eq!(found_opacity(true, 0.4), 0.4);
        assert_eq!(found_opacity(true, 1.), 1.);
        // Nothing to say keeps its room, unseen.
        assert_eq!(found_opacity(false, 1.), 0.);
    }
}
