//! A look before a sleeping claude or codex tab wakes on its session: you
//! may have resumed it in a terminal while the tab slept, or its program
//! may have outlived kennel's last crash, and two programs writing one
//! transcript corrupt it. Waking a tab, waking several (wake_all and the
//! toasts' "Wake them"), "Continue them" for turns cut off (turns.rs) and
//! the tab kennel starts on at launch read the processes off the UI thread
//! first (platform::wake_holder, which counts only firm signs). The tabs
//! nothing else has start once that first read is done; the rest are
//! asked about in one question, whose "Wake Anyway" starts them without
//! another look (wake_now). While a tab is looked at it shows as starting.

use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime};

use gpui_kit::*;
use kennel::launch::{self, Hold, Roots};
use kennel::provider::Provider;
use kennel::sessions::Session;
use kennel::text::fit;

use super::elsewhere::{give_way, in_tab_text, program, put_back, went_on};
use super::toasts::{Act, Note};
use super::workspace::Workspace;
use crate::app::{Confirm, Held, Tab};
use crate::platform::{self, Holder, Holding, OwnTabs, Running, Waking};

// The tab's own program can be on its way out this long after it stopped,
// outside kennel's processes by then: npm's codex leaves the real codex
// behind for a moment. A look that finds a holder this soon looks again.
const DYING: Duration = Duration::from_secs(3);
const AGAIN: Duration = Duration::from_millis(100);
// What a tab's program writes as it stops lands this soon after, and is
// not another program's work.
const LAST_WRITES: Duration = Duration::from_secs(10);

// When kennel started: a session written since by something other than a
// tab is being worked on elsewhere.
pub struct WakeLooks {
    started: SystemTime,
}

impl WakeLooks {
    pub fn new() -> WakeLooks {
        WakeLooks {
            started: SystemTime::now(),
        }
    }
}

// Who asked for the wake: you; "Continue them", which continues the tabs
// that start; or kennel starting on its active tab, which never stays
// asleep for a key you pressed or a dialog that came up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum By {
    You,
    Continue,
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
    // What keeps a claude tab on its own session rather than the one its
    // /clear went on in (Kennel::hold), as its launch goes by.
    hold: Hold,
    // Before this, writes to its transcript were the tab's own.
    since: SystemTime,
    // When its program last stopped in this run, on the monotonic clock
    // (a wall clock stepped back would keep the look waiting), and as which
    // process.
    stopped: Option<Instant>,
    was: Option<u32>,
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

// One tab's session as read, with the ids its command line may name and
// whether it was written since the tab ran.
struct Read {
    session: Session,
    ids: Vec<String>,
    written: bool,
}

// The session the tab resumes. Off the UI thread: it stats the transcript.
// A claude tab wakes into the newest session that continues its own, unless
// it is held back on its own (launch::claude_writes, as Kennel::starting
// goes by), so that one's transcript is the one written.
fn session_of(asked: &Asked) -> Read {
    let mut ids = vec![asked.session.clone()];
    if asked.provider == Provider::Claude {
        let writes = launch::claude_writes(&asked.roots, &asked.session, &asked.hold);
        if writes != asked.session {
            ids.push(writes);
        }
    }
    let on = ids[ids.len() - 1].clone();
    let mut session = put_back(
        &asked.roots,
        asked.provider,
        on.clone(),
        asked.cwd.clone(),
        asked.title.clone(),
    );
    // sessions::find has nothing for a transcript without a first prompt
    // yet, but whether it was written, and which file codex holds open,
    // go by the file itself.
    if session.path.as_os_str().is_empty()
        && let Some(path) = transcript(asked, &on)
        && let Ok(modified) = std::fs::metadata(&path).and_then(|m| m.modified())
    {
        session.path = path;
        session.modified = modified;
    }
    // The tab's own id, the one the tab and its question go by.
    session.id = asked.session.clone();
    let written = session.modified > asked.since;
    Read {
        session,
        ids,
        written,
    }
}

// Where session `id`'s transcript is, if it has one.
fn transcript(asked: &Asked, id: &str) -> Option<PathBuf> {
    match asked.provider {
        Provider::Claude => launch::claude_transcript(&asked.roots, id),
        Provider::Codex => kennel::sessions::rollout_anywhere(&asked.roots.codex, id),
        Provider::Shell => None,
    }
}

