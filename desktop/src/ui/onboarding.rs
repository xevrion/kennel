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
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::assets::IconNamed;
use gpui_kit::component::IconName;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use kennel::provider::Provider;
use kennel::text::fit;

use super::controls::{
    Kind, Size, TOOLTIP_DELAY, button_sized, icon, icon_button, keycap, keycap_disabled, tooltip,
};
use super::fx::{Presence, TabId};
use super::glass;
use super::marks::{self, Shape};
use super::spring::Spring;
use super::style::px;
use super::style::{
    CLOSE, DROP_TOAST, H_KEYCAP, LOCATE, OPEN, R_MD, R_SM, R_XS, RISE_TOAST, S2, S4, S6, S8, S10,
    S12, STAGGER, Type, TypeExt, design,
};
use super::theme::{self, Elevation, Tokens};
use super::workspace::{Overlay, SidebarMode, Workspace};
use crate::actions::{Help, NeedsYou, NewTab, NextTab, OpenSession, PrevTab, SelectTab};
use crate::assets;
use crate::keys;
use crate::prefs::ListState;

// A tick pops in on a spring that overshoots a little, then settles.
const TICK: f32 = 0.22;
const TICK_DAMPING: f32 = 0.62;
// The ring on a keycap after the mouse did what its key does, at most a
// few times per item in a run.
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
// On a new install the list arrives after the welcome's three chunks.
const ENTRANCE: Duration = Duration::from_millis(2 * STAGGER.as_millis() as u64 + 300);
// The folders tip comes with this many tabs; the switcher tip with this
// many, once alt+j or alt+k has gone round a few times in a short while.
const FOLDER_TABS: usize = 5;
const SWITCHER_TABS: usize = 6;
const STEPS: usize = 4;
const STEPS_WITHIN: Duration = Duration::from_secs(6);

// The list: its header and rows, its padding, and the room around it.
const ROW: f32 = 28.;
const PAD: f32 = S4;
const MARGIN: f32 = S8;
// A tip's text: its padding, the room the x keeps on the first line, and
// average advances to tell how many lines a line of copy wraps to.
const TIP_PAD_Y: f32 = S10;
const TIP_PAD_X: f32 = S12;
const TIP_X: f32 = 24.;
const BODY_ADVANCE: f32 = 6.8;
const SMALL_ADVANCE: f32 = 6.2;
// A name in a tip is cut to this many columns.
const TIP_NAME: usize = 24;

// The five things the list teaches, in its order.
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
            Lesson::Keys => "Every key",
        }
    }

    // The key it teaches, as keys.json may have moved it.
    fn key(self) -> String {
        keys::key(match self {
            Lesson::NewTab => "new-tab",
            Lesson::Sessions => "open-session",
            Lesson::Next => "next-tab",
            Lesson::NeedsYou => "needs-you",
            Lesson::Keys => "help",
        })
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

// The one-time tips, by what they explain.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum TipKind {
    Waiting,
    Finished,
    Asleep,
    Folders,
    Switcher,
    Sessions,
}

impl TipKind {
    #[cfg(debug_assertions)]
    const ALL: [TipKind; 6] = [
        TipKind::Waiting,
        TipKind::Finished,
        TipKind::Asleep,
        TipKind::Folders,
        TipKind::Switcher,
        TipKind::Sessions,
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
        }
    }

    // The key it teaches, "" when keys.json took it away, and what the key
    // does.
    fn hint(self) -> (String, &'static str) {
        let (id, does) = match self {
            TipKind::Waiting | TipKind::Finished => ("needs-you", "goes there"),
            TipKind::Asleep => ("wake-tab", "wakes one where it was"),
            TipKind::Folders => ("new-folder", "makes one, then drag tabs in"),
            TipKind::Switcher => ("quick-switch", "then type part of its name"),
            TipKind::Sessions => ("open-session", "reopens one"),
        };
        (keys::key(id), does)
    }
}

// A tip and what it is about: a tab for waiting and finished, and for
// sessions the new tab and how many earlier sessions its folder has.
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

    // The first line, and how many of its leading bytes are a tab's name,
    // which is set a step bolder.
    fn line(&self) -> (String, usize) {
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
        };
        match self.kind {
            TipKind::Waiting | TipKind::Finished => (text, name),
            _ => (text, 0),
        }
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

