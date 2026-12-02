// The brake on a tab: once its agent has used about so much of one of the
// account's windows, the 5-hour or the weekly one, kennel stops it, first with the key the CLI takes
// as "stop" (esc, for claude and codex alike), then by putting the tab to
// sleep if the agent goes on working. The session stays on disk, so waking
// the tab resumes it. Its share comes from kennel::share, laid over the
// percentage the account reports. Two more brakes, both off unless you turn
// them on, stop a tab the same way: the reserve, which keeps the end of the
// window for the tab you are in, and the loop stop, for an agent failing the
// same call over and over (kennel::calls). The forecast here says when the
// window runs out at the pace of the last quarter hour; it only shows, it
// stops nothing. Nothing in here touches a window, so all of it is tested on
// its own; ui/brake.rs runs it.

use std::collections::{HashMap, VecDeque};
use std::time::Duration;

use kennel::state::{Brake, BrakeWindow};

// What the tab menu offers, in percent of the window it picks.
pub const CHOICES: [u8; 5] = [10, 20, 30, 50, 75];
// What the settings offer for while you're away.
pub const AWAY_CHOICES: [u8; 4] = [10, 25, 50, 75];
// What the settings offer to keep for you, in percent of the 5-hour window.
pub const RESERVE_CHOICES: [u8; 3] = [10, 20, 30];
// A reserve larger than this would stop tabs in a window barely begun, so a
// hand-edited one is read as off (prefs.rs).
pub const RESERVE_MOST: u8 = 50;
// The same call failing in this many turns in a row is a loop. High, since
// a stop that was not needed costs a turn: a test that fails while the
// agent works on the fix has other calls between its runs.
pub const LOOP_CALLS: u32 = 8;
// How long an agent gets to stop after esc before its tab is put to sleep.
pub const STOP_WAIT: Duration = Duration::from_secs(4);
// The key that stops claude's and codex's turn.
pub const ESC: &[u8] = b"\x1b";
// The forecast goes by how the account's percentage grew over this last
// stretch, and says nothing until it has watched it grow this long: one
// report alone is no pace.
const PACE: i64 = 15 * 60;
const PACE_LEAST: i64 = 5 * 60;
// Nor until the percentage has grown this many points. Accounts often
// report whole percentages, so one point can be a tenth of a point that
// crossed a whole number; with three, the real growth is at least two.
const PACE_GREW_LEAST: f64 = 3.;
// Two reports whose resets are this close are the same window: the server
// and the cached figure don't always round the time alike.
const SAME_WINDOW: i64 = 60;
// The reserve reads as often as a brake only this close to it: reading
// every session file each second all day at 5% used would be waste.
pub const RESERVE_NEAR: f64 = 10.;

// Which brake tripped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    // The tab's own, from its menu.
    Tab,
    // The one for while you're away, from the settings.
    Away,
    // The end of the window you keep for yourself, from the settings.
    Reserve,
    // The same call failing over and over, from the settings.
    Loop,
}

// The windows a brake can go by: the ones kennel works a tab's share out
// in (ui/brake.rs). An account's other windows (a weekly one per model, a
// month) have no share to stop a tab at, so no brake is offered on them.
pub const WINDOWS: [BrakeWindow; 2] = [BrakeWindow::FiveHour, BrakeWindow::Weekly];

// "5-hour", "weekly": a window as the notes and the popover name it, after
// the usage popover's names for them.
pub fn window_name(window: BrakeWindow) -> &'static str {
    match window {
        BrakeWindow::FiveHour => "5-hour",
        BrakeWindow::Weekly => "weekly",
    }
}

// The same in the Title Case of a menu item: "5-Hour", "Weekly".
pub fn window_title(window: BrakeWindow) -> &'static str {
    match window {
        BrakeWindow::FiveHour => "5-Hour",
        BrakeWindow::Weekly => "Weekly",
    }
}

// "Brake at 20% · 5-hour": a tab's brake as the popover says it.
pub fn label(brake: Brake) -> String {
    format!("Brake at {}% · {}", brake.at, window_name(brake.window))
}

// "Brake at 20% · 5-Hour": the same as the tab's menu item.
pub fn menu_label(brake: Brake) -> String {
    format!("Brake at {}% · {}", brake.at, window_title(brake.window))
}

// Why a brake on `window` can't stop a tab whose account doesn't report it.
pub fn missing(window: BrakeWindow) -> String {
    format!("its account has no {} window", window_name(window))
}

// The brake that holds a tab: the lower of its own and, while you're away,
// the away one, which goes by the 5-hour window. On two windows, its own.
pub fn limit(own: Option<Brake>, away: Option<u8>, gone: bool) -> Option<(Brake, Why)> {
    let away = away
        .filter(|_| gone)
        .map(|l| (Brake::five_hour(l), Why::Away));
    let own = own.map(|b| (b, Why::Tab));
    match (own, away) {
        (Some(o), Some(a)) if a.0.window == o.0.window && a.0.at < o.0.at => Some(a),
        (Some(o), _) => Some(o),
        (None, a) => a,
    }
}

// Of the tab's own brake and the away one, the one it is at or over: the
// lower when it is over both.
pub fn over_brakes(own: Option<Hit>, away: Option<Hit>) -> Option<Hit> {
    match (own, away) {
        (Some(o), Some(a)) => Some(if a.limit < o.limit { a } else { o }),
        (o, a) => o.or(a),
    }
}

