use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use kennel::folders::{OWN_ACCOUNT, Place};
use kennel::launch::Launch;
use kennel::paths::tilde;
use kennel::provider::Provider;

use super::brake::{ALERT, FIVE, FULL, Shares, WEEKLY, forecast_note};
use super::controls::{
    Tone, action_tooltip, divider, ghost_sm, icon, popover_surface, progress_bar, quiet_tag,
    ringed, tooltip, tooltip_delay,
};
use super::marks;
use super::sidebar::FOOTER;
use super::style::px;
use super::style::{
    H_BADGE, H_BAR, H_CTRL_SM, H_LIMIT_ROW, H_MENU_ITEM, ICON, R_SM, R_XS, S2, S4, S6, S8, S12,
    Type, TypeExt, W_LIMIT_FIGURE, W_LIMIT_NAME, W_LIMIT_RESET, W_USAGE,
};
use super::theme::{self, Tokens};
use super::workspace::{Overlay, Workspace};
use crate::actions::{OVERLAY, ShowUsage};
use crate::app::Tab;
use crate::doorbell;
use crate::procs;
use crate::statusline;
use crate::usage::{self, Limit, Limits, Report};

// Codex is asked at most this often, and only while the popover is open.
const CODEX_EVERY: Duration = Duration::from_secs(5 * 60);
// Figures older than this are drawn quiet, as what the account said then
// rather than what it says now: a 5-hour window moves a lot in half an hour.
const STALE: i64 = 30 * 60;
// A share's column in the tabs list ("100%", "5-hour"), so the figures
// line up under their headings.
const W_SHARE: f32 = W_LIMIT_RESET;
// The tabs listed before the rest fold into "4 more tabs".
const TOP_TABS: usize = 5;
// Just under the sidebar's header, where the awake count sits.
const AT: (f32, f32) = (8., 46.);
// Clear of what opened it: the awake count above, the meter below.
const GAP: f32 = S4;

// What kennel knows of Claude and Codex usage, by account: the folder
// claude or codex keeps its config in (see kennel::launch::Roots).
// A tab's run as its first report found it: the claude account kennel
// started it on, its first process, and how long the session had waited on
// the API by then, which a resumed session carries over from before.
#[derive(Clone, Debug, PartialEq)]
struct Run {
    account: PathBuf,
    pid: Option<u32>,
    first_api_ms: f64,
}

#[derive(Default)]
pub struct UsageState {
    // The last status line report of each claude tab.
    tabs: HashMap<u64, Report>,
    // The tab's first process when it last reported, so a report from
    // before the tab slept, woke or started again isn't taken for now.
    reported_by: HashMap<u64, u32>,
    // When each tab's last report came.
    reported_at: HashMap<u64, Instant>,
    // When each tab's rate limits were last new (Report::api_ms).
    news_at: HashMap<u64, i64>,
    // Each tab's run as its first report found it (Run).
    runs: HashMap<u64, Run>,
    // From claude tabs' status lines, by the newest report.
    live: HashMap<PathBuf, Limits>,
    // What Claude Code cached in .claude.json.
    pub(super) cached: HashMap<PathBuf, Limits>,
    // From codex app-server, or the newest rollout (ui/brake.rs).
    pub(super) codex: HashMap<PathBuf, Limits>,
    // When each codex account was last asked, the ones asked that haven't
    // answered yet, and the ones whose last ask failed.
    asked: HashMap<PathBuf, Instant>,
    asking: HashSet<PathBuf>,
    failed: HashSet<PathBuf>,
    // The meter's lines, worked out once a frame (Workspace::plan_meter).
    meter: Vec<MeterSlot>,
    // Whether the meter at the sidebar's foot opened the popover, which
    // then opens above it; else it hangs under the header.
    from_meter: bool,
    // "4 more tabs" was clicked, until the popover opens again.
    all_tabs: bool,
}

impl UsageState {
    // The session a claude tab's status line last named: the one running,
    // which may have moved on from the one the tab was started with.
    pub(super) fn reported_session(&self, tab: u64) -> Option<&str> {
        self.tabs.get(&tab)?.session.as_deref()
    }

    // A tab's report, from `pid`, its first process when it came.
    pub(super) fn keep_report(&mut self, report: Report, pid: Option<u32>) {
        match pid {
            Some(pid) => self.reported_by.insert(report.tab, pid),
            None => self.reported_by.remove(&report.tab),
        };
        self.reported_at.insert(report.tab, Instant::now());
        self.tabs.insert(report.tab, report);
    }

    // When the figures in a tab's report are from: now, unless it is the
    // same session's as the tab's last report, with no answer from the API
    // since and the same figures, and then whenever those were new. Claude
    // runs its status line again on a timer, a key or a mode change too, and
    // taking each of those for news would show hours-old figures as current.
    pub(super) fn news_at(&mut self, report: &Report, now: i64) -> i64 {
        let repeat = self.tabs.get(&report.tab).is_some_and(|before| {
            before.session == report.session
                && before.api_ms.is_some()
                && before.api_ms == report.api_ms
                && before.five_hour == report.five_hour
                && before.seven_day == report.seven_day
        });
        if repeat && let Some(&at) = self.news_at.get(&report.tab) {
            return at;
        }
        self.news_at.insert(report.tab, now);
        now
    }

    // Keeps the run a report comes from, on `account`, from `pid`: a new
    // one when the tab started again or runs on another account now.
    fn note_run(&mut self, report: &Report, account: &Path, pid: Option<u32>) {
        let same = self
            .runs
            .get(&report.tab)
            .is_some_and(|run| run.pid == pid && run.account == account);
        if !same {
            let run = Run {
                account: account.to_path_buf(),
                pid,
                first_api_ms: report.api_ms.unwrap_or(0.),
            };
            self.runs.insert(report.tab, run);
        }
    }

    // Whether a claude tab on the account has had an answer whose status
    // line came with no limits: an API key's, which has none to report. Only
    // an answer in the run kennel heard counts: a resumed session's first
    // report carries the time it waited on the API before, and no limits
    // yet, on a plan that has them too.
    fn answered_without_limits(&self, account: &Path) -> bool {
        self.tabs.values().any(|report| {
            let Some(run) = self.runs.get(&report.tab) else {
                return false;
            };
            let answered = report.api_ms.is_some_and(|ms| ms > run.first_api_ms);
            let none = report.five_hour.is_none() && report.seven_day.is_none();
            run.account == account && answered && none
        })
    }

    // Codex at `dir` is asked now.
    fn ask(&mut self, dir: PathBuf, now: Instant) {
        self.asked.insert(dir.clone(), now);
        self.asking.insert(dir);
    }

    // Codex at `dir` answered, or (`ok` false) failed to.
    fn answered(&mut self, dir: &Path, ok: bool) {
        self.asking.remove(dir);
        if ok {
            self.failed.remove(dir);
        } else {
            self.failed.insert(dir.to_path_buf());
        }
    }

    // The same, only if it was named since `pid`, the tab's first process
    // now, started.
    pub(super) fn reported_since(&self, tab: u64, pid: u32) -> Option<&str> {
        if self.reported_by.get(&tab) != Some(&pid) {
            return None;
        }
        self.reported_session(tab)
    }

    pub(super) fn reported_at(&self, tab: u64) -> Option<Instant> {
        self.reported_at.get(&tab).copied()
    }
}

// The claude account a tab's usage reports count for: the one kennel
// started its run on, and only for a claude tab that runs the bridge. Any
// other tab's program reporting would be passing on a token it read.
fn reports_for(tab: &Tab) -> Option<&std::path::Path> {
    let bridged = tab.spec.provider == Provider::Claude && tab.spec.agent.is_none();
    tab.started_on().filter(|_| bridged)
}

impl Workspace {
    // Claude tabs kennel starts run its status line bridge, unless the
    // settings say not to. Agents and shells are left alone.
    pub(super) fn add_usage_bridge(&self, index: usize, launch: &mut Launch) {
        let tab = &self.kennel.tabs[index];
        if !self.prefs.claude_usage
            || tab.spec.provider != Provider::Claude
            || tab.spec.agent.is_some()
        {
            return;
        }
        let Some(exe) = statusline::exe() else {
            return;
        };
        let config = self.kennel.tab_roots(tab).claude;
        let own = statusline::own_status_line(&config, &tab.spec.cwd);
        let state = self.kennel.state_dir();
        let socket = doorbell::socket(state);
        statusline::bridge(launch, &exe, tab.id, &socket, own.as_ref(), state);
    }

    // A claude tab's status line said something. Its token says which tab
    // run it is, and the account is the one kennel started that run on,
    // never the one the report names. One with a token no running tab has,
    // or from a run kennel started on no claude account (a shell tab, whose
    // programs could only be passing on another tab's token), is dropped.
    // The token keeps reports apart, not a program set on lying: anything
    // running as you can read another tab's environment.
    pub fn heard_usage(&mut self, token: &str, mut report: Report, cx: &mut Context<Workspace>) {
        let Some(tab) = self.tab_with_token(token) else {
            return;
        };
        let Some(account) = self.kennel.by_id(tab).and_then(reports_for) else {
            return;
        };
        let account = account.to_path_buf();
        report.tab = tab;
        self.keep_usage(report, account, cx);
    }

