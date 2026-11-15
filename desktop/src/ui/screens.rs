// The last screen of a sleeping tab. When a tab goes to sleep (alt+z, the
// idle timer, alt+shift+z, quitting), what its terminal showed is written to
// the state folder's screens/ (kennel::still), and its card shows it dimmed
// behind it, so you see where it stopped. Waking it deletes the file: from
// then on the live terminal is the truth, and a crash leaves no stale one.
// Closing the tab deletes it too, and files no tab names go at start. The
// settings page turns it off, which deletes them all.
//
// Waking keeps the screen in memory a little longer: it stands in for the
// live terminal, at full strength, until the program has drawn its own
// first screen (TerminalEvent::Drawn), then the live one fades in over it
// (fx.live). So the pane never goes blank while claude starts.

use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::*;
use kennel::still;
use kennel::term::Screen;

use super::fx::Presence;
use super::theme::Tokens;
use super::workspace::Workspace;
use crate::app::{Status, Tab};
use crate::terminal;

// Screens kept in memory, read back or captured; the rest stay on disk.
const CACHED: usize = 8;
// How much of the screen shows through behind a sleeping tab's card.
const DIM: f32 = 0.38;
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
    // The tab waking over its last screen, and that screen.
    held: Option<(u64, Rc<Screen>)>,
}

impl Screens {
    fn get(&mut self, name: &str) -> Option<Rc<Screen>> {
        let at = self.kept.iter().position(|(n, _)| n == name)?;
        let entry = self.kept.remove(at);
        let screen = entry.1.clone();
        self.kept.push(entry);
        Some(screen)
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
                eprintln!("kennel-desktop: could not keep a tab's screen: {err}");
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
            .filter(|t| t.running())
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
        let tab = self.kennel.by_id(id).filter(|t| t.running())?;
        // Put back to sleep before its program drew anything, a tab keeps
        // the screen it woke on, not a blank one.
        let bytes = match self.held_screen(id) {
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
            self.screens.held = None;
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
        let tab = self.kennel.tab()?;
        if !matches!(tab.status, Status::Sleeping) || !self.prefs.keep_screens {
            return None;
        }
        let name = tab.spec.screen.clone()?;
        let Some(screen) = self.screens.get(&name) else {
            self.read_screen(name, cx);
            return None;
        };
        Some(
            div()
                .absolute()
                .inset_0()
                .opacity(DIM)
                .child(terminal::still(screen, self.font_size()))
                .into_any_element(),
        )
    }

    // The screen to hold over a tab about to wake: the one it went to sleep
    // on, when screens are kept and the tab is the one in view. Just after
    // kennel opens it has not been read yet, so it is read now, a few
    // hundred KB at most, for the first frame to show it.
    pub(super) fn screen_to_hold(&mut self, index: usize) -> Option<Rc<Screen>> {
        let tab = self.kennel.tabs.get(index)?;
        if !self.prefs.keep_screens
            || index != self.kennel.active
            || !matches!(tab.status, Status::Sleeping)
        {
            return None;
        }
        let name = tab.spec.screen.clone()?;
        if let Some(screen) = self.screens.get(&name) {
            return Some(screen);
        }
        if self.screens.missing.contains(&name) {
            return None;
        }
        still::load(self.kennel.state_dir(), &name).map(Rc::new)
    }

    // The tab just woke: its last screen stands in for the terminal.
    pub(super) fn hold_screen(&mut self, id: u64, screen: Rc<Screen>) {
        self.screens.held = Some((id, screen));
        self.fx.live = Presence::new(0., 0.);
    }

    // The program has drawn, or you typed: the live terminal fades in.
    pub(super) fn release_screen(&mut self, id: u64, cx: &mut Context<Workspace>) {
        if self.held_screen(id).is_some() {
            let calm = self.calm(cx);
            self.fx.live.show(calm);
            cx.notify();
        }
    }

    // The tab stopped, exited or closed: whatever it shows now is the truth.
    pub(super) fn drop_held_screen(&mut self, id: u64) {
        if self
            .screens
            .held
            .as_ref()
            .is_some_and(|(held, _)| *held == id)
        {
            self.screens.held = None;
        }
    }

    // The last screen a waking tab shows while its program has not drawn.
    pub(super) fn held_screen(&self, id: u64) -> Option<&Rc<Screen>> {
        let (held, screen) = self.screens.held.as_ref()?;
        (*held == id && !self.fx.live.shown()).then_some(screen)
    }

    // The waking tab's last screen over its terminal, on the pane's own
    // background so nothing shows through, fading out as the live one
    // comes in. A screen kept at another size sits at the top left as it
    // was, cut off at the pane's edges or with room to spare.
    pub(super) fn render_held(&mut self, t: &Tokens) -> Option<AnyElement> {
        let (id, screen) = self.screens.held.clone()?;
        if self.fx.live.shown() && !self.fx.live.moving() {
            self.screens.held = None;
            return None;
        }
        if self.kennel.tab().map(|tab| tab.id) != Some(id) {
            return None;
        }
        Some(
            div()
                .absolute()
                .inset_0()
                .overflow_hidden()
                .bg(t.bg_pane)
                .opacity(1. - self.fx.live.opacity())
                .child(terminal::still(screen, self.font_size()))
                .into_any_element(),
        )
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
                match bytes.as_deref().and_then(still::restore) {
                    Some(screen) => {
                        this.screens.put(name, screen);
                        cx.notify();
                    }
                    None => this.screens.missing.push(name),
                }
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use kennel::term::{Colors, Rgb, Screen};

    use super::{CACHED, Screens};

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
}
