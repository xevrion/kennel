use std::f32::consts::FRAC_PI_2;
use std::path::Path;
use std::time::{Duration, Instant};

use gpui_kit::assets::IconNamed;
use gpui_kit::component::IconName;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use kennel::folders::AccountLabel;
use kennel::git::Head;
use kennel::paths::tilde;
use kennel::provider::Provider;
use kennel::text::{columns, fit, last_folder};

use super::controls::{
    Named, TOOLTIP_DELAY_STATUS, Tone, action_tooltip, badge, bare_input, field_shadow, icon,
    icon_button, keycap, tooltip, tooltip_delay, warn_pill,
};
use super::marks::{self, Shape};
use super::menu::Menu;
use super::pins::{PIN_MARK, pin_mark};
use super::selection::{self, Click};
use super::sidebar::{
    DragFolder, DragTab, Dragged, Drop, FOLDER_ROW, Ghost, LINE, LIST_LEFT, LIST_RIGHT, NEST,
    Press, ROW_X, RowDrag,
};
use super::style::px;
use super::style::{
    H_BADGE, ICON, ICON_SM, MEMORY_WORTH_SHOWING, R_SM, S2, S4, S6, S8, Type, TypeExt, small_width,
    stroke, text_width,
};
use super::theme::{self, Elevation, Tokens, UI_AVG};
use super::watch::{WATCH_MARK, watch_mark};
use super::workspace::{Overlay, Workspace};
use crate::actions::OVERLAY;
use crate::app::{Kennel, Status, Tab};
use crate::assets::{GIT_BRANCH, USER};
use crate::{platform, procs};

// A row's right padding, and how far its second line sits in: past the
// status slot and its gap, under the name.
pub(super) const PAD_RIGHT: f32 = 10.;
pub(super) const LINE_2: f32 = STATUS_SLOT + S8;
// The program mark before the name, and its gap, on a row that shows it:
// the second line, and a note being written there, move in past it too.
pub(super) const LEAD_MARK: f32 = ICON + S8;

pub(super) fn lead(tab: &Tab, kennel: &Kennel) -> f32 {
    MarkColumn::listed(kennel).lead(tab)
}
// The box a row's status glyph, a folder's chevron and the sleeping tabs'
// ring sit centered in, so every first mark lines up down the list.
pub(super) const STATUS_SLOT: f32 = 12.;

// Whether the tabs run more than one program, the only time a row's
// program mark tells them apart.
pub(super) fn mixes_programs(tabs: &[Tab]) -> bool {
    let Some(first) = tabs.first() else {
        return false;
    };
    !tabs.iter().all(|tab| program_of(tab) == program_of(first))
}

// What a tab runs, as its mark tells it: the program, and the agent of
// its own when it runs one.
fn program_of(tab: &Tab) -> (Provider, Option<&str>) {
    (tab.spec.provider, tab.spec.agent.as_deref())
}

// The program most of the tabs run, the one first in the list on a tie.
// Only the rows that run something else show their mark: one shell among
// thirty claude tabs reads at once when the claude rows stay quiet.
pub(super) fn usual_program(tabs: &[Tab]) -> Option<(Provider, Option<&str>)> {
    let mut counts: Vec<((Provider, Option<&str>), usize)> = Vec::new();
    for tab in tabs {
        let program = program_of(tab);
        match counts.iter_mut().find(|(p, _)| *p == program) {
            Some((_, n)) => *n += 1,
            None => counts.push((program, 1)),
        }
    }
    let most = counts.iter().map(|(_, n)| *n).max()?;
    counts.into_iter().find(|(_, n)| *n == most).map(|(p, _)| p)
}

// Where the rows' program marks go. Only the rows that run something
// other than most show one, so one shell among thirty claude tabs reads at
// once. Once more than a third of the rows show a mark, they are no longer
// exceptions: then every row keeps the mark's column, empty on the rows
// that run the usual program, so all the names start on one edge. The
// usual program is the one most of the window's tabs run, wherever they
// are, so a tab's mark stays as folders fold; the third counts only the
// rows the sidebar lists, which are what the edge is seen on.
pub(super) struct MarkColumn<'a> {
    usual: Option<(Provider, Option<&'a str>)>,
    every_row: bool,
}

impl<'a> MarkColumn<'a> {
    // Over the sidebar's rows: a tab in a folded folder, a hidden sleeping
    // one or another workspace's has none.
    pub(super) fn listed(kennel: &'a Kennel) -> MarkColumn<'a> {
        let tabs = &kennel.tabs;
        let listed = (0..tabs.len()).filter(|&i| !kennel.hidden(i));
        MarkColumn::of(tabs, listed.map(|i| &tabs[i]))
    }

    pub(super) fn of(tabs: &'a [Tab], listed: impl Iterator<Item = &'a Tab>) -> MarkColumn<'a> {
        let usual = usual_program(tabs).filter(|_| mixes_programs(tabs));
        let (mut rows, mut marked) = (0, 0);
        for tab in listed {
            rows += 1;
            marked += usize::from(usual.is_some_and(|usual| program_of(tab) != usual));
        }
        MarkColumn {
            usual,
            every_row: marked * 3 > rows,
        }
    }

    pub(super) fn shows(&self, tab: &Tab) -> bool {
        self.usual.is_some_and(|usual| program_of(tab) != usual)
    }

    // How far the row's name moves in past the column.
    pub(super) fn lead(&self, tab: &Tab) -> f32 {
        match self.every_row || self.shows(tab) {
            true => LEAD_MARK,
            false => 0.,
        }
    }
}

// The color of a word at a row's end: quiet, waiting on you (a limit
// stop), or lit for what kennel will do by itself (a resume it is armed
// for). Lit is the marker's color, so where the accent is the waiting
// orange it is the text's, and never reads as your move.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Ink {
    Muted,
    Warn,
    Lit,
}

impl Ink {
    fn color(self, muted: Hsla, t: &Tokens) -> Hsla {
        match self {
            Ink::Muted => muted,
            Ink::Warn => t.warn_text,
            Ink::Lit if t.marker == t.accent => t.accent_text,
            Ink::Lit => t.marker,
        }
    }
}

// A mark centered in the status slot.
pub(super) fn status_slot(mark: impl IntoElement) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(STATUS_SLOT))
        .child(mark)
}
// What a screen reader says after a row's name: its status as the glyph's
// tooltip says it, how long it has waited on you or worked once that is a
// minute, a finished turn you haven't looked at, and the words at the row's
// end that stop it ("waiting on you, 3 minutes"). `quiet` is a status the
// row shows no glyph for, which the done dot stands in for.
fn row_description(
    said: &str,
    timed: Option<Duration>,
    unseen: bool,
    quiet: bool,
    stops: &[&str],
) -> String {
    let mut parts = vec![match unseen && quiet {
        true => "Finished, not seen yet".to_string(),
        false => said.to_string(),
    }];
    parts.extend(
        timed
            .filter(|t| *t >= Duration::from_secs(60))
            .map(crate::attention::waited),
    );
    if unseen && !quiet {
        parts.push("not seen yet".into());
    }
    parts.extend(stops.iter().map(|s| s.to_string()));
    parts.join(", ")
}

// Branches too usual to be worth a place on the row.
const USUAL: [&str; 2] = ["main", "master"];
// The strip a row's actions sit in, 4 px in from its right edge: 24 px
// high and centered on the first line of a two-line row, the whole height
// of a one-line one. ACTIONS_W is the room the end of the first line keeps
// for them, so they swap in for what is there without covering the name.
const ACTIONS_TOP: f32 = 4.;
const ACTIONS_H: f32 = 24.;
const ACTIONS_RIGHT: f32 = S4;
const ACTIONS_W: f32 = 2. * 28. + ACTIONS_RIGHT - PAD_RIGHT;
// The rename field: a 24 px frame with 5 px inside it.
const RENAME_H: f32 = 24.;
const RENAME_X: f32 = 5.;

