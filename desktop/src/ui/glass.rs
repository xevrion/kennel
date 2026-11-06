//! Glass, where the system draws it (macOS 26 and later): the sidebar is a
//! pane of the system's glass with its buttons and cards in glass of their
//! own. Each glass surface draws no background and notes where it was laid
//! out this frame; `flush`, last in the window, hands them all to the
//! platform, which keeps a native glass view under each one. Elsewhere every
//! surface keeps its own fill and nothing here does anything.
//!
//! On top of those, lenses: drops of clear glass that slide on springs to
//! whatever they belong on now, the button or row under the pointer and the
//! open tab, swelling in where they appear and shrinking away where they go.
//!
//! Only what has nothing kennel draws behind it can be glass: the sidebar
//! and what sits on it. Dialogs and menus open over the terminal, which
//! covers the window, so they keep their fills.

use std::collections::HashMap;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use gpui_kit::*;

use super::motion;
use super::spring::Spring;
use super::theme::Tokens;
use crate::platform::{self, GlassShape};

// The lens that follows the pointer over the sidebar's buttons and rows.
pub const HOVER: &str = "hover";
// The lens that sits on the open tab.
pub const OPEN: &str = "open";
// A lens's corners on a row: rounder than the row's own, as a drop is.
pub const R_LENS: f32 = 10.;

// Where a lens wants to be this frame.
struct Target {
    lens: &'static str,
    bounds: Bounds<Pixels>,
    radius: f32,
    tint: Hsla,
}

// What this frame laid out so far: the glass surfaces, then the lenses'
// targets.
#[derive(Default)]
struct Frame {
    shapes: Vec<GlassShape>,
    targets: Vec<Target>,
}

impl Global for Frame {}

// A lens between frames: where it is, how far it has swelled in, and the
// look of what it last sat on.
struct Lens {
    x: Spring,
    y: Spring,
    width: Spring,
    height: Spring,
    shown: Spring,
    radius: f32,
    tint: Hsla,
}

// Quick, with a little overshoot, so a lens arrives the way a drop would.
const SLIDE: (f32, f32) = (0.34, 0.68);
const SWELL: (f32, f32) = (0.22, 0.75);

impl Lens {
    fn new(bounds: Bounds<Pixels>) -> Self {
        let spring = |value: Pixels| Spring::new(f32::from(value), SLIDE.0, SLIDE.1);
        Lens {
            x: spring(bounds.origin.x),
            y: spring(bounds.origin.y),
            width: spring(bounds.size.width),
            height: spring(bounds.size.height),
            shown: Spring::new(0., SWELL.0, SWELL.1),
            radius: 0.,
            tint: transparent_black(),
        }
    }

    fn springs(&mut self) -> [&mut Spring; 5] {
        [
            &mut self.x,
            &mut self.y,
            &mut self.width,
            &mut self.height,
            &mut self.shown,
        ]
    }

    fn aim(&mut self, target: &Target) {
        let b = target.bounds;
        // One that is out of sight appears where it is wanted, not sliding
        // in from where it last went away.
        let jump = self.shown.value < 0.05;
        for (spring, value) in [
            (&mut self.x, b.origin.x),
            (&mut self.y, b.origin.y),
            (&mut self.width, b.size.width),
            (&mut self.height, b.size.height),
        ] {
            spring.set_target(f32::from(value));
            if jump {
                spring.snap();
            }
        }
        self.shown.set_target(1.);
        self.radius = target.radius;
        self.tint = target.tint;
    }

    // The glass it is now: swelled from 70% of its size about its middle.
    fn shape(&self) -> Option<GlassShape> {
        let shown = self.shown.value.clamp(0., 1.2);
        if shown < 0.02 {
            return None;
        }
        let scale = 0.7 + 0.3 * shown;
        let (width, height) = (self.width.value * scale, self.height.value * scale);
        let x = self.x.value + (self.width.value - width) / 2.;
        let y = self.y.value + (self.height.value - height) / 2.;
        Some(GlassShape {
            // Window pixels, as the bounds it followed were: not style's px,
            // which would scale them a second time.
            bounds: Bounds::new(
                point(Pixels::from(x), Pixels::from(y)),
                size(Pixels::from(width), Pixels::from(height)),
            ),
            radius: self.radius * scale,
            tint: self.tint.opacity(self.tint.a * shown.min(1.)),
            lens: true,
        })
    }
}

#[derive(Default)]
struct Lenses {
    lenses: HashMap<&'static str, Lens>,
    // When the last frame that had a lens moving was drawn.
    moving_since: Option<Instant>,
}

impl Global for Lenses {}

// The setting (Settings › Appearance, off unless turned on), set at start
// and whenever it changes.
static ENABLED: AtomicBool = AtomicBool::new(false);

pub fn set_enabled(on: bool) {
    ENABLED.store(on, Ordering::Relaxed);
}

// Whether this system draws glass, so the setting is offered at all.
pub fn available() -> bool {
    static AVAILABLE: OnceLock<bool> = OnceLock::new();
    *AVAILABLE.get_or_init(platform::window::glass_available)
}

pub fn on() -> bool {
    available() && ENABLED.load(Ordering::Relaxed)
}

// The sidebar's fill: none on glass.
pub fn chrome(t: &Tokens) -> Hsla {
    if on() {
        transparent_black()
    } else {
        t.bg_chrome
    }
}

