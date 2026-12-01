use std::time::{Duration, Instant};

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use kennel::paths::{folder_name, tilde};
use kennel::sessions::LIVE;
use kennel::text::{columns, fit};

use super::controls::{
    Kind, Size, button_ring, button_with, key_button_off, key_button_with, ring_shows, tooltip,
    tooltip_delay, tooltip_keyed,
};
use super::forms::{dialog_body, dialog_footer, prose_quiet_keys};
use super::marks::Shape;
use super::style::px;
use super::style::{H_QUOTED, R_SM, S6, S8, S10, S12, Type, TypeExt, W_DIALOG_BUTTON};
use super::theme;
use super::workspace::{Overlay, Workspace};
use crate::app::{Confirm, Kennel, Tab};
use crate::doorbell;
use crate::keys;
use crate::platform;

// How long a question something else asked for (a program in a tab, or
// `kennel-desktop quit`) takes no yes and no move of the focus, counted
// from when it is first drawn and again from every key pressed or click
// while it is up. It takes the keyboard as it comes, so tab then enter typed into a
// shell or another app would otherwise answer it; a program in the focused
// tab sees those keys and can ring right after a tab.
pub const HOLD: Duration = Duration::from_secs(1);

pub struct ConfirmDialog {
    pub kind: Confirm,
    // Enter answers whichever button has focus, and the ring shows which.
    yes_focused: bool,
    // Set for a question kennel didn't open for you: it takes no y key, and
    // no yes or focus move while held.
    hold: Option<Hold>,
    // What closing loses, worked out once since it reads the disk.
    loses: Loss,
    // The quoted task's box, to tell whether part of it is out of sight.
    quoted: ScrollHandle,
    // The frame that draws yes live again once the hold runs out, and when
    // it is due; a click during the hold puts it later.
    wake: Option<(Instant, Task<()>)>,
}

// A question asked from outside is held until it has been on screen for
// HOLD and no key or mouse button has gone down for HOLD. Each is judged
// as it goes down, against the ones before it (early), so the enter or
// click that answers isn't counted against itself.
#[derive(Clone, Copy, Default)]
struct Hold {
    drawn: Option<Instant>,
    last_input: Option<Instant>,
    // Whether the latest key or click came while held. Nothing has come
    // yet at first, and nothing answers without one.
    early: bool,
}

impl Hold {
    fn new() -> Hold {
        Hold {
            early: true,
            ..Hold::default()
        }
    }

    fn held_at(&self, now: Instant) -> bool {
        let within = |at: Instant| now < at + HOLD;
        self.drawn.is_none_or(within) || self.last_input.is_some_and(within)
    }

    // When the hold runs out, with no key or click before then.
    fn until(&self) -> Option<Instant> {
        let drawn = self.drawn?;
        Some(self.last_input.map_or(drawn, |at| at.max(drawn)) + HOLD)
    }
}

#[derive(Clone, Copy)]
enum Loss {
    Nothing,
    Shell,
    // A custom agent keeps its sessions its own way; alt+g can't list them.
    Agent,
    Unsaved,
}

impl Loss {
    // What closing stops and what it leaves. An agent mid-turn (`working`,
    // at work or waiting on you to allow something) loses the turn it is
    // on, which reopening doesn't bring back, so that is said first. A shell has no turn: its words already say that what
    // runs in it stops.
    fn words(self, working: bool) -> String {
        let leaves = match self {
            Loss::Nothing => reopens(),
            Loss::Shell => return "The shell and anything running in it stop.".into(),
            Loss::Agent if working => "Its history stays wherever the agent keeps it.".into(),
            Loss::Agent => "The agent stops. Its history stays wherever it keeps it.".into(),
            // Mid-turn something was sent, but nothing is in a transcript yet.
            Loss::Unsaved if working => {
                "Nothing is saved yet, so there is nothing to reopen.".into()
            }
            Loss::Unsaved => {
                "Nothing was sent in this session yet, so there is nothing to reopen.".into()
            }
        };
        match working {
            true => format!("{STOPS} {leaves}"),
            false => leaves,
        }
    }
}

struct Wording {
    title: String,
    body: String,
    // Text to show whole under the body, as written: a tab's task.
    quoted: Option<String>,
    no: &'static str,
    yes: &'static str,
}

impl ConfirmDialog {
    // Focus starts on the action the user asked for, except where saying yes
    // risks their data.
    pub fn new(kind: Confirm, kennel: &Kennel) -> ConfirmDialog {
        // Closing tabs in one go starts on keeping them when an agent among
        // them is in the middle of something.
        let careful =
            matches!(&kind, Confirm::CloseTabs(ids) if busy_and_running(kennel, ids).0 > 0);
        let yes_focused = !matches!(
            kind,
            Confirm::OpenElsewhere(..)
                | Confirm::WakeElsewhere(_)
                | Confirm::RemoveWorktree { .. }
                | Confirm::ClearCopies
                | Confirm::DeleteSet(_)
                | Confirm::LeaveAccount { .. }
                | Confirm::FollowPlace(_)
                | Confirm::FromTab { .. }
        ) && !careful;
        let loses = match &kind {
            Confirm::Close(id) => match kennel.by_id(*id) {
                Some(tab) if tab.spec.is_shell() => Loss::Shell,
                Some(tab) if tab.spec.agent.is_some() => Loss::Agent,
                Some(tab) if !tab.saved(&kennel.tab_roots(tab)) => Loss::Unsaved,
                _ => Loss::Nothing,
            },
            _ => Loss::Nothing,
        };
        let hold = matches!(kind, Confirm::FromTab { .. }).then(Hold::new);
        ConfirmDialog {
            kind,
            yes_focused,
            hold,
            loses,
            quoted: ScrollHandle::new(),
            wake: None,
        }
    }

    // Asked for from outside the window: focus on no, and held (HOLD).
    pub fn asked(mut self) -> ConfirmDialog {
        self.yes_focused = false;
        self.hold = Some(Hold::new());
        self
    }