// Less of the second line than this says nothing: the account and the
// uncommitted count give way rather than leave it.
const MIN_LINE: f32 = 64.;
// The most of an account's name a row shows; the tooltip has all of it.
const ACCOUNT_CHARS: usize = 12;

// What the account mark on a row or in the pane header says on hover:
// which agent, which account, and where it keeps its sessions.
pub(super) fn account_tip(tab: &Tab, label: &AccountLabel, home: &Path) -> String {
    let agent = tab.spec.provider.name();
    let dir = tilde(&label.dir, home);
    format!("{agent} runs on the {} account, in {dir}", label.name)
}

// What a two-line row's second line says about where the tab works: its
// branch when that says something, else the folder its path ends in, and
// nothing when that folder only repeats the name of the sidebar folder the
// tab sits in.
#[derive(Debug, PartialEq, Eq)]
enum Where {
    Branch(String),
    Folder(String),
}

fn where_it_works(
    branch: Option<&str>,
    folder_branch: Option<&str>,
    folder: String,
    sidebar_folder: Option<&str>,
) -> Option<Where> {
    if let Some(branch) = branch {
        // The folder's usual branch would only repeat down its rows. Its
        // folder doesn't stand in: a row that names no branch is on main.
        return (Some(branch) != folder_branch).then(|| Where::Branch(branch.to_string()));
    }
    let repeats =
        sidebar_folder.is_some_and(|name| name.trim().to_lowercase() == folder.to_lowercase());
    (!repeats).then_some(Where::Folder(folder))
}

// The branch most of a folder's tabs show, the first in the list on a
// tie, while every one of them shows a branch. A tab on main, or on no
// branch, names none, so leaving the usual branch out beside it would make
// the two look alike: then every tab says its own. None unless at least
// two share it, since one tab's branch repeats nothing.
fn usual_branch<'a>(branches: impl Iterator<Item = Option<&'a str>>) -> Option<&'a str> {
    let mut counts: Vec<(&str, usize)> = Vec::new();
    for branch in branches {
        let branch = branch?;
        match counts.iter_mut().find(|(b, _)| *b == branch) {
            Some((_, n)) => *n += 1,
            None => counts.push((branch, 1)),
        }
    }
    let most = counts.iter().map(|(_, n)| *n).max().filter(|&n| n >= 2)?;
    counts.into_iter().find(|(_, n)| *n == most).map(|(b, _)| b)
}

#[derive(Clone, PartialEq, Eq)]
pub enum Renaming {
    Tab(u64),
    Folder(String),
    // A tab's note, edited the same way on the row's second line.
    Note(u64),
}

// A tab's or folder's name turned into an input in place. Enter saves, esc
// cancels and clicking away saves too.
pub struct Rename {
    pub target: Renaming,
    pub input: Entity<InputState>,
    // What the field started with.
    started: String,
    _blur: Subscription,
}