    // A tab's report, for the claude account `account`.
    pub(super) fn keep_usage(
        &mut self,
        report: Report,
        account: PathBuf,
        cx: &mut Context<Workspace>,
    ) {
        let at = self.usage.news_at(&report, usage::now());
        let account_for_run = account.clone();
        let fresh = report.limits(at);
        if let Some(limits) = &fresh {
            let known = self.usage.live.get(&account);
            // One tab's old figures, said again, never take the place of
            // newer ones another tab of the account heard.
            if known.is_none_or(|known| known.as_of <= at) {
                let limits = limits.clone().over(known);
                self.usage.live.insert(account, limits);
            }
        }
        let shown = matches!(self.overlay, Some(Overlay::Usage))
            || self.kennel.tab().is_some_and(|t| t.id == report.tab);
        let pid = self
            .kennel
            .tabs
            .iter()
            .find(|t| t.id == report.tab)
            .and_then(|t| t.view()?.read(cx).pid());
        self.usage.note_run(&report, &account_for_run, pid);
        self.usage.keep_report(report, pid);
        // New percentages: the shares laid over them, the brakes and the
        // alerts look again. The sidebar's meter shows the active tab's.
        if fresh.is_some() {
            self.read_shares(cx);
            self.check_alerts(cx);
            self.watch_usage(cx);
            cx.notify();
        } else if shown {
            cx.notify();
        }
    }

    // "context 34% full, $1.20 this session", for a claude tab's header.
    pub(super) fn tab_usage(&self, tab: &Tab) -> Option<String> {
        if !tab.running() {
            return None;
        }
        self.usage.tabs.get(&tab.id)?.describe()
    }

    pub(super) fn show_usage(
        &mut self,
        _: &ShowUsage,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        match self.overlay {
            Some(Overlay::Usage) => self.close_overlay(window, cx),
            _ => {
                if self.make_way(window, cx) {
                    self.open_usage(window, cx);
                }
            }
        }
    }

    pub(super) fn open_usage(&mut self, window: &mut Window, cx: &mut Context<Workspace>) {
        self.open_usage_at(false, window, cx);
    }

    // `meter`: the meter at the sidebar's foot opened it, so it rises from
    // there instead of hanging from the header.
    fn open_usage_at(&mut self, meter: bool, window: &mut Window, cx: &mut Context<Workspace>) {
        self.usage.from_meter = meter;
        self.usage.all_tabs = false;
        self.open_overlay(Overlay::Usage, window, cx);
        self.read_usage(cx);
        // Each tab's share, the weekly window's too while it is open.
        self.read_shares(cx);
    }

    // The popover's Refresh: every account read again now, codex asked
    // whatever CODEX_EVERY says.
    fn refresh_usage(&mut self, cx: &mut Context<Workspace>) {
        self.usage.asked.clear();
        self.read_usage(cx);
        self.read_shares(cx);
        cx.notify();
    }

    // Reads Claude Code's cache for every claude account, and asks codex
    // for every codex account not asked in the last CODEX_EVERY. All of it
    // reads files or waits on codex, so it runs in the background.
    fn read_usage(&mut self, cx: &mut Context<Workspace>) {
        let home = self.kennel.home.clone();
        let accounts = self.kennel.accounts();
        let claude = self.claude_accounts();
        cx.spawn(async move |this, cx| {
            let read = cx
                .background_spawn(async move {
                    claude
                        .into_iter()
                        .filter_map(|dir| {
                            let file = usage::claude_state_file(&dir, &home);
                            Some((dir, usage::read_claude_cache(&file)?))
                        })
                        .collect::<Vec<_>>()
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.usage.cached.extend(read);
                this.check_alerts(cx);
                cx.notify();
            });
        })
        .detach();

        let now = Instant::now();
        let mut codex: Vec<PathBuf> = Vec::new();
        for roots in accounts {
            let due = self
                .usage
                .asked
                .get(&roots.codex)
                .is_none_or(|at| now.duration_since(*at) >= CODEX_EVERY);
            if due && roots.codex.is_dir() && !codex.contains(&roots.codex) {
                codex.push(roots.codex);
            }
        }
        for dir in codex {
            self.usage.ask(dir.clone(), now);
            cx.spawn(async move |this, cx| {
                let asked = dir.clone();
                let (ok, limits) = cx
                    .background_spawn(async move {
                        match usage::ask_codex("codex", &asked, usage::CODEX_WAIT) {
                            Ok(limits) => (true, Some(limits)),
                            Err(_) => (false, usage::codex_rollouts(&asked)),
                        }
                    })
                    .await;
                let _ = this.update(cx, |this, cx| {
                    this.usage.answered(&dir, ok);
                    if let Some(limits) = limits {
                        // An old rollout never hides a newer answer.
                        let older = this
                            .usage
                            .codex
                            .get(&dir)
                            .is_none_or(|known| known.as_of <= limits.as_of);
                        if older {
                            this.usage.codex.insert(dir, limits);
                        }
                    }
                    this.check_alerts(cx);
                    cx.notify();
                });
            })
            .detach();
        }
    }

    // Every claude account kennel starts tabs in, and any a status line
    // reported from.
    pub(super) fn claude_accounts(&self) -> Vec<PathBuf> {
        let mut dirs: Vec<PathBuf> = Vec::new();
        let known = self.kennel.accounts().into_iter().map(|r| r.claude);
        for dir in known.chain(self.usage.live.keys().cloned()) {
            if !dirs.contains(&dir) {
                dirs.push(dir);
            }
        }
        dirs
    }

    // The newer of what the status lines said and what the cache holds.
    pub(super) fn claude_limits(&self, account: &PathBuf) -> Option<&Limits> {
        let live = self.usage.live.get(account);
        let cached = self.usage.cached.get(account);
        match (live, cached) {
            (Some(l), Some(c)) => Some(if c.as_of > l.as_of { c } else { l }),
            (l, c) => l.or(c),
        }
    }

    // The plan of a claude account: the status line never says it, so it
    // comes from what Claude Code cached, kept even once a tab's newer
    // figures are the ones shown.
    pub(super) fn claude_plan(&self, account: &PathBuf) -> Option<String> {
        claude_plan(self.usage.live.get(account), self.usage.cached.get(account))
    }

    // What the account at `dir` goes by in kennel: the name given it, else
    // "default" for kennel's own, else its folder.
    pub(super) fn account_name(&self, provider: Provider, dir: &Path) -> String {
        let labels = self.kennel.labels();
        if let Some(name) = labels.name_of(provider, dir) {
            return name.to_string();
        }
        if labels.own(provider).is_none_or(|own| own == dir) {
            return OWN_ACCOUNT.to_string();
        }
        tilde(dir, &self.kennel.home)
    }

    // Every codex account kennel starts tabs in (an awake tab's on one
    // nothing sends codex to any more too), and any it has figures for.
    fn codex_accounts(&self) -> Vec<PathBuf> {
        let mut dirs: Vec<PathBuf> = Vec::new();
        let known = self.kennel.accounts().into_iter().map(|r| r.codex);
        for dir in known.chain(self.usage.codex.keys().cloned()) {
            if !dirs.contains(&dir) {
                dirs.push(dir);
            }
        }
        dirs.sort();
        dirs
    }

    // What kennel knows of the limits of the account a tab runs on.
    pub(super) fn limits_of(&self, tab: &Tab) -> Option<&Limits> {
        let roots = self.kennel.tab_roots(tab);
        match tab.spec.provider {
            Provider::Claude => self.claude_limits(&roots.claude),
            Provider::Codex => self.usage.codex.get(&roots.codex),
            Provider::Shell => None,
        }
    }

