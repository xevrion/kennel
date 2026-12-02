// Motion outside the sidebar: the surfaces that fade and rise in and out
// (toasts, new output, what a scan brings in, a menu, popover or palette
// coming in), the switch knobs, and the few moments that play once (a tab
// starting to wait on you, a jump to a row). The welcome, dialogs and sheets
// don't move at all, and nothing that floats moves on its way out: it goes
// in one frame, as a desktop's own do.
// Like motion.rs, nothing here asks for a frame once it has settled, and
// calm (reduced motion, software rendering) snaps everything.

use std::cell::RefCell;
use std::collections::HashMap;
use std::f32::consts::PI;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::{App, FocusHandle, Task};

use super::spring::Spring;
use super::style::{ENTER, EXIT, FADE, KNOB, LOCATE, PULSE, PULSES, RISE, S4, SLIDE};

// A tab's id, as in Tab::id.
pub type TabId = u64;

// Under calm the waiting halo does not pulse; it shows this long, still.
const STILL_HALO: Duration = Duration::from_secs(2);
// The halo at its brightest, and held still under calm.
const HALO_ALPHA: f32 = 0.4;
const STILL_ALPHA: f32 = 0.25;
// How far the "new output" pill rises into place.
const NEW_OUTPUT_RISE: f32 = 4.;
// How far a menu, popover or palette travels in from the side it hangs from.
const POP: f32 = S4;

// How long ago `at` was on the motion's clock: KENNEL_SLOW stretches the
// halo and the jump ring as it does the springs.
fn since(now: Instant, at: Instant) -> Duration {
    let passed = now.saturating_duration_since(at);
    // Only when slowed: through an f32 even a factor of 1 can come back a
    // few nanoseconds short, and keep a halo past its end.
    slow().map_or(passed, |slow| passed.div_f32(slow))
}

// A length of time on the motion's clock, as it passes on the wall's.
fn stretched(length: Duration) -> Duration {
    slow().map_or(length, |slow| length.mul_f32(slow))
}

fn slow() -> Option<f32> {
    static SLOW: std::sync::OnceLock<Option<f32>> = std::sync::OnceLock::new();
    *SLOW.get_or_init(super::motion::slowed)
}

// Something that appears and goes: fades in while rising `rise` px into
// place, fades out while sinking `drop` px. A negative rise comes down into
// place from above, as a menu does. Interrupting either way turns it around
// from where it is.
#[derive(Clone, Copy, Debug)]
pub struct Presence {
    // 0 gone to 1 shown.
    opacity: Spring,
    // How far from its place it is drawn, as a share of the distance it
    // travels, so the spring's rest test means the same as for opacity.
    away: Spring,
    rise: f32,
    drop: f32,
    // Px it is drawn at while it fades out in place (drop 0): where it was
    // when it closed, so it does not jump back to its rest first.
    held: f32,
    shown: bool,
    // How quickly it fades and travels in: ENTER and RISE, or FADE for both
    // on what pops up under the pointer or the keys (popping).
    enter: f32,
    rise_in: f32,
}

impl Presence {
    pub fn new(rise: f32, drop: f32) -> Presence {
        Presence {
            opacity: Spring::new(0., ENTER, 1.),
            away: Spring::new(0., RISE, 1.),
            rise,
            drop,
            held: 0.,
            shown: false,
            enter: ENTER,
            rise_in: RISE,
        }
    }

    // A menu, a popover or a palette: in on FADE, about 140 ms, fading up
    // while it travels `rise` px into place.
    pub fn popping(rise: f32) -> Presence {
        Presence {
            enter: FADE,
            rise_in: FADE,
            ..Presence::new(rise, 0.)
        }
    }

    pub fn show(&mut self, calm: bool) {
        if !self.visible() {
            // From below its place, or straight in when it does not rise,
            // so a fade alone is over when its opacity is.
            let away = if self.rise != 0. { 1. } else { 0. };
            self.away = Spring::new(away, self.rise_in, 1.);
            self.opacity = Spring::new(0., self.enter, 1.);
        } else if !self.shown {
            self.measure_from(self.rise);
        }
        self.held = 0.;
        self.shown = true;
        self.opacity.set_response(self.enter, 1.);
        self.opacity.set_target(1.);
        self.away.set_response(self.rise_in, 1.);
        self.away.set_target(0.);
        if calm {
            self.opacity.snap();
            self.away.snap();
        }
    }

    pub fn hide(&mut self, calm: bool) {
        if self.shown {
            // With nowhere to sink to, it stays where it was drawn.
            self.held = if self.drop == 0. { self.offset() } else { 0. };
            self.measure_from(self.drop);
        }
        self.shown = false;
        self.opacity.set_response(EXIT, 1.);
        self.opacity.set_target(0.);
        self.away.set_response(EXIT, 1.);
        self.away.set_target(if self.drop != 0. { 1. } else { 0. });
        if calm {
            self.opacity.snap();
            self.away.snap();
        }
    }

    // Heads for shown or gone, unless it already is. True when that sets it
    // moving: what changes it while drawing asks for the next frame then.
    pub fn turn(&mut self, shown: bool, calm: bool) -> bool {
        if shown == self.shown {
            return false;
        }
        if shown {
            self.show(calm);
        } else {
            self.hide(calm);
        }
        self.moving()
    }

    // Rising in and sinking out travel different distances: turning around
    // keeps the px it is drawn at and counts them against the new one.
    fn measure_from(&mut self, distance: f32) {
        let at = self.offset();
        let share = if distance != 0. { at / distance } else { 0. };
        self.away = Spring::new(share, RISE, 1.);
    }

