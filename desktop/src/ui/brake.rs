use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant, UNIX_EPOCH};

use gpui_kit::*;
use kennel::calls::Calls;
use kennel::launch::{self, Roots};
use kennel::provider::Provider;
use kennel::sessions;
use kennel::share::{self, Book, FIVE_HOURS, WEEK};
use kennel::state::{Brake, BrakeWindow};
use kennel::term::Activity;
use kennel::text::fit;
use serde_json::Value;

use super::toasts::{Act, Note};
use super::workspace::{Overlay, Workspace};
use crate::app::Tab;
use crate::attention::What;
use crate::awake;
use crate::brake::{self, Brakes, Hit, Pace, Stop, Trip, Why};
use crate::clock;
use crate::notify::{self, News};
use crate::platform::power;
use crate::usage::{self, Limits};

// Each tab's share of its account's windows (kennel::share), and the brakes
// they run into (brake.rs). Transcripts are read only while an agent works,
// and the popover is open, in the background; nothing ticks at rest.

// While a tab with a brake works, its share is read this often; while only
// other tabs work, less often. Claude's status line also asks for a read
// each time it reports; codex has nothing like it, so this is how late its
// brake can be.
const BRAKED_EVERY: Duration = Duration::from_secs(1);
const WATCH_EVERY: Duration = Duration::from_secs(20);
const READ_GAP: Duration = Duration::from_secs(1);
// How long you count as here while the system is asked whether you are
// (Watch::away), before its last answer is used anyway.
const ASK_WAIT: Duration = Duration::from_secs(5);
// An account's percentage older than this is too old to brake on: the
// share laid over it would read low.
const FRESH: i64 = 15 * 60;
// Below this a tab's share says nothing on its row.
pub const WORTH_SHOWING: f64 = 5.;
// A window this full gets one notification.
pub const ALERT: f64 = 80.;
// And this full is drawn in flare instead of porchlight.
pub const FULL: f64 = 95.;
// The names the windows go by in Limits.
pub const FIVE: &str = "5 h";
pub const WEEKLY: &str = "Weekly";

// A tab's share of its account's 5-hour and weekly windows, in percent.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Shares {
    pub five: Option<f64>,
    pub week: Option<f64>,
    // The 5-hour percentage it is laid over is recent enough to brake on.
    pub fresh: bool,
    // When the windows they were worked out in start over (unix seconds).
    pub five_until: Option<i64>,
    pub week_until: Option<i64>,
}

impl Shares {
    // As shown at `now`: nothing for a window that has started over since,
    // which a sleeping tab's shares, read no more, can outlive.
    pub fn at(self, now: i64) -> Shares {
        let live = |share: Option<f64>, until: Option<i64>| {
            share.filter(|_| until.is_none_or(|until| until > now))
        };
        Shares {
            five: live(self.five, self.five_until),
            week: live(self.week, self.week_until),
            ..self
        }
    }

    // The share of the window a brake goes by.
    pub fn of(self, window: BrakeWindow) -> Option<f64> {
        match window {
            BrakeWindow::FiveHour => self.five,
            BrakeWindow::Weekly => self.week,
        }
    }
}

// What a brake's window goes by in Limits, and how long it lasts.
fn span_of(window: BrakeWindow) -> Span {
    match window {
        BrakeWindow::FiveHour => Span::Five,
        BrakeWindow::Weekly => Span::Week,
    }
}

// The two windows a share is worked out in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Span {
    Five,
    Week,
}

impl Span {
    fn name(self) -> &'static str {
        match self {
            Span::Five => FIVE,
            Span::Week => WEEKLY,
        }
    }

    fn length(self) -> i64 {
        match self {
            Span::Five => FIVE_HOURS,
            Span::Week => WEEK,
        }
    }
}

// One window's reading: every account's transcripts as read so far, by its
// folder, locked only by the read in the background. Each window reads on
// its own, so the first weekly read, which can take seconds, never holds up
// the 5-hour one the brakes go by.
#[derive(Default)]
struct Reader {
    books: Arc<Mutex<HashMap<PathBuf, Book>>>,
    // The tool calls of each tab's session now, for the loop stop: only
    // the 5-hour reader asks for them.
    calls: Arc<Mutex<HashMap<PathBuf, Calls>>>,
    reading: bool,
    read_at: Option<Instant>,
}

pub struct Watch {
    five: Reader,
    week: Reader,
    pub shares: HashMap<u64, Shares>,
    ticker: Option<Task<()>>,
    // How long the ticker waits between looks, and which ticker is the
    // live one: a sooner one takes the place of a slower one (watch_usage).
    every: Option<Duration>,
    ticks: u64,
    pub brakes: Brakes,
    // The last key or click anywhere in kennel.
    input_at: Instant,
    locked: Option<bool>,
    // How long the system said it had been since any input in any app,
    // and when it said so (power::idle), asked with the lock.
    idle: Option<(Duration, Instant)>,
    // An ask whether the screen is locked is out, since when. It runs on
    // its own, so a system bus slow to answer, or never answering, holds up
    // no read.
    asking_lock: Option<Instant>,
    // The windows that had their 80% notification: account, window name,
    // when it resets.
    alerted: HashSet<(PathBuf, String, i64)>,
    // Tabs given esc, until it is clear whether they stopped.
    stopping: HashMap<u64, Task<()>>,
    // Every session each tab ran while kennel was up, newest last: /clear
    // moves a tab to a new one, and what it spent before still counts.
    ran: HashMap<u64, Vec<String>>,
    // Tabs whose sessions from before their /clears were looked for since
    // kennel started (earlier_in_window), once each.
    looked_back: HashSet<u64>,
    // Each tab whose session is failing the same call: which run, and in
    // how many turns so far (kennel::calls).
    loops: HashMap<u64, Looping>,
    // Each account whose 5-hour window runs out before it resets at the
    // pace of the last quarter hour: when, and when it resets. Worked out
    // with each read while one of its tabs works, and gone once none does.
    pace: HashMap<PathBuf, (i64, i64)>,
    // The reports that pace is worked out from, by account.
    seen: HashMap<PathBuf, Pace>,
    // Tabs with no share because kennel can't fully read their sessions'
    // token counts, with why ("claude 3.0.1 transcripts aren't fully read
    // yet"). The reserve still holds them, from the account's percentage.
    pub unread: HashMap<u64, String>,
}

impl Default for Watch {
    fn default() -> Watch {
        Watch {
            five: Reader::default(),
            week: Reader::default(),
            shares: HashMap::new(),
            ticker: None,
            every: None,
            ticks: 0,
            brakes: Brakes::default(),
            input_at: Instant::now(),
            locked: None,
            idle: None,
            asking_lock: None,
            alerted: HashSet::new(),
            stopping: HashMap::new(),
            ran: HashMap::new(),
            looked_back: HashSet::new(),
            loops: HashMap::new(),
            pace: HashMap::new(),
            seen: HashMap::new(),
            unread: HashMap::new(),
        }
    }
}

impl Watch {
    // Whether you count as away after `after` without input: in kennel, or
    // in any app as the system last said. While the system is being asked,
    // you count as here: its last answer may be from before an agent last
    // ran, hours ago, and would count someone typing in their editor away
    // (answered checks the brakes again once it says). A system that never
    // answers holds that up for ASK_WAIT at most.
    fn away(&self, after: Duration) -> bool {
        if self.asking_lock.is_some_and(|at| at.elapsed() < ASK_WAIT) {
            return false;
        }
        let system = self.idle.map(|(idle, at)| (idle, at.elapsed()));
        let idle = brake::idle_for(self.input_at.elapsed(), system);
        brake::away(idle, after, self.locked)
    }

    // The system's answer to ask_lock. True when it changes whether you
    // are away, or the lock, so the brakes look again.
    fn answered(&mut self, locked: Option<bool>, idle: Option<Duration>, after: Duration) -> bool {
        let was = self.away(after);
        self.asking_lock = None;
        self.idle = idle.map(|idle| (idle, Instant::now()));
        let lock_changed = self.locked != locked;
        self.locked = locked;
        lock_changed || self.away(after) != was
    }

    fn reader(&self, span: Span) -> &Reader {
        match span {
            Span::Five => &self.five,
            Span::Week => &self.week,
        }
    }

    fn reader_mut(&mut self, span: Span) -> &mut Reader {
        match span {
            Span::Five => &mut self.five,
            Span::Week => &mut self.week,
        }
    }

    // Every session a tab ran while kennel was up, for telling them from
    // the ones running elsewhere (elsewhere.rs).
    pub(super) fn ran_sessions(&self) -> impl Iterator<Item = &str> {
        self.ran.values().flatten().map(String::as_str)
    }
}

