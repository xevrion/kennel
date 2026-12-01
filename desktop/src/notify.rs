use std::collections::HashMap;
use std::time::{Duration, Instant};

// Desktop notifications: what is said and when. Reaching the system's
// notifications is platform::notify's.
pub use crate::platform::notify::{
    Bus, close, connect, heard, identify, show, show_with_quit, signals,
};
pub use crate::platform::{Chime, Heard};
use crate::platform::{SYSTEM, System};
use kennel::state::TabSpec;

// A tab that keeps flipping between working and idle gets one notification in
// this long, not one per flip.
const GAP: Duration = Duration::from_secs(5);
// Several tabs finishing in the same moment play one sound, not a burst.
const CHIME_GAP: Duration = Duration::from_secs(2);

// What a tab's agent did that is worth telling you about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum News {
    Finished,
    Waiting,
    // Its turn ended on an error, which waits on you to try again.
    Failed,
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

// What runs in the tab, as notifications and toasts name it: "Claude",
// "OpenCode", or an agent's name as you wrote it.
pub fn who(spec: &TabSpec) -> &str {
    match spec.agent.as_deref() {
        Some(agent) => kennel::agents::brand(agent).map_or(agent, |brand| brand.short),
        None => spec.provider.name(),
    }
}

impl News {
    // `who` is what runs in the tab, from `who`.
    pub fn text(self, who: &str) -> String {
        match self {
            News::Finished => format!("{who} finished"),
            News::Waiting => format!("{who} is waiting on you"),
            News::Failed => format!("{who} stopped on an error"),
            News::Braked => format!("{who} stopped by its brake"),
            News::StillWaiting => format!("{who} is still waiting on you"),
            News::Runaway => format!("{who} passed its memory or CPU warning"),
            News::Printed => format!("{who} printed what you watched for"),
        }
    }

    // Which sound the sound setting plays for it: one for a turn over, one
    // for a wait on you, its reminder and an error. The brake, runaway and
    // watch notices say so in words.
    fn chime(self) -> Option<Chime> {
        match self {
            News::Finished => Some(Chime::Done),
            News::Waiting | News::StillWaiting | News::Failed => Some(Chime::NeedsYou),
            News::Braked | News::Runaway | News::Printed => None,
        }
    }
}

// What decides whether a piece of news about a tab is said, and how.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Moment {
    // The notify setting, and whether kennel reaches the system's
    // notifications at all.
    pub notify: bool,
    // The sound setting.
    pub sound: bool,
    // The tab is the open one.
    pub active: bool,
    // The tab is drawn on screen: the open one, or in another pane.
    pub in_sight: bool,
    // kennel's window has focus.
    pub focused: bool,
    pub snoozed: bool,
}

// What one piece of news does: a notification, one of the system's sounds,
// both, or neither.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Say {
    pub notify: bool,
    pub chime: Option<Chime>,
}

impl Say {
    pub fn any(self) -> bool {
        self.notify || self.chime.is_some()
    }
}

// A notification goes for a tab you are not looking at (the open one while
// the window has focus), but not for a finish you saw happen in a pane on screen. A snoozed tab
// keeps quiet but for its brake, its runaway warning and a watch you set.
// The sound is stricter: only for a finish, a wait or an error, never for a
// snoozed tab. A finish rings only where you didn't see it happen, as its
// dot shows (Kennel::set_activity_as); a wait or an error rings unless it
// is the open tab while kennel has focus, since one in another pane still
// needs your keys.
pub fn say(news: News, at: Moment) -> Say {
    let loud = !at.snoozed || matches!(news, News::Braked | News::Runaway | News::Printed);
    let looking = at.focused && at.in_sight;
    let seen_finishing = looking && news == News::Finished;
    let chime = news.chime().filter(|chime| {
        at.sound
            && !at.snoozed
            && match chime {
                Chime::Done => !looking,
                Chime::NeedsYou => !(at.focused && at.active),
            }
    });
    Say {
        notify: at.notify && !(at.focused && at.active) && !seen_finishing && loud,
        chime,
    }
}

// Holds the sound back for CHIME_GAP after it last played, whichever tab
// it was for. Shown::claim has already held back a repeat of one tab's news.
#[derive(Default)]
pub struct Chimes {
    last: Option<Instant>,
}

impl Chimes {
    // Whether the sound plays now; saying yes starts the gap.
    pub fn ring(&mut self, now: Instant) -> bool {
        if self
            .last
            .is_some_and(|last| now.saturating_duration_since(last) < CHIME_GAP)
        {
            return false;
        }
        self.last = Some(now);
        true
    }
}

// "Claude printed “tests passed”", for a watched tab's notification and
// toast, with long text cut.
pub fn printed(who: &str, text: &str) -> String {
    format!("{who} printed “{}”", kennel::text::fit(text, 60))
}

// The reminder: "Claude has waited 20 minutes: Run git push --force", with what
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
pub const STILL_RUNNING: &str = "Kennel is still running";

