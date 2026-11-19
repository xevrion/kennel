// What the pointer can open in a tab's output besides URLs: a file at a
// line (src/foo.rs:42), an image file, and in claude tabs a pasted image
// ("[Image #2]"). Each gets the same underline as a link; resting on one
// shows a card (a thumbnail, or what a click will do), and a click opens it.
// Hovering only reads: nothing is started until you click.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use kennel::file_links::{self, Spot};
use kennel::launch::Hold;
use kennel::term::Link;

use super::{TerminalEvent, TerminalView, input};
use crate::images::{self, Fit, Source};
use crate::open_file::{self, Place};
use crate::platform::{self, process};
use crate::ui::controls::popover_surface;
use crate::ui::style::px;
use crate::ui::style::{R_SM, S2, S4, S6, S8, Type, TypeExt};
use crate::ui::theme::{self, Elevation};

// How long the pointer rests on a path before its card shows: a little
// quicker than a tooltip, since this one is a preview you came for.
const CARD_DELAY: Duration = Duration::from_millis(350);
// The thumbnail's box, in px; the picture fits inside it.
const THUMB_W: f32 = 240.;
const THUMB_H: f32 = 160.;
// Room between the link and its card.
const CARD_GAP: f32 = 4.;

// Something a click in the output opens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    Url(String),
    File(Place),
    Image(PathBuf),
    Pasted(u32),
}

// What paths in a tab are relative to, and where its pasted images are:
// claude's folder, the session's id and what keeps the tab on it.
#[derive(Clone, Debug, Default)]
pub struct LinkContext {
    pub cwd: PathBuf,
    pub home: PathBuf,
    pub claude: Option<(PathBuf, String, Hold)>,
}

impl LinkContext {
    pub fn source(&self, target: &Target) -> Option<Source> {
        match target {
            Target::Image(path) => Some(Source::file(path)),
            Target::Pasted(n) => {
                self.claude
                    .as_ref()
                    .map(|(claude, session, hold)| Source::Pasted {
                        claude: claude.clone(),
                        session: session.clone(),
                        hold: hold.clone(),
                        n: *n,
                    })
            }
            _ => None,
        }
    }
}

// What was under the pointer when it was last looked at.
#[derive(Clone, Copy, PartialEq, Eq)]
struct MemoKey {
    col: u16,
    row: u16,
    scrolled: usize,
    size: (usize, usize),
    control: bool,
    // Settings' "Open links with a plain click", so turning it over never
    // reuses the answer from before.
    plain: bool,
}

pub(super) struct HoverMemo {
    key: MemoKey,
    // False once output has changed the screen since.
    fresh: bool,
    found: Option<(Target, Link)>,
}

// A path as printed and the folder the program was in: what one lookup on
// disk answers.
pub(super) type Job = (Spot, Option<PathBuf>);

// What a press on a path still being looked up asked for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Click {
    Open,
    Menu(Point<Pixels>),
}

// What a press found: something to act on now, a path being looked up for
// it, or nothing.
pub(super) enum Pressed {
    Now(Target),
    Waiting,
    Nothing,
}

// What is under a cell: known now, or a path still to look up on disk.
enum Under {
    Known(Option<(Target, Link)>),
    Unknown(Job),
}

// How long a click waits for the disk, and how long a lookup keeps its
// place. A path that answers later opens nothing, so a share that comes
// back after a minute doesn't open an editor nobody is waiting for any
// more. The lookup is then given up (see start_lookup) and the path counts
// as not there until the pointer comes back to it or it is clicked again,
// which looks again.
pub const CLICK_WAIT: Duration = Duration::from_secs(5);

// The paths under the pointer that kennel looks up on disk, away from the
// UI thread: on a network share that went away a stat can hang for
// minutes. No gpui in here, so the tests drive it with real files.
#[derive(Default)]
pub(super) struct Lookups {
    // The path the pointer is on, and the disk's answer for it once that
    // comes. Both go when the pointer leaves the path, so a file made or
    // removed meanwhile is looked up again when it comes back.
    on: Option<Job>,
    kept: Option<Option<Target>>,
    // One lookup at a time, and the path to look up after it. Dropping a
    // lookup's task doesn't stop a stat that has started, so if every path
    // hovered on a dead share started its own, they would pile up threads.
    // One that hangs is given up after CLICK_WAIT, so a dead share holds at
    // most one more thread every five seconds, and only while you keep
    // pointing at or clicking its paths. Those are threads of their own
    // (on_own_thread), never gpui's few background ones, which the rest of
    // kennel needs.
    running: Option<Job>,
    next: Option<Job>,
    // A click on a path still being looked up, and when it came.
    click: Option<(Job, Click, Instant)>,
}

impl Lookups {
    // What is known of the path the pointer is on: None until the disk has
    // answered.
    fn known(&mut self, job: &Job) -> Option<Option<Target>> {
        if self.on.as_ref() != Some(job) {
            self.on = Some(job.clone());
            self.kept = None;
        }
        self.kept.clone()
    }

    // The pointer is on nothing to look up, or off the pane.
    pub(super) fn left(&mut self) {
        self.on = None;
        self.kept = None;
        self.drop_next();
    }

    // What the tab knew of its paths no longer holds (set_links). A lookup
    // still on the disk keeps its place, since its thread is still busy.
    fn forget(&mut self) {
        self.left();
        self.next = None;
        self.click = None;
    }

    // The path waiting its turn is dropped, unless it was clicked: the
    // pointer moving on after a click still wants that path opened.
    fn drop_next(&mut self) {
        let clicked = |j: &Job| self.click.as_ref().is_some_and(|(c, ..)| c == j);
        if !self.next.as_ref().is_some_and(clicked) {
            self.next = None;
        }
    }

    // Asks for `job` to be looked up: Some when it should start now. A
    // clicked path waiting its turn keeps its place.
    fn want(&mut self, job: Job) -> Option<Job> {
        let clicked = |j: &Job| self.click.as_ref().is_some_and(|(c, ..)| c == j);
        match &self.running {
            None => {
                self.running = Some(job.clone());
                Some(job)
            }
            Some(running) if *running == job => {
                self.drop_next();
                None
            }
            Some(_) if self.next.as_ref().is_some_and(clicked) => None,
            Some(_) => {
                self.next = Some(job);
                None
            }
        }
    }

