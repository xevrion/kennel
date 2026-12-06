// Peek at a tab: its screen in a card over the pane, without going to it.
// (Called a glance here: the sidebar's `peek` is the tab numbers ctrl shows.)
//
// The peek key (keys.rs, "peek-tab") shows the tab you were on before this
// one, from any workspace; pressed again while its modifiers are held, the
// one before that, round and back again. Letting go of the modifiers closes
// the card. Pointing at a row in the sidebar with alt (option on a Mac) held
// for a moment shows that row's tab, until the pointer leaves the rows or
// alt is let go. A click on the card, or enter, goes to the tab; any other
// key or a click elsewhere closes it, and the key goes nowhere else, so esc
// meant for the card never reaches the agent.
//
// A key pressed while alt is held means alt is part of a key on its way
// (alt+j, or a character typed with option on a Mac), so it ends the
// hover's wait, and alt has to be let go and pressed again before pointing
// at a row shows anything. Holding the peek key down sends it again and
// again; those repeats leave the card where it is.
//
// A running tab shows its live screen, captured again each time its terminal
// draws, through a subscription that lives only as long as the card; a
// sleeping tab shows its last screen (screens.rs). Nothing is kept once the
// card is gone, and nothing runs while no card is up but, while alt is held,
// the one timer of a hover's wait and a listener for keys pressed with it.

use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use kennel::still;
use kennel::term::Screen;

use super::controls::modal_surface;
use super::marks::{self, Shape};
use super::style::px;
use super::style::{H_PANE_HEADER, PEEK_SHARE, S8, S16, Type, TypeExt, W_PEEK_MIN};
use super::tab_row::status_slot;
use super::theme;
use super::workspace::Workspace;
use crate::actions::PeekTab;
use crate::app::Status;
use crate::keys;
use crate::terminal::{self, TerminalView};

// How long the pointer rests on a row with alt held before its tab shows.
const HOVER_WAIT: Duration = Duration::from_millis(300);
// The smallest font a screen is shrunk to: past it a wide screen is cut
// off at the card's right edge instead.
const MIN_FONT: f32 = 4.;
// The card's body when there is no screen to show.
const H_EMPTY: f32 = 120.;
// The line under the screen that says how to use the card.
const H_FOOT: f32 = 32.;

// What opened the card, which says what closes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum By {
    // The peek key; `held` while a modifier of its was down as it was
    // pressed, so letting go closes it. A key with no modifier opens a card
    // that stays until a key or a click.
    Key { held: bool },
    // Alt held over a sidebar row.
    Hover,
}

pub(super) struct Glance {
    pub(super) tab: u64,
    pub(super) by: By,
    // Up, or closed and dropped at the next frame. It comes and goes at
    // once, as a menu does.
    shown: bool,
    // The live tab's screen as it was last captured, and whether its
    // terminal has drawn since.
    screen: Option<Rc<Screen>>,
    stale: bool,
    // The terminal it listens to, while the tab runs.
    watching: Option<(EntityId, Subscription)>,
    // Every key, ahead of the bindings, while the card is there.
    _keys: Subscription,
}

#[derive(Default)]
pub(super) struct Glancing {
    pub(super) card: Option<Glance>,
    // The row under the pointer, for alt pressed while already over it.
    hovered: Option<u64>,
    wait: Option<(u64, Task<()>)>,
    // Every key pressed in this window while alt is held.
    alt_keys: Option<Subscription>,
    // A key was pressed with alt held: no hover shows a tab until alt is
    // let go.
    spent: bool,
    // A press of the peek key with a card up, until its key-down says
    // whether it was the key held down repeating (step_on_press).
    stepping: bool,
}

impl Glancing {
    // Whether a card is up and not on its way out.
    pub(super) fn showing(&self) -> Option<u64> {
        let card = self.card.as_ref()?;
        card.shown.then_some(card.tab)
    }

    // Alt let go, or perhaps let go where this window couldn't see it.
    pub(super) fn alt_up(&mut self) {
        self.alt_keys = None;
        self.spent = false;
        self.wait = None;
    }
}

// The tabs the peek key goes through, most recently left first; those never
// left this run come after, in the sidebar's order. Never the tab you are on.
pub(super) fn recent(tabs: &[(u64, Option<Instant>)], active: Option<u64>) -> Vec<u64> {
    let mut order: Vec<(u64, Option<Instant>)> = (tabs.iter().copied())
        .filter(|(id, _)| Some(*id) != active)
        .collect();
    // Stable, so ties keep the sidebar's order.
    order.sort_by_key(|a| std::cmp::Reverse(a.1));
    order.into_iter().map(|(id, _)| id).collect()
}

