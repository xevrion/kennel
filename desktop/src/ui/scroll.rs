// Scrolling that feels like the system's. gpui scrolls a list by exactly
// the delta each event brings and stops dead at either end. On a trackpad
// that's half of it: the system already sends the momentum after a flick
// (on macOS and Windows, as more deltas once the fingers lift), but a list
// should also stretch when pulled past its end and spring back, and bounce
// when momentum carries it into one. A wheel's notch is a whole jump of
// lines, which should glide.
//
// `Band` is the physics, plain numbers and tested here. `elastic` wraps a
// list or a sheet that scrolls with a ScrollHandle: it reads what gpui did
// with each event, takes back what went past the end into the band, and
// draws the list shifted by it. The terminal keeps its own `Band` and
// wraps its grid with `shifted`, since its scrollback moves by lines.
//
// Its pixels are the window's, as events bring them, not design pixels
// scaled by the interface size, so it never calls style's px.
//
// Nothing here asks for a frame unless something moves: the band springing
// back or a glide under way. Under reduced motion both cut, and the list
// stops at its ends as gpui leaves it.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Instant;

use gpui_kit::*;

use super::motion;
use super::spring::Spring;
use super::style::{BAND, BOUNCE, BOUNCE_SPEED, GLIDE};

// How long after a bounce before another edge hit may start one, on
// systems that never say when the fingers come down (Linux).
const QUIET: f32 = 0.1;
// A frame's length when there is no frame before it to measure from.
const FRAME: f32 = 1. / 60.;

// How far content shows past its end when pulled `over` pixels past it,
// in a viewport `extent` tall: nearly all of it at first, less and less
// the further it goes, never the whole extent.
pub fn rubber_band(over: f32, extent: f32) -> f32 {
    if extent <= 0. {
        return 0.;
    }
    let shown = (1. - 1. / (over.abs() * BAND / extent + 1.)) * extent;
    shown.copysign(over)
}

// The pull that shows `shown`, so a band caught mid bounce carries on from
// where it is drawn.
fn pull_for(shown: f32, extent: f32) -> f32 {
    if extent <= 0. {
        return 0.;
    }
    let s = shown.abs().min(extent * 0.99);
    (extent / BAND * (s / (extent - s))).copysign(shown)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    // Fingers came down on the trackpad.
    Started,
    Moved,
    // Fingers lifted; momentum, if any, follows as more Moved deltas.
    Ended,
}

impl From<TouchPhase> for Phase {
    fn from(p: TouchPhase) -> Phase {
        match p {
            TouchPhase::Started => Phase::Started,
            TouchPhase::Moved => Phase::Moved,
            // The system took the touch: let the band go as if lifted.
            TouchPhase::Ended | TouchPhase::Cancelled => Phase::Ended,
        }
    }
}

// The stretch past a scroller's ends, and a wheel's glide. Positive is
// content pulled down, past its top; negative is past its bottom.
pub struct Band {
    // How far the fingers have pulled past the end, before resistance.
    pulled: f32,
    // The band springing back, or bouncing off an end.
    spring: Spring,
    finger: bool,
    // Bouncing already, so momentum still pushing into the end adds nothing.
    bouncing: bool,
    last_event: Option<Instant>,
    last_frame: Option<Instant>,
    // A wheel's delta still to scroll.
    glide: f32,
    // The viewport's height, which bounds how far the band shows.
    extent: f32,
    // A ScrollHandle's offset as it stood after the last frame or event,
    // to tell what gpui did with the next event.
    at: f32,
}

impl Default for Band {
    fn default() -> Self {
        Band {
            pulled: 0.,
            spring: Spring::new(0., BOUNCE, 1.),
            finger: false,
            bouncing: false,
            last_event: None,
            last_frame: None,
            glide: 0.,
            extent: 0.,
            at: 0.,
        }
    }
}

impl Band {
    pub fn set_extent(&mut self, extent: f32) {
        self.extent = extent;
    }

