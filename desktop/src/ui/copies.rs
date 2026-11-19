// When kennel keeps a copy of an agent tab's folder, for undo (undo.rs):
// as the tab starts or wakes, before its agent runs, as the agent goes to
// work (the status the CLI reports itself, or reads from its output, see
// undo::turn_copy), and every few minutes while it keeps working. A copy
// that fails says so once in a toast, and the agent waiting on it starts as
// usual.

use std::time::Instant;

use gpui_kit::*;
use kennel::signs::Told;
use kennel::snapshots::{self, Label, Store, Taken, Why};
use kennel::term::Activity;

use super::toasts::{Act, Note};
use super::undo_setting::CopiesSize;
use super::workspace::Workspace;
use crate::app::Tab;
use crate::undo::{self, EVERY, Kept};

impl Workspace {
    pub(super) fn listen_for_copies(
        kept: async_channel::Receiver<Kept>,
        cx: &mut Context<Workspace>,
    ) -> Task<()> {
        cx.spawn(async move |this, cx| {
            while let Ok(kept) = kept.recv().await {
                if this.update(cx, |this, cx| this.copied(kept, cx)).is_err() {
                    break;
                }
            }
        })
    }

    // Asks for a copy of the tab's folder, if it is an agent's and undo is
    // on. The keeper takes it on its own thread.
    pub(super) fn keep_copy(&mut self, id: u64, why: Why) {
        let tab = self.kennel.by_id(id);
        if let Some(job) = tab.and_then(|tab| undo::job(&self.prefs, tab, &self.kennel.home, why)) {
            self.keeper.keep(job);
        }
    }

    // A tab starting in a folder undo refuses to copy (your home folder, a
    // whole disk, ~/.ssh) says so once a folder, so nobody counts on a copy
    // that isn't there. Its timeline says the same.
    pub(super) fn refuse_copies(&mut self, id: u64, cx: &mut Context<Workspace>) {
        let tab = self.kennel.by_id(id);
        let Some(tab) = tab.filter(|tab| !self.keeper.failing.contains_key(&tab.spec.cwd)) else {
            return;
        };
        if let Some(text) = undo::refused(&self.prefs, tab, &self.kennel.home) {
            let folder = tab.spec.cwd.clone();
            self.keeper.failing.insert(folder, text.clone());
            self.toast(text, false, cx);
        }
    }

    // A tab's status changed (`now`, with where kennel read it): going to
    // work is worth a copy, and while any agent works the timer below asks
    // for more.
    pub(super) fn copies_heard(
        &mut self,
        id: u64,
        before: Activity,
        now: Told,
        cx: &mut Context<Workspace>,
    ) {
        if let Some(why) = undo::turn_copy(before, now) {
            self.keep_copy(id, why);
        }
        self.sync_keeping(cx);
        self.tripwire_heard(id, before, now.0, cx);
    }

    // The timer runs only while some agent works, so an idle kennel never
    // wakes for it.
    pub(super) fn sync_keeping(&mut self, cx: &mut Context<Workspace>) {
        let working = self.prefs.undo
            && self
                .kennel
                .tabs
                .iter()
                .any(|t| t.running() && t.activity == Activity::Working);
        if working == self.keeping.is_some() {
            return;
        }
        self.keeping = working.then(|| {
            cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(EVERY).await;
                    if this.update(cx, |this, cx| this.keep_working(cx)).is_err() {
                        break;
                    }
                }
            })
        });
    }

    fn keep_working(&mut self, cx: &mut Context<Workspace>) {
        let now = Instant::now();
        let due: Vec<u64> = self
            .kennel
            .tabs
            .iter()
            .filter(|t| t.running() && t.activity == Activity::Working)
            .filter(|t| {
                self.keeper
                    .last
                    .get(&t.id)
                    .is_none_or(|at| now.duration_since(*at) >= EVERY)
            })
            .map(|t| t.id)
            .collect();
        for id in due {
            self.keep_copy(id, Why::StillWorking);
        }
        self.sync_keeping(cx);
    }

    fn copied(&mut self, kept: Kept, cx: &mut Context<Workspace>) {
        for (id, cleared) in undo::finished(&mut self.keeper, &mut self.kennel.tabs, &kept) {
            self.start_held(id, cleared, cx);
        }
        // A tab still waiting says what it waits behind now (render_holding).
        if self.kennel.tabs.iter().any(Tab::holding) {
            cx.notify();
        }
        let id = kept.result.as_ref().ok().map(|t| t.snapshot().id.clone());
        self.tripwire_kept(&kept.folder, kept.began, kept.done, id.as_deref(), cx);
        match kept.result {
            Ok(taken) => {
                self.keeper.failing.remove(&kept.folder);
                self.receipt_kept(&kept.folder, taken.snapshot(), cx);
                let new = matches!(taken, Taken::New(_));
                // The first copy kept gets a tip; the next frame shows it.
                self.onboarding_kept(new, &kept.folder);
                if new {
                    // Counted again, unless a clear is deleting them now:
                    // that counts again when it is done.
                    if self.undo_size != CopiesSize::Clearing {
                        self.undo_size = CopiesSize::Unknown;
                    }
                    self.timeline_heard(&kept.folder, cx);
                    cx.notify();
                }
            }
            Err(err) => {
                let text = undo::failure(&kept.folder, &self.kennel.home, &err);
                if self.keeper.failing.get(&kept.folder) != Some(&text) {
                    self.keeper.failing.insert(kept.folder, text.clone());
                    self.toast(text, true, cx);
                }
            }
        }
    }

    // A restore kennel was in the middle of when it stopped is finished,
    // so no project is left half restored. Its undo still goes back to
    // before it began.
    pub(super) fn finish_restores(&mut self, cx: &mut Context<Workspace>) {
        let state = self.kennel.state_dir().to_path_buf();
        let options = self.prefs.undo_options();
        let home = self.kennel.home.clone();
        cx.spawn(async move |this, cx| {
            let finished = cx
                .background_spawn(async move {
                    let mut finished = Vec::new();
                    for (folder, _) in snapshots::stores(&state) {
                        let Ok(store) = Store::open(&state, &folder) else {
                            continue;
                        };
                        if store.pending().is_none() {
                            continue;
                        }
                        let label = Label {
                            why: Why::BeforeRestore,
                            ..Label::default()
                        };
                        finished.push((folder, store.finish(label, &options)));
                    }
                    finished
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                for (folder, done) in finished {
                    let name = kennel::paths::tilde(&folder, &home);
                    match done {
                        Ok(Some(done)) => {
                            let text = format!("Finished the restore of {name} that was cut short");
                            let act = Act::Unrestore(Box::new((folder, name, done)));
                            this.notice(Note::Done, text, Some(act), cx);
                        }
                        Ok(None) => {}
                        Err(err) => this.toast(
                            format!("Couldn't finish the restore of {name}: {err}"),
                            true,
                            cx,
                        ),
                    }
                }
            });
        })
        .detach();
    }
}