// The tab a press of the peek key shows: the first in `order`, or with a
// card up the one after it, round to the first again.
pub(super) fn next(order: &[u64], showing: Option<u64>) -> Option<u64> {
    let at = showing.and_then(|id| order.iter().position(|&o| o == id));
    match at {
        Some(at) => order.get((at + 1) % order.len()).copied(),
        None => order.first().copied(),
    }
}

// Whether the modifiers held now close a card opened `by`.
pub(super) fn lets_go(by: By, modifiers: Modifiers) -> bool {
    match by {
        By::Key { held } => held && !modifiers.modified(),
        By::Hover => !hover_held(modifiers),
    }
}

// Alt alone: with anything else it is some other key on its way.
pub(super) fn hover_held(modifiers: Modifiers) -> bool {
    modifiers == Modifiers::alt()
}

// The font size that fits a screen `natural` big at `size` into `room`,
// never larger than the terminal's own.
pub(super) fn fit_font(size: f32, natural: Size<Pixels>, room: Size<Pixels>) -> f32 {
    let wide = f32::from(room.width) / f32::from(natural.width).max(1.);
    let tall = f32::from(room.height) / f32::from(natural.height).max(1.);
    (size * wide.min(tall).min(1.)).max(MIN_FONT.min(size))
}

// The card's last line. Held open by the peek key's modifiers, letting go
// closes it and the key again goes on; from alt over a row, letting go of
// alt does; opened by a key with no modifier, a key or a click closes it.
pub(super) fn how_to_use(by: By) -> String {
    match by {
        By::Key { held: true } => keys::fill(&format!(
            "Click or press {} to go to it[, {{peek-tab}} for the next]",
            keys::fixed("enter")
        )),
        By::Key { held: false } => format!(
            "Click or press {} to go to it, {} to close",
            keys::fixed("enter"),
            keys::fixed("escape")
        ),
        By::Hover => format!("Click or press {} to go to it", keys::fixed("enter")),
    }
}

impl Workspace {
    // The peek key. With a card up a press may be the key held down
    // repeating, which only its key-down event says: the key goes on to
    // the workspace's key listeners (step_on_press), and when it came from
    // no key at all (a demo step), the card moves on once this is done.
    pub(super) fn peek_tab(&mut self, _: &PeekTab, window: &mut Window, cx: &mut Context<Self>) {
        if self.overlay.is_some() {
            return;
        }
        if self.glancing.showing().is_some() {
            self.glancing.stepping = true;
            cx.propagate();
            cx.defer_in(window, |this, window, cx| {
                if std::mem::take(&mut this.glancing.stepping) {
                    this.step_glance(window, cx);
                }
            });
            return;
        }
        self.step_glance(window, cx);
    }

    // A key-down heard ahead of the terminal: true when it was the peek
    // key's, which goes no further. A repeat leaves the card as it is.
    pub(super) fn step_on_press(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !std::mem::take(&mut self.glancing.stepping) {
            return false;
        }
        if !event.is_held {
            self.step_glance(window, cx);
        }
        true
    }

    // The card on to the next tab, or up on the first.
    fn step_glance(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.overlay.is_some() {
            return;
        }
        let tabs: Vec<(u64, Option<Instant>)> =
            (self.kennel.tabs.iter()).map(|t| (t.id, t.left)).collect();
        let active = self.kennel.tab().map(|t| t.id);
        let showing = self.glancing.showing();
        let Some(id) = next(&recent(&tabs, active), showing) else {
            return;
        };
        let held = window.modifiers().modified();
        self.open_glance(id, By::Key { held }, window, cx);
    }

    pub(super) fn open_glance(
        &mut self,
        id: u64,
        by: By,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.glancing.wait = None;
        if self.kennel.tab().is_some_and(|t| t.id == id) || self.kennel.by_id(id).is_none() {
            return;
        }
        if self.glancing.card.is_none() {
            self.glancing.card = Some(Glance {
                tab: id,
                by,
                shown: false,
                screen: None,
                stale: true,
                watching: None,
                _keys: Self::hear_keys(window, cx),
            });
        }
        let Some(card) = self.glancing.card.as_mut() else {
            return;
        };
        if card.tab != id {
            card.tab = id;
            card.screen = None;
            card.stale = true;
            card.watching = None;
        }
        card.by = by;
        card.shown = true;
        cx.notify();
    }

