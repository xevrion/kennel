// Split view: up to four tabs of the workspace on screen at once, in the
// fixed grid kennel::spaces lays out. The focused pane is drawn by
// render_pane exactly as the one pane always was, so everything that acts
// on "the tab you are on" acts on it; the others are drawn here with the
// same header, quieter, over their own terminal or a short card.
//
// A layout change resizes each terminal once, to its final size: what
// moves is drawn over them (the focus ring, a held tab's preview), never
// the terminals frame by frame, since every size is a redraw for the
// program inside.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use kennel::spaces::{self, Column, Layout, Line, MAX_PANES, Rect, Side};

use super::controls::{Tone, badge, ghost_sm, popover_surface, tooltip, tooltip_delay};
use super::fx;
use super::marks::{self, Shape};
use super::sidebar::Ghost;
use super::style::px;
use super::style::{
    H_PANE_HEADER, ICON_SM, R_MD, R_PANE, S2, S4, S6, S8, S12, Type, TypeExt, design, hairline,
    stroke, text_width,
};
use super::switcher::Switcher;
use super::theme::{self, Elevation, Tokens, UI_AVG};
use super::workspace::{Overlay, SidebarMode, Workspace};
use crate::actions::{
    ClosePane, FocusPaneDown, FocusPaneLeft, FocusPaneRight, FocusPaneUp, SplitPane, ZoomPane,
};
use crate::app::{Aim, Kennel};
use crate::terminal::{Room, TerminalView};

// A pane needs room to be useful: 40 columns of the 14 px font (8.4 px a
// cell, inside the terminal's padding), as wide as an agent's prompt box
// needs, and its header and about eight rows. Below that the pane area
// shows fewer panes (spaces::fitted), as the sidebar hides itself in a
// narrow window. Two fit beside the docked sidebar from a window 1032 px
// wide, three from 1392.
const MIN_W: f32 = 360.;
const MIN_H: f32 = 200.;
// How much of the pane's own fill lies over a terminal in a pane without
// the keys.
const VEIL: f32 = 0.15;
// A divider's hit area, centred on its hairline.
const GRAB: f32 = 6.;
// The map of the layout in headers and rows: a small screen, wider than
// tall.
const MAP_W: f32 = ICON_SM + S2;
const MAP_H: f32 = ICON_SM - S2;
// What the map takes in a header, with its gap.
pub const MAP_ROOM: f32 = MAP_W + S8;
// The widest the chip at the pointer gets before the name truncates.
const CHIP_W: f32 = 240.;

// Where one pane sits: its size and which window edges it touches.
#[derive(Clone, Copy, Debug)]
pub struct Frame {
    pub w: Pixels,
    pub h: Pixels,
    pub left: bool,
    pub right: bool,
    pub top: bool,
    // How many panes are out of sight, and the tab of the first of them
    // after this one, which the chip saying so brings in.
    pub hidden: usize,
    pub next_hidden: Option<u64>,
}

#[derive(Default)]
pub struct Panes {
    // The focused pane's frame while there is more than one pane.
    pub frame: Option<Frame>,
    // A divider is held; the layout is saved once it is let go.
    resizing: bool,
    // The pane area as last laid out, for the dividers and drops.
    pub(super) area: Rc<Cell<Option<Bounds<Pixels>>>>,
    // A tab or pane being dragged, and the tabs the preview last lit, kept
    // while its cards fade.
    pub held: Option<Held>,
    lit: Vec<u64>,
    // How many panes letting go would leave out of sight, which the held
    // tab's card says.
    will_hide: usize,
    // Where each pane's close button was drawn, by its tab: a press there
    // leaves the keys where they are (render_side_pane).
    pub(super) closes: Rc<RefCell<HashMap<u64, Bounds<Pixels>>>>,
}

// What a divider's drag carries: the line it moves.
#[derive(Clone, Copy)]
pub struct ResizePane(Line);

// What a pane dragged by its header carries: the tab it shows.
#[derive(Clone, Copy)]
pub struct DragPane(pub u64);

// A tab from the sidebar, or a pane by its header, held while it is
// dragged. `at` is the pointer from the window's top left, where its chip
// follows it; `over` is the pane area and the pointer in it, in design px,
// while it is over the panes, and `in_list` while it is over the
// sidebar's list. The preview and the drop both go by this.
#[derive(Clone, Debug, PartialEq)]
pub struct Held {
    pub tabs: Vec<u64>,
    pub pane: bool,
    pub at: Point<Pixels>,
    pub over: Option<(Rect, (f32, f32))>,
    pub in_list: bool,
}

impl Held {
    // Where letting go now would land it, if anywhere: a pane over the
    // list leaves the split, and a tab over the list goes where the list's
    // own drop line says (sidebar.rs).
    pub fn aim(&self) -> Option<Aim> {
        match self.over {
            Some((area, at)) => Some(Aim::Panes { area, at }),
            None if self.pane && self.in_list => Some(Aim::Sidebar),
            None => None,
        }
    }

    // The chip follows the pointer wherever the list doesn't draw the
    // lifted row itself.
    pub fn chip(&self) -> bool {
        self.pane || !self.in_list
    }
}

// Where something drawn `shift` design px to its side during a workspace's
// slide will be once it lands: what drops aim at.
pub(super) fn unshifted(mut bounds: Bounds<Pixels>, shift: f32) -> Bounds<Pixels> {
    bounds.origin.x -= px(shift);
    bounds
}

