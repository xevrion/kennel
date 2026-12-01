//! "Open When It Quits": the third answer to the question a session open
//! somewhere else asks (Confirm::OpenElsewhere). kennel watches the process
//! the question names and, the moment it quits, looks through the
//! processes again and opens the session, or starts the closed tab put back
//! asleep that has it, so it still asks if something else may have it by
//! then. A toast says it waits, with a cancel, until that look settled.
//!
//! Each wait is a thread blocked on the system's exit notification
//! (platform::process::exit_of), with no timer, and nothing at all while no
//! wait is pending. Waits are kept in memory only: when kennel quits they
//! go, and nothing opens next time.

use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::*;
use kennel::paths::tilde;
use kennel::sessions::Session;
use kennel::text::fit;

use super::elsewhere::{holder_of, look_now, process, went_on};
use super::toasts::{Act, Note};
use super::workspace::Workspace;
use crate::platform::process::Exit;
use crate::platform::{self, Ended, Holder, Holding};

// Input this lately means you are at work in kennel: a quit then offers
// the session in a toast instead of taking the keys from what you do.
const QUIET: Duration = Duration::from_secs(3);

// One session waited on, until its process quits and the look after it
// settles.
struct Wait {
    token: u64,
    session: Session,
    // The process, as the question named it: "process 4312 in Ghostty".
    who: String,
    // None when nothing is watched: it quit before the watch began.
    exit: Option<Arc<Exit>>,
    // The toast that says so, by serial.
    toast: Option<u64>,
    // Its process quit, and the look after it hasn't settled: with no
    // window to open it in, it waits for one (look_after_quits).
    heard: bool,
}

// A wait that goes, cancelled, replaced or with kennel, ends its thread.
impl Drop for Wait {
    fn drop(&mut self) {
        if let Some(exit) = &self.exit {
            exit.stop();
        }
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
    fn add(
        &mut self,
        session: Session,
        who: String,
        exit: Option<Arc<Exit>>,
    ) -> (u64, Option<Wait>) {
        let before = self.take_session(&session.id);
        self.made += 1;
        self.list.push(Wait {
            token: self.made,
            session,
            who,
            heard: exit.is_none(),
            exit,
            toast: None,
        });
        (self.made, before)
    }

    fn get(&self, token: u64) -> Option<&Wait> {
        self.list.iter().find(|w| w.token == token)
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

    // Its process quit: true when the wait is still there to open.
    fn hear(&mut self, token: u64) -> bool {
        let wait = self.list.iter_mut().find(|w| w.token == token);
        wait.map(|w| w.heard = true).is_some()
    }

    // The waits whose process quit and that haven't opened yet.
    fn heard(&self) -> Vec<u64> {
        self.list
            .iter()
            .filter(|w| w.heard)
            .map(|w| w.token)
            .collect()
    }
}

// The process the question names, when there is one to wait for. One in
// kennel's own tabs is never asked about (elsewhere::step shows that tab).
pub(super) fn holding_of(holder: &Holder) -> Option<&Holding> {
    match holder {
        Holder::Named(h)
        | Holder::Folder(h)
        | Holder::Reach(h)
        | Holder::Unsure { maybe: Some(h) }
            if h.tab.is_none() =>
        {
            Some(h)
        }
        _ => None,
    }
}

// Whether a look at the processes taken after the watch on `pid` began
// still names that process. The watch holds the process, not its number,
// so if the one asked about quit and another took its pid since, the look
// names something else (or nothing) and kennel acts at once instead.
fn still_holds(pid: u32, now: &Holder) -> bool {
    holding_of(now).map(|h| h.pid) == Some(pid)
}

// Which of kennel's tabs has the session: none, a closed tab put back
// asleep (start_looked) with this id, or a tab that runs it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Has {
    NoTab,
    Asleep(u64),
    Running,
}

// From the tab with the session, as its id and whether it runs.
fn has(tab: Option<(u64, bool)>) -> Has {
    match tab {
        None => Has::NoTab,
        Some((_, true)) => Has::Running,
        Some((id, false)) => Has::Asleep(id),
    }
}

// What the answer comes to once kennel tried to watch the process.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Begin {
    // A tab runs the session now: there is nothing to open.
    Nothing,
    // The process still has it, and is watched.
    Wait,
    // The process still has it, but the system won't let kennel watch it.
    CantWatch,
    // It quit already, or another took its pid: as if it just quit.
    Now,
}

