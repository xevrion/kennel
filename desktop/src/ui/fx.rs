// Motion outside the sidebar: surfaces that fade and rise in and out, the
// switch knobs, and the few moments that play once (a tab starting to wait
// on you, a jump to a row, the first welcome). Like motion.rs, nothing here
// asks for a frame once it has settled, and calm (reduced motion, software
// rendering) snaps everything.

use std::collections::HashMap;
use std::f32::consts::PI;
use std::time::{Duration, Instant};

use gpui_kit::Task;

use super::spring::Spring;
use super::style::{ENTER, EXIT, KNOB, LOCATE, PULSE, PULSES, RISE, STAGGER};

// A tab's id, as in Tab::id.
pub type TabId = u64;

// Under calm the waiting halo does not pulse; it shows this long, still.
const STILL_HALO: Duration = Duration::from_secs(2);
// The halo at its brightest, and held still under calm.
const HALO_ALPHA: f32 = 0.4;
const STILL_ALPHA: f32 = 0.25;
// The welcome's three chunks have all arrived by then.
const WELCOME: Duration = Duration::from_millis(2 * STAGGER.as_millis() as u64 + 450);
// How far the "new output" pill rises into place.
const NEW_OUTPUT_RISE: f32 = 4.;

// Something that appears and goes: fades in while rising `rise` px into
// place, fades out while sinking `drop` px. Interrupting either way turns it
// around from where it is.
#[derive(Clone, Copy, Debug)]
pub struct Presence {
    // 0 gone to 1 shown.
    opacity: Spring,
    // How far from its place it is drawn, as a share of the distance it
    // travels, so the spring's rest test means the same as for opacity.
    away: Spring,
    rise: f32,
    drop: f32,
    shown: bool,
}

impl Presence {
    pub fn new(rise: f32, drop: f32) -> Presence {
        Presence {
            opacity: Spring::new(0., ENTER, 1.),
            away: Spring::new(0., RISE, 1.),
            rise,
            drop,
            shown: false,
        }
    }

    pub fn show(&mut self, calm: bool) {
        if !self.visible() {
            // From below its place, or straight in when it does not rise.
            self.away = Spring::new(1., RISE, 1.);
        } else if !self.shown {
            self.measure_from(self.rise);
        }
        self.shown = true;
        self.opacity.set_response(ENTER, 1.);
        self.opacity.set_target(1.);
        self.away.set_response(RISE, 1.);
        self.away.set_target(0.);
        if calm {
            self.opacity.snap();
            self.away.snap();
        }
    }

    pub fn hide(&mut self, calm: bool) {
        if self.shown {
            self.measure_from(self.drop);
        }
        self.shown = false;
        self.opacity.set_response(EXIT, 1.);
        self.opacity.set_target(0.);
        self.away.set_response(EXIT, 1.);
        self.away.set_target(if self.drop > 0. { 1. } else { 0. });
        if calm {
            self.opacity.snap();
            self.away.snap();
        }
    }

