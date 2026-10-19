// The settings field for the command a click on src/foo.rs:42 runs. Empty,
// it shows what kennel picked on its own. What you type takes effect at
// once and is saved once you stop typing.

use std::time::Duration;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::controls::{bare_input, input_frame};
use super::style::px;
use super::style::{S4, Type, TypeExt};
use super::theme::{Tokens, mono};
use super::workspace::Workspace;
use crate::open_file;

const FIELD_W: f32 = 300.;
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
        div()
            .flex()
            .flex_col()
            .gap(px(S4))
            .w(px(FIELD_W))
            .child(
                input_frame(t, focused)
                    .w_full()
                    .font_family(mono())
                    .child(bare_input(&field.input, 12., 16.)),
            )
            .when(broken, |el| {
                el.child(
                    div()
                        .typ(Type::Small)
                        .text_color(t.text_muted)
                        .child("Unclosed quote, so not used yet"),
                )
            })
            .into_any_element()
    }

    fn new_editor_field(&self, window: &mut Window, cx: &mut Context<Workspace>) -> EditorField {
        let placeholder =
            open_file::detected().unwrap_or_else(|| "None found. Try zed {file}:{line}".into());
        let value = self.prefs.editor.clone();
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(placeholder)
                .default_value(value)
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
        }
    }
}