    // A trackpad delta of `d` pixels (positive toward the top) arrives,
    // with `toward_top` and `toward_bottom` pixels of content left to
    // scroll each way. Returns how far the content itself scrolls; what is
    // left over goes into the band. `bounce` is false when there is
    // nothing to scroll, where the band stays still.
    pub fn scroll(
        &mut self,
        d: f32,
        toward_top: f32,
        toward_bottom: f32,
        bounce: bool,
        phase: Phase,
        now: Instant,
    ) -> f32 {
        let since = self
            .last_event
            .map(|t| now.duration_since(t).as_secs_f32())
            .unwrap_or(FRAME);
        self.last_event = Some(now);
        self.glide = 0.;
        if phase == Phase::Started {
            self.finger = true;
            self.grab();
        }
        if self.bouncing && self.spring.is_settled() && since > QUIET {
            self.bouncing = false;
        }
        let mut d = d;
        // A pull past the end gives back first, before the content moves.
        if self.pulled != 0. {
            let next = self.pulled + d;
            if next == 0. || next.signum() == self.pulled.signum() {
                self.pulled = next;
                d = 0.;
            } else {
                self.pulled = 0.;
                d = next;
            }
        }
        let moved = if d > 0. {
            d.min(toward_top.max(0.))
        } else {
            d.max(-toward_bottom.max(0.))
        };
        let over = d - moved;
        if over != 0. && bounce {
            if self.finger {
                self.pulled += over;
            } else if !self.bouncing {
                // Momentum, or a touchpad that never says when the fingers
                // are down: it bounces off the end at the speed it hit it.
                let speed = over / since.clamp(1. / 240., 1. / 30.);
                self.spring = Spring::new(0., BOUNCE, 1.);
                self.spring.launch(speed.clamp(-BOUNCE_SPEED, BOUNCE_SPEED));
                self.bouncing = true;
            }
        }
        if phase == Phase::Ended {
            self.finger = false;
            self.release();
        }
        moved
    }

    // Fingers on the trackpad again catch the band where it is drawn.
    fn grab(&mut self) {
        if !self.spring.is_settled() {
            self.pulled = pull_for(self.spring.value, self.extent);
            self.spring = Spring::new(0., BOUNCE, 1.);
        }
        self.bouncing = false;
    }

    // Fingers lifted: the stretch springs back from where it shows, and
    // momentum into the end after that adds nothing.
    fn release(&mut self) {
        if self.pulled != 0. {
            self.spring = Spring::new(self.shift(), BOUNCE, 1.);
            self.spring.set_target(0.);
            self.pulled = 0.;
            self.bouncing = true;
        }
    }

    // A wheel's notch, to glide through rather than jump. False while the
    // band is out, when the notch scrolls at once as gpui did it.
    pub fn wheel(&mut self, d: f32) -> bool {
        if self.pulled != 0. || !self.spring.is_settled() {
            return false;
        }
        self.glide += d;
        true
    }

    // The part of the glide to scroll this frame.
    fn glide_step(&mut self, dt: f32) -> f32 {
        let take = if self.glide.abs() < 0.5 {
            self.glide
        } else {
            self.glide * (1. - (-dt / GLIDE).exp())
        };
        self.glide -= take;
        take
    }

    // The glide reached an end: the rest of it goes nowhere.
    pub fn stop_glide(&mut self) {
        self.glide = 0.;
    }

    // Steps the spring to `now` and returns how far the glide scrolls in
    // this frame.
    pub fn frame(&mut self, now: Instant) -> f32 {
        let dt = self
            .last_frame
            .map(|t| now.duration_since(t).as_secs_f32())
            .unwrap_or(FRAME)
            .min(0.25);
        self.last_frame = self.moving().then_some(now);
        if !self.spring.is_settled() {
            self.spring.step_px(dt);
        }
        self.glide_step(dt)
    }

    // Cuts everything, for reduced motion.
    pub fn still(&mut self) {
        self.pulled = 0.;
        self.glide = 0.;
        self.spring = Spring::new(0., BOUNCE, 1.);
        self.bouncing = false;
        self.last_frame = None;
    }

    // How far the content is drawn from where it scrolled to.
    pub fn shift(&self) -> f32 {
        if self.pulled != 0. {
            rubber_band(self.pulled, self.extent)
        } else {
            self.spring.value
        }
    }

    // Fingers are on the trackpad, between Started and Ended.
    pub fn held(&self) -> bool {
        self.finger
    }

