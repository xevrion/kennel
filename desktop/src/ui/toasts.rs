use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use kennel::snapshots::Restored;
use kennel::text::io_words;

use super::color::{ensure, mix, over};
use super::controls::{Kind, Size, button_sized, icon, keyable, ring, tooltip, tooltip_delay};
use super::forms::{PATH_CHARS, prose};
use super::fx::{Presence, ToastFx};
use super::settings::Section;
use super::spring::Spring;
use super::style::design;
use super::style::px;
use super::style::{
    DIM_TOAST, DROP_TOAST, FLICK_TOAST, H_BADGE, H_TOAST, ICON, ICON_SM, ICON_XS, INSET_TOAST,
    PEEK_TOAST, PEEKS_TOAST, PULL_TOAST, R_LG, RISE, RISE_TOAST, S2, S8, S12, SLOP_TOAST,
    SWIPE_TOAST, Type, TypeExt,
};
use super::theme::{Elevation, Tokens};
use super::workspace::Workspace;
use crate::app::Placing;
use crate::notify::{News, Shown};

const SHOW_FOR: Duration = Duration::from_secs(4);
// Errors say what went wrong and where, which takes longer to read.
const SHOW_ERROR_FOR: Duration = Duration::from_secs(12);
// Ordinary toasts on screen at once; a fourth sends one on its way
// (pushed_out). The offer to continue, which stays, doesn't count against
// them. They pile up as one stack (stack), so three keep the corner from
// becoming a feed.
pub(super) const MOST: usize = 3;
// Hovering a toast shows its close button.
const TOAST: &str = "toast";
// The close button's own group, which lights its cross under the pointer.
const CLOSE: &str = "toast-close";
// The first line's type, which the icon and the action are centered on.
const LEAD: Type = Type::Body;
// How much of the ghost button's hover fill a toast's action shows at
// rest.
const RESTING_ACTION: f32 = 0.6;
// How long an error's "copy" reads "copied" once clicked.
const COPIED: Duration = Duration::from_millis(1200);

// What a toast is about, which picks its icon. Only the icon says error:
// the text stays in the text colors.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Note {
    // Something you asked for happened.
    Done,
    // Passing word, like the font size as it steps.
    Info,
    Error,
    // Tabs were put to sleep.
    Slept,
    // What happened while the window was away; stays as long as an error.
    Away,
    // Turns cut off when kennel last stopped (turns.rs), with the alert the
    // inbox's row for them has, in the color that says it is your move.
    CutOff,
    // A tab uses far more than it should (runaway.rs); stays as long as an
    // error, since its offer is the reason for it.
    Warn,
    // Work under way that you just asked for, like removing a worktree: a
    // spinner in the icon's place, and it stays until the work is done and
    // says how it went in its place (notice_replacing).
    Busy,
}

// The one thing a toast offers to do.
#[derive(Clone, Debug)]
pub enum Act {
    // Reopens the tabs closed then, from the closed list, by when each
    // closed and where it worked.
    Reopen(Vec<(u64, PathBuf)>),
    // Wakes the tabs that were just put to sleep.
    Wake(Vec<u64>),
    // Opens the inbox (alt+i).
    Inbox,
    // Takes back the sleeping tabs the pick-up offer just brought back.
    Unpick(Vec<u64>),
    // Types the question into the tab that has the session "Who wrote
    // this?" opened (by its id), without sending it.
    Ask(String, String),
    // Undoes a restore of a folder (timeline.rs): the folder, its name as
    // the toast says it, and what the restore did.
    Unrestore(Box<(PathBuf, String, Restored)>),
    // Wakes the tabs whose turns were cut off and continues them
    // (turns.rs).
    Continue(Vec<u64>),
    // Opens "Continue in..." for the tab stopped at its usage limit
    // (hand_off.rs).
    HandOff(u64),
    // Puts the tab that ran away to sleep (ui/runaway.rs), if it still
    // runs the program with this pid and nothing in it is at work.
    Sleep(u64, u32),
    // Opens the tab's timeline on this copy, the newest when None
    // (ui/tripwire.rs).
    Timeline(u64, Option<String>),
    // Opens the compare view of the race in this folder (ui/race.rs).
    Compare(String),
    // Opens "Continue in..." for the tab with this account of this agent
    // picked (ui/account_menu.rs), when its own runs low. Nothing starts
    // until enter there.
    ContinueOn(u64, kennel::provider::Provider, PathBuf),
    // Puts a deleted sidebar folder back: the sidebar before the delete,
    // then right after it (Kennel::undelete_folder).
    Undelete(Box<(Placing, Placing)>),
    // Opens settings on the section the toast names.
    Settings(Section),
    // Stops waiting for a process to quit to open its session
    // (when_quits.rs), the wait with this token.
    StopWaiting(u64),
    // Opens the session whose process quit while you were at work in
    // kennel (when_quits.rs).
    OpenWaited(Box<kennel::sessions::Session>),
}

impl Act {
    fn label(&self) -> &'static str {
        match self {
            Act::Reopen(_) | Act::Unpick(_) | Act::Unrestore(_) | Act::Undelete(_) => "Undo",
            Act::Timeline(..) => "Open Undo",
            Act::Compare(_) => "Compare",
            Act::Settings(_) => "Open Settings",
            Act::StopWaiting(_) => "Cancel",
            Act::OpenWaited(_) => "Open",
            Act::HandOff(_) => "Continue In…",
            Act::ContinueOn(..) => "Continue",
            Act::Wake(ids) if ids.len() == 1 => "Wake It",
            Act::Wake(_) => "Wake Them",
            Act::Sleep(..) => "Sleep It",
            Act::Inbox => "Open Inbox",
            Act::Ask(..) => "Ask Why",
            Act::Continue(ids) if ids.len() == 1 => "Continue It",
            Act::Continue(_) => "Continue Them",
        }
    }
}

// One message at the window's bottom left, above the sidebar's footer
// (Workspace::render places the stack).
pub struct Toast {
    text: String,
    note: Note,
    act: Option<Act>,
    serial: u64,
    // Held around the toast, so the keys on its action or close button
    // hold it as the pointer does (render_toasts notes `focused`).
    focus: FocusHandle,
    focused: bool,
    // On its way out: drawn while it fades, but it takes no clicks.
    leaving: bool,
    _dismiss: Task<()>,
    // An error's text was just copied: its action reads "copied" until
    // the task puts "copy" back.
    copied: Option<Task<()>>,
}

impl Toast {
    // The offer to continue cut-off turns stays until you take it or close
    // it, as nothing else offers it again (ui/turns.rs): no timer and no
    // newer toast sends it away.
    fn stays(&self) -> bool {
        stays(self.note, self.act.as_ref())
    }

    // A toast with an action (an Undo may be the only way back) or an error
    // is the last a newer toast sends away, so passing word never takes
    // its place.
    fn holds(&self) -> bool {
        self.act.is_some() || self.note == Note::Error
    }

    // `held`: the pointer is over the stack, or swiping a toast.
    fn goes_on_its_own(&self, held: bool) -> bool {
        times_out(held, self.focused, self.leaving, self.stays())
    }
}

// The offer to continue cut-off turns, work under way, which says how it
// went in its place once done, a wait for a process to quit, which goes
// once it quit and kennel looked again, and the offer to open the session
// then.
fn stays(note: Note, act: Option<&Act>) -> bool {
    let waits = matches!(act, Some(Act::StopWaiting(_) | Act::OpenWaited(_)));
    matches!(act, Some(Act::Continue(_))) || waits || note == Note::Busy
}

// Whether a toast's timer may send it away: not under the pointer, not
// holding the keys (an Undo you tabbed to is still there when you press
// it), not already going and not one that stays.
fn times_out(hovered: bool, focused: bool, leaving: bool, stays: bool) -> bool {
    !hovered && !focused && !leaving && !stays
}

// A frame's look at whether a toast holds the keys (`focused`), noted in
// its `was`. True when its timer starts over: the keys just left a toast
// that is neither under the pointer nor already going.
fn keys_moved(was: &mut bool, focused: bool, leaving: bool, hovered: bool) -> bool {
    if focused == *was {
        return false;
    }
    *was = focused;
    !focused && !leaving && !hovered
}

// What pushed_out needs to know of a toast on screen.
#[derive(Clone, Copy)]
struct Showing {
    serial: u64,
    stays: bool,
    holds: bool,
}

// With more than MOST ordinary toasts showing, oldest first, the one a new
// toast sends on its way: the oldest that neither stays nor holds, or if
// every one holds, the oldest that doesn't stay. The new toast is last and
// is never the one, or it would flash in and straight out again.
fn pushed_out(showing: &[Showing]) -> Option<u64> {
    let ordinary: Vec<&Showing> = showing.iter().filter(|s| !s.stays).collect();
    if ordinary.len() <= MOST {
        return None;
    }
    let older = &ordinary[..ordinary.len() - 1];
    older
        .iter()
        .find(|s| !s.holds)
        .or(older.first())
        .map(|s| s.serial)
}

// Whether a new toast updates the newest one where it is instead of
// stacking, each given as its text, note and action: the same words again
// offering the same thing, or newer passing word after passing word.
// Passing word that offers something, like "Continue In…" for a stopped tab
// (hand_off.rs), neither takes another's place nor gives up its own, or
// its button would vanish or act on the wrong tab. Two untitled tabs in one
// folder are named alike, so their offers can read the same. Tabs put to
// sleep take the place of a toast that offered to wake some of them, as
// memory running low sleeps one more (tight.rs): the new button wakes
// those too.
fn merges(last: (&str, Note, Option<&Act>), new: (&str, Note, Option<&Act>)) -> bool {
    let (last_text, last_note, last_act) = last;
    let (text, note, act) = new;
    let wakes_more = match (last_act, act) {
        (Some(Act::Wake(before)), Some(Act::Wake(now))) => before.iter().all(|id| now.contains(id)),
        _ => false,
    };
    (last_text == text && same_act(last_act, act))
        || (note == Note::Info && last_note == Note::Info && last_act.is_none() && act.is_none())
        || (note == Note::Slept && last_note == Note::Slept && wakes_more)
}

// Whether two actions do the same thing, so one button can stand for both.
fn same_act(a: Option<&Act>, b: Option<&Act>) -> bool {
    match (a, b) {
        (None, None) | (Some(Act::Inbox), Some(Act::Inbox)) => true,
        (Some(Act::HandOff(a)), Some(Act::HandOff(b))) => a == b,
        (Some(Act::ContinueOn(a, p, d)), Some(Act::ContinueOn(b, q, e))) => (a, p, d) == (b, q, e),
        (Some(Act::Sleep(a, p)), Some(Act::Sleep(b, q))) => (a, p) == (b, q),
        _ => false,
    }
}