impl Workspace {
    pub(super) fn start_rename(
        &mut self,
        target: Renaming,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        self.commit_rename(cx);
        let name = match &target {
            Renaming::Tab(id) => self.kennel.by_id(*id).map(Tab::name),
            Renaming::Folder(id) => self.kennel.folder(id).map(|f| f.name.clone()),
            Renaming::Note(id) => self.note_text(*id),
        };
        let Some(name) = name else {
            return;
        };
        let started = name.clone();
        let input = cx.new(|cx| InputState::new(window, cx).default_value(name));
        input.update(cx, |input, cx| {
            input.focus(window, cx);
            input.select_all(window, cx);
        });
        let blur = cx.subscribe(&input, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Blur) {
                this.commit_rename(cx);
            }
        });
        self.rename = Some(Rename {
            target,
            input,
            started,
            _blur: blur,
        });
        cx.notify();
    }

    pub(super) fn commit_rename(&mut self, cx: &mut Context<Workspace>) {
        let Some(rename) = self.rename.take() else {
            return;
        };
        let text = rename.input.read(cx).value();
        match &rename.target {
            // Left as it started, the field renames nothing: a shell tab's
            // name may have been the command that ran then (Tab::running),
            // which has ended since.
            Renaming::Tab(_) if text.trim() == rename.started.trim() => {}
            Renaming::Tab(id) => self.kennel.rename(*id, &text),
            Renaming::Folder(id) => self.kennel.rename_folder(id, &text),
            Renaming::Note(id) => self.kennel.set_note(*id, &text),
        }
        self.save(cx);
        cx.notify();
    }

    // The branch a tab's row would name: main and master go without
    // saying, and a worktree always says which.
    fn shown_branch(&self, tab: &Tab) -> Option<&str> {
        self.branches.of(tab).and_then(|place| {
            let label = place.head.label();
            let usual = matches!(place.head, Head::Branch(_)) && USUAL.contains(&label);
            (place.worktree.is_some() || !usual).then_some(label)
        })
    }

    fn renaming(&self, target: &Renaming) -> Option<&Entity<InputState>> {
        self.rename
            .as_ref()
            .filter(|r| r.target == *target)
            .map(|r| &r.input)
    }

    pub(super) fn render_row(&self, index: usize, cx: &mut Context<Workspace>) -> AnyElement {
        let id = self.kennel.tabs[index].id;
        if self
            .sidebar
            .drag
            .as_ref()
            .is_some_and(|d| d.lifted(&Dragged::Tab(id)))
        {
            return div()
                .flex_none()
                .h(px(self.row_height()))
                .into_any_element();
        }
        let row = self.row_body(index, false, cx);
        let weak = cx.entity().downgrade();
        row.on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                this.sidebar.press = None;
                if this
                    .rename
                    .as_ref()
                    .is_some_and(|r| r.target != Renaming::Tab(id))
                {
                    this.commit_rename(cx);
                }
                let how = selection::click_of(e.modifiers, platform::SYSTEM);
                if how != Click::Plain {
                    this.select_row(id, how, window, cx);
                    return;
                }
                // A press on a selected row may start dragging them all, so
                // the selection only clears once it ends as a click.
                if !this.selection.contains(id) {
                    this.select_row(id, how, window, cx);
                }
                if let Some(index) = this.kennel.index_of(id) {
                    let open = this.kennel.tab().map(|t| t.id).filter(|&open| open != id);
                    this.sidebar.press = open.map(|before| Press {
                        row: id,
                        before,
                        back: false,
                    });
                    this.show(index, window, cx);
                }
                if e.click_count == 2 {
                    this.start_rename(Renaming::Tab(id), window, cx);
                }
            }),
        )
        .on_click(cx.listener(move |this, e: &ClickEvent, window, cx| {
            this.sidebar.press = None;
            let how = selection::click_of(e.modifiers(), platform::SYSTEM);
            if how == Click::Plain && this.selection.contains(id) {
                this.select_row(id, how, window, cx);
            }
        }))
        .on_mouse_down(
            MouseButton::Middle,
            cx.listener(move |this, _, window, cx| this.ask_close(id, window, cx)),
        )
        .on_hover(cx.listener(move |this, hovered: &bool, window, cx| {
            this.hover_glance(id, *hovered, window, cx)
        }))
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                // On a selected row the menu is for all of them.
                let menu = if this.selection.contains(id) {
                    Menu::tabs(this.selected_tabs(), e.position)
                } else {
                    Menu::new(id, e.position)
                };
                let menu = menu.pressed(e.button, e.position);
                this.open_overlay(Overlay::Menu(menu), window, cx);
            }),
        )
        .on_drag(DragTab, move |_, offset, _, cx| {
            let _ = weak.update(cx, |this, _| {
                let tabs = match this.selection.contains(id) {
                    true => this.selected_tabs(),
                    false => vec![id],
                };
                this.sidebar.drag = Some(RowDrag::tab(id, tabs, offset.y));
            });
            cx.new(|_| Ghost)
        })
        .into_any_element()
    }

    // The dragged row, lifted out of the list at the pointer's height, and the
    // line where it will land.
    pub(super) fn render_lifted(
        &self,
        drop: Option<&Drop>,
        cx: &mut Context<Workspace>,
    ) -> Vec<AnyElement> {
        let Some(drag) = &self.sidebar.drag else {
            return Vec::new();
        };
        let Some(y) = &drag.held() else {
            return Vec::new();
        };
        let RowDrag {
            what, tabs, grab, ..
        } = drag;
        let t = theme::tokens(cx).clone();
        let overlay = t.overlay;
        let top = *y - *grab;
        let into = matches!(drop, Some(Drop::IntoFolder(_)));
        let body = match what {
            // Under the folder it would drop into, which is drawn over it:
            // only the card's edges show, not bits of its lines.
            Dragged::Tab(_) if into => div()
                .id("lifted-into")
                .left(px(LIST_LEFT))
                .h(px(self.row_height()))
                .rounded(px(R_SM)),
            Dragged::Tab(id) => match self.kennel.index_of(*id) {
                // The row keeps its own margin, so a folder's tab stays indented.
                Some(index) => self
                    .row_body(index, true, cx)
                    .left(px(LIST_LEFT))
                    .pl(px(ROW_X))
                    .pr(px(PAD_RIGHT)),
                None => return Vec::new(),
            },
            Dragged::Folder(id) => match self.kennel.folder_index(id) {
                Some(index) => self
                    .folder_body(index, false, true, cx)
                    .left(px(LIST_LEFT))
                    .pl(px(ROW_X))
                    .pr(px(S6)),
                None => return Vec::new(),
            },
        };
        // Lifted onto a popover's surface. Its edge is a shadow, which
        // takes no room, so the content stays where it was in the list.
        let lifted = body
            .absolute()
            .right(px(LIST_RIGHT))
            .top(top)
            .bg(t.overlay)
            .shadow(t.shadow(Elevation::Popover))
            .hover(move |s| s.bg(overlay))
            // Several tabs move: how many sits on the card's corner.
            .when(tabs.len() > 1 && !into, |el| {
                el.child(
                    // Opaque, as it sits half over the card's edge.
                    badge(tabs.len().to_string(), Tone::Neutral, &t)
                        .bg(t.overlay.blend(t.fill_rest))
                        .text_color(t.text_primary)
                        .absolute()
                        .top(px(-S6))
                        .right(px(-S6)),
                )
            });
        let mut out = vec![lifted.into_any_element()];
        // Where the drop line glides to its gap (Motion::aim_line). Drawn
        // over the lifted row, which often covers the slot's edge.
        let line = match drop {
            Some(Drop::Tab { .. } | Drop::Folder { .. } | Drop::Pinned { .. }) => {
                self.motion.line()
            }
            _ => None,
        };
        if let Some((line_y, indent)) = line {
            out.push(
                div()
                    .absolute()
                    .left(px(LIST_LEFT + indent))
                    .right(px(LIST_RIGHT))
                    .top(px(line_y))
                    .h(px(LINE))
                    .rounded(px(1.))
                    .bg(t.marker)
                    .into_any_element(),
            );
        }
        out
    }

    // `lifted` is the copy that follows the pointer in a drag: it carries no
    // actions.
    fn row_body(&self, index: usize, lifted: bool, cx: &mut Context<Workspace>) -> Stateful<Div> {
        let t = theme::tokens(cx).clone();
        let tab = &self.kennel.tabs[index];
        let id = tab.id;
        let active = index == self.kennel.active;
        // Its pane while the workspace on screen is split and the pane is
        // drawn: the row is on screen, which its fill says. A pane left out
        // for room isn't; the "+2 hidden" chip says so. The pane header's
        // map says where.
        let place = (self.kennel.places() > 1)
            .then(|| self.kennel.place_of(index))
            .flatten()
            .filter(|_| self.kennel.drawn.contains(&id));
        let shape = Shape::of(tab);
        let asleep = shape == Shape::Sleeping;
        let depth = self.kennel.tab_depth(index);
        let indent = NEST * depth as f32;
        let group: SharedString = format!("row-{id}").into();
        let two_lines = self.prefs.two_line_rows;
        // The active row is lifted out of the list as controls::lift does,
        // and opaque: it is drawn over the rows it passes while it glides to
        // a new place. A tab waiting on you says so with its ring and its
        // pill alone: a wash over the whole row read as a second selection.
        // A picked row is tinted and edged in the accent; the open one keeps
        // its own lifted fill under the edge. The lifted copy is drawn as
        // the row it was.
        let picked = !lifted && self.selection.contains(id);
        // The pointer lights nothing on the sidebar's plane, as on a
        // native sidebar: only the row's actions come in.
        let fill = if active {
            t.bg_chrome.blend(t.selected)
        } else if picked {
            t.bg_chrome.blend(t.picked)
        } else if place.is_some() {
            // On screen in another pane: the hover's fill, quieter than the
            // row with the keys.
            t.bg_chrome.blend(t.hover)
        } else {
            t.bg_chrome
        };
        let (text, muted) = if asleep {
            (t.asleep_text, t.asleep_muted)
        } else {
            (t.text_primary, t.text_muted)
        };
        // A logo in one color is tinted a step above the muted text, asleep
        // or not, to carry the same weight as the logos in their own colors
        // beside it.
        let ink = t.text_secondary;
        // Memory says something only once it is a lot; then it sits at the
        // end of the second line, and where the tab works, or its note,
        // gives way to it.
        // A tab running away (runaway.rs) says so in the warning's text
        // color, in the memory figure's place when memory is why.
        let runaway = self.runaway_mark(tab);
        let memory = self
            .memory(tab, cx)
            .filter(|bytes| *bytes >= MEMORY_WORTH_SHOWING)
            .filter(|_| !runaway.as_ref().is_some_and(|(.., memory)| *memory))
            .map(procs::size);
        // Every word at a row's end is in the sans at 12 px (Caption), as
        // the timer is, so a limit stop, a port and a share read as one
        // family.
        let room_of = |m: &String| px(small_width(m) + S8);
        let memory_room = memory.as_ref().map_or(px(0.), |m| px(small_width(m) + S8));
        // A port its dev server listens on (ports.rs) comes first, since it
        // says what the tab is, like where it works.
        let port = self.port_mark(tab, cx);
        // "queued" or a limit stop (composer.rs) sits after it.
        let prompt = self.prompt_row_mark(tab);
        // Then its share of the 5-hour window once that is worth a look,
        // or that its brake stopped it (brake.rs).
        let share = self.share_row_mark(tab);
        let marks = [
            port.as_ref().map(|(m, _)| m),
            runaway.as_ref().map(|(m, ..)| m),
            prompt.as_ref().map(|(m, _)| m),
            share.as_ref().map(|(m, _)| m),
        ];
        // A stop that waits on you, a limit or a brake's, is a pill like the
        // waiting timer's, a little wider than its word.
        let prompt_stops = prompt.as_ref().is_some_and(|(_, ink)| *ink == Ink::Warn);
        let share_stops = share.as_ref().is_some_and(|(_, braked)| *braked);
        let pill = |stops: bool| px(if stops { 2. * S4 } else { 0. });
        let memory_room = memory_room
            + marks.into_iter().flatten().map(room_of).sum::<Pixels>()
            + pill(prompt_stops)
            + pill(share_stops);
        // What of those follows the name on a one-line row: the share
        // waits for the second line, but a brake's stop never does.
        let braked = share
            .as_ref()
            .filter(|(_, braked)| *braked)
            .map(|(m, _)| m.clone());
        let one_line_room = [
            runaway.as_ref().map(|(m, ..)| m),
            prompt.as_ref().map(|(m, _)| m),
            braked.as_ref(),
        ]
        .into_iter()
        .flatten()
        .map(room_of)
        .sum::<Pixels>()
            + pill(prompt_stops)
            + pill(braked.is_some());
        let runaway = runaway.map(|(mark, tip, _)| {
            div()
                .id(("row-runaway", id))
                .flex_none()
                .ml(px(S8))
                .text_color(t.warn_text)
                .tooltip(tooltip(tip, None))
                .tooltip_show_delay(tooltip_delay())
                .child(mark)
        });
        // While the list mixes programs, the rows that run something other
        // than most of them show its mark before the name, past the status
        // slot, and their name moves in past it.
        let column = MarkColumn::listed(&self.kennel);
        let lead = column.lead(tab);
        // The list's side padding, the row's own and the second line's indent.
        let row_room = px(self.sidebar.width
            - LIST_LEFT
            - indent
            - LIST_RIGHT
            - (ROW_X + PAD_RIGHT + LINE_2 + lead));
        // How long it has waited on you or worked, at the end of the first
        // line, or till when it is snoozed (snooze.rs).
        let (timer, timer_room) = self
            .row_snooze(tab, muted)
            .or_else(|| self.row_timer(tab, muted, &t))
            .map_or((None, px(0.)), |(timer, room)| (Some(timer), room));
        // What the agent left uncommitted (changes.rs), after the memory:
        // the count while the line keeps some room beside it, else a dot.
        // "Not counted" gets no dot, since nothing says the folder is dirty.
        let changes = self.changes.of(tab).and_then(|count| {
            let label = count.label()?;
            let free = row_room - memory_room - room_of(&label);
            let fits = two_lines && free >= px(MIN_LINE);
            if !fits && !count.dirty() {
                return None;
            }
            let room = match fits {
                true => room_of(&label),
                false => px(marks::DIRTY + S8),
            };
            let mark = div()
                .id(("row-changes", id))
                .flex()
                .flex_none()
                .items_center()
                .ml(px(S8))
                .tooltip(super::changes::tooltip(count.clone()))
                .tooltip_show_delay(tooltip_delay());
            let mark = match fits {
                true => mark.child(label),
                false => mark.child(marks::dirty(muted)),
            };
            Some((mark, room))
        });
        let (changes, changes_room) = changes.map_or((None, px(0.)), |(m, r)| (Some(m), r));
        let line_room = row_room - memory_room - changes_room;
        // The second line is in the sans, a step quieter than the name.
        let second = if asleep {
            t.asleep_muted
        } else {
            t.text_secondary
        };
        // A tab on another account than kennel's own says which first, so
        // two tabs in one project on two accounts read apart. It goes on a
        // sidebar too narrow to leave the rest of the line some room.
        let account = self.kennel.tab_account(tab).filter(|a| !a.own);
        let account_name = account
            .as_ref()
            .map(|a| fit(&a.name, columns(&a.name).min(ACCOUNT_CHARS)));
        let account_room = account_name.as_ref().map_or(px(0.), |name| {
            px(ICON_SM + S4 + text_width(name, UI_AVG) + S8)
        });
        let account = account.filter(|_| line_room - account_room >= px(MIN_LINE));
        let account = account.zip(account_name).map(|(label, name)| {
            // A click opens the account menu (ui/account_menu.rs), not the
            // row.
            div()
                .id(("row-account", id))
                .flex()
                .flex_none()
                .items_center()
                .gap(px(S4))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |this, e: &ClickEvent, window, cx| {
                    cx.stop_propagation();
                    this.open_account_menu(id, e.position(), window, cx);
                }))
                .tooltip(tooltip(account_tip(tab, &label, &self.kennel.home), None))
                .tooltip_show_delay(tooltip_delay())
                .child(icon(USER, ICON_SM, second))
                .child(name)
        });
        let branch = self.shown_branch(tab);
        // The branch most of the folder's tabs are on goes without saying
        // on each of them, as main does, while the second line has more to
        // say; it is never left blank for it. Only that line says a branch.
        let says_more = account.is_some()
            || port.is_some()
            || memory.is_some()
            || changes.is_some()
            || runaway.is_some()
            || prompt.is_some()
            || share.is_some();
        let in_folder = (tab.spec.folder.as_deref()).filter(|_| two_lines && says_more);
        let folder_branch = in_folder.and_then(|folder| {
            let tabs = self.kennel.tabs.iter();
            let in_folder = tabs.filter(|t| t.spec.folder.as_deref() == Some(folder));
            usual_branch(in_folder.map(|t| self.shown_branch(t)))
        });
        let sidebar_folder = (tab.spec.folder.as_deref())
            .and_then(|f| self.kennel.folder(f))
            .map(|f| f.name.as_str());
        let folder = last_folder(&tab.spec.cwd, &self.kennel.home);
        // The whole path, cut nowhere, is the tooltip's.
        let full = tilde(&tab.spec.cwd, &self.kennel.home);
        let place = where_it_works(branch, folder_branch, folder, sidebar_folder).map(|place| {
            let (text, mark, tip) = match place {
                Where::Branch(name) => {
                    let tip = format!("{name}, in {full}");
                    (name, Some(icon(GIT_BRANCH, ICON_SM, second)), tip)
                }
                Where::Folder(name) => (name, None, full),
            };
            div()
                .id(("row-place", id))
                .flex()
                .flex_1()
                .min_w_0()
                .items_center()
                .gap(px(S4))
                .children(mark)
                .child(div().min_w_0().truncate().child(text))
                .tooltip(tooltip(tip, None))
                .tooltip_show_delay(tooltip_delay())
        });
        // A note says more than where the tab works, so it takes its place,
        // and what the agent waits on you for, or was cut off doing, says
        // more than the note (turns.rs).
        let note = self
            .row_turn(tab, second)
            .or_else(|| self.row_note(tab, second));
        let note_field = (!lifted).then(|| self.row_note_field(tab, cx)).flatten();
        let place = if note.is_some() { None } else { place };
        let renaming = self.renaming(&Renaming::Tab(id));
        // While ctrl is held the row's number stands in for its mark and
        // its actions.
        let digit = (!lifted).then(|| self.peek_digit(index)).flatten();
        // The field gets the whole line; the actions would cover its end.
        let actions = (!lifted && renaming.is_none() && !self.sidebar.peek)
            .then(|| self.row_actions(tab, two_lines, group.clone(), &t, cx));
        // The end of the first line: the unseen pip, and on one line
        // the timer and what needs you soon (a tab running away, a queued
        // prompt or a limit stop, a dot for uncommitted changes); Settings ›
        // Tabs brings back the second line with the rest. It keeps the room
        // the actions take while you point at the row, the active one too,
        // so they swap in for it and the name is never covered.
        // A finished turn you haven't seen takes the status slot when the
        // status is a quiet one, and the end of the line otherwise.
        let unseen_lead = tab.unseen && !marks::worth_showing(shape);
        let unseen_end = tab.unseen && !unseen_lead;
        let mark_room = match digit.is_some() || unseen_end {
            true => px(ICON + S8),
            false => px(0.),
        };
        // The timer has the end of the first line on either kind of row,
        // so the pointer swaps the actions in for it.
        let trailing_room = match two_lines {
            true => mark_room + timer_room,
            false => mark_room + timer_room + changes_room + one_line_room,
        };
        let trailing_room = match actions {
            Some(_) => trailing_room.max(px(ACTIONS_W)),
            None => trailing_room,
        };
        let name_room = row_room - trailing_room;
        // The pin and the watch's eye, after the name, stay on every row.
        let pin = pin_mark(tab, muted);
        let eye = watch_mark(tab, muted);
        let name_room = match (&pin, &eye) {
            (Some(_), Some(_)) => name_room - px(PIN_MARK + WATCH_MARK + S4 + S8),
            (Some(_), None) => name_room - px(PIN_MARK + S8),
            (None, Some(_)) => name_room - px(WATCH_MARK + S8),
            (None, None) => name_room,
        };
        let marked = pin.is_some() || eye.is_some();
        // They follow the name and take the rest of the line.
        let name_marks = marked.then(|| {
            div()
                .flex()
                .flex_1()
                .items_center()
                .gap(px(S4))
                .children(pin)
                .children(eye)
        });
        let name = match renaming {
            Some(input) => rename_input(input, Type::Body, name_weight(tab), &t),
            None => name_label(tab, text, name_room, marked),
        };
        // Finished while you were elsewhere, with a status that shows: the
        // unseen pip at the end of the line.
        let mark = match digit {
            Some(n) => Some(keycap(&n.to_string(), &t)),
            None if unseen_end => Some(marks::unseen(&t)),
            None => None,
        };
        // The usual program's rows leave the column empty when every row
        // keeps it.
        let program = (lead > 0.).then(|| match column.shows(tab) {
            true => marks::tab(&tab.spec, &self.kennel.agents, ink, &t).into_any_element(),
            false => div().flex_none().w(px(ICON)).into_any_element(),
        });
        let now = Instant::now();
        let halo = self.fx.halo(id, now);
        // A bigger target than the glyph, without moving it: the padding
        // and the margin that takes it back sit on a box around the slot,
        // since the slot's own size already counts its padding.
        let glyph = div()
            .id(("row-status", id))
            .flex_none()
            .p(px(S4))
            .m(px(-S4))
            .child(status_slot(match shape {
                _ if unseen_lead => marks::unseen_glyph(&t).into_any_element(),
                shape if marks::worth_showing(shape) => marks::status_with(shape, halo, &t),
                _ => div().into_any_element(),
            }))
            .tooltip(tooltip(Shape::explain(tab), None))
            .tooltip_show_delay(TOOLTIP_DELAY_STATUS);
        // While another app is in front the marks that say where you are
        // go gray, as a native list's selection does; the fills stay.
        let picked_edge = if self.front {
            t.picked_edge
        } else {
            t.border_strong
        };
        // Drawn over the row, so the content stays where it is.
        let edge = picked.then(|| {
            div()
                .absolute()
                .inset_0()
                .rounded(px(R_SM))
                .border_1()
                .border_color(picked_edge)
        });
        // The ring on a row the switcher just jumped to.
        let located = self.fx.located(id, now).map(|alpha| {
            div()
                .absolute()
                .inset_0()
                .rounded(px(R_SM))
                .border(stroke(1.5))
                .border_color(t.marker.opacity(alpha))
        });
        // What follows the name, invisible while the actions show.
        let has_actions = actions.is_some();
        let gap = |el: Div| el.flex_none().ml(px(S8));
        let word =
            |text: String, color: Hsla| gap(div()).typ(Type::Caption).text_color(color).child(text);
        // Quiet words in Caption; a stop in the waiting timer's pill, so
        // every "your move" on a row is one kind of mark.
        let mark_word = |text: String, ink: Ink| match ink {
            Ink::Warn => gap(warn_pill(text, &t)),
            ink => word(text, ink.color(muted, &t)),
        };
        let (extras, line_2) = if two_lines {
            let line_2 = div()
                .flex()
                .items_center()
                .h(px(Type::Small.metrics().1))
                .pl(px(LINE_2 + lead))
                .typ(Type::Small)
                .text_color(second)
                .whitespace_nowrap()
                .child(
                    div()
                        .flex()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .items_center()
                        .gap(px(S8))
                        .children(account)
                        .children(place)
                        .children(note),
                )
                .children(port.map(|(_, mark)| mark.ml(px(S8)).typ(Type::Caption)))
                .children(memory.map(|m| gap(div()).typ(Type::Caption).child(m)))
                .children(changes.map(|m| m.typ(Type::Caption)))
                .children(runaway.map(|m| m.typ(Type::Caption)))
                .children(prompt.map(|(m, ink)| mark_word(m, ink)))
                .children(share.map(|(m, braked)| {
                    let ink = if braked { Ink::Warn } else { Ink::Muted };
                    mark_word(m, ink)
                }));
            let extras = div().flex().items_center().children(timer);
            (Some(extras), Some(line_2))
        } else {
            let extras = div()
                .flex()
                .items_center()
                .typ(Type::Caption)
                .text_color(muted)
                .whitespace_nowrap()
                .children(runaway)
                .children(prompt.map(|(m, ink)| mark_word(m, ink)))
                .children(braked.map(|m| mark_word(m, Ink::Warn)))
                .children(changes)
                .children(timer);
            (Some(extras), None)
        };
        let trailing = div()
            .flex()
            .flex_none()
            .items_center()
            .justify_end()
            .gap(px(S8))
            .when(has_actions, |el| {
                el.min_w(px(ACTIONS_W))
                    .group_hover(group.clone(), |s| s.invisible())
            })
            .children(extras)
            .children(mark);
        let height = self.row_height();
        let timed = super::attend::timed(tab).then(|| now.saturating_duration_since(tab.changed));
        let stops: Vec<&str> = [
            prompt_stops.then_some("stopped at its usage limit"),
            share_stops.then_some("stopped by its brake"),
        ]
        .into_iter()
        .flatten()
        .collect();
        let description = row_description(
            &Shape::explain(tab),
            timed,
            tab.unseen,
            shape == Shape::Running,
            &stops,
        );
        let row = div()
            .id(("row", id))
            // An item of the "Tabs" tree, under its folder, selected while
            // it is the open tab, named as the row shows it.
            .tree_item(active, depth + 1)
            .aria_label(tab.name())
            .aria_description(description)
            .group(group.clone())
            .relative()
            .flex()
            .flex_col()
            .flex_none()
            .justify_center()
            .gap(px(S2))
            .h(px(height))
            .ml(px(indent))
            .pl(px(ROW_X))
            .pr(px(PAD_RIGHT))
            .rounded(px(R_SM))
            .bg(fill)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(S8))
                    .h(px(Type::Body.metrics().1))
                    .child(glyph)
                    .children(program)
                    .child(name)
                    .children(name_marks)
                    .child(trailing),
            )
            .children(line_2)
            .children(actions)
            .children(note_field)
            .children(edge)
            .children(located);
        row.when(active, |el| el.shadow(t.shadow(Elevation::Inset)))
    }

    // Sleep or wake, and close, at the right of the row while you point at
    // it, the active one too, in the room the first line keeps for them.
    fn row_actions(
        &self,
        tab: &Tab,
        two_lines: bool,
        group: SharedString,
        t: &Tokens,
        cx: &mut Context<Workspace>,
    ) -> Div {
        let id = tab.id;
        // A row's own buttons are not tab stops, or tab would walk three
        // of them for every tab in the list: the keys that do the same act
        // on the open tab, and next-tab and the switcher get you to it.
        let toggle = if tab.awake() {
            Some(
                icon_button(("row-sleep", id), "icons/moon.svg", "Sleep", t)
                    .tab_stop(false)
                    .tooltip(action_tooltip("Sleep", "sleep-tab"))
                    .tooltip_show_delay(tooltip_delay())
                    .on_click(cx.listener(move |this, _, window, cx| this.sleep(id, window, cx))),
            )
        } else if matches!(tab.status, Status::Sleeping) {
            Some(
                icon_button(("row-wake", id), IconName::Play.path(), "Wake", t)
                    .tab_stop(false)
                    .tooltip(tooltip("Wake", None))
                    .tooltip_show_delay(tooltip_delay())
                    .on_click(cx.listener(move |this, _, window, cx| this.wake(id, window, cx))),
            )
        } else {
            None
        };
        let close = icon_button(("row-close", id), IconName::Close.path(), "Close tab", t)
            .tab_stop(false)
            .tooltip(action_tooltip("Close tab", "close-tab"))
            .tooltip_show_delay(tooltip_delay())
            .on_click(cx.listener(move |this, _, window, cx| this.ask_close(id, window, cx)));
        // On the first line only, so the end of the second line, with the
        // memory and the marks, always shows.
        div()
            .absolute()
            .right(px(ACTIONS_RIGHT))
            .when(two_lines, |el| el.top(px(ACTIONS_TOP)).h(px(ACTIONS_H)))
            .when(!two_lines, |el| el.top_0().bottom_0())
            .flex()
            .items_center()
            .invisible()
            .group_hover(group, |s| s.visible())
            .children(toggle)
            .child(close)
    }

    // A click folds the folder open or shut, a double click renames it (the
    // second click undoes the first one's fold).
    pub(super) fn render_folder(
        &self,
        index: usize,
        highlight: bool,
        cx: &mut Context<Workspace>,
    ) -> AnyElement {
        let id = self.kennel.folders[index].id.clone();
        if self
            .sidebar
            .drag
            .as_ref()
            .is_some_and(|d| d.lifted(&Dragged::Folder(id.clone())))
        {
            return div().flex_none().h(px(FOLDER_ROW)).into_any_element();
        }
        let weak = cx.entity().downgrade();
        let (click, right, drag) = (id.clone(), id.clone(), id);
        self.folder_body(index, highlight, false, cx)
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                let target = Renaming::Folder(click.clone());
                if this.rename.as_ref().is_some_and(|r| r.target == target) {
                    return;
                }
                // Every click folds or unfolds, however fast they come:
                // opening and closing a folder quickly is two clicks, not
                // a rename. A folder is renamed from its menu.
                this.commit_rename(cx);
                this.kennel.toggle_folder(&click);
                this.save(cx);
                cx.notify();
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                    let menu =
                        Menu::folder(right.clone(), e.position).pressed(e.button, e.position);
                    this.open_overlay(Overlay::Menu(menu), window, cx);
                }),
            )
            .on_drag(DragFolder, move |_, offset, _, cx| {
                let id = drag.clone();
                let _ = weak.update(cx, |this, _| {
                    this.sidebar.drag = Some(RowDrag::folder(id, offset.y));
                });
                cx.new(|_| Ghost)
            })
            .into_any_element()
    }

    // `lifted` as for a tab's row: the copy in a drag has no add button.
    pub(super) fn folder_body(
        &self,
        index: usize,
        highlight: bool,
        lifted: bool,
        cx: &mut Context<Workspace>,
    ) -> Stateful<Div> {
        let t = theme::tokens(cx).clone();
        let folder = &self.kennel.folders[index];
        let id = folder.id.clone();
        // The tabs of the folders inside it count too: folded, it stands
        // for all of them.
        let tabs: Vec<&Tab> = self.kennel.in_tree(&folder.id).collect();
        let depth = self.kennel.depth(index);
        let indent = NEST * depth as f32;
        let collapsed = folder.collapsed;
        // A folded folder still says what its tabs are up to, most urgent first.
        let summary = collapsed.then(|| summary(&tabs)).flatten();
        let unseen = collapsed && tabs.iter().any(|t| t.unseen);
        let group: SharedString = format!("folder-{id}").into();
        // One chevron that turns, a quarter turn from shut to open.
        let turn = self
            .motion
            .chevron(&id)
            .unwrap_or(if collapsed { 0. } else { 1. });
        // The chevron sits in the glyph box, so it lines up with the status
        // glyphs of the rows under it.
        let chevron = status_slot(
            icon(IconName::ChevronRight.path(), ICON_SM, t.text_muted)
                .with_transformation(Transformation::rotate(radians(turn * FRAC_PI_2))),
        );
        let weight = if unseen {
            FontWeight::SEMIBOLD
        } else {
            FontWeight::MEDIUM
        };
        // A race folder says how far its lanes are, as "2 of 3 done".
        let race = self.kennel.race_tally(&folder.id).filter(|_| !highlight);
        // The full name shows in a tooltip when it is likely cut short; not
        // on the copy a drag lifts, nor while something is dragged over.
        let room = folder_name_room(
            self.sidebar.width,
            indent,
            &tabs.len().to_string(),
            summary.is_some_and(marks::worth_showing),
            race.as_deref(),
        );
        let clipped = !lifted && !highlight && name_clipped(&folder.name, UI_AVG, px(room));
        let name = match self.renaming(&Renaming::Folder(id.clone())) {
            Some(input) => rename_input(input, Type::Heading, weight, &t),
            None => div()
                .id(("folder-name", index))
                .flex_1()
                .min_w_0()
                .truncate()
                .when(clipped, |el| {
                    el.tooltip(tooltip(folder.name.clone(), None))
                        .tooltip_show_delay(tooltip_delay())
                })
                .typ(Type::Heading)
                .font_weight(weight)
                // The header leads its tabs, so its name is as bright as
                // theirs; a folder of sleeping tabs goes quiet with them.
                .text_color(if self.kennel.folder_asleep(&folder.id) && !unseen {
                    t.text_secondary
                } else {
                    t.text_primary
                })
                .child(folder.name.clone())
                .into_any_element(),
        };
        // The folded folder's glyph pulses like the tab it stands for.
        let now = Instant::now();
        let halo = (summary == Some(Shape::Waiting))
            .then(|| {
                tabs.iter()
                    .filter_map(|tab| self.fx.halo(tab.id, now))
                    .reduce(f32::max)
            })
            .flatten();
        // Opaque, so tabs unfolding from under the header stay hidden. The
        // pointer lights nothing, as on the tabs' rows: the add button
        // comes in instead of the count. A drop target is tinted as picked
        // rows are, never in the waiting color's orange.
        let fill = if highlight {
            t.bg_chrome.blend(t.picked)
        } else {
            t.bg_chrome
        };
        // Inset like the rows' actions, so it lines up with their close.
        // Not while a tab is dragged in: the count has news then.
        // Drawn only under the pointer, so never a tab stop.
        let add = icon_button(
            ("folder-add", index),
            IconName::Plus.path(),
            "New tab here",
            &t,
        )
        .tab_stop(false)
        .absolute()
        .top_0()
        .right(px(S2))
        .invisible()
        .when(!highlight, |el| {
            el.group_hover(group.clone(), |s| s.visible())
        })
        .tooltip(tooltip("New tab in this folder", None))
        .tooltip_show_delay(tooltip_delay())
        .on_click(cx.listener(move |this, _, window, cx| {
            if this.overlay.is_none() {
                this.open_new_tab_in(id.clone(), window, cx);
            }
        }));
        // Tabs or a folder dragged over the header: the count it would have
        // with them dropped in, on a quiet badge.
        let count = if highlight {
            let joining = match &self.sidebar.drag {
                Some(RowDrag {
                    what: Dragged::Tab(_),
                    tabs: dragged,
                    ..
                }) => dragged
                    .iter()
                    .filter_map(|&id| self.kennel.by_id(id))
                    .filter(|tab| !tabs.iter().any(|t| t.id == tab.id))
                    .count(),
                Some(RowDrag {
                    what: Dragged::Folder(dragged),
                    ..
                }) => self
                    .kennel
                    .in_tree(dragged)
                    .filter(|tab| !tabs.iter().any(|t| t.id == tab.id))
                    .count(),
                None => 0,
            };
            badge((tabs.len() + joining).to_string(), Tone::Neutral, &t)
        } else {
            // A plain figure after the name, quiet text rather than a pill:
            // the name leads. Every tab in it asleep makes it quieter still.
            div()
                .flex()
                .flex_none()
                .items_center()
                .h(px(H_BADGE))
                .px(px(S4))
                .typ(Type::Caption)
                .text_color(if self.kennel.folder_asleep(&folder.id) {
                    t.asleep_muted
                } else {
                    t.text_muted
                })
                .child(tabs.len().to_string())
                .when(!lifted, |el| {
                    el.group_hover(group.clone(), |s| s.invisible())
                })
        };
        // An item of the "Tabs" tree too, holding its tabs, read as folded
        // or open, with how many tabs it holds and, folded, what they are
        // up to.
        let tabs_said = match tabs.len() {
            1 => "1 tab".to_string(),
            n => format!("{n} tabs"),
        };
        let said = match summary.filter(|shape| marks::worth_showing(*shape)) {
            Some(shape) => format!("{tabs_said}, {}", shape.label().to_lowercase()),
            None => tabs_said,
        };
        div()
            .id(("folder", index))
            .tree_item(false, depth + 1)
            .aria_expanded(!collapsed)
            .aria_label(format!("{} folder", folder.name))
            .aria_description(said)
            .group(group)
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(S8))
            .h(px(FOLDER_ROW))
            .ml(px(indent))
            .pl(px(ROW_X))
            .pr(px(S6))
            .rounded(px(R_SM))
            .bg(fill)
            .child(chevron)
            .child(name)
            .children(
                summary
                    .filter(|shape| marks::worth_showing(*shape))
                    .map(|shape| marks::status_with(shape, halo, &t)),
            )
            .children(race.map(|tally| {
                div()
                    .flex_none()
                    .typ(Type::Small)
                    .text_color(t.text_muted)
                    .child(tally)
            }))
            .child(count)
            .when(!lifted, |el| el.child(add))
    }
}

