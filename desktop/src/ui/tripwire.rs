// The tripwire's reads and alarms (tripwire.rs has the rules). While some
// claude or codex tab is in a turn, working or waiting on you, its
// transcript is read every READ_EVERY from where the last read stopped, off
// the UI thread, and at once when it starts waiting on you; nothing runs
// while every agent is idle. A command that can destroy files gets an undo
// copy at once, and when its turn ends the folder is compared with a copy
// from before it.

use std::time::{Duration, Instant};

use gpui_kit::*;
use kennel::launch::{Hold, Roots};
use kennel::provider::Provider;
use kennel::snapshots::{Store, Why, now_ms};
use kennel::term::Activity;
use kennel::{risk, turn};

use super::toasts::{Act, Note};
use super::workspace::Workspace;
use crate::app::Tab;
use crate::notify;
use crate::tripwire::{self, Mark, Watch};
use crate::undo;

// How often working tabs' transcripts are read for new commands.
const READ_EVERY: Duration = Duration::from_millis(500);
// A tab watched for the first time looks this far back, for a command
// queued just before: one with no result yet.
const FIRST_LOOK: u64 = 64 * 1024;

// One tab's read: what to read, and what the tripwire knew as it began.
type Look = (u64, Provider, String, (Roots, Hold), Option<Watch>, Mark);

impl Workspace {
    // A tab's status changed (ui/copies.rs passes it on): a new turn
    // forgets the last one's command, and an ended turn is judged.
    pub(super) fn tripwire_heard(
        &mut self,
        id: u64,
        before: Activity,
        now: Activity,
        cx: &mut Context<Workspace>,
    ) {
        let heard = self.tripwire.heard(id, before, now, now_ms());
        if heard.ended {
            self.judge_turn(id, cx);
        }
        self.sync_tripwire(cx);
    }

    // The agent's own turn started or stopped waiting on you (ui/tabs.rs,
    // after the activity it changed with): approving a command makes
    // copies still to read the folder say late, and waiting on you reads
    // the transcript at once. A background agent waiting is neither.
    pub(super) fn tripwire_asks(&mut self, id: u64, asks: bool, cx: &mut Context<Workspace>) {
        let Some(tab) = self.kennel.by_id(id) else {
            return;
        };
        let (now, folder) = (tab.activity, tab.spec.cwd.clone());
        let at = Instant::now();
        let heard = self.tripwire.asked(id, asks, now, at);
        if heard.approved {
            self.keeper.went_on(&folder);
            self.tripwire.went_on(&folder, at);
        }
        if heard.look {
            self.read_tripwire(cx);
        }
    }

