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
use kennel::sessions::{self, Session};
use kennel::state::TabSpec;
use kennel::term::Activity;
use kennel::turn;

use super::workspace::Workspace;
use crate::actions::CopyAnswer;
use crate::app::Tab;

// Why the tab menu's line is greyed out, and what the key says, in a tab
// whose program writes no transcript kennel reads.
pub(super) const ONLY: &str = "Only claude and codex tabs";

// Which transcript to read: a tab's, found the way resuming finds it (the
// newest after a /clear), with whether its turn is still going, or a
// session's from the picker or the library.
enum From {
    Tab(Roots, String, bool),
    File(PathBuf),
}

// A tab that may write the session asked for: its account, the session it
// names, and whether its own turn is going now.
struct Writer {
    roots: Roots,
    session: String,
    working: bool,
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
        let working = mid_turn(own_turn(tab, cx));
        let Some(session) = tab.spec.session.clone() else {
            self.toast(nothing(provider), false, cx);
            return;
        };
        let roots = self.kennel.roots(tab.spec.folder.as_deref());
        let from = From::Tab(roots, session, working);
        self.read_answer(provider, from, Vec::new(), cx);
    }

    pub(super) fn copy_session_answer(&mut self, session: &Session, cx: &mut Context<Self>) {
        // A tab names the session it started, and for a while after a
        // /clear it still names the old one while it writes to a newer
        // transcript, so which tab writes this one is looked up off the UI
        // thread, rather than trusting the name.
        let tabs = self.kennel.tabs.iter().map(|t| (&t.spec, own_turn(t, cx)));
        let writers = writers(tabs, session.provider, |spec| {
            self.kennel.roots(spec.folder.as_deref())
        });
        let from = From::File(session.path.clone());
        self.read_answer(session.provider, from, writers, cx);
    }

    fn read_answer(
        &mut self,
        provider: Provider,
        from: From,
        writers: Vec<Writer>,
        cx: &mut Context<Self>,
    ) {
        // A long transcript can take a while to read. Only the latest
        // press's answer is copied: one pressed in another tab meanwhile
        // must not be overwritten by the first tab's.
        self.answer_press += 1;
        let press = self.answer_press;
        cx.spawn(async move |this, cx| {
            let found = cx
                .background_spawn(async move { find(provider, from, &writers) })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.answer_press != press {
                    return;
                }
                match found {
                    Found::Answer { answer, elsewhere } => {
                        cx.write_to_clipboard(ClipboardItem::new_string(answer.text.clone()));
                        this.done(copied(provider, &answer, elsewhere), cx);
                    }
                    Found::Nothing => this.toast(nothing(provider), false, cx),
                    Found::Gone => this.toast(GONE.into(), false, cx),
                }
            });
        })
        .detach();
    }
}

// What the program's own turn is doing. Its background agents can work or
// ask after its answer is written, which keeps the tab at work but leaves
// that answer the last one. A tab that isn't running has only its status.
fn own_turn(tab: &Tab, cx: &App) -> Activity {
    tab.view()
        .map_or(tab.activity, |view| view.read(cx).own_turn())
}

// A turn is still going while the agent works, and also while it waits for
// you to approve a tool call: its answer isn't written yet either way.
fn mid_turn(activity: Activity) -> bool {
    matches!(activity, Activity::Working | Activity::Blocked)
}

// The tabs of `provider` that name a session, with their own turn's
// activity, as `find` looks among them for the one writing a session.
fn writers<'a>(
    tabs: impl Iterator<Item = (&'a TabSpec, Activity)>,
    provider: Provider,
    roots: impl Fn(&TabSpec) -> Roots,
) -> Vec<Writer> {
    tabs.filter(|(spec, _)| spec.provider == provider)
        .filter_map(|(spec, own)| {
            Some(Writer {
                roots: roots(spec),
                session: spec.session.clone()?,
                working: mid_turn(own),
            })
        })
        .collect()
}

