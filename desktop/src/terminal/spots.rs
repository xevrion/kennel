// What the pointer can open in a tab's output besides URLs: a file at a
// line (src/foo.rs:42), an image file, and in claude tabs a pasted image
// ("[Image #2]"). Each gets the same underline as a link; resting on one
// shows a card (a thumbnail, or what a click will do), and a click opens it.
// Hovering only reads: nothing is started until you click.

use std::path::PathBuf;
use std::time::Duration;

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use kennel::file_links::{self, Spot};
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
// claude's folder and the session's id.
#[derive(Clone, Debug, Default)]
pub struct LinkContext {
    pub cwd: PathBuf,
    pub home: PathBuf,
    pub claude: Option<(PathBuf, String)>,
}

impl LinkContext {
    pub fn source(&self, target: &Target) -> Option<Source> {
        match target {
            Target::Image(path) => Some(Source::file(path)),
            Target::Pasted(n) => self
                .claude
                .as_ref()
                .map(|(claude, session)| Source::Pasted {
                    claude: claude.clone(),
                    session: session.clone(),
                    n: *n,
                }),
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
}

// A path as printed, the folder the program was in, and the file it named.
type Resolved = (Spot, Option<PathBuf>, Option<Target>);

pub(super) struct HoverMemo {
    key: MemoKey,
    // False once output has changed the screen since.
    fresh: bool,
    found: Option<(Target, Link)>,
    resolved: Option<Resolved>,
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
        self.stale_hover();
    }

    pub fn links(&self) -> &LinkContext {
        &self.links
    }

    // What a click at `position` would open, and the cells to underline:
    // a URL first, as before, then a path or a pasted image. Like links,
    // always with ctrl held, and on a plain click whenever the program
    // isn't using the mouse itself. A bare path (no line) that isn't an
    // image only with ctrl: ls and git status print them by the dozen, and
    // a plain click on one is more often meant to select it. Shift always
    // selects instead.
    //
    // Mouse moves come many times a cell, so the answer for a cell is kept
    // until the pointer leaves it or output changes the screen.
    pub(super) fn target_under(
        &self,
        position: Point<Pixels>,
        mods: Modifiers,
    ) -> Option<(Target, Link)> {
        use alacritty_terminal::grid::Dimensions;
        let geometry = self.geometry?;
        let held = input::link_held(mods, platform::SYSTEM);
        if mods.shift && !held {
            return None;
        }
        if !held && self.reports_mouse(mods) {
            return None;
        }
        let (col, row, _) = geometry.cell(position);
        let grid = self.screen.grid();
        let key = MemoKey {
            col,
            row,
            scrolled: self.screen.scrolled(),
            size: (grid.columns(), grid.screen_lines()),
            control: held,
        };
        let mut memo = self.hover_memo.borrow_mut();
        let same_cell = memo.as_ref().filter(|m| m.key == key);
        if let Some(m) = same_cell.filter(|m| m.fresh) {
            return m.found.clone();
        }
        // Output changed the screen under a resting pointer: the same path
        // there needn't be looked up on disk again.
        let mut last = same_cell.and_then(|m| m.resolved.clone());
        let found = self.find_target(col, row, mods, &mut last);
        *memo = Some(HoverMemo {
            key,
            fresh: true,
            found: found.clone(),
            resolved: last,
        });
        found
    }

    fn find_target(
        &self,
        col: u16,
        row: u16,
        mods: Modifiers,
        last: &mut Option<Resolved>,
    ) -> Option<(Target, Link)> {
        // A file:// link opens as the path it names, with a card that says
        // which file: a hyperlink's text needn't be its target, and the
        // desktop would run a script or an app it was handed.
        let mut url = String::new();
        let (spot, spans) = match self.screen.link_at(col, row) {
            Some(link) => match file_links::path_of_url(&link.url) {
                Some(path) => {
                    url = link.url;
                    let spot = Spot::File {
                        path,
                        line: None,
                        col: None,
                    };
                    (spot, link.spans)
                }
                None => return Some((Target::Url(link.url.clone()), link)),
            },
            None => self.screen.find_at(col, row, |text| {
                file_links::find(text)
                    .into_iter()
                    .map(|f| (f.start, f.end, f.spot))
                    .collect()
            })?,
        };
        if let Spot::File {
            path, line: None, ..
        } = &spot
            && !input::link_held(mods, platform::SYSTEM)
            && !file_links::is_image(std::path::Path::new(path))
        {
            return None;
        }
        let now = self.pty.pid().and_then(process::cwd);
        let target = match last.as_ref() {
            Some((s, cwd, target)) if *s == spot && *cwd == now => target.clone(),
            _ => {
                let target = self.resolve_in(spot.clone(), now.clone());
                *last = Some((spot, now, target.clone()));
                target
            }
        }?;
        Some((target, Link { url, spans }))
    }

    // The screen changed; what is under the pointer is looked at again.
    pub(super) fn stale_hover(&self) {
        if let Some(memo) = self.hover_memo.borrow_mut().as_mut() {
            memo.fresh = false;
        }
    }

    // A spot as something to open, if it is: a path has to be a file, from
    // the folder the program is in now or the one the tab started in.
    fn resolve(&self, spot: Spot) -> Option<Target> {
        let now = self.pty.pid().and_then(process::cwd);
        self.resolve_in(spot, now)
    }

    fn resolve_in(&self, spot: Spot, now: Option<PathBuf>) -> Option<Target> {
        match spot {
            Spot::File { path, line, col } => {
                let file = now
                    .iter()
                    .chain(std::iter::once(&self.links.cwd))
                    .find_map(|cwd| file_links::resolve(&path, cwd, &self.links.home))?;
                if file_links::is_image(&file) && line.is_none() {
                    return Some(Target::Image(file));
                }
                Some(Target::File(Place {
                    path: file,
                    line,
                    col,
                }))
            }
            Spot::Pasted(n) => self.links.claude.is_some().then_some(Target::Pasted(n)),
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
        self.card = target
            .filter(|t| !matches!(t, Target::Url(_)))
            .map(|target| Card {
                target,
                shown: false,
                says: String::new(),
                _wait: Some(cx.spawn(async |this, cx| {
                    cx.background_executor().timer(CARD_DELAY).await;
                    let _ = this.update(cx, |this, cx| this.show_card(cx));
                })),
            });
    }

    fn show_card(&mut self, cx: &mut Context<TerminalView>) {
        let Some(card) = &mut self.card else {
            return;
        };
        card.shown = true;
        card._wait = None;
        if let Target::File(place) = &card.target {
            let plan = open_file::plan_here(&open_file::setting(cx), place);
            card.says = open_file::describe(&plan, place);
            // A hyperlink's text may say anything; the card names the file.
            if self.hover_link.as_ref().is_some_and(|l| !l.url.is_empty()) {
                card.says = format!("{}: {}", card.says, place.path.display());
            }
        }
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
        if let Some((position, mods)) = self.pointer {
            let found = self.target_under(position, mods);
            self.hover(found, cx);
        }
    }

    pub(super) fn open_target(&mut self, target: Target, cx: &mut Context<TerminalView>) {
        self.card = None;
        match target {
            Target::Url(url) => cx.open_url(&url),
            other => cx.emit(TerminalEvent::Open(other)),
        }
    }

    // Every image the tab's output names, scrollback included, in the
    // order they appear, each once: image files that are there, and in a
    // claude tab the pasted ones.
    pub fn images(&self) -> Vec<Target> {
        let mut found: Vec<Target> = Vec::new();
        for line in self.screen.all_lines() {
            let text: Vec<char> = line.chars().collect();
            for spot in file_links::find(&text) {
                let worth = match &spot.spot {
                    Spot::File { path, line, .. } => {
                        line.is_none() && file_links::is_image(std::path::Path::new(path))
                    }
                    Spot::Pasted(_) => true,
                };
                let target = worth.then(|| self.resolve(spot.spot)).flatten();
                if let Some(target) = target.filter(|t| !found.contains(t)) {
                    found.push(target);
                }
            }
        }
        found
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

    #[cfg(debug_assertions)]
    pub fn demo_point(&mut self, text: &str, cx: &mut Context<TerminalView>) {
        let (text, mods) = demo_mods(text);
        let Some(at) = self.demo_position(text) else {
            eprintln!("kennel-desktop: no {text:?} on screen");
            return;
        };
        self.pointer = Some((at, mods));
        let found = self.target_under(at, mods);
        if found.is_none() {
            eprintln!("kennel-desktop: nothing to open at {text:?}");
        }
        self.hover(found, cx);
        self.show_card(cx);
    }

    #[cfg(debug_assertions)]
    pub fn demo_click(&mut self, text: &str, cx: &mut Context<TerminalView>) {
        let (text, mods) = demo_mods(text);
        let found = self
            .demo_position(text)
            .and_then(|at| self.target_under(at, mods));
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
        let needs_ctrl = self.reports_mouse(Modifiers::default());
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

// Inverted like a tooltip: it says what a click does.
fn file_chip(text: String, t: &theme::Tokens) -> AnyElement {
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
