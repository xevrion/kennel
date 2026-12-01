//! Tabs that run away: a tab's programs using more memory than the limit in
//! settings, or averaging high CPU for minutes while nothing in the tab is
//! at work. Its row gets a quiet mark and kennel says so once, with an
//! offer to sleep it when nothing in it is at work; it never stops anything
//! on its own. The figures are the meter's readings (ui/meter.rs), which it
//! takes anyway, so watching adds no timer. Nothing in here touches a
//! window, so all of it is tested on its own; ui/runaway.rs shows it.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use kennel::term::Activity;

// A tab idle at this share of one core starts a hot stretch, and the
// stretch has to average at least this much to count...
pub const HOT: f64 = 0.8;
// ...and ends when one reading drops under this, so one quieter minute in
// a busy loop doesn't start the count over.
pub const COOL: f64 = 0.4;
// A hot stretch this long, measured from readings that both found the tab
// idle, is running away.
pub const HOT_FOR: Duration = Duration::from_secs(5 * 60);
// Two readings closer than this say too little about CPU (a by-hand sleep
// of idle tabs reads right after the timer did).
const SHORTEST: Duration = Duration::from_secs(1);
// Two readings further apart than this, twice the hidden window's minute
// (ui/meter.rs HIDDEN_EVERY), left the time between unwatched: a hidden
// kennel that stopped reading may have missed a whole turn at work.
const LONGEST: Duration = Duration::from_secs(2 * 60);
// Back under this share of the limit, the memory mark goes.
const UNDER: f64 = 0.9;
// With the window hidden, kennel reads for this warning only while a tab
// not told about yet came this close to the memory limit at the last
// reading (or was warm: idle at COOL or more).
const NEAR: f64 = 0.5;

// Why a tab is marked.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Flag {
    // Its programs use this many bytes, over the limit.
    Memory(u64),
    // It has averaged this share of one core, in percent, over the last
    // `minutes` minutes of readings that found it idle.
    Cpu { percent: u32, minutes: u32 },
}

// Whether a tab counts as idle for the CPU rule: its agent is idle, not
// working or waiting on you, and its process tree is known not to be busy
// (no job its shell runs or stopped, no command its agent started). A
// build or a server is work and is left alone, and so is a tree kennel
// can't tell about, as on Windows for a tab without a job object.
pub fn idle(activity: Activity, busy: Option<bool>) -> bool {
    activity == Activity::Idle && busy == Some(false)
}

// What the tab is doing, said after what it uses ("Claude is using 5 GB
// while at work"): nothing when it is idle, or when kennel can't tell.
pub fn doing(activity: Activity, busy: Option<bool>) -> Option<&'static str> {
    match (activity, busy) {
        (Activity::Blocked, _) => Some("while waiting on you"),
        (Activity::Working, _) | (_, Some(true)) => Some("while at work"),
        _ => None,
    }
}

// The tab "Sleep It" is about, when it is offered (right after a reading)
// and again when it is clicked (after a reading of its own, ui/runaway.rs).
#[derive(Clone, Copy, Debug)]
pub struct Now {
    pub activity: Activity,
    // From that reading of its process tree; None when it couldn't be read.
    pub busy: Option<bool>,
    // The pid of the program it runs now; None when it is asleep or exited.
    pub running: Option<u32>,
    // Since it last printed, changed status or you left it, whichever came
    // last (app.rs Idle).
    pub quiet: Duration,
    pub resumable: bool,
    pub armed: bool,
}

// What "Sleep It" for run `ran` of the tab's program does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Verdict {
    Sleep,
    // Something keeps it awake, said after the tab's name.
    Kept(&'static str),
    // It runs another program now (woken since), or none: nothing to say.
    Gone,
}

