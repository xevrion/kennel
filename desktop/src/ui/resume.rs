use std::collections::HashMap;
use std::time::Duration;

use futures_lite::StreamExt;
use gpui_kit::*;
use kennel::launch;
use kennel::term::Activity;
use kennel::text::fit;

use super::composer::mark_chip;
use super::controls::{tooltip, tooltip_delay};
use super::tab_row::Ink;
use super::theme::Tokens;
use super::workspace::Workspace;
use crate::app::Tab;
use crate::platform::power;
use crate::resume_at::{self, CONTINUE, Look, Seen, Stalls};
use crate::usage;

// After a turn ends, the screen is read this much later: the limit message
// can arrive after the report that the turn is over.
const SETTLE: Duration = Duration::from_millis(600);
// The screen rows read for a limit message.
const SCREEN_ROWS: usize = 30;
// After the machine wakes, the wait for the network before continuing.
const AFTER_WAKE: Duration = Duration::from_secs(20);

// The tabs stopped on the plan's usage limit (see resume_at.rs), and the
// one timer for the next armed reset.
#[derive(Default)]
pub struct Resume {
    pub stalls: Stalls,
    // None while nothing is armed, so an idle kennel never wakes for it.
    timer: Option<Task<()>>,
    // Listens for the machine waking from sleep while the timer is set.
    wakes: Option<Task<()>>,
    // Screen reads waiting for a turn's last output, by tab.
    checks: HashMap<u64, Task<()>>,
}

impl Workspace {
    // A tab's agent went from `before` to `after`. Working again means the
    // stop is over, by kennel's hand, yours or the agent's own; a claude or
    // codex turn that ends gets its screen read for the limit.
    pub(super) fn resume_heard(
        &mut self,
        id: u64,
        before: Activity,
        after: Activity,
        cx: &mut Context<Workspace>,
    ) {
        if after == Activity::Working && self.resume.stalls.clear(id) {
            self.schedule_resume(cx);
        }
        let takes = self
            .kennel
            .by_id(id)
            .is_some_and(|t| launch::takes_task(&t.spec));
        if after == Activity::Idle && before != Activity::Idle && takes {
            self.check_screen(id, cx);
        }
    }

    // The tab closed, slept or exited: there is nothing to continue.
    pub(super) fn resume_stopped(&mut self, id: u64, cx: &mut Context<Workspace>) {
        self.resume.checks.remove(&id);
        self.continue_stopped(id);
        if self.resume.stalls.forget(id) {
            self.schedule_resume(cx);
        }
    }

    // You pressed a key in the tab: you took it over, so kennel no longer
    // types continue into it, which would land after what you typed. Any
    // key, as up recalls an old prompt. Returns whether a stop was cleared.
    pub(super) fn resume_typed(&mut self, id: u64, cx: &mut Context<Workspace>) -> bool {
        // A cut-off tab you type into is yours too (turns.rs).
        self.continue_typed(id);
        let had = self.resume.stalls.forget(id);
        if had {
            self.schedule_resume(cx);
        }
        had
    }

    // Whether the end of the tab's turn waits on its screen read still.
    pub(super) fn reading_screen(&self, id: u64) -> bool {
        self.resume.checks.contains_key(&id)
    }

