use std::collections::HashMap;
use std::time::{Duration, Instant};

use kennel::provider::Provider;
use zbus::message::Type;
use zbus::zvariant::Value;
use zbus::{Connection, MatchRule, Message, MessageStream};

// Desktop notifications, through the freedesktop notification server on the
// session bus: https://specifications.freedesktop.org/notification-spec/
const SERVER: &str = "org.freedesktop.Notifications";
const PATH: &str = "/org/freedesktop/Notifications";
// The action a click on the notification itself sends.
const DEFAULT: &str = "default";
// A tab that keeps flipping between working and idle gets one notification in
// this long, not one per flip.
const GAP: Duration = Duration::from_secs(5);

// What a tab's agent did that is worth telling you about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum News {
    Finished,
    Waiting,
}

impl News {
    pub fn text(self, provider: Provider) -> String {
        let who = provider.label();
        match self {
            News::Finished => format!("{who} finished"),
            News::Waiting => format!("{who} is waiting on you"),
        }
    }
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
    tabs: HashMap<u64, (u32, Instant)>,
}

impl Shown {
    // Whether the tab may notify now, and if so the notification to replace
    // (0 for none). Saying yes starts the gap, before the server answers, so
    // a quick second event cannot slip in.
    pub fn claim(&mut self, tab: u64, now: Instant) -> Option<u32> {
        let id = match self.tabs.get(&tab) {
            Some(&(_, at)) if now.duration_since(at) < GAP => return None,
            Some(&(id, _)) => id,
            None => 0,
        };
        self.tabs.insert(tab, (id, now));
        Some(id)
    }

    // The server's id for the tab's notification, once it answers.
    pub fn shown(&mut self, tab: u64, id: u32) {
        if let Some(entry) = self.tabs.get_mut(&tab) {
            entry.0 = id;
        }
    }

    pub fn tab_of(&self, id: u32) -> Option<u64> {
        self.tabs
            .iter()
            .find(|(_, (shown, _))| *shown == id)
            .map(|(tab, _)| *tab)
    }
}

pub async fn connect() -> zbus::Result<Connection> {
    Connection::session().await
}

// Shows a notification, or replaces the one with id `replaces`, and returns
// its id.
pub async fn show(bus: &Connection, replaces: u32, title: &str, body: &str) -> zbus::Result<u32> {
    // Lets the server show kennel's name and icon from kennel.desktop.
    let hints = HashMap::from([("desktop-entry", Value::from("kennel"))]);
    let reply = bus
        .call_method(
            Some(SERVER),
            PATH,
            Some(SERVER),
            "Notify",
            &(
                "kennel",
                replaces,
                "kennel",
                title,
                body,
                vec![DEFAULT, "open"],
                hints,
                -1i32,
            ),
        )
        .await?;
    reply.body().deserialize()
}

// Every action invoked on any notification; clicked picks out ours.
pub async fn actions(bus: &Connection) -> zbus::Result<MessageStream> {
    let rule = MatchRule::builder()
        .msg_type(Type::Signal)
        .interface(SERVER)?
        .member("ActionInvoked")?
        .path(PATH)?
        .build();
    MessageStream::for_match_rule(rule, bus, None).await
}

// The id of the notification that was clicked, if the signal says so.
pub fn clicked(signal: &Message) -> Option<u32> {
    let (id, action): (u32, String) = signal.body().deserialize().ok()?;
    (action == DEFAULT).then_some(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_flapping_tab_notifies_once_per_gap_and_replaces_its_last() {
        let mut shown = Shown::default();
        let now = Instant::now();
        assert_eq!(shown.claim(1, now), Some(0));
        assert_eq!(shown.claim(1, now + Duration::from_secs(1)), None);
        shown.shown(1, 42);
        assert_eq!(shown.claim(2, now), Some(0));
        assert_eq!(shown.claim(1, now + GAP), Some(42));
        assert_eq!(shown.tab_of(42), Some(1));
        assert_eq!(shown.tab_of(7), None);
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
        assert_eq!(News::Finished.text(Provider::Claude), "claude finished");
        assert_eq!(
            News::Waiting.text(Provider::Codex),
            "codex is waiting on you"
        );
    }
}
