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
    CHECK, Kind, Named, Size, button_off, button_sized, check_row, checkbox, divider, empty_state,
    grouped, icon, key_button, key_button_with, lift, section_label, sheet_footer,
    sheet_header_named, start, tooltip, tooltip_delay,
};
use super::marks;
use super::overlay::modal_width;
use super::style::px;
use super::style::{
    DISABLED, H_CTRL_SM, H_KEYCAP, H_LIST_ROW, H_MOMENT_ROW, H_ROW, ICON_LG, ICON_SM, MOMENT_DOT,
    R_SM, S2, S4, S6, S8, S10, S12, S16, S24, S40, Type, W_MOMENTS,
};
use super::style::{TypeExt, W_SHEET, hairline, stroke};
use super::theme::{self, MONO_AVG, Tokens};
use super::toasts::{Act, Note};
use super::workspace::{Overlay, Workspace};
use crate::clock::clock;
use crate::keys;
use crate::names;
use crate::procs;
use crate::undo;

pub const WIDTH: f32 = W_SHEET;
pub const ICON: &str = "icons/undo-2.svg";
// The box that also takes away files the copy didn't have, named the same
// in the tooltip that points to it.
const ALSO_REMOVE: &str = "Also remove files that are new since";
// The rail's column at a copy's left, as wide as an icon.
const RAIL_COLUMN: f32 = super::style::ICON;
// The group a copy's row and its ring answer the pointer as.
const MOMENT: &str = "moment";
// Every row of the files and the preview's lists, their headings too:
// uniform_list lays them all out at the height of the first.
const FILE_ROW: f32 = H_LIST_ROW;
// The right column's lists are inset this far, and their rows this far
// again, so a path starts where the title above it does.
const LIST_X: f32 = S10;
const ROW_X: f32 = S6;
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

    // Reading the copies, comparing one with the folder or restoring: a
    // spinner is on screen, so the window draws its steps (workspace.rs).
    pub fn busy(&self) -> bool {
        matches!(self.load, Load::Reading)
            || matches!(
                self.preview,
                Some(Preview::Planning | Preview::Restoring(_))
            )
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
    // A group's heading: what happened to its files since the copy.
    fn label(self) -> &'static str {
        match self {
            Since::Deleted => "Deleted since",
            Since::Changed => "Changed since",
            Since::New => "New since",
        }
    }

    // In the colors of the copy's tally: deleted red, new green.
    fn color(self, t: &Tokens) -> Hsla {
        match self {
            Since::Deleted => t.danger_text,
            Since::Changed => t.text_muted,
            Since::New => t.ok_text,
        }
    }
}

// A row of the files that differ now: a group's heading and how many files
// it holds, a file, or how many more deleted ones a folder gone whole held
// than the timeline names.
#[derive(Debug, PartialEq, Eq)]
enum Line<'a> {
    Head(Since, usize),
    File(Since, &'a str),
    More(usize),
}

// The groups, deleted first, then changed, then new: the paths named, and
// how many more there are past them.
fn since_groups(moment: &Moment) -> [(Since, &[String], usize); 3] {
    let diff = &moment.since;
    [
        (Since::Deleted, diff.deleted.as_slice(), diff.more_deleted),
        (Since::Changed, diff.changed.as_slice(), 0),
        (Since::New, diff.added.as_slice(), 0),
    ]
}

// A group's rows: its heading, its files, and the "more" line.
fn group_rows(paths: &[String], more: usize) -> usize {
    1 + paths.len() + usize::from(more > 0)
}

// How many rows the list has, and the one at a place in it. A busy folder
// lists tens of thousands, so a row is found by counting, not by building
// the list.
fn since_count(moment: &Moment) -> usize {
    since_groups(moment)
        .into_iter()
        .filter(|(_, paths, more)| paths.len() + more > 0)
        .map(|(_, paths, more)| group_rows(paths, more))
        .sum()
}

fn since_line(moment: &Moment, mut ix: usize) -> Option<Line<'_>> {
    for (kind, paths, more) in since_groups(moment) {
        if paths.len() + more == 0 {
            continue;
        }
        let rows = group_rows(paths, more);
        if ix < rows {
            return Some(match ix {
                0 => Line::Head(kind, paths.len() + more),
                ix if ix <= paths.len() => Line::File(kind, paths[ix - 1].as_str()),
                _ => Line::More(more),
            });
        }
        ix -= rows;
    }
    None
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
        n => format!("{} files", grouped(n)),
    }
}

