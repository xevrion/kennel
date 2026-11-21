// The last screen of a sleeping tab. When a tab goes to sleep (alt+z, the
// idle timer, alt+shift+z, quitting), what its terminal showed is written to
// the state folder's screens/ (kennel::still), and its card shows it dimmed
// behind it, so you see where it stopped. Waking it deletes the file: from
// then on the live terminal is the truth, and a crash leaves no stale one.
// Closing the tab deletes it too, and files no tab names go at start. The
// settings page turns it off, which deletes them all.
//
// Waking keeps the screen in memory a little longer: it stands in for the
// live terminal, a little dimmed and with a "Starting" badge, until the
// terminal says the program has drawn about as much (TerminalEvent::
// HoldEnded, see hold_left in terminal/mod.rs), or 2.5 s at most; then the
// live one fades in over it. Each waking tab has its own hold and fade.

use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use kennel::still;
use kennel::term::Screen;

use super::controls::popover_surface;
use super::fx::Presence;
use super::marks;
use super::style::px;
use super::style::{H_BUTTON_MD, R_PANE, S6, S10, S12, S20, Type, TypeExt};
use super::theme::Tokens;
use super::workspace::Workspace;
use crate::app::{Status, Tab};
use crate::terminal;

// Screens kept in memory, read back or captured; the rest stay on disk.
const CACHED: usize = 8;
// How much of the screen shows through behind a sleeping tab's card.
const DIM: f32 = 0.38;
// A waking tab's last screen is dimmed a little, enough to tell it from the
// live one at a glance.
const HELD_DIM: f32 = 0.7;
// How long quitting waits for screens still being written. Each is a few
// hundred KB at most, so this is only for a disk that hangs.
const QUIT_WAIT: Duration = Duration::from_secs(2);

#[derive(Default)]
pub struct Screens {
    // By file name, the one used last at the end.
    kept: Vec<(String, Rc<Screen>)>,
    reading: Vec<String>,
    // Files that could not be read, so they are not tried on every frame.
    missing: Vec<String>,
    // The last write or delete of each file, which the next one waits for:
    // a sleep and a quick wake must land in that order. Quitting waits for
    // all of them. One per tab at most, so they are never cleared.
    writes: HashMap<String, Task<()>>,
    // Tabs waking over their last screen, by id.
    held: HashMap<u64, Held>,
    // Tabs whose program waits for undo's copy (start in tabs.rs), with
    // the screen they hold once it runs. Until then their pane shows it.
    waiting: HashMap<u64, Rc<Screen>>,
    // Tabs that woke while their screen was still being read: they hold
    // it once it arrives, if their program has printed nothing yet.
    pending: Vec<(u64, String)>,
}

// A waking tab's last screen, and the live terminal fading in over it.
struct Held {
    screen: Rc<Screen>,
    live: Presence,
}

impl Held {
    fn over(&self) -> bool {
        self.live.shown() && !self.live.moving()
    }
}

impl Screens {
    fn get(&mut self, name: &str) -> Option<Rc<Screen>> {
        let at = self.kept.iter().position(|(n, _)| n == name)?;
        let entry = self.kept.remove(at);
        let screen = entry.1.clone();
        self.kept.push(entry);
        Some(screen)
    }

    // A screen in memory, for the picker to search, without counting as
    // used: searching every tab must not push out the ones cards show.
    pub(super) fn kept(&self, name: &str) -> Option<Rc<Screen>> {
        let (_, screen) = self.kept.iter().find(|(n, _)| n == name)?;
        Some(screen.clone())
    }

    fn put(&mut self, name: String, screen: Screen) {
        self.forget(&name);
        self.kept.push((name, Rc::new(screen)));
        if self.kept.len() > CACHED {
            self.kept.remove(0);
        }
    }

    fn forget(&mut self, name: &str) {
        self.kept.retain(|(n, _)| n != name);
        self.missing.retain(|n| n != name);
    }

    // Moves each fade on, and drops the screens the live terminal has
    // fully covered, so nothing is kept or drawn once they are gone.
    pub fn step(&mut self, dt: f32) {
        for held in self.held.values_mut() {
            held.live.step(dt);
        }
        self.held.retain(|_, held| !held.over());
    }

    pub fn moving(&self) -> bool {
        self.held.values().any(|held| held.live.moving())
    }
}