    pub fn step(&mut self, dt: f32) {
        self.opacity.step(dt);
        self.away.step(dt);
    }

    pub fn moving(&self) -> bool {
        !self.opacity.is_settled() || !self.away.is_settled()
    }

    pub fn opacity(&self) -> f32 {
        self.opacity.value.clamp(0., 1.)
    }

    // Px below its resting place.
    pub fn offset(&self) -> f32 {
        if self.shown {
            self.away.value * self.rise
        } else {
            self.held + self.away.value * self.drop
        }
    }

    pub fn shown(&self) -> bool {
        self.shown
    }

    // Still drawn: shown, or on its way out. A surface on its way out takes
    // no clicks and no focus.
    pub fn visible(&self) -> bool {
        self.shown || self.moving() || self.opacity.value > 0.
    }
}

// A toast's fade and rise, and its place in the stack (toasts.rs): its
// slot, how many px above the stack's bottom it sits; its depth, 0 in front
// and one more for each toast in front of it, which narrows and dims it; its
// height while the one in front cuts it short; and how far it is swiped
// sideways. Each glides when the stack changes or fans out. No slot until
// the toast is first laid out, where it starts in place.
pub struct ToastFx {
    pub serial: u64,
    pub presence: Presence,
    pub slot: Option<Spring>,
    pub depth: Spring,
    pub tall: Option<Spring>,
    pub swipe: Spring,
    // Swiped away: it slides out instead of fading, and is gone once it
    // has.
    pub thrown: bool,
}

impl ToastFx {
    pub fn new(serial: u64, presence: Presence) -> ToastFx {
        ToastFx {
            serial,
            presence,
            slot: None,
            depth: Spring::new(0., RISE, 1.),
            tall: None,
            swipe: Spring::new(0., RISE, 1.),
            thrown: false,
        }
    }

    fn moving(&self) -> bool {
        self.presence.moving()
            || self.slot.is_some_and(|slot| !slot.is_settled())
            || !self.depth.is_settled()
            || self.tall.is_some_and(|tall| !tall.is_settled())
            || !self.swipe.is_settled()
    }

    // Still drawn: a thrown toast until it is out, any other while its
    // presence says so.
    pub fn visible(&self) -> bool {
        if self.thrown {
            !self.swipe.is_settled()
        } else {
            self.presence.visible()
        }
    }

    fn step(&mut self, dt: f32) {
        self.presence.step(dt);
        if let Some(slot) = &mut self.slot {
            slot.step_px(dt);
        }
        self.depth.step(dt);
        if let Some(tall) = &mut self.tall {
            tall.step_px(dt);
        }
        self.swipe.step_px(dt);
    }
}

// Where a segment sits in its segmented control, in design px from the
// control's first segment.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

// Which segmented control a thumb belongs to. Each one is drawn by exactly
// one control (a test in this file checks the views): two controls under
// one key would each record their own layout every paint, and the thumb
// would ask for frames forever.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum SlideKey {
    Mode,
    Program,
    OptionAsMeta,
    SleepIdle,
    Runaway,
    AwayBrake,
    Reserve,
    AwayAfter,
    RemindAfter,
    UndoCap,
    LineHeight,
    Cursor,
    Scrollback,
    LibraryView,
    LibraryAgent,
    UsageDays,
    NewTabProgram,
    Workspaces,
    AccountAgents,
}

// Each segmented control's segments as they were laid out last frame, by
// the control's key. The control writes it while it is painted
// (controls::slid, through `landed`) and Fx::thumb aims at it on the next
// render.
pub type Laid = Rc<RefCell<HashMap<SlideKey, Vec<Rect>>>>;

// Records where control `key`'s segments landed this paint. True when they
// moved, so the control must draw once more for its thumb to follow; the
// same layout again, or one off by a scroll's fraction of a pixel, is false,
// so a settled control asks for nothing.
pub fn landed(laid: &Laid, key: SlideKey, rects: Vec<Rect>) -> bool {
    let mut known = laid.borrow_mut();
    let same = known.get(&key).is_some_and(|was| {
        was.len() == rects.len() && was.iter().zip(&rects).all(|(a, b)| near(*a, *b))
    });
    if !same {
        known.insert(key, rects);
    }
    !same
}

// Scrolling moves every segment by a fraction of a pixel; that is not a new
// layout.
fn near(a: Rect, b: Rect) -> bool {
    let close = |a: f32, b: f32| (a - b).abs() < 0.01;
    close(a.x, b.x) && close(a.y, b.y) && close(a.w, b.w) && close(a.h, b.h)
}

// A segmented control's thumb, gliding from one choice to the next.
#[derive(Clone, Copy, Debug)]
struct Thumb {
    x: Spring,
    y: Spring,
    w: Spring,
    chosen: usize,
}

impl Thumb {
    fn at(rect: Rect, chosen: usize) -> Thumb {
        Thumb {
            x: Spring::new(rect.x, SLIDE, 1.),
            y: Spring::new(rect.y, SLIDE, 1.),
            w: Spring::new(rect.w, SLIDE, 1.),
            chosen,
        }
    }

    fn springs(&mut self) -> [&mut Spring; 3] {
        [&mut self.x, &mut self.y, &mut self.w]
    }

    fn moving(&self) -> bool {
        !self.x.is_settled() || !self.y.is_settled() || !self.w.is_settled()
    }
}

