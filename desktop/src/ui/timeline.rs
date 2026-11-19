// A tab's timeline: every copy kennel kept of its folder (undo.rs), newest
// first, each with when it was taken, which tab and agent was about to work,
// and what changed in the folder since. Pick files or take everything, see
// exactly what a restore would do, restore, and undo that from the toast.
// The copies are read and the restore runs off the UI thread.

use std::collections::BTreeSet;
use std::ops::Range;
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use kennel::paths::tilde;
use kennel::snapshots::refs::{self, RefChange};
use kennel::snapshots::{
    self, Change, ChangeKind, Label, Left, Moment, Pick, Plan, Restored, Skipped, Store, Why,
};
use kennel::term::Activity;

use super::controls::{
    Kind, Size, TOOLTIP_DELAY, Tone, badge, button_sized, checkbox, divider, empty_state,
    key_button, ringed, section_label, sheet_header, start, tooltip,
};
use super::style::px;
use super::style::{INSET_X, R_MD, R_SM, R_XS, S2, S6, S8, S12, S16, Type};
use super::style::{TypeExt, W_SHEET, hairline, stroke};
use super::theme::{self, MONO_12, Tokens};
use super::toasts::{Act, Note};
use super::workspace::{Overlay, Workspace};
use crate::attention::ago;
use crate::clock::clock;
use crate::keys;
use crate::procs;
use crate::undo;

pub const WIDTH: f32 = W_SHEET;
pub const TOP: f32 = 0.08;
pub const ICON: &str = "icons/undo-2.svg";
// The column of copies, and how tall both columns are.
const LIST_W: f32 = 300.;
const BODY_H: f32 = 420.;
const MOMENT_ROW: f32 = 62.;
// The rail's column at a copy's left, as wide as an icon, and the dot on it.
const RAIL_COLUMN: f32 = super::style::ICON;
const RAIL_DOT: f32 = 6.;
// The group a copy's row and its ring answer the pointer as.
const MOMENT: &str = "moment";
const FILE_ROW: f32 = 28.;
const FOOTER: f32 = 52.;
// Files a "not kept" line names before it says how many more.
const SKIPPED_NAMED: usize = 3;

pub struct Timeline {
    pub tab: u64,
    pub folder: PathBuf,
    name: String,
    load: Load,
    // The copy shown on the right, by its place in the list.
    selected: usize,
    // Files ticked in it; none ticked restores everything.
    picked: BTreeSet<String>,
    // Whether files that are new since the copy go too.
    remove: bool,
    preview: Option<Preview>,
    // The moments, files and a preview's lines draw only the rows in view:
    // a busy folder keeps hundreds of copies, and an rm -rf of a big
    // project lists tens of thousands of files.
    moments: UniformListScrollHandle,
    files: UniformListScrollHandle,
    planned: UniformListScrollHandle,
    // Which opening this is, so a read started for an earlier one is
    // dropped.
    serial: u64,
    // The copy to show first once the list is read, by its id: the one the
    // tripwire took before a command (ui/tripwire.rs).
    wanted: Option<String>,
    // For each copy, in the list's order, the branches and stash entries
    // lost since (kennel::snapshots::refs).
    git: Vec<Vec<RefChange>>,
    // The preview is of undoing only the turn the selected copy ended
    // (Store::turn_plan), not of restoring that copy.
    undoing_turn: bool,
}

enum Load {
    Reading,
    Ready(Vec<Moment>),
    Failed(String),
    // The home folder itself, a whole disk or a folder of keys, which
    // kennel never copies.
    Uncovered(snapshots::Uncovered),
}

enum Preview {
    Planning,
    Ready(Plan),
    Restoring(Plan),
    Failed(String, Option<Plan>),
}

impl Timeline {
    pub(super) fn moment(&self) -> Option<&Moment> {
        match &self.load {
            Load::Ready(moments) => moments.get(self.selected),
            _ => None,
        }
    }

    fn count(&self) -> usize {
        match &self.load {
            Load::Ready(moments) => moments.len(),
            _ => 0,
        }
    }

    fn lost_refs(&self) -> &[RefChange] {
        self.git.get(self.selected).map_or(&[], Vec::as_slice)
    }

    pub fn step(&mut self, step: isize) {
        if self.preview.is_some() {
            return;
        }
        let last = self.count().saturating_sub(1) as isize;
        let next = (self.selected as isize + step).clamp(0, last.max(0)) as usize;
        if next != self.selected {
            self.select(next);
            self.moments.scroll_to_item(next, ScrollStrategy::Nearest);
        }
    }

    fn select(&mut self, ix: usize) {
        self.selected = ix;
        self.picked.clear();
        self.files.scroll_to_item(0, ScrollStrategy::Top);
    }

    fn pick(&self) -> Pick {
        match self.picked.is_empty() {
            true => Pick::All,
            false => Pick::Paths(self.picked.iter().cloned().collect()),
        }
    }

    // Whether esc should only step back out of the preview.
    pub fn in_preview(&self) -> bool {
        self.preview.is_some()
    }

    pub fn back(&mut self) {
        if !matches!(self.preview, Some(Preview::Restoring(_))) {
            self.preview = None;
        }
    }
}

// A file that differs now, as the right column lists it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Since {
    Deleted,
    Changed,
    New,
}

impl Since {
    fn label(self) -> &'static str {
        match self {
            Since::Deleted => "Deleted",
            Since::Changed => "Changed",
            Since::New => "New",
        }
    }

    fn tone(self) -> Tone {
        match self {
            Since::Deleted => Tone::Danger,
            Since::Changed => Tone::Neutral,
            Since::New => Tone::Accent,
        }
    }
}

// A row of the files that differ now: a file, or how many more deleted
// ones a folder gone whole held than the timeline names.
#[derive(Debug, PartialEq, Eq)]
enum Line<'a> {
    File(Since, &'a str),
    More(usize),
}

// The rows, deleted first (and how many more), then changed, then new:
// how many, and the one at a place in that order.
fn since_count(moment: &Moment) -> usize {
    let diff = &moment.since;
    let more = usize::from(diff.more_deleted > 0);
    diff.deleted.len() + more + diff.changed.len() + diff.added.len()
}