    // A click on a path. It is looked up again even when an answer is
    // kept, since the file may have come or gone while the pointer rested.
    fn clicked(&mut self, job: Job, click: Click, now: Instant) -> Option<Job> {
        self.click = Some((job.clone(), click, now));
        self.want(job)
    }

    // The disk answered `job`, or it was given up and counts as not there:
    // the lookup to start next, and what a click waiting on it asked for,
    // if it waited less than CLICK_WAIT.
    fn answered(
        &mut self,
        job: Job,
        target: Option<Target>,
        now: Instant,
    ) -> (Option<Job>, Option<(Click, Target)>) {
        self.running = self.next.take();
        let click = self
            .click
            .take_if(|(clicked, ..)| *clicked == job)
            .filter(|(.., at)| now.duration_since(*at) < CLICK_WAIT)
            .and_then(|(_, click, _)| Some((click, target.clone()?)));
        if self.on.as_ref() == Some(&job) {
            self.kept = Some(target);
        }
        (self.running.clone(), click)
    }

    // Debug builds: what a demo step looked up at once.
    #[cfg(debug_assertions)]
    fn settle(&mut self, job: Job, target: Option<Target>) {
        self.on = Some(job);
        self.kept = Some(target);
    }
}

// The card for the target under the pointer, once the pointer has rested.
pub struct Card {
    target: Target,
    shown: bool,
    // For a file: what a click does, worked out when the card shows.
    says: String,
    _wait: Option<Task<()>>,
}

impl TerminalView {
    pub fn set_links(&mut self, links: LinkContext) {
        self.links = links;
        self.lookups.forget();
        self.stale_hover();
    }

    pub fn links(&self) -> &LinkContext {
        &self.links
    }

    // What a click at `position` would open, and the cells to underline:
    // a URL first, as before, then a path or a pasted image. Like links,
    // always with ctrl held, and without it unless settings' "Open links
    // with a plain click" is off, where plain_opens says (see also
    // mouse::plain_press). A bare path (no line) that isn't an image only
    // with ctrl: ls and git status print them by the dozen, and a plain
    // click on one is more often meant to select it. Shift always selects
    // instead.
    //
    // Mouse moves come many times a cell, so the answer for a cell is kept
    // until the pointer leaves it or output changes the screen. A path not
    // looked up yet is nothing until its lookup comes back (see look_up).
    pub(super) fn target_under(
        &mut self,
        position: Point<Pixels>,
        mods: Modifiers,
        cx: &mut Context<TerminalView>,
    ) -> Option<(Target, Link)> {
        let key = self.memo_key(position, mods, input::plain_click(cx))?;
        if let Some(m) = self.hover_memo.borrow().as_ref()
            && m.key == key
            && m.fresh
        {
            return m.found.clone();
        }
        let found = if key.control || self.plain_opens_at(key.col, key.row, mods) {
            match self.find_target(key.col, key.row, mods, false) {
                Under::Known(found) => found,
                Under::Unknown(job) => {
                    self.look_up(job, cx);
                    None
                }
            }
        } else {
            self.lookups.left();
            None
        };
        *self.hover_memo.borrow_mut() = Some(HoverMemo {
            key,
            fresh: true,
            found: found.clone(),
        });
        found
    }

    // What a press at `position` acts on. A path is looked up again, on the
    // background executor and never here, since on a share that went away
    // the click would freeze the window; it opens, or shows its menu, when
    // the answer comes back (see disk_answered). It has to open on that first
    // click: resting without ctrl looks up only paths with a line and
    // images, so ctrl+click is often the first anyone hears of a path.
    // Without ctrl this is only a right click, which a program using the
    // mouse keeps.
    pub(super) fn press_under(
        &mut self,
        position: Point<Pixels>,
        mods: Modifiers,
        click: Click,
        cx: &mut Context<TerminalView>,
    ) -> Pressed {
        let plain = !self.reports_mouse(mods);
        let Some(key) = self.memo_key(position, mods, plain) else {
            return Pressed::Nothing;
        };
        match self.find_target(key.col, key.row, mods, true) {
            Under::Known(found) => found.map_or(Pressed::Nothing, |(t, _)| Pressed::Now(t)),
            Under::Unknown(job) => {
                self.card = None;
                if let Some(job) = self.lookups.clicked(job, click, Instant::now()) {
                    self.start_lookup(job, cx);
                }
                Pressed::Waiting
            }
        }
    }

    // Whether a plain click on the cell may open what is there (see
    // plain_opens).
    pub(super) fn plain_opens_at(&self, col: u16, row: u16, mods: Modifiers) -> bool {
        let reports = self.reports_mouse(mods);
        plain_opens(reports, self.agent, || self.screen.marked_at(col, row))
    }

    // The cell under `position`, unless only the link key would find
    // anything there: `plain` says whether a press or hover without it may.
    fn memo_key(&self, position: Point<Pixels>, mods: Modifiers, plain: bool) -> Option<MemoKey> {
        use alacritty_terminal::grid::Dimensions;
        let geometry = self.geometry?;
        let held = input::link_held(mods, platform::SYSTEM);
        if mods.shift && !held {
            return None;
        }
        if !held && !plain {
            return None;
        }
        let (col, row, _) = geometry.cell(position);
        let grid = self.screen.grid();
        Some(MemoKey {
            col,
            row,
            scrolled: self.screen.scrolled(),
            size: (grid.columns(), grid.screen_lines()),
            control: held,
            plain,
        })
    }

