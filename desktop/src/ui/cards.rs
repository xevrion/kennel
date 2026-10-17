use std::sync::{Arc, OnceLock};
use std::time::{Instant, SystemTime};

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use kennel::paths::tilde;
use kennel::text::age;

use super::controls::{
    Kind, TOOLTIP_DELAY, Tone, accent_bar, badge, button, hint, icon, key_button, middle, row,
    section_label, start, tooltip,
};
use super::marks::{self, Shape};
use super::style::{H_LIST_ROW, R_LG, R_MD, S2, S4, S6, S8, S10, S12, S16, S24, Type, TypeExt};
use super::theme::{self, Elevation, MONO_12, Tokens};
use super::workspace::{SidebarMode, Workspace};
use crate::actions::WakeTab;
use crate::app::{Confirm, Status};
use crate::procs;

// The card's width, its narrowest, and the welcome column's.
const CARD: f32 = 480.;
const CARD_MIN: f32 = 320.;
const WELCOME: f32 = 440.;
// How many sessions the welcome offers to reopen.
const RECENT: usize = 5;
// How far each of the welcome's chunks rises into place the first time.
const WELCOME_RISE: f32 = 6.;
// Lines of an exited program's last output a card shows.
const LAST_LINES: usize = 8;
// The age column on a recent session's row.
const AGE: f32 = 40.;

const MARK: &[u8] = include_bytes!("../../assets/kennel.svg");

// What the welcome keeps while it shows: which agents are installed, the
// recent session the arrow keys are on, and whether its entrance played.
#[derive(Default)]
pub struct Welcome {
    // claude, then codex, once the check off the UI thread is back.
    agents: Option<[bool; 2]>,
    checking: bool,
    selected: Option<usize>,
    played: bool,
}

