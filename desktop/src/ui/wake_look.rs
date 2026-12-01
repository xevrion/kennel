//! A look before a sleeping claude or codex tab wakes on its session: you
//! may have resumed it in a terminal while the tab slept, or its program
//! may have outlived kennel's last crash, and two programs writing one
//! transcript corrupt it. Waking a tab, waking several (wake_all and the
//! toasts' "Wake them") and the tab kennel starts on at launch read the
//! processes off the UI thread first (platform::wake_holder, which counts
//! only firm signs), and start the tabs nothing else has at once. The rest
//! are asked about in one question; "Open anyway" there, and "Continue
//! them" (turns.rs), start without a look (wake_now).

use std::collections::HashSet;
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime};

use gpui_kit::*;
use kennel::launch::{self, Roots};
use kennel::provider::Provider;
use kennel::sessions::Session;
use kennel::text::fit;

use super::elsewhere::{in_tab_text, program, put_back, went_on};
use super::toasts::{Act, Note};
use super::workspace::Workspace;
use crate::app::{Confirm, Tab};
use crate::platform::{self, Holder, OwnTabs, Running, Waking};

// The tab's own program can be on its way out this long after it stopped,
// outside kennel's processes by then: npm's codex leaves the real codex
// behind for a moment. A look that finds a holder this soon looks again.
const DYING: Duration = Duration::from_secs(3);
const AGAIN: Duration = Duration::from_millis(100);
// What a tab's program writes as it stops lands this soon after, and is
// not another program's work.
const LAST_WRITES: Duration = Duration::from_secs(10);

// The tabs being looked at, and when kennel started: a session written
// since by something other than a tab is being worked on elsewhere.
pub struct WakeLooks {
    looking: HashSet<u64>,
    started: SystemTime,
}

impl WakeLooks {
    pub fn new() -> WakeLooks {
        WakeLooks {
            looking: HashSet::new(),
            started: SystemTime::now(),
        }
    }
}

// Who asked for the wake: you, or kennel starting on its active tab, which
// never stays asleep for a key you pressed or a dialog that came up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum By {
    You,
    Launch,
}

// What a look needs of one tab, read on the UI thread.
struct Asked {
    id: u64,
    provider: Provider,
    session: String,
    cwd: PathBuf,
    title: String,
    roots: Roots,
    // Before this, writes to its transcript were the tab's own.
    since: SystemTime,
    // When its program last stopped, in this run.
    stopped: Option<SystemTime>,
}

// One tab's session as its transcript says now, and what the look found.
pub(super) struct Found {
    pub id: u64,
    pub session: Session,
    pub holder: Holder,
}

// Where a woken tab's transcript, written after `since`, counts as
// something else's work.
fn since(stopped: Option<SystemTime>, started: SystemTime) -> SystemTime {
    stopped.map_or(started, |at| at + LAST_WRITES)
}

// The session the tab resumes, with the ids its command line may name.
// Off the UI thread: it stats the transcript.
// A claude tab wakes into the newest session that continues its own
// (launch::resume), so that one's transcript is the one written.
fn session_of(asked: &Asked) -> (Session, Vec<String>, bool) {
    let mut ids = vec![asked.session.clone()];
    if asked.provider == Provider::Claude {
        let latest = launch::claude_latest(&asked.roots, &asked.session);
        if latest != asked.session {
            ids.push(latest);
        }
    }
    let mut session = put_back(
        &asked.roots,
        asked.provider,
        ids[ids.len() - 1].clone(),
        asked.cwd.clone(),
        asked.title.clone(),
    );
    // The tab's own id, so "Open anyway" finds the tab (Kennel::tab_for).
    session.id = asked.session.clone();
    let written = session.modified > asked.since;
    (session, ids, written)
}

// Whether to look again: something may have the session, and the tab's
// own program stopped too lately to be sure it isn't that.
fn look_again(holder: &Holder, stopped: Option<SystemTime>, now: SystemTime) -> bool {
    *holder != Holder::Free && stopped.is_some_and(|at| now < at + DYING)
}

