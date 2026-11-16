use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use kennel::paths::{folder_name, tilde};
use kennel::sessions::LIVE;
use kennel::text::fit;

use super::controls::{Kind, Size, focus_ring, key_button, key_button_with};
use super::forms::{dialog_body, dialog_footer, prose};
use super::marks::Shape;
use super::style::px;
use super::style::{R_SM, S6, Type};
use super::theme;
use super::workspace::{Overlay, Workspace};
use crate::app::{Confirm, Kennel, Tab};
use crate::keys;
use crate::platform;

pub struct ConfirmDialog {
    pub kind: Confirm,
    // Enter answers whichever button has focus, and the ring shows which.
    yes_focused: bool,
    // What closing loses, worked out once since it reads the disk.
    loses: Loss,
}

enum Loss {
    Nothing,
    Shell,
    // A custom agent keeps its sessions its own way; alt+g can't list them.
    Agent,
    Unsaved,
}

struct Wording {
    title: String,
    body: String,
    no: &'static str,
    yes: &'static str,
}

impl ConfirmDialog {
    // Focus starts on the action the user asked for, except where saying yes
    // risks their data.
    pub fn new(kind: Confirm, kennel: &Kennel) -> ConfirmDialog {
        // Closing tabs in one go starts on keeping them when an agent among
        // them is in the middle of something.
        let careful =
            matches!(&kind, Confirm::CloseTabs(ids) if busy_and_running(kennel, ids).0 > 0);
        let yes_focused = !matches!(
            kind,
            Confirm::OpenLive(_)
                | Confirm::OpenElsewhere(..)
                | Confirm::RemoveWorktree { .. }
                | Confirm::ClearCopies
                | Confirm::DeleteSet(_)
                | Confirm::LeaveAccount { .. }
                | Confirm::DeleteFolder(_)
        ) && !careful;
        let loses = match &kind {
            Confirm::Close(id) => match kennel.by_id(*id) {
                Some(tab) if tab.spec.is_shell() => Loss::Shell,
                Some(tab) if tab.spec.agent.is_some() => Loss::Agent,
                Some(tab) if !tab.saved(&kennel.roots(tab.spec.folder.as_deref())) => Loss::Unsaved,
                _ => Loss::Nothing,
            },
            _ => Loss::Nothing,
        };
        ConfirmDialog {
            kind,
            yes_focused,
            loses,
        }
    }

    pub fn focus_is_yes(&self) -> bool {
        self.yes_focused
    }

    // Left and shift-tab move the ring onto the button drawn first, right and
    // tab onto the one drawn last, whichever answer the system puts there.
    pub fn focus_first(&mut self) {
        self.yes_focused = lands_on_yes(true, platform::window::PRIMARY_FIRST);
    }

    pub fn focus_last(&mut self) {
        self.yes_focused = lands_on_yes(false, platform::window::PRIMARY_FIRST);
    }

