// Split view: up to four tabs of the workspace on screen at once, in the
// fixed grid kennel::spaces lays out. The focused pane is drawn by
// render_pane exactly as the one pane always was, so everything that acts
// on "the tab you are on" acts on it; the others are drawn here with the
// same header, quieter, over their own terminal or a short card.
//
// A layout change resizes each terminal once, to its final size: what
// moves is drawn over them (the focus ring), never the terminals frame by
// frame, since every size is a redraw for the program inside.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use kennel::spaces::{self, Column, Line, MAX_PANES, Rect, Side};

use super::controls::{Kind, Size, button_sized};
use super::fx;
use super::marks::{self, Shape};
use super::sidebar::Ghost;
use super::style::px;
use super::style::{ICON_SM, S2, S6, S8, S24, Type, TypeExt, design, hairline, stroke};
use super::switcher::Switcher;
use super::theme::{self, Tokens};
use super::workspace::{Overlay, SidebarMode, Workspace};
use crate::actions::{
    ClosePane, FocusPaneDown, FocusPaneLeft, FocusPaneRight, FocusPaneUp, SplitPane, ZoomPane,
};
use crate::app::{Kennel, Status};
use crate::terminal::TerminalView;

// A pane needs room to be useful: its header and about eight rows. Below
// that the pane area shows less (spaces::fitted), as the sidebar hides
// itself in a narrow window.
const MIN_W: f32 = 360.;
const MIN_H: f32 = 200.;
// A divider's hit area, centred on its hairline.
const GRAB: f32 = 6.;
// The map of the layout in headers and rows: a small screen, wider than
// tall.
const MAP_W: f32 = ICON_SM + S2;
const MAP_H: f32 = ICON_SM - S2;
// What the map takes in a header, with its gap.
pub const MAP_ROOM: f32 = MAP_W + S8;

// Where one pane sits: its size, which window edges it touches, and
// whether the pane area shows fewer panes than the layout has.
#[derive(Clone, Copy, Debug)]
pub struct Frame {
    pub w: Pixels,
    pub h: Pixels,
    pub left: bool,
    pub right: bool,
    pub top: bool,
    pub hiding: bool,
}

#[derive(Default)]
pub struct Panes {
    // The focused pane's frame while there is more than one pane.
    pub frame: Option<Frame>,
    // A divider is held; the layout is saved once it is let go.
    resizing: bool,
    // The pane area as last laid out, for the dividers.
    area: Rc<Cell<Option<Bounds<Pixels>>>>,
    // Where each pane's close button was drawn, by its tab: a press there
    // leaves the keys where they are (render_side_pane).
    pub(super) closes: Rc<RefCell<HashMap<u64, Bounds<Pixels>>>>,
}

// What a divider's drag carries: the line it moves.
#[derive(Clone, Copy)]
pub struct ResizePane(Line);

impl Workspace {
    // The whole pane area as one pane's frame.
    pub(super) fn whole_frame(&self, mode: SidebarMode, window: &Window) -> Frame {
        let margin = crate::platform::window::margins(window);
        Frame {
            w: self.area_width(mode, window),
            h: window.viewport_size().height - margin.top - margin.bottom,
            left: true,
            right: true,
            top: true,
            hiding: false,
        }
    }