// What one account's read is asked for: its folder, where the window
// starts, and the sessions of its tabs.
struct Ask {
    root: PathBuf,
    provider: Provider,
    start: i64,
    tabs: Vec<(u64, Vec<String>)>,
    // The tabs whose session now is looked at for loops: the running ones,
    // while the loop stop is on. A sleeping tab can't loop, and reading the
    // end of its transcript would be wasted.
    loops: HashSet<u64>,
}

// How many of a tab's sessions are kept: more than a window holds.
const RAN_KEPT: usize = 16;

// Adds the session a tab runs now to the ones it ran, once.
fn remember(ran: &mut Vec<String>, session: &str) {
    if ran.last().is_some_and(|last| last == session) {
        return;
    }
    ran.retain(|s| s != session);
    ran.push(session.to_string());
    if ran.len() > RAN_KEPT {
        ran.remove(0);
    }
}

// The tab's session now, `live` the tabs whose agent runs. A session
// counts toward the tab running it: one that ran it before and moved on (a
// /clear, then another tab resuming the old one) or is asleep no longer
// counts it, and an asleep tab never takes it from a running one. Two tabs
// running it at once both keep it.
fn claim(ran: &mut HashMap<u64, Vec<String>>, id: u64, session: &str, live: &HashSet<u64>) {
    let runs_it = |other: &u64, sessions: &Vec<String>| {
        live.contains(other) && sessions.last().is_some_and(|l| l == session)
    };
    let running = live.contains(&id);
    if !running {
        let taken = ran
            .iter()
            .any(|(other, s)| *other != id && runs_it(other, s));
        if taken {
            if let Some(sessions) = ran.get_mut(&id) {
                sessions.retain(|s| s != session);
            }
            return;
        }
    } else {
        for (other, sessions) in ran.iter_mut() {
            if *other != id && !runs_it(other, sessions) {
                sessions.retain(|s| s != session);
            }
        }
    }
    remember(ran.entry(id).or_default(), session);
}

// For each claude tab (id, its account's folders, the session it runs),
// the sessions it went through before its /clears (launch::Clears),
// oldest first, that claude wrote to in the 5-hour window before `now`:
// what the tab spent before a restart, which `ran` alone forgets. Each
// project folder is read once for all its tabs, and only its transcripts
// written in the window are read, so a folder of old sessions costs a
// listing. Reads transcripts, so off the UI thread.
fn earlier_in_window(looks: Vec<(u64, Roots, String)>, now: i64) -> Vec<(u64, Vec<String>)> {
    let since = UNIX_EPOCH + Duration::from_secs(now.saturating_sub(FIVE_HOURS).max(0) as u64);
    let mut read: HashMap<PathBuf, launch::Clears> = HashMap::new();
    looks
        .into_iter()
        .filter_map(|(id, roots, session)| {
            let dir = launch::claude_project(&roots, &session)?;
            let clears = read
                .entry(dir)
                .or_insert_with_key(|dir| launch::Clears::read(dir, Some(since)));
            let mut earlier = clears.earlier(&session);
            earlier.reverse();
            Some((id, earlier))
        })
        .collect()
}

// What look_back found, put in `ran` for each tab still there (`exists`).
fn take_found(
    ran: &mut HashMap<u64, Vec<String>>,
    found: Vec<(u64, Vec<String>)>,
    exists: impl Fn(u64) -> bool,
) {
    for (id, earlier) in found {
        if !earlier.is_empty() && exists(id) {
            seed_earlier(ran, id, earlier);
        }
    }
}

// Puts the sessions tab `id` ran before kennel started (`earlier`, oldest
// first) ahead of the ones it ran since, so its share counts them. One
// another tab ran since is that tab's, and stays so (claim).
fn seed_earlier(ran: &mut HashMap<u64, Vec<String>>, id: u64, earlier: Vec<String>) {
    let taken: HashSet<String> = ran
        .iter()
        .filter(|(other, _)| **other != id)
        .flat_map(|(_, sessions)| sessions.iter().cloned())
        .collect();
    let list = ran.entry(id).or_default();
    let mut seeded: Vec<String> = earlier
        .into_iter()
        .filter(|s| !taken.contains(s) && !list.contains(s))
        .collect();
    seeded.append(list);
    let skip = seeded.len().saturating_sub(RAN_KEPT);
    *list = seeded.split_off(skip);
}

// Whether a look wanted this often should take the place of the ticker
// waiting `running` between looks.
fn sooner(running: Option<Duration>, want: Duration) -> bool {
    running.is_none_or(|every| want < every)
}

// A run of the same failing call in a tab's session: which run, and in how
// many turns so far.
type Looping = (u64, u32);

// One tab as read: its id, the weight of its sessions in the window, the
// loop its session is in, if asked and any, and why it has no weight when
// kennel can't fully read its sessions' token counts (formats.rs).
type TabRead = (u64, Option<f64>, Option<Looping>, Option<String>);

// What it found: the weight of every session of the account in the
// window, each tab's, and for Codex the newest rate limits.
struct Found {
    root: PathBuf,
    provider: Provider,
    total: f64,
    tabs: Vec<TabRead>,
    rate_limits: Option<(i64, Value)>,
}

impl Workspace {
    // A key or a click in kennel: you are here.
    pub(super) fn saw_input(&mut self) {
        self.watch.input_at = Instant::now();
    }

    // Whether you pressed a key or a button since `at`.
    pub(super) fn input_since(&self, at: Instant) -> bool {
        self.watch.input_at > at
    }

    // Whether you count as away, for the away brake.
    fn away(&self) -> bool {
        self.watch.away(self.away_after())
    }

    fn away_after(&self) -> Duration {
        Duration::from_secs(u64::from(self.prefs.away_after.max(1)) * 60)
    }

    // The account a tab's agent spends: its folder's claude or codex
    // folder. Shells and other agents have none kennel can read.
    pub(super) fn account_of(&self, tab: &Tab) -> Option<(Provider, PathBuf)> {
        if tab.spec.agent.is_some() {
            return None;
        }
        let roots = self.kennel.tab_roots(tab);
        match tab.spec.provider {
            Provider::Claude => Some((Provider::Claude, roots.claude)),
            Provider::Codex => Some((Provider::Codex, roots.codex)),
            Provider::Shell => None,
        }
    }

    pub(super) fn account_limits(&self, provider: Provider, root: &PathBuf) -> Option<&Limits> {
        match provider {
            Provider::Claude => self.claude_limits(root),
            Provider::Codex => self.usage.codex.get(root),
            Provider::Shell => None,
        }
    }

    // The brake that holds the tab now, if any.
    pub(super) fn brake_of(&self, tab: &Tab) -> Option<(Brake, Why)> {
        self.account_of(tab)?;
        brake::limit(tab.spec.brake, self.prefs.away_brake, self.away())
    }

    // The windows of brake::WINDOWS the tab's account reports, in that
    // order, for the tab menu: a brake on a window the account doesn't
    // have would never stop it. None until kennel has figures for the
    // account at all.
    pub(super) fn brake_windows(&self, tab: &Tab) -> Option<Vec<BrakeWindow>> {
        let (provider, root) = self.account_of(tab)?;
        let limits = self.account_limits(provider, &root)?;
        Some(brake_windows(limits))
    }

    // Whether kennel keeps from typing into the tab for you. The reserve
    // and the loop stop leave the tab you are in be, here as when they
    // stop tabs (check_brakes).
    pub(super) fn brake_holds(&self, id: u64) -> bool {
        let Some(tab) = self.kennel.by_id(id) else {
            return false;
        };
        let now = usage::now();
        let mine = self.yours() == Some(id);
        self.watch
            .brakes
            .holds(id, self.brake_hit(tab, mine, now), now, mine)
    }

    // The first brake the tab is at or over (brake::first_hit). A share
    // from a window that has started over says nothing, as on its row.
    fn brake_hit(&self, tab: &Tab, yours: bool, now: i64) -> Option<Hit> {
        let (provider, root) = self.account_of(tab)?;
        let share = self.shown_shares(tab.id, now).filter(|s| s.fresh);
        let own = tab.spec.brake.and_then(|b| {
            let of = share.and_then(|s| s.of(b.window));
            brake::over_share(of, Some((b.at, Why::Tab)), b.window)
        });
        let away = self
            .prefs
            .away_brake
            .filter(|_| self.away())
            .and_then(|at| {
                let five = share.and_then(|s| s.five);
                brake::over_share(five, Some((at, Why::Away)), BrakeWindow::FiveHour)
            });
        let own = brake::over_brakes(own, away);
        let used = fresh_used(self.account_limits(provider, &root), now);
        let looped = self.watch.loops.get(&tab.id).copied();
        let looped = looped.filter(|_| self.prefs.loop_stop);
        let reserve = brake::over_reserve(used, self.prefs.reserve);
        brake::first_hit(own, reserve, brake::over_loop(looped), yours)
    }

    // The tab you are in (brake::yours). A look at another app for a
    // minute keeps it yours.
    fn yours(&self) -> Option<u64> {
        let open = self.kennel.tab().map(|t| t.id);
        brake::yours(open, self.has_window(), self.away())
    }