// The stack, oldest first, so the newest is drawn in front where the eye
// already is.
#[derive(Default)]
pub struct Toasts {
    list: Vec<Toast>,
    serial: u64,
    // Each toast's height as last laid out whole, by serial, which places
    // the ones above it once the stack fans out. Written after layout
    // (render_toasts), and not while the toast in front cuts it short.
    heights: Rc<RefCell<HashMap<u64, f32>>>,
    // The stack's width as last laid out, how far a swiped toast goes.
    width: Rc<Cell<f32>>,
    // Where each toast was last laid out, by serial, for tests that point
    // at it.
    #[cfg(test)]
    placed: Rc<RefCell<HashMap<u64, Bounds<Pixels>>>>,
    // The pointer is over the stack or one of its close badges, which fans
    // it out and holds every toast in it.
    hovered: bool,
    // Which of the two it is over, each told by its own hover: the stack,
    // or the badge of the toast with this serial.
    on_stack: bool,
    on_badge: Option<u64>,
    // A press on a toast, which becomes a swipe once it moves.
    swipe: Option<Swipe>,
    // The toast a swipe just let go of: the click that ends the press on
    // one of its buttons is no click.
    swiped: Option<u64>,
    // KENNEL_DEMO's toast-fan: the stack stays fanned out with no pointer.
    #[cfg(debug_assertions)]
    fan_held: bool,
    // KENNEL_DEMO's toast-hover: the newest toast as under the pointer,
    // its close badge showing.
    #[cfg(debug_assertions)]
    hover_held: bool,
    // The window is in the background, so no toast goes on a timer.
    away: bool,
    // What kennel could not save last time it tried (Workspace::saved).
    failing: Vec<Saving>,
    // The last news about a tab said to a screen reader (speak_news), how
    // urgently, and how many have been, which names its node: the same
    // words again are a new node, and said again.
    said: Option<(String, accesskit::Live)>,
    spoken: u64,
    // What each tab last said that way, so the same news is held back for
    // notify's gap, as a notification would be.
    pub(super) heard: Shown,
}

// Where a toast stands in the stack: px above its bottom, how far back it
// is (0 in front, a step for each toast in front of it), and the height the
// one in front cuts it to, if it does.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Place {
    y: f32,
    depth: f32,
    cut: Option<f32>,
}

// The stack's places, newest first, given each toast's height in that
// order. Folded, the newest stands in front and each older one peeks out
// above it, as tall as it and a step further back, up to PEEKS_TOAST of
// them; the rest wait behind, out of sight. Fanned out, every toast
// stands whole in its own place, the newest lowest.
fn stack(heights: &[f32], fanned: bool) -> Vec<Place> {
    let front = heights.first().copied().unwrap_or(H_TOAST);
    let mut y = 0.;
    let mut places = Vec::with_capacity(heights.len());
    for (back, &height) in heights.iter().enumerate() {
        places.push(if fanned || back == 0 {
            let place = Place {
                y,
                depth: 0.,
                cut: None,
            };
            y += height + S8;
            place
        } else {
            Place {
                y: back.min(PEEKS_TOAST) as f32 * PEEK_TOAST,
                depth: back.min(PEEKS_TOAST + 1) as f32,
                cut: Some(front),
            }
        });
    }
    places
}

// How tall the stack stands, which is also where the pointer holds it.
fn stack_height(heights: &[f32], fanned: bool) -> f32 {
    let Some(&front) = heights.first() else {
        return 0.;
    };
    if fanned {
        heights.iter().sum::<f32>() + S8 * (heights.len() - 1) as f32
    } else {
        front + (heights.len() - 1).min(PEEKS_TOAST) as f32 * PEEK_TOAST
    }
}

// How far a toast `depth` steps back is tinted from the toast's plane
// toward the sidebar's: DIM_TOAST a step, as paper further back in the
// stack's shade. Its fill stays opaque, so the sidebar's rows never show
// through it.
fn recede(depth: f32) -> f32 {
    DIM_TOAST * depth.clamp(0., PEEKS_TOAST as f32)
}

// How opaque a toast `depth` steps back is drawn: whole while it peeks,
// and the one past the last that peeks fades out of sight.
fn fade(depth: f32) -> f32 {
    (PEEKS_TOAST as f32 + 1. - depth).clamp(0., 1.)
}

// Where a swiped toast is drawn for the pointer `dx` px from where it was
// pressed. Toward the window's edge it follows the pointer; the other way,
// where it can't go, it gives a little and more grudgingly the further the
// pointer goes, never past PULL_TOAST.
fn follow(dx: f32) -> f32 {
    if dx <= 0. {
        dx
    } else {
        PULL_TOAST * (1. - (-dx / PULL_TOAST).exp())
    }
}

// Whether a swipe let go `offset` px out at `velocity` px a second sends
// the toast away: far enough out, or flung toward the edge.
fn throws(offset: f32, velocity: f32) -> bool {
    offset <= -SWIPE_TOAST || (velocity <= -FLICK_TOAST && offset < -SLOP_TOAST)
}

// A press on a toast, in design px across the window.
#[derive(Clone, Copy, Debug)]
struct Swipe {
    serial: u64,
    from: f32,
    // Where the toast is drawn now, from follow.
    offset: f32,
    // Past SLOP_TOAST: a swipe, no longer a click.
    moved: bool,
    // The last move's offset and when it came, for the velocity.
    last: (f32, Instant),
    velocity: f32,
}

// A move older than this when the swipe is let go means the pointer had
// stopped: no flick.
const STILL: Duration = Duration::from_millis(80);

impl Swipe {
    fn new(serial: u64, from: f32, now: Instant) -> Swipe {
        Swipe {
            serial,
            from,
            offset: 0.,
            moved: false,
            last: (0., now),
            velocity: 0.,
        }
    }

    fn to(&mut self, x: f32, now: Instant) {
        let dx = x - self.from;
        if !self.moved && dx.abs() < SLOP_TOAST {
            return;
        }
        self.moved = true;
        self.offset = follow(dx);
        let secs = now.saturating_duration_since(self.last.1).as_secs_f32();
        if secs > 0. {
            let now_velocity = (self.offset - self.last.0) / secs;
            // Smoothed, so one jittery move doesn't read as a flick.
            self.velocity = 0.6 * now_velocity + 0.4 * self.velocity;
        }
        self.last = (self.offset, now);
    }

    // The velocity when let go at `now`.
    fn release_velocity(&self, now: Instant) -> f32 {
        if now.saturating_duration_since(self.last.1) > STILL {
            0.
        } else {
            self.velocity
        }
    }
}

// The serials of the toasts that stand in the stack, newest (the one in
// front) first, given each as its serial and whether it is on its way out.
fn standing(list: &[(u64, bool)]) -> Vec<u64> {
    (list.iter().rev())
        .filter(|(_, leaving)| !leaving)
        .map(|(serial, _)| *serial)
        .collect()
}

// What kennel writes to its state folder as you go: on a full disk every
// change fails the same way, so a toast says so once, and once more when
// saving works again.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Saving {
    Tabs,
    Closed,
}

impl Saving {
    fn failed(self, why: &str) -> String {
        match self {
            Saving::Tabs => format!(
                "Couldn't save your tabs. {why}, so changes since then won't be there after a restart."
            ),
            Saving::Closed => format!(
                "Couldn't save closed tabs. {why}, so tabs closed since then can't be reopened after a restart."
            ),
        }
    }

    fn again(self) -> &'static str {
        match self {
            Saving::Tabs => "Saved your tabs again",
            Saving::Closed => "Saved closed tabs again",
        }
    }
}

// What a save's result shows, given whether the last one of the same kind
// failed: an error only when it starts failing, a word when it works again.
fn save_news(what: Saving, result: &std::io::Result<()>, failing: bool) -> Option<(Note, String)> {
    match (result, failing) {
        (Err(err), false) => Some((Note::Error, what.failed(&io_words(err)))),
        (Ok(()), true) => Some((Note::Done, what.again().to_string())),
        _ => None,
    }
}

impl Toasts {
    // What the toasts up now say, oldest first.
    #[cfg(test)]
    pub(super) fn texts(&self) -> Vec<&str> {
        self.list.iter().map(|t| t.text.as_str()).collect()
    }

    // The toasts not on their way out.
    #[cfg(test)]
    pub(super) fn standing_texts(&self) -> Vec<String> {
        let standing = self.list.iter().filter(|t| !t.leaving);
        standing.map(|t| t.text.clone()).collect()
    }

    // Under the pointer, or a toast in it pressed: no timer sends one away.
    fn held(&self) -> bool {
        self.hovered || self.swipe.is_some()
    }

    // Every toast stands in its own place: the pointer is over the stack,
    // a toast in it is being swiped, or the keys are on one, so what they
    // are on can be read.
    fn fanned(&self) -> bool {
        #[cfg(debug_assertions)]
        if self.fan_held {
            return true;
        }
        self.hovered
            || self.swipe.is_some_and(|s| s.moved)
            || (self.list.iter()).any(|t| t.focused && !t.leaving)
    }
}

impl Workspace {
    // Says once that a save failed, and when one works again.
    pub(super) fn saved(
        &mut self,
        what: Saving,
        result: std::io::Result<()>,
        cx: &mut Context<Workspace>,
    ) {
        let failing = self.toasts.failing.contains(&what);
        let news = save_news(what, &result, failing);
        self.toasts.failing.retain(|w| *w != what);
        if result.is_err() {
            self.toasts.failing.push(what);
        }
        if let Some((note, text)) = news {
            self.notice(note, text, None, cx);
        }
    }

    pub(super) fn toast(&mut self, text: String, error: bool, cx: &mut Context<Workspace>) {
        let note = if error { Note::Error } else { Note::Info };
        self.notice(note, text, None, cx);
    }

    pub(super) fn done(&mut self, text: String, cx: &mut Context<Workspace>) {
        self.notice(Note::Done, text, None, cx);
    }

    // Says what it starts doing at once, and returns the toast's serial
    // for notice_replacing to say how it went.
    pub(super) fn busy(&mut self, text: String, cx: &mut Context<Workspace>) -> u64 {
        self.post(Note::Busy, text, None, cx)
    }

    // The toast `serial` says something new in its place, with its timer
    // starting now; one closed meanwhile is a new toast.
    pub(super) fn notice_replacing(
        &mut self,
        serial: u64,
        note: Note,
        text: String,
        cx: &mut Context<Workspace>,
    ) {
        let Some(toast) = (self.toasts.list.iter_mut()).find(|t| t.serial == serial && !t.leaving)
        else {
            self.notice(note, text, None, cx);
            return;
        };
        toast.text = text;
        toast.note = note;
        toast.act = None;
        toast._dismiss = dismiss_later(serial, note, cx);
        cx.notify();
    }

    // Says a tab's news to a screen reader in the window, as a toast's
    // words are, when no notification went for it (send_news): it started
    // waiting on you, finished or stopped on an error. Only while you are
    // in the window, never for a snoozed tab, and the same news again only
    // after notify's gap or once you have looked at the tab, as Shown
    // holds a notification back. `body` is what the notification would
    // have said under the tab's name.
    pub(super) fn speak_news(
        &mut self,
        id: u64,
        news: News,
        body: &str,
        cx: &mut Context<Workspace>,
    ) {
        let Some(live) = spoken_live(news) else {
            return;
        };
        let snoozed = (self.kennel.nudges.snoozed(id, std::time::SystemTime::now())).is_some();
        // As of the last frame: send_news may run inside the window's own
        // update, where it can't be asked.
        if !self.front || snoozed {
            return;
        }
        let Some(tab) = self.kennel.by_id(id) else {
            return;
        };
        let said = format!("{}: {body}", tab.name());
        if self.toasts.heard.claim(id, news, Instant::now()).is_none() {
            return;
        }
        self.toasts.said = Some((said, live));
        self.toasts.spoken += 1;
        cx.notify();
    }

    // A spinner shows in a toast (sync_spin).
    pub(super) fn toast_spins(&self) -> bool {
        (self.toasts.list.iter()).any(|t| t.note == Note::Busy && !t.leaving)
    }

    pub(super) fn notice(
        &mut self,
        note: Note,
        text: String,
        act: Option<Act>,
        cx: &mut Context<Workspace>,
    ) {
        self.post(note, text, act, cx);
    }

