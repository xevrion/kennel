use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime};

use gpui_kit::*;
use kennel::launch::Roots;
use kennel::provider::Provider;
use kennel::state::{self, MidTurn};
use kennel::term::Activity;
use kennel::turn::{self, Call, Ending};

use super::controls::{TOOLTIP_DELAY, tooltip};
use super::style::{Type, TypeExt};
use super::toasts::{Act, Note};
use super::workspace::Workspace;
use crate::app::Tab;
use crate::attention::What;
use crate::notify::News;
use crate::resume_at::CONTINUE;
use crate::turns::{self, Asked, Next};
use crate::usage;

// What a waiting agent asks, and the turns cut off when kennel last
// stopped (turns.rs has the words, kennel::turn reads the transcripts).
// Both read only the end of a transcript, off the UI thread, and only when
// something happens: a tab starts waiting, or kennel starts. Nothing here
// runs while the app is idle.

// A question can show before claude's transcript has the call it is about:
// a first read that finds nothing is tried once more this much later.
const READ_AGAIN: Duration = Duration::from_millis(300);
// A tab woken to continue gets this long after its first output for its
// agent to say it is free; ui/who_wrote.rs waits the same for its question.
const SETTLE: Duration = Duration::from_millis(1500);

#[derive(Default)]
pub struct Turns {
    // What mid-turn.json holds, so it is written only when that changes.
    written: Vec<MidTurn>,
    // The transcript reads for tabs that just started waiting, by tab.
    asking: HashMap<u64, Task<()>>,
    // Tabs woken to be continued, with the wait for their prompt once their
    // program is up.
    continuing: HashMap<u64, Option<Task<()>>>,
}

impl Workspace {
    // Keeps mid-turn.json to the sessions whose agents work or wait on you
    // now, so the next start knows which turns a crash, a power cut or a
    // quit cut off. Called from sync_awake, which runs whenever a tab's
    // activity may have changed; on quit nothing calls it after the tabs
    // stop, so the file keeps the turns the quit cut off.
    pub(super) fn sync_mid_turn(&mut self) {
        let tabs = self.kennel.tabs.iter();
        let now = turns::mid_turn(tabs.map(|t| (&t.spec, t.running(), t.activity)));
        if now == self.turns.written {
            return;
        }
        if let Err(err) = state::save_mid_turn(self.kennel.state_dir(), &now) {
            eprintln!("kennel-desktop: could not note the turns in progress: {err}");
        }
        self.turns.written = now;
    }

    // A tab started waiting on you. For claude the notification waits for
    // a look at the transcript, a few milliseconds, so it can say what is
    // asked; when that is unclear it says what it always did.
    pub(super) fn announce_waiting(&mut self, id: u64, cx: &mut Context<Workspace>) {
        let Some(tab) = self.kennel.by_id(id) else {
            return;
        };
        let claude = tab.spec.provider == Provider::Claude && tab.spec.agent.is_none();
        let Some(session) = tab.spec.session.clone().filter(|_| claude) else {
            self.announce(id, News::Waiting, cx);
            return;
        };
        let roots = self.kennel.roots(tab.spec.folder.as_deref());
        let (cwd, home, since) = (tab.spec.cwd.clone(), self.kennel.home.clone(), tab.changed);
        let task = cx.spawn(async move |this, cx| {
            let read =
                |roots: Roots, session: String| async move { read_pending(&roots, &session) };
            let mut call = cx
                .background_spawn(read(roots.clone(), session.clone()))
                .await;
            if call.is_none() {
                cx.background_executor().timer(READ_AGAIN).await;
                call = cx.background_spawn(read(roots, session)).await;
            }
            let asked = call.map(|call| turns::asked(&call, &cwd, &home));
            let _ = this.update(cx, |this, cx| this.heard_asked(id, since, asked, cx));
        });
        self.turns.asking.insert(id, task);
    }

    // `since` is when the tab started waiting: answered or asking again by
    // now, what was read is about a question that is gone.
    fn heard_asked(
        &mut self,
        id: u64,
        since: Instant,
        asked: Option<Asked>,
        cx: &mut Context<Workspace>,
    ) {
        self.turns.asking.remove(&id);
        let Some(tab) = self.kennel.by_id_mut(id) else {
            return;
        };
        if tab.activity != Activity::Blocked || tab.changed != since {
            return;
        }
        let who = tab.spec.label().to_string();
        tab.asked = asked.clone();
        let body = match asked {
            Some(asked) => {
                let body = format!("{who} {}", asked.says);
                self.attention.detail(id, What::Waiting, asked.says);
                body
            }
            None => News::Waiting.text(&who),
        };
        self.announce_with(id, News::Waiting, body, cx);
        cx.notify();
    }

