// The tripwire's reads and alarms (tripwire.rs has the rules). While some
// claude or codex tab works, its transcript is read every READ_EVERY from
// where the last read stopped, off the UI thread; nothing runs while every
// agent is idle. A command that can destroy files gets an undo copy at
// once, and when its turn ends the copy is compared with the folder.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use gpui_kit::*;
use kennel::launch::Roots;
use kennel::provider::Provider;
use kennel::snapshots::{Snapshot, Store, Why};
use kennel::term::Activity;
use kennel::{risk, turn};

use super::toasts::{Act, Note};
use super::workspace::Workspace;
use crate::app::Tab;
use crate::tripwire::{self, Fired, Watch};
use crate::undo;

// How often working tabs' transcripts are read for new commands.
const READ_EVERY: Duration = Duration::from_millis(500);
// A tab watched for the first time looks this far back, for a command
// queued just before: one with no result yet.
const FIRST_LOOK: u64 = 64 * 1024;

impl Workspace {
    // A tab's status changed (ui/copies.rs passes it on): a new turn
    // forgets the last one's command, and an ended one is judged.
    pub(super) fn tripwire_heard(
        &mut self,
        id: u64,
        before: Activity,
        now: Activity,
        cx: &mut Context<Workspace>,
    ) {
        if now == Activity::Working && before != Activity::Working {
            self.tripwire.fired.remove(&id);
        }
        if before == Activity::Working && now != Activity::Working {
            if let Some(fired) = self.tripwire.fired.get_mut(&id) {
                fired.ended = true;
            }
            self.judge_turn(id, cx);
        }
        self.sync_tripwire(cx);
    }

    // The reads run only while an agent the tripwire can read works.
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
        if self.tripwire.reading {
            return;
        }
        let asks: Vec<(u64, Provider, String, Roots, Option<Watch>)> = (self.kennel.tabs.iter())
            .filter(|tab| watched(tab))
            .filter_map(|tab| {
                let session = tab.spec.session.clone()?;
                let roots = self.kennel.roots(tab.spec.folder.as_deref());
                let watch = self.tripwire.watches.get(&tab.id).cloned();
                Some((tab.id, tab.spec.provider, session, roots, watch))
            })
            .collect();
        if asks.is_empty() {
            self.sync_tripwire(cx);
            return;
        }
        self.tripwire.reading = true;
        cx.spawn(async move |this, cx| {
            let read = cx
                .background_spawn(async move {
                    (asks.into_iter())
                        .filter_map(|(id, provider, session, roots, watch)| {
                            let path = turn::transcript(&roots, provider, &session)?;
                            let from = watch.filter(|w| w.path == path).and_then(|w| w.offset);
                            let first = from.is_none();
                            let from = match from {
                                Some(from) => from,
                                None => std::fs::metadata(&path)
                                    .ok()?
                                    .len()
                                    .saturating_sub(FIRST_LOOK),
                            };
                            let (mut calls, at) = risk::calls_since(provider, &path, from)?;
                            if first {
                                calls.retain(|c| !c.ran);
                            }
                            let watch = Watch {
                                path,
                                provider,
                                offset: Some(at),
                            };
                            Some((id, watch, calls))
                        })
                        .collect::<Vec<_>>()
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.tripwire.reading = false;
                for (id, watch, calls) in read {
                    this.tripwire.watches.insert(id, watch);
                    this.tripwire_calls(id, calls, cx);
                }
            });
        })
        .detach();
    }

    // New commands from one tab: each that can destroy files asks for a
    // copy now, and one aimed outside the folder says so.
    fn tripwire_calls(&mut self, id: u64, calls: Vec<risk::Queued>, cx: &mut Context<Workspace>) {
        let Some(tab) = self.kennel.by_id(id) else {
            return;
        };
        let home = self.kennel.home.clone();
        let cwd = tab.spec.cwd.clone();
        for hit in tripwire::hits(&calls, &cwd, &home) {
            if let Some(text) = tripwire::outside(&hit, &cwd, &home) {
                self.toast(text, true, cx);
            }
            let Some(tab) = self.kennel.by_id(id) else {
                return;
            };
            let Some(mut job) = undo::job(&self.prefs, tab, &home, Why::BeforeCommand) else {
                continue;
            };
            job.label = undo::before_command(tab, &hit.command, hit.ran);
            let asked = job.asked;
            self.keeper.keep(job);
            let kind = hit.risks[0].kind;
            self.tripwire.fired.entry(id).or_insert(Fired {
                folder: cwd.clone(),
                command: hit.command,
                kind,
                asked,
                snapshot: None,
                ended: false,
            });
        }
    }

    // A copy was kept (ui/copies.rs): the first one of a folder that began
    // after a command was seen there is that command's.
    pub(super) fn tripwire_kept(
        &mut self,
        folder: &std::path::Path,
        began: Instant,
        snapshot: &Snapshot,
        cx: &mut Context<Workspace>,
    ) {
        let ids: Vec<u64> = (self.tripwire.fired.iter_mut())
            .filter(|(_, f)| f.snapshot.is_none() && f.folder == folder && began >= f.asked)
            .map(|(id, f)| {
                f.snapshot = Some(snapshot.id.clone());
                *id
            })
            .collect();
        for id in ids {
            self.judge_turn(id, cx);
        }
    }

    // Once a turn that ran a command the tripwire saw is over and the copy
    // before it is kept: what it deleted and emptied, said past the
    // alarm's count, with the timeline a click away.
    fn judge_turn(&mut self, id: u64, cx: &mut Context<Workspace>) {
        let ready = (self.tripwire.fired.get(&id)).is_some_and(|f| f.ended && f.snapshot.is_some());
        if !ready {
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
        let snapshot = fired.snapshot.clone().unwrap_or_default();
        let folder: PathBuf = fired.folder.clone();
        cx.spawn(async move |this, cx| {
            let damage = cx
                .background_spawn(async move {
                    let store = Store::open(&state, &folder).ok()?;
                    let before = store.files(&store.get(&snapshot).ok()?).ok()?;
                    let now = store.current(&options).map(|w| w.files).unwrap_or_default();
                    Some(tripwire::damage(&before, &now))
                })
                .await;
            let Some(damage) = damage else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                if let Some(text) = tripwire::alarm(&who, &fired, damage, at) {
                    let act = Act::Timeline(id, fired.snapshot.clone());
                    this.notice(Note::Error, text, Some(act), cx);
                }
            });
        })
        .detach();
    }
}

// A tab whose commands the tripwire reads: claude or codex at work, with a
// session kennel knows the transcript of.
fn watched(tab: &Tab) -> bool {
    tab.running()
        && tab.activity == Activity::Working
        && tab.spec.agent.is_none()
        && matches!(tab.spec.provider, Provider::Claude | Provider::Codex)
        && tab.spec.session.is_some()
}

// "claude in api", as the alarm names the tab.
fn who(tab: &Tab) -> String {
    let (agent, name) = (tab.spec.label().to_string(), tab.name());
    match agent == name {
        true => agent,
        false => format!("{agent} in {name}"),
    }
}
