// Racing one task across agents: the new tab dialog's race (its lanes, made
// all or nothing off the UI thread), the toast once every lane is done, and
// the compare view, where a lane's files and diffs are read from Git, one
// lane is kept and the others' worktrees tidied away. Every lane is an
// ordinary tab running the real CLI; kennel only reads what each did.

use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use kennel::agents::Program;
use kennel::git::{self, Checkout, Head};
use kennel::launch::{Hold, Roots};
use kennel::paths::tilde;
use kennel::provider::Provider;
use kennel::race::{self, Blocked, Changes, Did, Keep, KeepFailed, Lane, Race, State, Tidy};
use kennel::text::fit;
use kennel::{facts, receipt, turn};

use super::controls::{
    CHECK, Kind, Named, Size, Tone, badge, button_sized, check_row, checkbox, cycle_button,
    dialog_description, dialog_title, divider, empty_state, icon_button, icon_button_slot,
    key_button, key_button_off, lift, ringed, row, sheet_footer, sheet_header_named, start,
    switch_row, tooltip, tooltip_delay,
};
use super::marks;
use super::new_tab::NewTab;
use super::overlay::{LIST_PAD, MARK_GAP, modal_width};
use super::style::px;
use super::style::{
    DISABLED, FIELD_GAP, H_BADGE, H_FOOTER_ACTIONS, H_LIST_ROW, H_ROW, ICON as ICON_MD, ICON_SM,
    INSET_X, R_SM, S2, S4, S6, S8, S10, S12, S16, S24, Type, TypeExt, W_SHEET,
};
use super::theme::{self, Tokens};
use super::toasts::{Act, Note};
use super::workspace::{Overlay, Workspace};
use crate::app::Kennel;
use crate::assets;
use crate::keys;
use crate::race::{Choice, LaneNow, NEVER_STARTED};

pub const WIDTH: f32 = W_SHEET;
const ICON: &str = assets::GIT_BRANCH;
const BODY_H: f32 = 420.;
const LIST_W: f32 = 320.;
// The most of a diff the pane draws, in lines.
const DIFF_LINES: usize = 2000;

// The race part of the new tab dialog, while "Race" is on.
pub struct RaceForm {
    pub lanes: Vec<Choice>,
    // The lanes open in split view, one pane each.
    pub side: bool,
    // The branch prefix as kennel last filled it in from the task, so a
    // prefix you typed is never replaced.
    prefilled: String,
    // Whether the worktree switch was on before the race forced it.
    was_worktree: bool,
    // The folder's base commit and whether it has changes, for the folder
    // text it was read for, looked up off the UI thread.
    look: Option<(String, Option<Look>)>,
    looking: bool,
    // What git said, on the lane it was about.
    pub refused: Option<(usize, String)>,
    // What enter said, until the next enter.
    pub error: Option<String>,
}

#[derive(Clone)]
struct Look {
    base: String,
    changes: bool,
}

impl RaceForm {
    // Two lanes to start: the agent already chosen, and the other of
    // claude and codex, or the same one twice when the other isn't there.
    fn new(first: Provider, missing: &[Program], was_worktree: bool) -> RaceForm {
        let first = match first {
            Provider::Codex => Provider::Codex,
            _ => Provider::Claude,
        };
        let other = match first {
            Provider::Claude => Provider::Codex,
            _ => Provider::Claude,
        };
        let second = match missing.contains(&Program::Builtin(other)) {
            true => first,
            false => other,
        };
        RaceForm {
            lanes: vec![Choice::own(first), Choice::own(second)],
            side: true,
            prefilled: String::new(),
            was_worktree,
            look: None,
            looking: false,
            refused: None,
            error: None,
        }
    }

    fn labels(&self) -> Vec<String> {
        self.lanes.iter().map(Choice::branch_label).collect()
    }
}

impl NewTab {
    // Race is offered where a worktree is, never handing a session on or
    // opening a set.
    pub(super) fn can_race(&self) -> bool {
        self.race.is_some() || (self.handoff.is_none() && self.set.is_none() && self.in_repo())
    }

    // On: two lanes, the worktree switch on, and the branch field the
    // race's prefix, from the task. Off: the dialog as it was.
    pub(super) fn toggle_race(&mut self, window: &mut Window, cx: &mut App) {
        if let Some(form) = self.race.take() {
            self.worktree = form.was_worktree;
            return;
        }
        if !self.can_race() {
            return;
        }
        let first = match &self.program {
            Program::Builtin(provider) => *provider,
            Program::Agent(_) => Provider::Claude,
        };
        let mut form = RaceForm::new(first, self.missing(), self.worktree);
        self.worktree = true;
        let prefix = race::prefix(&self.typed_task(cx));
        self.branch
            .update(cx, |b, cx| b.set_value(prefix.clone(), window, cx));
        form.prefilled = prefix;
        self.race = Some(form);
    }

    pub(super) fn typed_task(&self, cx: &App) -> String {
        self.task.read(cx).value().trim().to_string()
    }

    // The prefix follows the task while you haven't typed one of your own.
    fn follow_task(&mut self, window: &mut Window, cx: &mut App) {
        let task = self.typed_task(cx);
        let Some(form) = &mut self.race else {
            return;
        };
        let now = self.branch.read(cx).value().to_string();
        let prefix = race::prefix(&task);
        if now == form.prefilled && prefix != now {
            form.prefilled = prefix.clone();
            self.branch
                .update(cx, |b, cx| b.set_value(prefix, window, cx));
        }
    }

    // The lanes' branches as they would be named now.
    fn lane_branches(&self, cx: &App) -> Vec<String> {
        let Some(form) = &self.race else {
            return Vec::new();
        };
        let prefix = self.branch.read(cx).value().trim().to_string();
        race::lane_branches(&prefix, &form.labels())
    }

    // A click on a lane's choice moves it on to the next one there is.
    // The lane's agent steps to the next choice, or `back` to the one
    // before, round the list.
    fn step_choice(&mut self, lane: usize, choices: &[Choice], back: bool) {
        let Some(form) = &mut self.race else {
            return;
        };
        let Some(now) = form.lanes.get(lane) else {
            return;
        };
        let at = choices.iter().position(|c| c == now).unwrap_or(0);
        if let Some(next) = choices.get(stepped(at, choices.len(), back)) {
            form.lanes[lane] = next.clone();
            form.refused = None;
        }
    }

    fn add_lane(&mut self, choices: &[Choice]) {
        if let Some(form) = &mut self.race
            && form.lanes.len() < race::MOST
        {
            let next = choices
                .iter()
                .find(|c| !form.lanes.contains(c))
                .or(choices.first())
                .cloned();
            form.lanes.extend(next);
        }
    }

    fn remove_lane(&mut self, lane: usize) {
        if let Some(form) = &mut self.race
            && form.lanes.len() > race::LEAST
            && lane < form.lanes.len()
        {
            form.lanes.remove(lane);
            form.refused = None;
        }
    }
}

// What a lane's worktree holds, read for the compare view off the UI
// thread: git's changes, and from its transcript the commands it ran and
// how long it took.
#[derive(Clone, Debug)]
pub struct Facts {
    pub changes: Changes,
    pub commands: Option<Vec<String>>,
    pub took: Option<u64>,
    pub there: bool,
}

pub struct RaceView {
    pub folder: String,
    pub selected: usize,
    // Each lane's facts, None while they are read.
    facts: Vec<Option<Result<Facts, String>>>,
    // Which view this is, so what lands late for one closed since is
    // dropped, and which reading of the facts is the latest.
    serial: u64,
    reading: u64,
    pub mode: Mode,
    scroll: UniformListScrollHandle,
    lanes: ScrollHandle,
    files: ScrollHandle,
}

pub enum Mode {
    Lanes,
    // One lane's files against the base, and the diff of the one picked.
    Files {
        lane: usize,
        selected: usize,
        diff: Option<Result<Diff, String>>,
    },
    Keep(KeepForm),
    Tidy(TidyForm),
}

// What home has out, and how many of the lane's commits it would take.
type HomeNow = (Option<Head>, Option<usize>);

pub struct KeepForm {
    pub lane: usize,
    pub commits: bool,
    pub changes: bool,
    // Whether home can take it, what it has out now, and how many of the
    // lane's commits home doesn't have yet (race::picks), read as the
    // question opens.
    check: Option<Result<HomeNow, Blocked>>,
    running: bool,
    failed: Option<String>,
}

pub struct TidyForm {
    pub rows: Vec<TidyRow>,
    pub selected: usize,
    running: bool,
    said: Vec<String>,
}

pub struct TidyRow {
    pub lane: usize,
    check: Option<Tidy>,
    pub ticked: bool,
    // Its agent is at work: ticking it stops it.
    running: bool,
}

impl TidyRow {
    fn tickable(&self) -> bool {
        self.check.as_ref().is_some_and(Tidy::removable)
    }
}

impl RaceView {
    pub fn step(&mut self, step: isize) {
        let clamp = |at: usize, n: usize| (at as isize + step).clamp(0, n.max(1) as isize - 1);
        match &mut self.mode {
            Mode::Lanes => self.selected = clamp(self.selected, self.facts.len()) as usize,
            Mode::Files {
                lane,
                selected,
                diff,
            } => {
                let n = (self.facts.get(*lane))
                    .and_then(|f| f.as_ref()?.as_ref().ok())
                    .map_or(0, |f| f.changes.files.len());
                let next = clamp(*selected, n) as usize;
                if next != *selected {
                    *selected = next;
                    *diff = None;
                }
            }
            Mode::Tidy(form) => form.selected = clamp(form.selected, form.rows.len()) as usize,
            Mode::Keep(_) => {}
        }
    }

    // Esc goes back to the lanes before it closes; while a keep or a tidy
    // runs it stays where it is.
    pub fn back(&mut self) -> bool {
        match &self.mode {
            Mode::Lanes => false,
            Mode::Keep(form) if form.running => true,
            Mode::Tidy(form) if form.running => true,
            _ => {
                self.mode = Mode::Lanes;
                true
            }
        }
    }

    fn facts(&self, lane: usize) -> Option<&Facts> {
        self.facts.get(lane)?.as_ref()?.as_ref().ok()
    }
}

// "+12 -3 in 4 files: 1 added, 2 edited, 1 deleted".
pub fn changes_line(changes: &Changes) -> String {
    if changes.files.is_empty() {
        return "No files changed".into();
    }
    let (added, removed) = changes.lines();
    let n = changes.files.len();
    let files = if n == 1 {
        "1 file".to_string()
    } else {
        format!("{n} files")
    };
    let parts: Vec<String> = [
        (changes.count(Did::Added), "added"),
        (changes.count(Did::Edited), "edited"),
        (changes.count(Did::Deleted), "deleted"),
    ]
    .into_iter()
    .filter(|(n, _)| *n > 0)
    .map(|(n, what)| format!("{n} {what}"))
    .collect();
    format!("+{added} -{removed} in {files}: {}", parts.join(", "))
}

// "2 commits, uncommitted changes, 7 commands, 4 min".
pub fn work_line(facts: &Facts) -> String {
    let mut parts = Vec::new();
    match facts.changes.commits {
        0 => {}
        1 => parts.push("1 commit".to_string()),
        n => parts.push(format!("{n} commits")),
    }
    if facts.changes.uncommitted > 0 {
        parts.push("uncommitted changes".into());
    }
    match facts.commands.as_ref().map(Vec::len) {
        Some(1) => parts.push("1 command".into()),
        Some(n) => parts.push(format!("{n} commands")),
        None => parts.push("commands unknown".into()),
    }
    if let Some(ms) = facts.took {
        parts.push(receipt::took(ms as i64));
    }
    parts.join(", ")
}

