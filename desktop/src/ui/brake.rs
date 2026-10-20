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
use crate::brake::{self, Brakes, Trip, Why};
use crate::notify::{self, News};
use crate::platform::power;
use crate::usage::{self, Limits};

// Each tab's share of its account's windows (kennel::share), and the brakes
// they run into (brake.rs). Transcripts are read only while an agent works,
// and the popover is open, in the background; nothing ticks at rest.

// While a tab with a brake works, its share is read this often; while only
// other tabs work, less often.
const BRAKED_EVERY: Duration = Duration::from_secs(3);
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
}

pub struct Watch {
    // Every account's transcripts as read so far, by its folder. Locked
    // only by the read in the background.
    books: Arc<Mutex<HashMap<PathBuf, Book>>>,
    reading: bool,
    read_at: Option<Instant>,
    pub shares: HashMap<u64, Shares>,
    // The weekly window is read back too once the popover has asked; it is
    // a lot more to read the first time.
    week: bool,
    ticker: Option<Task<()>>,
    pub brakes: Brakes,
    // The last key or click anywhere in kennel.
    input_at: Instant,
    locked: Option<bool>,
    // The windows that had their 80% notification: account, window name,
    // when it resets.
    alerted: HashSet<(PathBuf, String, i64)>,
    // Tabs given esc, until it is clear whether they stopped.
    stopping: HashMap<u64, Task<()>>,
}

impl Default for Watch {
    fn default() -> Watch {
        Watch {
            books: Arc::default(),
            reading: false,
            read_at: None,
            shares: HashMap::new(),
            week: false,
            ticker: None,
            brakes: Brakes::default(),
            input_at: Instant::now(),
            locked: None,
            alerted: HashSet::new(),
            stopping: HashMap::new(),
        }
    }
}

// What one account's read is asked for: its folder, which windows, and the
// sessions of its tabs.
struct Ask {
    root: PathBuf,
    provider: Provider,
    since: i64,
    five: i64,
    week: i64,
    tabs: Vec<(u64, String)>,
}

