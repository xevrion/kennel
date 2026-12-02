use std::time::{Duration, Instant};

use gpui_kit::assets::IconNamed;
use gpui_kit::component::IconName;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use kennel::paths::tilde;
use kennel::text::fit;

use super::cards::{CARD as CARD_W, Shows, WELCOME_HEIGHT, card_dock};
use super::chrome::{across, moves_window};
use super::controls::{
    Kind, TOOLTIP_DELAY_STATUS, Tone, action_tooltip, badge, caption_button, icon, icon_button_bar,
    key_button, popover_surface, ringed, tooltip, tooltip_delay,
};
use super::marks::{self, Shape};
use super::menu::Menu;
use super::notes::HeaderNote;
use super::panes::{DragPane, Frame, MAP_ROOM};
use super::sidebar::Ghost;
use super::style::px;
use super::style::{
    BADGE_DOT, BADGE_DOT_RING, H_BUTTON_MD, H_ICON_BUTTON, H_PANE_HEADER, ICON, ICON_LG, ICON_SM,
    ICON_XS, INSET_X, ISLAND_GAP, MEMORY_WORTH_SHOWING, R_PANE, R_XS, S2, S4, S6, S8, S10, S12,
    S20, S24, Type, TypeExt, small_width, stroke, text_width,
};
use super::tab_row::{Renaming, account_tip};
use super::tabs::{HeldKey, held_key, offers_start_now};
use super::theme::{self, Tokens, UI_AVG};
use super::workspace::{Overlay, SidebarMode, Workspace};
use crate::actions::{CARD, WakeTab};
use crate::app::{Run, Status, Tab};
use crate::keys;
use crate::names;
use crate::procs;
use crate::terminal::TerminalView;
use crate::undo::Wait;

const HEADER: f32 = H_PANE_HEADER;
const NAME_MAX: f32 = 360.;
// The most of the header a tab's folder takes, before the name: the trail
// "folder / tab" leads with where the tab is, and the name stays readable.
const CRUMB_MAX: f32 = 180.;
// The slash between them, about one character, with a gap on either side.
const CRUMB_SLASH: f32 = 6. + 2. * S6;
// The least the path keeps beside the trail, about eight characters: when
// the pane is narrower, the folder goes before the name or path would run
// under the header's buttons.
const CRUMB_PATH_MIN: f32 = 8. * UI_AVG;
// An icon button with its hit area, as the header lays them out.
const BUTTON: f32 = H_ICON_BUTTON + 4.;
// Between the header's buttons: their hit areas nearly touch, as a
// toolbar's do.
const BUTTONS_GAP: f32 = S2;
// The window buttons' 24 px faces sit S6 apart, as GNOME's do; their hit
// areas reach 2 px past each face, so the areas themselves are closer.
const WINDOW_BUTTON_GAP: f32 = S6 - (BUTTON - H_ICON_BUTTON);
// The waiting dot's box, set in from the show sidebar button's corner so
// it sits on the icon's top right.
const WAITING_DOT_AT: f32 = S2;
// Where the welcome's top sits, as a share of the pane's height: a little
// above the middle, where the eye lands first.
const WELCOME_TOP: f32 = 0.24;
// How long a tab waits for undo's copy before its pane says why
// (render_holding). A folder copied before is done well inside it.
pub(super) const HOLD_SAYS: Duration = Duration::from_millis(1500);
// How long the header says "copied" where the path was.
const COPIED: Duration = Duration::from_millis(1200);
// The width of the check and "copied". A path narrower than that says it
// with the check alone, so the path keeps its width.
const COPIED_W: f32 = 62.;
const CHECK: f32 = ICON_SM;
// The path's hover fill reaches this far past its text on either side,
// pulled back by as much so the text stays where it was.
const PATH_PAD: f32 = S4;
// The header's hover group: in a pane without the keys its buttons show
// only while the pointer is over it (waits).
const HEADER_GROUP: &str = "pane-header";

// What the button slot says while the tab starts, and the room it takes:
// the spinner, the word and the padding either side.
const STARTING: &str = "Starting";
fn starting_width(window: &Window) -> f32 {
    S6 + ICON_XS + S6 + drawn(window, STARTING, Type::Small) + S6
}
// The most of an account's name the header's badge shows.
const ACCOUNT_CHARS: usize = 20;
// The "·" between the name, the note and the path: about 4 px of glyph
// and the gap after it.
const DOT_W: f32 = S4 + S8;

impl Workspace {
    // The more button's menu, under the button where it was drawn, else
    // beside the pointer.
    fn more_menu(&self, id: u64, focused: bool, at: Point<Pixels>) -> Menu {
        match self.more_button.get().filter(|_| focused) {
            Some(button) => Menu::under(id, button),
            None => Menu::new(id, at + point(px(-200.), px(16.))),
        }
    }

    // `width` fixes the pane's width while the sidebar slides; otherwise it
    // takes what the sidebar leaves.
    pub(super) fn render_pane(
        &mut self,
        mode: SidebarMode,
        width: Option<Pixels>,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> Div {
        let t = theme::tokens(cx).clone();
        self.watch_output(window, cx);
        let id = self.kennel.tab().map(|tab| tab.id);
        let came_into_view = std::mem::replace(&mut self.in_pane, id) != id;
        // Where this pane sits: the whole pane area, or one of the split's.
        let frame = self
            .panes
            .frame
            .unwrap_or_else(|| self.whole_frame(mode, window));
        let body = match self.kennel.tab().and_then(Tab::view).cloned() {
            Some(view) => {
                // It may have been hidden while the window changed size;
                // its draw measures the pane and tells its program at once.
                if came_into_view {
                    view.update(cx, |view, cx| view.came_into_view(cx));
                }
                let held = self.render_held(&t, cx);
                self.render_terminal(self.kennel.active, view, held, &t, window, cx)
            }
            None if self.kennel.tab().is_some_and(Tab::holding) => self.render_holding(&t, cx),
            // Asleep, or exited with nothing to show: the last screen with
            // the state bar at its foot.
            None if (self.kennel.tab()).is_some_and(|tab| self.shows(tab, cx) == Shows::Bar) => {
                let still = self.render_still(true, cx);
                let bar = self.render_state_bar(self.kennel.active, true, None, &t, cx);
                div()
                    .id("card")
                    .key_context(CARD)
                    .track_focus(&self.card_focus)
                    .relative()
                    .size_full()
                    .map(|el| self.card_keys(el, cx))
                    .children(still)
                    .child(bar)
                    .into_any_element()
            }
            // More to say than the bar has room for: the card, on the
            // bar's foot, over the tab's last screen dimmed.
            None if self.kennel.tab().is_some() => {
                let still = self.render_still(false, cx);
                let card = self.render_card(cx);
                div()
                    .id("card")
                    .key_context(CARD)
                    .track_focus(&self.card_focus)
                    .relative()
                    .size_full()
                    .map(|el| self.card_keys(el, cx))
                    .children(still)
                    .child(card_dock(card))
                    .into_any_element()
            }
            None => {
                let height = frame.h - px(HEADER);
                let content = self.render_empty(mode, window, cx);
                // On a short pane the share would push the end out of
                // sight: then it sits in the middle, or at the top.
                let top =
                    (height * WELCOME_TOP).min(((height - px(WELCOME_HEIGHT)) / 2.).max(px(S24)));
                div()
                    .id("card")
                    .key_context(CARD)
                    .track_focus(&self.card_focus)
                    .size_full()
                    .flex()
                    .flex_col()
                    .items_center()
                    .overflow_y_scroll()
                    .pt(top)
                    .pb(px(S24))
                    .px(px(S24))
                    .map(|el| self.welcome_keys(el, cx))
                    .child(content)
                    .into_any_element()
            }
        };
        let drop = self
            .kennel
            .tab()
            .and_then(Tab::view)
            .cloned()
            .map(|view| self.render_drop(self.kennel.active, view, &t, cx));
        div()
            .relative()
            .flex()
            .flex_col()
            .map(|el| match width {
                Some(width) => el.flex_none().w(width),
                None => el.flex_1(),
            })
            .min_w_0()
            .h_full()
            .rounded(px(R_PANE))
            .bg(t.bg_pane)
            // A workspace with no tabs has a header with no tab in it.
            .child(self.render_header(
                mode,
                self.kennel.active_here().unwrap_or(usize::MAX),
                frame,
                true,
                window,
                &t,
                cx,
            ))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    // A click in the pane goes back to work: the selection
                    // in the sidebar clears, and the terminal or card there
                    // takes the keys as it always does.
                    .capture_any_mouse_down(cx.listener(|this, _, _, cx| {
                        this.clear_selection(cx);
                    }))
                    .child(body)
                    // The composer sits where the new output pill would,
                    // so the pill waits until it closes.
                    .when(self.prompts.composer.is_none(), |el| {
                        el.children(self.render_new_output(&t, cx))
                    })
                    .children(self.render_composer(
                        width.unwrap_or(self.pane_width(mode, window)),
                        window,
                        cx,
                    )),
            )
            .children(drop)
    }

