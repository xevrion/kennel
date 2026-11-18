use std::collections::HashMap;

// The machine's clock: what a unix time reads as here, and back.
use crate::platform::time::{self, local, to_unix};
use crate::platform::{LocalTime, Zone};
use crate::usage::Limits;

// "Continue when the limit resets": a claude or codex tab whose turn ended
// on the plan's usage limit is stalled until the limit resets. Armed (by a
// click, or by the setting for every stalled tab), kennel types "continue"
// into it a little after that time, if it is still sitting there idle.
//
// What the agent printed is read from its screen when its turn ends; the
// time comes from the same line ("resets 3:40pm", "try again at 3:40 PM"),
// or else from the usage limits kennel knows for the account.

// What is typed in once the limit has reset.
pub const CONTINUE: &str = "continue";
// How long after the reset time it goes in: the plan's clock and this
// machine's may be a little apart.
pub const GRACE: i64 = 30;
// A tab found busy at its reset (waiting on you, or a background agent
// still at work) is looked at again this much later, this many times,
// before kennel leaves it be.
pub const BUSY_WAIT: i64 = 60;
pub const BUSY_TRIES: u8 = 5;
// A brake that holds a tab with no known end is looked at again this often.
pub const HELD_WAIT: i64 = 15 * 60;
// The limit message again this soon after continue went in means the reset
// came later than the rounded time said: the tab is stopped again rather
// than given up, at most this many times in a row. Only when the screen or
// the account says a time still ahead: without one, kennel can't tell a
// new limit from an old one still in view, and leaves the tab be.
pub const AGAIN_WITHIN: i64 = 60;
pub const AGAIN_TRIES: u8 = 3;
// How much of what kennel typed is looked for on the screen: enough to
// know it, short enough not to wrap on a narrow pane.
const TYPED_CHARS: usize = 20;
// How far up the screen the limit message may be: claude's input box and
// footer sit under it. Further up it is an old one, from an earlier turn.
const LINES: usize = 14;
// A limit window at this many percent is used up; the CLIs round.
const USED_UP: f64 = 99.5;
// The longest a time without a date can be ahead: the session window is
// five hours, so a later "tomorrow" is a stale message, not a new limit.
const ROLLOVER: i64 = 6 * 3600;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stall {
    // Unix seconds.
    pub resets_at: i64,
    pub armed: bool,
    // Its task went on in another tab ("Continue in..."), so only a click
    // on its mark arms it again, never the setting or a queued message:
    // two agents would work the same task.
    pub handed_on: bool,
    // When kennel looks at it next: a little after the reset, later when
    // it was busy or held by a brake then.
    due_at: i64,
    // A brake holds it at its reset. Cleared when the brake lets go, so a
    // later brake change doesn't cut short a wait for something else.
    held: bool,
    // The hold was said, once per stop.
    told: bool,
    // How many times it was found busy at its reset.
    busy: u8,
}

// What the end of a turn left on the screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Seen {
    Nothing,
    // The limit message, with the reset time it gave if it gave one that
    // is still ahead.
    Limit(Option<i64>),
    // The agent waits for the reset itself (claude can), so kennel stays
    // out of it.
    WaitsItself,
}

// Reads the last lines of a tab's screen, oldest first, at `now`.
pub fn read_screen(lines: &[String], now: i64) -> Seen {
    read_screen_in(lines, now, time::zone)
}

// The same, with the zones an agent names looked up by `zones`.
fn read_screen_in(lines: &[String], now: i64, zones: impl Fn(&str) -> Option<Zone>) -> Seen {
    let start = lines.len().saturating_sub(LINES);
    let lines = &lines[start..];
    let lower: Vec<String> = lines.iter().map(|l| l.to_lowercase()).collect();
    if lower.iter().any(|l| waits_itself(l)) {
        return Seen::WaitsItself;
    }
    let Some(at) = lower.iter().rposition(|l| limit_hit(l)) else {
        return Seen::Nothing;
    };
    // The time may have wrapped onto the next row.
    let mut text = lines[at].clone();
    if let Some(next) = lines.get(at + 1) {
        text.push(' ');
        text.push_str(next.trim());
    }
    Seen::Limit(reset_time_in(&text, now, zones).filter(|&t| t > now))
}

fn limit_hit(line: &str) -> bool {
    if line.contains("context") || line.contains("close to") {
        return false;
    }
    (line.contains("hit your") && line.contains("limit"))
        || line.contains("usage limit reached")
        || line.contains("session limit reached")
        || line.contains("weekly limit reached")
        || line.contains("5-hour limit reached")
}

fn waits_itself(line: &str) -> bool {
    line.contains("continue automatically")
        || line.contains("continues automatically")
        || line.contains("continuing shortly")
}

// The clock a reset time is read on: this machine's, or the zone claude
// named after it ("resets 3:40pm (America/New_York)"), which differ when
// the account's zone isn't the machine's.
enum Clock {
    Here,
    Zone(Zone),
}

impl Clock {
    fn local(&self, unix: i64) -> Option<LocalTime> {
        match self {
            Clock::Here => local(unix),
            Clock::Zone(zone) => Some(zone.local(unix)),
        }
    }