    // There in the frame it opens and gone in the frame it closes, like a
    // menu.
    pub(super) fn render_usage(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> AnyElement {
        let t = theme::tokens(cx).clone();
        if !matches!(self.overlay, Some(Overlay::Usage)) {
            return Empty.into_any_element();
        }
        let popover = self.usage_popover(&t, window, cx);
        div()
            .id("usage-catcher")
            .absolute()
            .inset_0()
            // A click outside only closes it. Without stopping it here, the
            // awake count under the click still takes it as a click and
            // opens the popover again on mouse up.
            .on_any_mouse_down(cx.listener(|this, _, window, cx| {
                this.close_overlay(window, cx);
                cx.stop_propagation();
            }))
            .child(deferred(popover))
            .into_any_element()
    }

    // The popover in its place, with the focus and the clicks.
    fn usage_popover(
        &self,
        t: &Tokens,
        window: &Window,
        cx: &mut Context<Workspace>,
    ) -> AnyElement {
        let now = usage::now();
        let claude: Vec<(PathBuf, Option<&Limits>)> = self
            .claude_accounts()
            .into_iter()
            .map(|dir| {
                let limits = self.claude_limits(&dir);
                (dir, limits)
            })
            .collect();
        let (open, open_dir) = self.meter_account();
        let open_claude = (open == Provider::Claude).then_some(open_dir.as_path());
        let with_figures: Vec<(&Path, bool)> = claude
            .iter()
            .map(|(dir, limits)| (dir.as_path(), limits.is_some()))
            .collect();
        let mut sections: Vec<(Provider, PathBuf, AnyElement)> = Vec::new();
        for i in claude_sections(&with_figures, open_claude) {
            let (dir, limits) = &claude[i];
            let body = match limits {
                Some(limits) => {
                    let mut rows = limits_rows(limits, self.forecast(dir, now), now, t);
                    let (text, tip) = updated_note(Provider::Claude, limits, false, now);
                    rows.push(updated_line(sections.len(), text, tip, t));
                    rows
                }
                None => {
                    let why = if !self.prefs.claude_usage {
                        "Turn on “Show Claude usage” in Settings › Background"
                    } else if self.usage.answered_without_limits(dir) {
                        "No plan limits for this account"
                    } else {
                        "Nothing yet. It shows once a claude tab on this account gets an answer"
                    };
                    vec![note(why, t)]
                }
            };
            let label = self.account_name(Provider::Claude, dir);
            let plan = self.claude_plan(dir);
            let block = account_block(Provider::Claude, label, plan, body, t);
            sections.push((Provider::Claude, dir.clone(), block));
        }

        // Every codex account with figures, being asked, or whose last ask
        // failed.
        let mut codex: Vec<&PathBuf> = self.usage.codex.keys().collect();
        for dir in self.usage.asking.iter().chain(&self.usage.failed) {
            if !codex.contains(&dir) {
                codex.push(dir);
            }
        }
        codex.sort();
        for dir in codex {
            let failed = self.usage.failed.contains(dir);
            let body = match self.usage.codex.get(dir) {
                Some(limits) => {
                    let mut rows = limits_rows(limits, self.forecast(dir, now), now, t);
                    let (text, tip) = updated_note(Provider::Codex, limits, failed, now);
                    rows.push(updated_line(sections.len(), text, tip, t));
                    rows
                }
                None if self.usage.asking.contains(dir) => vec![note("Asking codex…", t)],
                None => vec![note("Codex didn't answer. Refresh asks again", t)],
            };
            let label = self.account_name(Provider::Codex, dir);
            let plan = self.usage.codex.get(dir).and_then(|l| l.plan.clone());
            let block = account_block(Provider::Codex, label, plan, body, t);
            sections.push((Provider::Codex, dir.clone(), block));
        }
        sections.sort_by_key(|(provider, dir, _)| section_rank(*provider, dir, open, &open_dir));
        let mut sections: Vec<AnyElement> = sections.into_iter().map(|(_, _, s)| s).collect();
        sections.extend(self.tabs_section(t, cx));
        sections.push(self.foot(t, cx));

        // Its blocks 12 px in from the panel's 4 px padding, with a
        // menu's separator between them, and what can be clicked as a
        // menu's lines, edge to edge inside the padding. How old an
        // account's figures are, and where they come from, is said quietly
        // under its own lines.
        let mut blocks: Vec<AnyElement> = Vec::new();
        for (i, section) in sections.into_iter().enumerate() {
            if i > 0 {
                blocks.push(separator(t));
            }
            blocks.push(section);
        }
        let popover = popover_surface(t).w(px(W_USAGE)).children(blocks);
        let popover = popover
            .id("usage")
            .key_context(OVERLAY)
            .track_focus(&self.overlay_focus)
            .tab_group()
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
        // Opened from the meter, it rises from just above it, its left
        // edge on the meter's. Else top left, just under the header,
        // whether the awake count or the key opened it.
        let at = if self.usage.from_meter && self.meter_height() > 0. {
            let top = window.viewport_size().height - px(FOOTER + self.meter_height());
            anchored()
                .anchor(Anchor::BottomLeft)
                .position(point(px(S8), top - px(GAP)))
        } else {
            anchored().position(point(px(AT.0), px(AT.1 + GAP)))
        };
        at.snap_to_window_with_margin(px(S8))
            .child(popover)
            .into_any_element()
    }

    // Which tab took how much of its account's windows, most first, with
    // its brake: the TOP_TABS that took most, and a line for the rest.
    // Only tabs that took something, or have a brake, are listed; a click
    // goes to the tab.
    fn tabs_section(&self, t: &Tokens, cx: &mut Context<Workspace>) -> Option<AnyElement> {
        let tabs: Vec<(&Tab, Shares)> = self
            .kennel
            .tabs
            .iter()
            .filter_map(|tab| {
                let shares = self.shown_shares(tab.id, usage::now()).unwrap_or_default();
                let took = [shares.five, shares.week]
                    .into_iter()
                    .flatten()
                    .any(|s| s >= 0.5);
                // A tab the reserve or the loop stop stopped says so too.
                let braked = self.watch.brakes.get(tab.id).is_some();
                (took || braked || tab.spec.brake.is_some()).then_some((tab, shares))
            })
            .collect();
        if tabs.is_empty() {
            return None;
        }
        let (tabs, hidden) = top_tabs(tabs, self.usage.all_tabs);
        // With tabs of one agent on more than one account, each says whose,
        // so its share isn't read against the other account's figures.
        let in_use: Vec<(Provider, PathBuf)> = self
            .kennel
            .tabs
            .iter()
            .filter_map(|tab| self.account_of(tab))
            .collect();
        let account_of = |tab: &Tab| {
            let (provider, dir) = self.account_of(tab)?;
            let several = in_use.iter().any(|(p, d)| *p == provider && *d != dir);
            several.then(|| self.account_name(provider, &dir))
        };
        let hover = t.hover;
        let mut rows: Vec<AnyElement> = tabs
            .into_iter()
            .map(|(tab, shares)| {
                let id = tab.id;
                let brake = self.brake_note(tab);
                let account = account_of(tab);
                div()
                    .id(("usage-tab", id))
                    .flex()
                    .flex_col()
                    .justify_center()
                    .min_h(px(H_CTRL_SM))
                    .mx(px(-S12))
                    .px(px(S12))
                    .py(px(S2))
                    .rounded(px(R_XS))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(S8))
                            .child(
                                div()
                                    .flex()
                                    .flex_1()
                                    .min_w_0()
                                    .items_baseline()
                                    .gap(px(S4))
                                    .child(
                                        div()
                                            .min_w_0()
                                            .truncate()
                                            .typ(Type::Body)
                                            .text_color(t.text_primary)
                                            .child(tab.name()),
                                    )
                                    .children(account.map(|account| {
                                        div()
                                            .flex_none()
                                            .typ(Type::Small)
                                            .text_color(t.text_muted)
                                            .child(format!("· {account}"))
                                    })),
                            )
                            .child(share_figure(shares.five, t))
                            .child(share_figure(shares.week, t)),
                    )
                    .children(brake.map(|brake| {
                        div()
                            .flex()
                            .items_center()
                            .gap(px(S6))
                            .typ(Type::Small)
                            .text_color(t.text_muted)
                            .child(icon("icons/pause.svg", ICON, t.text_muted))
                            .child(brake)
                    }))
                    .map(|el| {
                        ringed(el, Role::Button, format!("Go to {}", tab.name()), t)
                            .hover(move |s| s.bg(hover))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.close_overlay(window, cx);
                                if let Some(index) = this.kennel.index_of(id) {
                                    this.show(index, window, cx);
                                }
                            }))
                    })
                    .into_any_element()
            })
            .collect();
        if hidden > 0 {
            let label = match hidden {
                1 => "1 more tab".to_string(),
                n => format!("{n} more tabs"),
            };
            rows.push(
                div()
                    .id("usage-more-tabs")
                    .flex()
                    .items_center()
                    .h(px(H_CTRL_SM))
                    .mx(px(-S12))
                    .px(px(S12))
                    .rounded(px(R_XS))
                    .typ(Type::Small)
                    .text_color(t.text_secondary)
                    .child(label.clone())
                    .map(|el| {
                        ringed(el, Role::Button, format!("Show {label}"), t)
                            .hover(move |s| s.bg(hover))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.usage.all_tabs = true;
                                cx.notify();
                            }))
                    })
                    .into_any_element(),
            );
        }
        let column = |name: &'static str| {
            div()
                .flex_none()
                .w(px(W_SHARE))
                .text_right()
                .typ(Type::Small)
                .text_color(t.text_muted)
                .child(name)
        };
        // How the shares are worked out is the heading's tooltip, not a
        // paragraph under the list.
        let heading = div()
            .id("usage-tabs-heading")
            .flex()
            .items_center()
            .gap(px(S8))
            .h(px(H_BADGE))
            .child(heading("Tabs", t).flex_1())
            .child(column("5-hour"))
            .child(column("Weekly"))
            .tooltip(tooltip(
                "Estimates from each session's tokens. The plans don't publish how they count",
                None,
            ))
            .tooltip_show_delay(tooltip_delay());
        Some(
            block()
                .child(heading.mb(px(S2)))
                .children(rows)
                .into_any_element(),
        )
    }

    // The foot: kennel's memory and its tabs', the way to put idle ones to
    // sleep, then Refresh and the way to the library's usage view, which
    // has every session on the machine and not only the tabs.
    fn foot(&self, t: &Tokens, cx: &mut Context<Workspace>) -> AnyElement {
        let kennel = self.meter_own().map(procs::size);
        let agents: u64 = self
            .kennel
            .tabs
            .iter()
            .filter_map(|tab| self.memory(tab, cx))
            .sum();
        let running = self.kennel.running_count();
        let hover = t.hover;
        let memory = memory_text(
            kennel.as_deref(),
            (running > 0).then(|| (running, procs::size(agents))),
        );
        let mut memory_row = div().flex().items_center().gap(px(S8)).h(px(H_CTRL_SM));
        // Nothing running: nothing to go to and nothing to put to sleep.
        if running == 0 {
            memory_row = memory_row.child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .typ(Type::Small)
                    .tabular_nums()
                    .text_color(t.text_secondary)
                    .child(memory),
            );
        } else {
            // The running tabs are a way to them: the quick switcher, which
            // lists every tab with its state.
            let tabs = line("usage-memory", t)
                .flex_1()
                .min_w_0()
                .h(px(H_CTRL_SM))
                .mx(px(-S12))
                .typ(Type::Small)
                .tabular_nums()
                .text_color(t.text_secondary)
                .child(div().min_w_0().truncate().child(memory))
                .map(|el| {
                    ringed(el, Role::Button, "Go to a tab", t)
                        .hover(move |s| s.bg(hover))
                        .tooltip(action_tooltip("Go to a tab", "quick-switch"))
                        .tooltip_show_delay(tooltip_delay())
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.close_overlay(window, cx);
                            this.open_switcher(window, cx);
                        }))
                });
            let sleep = ghost_sm("usage-sleep", Role::Button, "Sleep idle tabs", t)
                .mr(px(-S6))
                .child("Sleep idle")
                .tooltip(action_tooltip("Sleep idle tabs", "sleep-idle"))
                .tooltip_show_delay(tooltip_delay())
                .on_click(cx.listener(|this, _, window, cx| {
                    this.close_overlay(window, cx);
                    this.sleep_idle_tabs(window, cx);
                }));
            memory_row = memory_row.child(tabs).child(sleep);
        }
        let label = format!("Last {} days…", self.shelf.usage_days());
        let history = ghost_sm("usage-history", Role::Button, label.clone(), t)
            .mr(px(-S6))
            .child(label)
            .tooltip(tooltip("Which project and session used the most", None))
            .tooltip_show_delay(tooltip_delay())
            .on_click(cx.listener(|this, _, window, cx| {
                this.show_usage_history(window, cx);
            }));
        // Only codex answers when asked. Claude's figures come with a claude
        // tab's answers, which nothing kennel may do brings sooner, so
        // without a codex account there is nothing for Refresh to do, and
        // each Claude block says how its figures update instead.
        let asking = !self.usage.asking.is_empty();
        let refresh_label = if asking { "Refreshing…" } else { "Refresh" };
        let refresh = (!self.usage.asked.is_empty()).then(|| {
            ghost_sm("usage-refresh", Role::Button, refresh_label, t)
                .child(refresh_label)
                .tooltip(tooltip("Ask codex for its limits again", None))
                .tooltip_show_delay(tooltip_delay())
                .when(!asking, |el| {
                    el.on_click(cx.listener(|this, _, _, cx| this.refresh_usage(cx)))
                })
        });
        let foot_row = div()
            .flex()
            .items_center()
            .gap(px(S8))
            .h(px(H_CTRL_SM))
            .child(div().flex_1())
            .children(refresh)
            .child(history);
        block()
            .py(px(S4))
            .child(memory_row)
            .child(foot_row)
            .into_any_element()
    }
}

