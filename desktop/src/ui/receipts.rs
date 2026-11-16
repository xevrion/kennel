// A turn's receipt, read when the copy that ends it is kept (ui/copies.rs):
// the turn's two copies compared, and its prompt and commands read from the
// end of the session's transcript, off the UI thread, once per turn. The
// line goes on the turn's inbox row and its copy in the timeline, and is
// kept in memory only (receipt.rs has the words).

use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, UNIX_EPOCH};

use gpui_kit::*;
use kennel::snapshots::{Snapshot, Store, Why};
use kennel::{facts, platform, turn};

use super::workspace::Workspace;
use crate::attention::What;
use crate::receipt::Receipt;

impl Workspace {
    pub(super) fn receipt_kept(
        &mut self,
        folder: &Path,
        snapshot: &Snapshot,
        cx: &mut Context<Workspace>,
    ) {
        if snapshot.label.why != Why::TurnEnded || self.receipts.contains_key(&snapshot.id) {
            return;
        }
        let tab = self.kennel.tabs.iter().find(|t| {
            t.spec.session.is_some()
                && t.spec.session == snapshot.label.session
                && platform::same_path(&t.spec.cwd, folder)
        });
        let id = tab.map(|t| t.id);
        let read = tab.and_then(|t| {
            let session = t.spec.session.clone()?;
            Some((
                t.spec.provider,
                session,
                self.kennel.roots(t.spec.folder.as_deref()),
                self.kennel.hold(t.id),
            ))
        });
        let state = self.kennel.state_dir().to_path_buf();
        let folder = folder.to_path_buf();
        let end = snapshot.id.clone();
        cx.spawn(async move |this, cx| {
            let receipt = cx
                .background_spawn(async move {
                    let store = Store::open(&state, &folder).ok()?;
                    let end = store.get(&end).ok()?;
                    let start = store.turn_start(&end).ok()?;
                    let diff = store.turn_diff(&start, &end).ok()?;
                    let facts = read.and_then(|(provider, session, roots, hold)| {
                        let path = turn::transcript(&roots, provider, &session, &hold)?;
                        let (from, to) = (start.at as i64, end.at as i64);
                        facts::turn(provider, &path, from, to, &AtomicBool::new(false))
                    });
                    let took = Duration::from_millis(end.at.saturating_sub(start.at));
                    let line = Receipt::new(&diff, facts, took).line();
                    Some((end.id, start.at, line))
                })
                .await;
            let Some((end, began, line)) = receipt else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                // Only onto a row this turn made: an older turn's row, left
                // when this one ended with no row of its own, keeps what it
                // said.
                if let Some(id) = id {
                    let began = UNIX_EPOCH + Duration::from_millis(began);
                    (this.attention).detail_since(id, What::Finished, line.clone(), began);
                }
                this.receipts.insert(end, line);
                cx.notify();
            });
        })
        .detach();
    }
}
