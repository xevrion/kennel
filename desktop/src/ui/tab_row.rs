use std::f32::consts::FRAC_PI_2;

use gpui_kit::assets::IconNamed;
use gpui_kit::component::IconName;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use kennel::git::Head;
use kennel::text::{fit, short_path};

use super::controls::{TOOLTIP_DELAY, accent_bar, bare_input, icon, tooltip};
use super::marks::{self, Shape};
use super::menu::Menu;
use super::sidebar::{
    DragFolder, DragTab, Dragged, Drop, FOLDER_ROW, Ghost, LINE, LIST_LEFT, LIST_RIGHT, NEST, ROW,
    RowDrag,
};
use super::theme::{self, MONO, MONO_12, Tokens, UI_13};
use super::workspace::{Overlay, Workspace};
use crate::actions::OVERLAY;
use crate::app::Tab;
use crate::assets::GIT_BRANCH;
use crate::procs;

// Between a row's branch and its path. With the branch icon (11 px and a
// 4 px gap) it comes to about three mono characters, which split_line
// counts it as.
const BRANCH_GAP: f32 = 6.;
const BRANCH_EXTRA: usize = 3;
// Less path than this says nothing, so the branch gets the whole line.
const MIN_PATH: usize = 10;

// How a row's second line splits its room, in characters, between the
// branch and the path: the branch comes first and the path gives way to it,
// down to nothing on a narrow sidebar.
fn split_line(room: usize, branch: usize) -> (usize, usize) {
    if branch == 0 {
        return (0, room);
    }
    match room.checked_sub(branch + BRANCH_EXTRA) {
        Some(left) if left >= MIN_PATH => (branch, left),
        _ => (room.saturating_sub(BRANCH_EXTRA - 1).max(4), 0),
    }
}

#[derive(Clone, PartialEq, Eq)]
pub enum Renaming {
    Tab(u64),
    Folder(String),
}