    // Whether the tab's account is near enough to the reserve to read for
    // it as often as for a brake. A percentage too old to brake on
    // (brake_hit) is too old to read fast for.
    fn near_reserve(&self, tab: &Tab) -> bool {
        let Some((provider, root)) = self.account_of(tab) else {
            return false;
        };
        let now = usage::now();
        let limits = self.account_limits(provider, &root);
        brake::near_reserve(fresh_used(limits, now), self.prefs.reserve)
    }

    // A setting's brake was turned off or changed: what it stopped is let
    // go, and kennel may type into those tabs again.
    pub(super) fn brake_release(&mut self, why: Why) {
        self.watch.brakes.release(why);
    }

    // Whether the tab has a brake that kennel can't check yet: no trip,
    // and no recent share to check it against. Right after a start that is
    // most tabs, since shares are read only while an agent works.
    pub(super) fn brake_unread(&self, id: u64) -> bool {
        let Some(tab) = self.kennel.by_id(id) else {
            return false;
        };
        let share = self.watch.shares.get(&id).filter(|s| s.fresh);
        let Some((brake, _)) = self.brake_of(tab) else {
            return false;
        };
        self.watch.brakes.get(id).is_none() && share.and_then(|s| s.of(brake.window)).is_none()
    }

    // An esc from the brake is on its way through: the turn it ends is the
    // brake's doing, not news of its own.
    pub(super) fn braking(&self, id: u64) -> bool {
        self.watch.stopping.contains_key(&id)
    }

    // You typed into the tab, or woke it: the brake lets it go on until the
    // window resets.
    pub(super) fn brake_let_go(&mut self, id: u64) {
        self.watch.brakes.let_go(id);
    }

    pub(super) fn brake_forget(&mut self, id: u64) {
        self.watch.brakes.forget(id);
        self.watch.shares.remove(&id);
        self.watch.stopping.remove(&id);
        self.watch.ran.remove(&id);
        self.watch.loops.remove(&id);
        self.watch.unread.remove(&id);
    }

    // The tab menu's brake, or none.
    pub(super) fn set_brake(&mut self, id: u64, at: Option<Brake>, cx: &mut Context<Workspace>) {
        let Some(tab) = self.kennel.by_id_mut(id) else {
            return;
        };
        tab.spec.brake = at;
        let name = fit(&tab.name(), 24);
        self.watch.brakes.forget(id);
        self.save(cx);
        match at {
            Some(Brake { at, window }) => self.done(
                format!(
                    "Kennel stops {name} at about {at}% of your {} window",
                    brake::window_name(window)
                ),
                cx,
            ),
            None => self.done(format!("No brake on {name}"), cx),
        }
        self.read_shares(cx);
        cx.notify();
    }

    // Reads shares while an agent works, and stops once none does. Called
    // whenever a tab's activity may have changed and when a status line
    // reports.
    // A braked tab that starts working while only other tabs do is read
    // within a second, not when the slower look comes round.
    pub(super) fn watch_usage(&mut self, cx: &mut Context<Workspace>) {
        let Some(want) = self.watch_again(cx) else {
            return;
        };
        if self.watch.ticker.is_some() && !sooner(self.watch.every, want) {
            return;
        }
        self.watch.ticks += 1;
        let live = self.watch.ticks;
        self.watch.every = Some(want);
        // The one it takes the place of is dropped, and so stops.
        self.watch.ticker = Some(cx.spawn(async move |this, cx| {
            loop {
                let next = this.update(cx, |this, cx| {
                    if this.watch.ticks != live {
                        return None;
                    }
                    this.read_shares(cx);
                    // What the read set off may have put a sooner one in.
                    if this.watch.ticks != live {
                        return None;
                    }
                    let next = this.watch_again(cx);
                    this.watch.every = next;
                    if next.is_none() {
                        this.watch.ticker = None;
                        // With nothing at work there is no pace to tell.
                        if !this.watch.pace.is_empty() {
                            this.watch.pace.clear();
                            cx.notify();
                        }
                    }
                    next
                });
                match next {
                    Ok(Some(wait)) => cx.background_executor().timer(wait).await,
                    _ => break,
                }
            }
        }));
    }

    fn any_working(&self, cx: &App) -> bool {
        self.kennel
            .tabs
            .iter()
            .any(|tab| self.spending(tab, cx) && self.account_of(tab).is_some())
    }

    // A tab at work: one stuck at "working" (an agent killed mid-turn, a
    // hung one) stops counting once it has printed nothing for a while, as
    // for keeping the machine awake.
    fn spending(&self, tab: &Tab, cx: &App) -> bool {
        let printed = tab
            .view()
            .map(|view| view.read(cx).last_output().elapsed() < awake::QUIET);
        tab.activity == Activity::Working && printed == Some(true)
    }

    // How long until the next look, or None to stop looking.
    fn watch_again(&self, cx: &App) -> Option<Duration> {
        if !self.any_working(cx) {
            return None;
        }
        // The reserve can stop any tab, so near it, it reads as often as a
        // brake. The loop stop has turns to count, and goes with the slower
        // look.
        let braked = self.kennel.tabs.iter().any(|tab| {
            self.spending(tab, cx) && (self.brake_of(tab).is_some() || self.near_reserve(tab))
        });
        Some(if braked { BRAKED_EVERY } else { WATCH_EVERY })
    }

    // Reads what the accounts' transcripts gained in the 5-hour window, and
    // in the week too while the popover shows them or a tab with a weekly
    // brake works, in the background; then works out the shares and checks
    // the brakes and the 80% alerts.
    pub(super) fn read_shares(&mut self, cx: &mut Context<Workspace>) {
        self.read_span(Span::Five, cx);
        let weekly = self.kennel.tabs.iter().any(|tab| {
            tab.spec
                .brake
                .is_some_and(|b| b.window == BrakeWindow::Weekly)
                && self.spending(tab, cx)
        });
        if weekly || matches!(self.overlay, Some(Overlay::Usage)) {
            self.read_span(Span::Week, cx);
        }
    }

    fn read_span(&mut self, span: Span, cx: &mut Context<Workspace>) {
        let reader = self.watch.reader(span);
        // A status line can report several times a second while claude
        // streams; one read a second is plenty.
        let soon = reader.read_at.is_some_and(|at| at.elapsed() < READ_GAP);
        if reader.reading || soon {
            return;
        }
        self.note_sessions();
        self.look_back(cx);
        let asks = self.asks(span);
        if asks.is_empty() {
            return;
        }
        let reader = self.watch.reader_mut(span);
        reader.read_at = Some(Instant::now());
        reader.reading = true;
        let books = reader.books.clone();
        let calls = reader.calls.clone();
        // Whether you're away matters to the reserve too: away, the open
        // tab is no longer yours.
        let away_matters = self.prefs.away_brake.is_some() || self.prefs.reserve.is_some();
        if span == Span::Five && away_matters {
            self.ask_lock(cx);
        }
        cx.spawn(async move |this, cx| {
            let found = cx
                .background_spawn(async move { read(&books, &calls, asks, usage::now()) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.watch.reader_mut(span).reading = false;
                this.found(span, found, cx);
            });
        })
        .detach();
    }

    // Whether the screen is locked and how long since any input in any
    // app, for the away brake and the reserve; the brakes look again once
    // that changes whether you are away.
    fn ask_lock(&mut self, cx: &mut Context<Workspace>) {
        if self.watch.asking_lock.is_some() {
            return;
        }
        self.watch.asking_lock = Some(Instant::now());
        cx.spawn(async move |this, cx| {
            let locked = power::locked().await;
            let idle = power::idle().await;
            let _ = this.update(cx, |this, cx| {
                let after = this.away_after();
                if this.watch.answered(locked, idle, after) {
                    this.check_brakes(cx);
                }
            });
        })
        .detach();
    }

    // Adds the session each claude or codex tab runs now to the ones it ran.
    fn note_sessions(&mut self) {
        let now: Vec<(u64, String)> = self
            .kennel
            .tabs
            .iter()
            .filter(|tab| self.account_of(tab).is_some())
            .filter_map(|tab| {
                let session = self
                    .usage
                    .reported_session(tab.id)
                    .or(tab.spec.session.as_deref())?;
                Some((tab.id, session.to_string()))
            })
            .collect();
        let live: HashSet<u64> = self
            .kennel
            .tabs
            .iter()
            .filter(|t| t.running())
            .map(|t| t.id)
            .collect();
        for (id, session) in now {
            claim(&mut self.watch.ran, id, &session, &live);
        }
    }

