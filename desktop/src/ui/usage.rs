use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use kennel::folders::Place;
use kennel::launch::Launch;
use kennel::paths::tilde;
use kennel::provider::Provider;

use super::brake::{ALERT, FIVE, FULL, Shares, WEEKLY, forecast_note};
use super::controls::{
    Tone, action_tooltip, divider, icon, key_text, popover_surface, progress, progress_bar, ringed,
    tooltip, tooltip_delay,
};
use super::sidebar::FOOTER;
use super::style::px;
use super::style::{
    H_BAR, H_MENU_ITEM, ICON, R_SM, R_XS, S2, S4, S6, S8, S12, S16, Type, TypeExt, W_USAGE,
};
use super::theme::{self, Tokens};
use super::workspace::{Overlay, Workspace};
use crate::actions::{OVERLAY, ShowUsage};
use crate::app::Tab;
use crate::doorbell;
use crate::keys;
use crate::procs;
use crate::statusline;
use crate::usage::{self, Limit, Limits, Report};

// Codex is asked at most this often, and only while the popover is open.
const CODEX_EVERY: Duration = Duration::from_secs(5 * 60);
// Live numbers older than this say how old they are, like cached ones do.
const FRESH: i64 = 5 * 60;
// A share's column in the tabs list ("100%", "Week"), so the figures line
// up under their headings.
const W_SHARE: f32 = 44.;
// Just under the sidebar's header, where the awake count sits.
const AT: (f32, f32) = (8., 46.);
// Clear of what opened it: the awake count above, the meter below.
const GAP: f32 = S4;