impl Workspace {
    // Just before a running tab stops to sleep: keeps what it shows, in
    // memory for its card at once, and on disk off the UI thread.
    pub(super) fn keep_screen(&mut self, id: u64, cx: &mut Context<Workspace>) {
        let Some((name, bytes, fresh)) = self.capture_screen(id, cx) else {
            return;
        };
        if fresh {
            self.save(cx);
        }
        if let Some(screen) = still::restore(&bytes) {
            self.screens.put(name.clone(), screen);
        }
        let dir = self.kennel.state_dir().to_path_buf();
        let file = name.clone();
        self.after_writes(name, cx, move || {
            if let Err(err) = still::save(&dir, &file, &bytes) {
                eprintln!("kennel-desktop: couldn't keep a tab's screen: {err}");
            }
        });
    }

    // On the way out every running tab sleeps, so each keeps its screen,
    // written before kennel goes, after the writes already on their way.
    pub(super) fn keep_all_screens(&mut self, cx: &mut Context<Workspace>) {
        let pending: Vec<Task<()>> = self.screens.writes.drain().map(|(_, t)| t).collect();
        let _ = cx
            .foreground_executor()
            .block_with_timeout(QUIT_WAIT, async move {
                for write in pending {
                    write.await;
                }
            });
        let running: Vec<u64> = (self.kennel.tabs.iter())
            .filter(|t| t.awake())
            .map(|t| t.id)
            .collect();
        let dir = self.kennel.state_dir().to_path_buf();
        let mut named = false;
        for id in running {
            if let Some((name, bytes, fresh)) = self.capture_screen(id, cx) {
                named |= fresh;
                let _ = still::save(&dir, &name, &bytes);
            }
        }
        if named {
            let _ = self.kennel.save();
        }
    }

    // A running tab's screen as a file's contents, under the name its tab
    // keeps it by, and whether that name is new: a tab keeping its first
    // screen gets one, which the caller saves in tabs.json.
    fn capture_screen(
        &mut self,
        id: u64,
        cx: &mut Context<Workspace>,
    ) -> Option<(String, Vec<u8>, bool)> {
        if !self.prefs.keep_screens {
            return None;
        }
        let tab = self.kennel.by_id(id).filter(|t| t.awake())?;
        // Put back to sleep before its program drew anything, or while it
        // still waited to start, a tab keeps the screen it woke on, not a
        // blank one.
        let held = self.held_screen(id).or(self.screens.waiting.get(&id));
        let bytes = match held {
            Some(screen) => still::capture(screen),
            None => tab.view()?.read(cx).still(),
        };
        let tab = self.kennel.by_id_mut(id)?;
        let fresh = tab.spec.screen.is_none();
        let name = tab.spec.screen.get_or_insert_with(still::new_name).clone();
        Some((name, bytes, fresh))
    }

    // Runs a write or delete of a screen file off the UI thread, once the
    // one before it on that file is done.
    fn after_writes(
        &mut self,
        name: String,
        cx: &mut Context<Workspace>,
        work: impl FnOnce() + Send + 'static,
    ) {
        let before = self.screens.writes.remove(&name);
        let task = cx.background_spawn(async move {
            if let Some(before) = before {
                before.await;
            }
            work();
        });
        self.screens.writes.insert(name, task);
    }

    // A tab starting again: its saved screen is out of date.
    pub(super) fn drop_screen(&mut self, index: usize, cx: &mut Context<Workspace>) {
        let name = (self.kennel.tabs.get(index))
            .filter(|t| !t.running())
            .and_then(|t| t.spec.screen.clone());
        if let Some(name) = name {
            self.delete_screen(name, cx);
        }
    }

    // A tab closed for good.
    pub(super) fn discard_screen(&mut self, tab: &Tab, cx: &mut Context<Workspace>) {
        if let Some(name) = tab.spec.screen.clone() {
            self.delete_screen(name, cx);
        }
    }

    fn delete_screen(&mut self, name: String, cx: &mut Context<Workspace>) {
        self.screens.forget(&name);
        let dir = self.kennel.state_dir().to_path_buf();
        let file = name.clone();
        self.after_writes(name, cx, move || still::remove(&dir, &file));
    }

