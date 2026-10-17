use std::time::{Duration, Instant};

use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::vte::ansi::CursorShape;
use gpui_kit::*;
use kennel::term::Mouse;

use super::TerminalView;
use super::blocks;
use super::find::Hit;
use super::layout::{self, BgRect, BlockCell, CursorLayout, Segment};
use super::metrics::{Geometry, PAD_X, PAD_Y};
use crate::ui::style::{R_SM, S2, S8, S12};
use crate::ui::theme;

const CURSOR_STROKE: Pixels = px(2.);
const BADGE_FONT_SIZE: Pixels = px(12.);
const BADGE_HEIGHT: Pixels = px(22.);

// The overlay scrollbar: a 6 px thumb 2 px in from the right edge, shown
// while the view scrolls and a moment after, or while the pointer is within
// the right 12 px. It floats over the grid and never takes a column from it.
const BAR_WIDTH: Pixels = px(6.);
const BAR_INSET: Pixels = px(S2);
const BAR_ZONE: Pixels = px(S12);
const BAR_MIN: Pixels = px(24.);
const BAR_LINGER: Duration = Duration::from_millis(800);

#[derive(Default)]
pub struct Bar {
    // How many lines sit above the view while it is scrolled back, None at
    // the bottom. Output arriving while scrolled back moves the scrollback
    // and the view together, so this stays put and the bar stays hidden.
    at: Option<usize>,
    // Shown until then after the view last moved.
    until: Option<Instant>,
    // The pointer is along the right edge, and over the thumb itself.
    near: bool,
    on_thumb: bool,
    thumb: Option<Bounds<Pixels>>,
    // One redraw when the bar is due to hide; nothing ticks meanwhile.
    _hide: Option<Task<()>>,
}

struct Thumb {
    bounds: Bounds<Pixels>,
    color: Hsla,
}

pub struct TermElement {
    view: Entity<TerminalView>,
}

impl TermElement {
    pub fn new(view: Entity<TerminalView>) -> TermElement {
        TermElement { view }
    }
}

impl IntoElement for TermElement {
    type Element = TermElement;

    fn into_element(self) -> TermElement {
        self
    }
}

struct Line {
    origin: Point<Pixels>,
    shaped: ShapedLine,
}

struct Cursor {
    shape: CursorShape,
    bounds: Bounds<Pixels>,
    color: Hsla,
    glyph: Option<Line>,
}

struct Badge {
    bounds: Bounds<Pixels>,
    text: Line,
    bg: Hsla,
    border: Hsla,
}

struct Preedit {
    bounds: Bounds<Pixels>,
    text: Line,
}

pub struct Prepaint {
    hitbox: Hitbox,
    geometry: Geometry,
    background: Hsla,
    mouse_mode: bool,
    bgs: Vec<BgRect>,
    blocks: Vec<BlockCell>,
    lines: Vec<Line>,
    cursor: Option<Cursor>,
    preedit: Option<Preedit>,
    badge: Option<Badge>,
    // The hovered link's cells, as (row, first col, last col), underlined
    // in link_color. Empty when no link is hovered.
    link: Vec<(u16, u16, u16)>,
    link_color: Hsla,
    // Find's other matches on screen, tinted under the text; the current
    // one is part of the grid's own backgrounds.
    hits: Vec<Hit>,
    hit_color: Hsla,
    thumb: Option<Thumb>,
}

