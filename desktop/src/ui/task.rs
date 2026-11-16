use gpui_kit::component::input::InputState;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use kennel::agents::Program;
use kennel::launch::{self, Launch};
use kennel::provider::Provider;

use super::controls::{action_hint, bare_input, input_frame};
use super::forms::field_label;
use super::new_tab::NewTab;
use super::style::px;
use super::style::{H_KEYCAP, S6, S16, Type, TypeExt};
use super::theme::Tokens;
use super::workspace::{Overlay, Workspace};
use crate::actions::FocusTask;
use crate::platform::process;

// "Start a tab with a task": the new tab dialog's task field. A new claude
// or codex session gets it as its first prompt (launch::add_task); the CLI
// runs as usual and resumes as usual later, without it.

pub fn input(window: &mut Window, cx: &mut App) -> Entity<InputState> {
    cx.new(|cx| InputState::new(window, cx).placeholder("First message, like fix the failing test"))
}

// Whether the program the dialog has picked takes a task.
fn takes_task(program: &Program) -> bool {
    matches!(
        program,
        Program::Builtin(Provider::Claude | Provider::Codex)
    )
}

impl NewTab {
    // The task to start on, if the program takes one and one is typed.
    // Handing a session on, it is the brief (ui/hand_off.rs).
    pub fn task_text(&self, cx: &App) -> Option<String> {
        let text = match &self.handoff {
            Some(handoff) => handoff.brief.read(cx).value().trim().to_string(),
            None => self.task.read(cx).value().trim().to_string(),
        };
        (takes_task(&self.program) && !text.is_empty()).then_some(text)
    }

    // Tab leaves the task field for the folder field.
    pub(super) fn leave_task(&self, window: &mut Window, cx: &mut App) -> bool {
        if self.handoff.is_some() || !self.task.focus_handle(cx).is_focused(window) {
            return false;
        }
        let focus = self.input.focus_handle(cx);
        window.focus(&focus, cx);
        true
    }
}

impl Workspace {
    // The task the dialog left for the tab it is starting goes on that
    // tab's command line, if it is a new claude or codex session. Taken
    // either way, so it never reaches another tab. Resuming never gets one.
    // When cmd would have cut it up on its way to an npm install of the CLI
    // on Windows (launch::add_task_or_hold), it is queued instead and typed
    // in once the agent first says it is free; returns what to say then.
    pub(super) fn take_task(
        &mut self,
        index: usize,
        fresh: bool,
        launch: &mut Launch,
    ) -> Option<String> {
        let task = self.next_task.take()?;
        let tab = &self.kennel.tabs[index];
        if !fresh || !launch::takes_task(&tab.spec) {
            return None;
        }
        let (id, label) = (tab.id, tab.spec.label().to_string());
        let program = process::program_path(&launch.program, &launch.env);
        let held = launch::add_task_or_hold(launch, program.as_deref(), &task)?;
        self.prompts.queue.set_starting(id, &held);
        Some(format!(
            "{label} starts without the task on its command line, where Windows could change a quote, a line break or one of % & | < > ^ ( ). kennel types it in once {label} is ready."
        ))
    }

    // alt+t in the new tab dialog.
    pub(super) fn focus_task(
        &mut self,
        _: &FocusTask,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        if let Some(Overlay::NewTab(dialog)) = &self.overlay
            && takes_task(&dialog.program)
        {
            match &dialog.handoff {
                Some(handoff) => handoff
                    .brief
                    .update(cx, |input, cx| input.focus(window, cx)),
                None => dialog.task.update(cx, |input, cx| input.focus(window, cx)),
            }
        }
    }
}

// The field under "run". For a shell or another agent it stays in its place,
// so the dialog keeps its height, but greyed out and saying why.
pub(super) fn section(
    dialog: &NewTab,
    t: &Tokens,
    window: &Window,
    cx: &mut Context<Workspace>,
) -> Div {
    if let Some(handoff) = &dialog.handoff {
        return super::hand_off::brief_section(handoff, takes_task(&dialog.program), t, window, cx);
    }
    let usable = takes_task(&dialog.program);
    let focused = usable && dialog.task.focus_handle(cx).is_focused(window);
    let aside = if usable {
        action_hint("focus-task", "Jump here", t).unwrap_or_else(div)
    } else {
        div()
            .typ(Type::Small)
            .text_color(t.text_muted)
            .child("Claude and Codex only")
    };
    let field = input_frame(t, focused)
        .when(!usable, |el| el.opacity(0.5))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(bare_input(&dialog.task, 13., 30.).disabled(!usable)),
        );
    // Greyed like the field, while the reason beside it stays readable.
    let label = field_label("Task, optional", t)
        .mb_0()
        .when(!usable, |el| el.opacity(0.5));
    // As tall as the keycap either way, so the dialog keeps its height as
    // the program changes.
    let row = div()
        .flex()
        .items_end()
        .justify_between()
        .min_h(px(H_KEYCAP))
        .mb(px(S6))
        .child(label)
        .child(aside);
    div().flex().flex_col().mt(px(S16)).child(row).child(field)
}