// Whether "Sleep It", offered for run `ran` of the tab's program, sleeps
// it, by the same rules idle tabs are slept by (app.rs Idle::may_sleep): an
// agent at work or waiting on you, a command running, a tree that couldn't
// be read, a tab that printed less than `quiet_for` ago (an agent that
// reports no status may be at work, as sleeping idle tabs by hand finds), a
// tab armed to continue when its usage limit resets, which asleep it would
// miss, or a codex tab that hasn't found its session yet (waking it would
// resume your last one) keeps it awake. kennel never sleeps on a guess.
pub fn sleep_it(ran: u32, now: Now, quiet_for: Duration) -> Verdict {
    if now.running != Some(ran) {
        return Verdict::Gone;
    }
    let kept = if now.activity == Activity::Blocked {
        Some("is waiting on you")
    } else if now.activity == Activity::Working || now.busy == Some(true) {
        Some("is at work")
    } else if now.busy.is_none() {
        Some("may be at work")
    } else if now.quiet < quiet_for {
        Some("printed just now")
    } else if now.armed {
        Some("is set to continue when its limit resets")
    } else if !now.resumable {
        Some("hasn't found its session yet")
    } else {
        None
    };
    kept.map_or(Verdict::Sleep, Verdict::Kept)
}

// What one reading says of a running tab.
#[derive(Clone, Copy, Debug)]
pub struct Seen {
    pub tab: u64,
    pub pid: u32,
    pub bytes: Option<u64>,
    pub cpu: Option<Duration>,
    // By `idle` above.
    pub idle: bool,
}

// A stretch of readings that found the tab idle and hot: how long they
// cover and how much CPU time it used in them.
#[derive(Clone, Copy)]
struct Hot {
    counted: Duration,
    used: Duration,
}

// One tab's process, as watched so far. A tab woken since runs a new
// process and starts over.
struct Watch {
    pid: u32,
    // Its CPU time at the last reading, and when that was.
    cpu: Option<(Instant, Duration)>,
    hot: Option<Hot>,
    // Whether the last reading found it idle at COOL or more, and its last
    // memory figure.
    warm: bool,
    bytes: Option<u64>,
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
            warm: false,
            bytes: None,
            flag: None,
            told: false,
        }
    }

    fn read(&mut self, seen: &Seen, limit: u64, now: Instant) {
        self.read_cpu(seen, now);
        self.bytes = seen.bytes;
        let over = |bytes: u64, by: f64| bytes as f64 > limit as f64 * by;
        let memory = match (seen.bytes, self.flag) {
            (Some(bytes), Some(Flag::Memory(_))) if over(bytes, UNDER) => Some(bytes),
            (Some(bytes), _) if over(bytes, 1.) => Some(bytes),
            _ => None,
        };
        let cpu = self
            .hot
            .filter(|hot| hot.counted >= HOT_FOR)
            .map(|hot| (hot.used.as_secs_f64() / hot.counted.as_secs_f64(), hot))
            .filter(|(average, _)| *average >= HOT)
            .map(|(average, hot)| Flag::Cpu {
                percent: (average * 100.).round() as u32,
                minutes: (hot.counted.as_secs() / 60) as u32,
            });
        self.flag = memory.map(Flag::Memory).or(cpu);
    }

    fn read_cpu(&mut self, seen: &Seen, now: Instant) {
        let Some(after) = seen.cpu else {
            self.cpu = None;
            self.hot = None;
            self.warm = false;
            return;
        };
        let Some((then, before)) = self.cpu else {
            self.cpu = Some((now, after));
            return;
        };
        let wall = now.saturating_duration_since(then);
        // A reading too close to the last, or one where a command that
        // ended took its CPU time with it, says nothing about how hard the
        // tab worked, but one that found it at work still ends the stretch.
        if wall < SHORTEST {
            self.cool_unless_idle(seen);
            return;
        }
        self.cpu = Some((now, after));
        // Nobody looked at whether it was idle in that gap, so the stretch
        // starts over from the next reading.
        if wall > LONGEST {
            self.hot = None;
            self.warm = false;
            return;
        }
        if after < before {
            self.cool_unless_idle(seen);
            return;
        }
        let used = after - before;
        let share = used.as_secs_f64() / wall.as_secs_f64();
        // Only an idle tab can run away on CPU, so a turn or a build at any
        // share keeps no readings going while the window is hidden.
        self.warm = seen.idle && share >= COOL;
        let enough = if self.hot.is_some() { COOL } else { HOT };
        if !(seen.idle && share >= enough) {
            self.hot = None;
            return;
        }
        match &mut self.hot {
            // The stretch starts at this reading: the one before it never
            // looked at whether the tab was idle, so the minute between
            // them isn't counted.
            None => {
                self.hot = Some(Hot {
                    counted: Duration::ZERO,
                    used: Duration::ZERO,
                })
            }
            Some(hot) => {
                hot.counted += wall;
                hot.used += used;
            }
        }
    }

    fn cool_unless_idle(&mut self, seen: &Seen) {
        if !seen.idle {
            self.hot = None;
            self.warm = false;
        }
    }

    // Close enough to a limit to keep reading while the window is hidden.
    // Once told, nothing more is said for this process, and showing the
    // window reads at once anyway, so it needs no more readings.
    fn near(&self, limit: u64) -> bool {
        !self.told
            && (self.warm
                || self
                    .bytes
                    .is_some_and(|bytes| bytes as f64 >= limit as f64 * NEAR))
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

    // The limit changed in settings. Off, every mark goes at once rather
    // than at the next reading.
    pub fn limit_changed(&mut self, limit: Option<u64>) {
        if limit.is_none() {
            self.tabs.clear();
        }
    }

    // Whether the warning needs readings while the window is hidden: some
    // tab not told about yet was idle at 40% of a core or more, or at least
    // half way to the memory limit, at the last one. Otherwise a hidden
    // kennel reads nothing for it.
    pub fn near(&self, limit: Option<u64>) -> bool {
        limit.is_some_and(|limit| self.tabs.values().any(|w| w.near(limit)))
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
        Flag::Cpu { percent, minutes } => {
            format!("averaging {percent}% CPU over the last {minutes} minutes while idle")
        }
    }
}

