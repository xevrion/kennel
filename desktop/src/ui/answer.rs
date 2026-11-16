//! "Copy the last answer": the agent's latest reply, from its transcript,
//! onto the clipboard exactly as the model wrote it (facts::last_answer).
//! From the transcript, not the screen, so it is whole even when it has
//! scrolled away or the tab is asleep, and has no box drawing, wrapping or
//! gutter in it. The tab menu, the key and the picker's and the library's
//! "Copy answer" all end in `read_answer`, which reads off the UI thread.

use std::path::{Path, PathBuf};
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
        let working = mid_turn(tab.activity);
        let Some(session) = tab.spec.session.clone() else {
            self.toast(nothing(provider), false, cx);
            return;
        };
        let roots = self.kennel.roots(tab.spec.folder.as_deref());
        self.read_answer(provider, From::Tab(roots, session), working, Vec::new(), cx);
    }

    pub(super) fn copy_session_answer(&mut self, session: &Session, cx: &mut Context<Self>) {
        // Open in a tab that is at work, its last turn is still going. A tab
        // names the session it started, and for a while after a /clear it
        // still names the old one while it writes to a newer transcript, so
        // the file each tab at work writes to now is looked up off the UI
        // thread, rather than trusting the name.
        let busy = self
            .kennel
            .tabs
            .iter()
            .filter(|t| mid_turn(t.activity) && t.spec.provider == session.provider)
            .filter_map(|t| {
                let id = t.spec.session.clone()?;
                Some((self.kennel.roots(t.spec.folder.as_deref()), id))
            })
            .collect();
        let from = From::File(session.path.clone());
        self.read_answer(session.provider, from, false, busy, cx);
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
        // A long transcript can take a while to read; pressing again
        // meanwhile would only start the same read beside it.
        if self.reading_answer {
            return;
        }
        self.reading_answer = true;
        cx.spawn(async move |this, cx| {
            let found = cx
                .background_spawn(async move { find(provider, from, working, &busy) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.reading_answer = false;
                match found {
                    Found::Answer(answer) => {
                        cx.write_to_clipboard(ClipboardItem::new_string(answer.text.clone()));
                        this.done(copied(provider, &answer), cx);
                    }
                    Found::Nothing => this.toast(nothing(provider), false, cx),
                    Found::Gone => this.toast(GONE.into(), false, cx),
                }
            });
        })
        .detach();
    }
}

// A turn is still going while the agent works, and also while it waits for
// you to approve a tool call: its answer isn't written yet either way.
fn mid_turn(activity: Activity) -> bool {
    matches!(activity, Activity::Working | Activity::Blocked)
}

// What `read_answer` copies, read off the UI thread.
fn find(provider: Provider, from: From, working: bool, busy: &[(Roots, String)]) -> Found {
    let path = match from {
        From::Tab(roots, session) => {
            let Some(path) = turn::transcript(&roots, provider, &session) else {
                return Found::Nothing;
            };
            path
        }
        // The picker and the library list what they found when they
        // opened; it may have been deleted since.
        From::File(path) if !path.is_file() => return Found::Gone,
        From::File(path) => path,
    };
    let working = working || written_by(&path, busy, provider);
    match facts::last_answer(provider, &path, &AtomicBool::new(false), working) {
        Some(answer) => Found::Answer(answer),
        None => Found::Nothing,
    }
}

#[derive(Debug, PartialEq)]
enum Found {
    Answer(Answer),
    // No turn has answered yet, or the tab's transcript isn't written yet.
    Nothing,
    // The session's transcript was deleted after it was listed.
    Gone,
}

const GONE: &str = "That session's transcript isn't there any more";

