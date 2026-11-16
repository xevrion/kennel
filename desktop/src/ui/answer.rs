//! "Copy the last answer": the agent's latest reply, from its transcript,
//! onto the clipboard exactly as the model wrote it (facts::last_answer).
//! From the transcript, not the screen, so it is whole even when it has
//! scrolled away or the tab is asleep, and has no box drawing, wrapping or
//! gutter in it. The tab menu, the key and the picker's and the library's
//! "Copy answer" all end in `read_answer`, which reads off the UI thread.

use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

use gpui_kit::*;
use kennel::facts::{self, Answer};
use kennel::launch::{self, Roots};
use kennel::provider::Provider;
use kennel::sessions::Session;
use kennel::term::Activity;
use kennel::turn;

use super::workspace::Workspace;
use crate::actions::CopyAnswer;

// Why the tab menu's line is greyed out, and what the key says, in a tab
// whose program writes no transcript kennel reads.
pub(super) const ONLY: &str = "Only claude and codex tabs";

// Which transcript to read: a tab's, found the way resuming finds it (the
// newest after a /clear), or a session's from the picker or the library.
enum From {
    Tab(Roots, String),
    File(PathBuf),
}

impl Workspace {
    // The key: the active tab's answer. The picker and the library take it
    // first for the session their highlight is on (picker.rs, session_keys).
    pub(super) fn copy_answer(&mut self, _: &CopyAnswer, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.kennel.tab().map(|t| t.id) {
            self.copy_tab_answer(id, cx);
        }
    }

    pub(super) fn copy_tab_answer(&mut self, id: u64, cx: &mut Context<Self>) {
        let Some(tab) = self.kennel.by_id(id) else {
            return;
        };
        // Claude and codex tabs, not an agent of your own that runs either.
        if !launch::takes_task(&tab.spec) {
            self.toast(format!("{ONLY} have an answer to copy"), false, cx);
            return;
        }
        let provider = tab.spec.provider;
        let working = tab.activity == Activity::Working;
        let Some(session) = tab.spec.session.clone() else {
            self.toast(nothing(provider), false, cx);
            return;
        };
        let roots = self.kennel.roots(tab.spec.folder.as_deref());
        self.read_answer(provider, From::Tab(roots, session), working, Vec::new(), cx);
    }

    pub(super) fn copy_session_answer(&mut self, session: &Session, cx: &mut Context<Self>) {
        // Open in a tab that is at work, its last turn is still going. A tab
        // names the session it started; after a /clear it writes to a newer
        // transcript, so the tabs at work that name another one are checked
        // off the UI thread for whether this is the file they write to now.
        let mut working = false;
        let mut busy = Vec::new();
        for t in &self.kennel.tabs {
            if t.activity != Activity::Working || t.spec.provider != session.provider {
                continue;
            }
            match t.spec.session.as_deref() {
                Some(id) if id == session.id => working = true,
                Some(id) => {
                    busy.push((self.kennel.roots(t.spec.folder.as_deref()), id.to_string()))
                }
                None => {}
            }
        }
        if working {
            busy.clear();
        }
        let from = From::File(session.path.clone());
        self.read_answer(session.provider, from, working, busy, cx);
    }

    fn read_answer(
        &mut self,
        provider: Provider,
        from: From,
        working: bool,
        // Tabs at work whose transcript now may be this one: (roots, session).
        busy: Vec<(Roots, String)>,
        cx: &mut Context<Self>,
    ) {
        cx.spawn(async move |this, cx| {
            let found = cx
                .background_spawn(async move {
                    let path = match from {
                        From::Tab(roots, session) => turn::transcript(&roots, provider, &session)?,
                        From::File(path) => path,
                    };
                    let working = working
                        || busy.iter().any(|(roots, session)| {
                            turn::transcript(roots, provider, session).as_ref() == Some(&path)
                        });
                    facts::last_answer(provider, &path, &AtomicBool::new(false), working)
                })
                .await;
            let _ = this.update(cx, |this, cx| match found {
                Some(answer) => {
                    cx.write_to_clipboard(ClipboardItem::new_string(answer.text.clone()));
                    this.done(copied(provider, &answer), cx);
                }
                None => this.toast(nothing(provider), false, cx),
            });
        })
        .detach();
    }
}

// "Copied claude's last answer, 42 lines".
pub(super) fn copied(provider: Provider, answer: &Answer) -> String {
    let lines = match answer.text.lines().count() {
        1 => "1 line".to_string(),
        n => format!("{n} lines"),
    };
    let which = if answer.earlier_turn {
        "answer from the turn before this one"
    } else {
        "last answer"
    };
    format!("Copied {}'s {which}, {lines}", provider.label())
}

fn nothing(provider: Provider) -> String {
    format!("No answer from {} to copy yet", provider.label())
}

#[cfg(test)]
mod tests {
    use super::{Answer, Provider, copied, nothing};

    fn answer(text: &str, earlier_turn: bool) -> Answer {
        Answer {
            text: text.into(),
            at: None,
            earlier_turn,
        }
    }

    #[test]
    fn the_toast_says_whose_answer_and_how_long() {
        let text = (1..=42).map(|n| format!("line {n}\n")).collect::<String>();
        assert_eq!(
            copied(Provider::Claude, &answer(&text, false)),
            "Copied claude's last answer, 42 lines"
        );
        assert_eq!(
            copied(Provider::Codex, &answer("Done.", true)),
            "Copied codex's answer from the turn before this one, 1 line"
        );
        assert_eq!(nothing(Provider::Codex), "No answer from codex to copy yet");
    }
}
