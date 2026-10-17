use std::collections::HashMap;
use std::time::{Duration, Instant};

use futures_lite::stream::{Or, or};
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

// Said once when the window closes and its tabs keep running, so kennel never
// goes on out of sight without a word.
pub const STILL_RUNNING: &str = "kennel is still running";

pub fn still_running(tabs: usize) -> String {
    let tabs = match tabs {
        1 => "1 tab keeps".to_string(),
        n => format!("{n} tabs keep"),
    };
    format!("{tabs} going. click here or open kennel again to see them")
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
// not answered, or once it is gone), when it was sent and what it said.
struct Last {
    id: u32,
    at: Instant,
    news: News,
}

impl Shown {
    // Whether the tab may notify now, and if so the notification to replace
    // (0 for none). Only the same news is held back for the gap: "finished"
    // right after "waiting on you" is new, and must not be lost. Saying yes
    // starts the gap, before the server answers, so a quick second event
    // cannot slip in.
    pub fn claim(&mut self, tab: u64, news: News, now: Instant) -> Option<u32> {
        let id = match self.tabs.get(&tab) {
            Some(last) if last.news == news && now.duration_since(last.at) < GAP => return None,
            Some(last) => last.id,
            None => 0,
        };
        self.tabs.insert(tab, Last { id, at: now, news });
        Some(id)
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

// Takes a notification off the screen, once what it said is no longer true.
pub async fn close(bus: &Connection, id: u32) -> zbus::Result<()> {
    bus.call_method(
        Some(SERVER),
        PATH,
        Some(SERVER),
        "CloseNotification",
        &(id,),
    )
    .await?;
    Ok(())
}

// What the notification server tells kennel.
#[derive(Debug, PartialEq, Eq)]
pub enum Heard {
    Clicked(u32),
    Closed(u32),
    // The server stopped or started, so the ids kennel holds mean nothing.
    Restarted,
}

// Every signal from the notification server, about any app's notifications,
// and its comings and goings on the bus; heard picks out what matters.
pub async fn signals(bus: &Connection) -> zbus::Result<Or<MessageStream, MessageStream>> {
    let server = MatchRule::builder()
        .msg_type(Type::Signal)
        .interface(SERVER)?
        .path(PATH)?
        .build();
    let owner = MatchRule::builder()
        .msg_type(Type::Signal)
        .sender("org.freedesktop.DBus")?
        .interface("org.freedesktop.DBus")?
        .member("NameOwnerChanged")?
        .arg(0, SERVER)?
        .build();
    let server = MessageStream::for_match_rule(server, bus, None).await?;
    let owner = MessageStream::for_match_rule(owner, bus, None).await?;
    Ok(or(server, owner))
}

pub fn heard(signal: &Message) -> Option<Heard> {
    let header = signal.header();
    let body = signal.body();
    match header.member()?.as_str() {
        "ActionInvoked" => {
            let (id, action): (u32, String) = body.deserialize().ok()?;
            (action == DEFAULT).then_some(Heard::Clicked(id))
        }
        "NotificationClosed" => {
            let (id, _reason): (u32, u32) = body.deserialize().ok()?;
            Some(Heard::Closed(id))
        }
        "NameOwnerChanged" => Some(Heard::Restarted),
        _ => None,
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
    fn the_server_signals_are_read() {
        let signal = |member: &str, body: &(u32, String)| {
            Message::signal(PATH, SERVER, member)
                .unwrap()
                .build(body)
                .unwrap()
        };
        let click = signal("ActionInvoked", &(5, DEFAULT.into()));
        assert_eq!(heard(&click), Some(Heard::Clicked(5)));
        let other = signal("ActionInvoked", &(5, "reply".into()));
        assert_eq!(heard(&other), None);
        let closed = Message::signal(PATH, SERVER, "NotificationClosed")
            .unwrap()
            .build(&(6u32, 2u32))
            .unwrap();
        assert_eq!(heard(&closed), Some(Heard::Closed(6)));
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

    #[test]
    fn the_still_running_text_counts_tabs() {
        assert!(still_running(1).starts_with("1 tab keeps going"));
        assert!(still_running(3).starts_with("3 tabs keep going"));
    }
}