    // One pane as it always was, or the split. `width` fixes the pane
    // area's width while the sidebar slides.
    pub(super) fn render_panes(
        &mut self,
        mode: SidebarMode,
        width: Option<Pixels>,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> AnyElement {
        if self.panes.resizing && !cx.has_active_drag() {
            self.panes.resizing = false;
            self.save(cx);
        }
        self.panes.frame = None;
        let Some(layout) = self.kennel.shown().filter(|l| l.places() > 1) else {
            self.kennel.zoomed = false;
            self.fx.drop_ring();
            self.panes.closes.borrow_mut().clear();
            self.kennel.drawn = self.kennel.tab().map(|t| vec![t.id]).unwrap_or_default();
            return self.render_pane(mode, width, window, cx).into_any_element();
        };
        let t = theme::tokens(cx).clone();
        let whole = self.whole_frame(mode, window);
        let area = Rect {
            x: 0.,
            y: 0.,
            w: design(width.unwrap_or(whole.w)),
            h: design(whole.h),
        };
        let focus = self.kennel.focused_place();
        let shown = spaces::fitted(
            &layout.columns,
            focus,
            area,
            MIN_W,
            MIN_H,
            self.kennel.zoomed,
        );
        let hiding = shown.len() < layout.places();
        // A tab that just came into view measures its pane at once, so its
        // program redraws for it before you read it.
        let ids: Vec<u64> = shown
            .iter()
            .map(|&(p, _)| self.kennel.tabs[layout.shown[p]].id)
            .collect();
        for (&(p, _), id) in shown.iter().zip(&ids) {
            if !self.kennel.drawn.contains(id)
                && let Some(view) = self.kennel.tabs[layout.shown[p]].view().cloned()
            {
                view.update(cx, |view, cx| view.came_into_view(cx));
            }
        }
        self.kennel.drawn = ids;
        self.in_pane = self.kennel.tab().map(|t| t.id);
        let count = layout.places();
        let mut panes = Vec::new();
        for &(place, r) in &shown {
            let index = layout.shown[place];
            let frame = Frame {
                w: px(r.w),
                h: px(r.h),
                left: r.x < 0.5,
                top: r.y < 0.5,
                right: r.x + r.w > area.w - 0.5,
                hiding,
            };
            let id = self.kennel.tabs[index].id;
            let label = format!(
                "Pane {} of {count}, {}",
                place + 1,
                self.kennel.tabs[index].name()
            );
            let body = if place == focus {
                self.panes.frame = Some(frame);
                self.render_pane(mode, Some(frame.w), window, cx)
                    .into_any_element()
            } else {
                self.render_side_pane(mode, index, frame, window, &t, cx)
                    .into_any_element()
            };
            panes.push(
                div()
                    .id(("pane", id))
                    .role(Role::Group)
                    .aria_label(label)
                    .absolute()
                    .left(px(r.x))
                    .top(px(r.y))
                    .w(px(r.w))
                    .h(px(r.h))
                    .flex()
                    .overflow_hidden()
                    .child(body),
            );
        }
        let dividers: Vec<Stateful<Div>> = match hiding {
            true => Vec::new(),
            false => spaces::lines(&layout.columns)
                .into_iter()
                .enumerate()
                .map(|(n, line)| self.render_pane_divider(n, line, &layout.columns, area, &t, cx))
                .collect(),
        };
        let ring = shown.iter().find(|(p, _)| *p == focus).map(|&(_, r)| {
            let to = fx::Rect {
                x: r.x,
                y: r.y,
                w: r.w,
                h: r.h,
            };
            // It glides when the keys go to another tab's pane or their
            // tab to another pane, and keeps to its pane's edges while a
            // divider, the window or the sidebar moves them.
            let at = self.fx.ring(self.kennel.ring_holder(), to, self.calm(cx));
            if self.fx.ring_moving() {
                window.request_animation_frame();
            }
            // Gray while another app is in front, as the sidebar's marks.
            let color = if self.front {
                t.accent
            } else {
                t.border_strong
            };
            div()
                .absolute()
                .left(px(at.x))
                .top(px(at.y))
                .w(px(at.w))
                .h(px(at.h))
                .border(stroke(1.))
                .border_color(color)
        });
        let ring = ring.filter(|_| shown.len() > 1);
        let bounds = self.panes.area.clone();
        div()
            .flex()
            .map(|el| match width {
                Some(width) => el.flex_none().w(width),
                None => el.flex_1(),
            })
            .min_w_0()
            .h_full()
            .on_children_prepainted(move |children, _, _| bounds.set(children.first().copied()))
            .child(
                div()
                    .relative()
                    .size_full()
                    .bg(t.bg_pane)
                    .children(panes)
                    .children(dividers)
                    .children(ring),
            )
            .into_any_element()
    }

    // A pane that doesn't have the keys: its header, quieter, over its
    // terminal or a short card. A press anywhere in it gives it the keys.
    // The press redraws it as the focused pane before it is let go, so a
    // button only sees its click if it is the same element there: this
    // wrapper has no id of its own, as render_pane's has none, and the
    // header's buttons keep theirs. The card's button is drawn only here,
    // so a press on it leaves the keys to its click, and the header's close
    // leaves them where they are: closing this pane doesn't need them.
    fn render_side_pane(
        &mut self,
        mode: SidebarMode,
        index: usize,
        frame: Frame,
        window: &mut Window,
        t: &Tokens,
        cx: &mut Context<Workspace>,
    ) -> Div {
        let id = self.kennel.tabs[index].id;
        let button: Rc<Cell<Option<Bounds<Pixels>>>> = Rc::default();
        let body = match self.kennel.tabs[index].view().cloned() {
            Some(view) => {
                let held = self.render_held_of(index, t, cx);
                let drop = self.render_drop(index, view.clone(), t, cx);
                div()
                    .relative()
                    .size_full()
                    .child(self.render_terminal(index, view, held, t))
                    .child(drop)
                    .into_any_element()
            }
            None => self.render_side_card(index, button.clone(), t, cx),
        };
        div()
            .relative()
            .flex()
            .flex_col()
            .flex_none()
            .w(frame.w)
            .h_full()
            .bg(t.bg_pane)
            .capture_any_mouse_down(cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                let close = this.panes.closes.borrow().get(&id).copied();
                if press_takes_keys(e.position, &[button.get(), close]) {
                    this.focus_pane_by_press(id, window, cx);
                }
            }))
            .child(self.render_header(mode, index, frame, false, window, t, cx))
            .child(div().relative().flex_1().min_h_0().child(body))
    }

    // A sleeping, exited or failed tab in a pane without the keys: what it
    // is, how it is, and the way back. Its pane taking the keys shows the
    // whole card.
    // `button` is where its button was drawn.
    fn render_side_card(
        &mut self,
        index: usize,
        button: Rc<Cell<Option<Bounds<Pixels>>>>,
        t: &Tokens,
        cx: &mut Context<Workspace>,
    ) -> AnyElement {
        let still = self.render_still_of(index, cx);
        let tab = &self.kennel.tabs[index];
        let id = tab.id;
        // Waiting for undo's copy of its folder before it starts: nothing
        // to wake, it is on its way.
        let holding = tab.holding();
        let (state, color) = match &tab.status {
            Status::Holding { .. } => (format!("Starting {}", tab.spec.label()), t.text_muted),
            Status::Failed(_) => ("Couldn't start".to_string(), t.danger_text),
            Status::Exited { code, .. } if *code != 0 => {
                (format!("Exited with code {code}"), t.danger_text)
            }
            Status::Exited { .. } => ("Exited".to_string(), t.text_muted),
            _ => ("Asleep".to_string(), t.text_muted),
        };
        let action = match &tab.status {
            Status::Failed(_) => "Retry",
            Status::Exited { .. } if tab.spec.is_shell() => "Start again",
            Status::Exited { .. } => "Resume",
            _ => "Wake",
        };
        div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(S8))
            .px(px(S24))
            .children(still)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(S8))
                    .max_w_full()
                    .child(marks::status(Shape::of(tab), t))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .typ(Type::BodyStrong)
                            .text_color(t.text_primary)
                            .child(tab.name()),
                    ),
            )
            .child(div().typ(Type::Small).text_color(color).child(state))
            .when(!holding, |el| {
                el.child(
                    div()
                        .mt(px(S6))
                        .on_children_prepainted(move |children, _, _| {
                            button.set(children.first().copied())
                        })
                        .child(
                            button_sized(("side-wake", id), action, Kind::Secondary, Size::Md, t)
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.focus_pane_by_press(id, window, cx);
                                    this.wake(id, window, cx);
                                })),
                        ),
                )
            })
            .into_any_element()
    }

    fn render_pane_divider(
        &self,
        n: usize,
        line: Line,
        columns: &[Column],
        area: Rect,
        t: &Tokens,
        cx: &mut Context<Workspace>,
    ) -> Stateful<Div> {
        let strong = t.border_strong;
        let group: SharedString = format!("pane-divider-{n}").into();
        let start = |c: usize| columns[..c].iter().map(|c| c.width).sum::<f32>() * area.w;
        let el = div()
            .id(("pane-divider", n))
            .group(group.clone())
            .absolute();
        let (el, hair) = match line {
            Line::Between(c) => (
                el.left(px(start(c + 1) - GRAB / 2.))
                    .top_0()
                    .bottom_0()
                    .w(px(GRAB))
                    .cursor_col_resize(),
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left(px(GRAB / 2.))
                    .w(hairline()),
            ),
            Line::Across(c) => {
                let split = columns[c].split.unwrap_or(0.5);
                (
                    el.left(px(start(c)))
                        .w(px(columns[c].width * area.w))
                        .top(px(split * area.h - GRAB / 2.))
                        .h(px(GRAB))
                        .cursor_row_resize(),
                    div()
                        .absolute()
                        .left_0()
                        .right_0()
                        .top(px(GRAB / 2.))
                        .h(hairline()),
                )
            }
        };
        el.role(Role::Splitter)
            .aria_label("Pane divider")
            .on_drag(ResizePane(line), |_, _, _, cx| cx.new(|_| Ghost))
            .on_click(cx.listener(move |this, e: &ClickEvent, _, cx| {
                if e.click_count() == 2 {
                    this.kennel.even_line(line);
                    this.save(cx);
                    cx.notify();
                }
            }))
            .child(hair.bg(t.divider).group_hover(group, move |s| s.bg(strong)))
    }

    // A divider dragged: both sides resize at once. Their programs hear
    // the new sizes at most every child_size::GAP while it moves, as for a
    // drag of the window's edge.
    pub(super) fn drag_pane_line(
        &mut self,
        e: &DragMoveEvent<ResizePane>,
        cx: &mut Context<Workspace>,
    ) {
        let Some(area) = self.panes.area.get() else {
            return;
        };
        let line = e.drag(cx).0;
        let (w, h) = (design(area.size.width), design(area.size.height));
        if w <= 0. || h <= 0. {
            return;
        }
        let (at, min) = match line {
            Line::Between(_) => (design(e.event.position.x - area.left()) / w, MIN_W / w),
            Line::Across(_) => (design(e.event.position.y - area.top()) / h, MIN_H / h),
        };
        self.kennel.drag_line(line, at, min);
        self.panes.resizing = true;
        cx.notify();
    }

    // Everything show does, but the keys move once the press is over: the
    // terminal pressed takes them itself, so a plain click on a link in a
    // pane you were not in only gives it the keys.
    fn focus_pane_by_press(&mut self, id: u64, window: &mut Window, cx: &mut Context<Workspace>) {
        let Some(index) = self.kennel.index_of(id) else {
            return;
        };
        if self.show_quietly(index, cx) {
            cx.defer_in(window, |this, window, cx| this.focus_active(window, cx));
        }
    }

    // After the layout changed: the programs hear where the keys went, the
    // file is saved, and the keys go to the focused pane.
    fn after_layout(
        &mut self,
        before: Option<Entity<TerminalView>>,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let now = self.kennel.tab().and_then(|t| t.view().cloned());
        if before.as_ref().map(Entity::entity_id) != now.as_ref().map(Entity::entity_id) {
            if let Some(view) = before {
                view.read(cx).report_focus(false);
            }
            if let Some(view) = &now {
                view.read(cx).report_focus(true);
            }
        }
        if let Some(id) = self.kennel.tab().map(|t| t.id) {
            self.attention.seen_tab(id);
            self.shown.seen(id);
        }
        self.save(cx);
        self.focus_active(window, cx);
        cx.notify();
    }

    fn view_now(&self) -> Option<Entity<TerminalView>> {
        self.kennel.tab().and_then(|t| t.view().cloned())
    }

    // Splitting the focused pane that way is within the limits.
    fn can_split(&self, side: Side) -> bool {
        self.kennel.shown().is_some_and(|mut l| {
            l.split(self.kennel.focused_place(), side, usize::MAX)
                .is_some()
        })
    }

    // Along the focused pane's longer side, or the other where that would
    // break a limit.
    fn split_side(&self, window: &Window) -> Option<Side> {
        let frame = self.panes.frame.unwrap_or_else(|| {
            let mode = self.sidebar_mode(window);
            self.whole_frame(mode, window)
        });
        let wide = frame.w >= frame.h;
        let (first, second) = if wide {
            (Side::Right, Side::Down)
        } else {
            (Side::Down, Side::Right)
        };
        [first, second].into_iter().find(|&s| self.can_split(s))
    }

    // The switcher opens to pick what goes in the new pane; esc there
    // leaves the layout as it was. `side` None splits along the longer
    // side.
    pub(super) fn start_split(
        &mut self,
        side: Option<Side>,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        if self.kennel.tab().is_none() {
            return;
        }
        if self.kennel.places() >= MAX_PANES {
            self.toast("Four panes is the most a workspace shows".into(), false, cx);
            return;
        }
        let Some(side) = (side.filter(|&s| self.can_split(s))).or_else(|| self.split_side(window))
        else {
            return;
        };
        if !self.kennel.any_off_screen() {
            self.toast(
                "Every tab is on screen. Open another to show it beside this one".into(),
                false,
                cx,
            );
            return;
        }
        let switcher = Switcher::for_split(side, window, cx);
        self.open_overlay(Overlay::Switcher(switcher), window, cx);
        self.refilter_switcher(cx);
    }

    // The tab at `index` comes in beside the focused pane and takes the
    // keys. It is not woken: a sleeping tab shows its card.
    pub(super) fn split_with(
        &mut self,
        side: Side,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let before = self.view_now();
        if self.kennel.split_pane(side, index) {
            self.kennel.zoomed = false;
            self.after_layout(before, window, cx);
        }
    }

    // The pane showing tab `id` goes; its tab keeps running, and the keys
    // stay where they were unless they were in it.
    pub(super) fn close_pane_of(
        &mut self,
        id: u64,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let Some(index) = self.kennel.index_of(id) else {
            return;
        };
        let before = self.view_now();
        if self.kennel.close_pane_of(index) {
            self.after_layout(before, window, cx);
        }
    }

    pub(super) fn swap_pane_of(&mut self, id: u64, with: usize, cx: &mut Context<Workspace>) {
        let Some(at) = self
            .kennel
            .index_of(id)
            .and_then(|i| self.kennel.place_of(i))
        else {
            return;
        };
        if self.kennel.swap_panes(at, with) {
            self.save(cx);
            cx.notify();
        }
    }

    pub(super) fn toggle_zoom(&mut self, cx: &mut Context<Workspace>) {
        if self.kennel.places() > 1 {
            self.kennel.zoomed = !self.kennel.zoomed;
            cx.notify();
        }
    }

    // With no pane that way, the key goes on to the terminal or the
    // overlay: ctrl+shift+left selects a word in PowerShell, and with one
    // pane nothing changes.
    fn focus_pane(&mut self, side: Side, window: &mut Window, cx: &mut Context<Workspace>) {
        let index = (self.kennel.neighbor_place(side).filter(|_| self.idle()))
            .and_then(|place| self.kennel.shown()?.shown.get(place).copied());
        match index {
            Some(index) => self.show(index, window, cx),
            None => cx.propagate(),
        }
    }

    pub(super) fn split_pane(
        &mut self,
        _: &SplitPane,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        if self.idle() {
            self.start_split(None, window, cx);
        }
    }

    pub(super) fn close_pane(
        &mut self,
        _: &ClosePane,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let before = self.view_now();
        if self.idle() && self.kennel.close_pane() {
            self.after_layout(before, window, cx);
        } else {
            cx.propagate();
        }
    }

    pub(super) fn focus_pane_left(
        &mut self,
        _: &FocusPaneLeft,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        self.focus_pane(Side::Left, window, cx);
    }

    pub(super) fn focus_pane_right(
        &mut self,
        _: &FocusPaneRight,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        self.focus_pane(Side::Right, window, cx);
    }

    pub(super) fn focus_pane_up(
        &mut self,
        _: &FocusPaneUp,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        self.focus_pane(Side::Up, window, cx);
    }

    pub(super) fn focus_pane_down(
        &mut self,
        _: &FocusPaneDown,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        self.focus_pane(Side::Down, window, cx);
    }

    pub(super) fn zoom_pane(&mut self, _: &ZoomPane, _: &mut Window, cx: &mut Context<Workspace>) {
        if self.idle() && self.kennel.places() > 1 {
            self.toggle_zoom(cx);
        } else {
            cx.propagate();
        }
    }
}

