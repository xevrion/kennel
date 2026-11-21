// The sidebar's motion: it slides in and out, its rows glide to new places,
// folders fold and new rows ease in. Nothing moves on its own: every motion
// answers something you did, and the app opens without any. The one
// exception is a tab starting to wait on you, which this notices and fx.rs
// plays as a halo, once.

use std::collections::{HashMap, HashSet};
use std::hash::Hash;
use std::time::Instant;

use gpui_kit::{App, Window};

use super::marks::Shape;
use super::sidebar::Dragged;
use super::spring::Spring;
use super::workspace::SidebarMode;

// Seconds of response, critically damped. Closing is quicker than opening,
// and a fade is quicker still. EASE_IN is how far above its place a new row
// starts.
pub use super::style::{CLOSE, FADE, OPEN};
use super::style::{EASE_IN, SLIDE};

// How a row that was not drawn last frame arrives.
#[derive(Clone)]
pub enum Enter<K> {
    // A few px above its place, fading in: a new tab or folder.
    Ease,
    // From under this folder header, placed earlier in the same layout: the
    // folder unfolds. The row is clipped below the header until it rests,
    // so it slides out of it and never shows over or above it.
    Under(K),
}

// How much of a row drawn at `drawn`, `height` tall, is cut off by a clip
// line at `clip` above which it must not show: 0 when it is all below the
// line, `height` when it is still all above.
pub fn cut(drawn: f32, height: f32, clip: f32) -> f32 {
    (clip - drawn).clamp(0.0, height.max(0.0))
}

struct Glide<K> {
    // Where the row rests, in list coordinates.
    top: f32,
    // Drawn this far from `top`, heading to 0.
    offset: Spring,
    opacity: Spring,
    placed: bool,
    // The header this row comes out from under, until it rests, or goes
    // back under while its folder folds.
    under: Option<K>,
    // Its folder folded: no longer laid out, it slides up under `under`
    // and fades, and is forgotten once there.
    leaving: bool,
}

// Rows glide FLIP style: each frame every row says where it rests, and one
// that rested somewhere else last frame is drawn there and glides over.
pub struct Flip<K> {
    rows: HashMap<K, Glide<K>>,
    // The list was not drawn (the app just opened, or the sidebar is hidden):
    // the next layout is taken as it is, nothing glides or eases in.
    still: bool,
}

impl<K: Eq + Hash + Clone> Flip<K> {
    pub fn new() -> Self {
        Flip {
            rows: HashMap::new(),
            still: true,
        }
    }

    fn step(&mut self, dt: f32) {
        for glide in self.rows.values_mut() {
            glide.offset.step_px(dt);
            glide.opacity.step(dt);
            if glide.offset.is_settled() && !glide.leaving {
                glide.under = None;
            }
        }
        self.rows
            .retain(|_, g| !(g.leaving && g.offset.is_settled()));
    }

    fn moving(&self) -> bool {
        self.rows
            .values()
            .any(|g| !g.offset.is_settled() || !g.opacity.is_settled())
    }

    // The list is not drawn this frame. The rows keep their places, so they
    // don't all ease in again when it is.
    pub fn pause(&mut self) {
        self.still = true;
        self.rows.retain(|_, g| !g.leaving);
    }

    // A dragged row let go at `top` glides to its new place from there, not
    // from the slot it was lifted out of.
    pub fn release(&mut self, key: &K, top: f32) {
        if let Some(glide) = self.rows.get_mut(key) {
            glide.top = top;
            glide.offset = Spring::new(0.0, OPEN, 1.0);
        }
    }

