use std::time::{Duration, Instant, SystemTime};

use gpui_kit::*;
use kennel::term::Activity;

use super::controls::{Tone, badge, tooltip, tooltip_delay};
use super::style::px;
use super::style::{R_XS, S4, S8, Type, TypeExt, small_width};
use super::theme::Tokens;
use super::toasts::{Act, Note};
use super::workspace::Workspace;
use crate::app::Tab;
use crate::attention::{self, What, next_label_change, next_minute, wall_of};
use crate::awake::{self, Step};
use crate::clock::clock;
use crate::notify::News;

// Keeps the rows' timers ("waiting 12m", "4m") true without drawing every
// frame: one timer, set for the next moment any of them turns over to a
// new minute, and none at all while no tab waits or works.
#[derive(Default)]
pub struct Minute {
    due: Option<Instant>,
    _task: Option<Task<()>>,
    // sync_awake's own look ahead, for when the working tabs go quiet.
    awake: Option<Task<()>>,
}

impl Workspace {
    // Notes what a tab did for the inbox. What happens in the tab in front
    // of you is listed as seen already.
    pub(super) fn attend(&mut self, id: u64, what: What, cx: &mut Context<Workspace>) {
        let active = self.window_active(cx);
        self.attend_as(id, what, active, cx);
    }

    // The same from inside an update of the window, where asking the handle
    // whether it is active fails: the caller passes what its window says.
    pub(super) fn attend_as(
        &mut self,
        id: u64,
        what: What,
        window_active: bool,
        cx: &mut Context<Workspace>,
    ) {
        let looking = self.kennel.tab().map(|t| t.id) == Some(id) && window_active;
        let (now, wall) = (Instant::now(), SystemTime::now());
        self.attention.record(id, what, looking, now, wall);
        cx.notify();
    }

    pub(super) fn attend_news(&mut self, id: u64, news: News, cx: &mut Context<Workspace>) {
        let what = match news {
            News::Finished => What::Finished,
            News::Waiting => What::Waiting,
            News::Failed => What::Errored,
            // Noted with the share it stopped at, where the brake trips.
            News::Braked => return,
            // The inbox has the wait already.
            News::StillWaiting => return,
            // The row's mark says it while it lasts (ui/runaway.rs).
            News::Runaway => return,
            // Noted with the text it printed (ui/watch.rs).
            News::Printed => return,
        };
        self.attend(id, what, cx);
    }

    // The window came to the front or went to the back (or closed). Back
    // after 10 minutes or more, one toast sums up what happened meanwhile,
    // and the tab you are on counts as seen, with what finished in the
    // panes beside it.
    pub(super) fn focus_changed(&mut self, active: bool, cx: &mut Context<Workspace>) {
        let now = Instant::now();
        if !active {
            self.attention.left(now);
            return;
        }
        self.kennel.seen_in_sight();
        if let Some(since) = self.attention.back(now) {
            self.say_while_away(since, now, cx);
        }
        if let Some(id) = self.kennel.tab().map(|t| t.id) {
            self.attention.seen_tab(id);
            self.shown.seen(id);
            self.toasts.heard.seen(id);
        }
        // Claude Code or Codex may have been installed while you were away.
        self.welcome.recheck_missing();
        cx.notify();
    }

    // Snoozed tabs are left out of it, waits and events alike.
    fn say_while_away(&mut self, since: Instant, now: Instant, cx: &mut Context<Workspace>) {
        let (nudges, wall_now) = (&self.kennel.nudges, SystemTime::now());
        let (quiet, loud): (Vec<&Tab>, Vec<&Tab>) = self
            .kennel
            .tabs
            .iter()
            .partition(|tab| nudges.snoozed(tab.id, wall_now).is_some());
        let waits: Vec<Duration> = loud
            .iter()
            .filter(|tab| tab.running() && tab.activity == Activity::Blocked)
            .map(|tab| now.saturating_duration_since(tab.changed))
            .collect();
        let quiet: Vec<u64> = quiet.iter().map(|tab| tab.id).collect();
        if let Some(digest) = self.attention.digest(since, &waits, &quiet) {
            let text = format!("While you were away. {digest}.");
            self.notice(Note::Away, text, Some(Act::Inbox), cx);
        }
    }

