use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use kennel::launch::Launch;
use kennel::paths::{expand_home, tilde};
use kennel::provider::Provider;

use super::controls::{
    TOOLTIP_DELAY, Tone, action_tooltip, icon, keycap, popover_surface, progress,
};
use super::menu::Leaving;
use super::style::px;
use super::style::{H_MENU_ITEM, R_SM, S2, S4, S6, S8, S16, Type, TypeExt};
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
const WIDTH: f32 = 320.;
// Just under the sidebar's header, where the awake count sits.
const AT: (f32, f32) = (8., 46.);

// What kennel knows of Claude and Codex usage, by account: the folder
// claude or codex keeps its config in (see kennel::launch::Roots).
#[derive(Default)]
pub struct UsageState {
    // The last status line report of each claude tab.
    tabs: HashMap<u64, Report>,
    // From claude tabs' status lines, by the newest report.
    live: HashMap<PathBuf, Limits>,
    // What Claude Code cached in .claude.json.
    cached: HashMap<PathBuf, Limits>,
    codex: HashMap<PathBuf, Limits>,
    // When each codex account was last asked, and how many asks are out.
    asked: HashMap<PathBuf, Instant>,
    asking: usize,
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
        let config = self.kennel.roots(tab.spec.folder.as_deref()).claude;
        let own = statusline::own_status_line(&config, &tab.spec.cwd);
        let state = self.kennel.state_dir();
        let socket = doorbell::socket(state);
        statusline::bridge(launch, &exe, tab.id, &socket, own.as_ref(), state);
    }

    // A claude tab's status line said something.
    pub fn heard_usage(&mut self, report: Report, cx: &mut Context<Workspace>) {
        let home = &self.kennel.home;
        let account = match report.config.as_deref() {
            Some(dir) => expand_home(dir, home),
            None => home.join(".claude"),
        };
        if let Some(limits) = report.limits(usage::now()) {
            let limits = limits.over(self.usage.live.get(&account));
            self.usage.live.insert(account, limits);
        }
        let shown = matches!(self.overlay, Some(Overlay::Usage))
            || self.kennel.tab().is_some_and(|t| t.id == report.tab);
        self.usage.tabs.insert(report.tab, report);
        if shown {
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
            None => self.open_usage(window, cx),
            Some(_) => {}
        }
    }

    pub(super) fn open_usage(&mut self, window: &mut Window, cx: &mut Context<Workspace>) {
        self.open_overlay(Overlay::Usage, window, cx);
        self.read_usage(cx);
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
                    cx.notify();
                });
            })
            .detach();
        }
    }

    // Every claude account kennel starts tabs in, and any a status line
    // reported from.
    fn claude_accounts(&self) -> Vec<PathBuf> {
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
    fn claude_limits(&self, account: &PathBuf) -> Option<&Limits> {
        let live = self.usage.live.get(account);
        let cached = self.usage.cached.get(account);
        match (live, cached) {
            (Some(l), Some(c)) => Some(if c.as_of > l.as_of { c } else { l }),
            (l, c) => l.or(c),
        }
    }

    // What kennel knows of the limits of the account a tab runs on.
    pub(super) fn limits_of(&self, tab: &Tab) -> Option<&Limits> {
        let roots = self.kennel.roots(tab.spec.folder.as_deref());
        match tab.spec.provider {
            Provider::Claude => self.claude_limits(&roots.claude),
            Provider::Codex => self.usage.codex.get(&roots.codex),
            Provider::Shell => None,
        }
    }

    // Opens at once; it only fades on the way out (render_popover_exit).
    pub(super) fn render_usage(
        &mut self,
        _: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> AnyElement {
        let t = theme::tokens(cx).clone();
        if !matches!(self.overlay, Some(Overlay::Usage)) {
            return Empty.into_any_element();
        }
        self.fx.popover.show(true);
        self.popover_out = Some(Leaving::Usage);
        let popover = self.usage_popover(&t, true, cx);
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

    // The popover in its place. `live` is the open one, which takes focus
    // and clicks; otherwise it is fading out.
    pub(super) fn usage_popover(
        &self,
        t: &Tokens,
        live: bool,
        cx: &mut Context<Workspace>,
    ) -> AnyElement {
        let now = usage::now();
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
            let body = match limits {
                Some(limits) => limits_rows(limits, now, t),
                None if self.prefs.claude_usage => vec![note(
                    "nothing yet. it shows once a claude tab gets an answer",
                    t,
                )],
                None => vec![note("turn on “show claude usage” in settings", t)],
            };
            sections.push(section("claude", label, None, body, t));
        }

        let mut codex: Vec<(&PathBuf, &Limits)> = self.usage.codex.iter().collect();
        codex.sort_by(|a, b| a.0.cmp(b.0));
        let named = self.usage.asked.len() > 1;
        for (dir, limits) in codex {
            let label = named.then(|| tilde(dir, &home));
            sections.push(section(
                "codex",
                label,
                limits.plan.clone(),
                limits_rows(limits, now, t),
                t,
            ));
        }
        if self.usage.asking > 0 && self.usage.codex.is_empty() {
            sections.push(section(
                "codex",
                None,
                None,
                vec![note("asking codex…", t)],
                t,
            ));
        }
        sections.push(self.memory_section(t, live, cx));

        let popover = popover_surface(t)
            .w(px(WIDTH))
            .p(px(S16))
            .gap(px(S16))
            .children(sections);
        let popover = if live {
            popover
                .id("usage")
                .key_context(OVERLAY)
                .track_focus(&self.overlay_focus)
                .occlude()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .into_any_element()
        } else {
            popover.into_any_element()
        };
        // Top left, just under the header, whether it was the awake count
        // or alt+l that opened it.
        anchored()
            .position(point(px(AT.0), px(AT.1)))
            .snap_to_window_with_margin(px(8.))
            .child(popover)
            .into_any_element()
    }

    // kennel's own memory and its tabs', with the row that sleeps idle
    // tabs, which clicking the awake count used to do.
    fn memory_section(&self, t: &Tokens, live: bool, cx: &mut Context<Workspace>) -> AnyElement {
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
            kennel.unwrap_or_else(|| "unknown".into()),
            t,
        )];
        // Nothing running: nothing to count and nothing to put to sleep.
        if running == 0 {
            return section("memory", None, None, rows, t);
        }
        let (hover, pressed) = (t.hover, t.pressed);
        let sleep = div()
            .id("usage-sleep")
            .flex()
            .items_center()
            .gap(px(S8))
            .h(px(H_MENU_ITEM))
            .mx(px(-S8))
            .mt(px(S4))
            .px(px(S8))
            .rounded(px(R_SM))
            .typ(Type::Body)
            .text_color(t.text_primary)
            .child(div().flex_1().child("sleep idle tabs"))
            .child(keycap(&keys::key("sleep-idle"), t))
            .when(live, |el| {
                el.cursor_pointer()
                    .hover(move |s| s.bg(hover))
                    .active(move |s| s.bg(pressed))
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
        let tabs = div()
            .id("usage-tabs")
            .flex()
            .items_center()
            .gap(px(S8))
            .h(px(H_MENU_ITEM))
            .mx(px(-S8))
            .my(px(-S6))
            .px(px(S8))
            .rounded(px(R_SM))
            // The chevron follows the words, so the figure stays in line
            // with the one above it.
            .child(
                div()
                    .flex()
                    .flex_1()
                    .items_center()
                    .gap(px(S4))
                    .typ(Type::Small)
                    .text_color(t.text_secondary)
                    .child(name)
                    .child(icon("icons/chevron-right.svg", 12., t.text_muted)),
            )
            .child(
                div()
                    .typ(Type::Mono)
                    .text_color(t.text_primary)
                    .child(procs::size(agents)),
            )
            .when(live, |el| {
                el.cursor_pointer()
                    .hover(move |s| s.bg(hover))
                    .active(move |s| s.bg(pressed))
                    .tooltip(action_tooltip("go to a tab", "quick-switch"))
                    .tooltip_show_delay(TOOLTIP_DELAY)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.close_overlay(window, cx);
                        this.open_switcher(window, cx);
                    }))
            });
        rows.extend([tabs.into_any_element(), sleep.into_any_element()]);
        section("memory", None, None, rows, t)
    }
}