    fn to_unix(&self, year: i32, month: i32, day: i32, hour: i32, minute: i32) -> Option<i64> {
        match self {
            Clock::Here => to_unix(year, month, day, hour, minute),
            Clock::Zone(zone) => zone.to_unix(year, month, day, hour, minute),
        }
    }
}

// The first "(Area/City)" in `text`, as claude writes the zone.
fn zone_name(text: &str) -> Option<&str> {
    text.split('(')
        .skip(1)
        .filter_map(|after| after.split_once(')'))
        .map(|(inside, _)| inside.trim())
        .find(|name| name.contains('/') || *name == "UTC")
}

// The time after "resets", "reset at" or "try again at" in `text`, read in
// the zone named after it, else in local time: "3pm", "3:40pm", "3:40 PM",
// "15:40", optionally after a date ("Oct 20, 2pm", "Oct 20th, 2026 3:40
// PM"). A time without a date that has passed today is tomorrow's, if that
// is a few hours away. Zones are looked up by `zones` (time::zone).
fn reset_time_in(text: &str, now: i64, zones: impl Fn(&str) -> Option<Zone>) -> Option<i64> {
    let on = match zone_name(text).and_then(zones) {
        Some(zone) => Clock::Zone(zone),
        None => Clock::Here,
    };
    let local = |unix| on.local(unix);
    let to_unix = |year, month, day, hour, minute| on.to_unix(year, month, day, hour, minute);
    let lower = text.to_lowercase();
    let after = ["resets at ", "reset at ", "resets ", "try again at "]
        .iter()
        .find_map(|key| lower.find(key).map(|i| i + key.len()))?;
    let words: Vec<String> = lower[after..]
        .split_whitespace()
        .take(6)
        .map(|w| w.trim_matches(|c: char| "(),.·∙".contains(c)).to_string())
        .collect();
    let mut words = words.iter().map(String::as_str).peekable();
    let today = local(now)?;
    let mut date = None;
    if let Some(month) = words.peek().and_then(|w| month(w)) {
        words.next();
        let day = words.next().and_then(day)?;
        let mut year = today.year;
        if let Some(y) = words
            .peek()
            .and_then(|w| w.parse::<i32>().ok())
            .filter(|y| *y > 1999)
        {
            words.next();
            year = y;
        }
        date = Some((year, month, day));
    }
    if words.peek() == Some(&"at") {
        words.next();
    }
    let (mut hour, minute, meridiem) = clock(words.next()?)?;
    let meridiem = meridiem.or_else(|| words.next().and_then(am_pm));
    match meridiem {
        Some(pm) if (1..=12).contains(&hour) => hour = hour % 12 + if pm { 12 } else { 0 },
        Some(_) => return None,
        None if hour > 23 => return None,
        None => {}
    }
    match date {
        Some((year, month, day)) => {
            let mut at = to_unix(year, month, day, hour, minute)?;
            // "Jan 2" read in late December is next year's.
            if at < now - 86_400 && year == today.year {
                at = to_unix(year + 1, month, day, hour, minute)?;
            }
            Some(at)
        }
        None => {
            let at = to_unix(today.year, today.month, today.day, hour, minute)?;
            if at > now - 60 {
                return Some(at);
            }
            // Passed today, it is tomorrow's only when that is within a
            // session window ("resets 2am" read at 11pm). Otherwise it is an
            // old message whose reset has come and gone, and still on screen.
            let next = to_unix(today.year, today.month, today.day + 1, hour, minute)?;
            (next - now <= ROLLOVER).then_some(next)
        }
    }
}

// "3pm" (3, 0, Some(true)), "3:40" (3, 40, None), "15:40pm" fails later.
fn clock(word: &str) -> Option<(i32, i32, Option<bool>)> {
    let (digits, meridiem) = match word.strip_suffix("pm").or(word.strip_suffix("p.m")) {
        Some(rest) => (rest, Some(true)),
        None => match word.strip_suffix("am").or(word.strip_suffix("a.m")) {
            Some(rest) => (rest, Some(false)),
            None => (word, None),
        },
    };
    let (hour, minute) = match digits.split_once(':') {
        Some((h, m)) if m.len() == 2 => (h.parse().ok()?, m.parse().ok()?),
        Some(_) => return None,
        None => (digits.parse().ok()?, 0),
    };
    (minute < 60).then_some((hour, minute, meridiem))
}

fn am_pm(word: &str) -> Option<bool> {
    match word {
        "pm" | "p.m" => Some(true),
        "am" | "a.m" => Some(false),
        _ => None,
    }
}

const MONTHS: [&str; 12] = [
    "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
];

// 1 to 12.
fn month(word: &str) -> Option<i32> {
    if word.len() < 3 {
        return None;
    }
    MONTHS
        .iter()
        .position(|m| word.starts_with(m))
        .map(|i| i as i32 + 1)
}

fn day(word: &str) -> Option<i32> {
    let digits = word.trim_end_matches(|c: char| c.is_ascii_alphabetic());
    digits.parse().ok().filter(|d| (1..=31).contains(d))
}

