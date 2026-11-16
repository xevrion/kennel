//! The frame kennel draws itself where the compositor leaves that to the
//! app (GNOME on Wayland): a margin the compositor counts as outside the
//! window (`set_client_inset`), where the shadow falls and the pointer
//! resizes, then a one-pixel edge, and the window buttons the desktop's
//! layout asks for. Plain gpui with the colors passed in, so every system
//! builds and tests it; only Linux's window.rs uses it, since only there
//! does GPUI hand the decorations to the app.

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

// The margin for the shadow and the resize zones, in window pixels: wide
// enough that the pointer finds an edge without hunting for one pixel.
pub const INSET: f32 = 10.;

// What the frame takes from the theme: the edge, and the shadow's color at
// its darkest, which `lift` spreads across the margin.
#[derive(Clone)]
pub struct FrameLook {
    pub edge: Hsla,
    pub shadow: Hsla,
}

// The window's shadow, sized to the margin it falls in. GPUI takes a blur
// radius as the Gaussian's sigma and draws out to three of them, so a third
// of the margin fades out by the margin's outer edge; with no offset it is
// even all round. A dialog's long, dropped shadow would still be dark there
// and end in a hard gray band, since the surface stops at the margin.
pub fn lift(ink: Hsla) -> Vec<BoxShadow> {
    vec![BoxShadow {
        color: ink,
        offset: point(px(0.), px(0.)),
        blur_radius: px(INSET / 3.),
        spread_radius: px(0.),
        inset: false,
    }]
}

// The margin on each side of a window kennel frames: none on a tiled side,
// where the window meets the screen's edge or another window.
pub fn margins_for(tiling: Tiling) -> Edges<Pixels> {
    let side = |tiled: bool| if tiled { px(0.) } else { px(INSET) };
    Edges {
        top: side(tiling.top),
        right: side(tiling.right),
        bottom: side(tiling.bottom),
        left: side(tiling.left),
    }
}

// The margin `frame` leaves around the content of `window`, which the
// views take off the viewport when they size themselves to the pane, and
// keep menus clear of. None where the compositor draws the frame.
pub fn margins(window: &Window) -> Edges<Pixels> {
    match window.window_decorations() {
        Decorations::Client { tiling } => margins_for(tiling),
        Decorations::Server => Edges::default(),
    }
}

// The resize edge last painted under the pointer, so a move that crosses
// into another zone, and only such a move, redraws to change the cursor.
struct UnderPointer(Option<ResizeEdge>);

impl Global for UnderPointer {}

// `content` inside the frame, or as it is when the compositor draws one.
pub fn frame(window: &mut Window, look: FrameLook, content: AnyElement) -> AnyElement {
    let Decorations::Client { tiling } = window.window_decorations() else {
        return content;
    };
    let inset = px(INSET);
    window.set_client_inset(inset);
    let edge_at = move |position: Point<Pixels>, window: &Window| {
        resize_edge(position, window.viewport_size(), inset, tiling)
    };
    let margin = margins_for(tiling);
    div()
        .id("window-frame")
        .relative()
        .size_full()
        .pt(margin.top)
        .pb(margin.bottom)
        .pl(margin.left)
        .pr(margin.right)
        // Moves over the content bubble up to here too, so the one that
        // leaves a zone redraws and the arrow goes. Nothing inside may stop
        // them, or the arrow stays over the content until the next redraw.
        .on_mouse_move(move |e, window, cx| {
            let edge = edge_at(e.position, window);
            if cx.try_global::<UnderPointer>().map(|under| under.0) != Some(edge) {
                window.refresh();
            }
        })
        .on_mouse_down(MouseButton::Left, move |e, window, _| {
            if let Some(edge) = edge_at(e.position, window) {
                window.start_window_resize(edge);
            }
        })
        .child(
            div()
                .size_full()
                .border_color(look.edge)
                .when(!tiling.top, |el| el.border_t_1())
                .when(!tiling.bottom, |el| el.border_b_1())
                .when(!tiling.left, |el| el.border_l_1())
                .when(!tiling.right, |el| el.border_r_1())
                .when(!tiling.is_tiled(), |el| el.shadow(lift(look.shadow)))
                .child(content),
        )
        .child(
            canvas(
                |_, window, _| {
                    let all = Bounds::new(Point::default(), window.viewport_size());
                    window.insert_hitbox(all, HitboxBehavior::Normal)
                },
                move |_, hitbox, window, cx| {
                    let edge = edge_at(window.mouse_position(), window);
                    cx.set_global(UnderPointer(edge));
                    if let Some(edge) = edge {
                        window.set_cursor_style(cursor(edge), &hitbox);
                    }
                },
            )
            .absolute()
            .size_full(),
        )
        .into_any_element()
}