    // `pressed`: for a click, which looks every path up again.
    fn find_target(&mut self, col: u16, row: u16, mods: Modifiers, pressed: bool) -> Under {
        // A file:// link opens as the path it names, with a card that says
        // which file: a hyperlink's text needn't be its target, and the
        // desktop would run a script or an app it was handed.
        let mut url = String::new();
        let found = match self.screen.link_at(col, row) {
            Some(link) => match link_spot(&link.url, platform::SYSTEM) {
                Some(spot) => {
                    url = link.url;
                    Some((spot, link.spans))
                }
                None => {
                    self.lookups.left();
                    return Under::Known(url_target(&link.url).map(|target| (target, link)));
                }
            },
            None => self.screen.find_at(col, row, |text| {
                file_links::find(text)
                    .into_iter()
                    .map(|f| (f.start, f.end, f.spot))
                    .collect()
            }),
        };
        let Some((spot, spans)) = found else {
            self.lookups.left();
            return Under::Known(None);
        };
        let link = Link { url, spans };
        let looked_up = match &spot {
            Spot::File { path, line, .. } => {
                let windows = platform::SYSTEM == platform::System::Windows;
                let bare = line.is_none() && !file_links::is_image(Path::new(path));
                (!bare || input::link_held(mods, platform::SYSTEM))
                    && (pressed || !file_links::on_another_computer(path, windows))
            }
            Spot::Pasted(_) => false,
        };
        if !looked_up {
            self.lookups.left();
            let pasted = match spot {
                Spot::Pasted(n) if self.links.claude.is_some() => Some(Target::Pasted(n)),
                _ => None,
            };
            return Under::Known(pasted.map(|target| (target, link)));
        }
        let job = (spot, self.pty.pid().and_then(process::cwd));
        if pressed {
            return Under::Unknown(job);
        }
        // The answer kept from the last lookup serves while the pointer
        // moves along the same path or output redraws it.
        match self.lookups.known(&job) {
            Some(target) => Under::Known(target.map(|target| (target, link))),
            None => Under::Unknown(job),
        }
    }

    fn look_up(&mut self, job: Job, cx: &mut Context<TerminalView>) {
        if let Some(job) = self.lookups.want(job) {
            self.start_lookup(job, cx);
        }
    }

    fn start_lookup(&mut self, job: Job, cx: &mut Context<TerminalView>) {
        let folders = self.folders(job.1.clone());
        let home = self.links.home.clone();
        let spot = job.0.clone();
        // This may replace the task that is calling it from disk_answered,
        // which is done by then. A lookup with no answer after CLICK_WAIT
        // counts as nothing there, so one stat that never returns can't keep
        // every path in the tab from being looked up (see Lookups::running).
        self.lookup = Some(cx.spawn(async move |this, cx| {
            let disk = async move {
                on_own_thread(move || resolve_file(spot, &folders, &home))
                    .await
                    .flatten()
            };
            let timer = cx.background_executor().timer(CLICK_WAIT);
            let target = futures_lite::future::or(disk, async move {
                timer.await;
                None
            })
            .await;
            let _ = this.update(cx, |this, cx| this.disk_answered(job, target, cx));
        }));
    }

    // The disk answered: the next lookup starts, a click waiting on this
    // one is done, and what is under the pointer is looked at again.
    fn disk_answered(&mut self, job: Job, target: Option<Target>, cx: &mut Context<TerminalView>) {
        let (next, click) = self.lookups.answered(job, target, Instant::now());
        if let Some(next) = next {
            self.start_lookup(next, cx);
        }
        match click {
            Some((Click::Open, target)) => self.open_target(target, cx),
            Some((Click::Menu(at), Target::File(place))) => {
                self.card = None;
                cx.emit(TerminalEvent::FileMenu(place, at));
            }
            _ => {}
        }
        self.stale_hover();
        self.hover_after_output(cx);
    }

    // Where a path written in the tab may be relative to: the folder the
    // program is in now, then the one the tab started in.
    pub(super) fn folders(&self, now: Option<PathBuf>) -> Vec<PathBuf> {
        now.into_iter()
            .chain(std::iter::once(self.links.cwd.clone()))
            .collect()
    }

    // The screen changed; what is under the pointer is looked at again.
    pub(super) fn stale_hover(&self) {
        if let Some(memo) = self.hover_memo.borrow_mut().as_mut() {
            memo.fresh = false;
        }
    }