// Whether a share (in percent) has reached the brake.
pub fn reached(share: Option<f64>, limit: Option<u8>) -> bool {
    matches!((share, limit), (Some(share), Some(limit)) if share >= f64::from(limit))
}

// You count as away after this long without a key or a click on this
// computer, or while the screen is locked, when kennel can tell.
pub fn away(idle: Duration, after: Duration, locked: Option<bool>) -> bool {
    locked == Some(true) || idle >= after
}

// How long you have been idle: since your last key or click in kennel
// (`kennel`), or in any app (`system`, as the system said it `asked_ago`),
// whichever is sooner. Working in your editor keeps you here.
pub fn idle_for(kennel: Duration, system: Option<(Duration, Duration)>) -> Duration {
    match system {
        Some((idle, asked_ago)) => kennel.min(idle + asked_ago),
        None => kennel,
    }
}

// A brake a tab has run into.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    // What the brake goes by: the tab's share for its own brake and the
    // away one, the account's percentage for the reserve, and for a loop
    // how many turns in a row the call failed in.
    pub share: f64,
    // The brake: a share, the percentage kept, or LOOP_CALLS.
    pub limit: u8,
    pub why: Why,
    // A loop's run, so the same run is not stopped again once you took the
    // tab back from it.
    pub run: Option<u64>,
    // The window the share is of, which the trip lasts until it resets.
    // The reserve and the loop stop go by the 5-hour one.
    pub window: BrakeWindow,
}

// The tab's share of `window` at or over its own brake or the away one.
pub fn over_share(
    share: Option<f64>,
    limit: Option<(u8, Why)>,
    window: BrakeWindow,
) -> Option<Hit> {
    let (at, why) = limit?;
    let share = share.filter(|_| reached(share, Some(at)))?;
    Some(Hit {
        share,
        limit: at,
        why,
        run: None,
        window,
    })
}

// The account's 5-hour window into the part you keep: 80% used or more
// with 20% kept.
pub fn over_reserve(used: Option<f64>, reserve: Option<u8>) -> Option<Hit> {
    let keep = reserve.filter(|r| (1..=RESERVE_MOST).contains(r))?;
    let used = used.filter(|u| u.is_finite() && *u >= 100. - f64::from(keep))?;
    Some(Hit {
        share: used,
        limit: keep,
        why: Why::Reserve,
        run: None,
        window: BrakeWindow::FiveHour,
    })
}

// Whether the account is close enough to the reserve to read for it as
// often as for a brake.
pub fn near_reserve(used: Option<f64>, reserve: Option<u8>) -> bool {
    let Some(keep) = reserve.filter(|r| (1..=RESERVE_MOST).contains(r)) else {
        return false;
    };
    used.is_some_and(|u| u >= 100. - f64::from(keep) - RESERVE_NEAR)
}

// The tab you are in: the open one, while kennel has a window and you're
// not away. What holds a tab and what stops it both go by this, so the tab
// kennel leaves alone is the one it also types into for you.
pub fn yours(open: Option<u64>, window: bool, away: bool) -> Option<u64> {
    open.filter(|_| window && !away)
}

// The first brake a tab is at or over: its own or the away one, then the
// reserve, then a loop. The last two never hold or stop the tab you are in.
pub fn first_hit(
    own: Option<Hit>,
    reserve: Option<Hit>,
    looped: Option<Hit>,
    yours: bool,
) -> Option<Hit> {
    if yours {
        return own;
    }
    own.or(reserve).or(looped)
}

// A tab the reserve stopped that you then went to is not put to sleep
// under your eyes, unless its own brake is reached.
pub fn left_alone(yours: bool, trip: Option<&Trip>, hit: Option<Hit>) -> bool {
    yours && trip.is_some_and(|t| t.why == Why::Reserve && !gives_way(t, hit))
}

// The reserve never stands in for the tab's own brake or the away one:
// past either, that one stops the tab, even one you took back from the
// reserve.
fn gives_way(trip: &Trip, hit: Option<Hit>) -> bool {
    trip.why == Why::Reserve && hit.is_some_and(|h| matches!(h.why, Why::Tab | Why::Away))
}

// A run of the same failing call, once it is long enough to be a loop.
pub fn over_loop(run: Option<(u64, u32)>) -> Option<Hit> {
    let (run, calls) = run.filter(|(_, calls)| *calls >= LOOP_CALLS)?;
    Some(Hit {
        share: f64::from(calls),
        limit: LOOP_CALLS as u8,
        why: Why::Loop,
        run: Some(run),
        window: BrakeWindow::FiveHour,
    })
}

// A brake that tripped, until its window resets.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Trip {
    // When the window it tripped in starts over (unix seconds).
    pub resets_at: i64,
    // What it went by then, and the brake it reached (see Hit).
    pub share: f64,
    pub limit: u8,
    pub why: Why,
    pub run: Option<u64>,
    pub window: BrakeWindow,
    // You typed into the tab or woke it since: it goes on until the window
    // resets.
    pub let_go: bool,
}

// What the brake does to a working tab.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Stop {
    // It reached its brake: esc, then sleep if it goes on.
    Trip(Trip),
    // It was stopped in this window and went back to work with nobody at
    // it (a loop, a scheduled task, a background job finishing): sleep,
    // since esc only ends the turn it is in.
    Again(Trip),
}