// Whether to look again: something may have the session, and the tab's
// own program stopped too lately to be sure it isn't that.
fn look_again(holder: &Holder, stopped: Option<Instant>, now: Instant) -> bool {
    *holder != Holder::Free && stopped.is_some_and(|at| now < at + DYING)
}

// The tabs one look is at: each one's session as read, and what the last
// round of it found. Each round reads the processes once for all of them.
struct Look {
    tabs: Vec<(Asked, Read, Holder)>,
}

type Round<'a> = dyn FnMut(&[(&Asked, &Read)]) -> Vec<Holder> + 'a;

impl Look {
    // Reads every tab's session, then looks once.
    fn first(asked: Vec<Asked>, round: &mut Round) -> Look {
        let read: Vec<Read> = asked.iter().map(session_of).collect();
        let holders = round(&asked.iter().zip(&read).collect::<Vec<_>>());
        let tabs = (asked.into_iter().zip(read).zip(holders))
            .map(|((a, r), h)| (a, r, h))
            .collect();
        Look { tabs }
    }

    // The tabs nothing else has, out of the look: they start at once,
    // whatever the rest wait for.
    fn take_free(&mut self) -> Vec<Found> {
        let (free, held) = std::mem::take(&mut self.tabs)
            .into_iter()
            .partition(|(_, _, holder)| *holder == Holder::Free);
        self.tabs = held;
        found(free)
    }

    // Whether any tab's holder may be its own program dying, at `now`.
    fn again(&self, now: Instant) -> bool {
        (self.tabs.iter()).any(|(asked, _, holder)| look_again(holder, asked.stopped, now))
    }

    // Looks again at those tabs.
    fn relook(&mut self, now: Instant, round: &mut Round) {
        let again: Vec<usize> = (0..self.tabs.len())
            .filter(|&i| look_again(&self.tabs[i].2, self.tabs[i].0.stopped, now))
            .collect();
        let some: Vec<(&Asked, &Read)> = again
            .iter()
            .map(|&i| (&self.tabs[i].0, &self.tabs[i].1))
            .collect();
        let holders = round(&some);
        for (i, holder) in again.into_iter().zip(holders) {
            self.tabs[i].2 = holder;
        }
    }

    fn done(self) -> Vec<Found> {
        found(self.tabs)
    }
}

fn found(tabs: Vec<(Asked, Read, Holder)>) -> Vec<Found> {
    (tabs.into_iter())
        .map(|(asked, read, holder)| Found {
            id: asked.id,
            session: read.session,
            holder,
        })
        .collect()
}

