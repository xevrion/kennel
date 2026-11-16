use std::collections::HashMap;
use std::time::{Duration, Instant};

// Desktop notifications: what is said and when. Reaching the system's
// notifications is platform::notify's.
pub use crate::platform::Heard;
pub use crate::platform::notify::{
    Bus, close, connect, heard, identify, show, show_with_quit, signals,
};
use crate::platform::{SYSTEM, System};

// A tab that keeps flipping between working and idle gets one notification in
// this long, not one per flip.
const GAP: Duration = Duration::from_secs(5);

// What a tab's agent did that is worth telling you about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum News {
    Finished,
    Waiting,
    // Its brake stopped the agent (brake.rs).
    Braked,
    // It has waited on you for the reminder's time, once per wait
    // (attention::Nudges).
    StillWaiting,
    // Its programs passed the memory limit in settings, or kept a core busy
    // while idle (runaway.rs).
    Runaway,
    // It printed the text you watched it for (ui/watch.rs).
    Printed,
}

impl News {
    // `who` is what runs in the tab: claude, codex, or an agent's name.
    pub fn text(self, who: &str) -> String {
        match self {
            News::Finished => format!("{who} finished"),
            News::Waiting => format!("{who} is waiting on you"),
            News::Braked => format!("{who} stopped by its brake"),
            News::StillWaiting => format!("{who} is still waiting on you"),
            News::Runaway => format!("{who} passed its memory or CPU warning"),
            News::Printed => format!("{who} printed what you watched for"),
        }
    }
}

// "claude printed “tests passed”", for a watched tab's notification and
// toast, with long text cut.
pub fn printed(who: &str, text: &str) -> String {
    format!("{who} printed “{}”", kennel::text::fit(text, 60))
}

// The reminder: "claude has waited 20 min: Run git push --force", with what
// the agent asks once the transcript has said (the row's words).
pub fn still_waiting(who: &str, waited: Duration, asks: Option<&str>) -> String {
    let waited = crate::attention::waited(waited);
    match asks {
        Some(asks) => format!("{who} has waited {waited}: {asks}"),
        None => format!("{who} has waited {waited}"),
    }
}

// Said once when the window closes and its tabs keep running, so kennel never
// goes on out of sight without a word.
pub const STILL_RUNNING: &str = "kennel is still running";

// What the tray is called where kennel runs, for "quit from the tray", and
// how to say kennel has no icon there. macOS keeps it in the menu bar, which
// is always there even when kennel's icon is not.
pub const TRAY: &str = tray_words(SYSTEM).0;
pub const NO_TRAY: &str = tray_words(SYSTEM).1;

const fn tray_words(system: System) -> (&'static str, &'static str) {
    match system {
        System::Mac => ("menu bar", "No menu bar icon"),
        System::Linux | System::Windows => ("tray", "No tray here"),
    }
}

// It also says how to quit for good: from the tray when a panel shows
// kennel's icon, else with `quit_key` once the window is back, or its
// sidebar's button when keys.json took the key away. The note's own "quit
// kennel" button does it too, where the server shows buttons.
pub fn still_running(tabs: usize, tray: bool, quit_key: Option<&str>) -> String {
    let tabs = match tabs {
        1 => "1 tab keeps".to_string(),
        n => format!("{n} tabs keep"),
    };
    let quit = match (tray, quit_key) {
        (true, _) => format!("or quit from the {TRAY}"),
        (false, Some(key)) => format!("and {key} to quit"),
        (false, None) => "and quit from its sidebar".to_string(),
    };
    format!("{tabs} going. Click here or open kennel again to see them, {quit}")
}

// You are looking at a tab when it is the active one and the window has
// focus; news from any other tab is worth a notification.
pub fn wanted(enabled: bool, tab: u64, active: Option<u64>, focused: bool) -> bool {
    enabled && !(focused && active == Some(tab))
}