// Looks at every tab with one read of the processes a round (`round`, given
// each tab's session, ids and whether it was written), again for those
// whose holder may be their own program dying, until DYING is up.
fn look_all(
    asked: Vec<Asked>,
    mut round: impl FnMut(&[(&Asked, &Session, &[String], bool)]) -> Vec<Holder>,
    now: impl Fn() -> SystemTime,
    mut pause: impl FnMut(),
) -> Vec<Found> {
    let read: Vec<_> = asked.iter().map(session_of).collect();
    let all: Vec<_> = (asked.iter().zip(&read))
        .map(|(a, (s, ids, written))| (a, s, ids.as_slice(), *written))
        .collect();
    let mut holders = round(&all);
    loop {
        let at = now();
        let again: Vec<usize> = (0..all.len())
            .filter(|&i| look_again(&holders[i], all[i].0.stopped, at))
            .collect();
        if again.is_empty() {
            break;
        }
        pause();
        let some: Vec<_> = again.iter().map(|&i| all[i]).collect();
        for (i, holder) in again.into_iter().zip(round(&some)) {
            holders[i] = holder;
        }
    }
    (asked.iter().zip(read).zip(holders))
        .map(|((a, (session, _, _)), holder)| Found {
            id: a.id,
            session,
            holder,
        })
        .collect()
}

// One round: the processes read once, each tab looked at in them.
fn round_with(
    running: Option<&[Running]>,
    tabs: &OwnTabs,
    looks: &[(&Asked, &Session, &[String], bool)],
) -> Vec<Holder> {
    looks
        .iter()
        .map(|(_, session, ids, written)| {
            let waking = Waking {
                program: program(session.provider),
                ids,
                folder: &session.cwd,
                written: *written,
            };
            let repo =
                |dir: &std::path::Path| kennel::git::Checkout::find(dir).map(|c| c.common_dir());
            let home = std::cell::OnceCell::new();
            let rollout = session.path.clone();
            platform::wake_holder(
                running,
                tabs,
                &waking,
                kennel::platform::same_path,
                |cwd| {
                    let home = home.get_or_init(|| repo(&session.cwd));
                    home.is_some() && repo(cwd) == *home
                },
                |pid| {
                    let open = platform::process::open_files(pid)?;
                    Some(
                        open.iter()
                            .any(|f| kennel::platform::same_path(f, &rollout)),
                    )
                },
            )
        })
        .collect()
}

// What the woken tabs come to.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Plan {
    // Nothing else has their session: they start.
    pub start: Vec<u64>,
    // Another of kennel's tabs has it, the one with this first process.
    pub in_tab: Vec<(u64, u32)>,
    pub ask: Asking,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(super) enum Asking {
    #[default]
    Nothing,
    // One tab, asked about with what may have its session.
    One(u64, Holder),
    // Several, in one question.
    Many(Vec<u64>),
    // You went on while kennel looked: a toast offers them again, so the
    // question doesn't take the keys from what you are doing.
    Later(Vec<u64>),
}

// Every tab comes to something: none stays asleep without a word.
pub(super) fn plan(found: &[Found], moved_on: bool) -> Plan {
    let mut plan = Plan::default();
    let mut held = Vec::new();
    for f in found {
        match &f.holder {
            Holder::Free => plan.start.push(f.id),
            Holder::Named(h) if h.tab.is_some() => plan.in_tab.push((f.id, h.pid)),
            holder => held.push((f.id, holder.clone())),
        }
    }
    plan.ask = match held.len() {
        0 => Asking::Nothing,
        _ if moved_on => Asking::Later(held.into_iter().map(|(id, _)| id).collect()),
        1 => {
            let (id, holder) = held.remove(0);
            Asking::One(id, holder)
        }
        _ => Asking::Many(held.into_iter().map(|(id, _)| id).collect()),
    };
    plan
}

