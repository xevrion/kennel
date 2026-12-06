//! What a program that doesn't report its status (OSC 7501, see term.rs)
//! is doing, read from the signs every terminal program can give: a bell,
//! a desktop notification it asks the terminal for (OSC 9, 777 or 99, which
//! term.rs's ActivityScan counts), and how its output flows. Never from the
//! words on its screen. A bell or a notification calls you, so the tab waits
//! on you until you type into it or click in it. A spinner keeps printing
//! frames, so output that starts soon after you asked something and goes on
//! for a while, not caused by what was sent to the program, means it works,
//! and its stopping means the turn is over.
//!
//! Every decision takes the time as an argument, so the tests can play out
//! minutes in a moment. The terminal view (desktop/src/terminal) keeps a
//! `Reader`, feeds it, and looks again at its `deadline`, the only time it
//! has to.

use std::cell::Cell;
use std::time::{Duration, Instant};

use crate::program_status::Said;
use crate::provider::Provider;
use crate::resume::Verdict;
use crate::state::TabSpec;
use crate::term::{Activity, ActivityScan, Ended};

// Output this soon after kennel sent the program something (a key, a paste,
// a click, a focus change, a resize) is the program answering it: an echo, a
// redraw. A bell then is a complaint about the key, like a shell's bell on a
// tab with nothing to complete.
pub const ECHO: Duration = Duration::from_millis(300);
// A spinner draws a frame every 80 to 150 ms. Output that comes further
// apart than this, like a cursor some programs blink by redrawing it every
// half second, isn't a sign of work.
pub const GAP: Duration = Duration::from_millis(400);
// How long output has to keep coming to be work: longer than a redraw or a
// short answer takes.
pub const SUSTAIN: Duration = Duration::from_secs(2);
// How long the frames have to stop for the turn to be over: longer than a
// spinner ever pauses.
pub const QUIET: Duration = Duration::from_secs(5);
// How soon after you last typed the frames have to start to be a turn: an
// agent starts drawing its spinner as you send it something. Frames that
// start later, with nothing asked, are the program animating on its own.
pub const ASKED: Duration = Duration::from_secs(5);

// Which signs a tab's status is read from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Listen {
    // Only what the program reports: claude and codex do.
    Reports,
    // Only notifications: a shell. Its bells are mostly complaints (a slow
    // completion, a bell passed on from elsewhere), and a long running
    // command's output is no turn of an agent's.
    Notices,
    // Bells and notifications: an agent whose screen animates while it
    // waits for you, so its output says nothing.
    Calls,
    // Those and the flow of output: any other agent.
    All,
}

impl Listen {
    pub fn of(spec: &TabSpec) -> Listen {
        match (spec.provider, &spec.agent) {
            (Provider::Claude | Provider::Codex, None) => Listen::Reports,
            (_, Some(_)) => Listen::All,
            (Provider::Shell, None) => Listen::Notices,
        }
    }
}

// Where a status not reported by the program came from, for its tooltip.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Output,
    Bell,
    Notice,
}

impl Source {
    pub fn said(self) -> &'static str {
        match self {
            Source::Output => "from its output",
            Source::Bell => "from its bell",
            Source::Notice => "from its notification",
        }
    }

    // A call: the program asked for you, as a question or at the end of
    // its turn, which kennel can't tell apart.
    pub fn calls(self) -> bool {
        matches!(self, Source::Bell | Source::Notice)
    }
}

pub struct Signs {
    // The program's own reports, which always win.
    scan: ActivityScan,
    listen: Listen,
    activity: Activity,
    source: Option<Source>,
    // When you last typed into the program, if you have since it started:
    // an agent works on what you asked, so before that its output is a
    // splash or a loading spinner, not a turn.
    asked: Option<Instant>,
    last_output: Option<Instant>,
    // The run of busy output going on: when it began and its latest chunk.
    run: Option<(Instant, Instant)>,
    // While it works, the last output that kept it working.
    alive: Option<Instant>,
    // The program has sent a status report of its own since it started.
    reported: bool,
}

impl Signs {
    pub fn new(listen: Listen) -> Signs {
        Signs {
            scan: ActivityScan::default(),
            listen,
            activity: Activity::Idle,
            source: None,
            asked: None,
            last_output: None,
            run: None,
            alive: None,
            reported: false,
        }
    }

    pub fn source(&self) -> Option<Source> {
        self.source
    }

    // Output arrived at `now`, in which the screen heard `bells` bells
    // (term.rs's Screen::take_bells). `poked` is when kennel last sent the
    // program anything. Returns the activity when the program reported one,
    // or when the signs changed it.
    pub fn read(
        &mut self,
        bytes: &[u8],
        bells: usize,
        now: Instant,
        poked: Option<Instant>,
    ) -> Option<Activity> {
        let reported = self.scan.feed_at(bytes, now);
        let notices = self.scan.take_notices();
        if let Some(activity) = reported {
            self.reported(activity);
            return reported;
        }
        self.output(now, poked, bells, notices)
    }

