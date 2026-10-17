// How long your tabs have waited on you or worked: the timers on the rows.
// Nothing in here touches a window, so all of it is tested on its own.

use std::time::{Duration, Instant, SystemTime};

use kennel::term::Activity;

const MINUTE: Duration = Duration::from_secs(60);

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