    // Each claude tab's sessions from before its /clears that may have
    // spent in the window, looked for once per tab since kennel started:
    // without them a tab that ran /clear before a restart would count from
    // zero, and its brake let it spend its share again. Codex writes no
    // record of a /new, so its tabs count from the restart. A tab asleep
    // spends nothing and trips no brake, so it is looked at once it wakes.
    fn look_back(&mut self, cx: &mut Context<Workspace>) {
        let looks: Vec<(u64, Roots, String)> = self
            .kennel
            .tabs
            .iter()
            .filter(|tab| tab.spec.agent.is_none() && tab.spec.provider == Provider::Claude)
            .filter(|tab| tab.running())
            .filter(|tab| !self.watch.looked_back.contains(&tab.id))
            .filter_map(|tab| {
                let session = tab.spec.session.clone()?;
                Some((tab.id, self.kennel.tab_roots(tab), session))
            })
            .collect();
        if looks.is_empty() {
            return;
        }
        self.watch
            .looked_back
            .extend(looks.iter().map(|(id, _, _)| *id));
        cx.spawn(async move |this, cx| {
            let found = cx
                .background_spawn(async move { earlier_in_window(looks, usage::now()) })
                .await;
            let _ = this.update(cx, |this, _| {
                let kennel = &this.kennel;
                take_found(&mut this.watch.ran, found, |id| kennel.by_id(id).is_some());
            });
        })
        .detach();
    }

    // One ask per account that has a claude or codex tab.
    fn asks(&self, span: Span) -> Vec<Ask> {
        let now = usage::now();
        let looks = span == Span::Five && self.prefs.loop_stop;
        let mut asks: Vec<Ask> = Vec::new();
        for tab in &self.kennel.tabs {
            let Some((provider, root)) = self.account_of(tab) else {
                continue;
            };
            let sessions = self.watch.ran.get(&tab.id).cloned().unwrap_or_default();
            let at = match asks.iter().position(|a| a.root == root) {
                Some(at) => at,
                None => {
                    let limits = self.account_limits(provider, &root);
                    let start = window(limits, span.name(), span.length(), now).0;
                    asks.push(Ask {
                        root,
                        provider,
                        start,
                        tabs: Vec::new(),
                        loops: HashSet::new(),
                    });
                    asks.len() - 1
                }
            };
            if !sessions.is_empty() {
                asks[at].tabs.push((tab.id, sessions));
                if looks && tab.running() {
                    asks[at].loops.insert(tab.id);
                }
            }
        }
        // Only accounts where something can have changed: a tab of theirs
        // runs, or the popover shows them all.
        let all = matches!(self.overlay, Some(Overlay::Usage));
        asks.retain(|ask| {
            all || ask
                .tabs
                .iter()
                .any(|(id, _)| self.kennel.by_id(*id).is_some_and(|t| t.running()))
        });
        asks
    }

    fn found(&mut self, span: Span, found: Vec<Found>, cx: &mut Context<Workspace>) {
        let now = usage::now();
        // Codex's own percentages ride along in its rollouts: newer ones
        // take the place of what kennel knew.
        for f in &found {
            let Some((at, value)) = &f.rate_limits else {
                continue;
            };
            let Some(limits) = usage::codex_limits(value, *at, true) else {
                continue;
            };
            let newer = self
                .usage
                .codex
                .get(&f.root)
                .is_none_or(|known| known.as_of <= limits.as_of);
            if newer {
                self.usage.codex.insert(f.root.clone(), limits);
            }
        }
        let mut shares = Vec::new();
        let mut paces = Vec::new();
        let mut unreads = Vec::new();
        for f in &found {
            let limits = self.account_limits(f.provider, &f.root);
            let (_, used, until) = window(limits, span.name(), span.length(), now);
            let fresh = limits.is_some_and(|l| now - l.as_of <= FRESH);
            for (id, spent, _, unread) in &f.tabs {
                let share = spent
                    .zip(used)
                    .and_then(|(s, used)| share::share(s, f.total, used));
                shares.push((*id, share, fresh, until));
                unreads.push((*id, unread.clone()));
            }
            if span == Span::Five {
                let working = self.kennel.tabs.iter().any(|tab| {
                    self.spending(tab, cx)
                        && self
                            .account_of(tab)
                            .is_some_and(|a| a == (f.provider, f.root.clone()))
                });
                let as_of = limits.map(|l| l.as_of);
                let pace = match (used, until, as_of) {
                    (Some(used), Some(until), Some(as_of)) if fresh && working => {
                        let seen = self.watch.seen.entry(f.root.clone()).or_default();
                        seen.saw(as_of, used, until);
                        seen.runs_out().map(|out| (out, until))
                    }
                    _ => None,
                };
                paces.push((f.root.clone(), pace));
            }
        }
        let mut changed = false;
        for (id, unread) in unreads {
            let before = match &unread {
                Some(why) => self.watch.unread.insert(id, why.clone()),
                None => self.watch.unread.remove(&id),
            };
            changed |= before != unread;
        }
        // An account not read this time has no tab running, so no pace.
        if span == Span::Five {
            let before = self.watch.pace.len();
            self.watch
                .pace
                .retain(|root, _| found.iter().any(|f| &f.root == root));
            changed |= self.watch.pace.len() != before;
        }
        for (root, pace) in paces {
            let before = match pace {
                Some(pace) => self.watch.pace.insert(root, pace),
                None => self.watch.pace.remove(&root),
            };
            changed |= before != pace;
        }
        // A tab not read this time is in no loop kennel knows of: an old
        // run never stops a tab woken since.
        if span == Span::Five {
            self.watch.loops = found
                .iter()
                .flat_map(|f| f.tabs.iter())
                .filter_map(|&(id, _, looped, _)| Some((id, looped?)))
                .collect();
        }
        // Tabs of accounts not read this time keep what they had.
        for (id, share, fresh, until) in shares {
            let shares = self.watch.shares.entry(id).or_default();
            let before = *shares;
            match span {
                Span::Five => {
                    shares.five = share;
                    shares.fresh = fresh;
                    shares.five_until = until;
                }
                Span::Week => {
                    shares.week = share;
                    shares.fresh = fresh;
                    shares.week_until = until;
                }
            }
            changed |= *shares != before;
        }
        // A weekly brake is checked once the week is read too.
        self.check_brakes(cx);
        self.check_alerts(cx);
        if changed {
            cx.notify();
        }
    }

    // Stops each working tab that has reached a brake.
    pub(super) fn check_brakes(&mut self, cx: &mut Context<Workspace>) {
        let now = usage::now();
        self.watch.brakes.reset(now);
        let yours = self.yours();
        let mut trips = Vec::new();
        for tab in &self.kennel.tabs {
            // Given esc already: after_esc decides.
            if self.watch.stopping.contains_key(&tab.id) {
                continue;
            }
            let Some((provider, root)) = self.account_of(tab) else {
                continue;
            };
            // The reserve is kept for the tab you are in: one it stopped
            // that you went to is not put to sleep under your eyes.
            let mine = yours == Some(tab.id);
            let hit = self.brake_hit(tab, mine, now);
            if brake::left_alone(mine, self.watch.brakes.get(tab.id), hit) {
                continue;
            }
            let limits = self.account_limits(provider, &root);
            let span = span_of(hit.map_or(BrakeWindow::FiveHour, |h| h.window));
            let resets_at = window(limits, span.name(), span.length(), now)
                .2
                .filter(|at| *at > now)
                .unwrap_or(now + span.length());
            let working = tab.running() && tab.activity == Activity::Working;
            if let Some(stop) = self.watch.brakes.check(tab.id, hit, working, resets_at) {
                trips.push((tab.id, stop));
            }
        }
        for (id, stop) in trips {
            match stop {
                Stop::Trip(trip) => self.trip(id, trip, cx),
                Stop::Again(trip) => {
                    self.brake_sleep(id, cx);
                    self.braked(id, trip, true, cx);
                }
            }
        }
        self.resume_brakes_changed(cx);
    }

