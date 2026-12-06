//! "Copy the last answer": the agent's latest reply, from its transcript,
//! onto the clipboard exactly as the model wrote it (facts::last_answer).
//! From the transcript, not the screen, so it is whole even when it has
//! scrolled away or the tab is asleep, and has no box drawing, wrapping or
//! gutter in it. The tab menu, the key and the picker's and the library's
//! "Copy answer" all end in `read_answer`, which reads off the UI thread.

use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::time::SystemTime;

use gpui_kit::*;
use kennel::facts::{self, Answer};
use kennel::launch::{self, Hold, Roots};
use kennel::provider::Provider;
use kennel::sessions::{self, Session};
use kennel::state::TabSpec;
use kennel::term::Activity;
use kennel::turn::{self, Turn};

use super::elsewhere;
use super::workspace::Workspace;
use crate::actions::CopyAnswer;
use crate::app::Tab;

// Why the tab menu's line is greyed out, and what the key says, in a tab
// whose program writes no transcript kennel reads.
pub(super) const ONLY: &str = "Only Claude and Codex tabs";

// Which transcript to read: a tab's, found the way resuming finds it (the
// newest after a /clear, unless the tab is held on its own), with whether
// its turn is still going, or a session's from the picker or the library.
enum From {
    Tab(Roots, String, Hold, bool),
    Session(Session),
}

// A tab that may write the session asked for: its account, the session it
// names, what holds it on that one, and whether its own turn is going now.
struct Writer {
    roots: Roots,
    session: String,
    hold: Hold,
    working: bool,
}

// Counts "Copy answer" presses. A long transcript can take a while to read,
// and only the latest press's answer is copied: one pressed in another tab
// meanwhile must not be overwritten by the first tab's. Copying a turn's
// receipt (receipt.rs) counts here too, since both end on the clipboard.
#[derive(Default)]
pub(super) struct Presses(u64);

impl Presses {
    pub(super) fn start(&mut self) -> u64 {
        self.0 += 1;
        self.0
    }

