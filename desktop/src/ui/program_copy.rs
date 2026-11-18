//! Copies a program asks for with OSC 52 (kennel::term::ProgramCopy), as
//! vim's "+y, tmux and codex send them, also from the other end of ssh.
//! They go on the clipboard while the setting is on, with a toast saying
//! which tab copied how much, so a program never fills the clipboard
//! unseen. Programs can't read the clipboard back (term.rs's Screen::new).

use gpui_kit::*;
use kennel::term::{COPY_LIMIT, ProgramCopy};

use super::timeline;
use super::workspace::Workspace;
use crate::procs;

impl Workspace {
    pub(super) fn program_copied(
        &mut self,
        id: u64,
        copy: &ProgramCopy,
        cx: &mut Context<Workspace>,
    ) {
        if !self.prefs.program_copy {
            return;
        }
        let Some(tab) = self.kennel.by_id(id) else {
            return;
        };
        // By the tab's name, since split view can show several tabs of one
        // program at once.
        let text = copied_text(&tab.name(), copy);
        if let ProgramCopy::Text(copied) = copy {
            cx.write_to_clipboard(ClipboardItem::new_string(copied.clone()));
        }
        self.toast(text, false, cx);
    }
}

// "Copied 12 bytes from api", or why nothing was.
fn copied_text(label: &str, copy: &ProgramCopy) -> String {
    match copy {
        ProgramCopy::Text(text) => {
            format!("Copied {} from {label}", timeline::bytes(text.len() as u64))
        }
        ProgramCopy::TooLarge(size) => format!(
            "{label} tried to copy {}, over the {} limit",
            procs::size(*size as u64),
            procs::size(COPY_LIMIT as u64)
        ),
    }
}

#[cfg(test)]
mod tests {
    use kennel::term::{COPY_LIMIT, ProgramCopy};

    use super::copied_text;

    #[test]
    fn the_toast_says_which_tab_copied_how_much() {
        let copy = ProgramCopy::Text("hello".into());
        assert_eq!(copied_text("api", &copy), "Copied 5 bytes from api");
        let copy = ProgramCopy::Text("x".repeat(3000));
        assert_eq!(copied_text("api", &copy), "Copied 3 KB from api");
        let copy = ProgramCopy::TooLarge(3 * COPY_LIMIT);
        assert_eq!(
            copied_text("api", &copy),
            "api tried to copy 3 MB, over the 1 MB limit"
        );
    }
}