#[derive(Default)]
pub struct Brakes {
    trips: HashMap<u64, Trip>,
    // The loop each tab was last taken back from, which is not stopped
    // again.
    taken: HashMap<u64, u64>,
}

impl Brakes {
    // Whether the tab should be stopped now: at or over a brake, while its
    // agent works, or working again after it tripped in this window unless
    // you took it over. Records the trip when it should.
    pub fn check(
        &mut self,
        tab: u64,
        hit: Option<Hit>,
        working: bool,
        resets_at: i64,
    ) -> Option<Stop> {
        if !working {
            return None;
        }
        let trip = self.trips.get(&tab).copied();
        if let Some(trip) = trip.filter(|t| !gives_way(t, hit)) {
            if trip.let_go {
                return None;
            }
            // A tab the loop stop stopped is put to sleep only if it loops
            // again: back at work otherwise, it may well be doing what it
            // should. Over another brake, that one trips. The run it was
            // stopped in reads as a loop until a read sees the esc that
            // ended it, so only a new run is looping again.
            let looping = hit.is_some_and(|h| h.why == Why::Loop && h.run != trip.run);
            if trip.why != Why::Loop || looping {
                return Some(Stop::Again(trip));
            }
            hit.filter(|h| h.run != trip.run)?;
        }
        let hit = self.unless_taken(tab, hit)?;
        let trip = Trip {
            resets_at,
            share: hit.share,
            limit: hit.limit,
            why: hit.why,
            run: hit.run,
            window: hit.window,
            let_go: false,
        };
        self.trips.insert(tab, trip);
        Some(Stop::Trip(trip))
    }

    fn unless_taken(&self, tab: u64, hit: Option<Hit>) -> Option<Hit> {
        let taken = self.taken.get(&tab).copied();
        hit.filter(|h| h.run.is_none() || h.run != taken)
    }

    // Whether kennel keeps from typing into the tab (a queued message,
    // continue after a limit): it is over a brake, or tripped in a window
    // that has yet to start over and not let go. A trip is only cleared
    // when the brakes are checked, which nothing does at rest, so the
    // continue armed for the very reset that ends it must not see it. The
    // reserve and the loop stop never hold the tab you are in, even one
    // they stopped in the background before you went to it. A loop holds a
    // tab only once it tripped: a run that ended in a text reply still
    // reads as a run until you type, and an idle tab that never tripped
    // would otherwise lose its queued message and its continue for nothing.
    pub fn holds(&self, tab: u64, hit: Option<Hit>, now: i64, yours: bool) -> bool {
        let trip = self.trips.get(&tab).filter(|t| t.resets_at > now);
        let trip = trip.filter(|t| !yours || matches!(t.why, Why::Tab | Why::Away));
        match trip.filter(|t| !gives_way(t, hit)) {
            Some(trip) => !trip.let_go,
            None => self
                .unless_taken(tab, hit)
                .is_some_and(|h| h.why != Why::Loop),
        }
    }

    // A brake in the settings was turned off or changed: the tabs it
    // stopped are free again, as if it had never tripped.
    pub fn release(&mut self, why: Why) {
        self.trips.retain(|_, trip| trip.why != why);
        if why == Why::Loop {
            self.taken.clear();
        }
    }

    pub fn get(&self, tab: u64) -> Option<&Trip> {
        self.trips.get(&tab)
    }

    // Whether a tab given esc stays up once STOP_WAIT is over: you took
    // it over, which lets its trip go or, for a loop, removes it, or the
    // brake was turned off in the settings, which removes it too.
    pub fn goes_on(&self, tab: u64) -> bool {
        self.trips.get(&tab).is_none_or(|t| t.let_go)
    }

    // You typed into the tab or woke it: you took it over, so the brake lets
    // it go on until the window resets. A loop is let go of for good, so the
    // tab's other brakes hold again; only that same run is not stopped
    // twice.
    pub fn let_go(&mut self, tab: u64) -> bool {
        let Some(trip) = self.trips.get_mut(&tab).filter(|t| !t.let_go) else {
            return false;
        };
        match (trip.why, trip.run) {
            (Why::Loop, Some(run)) => {
                self.trips.remove(&tab);
                self.taken.insert(tab, run);
            }
            _ => trip.let_go = true,
        }
        true
    }

    // The brake was changed or the tab closed: it starts afresh.
    pub fn forget(&mut self, tab: u64) {
        self.trips.remove(&tab);
        self.taken.remove(&tab);
    }

    // Trips whose window has started over are done with.
    pub fn reset(&mut self, now: i64) {
        self.trips.retain(|_, trip| trip.resets_at > now);
    }
}

// The account's 5-hour percentage as it was reported over the last PACE,
// for the forecast. It goes by the percentage alone, which counts use on
// every machine and on the web, so use kennel can't see never reads as
// this computer's pace.
#[derive(Default)]
pub struct Pace {
    // When each report was made (unix seconds), how full the window was,
    // and when it resets, oldest first.
    seen: VecDeque<(i64, f64, i64)>,
}

impl Pace {
    // A report, kept once: the same one is read again on every look.
    pub fn saw(&mut self, at: i64, used: f64, resets_at: i64) {
        if !used.is_finite() {
            return;
        }
        // A new window starts the pace over.
        if self
            .seen
            .back()
            .is_some_and(|&(_, _, r)| (r - resets_at).abs() > SAME_WINDOW)
        {
            self.seen.clear();
        }
        if self.seen.back().is_some_and(|&(last, _, _)| last >= at) {
            return;
        }
        self.seen.push_back((at, used, resets_at));
        while self
            .seen
            .front()
            .is_some_and(|&(first, _, _)| at - first > PACE)
        {
            self.seen.pop_front();
        }
    }