    // Lines arriving below a terminal you have scrolled back in would go by
    // unseen: a pill says so until you are back at the bottom.
    fn watch_output(&mut self, window: &mut Window, cx: &mut Context<Workspace>) {
        let news = (self.kennel.tab())
            .and_then(Tab::view)
            .is_some_and(|view| view.read(cx).news_below());
        if news != self.fx.new_output.shown() {
            let calm = self.calm(cx);
            if news {
                self.fx.new_output.show(calm);
            } else {
                self.fx.new_output.hide(calm);
            }
            window.request_animation_frame();
        }
    }

    // 12 px above the pane's bottom and 20 in from its right, clear of the
    // scrollbar. A click goes back to the bottom, and the pill goes.
    fn render_new_output(&self, t: &Tokens, cx: &mut Context<Workspace>) -> Option<Stateful<Div>> {
        let pill = &self.fx.new_output;
        if !pill.visible() {
            return None;
        }
        let hover = t.overlay.blend(t.hover);
        Some(
            ringed(
                popover_surface(t).id("new-output"),
                Role::Button,
                "New Output",
                t,
            )
            .absolute()
            .bottom(px(S12 - pill.offset()))
            .right(px(S20))
            .flex_row()
            .items_center()
            .gap(px(S6))
            .h(px(H_BUTTON_MD))
            .px(px(S10))
            .py_0()
            .opacity(pill.opacity())
            .typ(Type::Small)
            .text_color(t.text_secondary)
            .hover(move |s| s.bg(hover))
            .when(pill.shown(), |el| {
                el.occlude().on_click(cx.listener(|this, _, window, cx| {
                    if let Some(view) = this.kennel.tab().and_then(Tab::view).cloned() {
                        view.update(cx, |view, cx| view.scroll_to_bottom(cx));
                    }
                    this.focus_active(window, cx);
                }))
            })
            .child("New Output")
            .child(icon("icons/arrow-down.svg", ICON_SM, t.text_secondary)),
        )
    }

