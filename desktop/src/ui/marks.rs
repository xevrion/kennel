use std::cell::Cell;
use std::sync::OnceLock;
use std::time::Instant;

use gpui_kit::assets::IconNamed;
use gpui_kit::component::IconName;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use kennel::agents::{self, Agent, Program};
use kennel::program_status::Said;
use kennel::provider::Provider;
use kennel::signs::Source;
use kennel::state::TabSpec;
use kennel::term::Activity;

use super::controls::icon;
use super::logos;
use super::style::device;
use super::style::px;
use super::style::{ICON, ICON_SM, ICON_XS, S6, Type, TypeExt, stroke};
use super::theme::Tokens;
use crate::app::{Status, Tab};
use crate::assets;

// What a tab is doing, as one shape per meaning: color never carries a state
// on its own.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Shape {
    Starting,
    Running,
    Working,
    Waiting,
    Sleeping,
    // Quit on purpose, with code 0: the same cross, without the alarm.
    Ended,
    Exited,
}

impl Shape {
    pub fn of(tab: &Tab) -> Shape {
        match &tab.status {
            // Looked at before it wakes (ui/wake_look.rs).
            _ if tab.waking && !tab.awake() => Shape::Starting,
            Status::Holding { .. } => Shape::Starting,
            Status::Running(run) if run.starting() => Shape::Starting,
            Status::Running(_) => match tab.activity {
                Activity::Idle => Shape::Running,
                Activity::Working => Shape::Working,
                Activity::Blocked => Shape::Waiting,
            },
            Status::Sleeping => Shape::Sleeping,
            Status::Exited { code: 0, .. } => Shape::Ended,
            Status::Exited { .. } | Status::Failed(_) => Shape::Exited,
        }
    }

    // A failed start or a crash draws the exited cross, but says what
    // happened in words, so the list and tooltips don't lean on its color.
    pub fn describe(tab: &Tab) -> String {
        described(&tab.status, Shape::of(tab))
    }

    // The status tooltip: what it is, and for an agent that doesn't report
    // it, where kennel read it ("Waiting on you, from its bell").
    pub fn explain(tab: &Tab) -> String {
        explained(
            &Shape::describe(tab),
            Shape::of(tab),
            tab.source,
            tab.said.as_ref(),
        )
    }

    pub fn label(self) -> &'static str {
        match self {
            Shape::Starting => "Starting",
            Shape::Running => "Running",
            Shape::Working => "Working",
            Shape::Waiting => "Waiting on you",
            Shape::Sleeping => "Asleep",
            Shape::Ended | Shape::Exited => "Exited",
        }
    }

    pub fn spins(self) -> bool {
        matches!(self, Shape::Starting | Shape::Working)
    }
}

// The same words as the exited card (cards.rs): a crash says its code.
fn described(status: &Status, shape: Shape) -> String {
    match status {
        Status::Failed(_) => "Couldn't start".to_string(),
        Status::Exited { code, .. } if *code != 0 => format!("Exited with code {code}"),
        _ => shape.label().to_string(),
    }
}

// Only working and waiting are read from signs; a tab that went quiet is
// running like any other. A program that waits on you and said why (OSC
// 7501) is as it said: "Waiting for permission: Approve edit to main.rs".
fn explained(label: &str, shape: Shape, source: Option<Source>, said: Option<&Said>) -> String {
    match (shape, source, said) {
        (Shape::Waiting, _, Some(said)) => said.words(),
        (Shape::Working | Shape::Waiting, Some(source), _) => {
            format!("{label}, {}", source.said())
        }
        _ => label.to_string(),
    }
}

// Whether a list row shows its status at all. Running and asleep are
// what most tabs are most of the time, and a mark on each of thirty rows
// says nothing: the slot stays empty, and the name's tone says asleep.
pub fn worth_showing(shape: Shape) -> bool {
    !matches!(shape, Shape::Running | Shape::Sleeping)
}

// The box every status glyph sits in, so rows line up whatever the shape.
pub const GLYPH: f32 = 10.;
// The halo behind a glyph that just started waiting on you.
const HALO: f32 = 16.;
// A finished turn you haven't seen: a filled dot, big enough to find in a
// long list at a glance.
const DONE_DOT: f32 = 7.;

// One shape per meaning, so the three that matter most read apart even in
// grayscale: running is a small dot, working a spinner, waiting on you a
// ring around a dot.
pub fn status(shape: Shape, t: &Tokens) -> AnyElement {
    status_with(shape, None, t)
}