// The same in a button's Title Case: "Restore 3 Files".
fn files_title(n: usize) -> String {
    match n {
        1 => "1 File".into(),
        n => format!("{} Files", grouped(n)),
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
        parts.push(format!("{} Kennel couldn't read", files(other)));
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
                            this.dismiss();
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

    // "Claude in api-fix", for the first tab whose agent is at work in the
    // folder now.
    pub(super) fn at_work_in(&self, folder: &std::path::Path) -> Option<String> {
        let tab = self.kennel.tabs.iter().find(|t| {
            t.running()
                && t.activity == Activity::Working
                && kennel::platform::same_path(&t.spec.cwd, folder)
        })?;
        let (agent, name) = (tab.spec.label(), tab.name());
        let shown = names::program(&tab.spec);
        Some(match agent == name {
            true => shown.to_string(),
            false => format!("{shown} in {name}"),
        })
    }

    // "Undo This Turn" on the copy that ended a turn: a preview of putting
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

    // KENNEL_DEMO's timeline-pick=PATH, timeline-remove and timeline-turn,
    // as a click would, and timeline-state=STATE, which holds the timeline
    // in a state that otherwise lasts a moment, for a screenshot: reading,
    // planning, restoring (of the preview up) or failed (the preview's
    // restore failed, or with no preview, comparing with the folder did),
    // and unreadable (the copies couldn't be read). Nothing is restored.
    #[cfg(debug_assertions)]
    pub(super) fn demo_timeline(&mut self, step: &str, arg: &str, cx: &mut Context<Self>) {
        if step == "timeline-turn" {
            return self.plan_turn(cx);
        }
        if let Some(Overlay::Timeline(timeline)) = &mut self.overlay {
            match step {
                "timeline-remove" => timeline.remove = !timeline.remove,
                "timeline-state" => {
                    // A later read or plan would put the real state back.
                    timeline.serial = timeline.serial.wrapping_add(1 << 32);
                    let shown = match timeline.preview.take() {
                        Some(Preview::Ready(plan) | Preview::Restoring(plan)) => Some(plan),
                        _ => None,
                    };
                    match arg {
                        "reading" => timeline.load = Load::Reading,
                        "unreadable" => {
                            timeline.load = Load::Failed("Permission denied (os error 13)".into())
                        }
                        "planning" => timeline.preview = Some(Preview::Planning),
                        "restoring" => timeline.preview = shown.map(Preview::Restoring),
                        _ => {
                            let err = snapshots::Error::Full.to_string();
                            timeline.preview = Some(Preview::Failed(err, shown));
                        }
                    }
                }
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

    pub(super) fn render_timeline(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = theme::tokens(cx).clone();
        let home = self.kennel.home.clone();
        let undo_on = self.prefs.undo;
        let Some(Overlay::Timeline(timeline)) = &self.overlay else {
            return Empty.into_any_element();
        };
        let folder = tilde(&timeline.folder, &home);
        // The folder in the interface's type, as the pane's header has it.
        let header = sheet_header_named(
            "timeline-title",
            ICON,
            format!("Undo Changes in {}", timeline.name),
            modal_width(WIDTH, window),
            &t,
        )
        .pr(px(S16))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_right()
                .truncate()
                .typ(Type::Small)
                .text_color(t.text_muted)
                .child(start(&folder, 48)),
        );
        let body = match &timeline.load {
            Load::Reading => centered(busy_state("Reading the copies…", &t)),
            Load::Uncovered(why) => centered(empty_state(
                ICON,
                "No copies of this folder",
                undo::uncovered_line(*why),
                &t,
            )),
            Load::Failed(err) => centered(empty_state(
                ALERT,
                "Couldn't read the copies",
                err.clone(),
                &t,
            )),
            // With undo off, the one thing to do is turn it on, so the
            // button does it where the line says so.
            Load::Ready(moments) if moments.is_empty() && undo_on => centered(empty_state(
                ICON,
                "No copies yet",
                "Kennel keeps one when an agent in a tab here starts or goes to work",
                &t,
            )),
            Load::Ready(moments) if moments.is_empty() => centered(
                empty_state(
                    ICON,
                    "No copies yet",
                    "Undo is off, so Kennel keeps none",
                    &t,
                )
                .child(
                    div().mt(px(S16)).child(
                        button_sized(
                            "timeline-undo-on",
                            "Turn On Undo",
                            Kind::Primary,
                            Size::Md,
                            &t,
                        )
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.flip("undo", window, cx);
                        })),
                    ),
                ),
            ),
            Load::Ready(_) => self.timeline_columns(&t, cx),
        };
        // The sheet fills its frame, so reading, the copies, a preview and
        // an empty folder all have the same size and nothing moves.
        div()
            .flex()
            .flex_col()
            .size_full()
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
            .id("timeline-copies")
            .list_box("Copies")
            .relative()
            .flex_none()
            .w(px(W_MOMENTS))
            .h_full()
            .child(super::scroll::elastic(
                "timeline-band-5",
                &timeline.moments,
                rows,
            ))
            .vertical_scrollbar(&timeline.moments);
        let right = match &timeline.preview {
            None => self.timeline_files(timeline, t, cx),
            Some(preview) => self.timeline_preview(timeline, preview, t, cx),
        };
        div()
            .flex()
            .flex_1()
            .min_h_0()
            .child(list)
            .child(divider(true, t))
            .child(right.flex_1().min_w_0().h_full())
    }

    // What differs now from the copy picked, with boxes to pick files.
    fn timeline_files(&self, timeline: &Timeline, t: &Tokens, cx: &mut Context<Self>) -> Div {
        let Some(moment) = timeline.moment() else {
            return div();
        };
        let snapshot = &moment.snapshot;
        let now = SystemTime::now();
        // Copying the turn is about this copy, so it sits by its name; the
        // footer is for putting files back. A small raised pill, so it reads
        // as a button and not as loose words beside the title.
        let copy_key = keys::key("copy-receipt");
        let copy = key_button_with(
            "timeline-receipt",
            "Copy as Markdown",
            &copy_key,
            Kind::Secondary,
            Size::Sm,
            false,
            t,
        )
        .on_click(cx.listener(|this, _, _, cx| this.copy_moment_receipt(cx)));
        let kept = format!(
            "{} · {} · {}",
            clock(wall(snapshot.at), now),
            files(snapshot.files as usize),
            bytes(snapshot.bytes)
        );
        let top = copy_top(undo::describe(snapshot), kept, Some(copy), t).children(
            self.receipts.get(&snapshot.id).map(|receipt| {
                div()
                    .pt(px(S4))
                    .typ(Type::Prose)
                    .text_color(t.text_secondary)
                    .child(receipt.clone())
            }),
        );
        let count = since_count(moment);
        let remove = timeline.remove;
        let any_new = !moment.since.added.is_empty();
        let list: AnyElement = if count == 0 {
            roomy(empty_state(
                DONE,
                "Nothing changed since",
                "The files are as this copy has them",
                t,
            ))
            .into_any_element()
        } else {
            let list = uniform_list(
                "timeline-files",
                count,
                cx.processor(|this, range: Range<usize>, window, cx| {
                    this.timeline_file_rows(range, window, cx)
                }),
            )
            .track_scroll(&timeline.files)
            .size_full()
            .px(px(LIST_X))
            .pb(px(S6));
            div()
                .relative()
                .flex_1()
                .min_h_0()
                .child(super::scroll::elastic(
                    "timeline-band-6",
                    &timeline.files,
                    list,
                ))
                .vertical_scrollbar(&timeline.files)
                .into_any_element()
        };
        let skipped = not_kept(&snapshot.skipped).map(|text| {
            note_row(
                icon("icons/info.svg", ICON_SM, t.text_muted),
                text,
                t.text_muted,
            )
        });
        let git = timeline.lost_refs().iter().enumerate().map(|(ix, change)| {
            let bring = button_sized(
                ("timeline-git", ix),
                "Bring Back",
                Kind::Secondary,
                Size::Sm,
                t,
            )
            .on_click(cx.listener(move |this, _, _, cx| this.bring_back_ref(ix, cx)));
            note_row(
                icon("icons/git-branch.svg", ICON_SM, t.text_muted),
                change.describe(),
                t.text_secondary,
            )
            .child(bring)
        });
        let notes: Vec<Div> = skipped.into_iter().chain(git).collect();
        let notes = (!notes.is_empty()).then(|| {
            div()
                .flex()
                .flex_col()
                .flex_none()
                .px(px(S16))
                .pt(px(S4))
                .pb(px(S8))
                .children(notes)
        });
        let ends_turn = snapshot.label.why == Why::TurnEnded;
        let undo_turn = ends_turn.then(|| {
            button_sized(
                "timeline-undo-turn",
                "Undo This Turn…",
                Kind::Secondary,
                Size::Md,
                t,
            )
            .on_click(cx.listener(|this, _, _, cx| this.plan_turn(cx)))
        });
        // With nothing to put back, the button stays where it is at half
        // strength, so stepping through the copies moves nothing.
        let restore = if count == 0 {
            button_off(
                "timeline-preview",
                "Restore Everything…",
                Kind::Primary,
                Size::Md,
                t,
            )
            .tooltip(tooltip("Nothing differs from this copy", None))
            .tooltip_show_delay(tooltip_delay())
        } else {
            let label = match timeline.picked.len() {
                0 => "Restore Everything…".to_string(),
                n => format!("Restore {}…", files_title(n)),
            };
            key_button(
                "timeline-preview",
                &label,
                &keys::fixed("enter"),
                Kind::Primary,
                t,
            )
            .on_click(cx.listener(|this, _, _, cx| this.plan_restore(cx)))
        };
        let remove_box = any_new.then(|| {
            check_row(div().id("timeline-remove"), ALSO_REMOVE, remove, true, t)
                .typ(Type::Small)
                .text_color(t.text_secondary)
                .child(ALSO_REMOVE)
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
        let buttons = undo_turn
            .into_iter()
            .chain([restore])
            .map(IntoElement::into_any_element)
            .collect();
        let footer = sheet_footer(div().children(remove_box), buttons);
        div()
            .flex()
            .flex_col()
            .child(top)
            .child(list)
            .children(notes)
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
            true => "Undo This Turn".to_string(),
            false => format!("Restore to {}", clock(wall(moment.snapshot.at), now)),
        };
        let top = copy_top(title, undo::describe(&moment.snapshot), None, t);
        let restoring = matches!(preview, Preview::Restoring(_));
        // While the files go back there is no stepping out of it.
        let back = if restoring {
            button_off("timeline-back", "Back", Kind::Ghost, Size::Md, t)
        } else {
            key_button(
                "timeline-back",
                "Back",
                &keys::fixed("escape"),
                Kind::Ghost,
                t,
            )
            .on_click(cx.listener(|this, _, _, cx| {
                if let Some(Overlay::Timeline(timeline)) = &mut this.overlay {
                    timeline.back();
                    cx.notify();
                }
            }))
        };
        let (body, action, said): (AnyElement, Option<Stateful<Div>>, Option<Div>) = match preview {
            Preview::Planning => (
                centered(busy_state("Comparing with the folder…", t)).into_any_element(),
                None,
                None,
            ),
            Preview::Failed(err, None) => {
                let title = match timeline.undoing_turn {
                    true => "Couldn't undo this turn",
                    false => "Couldn't compare with the folder",
                };
                let body = centered(empty_state(ALERT, title, err.clone(), t));
                (body.into_any_element(), None, Some(div()))
            }
            // The restore stopped part way: the list it was working through,
            // and why it stopped.
            Preview::Failed(err, Some(plan)) => {
                let said = note_row(icon(ALERT, ICON_SM, t.danger_text), err, t.danger_text);
                let body = self.timeline_plan_list(timeline, plan, cx);
                (body.into_any_element(), None, Some(said))
            }
            Preview::Ready(plan) | Preview::Restoring(plan) => {
                let n = plan.changes.len();
                if n == 0 && plan.blocked.is_empty() {
                    let body = centered(empty_state(
                        DONE,
                        "Nothing to restore",
                        "The files picked are as this copy has them",
                        t,
                    ))
                    .into_any_element();
                    (body, None, Some(div()))
                } else if n == 0 {
                    // Only what it leaves alone, and why. With nothing
                    // replaced there is no copy to promise.
                    let body = self.timeline_plan_list(timeline, plan, cx);
                    (body.into_any_element(), None, Some(div()))
                } else {
                    let label = format!("Restore {}", files_title(n));
                    // The button keeps its words while the files go back,
                    // and the line beside it says that they are.
                    let button = if restoring {
                        button_off("timeline-restore", &label, Kind::Primary, Size::Md, t)
                    } else {
                        key_button(
                            "timeline-restore",
                            &label,
                            &keys::fixed("enter"),
                            Kind::Primary,
                            t,
                        )
                        .on_click(cx.listener(|this, _, _, cx| this.submit_timeline(cx)))
                    };
                    let said = restoring.then(|| {
                        note_row(
                            marks::spinner(t.text_muted),
                            "Putting the files back…",
                            t.text_muted,
                        )
                    });
                    let body = self.timeline_plan_list(timeline, plan, cx);
                    (body.into_any_element(), Some(button), said)
                }
            }
        };
        // A restore can't stop an agent writing at the same time, and what
        // it writes after kennel's copy and before the restore reaches that
        // file is in no copy.
        let promise = || match self.at_work_in(&timeline.folder) {
            Some(who) => note_row(
                icon(ALERT, ICON_SM, t.warn_text),
                format!("Stop {who} first: what it writes meanwhile may be lost"),
                t.warn_text,
            ),
            // A plain line, starting where the footer does.
            None => div()
                .typ(Type::Small)
                .text_color(t.text_muted)
                .child("Kennel keeps a copy of what this replaces first, so it can be undone"),
        };
        let buttons = [back.into_any_element()]
            .into_iter()
            .chain(action.map(IntoElement::into_any_element))
            .collect();
        let footer = sheet_footer(said.unwrap_or_else(promise), buttons);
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
        // A preview is of the copy picked: the others wait until it closes.
        let live = timeline.preview.is_none();
        let now = SystemTime::now();
        // `last` counts from the whole list, so the rail ends on its last row.
        range
            .filter_map(|ix| {
                let moment = moments.get(ix)?;
                let last = ix + 1 == moments.len();
                let row = CopyRow {
                    ix,
                    last,
                    selected: ix == selected,
                    live,
                };
                Some(moment_row(row, moment, now, &t, cx))
            })
            .collect()
    }

    // The rows of the files list in view: each group's heading, then its
    // files.
    fn timeline_file_rows(
        &mut self,
        range: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> Vec<AnyElement> {
        let t = theme::tokens(cx).clone();
        let Some(Overlay::Timeline(timeline)) = self.listed_overlay() else {
            return Vec::new();
        };
        let Some(moment) = timeline.moment() else {
            return Vec::new();
        };
        // Past the box and the gap after it.
        let chars = path_chars(window, H_KEYCAP + S8);
        range
            .filter_map(|ix| {
                let (kind, path) = match since_line(moment, ix)? {
                    Line::File(kind, path) => (kind, path),
                    Line::Head(kind, n) => {
                        return Some(group_head(kind.label(), n, kind.color(&t), &t));
                    }
                    Line::More(n) => return Some(more_row(n, &t).into_any_element()),
                };
                let pickable = kind != Since::New || timeline.remove;
                let on = timeline.picked.contains(path);
                let row = FileRow {
                    ix,
                    pickable,
                    on,
                    chars,
                };
                Some(file_row(row, path, &t, cx))
            })
            .collect()
    }

    fn timeline_plan_list(&self, timeline: &Timeline, plan: &Plan, cx: &mut Context<Self>) -> Div {
        let list = uniform_list(
            "timeline-plan",
            plan_lines(plan).len(),
            cx.processor(|this, range: Range<usize>, window, cx| {
                this.timeline_plan_rows(range, window, cx)
            }),
        )
        .track_scroll(&timeline.planned)
        .size_full()
        .px(px(LIST_X))
        .pb(px(S6));
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .child(super::scroll::elastic(
                "timeline-band-7",
                &timeline.planned,
                list,
            ))
            .vertical_scrollbar(&timeline.planned)
    }

    fn timeline_plan_rows(
        &mut self,
        range: Range<usize>,
        window: &mut Window,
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
        let chars = path_chars(window, 0.);
        let lines = plan_lines(plan);
        lines[range.start.min(lines.len())..range.end.min(lines.len())]
            .iter()
            .map(|line| match line {
                PlanLine::Head(heading, n, removes) => {
                    let color = if *removes {
                        t.danger_text
                    } else {
                        t.text_muted
                    };
                    group_head(heading, *n, color, &t)
                }
                PlanLine::Change(change) => {
                    let now = change
                        .now
                        .as_ref()
                        .map(|now| After::Mono(format!("now {now}")));
                    plan_row(&change.path, now, chars, &t).into_any_element()
                }
                PlanLine::Blocked(path, why) => {
                    plan_row(path, Some(After::Words(why.to_string())), chars, &t)
                        .into_any_element()
                }
            })
            .collect()
    }
}

// The icons for a state that went wrong and one with nothing to do.
const ALERT: &str = "icons/circle-alert.svg";
const DONE: &str = "icons/circle-check.svg";

// One line of a preview: a group's heading, how many are in it and whether
// it takes files away, a change, or something it leaves alone and why.
enum PlanLine<'a> {
    Head(&'static str, usize, bool),
    Change(&'a Change),
    Blocked(&'a str, &'a str),
}

// A plan's changes, grouped: what goes back, what comes back, what goes,
// and what it leaves alone and why.
fn plan_lines(plan: &Plan) -> Vec<PlanLine<'_>> {
    let groups = [
        (ChangeKind::Restore, "Put back as it was", false),
        (ChangeKind::Recreate, "Brought back", false),
        (ChangeKind::Remove, "Removed, new since", true),
        (ChangeKind::Clear, "Removed to make room for a folder", true),
    ];
    let mut lines = Vec::new();
    for (kind, heading, removes) in groups {
        let changes: Vec<&Change> = plan.changes.iter().filter(|c| c.kind == kind).collect();
        if changes.is_empty() {
            continue;
        }
        lines.push(PlanLine::Head(heading, changes.len(), removes));
        lines.extend(changes.into_iter().map(PlanLine::Change));
    }
    if !plan.blocked.is_empty() {
        lines.push(PlanLine::Head("Left as it is", plan.blocked.len(), false));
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
        .min_h_0()
        .items_center()
        .justify_center()
        .px(px(S16))
        .child(content)
}

// An empty state that has the whole column to itself: centered with room
// round it, and lifted a little above the middle, where the eye puts the
// middle of a tall space, rather than sitting low under the title.
fn roomy(content: impl IntoElement) -> Div {
    centered(content).px(px(S24)).pt(px(S24)).pb(px(S40 + S24))
}

// Work under way that fills the space it will show in: a spinner over a
// line saying what kennel is doing, as the library has it.
fn busy_state(text: &'static str, t: &Tokens) -> Div {
    div()
        .flex()
        .flex_col()
        .items_center()
        .child(marks::spinner(t.text_muted).size(px(ICON_LG)))
        .child(
            div()
                .mt(px(S8))
                .typ(Type::Body)
                .text_color(t.text_primary)
                .child(text),
        )
}

// The top of the right column: the copy's or the preview's title, with
// `trailing` at the end of its line, and the line under it.
fn copy_top(
    title: impl Into<SharedString>,
    line: impl Into<SharedString>,
    trailing: Option<Stateful<Div>>,
    t: &Tokens,
) -> Div {
    let (title, line): (SharedString, SharedString) = (title.into(), line.into());
    div()
        .flex()
        .flex_col()
        .flex_none()
        .gap(px(S2))
        .px(px(S16))
        .pt(px(S12))
        .pb(px(S8))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(S8))
                .h(px(H_CTRL_SM))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .typ(Type::BodyStrong)
                        .text_color(t.text_primary)
                        .child(title),
                )
                .children(trailing),
        )
        .child(
            div()
                .truncate()
                .typ(Type::Small)
                .tabular_nums()
                .text_color(t.text_muted)
                .child(line),
        )
}