    // Files dragged in from a file manager land anywhere on the pane of a
    // running tab and are typed in as their paths. While they are over it
    // the pane takes an accent ring and says what a drop does; otherwise
    // this layer is invisible and lets every click and key through to the
    // terminal.
    // In a split the pane they are dropped on takes the keys first.
    pub(super) fn render_drop(
        &self,
        index: usize,
        view: Entity<TerminalView>,
        t: &Tokens,
        cx: &mut Context<Workspace>,
    ) -> Div {
        let (accent, tint) = (t.accent, t.accent_soft);
        let id = self.kennel.tabs.get(index).map(|t| t.id);
        #[cfg(debug_assertions)]
        let shown = super::demo::DROP_OVER.load(std::sync::atomic::Ordering::Relaxed)
            && index == self.kennel.active;
        #[cfg(not(debug_assertions))]
        let shown = false;
        div()
            .group("drop")
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(R_PANE))
            .when(shown, |el| {
                el.bg(tint).border(stroke(2.)).border_color(accent)
            })
            .drag_over::<ExternalPaths>(move |s, _, _, _| {
                s.bg(tint).border(stroke(2.)).border_color(accent)
            })
            .on_drop(cx.listener(move |this, paths: &ExternalPaths, window, cx| {
                if let Some(index) = id.and_then(|id| this.kennel.index_of(id)) {
                    this.show(index, window, cx);
                }
                this.paste_dropped(&view, paths.paths(), cx);
                this.focus_active(window, cx);
            }))
            .child(
                popover_surface(t)
                    .flex_row()
                    .items_center()
                    .gap(px(S8))
                    .px(px(INSET_X))
                    .py(px(S8))
                    .opacity(if shown { 1. } else { 0. })
                    .group_drag_over::<ExternalPaths>("drop", |s| s.opacity(1.))
                    .typ(Type::Small)
                    .text_color(t.text_primary)
                    .child(icon("icons/file.svg", ICON_LG, t.accent_text))
                    .child("Drop to paste paths"),
            )
    }

    pub(super) fn paste_dropped(
        &mut self,
        view: &Entity<TerminalView>,
        paths: &[std::path::PathBuf],
        cx: &mut Context<Workspace>,
    ) {
        let skipped = view.update(cx, |view, cx| view.paste_paths(paths, cx));
        if skipped > 0 {
            let text = match skipped {
                1 => "Left out a file whose name has control characters".to_string(),
                n => format!("Left out {n} files whose names have control characters"),
            };
            self.toast(text, false, cx);
        }
    }

    // The header of the pane showing tab `index`, at `frame`. Only the top
    // row of headers is the title bar, the window's top left one has the
    // system's buttons and the top right one those kennel draws. `focused`
    // says whether this pane has the keys: the others' names go quieter,
    // as a window's title does behind another.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn render_header(
        &self,
        mode: SidebarMode,
        index: usize,
        frame: Frame,
        focused: bool,
        window: &mut Window,
        t: &Tokens,
        cx: &mut Context<Workspace>,
    ) -> Stateful<Div> {
        let csd = matches!(window.window_decorations(), Decorations::Client { .. });
        let corner = frame.left && frame.top;
        let hidden = mode == SidebarMode::Hidden && corner;
        // The system's window buttons sit at the window's top left, in the
        // sidebar's header while it is docked and in this one otherwise. A
        // floating sidebar covers them here, but the name stays clear of
        // them as it slides away.
        // The header starts ISLAND_GAP into the window, on the island.
        let lights = (mode != SidebarMode::Docked && corner).then_some(self.title_inset);
        let lights = (lights.filter(|inset| *inset > Pixels::ZERO))
            .map(|inset| (inset - px(ISLAND_GAP)).max(Pixels::ZERO));
        // With nothing of the system's above it, the header is the title bar.
        let title_bar = frame.top && (csd || self.title_inset > Pixels::ZERO);
        // The buttons kennel draws under client decorations: those the
        // desktop puts first sit at the window's top left too, so here only
        // while the sidebar isn't docked there.
        let caption = &self.caption;
        let start: &[WindowButton] = match mode {
            SidebarMode::Docked => &[],
            _ if !corner => &[],
            _ => &caption.start,
        };
        let end: &[WindowButton] = match frame.right && frame.top {
            true => &caption.end,
            false => &[],
        };
        let tab = self.kennel.tabs.get(index);
        let id = tab.map_or(0, |t| t.id);
        div()
            .id(("pane-header", id))
            .group(HEADER_GROUP)
            .flex()
            .flex_none()
            .items_center()
            .gap(px(S8))
            .h(px(HEADER))
            // The tab's mark lines up with the terminal's first column; a button
            // before it carries its own inset.
            .map(|el| match lights {
                Some(inset) => el.pl(inset),
                None => el.pl(px(if hidden { S6 } else { INSET_X })),
            })
            .pr(px(S8))
            // No line under it: the header and what it heads are one
            // island (chrome::island).
            // A floating sidebar's header has them over this copy, which
            // keeps only their room, so tab doesn't reach buttons it can't
            // see and the name doesn't move as the sidebar comes and goes.
            .when(!start.is_empty(), |el| {
                el.child(if mode == SidebarMode::Floating {
                    div().flex_none().w(px(window_buttons_width(start.len())))
                } else {
                    window_buttons(start, caption.maximized, t)
                })
            })
            .when(hidden, |el| {
                // The sidebar's "2 waiting" is out of sight with it, so the
                // button that brings it back carries a dot while any tab
                // waits on you: no count and no motion, only that there is
                // something. Its name says how many.
                let waiting = (self.kennel.tabs.iter())
                    .filter(|tab| Shape::of(tab) == Shape::Waiting)
                    .count();
                let label = show_sidebar_label(waiting);
                el.child(
                    icon_button_bar("show-sidebar", IconName::PanelLeftOpen.path(), &label, t)
                        .relative()
                        .when(waiting > 0, |el| el.child(waiting_dot(t)))
                        .tooltip(action_tooltip(label, "toggle-sidebar"))
                        .tooltip_show_delay(tooltip_delay())
                        .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(|this, _, _, cx| this.set_sidebar(true, cx))),
                )
            })
            .when_some(tab, |el, tab| {
                // A split shows its layout's map, and a close button.
                let split = self.kennel.places() > 1;
                // Everything but the heading: the buttons and, without
                // server decorations, the window's own.
                // The buttons (tab_buttons), S2 apart, a split's map, and
                // "+2 Hidden" when panes are left out for room.
                let toggle = slot(self.header_shape(tab), tab.awake(), focused);
                let count = drawn_buttons(split, toggle.is_some()).len() as f32;
                let taken = count * BUTTON
                    + (count - 1.) * BUTTONS_GAP
                    + super::panes::hidden_room(frame, focused)
                    + if split { MAP_ROOM } else { 0. }
                    + if end.is_empty() {
                        0.
                    } else {
                        window_buttons_width(end.len()) + S8
                    }
                    + if start.is_empty() {
                        0.
                    } else {
                        window_buttons_width(start.len()) + S8
                    }
                    + if hidden { BUTTON + S8 } else { 0. }
                    // "Starting" in the sleep button's place.
                    + if toggle == Some(Slot::Starting) {
                        starting_width(window) - BUTTON
                    } else {
                        0.
                    };
                let room = frame.w - px(INSET_X + S8 + S8 + taken) - lights.unwrap_or_default();
                let memory = (self.memory(tab, cx))
                    .filter(|bytes| *bytes >= MEMORY_WORTH_SHOWING)
                    .map(procs::size);
                let folder = (tab.spec.folder.as_deref())
                    .and_then(|id| self.kennel.folder(id))
                    .map(|f| f.name.clone());
                let usage = self.tab_usage(tab);
                let copied = self.fx.copied.as_ref().is_some_and(|(id, _)| *id == tab.id);
                let note = self.header_note(tab, mode, t);
                let account = self.kennel.tab_account(tab).map(|label| {
                    let tip = account_tip(tab, &label, &self.kennel.home);
                    (label.name, tip)
                });
                let measure = |text: &str, role: Type| drawn(window, text, role);
                let place = Place {
                    room,
                    measure: &measure,
                    mark: marks::tab(&tab.spec, &self.kennel.agents, t.text_secondary, t),
                    folder,
                    memory,
                    usage,
                    copied,
                    note,
                    account,
                    focused,
                    front: self.front && focused,
                    held: self.held_screen(tab.id).is_some(),
                };
                let map = split.then(|| {
                    let at = self.kennel.place_of(index).unwrap_or(0);
                    let tip = super::panes::map_label(&self.kennel, at, frame.hidden);
                    // The map is the pane's handle in every header: the
                    // rest of a top header moves the window.
                    let map = div()
                        .id(("pane-map", id))
                        .flex_none()
                        .cursor_grab()
                        .on_drag(DragPane(id), |_, _, _, cx| cx.new(|_| Ghost))
                        .tooltip(tooltip(tip, None))
                        .tooltip_show_delay(tooltip_delay())
                        .child(super::panes::layout_map(
                            self.kennel.columns(),
                            at,
                            self.kennel.focused_place(),
                            t,
                        ));
                    waits(map, focused)
                });
                // The marks and buttons keep a right click from the window
                // menu, as the name and path do, and a left press from the
                // window drag: AppKit's drag takes the mouse until it is let
                // go, so the "Queued" and "Continue at" chips would never
                // see their click. Each chip still sees its press first.
                el.child(tab_heading(tab, &self.kennel.home, place, t, cx))
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .gap(px(S8))
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
                            .children(self.queue_mark(tab, t, cx))
                            .children(self.resume_mark(tab, t, cx))
                            .children(self.render_hidden_chip(frame, focused, t, cx))
                            .children(map)
                            .child(self.tab_buttons(tab, focused, split, t, cx)),
                    )
            })
            .when(tab.is_none(), |el| el.child(div().flex_1()))
            // Under client decorations, or with the Mac's lights in kennel's
            // headers, this header doubles as the title bar. Its buttons
            // stop the press, so only its empty parts move the window.
            // A header that isn't the title bar is the pane's handle all
            // along, as its map is.
            .when(
                !title_bar && tab.is_some() && self.kennel.places() > 1,
                |el| el.on_drag(DragPane(id), |_, _, _, cx| cx.new(|_| Ghost)),
            )
            .when(title_bar, |el| moves_window(el, cx))
            // A right click on a title bar kennel draws opens the window
            // menu the compositor's own bars have (move, resize, always on
            // top). Where the system draws the bar, it has that menu. The
            // name, the path, the status, the marks and every
            // button stop it, so only the header's empty parts open it.
            .when(csd && window.window_controls().window_menu, |el| {
                el.on_mouse_down(MouseButton::Right, |e, window, _| {
                    window.show_window_menu(e.position)
                })
            })
            .when(!end.is_empty(), |el| {
                el.child(div().flex_none().ml(px(S8)).child(window_buttons(
                    end,
                    caption.maximized,
                    t,
                )))
            })
    }

    // The whole path, not the shortened one the header shows. The header
    // says "copied" in its place for a moment instead of a toast, which
    // would turn up far from where you clicked.
    pub(super) fn copy_path(&mut self, id: u64, cx: &mut Context<Workspace>) {
        let Some(tab) = self.kennel.by_id(id) else {
            return;
        };
        let path = tab.spec.cwd.display().to_string();
        cx.write_to_clipboard(ClipboardItem::new_string(path));
        let back = cx.spawn(async |this, cx| {
            cx.background_executor().timer(COPIED).await;
            let _ = this.update(cx, |this, cx| {
                this.fx.copied = None;
                cx.notify();
            });
        });
        self.fx.copied = Some((id, back));
        cx.notify();
    }

    // How the tab reads in its pane header: starting for as long as its
    // last screen stands in, even once its program has printed under it.
    fn header_shape(&self, tab: &Tab) -> Shape {
        shape_of(tab, self.held_screen(tab.id).is_some())
    }

    // The focused pane's width: the pane area's, or its share of a split.
    pub(super) fn pane_width(&self, mode: SidebarMode, window: &Window) -> Pixels {
        match self.panes.frame {
            Some(frame) => frame.w,
            None => self.area_width(mode, window),
        }
    }

    // The pane area: everything the panes share.
    pub(super) fn area_width(&self, mode: SidebarMode, window: &Window) -> Pixels {
        // The docked sidebar, the island's gaps (chrome::island) and the
        // margin of a frame kennel draws itself.
        let docked = (mode == SidebarMode::Docked).then_some(self.sidebar.width);
        let margin = crate::platform::window::margins(window);
        window.viewport_size().width - margin.left - margin.right - px(across(docked))
    }

    // Sleep, more, and in a split the pane's close. A tab that isn't awake
    // has no first button: its pane's bar or card wakes it (slot). The focused
    // pane's menu hangs from its more button; another pane's opens where
    // it was clicked.
    fn tab_buttons(
        &self,
        tab: &Tab,
        focused: bool,
        split: bool,
        t: &Tokens,
        cx: &mut Context<Workspace>,
    ) -> Div {
        let id = tab.id;
        let mut close = split.then(|| {
            icon_button_bar("pane-close", "icons/close.svg", "Close pane", t)
                .tooltip(action_tooltip(
                    "Close pane, the tab keeps running",
                    "close-pane",
                ))
                .tooltip_show_delay(tooltip_delay())
                .on_click(
                    cx.listener(move |this, _, window, cx| this.close_pane_of(id, window, cx)),
                )
        });
        let slot = slot(self.header_shape(tab), tab.awake(), focused);
        let toggle = slot.map(|slot| match slot {
            Slot::Starting => {
                // Where the sleep button will be, and the one place that
                // says it: the pane under it stays blank, or shows the tab's
                // last screen dimmed, until the program draws.
                div()
                    .id("pane-starting")
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(S6))
                    .h(px(BUTTON))
                    .px(px(S6))
                    .typ(Type::Small)
                    .text_color(t.text_muted)
                    .child(marks::spinner(t.text_muted))
                    .child(STARTING)
                    .tooltip(tooltip(
                        format!("Starting {}", names::program(&tab.spec)),
                        None,
                    ))
            }
            Slot::Sleep => icon_button_bar("pane-sleep", "icons/moon.svg", "Sleep", t)
                .tooltip(action_tooltip("Sleep", "sleep-tab"))
                .on_click(cx.listener(move |this, _, window, cx| this.sleep(id, window, cx))),
        });
        let more = icon_button_bar("pane-more", IconName::Ellipsis.path(), "More", t)
            .tooltip(tooltip("More", None))
            .tooltip_show_delay(tooltip_delay())
            // On the press, as a native pull-down opens, so a drag to a line
            // and a release there picks it (Menu::pressed). Keys and touch
            // still open it with a click.
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    let menu = this.more_menu(id, focused, e.position);
                    let menu = menu.pressed(e.button, e.position);
                    this.open_overlay(Overlay::Menu(menu), window, cx);
                }),
            )
            .on_click(cx.listener(move |this, e: &ClickEvent, window, cx| {
                if matches!(e, ClickEvent::Mouse(_)) {
                    return;
                }
                let menu = this.more_menu(id, focused, e.position());
                this.open_overlay(Overlay::Menu(menu), window, cx);
            }));
        // "Starting" is news, not a button: it shows in every pane.
        let mut toggle = toggle.map(|toggle| match slot {
            Some(Slot::Starting) => toggle,
            _ => waits(toggle, focused),
        });
        let mut more = Some(waits(more, focused));
        // The buttons as drawn, without the slot when it holds nothing, so
        // a child's place in the row finds the button it is.
        let order = drawn_buttons(split, toggle.is_some());
        let drawn = self.more_button.clone();
        let closes = self.panes.closes.clone();
        // The more button is the one its menu opens under. Open in editor
        // is in it, under Working folder, and on its key.
        div()
            .flex()
            .flex_none()
            .gap(px(BUTTONS_GAP))
            .children(order.iter().filter_map(|button| match button {
                Button::Toggle => toggle.take().map(|b| b.tooltip_show_delay(tooltip_delay())),
                Button::More => more.take(),
                Button::Close => close.take().map(|close| waits(close, focused)),
            }))
            .on_children_prepainted(move |children, _, _| {
                let at = |button| {
                    let i = order.iter().position(|b| *b == button)?;
                    children.get(i).copied()
                };
                if focused {
                    drawn.set(at(Button::More));
                }
                let mut closes = closes.borrow_mut();
                match at(Button::Close) {
                    Some(bounds) => closes.insert(id, bounds),
                    None => closes.remove(&id),
                };
            })
    }

    // A tab whose agent waits for undo's copy of its folder (start in
    // tabs.rs). It reads as starting, as the terminal would: the header
    // says so, over the tab's last screen when it has one; a wait longer
    // than a moment says what for, with "Start Now". Until that shows,
    // enter does nothing here, and after, only a press that began while it
    // showed starts the agent (see
    // WakeKey and held_key in tabs.rs): the enter that woke the tab,
    // pressed again early or held, must not skip the copy without you
    // seeing what it skips. With tabs picked, the key wakes those instead.
    fn render_holding(&self, t: &Tokens, cx: &mut Context<Workspace>) -> AnyElement {
        let Some(tab) = self.kennel.tab() else {
            return Empty.into_any_element();
        };
        let id = tab.id;
        let program = names::program(&tab.spec).to_string();
        let long = offers_start_now(&tab.status, Instant::now());
        let screen = (!long).then(|| self.render_waiting_screen(t)).flatten();
        let folder = tilde(&tab.spec.cwd, &self.kennel.home);
        div()
            .id("card")
            .key_context(CARD)
            .track_focus(&self.card_focus)
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(S12))
            .px(px(S24))
            .rounded(px(R_PANE))
            .bg(t.bg_pane)
            .typ(Type::Small)
            .text_color(t.text_muted)
            .children(screen)
            .when(long, |el| {
                let start_now = key_button(
                    "hold-start",
                    "Start Now",
                    &keys::key("wake-tab"),
                    Kind::Secondary,
                    t,
                )
                .on_click(cx.listener(move |this, _, _, cx| this.start_now(id, cx)));
                let why = match self.keeper.wait(id) {
                    Some(Wait::Behind(other)) => format!(
                        "Undo keeps a copy of {folder} first, so it can bring back anything \
                         {program} changes. Copies go one at a time, and {} is being copied \
                         first.",
                        tilde(&other, &self.kennel.home)
                    ),
                    _ => format!(
                        "Undo is keeping a copy of {folder} first, so it can bring back \
                         anything {program} changes. A big folder's first copy takes a while."
                    ),
                };
                el.on_action(cx.listener(move |this, _: &WakeTab, _, cx| {
                    let Some(tab) = this.kennel.by_id(id) else {
                        return cx.propagate();
                    };
                    let targets = this.key_targets();
                    match held_key(&tab.status, Instant::now(), &this.wake_key, id, &targets) {
                        HeldKey::Start => this.start_now(id, cx),
                        HeldKey::Nothing => {}
                        HeldKey::Pass => cx.propagate(),
                    }
                }))
                .child(div().max_w(px(CARD_W)).text_center().child(why))
                .child(start_now)
            })
            .into_any_element()
    }

    // The terminal draws its own scrollback marker and scrollbar. Over it,
    // while the tab wakes, its last screen (`held`, see ui/screens.rs), or
    // without one, a blank pane until the program prints: the header's
    // button slot says "Starting", once.
    pub(super) fn render_terminal(
        &self,
        index: usize,
        view: Entity<TerminalView>,
        held: Option<AnyElement>,
        t: &Tokens,
        window: &Window,
        cx: &mut App,
    ) -> AnyElement {
        let tab = self.kennel.tabs.get(index);
        let starting = tab.and_then(Tab::run).is_some_and(Run::starting);
        // Cached, so frames drawn for the sidebar (a spinner, a hover) reuse
        // the terminal's last paint instead of laying out its grid again. The
        // terminal pads itself. Not while a screen reader is connected: gpui
        // leaves a cached view's nodes out of a frame that reuses it, so the
        // terminal would drop out of the tree on every sidebar frame.
        let terminal = if window.is_a11y_active() {
            if let Some(tab) = tab {
                let name = format!("{}, {}", tab.name(), names::program(&tab.spec));
                view.update(cx, |view, _| view.set_a11y_name(name.into()));
            }
            view.into_any_element()
        } else {
            view.clone()
                .cached(StyleRefinement::default().size_full())
                .into_any_element()
        };
        div()
            .relative()
            .size_full()
            .child(terminal)
            .when(starting, |el| {
                el.child(div().absolute().inset_0().rounded(px(R_PANE)).bg(t.bg_pane))
            })
            .children(held)
            .into_any_element()
    }
}

