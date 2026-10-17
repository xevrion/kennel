use std::time::{Instant, SystemTime};

use gpui_kit::*;
use kennel::term::Activity;

use super::controls::{TOOLTIP_DELAY, tooltip};
use super::style::{S8, Type, TypeExt};
use super::theme::{MONO_11, Tokens};
use super::workspace::Workspace;
use crate::app::Tab;
use crate::attention::{self, next_minute, wall_of};
use crate::clock::clock;

// Keeps the rows' timers ("waiting 12m", "4m") true without drawing every
// frame: one timer, set for the next moment any of them turns over to a
// new minute, and none at all while no tab waits or works.
#[derive(Default)]
pub struct Minute {
    due: Option<Instant>,
    _task: Option<Task<()>>,
}

impl Workspace {
    // Called while drawing, like sync_spin: arms or drops the minute timer
    // for what is on screen now.
    pub(super) fn sync_minute(&mut self, cx: &mut Context<Workspace>) {
        let starts = self
            .kennel
            .tabs
            .iter()
            .filter(|tab| timed(tab))
            .map(|tab| tab.changed);
        let due = next_minute(starts, Instant::now());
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
                    cx.notify();
                });
            })
        });
    }

    // The quiet time at the end of a row's second line: how long the agent
    // has waited on you, in the warn color, or how long it has worked. The
    // tooltip says since when. Comes with the px it takes, gap and all, so
    // the path can give way to it.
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
        let width = px(MONO_11 * label.chars().count() as f32 + S8);
        let wall_now = SystemTime::now();
        let since = clock(wall_of(tab.changed, now, wall_now), wall_now);
        let (color, tip) = match tab.activity {
            Activity::Blocked => (t.warn_text, format!("waiting on you since {since}")),
            _ => (muted, format!("working since {since}")),
        };
        let timer = div()
            .id(("row-timer", tab.id))
            .flex_none()
            .ml(px(S8))
            .typ(Type::MonoSmall)
            .text_color(color)
            .tooltip(tooltip(tip, None))
            .tooltip_show_delay(TOOLTIP_DELAY)
            .child(label);
        Some((timer, width))
    }
}

// A running agent that waits on you or works has a timer.
fn timed(tab: &Tab) -> bool {
    tab.run().is_some_and(|run| run.started)
        && matches!(tab.activity, Activity::Blocked | Activity::Working)
}
