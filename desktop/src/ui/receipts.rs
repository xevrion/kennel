// A turn's receipt, read when the copy that ends it is kept (ui/copies.rs):
// the turn's two copies compared, and its prompt and commands read from the
// end of the session's transcript, off the UI thread, once per turn. The
// line goes on the turn's inbox row and its copy in the timeline, and is
// kept in memory only (receipt.rs has the words).

use std::path::Path;
use std::sync::atomic::AtomicBool;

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
                    let start = store.turn_start(&end)?;
                    let diff = store.turn_diff(&start, &end).ok()?;
                    let facts = read.and_then(|(provider, session, roots)| {
                        let path = turn::transcript(&roots, provider, &session)?;
                        let (from, to) = (start.at as i64, end.at as i64);
                        facts::turn(provider, &path, from, to, &AtomicBool::new(false))
                    });
                    let took = std::time::Duration::from_millis(end.at.saturating_sub(start.at));
                    Some((end.id, Receipt::new(&diff, facts, took).line()))
                })
                .await;
            let Some((end, line)) = receipt else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                if let Some(id) = id {
                    this.attention.detail(id, What::Finished, line.clone());
                }
                this.receipts.insert(end, line);
                cx.notify();
            });
        })
        .detach();
    }
}
