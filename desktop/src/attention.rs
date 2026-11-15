// What happened in your tabs while you looked elsewhere: the inbox's list of
// finishes, questions, failures and exits, the "while you were away"
// summary, and the waiting and working timers on the rows. Nothing in here touches a window, so all of it is
// tested on its own; ui/inbox.rs and ui/attend.rs draw it.

use std::collections::VecDeque;
use std::time::{Duration, Instant, SystemTime};

use kennel::term::Activity;

use crate::brake::Why;

// The inbox keeps this many events; older ones fall off.
pub const KEEP: usize = 200;
// Away this long, coming back gets a summary of what happened meanwhile.
pub const AWAY: Duration = Duration::from_secs(10 * 60);
const MINUTE: Duration = Duration::from_secs(60);

// What a tab did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    // The agent finished a turn.
    Finished,
    // It asks you something, or waits for a permission.
    Waiting,
    // The program could not start.
    Failed,
    // The program ended, with this exit code.
    Exited(u32),
    // kennel put the tab to sleep after sitting idle this long.
    Slept(Duration),
    // Its brake stopped the agent at about this share of the 5-hour
    // window, in percent; `slept` when esc did not and the tab was put to
    // sleep. For the reserve the share is the account's, and for a loop
    // how many times the call failed (brake::Hit).
    Braked { share: u8, slept: bool, why: Why },
    // Its turn was cut off when kennel last stopped (ui/turns.rs).
    CutOff,
}

impl What {
    // How an inbox row says it, after the tab's name.
    pub fn label(self) -> String {
        match self {
            What::Finished => "finished".into(),
            What::Waiting => "waiting on you".into(),
            What::Failed => "couldn't start".into(),
            What::Exited(0) => "exited".into(),
            What::Exited(code) => format!("exited with code {code}"),
            What::Slept(idle) if idle < MINUTE => "slept, idle".into(),
            What::Slept(idle) => format!("slept after {} idle", ago(idle)),
            What::Braked { share, slept, why } => {
                let what = if slept { "put to sleep" } else { "stopped" };
                match why {
                    Why::Tab | Why::Away => format!("{what} by its brake at about {share}%"),
                    Why::Reserve => format!("{what} at {share}% to keep your reserve"),
                    Why::Loop => format!("{what} after failing the same call {share} times"),
                }
            }
            What::CutOff => "cut off mid-turn".into(),
        }
    }

