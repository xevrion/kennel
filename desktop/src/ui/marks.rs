use std::sync::OnceLock;
use std::time::{Duration, Instant};

use gpui_kit::assets::IconNamed;
use gpui_kit::component::IconName;
use gpui_kit::*;
use kennel::agents::{self, Agent, Program};
use kennel::provider::Provider;
use kennel::state::TabSpec;
use kennel::term::Activity;

use super::controls::icon;
use super::theme::Tokens;
use crate::app::{Status, Tab};
use crate::assets;

// What a tab is doing, as one shape per meaning: color never carries a state
// on its own.
#[derive(Clone, Copy, PartialEq, Eq)]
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
            Status::Running(run) if !run.started => Shape::Starting,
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

    // A failed start draws the exited cross, but says what happened.
    pub fn describe(tab: &Tab) -> &'static str {
        match tab.status {
            Status::Failed(_) => "couldn't start",
            _ => Shape::of(tab).label(),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Shape::Starting => "starting",
            Shape::Running => "running",
            Shape::Working => "working",
            Shape::Waiting => "waiting on you",
            Shape::Sleeping => "asleep",
            Shape::Ended | Shape::Exited => "exited",
        }
    }

    pub fn spins(self) -> bool {
        matches!(self, Shape::Starting | Shape::Working)
    }
}

// An 8 px box, so rows line up whatever the shape.
pub fn status(shape: Shape, t: &Tokens) -> AnyElement {
    let shape = match shape {
        Shape::Starting => spinner(t.text_muted).into_any_element(),
        Shape::Working => spinner(t.ok).into_any_element(),
        Shape::Running => dot(t.ok).into_any_element(),
        Shape::Waiting => dot(t.warn).into_any_element(),
        Shape::Sleeping => div()
            .size(px(8.))
            .rounded_full()
            .border(px(1.5))
            .border_color(t.text_muted)
            .into_any_element(),
        Shape::Ended => icon(assets::CROSS, 8., t.text_muted).into_any_element(),
        Shape::Exited => icon(assets::CROSS, 8., t.danger).into_any_element(),
    };
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(8.))
        .child(shape)
        .into_any_element()
}

fn dot(color: Hsla) -> Div {
    div().size(px(8.)).rounded_full().bg(color)
}

// A 270 degree arc turning once every 900 ms, in 12 steps. A smooth one
// would redraw the whole window at the display's rate for as long as an agent
// works; stepped, the workspace redraws every SPIN_STEP (see sync_spin).
pub const SPIN_STEP: Duration = Duration::from_millis(75);
const SPIN_STEPS: u128 = 12;

pub fn spinner(color: Hsla) -> Svg {
    static EPOCH: OnceLock<Instant> = OnceLock::new();
    let elapsed = EPOCH.get_or_init(Instant::now).elapsed().as_millis();
    let step = elapsed / SPIN_STEP.as_millis() % SPIN_STEPS;
    let turn = Transformation::rotate(percentage(step as f32 / SPIN_STEPS as f32));
    icon(assets::SPINNER, 10., color).with_transformation(turn)
}

pub fn provider(provider: Provider, color: Hsla) -> Svg {
    let path = match provider {
        Provider::Claude => assets::CLAUDE,
        Provider::Codex => assets::CODEX,
        Provider::Shell => assets::SHELL,
    };
    icon(path, 14., color)
}

// What runs in a tab, or would in a new one, in a 14 px box like the
// provider marks. An agent that is gone from agents.json draws the default.
pub fn program(program: &Program, agents: &[Agent], color: Hsla) -> Div {
    let mark = match program {
        Program::Builtin(p) => provider(*p, color).into_any_element(),
        Program::Agent(name) => agent(agents::find(agents, name), color),
    };
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(14.))
        .child(mark)
}

pub fn tab(spec: &TabSpec, agents: &[Agent], color: Hsla) -> Div {
    let chosen = match &spec.agent {
        Some(name) => Program::Agent(name.clone()),
        None => Program::Builtin(spec.provider),
    };
    program(&chosen, agents, color)
}

// One of a few icons by name, or the agent's own glyph drawn as text.
fn agent(agent: Option<&Agent>, color: Hsla) -> AnyElement {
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
                .text_size(px(12.))
                .line_height(px(14.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(color)
                .child(glyph.to_string())
                .into_any_element();
        }
    };
    icon(path.path(), 14., color).into_any_element()
}