    // In place of the path on a row's second line: what its agent waits on
    // you for, or what it was doing when its turn was cut off. The tooltip
    // holds it whole.
    pub(super) fn row_turn(&self, tab: &Tab, color: Hsla) -> Option<AnyElement> {
        let text = match (&tab.asked, &tab.cut_off) {
            (Some(asked), _) if tab.activity == Activity::Blocked => asked.row.clone(),
            (_, Some(cut)) => cut.clone(),
            _ => return None,
        };
        Some(
            div()
                .id(("row-turn", tab.id))
                .flex_1()
                .min_w_0()
                .truncate()
                .typ(Type::Small)
                .text_color(color)
                .tooltip(tooltip(text.clone(), None))
                .tooltip_show_delay(TOOLTIP_DELAY)
                .child(text)
                .into_any_element(),
        )
    }

    // As kennel starts, with what mid-turn.json said the last run left
    // going. The ones the transcript says were cut off get a line on their
    // row, an inbox entry and one toast that offers to continue them.
    // Finished, unclear and asked turns are left as they are.
    pub(super) fn offer_continue(&mut self, left: Vec<MidTurn>, cx: &mut Context<Workspace>) {
        let asks: Vec<(u64, Roots, MidTurn, PathBuf)> = left
            .into_iter()
            .filter_map(|turn| {
                let tab = self.kennel.tabs.iter().find(|t| {
                    t.spec.agent.is_none()
                        && t.spec.provider == turn.provider
                        && t.spec.session.as_deref() == Some(turn.session.as_str())
                })?;
                let roots = self.kennel.roots(tab.spec.folder.as_deref());
                Some((tab.id, roots, turn, tab.spec.cwd.clone()))
            })
            .collect();
        if asks.is_empty() {
            return;
        }
        let home = self.kennel.home.clone();
        cx.spawn(async move |this, cx| {
            let found = cx
                .background_spawn(async move {
                    let ending = |roots: &Roots, turn: &MidTurn| {
                        let path = turn::transcript(roots, turn.provider, &turn.session)?;
                        match turn::ending(turn.provider, &path) {
                            Ending::CutOff(call) => Some(call),
                            _ => None,
                        }
                    };
                    asks.into_iter()
                        .filter_map(|(id, roots, turn, cwd)| {
                            let call = ending(&roots, &turn)?;
                            Some((id, turns::doing(call.as_ref(), &cwd, &home)))
                        })
                        .collect::<Vec<_>>()
                })
                .await;
            let _ = this.update(cx, |this, cx| this.cut_off_found(found, cx));
        })
        .detach();
    }

    fn cut_off_found(&mut self, found: Vec<(u64, Option<String>)>, cx: &mut Context<Workspace>) {
        let (mut named, mut ids) = (Vec::new(), Vec::new());
        for (id, doing) in found {
            let Some(tab) = self.kennel.by_id_mut(id) else {
                continue;
            };
            // The tab kennel starts on may be at work again already.
            if tab.activity == Activity::Working {
                continue;
            }
            tab.cut_off = Some(turns::cut_off_row(doing.as_deref()));
            named.push((tab.name(), doing.clone()));
            ids.push(id);
            let (now, wall) = (Instant::now(), SystemTime::now());
            self.attention.record(id, What::CutOff, false, now, wall);
            if let Some(doing) = doing {
                self.attention.detail(id, What::CutOff, doing);
            }
        }
        if ids.is_empty() {
            return;
        }
        self.notice(
            Note::Away,
            turns::offer(&named),
            Some(Act::Continue(ids)),
            cx,
        );
    }