// How a tab's state reads in the header, if it says anything: a running tab
// says nothing, and every other state says its name, in the color of its
// news. Over a card or a wait for undo's copy the pane says how the tab is,
// so the header says nothing again: no asleep dot hanging after the path.
enum Says {
    Nothing,
    Word(&'static str, Hsla),
}

// `live` is whether the tab has a terminal; without one a card or the wait
// for undo's copy fills the pane.
fn says(shape: Shape, status: &Status, live: bool, focused: bool, t: &Tokens) -> Says {
    if !live {
        return Says::Nothing;
    }
    match (shape, status) {
        (_, Status::Failed(_)) => Says::Word("Couldn't start", t.danger_text),
        // Running is what a tab is most of the time; the header says
        // nothing about it, so a word there always means something.
        (Shape::Running, _) => Says::Nothing,
        // The button slot says it, where sleep will be. A pane
        // without the keys keeps its buttons out of sight, so its status
        // says it there instead.
        (Shape::Starting, _) if focused => Says::Nothing,
        (Shape::Waiting, _) => Says::Word("Waiting on you", t.warn_text),
        (Shape::Exited, _) => Says::Word("Exited", t.danger_text),
        (shape, _) => Says::Word(shape.label(), t.text_secondary),
    }
}

fn shape_of(tab: &Tab, held: bool) -> Shape {
    match held {
        true => Shape::Starting,
        false => Shape::of(tab),
    }
}

// What fills the header's first button slot.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Slot {
    // "Starting", in the focused pane only: elsewhere the buttons wait for
    // the pointer, so the status beside the name says it (says).
    Starting,
    Sleep,
}