fn begin(has: Has, watched: bool, holds: bool) -> Begin {
    match has {
        Has::Running => Begin::Nothing,
        _ if !holds => Begin::Now,
        _ if watched => Begin::Wait,
        _ => Begin::CantWatch,
    }
}

// What a wait whose process quit comes to, once kennel looked through the
// processes again.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Quit {
    // No window to open it in: the wait stays until one opens.
    Hold,
    // A tab runs the session now.
    Nothing,
    // It opens in a new tab.
    Open,
    // The closed tab put back asleep with this id starts.
    Start(u64),
    // Something else may have it now: the question again.
    Ask(Holder),
    // One of kennel's own tabs has it, the one with this first process.
    InTab(u32),
    // Its folder went.
    Gone,
    // You are at work in kennel: a toast offers to open it.
    Offer,
}

// `shown` whether there is a window, `busy` whether you typed lately or a
// dialog is up. A closed tab put back asleep starts whether or not its
// folder is there, as start_step does: it says so as it starts.
fn on_quit(has: Has, holder: Holder, there: bool, shown: bool, busy: bool) -> Quit {
    match (has, holder) {
        _ if !shown => Quit::Hold,
        (Has::Running, _) => Quit::Nothing,
        (_, Holder::Named(Holding { tab: Some(tab), .. })) => Quit::InTab(tab),
        (Has::NoTab, _) if !there => Quit::Gone,
        _ if busy => Quit::Offer,
        (Has::NoTab, Holder::Free) => Quit::Open,
        (Has::Asleep(id), Holder::Free) => Quit::Start(id),
        (_, holder) => Quit::Ask(holder),
    }
}

