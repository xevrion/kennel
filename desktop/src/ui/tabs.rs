use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant, SystemTime};

use futures_lite::StreamExt;
use gpui_kit::*;
use kennel::agents::Program;
use kennel::folders::Place;
use kennel::launch;
use kennel::platform;
use kennel::provider::Provider;
use kennel::sessions::Session;
use kennel::signs::Listen;
use kennel::state::TabSpec;
use kennel::term::{Activity, Screen};
use kennel::text::fit;

use super::menu::Menu;
use super::pane::HOLD_SAYS;
use super::settings::Section;
use super::style::{AGENT_STARTING_GRACE, STARTING_GRACE};
use super::theme;
use super::toasts::{Act, Note, Saving};
use super::workspace::{Overlay, Workspace};
use crate::app::{Confirm, ForkCheck, Kennel, Reopened, Run, Status, Tab};
use crate::attention::What;
use crate::doorbell::Open;
use crate::keys;
use crate::notify::{self, Heard, News};
use crate::queue::{self, Queue};
use crate::terminal::{Picked, TerminalEvent, TerminalView};
use crate::undo;

// Starting, stopping and switching tabs. Everything that changes a tab saves
// tabs.json right away, so a crash loses nothing.
impl Workspace {
    pub(super) fn start(
        &mut self,
        index: usize,
        fresh: bool,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        // Already waiting for its copy, with its launch (and any task)
        // built: asking again changes nothing.
        if self.kennel.tabs.get(index).is_some_and(Tab::holding) {
            return;
        }
        // Waiting for a walk of codex's sessions/ already (find_rollout),
        // which starts it once done.
        let Some(id) = self.kennel.tabs.get(index).map(|t| t.id) else {
            return;
        };
        self.forget_folder(id);
        // Nothing starts in a folder git is deleting.
        if (self.kennel.tabs.get(index)).is_some_and(|t| self.branches.removing(&t.spec.cwd)) {
            self.toast("That worktree is being removed".into(), true, cx);
            return;
        }
        if self.kennel.rollouts.waiting.contains(&id) {
            return;
        }
        // The task is taken either way, so it never reaches another tab.
        let task = self.next_task.take();
        if let Some(unknown) = self.kennel.rollout_to_find(index, fresh) {
            self.find_rollout(id, fresh, task, unknown, cx);
            return;
        }
        let Some(mut starting) = self.kennel.starting(index, fresh, task) else {
            self.drop_screen(index, cx);
            self.next_editor = None;
            if let Some(tab) = self.kennel.tabs.get(index)
                && matches!(tab.status, Status::Failed(_))
            {
                self.attend_as(tab.id, What::Failed, window.is_window_active(), cx);
            }
            self.save(cx);
            cx.notify();
            return;
        };
        // A tab woken where it left off shows its last screen until the
        // program has drawn its own; a fresh start has nothing to show.
        let held = if starting.fresh {
            None
        } else {
            self.screen_to_hold(index)
        };
        self.drop_screen(index, cx);
        // A shell tab whose program said how to resume it starts as that.
        self.resume_program(index, &mut starting, cx);
        self.mark_tab(index, &mut starting.launch);
        self.add_usage_bridge(index, &mut starting.launch);
        self.take_task(index, &mut starting, cx);
        let shell = self.take_editor(index, starting.fresh, &mut starting.launch);
        let lost = starting.lost;
        // Woken by you after its brake put it to sleep: it goes on.
        let id = self.kennel.tabs[index].id;
        self.brake_let_go(id);
        // The agent starts only once undo's copy of the folder is whole, so
        // the copy has every file its first turn might delete or change.
        // Started alongside the copy, it lost files: about 340 of 20,004 an
        // agent was already deleting, in a debug run. Waiting costs little:
        // a folder copied before is only read for what changed, and the tab
        // says "Starting" for that long anyway. Only a big folder's very
        // first copy takes seconds (4.9 s for 18,770 files on Linux, in the
        // README); then the pane
        // says what it waits for, with "Start now" (render_holding in
        // pane.rs). `spawn` takes only a launch undo cleared (undo::Cleared),
        // which `begin` hands back when there is no copy to wait for, so
        // running the program before calling `begin` doesn't build, and
        // `begin` decides from the settings whether a copy comes first.
        self.refuse_copies(id, cx);
        let tab = &mut self.kennel.tabs[index];
        match undo::begin(
            &mut self.keeper,
            tab,
            &self.prefs,
            &self.kennel.home,
            starting,
        ) {
            Some(cleared) => self.spawn(index, cleared, shell, held, cx),
            None => {
                if let Some(screen) = held {
                    self.wait_over_screen(id, screen);
                }
                self.say_holding_later(cx);
            }
        }
        let failed = matches!(self.kennel.tabs[index].status, Status::Failed(_));
        if lost && !failed {
            let text = "Kennel never learned which Codex session this tab had, so it started a new one.[ {open-session} lists the earlier ones.]";
            self.toast(keys::fill(text), false, cx);
        }
        self.save(cx);
        if index == self.kennel.active {
            self.focus_active(window, cx);
        }
        cx.notify();
    }

    // Walks the codex sessions/ folder in `unknown` for the tab's rollout off
    // the UI thread, which takes tens of milliseconds on a big one, and then
    // starts the tab as asked, with what it found. The tab stays asleep
    // meanwhile: it neither starts blank under the wrong account nor fails.
    // A tab closed or woken some other way meanwhile is left as it is.
    fn find_rollout(
        &mut self,
        id: u64,
        fresh: bool,
        task: Option<String>,
        unknown: launch::Unknown,
        cx: &mut Context<Workspace>,
    ) {
        self.kennel.rollouts.waiting.insert(id);
        cx.spawn(async move |this, cx| {
            let looked = unknown.clone();
            let there = cx
                .background_spawn(async move {
                    kennel::sessions::rollout_anywhere(&looked.dir, &looked.id).is_some()
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.kennel.rollouts.found(unknown, there);
                if !this.kennel.rollouts.waiting.remove(&id) {
                    return;
                }
                this.if_shown(cx, move |this, window, cx| {
                    let Some(index) = this.kennel.index_of(id) else {
                        return;
                    };
                    // Its own task, not one set meanwhile for another tab.
                    let other = std::mem::replace(&mut this.next_task, task);
                    this.start(index, fresh, window, cx);
                    this.next_task = other;
                });
            });
        })
        .detach();
    }

    // Its copy is whole, or you started it anyway: the agent that waited
    // for it runs.
    pub(super) fn start_held(
        &mut self,
        id: u64,
        cleared: undo::Cleared,
        cx: &mut Context<Workspace>,
    ) {
        let Some(index) = self.kennel.index_of(id) else {
            return;
        };
        let held = self.take_waiting_screen(id);
        // Only agents wait for a copy (undo::covers), never a shell tab
        // opened for an editor, so there is no shell to quote for.
        self.spawn(index, cleared, None, held, cx);
        self.save(cx);
        // Seconds may have passed since you woke it: the terminal takes the
        // keys only from the waiting pane, not from wherever you went since
        // (the sidebar's list, say).
        if index == self.kennel.active {
            self.if_shown(cx, |this, window, cx| {
                if this.card_focus.is_focused(window) {
                    this.focus_active(window, cx);
                }
            });
        }
        cx.notify();
    }

    // "Start now" on the pane of a tab still waiting for its copy
    // (render_holding in pane.rs), and nothing else: every other way to
    // wake a tab leaves a waiting one waiting. The copy goes on, but says
    // it is from after the agent started. Not before the button shows.
    pub(super) fn start_now(&mut self, id: u64, cx: &mut Context<Workspace>) {
        let now = Instant::now();
        let tab = self.kennel.by_id_mut(id);
        let Some(tab) = tab.filter(|tab| offers_start_now(&tab.status, now)) else {
            return;
        };
        if let Some(cleared) = undo::start_now(&mut self.keeper, tab) {
            self.start_held(id, cleared, cx);
        }
    }

