//! "Open When It Quits": the third answer to the question a session open
//! somewhere else asks (Confirm::OpenElsewhere). kennel watches the process
//! the question names and opens the session the moment it quits, the way a
//! click would (open_checked), so it still asks if something else may have
//! it by then. A quiet toast says it waits, with a cancel.
//!
//! Each wait is a thread blocked on the system's exit notification
//! (platform::process::exit_of), with no timer, and nothing at all while no
//! wait is pending. Waits are kept in memory only: when kennel quits they
//! go, and nothing opens next time.

use std::sync::Arc;

use gpui_kit::*;
use kennel::sessions::Session;
use kennel::text::fit;

use super::toasts::{Act, Note};
use super::workspace::Workspace;
use crate::platform::process::Exit;
use crate::platform::{self, Holder};

// One session waited on, until its process quits.
struct Wait {
    token: u64,
    session: Session,
    exit: Arc<Exit>,
    // The toast that says so, by serial.
    toast: Option<u64>,
}

// A wait that goes, cancelled, replaced or with kennel, ends its thread.
impl Drop for Wait {
    fn drop(&mut self) {
        self.exit.stop();
    }
}

#[derive(Default)]
pub struct QuitWaits {
    list: Vec<Wait>,
    made: u64,
}

impl QuitWaits {
    // A wait for `session`, and the one it replaces: a session has one wait
    // at most, so two never open two tabs.
    fn add(&mut self, session: Session, exit: Arc<Exit>) -> (u64, Option<Wait>) {
        let before = self.take_session(&session.id);
        self.made += 1;
        self.list.push(Wait {
            token: self.made,
            session,
            exit,
            toast: None,
        });
        (self.made, before)
    }

    fn take(&mut self, token: u64) -> Option<Wait> {
        let at = self.list.iter().position(|w| w.token == token)?;
        Some(self.list.remove(at))
    }

    // A tab took the session some other way: its wait has nothing to do.
    fn take_session(&mut self, id: &str) -> Option<Wait> {
        let at = self.list.iter().position(|w| w.session.id == id)?;
        Some(self.list.remove(at))
    }

    fn noted(&mut self, token: u64, toast: u64) {
        if let Some(wait) = self.list.iter_mut().find(|w| w.token == token) {
            wait.toast = Some(toast);
        }
    }
}

// The process the question names, when there is one to wait for. One in
// kennel's own tabs is never asked about (elsewhere::step shows that tab).
pub(super) fn pid_of(holder: &Holder) -> Option<u32> {
    match holder {
        Holder::Named(h)
        | Holder::Folder(h)
        | Holder::Reach(h)
        | Holder::Unsure { maybe: Some(h) }
            if h.tab.is_none() =>
        {
            Some(h.pid)
        }
        _ => None,
    }
}

// Whether a look at the processes taken after the watch on `pid` began
// still names that process. The watch holds the process, not its number,
// so if the one asked about quit and another took its pid since, the look
// names something else (or nothing) and kennel acts at once instead.
fn still_holds(pid: u32, now: &Holder) -> bool {
    pid_of(now) == Some(pid)
}

// What a wait that heard its process quit opens: its session, unless the
// wait was cancelled or replaced (`wait` None) or a tab has the session
// now (`open_in`).
fn to_open(wait: Option<Wait>, open_in: Option<usize>) -> Option<Session> {
    let wait = wait?;
    open_in.is_none().then(|| wait.session.clone())
}

// Waits on `exit` on a thread of its own, which the channel hears from
// once: true when the process quit, false when the wait was stopped.
fn watch(exit: Arc<Exit>) -> Option<async_channel::Receiver<bool>> {
    let (tx, rx) = async_channel::bounded(1);
    std::thread::Builder::new()
        .name("kennel-quit-wait".into())
        .spawn(move || {
            let _ = tx.send_blocking(exit.wait());
        })
        .ok()?;
    Some(rx)
}

impl Workspace {
    // The question's third answer. The watch starts before a second look at
    // the processes, so the process that look finds is the one watched.
    pub(super) fn wait_for_quit(
        &mut self,
        session: Session,
        holder: Holder,
        cx: &mut Context<Workspace>,
    ) {
        let Some(pid) = pid_of(&holder) else {
            return;
        };
        let tabs = self.own_tabs(cx);
        let looked = session.clone();
        cx.spawn(async move |this, cx| {
            let (exit, now) = cx
                .background_spawn(async move {
                    let exit = platform::process::exit_of(pid);
                    (exit, super::elsewhere::holder_of(&looked, &tabs))
                })
                .await;
            let _ = this.update(cx, |this, cx| this.watch_quit(session, pid, exit, now, cx));
        })
        .detach();
    }