    // A tab put to sleep is worth listing but asks nothing of you, so it
    // never counts as new.
    fn news(self) -> bool {
        !matches!(self, What::Slept(_))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Event {
    // Stays the event's own while others arrive and the list reorders, so
    // the inbox's selection keeps pointing at the row you picked.
    pub serial: u64,
    pub tab: u64,
    pub what: What,
    pub at: Instant,
    // The same moment on the wall clock, for the tooltip's "at 14:02".
    pub wall: SystemTime,
    // Seen: you were looking at the tab when it happened, went to it
    // since, or marked everything read.
    pub read: bool,
    // More about it, once the transcript says: what a waiting agent asks
    // ("wants to run git push"), or what a cut-off one was doing
    // ("running cargo test").
    pub detail: Option<String>,
}

impl Event {
    // How the inbox row says it, after the tab's name.
    pub fn label(&self) -> String {
        match (self.what, &self.detail) {
            (What::Waiting, Some(asks)) => asks.clone(),
            (What::CutOff, Some(doing)) => format!("cut off while {doing}"),
            (what, _) => what.label(),
        }
    }
}

#[derive(Default)]
pub struct Attention {
    // Newest first.
    events: VecDeque<Event>,
    // Since when the window has been out of focus, hidden or closed.
    away: Option<Instant>,
    // The next event's serial.
    next: u64,
}

impl Attention {
    // `looking` is whether you had the tab in front of you when it happened.
    // A tab keeps one event of each kind: saying the same thing again (the
    // next finished turn, a second question) moves it up instead of adding
    // a row, so one busy tab can't bury the other tabs' history.
    pub fn record(&mut self, tab: u64, what: What, looking: bool, at: Instant, wall: SystemTime) {
        let read = looking || !what.news();
        self.events.retain(|e| {
            e.tab != tab || std::mem::discriminant(&e.what) != std::mem::discriminant(&what)
        });
        let serial = self.next;
        self.next += 1;
        self.events.push_front(Event {
            serial,
            tab,
            what,
            at,
            wall,
            read,
            detail: None,
        });
        self.events.truncate(KEEP);
    }

    // Says more about the tab's latest event of this kind, which is the
    // only one it keeps.
    pub fn detail(&mut self, tab: u64, what: What, detail: String) {
        let kind = std::mem::discriminant(&what);
        if let Some(event) = self
            .events
            .iter_mut()
            .find(|e| e.tab == tab && std::mem::discriminant(&e.what) == kind)
        {
            event.detail = Some(detail);
        }
    }

    // You went to the tab: everything it said is seen.
    pub fn seen_tab(&mut self, tab: u64) {
        for event in self.events.iter_mut().filter(|e| e.tab == tab) {
            event.read = true;
        }
    }

    pub fn read_all(&mut self) {
        for event in &mut self.events {
            event.read = true;
        }
    }

    // A closed tab can't be gone to, so its events leave with it.
    pub fn forget_tab(&mut self, tab: u64) {
        self.events.retain(|e| e.tab != tab);
    }

    pub fn unread(&self) -> usize {
        self.events.iter().filter(|e| !e.read).count()
    }

    // Unread first, then the rest, each newest first: the inbox's order.
    pub fn listed(&self) -> Vec<&Event> {
        let unread = self.events.iter().filter(|e| !e.read);
        unread
            .chain(self.events.iter().filter(|e| e.read))
            .collect()
    }

    // The window lost focus, or was hidden or closed. Leaving again while
    // away keeps the first time.
    pub fn left(&mut self, now: Instant) {
        self.away.get_or_insert(now);
    }

    // The window is back in front. Returns since when it was away, if that
    // was long enough to be worth a summary.
    pub fn back(&mut self, now: Instant) -> Option<Instant> {
        let since = self.away.take()?;
        (now.saturating_duration_since(since) >= AWAY).then_some(since)
    }

    // "3 finished, 1 waiting 40m, 2 slept": what happened since `since`,
    // counted by tab, and how long the tabs waiting on you now (`waits`)
    // have waited. None when nothing happened while you were away.
    pub fn digest(&self, since: Instant, waits: &[Duration]) -> Option<String> {
        let recent: Vec<&Event> = self.events.iter().filter(|e| e.at >= since).collect();
        if recent.is_empty() {
            return None;
        }
        let tabs = |pick: fn(What) -> bool| {
            let mut ids: Vec<u64> = recent
                .iter()
                .filter(|e| pick(e.what))
                .map(|e| e.tab)
                .collect();
            ids.sort_unstable();
            ids.dedup();
            ids.len()
        };
        let finished = tabs(|w| w == What::Finished);
        let failed = tabs(|w| matches!(w, What::Failed) || matches!(w, What::Exited(c) if c != 0));
        let exited = tabs(|w| w == What::Exited(0));
        let slept = tabs(|w| matches!(w, What::Slept(_)));
        let braked = tabs(|w| matches!(w, What::Braked { .. }));
        let mut parts = Vec::new();
        if finished > 0 {
            parts.push(format!("{finished} finished"));
        }
        if let Some(longest) = waits.iter().max() {
            let wait = ago(*longest);
            parts.push(match waits.len() {
                1 => format!("1 waiting {wait}"),
                n => format!("{n} waiting (longest {wait})"),
            });
        }
        if failed > 0 {
            parts.push(format!("{failed} failed"));
        }
        if exited > 0 {
            parts.push(format!("{exited} exited"));
        }
        if slept > 0 {
            parts.push(format!("{slept} slept"));
        }
        if braked > 0 {
            parts.push(format!("{braked} braked"));
        }
        // Commas, not dots: the toast wraps this, and a line that starts
        // with a dot reads as a list item.
        (!parts.is_empty()).then(|| parts.join(", "))
    }

    // Debug builds' demo steps: as if the window had gone at `since`.
    #[cfg(debug_assertions)]
    pub fn left_at(&mut self, since: Instant) {
        self.away = Some(since);
    }
}

// "now", "4m", "1h 5m", "3h", "2d": short enough for the end of a row.
pub fn ago(time: Duration) -> String {
    let minutes = time.as_secs() / 60;
    let (hours, days) = (minutes / 60, minutes / (60 * 24));
    match minutes {
        0 => "now".into(),
        1..60 => format!("{minutes}m"),
        _ if days > 0 => format!("{days}d"),
        _ if minutes.is_multiple_of(60) || hours >= 10 => format!("{hours}h"),
        _ => format!("{hours}h {}m", minutes % 60),
    }
}

// The row's timer: "Waiting 12m" for an agent waiting on you, "4m" for one
// at work. Nothing for a turn under a minute old, which the spinner covers,
// and a plain "Waiting" until the first minute is up.
pub fn timer(activity: Activity, elapsed: Duration) -> Option<String> {
    match activity {
        Activity::Blocked if elapsed < MINUTE => Some("Waiting".into()),
        Activity::Blocked => Some(format!("Waiting {}", ago(elapsed))),
        Activity::Working if elapsed >= MINUTE => Some(ago(elapsed)),
        _ => None,
    }
}

// When the next of these timers, started at `starts`, turns over to a new
// minute: the one moment the rows need drawing again. None with no timers,
// so nothing wakes the app.
pub fn next_minute(starts: impl IntoIterator<Item = Instant>, now: Instant) -> Option<Instant> {
    starts
        .into_iter()
        .map(|start| {
            let whole = now.saturating_duration_since(start).as_secs() / 60 + 1;
            start + MINUTE * whole as u32
        })
        .min()
}

// The wall clock time of an instant in the past.
pub fn wall_of(at: Instant, now: Instant, wall_now: SystemTime) -> SystemTime {
    wall_now
        .checked_sub(now.saturating_duration_since(at))
        .unwrap_or(wall_now)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn secs(s: u64) -> Duration {
        Duration::from_secs(s)
    }

    #[test]
    fn ages_are_short() {
        assert_eq!(ago(secs(0)), "now");
        assert_eq!(ago(secs(59)), "now");
        assert_eq!(ago(secs(60)), "1m");
        assert_eq!(ago(secs(12 * 60 + 30)), "12m");
        assert_eq!(ago(secs(3600)), "1h");
        assert_eq!(ago(secs(3600 + 5 * 60)), "1h 5m");
        assert_eq!(ago(secs(11 * 3600 + 5 * 60)), "11h");
        assert_eq!(ago(secs(2 * 86400 + 5)), "2d");
    }

    #[test]
    fn a_slept_tab_says_after_how_long() {
        assert_eq!(What::Slept(secs(3600)).label(), "slept after 1h idle");
        assert_eq!(What::Slept(secs(30 * 60)).label(), "slept after 30m idle");
        assert_eq!(What::Slept(secs(5)).label(), "slept, idle");
    }

    #[test]
    fn a_braked_tab_says_how_much_it_used() {
        let stopped = What::Braked {
            share: 21,
            slept: false,
            why: Why::Tab,
        };
        assert_eq!(stopped.label(), "stopped by its brake at about 21%");
        let slept = What::Braked {
            share: 50,
            slept: true,
            why: Why::Away,
        };
        assert_eq!(slept.label(), "put to sleep by its brake at about 50%");
        // It asks you to look, unlike a tab slept for being idle.
        assert!(slept.news());
    }

    #[test]
    fn the_reserve_and_the_loop_stop_say_why_they_stopped_a_tab() {
        let reserve = What::Braked {
            share: 81,
            slept: false,
            why: Why::Reserve,
        };
        assert_eq!(reserve.label(), "stopped at 81% to keep your reserve");
        let looped = What::Braked {
            share: 8,
            slept: true,
            why: Why::Loop,
        };
        assert_eq!(
            looped.label(),
            "put to sleep after failing the same call 8 times"
        );
        assert!(looped.news());
    }

    #[test]
    fn timers_say_waiting_or_how_long_it_works() {
        assert_eq!(
            timer(Activity::Blocked, secs(5)).as_deref(),
            Some("Waiting")
        );
        assert_eq!(
            timer(Activity::Blocked, secs(12 * 60)).as_deref(),
            Some("Waiting 12m")
        );
        assert_eq!(timer(Activity::Working, secs(30)), None);
        assert_eq!(
            timer(Activity::Working, secs(4 * 60)).as_deref(),
            Some("4m")
        );
        assert_eq!(timer(Activity::Idle, secs(4 * 60)), None);
    }

    #[test]
    fn the_rows_redraw_when_a_minute_turns_over_and_never_without_timers() {
        let now = Instant::now() + secs(10_000);
        assert_eq!(next_minute([], now), None);
        let a = now - secs(30);
        let b = now - secs(170);
        // b turns 3m in 10 s, a turns 1m in 30 s.
        assert_eq!(next_minute([a, b], now), Some(now + secs(10)));
        // Right on the minute, the next one is a whole minute away.
        assert_eq!(next_minute([now - secs(60)], now), Some(now + secs(60)));
    }

    fn at(base: Instant, s: u64) -> Instant {
        base + secs(s)
    }

    #[test]
    fn the_inbox_lists_unread_first_newest_first() {
        let t0 = Instant::now();
        let wall = SystemTime::now();
        let mut a = Attention::default();
        a.record(1, What::Finished, false, at(t0, 1), wall);
        a.record(2, What::Waiting, true, at(t0, 2), wall);
        a.record(3, What::Exited(1), false, at(t0, 3), wall);
        a.record(4, What::Slept(secs(3600)), false, at(t0, 4), wall);
        assert_eq!(a.unread(), 2);
        let order: Vec<u64> = a.listed().iter().map(|e| e.tab).collect();
        assert_eq!(order, [3, 1, 4, 2]);
        a.seen_tab(3);
        assert_eq!(a.unread(), 1);
        a.read_all();
        assert_eq!(a.unread(), 0);
        a.forget_tab(4);
        assert_eq!(a.listed().len(), 3);
    }

    #[test]
    fn a_repeated_question_moves_up_instead_of_piling_up() {
        let t0 = Instant::now();
        let wall = SystemTime::now();
        let mut a = Attention::default();
        a.record(1, What::Waiting, false, at(t0, 1), wall);
        a.record(2, What::Finished, false, at(t0, 2), wall);
        a.record(1, What::Waiting, false, at(t0, 3), wall);
        assert_eq!(a.unread(), 2);
        assert_eq!(a.listed()[0].tab, 1);
        assert_eq!(a.listed()[0].at, at(t0, 3));
        // Something else from the same tab is an event of its own.
        a.record(1, What::Finished, false, at(t0, 4), wall);
        assert_eq!(a.unread(), 3);
        // Seen or not, the newest of a kind replaces the older one, and is
        // new again when you weren't looking.
        a.seen_tab(1);
        a.record(1, What::Waiting, false, at(t0, 5), wall);
        assert_eq!(a.listed().len(), 3);
        assert_eq!(a.unread(), 2);
        // Another exit code is still an exit.
        a.record(3, What::Exited(0), false, at(t0, 6), wall);
        a.record(3, What::Exited(2), false, at(t0, 7), wall);
        assert_eq!(a.listed().len(), 4);
        assert_eq!(a.listed()[0].what, What::Exited(2));
    }

    #[test]
    fn a_busy_tab_keeps_one_event_of_each_kind() {
        let t0 = Instant::now();
        let wall = SystemTime::now();
        let mut a = Attention::default();
        a.record(9, What::Finished, false, t0, wall);
        for i in 1..=30 {
            let what = if i % 2 == 0 {
                What::Finished
            } else {
                What::Waiting
            };
            a.record(1, what, true, at(t0, i), wall);
        }
        assert_eq!(a.listed().len(), 3);
        // The other tab's history is still there.
        assert_eq!(a.listed()[0].tab, 9);
    }

    #[test]
    fn the_inbox_keeps_the_newest_few_hundred() {
        let t0 = Instant::now();
        let wall = SystemTime::now();
        let mut a = Attention::default();
        for i in 0..(KEEP as u64 + 50) {
            a.record(i, What::Finished, false, at(t0, i), wall);
        }
        assert_eq!(a.listed().len(), KEEP);
        assert_eq!(a.listed()[0].tab, KEEP as u64 + 49);
        assert_eq!(a.listed()[KEEP - 1].tab, 50);
    }

    #[test]
    fn coming_back_after_ten_minutes_sums_up_by_tab() {
        let t0 = Instant::now();
        let wall = SystemTime::now();
        let mut a = Attention::default();
        a.record(9, What::Finished, false, t0, wall);
        a.left(at(t0, 10));
        // Leaving again while away keeps the first time.
        a.left(at(t0, 20));
        a.record(1, What::Finished, false, at(t0, 30), wall);
        a.record(1, What::Finished, false, at(t0, 40), wall);
        a.record(2, What::Finished, false, at(t0, 50), wall);
        a.record(3, What::Exited(2), false, at(t0, 60), wall);
        a.record(4, What::Slept(secs(3600)), false, at(t0, 70), wall);
        a.record(5, What::Slept(secs(3600)), false, at(t0, 80), wall);
        let since = a.back(at(t0, 10 + 600)).unwrap();
        assert_eq!(since, at(t0, 10));
        assert_eq!(
            a.digest(since, &[secs(40 * 60)]).as_deref(),
            Some("2 finished, 1 waiting 40m, 1 failed, 2 slept")
        );
        assert_eq!(
            a.digest(since, &[secs(60), secs(3600)]).as_deref(),
            Some("2 finished, 2 waiting (longest 1h), 1 failed, 2 slept")
        );
        // Back once: the next return starts over.
        assert_eq!(a.back(at(t0, 2000)), None);
    }

    #[test]
    fn a_short_absence_or_a_quiet_one_says_nothing() {
        let t0 = Instant::now();
        let wall = SystemTime::now();
        let mut a = Attention::default();
        a.left(t0);
        a.record(1, What::Exited(0), false, at(t0, 5), wall);
        assert_eq!(a.back(at(t0, 599)), None);
        a.left(at(t0, 1000));
        let since = a.back(at(t0, 1000 + 3600)).unwrap();
        // Nothing happened since leaving, even with a tab still waiting.
        assert_eq!(a.digest(since, &[secs(7200)]), None);
        assert_eq!(a.digest(t0, &[]).as_deref(), Some("1 exited"));
    }

    #[test]
    fn an_event_says_what_was_asked_once_the_transcript_tells() {
        let t0 = Instant::now();
        let wall = SystemTime::now();
        let mut a = Attention::default();
        a.record(1, What::Waiting, false, t0, wall);
        a.record(1, What::Finished, false, at(t0, 1), wall);
        assert_eq!(a.listed()[1].label(), "waiting on you");
        a.detail(1, What::Waiting, "wants to run git push".into());
        let labels: Vec<String> = a.listed().iter().map(|e| e.label()).collect();
        assert_eq!(labels, ["finished", "wants to run git push"]);
        // The next question starts plain again until its own detail comes.
        a.record(1, What::Waiting, false, at(t0, 2), wall);
        assert_eq!(a.listed()[0].label(), "waiting on you");
        // A detail for a tab with no such event goes nowhere.
        a.detail(2, What::Waiting, "asks: which db?".into());
        assert_eq!(a.listed().len(), 2);
        a.record(3, What::CutOff, false, at(t0, 3), wall);
        assert_eq!(a.listed()[0].label(), "cut off mid-turn");
        a.detail(3, What::CutOff, "running cargo test".into());
        assert_eq!(a.listed()[0].label(), "cut off while running cargo test");
        assert_eq!(a.unread(), 3);
    }

    #[test]
    fn wall_times_go_back_from_now() {
        let now = Instant::now() + secs(1000);
        let wall = SystemTime::UNIX_EPOCH + secs(1_000_000);
        assert_eq!(
            wall_of(now - secs(90), now, wall),
            SystemTime::UNIX_EPOCH + secs(1_000_000 - 90)
        );
    }
}