// When the account can work again by its usage limits: the latest reset of
// the windows used up, if one is and its reset is still ahead.
pub fn exhausted(limits: &Limits, now: i64) -> Option<i64> {
    limits
        .limits
        .iter()
        .filter(|l| l.window.used >= USED_UP)
        .filter_map(|l| l.window.resets_at)
        .filter(|&at| at > now)
        .max()
}

// "3:40pm", "3pm", or "Tue 3pm" when it isn't today.
pub fn clock_label(at: i64, now: i64) -> String {
    let (Some(when), Some(today)) = (local(at), local(now)) else {
        return String::new();
    };
    let hour = match when.hour % 12 {
        0 => 12,
        h => h,
    };
    let half = if when.hour < 12 { "am" } else { "pm" };
    let time = match when.minute {
        0 => format!("{hour}{half}"),
        m => format!("{hour}:{m:02}{half}"),
    };
    if (when.year, when.month, when.day) == (today.year, today.month, today.day) {
        return time;
    }
    let days = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
    format!("{} {time}", days[when.weekday.rem_euclid(7) as usize])
}

// The stalled tabs, by id.
#[derive(Default)]
pub struct Stalls {
    stalls: HashMap<u64, Stall>,
    // What kennel last typed into each tab at its reset.
    sent: HashMap<u64, Sent>,
}

struct Sent {
    at: i64,
    // How many times in a row the limit came back right after.
    again: u8,
    // Continue, or the message queued for the tab.
    typed: String,
}

// What a due tab's look at its reset came to (Stalls::look).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    // Idle and free: what it waits for goes in now, then Stalls::continued.
    Go,
    // Its brake holds it, and it stays armed; `say` so the first time.
    Held { say: bool },
    // Busy: looked at again a little later, or `left` for good, which is
    // said.
    Busy { left: bool },
}

// Whether the last limit message on the screen came after `typed`, so is
// a new one rather than the old one still in view above it. Not when
// `typed` isn't on the screen at all: there's no telling then.
fn limit_after(lines: &[String], typed: &str) -> bool {
    let Some(first) = typed.lines().map(str::trim).find(|l| !l.is_empty()) else {
        return false;
    };
    let needle: String = first.to_lowercase().chars().take(TYPED_CHARS).collect();
    let start = lines.len().saturating_sub(LINES);
    let lower: Vec<String> = lines.iter().map(|l| l.to_lowercase()).collect();
    let limit = (start..lower.len()).rfind(|&i| limit_hit(&lower[i]));
    let typed = lower.iter().rposition(|l| l.contains(&needle));
    matches!((limit, typed), (Some(limit), Some(typed)) if typed < limit)
}

impl Stalls {
    pub fn get(&self, tab: u64) -> Option<Stall> {
        self.stalls.get(&tab).copied()
    }

    // A stop read again before the tab worked keeps being handed on. A new
    // stop counts the limit coming back after continue afresh.
    pub fn stalled(&mut self, tab: u64, resets_at: i64, armed: bool) {
        self.sent.remove(&tab);
        let handed_on = self.stalls.get(&tab).is_some_and(|s| s.handed_on);
        let stall = Stall {
            resets_at,
            armed: armed && !handed_on,
            handed_on,
            due_at: resets_at + GRACE,
            held: false,
            told: false,
            busy: 0,
        };
        self.stalls.insert(tab, stall);
    }

    // Whether the limit came back on `tab` so soon after kennel typed
    // continue that the reset hasn't really come yet, and kennel may try
    // again (AGAIN_TRIES). The limit message in `lines`, the screen's last
    // rows, has to be under what kennel typed: a short turn after a
    // continue that worked ends with the old one still in view above it.
    pub fn came_back(&self, tab: u64, now: i64, lines: &[String]) -> bool {
        self.sent.get(&tab).is_some_and(|sent| {
            now - sent.at <= AGAIN_WITHIN
                && sent.again < AGAIN_TRIES
                && limit_after(lines, &sent.typed)
        })
    }

    // The limit came back: stopped again and armed, at the time the screen
    // or the account says.
    pub fn stalled_again(&mut self, tab: u64, resets_at: i64) {
        let sent = self.sent.remove(&tab);
        self.stalls.remove(&tab);
        self.stalled(tab, resets_at, true);
        if let Some(sent) = sent {
            let again = sent.again + 1;
            self.sent.insert(tab, Sent { again, ..sent });
        }
    }

    // `typed` went in: the stop is over, unless the limit comes back.
    pub fn continued(&mut self, tab: u64, now: i64, typed: &str) {
        self.stalls.remove(&tab);
        let again = self.sent.get(&tab).map_or(0, |sent| sent.again);
        let typed = typed.to_string();
        self.sent.insert(
            tab,
            Sent {
                at: now,
                again,
                typed,
            },
        );
    }