    fn wording(&self, kennel: &Kennel) -> Wording {
        match &self.kind {
            Confirm::Close(id) => {
                let name = kennel.by_id(*id).map(|t| t.name()).unwrap_or_default();
                let body = match self.loses {
                    Loss::Nothing => reopens(),
                    Loss::Shell => "The shell and anything running in it stop.".into(),
                    Loss::Agent => {
                        "The agent stops. Its history stays wherever it keeps it.".into()
                    }
                    Loss::Unsaved => {
                        "Nothing was sent in this session yet, so there is nothing to reopen."
                            .into()
                    }
                };
                Wording {
                    title: format!("Close “{}”?", fit(&name, 30)),
                    body,
                    no: "Keep it",
                    yes: "Close tab",
                }
            }
            Confirm::CloseTabs(ids) => {
                let n = ids.iter().filter(|&&id| kennel.by_id(id).is_some()).count();
                let (busy, running) = busy_and_running(kennel, ids);
                let body = match (busy, running) {
                    (0, 1) => format!("1 of them is running and stops. {UNDO}"),
                    (0, r) => format!("{r} of them are running and stop. {UNDO}"),
                    (1, _) => format!("1 of them is working or waiting on you. {UNDO}"),
                    (b, _) => format!("{b} of them are working or waiting on you. {UNDO}"),
                };
                Wording {
                    title: format!("Close {n} tabs?"),
                    body,
                    no: "Keep them",
                    yes: "Close tabs",
                }
            }
            Confirm::Quit => {
                let n = kennel.running_count();
                let tabs = if n == 1 {
                    "1 tab is running. It stops".to_string()
                } else {
                    format!("{n} tabs are running. They stop")
                };
                Wording {
                    title: "Quit kennel?".into(),
                    body: format!("{tabs} now. Next time only the tab you were on starts again."),
                    no: "Stay",
                    yes: "Quit",
                }
            }
            Confirm::OpenLive(session) => Wording {
                title: format!("Open “{}”?", fit(&session.title, 30)),
                // A session asked for by `why --open` whose transcript
                // kennel couldn't find (doorbell::Resume::session).
                body: if session.path.as_os_str().is_empty() {
                    "kennel couldn't find this session's file to see when it was last \
                     written, so another terminal may still be writing it. Two copies \
                     writing one session can corrupt it."
                        .into()
                } else {
                    format!(
                        "This session was active in the last {} minutes, probably in another \
                         terminal. Two copies writing one session can corrupt it.",
                        LIVE.as_secs() / 60
                    )
                },
                no: "Cancel",
                yes: "Open anyway",
            },
            // Saying yes risks nothing: the original is only read.
            Confirm::ForkLive(session) => Wording {
                title: format!("Fork “{}”?", fit(&session.title, 30)),
                body: format!(
                    "This session was active in the last {} minutes, probably in another \
                     terminal. The fork starts from what it has written so far, which may \
                     stop in the middle of a turn. The original stays as it is.",
                    LIVE.as_secs() / 60
                ),
                no: "Cancel",
                yes: "Fork anyway",
            },
            Confirm::OpenElsewhere(session, holder) => Wording {
                title: format!("Open “{}”?", fit(&session.title, 30)),
                body: format!(
                    "{} Two programs on one session can corrupt it, so quit it there first.",
                    super::elsewhere::who_may_hold(holder, session, &kennel.home)
                ),
                no: "Cancel",
                yes: "Open anyway",
            },
            Confirm::RemoveWorktree { top, .. } => Wording {
                title: format!("Remove worktree “{}”?", fit(&folder_name(top), 30)),
                body: format!(
                    "Git deletes {} and everything in it, ignored files like .env and \
                     build output too. It refuses if a tracked file is changed or a file \
                     is untracked. The branch stays. Tabs in it stay, but can't start \
                     without the folder.",
                    tilde(top, &kennel.home)
                ),
                no: "Keep it",
                yes: "Remove worktree",
            },
            Confirm::ClearCopies => Wording {
                title: "Clear every copy kennel keeps?".into(),
                body: "Every tab's timeline empties, so nothing an agent did before now can \
                       be undone. Your project files stay as they are."
                    .into(),
                no: "Keep them",
                yes: "Clear copies",
            },
            Confirm::DeleteSet(name) => Wording {
                title: format!("Delete the set “{}”?", fit(name, 30)),
                body: "The new tab dialog stops offering it. Tabs and folders it opened \
                       stay, and so do their sessions."
                    .into(),
                no: "Keep it",
                yes: "Delete set",
            },
            Confirm::DeleteWorkspace(id) => {
                let (name, body) = super::workspaces::delete_words(kennel, id);
                Wording {
                    title: format!("Delete the workspace “{}”?", fit(&name, 30)),
                    body,
                    no: "Keep it",
                    yes: "Delete workspace",
                }
            }
            Confirm::MoveFolderInstead { asked, instead, to } => {
                let (title, body, yes) =
                    super::workspaces::instead_words(kennel, asked, instead, to);
                Wording {
                    title,
                    body,
                    no: "Cancel",
                    yes,
                }
            }
            Confirm::LeaveAccount { tabs, var, .. } => {
                let title = match tabs.as_slice() {
                    [one] => {
                        let name = kennel.by_id(*one).map(|t| t.name()).unwrap_or_default();
                        format!("Take “{}” out of its account?", fit(&name, 30))
                    }
                    _ => "Take these tabs out of their account?".to_string(),
                };
                Wording {
                    title,
                    body: format!(
                        "Its folder sets {var}, which says which account its session is \
                         in. Out of it, the tab would look for its session under another \
                         account and not find it. The session stays on disk, and moving \
                         the tab back finds it again."
                    ),
                    no: "Keep it",
                    yes: "Move anyway",
                }
            }
            Confirm::DeleteFolder(id) => {
                let name = kennel
                    .folder(id)
                    .map(|f| f.name.clone())
                    .unwrap_or_default();
                Wording {
                    title: format!("Delete the folder “{}”?", fit(&name, 30)),
                    body: moving_text(kennel.leaving_if_deleted(id)),
                    no: "Keep it",
                    yes: "Delete folder",
                }
            }
        }
    }
}