    // Asked for by something other than you, in a tab or outside kennel:
    // the y key, which a prompt or a word typed elsewhere can end in,
    // doesn't answer it.
    pub fn is_from_outside(&self) -> bool {
        self.hold.is_some()
    }

    // Whether yes would be refused now: the hold hasn't run out. The yes
    // button is drawn off until it has. This follows the clock, not
    // settled(), which only changes as the next key or click comes.
    pub fn held(&self, now: Instant) -> bool {
        self.hold.is_some_and(|hold| hold.held_at(now))
    }

    // Whether the question takes a yes and focus moves yet: the key or
    // click being handled came after the hold.
    pub fn settled(&self) -> bool {
        self.hold.is_none_or(|hold| !hold.early)
    }

    // On screen: the hold counts from the first frame, not from when the
    // window was asked to come up, which can take a while.
    fn drawn(&mut self, now: Instant) {
        if let Some(hold) = &mut self.hold {
            hold.drawn.get_or_insert(now);
        }
    }

    // A key went down while the question is up, ahead of what it is bound
    // to: judged against the keys before it, then it starts the hold again.
    pub fn key_down(&mut self, now: Instant) {
        if let Some(hold) = &mut self.hold {
            hold.early = hold.held_at(now);
            hold.last_input = Some(now);
        }
    }

    // A mouse button went down: the same, so a click that came too early
    // and the next one a moment later don't answer either.
    pub fn pointer_down(&mut self, now: Instant) {
        self.key_down(now);
    }

    pub fn focus_is_yes(&self) -> bool {
        self.yes_focused
    }

    // Left and shift-tab move the ring onto the button drawn first, right and
    // tab onto the one drawn last, whichever answer the system puts there.
    // Both say whether the focus moved: not while the question is held.
    pub fn focus_first(&mut self) -> bool {
        self.settled() && {
            self.yes_focused = lands_on_yes(true, platform::window::PRIMARY_FIRST);
            true
        }
    }

    pub fn focus_last(&mut self) -> bool {
        self.settled() && {
            self.yes_focused = lands_on_yes(false, platform::window::PRIMARY_FIRST);
            true
        }
    }

    // Whether saying yes is safe enough not to be painted as a loss: forking
    // only reads the original, and opening a session something else may
    // still have is what you do every day, with the risk said in words. Red
    // stays for answers that lose something.
    fn yes_is_safe(&self) -> bool {
        matches!(
            self.kind,
            Confirm::ForkLive(_) | Confirm::OpenElsewhere(..) | Confirm::WakeElsewhere(_)
        )
    }

    // What the yes button's tooltip says beyond its key: what opening
    // anyway risks, after why kennel can't be sure something else has the
    // session, for whoever wants the detail the dialog leaves out.
    fn yes_tip(&self) -> Option<String> {
        match &self.kind {
            Confirm::OpenElsewhere(session, holder) => {
                let risk = "Two programs writing one session can corrupt it.";
                Some(match super::elsewhere::why_may_hold(holder, session) {
                    Some(why) => format!("{why} {risk}"),
                    None => risk.into(),
                })
            }
            Confirm::WakeElsewhere(held) => {
                let risk = "Two programs writing one session can corrupt it.";
                let why = match held.as_slice() {
                    [one] => super::elsewhere::why_may_hold(&one.holder, &one.session),
                    _ => None,
                };
                Some(match why {
                    Some(why) => format!("{why} {risk}"),
                    None => risk.into(),
                })
            }
            _ => None,
        }
    }