    // A due tab at `now`: held by its brake (until its window starts over,
    // when that is known), or else idle or not. Each way it either goes on
    // (the caller types and calls continued), or waits with a later time,
    // or is let go, so it never comes due again at once.
    pub fn look(&mut self, tab: u64, now: i64, held: Option<Option<i64>>, idle: bool) -> Look {
        if let Some(until) = held {
            let until = until.map_or(now + HELD_WAIT, |at| at + GRACE);
            return Look::Held {
                say: self.held(tab, until),
            };
        }
        if !idle {
            return Look::Busy {
                left: !self.busy(tab, now),
            };
        }
        Look::Go
    }

    // The brakes changed: each tab a brake held at its reset, and `holds`
    // no more, is due now. Returns whether any is.
    pub fn brakes_changed(&mut self, now: i64, holds: impl Fn(u64) -> bool) -> bool {
        let mut free = false;
        for tab in self.held_tabs() {
            if !holds(tab) {
                free |= self.let_go(tab, now);
            }
        }
        free
    }

    // A brake held the tab at its reset: it stays armed, and is looked at
    // again `until` then. Returns whether this is the first time, to say so.
    pub fn held(&mut self, tab: u64, until: i64) -> bool {
        let Some(stall) = self.stalls.get_mut(&tab) else {
            return false;
        };
        stall.due_at = until;
        stall.held = true;
        !std::mem::replace(&mut stall.told, true)
    }

    // The tabs a brake held, to look at again when the brakes change.
    pub fn held_tabs(&self) -> Vec<u64> {
        let mut held: Vec<u64> = (self.stalls.iter())
            .filter(|(_, s)| s.armed && s.held)
            .map(|(id, _)| *id)
            .collect();
        held.sort_unstable();
        held
    }

    // A held tab whose brake let go is due now, and held no more: once it
    // is found busy, its minute's wait (busy) is not cut short again.
    pub fn let_go(&mut self, tab: u64, now: i64) -> bool {
        let Some(stall) = self.stalls.get_mut(&tab) else {
            return false;
        };
        if !std::mem::replace(&mut stall.held, false) || stall.due_at <= now {
            return false;
        }
        stall.due_at = now;
        true
    }

    // The tab was busy at its reset: looked at again a little later, a few
    // times. Returns false once kennel gives up, and the stall is gone.
    pub fn busy(&mut self, tab: u64, now: i64) -> bool {
        let Some(stall) = self.stalls.get_mut(&tab) else {
            return false;
        };
        stall.busy += 1;
        if stall.busy > BUSY_TRIES {
            self.stalls.remove(&tab);
            return false;
        }
        stall.due_at = now + BUSY_WAIT;
        true
    }

    // The task went on in another tab: disarmed, and kept so (Stall).
    // Returns whether the tab was stalled at all.
    pub fn hand_on(&mut self, tab: u64) -> bool {
        match self.stalls.get_mut(&tab) {
            Some(stall) => {
                stall.armed = false;
                stall.handed_on = true;
                true
            }
            None => false,
        }
    }

    // Returns whether the tab was stalled at all.
    pub fn arm(&mut self, tab: u64, armed: bool) -> bool {
        match self.stalls.get_mut(&tab) {
            Some(stall) => {
                stall.armed = armed;
                true
            }
            None => false,
        }
    }

    // A message was queued for the tab: it goes in at the reset, so the
    // tab is armed, unless its task went on elsewhere (Stall). Returns
    // whether it was armed.
    pub fn queued(&mut self, tab: u64) -> bool {
        match self.stalls.get_mut(&tab) {
            Some(stall) if !stall.handed_on => {
                stall.armed = true;
                true
            }
            _ => false,
        }
    }

    // The setting was turned on: every tab already stopped gets it too,
    // but one whose task went on elsewhere.
    pub fn arm_all(&mut self) {
        for stall in self.stalls.values_mut().filter(|s| !s.handed_on) {
            stall.armed = true;
        }
    }

    // The tab works again: nothing to do, though the limit may come back
    // right after a continue (came_back).
    pub fn clear(&mut self, tab: u64) -> bool {
        self.stalls.remove(&tab).is_some()
    }

    // The tab is yours now, or slept or closed: forgotten altogether.
    pub fn forget(&mut self, tab: u64) -> bool {
        self.sent.remove(&tab);
        self.clear(tab)
    }

    // When the next armed tab is due, in unix seconds.
    pub fn next(&self) -> Option<i64> {
        self.stalls
            .values()
            .filter(|s| s.armed)
            .map(|s| s.due_at)
            .min()
    }