impl Element for TermElement {
    type RequestLayoutState = ();
    type PrepaintState = Prepaint;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = relative(1.).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Prepaint {
        let (geometry, thumb) = self.view.update(cx, |view, cx| {
            let geometry = view.prepare(bounds, window, cx);
            (geometry, view.scrollbar(bounds, cx))
        });
        let hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal);
        let view = self.view.read(cx);
        let (current, hits): (Vec<Hit>, Vec<Hit>) =
            view.hits().into_iter().partition(|h| h.current);
        let grid = layout::build(
            view.screen.content(),
            &view.palette,
            &view.font,
            view.focused(window),
            &current,
        );
        let text = window.text_system().clone();
        let font_size = view.font.size;
        let shape_segment = |segment: Segment| shape(&text, segment, &geometry, font_size);
        let lines = grid.segments.into_iter().map(shape_segment).collect();
        let cursor = grid.cursor.map(|c| cursor(c, &geometry, shape_segment));
        let preedit = preedit(view, &text, &geometry);
        let badge = badge(view.screen.scrolled(), bounds, &text, view.font.get(0), cx)
            .filter(|_| !view.find_open());
        let link = view
            .hover_link
            .as_ref()
            .map(|link| link.spans.clone())
            .unwrap_or_default();
        let tokens = theme::tokens(cx);
        Prepaint {
            link,
            link_color: tokens.accent,
            hits,
            hit_color: tokens.terminal.find_match,
            thumb,
            hitbox,
            geometry,
            background: view.palette.background(),
            mouse_mode: view.screen.modes().mouse != Mouse::Off,
            bgs: grid.bgs,
            blocks: grid.blocks,
            lines,
            cursor,
            preedit,
            badge,
        }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        state: &mut Prepaint,
        window: &mut Window,
        cx: &mut App,
    ) {
        let focus = self.view.read(cx).focus.clone();
        window.handle_input(
            &focus,
            ElementInputHandler::new(bounds, self.view.clone()),
            cx,
        );
        let pointer = if !state.link.is_empty() {
            CursorStyle::PointingHand
        } else if state.mouse_mode {
            CursorStyle::Arrow
        } else {
            CursorStyle::IBeam
        };
        window.set_cursor_style(pointer, &state.hitbox);
        self.listen(&state.hitbox, bounds, window);

        let g = state.geometry;
        let line_h = g.metrics.line_h;
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            window.paint_quad(fill(bounds, state.background));
            for bg in &state.bgs {
                window.paint_quad(fill(g.cell_bounds(bg.col, bg.row, bg.cells), bg.color));
            }
            for block in &state.blocks {
                paint_block(block, &g, window);
            }
            // See-through, so the text's own colors still read on top.
            for hit in &state.hits {
                let cells = g.cell_bounds(hit.first, hit.row, hit.last - hit.first + 1);
                window.paint_quad(fill(cells, state.hit_color));
            }
            for line in &state.lines {
                line.paint(line_h, window, cx);
            }
            for &(row, first, last) in &state.link {
                let cells = g.cell_bounds(first, row, last - first + 1);
                let y = cells.origin.y + g.metrics.baseline + px(2.);
                let under = Bounds::new(point(cells.origin.x, y), size(cells.size.width, px(1.)));
                window.paint_quad(fill(under, state.link_color));
            }
            if let Some(cursor) = &state.cursor {
                paint_cursor(cursor, line_h, window, cx);
            }
            if let Some(preedit) = &state.preedit {
                window.paint_quad(fill(preedit.bounds, state.background));
                preedit.text.paint(line_h, window, cx);
            }
            if let Some(thumb) = &state.thumb {
                let radius = BAR_WIDTH / 2.;
                window.paint_quad(fill(thumb.bounds, thumb.color).corner_radii(radius));
            }
            if let Some(badge) = &state.badge {
                let quad = fill(badge.bounds, badge.bg)
                    .corner_radii(px(R_SM))
                    .border_widths(px(1.))
                    .border_color(badge.border);
                window.paint_quad(quad);
                badge.text.paint(badge.bounds.size.height, window, cx);
            }
        });
    }
}

impl TermElement {
    fn listen(&self, hitbox: &Hitbox, bounds: Bounds<Pixels>, window: &mut Window) {
        let (view, hit) = (self.view.clone(), hitbox.clone());
        window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
            if phase == DispatchPhase::Bubble && hit.is_hovered(window) {
                view.update(cx, |view, cx| view.mouse_down(event, window, cx));
            }
        });
        let (view, hit) = (self.view.clone(), hitbox.clone());
        let edge = bounds.right() - BAR_ZONE;
        window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
            if phase == DispatchPhase::Bubble {
                let hovered = hit.is_hovered(window);
                view.update(cx, |view, cx| {
                    view.mouse_move(event, hovered, cx);
                    let near = hovered && event.position.x >= edge;
                    view.hover_bar(near, event.position, cx);
                });
            }
        });
        let view = self.view.clone();
        window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
            if phase == DispatchPhase::Bubble {
                view.update(cx, |view, cx| view.mouse_up(event, cx));
            }
        });
        let (view, hit) = (self.view.clone(), hitbox.clone());
        window.on_mouse_event(move |event: &ScrollWheelEvent, phase, window, cx| {
            if phase == DispatchPhase::Bubble && hit.is_hovered(window) {
                view.update(cx, |view, cx| view.scroll_wheel(event, cx));
            }
        });
    }
}