// The toast for tabs left asleep since you went on.
pub(super) fn later_text(names: &[String]) -> String {
    match names {
        [name] => format!(
            "“{}” is still asleep: its session may be open elsewhere",
            fit(name, 30)
        ),
        names => format!(
            "{} tabs are still asleep: their sessions may be open elsewhere",
            names.len()
        ),
    }
}

// Whether a tab's start waits for a look: a claude or codex tab of kennel's
// own with a session to resume. Anything else starts as before.
fn needs_look(tab: &Tab) -> bool {
    matches!(tab.spec.provider, Provider::Claude | Provider::Codex)
        && tab.spec.session.is_some()
        && tab.spec.agent.is_none()
}

impl Workspace {
    // A tab that is awake, or waiting for undo's copy to start, stays as
    // it is.
    pub(super) fn wake(&mut self, id: u64, window: &mut Window, cx: &mut Context<Workspace>) {
        self.wake_looked(&[id], By::You, window, cx);
    }

    // The tab keys and menu on a selection, and the toasts' "Wake them":
    // one look for all, one question for those something else may have.
    pub(super) fn wake_all(
        &mut self,
        ids: &[u64],
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        self.wake_looked(ids, By::You, window, cx);
    }

    // Starts the tab without a look: "Open anyway", "Continue them", and
    // a tab the look found nothing else has.
    pub(super) fn wake_now(&mut self, id: u64, window: &mut Window, cx: &mut Context<Workspace>) {
        if self.kennel.by_id(id).is_some_and(Tab::awake) {
            return;
        }
        if let Some(index) = self.kennel.index_of(id) {
            self.start(index, false, window, cx);
        }
    }

    pub(super) fn wake_looked(
        &mut self,
        ids: &[u64],
        by: By,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let started = self.wake_looks.started;
        let mut asked = Vec::new();
        for &id in ids {
            let Some(tab) = self.kennel.by_id(id).filter(|t| !t.awake()) else {
                continue;
            };
            if self.wake_looks.looking.contains(&id) {
                continue;
            }
            if !needs_look(tab) {
                self.wake_now(id, window, cx);
                continue;
            }
            asked.push(Asked {
                id,
                provider: tab.spec.provider,
                session: tab.spec.session.clone().unwrap_or_default(),
                cwd: tab.spec.cwd.clone(),
                title: tab.name(),
                roots: self.kennel.tab_roots(tab),
                since: since(tab.stopped, started),
                stopped: tab.stopped,
            });
        }
        if asked.is_empty() {
            return;
        }
        self.wake_looks.looking.extend(asked.iter().map(|a| a.id));
        let clicked = Instant::now();
        let tabs = self.own_tabs(cx);
        cx.spawn(async move |this, cx| {
            let found = cx
                .background_spawn(async move {
                    look_all(
                        asked,
                        |looks| round_with(platform::process::running().as_deref(), &tabs, looks),
                        SystemTime::now,
                        || std::thread::sleep(AGAIN),
                    )
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                for f in &found {
                    this.wake_looks.looking.remove(&f.id);
                }
                this.if_shown(cx, move |this, window, cx| {
                    this.looked_at(found, by, clicked, window, cx)
                });
            });
        })
        .detach();
    }