// What the keep question asks, naming what will happen.
pub fn keep_question(who: &str, home: &str, head: Option<&Head>) -> String {
    match head {
        Some(Head::Branch(b)) => format!("Keep {who}'s work in {home} on {b}?"),
        Some(Head::Detached(c)) => format!("Keep {who}'s work in {home} at {c}?"),
        None => format!("Keep {who}'s work in {home}?"),
    }
}

// Said when home has moved to another branch since the race began.
// The keep question's line under its boxes: what makes it safe to try.
pub fn keep_promise(changes: bool) -> &'static str {
    match changes {
        false => "Kennel marks where your branch is first, so this is one git reset --keep away",
        true => {
            "Kennel marks where your branch is first; changes it applies stay uncommitted, for you to read or discard"
        }
    }
}

// The toast after a keep: what came over, and the command that takes it
// back only where one does (race::Kept::undo).
pub fn kept_words(done: &race::Kept, at: &str) -> String {
    let mut parts = Vec::new();
    match done.commits {
        0 => {}
        1 => parts.push("1 commit".to_string()),
        n => parts.push(format!("{n} commits")),
    }
    match done.files {
        0 => {}
        1 => parts.push("1 file left uncommitted".to_string()),
        n => parts.push(format!("{n} files left uncommitted")),
    }
    let kept = format!("Kept {} in {at}", parts.join(" and "));
    match done.undo() {
        Some(undo) => format!("{kept}. To go back: {undo}."),
        None => format!("{kept}. git status shows what it changed."),
    }
}

// Why a keep didn't happen, for the question or a toast. `branch` is the
// lane's.
pub fn keep_failed_words(failed: &KeepFailed, at: &str, branch: &str) -> String {
    const UNCHANGED: &str = "Nothing in your checkout changed.";
    match failed {
        KeepFailed::Blocked(_) => "Your checkout can't take it now.".to_string(),
        KeepFailed::AlreadyKept => {
            format!("A lane of this race is kept in {at} already. {UNCHANGED}")
        }
        KeepFailed::Conflict(on) => format!("The cherry-pick stopped on {on}. {UNCHANGED}"),
        KeepFailed::Refused(said) => {
            format!("Its uncommitted changes don't apply: {said}. {UNCHANGED}")
        }
        KeepFailed::Overwrites(file) => format!(
            "Keeping it would write over or delete {file}, which your checkout has without tracking it. Move yours away first. {UNCHANGED}"
        ),
        KeepFailed::CaseRenamed(file) => format!(
            "Its uncommitted changes rename a file to {file}, changing only its case, which Git can't carry over on this disk. Commit that in {branch} and keep again. {UNCHANGED}"
        ),
        KeepFailed::CaseMoved(name) => format!(
            "It renamed something to {name}, changing only its case, without telling Git, which can't see that on this disk. Rename it with git mv in {branch}, commit, and keep again. {UNCHANGED}"
        ),
        KeepFailed::Merged => format!(
            "It merged other work in, which picking its commits can't bring. Merge {branch} yourself. {UNCHANGED}"
        ),
        KeepFailed::NotPutBack { why, said } => {
            let first = keep_failed_words(why, at, branch);
            let first = first.trim_end_matches(UNCHANGED).trim_end();
            let said = said.trim_end_matches('.');
            format!(
                "{first} Git wouldn't take back the commits Kennel made: {said}. They are still in {at}."
            )
        }
        KeepFailed::Git(said) => said.clone(),
    }
}

// Whether a lane's row in the tidy question starts ticked: one git can
// remove that isn't running, and, opened from one lane's "Remove…", only
// that lane.
pub fn starts_ticked(check: &Tidy, running: bool, lane: usize, only: Option<usize>) -> bool {
    check.removable() && !running && only.is_none_or(|one| one == lane)
}

pub fn moved_line(home: &str, now: Option<&Head>, began: Option<&str>) -> Option<String> {
    let began = began?;
    match now {
        Some(Head::Branch(b)) if b != began => Some(format!("{home} is on {b} now, not {began}")),
        Some(Head::Detached(c)) => Some(format!("{home} is at {c} now, not on {began}")),
        _ => None,
    }
}

// What the tidy question says of one lane.
pub fn tidy_words(check: Option<&Tidy>, running: bool) -> String {
    let Some(check) = check else {
        return "reading…".into();
    };
    if check.gone {
        return "already gone".into();
    }
    if check.uncommitted > 0 {
        return match check.uncommitted {
            1 => "1 uncommitted change, kept".into(),
            n => format!("{n} uncommitted changes, kept"),
        };
    }
    let branch = match check.commits {
        0 => "no changes left",
        _ => "its branch stays, it has commits",
    };
    match running {
        true => format!("{branch}; still running, removing it stops it"),
        false => branch.into(),
    }
}

impl Workspace {
    // alt+r in the new tab dialog.
    pub(super) fn toggle_race(
        &mut self,
        _: &crate::actions::ToggleRace,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        if let Some(Overlay::NewTab(dialog)) = &mut self.overlay {
            dialog.toggle_race(window, cx);
            cx.notify();
        }
        self.look_for_base(cx);
    }