// A line of the notes under the files or a footer's lead: an icon in a 12 px
// slot, then words that wrap. Add a button as a further child.
fn note_row(mark: impl IntoElement, text: impl Into<SharedString>, color: Hsla) -> Div {
    let text: SharedString = text.into();
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(S8))
        .min_h(px(H_ROW))
        .typ(Type::Small)
        .text_color(color)
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(px(ICON_SM))
                .child(mark),
        )
        .child(div().flex_1().min_w_0().child(text))
}

// A group's heading in the files and preview lists, as tall as their rows,
// its count at the right in figures of one width. A uniform_list lays its
// rows out as wide as what they hold, so each row asks for the list's whole
// width: without it the count sits against the label ("Deleted since3").
fn group_head(label: &'static str, n: usize, color: Hsla, t: &Tokens) -> AnyElement {
    section_label(label, t)
        .w_full()
        .gap(px(S8))
        .h(px(FILE_ROW))
        .px(px(ROW_X))
        .text_color(color)
        .child(
            div()
                .typ(Type::Caption)
                .text_color(t.text_muted)
                .child(grouped(n)),
        )
        .into_any_element()
}

// How many mono characters of a path fit in a row of the right column,
// after `lead` px of what comes before it in the row.
fn path_chars(window: &Window, lead: f32) -> usize {
    let column = modal_width(WIDTH, window) - px(W_MOMENTS) - hairline();
    let room = column - px(2. * (LIST_X + ROW_X) + lead);
    (room / px(MONO_AVG)).max(8.) as usize
}