    fn looked_at(
        &mut self,
        found: Vec<Found>,
        by: By,
        clicked: Instant,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        // Closed, or woken some other way, while kennel looked.
        let found: Vec<Found> = (found.into_iter())
            .filter(|f| self.kennel.by_id(f.id).is_some_and(|t| !t.awake()))
            .collect();
        let moved_on = by == By::You && went_on(self.input_since(clicked), self.overlay.as_ref());
        let plan = plan(&found, moved_on);
        let session = |id: u64| found.iter().find(|f| f.id == id).map(|f| f.session.clone());
        for &id in &plan.start {
            self.wake_now(id, window, cx);
        }
        let one = found.len() == 1;
        for &(id, first) in &plan.in_tab {
            let Some(session) = session(id) else { continue };
            if one {
                self.show_holding_tab(first, &session, moved_on, window, cx);
            } else {
                let tab = self.tab_with_pid(first, cx);
                self.toast(in_tab_text(&session, tab.as_deref()), false, cx);
            }
        }
        match plan.ask {
            Asking::Nothing => {}
            Asking::One(id, holder) => {
                if let Some(session) = session(id) {
                    self.ask_open(session, holder, window, cx);
                }
            }
            Asking::Many(ids) => self.confirm(Confirm::WakeElsewhere(ids), window, cx),
            Asking::Later(ids) => {
                let names: Vec<String> = (ids.iter())
                    .filter_map(|&id| self.kennel.by_id(id).map(Tab::name))
                    .collect();
                self.notice(Note::Info, later_text(&names), Some(Act::Wake(ids)), cx);
            }
        }
    }

    // The name of the tab whose first process is `first`, while it runs.
    fn tab_with_pid(&self, first: u32, cx: &App) -> Option<String> {
        (self.kennel.tabs.iter())
            .find(|tab| tab.view().is_some_and(|v| v.read(cx).pid() == Some(first)))
            .map(Tab::name)
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant, SystemTime};

    use kennel::launch::Roots;
    use kennel::provider::Provider;

    use super::{
        AGAIN, Asked, Asking, DYING, Found, LAST_WRITES, later_text, look_all, plan, put_back,
        round_with, session_of, since,
    };
    use crate::platform::{self, Holder, Holding, OwnTabs};

    const ID: &str = "0b9c2f1e-6a4d-4c3b-9e8f-1a2b3c4d5e6f";

    fn asked(id: u64, stopped: Option<SystemTime>) -> Asked {
        Asked {
            id,
            provider: Provider::Claude,
            session: ID.into(),
            cwd: "/work/app".into(),
            title: "app".into(),
            roots: Roots::home(std::path::Path::new("/nonexistent-kennel-home")),
            since: SystemTime::UNIX_EPOCH,
            stopped,
        }
    }

    fn by(pid: u32, tab: Option<u32>) -> Holding {
        Holding {
            pid,
            tab,
            terminal: None,
            cwd: None,
        }
    }

    fn found(id: u64, holder: Holder) -> Found {
        Found {
            id,
            session: put_back(
                &Roots::home(std::path::Path::new("/nonexistent-kennel-home")),
                Provider::Claude,
                ID.into(),
                "/work/app".into(),
                "app".into(),
            ),
            holder,
        }
    }

    #[test]
    fn a_tab_nothing_else_has_starts_without_a_question() {
        let plan = plan(&[found(1, Holder::Free)], false);
        assert_eq!(plan.start, vec![1]);
        assert_eq!(plan.ask, Asking::Nothing);
        // Typing on while kennel looked changes nothing for it.
        assert_eq!(super::plan(&[found(1, Holder::Free)], true).start, vec![1]);
    }

    #[test]
    fn a_batch_starts_the_free_tabs_and_asks_once_for_the_rest() {
        let named = Holder::Named(by(40, None));
        let folder = Holder::Folder(by(41, None));
        let batch = [
            found(1, Holder::Free),
            found(2, named.clone()),
            found(3, Holder::Free),
            found(4, folder),
        ];
        let plan = plan(&batch, false);
        assert_eq!(plan.start, vec![1, 3]);
        assert_eq!(plan.ask, Asking::Many(vec![2, 4]));
        // One held tab is asked about with what may have it.
        let one = super::plan(&[found(1, Holder::Free), found(2, named.clone())], false);
        assert_eq!(one.ask, Asking::One(2, named));
    }

