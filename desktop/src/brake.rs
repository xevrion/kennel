// The brake on a tab: once its agent has used about so much of the
// account's 5-hour window, kennel stops it, first with the key the CLI takes
// as "stop" (esc, for claude and codex alike), then by putting the tab to
// sleep if the agent goes on working. The session stays on disk, so waking
// the tab resumes it. Its share comes from kennel::share, laid over the
// percentage the account reports. Nothing in here touches a window, so all
// of it is tested on its own; ui/brake.rs runs it.

use std::collections::HashMap;
use std::time::Duration;

// What the tab menu offers, in percent of the 5-hour window.
pub const CHOICES: [u8; 5] = [10, 20, 30, 50, 75];
// What the settings offer for while you're away.
pub const AWAY_CHOICES: [u8; 4] = [10, 25, 50, 75];
// How long an agent gets to stop after esc before its tab is put to sleep.
pub const STOP_WAIT: Duration = Duration::from_secs(4);
// The key that stops claude's and codex's turn.
pub const ESC: &[u8] = b"\x1b";

// Which brake tripped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    // The tab's own, from its menu.
    Tab,
    // The one for while you're away, from the settings.
    Away,
}

// The brake that holds a tab: the lower of its own and, while you're away,
// the away one.
pub fn limit(own: Option<u8>, away: Option<u8>, gone: bool) -> Option<(u8, Why)> {
    let away = away.filter(|_| gone).map(|l| (l, Why::Away));
    let own = own.map(|l| (l, Why::Tab));
    match (own, away) {
        (Some(o), Some(a)) => Some(if a.0 < o.0 { a } else { o }),
        (o, a) => o.or(a),
    }
}

// Whether a share (in percent) has reached the brake.
pub fn reached(share: Option<f64>, limit: Option<u8>) -> bool {
    matches!((share, limit), (Some(share), Some(limit)) if share >= f64::from(limit))
}

// You count as away after this long without a key or a click in kennel,
// or while the screen is locked, when kennel can tell.
pub fn away(idle: Duration, after: Duration, locked: Option<bool>) -> bool {
    locked == Some(true) || idle >= after
}

// A brake that tripped, until its window resets.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Trip {
    // When the window it tripped in starts over (unix seconds).
    pub resets_at: i64,
    // The tab's share then, and the brake it reached.
    pub share: f64,
    pub limit: u8,
    pub why: Why,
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
}

impl Brakes {
    // Whether the tab should be stopped now: at or over its brake, while
    // its agent works, or working again after it tripped in this window
    // unless you took it over. Records the trip when it should.
    pub fn check(
        &mut self,
        tab: u64,
        share: Option<f64>,
        limit: Option<(u8, Why)>,
        working: bool,
        resets_at: i64,
    ) -> Option<Stop> {
        if !working {
            return None;
        }
        if let Some(trip) = self.trips.get(&tab) {
            return (!trip.let_go).then_some(Stop::Again(*trip));
        }
        let (at, why) = limit?;
        if !reached(share, Some(at)) {
            return None;
        }
        let trip = Trip {
            resets_at,
            share: share?,
            limit: at,
            why,
            let_go: false,
        };
        self.trips.insert(tab, trip);
        Some(Stop::Trip(trip))
    }

    // Whether kennel keeps from typing into the tab (a queued message,
    // continue after a limit): it is over its brake, or tripped and not let
    // go.
    pub fn holds(&self, tab: u64, share: Option<f64>, limit: Option<(u8, Why)>) -> bool {
        match self.trips.get(&tab) {
            Some(trip) => !trip.let_go,
            None => reached(share, limit.map(|(l, _)| l)),
        }
    }

    pub fn get(&self, tab: u64) -> Option<&Trip> {
        self.trips.get(&tab)
    }

    // You typed into the tab or woke it: you took it over, so the brake lets
    // it go on until the window resets.
    pub fn let_go(&mut self, tab: u64) -> bool {
        match self.trips.get_mut(&tab) {
            Some(trip) if !trip.let_go => {
                trip.let_go = true;
                true
            }
            _ => false,
        }
    }

    // The brake was changed or the tab closed: it starts afresh.
    pub fn forget(&mut self, tab: u64) {
        self.trips.remove(&tab);
    }

    // Trips whose window has started over are done with.
    pub fn reset(&mut self, now: i64) {
        self.trips.retain(|_, trip| trip.resets_at > now);
    }
}