    // The pointer moved onto something else, or off it. The underline
    // changes at once; the card waits for the pointer to rest.
    pub(super) fn hover(&mut self, found: Option<(Target, Link)>, cx: &mut Context<TerminalView>) {
        let (target, link) = found.unzip();
        if link != self.hover_link {
            self.hover_link = link;
            cx.notify();
        }
        let same = match (&self.card, &target) {
            (Some(card), Some(target)) => card.target == *target,
            (None, None) => true,
            _ => false,
        };
        if same {
            return;
        }
        if self.card.as_ref().is_some_and(|c| c.shown) {
            cx.notify();
        }
        let setting = open_file::setting(cx);
        self.card = target
            .filter(|t| !matches!(t, Target::Url(_)))
            .map(|target| {
                // Which editor a click opens is found by looking through
                // every PATH folder, so off the UI thread too.
                let job = target.clone();
                let wait = cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(CARD_DELAY).await;
                    let says = cx
                        .background_executor()
                        .spawn(async move { card_says(&setting, &job) })
                        .await;
                    let _ = this.update(cx, |this, cx| this.show_card(says, cx));
                });
                Card {
                    target,
                    shown: false,
                    says: String::new(),
                    _wait: Some(wait),
                }
            });
    }

    fn show_card(&mut self, says: String, cx: &mut Context<TerminalView>) {
        let Some(card) = &mut self.card else {
            return;
        };
        card.shown = true;
        card._wait = None;
        let from_link = self.hover_link.as_ref().is_some_and(|l| !l.url.is_empty());
        card.says = card_text(says, &card.target, from_link);
        if let Some(source) = self.links.source(&card.target) {
            // A pasted image that wasn't saved before may be by now.
            images::forget_failures(cx);
            let view = cx.weak_entity();
            images::load(source, Fit::Thumb, cx, move |cx| {
                let _ = view.update(cx, |_, cx| cx.notify());
            });
        }
        cx.notify();
    }

    // Output may have moved the text under the pointer; what is there now
    // gets the underline (and keeps its card if it is the same thing).
    pub(super) fn hover_after_output(&mut self, cx: &mut Context<TerminalView>) {
        match self.pointer {
            Some((position, mods)) => {
                let found = self.target_under(position, mods, cx);
                self.hover(found, cx);
            }
            None => self.lookups.left(),
        }
    }

    // A modifier went down or up with the pointer resting on the pane. The
    // window hears it (Workspace passes it on to the tabs in sight), since
    // the pane under the pointer needn't have the keys. Pressing the link
    // key underlines what a click would open, and letting go takes away
    // what only that key found, without the pointer having to move.
    pub fn modifiers_changed(&mut self, mods: Modifiers, cx: &mut Context<TerminalView>) {
        if let Some(pointer) = pointer_with(self.pointer, mods) {
            self.pointer = Some(pointer);
            self.hover_after_output(cx);
        }
    }

    pub(super) fn open_target(&mut self, target: Target, cx: &mut Context<TerminalView>) {
        self.card = None;
        match target {
            Target::Url(url) => cx.open_url(&url),
            other => cx.emit(TerminalEvent::Open(other)),
        }
    }

    // Every image the tab's output names, scrollback included, still to be
    // looked up on disk, which Quick Look does off the UI thread
    // (Workspace::look_at): a path on a share that went away can hang.
    pub fn images(&self) -> Images {
        let windows = platform::SYSTEM == platform::System::Windows;
        let now = self.pty.pid().and_then(process::cwd);
        Images {
            spots: image_spots(&self.screen.all_lines(), windows),
            folders: self.folders(now),
            home: self.links.home.clone(),
            pasted: self.links.claude.is_some(),
        }
    }

    // Debug builds: the middle of the first visible cell where `text`
    // starts, for KENNEL_DEMO's point and click steps.
    #[cfg(debug_assertions)]
    fn demo_position(&self, text: &str) -> Option<Point<Pixels>> {
        use alacritty_terminal::grid::Dimensions;
        use alacritty_terminal::index::{Column, Line};
        let geometry = self.geometry?;
        let grid = self.screen.grid();
        let offset = grid.display_offset() as i32;
        for row in 0..grid.screen_lines() {
            let line = &grid[Line(row as i32 - offset)];
            let chars: Vec<char> = (0..grid.columns()).map(|x| line[Column(x)].c).collect();
            let needle: Vec<char> = text.chars().collect();
            if let Some(col) = chars
                .windows(needle.len())
                .position(|w| w == needle.as_slice())
            {
                return Some(geometry.cell_bounds(col as u16 + 1, row as u16, 1).center());
            }
        }
        None
    }

    // Debug builds: demo steps look the path under `at` up at once, so the
    // step after them sees the answer.
    #[cfg(debug_assertions)]
    fn demo_target(
        &mut self,
        at: Point<Pixels>,
        mods: Modifiers,
        cx: &mut Context<TerminalView>,
    ) -> Option<(Target, Link)> {
        if let Some(key) = self.memo_key(at, mods, input::plain_click(cx))
            && let Under::Unknown(job) = self.find_target(key.col, key.row, mods, false)
        {
            let folders = self.folders(job.1.clone());
            let target = resolve_file(job.0.clone(), &folders, &self.links.home);
            self.lookups.settle(job, target);
            self.stale_hover();
        }
        self.target_under(at, mods, cx)
    }

    #[cfg(debug_assertions)]
    pub fn demo_point(&mut self, text: &str, cx: &mut Context<TerminalView>) {
        let (text, mods) = demo_mods(text);
        let Some(at) = self.demo_position(text) else {
            eprintln!("kennel-desktop: no {text:?} on screen");
            return;
        };
        self.pointer = Some((at, mods));
        let found = self.demo_target(at, mods, cx);
        if found.is_none() {
            eprintln!("kennel-desktop: nothing to open at {text:?}");
        }
        self.hover(found, cx);
        let says = self.card.as_ref().map_or_else(String::new, |card| {
            card_says(&open_file::setting(cx), &card.target)
        });
        self.show_card(says, cx);
    }

    #[cfg(debug_assertions)]
    pub fn demo_click(&mut self, text: &str, cx: &mut Context<TerminalView>) {
        let (text, mods) = demo_mods(text);
        let found = self
            .demo_position(text)
            .and_then(|at| self.demo_target(at, mods, cx));
        match found {
            Some((target, _)) => self.open_target(target, cx),
            None => eprintln!("kennel-desktop: nothing to open at {text:?}"),
        }
    }

    pub(super) fn render_card(
        &mut self,
        window: &Window,
        cx: &mut Context<TerminalView>,
    ) -> Option<AnyElement> {
        let card = self.card.as_ref().filter(|c| c.shown)?;
        let geometry = self.geometry?;
        let spans = &self.hover_link.as_ref()?.spans;
        let (first, last) = (spans.first()?, spans.last()?);
        let t = theme::tokens(cx).clone();
        let start = geometry.cell_bounds(first.1, first.0, 1);
        let end = geometry.cell_bounds(last.1, last.0, 1);
        let needs_ctrl =
            !input::plain_click(cx) || !self.plain_opens_at(first.1, first.0, Modifiers::default());
        let link_click = input::link_click(platform::SYSTEM);
        let content = match &card.target {
            Target::File(place) => {
                let click = if needs_ctrl || place.line.is_none() {
                    link_click
                } else {
                    "Click"
                };
                file_chip(format!("{click} to {}", card.says), &t)
            }
            target => {
                let source = self.links.source(target)?;
                let loaded = images::get(&source, Fit::Thumb, cx);
                let name = match target {
                    Target::Image(path) => path
                        .file_name()
                        .map_or_else(String::new, |n| n.to_string_lossy().into_owned()),
                    Target::Pasted(n) => format!("Image #{n}, pasted"),
                    _ => String::new(),
                };
                let open = if needs_ctrl { link_click } else { "Click" };
                thumb_card(name, loaded, open, &t)
            }
        };
        // Under the link, or over it when the window has no room below.
        let estimate = match card.target {
            Target::File(_) => 32.,
            _ => THUMB_H + 48.,
        };
        let below = end.bottom() + px(CARD_GAP);
        let room = window.viewport_size().height - below;
        let (corner, at) = if room > px(estimate) {
            (Anchor::TopLeft, point(start.left(), below))
        } else {
            (
                Anchor::BottomLeft,
                point(start.left(), start.top() - px(CARD_GAP)),
            )
        };
        Some(
            deferred(
                anchored()
                    .anchor(corner)
                    .position(at)
                    .snap_to_window_with_margin(px(S8))
                    .child(content),
            )
            .with_priority(1)
            .into_any_element(),
        )
    }
}