// The header's buttons, left to right: sleep (or "Starting"), more, and in
// a split the pane's close.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Button {
    Toggle,
    More,
    Close,
}

fn buttons(split: bool) -> &'static [Button] {
    match split {
        true => &[Button::Toggle, Button::More, Button::Close],
        false => &[Button::Toggle, Button::More],
    }
}

fn drawn_buttons(split: bool, toggle: bool) -> Vec<Button> {
    let all = buttons(split).iter().copied();
    all.filter(|b| toggle || *b != Button::Toggle).collect()
}

// A tab that isn't awake has nothing there: the state bar or card in its
// pane offers the way back, with the wake key, and a second Wake in the
// header would say it twice. More and close keep their places, since the
// slot is the first of the buttons.
fn slot(shape: Shape, awake: bool, focused: bool) -> Option<Slot> {
    match (shape, awake) {
        (Shape::Starting, _) if focused => Some(Slot::Starting),
        (_, true) => Some(Slot::Sleep),
        (_, false) => None,
    }
}

// What the heading has to fit and say besides the tab itself.
struct Place<'a> {
    room: Pixels,
    // How wide a text is drawn in a role, in design px (drawn).
    measure: &'a dyn Fn(&str, Type) -> f32,
    // The sidebar folder the tab is in, first in the trail.
    folder: Option<String>,
    // The figure, for the path's tooltip: the header itself keeps to what
    // the tab is, where and what it is doing.
    memory: Option<String>,
    usage: Option<String>,
    // The path was just copied: the header says so where it was.
    copied: bool,
    // The tab's note, beside its name; it gives way after the path.
    note: Option<HeaderNote>,
    // The account the tab's agent runs on and what its tooltip says, once
    // folders give that agent more than one (Kennel::tab_account).
    account: Option<(String, String)>,
    // What runs in the tab: its agent's logo, or kennel's shell mark.
    mark: Div,
    // The window is in front; behind another app the name goes quieter, as
    // a native title does.
    front: bool,
    // The pane has the keys, and its header shows its buttons.
    focused: bool,
    // Its last screen still stands in for the live terminal while it wakes.
    held: bool,
}

