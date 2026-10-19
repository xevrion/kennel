//! Desktop notifications through gpui's own: UNUserNotificationCenter on
//! macOS, toasts on Windows. macos/notify.rs and windows/notify.rs both use
//! this; it builds on Linux too so the tests run there, though Linux talks to
//! its notification server itself (linux/notify.rs).
//!
//! gpui names a notification by a tag where the freedesktop server hands out
//! ids, so kennel's ids become tags that carry the process id as well
//! ("kennel-4242-7"). A tab's next notification reuses its id
//! (notify::Shown), so the same tag replaces it on screen, and a click comes
//! back as that id. Ids are never handed out twice within a run, so a click
//! on an old notification cannot land on a newer one. The notification
//! center keeps notifications from earlier runs, whose ids meant other tabs:
//! a click on one of those lands on no tab (macOS only activates kennel for
//! it), and a new run's notifications never replace them.
//!
//! gpui shows and dismisses notifications only through the App on the main
//! thread, while `close` runs on a background thread too. So `connect` starts
//! a task on the main thread that does what the `Bus` asks, and `Bus` is a
//! handle to it that any thread can hold. gpui does not say when a
//! notification goes away, so nothing is ever heard as closed: an id stays
//! matched to its tab until the tab notifies again.

use std::cell::RefCell;
use std::collections::HashSet;
use std::io;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use async_channel::{Receiver, Sender};
use futures_lite::stream::{Boxed, StreamExt};
use gpui_kit::{
    App, AsyncApp, SharedString, SystemNotification, SystemNotificationAction,
    SystemNotificationResponse,
};

use crate::platform::Heard;

// Who kennel is to the system. On Windows it is the AppUserModelID toasts
// are shown under, which the Start menu shortcut has to carry as well for
// them to show kennel's name and icon; the same id as the macOS bundle and
// the Linux AppStream metadata.
pub const APP_ID: &str = "io.github.xevrion.kennel";

const PREFIX: &str = "kennel-";
// The "quit kennel" button's action.
const QUIT: &str = "quit";

// Whether `connect` has run. gpui takes one handler for clicks, and each
// call would add another quit hook and task, so it runs once per process.
static CONNECTED: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Debug)]
pub struct Bus {
    requests: Sender<Request>,
    heard: Receiver<Signal>,
    // The last id handed out.
    ids: Arc<AtomicU32>,
}

// A click on a notification or one of its buttons, as gpui reports it.
pub type Signal = SystemNotificationResponse;

#[derive(Debug)]
enum Request {
    Show(u32, SystemNotification),
    Close(u32),
}

// Tells the system who kennel is, before any window opens: on Windows the
// taskbar groups kennel's windows under this id too.
pub fn identify(cx: &App) {
    cx.set_app_identity(APP_ID, "kennel");
}

pub async fn connect(cx: &AsyncApp) -> io::Result<Bus> {
    if CONNECTED.swap(true, Ordering::Relaxed) {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "kennel already listens for notification clicks",
        ));
    }
    let (requests, asked) = async_channel::unbounded();
    let (clicks, heard) = async_channel::unbounded();
    // Notes with the quit button still up, which is to say the one that
    // says kennel is still running.
    let quit_notes = Rc::new(RefCell::new(HashSet::new()));
    let notes = quit_notes.clone();
    cx.update(|cx| {
        cx.on_system_notification_response(move |response, _| {
            let _ = clicks.try_send(response);
        });
        // Left up, "kennel is still running" would outlive kennel. The
        // workspace closes it on the way out, but through `close`, which
        // the task below would only get to once kennel is gone.
        cx.on_app_quit(move |cx| {
            for id in notes.borrow_mut().drain() {
                cx.dismiss_system_notification(&tag(id));
            }
            async {}
        })
        .detach();
    });
    cx.spawn(async move |cx| {
        while let Ok(request) = asked.recv().await {
            cx.update(|cx| match request {
                Request::Show(id, note) => {
                    if note.actions.is_empty() {
                        quit_notes.borrow_mut().remove(&id);
                    } else {
                        quit_notes.borrow_mut().insert(id);
                    }
                    cx.show_system_notification(note);
                }
                Request::Close(id) => {
                    quit_notes.borrow_mut().remove(&id);
                    cx.dismiss_system_notification(&tag(id));
                }
            });
        }
    })
    .detach();
    Ok(Bus {
        requests,
        heard,
        ids: Arc::new(AtomicU32::new(0)),
    })
}

// Shows a notification, or replaces the one with id `replaces`, and returns
// its id.
pub async fn show(bus: &Bus, replaces: u32, title: &str, body: &str) -> io::Result<u32> {
    bus.post(replaces, title, body, false)
}

// The same, with a "quit kennel" button, for the note that says kennel is
// still running with its window closed. macOS shows it when you point at the
// notification, Windows below its text.
pub async fn show_with_quit(bus: &Bus, replaces: u32, title: &str, body: &str) -> io::Result<u32> {
    bus.post(replaces, title, body, true)
}

// Takes a notification off the screen, and out of the notification center,
// once what it said is no longer true.
pub async fn close(bus: &Bus, id: u32) -> io::Result<()> {
    bus.ask(Request::Close(id))
}

// Every click on one of kennel's notifications, for as long as it runs.
pub async fn signals(bus: &Bus) -> io::Result<Boxed<io::Result<Signal>>> {
    Ok(bus.heard.clone().map(Ok).boxed())
}

pub fn heard(signal: &Signal) -> Option<Heard> {
    let id = id_of(&signal.tag)?;
    match signal.action_id.as_ref().map(|action| action.as_ref()) {
        None => Some(Heard::Clicked(id)),
        Some(QUIT) => Some(Heard::Quit(id)),
        Some(_) => None,
    }
}