    // esc first, which claude and codex both take as "stop"; a tab still
    // working after STOP_WAIT is put to sleep. Either way its session is
    // kept, and resumes when the tab wakes.
    fn trip(&mut self, id: u64, trip: Trip, cx: &mut Context<Workspace>) {
        let Some(view) = self.kennel.by_id(id).and_then(|t| t.view()).cloned() else {
            return;
        };
        view.update(cx, |view, _| view.press(brake::ESC));
        let task = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(brake::STOP_WAIT).await;
            let _ = this.update(cx, |this, cx| this.after_esc(id, trip, cx));
        });
        self.watch.stopping.insert(id, task);
    }

    fn after_esc(&mut self, id: u64, trip: Trip, cx: &mut Context<Workspace>) {
        self.watch.stopping.remove(&id);
        let Some(tab) = self.kennel.by_id(id) else {
            return;
        };
        // Typed into while it stopped: you took it over, and it stays up.
        let taken = self.watch.brakes.goes_on(id);
        let slept = !taken && tab.running() && tab.activity == Activity::Working;
        if slept {
            self.brake_sleep(id, cx);
        }
        self.braked(id, trip, slept, cx);
    }

    // Says what the brake did: the inbox, a toast while you're in kennel,
    // and a notification.
    fn braked(&mut self, id: u64, trip: Trip, slept: bool, cx: &mut Context<Workspace>) {
        let Some(tab) = self.kennel.by_id(id) else {
            return;
        };
        let name = fit(&tab.name(), 24);
        // What it had used by the time it stopped, which an agent slow to
        // stop took past the brake. The reserve and the loop stop go by
        // other figures, said as they were.
        let now = self.watch.shares.get(&id).and_then(|s| s.of(trip.window));
        let trip = match trip.why {
            Why::Tab | Why::Away => Trip {
                share: now.map_or(trip.share, |now| now.max(trip.share)),
                ..trip
            },
            Why::Reserve | Why::Loop => trip,
        };
        let share = trip.share.floor().clamp(0., 100.) as u8;
        let why = trip.why;
        self.attend(id, What::Braked { share, slept, why }, cx);
        let text = brake::describe(&trip, slept);
        if self.window_active(cx) {
            // Its account's other ones with room offer to go on there, in
            // place of opening the inbox.
            let (words, act) = match self.offer_for_tab(id) {
                Some((words, act)) => (format!(" {words}."), act),
                None => (String::new(), Act::Inbox),
            };
            self.notice(
                Note::Info,
                format!("Braked {name}. {text}{words}"),
                Some(act),
                cx,
            );
        }
        self.announce_with(id, News::Braked, text, cx);
        cx.notify();
    }

    // As sleeping it by hand does, without a window to move focus in when
    // there is none.
    fn brake_sleep(&mut self, id: u64, cx: &mut Context<Workspace>) {
        self.keep_screen(id, cx);
        let Some(tab) = self.kennel.by_id_mut(id).filter(|t| t.running()) else {
            return;
        };
        tab.stop();
        self.prompts_stopped(id, false, cx);
        self.resume_stopped(id, cx);
        self.sync_awake(cx);
        if self.kennel.tab().is_some_and(|t| t.id == id) {
            self.if_shown(cx, |this, window, cx| this.focus_active(window, cx));
        }
    }

    // One notification per window that reaches 80%, for every account
    // kennel knows; a toast instead while you are in kennel.
    pub(super) fn check_alerts(&mut self, cx: &mut Context<Workspace>) {
        let now = usage::now();
        let mut accounts: Vec<(Provider, PathBuf)> = self
            .claude_accounts()
            .into_iter()
            .map(|root| (Provider::Claude, root))
            .collect();
        accounts.extend(
            self.usage
                .codex
                .keys()
                .map(|r| (Provider::Codex, r.clone())),
        );
        let mut full = Vec::new();
        for (provider, root) in accounts {
            if let Some(limits) = self.account_limits(provider, &root) {
                for (name, used, resets_at) in full_windows(limits, now) {
                    full.push((root.clone(), provider, name, used, resets_at));
                }
            }
        }
        let mut due = Vec::new();
        for (root, provider, name, used, resets_at) in full {
            if self
                .watch
                .alerted
                .insert((root.clone(), name.clone(), resets_at))
            {
                due.push((root, provider, name, used, resets_at));
            }
        }
        for (root, provider, name, used, resets_at) in due {
            let who = provider.name();
            let body = format!(
                "{} at {}%. {}.",
                window_words(&name),
                used.floor(),
                usage::resets(resets_at, now)
            );
            // Another account of the agent with room offers to take the
            // tab at work on this one there (ui/account_menu.rs).
            let offer = self.offer_for_account(provider, &root);
            if self.window_active(cx) {
                match offer {
                    Some((words, act)) => {
                        let text = format!("{who} usage: {body} {words}.");
                        self.notice(Note::Info, text, Some(act), cx);
                    }
                    None => self.toast(format!("{who} usage: {body}"), false, cx),
                }
            } else if let (true, Some(bus)) = (self.prefs.notify, self.bus.clone()) {
                let title = format!("{who} usage");
                cx.spawn(async move |_, _| {
                    let _ = notify::show(&bus, 0, &title, &body).await;
                })
                .detach();
            }
        }
    }

    // "Brake at 20%", or what keeps it from braking, for the tab menu's
    // tooltip and the popover.
    pub(super) fn brake_note(&self, tab: &Tab) -> Option<String> {
        let now = usage::now();
        if let Some(trip) = self.shown_trip(tab.id, now) {
            return Some(match (trip.let_go, trip.why) {
                (true, _) => "Brake let go until the window resets".into(),
                (false, Why::Reserve) => format!("Stopped to keep your last {}%", trip.limit),
                (false, Why::Loop) => {
                    format!("Stopped after failing the same call {} times", trip.share)
                }
                (false, Why::Tab | Why::Away) => {
                    format!("Braked at about {}%", trip.share.floor())
                }
            });
        }
        let brake = tab.spec.brake?;
        let words = brake::label(brake);
        // Kept from a file or a set, on a window this account doesn't
        // report: it stays, and says it can't stop the tab.
        if self
            .brake_windows(tab)
            .is_some_and(|windows| !windows.contains(&brake.window))
        {
            return Some(format!(
                "{words} can't stop this tab: {}",
                brake::missing(brake.window)
            ));
        }
        if let Some(why) = self.watch.unread.get(&tab.id) {
            return Some(format!("{words} can't measure this tab: {why}"));
        }
        let share = self.shown_shares(tab.id, now);
        match share {
            Some(s) if s.fresh && s.of(brake.window).is_some() => Some(words),
            _ if tab.running() => Some(format!("{words}, waiting for a usage report")),
            _ => Some(words),
        }
    }

    // On the row: "Braked", true, or the tab's share once it is worth a
    // look.
    pub(super) fn share_row_mark(&self, tab: &Tab) -> Option<(String, bool)> {
        let now = usage::now();
        if self.shown_trip(tab.id, now).is_some_and(|t| !t.let_go) {
            return Some(("Braked".into(), true));
        }
        let five = self.shown_shares(tab.id, now)?.five?;
        (five >= WORTH_SHOWING).then(|| (format!("~{}%", five.round()), false))
    }

    // Whether a brake stopped the tab, as its row says "Braked".
    pub(super) fn stopped_by_brake(&self, id: u64, now: i64) -> bool {
        self.shown_trip(id, now).is_some_and(|t| !t.let_go)
    }

    // A tab's shares and its trip as they are shown: none from a window
    // that has started over, though nothing has read the tab since.
    pub(super) fn shown_shares(&self, id: u64, now: i64) -> Option<Shares> {
        self.watch.shares.get(&id).map(|s| s.at(now))
    }

    // When the tab's share or its "Braked" next goes by itself, as the
    // window behind it starts over, if that is ahead.
    pub(super) fn shown_until(&self, id: u64, now: i64) -> Option<i64> {
        let five = self
            .shown_shares(id, now)
            .filter(|s| s.five.is_some())
            .and_then(|s| s.five_until);
        let trip = self
            .shown_trip(id, now)
            .filter(|t| !t.let_go)
            .map(|t| t.resets_at);
        five.into_iter().chain(trip).filter(|&at| at > now).min()
    }

    fn shown_trip(&self, id: u64, now: i64) -> Option<&Trip> {
        self.watch.brakes.get(id).filter(|t| t.resets_at > now)
    }

    // When the account's 5-hour window runs out at this pace, and when it
    // resets, while that is still ahead.
    pub(super) fn forecast(&self, root: &Path, now: i64) -> Option<(i64, i64)> {
        let (out, resets_at) = *self.watch.pace.get(root)?;
        (out > now && resets_at > out).then_some((out, resets_at))
    }
}

// "At this pace it runs out at 15:40, 1 hour 20 minutes before it resets", for
// the meter's tooltip and the popover.
pub(super) fn forecast_note(out: i64, resets_at: i64, now: i64) -> String {
    let time = |at: i64| UNIX_EPOCH + Duration::from_secs(at.max(0) as u64);
    format!(
        "At this pace it runs out at {}, {} before it resets",
        clock::clock(time(out), time(now)),
        usage::how_long(resets_at - out)
    )
}

// The windows of brake::WINDOWS an account's limits name, in that order.
pub(super) fn brake_windows(limits: &Limits) -> Vec<BrakeWindow> {
    brake::WINDOWS
        .into_iter()
        .filter(|w| {
            let name = span_of(*w).name();
            limits.limits.iter().any(|l| l.name == name)
        })
        .collect()
}

// Where a window of the account starts, how full it is (None once it has
// reset or when nothing says), and when it resets.
pub(super) fn window(
    limits: Option<&Limits>,
    name: &str,
    length: i64,
    now: i64,
) -> (i64, Option<f64>, Option<i64>) {
    let limit = limits.and_then(|l| l.limits.iter().find(|limit| limit.name == name));
    let resets_at = limit.and_then(|l| l.window.resets_at);
    let start = share::window_start(resets_at, length, now);
    let used = limit
        .filter(|l| l.window.resets_at.is_none_or(|at| at > now))
        .map(|l| l.window.used);
    (start, used, resets_at)
}

