// Help for someone new to kennel: the getting started list at the bottom of
// the sidebar, which ticks itself off as the five keys that matter get used,
// the one-time tips that explain something the moment it first happens, and
// the echo that rings an item's key when its thing was done with the mouse.
// Someone who used kennel before (prefs::Onboarding::veteran) sees none of
// it.
//
// Everything here is worked out from state once a frame (watch_lessons),
// plus the keys the list teaches, caught on their way to the root. Like
// fx.rs, nothing asks for a frame once it has settled, and the few waits
// (a tip's life, "all set") are one-shot timers.

use std::cell::Cell;
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::assets::IconNamed;
use gpui_kit::component::IconName;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use kennel::provider::Provider;
use kennel::state::TabSpec;
use kennel::text::fit;

use super::controls::{
    Kind, Size, button_sized, icon, icon_button, key_text, ringed, tooltip, tooltip_delay,
};
use super::fx::{Presence, TabId};
use super::marks::{self, Shape};
use super::spring::Spring;
use super::style::px;
use super::style::{
    CLOSE, DROP_TOAST, H_ROW, ICON, ICON_SM, LOCATE, OPEN, R_CARD, R_SM, R_XS, RISE_TOAST, S2, S4,
    S6, S8, S12, Type, TypeExt, design, stroke,
};
use super::style::{TICK, TICK_DAMPING};
use super::theme::{self, Elevation, Tokens};
use super::workspace::{Overlay, SidebarMode, Workspace};
use crate::actions::{Help, NeedsYou, NewTab, NextTab, OpenSession, PrevTab, SelectTab};
use crate::assets;
use crate::keys;
use crate::prefs::{ListState, Onboarding};

// The light behind an item's key after the mouse did what the key does, at
// most a few times per item in a run.
const ECHO: Duration = LOCATE;
const ECHOES: u8 = 3;
// A tab switch this soon after a click came from the click.
const CLICKED: Duration = Duration::from_millis(400);
// A tip leaves after this long with the window active, and the next one
// waits at least this long after it.
const TIP_LIFE: Duration = Duration::from_secs(30);
const TIP_GAP: Duration = Duration::from_secs(180);
// A tip counts as read, and never shows again, after this long with the
// window active, or once you close it or open what it points to. One that
// leaves sooner, unread, can come back the next time it applies.
const TIP_READ: Duration = Duration::from_millis(1500);
// "all set" shows this long before the list goes.
const ALL_SET_HOLD: Duration = Duration::from_millis(1200);
// The folders tip comes with this many tabs; the switcher tip with this
// many, once alt+j or alt+k has gone round a few times in a short while.
const FOLDER_TABS: usize = 5;
const SWITCHER_TABS: usize = 6;
const STEPS: usize = 4;
const STEPS_WITHIN: Duration = Duration::from_secs(6);
// The brake tip comes once a tab has used this share of the 5-hour window;
// the sleep tip once this many agent tabs run at the same time.
const BRAKE_SHARE: f64 = 20.;
const SLEEP_TABS: usize = 3;

// The list: its header and rows, its padding, and the room around it.
const ROW: f32 = H_ROW;
// The empty circle of an item not done yet: as wide as the circle drawn in
// the check icon that replaces it (10 of its 24 units across, at ICON).
const CIRCLE: f32 = ICON * 20. / 24.;
// The header's group, so its title lights with the row under the pointer.
const HEADER: &str = "corner-header";
const TITLE: &str = "Getting started";
const PAD: f32 = S4;
const MARGIN: f32 = S8;
// A tip's text: its padding, the room the x keeps on the first line, and
// average advances to tell how many lines a line of copy wraps to.
const TIP_PAD_Y: f32 = S12;
const TIP_PAD_X: f32 = S12;
const TIP_X: f32 = 24.;
const BODY_ADVANCE: f32 = 6.5;
const SMALL_ADVANCE: f32 = 6.2;
// A name in a tip is cut to this many columns.
const TIP_NAME: usize = 24;

// The things the list teaches, in its order: the daily keys, and nothing
// after them. A list an older kennel saved with undo, who wrote a line or
// the brake ticked keeps those ids in desktop.json, and they tick nothing
// here.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Lesson {
    NewTab,
    Sessions,
    Next,
    NeedsYou,
    Keys,
}

impl Lesson {
    pub const ALL: [Lesson; 5] = [
        Lesson::NewTab,
        Lesson::Sessions,
        Lesson::Next,
        Lesson::NeedsYou,
        Lesson::Keys,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Lesson::NewTab => "new-tab",
            Lesson::Sessions => "sessions",
            Lesson::Next => "next",
            Lesson::NeedsYou => "needs-you",
            Lesson::Keys => "keys",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Lesson::NewTab => "Start a tab",
            Lesson::Sessions => "Reopen a session",
            Lesson::Next => "Next tab",
            Lesson::NeedsYou => "What needs you",
            Lesson::Keys => "All keys",
        }
    }

    // The id of the key it teaches.
    fn key_id(self) -> &'static str {
        match self {
            Lesson::NewTab => "new-tab",
            Lesson::Sessions => "open-session",
            Lesson::Next => "next-tab",
            Lesson::NeedsYou => "needs-you",
            Lesson::Keys => "help",
        }
    }

    // The key it teaches, as keys.json may have moved it.
    fn key(self) -> String {
        keys::key(self.key_id())
    }

    fn about(self) -> String {
        match self {
            Lesson::NewTab => "Open Claude, Codex or a shell in a folder".into(),
            Lesson::Sessions => "Pick up a Claude or Codex conversation".into(),
            Lesson::Next => {
                let back = keys::first("prev-tab").map(|key| format!("{key} goes back"));
                let jump = keys::tab_numbers()
                    .first()
                    .map(|key| format!("{key} jumps"));
                let said: Vec<String> = back.into_iter().chain(jump).collect();
                if said.is_empty() {
                    "Go to the tab below".into()
                } else {
                    said.join(", ")
                }
            }
            Lesson::NeedsYou => "The tab waiting on you, or one that finished".into(),
            Lesson::Keys => "The full list of keys".into(),
        }
    }

    // What its key does, which a click on its row does too.
    fn action(self) -> Box<dyn Action> {
        match self {
            Lesson::NewTab => Box::new(NewTab),
            Lesson::Sessions => Box::new(OpenSession),
            Lesson::Next => Box::new(NextTab),
            Lesson::NeedsYou => Box::new(NeedsYou),
            Lesson::Keys => Box::new(Help),
        }
    }

    #[cfg(debug_assertions)]
    fn named(id: &str) -> Option<Lesson> {
        Lesson::ALL.into_iter().find(|l| l.id() == id)
    }
}

// Whether every item is ticked.
fn all_done(o: &Onboarding) -> bool {
    Lesson::ALL.iter().all(|l| o.is_done(l.id()))
}

// The dialogs the list and the tips care about, as one opening.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Opened {
    NewTab,
    Picker,
    Help,
    Switcher,
    Usage,
    Other,
}

impl Opened {
    fn of(overlay: &Overlay) -> Opened {
        match overlay {
            Overlay::NewTab(_) => Opened::NewTab,
            Overlay::Picker(_) => Opened::Picker,
            Overlay::Help => Opened::Help,
            Overlay::Switcher(_) => Opened::Switcher,
            Overlay::Usage => Opened::Usage,
            _ => Opened::Other,
        }
    }
}

// What opening a dialog teaches: the item it ticks, the tip it ends if that
// is up, and the tip it makes needless for good.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
struct Taught {
    lesson: Option<Lesson>,
    ends: Option<TipKind>,
    found: Option<TipKind>,
}

impl Taught {
    fn by(opened: Opened) -> Taught {
        let lesson = |lesson| Taught {
            lesson: Some(lesson),
            ..Taught::default()
        };
        match opened {
            Opened::NewTab => lesson(Lesson::NewTab),
            Opened::Picker => Taught {
                ends: Some(TipKind::Sessions),
                ..lesson(Lesson::Sessions)
            },
            Opened::Help => lesson(Lesson::Keys),
            Opened::Switcher => Taught {
                ends: Some(TipKind::Switcher),
                ..Taught::default()
            },
            // The usage popover lists shares and brakes but sets none, so
            // it ticks nothing.
            Opened::Usage | Opened::Other => Taught::default(),
        }
    }
}

// The one-time tips, by what they explain.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum TipKind {
    Waiting,
    Finished,
    Asleep,
    Folders,
    Switcher,
    Sessions,
    Brake,
    Sleep,
    Split,
}

impl TipKind {
    #[cfg(debug_assertions)]
    const ALL: [TipKind; 9] = [
        TipKind::Waiting,
        TipKind::Finished,
        TipKind::Asleep,
        TipKind::Folders,
        TipKind::Switcher,
        TipKind::Sessions,
        TipKind::Brake,
        TipKind::Sleep,
        TipKind::Split,
    ];

    // As prefs::TIPS has them.
    fn id(self) -> &'static str {
        match self {
            TipKind::Waiting => "waiting",
            TipKind::Finished => "finished",
            TipKind::Asleep => "asleep",
            TipKind::Folders => "folders",
            TipKind::Switcher => "switcher",
            TipKind::Sessions => "sessions",
            TipKind::Brake => "brake",
            TipKind::Sleep => "sleep",
            TipKind::Split => "split",
        }
    }

    // The key it teaches and what the key does. The key is "" when
    // keys.json took it away, and then the line goes; a tip with no key to
    // teach (None) has its words alone.
    fn hint(self) -> (Option<String>, String) {
        let (id, does) = match self {
            TipKind::Waiting | TipKind::Finished => ("needs-you", "goes there".into()),
            TipKind::Asleep => ("wake-tab", "wakes one where it was".into()),
            TipKind::Folders => ("new-folder", "makes one, then drag tabs in".into()),
            TipKind::Switcher => ("quick-switch", "then type part of its name".into()),
            TipKind::Sessions => ("open-session", "reopens one".into()),
            TipKind::Sleep => (
                "sleep-idle",
                keys::fill(
                    "sleeps every idle tab but this one[, and {wake-tab} wakes one where it was]",
                ),
            ),
            TipKind::Brake => {
                let words = "Right-click it and pick Set a brake to stop it at a share you choose";
                return (None, words.into());
            }
            TipKind::Split => ("split-pane", "splits the pane you are in".into()),
        };
        (Some(keys::key(id)), does)
    }
}