impl Workspace {
    // A sleeping, exited or failed tab: what it is, where, what happened,
    // and the way back. Never more than one filled button.
    pub(super) fn render_card(
        &self,
        mode: SidebarMode,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> AnyElement {
        let t = theme::tokens(cx).clone();
        let Some(tab) = self.kennel.tab() else {
            return Empty.into_any_element();
        };
        let id = tab.id;
        // An agent without a resume command starts over too.
        let fresh = tab.spec.is_shell()
            || (tab.spec.agent.as_deref())
                .is_some_and(|name| self.kennel.agent(name).is_none_or(|a| a.resume.is_none()));
        let action = match &tab.status {
            Status::Exited { .. } if fresh => "start again",
            Status::Exited { .. } => "resume",
            Status::Failed(_) => "try again",
            _ => "wake",
        };
        let state = match &tab.status {
            Status::Failed(_) => ("couldn't start".to_string(), t.danger_text),
            Status::Exited { code, .. } if *code != 0 => {
                (format!("exited with code {code}"), t.danger_text)
            }
            Status::Exited { .. } => ("exited".to_string(), t.text_muted),
            _ => ("asleep".to_string(), t.text_muted),
        };
        let width = px(CARD)
            .min(self.pane_width(mode, window) - px(2. * S24))
            .max(px(CARD_MIN));
        let missing = match &tab.status {
            Status::Failed(message) => missing_program(message),
            _ => None,
        };
        let detail = match &tab.status {
            Status::Exited { last_lines, .. } => last_output(last_lines, &t),
            Status::Failed(message) => Some(failure(message, &t)),
            _ => None,
        };
        let wake = key_button("card-wake", action, "enter", Kind::Primary, &t)
            .on_click(cx.listener(move |this, _, window, cx| this.wake(id, window, cx)));
        let close = key_button("card-close", "close tab", "alt+w", Kind::Ghost, &t)
            .on_click(cx.listener(move |this, _, window, cx| this.ask_close(id, window, cx)));
        let setup = missing.is_some().then(|| {
            button("card-agents", "set up agents", Kind::Secondary, &t)
                .on_click(cx.listener(|this, _, window, cx| this.open_settings(window, cx)))
        });
        // The meta line's room for the path, from average advances: the
        // program, the state and their separators take the rest.
        let program = tab.spec.label().to_string();
        let path = tilde(&tab.spec.cwd, &self.kennel.home);
        let words = program.len() + state.0.len() + 6;
        let path_room = width - px(2. * S24) - px(6.5 * words as f32);
        let path_chars = (path_room / px(MONO_12)).floor().max(8.) as usize;
        let shown = start(&path, path_chars);
        let shortened = shown != path;
        let dot = || div().child("·");
        div()
            .flex()
            .flex_col()
            .flex_none()
            .w(width)
            .p(px(S24))
            .rounded(px(R_LG))
            .bg(t.bg_elevated)
            .border_1()
            .border_color(t.border)
            .shadow(t.shadow(Elevation::Raised))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(S8))
                    .child(marks::status(Shape::of(tab), &t))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .typ(Type::Title)
                            .text_color(t.text_primary)
                            .child(tab.name()),
                    ),
            )
            .child(
                div()
                    .id("card-meta")
                    .mt(px(S4))
                    .flex()
                    .items_center()
                    .gap(px(S6))
                    .typ(Type::Small)
                    .text_color(t.text_muted)
                    .child(marks::tab(&tab.spec, &self.kennel.agents, t.text_muted))
                    .child(program)
                    .child(dot())
                    .child(
                        div()
                            .min_w_0()
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .typ(Type::Mono)
                            .child(shown),
                    )
                    .child(dot())
                    .child(div().flex_none().text_color(state.1).child(state.0))
                    .when(shortened, |el| {
                        el.tooltip(tooltip(path.clone(), None))
                            .tooltip_show_delay(TOOLTIP_DELAY)
                    }),
            )
            // Asleep without you asking: say so, so it doesn't look like a
            // crash.
            .when_some(tab.slept.map(|s| s.describe()), |el, slept| {
                el.child(
                    div()
                        .mt(px(S12))
                        .typ(Type::Small)
                        .text_color(t.text_secondary)
                        .child(slept),
                )
            })
            .when_some(detail, |el, detail| {
                el.child(div().mt(px(S16)).child(detail))
            })
            .child(
                div()
                    .mt(px(S24))
                    .flex()
                    .flex_wrap()
                    .gap(px(S8))
                    .child(wake)
                    .children(setup)
                    .child(close),
            )
            .into_any_element()
    }

    // The window with no tabs: what kennel is, whether it can find your
    // agents, the two ways in, the sessions you could pick up again, and the
    // keys that do all of it. Its first showing arrives in three steps.
    pub(super) fn render_empty(
        &mut self,
        mode: SidebarMode,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> AnyElement {
        let t = theme::tokens(cx).clone();
        self.prepare_welcome(window, cx);
        let now = Instant::now();
        let chunk = |index: u32, el: Div| {
            let (opacity, below) = self.fx.welcome_chunk(index, WELCOME_RISE, now);
            el.relative().top(px(below)).opacity(opacity)
        };
        let found = self.welcome.agents;
        let agents = [("claude", 0), ("codex", 1)]
            .map(|(name, i)| agent_badge(name, found.map(|f| f[i]), &t));
        let new = key_button("empty-new", "new tab", "alt+n", Kind::Primary, &t).on_click(
            cx.listener(|this, _, window, cx| {
                if this.overlay.is_none() {
                    this.open_new_tab(window, cx);
                }
            }),
        );
        let open = key_button("empty-open", "open a session", "alt+g", Kind::Secondary, &t)
            .on_click(cx.listener(|this, _, window, cx| {
                if this.overlay.is_none() {
                    this.open_picker(window, cx);
                }
            }));
        let width = px(WELCOME).min(self.pane_width(mode, window) - px(2. * S24));
        let recent = self.render_recent(width, &t, cx);
        let header = div()
            .flex()
            .flex_col()
            .items_center()
            .child(img(mark()).size(px(40.)).flex_none())
            .child(
                div()
                    .mt(px(S12))
                    .typ(Type::Display)
                    .text_color(t.text_primary)
                    .child("kennel"),
            )
            .child(
                div()
                    .mt(px(S4))
                    .typ(Type::Small)
                    .text_color(t.text_muted)
                    .child("a quiet home for your coding agents"),
            )
            .child(div().mt(px(S24)).flex().gap(px(S8)).children(agents));
        let buttons = div()
            .mt(px(S24))
            .flex()
            .flex_wrap()
            .justify_center()
            .gap(px(S8))
            .child(new)
            .child(open);
        let primer = div()
            .mt(px(S24))
            .flex()
            .flex_wrap()
            .justify_center()
            .gap(px(S16))
            .child(hint("alt+n", "new tab", &t))
            .child(hint("alt+g", "sessions", &t))
            .child(hint("alt+/", "all keys", &t));
        div()
            .flex()
            .flex_col()
            .flex_none()
            .items_center()
            .w(width)
            .child(chunk(0, header))
            .child(chunk(1, buttons))
            .child(chunk(
                2,
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .w_full()
                    .children(recent)
                    .child(primer),
            ))
            .into_any_element()
    }

    // The welcome's one-time work, started from its first frame and never
    // holding it up: the entrance, the agent check and the session scan.
    fn prepare_welcome(&mut self, window: &mut Window, cx: &mut Context<Workspace>) {
        if !self.welcome.played {
            self.welcome.played = true;
            if !self.calm(cx) {
                self.fx.welcome = Some(Instant::now());
                window.request_animation_frame();
            }
        }
        if self.welcome.agents.is_none() && !self.welcome.checking {
            self.welcome.checking = true;
            cx.spawn(async move |this, cx| {
                let found = cx
                    .background_spawn(async {
                        [procs::installed("claude"), procs::installed("codex")]
                    })
                    .await;
                let _ = this.update(cx, |this, cx| {
                    this.welcome.agents = Some(found);
                    this.welcome.checking = false;
                    cx.notify();
                });
            })
            .detach();
        }
        if self.sessions.is_none() && !self.scanning {
            cx.on_next_frame(window, |this, _, cx| this.scan(cx));
        }
    }

    // Up to RECENT sessions, newest first, once the scan is back; rows like
    // the picker's. Nothing at all while it runs or when there are none.
    fn render_recent(&self, width: Pixels, t: &Tokens, cx: &mut Context<Workspace>) -> Option<Div> {
        let list = self.sessions.as_deref().filter(|list| !list.is_empty())?;
        let now = SystemTime::now();
        // Title and path share what the list's padding and border, the
        // mark, the gaps and the age leave.
        let text = width - px(2. * (S6 + 1.) + 2. * S12 + 14. + 3. * S10 + AGE);
        let path_chars = ((text * 0.45) / px(MONO_12)).floor().max(6.) as usize;
        let rows = list.iter().take(RECENT).enumerate().map(|(i, session)| {
            let selected = self.welcome.selected == Some(i);
            let path = tilde(&session.cwd, &self.kennel.home);
            row(("recent", i), selected, t)
                .w_full()
                .h(px(H_LIST_ROW))
                .px(px(S12))
                .gap(px(S10))
                .when(selected, |el| el.child(accent_bar(H_LIST_ROW, t)))
                .child(marks::provider(session.provider, t.text_muted))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .typ(Type::Body)
                        .text_color(t.text_primary)
                        .child(self.kennel.label(session).to_string()),
                )
                .child(
                    div()
                        .flex_none()
                        .typ(Type::Mono)
                        .text_color(t.text_muted)
                        .child(middle(&path, path_chars)),
                )
                .child(
                    div()
                        .flex_none()
                        .w(px(AGE))
                        .text_right()
                        .typ(Type::Mono)
                        .text_color(t.text_muted)
                        .child(age(session.modified, now)),
                )
                .on_click(cx.listener(move |this, _, window, cx| this.open_recent(i, window, cx)))
        });
        // Raised a step off the pane, padded like the palette's list so the
        // rows' corners sit concentric inside it.
        Some(
            div()
                .mt(px(S24))
                .flex()
                .flex_col()
                .w_full()
                .p(px(S6))
                .gap(px(S2))
                .rounded(px(R_LG))
                .bg(t.bg_elevated)
                .border_1()
                .border_color(t.border)
                .shadow(t.shadow(Elevation::Raised))
                .child(section_label("recent", t).h(px(24.)))
                .children(rows),
        )
    }

    fn recent_count(&self) -> usize {
        self.sessions
            .as_ref()
            .map_or(0, |list| list.len().min(RECENT))
    }

    // A recent session from the welcome opens like one from the picker: in
    // its tab if it has one, after asking if another terminal may have it.
    fn open_recent(&mut self, index: usize, window: &mut Window, cx: &mut Context<Workspace>) {
        let Some(session) = self.sessions.as_ref().and_then(|l| l.get(index)).cloned() else {
            return;
        };
        self.welcome.selected = None;
        if self.kennel.with_session(&session.id).is_none() && session.is_live() {
            self.confirm(Confirm::OpenLive(session), window, cx);
            return;
        }
        self.open(&session, window, cx);
    }

    // Up and down move through the recent sessions and enter opens the one
    // they are on; the welcome holds focus while there are no tabs.
    pub(super) fn welcome_keys(
        &self,
        el: Stateful<Div>,
        cx: &mut Context<Workspace>,
    ) -> Stateful<Div> {
        el.on_key_down(cx.listener(|this, e: &KeyDownEvent, _, cx| {
            let count = this.recent_count();
            let step: isize = match e.keystroke.key.as_str() {
                "down" => 1,
                "up" => -1,
                _ => return,
            };
            if count == 0 || e.keystroke.modifiers.modified() {
                return;
            }
            let next = match this.welcome.selected {
                None if step > 0 => 0,
                None => count - 1,
                Some(i) => (i as isize + step).rem_euclid(count as isize) as usize,
            };
            this.welcome.selected = Some(next);
            cx.stop_propagation();
            cx.notify();
        }))
        .on_action(cx.listener(|this, _: &WakeTab, window, cx| {
            if let Some(i) = this.welcome.selected {
                this.open_recent(i, window, cx);
            }
        }))
    }
}

