// Reminders for tabs that have waited on you a while, and snoozing a tab so
// it keeps quiet: out of alt+u, notifications and the away summary. The
// book itself is attention::Nudges, held by the Kennel; this sets its one
// timer, sends the reminders and draws "snoozed till 15:40" on the row.

use std::time::{Duration, SystemTime};

use futures_lite::StreamExt;
use gpui_kit::*;

use super::controls::{tooltip, tooltip_delay};
use super::style::px;
use super::style::{S8, Type, TypeExt};
use super::theme::MONO_12;
use super::workspace::{Overlay, Workspace};
use crate::actions::{SnoozeSelected, SnoozeTab};
use crate::app::Tab;
use crate::attention::{self, Until};
use crate::clock::clock;
use crate::keys;
use crate::notify::{self, News};
use crate::platform::power;

// The timer for the book's next deadline: a reminder falling due or a
// snooze ending. Set only while a tab waits or is snoozed for a time, and
// never periodic.
#[derive(Default)]
pub struct Reminder {
    due: Option<SystemTime>,
    _task: Option<Task<()>>,
    // Listens for the machine waking from sleep while the timer is set.
    wakes: Option<Task<()>>,
}

impl Workspace {
    // Brings the book up to date with the tabs and the setting, sends the
    // reminders that are due, and sets the timer for the next deadline.
    // Called with sync_awake, whenever a tab's activity may have changed,
    // and when a snooze or the setting changes.
    pub(super) fn sync_nudges(&mut self, cx: &mut Context<Workspace>) {
        let after = self
            .prefs
            .remind_after_min
            .map(|minutes| Duration::from_secs(u64::from(minutes) * 60));
        self.kennel.nudges.set_after(after);
        self.kennel.note_waits();
        for (id, waited) in self.kennel.nudges.due(SystemTime::now()) {
            self.remind(id, waited, cx);
        }
        let due = self.kennel.nudges.next_deadline();
        if due == self.reminder.due {
            return;
        }
        self.reminder.due = due;
        self.reminder._task = due.map(|due| {
            cx.spawn(async move |this, cx| {
                let wait = due.duration_since(SystemTime::now()).unwrap_or_default();
                cx.background_executor().timer(wait).await;
                let _ = this.update(cx, |this, cx| {
                    this.reminder.due = None;
                    this.sync_nudges(cx);
                    // A snooze that ended leaves its row.
                    cx.notify();
                });
            })
        });
        match (due, &self.reminder.wakes) {
            (Some(_), None) => self.reminder.wakes = Some(Self::watch_nudge_wakes(cx)),
            (None, Some(_)) => self.reminder.wakes = None,
            _ => {}
        }
    }

    // The timer counts only the time the machine is awake, so after a sleep
    // it would go off late by the whole sleep. Each wake sets it again from
    // the wall clock, which also sends what fell due meanwhile.
    fn watch_nudge_wakes(cx: &mut Context<Workspace>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            let Some(mut wakes) = power::wakes().await else {
                return;
            };
            while wakes.next().await.is_some() {
                let woke = this.update(cx, |this, cx| {
                    this.reminder.due = None;
                    this.sync_nudges(cx);
                    cx.notify();
                });
                if woke.is_err() {
                    break;
                }
            }
        })
    }

    // One more notification for a tab that has waited `waited`, saying what
    // its agent asks once the transcript has said.
    // Never for the tab in front of you: announce_with can't ask the window
    // from inside one of its updates (a settings click), so `front` says.
    fn remind(&mut self, id: u64, waited: Duration, cx: &mut Context<Workspace>) {
        let Some(tab) = self.kennel.by_id(id) else {
            return;
        };
        if self.front && self.kennel.tab().map(|t| t.id) == Some(id) {
            return;
        }
        let asks = tab.asked.as_ref().map(|asked| asked.row.as_str());
        let body = notify::still_waiting(tab.spec.label(), waited, asks);
        self.announce_with(id, News::StillWaiting, body, cx);
    }

    // Snoozes the tab until `until`, or ends its snooze for None, and says
    // so in a toast.
    pub(super) fn set_snooze(&mut self, id: u64, until: Option<Until>, cx: &mut Context<Self>) {
        let nudges = &mut self.kennel.nudges;
        let text = match until {
            Some(until) => {
                nudges.snooze(id, until);
                format!("Snoozed {}", till(until, false))
            }
            None if nudges.unsnooze(id) => "No longer snoozed".to_string(),
            None => return,
        };
        self.toast(text, false, cx);
        self.sync_nudges(cx);
        // tabs.json keeps the snooze, so a restart doesn't end it.
        self.save(cx);
        cx.notify();
    }

    // The snooze key: the open tab's next snooze, 30 minutes, an hour,
    // until you open it again, then none.
    pub(super) fn snooze_tab(&mut self, _: &SnoozeTab, _: &mut Window, cx: &mut Context<Self>) {
        if !self.idle() {
            return;
        }
        if let Some(id) = self.kennel.tab().map(|t| t.id) {
            self.cycle_snooze(id, cx);
        }
    }

    // s in the inbox: the same for the selected row's tab.
    pub(super) fn snooze_selected(
        &mut self,
        _: &SnoozeSelected,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(Overlay::Inbox(inbox)) = &mut self.overlay else {
            return;
        };
        let listed = self.attention.listed();
        let tab = inbox.selected_tab(&listed);
        if let Some(id) = tab.filter(|id| self.kennel.by_id(*id).is_some()) {
            self.cycle_snooze(id, cx);
        }
    }

    fn cycle_snooze(&mut self, id: u64, cx: &mut Context<Self>) {
        let now = SystemTime::now();
        let next = attention::cycle(self.kennel.nudges.snoozed(id, now), now);
        self.set_snooze(id, next, cx);
    }

    // "snoozed till 15:40" at the end of a snoozed row's second line, in
    // place of its timer, muted: the tab asks nothing of you till then. The
    // tooltip says how to end it. Comes with the px it takes, gap and all.
    pub(super) fn row_snooze(&self, tab: &Tab, muted: Hsla) -> Option<(Stateful<Div>, Pixels)> {
        let until = self.kennel.nudges.snoozed(tab.id, SystemTime::now())?;
        let label = format!("snoozed {}", till(until, true));
        let width = px(MONO_12 * label.chars().count() as f32 + S8);
        let tip = keys::fill("Snoozed[. {snooze-tab} steps to the next snooze, then off]");
        let mark = div()
            .id(("row-snooze", tab.id))
            .flex_none()
            .ml(px(S8))
            .typ(Type::Caption)
            .text_color(muted)
            .tooltip(tooltip(tip, None))
            .tooltip_show_delay(tooltip_delay())
            .child(label);
        Some((mark, width))
    }

    // ", snoozed till 15:40" after an inbox row's words, for a snoozed tab.
    pub(super) fn snooze_note(&self, id: u64) -> Option<String> {
        let until = self.kennel.nudges.snoozed(id, SystemTime::now())?;
        Some(format!(", snoozed {}", till(until, true)))
    }
}

// "till 15:40", or until you open the tab: "till opened" where room is
// short, on a row, and "till you open it" in a toast.
fn till(until: Until, short: bool) -> String {
    match until {
        Until::At(at) => format!("till {}", clock(at, SystemTime::now())),
        Until::Opened if short => "till opened".to_string(),
        Until::Opened => "till you open it".to_string(),
    }
}