// The tabs whose share of the 5-hour window is at BRAKE_SHARE or past it,
// with no brake of their own, and that share. A tab new this frame waits
// for the next. They are offered every frame they stay past it, so a tip
// waiting its turn when the share got there does not cost the brake tip.
fn past_share(before: &Frame, after: &Frame) -> Vec<(TabId, f64)> {
    after
        .order
        .iter()
        .filter(|id| before.tabs.contains_key(id))
        .filter_map(|id| {
            let now = after.tabs.get(id).filter(|now| !now.braked)?;
            let five = now.five.filter(|five| *five >= BRAKE_SHARE)?;
            Some((*id, five))
        })
        .collect()
}

// Ticks a lesson off, unless the list is not showing or has it already;
// returns whether it did.
fn tick_off(o: &mut Onboarding, lesson: Lesson) -> bool {
    if o.list != ListState::Showing || o.is_done(lesson.id()) {
        return false;
    }
    o.done.push(lesson.id().to_string());
    true
}

// Whether what a tip says no longer holds in this frame, given whether
// there are folders yet and whether a sleeping tab woke.
fn tip_ended(tip: &Tip, frame: &Frame, folders: bool, woke: bool) -> bool {
    let tab = tip
        .tab
        .and_then(|id| frame.tabs.get(&id).map(|seen| (id, seen)));
    let on = |id| frame.active == Some(id);
    match tip.kind {
        TipKind::Waiting => tab.is_none_or(|(id, t)| on(id) || t.shape != Shape::Waiting),
        TipKind::Finished => tab.is_none_or(|(id, t)| on(id) || !t.unseen),
        TipKind::Asleep => woke,
        TipKind::Folders => folders,
        // "in this folder" only holds while you are on its tab.
        TipKind::Sessions => tab.is_none_or(|(id, _)| !on(id)),
        TipKind::Brake => tab.is_none(),
        // These end when what they explain is used (found_out).
        TipKind::Switcher | TipKind::Sleep | TipKind::Split => false,
    }
}

// Whether a tip offered goes ahead of the one waiting its turn. A tab
// waiting on you or finished is told about only as it happens, so its tip
// goes ahead of one that is not. The sleep and brake tips are offered again
// each frame they still hold; the others come again the next time what
// they explain happens.
fn takes_place(pending: Option<&Tip>, new: &Tip) -> bool {
    let about_now = |kind| matches!(kind, TipKind::Waiting | TipKind::Finished);
    pending.is_none_or(|p| about_now(new.kind) && !about_now(p.kind))
}

// Enough agent tabs running at once that sleeping some is worth knowing.
fn crowded(frame: &Frame) -> bool {
    frame.tabs.values().filter(|s| s.agent_running).count() >= SLEEP_TABS
}

// A tip and what it is about: a tab for waiting, finished and the brake's
// share, and for sessions the new tab and how many earlier sessions its
// folder has.
#[derive(Clone, Debug)]
struct Tip {
    kind: TipKind,
    tab: Option<TabId>,
    name: String,
    count: usize,
}

impl Tip {
    fn new(kind: TipKind) -> Tip {
        Tip {
            kind,
            tab: None,
            name: String::new(),
            count: 0,
        }
    }

    fn about(kind: TipKind, tab: TabId, name: String) -> Tip {
        Tip {
            tab: Some(tab),
            name: fit(&name, TIP_NAME),
            ..Tip::new(kind)
        }
    }

    // The first line, and the bytes of it that name a tab, which are set a
    // step bolder.
    fn line(&self) -> (String, Range<usize>) {
        let name = self.name.len();
        let text = match self.kind {
            TipKind::Waiting => format!("{} is waiting on you", self.name),
            TipKind::Finished => format!("{} finished", self.name),
            TipKind::Asleep => "Asleep tabs give their memory back".into(),
            TipKind::Folders => "Group tabs into folders".into(),
            TipKind::Switcher => "Jump straight to any tab".into(),
            TipKind::Sessions => match self.count {
                1 => format!("1 earlier {} session in this folder", self.name),
                n => format!("{n} earlier {} sessions in this folder", self.name),
            },
            // A share is an estimate, as on the tab's row.
            TipKind::Brake => format!(
                "{} has used ~{}% of your 5-hour window",
                self.name, self.count
            ),
            TipKind::Sleep => "Tabs you're not using can sleep".into(),
            TipKind::Split => "Drag a tab onto the terminal to see two at once".into(),
        };
        let bold = match self.kind {
            TipKind::Waiting | TipKind::Finished | TipKind::Brake => 0..name,
            _ => 0..0,
        };
        (text, bold)
    }
}

// The tip on screen, or on its way out, and how much of its life it has had.
struct Shown {
    tip: Tip,
    presence: Presence,
    lived: Duration,
    active_since: Option<Instant>,
}

impl Shown {
    // How long it has been on screen with the window active.
    fn had(&self, now: Instant) -> Duration {
        let now_lived = self
            .active_since
            .map_or(Duration::ZERO, |at| now.saturating_duration_since(at));
        self.lived + now_lived
    }

    fn left(&self, now: Instant) -> Duration {
        TIP_LIFE.saturating_sub(self.had(now))
    }
}

// What the last frame saw, to tell what changed since, with the tabs in
// the sidebar's order.
struct Frame {
    active: Option<TabId>,
    order: Vec<TabId>,
    tabs: HashMap<TabId, Seen>,
    new_tab_open: bool,
    // The panes of the workspace on screen.
    places: usize,
}

// One tab as a frame saw it: its mark, whether it has a brake, its share of
// the 5-hour window as its row shows it, and whether it is an agent that is
// running.
#[derive(Clone, Copy)]
struct Seen {
    shape: Shape,
    unseen: bool,
    braked: bool,
    five: Option<f64>,
    agent_running: bool,
}

impl Seen {
    // A brake on the tab counts as braked, and only an agent, never a
    // plain shell, as an agent running.
    fn new(spec: &TabSpec, shape: Shape, unseen: bool, running: bool, five: Option<f64>) -> Seen {
        Seen {
            shape,
            unseen,
            braked: spec.brake.is_some(),
            five,
            agent_running: running && !spec.is_shell(),
        }
    }
}

// The tabs given a brake since the frame before, from the tab menu or
// wherever else.
fn braked(before: &Frame, after: &Frame) -> Vec<TabId> {
    after
        .tabs
        .iter()
        .filter(|(id, now)| now.braked && before.tabs.get(id).is_some_and(|was| !was.braked))
        .map(|(id, _)| *id)
        .collect()
}

// What changed between two frames: the tips it is worth, about a tab
// waiting on you or finished elsewhere before the rest, the tips it makes
// needless, and whether a sleeping tab woke.
#[derive(Default, Debug)]
struct Changes {
    offers: Vec<Tip>,
    found: Vec<TipKind>,
    woke: bool,
}

// Tips about a tab carry its id; the caller names it.
fn changes(before: &Frame, after: &Frame) -> Changes {
    let mut c = Changes::default();
    // A brake set, wherever from, is what the brake tip asks for.
    if !braked(before, after).is_empty() {
        c.found.push(TipKind::Brake);
    }
    let about = |kind, id| Tip {
        tab: Some(id),
        ..Tip::new(kind)
    };
    let mut later = Vec::new();
    for &id in &after.order {
        let (Some(was), Some(now)) = (before.tabs.get(&id), after.tabs.get(&id)) else {
            continue;
        };
        let elsewhere = after.active != Some(id);
        if now.shape == Shape::Waiting && was.shape != Shape::Waiting && elsewhere {
            c.offers.push(about(TipKind::Waiting, id));
        }
        if now.unseen && !was.unseen && elsewhere {
            c.offers.push(about(TipKind::Finished, id));
        }
        if now.shape == Shape::Sleeping && was.shape != Shape::Sleeping {
            later.push(Tip::new(TipKind::Asleep));
            // Once a tab has slept, sleeping needs no tip.
            if !c.found.contains(&TipKind::Sleep) {
                c.found.push(TipKind::Sleep);
            }
        }
        c.woke |= was.shape == Shape::Sleeping && now.shape != Shape::Sleeping;
    }
    for (id, share) in past_share(before, after) {
        later.push(Tip {
            count: share.round() as usize,
            ..about(TipKind::Brake, id)
        });
    }
    if crowded(after) {
        later.push(Tip::new(TipKind::Sleep));
    }
    // Enough agents at once that watching two is worth knowing, for
    // someone who has never shown two: a split, ever, makes it needless.
    if after.places > 1 {
        c.found.push(TipKind::Split);
    } else if crowded(after) {
        later.push(Tip::new(TipKind::Split));
    }
    c.offers.extend(later);
    c
}

// What onboarding keeps while kennel runs; what it keeps for good is in
// prefs::Onboarding.
pub struct Guide {
    // The list's fade and rise, and its height (0 gone to 1 there), which
    // closes up as it leaves so the tabs above get the room smoothly.
    corner: Presence,
    size: Spring,
    // 0 open to 1 folded down to its header: the rows' height and the
    // chevron's turn.
    fold: Spring,
    // Folded for now, without saving it, because the tabs above ran out of
    // room; and whether you opened it again anyway, after which it stays
    // open for the rest of the run.
    squeezed: bool,
    kept_open: bool,
    // Whether the list has come in yet this run. In the first window it is
    // just there; shown again later, it fades and rises in.
    entered: bool,
    // Ticks popping in, and ticks earned under a dialog, which wait for it
    // to close so they are seen.
    ticks: HashMap<Lesson, Spring>,
    held: Vec<Lesson>,
    // When the last tick landed: "all set" holds a moment, then the list
    // goes.
    all_set: Option<Instant>,
    // Whether the first frame has read the saved list yet.
    read: bool,
    // The lights behind keys, and how many each item has had this run.
    echoes: HashMap<Lesson, Instant>,
    echoed: HashMap<Lesson, u8>,
    tip: Option<Shown>,
    // The tip's height as last laid out, room below included, which the
    // toasts stand on once it is known.
    tip_px: Rc<Cell<Option<f32>>>,
    // A tip waiting for its moment: no dialog open, the sidebar showing,
    // and long enough since the last one.
    pending: Option<Tip>,
    last_tip: Option<Instant>,
    last_frame: Option<Frame>,
    // A press with no dialog open, until a key switches tabs instead.
    pointer: Option<Instant>,
    // Recent alt+j and alt+k presses, for the switcher tip.
    steps: Vec<Instant>,
    // The one wake-up timer, for the earliest of the waits.
    wake_at: Option<Instant>,
    waker: Option<Task<()>>,
    calm: bool,
}