    // The card goes, with its screen and its terminal's subscription.
    pub(super) fn close_glance(&mut self, cx: &mut Context<Self>) {
        self.glancing.wait = None;
        if let Some(card) = self.glancing.card.as_mut()
            && card.shown
        {
            card.shown = false;
            card.watching = None;
            cx.notify();
        }
    }

    // A click on the card, or enter: to the tab, wherever it is.
    fn go_to_glance(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        self.close_glance(cx);
        if let Some(index) = self.kennel.index_of(id) {
            self.show(index, window, cx);
            self.focus_active(window, cx);
        }
    }

    // Keys pressed in this window while the card is there, ahead of every
    // binding: a sleeping tab's card would wake on enter, and the terminal
    // would hear esc. The peek key goes on to its binding.
    fn hear_keys(window: &Window, cx: &mut Context<Self>) -> Subscription {
        let workspace = cx.weak_entity();
        let ours = window.window_handle().window_id();
        cx.intercept_keystrokes(move |event, window, cx| {
            let peek = crate::keys::is("peek-tab", &event.keystroke);
            if peek || window.window_handle().window_id() != ours {
                return;
            }
            let _ = workspace.update(cx, |this, cx| {
                if this.glance_key(&event.keystroke, window, cx) {
                    cx.stop_propagation();
                }
            });
        })
    }

    // Keys pressed in this window while alt is held, ahead of their
    // bindings, which would otherwise keep them from the workspace: any of
    // them ends the hover's wait until alt is let go.
    fn hear_alt_keys(window: &Window, cx: &mut Context<Self>) -> Subscription {
        let workspace = cx.weak_entity();
        let ours = window.window_handle().window_id();
        cx.intercept_keystrokes(move |_, window, cx| {
            if window.window_handle().window_id() != ours {
                return;
            }
            let _ = workspace.update(cx, |this, _| {
                this.glancing.spent = true;
                this.glancing.wait = None;
            });
        })
    }

    // True when the key was the card's, and goes nowhere else.
    fn glance_key(
        &mut self,
        keystroke: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(id) = self.glancing.showing() else {
            return false;
        };
        if window.modifiers().alt {
            self.glancing.spent = true;
        }
        if keystroke.key == "enter" {
            self.go_to_glance(id, window, cx);
        } else {
            self.close_glance(cx);
        }
        true
    }

    pub(super) fn glance_modifiers(
        &mut self,
        modifiers: Modifiers,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(card) = &self.glancing.card
            && card.shown
            && lets_go(card.by, modifiers)
        {
            self.close_glance(cx);
        }
        if !modifiers.alt {
            self.glancing.alt_up();
            return;
        }
        if self.glancing.alt_keys.is_none() {
            self.glancing.alt_keys = Some(Self::hear_alt_keys(window, cx));
        }
        if !hover_held(modifiers) {
            self.glancing.wait = None;
        } else if let Some(id) = self.glancing.hovered {
            self.wait_to_glance(id, window, cx);
        }
    }

    // The pointer onto or off the row of tab `id`.
    pub(super) fn hover_glance(
        &mut self,
        id: u64,
        hovered: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !hovered {
            if self.glancing.hovered == Some(id) {
                self.glancing.hovered = None;
                self.glancing.wait = None;
                // Onto the next row, its enter comes after this and turns
                // the card round to that tab before it has faded.
                if self
                    .glancing
                    .card
                    .as_ref()
                    .is_some_and(|c| c.by == By::Hover)
                {
                    self.close_glance(cx);
                }
            }
            return;
        }
        self.glancing.hovered = Some(id);
        if !hover_held(window.modifiers()) || self.glancing.spent {
            return;
        }
        // With a card up already, from one row to the next shows at once.
        let up = (self.glancing.card.as_ref()).is_some_and(|c| c.by == By::Hover);
        if up {
            self.open_glance(id, By::Hover, window, cx);
        } else {
            self.wait_to_glance(id, window, cx);
        }
    }

