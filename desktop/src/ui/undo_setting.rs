// The settings for undo that aren't a switch: the list of what the copies
// leave out, typed like a .gitignore's lines with commas between, and the
// button that clears every copy, with what they take on disk. Typing takes
// effect at once and is saved once you stop.

use std::time::Duration;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::*;

use super::controls::{Kind, Size, bare_input, button_off, button_sized, input_frame};
use super::style::px;
use super::theme::{Tokens, mono};
use super::timeline::bytes;
use super::workspace::Workspace;
use crate::app::Confirm;

const FIELD_W: f32 = 300.;
// desktop.json is written this long after the last keystroke, not on each.
const SAVE_AFTER: Duration = Duration::from_millis(400);

pub struct ExcludeField {
    input: Entity<InputState>,
    // The settings sheet it was made for, as with the editor field.
    opened: u64,
    _changes: Subscription,
    save: Option<Task<()>>,
}

// What the copies take on disk, as far as the settings know.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CopiesSize {
    #[default]
    Unknown,
    Counting,
    Counted(u64),
    // Being deleted: the button says so and can't start another.
    Clearing,
}

// The clear button's words, and whether it can be pressed.
fn clear_button(size: CopiesSize) -> (String, bool) {
    match size {
        CopiesSize::Counted(0) => ("Nothing to clear".to_string(), false),
        CopiesSize::Counted(size) => (format!("Clear {}", bytes(size)), true),
        CopiesSize::Clearing => ("Clearing…".to_string(), false),
        CopiesSize::Unknown | CopiesSize::Counting => ("Clear copies".to_string(), true),
    }
}

// "node_modules/, *.log" as its patterns.
pub fn patterns(text: &str) -> Vec<String> {
    text.split([',', '\n'])
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .map(String::from)
        .collect()
}

impl Workspace {
    pub(super) fn exclude_control(
        &mut self,
        window: &mut Window,
        t: &Tokens,
        cx: &mut Context<Workspace>,
    ) -> AnyElement {
        if self
            .exclude_field
            .as_ref()
            .is_none_or(|f| f.opened != self.opened)
        {
            self.exclude_field = Some(self.new_exclude_field(window, cx));
        }
        let Some(field) = &self.exclude_field else {
            return div().into_any_element();
        };
        let focused = field.input.focus_handle(cx).is_focused(window);
        div()
            .w(px(FIELD_W))
            .child(
                input_frame(t, focused)
                    .w_full()
                    .font_family(mono())
                    .child(bare_input(
                        &field.input,
                        "Folders undo leaves out",
                        12.,
                        16.,
                    )),
            )
            .into_any_element()
    }

    fn new_exclude_field(&self, window: &mut Window, cx: &mut Context<Workspace>) -> ExcludeField {
        let value = self.prefs.undo_exclude.join(", ");
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("node_modules/, *.log")
                .default_value(value)
        });
        let changes = cx.subscribe(&input, |this, input, event: &InputEvent, cx| {
            if !matches!(event, InputEvent::Change) {
                return;
            }
            this.prefs.undo_exclude = patterns(&input.read(cx).value());
            let save = cx.spawn(async |this, cx| {
                cx.background_executor().timer(SAVE_AFTER).await;
                let _ = this.update(cx, |this, _| this.save_prefs());
            });
            if let Some(field) = &mut this.exclude_field {
                field.save = Some(save);
            }
            cx.notify();
        });
        ExcludeField {
            input,
            opened: self.opened,
            _changes: changes,
            save: None,
        }
    }

    // "Clear 120 MB", once counted; the count runs off the UI thread the
    // first time the settings show it.
    pub(super) fn clear_copies_control(
        &mut self,
        t: &Tokens,
        cx: &mut Context<Workspace>,
    ) -> AnyElement {
        if self.undo_size == CopiesSize::Unknown {
            self.count_copies(cx);
        }
        let (label, enabled) = clear_button(self.undo_size);
        if !enabled {
            return button_off("clear-copies", &label, Kind::Secondary, Size::Md, t)
                .into_any_element();
        }
        button_sized("clear-copies", &label, Kind::Secondary, Size::Md, t)
            .on_click(
                cx.listener(|this, _, window, cx| this.confirm(Confirm::ClearCopies, window, cx)),
            )
            .into_any_element()
    }

    fn count_copies(&mut self, cx: &mut Context<Workspace>) {
        self.undo_size = CopiesSize::Counting;
        let state = self.kennel.state_dir().to_path_buf();
        cx.spawn(async move |this, cx| {
            let bytes = cx
                .background_spawn(async move { kennel::snapshots::total_size(&state) })
                .await;
            let _ = this.update(cx, |this, cx| {
                // A clear that started meanwhile says so until it is done.
                if this.undo_size == CopiesSize::Counting {
                    this.undo_size = CopiesSize::Counted(bytes);
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn clear_copies(&mut self, cx: &mut Context<Workspace>) {
        if self.undo_size == CopiesSize::Clearing {
            return;
        }
        self.undo_size = CopiesSize::Clearing;
        cx.notify();
        let state = self.kennel.state_dir().to_path_buf();
        cx.spawn(async move |this, cx| {
            let cleared = cx
                .background_spawn(async move { kennel::snapshots::clear_all(&state) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.undo_size = CopiesSize::Unknown;
                match cleared {
                    Ok(()) => this.done("Cleared kennel's copies".into(), cx),
                    Err(err) => this.toast(format!("Couldn't clear the copies: {err}"), true, cx),
                }
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::{CopiesSize, clear_button, patterns};

    // While the copies are being deleted the button says so and can't
    // start a second clear.
    #[test]
    fn the_clear_button_waits_while_it_clears() {
        assert_eq!(
            clear_button(CopiesSize::Clearing),
            ("Clearing…".to_string(), false)
        );
        assert!(!clear_button(CopiesSize::Counted(0)).1);
        assert!(clear_button(CopiesSize::Counted(2048)).1);
        assert!(clear_button(CopiesSize::Unknown).1);
    }

    #[test]
    fn commas_and_lines_part_the_patterns() {
        assert_eq!(
            patterns(" node_modules/, *.log ,\n\ndist ,"),
            ["node_modules/", "*.log", "dist"]
        );
        assert!(patterns(" , ").is_empty());
    }
}
