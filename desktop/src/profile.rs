//! KENNEL_PROFILE_START=1: times each step kennel takes before its first
//! frame, prints them to stderr and quits before any window opens (main.rs).
//! gpui then starts headless, so on a Mac there is no Dock icon or menu bar
//! either. For measuring startup against a throwaway state folder; nothing is
//! timed or printed without it.

use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

pub const VAR: &str = "KENNEL_PROFILE_START";

static ON: OnceLock<bool> = OnceLock::new();
static STEPS: Mutex<Option<Steps>> = Mutex::new(None);

struct Steps {
    // When the last step ended.
    last: Instant,
    done: Vec<(&'static str, Duration)>,
}

pub fn on() -> bool {
    *ON.get_or_init(|| std::env::var_os(VAR).is_some_and(|v| v == "1"))
}

// The first step begins here, as main does.
pub fn begin() {
    if on() {
        *STEPS.lock().unwrap_or_else(PoisonError::into_inner) = Some(Steps {
            last: Instant::now(),
            done: Vec::new(),
        });
    }
}

// Ends the step called `name`, which began when the one before it ended.
pub fn step(name: &'static str) {
    if !on() {
        return;
    }
    let now = Instant::now();
    let mut steps = STEPS.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(steps) = steps.as_mut() {
        steps.done.push((name, now - steps.last));
        steps.last = now;
    }
}

// One line per step in milliseconds, then the total.
pub fn report() {
    let steps = STEPS.lock().unwrap_or_else(PoisonError::into_inner);
    let Some(steps) = steps.as_ref() else {
        return;
    };
    let mut total = Duration::ZERO;
    for (name, took) in &steps.done {
        eprintln!("{:>9.2} ms  {name}", ms(*took));
        total += *took;
    }
    eprintln!("{:>9.2} ms  total before the window", ms(total));
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}