// Whether the mark stands in for the row's memory figure, which then
// isn't shown twice.
pub fn replaces_figure(flag: Flag) -> bool {
    matches!(flag, Flag::Memory(_))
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
        "{}{}. It keeps running until you sleep it.",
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

    // Readings a minute apart from `start`, the tab using each share of a
    // core in turn. Returns what was told, with the minute of the reading.
    fn shares(r: &mut Runaways, start: Instant, shares: &[f64]) -> Vec<(u32, Flag)> {
        let mut cpu = Duration::ZERO;
        let mut told = Vec::new();
        for (m, share) in shares.iter().enumerate() {
            let m = m as u32;
            if m > 0 {
                cpu += Duration::from_secs_f64(60. * share);
            }
            for (_, flag) in r.read(&[seen(GB, cpu, true)], LIMIT, start + MINUTE * m) {
                told.push((m, flag));
            }
        }
        told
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
    fn an_idle_tab_averaging_high_cpu_for_five_minutes_runs_away() {
        let mut r = Runaways::default();
        let start = Instant::now();
        let told = run(&mut r, start, 0.95, true, 8);
        // Hot from the first minute's reading, which starts the count: the
        // minute before it was never checked for idle. Five counted minutes
        // later it is told, and only then.
        let at: Vec<usize> = told
            .iter()
            .enumerate()
            .filter(|(_, t)| !t.is_empty())
            .map(|(m, _)| m)
            .collect();
        assert_eq!(at, [6]);
        assert_eq!(
            told[6],
            [(
                1,
                Flag::Cpu {
                    percent: 95,
                    minutes: 5
                }
            )]
        );
        assert_eq!(
            r.flag(1),
            Some(Flag::Cpu {
                percent: 95,
                minutes: 7
            })
        );
    }

    #[test]
    fn an_agent_at_work_or_a_command_running_is_never_hot() {
        let mut r = Runaways::default();
        let told = run(&mut r, Instant::now(), 1.0, false, 20);
        assert!(told.iter().all(Vec::is_empty));
        assert_eq!(r.flag(1), None);
    }

    #[test]
    fn idle_needs_an_idle_agent_and_a_tree_known_not_busy() {
        use Activity::*;
        assert!(idle(Idle, Some(false)));
        // An agent mid-turn or waiting on you (a permission prompt), a
        // build or server running, or a tree kennel can't tell about
        // (Windows without a job object) is never idle.
        assert!(!idle(Working, Some(false)));
        assert!(!idle(Blocked, Some(false)));
        assert!(!idle(Idle, Some(true)));
        assert!(!idle(Idle, None));
        assert!(!idle(Working, Some(true)));
    }

    #[test]
    fn says_at_work_only_when_it_knows() {
        use Activity::*;
        assert_eq!(doing(Idle, Some(false)), None);
        // Windows without a job object: kennel can't tell, so says nothing.
        assert_eq!(doing(Idle, None), None);
        assert_eq!(doing(Idle, Some(true)), Some("while at work"));
        assert_eq!(doing(Working, None), Some("while at work"));
        assert_eq!(doing(Blocked, Some(false)), Some("while waiting on you"));
        assert_eq!(doing(Blocked, Some(true)), Some("while waiting on you"));
    }

    const QUIET_FOR: Duration = Duration::from_secs(10);

    // Run 7 of an idle tab with its session, quiet for a minute.
    fn now() -> Now {
        Now {
            activity: Activity::Idle,
            busy: Some(false),
            running: Some(7),
            quiet: MINUTE,
            resumable: true,
            armed: false,
        }
    }

    fn kept(now: Now) -> Verdict {
        sleep_it(7, now, QUIET_FOR)
    }

    #[test]
    fn sleep_it_follows_the_idle_sleep_rules() {
        use Activity::*;
        assert_eq!(kept(now()), Verdict::Sleep);
        let at = |activity, busy| Now {
            activity,
            busy,
            ..now()
        };
        assert_eq!(
            kept(at(Blocked, Some(false))),
            Verdict::Kept("is waiting on you")
        );
        assert_eq!(kept(at(Working, Some(false))), Verdict::Kept("is at work"));
        assert_eq!(kept(at(Idle, Some(true))), Verdict::Kept("is at work"));
        // A tree kennel couldn't read is never slept on a guess.
        assert_eq!(kept(at(Idle, None)), Verdict::Kept("may be at work"));
        // A new codex tab without its session id: waking would resume
        // your last session, not its own.
        let unfound = Now {
            resumable: false,
            ..now()
        };
        assert_eq!(kept(unfound), Verdict::Kept("hasn't found its session yet"));
        // Armed to type continue at its limit's reset, which asleep it
        // would miss.
        let armed = Now {
            armed: true,
            ..now()
        };
        assert_eq!(
            kept(armed),
            Verdict::Kept("is set to continue when its limit resets")
        );
    }

    #[test]
    fn sleep_it_leaves_a_tab_that_printed_just_now() {
        // A command started since the toast came up, in a tab whose agent
        // reports no status: it printed, so it may be at work.
        let printing = Now {
            quiet: Duration::from_secs(3),
            ..now()
        };
        assert_eq!(kept(printing), Verdict::Kept("printed just now"));
        let quiet = Now {
            quiet: QUIET_FOR,
            ..now()
        };
        assert_eq!(kept(quiet), Verdict::Sleep);
    }

    #[test]
    fn sleep_it_applies_only_to_the_same_run() {
        // Slept and woken since, or asleep now: nothing is said, even when
        // the new run is at work.
        let woken = Now {
            running: Some(8),
            ..now()
        };
        assert_eq!(kept(woken), Verdict::Gone);
        let working = Now {
            running: Some(8),
            activity: Activity::Working,
            ..now()
        };
        assert_eq!(kept(working), Verdict::Gone);
        let asleep = Now {
            running: None,
            ..now()
        };
        assert_eq!(kept(asleep), Verdict::Gone);
    }

    #[test]
    fn a_tab_that_cools_off_starts_the_count_over() {
        let start = Instant::now();
        // Hot, one minute at 10%, hot again: never five counted minutes.
        let told = shares(
            &mut Runaways::default(),
            start,
            &[0.0, 0.9, 0.9, 0.9, 0.9, 0.1, 0.9, 0.9, 0.9, 0.9],
        );
        assert!(told.is_empty(), "{told:?}");
        // Dipping to 50% doesn't end the stretch, but the stretch has to
        // average 80%: a tab around 70% is never told.
        let told = shares(
            &mut Runaways::default(),
            start,
            &[0.0, 0.9, 0.5, 0.9, 0.5, 0.9, 0.5],
        );
        assert!(told.is_empty(), "{told:?}");
        let told = shares(
            &mut Runaways::default(),
            start,
            &[0.0, 1.0, 0.5, 1.0, 1.0, 1.0, 1.0],
        );
        assert_eq!(
            told,
            [(
                6,
                Flag::Cpu {
                    percent: 90,
                    minutes: 5
                }
            )]
        );
    }

    #[test]
    fn cpu_time_that_goes_down_or_readings_too_close_say_nothing() {
        let mut r = Runaways::default();
        let start = Instant::now();
        // Hot from minute 1; minutes 2 and 3 counted.
        run(&mut r, start, 0.9, true, 3);
        // A command ended and took its time: that minute isn't counted,
        // and the stretch goes on.
        let lost = seen(GB, Duration::from_secs(10), true);
        assert!(r.read(&[lost], LIMIT, start + 4 * MINUTE).is_empty());
        // Half a second later, a by-hand reading changes nothing: read as
        // a stretch of its own, using no CPU, it would end the count.
        let close = seen(GB, Duration::from_secs(10), true);
        r.read(
            &[close],
            LIMIT,
            start + 4 * MINUTE + Duration::from_millis(500),
        );
        let mut told = Vec::new();
        for m in 5..=7 {
            let cpu = Duration::from_secs(10 + 54 * (m - 4));
            told.push(r.read(&[seen(GB, cpu, true)], LIMIT, start + MINUTE * m as u32));
        }
        assert!(told[0].is_empty() && told[1].is_empty(), "{told:?}");
        assert_eq!(
            told[2],
            [(
                1,
                Flag::Cpu {
                    percent: 90,
                    minutes: 5
                }
            )]
        );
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
    fn turned_off_every_mark_goes_at_once() {
        let mut r = Runaways::default();
        r.read(&[seen(5 * GB, Duration::ZERO, true)], LIMIT, Instant::now());
        // Another limit keeps the mark until the next reading.
        r.limit_changed(Some(16 * GB));
        assert!(r.flag(1).is_some());
        r.limit_changed(None);
        assert_eq!(r.flag(1), None);
        assert!(!r.near(LIMIT));
    }

    #[test]
    fn hidden_it_reads_only_near_a_limit() {
        let mut r = Runaways::default();
        let now = Instant::now();
        assert!(!r.near(LIMIT));
        r.read(&[seen(GB, Duration::ZERO, true)], LIMIT, now);
        r.read(&[seen(GB, Duration::ZERO, true)], LIMIT, now + MINUTE);
        assert!(!r.near(LIMIT));
        // Half the limit, or warm, or marked.
        r.read(
            &[seen(2 * GB, Duration::ZERO, true)],
            LIMIT,
            now + 2 * MINUTE,
        );
        assert!(r.near(LIMIT));
        assert!(!r.near(None));
        // Idle at half a core is warm; a working tab at any share isn't,
        // since it can never get the CPU mark.
        let warm = seen(GB, Duration::from_secs(30), true);
        r.read(&[warm], LIMIT, now + 3 * MINUTE);
        assert!(r.near(LIMIT));
        let cold = seen(GB, Duration::from_secs(31), true);
        r.read(&[cold], LIMIT, now + 4 * MINUTE);
        assert!(!r.near(LIMIT));
        let working = seen(GB, Duration::from_secs(91), false);
        r.read(&[working], LIMIT, now + 5 * MINUTE);
        assert!(!r.near(LIMIT));
        r.read(
            &[seen(5 * GB, Duration::from_secs(91), false)],
            LIMIT,
            now + 6 * MINUTE,
        );
        assert_eq!(r.flag(1), Some(Flag::Memory(5 * GB)));
        // Told once, nothing more can be said for this process, so a
        // hidden kennel stops reading for it, however long it stays over.
        assert!(!r.near(LIMIT));
        for m in 7..107 {
            let cpu = Duration::from_secs(91 + 50 * (m - 6));
            r.read(&[seen(5 * GB, cpu, true)], LIMIT, now + MINUTE * m as u32);
            assert!(!r.near(LIMIT), "minute {m}");
        }
        // Woken since, it runs a new process, which may be told about.
        let woken = Seen {
            pid: 8,
            ..seen(3 * GB, Duration::ZERO, true)
        };
        r.read(&[woken], LIMIT, now + 107 * MINUTE);
        assert!(r.near(LIMIT));
    }

    #[test]
    fn hours_without_a_reading_start_the_stretch_over_rather_than_count() {
        let mut r = Runaways::default();
        let start = Instant::now();
        let told = run(&mut r, start, 0.9, true, 6);
        assert_eq!(told[6].len(), 1);
        assert!(!r.near(LIMIT));
        // Hidden, kennel stopped reading; four hours later the tab is idle
        // again after three and a half hours of CPU at work.
        let cpu = Duration::from_secs_f64(6. * 60. * 0.9) + 210 * MINUTE;
        let later = start + 6 * MINUTE + 240 * MINUTE;
        assert!(r.read(&[seen(GB, cpu, true)], LIMIT, later).is_empty());
        assert_eq!(r.flag(1), None);
    }

    #[test]
    fn a_reading_at_work_ends_the_stretch_even_when_it_says_nothing_of_cpu() {
        let start = Instant::now();
        let at_work = |cpu, at| {
            let mut r = Runaways::default();
            // Hot from minute 1; minutes 2 to 4 counted.
            run(&mut r, start, 0.9, true, 4);
            // At work, and a command it ran ended and took its CPU time
            // with it, or read too soon after the last reading.
            let work = seen(GB, cpu, false);
            assert!(r.read(&[work], LIMIT, at).is_empty());
            assert_eq!(r.flag(1), None);
            // Three more hot idle minutes are no five-minute stretch.
            let mut told = Vec::new();
            let mut used = cpu;
            for m in 1..=3u32 {
                used += Duration::from_secs(54);
                let idle = seen(GB, used, true);
                told.extend(r.read(&[idle], LIMIT, at + MINUTE * m));
            }
            assert!(told.is_empty(), "{told:?}");
        };
        at_work(Duration::from_secs(10), start + 5 * MINUTE);
        let close = start + 4 * MINUTE + Duration::from_millis(500);
        at_work(Duration::from_secs(4 * 54), close);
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
        assert!(replaces_figure(memory));
        assert_eq!(
            explain(memory, LIMIT, size),
            "Using 6 GB, over your 4 GB limit. It keeps running until you sleep it."
        );
        let cpu = Flag::Cpu {
            percent: 97,
            minutes: 6,
        };
        assert_eq!(
            describe(cpu, LIMIT, size),
            "averaging 97% CPU over the last 6 minutes while idle"
        );
        assert_eq!(mark(cpu, size), "97% CPU");
        assert!(!replaces_figure(cpu));
    }
}