    // The reads run only while an agent the tripwire can read is in a turn.
    fn sync_tripwire(&mut self, cx: &mut Context<Workspace>) {
        let working = self.prefs.undo && self.kennel.tabs.iter().any(watched);
        if working == self.tripping.is_some() {
            return;
        }
        self.tripping = working.then(|| {
            cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(READ_EVERY).await;
                    if this.update(cx, |this, cx| this.read_tripwire(cx)).is_err() {
                        break;
                    }
                }
            })
        });
    }

    fn read_tripwire(&mut self, cx: &mut Context<Workspace>) {
        // One read at a time; a tab that started waiting on you during it
        // gets another as soon as it is done.
        if self.tripwire.reading {
            self.tripwire.again = true;
            return;
        }
        self.tripwire.again = false;
        let looks: Vec<Look> = (self.kennel.tabs.iter())
            .filter(|tab| watched(tab))
            .filter_map(|tab| {
                let session = tab.spec.session.clone()?;
                let roots = self.kennel.tab_roots(tab);
                let roots = (roots, self.kennel.hold(tab.id));
                let watch = self.tripwire.watches.get(&tab.id).cloned();
                let mark = self.tripwire.mark(tab.id);
                Some((tab.id, tab.spec.provider, session, roots, watch, mark))
            })
            .collect();
        if looks.is_empty() {
            self.sync_tripwire(cx);
            return;
        }
        self.tripwire.reading = true;
        let wall = now_ms();
        cx.spawn(async move |this, cx| {
            let read = cx
                .background_spawn(async move {
                    (looks.into_iter())
                        .filter_map(|(id, provider, session, (roots, hold), watch, mark)| {
                            let path = turn::transcript(&roots, provider, &session, &hold)?;
                            let from = watch.filter(|w| w.path == path).and_then(|w| w.offset);
                            let first = from.is_none();
                            let from = match from {
                                Some(from) => from,
                                None => std::fs::metadata(&path)
                                    .ok()?
                                    .len()
                                    .saturating_sub(FIRST_LOOK),
                            };
                            let mut read = risk::read_since(provider, &path, from)?;
                            if first {
                                read.calls.retain(|c| !c.ran);
                            }
                            let watch = Watch {
                                path,
                                provider,
                                offset: Some(read.at),
                            };
                            Some((id, watch, read, mark))
                        })
                        .collect::<Vec<_>>()
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.tripwire.reading = false;
                for (id, watch, read, mark) in read {
                    this.tripwire.watches.insert(id, watch);
                    this.tripwire_calls(id, read, mark, wall, cx);
                }
                if this.tripwire.again {
                    this.read_tripwire(cx);
                }
            });
        })
        .detach();
    }

    // One read of a tab: each command that can destroy files asks for a
    // copy now, sure to be before it only while the agent's own turn waited
    // on you all through the read, and one aimed outside the folder says so.
    fn tripwire_calls(
        &mut self,
        id: u64,
        read: risk::Logged,
        mark: Mark,
        wall: u64,
        cx: &mut Context<Workspace>,
    ) {
        let Some(tab) = self.kennel.by_id(id) else {
            return;
        };
        if !self.tripwire.current(id, mark, tab.activity) {
            return;
        }
        let home = self.kennel.home.clone();
        let cwd = tab.spec.cwd.clone();
        let waiting = self.tripwire.waiting(id, mark);
        let hits = tripwire::hits(&read.calls, &cwd, &home);
        let now = (Instant::now(), wall);
        let asks = (self.tripwire).seen((id, &cwd), hits, &read.results, waiting, now);
        for ask in asks {
            if !ask.again
                && let Some(text) =
                    tripwire::outside(&ask.hit, &cwd, &home, &tripwire::temp_folders())
            {
                self.toast(text, true, cx);
            }
            let Some(tab) = self.kennel.by_id(id) else {
                return;
            };
            let Some(mut job) = undo::job(&self.prefs, tab, &home, Why::BeforeCommand) else {
                continue;
            };
            job.label = undo::before_command(tab, &ask.hit.command, ask.late);
            self.keeper.keep(job);
        }
    }

    // A copy was kept, or failed (ui/copies.rs): it may be the one a turn
    // that is over waited on.
    pub(super) fn tripwire_kept(
        &mut self,
        folder: &std::path::Path,
        began: Instant,
        done: Instant,
        snapshot: Option<&str>,
        cx: &mut Context<Workspace>,
    ) {
        for id in self.tripwire.kept(folder, began, done, snapshot) {
            self.judge_turn(id, cx);
        }
    }

    // Once a turn that ran a command the tripwire saw is over and the copy
    // it waits on is kept: what it deleted and emptied since the copy from
    // before the command, said past the alarm's count, with that copy in
    // the timeline a click away.
    fn judge_turn(&mut self, id: u64, cx: &mut Context<Workspace>) {
        if !self.tripwire.ready(id) {
            return;
        }
        let Some(fired) = self.tripwire.fired.remove(&id) else {
            return;
        };
        let Some(at) = self.prefs.tripwire_alarm else {
            return;
        };
        let Some(who) = self.kennel.by_id(id).map(who) else {
            return;
        };
        let state = self.kennel.state_dir().to_path_buf();
        let options = self.prefs.undo_options();
        let judged = fired.clone();
        cx.spawn(async move |this, cx| {
            let damage = cx
                .background_spawn(async move {
                    let store = Store::open(&state, &judged.folder).ok()?;
                    let list = store.list();
                    let base = tripwire::baseline(&judged, &list)?;
                    let before = store.files(base).ok()?;
                    let now = store.current(&options).map(|w| w.files).unwrap_or_default();
                    Some((base.id.clone(), tripwire::damage(&before, &now)))
                })
                .await;
            let Some((base, damage)) = damage else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                if let Some(text) = tripwire::alarm(&who, &fired, damage, at) {
                    let act = Act::Timeline(id, Some(base));
                    this.notice(Note::Error, text, Some(act), cx);
                }
            });
        })
        .detach();
    }
}

// A tab whose commands the tripwire reads: claude or codex in a turn, at
// work or waiting on you to approve a command, with a session kennel knows
// the transcript of.
fn watched(tab: &Tab) -> bool {
    tab.running()
        && undo::in_turn(tab.activity)
        && tab.spec.agent.is_none()
        && matches!(tab.spec.provider, Provider::Claude | Provider::Codex)
        && tab.spec.session.is_some()
}

// "Claude in api", as the alarm names the tab; only "Claude" when the
// tab's name is the agent's own.
fn who(tab: &Tab) -> String {
    let (agent, name) = (notify::who(&tab.spec), tab.name());
    match tab.spec.label() == name {
        true => agent.to_string(),
        false => format!("{agent} in {name}"),
    }
}