impl Guide {
    pub fn new() -> Guide {
        Guide {
            corner: Presence::new(RISE_TOAST, 0.),
            size: Spring::new(0., OPEN, 1.),
            fold: Spring::new(0., OPEN, 1.),
            squeezed: false,
            kept_open: false,
            entered: false,
            ticks: HashMap::new(),
            held: Vec::new(),
            all_set: None,
            read: false,
            echoes: HashMap::new(),
            echoed: HashMap::new(),
            tip: None,
            tip_px: Rc::default(),
            pending: None,
            last_tip: None,
            last_frame: None,
            pointer: None,
            steps: Vec::new(),
            wake_at: None,
            waker: None,
            calm: false,
        }
    }

    // Moves everything on by `dt` seconds and forgets what has finished.
    pub fn step(&mut self, dt: f32, now: Instant, calm: bool) {
        self.calm = calm;
        self.corner.step(dt);
        self.size.step(dt);
        self.fold.step(dt);
        for tick in self.ticks.values_mut() {
            tick.step(dt);
        }
        self.ticks.retain(|_, tick| !tick.is_settled());
        if let Some(shown) = &mut self.tip {
            shown.presence.step(dt);
        }
        self.tip = self
            .tip
            .take()
            .filter(|s| s.presence.shown() || s.presence.visible());
        self.echoes
            .retain(|_, at| !calm && now.duration_since(*at) < ECHO);
    }

    pub fn moving(&self) -> bool {
        self.corner.moving()
            || !self.size.is_settled()
            || !self.fold.is_settled()
            || !self.ticks.is_empty()
            || self.tip.as_ref().is_some_and(|s| s.presence.moving())
            || !self.echoes.is_empty()
    }

    // Whether the list is drawn: shown, fading out or closing up.
    fn list_drawn(&self) -> bool {
        self.corner.visible() || self.size.value > 0.
    }

    // A tick's pop: its scale and opacity, or None when it is just there.
    fn tick(&self, lesson: Lesson) -> Option<(f32, f32)> {
        let value = self.ticks.get(&lesson)?.value;
        Some((0.5 + 0.5 * value, value.clamp(0., 1.)))
    }

    // An echo's alpha: 1 fading to 0, eased out.
    fn echo(&self, lesson: Lesson, now: Instant) -> Option<f32> {
        let at = self.echoes.get(&lesson)?;
        let t = now.duration_since(*at).as_secs_f32() / ECHO.as_secs_f32();
        (t < 1.).then(|| (1. - t).powi(3))
    }

    // Once every item is ticked, "all set" holds a moment; then this
    // returns true: the list is done. A list read already all ticked, as an
    // older kennel left one on its second part (undo, who wrote a line and
    // the brake), is done at once, with nothing to say "all set" about.
    fn finished(&mut self, o: &Onboarding, now: Instant) -> bool {
        let showing = o.list == ListState::Showing;
        let first = !std::mem::replace(&mut self.read, true);
        if !showing || !all_done(o) {
            return false;
        }
        if first {
            return true;
        }
        if self.held.is_empty() && self.all_set.is_none() {
            self.all_set = Some(now);
        }
        self.all_set.is_some_and(|at| now >= at + ALL_SET_HOLD)
    }

    // Back to an unticked list, shown again from the start.
    fn start_over(&mut self) {
        self.entered = true;
        self.read = true;
        self.squeezed = false;
        self.kept_open = false;
        self.held.clear();
        self.ticks.clear();
        self.all_set = None;
        self.echoed.clear();
    }
}

impl Workspace {
    // The list's height with its rows folded `fold` of the way, from its
    // border to the room below it.
    fn list_height(&self) -> f32 {
        2. + 2. * PAD + ROW + self.rows_height() + MARGIN
    }

    // The rows, as far open as folding leaves them.
    fn rows_height(&self) -> f32 {
        open_rows(Lesson::ALL.len(), self.onboarding.fold.value)
    }

    // A tip's height before it has been laid out, near enough: its two
    // lines as they wrap at the sidebar's width, and the room below it.
    fn tip_height(&self, tip: &Tip) -> f32 {
        let width = self.sidebar.width - 2. * MARGIN - 2. - 2. * TIP_PAD_X;
        let (line, _) = tip.line();
        let (key, words) = tip.kind.hint();
        let lines = |chars: usize, room: f32, advance: f32| {
            (chars as f32 * advance / room.max(1.)).ceil().max(1.)
        };
        let first = lines(
            line.chars().count(),
            width - ICON - S8 - TIP_X,
            BODY_ADVANCE,
        ) * Type::Body.metrics().1;
        let small = Type::Small.metrics().1;
        let room = width - ICON - S8;
        let second = match key {
            Some(key) if key.is_empty() => 0.,
            Some(key) => {
                let chars = key.chars().count() + 1 + words.chars().count();
                S4 + lines(chars, room, SMALL_ADVANCE) * small
            }
            None => S4 + lines(words.chars().count(), room, SMALL_ADVANCE) * small,
        };
        2. + 2. * TIP_PAD_Y + first + second + MARGIN
    }

    // How much of the sidebar's bottom the list and a tip take. The list's
    // comes from state, so the toasts above it sit right on the first
    // frame; the tip's is its measured height once it has one.
    pub(super) fn corner_height(&self) -> Pixels {
        let g = &self.onboarding;
        let list = if g.list_drawn() {
            self.list_height() * g.size.value.clamp(0., 1.)
        } else {
            0.
        };
        let tip = g
            .tip
            .as_ref()
            .filter(|s| s.presence.visible())
            .map_or(0., |s| {
                g.tip_px.get().unwrap_or_else(|| self.tip_height(&s.tip))
            });
        px(list + tip)
    }

    // An overlay is opening: the lessons it teaches tick (once it closes),
    // and the tips about it have done their job.
    pub(super) fn onboarding_saw(&mut self, overlay: &Overlay, _: &mut Context<Workspace>) {
        let taught = Taught::by(Opened::of(overlay));
        if let Some(lesson) = taught.lesson {
            self.learn(lesson, true);
        }
        if let Some(kind) = taught.ends {
            self.end_tip(kind);
        }
        if let Some(kind) = taught.found {
            self.found_out(kind);
        }
    }

    // A session opened, from the picker, the welcome or the confirm about a
    // live one: whichever way, that is what "reopen a session" teaches.
    pub(super) fn onboarding_reopened(&mut self) {
        let under_overlay = self.overlay.is_some();
        self.learn(Lesson::Sessions, under_overlay);
        self.end_tip(TipKind::Sessions);
    }

