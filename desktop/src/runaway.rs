//! Tabs that run away: a tab's programs using far more memory than the
//! limit in settings, or sitting at high CPU for minutes while nothing in
//! the tab is at work. Its row gets a quiet mark and kennel says so once,
//! with an offer to sleep it; it never stops anything on its own. The
//! figures are the meter's readings (ui/meter.rs), which it takes anyway,
//! so watching adds no timer. Nothing in here touches a window, so all of
//! it is tested on its own; ui/runaway.rs shows it.

use std::collections::HashMap;
use std::time::{Duration, Instant};

// A tab using this share of one core counts as hot...
pub const HOT: f64 = 0.8;
// ...and stays hot until it drops under this, so one quiet reading in a
// busy loop doesn't start the count over.
const COOL: f64 = 0.4;
// Hot this long while idle, it is running away.
pub const HOT_FOR: Duration = Duration::from_secs(5 * 60);
// Two readings closer than this say too little about CPU (a by-hand sleep
// of idle tabs reads right after the timer did).
const SHORTEST: Duration = Duration::from_secs(1);
// Back under this share of the limit, the memory mark goes.
const UNDER: f64 = 0.9;

// Why a tab is marked.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Flag {
    // Its programs use this many bytes, over the limit.
    Memory(u64),
    // It has used this share of one core, in percent, since `since`.
    Cpu { percent: u32, since: Instant },
}

// What one reading says of a running tab.
#[derive(Clone, Copy, Debug)]
pub struct Seen {
    pub tab: u64,
    pub pid: u32,
    pub bytes: Option<u64>,
    pub cpu: Option<Duration>,
    // No agent at work in it and nothing it started still running: the
    // tab's activity isn't working, and its process tree isn't busy. A
    // build or a server a command started is work, and is left alone.
    pub idle: bool,
}

// One tab's process, as watched so far. A tab woken since runs a new
// process and starts over.
struct Watch {
    pid: u32,
    // Its CPU time at the last reading, and when that was.
    cpu: Option<(Instant, Duration)>,
    // Since when it has been hot while idle.
    hot: Option<Instant>,
    // The last share of a core it used, for the mark.
    share: f64,
    flag: Option<Flag>,
    // Whether kennel has said so for this process. Once only, however
    // often the mark comes and goes.
    told: bool,
}

impl Watch {
    fn new(pid: u32) -> Watch {
        Watch {
            pid,
            cpu: None,
            hot: None,
            share: 0.,
            flag: None,
            told: false,
        }
    }

    fn read(&mut self, seen: &Seen, limit: u64, now: Instant) {
        self.read_cpu(seen, now);
        let over = |bytes: u64, by: f64| bytes as f64 > limit as f64 * by;
        let memory = match (seen.bytes, self.flag) {
            (Some(bytes), Some(Flag::Memory(_))) if over(bytes, UNDER) => Some(bytes),
            (Some(bytes), _) if over(bytes, 1.) => Some(bytes),
            _ => None,
        };
        let cpu = self
            .hot
            .filter(|since| now.saturating_duration_since(*since) >= HOT_FOR)
            .map(|since| Flag::Cpu {
                percent: (self.share * 100.).round() as u32,
                since,
            });
        self.flag = memory.map(Flag::Memory).or(cpu);
    }

    fn read_cpu(&mut self, seen: &Seen, now: Instant) {
        let Some(after) = seen.cpu else {
            self.cpu = None;
            self.hot = None;
            return;
        };
        let Some((then, before)) = self.cpu else {
            self.cpu = Some((now, after));
            return;
        };
        let wall = now.saturating_duration_since(then);
        if wall < SHORTEST {
            return;
        }
        self.cpu = Some((now, after));
        // A command that ended took its CPU time with it: this stretch
        // says nothing either way.
        if after < before {
            return;
        }
        self.share = (after - before).as_secs_f64() / wall.as_secs_f64();
        let warm = if self.hot.is_some() { COOL } else { HOT };
        if seen.idle && self.share >= warm {
            self.hot.get_or_insert(then);
        } else {
            self.hot = None;
        }
    }
}

#[derive(Default)]
pub struct Runaways {
    tabs: HashMap<u64, Watch>,
}

impl Runaways {
    // Takes a reading of every running tab, against the memory limit (None
    // is off: nothing is watched). Returns the tabs that just ran away and
    // haven't been told about for this process.
    pub fn read(&mut self, seen: &[Seen], limit: Option<u64>, now: Instant) -> Vec<(u64, Flag)> {
        let Some(limit) = limit else {
            self.tabs.clear();
            return Vec::new();
        };
        // Asleep or closed since, a tab is gone from the reading.
        self.tabs
            .retain(|tab, _| seen.iter().any(|s| s.tab == *tab));
        let mut news = Vec::new();
        for s in seen {
            let watch = self.tabs.entry(s.tab).or_insert_with(|| Watch::new(s.pid));
            if watch.pid != s.pid {
                *watch = Watch::new(s.pid);
            }
            watch.read(s, limit, now);
            if let Some(flag) = watch.flag
                && !watch.told
            {
                watch.told = true;
                news.push((s.tab, flag));
            }
        }
        news
    }

