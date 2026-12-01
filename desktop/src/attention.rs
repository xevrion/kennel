// What happened in your tabs while you looked elsewhere: the inbox's list of
// finishes, questions, failures and exits, the "while you were away"
// summary, the waiting and working timers on the rows, and the reminders
// and snoozes for tabs that wait on you (Nudges). Nothing in here touches a
// window, so all of it is tested on its own; ui/inbox.rs, ui/attend.rs and
// ui/snooze.rs draw it.

use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use kennel::state::Snooze;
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
    // Its turn ended on an error.
    Errored,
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
    // It printed the text you watched it for (ui/watch.rs), which the
    // event's detail holds.
    Printed,
}

impl What {
    // How an inbox row says it, after the tab's name.
    pub fn label(self) -> String {
        match self {
            What::Finished => "finished".into(),
            What::Waiting => "waiting on you".into(),
            What::Errored => "stopped on an error".into(),
            What::Failed => "couldn't start".into(),
            What::Exited(0) => "exited".into(),
            What::Exited(code) => format!("exited with code {code}"),
            What::Slept(idle) if idle < MINUTE => "slept, idle".into(),
            What::Slept(idle) => format!("slept after {} idle", waited(idle)),
            What::Braked { share, slept, why } => {
                let what = if slept { "put to sleep" } else { "stopped" };
                match why {
                    Why::Tab | Why::Away => format!("{what} by its brake at about {share}%"),
                    Why::Reserve => format!("{what} at {share}% to keep your reserve"),
                    Why::Loop => format!("{what} after failing the same call {share} times"),
                }
            }
            What::CutOff => "cut off mid-turn".into(),
            What::Printed => "printed what you watched for".into(),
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
            // The turn's receipt (receipt.rs).
            (What::Finished, Some(receipt)) => format!("finished: {receipt}"),
            (What::Printed, Some(text)) => format!("printed “{text}”"),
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

    // The same, only when that event happened at `since` or later: what a
    // turn says goes on the row its own end made, never an older turn's.
    pub fn detail_since(&mut self, tab: u64, what: What, detail: String, since: SystemTime) {
        let kind = std::mem::discriminant(&what);
        if let Some(event) = (self.events.iter_mut())
            .find(|e| e.tab == tab && std::mem::discriminant(&e.what) == kind)
            .filter(|e| e.wall >= since)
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

    // "3 finished, 1 waiting 40 minutes, 1 stopped on an error, 2 slept": what
    // happened since `since`,
    // counted by tab, and how long the tabs waiting on you now (`waits`)
    // have waited. The `quiet` tabs, snoozed ones, are left out. None when
    // nothing happened while you were away.
    pub fn digest(&self, since: Instant, waits: &[Duration], quiet: &[u64]) -> Option<String> {
        let recent: Vec<&Event> = self
            .events
            .iter()
            .filter(|e| e.at >= since && !quiet.contains(&e.tab))
            .collect();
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
        let errored = tabs(|w| w == What::Errored);
        let failed = tabs(|w| matches!(w, What::Failed) || matches!(w, What::Exited(c) if c != 0));
        let exited = tabs(|w| w == What::Exited(0));
        let slept = tabs(|w| matches!(w, What::Slept(_)));
        let braked = tabs(|w| matches!(w, What::Braked { .. }));
        let mut parts = Vec::new();
        if finished > 0 {
            parts.push(format!("{finished} finished"));
        }
        if let Some(longest) = waits.iter().max() {
            let wait = waited(*longest);
            parts.push(match waits.len() {
                // "1 waiting under a minute" reads badly, and says little.
                n if *longest < MINUTE => format!("{n} waiting"),
                1 => format!("1 waiting {wait}"),
                n => format!("{n} waiting (longest {wait})"),
            });
        }
        if errored > 0 {
            parts.push(format!("{errored} stopped on an error"));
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
        let printed = tabs(|w| w == What::Printed);
        if printed > 0 {
            parts.push(format!("{printed} printed what you watched for"));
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

// The snoozes on offer, in the order the snooze key steps through them,
// before "until I open it".
pub const SNOOZES: [Duration; 2] = [Duration::from_secs(30 * 60), Duration::from_secs(60 * 60)];

// Until when a snoozed tab keeps quiet. A wall clock time, since an
// Instant stops while the machine sleeps and the snooze would outlast the
// time its toast promised.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Until {
    At(SystemTime),
    // Until you next switch to the tab.
    Opened,
}

// A tab that waits on you: since when, which tells one wait from the
// next, the wall clock time it began, which its reminder counts from, and
// whether its one reminder went.
#[derive(Clone, Copy, Debug)]
struct Wait {
    since: Instant,
    start: SystemTime,
    reminded: bool,
}

// The reminders for tabs that have waited on you a while, and the tabs you
// snoozed. The snoozes are saved in tabs.json (`kept` and `restore`), so a
// restart keeps them; the waits start over. The app sets one timer for
// `next_deadline` (ui/snooze.rs), and none while no tab waits or is
// snoozed for a time.
#[derive(Default)]
pub struct Nudges {
    // How long a tab waits before its reminder; None is off.
    after: Option<Duration>,
    waits: HashMap<u64, Wait>,
    snoozed: HashMap<u64, Until>,
}

impl Nudges {
    pub fn set_after(&mut self, after: Option<Duration>) {
        self.after = after;
    }

    // The tab waits on you, since `since`, which was `start` on the wall
    // clock. A new `since` is a new wait, which gets a reminder of its own.
    pub fn waiting(&mut self, tab: u64, since: Instant, start: SystemTime) {
        if self.waits.get(&tab).is_some_and(|w| w.since == since) {
            return;
        }
        let reminded = false;
        let wait = Wait {
            since,
            start,
            reminded,
        };
        self.waits.insert(tab, wait);
    }

    // The tab stopped waiting: answered, asleep or ended. Its snooze stays.
    pub fn clear(&mut self, tab: u64) {
        self.waits.remove(&tab);
    }

    pub fn snooze(&mut self, tab: u64, until: Until) {
        self.snoozed.insert(tab, until);
    }

    // Returns whether the tab was snoozed.
    pub fn unsnooze(&mut self, tab: u64) -> bool {
        self.snoozed.remove(&tab).is_some()
    }

    // The tab's snooze as tabs.json keeps it: none once it ended. Seconds
    // round up, so a snooze read back never ends before its toast said.
    pub fn kept(&self, tab: u64, now: SystemTime) -> Snooze {
        match self.snoozed(tab, now) {
            Some(Until::At(at)) => {
                let since = at.duration_since(UNIX_EPOCH).unwrap_or_default();
                let secs = since.as_secs() + u64::from(since.subsec_nanos() > 0);
                Snooze {
                    until: i64::try_from(secs).ok(),
                    until_opened: false,
                }
            }
            Some(Until::Opened) => Snooze {
                until: None,
                until_opened: true,
            },
            None => Snooze::default(),
        }
    }

    // A snooze tabs.json kept from the last run, unless it ended while
    // kennel was closed.
    pub fn restore(&mut self, tab: u64, kept: Snooze, now: SystemTime) {
        let at = kept
            .until
            .and_then(|secs| u64::try_from(secs).ok())
            .and_then(|secs| UNIX_EPOCH.checked_add(Duration::from_secs(secs)));
        let until = match at {
            Some(at) if at > now => Until::At(at),
            _ if kept.until_opened => Until::Opened,
            _ => return,
        };
        self.snoozed.insert(tab, until);
    }

    // You switched to the tab, which ends a snooze until you did. You have
    // seen what it waits on, so this wait needs no reminder either.
    pub fn opened(&mut self, tab: u64) {
        if self.snoozed.get(&tab) == Some(&Until::Opened) {
            self.snoozed.remove(&tab);
        }
        if let Some(wait) = self.waits.get_mut(&tab) {
            wait.reminded = true;
        }
    }

    // A closed tab leaves the book.
    pub fn forget(&mut self, tab: u64) {
        self.waits.remove(&tab);
        self.snoozed.remove(&tab);
    }

    // Until when the tab is snoozed, if it is.
    pub fn snoozed(&self, tab: u64, now: SystemTime) -> Option<Until> {
        match self.snoozed.get(&tab)? {
            Until::At(at) if *at <= now => None,
            until => Some(*until),
        }
    }

    // When a wait's reminder is due: once it has waited `after`, and not
    // before its snooze ends. None once it went, while the setting is off,
    // or while it is snoozed until you open it.
    fn deadline(&self, tab: u64, wait: &Wait) -> Option<SystemTime> {
        if wait.reminded {
            return None;
        }
        let due = wait.start + self.after?;
        match self.snoozed.get(&tab) {
            Some(Until::Opened) => None,
            Some(Until::At(at)) => Some(due.max(*at)),
            None => Some(due),
        }
    }

    // The tabs whose reminder is due at `now`, each with how long it has
    // waited, by tab id. Each wait is reminded of once. Snoozes that ended
    // go.
    pub fn due(&mut self, now: SystemTime) -> Vec<(u64, Duration)> {
        self.snoozed
            .retain(|_, until| !matches!(until, Until::At(at) if *at <= now));
        let mut due: Vec<u64> = self
            .waits
            .iter()
            .filter(|(tab, wait)| self.deadline(**tab, wait).is_some_and(|at| at <= now))
            .map(|(tab, _)| *tab)
            .collect();
        due.sort_unstable();
        due.into_iter()
            .filter_map(|tab| {
                let wait = self.waits.get_mut(&tab)?;
                wait.reminded = true;
                Some((tab, now.duration_since(wait.start).unwrap_or_default()))
            })
            .collect()
    }

    // The next moment something changes: a reminder falls due or a snooze
    // ends. None while nothing waits or is snoozed for a time, so no timer
    // is set.
    pub fn next_deadline(&self) -> Option<SystemTime> {
        let reminders = self
            .waits
            .iter()
            .filter_map(|(tab, wait)| self.deadline(*tab, wait));
        let ends = self.snoozed.values().filter_map(|until| match until {
            Until::At(at) => Some(*at),
            Until::Opened => None,
        });
        reminders.chain(ends).min()
    }
}

// The snooze key's next step from what the tab has now: 30 minutes, an
// hour, until you open it, then not snoozed.
pub fn cycle(now_snoozed: Option<Until>, now: SystemTime) -> Option<Until> {
    let [short, long] = SNOOZES;
    match now_snoozed {
        None => Some(Until::At(now + short)),
        Some(Until::At(at)) if at.duration_since(now).unwrap_or_default() <= short => {
            Some(Until::At(now + long))
        }
        Some(Until::At(_)) => Some(Until::Opened),
        Some(Until::Opened) => None,
    }
}

// "20 minutes", "1 hour 5 minutes", "2 days 3 hours": how long a tab has
// waited or sat idle, spelled out for the sentences that say it. The ends
// of rows say it with `ago`.
pub fn waited(time: Duration) -> String {
    crate::usage::how_long(i64::try_from(time.as_secs()).unwrap_or(i64::MAX))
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

// When the next of these labels, for timers started at `starts`, says
// something new as `ago` writes it: each minute for the first ten hours,
// then each hour ("14h"), then each day ("2d"). A tab left waiting
// overnight wakes the app once an hour, not once a minute. None with no
// timers.
pub fn next_label_change(
    starts: impl IntoIterator<Item = Instant>,
    now: Instant,
) -> Option<Instant> {
    const HOUR: u64 = 60 * 60;
    starts
        .into_iter()
        .map(|start| {
            let secs = now.saturating_duration_since(start).as_secs();
            let step = match secs {
                s if s < 10 * HOUR => 60,
                s if s < 24 * HOUR => HOUR,
                _ => 24 * HOUR,
            };
            start + Duration::from_secs((secs / step + 1) * step)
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
        assert_eq!(What::Slept(secs(3600)).label(), "slept after 1 hour idle");
        assert_eq!(
            What::Slept(secs(30 * 60)).label(),
            "slept after 30 minutes idle"
        );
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

    // A label redraws only when it would read differently, so a tab waiting
    // overnight wakes the app once an hour and then once a day.
    #[test]
    fn a_label_redraws_only_when_it_would_say_something_new() {
        let now = Instant::now() + secs(10 * 24 * 3600);
        let hm = |h: u64, m: u64, s: u64| secs(h * 3600 + m * 60 + s);
        let next = |age: Duration| next_label_change([now - age], now).map(|at| at - now);
        assert_eq!(next(hm(9, 59, 30)), Some(secs(30)));
        assert_eq!(next(hm(0, 4, 10)), Some(secs(50)));
        assert_eq!(next(hm(10, 0, 30)), Some(hm(0, 59, 30)));
        assert_eq!(next(hm(23, 30, 0)), Some(hm(0, 30, 0)));
        assert_eq!(next(hm(51, 0, 0)), Some(hm(21, 0, 0)));
        // What it says changes exactly then, and not before.
        for age in [
            hm(0, 4, 10),
            hm(9, 59, 30),
            hm(10, 0, 30),
            hm(23, 30, 0),
            hm(51, 0, 0),
        ] {
            let step = next(age).unwrap();
            assert_eq!(ago(age + step - secs(1)), ago(age), "{age:?}");
            assert_ne!(ago(age + step), ago(age), "{age:?}");
        }
        // The earliest of several.
        let earliest = next_label_change([now - hm(30, 0, 0), now - hm(0, 0, 50)], now);
        assert_eq!(earliest, Some(now + secs(10)));
        assert_eq!(next_label_change([], now), None);
    }

    fn at<T: std::ops::Add<Duration, Output = T>>(base: T, s: u64) -> T {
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
        a.record(6, What::Errored, false, at(t0, 90), wall);
        let since = a.back(at(t0, 10 + 600)).unwrap();
        assert_eq!(since, at(t0, 10));
        assert_eq!(
            a.digest(since, &[secs(40 * 60)], &[]).as_deref(),
            Some("2 finished, 1 waiting 40 minutes, 1 stopped on an error, 1 failed, 2 slept")
        );
        assert_eq!(
            a.digest(since, &[secs(60), secs(3600)], &[]).as_deref(),
            Some(
                "2 finished, 2 waiting (longest 1 hour), 1 stopped on an error, 1 failed, 2 slept"
            )
        );
        assert_eq!(
            a.digest(since, &[secs(30)], &[]).as_deref(),
            Some("2 finished, 1 waiting, 1 stopped on an error, 1 failed, 2 slept")
        );
        // Snoozed tabs keep out of it.
        assert_eq!(
            a.digest(since, &[], &[1, 3, 6]).as_deref(),
            Some("1 finished, 2 slept")
        );
        // Back once: the next return starts over.
        assert_eq!(a.back(at(t0, 2000)), None);
    }

    #[test]
    fn a_watched_tab_says_what_it_printed() {
        let t0 = Instant::now();
        let wall = SystemTime::now();
        let mut a = Attention::default();
        a.record(1, What::Printed, false, t0, wall);
        assert_eq!(a.listed()[0].label(), "printed what you watched for");
        a.detail(1, What::Printed, "tests passed".into());
        assert_eq!(a.listed()[0].label(), "printed “tests passed”");
        assert_eq!(a.unread(), 1);
        assert_eq!(
            a.digest(t0, &[], &[]).as_deref(),
            Some("1 printed what you watched for")
        );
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
        assert_eq!(a.digest(since, &[secs(7200)], &[]), None);
        assert_eq!(a.digest(t0, &[], &[]).as_deref(), Some("1 exited"));
        assert_eq!(a.digest(t0, &[], &[1]), None);
    }

    const MIN: u64 = 60;

    fn book(after_min: u64) -> Nudges {
        let mut nudges = Nudges::default();
        nudges.set_after(Some(secs(after_min * MIN)));
        nudges
    }

    // The book's clock is the wall's; a wait is also told apart by its
    // Instant, which goes with it here.
    fn wall0() -> SystemTime {
        SystemTime::UNIX_EPOCH + secs(1_000_000)
    }

    fn wait(n: &mut Nudges, tab: u64, start: SystemTime) {
        static T0: std::sync::LazyLock<Instant> = std::sync::LazyLock::new(Instant::now);
        let since = *T0 + start.duration_since(wall0()).unwrap();
        n.waiting(tab, since, start);
    }

    #[test]
    fn a_snooze_ends_when_its_toast_said_though_the_machine_slept() {
        let t0 = wall0();
        let mut n = book(20);
        wait(&mut n, 1, t0);
        let snooze = cycle(None, t0);
        assert_eq!(snooze, Some(Until::At(at(t0, 30 * MIN))));
        n.snooze(1, snooze.unwrap());
        // Asleep from 5 minutes in till three hours later: the snooze ended
        // and the reminder went due while the lid was shut.
        assert_eq!(n.snoozed(1, at(t0, 180 * MIN)), None);
        assert_eq!(n.due(at(t0, 180 * MIN)), [(1, secs(180 * MIN))]);
    }

    #[test]
    fn a_tab_that_waits_long_enough_is_reminded_once_per_wait() {
        let t0 = wall0();
        let mut n = book(20);
        assert_eq!(n.next_deadline(), None);
        wait(&mut n, 1, t0);
        assert_eq!(n.next_deadline(), Some(at(t0, 20 * MIN)));
        assert!(n.due(at(t0, 19 * MIN)).is_empty());
        assert_eq!(n.due(at(t0, 20 * MIN)), [(1, secs(20 * MIN))]);
        // Told once: nothing more for this wait, and no timer for it.
        assert!(n.due(at(t0, 90 * MIN)).is_empty());
        assert_eq!(n.next_deadline(), None);
        // Heard about again with the same start, it is the same wait.
        wait(&mut n, 1, t0);
        assert!(n.due(at(t0, 91 * MIN)).is_empty());
        // Asking again is a new wait, with a reminder of its own.
        wait(&mut n, 1, at(t0, 100 * MIN));
        assert_eq!(n.next_deadline(), Some(at(t0, 120 * MIN)));
        assert_eq!(n.due(at(t0, 125 * MIN)), [(1, secs(25 * MIN))]);
    }

    #[test]
    fn an_answered_tab_is_not_reminded() {
        let t0 = wall0();
        let mut n = book(10);
        wait(&mut n, 1, t0);
        wait(&mut n, 2, t0);
        n.clear(1);
        assert_eq!(n.due(at(t0, 10 * MIN)), [(2, secs(10 * MIN))]);
        assert_eq!(n.next_deadline(), None);
        // A closed tab goes with its snooze.
        n.snooze(2, Until::Opened);
        n.forget(2);
        assert_eq!(n.snoozed(2, t0), None);
    }

    #[test]
    fn reminders_are_off_without_the_setting() {
        let t0 = wall0();
        let mut n = Nudges::default();
        wait(&mut n, 1, t0);
        assert_eq!(n.next_deadline(), None);
        assert!(n.due(at(t0, 1000 * MIN)).is_empty());
        // Turned on later, a tab waiting long since is reminded at once.
        n.set_after(Some(secs(10 * MIN)));
        assert_eq!(n.due(at(t0, 1000 * MIN)), [(1, secs(1000 * MIN))]);
    }

    #[test]
    fn a_snooze_holds_the_reminder_until_it_ends() {
        let t0 = wall0();
        let mut n = book(20);
        wait(&mut n, 1, t0);
        n.snooze(1, Until::At(at(t0, 30 * MIN)));
        assert_eq!(
            n.snoozed(1, at(t0, 29 * MIN)),
            Some(Until::At(at(t0, 30 * MIN)))
        );
        // The reminder was due at 20 minutes; the snooze moves it to its end.
        assert_eq!(n.next_deadline(), Some(at(t0, 30 * MIN)));
        assert!(n.due(at(t0, 25 * MIN)).is_empty());
        assert_eq!(n.due(at(t0, 30 * MIN)), [(1, secs(30 * MIN))]);
        assert_eq!(n.snoozed(1, at(t0, 30 * MIN)), None);
        assert_eq!(n.next_deadline(), None);
    }

    #[test]
    fn a_snooze_shorter_than_the_wait_keeps_the_usual_deadline() {
        let t0 = wall0();
        let mut n = book(30);
        wait(&mut n, 1, t0);
        n.snooze(1, Until::At(at(t0, 5 * MIN)));
        // The snooze ends first, which the rows redraw for.
        assert_eq!(n.next_deadline(), Some(at(t0, 5 * MIN)));
        assert!(n.due(at(t0, 5 * MIN)).is_empty());
        assert_eq!(n.next_deadline(), Some(at(t0, 30 * MIN)));
        // A snoozed tab that waits on nothing still has its end to wait for.
        n.snooze(2, Until::At(at(t0, 60 * MIN)));
        assert_eq!(n.due(at(t0, 30 * MIN)), [(1, secs(30 * MIN))]);
        assert_eq!(n.next_deadline(), Some(at(t0, 60 * MIN)));
    }

    #[test]
    fn a_tab_snoozed_until_opened_waits_for_you_to_open_it() {
        let t0 = wall0();
        let mut n = book(10);
        wait(&mut n, 1, t0);
        n.snooze(1, Until::Opened);
        assert_eq!(n.next_deadline(), None);
        assert!(n.due(at(t0, 600 * MIN)).is_empty());
        assert_eq!(n.snoozed(1, at(t0, 600 * MIN)), Some(Until::Opened));
        // Opening another tab changes nothing; opening this one ends it.
        n.opened(2);
        assert_eq!(n.snoozed(1, at(t0, 600 * MIN)), Some(Until::Opened));
        n.opened(1);
        assert_eq!(n.snoozed(1, at(t0, 600 * MIN)), None);
        // You saw what it waits on: no reminder for this wait.
        assert!(n.due(at(t0, 600 * MIN)).is_empty());
        assert_eq!(n.next_deadline(), None);
        // A snooze for a time is not ended by opening the tab.
        n.snooze(1, Until::At(at(t0, 700 * MIN)));
        n.opened(1);
        assert!(n.snoozed(1, at(t0, 601 * MIN)).is_some());
        assert!(n.unsnooze(1));
        assert!(!n.unsnooze(1));
    }

    #[test]
    fn the_snooze_key_steps_through_the_choices_and_back_to_none() {
        let t0 = wall0();
        let step = cycle(None, t0);
        assert_eq!(step, Some(Until::At(at(t0, 30 * MIN))));
        let step = cycle(step, at(t0, 5 * MIN));
        assert_eq!(step, Some(Until::At(at(t0, 65 * MIN))));
        let step = cycle(step, at(t0, 6 * MIN));
        assert_eq!(step, Some(Until::Opened));
        assert_eq!(cycle(step, at(t0, 7 * MIN)), None);
    }

    #[test]
    fn a_reminder_spells_out_how_long_in_one_form() {
        assert_eq!(waited(secs(30)), "under a minute");
        assert_eq!(waited(secs(MIN)), "1 minute");
        assert_eq!(waited(secs(20 * MIN + 30)), "20 minutes");
        assert_eq!(waited(secs(60 * MIN)), "1 hour");
        assert_eq!(waited(secs(65 * MIN)), "1 hour 5 minutes");
        assert_eq!(waited(secs(26 * 60 * MIN)), "1 day 2 hours");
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
        // A finished turn's receipt follows once its copies are compared,
        // but never onto the row of a turn that ended before this one began.
        let later = wall + secs(5);
        a.detail_since(1, What::Finished, "1 changed".into(), later);
        let finished = |a: &Attention| {
            let listed = a.listed();
            listed
                .iter()
                .find(|e| e.what == What::Finished)
                .unwrap()
                .label()
        };
        assert_eq!(finished(&a), "finished");
        a.detail_since(
            1,
            What::Finished,
            "2 changed · ran cargo test · 3 min".into(),
            wall,
        );
        assert_eq!(finished(&a), "finished: 2 changed · ran cargo test · 3 min");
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
