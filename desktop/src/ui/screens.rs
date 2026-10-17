// The last screen of a sleeping tab. When a tab goes to sleep (alt+z, the
// idle timer, alt+shift+z, quitting), what its terminal showed is written to
// the state folder's screens/ (kennel::still), and its card shows it dimmed
// behind it, so you see where it stopped. Waking it deletes the file: from
// then on the live terminal is the truth, and a crash leaves no stale one.
// Closing the tab deletes it too, and files no tab names go at start.

use std::rc::Rc;

use gpui_kit::*;
use kennel::still;
use kennel::term::Screen;

use super::workspace::Workspace;
use crate::app::{Status, Tab};
use crate::terminal;

// Screens kept in memory, read back or captured; the rest stay on disk.
const CACHED: usize = 8;
// How much of the screen shows through behind a sleeping tab's card.
const DIM: f32 = 0.38;

#[derive(Default)]
pub struct Screens {
    // By file name, the one used last at the end.
    kept: Vec<(String, Rc<Screen>)>,
    reading: Vec<String>,
    // Files that could not be read, so they are not tried on every frame.
    missing: Vec<String>,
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
        let Some((name, bytes)) = self.capture_screen(id, cx) else {
            return;
        };
        if let Some(screen) = still::restore(&bytes) {
            self.screens.put(name.clone(), screen);
        }
        let dir = self.kennel.state_dir().to_path_buf();
        cx.background_spawn(async move {
            if let Err(err) = still::save(&dir, &name, &bytes) {
                eprintln!("kennel-desktop: could not keep a tab's screen: {err}");
            }
        })
        .detach();
    }

    // On the way out every running tab sleeps, so each keeps its screen,
    // written before kennel goes.
    pub(super) fn keep_all_screens(&mut self, cx: &mut Context<Workspace>) {
        let running: Vec<u64> = (self.kennel.tabs.iter())
            .filter(|t| t.running())
            .map(|t| t.id)
            .collect();
        let dir = self.kennel.state_dir().to_path_buf();
        let mut named = false;
        for id in running {
            named |= self
                .kennel
                .by_id(id)
                .is_some_and(|t| t.spec.screen.is_none());
            if let Some((name, bytes)) = self.capture_screen(id, cx) {
                let _ = still::save(&dir, &name, &bytes);
            }
        }
        if named {
            let _ = self.kennel.save();
        }
    }

    // The tab's screen as a file's contents, under the name its tab keeps
    // it by; a tab keeping its first one gets a name, saved in tabs.json.
    fn capture_screen(
        &mut self,
        id: u64,
        cx: &mut Context<Workspace>,
    ) -> Option<(String, Vec<u8>)> {
        if !self.prefs.keep_screens {
            return None;
        }
        let bytes = self.kennel.by_id(id)?.view()?.read(cx).still();
        let tab = self.kennel.by_id_mut(id)?;
        let fresh = tab.spec.screen.is_none();
        let name = tab.spec.screen.get_or_insert_with(still::new_name).clone();
        if fresh {
            self.save(cx);
        }
        Some((name, bytes))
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
        cx.background_spawn(async move { still::remove(&dir, &name) })
            .detach();
    }

    // At start: files no tab names any more, from tabs closed while kennel
    // could not tidy up, or by an older kennel or the TUI. With keeping
    // screens turned off in desktop.json, every one goes.
    pub(super) fn prune_screens(&self, cx: &mut Context<Workspace>) {
        let keep: Vec<String> = (self.kennel.tabs.iter())
            .filter(|_| self.prefs.keep_screens)
            .filter_map(|t| t.spec.screen.clone())
            .collect();
        let dir = self.kennel.state_dir().to_path_buf();
        cx.background_spawn(async move {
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
