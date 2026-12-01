//! Desktop notifications, through the freedesktop notification server on the
//! session bus: https://specifications.freedesktop.org/notification-spec/

use std::collections::HashMap;

use futures_lite::stream::{Or, or};
use gpui_kit::{App, AsyncApp};
use zbus::message::Type;
use zbus::zvariant::Value;
use zbus::{Connection, MatchRule, Message, MessageStream};

use crate::platform::Heard;

const SERVER: &str = "org.freedesktop.Notifications";
const PATH: &str = "/org/freedesktop/Notifications";
// The action a click on the notification itself sends.
const DEFAULT: &str = "default";
// The "Quit Kennel" button's action.
const QUIT: &str = "quit";

pub type Bus = Connection;

// The server learns who kennel is from each notification's desktop-entry
// hint, so there is nothing to say up front.
pub fn identify(_: &App) {}

// The bus needs nothing from the app; macOS and Windows show notifications
// through it.
pub async fn connect(_: &AsyncApp) -> zbus::Result<Bus> {
    Connection::session().await
}

// Shows a notification, or replaces the one with id `replaces`, and returns
// its id.
pub async fn show(bus: &Bus, replaces: u32, title: &str, body: &str) -> zbus::Result<u32> {
    notify(bus, replaces, title, body, vec![DEFAULT, "Open"]).await
}

// The same, with a "Quit Kennel" button, for the note that says kennel is
// still running with its window closed. Servers without actions leave it
// out; GNOME and KDE show a button, dunst and mako list it in their action
// menu.
pub async fn show_with_quit(
    bus: &Bus,
    replaces: u32,
    title: &str,
    body: &str,
) -> zbus::Result<u32> {
    let actions = vec![DEFAULT, "Open", QUIT, "Quit Kennel"];
    notify(bus, replaces, title, body, actions).await
}

async fn notify(
    bus: &Bus,
    replaces: u32,
    title: &str,
    body: &str,
    actions: Vec<&str>,
) -> zbus::Result<u32> {
    // Lets the server show kennel's name and icon from kennel.desktop.
    let hints = HashMap::from([("desktop-entry", Value::from("kennel"))]);
    let reply = bus
        .call_method(
            Some(SERVER),
            PATH,
            Some(SERVER),
            "Notify",
            &(
                "Kennel", replaces, "kennel", title, body, actions, hints, -1i32,
            ),
        )
        .await?;
    reply.body().deserialize()
}

// Takes a notification off the screen, once what it said is no longer true.
pub async fn close(bus: &Bus, id: u32) -> zbus::Result<()> {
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

// Every signal from the notification server, about any app's notifications,
// and its comings and goings on the bus; heard picks out what matters.
pub async fn signals(bus: &Bus) -> zbus::Result<Or<MessageStream, MessageStream>> {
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
            match action.as_str() {
                DEFAULT => Some(Heard::Clicked(id)),
                QUIT => Some(Heard::Quit(id)),
                _ => None,
            }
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
        let quit = signal("ActionInvoked", &(7, QUIT.into()));
        assert_eq!(heard(&quit), Some(Heard::Quit(7)));
        let closed = Message::signal(PATH, SERVER, "NotificationClosed")
            .unwrap()
            .build(&(6u32, 2u32))
            .unwrap();
        assert_eq!(heard(&closed), Some(Heard::Closed(6)));
    }
}
