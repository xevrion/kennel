// The cursor blinking, when the settings ask for it. It blinks only while
// the pane has the keys in the window in front, and with reduce motion
// off, and stops, shown, BLINK_FOR after the last key, so a terminal left
// alone draws nothing until something changes (AGENTS.md "Stay fast at
// rest"). The view runs the timer (TerminalView::wake_blink); this says
// what each moment shows.

use std::time::{Duration, Instant};

// Half a blink: shown this long, then hidden this long.
pub const HALF: Duration = Duration::from_millis(530);
// How long after the last key the cursor goes on blinking.
pub const BLINK_FOR: Duration = Duration::from_secs(10);

#[derive(Default)]
pub struct Blink {
    // When the last key woke it, while it blinks.
    since: Option<Instant>,
}

impl Blink {
    // A key, focus coming in or the setting turned on: shown at once, and
    // blinking from here.
    pub fn wake(&mut self, now: Instant) {
        self.since = Some(now);
    }

    // Focus gone or the setting off: shown, and still.
    pub fn stop(&mut self) {
        self.since = None;
    }

    pub fn blinking(&self) -> bool {
        self.since.is_some()
    }

    // Whether the cursor shows at `now`. Past BLINK_FOR it stops, shown.
    pub fn shown(&mut self, now: Instant) -> bool {
        let Some(since) = self.since else {
            return true;
        };
        let gone = now.saturating_duration_since(since);
        if gone >= BLINK_FOR {
            self.since = None;
            return true;
        }
        (gone.as_millis() / HALF.as_millis()).is_multiple_of(2)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cursor_blinks_then_rests_shown() {
        let t0 = Instant::now();
        let mut blink = Blink::default();
        assert!(blink.shown(t0));
        blink.wake(t0);
        assert!(blink.shown(t0));
        assert!(!blink.shown(t0 + HALF));
        assert!(blink.shown(t0 + HALF * 2));
        assert!(blink.blinking());
        // Left alone, it stops shown and asks for no more frames.
        assert!(blink.shown(t0 + BLINK_FOR));
        assert!(!blink.blinking());
        assert!(blink.shown(t0 + BLINK_FOR + HALF));
    }

    #[test]
    fn a_key_shows_the_cursor_and_starts_the_wait_again() {
        let t0 = Instant::now();
        let mut blink = Blink::default();
        blink.wake(t0);
        let key = t0 + BLINK_FOR - HALF;
        blink.wake(key);
        assert!(blink.shown(key));
        assert!(!blink.shown(key + HALF));
        assert!(blink.blinking());
        blink.stop();
        assert!(blink.shown(key + HALF));
    }
}