    // The settings switch. Turned off, every saved screen is deleted at
    // once: they hold whatever the tabs printed.
    pub(super) fn set_keep_screens(&mut self, on: bool, cx: &mut Context<Workspace>) {
        self.prefs.keep_screens = on;
        self.save_prefs();
        if !on {
            self.screens.kept.clear();
            let held: Vec<u64> = self.screens.held.keys().copied().collect();
            for id in held {
                self.drop_held_screen(id, cx);
            }
            self.screens.pending.clear();
            self.screens.waiting.clear();
            self.prune_screens(cx);
        }
        cx.notify();
    }

    // At start: files no tab names any more, from tabs closed while kennel
    // could not tidy up, or by an older kennel. With keeping
    // screens turned off, every one goes, after any still being written.
    pub(super) fn prune_screens(&mut self, cx: &mut Context<Workspace>) {
        let keep: Vec<String> = (self.kennel.tabs.iter())
            .filter(|_| self.prefs.keep_screens)
            .filter_map(|t| t.spec.screen.clone())
            .collect();
        let pending: Vec<Task<()>> = self.screens.writes.drain().map(|(_, t)| t).collect();
        let dir = self.kennel.state_dir().to_path_buf();
        cx.background_spawn(async move {
            for write in pending {
                write.await;
            }
            still::prune(&dir, keep.iter().map(String::as_str));
        })
        .detach();
    }

    // The active tab's last screen, dimmed, filling the pane behind its card
    // where its terminal would be. Read from disk the first time it shows.
    pub(super) fn render_still(&mut self, cx: &mut Context<Workspace>) -> Option<AnyElement> {
        self.render_still_of(self.kennel.active_here()?, cx)
    }

    // The same for the tab at `index`, in whichever pane shows it.
    pub(super) fn render_still_of(
        &mut self,
        index: usize,
        cx: &mut Context<Workspace>,
    ) -> Option<AnyElement> {
        let screen = self.sleeping_screen(index, cx)?;
        Some(
            div()
                .absolute()
                .inset_0()
                .opacity(DIM)
                .child(terminal::still(screen, self.term_look()))
                .into_any_element(),
        )
    }

    // The last screen of the sleeping tab at `index`, when screens are
    // kept. Read from disk the first time it is asked for, and drawn once
    // that is done.
    pub(super) fn sleeping_screen(
        &mut self,
        index: usize,
        cx: &mut Context<Workspace>,
    ) -> Option<Rc<Screen>> {
        let tab = self.kennel.tabs.get(index)?;
        if !matches!(tab.status, Status::Sleeping) || !self.prefs.keep_screens {
            return None;
        }
        let name = tab.spec.screen.clone()?;
        let screen = self.screens.get(&name);
        if screen.is_none() {
            self.read_screen(name, cx);
        }
        screen
    }

    // The screen to hold over a tab about to wake: the one it went to sleep
    // on, when screens are kept. Once its card has shown it is in memory;
    // one still being read is held when it arrives (read_screen). Just
    // after kennel opens, the tab in view has not been read at all, so it
    // is read now, a few hundred KB at most, for the first frame to show it.
    pub(super) fn screen_to_hold(&mut self, index: usize) -> Option<Rc<Screen>> {
        let tab = self.kennel.tabs.get(index)?;
        if !self.prefs.keep_screens || !matches!(tab.status, Status::Sleeping) {
            return None;
        }
        let (id, name) = (tab.id, tab.spec.screen.clone()?);
        if let Some(screen) = self.screens.get(&name) {
            return Some(screen);
        }
        if self.screens.reading.contains(&name) {
            self.screens.pending.push((id, name));
            return None;
        }
        if index != self.kennel.active || self.screens.missing.contains(&name) {
            return None;
        }
        still::load(self.kennel.state_dir(), &name).map(Rc::new)
    }

    // The tab just woke: its last screen stands in for the terminal, which
    // says when to let go (TerminalEvent::HoldEnded).
    pub(super) fn hold_screen(&mut self, id: u64, screen: Rc<Screen>, cx: &mut Context<Workspace>) {
        let Some(view) = self.kennel.by_id(id).and_then(Tab::view).cloned() else {
            return;
        };
        let enough = terminal::filled_rows(&screen);
        view.update(cx, |view, cx| view.hold(enough, cx));
        let live = Presence::new(0., 0.);
        self.screens.held.insert(id, Held { screen, live });
        cx.notify();
    }