    // The program reported its status itself: from now on only that counts,
    // for as long as it runs. A shell goes on hearing notifications, since
    // what reported may have been one command in it.
    fn reported(&mut self, activity: Activity) {
        if self.listen != Listen::Notices {
            self.listen = Listen::Reports;
        }
        self.activity = activity;
        self.source = None;
        self.run = None;
        self.alive = None;
        self.reported = true;
    }

    fn output(
        &mut self,
        now: Instant,
        poked: Option<Instant>,
        bells: usize,
        notices: usize,
    ) -> Option<Activity> {
        if self.listen == Listen::Reports {
            return None;
        }
        let echo = poked.is_some_and(|at| now.saturating_duration_since(at) < ECHO);
        let follows = self
            .last_output
            .is_some_and(|at| now.saturating_duration_since(at) < GAP);
        self.last_output = Some(now);
        let rang = bells > 0 && !echo && self.listen != Listen::Notices;
        if notices > 0 || rang {
            self.run = None;
            self.alive = None;
            let source = if notices > 0 {
                Source::Notice
            } else {
                Source::Bell
            };
            return self.turn(Activity::Blocked, source);
        }
        if self.listen != Listen::All {
            return None;
        }
        let busy = follows && !echo;
        if self.activity == Activity::Working {
            // Your typing while it works is echoed between its frames, and
            // must not end the turn.
            if busy || echo {
                self.alive = Some(now);
            }
            return None;
        }
        if !busy {
            return None;
        }
        let start = match self.run {
            Some((start, last)) if now.saturating_duration_since(last) < GAP => start,
            _ => now,
        };
        self.run = Some((start, now));
        // A call waits for you to answer it, whatever the program draws in
        // the meantime; the run is kept so `typed` can tell it animated.
        if self.activity == Activity::Blocked {
            return None;
        }
        let asked = self
            .asked
            .is_some_and(|at| start.saturating_duration_since(at) < ASKED);
        if asked && now.saturating_duration_since(start) >= SUSTAIN {
            self.run = None;
            self.alive = Some(now);
            return self.turn(Activity::Working, Source::Output);
        }
        None
    }

    // You typed into the program or clicked in it: a call is answered.
    pub fn typed(&mut self, now: Instant) -> Option<Activity> {
        if self.listen == Listen::Reports {
            return None;
        }
        // Frames still coming as you type, while it isn't at work, mean the
        // program animates while it waits for you, so its output tells
        // nothing from now on.
        let animating = self.activity != Activity::Working
            && self.run.is_some_and(|(start, last)| {
                now.saturating_duration_since(last) < GAP
                    && last.saturating_duration_since(start) >= SUSTAIN
            });
        if animating && self.listen == Listen::All {
            self.listen = Listen::Calls;
        }
        self.asked = Some(now);
        self.run = None;
        // A wait the program reported itself lasts until it says otherwise.
        match self.activity {
            Activity::Blocked if self.source.is_some_and(Source::calls) => {
                self.activity = Activity::Idle;
                self.source = None;
                Some(Activity::Idle)
            }
            _ => None,
        }
    }

    // When to call `check`: only while it works, when its frames would
    // have been quiet long enough, or, for a program that reports, when a
    // background agent it said works goes stale (term.rs STALE_AGENT).
    pub fn deadline(&self) -> Option<Instant> {
        match self.activity {
            Activity::Working if self.listen == Listen::All => self.alive.map(|at| at + QUIET),
            Activity::Working if self.reported => self.scan.stale_at(),
            _ => None,
        }
    }

    // The turn is over once its frames have stopped for QUIET; a reported
    // one once nothing but stale background agents keeps it working.
    pub fn check(&mut self, now: Instant) -> Option<Activity> {
        let due = self.deadline().is_some_and(|at| now >= at);
        if !due {
            return None;
        }
        if self.reported && self.listen != Listen::All {
            let activity = self.scan.recheck(self.activity, now)?;
            self.activity = activity;
            return Some(activity);
        }
        self.alive = None;
        self.turn(Activity::Idle, Source::Output)
    }

    // Whether the program's own turn waits on you, not only one of its
    // background agents.
    fn asks(&self) -> bool {
        self.activity == Activity::Blocked
            && (self.source.is_some_and(Source::calls) || self.scan.own() == Activity::Blocked)
    }

    // What the program's own turn is doing, apart from its background
    // agents, which only a program that reports tells apart. One that
    // doesn't has no background agents kennel can see, so all its activity
    // is its own.
    fn own(&self) -> Activity {
        if self.asks() {
            Activity::Blocked
        } else if self.reported {
            self.scan.own()
        } else {
            self.activity
        }
    }