    // Whether the next frame has to be drawn: only while it springs or
    // glides. Held past an end by fingers that don't move, it waits for
    // them.
    pub fn moving(&self) -> bool {
        !self.spring.is_settled() || self.glide != 0.
    }
}

// The fingers leaving the trackpad, or the system taking the touch.
pub fn lifts(event: &ScrollWheelEvent) -> bool {
    matches!(event.touch_phase, TouchPhase::Ended | TouchPhase::Cancelled)
}

// What a scroller tracks its offset with: a div's ScrollHandle, or the
// one a uniform_list's handle holds.
pub trait Tracked {
    fn base(&self) -> ScrollHandle;
}

impl Tracked for ScrollHandle {
    fn base(&self) -> ScrollHandle {
        self.clone()
    }
}

impl Tracked for UniformListScrollHandle {
    fn base(&self) -> ScrollHandle {
        self.0.borrow().base_handle.clone()
    }
}

// A list or sheet that scrolls with `handle`, stretching and bouncing at
// its ends and gliding a wheel's notches. It takes the child's place in
// the layout exactly, so the child keeps its own sizing.
pub fn elastic(
    id: impl Into<ElementId>,
    handle: &impl Tracked,
    child: impl IntoElement,
) -> Elastic {
    Elastic {
        id: id.into(),
        handle: handle.base(),
        child: child.into_any_element(),
    }
}

pub struct Elastic {
    id: ElementId,
    handle: ScrollHandle,
    child: AnyElement,
}

impl IntoElement for Elastic {
    type Element = Elastic;

    fn into_element(self) -> Elastic {
        self
    }
}

pub struct Laid {
    band: Rc<RefCell<Band>>,
    hitbox: Hitbox,
}