    // The third answer, between no and yes: "Open When It Quits" for a
    // session another process has, when the question names that process
    // (when_quits.rs). Only a click gives it: the keys stay with no and yes.
    fn wait_label(&self) -> Option<&'static str> {
        match &self.kind {
            Confirm::OpenElsewhere(_, holder) => {
                super::when_quits::holding_of(holder).map(|_| "Open When It Quits")
            }
            _ => None,
        }
    }

    // What a screen reader calls the question: its title.
    pub fn title(&self, kennel: &Kennel) -> String {
        self.wording(kennel).title
    }

    // What a screen reader reads after the title: the body, which says
    // what saying yes does.
    pub fn description(&self, kennel: &Kennel) -> String {
        self.wording(kennel).body
    }

    fn wording(&self, kennel: &Kennel) -> Wording {
        match &self.kind {
            Confirm::Close(id) => {
                let tab = kennel.by_id(*id);
                let name = tab.map(|t| t.name()).unwrap_or_default();
                // The same tabs closing several counts as busy (busy_and_running).
                let working =
                    tab.is_some_and(|t| matches!(Shape::of(t), Shape::Working | Shape::Waiting));
                let body = self.loses.words(working);
                Wording {
                    quoted: None,
                    title: format!("Close “{}”?", fit_title(&name)),
                    body,
                    no: "Keep It",
                    yes: "Close Tab",
                }
            }
            Confirm::CloseTabs(ids) => {
                let n = ids.iter().filter(|&&id| kennel.by_id(id).is_some()).count();
                let (busy, running) = busy_and_running(kennel, ids);
                let body = match (busy, running) {
                    (0, 1) => format!("1 of them is running and stops. {UNDO}"),
                    (0, r) => format!("{r} of them are running and stop. {UNDO}"),
                    (1, _) => format!("1 of them is working or waiting on you. {UNDO}"),
                    (b, _) => format!("{b} of them are working or waiting on you. {UNDO}"),
                };
                Wording {
                    quoted: None,
                    title: format!("Close {n} Tabs?"),
                    body,
                    no: "Keep Them",
                    yes: "Close Tabs",
                }
            }
            Confirm::Quit => {
                let n = kennel.running_count();
                let tabs = if n == 1 {
                    "1 tab is running. It stops".to_string()
                } else {
                    format!("{n} tabs are running. They stop")
                };
                Wording {
                    quoted: None,
                    title: "Quit Kennel?".into(),
                    body: format!("{tabs} now. Next time only the tab you were on starts again."),
                    no: "Stay",
                    yes: "Quit",
                }
            }
            // Saying yes risks nothing: the original is only read.
            Confirm::ForkLive(session) => Wording {
                quoted: None,
                title: format!("Fork “{}”?", fit_title(&doorbell::quoted(&session.title))),
                body: format!(
                    "This session was active in the last {} minutes, probably in another \
                     terminal. The fork starts from what it has written so far, which may \
                     stop in the middle of a turn. The original stays as it is.",
                    LIVE.as_secs() / 60
                ),
                no: "Cancel",
                yes: "Fork Anyway",
            },
            Confirm::OpenElsewhere(session, holder) => Wording {
                quoted: None,
                title: format!("Open “{}”?", fit_title(&doorbell::quoted(&session.title))),
                body: format!(
                    "{} {}",
                    super::elsewhere::who_may_hold(holder, session, &kennel.home),
                    {
                        let first = super::elsewhere::quit_first(holder);
                        match super::when_quits::holding_of(holder) {
                            Some(_) => format!(
                                "{}, or open it here when it quits.",
                                first.trim_end_matches('.')
                            ),
                            None => first.to_string(),
                        }
                    }
                ),
                no: "Cancel",
                yes: "Open Anyway",
            },
            Confirm::WakeElsewhere(held) => Wording {
                quoted: None,
                title: match held.as_slice() {
                    [one] => format!("Wake “{}”?", fit_title(&tab_name(kennel, one.tab))),
                    held => format!("Wake {} Tabs?", held.len()),
                },
                body: wake_body(kennel, held),
                no: "Cancel",
                yes: "Wake Anyway",
            },
            Confirm::RemoveWorktree { top, .. } => Wording {
                quoted: None,
                title: format!("Remove Worktree “{}”?", fit_title(&folder_name(top))),
                body: format!(
                    "Git deletes {} and everything in it, ignored files like .env and \
                     build output too. It refuses if a tracked file is changed or a file \
                     is untracked. The branch stays. Tabs in it stay, but can't start \
                     without the folder.",
                    tilde(top, &kennel.home)
                ),
                no: "Keep It",
                yes: "Remove Worktree",
            },
            Confirm::ClearCopies => Wording {
                quoted: None,
                title: "Clear Every Copy Kennel Keeps?".into(),
                body: "Every tab's timeline empties, so nothing an agent did before now can \
                       be undone. Your project files stay as they are."
                    .into(),
                no: "Keep Them",
                yes: "Clear Copies",
            },
            Confirm::DeleteSet(name) => Wording {
                quoted: None,
                title: format!("Delete the Set “{}”?", fit_title(name)),
                body: "The new tab dialog stops offering it. Tabs and folders it opened \
                       stay, and so do their sessions."
                    .into(),
                no: "Keep It",
                yes: "Delete Set",
            },
            Confirm::DeleteWorkspace(id, keep) => {
                let (name, mut body) = super::workspaces::delete_words(kennel, id);
                if !keep.is_empty() {
                    body = format!("{body} {}", super::accounts::keep_words(kennel, keep));
                }
                Wording {
                    quoted: None,
                    title: format!("Delete the Workspace “{}”?", fit_title(&name)),
                    body,
                    no: "Keep It",
                    yes: "Delete Workspace",
                }
            }
            Confirm::MoveFolderInstead { asked, instead, to } => {
                let (title, body, yes) =
                    super::workspaces::instead_words(kennel, asked, instead, to);
                Wording {
                    quoted: None,
                    title,
                    body,
                    no: "Cancel",
                    yes,
                }
            }
            Confirm::FromTab { asks, tab } => {
                let question = super::callers::words(kennel, asks, *tab);
                Wording {
                    title: question.title,
                    body: question.body,
                    quoted: question.task,
                    no: "Don't Open",
                    yes: question.yes,
                }
            }
            Confirm::LeaveAccount { tabs, var, change } => {
                let (title, body, yes) = super::accounts::leave_words(kennel, tabs, var, change);
                Wording {
                    quoted: None,
                    title,
                    body,
                    no: "Keep It",
                    yes,
                }
            }
            Confirm::KeepAccounts {
                space, env, keeps, ..
            } => {
                let (title, body) = super::accounts::keep_accounts_words(kennel, space, env, keeps);
                Wording {
                    title,
                    body,
                    no: "Keep It",
                    yes: "Change Account",
                    quoted: None,
                }
            }
            Confirm::NewTabsAccount { name, keeps, .. } => {
                let (title, body) = super::accounts::new_tabs_words(kennel, name, keeps);
                Wording {
                    title,
                    body,
                    no: "Keep It",
                    yes: "Change Account",
                    quoted: None,
                }
            }
            Confirm::FollowPlace(id) => {
                let (title, body) = super::account_menu::follow_words(kennel, *id);
                Wording {
                    title,
                    body,
                    no: "Keep It",
                    yes: "Follow Anyway",
                    quoted: None,
                }
            }
        }
    }
}

// Of these tabs, how many are working or waiting on you, and how many are
// running at all.
fn busy_and_running(kennel: &Kennel, ids: &[u64]) -> (usize, usize) {
    let tabs: Vec<&Tab> = ids.iter().filter_map(|&id| kennel.by_id(id)).collect();
    let busy = tabs
        .iter()
        .filter(|t| matches!(Shape::of(t), Shape::Working | Shape::Waiting))
        .count();
    (busy, tabs.iter().filter(|t| t.awake()).count())
}

// How the two answers look. The one enter gives is drawn strong: yes in
// its solid danger face, or no as the primary button while yes goes soft.
// The ring is on it too once the keyboard is in use, and on neither for the
// mouse or behind another app, as for every other control (keyable).
#[derive(Debug, PartialEq, Eq)]
struct Faces {
    no: Kind,
    yes_strong: bool,
    // Which answer the ring is on, yes when true.
    ring: Option<bool>,
}

impl Faces {
    fn of(yes_focused: bool, keyboard: bool) -> Faces {
        Faces {
            no: if yes_focused {
                Kind::Ghost
            } else {
                Kind::Primary
            },
            yes_strong: yes_focused,
            ring: keyboard.then_some(yes_focused),
        }
    }
}