// A wash over the sidebar (a hover, the open row): on glass the wash
// itself, see-through; else laid onto the sidebar's fill, opaque.
pub fn over_chrome(t: &Tokens, wash: Hsla) -> Hsla {
    if on() { wash } else { t.bg_chrome.blend(wash) }
}

// `el` as a piece of glass this round, tinted so the text on it reads:
// on glass it notes where it lands; elsewhere it gets `fallback` as fill.
pub fn surface<E: ParentElement + Styled>(
    el: E,
    radius: f32,
    tint: Hsla,
    fallback: Option<Hsla>,
) -> E {
    if !on() {
        return match fallback {
            Some(fill) => el.bg(fill),
            None => el,
        };
    }
    note(el, move |bounds, _, cx| {
        cx.default_global::<Frame>().shapes.push(GlassShape {
            bounds,
            radius,
            tint,
            lens: false,
        });
    })
}

// `el` draws the hover lens to itself while the pointer is over it.
pub fn hover_lens<E: ParentElement + Styled>(el: E, radius: f32, tint: Hsla) -> E {
    if !on() {
        return el;
    }
    note(el, move |bounds, window, cx| {
        if bounds.contains(&window.mouse_position()) {
            aim(cx, HOVER, bounds, radius, tint);
        }
    })
}

// `el` draws `lens` to itself while `here`.
pub fn lens_on<E: ParentElement + Styled>(
    el: E,
    lens: &'static str,
    here: bool,
    radius: f32,
    tint: Hsla,
) -> E {
    if !on() || !here {
        return el;
    }
    note(el, move |bounds, _, cx| aim(cx, lens, bounds, radius, tint))
}

fn aim(cx: &mut App, lens: &'static str, bounds: Bounds<Pixels>, radius: f32, tint: Hsla) {
    cx.default_global::<Frame>().targets.push(Target {
        lens,
        bounds,
        radius,
        tint,
    });
}

// Runs `noted` with `el`'s bounds once it is laid out each frame.
fn note<E: ParentElement + Styled>(
    mut el: E,
    noted: impl FnOnce(Bounds<Pixels>, &mut Window, &mut App) + 'static,
) -> E {
    el.style().position = Some(Position::Relative);
    el.child(
        canvas(noted, |_, _, _, _| {})
            .absolute()
            .top_0()
            .left_0()
            .size_full(),
    )
}

// The sidebar's glass tint: its own color, light enough to let the glass
// show and strong enough that its text keeps its contrast.
pub fn sidebar_tint(t: &Tokens) -> Hsla {
    t.bg_chrome.opacity(if t.dark { 0.55 } else { 0.45 })
}

// The tint of glass buttons and fields on the sidebar.
pub fn control_tint(t: &Tokens) -> Hsla {
    t.text_primary.opacity(0.06)
}

// Cards raised over the sidebar: a little more of their own color, so
// their rows read apart from the tabs under them.
pub fn card_tint(t: &Tokens) -> Hsla {
    t.bg_elevated.opacity(0.6)
}

// The hover lens: barely tinted, so it reads as the glass itself.
pub fn hover_tint(t: &Tokens) -> Hsla {
    t.text_primary.opacity(0.05)
}

// The open tab's lens, in the accent.
pub fn open_tint(t: &Tokens) -> Hsla {
    t.accent.opacity(0.16)
}

// Last in the window: moves the lenses on, hands this frame's glass to the
// platform and starts the next frame's lists empty.
pub fn flush() -> impl IntoElement {
    canvas(
        |_, _, _| {},
        |_, _, window, cx| {
            if !available() {
                return;
            }
            // Turned off, no shapes: the platform takes its glass away and
            // the window is opaque again.
            let frame = std::mem::take(cx.default_global::<Frame>());
            let calm = motion::calm(window, cx);
            let lenses = cx.default_global::<Lenses>();
            let mut shapes = frame.shapes;
            let moving = lenses.step(&frame.targets, calm, &mut shapes);
            platform::window::sync_glass(window, &shapes);
            if moving {
                window.request_animation_frame();
            }
        },
    )
    .absolute()
    .size_0()
}

impl Lenses {
    // Aims every lens at this frame's target, or away when it has none, steps
    // them on, and adds what they look like now to `shapes`. Whether any is
    // still moving.
    fn step(&mut self, targets: &[Target], calm: bool, shapes: &mut Vec<GlassShape>) -> bool {
        let now = Instant::now();
        // A first frame after a still spell moves by one frame's time, not
        // the whole spell's.
        let dt = self
            .moving_since
            .map_or(1. / 60., |since| (now - since).as_secs_f32());
        for lens in self.lenses.values_mut() {
            lens.shown.set_target(0.);
        }
        // The last target named for a lens wins: the innermost thing drawn.
        for target in targets {
            self.lenses
                .entry(target.lens)
                .or_insert_with(|| Lens::new(target.bounds))
                .aim(target);
        }
        let mut moving = false;
        for lens in self.lenses.values_mut() {
            for spring in lens.springs() {
                if calm {
                    spring.snap();
                } else {
                    spring.step(dt);
                }
                moving |= !spring.is_settled();
            }
        }
        // The open tab's lens under the hover lens.
        for name in [OPEN, HOVER] {
            if let Some(shape) = self.lenses.get(name).and_then(Lens::shape) {
                shapes.push(shape);
            }
        }
        self.moving_since = moving.then_some(now);
        moving
    }
}
