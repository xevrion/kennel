// A sleeping tab's last screen (kennel::still), drawn the way the live
// terminal draws its grid, in the same place, font and colors, but with no
// cursor, no pointer handling and nothing that moves. Waking the tab puts the
// live terminal exactly where this was.

use std::rc::Rc;

use gpui_kit::*;
use kennel::term::Screen;

use super::element::{Line, paint_block, shape};
use super::layout::{self, BgRect, BlockCell, Segment};
use super::metrics::{Geometry, Look, Metrics, PAD_X, PAD_Y, TermFont};
use super::palette::Palette;
use crate::ui::style::px;
use crate::ui::theme;

pub struct StillElement {
    screen: Rc<Screen>,
    font: TermFont,
}

// The saved screen in the terminal's font and line height, filling its
// parent.
pub fn still(screen: Rc<Screen>, look: Look) -> StillElement {
    StillElement {
        screen,
        font: TermFont::new(look.size, look.line_height),
    }
}

// The size `screen` takes drawn in `look`'s font, its padding included.
pub fn still_size(screen: &Screen, look: Look, window: &Window) -> Size<Pixels> {
    let metrics = Metrics::measure(window, &TermFont::new(look.size, look.line_height));
    let (cols, rows) = screen.size();
    size(
        metrics.cell_w * f32::from(cols) + px(PAD_X * 2.),
        metrics.line_h * f32::from(rows) + px(PAD_Y * 2.),
    )
}

impl IntoElement for StillElement {
    type Element = StillElement;

    fn into_element(self) -> StillElement {
        self
    }
}

pub struct Prepaint {
    geometry: Geometry,
    bgs: Vec<BgRect>,
    blocks: Vec<BlockCell>,
    lines: Vec<Line>,
}

impl Element for StillElement {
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
        let palette = Palette::new(&theme::tokens(cx).terminal);
        let metrics = Metrics::measure(window, &self.font);
        let (cols, rows) = self.screen.size();
        let scale = window.scale_factor();
        let snap = |v: Pixels| (v * scale).round() / scale;
        let geometry = Geometry {
            origin: point(
                snap(bounds.origin.x + px(PAD_X)),
                snap(bounds.origin.y + px(PAD_Y)),
            ),
            metrics,
            cols,
            rows,
        };
        let grid = layout::build(self.screen.content(), &palette, &self.font, false, &[]);
        let text = window.text_system().clone();
        let size = self.font.size;
        let lines = (grid.segments.into_iter())
            .map(|segment: Segment| shape(&text, segment, &geometry, size))
            .collect();
        Prepaint {
            geometry,
            bgs: grid.bgs,
            blocks: grid.blocks,
            lines,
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
        let g = state.geometry;
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            for bg in &state.bgs {
                window.paint_quad(fill(g.cell_bounds(bg.col, bg.row, bg.cells), bg.color));
            }
            for block in &state.blocks {
                paint_block(block, &g, window);
            }
            for line in &state.lines {
                line.paint(g.metrics.line_h, window, cx);
            }
        });
    }
}