// Dialogs and sheets have no place here: they open and close in one frame,
// as a desktop's own do. Menus, popovers and palettes close that way too,
// and come in on `popover`'s short fade.
pub struct Fx {
    pub toasts: Vec<ToastFx>,
    // The settings' switches, 0 off to 1 on, by name.
    pub knobs: HashMap<&'static str, Spring>,
    // The segmented controls' thumbs, and where their segments were laid
    // out, by the control's name.
    thumbs: HashMap<SlideKey, Thumb>,
    pub laid: Laid,
    // Their segments' focus handles, one for each segment last laid out:
    // the keys stop at a control once and the arrows move inside it.
    stops: HashMap<SlideKey, Vec<FocusHandle>>,
    // When each tab started waiting on you, while its halo plays.
    pub pulses: HashMap<TabId, Instant>,
    // The row the switcher jumped to, while its ring fades.
    pub locate: Option<(TabId, Instant)>,
    // The welcome's recent sessions, when the scan brings them after the
    // welcome is already up: they fade in where they land.
    pub recent: Presence,
    calm: bool,
    // The tab whose path the pane header just copied, while it says so; the
    // task puts the path back and is dropped when a new copy replaces it.
    pub copied: Option<(TabId, Task<()>)>,
    // The "new output" pill over a terminal scrolled back while lines
    // arrive under it.
    pub new_output: Presence,
    // The menu, popover or palette open now coming in, and which one it is
    // (Fx::pop), so the next one plays from the start.
    pub popover: Presence,
    pub popped: Option<u64>,
    // The focus ring of a split, gliding from pane to pane: x, y, width and
    // height in design px within the pane area. None with one pane.
    ring: Option<[Spring; 4]>,
    // The tab whose pane the ring was last around, and that pane's place.
    ring_holder: (TabId, usize),
    // A drag's preview over the panes (panes.rs): one card per pane of
    // the layout a drop would leave, by the tab it shows, each gliding to
    // its pane's rectangle, and how much the preview shows.
    cards: Vec<(TabId, [Spring; 4])>,
    cards_shown: Spring,
    // Switching workspaces (ui/workspaces.rs): how far the one coming in
    // has arrived, 0 to 1, from which side, and the one on screen last
    // frame, by id, which tells a switch from any other frame.
    space_in: Spring,
    space_from: f32,
    pub space_seen: Option<String>,
}

impl Fx {
    pub fn new() -> Fx {
        Fx {
            toasts: Vec::new(),
            knobs: HashMap::new(),
            thumbs: HashMap::new(),
            laid: Laid::default(),
            stops: HashMap::new(),
            pulses: HashMap::new(),
            locate: None,
            recent: Presence::new(0., 0.),
            calm: false,
            copied: None,
            new_output: Presence::new(NEW_OUTPUT_RISE, 0.),
            popover: Presence::popping(0.),
            popped: None,
            ring: None,
            ring_holder: (TabId::default(), 0),
            cards: Vec::new(),
            cards_shown: Spring::new(0., super::style::FADE, 1.),
            space_in: Spring::new(1., super::style::OPEN, 1.),
            space_from: 0.,
            space_seen: None,
        }
    }

    // Another workspace came on screen: it slides in from `side` (1 from
    // the right, -1 from the left). A second switch midway starts the new
    // one's slide, since what was coming in is gone. Calm cuts.
    pub fn slide_space(&mut self, side: f32, calm: bool) {
        self.space_from = side;
        self.space_in = Spring::new(if calm { 1. } else { 0. }, super::style::OPEN, 1.);
        self.space_in.set_target(1.);
    }

    // Where the workspace on screen is drawn this frame: how far to its
    // side, in design px, and how visible. (0, 1) at rest.
    pub fn space_shift(&self) -> (f32, f32) {
        let arrived = self.space_in.value.clamp(0., 1.);
        let from = super::style::SLIDE_SPACE_FROM;
        (
            (1. - arrived) * super::style::SLIDE_SPACE * self.space_from,
            from + (1. - from) * arrived,
        )
    }

    // Where each card of the drag's preview is this frame, heading for
    // `to`, the panes of the layout a drop would leave. A card already
    // shown glides on from where it is, so the cards make room as the
    // pointer moves between zones; a new one starts where its tab's pane
    // is now (`from`), or at its place when its tab is off screen. Calm
    // puts each one in its place.
    pub fn cards(&mut self, to: &[(TabId, Rect)], from: &[(TabId, Rect)], calm: bool) {
        let spring = |v: f32| Spring::new(v, super::style::OPEN, 1.);
        let mut next = Vec::with_capacity(to.len());
        for &(id, r) in to {
            let start = from.iter().find(|(i, _)| *i == id).map_or(r, |&(_, s)| s);
            let mut springs = match self.cards.iter().find(|(i, _)| *i == id) {
                Some(&(_, springs)) => springs,
                None => [start.x, start.y, start.w, start.h].map(spring),
            };
            for (s, v) in springs.iter_mut().zip([r.x, r.y, r.w, r.h]) {
                s.set_target(v);
                if calm {
                    s.snap();
                }
            }
            next.push((id, springs));
        }
        self.cards = next;
        self.cards_shown.set_target(1.);
        if calm {
            self.cards_shown.snap();
        }
    }

    // The preview goes: the cards fade where they are, which after a drop
    // is over the panes they turned into. Once faded they are forgotten,
    // so the next drag's cards start from the panes again.
    pub fn cards_away(&mut self, calm: bool) {
        self.cards_shown.set_target(0.);
        if calm {
            self.cards_shown.snap();
            self.cards.clear();
        }
    }

    // The cards to draw this frame and how opaque the preview is.
    pub fn cards_now(&self) -> (Vec<(TabId, Rect)>, f32) {
        let cards = self.cards.iter().map(|(id, s)| {
            let [x, y, w, h] = s.map(|s| s.value);
            (*id, Rect { x, y, w, h })
        });
        (cards.collect(), self.cards_shown.value.clamp(0., 1.))
    }