impl Line {
    fn paint(&self, line_h: Pixels, window: &mut Window, cx: &mut App) {
        let _ = self
            .shaped
            .paint(self.origin, line_h, TextAlign::Left, None, window, cx);
    }
}

fn shape(text: &WindowTextSystem, segment: Segment, g: &Geometry, size: Pixels) -> Line {
    let m = g.metrics;
    let force_width = segment.snap.then_some(m.cell_w);
    let shaped = text.shape_line(segment.text.into(), size, &segment.runs, force_width);
    let top = g.cell_bounds(segment.col, segment.row, 1).origin;
    // Painting centers the line on its own ascent and descent, which grow
    // when a fallback font supplied a glyph. Shift it back so every segment
    // sits on the primary font's baseline.
    let own_baseline = (m.line_h - shaped.ascent - shaped.descent) / 2. + shaped.ascent;
    Line {
        origin: point(top.x, top.y + m.baseline - own_baseline),
        shaped,
    }
}

fn cursor(c: CursorLayout, g: &Geometry, shape: impl Fn(Segment) -> Line) -> Cursor {
    Cursor {
        shape: c.shape,
        bounds: g.cell_bounds(c.col, c.row, c.cells),
        color: c.color,
        glyph: c.glyph.map(shape),
    }
}

fn paint_cursor(cursor: &Cursor, line_h: Pixels, window: &mut Window, cx: &mut App) {
    let b = cursor.bounds;
    match cursor.shape {
        CursorShape::Block => {
            window.paint_quad(fill(b, cursor.color));
            if let Some(glyph) = &cursor.glyph {
                glyph.paint(line_h, window, cx);
            }
        }
        CursorShape::HollowBlock => window.paint_quad(outline(b, cursor.color, BorderStyle::Solid)),
        CursorShape::Beam => {
            let bar = Bounds::new(b.origin, size(CURSOR_STROKE, b.size.height));
            window.paint_quad(fill(bar, cursor.color));
        }
        CursorShape::Underline => {
            let origin = point(b.origin.x, b.bottom() - CURSOR_STROKE);
            window.paint_quad(fill(
                Bounds::new(origin, size(b.size.width, CURSOR_STROKE)),
                cursor.color,
            ));
        }
        CursorShape::Hidden => {}
    }
}

fn paint_block(block: &BlockCell, g: &Geometry, window: &mut Window) {
    let Some(shape) = blocks::block(block.c) else {
        return;
    };
    let cell = g.cell_bounds(block.col, block.row, 1);
    let color = block.color.opacity(shape.alpha);
    for [x0, y0, x1, y1] in shape.parts {
        let (w, h) = (cell.size.width, cell.size.height);
        let part = Bounds::from_corners(
            point(cell.origin.x + w * x0, cell.origin.y + h * y0),
            point(cell.origin.x + w * x1, cell.origin.y + h * y1),
        );
        window.paint_quad(fill(part, color));
    }
}

fn preedit(view: &TerminalView, text: &WindowTextSystem, g: &Geometry) -> Option<Preedit> {
    if view.preedit.is_empty() {
        return None;
    }
    let fg = view.palette.foreground();
    let run = TextRun {
        len: view.preedit.len(),
        font: view.font.get(0).clone(),
        color: fg,
        background_color: None,
        underline: Some(UnderlineStyle {
            thickness: px(1.),
            color: Some(fg),
            wavy: false,
        }),
        strikethrough: None,
    };
    let (col, row) = view.ime_cell;
    let segment = Segment {
        row,
        col,
        text: view.preedit.clone(),
        runs: vec![run],
        snap: false,
    };
    let text = shape(text, segment, g, view.font.size);
    let cell = g.cell_bounds(col, row, 1);
    let bounds = Bounds::new(
        cell.origin,
        size(text.shaped.width.max(cell.size.width), cell.size.height),
    );
    Some(Preedit { bounds, text })
}

