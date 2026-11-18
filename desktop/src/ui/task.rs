use std::path::Path;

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
use crate::app::Starting;
use crate::platform::process;
use crate::queue::Queue;

// "Start a tab with a task": the new tab dialog's task field. A new claude
// or codex session gets it as its first prompt (launch::add_task); the CLI
// runs as usual and resumes as usual later, without it.

pub fn input(window: &mut Window, cx: &mut App) -> Entity<InputState> {
    cx.new(|cx| InputState::new(window, cx).placeholder("First message, like fix the failing test"))
}

// The task goes on the command line of `launch`, whose program was found
// at `program`, unless cmd would change it there (launch::add_task_or_hold).
// Then it is held in `queue` for the tab, by its id and label, until its
// agent first says it is free, and what to tell you comes back. Dropping
// it instead would lose the brief a hand-off starts on.
fn place_task(
    queue: &mut Queue,
    (id, label): (u64, &str),
    launch: &mut Launch,
    program: Option<&Path>,
    task: &str,
) -> Option<String> {
    let held = launch::add_task_or_hold(launch, program, task)?;
    queue.set_starting(id, &held);
    Some(format!(
        "{label} starts without the task on its command line, where Windows could change a quote, a line break or one of % & | < > ^ ( ). kennel types it in once {label} is ready."
    ))
}

// Whether tab goes from the task field to the folder field, given whether
// the brief has the keys when handing a session on (None otherwise) and
// whether the task field has them. Handing on, the brief is the task field.
// Left to the folder field, tab there would list the recent folders, every
// one another project, and enter in the brief would start the tab in the
// first (submit_new_tab).
fn tab_leaves(brief: Option<bool>, task: bool) -> bool {
    brief.unwrap_or(task)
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
        let brief = self
            .handoff
            .as_ref()
            .map(|handoff| handoff.brief.focus_handle(cx).is_focused(window));
        if !tab_leaves(brief, self.task.focus_handle(cx).is_focused(window)) {
            return false;
        }
        let focus = self.input.focus_handle(cx);
        window.focus(&focus, cx);
        true
    }
}

impl Workspace {
    // The task a starting tab was given (Kennel::starting: the dialog's,
    // or the one a new session kept while it waited) goes on that tab's
    // command line, if it is a new claude or codex session. Resuming never
    // gets one. When cmd would have cut it up on its way to an npm install
    // of the CLI on Windows (launch::add_task_or_hold), it is queued instead
    // and typed in once the agent first says it is free, and a toast says
    // so. What `starting` keeps after is the task the new session got
    // either way, which the tab keeps while it never ran.
    pub(super) fn take_task(
        &mut self,
        index: usize,
        starting: &mut Starting,
        cx: &mut Context<Workspace>,
    ) {
        let Some(task) = starting.task.take() else {
            return;
        };
        let tab = &self.kennel.tabs[index];
        if !starting.fresh || !launch::takes_task(&tab.spec) {
            return;
        }
        let (id, label) = (tab.id, tab.spec.label().to_string());
        let launch = &mut starting.launch;
        let program = process::program_path(&launch.program, &launch.env);
        let held = place_task(
            &mut self.prompts.queue,
            (id, &label),
            launch,
            program.as_deref(),
            &task,
        );
        if let Some(held) = held {
            self.toast(held, false, cx);
        }
        starting.task = Some(task);
    }

    // alt+t in the new tab dialog.
    pub(super) fn focus_task(
        &mut self,
        _: &FocusTask,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        if let Some(Overlay::NewTab(dialog)) = &self.overlay
            && (takes_task(&dialog.program) || dialog.race.is_some())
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
    // Every lane of a race is claude or codex, and the task is what they race on.
    let racing = dialog.race.is_some();
    let usable = takes_task(&dialog.program) || racing;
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
    let label = field_label(if racing { "Task" } else { "Task, optional" }, t)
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

#[cfg(test)]
mod tests {
    // Not super::*: gpui's own test attribute would come with it.
    use super::{place_task, tab_leaves};
    use crate::queue::Queue;
    use kennel::launch::Launch;
    use kennel::term::Activity;
    use std::path::{Path, PathBuf};

    #[test]
    fn tab_in_the_brief_goes_to_the_folder_field_and_never_lists_other_folders() {
        // Handing a session on, the brief is the field tab leaves.
        assert!(tab_leaves(Some(true), false));
        assert!(!tab_leaves(Some(false), false));
        // Otherwise the task field is.
        assert!(tab_leaves(None, true));
        assert!(!tab_leaves(None, false));
    }

    fn launch(program: &str) -> Launch {
        Launch {
            program: program.into(),
            args: vec!["--flag".into()],
            cwd: PathBuf::from("/w/app"),
            env: Vec::new(),
        }
    }

    const BRIEF: &str = "Go on with a task.\nAsked first: fix \"login\" & signup";

    #[test]
    fn a_task_cmd_would_change_is_held_for_the_tab_and_typed_in_when_its_agent_is_free() {
        let mut queue = Queue::default();
        let mut l = launch("claude");
        let program = Path::new("C:/npm/claude.cmd");
        let said = place_task(&mut queue, (7, "claude"), &mut l, Some(program), BRIEF);
        assert!(said.is_some_and(|s| s.contains("kennel types it in once claude is ready")));
        assert_eq!(l.args, ["--flag"], "nothing went on the command line");
        assert_eq!(queue.queued(7), Some(BRIEF));
        assert_eq!(queue.queued(8), None);
        // Its agent's first report, idle, makes it due.
        assert!(queue.ready(7, Activity::Idle));
        assert_eq!(queue.take(7).as_deref(), Some(BRIEF));
    }

    #[test]
    fn a_task_cmd_leaves_alone_goes_on_the_command_line_and_nothing_is_held() {
        let mut queue = Queue::default();
        for program in [Path::new("/usr/bin/claude"), Path::new("C:/bin/claude.exe")] {
            let mut l = launch("claude");
            let said = place_task(&mut queue, (7, "claude"), &mut l, Some(program), BRIEF);
            assert_eq!(said, None);
            assert_eq!(l.args.last().map(String::as_str), Some(BRIEF));
            assert_eq!(queue.queued(7), None);
            assert!(!queue.ready(7, Activity::Idle));
        }
    }
}