// A heading, with whose account and which plan beside it, over its rows.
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
    div()
        .flex()
        .flex_col()
        .gap(px(S8))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(S8))
                .typ(Type::Label)
                .text_color(t.text_muted)
                .child(div().flex_none().child(name))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_right()
                        .child(aside),
                ),
        )
        .children(body)
        .into_any_element()
}

fn limits_rows(limits: &Limits, now: i64, t: &Tokens) -> Vec<AnyElement> {
    let mut rows: Vec<AnyElement> = limits.limits.iter().map(|l| bar(l, now, t)).collect();
    // Cached numbers say how old they are once that is a minute or more;
    // "as of just now" would only be noise.
    let age = now - limits.as_of;
    if age > FRESH || (limits.stale && age >= 60) {
        rows.push(note(&format!("as of {}", usage::ago(limits.as_of, now)), t));
    }
    rows
}

// "5 h                20%" over a thin bar, and when it starts over under it.
fn bar(limit: &Limit, now: i64, t: &Tokens) -> AnyElement {
    let reset = limit.window.resets_at.filter(|at| *at <= now).is_some();
    // A window that has started over since says so, not its old figure.
    let used = if reset {
        0.
    } else {
        limit.window.used.clamp(0., 100.)
    };
    let tone = match used {
        u if u >= 90. => Tone::Danger,
        u if u >= 70. => Tone::Warn,
        _ => Tone::Neutral,
    };
    let when = match (reset, limit.window.resets_at) {
        (true, _) => Some("has reset".to_string()),
        (false, Some(at)) => Some(usage::resets(at, now)),
        (false, None) => None,
    };
    div()
        .flex()
        .flex_col()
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
                        .typ(Type::Small)
                        .text_color(t.text_secondary)
                        .child(limit.name.clone()),
                )
                .child(
                    div()
                        .flex_none()
                        .typ(Type::Mono)
                        .text_color(t.text_primary)
                        .child(format!("{}%", used.round())),
                ),
        )
        .child(
            div()
                .mt(px(S6))
                .child(progress((used / 100.) as f32, tone, t)),
        )
        .children(when.map(|when| {
            div()
                .mt(px(S4))
                .typ(Type::Mono)
                .text_color(t.text_muted)
                .child(when)
        }))
        .into_any_element()
}

// A name and its figure across one line.
fn figure(name: &str, value: String, t: &Tokens) -> AnyElement {
    div()
        .flex()
        .items_center()
        .gap(px(S8))
        .child(
            div()
                .flex_1()
                .typ(Type::Small)
                .text_color(t.text_secondary)
                .child(name.to_string()),
        )
        .child(
            div()
                .typ(Type::Mono)
                .text_color(t.text_primary)
                .child(value),
        )
        .into_any_element()
}

fn note(text: &str, t: &Tokens) -> AnyElement {
    div()
        .mt(px(-S2))
        .typ(Type::Small)
        .text_color(t.text_muted)
        .child(text.to_string())
        .into_any_element()
}