// kennel's own mark, drawn in its own colors.
fn mark() -> Arc<Image> {
    static IMAGE: OnceLock<Arc<Image>> = OnceLock::new();
    IMAGE
        .get_or_init(|| Arc::new(Image::from_bytes(ImageFormat::Svg, MARK.to_vec())))
        .clone()
}

// "claude" with a check when it is on PATH, "codex not found" when it is
// not, and plain while the check runs.
fn agent_badge(name: &'static str, found: Option<bool>, t: &Tokens) -> Div {
    match found {
        Some(true) => {
            badge(name, Tone::Ok, t)
                .gap(px(S4))
                .child(icon("icons/check.svg", 12., t.ok_text))
        }
        Some(false) => badge(format!("{name} not found"), Tone::Neutral, t),
        None => badge(name, Tone::Neutral, t),
    }
}

// The program a failed start could not find, from its message.
fn missing_program(message: &str) -> Option<&str> {
    message
        .split_once(" isn't on your PATH")
        .map(|(program, _)| program)
}

// Why a start failed. A missing program is set in mono, at the head of its
// own short sentence, with what to do about it on the line below.
fn failure(message: &str, t: &Tokens) -> AnyElement {
    let text = div().typ(Type::Small).text_color(t.text_secondary);
    let Some(program) = missing_program(message) else {
        return text.child(message.to_string()).into_any_element();
    };
    let rest = &message[program.len()..];
    let (first, then) = rest.split_once(". ").unwrap_or((rest, ""));
    text.flex()
        .flex_col()
        .gap(px(S2))
        .child(
            div()
                .flex()
                .items_baseline()
                .child(
                    div()
                        .typ(Type::Mono)
                        .text_color(t.text_primary)
                        .child(program.to_string()),
                )
                .child(format!("{first}.")),
        )
        .when(!then.is_empty(), |el| el.child(then.to_string()))
        .into_any_element()
}

// The last lines a program printed before it exited, in an inset well. A
// program quit on purpose with nothing to say gets no well.
fn last_output(last_lines: &[String], t: &Tokens) -> Option<AnyElement> {
    let lines: Vec<&String> = last_lines.iter().filter(|l| !l.trim().is_empty()).collect();
    if lines.is_empty() {
        return None;
    }
    let shown = lines.len().saturating_sub(LAST_LINES);
    Some(
        div()
            .flex()
            .flex_col()
            .p(px(S12))
            .rounded(px(R_MD))
            .bg(t.bg_inset)
            .typ(Type::Mono)
            .text_color(t.text_secondary)
            .children(
                lines[shown..]
                    .iter()
                    .map(|line| div().truncate().child(line.trim_end().to_string())),
            )
            .into_any_element(),
    )
}