// "340 lines up" in the top right corner while the view is scrolled back.
fn badge(
    scrolled: usize,
    bounds: Bounds<Pixels>,
    text: &WindowTextSystem,
    font: &Font,
    cx: &App,
) -> Option<Badge> {
    if scrolled == 0 {
        return None;
    }
    let tokens = theme::tokens(cx);
    let label = if scrolled == 1 {
        "1 line up".to_string()
    } else {
        format!("{scrolled} lines up")
    };
    let run = TextRun {
        len: label.len(),
        font: font.clone(),
        color: tokens.text_secondary,
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let shaped = text.shape_line(label.into(), BADGE_FONT_SIZE, &[run], None);
    let width = (shaped.width + px(S8) * 2.).round();
    // On the grid's top and right edges, clear of the scrollbar.
    let origin = point(bounds.right() - width - PAD_X, bounds.top() + PAD_Y);
    Some(Badge {
        bounds: Bounds::new(origin, size(width, BADGE_HEIGHT)),
        text: Line {
            origin: point(origin.x + px(S8), origin.y),
            shaped,
        },
        bg: tokens.bg_elevated,
        border: tokens.border_float,
    })
}

impl TerminalView {
    // Where the scrollbar's thumb goes this frame, if it shows. A move of
    // the view shows it for BAR_LINGER and asks for the one redraw that
    // hides it again.
    fn scrollbar(
        &mut self,
        bounds: Bounds<Pixels>,
        cx: &mut Context<TerminalView>,
    ) -> Option<Thumb> {
        let grid = self.screen.grid();
        let (offset, history, rows) = (
            grid.display_offset(),
            grid.history_size(),
            grid.screen_lines(),
        );
        let at = (offset > 0).then(|| history.saturating_sub(offset));
        if at != self.bar.at {
            self.bar.at = at;
            self.bar.until = Some(Instant::now() + BAR_LINGER);
            self.bar._hide = Some(cx.spawn(async |this, cx| {
                cx.background_executor().timer(BAR_LINGER).await;
                let _ = this.update(cx, |_, cx| cx.notify());
            }));
        }
        let scrolling = self.bar.until.is_some_and(|until| Instant::now() < until);
        self.bar.thumb = None;
        if history == 0 || !(scrolling || self.bar.near) {
            return None;
        }
        let track = bounds.size.height - BAR_INSET * 2.;
        let height = (track * (rows as f32 / (history + rows) as f32)).max(BAR_MIN);
        // 0 with the oldest line at the top, 1 at the bottom.
        let down = history.saturating_sub(offset) as f32 / history as f32;
        let origin = point(
            bounds.right() - BAR_INSET - BAR_WIDTH,
            bounds.top() + BAR_INSET + (track - height) * down,
        );
        let thumb = Bounds::new(origin, size(BAR_WIDTH, height));
        self.bar.thumb = Some(thumb);
        let tokens = theme::tokens(cx);
        Some(Thumb {
            bounds: thumb,
            color: if self.bar.on_thumb {
                tokens.scrollbar_thumb_hover
            } else {
                tokens.scrollbar_thumb
            },
        })
    }

    // The pointer moved: redraw only when it crosses into or out of the
    // right edge or the thumb, and only when there is scrollback to show.
    fn hover_bar(&mut self, near: bool, at: Point<Pixels>, cx: &mut Context<TerminalView>) {
        let near = near && self.screen.grid().history_size() > 0;
        let on_thumb = near && self.bar.thumb.is_some_and(|thumb| thumb.contains(&at));
        if (near, on_thumb) != (self.bar.near, self.bar.on_thumb) {
            self.bar.near = near;
            self.bar.on_thumb = on_thumb;
            cx.notify();
        }
    }
}