    pub fn cards_moving(&self) -> bool {
        !self.cards_shown.is_settled()
            || (self.cards.iter()).any(|(_, s)| s.iter().any(|s| !s.is_settled()))
    }

    // Where the focus ring is this frame, heading for `to`, the pane of the
    // tab that has the keys, with that pane's place (Kennel::ring_holder).
    // It glides only when the keys go to another tab or their tab to
    // another place, by a swap or a drop: a pane that only changed size
    // takes the ring with it, or it would trail its edges while a divider
    // or the window moves. A ring seen for the first time is just there,
    // and calm jumps it.
    pub fn ring(&mut self, holder: (TabId, usize), to: Rect, calm: bool) -> Rect {
        let target = [to.x, to.y, to.w, to.h];
        let moved = std::mem::replace(&mut self.ring_holder, holder) != holder;
        let ring = self
            .ring
            .get_or_insert_with(|| target.map(|v| Spring::new(v, super::style::OPEN, 1.)));
        for (spring, value) in ring.iter_mut().zip(target) {
            // A glide already under way goes on to the pane's new place.
            let gliding = !spring.is_settled();
            spring.set_target(value);
            if calm || !(moved || gliding) {
                spring.snap();
            }
        }
        let [x, y, w, h] = ring.map(|s| s.value);
        Rect { x, y, w, h }
    }

    pub fn ring_moving(&self) -> bool {
        self.ring.iter().flatten().any(|s| !s.is_settled())
    }

    // Back to one pane: the next split's ring starts where it lands.
    pub fn drop_ring(&mut self) {
        self.ring = None;
    }

    // Moves everything on by `dt` seconds (the sidebar's clock, so both
    // play at the same pace) and forgets what has finished.
    pub fn step(&mut self, dt: f32, now: Instant, calm: bool) {
        self.calm = calm;
        self.recent.step(dt);
        for toast in &mut self.toasts {
            toast.step(dt);
        }
        self.toasts.retain(ToastFx::visible);
        for knob in self.knobs.values_mut() {
            knob.step(dt);
        }
        for thumb in self.thumbs.values_mut() {
            for spring in thumb.springs() {
                spring.step_px(dt);
            }
        }
        let halo = self.halo_for();
        self.pulses.retain(|_, at| since(now, *at) < halo);
        self.locate = self
            .locate
            .filter(|(_, at)| !calm && since(now, *at) < LOCATE);
        self.new_output.step(dt);
        self.popover.step(dt);
        for spring in self.ring.iter_mut().flatten() {
            spring.step_px(dt);
        }
        self.cards_shown.step(dt);
        self.space_in.step(dt);
        for spring in self.cards.iter_mut().flat_map(|(_, s)| s.iter_mut()) {
            spring.step_px(dt);
        }
        if self.cards_shown.target() == 0. && self.cards_shown.is_settled() {
            self.cards.clear();
        }
    }

    // Whether another frame is needed.
    pub fn moving(&self) -> bool {
        self.recent.moving()
            || self.toasts.iter().any(ToastFx::moving)
            || self.knobs.values().any(|knob| !knob.is_settled())
            || self.thumbs_moving()
            // A still halo needs no frames while it shows, only one when it
            // ends (still_halo_ends).
            || (!self.calm && !self.pulses.is_empty())
            || self.locate.is_some()
            || self.new_output.moving()
            || self.popover.moving()
            || self.ring.iter().flatten().any(|s| !s.is_settled())
            || self.cards_moving()
            || !self.space_in.is_settled()
    }

    // The floating surface `which` is open (None: nothing that pops is).
    // One that wasn't open last frame starts coming in; true when that sets
    // it moving, so the caller asks for the next frame. Which side it comes
    // from is the drawing's (Workspace::popped_in).
    pub fn pop(&mut self, which: Option<u64>, calm: bool) -> bool {
        if which == self.popped {
            return false;
        }
        self.popped = which;
        if which.is_none() {
            return false;
        }
        self.popover = Presence::popping(POP);
        self.popover.show(calm);
        self.popover.moving()
    }

    fn halo_for(&self) -> Duration {
        if self.calm {
            STILL_HALO
        } else {
            PULSE * PULSES
        }
    }

    // Where a switch's knob is, heading for on or off. A switch seen for the
    // first time is just there.
    pub fn knob(&mut self, name: &'static str, on: bool, calm: bool) -> f32 {
        let target = if on { 1. } else { 0. };
        let knob = self
            .knobs
            .entry(name)
            .or_insert_with(|| Spring::new(target, KNOB, 1.));
        knob.set_target(target);
        if calm {
            knob.snap();
        }
        knob.value
    }

    // A focus handle for each of control `key`'s segments as last laid
    // out, kept from frame to frame so the keys stay on a segment. Before
    // its first layout there are none, and its segments are tab stops of
    // their own for that one frame.
    pub fn stops(&mut self, key: SlideKey, cx: &App) -> Vec<FocusHandle> {
        let laid = self.laid.borrow().get(&key).map(Vec::len);
        let stops = self.stops.entry(key).or_default();
        while stops.len() < laid.unwrap_or(0) {
            stops.push(cx.focus_handle());
        }
        // A control laid out with fewer segments (a workspace deleted)
        // drops their handles, so the arrows never send the keys to one
        // nothing draws. A layout forgotten (forget_thumbs) keeps them, so
        // the keys can come back to a segment when a dialog closes.
        if let Some(laid) = laid {
            stops.truncate(laid);
        }
        stops.clone()
    }