// A tab's or folder's name turned into an input in place. Enter saves, esc
// cancels and clicking away saves too.
pub struct Rename {
    pub target: Renaming,
    pub input: Entity<InputState>,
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
        };
        let Some(name) = name else {
            return;
        };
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
            Renaming::Tab(id) => self.kennel.rename(*id, &text),
            Renaming::Folder(id) => self.kennel.rename_folder(id, &text),
        }
        self.save(cx);
        cx.notify();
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
            return div().flex_none().h(ROW).into_any_element();
        }
        let row = self.row_body(index, cx);
        let weak = cx.entity().downgrade();
        row.on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                if this
                    .rename
                    .as_ref()
                    .is_some_and(|r| r.target != Renaming::Tab(id))
                {
                    this.commit_rename(cx);
                }
                if let Some(index) = this.kennel.index_of(id) {
                    this.show(index, window, cx);
                }
                if e.click_count == 2 {
                    this.start_rename(Renaming::Tab(id), window, cx);
                }
            }),
        )
        .on_mouse_down(
            MouseButton::Middle,
            cx.listener(move |this, _, window, cx| this.ask_close(id, window, cx)),
        )
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                let menu = Menu::new(id, e.position);
                this.open_overlay(Overlay::Menu(menu), window, cx);
            }),
        )
        .on_drag(DragTab, move |_, offset, _, cx| {
            let _ = weak.update(cx, |this, _| {
                this.sidebar.drag = Some(RowDrag {
                    what: Dragged::Tab(id),
                    grab: offset.y,
                    y: None,
                });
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
        let Some(RowDrag {
            what,
            grab,
            y: Some(y),
        }) = &self.sidebar.drag
        else {
            return Vec::new();
        };
        let t = theme::tokens(cx).clone();
        let top = *y - *grab;
        let body = match what {
            Dragged::Tab(id) => match self.kennel.index_of(*id) {
                // The row keeps its own margin, so a folder's tab stays indented.
                Some(index) => self
                    .row_body(index, cx)
                    .left(LIST_LEFT)
                    .pl(px(11.))
                    .pr(px(9.)),
                None => return Vec::new(),
            },
            Dragged::Folder(id) => match self.kennel.folder_index(id) {
                Some(index) => self.folder_body(index, false, cx).left(LIST_LEFT),
                None => return Vec::new(),
            },
        };
        // The 1 px outline comes out of the padding, so the content stays
        // where it was in the list.
        let lifted = body
            .absolute()
            .right(LIST_RIGHT)
            .top(top)
            .bg(t.bg_elevated)
            .border_1()
            .border_color(t.border)
            .shadow(t.popover_shadow())
            .cursor_grabbing();
        let mut out = vec![lifted.into_any_element()];
        let line = match drop {
            Some(Drop::Tab { line, folder, .. }) => {
                Some((*line, if folder.is_some() { NEST } else { px(0.) }))
            }
            Some(Drop::Folder { line, .. }) => Some((*line, px(0.))),
            _ => None,
        };
        // Drawn over the lifted row, which often covers the slot's edge.
        if let Some((line_y, indent)) = line {
            out.push(
                div()
                    .absolute()
                    .left(LIST_LEFT + indent)
                    .right(LIST_RIGHT)
                    .top(line_y)
                    .h(LINE)
                    .rounded(px(1.))
                    .bg(t.accent)
                    .into_any_element(),
            );
        }
        out
    }

    fn row_body(&self, index: usize, cx: &mut Context<Workspace>) -> Stateful<Div> {
        let t = theme::tokens(cx).clone();
        let tab = &self.kennel.tabs[index];
        let id = tab.id;
        let active = index == self.kennel.active;
        let nested = tab.spec.folder.is_some();
        let indent = if nested { NEST } else { px(0.) };
        let group: SharedString = format!("row-{id}").into();
        // The active row is opaque: it is drawn over the rows it passes
        // while it glides to a new place.
        let (fill, hover) = if active {
            (
                Some(t.bg_chrome.blend(t.selected)),
                t.bg_chrome.blend(t.selected_hover),
            )
        } else {
            (None, t.hover)
        };
        // A running tab's memory sits at the end of its path line, and the
        // path gives way to it. Without it the line keeps clear of the close
        // button, as its right padding below does.
        let memory = self.memory(tab, cx).map(procs::size);
        let memory_room = memory
            .as_ref()
            .map_or(px(24.), |m| px(MONO_12) * m.len() as f32 + px(8.));
        // The list's side padding, the row's own and the path's indent.
        let row_room = self.sidebar.width - LIST_LEFT - indent - LIST_RIGHT - px(28. + 10.);
        let line_chars = ((row_room - memory_room) / px(MONO_12)).floor() as usize;
        let branch = self.branch(tab).map(Head::label);
        let branch_len = branch.map_or(0, |b| b.chars().count());
        let (branch_chars, path_chars) = split_line(line_chars, branch_len);
        let branch = branch.map(|name| {
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(4.))
                .child(icon(GIT_BRANCH, 11., t.text_muted))
                .child(fit(name, branch_chars))
        });
        let path = (path_chars > 0).then(|| {
            div().flex_1().min_w_0().overflow_hidden().child(short_path(
                &tab.spec.cwd,
                &self.kennel.home,
                path_chars.max(4),
            ))
        });
        let name_room = row_room - px(22.);
        let name = match self.renaming(&Renaming::Tab(id)) {
            Some(input) => rename_input(input, 13., &t),
            None => name_label(tab, active, name_room, &t),
        };
        let mark = marks::tab(&tab.spec, &self.kennel.agents, t.text_muted);
        let shape = Shape::of(tab);
        let close = div()
            .id(("row-close", id))
            .absolute()
            .right(px(7.))
            .top(px(6.))
            .flex()
            .items_center()
            .justify_center()
            .size(px(20.))
            .rounded(px(4.))
            .invisible()
            .group_hover(group.clone(), |s| s.visible())
            .hover(move |s| s.bg(hover))
            .tooltip(tooltip("close tab", Some("alt+w")))
            .tooltip_show_delay(TOOLTIP_DELAY)
            .child(icon(IconName::Close.path(), 12., t.text_secondary))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, _, window, cx| this.ask_close(id, window, cx)));
        div()
            .id(("row", id))
            .group(group.clone())
            .relative()
            .flex()
            .flex_col()
            .flex_none()
            .justify_center()
            .h(ROW)
            .ml(indent)
            .pl(px(12.))
            .pr(px(10.))
            .rounded(px(6.))
            .when_some(fill, |el, fill| el.bg(fill))
            .hover(move |s| s.bg(hover))
            .when(active, |el| el.child(accent_bar(48., &t)))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .h(px(18.))
                    .child(marks::status(shape, &t))
                    .child(name)
                    .child(mark.group_hover(group, |s| s.invisible())),
            )
            .child(
                div()
                    .flex()
                    .h(px(16.))
                    .pl(px(16.))
                    .pr(px(if memory.is_some() { 0. } else { 24. }))
                    .font_family(MONO)
                    .text_size(px(12.))
                    .line_height(px(16.))
                    .text_color(t.text_muted)
                    .whitespace_nowrap()
                    .child(
                        div()
                            .flex()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .gap(px(BRANCH_GAP))
                            .children(branch)
                            .children(path),
                    )
                    .children(memory.map(|m| div().flex_none().ml(px(8.)).child(m))),
            )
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
            return div().flex_none().h(FOLDER_ROW).into_any_element();
        }
        let weak = cx.entity().downgrade();
        let (click, right, drag) = (id.clone(), id.clone(), id);
        self.folder_body(index, highlight, cx)
            .on_click(cx.listener(move |this, e: &ClickEvent, window, cx| {
                let target = Renaming::Folder(click.clone());
                if this.rename.as_ref().is_some_and(|r| r.target == target) {
                    return;
                }
                this.commit_rename(cx);
                this.kennel.toggle_folder(&click);
                if e.click_count() == 2 {
                    this.start_rename(target, window, cx);
                }
                this.save(cx);
                cx.notify();
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                    let menu = Menu::folder(right.clone(), e.position);
                    this.open_overlay(Overlay::Menu(menu), window, cx);
                }),
            )
            .on_drag(DragFolder, move |_, offset, _, cx| {
                let id = drag.clone();
                let _ = weak.update(cx, |this, _| {
                    this.sidebar.drag = Some(RowDrag {
                        what: Dragged::Folder(id),
                        grab: offset.y,
                        y: None,
                    });
                });
                cx.new(|_| Ghost)
            })
            .into_any_element()
    }

    pub(super) fn folder_body(
        &self,
        index: usize,
        highlight: bool,
        cx: &mut Context<Workspace>,
    ) -> Stateful<Div> {
        let t = theme::tokens(cx).clone();
        let folder = &self.kennel.folders[index];
        let id = folder.id.clone();
        let tabs: Vec<&Tab> = self.kennel.in_folder(&folder.id).collect();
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
        let chevron = icon(IconName::ChevronRight.path(), 12., t.text_muted)
            .with_transformation(Transformation::rotate(radians(turn * FRAC_PI_2)));
        let folder_icon = if collapsed {
            IconName::Folder
        } else {
            IconName::FolderOpen
        };
        let name = match self.renaming(&Renaming::Folder(id.clone())) {
            Some(input) => rename_input(input, 13., &t),
            None => div()
                .flex_1()
                .min_w_0()
                .truncate()
                .font_weight(if unseen {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::MEDIUM
                })
                .text_color(if unseen {
                    t.text_primary
                } else {
                    t.text_secondary
                })
                .child(folder.name.clone())
                .into_any_element(),
        };
        // Opaque, so tabs unfolding from under the header stay hidden.
        let hover = t.bg_chrome.blend(t.hover);
        let add_hover = t.selected_hover;
        let add = div()
            .id(("folder-add", index))
            .absolute()
            .right(px(6.))
            .top(px(6.))
            .flex()
            .items_center()
            .justify_center()
            .size(px(20.))
            .rounded(px(4.))
            .invisible()
            .group_hover(group.clone(), |s| s.visible())
            .hover(move |s| s.bg(add_hover))
            .tooltip(tooltip("new tab in this folder", None))
            .tooltip_show_delay(TOOLTIP_DELAY)
            .child(icon(IconName::Plus.path(), 12., t.text_secondary))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, _, window, cx| {
                if this.overlay.is_none() {
                    this.open_new_tab_in(id.clone(), window, cx);
                }
            }));
        div()
            .id(("folder", index))
            .group(group.clone())
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.))
            .h(FOLDER_ROW)
            .pl(px(6.))
            .pr(px(8.))
            .rounded(px(6.))
            .cursor_pointer()
            .bg(t.bg_chrome)
            .hover(move |s| s.bg(hover))
            .when(highlight, |el| {
                el.bg(t.bg_chrome.blend(t.selected)).child(
                    div()
                        .absolute()
                        .inset_0()
                        .rounded(px(6.))
                        .border_1()
                        .border_color(t.accent),
                )
            })
            .child(chevron)
            .child(icon(folder_icon.path(), 14., t.text_muted))
            .child(name)
            .children(summary.map(|shape| marks::status(shape, &t)))
            .child(
                div()
                    .flex_none()
                    .min_w(px(14.))
                    .font_family(MONO)
                    .text_size(px(11.))
                    .text_color(t.text_muted)
                    // Every tab in it sleeps out of sight: the count says
                    // they are there, quieter.
                    .when(self.kennel.folder_asleep(&folder.id), |el| el.opacity(0.45))
                    .group_hover(group, |s| s.invisible())
                    .child(tabs.len().to_string()),
            )
            .child(add)
    }
}