// Name, path and status on one line, in `room`. The path gives way
// first: whole, then only the folder it ends in, then not at all, with the
// whole of it in a tooltip. A click copies it; a double click on
// the name renames the tab. A claude tab's context and cost (`usage`) show
// when you hover its status.
fn tab_heading(
    tab: &Tab,
    home: &std::path::Path,
    place: Place<'_>,
    t: &Tokens,
    cx: &mut Context<Workspace>,
) -> Div {
    let Place {
        room,
        measure,
        folder,
        memory,
        usage,
        copied,
        note,
        account,
        mark,
        front,
        focused,
        held,
    } = place;
    let id = tab.id;
    let name = tab.name();
    let path = tilde(&tab.spec.cwd, home);
    let shape = shape_of(tab, held);
    let says = says(shape, &tab.status, tab.view().is_some(), focused, t);
    // Widths worked out before layout: the name and the path as the font
    // draws them, the rest from average advances. The mark before the name
    // counts as part of it.
    let name_width = px(measure(&name, Type::BodyStrong).min(NAME_MAX) + ICON + S8);
    let says_width = match &says {
        Says::Nothing => px(0.),
        Says::Word(word, _) => px(10. + S6 + text_width(word, 7.1) + S8 + S4),
    };
    // The account stays whole: it says which plan the tab spends.
    let account = account.map(|(name, tip)| (fit(&name, ACCOUNT_CHARS), tip));
    let account_width = account
        .as_ref()
        .map_or(px(0.), |(name, _)| px(account_width(name)));
    // In a narrow pane the folder goes first, so the trail never runs
    // under the header's buttons.
    let rest = name_width + account_width + px(S8) + says_width;
    let folder = folder.filter(|f| keeps_crumb(room, rest, f));
    let crumb_width = folder.as_ref().map_or(px(0.), |f| px(crumb_width(f)));
    let name_width = name_width + account_width + crumb_width;
    // In a narrow pane the note gives way too, after the path.
    let note_room = room - name_width - px(S8 + DOT_W) - says_width - px(S8);
    let (note, note_width) = note.and_then(|n| n.fit(note_room)).unzip();
    let has_note = note.is_some();
    // The note sits between dots: one after the name, and one before the
    // path when the path shows.
    let note_width = note_width.map_or(px(0.), |w| w + px(2. * DOT_W));
    let path_room = room - name_width - px(S8) - note_width - says_width;
    let last = tab.spec.cwd.file_name().map(|f| f.to_string_lossy());
    let shown = fit_path(&path, last.as_deref(), path_room, |text| {
        measure(text, Type::Small)
    });
    let shortened = shown.as_deref() != Some(path.as_str());
    let status = match says {
        Says::Nothing => None,
        Says::Word(word, color) => Some(
            div()
                .gap(px(S6))
                .typ(Type::Small)
                .text_color(color)
                .child(marks::status(shape, t))
                .child(word),
        ),
    };
    let label = Shape::explain(tab);
    // A press on either is not a press on the header, which moves or
    // zooms the window when it is the title bar.
    let title = div()
        .id("pane-name")
        .flex_none()
        .max_w(px(NAME_MAX))
        .truncate()
        .typ(Type::BodyStrong)
        .text_color(if front {
            t.text_primary
        } else {
            t.text_secondary
        })
        .tooltip(action_tooltip("Double-click to rename", "rename-tab"))
        .tooltip_show_delay(tooltip_delay())
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                if e.click_count != 2 {
                    return;
                }
                cx.stop_propagation();
                this.start_rename(Renaming::Tab(id), window, cx);
            }),
        )
        .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
        .child(name);
    // The path keeps its width while it says "copied", so nothing after it
    // moves; the words sit over it. Only `~` is narrower than the check,
    // and grows by a few px to fit it.
    // A path too long for its room shows its last part alone, or nothing.
    let copy = shown.map(|shown| {
        let word = px(measure(&shown, Type::Small)) >= px(COPIED_W);
        let hover = t.hover;
        ringed(div().id("pane-path"), Role::Button, "Copy path", t)
            .relative()
            .min_w_0()
            .overflow_hidden()
            .whitespace_nowrap()
            .px(px(PATH_PAD))
            .mx(px(-PATH_PAD))
            .rounded(px(R_XS))
            .typ(Type::Small)
            .text_color(if copied {
                transparent_black()
            } else {
                t.text_muted
            })
            .hover(move |s| s.bg(hover))
            .tooltip(tooltip(path_tip(&path, shortened, memory.as_deref()), None))
            .tooltip_show_delay(tooltip_delay())
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, _, _, cx| this.copy_path(id, cx)))
            .child(shown)
            .when(copied, |el| {
                el.min_w(px(CHECK + 2. * PATH_PAD)).child(
                    div()
                        .absolute()
                        .inset_0()
                        .px(px(PATH_PAD))
                        .flex()
                        .items_center()
                        .gap(px(S4))
                        .typ(Type::Small)
                        .text_color(t.text_secondary)
                        .child(icon("icons/check.svg", CHECK, t.ok))
                        .when(word, |el| el.child("Copied")),
                )
            })
    });
    // The trail: the tab's folder, a slash, then the tab, which leads.
    let crumb = folder.map(|folder| {
        div()
            .flex()
            .flex_none()
            .items_baseline()
            .gap(px(S6))
            .typ(Type::Body)
            .child(
                div()
                    .max_w(px(CRUMB_MAX))
                    .truncate()
                    .text_color(t.text_secondary)
                    .child(folder),
            )
            .child(div().text_color(t.text_muted).child("/"))
    });
    // Folder, name and path on one baseline.
    let place = div()
        .flex()
        .min_w_0()
        .items_baseline()
        .gap(px(S8))
        .children(crumb)
        .child(title)
        .children(account.map(|(name, tip)| {
            // A click opens the account menu (ui/account_menu.rs).
            badge(name, Tone::Neutral, t)
                .id("pane-account")
                .tooltip(tooltip(tip, None))
                .tooltip_show_delay(tooltip_delay())
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |this, e: &ClickEvent, window, cx| {
                    let at = e.position() + point(px(0.), px(16.));
                    this.open_account_menu(id, at, window, cx);
                }))
        }))
        // Name · note · path, the note only when there is one.
        .when_some(note, |el, note| el.child(dot(t)).child(note))
        .when_some(copy, |el, copy| {
            el.when(has_note, |el| el.child(dot(t))).child(copy)
        });
    div()
        .flex()
        .flex_1()
        .min_w_0()
        .items_center()
        .gap(px(S8))
        .child(mark)
        .child(place)
        .when_some(status, |el, status| {
            let tip = match usage {
                Some(usage) => format!("{label} · {usage}"),
                None => label.to_string(),
            };
            // A little further off than the gap, so the status doesn't
            // read as the end of the path.
            el.child(
                status
                    .id("pane-status")
                    .ml(px(S4))
                    .flex()
                    .flex_none()
                    .items_center()
                    .h(px(18.))
                    .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
                    .tooltip(tooltip(tip, None))
                    .tooltip_show_delay(TOOLTIP_DELAY_STATUS),
            )
        })
}

// The path's tooltip: what a click does, and how much memory the tab's
// programs hold, which the header leaves out of its line.
fn path_tip(path: &str, shortened: bool, memory: Option<&str>) -> String {
    let copy = if shortened {
        format!("Copy {path}")
    } else {
        "Copy path".to_string()
    };
    match memory {
        Some(m) => format!("{copy} · {m} in memory"),
        None => copy,
    }
}