    fn turn(&mut self, activity: Activity, source: Source) -> Option<Activity> {
        if activity == self.activity {
            return None;
        }
        self.activity = activity;
        self.source = Some(source);
        Some(activity)
    }
}

// What a tab's status says: the activity, and where it was read when the
// program didn't report it.
pub type Told = (Activity, Option<Source>);

// A tab's status as its terminal view keeps it (desktop/src/terminal): the
// signs, when kennel last sent the program anything, and what was last
// told, so that each change, of the activity or of where it was read, is
// told once. Everything the view does with status goes through here, so
// the tests that drive it drive what the view does.
pub struct Reader {
    signs: Signs,
    // A Cell, since kennel sends from places that only read the view (a
    // focus report).
    poked: Cell<Option<Instant>>,
    told: Told,
    first_report: Option<Activity>,
    // Whether the program's own turn waited on you, as last told.
    asks: bool,
    // What the program said about its wait, as last told.
    said: Option<Said>,
}

impl Reader {
    pub fn new(listen: Listen) -> Reader {
        Reader {
            signs: Signs::new(listen),
            poked: Cell::new(None),
            told: (Activity::Idle, None),
            first_report: None,
            asks: false,
            said: None,
        }
    }

    // The tab's OSC7577_TOKEN, which its first process was started with:
    // what it reports to resume itself is read with it (resume.rs).
    pub fn set_token(&mut self, token: &str) {
        self.signs.scan.set_token(token);
    }

    // What the program's reports to resume itself came to since last asked.
    pub fn take_resumes(&mut self) -> Vec<Verdict> {
        self.signs.scan.take_resumes()
    }

    // What a program that waits on you said about why (OSC 7501's kind and
    // msg), once each time it changed: None inside when it said nothing.
    pub fn take_said(&mut self) -> Option<Option<Said>> {
        let now = self.signs.scan.said().cloned();
        if now == self.said {
            return None;
        }
        self.said = now.clone();
        Some(now)
    }

    // kennel sent the program something at `now`: keys, a paste, a click,
    // a focus change, or a resize it redraws for.
    pub fn sent(&self, now: Instant) {
        self.poked.set(Some(now));
    }

    // Whether output at `now` answers what kennel just sent: an echo or a
    // redraw, which a watch reads past (watch.rs).
    pub fn echoing(&self, now: Instant) -> bool {
        self.poked
            .get()
            .is_some_and(|at| now.saturating_duration_since(at) < ECHO)
    }

    pub fn output(&mut self, bytes: &[u8], bells: usize, now: Instant) -> Option<Told> {
        let had_reported = self.signs.reported;
        self.signs.read(bytes, bells, now, self.poked.get());
        let told = self.tell();
        if !had_reported && self.signs.reported && told.is_none() {
            self.first_report = Some(self.signs.activity);
        }
        told
    }

    // The program's first report of its own, once, when it said what the
    // tab already showed (idle, as every tab starts) so `output` told
    // nothing. A tab woken to be continued waits for it (desktop
    // ui/turns.rs).
    pub fn take_first_report(&mut self) -> Option<Activity> {
        self.first_report.take()
    }

    pub fn typed(&mut self, now: Instant) -> Option<Told> {
        self.signs.typed(now);
        self.tell()
    }

    pub fn check(&mut self, now: Instant) -> Option<Told> {
        self.signs.check(now);
        self.tell()
    }

    pub fn deadline(&self) -> Option<Instant> {
        self.signs.deadline()
    }

    // What the program said about the wait that blocks the tab.
    pub fn said(&self) -> Option<&Said> {
        self.signs.scan.said()
    }

    // Whether the program has said what it is doing itself at all.
    pub fn reported(&self) -> bool {
        self.signs.reported
    }

    // Whether the program's own turn waits on you, not only one of its
    // background agents: only then is what it asks the open call in its
    // transcript (desktop ui/turns.rs).
    pub fn asks(&self) -> bool {
        self.signs.asks()
    }

    // What the program's own turn is doing: idle once its answer is
    // written, even while a background agent goes on working
    // (desktop ui/answer.rs).
    pub fn own(&self) -> Activity {
        self.signs.own()
    }

    // How the program's own turn last ended, when it reports its status:
    // a program that doesn't can't tell a finish from an interrupt.
    pub fn ended(&self) -> Option<Ended> {
        self.signs.scan.ended()
    }

    // That, once each time it changed: the program's own turn can start or
    // stop waiting while a background agent keeps the tab waiting on you,
    // which tells no new activity.
    pub fn take_asks(&mut self) -> Option<bool> {
        let now = self.signs.asks();
        if now == self.asks {
            return None;
        }
        self.asks = now;
        Some(now)
    }

