// Keeps the machine from suspending while an agent works, with a logind
// inhibitor lock: https://systemd.io/INHIBITOR_LOCKS/
//
// logind hands back a file descriptor, and the lock lasts exactly as long
// as that stays open: dropping it lets the machine sleep again, and so does
// kennel exiting or crashing. Only "sleep" is inhibited, so the screen still
// locks and blanks; closing the lid still suspends on most setups, since
// logind's LidSwitchIgnoreInhibited defaults to yes.
//
// Platform note: logind on the D-Bus system bus is Linux-only, so this
// belongs in the platform module once that lands. macOS would use an IOKit
// power assertion and Windows SetThreadExecutionState.

use zbus::Connection;
use zbus::zvariant::OwnedFd;

const LOGIND: &str = "org.freedesktop.login1";
const PATH: &str = "/org/freedesktop/login1";
const MANAGER: &str = "org.freedesktop.login1.Manager";

// Asks logind for a lock that blocks suspend until the descriptor closes.
// "block" and not "delay": a delay lock only holds sleep off for a few
// seconds, which helps an app save its state, not an agent finish its work.
pub async fn inhibit() -> zbus::Result<OwnedFd> {
    let bus = Connection::system().await?;
    let reply = bus
        .call_method(
            Some(LOGIND),
            PATH,
            Some(MANAGER),
            "Inhibit",
            &("sleep", "kennel", "agents are working", "block"),
        )
        .await?;
    // The lock is tied to the descriptor, not to the connection, which can
    // go once it has answered.
    reply.body().deserialize::<OwnedFd>()
}

// What to do after the wish changed.
#[derive(Debug, PartialEq, Eq)]
pub enum Step {
    Ask,
    Nothing,
}

// Whether kennel holds the lock, or is asking for it. `L` is the lock: the
// descriptor in the app, anything in tests.
pub struct Awake<L = OwnedFd> {
    want: bool,
    lock: Option<L>,
    asking: bool,
    // logind said no or could not be reached (no system bus, no logind, a
    // policy that refuses): asked again only once the wish starts over.
    refused: bool,
}

impl<L> Default for Awake<L> {
    fn default() -> Awake<L> {
        Awake {
            want: false,
            lock: None,
            asking: false,
            refused: false,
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
        if want && self.lock.is_none() && !self.asking && !self.refused {
            self.asking = true;
            return Step::Ask;
        }
        Step::Nothing
    }

    // logind answered. A lock that came back after the work was done is let
    // go at once; if the work started again meanwhile, it is kept.
    pub fn answered(&mut self, lock: Option<L>) {
        self.asking = false;
        match lock {
            Some(lock) if self.want => self.lock = Some(lock),
            Some(_) => {}
            None => self.refused = self.want,
        }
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
}