    // A program still silent after its grace stops showing as starting.
    // Once, not a timer that ticks; a run that has printed, or been
    // replaced by another, is left alone.
    fn quiet_later(
        &mut self,
        id: u64,
        view: EntityId,
        grace: Duration,
        cx: &mut Context<Workspace>,
    ) {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(grace).await;
            let _ = this.update(cx, |this, cx| {
                let tab = this.kennel.by_id_mut(id);
                if let Some(Status::Running(run)) = tab.map(|t| &mut t.status)
                    && run.view.entity_id() == view
                    && !run.started
                {
                    run.quiet = true;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    // A copy that takes more than a moment: the pane then says what the
    // tab waits for. Once, not a timer that ticks.
    fn say_holding_later(&mut self, cx: &mut Context<Workspace>) {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(HOLD_SAYS).await;
            let _ = this.update(cx, |_, cx| cx.notify());
        })
        .detach();
    }

    // Runs the tab's program in a terminal of its own, over its last
    // screen (`held`) until it draws. `shell` is the shell an editor tab
    // hands over to (take_editor).
    fn spawn(
        &mut self,
        index: usize,
        cleared: undo::Cleared,
        shell: Option<String>,
        held: Option<Rc<Screen>>,
        cx: &mut Context<Workspace>,
    ) {
        let launch = cleared.launch();
        let colors = theme::tokens(cx).terminal.query;
        let look = self.term_look();
        let listen = Listen::of(&self.kennel.tabs[index].spec);
        let resumes = self.keeps_resumes(self.kennel.tabs[index].spec.is_shell());
        let grid = self.kennel.start_grid(index);
        let spawned = TerminalView::spawn(launch, listen, resumes, grid, colors, look, cx);
        let links = self.link_context(index, &launch.cwd);
        let window_active = self.window_active(cx);
        let tab = &mut self.kennel.tabs[index];
        let claude = tab.spec.provider == Provider::Claude && tab.spec.agent.is_none();
        // Another agent CLI runs in a claude or codex tab without their keys.
        let image_key = match tab.spec.agent {
            None => crate::platform::image_paste_key(tab.spec.provider, crate::platform::SYSTEM)
                .map(|key| key.bytes),
            Some(_) => None,
        };
        match spawned {
            Ok(view) => {
                view.update(cx, |view, _| {
                    if let Some(shell) = &shell {
                        view.quote_for(shell);
                    }
                    view.set_links(links);
                    view.set_indents(claude);
                    view.set_image_key(image_key);
                    view.set_resumes(resumes);
                });
                let id = tab.id;
                // Not tied to the window: a tab goes on with it closed, and
                // its news must still arrive.
                let events = cx.subscribe(&view, move |this, _, event, cx| {
                    this.on_terminal(id, event, cx);
                });
                let pid = view.read(cx).pid();
                let grace = starting_grace(tab.spec.provider, tab.spec.agent.as_deref());
                let entity = view.entity_id();
                tab.launched(Run::new(view, events), pid, Instant::now());
                self.quiet_later(id, entity, grace, cx);
                if let Some(screen) = held {
                    self.hold_screen(id, screen, cx);
                }
            }
            Err(err) => {
                tab.status = Status::Failed(err);
                let id = tab.id;
                self.attend_as(id, What::Failed, window_active, cx);
            }
        }
        self.schedule_tick(cx);
        self.sync_meter(cx);
    }

    fn on_terminal(&mut self, id: u64, event: &TerminalEvent, cx: &mut Context<Workspace>) {
        match event {
            TerminalEvent::Started => {
                if let Some(Status::Running(run)) = self.kennel.by_id_mut(id).map(|t| &mut t.status)
                {
                    run.started = true;
                }
                self.ask_when_started(id, cx);
                self.continue_when_started(id, cx);
            }
            TerminalEvent::HoldEnded => self.release_screen(id, cx),
            TerminalEvent::Activity(activity, source) => {
                // Working or asking you something, the program is past
                // starting, and its own screen is the one to read.
                if *activity != Activity::Idle {
                    self.release_screen(id, cx);
                }
                let after = (*activity, *source);
                let mut before = None;
                if let Some(tab) = self.kennel.by_id_mut(id) {
                    before = Some((tab.activity, tab.source));
                    tab.source = *source;
                }
                // The turn the brake's esc ends is told by the brake.
                let follows =
                    before.is_some_and(|b| self.prompt_follows(id, b.0, after)) || self.braking(id);
                let ended = (self.kennel.by_id(id).and_then(|t| t.view()))
                    .and_then(|view| view.read(cx).ended());
                let focused = self.window_active(cx);
                if let Some(news) = self.kennel.set_activity_as(id, *activity, focused, ended)
                    && !follows
                {
                    match news {
                        // Said once the transcript says what it asks.
                        News::Waiting => self.announce_waiting(id, cx),
                        _ => self.announce(id, news, cx),
                    }
                    self.attend_news(id, news, cx);
                }
                if self.kennel.look_again(id, Instant::now()) {
                    self.schedule_tick(cx);
                }
                self.race_heard(id, cx);
                if let Some(before) = before {
                    self.prompts_heard(id, before, after, cx);
                    self.resume_heard(id, before.0, *activity, cx);
                    self.continue_heard(id, *activity, cx);
                    self.copies_heard(id, before.0, after, cx);
                    // A turn that ended may have left files changed.
                    if before.0 == Activity::Working && *activity != Activity::Working {
                        self.tab_changes(id, cx);
                    }
                }
                self.watch_usage(cx);
            }
            // Nothing changed, so only a tab waiting to be continued, or
            // to be handed its task (below), cares: its agent is up and free.
            TerminalEvent::FirstReport(activity) => self.continue_heard(id, *activity, cx),
            // sync_awake below notes it in mid-turn.json. Answered while a
            // background agent still waits, the tab stays blocked, so what
            // the turn asked goes here and not in set_activity. The
            // tripwire goes by it for the same reason.
            TerminalEvent::Asks(asks) => {
                let view = self.kennel.by_id(id).and_then(|t| t.view());
                if !view.is_some_and(|view| view.read(cx).asks()) {
                    self.kennel.stopped_asking(id);
                }
                self.tripwire_asks(id, *asks, cx);
            }
            // Every key typed lands here, so it redraws nothing unless a
            // queued message went back to being a draft or a limit stop
            // was cleared.
            TerminalEvent::Typed { edits } => {
                self.brake_let_go(id);
                let drafted = self.prompts_typed(id, *edits, cx);
                let cleared = self.resume_typed(id, cx);
                if !(drafted || cleared) {
                    return;
                }
            }
            TerminalEvent::Exited { code, last_lines } => {
                // A program that gave up on starting says why at once.
                self.drop_held_screen(id, cx);
                self.prompts_stopped(id, false, cx);
                self.resume_stopped(id, cx);
                self.kennel.exited(id, *code, last_lines.clone());
                self.run_ended(id);
                self.race_heard(id, cx);
                self.tab_changes(id, cx);
                self.attend(id, What::Exited(*code), cx);
                // Only the active tab's exit moves focus (to its card). Any
                // other tab's would pull focus out of the find bar, and the
                // rest of a query would go to the program as keystrokes.
                if self.kennel.tab().map(|t| t.id) == Some(id) {
                    self.if_shown(cx, |this, window, cx| this.focus_active(window, cx));
                }
                // Out of sight with nothing left running, kennel has no
                // reason to stay, and closing the window would have quit.
                if !self.has_window() && self.kennel.running_count() == 0 {
                    cx.quit();
                }
            }
            // Hidden tabs keep their size until they show (render_pane), so
            // a drag of the window's edge doesn't make every awake program
            // redraw on every frame.
            TerminalEvent::GridChanged(size) => self.kennel.grid_changed(id, *size),
            TerminalEvent::Open(target) => {
                let target = target.clone();
                self.if_shown(cx, move |this, window, cx| {
                    this.open_target(id, target, window, cx)
                });
            }
            TerminalEvent::FileMenu(place, at) => {
                let (place, at) = (place.clone(), *at);
                self.if_shown(cx, move |this, window, cx| {
                    if this.overlay.is_none() {
                        let menu = Menu::file(id, place, at);
                        this.open_overlay(Overlay::Menu(menu), window, cx);
                    }
                });
            }
            TerminalEvent::Picked(picked) => {
                let picked = picked.clone();
                self.if_shown(cx, move |this, window, cx| {
                    this.hint_picked(picked, window, cx)
                });
            }
            TerminalEvent::Printed(watching) => self.watch_matched(id, watching.clone(), cx),
            TerminalEvent::Running(running) => {
                if let Some(tab) = self.kennel.by_id_mut(id) {
                    tab.running = running.clone();
                }
            }
            TerminalEvent::Copy(copy) => self.program_copied(id, copy, cx),
            TerminalEvent::ImageRefused => {
                // kennel can't tell whether the program reads images itself,
                // as several agent CLIs and a claude started from a shell do,
                // so the note names claude's key and leaves it to you.
                let key =
                    crate::platform::image_paste_key(Provider::Claude, crate::platform::SYSTEM)
                        .map_or("ctrl+v", |key| key.name);
                let key = keys::fixed(key);
                let text = format!(
                    "The clipboard holds only an image. If this program reads images itself, press {key}."
                );
                self.toast(text, false, cx);
            }
            TerminalEvent::Reset => self.done("Reset the terminal".into(), cx),
            TerminalEvent::Said(said) => {
                if let Some(tab) = self.kennel.by_id_mut(id) {
                    tab.said = said.clone();
                }
            }
            TerminalEvent::Resume(record) => self.resume_told(id, record.clone(), cx),
        }
        // A task held back from the command line goes in at the first
        // status the agent reports itself (TerminalEvent::own_report).
        if let Some(activity) = event.own_report() {
            self.prompts_ready(id, activity, cx);
        }
        self.sync_awake(cx);
        cx.notify();
    }

    // Tells the desktop when an agent finishes or needs you in a tab you are
    // not looking at: another tab, or any tab while the window is not focused.
    pub(super) fn announce(&mut self, id: u64, news: News, cx: &mut Context<Workspace>) {
        let Some(tab) = self.kennel.by_id(id) else {
            return;
        };
        let body = news.text(notify::who(&tab.spec));
        self.announce_with(id, news, body, cx);
    }

    // The same, saying `body` under the tab's name. A snoozed tab keeps
    // quiet, but for its brake, which is about the plan's limit, and its
    // runaway warning (ui/runaway.rs), which is about your computer's
    // memory or CPU and comes once per run, and a watch you set on it
    // (ui/watch.rs), which you asked for.
    pub(super) fn announce_with(
        &mut self,
        id: u64,
        news: News,
        body: String,
        cx: &mut Context<Workspace>,
    ) {
        self.send_news(id, news, body, None, cx);
    }

    // The same, returning whether a notification went: false when the
    // settings, the snooze or the gap (notify::Shown) held it back. When
    // `refused` is given, it is a toast to show instead if the system then
    // refuses the notification. The sound setting plays the system's sound
    // for a finish, or the other for a wait or an error, held back for the
    // same gap, with notifications on or off (notify::say). Where none
    // went, a screen reader hears it in the window (speak_news).
    pub(super) fn send_news(
        &mut self,
        id: u64,
        news: News,
        body: String,
        refused: Option<String>,
        cx: &mut Context<Workspace>,
    ) -> bool {
        let said = body.clone();
        let sent = self.notify_news(id, news, body, refused, cx);
        if !sent {
            self.speak_news(id, news, &said, cx);
        }
        sent
    }

    fn notify_news(
        &mut self,
        id: u64,
        news: News,
        body: String,
        refused: Option<String>,
        cx: &mut Context<Workspace>,
    ) -> bool {
        let at = notify::Moment {
            notify: self.prefs.notify && self.bus.is_some(),
            sound: self.prefs.sound,
            active: self.kennel.tab().map(|t| t.id) == Some(id),
            in_sight: tab_in_sight(&self.kennel, id),
            focused: self.window_active(cx),
            snoozed: self.kennel.nudges.snoozed(id, SystemTime::now()).is_some(),
        };
        let say = notify::say(news, at);
        if !say.any() {
            return false;
        }
        let Some(tab) = self.kennel.by_id(id) else {
            return false;
        };
        let title = tab.name();
        let Some(replaces) = self.shown.claim(id, news, Instant::now()) else {
            return false;
        };
        if let Some(chime) = say.chime
            && self.chimes.ring(Instant::now())
        {
            crate::platform::alert::chime(chime, self.bus.as_ref());
        }
        let Some(bus) = self.bus.clone().filter(|_| say.notify) else {
            return false;
        };
        cx.spawn(
            async move |this, cx| match notify::show(&bus, replaces, &title, &body).await {
                Ok(shown) => {
                    let _ = this.update(cx, |this, _| this.shown.shown(id, shown));
                }
                Err(_) => {
                    if let Some(text) = refused {
                        let _ = this.update(cx, |this, cx| {
                            this.notice(Note::Info, text, Some(Act::Inbox), cx)
                        });
                    }
                }
            },
        )
        .detach();
        true
    }

    // Connects to the session bus for notifications, then follows clicks on
    // them, and what the server drops, for as long as kennel runs, window or
    // not.
    pub(super) fn listen_for_clicks(cx: &mut Context<Workspace>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            let Ok(bus) = notify::connect(cx).await else {
                return;
            };
            let Ok(mut signals) = notify::signals(&bus).await else {
                return;
            };
            if this.update(cx, |this, _| this.bus = Some(bus)).is_err() {
                return;
            }
            while let Some(signal) = signals.next().await {
                let Some(heard) = signal.ok().as_ref().and_then(notify::heard) else {
                    continue;
                };
                let _ = this.update(cx, |this, cx| match heard {
                    Heard::Clicked(shown) => this.clicked(shown, cx),
                    Heard::Quit(shown) => this.quit_picked(shown, cx),
                    Heard::Closed(shown) => this.note_closed(shown),
                    Heard::Restarted => {
                        this.shown.forget();
                        this.running_note = 0;
                    }
                });
            }
        })
    }

