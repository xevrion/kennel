use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use gpui_kit::*;
use kennel::launch::{Hold, Roots};
use kennel::provider::Provider;
use kennel::state::{self, MidTurn};
use kennel::term::Activity;
use kennel::turn::{self, Call, Ending};

use super::controls::{tooltip, tooltip_delay};
use super::style::{Type, TypeExt};
use super::toasts::{Act, Note};
use super::wake_look::By;
use super::workspace::Workspace;
use crate::app::Tab;
use crate::attention::What;
use crate::notify::{self, News};
use crate::resume_at::CONTINUE;
use crate::turns::{self, Asked, Continuing, MidTurnNote, Step};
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
    // What mid-turn.json was last told (turns.rs).
    note: MidTurnNote,
    // The write of it in progress, which the next one waits for so they
    // land in order.
    saving: Option<Task<()>>,
    // The transcript reads for tabs that just started waiting, by tab.
    asking: HashMap<u64, Task<()>>,
    // Tabs woken to be continued (turns.rs decides), and the wait for
    // their prompt once their program is up.
    continuing: Continuing,
    settling: HashMap<u64, Task<()>>,
}

impl Turns {
    // The wake "Continue them" asked for is done, or the look before it
    // left the tab asleep (wake_look.rs).
    pub(super) fn woken(&mut self, id: u64, running: bool) {
        self.continuing.woken(id, running);
    }

    // kennel is quitting: mid-turn.json stays as it is from here on, and
    // the write in progress, if any, is what the quit waits for.
    pub(super) fn quit(&mut self) -> Option<Task<()>> {
        self.note.quit();
        self.saving.take()
    }
}

impl Workspace {
    // Keeps mid-turn.json to the sessions whose agents work or wait on you
    // now, so the next start knows which turns a crash, a power cut or a
    // quit cut off. Called from sync_awake, which runs whenever a tab's
    // activity may have changed. The write, synced to disk, runs off the
    // UI thread.
    pub(super) fn sync_mid_turn(&mut self, cx: &mut Context<Workspace>) {
        let asks = |t: &Tab| t.view().is_some_and(|view| view.read(cx).asks());
        let tabs = self.kennel.tabs.iter();
        let now = turns::mid_turn(tabs.map(|t| (&t.spec, t.running(), t.activity, asks(t))));
        let Some(due) = self.turns.note.due(now) else {
            return;
        };
        let dir = self.kennel.state_dir().to_path_buf();
        let before = self.turns.saving.take();
        self.turns.saving = Some(cx.background_spawn(async move {
            if let Some(before) = before {
                before.await;
            }
            if let Err(err) = state::save_mid_turn(&dir, &due) {
                eprintln!("kennel-desktop: couldn't note the turns in progress: {err}");
            }
        }));
    }

