// The settings field for the command a click on src/foo.rs:42 runs, and
// opening a tab's folder. Empty, it shows what kennel picked on its own.
// What you type takes effect at once and is saved once you stop typing.
// Under it, a chip for each editor kennel found fills the field in, and
// "Automatic" empties it.

use std::time::Duration;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::controls::{bare_input, chip, chip_lit, input_frame};
use super::style::px;
use super::style::{S6, S8, S12, Type, TypeExt, W_SETTING_FIELD};
use super::theme::Tokens;
use super::workspace::Workspace;
use crate::open_file;

// desktop.json is written this long after the last keystroke, not on each.
const SAVE_AFTER: Duration = Duration::from_millis(400);

pub struct EditorField {
    input: Entity<InputState>,
    // The settings sheet it was made for: each opening makes a new one, in
    // the window the sheet is in.
    opened: u64,
    _changes: Subscription,
    // Dropped, and so cancelled, by the next keystroke.
    save: Option<Task<()>>,
    // The editors found when the sheet opened, looked for once per opening,
    // off the UI thread (open_file::found_here); none until they are in.
    choices: Vec<open_file::Choice>,
    _finding: Task<()>,
}

impl Workspace {
    pub(super) fn editor_control(
        &mut self,
        window: &mut Window,
        t: &Tokens,
        cx: &mut Context<Workspace>,
    ) -> AnyElement {
        if self
            .editor_field
            .as_ref()
            .is_none_or(|f| f.opened != self.opened)
        {
            self.editor_field = Some(self.new_editor_field(window, cx));
        }
        let Some(field) = &self.editor_field else {
            return div().into_any_element();
        };
        let focused = field.input.focus_handle(cx).is_focused(window);
        // A half typed command isn't used: say so, and what is used instead.
        let broken = kennel::agents::words(self.prefs.editor.trim()).is_none();
        let current = self.prefs.editor.clone();
        let automatic = open_file::Choice {
            name: "Automatic".into(),
            command: String::new(),
        };
        let chips = std::iter::once(automatic)
            .chain(field.choices.iter().cloned())
            .enumerate()
            .map(|(i, choice)| {
                let id = ElementId::Name(format!("editor-choice-{i}").into());
                let chip = match choice.command == current {
                    true => chip_lit(id, choice.name, t),
                    false => chip(id, choice.name, None, t),
                };
                chip.on_click(cx.listener(move |this, _, window, cx| {
                    this.choose_editor(&choice.command, window, cx)
                }))
            })
            .collect::<Vec<_>>();
        div()
            .flex()
            .flex_col()
            .gap(px(S8))
            .w(px(W_SETTING_FIELD))
            .child(input_frame(t, focused).w_full().child(bare_input(
                &field.input,
                "Editor command",
                Type::Mono,
                Type::Mono.metrics().1,
            )))
            .when(broken, |el| {
                el.child(
                    div()
                        .px(px(S12))
                        .typ(Type::Small)
                        .text_color(t.warn_text)
                        .child("Unclosed quote, so not used yet"),
                )
            })
            .child(div().flex().flex_wrap().gap(px(S6)).children(chips))
            .into_any_element()
    }

    // A chip: its command in the field, used and saved at once.
    fn choose_editor(&mut self, command: &str, window: &mut Window, cx: &mut Context<Workspace>) {
        if let Some(field) = &mut self.editor_field {
            field.save = None;
            let input = field.input.clone();
            input.update(cx, |input, cx| {
                input.set_value(command.to_string(), window, cx)
            });
        }
        self.prefs.editor = command.to_string();
        self.share_editor_setting(cx);
        self.save_prefs();
        cx.notify();
    }

    fn new_editor_field(&self, window: &mut Window, cx: &mut Context<Workspace>) -> EditorField {
        let value = self.prefs.editor.clone();
        let input = cx.new(|cx| InputState::new(window, cx).default_value(value));
        let opened = self.opened;
        let finding = cx.spawn_in(window, async move |this, cx| {
            let found = cx.background_spawn(async { open_file::found_here() }).await;
            let _ = this.update_in(cx, |this, window, cx| {
                let Some(field) = this.editor_field.as_mut().filter(|f| f.opened == opened) else {
                    return;
                };
                let placeholder =
                    (found.detected).unwrap_or_else(|| "None found. Try zed {file}:{line}".into());
                (field.input).update(cx, |input, cx| {
                    input.set_placeholder(placeholder, window, cx)
                });
                field.choices = found.choices;
                cx.notify();
            });
        });
        let changes = cx.subscribe(&input, |this, input, event: &InputEvent, cx| {
            if !matches!(event, InputEvent::Change) {
                return;
            }
            this.prefs.editor = input.read(cx).value().trim().to_string();
            this.share_editor_setting(cx);
            let save = cx.spawn(async |this, cx| {
                cx.background_executor().timer(SAVE_AFTER).await;
                let _ = this.update(cx, |this, _| this.save_prefs());
            });
            if let Some(field) = &mut this.editor_field {
                field.save = Some(save);
            }
            cx.notify();
        });
        EditorField {
            input,
            opened: self.opened,
            _changes: changes,
            save: None,
            choices: Vec::new(),
            _finding: finding,
        }
    }
}