// What kennel knows of Claude and Codex usage, by account: the folder
// claude or codex keeps its config in (see kennel::launch::Roots).
#[derive(Default)]
pub struct UsageState {
    // The last status line report of each claude tab.
    tabs: HashMap<u64, Report>,
    // The tab's first process when it last reported, so a report from
    // before the tab slept, woke or started again isn't taken for now.
    reported_by: HashMap<u64, u32>,
    // From claude tabs' status lines, by the newest report.
    live: HashMap<PathBuf, Limits>,
    // What Claude Code cached in .claude.json.
    cached: HashMap<PathBuf, Limits>,
    // From codex app-server, or the newest rollout (ui/brake.rs).
    pub(super) codex: HashMap<PathBuf, Limits>,
    // When each codex account was last asked, and how many asks are out.
    asked: HashMap<PathBuf, Instant>,
    asking: usize,
    // Whether the meter at the sidebar's foot opened the popover, which
    // then opens above it; else it hangs under the header.
    from_meter: bool,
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
        self.tabs.insert(report.tab, report);
    }

    // The same, only if it was named since `pid`, the tab's first process
    // now, started.
    pub(super) fn reported_since(&self, tab: u64, pid: u32) -> Option<&str> {
        if self.reported_by.get(&tab) != Some(&pid) {
            return None;
        }
        self.reported_session(tab)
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
        let fresh = report.limits(usage::now());
        if let Some(limits) = &fresh {
            let limits = limits.clone().over(self.usage.live.get(&account));
            self.usage.live.insert(account, limits);
        }
        let shown = matches!(self.overlay, Some(Overlay::Usage))
            || self.kennel.tab().is_some_and(|t| t.id == report.tab);
        let pid = self
            .kennel
            .tabs
            .iter()
            .find(|t| t.id == report.tab)
            .and_then(|t| t.view()?.read(cx).pid());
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
        self.open_overlay(Overlay::Usage, window, cx);
        self.read_usage(cx);
        // Each tab's share, the weekly window's too while it is open.
        self.read_shares(cx);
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
            self.usage.asked.insert(dir.clone(), now);
            self.usage.asking += 1;
            cx.spawn(async move |this, cx| {
                let asked = dir.clone();
                let limits = cx
                    .background_spawn(async move {
                        usage::ask_codex("codex", &asked, usage::CODEX_WAIT)
                            .ok()
                            .or_else(|| usage::codex_rollouts(&asked))
                    })
                    .await;
                let _ = this.update(cx, |this, cx| {
                    this.usage.asking -= 1;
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
        // Every account's figures shown, for the one line at the foot that
        // says how old they are.
        let mut shown: Vec<&Limits> = Vec::new();
        let home = self.kennel.home.clone();

        let claude: Vec<(PathBuf, Option<&Limits>)> = self
            .claude_accounts()
            .into_iter()
            .map(|dir| {
                let limits = self.claude_limits(&dir);
                (dir, limits)
            })
            .collect();
        // Accounts without a word from claude yet are left out, unless none
        // has one: then the first says why it is empty.
        let any_claude = claude.iter().any(|(_, l)| l.is_some());
        // With a second account in a folder, each says whose it is.
        let named = claude.len() > 1;
        let mut sections: Vec<AnyElement> = Vec::new();
        for (dir, limits) in claude
            .iter()
            .filter(|(_, l)| l.is_some() || !any_claude)
            .take(if any_claude { usize::MAX } else { 1 })
        {
            let label = named.then(|| tilde(dir, &home));
            shown.extend(*limits);
            let body = match limits {
                Some(limits) => limits_rows(limits, self.forecast(dir, now), now, t),
                None if self.prefs.claude_usage => vec![note(
                    "Nothing yet. It shows once a Claude tab gets an answer",
                    t,
                )],
                None => vec![note(
                    "Turn on “Show Claude usage” in Settings › Background",
                    t,
                )],
            };
            sections.push(section("Claude", label, None, body, t));
        }

        let mut codex: Vec<(&PathBuf, &Limits)> = self.usage.codex.iter().collect();
        codex.sort_by(|a, b| a.0.cmp(b.0));
        let named = self.usage.asked.len() > 1;
        for (dir, limits) in codex {
            let label = named.then(|| tilde(dir, &home));
            shown.push(limits);
            sections.push(section(
                "Codex",
                label,
                limits.plan.clone(),
                limits_rows(limits, self.forecast(dir, now), now, t),
                t,
            ));
        }
        if self.usage.asking > 0 && self.usage.codex.is_empty() {
            sections.push(section(
                "Codex",
                None,
                None,
                vec![note("Asking Codex…", t)],
                t,
            ));
        }
        sections.extend(self.tabs_section(t, cx));
        sections.push(self.history_link(t, cx));
        sections.push(self.memory_section(t, cx));

        // Its blocks 12 px in from the panel's 4 px padding, with a
        // menu's separator between them, and what can be clicked as a
        // menu's lines, edge to edge inside the padding. How old the
        // figures are is said once, quietly, at the foot.
        let mut blocks: Vec<AnyElement> = Vec::new();
        for (i, section) in sections.into_iter().enumerate() {
            if i > 0 {
                blocks.push(separator(t));
            }
            blocks.push(section);
        }
        let foot = as_of_line(shown, now).map(|line| {
            block()
                .pt(px(S4))
                .typ(Type::Small)
                .text_color(t.text_muted)
                .child(line)
                .into_any_element()
        });
        let popover = popover_surface(t)
            .w(px(W_USAGE))
            .children(blocks)
            .children(foot);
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
            let top = window.viewport_size().height - px(FOOTER + METER);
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
    // its brake. Only tabs that took something, or have a brake, are
    // listed; a click goes to the tab.
    fn tabs_section(&self, t: &Tokens, cx: &mut Context<Workspace>) -> Option<AnyElement> {
        let mut tabs: Vec<(&Tab, Shares)> = self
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
        tabs.sort_by(|a, b| {
            let five = |s: &Shares| s.five.unwrap_or(0.);
            five(&b.1).total_cmp(&five(&a.1))
        });
        let hover = t.hover;
        let mut rows: Vec<AnyElement> = tabs
            .into_iter()
            .map(|(tab, shares)| {
                let id = tab.id;
                let figure = |share: Option<f64>| match share {
                    Some(s) => format!("{}%", s.round()),
                    None => "–".into(),
                };
                let brake = self.brake_note(tab);
                div()
                    .id(("usage-tab", id))
                    .flex()
                    .flex_col()
                    .justify_center()
                    .min_h(px(H_MENU_ITEM))
                    .mx(px(-S12))
                    .px(px(S12))
                    .py(px(S4))
                    .rounded(px(R_XS))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(S8))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .typ(Type::Body)
                                    .text_color(t.text_primary)
                                    .child(tab.name()),
                            )
                            .child(share_figure(figure(shares.five), t))
                            .child(share_figure(figure(shares.week), t)),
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
        rows.push(note(
            "Estimates from each session's tokens. The plans don't publish how they count",
            t,
        ));
        let column = |name: &str| {
            share_figure(name.into(), t)
                .typ(Type::Small)
                .text_color(t.text_muted)
        };
        let heading = div()
            .flex()
            .items_center()
            .gap(px(S8))
            .child(heading("Tabs", t).flex_1())
            .child(column("5h"))
            .child(column("Week"));
        Some(
            block()
                .gap(px(S2))
                .child(heading.mb(px(S4)))
                .children(rows)
                .into_any_element(),
        )
    }

    // The way to the library's usage view: which project and session used
    // what over the last days, every session on the machine and not only
    // the tabs.
    fn history_link(&self, t: &Tokens, cx: &mut Context<Workspace>) -> AnyElement {
        let hover = t.hover;
        let label = format!("Last {} days…", self.shelf.usage_days());
        line("usage-history", t)
            .gap(px(S8))
            .child(div().flex_1().child(label.clone()))
            .child(icon("icons/chevron-right.svg", ICON, t.text_muted))
            .map(|el| {
                ringed(el, Role::Button, label, t)
                    .hover(move |s| s.bg(hover))
                    .tooltip(tooltip("Which project and session used the most", None))
                    .tooltip_show_delay(tooltip_delay())
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.show_usage_history(window, cx);
                    }))
            })
            .into_any_element()
    }

    // kennel's own memory and its tabs', with the row that sleeps idle
    // tabs, which clicking the awake count used to do.
    fn memory_section(&self, t: &Tokens, cx: &mut Context<Workspace>) -> AnyElement {
        let kennel = self.meter_own().map(procs::size);
        let agents: u64 = self
            .kennel
            .tabs
            .iter()
            .filter_map(|tab| self.memory(tab, cx))
            .sum();
        let running = self.kennel.running_count();
        let mut rows = vec![figure(
            "kennel",
            kennel.unwrap_or_else(|| "Unknown".into()),
            t,
        )];
        // Nothing running: nothing to count and nothing to put to sleep.
        if running == 0 {
            return section("Memory", None, None, rows, t);
        }
        let hover = t.hover;
        // The key that does it from anywhere ends the line, as a menu's
        // lines end in theirs, in quiet text rather than a cap.
        let key = keys::first("sleep-idle");
        let sleep = line("usage-sleep", t)
            .gap(px(S8))
            .text_color(t.text_primary)
            .child(div().flex_1().child("Sleep idle tabs"))
            .children(key.map(|key| key_text(&key, t.text_muted)))
            .map(|el| {
                ringed(el, Role::Button, "Sleep idle tabs", t)
                    .hover(move |s| s.bg(hover))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.close_overlay(window, cx);
                        this.sleep_idle_tabs(window, cx);
                    }))
            });
        // The running tabs are a way to them: the quick switcher, which
        // lists every tab with its state.
        let name = match running {
            1 => "1 running tab".to_string(),
            n => format!("{n} running tabs"),
        };
        let tabs = line("usage-tabs", t)
            .gap(px(S8))
            // The chevron follows the words, so the figure stays in line
            // with the one above it.
            .child(
                div()
                    .flex()
                    .flex_1()
                    .items_center()
                    .gap(px(S6))
                    .child(name)
                    .child(icon("icons/chevron-right.svg", ICON, t.text_muted)),
            )
            .child(
                div()
                    .typ(Type::Small)
                    .tabular_nums()
                    .text_color(t.text_secondary)
                    .child(procs::size(agents)),
            )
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
        // The two lines sit together, edge to edge inside the panel's
        // padding as a menu's do, under the figure for kennel.
        rows.push(
            div()
                .flex()
                .flex_col()
                .mx(px(-S12))
                .child(tabs)
                .child(sleep)
                .into_any_element(),
        );
        section("Memory", None, None, rows, t)
    }
}