    // Holds the machine awake exactly while some tab's agent works and the
    // setting is on (awake.rs). Called whenever a tab's activity may have
    // changed: a status report, an exit, a sleep, a close, and each minute
    // the rows' timers turn over.
    pub(super) fn sync_awake(&mut self, cx: &mut Context<Workspace>) {
        // The same moments say which turns are in progress (turns.rs), and
        // which tabs wait for a reminder (snooze.rs).
        self.sync_mid_turn(cx);
        self.sync_nudges(cx);
        let now = Instant::now();
        // A tab stuck at "working" (an agent killed mid-turn, a hung one)
        // stops counting once it has been quiet a while.
        let last = self
            .kennel
            .tabs
            .iter()
            .filter(|tab| tab.activity == Activity::Working)
            .filter_map(|tab| tab.view())
            .map(|view| view.read(cx).last_output())
            .filter(|at| now.saturating_duration_since(*at) < awake::QUIET)
            .max();
        let want = self.prefs.keep_awake && last.is_some();
        // Looks again when the last of them would go quiet, so the lock goes
        // even with the window closed and nothing else happening.
        match last.filter(|_| want) {
            Some(last) if self.minute.awake.is_none() => {
                let due = last + awake::QUIET;
                self.minute.awake = Some(cx.spawn(async move |this, cx| {
                    let wait = due.saturating_duration_since(Instant::now());
                    cx.background_executor().timer(wait).await;
                    let _ = this.update(cx, |this, cx| {
                        this.minute.awake = None;
                        this.sync_awake(cx);
                    });
                }));
            }
            Some(_) => {}
            None => self.minute.awake = None,
        }
        if self.awake.want(want) != Step::Ask {
            return;
        }
        cx.spawn(async move |this, cx| {
            let lock = awake::inhibit().await;
            let _ = this.update(cx, |this, _| match lock {
                Ok(lock) => this.awake.answered(Some(lock)),
                Err(err) => {
                    let hopeless = awake::hopeless(&err);
                    if this.awake.failed(hopeless) {
                        let more = if hopeless { "; not asking again" } else { "" };
                        eprintln!("kennel-desktop: couldn't keep the machine awake: {err}{more}");
                    }
                }
            });
        })
        .detach();
    }

    // Called while drawing, like sync_spin: arms or drops the timer that
    // redraws the rows' timers for what is on screen now. The inbox's ages
    // count too while it is open. A label waiting on you redraws only when
    // it would read differently (next_label_change); a working tab's comes
    // each minute whatever it says, since that tick is also how sync_awake
    // sees a quiet tab print again.
    pub(super) fn sync_minute(&mut self, cx: &mut Context<Workspace>) {
        let now = Instant::now();
        let ages = self.inbox_ages();
        let shown = || self.kennel.tabs.iter().filter(|tab| timed(tab));
        let working = shown()
            .filter(|tab| tab.activity == Activity::Working)
            .map(|tab| tab.changed);
        let waiting = shown()
            .filter(|tab| tab.activity != Activity::Working)
            .map(|tab| tab.changed)
            .chain(ages);
        let due = next_minute(working, now)
            .into_iter()
            .chain(next_label_change(waiting, now))
            .min();
        if due == self.minute.due {
            return;
        }
        self.minute.due = due;
        self.minute._task = due.map(|due| {
            cx.spawn(async move |this, cx| {
                let wait = due.saturating_duration_since(Instant::now());
                cx.background_executor().timer(wait).await;
                let _ = this.update(cx, |this, cx| {
                    this.minute.due = None;
                    // A quiet tab that started printing again counts again.
                    this.sync_awake(cx);
                    cx.notify();
                });
            })
        });
    }

    // The time at the end of a row's first line: how long the agent has
    // waited on you, as an amber pill that says so (with the ring, the only
    // amber on the row), or how long it has worked, as plain text. The
    // tooltip says since when. Comes with the px it takes, gap and all, so
    // the name can give way to it.
    pub(super) fn row_timer(
        &self,
        tab: &Tab,
        muted: Hsla,
        t: &Tokens,
    ) -> Option<(Stateful<Div>, Pixels)> {
        if !timed(tab) {
            return None;
        }
        let now = Instant::now();
        let label = attention::timer(tab.activity, now.saturating_duration_since(tab.changed))?;
        let label_width = small_width(&label);
        let waiting = matches!(tab.activity, Activity::Blocked);
        let doing = if waiting { "Waiting on you" } else { "Working" };
        // Worked out only when the tooltip shows: rows redraw with every
        // spinner step while an agent works.
        let changed = tab.changed;
        let tip = move |window: &mut Window, cx: &mut App| {
            let (now, wall_now) = (Instant::now(), SystemTime::now());
            let since = clock(wall_of(changed, now, wall_now), wall_now);
            tooltip(format!("{doing} since {since}"), None)(window, cx)
        };
        let (face, width) = if waiting {
            // A step shorter than the name's line, so it sits inside it
            // and the row's height and baselines stay.
            let (_, line, _) = Type::Small.metrics();
            let pill = badge(label, Tone::Warn, t)
                .text_color(t.warn_pill_text)
                .h(px(line))
                .px(px(S4))
                .rounded(px(R_XS));
            (pill, px(label_width + 2. * S4 + S8))
        } else {
            let text = div().typ(Type::Caption).text_color(muted).child(label);
            (text, px(label_width + S8))
        };
        let timer = face
            .id(("row-timer", tab.id))
            .flex_none()
            .ml(px(S8))
            .tooltip(tip)
            .tooltip_show_delay(tooltip_delay());
        Some((timer, width))
    }
}

// A running agent that waits on you or works has a timer.
fn timed(tab: &Tab) -> bool {
    tab.run().is_some_and(|run| run.started)
        && matches!(tab.activity, Activity::Blocked | Activity::Working)
}