// How full the account's 5-hour window is, from a report recent enough to
// brake on, for the reserve.
fn fresh_used(limits: Option<&Limits>, now: i64) -> Option<f64> {
    let fresh = limits.is_some_and(|l| now - l.as_of <= FRESH);
    window(limits, FIVE, FIVE_HOURS, now).1.filter(|_| fresh)
}

// The windows at 80% or more that have yet to start over, with how full
// each is and when it does; a window it doesn't know the reset of is left
// out, as there is no telling one window from the next.
pub(super) fn full_windows(limits: &Limits, now: i64) -> Vec<(String, f64, i64)> {
    limits
        .limits
        .iter()
        .filter(|l| l.window.used >= ALERT)
        .filter_map(|l| {
            let resets_at = l.window.resets_at.filter(|at| *at > now)?;
            Some((l.name.clone(), l.window.used, resets_at))
        })
        .collect()
}

// "5-hour window", "Weekly limit", for the alert.
fn window_words(name: &str) -> String {
    match name {
        FIVE => "5-hour window".into(),
        other => format!("{other} limit"),
    }
}

// The background half of read_shares.
fn read(
    books: &Mutex<HashMap<PathBuf, Book>>,
    calls: &Mutex<HashMap<PathBuf, Calls>>,
    asks: Vec<Ask>,
    now: i64,
) -> Vec<Found> {
    let mut books = books.lock().unwrap_or_else(PoisonError::into_inner);
    let mut calls = calls.lock().unwrap_or_else(PoisonError::into_inner);
    // Only the session each running tab is on now is looked at for loops;
    // the rest are let go, and read from their end again if a tab runs them
    // later.
    let mut current: HashSet<PathBuf> = HashSet::new();
    let found = asks
        .into_iter()
        .map(|ask| {
            let book = books
                .entry(ask.root.clone())
                .or_insert_with(|| Book::new(ask.provider));
            book.refresh(&ask.root, ask.start, now);
            let roots = match ask.provider {
                Provider::Codex => Roots {
                    claude: PathBuf::new(),
                    codex: ask.root.clone(),
                },
                _ => Roots {
                    claude: ask.root.clone(),
                    codex: PathBuf::new(),
                },
            };
            let find = |session: &String| match ask.provider {
                Provider::Codex => sessions::rollout(&roots, session),
                _ => launch::claude_transcript(&roots, session),
            };
            // A tab's share is every session it ran in the window; a loop
            // is only ever in the one it runs now.
            // Each session is looked up once: for Codex that walks a folder.
            let tabs = ask
                .tabs
                .iter()
                .filter_map(|(id, ran)| {
                    let (now_on, before) = ran.split_last()?;
                    let now_on = find(now_on);
                    let mut paths: Vec<PathBuf> = before.iter().filter_map(find).collect();
                    paths.extend(now_on.clone());
                    if paths.is_empty() {
                        return None;
                    }
                    let mut spent = Some(0.);
                    let mut unread = None;
                    for path in &paths {
                        book.read(path, now);
                        // One session kennel can't fully read leaves the
                        // tab with no share: part of it would be a guess.
                        match book.unread_by(path) {
                            Some(u) => {
                                spent = None;
                                unread.get_or_insert(u.message());
                            }
                            None => spent = spent.map(|s| s + book.spent_by(path, ask.start)),
                        }
                    }
                    let looped = now_on.filter(|_| ask.loops.contains(id)).and_then(|path| {
                        let session = calls.entry(path.clone()).or_default();
                        session.read(ask.provider, &path);
                        let run = session.stuck(brake::LOOP_CALLS);
                        current.insert(path.clone());
                        run.map(|run| (run_id(&path, run.began), run.calls))
                    });
                    Some((*id, spent, looped, unread))
                })
                .collect();
            Found {
                total: book.spent(ask.start),
                tabs,
                rate_limits: book.rate_limits().map(|(at, v)| (at, v.clone())),
                root: ask.root,
                provider: ask.provider,
            }
        })
        .collect();
    calls.retain(|path, _| current.contains(path));
    found
}

// One run of failing calls in one session, told apart from every other.
fn run_id(path: &Path, began: u64) -> u64 {
    let mut hasher = DefaultHasher::new();
    (path, began).hash(&mut hasher);
    hasher.finish()
}

#[cfg(test)]
mod tests {
    // Not super::*: that brings in GPUI's own test attribute.
    use super::{
        ASK_WAIT, Ask, FIVE, FIVE_HOURS, FRESH, Limits, RAN_KEPT, Shares, WEEK, WEEKLY, Watch,
        brake_windows, claim, earlier_in_window, fresh_used, full_windows, read, remember,
        seed_earlier, sooner, take_found, window, window_words,
    };
    use crate::brake;
    use crate::brake::Why;
    use crate::prefs;
    use kennel::state::BrakeWindow;

    fn limits_named(names: &[&str]) -> Limits {
        Limits {
            limits: names
                .iter()
                .map(|name| Limit {
                    name: name.to_string(),
                    window: Window {
                        used: 7.,
                        resets_at: None,
                    },
                })
                .collect(),
            as_of: 0,
            plan: None,
            stale: false,
        }
    }

    // The brake goes by the windows an account reports that kennel works a
    // share out in: the 5-hour one and the week, never a model's week or a
    // month, which have no share to stop a tab at.
    #[test]
    fn a_brake_is_offered_on_the_windows_the_account_reports() {
        use BrakeWindow::{FiveHour, Weekly};
        assert_eq!(brake_windows(&limits_named(&["Weekly"])), [Weekly]);
        assert_eq!(
            brake_windows(&limits_named(&["Weekly", "5 h", "Weekly Fable"])),
            [FiveHour, Weekly]
        );
        assert_eq!(brake_windows(&limits_named(&["5 h"])), [FiveHour]);
        assert_eq!(brake_windows(&limits_named(&["Monthly"])), []);
    }
    use crate::usage::{Limit, Window};
    use kennel::provider::Provider;
    use std::collections::{HashMap, HashSet};
    use std::sync::Mutex;
    use std::time::{Duration, Instant};

    // What Workspace::away and ask_lock go by: nothing in kennel for 30
    // minutes, the away brake after 15.
    #[test]
    fn typing_in_your_editor_keeps_you_here_once_the_system_says_so() {
        // Seconds stand in for minutes: an Instant can't go back past when
        // the computer started, which on a fresh Windows runner is minutes.
        let min = |m: u64| Duration::from_secs(m);
        let ago = |d: Duration| Instant::now().checked_sub(d).unwrap();
        let after = min(15);
        let mut watch = Watch {
            input_at: ago(min(30)),
            ..Watch::default()
        };
        // Where the system can't tell, only kennel's own keys count.
        assert!(watch.away(after));
        // An answer from hours ago, while a new ask is out: here, until it
        // comes back; the brakes are not looked at again when it says the
        // same.
        watch.idle = Some((Duration::from_secs(5), ago(min(180))));
        watch.asking_lock = Some(Instant::now());
        assert!(!watch.away(after));
        assert!(!watch.answered(None, Some(Duration::from_secs(5)), after));
        assert!(!watch.away(after));
        // Quiet in every app too: away, and the brakes look again.
        watch.asking_lock = Some(Instant::now());
        assert!(watch.answered(None, Some(min(30)), after));
        assert!(watch.away(after));
        // A system that never answers holds nothing up for long.
        watch.idle = Some((Duration::from_secs(5), ago(min(180))));
        watch.asking_lock = Some(ago(ASK_WAIT * 2));
        assert!(watch.away(after));
        // A locked screen is away, and a change to it looks again.
        let mut watch = Watch::default();
        assert!(!watch.away(after));
        assert!(watch.answered(Some(true), Some(Duration::ZERO), after));
        assert!(watch.away(after));
    }

    const A: &str = "aaaaaaaa-0000-4000-8000-000000000001";
    const B: &str = "bbbbbbbb-0000-4000-8000-000000000002";
    const C: &str = "cccccccc-0000-4000-8000-000000000003";

    // A tab that ran A, then /clear into B, then /clear into C, before
    // kennel started again: claude's continued-in records in a fake home,
    // A written to six hours ago.
    fn cleared_twice(home: &std::path::Path, now: i64) {
        let dir = home.join(".claude/projects/-home-me-proj");
        std::fs::create_dir_all(&dir).unwrap();
        let cont = |old: &str, new: &str| {
            format!(
                r#"{{"type":"continued-in","sessionId":"{old}","continuedInSessionId":"{new}"}}"#
            ) + "\n"
        };
        let user = |id: &str| {
            format!(
                r#"{{"type":"user","sessionId":"{id}","message":{{"role":"user","content":"hi"}}}}"#
            ) + "\n"
        };
        for (id, text, ago) in [
            (A, user(A) + &cont(A, B), 6 * 3600),
            (B, user(B) + &cont(B, C), 3600),
            (C, user(C), 60),
        ] {
            let path = dir.join(format!("{id}.jsonl"));
            std::fs::write(&path, text).unwrap();
            let at = std::time::UNIX_EPOCH + Duration::from_secs((now - ago) as u64);
            let file = std::fs::File::options().write(true).open(&path).unwrap();
            file.set_modified(at).unwrap();
        }
    }