    // The program has drawn, a key or a click brought the live screen in,
    // or the tab is asking you something: the live terminal fades in. Out
    // of view there is nothing to fade.
    pub(super) fn release_screen(&mut self, id: u64, cx: &mut Context<Workspace>) {
        let active = self.kennel.tab().is_some_and(|tab| tab.id == id);
        let calm = self.calm(cx);
        let Some(held) = self.screens.held.get_mut(&id) else {
            return;
        };
        if held.live.shown() {
            return;
        }
        if active {
            held.live.show(calm);
        } else {
            self.screens.held.remove(&id);
        }
        if let Some(view) = self.kennel.by_id(id).and_then(Tab::view).cloned() {
            view.update(cx, |view, _| view.let_go());
        }
        cx.notify();
    }

    // The tab stopped, exited or closed, or screens are no longer kept:
    // whatever it shows now is the truth.
    pub(super) fn drop_held_screen(&mut self, id: u64, cx: &mut Context<Workspace>) {
        self.screens.pending.retain(|(pending, _)| *pending != id);
        self.screens.waiting.remove(&id);
        if self.screens.held.remove(&id).is_some()
            && let Some(view) = self.kennel.by_id(id).and_then(Tab::view).cloned()
        {
            view.update(cx, |view, _| view.let_go());
        }
    }

    // A tab that will wake over `screen` once undo's copy lets its program
    // start (start_held in tabs.rs takes it back).
    pub(super) fn wait_over_screen(&mut self, id: u64, screen: Rc<Screen>) {
        self.screens.waiting.insert(id, screen);
    }

    pub(super) fn take_waiting_screen(&mut self, id: u64) -> Option<Rc<Screen>> {
        self.screens.waiting.remove(&id)
    }

    // The last screen a tab shows while undo's copy holds its program back.
    pub(super) fn waiting_screen(&self, id: u64) -> Option<&Rc<Screen>> {
        self.screens.waiting.get(&id)
    }

    // The last screen a waking tab shows while its program has not drawn.
    pub(super) fn held_screen(&self, id: u64) -> Option<&Rc<Screen>> {
        let held = self.screens.held.get(&id)?;
        (!held.live.shown()).then_some(&held.screen)
    }

    // The tab in view's last screen over its terminal while it wakes: on
    // the pane's own background so nothing shows through, a little dimmed
    // and with a "Starting" badge so it does not pass for live, and fading
    // out as the live one comes in. It takes the pointer, so a drag can't
    // select text you can't see; a click lets the live screen in. A screen
    // kept at another size sits at the top left as it was, cut off at the
    // pane's edges or with room to spare.
    pub(super) fn render_held(
        &self,
        t: &Tokens,
        cx: &mut Context<Workspace>,
    ) -> Option<AnyElement> {
        self.render_held_of(self.kennel.active, t, cx)
    }