// A name in a dialog's title, cut where a word ends when it is too long,
// so the question never stops on half a word; the title may take two
// lines. A name with no space early enough is cut where it fills the room.
fn fit_title(name: &str) -> String {
    const ROOM: usize = 30;
    let cut = fit(name, ROOM);
    if cut == name {
        return cut;
    }
    let kept = cut.trim_end_matches('…');
    match kept.rfind(char::is_whitespace) {
        Some(at) if columns(&kept[..at]) >= ROOM / 2 => {
            let words =
                kept[..at].trim_end_matches(|c: char| c.is_whitespace() || ",;:-–—".contains(c));
            format!("{words}…")
        }
        _ => cut,
    }
}

fn tab_name(kennel: &Kennel, id: u64) -> String {
    kennel.by_id(id).map(|tab| tab.name()).unwrap_or_default()
}

// "“api fix”, “docs” and 2 more", "process 4312 in Terminal and 1 more":
// what a question is about.
fn listed(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [a, b] => format!("{a} and {b}"),
        [a, b, c] => format!("{a}, {b} and {c}"),
        [a, b, rest @ ..] => format!("{a}, {b} and {} more", rest.len()),
    }
}

// What may have the sessions of the tabs being woken: for one, the
// process and where it runs, as for a session from elsewhere; for
// several, each program that may, once, so you know what to quit.
fn wake_body(kennel: &Kennel, held: &[crate::app::Held]) -> String {
    if let [one] = held {
        let who = super::elsewhere::who_may_hold(&one.holder, &one.session, &kennel.home);
        return format!("{who} {}", super::elsewhere::quit_first(&one.holder));
    }
    let tabs: Vec<String> = (held.iter())
        .map(|h| format!("“{}”", fit(&tab_name(kennel, h.tab), 24)))
        .collect();
    let mut pids = Vec::new();
    let programs: Vec<String> = (held.iter())
        .filter_map(|h| match &h.holder {
            platform::Holder::Named(p)
            | platform::Holder::Folder(p)
            | platform::Holder::Reach(p) => Some(p),
            platform::Holder::Unsure { maybe } => maybe.as_ref(),
            platform::Holder::Free => None,
        })
        .filter(|p| {
            let new = !pids.contains(&p.pid);
            pids.push(p.pid);
            new
        })
        .map(super::elsewhere::process)
        .collect();
    let tabs = listed(&tabs);
    match programs.len() {
        0 => format!(
            "The sessions of {tabs} may still be open in another terminal or editor. \
             Quit them there first."
        ),
        1 => format!(
            "The sessions of {tabs} may still be open in another program: {}. Quit it first.",
            programs[0]
        ),
        _ => format!(
            "The sessions of {tabs} may still be open in other programs: {}. Quit those first.",
            listed(&programs)
        ),
    }
}

// What closing a tab at work costs, before what stays.
const STOPS: &str = "Closing stops this turn.";

// How yes is painted: red for an answer that loses something, solid when
// enter gives it; a safe one is the main button when enter gives it and a
// plain one beside the main no otherwise.
fn yes_kind(safe: bool, strong: bool) -> Kind {
    match (safe, strong) {
        (false, _) => Kind::Danger,
        (true, true) => Kind::Primary,
        (true, false) => Kind::Secondary,
    }
}

// Closing several tabs leaves a toast whose undo opens them all again.
const UNDO: &str = "“Undo” on the toast that follows brings the tabs back.";

// What closing a tab whose session is saved leaves: the keys that bring it
// back, as many of them as have a key.
// Whether a move toward the first-drawn button lands on yes. Callers add yes
// last, and dialog_footer turns the row round where the main button comes
// first, so yes is first exactly there.
fn lands_on_yes(toward_first: bool, primary_first: bool) -> bool {
    toward_first == primary_first
}

// "1 line, 40 bytes", "12 lines, 3 KB": how much a quoted task holds, so a
// box that shows only its start says there is more.
fn size_of(text: &str) -> String {
    let lines = text.split('\n').count();
    let lines = match lines {
        1 => "1 line".to_string(),
        n => format!("{n} lines"),
    };
    let bytes = match text.len() {
        1 => "1 byte".to_string(),
        n => super::timeline::bytes(n as u64),
    };
    format!("{lines}, {bytes}")
}

// Calls on_press for every mouse button that goes down in the window
// while this is drawn, whatever is under the pointer. A listener on an
// element hears a press only where nothing above it blocks the mouse, and
// the scrim under a dialog blocks it from all of the window behind, so a
// listener on the workspace's root never hears a click while a dialog is
// up. This one is the window's own, heard in the capture phase, before
// any button acts on the press.
fn every_press(on_press: impl Fn(&mut Window, &mut App) + 'static) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |_, _, window, _| {
            window.on_mouse_event(move |_: &MouseDownEvent, phase, window, cx| {
                if phase == DispatchPhase::Capture {
                    on_press(window, cx);
                }
            });
        },
    )
    .absolute()
    .size_0()
}

fn reopens() -> String {
    let ways: Vec<String> = ["reopen-tab", "open-session"]
        .into_iter()
        .filter_map(keys::first)
        .collect();
    if ways.is_empty() {
        "The session stays on disk.".into()
    } else {
        format!(
            "The session stays on disk. {} reopens it.",
            ways.join(" or ")
        )
    }
}