// The time axis down the list of copies: a hairline through every row's
// mark, from the first copy's dot to the last one's. Each row draws its own
// piece of it, half above its dot and half below, so the line is unbroken
// and nothing is drawn past either end.
fn rail(first: bool, last: bool, t: &Tokens) -> Div {
    let half = H_MOMENT_ROW / 2.;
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
fn rail_mark(restore_point: bool, selected: bool, live: bool, t: &Tokens) -> Stateful<Div> {
    let color = if selected { t.marker } else { t.text_muted };
    let mark = div()
        .id("rail-mark")
        .relative()
        .flex_none()
        .size(px(MOMENT_DOT))
        .rounded_full();
    if !restore_point {
        return mark.bg(color);
    }
    // The ring is filled with the row's own color, hover too, made opaque
    // over the sheet's surface so the rail doesn't show through it.
    let over = |fill: Hsla| t.overlay.blend(fill);
    // The picked row doesn't answer the pointer (moment_row).
    let (fill, hover) = if selected {
        let fill = over(t.selected);
        (fill, fill)
    } else {
        (t.overlay, over(t.hover))
    };
    mark.bg(fill)
        .when(live, |el| el.group_hover(MOMENT, move |s| s.bg(hover)))
        .border(stroke(1.5))
        .border_color(color)
}

// Where a copy's row is in the list and how it answers: `live` while no
// preview holds the list to the copy picked.
struct CopyRow {
    ix: usize,
    last: bool,
    selected: bool,
    live: bool,
}

// A copy: what was about to happen and when on its first line, and what
// differs from it now on the second, signed like a diff.
fn moment_row(
    row: CopyRow,
    moment: &Moment,
    now: SystemTime,
    t: &Tokens,
    cx: &mut Context<Workspace>,
) -> AnyElement {
    let CopyRow {
        ix,
        last,
        selected,
        live,
    } = row;
    let snapshot = &moment.snapshot;
    let at = clock(wall(snapshot.at), now);
    let what = undo::describe(snapshot);
    let restore_point = snapshot.label.why.restores();
    let parts = counts(moment);
    let last_part = parts.len() - 1;
    // Counts too long for the row cut off at its end, with the last part
    // ending in an ellipsis, never running past it.
    let mut tally = div()
        .flex()
        .min_w_0()
        .overflow_hidden()
        .items_baseline()
        .gap(px(S6))
        .typ(Type::Small)
        .tabular_nums()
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
    // pointer, and nor does any copy while a preview is up; its counts then
    // always sit on the fill theme.rs checks. The picked copy is lifted out
    // of the list, as every list's chosen row is.
    let answers = live && !selected;
    let hover = t.hover;
    div()
        .id(("moment", ix))
        .group(MOMENT)
        .option(selected)
        .aria_label(format!("{what}, {at}"))
        .relative()
        .flex()
        .flex_none()
        .w_full()
        .min_w_0()
        .overflow_hidden()
        .items_center()
        .gap(px(S8))
        .h(px(H_MOMENT_ROW))
        .pl(px(S6))
        .pr(px(S8))
        .rounded(px(R_SM))
        .when(selected, |el| lift(el, t))
        .when(answers, |el| el.hover(move |s| s.bg(hover)))
        .child(rail(ix == 0, last, t).child(rail_mark(restore_point, selected, live, t)))
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .justify_center()
                .gap(px(S2))
                // Held to the column's width, so a long name ends in an
                // ellipsis before the divider, never clipped mid-word.
                .child(
                    div()
                        .flex()
                        .w_full()
                        .min_w_0()
                        .items_baseline()
                        .gap(px(S8))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .typ(if selected {
                                    Type::BodyStrong
                                } else {
                                    Type::Body
                                })
                                .text_color(t.text_primary)
                                .child(what),
                        )
                        .child(
                            div()
                                .flex_none()
                                .whitespace_nowrap()
                                .typ(Type::Small)
                                .tabular_nums()
                                .text_color(if selected {
                                    t.text_secondary
                                } else {
                                    t.text_muted
                                })
                                .child(at),
                        ),
                )
                .child(tally),
        )
        .when(answers, |el| {
            el.on_click(cx.listener(move |this, _, _, cx| {
                if let Some(Overlay::Timeline(timeline)) = &mut this.overlay
                    && timeline.preview.is_none()
                    && timeline.selected != ix
                {
                    timeline.select(ix);
                    cx.notify();
                }
            }))
        })
        .into_any_element()
}