    fn watch_quit(
        &mut self,
        session: Session,
        pid: u32,
        exit: Option<Exit>,
        now: Holder,
        cx: &mut Context<Workspace>,
    ) {
        if self.kennel.with_session(&session.id).is_some() {
            return;
        }
        // It quit already, or something else has the session now: as a
        // click would, which opens it or asks again.
        let Some(exit) = exit.filter(|_| still_holds(pid, &now)).map(Arc::new) else {
            self.if_shown(cx, move |this, _, cx| this.open_checked(session, None, cx));
            return;
        };
        let Some(heard) = watch(exit.clone()) else {
            return;
        };
        let text = format!(
            "“{}” opens here when process {pid} quits",
            fit(&session.title, 30)
        );
        let (token, before) = self.quit_waits.add(session, exit);
        if let Some(serial) = before.and_then(|w| w.toast) {
            self.dismiss_toast(serial, cx);
        }
        let serial = self.post(Note::Info, text, Some(Act::StopWaiting(token)), cx);
        self.quit_waits.noted(token, serial);
        cx.spawn(async move |this, cx| {
            if heard.recv().await == Ok(true) {
                let _ = this.update(cx, |this, cx| this.heard_quit(token, cx));
            }
        })
        .detach();
    }

    fn heard_quit(&mut self, token: u64, cx: &mut Context<Workspace>) {
        let wait = self.quit_waits.take(token);
        if let Some(serial) = wait.as_ref().and_then(|w| w.toast) {
            self.dismiss_toast(serial, cx);
        }
        let open_in = (wait.as_ref()).and_then(|w| self.kennel.with_session(&w.session.id));
        if let Some(session) = to_open(wait, open_in) {
            self.if_shown(cx, move |this, _, cx| this.open_checked(session, None, cx));
        }
    }

    // The toast's Cancel: the wait goes, and so does its thread.
    pub(super) fn stop_waiting(&mut self, token: u64) {
        self.quit_waits.take(token);
    }