    // A click on a notification brings the window up, on its tab if it was
    // about one, and opens a new window if kennel was running without one.
    // Whether it really comes to the front is the compositor's call.
    fn clicked(&mut self, shown: u32, cx: &mut Context<Workspace>) {
        let tab = self.shown.tab_of(shown);
        if tab.is_none() && (shown == 0 || shown != self.running_note) {
            return;
        }
        self.in_window(cx, move |this, window, cx| {
            if let Some((id, index)) = tab.and_then(|tab| Some((tab, this.kennel.index_of(tab)?))) {
                this.show(index, window, cx);
                // Coming from outside the window, the ring shows where it is.
                this.fx.locate = Some((id, Instant::now()));
            }
        });
    }

    fn note_closed(&mut self, shown: u32) {
        self.shown.closed(shown);
        if shown == self.running_note {
            self.running_note = 0;
        }
    }

    // Switching never wakes a tab: a sleeping one shows its card until you
    // ask for it, so restoring fifteen tabs costs nothing.
    pub(super) fn show(&mut self, index: usize, window: &mut Window, cx: &mut Context<Workspace>) {
        if self.show_quietly(index, cx) {
            self.focus_active(window, cx);
        }
    }

    // Everything show does but move the window's keys, for a press in a
    // pane whose terminal takes them itself. Returns whether the tab you
    // are on changed.
    pub(super) fn show_quietly(&mut self, index: usize, cx: &mut Context<Workspace>) -> bool {
        let before = self.kennel.tab().and_then(|t| t.view().cloned());
        if !self.kennel.focus(index) {
            return false;
        }
        self.attention.seen_tab(self.kennel.tabs[index].id);
        self.shown.seen(self.kennel.tabs[index].id);
        self.toasts.heard.seen(self.kennel.tabs[index].id);
        self.forget_folder(self.kennel.tabs[index].id);
        self.tab_changes(self.kennel.tabs[index].id, cx);
        // Opening it ended a snooze until you did (Kennel::focus).
        self.sync_nudges(cx);
        // Tab switches move focus without the window losing it, so the
        // programs hear about it from kennel.
        if let Some(view) = before {
            view.read(cx).report_focus(false);
        }
        if let Some(view) = self.kennel.tab().and_then(|t| t.view()) {
            view.read(cx).report_focus(true);
        }
        self.save(cx);
        self.read_branches(cx);
        cx.notify();
        true
    }

    // The tab keys and menu on a selection: the running ones sleep, the
    // rest wake (wake_all in wake_look.rs).
    pub(super) fn sleep_all(
        &mut self,
        ids: &[u64],
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        for &id in ids {
            self.sleep(id, window, cx);
        }
    }

    pub(super) fn sleep(&mut self, id: u64, window: &mut Window, cx: &mut Context<Workspace>) {
        if let Some(tab) = self
            .kennel
            .by_id(id)
            .filter(|t| t.running() && loses_session(t))
        {
            let name = fit(&tab.name(), 24);
            let text = format!("{name} hasn't found its session yet, so Kennel left it running");
            self.notice(Note::Info, text, None, cx);
            return;
        }
        self.keep_screen(id, cx);
        self.drop_held_screen(id, cx);
        if let Some(tab) = self.kennel.by_id_mut(id)
            && put_to_sleep(tab, &mut self.prompts.queue)
        {
            self.prompts_stopped(id, false, cx);
            self.resume_stopped(id, cx);
            self.sync_awake(cx);
            self.focus_active(window, cx);
            cx.notify();
        }
    }

    pub(super) fn close(&mut self, id: u64, window: &mut Window, cx: &mut Context<Workspace>) {
        self.close_all(&[id], window, cx);
    }

    // Several tabs closed at once say so in one toast, whose undo brings
    // them all back.
    pub(super) fn close_all(
        &mut self,
        ids: &[u64],
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let mut names = Vec::new();
        let mut undo = Vec::new();
        let mut failed = None;
        for &id in ids {
            let Some(mut tab) = self.kennel.remove(id) else {
                continue;
            };
            tab.stop();
            self.prompts_stopped(id, true, cx);
            self.resume_stopped(id, cx);
            self.brake_forget(id);
            self.attention.forget_tab(id);
            self.drop_held_screen(id, cx);
            self.discard_screen(&tab, cx);
            match self.kennel.remember_closed(&tab) {
                Ok(()) => undo.extend(
                    self.kennel
                        .closed
                        .first()
                        .map(|c| (c.at, c.tab.cwd.clone())),
                ),
                Err(err) => failed = Some(err),
            }
            names.push(tab.name());
        }
        if names.is_empty() {
            return;
        }
        self.sync_awake(cx);
        match failed {
            None => {
                self.saved(Saving::Closed, Ok(()), cx);
                let (closed, does) = match &names[..] {
                    [name] => (format!("Closed {}", fit(name, 24)), "reopens it"),
                    _ => (
                        format!("Closed {} tabs", names.len()),
                        "reopens them one by one",
                    ),
                };
                let text = keys::with_key(&closed, "reopen-tab", does);
                self.notice(Note::Done, text, Some(Act::Reopen(undo)), cx);
            }
            // The reopen-tab key still brings them back until kennel quits.
            Some(err) => self.saved(Saving::Closed, Err(err), cx),
        }
        if let Some(view) = self.kennel.tab().and_then(|t| t.view()) {
            view.read(cx).report_focus(true);
        }
        self.save(cx);
        self.focus_active(window, cx);
        cx.notify();
    }