// Where a file's row is in the list, whether its box can be ticked and is,
// and how many characters of its path fit.
struct FileRow {
    ix: usize,
    pickable: bool,
    on: bool,
    chars: usize,
}

// A file that differs now: its box, then its path. A new file's box waits
// at half strength until "Also remove" is ticked, and says so when pointed
// at; its group's heading says what happened to it.
fn file_row(row: FileRow, path: &str, t: &Tokens, cx: &mut Context<Workspace>) -> AnyElement {
    let FileRow {
        ix,
        pickable,
        on,
        chars,
    } = row;
    let owned = path.to_string();
    let text = if pickable {
        t.text_primary
    } else {
        t.text_muted
    };
    let hover = t.hover;
    let ticked = if on { Toggled::True } else { Toggled::False };
    div()
        .id(("since", ix))
        .flex()
        .flex_none()
        .w_full()
        .items_center()
        .gap(px(S8))
        .h(px(FILE_ROW))
        .px(px(ROW_X))
        .rounded(px(R_SM))
        .when(pickable, |el| {
            el.group(CHECK)
                .role(Role::CheckBox)
                .aria_label(owned.clone())
                .aria_toggled(ticked)
                .hover(move |s| s.bg(hover))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(Overlay::Timeline(timeline)) = &mut this.overlay {
                        if !timeline.picked.remove(&owned) {
                            timeline.picked.insert(owned.clone());
                        }
                        cx.notify();
                    }
                }))
                .child(checkbox(on, t))
        })
        .when(!pickable, |el| {
            el.child(checkbox(false, t).opacity(DISABLED))
                .tooltip(tooltip(kept_tip(), None))
                .tooltip_show_delay(tooltip_delay())
        })
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .typ(Type::Mono)
                .text_color(text)
                .child(start(path, chars)),
        )
        .into_any_element()
}