fn cursor(edge: ResizeEdge) -> CursorStyle {
    match edge {
        ResizeEdge::Top | ResizeEdge::Bottom => CursorStyle::ResizeUpDown,
        ResizeEdge::Left | ResizeEdge::Right => CursorStyle::ResizeLeftRight,
        ResizeEdge::TopLeft | ResizeEdge::BottomRight => CursorStyle::ResizeUpLeftDownRight,
        ResizeEdge::TopRight | ResizeEdge::BottomLeft => CursorStyle::ResizeUpRightDownLeft,
    }
}

// Which edge a press at `at` resizes in a window of `size` with `inset` of
// margin, or None inside it. Corners reach half the margin further along
// each edge, so they are as easy to catch as an edge, but never into the
// content: this frame's handler is the outermost one, so a press there
// would reach the terminal first and also start a resize, leaving it a
// selection drag that never sees its mouse up. A tiled side has no margin
// and does not resize.
pub fn resize_edge(
    at: Point<Pixels>,
    size: Size<Pixels>,
    inset: Pixels,
    tiling: Tiling,
) -> Option<ResizeEdge> {
    let corner = inset * 1.5;
    let (top, near_top) = (!tiling.top && at.y < inset, !tiling.top && at.y < corner);
    let (bottom, near_bottom) = (
        !tiling.bottom && at.y > size.height - inset,
        !tiling.bottom && at.y > size.height - corner,
    );
    let (left, near_left) = (!tiling.left && at.x < inset, !tiling.left && at.x < corner);
    let (right, near_right) = (
        !tiling.right && at.x > size.width - inset,
        !tiling.right && at.x > size.width - corner,
    );
    let corner_edge = if (top && near_left) || (left && near_top) {
        Some(ResizeEdge::TopLeft)
    } else if (top && near_right) || (right && near_top) {
        Some(ResizeEdge::TopRight)
    } else if (bottom && near_left) || (left && near_bottom) {
        Some(ResizeEdge::BottomLeft)
    } else if (bottom && near_right) || (right && near_bottom) {
        Some(ResizeEdge::BottomRight)
    } else {
        None
    };
    if corner_edge.is_some() {
        return corner_edge;
    }
    if !tiling.top && at.y < inset {
        Some(ResizeEdge::Top)
    } else if !tiling.bottom && at.y > size.height - inset {
        Some(ResizeEdge::Bottom)
    } else if !tiling.left && at.x < inset {
        Some(ResizeEdge::Left)
    } else if !tiling.right && at.x > size.width - inset {
        Some(ResizeEdge::Right)
    } else {
        None
    }
}

// The window buttons to draw at the header's start and at its end: the
// desktop's layout where it gives one (GNOME's default is close alone, on
// the right, and people move them left), else minimize, maximize and close
// on the right. A button the compositor can't do is left out.
pub fn buttons(
    layout: Option<WindowButtonLayout>,
    can: WindowControls,
) -> (Vec<WindowButton>, Vec<WindowButton>) {
    let works = |button: &WindowButton| match button {
        WindowButton::Minimize => can.minimize,
        WindowButton::Maximize => can.maximize,
        WindowButton::Close => true,
    };
    let side = |side: &[Option<WindowButton>]| -> Vec<WindowButton> {
        side.iter().flatten().copied().filter(works).collect()
    };
    match layout {
        Some(layout) => (side(&layout.left), side(&layout.right)),
        None => (
            Vec::new(),
            [
                WindowButton::Minimize,
                WindowButton::Maximize,
                WindowButton::Close,
            ]
            .into_iter()
            .filter(works)
            .collect(),
        ),
    }
}

#[cfg(test)]
mod tests {
    // Not super::*: that brings in GPUI's own test attribute.
    use super::{INSET, buttons, lift, margins_for, resize_edge};
    use gpui_kit::{
        Pixels, ResizeEdge, Size, Tiling, WindowButton, WindowButtonLayout, WindowControls, black,
        point, px,
    };

    const SIZE: Size<Pixels> = Size {
        width: px(800.),
        height: px(600.),
    };

    fn at(x: f32, y: f32) -> Option<ResizeEdge> {
        resize_edge(point(px(x), px(y)), SIZE, px(INSET), Tiling::default())
    }

    #[test]
    fn the_margin_resizes_and_the_inside_does_not() {
        assert_eq!(at(400., 300.), None);
        assert_eq!(at(400., 20.), None);
        assert_eq!(at(400., 4.), Some(ResizeEdge::Top));
        assert_eq!(at(400., 596.), Some(ResizeEdge::Bottom));
        assert_eq!(at(4., 300.), Some(ResizeEdge::Left));
        assert_eq!(at(796., 300.), Some(ResizeEdge::Right));
    }