    // ctrl+shift+t, a "recently closed" row in the picker and the closed
    // tabs' undo: the tab comes back where its folder is and resumes its
    // session, once kennel looked whether another terminal has it open
    // (start_looked).
    pub(super) fn reopen_closed(
        &mut self,
        at: usize,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let before = self.kennel.tab().and_then(|t| t.view().cloned());
        let reopened = self.kennel.reopen(at);
        let saved = self.kennel.save_closed();
        self.saved(Saving::Closed, saved, cx);
        match reopened {
            Some(Reopened::Added(index)) => {
                if let Some(view) = before {
                    view.read(cx).report_focus(false);
                }
                self.start_looked(index, window, cx);
            }
            Some(Reopened::Shown(index)) => {
                let name = fit(&self.kennel.tabs[index].name(), 24);
                self.show(index, window, cx);
                self.toast(format!("{name} is open already"), false, cx);
            }
            None => {}
        }
    }

    pub(super) fn create(
        &mut self,
        cwd: PathBuf,
        program: Program,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        // An agent's tab is a shell to kennel builds from before agents.
        let (provider, agent) = match program {
            Program::Builtin(provider) => (provider, None),
            Program::Agent(name) => (Provider::Shell, Some(name)),
        };
        let workspace = self.new_tab_space.take();
        let picked = self.new_tab_account.take();
        let mut spec = TabSpec {
            chosen_account: None,
            resume: None,
            name: None,
            cwd,
            provider,
            session: None,
            folder: self.new_folder_for_tab(),
            above: None,
            agent,
            note: None,
            pinned: false,
            screen: None,
            brake: None,
            forked_from: None,
            not_run: None,
            workspace,
            pane: None,
            account: None,
        };
        // Written only while it differs from where the tab sits.
        spec.chosen_account = self.kennel.pick_for(&spec, picked);
        self.add(spec, window, cx);
    }

    // A tab asked for from the command line, with `kennel-desktop open`. It
    // goes in the sidebar folder --folder names, else outside any folder,
    // since nothing says which one, and in front of whatever dialog was
    // open.
    pub fn open_dir(&mut self, open: Open, window: &mut Window, cx: &mut Context<Workspace>) {
        self.commit_rename(cx);
        if self.overlay.is_some() {
            self.close_overlay(window, cx);
        }
        // No agent flag runs what "new tabs run" in settings picked, an
        // agent included. One removed from settings since the command line
        // looked (check_agent in main.rs) opens nothing rather than
        // something else.
        let default = self.default_program();
        let known = |name: &str| self.kennel.agent(name).is_some();
        let program = match open_program(open.program.clone(), known, default) {
            Ok(program) => program,
            Err(says) => {
                let open = Some(Act::Settings(Section::Agents));
                self.notice(Note::Error, says, open, cx);
                return;
            }
        };
        let folder = open
            .folder
            .as_deref()
            .map(|name| self.kennel.folder_named(name));
        let opened = opened(open, program, folder);
        // The task is set before add, whose start hands it to take_task.
        self.next_task = opened.first_prompt;
        let index = self.add(opened.spec, window, cx);
        let view = self.kennel.tabs.get(index).and_then(Tab::view);
        if let (Some(line), Some(view)) = (opened.typed, view) {
            view.update(cx, |view, _| view.write_once_started(line));
        }
    }