    // With the keys on a segment of a segmented control, that control's
    // last segment (or its first, going back): tab leaves the control from
    // there, so it never stops at the control's own chosen segment on its
    // way out.
    pub fn segments_end(&self, focused: &FocusHandle, forward: bool) -> Option<FocusHandle> {
        let laid = self.laid.borrow();
        self.stops.iter().find_map(|(key, stops)| {
            let drawn = &stops[..laid.get(key).map_or(0, Vec::len).min(stops.len())];
            if !drawn.contains(focused) {
                return None;
            }
            match forward {
                true => drawn.last().cloned(),
                false => drawn.first().cloned(),
            }
        })
    }

    // Where segmented control `key`'s thumb is drawn, heading for segment
    // `chosen`. None until the control has been laid out once, or with
    // nothing chosen: then the chosen segment is lifted where it stands.
    pub fn thumb(&mut self, key: SlideKey, chosen: Option<usize>, calm: bool) -> Option<Rect> {
        let chosen = chosen?;
        let target = *self.laid.borrow().get(&key)?.get(chosen)?;
        let thumb = self
            .thumbs
            .entry(key)
            .or_insert_with(|| Thumb::at(target, chosen));
        // A new choice glides there. The same choice laid out anew (a wider
        // window, a label turning medium) is just there, unless the thumb
        // is still on its way, when it bends towards the new place.
        let glide = thumb.chosen != chosen || thumb.moving();
        thumb.chosen = chosen;
        for (spring, to) in thumb
            .springs()
            .into_iter()
            .zip([target.x, target.y, target.w])
        {
            spring.set_target(to);
            if calm || !glide {
                spring.snap();
            }
        }
        Some(Rect {
            x: thumb.x.value,
            y: thumb.y.value,
            w: thumb.w.value,
            h: target.h,
        })
    }

    pub fn thumbs_moving(&self) -> bool {
        self.thumbs.values().any(Thumb::moving)
    }

    // A surface opening lays its controls out afresh, so their thumbs start
    // where they are, not where another surface's were.
    pub fn forget_thumbs(&mut self) {
        self.thumbs.clear();
        self.laid.borrow_mut().clear();
    }

    // The tab started waiting on you: its halo plays once.
    pub fn pulse(&mut self, tab: TabId, now: Instant) {
        self.pulses.insert(tab, now);
    }

    // When the first still halo under calm is over, for the one redraw that
    // takes it away. None without calm, where the halo asks for frames.
    pub fn still_halo_ends(&self) -> Option<Instant> {
        if !self.calm {
            return None;
        }
        self.pulses
            .values()
            .min()
            .map(|at| *at + stretched(STILL_HALO))
    }

    // The halo's alpha on a tab's glyph now, None once it is over: two sine
    // beats, or a still halo under calm.
    pub fn halo(&self, tab: TabId, now: Instant) -> Option<f32> {
        let at = self.pulses.get(&tab)?;
        let t = since(now, *at);
        if t >= self.halo_for() {
            return None;
        }
        if self.calm {
            return Some(STILL_ALPHA);
        }
        let beat = t.as_secs_f32() / PULSE.as_secs_f32();
        Some(HALO_ALPHA * (beat.fract() * PI).sin())
    }