    #[test]
    fn tabs_held_while_you_went_on_are_offered_again_not_left_asleep() {
        let batch = [
            found(1, Holder::Named(by(40, None))),
            found(2, Holder::Unsure { maybe: None }),
            found(3, Holder::Free),
        ];
        let plan = plan(&batch, true);
        assert_eq!(plan.start, vec![3]);
        assert_eq!(plan.ask, Asking::Later(vec![1, 2]));
        assert_eq!(
            later_text(&["api fix".into()]),
            "“api fix” is still asleep: its session may be open elsewhere"
        );
        assert_eq!(
            later_text(&["a".into(), "b".into()]),
            "2 tabs are still asleep: their sessions may be open elsewhere"
        );
    }

    #[test]
    fn a_session_another_tab_reports_shows_that_tab() {
        let plan = plan(&[found(1, Holder::Named(by(77, Some(77))))], false);
        assert_eq!(plan.in_tab, vec![(1, 77)]);
        assert!(plan.start.is_empty());
        assert_eq!(plan.ask, Asking::Nothing);
    }

    #[test]
    fn the_transcript_counts_as_written_elsewhere_only_after_the_tabs_last_writes() {
        let started = SystemTime::UNIX_EPOCH + Duration::from_secs(1000);
        assert_eq!(since(None, started), started);
        let stopped = started + Duration::from_secs(50);
        assert_eq!(since(Some(stopped), started), stopped + LAST_WRITES);
    }

    // A transcript written after the tab's last run (and its last lines)
    // says something else is at work on it; one written before doesn't.
    #[test]
    fn a_transcript_written_after_the_tab_ran_counts_as_written() {
        let home = tempfile::tempdir().unwrap();
        let path = home
            .path()
            .join(format!(".claude/projects/-work-app/{ID}.jsonl"));
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let line = serde_json::json!({
            "type": "user", "cwd": "/work/app",
            "message": {"role": "user", "content": "fix it"},
        });
        std::fs::write(&path, format!("{line}\n")).unwrap();
        let written_at = SystemTime::now() - Duration::from_secs(30);
        let file = std::fs::File::options().write(true).open(&path).unwrap();
        file.set_modified(written_at).unwrap();
        let at = |since| Asked {
            roots: Roots::home(home.path()),
            since,
            ..asked(1, None)
        };
        let (session, ids, written) = session_of(&at(written_at - Duration::from_secs(1)));
        assert!(written);
        assert_eq!(session.id, ID);
        assert_eq!(session.path, path);
        assert_eq!(ids, vec![ID.to_string()]);
        let (_, _, written) = session_of(&at(written_at + Duration::from_secs(1)));
        assert!(!written);
        // Never written: nothing to go by, so not written.
        let (gone, _, written) = session_of(&asked(1, None));
        assert!(!written);
        assert_eq!(gone.id, ID);
    }

    // The tab's own program, slept and woken at once, is still on its way
    // out at the first look (npm's codex, outside kennel by then); the
    // look waits for it rather than ask or say "try again".
    #[test]
    fn the_tabs_own_dying_program_is_waited_out_not_asked_about() {
        let t0 = SystemTime::UNIX_EPOCH + Duration::from_secs(5000);
        let clock = std::cell::Cell::new(t0);
        let mut rounds = 0;
        let found = look_all(
            vec![asked(1, Some(t0))],
            |looks| {
                rounds += 1;
                let gone = rounds > 3;
                looks
                    .iter()
                    .map(|_| match gone {
                        true => Holder::Free,
                        false => Holder::Named(by(90, None)),
                    })
                    .collect()
            },
            || clock.get(),
            || clock.set(clock.get() + AGAIN),
        );
        assert_eq!(rounds, 4);
        assert_eq!(found[0].holder, Holder::Free);
        assert_eq!(found[0].session.id, ID);
    }