impl Bus {
    fn post(&self, replaces: u32, title: &str, body: &str, quit: bool) -> io::Result<u32> {
        let id = match replaces {
            0 => self.ids.fetch_add(1, Ordering::Relaxed) + 1,
            id => id,
        };
        self.ask(Request::Show(id, note(id, title, body, quit)))?;
        Ok(id)
    }

    fn ask(&self, request: Request) -> io::Result<()> {
        self.requests.try_send(request).map_err(|_| {
            io::Error::new(
                io::ErrorKind::BrokenPipe,
                "kennel stopped showing notifications",
            )
        })
    }
}

fn note(id: u32, title: &str, body: &str, quit: bool) -> SystemNotification {
    let mut actions = Vec::new();
    if quit {
        actions.push(SystemNotificationAction {
            id: QUIT.into(),
            label: "Quit kennel".into(),
        });
    }
    SystemNotification {
        tag: tag(id).into(),
        title: SharedString::from(title.to_string()),
        body: SharedString::from(body.to_string()),
        actions,
    }
}

fn tag(id: u32) -> String {
    format!("{}{id}", run_prefix())
}

// Only this run's tags: an earlier run's ids meant other tabs. 0 is
// notify.rs's "no notification", so no tag stands for it.
fn id_of(tag: &str) -> Option<u32> {
    tag.strip_prefix(run_prefix().as_str())?
        .parse()
        .ok()
        .filter(|&id| id != 0)
}

fn run_prefix() -> String {
    format!("{PREFIX}{}-", std::process::id())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bus() -> (Bus, Receiver<Request>) {
        let (requests, asked) = async_channel::unbounded();
        let (_, heard) = async_channel::unbounded();
        let ids = Arc::new(AtomicU32::new(0));
        (
            Bus {
                requests,
                heard,
                ids,
            },
            asked,
        )
    }

    fn click(tag: &str, action: Option<&str>) -> Signal {
        SystemNotificationResponse {
            tag: tag.to_string().into(),
            action_id: action.map(|action| action.to_string().into()),
        }
    }

    #[test]
    fn ids_become_tags_and_come_back() {
        let pid = std::process::id();
        assert_eq!(tag(7), format!("kennel-{pid}-7"));
        assert_eq!(id_of(&tag(7)), Some(7));
        assert_eq!(id_of(&format!("kennel-{pid}-0")), None);
        assert_eq!(id_of(&format!("kennel-{pid}-x")), None);
        assert_eq!(id_of(&format!("other-{pid}-7")), None);
        // A tag without the process id, or another process's, is not ours.
        assert_eq!(id_of("kennel-7"), None);
        assert_eq!(id_of(&format!("kennel-{}-7", pid.wrapping_add(1))), None);
    }

    #[test]
    fn a_click_on_the_body_or_the_quit_button_is_heard() {
        assert_eq!(heard(&click(&tag(3), None)), Some(Heard::Clicked(3)));
        assert_eq!(heard(&click(&tag(3), Some(QUIT))), Some(Heard::Quit(3)));
        assert_eq!(heard(&click(&tag(3), Some("reply"))), None);
        assert_eq!(heard(&click("something-else", None)), None);
    }

    #[test]
    fn a_click_on_an_earlier_runs_notification_is_not_heard() {
        let earlier = format!("kennel-{}-3", std::process::id().wrapping_add(1));
        assert_eq!(heard(&click(&earlier, None)), None);
        assert_eq!(heard(&click(&earlier, Some(QUIT))), None);
    }

    #[test]
    fn a_new_notification_gets_a_new_id_and_a_replacement_keeps_its_own() {
        let (bus, asked) = bus();
        assert_eq!(bus.post(0, "api", "claude finished", false).unwrap(), 1);
        assert_eq!(bus.post(0, "docs", "codex finished", false).unwrap(), 2);
        // A clone hands out from the same count, as the workspace's copies do.
        assert_eq!(
            bus.clone()
                .post(1, "api", "claude is waiting on you", false)
                .unwrap(),
            1
        );
        let tags: Vec<String> = std::iter::from_fn(|| asked.try_recv().ok())
            .map(|request| match request {
                Request::Show(id, note) => {
                    assert_eq!(note.tag.as_ref(), tag(id));
                    note.tag.to_string()
                }
                Request::Close(_) => unreachable!(),
            })
            .collect();
        assert_eq!(tags, [tag(1), tag(2), tag(1)]);
        assert_eq!(bus.post(0, "web", "claude finished", false).unwrap(), 3);
    }

    #[test]
    fn only_the_still_running_note_has_the_quit_button() {
        let plain = note(4, "api", "claude finished", false);
        assert!(plain.actions.is_empty());
        assert_eq!(
            (plain.title.as_ref(), plain.body.as_ref()),
            ("api", "claude finished")
        );
        let quit = note(5, "kennel is still running", "2 tabs keep going", true);
        assert_eq!(quit.actions.len(), 1);
        assert_eq!(quit.actions[0].id.as_ref(), QUIT);
        assert_eq!(quit.actions[0].label.as_ref(), "Quit kennel");
        // What the button sends back is what heard reads as quit.
        let pressed = click(&quit.tag, Some(&quit.actions[0].id));
        assert_eq!(heard(&pressed), Some(Heard::Quit(5)));
    }

    #[test]
    fn a_bus_whose_task_is_gone_says_so() {
        let (bus, asked) = bus();
        drop(asked);
        assert!(bus.post(0, "api", "claude finished", false).is_err());
        assert!(bus.ask(Request::Close(1)).is_err());
    }
}