// Waiting on you beats working, which beats starting.
fn summary(tabs: &[&Tab]) -> Option<Shape> {
    let shapes: Vec<Shape> = tabs.iter().map(|t| Shape::of(t)).collect();
    [Shape::Waiting, Shape::Working, Shape::Starting]
        .into_iter()
        .find(|s| shapes.contains(s))
}

// The full name shows in a tooltip, but only for names likely cut short.
fn name_label(tab: &Tab, active: bool, room: Pixels, t: &Tokens) -> AnyElement {
    let (weight, color) = if tab.unseen {
        (FontWeight::SEMIBOLD, t.text_primary)
    } else if active {
        (FontWeight::MEDIUM, t.text_primary)
    } else {
        (FontWeight(450.), t.text_secondary)
    };
    let name = tab.name();
    let clipped = px(UI_13) * name.chars().count() as f32 > room;
    div()
        .id(("row-name", tab.id))
        .flex_1()
        .min_w_0()
        .truncate()
        .font_weight(weight)
        .text_color(color)
        .when(clipped, |el| {
            el.tooltip(tooltip(name.clone(), None))
                .tooltip_show_delay(TOOLTIP_DELAY)
        })
        .child(name)
        .into_any_element()
}

fn rename_input(input: &Entity<InputState>, size: f32, t: &Tokens) -> AnyElement {
    div()
        .key_context(OVERLAY)
        .flex_1()
        .min_w_0()
        .h(px(20.))
        .px(px(3.))
        .ml(px(-4.))
        .rounded(px(4.))
        .bg(t.bg_pane)
        .border_1()
        .border_color(t.accent)
        .child(bare_input(input, size, 18.))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::split_line;

    #[test]
    fn the_path_gives_way_to_the_branch() {
        // No branch: all of it is path.
        assert_eq!(split_line(30, 0), (0, 30));
        // Room for both: the branch whole, the rest for the path.
        assert_eq!(split_line(30, 4), (4, 23));
        // Too little path left to read: the branch alone, cut if need be.
        assert_eq!(split_line(20, 10), (18, 0));
        assert_eq!(split_line(12, 30), (10, 0));
        assert_eq!(split_line(2, 30), (4, 0));
    }
}