// Debug builds: "ctrl+Cargo.toml" points or clicks with ctrl held.
#[cfg(debug_assertions)]
fn demo_mods(text: &str) -> (&str, Modifiers) {
    match text.strip_prefix("ctrl+") {
        Some(rest) => (
            rest,
            Modifiers {
                control: true,
                ..Modifiers::default()
            },
        ),
        None => (text, Modifiers::default()),
    }
}

// The file a path names, from the first of `folders` that has it, as
// something to open. It goes to the disk, so it runs off the UI thread
// (see look_up). A pasted image is never a file.
pub(super) fn resolve_file(spot: Spot, folders: &[PathBuf], home: &Path) -> Option<Target> {
    let Spot::File { path, line, col } = spot else {
        return None;
    };
    let file = folders
        .iter()
        .find_map(|cwd| file_links::resolve(&path, cwd, home))?;
    if file_links::is_image(&file) && line.is_none() {
        return Some(Target::Image(file));
    }
    Some(Target::File(Place {
        path: file,
        line,
        col,
    }))
}

// Runs `work` on a thread of its own and answers when it is done, or None
// if it panicked. A stat on a share that went away can hang for minutes,
// and gpui has only about one background thread per core: a few such
// stats there would leave none for session lookups, search or saving
// settings.
pub fn on_own_thread<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
) -> impl Future<Output = Option<T>> {
    let (send, answer) = async_channel::bounded(1);
    let _ = std::thread::Builder::new()
        .name("kennel-disk".into())
        .spawn(move || {
            let _ = send.send_blocking(work());
        });
    async move { answer.recv().await.ok() }
}

// The images a tab's output names (TerminalView::images), before the disk
// has said which are there.
pub struct Images {
    spots: Vec<Spot>,
    folders: Vec<PathBuf>,
    home: PathBuf,
    // A claude tab, whose "[Image #2]" can be shown.
    pasted: bool,
}

impl Images {
    // The image files that are there and, in a claude tab, the pasted
    // ones, in the order the output names them. This waits for the disk.
    pub fn look_up(self) -> Vec<Target> {
        let mut found: Vec<Target> = Vec::new();
        for spot in self.spots {
            let target = match spot {
                Spot::Pasted(n) => self.pasted.then_some(Target::Pasted(n)),
                file => resolve_file(file, &self.folders, &self.home),
            };
            if let Some(target) = target.filter(|t| !found.contains(t)) {
                found.push(target);
            }
        }
        found
    }
}

// The image paths with no line and the pasted images in `lines`, each
// once. Not those on another computer, which nobody clicked. Only reads
// the text, so the UI thread can call it.
fn image_spots(lines: &[String], windows: bool) -> Vec<Spot> {
    let mut spots: Vec<Spot> = Vec::new();
    for line in lines {
        let text: Vec<char> = line.chars().collect();
        for spot in file_links::find(&text) {
            let worth = match &spot.spot {
                Spot::File { path, line, .. } => {
                    line.is_none()
                        && file_links::is_image(Path::new(path))
                        && !file_links::on_another_computer(path, windows)
                }
                Spot::Pasted(_) => true,
            };
            if worth && !spots.contains(&spot.spot) {
                spots.push(spot.spot);
            }
        }
    }
    spots
}

// Whether a plain click may open what is under it. Where kennel selects,
// always. In a program that uses the mouse a click is often meant to place
// the cursor or pick a pane (vim, tmux), so there only a link the program
// marked itself (`marked`, OSC 8) opens, and anything in an agent's tab,
// since claude marks its links only in the terminals it knows of.
fn plain_opens(reports: bool, agent: bool, marked: impl FnOnce() -> bool) -> bool {
    !reports || agent || marked()
}

// A hyperlink to a file:// address as the path it names, with no line, so
// it opens like a bare file name; any other link opens as a URL.
pub(super) fn link_spot(url: &str, system: platform::System) -> Option<Spot> {
    let path = file_links::path_of_url(url, system == platform::System::Windows)?;
    Some(Spot::File {
        path,
        line: None,
        col: None,
    })
}

// Where the pointer rests, with the modifiers held now, when they differ
// from the ones it was last looked at with; nothing when the pointer is off
// the pane or nothing changed, so there is nothing to look at again.
fn pointer_with(
    pointer: Option<(Point<Pixels>, Modifiers)>,
    mods: Modifiers,
) -> Option<(Point<Pixels>, Modifiers)> {
    let (position, before) = pointer?;
    (before != mods).then_some((position, mods))
}

// A link link_spot found no file in opens as a URL, unless it is a
// file:// one that names no path, which opens nothing
// (file_links::is_file_url).
pub(super) fn url_target(url: &str) -> Option<Target> {
    (!file_links::is_file_url(url)).then(|| Target::Url(url.to_string()))
}

// What a click on a file does, for its card; nothing for an image or a
// pasted one, whose card is the picture.
fn card_says(setting: &str, target: &Target) -> String {
    match target {
        Target::File(place) => open_file::describe(&open_file::plan_here(setting, place), place),
        _ => String::new(),
    }
}

// The card's words for `target`, from what card_says worked out. A
// hyperlink's text may say anything, so for a file:// link (`from_link`)
// the card also names the file.
fn card_text(says: String, target: &Target, from_link: bool) -> String {
    match target {
        Target::File(place) if from_link => format!("{says}: {}", place.path.display()),
        _ => says,
    }
}

// Inverted like a tooltip: it says what a click does.
pub(super) fn file_chip(text: String, t: &theme::Tokens) -> AnyElement {
    let shadow = t
        .shadow(Elevation::Popover)
        .into_iter()
        .filter(|s| !s.inset)
        .collect::<Vec<_>>();
    div()
        .px(px(S8))
        .py(px(S4))
        .rounded(px(R_SM))
        .bg(t.text_primary)
        .shadow(shadow)
        .typ(Type::Small)
        .text_color(t.bg_pane)
        .child(text)
        .into_any_element()
}

