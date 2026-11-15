//! Shows the tabs that run away (crate::runaway): a mark on the row while
//! it lasts, and once per process a toast that offers to sleep it and a
//! notification while you are elsewhere. kennel never sleeps one itself.

use std::time::Instant;

use gpui_kit::*;
use kennel::term::Activity;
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
                    idle: tab.activity != Activity::Working && reading.busy == Some(false),
                })
            })
            .collect();
        let limit = self.prefs.runaway.bytes();
        for (id, flag) in self.runaways.read(&seen, limit, Instant::now()) {
            self.ran_away(id, flag, cx);
        }
    }

    // Says so once: a toast with the offer to sleep it while the window is
    // open (it keeps no timer while the window is in the background), and a
    // notification unless you are looking at the tab.
    fn ran_away(&mut self, id: u64, flag: runaway::Flag, cx: &mut Context<Workspace>) {
        let Some(tab) = self.kennel.by_id(id) else {
            return;
        };
        let limit = self.prefs.runaway.bytes();
        let what = runaway::describe(flag, limit, procs::size);
        let body = format!("{} is {what}", tab.spec.label());
        if self.has_window() {
            let name = fit(&tab.name(), 24);
            self.notice(
                Note::Warn,
                format!("{name} is {what}"),
                Some(Act::Sleep(id)),
                cx,
            );
        }
        self.announce_with(id, News::Runaway, body, cx);
        cx.notify();
    }

    // The row's mark while the tab runs away, its tooltip, and whether it
    // is the memory figure, which it then stands in for (tab_row.rs).
    pub(super) fn runaway_mark(&self, tab: &Tab) -> Option<(String, String, bool)> {
        let flag = self.runaways.flag(tab.id).filter(|_| tab.running())?;
        let limit = self.prefs.runaway.bytes();
        Some((
            runaway::mark(flag, procs::size),
            runaway::explain(flag, limit, procs::size),
            matches!(flag, runaway::Flag::Memory(_)),
        ))
    }

    // Off in settings, every mark goes at once rather than at the next
    // reading.
    pub(super) fn runaway_limit_changed(&mut self, cx: &mut Context<Workspace>) {
        if self.prefs.runaway.bytes().is_none() {
            self.runaways = runaway::Runaways::default();
        }
        self.sync_meter(cx);
        cx.notify();
    }
}