// What the tray is called where kennel runs, for "quit from the tray", and
// how to say kennel has no icon there. macOS keeps it in the menu bar, which
// is always there even when kennel's icon is not.
pub const TRAY: &str = tray_words(SYSTEM).0;
pub const NO_TRAY: &str = tray_words(SYSTEM).1;

// The settings row that turns it on, named the same way.
pub const TRAY_SETTING: &str = tray_setting(SYSTEM);

const fn tray_setting(system: System) -> &'static str {
    match system {
        System::Mac => "Show Kennel in the menu bar",
        System::Linux | System::Windows => "Show Kennel in the tray",
    }
}

const fn tray_words(system: System) -> (&'static str, &'static str) {
    match system {
        System::Mac => ("menu bar", "No menu bar icon"),
        System::Linux | System::Windows => ("tray", "No tray here"),
    }
}

// It also says how to quit for good: from the tray when a panel shows
// kennel's icon, else with `quit_key` once the window is back, or its
// sidebar's button when keys.json took the key away. The note's own "Quit
// Kennel" button does it too, where the server shows buttons.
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
    format!("{tabs} going. Click here or open Kennel again to see them, {quit}.")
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

    // Kennel in front on another tab, with notifications and sound on.
    const ELSEWHERE: Moment = Moment {
        notify: true,
        sound: true,
        active: false,
        in_sight: false,
        focused: true,
        snoozed: false,
    };
    const fn both(chime: Chime) -> Say {
        Say {
            notify: true,
            chime: Some(chime),
        }
    }
    const fn only(chime: Chime) -> Say {
        Say {
            notify: false,
            chime: Some(chime),
        }
    }
    const WORDS: Say = Say {
        notify: true,
        chime: None,
    };
    const NOTHING: Say = Say {
        notify: false,
        chime: None,
    };
    use Chime::{Done, NeedsYou};

    #[test]
    fn a_finish_or_a_wait_in_another_tab_plays_its_sound_with_its_notification() {
        assert_eq!(say(News::Finished, ELSEWHERE), both(Done));
        assert_eq!(say(News::Waiting, ELSEWHERE), both(NeedsYou));
        assert_eq!(say(News::StillWaiting, ELSEWHERE), both(NeedsYou));
        assert_eq!(say(News::Failed, ELSEWHERE), both(NeedsYou));
        // With the sound off only the words go.
        let quiet = Moment {
            sound: false,
            ..ELSEWHERE
        };
        assert_eq!(say(News::Finished, quiet), WORDS);
        assert_eq!(say(News::Failed, quiet), WORDS);
    }

    #[test]
    fn the_sound_plays_with_notifications_off() {
        let off = Moment {
            notify: false,
            ..ELSEWHERE
        };
        assert_eq!(say(News::Waiting, off), only(NeedsYou));
        assert_eq!(say(News::Finished, off), only(Done));
        let neither = Moment {
            sound: false,
            ..off
        };
        assert!(!say(News::Finished, neither).any());
    }

    #[test]
    fn the_tab_in_front_of_you_plays_no_sound() {
        let open = Moment {
            active: true,
            in_sight: true,
            ..ELSEWHERE
        };
        for news in [News::Waiting, News::Finished, News::Failed] {
            assert_eq!(say(news, open), NOTHING, "{news:?}");
        }
        // In another pane on screen: a wait or an error still needs your
        // keys, so it notifies and rings; a finish you saw happen says
        // nothing.
        let beside = Moment {
            in_sight: true,
            ..ELSEWHERE
        };
        assert_eq!(say(News::Waiting, beside), both(NeedsYou));
        assert_eq!(say(News::Failed, beside), both(NeedsYou));
        assert_eq!(say(News::Finished, beside), NOTHING);
        // On screen but with kennel behind, or in a pane hidden by zoom, a
        // finish is news.
        let unfocused = Moment {
            focused: false,
            ..beside
        };
        assert_eq!(say(News::Finished, unfocused), both(Done));
        assert_eq!(say(News::Finished, ELSEWHERE), both(Done));
        // With notifications off as well, nothing at all.
        let off = Moment {
            notify: false,
            ..open
        };
        assert_eq!(say(News::Waiting, off), NOTHING);
        // The same tab with kennel behind another app says both.
        let behind = Moment {
            focused: false,
            ..open
        };
        assert_eq!(say(News::Waiting, behind), both(NeedsYou));
        assert_eq!(say(News::Finished, behind), both(Done));
    }

    #[test]
    fn a_snoozed_tab_plays_no_sound_but_still_brakes() {
        let snoozed = Moment {
            snoozed: true,
            ..ELSEWHERE
        };
        assert_eq!(say(News::Finished, snoozed), NOTHING);
        assert_eq!(say(News::Waiting, snoozed), NOTHING);
        assert_eq!(say(News::StillWaiting, snoozed), NOTHING);
        assert_eq!(say(News::Failed, snoozed), NOTHING);
        assert_eq!(say(News::Braked, snoozed), WORDS);
        assert_eq!(say(News::Runaway, snoozed), WORDS);
        assert_eq!(say(News::Printed, snoozed), WORDS);
    }

    #[test]
    fn the_brake_runaway_and_watch_notices_never_chime() {
        for news in [News::Braked, News::Runaway, News::Printed] {
            assert_eq!(say(news, ELSEWHERE), WORDS);
            let off = Moment {
                notify: false,
                ..ELSEWHERE
            };
            assert_eq!(say(news, off), NOTHING);
        }
    }

    #[test]
    fn tabs_finishing_together_play_one_sound() {
        let mut chimes = Chimes::default();
        let now = Instant::now();
        let at = |ms| now + Duration::from_millis(ms);
        assert!(chimes.ring(at(0)));
        assert!(!chimes.ring(at(10)));
        assert!(!chimes.ring(at(1_999)));
        assert!(chimes.ring(at(2_000)));
        assert!(!chimes.ring(at(2_500)));
        // A clock that steps back never stops it for good.
        assert!(!chimes.ring(at(1_000)));
        assert!(chimes.ring(at(5_000)));
    }

    #[test]
    fn the_text_names_the_program() {
        assert_eq!(News::Finished.text("Claude"), "Claude finished");
        assert_eq!(News::Waiting.text("OpenCode"), "OpenCode is waiting on you");
        assert_eq!(News::Failed.text("Codex"), "Codex stopped on an error");
    }

    #[test]
    fn notifications_name_what_runs_in_the_tab_as_its_vendor_writes_it() {
        let spec = |json: &str| serde_json::from_str::<TabSpec>(json).unwrap();
        let claude = spec(r#"{"cwd": "/", "provider": "claude"}"#);
        assert_eq!(News::Finished.text(who(&claude)), "Claude finished");
        // An agent added from a preset keeps the preset's key as its name.
        let preset = spec(r#"{"cwd": "/", "provider": "shell", "agent": "opencode"}"#);
        assert_eq!(
            News::Waiting.text(who(&preset)),
            "OpenCode is waiting on you"
        );
        // A name you gave an agent is shown as you wrote it.
        let own = spec(r#"{"cwd": "/", "provider": "shell", "agent": "my-bot"}"#);
        assert_eq!(printed(who(&own), "done"), "my-bot printed “done”");
        let shell = spec(r#"{"cwd": "/", "provider": "shell"}"#);
        assert_eq!(News::Failed.text(who(&shell)), "Shell stopped on an error");
    }

    #[test]
    fn the_program_is_named_as_its_vendor_writes_it_and_yours_as_you_did() {
        // As tabs.json keeps it: the provider's key and the agent's name.
        let spec = |provider: &str, agent: Option<&str>| -> TabSpec {
            let json = serde_json::json!({"cwd": "/w", "provider": provider, "agent": agent});
            serde_json::from_value(json).unwrap()
        };
        assert_eq!(who(&spec("claude", None)), "Claude");
        assert_eq!(who(&spec("codex", None)), "Codex");
        assert_eq!(who(&spec("shell", Some("opencode"))), "OpenCode");
        assert_eq!(who(&spec("shell", Some("goose"))), "goose");
        assert_eq!(who(&spec("shell", Some("my agent"))), "my agent");
    }

    #[test]
    fn a_reminder_says_how_long_and_what_is_asked() {
        let twenty = Duration::from_secs(20 * 60);
        assert_eq!(
            still_waiting("Claude", twenty, Some("Run git push --force")),
            "Claude has waited 20 minutes: Run git push --force"
        );
        assert_eq!(
            still_waiting("Codex", twenty, None),
            "Codex has waited 20 minutes"
        );
        let hour = Duration::from_secs(65 * 60);
        assert_eq!(
            still_waiting("Codex", hour, None),
            "Codex has waited 1 hour 5 minutes"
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
        let key = Some("Ctrl+Shift+Q");
        assert!(still_running(1, true, key).starts_with("1 tab keeps going"));
        assert!(still_running(3, true, key).starts_with("3 tabs keep going"));
    }

    #[test]
    fn the_still_running_text_says_how_to_quit_without_a_tray() {
        let key = Some("Ctrl+Shift+Q");
        assert!(still_running(2, true, key).ends_with(&format!("or quit from the {TRAY}.")));
        assert!(still_running(2, false, key).ends_with("Ctrl+Shift+Q to quit."));
        // keys.json took the key away: the sidebar's button is left.
        assert!(still_running(2, false, None).ends_with("quit from its sidebar."));
    }

    #[test]
    fn the_tray_is_the_menu_bar_on_macos() {
        assert_eq!(tray_words(System::Linux), ("tray", "No tray here"));
        assert_eq!(tray_words(System::Windows), ("tray", "No tray here"));
        assert_eq!(tray_words(System::Mac), ("menu bar", "No menu bar icon"));
        // The settings row says it the same way, so on a Mac it says menu bar.
        for system in [System::Linux, System::Windows, System::Mac] {
            assert!(tray_setting(system).ends_with(tray_words(system).0));
        }
    }
}