// The picture, at most THUMB_W by THUMB_H, with its name and real size
// under it. While it decodes the box holds its place.
fn thumb_card(
    name: String,
    loaded: Option<images::Loaded>,
    open: &str,
    t: &theme::Tokens,
) -> AnyElement {
    let failed = matches!(loaded, Some(Err(_)));
    let (picture, size) = match &loaded {
        Some(Ok(p)) => {
            let scale = (THUMB_W / p.width as f32)
                .min(THUMB_H / p.height as f32)
                .min(1.);
            let (w, h) = (p.width as f32 * scale, p.height as f32 * scale);
            let size = format!("{} × {}", p.width, p.height);
            (
                img(p.image.clone())
                    .w(px(w.max(1.)))
                    .h(px(h.max(1.)))
                    .rounded(px(R_SM))
                    .into_any_element(),
                // kennel draws an SVG's shapes, not its words.
                if p.no_text {
                    format!("{size}, no text")
                } else {
                    size
                },
            )
        }
        // In line with the name under it, and nothing to click for.
        Some(Err(err)) => (
            div()
                .w(px(THUMB_W))
                .px(px(S4))
                .pt(px(S4))
                .typ(Type::Small)
                .text_color(t.text_muted)
                .child(err.clone())
                .into_any_element(),
            String::new(),
        ),
        None => (
            div()
                .w(px(THUMB_W))
                .h(px(THUMB_H * 0.6))
                .rounded(px(R_SM))
                .bg(t.bg_inset)
                .into_any_element(),
            String::new(),
        ),
    };
    popover_surface(t)
        .gap(px(S6))
        .child(
            div()
                .flex()
                .when(!failed, |el| el.justify_center())
                .child(picture),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(S8))
                .px(px(S4))
                .pb(px(S2))
                .max_w(px(THUMB_W))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .typ(Type::Small)
                        .text_color(t.text_primary)
                        .child(name),
                )
                .when(!size.is_empty(), |el| {
                    el.child(
                        div()
                            .flex_none()
                            .typ(Type::MonoSmall)
                            .text_color(t.text_muted)
                            .child(size),
                    )
                }),
        )
        .when(!failed, |el| {
            el.child(
                div()
                    .px(px(S4))
                    .pb(px(S2))
                    .typ(Type::Small)
                    .text_color(t.text_muted)
                    .child(format!("{open} to look closer")),
            )
        })
        .into_any_element()
}

#[cfg(test)]
mod tests {
    // Not super::*: gpui's own test attribute would come with it.
    use super::{
        CLICK_WAIT, Click, Images, Job, Lookups, Path, Place, Spot, Target, card_says, card_text,
        image_spots, link_spot, on_own_thread, plain_opens, pointer_with, resolve_file, url_target,
    };
    use crate::platform::System;
    use crate::terminal::input::link_held;
    use gpui_kit::{Modifiers, point, px};
    use std::time::{Duration, Instant};

    #[test]
    fn the_link_key_alone_looks_again_under_a_resting_pointer_both_ways() {
        let at = point(px(40.), px(12.));
        let none = Modifiers::default();
        for system in [System::Linux, System::Windows, System::Mac] {
            let key = if system == System::Mac {
                Modifiers {
                    platform: true,
                    ..Modifiers::default()
                }
            } else {
                Modifiers::control()
            };
            assert!(link_held(key, system) && !link_held(none, system));
            // Pressed: the cell under the pointer is looked at with the key
            // held, so a bare path gets its underline and card.
            assert_eq!(pointer_with(Some((at, none)), key), Some((at, key)));
            // Released: looked at again without it, so they go.
            assert_eq!(pointer_with(Some((at, key)), none), Some((at, none)));
        }
        // The same keys again, or a pointer off the pane: nothing to do.
        assert_eq!(pointer_with(Some((at, none)), none), None);
        assert_eq!(pointer_with(None, Modifiers::control()), None);
    }

    #[test]
    fn a_plain_click_in_a_shell_program_that_uses_the_mouse_opens_only_marked_links() {
        // Where kennel selects, in any tab.
        assert!(plain_opens(false, false, || false));
        // vim or tmux in a shell tab: a URL or path in the text is theirs to
        // click, a link they marked is kennel's.
        assert!(!plain_opens(true, false, || false));
        assert!(plain_opens(true, false, || true));
        // claude or codex taking the mouse.
        assert!(plain_opens(true, true, || false));
    }

    #[test]
    fn quick_look_reads_the_images_from_the_text_and_asks_the_disk_later() {
        let dir = tempfile::tempdir().unwrap();
        let lines = [
            "made shot.png and logo.png at src/main.rs:3".to_string(),
            "again shot.png, pasted [Image #2], see //server/share/far.png".to_string(),
        ];
        // Reading the text finds the files before they exist: it never
        // looks at the disk, so the UI thread can do it.
        let spots = image_spots(&lines, true);
        let names: Vec<_> = spots
            .iter()
            .map(|s| match s {
                Spot::File { path, .. } => path.clone(),
                Spot::Pasted(n) => format!("#{n}"),
            })
            .collect();
        assert_eq!(names, ["shot.png", "logo.png", "#2"]);
        std::fs::write(dir.path().join("shot.png"), "").unwrap();
        let images = |pasted| Images {
            spots: spots.clone(),
            folders: vec![dir.path().to_path_buf()],
            home: "/nowhere".into(),
            pasted,
        };
        let shot = Target::Image(dir.path().join("shot.png"));
        assert_eq!(images(true).look_up(), [shot.clone(), Target::Pasted(2)]);
        assert_eq!(images(false).look_up(), [shot]);
    }

    #[test]
    fn a_stat_that_never_returns_holds_a_thread_of_its_own_and_not_one_of_the_pool() {
        // Far more stuck lookups than gpui has background threads.
        let stuck = 4 * std::thread::available_parallelism().map_or(8, |n| n.get());
        let (release, hang) = async_channel::unbounded::<()>();
        let waiting: Vec<_> = (0..stuck)
            .map(|_| {
                let hang = hang.clone();
                on_own_thread(move || hang.recv_blocking())
            })
            .collect();
        let answer = futures_lite::future::block_on(on_own_thread(|| 42));
        assert_eq!(answer, Some(42));
        drop(release);
        for wait in waiting {
            assert!(futures_lite::future::block_on(wait).is_some());
        }
    }

    // A path with a line, as claude prints it, written in `dir`.
    fn job(dir: &Path, path: &str) -> Job {
        let spot = Spot::File {
            path: path.into(),
            line: Some(1),
            col: None,
        };
        (spot, Some(dir.to_path_buf()))
    }