// A line of the meter at the foot of the sidebar: they sit in a box as tall
// as a small button at least, and two fit before it grows too tall.
const METER_LINE: f32 = H_BADGE;
const METER_LINES: usize = 2;
// From this sidebar width a line names the agent and the account ("Claude ·
// work"); under it only the account, after the agent's mark, and the week
// is "Wk", so two lines of one agent still read apart at the narrowest
// sidebar.
const METER_BOTH_FROM: f32 = 280.;

// The meter's height, its margin included, for so many lines.
fn meter_height_for(lines: usize) -> f32 {
    S4 + (lines as f32 * METER_LINE + 2. * S4).max(H_CTRL_SM)
}

// One line of the meter: an agent's account, and its name when the agent
// has more than one.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct MeterSlot {
    provider: Provider,
    dir: PathBuf,
    account: Option<String>,
}

// The two windows a line shows, 5-hour and weekly when the account has
// them, else its first two. Never a lone figure without its name.
fn meter_windows(limits: &Limits) -> Vec<&Limit> {
    let named = |name: &str| limits.limits.iter().find(|l| l.name == name);
    let shown: Vec<&Limit> = [named(FIVE), named(WEEKLY)].into_iter().flatten().collect();
    if shown.is_empty() {
        return limits.limits.iter().take(2).collect();
    }
    shown
}

// The accounts on the meter's lines, from those kennel has figures for and
// how near each is to its limit: the open tab's first, then the nearest,
// the other agent's on a tie, at most METER_LINES. The popover lists the
// rest.
fn meter_order(
    mut all: Vec<(Provider, PathBuf, f64)>,
    open: Provider,
    open_dir: &Path,
) -> Vec<(Provider, PathBuf)> {
    let first = all
        .iter()
        .position(|(p, d, _)| *p == open && d == open_dir)
        .map(|i| all.remove(i));
    all.sort_by(|a, b| b.2.total_cmp(&a.2).then((a.0 == open).cmp(&(b.0 == open))));
    first
        .into_iter()
        .chain(all)
        .take(METER_LINES)
        .map(|(p, d, _)| (p, d))
        .collect()
}

impl Workspace {
    // Whose usage the meter shows: the open tab's account, a shell's or
    // another agent's place's claude account, and with no tab the claude
    // account of the workspace on screen.
    fn meter_account(&self) -> (Provider, PathBuf) {
        let tab = self.kennel.tab();
        if let Some(account) = tab.and_then(|tab| self.account_of(tab)) {
            return account;
        }
        let place = tab.map_or(self.kennel.loose_here(), |t| Place::of(&t.spec));
        (Provider::Claude, self.kennel.roots(place).claude)
    }

    // Works out the meter's lines, once a frame: its height, the toasts
    // over it and the popover rising from it all go by them.
    pub(super) fn plan_meter(&mut self) {
        let now = usage::now();
        let claude = self.claude_accounts();
        let codex = self.codex_accounts();
        let accounts = (claude.iter().map(|d| (Provider::Claude, d)))
            .chain(codex.iter().map(|d| (Provider::Codex, d)));
        let mut all: Vec<(Provider, PathBuf, f64)> = Vec::new();
        for (provider, dir) in accounts {
            let Some(limits) = self.account_limits(provider, dir) else {
                continue;
            };
            let shown = meter_windows(limits);
            let nearest = shown.iter().map(|w| shown_used(w, now)).fold(0., f64::max);
            if !shown.is_empty() {
                all.push((provider, dir.clone(), nearest));
            }
        }
        let (open, open_dir) = self.meter_account();
        let mut order = meter_order(all, open, &open_dir);
        // While the popover the meter opened is up, the meter keeps as many
        // lines as it had, so a first answer from codex doesn't push the
        // meter up under it.
        if self.usage.from_meter && matches!(self.overlay, Some(Overlay::Usage)) {
            order.truncate(self.usage.meter.len());
        }
        let several = {
            let labels = self.kennel.labels();
            [
                claude.len() > 1 || labels.several(Provider::Claude),
                codex.len() > 1 || labels.several(Provider::Codex),
            ]
        };
        let meter: Vec<MeterSlot> = order
            .into_iter()
            .map(|(provider, dir)| {
                let named = several[usize::from(provider == Provider::Codex)];
                MeterSlot {
                    account: named.then(|| self.account_name(provider, &dir)),
                    provider,
                    dir,
                }
            })
            .collect();
        self.usage.meter = meter;
    }

    pub(super) fn meter_height(&self) -> f32 {
        match self.usage.meter.len() {
            0 => 0.,
            n => meter_height_for(n),
        }
    }