    // Returns the serial of the toast that says it: a new one, or the
    // newest it merged into.
    pub(super) fn post(
        &mut self,
        note: Note,
        text: String,
        act: Option<Act>,
        cx: &mut Context<Workspace>,
    ) -> u64 {
        if let Some(last) = self.toasts.list.iter_mut().rev().find(|t| !t.leaving)
            && merges(
                (&last.text, last.note, last.act.as_ref()),
                (&text, note, act.as_ref()),
            )
        {
            last.text = text;
            last.note = note;
            last.act = act;
            last._dismiss = dismiss_later(last.serial, note, cx);
            cx.notify();
            return last.serial;
        }
        self.toasts.serial += 1;
        let serial = self.toasts.serial;
        self.toasts.list.push(Toast {
            text,
            note,
            act,
            serial,
            focus: cx.focus_handle(),
            focused: false,
            leaving: false,
            _dismiss: dismiss_later(serial, note, cx),
            copied: None,
        });
        let mut presence = Presence::new(RISE_TOAST, DROP_TOAST);
        presence.show(self.calm(cx));
        self.fx.toasts.push(ToastFx::new(serial, presence));
        let showing: Vec<Showing> = self
            .toasts
            .list
            .iter()
            .filter(|t| !t.leaving)
            .map(|t| Showing {
                serial: t.serial,
                stays: t.stays(),
                holds: t.holds(),
            })
            .collect();
        if let Some(out) = pushed_out(&showing) {
            self.dismiss_toast(out, cx);
        }
        cx.notify();
        serial
    }

    // The close button or a swipe: a toast that says kennel waits for a
    // process to quit takes its wait with it, so nothing opens unseen.
    pub(super) fn dismiss_by_hand(&mut self, serial: u64, cx: &mut Context<Workspace>) {
        let toast = self.toasts.list.iter().find(|t| t.serial == serial);
        if let Some(Act::StopWaiting(token)) = toast.and_then(|t| t.act.as_ref()) {
            self.stop_waiting(*token);
        }
        self.dismiss_toast(serial, cx);
    }

    pub(super) fn dismiss_toast(&mut self, serial: u64, cx: &mut Context<Workspace>) {
        let calm = self.calm(cx);
        if let Some(toast) = self.toasts.list.iter_mut().find(|t| t.serial == serial) {
            toast.leaving = true;
            toast._dismiss = Task::ready(());
        }
        if let Some(fx) = self.fx.toasts.iter_mut().find(|fx| fx.serial == serial) {
            fx.presence.hide(calm);
        }
        cx.notify();
    }

    // While the window is in the background no toast goes, so an undo is
    // still there when you come back; then each gets its full time again.
    pub(super) fn hold_toasts(&mut self, away: bool, cx: &mut Context<Workspace>) {
        if away == self.toasts.away {
            return;
        }
        self.toasts.away = away;
        if away {
            return;
        }
        let held = self.toasts.held();
        for toast in &mut self.toasts.list {
            if !toast.leaving && !held && !toast.focused {
                toast._dismiss = dismiss_later(toast.serial, toast.note, cx);
            }
        }
    }

    // The pointer came onto the stack or left it. Leaving gives every toast
    // its full time again, as each was held while it was there.
    fn hover_stack(&mut self, on: bool, cx: &mut Context<Workspace>) {
        self.toasts.on_stack = on;
        self.note_hover(cx);
    }

    // The pointer came onto or left a close badge, whose outer part is
    // past the stack's edges: on its way there the stack stays fanned out
    // under it.
    fn hover_badge(&mut self, serial: u64, on: bool, cx: &mut Context<Workspace>) {
        if on {
            self.toasts.on_badge = Some(serial);
        } else if self.toasts.on_badge == Some(serial) {
            self.toasts.on_badge = None;
        }
        self.note_hover(cx);
    }

    fn note_hover(&mut self, cx: &mut Context<Workspace>) {
        let hovered = self.toasts.on_stack || self.toasts.on_badge.is_some();
        if hovered == self.toasts.hovered {
            return;
        }
        self.toasts.hovered = hovered;
        if !hovered {
            self.restart_toasts(cx);
        }
        cx.notify();
    }

    // Each toast not held otherwise starts its time again.
    fn restart_toasts(&mut self, cx: &mut Context<Workspace>) {
        if self.toasts.held() {
            return;
        }
        for toast in &mut self.toasts.list {
            if !toast.leaving && !toast.focused {
                toast._dismiss = dismiss_later(toast.serial, toast.note, cx);
            }
        }
    }

    // A press on toast `serial` at `x`, which may become a swipe. Drawing
    // again puts the watch on the pointer (swipe_watch).
    fn press_toast(&mut self, serial: u64, x: f32, cx: &mut Context<Workspace>) {
        self.toasts.swiped = None;
        self.toasts.swipe = Some(Swipe::new(serial, x, Instant::now()));
        cx.notify();
    }

    // The pointer moved with the press still down (`held`) to `x`: the
    // toast follows it. Without the button the press was let go somewhere
    // its release didn't reach.
    fn swipe_to(&mut self, x: f32, held: bool, cx: &mut Context<Workspace>) {
        if !held {
            self.let_go_toast(cx);
            return;
        }
        let Some(swipe) = &mut self.toasts.swipe else {
            return;
        };
        swipe.to(x, Instant::now());
        let (serial, offset) = (swipe.serial, swipe.offset);
        if !swipe.moved {
            return;
        }
        if let Some(fx) = self.fx.toasts.iter_mut().find(|fx| fx.serial == serial) {
            fx.swipe.set_target(offset);
            fx.swipe.snap();
        }
        // Moving also fans the stack out, as the pointer may now leave it.
        cx.notify();
    }

    // The press is let go: far or fast enough out, the toast is thrown the
    // rest of the way; short of that it springs back into its place.
    fn let_go_toast(&mut self, cx: &mut Context<Workspace>) {
        let Some(swipe) = self.toasts.swipe.take() else {
            return;
        };
        if !swipe.moved {
            self.restart_toasts(cx);
            return;
        }
        self.toasts.swiped = Some(swipe.serial);
        let velocity = swipe.release_velocity(Instant::now());
        if throws(swipe.offset, velocity) {
            self.throw_toast(swipe.serial, velocity, cx);
        } else {
            let calm = self.calm(cx);
            if let Some(fx) = (self.fx.toasts.iter_mut()).find(|fx| fx.serial == swipe.serial) {
                fx.swipe.set_target(0.);
                fx.swipe.launch(velocity);
                if calm {
                    fx.swipe.snap();
                }
            }
        }
        self.restart_toasts(cx);
        cx.notify();
    }

    // A swiped toast goes on out past the window's edge, from where it was
    // let go and as fast; under reduced motion it is just gone.
    pub(super) fn throw_toast(&mut self, serial: u64, velocity: f32, cx: &mut Context<Workspace>) {
        let calm = self.calm(cx);
        let out = -(self.toasts.width.get().max(H_TOAST) + S12);
        let toast = self.toasts.list.iter().find(|t| t.serial == serial);
        if let Some(Act::StopWaiting(token)) = toast.and_then(|t| t.act.as_ref()) {
            self.stop_waiting(*token);
        }
        if let Some(toast) = self.toasts.list.iter_mut().find(|t| t.serial == serial) {
            toast.leaving = true;
            toast._dismiss = Task::ready(());
        }
        if let Some(fx) = self.fx.toasts.iter_mut().find(|fx| fx.serial == serial) {
            fx.thrown = true;
            fx.swipe.set_target(out);
            fx.swipe.launch(velocity.min(0.));
            if calm {
                fx.swipe.snap();
            }
        }
        cx.notify();
    }

    // The click that ends a swipe on a toast's button is no click. A key
    // press never ended a swipe, so it always acts, even on a toast that
    // was swiped and sprang back.
    fn swipe_ate_click(&self, serial: u64, keyboard: bool) -> bool {
        !keyboard && self.toasts.swiped == Some(serial)
    }

    // KENNEL_DEMO's toast-fan: the stack fanned out as under the pointer.
    #[cfg(debug_assertions)]
    pub(super) fn fan_toasts(&mut self, cx: &mut Context<Workspace>) {
        self.toasts.fan_held = true;
        cx.notify();
    }

    // KENNEL_DEMO's toast-hover: the stack fanned out with the pointer on
    // its newest toast.
    #[cfg(debug_assertions)]
    pub(super) fn hover_newest_toast(&mut self, cx: &mut Context<Workspace>) {
        self.toasts.fan_held = true;
        self.toasts.hover_held = true;
        cx.notify();
    }

    // KENNEL_DEMO's toast-swipe=PX: the newest toast held `dx` px along
    // its swipe, as a pointer would hold it.
    #[cfg(debug_assertions)]
    pub(super) fn swipe_newest_toast(&mut self, dx: f32, cx: &mut Context<Workspace>) {
        let Some(serial) = self
            .toasts
            .list
            .iter()
            .rev()
            .find(|t| !t.leaving)
            .map(|t| t.serial)
        else {
            return;
        };
        let offset = follow(dx);
        if let Some(fx) = self.fx.toasts.iter_mut().find(|fx| fx.serial == serial) {
            fx.swipe.set_target(offset);
            fx.swipe.snap();
        }
        cx.notify();
    }

    #[cfg(debug_assertions)]
    pub(super) fn dismiss_newest_toast(&mut self, cx: &mut Context<Workspace>) {
        let newest = self.toasts.list.iter().rev().find(|t| !t.leaving);
        if let Some(serial) = newest.map(|t| t.serial) {
            self.dismiss_toast(serial, cx);
        }
    }

    #[cfg(debug_assertions)]
    pub(super) fn copy_newest_toast(&mut self, cx: &mut Context<Workspace>) {
        let newest = self.toasts.list.iter().rev().find(|t| !t.leaving);
        if let Some(serial) = newest.map(|t| t.serial) {
            self.copy_toast(serial, cx);
        }
    }