// One round: the processes read once, each tab looked at in them.
fn round_with(
    running: Option<&[Running]>,
    tabs: &OwnTabs,
    looks: &[(&Asked, &Read)],
) -> Vec<Holder> {
    looks
        .iter()
        .map(|(asked, read)| {
            let session = &read.session;
            let waking = Waking {
                program: program(session.provider),
                ids: &read.ids,
                folder: &session.cwd,
                written: read.written,
                was: asked.was,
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
    // Another of kennel's tabs has it, the one with this first process
    // (Holding::tab, not the process that has it, which may be under it).
    pub in_tab: Vec<(u64, u32)>,
    pub ask: Asking,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(super) enum Asking {
    #[default]
    Nothing,
    // One question for all of them, with what may have each one's session.
    Now(Vec<(u64, Holder)>),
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
            Holder::Named(Holding { tab: Some(tab), .. }) => plan.in_tab.push((f.id, *tab)),
            holder => held.push((f.id, holder.clone())),
        }
    }
    plan.ask = match held.len() {
        0 => Asking::Nothing,
        _ if moved_on => Asking::Later(held.into_iter().map(|(id, _)| id).collect()),
        _ => Asking::Now(held),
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

// The toast for tabs whose look ended with the window closed, which they
// start in.
pub(super) fn closed_text(names: &[String]) -> String {
    match names {
        [name] => format!(
            "“{}” is still asleep: the window closed before it woke",
            fit(name, 30)
        ),
        names => format!(
            "{} tabs are still asleep: the window closed before they woke",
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

    // Starts the tab without a look: "Wake Anyway", and a tab the look
    // found nothing else has.
    pub(super) fn wake_now(&mut self, id: u64, window: &mut Window, cx: &mut Context<Workspace>) {
        if self.kennel.by_id(id).is_some_and(Tab::awake) {
            return;
        }
        if let Some(index) = self.kennel.index_of(id) {
            self.start(index, false, window, cx);
        }
    }

    // A tab the look starts. "Continue them" continues only one that did.
    fn woke(&mut self, id: u64, by: By, window: &mut Window, cx: &mut Context<Workspace>) {
        self.wake_now(id, window, cx);
        if by == By::Continue {
            let running = self.kennel.by_id(id).is_some_and(|t| t.running());
            self.turns.woken(id, running);
        }
    }

    // A tab the look leaves asleep, for now or for an answer: one woken
    // after that gets no continue.
    fn left_asleep(&mut self, id: u64, by: By) {
        if by == By::Continue {
            self.turns.woken(id, false);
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
        // A wake of one tab shows the tab that has its session; one of
        // several says so in a toast, whichever round of the look finds it.
        let one = ids.len() == 1;
        let mut asked = Vec::new();
        for &id in ids {
            let Some(tab) = self.kennel.by_id(id).filter(|t| !t.awake()) else {
                continue;
            };
            // Being looked at already: that look decides.
            if tab.waking {
                self.left_asleep(id, by);
                continue;
            }
            if !needs_look(tab) {
                self.woke(id, by, window, cx);
                continue;
            }
            let stopped = tab.stopped;
            asked.push(Asked {
                id,
                provider: tab.spec.provider,
                session: tab.spec.session.clone().unwrap_or_default(),
                cwd: tab.spec.cwd.clone(),
                title: tab.name(),
                roots: self.kennel.tab_roots(tab),
                hold: self.kennel.hold(id),
                since: since(stopped.map(|s| s.at), started),
                stopped: stopped.map(|s| s.when),
                was: stopped.and_then(|s| s.pid),
            });
        }
        if asked.is_empty() {
            return;
        }
        for a in &asked {
            if let Some(tab) = self.kennel.by_id_mut(a.id) {
                tab.waking = true;
            }
        }
        cx.notify();
        let clicked = Instant::now();
        let tabs = self.own_tabs(cx);
        cx.spawn(async move |this, cx| {
            let mut look = cx
                .background_spawn(async move {
                    Look::first(asked, &mut |looks| {
                        round_with(platform::process::running().as_deref(), &tabs, looks)
                    })
                })
                .await;
            let free = look.take_free();
            if !free.is_empty()
                && (this.update(cx, |this, cx| this.looked(free, by, one, clicked, cx))).is_err()
            {
                return;
            }
            while look.again(Instant::now()) {
                cx.background_executor().timer(AGAIN).await;
                // Tabs started since are tabs now, not strangers.
                let Ok(tabs) = this.update(cx, |this, cx| this.own_tabs(cx)) else {
                    return;
                };
                look = cx
                    .background_spawn(async move {
                        look.relook(Instant::now(), &mut |looks| {
                            round_with(platform::process::running().as_deref(), &tabs, looks)
                        });
                        look
                    })
                    .await;
            }
            let rest = look.done();
            if !rest.is_empty() {
                let _ = this.update(cx, |this, cx| this.looked(rest, by, one, clicked, cx));
            }
        })
        .detach();
    }

    // A look's tabs, back on the UI thread: in the window, they start or
    // are asked about; with the window closed meanwhile, which they start
    // in, a toast that waits for it offers them again.
    fn looked(
        &mut self,
        found: Vec<Found>,
        by: By,
        one: bool,
        clicked: Instant,
        cx: &mut Context<Workspace>,
    ) {
        for f in &found {
            if let Some(tab) = self.kennel.by_id_mut(f.id) {
                tab.waking = false;
            }
        }
        cx.notify();
        if self.has_window() {
            self.if_shown(cx, move |this, window, cx| {
                this.looked_at(found, by, one, clicked, window, cx)
            });
            return;
        }
        let ids: Vec<u64> = (found.iter())
            .map(|f| f.id)
            .filter(|&id| self.kennel.by_id(id).is_some_and(|t| !t.awake()))
            .collect();
        for &id in &ids {
            self.left_asleep(id, by);
        }
        if ids.is_empty() {
            return;
        }
        let names: Vec<String> = (ids.iter())
            .filter_map(|&id| self.kennel.by_id(id).map(Tab::name))
            .collect();
        self.hold_toasts(true, cx);
        self.notice(Note::Info, closed_text(&names), Some(Act::Wake(ids)), cx);
    }

    fn looked_at(
        &mut self,
        found: Vec<Found>,
        by: By,
        one: bool,
        clicked: Instant,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        // Closed, or woken some other way, while kennel looked.
        let (found, gone): (Vec<Found>, Vec<Found>) =
            (found.into_iter()).partition(|f| self.kennel.by_id(f.id).is_some_and(|t| !t.awake()));
        for f in gone {
            if !self.kennel.by_id(f.id).is_some_and(|t| t.running()) {
                self.left_asleep(f.id, by);
            }
        }
        let typed = self.input_since(clicked);
        let moved_on = by != By::Launch && went_on(typed, self.overlay.as_ref());
        let plan = plan(&found, moved_on);
        for &id in &plan.start {
            self.woke(id, by, window, cx);
        }
        for &(id, first) in &plan.in_tab {
            self.left_asleep(id, by);
            let Some(f) = found.iter().find(|f| f.id == id) else {
                continue;
            };
            if one {
                self.show_holding_tab(first, &f.session, moved_on, window, cx);
            } else {
                let tab = self.tab_with_pid(first, cx);
                self.toast(in_tab_text(&f.session, tab.as_deref()), false, cx);
            }
        }
        match plan.ask {
            Asking::Nothing => {}
            Asking::Now(held) => {
                let held: Vec<Held> = (held.into_iter())
                    .filter_map(|(id, holder)| {
                        let f = found.iter().find(|f| f.id == id)?;
                        Some(Held {
                            tab: id,
                            session: f.session.clone(),
                            holder,
                        })
                    })
                    .collect();
                for h in &held {
                    self.left_asleep(h.tab, by);
                }
                give_way(self);
                self.confirm(Confirm::WakeElsewhere(held), window, cx);
            }
            Asking::Later(ids) => {
                for &id in &ids {
                    self.left_asleep(id, by);
                }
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
    use std::path::PathBuf;
    use std::time::{Duration, Instant, SystemTime};

    use kennel::launch::{Hold, Roots};
    use kennel::provider::Provider;

    use super::{
        AGAIN, Asked, Asking, DYING, Found, LAST_WRITES, Look, Read, closed_text, later_text, plan,
        put_back, round_with, session_of, since,
    };
    use crate::platform::{self, Holder, Holding, OwnTabs};

    const ID: &str = "0b9c2f1e-6a4d-4c3b-9e8f-1a2b3c4d5e6f";

    fn asked(id: u64, stopped: Option<Instant>) -> Asked {
        Asked {
            id,
            provider: Provider::Claude,
            session: ID.into(),
            cwd: "/work/app".into(),
            title: "app".into(),
            roots: Roots::home(std::path::Path::new("/nonexistent-kennel-home")),
            hold: Hold::default(),
            since: SystemTime::UNIX_EPOCH,
            stopped,
            was: None,
        }
    }

    fn by(pid: u32, tab: Option<u32>) -> Holding {
        Holding {
            pid,
            tab,
            terminal: None,
            cwd: None,
            newest: false,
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
            found(4, folder.clone()),
        ];
        let plan = plan(&batch, false);
        assert_eq!(plan.start, vec![1, 3]);
        assert_eq!(plan.ask, Asking::Now(vec![(2, named.clone()), (4, folder)]));
        // One held tab is asked about with what may have it.
        let one = super::plan(&[found(1, Holder::Free), found(2, named.clone())], false);
        assert_eq!(one.ask, Asking::Now(vec![(2, named)]));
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
    fn tabs_looked_at_while_the_window_closed_are_offered_again() {
        assert_eq!(
            closed_text(&["api fix".into()]),
            "“api fix” is still asleep: the window closed before it woke"
        );
        assert_eq!(
            closed_text(&["a".into(), "b".into(), "c".into()]),
            "3 tabs are still asleep: the window closed before they woke"
        );
    }

    #[test]
    fn a_session_another_tab_reports_shows_that_tab() {
        let plan = plan(&[found(1, Holder::Named(by(77, Some(77))))], false);
        assert_eq!(plan.in_tab, vec![(1, 77)]);
        assert!(plan.start.is_empty());
        assert_eq!(plan.ask, Asking::Nothing);
        // A claude typed into shell tab 30 runs as 31: tab 30 is shown,
        // by its first process, which is what the views go by.
        let typed = super::plan(&[found(1, Holder::Named(by(31, Some(30))))], false);
        assert_eq!(typed.in_tab, vec![(1, 30)]);
    }

    const S1: &str = "11111111-6a4d-4c3b-9e8f-1a2b3c4d5e6f";
    const S2: &str = "22222222-6a4d-4c3b-9e8f-1a2b3c4d5e6f";

    fn write_claude(home: &std::path::Path, id: &str, lines: &[serde_json::Value]) -> PathBuf {
        let path = home.join(format!(".claude/projects/-work-app/{id}.jsonl"));
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let text: String = lines.iter().map(|l| format!("{l}\n")).collect();
        std::fs::write(&path, text).unwrap();
        path
    }

    fn prompt(id: &str) -> serde_json::Value {
        serde_json::json!({
            "type": "user", "sessionId": id, "cwd": "/work/app",
            "message": {"role": "user", "content": "fix it"},
        })
    }

    // A tab opened on S1 from "Earlier sessions", whose /clear went on in
    // S2 that tab 30 runs, is held back on S1 at launch (Kennel::hold), so
    // the look is at S1: tab 30 on S2 doesn't have it.
    #[test]
    fn a_tab_held_back_on_its_own_session_is_looked_at_on_that_one() {
        let home = tempfile::tempdir().unwrap();
        let cont = serde_json::json!({
            "type": "continued-in", "sessionId": S1, "continuedInSessionId": S2,
        });
        let s1 = write_claude(home.path(), S1, &[prompt(S1), cont]);
        write_claude(home.path(), S2, &[prompt(S2)]);
        let at = |hold| Asked {
            session: S1.into(),
            roots: Roots::home(home.path()),
            hold,
            // Nothing written since the tab ran: only a firm sign counts.
            since: SystemTime::now() + Duration::from_secs(3600),
            ..asked(1, None)
        };
        let held = at(Hold {
            from: None,
            others: vec![S2.into()],
        });
        let read = session_of(&held);
        assert_eq!(read.ids, vec![S1.to_string()]);
        assert_eq!(read.session.path, s1);
        // Tab 30 reports S2, and a claude in the folder names it.
        let tabs = OwnTabs {
            kennel: 1,
            on: [(30, S2.to_string())].into(),
            ..OwnTabs::default()
        };
        let other = platform::Running {
            pid: 40,
            ppid: 2,
            name: "claude".into(),
            args: Some(vec!["claude".into(), "--resume".into(), S2.into()]),
            cwd: Some("/work/app".into()),
        };
        let running = [other];
        assert_eq!(
            round_with(Some(&running), &tabs, &[(&held, &read)]),
            vec![Holder::Free]
        );
        // Followed on, as it is with nothing holding it, it is S2's.
        let free = at(Hold::default());
        let read = session_of(&free);
        assert_eq!(read.ids, vec![S1.to_string(), S2.to_string()]);
        let holder = round_with(Some(&running), &tabs, &[(&free, &read)]);
        assert!(matches!(&holder[0], Holder::Named(h) if h.tab == Some(30)));
    }

    // A transcript with no prompt yet, which sessions::find doesn't read,
    // still counts as written by its own time.
    #[test]
    fn a_transcript_with_no_prompt_yet_still_counts_as_written() {
        let home = tempfile::tempdir().unwrap();
        let line = serde_json::json!({"type": "system", "sessionId": ID, "cwd": "/work/app"});
        let path = write_claude(home.path(), ID, &[line]);
        let read = session_of(&Asked {
            roots: Roots::home(home.path()),
            ..asked(1, None)
        });
        assert_eq!(read.session.path, path);
        assert!(read.written);
        assert_eq!(read.session.id, ID);
    }

    // The wait for the tab's own dying program goes by the monotonic
    // clock, so a wall clock stepped back after it stopped can't stretch it.
    #[test]
    fn the_wait_for_a_dying_program_ignores_the_wall_clock() {
        let named = Holder::Named(by(90, None));
        let stopped = Instant::now();
        assert!(super::look_again(&named, Some(stopped), stopped));
        assert!(!super::look_again(&named, Some(stopped), stopped + DYING));
        assert!(!super::look_again(&Holder::Free, Some(stopped), stopped));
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
        let read = session_of(&at(written_at - Duration::from_secs(1)));
        assert!(read.written);
        assert_eq!(read.session.id, ID);
        assert_eq!(read.session.path, path);
        assert_eq!(read.ids, vec![ID.to_string()]);
        assert!(!session_of(&at(written_at + Duration::from_secs(1))).written);
        // Never written: nothing to go by, so not written.
        let gone = session_of(&asked(1, None));
        assert!(!gone.written);
        assert_eq!(gone.session.id, ID);
    }

    // Each round's holders, the same for every tab it is asked about.
    fn rounds(holder: impl Fn(usize) -> Holder) -> impl FnMut(&[(&Asked, &Read)]) -> Vec<Holder> {
        let mut round = 0;
        move |looks| {
            round += 1;
            looks.iter().map(|_| holder(round)).collect()
        }
    }

    // The tab's own program, slept and woken at once, is still on its way
    // out at the first look (npm's codex, outside kennel by then); the
    // look waits for it rather than ask or say "try again".
    #[test]
    fn the_tabs_own_dying_program_is_waited_out_not_asked_about() {
        let t0 = Instant::now();
        let mut round = rounds(|n| match n > 3 {
            true => Holder::Free,
            false => Holder::Named(by(90, None)),
        });
        let mut look = Look::first(vec![asked(1, Some(t0))], &mut round);
        assert!(look.take_free().is_empty());
        let mut now = t0;
        let mut looks = 1;
        while look.again(now) {
            now += AGAIN;
            look.relook(now, &mut round);
            looks += 1;
        }
        assert_eq!(looks, 4);
        let found = look.done();
        assert_eq!(found[0].holder, Holder::Free);
        assert_eq!(found[0].session.id, ID);
    }

    // The tabs nothing else has start after the first read, without
    // waiting for one held by what may be its own program dying.
    #[test]
    fn free_tabs_start_before_the_held_ones_are_looked_at_again() {
        let t0 = Instant::now();
        let mut first = true;
        let mut round = |looks: &[(&Asked, &Read)]| {
            let holders = (looks.iter())
                .map(|(a, _)| match (first, a.id) {
                    (true, 2) => Holder::Named(by(90, None)),
                    _ => Holder::Free,
                })
                .collect();
            first = false;
            holders
        };
        let mut look = Look::first(vec![asked(1, None), asked(2, Some(t0))], &mut round);
        let free: Vec<u64> = look.take_free().iter().map(|f| f.id).collect();
        assert_eq!(free, vec![1]);
        assert!(look.again(t0));
        look.relook(t0, &mut round);
        assert!(!look.again(t0));
        let rest = look.done();
        assert_eq!((rest.len(), rest[0].id), (1, 2));
        assert_eq!(rest[0].holder, Holder::Free);
    }

    #[test]
    fn a_holder_that_outlasts_the_dying_time_is_asked_about() {
        let t0 = Instant::now();
        let mut round = rounds(|_| Holder::Named(by(90, None)));
        let mut look = Look::first(vec![asked(1, Some(t0)), asked(2, None)], &mut round);
        let mut now = t0;
        let mut looks = 1;
        while look.again(now) {
            now += Duration::from_secs(1);
            look.relook(now, &mut round);
            looks += 1;
        }
        // The first look, then one a second until DYING is up.
        assert_eq!(looks, 1 + DYING.as_secs() as usize);
        assert!(
            look.done()
                .iter()
                .all(|f| f.holder == Holder::Named(by(90, None)))
        );
    }

    // A tab that never ran in this run, or one slept long ago, is looked at
    // once: the normal wake adds one read of the processes, nothing more.
    #[test]
    fn a_look_with_nothing_dying_reads_the_processes_once() {
        let long_ago = Instant::now() - Duration::from_secs(60);
        let mut round = rounds(|_| Holder::Named(by(90, None)));
        let look = Look::first(vec![asked(1, None), asked(2, Some(long_ago))], &mut round);
        assert!(!look.again(Instant::now()));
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
            let look = Look::first(vec![asked(1, None), asked(2, None)], &mut |looks| {
                round_with(platform::process::running().as_deref(), &tabs, looks)
            });
            let found = look.done();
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