// "And 49,000 more files, which restoring everything brings back", under
// the deleted ones named, lined up with their paths.
fn more_row(n: usize, t: &Tokens) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .h(px(FILE_ROW))
        .pl(px(ROW_X + H_KEYCAP + S8))
        .pr(px(ROW_X))
        .typ(Type::Small)
        .text_color(t.text_muted)
        .child(format!(
            "And {} more, which restoring everything brings back",
            files(n)
        ))
}

// What a preview's line says after its path: the name a file has now, or
// why it is left as it is.
enum After {
    Mono(String),
    Words(String),
}

// A preview's line: the path, and after it in a quieter tone, its note.
fn plan_row(path: &str, note: Option<After>, chars: usize, t: &Tokens) -> Div {
    // The note takes its share of the row first; the path keeps its end.
    let taken = note.as_ref().map_or(0, |note| match note {
        After::Mono(text) | After::Words(text) => text.chars().count() + 2,
    });
    let path_room = chars.saturating_sub(taken).max(chars / 2);
    let note = note.map(|note| {
        let (text, role) = match note {
            After::Mono(text) => (text, Type::Mono),
            After::Words(text) => (text, Type::Small),
        };
        div()
            .flex_1()
            .min_w_0()
            .truncate()
            .typ(role)
            .text_color(t.text_muted)
            .child(text)
    });
    div()
        .flex()
        .flex_none()
        .w_full()
        .items_center()
        .gap(px(S8))
        .h(px(FILE_ROW))
        .px(px(ROW_X))
        .child(
            div()
                .flex_none()
                .truncate()
                .typ(Type::Mono)
                .text_color(t.text_primary)
                .child(start(path, path_room)),
        )
        .children(note)
}

