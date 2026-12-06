// What size the program in a tab is told it has, and when. The grid on
// screen follows the pane at once, on every frame of a drag of the window's
// edge. The program hears at most once every GAP while the drag goes on, and
// once more with the last size when it stops: every size it hears is a
// SIGWINCH, and claude redraws its whole screen for each one, which leaves
// half-drawn copies of it in the scrollback. Hearing too rarely may be bad
// too, if claude erases its last frame by counting lines at the width it
// knows (not checked yet, see TODO.md), so the gap stays short. The wait is run by a task in TerminalView
// (see wait_for_child) that lives only while a size is waiting, so nothing
// ticks at rest.

use std::time::{Duration, Instant};

use super::GridSize;
use crate::pty::Pty;

pub const GAP: Duration = Duration::from_millis(100);

// What hears a new size: the tab's terminal, or a list in the tests below.
pub trait Hears {
    fn resize(&self, size: GridSize);
}

impl Hears for Pty {
    fn resize(&self, size: GridSize) {
        Pty::resize(self, size);
    }
}

pub struct ChildSize {
    told: GridSize,
    told_at: Option<Instant>,
    wanted: GridSize,
    // A wait is running and tells `wanted` when it wakes.
    waiting: bool,
    // The tab is drawn for the first time, or again after it was out of
    // sight, so its program hears at once whatever the gap.
    shown: bool,
}

impl ChildSize {
    // The program starts at the size its terminal was opened with, and its
    // first draw tells it the real one at once.
    pub fn new(size: GridSize) -> ChildSize {
        ChildSize {
            told: size,
            told_at: None,
            wanted: size,
            waiting: false,
            shown: true,
        }
    }

    // The tab came into view: the next size its grid takes is told at once,
    // even the one it already has, so its program redraws before you read it.
    pub fn shown(&mut self) {
        self.shown = true;
    }

    // The grid is `size`, on every draw. Tells the program now when it may
    // hear, and returns how long to wait when it heard too recently and no
    // wait runs yet.
    pub fn changed(&mut self, to: &impl Hears, size: GridSize, now: Instant) -> Option<Duration> {
        self.wanted = size;
        if std::mem::take(&mut self.shown) {
            // A wait still running finds nothing left to tell and ends.
            self.waiting = false;
            self.tell(to, now);
            return None;
        }
        if self.waiting {
            return None;
        }
        self.wake(to, now)
    }

    // What the wait does when it wakes: tells the last size, or returns how
    // much longer to wait when it woke a little early, so the last size is
    // never dropped. None ends the wait.
    pub fn wake(&mut self, to: &impl Hears, now: Instant) -> Option<Duration> {
        if self.wanted == self.told {
            self.waiting = false;
            return None;
        }
        let since = self
            .told_at
            .map_or(GAP, |at| now.saturating_duration_since(at));
        let left = GAP.saturating_sub(since);
        self.waiting = !left.is_zero();
        if self.waiting {
            return Some(left);
        }
        self.tell(to, now);
        None
    }