    pub fn flag(&self, tab: u64) -> Option<Flag> {
        self.tabs.get(&tab).and_then(|w| w.flag)
    }
}

// What a tab is up to, after "claude is" or the tab's name and "is", for
// the notification, the toast and the mark's tooltip. `size` writes bytes
// the way the rest of kennel does (procs::size).
pub fn describe(flag: Flag, limit: Option<u64>, size: impl Fn(u64) -> String) -> String {
    match flag {
        Flag::Memory(bytes) => match limit {
            Some(limit) => format!("using {}, over your {} limit", size(bytes), size(limit)),
            None => format!("using {}", size(bytes)),
        },
        Flag::Cpu { percent, .. } => {
            let minutes = HOT_FOR.as_secs() / 60;
            format!("at {percent}% CPU for {minutes} minutes while idle")
        }
    }
}

// The mark at the end of the row's second line.
pub fn mark(flag: Flag, size: impl Fn(u64) -> String) -> String {
    match flag {
        Flag::Memory(bytes) => size(bytes),
        Flag::Cpu { percent, .. } => format!("{percent}% CPU"),
    }
}

// The mark's tooltip: what it found, and that kennel leaves the rest to you.
pub fn explain(flag: Flag, limit: Option<u64>, size: impl Fn(u64) -> String) -> String {
    let what = describe(flag, limit, size);
    let mut chars = what.chars();
    let first = chars.next().map(|c| c.to_uppercase().collect::<String>());
    format!(
        "{}{}. It keeps running until you sleep it",
        first.unwrap_or_default(),
        chars.as_str()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const GB: u64 = 1024 * 1024 * 1024;
    const LIMIT: Option<u64> = Some(4 * GB);
    const MINUTE: Duration = Duration::from_secs(60);

    fn seen(bytes: u64, cpu: Duration, idle: bool) -> Seen {
        Seen {
            tab: 1,
            pid: 7,
            bytes: Some(bytes),
            cpu: Some(cpu),
            idle,
        }
    }

    // Readings a minute apart of a tab using `share` of a core the whole
    // time, from `start`, for `minutes`. Returns what each one told.
    fn run(
        r: &mut Runaways,
        start: Instant,
        share: f64,
        idle: bool,
        minutes: u32,
    ) -> Vec<Vec<(u64, Flag)>> {
        (0..=minutes)
            .map(|m| {
                let cpu = Duration::from_secs_f64(f64::from(m) * 60. * share);
                r.read(&[seen(GB, cpu, idle)], LIMIT, start + MINUTE * m)
            })
            .collect()
    }

    #[test]
    fn a_tab_over_the_limit_is_marked_and_told_once() {
        let mut r = Runaways::default();
        let now = Instant::now();
        let at = |s| now + Duration::from_secs(s);
        assert!(
            r.read(&[seen(GB, Duration::ZERO, true)], LIMIT, at(0))
                .is_empty()
        );
        assert_eq!(r.flag(1), None);
        let told = r.read(&[seen(5 * GB, Duration::ZERO, false)], LIMIT, at(5));
        assert_eq!(told, [(1, Flag::Memory(5 * GB))]);
        assert_eq!(r.flag(1), Some(Flag::Memory(5 * GB)));
        // Still over, and over again after dipping under: marked, not told.
        assert!(
            r.read(&[seen(6 * GB, Duration::ZERO, false)], LIMIT, at(10))
                .is_empty()
        );
        assert_eq!(r.flag(1), Some(Flag::Memory(6 * GB)));
        // Just under the limit keeps the mark; well under takes it off.
        assert!(
            r.read(&[seen(4 * GB - 1, Duration::ZERO, false)], LIMIT, at(15))
                .is_empty()
        );
        assert!(r.flag(1).is_some());
        r.read(&[seen(3 * GB, Duration::ZERO, false)], LIMIT, at(20));
        assert_eq!(r.flag(1), None);
        assert!(
            r.read(&[seen(5 * GB, Duration::ZERO, false)], LIMIT, at(25))
                .is_empty()
        );
        assert!(r.flag(1).is_some());
    }

    #[test]
    fn a_woken_tab_runs_a_new_process_and_may_be_told_again() {
        let mut r = Runaways::default();
        let now = Instant::now();
        assert_eq!(
            r.read(&[seen(5 * GB, Duration::ZERO, true)], LIMIT, now)
                .len(),
            1
        );
        // Slept: gone from the reading, and forgotten.
        r.read(&[], LIMIT, now + MINUTE);
        assert_eq!(r.flag(1), None);
        let woken = Seen {
            pid: 8,
            ..seen(5 * GB, Duration::ZERO, true)
        };
        assert_eq!(r.read(&[woken], LIMIT, now + 2 * MINUTE).len(), 1);
    }

    #[test]
    fn an_idle_tab_at_high_cpu_for_five_minutes_runs_away() {
        let mut r = Runaways::default();
        let start = Instant::now();
        let told = run(&mut r, start, 0.95, true, 6);
        // Hot from the first minute's reading on, so five minutes after
        // the first reading it is told, and only then.
        let at: Vec<usize> = told
            .iter()
            .enumerate()
            .filter(|(_, t)| !t.is_empty())
            .map(|(m, _)| m)
            .collect();
        assert_eq!(at, [5]);
        assert_eq!(
            told[5],
            [(
                1,
                Flag::Cpu {
                    percent: 95,
                    since: start
                }
            )]
        );
        assert!(matches!(r.flag(1), Some(Flag::Cpu { percent: 95, .. })));
    }

    #[test]
    fn an_agent_at_work_or_a_command_running_is_never_hot() {
        let mut r = Runaways::default();
        let told = run(&mut r, Instant::now(), 1.0, false, 20);
        assert!(told.iter().all(Vec::is_empty));
        assert_eq!(r.flag(1), None);
    }

    #[test]
    fn a_tab_that_cools_off_starts_the_count_over() {
        let mut r = Runaways::default();
        let start = Instant::now();
        let mut cpu = Duration::ZERO;
        let mut told = Vec::new();
        // Four hot minutes, one at 10%, then four hot again: never five in
        // a row.
        for (m, share) in [0.9, 0.9, 0.9, 0.9, 0.1, 0.9, 0.9, 0.9, 0.9]
            .into_iter()
            .enumerate()
        {
            cpu += Duration::from_secs_f64(60. * share);
            told.extend(r.read(
                &[seen(GB, cpu, true)],
                LIMIT,
                start + MINUTE * (m as u32 + 1),
            ));
        }
        assert!(told.is_empty(), "{told:?}");
        // Dipping to 50% while hot doesn't start it over.
        let mut r = Runaways::default();
        let mut cpu = Duration::ZERO;
        let mut told = Vec::new();
        for (m, share) in [0.0, 0.9, 0.5, 0.9, 0.5, 0.9, 0.9].into_iter().enumerate() {
            cpu += Duration::from_secs_f64(60. * share);
            told.extend(r.read(&[seen(GB, cpu, true)], LIMIT, start + MINUTE * m as u32));
        }
        assert_eq!(told.len(), 1, "{told:?}");
    }

    #[test]
    fn cpu_time_that_goes_down_or_readings_too_close_say_nothing() {
        let mut r = Runaways::default();
        let start = Instant::now();
        run(&mut r, start, 0.9, true, 3);
        // A command ended and took its time: no share, the count goes on.
        let lost = seen(GB, Duration::from_secs(10), true);
        assert!(r.read(&[lost], LIMIT, start + 4 * MINUTE).is_empty());
        // Half a second later, a by-hand reading changes nothing.
        let close = seen(GB, Duration::from_secs(40), true);
        r.read(
            &[close],
            LIMIT,
            start + 4 * MINUTE + Duration::from_millis(500),
        );
        let hot = seen(GB, Duration::from_secs(10 + 54), true);
        let told = r.read(&[hot], LIMIT, start + 5 * MINUTE);
        assert!(matches!(told[..], [(1, Flag::Cpu { .. })]), "{told:?}");
    }

    #[test]
    fn off_watches_nothing() {
        let mut r = Runaways::default();
        let now = Instant::now();
        assert!(
            r.read(&[seen(64 * GB, Duration::ZERO, true)], None, now)
                .is_empty()
        );
        assert_eq!(r.flag(1), None);
        // An unknown CPU time is never hot.
        let unknown = Seen {
            cpu: None,
            ..seen(GB, Duration::ZERO, true)
        };
        for m in 0..10 {
            assert!(r.read(&[unknown], LIMIT, now + MINUTE * m).is_empty());
        }
    }

    #[test]
    fn says_what_it_found() {
        let size = |b: u64| format!("{} GB", b / GB);
        let memory = Flag::Memory(6 * GB);
        assert_eq!(
            describe(memory, LIMIT, size),
            "using 6 GB, over your 4 GB limit"
        );
        assert_eq!(mark(memory, size), "6 GB");
        assert_eq!(
            explain(memory, LIMIT, size),
            "Using 6 GB, over your 4 GB limit. It keeps running until you sleep it"
        );
        let cpu = Flag::Cpu {
            percent: 97,
            since: Instant::now(),
        };
        assert_eq!(
            describe(cpu, LIMIT, size),
            "at 97% CPU for 5 minutes while idle"
        );
        assert_eq!(mark(cpu, size), "97% CPU");
    }
}
