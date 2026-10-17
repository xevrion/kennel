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

use super::{TerminalEvent, TerminalView};
use crate::images::{self, Fit, Source};
use crate::open_file::{self, Place};
use crate::ui::controls::popover_surface;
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
    }

    pub fn links(&self) -> &LinkContext {
        &self.links
    }

    // What a click at `position` would open, and the cells to underline:
    // a URL first, as before, then a path or a pasted image. Like links,
    // always with ctrl held, and on a plain click whenever the program
    // isn't using the mouse itself.
    pub(super) fn target_under(
        &self,
        position: Point<Pixels>,
        mods: Modifiers,
    ) -> Option<(Target, Link)> {
        let geometry = self.geometry?;
        if !mods.control && self.reports_mouse(mods) {
            return None;
        }
        let (col, row, _) = geometry.cell(position);
        if let Some(link) = self.screen.link_at(col, row) {
            return Some((Target::Url(link.url.clone()), link));
        }
        let (spot, spans) = self.screen.find_at(col, row, |text| {
            file_links::find(text)
                .into_iter()
                .map(|f| (f.start, f.end, f.spot))
                .collect()
        })?;
        let target = self.resolve(spot)?;
        Some((
            target,
            Link {
                url: String::new(),
                spans,
            },
        ))
    }

    // A spot as something to open, if it is: a path has to be a file, from
    // the folder the program is in now or the one the tab started in.
    fn resolve(&self, spot: Spot) -> Option<Target> {
        match spot {
            Spot::File { path, line, col } => {
                let now = self.pty.pid().and_then(crate::live_cwd::of);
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
        }
        if let Some(source) = self.links.source(&card.target) {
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
        let Some(at) = self.demo_position(text) else {
            eprintln!("kennel-desktop: no {text:?} on screen");
            return;
        };
        self.pointer = Some((at, Modifiers::default()));
        let found = self.target_under(at, Modifiers::default());
        self.hover(found, cx);
        self.show_card(cx);
    }

    #[cfg(debug_assertions)]
    pub fn demo_click(&mut self, text: &str, cx: &mut Context<TerminalView>) {
        let found = self
            .demo_position(text)
            .and_then(|at| self.target_under(at, Modifiers::default()));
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
        let content = match &card.target {
            Target::File(_) => {
                let click = if needs_ctrl {
                    "ctrl+click to "
                } else {
                    "click to "
                };
                file_chip(format!("{click}{}", card.says), &t)
            }
            target => {
                let source = self.links.source(target)?;
                let loaded = images::get(&source, Fit::Thumb, cx);
                let name = match target {
                    Target::Image(path) => path
                        .file_name()
                        .map_or_else(String::new, |n| n.to_string_lossy().into_owned()),
                    Target::Pasted(n) => format!("image #{n}, pasted"),
                    _ => String::new(),
                };
                let open = if needs_ctrl { "ctrl+click" } else { "click" };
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
    let (picture, size) = match &loaded {
        Some(Ok(p)) => {
            let scale = (THUMB_W / p.width as f32)
                .min(THUMB_H / p.height as f32)
                .min(1.);
            let (w, h) = (p.width as f32 * scale, p.height as f32 * scale);
            (
                img(p.image.clone())
                    .w(px(w.max(1.)))
                    .h(px(h.max(1.)))
                    .rounded(px(R_SM))
                    .into_any_element(),
                format!("{} × {}", p.width, p.height),
            )
        }
        Some(Err(err)) => (
            div()
                .w(px(THUMB_W))
                .py(px(S8))
                .typ(Type::Small)
                .text_color(t.text_muted)
                .child(format!("can't preview this: {err}"))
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
        .child(div().flex().justify_center().child(picture))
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
        .child(
            div()
                .px(px(S4))
                .pb(px(S2))
                .typ(Type::Small)
                .text_color(t.text_muted)
                .child(format!("{open} to look closer")),
        )
        .into_any_element()
}
