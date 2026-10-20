use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use gpui_kit::*;
use kennel::launch::{self, Roots};
use kennel::provider::Provider;
use kennel::sessions;
use kennel::share::{self, Book, FIVE_HOURS, WEEK};
use kennel::term::Activity;
use kennel::text::fit;
use serde_json::Value;

use super::toasts::{Act, Note};
use super::workspace::{Overlay, Workspace};
use crate::app::Tab;
use crate::attention::What;
use crate::awake;
use crate::brake::{self, Brakes, Stop, Trip, Why};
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
    reading: bool,
    read_at: Option<Instant>,
}

pub struct Watch {
    five: Reader,
    week: Reader,
    pub shares: HashMap<u64, Shares>,
    ticker: Option<Task<()>>,
    pub brakes: Brakes,
    // The last key or click anywhere in kennel.
    input_at: Instant,
    locked: Option<bool>,
    // An ask whether the screen is locked is out. It runs on its own, so a
    // system bus slow to answer, or never answering, holds up no read.
    asking_lock: bool,
    // The windows that had their 80% notification: account, window name,
    // when it resets.
    alerted: HashSet<(PathBuf, String, i64)>,
    // Tabs given esc, until it is clear whether they stopped.
    stopping: HashMap<u64, Task<()>>,
    // Every session each tab ran while kennel was up, newest last: /clear
    // moves a tab to a new one, and what it spent before still counts.
    ran: HashMap<u64, Vec<String>>,
}

impl Default for Watch {
    fn default() -> Watch {
        Watch {
            five: Reader::default(),
            week: Reader::default(),
            shares: HashMap::new(),
            ticker: None,
            brakes: Brakes::default(),
            input_at: Instant::now(),
            locked: None,
            asking_lock: false,
            alerted: HashSet::new(),
            stopping: HashMap::new(),
            ran: HashMap::new(),
        }
    }
}

impl Watch {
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
}

// What one account's read is asked for: its folder, where the window
// starts, and the sessions of its tabs.
struct Ask {
    root: PathBuf,
    provider: Provider,
    start: i64,
    tabs: Vec<(u64, Vec<String>)>,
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

// What it found: the weight of every session of the account in the
// window, each tab's, and for Codex the newest rate limits.
struct Found {
    root: PathBuf,
    provider: Provider,
    total: f64,
    tabs: Vec<(u64, f64)>,
    rate_limits: Option<(i64, Value)>,
}

impl Workspace {
    // A key or a click in kennel: you are here.
    pub(super) fn saw_input(&mut self) {
        self.watch.input_at = Instant::now();
    }

    // Whether you count as away, for the away brake.
    fn away(&self) -> bool {
        let after = Duration::from_secs(u64::from(self.prefs.away_after.max(1)) * 60);
        brake::away(self.watch.input_at.elapsed(), after, self.watch.locked)
    }