    #[test]
    fn a_tab_that_cleared_before_a_restart_still_counts_what_it_spent() {
        let home = tempfile::tempdir().unwrap();
        let now = 2_000_000_000;
        cleared_twice(home.path(), now);
        let roots = kennel::launch::Roots::home(home.path());
        let earlier = |session: &str, now: i64| {
            let looks = vec![(7, roots.clone(), session.to_string())];
            earlier_in_window(looks, now).pop().map(|(_, e)| e)
        };
        // B was written to in the window; A only before it, so it spent
        // nothing there and is left to whoever resumes it.
        assert_eq!(earlier(C, now), Some(vec![B.to_string()]));
        assert_eq!(earlier(C, now + 4 * 3600 + 1800), Some(vec![]));
        assert_eq!(earlier(A, now), Some(vec![]));
        assert_eq!(earlier("eeeeeeee-0000-4000-8000-000000000005", now), None);

        // After the restart kennel only knows C, the session the tab runs.
        let mut ran: HashMap<u64, Vec<String>> = HashMap::from([(7, vec![C.to_string()])]);
        seed_earlier(&mut ran, 7, earlier(C, now).unwrap());
        assert_eq!(ran[&7], [B, C]);
        // Looked again, nothing is counted twice.
        seed_earlier(&mut ran, 7, vec![B.to_string()]);
        assert_eq!(ran[&7], [B, C]);
        // A session another tab ran since stays that tab's.
        let mut ran: HashMap<u64, Vec<String>> =
            HashMap::from([(7, vec![C.to_string()]), (8, vec![B.to_string()])]);
        seed_earlier(&mut ran, 7, vec![A.to_string(), B.to_string()]);
        assert_eq!(ran[&7], [A, C]);
        assert_eq!(ran[&8], [B]);
        // Never more than RAN_KEPT, the newest kept.
        let mut ran: HashMap<u64, Vec<String>> = HashMap::from([(1, vec!["now".to_string()])]);
        let many: Vec<String> = (0..RAN_KEPT + 4).map(|i| format!("s{i}")).collect();
        seed_earlier(&mut ran, 1, many);
        assert_eq!(ran[&1].len(), RAN_KEPT);
        assert_eq!(ran[&1].last().map(String::as_str), Some("now"));
    }

    #[test]
    fn shares_from_a_window_that_started_over_show_nothing() {
        let shares = Shares {
            five: Some(23.),
            week: Some(4.),
            fresh: true,
            five_until: Some(1000),
            week_until: Some(9000),
        };
        assert_eq!(shares.at(999), shares);
        let later = shares.at(1000);
        assert_eq!((later.five, later.week), (None, Some(4.)));
        assert_eq!(shares.at(9000).week, None);
        // A window with no known reset is as read.
        let unknown = Shares {
            five_until: None,
            ..shares
        };
        assert_eq!(unknown.at(5000).five, Some(23.));
    }

    #[test]
    fn a_tab_keeps_every_session_it_ran_once() {
        let mut ran = Vec::new();
        for s in ["a", "a", "b", "b", "a", "c"] {
            remember(&mut ran, s);
        }
        assert_eq!(ran, ["b", "a", "c"]);
        for i in 0..40 {
            remember(&mut ran, &i.to_string());
        }
        assert_eq!(ran.len(), RAN_KEPT);
        assert_eq!(ran.last().map(String::as_str), Some("39"));
    }

    #[test]
    fn a_session_another_tab_picks_up_counts_toward_that_tab_only() {
        let mut ran = HashMap::new();
        let live: HashSet<u64> = [1, 2].into();
        claim(&mut ran, 1, "old", &live);
        // A /clear in tab 1, then tab 2 resumes the session it left.
        claim(&mut ran, 1, "new", &live);
        claim(&mut ran, 2, "old", &live);
        assert_eq!(ran[&1], ["new"]);
        assert_eq!(ran[&2], ["old"]);
        // Two tabs running the same session at once both keep it.
        claim(&mut ran, 1, "old", &live);
        assert_eq!(ran[&1], ["new", "old"]);
        assert_eq!(ran[&2], ["old"]);
        // An asleep tab still naming a session a running one has taken
        // counts it no more, and never takes it back.
        let live: HashSet<u64> = [2].into();
        claim(&mut ran, 1, "old", &live);
        assert_eq!(ran[&1], ["new"]);
        assert_eq!(ran[&2], ["old"]);
        // Nobody else running it, an asleep tab keeps what it ran.
        claim(&mut ran, 1, "new", &live);
        assert_eq!(ran[&1], ["new"]);
    }

    #[test]
    fn a_braked_tab_that_starts_working_is_read_sooner() {
        let (slow, fast) = (Duration::from_secs(20), Duration::from_secs(1));
        assert!(sooner(None, slow));
        assert!(sooner(Some(slow), fast));
        assert!(!sooner(Some(fast), fast));
        assert!(!sooner(Some(fast), slow));
    }

    // An ISO time claude writes in a transcript, for unix time `at`.
    fn stamp(at: i64) -> String {
        let (y, m, d) = kennel::text::civil_from_days(at.div_euclid(86_400));
        let s = at.rem_euclid(86_400);
        format!(
            "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.000Z",
            s / 3600,
            s % 3600 / 60,
            s % 60
        )
    }

    // One claude reply, message `id`, at `at`, that took `input` tokens.
    fn line(id: &str, at: i64, input: u64) -> String {
        format!(
            r#"{{"type":"assistant","timestamp":"{}","message":{{"id":"{id}","model":"claude-sonnet-4-5","usage":{{"input_tokens":{input},"output_tokens":0}}}}}}"#,
            stamp(at)
        ) + "\n"
    }

    // Kennel starts again while tab 7 runs C, which it /cleared into from
    // B and B from A, and tab 8 runs D in the same project. The look back
    // (earlier_in_window, then take_found, as look_back does) gives tab 7
    // B, which spent in the window, so its share after the restart is what
    // it was before and its brake trips at it; A spent only before the
    // window, and counts for nobody.
    #[test]
    fn after_a_restart_a_cleared_tab_keeps_its_share_and_its_brake() {
        let home = tempfile::tempdir().unwrap();
        let now = kennel::share::now();
        let claude = home.path().join(".claude");
        let dir = claude.join("projects/-home-me-proj");
        std::fs::create_dir_all(&dir).unwrap();
        let cont = |old: &str, new: &str| {
            format!(
                r#"{{"type":"continued-in","sessionId":"{old}","continuedInSessionId":"{new}"}}"#
            ) + "\n"
        };
        let d = "dddddddd-0000-4000-8000-000000000004";
        for (id, text, ago) in [
            (A, line("m1", now - 6 * 3600, 5000) + &cont(A, B), 6 * 3600),
            (B, line("m2", now - 3600, 300) + &cont(B, C), 3600),
            (C, line("m3", now - 60, 100), 60),
            (d, line("m4", now - 60, 600), 60),
        ] {
            let path = dir.join(format!("{id}.jsonl"));
            std::fs::write(&path, text).unwrap();
            let at = std::time::UNIX_EPOCH + Duration::from_secs((now - ago) as u64);
            let file = std::fs::File::options().write(true).open(&path).unwrap();
            file.set_modified(at).unwrap();
        }
        let roots = kennel::launch::Roots::home(home.path());
        let mut ran: HashMap<u64, Vec<String>> =
            HashMap::from([(7, vec![C.to_string()]), (8, vec![d.to_string()])]);
        let share_of = |ran: &HashMap<u64, Vec<String>>| {
            let ask = Ask {
                root: claude.clone(),
                provider: Provider::Claude,
                start: now - FIVE_HOURS,
                tabs: vec![(7, ran[&7].clone()), (8, ran[&8].clone())],
                loops: HashSet::new(),
            };
            let found = read(&Mutex::default(), &Mutex::default(), vec![ask], now);
            let spent = found[0].tabs.iter().find(|t| t.0 == 7).unwrap().1.unwrap();
            // The account says 50% of its window is used.
            kennel::share::share(spent, found[0].total, 50.)
        };
        // Without the look back, tab 7 counts only C: 100 of 1000.
        assert_eq!(share_of(&ran), Some(5.));
        let looks = vec![
            (7, roots.clone(), C.to_string()),
            (8, roots.clone(), d.to_string()),
        ];
        let found = earlier_in_window(looks, now);
        assert_eq!(found, [(7, vec![B.to_string()]), (8, vec![])]);
        // A tab closed while the look ran gets nothing.
        take_found(&mut ran, found.clone(), |id| id != 7);
        assert_eq!(ran[&7], [C]);
        take_found(&mut ran, found, |_| true);
        assert_eq!(ran[&7], [B, C]);
        // B and C: 400 of 1000, of the 50% used.
        let share = share_of(&ran);
        assert_eq!(share, Some(20.));
        let brake = Some((15, Why::Tab));
        let five = BrakeWindow::FiveHour;
        assert!(crate::brake::over_share(share, brake, five).is_some());
        assert!(crate::brake::over_share(Some(5.), brake, five).is_none());
        assert_eq!(ran[&8], [d]);
    }