fn since_line(moment: &Moment, ix: usize) -> Option<Line<'_>> {
    let diff = &moment.since;
    let more = usize::from(diff.more_deleted > 0);
    let (deleted, changed) = (diff.deleted.len(), diff.changed.len());
    let (kind, path) = if ix < deleted {
        (Since::Deleted, diff.deleted.get(ix))
    } else if ix < deleted + more {
        return Some(Line::More(diff.more_deleted));
    } else if ix < deleted + more + changed {
        (Since::Changed, diff.changed.get(ix - deleted - more))
    } else {
        (Since::New, diff.added.get(ix - deleted - more - changed))
    };
    Some(Line::File(kind, path?.as_str()))
}

// What one part of a copy's tally counts, which picks its color.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Count {
    Changed,
    New,
    Deleted,
    Same,
}

// "3 changed +1 new −2 deleted", signed like a diff, or that nothing did.
fn counts(moment: &Moment) -> Vec<(String, Count)> {
    let diff = &moment.since;
    let mut parts = Vec::new();
    if !diff.changed.is_empty() {
        parts.push((format!("{} changed", diff.changed.len()), Count::Changed));
    }
    if !diff.added.is_empty() {
        parts.push((format!("+{} new", diff.added.len()), Count::New));
    }
    let deleted = diff.deleted.len() + diff.more_deleted;
    if deleted > 0 {
        parts.push((format!("−{deleted} deleted"), Count::Deleted));
    }
    if parts.is_empty() {
        parts.push(("Same as now".into(), Count::Same));
    }
    parts
}

fn files(n: usize) -> String {
    match n {
        1 => "1 file".into(),
        n => format!("{n} files"),
    }
}

// "120 bytes", "4 KB", "3.2 MB": a project's files are often small, which
// procs::size would round up to a megabyte.
pub(super) fn bytes(n: u64) -> String {
    const KB: u64 = 1024;
    match n {
        0..KB => format!("{n} bytes"),
        KB..1_048_576 => format!("{} KB", n.div_ceil(KB)),
        _ => procs::size(n),
    }
}

fn wall(at: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_millis(at)
}

// "big.iso (2.0 GB) and 2 more over 50 MB", for what a copy left out.
fn not_kept(skipped: &[Skipped]) -> Option<String> {
    let large: Vec<&Skipped> = skipped.iter().filter(|s| s.why == Left::Large).collect();
    let other = skipped.len() - large.len();
    let mut parts = Vec::new();
    if !large.is_empty() {
        let named: Vec<String> = large
            .iter()
            .take(SKIPPED_NAMED)
            .map(|s| format!("{} ({})", s.path, procs::size(s.size)))
            .collect();
        let more = large.len().saturating_sub(SKIPPED_NAMED);
        let limit = procs::size(snapshots::MAX_FILE);
        let mut text = named.join(", ");
        if more > 0 {
            text.push_str(&format!(" and {more} more"));
        }
        parts.push(format!("{text}, over {limit}"));
    }
    if other > 0 {
        parts.push(format!("{} kennel couldn't read", files(other)));
    }
    (!parts.is_empty()).then(|| format!("Not kept: {}", parts.join("; ")))
}

impl Workspace {
    // From the tab's menu, its key, or the key sheet: the timeline of the
    // tab's folder.
    pub(super) fn open_timeline(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        self.open_timeline_at(id, None, window, cx);
    }

    // The same, on the copy `wanted` names once the list is read.
    pub(super) fn open_timeline_at(
        &mut self,
        id: u64,
        wanted: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(tab) = self.kennel.by_id(id) else {
            return;
        };
        let timeline = Timeline {
            tab: id,
            folder: tab.spec.cwd.clone(),
            name: tab.name(),
            load: Load::Reading,
            selected: 0,
            picked: BTreeSet::new(),
            remove: false,
            preview: None,
            moments: UniformListScrollHandle::new(),
            files: UniformListScrollHandle::new(),
            planned: UniformListScrollHandle::new(),
            serial: self.opened + 1,
            wanted,
            git: Vec::new(),
            undoing_turn: false,
        };
        self.open_overlay(Overlay::Timeline(Box::new(timeline)), window, cx);
        self.read_timeline(cx);
    }

    pub(super) fn show_timeline(
        &mut self,
        _: &crate::actions::ShowTimeline,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match &self.overlay {
            // Not while a restore is planned or under way: that holds.
            Some(Overlay::Timeline(timeline)) if !timeline.in_preview() => {
                self.close_overlay(window, cx)
            }
            _ => {
                if let Some(id) = self.kennel.tab().map(|t| t.id)
                    && self.make_way(window, cx)
                {
                    self.open_timeline(id, window, cx);
                }
            }
        }
    }

    // Reads the copies again, keeping the one picked when it is still there.
    pub(super) fn read_timeline(&mut self, cx: &mut Context<Self>) {
        let Some(Overlay::Timeline(timeline)) = &self.overlay else {
            return;
        };
        let (serial, folder) = (timeline.serial, timeline.folder.clone());
        let state = self.kennel.state_dir().to_path_buf();
        let options = self.prefs.undo_options();
        let home = self.kennel.home.clone();
        cx.spawn(async move |this, cx| {
            let read = cx
                .background_spawn(async move {
                    if let Some(why) = snapshots::uncovered(&folder, &home) {
                        return (Load::Uncovered(why), Vec::new());
                    }
                    let read = Store::open(&state, &folder)
                        .and_then(|store| store.timeline(&options).map(|(moments, _)| moments));
                    match read {
                        Ok(moments) => {
                            let seen: Vec<_> =
                                moments.iter().map(|m| m.snapshot.refs.as_ref()).collect();
                            let git = match seen.iter().any(Option::is_some) {
                                true => refs::changes(&folder, &seen),
                                false => Vec::new(),
                            };
                            (Load::Ready(moments), git)
                        }
                        Err(err) => (Load::Failed(err.to_string()), Vec::new()),
                    }
                })
                .await;
            let (read, git) = read;
            let _ = this.update(cx, |this, cx| {
                let Some(Overlay::Timeline(timeline)) = &mut this.overlay else {
                    return;
                };
                if timeline.serial != serial {
                    return;
                }
                let kept = (timeline.wanted.take())
                    .or_else(|| timeline.moment().map(|m| m.snapshot.id.clone()));
                if let Load::Ready(moments) = &read {
                    timeline.selected = kept
                        .and_then(|id| moments.iter().position(|m| m.snapshot.id == id))
                        .unwrap_or(0);
                    timeline
                        .moments
                        .scroll_to_item(timeline.selected, ScrollStrategy::Center);
                }
                timeline.git = git;
                timeline.load = read;
                cx.notify();
            });
        })
        .detach();
    }