// The glyph with the waiting halo behind it at `halo` alpha, while it plays.
pub fn status_with(shape: Shape, halo: Option<f32>, t: &Tokens) -> AnyElement {
    let glyph = match shape {
        Shape::Starting => spinner(t.text_muted).into_any_element(),
        Shape::Working => spinner(t.working).into_any_element(),
        // The shape says running; a quiet color leaves the waiting ring the
        // only saturated mark in a long list.
        Shape::Running => dot(6., t.text_muted).into_any_element(),
        Shape::Waiting => ring(GLYPH, t.warn)
            .flex()
            .items_center()
            .justify_center()
            .child(dot(4., t.warn))
            .into_any_element(),
        Shape::Sleeping => ring(8., t.asleep_muted).into_any_element(),
        Shape::Ended => icon(assets::CROSS, 8., t.text_muted).into_any_element(),
        Shape::Exited => icon(assets::CROSS, 8., t.danger).into_any_element(),
    };
    let inset = (GLYPH - HALO) / 2.;
    div()
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(GLYPH))
        .when_some(halo.filter(|a| *a > 0.), |el, alpha| {
            el.child(
                div()
                    .absolute()
                    .left(px(inset))
                    .top(px(inset))
                    .size(px(HALO))
                    .rounded_full()
                    .bg(t.warn.opacity(alpha)),
            )
        })
        .child(glyph)
        .into_any_element()
}

// A session running outside kennel (elsewhere.rs): the running dot, dimmed,
// in the working color while its transcript says it works. It never spins:
// a spinner would redraw the window for a session kennel can't see moving.
pub fn elsewhere(working: bool, t: &Tokens) -> Div {
    let color = if working { t.working } else { t.asleep_muted };
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(GLYPH))
        .child(dot(6., color))
}

fn dot(size: f32, color: Hsla) -> Div {
    div().flex_none().size(px(size)).rounded_full().bg(color)
}

fn ring(size: f32, color: Hsla) -> Div {
    div()
        .flex_none()
        .size(px(size))
        .rounded_full()
        .border(stroke(1.5))
        .border_color(color)
}

// A finished turn you have not looked at yet, in a row's status slot when
// its status is a quiet one: a filled dot in the done color, in the glyph's
// box.
pub fn unseen_glyph(t: &Tokens) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(GLYPH))
        .child(dot(DONE_DOT, t.done))
}

// A finished turn you have not looked at yet: the same dot where the row's
// provider mark sits, in the same 14 px box, never in the waiting color.
pub fn unseen(t: &Tokens) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(ICON))
        .child(dot(DONE_DOT, t.done))
}

// Twelve spokes fading from the leading one, turned one spoke every
// SPIN_STEP, as the native spinners turn: each step lands the glyph on
// itself, so it reads as motion rather than an arc that stutters. A smooth one
// would redraw the whole window at the display's rate for as long as an agent
// works; stepped, the workspace redraws every SPIN_STEP (see sync_spin).
pub use super::style::SPIN_STEP;
const SPIN_STEPS: u128 = 12;

// Set each frame by the window being drawn: with reduced motion, drawing
// on the cpu, or whenever its spinner timer is off (sync_spin: another app
// in front), every spinner holds its first step. A still glyph keeps a
// redraw for some other reason (a hover, output) from jumping it to a new
// angle, which read as a spinner that lags. Per thread, as the windows are
// drawn on one, so each window sets it before it draws.
thread_local! {
    static STILL: Cell<bool> = const { Cell::new(false) };
}

pub fn hold_still(still: bool) {
    STILL.set(still);
}

#[cfg(test)]
pub fn still() -> bool {
    STILL.get()
}

// The clock every spinner steps by, so all of them turn together.
fn since_epoch() -> u128 {
    static EPOCH: OnceLock<Instant> = OnceLock::new();
    EPOCH.get_or_init(Instant::now).elapsed().as_millis()
}

// How long until the spinners' next step. A timer of a whole SPIN_STEP
// after a late redraw would land some frames two steps on and others on the
// same one, which reads as a stutter; waking at the step itself gives one
// spoke a frame.
pub fn next_step_in() -> std::time::Duration {
    let step = SPIN_STEP.as_millis();
    let left = step - since_epoch() % step;
    std::time::Duration::from_millis(left as u64)
}

pub fn spinner(color: Hsla) -> Svg {
    let elapsed = since_epoch();
    let step = if STILL.get() {
        0
    } else {
        elapsed / SPIN_STEP.as_millis() % SPIN_STEPS
    };
    let turn = Transformation::rotate(percentage(step as f32 / SPIN_STEPS as f32));
    icon(assets::SPINNER, ICON_XS, color).with_transformation(turn)
}