// What moving tabs off their sessions' account does, for a question asked
// before it happens (a deleted folder, an edited environment).
pub(super) fn moving_text(tabs: usize) -> String {
    match tabs {
        1 => "1 tab would move to another account. Its conversation stays where it is, \
              and the tab wakes into it again only once you move it back."
            .into(),
        n => format!(
            "{n} tabs would move to another account. Their conversations stay where they \
             are, and the tabs wake into them again only once you move them back."
        ),
    }
}

// Of these tabs, how many are working or waiting on you, and how many are
// running at all.
fn busy_and_running(kennel: &Kennel, ids: &[u64]) -> (usize, usize) {
    let tabs: Vec<&Tab> = ids.iter().filter_map(|&id| kennel.by_id(id)).collect();
    let busy = tabs
        .iter()
        .filter(|t| matches!(Shape::of(t), Shape::Working | Shape::Waiting))
        .count();
    (busy, tabs.iter().filter(|t| t.awake()).count())
}

// Closing several tabs leaves a toast whose undo opens them all again.
const UNDO: &str = "Undo on the toast that follows brings the tabs back.";

// What closing a tab whose session is saved leaves: the keys that bring it
// back, as many of them as have a key.
// Whether a move toward the first-drawn button lands on yes. Callers add yes
// last, and dialog_footer turns the row round where the main button comes
// first, so yes is first exactly there.
fn lands_on_yes(toward_first: bool, primary_first: bool) -> bool {
    toward_first == primary_first
}

fn reopens() -> String {
    let ways: Vec<String> = ["reopen-tab", "open-session"]
        .into_iter()
        .filter_map(keys::first)
        .collect();
    if ways.is_empty() {
        "The session stays on disk.".into()
    } else {
        format!(
            "The session stays on disk. {} reopens it.",
            ways.join(" or ")
        )
    }
}

impl Workspace {
    pub(super) fn render_confirm(
        &mut self,
        _: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> AnyElement {
        let t = theme::tokens(cx).clone();
        let Some(Overlay::Confirm(dialog)) = &self.overlay else {
            return Empty.into_any_element();
        };
        let copy = dialog.wording(&self.kennel);
        let yes_focused = dialog.yes_focused;
        // The dialog moves its own focus between the answers (yes_focused)
        // and enter answers from it, so neither button takes the keys
        // itself: two of them would show two rings and press the other.
        let no = key_button("confirm-no", copy.no, "n", Kind::Ghost, &t)
            .tab_stop(false)
            .when(!yes_focused, |el| el.child(focus_ring(R_SM, &t)))
            .on_click(cx.listener(|this, _, window, cx| this.choose(false, window, cx)));
        let yes = key_button_with(
            "confirm-yes",
            copy.yes,
            "y",
            Kind::Danger,
            Size::Lg,
            yes_focused,
            &t,
        )
        .tab_stop(false)
        .when(yes_focused, |el| el.child(focus_ring(R_SM, &t)))
        .on_click(cx.listener(|this, _, window, cx| this.choose(true, window, cx)));
        dialog_body(copy.title, None, &t)
            .child(prose(&copy.body, Type::Small, t.text_secondary, &t).mt(px(S6)))
            .child(dialog_footer().child(no).child(yes))
            .into_any_element()
    }

    fn choose(&mut self, yes: bool, window: &mut Window, cx: &mut Context<Workspace>) {
        if let Some(Overlay::Confirm(dialog)) = self.overlay.take() {
            self.answer(dialog, yes, window, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::lands_on_yes;

    #[test]
    fn arrows_follow_the_order_the_buttons_are_drawn_in() {
        // Linux and macOS draw no, yes: left is no, right is yes.
        assert!(!lands_on_yes(true, false));
        assert!(lands_on_yes(false, false));
        // Windows draws yes, no: left is yes, right is no.
        assert!(lands_on_yes(true, true));
        assert!(!lands_on_yes(false, true));
    }
}