// What the notification and the inbox say: "Stopped at about 21% of your
// 5-hour window, its brake is 20%".
pub fn describe(trip: &Trip, slept: bool) -> String {
    let what = if slept { "Put to sleep" } else { "Stopped" };
    let brake = match trip.why {
        Why::Tab => format!("its brake is {}%", trip.limit),
        Why::Away => format!("the brake for while you're away is {}%", trip.limit),
    };
    format!(
        "{what} at about {}% of your 5-hour window, {brake}. Its session is kept",
        trip.share.floor()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_lower_brake_holds_and_the_away_one_only_while_away() {
        assert_eq!(limit(Some(20), Some(50), true), Some((20, Why::Tab)));
        assert_eq!(limit(Some(50), Some(25), true), Some((25, Why::Away)));
        assert_eq!(limit(Some(50), Some(25), false), Some((50, Why::Tab)));
        assert_eq!(limit(None, Some(25), true), Some((25, Why::Away)));
        assert_eq!(limit(None, Some(25), false), None);
        assert_eq!(limit(None, None, true), None);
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
        let at = Some((20, Why::Tab));
        // Under it, or with no share known, nothing happens.
        for share in [None, Some(0.), Some(12.5), Some(19.99)] {
            assert_eq!(brakes.check(1, share, at, true, 500), None);
            assert!(!brakes.holds(1, share, at));
        }
        // An idle tab over it is held, not stopped: there is nothing to stop.
        assert_eq!(brakes.check(1, Some(25.), at, false, 500), None);
        assert!(brakes.holds(1, Some(25.), at));
        let Some(Stop::Trip(trip)) = brakes.check(1, Some(20.), at, true, 500) else {
            panic!("no trip at 20%");
        };
        assert_eq!((trip.share, trip.limit, trip.why), (20., 20, Why::Tab));
        // Once per window: stopped, it is not tripped again.
        assert_eq!(brakes.check(1, Some(30.), at, false, 500), None);
        assert!(brakes.holds(1, Some(30.), at));
        // Other tabs have their own.
        assert_eq!(brakes.check(2, Some(15.), at, true, 500), None);
        assert!(brakes.check(2, Some(21.), at, true, 500).is_some());
        // No brake, no trip, however much it used.
        assert_eq!(brakes.check(3, Some(99.), None, true, 500), None);
    }

    #[test]
    fn taking_the_tab_over_lets_it_go_until_the_window_resets() {
        let mut brakes = Brakes::default();
        let at = Some((20, Why::Tab));
        assert!(!brakes.let_go(1));
        brakes.check(1, Some(22.), at, true, 500).unwrap();
        assert!(brakes.let_go(1));
        assert!(!brakes.let_go(1));
        assert!(!brakes.holds(1, Some(40.), at));
        assert_eq!(brakes.check(1, Some(40.), at, true, 500), None);
        assert_eq!(brakes.check(1, Some(40.), at, false, 500), None);
        // A new window, a new brake.
        brakes.reset(499);
        assert!(brakes.get(1).is_some());
        brakes.reset(500);
        assert!(brakes.get(1).is_none());
        assert!(brakes.check(1, Some(40.), at, true, 900).is_some());
        brakes.forget(1);
        assert!(brakes.get(1).is_none());
    }

    #[test]
    fn an_agent_that_starts_again_on_its_own_is_stopped_again() {
        let mut brakes = Brakes::default();
        let at = Some((20, Why::Tab));
        let first = brakes.check(1, Some(22.), at, true, 500);
        assert!(matches!(first, Some(Stop::Trip(_))));
        // Stopped, it is left alone.
        assert_eq!(brakes.check(1, Some(22.), at, false, 500), None);
        // A loop or a scheduled task sets it going again with nobody at
        // it: this time it goes to sleep.
        let again = brakes.check(1, Some(23.), at, true, 500);
        assert!(matches!(again, Some(Stop::Again(trip)) if trip.share == 22.));
        // Once you take it over, it runs.
        brakes.let_go(1);
        assert_eq!(brakes.check(1, Some(40.), at, true, 500), None);
    }

    #[test]
    fn what_a_trip_says() {
        let trip = Trip {
            resets_at: 0,
            share: 21.7,
            limit: 20,
            why: Why::Tab,
            let_go: false,
        };
        assert_eq!(
            describe(&trip, false),
            "Stopped at about 21% of your 5-hour window, its brake is 20%. Its session is kept"
        );
        let away = Trip {
            why: Why::Away,
            ..trip
        };
        assert_eq!(
            describe(&away, true),
            "Put to sleep at about 21% of your 5-hour window, the brake for while you're away is 20%. Its session is kept"
        );
    }
}