// The window buttons kennel draws under client decorations, in the order
// the desktop's layout gives (platform::client_buttons). Maximize shows
// restore while the window fills the screen.
pub(super) fn window_buttons(buttons: &[WindowButton], maximized: bool, t: &Tokens) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(WINDOW_BUTTON_GAP))
        .children(buttons.iter().map(|button| {
            match button {
                WindowButton::Minimize => {
                    caption_button("window-min", IconName::WindowMinimize.path(), "Minimize", t)
                        .window_control_area(WindowControlArea::Min)
                        .on_click(|_, window, _| window.minimize_window())
                }
                WindowButton::Maximize => {
                    let (glyph, label) = if maximized {
                        (IconName::WindowRestore, "Restore")
                    } else {
                        (IconName::WindowMaximize, "Maximize")
                    };
                    caption_button("window-max", glyph.path(), label, t)
                        .window_control_area(WindowControlArea::Max)
                        .on_click(|_, window, _| window.zoom_window())
                }
                WindowButton::Close => caption_button(
                    "window-close",
                    IconName::WindowClose.path(),
                    "Close the window",
                    t,
                )
                .window_control_area(WindowControlArea::Close)
                .on_click(|_, window, cx| {
                    window.dispatch_action(Box::new(crate::actions::CloseWindow), cx)
                }),
            }
        }))
}

// The width `count` window buttons take, for the header's sums.
pub(super) fn window_buttons_width(count: usize) -> f32 {
    match count {
        0 => 0.,
        n => n as f32 * BUTTON + (n - 1) as f32 * WINDOW_BUTTON_GAP,
    }
}

