// The local wall clock, for tooltips like "waiting on you since 14:02".

use std::time::{SystemTime, UNIX_EPOCH};

use crate::platform;

pub const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

// The parts of a local time that are shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Local {
    year: i32,
    day_of_year: i32,
    month: usize,
    day: i32,
    hour: i32,
    minute: i32,
}

fn local(time: SystemTime) -> Option<Local> {
    let secs = time.duration_since(UNIX_EPOCH).ok()?.as_secs();
    let at = platform::time::local(i64::try_from(secs).ok()?)?;
    Some(Local {
        year: at.year,
        day_of_year: at.day_of_year,
        month: usize::try_from(at.month - 1).ok()?.min(11),
        day: at.day,
        hour: at.hour,
        minute: at.minute,
    })
}

// "14:02" today, "Oct 17 14:02" on another day.
pub fn clock(time: SystemTime, now: SystemTime) -> String {
    let Some(at) = local(time) else {
        return String::new();
    };
    let today = local(now).is_some_and(|n| (n.year, n.day_of_year) == (at.year, at.day_of_year));
    let hm = format!("{:02}:{:02}", at.hour, at.minute);
    if today {
        hm
    } else {
        format!("{} {} {hm}", MONTHS[at.month], at.day)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn today_shows_the_time_and_other_days_the_date_too() {
        let now = SystemTime::now();
        let shown = clock(now, now);
        assert_eq!(shown.len(), 5, "{shown}");
        assert_eq!(&shown[2..3], ":");
        let week_ago = clock(now - Duration::from_secs(7 * 86400), now);
        assert!(MONTHS.iter().any(|m| week_ago.starts_with(m)), "{week_ago}");
        // And ends in the time, as today's does.
        assert_eq!(week_ago.len() - 5, week_ago.rfind(' ').unwrap() + 1);
    }
}