// A new file a restore leaves alone, while the box above stays unticked.
fn kept_tip() -> String {
    format!("Kept as it is. Tick “{ALSO_REMOVE}” to remove it.")
}

#[cfg(test)]
mod tests {
    use super::{
        ALSO_REMOVE, Count, Line, Moment, Since, bytes, counts, files, kept_tip, not_kept,
        since_count, since_line,
    };
    use kennel::snapshots::{Diff, Label, Left, Skipped, Snapshot};

    // A uniform_list lays each row out as a root of its own, in the list's
    // width (gpui's uniform_list prepaint): this does the same, in a test
    // window, and says how wide each row came out.
    struct Rows {
        widths: std::rc::Rc<std::cell::RefCell<Vec<f32>>>,
    }

    impl gpui_kit::Render for Rows {
        fn render(
            &mut self,
            _: &mut gpui_kit::Window,
            _: &mut gpui_kit::Context<Self>,
        ) -> impl gpui_kit::IntoElement {
            use gpui_kit::{
                AvailableSpace, IntoElement, ParentElement, Styled, canvas, div, px, size,
            };
            let widths = self.widths.clone();
            let t = super::theme::derived("kennel").clone();
            div().size_full().child(
                canvas(
                    move |_, window, cx| {
                        let rows = [
                            super::group_head("Deleted since", 3, t.danger_text, &t),
                            super::plan_row("src/a.rs", None, 40, &t).into_any_element(),
                        ];
                        let room = size(
                            AvailableSpace::Definite(px(400.)),
                            AvailableSpace::Definite(px(super::FILE_ROW)),
                        );
                        let mut widths = widths.borrow_mut();
                        widths.clear();
                        for mut row in rows {
                            let laid = row.layout_as_root(room, window, cx);
                            widths.push(f32::from(laid.width));
                        }
                    },
                    |_, _, _, _| {},
                )
                .size_full(),
            )
        }
    }