// Whether a press at `at` in a pane without the keys gives it them: not
// on one of the `spared` buttons, which do their own thing with the keys.
fn press_takes_keys(at: Point<Pixels>, spared: &[Option<Bounds<Pixels>>]) -> bool {
    !spared.iter().flatten().any(|b| b.contains(&at))
}

// What the map in a header says: where the pane is, and what is hidden.
pub(super) fn map_label(kennel: &Kennel, place: usize, hiding: bool) -> String {
    let at = format!("Pane {} of {}", place + 1, kennel.places());
    match hiding {
        true => format!("{at}. The others are hidden until there is room"),
        false => at,
    }
}

// A small picture of the layout: each pane a cell, `place` filled in the
// muted text color, the focused one in the accent. Drawn from rectangles,
// like the status marks.
pub(super) fn layout_map(columns: &[Column], place: usize, focus: usize, t: &Tokens) -> Div {
    let gap = 1.;
    let area = Rect {
        x: 0.,
        y: 0.,
        w: MAP_W + gap,
        h: MAP_H + gap,
    };
    let cells = spaces::rects(columns, area)
        .into_iter()
        .enumerate()
        .map(|(i, r)| {
            let fill = match i {
                _ if i == place && i == focus => t.accent,
                _ if i == place => t.text_muted,
                _ => transparent_black(),
            };
            let edge = if i == focus { t.accent } else { t.text_muted };
            div()
                .absolute()
                .left(px(r.x))
                .top(px(r.y))
                .w(px(r.w - gap))
                .h(px(r.h - gap))
                .rounded(px(1.))
                .border(stroke(1.))
                .border_color(edge)
                .bg(fill)
        });
    div()
        .relative()
        .flex_none()
        .w(px(MAP_W))
        .h(px(MAP_H))
        .children(cells)
}

