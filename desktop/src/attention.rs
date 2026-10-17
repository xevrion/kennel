// What happened in your tabs while you looked elsewhere: the inbox's list of
// finishes, questions, failures and exits, and the waiting and working
// timers on the rows. Nothing in here touches a window, so all of it is
// tested on its own; ui/inbox.rs and ui/attend.rs draw it.

use std::collections::VecDeque;
use std::time::{Duration, Instant, SystemTime};

use kennel::term::Activity;

// The inbox keeps this many events; older ones fall off.
pub const KEEP: usize = 200;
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
    // kennel put the tab to sleep for sitting idle.
    Slept,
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
            What::Slept => "slept for being idle".into(),
        }
    }

    // A tab put to sleep is worth listing but asks nothing of you, so it
    // never counts as new.
    fn news(self) -> bool {
        self != What::Slept
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Event {
    pub tab: u64,
    pub what: What,
    pub at: Instant,
    // The same moment on the wall clock, for the tooltip's "at 14:02".
    pub wall: SystemTime,
    // Seen: you were looking at the tab when it happened, went to it
    // since, or marked everything read.
    pub read: bool,
}

#[derive(Default)]
pub struct Attention {
    // Newest first.
    events: VecDeque<Event>,
}

impl Attention {
    // `looking` is whether you had the tab in front of you when it happened.
    // A tab that says the same thing again (a second question before you
    // answered the first) moves its unread event up instead of adding one.
    pub fn record(&mut self, tab: u64, what: What, looking: bool, at: Instant, wall: SystemTime) {
        let read = looking || !what.news();
        if !read
            && let Some(same) = self.events.iter().position(|e| e.tab == tab && !e.read)
            && self.events[same].what == what
        {
            self.events.remove(same);
        }
        self.events.push_front(Event {
            tab,
            what,
            at,
            wall,
            read,
        });
        self.events.truncate(KEEP);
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

// The row's timer: "waiting 12m" for an agent waiting on you, "4m" for one
// at work. Nothing for a turn under a minute old, which the spinner covers,
// and a plain "waiting" until the first minute is up.
pub fn timer(activity: Activity, elapsed: Duration) -> Option<String> {
    match activity {
        Activity::Blocked if elapsed < MINUTE => Some("waiting".into()),
        Activity::Blocked => Some(format!("waiting {}", ago(elapsed))),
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
    fn timers_say_waiting_or_how_long_it_works() {
        assert_eq!(
            timer(Activity::Blocked, secs(5)).as_deref(),
            Some("waiting")
        );
        assert_eq!(
            timer(Activity::Blocked, secs(12 * 60)).as_deref(),
            Some("waiting 12m")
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
        a.record(4, What::Slept, false, at(t0, 4), wall);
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
    fn wall_times_go_back_from_now() {
        let now = Instant::now() + secs(1000);
        let wall = SystemTime::UNIX_EPOCH + secs(1_000_000);
        assert_eq!(
            wall_of(now - secs(90), now, wall),
            SystemTime::UNIX_EPOCH + secs(1_000_000 - 90)
        );
    }
}
