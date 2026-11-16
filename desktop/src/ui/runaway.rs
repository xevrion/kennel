//! Shows the tabs that run away (crate::runaway): a mark on the row while
//! it lasts, and once per process a toast while the window is open, which
//! offers to sleep it when idle tabs could be slept by the same rules, and
//! a notification while you are elsewhere. kennel never sleeps one itself.

use std::time::Instant;

use gpui_kit::*;
use kennel::text::fit;

use super::toasts::{Act, Note};
use super::workspace::Workspace;
use crate::app::Tab;
use crate::notify::News;
use crate::procs;
use crate::runaway::{self, Seen};

impl Workspace {
    // After every reading of the meter (meter.rs), which is the only time
    // the figures change.
    pub(super) fn watch_runaways(&mut self, cx: &mut Context<Workspace>) {
        let seen: Vec<Seen> = self
            .kennel
            .tabs
            .iter()
            .filter_map(|tab| {
                let pid = tab.view()?.read(cx).pid()?;
                let reading = self.reading(tab.id, pid)?;
                Some(Seen {
                    tab: tab.id,
                    pid,
                    bytes: reading.bytes,
                    cpu: reading.cpu,
                    idle: runaway::idle(tab.activity, reading.busy),
                })
            })
            .collect();
        let limit = self.prefs.runaway.bytes();
        for (id, flag) in self.runaways.read(&seen, limit, Instant::now()) {
            if let Some(s) = seen.iter().find(|s| s.tab == id) {
                self.ran_away(*s, flag, cx);
            }
        }
    }

    // Says so once: a toast if the window is open then (it keeps no timer
    // while the window is in the background, and none comes later), and a
    // notification unless you are looking at the tab. The toast offers to
    // sleep it only when nothing keeps it awake (runaway::kept): a build,
    // a test run or an agent's turn or question over the memory limit
    // would end if it slept, so then it only says so.
    fn ran_away(&mut self, seen: Seen, flag: runaway::Flag, cx: &mut Context<Workspace>) {
        let Some(tab) = self.kennel.by_id(seen.tab) else {
            return;
        };
        let limit = self.prefs.runaway.bytes();
        let busy = self.reading(seen.tab, seen.pid).and_then(|r| r.busy);
        let mut what = runaway::describe(flag, limit, procs::size);
        if let Some(doing) = runaway::doing(tab.activity, busy) {
            what = format!("{what} {doing}");
        }
        let body = format!("{} is {what}", tab.spec.label());
        if self.has_window() {
            let name = fit(&tab.name(), 24);
            let act = self
                .kept(tab, busy)
                .is_none()
                .then_some(Act::Sleep(seen.tab, seen.pid));
            self.notice(Note::Warn, format!("{name} is {what}"), act, cx);
        }
        self.announce_with(seen.tab, News::Runaway, body, cx);
        cx.notify();
    }

    // What keeps the tab awake now, by its process tree's `busy`.
    fn kept(&self, tab: &Tab, busy: Option<bool>) -> Option<&'static str> {
        let armed = self.resume.stalls.get(tab.id).is_some_and(|s| s.armed);
        runaway::kept(tab.activity, busy, tab.resumable(), armed)
    }

    // "Sleep it", clicked maybe minutes after the toast came up: only the
    // same run of the tab's program, and only while nothing keeps it awake,
    // by the last reading.
    pub(super) fn sleep_runaway(
        &mut self,
        id: u64,
        ran: u32,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let Some(tab) = self.kennel.by_id(id) else {
            return;
        };
        let running = tab
            .view()
            .filter(|_| tab.running())
            .and_then(|view| view.read(cx).pid());
        let busy = running
            .and_then(|pid| self.reading(id, pid))
            .and_then(|r| r.busy);
        let kept = self.kept(tab, busy);
        if runaway::may_sleep(ran, running, kept) {
            self.sleep(id, window, cx);
        } else if let Some(why) = kept.filter(|_| running == Some(ran)) {
            let name = fit(&tab.name(), 24);
            self.notice(
                Note::Info,
                format!("{name} {why}, so kennel left it running"),
                None,
                cx,
            );
        }
    }

    // The row's mark while the tab runs away, its tooltip, and whether it
    // is the memory figure, which it then stands in for (tab_row.rs).
    pub(super) fn runaway_mark(&self, tab: &Tab) -> Option<(String, String, bool)> {
        let flag = self.runaways.flag(tab.id).filter(|_| tab.running())?;
        let limit = self.prefs.runaway.bytes();
        Some((
            runaway::mark(flag, procs::size),
            runaway::explain(flag, limit, procs::size),
            runaway::replaces_figure(flag),
        ))
    }

    // Off in settings, every mark goes at once rather than at the next
    // reading.
    pub(super) fn runaway_limit_changed(&mut self, cx: &mut Context<Workspace>) {
        self.runaways.limit_changed(self.prefs.runaway.bytes());
        self.sync_meter(cx);
        cx.notify();
    }
}