impl Element for Elastic {
    type RequestLayoutState = ();
    type PrepaintState = Laid;

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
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
        (self.child.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        id: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Laid {
        let band = match id {
            Some(id) => window.with_element_state(id, |kept, _| {
                let band: Rc<RefCell<Band>> = kept.unwrap_or_default();
                (band.clone(), band)
            }),
            None => Rc::default(),
        };
        let calm = motion::calm(window, cx);
        {
            let mut b = band.borrow_mut();
            b.set_extent(f32::from(bounds.size.height));
            if calm {
                b.still();
            }
            let take = b.frame(Instant::now());
            if take != 0. {
                let handle = &self.handle;
                let off = handle.offset();
                let max = f32::from(handle.max_offset().y);
                let want = f32::from(off.y) + take;
                let y = want.clamp(-max, 0.);
                if y != want {
                    b.stop_glide();
                }
                handle.set_offset(point(off.x, Pixels::from(y)));
            }
        }
        let shift = band.borrow().shift();
        let hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal);
        window.with_element_offset(point(Pixels::ZERO, Pixels::from(shift)), |window| {
            self.child.prepaint(window, cx)
        });
        let mut b = band.borrow_mut();
        b.at = f32::from(self.handle.offset().y);
        if b.moving() {
            window.request_animation_frame();
        }
        drop(b);
        Laid { band, hitbox }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        laid: &mut Laid,
        window: &mut Window,
        cx: &mut App,
    ) {
        // Registered before the child's, so in the bubble phase it runs
        // after the child's own scroll listener and sees what it did.
        {
            let handle = self.handle.clone();
            let (band, hitbox) = (laid.band.clone(), laid.hitbox.clone());
            let view = window.current_view();
            window.on_mouse_event(move |event: &ScrollWheelEvent, phase, window, cx| {
                if phase != DispatchPhase::Bubble {
                    return;
                }
                let mut b = band.borrow_mut();
                let lifted = lifts(event) && b.held();
                if !hitbox.should_handle_scroll(window) && !lifted {
                    return;
                }
                if motion::calm(window, cx) {
                    return;
                }
                let off = handle.offset();
                let max = f32::from(handle.max_offset().y);
                let before = b.at.clamp(-max, 0.);
                let mut applied = f32::from(off.y) - before;
                // Once the list is stretched, its own hitbox has moved with
                // it, and a pointer left in the gap is over nothing gpui
                // scrolls: the fingers still pull or give back the band.
                if applied == 0. && b.held() && event.delta.precise() {
                    applied = f32::from(event.delta.pixel_delta(window.line_height()).y);
                }
                let shift = b.shift();
                let y = if event.delta.precise() {
                    let moved = b.scroll(
                        applied,
                        -before,
                        max + before,
                        max > 0.,
                        event.touch_phase.into(),
                        Instant::now(),
                    );
                    before + moved
                } else if b.wheel(applied) {
                    before
                } else {
                    f32::from(off.y).clamp(-max, 0.)
                };
                handle.set_offset(point(off.x, Pixels::from(y)));
                b.at = y;
                if b.moving() || b.shift() != shift || y != f32::from(off.y) {
                    cx.notify(view);
                }
            });
        }
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            self.child.paint(window, cx)
        });
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::{BAND, BOUNCE, BOUNCE_SPEED, Band, FRAME, Phase, pull_for, rubber_band};

    const EXTENT: f32 = 600.;

    fn band() -> Band {
        let mut b = Band::default();
        b.set_extent(EXTENT);
        b
    }

    // Steps 60 frames a second for `secs`, returning each frame's shift.
    fn run(b: &mut Band, start: Instant, secs: f32) -> Vec<f32> {
        let mut seen = Vec::new();
        let mut t = 0.;
        while t < secs {
            t += FRAME;
            b.frame(start + Duration::from_secs_f32(t));
            seen.push(b.shift());
        }
        seen
    }

    #[test]
    fn the_band_gives_less_the_further_it_goes() {
        let mut last = 0.;
        for over in [1., 10., 100., 400., 2000., 1e6] {
            let shown = rubber_band(over, EXTENT);
            assert!(
                shown > last && shown < over && shown < EXTENT,
                "{over}: {shown}"
            );
            assert_eq!(rubber_band(-over, EXTENT), -shown);
            last = shown;
        }
        // Small pulls show about BAND of themselves.
        assert!((rubber_band(1., EXTENT) - BAND).abs() < 0.01);
    }

    #[test]
    fn a_band_caught_where_it_is_drawn_carries_on_from_there() {
        for over in [3., 50., 300., 1500.] {
            let back = pull_for(rubber_band(over, EXTENT), EXTENT);
            assert!((back - over).abs() < over * 1e-3, "{over} -> {back}");
        }
    }

    #[test]
    fn pulling_past_the_top_stretches_and_letting_go_springs_back() {
        let mut b = band();
        let now = Instant::now();
        // 40 px of content above, and a drag of 100.
        assert_eq!(b.scroll(0., 40., 500., true, Phase::Started, now), 0.);
        assert_eq!(b.scroll(100., 40., 500., true, Phase::Moved, now), 40.);
        let stretched = b.shift();
        assert!(stretched > 0. && stretched < 60., "{stretched}");
        assert!(!b.moving(), "fingers holding still ask for no frames");
        b.scroll(0., 0., 540., true, Phase::Ended, now);
        assert!(b.moving());
        let seen = run(&mut b, now, 1.);
        // Back without passing the edge, then at rest.
        assert!(seen.iter().all(|&s| (0. ..=stretched).contains(&s)));
        assert_eq!(b.shift(), 0.);
        assert!(!b.moving());
    }

    #[test]
    fn pulling_past_the_bottom_stretches_the_other_way() {
        let mut b = band();
        let now = Instant::now();
        b.scroll(0., 500., 0., true, Phase::Started, now);
        assert_eq!(b.scroll(-80., 500., 0., true, Phase::Moved, now), 0.);
        assert!(b.shift() < 0.);
    }

    #[test]
    fn turning_back_takes_up_the_stretch_before_the_content_moves() {
        let mut b = band();
        let now = Instant::now();
        b.scroll(0., 0., 500., true, Phase::Started, now);
        b.scroll(60., 0., 500., true, Phase::Moved, now);
        // Back 40: still stretched, the content stays.
        assert_eq!(b.scroll(-40., 0., 500., true, Phase::Moved, now), 0.);
        assert!(b.shift() > 0.);
        // Back 50 more: the last 20 of the stretch, then 30 of scrolling.
        assert_eq!(b.scroll(-50., 0., 500., true, Phase::Moved, now), -30.);
        assert_eq!(b.shift(), 0.);
    }

    #[test]
    fn momentum_into_an_end_bounces_once_and_comes_to_rest() {
        let mut b = band();
        let mut now = Instant::now();
        b.scroll(0., 300., 300., true, Phase::Started, now);
        b.scroll(-20., 300., 300., true, Phase::Moved, now);
        b.scroll(0., 300., 280., true, Phase::Ended, now);
        // Momentum, 40 px a frame, runs into the top.
        let mut room = 300.;
        for _ in 0..12 {
            now += Duration::from_secs_f32(FRAME);
            room -= b.scroll(40., room, 600. - room, true, Phase::Moved, now);
            b.frame(now);
        }
        assert_eq!(room, 0.);
        let seen = run(&mut b, now, 1.5);
        let peak = seen.iter().cloned().fold(0., f32::max);
        // 40 px a frame is 2400 px/s: a visible bounce, well short of a
        // screen, out and back to rest without dipping past the edge.
        assert!(peak > 20. && peak < 120., "{peak}");
        assert!(seen.iter().all(|&s| s >= 0.));
        assert_eq!(b.shift(), 0.);
        assert!(!b.moving());
    }

    #[test]
    fn a_flick_bounces_no_harder_than_the_cap() {
        let mut b = band();
        let now = Instant::now();
        b.scroll(5000., 0., 300., true, Phase::Moved, now);
        let peak = run(&mut b, now, 1.).into_iter().fold(0., f32::max);
        let most = BOUNCE_SPEED / (std::f32::consts::TAU / BOUNCE) / std::f32::consts::E;
        assert!(peak <= most + 1., "{peak} > {most}");
    }

    #[test]
    fn nothing_to_scroll_means_no_stretch() {
        let mut b = band();
        let now = Instant::now();
        b.scroll(0., 0., 0., false, Phase::Started, now);
        assert_eq!(b.scroll(90., 0., 0., false, Phase::Moved, now), 0.);
        assert_eq!(b.shift(), 0.);
        assert!(!b.moving());
    }

    #[test]
    fn fingers_catch_a_bounce_where_it_is() {
        let mut b = band();
        let now = Instant::now();
        b.scroll(0., 0., 300., true, Phase::Started, now);
        b.scroll(200., 0., 300., true, Phase::Moved, now);
        b.scroll(0., 0., 300., true, Phase::Ended, now);
        run(&mut b, now, 0.1);
        let before = b.shift();
        assert!(before > 0.);
        let later = now + Duration::from_millis(100);
        b.scroll(0., 0., 300., true, Phase::Started, later);
        assert!(
            (b.shift() - before).abs() < 0.5,
            "{before} -> {}",
            b.shift()
        );
        assert!(!b.moving());
    }

    #[test]
    fn a_wheel_notch_glides_the_whole_way_in_a_few_frames() {
        let mut b = band();
        let now = Instant::now();
        assert!(b.wheel(-60.));
        let mut t = 0.;
        let mut total = 0.;
        let mut first = None;
        while b.moving() {
            t += FRAME;
            let step = b.frame(now + Duration::from_secs_f32(t));
            first.get_or_insert(step);
            total += step;
            assert!(t < 0.5, "still gliding after {t}s");
        }
        assert!((total + 60.).abs() < 1e-3, "{total}");
        // Not a jump: the first frame takes only part of it.
        assert!(first.unwrap() > -50. && first.unwrap() < 0.);
        assert!(t <= 0.25, "{t}");
    }

    #[test]
    fn a_trackpad_cancels_a_glide() {
        let mut b = band();
        assert!(b.wheel(-60.));
        b.scroll(0., 100., 100., true, Phase::Started, Instant::now());
        assert!(!b.moving());
    }

    #[test]
    fn still_cuts_everything() {
        let mut b = band();
        let now = Instant::now();
        b.scroll(500., 0., 300., true, Phase::Moved, now);
        assert!(!b.wheel(30.), "a notch while bouncing scrolls at once");
        b.still();
        assert_eq!(b.shift(), 0.);
        assert!(!b.moving());
    }
}
