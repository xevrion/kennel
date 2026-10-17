// The local wall clock, for tooltips like "waiting on you since 14:02".
//
// Platform note: this reads the time zone through POSIX localtime_r, so it
// belongs in the platform module once that lands; Windows needs its own.

use std::time::{SystemTime, UNIX_EPOCH};

const MONTHS: [&str; 12] = [
    "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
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
    let secs = libc::time_t::try_from(secs).ok()?;
    // SAFETY: localtime_r only writes the tm it is given, and both
    // pointers live for the call.
    let tm = unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        if libc::localtime_r(&secs, &mut tm).is_null() {
            return None;
        }
        tm
    };
    Some(Local {
        year: tm.tm_year,
        day_of_year: tm.tm_yday,
        month: usize::try_from(tm.tm_mon).ok()?.min(11),
        day: tm.tm_mday,
        hour: tm.tm_hour,
        minute: tm.tm_min,
    })
}

// "14:02" today, "oct 17 14:02" on another day.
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