    // Where `key` rests this frame. `response` is None in calm mode, where
    // nothing moves and new rows only fade in. Returns where the row is drawn.
    pub fn place(&mut self, key: K, top: f32, enter: Enter<K>, response: Option<f32>) -> f32 {
        let still = self.still;
        // Where the header it comes from under is drawn this frame.
        let header = match &enter {
            Enter::Under(h) => self
                .rows
                .get(h)
                .map(|g| (h.clone(), g.top + g.offset.value)),
            Enter::Ease => None,
        };
        let glide = self.rows.entry(key).or_insert_with(|| {
            let moves = !still && response.is_some();
            let (from, under) = match header {
                _ if !moves => (0.0, None),
                None => (-EASE_IN, None),
                Some((h, at)) => (at - top, Some(h)),
            };
            let mut offset = Spring::new(from, OPEN, 1.0);
            offset.set_target(0.0);
            let mut opacity = Spring::new(if still { 1.0 } else { 0.0 }, FADE, 1.0);
            opacity.set_target(1.0);
            Glide {
                top,
                offset,
                opacity,
                placed: false,
                under,
                leaving: false,
            }
        });
        // Its folder opened again while it was going under: it turns back
        // from where it is, still clipped below the header until it rests.
        if glide.leaving {
            glide.leaving = false;
            glide.offset.set_target(0.0);
            glide.offset.set_response(OPEN, 1.0);
            glide.opacity.set_target(1.0);
        }
        if glide.top != top {
            match response {
                // Velocity carries on, so a row moved again mid glide turns
                // smoothly toward its newest place.
                Some(response) if !still => {
                    glide.offset.value += glide.top - top;
                    glide.offset.set_response(response, 1.0);
                }
                _ => glide.offset.snap(),
            }
            glide.top = top;
        }
        glide.placed = true;
        top + glide.offset.value
    }

    // Rows not placed this frame that a fold took away, before finish:
    // each one `under` names a header for (placed this frame) slides up
    // under it and fades, the unfold played backwards. The rest just go.
    // Only while things move: the caller passes nothing under calm.
    pub fn fold_away(&mut self, under: impl Fn(&K) -> Option<K>) {
        if self.still {
            return;
        }
        let going: Vec<(K, K)> = (self.rows.iter())
            .filter(|(_, g)| !g.placed && !g.leaving)
            .filter_map(|(key, _)| Some((key.clone(), under(key)?)))
            .filter(|(_, header)| self.rows.get(header).is_some_and(|h| h.placed))
            .collect();
        for (key, header) in going {
            let Some(glide) = self.rows.get_mut(&key) else {
                continue;
            };
            glide.leaving = true;
            glide.under = Some(header);
            glide.offset.set_response(CLOSE, 1.0);
            glide.opacity.set_response(FADE, 1.0);
            glide.opacity.set_target(0.0);
        }
    }

    // Rows not placed since the last finish are gone, but for the ones
    // going under a header, which head for its top as it rests now.
    pub fn finish(&mut self) {
        self.rows
            .retain(|_, g| std::mem::take(&mut g.placed) || g.leaving);
        let aims: Vec<(K, Option<f32>)> = (self.rows.iter())
            .filter(|(_, g)| g.leaving)
            .map(|(key, g)| {
                let header = g.under.as_ref().and_then(|h| self.rows.get(h));
                (key.clone(), header.map(|h| h.top - g.top))
            })
            .collect();
        for (key, aim) in aims {
            match aim {
                Some(aim) => {
                    if let Some(glide) = self.rows.get_mut(&key) {
                        glide.offset.set_target(aim);
                    }
                }
                // Its header went too: nothing to go under.
                None => {
                    self.rows.remove(&key);
                }
            }
        }
        self.still = false;
    }

    // The rows sliding away under a header, with where they rested, to be
    // drawn under the headers until they are gone.
    pub fn leaving(&self) -> Vec<(K, f32)> {
        (self.rows.iter())
            .filter(|(_, g)| g.leaving)
            .map(|(key, g)| (key.clone(), g.top))
            .collect()
    }

    // The line a row coming out from under a header is clipped at: the
    // bottom of that header as it is drawn, `header` tall. None once the
    // row rests, or when it did not come from under one.
    pub fn clip(&self, key: &K, header: f32) -> Option<f32> {
        let under = self.rows.get(key)?.under.as_ref()?;
        self.rows
            .get(under)
            .map(|h| h.top + h.offset.value + header)
    }