    // Looks at what changed since the last frame, and listens for the keys
    // the list teaches on their way to the root. Neither stops them.
    pub(super) fn watch_lessons(
        &mut self,
        root: Stateful<Div>,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> Stateful<Div> {
        self.look_around(window, cx);
        root.capture_action(cx.listener(|this, _: &NextTab, _, cx| this.stepped(true, cx)))
            .capture_action(cx.listener(|this, _: &PrevTab, _, cx| this.stepped(true, cx)))
            .capture_action(cx.listener(|this, _: &SelectTab, _, cx| this.stepped(false, cx)))
            .capture_action(cx.listener(|this, _: &NeedsYou, _, cx| {
                // The switcher closes for it; any other dialog stops it.
                if matches!(this.overlay, None | Some(Overlay::Switcher(_))) {
                    this.onboarding.pointer = None;
                    this.learn(Lesson::NeedsYou, false);
                    cx.notify();
                }
            }))
            .capture_any_mouse_down(cx.listener(|this, _: &MouseDownEvent, _, _| {
                if this.overlay.is_none() {
                    this.onboarding.pointer = Some(Instant::now());
                }
            }))
    }

    // alt+j, alt+k or ctrl+1–9, which do nothing under a dialog.
    fn stepped(&mut self, by_one: bool, cx: &mut Context<Workspace>) {
        if self.overlay.is_some() {
            return;
        }
        let now = Instant::now();
        self.onboarding.pointer = None;
        self.learn(Lesson::Next, false);
        if by_one {
            let steps = &mut self.onboarding.steps;
            steps.retain(|at| now.duration_since(*at) < STEPS_WITHIN);
            steps.push(now);
            if steps.len() >= STEPS && self.kennel.tabs.len() >= SWITCHER_TABS {
                self.offer(Tip::new(TipKind::Switcher));
            }
        }
        cx.notify();
    }

    // Ticks a lesson off. Under a dialog the tick waits to play until it
    // closes; the count and the file have it at once.
    fn learn(&mut self, lesson: Lesson, under_overlay: bool) {
        if !tick_off(&mut self.prefs.onboarding, lesson) {
            return;
        }
        self.save_prefs();
        self.onboarding.echoes.remove(&lesson);
        if under_overlay {
            self.onboarding.held.push(lesson);
        } else {
            self.pop(lesson);
        }
    }

    fn pop(&mut self, lesson: Lesson) {
        let mut tick = Spring::new(0., TICK, TICK_DAMPING);
        tick.set_target(1.);
        if self.onboarding.calm {
            tick.snap();
        }
        self.onboarding.ticks.insert(lesson, tick);
    }

    // The mouse did what an unticked item's key does: its key lights up.
    fn echo(&mut self, lesson: Lesson, now: Instant) {
        let o = &self.prefs.onboarding;
        let g = &mut self.onboarding;
        let count = g.echoed.entry(lesson).or_insert(0);
        if o.list != ListState::Showing || o.is_done(lesson.id()) || *count >= ECHOES || g.calm {
            return;
        }
        *count += 1;
        g.echoes.insert(lesson, now);
    }

    fn frame(&self) -> Frame {
        let now = crate::usage::now();
        Frame {
            active: self.kennel.tab().map(|t| t.id),
            order: self.kennel.tabs.iter().map(|t| t.id).collect(),
            tabs: self
                .kennel
                .tabs
                .iter()
                .map(|t| {
                    let five = self.shown_shares(t.id, now).and_then(|s| s.five);
                    let seen = Seen::new(&t.spec, Shape::of(t), t.unseen, t.running(), five);
                    (t.id, seen)
                })
                .collect(),
            new_tab_open: matches!(self.overlay, Some(Overlay::NewTab(_))),
            places: self.kennel.places(),
        }
    }

    // Once a frame: what changed, the ticks a closed dialog was holding,
    // the list coming and going, and the tip.
    fn look_around(&mut self, window: &mut Window, cx: &mut Context<Workspace>) {
        let now = Instant::now();
        let calm = self.calm(cx);
        self.onboarding.calm = calm;
        let frame = self.frame();
        let woke = match self.onboarding.last_frame.take() {
            Some(before) => self.compare(&before, &frame, now),
            None => false,
        };
        if self.overlay.is_none() {
            for lesson in std::mem::take(&mut self.onboarding.held) {
                self.pop(lesson);
            }
        }
        self.sync_list(now, calm);
        let open = self.overlay.is_none() && self.sidebar_mode(window) != SidebarMode::Hidden;
        let active = self.window_active(cx);
        self.sync_tip(&frame, now, open, active, woke);
        self.onboarding.last_frame = Some(frame);
        self.wake_for(now, cx);
        if self.onboarding.moving() {
            window.request_animation_frame();
        }
    }

    // Echoes, and the tips that what changed is worth. Returns whether a
    // sleeping tab woke.
    fn compare(&mut self, before: &Frame, after: &Frame, now: Instant) -> bool {
        let pointer = self
            .onboarding
            .pointer
            .filter(|at| now.duration_since(*at) < CLICKED);
        let same_tabs = before.tabs.len() == after.tabs.len()
            && after.tabs.keys().all(|id| before.tabs.contains_key(id));
        if let (Some(id), Some(_), true, Some(_)) =
            (after.active, pointer, same_tabs, before.active)
            && after.active != before.active
        {
            // A click on a tab that needed you did what alt+u does.
            let needed = before
                .tabs
                .get(&id)
                .is_some_and(|was| was.shape == Shape::Waiting || was.unseen);
            let lesson = if needed {
                Lesson::NeedsYou
            } else {
                Lesson::Next
            };
            self.echo(lesson, now);
            self.onboarding.pointer = None;
        }
        let changes = changes(before, after);
        for kind in changes.found {
            self.found_out(kind);
        }
        // Tips about a tab name it as its row does.
        let mut offers: Vec<Tip> = changes
            .offers
            .into_iter()
            .filter_map(|tip| match tip.tab {
                Some(id) => self.kennel.by_id(id).map(|tab| Tip {
                    count: tip.count,
                    ..Tip::about(tip.kind, id, tab.name())
                }),
                None => Some(tip),
            })
            .collect();
        if self.kennel.tabs.len() >= FOLDER_TABS && self.kennel.folders.is_empty() {
            offers.push(Tip::new(TipKind::Folders));
        }
        // A new agent tab from the new tab dialog, in a folder where that
        // agent has worked before.
        if before.new_tab_open {
            let added = self
                .kennel
                .tabs
                .iter()
                .filter(|t| !before.tabs.contains_key(&t.id));
            for tab in added {
                if let Some(tip) = self.earlier_sessions(tab) {
                    offers.push(tip);
                }
            }
        }
        for tip in offers {
            self.offer(tip);
        }
        changes.woke
    }

    // What a tip says was found another way: it goes, and never comes.
    fn found_out(&mut self, kind: TipKind) {
        self.end_tip(kind);
        self.read_tip(kind);
    }

    fn earlier_sessions(&self, tab: &crate::app::Tab) -> Option<Tip> {
        let spec = &tab.spec;
        if spec.agent.is_some() || !matches!(spec.provider, Provider::Claude | Provider::Codex) {
            return None;
        }
        let count = self
            .sessions
            .as_deref()?
            .iter()
            .filter(|s| {
                s.provider == spec.provider && kennel::platform::same_folder_text(&s.cwd, &spec.cwd)
            })
            .filter(|s| spec.session.as_deref() != Some(s.id.as_str()))
            .count();
        (count > 0).then(|| Tip {
            tab: Some(tab.id),
            name: spec.provider.label().to_string(),
            count,
            ..Tip::new(TipKind::Sessions)
        })
    }

    // A tip that has something to say. The first one waiting keeps its
    // place, unless the new one is about a tab waiting on you or finished
    // (takes_place); each shows once ever.
    fn offer(&mut self, tip: Tip) {
        let o = &self.prefs.onboarding;
        let g = &self.onboarding;
        let showing = g.tip.as_ref().is_some_and(|s| s.presence.shown());
        if !o.tips || o.has_seen(tip.kind.id()) || showing || !takes_place(g.pending.as_ref(), &tip)
        {
            return;
        }
        self.onboarding.pending = Some(tip);
    }

    // Whether what a tip says is no longer true, as this frame sees it.
    fn tip_over(&self, tip: &Tip, frame: &Frame, woke: bool) -> bool {
        !self.prefs.onboarding.tips || tip_ended(tip, frame, !self.kennel.folders.is_empty(), woke)
    }

    fn end_tip(&mut self, kind: TipKind) {
        let g = &mut self.onboarding;
        if g.pending.as_ref().is_some_and(|t| t.kind == kind) {
            g.pending = None;
        }
        if let Some(shown) = g.tip.as_mut().filter(|s| s.tip.kind == kind) {
            shown.presence.hide(g.calm);
            self.read_tip(kind);
        }
    }

    fn dismiss_tip(&mut self, cx: &mut Context<Workspace>) {
        let calm = self.onboarding.calm;
        if let Some(shown) = &mut self.onboarding.tip {
            shown.presence.hide(calm);
            let kind = shown.tip.kind;
            self.read_tip(kind);
        }
        cx.notify();
    }

    // A tip has been read: it never shows again.
    fn read_tip(&mut self, kind: TipKind) {
        let o = &mut self.prefs.onboarding;
        if !o.has_seen(kind.id()) {
            o.seen.push(kind.id().to_string());
            self.save_prefs();
        }
    }

    // The list comes in, folds, says "all set" and leaves, by the state
    // saved in prefs.
    fn sync_list(&mut self, now: Instant, calm: bool) {
        if self.onboarding.finished(&self.prefs.onboarding, now) {
            self.prefs.onboarding.list = ListState::Finished;
            self.save_prefs();
        }
        let rows = Lesson::ALL.len();
        if self.may_squeeze()
            && let Some((content, room)) = tab_list_room(&self.sidebar.scroll)
        {
            let g = &mut self.onboarding;
            g.squeezed = squeeze(g.squeezed, content, room, rows);
        }
        let has_tab = self.kennel.tab().is_some();
        let folded = self.prefs.onboarding.folded || self.onboarding.squeezed;
        let g = &mut self.onboarding;
        let showing;
        (showing, g.entered) = corner(self.prefs.onboarding.list, has_tab, g.entered);
        if showing && !g.corner.shown() {
            if !g.entered {
                // The first window of a run: it is just there, with the
                // welcome or the tabs it opens with.
                g.corner.show(true);
                g.size = Spring::new(1., OPEN, 1.);
                g.entered = true;
            } else {
                g.corner.show(calm);
                g.size.set_response(OPEN, 1.);
                g.size.set_target(1.);
            }
        } else if !showing && g.corner.shown() {
            g.corner.hide(calm);
            g.size.set_response(CLOSE, 1.);
            g.size.set_target(0.);
        }
        let fold = if folded { 1. } else { 0. };
        if g.fold.target() != fold {
            g.fold.set_response(if folded { CLOSE } else { OPEN }, 1.);
            g.fold.set_target(fold);
        }
        if calm || !g.corner.visible() {
            g.fold.snap();
        }
        if calm {
            g.size.snap();
        }
        if !g.list_drawn() {
            g.all_set = None;
        }
    }

    // Whether the list may fold or open for the tabs' room now: it is
    // showing open or squeezed, nothing about it is moving, and you have
    // not folded or opened it by hand.
    fn may_squeeze(&self) -> bool {
        let g = &self.onboarding;
        let o = &self.prefs.onboarding;
        o.list == ListState::Showing
            && !o.folded
            && !g.kept_open
            && g.all_set.is_none()
            && g.corner.shown()
            && !g.corner.moving()
            && g.size.is_settled()
            && g.fold.is_settled()
    }

    // The tip on screen leaves when its reason ends or its time is up; one
    // waiting shows once nothing is in its way.
    fn sync_tip(&mut self, frame: &Frame, now: Instant, open: bool, active: bool, woke: bool) {
        let calm = self.onboarding.calm;
        let over = self
            .onboarding
            .tip
            .as_ref()
            .filter(|s| s.presence.shown())
            .map(|s| self.tip_over(&s.tip, frame, woke));
        if let Some(shown) = &mut self.onboarding.tip
            && shown.presence.shown()
        {
            match (active, shown.active_since) {
                (true, None) => shown.active_since = Some(now),
                (false, Some(at)) => {
                    shown.lived += now.saturating_duration_since(at);
                    shown.active_since = None;
                }
                _ => {}
            }
            let kind = shown.tip.kind;
            let read = shown.had(now) >= TIP_READ;
            if over == Some(true) || shown.left(now).is_zero() {
                shown.presence.hide(calm);
            }
            if read {
                self.read_tip(kind);
            }
        }
        let dropped = self
            .onboarding
            .pending
            .as_ref()
            .is_some_and(|tip| self.tip_over(tip, frame, woke));
        if dropped {
            self.onboarding.pending = None;
        }
        let g = &self.onboarding;
        let rested = g.last_tip.is_none_or(|at| now >= at + TIP_GAP);
        let clear = g.tip.is_none();
        if open
            && rested
            && clear
            && let Some(tip) = self.onboarding.pending.take()
        {
            self.show_tip(tip, now, active, calm);
        }
    }

    fn show_tip(&mut self, tip: Tip, now: Instant, active: bool, calm: bool) {
        let mut presence = Presence::new(RISE_TOAST, DROP_TOAST);
        presence.show(calm);
        self.onboarding.tip_px.set(None);
        self.onboarding.tip = Some(Shown {
            tip,
            presence,
            lived: Duration::ZERO,
            active_since: active.then_some(now),
        });
        self.onboarding.last_tip = Some(now);
    }

    // One timer for the earliest wait: "all set" ending, a tip being read
    // or its life running out, the gap before a waiting tip.
    fn wake_for(&mut self, now: Instant, cx: &mut Context<Workspace>) {
        let g = &self.onboarding;
        let showing = self.prefs.onboarding.list == ListState::Showing;
        let tip = g
            .tip
            .as_ref()
            .filter(|s| s.presence.shown() && s.active_since.is_some());
        let unread = tip.filter(|s| !self.prefs.onboarding.has_seen(s.tip.kind.id()));
        let waits = [
            g.all_set.filter(|_| showing).map(|at| at + ALL_SET_HOLD),
            unread.map(|s| now + TIP_READ.saturating_sub(s.had(now))),
            tip.map(|s| now + s.left(now)),
            g.pending.as_ref().and(g.last_tip).map(|at| at + TIP_GAP),
        ];
        let at = waits.into_iter().flatten().filter(|at| *at > now).min();
        if at == g.wake_at {
            return;
        }
        self.onboarding.wake_at = at;
        self.onboarding.waker = at.map(|at| {
            cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(at.saturating_duration_since(Instant::now()))
                    .await;
                let _ = this.update(cx, |this, cx| {
                    this.onboarding.wake_at = None;
                    cx.notify();
                });
            })
        });
    }

    // Brings the list back from the start: from the key sheet, the
    // settings, or a demo.
    pub(super) fn show_getting_started(&mut self, cx: &mut Context<Workspace>) {
        self.prefs.onboarding.start_over();
        self.onboarding.start_over();
        self.save_prefs();
        cx.notify();
    }

    // The list's x, and "hide" in the settings, which says nothing since
    // the button there changes to "show again".
    pub(super) fn hide_getting_started(&mut self, say: bool, cx: &mut Context<Workspace>) {
        self.prefs.onboarding.list = ListState::Hidden;
        self.save_prefs();
        if say {
            let text = hidden_text();
            self.toast(text, false, cx);
        }
        cx.notify();
    }

    // A click on the header. Opening a list folded for room keeps it open
    // and saves nothing, since you did not fold it.
    fn fold_getting_started(&mut self, cx: &mut Context<Workspace>) {
        let g = &mut self.onboarding;
        if g.squeezed {
            g.squeezed = false;
            g.kept_open = true;
        } else {
            let o = &mut self.prefs.onboarding;
            o.folded = !o.folded;
            g.kept_open |= !o.folded;
            self.save_prefs();
        }
        cx.notify();
    }

    // The bottom of the sidebar: a tip, then the getting started list.
    pub(super) fn render_corner(&self, cx: &mut Context<Workspace>) -> Option<AnyElement> {
        let g = &self.onboarding;
        let tip = g.tip.as_ref().filter(|s| s.presence.visible());
        if !g.list_drawn() && tip.is_none() {
            return None;
        }
        let t = theme::tokens(cx).clone();
        let measured = tip.is_some();
        let tip = tip.map(|shown| self.render_tip(shown, &t, cx));
        let list = g.list_drawn().then(|| self.render_list_block(&t, cx));
        let tip_px = g.tip_px.clone();
        let rows = Lesson::ALL.len();
        let squeezed = self
            .may_squeeze()
            .then(|| (self.sidebar.scroll.clone(), g.squeezed));
        let me = cx.entity_id();
        Some(
            div()
                .flex()
                .flex_col()
                .flex_none()
                .px(px(MARGIN))
                .children(tip)
                .children(list)
                // Once laid out: the tip's real height, for the toasts
                // standing on it, and whether the tabs above now want the
                // list folded or open. A change draws one more frame.
                .when(measured || squeezed.is_some(), |el| {
                    el.on_children_prepainted(move |bounds, window, _| {
                        let height = bounds.first().map(|b| design(b.size.height));
                        let mut changed = measured && tip_px.replace(height) != height;
                        if let Some((scroll, was)) = &squeezed
                            && let Some((content, room)) = tab_list_room(scroll)
                        {
                            changed |= squeeze(*was, content, room, rows) != *was;
                        }
                        if changed {
                            window.on_next_frame(move |_, cx| cx.notify(me));
                        }
                    })
                })
                .into_any_element(),
        )
    }

    fn render_list_block(&self, t: &Tokens, cx: &mut Context<Workspace>) -> Div {
        let g = &self.onboarding;
        let o = &self.prefs.onboarding;
        let now = Instant::now();
        let ticked = |lesson: Lesson| o.is_done(lesson.id()) && !g.held.contains(&lesson);
        let count = Lesson::ALL.iter().filter(|l| ticked(**l)).count();
        let header = match g.all_set.is_some() {
            true => div()
                .flex()
                .items_center()
                .gap(px(S6))
                .h(px(ROW))
                .px(px(S8))
                .child(icon("icons/check.svg", ICON, t.ok))
                .child(
                    div()
                        .typ(Type::Control)
                        .text_color(t.text_primary)
                        .child("All set"),
                )
                .into_any_element(),
            false => self.render_list_header(count, t, cx).into_any_element(),
        };
        let rows = Lesson::ALL.into_iter().map(|lesson| {
            let done = ticked(lesson);
            let slot = match (done, g.tick(lesson)) {
                // As wide as the drawn circle of the check that takes its
                // place, so ticking it off doesn't change its size.
                (false, _) => div()
                    .size(px(CIRCLE))
                    .rounded_full()
                    .border(stroke(1.5))
                    .border_color(t.text_muted)
                    .into_any_element(),
                (true, None) => icon("icons/circle-check.svg", ICON, t.ok).into_any_element(),
                (true, Some((scale, opacity))) => icon("icons/circle-check.svg", ICON, t.ok)
                    .opacity(opacity)
                    .with_transformation(Transformation::scale(size(scale, scale)))
                    .into_any_element(),
            };
            // Its key at the right end, as quiet text the way a menu shows
            // one. Done, it dims with the words.
            let cap = key_text(
                &lesson.key(),
                if done { t.text_disabled } else { t.text_muted },
            );
            // The mouse did what the key does: a soft accent pill lights
            // behind the key and fades.
            let echo = g.echo(lesson, now).map(|alpha| {
                div()
                    .absolute()
                    .top(px(-S2))
                    .bottom(px(-S2))
                    .left(px(-S6))
                    .right(px(-S6))
                    .rounded_full()
                    .bg(t.accent_soft.opacity(alpha))
            });
            let hover = t.hover;
            // A click does what its key does, so the row is a button the
            // keys reach too.
            ringed(
                div().id(("lesson", lesson as usize)),
                Role::Button,
                lesson.label(),
                t,
            )
            .aria_description(lesson.about())
            .flex()
            .flex_none()
            .items_center()
            .gap(px(S8))
            .h(px(ROW))
            .px(px(S8))
            .rounded(px(R_XS))
            .tooltip(tooltip(lesson.about(), None))
            .tooltip_show_delay(tooltip_delay())
            .hover(move |s| s.bg(hover))
            .on_click(cx.listener(move |_, _, window, cx| {
                window.dispatch_action(lesson.action(), cx);
            }))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size(px(ICON))
                    .child(slot),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .typ(Type::Body)
                    .text_color(if done { t.text_muted } else { t.text_primary })
                    .child(lesson.label()),
            )
            .child(div().relative().flex_none().children(echo).child(cap))
        });
        let cut = g.fold.value > 0.;
        let rows = div()
            .flex()
            .flex_col()
            .when(cut, |el| el.h(px(self.rows_height())).overflow_hidden())
            .children(rows);
        // Closing up, it is cut to the height it has left.
        let share = g.size.value.clamp(0., 1.);
        div()
            .relative()
            .flex_none()
            .pb(px(MARGIN))
            .top(px(g.corner.offset()))
            .opacity(g.corner.opacity())
            .when(share < 1., |el| {
                el.h(px(self.list_height() * share)).overflow_hidden()
            })
            .child(
                div()
                    .flex()
                    .flex_col()
                    .p(px(PAD))
                    .rounded(px(R_CARD))
                    .bg(t.raised)
                    .shadow(t.shadow(Elevation::Raised))
                    .child(header)
                    .child(rows),
            )
    }

    // "Getting started 2/5", folding the list on a click, and its x.
    fn render_list_header(
        &self,
        count: usize,
        t: &Tokens,
        cx: &mut Context<Workspace>,
    ) -> Stateful<Div> {
        let hover = t.hover;
        let turn = -std::f32::consts::FRAC_PI_2 * self.onboarding.fold.value;
        let hide = icon_button(
            "corner-hide",
            IconName::Close.path(),
            "Hide getting started",
            t,
        )
        .tooltip(tooltip("Hide getting started", None))
        .tooltip_show_delay(tooltip_delay())
        .on_click(cx.listener(|this, _, _, cx| this.hide_getting_started(true, cx)));
        let open = self.onboarding.fold.value < 0.5;
        let lit = t.text_primary;
        // Quiet at rest, its title lifting to the full text color under the
        // pointer, like every section heading that folds.
        ringed(div().id("corner-header"), Role::Button, TITLE, t)
            .aria_expanded(open)
            .group(HEADER)
            .flex()
            .items_center()
            .gap(px(S6))
            .h(px(ROW))
            .pl(px(S8))
            // The x's face lines up with the keys below, inside its hit
            // area.
            .pr(px(S2))
            .rounded(px(R_XS))
            .hover(move |s| s.bg(hover))
            .on_click(cx.listener(|this, _, _, cx| this.fold_getting_started(cx)))
            .child(
                div()
                    .typ(Type::Control)
                    .text_color(t.text_muted)
                    .group_hover(HEADER, move |s| s.text_color(lit))
                    .child(TITLE),
            )
            .child(
                div()
                    .typ(Type::Caption)
                    .text_color(t.text_muted)
                    .child(format!("{count}/{}", Lesson::ALL.len())),
            )
            .child(div().flex_1())
            .child(
                icon(IconName::ChevronDown.path(), ICON_SM, t.text_muted)
                    .with_transformation(Transformation::rotate(radians(turn))),
            )
            .child(hide)
    }

    fn render_tip(&self, shown: &Shown, t: &Tokens, cx: &mut Context<Workspace>) -> Div {
        let tip = &shown.tip;
        let glyph = match tip.kind {
            TipKind::Waiting => marks::status(Shape::Waiting, t),
            TipKind::Finished => marks::unseen(t).into_any_element(),
            TipKind::Asleep => marks::status(Shape::Sleeping, t),
            TipKind::Folders => icon("icons/folder.svg", ICON, t.text_muted).into_any_element(),
            TipKind::Switcher => {
                icon(IconName::Search.path(), ICON, t.text_muted).into_any_element()
            }
            TipKind::Sessions => icon(assets::HISTORY, ICON, t.text_muted).into_any_element(),
            TipKind::Brake => icon("icons/pause.svg", ICON, t.text_muted).into_any_element(),
            TipKind::Sleep => marks::status(Shape::Sleeping, t),
            TipKind::Split => {
                icon(IconName::PanelRight.path(), ICON, t.text_muted).into_any_element()
            }
        };
        let (line, name) = tip.line();
        let bold = HighlightStyle {
            font_weight: Some(FontWeight::MEDIUM),
            ..Default::default()
        };
        let text =
            StyledText::new(line).with_highlights((!name.is_empty()).then_some((name, bold)));
        // The key and what it does as one sentence that wraps in a narrow
        // sidebar, the key a step brighter, as the words it is; words with
        // no key to teach under the same indent; and with the key taken
        // away by keys.json, nothing, so the tip is its first line alone.
        let (second, key) = match tip.kind.hint() {
            (Some(key), _) if key.is_empty() => (None, 0..0),
            (Some(key), words) => (Some(format!("{key} {words}")), 0..key.len()),
            (None, words) => (Some(words), 0..0),
        };
        let lit = HighlightStyle {
            color: Some(t.text_secondary),
            font_weight: Some(FontWeight::MEDIUM),
            ..Default::default()
        };
        let second = second.map(|line| {
            div()
                .pl(px(ICON + S8))
                .typ(Type::Small)
                .text_color(t.text_muted)
                .child(
                    StyledText::new(line).with_highlights((!key.is_empty()).then_some((key, lit))),
                )
        });
        // The glyph centers on the first line.
        let glyph_top = (Type::Body.metrics().1 - ICON) / 2.;
        div()
            .relative()
            .flex_none()
            .pb(px(MARGIN))
            .top(px(shown.presence.offset()))
            .opacity(shown.presence.opacity())
            .child(
                div()
                    .id("tip")
                    .relative()
                    .flex()
                    .flex_col()
                    .gap(px(S4))
                    .py(px(TIP_PAD_Y))
                    .px(px(TIP_PAD_X))
                    .rounded(px(R_CARD))
                    .bg(t.raised)
                    .shadow(t.shadow(Elevation::Raised))
                    .child(
                        div()
                            .flex()
                            .items_start()
                            .gap(px(S8))
                            .pr(px(TIP_X))
                            .child(
                                div()
                                    .flex()
                                    .flex_none()
                                    .items_center()
                                    .justify_center()
                                    .size(px(ICON))
                                    .mt(px(glyph_top))
                                    .child(glyph),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .typ(Type::Body)
                                    .text_color(t.text_primary)
                                    .child(text),
                            ),
                    )
                    .children(second)
                    .child(
                        div().absolute().top(px(S4)).right(px(S4)).child(
                            icon_button("tip-close", IconName::Close.path(), "Got it", t)
                                .tooltip(tooltip("Got it", None))
                                .tooltip_show_delay(tooltip_delay())
                                .on_click(cx.listener(|this, _, _, cx| this.dismiss_tip(cx))),
                        ),
                    ),
            )
    }

    // The key sheet's way back to the list, while it is not showing.
    pub(super) fn render_replay(
        &self,
        t: &Tokens,
        cx: &mut Context<Workspace>,
    ) -> Option<Stateful<Div>> {
        if self.prefs.onboarding.list == ListState::Showing {
            return None;
        }
        let hover = t.hover;
        Some(
            ringed(
                div().id("replay-getting-started"),
                Role::Button,
                "Show getting started again",
                t,
            )
            .flex()
            .items_center()
            .gap(px(S6))
            .h(px(ROW))
            // The icon lines up with the mouse lines above, and it and
            // the brighter words set this apart from them as something
            // to click.
            .mx(px(S4))
            .px(px(S8))
            .rounded(px(R_SM))
            .typ(Type::Small)
            .text_color(t.text_primary)
            .hover(move |s| s.bg(hover))
            .on_click(cx.listener(|this, _, window, cx| {
                this.show_getting_started(cx);
                this.close_overlay(window, cx);
            }))
            .child(icon(assets::LIST_CHECKS, ICON, t.text_secondary))
            .child("Show getting started again"),
        )
    }

    // The settings row's button: show the list again, or hide it.
    pub(super) fn getting_started_control(
        &self,
        t: &Tokens,
        cx: &mut Context<Workspace>,
    ) -> AnyElement {
        if self.prefs.onboarding.list == ListState::Showing {
            button_sized("getting-started", "Hide", Kind::Ghost, Size::Md, t)
                .on_click(cx.listener(|this, _, _, cx| this.hide_getting_started(false, cx)))
                .into_any_element()
        } else {
            button_sized(
                "getting-started",
                "Show again",
                Kind::Secondary,
                Size::Md,
                t,
            )
            .on_click(cx.listener(|this, _, _, cx| this.show_getting_started(cx)))
            .into_any_element()
        }
    }

    // fresh starts over as a new install would; learn=ID ticks an item off
    // with its pop, and learn-all every item, which says "all set" and
    // goes; tip=ID shows a tip now, about the first tab; echo=ID rings an
    // item's key; corner-fold and corner-hide are the header's click and
    // its x.
    #[cfg(debug_assertions)]
    pub(super) fn onboarding_demo(&mut self, name: &str, arg: &str, cx: &mut Context<Workspace>) {
        let now = Instant::now();
        let under = self.overlay.is_some();
        match name {
            "fresh" => {
                self.prefs.onboarding = crate::prefs::Onboarding::fresh();
                self.onboarding = Guide::new();
                self.onboarding.entered = true;
                self.onboarding.read = true;
            }
            "learn" => {
                if let Some(lesson) = Lesson::named(arg) {
                    self.learn(lesson, under);
                }
            }
            "learn-all" => {
                for lesson in Lesson::ALL {
                    self.learn(lesson, under);
                }
            }
            "tip" => {
                let Some(kind) = TipKind::ALL.into_iter().find(|k| k.id() == arg) else {
                    return;
                };
                // About a tab it is true of, so it stays; else the first.
                // The sessions tip is about the tab you are on.
                let active = self.kennel.tab().map(|t| t.id);
                let first = self
                    .kennel
                    .tabs
                    .iter()
                    .filter(|t| Some(t.id) != active)
                    .find(|t| match kind {
                        TipKind::Waiting => Shape::of(t) == Shape::Waiting,
                        _ => t.unseen,
                    })
                    .or(self.kennel.tabs.first());
                let tip = match (kind, first) {
                    (TipKind::Waiting | TipKind::Finished, Some(tab)) => {
                        Tip::about(kind, tab.id, tab.name())
                    }
                    (TipKind::Sessions, _) => Tip {
                        tab: active,
                        name: "claude".into(),
                        count: 3,
                        ..Tip::new(kind)
                    },
                    // The tab's share as the share step set it, else the
                    // share the tip comes at.
                    (TipKind::Brake, Some(tab)) => {
                        let share = self.shown_shares(tab.id, crate::usage::now());
                        let five = share.and_then(|s| s.five).unwrap_or(BRAKE_SHARE);
                        Tip {
                            count: five.round() as usize,
                            ..Tip::about(kind, tab.id, tab.name())
                        }
                    }
                    _ => Tip::new(kind),
                };
                let calm = self.onboarding.calm;
                self.onboarding.pending = None;
                self.show_tip(tip, now, true, calm);
            }
            "echo" => {
                if let Some(lesson) = Lesson::named(arg) {
                    self.echo(lesson, now);
                }
            }
            "corner-fold" => self.fold_getting_started(cx),
            "corner-hide" => self.hide_getting_started(true, cx),
            _ => {}
        }
        cx.notify();
    }
}