// The meter at the foot of the sidebar: its row's height, padding included.
pub const METER: f32 = 48.;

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

    // The two windows the meter shows, 5-hour and weekly when the account
    // has them, else its first two.
    fn meter_limits(&self) -> Option<(Provider, &Limits, Vec<&Limit>)> {
        let (provider, root) = self.meter_account();
        let limits = self.account_limits(provider, &root)?;
        let named = |name: &str| limits.limits.iter().find(|l| l.name == name);
        let mut shown: Vec<&Limit> = [named(FIVE), named(WEEKLY)].into_iter().flatten().collect();
        if shown.is_empty() {
            shown = limits.limits.iter().take(2).collect();
        }
        (!shown.is_empty()).then_some((provider, limits, shown))
    }

    pub(super) fn meter_height(&self) -> f32 {
        if self.meter_limits().is_some() {
            METER
        } else {
            0.
        }
    }

    // "5h 42%  Week 91%" over thin bars, for the open tab's account, in
    // porchlight from 80% and flare from 95%. Its tooltip says when each
    // resets; a click opens the popover.
    pub(super) fn render_usage_meter(
        &self,
        t: &Tokens,
        cx: &mut Context<Workspace>,
    ) -> Option<AnyElement> {
        let (provider, limits, shown) = self.meter_limits()?;
        let now = usage::now();
        let who = match provider {
            Provider::Codex => "Codex",
            _ => "Claude",
        };
        let mut tip = vec![format!("{who} usage")];
        // At this pace the 5-hour window runs out before it resets: its
        // figure turns porchlight, and the tooltip says when.
        let forecast = self.forecast(&self.meter_account().1, now);
        let cells: Vec<AnyElement> = shown
            .iter()
            .map(|limit| {
                let used = shown_used(limit, now);
                let when = match limit.window.resets_at {
                    Some(at) => usage::resets(at, now).to_lowercase(),
                    None => "no reset time yet".into(),
                };
                tip.push(format!(
                    "{}: {}% used, {when}",
                    long_name(&limit.name),
                    used.round()
                ));
                let early = forecast.filter(|_| limit.name == FIVE);
                if let Some((out, resets_at)) = early {
                    tip.push(forecast_note(out, resets_at, now));
                }
                meter_cell(short_name(&limit.name), used, early.is_some(), t)
            })
            .collect();
        tip.extend(as_of_line([limits], now));
        // Quiet like the sidebar's other buttons: the track's fill under the
        // pointer, as a ghost button's.
        let hover = t.track;
        Some(
            ringed(div().id("usage-meter"), Role::Button, tip.join(". "), t)
                .flex()
                .flex_none()
                .items_center()
                .gap(px(S16))
                .h(px(METER - S4))
                .mx(px(S8))
                .mt(px(S4))
                .px(px(S12))
                .rounded(px(R_SM))
                .cursor_pointer()
                .hover(move |s| s.bg(hover))
                .on_click(cx.listener(|this, _, window, cx| {
                    if this.overlay.is_none() {
                        this.open_usage_at(true, window, cx);
                    }
                }))
                .tooltip(action_tooltip(tip.join(". "), "show-usage"))
                .tooltip_show_delay(tooltip_delay())
                .children(cells)
                .into_any_element(),
        )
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

// "5h", "Week", for the meter.
fn short_name(name: &str) -> String {
    match name {
        FIVE => "5h".into(),
        WEEKLY => "Week".into(),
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

fn meter_cell(name: String, used: f64, early: bool, t: &Tokens) -> AnyElement {
    let tone = tone(used);
    let figure = match tone {
        Tone::Danger => t.danger_text,
        Tone::Warn => t.warn_text,
        _ if early => t.warn_text,
        _ => t.text_primary,
    };
    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .gap(px(S6))
        .child(
            // The name and its figure on one baseline, the figure leading.
            div()
                .flex()
                .items_baseline()
                .gap(px(S6))
                .typ(Type::Small)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_color(t.text_secondary)
                        .child(name),
                )
                .child(
                    div()
                        .flex_none()
                        .font_weight(FontWeight::MEDIUM)
                        .tabular_nums()
                        .text_color(figure)
                        .child(format!("{}%", used.round())),
                ),
        )
        .child(progress((used / 100.) as f32, tone, t))
        .into_any_element()
}

// One of the popover's blocks: 12 px in from the panel's padding each way,
// so its words start 16 px from the edge.
fn block() -> Div {
    div().flex().flex_col().px(px(S12)).py(px(S12))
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
// padding, 4 px clear above and below.
fn separator(t: &Tokens) -> AnyElement {
    divider(false, t).mx(px(-S4)).my(px(S4)).into_any_element()
}

// The heading of a block that isn't an account's: "Tabs", "Memory".
fn heading(name: &'static str, t: &Tokens) -> Div {
    div()
        .typ(Type::Heading)
        .text_color(t.text_secondary)
        .child(name)
}

// An account's block: its name leading, whose account and which plan
// beside it, over its limits. "Tabs" and "Memory" take a quieter heading.
fn section(
    name: &'static str,
    label: Option<String>,
    plan: Option<String>,
    body: Vec<AnyElement>,
    t: &Tokens,
) -> AnyElement {
    let aside = [label, plan.map(|p| format!("{p} plan"))]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(", ");
    let account = matches!(name, "Claude" | "Codex");
    let title = if account {
        div()
            .typ(Type::BodyStrong)
            .text_color(t.text_primary)
            .child(name)
    } else {
        heading(name, t)
    };
    block()
        .gap(px(S12))
        .child(
            div()
                .flex()
                .items_baseline()
                .gap(px(S8))
                .child(title.flex_none())
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_right()
                        .typ(Type::Small)
                        .text_color(t.text_muted)
                        .child(aside),
                ),
        )
        // A limit's figure, bar and reset time read as one, apart from the
        // next limit's.
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(if account { S16 } else { S4 }))
                .children(body),
        )
        .into_any_element()
}

