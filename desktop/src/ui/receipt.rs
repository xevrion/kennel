//! "Copy as Markdown" in the inbox and the timeline: what one turn did, as
//! a receipt to paste into a pull request (kennel::receipt). The turn is
//! read from its session's transcripts the way `kennel-desktop log` reads
//! them (log::turn_receipt), off the UI thread. A timeline copy with no
//! turn kennel can find, a shell tab's say, still gives what changed in the
//! folder since the copy, and says that is all it knows.

use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use gpui_kit::*;
use kennel::launch::{self, Roots};
use kennel::paths::tilde;
use kennel::receipt::{self, Did, File, Receipt};
use kennel::share::FIVE_HOURS;
use kennel::snapshots::{Moment, Why};

use super::answer::ONLY;
use super::workspace::{Overlay, Workspace};
use crate::actions::CopyReceipt;
use crate::clock::clock;
use crate::log::{self, Which};
use crate::usage;

// What to read for a receipt, gathered on the UI thread.
struct Ask {
    roots: Roots,
    folder: PathBuf,
    session: Option<String>,
    // None for a copy no turn was taken for: one a restore took.
    which: Option<Which>,
    tab: Option<String>,
    // The tab's share of the current 5-hour window, and when that window
    // started in unix milliseconds: it is only this turn's to show when
    // the turn is inside it.
    window: Option<(receipt::Window, i64)>,
    // A timeline copy's own receipt, for when no turn is found.
    copy: Option<Receipt>,
}

impl Workspace {
    // m in the inbox or the timeline, on what is selected there.
    pub(super) fn copy_receipt(&mut self, _: &CopyReceipt, _: &mut Window, cx: &mut Context<Self>) {
        match &self.overlay {
            Some(Overlay::Inbox(_)) => self.copy_event_receipt(cx),
            Some(Overlay::Timeline(_)) => self.copy_moment_receipt(cx),
            Some(Overlay::Race(_)) => self.copy_race_receipts(cx),
            _ => {}
        }
    }

    fn copy_event_receipt(&mut self, cx: &mut Context<Self>) {
        let listed = self.attention.listed();
        let Some(Overlay::Inbox(inbox)) = &mut self.overlay else {
            return;
        };
        let Some((id, wall)) = inbox.selected_event(&listed) else {
            return;
        };
        let Some(tab) = self.kennel.by_id(id) else {
            return;
        };
        if !launch::takes_task(&tab.spec) {
            self.answer_presses.start();
            self.toast(format!("{ONLY} have a turn to copy"), false, cx);
            return;
        }
        let ask = Ask {
            roots: self.kennel.tab_roots(tab),
            folder: tab.spec.cwd.clone(),
            session: tab.spec.session.clone(),
            which: Some(Which::Ended(ms(wall))),
            tab: Some(tab.name()),
            window: self.tab_window(id),
            copy: None,
        };
        self.read_receipt(ask, cx);
    }

    pub(super) fn copy_moment_receipt(&mut self, cx: &mut Context<Self>) {
        let Some(Overlay::Timeline(timeline)) = &self.overlay else {
            return;
        };
        let Some(moment) = timeline.moment() else {
            return;
        };
        let id = timeline.tab;
        let folder = timeline.folder.clone();
        let snapshot = &moment.snapshot;
        let at = snapshot.at as i64;
        // A restore's copy is of what the restore changed, not of a turn,
        // and the turn before it may be hours older.
        let which = match snapshot.label.why {
            why if why.restores() => None,
            Why::Started => Some(Which::After(at)),
            _ => Some(Which::During(at)),
        };
        let home = self.kennel.home.clone();
        let copy = copy_receipt(moment, &tilde(&folder, &home), SystemTime::now());
        let tab = self.kennel.by_id(id);
        let ask = Ask {
            roots: match tab {
                Some(tab) => self.kennel.tab_roots(tab),
                None => self.kennel.roots(self.kennel.loose_here()),
            },
            folder,
            session: snapshot.label.session.clone(),
            which,
            tab: snapshot.label.tab.clone(),
            // Copies other tabs took of the same folder show here too, and
            // this tab's share is not theirs.
            window: tab
                .filter(|t| t.spec.session.is_some() && t.spec.session == snapshot.label.session)
                .and_then(|_| self.tab_window(id)),
            copy: Some(copy),
        };
        self.read_receipt(ask, cx);
    }