    // What the disk says of `job`, as the background lookup works it out.
    fn disk(job: &Job) -> Option<Target> {
        let folders: Vec<_> = job.1.iter().cloned().collect();
        resolve_file(job.0.clone(), &folders, Path::new("/nowhere"))
    }

    // The pointer rests on `job`: what it shows, looking it up when needed.
    fn rest(lookups: &mut Lookups, job: &Job) -> Option<Target> {
        if let Some(known) = lookups.known(job) {
            return known;
        }
        let started = lookups
            .want(job.clone())
            .expect("nothing else is looked up");
        let (next, click) = lookups.answered(started.clone(), disk(&started), Instant::now());
        assert_eq!((next, click), (None, None));
        lookups.known(job).expect("the answer is kept")
    }

    #[test]
    fn a_file_made_after_the_pointer_rested_on_it_is_found_when_the_pointer_comes_back() {
        let dir = tempfile::tempdir().unwrap();
        let new = job(dir.path(), "new.rs");
        let mut lookups = Lookups::default();
        assert_eq!(rest(&mut lookups, &new), None);
        std::fs::write(dir.path().join("new.rs"), "").unwrap();
        // While it rests, the answer kept serves: no lookup per mouse move.
        assert_eq!(lookups.known(&new), Some(None));
        lookups.left();
        assert!(rest(&mut lookups, &new).is_some());
        // And the other way round: a file removed is gone on the way back.
        std::fs::remove_file(dir.path().join("new.rs")).unwrap();
        let other = job(dir.path(), "other.rs");
        assert_eq!(rest(&mut lookups, &other), None);
        assert_eq!(rest(&mut lookups, &new), None);
    }

    #[test]
    fn a_click_looks_again_after_the_disk_said_no() {
        let dir = tempfile::tempdir().unwrap();
        let new = job(dir.path(), "new.rs");
        let mut lookups = Lookups::default();
        assert_eq!(rest(&mut lookups, &new), None);
        std::fs::write(dir.path().join("new.rs"), "").unwrap();
        let now = Instant::now();
        let started = lookups.clicked(new.clone(), Click::Open, now).unwrap();
        let (_, click) = lookups.answered(started.clone(), disk(&started), now);
        assert_eq!(
            click,
            Some((
                Click::Open,
                Target::File(Place {
                    path: dir.path().join("new.rs"),
                    line: Some(1),
                    col: None,
                })
            ))
        );
        assert!(lookups.known(&new).unwrap().is_some());
        // A click on a file that went away opens nothing.
        std::fs::remove_file(dir.path().join("new.rs")).unwrap();
        let started = lookups.clicked(new.clone(), Click::Open, now).unwrap();
        assert_eq!(
            lookups.answered(started.clone(), disk(&started), now).1,
            None
        );
    }

    #[test]
    fn one_path_is_on_the_disk_at_a_time_and_the_newest_waits() {
        let dir = tempfile::tempdir().unwrap();
        let [a, b, c] = ["a.rs", "b.rs", "c.rs"].map(|p| job(dir.path(), p));
        let now = Instant::now();
        let mut lookups = Lookups::default();
        assert_eq!(lookups.want(a.clone()), Some(a.clone()));
        // a never answers yet; the pointer moves over b, then c.
        assert_eq!(lookups.want(b.clone()), None);
        assert_eq!(lookups.want(c.clone()), None);
        assert_eq!(lookups.answered(a.clone(), None, now).0, Some(c.clone()));
        assert_eq!(lookups.answered(c.clone(), None, now).0, None);
        // Back on the path still on the disk: nothing queued after it.
        assert_eq!(lookups.want(a.clone()), Some(a.clone()));
        assert_eq!(lookups.want(b.clone()), None);
        assert_eq!(lookups.want(a.clone()), None);
        assert_eq!(lookups.answered(a.clone(), None, now).0, None);
        // A clicked path keeps its turn over paths hovered after it.
        assert_eq!(lookups.want(a.clone()), Some(a.clone()));
        assert_eq!(lookups.clicked(b.clone(), Click::Open, now), None);
        assert_eq!(lookups.want(c.clone()), None);
        assert_eq!(lookups.answered(a.clone(), None, now).0, Some(b.clone()));
        std::fs::write(dir.path().join("b.rs"), "").unwrap();
        let (next, click) = lookups.answered(b.clone(), disk(&b), now);
        assert_eq!(next, None);
        assert_eq!(click.map(|(c, _)| c), Some(Click::Open));
    }