    // Rising in and sinking out travel different distances: turning around
    // keeps the px it is drawn at and counts them against the new one.
    fn measure_from(&mut self, distance: f32) {
        let at = self.offset();
        let share = if distance > 0. { at / distance } else { 0. };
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
        let distance = if self.shown { self.rise } else { self.drop };
        self.away.value * distance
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

// A toast's fade and rise, and its slot: how many px above the stack's
// bottom it sits, which glides as toasts below it come and go. No slot
// until the toast is first laid out, where it starts in place.
pub struct ToastFx {
    pub serial: u64,
    pub presence: Presence,
    pub slot: Option<Spring>,
}

impl ToastFx {
    fn moving(&self) -> bool {
        self.presence.moving() || self.slot.is_some_and(|slot| !slot.is_settled())
    }
}

pub struct Fx {
    // The open dialog, and the open menu or popover.
    pub overlay: Presence,
    pub popover: Presence,
    pub toasts: Vec<ToastFx>,
    // The settings' switches, 0 off to 1 on, by name.
    pub knobs: HashMap<&'static str, Spring>,
    // When each tab started waiting on you, while its halo plays.
    pub pulses: HashMap<TabId, Instant>,
    // The row the switcher jumped to, while its ring fades.
    pub locate: Option<(TabId, Instant)>,
    // When the first-run welcome appeared, while its chunks arrive.
    pub welcome: Option<Instant>,
    // The welcome's recent sessions, when the scan brings them after the
    // welcome is already up: they fade in where they land.
    pub recent: Presence,
    calm: bool,
    // The tab whose path the pane header just copied, while it says so; the
    // task puts the path back and is dropped when a new copy replaces it.
    pub copied: Option<(TabId, Task<()>)>,
    // The "new output" pill over a terminal scrolled back while lines
    // arrive under it, and what that terminal looked like last frame.
    pub new_output: Presence,
    pub scrollback: Option<Scrollback>,
}

// The active terminal while it is scrolled back: where it stood at the last
// frame, and whether lines have arrived below the view since it went back.
pub struct Scrollback {
    pub tab: TabId,
    pub offset: usize,
    pub history: usize,
    pub output: Instant,
    pub news: bool,
}

impl Fx {
    pub fn new() -> Fx {
        Fx {
            overlay: Presence::new(super::style::RISE_DIALOG, 0.),
            popover: Presence::new(0., 0.),
            toasts: Vec::new(),
            knobs: HashMap::new(),
            pulses: HashMap::new(),
            locate: None,
            welcome: None,
            recent: Presence::new(0., 0.),
            calm: false,
            copied: None,
            new_output: Presence::new(NEW_OUTPUT_RISE, 0.),
            scrollback: None,
        }
    }

    // Moves everything on by `dt` seconds (the sidebar's clock, so both
    // play at the same pace) and forgets what has finished.
    pub fn step(&mut self, dt: f32, now: Instant, calm: bool) {
        self.calm = calm;
        self.overlay.step(dt);
        self.popover.step(dt);
        self.recent.step(dt);
        for toast in &mut self.toasts {
            toast.presence.step(dt);
            if let Some(slot) = &mut toast.slot {
                slot.step(dt);
            }
        }
        self.toasts.retain(|toast| toast.presence.visible());
        for knob in self.knobs.values_mut() {
            knob.step(dt);
        }
        let halo = self.halo_for();
        self.pulses.retain(|_, at| now.duration_since(*at) < halo);
        self.locate = self
            .locate
            .filter(|(_, at)| !calm && now.duration_since(*at) < LOCATE);
        self.welcome = self
            .welcome
            .filter(|at| !calm && now.duration_since(*at) < WELCOME);
        self.new_output.step(dt);
    }

    // Whether another frame is needed.
    pub fn moving(&self) -> bool {
        self.overlay.moving()
            || self.popover.moving()
            || self.recent.moving()
            || self.toasts.iter().any(ToastFx::moving)
            || self.knobs.values().any(|knob| !knob.is_settled())
            || !self.pulses.is_empty()
            || self.locate.is_some()
            || self.welcome.is_some()
            || self.new_output.moving()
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

    // The tab started waiting on you: its halo plays once.
    pub fn pulse(&mut self, tab: TabId, now: Instant) {
        self.pulses.insert(tab, now);
    }

    // The halo's alpha on a tab's glyph now, None once it is over: two sine
    // beats, or a still halo under calm.
    pub fn halo(&self, tab: TabId, now: Instant) -> Option<f32> {
        let at = self.pulses.get(&tab)?;
        let t = now.duration_since(*at);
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
        let t = now.duration_since(at).as_secs_f32() / LOCATE.as_secs_f32();
        (id == tab && t < 1.).then(|| (1. - t).powi(3))
    }

    // The welcome's chunk `index` (0, 1, 2): its opacity and how many px
    // below its place it is drawn. Fully there once the welcome is over.
    pub fn welcome_chunk(&self, index: u32, rise: f32, now: Instant) -> (f32, f32) {
        let Some(at) = self.welcome else {
            return (1., 0.);
        };
        let t = now.duration_since(at).saturating_sub(STAGGER * index);
        // The same curve a critically damped spring with ENTER's response
        // starting at rest follows.
        let arrived = |response: f32| {
            let omega = std::f32::consts::TAU / response;
            let x = omega * t.as_secs_f32();
            1. - (1. + x) * (-x).exp()
        };
        (arrived(ENTER), rise * (1. - arrived(RISE)))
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
        fx.welcome = Some(start);
        fx.step(0., start, true);
        assert_eq!(fx.halo(1, start + PULSE / 4), Some(STILL_ALPHA));
        assert!(fx.locate.is_none() && fx.welcome.is_none());
        assert_eq!(fx.welcome_chunk(2, 6., start), (1., 0.));
        fx.step(0., start + STILL_HALO, true);
        assert!(!fx.moving());
    }

    #[test]
    fn the_welcome_arrives_in_order() {
        let mut fx = Fx::new();
        let start = Instant::now();
        fx.welcome = Some(start);
        let soon = start + Duration::from_millis(80);
        let (first, _) = fx.welcome_chunk(0, 6., soon);
        let (last, below) = fx.welcome_chunk(2, 6., soon);
        assert!(first > last && last == 0. && below == 6.);
        let (done, offset) = fx.welcome_chunk(2, 6., start + WELCOME);
        assert!(done > 0.99 && offset < 0.1, "{done} {offset}");
        fx.step(FRAME, start + WELCOME, false);
        assert!(fx.welcome.is_none());
    }
}