// Waiting on you beats working (or starting), which beats a tab that
// exited, which beats one just running.
fn summary(tabs: &[&Tab]) -> Option<Shape> {
    let shapes: Vec<Shape> = tabs.iter().map(|t| Shape::of(t)).collect();
    [
        Shape::Waiting,
        Shape::Working,
        Shape::Starting,
        Shape::Exited,
        Shape::Running,
    ]
    .into_iter()
    .find(|s| shapes.contains(s))
}

// Only news changes the weight: a turn you haven't seen is semibold. The
// open row says so with its fill and bar, so its name keeps its width and
// doesn't shift when you move to it.
pub(super) fn name_weight(tab: &Tab) -> FontWeight {
    if tab.unseen {
        FontWeight::MEDIUM
    } else {
        FontWeight::NORMAL
    }
}

// Whether a name likely draws wider than `room`, so its row offers the
// full name in a tooltip: CJK and emoji count twice (text_width).
fn name_clipped(name: &str, avg: f32, room: Pixels) -> bool {
    px(text_width(name, avg)) > room
}

// The room a folder header leaves its name, in design px: the list's and
// the header's padding, its nesting, the chevron, the count badge and,
// when they show, the folded status mark and a race's tally.
fn folder_name_room(
    sidebar: f32,
    indent: f32,
    count: &str,
    summary: bool,
    race: Option<&str>,
) -> f32 {
    let badge = small_width(count) + 2. * S4;
    let summary = if summary { marks::GLYPH + S8 } else { 0. };
    let race = race.map_or(0., |tally| text_width(tally, UI_AVG) + S8);
    sidebar
        - LIST_LEFT
        - LIST_RIGHT
        - indent
        - (ROW_X + S6)
        - (marks::GLYPH + S8)
        - (badge + S8)
        - summary
        - race
}