    // The new tab's index.
    pub(super) fn add(
        &mut self,
        spec: TabSpec,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> usize {
        self.report_blur(cx);
        let index = self.kennel.insert(spec, None);
        self.start(index, true, window, cx);
        self.read_branches(cx);
        index
    }

    // The folder a + button asked for, else the active tab's: a tab made
    // while working in a folder belongs to it.
    fn new_folder_for_tab(&mut self) -> Option<String> {
        let asked = self.new_tab_folder.take();
        let exact = std::mem::take(&mut self.new_tab_exact);
        let active = self.kennel.tab().and_then(|t| t.spec.folder.clone());
        folder_for_tab(asked, exact, |f| self.kennel.folder(f).is_some(), active)
    }

    // A session that already has a tab switches to it instead of opening a
    // second copy that would write the same transcript.
    pub fn open(&mut self, session: &Session, window: &mut Window, cx: &mut Context<Workspace>) {
        self.onboarding_reopened();
        self.opened_while_waiting(&session.id, cx);
        if let Some(index) = self.kennel.tab_for(session) {
            self.show(index, window, cx);
            return;
        }
        let first = self.kennel.tabs.is_empty();
        let wanted = self.new_folder_for_tab();
        let opening = self.kennel.place_for(session, wanted);
        let spec = TabSpec {
            chosen_account: None,
            resume: None,
            name: None,
            cwd: session.cwd.clone(),
            provider: session.provider,
            session: Some(session.id.clone()),
            folder: opening.folder,
            above: None,
            agent: None,
            note: None,
            pinned: false,
            screen: None,
            brake: None,
            forked_from: None,
            not_run: None,
            workspace: opening.workspace,
            pane: None,
            account: Some(session.config.clone()),
        };
        self.report_blur(cx);
        let listed = self.kennel.closed.len();
        let index = self.kennel.insert(spec, Some(session.title.clone()));
        // The session may have been on the recently closed list, under a
        // name the query did not match; insert took it off.
        if self.kennel.closed.len() != listed {
            let saved = self.kennel.save_closed();
            self.saved(Saving::Closed, saved, cx);
        }
        self.start(index, false, window, cx);
        self.read_branches(cx);
        // The first tab's row rings once, so the eye finds the sidebar that
        // just came in with it.
        if first && let Some(tab) = self.kennel.tab() {
            self.fx.locate = Some((tab.id, Instant::now()));
        }
    }

    // A session asked for from outside the window, at launch or by a ring
    // of the doorbell (`why --open`): like one from the picker, it opens in
    // the tab that has it, or after the processes running now say whether
    // another terminal may have it open (open_looked).
    pub fn open_asked(
        &mut self,
        session: Session,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        self.open_looked(session, None, window, cx);
    }

    // A session from before one of a tab's /clears, resumed in a new tab
    // of its own (Kennel::open_earlier), or shown if it has one. The new
    // tab starts only after the processes running now say nothing else has
    // the session open (start_looked); until then, or when kennel
    // asks, it waits asleep.
    pub(super) fn open_earlier(
        &mut self,
        session: &Session,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        self.onboarding_reopened();
        let wanted = self.new_folder_for_tab();
        self.report_blur(cx);
        let (index, new) = self.kennel.open_earlier(session, wanted);
        if new {
            self.start_looked(index, window, cx);
            self.read_branches(cx);
            self.locate_active();
        } else {
            self.show(index, window, cx);
        }
    }

    // Fork, asked for in the picker or the library while it is open: a
    // session that can't be forked says why and leaves it open, and one
    // another terminal is probably still writing asks first, as opening it
    // would. The original's own tab, if it has one, goes on untouched.
    pub(super) fn ask_fork(
        &mut self,
        session: Session,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        match self.kennel.fork_check(&session) {
            ForkCheck::Refuse(why) => self.toast(why, false, cx),
            ForkCheck::Ask => self.confirm(Confirm::ForkLive(session), window, cx),
            ForkCheck::Go => {
                self.close_overlay(window, cx);
                self.fork(&session, window, cx);
                self.locate_active();
            }
        }
    }

    // A claude session forked into a new tab (Kennel::fork), started at
    // once.
    pub(super) fn fork(
        &mut self,
        session: &Session,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        self.onboarding_reopened();
        let first = self.kennel.tabs.is_empty();
        let wanted = self.new_folder_for_tab();
        self.report_blur(cx);
        let index = self.kennel.fork(session, wanted);
        self.start(index, false, window, cx);
        self.read_branches(cx);
        if first && let Some(tab) = self.kennel.tab() {
            self.fx.locate = Some((tab.id, Instant::now()));
        }
    }

    // The session's own id: what `claude --resume` and `codex resume` take.
    pub(super) fn copy_session_id(&mut self, session: &Session, cx: &mut Context<Workspace>) {
        cx.write_to_clipboard(ClipboardItem::new_string(session.id.clone()));
        self.done("Copied session id".into(), cx);
    }

    // What a keyboard hint picked (terminal/hints.rs). A session id opens
    // the tab that runs it, or the claude tab that went on from it after
    // /clear; one kennel finds no tab for is copied, since finding its
    // transcript would mean reading every session on disk.
    fn hint_picked(&mut self, picked: Picked, window: &mut Window, cx: &mut Context<Workspace>) {
        match picked {
            Picked::Copied(text) => self.done(format!("Copied {}", fit(&text, 48)), cx),
            Picked::Session(id) => match self.kennel.tab_for_id(&id) {
                Some(index) => self.show(index, window, cx),
                None => {
                    cx.write_to_clipboard(ClipboardItem::new_string(id.clone()));
                    let short = fit(&id, 13);
                    self.done(
                        format!("Copied session id {short}. Found no tab for it."),
                        cx,
                    );
                }
            },
            Picked::Who(place) => {
                let line = place.line.map(|l| l as usize);
                self.show_who(place.path, line, window, cx);
            }
            Picked::Nothing => self.toast("No paths, links or ids on screen".into(), false, cx),
            Picked::Missing(path) => self.toast(format!("Can't find {}", fit(&path, 48)), true, cx),
        }
    }

    pub(super) fn copy_transcript_path(&mut self, session: &Session, cx: &mut Context<Workspace>) {
        cx.write_to_clipboard(ClipboardItem::new_string(
            session.path.display().to_string(),
        ));
        self.done("Copied transcript path".into(), cx);
    }

    fn report_blur(&self, cx: &App) {
        if let Some(view) = self.kennel.tab().and_then(|t| t.view()) {
            view.read(cx).report_focus(false);
        }
    }
}

// The kennel folder a new tab goes in: the one `asked` for while it is
// still there, else the `active` tab's. `exact` leaves the active tab's
// out: a session handed on goes in the folder that gives the chosen agent
// its account or in none, never in whichever folder another tab sits in,
// since that folder's variables could put it on another paid account.
pub(super) fn folder_for_tab(
    asked: Option<String>,
    exact: bool,
    exists: impl Fn(&str) -> bool,
    active: Option<String>,
) -> Option<String> {
    let asked = asked.filter(|f| exists(f));
    if exact {
        return asked;
    }
    asked.or(active)
}

// The sidebar folder a tab made in the new tab dialog at `path` goes in:
// the one `picked` in the dialog (Some(None) is none), else the one whose
// + button `asked` for it, else the one the path belongs with among this
// workspace's folders (folder_for_path). What the dialog says and where
// submit_new_tab puts the tab both come from here, with `path` canonical
// as tabs' folders are stored, so the two never disagree.
pub(super) fn dialog_folder(
    kennel: &Kennel,
    picked: Option<&Option<String>>,
    asked: Option<&str>,
    path: &Path,
) -> Option<String> {
    let exists = |f: &String| kennel.folder(f).is_some();
    if let Some(picked) = picked {
        return picked.clone().filter(exists);
    }
    if let Some(asked) = asked.map(String::from).filter(exists) {
        return Some(asked);
    }
    let active = kennel.tab().and_then(|t| t.spec.folder.as_deref());
    // Only a folder whose variables (its own or a parent's) set something
    // can put a tab on another account or profile than a tab loose in the
    // workspace gets.
    let loose = kennel.vars(kennel.loose_here());
    let sets_vars = active.is_some_and(|f| kennel.vars(Place::at(Some(f))) != loose);
    let dirs: Vec<(&str, &Path)> = (0..kennel.tabs.len())
        .filter(|&i| kennel.space_of(i) == kennel.space)
        .filter_map(|i| {
            let spec = &kennel.tabs[i].spec;
            Some((spec.folder.as_deref()?, spec.cwd.as_path()))
        })
        .collect();
    let home = platform::canonical(&kennel.home);
    let active = active.map(|f| (f, sets_vars));
    folder_for_path(path, active, &dirs, &home, platform::same_folder_text)
}

// The folder a tab made in the new tab dialog at `path` joins when neither
// a folder's + button nor a pick in the dialog says. `active` is the active
// tab's folder and whether its variables set anything. One that sets none
// is joined wherever the path is, as it always was: it gives the tab no
// account or profile, and a folder of side projects holds unrelated paths.
// One that sets variables is joined only while the path is in or around
// where its tabs work, else the tab goes in the folder whose tabs work
// closest to it, else in none: its variables can set another Claude
// account or cloud profile, so typing another project's path never puts
// it on the active folder's. With no active folder the tab goes in none,
// wherever it works. `dirs` is each tab
// in a folder as (folder, where it works). `same` compares two canonical
// paths by the system's case rule (platform::same_folder_text).
pub(super) fn folder_for_path(
    path: &Path,
    active: Option<(&str, bool)>,
    dirs: &[(&str, &Path)],
    home: &Path,
    same: impl Fn(&Path, &Path) -> bool,
) -> Option<String> {
    let within = |inner: &Path, outer: &Path| inner.ancestors().any(|a| same(a, outer));
    // How deep the two share a folder, or None when neither is in the
    // other. Your home or the root holds every project, so it is near
    // nothing but itself.
    let broad = |p: &Path| same(p, home) || p.parent().is_none();
    let near = |dir: &Path| -> Option<usize> {
        if same(dir, path) || (within(path, dir) && !broad(dir)) {
            Some(dir.components().count())
        } else if within(dir, path) && !broad(path) {
            Some(path.components().count())
        } else {
            None
        }
    };
    // With no folder focused a tab goes in none, as it always did: only a
    // focused folder's account is worth steering a tab away from.
    let (active, sets_vars) = active?;
    if !sets_vars {
        return Some(active.to_string());
    }
    if dirs
        .iter()
        .any(|(f, dir)| *f == active && near(dir).is_some())
    {
        return Some(active.to_string());
    }
    let mut best: Option<(&str, usize)> = None;
    for (folder, dir) in dirs {
        if let Some(depth) = near(dir)
            && best.is_none_or(|(_, d)| depth > d)
        {
            best = Some((folder, depth));
        }
    }
    best.map(|(folder, _)| folder.to_string())
}

// Whether sleeping the tab now would lose its session: a codex tab that
// hasn't learned it yet wakes as a new one. The timer and low memory leave
// such a tab awake (Idle::may_sleep), and so does sleeping it by hand. One
// still waiting for its first copy never ran, so it has nothing to lose.
pub(super) fn loses_session(tab: &Tab) -> bool {
    !tab.holding() && !tab.resumable()
}

// Puts `tab` to sleep (sleep above). False when it slept already. One
// still waiting for undo's copy never ran its agent: a task held back from
// its command line (Queue::set_starting) goes from the queue, since the tab
// keeps it in tabs.json (TabSpec::not_run) and places it again when it
// starts new. Left queued, it would go into whatever session woke there
// next, a new one asked for without it or one resumed.
pub(super) fn put_to_sleep(tab: &mut Tab, queue: &mut Queue) -> bool {
    let never_ran = tab.holding();
    if !tab.put_to_sleep() {
        return false;
    }
    if never_ran {
        queue.drop_starting(tab.id);
    }
    true
}

// How long a tab's program may print nothing before it counts as one that
// starts in silence: claude and codex themselves get longer.
fn starting_grace(provider: Provider, agent: Option<&str>) -> Duration {
    let own = matches!(provider, Provider::Claude | Provider::Codex) && agent.is_none();
    match own {
        true => AGENT_STARTING_GRACE,
        false => STARTING_GRACE,
    }
}

// Whether a tab waiting for its copy offers "Start now" yet: only after it
// has waited HOLD_SAYS (render_holding in pane.rs, and start_now).
pub(super) fn offers_start_now(status: &Status, now: Instant) -> bool {
    matches!(status, Status::Holding { since, .. } if now.duration_since(*since) >= HOLD_SAYS)
}

// Which keys are down, so "Start now" takes only a press that began while
// it showed. gpui sends the action again for every repeat of a held key, so
// the enter that woke the tab, or that started it in the new tab dialog,
// held, would otherwise start the agent the moment the button appeared.
// Every key going down passes `went_down` before any binding sees it (a
// keystroke interceptor in workspace.rs), and every key going up passes
// `went_up` (the root's capture listener). A key let go while another
// window had the keys stays down until it goes up again, which costs one
// press, never the copy. Where the system sends a held key as a press and
// a release for every repeat (X11 does unless told not to), each repeat
// looks new.
#[derive(Default)]
pub(super) struct WakeKey {
    down: HashSet<String>,
    fresh: bool,
}

impl WakeKey {
    pub(super) fn went_down(&mut self, key: &str) {
        self.fresh = self.down.insert(key.to_string());
    }

    pub(super) fn went_up(&mut self, key: &str) {
        self.down.remove(key);
    }