    // A group's heading keeps its count at the right of the list, not
    // against its label ("Deleted since3"), and the rows under it span the
    // list as their hover does.
    #[test]
    fn rows_take_the_lists_whole_width() {
        let widths = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let mut app = gpui_kit::TestApp::new();
        let mut window = app.open_window(|_, _| Rows {
            widths: widths.clone(),
        });
        window.draw();
        assert_eq!(*widths.borrow(), [400., 400.]);
    }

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
        // Each group under its heading, which counts the files past the
        // ones named too.
        assert_eq!(since_count(&m), 8);
        let lines: Vec<Line> = (0..9).filter_map(|ix| since_line(&m, ix)).collect();
        assert_eq!(
            lines,
            [
                Line::Head(Since::Deleted, 42),
                Line::File(Since::Deleted, "d1"),
                Line::File(Since::Deleted, "d2"),
                Line::More(40),
                Line::Head(Since::Changed, 1),
                Line::File(Since::Changed, "a"),
                Line::Head(Since::New, 1),
                Line::File(Since::New, "n")
            ]
        );
        // A group with nothing in it has no heading either.
        let changed = Diff {
            changed: vec!["a".into()],
            ..Diff::default()
        };
        let m = moment(changed, Vec::new());
        assert_eq!(since_count(&m), 2);
        assert_eq!(since_line(&m, 0), Some(Line::Head(Since::Changed, 1)));
        assert_eq!(since_line(&m, 2), None);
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
            Some("Not kept: 1 file Kennel couldn't read")
        );
    }

    #[test]
    fn file_counts_group_their_thousands() {
        assert_eq!(files(1), "1 file");
        assert_eq!(files(49_000), "49,000 files");
    }

    #[test]
    fn small_sizes_say_bytes_and_kilobytes() {
        assert_eq!(bytes(128), "128 bytes");
        assert_eq!(bytes(4096), "4 KB");
        assert_eq!(bytes(5 * 1024 * 1024), "5 MB");
    }

    // A timeline of three copies, the first a turn's end with every kind of
    // change since, opened over a headless window, as alt+shift+u would,
    // without a store on disk behind it.
    fn opened() -> crate::ui::headless::Headless {
        use super::{Load, Overlay, Timeline};
        use gpui_kit::UniformListScrollHandle;
        use kennel::snapshots::Why;
        let turn = Diff {
            changed: vec!["src/main.rs".into()],
            added: vec!["notes.md".into()],
            deleted: vec!["src/lib.rs".into()],
            more_deleted: 1200,
        };
        let mut first = moment(turn, Vec::new());
        first.snapshot.label = Label {
            why: Why::TurnEnded,
            agent: Some("claude".into()),
            tab: Some("api".into()),
            ..Label::default()
        };
        let mut restore = moment(Diff::default(), Vec::new());
        restore.snapshot.label.why = Why::BeforeRestore;
        let same = moment(Diff::default(), Vec::new());
        let mut h = crate::ui::headless::Headless::new();
        h.window.update(|this, window, cx| {
            let timeline = Timeline {
                tab: 1,
                folder: "/nowhere/api".into(),
                name: "api".into(),
                load: Load::Ready(vec![first, restore, same]),
                selected: 0,
                picked: Default::default(),
                remove: false,
                preview: None,
                moments: UniformListScrollHandle::new(),
                files: UniformListScrollHandle::new(),
                planned: UniformListScrollHandle::new(),
                serial: 1,
                wanted: None,
                git: Vec::new(),
                undoing_turn: false,
            };
            this.open_overlay(Overlay::Timeline(Box::new(timeline)), window, cx);
        });
        h.window.draw();
        h
    }

    fn timeline<R>(
        h: &mut crate::ui::headless::Headless,
        f: impl FnOnce(&super::Timeline) -> R,
    ) -> R {
        h.read(|this, _, _| match &this.overlay {
            Some(super::Overlay::Timeline(timeline)) => f(timeline),
            _ => panic!("the timeline closed"),
        })
    }

    #[test]
    fn every_state_of_the_timeline_draws() {
        let mut h = opened();
        // The copy's actions are reachable from the keys, the main one last.
        let stops = h.round("tab", 20);
        for stop in [
            "control:Copy as Markdown",
            &format!("control:{ALSO_REMOVE}"),
            "control:Undo This Turn…",
            "control:Restore Everything…",
        ] {
            assert!(stops.iter().any(|s| s == stop), "{stop}: {stops:?}");
        }
        assert!(!timeline(&mut h, |t| t.busy()));
        // A copy with nothing since keeps its restore button, half strength
        // and out of the keys' way.
        h.steps("timeline-down,timeline-down");
        assert_eq!(timeline(&mut h, |t| t.selected), 2);
        let stops = h.round("tab", 20);
        assert!(
            !stops.iter().any(|s| s.starts_with("control:Restore")),
            "{stops:?}"
        );
        h.steps("timeline-state=reading");
        assert!(timeline(&mut h, |t| t.busy()));
        h.steps("timeline-state=unreadable");
        assert!(!timeline(&mut h, |t| t.busy()));
        h.steps("timeline-state=planning");
        assert!(timeline(&mut h, |t| t.busy() && t.in_preview()));
        h.steps("timeline-state=failed");
        assert!(timeline(&mut h, |t| !t.busy() && t.in_preview()));
        // esc steps back out of the preview, not out of the timeline.
        h.press("escape");
        assert!(timeline(&mut h, |t| !t.in_preview()));
    }

    #[test]
    fn the_kept_tooltip_quotes_the_box_as_it_reads() {
        assert!(kept_tip().contains(&format!("“{ALSO_REMOVE}”")));
    }
}