    // The account a tab's agent spends: its folder's claude or codex
    // folder. Shells and other agents have none kennel can read.
    pub(super) fn account_of(&self, tab: &Tab) -> Option<(Provider, PathBuf)> {
        if tab.spec.agent.is_some() {
            return None;
        }
        let roots = self.kennel.roots(tab.spec.folder.as_deref());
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
    pub(super) fn brake_of(&self, tab: &Tab) -> Option<(u8, Why)> {
        self.account_of(tab)?;
        brake::limit(tab.spec.brake, self.prefs.away_brake, self.away())
    }

    // Whether kennel keeps from typing into the tab for you.
    pub(super) fn brake_holds(&self, id: u64) -> bool {
        let Some(tab) = self.kennel.by_id(id) else {
            return false;
        };
        let share = self.watch.shares.get(&id).filter(|s| s.fresh);
        let five = share.and_then(|s| s.five);
        self.watch.brakes.holds(id, five, self.brake_of(tab))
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
    }

    // The tab menu's brake, or none.
    pub(super) fn set_brake(&mut self, id: u64, at: Option<u8>, cx: &mut Context<Workspace>) {
        let Some(tab) = self.kennel.by_id_mut(id) else {
            return;
        };
        tab.spec.brake = at;
        let name = fit(&tab.name(), 24);
        self.watch.brakes.forget(id);
        self.save(cx);
        match at {
            Some(at) => self.done(
                format!("kennel stops {name} at about {at}% of your 5-hour window"),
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
    pub(super) fn watch_usage(&mut self, cx: &mut Context<Workspace>) {
        if self.watch.ticker.is_some() || !self.any_working(cx) {
            return;
        }
        self.watch.ticker = Some(cx.spawn(async move |this, cx| {
            loop {
                let next = this.update(cx, |this, cx| {
                    this.read_shares(cx);
                    let next = this.watch_again(cx);
                    if next.is_none() {
                        this.watch.ticker = None;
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
        let braked = self
            .kennel
            .tabs
            .iter()
            .any(|tab| self.spending(tab, cx) && self.brake_of(tab).is_some());
        Some(if braked { BRAKED_EVERY } else { WATCH_EVERY })
    }

    // Reads what the accounts' transcripts gained in the 5-hour window, and
    // while the popover shows them in the week too, in the background; then
    // works out the shares and checks the brakes and the 80% alerts.
    pub(super) fn read_shares(&mut self, cx: &mut Context<Workspace>) {
        self.read_span(Span::Five, cx);
        if matches!(self.overlay, Some(Overlay::Usage)) {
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
        let asks = self.asks(span);
        if asks.is_empty() {
            return;
        }
        let reader = self.watch.reader_mut(span);
        reader.read_at = Some(Instant::now());
        reader.reading = true;
        let books = reader.books.clone();
        if span == Span::Five && self.prefs.away_brake.is_some() {
            self.ask_lock(cx);
        }
        cx.spawn(async move |this, cx| {
            let found = cx
                .background_spawn(async move { read(&books, asks, usage::now()) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.watch.reader_mut(span).reading = false;
                this.found(span, found, cx);
            });
        })
        .detach();
    }

    // Whether the screen is locked, for the away brake; the brakes look
    // again once it is known.
    fn ask_lock(&mut self, cx: &mut Context<Workspace>) {
        if self.watch.asking_lock {
            return;
        }
        self.watch.asking_lock = true;
        cx.spawn(async move |this, cx| {
            let locked = power::locked().await;
            let _ = this.update(cx, |this, cx| {
                this.watch.asking_lock = false;
                if this.watch.locked != locked {
                    this.watch.locked = locked;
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
        for (id, session) in now {
            remember(self.watch.ran.entry(id).or_default(), &session);
        }
    }

    // One ask per account that has a claude or codex tab.
    fn asks(&self, span: Span) -> Vec<Ask> {
        let now = usage::now();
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
                    });
                    asks.len() - 1
                }
            };
            if !sessions.is_empty() {
                asks[at].tabs.push((tab.id, sessions));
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
        for f in &found {
            let limits = self.account_limits(f.provider, &f.root);
            let (_, used, until) = window(limits, span.name(), span.length(), now);
            let fresh = limits.is_some_and(|l| now - l.as_of <= FRESH);
            for &(id, spent) in &f.tabs {
                let share = used.and_then(|used| share::share(spent, f.total, used));
                shares.push((id, share, fresh, until));
            }
        }
        // Tabs of accounts not read this time keep what they had.
        let mut changed = false;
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
                    shares.week_until = until;
                }
            }
            changed |= *shares != before;
        }
        if span == Span::Five {
            self.check_brakes(cx);
        }
        self.check_alerts(cx);
        if changed {
            cx.notify();
        }
    }

    // Stops each working tab that has reached its brake.
    pub(super) fn check_brakes(&mut self, cx: &mut Context<Workspace>) {
        let now = usage::now();
        self.watch.brakes.reset(now);
        let mut trips = Vec::new();
        for tab in &self.kennel.tabs {
            // Given esc already: after_esc decides.
            if self.watch.stopping.contains_key(&tab.id) {
                continue;
            }
            let Some(limit) = self.brake_of(tab) else {
                continue;
            };
            let share = self.watch.shares.get(&tab.id).filter(|s| s.fresh);
            let Some((provider, root)) = self.account_of(tab) else {
                continue;
            };
            let limits = self.account_limits(provider, &root);
            let resets_at = window(limits, FIVE, FIVE_HOURS, now)
                .2
                .filter(|at| *at > now)
                .unwrap_or(now + FIVE_HOURS);
            let working = tab.running() && tab.activity == Activity::Working;
            let five = share.and_then(|s| s.five);
            if let Some(stop) =
                self.watch
                    .brakes
                    .check(tab.id, five, Some(limit), working, resets_at)
            {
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
        let taken = self.watch.brakes.get(id).is_some_and(|t| t.let_go);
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
        // stop took past the brake.
        let now = self.watch.shares.get(&id).and_then(|s| s.five);
        let trip = Trip {
            share: now.map_or(trip.share, |now| now.max(trip.share)),
            ..trip
        };
        let share = trip.share.floor().clamp(0., 100.) as u8;
        self.attend(id, What::Braked { share, slept }, cx);
        let text = brake::describe(&trip, slept);
        if self.window_active(cx) {
            self.notice(
                Note::Info,
                format!("Braked {name}. {text}"),
                Some(Act::Inbox),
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
            if self.watch.alerted.insert((root, name.clone(), resets_at)) {
                due.push((provider, name, used, resets_at));
            }
        }
        for (provider, name, used, resets_at) in due {
            let who = match provider {
                Provider::Codex => "Codex",
                _ => "Claude",
            };
            let body = format!(
                "{} at {}%. {}",
                window_words(&name),
                used.floor(),
                usage::resets(resets_at, now)
            );
            if self.window_active(cx) {
                self.toast(format!("{who} usage: {body}"), false, cx);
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
        let at = tab.spec.brake?;
        let now = usage::now();
        if let Some(trip) = self.shown_trip(tab.id, now) {
            return Some(match trip.let_go {
                true => "Brake let go until the window resets".into(),
                false => format!("Braked at about {}%", trip.share.floor()),
            });
        }
        let share = self.shown_shares(tab.id, now);
        match share {
            Some(s) if s.fresh && s.five.is_some() => Some(format!("Brake at {at}%")),
            _ if tab.running() => Some(format!("Brake at {at}%, waiting for a usage report")),
            _ => Some(format!("Brake at {at}%")),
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

    // A tab's shares and its trip as they are shown: none from a window
    // that has started over, though nothing has read the tab since.
    pub(super) fn shown_shares(&self, id: u64, now: i64) -> Option<Shares> {
        self.watch.shares.get(&id).map(|s| s.at(now))
    }

    fn shown_trip(&self, id: u64, now: i64) -> Option<&Trip> {
        self.watch.brakes.get(id).filter(|t| t.resets_at > now)
    }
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
fn read(books: &Mutex<HashMap<PathBuf, Book>>, asks: Vec<Ask>, now: i64) -> Vec<Found> {
    let mut books = books.lock().unwrap_or_else(PoisonError::into_inner);
    asks.into_iter()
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
            // A tab's share is every session it ran in the window.
            let tabs = ask
                .tabs
                .iter()
                .filter_map(|(id, ran)| {
                    let paths: Vec<PathBuf> = ran
                        .iter()
                        .filter_map(|session| match ask.provider {
                            Provider::Codex => sessions::rollout(&roots, session),
                            _ => launch::claude_transcript(&roots, session),
                        })
                        .collect();
                    if paths.is_empty() {
                        return None;
                    }
                    let mut spent = 0.;
                    for path in &paths {
                        book.read(path, now);
                        spent += book.spent_by(path, ask.start);
                    }
                    Some((*id, spent))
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
        .collect()
}

#[cfg(test)]
mod tests {
    // Not super::*: that brings in GPUI's own test attribute.
    use super::{
        Ask, FIVE, FIVE_HOURS, Limits, RAN_KEPT, Shares, WEEK, WEEKLY, full_windows, read,
        remember, window, window_words,
    };
    use crate::prefs;
    use crate::usage::{Limit, Window};
    use kennel::provider::Provider;
    use std::collections::HashMap;
    use std::sync::Mutex;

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
    fn a_tab_that_moved_to_a_new_session_counts_both() {
        let tmp = tempfile::tempdir().unwrap();
        let now = kennel::share::now();
        let stamp = |at: i64| {
            let (y, m, d) = kennel::text::civil_from_days(at.div_euclid(86_400));
            let s = at.rem_euclid(86_400);
            format!(
                "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.000Z",
                s / 3600,
                s % 3600 / 60,
                s % 60
            )
        };
        let line = |id: &str, at: i64, input: u64| {
            format!(
                r#"{{"type":"assistant","timestamp":"{}","message":{{"id":"{id}","model":"claude-sonnet-4-5","usage":{{"input_tokens":{input},"output_tokens":0}}}}}}"#,
                stamp(at)
            ) + "\n"
        };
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
        };
        let books = Mutex::new(HashMap::new());
        let found = read(&books, vec![ask(&[new])], now);
        assert_eq!(
            (found[0].total, &found[0].tabs[..]),
            (1000., &[(7, 100.)][..])
        );
        let found = read(&books, vec![ask(&[old, new])], now);
        assert_eq!(found[0].tabs, [(7, 400.)]);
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