    // How far from its resting place a row is drawn, and how opaque.
    pub fn at(&self, key: &K) -> (f32, f32) {
        self.rows
            .get(key)
            .map_or((0.0, 1.0), |g| (g.offset.value, g.opacity.value))
    }
}

pub struct Motion {
    // Drawing on the cpu (no usable gpu): every animated frame is real cpu
    // work there, so motion turns calm like with reduced motion.
    pub software: bool,
    // 0 hidden, 1 shown.
    pub sidebar: Spring,
    // How the sidebar was last shown, to draw it that way while it slides
    // out.
    pub shown_as: SidebarMode,
    pub rows: Flip<Dragged>,
    // The "Elsewhere" group's rows by session id, from the group's top
    // (elsewhere.rs).
    pub elsewhere: Flip<String>,
    // Each folder's chevron, 0 pointing right (shut) to 1 pointing down.
    chevrons: HashMap<String, Spring>,
    // Folders whose tabs were hidden in the last layout: folded, or lifted
    // by a drag.
    pub shut: HashSet<String>,
    // The "3 asleep" line under the list, 0 gone to 1 shown. It fades in
    // like a new row and goes at once like one.
    pub asleep: Spring,
    // Each tab's shape at the last layout, to catch the moment one starts
    // waiting on you.
    shapes: HashMap<u64, Shape>,
    // A drag's drop line in the list: its top and how far in it starts,
    // in design px, gliding from gap to gap as the pointer moves.
    line: Option<[Spring; 2]>,
    // What the sidebar was asked for last frame, see `slide`.
    pinned: Option<Option<bool>>,
    last: Option<Instant>,
    slow: f32,
}

// Debug builds only: KENNEL_SLOW=10 plays motion ten times slower, even on
// software rendering, so a headless screenshot catches it halfway.
pub fn slowed() -> Option<f32> {
    std::env::var("KENNEL_SLOW")
        .ok()
        .and_then(|s| s.parse::<f32>().ok())
        .filter(|s| cfg!(debug_assertions) && *s > 0.0)
}

// Whether motion snaps, for views outside the workspace: the same rule as
// Workspace::calm, reduced motion or drawing on the cpu.
pub fn calm(window: &Window, cx: &App) -> bool {
    let software = window.gpu_specs().is_some_and(|g| g.is_software_emulated);
    (software && slowed().is_none()) || cx.reduce_motion()
}

impl Motion {
    pub fn new(software: bool) -> Self {
        let slow = slowed();
        Motion {
            software: software && slow.is_none(),
            sidebar: Spring::new(0.0, OPEN, 1.0),
            shown_as: SidebarMode::Docked,
            rows: Flip::new(),
            elsewhere: Flip::new(),
            chevrons: HashMap::new(),
            shut: HashSet::new(),
            asleep: Spring::new(0.0, FADE, 1.0),
            shapes: HashMap::new(),
            line: None,
            pinned: None,
            last: None,
            slow: slow.unwrap_or(1.0),
        }
    }

    // Seconds since the last animated frame, real time so a slow machine
    // animates as long with fewer frames. The first frame after a rest counts
    // as none, so motion starts from where it was asked for. Returns the
    // seconds, for the rest of the window's motion (fx.rs) to keep pace.
    pub fn tick(&mut self) -> f32 {
        let now = Instant::now();
        let dt = self
            .last
            .map_or(0.0, |t| now.duration_since(t).as_secs_f32().min(0.25))
            / self.slow;
        self.last = Some(now);
        self.sidebar.step(dt);
        self.rows.step(dt);
        self.elsewhere.step(dt);
        self.asleep.step(dt);
        for chevron in self.chevrons.values_mut() {
            chevron.step(dt);
        }
        for spring in self.line.iter_mut().flatten() {
            spring.step_px(dt);
        }
        dt
    }

    // Steps everything by `dt`, as a frame `dt` after the last one would.
    #[cfg(test)]
    fn tick_by(&mut self, dt: f32) {
        self.last = Some(Instant::now() - std::time::Duration::from_secs_f32(dt));
        self.tick();
    }