// The mark of what runs in a tab, in a `size` box: the agent's logo, in its
// own colors or, for one that is black or white by brand, in `color`; and
// kennel's own mark for a shell. On a row lit in the accent (`color` is
// accent_fg) a logo is drawn in that color alone, as the status marks are.
pub fn provider(provider: Provider, color: Hsla, t: &Tokens) -> Div {
    provider_at(provider, ICON, color, t)
}

pub fn provider_at(provider: Provider, size: f32, color: Hsla, t: &Tokens) -> Div {
    let mark = match logos::of_provider(provider) {
        Some(logo) => logo_mark(logo, size, color, t),
        None => icon(assets::SHELL, size, color).into_any_element(),
    };
    boxed(size, mark)
}

fn boxed(size: f32, mark: AnyElement) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(size))
        .child(mark)
}

// A logo fills its square to the edge, where kennel's own marks and
// Lucide's leave a margin, so it is drawn a size smaller to sit beside them
// at the same weight: 14 in a 16 px box, as beside a tab's name.
const LOGO_SHARE: f32 = ICON_SM / ICON;

fn logo_mark(logo: &logos::Logo, size: f32, color: Hsla, t: &Tokens) -> AnyElement {
    let drawn = size * LOGO_SHARE;
    let image = logo
        .color
        .as_ref()
        .filter(|_| color != t.accent_fg)
        .and_then(|colored| logos::image(colored, f32::from(px(drawn)), device(), color, t));
    match image {
        Some(image) => img(image).size(px(drawn)).flex_none().into_any_element(),
        None => icon(logo.mono, drawn, color).into_any_element(),
    }
}

// What runs in a tab, or would in a new one, in a 16 px box like the
// provider marks. An agent that is gone from agents.json draws the default.
pub fn program(program: &Program, agents: &[Agent], color: Hsla, t: &Tokens) -> Div {
    match program {
        Program::Builtin(p) => provider(*p, color, t),
        Program::Agent(name) => boxed(ICON, agent(agents::find(agents, name), color, t)),
    }
}

pub fn tab(spec: &TabSpec, agents: &[Agent], color: Hsla, t: &Tokens) -> Div {
    program(&chosen(spec), agents, color, t)
}

// What a tab's mark shows it runs: the agent of its own, or the program.
pub fn chosen(spec: &TabSpec) -> Program {
    match &spec.agent {
        Some(name) => Program::Agent(name.clone()),
        None => Program::Builtin(spec.provider),
    }
}

// The agent's logo when it is one kennel knows, or one of a few icons by
// name, or its own glyph drawn as text.
fn agent(agent: Option<&Agent>, color: Hsla, t: &Tokens) -> AnyElement {
    if let Some(logo) = agent.and_then(logos::of_agent) {
        return logo_mark(logo, ICON, color, t);
    }
    let mark = agent
        .and_then(|a| a.mark.as_deref())
        .unwrap_or(agents::DEFAULT_ICON);
    let path = match mark {
        "bot" => IconName::Bot,
        "cpu" => IconName::Cpu,
        "star" => IconName::Star,
        "terminal" => IconName::SquareTerminal,
        "globe" => IconName::Globe,
        glyph => {
            return div()
                .text_size(px(ICON_SM))
                .line_height(px(ICON))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(color)
                .child(glyph.to_string())
                .into_any_element();
        }
    };
    icon(path.path(), ICON, color).into_any_element()
}

// The tag at the end of a session's row in the picker and the library: open
// in a tab here, live in a terminal elsewhere, or with its folder gone. "In
// a tab" is one quiet tag with no ring: a ring there read as asleep and open
// at once, and the tab's own row says how it is. Live is quiet too: amber
// means waiting on you, and a session in another terminal isn't.
pub const FOLDER_GONE: &str = "Folder gone";
pub const IN_A_TAB: &str = "In a tab";

// Beside the title of a codex session archived in codex (Session::archived),
// which codex won't resume until it is unarchived.
pub const ARCHIVED: &str = "Archived";
pub const ARCHIVED_TIP: &str = "Archived in Codex: run codex unarchive to resume it";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SessionTag {
    Open(Shape),
    Live,
    Gone,
}

impl SessionTag {
    pub fn of(open: Option<Shape>, live: bool, gone: bool) -> Option<SessionTag> {
        match (open, live, gone) {
            (Some(shape), _, _) => Some(SessionTag::Open(shape)),
            (None, true, _) => Some(SessionTag::Live),
            (None, false, true) => Some(SessionTag::Gone),
            (None, false, false) => None,
        }
    }