    #[test]
    fn a_tab_that_moved_to_a_new_session_counts_both() {
        let tmp = tempfile::tempdir().unwrap();
        let now = kennel::share::now();
        let (old, new) = (
            "5e550000-0000-4000-8000-0000000000a1",
            "5e550000-0000-4000-8000-0000000000a2",
        );
        let project = tmp.path().join("projects/-p");
        std::fs::create_dir_all(&project).unwrap();
        // Before and after a /clear, and another tab's session.
        std::fs::write(
            project.join(format!("{old}.jsonl")),
            line("m1", now - 60, 300),
        )
        .unwrap();
        std::fs::write(
            project.join(format!("{new}.jsonl")),
            line("m2", now - 30, 100),
        )
        .unwrap();
        std::fs::write(project.join("other.jsonl"), line("m3", now - 30, 600)).unwrap();
        let ask = |sessions: &[&str]| Ask {
            root: tmp.path().to_path_buf(),
            provider: Provider::Claude,
            start: now - FIVE_HOURS,
            tabs: vec![(7, sessions.iter().map(|s| s.to_string()).collect())],
            loops: HashSet::new(),
        };
        let books = Mutex::new(HashMap::new());
        let calls = Mutex::new(HashMap::new());
        let found = read(&books, &calls, vec![ask(&[new])], now);
        assert_eq!(
            (found[0].total, &found[0].tabs[..]),
            (1000., &[(7, Some(100.), None, None)][..])
        );
        let found = read(&books, &calls, vec![ask(&[old, new])], now);
        assert_eq!(found[0].tabs, [(7, Some(400.), None, None)]);

        // A session from a newer claude whose token counts are in a shape
        // kennel doesn't know: no share for the tab, and why.
        let newer = "5e550000-0000-4000-8000-0000000000a3";
        let odd = |id: &str| {
            format!(
                r#"{{"type":"assistant","version":"3.0.0","timestamp":"{}","message":{{"id":"{id}","usage":{{"tokens":{{"in":5}}}}}}}}"#,
                stamp(now - 10)
            ) + "\n"
        };
        std::fs::write(
            project.join(format!("{newer}.jsonl")),
            odd("m4") + &odd("m5"),
        )
        .unwrap();
        let found = read(&books, &calls, vec![ask(&[new, newer])], now);
        let why = "claude 3.0.0 transcripts aren't fully read yet".to_string();
        assert_eq!(found[0].tabs, [(7, None, None, Some(why))]);
    }

    #[test]
    fn a_loop_is_looked_for_only_in_the_session_a_tab_runs_now() {
        let tmp = tempfile::tempdir().unwrap();
        let project = tmp.path().join("projects/-p");
        std::fs::create_dir_all(&project).unwrap();
        let (before, now_on) = (
            "5e550000-0000-4000-8000-0000000000b1",
            "5e550000-0000-4000-8000-0000000000b2",
        );
        // Eight turns of the same failing build, as claude writes them.
        let failing = |turns: u32| {
            let mut text = String::new();
            for n in 0..turns {
                let call = serde_json::json!({"type": "assistant", "message": {"id": format!("msg_{n}"),
                    "content": [{"type": "tool_use", "id": format!("toolu_{n}"), "name": "Bash",
                        "input": {"command": "cargo build", "description": format!("Build, try {n}")}}]}});
                let result = serde_json::json!({"type": "user", "message": {"content": [
                    {"type": "tool_result", "tool_use_id": format!("toolu_{n}"), "content": "error", "is_error": true}]}});
                text += &format!("{call}\n{result}\n");
            }
            text
        };
        std::fs::write(project.join(format!("{before}.jsonl")), failing(8)).unwrap();
        std::fs::write(project.join(format!("{now_on}.jsonl")), failing(7)).unwrap();
        let now = kennel::share::now();
        let ask = |loops: bool| Ask {
            root: tmp.path().to_path_buf(),
            provider: Provider::Claude,
            start: now - FIVE_HOURS,
            tabs: vec![(7, vec![before.to_string(), now_on.to_string()])],
            loops: if loops {
                HashSet::from([7])
            } else {
                HashSet::new()
            },
        };
        let books = Mutex::new(HashMap::new());
        let calls = Mutex::new(HashMap::new());
        // The session it left behind looped; the one it runs has not yet.
        let found = read(&books, &calls, vec![ask(true)], now);
        assert_eq!(found[0].tabs[0].2, None);
        assert_eq!(calls.lock().unwrap().len(), 1);
        let path = project.join(format!("{now_on}.jsonl"));
        std::fs::write(&path, failing(8)).unwrap();
        let found = read(&books, &calls, vec![ask(true)], now);
        let (run, turns) = found[0].tabs[0].2.expect("eight failing turns");
        assert_eq!(turns, 8);
        // The same run reads as the same run next time.
        let again = read(&books, &calls, vec![ask(true)], now);
        assert_eq!(again[0].tabs[0].2, Some((run, 8)));
        // With the loop stop off, or the tab asleep, nothing is looked for
        // or kept.
        let off = read(&books, &calls, vec![ask(false)], now);
        assert_eq!(off[0].tabs[0].2, None);
        assert!(calls.lock().unwrap().is_empty());
    }

    #[test]
    fn a_window_has_reset_or_says_how_full_it_is() {
        let limits = Limits {
            limits: vec![
                Limit {
                    name: FIVE.into(),
                    window: Window {
                        used: 42.,
                        resets_at: Some(1000),
                    },
                },
                Limit {
                    name: WEEKLY.into(),
                    window: Window {
                        used: 91.,
                        resets_at: Some(400),
                    },
                },
            ],
            as_of: 0,
            plan: None,
            stale: false,
        };
        assert_eq!(
            window(Some(&limits), FIVE, FIVE_HOURS, 500),
            (1000 - FIVE_HOURS, Some(42.), Some(1000))
        );
        // Past its reset: nothing used yet in the new one.
        assert_eq!(
            window(Some(&limits), WEEKLY, WEEK, 500),
            (400, None, Some(400))
        );
        assert_eq!(
            window(None, FIVE, FIVE_HOURS, 500),
            (500 - FIVE_HOURS, None, None)
        );
        assert_eq!(window_words(FIVE), "5-hour window");
        assert_eq!(window_words(WEEKLY), "Weekly limit");
    }

    #[test]
    fn the_reserve_goes_only_by_a_recent_percentage() {
        let limits = Limits {
            limits: vec![Limit {
                name: FIVE.into(),
                window: Window {
                    used: 75.,
                    resets_at: Some(20_000),
                },
            }],
            as_of: 1000,
            plan: None,
            stale: false,
        };
        assert_eq!(fresh_used(Some(&limits), 1000 + FRESH), Some(75.));
        // Hours old, in a window yet to reset: it neither stops a tab nor
        // has kennel read once a second for it.
        assert_eq!(fresh_used(Some(&limits), 1001 + FRESH), None);
        assert!(!brake::near_reserve(
            fresh_used(Some(&limits), 1000 + 3 * 3600),
            Some(20)
        ));
        assert_eq!(fresh_used(None, 1000), None);
    }

    #[test]
    fn only_full_windows_still_running_get_an_alert() {
        let limit = |name: &str, used, resets_at| Limit {
            name: name.into(),
            window: Window { used, resets_at },
        };
        let limits = Limits {
            limits: vec![
                limit(FIVE, 80., Some(1000)),
                limit(WEEKLY, 79.9, Some(9000)),
                limit("Weekly Fable", 99., None),
                limit("Monthly", 95., Some(400)),
            ],
            as_of: 0,
            plan: None,
            stale: true,
        };
        // 80% exactly counts; under it, an unknown reset or one already
        // past does not.
        assert_eq!(full_windows(&limits, 500), [(FIVE.to_string(), 80., 1000)]);
        assert!(full_windows(&limits, 1000).is_empty());
    }

    #[test]
    fn away_after_comes_from_the_settings() {
        assert!(prefs::AWAY_AFTER.contains(&prefs::Prefs::default().away_after));
    }
}