    pub(super) fn is_latest(&self, press: u64) -> bool {
        self.0 == press
    }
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
        // Each early answer still counts as a press, so a slower read from
        // an earlier press can't land on the clipboard after it.
        if !launch::takes_task(&tab.spec) {
            self.answer_presses.start();
            self.toast(format!("{ONLY} have an answer to copy"), false, cx);
            return;
        }
        let provider = tab.spec.provider;
        let working = mid_turn(own_turn(tab, cx));
        let Some(session) = tab.spec.session.clone() else {
            self.answer_presses.start();
            self.toast(nothing(provider), false, cx);
            return;
        };
        let roots = self.kennel.tab_roots(tab);
        let from = From::Tab(roots, session, self.kennel.hold(id), working);
        self.read_answer(provider, from, Vec::new(), cx);
    }

    pub(super) fn copy_session_answer(&mut self, session: &Session, cx: &mut Context<Self>) {
        // A tab names the session it started, and for a while after a
        // /clear it still names the old one while it writes to a newer
        // transcript, so which tab writes this one is looked up off the UI
        // thread, rather than trusting the name.
        let tabs = self
            .kennel
            .tabs
            .iter()
            .map(|t| (&t.spec, self.kennel.hold(t.id), own_turn(t, cx)));
        let writers = writers(tabs, session.provider, |spec| self.kennel.spec_roots(spec));
        let from = From::Session(session.clone());
        self.read_answer(session.provider, from, writers, cx);
    }

    fn read_answer(
        &mut self,
        provider: Provider,
        from: From,
        writers: Vec<Writer>,
        cx: &mut Context<Self>,
    ) {
        let press = self.answer_presses.start();
        cx.spawn(async move |this, cx| {
            let found = cx
                .background_spawn(async move { find(provider, from, &writers) })
                .await;
            let _ = this.update(cx, |this, cx| {
                if !this.answer_presses.is_latest(press) {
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
    own_or_status(
        tab.view().map(|view| view.read(cx).own_turn()),
        tab.activity,
    )
}

// The running program's own turn when there is one, else the tab's status.
fn own_or_status(own: Option<Activity>, status: Activity) -> Activity {
    own.unwrap_or(status)
}

// A turn is still going while the agent works, and also while it waits for
// you to approve a tool call: its answer isn't written yet either way.
fn mid_turn(activity: Activity) -> bool {
    matches!(activity, Activity::Working | Activity::Blocked)
}

// The tabs of `provider` that name a session, with what holds each on its
// own and their own turn's activity, as `find` looks among them for the one
// writing a session.
fn writers<'a>(
    tabs: impl Iterator<Item = (&'a TabSpec, Hold, Activity)>,
    provider: Provider,
    roots: impl Fn(&TabSpec) -> Roots,
) -> Vec<Writer> {
    tabs.filter(|(spec, _, _)| spec.provider == provider)
        .filter_map(|(spec, hold, own)| {
            Some(Writer {
                roots: roots(spec),
                session: spec.session.clone()?,
                hold,
                working: mid_turn(own),
            })
        })
        .collect()
}

// What `read_answer` copies, read off the UI thread.
fn find(provider: Provider, from: From, writers: &[Writer]) -> Found {
    let (path, working, elsewhere) = match from {
        From::Tab(roots, session, hold, working) => {
            let Some(path) = turn::transcript(&roots, provider, &session, &hold) else {
                return Found::Nothing;
            };
            (path, working, false)
        }
        // The picker and the library list what they found when they
        // opened; it may have been deleted since.
        From::Session(session) if !session.path.is_file() => return Found::Gone,
        From::Session(session) => match writing(&session.path, writers, provider) {
            Some(working) => (session.path, working, false),
            None => {
                let (working, elsewhere) = outside(&session, SystemTime::now());
                (session.path, working, elsewhere)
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
    let mut mine = writers.iter().filter(|w| {
        turn::transcript(&w.roots, provider, &w.session, &w.hold).as_deref() == Some(path)
    });
    let first = mine.next()?;
    Some(first.working || mine.any(|w| w.working))
}

// For a session no tab writes, whether its turn is still going and whether
// another terminal may still be writing it, as of `now`. A claude
// transcript tells its turn the way the sidebar's Elsewhere group reads it
// (turn::turn): at work gives the turn before's answer, done its last. When
// it doesn't tell, as for codex or a claude version kennel wasn't checked
// on, a session written a moment ago may still be going (sessions::LIVE).
fn outside(session: &Session, now: SystemTime) -> (bool, bool) {
    let session = elsewhere::fresh(session.clone());
    match turn::turn(&session, now) {
        Some(Turn::Working) => (true, false),
        Some(Turn::Done) => (false, false),
        None => (false, written_lately(&session.path)),
    }
}

fn written_lately(path: &Path) -> bool {
    std::fs::metadata(path)
        .and_then(|meta| meta.modified())
        .is_ok_and(sessions::live)
}

// "Copied Claude's last answer, 42 lines".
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
    let copied = format!("Copied {}'s {which}, {lines}", provider.name());
    if elsewhere {
        format!("{copied}. Another terminal may still be writing that session.")
    } else {
        copied
    }
}

fn nothing(provider: Provider) -> String {
    format!("No answer from {} to copy yet", provider.name())
}

#[cfg(test)]
mod tests {
    use std::fs::{self, File};
    use std::path::{Path, PathBuf};
    use std::time::{Duration, SystemTime};

    use kennel::launch::{Hold, Roots};
    use kennel::sessions::Session;
    use kennel::state::TabSpec;
    use kennel::term::Activity;

    use super::{
        Answer, Found, From, Presses, Provider, Writer, copied, find, mid_turn, nothing,
        own_or_status, writers, writing,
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
            chosen_account: None,
            resume: None,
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
            not_run: None,
            workspace: None,
            pane: None,
            account: None,
        }
    }

    // The session the picker or the library lists for the transcript at
    // `path`.
    fn listed(path: &Path, id: &str) -> Session {
        Session {
            provider: Provider::Claude,
            id: id.into(),
            cwd: "/home/me/proj".into(),
            title: "first".into(),
            modified: SystemTime::UNIX_EPOCH,
            config: "/home/me/.claude".into(),
            path: path.to_path_buf(),
            headless: false,
            version: None,
        }
    }

    fn writer(roots: Roots, session: &str, working: bool) -> Writer {
        Writer {
            roots,
            session: session.into(),
            hold: Hold::default(),
            working,
        }
    }

    // A claude transcript in a fake home: a finished turn, then one whose
    // narration came last. Returns its path.
    fn transcript(home: &Path, id: &str) -> PathBuf {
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
        write_transcript(home, id, &lines)
    }

    fn write_transcript(home: &Path, id: &str, lines: &[String]) -> PathBuf {
        let dir = home.join(".claude/projects/-home-me-proj");
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join(format!("{id}.jsonl"));
        fs::write(&path, lines.join("\n") + "\n").unwrap();
        path
    }

    // A claude transcript from a version kennel was checked on, so its turn
    // can be told: `thinking` after the narration means claude is still at
    // work on the second turn, else the first turn ended and that is all.
    fn checked_transcript(home: &Path, id: &str, thinking: bool) -> PathBuf {
        let record = |kind: &str, message: &str| {
            format!(
                r#"{{"type":"{kind}","sessionId":"{id}","version":"2.1.3","message":{message}}}"#
            )
        };
        let mut lines = vec![
            record("user", r#"{"role":"user","content":"first"}"#),
            record(
                "assistant",
                r#"{"content":[{"type":"text","text":"First answer."}],"stop_reason":"end_turn"}"#,
            ),
        ];
        if thinking {
            lines.extend([
                record("user", r#"{"role":"user","content":"second"}"#),
                record(
                    "assistant",
                    r#"{"content":[{"type":"text","text":"Looking."}]}"#,
                ),
                record(
                    "assistant",
                    r#"{"content":[{"type":"thinking","thinking":"Which test?"}]}"#,
                ),
            ]);
        }
        write_transcript(home, id, &lines)
    }

    fn found(found: Found) -> (String, bool, bool) {
        let Found::Answer { answer, elsewhere } = found else {
            panic!("no answer: {found:?}");
        };
        (answer.text, answer.earlier_turn, elsewhere)
    }

    fn age(file: &Path, secs: u64) {
        let at = SystemTime::now() - Duration::from_secs(secs);
        let path = file.to_path_buf();
        File::options()
            .write(true)
            .open(&path)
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
        let session = From::Session(listed(&path, "gone"));
        assert_eq!(find(Provider::Claude, session, &[]), Found::Gone);
    }

    #[test]
    fn only_the_latest_press_copies() {
        let mut presses = Presses::default();
        let first = presses.start();
        assert!(presses.is_latest(first));
        // A second press while the first one's transcript is still read.
        let second = presses.start();
        assert!(!presses.is_latest(first));
        assert!(presses.is_latest(second));
    }

    #[test]
    fn a_running_tabs_own_turn_counts_over_its_status() {
        // Its background agent keeps the tab at work after the answer.
        assert_eq!(
            own_or_status(Some(Activity::Idle), Activity::Working),
            Activity::Idle
        );
        assert_eq!(
            own_or_status(Some(Activity::Blocked), Activity::Idle),
            Activity::Blocked
        );
        // A tab that isn't running has only its status.
        assert_eq!(own_or_status(None, Activity::Working), Activity::Working);
    }

    #[test]
    fn a_tab_in_its_turn_gives_the_turn_before() {
        let home = tempfile::tempdir().unwrap();
        let id = "0b5a8a5e-1c2d-4e3f-8a9b-0c1d2e3f4a5b";
        transcript(home.path(), id);
        let tab = |working| {
            From::Tab(
                Roots::home(home.path()),
                id.into(),
                Hold::default(),
                working,
            )
        };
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
        let file = || From::Session(listed(&path, id));
        let writer = |working| writer(Roots::home(home.path()), id, working);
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
        let session = || From::Session(listed(&path, id));
        // Written a moment ago, by no tab of kennel's, and by a claude
        // version that names none, so the transcript doesn't tell its turn.
        let got = found(find(Provider::Claude, session(), &[]));
        assert_eq!(got, ("Looking.".into(), false, true));
        // Written long enough ago that it is over.
        age(&path, 600);
        let got = found(find(Provider::Claude, session(), &[]));
        assert_eq!(got, ("Looking.".into(), false, false));
    }

    #[test]
    fn a_claude_at_work_in_another_terminal_gives_the_turn_before() {
        let home = tempfile::tempdir().unwrap();
        let id = "0b5a8a5e-1c2d-4e3f-8a9b-0c1d2e3f4a5b";
        let path = checked_transcript(home.path(), id, true);
        let session = || From::Session(listed(&path, id));
        let got = found(find(Provider::Claude, session(), &[]));
        assert_eq!(got, ("First answer.".into(), true, false));
        // Silent for longer than sessions::LIVE, it may have been killed in
        // the middle of the turn: its transcript no longer says.
        age(&path, 600);
        let got = found(find(Provider::Claude, session(), &[]));
        assert_eq!(got, ("Looking.".into(), false, false));
    }

    #[test]
    fn a_claude_that_finished_its_turn_in_another_terminal_needs_no_warning() {
        let home = tempfile::tempdir().unwrap();
        let id = "0b5a8a5e-1c2d-4e3f-8a9b-0c1d2e3f4a5b";
        // Written a moment ago, but its transcript says the turn ended.
        let path = checked_transcript(home.path(), id, false);
        let got = found(find(
            Provider::Claude,
            From::Session(listed(&path, id)),
            &[],
        ));
        assert_eq!(got, ("First answer.".into(), false, false));
    }

    #[test]
    fn the_toast_says_whose_answer_and_how_long() {
        let text = (1..=42).map(|n| format!("line {n}\n")).collect::<String>();
        assert_eq!(
            copied(Provider::Claude, &answer(&text, false), false),
            "Copied Claude's last answer, 42 lines"
        );
        assert_eq!(
            copied(Provider::Codex, &answer("Done.", true), false),
            "Copied Codex's answer from the turn before this one, 1 line"
        );
        assert_eq!(
            copied(Provider::Claude, &answer("Looking.", false), true),
            "Copied Claude's last answer, 1 line. Another terminal may still be writing that session."
        );
        assert_eq!(nothing(Provider::Codex), "No answer from Codex to copy yet");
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
        let tabs = tabs.iter().map(|(spec, own)| (spec, Hold::default(), *own));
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
        let writer = |session: &str, working| writer(roots.clone(), session, working);
        // The tab at work still names the old session.
        let tabs = [writer(old, true)];
        assert_eq!(writing(&path(old), &tabs, Provider::Claude), None);
        assert_eq!(writing(&path(new), &tabs, Provider::Claude), Some(true));
        assert_eq!(writing(&path(other), &tabs, Provider::Claude), None);
        // A tab opened on the old session while another runs the new one
        // is held on its own (launch::Hold), so it writes the old one.
        let held = Writer {
            hold: Hold {
                from: Some(new.into()),
                others: Vec::new(),
            },
            ..writer(old, true)
        };
        let tabs = [held];
        assert_eq!(writing(&path(old), &tabs, Provider::Claude), Some(true));
        assert_eq!(writing(&path(new), &tabs, Provider::Claude), None);
        // A tab that never ran /clear writes the file it names.
        let tabs = [writer(other, false)];
        assert_eq!(writing(&path(other), &tabs, Provider::Claude), Some(false));
        assert_eq!(writing(&path(other), &[], Provider::Claude), None);
    }
}