// The tab list's height and the height it has to show it in, as last laid
// out.
// How tall this many rows stand, folded by fold (1 is shut).
fn open_rows(rows: usize, fold: f32) -> f32 {
    rows as f32 * ROW * (1. - fold)
}

fn tab_list_room(scroll: &ScrollHandle) -> Option<(f32, f32)> {
    let content = scroll.bounds_for_item(0)?.size.height;
    Some((design(content), design(scroll.bounds().size.height)))
}

// Whether the list should be folded for room: once the tabs overflow, and
// until they would fit with its `rows` open again, so it never flips back
// and forth at the edge.
fn squeeze(squeezed: bool, content: f32, room: f32, rows: usize) -> bool {
    if squeezed {
        content + rows as f32 * ROW > room
    } else {
        content > room + 0.5
    }
}

// Whether the list shows, and whether it has waited (true) so that it rises
// in when it does instead of just being there. The welcome (or a
// workspace's empty pane) already says how to start a tab, so the list
// waits for one: two calls to the same first step would compete. Waiting
// from the first window on, it rises in with the first tab.
fn corner(list: ListState, has_tab: bool, entered: bool) -> (bool, bool) {
    (list == ListState::Showing && has_tab, entered || !has_tab)
}

// What the toast says once getting started is hidden: where it comes
// back, with the key while there is one.
fn hidden_text() -> String {
    keys::fill("Getting started is hidden. All keys[ ({help})] brings it back")
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::{
        ALL_SET_HOLD, ECHO, Frame, Guide, Lesson, Opened, ROW, Seen, Shape, Spring, TICK,
        TICK_DAMPING, TIP_NAME, Taught, Tip, TipKind, all_done, braked, changes, corner, crowded,
        open_rows, past_share, squeeze, takes_place, tick_off, tip_ended,
    };
    use crate::platform::System;
    use crate::prefs::{ListState, Onboarding, TIPS};
    use kennel::provider::Provider;
    use kennel::state::TabSpec;

    const FRAME: f32 = 1. / 60.;

    #[test]
    fn tips_say_whole_sentences() {
        let sessions = |count| Tip {
            name: "claude".into(),
            count,
            ..Tip::new(TipKind::Sessions)
        };
        assert_eq!(
            sessions(1).line().0,
            "1 earlier claude session in this folder"
        );
        assert_eq!(
            sessions(3).line().0,
            "3 earlier claude sessions in this folder"
        );
        let waiting = Tip::about(TipKind::Waiting, 1, "rate limiter".into());
        assert_eq!(
            waiting.line(),
            ("rate limiter is waiting on you".into(), 0..12)
        );
        let finished = Tip::about(TipKind::Finished, 2, "api tests".into());
        assert_eq!(finished.line(), ("api tests finished".into(), 0..9));
        let long = Tip::about(TipKind::Finished, 1, "a".repeat(40));
        assert!(long.name.chars().count() <= TIP_NAME);
        let brake = Tip {
            count: 21,
            ..Tip::about(TipKind::Brake, 3, "rate limiter".into())
        };
        assert_eq!(
            brake.line(),
            (
                "rate limiter has used ~21% of your 5-hour window".into(),
                0..12
            )
        );
        assert_eq!(
            Tip::new(TipKind::Sleep).line(),
            ("Tabs you're not using can sleep".into(), 0..0)
        );
        assert_eq!(
            TipKind::Sleep.hint(),
            (
                Some("alt+shift+z".into()),
                "sleeps every idle tab but this one, and enter wakes one where it was".into()
            )
        );
    }

    #[test]
    fn every_tip_has_an_id_the_prefs_know() {
        // So a veteran never sees it.
        assert!(TipKind::ALL.iter().all(|k| TIPS.contains(&k.id())));
        assert_eq!(TipKind::ALL.len(), TIPS.len());
        for kind in TipKind::ALL {
            if let (Some(_), _) = kind.hint() {
                assert!(!kind.hint().1.is_empty(), "{kind:?}");
            }
        }
    }

    #[test]
    fn a_tip_without_a_key_keeps_its_words() {
        // The brake tip teaches the tab menu, not a key: its words stay
        // whatever keys.json says.
        let (key, words) = TipKind::Brake.hint();
        assert_eq!(key, None);
        assert!(words.starts_with("Right-click it and pick Set a brake"));
        // A tip whose key keys.json took away has "" for it, and its line
        // goes; the sleep tip's second key goes with its clause.
        crate::keys::set_for_test("wake-tab", &[]);
        assert_eq!(
            TipKind::Sleep.hint().1,
            "sleeps every idle tab but this one"
        );
        crate::keys::set_for_test("sleep-idle", &[]);
        assert_eq!(TipKind::Sleep.hint().0, Some(String::new()));
    }

    #[test]
    fn hiding_getting_started_says_where_it_comes_back() {
        assert_eq!(
            super::hidden_text(),
            "Getting started is hidden. All keys (alt+/) brings it back"
        );
        crate::keys::set_for_test("help", &[]);
        assert_eq!(
            super::hidden_text(),
            "Getting started is hidden. All keys brings it back"
        );
    }

    fn seen(five: Option<f64>, braked: bool, agent_running: bool) -> Seen {
        Seen {
            shape: Shape::Working,
            unseen: false,
            braked,
            five,
            agent_running,
        }
    }

    fn frame(tabs: Vec<(u64, Seen)>) -> Frame {
        Frame {
            active: Some(1),
            order: tabs.iter().map(|(id, _)| *id).collect(),
            tabs: tabs.into_iter().collect(),
            new_tab_open: false,
            places: 1,
        }
    }

    #[test]
    fn the_brake_tip_comes_once_a_share_reaches_twenty() {
        let at = |five: Option<f64>| frame(vec![(1, seen(five, false, true))]);
        assert!(past_share(&at(None), &at(Some(12.))).is_empty());
        assert!(past_share(&at(Some(12.)), &at(Some(19.5))).is_empty());
        assert_eq!(past_share(&at(Some(19.5)), &at(Some(20.))), [(1, 20.)]);
        // The first report already past it counts too.
        assert_eq!(past_share(&at(None), &at(Some(34.))), [(1, 34.)]);
        // It stays offered while the share stays past it, so a tip waiting
        // its turn when the share got there does not cost it.
        assert_eq!(past_share(&at(Some(21.)), &at(Some(22.))), [(1, 22.)]);
        // A tab with a brake of its own needs no tip.
        let braked = frame(vec![(1, seen(Some(25.), true, true))]);
        assert!(past_share(&at(Some(10.)), &braked).is_empty());
        // Nor does a tab new this frame.
        let new = frame(vec![(2, seen(Some(25.), false, true))]);
        assert!(past_share(&at(Some(10.)), &new).is_empty());
    }

    #[test]
    fn the_sleep_tip_needs_three_running_agents() {
        let tabs = |running: &[bool]| {
            frame(
                (1..)
                    .zip(running)
                    .map(|(id, &r)| (id, seen(None, false, r)))
                    .collect(),
            )
        };
        assert!(!crowded(&tabs(&[true, true])));
        assert!(!crowded(&tabs(&[true, true, false, false])));
        assert!(crowded(&tabs(&[true, true, true])));
    }

    #[test]
    fn a_tick_pops_a_little_past_full_size_and_rests() {
        let mut guide = Guide::new();
        let mut tick = Spring::new(0., TICK, TICK_DAMPING);
        tick.set_target(1.);
        guide.ticks.insert(Lesson::Next, tick);
        let (scale, opacity) = guide.tick(Lesson::Next).unwrap();
        assert_eq!((scale, opacity), (0.5, 0.));
        let mut largest: f32 = 0.;
        let mut t = 0.;
        while guide.moving() && t < 2. {
            guide.step(FRAME, Instant::now(), false);
            if let Some((scale, _)) = guide.tick(Lesson::Next) {
                largest = largest.max(scale);
            }
            t += FRAME;
        }
        assert!(largest > 1.02 && largest < 1.08, "{largest}");
        assert!(t < 0.8, "{t}");
        assert!(guide.tick(Lesson::Next).is_none() && !guide.moving());
    }

    #[test]
    fn the_list_folds_when_tabs_overflow_and_opens_once_they_would_fit() {
        let n = Lesson::ALL.len();
        let rows = n as f32 * ROW;
        // Open, with room to spare and then without.
        assert!(!squeeze(false, 400., 406., n));
        assert!(squeeze(false, 430., 406., n));
        // Folded, the list gave the tabs its rows' room: it stays folded
        // until they would fit with the rows back.
        assert!(squeeze(true, 430., 406. + rows, n));
        assert!(squeeze(true, 407., 406. + rows, n));
        assert!(!squeeze(true, 406., 406. + rows, n));
        assert!(!squeeze(false, 406., 406., n));
    }

    #[test]
    fn the_list_waits_for_the_first_tab_and_rises_in_with_it() {
        // Under the welcome it stays hidden, and remembers that it waited.
        assert_eq!(corner(ListState::Showing, false, false), (false, true));
        // The first tab then brings it in with motion, not a snap.
        assert_eq!(corner(ListState::Showing, true, true), (true, true));
        // A first window that opens with tabs has it just there.
        assert_eq!(corner(ListState::Showing, true, false), (true, false));
        // Put away or finished, no tab brings it back.
        for list in [ListState::Hidden, ListState::Finished] {
            assert!(!corner(list, true, true).0);
            assert!(!corner(list, false, false).0);
        }
    }

    #[test]
    fn a_brake_set_from_the_menu_is_seen() {
        let frame = |tabs: &[(u64, bool)]| {
            frame(
                tabs.iter()
                    .map(|&(id, b)| (id, seen(None, b, true)))
                    .collect(),
            )
        };
        let before = frame(&[(1, false), (2, true)]);
        assert_eq!(braked(&before, &frame(&[(1, true), (2, true)])), [1]);
        // Kept, taken off, or on a tab that is new this frame: no tick.
        assert!(braked(&before, &frame(&[(1, false), (2, true)])).is_empty());
        assert!(braked(&before, &frame(&[(1, false), (2, false)])).is_empty());
        assert!(braked(&before, &frame(&[(1, false), (2, true), (3, true)])).is_empty());
    }

    #[test]
    fn an_echo_fades_once_and_calm_skips_it() {
        let mut guide = Guide::new();
        let start = Instant::now();
        guide.echoes.insert(Lesson::Next, start);
        assert_eq!(guide.echo(Lesson::Next, start), Some(1.));
        let half = guide.echo(Lesson::Next, start + ECHO / 2).unwrap();
        assert!((half - 0.125).abs() < 1e-3, "{half}");
        guide.step(FRAME, start + ECHO, false);
        assert!(guide.echo(Lesson::Next, start + ECHO).is_none() && !guide.moving());
        guide.echoes.insert(Lesson::Keys, start);
        guide.step(0., start, true);
        assert!(guide.echoes.is_empty());
    }

    #[test]
    fn opening_a_dialog_ticks_what_it_teaches() {
        let taught = |opened| Taught::by(opened);
        assert_eq!(taught(Opened::NewTab).lesson, Some(Lesson::NewTab));
        assert_eq!(taught(Opened::Help).lesson, Some(Lesson::Keys));
        let picker = taught(Opened::Picker);
        assert_eq!(
            (picker.lesson, picker.ends),
            (Some(Lesson::Sessions), Some(TipKind::Sessions))
        );
        let switcher = taught(Opened::Switcher);
        assert_eq!(
            (switcher.lesson, switcher.ends),
            (None, Some(TipKind::Switcher))
        );
        // Opening usage, which only lists shares and brakes, ticks nothing,
        // nor do the timeline and who wrote a line, which the list no longer
        // teaches.
        assert_eq!(taught(Opened::Usage), Taught::default());
        assert_eq!(taught(Opened::Other), Taught::default());
    }

    fn spec(provider: Provider, agent: Option<&str>, brake: Option<u8>) -> TabSpec {
        TabSpec {
            chosen_account: None,
            name: None,
            cwd: "/home/me/api".into(),
            provider,
            session: None,
            folder: None,
            above: None,
            agent: agent.map(str::to_string),
            note: None,
            pinned: false,
            screen: None,
            brake,
            forked_from: None,
            not_run: None,
            workspace: None,
            pane: None,
            account: None,
        }
    }

    #[test]
    fn a_tab_is_seen_braked_by_its_brake_and_running_only_as_an_agent() {
        let seen = |spec: &TabSpec, running| Seen::new(spec, Shape::Working, false, running, None);
        let claude = spec(Provider::Claude, None, None);
        assert!(!seen(&claude, true).braked);
        assert!(seen(&spec(Provider::Claude, None, Some(30)), true).braked);
        assert!(seen(&claude, true).agent_running);
        assert!(!seen(&claude, false).agent_running);
        // A plain shell never counts toward the sleep tip; a custom agent,
        // which runs as a shell tab, does.
        assert!(!seen(&spec(Provider::Shell, None, None), true).agent_running);
        assert!(seen(&spec(Provider::Shell, Some("aider"), None), true).agent_running);
    }

    #[test]
    fn a_tip_ends_once_what_it_says_stops_holding() {
        let about = |kind, id| Tip {
            tab: Some(id),
            ..Tip::new(kind)
        };
        let two = frame(vec![
            (1, seen(Some(25.), false, true)),
            (2, shaped(Shape::Waiting, true)),
        ]);
        let one = frame(vec![(1, seen(Some(25.), false, true))]);
        // The brake tip lasts as long as its tab.
        assert!(!tip_ended(&about(TipKind::Brake, 2), &two, false, false));
        assert!(tip_ended(&about(TipKind::Brake, 2), &one, false, false));
        // A waiting tip ends once you are on the tab or it stops waiting.
        assert!(!tip_ended(&about(TipKind::Waiting, 2), &two, false, false));
        assert!(tip_ended(&about(TipKind::Waiting, 1), &two, false, false));
        let on_two = Frame {
            active: Some(2),
            ..frame(vec![(2, shaped(Shape::Waiting, true))])
        };
        assert!(tip_ended(
            &about(TipKind::Waiting, 2),
            &on_two,
            false,
            false
        ));
        // "in this folder" holds only while you are on its tab.
        assert!(!tip_ended(&about(TipKind::Sessions, 1), &one, false, false));
        assert!(tip_ended(&about(TipKind::Sessions, 2), &two, false, false));
        assert!(tip_ended(&Tip::new(TipKind::Folders), &one, true, false));
        assert!(!tip_ended(&Tip::new(TipKind::Folders), &one, false, false));
        assert!(tip_ended(&Tip::new(TipKind::Asleep), &one, false, true));
        assert!(!tip_ended(&Tip::new(TipKind::Sleep), &one, false, true));
    }

    #[test]
    fn a_tab_waiting_on_you_goes_ahead_of_a_tip_waiting_its_turn() {
        let sleep = Tip::new(TipKind::Sleep);
        let waiting = Tip::new(TipKind::Waiting);
        let finished = Tip::new(TipKind::Finished);
        assert!(takes_place(None, &sleep));
        assert!(!takes_place(Some(&sleep), &Tip::new(TipKind::Brake)));
        assert!(takes_place(Some(&sleep), &waiting));
        assert!(takes_place(Some(&Tip::new(TipKind::Brake)), &finished));
        // Among those told as they happen, the first keeps its place.
        assert!(!takes_place(Some(&waiting), &finished));
    }

    fn shaped(shape: Shape, agent_running: bool) -> Seen {
        Seen {
            shape,
            ..seen(None, false, agent_running)
        }
    }

    fn kinds(tips: &[Tip]) -> Vec<(TipKind, Option<u64>)> {
        tips.iter().map(|t| (t.kind, t.tab)).collect()
    }

    #[test]
    fn a_brake_set_ends_its_tip() {
        let before = frame(vec![(1, seen(None, false, true))]);
        let after = frame(vec![(1, seen(None, true, true))]);
        assert_eq!(changes(&before, &after).found, [TipKind::Brake]);
        // Nothing set, nothing found.
        assert!(changes(&before, &before).found.is_empty());
    }

    #[test]
    fn a_tab_asleep_ends_the_sleep_tip_and_one_waking_is_told() {
        let before = frame(vec![
            (1, shaped(Shape::Running, true)),
            (2, shaped(Shape::Running, true)),
        ]);
        let after = frame(vec![
            (1, shaped(Shape::Running, true)),
            (2, shaped(Shape::Sleeping, false)),
        ]);
        let c = changes(&before, &after);
        assert_eq!(c.found, [TipKind::Sleep]);
        assert_eq!(kinds(&c.offers), [(TipKind::Asleep, None)]);
        assert!(!c.woke);
        let c = changes(&after, &before);
        assert!(c.woke && c.found.is_empty());
    }

    #[test]
    fn a_tab_waiting_on_you_comes_before_the_sleep_and_brake_tips() {
        let running = |shape, five| Seen {
            five,
            ..shaped(shape, true)
        };
        let before = frame(vec![
            (1, running(Shape::Working, None)),
            (2, running(Shape::Working, Some(10.))),
            (3, running(Shape::Working, None)),
        ]);
        let after = frame(vec![
            (1, running(Shape::Working, None)),
            (2, running(Shape::Working, Some(22.))),
            (3, running(Shape::Waiting, None)),
        ]);
        // Three agents running, one past a fifth of the window, and one
        // waiting on you in another tab: the waiting one is offered first.
        assert_eq!(
            kinds(&changes(&before, &after).offers),
            [
                (TipKind::Waiting, Some(3)),
                (TipKind::Brake, Some(2)),
                (TipKind::Sleep, None),
                (TipKind::Split, None),
            ]
        );
        // With two panes on screen, splitting needs no tip, ever.
        let split = Frame {
            places: 2,
            ..frame(vec![(1, running(Shape::Working, None))])
        };
        let c = changes(&after, &split);
        assert!(c.found.contains(&TipKind::Split));
        let mut busy = frame(after.tabs.clone().into_iter().collect());
        busy.places = 2;
        assert!(!kinds(&changes(&after, &busy).offers).contains(&(TipKind::Split, None)));
        let brake = &changes(&before, &after).offers[1];
        assert_eq!(brake.count, 22);
        // Two running: no sleep tip.
        let two = frame(vec![
            (1, running(Shape::Working, None)),
            (2, running(Shape::Working, None)),
        ]);
        assert!(changes(&two, &two).offers.is_empty());
    }

    fn ticked(ids: &[&str]) -> Onboarding {
        Onboarding {
            done: ids.iter().map(|id| id.to_string()).collect(),
            ..Onboarding::fresh()
        }
    }

    fn basics() -> Vec<&'static str> {
        Lesson::ALL.iter().map(|l| l.id()).collect()
    }

    #[test]
    fn every_lesson_names_a_key_the_table_knows() {
        for lesson in Lesson::ALL {
            let id = lesson.key_id();
            assert!(crate::keys::index(id).is_some(), "{id}");
            for system in [System::Linux, System::Windows, System::Mac] {
                assert!(!crate::keys::defaults(system, id).is_empty(), "{id}");
            }
        }
        // The list is the daily keys alone.
        assert_eq!(
            basics(),
            ["new-tab", "sessions", "next", "needs-you", "keys"]
        );
    }

    #[test]
    fn a_lesson_ticks_once_and_only_while_the_list_shows() {
        let mut o = Onboarding::fresh();
        assert!(tick_off(&mut o, Lesson::NewTab));
        assert!(!tick_off(&mut o, Lesson::NewTab));
        assert_eq!(o.done, ["new-tab"]);
        let mut hidden = Onboarding {
            list: ListState::Hidden,
            ..Onboarding::fresh()
        };
        assert!(!tick_off(&mut hidden, Lesson::NewTab));
        assert!(hidden.done.is_empty());
    }

    #[test]
    fn the_rows_follow_the_fold() {
        assert_eq!(open_rows(5, 0.), 5. * ROW);
        assert_eq!(open_rows(5, 1.), 0.);
        assert_eq!(open_rows(4, 0.5), 2. * ROW);
    }

    #[test]
    fn the_last_tick_says_all_set_and_finishes_the_list() {
        let start = Instant::now();
        let mut guide = Guide::new();
        // Read with one item to go: nothing to say yet.
        let mut o = ticked(&basics()[..4]);
        assert!(!all_done(&o));
        assert!(!guide.finished(&o, start));
        assert!(guide.all_set.is_none());
        o.done.push("keys".into());
        assert!(all_done(&o));
        assert!(!guide.finished(&o, start));
        assert!(guide.all_set.is_some(), "all set holds a moment");
        assert!(!guide.finished(&o, start + ALL_SET_HOLD / 2));
        assert!(guide.finished(&o, start + ALL_SET_HOLD));
        // A tick still held under a dialog waits for it to close.
        let mut held = Guide::new();
        assert!(!held.finished(&ticked(&basics()[..4]), start));
        held.held.push(Lesson::Keys);
        assert!(!held.finished(&ticked(&basics()), start) && held.all_set.is_none());
    }

    // An older kennel went on from the basics to undo, who wrote a line and
    // the brake. A list it left there loads, and is done at once, with no
    // "all set" for what an earlier run ticked; the ids it saved stay.
    #[test]
    fn a_list_saved_on_the_old_safety_nets_is_done_at_once() {
        let start = Instant::now();
        let mut old = basics();
        old.extend(["undo", "who-wrote"]);
        let o = ticked(&old);
        let mut guide = Guide::new();
        assert!(guide.finished(&o, start));
        assert!(guide.all_set.is_none() && !guide.moving());
        assert!(o.is_done("undo") && o.is_done("who-wrote"));
        // Only the basics count: the old items alone finish nothing.
        let mut early = Guide::new();
        assert!(!early.finished(&ticked(&["new-tab", "undo", "who-wrote", "brake"]), start));
    }

    #[test]
    fn show_again_starts_unticked() {
        let mut o = ticked(&basics());
        o.list = ListState::Finished;
        o.folded = true;
        o.seen = vec!["waiting".into()];
        o.start_over();
        assert_eq!(o.list, ListState::Showing);
        assert!(o.done.is_empty() && !o.folded && o.has_seen("waiting"));
        let mut guide = Guide::new();
        guide.all_set = Some(Instant::now());
        guide.start_over();
        assert!(guide.all_set.is_none() && !guide.moving());
        // Shown again and ticked through in this run, it says "all set".
        let start = Instant::now();
        assert!(!guide.finished(&ticked(&basics()), start));
        assert!(guide.all_set.is_some());
    }
}
