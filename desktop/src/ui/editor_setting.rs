// The settings field for the command a click on src/foo.rs:42 runs. Empty,
// it shows what kennel picked on its own; anything typed is saved as you go.

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::*;

use super::controls::{bare_input, input_frame};
use super::theme::{MONO, Tokens};
use super::workspace::Workspace;
use crate::open_file;

const FIELD_W: f32 = 300.;

pub struct EditorField {
    input: Entity<InputState>,
    // The settings sheet it was made for: each opening makes a new one, in
    // the window the sheet is in.
    opened: u64,
    _changes: Subscription,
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
        input_frame(t, focused)
            .w(px(FIELD_W))
            .font_family(MONO)
            .child(bare_input(&field.input, 12., 16.))
            .into_any_element()
    }

    fn new_editor_field(&self, window: &mut Window, cx: &mut Context<Workspace>) -> EditorField {
        let placeholder =
            open_file::detected().unwrap_or_else(|| "your desktop's default app".into());
        let value = self.prefs.editor.clone();
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(placeholder)
                .default_value(value)
        });
        let changes = cx.subscribe(&input, |this, input, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.prefs.editor = input.read(cx).value().trim().to_string();
                this.save_prefs();
                this.share_editor_setting(cx);
            }
        });
        EditorField {
            input,
            opened: self.opened,
            _changes: changes,
        }
    }
}