    // Asks for the next frame while anything still moves.
    pub fn moving(&self) -> bool {
        !self.sidebar.is_settled()
            || self.rows.moving()
            || self.elsewhere.moving()
            || !self.asleep.is_settled()
            || self.chevrons.values().any(|c| !c.is_settled())
            || self.line.iter().flatten().any(|s| !s.is_settled())
    }

    // Nothing in the window moves any more: the next motion starts a new
    // clock.
    pub fn rest(&mut self) {
        self.last = None;
    }

    // The sidebar heads for shown or hidden. It slides only when you asked
    // (alt+s, a button, the switch, the scrim all change `pinned`); a window
    // that opens or gets resized past the auto width just has it, or not.
    pub fn slide(&mut self, shown: bool, pinned: Option<bool>, calm: bool) {
        let target = if shown { 1.0 } else { 0.0 };
        let turned = self.sidebar.target() != target;
        if turned {
            self.sidebar.set_target(target);
            self.sidebar
                .set_response(if shown { OPEN } else { CLOSE }, 1.0);
        }
        let asked = self.pinned.is_some_and(|before| before != pinned);
        if calm || (turned && !asked) {
            self.sidebar.snap();
        }
        self.pinned = Some(pinned);
    }

    // Turns a folder's chevron toward open or shut.
    pub fn turn(&mut self, folder: &str, open: bool, response: Option<f32>) {
        let target = if open { 1.0 } else { 0.0 };
        let chevron = self
            .chevrons
            .entry(folder.to_string())
            .or_insert_with(|| Spring::new(target, OPEN, 1.0));
        if chevron.target() != target {
            chevron.set_target(target);
            chevron.set_response(if open { OPEN } else { CLOSE }, 1.0);
        }
        if response.is_none() || self.rows.still {
            chevron.snap();
        }
    }

    // Called with the layout, before the rows finish: on the first layout
    // the line is just there, like the rows.
    pub fn show_asleep(&mut self, shown: bool) {
        if !shown {
            self.asleep = Spring::new(0.0, FADE, 1.0);
            return;
        }
        self.asleep.set_target(1.0);
        if self.rows.still {
            self.asleep.snap();
        }
    }

    // Notes what every tab is doing and returns the tabs that started
    // waiting on you since the last layout, for their halo to play. Called
    // with the layout, before the rows finish: on the first layout, or the
    // first since the list was hidden, nothing has just started.
    pub fn started_waiting(&mut self, now: impl IntoIterator<Item = (u64, Shape)>) -> Vec<u64> {
        let before = std::mem::replace(&mut self.shapes, now.into_iter().collect());
        if self.rows.still {
            return Vec::new();
        }
        self.shapes
            .iter()
            .filter(|(id, shape)| {
                **shape == Shape::Waiting
                    && before.get(id).is_some_and(|was| *was != Shape::Waiting)
            })
            .map(|(id, _)| *id)
            .collect()
    }

    // The drop line heads for `to` (top and indent, in design px), or goes
    // with None. A line that shows up is just there; one already shown
    // glides to the next gap, quickly, so it never trails the pointer.
    // Calm jumps it.
    pub fn aim_line(&mut self, to: Option<(f32, f32)>, calm: bool) {
        let Some((top, indent)) = to else {
            self.line = None;
            return;
        };
        let line = self
            .line
            .get_or_insert_with(|| [top, indent].map(|v| Spring::new(v, SLIDE, 1.0)));
        for (spring, value) in line.iter_mut().zip([top, indent]) {
            spring.set_target(value);
            if calm {
                spring.snap();
            }
        }
    }

    // Where the drop line is drawn this frame: its top and indent.
    pub fn line(&self) -> Option<(f32, f32)> {
        self.line.map(|[top, indent]| (top.value, indent.value))
    }

    pub fn chevron(&self, folder: &str) -> Option<f32> {
        self.chevrons.get(folder).map(|c| c.value)
    }