// What the last frame saw, to tell what changed since.
struct Frame {
    active: Option<TabId>,
    tabs: HashMap<TabId, (Shape, bool)>,
    new_tab_open: bool,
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
    // Whether the list has come in yet this run. Only the first window of
    // a new install plays its entrance; later it is just there.
    entered: bool,
    // Ticks popping in, and ticks earned under a dialog, which wait for it
    // to close so they are seen.
    ticks: HashMap<Lesson, Spring>,
    held: Vec<Lesson>,
    // When the fifth tick landed: "all set" holds a moment, then the list
    // goes.
    all_set: Option<Instant>,
    // The rings on keycaps, and how many each item has had this run.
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
}

impl Workspace {
    // The list's height with its rows folded `fold` of the way, from its
    // border to the room below it.
    fn list_height(&self) -> f32 {
        let rows = Lesson::ALL.len() as f32 * ROW * (1. - self.onboarding.fold.value);
        2. + 2. * PAD + ROW + rows + MARGIN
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
        let first = lines(line.chars().count(), width - 14. - S8 - TIP_X, BODY_ADVANCE) * 18.;
        let cap = 10. + key.chars().count() as f32 * 6.6;
        let second = if key.is_empty() {
            0.
        } else {
            let words = lines(words.len(), width - 14. - S8 - cap - S6, SMALL_ADVANCE) * 16.;
            S4 + words.max(H_KEYCAP)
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
        match overlay {
            Overlay::NewTab(_) => self.learn(Lesson::NewTab, true),
            Overlay::Picker(_) => {
                self.learn(Lesson::Sessions, true);
                self.end_tip(TipKind::Sessions);
            }
            Overlay::Help => self.learn(Lesson::Keys, true),
            Overlay::Switcher(_) => self.end_tip(TipKind::Switcher),
            _ => {}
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
        let o = &mut self.prefs.onboarding;
        if o.list != ListState::Showing || o.is_done(lesson.id()) {
            return;
        }
        o.done.push(lesson.id().to_string());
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

    // The mouse did what an unticked item's key does: its keycap rings.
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
        Frame {
            active: self.kennel.tab().map(|t| t.id),
            tabs: self
                .kennel
                .tabs
                .iter()
                .map(|t| (t.id, (Shape::of(t), t.unseen)))
                .collect(),
            new_tab_open: matches!(self.overlay, Some(Overlay::NewTab(_))),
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
        self.onboarding.last_frame = Some(frame);
        if self.overlay.is_none() {
            for lesson in std::mem::take(&mut self.onboarding.held) {
                self.pop(lesson);
            }
        }
        self.sync_list(now, calm);
        let open = self.overlay.is_none() && self.sidebar_mode(window) != SidebarMode::Hidden;
        let active = self.window_active(cx);
        self.sync_tip(now, open, active, woke, calm);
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
                .is_some_and(|(shape, unseen)| *shape == Shape::Waiting || *unseen);
            let lesson = if needed {
                Lesson::NeedsYou
            } else {
                Lesson::Next
            };
            self.echo(lesson, now);
            self.onboarding.pointer = None;
        }
        let mut woke = false;
        let mut offers = Vec::new();
        for tab in &self.kennel.tabs {
            let Some(&(was, was_unseen)) = before.tabs.get(&tab.id) else {
                continue;
            };
            let (shape, unseen) = after.tabs[&tab.id];
            let elsewhere = after.active != Some(tab.id);
            if shape == Shape::Waiting && was != Shape::Waiting && elsewhere {
                offers.push(Tip::about(TipKind::Waiting, tab.id, tab.name()));
            }
            if unseen && !was_unseen && elsewhere {
                offers.push(Tip::about(TipKind::Finished, tab.id, tab.name()));
            }
            if shape == Shape::Sleeping && was != Shape::Sleeping {
                offers.push(Tip::new(TipKind::Asleep));
            }
            woke |= was == Shape::Sleeping && shape != Shape::Sleeping;
        }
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
        woke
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
    // place; each shows once ever.
    fn offer(&mut self, tip: Tip) {
        let o = &self.prefs.onboarding;
        let g = &self.onboarding;
        let showing = g.tip.as_ref().is_some_and(|s| s.presence.shown());
        if !o.tips || o.has_seen(tip.kind.id()) || g.pending.is_some() || showing {
            return;
        }
        self.onboarding.pending = Some(tip);
    }

    // Whether what a tip says is no longer true.
    fn tip_over(&self, tip: &Tip, woke: bool) -> bool {
        let tab = tip.tab.and_then(|id| self.kennel.by_id(id));
        let active = self.kennel.tab().map(|t| t.id);
        !self.prefs.onboarding.tips
            || match tip.kind {
                TipKind::Waiting => {
                    tab.is_none_or(|t| Some(t.id) == active || Shape::of(t) != Shape::Waiting)
                }
                TipKind::Finished => tab.is_none_or(|t| Some(t.id) == active || !t.unseen),
                TipKind::Asleep => woke,
                TipKind::Folders => !self.kennel.folders.is_empty(),
                // "in this folder" only holds while you are on its tab.
                TipKind::Sessions => tab.is_none_or(|t| Some(t.id) != active),
                TipKind::Switcher => false,
            }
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
        let all_done = Lesson::ALL
            .iter()
            .all(|l| self.prefs.onboarding.is_done(l.id()));
        let showing = self.prefs.onboarding.list == ListState::Showing;
        let g = &mut self.onboarding;
        if showing && all_done && g.held.is_empty() && g.all_set.is_none() {
            g.all_set = Some(now);
        }
        if showing && g.all_set.is_some_and(|at| now >= at + ALL_SET_HOLD) {
            self.prefs.onboarding.list = ListState::Finished;
            self.save_prefs();
        }
        if self.may_squeeze()
            && let Some((content, room)) = tab_list_room(&self.sidebar.scroll)
        {
            let g = &mut self.onboarding;
            g.squeezed = squeeze(g.squeezed, content, room);
        }
        let showing = self.prefs.onboarding.list == ListState::Showing;
        let folded = self.prefs.onboarding.folded || self.onboarding.squeezed;
        let welcome = self.fx.welcome;
        let g = &mut self.onboarding;
        if showing && !g.corner.shown() {
            if !g.entered {
                // A new install's first window: after the welcome's chunks.
                match welcome {
                    Some(at) if now < at + ENTRANCE => return,
                    Some(_) => g.corner.show(calm),
                    None => g.corner.show(true),
                }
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
    fn sync_tip(&mut self, now: Instant, open: bool, active: bool, woke: bool, calm: bool) {
        let over = self
            .onboarding
            .tip
            .as_ref()
            .filter(|s| s.presence.shown())
            .map(|s| self.tip_over(&s.tip, woke));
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
            .is_some_and(|tip| self.tip_over(tip, woke));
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
    // or its life running out, the gap before a waiting tip, the list's
    // entrance.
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
            self.fx
                .welcome
                .filter(|_| showing && !g.entered)
                .map(|at| at + ENTRANCE),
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
        let o = &mut self.prefs.onboarding;
        o.list = ListState::Showing;
        o.done.clear();
        o.folded = false;
        let g = &mut self.onboarding;
        g.entered = true;
        g.squeezed = false;
        g.kept_open = false;
        g.held.clear();
        g.ticks.clear();
        g.all_set = None;
        g.echoed.clear();
        self.save_prefs();
        cx.notify();
    }

    // The list's x, and "hide" in the settings, which says nothing since
    // the button there changes to "show again".
    pub(super) fn hide_getting_started(&mut self, say: bool, cx: &mut Context<Workspace>) {
        self.prefs.onboarding.list = ListState::Hidden;
        self.save_prefs();
        if say {
            let text = match keys::first("help") {
                Some(key) => {
                    format!("Getting started is hidden. The key sheet ({key}) brings it back")
                }
                None => "Getting started is hidden. The key sheet brings it back".into(),
            };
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
                            changed |= squeeze(*was, content, room) != *was;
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
        let count = Lesson::ALL.into_iter().filter(|l| ticked(*l)).count();
        let header = match g.all_set {
            Some(_) => div()
                .flex()
                .items_center()
                .gap(px(S6))
                .h(px(ROW))
                .px(px(S8))
                .child(icon("icons/check.svg", 14., t.ok))
                .child(
                    div()
                        .typ(Type::Label)
                        .text_color(t.text_secondary)
                        .child("All set"),
                )
                .into_any_element(),
            None => self.render_list_header(count, t, cx).into_any_element(),
        };
        let rows = Lesson::ALL.into_iter().enumerate().map(|(i, lesson)| {
            let done = ticked(lesson);
            let slot = match (done, g.tick(lesson)) {
                (false, _) => div()
                    .size(px(10.))
                    .rounded_full()
                    .border(px(1.5))
                    .border_color(t.text_muted)
                    .into_any_element(),
                (true, None) => icon("icons/circle-check.svg", 14., t.ok).into_any_element(),
                (true, Some((scale, opacity))) => icon("icons/circle-check.svg", 14., t.ok)
                    .opacity(opacity)
                    .with_transformation(Transformation::scale(size(scale, scale)))
                    .into_any_element(),
            };
            let cap = if done {
                keycap_disabled(&lesson.key(), t)
            } else {
                keycap(&lesson.key(), t)
            };
            let ring = g.echo(lesson, now).map(|alpha| {
                let out = S2 + 1.5;
                div()
                    .absolute()
                    .top(px(-out))
                    .left(px(-out))
                    .right(px(-out))
                    .bottom(px(-out))
                    .rounded(px(R_XS + out))
                    .border(px(1.5))
                    .border_color(t.accent.opacity(alpha))
            });
            let (hover, pressed) = (t.hover, t.pressed);
            div()
                .id(("lesson", i))
                .flex()
                .flex_none()
                .items_center()
                .gap(px(S8))
                .h(px(ROW))
                .px(px(S8))
                .rounded(px(R_SM))
                .cursor_pointer()
                .hover(move |s| s.bg(hover))
                .active(move |s| s.bg(pressed))
                .tooltip(tooltip(lesson.about(), None))
                .tooltip_show_delay(TOOLTIP_DELAY)
                .on_click(cx.listener(move |_, _, window, cx| {
                    window.dispatch_action(lesson.action(), cx);
                }))
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .size(px(14.))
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
                .child(div().relative().flex_none().child(cap).children(ring))
        });
        let fold = g.fold.value;
        let rows = div()
            .flex()
            .flex_col()
            .when(fold > 0., |el| {
                el.h(px(Lesson::ALL.len() as f32 * ROW * (1. - fold)))
                    .overflow_hidden()
            })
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
                card(
                    div()
                        .flex()
                        .flex_col()
                        .p(px(PAD))
                        .rounded(px(R_MD))
                        .border_1()
                        .border_color(t.border),
                    t,
                )
                .child(header)
                .child(rows),
            )
    }

    // "getting started 2/5", folding the list on a click, and its x.
    fn render_list_header(
        &self,
        count: usize,
        t: &Tokens,
        cx: &mut Context<Workspace>,
    ) -> Stateful<Div> {
        let (hover, pressed) = (t.hover, t.pressed);
        let turn = -std::f32::consts::FRAC_PI_2 * self.onboarding.fold.value;
        let hide = icon_button("corner-hide", IconName::Close.path(), t)
            .tooltip(tooltip("Hide getting started", None))
            .tooltip_show_delay(TOOLTIP_DELAY)
            .on_click(cx.listener(|this, _, _, cx| this.hide_getting_started(true, cx)));
        div()
            .id("corner-header")
            .flex()
            .items_center()
            .gap(px(S6))
            .h(px(ROW))
            .pl(px(S8))
            // The x's face lines up with the keycaps below, inside its hit
            // area.
            .pr(px(S6))
            .rounded(px(R_SM))
            .cursor_pointer()
            .hover(move |s| s.bg(hover))
            .active(move |s| s.bg(pressed))
            .on_click(cx.listener(|this, _, _, cx| this.fold_getting_started(cx)))
            .child(
                div()
                    .typ(Type::Label)
                    .text_color(t.text_muted)
                    .child("Getting started"),
            )
            .child(
                div()
                    .typ(Type::MonoSmall)
                    .text_color(t.text_muted)
                    .child(format!("{count}/{}", Lesson::ALL.len())),
            )
            .child(div().flex_1())
            .child(
                icon(IconName::ChevronDown.path(), 12., t.text_muted)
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
            TipKind::Folders => icon("icons/folder.svg", 14., t.text_muted).into_any_element(),
            TipKind::Switcher => {
                icon(IconName::Search.path(), 14., t.text_muted).into_any_element()
            }
            TipKind::Sessions => icon(assets::HISTORY, 14., t.text_muted).into_any_element(),
        };
        let (line, name) = tip.line();
        let bold = HighlightStyle {
            font_weight: Some(FontWeight::MEDIUM),
            ..Default::default()
        };
        let text = StyledText::new(line).with_highlights((name > 0).then_some((0..name, bold)));
        let (key, words) = tip.kind.hint();
        let indent = 14. + S8;
        div()
            .relative()
            .flex_none()
            .pb(px(MARGIN))
            .top(px(shown.presence.offset()))
            .opacity(shown.presence.opacity())
            .child(
                card(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(S4))
                        .py(px(TIP_PAD_Y))
                        .px(px(TIP_PAD_X))
                        .rounded(px(R_MD))
                        .border_1()
                        .border_color(t.border),
                    t,
                )
                .id("tip")
                .child(
                    div()
                        .flex()
                        .items_start()
                        .gap(px(S8))
                        .pr(px(TIP_X))
                        // The glyph centers on the first line.
                        .child(
                            div()
                                .flex()
                                .flex_none()
                                .items_center()
                                .justify_center()
                                .size(px(14.))
                                .mt(px(S2))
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
                // A key and what it does, like controls::hint, with
                // room for the words to wrap in a narrow sidebar. With
                // no key for it, the tip is its first line alone.
                .when(!key.is_empty(), |el| {
                    el.child(
                        div()
                            .flex()
                            .items_start()
                            .gap(px(S6))
                            .pl(px(indent))
                            .child(keycap(&key, t))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .mt(px(1.))
                                    .typ(Type::Small)
                                    .text_color(t.text_muted)
                                    .child(words),
                            ),
                    )
                })
                .child(
                    div().absolute().top(px(S4)).right(px(S4)).child(
                        icon_button("tip-close", IconName::Close.path(), t)
                            .tooltip(tooltip("Got it", None))
                            .tooltip_show_delay(TOOLTIP_DELAY)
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
        let (hover, pressed) = (t.hover, t.pressed);
        Some(
            div()
                .id("replay-getting-started")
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
                .cursor_pointer()
                .hover(move |s| s.bg(hover))
                .active(move |s| s.bg(pressed))
                .on_click(cx.listener(|this, _, window, cx| {
                    this.show_getting_started(cx);
                    this.close_overlay(window, cx);
                }))
                .child(icon(assets::LIST_CHECKS, 14., t.text_secondary))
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

    // fresh starts over as a new install would; learn=ID and learn-all
    // tick items off with their pop; tip=ID shows a tip now, about the
    // first tab; echo=ID rings an item's key; corner-fold and corner-hide
    // are the header's click and its x.
    #[cfg(debug_assertions)]
    pub(super) fn onboarding_demo(&mut self, name: &str, arg: &str, cx: &mut Context<Workspace>) {
        let now = Instant::now();
        let under = self.overlay.is_some();
        match name {
            "fresh" => {
                self.prefs.onboarding = crate::prefs::Onboarding::fresh();
                self.onboarding = Guide::new();
                self.onboarding.entered = true;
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
fn tab_list_room(scroll: &ScrollHandle) -> Option<(f32, f32)> {
    let content = scroll.bounds_for_item(0)?.size.height;
    Some((design(content), design(scroll.bounds().size.height)))
}

// Whether the list should be folded for room: once the tabs overflow, and
// until they would fit with its rows open again, so it never flips back and
// forth at the edge.
fn squeeze(squeezed: bool, content: f32, room: f32) -> bool {
    if squeezed {
        content + Lesson::ALL.len() as f32 * ROW > room
    } else {
        content > room + 0.5
    }
}

// The list's and the tip's card, raised over the sidebar: glass where the
// system has it, which shades itself, else a filled card with a shadow.
fn card(el: Div, t: &Tokens) -> Div {
    let el = glass::surface(el, R_MD, glass::card_tint(t), Some(t.bg_elevated));
    if glass::on() {
        el
    } else {
        el.shadow(t.shadow(Elevation::Raised))
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::{
        ECHO, Guide, Lesson, ROW, Spring, TICK, TICK_DAMPING, TIP_NAME, Tip, TipKind, squeeze,
    };
    use crate::prefs::TIPS;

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
            ("rate limiter is waiting on you".into(), 12)
        );
        let finished = Tip::about(TipKind::Finished, 2, "api tests".into());
        assert_eq!(finished.line(), ("api tests finished".into(), 9));
        let long = Tip::about(TipKind::Finished, 1, "a".repeat(40));
        assert!(long.name.chars().count() <= TIP_NAME);
        // Every tip has an id the prefs know, so a veteran never sees it.
        assert!(TipKind::ALL.iter().all(|k| TIPS.contains(&k.id())));
        assert_eq!(TipKind::ALL.len(), TIPS.len());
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
        let rows = Lesson::ALL.len() as f32 * ROW;
        // Open, with room to spare and then without.
        assert!(!squeeze(false, 400., 406.));
        assert!(squeeze(false, 430., 406.));
        // Folded, the list gave the tabs its rows' room: it stays folded
        // until they would fit with the rows back.
        assert!(squeeze(true, 430., 406. + rows));
        assert!(squeeze(true, 407., 406. + rows));
        assert!(!squeeze(true, 406., 406. + rows));
        assert!(!squeeze(false, 406., 406.));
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
}