// The full name shows in a tooltip, but only for names likely cut short.
fn name_label(tab: &Tab, color: Hsla, room: Pixels, marked: bool) -> AnyElement {
    let weight = name_weight(tab);
    let name = tab.name();
    let clipped = name_clipped(&name, UI_AVG, room);
    div()
        .id(("row-name", tab.id))
        // A pinned or watched tab's marks follow the name and take the rest.
        .when(!marked, |el| el.flex_1())
        .min_w_0()
        .truncate()
        .typ(Type::Body)
        .font_weight(weight)
        .text_color(color)
        .when(clipped, |el| {
            el.tooltip(tooltip(name.clone(), None))
                .tooltip_show_delay(tooltip_delay())
        })
        .child(name)
        .into_any_element()
}

// The field a name turns into, drawn around it: its text stays exactly
// where the name was, in the name's own type and weight, and the 24 px
// frame spills over the line.
pub(super) fn rename_input(
    input: &Entity<InputState>,
    ty: Type,
    weight: FontWeight,
    t: &Tokens,
) -> AnyElement {
    let (_, line, _) = ty.metrics();
    div()
        .key_context(OVERLAY)
        .flex()
        .items_center()
        .flex_1()
        .min_w_0()
        .h(px(RENAME_H))
        .px(px(RENAME_X))
        .ml(px(-(RENAME_X + 1.)))
        .rounded(px(R_SM))
        .bg(t.field)
        .border_1()
        .border_color(transparent_black())
        .shadow(field_shadow(true, t))
        .font_weight(weight)
        .child(bare_input(input, "Name", ty, line))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::{
        ACCOUNT_CHARS, LEAD_MARK, MarkColumn, UI_AVG, Where, folder_name_room, mixes_programs,
        name_clipped, row_description, usual_branch, usual_program, where_it_works,
    };
    use crate::app::Tab;
    use kennel::provider::Provider;
    use std::time::Duration;

    fn tab(id: u64, provider: Provider, agent: Option<&str>) -> Tab {
        let spec = kennel::state::TabSpec {
            chosen_account: None,
            name: Some(format!("tab {id}")),
            cwd: "/tmp".into(),
            provider,
            session: None,
            folder: None,
            above: None,
            agent: agent.map(str::to_string),
            note: None,
            pinned: false,
            screen: None,
            brake: None,
            forked_from: None,
            not_run: None,
            workspace: None,
            pane: None,
            account: None,
        };
        Tab::new(id, spec)
    }

    // A screen reader hears what the row's glyph, timer and end say.
    #[test]
    fn a_row_says_its_status_and_timer_in_words() {
        let min = |m: u64| Some(Duration::from_secs(60 * m));
        assert_eq!(
            row_description("Waiting on you", min(3), false, false, &[]),
            "Waiting on you, 3 minutes"
        );
        // Under a minute the timer says nothing yet.
        assert_eq!(
            row_description("Working", Some(Duration::from_secs(20)), false, false, &[]),
            "Working"
        );
        assert_eq!(
            row_description("Running", None, true, true, &[]),
            "Finished, not seen yet"
        );
        assert_eq!(
            row_description("Asleep", None, true, false, &[]),
            "Asleep, not seen yet"
        );
        assert_eq!(
            row_description(
                "Running",
                None,
                false,
                true,
                &["stopped at its usage limit"]
            ),
            "Running, stopped at its usage limit"
        );
    }

    // A row's program mark shows only while the tabs run more than one.
    #[test]
    fn the_program_mark_shows_only_on_a_mixed_list() {
        assert!(!mixes_programs(&[]));
        let claude = [
            tab(1, Provider::Claude, None),
            tab(2, Provider::Claude, None),
        ];
        assert!(!mixes_programs(&claude));
        let mixed = [
            tab(1, Provider::Claude, None),
            tab(2, Provider::Codex, None),
        ];
        assert!(mixes_programs(&mixed));
        let agent = [
            tab(1, Provider::Claude, None),
            tab(2, Provider::Claude, Some("mine")),
        ];
        assert!(mixes_programs(&agent));
    }

    // Only the rows that run something other than most of the list show
    // their mark; on a tie, the program first in the list is the usual one.
    #[test]
    fn only_the_rows_that_differ_show_their_program() {
        let list = [
            tab(1, Provider::Claude, None),
            tab(2, Provider::Shell, None),
            tab(3, Provider::Claude, None),
            tab(4, Provider::Shell, Some("mine")),
        ];
        assert_eq!(usual_program(&list), Some((Provider::Claude, None)));
        let shown: Vec<bool> = list
            .iter()
            .map(|t| MarkColumn::of(&list, list.iter()).shows(t))
            .collect();
        assert_eq!(shown, [false, true, false, true]);
        let tie = [
            tab(1, Provider::Codex, None),
            tab(2, Provider::Claude, None),
        ];
        assert_eq!(usual_program(&tie), Some((Provider::Codex, None)));
        assert!(MarkColumn::of(&tie, tie.iter()).shows(&tie[1]));
        let one = [tab(1, Provider::Claude, None)];
        assert!(!MarkColumn::of(&one, one.iter()).shows(&one[0]));
        assert_eq!(usual_program(&[]), None);
    }

    // One shell among many claude tabs keeps the claude names on the edge
    // they always had. Past a third of the rows with a mark, every row
    // keeps the mark's column, so the names start on one edge.
    #[test]
    fn names_share_one_edge_once_marks_are_common() {
        let mut few: Vec<Tab> = (0..9).map(|i| tab(i, Provider::Claude, None)).collect();
        few.push(tab(9, Provider::Shell, None));
        let column = MarkColumn::of(&few, few.iter());
        assert_eq!(column.lead(&few[0]), 0.);
        assert_eq!(column.lead(&few[9]), LEAD_MARK);
        // 5 of 15 is a third, still the exception.
        let mut third: Vec<Tab> = (0..10).map(|i| tab(i, Provider::Claude, None)).collect();
        third.extend((10..15).map(|i| tab(i, Provider::Shell, None)));
        assert_eq!(MarkColumn::of(&third, third.iter()).lead(&third[0]), 0.);
        // 6 of 15 is past it: the claude rows keep the empty column.
        third.push(tab(15, Provider::Codex, None));
        third.remove(0);
        let column = MarkColumn::of(&third, third.iter());
        assert!(third.iter().all(|t| column.lead(t) == LEAD_MARK));
        assert!(!column.shows(&third[0]));
        assert!(column.shows(&third[14]));
        // Only the rows listed count toward the third: with the shells
        // folded away, the claude rows keep their edge, and a shell still
        // shows its mark when it is listed again.
        let listed = third.iter().filter(|t| t.spec.provider == Provider::Claude);
        let column = MarkColumn::of(&third, listed);
        assert_eq!(column.lead(&third[0]), 0.);
        assert!(column.shows(&third[14]));
        // A list of one program has no column at all.
        let same: Vec<Tab> = (0..4).map(|i| tab(i, Provider::Codex, None)).collect();
        let column = MarkColumn::of(&same, same.iter());
        assert!(
            same.iter()
                .all(|t| column.lead(t) == 0. && !column.shows(t))
        );
    }

    // The branch most of a folder's tabs share goes without saying on
    // their rows while every tab shows a branch; a tab on another branch
    // still says it.
    #[test]
    fn a_folders_usual_branch_is_left_out() {
        let three = [Some("fix/webhooks"), Some("fix/webhooks"), Some("v3")];
        assert_eq!(usual_branch(three.into_iter()), Some("fix/webhooks"));
        assert_eq!(usual_branch([Some("a"), Some("b")].into_iter()), None);
        assert_eq!(usual_branch([Some("a"), None].into_iter()), None);
        // Beside a tab on main, which names no branch, every branch stays,
        // or the tabs on "a" would look like the ones on main.
        let main = [Some("a"), Some("a"), Some("a"), None, None];
        assert_eq!(usual_branch(main.into_iter()), None);
        let tie = [None, Some("a"), None, Some("a")];
        assert_eq!(usual_branch(tie.into_iter()), None);
        assert_eq!(
            usual_branch([Some("b"), Some("a"), Some("a"), Some("b")].into_iter()),
            Some("b")
        );
        // Nor does its folder stand in, which would read as main.
        let folder = || "billing-service".to_string();
        let usual = Some("fix/webhooks");
        assert_eq!(
            where_it_works(Some("fix/webhooks"), usual, folder(), Some("billing")),
            None
        );
        assert_eq!(
            where_it_works(Some("v3"), usual, folder(), Some("billing")),
            Some(Where::Branch("v3".into()))
        );
    }

    // A nested folder in a narrow sidebar, with a race's tally, leaves its
    // name little room: two long names that differ only at the end offer
    // their full names.
    #[test]
    fn a_folder_name_cut_short_offers_its_full_name() {
        let wide = folder_name_room(420., 0., "3", false, None);
        let narrow = folder_name_room(200., 12., "12", true, Some("2 of 3 done"));
        assert!(narrow < wide);
        let name = "client-acme-backend-v2";
        assert!(!name_clipped(name, UI_AVG, px(wide)));
        assert!(name_clipped(name, UI_AVG, px(narrow)));
    }
    use crate::ui::style::px;
    use kennel::text::{columns, fit};

    // The row's budget for an account is in the columns fit cuts in: a 6
    // character Japanese account takes 12 and comes back whole.
    #[test]
    fn a_cjk_account_is_budgeted_in_columns() {
        let name = "日本語のタブ";
        let budget = columns(name).min(ACCOUNT_CHARS);
        assert_eq!(budget, 12);
        assert_eq!(fit(name, budget), name);
    }

    // A row 100 px wide holds about 15 latin letters at 12 px but only 7
    // CJK ones, drawn twice as wide: an 8 character Japanese name is cut
    // short there and offers its full name, as a 13 letter one doesn't.
    #[test]
    fn a_cjk_or_emoji_name_cut_short_offers_its_full_name() {
        let room = px(100.);
        assert!(!name_clipped("api-refactors", UI_AVG, room));
        assert!(name_clipped("api-refactors-two", UI_AVG, room));
        assert!(name_clipped("日本語のタブ名前", UI_AVG, room));
        assert!(!name_clipped("日本語のタブ", UI_AVG, room));
        assert!(name_clipped("🚀🚀🚀🚀🚀🚀🚀🚀", UI_AVG, room));
    }

    // The second line names the branch when it says something, else the
    // folder the tab works in, and nothing when that is only the name of
    // the sidebar folder the tab sits in.
    #[test]
    fn the_second_line_says_where_the_tab_works_once() {
        let folder = || "kennel".to_string();
        assert_eq!(
            where_it_works(Some("fix-resume"), None, folder(), Some("kennel")),
            Some(Where::Branch("fix-resume".into()))
        );
        assert_eq!(where_it_works(None, None, folder(), Some("Kennel ")), None);
        assert_eq!(
            where_it_works(None, None, folder(), Some("client: acme")),
            Some(Where::Folder("kennel".into()))
        );
        assert_eq!(
            where_it_works(None, None, folder(), None),
            Some(Where::Folder("kennel".into()))
        );
    }
}