    // Whether the key going down now began as a new press.
    pub(super) fn fresh(&self) -> bool {
        self.fresh
    }
}

// What the wake key does on the pane of a tab waiting for its copy
// (render_holding in pane.rs).
#[derive(Debug, PartialEq, Eq)]
pub(super) enum HeldKey {
    // Starts it now (start_now).
    Start,
    // Nothing: a held key's repeat, or "Start now" isn't offered yet.
    Nothing,
    // Goes on to wake_tab in commands.rs, which wakes the picked tabs and
    // leaves a waiting one waiting.
    Pass,
}

pub(super) fn held_key(
    status: &Status,
    now: Instant,
    key: &WakeKey,
    id: u64,
    targets: &[u64],
) -> HeldKey {
    if targets != [id] {
        return HeldKey::Pass;
    }
    match offers_start_now(status, now) && key.fresh() {
        true => HeldKey::Start,
        false => HeldKey::Nothing,
    }
}

// What `kennel-desktop open` runs. No agent flag runs what "new tabs run"
// in settings picked, an agent included. One removed from settings since
// the command line looked (check_agent in main.rs) opens nothing rather
// than something else.
pub(super) fn open_program(
    asked: Option<Program>,
    known: impl Fn(&str) -> bool,
    default: Program,
) -> Result<Program, String> {
    match asked {
        Some(Program::Agent(name)) if !known(&name) => {
            Err(format!("No agent called {name} in Settings › Agents"))
        }
        Some(program) => Ok(program),
        None => Ok(default),
    }
}

pub(super) struct Opened {
    pub spec: TabSpec,
    // A new claude or codex session's first prompt, for next_task.
    pub first_prompt: Option<String>,
    // What a shell or another agent gets typed in, without enter.
    pub typed: Option<Vec<u8>>,
}

// The tab `open` asks for, in `folder` (the sidebar folder's id). A new
// claude or codex session starts on the task as its first prompt
// (take_task); anything else gets it typed in without enter, as a project
// set's shell line is (Workspace::open_set).
pub(super) fn opened(open: Open, program: Program, folder: Option<String>) -> Opened {
    let (provider, agent) = match program {
        Program::Builtin(provider) => (provider, None),
        Program::Agent(name) => (Provider::Shell, Some(name)),
    };
    let spec = TabSpec {
        chosen_account: None,
        resume: None,
        name: open.name,
        cwd: open.dir,
        provider,
        session: None,
        folder,
        above: None,
        agent,
        note: None,
        pinned: false,
        screen: None,
        brake: None,
        forked_from: None,
        not_run: None,
        workspace: None,
        pane: None,
        account: None,
    };
    let first_prompt = launch::takes_task(&spec);
    Opened {
        first_prompt: open.task.clone().filter(|_| first_prompt),
        typed: open
            .task
            .as_deref()
            .filter(|_| !first_prompt)
            .and_then(queue::typed_line),
        spec,
    }
}

// Whether tab `id` is drawn in a pane on screen. One in a pane hidden by
// zoom or a small window is out of sight; what that means for its news is
// notify::say's.
fn tab_in_sight(kennel: &crate::app::Kennel, id: u64) -> bool {
    (kennel.index_of(id)).is_some_and(|i| kennel.in_sight(i))
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::time::{Duration, Instant};

    use super::{
        HOLD_SAYS, HeldKey, Status, WakeKey, held_key, loses_session, offers_start_now,
        put_to_sleep, tab_in_sight,
    };
    use super::{open_program, opened, starting_grace};
    use crate::doorbell::Open;
    use crate::ui::style::{AGENT_STARTING_GRACE, STARTING_GRACE};

    #[test]
    fn a_silent_program_stops_showing_as_starting_sooner_than_claude_or_codex() {
        assert_eq!(starting_grace(Provider::Claude, None), AGENT_STARTING_GRACE);
        assert_eq!(starting_grace(Provider::Codex, None), AGENT_STARTING_GRACE);
        assert_eq!(starting_grace(Provider::Shell, None), STARTING_GRACE);
        // Another agent CLI in a claude tab is not claude.
        assert_eq!(
            starting_grace(Provider::Claude, Some("opencode")),
            STARTING_GRACE
        );
        assert!(STARTING_GRACE < AGENT_STARTING_GRACE);
    }

    use std::path::Path;

    use super::{dialog_folder, folder_for_path};

    #[test]
    fn a_new_tab_in_another_project_does_not_join_the_active_folder() {
        let home = Path::new("/home/me");
        let acme = Path::new("/home/me/clients/acme");
        let globex_api = Path::new("/home/me/clients/globex/api");
        let dirs = [("acme", acme), ("globex", globex_api), ("dots", home)];
        let same = |a: &Path, b: &Path| a == b;
        let lands =
            |path: &str| folder_for_path(Path::new(path), Some(("acme", true)), &dirs, home, same);
        // Another client's project goes in that client's folder, not the
        // active one with its account, and an unknown one in none.
        assert_eq!(lands("/home/me/clients/globex"), Some("globex".into()));
        assert_eq!(lands("/home/me/scratch/thing"), None);
        // In or above where the active folder's tabs work, it joins it.
        assert_eq!(lands("/home/me/clients/acme"), Some("acme".into()));
        assert_eq!(lands("/home/me/clients/acme/web"), Some("acme".into()));
        // A tab working in your home is near only your home.
        assert_eq!(lands("/home/me"), Some("dots".into()));
        let nothing: [(&str, &Path); 0] = [];
        assert_eq!(
            folder_for_path(Path::new("/srv/x"), None, &nothing, home, same),
            None
        );
        // Where the disk ignores case, so does the match.
        let blind = |a: &Path, b: &Path| {
            a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
        };
        let globex = Path::new("/home/me/Clients/Globex");
        let from_acme = Some(("acme", true));
        assert_eq!(
            folder_for_path(globex, from_acme, &dirs, home, blind),
            Some("globex".into())
        );
        assert_eq!(folder_for_path(globex, from_acme, &dirs, home, same), None);
        // With no folder focused a tab joins none, even where a folder's
        // tabs work, as before the nearest-folder rule.
        assert_eq!(
            folder_for_path(
                Path::new("/home/me/clients/acme/web"),
                None,
                &dirs,
                home,
                same
            ),
            None
        );
        // A folder that sets no variables gives a tab no account, so a new
        // tab joins it wherever it works: side projects, or sibling repos
        // of one client.
        let side = [
            ("side", Path::new("/home/me/a")),
            ("side", Path::new("/home/me/b")),
        ];
        assert_eq!(
            folder_for_path(
                Path::new("/home/me/c"),
                Some(("side", false)),
                &side,
                home,
                same
            ),
            Some("side".into())
        );
        let sibling = Path::new("/home/me/clients/acme/docs");
        let acme = [
            ("acme", Path::new("/home/me/clients/acme/api")),
            ("acme", Path::new("/home/me/clients/acme/web")),
        ];
        assert_eq!(
            folder_for_path(sibling, Some(("acme", false)), &acme, home, same),
            Some("acme".into())
        );
        assert_eq!(
            folder_for_path(sibling, Some(("acme", true)), &acme, home, same),
            None
        );
    }

    // A kennel with folder "Acme" whose tab works in clients/acme, focused,
    // and the dialog's path somewhere else: once Acme sets CLAUDE_CONFIG_DIR
    // the tab no longer lands in it as the active tab's folder.
    #[test]
    fn the_new_tab_dialog_puts_another_project_in_no_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let root = kennel::platform::canonical(tmp.path());
        let acme = root.join("clients/acme");
        let globex = root.join("clients/globex");
        std::fs::create_dir_all(acme.join("web")).unwrap();
        std::fs::create_dir_all(&globex).unwrap();
        let missing = std::path::PathBuf::from("/nonexistent/kennel-state");
        let (mut k, _) = Kennel::load(missing, "/home/me".into(), "/".into());
        let folder = k.new_folder("Acme");
        let spec: TabSpec = serde_json::from_value(serde_json::json!({
            "cwd": acme,
            "provider": "claude",
            "folder": folder,
        }))
        .unwrap();
        k.insert(spec, None);
        assert_eq!(k.tab().unwrap().spec.folder.as_deref(), Some(&*folder));
        // While Acme sets no variables it gives no account, and the tab
        // joins it as before.
        assert_eq!(dialog_folder(&k, None, None, &globex), Some(folder.clone()));
        let env = [(
            "CLAUDE_CONFIG_DIR".to_string(),
            "~/.claude-acme".to_string(),
        )];
        k.set_folder_env(&folder, env.into_iter().collect());
        assert_eq!(dialog_folder(&k, None, None, &globex), None);
        assert_eq!(
            dialog_folder(&k, None, None, &acme.join("web")),
            Some(folder.clone())
        );
        // A pick in the dialog wins, and "none" is none.
        assert_eq!(
            dialog_folder(&k, Some(&None), None, &acme.join("web")),
            None
        );
        assert_eq!(
            dialog_folder(&k, Some(&Some(folder.clone())), None, &globex),
            Some(folder.clone())
        );
        // A + button's folder holds while it is there.
        assert_eq!(
            dialog_folder(&k, None, Some(&folder), &globex),
            Some(folder.clone())
        );
        assert_eq!(dialog_folder(&k, None, Some("gone"), &globex), None);
        // A folder in another workspace is never picked for a path near its
        // tabs: the tab would leave the workspace you are in.
        let other = k.new_workspace("Side");
        k.move_folder_to_workspace(&folder, other);
        k.switch_workspace(0);
        assert_eq!((k.space, k.folders.len()), (0, 1));
        assert!(k.tab().is_none_or(|t| t.spec.folder.is_none()));
        assert_eq!(dialog_folder(&k, None, None, &acme.join("web")), None);
    }
    use kennel::agents::Program;
    use kennel::provider::Provider;