    // Then a message queued for the end of the turn goes in, unless the
    // turn ended on the limit.
    fn check_screen(&mut self, id: u64, cx: &mut Context<Workspace>) {
        let task = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SETTLE).await;
            let _ = this.update(cx, |this, cx| {
                this.resume.checks.remove(&id);
                this.read_stall(id, cx);
                this.send_due(id, cx);
            });
        });
        self.resume.checks.insert(id, task);
    }

    // The time comes from the limit message itself, else from the usage
    // limits kennel knows for the tab's account. Without either there is
    // nothing to offer.
    pub(super) fn read_stall(&mut self, id: u64, cx: &mut Context<Workspace>) {
        let Some(tab) = self.kennel.by_id(id) else {
            return;
        };
        let Some(view) = tab.view() else {
            return;
        };
        if tab.activity != Activity::Idle {
            return;
        }
        let now = usage::now();
        let lines = view.read(cx).last_lines(SCREEN_ROWS);
        let Seen::Limit(at) = resume_at::read_screen(&lines, now) else {
            return;
        };
        let account = || resume_at::exhausted(self.limits_of(tab)?, now);
        let Some(resets_at) = at.or_else(account) else {
            return;
        };
        // Right after kennel typed continue, a new limit message under it:
        // the reset came later than the rounded time on screen said.
        // Stopped again and armed, rather than given up.
        if self.resume.stalls.came_back(id, now, &lines) {
            self.resume.stalls.stalled_again(id, resets_at);
            self.schedule_resume(cx);
            cx.notify();
            return;
        }
        let new = self.resume.stalls.get(id).is_none();
        self.resume
            .stalls
            .stalled(id, resets_at, self.prefs.auto_continue);
        self.schedule_resume(cx);
        // Once per stop: the toast that offers to go on elsewhere meanwhile.
        if new {
            self.offer_hand_off(id, cx);
        }
        cx.notify();
    }

    // Arms or disarms "continue at" for a stalled tab.
    pub(super) fn arm_continue(&mut self, id: u64, armed: bool, cx: &mut Context<Workspace>) {
        if self.resume.stalls.arm(id, armed) {
            self.schedule_resume(cx);
            cx.notify();
        }
    }

    // A message was queued for a stopped tab: armed to go in at the reset,
    // but a tab whose task went on elsewhere waits for a click on its mark.
    pub(super) fn arm_queued(&mut self, id: u64, cx: &mut Context<Workspace>) {
        if self.resume.stalls.queued(id) {
            self.schedule_resume(cx);
            cx.notify();
        }
    }

    // Its task went on in another tab: kennel no longer types continue
    // into it at the reset, so two agents never work the same task.
    pub(super) fn handed_on(&mut self, id: u64, cx: &mut Context<Workspace>) {
        if self.resume.stalls.hand_on(id) {
            self.schedule_resume(cx);
            cx.notify();
        }
    }

    // One timer for the earliest armed reset, replaced whenever that
    // changes. It checks the wall clock when it fires, so one that fires
    // late, after a laptop slept through the time, still does its work then.
    pub(super) fn schedule_resume(&mut self, cx: &mut Context<Workspace>) {
        self.resume.timer = self.resume.stalls.next().map(|at| {
            let wait = Duration::from_secs((at - usage::now()).max(0) as u64);
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(wait).await;
                let _ = this.update(cx, |this, cx| this.continue_due(cx));
            })
        });
        match (&self.resume.timer, &self.resume.wakes) {
            (Some(_), None) => self.resume.wakes = Some(Self::watch_wakes(cx)),
            (None, Some(_)) => self.resume.wakes = None,
            _ => {}
        }
    }

    // A timer counts only the time the machine is awake, so after a sleep
    // the clock is looked at again: what came due goes in, and the timer is
    // set afresh for the rest. Not at once: the network comes back after
    // the wake, and continue sent before it would fail.
    fn watch_wakes(cx: &mut Context<Workspace>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            let Some(mut wakes) = power::wakes().await else {
                return;
            };
            while wakes.next().await.is_some() {
                cx.background_executor().timer(AFTER_WAKE).await;
                if this.update(cx, |this, cx| this.continue_due(cx)).is_err() {
                    break;
                }
            }
        })
    }

    // Types "continue" into each armed tab whose limit has reset, or the
    // message queued for it, if it is still idle. Each due tab either goes
    // on, or waits with a later time, or is let go, so the timer never
    // fires for it again at once.
    fn continue_due(&mut self, cx: &mut Context<Workspace>) {
        let now = usage::now();
        let mut continued = Vec::new();
        for id in self.resume.stalls.due(now) {
            let Some(tab) = self.kennel.by_id(id) else {
                self.resume.stalls.forget(id);
                continue;
            };
            let Some(view) = tab.view().cloned() else {
                self.resume.stalls.forget(id);
                continue;
            };
            let name = fit(&tab.name(), 24);
            let idle = tab.activity == Activity::Idle;
            // Held by its brake, it stays stopped until its window starts
            // over, and is looked at again then, or sooner when the brakes
            // change (resume_brakes_changed). The queued message waits too.
            // Waiting on you, or a background agent still at work, it is
            // looked at again a little later, a few times.
            let held = self.brake_holds(id).then(|| self.shown_until(id, now));
            match self.resume.stalls.look(id, now, held, idle) {
                Look::Held { say: true } => {
                    let text = format!(
                        "{name} stays stopped: its brake holds it until its window starts over"
                    );
                    self.toast(text, false, cx);
                    continue;
                }
                Look::Busy { left: true } => {
                    let text =
                        format!("{name} stayed busy after its limit reset, so Kennel left it");
                    self.toast(text, false, cx);
                    continue;
                }
                Look::Held { .. } | Look::Busy { .. } => continue,
                Look::Go => {}
            }
            let text = (self.prompts.queue.take(id)).unwrap_or_else(|| CONTINUE.into());
            self.resume.stalls.continued(id, now, &text);
            continued.push(name);
            view.update(cx, |view, cx| view.send_message(&text, cx));
        }
        match continued.as_slice() {
            [] => {}
            [one] => self.done(format!("Limit reset, continued {one}"), cx),
            many => self.done(format!("Limit reset, continued {} tabs", many.len()), cx),
        }
        self.schedule_resume(cx);
        cx.notify();
    }

    // A brake let go or a setting changed (check_brakes): a tab a brake
    // held at its reset, and holds no more, is due now.
    pub(super) fn resume_brakes_changed(&mut self, cx: &mut Context<Workspace>) {
        let now = usage::now();
        let holds: Vec<u64> = (self.resume.stalls.held_tabs().into_iter())
            .filter(|&id| self.brake_holds(id))
            .collect();
        let free = (self.resume.stalls).brakes_changed(now, |id| holds.contains(&id));
        if free {
            self.schedule_resume(cx);
        }
    }

    // In the pane header of a stalled tab: "Continue at 3:40pm" offers it,
    // "Continues at 3:40pm" in the accent says it is armed. Either click
    // flips it.
    pub(super) fn resume_mark(
        &self,
        tab: &Tab,
        t: &Tokens,
        cx: &mut Context<Workspace>,
    ) -> Option<Stateful<Div>> {
        let stall = self.resume.stalls.get(tab.id).filter(|_| tab.running())?;
        let (id, armed) = (tab.id, stall.armed);
        let at = resume_at::clock_label(stall.resets_at, usage::now());
        let (text, tip) = if armed {
            (
                format!("Continues at {at}"),
                "Kennel types continue then, if it is still stopped. Click to cancel.".to_string(),
            )
        } else if stall.handed_on {
            (
                format!("Continue at {at}"),
                "Its task went on in another tab. Click and Kennel types continue here too once it resets.".to_string(),
            )
        } else {
            let label = crate::notify::who(&tab.spec);
            (
                format!("Continue at {at}"),
                format!(
                    "{label} stopped at its usage limit. Click and Kennel types continue once it resets."
                ),
            )
        };
        Some(
            mark_chip("continue-mark", text, armed, t)
                .tooltip(tooltip(tip, None))
                .tooltip_show_delay(tooltip_delay())
                .on_click(cx.listener(move |this, _, _, cx| this.arm_continue(id, !armed, cx))),
        )
    }

    // On a stalled tab's row: "limit", or when an armed one resumes.
    // In the warning's text while it waits on you, in the accent's once
    // kennel will go on by itself.
    pub(super) fn resume_row_mark(&self, tab: &Tab) -> Option<(String, Ink)> {
        let stall = self.resume.stalls.get(tab.id).filter(|_| tab.running())?;
        Some(match stall.armed {
            true => (
                format!(
                    "Resumes {}",
                    resume_at::clock_label(stall.resets_at, usage::now())
                ),
                Ink::Lit,
            ),
            false => ("Limit".into(), Ink::Warn),
        })
    }
}