// Whether one of the tabs at work writes to `path` now: the newest
// transcript its session leads to after a /clear, as resuming finds it.
fn written_by(path: &Path, busy: &[(Roots, String)], provider: Provider) -> bool {
    busy.iter()
        .any(|(roots, session)| turn::transcript(roots, provider, session).as_deref() == Some(path))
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
    use std::fs;

    use kennel::launch::Roots;

    use kennel::term::Activity;

    use super::{Answer, Found, From, Provider, copied, find, mid_turn, nothing, written_by};

    fn answer(text: &str, earlier_turn: bool) -> Answer {
        Answer {
            text: text.into(),
            at: None,
            earlier_turn,
        }
    }

    #[test]
    fn a_tab_waiting_for_your_approval_is_still_in_its_turn() {
        assert!(mid_turn(Activity::Working));
        assert!(mid_turn(Activity::Blocked));
        assert!(!mid_turn(Activity::Idle));
    }

    #[test]
    fn a_session_listed_and_then_deleted_says_it_is_gone() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("gone.jsonl");
        let found = find(Provider::Claude, From::File(path), false, &[]);
        assert_eq!(found, Found::Gone);
    }

    #[test]
    fn a_session_a_tab_at_work_writes_gives_the_turn_before() {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().join(".claude/projects/-home-me-proj");
        fs::create_dir_all(&dir).unwrap();
        let id = "0b5a8a5e-1c2d-4e3f-8a9b-0c1d2e3f4a5b";
        let path = dir.join(format!("{id}.jsonl"));
        let user = |text: &str| {
            format!(r#"{{"type":"user","sessionId":"{id}","message":{{"content":"{text}"}}}}"#)
        };
        let said = |text: &str| {
            format!(
                r#"{{"type":"assistant","sessionId":"{id}","message":{{"content":[{{"type":"text","text":"{text}"}}]}}}}"#
            )
        };
        let lines = [
            user("first"),
            said("First answer."),
            user("second"),
            said("Looking."),
        ];
        fs::write(&path, lines.join("\n") + "\n").unwrap();
        let file = || From::File(path.clone());
        // No tab at work on it: the narration is the last answer.
        let Found::Answer(a) = find(Provider::Claude, file(), false, &[]) else {
            panic!("no answer");
        };
        assert_eq!((a.text.as_str(), a.earlier_turn), ("Looking.", false));
        // A tab at work writes it: the turn before's answer.
        let busy = vec![(Roots::home(home.path()), id.to_string())];
        let Found::Answer(a) = find(Provider::Claude, file(), false, &busy) else {
            panic!("no answer");
        };
        assert_eq!((a.text.as_str(), a.earlier_turn), ("First answer.", true));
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

    #[test]
    fn a_session_counts_as_still_going_only_in_the_file_a_tab_at_work_writes_now() {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().join(".claude/projects/-home-me-proj");
        fs::create_dir_all(&dir).unwrap();
        let old = "0b5a8a5e-1c2d-4e3f-8a9b-0c1d2e3f4a5b";
        let new = "7d1e2f3a-4b5c-4d6e-9f0a-1b2c3d4e5f6a";
        let other = "c3d4e5f6-a7b8-4c9d-8e0f-1a2b3c4d5e6f";
        let user = |id: &str| {
            format!(
                r#"{{"type":"user","sessionId":"{id}","message":{{"role":"user","content":"hi"}}}}"#
            )
        };
        // The tab ran /clear: its old transcript says where it went on.
        let cont = format!(
            r#"{{"type":"continued-in","sessionId":"{old}","continuedInSessionId":"{new}"}}"#
        );
        fs::write(
            dir.join(format!("{old}.jsonl")),
            format!("{}\n{cont}\n", user(old)),
        )
        .unwrap();
        fs::write(dir.join(format!("{new}.jsonl")), user(new) + "\n").unwrap();
        fs::write(dir.join(format!("{other}.jsonl")), user(other) + "\n").unwrap();
        let roots = Roots::home(home.path());
        let path = |id: &str| dir.join(format!("{id}.jsonl"));
        // The tab at work still names the old session.
        let busy = vec![(roots.clone(), old.to_string())];
        assert!(!written_by(&path(old), &busy, Provider::Claude));
        assert!(written_by(&path(new), &busy, Provider::Claude));
        assert!(!written_by(&path(other), &busy, Provider::Claude));
        // A tab that never ran /clear writes the file it names.
        let busy = vec![(roots, other.to_string())];
        assert!(written_by(&path(other), &busy, Provider::Claude));
        assert!(!written_by(&path(other), &[], Provider::Claude));
    }
}