    // "✳ Claude  5h 42%  Week 91%" for the open tab's account, and the same
    // for one more account under it, its figures in porchlight from 80% and
    // flare from 95%; a click opens the popover, which has the bars, when
    // each resets, and every account.
    pub(super) fn render_usage_meter(
        &self,
        t: &Tokens,
        cx: &mut Context<Workspace>,
    ) -> Option<AnyElement> {
        if self.usage.meter.is_empty() {
            return None;
        }
        let now = usage::now();
        let both = self.sidebar.width >= METER_BOTH_FROM;
        // Read out in full for a screen reader, which can't see the popover.
        let mut said: Vec<String> = Vec::new();
        let mut rows: Vec<AnyElement> = Vec::new();
        for slot in &self.usage.meter {
            let Some(limits) = self.account_limits(slot.provider, &slot.dir) else {
                continue;
            };
            let who = agent_name(slot.provider);
            said.push(match &slot.account {
                Some(account) => format!("{who} · {account}"),
                None => who.to_string(),
            });
            // At this pace the 5-hour window runs out before it resets: its
            // figure turns porchlight.
            let forecast = self.forecast(&slot.dir, now);
            let quiet = stale(limits, now);
            let cells: Vec<AnyElement> = meter_windows(limits)
                .into_iter()
                .map(|limit| {
                    let used = shown_used(limit, now);
                    said.push(format!(
                        "{}: {}% used",
                        long_name(&limit.name),
                        used.round()
                    ));
                    let early = forecast.is_some() && limit.name == FIVE;
                    meter_cell(short_name(&limit.name, both), used, early, quiet, t)
                })
                .collect();
            rows.push(meter_line(
                slot.provider,
                slot.account.clone(),
                both,
                cells,
                t,
            ));
        }
        // Quiet like the sidebar's other buttons: the track's fill under the
        // pointer, as a ghost button's.
        let hover = t.track;
        Some(
            ringed(div().id("usage-meter"), Role::Button, said.join(". "), t)
                .flex()
                .flex_col()
                .flex_none()
                .justify_center()
                .h(px(self.meter_height() - S4))
                .mx(px(S8))
                .mt(px(S4))
                .px(px(S12))
                .py(px(S4))
                .rounded(px(R_SM))
                .cursor_pointer()
                .hover(move |s| s.bg(hover))
                .on_click(cx.listener(|this, _, window, cx| {
                    if this.overlay.is_none() {
                        this.open_usage_at(true, window, cx);
                    }
                }))
                .tooltip(action_tooltip("Plan usage", "show-usage"))
                .tooltip_show_delay(tooltip_delay())
                .children(rows)
                .into_any_element(),
        )
    }
}

// "Claude", "Codex".
fn agent_name(provider: Provider) -> &'static str {
    match provider {
        Provider::Codex => "Codex",
        _ => "Claude",
    }
}

// What a window has used, as shown: nothing once it has started over.
fn shown_used(limit: &Limit, now: i64) -> f64 {
    let reset = limit.window.resets_at.is_some_and(|at| at <= now);
    if reset {
        0.
    } else {
        limit.window.used.clamp(0., 100.)
    }
}

// Quiet until 80%, porchlight from there, flare from 95%.
fn tone(used: f64) -> Tone {
    match used {
        u if u >= FULL => Tone::Danger,
        u if u >= ALERT => Tone::Warn,
        _ => Tone::Neutral,
    }
}

// "5h", "Week", "Month", for the meter, where the room is short, and "Wk"
// unless there is `room`.
fn short_name(name: &str, room: bool) -> String {
    match name {
        FIVE => "5h".into(),
        WEEKLY if room => "Week".into(),
        WEEKLY => "Wk".into(),
        "Monthly" => "Month".into(),
        other => other.into(),
    }
}

// "5-hour window", "Weekly", for its tooltip.
fn long_name(name: &str) -> String {
    match name {
        FIVE => "5-hour window".into(),
        other => other.into(),
    }
}

// A line of the meter: the agent's mark and name, whose account it is
// when the agent has several, and its windows' figures on the right. The
// figures keep their room and the name gives way: with `both` false only
// the account follows the mark, and whatever doesn't fit is cut short.
fn meter_line(
    provider: Provider,
    account: Option<String>,
    both: bool,
    cells: Vec<AnyElement>,
    t: &Tokens,
) -> AnyElement {
    let name = |text: String, color: Hsla| div().min_w_0().truncate().text_color(color).child(text);
    let label = match account {
        Some(account) if both => div()
            .flex()
            .gap(px(S4))
            .child(name(agent_name(provider).into(), t.text_secondary).flex_none())
            .child(name(format!("· {account}"), t.text_muted)),
        Some(account) => div().flex().child(name(account, t.text_secondary)),
        None => div()
            .flex()
            .child(name(agent_name(provider).into(), t.text_secondary)),
    };
    div()
        .flex()
        .items_center()
        .gap(px(S8))
        .h(px(METER_LINE))
        .typ(Type::Small)
        .child(marks::provider(provider, t.text_secondary, t).flex_none())
        .child(label.flex_1().min_w_0().overflow_hidden())
        .child(
            div()
                .flex()
                .flex_none()
                .gap(px(if both { S8 } else { S6 }))
                .children(cells),
        )
        .into_any_element()
}

// "5h 42%": a window's short name and its figure on one baseline.
// `quiet`: the figure is old (stale), so it is drawn muted, not as now.
fn meter_cell(name: String, used: f64, early: bool, quiet: bool, t: &Tokens) -> AnyElement {
    let figure = match tone(used) {
        _ if quiet => t.text_muted,
        Tone::Danger => t.danger_text,
        Tone::Warn => t.warn_text,
        _ if early => t.warn_text,
        _ => t.text_primary,
    };
    div()
        .flex()
        .items_baseline()
        .gap(px(S4))
        .child(div().text_color(t.text_secondary).child(name))
        .child(
            div()
                .font_weight(FontWeight::MEDIUM)
                .tabular_nums()
                .text_color(figure)
                .child(format!("{}%", used.round())),
        )
        .into_any_element()
}

// One of the popover's blocks: 12 px in from the panel's padding each way,
// 8 px down, so its words start 16 px from the edge.
fn block() -> Div {
    div().flex().flex_col().px(px(S12)).py(px(S8))
}

// A line that does something, as a menu's: as tall as one, its words where
// a block's start, a fill under the pointer. Inside a block it reaches out
// to the panel's padding (the caller's mx).
fn line(id: &'static str, t: &Tokens) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .h(px(H_MENU_ITEM))
        .px(px(S12))
        .rounded(px(R_XS))
        .typ(Type::Body)
        .text_color(t.text_primary)
}

// A menu's separator between the blocks: a hairline across the panel's
// padding, 2 px clear above and below.
fn separator(t: &Tokens) -> AnyElement {
    divider(false, t).mx(px(-S4)).my(px(S2)).into_any_element()
}

// The heading of the tabs' block.
fn heading(name: &'static str, t: &Tokens) -> Div {
    div()
        .typ(Type::Small)
        .font_weight(FontWeight::MEDIUM)
        .text_color(t.text_muted)
        .child(name)
}

// An account's block: its agent's mark and name, whose account it is
// (always, since "default" is an answer too), and its plan as a tag on the
// right, over a line for each of its limits.
fn account_block(
    provider: Provider,
    label: String,
    plan: Option<String>,
    body: Vec<AnyElement>,
    t: &Tokens,
) -> AnyElement {
    let name = match provider {
        Provider::Codex => "Codex",
        _ => "Claude",
    };
    let header = div()
        .flex()
        .items_center()
        .gap(px(S8))
        .h(px(H_BADGE))
        .child(marks::provider(provider, t.text_primary, t).flex_none())
        .child(
            div()
                .flex()
                .flex_1()
                .min_w_0()
                .items_baseline()
                .gap(px(S4))
                .child(
                    div()
                        .flex_none()
                        .typ(Type::BodyStrong)
                        .text_color(t.text_primary)
                        .child(name),
                )
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .typ(Type::Small)
                        .text_color(t.text_muted)
                        .child(format!("· {label}")),
                ),
        )
        .children(plan.map(|plan| quiet_tag(plan_tag(&plan), false, t)));
    block()
        .gap(px(S6))
        .child(header)
        .child(div().flex().flex_col().gap(px(S2)).children(body))
        .into_any_element()
}

// "plus" from codex is "Plus plan".
fn plan_tag(plan: &str) -> String {
    // Claude names its plans in full already ("Max plan" would not need
    // another "plan").
    if plan.to_lowercase().contains("plan") {
        return plan.trim().to_string();
    }
    let mut chars = plan.trim().chars();
    match chars.next() {
        Some(first) => format!("{}{} plan", first.to_uppercase(), chars.as_str()),
        None => "Plan".into(),
    }
}

// A claude account's plan, from whichever of its figures said one: the
// status line's never do, Claude Code's cache does.
fn claude_plan(live: Option<&Limits>, cached: Option<&Limits>) -> Option<String> {
    [live, cached]
        .into_iter()
        .flatten()
        .find_map(|limits| limits.plan.clone())
}