#[cfg(test)]
mod tests {
    use gpui_kit::{Bounds, point, px, size};

    use super::press_takes_keys;

    #[test]
    fn a_press_on_a_spared_button_leaves_the_keys_alone() {
        let wake = Bounds::new(point(px(10.), px(10.)), size(px(80.), px(24.)));
        let close = Bounds::new(point(px(200.), px(4.)), size(px(24.), px(24.)));
        let on_wake = point(px(20.), px(20.));
        let on_close = point(px(210.), px(10.));
        let elsewhere = point(px(120.), px(200.));
        let spared = [Some(wake), Some(close)];
        assert!(!press_takes_keys(on_wake, &spared));
        assert!(!press_takes_keys(on_close, &spared));
        assert!(press_takes_keys(elsewhere, &spared));
        // Before the buttons are drawn, or with no card and one pane's
        // close, the press takes the keys.
        assert!(press_takes_keys(on_close, &[None, None]));
        assert!(press_takes_keys(on_close, &[Some(wake), None]));
    }

    // The lines that hook the panes into gpui, which no test can drive
    // without a window. The decisions are Kennel's and tested in app.rs
    // (ring_holder, tabs_in_sight, close_pane_of), tabs.rs (finish_seen)
    // and above (press_takes_keys).
    #[test]
    fn the_panes_are_wired_to_what_decides_for_them() {
        let ui = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/ui");
        let read = |name: &str| std::fs::read_to_string(ui.join(name)).unwrap();
        // A function's body, from its name to the brace that closes it.
        let body = |text: &str, name: &str| {
            let at = text.find(name).unwrap_or_else(|| panic!("no {name}"));
            let rest = &text[at..];
            rest[..rest.find("\n    }\n").unwrap()].to_string()
        };
        let panes = read("panes.rs");
        let code = &panes[..panes.find("#[cfg(test)]").unwrap()];
        // The ring is around the tab with the keys, in its place.
        assert!(code.contains("self.fx.ring(self.kennel.ring_holder(), to,"));
        // A side pane's press spares the card's button and the close.
        let side = body(code, "fn render_side_pane(");
        assert!(side.contains("this.panes.closes.borrow().get(&id)"));
        assert!(side.contains("press_takes_keys(e.position, &[button.get(), close])"));
        assert!(body(code, "fn render_side_card(").contains("button.set(children.first()"));
        let pane = read("pane.rs");
        let buttons = body(&pane, "fn tab_buttons(");
        assert!(buttons.contains("children.get(3).filter(|_| split)"));
        assert!(buttons.contains("closes.insert(id, *bounds)"));
        assert!(buttons.contains("this.close_pane_of(id, window, cx)"));
        // A pane key with nowhere to go reaches the terminal.
        for (name, guard) in [
            ("fn focus_pane(", "None => cx.propagate()"),
            (
                "pub(super) fn close_pane(",
                "} else {\n            cx.propagate();",
            ),
            (
                "pub(super) fn zoom_pane(",
                "} else {\n            cx.propagate();",
            ),
        ] {
            assert!(
                body(code, name).contains(guard),
                "{name} no longer passes the key on"
            );
        }
        // What is seen goes by what is drawn, not by what is in the layout.
        let workspace = read("workspace.rs");
        assert!(workspace.contains("let on_screen = self.kennel.tabs_in_sight();"));
        let tabs = read("tabs.rs");
        assert!(
            body(&tabs, "pub(super) fn announce_with(")
                .contains("if finish_seen(&self.kennel, id, focused, news)")
        );
    }
}