    // The folder's base commit and whether it has changes, once per folder
    // text, off the UI thread.
    pub(super) fn look_for_base(&mut self, cx: &mut Context<Workspace>) {
        let home = self.kennel.home.clone();
        let opened = self.opened;
        let Some(Overlay::NewTab(dialog)) = &mut self.overlay else {
            return;
        };
        let text = dialog.text_now(cx);
        let Some(form) = &mut dialog.race else {
            return;
        };
        if form.looking || form.look.as_ref().is_some_and(|(seen, _)| *seen == text) {
            return;
        }
        form.looking = true;
        let dir = kennel::paths::expand_home(text.trim(), &home);
        cx.spawn(async move |this, cx| {
            let look = cx
                .background_spawn(async move {
                    let base = race::head_commit(&dir)?;
                    Some(Look {
                        base,
                        changes: race::has_changes(&dir),
                    })
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.opened != opened {
                    return;
                }
                if let Some(Overlay::NewTab(dialog)) = &mut this.overlay
                    && let Some(form) = &mut dialog.race
                {
                    form.looking = false;
                    form.look = Some((text, look));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    // Enter with Race on. The task and two to four lanes are needed; then,
    // off the UI thread, the base is read and each lane's branch moved on
    // past any taken name, the race folder and its record are saved, and
    // git makes every worktree or none. The dialog stays open meanwhile.
    pub(super) fn submit_race(
        &mut self,
        mut dialog: Box<NewTab>,
        dir: PathBuf,
        place: Option<String>,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let task = dialog.typed_task(cx);
        let prefix = dialog.branch.read(cx).value().trim().to_string();
        let refuse = |dialog: &mut NewTab, message: &str| {
            if let Some(form) = &mut dialog.race {
                form.error = Some(message.to_string());
            }
        };
        let checkout = Checkout::find(&dir);
        let why = if task.is_empty() {
            Some("A race needs a task")
        } else if checkout.is_none() {
            Some(Checkout::NOT_A_REPO)
        } else if checkout.as_ref().is_some_and(Checkout::is_submodule) {
            Some(Checkout::IN_SUBMODULE)
        } else {
            git::check_branch(&prefix).err()
        };
        let lanes = dialog
            .race
            .as_ref()
            .map(|f| f.lanes.clone())
            .unwrap_or_default();
        let side = dialog.race.as_ref().is_some_and(|f| f.side);
        // A lane picked before the place changed may now be one that would
        // start with the place's other variables (Kennel::race_leaks).
        let at = self.kennel.race_place(place.as_deref());
        let leak = (lanes.iter().enumerate()).find_map(|(i, c)| {
            Some((i, self.kennel.race_leaks(at, c))).filter(|(_, l)| !l.is_empty())
        });
        if why.is_none()
            && let Some((lane, leaks)) = leak
        {
            if let Some(form) = &mut dialog.race {
                form.refused = Some((
                    lane,
                    format!(
                        "This place sets {}, which that lane would start with too. Pick another.",
                        leaks.join(", ")
                    ),
                ));
            }
            self.overlay = Some(Overlay::NewTab(dialog));
            cx.notify();
            return;
        }
        if let Some(why) = why {
            refuse(&mut dialog, why);
            self.overlay = Some(Overlay::NewTab(dialog));
            cx.notify();
            return;
        }
        let Some(checkout) = checkout else { return };
        let names = dialog.lane_branches(cx);
        if let Some(form) = &mut dialog.race {
            form.error = None;
            form.refused = None;
        }
        dialog.set_making(true);
        self.overlay = Some(Overlay::NewTab(dialog));
        cx.notify();
        let opened = self.opened;
        let top = checkout.top.clone();
        let main = checkout.main();
        cx.spawn_in(window, async move |this, cx| {
            let planned = cx
                .background_spawn(async move {
                    let base =
                        race::head_commit(&top).ok_or("That repository has no commit yet")?;
                    let free = race::free_branches(&names, |name| {
                        race::has_branch(&top, name) || git::worktree_path(&main, name).exists()
                    });
                    let paths = crate::race::lane_paths(&main, &free);
                    Ok::<_, &str>((top, base, free, paths))
                })
                .await;
            let _ = this.update_in(cx, |this, window, cx| match planned {
                Ok((top, base, branches, paths)) => {
                    let head = git::head(&top);
                    let branch = match head {
                        Some(Head::Branch(b)) => Some(b),
                        _ => None,
                    };
                    let mut record = Race::new(&task, &top, &base, branch, now_secs());
                    record.lanes = (branches.iter().zip(&paths).zip(&lanes))
                        .map(|((branch, path), choice)| Lane {
                            branch: branch.clone(),
                            path: path.clone(),
                            agent: choice.provider,
                            env: None,
                            space: None,
                            folder: None,
                        })
                        .collect();
                    this.make_race(opened, record, lanes, place, task, side, window, cx);
                }
                Err(message) => this.race_failed(opened, None, message.to_string(), cx),
            });
        })
        .detach();
    }

    // The record saved, then git, one lane after another.
    #[allow(clippy::too_many_arguments)]
    fn make_race(
        &mut self,
        opened: u64,
        record: Race,
        choices: Vec<Choice>,
        place: Option<String>,
        task: String,
        side: bool,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let home = record.home.clone();
        let base = record.base.clone();
        let pairs: Vec<(String, PathBuf)> = record
            .lanes
            .iter()
            .map(|l| (l.branch.clone(), l.path.clone()))
            .collect();
        let id = self.kennel.begin_race(place, record, &choices);
        self.save(cx);
        cx.spawn_in(window, async move |this, cx| {
            let made = cx
                .background_spawn(async move { race::make(&home, &base, &pairs) })
                .await;
            let _ = this.update_in(cx, |this, window, cx| match made {
                Ok(()) => {
                    this.kennel.race_made(&id);
                    let waiting =
                        this.opened == opened && matches!(this.overlay, Some(Overlay::NewTab(_)));
                    if waiting {
                        this.dismiss();
                    }
                    this.start_lanes(&id, &task, None, side, window, cx);
                }
                Err(refused) => {
                    this.kennel.race_refused(&id);
                    this.save(cx);
                    this.race_failed(opened, Some(refused.lane), refused.message, cx);
                }
            });
        })
        .detach();
    }

    fn race_failed(
        &mut self,
        opened: u64,
        lane: Option<usize>,
        message: String,
        cx: &mut Context<Workspace>,
    ) {
        let waiting = self.opened == opened && matches!(self.overlay, Some(Overlay::NewTab(_)));
        if !waiting {
            self.toast(message, true, cx);
            return;
        }
        if let Some(Overlay::NewTab(dialog)) = &mut self.overlay {
            dialog.set_making(false);
            if let Some(form) = &mut dialog.race {
                match lane {
                    Some(lane) => form.refused = Some((lane, message)),
                    None => form.error = Some(message),
                }
            }
        }
        cx.notify();
    }

    // Each lane's tab, started in its worktree with the task, as a single
    // worktree tab starts: `only` one lane ("Start" in the compare view),
    // or every lane that has no tab yet. Side by side, they fill a fresh
    // split, one pane each.
    pub(super) fn start_lanes(
        &mut self,
        folder: &str,
        task: &str,
        only: Option<usize>,
        side: bool,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let Some(record) = self.kennel.race(folder).cloned() else {
            return;
        };
        let starts = |i: usize, lane: &Lane, kennel: &Kennel| {
            only.is_none_or(|o| o == i) && kennel.lane_tab(lane).is_none() && lane.path.is_dir()
        };
        // The lanes that will open side by side, so each one's program
        // starts at the size of its pane (Kennel::start_grid).
        let ahead = (record.lanes.iter().enumerate())
            .filter(|(i, lane)| starts(*i, lane, &self.kennel))
            .count()
            .min(race::MOST);
        let mut started = Vec::new();
        for (i, lane) in record.lanes.iter().enumerate() {
            if !starts(i, lane, &self.kennel) {
                continue;
            }
            if side && ahead >= race::LEAST {
                self.kennel.lanes_ahead = Some((ahead, started.len().min(ahead - 1)));
            }
            self.new_tab_folder = Some(self.kennel.lane_folder(folder, lane));
            self.new_tab_exact = true;
            self.next_task = Some(task.to_string());
            self.create(lane.path.clone(), Program::Builtin(lane.agent), window, cx);
            // The tab made in its worktree, never just the one on screen:
            // a tab that couldn't be made leaves another one there.
            if let Some(tab) = self.kennel.lane_tab(lane)
                && !started.contains(&tab.id)
            {
                started.push(tab.id);
            }
        }
        self.kennel.lanes_ahead = None;
        let mut shown: Vec<usize> = started
            .iter()
            .filter_map(|id| self.kennel.index_of(*id))
            .collect();
        shown.sort_unstable();
        shown.truncate(race::MOST);
        if side && shown.len() >= race::LEAST {
            self.kennel.side_by_side(&shown);
        } else if let Some(first) = started.first().and_then(|id| self.kennel.index_of(*id)) {
            self.show(first, window, cx);
        }
        self.save(cx);
        self.focus_active(window, cx);
        cx.notify();
    }

    // A lane's tab changed: once every lane of its race is done or failed,
    // one toast says so and offers the compare view. Said once a run.
    pub(super) fn race_heard(&mut self, id: u64, cx: &mut Context<Workspace>) {
        let Some((folder, _)) = self.kennel.race_of(id) else {
            return;
        };
        // An open compare view fills in as its lanes finish.
        if matches!(&self.overlay, Some(Overlay::Race(view)) if view.folder == folder) {
            self.read_race(cx);
        }
        if self.raced.contains(&folder) {
            return;
        }
        if !self.kennel.race_finished(&folder) {
            return;
        }
        let lanes = self.kennel.lanes_now(&folder, |_| true);
        self.raced.insert(folder.clone());
        let name = self
            .kennel
            .folder(&folder)
            .map_or(String::new(), |f| f.name.clone());
        let text = format!("{}: all {} done", fit(&name, 32), lanes.len());
        self.notice(Note::Done, text, Some(Act::Compare(folder)), cx);
    }

    // compare-race: the race of the tab you are on, or of the folder it
    // sits in; pressed again, it closes.
    pub(super) fn compare_race(
        &mut self,
        _: &crate::actions::CompareRace,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        if matches!(self.overlay, Some(Overlay::Race(_))) {
            self.close_overlay(window, cx);
            return;
        }
        if self.overlay.is_some() {
            return;
        }
        let tab = self.kennel.tab();
        let folder = tab
            .and_then(|t| self.kennel.race_of(t.id).map(|(f, _)| f))
            .or_else(|| {
                let mut at = tab.and_then(|t| t.spec.folder.clone());
                while let Some(id) = at {
                    let folder = self.kennel.folder(&id)?;
                    if folder.race.is_some() {
                        return Some(id);
                    }
                    at = folder.parent.clone();
                }
                None
            });
        match folder {
            Some(folder) => self.open_race(folder, window, cx),
            None => self.toast("This tab isn't in a race".into(), false, cx),
        }
    }

    pub(super) fn open_race(
        &mut self,
        folder: String,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let Some(record) = self.kennel.race(&folder) else {
            return;
        };
        let view = RaceView {
            folder,
            selected: 0,
            facts: vec![None; record.lanes.len()],
            serial: self.opened + 1,
            reading: 0,
            mode: Mode::Lanes,
            scroll: UniformListScrollHandle::new(),
            lanes: ScrollHandle::new(),
            files: ScrollHandle::new(),
        };
        self.open_overlay(Overlay::Race(Box::new(view)), window, cx);
        self.read_race(cx);
    }

    // Every lane's facts, read again off the UI thread.
    pub(super) fn read_race(&mut self, cx: &mut Context<Workspace>) {
        let Some(Overlay::Race(view)) = &mut self.overlay else {
            return;
        };
        let Some(record) = self.kennel.race(&view.folder).cloned() else {
            return;
        };
        view.reading += 1;
        let (serial, reading) = (view.serial, view.reading);
        let asks: Vec<(Lane, Option<Ask>, Seen)> = record
            .lanes
            .iter()
            .map(|lane| (lane.clone(), self.lane_ask(lane), self.lane_seen(lane)))
            .collect();
        let (base, started) = (record.base.clone(), record.started);
        cx.spawn(async move |this, cx| {
            let facts = cx
                .background_spawn(async move {
                    asks.into_iter()
                        .map(|(lane, ask, seen)| {
                            let transcript = lane_transcript(ask, seen);
                            read_facts(&lane, &base, started, transcript)
                        })
                        .collect::<Vec<_>>()
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if let Some(Overlay::Race(view)) = &mut this.overlay
                    && view.serial == serial
                    && view.reading == reading
                {
                    view.facts = facts.into_iter().map(Some).collect();
                    cx.notify();
                }
            });
        })
        .detach();
    }

    // What finding the transcript of a lane's tab's session needs, taken on
    // the UI thread; the finding, which walks folders, is lane_transcript's.
    fn lane_ask(&self, lane: &Lane) -> Option<Ask> {
        let tab = self.kennel.lane_tab(lane)?;
        Some(Ask {
            provider: tab.spec.provider,
            session: tab.spec.session.clone()?,
            roots: self.kennel.tab_roots(tab),
            hold: self.kennel.hold(tab.id),
        })
    }

    // The newest session kennel has seen in a lane's worktree, so a closed
    // tab still counts.
    fn lane_seen(&self, lane: &Lane) -> Seen {
        self.sessions
            .iter()
            .flatten()
            .filter(|s| s.cwd.starts_with(&lane.path))
            .max_by_key(|s| s.modified)
            .map(|s| (s.provider, s.path.clone()))
    }

    pub(super) fn render_race(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> AnyElement {
        let t = theme::tokens(cx).clone();
        let home = self.kennel.home.clone();
        let Some(Overlay::Race(view)) = &self.overlay else {
            return Empty.into_any_element();
        };
        let Some(record) = self.kennel.race(&view.folder) else {
            return Empty.into_any_element();
        };
        let title = fit(record.task.lines().next().unwrap_or("race"), 60);
        let header = sheet_header_named(
            "race-title",
            ICON,
            format!("Race: {title}"),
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
                .typ(Type::Mono)
                .text_color(t.text_muted)
                .child(start(&tilde(&record.home, &home), 48)),
        );
        let body = match &view.mode {
            Mode::Lanes => self.race_lanes(view, record, &t, cx),
            Mode::Files {
                lane,
                selected,
                diff,
            } => self.race_files(view, *lane, *selected, diff.as_ref(), &t, cx),
            Mode::Keep(form) => self.race_keep(view, record, form, &t, cx),
            Mode::Tidy(form) => self.race_tidy(record, form, &t, cx),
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

    fn race_lanes(
        &self,
        view: &RaceView,
        record: &Race,
        t: &Tokens,
        cx: &mut Context<Self>,
    ) -> Div {
        let lanes = self.kennel.lanes_now(&view.folder, Path::is_dir);
        let rows: Vec<AnyElement> = lanes
            .iter()
            .map(|now| {
                let lane = &record.lanes[now.index];
                let facts = view.facts.get(now.index).cloned().flatten();
                lane_row(self, now, lane, facts, now.index == view.selected, t, cx)
                    .into_any_element()
            })
            .collect();
        let copy_key = crate::keys::key("copy-receipt");
        let copy = key_button("race-copy", "Copy Receipts", &copy_key, Kind::Secondary, t)
            .on_click(cx.listener(|this, _, _, cx| this.copy_race_receipts(cx)));
        let tidy = record.kept.is_some().then(|| {
            button_sized(
                "race-tidy",
                "Remove the Other Worktrees…",
                Kind::Secondary,
                Size::Md,
                t,
            )
            .on_click(cx.listener(|this, _, _, cx| this.open_tidy(None, cx)))
        });
        let buttons = tidy
            .map(IntoElement::into_any_element)
            .into_iter()
            .chain([copy.into_any_element()])
            .collect();
        // Its keys (enter for a lane's files, k to keep one) are on the key
        // sheet; the foot says how the lanes stand, and holds the buttons.
        let states: Vec<&State> = lanes.iter().map(|now| &now.state).collect();
        let footer = sheet_footer(
            div()
                .truncate()
                .typ(Type::Small)
                .text_color(t.text_muted)
                .child(lanes_tally(&states)),
            buttons,
        );
        div()
            .flex()
            .flex_col()
            .child(super::scroll::elastic(
                "race-lanes-band",
                &view.lanes,
                div()
                    .id("race-lanes")
                    .track_scroll(&view.lanes)
                    .list_box("Lanes")
                    .flex()
                    .flex_col()
                    .gap(px(S2))
                    .p(px(LIST_PAD))
                    .h(px(BODY_H))
                    .overflow_y_scroll()
                    .children(rows),
            ))
            .child(divider(false, t))
            .child(footer)
    }

    fn race_files(
        &self,
        view: &RaceView,
        lane: usize,
        selected: usize,
        diff: Option<&Result<Diff, String>>,
        t: &Tokens,
        cx: &mut Context<Self>,
    ) -> Div {
        let Some(facts) = view.facts(lane) else {
            return centered(
                div()
                    .typ(Type::Small)
                    .text_color(t.text_muted)
                    .child("Reading the lane…"),
            );
        };
        let files = &facts.changes.files;
        if files.is_empty() {
            return centered(empty_state(
                "icons/check.svg",
                "Nothing changed",
                "This lane's worktree is as the base has it",
                t,
            ));
        }
        let rows: Vec<AnyElement> = files
            .iter()
            .enumerate()
            .map(|(i, file)| {
                let (did, tone, what) = match file.did {
                    Did::Added => ("A", t.ok_text, "Added"),
                    Did::Edited => ("M", t.text_secondary, "Changed"),
                    Did::Deleted => ("D", t.danger_text, "Deleted"),
                };
                // What it added in the ok color and took out in the danger
                // color, as the diff beside it has them.
                let lines = match file.lines {
                    Some((a, r)) => div()
                        .flex()
                        .flex_none()
                        .gap(px(S4))
                        .typ(Type::Caption)
                        .child(div().text_color(t.ok_text).child(format!("+{a}")))
                        .child(div().text_color(t.danger_text).child(format!("-{r}"))),
                    None => div()
                        .flex_none()
                        .typ(Type::Caption)
                        .text_color(t.text_muted)
                        .child("binary"),
                };
                row(("race-file", i), i == selected, H_LIST_ROW, t)
                    .gap(px(S8))
                    .px(px(S8))
                    .aria_label(format!("{what} {}", file.path))
                    .child(
                        div()
                            .flex_none()
                            .w(px(S12))
                            .typ(Type::MonoSmall)
                            .text_color(tone)
                            .child(did),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis_start()
                            .typ(Type::Mono)
                            .text_color(t.text_primary)
                            .child(file.path.clone()),
                    )
                    .child(lines)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(Overlay::Race(view)) = &mut this.overlay
                            && let Mode::Files { selected, diff, .. } = &mut view.mode
                        {
                            *selected = i;
                            *diff = None;
                        }
                        this.read_diff(cx);
                        cx.notify();
                    }))
                    .into_any_element()
            })
            .collect();
        let shown = match diff {
            None => div()
                .flex()
                .size_full()
                .items_center()
                .justify_center()
                .typ(Type::Small)
                .text_color(t.text_muted)
                .child("Reading the diff…")
                .into_any_element(),
            Some(Err(err)) => div()
                .flex()
                .size_full()
                .items_center()
                .justify_center()
                .px(px(S24))
                .child(empty_state(
                    "icons/circle-alert.svg",
                    "Git couldn't show this diff",
                    err.clone(),
                    t,
                ))
                .into_any_element(),
            // Only the lines in sight are built, so a long diff costs no
            // more a frame than a short one.
            Some(Ok(diff)) => {
                let list = uniform_list(
                    "race-diff-lines",
                    diff.lines.len(),
                    cx.processor(|this, range: Range<usize>, _, cx| this.race_diff_rows(range, cx)),
                )
                .with_horizontal_sizing_behavior(ListHorizontalSizingBehavior::Unconstrained)
                .with_width_from_item(Some(diff.widest))
                .track_scroll(&view.scroll)
                .size_full()
                .p(px(S12));
                div()
                    .relative()
                    .size_full()
                    .child(super::scroll::elastic("race-band-1", &view.scroll, list))
                    .vertical_scrollbar(&view.scroll)
                    .into_any_element()
            }
        };
        let back = key_button("race-back", "Back", &keys::fixed("escape"), Kind::Ghost, t)
            .on_click(cx.listener(|this, _, _, cx| {
                if let Some(Overlay::Race(view)) = &mut this.overlay {
                    view.back();
                    cx.notify();
                }
            }));
        let footer = sheet_footer(
            div()
                .typ(Type::Small)
                .text_color(t.text_muted)
                .child(changes_line(&facts.changes)),
            vec![back.into_any_element()],
        );
        div()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .h(px(BODY_H))
                    .child(super::scroll::elastic(
                        "race-files-band",
                        &view.files,
                        div()
                            .id("race-files")
                            .track_scroll(&view.files)
                            .list_box("Files")
                            .flex()
                            .flex_col()
                            .flex_none()
                            .gap(px(S2))
                            .w(px(LIST_W))
                            .p(px(LIST_PAD))
                            .overflow_y_scroll()
                            .children(rows),
                    ))
                    .child(divider(true, t))
                    .child(div().flex_1().min_w_0().overflow_hidden().child(shown)),
            )
            .child(divider(false, t))
            .child(footer)
    }

    fn race_keep(
        &self,
        view: &RaceView,
        record: &Race,
        form: &KeepForm,
        t: &Tokens,
        cx: &mut Context<Self>,
    ) -> Div {
        let lane = &record.lanes[form.lane];
        let who = self.kennel.lane_label(lane);
        let home_at = tilde(&record.home, &self.kennel.home);
        let facts = view.facts(form.lane);
        let (mut commits, files) =
            facts.map_or((0, 0), |f| (f.changes.commits, f.changes.uncommitted));
        let head = match &form.check {
            Some(Ok((head, picks))) => {
                commits = picks.unwrap_or(commits);
                head.as_ref()
            }
            _ => None,
        };
        let question = keep_question(&who, &home_at, head);
        let mut lines: Vec<AnyElement> = Vec::new();
        let tick_row = |id: &'static str, on: bool, words: String, cx: &mut Context<Self>| {
            check_row(div().id(id), words.clone(), on, true, t)
                .typ(Type::Body)
                .text_color(t.text_primary)
                .child(words)
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(Overlay::Race(view)) = &mut this.overlay
                        && let Mode::Keep(form) = &mut view.mode
                    {
                        match id {
                            "race-keep-commits" => form.commits = !form.commits,
                            _ => form.changes = !form.changes,
                        }
                        cx.notify();
                    }
                }))
                .into_any_element()
        };
        if commits > 0 {
            let words = match commits {
                1 => "Cherry-pick its commit".to_string(),
                n => format!("Cherry-pick its {n} commits"),
            };
            lines.push(tick_row("race-keep-commits", form.commits, words, cx));
        }
        if files > 0 {
            let words = match files {
                1 => "Apply its uncommitted changes (1 file)".to_string(),
                n => format!("Apply its uncommitted changes ({n} files)"),
            };
            lines.push(tick_row("race-keep-changes", form.changes, words, cx));
        }
        let nothing = commits == 0 && files == 0;
        let note = match (&form.check, &form.failed) {
            (_, Some(failed)) => Some((failed.clone(), t.danger_text)),
            (None, _) => Some(("Looking at the checkout…".to_string(), t.text_muted)),
            (Some(Err(blocked)), _) => Some((
                crate::race::blocked_words(blocked, &record.home, &self.kennel.home),
                t.danger_text,
            )),
            (Some(Ok(_)), _) if nothing => Some((
                "This lane has nothing to keep: no commits and no uncommitted changes".to_string(),
                t.text_muted,
            )),
            (Some(Ok((now, _))), _) => moved_line(&home_at, now.as_ref(), record.branch.as_deref())
                .map(|line| {
                    (
                        format!("{line}; keeping goes onto what is out"),
                        t.warn_text,
                    )
                }),
        };
        let promise = keep_promise(form.changes && files > 0);
        let can = matches!(form.check, Some(Ok(_)))
            && !nothing
            && !form.running
            && ((form.commits && commits > 0) || (form.changes && files > 0));
        let label = if form.running {
            "Keeping…"
        } else {
            "Keep This One"
        };
        // Until there is something to keep it is drawn as any button that
        // can't be used, and the line above says why.
        let keep = match can {
            true => key_button(
                "race-keep-go",
                label,
                &keys::fixed("enter"),
                Kind::Primary,
                t,
            )
            .on_click(cx.listener(|this, _, _, cx| this.run_keep(cx))),
            false => key_button_off(
                "race-keep-go",
                label,
                &keys::fixed("enter"),
                Kind::Primary,
                Size::Md,
                t,
            ),
        };
        let back = key_button(
            "race-keep-back",
            "Cancel",
            &keys::fixed("escape"),
            Kind::Ghost,
            t,
        )
        .on_click(cx.listener(|this, _, _, cx| {
            if let Some(Overlay::Race(view)) = &mut this.overlay {
                view.back();
                cx.notify();
            }
        }));
        let footer = sheet_footer(
            div(),
            vec![back.into_any_element(), keep.into_any_element()],
        );
        div()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(S12))
                    .h(px(BODY_H))
                    .p(px(S16))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(dialog_title(question, t))
                            .child(dialog_description(promise, t)),
                    )
                    .children(
                        (!lines.is_empty())
                            .then(|| div().flex().flex_col().gap(px(S8)).children(lines)),
                    )
                    .children(
                        note.map(|(text, color)| {
                            div().typ(Type::Prose).text_color(color).child(text)
                        }),
                    ),
            )
            .child(divider(false, t))
            .child(footer)
    }

    fn race_tidy(&self, record: &Race, form: &TidyForm, t: &Tokens, cx: &mut Context<Self>) -> Div {
        let rows: Vec<AnyElement> = form
            .rows
            .iter()
            .enumerate()
            .map(|(i, row)| {
                let lane = &record.lanes[row.lane];
                let words = tidy_words(row.check.as_ref(), row.running);
                let tickable = row.tickable();
                let ticked = if row.ticked {
                    Toggled::True
                } else {
                    Toggled::False
                };
                ringed(
                    div().id(("race-tidy-row", i)),
                    Role::CheckBox,
                    lane.branch.clone(),
                    t,
                )
                .aria_toggled(ticked)
                .flex()
                .items_center()
                .gap(px(S8))
                .h(px(H_ROW))
                .px(px(S8))
                .relative()
                .rounded(px(R_SM))
                .when(i == form.selected, |el| lift(el, t))
                .when(tickable, |el| {
                    let hover = lit(i == form.selected, t);
                    el.group(CHECK).hover(move |s| s.bg(hover))
                })
                .child(checkbox(row.ticked, t).when(!tickable, |el| el.opacity(DISABLED)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .typ(Type::Mono)
                        .text_color(t.text_primary)
                        .child(lane.branch.clone()),
                )
                .child(
                    div()
                        .flex_none()
                        .typ(Type::Small)
                        .text_color(t.text_muted)
                        .child(words),
                )
                .on_click(cx.listener(move |this, _, _, cx| this.tick_tidy(Some(i), cx)))
                .into_any_element()
            })
            .collect();
        let n = form.rows.iter().filter(|r| r.ticked).count();
        let label = match (form.running, n) {
            (true, _) => "Removing…".to_string(),
            (false, 1) => "Remove 1 Worktree".to_string(),
            (false, n) => format!("Remove {n} Worktrees"),
        };
        let go = match n > 0 && !form.running {
            true => key_button(
                "race-tidy-go",
                &label,
                &keys::fixed("enter"),
                Kind::Danger,
                t,
            )
            .on_click(cx.listener(|this, _, window, cx| this.run_tidy(window, cx))),
            false => key_button_off(
                "race-tidy-go",
                &label,
                &keys::fixed("enter"),
                Kind::Danger,
                Size::Md,
                t,
            ),
        };
        let back = key_button(
            "race-tidy-back",
            "Not Now",
            &keys::fixed("escape"),
            Kind::Ghost,
            t,
        )
        .on_click(cx.listener(|this, _, _, cx| {
            if let Some(Overlay::Race(view)) = &mut this.overlay {
                view.back();
                cx.notify();
            }
        }));
        let said = form.said.iter().map(|line| {
            div()
                .typ(Type::Prose)
                .text_color(t.text_secondary)
                .child(line.clone())
        });
        let footer = sheet_footer(div(), vec![back.into_any_element(), go.into_any_element()]);
        let promise = "Their tabs close and their transcripts stay. Git refuses a worktree with changes, and Kennel never forces it.";
        div()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(S12))
                    .h(px(BODY_H))
                    .p(px(S16))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(dialog_title("Remove the other worktrees?", t))
                            .child(dialog_description(promise, t)),
                    )
                    // The rows pull out by their padding, so their boxes
                    // line up with the title while their fill has room.
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(S2))
                            .mx(px(-S8))
                            .children(rows),
                    )
                    .children(said),
            )
            .child(divider(false, t))
            .child(footer)
    }

    // Enter in the compare view: a lane's files, the keep, the tidy.
    pub(super) fn submit_race_view(&mut self, window: &mut Window, cx: &mut Context<Workspace>) {
        let Some(Overlay::Race(view)) = &mut self.overlay else {
            return;
        };
        match &view.mode {
            Mode::Lanes => {
                let lane = view.selected;
                if view.facts(lane).is_some() {
                    view.mode = Mode::Files {
                        lane,
                        selected: 0,
                        diff: None,
                    };
                    self.read_diff(cx);
                }
            }
            Mode::Files { .. } => {}
            Mode::Keep(_) => self.run_keep(cx),
            Mode::Tidy(_) => self.run_tidy(window, cx),
        }
        cx.notify();
    }

    // The picked file's diff against the base, off the UI thread.
    fn read_diff(&mut self, cx: &mut Context<Workspace>) {
        let Some(Overlay::Race(view)) = &self.overlay else {
            return;
        };
        let Mode::Files { lane, selected, .. } = view.mode else {
            return;
        };
        let Some(record) = self.kennel.race(&view.folder) else {
            return;
        };
        let Some(file) = view
            .facts(lane)
            .and_then(|f| f.changes.files.get(selected))
            .map(|f| f.path.clone())
        else {
            return;
        };
        let path = record.lanes[lane].path.clone();
        let base = record.base.clone();
        let serial = view.serial;
        cx.spawn(async move |this, cx| {
            let wanted = file.clone();
            let diff = cx
                .background_spawn(async move {
                    race::diff(&path, &base, &wanted).map(|text| Diff::of(&text))
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if let Some(Overlay::Race(view)) = &mut this.overlay
                    && view.serial == serial
                    && let Mode::Files {
                        lane: l,
                        selected: s,
                        diff: d,
                    } = &mut view.mode
                    && *l == lane
                    && *s == selected
                {
                    *d = Some(diff);
                    view.scroll.scroll_to_item(0, ScrollStrategy::Top);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    // "Keep this one…" on the selected lane: the question, with home
    // looked at off the UI thread first.
    pub(super) fn open_keep(&mut self, lane: Option<usize>, cx: &mut Context<Workspace>) {
        let Some(Overlay::Race(view)) = &mut self.overlay else {
            return;
        };
        if !matches!(view.mode, Mode::Lanes) {
            return;
        }
        let lane = lane.unwrap_or(view.selected);
        let Some(record) = self.kennel.race(&view.folder) else {
            return;
        };
        // A race keeps once (race::keep refuses a second too).
        if record.kept.is_some() || lane >= record.lanes.len() || view.facts(lane).is_none() {
            return;
        }
        view.selected = lane;
        view.mode = Mode::Keep(KeepForm {
            lane,
            commits: true,
            changes: true,
            check: None,
            running: false,
            failed: None,
        });
        let home = record.home.clone();
        let base = record.base.clone();
        let path = record.lanes[lane].path.clone();
        let serial = view.serial;
        cx.spawn(async move |this, cx| {
            let check = cx
                .background_spawn(async move {
                    race::home_ready(&home).map(|()| {
                        let picks = race::head_commit(&path)
                            .and_then(|tip| race::picks(&home, &base, &tip).ok())
                            .map(|p| p.len());
                        (git::head(&home), picks)
                    })
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if let Some(Overlay::Race(view)) = &mut this.overlay
                    && view.serial == serial
                    && let Mode::Keep(form) = &mut view.mode
                {
                    form.check = Some(check);
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn run_keep(&mut self, cx: &mut Context<Workspace>) {
        let Some(Overlay::Race(view)) = &mut self.overlay else {
            return;
        };
        let folder = view.folder.clone();
        let facts = match &view.mode {
            Mode::Keep(form) => view.facts(form.lane).cloned(),
            _ => None,
        };
        let Mode::Keep(form) = &mut view.mode else {
            return;
        };
        let Some(facts) = facts else { return };
        let what = Keep {
            commits: form.commits && facts.changes.commits > 0,
            changes: form.changes && facts.changes.uncommitted > 0,
        };
        if form.running || !matches!(form.check, Some(Ok(_))) || !(what.commits || what.changes) {
            return;
        }
        form.running = true;
        form.failed = None;
        let lane_index = form.lane;
        let Some(record) = self
            .kennel
            .race(&folder)
            .cloned()
            .filter(|r| r.kept.is_none())
        else {
            form.running = false;
            return;
        };
        let lane = record.lanes[lane_index].clone();
        let (home, base) = (record.home.clone(), record.base.clone());
        let id = folder.clone();
        cx.spawn(async move |this, cx| {
            let kept = cx
                .background_spawn(async move { race::keep(&home, &id, &base, &lane, what) })
                .await;
            let _ = this.update(cx, |this, cx| this.kept(&folder, lane_index, kept, cx));
        })
        .detach();
        cx.notify();
    }

    fn kept(
        &mut self,
        folder: &str,
        lane: usize,
        kept: Result<race::Kept, KeepFailed>,
        cx: &mut Context<Workspace>,
    ) {
        let home = self.kennel.home.clone();
        let record = self.kennel.race(folder).cloned();
        match kept {
            Ok(done) => {
                self.kennel.set_kept(folder, lane);
                self.save(cx);
                let at = record
                    .as_ref()
                    .map_or(String::new(), |r| tilde(&r.home, &home));
                self.done(kept_words(&done, &at), cx);
                if let Some(Overlay::Race(view)) = &mut self.overlay
                    && view.folder == folder
                {
                    view.mode = Mode::Lanes;
                }
                self.open_tidy(None, cx);
            }
            Err(failed) => {
                let said = match (&failed, &record) {
                    (KeepFailed::Blocked(blocked), Some(r)) => {
                        crate::race::blocked_words(blocked, &r.home, &home)
                    }
                    (_, record) => {
                        let at = record
                            .as_ref()
                            .map_or(String::new(), |r| tilde(&r.home, &home));
                        let branch = record
                            .as_ref()
                            .and_then(|r| r.lanes.get(lane))
                            .map_or(String::new(), |l| l.branch.clone());
                        keep_failed_words(&failed, &at, &branch)
                    }
                };
                if let Some(Overlay::Race(view)) = &mut self.overlay
                    && let Mode::Keep(form) = &mut view.mode
                {
                    form.running = false;
                    form.failed = Some(said);
                } else {
                    self.toast(said, true, cx);
                }
            }
        }
        cx.notify();
    }

    // The tidy question, for every lane but the kept one, each looked at
    // off the UI thread. A lane with uncommitted work can't be ticked; a
    // running one starts unticked.
    // From "Remove…" on one lane, `only` is that lane: it alone starts
    // ticked, since nothing was kept to leave the others for.
    pub(super) fn open_tidy(&mut self, only: Option<usize>, cx: &mut Context<Workspace>) {
        let Some(Overlay::Race(view)) = &mut self.overlay else {
            return;
        };
        let Some(record) = self.kennel.race(&view.folder).cloned() else {
            return;
        };
        let lanes = self.kennel.lanes_now(&view.folder, |_| true);
        let rows: Vec<TidyRow> = lanes
            .iter()
            .filter(|l| Some(l.index) != record.kept)
            .map(|l| TidyRow {
                lane: l.index,
                check: None,
                ticked: false,
                running: matches!(l.state, State::Running | State::Starting),
            })
            .collect();
        let Some(Overlay::Race(view)) = &mut self.overlay else {
            return;
        };
        view.mode = Mode::Tidy(TidyForm {
            rows,
            selected: 0,
            running: false,
            said: Vec::new(),
        });
        let serial = view.serial;
        let base = record.base.clone();
        let asks: Vec<(usize, Lane)> = record
            .lanes
            .iter()
            .cloned()
            .enumerate()
            .filter(|(i, _)| Some(*i) != record.kept)
            .collect();
        cx.spawn(async move |this, cx| {
            let checks = cx
                .background_spawn(async move {
                    asks.into_iter()
                        .map(|(i, lane)| (i, race::tidy_check(&lane, &base)))
                        .collect::<Vec<_>>()
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if let Some(Overlay::Race(view)) = &mut this.overlay
                    && view.serial == serial
                    && let Mode::Tidy(form) = &mut view.mode
                {
                    for (lane, check) in checks {
                        if let Some(row) = form.rows.iter_mut().find(|r| r.lane == lane) {
                            row.ticked = starts_ticked(&check, row.running, row.lane, only);
                            row.check = Some(check);
                        }
                    }
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    // Space in the tidy question, or a click on a row.
    pub(super) fn tick_tidy(&mut self, row: Option<usize>, cx: &mut Context<Workspace>) {
        if let Some(Overlay::Race(view)) = &mut self.overlay {
            match &mut view.mode {
                Mode::Tidy(form) if !form.running => {
                    let at = row.unwrap_or(form.selected);
                    form.selected = at;
                    if let Some(row) = form.rows.get_mut(at)
                        && row.tickable()
                    {
                        row.ticked = !row.ticked;
                    }
                }
                Mode::Keep(form) if !form.running => {
                    // Space ticks the boxes in turn: both, then each alone.
                    (form.commits, form.changes) = match (form.commits, form.changes) {
                        (true, true) => (true, false),
                        (true, false) => (false, true),
                        _ => (true, true),
                    };
                }
                _ => {}
            }
            cx.notify();
        }
    }

    // The ticked lanes: their tabs closed (their transcripts stay, and the
    // tabs are in "Reopen the tab you closed"), then each worktree removed
    // by git without --force, and its branch deleted only while it still
    // points at the base.
    fn run_tidy(&mut self, window: &mut Window, cx: &mut Context<Workspace>) {
        let Some(Overlay::Race(view)) = &mut self.overlay else {
            return;
        };
        let folder = view.folder.clone();
        let Mode::Tidy(form) = &mut view.mode else {
            return;
        };
        if form.running {
            return;
        }
        let picked: Vec<usize> = form
            .rows
            .iter()
            .filter(|r| r.ticked && r.tickable())
            .map(|r| r.lane)
            .collect();
        if picked.is_empty() {
            return;
        }
        form.running = true;
        let Some(record) = self.kennel.race(&folder).cloned() else {
            return;
        };
        let tabs: Vec<u64> = self
            .kennel
            .tabs
            .iter()
            .filter(|t| {
                picked
                    .iter()
                    .any(|&lane| t.spec.cwd.starts_with(&record.lanes[lane].path))
            })
            .map(|t| t.id)
            .collect();
        self.close_all(&tabs, window, cx);
        let lanes: Vec<Lane> = picked.iter().map(|&i| record.lanes[i].clone()).collect();
        let (home, base) = (record.home.clone(), record.base.clone());
        cx.spawn(async move |this, cx| {
            let removed = cx
                .background_spawn(async move {
                    lanes
                        .iter()
                        .map(|lane| (lane.branch.clone(), race::remove(&home, lane, &base)))
                        .collect::<Vec<_>>()
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                let said: Vec<String> = removed
                    .into_iter()
                    .map(|(branch, done)| match done {
                        Ok(r) if r.branch_deleted => format!("Removed {branch} and its branch"),
                        Ok(_) => format!("Removed {branch}; its branch stays, it has commits"),
                        Err(why) => format!("Git kept {branch}: {why}"),
                    })
                    .collect();
                if let Some(Overlay::Race(view)) = &mut this.overlay
                    && let Mode::Tidy(form) = &mut view.mode
                {
                    form.running = false;
                    form.said = said;
                    for row in &mut form.rows {
                        row.ticked = false;
                    }
                }
                this.read_branches(cx);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    // Every lane as one Markdown receipt, under the task.
    pub(super) fn copy_race_receipts(&mut self, cx: &mut Context<Workspace>) {
        let Some(Overlay::Race(view)) = &self.overlay else {
            return;
        };
        let Some(record) = self.kennel.race(&view.folder) else {
            return;
        };
        let home = &self.kennel.home;
        let receipts: Vec<receipt::Receipt> = record
            .lanes
            .iter()
            .enumerate()
            .map(|(i, lane)| {
                let facts = view.facts(i);
                let tab = self.kennel.lane_tab(lane);
                receipt::Receipt {
                    title: format!("Lane {}: {}", i + 1, self.kennel.lane_label(lane)),
                    agent: Some(lane.agent.label().to_string()),
                    session: tab.and_then(|t| t.spec.session.clone()),
                    tab: tab.map(Tab::name),
                    folder: Some(tilde(&lane.path, home)),
                    asked: None,
                    prompt: Some(record.task.clone()),
                    took: facts.and_then(|f| f.took).map(|ms| ms as i64),
                    window: None,
                    files: facts.map(|f| receipt_files(&f.changes)),
                    commands: facts.and_then(|f| f.commands.as_ref()).map(|c| {
                        c.iter()
                            .map(|command| receipt::Ran {
                                command: command.clone(),
                                agent: false,
                                typed: false,
                            })
                            .collect()
                    }),
                    notes: Vec::new(),
                }
            })
            .collect();
        let heading = format!("Race: {}", record.task.lines().next().unwrap_or(""));
        let text = receipt::markdown(&heading, &[], &receipts);
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        self.done(format!("Copied {} receipts", receipts.len()), cx);
    }

    // Space in the compare view.
    pub(super) fn tick_race(
        &mut self,
        _: &crate::actions::TickRace,
        _: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        self.tick_tidy(None, cx);
    }

    // k in the compare view: the keep question for the selected lane.
    pub(super) fn keep_race_lane(
        &mut self,
        _: &crate::actions::KeepRaceLane,
        _: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        self.open_keep(None, cx);
    }

    // "Go to tab" on a lane's row.
    fn go_to_lane(&mut self, id: u64, window: &mut Window, cx: &mut Context<Workspace>) {
        if let Some(index) = self.kennel.index_of(id) {
            self.close_overlay(window, cx);
            self.show(index, window, cx);
        }
    }

    // "Start" on a lane whose tab never started: its tab, with the task.
    fn start_lane(&mut self, lane: usize, window: &mut Window, cx: &mut Context<Workspace>) {
        let Some(Overlay::Race(view)) = &self.overlay else {
            return;
        };
        let folder = view.folder.clone();
        let Some(task) = self.kennel.race(&folder).map(|r| r.task.clone()) else {
            return;
        };
        self.close_overlay(window, cx);
        self.start_lanes(&folder, &task, Some(lane), false, window, cx);
    }

    // The demo steps for screenshots (ui/demo.rs).
    #[cfg(debug_assertions)]
    // compare-file=N picks the Nth file of the lane open in the compare
    // view, as a click on it would.
    pub(super) fn demo_race(
        &mut self,
        step: &str,
        arg: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match step {
            "race" => {
                if let Some(Overlay::NewTab(dialog)) = &mut self.overlay
                    && dialog.race.is_none()
                {
                    dialog.toggle_race(window, cx);
                }
                self.look_for_base(cx);
            }
            "race-add" => {
                let choices = self.race_choices_now(window, cx);
                if let Some(Overlay::NewTab(dialog)) = &mut self.overlay {
                    dialog.add_lane(&choices);
                }
            }
            "race-start" => {
                if let Some(Overlay::NewTab(dialog)) = self.overlay.take() {
                    self.submit_new_tab(dialog, window, cx);
                }
            }
            "compare" => {
                let folder = self.kennel.race_folders().into_iter().next_back();
                if let Some(folder) = folder {
                    self.open_race(folder, window, cx);
                }
            }
            "compare-open" => self.submit_race_view(window, cx),
            "compare-file" => {
                if let Some(Overlay::Race(view)) = &mut self.overlay
                    && let Mode::Files { selected, diff, .. } = &mut view.mode
                {
                    *selected = arg.parse().unwrap_or(0);
                    *diff = None;
                }
                self.read_diff(cx);
            }
            "keep" => self.open_keep(None, cx),
            "tidy" => self.open_tidy(None, cx),
            _ => {}
        }
        cx.notify();
    }

    // The choices the dialog's lanes have, for where its tab would go.
    pub(super) fn race_choices_now(&self, window: &Window, cx: &App) -> Vec<Choice> {
        let Some(Overlay::NewTab(dialog)) = &self.overlay else {
            return Vec::new();
        };
        let place = self.new_tab_place_now(dialog, window, cx);
        self.kennel
            .race_choices(self.kennel.race_place(place.as_deref()))
    }

    // What the dialog says about the accounts its lanes can't run on.
    fn race_left_out_now(&self, window: &Window, cx: &App) -> Option<String> {
        let Some(Overlay::NewTab(dialog)) = &self.overlay else {
            return None;
        };
        let place = self.new_tab_place_now(dialog, window, cx);
        let left = self
            .kennel
            .race_left_out(self.kennel.race_place(place.as_deref()));
        crate::race::left_out_line(&left)
    }

    // The lanes in the new tab dialog, in the run choice's place.
    pub(super) fn race_section(
        &self,
        dialog: &NewTab,
        knob: f32,
        t: &Tokens,
        window: &Window,
        cx: &mut Context<Workspace>,
    ) -> Option<Div> {
        let form = dialog.race.as_ref()?;
        let choices = self.race_choices_now(window, cx);
        let names = dialog.lane_branches(cx);
        let rows: Vec<AnyElement> = form
            .lanes
            .iter()
            .enumerate()
            .map(|(i, choice)| {
                let refused = form
                    .refused
                    .as_ref()
                    .filter(|(lane, _)| *lane == i)
                    .map(|(_, said)| said.clone());
                let name = names.get(i).cloned().unwrap_or_default();
                let choices = choices.clone();
                // A click, enter or space steps to the next agent, and a
                // shift-click back to the one before. It opens no menu,
                // so its icon is a stepper's, not a dropdown's.
                let pick = cycle_button(
                    ("race-lane", i),
                    format!("Lane {}: {}, pick the next agent", i + 1, choice.shown()),
                    marks::provider_at(choice.provider, ICON_SM, t.text_secondary, t),
                    choice.shown(),
                    t,
                )
                .tooltip(tooltip("Next agent, Shift-click for the one before", None))
                .tooltip_show_delay(tooltip_delay())
                .on_click(cx.listener(move |this, e: &ClickEvent, _, cx| {
                    if let Some(Overlay::NewTab(dialog)) = &mut this.overlay {
                        dialog.step_choice(i, &choices, e.modifiers().shift);
                        cx.notify();
                    }
                }));
                // Two lanes is the least a race has, so theirs can't go; the
                // place stays, and the branch beside it keeps its width as
                // lanes come and go.
                let remove = match form.lanes.len() > race::LEAST {
                    true => {
                        let what = format!("Remove lane {}", i + 1);
                        icon_button(("race-lane-remove", i), "icons/close.svg", &what, t)
                            .tooltip(tooltip(what, None))
                            .tooltip_show_delay(tooltip_delay())
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(Overlay::NewTab(dialog)) = &mut this.overlay {
                                    dialog.remove_lane(i);
                                    cx.notify();
                                }
                            }))
                            .into_any_element()
                    }
                    false => icon_button_slot().into_any_element(),
                };
                div()
                    .flex()
                    .flex_col()
                    .gap(px(S2))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(S8))
                            .child(pick)
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .typ(Type::Mono)
                                    .text_color(t.text_muted)
                                    .child(name),
                            )
                            .child(remove),
                    )
                    .children(
                        refused.map(|said| {
                            div().typ(Type::Prose).text_color(t.danger_text).child(said)
                        }),
                    )
                    .into_any_element()
            })
            .collect();
        let add = (form.lanes.len() < race::MOST).then(|| {
            let choices = choices.clone();
            button_sized("race-add", "Add a Lane", Kind::Ghost, Size::Md, t).on_click(cx.listener(
                move |this, _, _, cx| {
                    if let Some(Overlay::NewTab(dialog)) = &mut this.overlay {
                        dialog.add_lane(&choices);
                        cx.notify();
                    }
                },
            ))
        });
        // Like the dialog's other switches, with no key of its own.
        let side = switch_row(
            "race-side",
            "Side by side",
            "Side by side",
            None,
            form.side,
            knob,
            true,
            t,
        )
        .on_click(cx.listener(|this, _, _, cx| {
            if let Some(Overlay::NewTab(dialog)) = &mut this.overlay
                && let Some(form) = &mut dialog.race
            {
                form.side = !form.side;
                cx.notify();
            }
        }));
        let text = dialog.text_now(cx);
        let note = match &form.look {
            Some((seen, Some(look))) if *seen == text && look.changes => {
                Some(crate::race::uncommitted_line(&look.base))
            }
            _ => None,
        };
        let error = form.error.clone();
        let left_out = self.race_left_out_now(window, cx);
        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(S6))
                .mt(px(FIELD_GAP))
                .child(super::forms::field_label("Lanes", t))
                .children(rows)
                // Its own width, not the column's.
                .children(add.map(|add| div().flex().child(add)))
                .children(
                    left_out
                        .map(|line| div().typ(Type::Prose).text_color(t.text_muted).child(line)),
                )
                .child(side)
                .children(
                    note.map(|line| div().typ(Type::Prose).text_color(t.warn_text).child(line)),
                )
                .children(error.map(|e| super::forms::field_error(e, t))),
        )
    }

    // While the dialog is open, the prefix keeps up with the task typed.
    pub(super) fn race_follow_task(&mut self, window: &mut Window, cx: &mut Context<Workspace>) {
        if let Some(Overlay::NewTab(dialog)) = &mut self.overlay {
            dialog.follow_task(window, cx);
        }
    }
}

// Where a step from `at` lands in a list of `len`, round its ends.
fn stepped(at: usize, len: usize, back: bool) -> usize {
    match (len, back) {
        (0, _) => 0,
        (_, false) => (at + 1) % len,
        (_, true) => (at + len - 1) % len,
    }
}

// A row's fill under the pointer, as controls::row has it, for the rows
// here that aren't built on it.
fn lit(selected: bool, t: &Tokens) -> Hsla {
    match selected {
        true => t.selected_hover,
        false => t.hover,
    }
}

// A lane's state as the badge on its row says it, in sentence case, and the
// tone it speaks in. Why a lane failed goes on a line of its own.
fn state_badge(state: &State) -> (String, Tone) {
    let tone = match state {
        State::Done | State::Kept => Tone::Ok,
        State::Failed(_) => Tone::Danger,
        State::Running | State::Starting => Tone::Accent,
        _ => Tone::Neutral,
    };
    let label = state.label();
    let mut chars = label.chars();
    let word = match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    };
    (word, tone)
}

// The compare view's foot: how many lanes, and how many still at work.
pub fn lanes_tally(states: &[&State]) -> String {
    let n = states.len();
    let lanes = match n {
        1 => "1 lane".to_string(),
        n => format!("{n} lanes"),
    };
    let working = (states.iter())
        .filter(|s| matches!(s, State::Running | State::Starting))
        .count();
    match working {
        0 => lanes,
        w => format!("{lanes}, {w} at work"),
    }
}

// One row of the compare view: the agent's mark, its name and state, the
// branch it works on, and what it changed and did, with its buttons on the
// right. The chosen row is lifted; the pointer lights the others.
fn lane_row(
    this: &Workspace,
    now: &LaneNow,
    lane: &Lane,
    facts: Option<Result<Facts, String>>,
    selected: bool,
    t: &Tokens,
    cx: &mut Context<Workspace>,
) -> Stateful<Div> {
    let index = now.index;
    let label = this.kennel.lane_label(lane);
    let (state, tone) = state_badge(&now.state);
    let why = match &now.state {
        State::Failed(why) => Some(why.clone()),
        _ => None,
    };
    let (lines, error): (Vec<String>, Option<String>) = match &facts {
        None if now.state.compares() => (vec!["Reading…".into()], None),
        None => (vec!["Its worktree is gone".into()], None),
        Some(Err(err)) => (Vec::new(), Some(err.clone())),
        Some(Ok(f)) if !f.there => (vec!["Its worktree is gone".into()], None),
        Some(Ok(f)) => (vec![changes_line(&f.changes), work_line(f)], None),
    };
    let mut buttons: Vec<AnyElement> = Vec::new();
    let never = matches!(&now.state, State::Failed(why) if why == NEVER_STARTED);
    if never {
        buttons.push(
            button_sized(("race-remove", index), "Remove…", Kind::Ghost, Size::Md, t)
                .on_click(cx.listener(move |this, _, _, cx| this.open_tidy(Some(index), cx)))
                .into_any_element(),
        );
        buttons.push(
            button_sized(("race-start", index), "Start", Kind::Secondary, Size::Md, t)
                .on_click(
                    cx.listener(move |this, _, window, cx| this.start_lane(index, window, cx)),
                )
                .into_any_element(),
        );
    }
    if let Some(id) = now.tab {
        buttons.push(
            button_sized(("race-go", index), "Go to Tab", Kind::Ghost, Size::Md, t)
                .on_click(cx.listener(move |this, _, window, cx| this.go_to_lane(id, window, cx)))
                .into_any_element(),
        );
    }
    let can_keep = facts
        .as_ref()
        .is_some_and(|f| f.as_ref().is_ok_and(|f| f.there))
        && !matches!(now.state, State::Kept | State::SetAside);
    if can_keep {
        buttons.push(
            button_sized(
                ("race-keep", index),
                "Keep This One…",
                Kind::Secondary,
                Size::Md,
                t,
            )
            .on_click(cx.listener(move |this, _, _, cx| this.open_keep(Some(index), cx)))
            .into_any_element(),
        );
    }
    let hover = lit(selected, t);
    div()
        .id(("race-row", index))
        .option(selected)
        .relative()
        .flex()
        .flex_none()
        .items_start()
        .gap(px(MARK_GAP))
        .px(px(INSET_X))
        .py(px(S10))
        .rounded(px(R_SM))
        .when(selected, |el| lift(el, t))
        .hover(move |s| s.bg(hover))
        // The mark sits level with the name, whose line is 16 px tall.
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(px(H_BADGE))
                .child(marks::provider_at(lane.agent, ICON_MD, t.text_secondary, t)),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .gap(px(S2))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(S8))
                        .h(px(H_BADGE))
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .typ(Type::BodyStrong)
                                .text_color(t.text_primary)
                                .child(label),
                        )
                        .child(badge(state, tone, t)),
                )
                .child(
                    div()
                        .truncate()
                        .typ(Type::Mono)
                        .text_color(t.text_muted)
                        .child(lane.branch.clone()),
                )
                .children(
                    why.map(|why| div().typ(Type::Prose).text_color(t.danger_text).child(why)),
                )
                .children(lines.into_iter().map(|line| {
                    div()
                        .truncate()
                        .typ(Type::Small)
                        .text_color(t.text_secondary)
                        .child(line)
                }))
                .children(
                    error.map(|err| div().typ(Type::Prose).text_color(t.danger_text).child(err)),
                ),
        )
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(S6))
                .children(buttons),
        )
        .on_click(cx.listener(move |this, _, _, cx| {
            if let Some(Overlay::Race(view)) = &mut this.overlay {
                view.selected = index;
                cx.notify();
            }
        }))
}

// A diff as git prints it, read into lines once as it arrives, so drawing
// it only picks each line's color.
pub struct Diff {
    lines: Vec<(Line, SharedString)>,
    // The longest line, which sets how far the list scrolls sideways.
    widest: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Line {
    Meta,
    Added,
    Removed,
    Hunk,
    Context,
}

impl Diff {
    fn of(text: &str) -> Diff {
        let lines: Vec<(Line, SharedString)> = (text.lines().take(DIFF_LINES))
            .map(|line| {
                let kind = if line.starts_with("+++") || line.starts_with("---") {
                    Line::Meta
                } else if line.starts_with('+') {
                    Line::Added
                } else if line.starts_with('-') {
                    Line::Removed
                } else if line.starts_with("@@") {
                    Line::Hunk
                } else {
                    Line::Context
                };
                let line = if line.is_empty() { " " } else { line };
                (kind, SharedString::from(line.to_string()))
            })
            .collect();
        let widest = (lines.iter().enumerate())
            .max_by_key(|(_, (_, line))| line.chars().count())
            .map_or(0, |(at, _)| at);
        Diff { lines, widest }
    }
}

// Added lines in the ok color, removed ones in the danger color.
fn line_color(line: Line, t: &Tokens) -> Hsla {
    match line {
        Line::Meta => t.text_muted,
        Line::Added => t.ok_text,
        Line::Removed => t.danger_text,
        Line::Hunk => t.accent_text,
        Line::Context => t.text_secondary,
    }
}

impl Workspace {
    // The diff's lines in `range`, one mono line each.
    fn race_diff_rows(
        &mut self,
        range: Range<usize>,
        cx: &mut Context<Workspace>,
    ) -> Vec<AnyElement> {
        let t = theme::tokens(cx).clone();
        let Some(Overlay::Race(view)) = self.listed_overlay() else {
            return Vec::new();
        };
        let Mode::Files {
            diff: Some(Ok(diff)),
            ..
        } = &view.mode
        else {
            return Vec::new();
        };
        (diff.lines.get(range).unwrap_or_default().iter())
            .map(|(kind, line)| {
                div()
                    .whitespace_nowrap()
                    .typ(Type::Mono)
                    .text_color(line_color(*kind, &t))
                    .child(line.clone())
                    .into_any_element()
            })
            .collect()
    }
}

fn centered(content: impl IntoElement) -> Div {
    div()
        .flex()
        .items_center()
        .justify_center()
        .h(px(BODY_H + H_FOOTER_ACTIONS))
        .child(content)
}

fn receipt_files(changes: &Changes) -> Vec<receipt::File> {
    changes
        .files
        .iter()
        .map(|f| receipt::File {
            path: f.path.clone(),
            did: match f.did {
                Did::Added => receipt::Did::Added,
                Did::Edited => receipt::Did::Edited,
                Did::Deleted => receipt::Did::Deleted,
            },
            lines: f.lines.map(|(inserted, removed)| receipt::Lines {
                inserted,
                removed,
                edits: 0,
            }),
        })
        .collect()
}

// The newest session kennel has seen in a lane's worktree, and its agent.
type Seen = Option<(Provider, PathBuf)>;

// A lane's tab's session, to find the transcript of off the UI thread.
struct Ask {
    provider: Provider,
    session: String,
    roots: Roots,
    hold: Hold,
}

// The transcript a lane's agent writes: its tab's session's, else the
// newest session kennel has seen in its worktree (`seen`). Off the UI
// thread, since finding a session's transcript can walk every project or
// day folder.
fn lane_transcript(ask: Option<Ask>, seen: Seen) -> Seen {
    ask.and_then(|a| {
        turn::transcript(&a.roots, a.provider, &a.session, &a.hold).map(|path| (a.provider, path))
    })
    .or(seen)
}

// One lane's facts: git's changes in its worktree, and from its transcript
// the commands run and the time from the race's start to its last write.
fn read_facts(
    lane: &Lane,
    base: &str,
    started: u64,
    transcript: Option<(Provider, PathBuf)>,
) -> Result<Facts, String> {
    if !lane.path.is_dir() {
        return Ok(Facts {
            changes: Changes::default(),
            commands: None,
            took: None,
            there: false,
        });
    }
    let changes = race::changes(&lane.path, base)?;
    let from = started as i64 * 1000;
    let mut commands = None;
    let mut took = None;
    if let Some((provider, path)) = transcript {
        let now = now_secs() as i64 * 1000;
        commands = facts::turn(provider, &path, from, now, &AtomicBool::new(false))
            .map(|turn| turn.commands);
        took = std::fs::metadata(&path)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|m| m.duration_since(UNIX_EPOCH).ok())
            .map(|m| (m.as_millis() as i64 - from).max(0) as u64);
    }
    Ok(Facts {
        changes,
        commands,
        took,
        there: true,
    })
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or(Duration::ZERO)
        .as_secs()
}

use crate::app::Tab;

#[cfg(test)]
mod tests {
    use super::{
        Ask, DIFF_LINES, Diff, Hold, Line, PathBuf, Roots, State, Tone, lane_transcript,
        lanes_tally, state_badge, stepped,
    };
    use crate::ui::headless::Headless;
    use crate::ui::workspace::Overlay;

    // A diff is read into lines once: each line's kind, blank ones kept as
    // a space so they keep their height, and the widest one found.
    #[test]
    fn a_diff_is_read_into_kinds_of_line_once() {
        let diff =
            Diff::of("--- a/x\n+++ b/x\n@@ -1 +1 @@\n-old\n+a much longer new line\n\n same\n");
        let kinds: Vec<Line> = diff.lines.iter().map(|(kind, _)| *kind).collect();
        assert_eq!(
            kinds,
            [
                Line::Meta,
                Line::Meta,
                Line::Hunk,
                Line::Removed,
                Line::Added,
                Line::Context,
                Line::Context
            ]
        );
        assert_eq!(diff.lines[5].1.as_ref(), " ");
        assert_eq!(diff.widest, 4);
        let long = "+x\n".repeat(DIFF_LINES + 10);
        assert_eq!(Diff::of(&long).lines.len(), DIFF_LINES);
        assert_eq!(Diff::of("").widest, 0);
    }

    // A lane's transcript is its tab's session's when that has one, else
    // the newest seen in its worktree, as before the finding moved off the
    // UI thread.
    #[test]
    fn a_lane_reads_its_tabs_transcript_else_the_newest_seen() {
        let home = tempfile::tempdir().unwrap();
        let id = "aaaaaaaa-0000-4000-8000-000000000001";
        let dir = home.path().join(".claude/projects/-w");
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join(format!("{id}.jsonl"));
        std::fs::write(&file, "{}\n").unwrap();
        let seen = Some((Provider::Codex, PathBuf::from("/seen.jsonl")));
        let ask = |session: &str| Ask {
            provider: Provider::Claude,
            session: session.into(),
            roots: Roots::home(home.path()),
            hold: Hold::default(),
        };
        assert_eq!(
            lane_transcript(Some(ask(id)), seen.clone()),
            Some((Provider::Claude, file))
        );
        let gone = "bbbbbbbb-0000-4000-8000-000000000002";
        assert_eq!(lane_transcript(Some(ask(gone)), seen.clone()), seen);
        assert_eq!(lane_transcript(None, seen.clone()), seen);
        assert_eq!(lane_transcript(None, None), None);
    }

    // A lane's badge says its state in sentence case, in the tone it
    // speaks in, and the foot counts the lanes and those still at work.
    #[test]
    fn a_lanes_state_is_a_badge_and_the_foot_counts_them() {
        assert_eq!(state_badge(&State::Done), ("Done".into(), Tone::Ok));
        assert_eq!(
            state_badge(&State::SetAside),
            ("Set aside".into(), Tone::Neutral)
        );
        assert_eq!(
            state_badge(&State::Failed("exited".into())),
            ("Failed".into(), Tone::Danger)
        );
        assert_eq!(state_badge(&State::Running).1, Tone::Accent);
        let (done, running) = (State::Done, State::Running);
        assert_eq!(lanes_tally(&[&done]), "1 lane");
        assert_eq!(
            lanes_tally(&[&done, &running, &running]),
            "3 lanes, 2 at work"
        );
    }

    fn race_form(h: &mut Headless) -> Option<(bool, String)> {
        h.read(|this, _, _| match &this.overlay {
            Some(Overlay::NewTab(dialog)) => dialog
                .race
                .as_ref()
                .map(|form| (form.side, form.lanes[0].label.clone())),
            _ => None,
        })
    }

    fn back_to(h: &mut Headless, name: &str) {
        for _ in 0..80 {
            if h.focused() == name {
                return;
            }
            h.press("shift-tab");
        }
        panic!("shift+tab never reached {name}");
    }

    #[test]
    fn the_keys_reach_a_lanes_agent_and_side_by_side() {
        let mut h = Headless::new();
        h.steps("new-tab");
        // The throwaway home is no checkout, so the race is put in by hand.
        h.window.update(|this, _, cx| {
            if let Some(Overlay::NewTab(dialog)) = &mut this.overlay {
                dialog.race = Some(RaceForm::new(Provider::Claude, &[], false));
            }
            cx.notify();
        });
        h.window.draw();
        // The folder field keeps tab to complete, so go round the other way.
        let stops = h.round("shift-tab", 80);
        let lane = "control:Lane 1: Claude, pick the next agent";
        assert!(stops.iter().any(|s| s == lane), "{stops:?}");
        assert!(
            stops.iter().any(|s| s == "control:Side by side"),
            "{stops:?}"
        );
        // Space flips side by side, and steps the lane to the next agent.
        assert_eq!(race_form(&mut h), Some((true, "claude".into())));
        back_to(&mut h, "control:Side by side");
        h.press("space");
        assert_eq!(race_form(&mut h).map(|f| f.0), Some(false));
        back_to(&mut h, lane);
        h.press("space");
        assert_ne!(race_form(&mut h).map(|f| f.1), Some("claude".into()));
    }

    #[test]
    fn a_lanes_agent_steps_both_ways_round_the_list() {
        assert_eq!(stepped(0, 3, false), 1);
        assert_eq!(stepped(2, 3, false), 0);
        assert_eq!(stepped(0, 3, true), 2);
        assert_eq!(stepped(2, 3, true), 1);
        assert_eq!(stepped(0, 1, true), 0);
        assert_eq!(stepped(0, 0, false), 0);
    }

    // A lane's tab is the one made in its worktree: when a tab can't be
    // made, the one on screen (another lane's, or none of the race's) must
    // not go into the side-by-side split in its place.
    #[test]
    fn started_lanes_are_the_tabs_in_their_worktrees() {
        let code = include_str!("race.rs");
        let start = &code[code.find("pub(super) fn start_lanes(").unwrap()..];
        let start = &start[..start.find("\n    }\n").unwrap()];
        assert!(start.contains("self.kennel.lane_tab(lane)"));
        assert!(!start.contains("self.kennel.tab()"));
        // And a race done before a restart isn't toasted again.
        let workspace = include_str!("workspace.rs");
        assert!(workspace.contains("let kennel_races_done = kennel.finished_races()"));
        assert!(workspace.contains("raced: kennel_races_done,"));
    }

    use super::{
        Changes, Choice, Did, Facts, Head, Program, Provider, RaceForm, Tidy, TidyRow,
        changes_line, keep_failed_words, keep_promise, keep_question, kept_words, moved_line,
        starts_ticked, tidy_words, work_line,
    };
    use kennel::race::Changed;
    use kennel::race::{KeepFailed, Kept};

    fn changes() -> Changes {
        Changes {
            files: vec![
                Changed {
                    path: "a".into(),
                    did: Did::Added,
                    lines: Some((10, 0)),
                },
                Changed {
                    path: "b".into(),
                    did: Did::Edited,
                    lines: Some((2, 3)),
                },
                Changed {
                    path: "c.bin".into(),
                    did: Did::Deleted,
                    lines: None,
                },
            ],
            commits: 2,
            uncommitted: 1,
        }
    }

    #[test]
    fn a_lanes_row_says_what_it_changed_and_did() {
        assert_eq!(
            changes_line(&changes()),
            "+12 -3 in 3 files: 1 added, 1 edited, 1 deleted"
        );
        assert_eq!(changes_line(&Changes::default()), "No files changed");
        let facts = Facts {
            changes: changes(),
            commands: Some(vec!["cargo test".into()]),
            took: Some(250_000),
            there: true,
        };
        assert_eq!(
            work_line(&facts),
            "2 commits, uncommitted changes, 1 command, 4 min 10 s"
        );
        let unknown = Facts {
            commands: None,
            took: None,
            ..facts
        };
        assert_eq!(
            work_line(&unknown),
            "2 commits, uncommitted changes, commands unknown"
        );
    }

    #[test]
    fn the_keep_question_names_where_and_what_moved() {
        let main = Head::Branch("main".into());
        assert_eq!(
            keep_question("Codex", "~/api", Some(&main)),
            "Keep Codex's work in ~/api on main?"
        );
        let other = Head::Branch("other".into());
        assert_eq!(
            moved_line("~/api", Some(&other), Some("main")).as_deref(),
            Some("~/api is on other now, not main")
        );
        assert_eq!(moved_line("~/api", Some(&main), Some("main")), None);
        assert_eq!(moved_line("~/api", Some(&main), None), None);
    }

    // The way back is named only after a keep of commits alone: after
    // changes `git reset --keep` leaves them, or refuses.
    #[test]
    fn the_keep_toast_names_a_way_back_only_where_one_works() {
        let kept = |commits, files| Kept {
            commits,
            files,
            before: "refs/kennel/race/r/before".into(),
        };
        assert_eq!(
            kept_words(&kept(2, 0), "~/api"),
            "Kept 2 commits in ~/api. To go back: git reset --keep refs/kennel/race/r/before."
        );
        for (commits, files) in [(0, 1), (1, 3)] {
            let said = kept_words(&kept(commits, files), "~/api");
            assert!(!said.contains("reset"), "{said}");
            assert!(
                said.ends_with("git status shows what it changed."),
                "{said}"
            );
        }
        assert_eq!(
            kept_words(&kept(1, 3), "~/api"),
            "Kept 1 commit and 3 files left uncommitted in ~/api. git status shows what it changed."
        );
        assert!(keep_promise(false).contains("reset --keep"));
        assert!(!keep_promise(true).contains("reset"));
    }

    #[test]
    fn a_keep_that_failed_says_what_is_left() {
        let unchanged = "Nothing in your checkout changed.";
        let conflict = KeepFailed::Conflict("a1b2c3d fix".into());
        assert_eq!(
            keep_failed_words(&conflict, "~/api", "race/x"),
            format!("The cherry-pick stopped on a1b2c3d fix. {unchanged}")
        );
        assert!(keep_failed_words(&KeepFailed::Merged, "~/api", "race/x").contains("race/x"));
        let over = keep_failed_words(&KeepFailed::Overwrites(".env".into()), "~/api", "race/x");
        assert!(over.contains(".env") && over.ends_with("Nothing in your checkout changed."));
        assert!(keep_failed_words(&KeepFailed::AlreadyKept, "~/api", "race/x").contains("kept"));
        let case = keep_failed_words(
            &KeepFailed::CaseRenamed("README.md".into()),
            "~/api",
            "race/x",
        );
        assert!(
            case.contains("README.md") && case.contains("race/x"),
            "{case}"
        );
        assert!(
            case.ends_with(unchanged) && !case.contains("without tracking"),
            "{case}"
        );
        let moved = keep_failed_words(&KeepFailed::CaseMoved("docs".into()), "~/api", "race/x");
        assert!(
            moved.contains("docs") && moved.contains("git mv in race/x"),
            "{moved}"
        );
        assert!(
            moved.ends_with(unchanged) && !moved.contains("without tracking"),
            "{moved}"
        );
        // Git wouldn't take kennel's commits back: never "nothing changed".
        let stuck = KeepFailed::NotPutBack {
            why: Box::new(KeepFailed::Refused("a.txt: patch does not apply".into())),
            said: "Entry 'a.txt' not uptodate. Cannot merge.".into(),
        };
        let said = keep_failed_words(&stuck, "~/api", "race/x");
        assert!(!said.contains(unchanged), "{said}");
        assert_eq!(
            said,
            "Its uncommitted changes don't apply: a.txt: patch does not apply. Git wouldn't take \
             back the commits Kennel made: Entry 'a.txt' not uptodate. Cannot merge. They are \
             still in ~/api."
        );
    }

    // "Remove…" on a lane that never started: only that lane starts ticked.
    #[test]
    fn remove_on_one_lane_ticks_only_that_lane() {
        let empty = Tidy {
            gone: false,
            uncommitted: 0,
            commits: 0,
        };
        assert!(starts_ticked(&empty, false, 1, None));
        assert!(starts_ticked(&empty, false, 1, Some(1)));
        assert!(!starts_ticked(&empty, false, 2, Some(1)));
        assert!(!starts_ticked(&empty, true, 1, Some(1)));
    }

    #[test]
    fn the_tidy_question_says_why_a_lane_stays() {
        let tidy = |uncommitted, commits| Tidy {
            gone: false,
            uncommitted,
            commits,
        };
        assert_eq!(tidy_words(Some(&tidy(0, 0)), false), "no changes left");
        assert_eq!(
            tidy_words(Some(&tidy(3, 0)), false),
            "3 uncommitted changes, kept"
        );
        assert_eq!(
            tidy_words(Some(&tidy(0, 2)), false),
            "its branch stays, it has commits"
        );
        assert_eq!(
            tidy_words(Some(&tidy(0, 0)), true),
            "no changes left; still running, removing it stops it"
        );
        assert_eq!(tidy_words(None, false), "reading…");
        // A lane with work in it can never be ticked.
        let row = TidyRow {
            lane: 0,
            check: Some(tidy(1, 0)),
            ticked: false,
            running: false,
        };
        assert!(!row.tickable());
    }

    #[test]
    fn a_race_starts_with_two_lanes_of_what_is_installed() {
        let form = RaceForm::new(Provider::Claude, &[], false);
        assert_eq!(
            form.lanes,
            [Choice::own(Provider::Claude), Choice::own(Provider::Codex)]
        );
        let missing = [Program::Builtin(Provider::Codex)];
        let form = RaceForm::new(Provider::Shell, &missing, true);
        assert_eq!(
            form.lanes,
            [Choice::own(Provider::Claude), Choice::own(Provider::Claude)]
        );
        assert!(form.side && form.was_worktree);
    }
}