// `forecast` is when the 5-hour window runs out at this pace, and when it
// resets (brake.rs), said under its bar. How old the figures are is said
// once for the whole popover (as_of_line), not under each account.
fn limits_rows(
    limits: &Limits,
    forecast: Option<(i64, i64)>,
    now: i64,
    t: &Tokens,
) -> Vec<AnyElement> {
    limits
        .limits
        .iter()
        .map(|l| bar(l, forecast.filter(|_| l.name == FIVE), now, t))
        .collect()
}

// Whether figures are old enough to say so: cached ones once they are a
// minute old, live ones past FRESH. "As of just now" would only be noise.
fn old(limits: &Limits, now: i64) -> bool {
    let age = now - limits.as_of;
    age > FRESH || (limits.stale && age >= 60)
}

// "Usage as of 12 min ago", by the oldest of the figures shown, or None
// while they are all new.
fn as_of_line<'a>(shown: impl IntoIterator<Item = &'a Limits>, now: i64) -> Option<String> {
    let oldest = shown
        .into_iter()
        .filter(|limits| old(limits, now))
        .map(|limits| limits.as_of)
        .min()?;
    Some(format!("Usage as of {}", usage::ago(oldest, now)))
}

// "5-hour window        42%" over a bar, and when it starts over under it.
fn bar(limit: &Limit, early: Option<(i64, i64)>, now: i64, t: &Tokens) -> AnyElement {
    let used = shown_used(limit, now);
    let reset = limit.window.resets_at.is_some_and(|at| at <= now);
    let tone = tone(used);
    let figure = match tone {
        Tone::Danger => t.danger_text,
        Tone::Warn => t.warn_text,
        _ => t.text_primary,
    };
    // A window that has started over since says so, not its old figure.
    let when = match (reset, limit.window.resets_at) {
        (true, _) => Some("Has reset".to_string()),
        (false, Some(at)) => Some(usage::resets(at, now)),
        (false, None) => None,
    };
    div()
        .flex()
        .flex_col()
        .child(
            div()
                .flex()
                .items_baseline()
                .gap(px(S8))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .typ(Type::Body)
                        .text_color(t.text_secondary)
                        .child(long_name(&limit.name)),
                )
                .child(
                    div()
                        .flex_none()
                        .typ(Type::BodyStrong)
                        .tabular_nums()
                        .text_color(figure)
                        .child(format!("{}%", used.round())),
                ),
        )
        .child(
            div()
                .mt(px(S8))
                .child(progress_bar((used / 100.) as f32, tone, H_BAR, t)),
        )
        .children(when.map(|when| {
            div()
                .mt(px(S6))
                .typ(Type::Small)
                .text_color(t.text_muted)
                .child(when)
        }))
        .children(early.map(|(out, resets_at)| {
            div()
                .mt(px(S2))
                .typ(Type::Small)
                .text_color(t.warn_text)
                .child(forecast_note(out, resets_at, now))
        }))
        .into_any_element()
}