    fn open(task: Option<&str>, folder: Option<&str>) -> Open {
        Open {
            dir: PathBuf::from("/p"),
            program: None,
            name: Some("review".to_string()),
            folder: folder.map(str::to_string),
            task: task.map(str::to_string),
        }
    }

    #[test]
    fn an_opened_claude_or_codex_starts_on_its_task() {
        for provider in [Provider::Claude, Provider::Codex] {
            let o = opened(
                open(Some("fix the\nlogin test"), None),
                Program::Builtin(provider),
                None,
            );
            assert_eq!(o.first_prompt.as_deref(), Some("fix the\nlogin test"));
            assert_eq!(o.typed, None);
            assert_eq!(o.spec.provider, provider);
            assert_eq!(o.spec.agent, None);
            assert_eq!(o.spec.session, None);
            assert_eq!(o.spec.name.as_deref(), Some("review"));
            assert_eq!(o.spec.cwd, PathBuf::from("/p"));
        }
    }

    #[test]
    fn an_opened_shell_or_agent_gets_its_task_typed_without_enter() {
        for program in [
            Program::Builtin(Provider::Shell),
            Program::Agent("opencode".to_string()),
        ] {
            let o = opened(open(Some("make test\r\n"), None), program.clone(), None);
            assert_eq!(o.first_prompt, None, "{program:?}");
            let typed = o.typed.expect("nothing typed");
            assert_eq!(typed, crate::queue::typed_line("make test\r\n").unwrap());
            assert!(!typed.contains(&b'\r') && !typed.contains(&b'\n'));
        }
        let o = opened(open(None, None), Program::Agent("opencode".into()), None);
        assert_eq!(o.spec.provider, Provider::Shell);
        assert_eq!(o.spec.agent.as_deref(), Some("opencode"));
        assert_eq!((o.first_prompt, o.typed), (None, None));
    }

    #[test]
    fn an_opened_tab_goes_in_its_folder() {
        let o = opened(
            open(None, Some("Reviews")),
            Program::Builtin(Provider::Claude),
            Some("f7".to_string()),
        );
        assert_eq!(o.spec.folder.as_deref(), Some("f7"));
        let o = opened(open(None, None), Program::Builtin(Provider::Claude), None);
        assert_eq!(o.spec.folder, None);
    }

    #[test]
    fn an_agent_removed_since_the_command_line_looked_opens_nothing() {
        let default = Program::Builtin(Provider::Claude);
        let known = |name: &str| name == "opencode";
        let gone = open_program(Some(Program::Agent("aider".into())), known, default.clone());
        assert_eq!(
            gone,
            Err("No agent called aider in Settings › Agents".to_string())
        );
        assert_eq!(
            open_program(
                Some(Program::Agent("opencode".into())),
                known,
                default.clone()
            ),
            Ok(Program::Agent("opencode".into()))
        );
        assert_eq!(
            open_program(
                Some(Program::Builtin(Provider::Codex)),
                known,
                default.clone()
            ),
            Ok(Program::Builtin(Provider::Codex))
        );
        assert_eq!(open_program(None, known, default.clone()), Ok(default));
    }

    // open_dir hands the task on before add starts the tab, types the line
    // in after, opens nothing when open_program refuses, and puts the tab
    // in the folder --folder named.
    #[test]
    fn open_dir_uses_what_opened_says() {
        let ui = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/ui");
        let tabs = std::fs::read_to_string(ui.join("tabs.rs")).unwrap();
        let at = tabs.find("pub fn open_dir(").expect("no open_dir");
        let rest = &tabs[at..];
        let body = &rest[..rest.find("\n    }\n").unwrap()];
        let place = |s: &str| body.find(s).unwrap_or_else(|| panic!("open_dir: no {s}"));
        assert!(place("Err(says)") < place("return;"));
        assert!(place("return;") < place("self.add("));
        assert!(place("self.kennel.folder_named(") < place("opened(open, program, folder)"));
        assert!(place("self.next_task = opened.first_prompt") < place("self.add(opened.spec"));
        assert!(place("self.add(opened.spec") < place("write_once_started(line)"));
        assert!(place("(opened.typed, view)") < place("write_once_started(line)"));
    }
    use crate::app::{Kennel, Tab};
    use crate::queue::Queue;
    use kennel::spaces::Side;
    use kennel::state::{NotRun, TabSpec};
    use kennel::term::Activity;

    // A new session waiting for its copy, whose task Windows' cmd would
    // have changed, so it is held in the queue (ui/task.rs) as well as kept
    // in tabs.json. Put to sleep, the queue lets go of it as the tab keeps
    // it: it comes back, placed again, only with the new session that wakes
    // in its place, and never goes into another session.
    #[test]
    fn a_task_held_for_a_new_session_waiting_for_its_copy_goes_with_its_sleep() {
        const BRIEF: &str = "fix \"login\" & signup";
        let mut tab = Tab::new(
            7,
            TabSpec {
                chosen_account: None,
                resume: None,
                name: None,
                cwd: PathBuf::from("/p"),
                provider: kennel::provider::Provider::Claude,
                session: None,
                folder: None,
                above: None,
                agent: None,
                note: None,
                pinned: false,
                screen: None,
                brake: None,
                forked_from: None,
                not_run: Some(NotRun {
                    task: Some(BRIEF.into()),
                }),
                workspace: None,
                pane: None,
                account: None,
            },
        );
        tab.status = holding(Instant::now());
        let mut queue = Queue::default();
        queue.set_starting(7, BRIEF);
        queue.set(8, "a message for another tab");
        assert!(put_to_sleep(&mut tab, &mut queue));
        assert_eq!(queue.queued(7), None);
        assert!(!queue.ready(7, Activity::Idle));
        assert_eq!(queue.queued(8), Some("a message for another tab"));
        // Woken, it starts new with the task, as it would after a quit.
        assert_eq!(tab.starts_new(false, None), (true, Some(BRIEF.into())));
        // Asked for a new session instead, it starts without it.
        assert_eq!(tab.starts_new(true, None), (true, None));
        assert!(!put_to_sleep(&mut tab, &mut queue), "it slept already");
    }

    // Slept by hand before codex said which session it is, a codex tab
    // would wake as a new one, so it stays awake as it does for the timer.
    #[test]
    fn sleeping_a_codex_tab_that_has_no_session_yet_is_refused() {
        let tab = |provider, session: Option<&str>| {
            let mut tab = Tab::new(
                7,
                TabSpec {
                    chosen_account: None,
                    resume: None,
                    name: None,
                    cwd: PathBuf::from("/p"),
                    provider,
                    session: session.map(str::to_string),
                    folder: None,
                    above: None,
                    agent: None,
                    note: None,
                    pinned: false,
                    screen: None,
                    brake: None,
                    forked_from: None,
                    not_run: None,
                    workspace: None,
                    pane: None,
                    account: None,
                },
            );
            tab.status = Status::Sleeping;
            tab
        };
        assert!(loses_session(&tab(Provider::Codex, None)));
        assert!(!loses_session(&tab(Provider::Codex, Some("019a"))));
        assert!(!loses_session(&tab(Provider::Claude, None)));
        assert!(!loses_session(&tab(Provider::Shell, None)));
        // Still waiting for its first copy, it never ran: it may sleep.
        let mut waiting = tab(Provider::Codex, None);
        waiting.status = holding(Instant::now());
        assert!(!loses_session(&waiting));
        // The hand sleep asks before it stops anything.
        let code = include_str!("tabs.rs");
        let sleep = &code[code.find("pub(super) fn sleep(&mut self").unwrap()..];
        let refused = sleep.find("loses_session(t)").expect("sleep never asks");
        assert!(refused < sleep.find("put_to_sleep(tab").unwrap());
    }

    fn holding(since: Instant) -> Status {
        let launch = kennel::launch::Launch {
            program: "stand-in".into(),
            args: Vec::new(),
            cwd: PathBuf::from("/p"),
            env: Vec::new(),
        };
        Status::Holding {
            launch: Box::new(launch),
            since,
            _ticket: crate::undo::Ticket::detached(),
        }
    }