    // Enter: from the copies, the preview of restoring the picked files;
    // from the preview, the restore.
    pub(super) fn submit_timeline(&mut self, cx: &mut Context<Self>) {
        let Some(Overlay::Timeline(timeline)) = &mut self.overlay else {
            return;
        };
        match &timeline.preview {
            None => self.plan_restore(cx),
            Some(Preview::Ready(plan)) if !plan.changes.is_empty() => {
                let plan = plan.clone();
                self.run_restore(plan, cx);
            }
            _ => {}
        }
    }

    fn plan_restore(&mut self, cx: &mut Context<Self>) {
        let Some(Overlay::Timeline(timeline)) = &mut self.overlay else {
            return;
        };
        let Some(moment) = timeline.moment() else {
            return;
        };
        let id = moment.snapshot.id.clone();
        let (pick, remove) = (timeline.pick(), timeline.remove);
        let (serial, folder) = (timeline.serial, timeline.folder.clone());
        timeline.preview = Some(Preview::Planning);
        timeline.undoing_turn = false;
        let state = self.kennel.state_dir().to_path_buf();
        let options = self.prefs.undo_options();
        cx.spawn(async move |this, cx| {
            let planned = cx
                .background_spawn(async move {
                    Store::open(&state, &folder)?.plan(&id, &pick, remove, &options)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                let Some(Overlay::Timeline(timeline)) = &mut this.overlay else {
                    return;
                };
                if timeline.serial != serial || !matches!(timeline.preview, Some(Preview::Planning))
                {
                    return;
                }
                timeline.preview = Some(match planned {
                    Ok(plan) => Preview::Ready(plan),
                    Err(err) => Preview::Failed(err.to_string(), None),
                });
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn run_restore(&mut self, plan: Plan, cx: &mut Context<Self>) {
        let Some(Overlay::Timeline(timeline)) = &mut self.overlay else {
            return;
        };
        let (serial, folder, name, tab) = (
            timeline.serial,
            timeline.folder.clone(),
            timeline.name.clone(),
            timeline.tab,
        );
        timeline.preview = Some(Preview::Restoring(plan.clone()));
        let label = self.restore_label(tab);
        let state = self.kennel.state_dir().to_path_buf();
        let options = self.prefs.undo_options();
        let undo_folder = folder.clone();
        cx.spawn(async move |this, cx| {
            let shown = plan.clone();
            let done = cx
                .background_spawn(async move {
                    Store::open(&state, &folder)?.restore(&plan, label, &options)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                let open =
                    matches!(&this.overlay, Some(Overlay::Timeline(t)) if t.serial == serial);
                match done {
                    Ok(done) => {
                        if open {
                            this.dismiss(cx);
                            this.if_shown(cx, |this, window, cx| this.focus_active(window, cx));
                        }
                        let text = restored_text(&done, &name);
                        this.changes_under(&undo_folder, cx);
                        let act = (!done.touched.is_empty())
                            .then(|| Act::Unrestore(Box::new((undo_folder, name.clone(), done))));
                        this.notice(Note::Done, text, act, cx);
                    }
                    Err(err) => {
                        if let Some(Overlay::Timeline(timeline)) = &mut this.overlay
                            && timeline.serial == serial
                        {
                            timeline.preview = Some(Preview::Failed(err.to_string(), Some(shown)));
                        } else {
                            this.toast(format!("Couldn't restore {name}: {err}"), true, cx);
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    // "claude in api-fix", for the first tab whose agent is at work in the
    // folder now.
    pub(super) fn at_work_in(&self, folder: &std::path::Path) -> Option<String> {
        let tab = self.kennel.tabs.iter().find(|t| {
            t.running()
                && t.activity == Activity::Working
                && kennel::platform::same_path(&t.spec.cwd, folder)
        })?;
        let (agent, name) = (tab.spec.label().to_string(), tab.name());
        Some(match agent == name {
            true => agent,
            false => format!("{agent} in {name}"),
        })
    }

    // "Undo this turn" on the copy that ended a turn: a preview of putting
    // back, from the turn's first copy, only what the turn changed and is
    // still as it left it. `enter` then restores it like any other plan,
    // with its own copy first, so it can be undone from the toast.
    fn plan_turn(&mut self, cx: &mut Context<Self>) {
        let Some(Overlay::Timeline(timeline)) = &mut self.overlay else {
            return;
        };
        let Some(moment) = timeline.moment() else {
            return;
        };
        if moment.snapshot.label.why != Why::TurnEnded {
            return;
        }
        let end = moment.snapshot.clone();
        let (serial, folder) = (timeline.serial, timeline.folder.clone());
        timeline.preview = Some(Preview::Planning);
        timeline.undoing_turn = true;
        let state = self.kennel.state_dir().to_path_buf();
        let options = self.prefs.undo_options();
        cx.spawn(async move |this, cx| {
            let planned = cx
                .background_spawn(async move {
                    let store = Store::open(&state, &folder)?;
                    let start = (store.turn_start(&end))
                        .map_err(|why| snapshots::Error::Blocked(why.into()))?;
                    store
                        .turn_plan(&start.id, &end.id, &options)
                        .map(|t| t.plan)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                let Some(Overlay::Timeline(timeline)) = &mut this.overlay else {
                    return;
                };
                if timeline.serial != serial || !matches!(timeline.preview, Some(Preview::Planning))
                {
                    return;
                }
                timeline.preview = Some(match planned {
                    Ok(plan) => Preview::Ready(plan),
                    Err(err) => Preview::Failed(err.to_string(), None),
                });
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    // "Bring back" on a branch or stash entry lost since the copy: a new
    // branch at the old commit, or the entry back in the stash, never a
    // branch moved (refs::bring_back). The list is read again after.
    fn bring_back_ref(&mut self, ix: usize, cx: &mut Context<Self>) {
        let Some(Overlay::Timeline(timeline)) = &self.overlay else {
            return;
        };
        let Some(change) = timeline.lost_refs().get(ix).cloned() else {
            return;
        };
        let folder = timeline.folder.clone();
        cx.spawn(async move |this, cx| {
            let done = cx
                .background_spawn(async move { refs::bring_back(&folder, &change) })
                .await;
            let _ = this.update(cx, |this, cx| {
                match done {
                    Ok(text) => this.done(text, cx),
                    Err(err) => this.toast(format!("Couldn't bring it back: {err}"), true, cx),
                }
                this.read_timeline(cx);
            });
        })
        .detach();
    }

    // The label the snapshot taken just before a restore gets.
    fn restore_label(&self, tab: u64) -> Label {
        match self.kennel.by_id(tab) {
            Some(tab) => undo::label(tab, Why::BeforeRestore),
            None => Label {
                why: Why::BeforeRestore,
                ..Label::default()
            },
        }
    }

    // The toast's undo: the same paths back from the copy the restore took
    // first, and what the restore brought back removed.
    pub(super) fn undo_restore(
        &mut self,
        folder: PathBuf,
        name: String,
        done: Restored,
        cx: &mut Context<Self>,
    ) {
        let state = self.kennel.state_dir().to_path_buf();
        let options = self.prefs.undo_options();
        let undone_in = folder.clone();
        let label = Label {
            why: Why::BeforeUndo,
            ..Label::default()
        };
        cx.spawn(async move |this, cx| {
            let undone = cx
                .background_spawn(async move {
                    let store = Store::open(&state, &folder)?;
                    let (id, pick, remove) = done.undo();
                    let plan = store.plan(&id, &pick, remove, &options)?;
                    store.restore(&plan, label, &options)
                })
                .await;
            let _ = this.update(cx, |this, cx| match undone {
                Ok(_) => {
                    this.done(format!("Undid the restore in {name}"), cx);
                    this.changes_under(&undone_in, cx);
                }
                Err(err) => this.toast(format!("Couldn't undo the restore: {err}"), true, cx),
            });
        })
        .detach();
    }

    // KENNEL_DEMO's timeline-pick=PATH and timeline-remove, as a click would.
    #[cfg(debug_assertions)]
    pub(super) fn demo_timeline(&mut self, step: &str, arg: &str, cx: &mut Context<Self>) {
        if let Some(Overlay::Timeline(timeline)) = &mut self.overlay {
            match step {
                "timeline-remove" => timeline.remove = !timeline.remove,
                _ => {
                    timeline.picked.insert(arg.replace('_', " "));
                }
            }
            cx.notify();
        }
    }

    // A copy just kept, of the folder the open timeline shows: it joins the
    // list, unless a preview is up.
    pub(super) fn timeline_heard(&mut self, folder: &std::path::Path, cx: &mut Context<Self>) {
        let reread = matches!(
            &self.overlay,
            Some(Overlay::Timeline(t)) if t.folder == folder && t.preview.is_none()
        );
        if reread {
            self.read_timeline(cx);
        }
    }

    pub(super) fn render_timeline(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let t = theme::tokens(cx).clone();
        let home = self.kennel.home.clone();
        let undo_on = self.prefs.undo;
        let Some(Overlay::Timeline(timeline)) = &self.overlay else {
            return Empty.into_any_element();
        };
        let folder = tilde(&timeline.folder, &home);
        let header = sheet_header(ICON, format!("Undo changes in {}", timeline.name), &t)
            .pr(px(S16))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_right()
                    .whitespace_nowrap()
                    .overflow_hidden()
                    .typ(Type::Mono)
                    .text_color(t.text_muted)
                    .child(start(&folder, 48)),
            );
        let body = match &timeline.load {
            Load::Reading => centered(
                div()
                    .typ(Type::Small)
                    .text_color(t.text_muted)
                    .child("Reading the copies…"),
            ),
            Load::Uncovered(why) => centered(empty_state(
                ICON,
                "No copies of this folder",
                undo::uncovered_line(*why),
                &t,
            )),
            Load::Failed(err) => centered(empty_state(
                ICON,
                "Couldn't read the copies",
                err.clone(),
                &t,
            )),
            Load::Ready(moments) if moments.is_empty() => {
                let line = if undo_on {
                    "kennel keeps one when an agent in a tab here starts or goes to work"
                } else {
                    "Undo is off. Turn it on in Settings, under Undo"
                };
                centered(empty_state(ICON, "No copies yet", line, &t))
            }
            Load::Ready(_) => self.timeline_columns(&t, cx),
        };
        div()
            .flex()
            .flex_col()
            .min_h_0()
            .child(header)
            .child(divider(false, &t))
            .child(body)
            .into_any_element()
    }

    fn timeline_columns(&self, t: &Tokens, cx: &mut Context<Self>) -> Div {
        let Some(Overlay::Timeline(timeline)) = &self.overlay else {
            return div();
        };
        let Load::Ready(moments) = &timeline.load else {
            return div();
        };
        let rows = uniform_list(
            "timeline-moments",
            moments.len(),
            cx.processor(|this, range: Range<usize>, _, cx| this.timeline_moment_rows(range, cx)),
        )
        .track_scroll(&timeline.moments)
        .size_full()
        .p(px(S6));
        let list = div()
            .relative()
            .flex_none()
            .w(px(LIST_W))
            .h(px(BODY_H))
            .child(rows)
            .vertical_scrollbar(&timeline.moments);
        let right = match &timeline.preview {
            None => self.timeline_files(timeline, t, cx),
            Some(preview) => self.timeline_preview(timeline, preview, t, cx),
        };
        div()
            .flex()
            .flex_none()
            .child(list)
            .child(divider(true, t))
            .child(right.flex_1().min_w_0().h(px(BODY_H)))
    }

    // What differs now from the copy picked, with boxes to pick files.
    fn timeline_files(&self, timeline: &Timeline, t: &Tokens, cx: &mut Context<Self>) -> Div {
        let Some(moment) = timeline.moment() else {
            return div();
        };
        let snapshot = &moment.snapshot;
        let now = SystemTime::now();
        let title = div()
            .typ(Type::Heading)
            .text_color(t.text_primary)
            .child(undo::describe(snapshot));
        let kept = format!(
            "{} · {} · {}",
            clock(wall(snapshot.at), now),
            files(snapshot.files as usize),
            bytes(snapshot.bytes)
        );
        let top = div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(S2))
            .px(px(S16))
            .pt(px(S12))
            .pb(px(S8))
            .child(title)
            .child(div().typ(Type::Small).text_color(t.text_muted).child(kept))
            .children(self.receipts.get(&snapshot.id).map(|receipt| {
                div()
                    .typ(Type::Small)
                    .text_color(t.text_secondary)
                    .child(receipt.clone())
            }));
        let ends_turn = snapshot.label.why == Why::TurnEnded;
        let undo_turn = button_sized(
            "timeline-undo-turn",
            "Undo this turn…",
            Kind::Secondary,
            Size::Lg,
            t,
        )
        .on_click(cx.listener(|this, _, _, cx| this.plan_turn(cx)));
        let count = since_count(moment);
        let remove = timeline.remove;
        let any_new = !moment.since.added.is_empty();
        let list: AnyElement = if count == 0 {
            div()
                .flex()
                .flex_1()
                .items_center()
                .justify_center()
                .child(empty_state(
                    "icons/check.svg",
                    "Nothing changed since",
                    "The files are as this copy has them",
                    t,
                ))
                .into_any_element()
        } else {
            // The heading is the list's first row, as tall as the others.
            let list = uniform_list(
                "timeline-files",
                count + 1,
                cx.processor(|this, range: Range<usize>, _, cx| this.timeline_file_rows(range, cx)),
            )
            .track_scroll(&timeline.files)
            .size_full()
            .px(px(S6));
            div()
                .relative()
                .flex_1()
                .min_h_0()
                .child(list)
                .vertical_scrollbar(&timeline.files)
                .into_any_element()
        };
        let skipped = not_kept(&snapshot.skipped).map(|text| {
            div()
                .flex_none()
                .px(px(S16))
                .pt(px(S8))
                .typ(Type::Small)
                .text_color(t.text_muted)
                .child(text)
        });
        let git = timeline.lost_refs().iter().enumerate().map(|(ix, change)| {
            let bring = button_sized(
                ("timeline-git", ix),
                "Bring back",
                Kind::Secondary,
                Size::Md,
                t,
            )
            .on_click(cx.listener(move |this, _, _, cx| this.bring_back_ref(ix, cx)));
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(S8))
                .px(px(S16))
                .pt(px(S8))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .typ(Type::Small)
                        .text_color(t.text_secondary)
                        .child(change.describe()),
                )
                .child(bring)
        });
        let label = match timeline.picked.len() {
            0 => "Restore everything…".to_string(),
            n => format!("Restore {}…", files(n)),
        };
        let restore = key_button("timeline-preview", &label, "enter", Kind::Primary, t)
            .on_click(cx.listener(|this, _, _, cx| this.plan_restore(cx)));
        let copy_key = keys::key("copy-receipt");
        let copy = key_button(
            "timeline-receipt",
            "Copy as Markdown",
            &copy_key,
            Kind::Secondary,
            t,
        )
        .on_click(cx.listener(|this, _, _, cx| this.copy_moment_receipt(cx)));
        let remove_box = any_new.then(|| {
            let ticked = if remove {
                Toggled::True
            } else {
                Toggled::False
            };
            let words = "Also remove files that are new since";
            ringed(div().id("timeline-remove"), Role::CheckBox, words, t)
                .aria_toggled(ticked)
                .rounded(px(R_XS))
                .flex()
                .items_center()
                .gap(px(S8))
                .cursor_pointer()
                .typ(Type::Small)
                .text_color(t.text_secondary)
                .child(checkbox(remove, t))
                .child("Also remove files that are new since")
                .on_click(cx.listener(|this, _, _, cx| {
                    if let Some(Overlay::Timeline(timeline)) = &mut this.overlay {
                        timeline.remove = !timeline.remove;
                        if !timeline.remove {
                            let added = timeline
                                .moment()
                                .map(|m| m.since.added.clone())
                                .unwrap_or_default();
                            timeline.picked.retain(|p| !added.contains(p));
                        }
                        cx.notify();
                    }
                }))
        });
        let footer = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(S12))
            .h(px(FOOTER))
            .px(px(S16))
            .child(div().flex_1().min_w_0().children(remove_box))
            .when(ends_turn, |el| el.child(undo_turn))
            .child(copy)
            .when(count > 0, |el| el.child(restore));
        div()
            .flex()
            .flex_col()
            .child(top)
            .child(list)
            .children(skipped)
            .children(git)
            .child(divider(false, t))
            .child(footer)
    }

    // Exactly what restoring would do, before it does it.
    fn timeline_preview(
        &self,
        timeline: &Timeline,
        preview: &Preview,
        t: &Tokens,
        cx: &mut Context<Self>,
    ) -> Div {
        let Some(moment) = timeline.moment() else {
            return div();
        };
        let now = SystemTime::now();
        let title = match timeline.undoing_turn {
            true => "Undo this turn".to_string(),
            false => format!("Restore to {}", clock(wall(moment.snapshot.at), now)),
        };
        let top = div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(S2))
            .px(px(S16))
            .pt(px(S12))
            .pb(px(S8))
            .child(div().typ(Type::Heading).child(title))
            .child(
                div()
                    .typ(Type::Small)
                    .text_color(t.text_muted)
                    .child(undo::describe(&moment.snapshot)),
            );
        let back = key_button("timeline-back", "Back", "esc", Kind::Ghost, t).on_click(
            cx.listener(|this, _, _, cx| {
                if let Some(Overlay::Timeline(timeline)) = &mut this.overlay {
                    timeline.back();
                    cx.notify();
                }
            }),
        );
        let (body, action, note): (AnyElement, Option<Stateful<Div>>, Option<String>) =
            match preview {
                Preview::Planning => (
                    centered(
                        div()
                            .typ(Type::Small)
                            .text_color(t.text_muted)
                            .child("Comparing with the folder…"),
                    )
                    .into_any_element(),
                    None,
                    None,
                ),
                Preview::Failed(err, plan) => {
                    let body = match plan {
                        Some(plan) => self
                            .timeline_plan_list(timeline, plan, cx)
                            .into_any_element(),
                        None => div().flex_1().into_any_element(),
                    };
                    (body, None, Some(err.clone()))
                }
                Preview::Ready(plan) | Preview::Restoring(plan) => {
                    let restoring = matches!(preview, Preview::Restoring(_));
                    let n = plan.changes.len();
                    if n == 0 && plan.blocked.is_empty() {
                        let body = centered(empty_state(
                            "icons/check.svg",
                            "Nothing to restore",
                            "The files picked are as this copy has them",
                            t,
                        ))
                        .into_any_element();
                        (body, None, None)
                    } else if n == 0 {
                        // Only what it leaves alone, and why.
                        let body = self.timeline_plan_list(timeline, plan, cx);
                        (body.into_any_element(), None, None)
                    } else {
                        let label = if restoring {
                            "Restoring…".to_string()
                        } else {
                            format!("Restore {}", files(n))
                        };
                        let button =
                            key_button("timeline-restore", &label, "enter", Kind::Primary, t)
                                .when(!restoring, |el| {
                                    el.on_click(
                                        cx.listener(|this, _, _, cx| this.submit_timeline(cx)),
                                    )
                                })
                                .when(restoring, |el| el.opacity(0.6));
                        let body = self.timeline_plan_list(timeline, plan, cx);
                        (body.into_any_element(), Some(button), None)
                    }
                }
            };
        let said = note.map(|err| {
            div()
                .typ(Type::Small)
                .text_color(t.danger_text)
                .child(err)
                .into_any_element()
        });
        // A restore can't stop an agent writing at the same time, and what
        // it writes after kennel's copy and before the restore reaches that
        // file is in no copy.
        let promise = match self.at_work_in(&timeline.folder) {
            Some(who) => div()
                .typ(Type::Small)
                .text_color(t.warn_text)
                .child(format!(
                    "Stop {who} first: what it writes meanwhile may be lost"
                ))
                .into_any_element(),
            None => div()
                .typ(Type::Small)
                .text_color(t.text_muted)
                .child("kennel keeps a copy of what this replaces first, so it can be undone")
                .into_any_element(),
        };
        let footer = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(S8))
            .h(px(FOOTER))
            .px(px(S16))
            .child(div().flex_1().min_w_0().child(said.unwrap_or(promise)))
            .child(back)
            .children(action);
        div()
            .flex()
            .flex_col()
            .child(top)
            .child(body)
            .child(divider(false, t))
            .child(footer)
    }
}

impl Workspace {
    // The rows of the moments list in view, one copy each.
    fn timeline_moment_rows(
        &mut self,
        range: Range<usize>,
        cx: &mut Context<Workspace>,
    ) -> Vec<AnyElement> {
        let t = theme::tokens(cx).clone();
        let Some(Overlay::Timeline(timeline)) = self.listed_overlay() else {
            return Vec::new();
        };
        let Load::Ready(moments) = &timeline.load else {
            return Vec::new();
        };
        let selected = timeline.selected;
        let now = SystemTime::now();
        // `last` counts from the whole list, so the rail ends on its last row.
        range
            .filter_map(|ix| {
                let moment = moments.get(ix)?;
                let last = ix + 1 == moments.len();
                Some(moment_row(ix, last, moment, ix == selected, now, &t, cx))
            })
            .collect()
    }

    // The rows of the files list in view: the heading, then the files.
    fn timeline_file_rows(
        &mut self,
        range: Range<usize>,
        cx: &mut Context<Workspace>,
    ) -> Vec<AnyElement> {
        let t = theme::tokens(cx).clone();
        let Some(Overlay::Timeline(timeline)) = self.listed_overlay() else {
            return Vec::new();
        };
        let Some(moment) = timeline.moment() else {
            return Vec::new();
        };
        range
            .filter_map(|ix| {
                if ix == 0 {
                    return Some(section_label("Differs now", &t).into_any_element());
                }
                let (kind, path) = match since_line(moment, ix - 1)? {
                    Line::File(kind, path) => (kind, path),
                    Line::More(n) => return Some(more_row(n, &t).into_any_element()),
                };
                let pickable = kind != Since::New || timeline.remove;
                let on = timeline.picked.contains(path);
                Some(file_row(ix - 1, kind, path, pickable, on, &t, cx))
            })
            .collect()
    }

    fn timeline_plan_list(&self, timeline: &Timeline, plan: &Plan, cx: &mut Context<Self>) -> Div {
        let list = uniform_list(
            "timeline-plan",
            plan_lines(plan).len(),
            cx.processor(|this, range: Range<usize>, _, cx| this.timeline_plan_rows(range, cx)),
        )
        .track_scroll(&timeline.planned)
        .size_full()
        .px(px(S6));
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .child(list)
            .vertical_scrollbar(&timeline.planned)
    }

    fn timeline_plan_rows(
        &mut self,
        range: Range<usize>,
        cx: &mut Context<Workspace>,
    ) -> Vec<AnyElement> {
        let t = theme::tokens(cx).clone();
        let Some(Overlay::Timeline(timeline)) = self.listed_overlay() else {
            return Vec::new();
        };
        let plan = match &timeline.preview {
            Some(
                Preview::Ready(plan) | Preview::Restoring(plan) | Preview::Failed(_, Some(plan)),
            ) => plan,
            _ => return Vec::new(),
        };
        let chars = ((WIDTH - LIST_W - 60.) / MONO_12) as usize;
        let lines = plan_lines(plan);
        lines[range.start.min(lines.len())..range.end.min(lines.len())]
            .iter()
            .map(|line| match line {
                PlanLine::Head(heading, n) => section_label(*heading, &t)
                    .w_full()
                    .child(div().pr(px(S8)).typ(Type::MonoSmall).child(n.to_string()))
                    .into_any_element(),
                PlanLine::Change(change) => {
                    let shown = match &change.now {
                        Some(now) => format!("{} (now {now})", change.path),
                        None => change.path.clone(),
                    };
                    plan_row(&shown, chars, &t).into_any_element()
                }
                PlanLine::Blocked(path, why) => {
                    plan_row(&format!("{path}: {why}"), chars, &t).into_any_element()
                }
            })
            .collect()
    }
}

// One line of a preview: a group's heading and how many are in it, a change,
// or something it leaves alone and why.
enum PlanLine<'a> {
    Head(&'static str, usize),
    Change(&'a Change),
    Blocked(&'a str, &'a str),
}

// A plan's changes, grouped: what goes back, what comes back, what goes,
// and what it leaves alone and why.
fn plan_lines(plan: &Plan) -> Vec<PlanLine<'_>> {
    let groups = [
        (ChangeKind::Restore, "Put back as it was"),
        (ChangeKind::Recreate, "Brought back"),
        (ChangeKind::Remove, "Removed, new since"),
        (ChangeKind::Clear, "Removed to make room for a folder"),
    ];
    let mut lines = Vec::new();
    for (kind, heading) in groups {
        let changes: Vec<&Change> = plan.changes.iter().filter(|c| c.kind == kind).collect();
        if changes.is_empty() {
            continue;
        }
        lines.push(PlanLine::Head(heading, changes.len()));
        lines.extend(changes.into_iter().map(PlanLine::Change));
    }
    if !plan.blocked.is_empty() {
        lines.push(PlanLine::Head("Left as it is", plan.blocked.len()));
        lines.extend(
            plan.blocked
                .iter()
                .map(|(path, why)| PlanLine::Blocked(path, why)),
        );
    }
    lines
}

// A restore's toast: "Restored 3 files in api-fix".
fn restored_text(done: &Restored, name: &str) -> String {
    let n = done.restored + done.recreated + done.removed;
    match n {
        0 => format!("Nothing to restore in {name}"),
        n => format!("Restored {} in {name}", files(n)),
    }
}

fn centered(content: impl IntoElement) -> Div {
    div()
        .flex()
        .flex_1()
        .items_center()
        .justify_center()
        .min_h(px(160.))
        .px(px(S16))
        .child(content)
}

// The time axis down the list of copies: a hairline through every row's
// mark, from the first copy's dot to the last one's. Each row draws its own
// piece of it, half above its dot and half below, so the line is unbroken
// and nothing is drawn past either end.
fn rail(first: bool, last: bool, t: &Tokens) -> Div {
    let half = MOMENT_ROW / 2.;
    let piece = |top: f32| {
        div()
            .absolute()
            .top(px(top))
            .left(px((RAIL_COLUMN - 1.) / 2.))
            .w(hairline())
            .h(px(half))
            .bg(t.divider)
    };
    div()
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .w(px(RAIL_COLUMN))
        .h_full()
        .when(!first, |el| el.child(piece(0.)))
        .when(!last, |el| el.child(piece(half)))
}

// A copy's mark on the rail: a dot, or a ring for the copy kennel kept just
// before a restore, so the points you could go back past stand out. The
// picked copy's is in the marker color.
fn rail_mark(restore_point: bool, selected: bool, t: &Tokens) -> Stateful<Div> {
    let color = if selected { t.marker } else { t.text_muted };
    let mark = div()
        .id("rail-mark")
        .relative()
        .flex_none()
        .size(px(RAIL_DOT))
        .rounded_full();
    if !restore_point {
        return mark.bg(color);
    }
    // The ring is filled with the row's own color, hover and press too, made
    // opaque over the sheet's surface so the rail doesn't show through it.
    let over = |fill: Hsla| t.bg_elevated.blend(fill);
    // The picked row doesn't answer the pointer (moment_row).
    let (fill, hover, pressed) = if selected {
        let fill = over(t.selected);
        (fill, fill, fill)
    } else {
        (t.bg_elevated, over(t.hover), over(t.pressed))
    };
    mark.bg(fill)
        .group_hover(MOMENT, move |s| s.bg(hover))
        .group_active(MOMENT, move |s| s.bg(pressed))
        .border(stroke(1.5))
        .border_color(color)
}

fn moment_row(
    ix: usize,
    last: bool,
    moment: &Moment,
    selected: bool,
    now: SystemTime,
    t: &Tokens,
    cx: &mut Context<Workspace>,
) -> AnyElement {
    let snapshot = &moment.snapshot;
    let at = wall(snapshot.at);
    let age = ago(now.duration_since(at).unwrap_or_default());
    let restore_point = snapshot.label.why.restores();
    let parts = counts(moment);
    let last_part = parts.len() - 1;
    // Mono is wide: counts too long for the row cut off at its end, with
    // the last part ending in an ellipsis, never running past it.
    let mut tally = div()
        .flex()
        .min_w_0()
        .overflow_hidden()
        .items_baseline()
        .gap(px(S6))
        .typ(Type::Mono)
        .text_color(t.text_muted);
    for (i, (text, count)) in parts.into_iter().enumerate() {
        let color = match count {
            Count::New => t.ok_text,
            Count::Deleted => t.danger_text,
            Count::Changed | Count::Same => t.text_muted,
        };
        let part = div().text_color(color).child(text);
        let part = if i == last_part {
            part.min_w_0().truncate()
        } else {
            part.flex_none().whitespace_nowrap()
        };
        tally = tally.child(part);
    }
    // Clicking the picked copy does nothing, so it doesn't answer the
    // pointer; its counts then always sit on the fill theme.rs checks.
    let (hover, pressed) = if selected {
        (t.selected, t.selected)
    } else {
        (t.hover, t.pressed)
    };
    div()
        .id(("moment", ix))
        .group(MOMENT)
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(S8))
        .h(px(MOMENT_ROW))
        .pl(px(S6))
        .pr(px(INSET_X))
        .rounded(px(R_SM))
        .cursor_pointer()
        .when(selected, |el| el.bg(t.selected))
        .hover(move |s| s.bg(hover))
        .active(move |s| s.bg(pressed))
        .child(rail(ix == 0, last, t).child(rail_mark(restore_point, selected, t)))
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .justify_center()
                .gap(px(S2))
                .child(
                    div()
                        .flex()
                        .items_baseline()
                        .gap(px(S8))
                        .child(
                            div()
                                .flex_none()
                                .typ(Type::Mono)
                                .text_color(t.text_primary)
                                .child(clock(at, now)),
                        )
                        .child(div().flex_1())
                        .child(
                            div()
                                .flex_none()
                                .typ(Type::Mono)
                                .text_color(t.text_muted)
                                .child(age),
                        ),
                )
                .child(
                    div()
                        .truncate()
                        .typ(Type::Small)
                        .text_color(t.text_secondary)
                        .child(undo::describe(snapshot)),
                )
                .child(tally),
        )
        .on_click(cx.listener(move |this, _, _, cx| {
            if let Some(Overlay::Timeline(timeline)) = &mut this.overlay
                && timeline.preview.is_none()
                && timeline.selected != ix
            {
                timeline.select(ix);
                cx.notify();
            }
        }))
        .into_any_element()
}

fn file_row(
    ix: usize,
    kind: Since,
    path: &str,
    pickable: bool,
    on: bool,
    t: &Tokens,
    cx: &mut Context<Workspace>,
) -> AnyElement {
    let owned = path.to_string();
    let chars = ((WIDTH - LIST_W - 160.) / MONO_12) as usize;
    // The badge says deleted in red; the path stays readable.
    let text = if pickable {
        t.text_primary
    } else {
        t.text_muted
    };
    let (hover, pressed) = (t.hover, t.pressed);
    div()
        .id(("since", ix))
        .flex()
        .flex_none()
        .items_center()
        .gap(px(S8))
        .h(px(FILE_ROW))
        .px(px(S6))
        .rounded(px(R_SM))
        .when(pickable, |el| {
            el.cursor_pointer()
                .hover(move |s| s.bg(hover))
                .active(move |s| s.bg(pressed))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(Overlay::Timeline(timeline)) = &mut this.overlay {
                        if !timeline.picked.remove(&owned) {
                            timeline.picked.insert(owned.clone());
                        }
                        cx.notify();
                    }
                }))
        })
        .when(pickable, |el| el.child(checkbox(on, t)))
        .when(!pickable, |el| {
            el.child(div().flex_none().size(px(14.)))
                .tooltip(tooltip(
                    "Kept as it is. Tick \"also remove files that are new since\" to remove it",
                    None,
                ))
                .tooltip_show_delay(TOOLTIP_DELAY)
        })
        .child(
            div()
                .flex()
                .flex_none()
                .w(px(64.))
                .child(badge(kind.label(), kind.tone(), t)),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .whitespace_nowrap()
                .overflow_hidden()
                .typ(Type::Mono)
                .text_color(text)
                .child(start(path, chars)),
        )
        .into_any_element()
}

// "And 49,000 more deleted files", after the deleted ones named, as tall as
// a file's row.
fn more_row(n: usize, t: &Tokens) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .h(px(FILE_ROW))
        .px(px(S6))
        .typ(Type::Small)
        .text_color(t.text_muted)
        .child(format!(
            "And {} more deleted, which restoring everything brings back",
            files(n)
        ))
}

// As tall as a heading, so the preview's list has rows of one height.
fn plan_row(text: &str, chars: usize, t: &Tokens) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .h(px(FILE_ROW))
        .px(px(S12))
        .rounded(px(R_MD))
        .whitespace_nowrap()
        .overflow_hidden()
        .typ(Type::Mono)
        .text_color(t.text_secondary)
        .child(start(text, chars))
}

#[cfg(test)]
mod tests {
    use super::{Count, Line, Moment, Since, bytes, counts, not_kept, since_count, since_line};
    use kennel::snapshots::{Diff, Label, Left, Skipped, Snapshot};

    fn moment(diff: Diff, skipped: Vec<Skipped>) -> Moment {
        Moment {
            snapshot: Snapshot {
                version: 1,
                id: "x".into(),
                at: 0,
                done: None,
                label: Label::default(),
                root: String::new(),
                content: String::new(),
                files: 0,
                bytes: 0,
                skipped,
                refs: None,
            },
            since: diff,
        }
    }

    #[test]
    fn rows_count_what_changed_and_deleted_lead_the_files() {
        let diff = Diff {
            changed: vec!["a".into()],
            added: vec!["n".into()],
            deleted: vec!["d1".into(), "d2".into()],
            // Under a folder gone whole, past the ones named.
            more_deleted: 40,
        };
        let m = moment(diff, Vec::new());
        assert_eq!(
            counts(&m),
            [
                ("1 changed".to_string(), Count::Changed),
                ("+1 new".to_string(), Count::New),
                ("−42 deleted".to_string(), Count::Deleted)
            ]
        );
        assert_eq!(since_count(&m), 5);
        let lines: Vec<Line> = (0..6).filter_map(|ix| since_line(&m, ix)).collect();
        assert_eq!(
            lines,
            [
                Line::File(Since::Deleted, "d1"),
                Line::File(Since::Deleted, "d2"),
                Line::More(40),
                Line::File(Since::Changed, "a"),
                Line::File(Since::New, "n")
            ]
        );
        let same = moment(Diff::default(), Vec::new());
        assert_eq!(counts(&same), [("Same as now".to_string(), Count::Same)]);
    }

    #[test]
    fn what_a_copy_left_out_is_named() {
        let big = |path: &str| Skipped {
            path: path.into(),
            size: 60 * 1024 * 1024,
            why: Left::Large,
        };
        assert_eq!(not_kept(&[]), None);
        assert_eq!(
            not_kept(&[big("a.iso")]).as_deref(),
            Some("Not kept: a.iso (60 MB), over 50 MB")
        );
        let many = [big("a"), big("b"), big("c"), big("d")];
        let said = not_kept(&many).unwrap();
        assert!(said.contains("and 1 more, over 50 MB"), "{said}");
        let unreadable = Skipped {
            path: "locked".into(),
            size: 0,
            why: Left::Unreadable,
        };
        assert_eq!(
            not_kept(&[unreadable]).as_deref(),
            Some("Not kept: 1 file kennel couldn't read")
        );
    }

    #[test]
    fn small_sizes_say_bytes_and_kilobytes() {
        assert_eq!(bytes(128), "128 bytes");
        assert_eq!(bytes(4096), "4 KB");
        assert_eq!(bytes(5 * 1024 * 1024), "5 MB");
    }
}