    // The ring on the row the switcher jumped to: 1 fading to 0, eased out.
    pub fn located(&self, tab: TabId, now: Instant) -> Option<f32> {
        let (id, at) = self.locate?;
        let t = since(now, at).as_secs_f32() / LOCATE.as_secs_f32();
        (id == tab && t < 1.).then(|| (1. - t).powi(3))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME: f32 = 1. / 60.;

    fn settle(p: &mut Presence) -> f32 {
        let mut t = 0.;
        while p.moving() && t < 5. {
            p.step(FRAME);
            t += FRAME;
        }
        t
    }

    // A menu, popover or palette comes in once when it opens, quicker than
    // a toast, from POP px off; moving its highlight doesn't start it again,
    // closing lets the next one play, and calm puts it in place at once.
    #[test]
    fn what_floats_pops_in_once_when_it_opens() {
        let mut fx = Fx::new();
        assert!(!fx.pop(None, false));
        assert!(fx.pop(Some(7), false));
        assert!(fx.popover.opacity() < 0.01);
        assert!((fx.popover.offset() - POP).abs() < 1e-3);
        fx.step(FRAME, Instant::now(), false);
        assert!(!fx.pop(Some(7), false), "the same one again");
        let popped = settle(&mut fx.popover);
        let mut toast = Presence::new(POP, 0.);
        toast.show(false);
        assert!(popped < settle(&mut toast), "{popped}");
        assert!(fx.popover.opacity() > 0.99 && fx.popover.offset().abs() < 0.01);
        assert!(!fx.moving());
        assert!(!fx.pop(None, false));
        assert!(!fx.pop(Some(7), true), "calm: in place, nothing to draw");
        assert!(fx.popover.opacity() > 0.99 && fx.popover.offset() == 0.);
    }

    #[test]
    fn the_ring_glides_to_another_pane_and_keeps_to_its_own_as_it_resizes() {
        let mut fx = Fx::new();
        let left = Rect {
            x: 0.,
            y: 0.,
            w: 400.,
            h: 600.,
        };
        let right = Rect { x: 400., ..left };
        // Just there the first time.
        assert_eq!(fx.ring((1, 0), left, false).x, 0.);
        assert!(!fx.ring_moving());
        // The keys go to the other pane: it glides.
        assert_eq!(fx.ring((2, 1), right, false).x, 0.);
        assert!(fx.ring_moving());
        for _ in 0..120 {
            fx.step(FRAME, Instant::now(), false);
        }
        assert!(!fx.ring_moving());
        // A divider drag moves its pane's edge: the ring is on it at once.
        let wider = Rect {
            x: 300.,
            w: 500.,
            ..right
        };
        let at = fx.ring((2, 1), wider, false);
        assert_eq!((at.x, at.w), (300., 500.));
        assert!(!fx.ring_moving());
        // Calm jumps a move between panes too.
        assert_eq!(fx.ring((1, 0), left, true).x, 0.);
        assert!(!fx.ring_moving());
        // A swap takes the tab with the keys to the other pane: it glides
        // there too.
        assert_eq!(fx.ring((1, 1), right, false).x, 0.);
        assert!(fx.ring_moving());
    }

    #[test]
    fn the_preview_cards_glide_make_room_fade_and_rest() {
        let mut fx = Fx::new();
        let whole = Rect {
            x: 0.,
            y: 0.,
            w: 800.,
            h: 600.,
        };
        let left = Rect { w: 400., ..whole };
        let right = Rect { x: 400., ..left };
        // Tab 1 is on screen in the whole area; held over its right, tab 2
        // would come in beside it. 1's card starts at its pane and glides
        // to the left half; 2's is in its place at once, fading in.
        fx.cards(&[(1, left), (2, right)], &[(1, whole)], false);
        let (cards, shown) = fx.cards_now();
        assert_eq!(cards, [(1, whole), (2, right)]);
        assert_eq!(shown, 0.);
        assert!(fx.cards_moving() && fx.moving());
        for _ in 0..120 {
            fx.step(FRAME, Instant::now(), false);
        }
        assert_eq!(fx.cards_now(), (vec![(1, left), (2, right)], 1.));
        assert!(!fx.cards_moving());
        // Over another zone the same cards glide on from where they are.
        fx.cards(&[(2, left), (1, right)], &[(1, whole)], false);
        assert_eq!(fx.cards_now().0, [(2, right), (1, left)]);
        assert!(fx.cards_moving());
        // Let go: they fade where they are heading, then are forgotten and
        // nothing asks for a frame.
        fx.cards_away(false);
        for _ in 0..120 {
            fx.step(FRAME, Instant::now(), false);
        }
        assert_eq!(fx.cards_now(), (Vec::new(), 0.));
        assert!(!fx.cards_moving() && !fx.moving());
        // Calm: in place and fully shown at once, and gone at once.
        fx.cards(&[(1, left), (2, right)], &[(1, whole)], true);
        assert_eq!(fx.cards_now(), (vec![(1, left), (2, right)], 1.));
        assert!(!fx.cards_moving());
        fx.cards_away(true);
        assert_eq!(fx.cards_now(), (Vec::new(), 0.));
    }

    #[test]
    fn a_show_settles_and_stops() {
        let mut p = Presence::new(6., 0.);
        assert!(!p.visible());
        p.show(false);
        assert!(p.moving());
        assert_eq!((p.opacity(), p.offset()), (0., 6.));
        let took = settle(&mut p);
        assert!(took < 0.6, "{took}");
        assert!(!p.moving());
        assert_eq!((p.opacity(), p.offset()), (1., 0.));
    }

    #[test]
    fn a_hide_stays_visible_until_it_settles() {
        let mut p = Presence::new(8., 4.);
        p.show(true);
        p.hide(false);
        assert!(p.visible() && !p.shown());
        p.step(FRAME);
        assert!(p.visible());
        assert!(p.offset() > 0. && p.offset() <= 4.);
        settle(&mut p);
        assert!(!p.visible());
        assert_eq!(p.opacity(), 0.);
        // A fade out is quicker than a fade in.
        let mut q = Presence::new(8., 4.);
        q.show(false);
        let fade_in = settle(&mut q);
        q.hide(false);
        assert!(settle(&mut q) < fade_in);
    }

    #[test]
    fn a_fade_that_does_not_rise_is_over_with_its_opacity() {
        let mut p = Presence::new(0., 0.);
        p.show(false);
        assert_eq!(p.offset(), 0.);
        while !p.opacity.is_settled() {
            p.step(FRAME);
        }
        assert!(!p.moving());
    }

    #[test]
    fn calm_snaps() {
        let mut p = Presence::new(6., 4.);
        p.show(true);
        assert!(!p.moving());
        assert_eq!((p.opacity(), p.offset()), (1., 0.));
        p.hide(true);
        assert!(!p.visible());
        let mut fx = Fx::new();
        assert_eq!(fx.knob("notify", true, false), 1.);
        assert_eq!(fx.knob("notify", false, true), 0.);
        assert!(!fx.moving());
    }

    #[test]
    fn a_knob_travels_then_rests() {
        let mut fx = Fx::new();
        let now = Instant::now();
        fx.knob("notify", false, false);
        fx.knob("notify", true, false);
        assert!(fx.moving());
        for _ in 0..60 {
            fx.step(FRAME, now, false);
        }
        assert!(!fx.moving());
        assert_eq!(fx.knob("notify", true, false), 1.);
    }

    // Segments of these widths side by side, 2 px apart.
    fn row(widths: &[f32]) -> Vec<Rect> {
        let mut x = 0.;
        widths
            .iter()
            .map(|&w| {
                let rect = Rect {
                    x,
                    y: 0.,
                    w,
                    h: 24.,
                };
                x += w + 2.;
                rect
            })
            .collect()
    }

    fn lay(fx: &Fx, key: SlideKey, widths: &[f32]) {
        fx.laid.borrow_mut().insert(key, row(widths));
    }

    // One frame the way the views run it: render asks for the thumb and for
    // a frame while it moves (Workspace::slide), paint records the layout
    // and asks for one more when it moved (controls::slid). True when the
    // frame asked for another.
    fn frame(fx: &mut Fx, chosen: usize, widths: &[f32], now: Instant) -> bool {
        fx.thumb(SlideKey::Mode, Some(chosen), false);
        let gliding = fx.thumbs_moving();
        let moved = landed(&fx.laid, SlideKey::Mode, row(widths));
        fx.step(FRAME, now, false);
        gliding || moved
    }

    #[test]
    fn a_settled_segmented_control_asks_for_no_frames() {
        let mut fx = Fx::new();
        let now = Instant::now();
        let widths = [60., 40., 50.];
        // The first paint lays it out, and one more draws the thumb there.
        assert!(frame(&mut fx, 0, &widths, now));
        assert!(!frame(&mut fx, 0, &widths, now));
        // A new choice glides for a while, then the frames stop.
        let mut asked = 0;
        while frame(&mut fx, 2, &widths, now) {
            asked += 1;
            assert!(asked < 60, "still asking for frames after {asked}");
        }
        assert!(asked > 1);
        assert!(!fx.moving());
        // At rest it stays quiet, even when a scroll nudges every segment
        // by a fraction of a pixel.
        let nudged = [60.004, 40., 50.];
        for _ in 0..30 {
            assert!(!frame(&mut fx, 2, &widths, now));
            assert!(!frame(&mut fx, 2, &nudged, now));
        }
        // A real relayout asks for exactly one frame, to draw the thumb
        // where it went.
        assert!(frame(&mut fx, 2, &[70., 40., 50.], now));
        assert!(!frame(&mut fx, 2, &[70., 40., 50.], now));
    }

    // Two controls under one key would overwrite each other's layout every
    // paint and never settle, so every key is drawn by exactly one call in
    // the views.
    #[test]
    fn each_segmented_control_has_a_key_of_its_own() {
        // A new key fails to compile here until it is listed below too.
        let _listed = |key: SlideKey| match key {
            SlideKey::Mode
            | SlideKey::Program
            | SlideKey::OptionAsMeta
            | SlideKey::SleepIdle
            | SlideKey::Runaway
            | SlideKey::AwayBrake
            | SlideKey::Reserve
            | SlideKey::AwayAfter
            | SlideKey::RemindAfter
            | SlideKey::UndoCap
            | SlideKey::LineHeight
            | SlideKey::Cursor
            | SlideKey::Scrollback
            | SlideKey::LibraryView
            | SlideKey::LibraryAgent
            | SlideKey::UsageDays
            | SlideKey::NewTabProgram
            | SlideKey::Workspaces
            | SlideKey::AccountAgents => (),
        };
        let keys = [
            SlideKey::Mode,
            SlideKey::Program,
            SlideKey::OptionAsMeta,
            SlideKey::SleepIdle,
            SlideKey::Runaway,
            SlideKey::AwayBrake,
            SlideKey::Reserve,
            SlideKey::AwayAfter,
            SlideKey::RemindAfter,
            SlideKey::UndoCap,
            SlideKey::LineHeight,
            SlideKey::Cursor,
            SlideKey::Scrollback,
            SlideKey::LibraryView,
            SlideKey::LibraryAgent,
            SlideKey::UsageDays,
            SlideKey::NewTabProgram,
            SlideKey::Workspaces,
            SlideKey::AccountAgents,
        ];
        let ui = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/ui");
        let mut texts = Vec::new();
        for entry in std::fs::read_dir(&ui).unwrap() {
            let path = entry.unwrap().path();
            // The views only: fx.rs and the focus tests name keys too.
            let view = path
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name != "fx.rs" && !name.ends_with("_tests.rs"));
            if view {
                texts.push(std::fs::read_to_string(&path).unwrap());
            }
        }
        for key in keys {
            let pattern = format!("SlideKey::{key:?}");
            // Whole words only, so Program doesn't count NewTabProgram.
            let uses: usize = texts
                .iter()
                .map(|t| {
                    t.match_indices(&pattern)
                        .filter(|(at, _)| {
                            !t[at + pattern.len()..]
                                .starts_with(|c: char| c.is_alphanumeric() || c == '_')
                        })
                        .count()
                })
                .sum();
            assert_eq!(uses, 1, "{pattern} is used {uses} times in the views");
        }
    }

