//! Shows the tabs that run away (crate::runaway): a mark on the row while
//! it lasts, and once per process a toast while the window is open, which
//! offers to sleep it when idle tabs could be slept by the same rules, and
//! a notification while you are elsewhere. kennel never sleeps one itself.

use std::time::Instant;

use gpui_kit::*;
use kennel::text::fit;

use super::meter::QUIET_NOW;
use super::toasts::{Act, Note};
use super::workspace::Workspace;
use crate::app::Tab;
use crate::notify::{self, News};
use crate::procs;
use crate::runaway::{self, Now, Seen, Verdict};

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
    // sleep it only when runaway::sleep_it would, by the reading just
    // taken: a build, a test run or an agent's turn or question over the
    // memory limit would end if it slept, so then it only says so.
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
        let body = format!("{} is {what}", notify::who(&tab.spec));
        if self.has_window() {
            let name = fit(&tab.name(), 24);
            let verdict = runaway::sleep_it(seen.pid, self.runaway_now(tab, busy, cx), QUIET_NOW);
            let act = (verdict == Verdict::Sleep).then_some(Act::Sleep(seen.tab, seen.pid));
            self.notice(Note::Warn, format!("{name} is {what}"), act, cx);
        }
        self.announce_with(seen.tab, News::Runaway, body, cx);
        cx.notify();
    }

    // The tab as "Sleep it" sees it, with `busy` from a reading of its
    // process tree.
    fn runaway_now(&self, tab: &Tab, busy: Option<bool>, cx: &App) -> Now {
        let view = tab.view().filter(|_| tab.running()).map(|v| v.read(cx));
        let last = view.map_or(tab.quiet_since, |v| tab.quiet_since.max(v.last_output()));
        Now {
            activity: tab.activity,
            busy,
            running: view.and_then(|v| v.pid()),
            quiet: Instant::now().saturating_duration_since(last),
            resumable: tab.resumable(),
            armed: self.resume.stalls.get(tab.id).is_some_and(|s| s.armed),
        }
    }

    // "Sleep it", clicked maybe minutes after the toast came up. A command
    // started since would die with the tab, so the last reading (up to a
    // few seconds old) won't do: like sleeping idle tabs by hand, it reads
    // the tab's process tree again, off the UI thread, and decides from
    // that.
    pub(super) fn sleep_runaway(
        &mut self,
        id: u64,
        ran: u32,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let roots = [(id, ran)];
        cx.spawn_in(window, async move |this, cx| {
            let sample = cx
                .background_spawn(async move { procs::sample(&roots) })
                .await;
            let busy = sample
                .tabs
                .iter()
                .find(|(tab, pid, _)| *tab == id && *pid == ran)
                .and_then(|(.., reading)| reading.busy);
            let _ = this.update_in(cx, |this, window, cx| {
                this.sleep_runaway_read(id, ran, busy, window, cx)
            });
        })
        .detach();
    }

    fn sleep_runaway_read(
        &mut self,
        id: u64,
        ran: u32,
        busy: Option<bool>,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let Some(tab) = self.kennel.by_id(id) else {
            return;
        };
        let name = fit(&tab.name(), 24);
        match runaway::sleep_it(ran, self.runaway_now(tab, busy, cx), QUIET_NOW) {
            Verdict::Sleep => self.sleep(id, window, cx),
            Verdict::Kept(why) => self.notice(
                Note::Info,
                format!("{name} {why}, so kennel left it running"),
                None,
                cx,
            ),
            Verdict::Gone => {}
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