    fn tell(&mut self) -> Option<Told> {
        let now = (self.signs.activity, self.signs.source);
        if now == self.told {
            return None;
        }
        self.told = now;
        Some(now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::watch::{self, Watch, Watching};
    use std::path::PathBuf;

    const FRAME: Duration = Duration::from_millis(100);

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    // A program that has been asked something: the first key went in at
    // `t0`, long enough ago that its echo is over.
    fn asked(listen: Listen) -> (Signs, Instant) {
        let t0 = Instant::now();
        let mut signs = Signs::new(listen);
        signs.typed(t0);
        (signs, t0)
    }

    // A spinner drawing frames from `from` for `long`, with nothing sent to
    // the program after `poked`. Returns what changed, and when.
    fn spin(
        signs: &mut Signs,
        from: Instant,
        long: Duration,
        poked: Option<Instant>,
    ) -> Vec<(Duration, Activity)> {
        let mut changes = Vec::new();
        let mut at = Duration::ZERO;
        while at <= long {
            if let Some(a) = signs.output(from + at, poked, 0, 0) {
                changes.push((at, a));
            }
            at += FRAME;
        }
        changes
    }

    #[test]
    fn a_spinner_that_goes_on_is_work_and_its_stopping_ends_the_turn() {
        let (mut signs, t0) = asked(Listen::All);
        let from = t0 + ms(1000);
        let changes = spin(&mut signs, from, Duration::from_secs(10), Some(t0));
        assert_eq!(changes.len(), 1);
        let (began, activity) = changes[0];
        assert_eq!(activity, Activity::Working);
        assert!(began >= SUSTAIN && began < SUSTAIN + ms(300));
        assert_eq!(signs.source(), Some(Source::Output));
        let last = from + Duration::from_secs(10);
        assert_eq!(signs.deadline(), Some(last + QUIET));
        assert_eq!(signs.check(last + QUIET - ms(1)), None);
        assert_eq!(signs.check(last + QUIET), Some(Activity::Idle));
        assert_eq!(signs.deadline(), None);
    }

    // A claude restarted mid-task can say a background agent works and
    // never clear it: once its own turn is over, the tab stops working when
    // that agent has been quiet for STALE_AGENT, through the same deadline
    // the terminal waits on.
    #[test]
    fn a_reported_agent_left_working_ends_the_tab_once_it_goes_stale() {
        let mut signs = Signs::new(Listen::Reports);
        let t0 = Instant::now();
        let report = |body: &str| format!("\x1b]7501;{body}\x07").into_bytes();
        signs.read(&report("state=working"), 0, t0, None);
        signs.read(&report("state=working:id=a1"), 0, t0, None);
        signs.read(&report("state=idle"), 0, t0, None);
        assert_eq!(signs.activity, Activity::Working);
        let stale = t0 + crate::term::STALE_AGENT;
        assert_eq!(signs.deadline(), Some(stale));
        assert_eq!(signs.check(stale - ms(1)), None);
        assert_eq!(signs.check(stale), Some(Activity::Idle));
        assert_eq!(signs.deadline(), None);
    }

    #[test]
    fn a_short_burst_or_a_redraw_is_not_work() {
        let (mut signs, t0) = asked(Listen::All);
        assert!(spin(&mut signs, t0 + ms(1000), ms(1500), Some(t0)).is_empty());
        // Many chunks of one big redraw arrive at the same moment.
        let at = t0 + ms(5000);
        for _ in 0..50 {
            assert_eq!(signs.output(at, Some(t0), 0, 0), None);
        }
        assert_eq!(signs.deadline(), None);
    }

    #[test]
    fn a_cursor_blinking_by_redraws_is_never_work() {
        let (mut signs, t0) = asked(Listen::All);
        for n in 1..200 {
            assert_eq!(signs.output(t0 + ms(530 * n), Some(t0), 0, 0), None);
        }
    }

    #[test]
    fn typing_echoed_back_is_not_work() {
        let (mut signs, t0) = asked(Listen::All);
        // A key every 150 ms for 10 seconds, each echoed 5 ms later.
        for n in 1..70 {
            let key = t0 + ms(1000 + 150 * n);
            signs.typed(key);
            assert_eq!(signs.output(key + ms(5), Some(key), 0, 0), None);
        }
        assert_eq!(signs.deadline(), None);
    }

    #[test]
    fn typing_while_it_works_keeps_the_turn_going() {
        let (mut signs, t0) = asked(Listen::All);
        let from = t0 + ms(1000);
        spin(&mut signs, from, ms(3000), Some(t0));
        // Then only your typing for 8 seconds, the spinner's frames hidden
        // in the echoes.
        let mut at = from + ms(3000);
        for _ in 0..80 {
            at += FRAME;
            signs.typed(at);
            assert_eq!(signs.output(at + ms(5), Some(at), 0, 0), None);
        }
        assert_eq!(signs.check(at + ms(100)), None);
        assert_eq!(signs.check(at + ms(5) + QUIET), Some(Activity::Idle));
    }

    #[test]
    fn output_before_you_ask_anything_is_no_turn() {
        let t0 = Instant::now();
        let mut signs = Signs::new(Listen::All);
        // A loading spinner at start, for 4 seconds.
        assert!(spin(&mut signs, t0, ms(4000), None).is_empty());
        signs.typed(t0 + ms(10_000));
        let from = t0 + ms(11_000);
        let changes = spin(&mut signs, from, ms(3000), Some(t0 + ms(10_000)));
        assert_eq!(changes.first().map(|c| c.1), Some(Activity::Working));
    }

    #[test]
    fn frames_that_start_long_after_you_asked_are_no_turn() {
        let (mut signs, t0) = asked(Listen::All);
        let from = t0 + ms(1000);
        spin(&mut signs, from, ms(3000), Some(t0));
        assert_eq!(signs.check(from + ms(3000) + QUIET), Some(Activity::Idle));
        // A minute later its idle screen starts to animate, and goes on.
        let later = t0 + ms(60_000);
        assert!(spin(&mut signs, later, ms(60_000), Some(t0)).is_empty());
        assert_eq!(signs.deadline(), None);
    }

    #[test]
    fn a_program_that_animates_while_it_waits_gets_no_status_from_output() {
        let t0 = Instant::now();
        let mut signs = Signs::new(Listen::All);
        assert!(spin(&mut signs, t0, ms(5000), None).is_empty());
        // You type while it still animates.
        signs.typed(t0 + ms(5050));
        let changes = spin(&mut signs, t0 + ms(6000), ms(20_000), Some(t0 + ms(5050)));
        assert!(changes.is_empty());
        // Its bell still calls you.
        assert_eq!(
            signs.output(t0 + ms(30_000), Some(t0 + ms(5050)), 1, 0),
            Some(Activity::Blocked)
        );
    }

    #[test]
    fn an_animation_that_starts_after_a_turn_is_caught_at_the_next_key() {
        let (mut signs, t0) = asked(Listen::All);
        let from = t0 + ms(1000);
        spin(&mut signs, from, ms(3000), Some(t0));
        assert_eq!(signs.check(from + ms(3000) + QUIET), Some(Activity::Idle));
        // Its idle screen animates from then on; you type into it.
        let later = t0 + ms(20_000);
        spin(&mut signs, later, ms(10_000), Some(t0));
        let key = later + ms(10_050);
        signs.typed(key);
        assert!(spin(&mut signs, key + ms(400), ms(20_000), Some(key)).is_empty());
        assert_eq!(signs.deadline(), None);
    }

    #[test]
    fn a_bell_calls_you_until_you_type() {
        let (mut signs, t0) = asked(Listen::All);
        let at = t0 + ms(2000);
        assert_eq!(signs.output(at, Some(t0), 1, 0), Some(Activity::Blocked));
        assert_eq!(signs.source(), Some(Source::Bell));
        // More output, a second bell and time going by change nothing.
        assert_eq!(signs.output(at + ms(50), Some(t0), 1, 0), None);
        assert_eq!(signs.output(at + ms(900), Some(t0), 0, 0), None);
        assert_eq!(signs.check(at + Duration::from_secs(3600)), None);
        assert_eq!(signs.typed(at + ms(4000)), Some(Activity::Idle));
        assert_eq!(signs.source(), None);
    }

    #[test]
    fn a_bell_right_after_a_key_is_a_complaint_not_a_call() {
        let (mut signs, t0) = asked(Listen::Calls);
        let key = t0 + ms(2000);
        signs.typed(key);
        assert_eq!(signs.output(key + ms(20), Some(key), 1, 0), None);
        assert_eq!(
            signs.output(key + ECHO, Some(key), 1, 0),
            Some(Activity::Blocked)
        );
    }

    #[test]
    fn a_notification_calls_you_even_right_after_a_key() {
        let (mut signs, t0) = asked(Listen::Calls);
        assert_eq!(
            signs.output(t0 + ms(10), Some(t0), 0, 1),
            Some(Activity::Blocked)
        );
        assert_eq!(signs.source(), Some(Source::Notice));
    }

    #[test]
    fn a_bell_in_the_middle_of_a_turn_waits_for_you_whatever_it_draws() {
        let (mut signs, t0) = asked(Listen::All);
        let from = t0 + ms(1000);
        spin(&mut signs, from, ms(3000), Some(t0));
        let bell = from + ms(3050);
        assert_eq!(signs.output(bell, Some(t0), 1, 0), Some(Activity::Blocked));
        assert_eq!(signs.deadline(), None);
        // It goes on drawing frames while it waits: still waiting on you.
        assert!(spin(&mut signs, bell + FRAME, ms(10_000), Some(t0)).is_empty());
        assert_eq!(signs.check(bell + ms(60_000)), None);
        // You answer while the frames go on: they were an animation.
        let key = bell + FRAME + ms(10_050);
        assert_eq!(signs.typed(key), Some(Activity::Idle));
        assert!(spin(&mut signs, key + ms(400), ms(10_000), Some(key)).is_empty());
    }

    #[test]
    fn a_call_answered_while_quiet_lets_the_next_turn_be_read() {
        let (mut signs, t0) = asked(Listen::All);
        let from = t0 + ms(1000);
        spin(&mut signs, from, ms(3000), Some(t0));
        let bell = from + ms(3050);
        assert_eq!(signs.output(bell, Some(t0), 1, 0), Some(Activity::Blocked));
        let key = bell + ms(5000);
        assert_eq!(signs.typed(key), Some(Activity::Idle));
        let changes = spin(&mut signs, key + ms(400), ms(3000), Some(key));
        assert_eq!(changes.first().map(|c| c.1), Some(Activity::Working));
    }

    #[test]
    fn a_shell_hears_notifications_but_not_bells_and_its_output_is_never_a_turn() {
        let (mut signs, t0) = asked(Listen::Notices);
        assert!(spin(&mut signs, t0 + ms(1000), ms(60_000), Some(t0)).is_empty());
        assert_eq!(signs.deadline(), None);
        assert_eq!(signs.output(t0 + ms(70_000), Some(t0), 1, 0), None);
        assert_eq!(
            signs.output(t0 + ms(71_000), Some(t0), 0, 1),
            Some(Activity::Blocked)
        );
        assert_eq!(signs.typed(t0 + ms(72_000)), Some(Activity::Idle));
    }

    #[test]
    fn a_shell_still_hears_notifications_after_something_in_it_reported() {
        let (mut signs, t0) = asked(Listen::Notices);
        let report = b"\x1b]7501;state=working\x07";
        assert_eq!(
            signs.read(report, 0, t0 + ms(1000), Some(t0)),
            Some(Activity::Working)
        );
        assert_eq!(
            signs.read(b"\x1b]9;built\x07", 0, t0 + ms(2000), Some(t0)),
            Some(Activity::Blocked)
        );
        assert_eq!(signs.typed(t0 + ms(3000)), Some(Activity::Idle));
    }

    #[test]
    fn a_key_in_a_shell_leaves_a_wait_that_the_program_in_it_reported() {
        let (mut signs, t0) = asked(Listen::Notices);
        let report = b"\x1b]7501;state=blocked\x07";
        assert_eq!(
            signs.read(report, 0, t0 + ms(1000), Some(t0)),
            Some(Activity::Blocked)
        );
        assert_eq!(signs.typed(t0 + ms(2000)), None);
        assert_eq!(signs.activity, Activity::Blocked);
    }

    #[test]
    fn a_program_that_reports_itself_is_never_second_guessed() {
        let (mut signs, t0) = asked(Listen::All);
        let from = t0 + ms(1000);
        spin(&mut signs, from, ms(3000), Some(t0));
        let report = b"\x1b]7501;state=idle\x07";
        assert_eq!(
            signs.read(report, 0, from + ms(3050), Some(t0)),
            Some(Activity::Idle)
        );
        assert_eq!(signs.source(), None);
        assert_eq!(signs.deadline(), None);
        assert_eq!(signs.check(from + ms(60_000)), None);
        assert_eq!(signs.output(from + ms(60_000), Some(t0), 1, 1), None);
        let bell_and_notice = b"\x07\x1b]9;done\x07";
        assert_eq!(
            signs.read(bell_and_notice, 1, from + ms(60_100), Some(t0)),
            None
        );
        assert!(spin(&mut signs, from + ms(61_000), ms(5000), Some(t0)).is_empty());
        assert_eq!(signs.typed(from + ms(70_000)), None);
    }

    #[test]
    fn a_report_after_the_signs_is_told_even_when_the_activity_is_the_same() {
        let t0 = Instant::now();
        let mut reader = Reader::new(Listen::All);
        reader.sent(t0);
        assert_eq!(reader.typed(t0), None);
        let mut told = Vec::new();
        let mut at = t0 + ms(1000);
        while at < t0 + ms(4000) {
            told.extend(reader.output(b"-", 0, at));
            at += FRAME;
        }
        assert_eq!(told, [(Activity::Working, Some(Source::Output))]);
        // The program's own report says working too: now it is the source.
        let report = b"\x1b]7501;state=working\x07";
        assert_eq!(
            reader.output(report, 0, at),
            Some((Activity::Working, None))
        );
        assert_eq!(reader.output(report, 0, at + FRAME), None);
        // That first report was told as a change, so not again.
        assert_eq!(reader.take_first_report(), None);
    }

    #[test]
    fn the_first_report_is_kept_for_the_app_even_when_it_changes_nothing() {
        let t0 = Instant::now();
        let mut reader = Reader::new(Listen::Reports);
        assert!(!reader.reported());
        // A woken claude draws its screen, then says it is idle, as the
        // tab already was.
        assert_eq!(reader.output(b"welcome back", 0, t0), None);
        assert_eq!(reader.take_first_report(), None);
        let idle = b"\x1b]7501;state=idle\x07";
        assert_eq!(reader.output(idle, 0, t0 + FRAME), None);
        assert!(reader.reported());
        assert_eq!(reader.take_first_report(), Some(Activity::Idle));
        assert_eq!(reader.take_first_report(), None);
        // Later reports that change nothing are not first ones.
        assert_eq!(reader.output(idle, 0, t0 + FRAME * 2), None);
        assert_eq!(reader.take_first_report(), None);
    }

    // Inside kennel the report is all that says a turn ended, since claude
    // rings no bell there. Codex says "idle" when you press a key after
    // "done", which changes nothing.
    #[test]
    fn a_turn_reported_done_is_told_finished() {
        let t0 = Instant::now();
        for (app, end) in [("claude-code", "\x07"), ("codex", "\x1b\\")] {
            let mut reader = Reader::new(Listen::Reports);
            let mut at = t0;
            let mut told = |state: &str| {
                at += ms(1000);
                let report = format!("\x1b]7501;state={state}:app={app}{end}");
                reader.output(report.as_bytes(), 0, at)
            };
            use Activity::*;
            assert_eq!(told("working"), Some((Working, None)));
            assert_eq!(told("blocked:kind=permission"), Some((Blocked, None)));
            assert_eq!(told("working"), Some((Working, None)));
            assert_eq!(told("done"), Some((Idle, None)));
            assert_eq!(told("idle"), None, "{app}");
            assert_eq!(reader.ended(), Some(Ended::Done), "{app}");
            assert_eq!(reader.check(t0 + ms(60_000)), None, "{app}");
        }
    }

    #[test]
    fn claudes_probe_is_not_its_first_report() {
        let t0 = Instant::now();
        let probe = b"\x1b]7501;?\x1b\\";
        let mut reader = Reader::new(Listen::Reports);
        assert_eq!(reader.output(probe, 0, t0), None);
        assert!(!reader.reported());
        assert_eq!(reader.take_first_report(), None);
        // A program that only probes still has its bells heard.
        let mut reader = Reader::new(Listen::All);
        reader.output(probe, 0, t0);
        assert_eq!(
            reader.output(b"\x07", 1, t0 + ms(1000)),
            Some((Activity::Blocked, Some(Source::Bell)))
        );
    }

    #[test]
    fn a_background_agent_waiting_is_not_the_programs_own_turn_asking() {
        let t0 = Instant::now();
        let mut reader = Reader::new(Listen::Reports);
        let report = |body: &str| format!("\x1b]7501;{body}\x07").into_bytes();
        reader.output(&report("state=working"), 0, t0);
        assert_eq!(
            reader.output(&report("state=blocked:id=agent-2"), 0, t0),
            Some((Activity::Blocked, None))
        );
        assert!(!reader.asks());
        assert_eq!(reader.take_asks(), None);
        // The tab already waits, so only the own turn's change is told.
        assert_eq!(reader.output(&report("state=blocked"), 0, t0), None);
        assert!(reader.asks());
        assert_eq!(reader.take_asks(), Some(true));
        assert_eq!(reader.output(&report("state=working"), 0, t0), None);
        assert_eq!(reader.take_asks(), Some(false));
        // A bell's call is the program's own.
        let mut reader = Reader::new(Listen::Calls);
        reader.output(b"\x07", 1, t0);
        assert!(reader.asks());
    }

    #[test]
    fn why_a_program_waits_is_told_once_each_time_it_changes() {
        let t0 = Instant::now();
        let mut reader = Reader::new(Listen::Reports);
        let report = |body: &str| format!("\x1b]7501;{body}\x07").into_bytes();
        assert_eq!(reader.take_said(), None);
        reader.output(&report("state=working"), 0, t0);
        assert_eq!(reader.take_said(), None);
        reader.output(
            &report("state=blocked:kind=permission:msg=UnVuIGdpdCBwdXNo"),
            0,
            t0,
        );
        let said = reader.take_said().unwrap().unwrap();
        assert_eq!(said.words(), "Waiting for permission: Run git push");
        assert_eq!(reader.said(), Some(&said));
        assert_eq!(reader.take_said(), None);
        // The same words again tell nothing; others do.
        reader.output(
            &report("state=blocked:kind=permission:msg=UnVuIGdpdCBwdXNo"),
            0,
            t0,
        );
        assert_eq!(reader.take_said(), None);
        reader.output(&report("state=blocked:kind=auth"), 0, t0);
        let said = reader.take_said().unwrap().unwrap();
        assert_eq!(said.words(), "Waiting for a login");
        // Answered: it says nothing any more, which is told too.
        reader.output(&report("state=working"), 0, t0);
        assert_eq!(reader.take_said(), Some(None));
        assert_eq!(reader.said(), None);
    }

    #[test]
    fn what_a_program_reports_to_resume_comes_out_of_the_reader() {
        let t0 = Instant::now();
        let mut reader = Reader::new(Listen::Notices);
        let token = "dummy-token-replace-me";
        let time = crate::resume::unix_now();
        let pairs = format!("pid=4:time={time}:argv=bnZpbQ==");
        let report = format!(
            "\x1b]7577;{pairs}:mac={}\x07",
            crate::resume::mac(&pairs, token)
        );
        reader.output(report.as_bytes(), 0, t0);
        assert_eq!(reader.take_resumes(), vec![]);
        reader.set_token(token);
        reader.output(report.as_bytes(), 0, t0);
        assert_eq!(reader.take_resumes().len(), 1);
        assert_eq!(reader.take_resumes(), vec![]);
    }

    #[test]
    fn a_turn_that_answered_is_over_while_a_background_agent_works_on() {
        let t0 = Instant::now();
        let mut reader = Reader::new(Listen::Reports);
        let report = |body: &str| format!("\x1b]7501;{body}\x07").into_bytes();
        assert_eq!(reader.own(), Activity::Idle);
        reader.output(&report("state=working"), 0, t0);
        reader.output(&report("state=working:id=agent-2"), 0, t0);
        assert_eq!(reader.own(), Activity::Working);
        // The answer is written; the background agent keeps the tab at work.
        reader.output(&report("state=idle"), 0, t0);
        assert_eq!(reader.own(), Activity::Idle);
        // Its question isn't the program's own turn either.
        reader.output(&report("state=blocked:id=agent-2"), 0, t0);
        assert_eq!(reader.own(), Activity::Idle);
        reader.output(&report("state=blocked"), 0, t0);
        assert_eq!(reader.own(), Activity::Blocked);
        // A program that doesn't report: what its output says is its own.
        let mut reader = Reader::new(Listen::Calls);
        reader.output(b"\x07", 1, t0);
        assert_eq!(reader.own(), Activity::Blocked);
    }

    #[test]
    fn output_just_after_kennel_sent_something_is_an_echo() {
        let t0 = Instant::now();
        let reader = Reader::new(Listen::All);
        assert!(!reader.echoing(t0));
        reader.sent(t0);
        assert!(reader.echoing(t0));
        assert!(reader.echoing(t0 + ECHO - ms(1)));
        assert!(!reader.echoing(t0 + ECHO));
        assert!(!reader.echoing(t0 + ms(5000)));
        reader.sent(t0 + ms(5000));
        // A watch reads past what the echo shows (watch.rs).
        let mut once = Some(Watch::new(Watching::new("done", false).unwrap()));
        let at = t0 + ms(5010);
        assert_eq!(
            watch::read(&mut once, b"echo done\r\n", reader.echoing(at), at),
            None
        );
        let at = t0 + ms(5000) + ECHO;
        assert!(watch::read(&mut once, b"done\r\n", reader.echoing(at), at).is_some());
    }

    #[test]
    fn what_kennel_sent_makes_the_next_output_an_answer() {
        let t0 = Instant::now();
        let mut reader = Reader::new(Listen::Calls);
        reader.typed(t0);
        // A resize, then the bell of its redraw: no call.
        let resized = t0 + ms(2000);
        reader.sent(resized);
        assert_eq!(reader.output(b"\x07", 1, resized + ms(10)), None);
        assert_eq!(
            reader.output(b"\x07", 1, resized + ECHO),
            Some((Activity::Blocked, Some(Source::Bell)))
        );
        assert_eq!(
            reader.typed(resized + ms(1000)),
            Some((Activity::Idle, None))
        );
    }

    #[test]
    fn claude_and_codex_tabs_listen_only_to_their_reports() {
        let spec = |provider, agent: Option<&str>| TabSpec {
            chosen_account: None,
            resume: None,
            name: None,
            cwd: PathBuf::from("/p"),
            provider,
            session: None,
            folder: None,
            above: None,
            agent: agent.map(str::to_string),
            note: None,
            pinned: false,
            screen: None,
            brake: None,
            forked_from: None,
            not_run: None,
            workspace: None,
            pane: None,
            account: None,
        };
        assert_eq!(Listen::of(&spec(Provider::Claude, None)), Listen::Reports);
        assert_eq!(Listen::of(&spec(Provider::Codex, None)), Listen::Reports);
        assert_eq!(Listen::of(&spec(Provider::Shell, None)), Listen::Notices);
        assert_eq!(
            Listen::of(&spec(Provider::Shell, Some("opencode"))),
            Listen::All
        );
    }
}