    // The same for the tab at `index`, in whichever pane shows it.
    pub(super) fn render_held_of(
        &self,
        index: usize,
        t: &Tokens,
        cx: &mut Context<Workspace>,
    ) -> Option<AnyElement> {
        let tab = self.kennel.tabs.get(index)?;
        let held = self.screens.held.get(&tab.id)?;
        let id = tab.id;
        Some(
            self.held_look(held.screen.clone(), tab, t)
                .opacity(1. - held.live.opacity())
                .when(!held.live.shown(), |el| {
                    el.occlude().on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, window, cx| {
                            this.release_screen(id, cx);
                            this.focus_active(window, cx);
                        }),
                    )
                })
                .into_any_element(),
        )
    }

    // The same look while the tab in view waits for undo's copy before its
    // program starts (render_holding in pane.rs), so the wait and the wake
    // read as one. Nothing is live under it yet, so a click changes nothing.
    pub(super) fn render_waiting_screen(&self, t: &Tokens) -> Option<AnyElement> {
        let tab = self.kennel.tab()?;
        let screen = self.screens.waiting.get(&tab.id)?;
        Some(
            self.held_look(screen.clone(), tab, t)
                .occlude()
                .into_any_element(),
        )
    }

    fn held_look(&self, screen: Rc<Screen>, tab: &Tab, t: &Tokens) -> Div {
        let badge = popover_surface(t)
            .absolute()
            .top(px(S12))
            .right(px(S20))
            .flex_row()
            .items_center()
            .gap(px(S6))
            .h(px(H_BUTTON_MD))
            .px(px(S10))
            .py_0()
            .typ(Type::Small)
            .text_color(t.text_secondary)
            .child(marks::spinner(t.text_secondary))
            .child(format!("Starting {}", tab.spec.label()));
        div()
            .absolute()
            .inset_0()
            .overflow_hidden()
            .rounded(px(R_PANE))
            .bg(t.bg_pane)
            .child(
                div()
                    .size_full()
                    .opacity(HELD_DIM)
                    .child(terminal::still(screen, self.term_look())),
            )
            .child(badge)
    }

    fn read_screen(&mut self, name: String, cx: &mut Context<Workspace>) {
        if self.screens.reading.contains(&name) || self.screens.missing.contains(&name) {
            return;
        }
        self.screens.reading.push(name.clone());
        let dir = self.kennel.state_dir().to_path_buf();
        cx.spawn(async move |this, cx| {
            let file = name.clone();
            let bytes = cx
                .background_spawn(async move { still::read(&dir, &file) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.screens.reading.retain(|n| *n != name);
                let waking = (this.screens.pending.iter())
                    .position(|(_, n)| *n == name)
                    .map(|at| this.screens.pending.remove(at).0);
                match (bytes.as_deref().and_then(still::restore), waking) {
                    // A tab that woke while this was read: its file is gone
                    // already, so the screen is not kept, only held, and
                    // only while its program has printed nothing.
                    (Some(screen), Some(id)) => {
                        let tab = this.kennel.by_id(id);
                        let quiet = (tab.and_then(Tab::run)).is_some_and(|run| !run.started);
                        if tab.is_some_and(Tab::holding) {
                            this.screens.waiting.insert(id, Rc::new(screen));
                            cx.notify();
                        } else if quiet {
                            this.hold_screen(id, Rc::new(screen), cx);
                        }
                    }
                    (Some(screen), None) => {
                        this.screens.put(name, screen);
                        cx.notify();
                    }
                    (None, _) => this.screens.missing.push(name),
                }
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use kennel::term::{Colors, Rgb, Screen};

    use super::{CACHED, Held, Presence, Screens};

    fn screen(text: &str) -> Screen {
        let mut screen = Screen::new(20, 2);
        let black = Rgb { r: 0, g: 0, b: 0 };
        let colors = Colors {
            fg: black,
            bg: black,
        };
        screen.feed(text.as_bytes(), &colors);
        screen
    }

    #[test]
    fn the_screens_used_last_stay_in_memory() {
        let mut screens = Screens::default();
        for i in 0..CACHED {
            screens.put(format!("s{i}"), screen("x"));
        }
        // Looking at the oldest makes it the newest, so the next one put
        // pushes out the second oldest instead.
        assert!(screens.get("s0").is_some());
        screens.put("new".into(), screen("y"));
        assert_eq!(screens.kept.len(), CACHED);
        assert!(screens.get("s0").is_some() && screens.get("s1").is_none());
        // Kept again under a name it had, it replaces the old one.
        screens.put("new".into(), screen("z"));
        assert_eq!(screens.get("new").unwrap().last_lines(1), ["z"]);
        screens.missing.push("gone".into());
        screens.forget("gone");
        screens.forget("new");
        assert!(screens.missing.is_empty() && screens.get("new").is_none());
    }

    #[test]
    fn each_waking_tab_fades_on_its_own_and_is_dropped_once_covered() {
        let mut screens = Screens::default();
        for id in [1, 2] {
            let live = Presence::new(0., 0.);
            let screen = Rc::new(screen("old"));
            screens.held.insert(id, Held { screen, live });
        }
        // Holding still costs no frames, and stepping keeps both.
        assert!(!screens.moving());
        screens.step(1. / 60.);
        assert_eq!(screens.held.len(), 2);
        // Tab 1's live screen comes in; tab 2 still holds.
        screens.held.get_mut(&1).unwrap().live.show(false);
        assert!(screens.moving());
        for _ in 0..120 {
            screens.step(1. / 60.);
        }
        assert!(!screens.moving());
        assert!(!screens.held.contains_key(&1) && screens.held.contains_key(&2));
        // Under calm the fade snaps, and the screen goes on the next step.
        screens.held.get_mut(&2).unwrap().live.show(true);
        screens.step(0.);
        assert!(screens.held.is_empty());
    }
}