    #[test]
    fn a_thumb_glides_only_when_the_choice_changes() {
        let mut fx = Fx::new();
        let now = Instant::now();
        // Not laid out yet: the chosen segment lifts itself.
        assert_eq!(fx.thumb(SlideKey::Mode, Some(0), false), None);
        lay(&fx, SlideKey::Mode, &[60., 40., 50.]);
        assert_eq!(fx.thumb(SlideKey::Mode, Some(0), false).unwrap().x, 0.);
        assert!(!fx.moving());
        // A new choice: it sets off, then rests on the segment.
        let first = fx.thumb(SlideKey::Mode, Some(2), false).unwrap();
        assert_eq!((first.x, first.w), (0., 60.));
        assert!(fx.moving());
        fx.step(FRAME, now, false);
        let between = fx.thumb(SlideKey::Mode, Some(2), false).unwrap();
        assert!(between.x > 0. && between.x < 104., "{between:?}");
        for _ in 0..60 {
            fx.step(FRAME, now, false);
        }
        assert!(!fx.moving());
        assert_eq!(
            fx.thumb(SlideKey::Mode, Some(2), false),
            Some(Rect {
                x: 104.,
                y: 0.,
                w: 50.,
                h: 24.
            })
        );
        // Laid out anew under the same choice: there at once.
        lay(&fx, SlideKey::Mode, &[70., 40., 50.]);
        assert_eq!(fx.thumb(SlideKey::Mode, Some(2), false).unwrap().x, 114.);
        assert!(!fx.moving());
        // Calm snaps a new choice too, and nothing chosen draws no thumb.
        assert_eq!(fx.thumb(SlideKey::Mode, Some(1), true).unwrap().x, 72.);
        assert!(!fx.moving());
        assert_eq!(fx.thumb(SlideKey::Mode, None, false), None);
        fx.forget_thumbs();
        assert_eq!(fx.thumb(SlideKey::Mode, Some(1), false), None);
    }