    // When the window fills at the pace it grew at over the reports kept,
    // or None when it lasts until it resets, or they span too little to
    // tell a pace by.
    pub fn runs_out(&self) -> Option<i64> {
        let &(first, before, _) = self.seen.front()?;
        let &(last, used, resets_at) = self.seen.back()?;
        let span = last - first;
        let grew = used - before;
        if span < PACE_LEAST || grew < PACE_GREW_LEAST || !(0. ..100.).contains(&used) {
            return None;
        }
        let out = last + ((100. - used) * span as f64 / grew).ceil() as i64;
        (out < resets_at).then_some(out)
    }
}

// What the notification and the inbox say: "Stopped at about 21% of your
// 5-hour window, its brake is 20%. Its session is kept."
pub fn describe(trip: &Trip, slept: bool) -> String {
    let what = if slept { "Put to sleep" } else { "Stopped" };
    let share = trip.share.floor();
    let window = window_name(trip.window);
    match trip.why {
        Why::Tab => format!(
            "{what} at about {share}% of your {window} window, its brake is {}%. Its session is kept.",
            trip.limit
        ),
        Why::Away => format!(
            "{what} at about {share}% of your {window} window, the brake for while you're away is {}%. Its session is kept.",
            trip.limit
        ),
        Why::Reserve => format!(
            "{what} with {share}% of your 5-hour window used, to keep the last {}% for you. Its session is kept.",
            trip.limit
        ),
        Why::Loop => {
            format!(
                "{what} after the same call failed {share} times in a row. Its session is kept."
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tab_brake(share: Option<f64>, at: u8) -> Option<Hit> {
        over_share(share, Some((at, Why::Tab)), BrakeWindow::FiveHour)
    }

    #[test]
    fn typing_in_another_app_keeps_you_here() {
        let min = |m: u64| Duration::from_secs(m * 60);
        let after = min(15);
        // 30 minutes in your editor, none in kennel: still here.
        let idle = idle_for(min(30), Some((Duration::from_secs(5), Duration::ZERO)));
        assert!(!away(idle, after, None));
        // The system's answer ages from when it was asked.
        let idle = idle_for(min(30), Some((min(10), min(6))));
        assert!(away(idle, after, None));
        // Where the system can't tell, only kennel's own keys count.
        assert!(away(idle_for(min(30), None), after, None));
        // A key in kennel since counts too.
        assert_eq!(idle_for(min(1), Some((min(20), min(0)))), min(1));
    }

    #[test]
    fn the_lower_brake_holds_and_the_away_one_only_while_away() {
        let five = |at| Some(Brake::five_hour(at));
        let at = |(b, why): (Brake, Why)| (b.at, why);
        assert_eq!(
            limit(five(20), Some(50), true).map(at),
            Some((20, Why::Tab))
        );
        assert_eq!(
            limit(five(50), Some(25), true).map(at),
            Some((25, Why::Away))
        );
        assert_eq!(
            limit(five(50), Some(25), false).map(at),
            Some((50, Why::Tab))
        );
        assert_eq!(limit(None, Some(25), true).map(at), Some((25, Why::Away)));
        assert_eq!(limit(None, Some(25), false), None);
        assert_eq!(limit(None, None, true), None);
        // A weekly brake and the away one go by different windows: the
        // tab's own is the one it has.
        let weekly = Brake {
            at: 50,
            window: BrakeWindow::Weekly,
        };
        assert_eq!(
            limit(Some(weekly), Some(25), true),
            Some((weekly, Why::Tab))
        );
    }

    // Over its own brake and the away one, the lower stops it; over one,
    // that one, whichever window each goes by.
    #[test]
    fn of_two_brakes_reached_the_lower_one_stops_the_tab() {
        let own = |share, at| over_share(Some(share), Some((at, Why::Tab)), BrakeWindow::Weekly);
        let away =
            |share, at| over_share(Some(share), Some((at, Why::Away)), BrakeWindow::FiveHour);
        let why = |hit: Option<Hit>| hit.map(|h| (h.why, h.window));
        assert_eq!(
            why(over_brakes(own(31., 30), away(26., 25))),
            Some((Why::Away, BrakeWindow::FiveHour))
        );
        assert_eq!(
            why(over_brakes(own(31., 30), away(10., 25))),
            Some((Why::Tab, BrakeWindow::Weekly))
        );
        assert_eq!(
            why(over_brakes(own(10., 30), away(26., 25))),
            Some((Why::Away, BrakeWindow::FiveHour))
        );
        assert_eq!(why(over_brakes(own(10., 30), away(10., 25))), None);
    }

    // A brake on the weekly window trips on the tab's share of the week,
    // and the trip lasts until the week starts over and says so.
    #[test]
    fn a_weekly_brake_trips_on_the_week_and_says_so() {
        let mut brakes = Brakes::default();
        let hit = |share| over_share(Some(share), Some((20, Why::Tab)), BrakeWindow::Weekly);
        assert_eq!(brakes.check(1, hit(19.), true, 7_000), None);
        let Some(Stop::Trip(trip)) = brakes.check(1, hit(21.4), true, 7_000) else {
            panic!("no trip at 21% of the week");
        };
        assert_eq!((trip.window, trip.resets_at), (BrakeWindow::Weekly, 7_000));
        assert_eq!(
            describe(&trip, false),
            "Stopped at about 21% of your weekly window, its brake is 20%. Its session is kept."
        );
        assert!(brakes.holds(1, hit(21.4), 6_999, false));
        brakes.reset(7_000);
        assert!(brakes.get(1).is_none());
    }

    #[test]
    fn away_is_a_long_quiet_or_a_locked_screen() {
        let after = Duration::from_secs(1800);
        assert!(!away(Duration::from_secs(60), after, None));
        assert!(!away(Duration::from_secs(60), after, Some(false)));
        assert!(away(Duration::from_secs(60), after, Some(true)));
        assert!(away(after, after, None));
    }

    #[test]
    fn a_brake_trips_once_at_its_share_and_never_below() {
        let mut brakes = Brakes::default();
        // Under it, or with no share known, nothing happens.
        for share in [None, Some(0.), Some(12.5), Some(19.99)] {
            assert_eq!(brakes.check(1, tab_brake(share, 20), true, 500), None);
            assert!(!brakes.holds(1, tab_brake(share, 20), 0, false));
        }
        // An idle tab over it is held, not stopped: there is nothing to stop.
        assert_eq!(brakes.check(1, tab_brake(Some(25.), 20), false, 500), None);
        assert!(brakes.holds(1, tab_brake(Some(25.), 20), 0, false));
        let Some(Stop::Trip(trip)) = brakes.check(1, tab_brake(Some(20.), 20), true, 500) else {
            panic!("no trip at 20%");
        };
        assert_eq!((trip.share, trip.limit, trip.why), (20., 20, Why::Tab));
        // Once per window: stopped, it is not tripped again.
        assert_eq!(brakes.check(1, tab_brake(Some(30.), 20), false, 500), None);
        assert!(brakes.holds(1, tab_brake(Some(30.), 20), 0, false));
        // Other tabs have their own.
        assert_eq!(brakes.check(2, tab_brake(Some(15.), 20), true, 500), None);
        assert!(
            brakes
                .check(2, tab_brake(Some(21.), 20), true, 500)
                .is_some()
        );
        // No brake, no trip, however much it used.
        assert_eq!(
            brakes.check(
                3,
                over_share(Some(99.), None, BrakeWindow::FiveHour),
                true,
                500
            ),
            None
        );
    }

    #[test]
    fn taking_the_tab_over_lets_it_go_until_the_window_resets() {
        let mut brakes = Brakes::default();
        let at = |share| tab_brake(Some(share), 20);
        assert!(!brakes.let_go(1));
        brakes.check(1, at(22.), true, 500).unwrap();
        assert!(brakes.let_go(1));
        assert!(!brakes.let_go(1));
        assert!(!brakes.holds(1, at(40.), 0, false));
        assert_eq!(brakes.check(1, at(40.), true, 500), None);
        assert_eq!(brakes.check(1, at(40.), false, 500), None);
        // A new window, a new brake.
        brakes.reset(499);
        assert!(brakes.get(1).is_some());
        brakes.reset(500);
        assert!(brakes.get(1).is_none());
        assert!(brakes.check(1, at(40.), true, 900).is_some());
        brakes.forget(1);
        assert!(brakes.get(1).is_none());
    }

    #[test]
    fn an_agent_that_starts_again_on_its_own_is_stopped_again() {
        let mut brakes = Brakes::default();
        let at = |share| tab_brake(Some(share), 20);
        let first = brakes.check(1, at(22.), true, 500);
        assert!(matches!(first, Some(Stop::Trip(_))));
        // Stopped, it is left alone.
        assert_eq!(brakes.check(1, at(22.), false, 500), None);
        // A loop or a scheduled task sets it going again with nobody at
        // it: this time it goes to sleep.
        let again = brakes.check(1, at(23.), true, 500);
        assert!(matches!(again, Some(Stop::Again(trip)) if trip.share == 22.));
        // Once you take it over, it runs.
        brakes.let_go(1);
        assert_eq!(brakes.check(1, at(40.), true, 500), None);
    }

    #[test]
    fn the_reserve_trips_once_the_window_reaches_what_you_keep() {
        // 20% kept: from 80% used.
        assert_eq!(over_reserve(Some(79.9), Some(20)), None);
        let hit = over_reserve(Some(80.), Some(20)).unwrap();
        assert_eq!((hit.share, hit.limit, hit.why), (80., 20, Why::Reserve));
        assert!(over_reserve(Some(100.), Some(10)).is_some());
        // Off, nothing known, or a reserve no kennel offers: never.
        assert_eq!(over_reserve(Some(99.), None), None);
        assert_eq!(over_reserve(None, Some(30)), None);
        assert_eq!(over_reserve(Some(f64::NAN), Some(30)), None);
        assert_eq!(over_reserve(Some(1.), Some(100)), None);
        assert_eq!(over_reserve(Some(60.), Some(0)), None);
        // It goes through the same stop, and holds the tab as a share does.
        let mut brakes = Brakes::default();
        let hit = over_reserve(Some(85.), Some(20));
        assert!(brakes.holds(4, hit, 0, false));
        let Some(Stop::Trip(trip)) = brakes.check(4, hit, true, 900) else {
            panic!("no trip at 85% with 20% kept");
        };
        assert_eq!(trip.why, Why::Reserve);
        assert!(matches!(
            brakes.check(4, hit, true, 900),
            Some(Stop::Again(_))
        ));
        // Taken over, it goes on until the window resets, like any brake.
        assert!(brakes.let_go(4));
        assert_eq!(brakes.check(4, hit, true, 900), None);
        assert!(!brakes.holds(4, hit, 0, false));
    }

    #[test]
    fn a_loop_trips_at_its_count_and_once_let_go_that_run_never_again() {
        assert_eq!(over_loop(None), None);
        assert_eq!(over_loop(Some((7, LOOP_CALLS - 1))), None);
        let hit = over_loop(Some((7, LOOP_CALLS))).unwrap();
        assert_eq!((hit.why, hit.run), (Why::Loop, Some(7)));
        let mut brakes = Brakes::default();
        // A tab that is not working is never stopped.
        assert_eq!(brakes.check(1, Some(hit), false, 900), None);
        assert!(matches!(
            brakes.check(1, Some(hit), true, 900),
            Some(Stop::Trip(_))
        ));
        // You typed into it: the run it was in is let go, and even as it
        // goes on failing that run is not stopped again.
        assert!(brakes.let_go(1));
        assert!(brakes.get(1).is_none());
        let longer = over_loop(Some((7, LOOP_CALLS + 3)));
        assert_eq!(brakes.check(1, longer, true, 900), None);
        assert!(!brakes.holds(1, longer, 0, false));
        // A new run is, and holds the tab once it tripped.
        let next = over_loop(Some((90, LOOP_CALLS)));
        assert!(!brakes.holds(1, next, 0, false));
        assert!(matches!(
            brakes.check(1, next, true, 900),
            Some(Stop::Trip(_))
        ));
        assert!(brakes.holds(1, next, 0, false));
        // And having let a loop go, its own brake still holds.
        brakes.let_go(1);
        let share = tab_brake(Some(30.), 20);
        assert!(matches!(
            brakes.check(1, share, true, 900),
            Some(Stop::Trip(t)) if t.why == Why::Tab
        ));
    }

    #[test]
    fn an_idle_tab_whose_transcript_ends_in_a_loop_is_not_held() {
        // Eight identical failures, then the agent gave up and went idle
        // between two reads, so the loop stop never tripped.
        let mut brakes = Brakes::default();
        let looped = over_loop(Some((5, LOOP_CALLS)));
        assert_eq!(brakes.check(2, looped, false, 900), None);
        // Its queued message and its continue still go.
        assert!(!brakes.holds(2, looped, 0, false));
        assert!(brakes.get(2).is_none());
        // Another brake it is over still holds it.
        let share = tab_brake(Some(30.), 20);
        assert!(brakes.holds(2, share, 0, false));
    }

    #[test]
    fn a_tab_the_loop_stop_stopped_sleeps_only_if_it_loops_again() {
        let mut brakes = Brakes::default();
        let looped = over_loop(Some((3, LOOP_CALLS)));
        brakes.check(1, looped, true, 900).unwrap();
        // Its esc ends the run; working again on something else, it is
        // left alone, and still held from what kennel would type for you.
        assert_eq!(brakes.check(1, None, true, 900), None);
        assert!(brakes.holds(1, None, 0, false));
        assert!(brakes.get(1).is_some());
        // Failing the same way again, it is put to sleep.
        let again = over_loop(Some((40, LOOP_CALLS)));
        assert!(matches!(
            brakes.check(1, again, true, 900),
            Some(Stop::Again(_))
        ));
        // Past its own brake meanwhile, that brake trips.
        let share = tab_brake(Some(25.), 20);
        assert!(matches!(
            brakes.check(1, share, true, 900),
            Some(Stop::Trip(t)) if t.why == Why::Tab
        ));
        // Any other brake that tripped sleeps a tab back at work, as before.
        assert!(matches!(
            brakes.check(1, None, true, 900),
            Some(Stop::Again(t)) if t.why == Why::Tab
        ));
    }

    #[test]
    fn the_forecast_says_when_the_window_runs_out_at_this_pace() {
        let resets_at = 5 * 3600;
        let mut pace = Pace::default();
        // 30% to 40% in the last 15 minutes: the other 60% go in 90.
        pace.saw(2700, 30., resets_at);
        assert_eq!(pace.runs_out(), None);
        pace.saw(3000, 33., resets_at);
        // Read again with nothing new: the same report counts once.
        pace.saw(3000, 33., resets_at);
        pace.saw(3600, 40., resets_at);
        assert_eq!(pace.runs_out(), Some(3600 + 90 * 60));
        // Reports older than 15 minutes leave the pace: from 33% at 3000
        // to 41% at 3900 is slower.
        pace.saw(3900, 41., resets_at);
        assert_eq!(pace.runs_out(), Some(3900 + 6638));
        // From 40% to 41% in the last 15 minutes lasts past the reset.
        pace.saw(4500, 41., resets_at);
        assert_eq!(pace.runs_out(), None);
    }

    #[test]
    fn use_kennel_cant_see_never_reads_as_this_computers_pace() {
        // Half the window went on the web an hour ago; since then it has
        // barely moved, however busy the tabs here look.
        let resets_at = 5 * 3600;
        let mut pace = Pace::default();
        for (at, used) in [(3600, 50.), (3900, 50.), (4200, 51.), (4500, 51.)] {
            pace.saw(at, used, resets_at);
        }
        assert_eq!(pace.runs_out(), None);
    }

    #[test]
    fn the_forecast_needs_five_minutes_of_reports_in_one_window() {
        let mut pace = Pace::default();
        pace.saw(1000, 10., 9000);
        pace.saw(1240, 20., 9000);
        assert_eq!(pace.runs_out(), None);
        // A new window starts over, even right after a fast stretch.
        pace.saw(1400, 30., 9000);
        assert!(pace.runs_out().is_some());
        pace.saw(1500, 2., 27000);
        assert_eq!(pace.runs_out(), None);
        // Full, or a figure that makes no sense.
        let mut full = Pace::default();
        full.saw(0, 90., 9000);
        full.saw(600, 100., 9000);
        assert_eq!(full.runs_out(), None);
        let mut odd = Pace::default();
        odd.saw(0, f64::NAN, 9000);
        odd.saw(600, 10., 9000);
        assert_eq!(odd.runs_out(), None);
    }

    #[test]
    fn whole_percentages_need_three_points_before_they_make_a_pace() {
        // 59.9% read as 59, then 60.0% as 60 five minutes on: one point
        // could be a tenth of one, so it says nothing.
        let resets_at = 4 * 3600;
        let mut pace = Pace::default();
        pace.saw(0, 59., resets_at);
        pace.saw(300, 60., resets_at);
        assert_eq!(pace.runs_out(), None);
        pace.saw(600, 61., resets_at);
        assert_eq!(pace.runs_out(), None);
        // Three whole points in 15 minutes is a pace: 12 an hour, so the
        // 38 left go in 190 minutes.
        pace.saw(900, 62., resets_at);
        assert_eq!(pace.runs_out(), Some(900 + 190 * 60));
    }

    #[test]
    fn a_reset_time_that_drifts_by_seconds_is_the_same_window() {
        let mut pace = Pace::default();
        pace.saw(0, 30., 9000);
        pace.saw(300, 35., 9001);
        pace.saw(600, 40., 8999);
        assert_eq!(pace.runs_out(), Some(600 + 3600));
        // Well apart, it is a new window and the pace starts over.
        pace.saw(700, 45., 9000 + 120);
        assert_eq!(pace.runs_out(), None);
    }

    #[test]
    fn the_reserve_reads_fast_only_near_what_you_keep() {
        assert!(!near_reserve(Some(5.), Some(20)));
        assert!(!near_reserve(Some(69.9), Some(20)));
        assert!(near_reserve(Some(70.), Some(20)));
        assert!(near_reserve(Some(95.), Some(20)));
        assert!(!near_reserve(None, Some(20)));
        assert!(!near_reserve(Some(95.), None));
        assert!(!near_reserve(Some(95.), Some(90)));
    }

    #[test]
    fn the_tab_you_are_in_is_the_open_one_while_you_are_at_kennel() {
        assert_eq!(yours(Some(3), true, false), Some(3));
        // Away, or with no window, the open tab is in the background too.
        assert_eq!(yours(Some(3), true, true), None);
        assert_eq!(yours(Some(3), false, false), None);
        assert_eq!(yours(None, true, false), None);
    }

    #[test]
    fn the_reserve_and_the_loop_stop_never_touch_the_tab_you_are_in() {
        let own = tab_brake(Some(25.), 20);
        let reserve = over_reserve(Some(85.), Some(20));
        let looped = over_loop(Some((5, LOOP_CALLS)));
        // Yours: only its own brake.
        assert_eq!(first_hit(None, reserve, looped, true), None);
        assert_eq!(first_hit(own, reserve, looped, true), own);
        // In the background: its own first, then the reserve, then a loop.
        assert_eq!(first_hit(own, reserve, looped, false), own);
        assert_eq!(first_hit(None, reserve, looped, false), reserve);
        assert_eq!(first_hit(None, None, looped, false), looped);
        // A tab the reserve stopped that you went to is left alone; one any
        // other brake stopped is not.
        let mut brakes = Brakes::default();
        brakes.check(1, reserve, true, 900).unwrap();
        assert!(left_alone(true, brakes.get(1), None));
        assert!(!left_alone(false, brakes.get(1), None));
        brakes.check(2, own, true, 900).unwrap();
        assert!(!left_alone(true, brakes.get(2), None));
        assert!(!left_alone(true, None, None));
        // Nor is it kept from what kennel types for you once you're in it,
        // while a tab its own brake stopped still is.
        assert!(brakes.holds(1, None, 0, false));
        assert!(!brakes.holds(1, None, 0, true));
        brakes.check(3, looped, true, 900).unwrap();
        assert!(brakes.holds(3, None, 0, false));
        assert!(!brakes.holds(3, None, 0, true));
        assert!(brakes.holds(2, None, 0, true));
        // Its own brake reached by what it knows now holds it too.
        assert!(brakes.holds(1, own, 0, true));
    }

    #[test]
    fn a_tab_taken_back_from_the_reserve_still_stops_at_its_own_brake_and_the_away_one() {
        let mut brakes = Brakes::default();
        let reserve = over_reserve(Some(85.), Some(20));
        let own = tab_brake(Some(60.), 30);
        let away = over_share(Some(30.), Some((25, Why::Away)), BrakeWindow::FiveHour);
        for tab in [1, 2] {
            brakes.check(tab, reserve, true, 900).unwrap();
            assert!(brakes.let_go(tab));
        }
        // The reserve itself stays let go.
        assert_eq!(brakes.check(1, reserve, true, 900), None);
        assert!(brakes.holds(1, own, 0, false));
        assert!(matches!(
            brakes.check(1, own, true, 900),
            Some(Stop::Trip(t)) if t.why == Why::Tab
        ));
        assert!(brakes.holds(2, away, 0, false));
        assert!(matches!(
            brakes.check(2, away, true, 900),
            Some(Stop::Trip(t)) if t.why == Why::Away
        ));
        // In the tab you are in, it is left alone only until its own brake.
        brakes.check(3, reserve, true, 900).unwrap();
        assert!(left_alone(true, brakes.get(3), None));
        assert!(!left_alone(true, brakes.get(3), own));
        assert!(matches!(
            brakes.check(3, own, true, 900),
            Some(Stop::Trip(t)) if t.why == Why::Tab
        ));
    }

    #[test]
    fn a_tab_typed_into_while_the_loop_stop_stops_it_is_not_put_to_sleep() {
        let mut brakes = Brakes::default();
        brakes
            .check(1, over_loop(Some((3, LOOP_CALLS))), true, 900)
            .unwrap();
        assert!(!brakes.goes_on(1));
        brakes.let_go(1);
        assert!(brakes.goes_on(1));
        // As for any other brake.
        brakes
            .check(2, tab_brake(Some(25.), 20), true, 900)
            .unwrap();
        assert!(!brakes.goes_on(2));
        brakes.let_go(2);
        assert!(brakes.goes_on(2));
    }

    #[test]
    fn a_tab_whose_brake_is_turned_off_while_it_stops_is_not_put_to_sleep() {
        let mut brakes = Brakes::default();
        brakes
            .check(1, over_reserve(Some(85.), Some(20)), true, 900)
            .unwrap();
        brakes
            .check(2, over_loop(Some((3, LOOP_CALLS))), true, 900)
            .unwrap();
        brakes.release(Why::Reserve);
        assert!(brakes.goes_on(1));
        assert!(!brakes.goes_on(2));
        brakes.release(Why::Loop);
        assert!(brakes.goes_on(2));
    }

    #[test]
    fn the_loop_a_tab_was_stopped_in_never_puts_it_to_sleep_once_it_works_again() {
        let mut brakes = Brakes::default();
        brakes
            .check(1, over_loop(Some((3, LOOP_CALLS))), true, 900)
            .unwrap();
        // Back at work before a read has seen the esc end that run, so the
        // loops kennel knows of still hold it.
        let stale = over_loop(Some((3, LOOP_CALLS)));
        assert_eq!(brakes.check(1, stale, true, 900), None);
        assert!(brakes.holds(1, stale, 0, false));
        assert_eq!(brakes.get(1).map(|t| t.why), Some(Why::Loop));
    }

    #[test]
    fn a_trip_from_a_window_that_started_over_holds_nothing() {
        // Nothing checks the brakes at rest, so the trip is still there when
        // the continue armed for that reset comes due.
        let mut brakes = Brakes::default();
        brakes
            .check(1, tab_brake(Some(22.), 20), true, 500)
            .unwrap();
        assert!(brakes.holds(1, None, 499, false));
        assert!(!brakes.holds(1, None, 500, false));
        // Over the brake by what it knows now, it still holds.
        assert!(brakes.holds(1, tab_brake(Some(22.), 20), 500, false));
    }

    #[test]
    fn turning_a_setting_off_frees_the_tabs_it_stopped() {
        let mut brakes = Brakes::default();
        brakes
            .check(1, over_reserve(Some(85.), Some(20)), true, 900)
            .unwrap();
        brakes
            .check(2, over_loop(Some((5, LOOP_CALLS))), true, 900)
            .unwrap();
        brakes
            .check(3, tab_brake(Some(25.), 20), true, 900)
            .unwrap();
        brakes.release(Why::Reserve);
        assert!(!brakes.holds(1, None, 0, false));
        assert_eq!(brakes.check(1, None, true, 900), None);
        assert!(brakes.holds(2, None, 0, false));
        brakes.release(Why::Loop);
        assert!(!brakes.holds(2, None, 0, false));
        // A tab's own brake is not a setting; it stays.
        assert!(brakes.holds(3, None, 0, false));
    }

    #[test]
    fn what_a_trip_says() {
        let trip = Trip {
            resets_at: 0,
            share: 21.7,
            limit: 20,
            why: Why::Tab,
            run: None,
            window: BrakeWindow::FiveHour,
            let_go: false,
        };
        assert_eq!(
            describe(&trip, false),
            "Stopped at about 21% of your 5-hour window, its brake is 20%. Its session is kept."
        );
        let away = Trip {
            why: Why::Away,
            ..trip
        };
        assert_eq!(
            describe(&away, true),
            "Put to sleep at about 21% of your 5-hour window, the brake for while you're away is 20%. Its session is kept."
        );
        let reserve = Trip {
            why: Why::Reserve,
            share: 81.2,
            ..trip
        };
        assert_eq!(
            describe(&reserve, false),
            "Stopped with 81% of your 5-hour window used, to keep the last 20% for you. Its session is kept."
        );
        let looped = Trip {
            why: Why::Loop,
            share: 8.,
            limit: 8,
            ..trip
        };
        assert_eq!(
            describe(&looped, true),
            "Put to sleep after the same call failed 8 times in a row. Its session is kept."
        );
    }
}