impl Workspace {
    // The whole pane area as one pane's frame.
    pub(super) fn whole_frame(&self, mode: SidebarMode, window: &Window) -> Frame {
        let margin = crate::platform::window::margins(window);
        Frame {
            w: self.area_width(mode, window),
            h: window.viewport_size().height - margin.top - margin.bottom - px(super::chrome::DOWN),
            left: true,
            right: true,
            top: true,
            hidden: 0,
            next_hidden: None,
        }
    }

    // The pane area, `width` wide while the sidebar slides, kept with the
    // terminals' cells for the tabs that start before the next frame
    // (Kennel::start_grid).
    pub(super) fn measure_room(
        &mut self,
        mode: SidebarMode,
        width: Option<Pixels>,
        window: &Window,
    ) -> Rect {
        let whole = self.whole_frame(mode, window);
        let area = Rect {
            x: 0.,
            y: 0.,
            w: design(width.unwrap_or(whole.w)),
            h: design(whole.h),
        };
        let look = self.term_look();
        let last = self.kennel.room.take();
        let room = Room::at(last, area, H_PANE_HEADER, (MIN_W, MIN_H), look, window);
        self.kennel.room = Some(room);
        area
    }

    // One pane as it always was, or the split, with a held tab's preview
    // over them. `width` fixes the pane area's width while the sidebar
    // slides.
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
        if !holding(cx) {
            self.panes.held = None;
        }
        self.panes.frame = None;
        let t = theme::tokens(cx).clone();
        let area = self.measure_room(mode, width, window);
        let (panes, drawn) = match self.kennel.shown().filter(|l| l.places() > 1) {
            Some(layout) => self.render_split(layout, mode, area, window, &t, cx),
            None => {
                self.kennel.zoomed = false;
                self.fx.drop_ring();
                self.panes.closes.borrow_mut().clear();
                self.kennel.drawn = self.kennel.tab().map(|t| vec![t.id]).unwrap_or_default();
                let one = self.render_pane(mode, width, window, cx);
                let drawn = self.kennel.drawn.iter().map(|&id| (id, to_fx(area)));
                (vec![one.into_any_element()], drawn.collect())
            }
        };
        let preview = self.render_preview(area, &drawn, &t, window, cx);
        let let_go = self.panes.held.as_ref().map(|_| self.let_go_watch(cx));
        let bounds = self.panes.area.clone();
        // A workspace coming on screen slides in with its rows, every pane
        // at its final size, so no terminal resizes on the way. It is
        // clipped to the pane area, so it never draws over the sidebar, and
        // the area is kept where it lands, so drops aim true mid-slide.
        let (shift, shown) = self.fx.space_shift();
        div()
            .flex()
            .map(|el| match width {
                Some(width) => el.flex_none().w(width),
                None => el.flex_1(),
            })
            .min_w_0()
            .h_full()
            .overflow_hidden()
            .on_children_prepainted(move |children, _, _| {
                bounds.set(children.first().map(|&b| unshifted(b, shift)))
            })
            .child(
                div()
                    .relative()
                    .left(px(shift))
                    .opacity(shown)
                    .flex()
                    .size_full()
                    // Round as the island is, so its corners stay round
                    // under this fill. The same goes for every fill of the
                    // pane's plane that can reach them, which GPUI can't
                    // clip to a curve.
                    .rounded(px(R_PANE))
                    .bg(t.bg_pane)
                    .children(panes)
                    .children(preview)
                    .children(let_go),
            )
            .into_any_element()
    }

    // The split's panes, dividers and focus ring, and where each tab is
    // drawn, for the preview's cards to start from.
    fn render_split(
        &mut self,
        layout: Layout<usize>,
        mode: SidebarMode,
        area: Rect,
        window: &mut Window,
        t: &Tokens,
        cx: &mut Context<Workspace>,
    ) -> (Vec<AnyElement>, Vec<(u64, fx::Rect)>) {
        let t = t.clone();
        let focus = self.kennel.focused_place();
        let shown = self.kennel.fitted(&layout, area, (MIN_W, MIN_H));
        // The dividers move the saved layout, so they are there only while
        // it is what you see.
        let saved = spaces::rects(&layout.columns, area);
        let as_saved =
            shown.len() == layout.places() && shown.iter().all(|&(p, r)| saved.get(p) == Some(&r));
        let places: Vec<usize> = shown.iter().map(|&(p, _)| p).collect();
        let (hidden, next_hidden) =
            out_of_room(layout.places(), focus, &places, self.kennel.zoomed);
        let next_hidden = next_hidden.map(|place| self.kennel.tabs[layout.shown[place]].id);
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
                hidden,
                next_hidden,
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
        let dividers: Vec<Stateful<Div>> = match as_saved {
            false => Vec::new(),
            true => spaces::lines(&layout.columns)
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
                .rounded(px(R_PANE))
                .border(stroke(1.))
                .border_color(color)
        });
        let ring = ring.filter(|_| shown.len() > 1);
        let drawn = (shown.iter().zip(&self.kennel.drawn))
            .map(|(&(_, r), &id)| (id, to_fx(r)))
            .collect();
        let mut out: Vec<AnyElement> = panes
            .into_iter()
            .map(IntoElement::into_any_element)
            .collect();
        out.extend(dividers.into_iter().map(IntoElement::into_any_element));
        out.extend(ring.map(IntoElement::into_any_element));
        (out, drawn)
    }

    // The layout letting go would leave, as Kennel::land would make it,
    // and where each of its panes a pane area of `area` would show is.
    fn landing(&self, area: Rect) -> Option<(Layout<usize>, spaces::Drawn)> {
        let held = self.panes.held.as_ref()?;
        let picked = self.held_tabs_of(held);
        (self.kennel).landing_fitted(&picked, held.aim()?, area, (MIN_W, MIN_H))
    }

    // While a tab or pane is held over the panes, they stay where they are
    // and a preview of the layout letting go would leave is drawn over
    // them: a scrim, and a card for each pane at its final place, the held
    // tab's lit. The cards glide between layouts as the pointer moves
    // between zones (Fx::cards), so you see the room being made. A pane the
    // window has no room for has no card, and the held tab's card says how
    // many will hide. Moving
    // the real terminals instead would resize their programs on every
    // move. `drawn` is where each tab is on screen now, where its card
    // starts.
    fn render_preview(
        &mut self,
        area: Rect,
        drawn: &[(u64, fx::Rect)],
        t: &Tokens,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> Option<Div> {
        let calm = self.calm(cx);
        match self.landing(area) {
            Some((after, fitted)) => {
                let to: Vec<(u64, fx::Rect)> = (fitted.iter())
                    .map(|&(p, r)| (self.kennel.tabs[after.shown[p]].id, to_fx(r)))
                    .collect();
                self.panes.will_hide = after.places() - fitted.len();
                self.fx.cards(&to, drawn, calm);
                self.panes.lit = self
                    .panes
                    .held
                    .as_ref()
                    .map_or_else(Vec::new, |h| h.tabs.clone());
            }
            None => self.fx.cards_away(calm),
        }
        if self.fx.cards_moving() {
            window.request_animation_frame();
        }
        let (cards, shown) = self.fx.cards_now();
        if cards.is_empty() || shown <= 0. {
            return None;
        }
        let first = self.panes.lit.first().copied();
        let note = will_hide(self.panes.will_hide);
        let cards = cards.into_iter().filter_map(|(id, r)| {
            let note = note.clone().filter(|_| Some(id) == first);
            self.render_card_of(id, r, self.panes.lit.contains(&id), note, t)
        });
        Some(
            div()
                .absolute()
                .inset_0()
                .opacity(shown)
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .rounded(px(R_PANE))
                        .bg(t.bg_scrim),
                )
                .children(cards),
        )
    }

    // One pane of the preview: the tab's mark and name on a card, inset
    // from the pane's edges; the one the held tab would take is ringed in
    // the accent, as a pane with files held over it is. `note` goes under
    // the name.
    fn render_card_of(
        &self,
        id: u64,
        r: fx::Rect,
        lit: bool,
        note: Option<String>,
        t: &Tokens,
    ) -> Option<Div> {
        let tab = self.kennel.by_id(id)?;
        // The ring is a border only when lit; at rest the raised shadow's
        // edge outlines the card.
        let fill = match lit {
            true => t.raised.blend(t.accent_soft),
            false => t.raised,
        };
        let accent = t.accent;
        Some(
            div()
                .absolute()
                .left(px(r.x + S4))
                .top(px(r.y + S4))
                .w(px((r.w - 2. * S4).max(0.)))
                .h(px((r.h - 2. * S4).max(0.)))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(S4))
                .px(px(S12))
                .overflow_hidden()
                .rounded(px(R_MD))
                .bg(fill)
                .when(lit, |el| el.border(stroke(2.)).border_color(accent))
                .shadow(t.shadow(Elevation::Raised))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .max_w_full()
                        .gap(px(S8))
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
                .children(note.map(|note| {
                    div()
                        .max_w_full()
                        .truncate()
                        .typ(Type::Small)
                        .text_color(t.text_secondary)
                        .child(note)
                })),
        )
    }

    // While something is held, a listener for the button coming up,
    // wherever it does: an element's own drop handler would miss a release
    // over a part of a pane that takes the mouse for itself.
    fn let_go_watch(&self, cx: &mut Context<Workspace>) -> AnyElement {
        let this = cx.entity().downgrade();
        canvas(
            |_, _, _| {},
            move |_, _, window, _| {
                let this = this.clone();
                window.on_mouse_event(move |_: &MouseUpEvent, phase, window, cx| {
                    if phase == DispatchPhase::Capture {
                        let _ = this.update(cx, |this, cx| this.let_go(window, cx));
                    }
                });
            },
        )
        .absolute()
        .size_0()
        .into_any_element()
    }

    // A tab from the sidebar or a pane by its header moved: whether it is
    // over the list or the panes, and where. A floating sidebar covers the
    // panes with its scrim, so only a docked or hidden one leaves them
    // open to a drop.
    pub(super) fn held_moved(
        &mut self,
        tabs: Vec<u64>,
        pane: bool,
        at: Point<Pixels>,
        root: Bounds<Pixels>,
        window: &Window,
        cx: &mut Context<Workspace>,
    ) {
        let mode = self.sidebar_mode(window);
        let list = self
            .sidebar
            .list
            .get()
            .filter(|_| mode != SidebarMode::Hidden);
        let in_list = list.is_some_and(|b| b.contains(&at));
        let area = self.panes.area.get();
        let over = area
            .filter(|b| !in_list && mode != SidebarMode::Floating && b.contains(&at))
            .map(|b| {
                let area = Rect {
                    x: 0.,
                    y: 0.,
                    w: design(b.size.width),
                    h: design(b.size.height),
                };
                (area, (design(at.x - b.left()), design(at.y - b.top())))
            });
        if !pane && let Some(drag) = &mut self.sidebar.drag {
            drag.out = !in_list;
        }
        let held = Held {
            tabs,
            pane,
            at: at - root.origin,
            over,
            in_list,
        };
        if self.panes.held.as_ref() != Some(&held) {
            self.panes.held = Some(held);
            cx.notify();
        }
    }

    // A tab dragged from its row has reached the panes: the tab its press
    // replaced comes back, so the preview and the drop go by what was on
    // screen before. Back over the list the row's tab is open again, so a
    // reorder leaves it open as a drag that stayed in the list does. Its
    // row is kept while it is held, though hiding sleeping tabs or a
    // folded folder would take it out once it is no longer open.
    pub(super) fn reopen_under_drag(&mut self, window: &mut Window, cx: &mut Context<Workspace>) {
        let Some(held) = &self.panes.held else {
            return;
        };
        let (over, in_list) = (held.over.is_some(), held.in_list);
        let Some(press) = &mut self.sidebar.press else {
            return;
        };
        let to = match press.back {
            false if over => press.before,
            true if in_list => press.row,
            _ => return,
        };
        press.back = !press.back;
        self.kennel.held_row = press.back.then_some(press.row);
        if let Some(index) = self.kennel.index_of(to) {
            self.show(index, window, cx);
        }
    }

    // The button came up with something held: it lands where the preview
    // said. A tab over the list is the list's to drop (drop_row).
    pub(super) fn let_go(&mut self, window: &mut Window, cx: &mut Context<Workspace>) {
        let Some(held) = self.panes.held.take() else {
            return;
        };
        let picked = self.held_tabs_of(&held);
        if let Some(aim) = held.aim() {
            let before = self.view_now();
            if self.kennel.land(&picked, aim) {
                if !held.pane {
                    self.sidebar.drag = None;
                }
                self.after_layout(before, window, cx);
            }
        }
        cx.notify();
    }

    // The tabs held, by index, in sidebar order.
    fn held_tabs_of(&self, held: &Held) -> Vec<usize> {
        (held.tabs.iter())
            .filter_map(|&id| self.kennel.index_of(id))
            .collect()
    }

    // What follows the pointer outside the list: the tab's mark and name on
    // a popover's surface, with how many tabs move on its corner.
    pub(super) fn render_held_chip(&self, t: &Tokens) -> Option<Div> {
        let held = self.panes.held.as_ref().filter(|h| h.chip())?;
        let tab = self.kennel.by_id(*held.tabs.first()?)?;
        let count = held.tabs.len();
        Some(
            div()
                .absolute()
                .left(held.at.x + px(S12))
                .top(held.at.y + px(S8))
                .child(
                    popover_surface(t)
                        .flex_row()
                        .items_center()
                        .gap(px(S6))
                        .px(px(S8))
                        .max_w(px(CHIP_W))
                        .child(marks::status(Shape::of(tab), t))
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .typ(Type::Small)
                                .text_color(t.text_primary)
                                .child(tab.name()),
                        ),
                )
                // Outside the surface, which clips what it holds.
                .when(count > 1, |el| {
                    el.child(
                        badge(count.to_string(), Tone::Accent, t)
                            .absolute()
                            .top(px(-S6))
                            .right(px(-S6)),
                    )
                }),
        )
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
                // A static veil keeps the pane with the keys the brightest,
                // as the ring says; it never moves, so it costs no frames.
                let veil = div()
                    .absolute()
                    .inset_0()
                    .rounded_b(px(R_PANE))
                    .bg(t.bg_pane.opacity(VEIL));
                div()
                    .relative()
                    .size_full()
                    .child(self.render_terminal(index, view, held, t, window, cx))
                    .child(veil)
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
            .rounded(px(R_PANE))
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

    // A sleeping, exited or failed tab in a pane without the keys: its last
    // screen and the same state bar as the pane with the keys, with a quieter
    // button. Its pane taking the keys shows the whole card where there is
    // more to say. `button` is where its buttons were drawn.
    fn render_side_card(
        &mut self,
        index: usize,
        button: Rc<Cell<Option<Bounds<Pixels>>>>,
        t: &Tokens,
        cx: &mut Context<Workspace>,
    ) -> AnyElement {
        let still = self.render_still_of(index, true, cx);
        let bar = self.render_state_bar(index, false, Some(button), t, cx);
        div()
            .relative()
            .size_full()
            .children(still)
            .child(bar)
            .into_any_element()
    }

    // A layout with more panes than the window has room for shows the
    // focused one and as many more as fit. The focused pane's header says
    // how many are out of sight, and a click brings the next one in, as
    // its key does.
    pub(super) fn render_hidden_chip(
        &self,
        frame: Frame,
        focused: bool,
        t: &Tokens,
        cx: &mut Context<Workspace>,
    ) -> Option<Stateful<Div>> {
        let next = frame.next_hidden.filter(|_| focused && frame.hidden > 0)?;
        let label = hidden_label(frame.hidden);
        let tip = match frame.hidden {
            1 => "1 pane is hidden until the window is wider. Click to show it.".to_string(),
            n => format!("{n} panes are hidden until the window is wider. Click to show the next."),
        };
        // Its words brighten with the fill under the pointer, so it reads as
        // a button and not a count.
        let strong = t.text_primary;
        Some(
            ghost_sm("hidden-panes", Role::Button, label.clone(), t)
                .group("hidden-panes")
                .cursor_pointer()
                .tabular_nums()
                .child(
                    div()
                        .group_hover("hidden-panes", move |s| s.text_color(strong))
                        .child(label),
                )
                .tooltip(tooltip(tip, None))
                .tooltip_show_delay(tooltip_delay())
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.focus_pane_by_press(next, window, cx);
                })),
        )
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
    pub(super) fn focus_pane_by_press(
        &mut self,
        id: u64,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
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
            self.toasts.heard.seen(id);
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
                "Every tab is on screen. Open another to show it beside this one.".into(),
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
        if self.make_way(window, cx) {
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

    // With one pane there is nothing to zoom and the key goes on; otherwise
    // a sheet in front gives way first, as for the menu bar's other lines.
    pub(super) fn zoom_pane(
        &mut self,
        _: &ZoomPane,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        if self.kennel.places() < 2 {
            cx.propagate();
        } else if self.make_way(window, cx) {
            self.toggle_zoom(cx);
        }
    }
}

fn to_fx(r: Rect) -> fx::Rect {
    fx::Rect {
        x: r.x,
        y: r.y,
        w: r.w,
        h: r.h,
    }
}

// A drag is under way, or the demo holds one, which has no real one behind
// it.
fn holding(cx: &App) -> bool {
    #[cfg(debug_assertions)]
    if super::demo::HOLD_DRAG.load(std::sync::atomic::Ordering::Relaxed) {
        return true;
    }
    cx.has_active_drag()
}

// How many of a split's `places` panes are out of sight for want of room,
// with `shown` on screen, and the first of them after the focused one. A
// zoomed split hides the others because you asked it to, so none count.
fn out_of_room(
    places: usize,
    focus: usize,
    shown: &[usize],
    zoomed: bool,
) -> (usize, Option<usize>) {
    if zoomed || places == 0 {
        return (0, None);
    }
    let next = (1..places)
        .map(|step| (focus + step) % places)
        .find(|place| !shown.contains(place));
    (places.saturating_sub(shown.len()), next)
}

// "+2 Hidden", on the chip in the focused pane's header: a button, so in
// Title Case.
fn hidden_label(hidden: usize) -> String {
    format!("+{hidden} Hidden")
}

// What the held tab's card says when letting go leaves panes out of sight.
fn will_hide(panes: usize) -> Option<String> {
    match panes {
        0 => None,
        1 => Some("1 pane will hide".to_string()),
        n => Some(format!("{n} panes will hide")),
    }
}

// What the chip takes in the header, with its gap, before layout.
pub(super) fn hidden_room(frame: Frame, focused: bool) -> f32 {
    match frame.next_hidden.filter(|_| focused && frame.hidden > 0) {
        Some(_) => text_width(&hidden_label(frame.hidden), UI_AVG) + 2. * S6 + S8,
        None => 0.,
    }
}

// Whether a press at `at` in a pane without the keys gives it them: not
// on one of the `spared` buttons, which do their own thing with the keys.
fn press_takes_keys(at: Point<Pixels>, spared: &[Option<Bounds<Pixels>>]) -> bool {
    !spared.iter().flatten().any(|b| b.contains(&at))
}

// What the map in a header says: where the pane is, and how many are
// hidden.
pub(super) fn map_label(kennel: &Kennel, place: usize, hidden: usize) -> String {
    let at = format!("Pane {} of {}", place + 1, kennel.places());
    match hidden {
        0 => at,
        1 => format!("{at}. 1 is hidden until there is room."),
        n => format!("{at}. {n} are hidden until there is room."),
    }
}

// A small picture of the layout: each pane a cell, `place` filled in the
// muted text color, the focused one in the primary text color. It says
// where you are, not that anything wants you, so it spends no accent: in
// kennel's own themes the accent is the waiting color. Drawn from
// rectangles, like the status marks.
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
            let (fill, edge) = map_cell(i == place, i == focus, t);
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

// A map cell's fill and edge: the pane with the keys in the primary text
// color, the rest in the muted one, and only this header's own pane
// filled.
fn map_cell(here: bool, focused: bool, t: &Tokens) -> (Hsla, Hsla) {
    let ink = match focused {
        true => t.text_primary,
        false => t.text_muted,
    };
    let fill = match here {
        true => ink,
        false => transparent_black(),
    };
    (fill, ink)
}

#[cfg(test)]
mod tests {
    use gpui_kit::{
        Bounds, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels,
        Point, point, px, size,
    };

    use super::{Held, MIN_H, MIN_W, out_of_room, press_takes_keys};
    use crate::app::Aim;
    use crate::ui::headless::Headless;
    use kennel::spaces::{Column, Rect, fitted};

    // The layout map says where you are in text colors, never the accent,
    // and the pane with the keys stands out from the rest in every theme.
    #[test]
    fn the_layout_map_is_neutral_and_marks_the_focused_pane() {
        use super::map_cell;
        use crate::ui::color::contrast;
        use crate::ui::palettes::PALETTES;
        use crate::ui::theme::derived;
        use gpui_kit::transparent_black;
        for palette in PALETTES {
            let t = derived(palette.id);
            let id = palette.id;
            assert_eq!(map_cell(true, true, t), (t.text_primary, t.text_primary));
            assert_eq!(map_cell(true, false, t), (t.text_muted, t.text_muted));
            assert_eq!(
                map_cell(false, true, t),
                (transparent_black(), t.text_primary)
            );
            assert_eq!(
                map_cell(false, false, t),
                (transparent_black(), t.text_muted)
            );
            for here in [true, false] {
                for focused in [true, false] {
                    let (fill, edge) = map_cell(here, focused, t);
                    assert!(fill != t.accent && edge != t.accent, "{id}");
                }
            }
            let (on, off) = (
                contrast(t.text_primary, t.bg_pane),
                contrast(t.text_muted, t.bg_pane),
            );
            assert!(off >= 3., "{id}: an unfocused cell {off:.2} < 3");
            assert!(on > off, "{id}: the focused cell doesn't stand out");
        }
    }

    #[test]
    fn what_is_held_lands_on_the_panes_or_as_a_pane_on_the_list() {
        let area = Rect {
            x: 0.,
            y: 0.,
            w: 800.,
            h: 600.,
        };
        let tab = Held {
            tabs: vec![7],
            pane: false,
            at: point(px(400.), px(300.)),
            over: Some((area, (400., 300.))),
            in_list: false,
        };
        assert_eq!(
            tab.aim(),
            Some(Aim::Panes {
                area,
                at: (400., 300.)
            })
        );
        assert!(tab.chip());
        // Over the list a tab is the list's to place, with its own lifted
        // row and drop line; a pane there leaves the split.
        let in_list = Held {
            over: None,
            in_list: true,
            ..tab.clone()
        };
        assert_eq!(in_list.aim(), None);
        assert!(!in_list.chip());
        let pane = Held {
            pane: true,
            ..in_list.clone()
        };
        assert_eq!(pane.aim(), Some(Aim::Sidebar));
        assert!(pane.chip());
        // Over neither, letting go does nothing.
        let nowhere = Held {
            in_list: false,
            ..pane
        };
        assert_eq!(nowhere.aim(), None);
    }

    #[test]
    fn only_panes_left_out_for_room_count_as_hidden() {
        // Four panes, two columns of two, focus on the third.
        let columns = vec![
            Column {
                width: 0.5,
                split: Some(0.5),
            };
            2
        ];
        let rect = |w: f32, h: f32| Rect { x: 0., y: 0., w, h };
        let count = |area: Rect, zoomed: bool| {
            let shown: Vec<usize> = fitted(&columns, &[2], area, MIN_W, MIN_H, zoomed)
                .into_iter()
                .map(|(p, _)| p)
                .collect();
            out_of_room(4, 2, &shown, zoomed)
        };
        // Room for all of them: nothing hidden.
        assert_eq!(count(rect(2000., 1200.), false), (0, None));
        // Too narrow for two columns: the focused column shows, and the
        // next one out of sight after the third pane is the first.
        assert_eq!(count(rect(MIN_W * 1.5, 1200.), false), (2, Some(0)));
        // Zoomed, the others are out of sight because you asked.
        assert_eq!(count(rect(2000., 1200.), true), (0, None));
        assert_eq!(count(rect(MIN_W * 1.5, 1200.), true), (0, None));
        // Too short for two stacked panes, in a wide window.
        assert_eq!(count(rect(2000., MIN_H * 1.5), false), (2, Some(3)));
    }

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
    // (ring_holder, tabs_in_sight, close_pane_of), tabs.rs (tab_in_sight)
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
        assert!(body(code, "fn render_side_card(").contains("(index, false, Some(button), t, cx)"));
        let cards = read("cards.rs");
        let bar = body(&cards, "pub(super) fn render_state_bar(");
        assert!(bar.contains("spared.set(first.zip(children.last())"));
        let pane = read("pane.rs");
        // The card stands on the state bar's foot, not in the middle.
        assert!(body(&pane, "pub(super) fn render_pane(").contains(".child(card_dock(card))"));
        let buttons = body(&pane, "fn tab_buttons(");
        assert!(buttons.contains("closes.insert(id, bounds)"));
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
                "if self.kennel.places() < 2 {\n            cx.propagate();",
            ),
        ] {
            assert!(
                body(code, name).contains(guard),
                "{name} no longer passes the key on"
            );
        }
        // View › Zoom pane closes a sheet that gives way instead of doing
        // nothing under it.
        let zoom = body(code, "pub(super) fn zoom_pane(");
        assert!(zoom.contains("} else if self.make_way(window, cx) {"));
        assert!(!zoom.contains("self.idle()"));
        // The preview draws what letting go does: both ask Kennel with the
        // same tabs and aim, and the release is caught wherever it lands.
        assert!(
            body(code, "fn landing(")
                .contains("landing_fitted(&picked, held.aim()?, area, (MIN_W, MIN_H))")
        );
        assert!(body(code, "fn render_preview(").contains("match self.landing(area) {"));
        let go = body(code, "pub(super) fn let_go(");
        assert!(go.contains("let picked = self.held_tabs_of(&held);"));
        assert!(go.contains("if let Some(aim) = held.aim() {"));
        assert!(go.contains("self.kennel.land(&picked, aim)"));
        assert!(body(code, "fn let_go_watch(").contains("phase == DispatchPhase::Capture"));
        assert!(body(code, "pub(super) fn render_panes(").contains("self.let_go_watch(cx)"));
        // What is seen goes by what is drawn, not by what is in the layout.
        let workspace = read("workspace.rs");
        assert!(workspace.contains("this.held_moved(tabs, false, e.event.position, e.bounds"));
        assert!(workspace.contains("this.held_moved(vec![id], true, e.event.position, e.bounds"));
        assert!(workspace.contains("let on_screen = self.kennel.tabs_in_sight();"));
        let tabs = read("tabs.rs");
        assert!(
            body(&tabs, "fn notify_news(").contains("in_sight: tab_in_sight(&self.kennel, id),")
        );
    }

    // Shell tabs in folders that aren't there: opened, they start nothing.
    fn sleeping(name: &str) -> kennel::state::TabSpec {
        kennel::state::TabSpec {
            name: Some(name.to_string()),
            cwd: format!("/nonexistent/{name}").into(),
            provider: kennel::provider::Provider::Shell,
            session: None,
            folder: None,
            above: None,
            agent: None,
            note: None,
            pinned: false,
            screen: None,
            brake: None,
            forked_from: None,
            not_run: None,
            workspace: None,
            pane: None,
            account: None,
            chosen_account: None,
            resume: None,
        }
    }

    // api and web, web open, and where api's row is and a point `x` of the
    // way across the pane, halfway down.
    fn api_and_web(h: &mut Headless, x: f32) -> ((u64, u64), Point<Pixels>, Point<Pixels>) {
        let (api, web) = h.window.update(|this, window, cx| {
            let a = this.kennel.insert(sleeping("api"), None);
            let b = this.kennel.insert(sleeping("web"), None);
            this.show(b, window, cx);
            (this.kennel.tabs[a].id, this.kennel.tabs[b].id)
        });
        h.window.draw();
        ((api, web), row_of(h, api), pane_at(h, x))
    }

    fn row_of(h: &mut Headless, id: u64) -> Point<Pixels> {
        h.read(|this, _, _| {
            let list = this.sidebar.list.get().expect("the sidebar is drawn");
            let index = this.kennel.index_of(id).unwrap();
            let placed = (this.rows().into_iter())
                .find(|p| p.row == crate::ui::sidebar::Row::Tab(index))
                .expect("the tab has a row");
            point(
                list.origin.x + list.size.width / 2.,
                list.origin.y + placed.top + placed.height / 2.,
            )
        })
    }

    fn pane_at(h: &mut Headless, x: f32) -> Point<Pixels> {
        h.read(|this, _, _| {
            let area = this.panes.area.get().expect("the panes are drawn");
            point(
                area.origin.x + area.size.width * x,
                area.origin.y + area.size.height / 2.,
            )
        })
    }

    fn held(position: Point<Pixels>) -> MouseMoveEvent {
        MouseMoveEvent {
            position,
            pressed_button: Some(MouseButton::Left),
            modifiers: Modifiers::default(),
        }
    }

    // A press at `at` and moves until the row lifts.
    fn lift(h: &mut Headless, at: Point<Pixels>) -> Point<Pixels> {
        h.window.simulate_mouse_move(at);
        h.window.simulate_event(MouseDownEvent {
            button: MouseButton::Left,
            position: at,
            modifiers: Modifiers::default(),
            click_count: 1,
            first_mouse: false,
        });
        h.window.draw();
        let mut now = at;
        for _ in 0..4 {
            now += point(px(0.), px(2.));
            h.window.simulate_event(held(now));
            h.window.draw();
        }
        assert!(h.read(|_, _, cx| cx.has_active_drag()), "the row lifts");
        now
    }

    // What is held goes from `from` to `to` in a few moves.
    fn carry(h: &mut Headless, from: Point<Pixels>, to: Point<Pixels>) {
        for step in 1..=4 {
            h.window
                .simulate_event(held(from + (to - from) * (step as f32 / 4.)));
            h.window.draw();
        }
    }

    fn let_go(h: &mut Headless, at: Point<Pixels>) {
        h.window.simulate_event(MouseUpEvent {
            button: MouseButton::Left,
            position: at,
            modifiers: Modifiers::default(),
            click_count: 1,
        });
        h.window.draw();
    }

    fn shown_ids(h: &mut Headless) -> Vec<u64> {
        h.read(|this, _, _| {
            let layout = this.kennel.shown().expect("a layout");
            (layout.shown.iter())
                .map(|&i| this.kennel.tabs[i].id)
                .collect()
        })
    }

    fn open_id(h: &mut Headless) -> Option<u64> {
        h.read(|this, _, _| this.kennel.tab().map(|t| t.id))
    }

    // The press on api's row opens it in web's place; carried onto the
    // right half of the pane, web comes back and api lands beside it.
    #[test]
    fn a_row_dropped_on_the_open_tabs_pane_opens_beside_it() {
        let mut h = Headless::new();
        let ((api, web), row, pane) = api_and_web(&mut h, 0.85);
        let lifted = lift(&mut h, row);
        carry(&mut h, lifted, pane);
        assert_eq!(
            shown_ids(&mut h),
            vec![web],
            "web is back while api is held"
        );
        let_go(&mut h, pane);
        assert_eq!(shown_ids(&mut h), vec![web, api]);
        assert_eq!(open_id(&mut h), Some(api));
    }

    // Let go in the list, the press stands: api is open, alone.
    #[test]
    fn a_row_let_go_in_the_list_stays_open() {
        let mut h = Headless::new();
        let ((api, _), row, _) = api_and_web(&mut h, 0.85);
        let lifted = lift(&mut h, row);
        let to = row + point(px(0.), px(40.));
        carry(&mut h, lifted, to);
        let_go(&mut h, to);
        assert_eq!(shown_ids(&mut h), vec![api]);
    }

    // Over the panes and back to the list: api is open again once it is
    // over the list, as if it had never left.
    #[test]
    fn a_row_carried_back_to_the_list_is_open_again() {
        let mut h = Headless::new();
        let ((api, web), row, pane) = api_and_web(&mut h, 0.85);
        let lifted = lift(&mut h, row);
        carry(&mut h, lifted, pane);
        assert_eq!(shown_ids(&mut h), vec![web]);
        let to = row + point(px(0.), px(40.));
        carry(&mut h, pane, to);
        assert_eq!(shown_ids(&mut h), vec![api]);
        let_go(&mut h, to);
        assert_eq!(shown_ids(&mut h), vec![api]);
        assert_eq!(open_id(&mut h), Some(api));
    }

    // web and docs side by side, docs with the keys. The press on api's row
    // opens it in docs's pane; over the panes docs is back, and api let go
    // on the middle of web's pane takes web's place.
    #[test]
    fn a_row_dropped_on_a_split_keeps_the_pane_its_press_took() {
        let mut h = Headless::new();
        let ((api, web), _, right) = api_and_web(&mut h, 0.85);
        let docs = h.window.update(|this, window, cx| {
            let d = this.kennel.insert(sleeping("docs"), None);
            let w = this.kennel.index_of(web).unwrap();
            this.show(w, window, cx);
            this.kennel.tabs[d].id
        });
        h.window.draw();
        let docs_row = row_of(&mut h, docs);
        let lifted = lift(&mut h, docs_row);
        carry(&mut h, lifted, right);
        let_go(&mut h, right);
        assert_eq!(shown_ids(&mut h), vec![web, docs]);
        assert_eq!(open_id(&mut h), Some(docs));
        let row = row_of(&mut h, api);
        let left = pane_at(&mut h, 0.25);
        let lifted = lift(&mut h, row);
        assert_eq!(
            shown_ids(&mut h),
            vec![web, api],
            "the press took docs's pane"
        );
        carry(&mut h, lifted, left);
        assert_eq!(shown_ids(&mut h), vec![web, docs]);
        let_go(&mut h, left);
        assert_eq!(shown_ids(&mut h), vec![api, docs]);
        assert_eq!(open_id(&mut h), Some(api));
    }

    // The tabs drawn in a pane, left to right.
    fn drawn_ids(h: &mut Headless) -> Vec<u64> {
        h.read(|this, _, _| this.kennel.drawn.clone())
    }

    // A tab's row carried onto a point `x` of the way across the panes and
    // let go there.
    fn drop_row(h: &mut Headless, id: u64, x: f32) {
        let row = row_of(h, id);
        let to = pane_at(h, x);
        let lifted = lift(h, row);
        carry(h, lifted, to);
        let_go(h, to);
    }

    fn resize(h: &mut Headless, w: f32) {
        h.resize(size(px(w), px(800.)));
    }

    // A laptop's window, the sidebar docked: a tab dropped beside the one
    // pane shows beside it.
    #[test]
    fn a_drop_on_one_pane_in_a_laptop_window_shows_both() {
        let mut h = Headless::new();
        resize(&mut h, 1280.);
        let ((api, web), _, _) = api_and_web(&mut h, 0.85);
        drop_row(&mut h, api, 0.85);
        assert_eq!(shown_ids(&mut h), vec![web, api]);
        assert_eq!(drawn_ids(&mut h), vec![web, api]);
    }

    // A second drop on api's pane makes three columns, which a window 1280
    // wide has no room for: docs, just dropped, and api, which had the keys
    // and was dropped on, stay; web hides, and says so before the drop and
    // after it. A wider window brings it back, and the chip brings it in.
    #[test]
    fn a_drop_that_leaves_no_room_hides_the_pane_furthest_from_it() {
        let mut h = Headless::new();
        resize(&mut h, 1280.);
        let ((api, web), _, _) = api_and_web(&mut h, 0.85);
        drop_row(&mut h, api, 0.85);
        let docs = h.window.update(|this, window, cx| {
            let d = this.kennel.insert(sleeping("docs"), None);
            let a = this.kennel.index_of(api).unwrap();
            this.show(a, window, cx);
            this.kennel.tabs[d].id
        });
        h.window.draw();
        let row = row_of(&mut h, docs);
        let to = pane_at(&mut h, 0.9);
        let lifted = lift(&mut h, row);
        carry(&mut h, lifted, to);
        assert_eq!(
            h.read(|this, _, _| this.panes.will_hide),
            1,
            "the preview says a pane will hide"
        );
        let_go(&mut h, to);
        assert_eq!(shown_ids(&mut h), vec![web, api, docs]);
        assert_eq!(open_id(&mut h), Some(docs));
        assert_eq!(drawn_ids(&mut h), vec![api, docs]);
        let frame = h.read(|this, _, _| this.panes.frame.expect("a split"));
        assert_eq!((frame.hidden, frame.next_hidden), (1, Some(web)));
        // Wide enough for three: all of them.
        resize(&mut h, 1600.);
        assert_eq!(drawn_ids(&mut h), vec![web, api, docs]);
        // Back to 1280, the chip's press brings web in beside docs, which
        // had the keys.
        resize(&mut h, 1280.);
        assert_eq!(drawn_ids(&mut h), vec![api, docs]);
        h.window
            .update(|this, window, cx| this.focus_pane_by_press(web, window, cx));
        h.window.draw();
        assert_eq!(open_id(&mut h), Some(web));
        assert_eq!(drawn_ids(&mut h), vec![web, docs]);
    }

    // esc over the panes leaves what is on screen: web, which the press
    // had replaced. With sleeping tabs hidden, api, seen now and no longer
    // open, keeps its row while it is held.
    #[test]
    fn esc_over_the_panes_leaves_the_tab_that_was_open() {
        let mut h = Headless::new();
        let ((api, web), row, pane) = api_and_web(&mut h, 0.85);
        let hidden = |h: &mut Headless| {
            h.read(|this, _, _| this.kennel.hidden(this.kennel.index_of(api).unwrap()))
        };
        h.window.update(|this, _, _| {
            this.kennel.hide_asleep = true;
            let index = this.kennel.index_of(api).unwrap();
            this.kennel.tabs[index].unseen = true;
        });
        h.window.draw();
        assert!(!hidden(&mut h), "unseen, api has a row");
        let lifted = lift(&mut h, row);
        carry(&mut h, lifted, pane);
        assert_eq!(shown_ids(&mut h), vec![web]);
        assert!(!hidden(&mut h), "api keeps its row while it is held");
        h.window.simulate_keystroke("escape");
        h.window.draw();
        assert!(
            !h.read(|_, _, cx| cx.has_active_drag()),
            "esc ends the drag"
        );
        assert_eq!(shown_ids(&mut h), vec![web]);
        assert_eq!(open_id(&mut h), Some(web));
    }
}