    // The keys on the newest toast's first button, as tab would put them
    // there, where they hold it (times_out). The focus-controls key goes
    // there first while a toast is up (keyboard.rs), since a toast would
    // be gone before tab got to it through the sidebar. Whether one took
    // them. KENNEL_DEMO's toast-focus too.
    pub(super) fn focus_newest_toast(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> bool {
        let Some(toast) = self.toasts.list.iter().rev().find(|t| !t.leaving) else {
            return false;
        };
        window.focus(&toast.focus, cx);
        window.focus_next(cx);
        let took = toast.focus.contains_focused(window, cx);
        cx.notify();
        took
    }

    // The keys are on one of the toasts' buttons.
    pub(super) fn keys_on_toast(&self, window: &Window, cx: &App) -> bool {
        (self.toasts.list.iter()).any(|t| t.focus.contains_focused(window, cx))
    }

    // KENNEL_DEMO's toast-act: a click on the newest toast's action.
    #[cfg(debug_assertions)]
    pub(super) fn act_newest(&mut self, window: &mut Window, cx: &mut Context<Workspace>) {
        if let Some(serial) = self.toasts.list.last().map(|t| t.serial) {
            self.act(serial, window, cx);
        }
    }

    fn act(&mut self, serial: u64, window: &mut Window, cx: &mut Context<Workspace>) {
        let act = self
            .toasts
            .list
            .iter()
            .find(|t| t.serial == serial)
            .and_then(|t| t.act.clone());
        self.dismiss_toast(serial, cx);
        match act {
            Some(Act::Reopen(closed)) => {
                for (at, cwd) in closed {
                    let index = self
                        .kennel
                        .closed
                        .iter()
                        .position(|c| c.at == at && c.tab.cwd == cwd);
                    if let Some(index) = index {
                        self.reopen_closed(index, window, cx);
                    }
                }
            }
            Some(Act::Wake(ids)) => self.wake_all(&ids, window, cx),
            Some(Act::Sleep(id, pid)) => self.sleep_runaway(id, pid, window, cx),
            Some(Act::Unpick(ids)) => self.unpick(ids, window, cx),
            Some(Act::Settings(section)) => {
                if self.overlay.is_some() {
                    self.close_overlay(window, cx);
                }
                self.open_settings_at(section, window, cx);
            }
            Some(Act::Undelete(undo)) => {
                let (before, after) = *undo;
                self.undelete_folder(&before, &after, cx);
            }
            Some(Act::Continue(ids)) => self.continue_cut_off(ids, window, cx),
            Some(Act::StopWaiting(token)) => self.stop_waiting(token),
            Some(Act::OpenWaited(session)) => self.open_waited(*session, window, cx),
            Some(Act::HandOff(id)) => {
                if self.overlay.is_some() {
                    self.close_overlay(window, cx);
                }
                self.hand_off_tab(id, window, cx);
            }
            Some(Act::ContinueOn(id, provider, dir)) => {
                if self.overlay.is_some() {
                    self.close_overlay(window, cx);
                }
                self.hand_off_tab_on(id, Some((provider, dir)), window, cx);
            }
            Some(Act::Ask(session, text)) => self.ask_why(&session, text, cx),
            Some(Act::Unrestore(undo)) => {
                let (folder, name, done) = *undo;
                self.undo_restore(folder, name, done, cx);
            }
            Some(Act::Timeline(id, snapshot)) => {
                if self.overlay.is_some() {
                    self.close_overlay(window, cx);
                }
                self.open_timeline_at(id, snapshot, window, cx);
            }
            Some(Act::Compare(folder)) => {
                if self.overlay.is_some() {
                    self.close_overlay(window, cx);
                }
                self.open_race(folder, window, cx);
            }
            // A click always answers: whatever else is open gives way.
            Some(Act::Inbox)
                if !matches!(self.overlay, Some(super::workspace::Overlay::Inbox(_))) =>
            {
                if self.overlay.is_some() {
                    self.close_overlay(window, cx);
                }
                self.open_inbox(window, cx);
            }
            Some(Act::Inbox) | None => {}
        }
    }

    // An error's whole text goes to the clipboard, to paste into an issue
    // or a search. The toast stays, and says so where you clicked.
    fn copy_toast(&mut self, serial: u64, cx: &mut Context<Workspace>) {
        let Some(toast) = self.toasts.list.iter_mut().find(|t| t.serial == serial) else {
            return;
        };
        cx.write_to_clipboard(ClipboardItem::new_string(toast.text.clone()));
        toast.copied = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(COPIED).await;
            let _ = this.update(cx, |this, cx| {
                if let Some(toast) = this.toasts.list.iter_mut().find(|t| t.serial == serial) {
                    toast.copied = None;
                    cx.notify();
                }
            });
        }));
        cx.notify();
    }

    // The stack, or None with nothing to say. Toasts whose way out is over
    // are let go here. Each toast is placed by its springs (place_toasts);
    // the heights it is placed by are measured once laid out whole, and a
    // change draws again so the places follow.
    pub(super) fn render_toasts(
        &mut self,
        t: &Tokens,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> Option<Stateful<Div>> {
        let fx = &self.fx.toasts;
        self.toasts.list.retain(|toast| {
            !toast.leaving
                || fx
                    .iter()
                    .any(|fx| fx.serial == toast.serial && fx.visible())
        });
        let serials: Vec<u64> = self.toasts.list.iter().map(|t| t.serial).collect();
        self.toasts
            .heights
            .borrow_mut()
            .retain(|serial, _| serials.contains(serial));
        let standing = self.toasts.list.iter().any(|t| !t.leaving);
        if !standing {
            // No hover ends on a stack that is no longer there.
            self.toasts.hovered = false;
            self.toasts.on_stack = false;
            self.toasts.on_badge = None;
            self.toasts.swipe = None;
        }
        // A badge that went (its toast is leaving) tells no one the pointer
        // left it, so the stack stops counting it here.
        if let Some(serial) = self.toasts.on_badge
            && !(self.toasts.list.iter()).any(|t| t.serial == serial && !t.leaving)
        {
            self.toasts.on_badge = None;
            self.note_hover(cx);
        }
        if serials.is_empty() && self.toasts.said.is_none() {
            return None;
        }
        self.note_toast_focus(window, cx);
        let height = self.place_toasts(window, cx);
        let width = self.toasts.width.get();
        let mut whole = Vec::with_capacity(serials.len());
        #[cfg(debug_assertions)]
        let pointed = (self.toasts.list.iter().rev())
            .find(|t| !t.leaving && self.toasts.hover_held)
            .map(|t| t.serial);
        #[cfg(not(debug_assertions))]
        let pointed: Option<u64> = None;
        let toasts: Vec<AnyElement> = self
            .toasts
            .list
            .iter()
            .map(|toast| {
                let fx = self.fx.toasts.iter().find(|fx| fx.serial == toast.serial);
                let look = fx.map_or(Look::FRONT, |fx| Look {
                    opacity: fx.presence.opacity(),
                    bottom: fx.slot.map_or(0., |slot| slot.value) - fx.presence.offset(),
                    depth: fx.depth.value,
                    height: fx.tall.map(|tall| tall.value),
                    swipe: fx.swipe.value,
                });
                whole.push(look.height.is_none());
                render_toast(toast, look, width, pointed == Some(toast.serial), t, cx)
            })
            .collect();
        let heights = self.toasts.heights.clone();
        let widths = self.toasts.width.clone();
        #[cfg(test)]
        let placed = self.toasts.placed.clone();
        let me = cx.entity_id();
        let watch = self.toasts.swipe.is_some().then(|| swipe_watch(cx));
        let said = self
            .toasts
            .said
            .clone()
            .map(|said| (self.toasts.spoken, said));
        Some(
            div()
                .relative()
                .w_full()
                .h(px(height))
                .children(toasts)
                .children(watch)
                .on_children_prepainted(move |bounds, window, _| {
                    #[cfg(test)]
                    {
                        let mut placed = placed.borrow_mut();
                        *placed = serials
                            .iter()
                            .copied()
                            .zip(bounds.iter().copied())
                            .collect();
                    }
                    let mut known = heights.borrow_mut();
                    let mut changed = false;
                    for ((serial, whole), bounds) in serials.iter().zip(&whole).zip(&bounds) {
                        if !whole {
                            continue;
                        }
                        let height = design(bounds.size.height);
                        changed |= known.insert(*serial, height) != Some(height);
                    }
                    let width = (bounds.iter().take(serials.len()))
                        .map(|b| design(b.size.width))
                        .fold(0., f32::max);
                    if width > 0. {
                        widths.set(width);
                    }
                    if changed {
                        window.on_next_frame(move |_, cx| cx.notify(me));
                    }
                })
                .id("toasts")
                .role(Role::Group)
                .aria_label("Notifications")
                // A tab's news that no toast says reaches a screen reader
                // as a status line nobody sees. Its node stays until the
                // next, so moving through the window finds the last.
                .when_some(said, |el, (spoken, (text, live))| {
                    el.a11y_synthetic_children(move |nodes| {
                        let mut node = accesskit::Node::new(Role::Status);
                        live_text(&mut node, &text, live);
                        let id = nodes.synthetic_node_id(("said", spoken));
                        nodes.push_child(id, node);
                    })
                })
                // The stack as a whole is under the pointer, gaps and all,
                // so moving from one toast to the next keeps it fanned out.
                // The close badges reach past its edges and count as it too
                // (close_badge), so nothing else around the stack does.
                .when(standing, |el| {
                    el.occlude()
                        .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                            this.hover_stack(*hovered, cx);
                        }))
                }),
        )
    }

    // Which toast holds the keys, read as each frame is drawn (a focus
    // change draws one). A toast the keys just left gets its full time
    // again, as one the pointer just left does.
    fn note_toast_focus(&mut self, window: &Window, cx: &mut Context<Workspace>) {
        let held = self.toasts.held();
        for toast in &mut self.toasts.list {
            let focused = toast.focus.contains_focused(window, cx);
            if keys_moved(&mut toast.focused, focused, toast.leaving, held) {
                toast._dismiss = dismiss_later(toast.serial, toast.note, cx);
            }
        }
    }

    // Each standing toast's place in the stack (stack): its slot, its depth
    // and whether the one in front cuts it short, each gliding there. A
    // leaving toast keeps where it was while it fades or is swiped out, and
    // the ones behind it move up. Returns how tall the stack stands.
    fn place_toasts(&mut self, window: &mut Window, cx: &App) -> f32 {
        let calm = self.calm(cx);
        let fanned = self.toasts.fanned();
        let heights = self.toasts.heights.borrow();
        let list: Vec<(u64, bool)> = (self.toasts.list.iter())
            .map(|t| (t.serial, t.leaving))
            .collect();
        let standing = standing(&list);
        let natural: Vec<f32> = (standing.iter())
            .map(|serial| heights.get(serial).copied().unwrap_or(H_TOAST))
            .collect();
        for ((serial, place), natural) in standing.iter().zip(stack(&natural, fanned)).zip(&natural)
        {
            let Some(fx) = self.fx.toasts.iter_mut().find(|fx| fx.serial == *serial) else {
                continue;
            };
            let slot = fx
                .slot
                .get_or_insert_with(|| Spring::new(place.y, RISE, 1.));
            slot.set_target(place.y);
            fx.depth.set_target(place.depth);
            match place.cut {
                Some(cut) => {
                    let tall = fx
                        .tall
                        .get_or_insert_with(|| Spring::new(*natural, RISE, 1.));
                    tall.set_target(cut);
                }
                // Whole again once it has grown back.
                None => {
                    if let Some(tall) = &mut fx.tall {
                        tall.set_target(*natural);
                        if calm || tall.is_settled() {
                            fx.tall = None;
                        }
                    }
                }
            }
            if calm {
                slot.snap();
                fx.depth.snap();
                if let Some(tall) = &mut fx.tall {
                    tall.snap();
                }
            }
        }
        let moving = self.fx.toasts.iter().any(|fx| {
            fx.slot.is_some_and(|slot| !slot.is_settled())
                || !fx.depth.is_settled()
                || fx.tall.is_some_and(|tall| !tall.is_settled())
                || !fx.swipe.is_settled()
        });
        if moving {
            window.request_animation_frame();
        }
        stack_height(&natural, fanned)
    }
}

// How a toast is drawn this frame, from its springs (ToastFx).
#[derive(Clone, Copy)]
struct Look {
    opacity: f32,
    // Px above the stack's bottom.
    bottom: f32,
    depth: f32,
    // Cut to this height by the toast in front, or None when whole.
    height: Option<f32>,
    // Px it is swiped sideways, toward the window's edge below 0.
    swipe: f32,
}

impl Look {
    const FRONT: Look = Look {
        opacity: 1.,
        bottom: 0.,
        depth: 0.,
        height: None,
        swipe: 0.,
    };
}

// While a toast is pressed, the pointer's moves and its release, wherever
// they happen: the toast follows the pointer even off the stack.
fn swipe_watch(cx: &mut Context<Workspace>) -> AnyElement {
    let this = cx.entity().downgrade();
    canvas(
        |_, _, _| {},
        move |_, _, window, _| {
            let moves = this.clone();
            window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| {
                if phase == DispatchPhase::Capture {
                    let held = e.pressed_button == Some(MouseButton::Left);
                    let x = design(e.position.x);
                    let _ = moves.update(cx, |this, cx| this.swipe_to(x, held, cx));
                }
            });
            let ups = this.clone();
            window.on_mouse_event(move |e: &MouseUpEvent, phase, _, cx| {
                if phase == DispatchPhase::Capture && e.button == MouseButton::Left {
                    let _ = ups.update(cx, |this, cx| this.let_go_toast(cx));
                }
            });
        },
    )
    .absolute()
    .size_0()
    .into_any_element()
}

// Where a toast's words start, past its mark.
const TEXT_INDENT: f32 = ICON + S8;