// What it found: the weight of every session of the account in each
// window, each tab's, and for Codex the newest rate limits.
struct Found {
    root: PathBuf,
    provider: Provider,
    five: f64,
    week: f64,
    tabs: Vec<(u64, f64, f64)>,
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
        if self.watch.ticker.is_some() || !self.any_working() {
            return;
        }
        self.watch.ticker = Some(cx.spawn(async move |this, cx| {
            loop {
                let next = this.update(cx, |this, cx| {
                    this.read_shares(cx);
                    let next = this.watch_again();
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

    fn any_working(&self) -> bool {
        self.kennel.tabs.iter().any(|tab| {
            tab.running() && tab.activity == Activity::Working && self.account_of(tab).is_some()
        })
    }

    // How long until the next look, or None to stop looking.
    fn watch_again(&self) -> Option<Duration> {
        if !self.any_working() {
            return None;
        }
        let braked = self.kennel.tabs.iter().any(|tab| {
            tab.running() && tab.activity == Activity::Working && self.brake_of(tab).is_some()
        });
        Some(if braked { BRAKED_EVERY } else { WATCH_EVERY })
    }

    // The popover wants the weekly shares too.
    pub(super) fn read_week(&mut self, cx: &mut Context<Workspace>) {
        self.watch.week = true;
        self.read_shares(cx);
    }

    // Reads what the accounts' transcripts gained, in the background, then
    // works out the shares and checks the brakes and the 80% alerts.
    pub(super) fn read_shares(&mut self, cx: &mut Context<Workspace>) {
        // A status line can report several times a second while claude
        // streams; one read a second is plenty.
        let soon = self
            .watch
            .read_at
            .is_some_and(|at| at.elapsed() < READ_GAP);
        if self.watch.reading || soon {
            return;
        }
        self.watch.read_at = Some(Instant::now());
        let asks = self.asks();
        if asks.is_empty() {
            return;
        }
        self.watch.reading = true;
        let books = self.watch.books.clone();
        let ask_lock = self.prefs.away_brake.is_some();
        cx.spawn(async move |this, cx| {
            let locked = if ask_lock { power::locked().await } else { None };
            let found = cx
                .background_spawn(async move { read(&books, asks, usage::now()) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.watch.reading = false;
                this.watch.locked = locked;
                this.found(found, cx);
            });
        })
        .detach();
    }

    // One ask per account that has a claude or codex tab.
    fn asks(&self) -> Vec<Ask> {
        let now = usage::now();
        let mut asks: Vec<Ask> = Vec::new();
        for tab in &self.kennel.tabs {
            let Some((provider, root)) = self.account_of(tab) else {
                continue;
            };
            let session = self
                .usage
                .reported_session(tab.id)
                .or(tab.spec.session.as_deref())
                .map(String::from);
            let at = match asks.iter().position(|a| a.root == root) {
                Some(at) => at,
                None => {
                    let limits = self.account_limits(provider, &root);
                    let five = window(limits, FIVE, FIVE_HOURS, now).0;
                    let week = window(limits, WEEKLY, WEEK, now).0;
                    let since = if self.watch.week { five.min(week) } else { five };
                    asks.push(Ask {
                        root,
                        provider,
                        since,
                        five,
                        week,
                        tabs: Vec::new(),
                    });
                    asks.len() - 1
                }
            };
            if let Some(session) = session {
                asks[at].tabs.push((tab.id, session));
            }
        }
        // Only accounts where something can have changed: a tab of theirs
        // runs, or the popover shows them all.
        let all = matches!(self.overlay, Some(Overlay::Usage));
        asks.retain(|ask| {
            all || ask.tabs.iter().any(|(id, _)| {
                self.kennel.by_id(*id).is_some_and(|t| t.running())
            })
        });
        asks
    }

    fn found(&mut self, found: Vec<Found>, cx: &mut Context<Workspace>) {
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
        let mut shares = HashMap::new();
        for f in &found {
            let limits = self.account_limits(f.provider, &f.root);
            let (_, five_used, _) = window(limits, FIVE, FIVE_HOURS, now);
            let (_, week_used, _) = window(limits, WEEKLY, WEEK, now);
            let fresh = limits.is_some_and(|l| now - l.as_of <= FRESH);
            for &(id, five, week) in &f.tabs {
                let five = five_used.and_then(|used| share::share(five, f.five, used));
                let week = week_used.and_then(|used| share::share(week, f.week, used));
                shares.insert(id, Shares { five, week, fresh });
            }
        }
        // Tabs of accounts not read this time keep what they had.
        let changed = shares
            .iter()
            .any(|(id, s)| self.watch.shares.get(id) != Some(s));
        self.watch.shares.extend(shares);
        self.check_brakes(cx);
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
            if let Some(trip) = self
                .watch
                .brakes
                .check(tab.id, five, Some(limit), working, resets_at)
            {
                trips.push((tab.id, trip));
            }
        }
        for (id, trip) in trips {
            self.trip(id, trip, cx);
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
        let slept = tab.running() && tab.activity == Activity::Working;
        let name = fit(&tab.name(), 24);
        if slept {
            self.brake_sleep(id, cx);
        }
        let share = trip.share.floor().clamp(0., 100.) as u8;
        self.attend(id, What::Braked { share, slept }, cx);
        let text = brake::describe(&trip, slept);
        if self.window_active(cx) {
            self.notice(Note::Info, format!("Braked {name}. {text}"), Some(Act::Inbox), cx);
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
        accounts.extend(self.usage.codex.keys().map(|r| (Provider::Codex, r.clone())));
        let mut full = Vec::new();
        for (provider, root) in accounts {
            let Some(limits) = self.account_limits(provider, &root) else {
                continue;
            };
            for limit in &limits.limits {
                let Some(resets_at) = limit.window.resets_at.filter(|at| *at > now) else {
                    continue;
                };
                if limit.window.used >= ALERT {
                    let key = (root.clone(), limit.name.clone(), resets_at);
                    full.push((key, provider, limit.window.used));
                }
            }
        }
        let mut due = Vec::new();
        for ((root, name, resets_at), provider, used) in full {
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
        if let Some(trip) = self.watch.brakes.get(tab.id) {
            return Some(match trip.let_go {
                true => "Brake let go until the window resets".into(),
                false => format!("Braked at about {}%", trip.share.floor()),
            });
        }
        let share = self.watch.shares.get(&tab.id);
        match share {
            Some(s) if s.fresh && s.five.is_some() => Some(format!("Brake at {at}%")),
            _ if tab.running() => Some(format!("Brake at {at}%, waiting for a usage report")),
            _ => Some(format!("Brake at {at}%")),
        }
    }

    // On the row: "Braked", true, or the tab's share once it is worth a
    // look.
    pub(super) fn share_row_mark(&self, tab: &Tab) -> Option<(String, bool)> {
        if self.watch.brakes.get(tab.id).is_some_and(|t| !t.let_go) {
            return Some(("Braked".into(), true));
        }
        let five = self.watch.shares.get(&tab.id)?.five?;
        (five >= WORTH_SHOWING).then(|| (format!("~{}%", five.round()), false))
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
            book.refresh(&ask.root, ask.since, now);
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
            let tabs = ask
                .tabs
                .iter()
                .filter_map(|(id, session)| {
                    let path = match ask.provider {
                        Provider::Codex => sessions::rollout(&roots, session)?,
                        _ => launch::claude_transcript(&roots, session)?,
                    };
                    book.read(&path, now);
                    Some((
                        *id,
                        book.spent_by(&path, ask.five),
                        book.spent_by(&path, ask.week),
                    ))
                })
                .collect();
            Found {
                five: book.spent(ask.five),
                week: book.spent(ask.week),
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
    use super::{FIVE, FIVE_HOURS, Limits, WEEK, WEEKLY, window, window_words};
    use crate::prefs;
    use crate::usage::{Limit, Window};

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
        assert_eq!(window(Some(&limits), WEEKLY, WEEK, 500), (400, None, Some(400)));
        assert_eq!(window(None, FIVE, FIVE_HOURS, 500), (500 - FIVE_HOURS, None, None));
        assert_eq!(window_words(FIVE), "5-hour window");
        assert_eq!(window_words(WEEKLY), "Weekly limit");
    }

    #[test]
    fn away_after_comes_from_the_settings() {
        assert!(prefs::AWAY_AFTER.contains(&prefs::Prefs::default().away_after));
    }
}