    // The text from `call` to the end of the call, or of the block that
    // follows it (a `for` or `match` over what it gives back).
    fn span<'a>(text: &'a str, call: &str) -> &'a str {
        let start = text.find(call).unwrap_or_else(|| panic!("no {call}"));
        let rest = &text[start..];
        let mut depth = 0;
        for (at, c) in rest.char_indices() {
            match c {
                '(' | '[' | '{' => depth += 1,
                ')' | ']' | '}' => depth -= 1,
                _ => {}
            }
            let next = rest[at + 1..].trim_start().chars().next();
            let ends = match c {
                ';' | '}' => true,
                ')' => next != Some('{'),
                _ => false,
            };
            if depth == 0 && ends && at > call.len() {
                return &rest[..=at];
            }
        }
        rest
    }

    // The lines that hook the wait for undo's first copy into gpui, which
    // no test can drive without a window: every key going down and up
    // reaches the wake key, and what undo clears runs. The decisions
    // themselves are undo's (begin, finished, start_now) and tested there.
    #[test]
    fn the_window_hands_undo_every_key_and_runs_what_it_clears() {
        let ui = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/ui");
        let read = |name: &str| std::fs::read_to_string(ui.join(name)).unwrap();
        let wiring = [
            (
                "workspace.rs",
                "intercept_keystrokes(",
                "wake_key.went_down(key)",
            ),
            ("workspace.rs", ".capture_key_up(", "wake_key.went_up("),
            // What a start runs, and whether as a new session with its
            // task, is Kennel::starting's to say, and begin keeps the task
            // while the tab waits (both tested in undo.rs).
            ("tabs.rs", "self.kennel.starting(", "(index, fresh, task)"),
            ("tabs.rs", "self.take_task(", "&mut starting"),
            // take_task puts the task on the command line or holds it in
            // the queue (place_task, tested in task.rs), and either way
            // leaves it in `starting` for begin to keep while the tab waits.
            ("task.rs", "fn take_task(", "starting: &mut Starting"),
            ("task.rs", "fn take_task(", "place_task("),
            ("task.rs", "fn take_task(", "starting.task = Some(task)"),
            ("tabs.rs", "match undo::begin(", "starting,"),
            (
                "tabs.rs",
                "match undo::begin(",
                "Some(cleared) => self.spawn(index, cleared",
            ),
            (
                "copies.rs",
                "in undo::finished(",
                "self.start_held(id, cleared, cx)",
            ),
            (
                "tabs.rs",
                "undo::start_now(",
                "self.start_held(id, cleared, cx)",
            ),
            // Putting the tab to sleep drops its undo::Ticket, which gives up
            // its copy (Tab::put_to_sleep, tested in undo.rs), and a task
            // held for a start that never ran (put_to_sleep, tested above).
            (
                "tabs.rs",
                "pub(super) fn sleep(",
                "put_to_sleep(tab, &mut self.prompts.queue)",
            ),
        ];
        for (file, call, then) in wiring {
            let text = read(file);
            let found = span(&text, call);
            assert!(
                found.contains(then),
                "{file}: {call} no longer leads to {then}"
            );
        }
        // A function's body, from its name to the brace that closes it.
        let body = |text: &str, name: &str| {
            let at = text.find(name).unwrap_or_else(|| panic!("no {name}"));
            let rest = &text[at..];
            rest[..rest.find("\n    }\n").unwrap()].to_string()
        };
        // A tab handed on with "Continue In…" starts like any new tab,
        // through start and so through begin (ui/hand_off.rs): the new tab
        // dialog makes it with create, never a worktree
        // (NewTab::can_worktree).
        let tabs = read("tabs.rs");
        assert!(body(&tabs, "pub(super) fn create(").contains("self.add(spec, window, cx)"));
        assert!(body(&tabs, "pub(super) fn add(").contains("self.start(index, true"));
        // Every start in a folder undo won't copy says so (undo::refused).
        assert!(body(&tabs, "pub(super) fn start(").contains("self.refuse_copies(id, cx)"));
        let new_tab = read("new_tab.rs");
        let handed = new_tab
            .find("dialog.handoff.as_ref().and_then(|h| h.from_tab)")
            .expect("no hand-off in the new tab dialog");
        let next = &new_tab[handed..];
        let next = &next[..next.find("return;").unwrap()];
        assert!(
            next.contains("self.create(path,"),
            "a hand-off starts no tab"
        );
        // Nothing runs a program in a tab but `spawn`, from begin's answer
        // in start or from start_held.
        let code = &tabs[..tabs.find("#[cfg(test)]").unwrap()];
        assert_eq!(code.matches("self.spawn(").count(), 2);
        assert_eq!(code.matches("TerminalView::spawn(").count(), 1);
        let sleep = &code[code.find("fn put_to_sleep(").unwrap()..];
        let sleep = &sleep[..sleep.find("\n}\n").unwrap()];
        assert!(sleep.contains("tab.put_to_sleep()"), "sleep stops nothing");
        let held = &tabs[tabs.find("fn start_held(").unwrap()..];
        let held = &held[..held.find("\n    }\n").unwrap()];
        assert!(
            held.contains("self.spawn(index, cleared"),
            "start_held runs nothing"
        );
    }

    #[test]
    fn start_now_is_offered_only_once_the_tab_has_waited_a_while() {
        let since = Instant::now();
        let holding = holding(since);
        assert!(!offers_start_now(&holding, since));
        let early = since + HOLD_SAYS - Duration::from_millis(1);
        assert!(!offers_start_now(&holding, early));
        assert!(offers_start_now(&holding, since + HOLD_SAYS));
        assert!(!offers_start_now(&Status::Sleeping, since + HOLD_SAYS * 2));
    }

    #[test]
    fn holding_the_wake_key_down_never_starts_a_waiting_tab() {
        let mut key = WakeKey::default();
        // The press that woke the tab, or started it from the new tab
        // dialog, then its repeats while held.
        key.went_down("enter");
        assert!(key.fresh());
        for _ in 0..50 {
            key.went_down("enter");
            assert!(!key.fresh());
            // Other keys going up while it is held let nothing through.
            key.went_down("shift");
            key.went_up("shift");
            key.went_down("enter");
            assert!(!key.fresh());
        }
        key.went_up("enter");
        key.went_down("enter");
        assert!(key.fresh());
        // A tab woken by a click: the first press is a new one.
        let mut key = WakeKey::default();
        key.went_down("enter");
        assert!(key.fresh());
    }

    // The pane's wake key, as render_holding asks: only a new press, only
    // once "Start now" shows, and only when the key is for this tab alone.
    #[test]
    fn the_wake_key_starts_a_waiting_tab_only_when_new_offered_and_alone() {
        let since = Instant::now();
        let (waiting, later) = (holding(since), since + HOLD_SAYS);
        let mut key = WakeKey::default();
        key.went_down("enter");
        assert_eq!(held_key(&waiting, later, &key, 1, &[1]), HeldKey::Start);
        assert_eq!(held_key(&waiting, since, &key, 1, &[1]), HeldKey::Nothing);
        key.went_down("enter");
        assert_eq!(held_key(&waiting, later, &key, 1, &[1]), HeldKey::Nothing);
        // Picked tabs wake together the usual way.
        key.went_up("enter");
        key.went_down("enter");
        assert_eq!(held_key(&waiting, later, &key, 1, &[1, 2]), HeldKey::Pass);
        assert_eq!(held_key(&waiting, later, &key, 1, &[2]), HeldKey::Pass);
    }

    // In a split zoomed on b, a's pane is still in the layout but not
    // drawn, so it is out of sight: a finishing there is news
    // (notify::say), b finishing is not.
    #[test]
    fn a_tab_finishing_in_a_pane_hidden_by_zoom_is_news() {
        let missing = PathBuf::from("/nonexistent/kennel-state");
        let (mut k, _) = Kennel::load(missing, "/home/me".into(), "/".into());
        let spec = |name: &str| TabSpec {
            chosen_account: None,
            resume: None,
            name: Some(name.to_string()),
            cwd: format!("/home/me/{name}").into(),
            provider: kennel::provider::Provider::Shell,
            session: None,
            folder: None,
            above: None,
            agent: None,
            note: None,
            pinned: false,
            screen: None,
            brake: None,
            forked_from: None,
            not_run: None,
            workspace: None,
            pane: None,
            account: None,
        };
        let a = k.insert(spec("a"), None);
        let a_id = k.tabs[a].id;
        let b = k.insert(spec("b"), None);
        let b_id = k.tabs[b].id;
        k.focus(k.index_of(a_id).unwrap());
        assert!(k.split_pane(Side::Right, k.index_of(b_id).unwrap()));
        k.drawn = vec![a_id, b_id];
        assert!(tab_in_sight(&k, a_id));
        k.zoomed = true;
        k.drawn = vec![b_id];
        assert!(k.on_screen(k.index_of(a_id).unwrap()));
        assert!(!tab_in_sight(&k, a_id));
        assert!(tab_in_sight(&k, b_id));
    }
}