    // A tab opened the session (Workspace::open): its wait and toast go.
    pub(super) fn opened_while_waiting(&mut self, id: &str, cx: &mut Context<Workspace>) {
        if let Some(serial) = self.quit_waits.take_session(id).and_then(|w| w.toast) {
            self.dismiss_toast(serial, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::process::{Child, Command};
    use std::sync::Arc;
    use std::time::{Duration, Instant, SystemTime};

    use kennel::provider::Provider;
    use kennel::sessions::Session;

    use super::{QuitWaits, pid_of, still_holds, to_open, watch};
    use crate::platform::process::{self, exit_of};
    use crate::platform::{Holder, Holding};

    fn session(id: &str) -> Session {
        Session {
            provider: Provider::Claude,
            id: id.into(),
            cwd: PathBuf::from("/tmp"),
            title: "fix the parser".into(),
            modified: SystemTime::UNIX_EPOCH,
            config: PathBuf::new(),
            path: PathBuf::new(),
            headless: false,
            version: None,
        }
    }

    fn holding(pid: u32) -> Holding {
        Holding {
            pid,
            tab: None,
            terminal: Some("ghostty".into()),
            cwd: None,
        }
    }

    // A stand-in for the claude in another terminal, where a test can start
    // `sleep` (process::RUNS_SCRIPTS).
    fn elsewhere() -> Option<Child> {
        process::RUNS_SCRIPTS.then(|| Command::new("sleep").arg("30").spawn().unwrap())
    }

    // A process that never quits while the test runs: the test itself.
    fn never_quits() -> Arc<process::Exit> {
        Arc::new(exit_of(std::process::id()).unwrap())
    }

    #[test]
    fn the_process_quits_and_the_session_opens() {
        let Some(mut claude) = elsewhere() else {
            return;
        };
        let mut waits = QuitWaits::default();
        let exit = Arc::new(exit_of(claude.id()).unwrap());
        let (token, _) = waits.add(session("a"), exit.clone());
        let heard = watch(exit).unwrap();
        assert!(heard.try_recv().is_err(), "nothing opens while it runs");
        let quit = Instant::now();
        claude.kill().unwrap();
        claude.wait().unwrap();
        assert_eq!(heard.recv_blocking(), Ok(true));
        eprintln!("heard it quit {:?} after", quit.elapsed());
        let opens = to_open(waits.take(token), None).unwrap();
        assert_eq!(opens.id, "a");
        assert!(waits.list.is_empty());
    }

    #[test]
    fn cancel_ends_the_wait_and_its_thread_and_opens_nothing() {
        let mut waits = QuitWaits::default();
        let exit = never_quits();
        let (token, _) = waits.add(session("a"), exit.clone());
        let heard = watch(exit).unwrap();
        // The toast's Cancel (stop_waiting).
        waits.take(token);
        let stopped = Instant::now();
        assert_eq!(heard.recv_blocking(), Ok(false));
        assert!(stopped.elapsed() < Duration::from_secs(1));
        assert!(to_open(waits.take(token), None).is_none());
    }

    // Kennel quitting drops the workspace and its waits with it: every
    // thread ends without opening anything, and no wait was ever written
    // anywhere to come back next time.
    #[test]
    fn kennel_quitting_drops_every_wait() {
        let mut waits = QuitWaits::default();
        let heard: Vec<_> = ["a", "b"]
            .map(|id| {
                let exit = never_quits();
                waits.add(session(id), exit.clone());
                watch(exit).unwrap()
            })
            .into();
        drop(waits);
        for heard in heard {
            assert_eq!(heard.recv_blocking(), Ok(false));
        }
    }

    #[test]
    fn two_waits_for_one_session_open_one_tab() {
        let mut waits = QuitWaits::default();
        let first = never_quits();
        let (one, _) = waits.add(session("a"), first.clone());
        let heard_first = watch(first).unwrap();
        let (two, replaced) = waits.add(session("a"), never_quits());
        // The first wait went, and its thread with it.
        assert_eq!(replaced.map(|w| w.token), Some(one));
        assert_eq!(heard_first.recv_blocking(), Ok(false));
        assert_eq!(waits.list.len(), 1);
        // Had the first heard its process quit anyway, it opens nothing.
        assert!(to_open(waits.take(one), None).is_none());
        assert!(to_open(waits.take(two), None).is_some());
        // Waits for other sessions stay apart.
        waits.add(session("a"), never_quits());
        waits.add(session("b"), never_quits());
        assert_eq!(waits.list.len(), 2);
    }

    #[test]
    fn a_session_opened_by_hand_meanwhile_opens_no_second_tab() {
        let mut waits = QuitWaits::default();
        let (token, _) = waits.add(session("a"), never_quits());
        // Its process quit, but a tab has the session already.
        assert!(to_open(waits.take(token), Some(0)).is_none());
        // Opened by hand while it waits (Workspace::open), the wait goes.
        let (token, _) = waits.add(session("a"), never_quits());
        assert!(waits.take_session("a").is_some());
        assert!(to_open(waits.take(token), None).is_none());
    }

    // The question named process 4312. By the time the watch began, it had
    // quit and another program took its pid: the look after names
    // something else or nothing, and kennel doesn't wait on the stranger.
    #[test]
    fn a_reused_pid_is_not_waited_on() {
        let named = Holder::Named(holding(4312));
        assert_eq!(pid_of(&named), Some(4312));
        assert!(still_holds(4312, &named));
        assert!(still_holds(4312, &Holder::Folder(holding(4312))));
        assert!(!still_holds(4312, &Holder::Free));
        assert!(!still_holds(4312, &Holder::Named(holding(4313))));
        assert!(!still_holds(4312, &Holder::Unsure { maybe: None }));
    }

    #[test]
    fn only_a_process_outside_kennel_is_offered_a_wait() {
        assert_eq!(pid_of(&Holder::Free), None);
        assert_eq!(pid_of(&Holder::Unsure { maybe: None }), None);
        let unsure = Holder::Unsure {
            maybe: Some(holding(7)),
        };
        assert_eq!(pid_of(&unsure), Some(7));
        let in_tab = Holding {
            tab: Some(9),
            ..holding(7)
        };
        assert_eq!(pid_of(&Holder::Named(in_tab)), None);
    }
}