// Each tab's notification on screen, so the next one replaces it instead of
// piling up, and a click finds its tab.
#[derive(Default)]
pub struct Shown {
    tabs: HashMap<u64, Last>,
}

// A tab's last notification: the server's id for it (0 while the server has
// not answered, or once it is gone), when it was sent, what it said, and
// whether you have looked at the tab since.
struct Last {
    id: u32,
    at: Instant,
    news: News,
    seen: bool,
}

impl Shown {
    // Whether the tab may notify now, and if so the notification to replace
    // (0 for none). Only the same news is held back for the gap: "finished"
    // right after "waiting on you" is new, and must not be lost, and so is
    // anything after you looked at the tab. Saying yes starts the gap,
    // before the server answers, so a quick second event cannot slip in.
    pub fn claim(&mut self, tab: u64, news: News, now: Instant) -> Option<u32> {
        let id = match self.tabs.get(&tab) {
            Some(last) if !last.seen && last.news == news && now.duration_since(last.at) < GAP => {
                return None;
            }
            Some(last) => last.id,
            None => 0,
        };
        let last = Last {
            id,
            at: now,
            news,
            seen: false,
        };
        self.tabs.insert(tab, last);
        Some(id)
    }

    // You looked at the tab, so what it says next is news even within the
    // gap: an agent that asks again right after you answered it. Its
    // notification on screen is still the one the next replaces.
    pub fn seen(&mut self, tab: u64) {
        if let Some(last) = self.tabs.get_mut(&tab) {
            last.seen = true;
        }
    }

    // The server's id for the tab's notification, once it answers.
    pub fn shown(&mut self, tab: u64, id: u32) {
        if let Some(last) = self.tabs.get_mut(&tab) {
            last.id = id;
        }
    }

    // The server reuses ids, so one that is gone must not be replaced or
    // matched to a click again: it may be another app's by then.
    pub fn closed(&mut self, id: u32) {
        for last in self.tabs.values_mut().filter(|last| last.id == id) {
            last.id = 0;
        }
    }

    // A server that started over counts its ids from 1 again.
    pub fn forget(&mut self) {
        for last in self.tabs.values_mut() {
            last.id = 0;
        }
    }