    // gpui says the pointer left a row only while the row is still drawn,
    // so a row that goes with the pointer on it (the sidebar hidden, its
    // folder folded, the tab closed) never says so, and alt held over the
    // pane would show its tab. Forgotten here, at each frame, with the wait
    // and any card it opened.
    pub(super) fn forget_hidden_row(&mut self, sidebar_drawn: bool, cx: &mut Context<Self>) {
        let Some(id) = self.glancing.hovered else {
            return;
        };
        let k = &self.kennel;
        if sidebar_drawn && k.index_of(id).is_some_and(|i| !k.hidden(i)) {
            return;
        }
        self.glancing.hovered = None;
        self.glancing.wait = None;
        if (self.glancing.card.as_ref()).is_some_and(|c| c.by == By::Hover) {
            self.close_glance(cx);
        }
    }

    fn wait_to_glance(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        let waiting = self.glancing.wait.as_ref().is_some_and(|(w, _)| *w == id);
        if waiting
            || self.glancing.spent
            || self.glancing.showing() == Some(id)
            || self.overlay.is_some()
        {
            return;
        }
        let task = cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(HOVER_WAIT).await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.glancing.wait = None;
                let still_here = this.glancing.hovered == Some(id);
                if still_here
                    && !this.glancing.spent
                    && hover_held(window.modifiers())
                    && window.is_window_active()
                {
                    this.open_glance(id, By::Hover, window, cx);
                }
            });
        });
        self.glancing.wait = Some((id, task));
    }

    // The screen the card shows: what a waking or held tab stands in with,
    // the live terminal's, or a sleeping tab's last one.
    fn glance_screen(&mut self, cx: &mut Context<Self>) -> Option<Rc<Screen>> {
        let id = self.glancing.card.as_ref()?.tab;
        if let Some(screen) = self.held_screen(id).or(self.waiting_screen(id)) {
            return Some(screen.clone());
        }
        let index = self.kennel.index_of(id)?;
        let Some(view) = self.kennel.tabs[index].view().cloned() else {
            return self.sleeping_screen(index, cx);
        };
        self.watch_glance(&view, cx);
        let card = self.glancing.card.as_mut()?;
        if card.stale || card.screen.is_none() {
            card.stale = false;
            card.screen = still::restore(&view.read(cx).still()).map(Rc::new);
        }
        card.screen.clone()
    }

    // Listens to the tab's terminal while the card shows it: each time it
    // draws, the card captures it again. A tab that woke has a new one.
    fn watch_glance(&mut self, view: &Entity<TerminalView>, cx: &mut Context<Self>) {
        let Some(card) = self.glancing.card.as_mut() else {
            return;
        };
        if !card.shown
            || card
                .watching
                .as_ref()
                .is_some_and(|w| w.0 == view.entity_id())
        {
            return;
        }
        let sub = cx.observe(view, |this, _, cx| {
            if let Some(card) = this.glancing.card.as_mut() {
                card.stale = true;
                cx.notify();
            }
        });
        card.watching = Some((view.entity_id(), sub));
        card.stale = true;
    }

    // The card, over the pane area right of a docked sidebar (`left` wide).
    pub(super) fn render_glance(
        &mut self,
        left: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let card = self.glancing.card.as_mut()?;
        let id = card.tab;
        let gone = !card.shown;
        // Gone to or closed: nothing is left to draw or keep.
        let here = self.kennel.tab().is_some_and(|t| t.id == id);
        if gone || here || self.kennel.by_id(id).is_none() || self.overlay.is_some() {
            self.glancing.card = None;
            return None;
        }
        let by = card.by;
        let screen = self.glance_screen(cx);
        let t = theme::tokens(cx).clone();
        let tab = self.kennel.by_id(id)?;
        let shape = Shape::of(tab);
        let status = Shape::describe(tab);
        let space = (self.kennel.spaces.len() > 1)
            .then(|| self.kennel.space_of_id(id))
            .flatten()
            .filter(|&s| s != self.kennel.space)
            .and_then(|s| self.kennel.spaces.get(s))
            .map(|s| format!("in {}", s.name));
        let name = tab.name();
        let asleep = matches!(tab.status, Status::Sleeping);
        let viewport = window.viewport_size();
        let margin = crate::platform::window::margins(window);
        let area = size(
            viewport.width - margin.left - margin.right - left,
            viewport.height - margin.top - margin.bottom,
        );
        let room = size(
            area.width * PEEK_SHARE,
            area.height * PEEK_SHARE - px(H_PANE_HEADER + H_FOOT),
        );
        // The screen sits on the terminal's own plane, which runs the
        // card's width when the screen is narrower, so the card reads as a
        // title over a window rather than a box around a picture.
        let body = match screen {
            Some(screen) => {
                let mut look = self.term_look();
                let natural = terminal::still_size(&screen, look, window);
                look.size = px(fit_font(f32::from(look.size), natural, room));
                let drawn = terminal::still_size(&screen, look, window);
                div()
                    .flex()
                    .flex_none()
                    .justify_center()
                    .bg(t.bg_pane)
                    .child(
                        div()
                            .flex_none()
                            .w(drawn.width.min(room.width))
                            .h(drawn.height.min(room.height))
                            .overflow_hidden()
                            .when(asleep, |el| el.opacity(0.7))
                            .child(terminal::still(screen, look)),
                    )
            }
            None => {
                let says = match (asleep, self.prefs.keep_screens) {
                    (true, false) => "Asleep. Its last screen isn't kept.",
                    (true, true) => "Asleep",
                    _ => "Nothing on its screen yet",
                };
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .h(px(H_EMPTY))
                    .px(px(S16))
                    .bg(t.bg_pane)
                    .typ(Type::Prose)
                    .text_color(t.text_muted)
                    .child(says)
            }
        };
        // Like the pane's own header: the status mark in its slot, the name
        // in medium, and what it is doing and where it is, quieter.
        let header = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(S8))
            .h(px(H_PANE_HEADER))
            .px(px(S16))
            .child(status_slot(marks::status(shape, &t)))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .typ(Type::BodyStrong)
                    .text_color(t.text_primary)
                    .child(name),
            )
            .child(
                div()
                    .flex_none()
                    .typ(Type::Small)
                    .text_color(t.text_muted)
                    .child(status),
            )
            .children(space.map(|space| {
                div()
                    .min_w_0()
                    .truncate()
                    .typ(Type::Small)
                    .text_color(t.text_muted)
                    .child(space)
            }));
        // How to use it, in words: the keys are written as they are, with
        // no caps, and the card says only what this way of opening it does.
        let footer = div()
            .flex()
            .flex_none()
            .items_center()
            .h(px(H_FOOT))
            .px(px(S16))
            .child(div().min_w_0().truncate().child(how_to_use(by)))
            .typ(Type::Small)
            .text_color(t.text_muted);
        let surface = modal_surface(&t)
            .id("glance")
            .flex_none()
            .min_w(px(W_PEEK_MIN).min(area.width - px(2. * S16)))
            .max_w(area.width - px(2. * S16))
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.go_to_glance(id, window, cx);
                }),
            )
            .child(header)
            .child(body)
            .child(footer);
        Some(
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .right_0()
                .left(left)
                .flex()
                .items_center()
                .justify_center()
                .child(surface)
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use gpui_kit::{
        Capslock, KeyDownEvent, KeyUpEvent, Keystroke, Modifiers, ModifiersChangedEvent,
        MouseButton, point, px, size,
    };
    use kennel::provider::Provider;
    use kennel::state::TabSpec;

    use super::super::headless::Headless;
    use super::{By, MIN_FONT, fit_font, hover_held, how_to_use, lets_go, next, recent};

    #[test]
    fn the_key_goes_back_through_the_tabs_left_last_and_never_the_one_you_are_on() {
        let now = Instant::now();
        let ago = |s| Some(now - Duration::from_secs(s));
        // 1 is open; 3 was left just now, 2 before it, 4 never.
        let tabs = [(1, ago(1)), (2, ago(60)), (3, ago(5)), (4, None)];
        let order = recent(&tabs, Some(1));
        assert_eq!(order, [3, 2, 4]);
        assert_eq!(next(&order, None), Some(3));
        assert_eq!(next(&order, Some(3)), Some(2));
        assert_eq!(next(&order, Some(4)), Some(3));
        // A card on a tab that has gone starts over.
        assert_eq!(next(&order, Some(9)), Some(3));
        // Tabs never left keep the sidebar's order, and with only the open
        // tab there is nothing to peek at.
        assert_eq!(recent(&[(1, None), (2, None), (3, None)], Some(2)), [1, 3]);
        assert_eq!(next(&recent(&[(1, None)], Some(1)), None), None);
        // In a workspace with no tab open every tab is there.
        assert_eq!(recent(&[(1, None), (2, None)], None), [1, 2]);
    }

    #[test]
    fn letting_go_closes_what_holding_opened() {
        let none = Modifiers::none();
        let alt = Modifiers::alt();
        let alt_shift = Modifiers {
            alt: true,
            shift: true,
            ..Default::default()
        };
        let held = By::Key { held: true };
        assert!(!lets_go(held, alt_shift));
        // Shift let go first: alt still holds it.
        assert!(!lets_go(held, alt));
        assert!(lets_go(held, none));
        // A key with no modifier stays up until a key or a click.
        assert!(!lets_go(By::Key { held: false }, none));
        assert!(!lets_go(By::Hover, alt));
        assert!(lets_go(By::Hover, none));
        assert!(lets_go(By::Hover, alt_shift));
        assert!(hover_held(alt) && !hover_held(alt_shift) && !hover_held(Modifiers::control()));
    }

    fn spec(name: &str) -> TabSpec {
        TabSpec {
            name: Some(name.to_string()),
            cwd: format!("/nonexistent/{name}").into(),
            provider: Provider::Claude,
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
            resume: None,
        }
    }

    // Two sleeping tabs, the second open after the first: their ids.
    fn two_tabs(h: &mut Headless) -> (u64, u64) {
        let ids = h.window.update(|this, window, cx| {
            let a = this.kennel.insert(spec("api"), None);
            let b = this.kennel.insert(spec("web"), None);
            this.show(a, window, cx);
            this.show(b, window, cx);
            this.focus_active(window, cx);
            (this.kennel.tabs[a].id, this.kennel.tabs[b].id)
        });
        h.window.draw();
        ids
    }

    fn open(h: &mut Headless) -> Option<u64> {
        h.read(|this, _, _| this.glancing.showing())
    }

    #[test]
    fn the_key_shows_the_tab_left_last_and_letting_go_closes_it() {
        let mut h = Headless::new();
        let (api, web) = two_tabs(&mut h);
        h.steps("peek-tab");
        assert_eq!(open(&mut h), Some(api));
        // The open tab is never peeked at: pressed again it stays on api,
        // the only other one.
        h.steps("peek-tab");
        assert_eq!(open(&mut h), Some(api));
        assert_eq!(
            h.read(|this, _, _| this.kennel.tab().map(|t| t.id)),
            Some(web)
        );
        // Held as it was pressed, letting go closes it.
        h.window.update(|this, window, cx| {
            this.open_glance(api, By::Key { held: true }, window, cx);
            this.glance_modifiers(Modifiers::alt(), window, cx);
        });
        assert_eq!(open(&mut h), Some(api));
        h.window
            .update(|this, window, cx| this.glance_modifiers(Modifiers::none(), window, cx));
        assert_eq!(open(&mut h), None);
    }

    #[test]
    fn a_key_closes_the_card_and_goes_no_further_and_enter_goes_there() {
        let mut h = Headless::new();
        let (api, _) = two_tabs(&mut h);
        h.steps("peek-tab");
        h.press("escape");
        assert_eq!(open(&mut h), None);
        h.steps("peek-tab");
        h.press("enter");
        assert_eq!(open(&mut h), None);
        assert_eq!(
            h.read(|this, _, _| this.kennel.tab().map(|t| t.id)),
            Some(api)
        );
        // Once you are on the tab the card is gone, screen and all.
        assert!(h.read(|this, _, _| this.glancing.card.is_none()));
    }

    #[test]
    fn the_peek_key_itself_gets_past_the_card_to_its_binding() {
        let mut h = Headless::new();
        let (api, web) = two_tabs(&mut h);
        // As it is bound, whichever system's keys the tests run with.
        let key = h.read(|_, _, cx| {
            let keymap = cx.key_bindings();
            let keymap = keymap.borrow();
            let binding = keymap.bindings_for_action(&crate::actions::PeekTab).next();
            binding.expect("the peek key is bound").keystrokes()[0]
                .inner()
                .unparse()
        });
        h.press(&key);
        assert_eq!(open(&mut h), Some(api));
        h.press(&key);
        assert_eq!(open(&mut h), Some(api));
        // enter goes to the tab peeked at, and never wakes the sleeping
        // one whose card is under it.
        h.press("enter");
        let (on, asleep) = h.read(|this, _, _| {
            let web = this.kennel.by_id(web).unwrap();
            let asleep = matches!(web.status, crate::app::Status::Sleeping);
            (this.kennel.tab().map(|t| t.id), asleep)
        });
        assert_eq!(on, Some(api));
        assert!(asleep);
    }

    // The key as it is bound, whichever system's keys the tests run with.
    fn peek_key(h: &mut Headless) -> String {
        h.read(|_, _, cx| {
            let keymap = cx.key_bindings();
            let keymap = keymap.borrow();
            let binding = keymap.bindings_for_action(&crate::actions::PeekTab).next();
            binding.expect("the peek key is bound").keystrokes()[0]
                .inner()
                .unparse()
        })
    }

    fn modifiers(h: &mut Headless, modifiers: Modifiers) {
        h.window.simulate_event(ModifiersChangedEvent {
            modifiers,
            capslock: Capslock::default(),
        });
    }

    #[test]
    fn holding_the_peek_key_down_leaves_the_card_where_it_is() {
        let mut h = Headless::new();
        let (api, _) = two_tabs(&mut h);
        let notes = h.window.update(|this, window, cx| {
            let c = this.kennel.insert(spec("notes"), None);
            this.show(c, window, cx);
            this.focus_active(window, cx);
            this.kennel.tabs[c].id
        });
        h.window.draw();
        // From notes: web was left last, then api.
        let key = peek_key(&mut h);
        let keystroke = Keystroke::parse(&key).unwrap();
        modifiers(&mut h, keystroke.modifiers);
        h.window.simulate_keystroke(&key);
        h.window.draw();
        let web = h.read(|this, _, _| this.kennel.tabs[1].id);
        assert_eq!(open(&mut h), Some(web));
        // The key held down: its repeats move nothing, and reach nothing
        // else either.
        for _ in 0..5 {
            h.window.simulate_event(KeyDownEvent {
                keystroke: keystroke.clone(),
                is_held: true,
                prefer_character_input: false,
            });
            h.window.draw();
            assert_eq!(open(&mut h), Some(web));
        }
        assert!(h.read(|this, _, _| !this.glancing.stepping));
        // Let up and pressed again, it moves on.
        h.window.simulate_event(KeyUpEvent {
            keystroke: keystroke.clone(),
        });
        h.window.simulate_keystroke(&key);
        h.window.draw();
        assert_eq!(open(&mut h), Some(api));
        assert_eq!(
            h.read(|this, _, _| this.kennel.tab().map(|t| t.id)),
            Some(notes)
        );
    }

    // The window in front, as a hover only shows in it.
    fn in_front(h: &mut Headless) {
        h.window.update(|_, window, _| window.activate_window());
        h.wait(Duration::ZERO);
        assert!(h.read(|_, window, _| window.is_window_active()));
    }

    // Two tabs with the pointer resting on api's row and alt held.
    fn alt_over_api(h: &mut Headless) -> u64 {
        let (api, _) = two_tabs(h);
        in_front(h);
        modifiers(h, Modifiers::alt());
        h.window
            .update(|this, window, cx| this.hover_glance(api, true, window, cx));
        api
    }

    #[test]
    fn alt_held_over_a_row_shows_its_tab_after_a_moment() {
        let mut h = Headless::new();
        let api = alt_over_api(&mut h);
        assert_eq!(open(&mut h), None);
        h.wait(Duration::from_millis(400));
        assert_eq!(open(&mut h), Some(api));
    }

    #[test]
    fn a_key_pressed_with_alt_held_ends_the_wait_until_alt_is_pressed_again() {
        let mut h = Headless::new();
        let (api, web) = two_tabs(&mut h);
        in_front(&mut h);
        modifiers(&mut h, Modifiers::alt());
        h.window
            .update(|this, window, cx| this.hover_glance(api, true, window, cx));
        // alt+j: the next tab with Linux's keys, a character on a Mac.
        h.press("alt-j");
        h.wait(Duration::from_millis(400));
        assert_eq!(open(&mut h), None);
        // Still held, onto the row of whichever tab is not open now:
        // nothing either.
        let on = h.read(|this, _, _| this.kennel.tab().map(|t| t.id));
        let other = if on == Some(api) { web } else { api };
        h.window.update(|this, window, cx| {
            this.hover_glance(api, false, window, cx);
            this.hover_glance(other, true, window, cx);
        });
        h.wait(Duration::from_millis(400));
        assert_eq!(open(&mut h), None);
        // Let go and held again, the row shows its tab.
        modifiers(&mut h, Modifiers::none());
        modifiers(&mut h, Modifiers::alt());
        h.wait(Duration::from_millis(400));
        assert_eq!(open(&mut h), Some(other));
    }

    // The middle of tab `id`'s row, where the sidebar drew it.
    fn row_of(h: &mut Headless, id: u64) -> gpui_kit::Point<gpui_kit::Pixels> {
        h.read(|this, _, _| {
            let list = this.sidebar.list.get().expect("the sidebar is drawn");
            let index = this.kennel.index_of(id).unwrap();
            let rows = this.rows();
            let row = (rows.iter())
                .find(|p| p.row == super::super::sidebar::Row::Tab(index))
                .expect("the tab has a row");
            point(
                list.origin.x + list.size.width / 2.,
                list.origin.y + row.top + row.height / 2.,
            )
        })
    }

    #[test]
    fn a_row_hidden_under_the_pointer_shows_nothing_with_alt_held() {
        let mut h = Headless::new();
        // The sidebar comes and goes at once, as with reduced motion.
        h.window.update(|this, _, _| this.motion.software = true);
        let (api, _) = two_tabs(&mut h);
        in_front(&mut h);
        let at = row_of(&mut h, api);
        h.window.simulate_mouse_move(at);
        h.window.draw();
        assert_eq!(h.read(|this, _, _| this.glancing.hovered), Some(api));
        // The sidebar hidden from the keyboard, the pointer still where the
        // row was: alt held over the pane shows nothing.
        h.window.update(|this, _, cx| this.set_sidebar(false, cx));
        h.wait(Duration::ZERO);
        modifiers(&mut h, Modifiers::alt());
        h.wait(Duration::from_millis(400));
        assert_eq!(open(&mut h), None);
        modifiers(&mut h, Modifiers::none());
        // Nor does it when the row goes while alt is held and the card up.
        h.window.update(|this, _, cx| this.set_sidebar(true, cx));
        h.wait(Duration::ZERO);
        let at = row_of(&mut h, api) + point(px(1.), px(0.));
        h.window.simulate_mouse_move(at);
        modifiers(&mut h, Modifiers::alt());
        h.wait(Duration::from_millis(400));
        assert_eq!(open(&mut h), Some(api));
        h.window.update(|this, _, cx| this.set_sidebar(false, cx));
        h.wait(Duration::ZERO);
        assert_eq!(open(&mut h), None);
    }

    #[test]
    fn a_click_on_the_card_goes_to_its_tab() {
        let mut h = Headless::new();
        let (api, _) = two_tabs(&mut h);
        h.steps("peek-tab");
        assert_eq!(open(&mut h), Some(api));
        // The middle of the pane area right of the sidebar, where the card
        // sits.
        let at = h.read(|this, window, _| {
            let view = window.viewport_size();
            let left = px(this.sidebar.width);
            point(left + (view.width - left) / 2., view.height / 2.)
        });
        h.window.simulate_click(at, MouseButton::Left);
        h.window.draw();
        assert_eq!(open(&mut h), None);
        assert_eq!(
            h.read(|this, _, _| this.kennel.tab().map(|t| t.id)),
            Some(api)
        );
    }

    #[test]
    fn a_card_on_a_closed_tab_goes_at_the_next_frame() {
        let mut h = Headless::new();
        let (api, _) = two_tabs(&mut h);
        h.steps("peek-tab=0");
        assert_eq!(open(&mut h), Some(api));
        h.window.update(|this, _, cx| {
            this.kennel.remove(api);
            cx.notify();
        });
        h.window.draw();
        assert!(h.read(|this, _, _| this.glancing.card.is_none()));
    }

    #[test]
    fn the_card_says_how_to_use_it_the_way_it_was_opened() {
        let held = how_to_use(By::Key { held: true });
        let next = crate::keys::first("peek-tab").expect("the peek key has a key");
        let (enter, esc) = (crate::keys::fixed("enter"), crate::keys::fixed("escape"));
        assert_eq!(
            held,
            format!("Click or press {enter} to go to it, {next} for the next")
        );
        let closes = format!("{esc} to close");
        assert!(how_to_use(By::Key { held: false }).ends_with(&closes));
        let hover = format!("Click or press {enter} to go to it");
        assert_eq!(how_to_use(By::Hover), hover);
    }

    #[test]
    fn a_screen_shrinks_to_fit_and_never_grows() {
        let natural = size(px(1000.), px(500.));
        // Half as wide as it needs, and tall enough: half the size.
        assert_eq!(fit_font(14., natural, size(px(500.), px(500.))), 7.);
        // The height is the tighter.
        assert_eq!(fit_font(14., natural, size(px(1000.), px(250.))), 7.);
        assert_eq!(fit_font(14., natural, size(px(4000.), px(4000.))), 14.);
        // Never past the smallest that still reads as text.
        assert_eq!(fit_font(14., natural, size(px(10.), px(10.))), MIN_FONT);
    }
}