    #[test]
    fn corners_reach_a_little_further_along_the_edges() {
        assert_eq!(at(12., 4.), Some(ResizeEdge::TopLeft));
        assert_eq!(at(4., 12.), Some(ResizeEdge::TopLeft));
        assert_eq!(at(788., 4.), Some(ResizeEdge::TopRight));
        assert_eq!(at(4., 588.), Some(ResizeEdge::BottomLeft));
        assert_eq!(at(796., 596.), Some(ResizeEdge::BottomRight));
        assert_eq!(at(796., 588.), Some(ResizeEdge::BottomRight));
        assert_eq!(at(16., 4.), Some(ResizeEdge::Top));
    }

    #[test]
    fn no_corner_reaches_into_the_content() {
        // Just inside the edge at each corner, where the terminal and the
        // headers take presses of their own.
        assert_eq!(at(12., 12.), None);
        assert_eq!(at(788., 12.), None);
        assert_eq!(at(12., 588.), None);
        assert_eq!(at(788., 588.), None);
        for x in (10..790).step_by(5) {
            for y in (10..590).step_by(5) {
                assert_eq!(at(x as f32, y as f32), None, "{x}, {y}");
            }
        }
    }

    #[test]
    fn a_tiled_side_does_not_resize() {
        let tiled = Tiling {
            left: true,
            top: true,
            ..Tiling::default()
        };
        let at = |x, y| resize_edge(point(px(x), px(y)), SIZE, px(INSET), tiled);
        assert_eq!(at(4., 300.), None);
        assert_eq!(at(400., 4.), None);
        assert_eq!(at(4., 4.), None);
        assert_eq!(at(4., 596.), Some(ResizeEdge::Bottom));
        assert_eq!(at(796., 4.), Some(ResizeEdge::Right));
        assert_eq!(
            resize_edge(point(px(4.), px(4.)), SIZE, px(INSET), Tiling::tiled()),
            None
        );
    }

    #[test]
    fn the_shadow_fades_out_inside_the_margin() {
        let ink = black().opacity(0.3);
        let layers = lift(ink);
        assert!(!layers.is_empty());
        for layer in layers {
            // GPUI draws a shadow out to three times its blur radius, plus
            // its offset and spread: all of that has to fit in the margin,
            // or the surface's edge cuts it off in a hard line.
            let reach = 3. * f32::from(layer.blur_radius)
                + f32::from(layer.spread_radius)
                + f32::from(layer.offset.x)
                    .abs()
                    .max(f32::from(layer.offset.y).abs());
            assert!(
                reach <= INSET,
                "reaches {reach} px into a {INSET} px margin"
            );
            assert_eq!(layer.offset, point(px(0.), px(0.)), "even all round");
            assert!(!layer.inset);
            assert_eq!(layer.color, ink);
        }
    }

    #[test]
    fn a_tiled_side_has_no_margin() {
        let all = margins_for(Tiling::default());
        assert_eq!([all.top, all.right, all.bottom, all.left], [px(INSET); 4]);
        let tiled = margins_for(Tiling {
            left: true,
            top: true,
            ..Tiling::default()
        });
        assert_eq!(
            [tiled.top, tiled.right, tiled.bottom, tiled.left],
            [px(0.), px(INSET), px(INSET), px(0.)]
        );
        let none = margins_for(Tiling::tiled());
        assert_eq!([none.top, none.right, none.bottom, none.left], [px(0.); 4]);
    }

    #[test]
    fn buttons_follow_the_desktops_layout() {
        let all = WindowControls::default();
        let close = |left: bool| {
            let mut layout = WindowButtonLayout {
                left: Default::default(),
                right: Default::default(),
            };
            let side = if left {
                &mut layout.left
            } else {
                &mut layout.right
            };
            side[0] = Some(WindowButton::Close);
            layout
        };
        assert_eq!(
            buttons(Some(close(false)), all),
            (vec![], vec![WindowButton::Close])
        );
        assert_eq!(
            buttons(Some(close(true)), all),
            (vec![WindowButton::Close], vec![])
        );
        assert_eq!(
            buttons(None, all),
            (
                vec![],
                vec![
                    WindowButton::Minimize,
                    WindowButton::Maximize,
                    WindowButton::Close
                ]
            )
        );
    }

    #[test]
    fn a_button_the_compositor_cant_do_is_left_out() {
        let no_maximize = WindowControls {
            maximize: false,
            ..WindowControls::default()
        };
        assert_eq!(
            buttons(None, no_maximize).1,
            vec![WindowButton::Minimize, WindowButton::Close]
        );
    }
}