// Waits on `exit` on a thread of its own, which the channel hears from
// once, with how the wait ended.
fn watch(exit: Arc<Exit>) -> Option<async_channel::Receiver<Ended>> {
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
        let Some(h) = holding_of(&holder) else {
            return;
        };
        let (pid, who) = (h.pid, process(h));
        let tabs = self.own_tabs(cx);
        let looked = session.clone();
        cx.spawn(async move |this, cx| {
            let (exit, now) = cx
                .background_spawn(async move {
                    let exit = platform::process::exit_of(pid);
                    (exit, holder_of(&looked, &tabs))
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                let holds = still_holds(pid, &now);
                this.watch_quit(session, who, exit, holds, cx)
            });
        })
        .detach();
    }

    // The tab that has session `id`, as its id and whether it runs.
    fn tab_with(&self, id: &str) -> Option<(u64, bool)> {
        let tab = self.kennel.tabs.get(self.kennel.with_session(id)?)?;
        Some((tab.id, tab.running()))
    }

    fn watch_quit(
        &mut self,
        session: Session,
        who: String,
        exit: Option<Exit>,
        holds: bool,
        cx: &mut Context<Workspace>,
    ) {
        let title = fit(&session.title, 30);
        // Only a wait gets a thread: an Exit dropped here watches nothing.
        let exit = exit.map(Arc::new);
        let begun = begin(has(self.tab_with(&session.id)), exit.is_some(), holds);
        let heard = exit
            .clone()
            .filter(|_| begun == Begin::Wait)
            .and_then(watch);
        match begun {
            Begin::Nothing => {}
            Begin::Now => {
                let (token, before) = self.quit_waits.add(session, who, None);
                self.dismiss_wait_toast(before, cx);
                self.look_after_quit(token, cx);
            }
            Begin::CantWatch => self.cant_watch(&who, &title, cx),
            Begin::Wait => {
                // No thread to wait on is as good as no watch.
                let Some(heard) = heard else {
                    self.cant_watch(&who, &title, cx);
                    return;
                };
                let text = format!("“{title}” opens in a tab when {who} quits");
                let (token, before) = self.quit_waits.add(session, who, exit);
                self.dismiss_wait_toast(before, cx);
                let serial = self.post(Note::Info, text, Some(Act::StopWaiting(token)), cx);
                self.quit_waits.noted(token, serial);
                cx.spawn(async move |this, cx| {
                    let ended = heard.recv().await;
                    let _ = this.update(cx, |this, cx| match ended {
                        Ok(Ended::Quit) => this.heard_quit(token, cx),
                        Ok(Ended::Failed) => this.wait_failed(token, cx),
                        Ok(Ended::Stopped) | Err(_) => {}
                    });
                })
                .detach();
            }
        }
    }

    fn dismiss_wait_toast(&mut self, wait: Option<Wait>, cx: &mut Context<Workspace>) {
        if let Some(serial) = wait.and_then(|w| w.toast) {
            self.dismiss_toast(serial, cx);
        }
    }

    fn cant_watch(&mut self, who: &str, title: &str, cx: &mut Context<Workspace>) {
        let text = format!("Kennel can't watch {who}, so “{title}” won't open when it quits");
        self.toast(text, true, cx);
    }

    fn heard_quit(&mut self, token: u64, cx: &mut Context<Workspace>) {
        if self.quit_waits.hear(token) {
            self.look_after_quit(token, cx);
        }
    }

    // The system's wait failed: nothing will be heard, so the wait goes and
    // says so.
    fn wait_failed(&mut self, token: u64, cx: &mut Context<Workspace>) {
        let Some(wait) = self.quit_waits.take(token) else {
            return;
        };
        let (who, title) = (wait.who.clone(), fit(&wait.session.title, 30));
        self.dismiss_wait_toast(Some(wait), cx);
        self.cant_watch(&who, &title, cx);
    }

    // The look through the processes a quit gets: its own, not a click's
    // (open_checked), so no click and no other wait supersedes it, and the
    // wait stays until it settles.
    fn look_after_quit(&mut self, token: u64, cx: &mut Context<Workspace>) {
        let Some(wait) = self.quit_waits.get(token) else {
            return;
        };
        let session = wait.session.clone();
        let tabs = self.own_tabs(cx);
        cx.spawn(async move |this, cx| {
            let (session, holder, there) = cx
                .background_spawn(async move { look_now(session, |s| holder_of(s, &tabs)) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.settle_quit(token, session, holder, there, cx)
            });
        })
        .detach();
    }

    // A window opened again (Workspace::attach): the waits whose process
    // quit while there was none look again and open.
    pub(super) fn look_after_quits(&mut self, cx: &mut Context<Workspace>) {
        for token in self.quit_waits.heard() {
            self.look_after_quit(token, cx);
        }
    }

    fn settle_quit(
        &mut self,
        token: u64,
        session: Session,
        holder: Holder,
        there: bool,
        cx: &mut Context<Workspace>,
    ) {
        // Cancelled, replaced or opened by hand while kennel looked.
        let Some(who) = self.quit_waits.get(token).map(|w| w.who.clone()) else {
            return;
        };
        let busy = self.at_work(Instant::now());
        let has = has(self.tab_with(&session.id));
        let quit = on_quit(has, holder, there, self.has_window(), busy);
        if quit == Quit::Hold {
            return;
        }
        let wait = self.quit_waits.take(token);
        self.dismiss_wait_toast(wait, cx);
        self.if_shown(cx, move |this, window, cx| {
            this.after_quit(quit, session, &who, busy, window, cx)
        });
    }

    // Whether you are at work in kennel at `now`: you typed or clicked in
    // the QUIET before it, or a dialog is up.
    fn at_work(&self, now: Instant) -> bool {
        let lately = now.checked_sub(QUIET);
        went_on(
            lately.is_some_and(|at| self.input_since(at)),
            self.overlay.as_ref(),
        )
    }

    fn after_quit(
        &mut self,
        quit: Quit,
        session: Session,
        who: &str,
        busy: bool,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        match quit {
            Quit::Hold | Quit::Nothing => {}
            Quit::Open => self.bring_here(session, window, cx),
            Quit::Start(id) => {
                let asleep = self.kennel.index_of(id);
                if let Some(index) = asleep.filter(|&i| !self.kennel.tabs[i].running()) {
                    self.start(index, false, window, cx);
                }
            }
            Quit::Ask(holder) => self.ask_open(session, holder, window, cx),
            Quit::InTab(first) => {
                self.show_holding_tab(first, &session, busy, window, cx);
            }
            Quit::Gone => {
                let folder = tilde(&session.cwd, &self.kennel.home);
                self.toast(format!("{folder} isn't there any more"), false, cx);
            }
            Quit::Offer => {
                let text = format!("“{}” can open now: {who} quit", fit(&session.title, 30));
                let act = Act::OpenWaited(Box::new(session));
                self.post(Note::Info, text, Some(act), cx);
            }
        }
    }

    // The toast's Open, offered when the process quit while you were at
    // work: as a click on the session, and a closed tab put back asleep
    // starts after the same look.
    pub(super) fn open_waited(
        &mut self,
        session: Session,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        match self.kennel.with_session(&session.id) {
            Some(index) if !self.kennel.tabs[index].running() => {
                self.start_looked(index, window, cx)
            }
            _ => self.open_looked(session, None, window, cx),
        }
    }

    // The toast's Cancel, its close button or a swipe: the wait goes, and
    // so does its thread.
    pub(super) fn stop_waiting(&mut self, token: u64) {
        self.quit_waits.take(token);
    }

    // A tab opened the session (Workspace::open): its wait and toast go.
    pub(super) fn opened_while_waiting(&mut self, id: &str, cx: &mut Context<Workspace>) {
        let wait = self.quit_waits.take_session(id);
        self.dismiss_wait_toast(wait, cx);
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::time::{Duration, Instant, SystemTime};

    use kennel::provider::Provider;
    use kennel::sessions::Session;

    use super::{Begin, Has, Quit, QuitWaits, begin, has, holding_of, on_quit, still_holds, watch};
    use crate::platform::process::{self, exit_of};
    use crate::platform::{Ended, Holder, Holding, stand_in};
    use crate::ui::headless::Headless;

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
            terminal: Some("Ghostty".into()),
            cwd: None,
            newest: false,
        }
    }

    // A process that never quits while the test runs: the test itself.
    fn never_quits() -> Option<Arc<process::Exit>> {
        Some(Arc::new(exit_of(std::process::id()).unwrap()))
    }

    fn add(waits: &mut QuitWaits, id: &str, exit: Option<Arc<process::Exit>>) -> u64 {
        waits
            .add(session(id), "process 4312 in Ghostty".into(), exit)
            .0
    }

    #[test]
    fn the_process_quits_and_the_session_opens() {
        let mut claude = stand_in();
        let mut waits = QuitWaits::default();
        let exit = Arc::new(exit_of(claude.id()).unwrap());
        let token = add(&mut waits, "a", Some(exit.clone()));
        let heard = watch(exit).unwrap();
        assert!(heard.try_recv().is_err(), "nothing opens while it runs");
        assert!(waits.heard().is_empty());
        let quit = Instant::now();
        claude.kill().unwrap();
        claude.wait().unwrap();
        assert_eq!(heard.recv_blocking(), Ok(Ended::Quit));
        eprintln!("heard it quit {:?} after", quit.elapsed());
        // It stays until the look after it settles.
        assert!(waits.hear(token));
        assert_eq!(waits.heard(), vec![token]);
        let quit = on_quit(Has::NoTab, Holder::Free, true, true, false);
        assert_eq!(quit, Quit::Open);
        assert!(waits.take(token).is_some());
    }

    #[test]
    fn cancel_ends_the_wait_and_its_thread_and_opens_nothing() {
        let mut waits = QuitWaits::default();
        let exit = never_quits();
        let token = add(&mut waits, "a", exit.clone());
        let heard = watch(exit.unwrap()).unwrap();
        // The toast's Cancel, close button or swipe (stop_waiting).
        waits.take(token);
        let stopped = Instant::now();
        assert_eq!(heard.recv_blocking(), Ok(Ended::Stopped));
        assert!(stopped.elapsed() < Duration::from_secs(1));
        // Had it heard the quit anyway, there is no wait to open.
        assert!(!waits.hear(token));
        assert!(waits.get(token).is_none());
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
                add(&mut waits, id, exit.clone());
                watch(exit.unwrap()).unwrap()
            })
            .into();
        drop(waits);
        for heard in heard {
            assert_eq!(heard.recv_blocking(), Ok(Ended::Stopped));
        }
    }

    #[test]
    fn two_waits_for_one_session_open_one_tab() {
        let mut waits = QuitWaits::default();
        let first = never_quits();
        let one = add(&mut waits, "a", first.clone());
        let heard_first = watch(first.unwrap()).unwrap();
        let (two, replaced) = waits.add(session("a"), String::new(), never_quits());
        // The first wait went, and its thread with it.
        assert_eq!(replaced.map(|w| w.token), Some(one));
        assert_eq!(heard_first.recv_blocking(), Ok(Ended::Stopped));
        assert_eq!(waits.list.len(), 1);
        assert!(!waits.hear(one));
        assert!(waits.hear(two));
        // Waits for other sessions stay apart, each with its own look, so
        // two quits heard together both open.
        let b = add(&mut waits, "b", never_quits());
        assert!(waits.hear(b));
        assert_eq!(waits.heard(), vec![two, b]);
    }

    #[test]
    fn a_session_opened_by_hand_meanwhile_opens_no_second_tab() {
        let mut waits = QuitWaits::default();
        let token = add(&mut waits, "a", never_quits());
        // Opened by hand while it waits (Workspace::open), the wait goes.
        assert!(waits.take_session("a").is_some());
        assert!(!waits.hear(token));
        // Its process quit, but a tab runs the session already.
        let quit = on_quit(Has::Running, Holder::Free, true, true, false);
        assert_eq!(quit, Quit::Nothing);
    }

    // ctrl+shift+t, a recently closed row or undo put the closed tab back
    // asleep before asking (start_looked): that tab is what the wait starts.
    #[test]
    fn a_closed_tab_put_back_asleep_waits_and_starts() {
        assert_eq!(has(Some((7, false))), Has::Asleep(7));
        assert_eq!(begin(has(Some((7, false))), true, true), Begin::Wait);
        let quit = on_quit(Has::Asleep(7), Holder::Free, true, true, false);
        assert_eq!(quit, Quit::Start(7));
        // Its folder isn't looked at: the tab says so as it starts.
        let quit = on_quit(Has::Asleep(7), Holder::Free, false, true, false);
        assert_eq!(quit, Quit::Start(7));
        // Woken by you since, there is nothing to wait for.
        assert_eq!(begin(has(Some((7, true))), true, true), Begin::Nothing);
        assert_eq!(has(None), Has::NoTab);
    }

    #[test]
    fn with_no_window_the_wait_stays_until_one_opens() {
        let quit = on_quit(Has::NoTab, Holder::Free, true, false, false);
        assert_eq!(quit, Quit::Hold);
        let quit = on_quit(Has::Asleep(2), Holder::Free, true, false, true);
        assert_eq!(quit, Quit::Hold);
        let quit = on_quit(Has::NoTab, Holder::Free, true, true, false);
        assert_eq!(quit, Quit::Open);
    }

    // Typing in another tab or a dialog up when the process quits: the
    // session is offered in a toast, never dropped and never taking keys.
    #[test]
    fn at_work_in_kennel_the_session_is_offered_not_dropped() {
        let quit = on_quit(Has::NoTab, Holder::Free, true, true, true);
        assert_eq!(quit, Quit::Offer);
        let quit = on_quit(Has::Asleep(3), Holder::Free, true, true, true);
        assert_eq!(quit, Quit::Offer);
        let other = Holder::Folder(holding(99));
        let quit = on_quit(Has::NoTab, other.clone(), true, true, true);
        assert_eq!(quit, Quit::Offer);
        // Not at work, another process that may have it now asks again.
        let quit = on_quit(Has::NoTab, other.clone(), true, true, false);
        assert_eq!(quit, Quit::Ask(other));
        let quit = on_quit(Has::NoTab, Holder::Free, false, true, true);
        assert_eq!(quit, Quit::Gone);
        let in_tab = Holder::Named(Holding {
            tab: Some(5),
            ..holding(8)
        });
        let quit = on_quit(Has::NoTab, in_tab, true, true, true);
        assert_eq!(quit, Quit::InTab(5));
    }

    // The process can't be watched (Windows refusing SYNCHRONIZE, a kernel
    // with no pidfd): said so, not asked again with the same button.
    #[test]
    fn a_process_that_cant_be_watched_is_said_so() {
        assert_eq!(begin(Has::NoTab, false, true), Begin::CantWatch);
        assert_eq!(begin(Has::Asleep(1), false, true), Begin::CantWatch);
        assert_eq!(begin(Has::NoTab, true, true), Begin::Wait);
        // Quit already, or another took its pid: as if it just quit.
        assert_eq!(begin(Has::NoTab, false, false), Begin::Now);
        assert_eq!(begin(Has::NoTab, true, false), Begin::Now);
    }

    // The look taken after the watch began names a process by its pid: a
    // different pid, or nothing, means the one asked about went.
    #[test]
    fn the_watched_process_is_the_one_the_look_after_names() {
        let named = Holder::Named(holding(4312));
        assert!(still_holds(4312, &named));
        assert!(still_holds(4312, &Holder::Folder(holding(4312))));
        assert!(!still_holds(4312, &Holder::Free));
        assert!(!still_holds(4312, &Holder::Named(holding(4313))));
        assert!(!still_holds(4312, &Holder::Unsure { maybe: None }));
    }

    // The workspace's side, in a window that never reaches a screen: what
    // the toast, a tab opening and the window coming back do to a wait.

    fn session_in(id: &str, cwd: &str) -> Session {
        Session {
            cwd: PathBuf::from(cwd),
            ..session(id)
        }
    }

    // A wait as the question's answer leaves it, for a process that never
    // quits while the test runs (the test itself): its token and toast.
    fn waiting(h: &mut Headless, id: &str) -> (u64, u64) {
        h.window.update(|this, _, cx| {
            let exit = exit_of(std::process::id());
            this.watch_quit(
                session(id),
                "process 4312 in Ghostty".into(),
                exit,
                true,
                cx,
            );
            let wait = this.quit_waits.list.last().unwrap();
            (wait.token, wait.toast.unwrap())
        })
    }

    fn waits(h: &mut Headless) -> usize {
        h.read(|this, _, _| this.quit_waits.list.len())
    }

    fn toasts(h: &mut Headless) -> Vec<String> {
        h.read(|this, _, _| this.toasts.standing_texts())
    }

    #[test]
    fn the_wait_toasts_close_button_or_a_swipe_cancels_the_wait() {
        let mut h = Headless::new();
        let (_, serial) = waiting(&mut h, "a");
        let text = "“fix the parser” opens in a tab when process 4312 in Ghostty quits";
        assert_eq!(toasts(&mut h), [text]);
        h.window
            .update(|this, _, cx| this.dismiss_by_hand(serial, cx));
        assert_eq!(waits(&mut h), 0);
        assert!(toasts(&mut h).is_empty());
        let (_, serial) = waiting(&mut h, "b");
        h.window
            .update(|this, _, cx| this.throw_toast(serial, -2000., cx));
        assert_eq!(waits(&mut h), 0);
        // Its Cancel too.
        let (token, _) = waiting(&mut h, "c");
        h.window.update(|this, _, _| this.stop_waiting(token));
        assert_eq!(waits(&mut h), 0);
    }

    #[test]
    fn opening_the_session_meanwhile_ends_its_wait_and_toast() {
        let mut h = Headless::new();
        waiting(&mut h, "a");
        waiting(&mut h, "b");
        h.window
            .update(|this, _, cx| this.opened_while_waiting("a", cx));
        let left = h.read(|this, _, _| {
            let ids = this.quit_waits.list.iter();
            ids.map(|w| w.session.id.clone()).collect::<Vec<_>>()
        });
        assert_eq!(left, ["b"]);
        assert_eq!(toasts(&mut h).len(), 1);
        // Every way a tab opens a session goes through Workspace::open,
        // which ends the wait before anything else.
        let tabs = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/ui/tabs.rs"))
            .unwrap();
        let open = tabs
            .split("pub fn open(&mut self, session: &Session")
            .nth(1)
            .unwrap();
        let first = open.lines().take(4).collect::<String>();
        assert!(
            first.contains("self.opened_while_waiting(&session.id, cx);"),
            "{first}"
        );
    }

    // The process quit while the window was closed (in the tray): the
    // wait holds, and the look runs again once the window is back.
    #[test]
    fn a_quit_heard_with_the_window_closed_settles_when_it_comes_back() {
        let mut h = Headless::new();
        let gone = session_in("a", "/nonexistent/kennel-when-quits-test");
        h.window.update(|this, _, cx| {
            this.window = None;
            this.watch_quit(gone, "process 4312 in Ghostty".into(), None, false, cx);
        });
        h.wait(Duration::ZERO);
        assert_eq!(waits(&mut h), 1);
        assert!(toasts(&mut h).is_empty());
        h.window.update(|this, window, cx| this.attach(window, cx));
        h.wait(Duration::ZERO);
        assert_eq!(waits(&mut h), 0);
        let said = toasts(&mut h);
        assert!(
            said.iter().any(|t| t.ends_with("isn't there any more")),
            "{said:?}"
        );
    }

    // Typed or clicked in the last three seconds, or a dialog up: a quit
    // offers the session in a toast instead of taking the keys.
    #[test]
    fn you_are_at_work_for_three_seconds_after_input() {
        let mut h = Headless::new();
        h.window.update(|this, _, _| {
            this.overlay = None;
            this.saw_input();
            let now = Instant::now();
            assert!(this.at_work(now));
            assert!(this.at_work(now + Duration::from_secs(2)));
            assert!(!this.at_work(now + Duration::from_secs(4)));
        });
    }

    #[test]
    fn only_a_process_outside_kennel_is_offered_a_wait() {
        assert!(holding_of(&Holder::Free).is_none());
        assert!(holding_of(&Holder::Unsure { maybe: None }).is_none());
        let unsure = Holder::Unsure {
            maybe: Some(holding(7)),
        };
        assert_eq!(holding_of(&unsure).map(|h| h.pid), Some(7));
        let in_tab = Holding {
            tab: Some(9),
            ..holding(7)
        };
        assert!(holding_of(&Holder::Named(in_tab)).is_none());
    }
}