// What `read_answer` copies, read off the UI thread.
fn find(provider: Provider, from: From, writers: &[Writer]) -> Found {
    let (path, working, elsewhere) = match from {
        From::Tab(roots, session, working) => {
            let Some(path) = turn::transcript(&roots, provider, &session) else {
                return Found::Nothing;
            };
            (path, working, false)
        }
        // The picker and the library list what they found when they
        // opened; it may have been deleted since.
        From::File(path) if !path.is_file() => return Found::Gone,
        From::File(path) => match writing(&path, writers, provider) {
            Some(working) => (path, working, false),
            // No tab writes it, yet something did a moment ago: another
            // terminal, as forking asks about (sessions::LIVE).
            None => {
                let elsewhere = written_lately(&path);
                (path, false, elsewhere)
            }
        },
    };
    match facts::last_answer(provider, &path, &AtomicBool::new(false), working) {
        Some(answer) => Found::Answer { answer, elsewhere },
        None => Found::Nothing,
    }
}

#[derive(Debug, PartialEq)]
enum Found {
    // `elsewhere`: no tab writes the session, but something wrote it a
    // moment ago, so its turn may still be going.
    Answer { answer: Answer, elsewhere: bool },
    // No turn has answered yet, or the tab's transcript isn't written yet.
    Nothing,
    // The session's transcript was deleted after it was listed.
    Gone,
}

const GONE: &str = "That session's transcript isn't there any more";

// Whether one of the tabs writes to `path` now, as the newest transcript
// its session leads to after a /clear, as resuming finds it, and if so
// whether one that does is at work. None when no tab writes it.
fn writing(path: &Path, writers: &[Writer], provider: Provider) -> Option<bool> {
    let mut mine = writers
        .iter()
        .filter(|w| turn::transcript(&w.roots, provider, &w.session).as_deref() == Some(path));
    let first = mine.next()?;
    Some(first.working || mine.any(|w| w.working))
}

fn written_lately(path: &Path) -> bool {
    std::fs::metadata(path)
        .and_then(|meta| meta.modified())
        .is_ok_and(sessions::live)
}

// "Copied claude's last answer, 42 lines".
pub(super) fn copied(provider: Provider, answer: &Answer, elsewhere: bool) -> String {
    let lines = match answer.text.lines().count() {
        1 => "1 line".to_string(),
        n => format!("{n} lines"),
    };
    let which = if answer.earlier_turn {
        "answer from the turn before this one"
    } else {
        "last answer"
    };
    let copied = format!("Copied {}'s {which}, {lines}", provider.label());
    if elsewhere {
        format!("{copied}. Another terminal may still be writing that session")
    } else {
        copied
    }
}

fn nothing(provider: Provider) -> String {
    format!("No answer from {} to copy yet", provider.label())
}

#[cfg(test)]
mod tests {
    use std::fs::{self, File};
    use std::path::Path;
    use std::time::{Duration, SystemTime};

    use kennel::launch::Roots;
    use kennel::state::TabSpec;
    use kennel::term::Activity;

    use super::{
        Answer, Found, From, Provider, Writer, copied, find, mid_turn, nothing, writers, writing,
    };

    fn answer(text: &str, earlier_turn: bool) -> Answer {
        Answer {
            text: text.into(),
            at: None,
            earlier_turn,
        }
    }

    fn spec(provider: Provider, session: Option<&str>) -> TabSpec {
        TabSpec {
            name: None,
            cwd: "/".into(),
            provider,
            session: session.map(str::to_string),
            folder: None,
            above: None,
            agent: None,
            note: None,
            pinned: false,
            screen: None,
            brake: None,
            forked_from: None,
        }
    }

    // A claude transcript in a fake home: a finished turn, then one whose
    // narration came last. Returns its path.
    fn transcript(home: &Path, id: &str) -> std::path::PathBuf {
        let dir = home.join(".claude/projects/-home-me-proj");
        fs::create_dir_all(&dir).unwrap();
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
        path
    }

    fn found(found: Found) -> (String, bool, bool) {
        let Found::Answer { answer, elsewhere } = found else {
            panic!("no answer: {found:?}");
        };
        (answer.text, answer.earlier_turn, elsewhere)
    }

    fn age(path: &Path, secs: u64) {
        let at = SystemTime::now() - Duration::from_secs(secs);
        File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(at)
            .unwrap();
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
        assert_eq!(find(Provider::Claude, From::File(path), &[]), Found::Gone);
    }

    #[test]
    fn a_tab_in_its_turn_gives_the_turn_before() {
        let home = tempfile::tempdir().unwrap();
        let id = "0b5a8a5e-1c2d-4e3f-8a9b-0c1d2e3f4a5b";
        transcript(home.path(), id);
        let tab = |working| From::Tab(Roots::home(home.path()), id.into(), working);
        let got = found(find(Provider::Claude, tab(false), &[]));
        assert_eq!(got, ("Looking.".into(), false, false));
        let got = found(find(Provider::Claude, tab(true), &[]));
        assert_eq!(got, ("First answer.".into(), true, false));
    }