    #[test]
    fn a_pulse_ends_after_two_beats() {
        let mut fx = Fx::new();
        let start = Instant::now();
        fx.pulse(7, start);
        assert!(fx.moving());
        let mid = start + PULSE / 2;
        assert!((fx.halo(7, mid).unwrap() - HALO_ALPHA).abs() < 1e-3);
        assert!(fx.halo(8, mid).is_none());
        let almost = start + Duration::from_millis(1390);
        fx.step(FRAME, almost, false);
        assert!(fx.halo(7, almost).is_some());
        let after = start + Duration::from_millis(1400);
        fx.step(FRAME, after, false);
        assert!(fx.halo(7, after).is_none());
        assert!(!fx.moving());
    }

    #[test]
    fn calm_halos_hold_still_and_once_only_moments_skip() {
        let mut fx = Fx::new();
        let start = Instant::now();
        fx.pulse(1, start);
        fx.locate = Some((1, start));
        fx.step(0., start, true);
        assert_eq!(fx.halo(1, start + PULSE / 4), Some(STILL_ALPHA));
        // Still, so it asks for no frames while it shows, only for the one
        // that ends it.
        assert!(!fx.moving());
        assert_eq!(fx.still_halo_ends(), Some(start + STILL_HALO));
        assert!(fx.locate.is_none());
        fx.step(0., start + STILL_HALO, true);
        assert!(!fx.moving());
        assert_eq!(fx.still_halo_ends(), None);
    }

    #[test]
    fn turning_moves_only_on_a_change_and_calm_needs_no_frames() {
        let mut p = Presence::new(4., 0.);
        assert!(!p.turn(false, false));
        assert!(p.turn(true, false));
        assert!(!p.turn(true, false));
        settle(&mut p);
        assert!(p.turn(false, false));
        settle(&mut p);
        // Under calm it is just there and gone: nothing to draw frames for.
        assert!(!p.turn(true, true));
        assert_eq!((p.opacity(), p.offset()), (1., 0.));
        assert!(!p.turn(false, true));
        assert!(!p.visible());
    }

    // One of Fx's presences, picked out of it.
    type Of = fn(&mut Fx) -> &mut Presence;

    // Steps it until it rests, checking that Fx asks for a frame on every
    // one it moves in: what only asks when it turns would freeze otherwise.
    // Seconds it took.
    fn played(fx: &mut Fx, of: Of, name: &str) -> f32 {
        let now = Instant::now();
        let mut t = 0.;
        while of(fx).moving() {
            assert!(fx.moving(), "{name} moves without asking for a frame");
            assert!(t < 2., "{name} never settles");
            fx.step(FRAME, now, false);
            t += FRAME;
        }
        assert!(!fx.moving(), "{name} asks for frames at rest");
        t
    }

    #[test]
    fn what_brings_news_settles_and_then_asks_for_no_frames() {
        let surfaces: [(&str, Of); 2] = [
            ("recent", |fx| &mut fx.recent),
            ("new_output", |fx| &mut fx.new_output),
        ];
        for (name, of) in surfaces {
            let mut fx = Fx::new();
            assert!(!fx.moving());
            of(&mut fx).show(false);
            let came = played(&mut fx, of, name);
            assert!(came < 0.6, "{name} {came}");
            assert_eq!(of(&mut fx).opacity(), 1.);
            of(&mut fx).hide(false);
            let went = played(&mut fx, of, name);
            assert!(went < 0.3, "{name} {went}");
            assert!(!of(&mut fx).visible());
        }
    }

    // Every spring outside the motion modules' tests takes its response
    // from style.rs by name, so the app keeps one set of timings; and the
    // surfaces that open in one frame (menus, popovers, dialogs, palettes,
    // tooltips) hold no spring or presence at all.
    #[test]
    fn motion_takes_its_timings_from_style_and_menus_have_none() {
        let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut paths = Vec::new();
        for dir in ["ui", "terminal"] {
            for entry in std::fs::read_dir(src.join(dir)).unwrap() {
                paths.push(entry.unwrap().path());
            }
        }
        for path in paths {
            let name = path.file_name().unwrap().to_string_lossy().to_string();
            if name == "spring.rs" || !name.ends_with(".rs") {
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap();
            let code = text.split("#[cfg(test)]").next().unwrap();
            for call in ["Spring::new(", "set_response("] {
                for (at, _) in code.match_indices(call) {
                    let args = &code[at + call.len()..];
                    let args = &args[..args.find(')').unwrap()];
                    let response = args.split(',').rev().nth(1).unwrap_or(args).trim();
                    // A name (OPEN, super::style::OPEN, a choice of two),
                    // never a number written out.
                    assert!(
                        !response.contains(|c: char| c.is_ascii_digit()),
                        "{name}: {call}{args}) names no timing from style.rs"
                    );
                }
            }
            if [
                "menu.rs",
                "overlay.rs",
                "controls.rs",
                "confirm.rs",
                "picker.rs",
            ]
            .contains(&name.as_str())
            {
                for word in ["Spring", "Presence"] {
                    assert!(!code.contains(word), "{name} moves with a {word}");
                }
            }
        }
    }
}