    pub fn forget_folders(&mut self, keep: impl Fn(&str) -> bool) {
        self.chevrons.retain(|id, _| keep(id));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GO: Option<f32> = Some(OPEN);

    fn lay_out(flip: &mut Flip<u32>, rows: &[(u32, f32)], response: Option<f32>) {
        for &(key, top) in rows {
            flip.place(key, top, Enter::Ease, response);
        }
        flip.finish();
    }

    fn settle(flip: &mut Flip<u32>) {
        for _ in 0..120 {
            flip.step(1.0 / 60.0);
        }
    }

    #[test]
    fn the_first_layout_does_not_move() {
        let mut flip = Flip::new();
        lay_out(&mut flip, &[(1, 4.0), (2, 56.0)], GO);
        assert_eq!(flip.at(&1), (0.0, 1.0));
        assert_eq!(flip.at(&2), (0.0, 1.0));
        assert!(!flip.moving());
    }

    #[test]
    fn a_moved_row_starts_where_it_was_and_glides_home() {
        let mut flip = Flip::new();
        lay_out(&mut flip, &[(1, 4.0), (2, 56.0)], GO);
        lay_out(&mut flip, &[(2, 4.0), (1, 56.0)], GO);
        assert_eq!(flip.at(&1).0, -52.0);
        assert_eq!(flip.at(&2).0, 52.0);
        settle(&mut flip);
        assert_eq!(flip.at(&1), (0.0, 1.0));
        assert!(!flip.moving());
    }

    #[test]
    fn a_glide_stops_once_it_is_under_half_a_pixel() {
        let mut flip = Flip::new();
        lay_out(&mut flip, &[(1, 4.0), (2, 56.0)], GO);
        lay_out(&mut flip, &[(2, 4.0), (1, 56.0)], GO);
        for _ in 0..21 {
            flip.step(1.0 / 60.0);
        }
        assert!(!flip.moving());
    }

    #[test]
    fn moving_again_mid_glide_keeps_the_drawn_place() {
        let mut flip = Flip::new();
        lay_out(&mut flip, &[(1, 4.0)], GO);
        lay_out(&mut flip, &[(1, 56.0)], GO);
        flip.step(0.05);
        let drawn = 56.0 + flip.at(&1).0;
        lay_out(&mut flip, &[(1, 108.0)], GO);
        assert!((108.0 + flip.at(&1).0 - drawn).abs() < 1e-3);
    }

    #[test]
    fn new_rows_ease_in_and_calm_ones_only_fade() {
        let mut flip = Flip::new();
        lay_out(&mut flip, &[(1, 4.0)], GO);
        lay_out(&mut flip, &[(1, 4.0), (2, 56.0)], GO);
        assert_eq!(flip.at(&2), (-EASE_IN, 0.0));
        lay_out(&mut flip, &[(1, 4.0), (2, 56.0), (3, 108.0)], None);
        assert_eq!(flip.at(&3), (0.0, 0.0));
        settle(&mut flip);
        assert_eq!(flip.at(&3), (0.0, 1.0));
    }

    #[test]
    fn calm_moves_snap() {
        let mut flip = Flip::new();
        lay_out(&mut flip, &[(1, 4.0), (2, 56.0)], None);
        lay_out(&mut flip, &[(2, 4.0), (1, 56.0)], None);
        assert_eq!(flip.at(&1), (0.0, 1.0));
        assert!(!flip.moving());
    }

    #[test]
    fn unfolded_rows_come_from_under_the_header() {
        let mut flip = Flip::new();
        lay_out(&mut flip, &[(1, 4.0)], GO);
        flip.place(1, 4.0, Enter::Ease, GO);
        flip.place(2, 40.0, Enter::Under(1), GO);
        flip.finish();
        assert_eq!(flip.at(&2), (-36.0, 0.0));
    }

    #[test]
    fn unfolding_rows_never_show_above_the_header_bottom() {
        const HEADER: f32 = 28.0;
        const ROW: f32 = 44.0;
        let mut flip = Flip::new();
        lay_out(&mut flip, &[(1, 4.0)], GO);
        let rows = [(2, 36.0), (3, 84.0), (4, 132.0)];
        flip.place(1, 4.0, Enter::Ease, GO);
        for &(key, top) in &rows {
            flip.place(key, top, Enter::Under(1), GO);
        }
        flip.finish();
        let mut shown_while_moving = false;
        for _ in 0..120 {
            for &(key, top) in &rows {
                let drawn = top + flip.at(&key).0;
                let Some(clip) = flip.clip(&key, HEADER) else {
                    // Resting: exactly at its place, below the header.
                    assert_eq!(drawn, top);
                    continue;
                };
                assert_eq!(clip, 4.0 + HEADER);
                let cut = cut(drawn, ROW, clip);
                // What is drawn starts at or below the header's bottom.
                assert!(drawn + cut >= clip - 1e-3);
                shown_while_moving |= cut < ROW;
            }
            flip.step(1.0 / 60.0);
        }
        assert!(shown_while_moving);
        assert!(!flip.moving());
        for &(key, _) in &rows {
            assert_eq!(flip.clip(&key, HEADER), None);
        }
    }

    #[test]
    fn the_clip_follows_a_header_that_moves() {
        let mut flip = Flip::new();
        lay_out(&mut flip, &[(1, 4.0), (9, 40.0)], GO);
        // The header glides down while its tab comes out of it.
        flip.place(9, 4.0, Enter::Ease, GO);
        flip.place(1, 40.0, Enter::Ease, GO);
        flip.place(2, 76.0, Enter::Under(1), GO);
        flip.finish();
        assert_eq!(flip.clip(&2, 28.0), Some(4.0 + 28.0));
        flip.step(0.05);
        let header = 40.0 + flip.at(&1).0;
        assert_eq!(flip.clip(&2, 28.0), Some(header + 28.0));
    }

    #[test]
    fn calm_unfolding_is_not_clipped() {
        let mut flip = Flip::new();
        lay_out(&mut flip, &[(1, 4.0)], None);
        flip.place(1, 4.0, Enter::Ease, None);
        flip.place(2, 40.0, Enter::Under(1), None);
        flip.finish();
        assert_eq!(flip.at(&2).0, 0.0);
        assert_eq!(flip.clip(&2, 28.0), None);
    }

    // Folder 1's header at 4, its tabs 2 and 3 under it, tab 4 after.
    fn folder_open(flip: &mut Flip<u32>) {
        lay_out(flip, &[(1, 4.0), (2, 36.0), (3, 84.0), (4, 132.0)], GO);
    }

    fn fold(flip: &mut Flip<u32>, response: Option<f32>) {
        flip.place(1, 4.0, Enter::Ease, response);
        flip.place(4, 36.0, Enter::Ease, response);
        if response.is_some() {
            flip.fold_away(|key| [2, 3].contains(key).then_some(1));
        }
        flip.finish();
    }

    #[test]
    fn folded_rows_slide_under_the_header_and_are_forgotten() {
        const HEADER: f32 = 28.0;
        const ROW: f32 = 44.0;
        let mut flip = Flip::new();
        folder_open(&mut flip);
        fold(&mut flip, Some(CLOSE));
        let mut going: Vec<u32> = flip.leaving().into_iter().map(|(k, _)| k).collect();
        going.sort();
        assert_eq!(going, [2, 3]);
        // They start where they rested.
        assert_eq!(flip.at(&2), (0.0, 1.0));
        let mut frames = 0;
        while flip.moving() {
            for (key, top) in flip.leaving() {
                let drawn = top + flip.at(&key).0;
                let clip = flip.clip(&key, HEADER).expect("clipped while going");
                assert_eq!(clip, 4.0 + HEADER);
                // Never shown above the header's bottom, and heading up.
                assert!(drawn + cut(drawn, ROW, clip) >= clip - 1e-3);
                assert!(drawn <= top + 1e-3);
            }
            flip.step(1.0 / 60.0);
            flip.place(1, 4.0, Enter::Ease, GO);
            flip.place(4, 36.0, Enter::Ease, GO);
            flip.finish();
            frames += 1;
            assert!(frames < 60, "still going after a second");
        }
        assert!(flip.leaving().is_empty());
        // Gone for good: unfolding again eases them in from under it.
        flip.place(1, 4.0, Enter::Ease, GO);
        flip.place(2, 36.0, Enter::Under(1), GO);
        flip.finish();
        assert_eq!(flip.at(&2), (-32.0, 0.0));
    }

    #[test]
    fn unfolding_mid_fold_turns_the_rows_back_from_where_they_are() {
        let mut flip = Flip::new();
        folder_open(&mut flip);
        fold(&mut flip, Some(CLOSE));
        flip.step(0.05);
        let drawn = 84.0 + flip.at(&3).0;
        assert!(drawn < 84.0);
        lay_out(&mut flip, &[(1, 4.0), (2, 36.0), (3, 84.0), (4, 132.0)], GO);
        assert!(flip.leaving().is_empty());
        assert!((84.0 + flip.at(&3).0 - drawn).abs() < 1e-3);
        settle(&mut flip);
        assert_eq!(flip.at(&3), (0.0, 1.0));
        assert_eq!(flip.clip(&3, 28.0), None);
    }

    #[test]
    fn calm_folds_and_hidden_lists_drop_the_rows_at_once() {
        let mut flip = Flip::new();
        folder_open(&mut flip);
        fold(&mut flip, None);
        assert!(flip.leaving().is_empty());
        let mut flip = Flip::new();
        folder_open(&mut flip);
        fold(&mut flip, Some(CLOSE));
        flip.pause();
        assert!(flip.leaving().is_empty());
        // A row with no header placed this frame just goes.
        let mut flip = Flip::new();
        folder_open(&mut flip);
        flip.place(4, 4.0, Enter::Ease, GO);
        flip.fold_away(|key| [2, 3].contains(key).then_some(1));
        flip.finish();
        assert!(flip.leaving().is_empty());
    }

    #[test]
    fn the_drop_line_shows_in_place_then_glides_between_gaps() {
        let mut m = Motion::new(false);
        m.aim_line(Some((40., 0.)), false);
        assert_eq!(m.line(), Some((40., 0.)));
        assert!(!m.moving());
        // The pointer moves on a gap, into a folder's tabs.
        m.aim_line(Some((88., 14.)), false);
        assert_eq!(m.line(), Some((40., 0.)));
        assert!(m.moving());
        let mut t = 0.;
        while m.moving() {
            m.tick_by(1. / 60.);
            m.aim_line(Some((88., 14.)), false);
            t += 1. / 60.;
            assert!(t < 0.5, "the line trails the pointer");
        }
        assert_eq!(m.line(), Some((88., 14.)));
        // Over a folder's header (no line) it goes, and comes back in place.
        m.aim_line(None, false);
        assert_eq!(m.line(), None);
        m.aim_line(Some((140., 0.)), false);
        assert_eq!(m.line(), Some((140., 0.)));
        // Calm jumps.
        m.aim_line(Some((4., 0.)), true);
        assert_eq!(m.line(), Some((4., 0.)));
        assert!(!m.moving());
    }

    #[test]
    fn cut_is_what_shows_above_the_line() {
        assert_eq!(cut(10.0, 44.0, 32.0), 22.0);
        assert_eq!(cut(40.0, 44.0, 32.0), 0.0);
        assert_eq!(cut(-50.0, 44.0, 32.0), 44.0);
    }

    #[test]
    fn a_dropped_row_glides_from_where_it_was_let_go() {
        let mut flip = Flip::new();
        lay_out(&mut flip, &[(1, 4.0), (2, 56.0), (3, 108.0)], GO);
        flip.release(&1, 90.0);
        lay_out(&mut flip, &[(2, 4.0), (3, 56.0), (1, 108.0)], GO);
        assert_eq!(flip.at(&1).0, 90.0 - 108.0);
    }

    #[test]
    fn rows_come_back_still_after_a_pause() {
        let mut flip = Flip::new();
        lay_out(&mut flip, &[(1, 4.0), (2, 56.0)], GO);
        flip.pause();
        lay_out(&mut flip, &[(2, 4.0), (1, 56.0), (3, 108.0)], GO);
        for key in [1, 2, 3] {
            assert_eq!(flip.at(&key), (0.0, 1.0));
        }
    }

    #[test]
    fn a_gone_row_is_forgotten() {
        let mut flip = Flip::new();
        lay_out(&mut flip, &[(1, 4.0), (2, 56.0)], GO);
        lay_out(&mut flip, &[(1, 4.0)], GO);
        lay_out(&mut flip, &[(1, 4.0), (2, 56.0)], GO);
        assert_eq!(flip.at(&2), (-EASE_IN, 0.0));
    }

    #[test]
    fn the_asleep_line_fades_in_and_goes_at_once() {
        let mut m = Motion::new(false);
        // Already there when the list is first drawn.
        m.show_asleep(true);
        assert_eq!(m.asleep.value, 1.0);
        m.rows.finish();
        m.show_asleep(false);
        assert_eq!(m.asleep.value, 0.0);
        assert!(!m.moving());
        // Back later, it fades in.
        m.show_asleep(true);
        assert!(m.moving());
        assert_eq!(m.asleep.value, 0.0);
        for _ in 0..60 {
            m.asleep.step(1.0 / 60.0);
        }
        assert_eq!(m.asleep.value, 1.0);
    }

    #[test]
    fn a_tab_starting_to_wait_pulses_once() {
        use super::super::fx::Fx;
        let mut m = Motion::new(false);
        // Already waiting when the list is first drawn: no pulse.
        assert!(
            m.started_waiting([(1, Shape::Waiting), (2, Shape::Working)])
                .is_empty()
        );
        m.rows.finish();
        assert_eq!(
            m.started_waiting([(1, Shape::Waiting), (2, Shape::Waiting)]),
            [2]
        );
        // Still waiting: nothing new.
        assert!(
            m.started_waiting([(1, Shape::Waiting), (2, Shape::Waiting)])
                .is_empty()
        );
        // A tab that just opened has not changed into anything.
        assert!(
            m.started_waiting([(2, Shape::Waiting), (3, Shape::Waiting)])
                .is_empty()
        );
        // Changes while the list was hidden are taken as they are.
        m.started_waiting([(2, Shape::Running)]);
        m.rows.pause();
        assert!(m.started_waiting([(2, Shape::Waiting)]).is_empty());
        // Calm still marks the moment, with a halo that holds still.
        let mut fx = Fx::new();
        let start = Instant::now();
        fx.pulse(2, start);
        fx.step(0., start, true);
        let a = fx.halo(2, start + std::time::Duration::from_millis(100));
        let b = fx.halo(2, start + std::time::Duration::from_millis(900));
        assert!(a.is_some() && a == b);
    }

    #[test]
    fn the_sidebar_slides_only_when_asked() {
        let mut m = Motion::new(false);
        // Opening: no motion.
        m.slide(true, None, false);
        assert!(m.sidebar.is_settled());
        // alt+s
        m.slide(false, Some(false), false);
        assert!(!m.sidebar.is_settled());
        m.sidebar.snap();
        // The window got wide enough while pinned shown: just there.
        m.slide(true, Some(false), false);
        m.slide(true, Some(true), false);
        assert!(m.sidebar.is_settled());
        m.slide(false, None, false);
        assert!(!m.sidebar.is_settled());
        // A window resized narrow without asking.
        m.slide(true, None, false);
        m.sidebar.snap();
        m.slide(false, None, false);
        assert!(m.sidebar.is_settled());
        // Calm never slides.
        m.slide(true, Some(true), true);
        assert!(m.sidebar.is_settled());
    }
}
