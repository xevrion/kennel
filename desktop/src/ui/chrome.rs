// The window's chrome round the panes: the title bar's drag, and the island
// the pane area sits on, ISLAND_GAP clear of the window's edges and of the
// docked sidebar, so the pane reads as one raised surface on the chrome
// instead of a region ruled off by lines.

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::style::px;
use super::style::{ISLAND_GAP, R_PANE};
use super::theme::{Elevation, Tokens};
use super::workspace::Workspace;

// A press on the title bar's empty part arms a move, and the window moves
// on the first move after it while the button is still down. Moving on the
// press itself would hand every click there to the system's drag loop
// (AppKit's keeps the mouse until the button is let go), so a click would
// never be only a click. The second press of a double click does what one
// on the system's title bar does instead, and moves nothing.
#[derive(Default)]
pub struct TitlePress {
    armed: bool,
}

impl TitlePress {
    // A press on the title bar, the `clicks`th in a row. Says whether it
    // is a double click.
    pub fn press(&mut self, clicks: usize) -> bool {
        self.armed = clicks == 1;
        clicks == 2
    }

    // A press anywhere else, which a later move must not take for one on
    // the title bar.
    pub fn elsewhere(&mut self) {
        self.armed = false;
    }

    // Whether this move starts the window's: the first after an armed
    // press, with the left button still held and nothing of kennel's
    // (a tab, a pane, a divider) being dragged. Any move disarms it.
    pub fn moved(&mut self, left_held: bool, dragging: bool) -> bool {
        std::mem::take(&mut self.armed) && left_held && !dragging
    }
}

// `el` is part of the title bar: a press there moves the window once the
// pointer moves, and a double click does what the system's title bar does.
// Only for parts with nothing to click: on Windows the system takes every
// press in a drag area, so one under a button would swallow its clicks.
pub(super) fn moves_window(el: Stateful<Div>, cx: &mut Context<Workspace>) -> Stateful<Div> {
    el.window_control_area(WindowControlArea::Drag)
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, e: &MouseDownEvent, window, _| {
                if this.title_press.press(e.click_count) {
                    crate::platform::window::double_click_title(window, e.position);
                }
            }),
        )
}

// On the window's root: every press disarms the title bar's first (the
// capture phase runs before the title bar's own handler arms it again), and
// the first move after an armed one starts the window's move.
pub(super) fn watch_title_press(root: Stateful<Div>, cx: &mut Context<Workspace>) -> Stateful<Div> {
    root.capture_any_mouse_down(cx.listener(|this, _, _, _| this.title_press.elsewhere()))
        .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, window, cx| {
            let held = e.pressed_button == Some(MouseButton::Left);
            if this.title_press.moved(held, cx.has_active_drag()) {
                window.start_window_move();
            }
        }))
}

// The design px the pane area gives up across the window: the docked
// sidebar (`sidebar`, its width) with the gap after it, and the gaps at the
// island's sides.
pub fn across(sidebar: Option<f32>) -> f32 {
    match sidebar {
        Some(width) => width + 2. * ISLAND_GAP,
        None => 2. * ISLAND_GAP,
    }
}

// And down it: the gaps above and below the island.
pub const DOWN: f32 = 2. * ISLAND_GAP;

// Where the island starts from the window's content edge, in design px.
pub fn island_left(sidebar: Option<f32>) -> f32 {
    sidebar.map_or(ISLAND_GAP, |width| width + ISLAND_GAP)
}

// The pane area on its island. `docked`: the docked sidebar is drawn beside
// it, and the gap after the sidebar (its resize handle) is the island's
// left gutter. `width` fixes the island's width while the sidebar slides,
// as render_panes does. `title_bar`: the gap above the island is part of
// the title bar, as the headers beside it are.
pub(super) fn island(
    panes: AnyElement,
    docked: bool,
    width: Option<Pixels>,
    title_bar: bool,
    t: &Tokens,
    cx: &mut Context<Workspace>,
) -> Div {
    let sized = |el: Div| match width {
        Some(_) => el.flex_none(),
        None => el.flex_1(),
    };
    let gap = px(ISLAND_GAP);
    sized(div())
        .relative()
        .flex()
        .min_w_0()
        .h_full()
        .pt(gap)
        .pb(gap)
        .pr(gap)
        .when(!docked, |el| el.pl(gap))
        .child(
            sized(div())
                .flex()
                .min_w_0()
                .h_full()
                .rounded(px(R_PANE))
                .bg(t.bg_pane)
                // Only the layers outside it: the panes cover it edge to
                // edge, and in the dark the chrome round it is darker
                // still, so its own plane is its edge.
                .shadow(t.outer_shadow(Elevation::Raised))
                .child(panes),
        )
        .when(title_bar, |el| {
            el.child(moves_window(
                div()
                    .id("island-top")
                    .absolute()
                    .top_0()
                    .left_0()
                    .right_0()
                    .h(gap),
                cx,
            ))
        })
}

#[cfg(test)]
mod tests {
    use super::{DOWN, TitlePress, across, island_left};
    use crate::ui::style::ISLAND_GAP;

    #[test]
    fn a_click_on_the_title_bar_never_moves_the_window() {
        let mut press = TitlePress::default();
        assert!(!press.press(1));
        // Let go without moving, then a move with no button held.
        assert!(!press.moved(false, false));
        // A press elsewhere, then a drag from it: not the title bar's.
        assert!(!press.press(1));
        press.elsewhere();
        assert!(!press.moved(true, false));
    }

    #[test]
    fn a_drag_from_the_title_bar_moves_it_once() {
        let mut press = TitlePress::default();
        press.press(1);
        assert!(press.moved(true, false));
        assert!(!press.moved(true, false));
        // Not while a tab or a divider is being dragged.
        press.press(1);
        assert!(!press.moved(true, true));
    }

    #[test]
    fn a_double_click_says_so_and_arms_nothing() {
        let mut press = TitlePress::default();
        press.press(1);
        assert!(press.press(2));
        assert!(!press.moved(true, false));
        assert!(!press.press(3));
        assert!(!press.moved(true, false));
    }

    #[test]
    fn the_island_keeps_its_gaps_round_it() {
        // Docked: the sidebar, the gap after it and the one at the right.
        assert_eq!(across(Some(240.)), 240. + 2. * ISLAND_GAP);
        assert_eq!(across(None), 2. * ISLAND_GAP);
        assert_eq!(DOWN, 2. * ISLAND_GAP);
        assert_eq!(island_left(Some(240.)), 240. + ISLAND_GAP);
        assert_eq!(island_left(None), ISLAND_GAP);
    }
}