// Which claude accounts get a section, from each one's folder and whether
// kennel has figures for it: every one with figures, the open tab's, and
// when none has figures the first, to say why it is empty.
fn claude_sections(accounts: &[(&Path, bool)], open: Option<&Path>) -> Vec<usize> {
    let any = accounts.iter().any(|(_, has)| *has);
    let mut shown = Vec::new();
    let mut empty = false;
    for (i, (dir, has)) in accounts.iter().enumerate() {
        let open_here = open == Some(*dir);
        if *has || open_here || (!any && !empty) {
            empty |= !has;
            shown.push(i);
        }
    }
    shown
}

// Where a section goes: the open tab's account first, as the meter's
// first line, then the rest of its agent's, then the other agent's.
fn section_rank(provider: Provider, dir: &Path, open: Provider, open_dir: &Path) -> (bool, bool) {
    (provider != open, dir != open_dir)
}

// `forecast` is when the 5-hour window runs out at this pace, and when it
// resets (brake.rs), said under its line. How old the figures are is said
// under the account's lines (updated_note).
fn limits_rows(
    limits: &Limits,
    forecast: Option<(i64, i64)>,
    now: i64,
    t: &Tokens,
) -> Vec<AnyElement> {
    let quiet = stale(limits, now);
    limits
        .limits
        .iter()
        .enumerate()
        .map(|(i, l)| {
            let early = forecast.filter(|_| l.name == FIVE && !quiet);
            limit_row(i, l, early, quiet, now, t)
        })
        .collect()
}

// Whether figures are too old to draw as the account's state now.
fn stale(limits: &Limits, now: i64) -> bool {
    now - limits.as_of > STALE
}

// How old an account's figures are and where they come from, always said,
// since knowing they are new is part of trusting them; and for its
// tooltip, what brings newer ones, which new Claude figures don't need.
// `failed`: codex's last ask failed, so its figures are its last turn's.
fn updated_note(
    provider: Provider,
    limits: &Limits,
    failed: bool,
    now: i64,
) -> (String, Option<&'static str>) {
    let ago = usage::ago(limits.as_of, now);
    let claude = (now - limits.as_of >= 60).then_some("Updates while a claude tab works in kennel");
    match (provider, limits.stale) {
        (Provider::Codex, true) => (
            format!("Updated {ago} from codex's last turn"),
            Some(if failed {
                "Codex didn't answer. Showing its last turn"
            } else {
                "From the newest codex session on this account"
            }),
        ),
        (Provider::Codex, false) => (
            format!("Updated {ago} from codex"),
            Some("Asked when this opens, at most every 5 min, or with Refresh"),
        ),
        (_, true) => (format!("Updated {ago} from Claude Code's cache"), claude),
        (_, false) => (format!("Updated {ago} from a claude tab"), claude),
    }
}

// An account's updated line under its limits: small and quiet, and it may
// wrap. `index` tells its tooltip from the other accounts'.
fn updated_line(index: usize, text: String, tip: Option<&'static str>, t: &Tokens) -> AnyElement {
    div()
        .id(("usage-updated", index))
        .pt(px(S2))
        .typ(Type::Small)
        .text_color(t.text_muted)
        .child(text)
        .when_some(tip, |el, tip| {
            el.tooltip(tooltip(tip, None))
                .tooltip_show_delay(tooltip_delay())
        })
        .into_any_element()
}

// A limit's bar: the accent until 80%, porchlight from there, flare from
// 95%, as the meter's figures turn.
fn limit_tone(used: f64) -> Tone {
    match tone(used) {
        Tone::Neutral => Tone::Accent,
        high => high,
    }
}

// A limit's figure: the text's own color until its bar turns.
fn figure_color(tone: Tone, t: &Tokens) -> Hsla {
    match tone {
        Tone::Danger => t.danger_text,
        Tone::Warn => t.warn_text,
        _ => t.text_primary,
    }
}

// "5-hour", "Weekly", "Fable weekly": a limit's name in its line's column.
fn row_name(name: &str) -> String {
    match name {
        FIVE => "5-hour".into(),
        WEEKLY => "Weekly".into(),
        other => match other.strip_prefix("Weekly ") {
            Some(model) => format!("{model} weekly"),
            None => other.into(),
        },
    }
}

// The time to a reset in a column's room: "2d 0h", "3h 10m", "45m".
fn short_left(secs: i64) -> String {
    let left = secs.max(0);
    let (days, hours, minutes) = (left / 86_400, left % 86_400 / 3600, left % 3600 / 60);
    match (days, hours, minutes) {
        (0, 0, 0) => "<1m".into(),
        (0, 0, m) => format!("{m}m"),
        (0, h, m) => format!("{h}h {m}m"),
        (d, h, _) => format!("{d}d {h}h"),
    }
}

// "5h  ▬▬▬▬▬───  42%  2h 10m" on one line, its tooltip in words, and under
// it, when the window runs out before it resets, by when.
// `quiet`: the figures are old (stale), so the bar and the percentage are
// muted rather than in the colors that say how full the window is now.
fn limit_row(
    index: usize,
    limit: &Limit,
    early: Option<(i64, i64)>,
    quiet: bool,
    now: i64,
    t: &Tokens,
) -> AnyElement {
    let used = shown_used(limit, now);
    let reset = limit.window.resets_at.is_some_and(|at| at <= now);
    let tone = if quiet {
        Tone::Neutral
    } else {
        limit_tone(used)
    };
    // A window that has started over since says so, not its old figure.
    let (left, when) = match (reset, limit.window.resets_at) {
        (true, _) => ("Reset".to_string(), "has reset".to_string()),
        (false, Some(at)) => (short_left(at - now), usage::resets(at, now).to_lowercase()),
        (false, None) => (String::new(), "no reset time yet".to_string()),
    };
    let tip = format!("{}: {}% used, {when}", long_name(&limit.name), used.round());
    let row = div()
        .id(("usage-limit", index))
        .flex()
        .items_center()
        .gap(px(S8))
        .h(px(H_LIMIT_ROW))
        .child(
            div()
                .flex_none()
                .w(px(W_LIMIT_NAME))
                .truncate()
                .typ(Type::Small)
                .text_color(t.text_secondary)
                .child(row_name(&limit.name)),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(progress_bar((used / 100.) as f32, tone, H_BAR, t)),
        )
        .child(
            div()
                .flex_none()
                .w(px(W_LIMIT_FIGURE))
                .text_right()
                .typ(Type::Small)
                .font_weight(FontWeight::MEDIUM)
                .tabular_nums()
                .text_color(if quiet {
                    t.text_muted
                } else {
                    figure_color(tone, t)
                })
                .child(format!("{}%", used.round())),
        )
        .child(
            div()
                .flex_none()
                .w(px(W_LIMIT_RESET))
                .text_right()
                .typ(Type::Small)
                .tabular_nums()
                .text_color(t.text_muted)
                .child(left),
        )
        .tooltip(tooltip(tip, None))
        .tooltip_show_delay(tooltip_delay());
    div()
        .flex()
        .flex_col()
        .child(row)
        .children(early.map(|(out, resets_at)| {
            div()
                .pl(px(W_LIMIT_NAME + S8))
                .typ(Type::Small)
                .text_color(t.warn_text)
                .child(forecast_note(out, resets_at, now))
        }))
        .into_any_element()
}

// The tabs that took most, by the 5-hour window and then the week, the
// first TOP_TABS of them unless `all`, and how many more there are.
fn top_tabs<T>(mut tabs: Vec<(T, Shares)>, all: bool) -> (Vec<(T, Shares)>, usize) {
    let key = |s: &Shares| (s.five.unwrap_or(0.), s.week.unwrap_or(0.));
    tabs.sort_by(|a, b| {
        let (a, b) = (key(&a.1), key(&b.1));
        b.0.total_cmp(&a.0).then(b.1.total_cmp(&a.1))
    });
    // One hidden tab is shown, not folded behind a line of its own.
    if all || tabs.len() <= TOP_TABS + 1 {
        return (tabs, 0);
    }
    let hidden = tabs.len() - TOP_TABS;
    tabs.truncate(TOP_TABS);
    (tabs, hidden)
}

// "kennel 210 MB · 1 running tab 440 MB".
fn memory_text(kennel: Option<&str>, running: Option<(usize, String)>) -> String {
    let mut text = format!("kennel {}", kennel.unwrap_or("unknown"));
    if let Some((count, size)) = running {
        let tabs = match count {
            1 => "1 running tab".to_string(),
            n => format!("{n} running tabs"),
        };
        text.push_str(&format!(" · {tabs} {size}"));
    }
    text
}