// A tab's share in its column, right-aligned so the figures line up.
fn share_figure(text: String, t: &Tokens) -> Div {
    div()
        .flex_none()
        .w(px(W_SHARE))
        .text_right()
        .typ(Type::Small)
        .tabular_nums()
        .text_color(t.text_secondary)
        .child(text)
}

// A name and its figure across one line.
fn figure(name: &str, value: String, t: &Tokens) -> AnyElement {
    div()
        .flex()
        .items_baseline()
        .gap(px(S8))
        .child(
            div()
                .flex_1()
                .typ(Type::Body)
                .text_color(t.text_primary)
                .child(name.to_string()),
        )
        .child(
            div()
                .typ(Type::Small)
                .tabular_nums()
                .text_color(t.text_secondary)
                .child(value),
        )
        .into_any_element()
}

// A sentence under a heading: what is missing, or how the figures are
// counted. It may wrap.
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

    use super::{FRESH, Report, Tab, UsageState, as_of_line, reports_for};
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
    fn the_popover_says_how_old_its_figures_are_once_by_the_oldest() {
        let now = 10_000;
        // New live figures and cached ones under a minute old: nothing.
        assert_eq!(as_of_line([&limits(now - 30, false)], now), None);
        assert_eq!(as_of_line([&limits(now - 30, true)], now), None);
        assert_eq!(as_of_line([], now), None);
        // Cached from a minute on, live only past FRESH.
        assert_eq!(
            as_of_line([&limits(now - 120, true)], now).as_deref(),
            Some("Usage as of 2 min ago")
        );
        assert_eq!(as_of_line([&limits(now - 120, false)], now), None);
        // Two old accounts and a new one: one line, by the oldest.
        let (a, b, c) = (
            limits(now - FRESH - 60, false),
            limits(now - 3 * 3600, true),
            limits(now, false),
        );
        assert_eq!(
            as_of_line([&a, &b, &c], now).as_deref(),
            Some("Usage as of 3 h ago")
        );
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
}