// A toast's insides. The first line holds the mark, the lead and the
// action, which hangs into the padding (action_hang); what follows runs under it, from the
// lead's edge to the toast's, so a toast with an action wraps its words as
// widely as one without (beside the button, a cut-off turn's toast was a
// column of a word or two a line). The close button is no part of it: it
// sits on the toast's corner (close_badge), so nothing here moves when it
// shows.
fn toast_face(
    mark: AnyElement,
    lead: AnyElement,
    action: Option<AnyElement>,
    rest: Option<AnyElement>,
) -> Div {
    let first_line = div()
        .flex()
        .items_start()
        .gap(px(S8))
        .child(div().flex_none().child(mark))
        .child(div().flex_1().min_w_0().child(lead))
        .children(action);
    div()
        .flex()
        .flex_col()
        .gap(px(S2))
        .min_h(px(H_TOAST))
        .p(px(S12))
        .child(first_line)
        .children(rest.map(|rest| div().pl(px(TEXT_INDENT)).child(rest)))
}

// How far the close badge reaches past the toast's top and left edges: its
// center sits on the rounded corner's curve, where the eye puts the corner.
fn badge_overhang() -> f32 {
    H_BADGE / 2. - R_LG * (1. - std::f32::consts::FRAC_1_SQRT_2)
}

// The close button, a round badge on the toast's top left corner, outside
// the flow, as the system's notifications have it. It shows while the
// pointer is on the toast or on the badge itself (part of it is outside
// the toast), and with the keys on it, when it also wears the ring. The
// pointer on it is on the stack too, so moving onto its outer part never
// folds the stack away under it; nothing else past the stack's edges is.
fn close_badge(
    serial: u64,
    leaving: bool,
    t: &Tokens,
    cx: &mut Context<Workspace>,
) -> Stateful<Div> {
    let shadow = ring(None, t);
    let (edge, lit) = (t.border_strong, t.text_primary);
    let out = px(-badge_overhang());
    keyable(
        div().id(("toast-close", serial)),
        Role::Button,
        "Dismiss",
        move |s| s.opacity(1.).shadow(shadow),
    )
    .absolute()
    .top(out)
    .left(out)
    .size(px(H_BADGE))
    .flex()
    .items_center()
    .justify_center()
    .rounded_full()
    .border_1()
    .border_color(t.border)
    .bg(t.overlay)
    .opacity(0.)
    .group_hover(TOAST, |s| s.opacity(1.))
    .hover(move |s| s.opacity(1.).border_color(edge))
    .group(CLOSE)
    .child(
        icon("icons/close.svg", ICON_XS, t.text_secondary)
            .group_hover(CLOSE, move |s| s.text_color(lit)),
    )
    // A press here is no press on the toast, which would start a swipe.
    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
    // What is under its outer part, past the stack, gets no pointer.
    .occlude()
    .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
        this.hover_badge(serial, *hovered, cx);
    }))
    .when(!leaving, |el| {
        el.on_click(cx.listener(move |this, e: &ClickEvent, _, cx| {
            cx.stop_propagation();
            if !this.swipe_ate_click(serial, e.is_keyboard()) {
                this.dismiss_by_hand(serial, cx);
            }
        }))
    })
}

// How far a toast's button hangs past its first line, above, below and
// to the right: it is centered on the line, so it doesn't make the toast
// taller, and reaches into the right padding as far, so its fill under the
// pointer is as far from the toast's top as from its side.
fn action_hang() -> f32 {
    (Size::Sm.ladder().height - LEAD.metrics().1) / 2.
}

// The action is a quiet button, as a native notification's is: the ghost
// button, with part of the groove its hover fills in showing at rest, so
// it reads as a button and not as more of the toast's words.
fn action_button(label: &'static str, t: &Tokens) -> Stateful<Div> {
    let hang = px(-action_hang());
    button_sized("toast-act", label, Kind::Ghost, Size::Sm, t)
        .bg(resting(t))
        .text_color(resting_text(t))
        .my(hang)
        .mr(hang)
}

// The action's fill at rest: the groove at RESTING_ACTION of its strength.
fn resting(t: &Tokens) -> Hsla {
    t.track.opacity(RESTING_ACTION)
}

// Its label at rest: the secondary text, a little further from the fill
// where the fill would bring it under 4.5:1 (Catppuccin Frappé).
fn resting_text(t: &Tokens) -> Hsla {
    ensure(
        t.text_secondary,
        &[over(resting(t), t.overlay)],
        4.5,
        t.dark,
    )
}

// `width` is the stack's, how far a swipe has to go to have it gone.
// `pointed`: KENNEL_DEMO holds the pointer on it, so its close badge shows.
fn render_toast(
    toast: &Toast,
    look: Look,
    width: f32,
    pointed: bool,
    t: &Tokens,
    cx: &mut Context<Workspace>,
) -> AnyElement {
    let serial = toast.serial;
    let (path, color) = match toast.note {
        Note::Done => ("icons/check.svg", t.ok),
        Note::Info | Note::Busy => ("icons/info.svg", t.text_muted),
        Note::Error => ("icons/circle-alert.svg", t.danger),
        Note::Slept => ("icons/moon.svg", t.text_muted),
        Note::Away => ("icons/inbox.svg", t.text_muted),
        Note::CutOff => ("icons/circle-alert.svg", t.warn),
        Note::Warn => ("icons/circle-alert.svg", t.warn),
    };
    let error = toast.note == Note::Error;
    let (first, rest) = split(&toast.text, error);
    // An error with nothing else to offer offers its own text.
    let copies = error && toast.act.is_none();
    let has_action = toast.act.is_some() || copies;
    // A shortened path shows whole in the tooltip, and so does any toast
    // with an action: beside the button even a short lead can be cut off
    // when the sidebar is narrow.
    let shortened = has_action
        || toast.text.split(' ').any(|word| {
            (word.starts_with("~/") || word.starts_with('/')) && word.chars().count() > PATH_CHARS
        });
    let line = LEAD.metrics().1;
    let step = Size::Sm.ladder();
    let hang = px(-action_hang());
    let action_look = |label: &'static str| action_button(label, t);
    let action = if let Some(act) = &toast.act {
        Some(action_look(act.label()).when(!toast.leaving, |el| {
            el.on_click(cx.listener(move |this, e: &ClickEvent, window, cx| {
                cx.stop_propagation();
                if !this.swipe_ate_click(serial, e.is_keyboard()) {
                    this.act(serial, window, cx);
                }
            }))
        }))
    } else if copies && toast.copied.is_some() {
        // Done: said in place of the button, with a check, for a moment.
        // Not a disabled button, which would read as something you can't
        // do; the same size, so nothing moves.
        Some(
            div()
                .id("toast-copied")
                .flex()
                .flex_none()
                .items_center()
                .gap(px(step.gap))
                .h(px(step.height))
                .my(hang)
                .mr(hang)
                .px(px(step.pad))
                .typ(step.text)
                .text_color(t.text_secondary)
                .child(icon("icons/check.svg", ICON_SM, t.ok))
                .child("Copied"),
        )
    } else if copies {
        Some(action_look("Copy").when(!toast.leaving, |el| {
            el.on_click(cx.listener(move |this, e: &ClickEvent, _, cx| {
                cx.stop_propagation();
                if !this.swipe_ate_click(serial, e.is_keyboard()) {
                    this.copy_toast(serial, cx);
                }
            }))
        }))
    } else {
        None
    };
    // A toast with more to say leads with a medium first line, as a
    // notification's title over its body; one line alone stays regular.
    let lead_type = if rest.is_some() {
        Type::BodyStrong
    } else {
        LEAD
    };
    let lead = prose(first, lead_type, t.text_primary, t).when(has_action, |el| el.truncate());
    // Further back it is narrower and in shade, and what it says fades as it
    // goes behind the one in front, which covers it anyway. Swiped toward
    // the edge it fades as it goes.
    let inset = INSET_TOAST * look.depth;
    let gone = (look.swipe.min(0.).abs() / width.max(H_TOAST)).min(1.);
    let opacity = look.opacity * fade(look.depth) * (1. - gone);
    let fill = mix(t.overlay, t.bg_chrome, recede(look.depth));
    let says = (1. - look.depth).clamp(0., 1.);
    let mark = div()
        .flex()
        .items_center()
        .h(px(line))
        .map(|el| match toast.note {
            Note::Busy => el.child(super::marks::spinner(color).size(px(ICON))),
            _ => el.child(icon(path, ICON, color)),
        })
        .into_any_element();
    let rest = rest.map(|rest| prose(rest, Type::Prose, t.text_secondary, t).into_any_element());
    let row = toast_face(
        mark,
        lead.into_any_element(),
        action.map(IntoElement::into_any_element),
        rest,
    )
    .opacity(says);
    let close = close_badge(serial, toast.leaving, t, cx)
        .when(pointed, |el| el.opacity(1.))
        .when(says < 1., |el| el.invisible());
    // Each toast is a status line a screen reader says as it shows, and
    // again when its words change in place; an error at once, the rest
    // when it is next quiet. Not on its way out.
    let live = toast_live(toast.note, toast.leaving);
    let words = toast.text.clone();
    div()
        .id(("toast", serial))
        .role(Role::Status)
        .a11y_synthetic_children(move |nodes| live_text(nodes.parent_node(), &words, live))
        .group(TOAST)
        .absolute()
        .left(px(inset + look.swipe))
        .right(px(inset - look.swipe))
        .bottom(px(look.bottom))
        .opacity(opacity)
        .flex_none()
        .rounded(px(R_LG))
        .bg(fill)
        .shadow(t.shadow(Elevation::Popover))
        .when_some(look.height, |el, height| el.h(px(height)).overflow_hidden())
        .child(row)
        .child(close)
        .when(shortened, |el| {
            el.tooltip(tooltip(toast.text.clone(), None))
                .tooltip_show_delay(tooltip_delay())
        })
        // The toast itself is no button: clicking its text to read it, or
        // a path, keeps it. The close button, the action, a swipe and the
        // timer let it go.
        // Tracked only to know when the keys are inside it. A press on its
        // text keeps the keys where they were instead of taking them, and
        // may become a swipe once it moves.
        .track_focus(&toast.focus)
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                window.prevent_default();
                let leaving = (this.toasts.list.iter()).any(|t| t.serial == serial && t.leaving);
                if !leaving {
                    this.press_toast(serial, design(e.position.x), cx);
                }
            }),
        )
        .into_any_element()
}

// The first sentence leads in the body type; the rest follows smaller. An
// error's first clause leads, so "could not save tabs: <why>" reads as a
// heading and its reason. Anything else with a line break leads with the
// line before it, which may be a tab's name with a ". " of its own.
fn split(text: &str, error: bool) -> (&str, Option<&str>) {
    if !error && let Some((lead, rest)) = text.split_once('\n') {
        return (lead, Some(rest.trim()).filter(|r| !r.is_empty()));
    }
    let mut cut: Option<(usize, usize)> = None;
    for sep in [". ", "\n"].into_iter().chain(error.then_some(": ")) {
        if let Some(at) = text.find(sep)
            && cut.is_none_or(|(c, _)| at < c)
        {
            cut = Some((at, sep.len()));
        }
    }
    match cut {
        Some((at, len)) => {
            let rest = text[at + len..].trim();
            (&text[..at], Some(rest).filter(|r| !r.is_empty()))
        }
        None => (text, None),
    }
}