    #[test]
    fn a_clicked_path_waiting_its_turn_keeps_it_when_the_pointer_moves_on() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("b.rs"), "").unwrap();
        let [a, b, c] = ["a.rs", "b.rs", "c.rs"].map(|p| job(dir.path(), p));
        let now = Instant::now();
        // Onto plain text, off the pane, or the grid resized.
        let mut lookups = Lookups::default();
        assert_eq!(lookups.want(a.clone()), Some(a.clone()));
        assert_eq!(lookups.clicked(b.clone(), Click::Open, now), None);
        lookups.left();
        assert_eq!(lookups.answered(a.clone(), None, now).0, Some(b.clone()));
        assert!(lookups.answered(b.clone(), disk(&b), now).1.is_some());
        // Back over the path still on the disk.
        assert_eq!(lookups.want(a.clone()), Some(a.clone()));
        assert_eq!(lookups.clicked(b.clone(), Click::Open, now), None);
        assert_eq!(lookups.want(a.clone()), None);
        assert_eq!(lookups.answered(a.clone(), None, now).0, Some(b.clone()));
        assert!(lookups.answered(b.clone(), disk(&b), now).1.is_some());
        // A path only hovered still goes when the pointer leaves it.
        assert_eq!(lookups.want(a.clone()), Some(a.clone()));
        assert_eq!(lookups.want(c.clone()), None);
        lookups.left();
        assert_eq!(lookups.answered(a.clone(), None, now).0, None);
        // set_links drops a clicked one too: the click is forgotten with it.
        assert_eq!(lookups.want(a.clone()), Some(a.clone()));
        assert_eq!(lookups.clicked(b.clone(), Click::Open, now), None);
        lookups.forget();
        assert_eq!(lookups.answered(a.clone(), None, now).0, None);
    }

    #[test]
    fn a_lookup_given_up_counts_as_nothing_there_and_frees_its_place() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("b.rs"), "").unwrap();
        let [a, b] = ["a.rs", "b.rs"].map(|p| job(dir.path(), p));
        let at = Instant::now();
        let mut lookups = Lookups::default();
        assert_eq!(lookups.known(&a), None);
        assert_eq!(lookups.clicked(a.clone(), Click::Open, at), Some(a.clone()));
        // start_lookup's timer answers None for a stat that never returns.
        let given_up = lookups.answered(a.clone(), None, at + CLICK_WAIT);
        assert_eq!(given_up, (None, None));
        // Resting on it doesn't look again; clicking it, or another path, does.
        assert_eq!(lookups.known(&a), Some(None));
        assert_eq!(lookups.clicked(b.clone(), Click::Open, at), Some(b.clone()));
        assert!(lookups.answered(b.clone(), disk(&b), at).1.is_some());
        assert_eq!(lookups.clicked(a.clone(), Click::Open, at), Some(a.clone()));
    }

    #[test]
    fn a_file_link_card_names_the_file_and_a_path_card_does_not() {
        let place = Place {
            path: "/tmp/run.command".into(),
            line: None,
            col: None,
        };
        let file = Target::File(place);
        let says = || "open in zed".to_string();
        assert_eq!(
            card_text(says(), &file, true),
            "open in zed: /tmp/run.command"
        );
        assert_eq!(card_text(says(), &file, false), "open in zed");
        let image = Target::Image("/tmp/a.png".into());
        assert_eq!(card_text(String::new(), &image, true), "");
    }

    #[test]
    fn a_click_opens_only_if_the_disk_answers_soon() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.rs"), "").unwrap();
        let a = job(dir.path(), "a.rs");
        let at = Instant::now();
        let mut lookups = Lookups::default();
        lookups.clicked(a.clone(), Click::Open, at).unwrap();
        let late = at + CLICK_WAIT + Duration::from_millis(1);
        assert_eq!(lookups.answered(a.clone(), disk(&a), late).1, None);
        // Nor does a click wait on the answer for another path.
        let b = job(dir.path(), "b.rs");
        lookups.clicked(a.clone(), Click::Open, at).unwrap();
        assert_eq!(lookups.answered(b, None, at).1, None);
        assert!(lookups.answered(a.clone(), disk(&a), at).1.is_some());
    }

    #[test]
    fn an_answer_for_a_path_the_pointer_left_is_not_kept() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.rs"), "").unwrap();
        let a = job(dir.path(), "a.rs");
        let mut lookups = Lookups::default();
        assert_eq!(lookups.known(&a), None);
        lookups.want(a.clone()).unwrap();
        lookups.left();
        lookups.answered(a.clone(), disk(&a), Instant::now());
        assert_eq!(lookups.known(&a), None);
        // set_links forgets a waiting click too, but not the lookup running.
        lookups.want(a.clone()).unwrap();
        lookups.clicked(a.clone(), Click::Open, Instant::now());
        lookups.forget();
        assert_eq!(lookups.want(a.clone()), None);
        assert_eq!(
            lookups.answered(a.clone(), disk(&a), Instant::now()).1,
            None
        );
    }

    #[test]
    fn a_link_to_a_file_is_a_path_and_any_other_link_a_url() {
        let bare = |path: &str| Spot::File {
            path: path.into(),
            line: None,
            col: None,
        };
        assert_eq!(
            link_spot("file:///tmp/run.command", System::Mac),
            Some(bare("/tmp/run.command"))
        );
        assert_eq!(
            link_spot("file:///C:/run.bat", System::Windows),
            Some(bare("C:/run.bat"))
        );
        assert_eq!(
            link_spot("file://nas/share/run.bat", System::Windows),
            Some(bare(r"\\nas\share\run.bat"))
        );
        for url in ["https://kennel.dev", "mailto:x", "vscode://file/x"] {
            assert_eq!(link_spot(url, System::Linux), None, "{url}");
        }
    }

    // On Windows the system would open file://host/ as that computer's
    // shares and sign in to it with your login.
    #[test]
    fn a_file_link_that_names_no_file_opens_nothing() {
        for url in [
            "file://attacker.example/",
            "file://attacker.example",
            "FILE://attacker.example/",
            "file:///",
            "file://",
        ] {
            for system in [System::Linux, System::Mac, System::Windows] {
                assert_eq!(link_spot(url, system), None, "{url}");
            }
            assert_eq!(url_target(url), None, "{url}");
        }
        assert_eq!(
            url_target("https://kennel.dev"),
            Some(Target::Url("https://kennel.dev".into()))
        );
    }

    #[test]
    fn only_a_file_card_says_what_a_click_does() {
        assert_eq!(card_says("", &Target::Image("/tmp/a.png".into())), "");
        assert_eq!(card_says("", &Target::Pasted(1)), "");
        let place = Place {
            path: "/tmp/a.rs".into(),
            line: Some(3),
            col: None,
        };
        assert_eq!(
            card_says("zed", &Target::File(place)),
            "open in zed at line 3"
        );
    }

    #[test]
    fn a_path_is_found_where_the_program_is_then_where_the_tab_started() {
        let now = tempfile::tempdir().unwrap();
        let started = tempfile::tempdir().unwrap();
        std::fs::write(now.path().join("a.rs"), "").unwrap();
        std::fs::write(started.path().join("a.rs"), "").unwrap();
        std::fs::write(started.path().join("shot.png"), "").unwrap();
        let folders = [now.path().to_path_buf(), started.path().to_path_buf()];
        let file = |path: &str, line| Spot::File {
            path: path.into(),
            line,
            col: None,
        };
        let home = Path::new("/nowhere");
        assert_eq!(
            resolve_file(file("a.rs", Some(3)), &folders, home),
            Some(Target::File(Place {
                path: now.path().join("a.rs"),
                line: Some(3),
                col: None,
            }))
        );
        assert_eq!(
            resolve_file(file("shot.png", None), &folders, home),
            Some(Target::Image(started.path().join("shot.png")))
        );
        assert_eq!(resolve_file(file("gone.rs", Some(1)), &folders, home), None);
        assert_eq!(resolve_file(Spot::Pasted(2), &folders, home), None);
    }
}