    #[test]
    fn a_session_a_tab_at_work_writes_gives_the_turn_before() {
        let home = tempfile::tempdir().unwrap();
        let id = "0b5a8a5e-1c2d-4e3f-8a9b-0c1d2e3f4a5b";
        let path = transcript(home.path(), id);
        let file = || From::File(path.clone());
        let writer = |working| Writer {
            roots: Roots::home(home.path()),
            session: id.into(),
            working,
        };
        // A tab whose turn is over writes it: the narration is the last
        // answer, and nothing else may still be writing it.
        let got = found(find(Provider::Claude, file(), &[writer(false)]));
        assert_eq!(got, ("Looking.".into(), false, false));
        // A tab at work writes it: the turn before's answer.
        let got = found(find(
            Provider::Claude,
            file(),
            &[writer(false), writer(true)],
        ));
        assert_eq!(got, ("First answer.".into(), true, false));
    }

    #[test]
    fn a_session_no_tab_writes_says_when_another_terminal_may_still_write_it() {
        let home = tempfile::tempdir().unwrap();
        let id = "0b5a8a5e-1c2d-4e3f-8a9b-0c1d2e3f4a5b";
        let path = transcript(home.path(), id);
        // Written a moment ago, by no tab of kennel's.
        let got = found(find(Provider::Claude, From::File(path.clone()), &[]));
        assert_eq!(got, ("Looking.".into(), false, true));
        // Written long enough ago that it is over.
        age(&path, 600);
        let got = found(find(Provider::Claude, From::File(path), &[]));
        assert_eq!(got, ("Looking.".into(), false, false));
    }

    #[test]
    fn the_toast_says_whose_answer_and_how_long() {
        let text = (1..=42).map(|n| format!("line {n}\n")).collect::<String>();
        assert_eq!(
            copied(Provider::Claude, &answer(&text, false), false),
            "Copied claude's last answer, 42 lines"
        );
        assert_eq!(
            copied(Provider::Codex, &answer("Done.", true), false),
            "Copied codex's answer from the turn before this one, 1 line"
        );
        assert_eq!(
            copied(Provider::Claude, &answer("Looking.", false), true),
            "Copied claude's last answer, 1 line. Another terminal may still be writing that session"
        );
        assert_eq!(nothing(Provider::Codex), "No answer from codex to copy yet");
    }

    #[test]
    fn only_tabs_of_the_sessions_agent_that_name_a_session_may_write_it() {
        let home = tempfile::tempdir().unwrap();
        let tabs = [
            (spec(Provider::Claude, Some("a")), Activity::Working),
            (spec(Provider::Claude, Some("b")), Activity::Blocked),
            (spec(Provider::Claude, Some("c")), Activity::Idle),
            (spec(Provider::Claude, None), Activity::Working),
            (spec(Provider::Codex, Some("d")), Activity::Working),
        ];
        let tabs = tabs.iter().map(|(spec, own)| (spec, *own));
        let found = writers(tabs, Provider::Claude, |_| Roots::home(home.path()));
        let found: Vec<_> = found
            .iter()
            .map(|w| (w.session.as_str(), w.working))
            .collect();
        assert_eq!(found, [("a", true), ("b", true), ("c", false)]);
    }

    #[test]
    fn a_session_is_written_only_by_the_tab_whose_newest_transcript_it_is() {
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
        let writer = |session: &str, working| Writer {
            roots: roots.clone(),
            session: session.into(),
            working,
        };
        // The tab at work still names the old session.
        let tabs = [writer(old, true)];
        assert_eq!(writing(&path(old), &tabs, Provider::Claude), None);
        assert_eq!(writing(&path(new), &tabs, Provider::Claude), Some(true));
        assert_eq!(writing(&path(other), &tabs, Provider::Claude), None);
        // A tab that never ran /clear writes the file it names.
        let tabs = [writer(other, false)];
        assert_eq!(writing(&path(other), &tabs, Provider::Claude), Some(false));
        assert_eq!(writing(&path(other), &[], Provider::Claude), None);
    }
}