    pub fn tab_of(&self, id: u32) -> Option<u64> {
        self.tabs
            .iter()
            .find(|(_, last)| id != 0 && last.id == id)
            .map(|(tab, _)| *tab)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_flapping_tab_notifies_once_per_gap_and_replaces_its_last() {
        let mut shown = Shown::default();
        let now = Instant::now();
        assert_eq!(shown.claim(1, News::Finished, now), Some(0));
        let soon = now + Duration::from_secs(1);
        assert_eq!(shown.claim(1, News::Finished, soon), None);
        shown.shown(1, 42);
        assert_eq!(shown.claim(2, News::Finished, now), Some(0));
        assert_eq!(shown.claim(1, News::Finished, now + GAP), Some(42));
        assert_eq!(shown.tab_of(42), Some(1));
        assert_eq!(shown.tab_of(7), None);
    }

    #[test]
    fn different_news_is_never_held_back() {
        let mut shown = Shown::default();
        let now = Instant::now();
        assert_eq!(shown.claim(1, News::Waiting, now), Some(0));
        shown.shown(1, 42);
        let soon = now + Duration::from_secs(4);
        assert_eq!(shown.claim(1, News::Finished, soon), Some(42));
        assert_eq!(shown.claim(1, News::Waiting, soon), Some(42));
        assert_eq!(shown.claim(1, News::Waiting, soon), None);
    }

    #[test]
    fn asking_again_right_after_you_answered_notifies() {
        let mut shown = Shown::default();
        let now = Instant::now();
        assert_eq!(shown.claim(1, News::Waiting, now), Some(0));
        shown.shown(1, 42);
        // Another tab waiting at the same moment is its own news.
        assert_eq!(shown.claim(2, News::Waiting, now), Some(0));
        // You go to the tab, answer, and leave; it asks the next question.
        shown.seen(1);
        let soon = now + Duration::from_secs(4);
        assert_eq!(shown.claim(1, News::Waiting, soon), Some(42));
        // Asked again while you were still away, it is a repeat.
        let sooner = soon + Duration::from_secs(1);
        assert_eq!(shown.claim(1, News::Waiting, sooner), None);
        // Looking at a tab that never notified changes nothing.
        shown.seen(3);
        assert_eq!(shown.claim(3, News::Waiting, sooner), Some(0));
    }

    #[test]
    fn ids_the_server_let_go_are_forgotten() {
        let mut shown = Shown::default();
        let now = Instant::now();
        shown.claim(1, News::Finished, now);
        shown.claim(2, News::Finished, now);
        // Not answered yet: no click can match it.
        assert_eq!(shown.tab_of(0), None);
        shown.shown(1, 42);
        shown.shown(2, 43);
        shown.closed(42);
        assert_eq!(shown.tab_of(42), None);
        assert_eq!(shown.claim(1, News::Waiting, now), Some(0));
        assert_eq!(shown.tab_of(43), Some(2));
        shown.forget();
        assert_eq!(shown.tab_of(43), None);
        assert_eq!(shown.claim(2, News::Waiting, now), Some(0));
    }

    #[test]
    fn only_the_tab_in_front_of_you_stays_quiet() {
        assert!(!wanted(true, 1, Some(1), true));
        assert!(wanted(true, 1, Some(1), false));
        assert!(wanted(true, 2, Some(1), true));
        assert!(!wanted(false, 2, Some(1), false));
    }

    #[test]
    fn the_text_names_the_program() {
        assert_eq!(News::Finished.text("claude"), "claude finished");
        assert_eq!(News::Waiting.text("opencode"), "opencode is waiting on you");
    }

    #[test]
    fn a_reminder_says_how_long_and_what_is_asked() {
        let twenty = Duration::from_secs(20 * 60);
        assert_eq!(
            still_waiting("claude", twenty, Some("Run git push --force")),
            "claude has waited 20 min: Run git push --force"
        );
        assert_eq!(
            still_waiting("codex", twenty, None),
            "codex has waited 20 min"
        );
    }

    #[test]
    fn a_reminder_after_the_first_notification_is_never_held_back() {
        let mut shown = Shown::default();
        let now = Instant::now();
        assert_eq!(shown.claim(1, News::Waiting, now), Some(0));
        shown.shown(1, 42);
        // It replaces the one that said the tab waits.
        let soon = now + Duration::from_secs(1);
        assert_eq!(shown.claim(1, News::StillWaiting, soon), Some(42));
        assert_eq!(shown.claim(1, News::StillWaiting, soon), None);
    }

    #[test]
    fn the_still_running_text_counts_tabs() {
        let key = Some("ctrl+shift+q");
        assert!(still_running(1, true, key).starts_with("1 tab keeps going"));
        assert!(still_running(3, true, key).starts_with("3 tabs keep going"));
    }

    #[test]
    fn the_still_running_text_says_how_to_quit_without_a_tray() {
        let key = Some("ctrl+shift+q");
        assert!(still_running(2, true, key).ends_with(&format!("or quit from the {TRAY}")));
        assert!(still_running(2, false, key).ends_with("ctrl+shift+q to quit"));
        // keys.json took the key away: the sidebar's button is left.
        assert!(still_running(2, false, None).ends_with("quit from its sidebar"));
    }

    #[test]
    fn the_tray_is_the_menu_bar_on_macos() {
        assert_eq!(tray_words(System::Linux), ("tray", "No tray here"));
        assert_eq!(tray_words(System::Windows), ("tray", "No tray here"));
        assert_eq!(tray_words(System::Mac), ("menu bar", "No menu bar icon"));
    }
}