// Hovering the toast or holding the keys on its buttons holds it, and so
// does the window being in the background; leaving, taking the keys away
// or coming back (hold_toasts) starts the clock again.
// A toast that stays (Toast::stays) never goes on its own.
fn dismiss_later(serial: u64, note: Note, cx: &mut Context<Workspace>) -> Task<()> {
    if note == Note::Busy {
        return Task::ready(());
    }
    let wait = if matches!(note, Note::Error | Note::Away | Note::CutOff | Note::Warn) {
        SHOW_ERROR_FOR
    } else {
        SHOW_FOR
    };
    cx.spawn(async move |this, cx| {
        cx.background_executor().timer(wait).await;
        // Someone who goes by the keys alone may be on the way to it
        // (focus-controls), so it stays as long again, once: the keys
        // were used last, and are on the window's buttons or a screen
        // reader is on. Typing in a terminal alone keeps its time.
        let window = this.update(cx, |this, _| this.window).ok().flatten();
        let keys = window.is_some_and(|window| cx.update(|cx| on_the_way(window, cx)));
        if keys {
            cx.background_executor().timer(wait).await;
        }
        let _ = this.update(cx, |this, cx| {
            let still = !this.toasts.away
                && this
                    .toasts
                    .list
                    .iter()
                    .any(|t| t.serial == serial && t.goes_on_its_own(this.toasts.held()));
            if still {
                this.dismiss_toast(serial, cx);
            }
        });
    })
}

// How a toast's status line is said: an error at once, the rest when
// the screen reader is next quiet, and nothing on its way out.
fn toast_live(note: Note, leaving: bool) -> accesskit::Live {
    match note {
        _ if leaving => accesskit::Live::Off,
        Note::Error => accesskit::Live::Assertive,
        _ => accesskit::Live::Polite,
    }
}

// How a tab's news is said in the window (speak_news): an error at once,
// a wait or a finish when it is next quiet. None for the rest, which say
// nothing there.
fn spoken_live(news: News) -> Option<accesskit::Live> {
    match news {
        News::Failed => Some(accesskit::Live::Assertive),
        News::Waiting | News::Finished => Some(accesskit::Live::Polite),
        _ => None,
    }
}

// A live status line's words, as both its name and its value: VoiceOver
// says a live node's value, while Narrator and Orca say only a node that
// has a name, which for a status comes from its label alone.
fn live_text(node: &mut accesskit::Node, text: &str, live: accesskit::Live) {
    node.set_label(text);
    node.set_value(text);
    node.set_live(live);
}