// A tab's share in its column, right-aligned so the figures line up, and
// quiet when it took next to nothing.
fn share_figure(share: Option<f64>, t: &Tokens) -> Div {
    let (text, color) = match share {
        Some(s) if s >= 0.5 => (format!("{}%", s.round()), t.text_secondary),
        Some(s) => (format!("{}%", s.round()), t.text_muted),
        None => ("–".to_string(), t.text_muted),
    };
    div()
        .flex_none()
        .w(px(W_SHARE))
        .text_right()
        .typ(Type::Small)
        .tabular_nums()
        .text_color(color)
        .child(text)
}

// A sentence under a heading: what is missing. It may wrap.
fn note(text: &str, t: &Tokens) -> AnyElement {
    div()
        .typ(Type::Prose)
        .text_color(t.text_muted)
        .child(text.to_string())
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use kennel::provider::Provider;
    use kennel::state::TabSpec;

    use std::time::Instant;

    use super::{
        Report, STALE, Shares, TOP_TABS, Tab, Tone, UsageState, claude_plan, claude_sections,
        limit_tone, memory_text, meter_order, meter_windows, plan_tag, reports_for, row_name,
        section_rank, short_left, short_name, stale, top_tabs, updated_note,
    };
    use crate::usage::{Limit, Limits, Window};

    fn limits(as_of: i64, stale: bool) -> Limits {
        Limits {
            limits: vec![Limit {
                name: "5 h".into(),
                window: Window {
                    used: 42.,
                    resets_at: None,
                },
            }],
            as_of,
            plan: None,
            stale,
        }
    }

    #[test]
    fn each_account_says_when_its_figures_came_and_from_where() {
        let now = 10_000;
        let said = |provider, as_of, stale, failed| {
            updated_note(provider, &limits(as_of, stale), failed, now)
        };
        let claude_tip = Some("Updates while a claude tab works in kennel");
        // Said even when new: knowing they are is part of trusting them.
        // New Claude figures need no word on what brings newer ones.
        assert_eq!(
            said(Provider::Claude, now - 30, false, false),
            ("Updated just now from a claude tab".to_string(), None)
        );
        assert_eq!(
            said(Provider::Claude, now - 180, false, false),
            (
                "Updated 3 min ago from a claude tab".to_string(),
                claude_tip
            )
        );
        assert_eq!(
            said(Provider::Claude, now - 3600, true, false),
            (
                "Updated 1 h ago from Claude Code's cache".to_string(),
                claude_tip
            )
        );
        assert_eq!(
            said(Provider::Codex, now, false, false),
            (
                "Updated just now from codex".to_string(),
                Some("Asked when this opens, at most every 5 min, or with Refresh")
            )
        );
        assert_eq!(
            said(Provider::Codex, now - 2 * 3600, true, true),
            (
                "Updated 2 h ago from codex's last turn".to_string(),
                Some("Codex didn't answer. Showing its last turn")
            )
        );
        // Read from a rollout while codex answers (brake.rs), it doesn't
        // say codex failed.
        assert_eq!(
            said(Provider::Codex, now - 60, true, false),
            (
                "Updated 1 min ago from codex's last turn".to_string(),
                Some("From the newest codex session on this account")
            )
        );
        // Drawn quiet only past STALE.
        assert!(!stale(&limits(now - STALE, false), now));
        assert!(stale(&limits(now - STALE - 1, true), now));
        assert!(stale(&limits(now - 5 * 3600, false), now));
    }

    // A resumed session's first status line carries the time it waited on
    // the API before kennel started it, and no limits until its first
    // answer: that is no answer without limits, on any plan.
    #[test]
    fn only_an_answer_in_the_run_kennel_heard_says_an_account_has_no_limits() {
        let mut usage = UsageState::default();
        let (work, own) = (
            Path::new("/home/me/.claude-work"),
            Path::new("/home/me/.claude"),
        );
        let mut heard = |api_ms: f64, limits: bool, account: &Path, pid: u32| {
            let report = Report {
                tab: 7,
                api_ms: Some(api_ms),
                five_hour: limits.then_some(Window {
                    used: 10.,
                    resets_at: None,
                }),
                ..Report::default()
            };
            usage.note_run(&report, account, Some(pid));
            usage.keep_report(report, Some(pid));
            usage.answered_without_limits(work)
        };
        // Resumed with 5 s on the API from before, and run again with them.
        assert!(!heard(5000., false, work, 1));
        assert!(!heard(5000., false, work, 1));
        // An answer in this run, still without limits.
        assert!(heard(6200., false, work, 1));
        // The tab started again on another account: its report is that
        // run's, never read against the account it ran on before.
        assert!(!heard(6200., false, own, 2));
        assert!(!usage.answered_without_limits(own));
        // An answer that brings limits is a plan's.
        let mut usage = UsageState::default();
        let report = |api_ms: f64, limits: bool| Report {
            tab: 8,
            api_ms: Some(api_ms),
            seven_day: limits.then_some(Window {
                used: 10.,
                resets_at: None,
            }),
            ..Report::default()
        };
        for r in [report(0., false), report(900., true)] {
            usage.note_run(&r, own, Some(3));
            usage.keep_report(r, Some(3));
        }
        assert!(!usage.answered_without_limits(own));
    }

    #[test]
    fn codex_says_it_is_being_asked_and_whether_its_last_ask_failed() {
        let mut usage = UsageState::default();
        let dir = PathBuf::from("/home/me/.codex");
        usage.ask(dir.clone(), Instant::now());
        assert!(usage.asking.contains(&dir) && !usage.failed.contains(&dir));
        usage.answered(&dir, false);
        assert!(usage.asking.is_empty() && usage.failed.contains(&dir));
        // Asked again, it is the failed ask until codex answers.
        usage.ask(dir.clone(), Instant::now());
        assert!(usage.asking.contains(&dir) && usage.failed.contains(&dir));
        usage.answered(&dir, true);
        assert!(usage.asking.is_empty() && usage.failed.is_empty());
        assert!(usage.asked.contains_key(&dir));
    }

    #[test]
    fn the_meter_puts_the_open_tabs_account_first_then_the_nearest_its_limit() {
        let (claude, codex) = (Provider::Claude, Provider::Codex);
        let dir = |d: &str| PathBuf::from(d);
        let all = vec![
            (claude, dir("/c/own"), 40.),
            (codex, dir("/x/own"), 53.),
            (claude, dir("/c/work"), 90.),
        ];
        // The open tab's first, whatever it used; then the nearest.
        assert_eq!(
            meter_order(all.clone(), codex, Path::new("/x/own")),
            [(codex, dir("/x/own")), (claude, dir("/c/work"))]
        );
        assert_eq!(
            meter_order(all.clone(), claude, Path::new("/c/own")),
            [(claude, dir("/c/own")), (claude, dir("/c/work"))]
        );
        // The open tab's account without figures: the two nearest.
        assert_eq!(
            meter_order(all, claude, Path::new("/c/new")),
            [(claude, dir("/c/work")), (codex, dir("/x/own"))]
        );
        // A tie goes to the other agent's.
        let tied = vec![(claude, dir("/c/work"), 53.), (codex, dir("/x/own"), 53.)];
        assert_eq!(
            meter_order(tied, claude, Path::new("/c/own")),
            [(codex, dir("/x/own")), (claude, dir("/c/work"))]
        );
        assert!(meter_order(Vec::new(), claude, Path::new("/c/own")).is_empty());
    }

    #[test]
    fn the_popover_lists_accounts_with_figures_and_says_why_one_is_empty() {
        let (own, work, home) = (
            Path::new("/c/own"),
            Path::new("/c/work"),
            Path::new("/c/home"),
        );
        // Those with figures, and the open tab's even without.
        assert_eq!(
            claude_sections(&[(own, true), (work, false), (home, true)], None),
            [0, 2]
        );
        assert_eq!(
            claude_sections(&[(own, true), (work, false)], Some(work)),
            [0, 1]
        );
        // None with figures: the first says why, and the open tab's too.
        assert_eq!(claude_sections(&[(own, false), (work, false)], None), [0]);
        assert_eq!(
            claude_sections(&[(own, false), (work, false)], Some(work)),
            [0, 1]
        );
        assert!(claude_sections(&[], None).is_empty());
        // The open tab's account first, the rest of its agent's, then the
        // other agent's.
        let mut sections = vec![
            (Provider::Claude, own),
            (Provider::Codex, Path::new("/x/own")),
            (Provider::Claude, work),
        ];
        sections.sort_by_key(|(p, d)| section_rank(*p, d, Provider::Claude, work));
        assert_eq!(
            sections,
            [
                (Provider::Claude, work),
                (Provider::Claude, own),
                (Provider::Codex, Path::new("/x/own"))
            ]
        );
    }

    // Claude runs its status line again with the figures of its last
    // answer; those repeats are not news, and a tab's restart or a new
    // answer is.
    #[test]
    fn a_status_line_run_again_without_an_answer_keeps_its_figures_age() {
        let mut usage = UsageState::default();
        let report = |session: &str, api_ms: Option<f64>, used: f64| Report {
            tab: 7,
            session: Some(session.into()),
            five_hour: Some(Window {
                used,
                resets_at: Some(50_000),
            }),
            api_ms,
            ..Report::default()
        };
        let mut heard = |r: Report, now: i64| {
            let at = usage.news_at(&r, now);
            usage.keep_report(r, Some(1));
            at
        };
        assert_eq!(heard(report("a", Some(100.), 10.), 1000), 1000);
        // The same again an hour later: still as of when it was new.
        assert_eq!(heard(report("a", Some(100.), 10.), 4600), 1000);
        // A new answer, or figures that moved without one, are news.
        assert_eq!(heard(report("a", Some(250.), 10.), 5000), 5000);
        assert_eq!(heard(report("a", Some(250.), 12.), 5100), 5100);
        // Another session, or a claude that doesn't say, counts as new.
        assert_eq!(heard(report("b", Some(250.), 12.), 5200), 5200);
        assert_eq!(heard(report("b", None, 12.), 5300), 5300);
        assert_eq!(heard(report("b", None, 12.), 5400), 5400);
    }

    #[test]
    fn a_report_counts_only_for_a_bridged_claude_run_on_its_started_account() {
        let spec = |provider, agent: Option<&str>| TabSpec {
            chosen_account: None,
            name: None,
            cwd: "/home/me/api".into(),
            provider,
            session: None,
            folder: None,
            above: None,
            agent: agent.map(String::from),
            note: None,
            pinned: false,
            screen: None,
            brake: None,
            forked_from: None,
            not_run: None,
            workspace: None,
            account: None,
            pane: None,
        };
        let started = |mut tab: Tab| {
            tab.started_on_for_test(PathBuf::from("/home/me/.claude-work"));
            tab
        };
        let claude = started(Tab::new(1, spec(Provider::Claude, None)));
        assert_eq!(
            reports_for(&claude),
            Some(Path::new("/home/me/.claude-work"))
        );
        // Never the account a report names, and none for a run kennel
        // started on no account, a shell, a codex tab or an agent of yours.
        assert_eq!(
            reports_for(&Tab::new(2, spec(Provider::Claude, None))),
            None
        );
        for other in [
            spec(Provider::Shell, None),
            spec(Provider::Codex, None),
            spec(Provider::Claude, Some("mine")),
        ] {
            assert_eq!(reports_for(&started(Tab::new(3, other))), None);
        }
    }

    #[test]
    fn a_report_from_before_a_tab_started_again_isnt_taken_for_now() {
        let mut usage = UsageState::default();
        let report = |session: &str| Report {
            tab: 7,
            session: Some(session.into()),
            ..Report::default()
        };
        usage.keep_report(report("a"), Some(100));
        assert_eq!(usage.reported_since(7, 100), Some("a"));
        // It slept and woke, or started again: a new first process.
        assert_eq!(usage.reported_since(7, 200), None);
        assert_eq!(usage.reported_session(7), Some("a"));
        usage.keep_report(report("b"), Some(200));
        assert_eq!(usage.reported_since(7, 200), Some("b"));
        usage.keep_report(report("c"), None);
        assert_eq!(usage.reported_since(7, 200), None);
    }

    #[test]
    fn a_limit_is_the_accent_until_80_then_warns_and_at_95_is_danger() {
        let tones: Vec<Tone> = [0., 42., 79.4, 80., 94.9, 95., 100.]
            .into_iter()
            .map(limit_tone)
            .collect();
        assert!(matches!(
            tones.as_slice(),
            [
                Tone::Accent,
                Tone::Accent,
                Tone::Accent,
                Tone::Warn,
                Tone::Warn,
                Tone::Danger,
                Tone::Danger
            ]
        ));
    }

    #[test]
    fn the_tabs_list_shows_the_top_five_by_share_and_counts_the_rest() {
        let share = |five: Option<f64>, week: Option<f64>| Shares {
            five,
            week,
            ..Shares::default()
        };
        let tabs: Vec<(u64, Shares)> = (0..9)
            .map(|i| (i, share(Some(i as f64), Some(1.))))
            .collect();
        let (shown, hidden) = top_tabs(tabs.clone(), false);
        assert_eq!(hidden, 4);
        assert_eq!(
            shown.iter().map(|(id, _)| *id).collect::<Vec<_>>(),
            [8, 7, 6, 5, 4]
        );
        // Clicked open, every tab, most first.
        let (all, hidden) = top_tabs(tabs, true);
        assert_eq!((all.len(), hidden), (9, 0));
        assert_eq!(all[0].0, 8);
        // One more than the cut is shown rather than folded away.
        let six: Vec<(u64, Shares)> = (0..TOP_TABS as u64 + 1)
            .map(|i| (i, share(None, None)))
            .collect();
        assert_eq!(top_tabs(six, false).1, 0);
        // A tie on the 5-hour window goes by the week; no share sorts last.
        let tied = vec![
            (1, share(None, None)),
            (2, share(Some(3.), Some(1.))),
            (3, share(Some(3.), Some(9.))),
        ];
        let (order, _) = top_tabs(tied, false);
        assert_eq!(
            order.iter().map(|(id, _)| *id).collect::<Vec<_>>(),
            [3, 2, 1]
        );
    }

    #[test]
    fn a_limit_line_says_its_name_and_reset_in_a_column_s_room() {
        // Spelled out in the popover, short in the meter, never "5h" alone
        // where there is room for what it means.
        assert_eq!(row_name("5 h"), "5-hour");
        assert_eq!(row_name("Weekly"), "Weekly");
        assert_eq!(row_name("Weekly Fable"), "Fable weekly");
        assert_eq!(row_name("Monthly"), "Monthly");
        assert_eq!(row_name("3 days"), "3 days");
        assert_eq!(short_name("5 h", true), "5h");
        assert_eq!(short_name("Weekly", true), "Week");
        assert_eq!(short_name("Weekly", false), "Wk");
        assert_eq!(short_name("Monthly", false), "Month");
        assert_eq!(short_left(-5), "<1m");
        assert_eq!(short_left(30), "<1m");
        assert_eq!(short_left(45 * 60), "45m");
        assert_eq!(short_left(3 * 3600 + 10 * 60), "3h 10m");
        assert_eq!(short_left(2 * 86_400 + 59), "2d 0h");
        assert_eq!(short_left(86_400 + 5 * 3600), "1d 5h");
    }

    // The status line never says the plan, so once a claude tab's figures
    // are newer than the cache's, the plan still comes from the cache.
    #[test]
    fn a_claude_account_keeps_the_plan_its_cache_named() {
        let plan = |plan: Option<&str>| Limits {
            plan: plan.map(String::from),
            ..limits(1000, false)
        };
        let live = plan(None);
        let cached = plan(Some("Max"));
        assert_eq!(
            claude_plan(Some(&live), Some(&cached)).as_deref(),
            Some("Max")
        );
        assert_eq!(claude_plan(None, Some(&cached)).as_deref(), Some("Max"));
        assert_eq!(
            claude_plan(Some(&plan(Some("Pro"))), Some(&cached)).as_deref(),
            Some("Pro")
        );
        // No plan known is no tag, never a guess.
        assert_eq!(claude_plan(Some(&live), None), None);
        assert_eq!(claude_plan(None, None), None);
        assert_eq!(plan_tag("Max"), "Max plan");
        assert_eq!(plan_tag("Max plan"), "Max plan");
    }

    // A window the account lacks is left out of the meter, never drawn as
    // a lone figure that doesn't say what it is.
    #[test]
    fn the_meter_shows_5_hour_and_weekly_else_what_the_account_has() {
        let named = |names: &[&str]| Limits {
            limits: names
                .iter()
                .map(|name| Limit {
                    name: name.to_string(),
                    window: Window {
                        used: 10.,
                        resets_at: None,
                    },
                })
                .collect(),
            ..limits(1000, false)
        };
        let names = |limits: &Limits| -> Vec<String> {
            meter_windows(limits)
                .iter()
                .map(|l| l.name.clone())
                .collect()
        };
        assert_eq!(
            names(&named(&["Weekly Fable", "Weekly", "5 h"])),
            ["5 h", "Weekly"]
        );
        assert_eq!(names(&named(&["Weekly"])), ["Weekly"]);
        assert_eq!(names(&named(&["Monthly"])), ["Monthly"]);
        assert!(names(&named(&[])).is_empty());
    }

    #[test]
    fn the_plan_and_memory_read_as_short_tags() {
        assert_eq!(plan_tag("plus"), "Plus plan");
        assert_eq!(plan_tag("free"), "Free plan");
        assert_eq!(plan_tag(""), "Plan");
        assert_eq!(memory_text(Some("210 MB"), None), "kennel 210 MB");
        assert_eq!(
            memory_text(Some("210 MB"), Some((1, "440 MB".into()))),
            "kennel 210 MB · 1 running tab 440 MB"
        );
        assert_eq!(
            memory_text(None, Some((3, "1.2 GB".into()))),
            "kennel unknown · 3 running tabs 1.2 GB"
        );
    }
}