impl Workspace {
    pub(super) fn render_confirm(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> AnyElement {
        let t = theme::tokens(cx).clone();
        let Some(Overlay::Confirm(dialog)) = &mut self.overlay else {
            return Empty.into_any_element();
        };
        dialog.drawn(Instant::now());
        let copy = dialog.wording(&self.kennel);
        let yes_focused = dialog.yes_focused;
        let scroll = dialog.quoted.clone();
        // The dialog moves its own focus between the answers (yes_focused)
        // and enter answers from it, so neither button takes the keys
        // itself: two of them would show two rings and press the other.
        // The answer enter gives wears the strong face whether or not a key
        // was pressed; the ring joins it only for the keyboard.
        let faces = Faces::of(yes_focused, ring_shows(window));
        let no = key_button_with("confirm-no", copy.no, "n", faces.no, Size::Md, false, &t)
            .tab_stop(false)
            .min_w(px(W_DIALOG_BUTTON))
            .when(faces.ring == Some(false), |el| {
                el.child(button_ring(faces.no, false, &t))
            })
            .on_click(cx.listener(|this, _, window, cx| this.choose(false, window, cx)));
        // Held, yes is drawn off, saying why, and one frame is asked for
        // when the hold runs out to draw it live. A click still goes to
        // answer(), which refuses it and holds on.
        let now = Instant::now();
        let held = dialog.held(now);
        if held
            && let Some(until) = dialog.hold.and_then(|hold| hold.until())
            && dialog.wake.as_ref().is_none_or(|(due, _)| *due < until)
        {
            let wait = until.saturating_duration_since(now);
            let task = cx.spawn(async move |this, cx| {
                cx.background_executor().timer(wait).await;
                this.update(cx, |_, cx| cx.notify()).ok();
            });
            dialog.wake = Some((until, task));
        }
        let yes_kind = yes_kind(dialog.yes_is_safe(), faces.yes_strong);
        let yes_tip = dialog.yes_tip();
        let yes = if held {
            key_button_off("confirm-yes", copy.yes, "y", yes_kind, Size::Md, &t)
                .tooltip_show_delay(tooltip_delay())
                .tooltip(tooltip(
                    "Wait a moment: this was asked from outside Kennel",
                    None,
                ))
        } else if let Some(why) = yes_tip {
            button_with(
                "confirm-yes",
                copy.yes,
                yes_kind,
                Size::Md,
                faces.yes_strong,
                &t,
            )
            .tooltip(tooltip_keyed(why, "y"))
            .tooltip_show_delay(tooltip_delay())
        } else {
            key_button_with(
                "confirm-yes",
                copy.yes,
                "y",
                yes_kind,
                Size::Md,
                faces.yes_strong,
                &t,
            )
        };
        let yes = yes
            .tab_stop(false)
            .min_w(px(W_DIALOG_BUTTON))
            .when(faces.ring == Some(true), |el| {
                el.child(button_ring(yes_kind, faces.yes_strong, &t))
            })
            .on_click(cx.listener(|this, _, window, cx| this.choose(true, window, cx)));
        // Held like yes, since it opens the session too, only later.
        let wait = dialog.wait_label().map(|label| {
            let button = if held {
                key_button_off("confirm-wait", label, "", Kind::Secondary, Size::Md, &t)
            } else {
                button_with("confirm-wait", label, Kind::Secondary, Size::Md, false, &t)
                    .tooltip(tooltip(
                        "Kennel opens it in a tab the moment that process quits",
                        None,
                    ))
                    .tooltip_show_delay(tooltip_delay())
            };
            button
                .tab_stop(false)
                .on_click(cx.listener(|this, _, window, cx| this.choose_wait(window, cx)))
        });
        // Every line as written, blank ones too, scrolled when long, with
        // its size under it and a word when some of it is out of sight. That
        // is known once the box is laid out, so the first frame asks for one
        // more.
        let me = cx.entity_id();
        let caption = copy.quoted.as_deref().map(|text| {
            let below = scroll.max_offset().y + scroll.offset().y > px(1.);
            if scroll.bounds().size.height <= px(0.) {
                window.on_next_frame(move |_, cx| cx.notify(me));
            }
            let size = size_of(text);
            let words = match below {
                true => format!("{size}. More below: scroll to read it all."),
                false => size,
            };
            div()
                .mt(px(S6))
                .typ(Type::Small)
                .text_color(if below {
                    t.text_primary
                } else {
                    t.text_secondary
                })
                .child(words)
        });
        let quoted = copy.quoted.map(|text| {
            div()
                .id("confirm-quoted")
                .role(Role::Label)
                .aria_value(text.clone())
                .track_scroll(&scroll)
                .on_scroll_wheel(cx.listener(|_, _, _, cx| cx.notify()))
                .mt(px(S12))
                .max_h(px(H_QUOTED))
                .overflow_y_scroll()
                .p(px(S10))
                .rounded(px(R_SM))
                .bg(t.bg_inset)
                .typ(Type::Mono)
                .text_color(t.text_primary)
                .children(text.split('\n').map(|line| {
                    div()
                        .min_h(px(Type::Mono.metrics().1))
                        .child(line.to_string())
                }))
        });
        // Every press in the window, on the dialog, its scrim or anything
        // else, judged and restarting the hold like a key (every_press).
        let workspace = cx.weak_entity();
        let presses = every_press(move |_, cx| {
            let _ = workspace.update(cx, |this, _| {
                if let Some(Overlay::Confirm(dialog)) = &mut this.overlay {
                    dialog.pointer_down(Instant::now());
                }
            });
        });
        // The body names keys as words in its own tone: keycaps in a
        // sentence would outshout the question.
        dialog_body(copy.title, None, &t)
            .child(presses)
            .child(
                // Its own node too: the dialog's description is only a hint
                // on a Mac, which VoiceOver may be set not to read.
                prose_quiet_keys(&copy.body, Type::Reading, t.text_secondary, &t)
                    .id("confirm-body")
                    .role(Role::Label)
                    .aria_value(copy.body.clone())
                    .mt(px(S8)),
            )
            .children(quoted)
            .children(caption)
            .child(dialog_footer().child(no).children(wait).child(yes))
            .into_any_element()
    }

    fn choose(&mut self, yes: bool, window: &mut Window, cx: &mut Context<Workspace>) {
        if let Some(Overlay::Confirm(dialog)) = self.overlay.take() {
            self.answer(dialog, yes, window, cx);
        }
    }

    // "Open When It Quits", refused while the question is held, as yes is.
    fn choose_wait(&mut self, window: &mut Window, cx: &mut Context<Workspace>) {
        let Some(Overlay::Confirm(dialog)) = &self.overlay else {
            return;
        };
        if !dialog.settled() {
            return;
        }
        let kind = dialog.kind.clone();
        self.close_overlay(window, cx);
        self.parked_env = None;
        if let Confirm::OpenElsewhere(session, holder) = kind {
            self.wait_for_quit(session, holder, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use gpui_kit::{
        Context, InteractiveElement, IntoElement, MouseButton, ParentElement, Render,
        StatefulInteractiveElement, Styled, TestApp, Window, div, point, px,
    };

    use super::{ConfirmDialog, HOLD, Loss, every_press, lands_on_yes, size_of};
    use crate::app::Confirm;

    fn held_quit() -> ConfirmDialog {
        ConfirmDialog {
            kind: Confirm::Quit,
            yes_focused: true,
            hold: None,
            loses: Loss::Nothing,
            quoted: gpui_kit::ScrollHandle::new(),
            wake: None,
        }
        .asked()
    }

    // The yes button's look follows the clock: off for HOLD from the first
    // frame and from each key or click, then live, even though settled()
    // only changes once the next key or click comes.
    #[test]
    fn yes_looks_off_while_held_and_live_after() {
        let start = Instant::now();
        let mut dialog = held_quit();
        dialog.drawn(start);
        assert!(dialog.held(start + HOLD / 2));
        assert!(!dialog.held(start + HOLD));
        assert!(!dialog.settled());
        dialog.pointer_down(start + HOLD * 2);
        assert!(dialog.held(start + HOLD * 2 + HOLD / 2));
        assert!(!dialog.held(start + HOLD * 3));
        assert_eq!(dialog.hold.unwrap().until(), Some(start + HOLD * 3));
        let own = ConfirmDialog {
            hold: None,
            ..held_quit()
        };
        assert!(!own.held(start));
    }

    #[test]
    fn a_held_question_takes_no_yes_and_no_focus_move_at_first() {
        let mut dialog = held_quit();
        // Asked from outside: on no, and tab or right moves nothing yet.
        assert!(!dialog.focus_is_yes());
        assert!(!dialog.settled());
        assert!(!dialog.focus_last() && !dialog.focus_first());
        assert!(!dialog.focus_is_yes());
        // Not drawn yet: however long it has been, a key is early.
        dialog.key_down(Instant::now());
        assert!(!dialog.settled());
        // Drawn a while ago, with no key since: the next one answers.
        let start = Instant::now();
        let mut dialog = held_quit();
        dialog.drawn(start);
        dialog.key_down(start + HOLD);
        assert!(dialog.settled());
        assert!(dialog.focus_last() && dialog.focus_first());
        // A tab's request is held from the start, and your own questions
        // aren't.
        let missing = std::path::PathBuf::from("/nonexistent/kennel-state");
        let (kennel, _) = crate::app::Kennel::load(missing, "/home/me".into(), "/".into());
        let open = crate::doorbell::Open {
            dir: "/home/me".into(),
            program: None,
            name: None,
            folder: None,
            task: None,
        };
        let asks = crate::doorbell::Asks::Open(open);
        let from_tab = ConfirmDialog::new(Confirm::FromTab { asks, tab: None }, &kennel);
        assert!(!from_tab.settled() && !from_tab.focus_is_yes());
        assert!(from_tab.is_from_outside());
        let own = ConfirmDialog::new(Confirm::Quit, &kennel);
        assert!(own.settled() && !own.is_from_outside());
    }

    // Tabs woken together that something else may have are asked about
    // once, by name, starting on Cancel.
    #[test]
    fn tabs_woken_together_are_asked_about_in_one_question() {
        let missing = std::path::PathBuf::from("/nonexistent/kennel-state");
        let (mut kennel, _) = crate::app::Kennel::load(missing, "/home/me".into(), "/".into());
        let mut ids = Vec::new();
        for name in ["api fix", "docs", "web", "cli"] {
            let spec = kennel::state::TabSpec {
                name: Some(name.into()),
                cwd: "/nonexistent/work".into(),
                provider: kennel::provider::Provider::Claude,
                session: None,
                folder: None,
                above: None,
                agent: None,
                note: None,
                pinned: false,
                screen: None,
                brake: None,
                forked_from: None,
                not_run: None,
                workspace: None,
                pane: None,
                account: None,
                chosen_account: None,
            };
            let index = kennel.insert(spec, None);
            ids.push(kennel.tabs[index].id);
        }
        let session = kennel::sessions::Session {
            provider: kennel::provider::Provider::Claude,
            id: "2f0c9a4e-1b2d-4c3e-8f90-a1b2c3d4e5f6".into(),
            cwd: "/home/me/api".into(),
            title: "tidy the api".into(),
            modified: std::time::SystemTime::now(),
            config: "/home/me/.claude".into(),
            path: "/home/me/.claude/projects/-home-me-api/s.jsonl".into(),
            headless: false,
            version: None,
        };
        let process = |pid, terminal: Option<&str>| crate::platform::Holding {
            pid,
            tab: None,
            terminal: terminal.map(String::from),
            cwd: None,
            newest: false,
        };
        let held = |id: u64, holder| crate::app::Held {
            tab: id,
            session: session.clone(),
            holder,
        };
        use crate::platform::Holder;
        let named = Holder::Named(process(4312, Some("Terminal")));
        let ask =
            |held: Vec<crate::app::Held>| ConfirmDialog::new(Confirm::WakeElsewhere(held), &kennel);
        // One tab: what has it, and where to quit it, under the tab's name.
        let one = ask(vec![held(ids[0], named.clone())]);
        let wording = one.wording(&kennel);
        assert_eq!(wording.title, "Wake “api fix”?");
        assert_eq!(
            wording.body,
            "Claude has it open now, as process 4312 in Terminal. Quit it there first."
        );
        assert_eq!((wording.no, wording.yes), ("Cancel", "Wake Anyway"));
        assert!(!one.focus_is_yes());
        assert!(one.yes_is_safe());
        // One no terminal runs, as one a crash left: there is no "there".
        let orphan = Holder::Named(process(4400, None));
        let body = ask(vec![held(ids[0], orphan.clone())])
            .wording(&kennel)
            .body;
        assert_eq!(
            body,
            "Claude has it open now, as process 4400. End that process first."
        );
        // Taken by --continue, the tooltip says so.
        let newest = Holder::Folder(crate::platform::Holding {
            newest: true,
            ..process(4312, Some("Terminal"))
        });
        let tip = ask(vec![held(ids[0], newest)]).yes_tip().unwrap();
        assert!(
            tip.starts_with("claude --continue takes the folder's newest session"),
            "{tip}"
        );
        // Several: each program once, so you know what to quit.
        let unsure = Holder::Unsure { maybe: None };
        let two = ask(vec![held(ids[0], unsure.clone()), held(ids[1], unsure)]);
        let wording = two.wording(&kennel);
        assert_eq!(wording.title, "Wake 2 Tabs?");
        assert_eq!(
            wording.body,
            "The sessions of “api fix” and “docs” may still be open in another terminal or \
             editor. Quit them there first."
        );
        assert_eq!((wording.no, wording.yes), ("Cancel", "Wake Anyway"));
        assert!(!two.focus_is_yes());
        let same = ask(vec![
            held(ids[0], named.clone()),
            held(ids[1], named.clone()),
        ]);
        assert_eq!(
            same.wording(&kennel).body,
            "The sessions of “api fix” and “docs” may still be open in another program: \
             process 4312 in Terminal. Quit it first."
        );
        let all = ask(vec![
            held(ids[0], named.clone()),
            held(ids[1], Holder::Unsure { maybe: None }),
            held(ids[2], named),
            held(ids[3], orphan),
        ]);
        assert_eq!(
            all.wording(&kennel).body,
            "The sessions of “api fix”, “docs” and 2 more may still be open in other \
             programs: process 4312 in Terminal and process 4400. Quit those first."
        );
    }

    #[test]
    fn a_quit_sent_from_outside_takes_no_y_key() {
        // `kennel-desktop quit` opens a plain quit question, held and from
        // outside, so Workspace::yes ignores y however long it has been up.
        let start = Instant::now();
        let mut dialog = held_quit();
        dialog.drawn(start);
        dialog.key_down(start + Duration::from_secs(60));
        assert!(dialog.settled());
        assert!(dialog.is_from_outside());
    }

    #[test]
    fn typing_keeps_a_held_question_held_until_the_keys_stop() {
        let start = Instant::now();
        let mut dialog = held_quit();
        dialog.drawn(start);
        // Typed into a shell as it came up: tab, then enter after the hold
        // counted from the drawing has run out, but under a second after
        // the tab. Both early.
        dialog.key_down(start + Duration::from_millis(900));
        assert!(!dialog.settled());
        assert!(!dialog.focus_last());
        dialog.key_down(start + Duration::from_millis(1500));
        assert!(!dialog.settled());
        // A second of quiet, then a key: it answers.
        dialog.key_down(start + Duration::from_millis(2600));
        assert!(dialog.settled());
        // A click is judged the same way and starts the hold again too.
        dialog.pointer_down(start + Duration::from_millis(3000));
        assert!(!dialog.settled());
        dialog.pointer_down(start + Duration::from_millis(3700));
        assert!(!dialog.settled());
        dialog.pointer_down(start + Duration::from_millis(4800));
        assert!(dialog.settled());
    }

    #[test]
    fn a_live_session_a_tab_asked_for_shows_what_its_title_hides() {
        // After a yes to a tab's request, the session it asked for may still
        // be being written, and this question names it by the title its
        // transcript gives, which the tab's program could write.
        let missing = std::path::PathBuf::from("/nonexistent/kennel-state");
        let (kennel, _) = crate::app::Kennel::load(missing, "/home/me".into(), "/".into());
        let session = kennel::sessions::Session {
            provider: kennel::provider::Provider::Claude,
            id: "2f0c9a4e-1b2d-4c3e-8f90-a1b2c3d4e5f6".into(),
            cwd: "/home/me/api".into(),
            title: format!("tidy\u{202E}fdp{}", "\u{301}".repeat(30)),
            modified: std::time::SystemTime::now(),
            config: "/home/me/.claude".into(),
            path: "/home/me/.claude/projects/-home-me-api/s.jsonl".into(),
            headless: false,
            version: None,
        };
        let live = ConfirmDialog::new(Confirm::ForkLive(session), &kennel).wording(&kennel);
        assert!(
            live.title.starts_with("Fork “tidy[U+202E]fdp"),
            "{}",
            live.title
        );
        assert_eq!(crate::doorbell::shown(&live.title), live.title);
    }

    // A stand-in for a held question on screen, built the way overlay.rs
    // builds one: the window's root listens for presses as the workspace's
    // does, a scrim over all of it blocks the mouse, and the dialog on the
    // scrim holds every_press and a yes button that answers only once
    // settled, as Workspace::answer does.
    struct Probe {
        dialog: ConfirmDialog,
        root_heard: usize,
        answered: usize,
        refused: usize,
    }

    impl Render for Probe {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Probe>) -> impl IntoElement {
            let me = cx.weak_entity();
            let presses = every_press(move |_, cx| {
                let _ = me.update(cx, |this, _| this.dialog.pointer_down(Instant::now()));
            });
            let yes = div()
                .id("yes")
                .size_full()
                .on_click(cx.listener(|this, _, _, _| match this.dialog.settled() {
                    true => this.answered += 1,
                    false => this.refused += 1,
                }));
            let dialog = div()
                .id("dialog")
                .absolute()
                .top(px(100.))
                .left(px(100.))
                .w(px(200.))
                .h(px(100.))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(presses)
                .child(yes);
            let scrim = div()
                .id("scrim")
                .absolute()
                .inset_0()
                .occlude()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(dialog);
            div()
                .size_full()
                .capture_any_mouse_down(cx.listener(|this, _, _, _| this.root_heard += 1))
                .child(scrim)
        }
    }

    #[test]
    fn a_click_on_a_held_question_is_heard_through_its_scrim() {
        let mut app = TestApp::new();
        let mut window = app.open_window(|_, _| Probe {
            dialog: held_quit(),
            root_heard: 0,
            answered: 0,
            refused: 0,
        });
        window.draw();
        let on_yes = point(px(150.), px(150.));
        let on_scrim = point(px(20.), px(20.));
        // Just drawn: a click on yes is early and answers nothing.
        window.update(|probe, _, _| probe.dialog.drawn(Instant::now()));
        window.simulate_click(on_yes, MouseButton::Left);
        window.draw();
        // Up for a while and nothing pressed since: the click answers.
        window.update(|probe, _, _| {
            probe.dialog.hold = Some(super::Hold {
                drawn: Some(Instant::now() - 2 * HOLD),
                last_input: None,
                early: true,
            });
        });
        window.simulate_click(on_yes, MouseButton::Left);
        window.draw();
        // A click on the scrim, then one on yes right after: the first
        // starts the hold again, so the second answers nothing.
        window.update(|probe, _, _| {
            probe.dialog.hold = Some(super::Hold {
                drawn: Some(Instant::now() - 2 * HOLD),
                last_input: None,
                early: true,
            });
        });
        window.simulate_mouse_down(on_scrim, MouseButton::Left);
        window.simulate_mouse_up(on_scrim, MouseButton::Left);
        window.draw();
        window.simulate_click(on_yes, MouseButton::Left);
        let (root_heard, answered, refused) =
            window.read(|probe, _| (probe.root_heard, probe.answered, probe.refused));
        assert_eq!((answered, refused), (1, 2));
        // The root, behind the scrim, heard none of the four presses: what
        // the workspace's own listener missed.
        assert_eq!(root_heard, 0);
    }

    #[test]
    fn a_screen_reader_hears_the_question_and_then_what_yes_does() {
        let missing = std::path::PathBuf::from("/nonexistent/kennel-state");
        let (kennel, _) = crate::app::Kennel::load(missing, "/home/me".into(), "/".into());
        let quit = held_quit();
        let wording = quit.wording(&kennel);
        assert_eq!(quit.title(&kennel), wording.title);
        assert_eq!(quit.description(&kennel), wording.body);
        assert!(!quit.description(&kennel).is_empty());
    }

    #[test]
    fn closing_a_tab_at_work_says_it_stops_the_turn() {
        let stops = |loss: Loss| loss.words(true);
        assert!(stops(Loss::Nothing).starts_with("Closing stops this turn. The session stays"));
        assert_eq!(
            stops(Loss::Agent),
            "Closing stops this turn. Its history stays wherever the agent keeps it."
        );
        // Mid-turn something was sent, so it doesn't say nothing was.
        assert_eq!(
            stops(Loss::Unsaved),
            "Closing stops this turn. Nothing is saved yet, so there is nothing to reopen."
        );
        // A shell has no turn, and an idle tab has none to stop.
        assert_eq!(stops(Loss::Shell), Loss::Shell.words(false));
        assert!(!Loss::Nothing.words(false).contains("turn"));
        assert!(!Loss::Agent.words(false).contains("turn"));
    }

    #[test]
    fn a_quoted_task_says_how_much_it_holds() {
        assert_eq!(size_of("x"), "1 line, 1 byte");
        assert_eq!(size_of("fix\nthe typo"), "2 lines, 12 bytes");
        assert_eq!(size_of(&"a\n".repeat(2048)), "2049 lines, 4 KB");
    }

    #[test]
    fn the_answer_enter_gives_wears_the_strong_face_and_the_ring_waits_for_a_key() {
        use super::super::controls::Kind;
        use super::Faces;
        // On yes: yes solid, no a ghost; on no: no the primary, yes soft.
        assert_eq!(Faces::of(true, false).no, Kind::Ghost);
        assert!(Faces::of(true, false).yes_strong);
        assert_eq!(Faces::of(false, false).no, Kind::Primary);
        assert!(!Faces::of(false, false).yes_strong);
        // No ring for the mouse, and with the keyboard on the focused one.
        assert_eq!(Faces::of(true, false).ring, None);
        assert_eq!(Faces::of(true, true).ring, Some(true));
        assert_eq!(Faces::of(false, true).ring, Some(false));
        // Whichever side a system draws yes on, a move toward it puts the
        // strong face there, since the face follows the focus, not the place.
        for primary_first in [false, true] {
            for toward_first in [false, true] {
                let yes = lands_on_yes(toward_first, primary_first);
                assert_eq!(Faces::of(yes, false).yes_strong, yes);
                assert_eq!(Faces::of(yes, false).no == Kind::Primary, !yes);
            }
        }
    }

    #[test]
    fn only_an_answer_that_loses_something_is_red() {
        use super::super::controls::Kind;
        use super::yes_kind;
        assert_eq!(yes_kind(false, true), Kind::Danger);
        assert_eq!(yes_kind(false, false), Kind::Danger);
        // Safe, it is the main button when enter gives it, and plain beside
        // the main no when enter gives no: never two orange buttons.
        assert_eq!(yes_kind(true, true), Kind::Primary);
        assert_eq!(yes_kind(true, false), Kind::Secondary);
    }

    #[test]
    fn a_long_name_in_a_title_ends_on_a_whole_word() {
        use super::fit_title;
        assert_eq!(
            fit_title("fix missing sessions after importing them"),
            "fix missing sessions after…"
        );
        assert_eq!(fit_title("rate limiter tests"), "rate limiter tests");
        // No space early enough: cut where the room runs out.
        let long = "a".repeat(40);
        assert_eq!(fit_title(&long), kennel::text::fit(&long, 30));
        let early = "x averyveryveryverylongwordthatgoeson";
        assert_eq!(fit_title(early), kennel::text::fit(early, 30));
        // A comma or dash before the cut goes with it.
        assert_eq!(
            fit_title("update every doc and site, thereafter"),
            "update every doc and site…"
        );
    }

    #[test]
    fn arrows_follow_the_order_the_buttons_are_drawn_in() {
        // Linux and macOS draw no, yes: left is no, right is yes.
        assert!(!lands_on_yes(true, false));
        assert!(lands_on_yes(false, false));
        // Windows draws yes, no: left is yes, right is no.
        assert!(lands_on_yes(true, true));
        assert!(!lands_on_yes(false, true));
    }
}