    // A tab started waiting on you. For claude the notification waits for
    // a look at the transcript, a few milliseconds, so it can say what is
    // asked; when that is unclear it says what it always did. A background
    // agent's question is not in the transcript, whose open call then is
    // one that runs.
    pub(super) fn announce_waiting(&mut self, id: u64, cx: &mut Context<Workspace>) {
        let Some(tab) = self.kennel.by_id(id) else {
            return;
        };
        let asks = tab.view().is_some_and(|view| view.read(cx).asks());
        let claude = tab.spec.provider == Provider::Claude && tab.spec.agent.is_none() && asks;
        let Some(session) = tab.spec.session.clone().filter(|_| claude) else {
            self.announce(id, News::Waiting, cx);
            return;
        };
        let roots = self.kennel.tab_roots(tab);
        let (cwd, home, since) = (tab.spec.cwd.clone(), self.kennel.home.clone(), tab.changed);
        let hold = self.kennel.hold(id);
        let task = cx.spawn(async move |this, cx| {
            let read = |roots: Roots, session: String, hold: Hold| async move {
                read_pending(&roots, &session, &hold)
            };
            let mut call = cx
                .background_spawn(read(roots.clone(), session.clone(), hold.clone()))
                .await;
            if call.is_none() {
                cx.background_executor().timer(READ_AGAIN).await;
                call = cx.background_spawn(read(roots, session, hold)).await;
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
        if !self.kennel.heard_asked(id, since, asked.clone()) {
            return;
        }
        let Some(who) = self
            .kennel
            .by_id(id)
            .map(|t| notify::who(&t.spec).to_string())
        else {
            return;
        };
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
    // holds what the row cuts off, up to the 160 characters kennel::turn
    // keeps of a command or a question.
    pub(super) fn row_turn(&self, tab: &Tab, color: Hsla) -> Option<AnyElement> {
        let (text, tip) = match (&tab.asked, &tab.cut_off) {
            (Some(asked), _) if tab.activity == Activity::Blocked => {
                (asked.row.clone(), asked.row.clone())
            }
            // The toast that offers to continue can be gone by now, so the
            // row says how to do it by hand.
            (_, Some(cut)) => (
                cut.clone(),
                format!("{cut}. To go on, type continue there."),
            ),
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
                .tooltip(tooltip(tip, None))
                .tooltip_show_delay(tooltip_delay())
                .child(text)
                .into_any_element(),
        )
    }

    // As kennel starts, with what mid-turn.json said the last run left
    // going. The ones the transcript says were cut off get a line on their
    // row, an inbox entry and one toast that offers to continue them.
    // Finished, unclear and asked turns are left as they are.
    pub(super) fn offer_continue(&mut self, left: Vec<MidTurn>, cx: &mut Context<Workspace>) {
        let asks: Vec<(u64, Roots, Hold, MidTurn, PathBuf)> = left
            .into_iter()
            .filter_map(|turn| {
                let tab = self.kennel.tabs.iter().find(|t| {
                    t.spec.agent.is_none()
                        && t.spec.provider == turn.provider
                        && t.spec.session.as_deref() == Some(turn.session.as_str())
                })?;
                let roots = self.kennel.tab_roots(tab);
                let hold = self.kennel.hold(tab.id);
                Some((tab.id, roots, hold, turn, tab.spec.cwd.clone()))
            })
            .collect();
        if asks.is_empty() {
            return;
        }
        let home = self.kennel.home.clone();
        cx.spawn(async move |this, cx| {
            let found = cx
                .background_spawn(async move {
                    let ending = |roots: &Roots, hold: &Hold, turn: &MidTurn| {
                        let path = turn::transcript(roots, turn.provider, &turn.session, hold)?;
                        match turn::ending(turn.provider, &path) {
                            Ending::CutOff(call) => Some(call),
                            _ => None,
                        }
                    };
                    asks.into_iter()
                        .filter_map(|(id, roots, hold, turn, cwd)| {
                            let call = ending(&roots, &hold, &turn)?;
                            let doing = turns::doing(call.as_ref(), turn.waiting, &cwd, &home);
                            Some((id, doing))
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
            // On the tab in front of you it is seen already, as any event.
            self.attend(id, What::CutOff, cx);
            if let Some(doing) = doing {
                self.attention.detail(id, What::CutOff, doing);
            }
        }
        if ids.is_empty() {
            return;
        }
        self.notice(
            Note::CutOff,
            turns::offer(&named),
            Some(Act::Continue(ids)),
            cx,
        );
    }

    // The toast's "Continue Them": each tab still cut off wakes, and gets
    // continue once its agent says it is free. A tab you took over since,
    // one at work again, or one that comes back waiting on you, gets none.
    // Nor does one its brake holds: waking it would let the brake go
    // (tabs.rs), so it is left as it is and the toast says so. A tab with
    // a brake kennel can't check yet, as right after a start, is left
    // alone too, rather than spend past its brake until the shares are
    // read. The tabs to wake are looked at first, as any wake is: a turn
    // cut off by a crash may have left its program running
    // (wake_look.rs), and one that stays asleep gets no continue.
    pub(super) fn continue_cut_off(
        &mut self,
        ids: Vec<u64>,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let (mut held, mut unread, mut wake) = (Vec::new(), Vec::new(), Vec::new());
        for id in ids {
            let Some(tab) = self.kennel.by_id(id).filter(|t| t.cut_off.is_some()) else {
                continue;
            };
            if self.brake_holds(id) {
                held.push(tab.name());
                continue;
            }
            if self.brake_unread(id) {
                unread.push(tab.name());
                continue;
            }
            let running = tab.running();
            let started = tab.run().is_some_and(|run| run.started);
            let reported = tab.view().is_some_and(|view| view.read(cx).reported());
            let step = self
                .turns
                .continuing
                .ask(id, running, started, tab.activity, reported);
            match step {
                Step::Wake => wake.push(id),
                step => self.continue_step(id, step, cx),
            }
        }
        self.wake_looked(&wake, By::Continue, window, cx);
        if !held.is_empty() {
            self.toast(turns::braked(&held), false, cx);
        }
        if !unread.is_empty() {
            self.toast(turns::unread(&unread), false, cx);
        }
    }

    // The tab's program printed its first output.
    pub(super) fn continue_when_started(&mut self, id: u64, cx: &mut Context<Workspace>) {
        let step = self.turns.continuing.started(id);
        self.continue_step(id, step, cx);
    }

    // A status report from a tab to be continued, a change or its first
    // one (TerminalEvent::FirstReport): free, it goes in now.
    pub(super) fn continue_heard(
        &mut self,
        id: u64,
        activity: Activity,
        cx: &mut Context<Workspace>,
    ) {
        let step = self.turns.continuing.report(id, activity);
        if step == Step::Nothing {
            self.turns.settling.remove(&id);
        }
        self.continue_step(id, step, cx);
    }

    fn continue_settled(&mut self, id: u64, cx: &mut Context<Workspace>) {
        self.turns.settling.remove(&id);
        let Some(tab) = self.kennel.by_id(id) else {
            self.turns.continuing.stop(id);
            return;
        };
        let reported = tab.view().is_some_and(|view| view.read(cx).reported());
        let step = self.turns.continuing.settled(id, tab.activity, reported);
        self.continue_step(id, step, cx);
    }

    // Carries out what turns::Continuing decided. A brake that took hold
    // while the tab came up, or one kennel still can't check, keeps
    // continue out, typed or sent.
    fn continue_step(&mut self, id: u64, step: Step, cx: &mut Context<Workspace>) {
        match step {
            Step::Send | Step::Type if self.brake_holds(id) || self.brake_unread(id) => {
                self.continue_braked(id, cx)
            }
            Step::Send => self.send_continue(id, cx),
            Step::Type => self.type_continue(id, cx),
            Step::Settle => {
                let task = cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(SETTLE).await;
                    let _ = this.update(cx, |this, cx| this.continue_settled(id, cx));
                });
                self.turns.settling.insert(id, task);
            }
            // continue_cut_off wakes tabs itself.
            Step::Wake | Step::Nothing => {}
        }
    }

    fn type_continue(&mut self, id: u64, cx: &mut Context<Workspace>) {
        let Some(tab) = self.kennel.by_id(id) else {
            return;
        };
        let Some(view) = tab.view().cloned() else {
            return;
        };
        let name = kennel::text::fit(&tab.name(), turns::NAME_CHARS);
        view.update(cx, |view, cx| view.type_text(CONTINUE, cx));
        let enter = crate::keys::fixed("enter");
        self.toast(
            format!("continue is typed in {name}. Press {enter} there to send it."),
            false,
            cx,
        );
    }

    fn continue_braked(&mut self, id: u64, cx: &mut Context<Workspace>) {
        self.continue_stopped(id);
        if let Some(name) = self.kennel.by_id(id).map(|t| t.name()) {
            let text = if self.brake_holds(id) {
                turns::braked(&[name])
            } else {
                turns::unread(&[name])
            };
            self.toast(text, false, cx);
        }
    }

    fn send_continue(&mut self, id: u64, cx: &mut Context<Workspace>) {
        self.turns.continuing.stop(id);
        self.turns.settling.remove(&id);
        if let Some(view) = self.kennel.by_id(id).and_then(|t| t.view()).cloned() {
            view.update(cx, |view, cx| view.send_message(CONTINUE, cx));
            cx.notify();
        }
    }

    // It slept, exited or closed: no continue now.
    pub(super) fn continue_stopped(&mut self, id: u64) {
        self.turns.continuing.stop(id);
        self.turns.settling.remove(&id);
    }

    // You typed into the tab, whether or not it was being continued: it
    // is yours, and "Continue Them" leaves it alone from now on.
    pub(super) fn continue_typed(&mut self, id: u64) {
        self.turns.continuing.typed(id);
        self.turns.settling.remove(&id);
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
            let doing = (!text.is_empty()).then(|| text.replace('_', " "));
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

fn read_pending(roots: &Roots, session: &str, hold: &Hold) -> Option<Call> {
    let path = turn::transcript(roots, Provider::Claude, session, hold)?;
    turn::pending(Provider::Claude, &path, usage::now())
}