    #[test]
    fn a_holder_that_outlasts_the_dying_time_is_asked_about() {
        let t0 = SystemTime::UNIX_EPOCH + Duration::from_secs(5000);
        let clock = std::cell::Cell::new(t0);
        let mut rounds = 0;
        let found = look_all(
            vec![asked(1, Some(t0)), asked(2, None)],
            |looks| {
                rounds += 1;
                looks.iter().map(|_| Holder::Named(by(90, None))).collect()
            },
            || clock.get(),
            || clock.set(clock.get() + Duration::from_secs(1)),
        );
        // The first look, then one a second until DYING is up.
        assert_eq!(rounds, 1 + DYING.as_secs() as usize);
        assert!(
            found
                .iter()
                .all(|f| f.holder == Holder::Named(by(90, None)))
        );
    }

    // A tab that never ran in this run, or one slept long ago, is looked at
    // once: the normal wake adds one read of the processes, nothing more.
    #[test]
    fn a_look_with_nothing_dying_reads_the_processes_once() {
        let mut rounds = 0;
        let long_ago = SystemTime::now() - Duration::from_secs(60);
        look_all(
            vec![asked(1, None), asked(2, Some(long_ago))],
            |looks| {
                rounds += 1;
                looks.iter().map(|_| Holder::Named(by(90, None))).collect()
            },
            SystemTime::now,
            || panic!("waited"),
        );
        assert_eq!(rounds, 1);
    }

    fn rust(name: &str) -> String {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/ui");
        std::fs::read_to_string(dir.join(name)).unwrap()
    }

    fn body<'a>(text: &'a str, sig: &str) -> &'a str {
        let at = text.find(sig).unwrap_or_else(|| panic!("no {sig}"));
        let rest = &text[at..];
        &rest[..rest.find("\n    }\n").unwrap()]
    }

    // "Open anyway" and "Continue them" start at once: you answered, or
    // the toast is kennel's own offer for a turn cut off.
    #[test]
    fn open_anyway_and_continue_start_without_a_look() {
        let commands = rust("commands.rs");
        let open = &commands[commands
            .find("Confirm::OpenElsewhere(session, _) =>")
            .unwrap()..];
        let open = &open[..open.find("Confirm::ForkLive").unwrap()];
        assert!(open.contains("self.wake_now(id, window, cx)"));
        let wake = &commands[commands.find("Confirm::WakeElsewhere(ids) =>").unwrap()..];
        assert!(wake[..wake.find("}\n").unwrap()].contains("self.wake_now(id, window, cx)"));
        let turns = rust("turns.rs");
        let cont = body(&turns, "pub(super) fn continue_cut_off(");
        assert!(cont.contains("self.wake_now(id, window, cx)"));
        assert!(!cont.contains("self.wake(id"));
    }

    // Launch goes through the look, as kennel, never as you.
    #[test]
    fn launch_looks_before_starting_the_active_tab() {
        let workspace = rust("workspace.rs");
        let at = workspace
            .find("None if !workspace.kennel.tabs.is_empty() =>")
            .unwrap();
        let launch = &workspace[at..at + 300];
        assert!(launch.contains("By::Launch"), "{launch}");
        assert!(!launch.contains("workspace.start("), "{launch}");
    }

    // A real read of this machine's processes, timed: what a wake adds.
    // cargo test -p kennel-desktop wake_look_time -- --ignored --nocapture
    #[test]
    #[ignore]
    fn wake_look_time() {
        let tabs = OwnTabs {
            kennel: std::process::id(),
            ..OwnTabs::default()
        };
        for _ in 0..5 {
            let at = Instant::now();
            let found = look_all(
                vec![asked(1, None), asked(2, None)],
                |looks| round_with(platform::process::running().as_deref(), &tabs, looks),
                SystemTime::now,
                || std::thread::sleep(AGAIN),
            );
            println!(
                "look for 2 tabs: {:?} ({:?})",
                at.elapsed(),
                found[0].holder
            );
        }
        let at = Instant::now();
        let running = platform::process::running().map_or(0, |r| r.len());
        println!(
            "process list alone: {:?}, {running} processes",
            at.elapsed()
        );
    }
}