    // The toast's "Continue them": each tab still cut off wakes, and gets
    // continue once its agent says it is free. A tab you took over since,
    // one at work again, or one that comes back waiting on you, gets none.
    pub(super) fn continue_cut_off(
        &mut self,
        ids: Vec<u64>,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        for id in ids {
            let Some(tab) = self.kennel.by_id(id).filter(|t| t.cut_off.is_some()) else {
                continue;
            };
            let running = tab.running();
            let started = tab.run().is_some_and(|run| run.started);
            let reported = tab.view().is_some_and(|view| view.read(cx).reported());
            match turns::on_asked(running, started, tab.activity, reported) {
                Next::Send => self.send_continue(id, cx),
                Next::Wait => {
                    self.turns.continuing.insert(id, None);
                    if !running {
                        self.wake(id, window, cx);
                        // It could not start: nothing is left to continue,
                        // and waking it later by hand must not do it.
                        if !self.kennel.by_id(id).is_some_and(|t| t.running()) {
                            self.turns.continuing.remove(&id);
                        }
                    } else if started {
                        self.settle_continue(id, cx);
                    }
                }
                Next::Type | Next::Drop => {}
            }
        }
    }

    // The tab's program printed its first output.
    pub(super) fn continue_when_started(&mut self, id: u64, cx: &mut Context<Workspace>) {
        if self.turns.continuing.contains_key(&id) {
            self.settle_continue(id, cx);
        }
    }

    fn settle_continue(&mut self, id: u64, cx: &mut Context<Workspace>) {
        let task = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SETTLE).await;
            let _ = this.update(cx, |this, cx| this.continue_settled(id, cx));
        });
        if let Some(slot) = self.turns.continuing.get_mut(&id) {
            *slot = Some(task);
        }
    }

    // A status report from a tab to be continued: free, it goes in now.
    pub(super) fn continue_heard(
        &mut self,
        id: u64,
        activity: Activity,
        cx: &mut Context<Workspace>,
    ) {
        if !self.turns.continuing.contains_key(&id) {
            return;
        }
        match turns::on_report(activity) {
            Next::Send => self.send_continue(id, cx),
            _ => self.continue_stopped(id),
        }
    }

    fn continue_settled(&mut self, id: u64, cx: &mut Context<Workspace>) {
        if self.turns.continuing.remove(&id).is_none() {
            return;
        }
        let Some(tab) = self.kennel.by_id(id) else {
            return;
        };
        let Some(view) = tab.view().cloned() else {
            return;
        };
        match turns::on_settled(tab.activity, view.read(cx).reported()) {
            Next::Send => self.send_continue(id, cx),
            Next::Type => {
                let name = kennel::text::fit(&tab.name(), 24);
                view.update(cx, |view, cx| view.type_text(CONTINUE, cx));
                self.toast(
                    format!("continue is typed in {name}. Press enter there to send it"),
                    false,
                    cx,
                );
            }
            Next::Wait | Next::Drop => {}
        }
    }

    fn send_continue(&mut self, id: u64, cx: &mut Context<Workspace>) {
        self.turns.continuing.remove(&id);
        // Held by its brake, it stays stopped.
        if self.brake_holds(id) {
            return;
        }
        if let Some(view) = self.kennel.by_id(id).and_then(|t| t.view()).cloned() {
            view.update(cx, |view, cx| view.send_message(CONTINUE, cx));
            cx.notify();
        }
    }

    // You typed into the tab, or it slept, exited or closed: no continue.
    pub(super) fn continue_stopped(&mut self, id: u64) {
        self.turns.continuing.remove(&id);
    }

    // Debug builds' demo steps: the tab at place N waiting on `text`, or
    // cut off while doing it, with the start's toast.
    #[cfg(debug_assertions)]
    pub(super) fn demo_turn(
        &mut self,
        place: usize,
        text: &str,
        cut: bool,
        cx: &mut Context<Workspace>,
    ) {
        let Some(id) = self.kennel.tabs.get(place).map(|t| t.id) else {
            return;
        };
        if cut {
            let doing = (!text.is_empty()).then(|| text.to_string());
            self.cut_off_found(vec![(id, doing)], cx);
            return;
        }
        self.kennel.set_activity(id, Activity::Blocked);
        let call = Call {
            tool: kennel::turn::Tool::Run,
            what: text.to_string(),
        };
        if let Some(tab) = self.kennel.by_id_mut(id) {
            tab.asked = Some(turns::asked(
                &call,
                &tab.spec.cwd,
                std::path::Path::new("/"),
            ));
        }
        cx.notify();
    }
}

fn read_pending(roots: &Roots, session: &str) -> Option<Call> {
    let path = turn::transcript(roots, Provider::Claude, session)?;
    turn::pending(Provider::Claude, &path, usage::now())
}