    // The tab's share of its account's current 5-hour window, as its row
    // shows it, with when that window started.
    fn tab_window(&self, id: u64) -> Option<(receipt::Window, i64)> {
        let shares = self.shown_shares(id, usage::now())?;
        let start = (shares.five_until? - FIVE_HOURS) * 1000;
        Some((
            receipt::Window {
                percent: shares.five?,
            },
            start,
        ))
    }

    fn read_receipt(&mut self, ask: Ask, cx: &mut Context<Self>) {
        let press = self.answer_presses.start();
        cx.spawn(async move |this, cx| {
            let found = cx.background_spawn(async move { find(ask) }).await;
            let _ = this.update(cx, |this, cx| {
                if !this.answer_presses.is_latest(press) {
                    return;
                }
                match found {
                    Some((receipt, turn)) => {
                        cx.write_to_clipboard(ClipboardItem::new_string(receipt.markdown()));
                        this.done(copied(&receipt, turn), cx);
                    }
                    None => this.toast(NOTHING.into(), false, cx),
                }
            });
        })
        .detach();
    }
}

const NOTHING: &str = "This turn changed no file and ran no command Kennel can see";

// The turn's receipt, or the copy's when no turn is found, with whether it
// is the turn's.
fn find(ask: Ask) -> Option<(Receipt, bool)> {
    let turn = ask
        .session
        .as_deref()
        .zip(ask.which)
        .and_then(|(session, which)| log::turn_receipt(&[ask.roots], &ask.folder, session, which));
    match turn {
        Some((mut receipt, asked)) => {
            receipt.tab = ask.tab;
            receipt.window = in_window(ask.window, asked);
            Some((receipt, true))
        }
        None => ask.copy.map(|copy| (copy, false)),
    }
}

// The share, for a turn asked inside the window it is of; a turn from an
// earlier window gets none, so it reads "unknown".
fn in_window(window: Option<(receipt::Window, i64)>, asked: i64) -> Option<receipt::Window> {
    window.filter(|&(_, start)| start <= asked).map(|(w, _)| w)
}

// What a timeline copy alone knows: which tab and agent it was taken for,
// and the files that are different in the folder now. Not who changed
// them, or what was asked and run.
fn copy_receipt(moment: &Moment, folder: &str, now: SystemTime) -> Receipt {
    let snapshot = &moment.snapshot;
    let since = &moment.since;
    let taken = clock(UNIX_EPOCH + Duration::from_millis(snapshot.at), now);
    let mut files = Vec::new();
    let mut add = |paths: &[String], did| {
        files.extend(paths.iter().map(|path| File {
            path: path.clone(),
            did,
            lines: None,
        }))
    };
    add(&since.added, Did::Added);
    add(&since.changed, Did::Edited);
    add(&since.deleted, Did::Deleted);
    let why = if snapshot.label.why.restores() {
        "A restore took this copy, not a turn"
    } else {
        "Kennel found no turn in a transcript for this copy"
    };
    let mut notes = vec![format!(
        "From the copy Kennel kept {taken}: the files that are different in the folder now, \
         whoever changed them. {why}."
    )];
    if since.more_deleted > 0 {
        notes.push(format!(
            "{} more files deleted under the folders listed",
            since.more_deleted
        ));
    }
    Receipt {
        title: format!("Changes in {folder} since {taken}"),
        agent: (snapshot.label.agent.as_deref()).map(|a| crate::names::agent(a).to_string()),
        session: snapshot.label.session.clone(),
        tab: snapshot.label.tab.clone(),
        folder: Some(folder.to_string()),
        asked: None,
        prompt: None,
        took: None,
        window: None,
        files: Some(files),
        commands: None,
        notes,
    }
}