    // The armed tabs due at `now`. They stay on the list: continue_due
    // takes off the ones it continued (continued), and the others wait.
    pub fn due(&self, now: i64) -> Vec<u64> {
        let mut due: Vec<u64> = self
            .stalls
            .iter()
            .filter(|(_, s)| s.armed && s.due_at <= now)
            .map(|(id, _)| *id)
            .collect();
        due.sort_unstable();
        due
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Noon on a fixed day, in whatever zone the tests run in.
    fn noon() -> i64 {
        to_unix(2026, 10, 18, 12, 0).unwrap()
    }

    fn at(day: i32, hour: i32, minute: i32) -> Option<i64> {
        to_unix(2026, 10, day, hour, minute)
    }

    fn lines(text: &[&str]) -> Vec<String> {
        text.iter().map(|l| l.to_string()).collect()
    }

    // The zones named in these screens are not looked up, so the times
    // read in whatever zone the tests run in (the_named_zone_is_the_clock
    // looks them up).
    fn reset_time(text: &str, now: i64) -> Option<i64> {
        reset_time_in(text, now, |_| None)
    }

    fn read_screen(lines: &[String], now: i64) -> Seen {
        read_screen_in(lines, now, |_| None)
    }

    #[test]
    fn the_named_zone_is_the_clock() {
        let zones = |name: &str| match name {
            "America/New_York" => Zone::from_rule("EST5EDT,M3.2.0,M11.1.0"),
            "Asia/Calcutta" => Zone::from_rule("IST-5:30"),
            _ => None,
        };
        let utc = Zone::from_rule("UTC0").unwrap();
        let utc = |day, hour, minute| utc.to_unix(2026, 10, day, hour, minute);
        // Noon in New York is 16:00 UTC, whatever this machine's zone.
        let now = utc(18, 16, 0).unwrap();
        let read = |text: &str| reset_time_in(text, now, zones);
        assert_eq!(
            read("You've hit your session limit · resets 3:40pm (America/New_York)"),
            utc(18, 19, 40)
        );
        // Late evening in India: 2am there is tomorrow's.
        assert_eq!(
            read("You've hit your session limit · resets 2am (Asia/Calcutta)"),
            utc(18, 20, 30)
        );
        assert_eq!(
            read("You've hit your weekly limit · resets Oct 20, 2pm (America/New_York)"),
            utc(20, 18, 0)
        );
        // A zone that can't be looked up reads as local time.
        assert_eq!(
            read("resets 3:40pm (Mars/Olympus)"),
            reset_time_in("resets 3:40pm", now, |_| None)
        );
        // The wrapped row carries the zone too.
        let screen = lines(&[
            "  ⎿  You've hit your session limit · resets 3:40pm",
            "     (America/New_York)",
        ]);
        assert_eq!(
            read_screen_in(&screen, now, zones),
            Seen::Limit(utc(18, 19, 40))
        );
        assert_eq!(zone_name("resets 3pm (esc to cancel) (UTC)"), Some("UTC"));
        assert_eq!(zone_name("resets 3pm"), None);
    }

    #[test]
    fn claude_and_codex_times() {
        let now = noon();
        let read = |text: &str| reset_time(text, now);
        assert_eq!(
            read("You've hit your session limit · resets 3:40pm (Asia/Calcutta)"),
            at(18, 15, 40)
        );
        assert_eq!(
            read("You've hit your session limit · resets 3pm"),
            at(18, 15, 0)
        );
        let evening = to_unix(2026, 10, 18, 20, 0).unwrap();
        assert_eq!(
            reset_time("5-hour limit reached ∙ resets 12am", evening),
            at(19, 0, 0)
        );
        assert_eq!(
            read("You've hit your weekly limit · resets Oct 20, 2pm (Europe/Berlin)"),
            at(20, 14, 0)
        );
        assert_eq!(
            read("You've hit your usage limit. Upgrade to Plus or try again at 3:40 PM."),
            at(18, 15, 40)
        );
        assert_eq!(
            read("You've hit your usage limit. Try again at Oct 21st, 2026 9:05 AM."),
            at(21, 9, 5)
        );
        assert_eq!(read("Your limit will reset at 15:40."), at(18, 15, 40));
        // Earlier today is an old message, unless tomorrow is a few hours
        // off: "resets 2am" late in the evening.
        assert_eq!(read("resets 9am"), None);
        let late = to_unix(2026, 10, 18, 23, 0).unwrap();
        assert_eq!(reset_time("resets 2am", late), at(19, 2, 0));
        assert_eq!(read("resets soon"), None);
        assert_eq!(read("resets 13pm"), None);
        assert_eq!(read("nothing here"), None);
    }

    #[test]
    fn the_screen_says_stalled() {
        let now = noon();
        let screen = lines(&[
            "> refactor the parser",
            "",
            "  ⎿  You've hit your session limit · resets 3:40pm",
            "     (Asia/Calcutta)",
            "",
            "╭──────────────────────╮",
            "│ >                    │",
            "╰──────────────────────╯",
        ]);
        assert_eq!(read_screen(&screen, now), Seen::Limit(at(18, 15, 40)));
        // The time wrapped onto the next row.
        let wrapped = lines(&[
            "■ You've hit your usage limit. Upgrade or try",
            "again at 3:40 PM.",
        ]);
        assert_eq!(read_screen(&wrapped, now), Seen::Limit(at(18, 15, 40)));
        // An old message whose time has passed says when, not that.
        let old = lines(&["You've hit your usage limit. try again at Oct 17th, 2026 3:40 PM."]);
        assert_eq!(read_screen(&old, now), Seen::Limit(None));
        // So does one without a date: hit at 9, reset at 11:40, read at noon
        // after a short turn you started by hand.
        let stale = lines(&[
            "  ⎿  You've hit your session limit · resets 11:40am",
            "> continue",
            "  ⎿  done",
        ]);
        assert_eq!(read_screen(&stale, now), Seen::Limit(None));
    }

    #[test]
    fn other_screens_are_not_stalls() {
        let now = noon();
        let plain = lines(&["all tests pass", "> "]);
        assert_eq!(read_screen(&plain, now), Seen::Nothing);
        let near = lines(&["You're close to your session limit · resets 3pm"]);
        assert_eq!(read_screen(&near, now), Seen::Nothing);
        let context = lines(&["Context limit reached · /compact or /clear to continue"]);
        assert_eq!(read_screen(&context, now), Seen::Nothing);
        let waiting = lines(&[
            "You've hit your session limit · resets 3pm",
            "Wait here, then continue automatically at 3pm",
        ]);
        assert_eq!(read_screen(&waiting, now), Seen::WaitsItself);
        // Far up the screen it is from an earlier turn.
        let mut far = lines(&["You've hit your session limit · resets 3pm"]);
        far.extend((0..LINES).map(|i| format!("line {i}")));
        assert_eq!(read_screen(&far, now), Seen::Nothing);
    }

    #[test]
    fn labels_read_like_the_agents() {
        let now = noon();
        assert_eq!(clock_label(at(18, 15, 40).unwrap(), now), "3:40pm");
        assert_eq!(clock_label(at(18, 15, 0).unwrap(), now), "3pm");
        assert_eq!(clock_label(at(18, 0, 5).unwrap(), now), "12:05am");
        // Oct 20 2026 is a Tuesday.
        assert_eq!(clock_label(at(20, 14, 0).unwrap(), now), "Tue 2pm");
    }

    #[test]
    fn the_usage_limits_say_when_too() {
        use crate::usage::{Limit, Window};
        let limit = |name: &str, used: f64, resets_at: Option<i64>| Limit {
            name: name.into(),
            window: Window { used, resets_at },
        };
        let mut limits = Limits {
            limits: vec![
                limit("5 h", 100., Some(500)),
                limit("weekly", 40., Some(900)),
            ],
            as_of: 0,
            plan: None,
            stale: false,
        };
        assert_eq!(exhausted(&limits, 100), Some(500));
        // Both used up: the later one is when work can go on.
        limits.limits[1].window.used = 100.;
        assert_eq!(exhausted(&limits, 100), Some(900));
        // Past resets and windows with room say nothing.
        assert_eq!(exhausted(&limits, 1000), None);
        limits.limits = vec![limit("5 h", 80., Some(500)), limit("weekly", 100., None)];
        assert_eq!(exhausted(&limits, 100), None);
    }

    #[test]
    fn armed_tabs_come_due_once() {
        let mut stalls = Stalls::default();
        stalls.stalled(1, 100, false);
        stalls.stalled(2, 200, true);
        assert_eq!(stalls.next(), Some(200 + GRACE));
        assert!(stalls.arm(1, true));
        assert!(!stalls.arm(9, true));
        assert_eq!(stalls.next(), Some(100 + GRACE));
        assert!(stalls.due(100).is_empty());
        assert_eq!(stalls.due(100 + GRACE), [1]);
        stalls.continued(1, 100 + GRACE, CONTINUE);
        assert_eq!(stalls.due(1000), [2]);
        stalls.continued(2, 1000, CONTINUE);
        assert_eq!(stalls.next(), None);
        stalls.stalled(3, 100, false);
        assert!(stalls.due(1000).is_empty());
        assert!(stalls.clear(3));
        assert!(!stalls.clear(3));
        // Turning the setting on arms the tabs already stopped.
        stalls.stalled(4, 300, false);
        stalls.stalled(5, 400, false);
        stalls.arm_all();
        assert_eq!(stalls.next(), Some(300 + GRACE));
        assert_eq!(stalls.due(1000), [4, 5]);
    }

    #[test]
    fn a_due_tab_that_was_not_continued_stays_stopped() {
        let mut stalls = Stalls::default();
        stalls.stalled(1, 100, true);
        let due = 100 + GRACE;
        assert_eq!(stalls.due(due), [1]);
        // Looking does not take it off: the mark stays, and so does the
        // wait for the reset.
        assert!(stalls.get(1).is_some_and(|s| s.armed));
        assert_eq!(stalls.next(), Some(due));
        assert!(stalls.arm(1, true));
    }

    #[test]
    fn a_tab_held_by_its_brake_waits_and_is_told_once() {
        let mut stalls = Stalls::default();
        stalls.stalled(1, 100, true);
        let now = 100 + GRACE;
        assert!(stalls.held(1, 5000));
        assert!(stalls.due(now).is_empty());
        assert_eq!(stalls.next(), Some(5000));
        assert_eq!(stalls.held_tabs(), [1]);
        // Still held at that time: no second toast.
        assert!(!stalls.held(1, 9000));
        // The brake let go before then: due at once.
        assert!(stalls.let_go(1, 6000));
        assert!(!stalls.let_go(1, 6000));
        assert_eq!(stalls.due(6000), [1]);
        assert!(!stalls.held(9, 5000));
        assert!(!stalls.let_go(9, 0));
    }

    #[test]
    fn a_busy_tab_is_tried_a_few_more_times_then_left_be() {
        let mut stalls = Stalls::default();
        stalls.stalled(1, 100, true);
        let mut now = 100 + GRACE;
        for _ in 0..BUSY_TRIES {
            assert_eq!(stalls.due(now), [1]);
            assert!(stalls.busy(1, now));
            assert!(stalls.due(now).is_empty());
            assert_eq!(stalls.next(), Some(now + BUSY_WAIT));
            now += BUSY_WAIT;
        }
        assert_eq!(stalls.due(now), [1]);
        assert!(!stalls.busy(1, now));
        assert_eq!(stalls.get(1), None);
        assert!(!stalls.busy(1, now));
    }

    // claude's screen after kennel typed `typed` into a tab stopped at 9,
    // and the limit came straight back.
    fn back(typed: &str) -> Vec<String> {
        let typed = format!("> {typed}");
        lines(&[
            "  ⎿  You've hit your session limit · resets 11:40am",
            "",
            typed.as_str(),
            "  ⎿  You've hit your session limit · resets 12:40pm",
            "",
            "╭──────────────────────╮",
            "│ >                    │",
            "╰──────────────────────╯",
            "  ? for shortcuts",
        ])
    }

    #[test]
    fn the_limit_back_right_after_continue_stops_the_tab_again() {
        let mut stalls = Stalls::default();
        stalls.stalled(1, 100, false);
        assert!(stalls.arm(1, true));
        let now = 100 + GRACE;
        stalls.continued(1, now, CONTINUE);
        // Continue made it work: cleared, but kennel remembers it went in.
        assert!(!stalls.clear(1));
        assert!(stalls.came_back(1, now + 5, &back(CONTINUE)));
        assert!(!stalls.came_back(1, now + AGAIN_WITHIN + 1, &back(CONTINUE)));
        assert!(!stalls.came_back(2, now, &back(CONTINUE)));
        // It waits for the time the screen or the account says, armed
        // though the setting is off.
        stalls.stalled_again(1, now + 600);
        assert!(
            stalls
                .get(1)
                .is_some_and(|s| s.armed && s.resets_at == now + 600)
        );
        // A few times in a row, then it is a stop like any.
        let mut at = now + 600 + GRACE;
        stalls.continued(1, at, CONTINUE);
        assert!(stalls.came_back(1, at + 5, &back(CONTINUE)));
        stalls.stalled_again(1, at + 600);
        at += 600 + GRACE;
        stalls.continued(1, at, CONTINUE);
        assert!(stalls.came_back(1, at + 5, &back(CONTINUE)));
        stalls.stalled_again(1, at + 600);
        at += 600 + GRACE;
        stalls.continued(1, at, CONTINUE);
        assert!(!stalls.came_back(1, at + 5, &back(CONTINUE)));
        // A new stop, or the tab taken over, starts the count over.
        stalls.stalled(1, at + 900, true);
        stalls.continued(1, at + 900, CONTINUE);
        assert!(stalls.came_back(1, at + 905, &back(CONTINUE)));
        assert!(!stalls.forget(1));
        assert!(!stalls.came_back(1, at + 905, &back(CONTINUE)));
    }

    #[test]
    fn the_old_limit_still_in_view_after_a_short_turn_is_not_a_new_stop() {
        let mut stalls = Stalls::default();
        stalls.stalled(1, 100, false);
        let now = 100 + GRACE;
        stalls.continued(1, now, CONTINUE);
        // Continue worked, and the turn ended within the minute, with the
        // old limit message still in view above it.
        let done = lines(&[
            "  ⎿  You've hit your session limit · resets 11:40am",
            "",
            "> continue",
            "",
            "⏺ All tests pass. Done.",
            "",
            "╭──────────────────────╮",
            "│ >                    │",
            "╰──────────────────────╯",
            "  ? for shortcuts",
        ]);
        assert_eq!(read_screen(&done, noon()), Seen::Limit(None));
        assert!(!stalls.came_back(1, now + 30, &done));
        assert_eq!(stalls.get(1), None);
        assert_eq!(stalls.next(), None);
        // The same after a stop kennel had already come back to once.
        let mut twice = back(CONTINUE);
        twice.truncate(4);
        twice.extend(lines(&["> continue", "⏺ Done.", "│ >  │"]));
        assert!(!stalls.came_back(1, now + 30, &twice));
        // Not on screen at all: no telling, so not a stop.
        assert!(!stalls.came_back(1, now + 30, &lines(&["You've hit your session limit"])));
    }

    #[test]
    fn the_queued_message_is_what_is_looked_for_above_the_limit() {
        let mut stalls = Stalls::default();
        stalls.stalled(1, 100, true);
        let message = "Now also update the README\nand the changelog";
        stalls.continued(1, 100 + GRACE, message);
        let now = 100 + GRACE + 5;
        assert!(stalls.came_back(1, now, &back("Now also update the README")));
        assert!(!stalls.came_back(1, now, &back(CONTINUE)));
    }

    #[test]
    fn a_due_tab_is_held_busy_or_goes_on() {
        let mut stalls = Stalls::default();
        let now = 100 + GRACE;
        // Held with its window's end known: told once, looked at again
        // a little after it, still armed.
        stalls.stalled(1, 100, true);
        assert_eq!(
            stalls.look(1, now, Some(Some(5000)), true),
            Look::Held { say: true }
        );
        assert_eq!(stalls.next(), Some(5000 + GRACE));
        assert!(stalls.get(1).is_some_and(|s| s.armed));
        let later = 5000 + GRACE;
        assert_eq!(
            stalls.look(1, later, Some(None), true),
            Look::Held { say: false }
        );
        assert_eq!(stalls.next(), Some(later + HELD_WAIT));
        // A brake wins over busy, and once free and idle it goes on.
        let later = later + HELD_WAIT;
        assert_eq!(
            stalls.look(1, later, Some(None), false),
            Look::Held { say: false }
        );
        assert_eq!(stalls.look(1, later, None, true), Look::Go);
        // Busy: tried again, then left with a word.
        stalls.stalled(2, 100, true);
        for _ in 0..BUSY_TRIES {
            assert_eq!(stalls.look(2, now, None, false), Look::Busy { left: false });
        }
        assert_eq!(stalls.look(2, now, None, false), Look::Busy { left: true });
        assert_eq!(stalls.get(2), None);
    }

    #[test]
    fn a_tab_its_brake_lets_go_is_due_at_once() {
        let mut stalls = Stalls::default();
        stalls.stalled(1, 100, true);
        stalls.stalled(2, 100, true);
        stalls.stalled(3, 100, true);
        let now = 100 + GRACE;
        stalls.look(1, now, Some(Some(5000)), true);
        stalls.look(2, now, Some(Some(5000)), true);
        // Tab 3 was never held: the brakes say nothing about it.
        assert!(!stalls.brakes_changed(now + 60, |_| true));
        assert!(stalls.brakes_changed(now + 60, |tab| tab == 2));
        assert_eq!(stalls.due(now + 60), [1, 3]);
        // Already due: nothing more to do.
        assert!(!stalls.brakes_changed(now + 60, |tab| tab == 2));
    }

    #[test]
    fn a_busy_tab_its_brake_let_go_still_waits_a_minute_each_try() {
        let mut stalls = Stalls::default();
        stalls.stalled(1, 100, true);
        let start = 100 + GRACE;
        assert_eq!(
            stalls.look(1, start, Some(None), true),
            Look::Held { say: true }
        );
        assert!(stalls.brakes_changed(start + 1, |_| false));
        assert_eq!(stalls.held_tabs(), Vec::<u64>::new());
        // Usage is read every second while a tab works; none of those
        // reads may bring the busy tab due before its minute is up.
        let mut looks = 0;
        let mut now = start + 1;
        while stalls.get(1).is_some() {
            stalls.brakes_changed(now, |_| false);
            if stalls.due(now).contains(&1) {
                looks += 1;
                stalls.look(1, now, None, false);
            }
            now += 1;
        }
        assert_eq!(looks, usize::from(BUSY_TRIES) + 1);
        assert!(now - start >= i64::from(BUSY_TRIES) * BUSY_WAIT);
        // Held again later, the hold is not said a second time.
        stalls.stalled(2, 100, true);
        stalls.look(2, start, Some(None), true);
        stalls.brakes_changed(start + 1, |_| false);
        assert_eq!(
            stalls.look(2, start + 1, Some(None), true),
            Look::Held { say: false }
        );
    }

    #[test]
    fn a_tab_whose_task_went_on_elsewhere_is_not_armed_again_by_itself() {
        let mut stalls = Stalls::default();
        // Armed by the setting, then handed on: no longer due.
        stalls.stalled(1, 100, true);
        assert!(stalls.hand_on(1));
        assert!(!stalls.hand_on(9));
        assert_eq!(stalls.next(), None);
        assert!(stalls.due(1000).is_empty());
        // Neither the setting turned on, nor the same stop read again, nor
        // a message queued for it in the composer arms it.
        stalls.arm_all();
        stalls.stalled(1, 100, true);
        assert!(!stalls.queued(1));
        assert_eq!(stalls.next(), None);
        assert!(stalls.get(1).is_some_and(|s| s.handed_on && !s.armed));
        // A click on its mark still does.
        assert!(stalls.arm(1, true));
        assert_eq!(stalls.due(100 + GRACE), [1]);
        stalls.continued(1, 100 + GRACE, CONTINUE);
        // Once it worked again (cleared), a new stop is a stop like any.
        stalls.stalled(2, 100, true);
        assert!(stalls.hand_on(2));
        assert!(stalls.clear(2));
        stalls.stalled(2, 200, true);
        assert_eq!(stalls.next(), Some(200 + GRACE));
        // A message queued for a tab stopped like any arms it.
        stalls.stalled(3, 50, false);
        assert!(stalls.queued(3));
        assert!(!stalls.queued(9));
        assert_eq!(stalls.next(), Some(50 + GRACE));
    }
}
