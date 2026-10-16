use std::path::PathBuf;
use std::time::Instant;

use futures_lite::StreamExt;
use gpui_kit::*;
use kennel::provider::Provider;
use kennel::sessions::Session;
use kennel::state::TabSpec;
use kennel::text::fit;

use super::theme;
use super::workspace::Workspace;
use crate::app::{Run, Status};
use crate::notify::{self, Heard, News};
use crate::terminal::{TerminalEvent, TerminalView};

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
        let Some(launch) = self.kennel.launch(index, fresh) else {
            self.save(cx);
            cx.notify();
            return;
        };
        let colors = theme::tokens(cx).terminal.query;
        let font = self.font_size();
        let spawned = TerminalView::spawn(&launch, self.kennel.grid, colors, font, cx);
        let tab = &mut self.kennel.tabs[index];
        match spawned {
            Ok(view) => {
                let id = tab.id;
                let events = cx.subscribe_in(&view, window, move |this, _, event, window, cx| {
                    this.on_terminal(id, event, window, cx);
                });
                tab.launched(Run::new(view, events), Instant::now());
            }
            Err(err) => tab.status = Status::Failed(err),
        }
        self.save(cx);
        self.schedule_tick(cx);
        if index == self.kennel.active {
            self.focus_active(window, cx);
        }
        cx.notify();
    }

    fn on_terminal(
        &mut self,
        id: u64,
        event: &TerminalEvent,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        match event {
            TerminalEvent::Started => {
                if let Some(Status::Running(run)) = self.kennel.by_id_mut(id).map(|t| &mut t.status)
                {
                    run.started = true;
                }
            }
            TerminalEvent::Activity(activity) => {
                if let Some(news) = self.kennel.set_activity(id, *activity) {
                    self.announce(id, news, window, cx);
                }
            }
            TerminalEvent::Exited { code, last_lines } => {
                self.kennel.exited(id, *code, last_lines.clone());
                // Only the active tab's exit moves focus (to its card). Any
                // other tab's would pull focus out of the find bar, and the
                // rest of a query would go to the program as keystrokes.
                if self.kennel.tab().map(|t| t.id) == Some(id) {
                    self.focus_active(window, cx);
                }
            }
            TerminalEvent::GridChanged(size) => {
                self.kennel.grid = *size;
                for tab in &self.kennel.tabs {
                    if let Some(view) = tab.view().filter(|_| tab.id != id) {
                        view.update(cx, |view, cx| view.resize(*size, cx));
                    }
                }
            }
        }
        cx.notify();
    }

    // Tells the desktop when an agent finishes or needs you in a tab you are
    // not looking at: another tab, or any tab while the window is not focused.
    fn announce(&mut self, id: u64, news: News, window: &Window, cx: &mut Context<Workspace>) {
        let active = self.kennel.tab().map(|t| t.id);
        if !notify::wanted(self.prefs.notify, id, active, window.is_window_active()) {
            return;
        }
        let (Some(bus), Some(tab)) = (self.bus.clone(), self.kennel.by_id(id)) else {
            return;
        };
        let (title, body) = (tab.name(), news.text(tab.spec.provider));
        let Some(replaces) = self.shown.claim(id, news, Instant::now()) else {
            return;
        };
        cx.spawn(async move |this, cx| {
            if let Ok(shown) = notify::show(&bus, replaces, &title, &body).await {
                let _ = this.update(cx, |this, _| this.shown.shown(id, shown));
            }
        })
        .detach();
    }

    // Connects to the session bus for notifications, then follows clicks on
    // them, and what the server drops, for as long as the window is open.
    pub(super) fn listen_for_clicks(window: &mut Window, cx: &mut Context<Workspace>) -> Task<()> {
        cx.spawn_in(window, async move |this, cx| {
            let Ok(bus) = notify::connect().await else {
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
                let _ = this.update_in(cx, |this, window, cx| match heard {
                    Heard::Clicked(shown) => this.clicked(shown, window, cx),
                    Heard::Closed(shown) => this.shown.closed(shown),
                    Heard::Restarted => this.shown.forget(),
                });
            }
        })
    }

    // A click on a notification brings the window up on its tab. Whether it
    // really comes to the front is the compositor's call, see main.rs.
    fn clicked(&mut self, shown: u32, window: &mut Window, cx: &mut Context<Workspace>) {
        let tab = self.shown.tab_of(shown);
        let Some(index) = tab.and_then(|tab| self.kennel.index_of(tab)) else {
            return;
        };
        window.activate_window();
        self.show(index, window, cx);
    }

    // Switching never wakes a tab: a sleeping one shows its card until you
    // ask for it, so restoring fifteen tabs costs nothing.
    pub(super) fn show(&mut self, index: usize, window: &mut Window, cx: &mut Context<Workspace>) {
        let before = self.kennel.tab().and_then(|t| t.view().cloned());
        if !self.kennel.focus(index) {
            return;
        }
        // Tab switches move focus without the window losing it, so the
        // programs hear about it from kennel, like in the TUI.
        if let Some(view) = before {
            view.read(cx).report_focus(false);
        }
        if let Some(view) = self.kennel.tab().and_then(|t| t.view()) {
            view.read(cx).report_focus(true);
        }
        self.save(cx);
        self.focus_active(window, cx);
        cx.notify();
    }

    pub(super) fn wake(&mut self, id: u64, window: &mut Window, cx: &mut Context<Workspace>) {
        if let Some(index) = self.kennel.index_of(id) {
            self.start(index, false, window, cx);
        }
    }

    pub(super) fn sleep(&mut self, id: u64, window: &mut Window, cx: &mut Context<Workspace>) {
        if let Some(tab) = self.kennel.by_id_mut(id).filter(|t| t.running()) {
            tab.stop();
            self.focus_active(window, cx);
            cx.notify();
        }
    }

    pub(super) fn close(&mut self, id: u64, window: &mut Window, cx: &mut Context<Workspace>) {
        let Some(tab) = self.kennel.remove(id) else {
            return;
        };
        let reopen = if tab.saved(&self.kennel.home) {
            ". alt+g opens it again"
        } else {
            ""
        };
        self.toast(
            format!("closed {}{reopen}", fit(&tab.name(), 24)),
            false,
            cx,
        );
        if let Some(view) = self.kennel.tab().and_then(|t| t.view()) {
            view.read(cx).report_focus(true);
        }
        self.save(cx);
        self.focus_active(window, cx);
        cx.notify();
    }

    pub(super) fn create(
        &mut self,
        cwd: PathBuf,
        provider: Provider,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let spec = TabSpec {
            name: None,
            cwd,
            provider,
            session: None,
            folder: self.new_folder_for_tab(),
        };
        self.report_blur(cx);
        let index = self.kennel.insert(spec, None);
        self.start(index, true, window, cx);
    }

    // The folder a + button asked for, else the active tab's: a tab made
    // while working in a folder belongs to it.
    fn new_folder_for_tab(&mut self) -> Option<String> {
        self.new_tab_folder
            .take()
            .filter(|f| self.kennel.folder(f).is_some())
            .or_else(|| self.kennel.tab().and_then(|t| t.spec.folder.clone()))
    }

    // A session that already has a tab switches to it instead of opening a
    // second copy that would write the same transcript.
    pub(super) fn open(
        &mut self,
        session: &Session,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        if let Some(index) = self.kennel.with_session(&session.id) {
            self.show(index, window, cx);
            return;
        }
        let spec = TabSpec {
            name: None,
            cwd: session.cwd.clone(),
            provider: session.provider,
            session: Some(session.id.clone()),
            folder: self.new_folder_for_tab(),
        };
        self.report_blur(cx);
        let index = self.kennel.insert(spec, Some(session.title.clone()));
        self.start(index, false, window, cx);
    }

    fn report_blur(&self, cx: &App) {
        if let Some(view) = self.kennel.tab().and_then(|t| t.view()) {
            view.read(cx).report_focus(false);
        }
    }
}