// How wide `text` is drawn in `role`, in design px, by the font in use:
// the header fits its name and path to what they take, not to an average
// advance that has to allow for the widest font. The text system keeps
// lines it shaped from frame to frame, so this costs a lookup at rest.
fn drawn(window: &Window, text: &str, role: Type) -> f32 {
    let (size, _, weight) = role.metrics();
    let run = TextRun {
        len: text.len(),
        font: Font {
            family: super::style::sans().unwrap_or_else(|| window.text_style().font_family),
            features: FontFeatures::default(),
            fallbacks: None,
            weight,
            style: FontStyle::Normal,
        },
        color: transparent_black(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let line = window
        .text_system()
        .shape_line(text.to_string().into(), px(size), &[run], None);
    super::style::design(line.width)
}

// A header button in a pane without the keys: it keeps its place, unseen,
// until the pointer comes over that header, so a split reads as names and
// not as rows of toolbars. Opacity only, so nothing moves when it shows;
// the focused pane's buttons are always there.
fn waits(button: Stateful<Div>, focused: bool) -> Stateful<Div> {
    match focused {
        true => button,
        false => button
            .opacity(0.)
            .group_hover(HEADER_GROUP, |s| s.opacity(1.)),
    }
}

// The tab's folder as the header has room for it: the whole path, else
// its last part alone, else nothing. A path cut mid-word, or down to a lone
// "…", says nothing you can read; the tooltip and Copy path keep it whole.
fn fit_path(
    path: &str,
    last: Option<&str>,
    room: Pixels,
    width: impl Fn(&str) -> f32,
) -> Option<String> {
    let fits = |text: &str| px(width(text)) <= room;
    if fits(path) {
        return Some(path.to_string());
    }
    last.filter(|last| !last.is_empty() && fits(last))
        .map(str::to_string)
}

// The show sidebar button's name, saying how many tabs wait on you while
// the sidebar that counts them is hidden.
fn show_sidebar_label(waiting: usize) -> String {
    match waiting {
        0 => "Show sidebar".into(),
        n => format!("Show sidebar, {n} waiting on you"),
    }
}

// The dot on the show sidebar button while a tab waits on you: in the
// waiting color, at the icon's top right corner, ringed in the header's
// own color so it reads apart from the icon's stroke. The ring keeps that
// color while the pointer fills the button, a faint edge on the fill: the
// dot against the fill itself falls under 3:1 in a light theme, and
// the ring keeps it at 3:1 or more in every one.
fn waiting_dot(t: &Tokens) -> Div {
    div()
        .absolute()
        .top(px(WAITING_DOT_AT))
        .right(px(WAITING_DOT_AT))
        .size(px(BADGE_DOT + 2. * BADGE_DOT_RING))
        .rounded_full()
        .border(stroke(BADGE_DOT_RING))
        .border_color(t.bg_pane)
        .bg(t.warn)
}

// The muted "·" between the parts of the heading.
fn dot(t: &Tokens) -> Div {
    div()
        .flex_none()
        .typ(Type::Small)
        .text_color(t.text_muted)
        .child("·")
}

// The trail's folder and slash, in design px.
fn crumb_width(folder: &str) -> f32 {
    text_width(folder, UI_AVG).min(CRUMB_MAX) + CRUMB_SLASH
}

// Whether the header keeps the folder before the name: only while the
// name, what follows it (`rest`) and a short path still fit in `room`.
fn keeps_crumb(room: Pixels, rest: Pixels, folder: &str) -> bool {
    room - rest >= px(crumb_width(folder) + CRUMB_PATH_MIN)
}

// The header's account chip, in design px: the name `fit` cut it to, in
// the badge's 11 px sans, its padding and the gap after it.
fn account_width(name: &str) -> f32 {
    small_width(name) + 2. * S6 + S8
}

#[cfg(test)]
mod tests {
    use super::{
        BUTTONS_GAP, Button, Says, Shape, Slot, UI_AVG, account_width, buttons, fit_path,
        keeps_crumb, path_tip, says, show_sidebar_label, slot,
    };
    use crate::app::Status;
    use crate::ui::headless::Headless;
    use crate::ui::theme;
    use gpui::{Bounds, Pixels, px};

    // Starting shows once: in the focused pane's button slot, and beside
    // the name in a pane without the keys, whose buttons wait unseen.
    #[test]
    fn a_starting_tab_says_so_once() {
        let t = theme::dark();
        let word =
            |shape, status: &Status, live, focused| match says(shape, status, live, focused, &t) {
                Says::Nothing => None,
                Says::Word(word, _) => Some(word),
            };
        // says reads the status only for a failed start; the shape says
        // the rest, so any other status stands in for a running one.
        let running = Status::Sleeping;
        // Starting, or its last screen still standing in.
        assert_eq!(slot(Shape::Starting, true, true), Some(Slot::Starting));
        assert_eq!(word(Shape::Starting, &running, true, true), None);
        assert_eq!(slot(Shape::Starting, true, false), Some(Slot::Sleep));
        assert_eq!(
            word(Shape::Starting, &running, true, false),
            Some("Starting")
        );
        // Waiting for undo's copy: no terminal yet. The focused pane's slot
        // says it; another pane's card does, so its header says nothing.
        for focused in [true, false] {
            assert_eq!(word(Shape::Starting, &running, false, focused), None);
        }
        // Asleep: the bar or card says so, with no dot after the path, and
        // offers Wake, so the header's slot is empty rather than a second
        // Wake.
        for focused in [true, false] {
            assert_eq!(
                word(Shape::Sleeping, &Status::Sleeping, false, focused),
                None
            );
            assert_eq!(slot(Shape::Sleeping, false, focused), None);
            assert_eq!(slot(Shape::Exited, false, focused), None);
        }
        // Running says nothing; the other states say their name, and the
        // slot sleeps the tab.
        for focused in [true, false] {
            assert_eq!(word(Shape::Running, &running, true, focused), None);
            assert_eq!(
                word(Shape::Waiting, &running, true, focused),
                Some("Waiting on you")
            );
            assert_eq!(slot(Shape::Running, true, focused), Some(Slot::Sleep));
        }
    }

    // No Open in editor; the close button only in a split.
    #[test]
    fn the_header_has_sleep_more_and_in_a_split_close() {
        assert_eq!(buttons(false), [Button::Toggle, Button::More]);
        assert_eq!(buttons(true), [Button::Toggle, Button::More, Button::Close]);
    }

    // With the sidebar hidden its "2 waiting" is out of sight, so the
    // button that brings it back says how many in its name.
    #[test]
    fn the_show_sidebar_button_names_what_waits() {
        assert_eq!(show_sidebar_label(0), "Show sidebar");
        assert_eq!(show_sidebar_label(2), "Show sidebar, 2 waiting on you");
    }

    // A window with two shell tabs that are asleep, as after a restart,
    // added without waking either, so nothing runs.
    fn two_asleep() -> Headless {
        let mut h = Headless::new();
        h.window.update(|this, _, _| {
            for name in ["a", "b"] {
                let spec = serde_json::from_value(serde_json::json!({
                    "name": name, "cwd": "/", "provider": "shell", "session": null,
                }));
                this.kennel.insert(spec.unwrap(), None);
            }
        });
        h.window.draw();
        h
    }

    // What the header's buttons left for their menus and presses: the More
    // button's bounds, for its menu to open under, and each pane's Close.
    fn button_bounds(h: &mut Headless) -> (Option<Bounds<Pixels>>, Vec<Bounds<Pixels>>) {
        h.read(|this, _, _| {
            let closes = this.panes.closes.borrow();
            let mut closes: Vec<_> = closes.values().copied().collect();
            closes.sort_by(|a, b| a.origin.x.partial_cmp(&b.origin.x).unwrap());
            (this.more_button.get(), closes)
        })
    }

    // A tab that isn't awake has no button in the slot, and the buttons
    // after it are still found where they are drawn: More's menu hangs
    // from More, and a press on Close is known as one.
    #[test]
    fn more_and_close_are_found_without_the_slot() {
        for exited in [false, true] {
            let mut h = two_asleep();
            if exited {
                h.window.update(|this, _, _| {
                    let id = this.kennel.tab().unwrap().id;
                    this.kennel
                        .exited(id, 1, vec!["error: lost connection".into()]);
                });
                h.window.draw();
            }
            let awake = h.read(|this, _, _| this.kennel.tabs.iter().any(|t| t.awake()));
            assert!(!awake);
            let (more, closes) = button_bounds(&mut h);
            let more = more.expect("no bounds for More in a single pane");
            assert!(closes.is_empty());
            assert_eq!(more.size.width, more.size.height);

            h.window.update(|this, window, cx| {
                let tabs = [0, 1];
                this.kennel.side_by_side(&tabs);
                this.focus_active(window, cx);
            });
            h.window.draw();
            let (more, closes) = button_bounds(&mut h);
            let more = more.expect("no bounds for More in a split");
            assert_eq!(closes.len(), 2, "a pane's Close went missing");
            // The focused pane's More, then its Close right after it, the
            // last button of its header.
            let next = more.origin.x + more.size.width + px(BUTTONS_GAP);
            let close = (closes.iter()).find(|close| f32::from(close.origin.x - next).abs() < 0.5);
            let close = close.expect("More's bounds are not those of More");
            assert_eq!(more.size, close.size);
            assert_eq!(more.origin.y, close.origin.y);
        }
    }

    // The dot is the only sign, so it reads against the header as a
    // graphic must (3:1) in every theme.
    #[test]
    fn the_waiting_dot_reads_in_every_theme() {
        use crate::ui::color::contrast;
        use crate::ui::palettes::PALETTES;
        for palette in PALETTES {
            let t = theme::derived(palette.id);
            // The dot meets its ring, in the pane's color, both at rest
            // and under the pointer, never the button's hover fill.
            let ratio = contrast(t.warn, t.bg_pane);
            assert!(
                ratio >= 3.,
                "{}: the waiting dot {ratio:.2} < 3",
                palette.id
            );
        }
    }

    #[test]
    fn a_path_fits_by_its_parts_and_never_shows_a_lone_ellipsis() {
        let path = "~/code/billing-service";
        let room = |chars: usize| px(chars as f32 * UI_AVG);
        // A character as wide as UI_AVG, standing in for the font.
        let fit = |path, last, chars| {
            fit_path(path, last, room(chars), |s: &str| {
                s.chars().count() as f32 * UI_AVG
            })
        };
        let last = Some("billing-service");
        assert_eq!(fit(path, last, 40).as_deref(), Some(path));
        assert_eq!(fit(path, last, 22).as_deref(), Some(path));
        // Too narrow for the whole of it: the folder it ends in.
        assert_eq!(fit(path, last, 21).as_deref(), Some("billing-service"));
        // Too narrow for that too: nothing, rather than "…" or "…ice".
        assert_eq!(fit(path, last, 14), None);
        assert_eq!(fit(path, None, 14), None);
        // Home has no last part, and fits anywhere there is room for it.
        assert_eq!(fit("~", None, 1).as_deref(), Some("~"));
        assert_eq!(fit("/", None, 0), None);
    }

    #[test]
    fn the_folder_gives_way_before_the_name_in_a_narrow_pane() {
        let name = px(27. * UI_AVG);
        // A wide pane keeps "folder / tab".
        assert!(keeps_crumb(px(900.), name, "kennel"));
        // About the room a split pane near its narrowest leaves.
        assert!(!keeps_crumb(px(320.), name, "a folder with a long name"));
        // The folder is capped, so a long one costs no more than CRUMB_MAX.
        assert_eq!(
            keeps_crumb(px(600.), name, &"f".repeat(200)),
            keeps_crumb(px(600.), name, &"f".repeat(400)),
        );
    }

    #[test]
    fn a_cjk_account_takes_the_room_it_is_drawn_in() {
        // A CJK character is about a square, as wide as the widest letter.
        assert_eq!(account_width("日本語"), account_width("MWm"));
        assert!(account_width("日本語") > account_width("abcde"));
    }

    // The header's line leaves the tab's memory out; the path's tooltip
    // has it, high or not.
    #[test]
    fn the_memory_is_in_the_path_tooltip_only() {
        assert_eq!(
            path_tip("~/Coding/kennel", false, Some("3.9 GB")),
            "Copy path · 3.9 GB in memory"
        );
        assert_eq!(
            path_tip("~/Coding/a/very/long/kennel", true, Some("420 MB")),
            "Copy ~/Coding/a/very/long/kennel · 420 MB in memory"
        );
        assert_eq!(path_tip("~/web", false, None), "Copy path");
        // Place carries the figure as text for the tooltip alone: nothing
        // beside the name decides whether it is high enough to show.
        let source = include_str!("pane.rs");
        let heading = &source[source.find("fn tab_heading(").unwrap()..];
        let heading = &heading[..heading.find("\n}\n").unwrap()];
        assert!(!heading.contains(".child(memory)"));
        assert!(!heading.contains("memory_width"));
    }
}