// "Copied the turn as Markdown: 3 files, 2 commands".
fn copied(receipt: &Receipt, turn: bool) -> String {
    let count = |n: usize, one: &str, many: &str| match n {
        1 => format!("1 {one}"),
        n => format!("{n} {many}"),
    };
    let files = receipt.files.as_ref().map_or(0, Vec::len);
    let mut parts = vec![count(files, "file", "files")];
    if let Some(ran) = &receipt.commands {
        parts.push(count(ran.len(), "command", "commands"));
    }
    let what = if turn {
        "the turn"
    } else {
        "what changed since the copy"
    };
    format!("Copied {what} as Markdown: {}", parts.join(", "))
}

fn ms(t: SystemTime) -> i64 {
    t.duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, UNIX_EPOCH};

    use kennel::receipt::{Ran, Receipt};
    use kennel::snapshots::{Diff, Label, Moment, Snapshot, Why};

    // Named one by one: a glob would bring in GPUI's own `test` with the
    // rest of gpui_kit, in place of the standard one.
    use super::{copied, copy_receipt, in_window};

    fn moment(why: Why, since: Diff) -> Moment {
        Moment {
            snapshot: Snapshot {
                version: 1,
                id: "x".into(),
                at: 1_790_000_000_000,
                label: Label {
                    why,
                    tab: Some("api".into()),
                    agent: Some("claude".into()),
                    ..Label::default()
                },
                root: String::new(),
                content: String::new(),
                files: 0,
                bytes: 0,
                done: None,
                refs: None,
                skipped: Vec::new(),
            },
            since,
        }
    }

    #[test]
    fn a_copy_alone_lists_what_is_different_and_says_it_knows_no_more() {
        let since = Diff {
            changed: vec!["src/lib.rs".into()],
            added: vec!["new.rs".into()],
            deleted: vec!["old/".into()],
            more_deleted: 4,
        };
        let now = UNIX_EPOCH + Duration::from_millis(1_790_000_600_000);
        let r = copy_receipt(&moment(Why::Working, since), "~/api", now);
        let md = r.markdown();
        assert!(
            md.contains("**Files:** 3 files: 1 added, 1 edited, 1 deleted"),
            "{md}"
        );
        assert!(md.contains("- `src/lib.rs` edited\n"), "{md}");
        assert!(md.contains("- Agent: Claude\n"), "{md}");
        assert!(md.contains("**Prompt**\n\nunknown"), "{md}");
        assert!(md.contains("**Commands:** unknown"), "{md}");
        assert!(md.contains("whoever changed them"), "{md}");
        assert!(md.contains("4 more files deleted"), "{md}");
        assert_eq!(
            copied(&r, false),
            "Copied what changed since the copy as Markdown: 3 files"
        );
    }

    #[test]
    fn a_restore_copy_says_a_restore_took_it() {
        let now = UNIX_EPOCH + Duration::from_millis(1_790_000_600_000);
        let md =
            copy_receipt(&moment(Why::BeforeRestore, Diff::default()), "~/api", now).markdown();
        assert!(md.contains("A restore took this copy, not a turn"), "{md}");
    }

    #[test]
    fn the_share_is_given_only_for_a_turn_inside_the_current_window() {
        let w = kennel::receipt::Window { percent: 12.0 };
        let start = 1_790_000_000_000;
        assert_eq!(in_window(Some((w, start)), start + 1), Some(w));
        assert_eq!(in_window(Some((w, start)), start), Some(w));
        assert_eq!(in_window(Some((w, start)), start - 1), None);
        assert_eq!(in_window(None, start), None);
    }

    #[test]
    fn the_toast_counts_files_and_commands() {
        let r = Receipt {
            files: Some(Vec::new()),
            commands: Some(vec![Ran {
                command: "make".into(),
                agent: false,
                typed: false,
            }]),
            ..Receipt::default()
        };
        assert_eq!(
            copied(&r, true),
            "Copied the turn as Markdown: 0 files, 1 command"
        );
    }
}