// Whether the last input in the window came from the keyboard, with the
// keys on one of its buttons or a screen reader reading it.
fn on_the_way(window: WindowHandle<Workspace>, cx: &mut App) -> bool {
    window
        .update(cx, |this, window, _| {
            window.last_input_was_keyboard() && (window.is_a11y_active() || this.on_control(window))
        })
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    // A window holding one toast's insides, 320 px wide, with a button on
    // its first line, that notes how wide the words under that line were
    // laid out and where the button ends.
    struct Face {
        under: std::rc::Rc<std::cell::Cell<f32>>,
        action_ends: std::rc::Rc<std::cell::Cell<f32>>,
    }

    impl gpui_kit::Render for Face {
        fn render(
            &mut self,
            _: &mut gpui_kit::Window,
            _: &mut gpui_kit::Context<Self>,
        ) -> impl gpui_kit::IntoElement {
            use gpui_kit::{IntoElement, ParentElement, Styled, canvas, div, px};
            let block = |w: f32| div().w(px(w)).h(px(20.)).into_any_element();
            let noting = |cell: std::rc::Rc<std::cell::Cell<f32>>, right: bool| {
                canvas(
                    move |bounds, _, _| {
                        cell.set(f32::from(if right {
                            bounds.right()
                        } else {
                            bounds.size.width
                        }))
                    },
                    |_, _, _, _| {},
                )
                .size_full()
            };
            let rest = div()
                .w_full()
                .h(px(10.))
                .child(noting(self.under.clone(), false))
                .into_any_element();
            // The button a toast has, with something inside it that notes
            // where it ends.
            let t = crate::ui::theme::derive(&crate::ui::palettes::PALETTES[0], None);
            let action = super::action_button("Continue It", &t)
                .child(noting(self.action_ends.clone(), true).absolute())
                .into_any_element();
            let face = super::toast_face(
                block(16.),
                div().child("release notes 0.4").into_any_element(),
                Some(action),
                Some(rest),
            );
            div().w(px(320.)).child(face)
        }
    }

    // What a toast says past its first sentence runs under the action, as
    // wide as on a toast without one, instead of a narrow column beside
    // it, and the close button takes no room on the line: the action
    // reaches into the right padding as far as it hangs above the line.
    #[test]
    fn the_words_under_the_lead_take_the_toasts_width_and_the_action_hangs_into_the_padding() {
        let under = std::rc::Rc::new(std::cell::Cell::new(0.));
        let action_ends = std::rc::Rc::new(std::cell::Cell::new(0.));
        let mut app = gpui_kit::TestApp::new();
        let mut window = app.open_window(|_, _| Face {
            under: under.clone(),
            action_ends: action_ends.clone(),
        });
        window.draw();
        assert_eq!(under.get(), 320. - 2. * S12 - super::TEXT_INDENT);
        let hang = super::action_hang();
        assert!(hang > 0. && hang < S12, "{hang}");
        assert_eq!(action_ends.get(), 320. - S12 + hang);
    }

    // A toast's action reads at rest and under the pointer in every
    // theme. Behind the newest, a toast's words and action fade anyway.
    #[test]
    fn a_toasts_action_reads_in_every_theme() {
        use crate::ui::color::{contrast, over};
        for palette in crate::ui::palettes::PALETTES {
            let t = crate::ui::theme::derive(palette, None);
            let toast = t.overlay;
            let rest = over(super::resting(&t), toast);
            let lit = over(t.track, toast);
            let at_rest = contrast(super::resting_text(&t), rest);
            let under = contrast(t.text_primary, lit);
            assert!(at_rest >= 4.5, "{} at rest: {at_rest}", palette.id);
            assert!(under >= 4.5, "{} under the pointer: {under}", palette.id);
            // The fill shows against the toast, and grows under the
            // pointer.
            assert!(contrast(rest, toast) > 1.02, "{}", palette.id);
            assert!(
                contrast(lit, toast) > contrast(rest, toast),
                "{}",
                palette.id
            );
        }
    }

    // The close badge sits on the toast's rounded corner, mostly inside
    // it, and reaches no further out than the stack's inset from the
    // window's edge, so the window never cuts it off.
    #[test]
    fn the_close_badge_sits_on_the_corner_inside_the_window() {
        use crate::ui::style::{H_BADGE, R_LG};
        use crate::ui::workspace::TOASTS_INSET;
        let out = super::badge_overhang();
        assert!(out > 0. && out < H_BADGE / 2., "{out}");
        assert!(out + R_LG > H_BADGE / 2.);
        assert!(out < TOASTS_INSET, "{out} reaches past the stack's inset");
    }

    // A toast on its own, drawn without motion, and where it is.
    fn one_toast(h: &mut Headless) -> (u64, gpui_kit::Bounds<gpui_kit::Pixels>) {
        h.bring_front();
        h.window.update(|this, _, cx| {
            cx.set_reduce_motion(true);
            this.toast("Copied ~/code/kennel/src/edits.rs".into(), false, cx);
        });
        h.wait(Duration::from_millis(500));
        h.read(|this, _, _| {
            let serial = this.toasts.list[0].serial;
            (serial, this.toasts.placed.borrow()[&serial])
        })
    }

    // Where the pointer is on a close badge's outer part, past the toast's
    // top edge: straight above the badge's center.
    fn on_badge_outside(toast: gpui_kit::Bounds<gpui_kit::Pixels>) -> gpui_kit::Point<f32> {
        use crate::ui::style::{H_BADGE, R_LG};
        let in_from_corner = R_LG * (1. - std::f32::consts::FRAC_1_SQRT_2);
        let x = f32::from(toast.origin.x) + in_from_corner;
        let y = f32::from(toast.origin.y) + in_from_corner - 0.4 * H_BADGE;
        assert!(y < f32::from(toast.origin.y));
        gpui_kit::point(x, y)
    }

    // The pointer moving from the toast onto its close badge's outer part
    // keeps the stack under it, as hovered; as far above the toast away
    // from the badge it is off the stack.
    #[test]
    fn the_close_badge_holds_the_stack_and_nothing_else_past_it_does() {
        use gpui_kit::{point, px};
        let mut h = Headless::new();
        let (_, toast) = one_toast(&mut h);
        let at = |p: gpui_kit::Point<f32>| point(px(p.x), px(p.y));
        h.window.simulate_mouse_move(toast.center());
        h.window.draw();
        assert!(h.read(|this, _, _| this.toasts.hovered));
        let badge = on_badge_outside(toast);
        h.window.simulate_mouse_move(at(badge));
        h.window.draw();
        assert!(h.read(|this, _, _| this.toasts.hovered), "off on the badge");
        let away = gpui_kit::point(f32::from(toast.center().x), badge.y);
        h.window.simulate_mouse_move(at(away));
        h.window.draw();
        assert!(
            !h.read(|this, _, _| this.toasts.hovered),
            "on past the stack"
        );
    }

    // A click on the badge's outer part sends the toast away, with no
    // swipe started, and the stack no longer counts as hovered once it
    // has gone.
    #[test]
    fn a_click_on_the_close_badge_dismisses_without_a_swipe() {
        use gpui_kit::{MouseButton, point, px};
        let mut h = Headless::new();
        let (_, toast) = one_toast(&mut h);
        let badge = on_badge_outside(toast);
        let badge = point(px(badge.x), px(badge.y));
        h.window.simulate_mouse_move(badge);
        h.window.draw();
        h.window.simulate_mouse_down(badge, MouseButton::Left);
        assert!(h.read(|this, _, _| this.toasts.swipe.is_none()));
        h.window.simulate_mouse_up(badge, MouseButton::Left);
        h.window.draw();
        assert!(h.read(|this, _, _| this.toasts.list.iter().all(|t| t.leaving)));
        h.wait(Duration::from_secs(1));
        assert!(h.read(|this, _, _| this.toasts.list.is_empty()));
        assert!(!h.read(|this, _, _| this.toasts.hovered));
    }

    // The toast kennel shows for a turn cut off when it stopped is a
    // CutOff, which stays as long as an error, and names the one tab.
    #[test]
    fn a_cut_off_turns_toast_is_a_cut_off() {
        let mut h = Headless::new();
        let spec: kennel::state::TabSpec =
            serde_json::from_str(r#"{"cwd":"/","provider":"shell","session":null}"#).unwrap();
        let name = h.window.update(|this, _, _| {
            let at = this.kennel.insert(spec, None);
            this.kennel.tabs[at].name()
        });
        h.steps("cut-off=0:running_cargo_test");
        let (note, text) = h.read(|this, _, _| {
            let toast = this.toasts.list.last().expect("a toast");
            (toast.note, toast.text.clone())
        });
        assert_eq!(note, Note::CutOff);
        assert_eq!(
            text,
            format!("{name}\nCut off while running cargo test when Kennel stopped")
        );
    }

    use super::{
        Act, LEAD, News, Note, Place, SHOW_FOR, Saving, Showing, Swipe, fade, follow, keys_moved,
        merges, pushed_out, recede, save_news, split, stack, stack_height, standing, stays, throws,
        times_out,
    };
    use crate::ui::controls::Size;
    use crate::ui::headless::Headless;
    use crate::ui::style::{
        DIM_TOAST, FLICK_TOAST, H_TOAST, PEEK_TOAST, PEEKS_TOAST, PULL_TOAST, S8, S12, SLOP_TOAST,
        SWIPE_TOAST,
    };

    // A one-line toast is its line and the padding, and the action
    // centered on that line hangs into the padding without reaching the
    // card's edge, so a toast with a button is no taller than one without.
    #[test]
    fn a_one_line_toast_is_as_tall_as_its_line_and_padding() {
        let line = LEAD.metrics().1;
        assert_eq!(H_TOAST, 2. * S12 + line);
        let tall = Size::Sm.ladder().height;
        let hang = (tall - line) / 2.;
        assert!(hang > 0. && hang < S12, "{tall} hangs {hang}");
    }

    // An error's buttons are reached with the keys, the copy first and
    // the close button after it, and enter on the close button sends the
    // toast away.
    #[test]
    fn the_keys_reach_an_errors_copy_and_close_buttons() {
        let mut h = Headless::new();
        h.bring_front();
        h.steps("error=Couldn't_save_your_tabs:_the_disk_is_full");
        h.steps("toast-focus");
        assert_eq!(h.focused(), "control:Copy");
        h.press("tab");
        assert_eq!(h.focused(), "control:Dismiss");
        h.press("enter");
        let leaving = h.read(|this, _, _| this.toasts.list.iter().all(|t| t.leaving));
        assert!(leaving);
    }

    // The focus-controls key goes to the newest toast's first button
    // while one is up, so its Copy or Undo is reached before it goes.
    // Pressed again it goes on to the window's buttons, and then back to
    // where the keys were.
    #[test]
    fn the_focus_key_lands_on_the_newest_toast() {
        let mut h = Headless::new();
        h.bring_front();
        h.steps("error=Couldn't_save_your_tabs:_the_disk_is_full");
        let press = |h: &mut Headless| {
            h.window.update(|this, window, cx| {
                this.focus_controls(&crate::actions::FocusControls, window, cx)
            });
            h.window.draw();
        };
        let on_toast = |h: &mut Headless| h.read(|this, window, cx| this.keys_on_toast(window, cx));
        press(&mut h);
        assert_eq!(h.focused(), "control:Copy");
        assert!(on_toast(&mut h));
        press(&mut h);
        assert!(h.focused().starts_with("control:"), "{}", h.focused());
        assert!(!on_toast(&mut h), "{}", h.focused());
        press(&mut h);
        assert!(!h.focused().starts_with("control:"), "{}", h.focused());
    }

    // A toast that would go while the keys are on the window's buttons
    // stays as long again. Typing elsewhere or a pointer move last, it
    // goes on time.
    #[test]
    fn a_toast_waits_for_the_keys_on_the_way_to_it() {
        // (keys on a button, the keyboard used last, stays longer)
        for (on_button, typed, longer) in [
            (true, true, true),
            (false, true, false),
            (true, false, false),
        ] {
            let mut h = Headless::new();
            h.bring_front();
            h.window.update(|_, _, cx| cx.set_reduce_motion(true));
            if on_button {
                h.window.update(|this, window, cx| {
                    this.focus_controls(&crate::actions::FocusControls, window, cx)
                });
                assert!(h.focused().starts_with("control:"), "{}", h.focused());
            }
            h.steps("toast=Font_size_14");
            if typed {
                h.press("f20");
            } else {
                h.window
                    .simulate_mouse_move(gpui_kit::point(gpui_kit::px(600.), gpui_kit::px(20.)));
            }
            let going =
                |h: &mut Headless| h.read(|this, _, _| this.toasts.list.iter().all(|t| t.leaving));
            h.wait(SHOW_FOR + Duration::from_millis(100));
            let case = format!("on a button {on_button}, typed {typed}");
            assert_eq!(going(&mut h), !longer, "{case}");
            h.wait(SHOW_FOR);
            assert!(going(&mut h) || h.read(|this, _, _| this.toasts.list.is_empty()));
        }
    }

    // A tab's news that no notification said is said in the window while
    // you are in it, once for the same news within notify's gap, and again
    // once you have looked at the tab.
    #[test]
    fn a_tabs_news_is_said_once_and_only_in_the_window() {
        let mut h = Headless::new();
        h.bring_front();
        let spec: kennel::state::TabSpec =
            serde_json::from_str(r#"{"cwd":"/","provider":"claude","session":null}"#).unwrap();
        let (id, name) = h.window.update(|this, _, _| {
            let at = this.kennel.insert(spec, None);
            (this.kennel.tabs[at].id, this.kennel.tabs[at].name())
        });
        let said = |h: &mut Headless| {
            h.read(|this, _, _| {
                (
                    this.toasts.said.clone().map(|(text, _)| text),
                    this.toasts.spoken,
                )
            })
        };
        let send = |h: &mut Headless, news: News, body: &str| {
            let body = body.to_string();
            h.window.update(|this, _, cx| {
                // Headless has notifications off, so none goes, bus or not.
                assert!(!this.send_news(id, news, body, None, cx));
            });
        };
        send(&mut h, News::Braked, "Braked");
        assert_eq!(said(&mut h), (None, 0));
        send(&mut h, News::Waiting, "Claude is waiting on you");
        let waiting = Some(format!("{name}: Claude is waiting on you"));
        assert_eq!(said(&mut h), (waiting.clone(), 1));
        // The same again, flipping back in, is held back.
        send(&mut h, News::Waiting, "Claude is waiting on you");
        assert_eq!(said(&mut h).1, 1);
        // Other news is new.
        send(&mut h, News::Failed, "Claude stopped on an error");
        let (text, live) = h.read(|this, _, _| this.toasts.said.clone()).unwrap();
        assert_eq!(text, format!("{name}: Claude stopped on an error"));
        assert_eq!(live, gpui_kit::accesskit::Live::Assertive);
        // Once you have looked at the tab, the same news is said again.
        send(&mut h, News::Waiting, "Claude is waiting on you");
        assert_eq!(said(&mut h), (waiting.clone(), 3));
        h.window.update(|this, _, _| this.toasts.heard.seen(id));
        send(&mut h, News::Waiting, "Claude is waiting on you");
        assert_eq!(said(&mut h), (waiting, 4));
        // With nothing else up, the stack still stands, empty, to carry it.
        assert!(h.read(|this, _, _| this.toasts.list.is_empty()));
        // Out of the window, nothing is said there.
        h.send_back();
        send(&mut h, News::Finished, "Claude finished");
        assert_eq!(said(&mut h).1, 4);
    }

    // A toast and a tab's news reach a screen reader as live status
    // lines with a name, which Narrator and Orca need, and a value, which
    // VoiceOver reads; an error at once.
    #[test]
    fn what_is_said_is_a_named_live_status() {
        use gpui_kit::accesskit::{Live, Node, Role};
        let status = |live| {
            let mut node = Node::new(Role::Status);
            super::live_text(&mut node, "Copied", live);
            node
        };
        for live in [Live::Polite, Live::Assertive] {
            let node = status(live);
            assert_eq!(node.label(), Some("Copied"));
            assert_eq!(node.value(), Some("Copied"));
            assert_eq!(node.live(), Some(live));
        }
        assert_eq!(super::toast_live(Note::Error, false), Live::Assertive);
        assert_eq!(super::toast_live(Note::Info, false), Live::Polite);
        assert_eq!(super::toast_live(Note::Error, true), Live::Off);
        assert_eq!(super::spoken_live(News::Failed), Some(Live::Assertive));
        assert_eq!(super::spoken_live(News::Waiting), Some(Live::Polite));
        assert_eq!(super::spoken_live(News::Finished), Some(Live::Polite));
        assert_eq!(super::spoken_live(News::Braked), None);
    }

    // A swipe that springs back leaves the toast's buttons to the keys:
    // enter on its close button still sends it away.
    #[test]
    fn the_keys_still_work_a_toast_after_a_short_swipe() {
        let mut h = Headless::new();
        h.bring_front();
        h.steps("error=Couldn't_save_your_tabs:_the_disk_is_full");
        let serial = h.read(|this, _, _| this.toasts.list[0].serial);
        h.window.update(|this, _, cx| {
            this.press_toast(serial, 100., cx);
            this.swipe_to(130., true, cx);
            this.let_go_toast(cx);
            assert!(this.swipe_ate_click(serial, false));
            assert!(!this.swipe_ate_click(serial, true));
        });
        h.window.draw();
        assert!(h.read(|this, _, _| this.toasts.list.iter().all(|t| !t.leaving)));
        h.steps("toast-focus");
        assert_eq!(h.focused(), "control:Copy");
        h.press("tab");
        assert_eq!(h.focused(), "control:Dismiss");
        h.press("enter");
        let leaving = h.read(|this, _, _| this.toasts.list.iter().all(|t| t.leaving));
        assert!(leaving);
    }

    // "Removing worktree…" is there until the removal is done: no timer
    // sends it away and newer toasts don't push it out.
    #[test]
    fn work_under_way_stays_until_it_is_done() {
        assert!(stays(Note::Busy, None));
        assert!(!stays(Note::Done, None));
        assert!(!times_out(false, false, false, stays(Note::Busy, None)));
        let busy = Showing {
            serial: 1,
            stays: stays(Note::Busy, None),
            holds: false,
        };
        let word = |serial| Showing {
            serial,
            stays: false,
            holds: false,
        };
        assert_eq!(
            pushed_out(&[busy, word(2), word(3), word(4), word(5)]),
            Some(2)
        );
        assert_eq!(pushed_out(&[busy, word(2), word(3), word(4)]), None);
    }

    // What note_toast_focus does with each frame's look at the keys: the
    // toast holds them until they leave, and only then does its clock
    // start again, unless the pointer still holds it or it is going.
    #[test]
    fn a_failing_save_says_so_once() {
        use std::io::{Error, ErrorKind};
        let full = || Err(Error::from(ErrorKind::StorageFull));
        let (note, text) = save_news(Saving::Tabs, &full(), false).unwrap();
        assert_eq!(note, Note::Error);
        assert_eq!(
            text,
            "Couldn't save your tabs. The disk is full, so changes since then won't be there after a restart."
        );
        assert_eq!(split(&text, true).0, "Couldn't save your tabs");
        assert!(save_news(Saving::Tabs, &full(), true).is_none());
        assert_eq!(
            save_news(Saving::Closed, &Ok(()), true),
            Some((Note::Done, "Saved closed tabs again".to_string()))
        );
        assert!(save_news(Saving::Tabs, &Ok(()), false).is_none());
    }

    #[test]
    fn a_toast_notes_the_keys_arriving_and_starts_over_when_they_leave() {
        let mut focused = false;
        assert!(!keys_moved(&mut focused, true, false, false));
        assert!(focused && !times_out(false, focused, false, false));
        assert!(!keys_moved(&mut focused, true, false, false));
        assert!(keys_moved(&mut focused, false, false, false));
        assert!(!focused && times_out(false, focused, false, false));
        assert!(!keys_moved(&mut focused, false, false, false));
        for (leaving, hovered) in [(true, false), (false, true)] {
            let mut focused = true;
            assert!(!keys_moved(&mut focused, false, leaving, hovered));
            assert!(!focused);
        }
    }

    #[test]
    fn a_toast_holding_the_keys_never_times_out() {
        // (hovered, focused, leaving, stays)
        assert!(times_out(false, false, false, false));
        assert!(!times_out(false, true, false, false));
        assert!(!times_out(true, false, false, false));
        assert!(!times_out(false, false, true, false));
        assert!(!times_out(false, false, false, true));
    }

    #[test]
    fn passing_word_never_replaces_an_offer_to_continue_elsewhere() {
        let (a, b) = (Act::HandOff(1), Act::HandOff(2));
        let offer = ("api stopped at its usage limit", Note::Info, Some(&a));
        let other = ("web stopped at its usage limit", Note::Info, Some(&b));
        let word = ("Font size 14", Note::Info, None);
        assert!(!merges(offer, word));
        assert!(!merges(offer, other));
        assert!(!merges(word, offer));
        // Two untitled tabs in one folder stop with the same words.
        let twin = ("api stopped at its usage limit", Note::Info, Some(&b));
        assert!(!merges(offer, twin));
        // The same tab's offer again still updates in place.
        assert!(merges(offer, offer));
        // Plain passing word still updates in place.
        assert!(merges(word, ("Font size 15", Note::Info, None)));
    }

    #[test]
    fn one_more_tab_asleep_grows_the_toast_that_wakes_them() {
        let (one, two, other) = (
            Act::Wake(vec![1]),
            Act::Wake(vec![1, 2]),
            Act::Wake(vec![3]),
        );
        let first = (
            "Memory is low, so api went to sleep",
            Note::Slept,
            Some(&one),
        );
        let more = (
            "Memory is low, so api and web went to sleep",
            Note::Slept,
            Some(&two),
        );
        assert!(merges(first, more));
        // Tabs slept by hand since are their own toast, and keep their button.
        let by_hand = ("Slept 1 idle tab", Note::Slept, Some(&other));
        assert!(!merges(more, by_hand));
        assert!(!merges(by_hand, more));
    }

    fn showing(list: &[(u64, bool, bool)]) -> Vec<Showing> {
        list.iter()
            .map(|&(serial, stays, holds)| Showing {
                serial,
                stays,
                holds,
            })
            .collect()
    }

    #[test]
    fn newer_toasts_never_push_out_the_offer_to_continue() {
        let out = |list: &[(u64, bool, bool)]| pushed_out(&showing(list));
        let word = |serial| (serial, false, false);
        assert_eq!(out(&[word(1), word(2), word(3)]), None);
        assert_eq!(out(&[word(1), word(2), word(3), word(4)]), Some(1));
        // The offer doesn't take a slot: three more fit beside it.
        let offer = (1, true, false);
        assert_eq!(out(&[offer, word(2), word(3), word(4)]), None);
        assert_eq!(out(&[offer, word(2), word(3), word(4), word(5)]), Some(2));
    }

    #[test]
    fn passing_word_goes_before_an_undo_or_an_error() {
        let out = |list: &[(u64, bool, bool)]| pushed_out(&showing(list));
        let (word, held) = (
            |serial| (serial, false, false),
            |serial| (serial, false, true),
        );
        // A restore's Undo, then "Copied", then two more: "Copied" goes.
        assert_eq!(out(&[held(1), word(2), word(3), word(4)]), Some(2));
        // An Undo up when keys.json has a warning then errors: the warning
        // goes, the errors stay.
        assert_eq!(out(&[held(1), word(2), held(3), held(4)]), Some(2));
        // When every one holds, the oldest goes.
        assert_eq!(out(&[held(1), held(2), held(3), held(4)]), Some(1));
        // Passing word that comes while three hold sends the oldest of
        // those away, never itself.
        assert_eq!(out(&[held(1), held(2), held(3), word(4)]), Some(1));
    }

    // Folded, the newest stands in front, whole, and each older one peeks
    // out a step above it, cut to its height, narrower and dimmer, up to
    // PEEKS_TOAST of them; the rest wait out of sight behind the last.
    #[test]
    fn the_stack_folds_the_newest_in_front_with_older_ones_peeking() {
        let heights = [60., 44., 80., 44., 44.];
        let places = stack(&heights, false);
        assert_eq!(
            places[0],
            Place {
                y: 0.,
                depth: 0.,
                cut: None
            }
        );
        for (back, place) in places.iter().enumerate().skip(1) {
            let peek = back.min(PEEKS_TOAST);
            assert_eq!(place.y, peek as f32 * PEEK_TOAST, "{back}");
            assert_eq!(place.cut, Some(60.), "{back}");
            assert_eq!(place.depth, back.min(PEEKS_TOAST + 1) as f32, "{back}");
        }
        assert_eq!(PEEKS_TOAST, 3);
        // Each step back is further in shade but as opaque, so nothing
        // behind the stack shows through, and the one past the last peek
        // is gone.
        assert_eq!(recede(0.), 0.);
        assert!((recede(1.) - DIM_TOAST).abs() < 1e-6);
        assert!(recede(2.) > recede(1.) && recede(3.) > recede(2.) && recede(3.) < 1.);
        assert_eq!(recede(places[4].depth), recede(3.));
        for depth in [0., 0.5, 1., 2., 3.] {
            assert_eq!(fade(depth), 1., "{depth}");
        }
        assert!(fade(3.5) > 0. && fade(3.5) < 1.);
        assert_eq!(fade(places[4].depth), 0.);
        // Its height is the front's and the peeks above it, which is also
        // where the pointer fans it out.
        assert_eq!(
            stack_height(&heights, false),
            60. + PEEKS_TOAST as f32 * PEEK_TOAST
        );
        assert_eq!(stack_height(&[44.], false), 44.);
        assert_eq!(stack_height(&[], false), 0.);
    }

    // Fanned out, every toast stands whole and in front, the newest lowest
    // and each older one on the ones below it and a gap.
    #[test]
    fn the_stack_fans_out_into_a_column() {
        let heights = [60., 44., 80.];
        let places = stack(&heights, true);
        let ys: Vec<f32> = places.iter().map(|p| p.y).collect();
        assert_eq!(ys, [0., 60. + S8, 60. + 44. + 2. * S8]);
        assert!(places.iter().all(|p| p.depth == 0. && p.cut.is_none()));
        assert_eq!(stack_height(&heights, true), 184. + 2. * S8);
        // One toast stands the same either way.
        assert_eq!(stack(&[44.], true), stack(&[44.], false));
    }

    // The one in front is the newest still standing: one on its way out
    // gives its place to the next.
    #[test]
    fn the_newest_standing_toast_is_in_front() {
        assert_eq!(standing(&[(1, false), (2, false), (3, false)]), [3, 2, 1]);
        assert_eq!(standing(&[(1, false), (2, false), (3, true)]), [2, 1]);
        assert!(standing(&[(1, true)]).is_empty());
    }

    // Toward the edge a toast follows the pointer; the other way it gives
    // a little, less for each px more, and never past PULL_TOAST.
    #[test]
    fn a_swipe_follows_toward_the_edge_and_resists_the_other_way() {
        assert_eq!(follow(-50.), -50.);
        assert_eq!(follow(0.), 0.);
        let (a, b, c) = (follow(4.), follow(20.), follow(400.));
        assert!(a > 3. && a < 4.);
        assert!(b - a < 16., "{a} {b}");
        assert!(c < PULL_TOAST && c > b);
    }

    // Let go far enough out, or flung toward the edge, it goes; short of
    // that, or flung the other way, it springs back.
    #[test]
    fn a_swipe_throws_past_the_line_or_with_a_flick() {
        assert!(throws(-SWIPE_TOAST, 0.));
        assert!(!throws(-SWIPE_TOAST + 1., 0.));
        assert!(throws(-20., -FLICK_TOAST));
        assert!(!throws(-20., -FLICK_TOAST + 1.));
        assert!(!throws(-SWIPE_TOAST + 1., FLICK_TOAST * 4.));
        // A flick that hardly moved it is a shaky click.
        assert!(!throws(-SLOP_TOAST + 1., -FLICK_TOAST * 4.));
        assert!(!throws(PULL_TOAST, -FLICK_TOAST * 4.));
    }

    // A press is a click until it moves SLOP_TOAST px; from then on it
    // follows, and the speed it was let go at counts only if it was still
    // moving then.
    #[test]
    fn a_press_becomes_a_swipe_once_it_moves() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut swipe = Swipe::new(7, 200., start);
        swipe.to(200. - SLOP_TOAST + 1., at(10));
        assert!(!swipe.moved && swipe.offset == 0.);
        swipe.to(180., at(20));
        assert!(swipe.moved && swipe.offset == -20.);
        swipe.to(160., at(30));
        assert!(swipe.velocity < -FLICK_TOAST, "{}", swipe.velocity);
        assert!(throws(swipe.offset, swipe.release_velocity(at(40))));
        // Held still before letting go: no flick, and 40 px isn't enough.
        assert_eq!(swipe.release_velocity(at(500)), 0.);
        assert!(!throws(swipe.offset, swipe.release_velocity(at(500))));
    }

    // In the window: three toasts pile up with the newest in front, the
    // stack fans out when asked, a swipe past the line sends the front
    // one away and the next comes to the front, and a short one leaves it.
    #[test]
    fn a_stack_of_toasts_fans_out_and_swipes_away() {
        let mut h = Headless::new();
        h.bring_front();
        h.steps("toast-stack");
        let depths = |h: &mut Headless| {
            h.read(|this, _, _| {
                (this.toasts.list.iter())
                    .filter(|t| !t.leaving)
                    .map(|t| {
                        let fx = this.fx.toasts.iter().find(|fx| fx.serial == t.serial);
                        fx.map(|fx| fx.depth.target()).unwrap()
                    })
                    .collect::<Vec<f32>>()
            })
        };
        assert_eq!(h.read(|this, _, _| this.toasts.list.len()), 3);
        assert_eq!(depths(&mut h), [2., 1., 0.]);
        h.steps("toast-fan");
        assert_eq!(depths(&mut h), [0., 0., 0.]);
        let slots = h.read(|this, _, _| {
            (this.fx.toasts.iter())
                .map(|fx| fx.slot.unwrap().target())
                .collect::<Vec<f32>>()
        });
        assert!(slots[0] > slots[1] && slots[1] > slots[2] && slots[2] == 0.);
        let newest = h.read(|this, _, _| this.toasts.list[2].serial);
        // A short swipe the other way leaves it where it was.
        h.window.update(|this, _, cx| {
            this.press_toast(newest, 100., cx);
            this.swipe_to(130., true, cx);
            this.let_go_toast(cx);
        });
        h.window.draw();
        assert!(h.read(|this, _, _| this.toasts.list.iter().all(|t| !t.leaving)));
        // Past the line toward the edge it goes, and its click is eaten.
        h.window.update(|this, _, cx| {
            this.press_toast(newest, 100., cx);
            this.swipe_to(100. - SWIPE_TOAST - 10., true, cx);
            this.let_go_toast(cx);
            assert!(this.swipe_ate_click(newest, false));
        });
        h.window.draw();
        let left = h.read(|this, _, _| {
            let list: Vec<(u64, bool)> = (this.toasts.list.iter())
                .map(|t| (t.serial, t.leaving))
                .collect();
            standing(&list)
        });
        assert_eq!(left.len(), 2);
        assert!(!left.contains(&newest));
    }

    #[test]
    fn the_first_sentence_leads() {
        assert_eq!(
            split("Closed api. ctrl+shift+t reopens it", false),
            ("Closed api", Some("ctrl+shift+t reopens it"))
        );
        assert_eq!(split("Copied path", false), ("Copied path", None));
        assert_eq!(
            split("Couldn't save tabs: disk full", true),
            ("Couldn't save tabs", Some("disk full"))
        );
        // Only an error splits at a colon.
        assert_eq!(split("Note: hi", false), ("Note: hi", None));
        assert_eq!(
            split("Slept 2 idle tabs. Freed 1.6 GB", false),
            ("Slept 2 idle tabs", Some("Freed 1.6 GB"))
        );
        assert_eq!(
            split("Couldn't load tabs.json: bad. Moved it to ~/x.bad", true),
            ("Couldn't load tabs.json", Some("bad. Moved it to ~/x.bad"))
        );
        assert_eq!(
            split("Couldn't load a. b\nc: d", true),
            ("Couldn't load a", Some("b\nc: d"))
        );
        // A tab's name on a line of its own leads whole, its ". " too.
        assert_eq!(
            split(
                "Fix login. Add tests\nCut off mid-turn when Kennel stopped",
                false
            ),
            (
                "Fix login. Add tests",
                Some("Cut off mid-turn when Kennel stopped")
            )
        );
    }
}