    pub fn color(self, t: &Tokens) -> Hsla {
        match self {
            SessionTag::Open(_) | SessionTag::Live => t.text_secondary,
            SessionTag::Gone => t.text_muted,
        }
    }

    pub fn render(self, t: &Tokens) -> Div {
        let tag = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(S6))
            .typ(Type::Small)
            .text_color(self.color(t));
        match self {
            SessionTag::Open(_) => super::controls::quiet_tag(IN_A_TAB, false, t),
            SessionTag::Live => tag.font_weight(FontWeight::MEDIUM).child("Live"),
            SessionTag::Gone => tag.child(FOLDER_GONE),
        }
    }
}

#[cfg(test)]
mod tests {
    // Not super::*: gpui_kit's glob brings in a `test` macro that shadows
    // the built-in one.
    use super::{SPIN_STEP, SessionTag, Shape, described, explained, next_step_in, since_epoch};
    use crate::app::Status;
    use crate::ui::palettes::PALETTES;
    use crate::ui::theme::derived;
    use kennel::signs::Source;

    // The spinner's timer wakes at the next step, never later than a whole
    // step and never at once, so each frame turns it by one spoke.
    #[test]
    fn the_spinner_wakes_on_its_next_step() {
        for _ in 0..50 {
            let wait = next_step_in();
            assert!(wait > std::time::Duration::ZERO && wait <= SPIN_STEP);
            let landed = since_epoch() + wait.as_millis();
            assert!(landed % SPIN_STEP.as_millis() <= 1);
        }
    }

    #[test]
    fn a_live_session_is_never_amber_in_any_theme() {
        assert_eq!(SessionTag::of(None, true, true), Some(SessionTag::Live));
        assert_eq!(
            SessionTag::of(Some(Shape::Waiting), true, false),
            Some(SessionTag::Open(Shape::Waiting))
        );
        assert_eq!(SessionTag::of(None, false, true), Some(SessionTag::Gone));
        assert_eq!(SessionTag::of(None, false, false), None);
        for palette in PALETTES {
            let t = derived(palette.id);
            assert_ne!(SessionTag::Live.color(t), t.warn_text, "{}", palette.id);
            assert_eq!(
                SessionTag::Live.color(t),
                t.text_secondary,
                "{}",
                palette.id
            );
        }
    }

    #[test]
    fn a_clean_quit_and_a_crash_say_different_words() {
        // "Finished" is an agent that ended its turn and still runs
        // (attention.rs), so a clean quit says "Exited".
        let exited = |code| Status::Exited {
            code,
            last_lines: Vec::new(),
        };
        assert_eq!(described(&exited(0), Shape::Ended), "Exited");
        assert_eq!(
            described(&exited(137), Shape::Exited),
            "Exited with code 137"
        );
        assert_eq!(
            described(&Status::Failed("no such file".into()), Shape::Exited),
            "Couldn't start"
        );
    }

    #[test]
    fn the_status_tooltip_says_where_a_status_not_reported_came_from() {
        let say = |shape: Shape, source| explained(shape.label(), shape, source, None);
        assert_eq!(
            say(Shape::Waiting, Some(Source::Bell)),
            "Waiting on you, from its bell"
        );
        assert_eq!(
            say(Shape::Waiting, Some(Source::Notice)),
            "Waiting on you, from its notification"
        );
        assert_eq!(
            say(Shape::Working, Some(Source::Output)),
            "Working, from its output"
        );
        // Reported by claude or codex, it says only what it is.
        assert_eq!(say(Shape::Working, None), "Working");
        assert_eq!(say(Shape::Running, Some(Source::Output)), "Running");
        assert_eq!(say(Shape::Sleeping, Some(Source::Bell)), "Asleep");
    }

    #[test]
    fn a_program_that_said_why_it_waits_has_its_words_in_the_tooltip() {
        use kennel::program_status::{Kind, Said};
        let said = Said {
            kind: Some(Kind::Permission),
            msg: Some("Approve edit to main.rs".into()),
        };
        let say = |shape: Shape, source, said: Option<&Said>| {
            explained(shape.label(), shape, source, said)
        };
        assert_eq!(
            say(Shape::Waiting, None, Some(&said)),
            "Waiting for permission: Approve edit to main.rs"
        );
        // Nothing else is waiting for it, and what came from a bell stays.
        assert_eq!(say(Shape::Working, None, Some(&said)), "Working");
        assert_eq!(say(Shape::Sleeping, None, Some(&said)), "Asleep");
        assert_eq!(
            say(Shape::Waiting, Some(Source::Bell), None),
            "Waiting on you, from its bell"
        );
    }
}