    fn tell(&mut self, to: &impl Hears, now: Instant) {
        if self.wanted != self.told {
            self.told = self.wanted;
            self.told_at = Some(now);
            to.resize(self.wanted);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};
    use std::fs;
    use std::thread;

    use kennel::launch::Launch;

    use super::*;
    use crate::platform::process;

    fn grid(cols: u16, rows: u16) -> GridSize {
        GridSize {
            cols,
            rows,
            ..GridSize::default()
        }
    }

    // Every size told, with the time on a pretend clock.
    struct Heard {
        clock: Cell<Instant>,
        sizes: RefCell<Vec<(Instant, GridSize)>>,
    }

    impl Hears for Heard {
        fn resize(&self, size: GridSize) {
            self.sizes.borrow_mut().push((self.clock.get(), size));
        }
    }

    impl Heard {
        fn new(start: Instant) -> Heard {
            Heard {
                clock: Cell::new(start),
                sizes: RefCell::new(Vec::new()),
            }
        }

        fn sizes(&self) -> Vec<GridSize> {
            self.sizes.borrow().iter().map(|(_, size)| *size).collect()
        }
    }

    // A tab that has drawn once, so later sizes are drags and not first draws.
    fn drawn(size: GridSize, to: &Heard) -> ChildSize {
        let mut child = ChildSize::new(size);
        assert_eq!(child.changed(to, size, to.clock.get()), None);
        child
    }

    // A drag on the pretend clock: the grid changes every frame, 16 ms
    // apart, and the wait wakes whenever it asked to, as the task does.
    fn drag(child: &mut ChildSize, to: &Heard, sizes: &[GridSize]) {
        let frame = Duration::from_millis(16);
        let mut wake: Option<Instant> = None;
        let mut now = to.clock.get();
        let mut sizes = sizes.iter();
        loop {
            let size = sizes.next();
            while let Some(at) = wake.filter(|at| size.is_none() || *at <= now) {
                to.clock.set(at);
                wake = child.wake(to, at).map(|left| at + left);
            }
            let Some(size) = size else {
                return;
            };
            to.clock.set(now);
            if let Some(left) = child.changed(to, *size, now) {
                wake = Some(now + left);
            }
            now += frame;
        }
    }

    #[test]
    fn a_long_drag_tells_the_program_every_gap_and_last_the_size_it_ends_at() {
        let to = Heard::new(Instant::now());
        let mut child = drawn(grid(80, 24), &to);
        let sizes: Vec<GridSize> = (1..=60).map(|i| grid(80 + i, 24)).collect();
        drag(&mut child, &to, &sizes);
        let heard = to.sizes.borrow().clone();
        // 60 frames of 16 ms is just under a second: about ten sizes.
        assert!((9..=12).contains(&heard.len()), "told {}", heard.len());
        assert_eq!(heard.last().unwrap().1, grid(140, 24));
        for pair in heard.windows(2) {
            assert!(pair[1].0 - pair[0].0 >= GAP, "told twice within the gap");
        }
    }

    #[test]
    fn the_first_size_of_a_drag_is_told_at_once() {
        let to = Heard::new(Instant::now());
        let mut child = drawn(grid(80, 24), &to);
        assert_eq!(child.changed(&to, grid(81, 24), to.clock.get()), None);
        assert_eq!(to.sizes(), vec![grid(81, 24)]);
    }

    #[test]
    fn a_size_the_program_already_has_is_not_told_again() {
        let start = Instant::now();
        let to = Heard::new(start);
        let mut child = drawn(grid(80, 24), &to);
        assert_eq!(child.changed(&to, grid(90, 24), start), None);
        let soon = start + Duration::from_millis(16);
        assert_eq!(
            child.changed(&to, grid(80, 24), soon),
            Some(GAP - (soon - start))
        );
        assert_eq!(child.wake(&to, start + GAP), None);
        // It heard 90 and then 80 again; nothing sits waiting after that.
        assert_eq!(child.changed(&to, grid(90, 24), start + GAP), Some(GAP));
        assert_eq!(child.changed(&to, grid(80, 24), start + GAP * 2), None);
        assert_eq!(child.wake(&to, start + GAP * 2), None);
        assert_eq!(to.sizes(), vec![grid(90, 24), grid(80, 24)]);
    }

    #[test]
    fn a_wake_before_the_gap_is_over_waits_for_the_rest_and_keeps_the_size() {
        let start = Instant::now();
        let to = Heard::new(start);
        let mut child = drawn(grid(80, 24), &to);
        child.changed(&to, grid(100, 24), start);
        let at = start + Duration::from_millis(10);
        assert_eq!(
            child.changed(&to, grid(110, 24), at),
            Some(GAP - (at - start))
        );
        // A change while the wait runs does not start another one.
        let later = start + Duration::from_millis(50);
        assert_eq!(child.changed(&to, grid(120, 24), later), None);
        assert_eq!(child.wake(&to, later), Some(Duration::from_millis(50)));
        assert_eq!(child.wake(&to, start + GAP), None);
        assert_eq!(to.sizes(), vec![grid(100, 24), grid(120, 24)]);
    }

    #[test]
    fn a_tab_coming_into_view_tells_its_program_at_once_inside_the_gap() {
        let start = Instant::now();
        let to = Heard::new(start);
        let mut child = drawn(grid(80, 24), &to);
        child.changed(&to, grid(100, 24), start);
        let soon = start + Duration::from_millis(10);
        child.shown();
        assert_eq!(child.changed(&to, grid(120, 30), soon), None);
        assert_eq!(to.sizes(), vec![grid(100, 24), grid(120, 30)]);
    }

    #[test]
    fn a_tab_coming_into_view_at_its_own_size_tells_what_was_still_waiting() {
        let start = Instant::now();
        let to = Heard::new(start);
        let mut child = drawn(grid(80, 24), &to);
        child.changed(&to, grid(100, 24), start);
        // Switched away mid-drag, before the wait told 110.
        let soon = start + Duration::from_millis(10);
        assert!(child.changed(&to, grid(110, 24), soon).is_some());
        child.shown();
        assert_eq!(child.changed(&to, grid(110, 24), soon), None);
        // The old wait wakes, finds nothing left and ends.
        assert_eq!(child.wake(&to, start + GAP), None);
        assert_eq!(to.sizes(), vec![grid(100, 24), grid(110, 24)]);
    }

    #[test]
    fn a_first_draw_tells_the_size_it_measured_at_once() {
        let to = Heard::new(Instant::now());
        let mut child = ChildSize::new(grid(80, 24));
        assert_eq!(child.changed(&to, grid(132, 40), to.clock.get()), None);
        assert_eq!(to.sizes(), vec![grid(132, 40)]);
    }

    #[test]
    fn a_new_cell_size_alone_is_still_told() {
        let to = Heard::new(Instant::now());
        let mut child = ChildSize::new(grid(80, 24));
        let bigger = GridSize {
            cell_width: 10,
            cell_height: 21,
            ..grid(80, 24)
        };
        child.changed(&to, bigger, to.clock.get());
        assert_eq!(to.sizes(), vec![bigger]);
    }

    // A stand-in agent in a real terminal that writes the size it has, as
    // `stty size` gives it ("rows cols"), for every SIGWINCH it gets. `wait`
    // returns as soon as a trapped signal comes. Signals that come while it
    // is still writing the last one merge, which a busy machine makes
    // likely, so each size told is waited for until it is heard: every
    // signal is then counted, however slow the machine.
    struct Counter {
        pty: Pty,
        log: std::path::PathBuf,
        told: Cell<usize>,
        _tmp: tempfile::TempDir,
    }

    impl Hears for Counter {
        fn resize(&self, size: GridSize) {
            self.pty.resize(size);
            self.told.set(self.told.get() + 1);
            let landed = until(|| self.lines().len() >= self.told.get());
            assert!(landed, "the program never heard {size:?}");
        }
    }

    // Whether `done` comes true, looking often. The bound is only for a test
    // that fails: one that passes stops looking at once.
    fn until(done: impl Fn() -> bool) -> bool {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(30) {
            if done() {
                return true;
            }
            thread::sleep(Duration::from_millis(5));
        }
        false
    }

    impl Counter {
        fn start(size: GridSize) -> Option<Counter> {
            // It counts SIGWINCH, which Windows has no such thing as.
            if !process::RUNS_SCRIPTS {
                return None;
            }
            let tmp = tempfile::tempdir().unwrap();
            let log = tmp.path().join("winches");
            let ready = tmp.path().join("ready");
            let agent = tmp.path().join("agent");
            fs::write(
                &agent,
                r#"#!/bin/sh
trap 'stty size >> "$WINCHES"' WINCH
: > "$READY"
while :; do sleep 1 & wait $!; done
"#,
            )
            .unwrap();
            process::make_executable(&agent);
            let launch = Launch {
                program: agent.to_string_lossy().into_owned(),
                args: Vec::new(),
                cwd: tmp.path().to_path_buf(),
                env: vec![
                    ("WINCHES".into(), log.to_string_lossy().into_owned()),
                    ("READY".into(), ready.to_string_lossy().into_owned()),
                ],
            };
            let (pty, _events) = Pty::spawn(&launch, size, false).unwrap();
            assert!(until(|| ready.exists()), "the stand-in agent never started");
            Some(Counter {
                pty,
                log,
                told: Cell::new(0),
                _tmp: tmp,
            })
        }

        fn lines(&self) -> Vec<String> {
            fs::read_to_string(&self.log)
                .unwrap_or_default()
                .lines()
                .map(str::to_owned)
                .collect()
        }

        // The sizes it heard. Each one told has landed already; the moment
        // waited here is for a signal nobody sent, which would be a bug.
        fn heard(&self) -> Vec<String> {
            thread::sleep(Duration::from_millis(300));
            self.lines()
        }
    }

    fn sixty_frames() -> Vec<GridSize> {
        (1..=60).map(|i| grid(80 + i, 24 + i / 6)).collect()
    }

    // The real thing: a 60 frame drag in real time through ChildSize to the
    // terminal of a program that logs what it hears, with this thread
    // waking when ChildSize asks, as TerminalView's task does.
    #[test]
    fn a_program_in_a_tab_hears_a_few_sizes_for_a_whole_drag_and_ends_at_the_last() {
        let start = grid(80, 24);
        let Some(counter) = Counter::start(start) else {
            return;
        };
        let mut child = ChildSize::new(start);
        child.changed(&counter, start, Instant::now());
        let began = Instant::now();
        let mut wake: Option<Instant> = None;
        for size in sixty_frames() {
            if wake.is_some_and(|at| Instant::now() >= at) {
                wake = child
                    .wake(&counter, Instant::now())
                    .map(|left| Instant::now() + left);
            }
            if let Some(left) = child.changed(&counter, size, Instant::now()) {
                wake = Some(Instant::now() + left);
            }
            thread::sleep(Duration::from_millis(16));
        }
        while let Some(at) = wake {
            thread::sleep(at.saturating_duration_since(Instant::now()));
            wake = child
                .wake(&counter, Instant::now())
                .map(|left| Instant::now() + left);
        }
        let took = began.elapsed();
        let heard = counter.heard();
        // The first size at once, then at most one a GAP. A slow machine
        // stretches the drag and so hears more sizes, which is why the
        // bound follows the time the drag really took, and every size told
        // was heard on its own.
        let most = (took.as_millis() / GAP.as_millis()) as usize + 1;
        assert!(
            (3..=most).contains(&heard.len()),
            "heard {heard:?} in {took:?}"
        );
        assert_eq!(heard.len(), counter.told.get());
        assert_eq!(heard.last().map(String::as_str), Some("34 140"));
    }

    // The same drag sent straight to the terminal, a frame apart, as kennel
    // did before: the counter above would have caught a storm, every one of
    // the sixty sizes.
    #[test]
    fn telling_the_program_every_frame_is_a_storm_the_counter_sees() {
        let Some(counter) = Counter::start(grid(80, 24)) else {
            return;
        };
        let frames = sixty_frames();
        for size in &frames {
            counter.resize(*size);
            thread::sleep(Duration::from_millis(16));
        }
        let heard = counter.heard();
        let sent: Vec<String> = frames
            .iter()
            .map(|size| format!("{} {}", size.rows, size.cols))
            .collect();
        assert_eq!(heard, sent);
    }

    // A tab switched away from mid-drag and back before the gap is over:
    // its program hears the size it is drawn at right away, where a drag
    // frame that soon would have to wait. Whether a hidden tab stays quiet
    // while the window changes size is up to kennel's glue (ui/tabs.rs,
    // ui/pane.rs), which this doesn't reach.
    #[test]
    fn a_tab_shown_again_inside_the_gap_tells_its_program_at_once() {
        let start = grid(80, 24);
        let Some(counter) = Counter::start(start) else {
            return;
        };
        let mut child = ChildSize::new(start);
        let now = Instant::now();
        child.changed(&counter, start, now);
        child.changed(&counter, grid(100, 24), now);
        // That signal landed on its own; ChildSize's clock stays at `now`.
        assert_eq!(counter.heard(), vec!["24 100"]);
        child.shown();
        let soon = now + Duration::from_millis(10);
        assert_eq!(child.changed(&counter, grid(120, 30), soon), None);
        assert_eq!(counter.heard(), vec!["24 100", "30 120"]);
    }
}
