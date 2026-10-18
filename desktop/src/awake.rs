// Keeps the machine from suspending while an agent works, with a lock the
// system holds sleep off for (platform::power) for exactly as long as kennel
// keeps it.

use std::time::Duration;

use crate::platform::power;
pub use crate::platform::power::{hopeless, inhibit};

// A tab says it works until its agent says otherwise, and an interrupted or
// hung one may never say. Agents at work redraw their spinner many times a
// second, so a "working" tab that printed nothing for this long is not
// holding the machine awake.
pub const QUIET: Duration = Duration::from_secs(20 * 60);

// What to do after the wish changed.
#[derive(Debug, PartialEq, Eq)]
pub enum Step {
    Ask,
    Nothing,
}

// Whether kennel holds the lock, or is asking for it. `L` is the lock: the
// system's in the app, anything in tests.
pub struct Awake<L = power::Lock> {
    want: bool,
    lock: Option<L>,
    asking: bool,
    // The system said no (a policy that refuses): asked again only once the
    // wish starts over.
    refused: bool,
    // There is nothing to ask (no logind): never asked again this run.
    gave_up: bool,
    // A failure was logged already; the rest go unsaid.
    logged: bool,
}

impl<L> Default for Awake<L> {
    fn default() -> Awake<L> {
        Awake {
            want: false,
            lock: None,
            asking: false,
            refused: false,
            gave_up: false,
            logged: false,
        }
    }
}

impl<L> Awake<L> {
    // `want` is whether any tab works and the setting is on. Not wanting it
    // lets the lock go right here.
    pub fn want(&mut self, want: bool) -> Step {
        if !want {
            self.lock = None;
            self.refused = false;
        }
        self.want = want;
        if want && self.lock.is_none() && !self.asking && !self.refused && !self.gave_up {
            self.asking = true;
            return Step::Ask;
        }
        Step::Nothing
    }

    // The system answered. A lock that came back after the work was done is let
    // go at once; if the work started again meanwhile, it is kept.
    pub fn answered(&mut self, lock: Option<L>) {
        self.asking = false;
        match lock {
            Some(lock) if self.want => self.lock = Some(lock),
            Some(_) => {}
            None => self.refused = self.want,
        }
    }

    // The system could not be asked or said no. `hopeless` when it isn't there
    // at all. Returns whether this is worth a line in the log: only the
    // first failure of the run is, or every agent turn would add one.
    pub fn failed(&mut self, hopeless: bool) -> bool {
        self.answered(None);
        self.gave_up |= hopeless;
        !std::mem::replace(&mut self.logged, true)
    }

    #[cfg(test)]
    pub fn held(&self) -> bool {
        self.lock.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::rc::Rc;

    // Counts how many locks are open, like logind would.
    struct Lock(Rc<Cell<i32>>);

    impl Lock {
        fn new(open: &Rc<Cell<i32>>) -> Lock {
            open.set(open.get() + 1);
            Lock(open.clone())
        }
    }

    impl Drop for Lock {
        fn drop(&mut self) {
            self.0.set(self.0.get() - 1);
        }
    }

    #[test]
    fn the_lock_is_held_exactly_while_something_works() {
        let open = Rc::new(Cell::new(0));
        let mut awake: Awake<Lock> = Awake::default();
        assert_eq!(awake.want(false), Step::Nothing);
        assert_eq!(awake.want(true), Step::Ask);
        // Asked once, even if more tabs start working meanwhile.
        assert_eq!(awake.want(true), Step::Nothing);
        awake.answered(Some(Lock::new(&open)));
        assert!(awake.held());
        assert_eq!(open.get(), 1);
        assert_eq!(awake.want(true), Step::Nothing);
        awake.want(false);
        assert!(!awake.held());
        assert_eq!(open.get(), 0);
    }

    #[test]
    fn a_lock_that_arrives_after_the_work_ended_is_let_go() {
        let open = Rc::new(Cell::new(0));
        let mut awake: Awake<Lock> = Awake::default();
        assert_eq!(awake.want(true), Step::Ask);
        awake.want(false);
        awake.answered(Some(Lock::new(&open)));
        assert!(!awake.held());
        assert_eq!(open.get(), 0);
        // Working again before the answer keeps it.
        assert_eq!(awake.want(true), Step::Ask);
        awake.want(false);
        awake.want(true);
        awake.answered(Some(Lock::new(&open)));
        assert!(awake.held());
        assert_eq!(open.get(), 1);
    }

    #[test]
    fn a_refusal_is_not_asked_again_until_the_work_starts_over() {
        let mut awake: Awake<()> = Awake::default();
        assert_eq!(awake.want(true), Step::Ask);
        awake.answered(None);
        assert_eq!(awake.want(true), Step::Nothing);
        awake.want(false);
        assert_eq!(awake.want(true), Step::Ask);
    }

    #[test]
    fn no_logind_means_never_asking_again_and_one_log_line() {
        let mut awake: Awake<()> = Awake::default();
        assert_eq!(awake.want(true), Step::Ask);
        // A refusal is logged once, and asked again on the next work.
        assert!(awake.failed(false));
        awake.want(false);
        assert_eq!(awake.want(true), Step::Ask);
        assert!(!awake.failed(false));
        awake.want(false);
        assert_eq!(awake.want(true), Step::Ask);
        // Nobody to ask: never again.
        assert!(!awake.failed(true));
        awake.want(false);
        assert_eq!(awake.want(true), Step::Nothing);
    }
}
