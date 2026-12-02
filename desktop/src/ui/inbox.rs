use std::time::{Instant, SystemTime};

use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::controls::{
    Named, action_tooltip, divider, empty_state, icon, icon_button_tinted, lift, quiet_action,
    ringed, section_label, sheet_header, tooltip, tooltip_delay,
};
use super::marks::{self, Shape};
use super::overlay::{LIST_PAD, MARK, MARK_GAP, ROW_X, palette_empty, palette_footer_with};
use super::sidebar::DEFAULT_WIDTH;
use super::style::px;
use super::style::{H_ICON_BUTTON, H_PALETTE_ROW, H_SECTION, INSET_X, R_SM, S2, S4, S8};
use super::style::{ICON_LG, ICON_SM, S6, Type, TypeExt, small_width};
use super::theme::{self, Tokens};
use super::workspace::{Overlay, Workspace};
use crate::actions::{MarkAllRead, ShowInbox};
use crate::attention::{Event, What, ago};
use crate::clock::clock;

const ROW: f32 = H_PALETTE_ROW;
// Rows in view before the list scrolls.
const MAX_ROWS: f32 = 10.;
// The age column at a row's right end, wide enough for "1h 5m".
const AGE: f32 = 48.;
// The sidebar's header fits the new count, up to "99+", from its default
// width on; narrower, a dot on the icon says there is news.
const COUNT_FROM: f32 = DEFAULT_WIDTH;
const INBOX_ICON: &str = "icons/inbox.svg";
// The dot on the icon that says there is news when the number has no room,
// in from the button's top right corner, clear of the tray's outline.
const DOT: f32 = S6;
const DOT_INSET: f32 = 3.;
// The key that marks everything read while the inbox is open (actions.rs).
const READ_KEY: &str = "r";

// alt+i: every finish, question, failure and exit across tabs, unread
// first, each newest first. Kept in memory only (attention.rs).
pub struct Inbox {
    // The selected event by its serial, not its place: events arrive at the
    // top while the inbox is open, and enter must still go where you chose.
    // None until the first render picks the first row.
    selected: Option<u64>,
    // Its place when last seen, kept for when the event itself goes (moved
    // up by a newer one like it, or its tab closed).
    at: usize,
    scroll: ScrollHandle,
}

impl Inbox {
    pub(super) fn new() -> Inbox {
        Inbox {
            selected: None,
            at: 0,
            scroll: ScrollHandle::new(),
        }
    }

    // The selected event's place among the listed ones. One that went is
    // followed by whichever event now sits where it was.
    fn index(&mut self, listed: &[&Event]) -> usize {
        let found = self
            .selected
            .and_then(|serial| listed.iter().position(|e| e.serial == serial));
        let ix = found.unwrap_or(self.at).min(listed.len().saturating_sub(1));
        self.select(ix, listed);
        ix
    }

    fn select(&mut self, ix: usize, listed: &[&Event]) {
        self.at = ix;
        self.selected = listed.get(ix).map(|e| e.serial);
    }

    // The tab of the selected event, for s to snooze (snooze.rs).
    pub(super) fn selected_tab(&mut self, listed: &[&Event]) -> Option<u64> {
        listed.get(self.index(listed)).map(|e| e.tab)
    }

    // The selected event's tab and when it happened, for its turn's
    // receipt (receipt.rs).
    pub(super) fn selected_event(&mut self, listed: &[&Event]) -> Option<(u64, SystemTime)> {
        listed.get(self.index(listed)).map(|e| (e.tab, e.wall))
    }

    // Back to the first row, scrolled to the top.
    fn reset(&mut self) {
        self.selected = None;
        self.at = 0;
        self.scroll.scroll_to_item(0);
    }

    // Up and down keep the selected event in view; the pointer only
    // selects what it is over, which is in view already.
    pub fn step(&mut self, step: isize, listed: &[&Event], unread: usize) {
        let total = listed.len();
        let last = total.saturating_sub(1) as isize;
        let ix = (self.index(listed) as isize + step).clamp(0, last.max(0)) as usize;
        self.select(ix, listed);
        let lines = lines(unread, total);
        // A heading right above the first event comes into view with it.
        match lines.iter().position(|l| *l == Line::Event(ix)) {
            Some(1) => self.scroll.scroll_to_item(0),
            Some(at) => self.scroll.scroll_to_item(at),
            None => {}
        }
    }
}

// The list's lines: section headings and events, by their place among the
// listed events.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Line {
    Heading(&'static str),
    Event(usize),
}

// "new" over the unread events and "earlier" over the rest, each only when
// it has any.
fn lines(unread: usize, total: usize) -> Vec<Line> {
    let mut lines = Vec::new();
    if unread > 0 {
        lines.push(Line::Heading("New"));
        lines.extend((0..unread).map(Line::Event));
    }
    if total > unread {
        lines.push(Line::Heading("Earlier"));
        lines.extend((unread..total).map(Line::Event));
    }
    lines
}

impl Workspace {
    // alt+i opens it, and closes it again.
    pub(super) fn show_inbox(
        &mut self,
        _: &ShowInbox,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match &self.overlay {
            Some(Overlay::Inbox(_)) => self.close_overlay(window, cx),
            _ => {
                if self.make_way(window, cx) {
                    self.open_inbox(window, cx);
                }
            }
        }
    }

    pub(super) fn open_inbox(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_overlay(Overlay::Inbox(Inbox::new()), window, cx);
    }

    pub(super) fn mark_all_read(
        &mut self,
        _: &MarkAllRead,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(Overlay::Inbox(inbox)) = &mut self.overlay {
            let news: Vec<u64> = self
                .attention
                .listed()
                .iter()
                .filter(|e| !e.read)
                .map(|e| e.tab)
                .collect();
            self.attention.read_all();
            // The unseen marks on those tabs' rows say the same thing, so
            // they go too; alt+u still finds the tabs waiting on you. Other
            // tabs keep theirs, or "hide asleep" would drop rows the inbox
            // never listed.
            for tab in self.kennel.tabs.iter_mut().filter(|t| news.contains(&t.id)) {
                tab.unseen = false;
            }
            inbox.reset();
            cx.notify();
        }
    }

    // When the events in view happened, for the minute timer (attend.rs):
    // only those, or an inbox of a few hundred events would redraw at each
    // one's minute, several times a second.
    pub(super) fn inbox_ages(&self) -> Vec<Instant> {
        let Some(Overlay::Inbox(inbox)) = &self.overlay else {
            return Vec::new();
        };
        let listed = self.attention.listed();
        // Rows are the tallest lines, so this starts at or above the first
        // line in view; a few extra cover the headings.
        let first = (-inbox.scroll.offset().y / px(ROW)).max(0.) as usize;
        lines(self.attention.unread(), listed.len())
            .into_iter()
            .skip(first)
            .take(MAX_ROWS as usize + 3)
            .filter_map(|line| match line {
                Line::Event(ix) => listed.get(ix).map(|e| e.at),
                Line::Heading(_) => None,
            })
            .collect()
    }

    // Goes to the selected event's tab, ringing its row like the switcher.
    pub(super) fn submit_inbox(
        &mut self,
        mut inbox: Inbox,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let listed = self.attention.listed();
        let tab = listed.get(inbox.index(&listed)).map(|e| e.tab);
        let Some((id, index)) = tab.and_then(|id| Some((id, self.kennel.index_of(id)?))) else {
            self.overlay = Some(Overlay::Inbox(inbox));
            return;
        };
        self.close_overlay(window, cx);
        self.show(index, window, cx);
        // Already on it, show changes nothing, but you have looked now.
        self.attention.seen_tab(id);
        self.shown.seen(id);
        self.fx.locate = Some((id, Instant::now()));
    }

    pub(super) fn render_inbox(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let t = theme::tokens(cx).clone();
        let Some(Overlay::Inbox(inbox)) = &mut self.overlay else {
            return Empty.into_any_element();
        };
        let listed = self.attention.listed();
        let unread = self.attention.unread();
        let total = listed.len();
        let selected = inbox.index(&listed);
        let scroll = inbox.scroll.clone();
        let lines = lines(unread, total);
        let header = sheet_header(INBOX_ICON, "Inbox", &t).pr(px(ROW_X));
        let body = if total == 0 {
            let empty = empty_state(INBOX_ICON, "Nothing yet", empty_line(), &t);
            palette_empty(empty, &t)
        } else {
            let now = Instant::now();
            let wall_now = SystemTime::now();
            let height = lines
                .iter()
                .map(|l| match l {
                    Line::Heading(_) => H_SECTION,
                    Line::Event(_) => ROW,
                })
                .sum::<f32>()
                .min(ROW * MAX_ROWS + H_SECTION);
            let rows: Vec<AnyElement> = lines
                .iter()
                .filter_map(|line| match *line {
                    Line::Heading(text) => Some(section_label(text, &t).into_any_element()),
                    Line::Event(ix) => {
                        let event = listed.get(ix)?;
                        let look = (ix == selected, now, wall_now);
                        Some(self.inbox_row(ix, event, look, &t, cx))
                    }
                })
                .collect();
            div().flex_none().child(divider(false, &t)).child(
                div()
                    .relative()
                    .p(px(LIST_PAD))
                    .child(super::scroll::elastic(
                        "inbox-list-band",
                        &scroll,
                        div()
                            .id("inbox-list")
                            .list_box("Inbox")
                            .flex()
                            .flex_col()
                            .h(px(height))
                            .overflow_y_scroll()
                            .track_scroll(&scroll)
                            .children(rows),
                    ))
                    .vertical_scrollbar(&scroll),
            )
        };
        let tally = tally(unread, total, &t);
        // The one action the rows don't offer, there only while it would
        // do something; its key is in its tooltip.
        let read = (unread > 0).then(|| {
            quiet_action("inbox-read", "Mark All Read", Some(READ_KEY.into()), &t)
                .on_click(
                    cx.listener(|this, _, window, cx| this.mark_all_read(&MarkAllRead, window, cx)),
                )
                .into_any_element()
        });
        // A footer only while it has something to say.
        let footer = (tally.is_some() || read.is_some())
            .then(|| palette_footer_with(tally.unwrap_or_else(div), read, &t));
        div()
            .flex()
            .flex_col()
            .min_h_0()
            .child(header)
            .child(body)
            .children(footer)
            .into_any_element()
    }

    // The kind's glyph, the tab's name and what happened, and how long ago,
    // with the time of day in a tooltip. Unread rows have their name in
    // medium and full color; read ones step back to the quieter tones.
    fn inbox_row(
        &self,
        ix: usize,
        event: &Event,
        (selected, now, wall_now): (bool, Instant, SystemTime),
        t: &Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let name = self
            .kennel
            .by_id(event.tab)
            .map(|tab| tab.name())
            .unwrap_or_default();
        let (weight, named, said) = if event.read {
            (FontWeight::NORMAL, t.text_secondary, t.text_muted)
        } else {
            (FontWeight::MEDIUM, t.text_primary, t.text_secondary)
        };
        // The chosen row is lifted as in every list, so its mark keeps the
        // color that says what happened.
        let aged = t.text_muted;
        let label = event.label() + &self.snooze_note(event.tab).unwrap_or_default();
        let age = ago(now.saturating_duration_since(event.at));
        let at = format!("At {}", clock(event.wall, wall_now));
        let serial = event.serial;
        div()
            .id(("inbox", ix))
            .option(selected)
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(MARK_GAP))
            .w_full()
            .h(px(ROW))
            .px(px(INSET_X))
            .rounded(px(R_SM))
            .when(selected, |el| lift(el, t))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .justify_center()
                    .w(px(MARK))
                    .child(glyph(event.what, t)),
            )
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .items_baseline()
                    .gap(px(S8))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .typ(Type::Body)
                            .font_weight(weight)
                            .text_color(named)
                            .child(name),
                    )
                    // What a waiting agent asks can be long; the name
                    // keeps its room first.
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .typ(Type::Small)
                            .text_color(said)
                            .child(label),
                    ),
            )
            .child(
                div()
                    .id(("inbox-age", ix))
                    .flex()
                    .flex_none()
                    .justify_end()
                    .w(px(AGE))
                    .typ(Type::Caption)
                    .text_color(aged)
                    .tooltip(tooltip(at, None))
                    .tooltip_show_delay(tooltip_delay())
                    .child(age),
            )
            .on_mouse_move(cx.listener(move |this, _, _, cx| {
                if let Some(Overlay::Inbox(inbox)) = &mut this.overlay
                    && inbox.selected != Some(serial)
                {
                    inbox.selected = Some(serial);
                    cx.notify();
                }
            }))
            .on_click(cx.listener(move |this, _, window, cx| {
                if let Some(Overlay::Inbox(mut inbox)) = this.overlay.take() {
                    inbox.selected = Some(serial);
                    this.submit_inbox(inbox, window, cx);
                }
            }))
            .into_any_element()
    }

    // In the sidebar's header while anything is new: the inbox, with how
    // many beside it. Only news that wants you, a question, a failure or a
    // cut-off turn, takes the waiting color, as the header's "2 waiting" does; finishes
    // and the rest stay quiet. A narrow sidebar has no room for the
    // number, so a dot on the icon says it.
    // How wide that button is, in design pixels, for the header's budget:
    // none while nothing is new, an icon button's 28 with its ring, or with
    // the number its face, padding and ring.
    pub(super) fn inbox_button_width(&self) -> f32 {
        inbox_button_width(self.attention.unread(), self.sidebar.width)
    }

    pub(super) fn render_inbox_button(&self, t: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let unread = self.attention.unread();
        let open = cx.listener(|this, _, window, cx| {
            if this.overlay.is_none() {
                this.open_inbox(window, cx);
            }
        });
        // Quieter while the window is in the background, like the header's
        // other buttons; news keeps its color.
        let rest = if self.front {
            t.text_secondary
        } else {
            t.text_muted
        };
        let what = format!("{unread} new in the inbox");
        let listed = self.attention.listed();
        let urgent = wants_you(listed.iter().take(unread).map(|e| e.what));
        // Quiet news is as bright as the header's other buttons; under the
        // pointer it lifts as they do.
        let ink = if urgent { t.warn_text } else { rest };
        if self.sidebar.width < COUNT_FROM {
            let dot = div()
                .absolute()
                .top(px(DOT_INSET))
                .right(px(DOT_INSET))
                .size(px(DOT))
                .rounded_full()
                .bg(if urgent { t.warn } else { t.text_secondary });
            return icon_button_tinted("sidebar-inbox", INBOX_ICON, &what, rest, t)
                .relative()
                .child(dot)
                .tooltip(action_tooltip(what, "inbox"))
                .tooltip_show_delay(tooltip_delay())
                .on_click(open)
                .into_any_element();
        }
        let count = unread_label(unread);
        let (hover, lit) = (t.track, t.text_primary);
        ringed(div().id("sidebar-inbox"), Role::Button, what.clone(), t)
            .rounded(px(R_SM))
            .flex()
            .flex_none()
            .p(px(S2))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .tooltip(action_tooltip(what, "inbox"))
            .tooltip_show_delay(tooltip_delay())
            .on_click(open)
            .group("sidebar-inbox")
            .child(
                div()
                    .id("face")
                    .flex()
                    .items_center()
                    .gap(px(S4))
                    .h(px(H_ICON_BUTTON))
                    .pl(px(COUNT_INSET))
                    .pr(px(S8))
                    .rounded_full()
                    .text_color(ink)
                    .group_hover("sidebar-inbox", move |s| s.bg(hover))
                    .child(
                        icon(INBOX_ICON, ICON_LG, ink)
                            .group_hover("sidebar-inbox", move |s| s.text_color(lit)),
                    )
                    .child(div().typ(Type::Caption).child(count)),
            )
            .into_any_element()
    }
}

// Whether any of this news wants you: an agent waiting on you, stopped by
// its brake, cut off when Kennel last stopped (it waits for you to resume
// it), or one that failed, stopped on an error or exited with an error. A
// finish, a sleep or a clean exit can wait until you look.
fn wants_you(news: impl IntoIterator<Item = What>) -> bool {
    news.into_iter().any(|what| match what {
        What::Waiting | What::Failed | What::Errored | What::CutOff | What::Braked { .. } => true,
        What::Exited(code) => code != 0,
        _ => false,
    })
}

// How many are new, as the inbox button shows it.
fn unread_label(unread: usize) -> String {
    match unread {
        100.. => "99+".to_string(),
        n => n.to_string(),
    }
}

pub(super) fn inbox_button_width(unread: usize, sidebar_width: f32) -> f32 {
    if unread == 0 {
        return 0.;
    }
    if sidebar_width < COUNT_FROM {
        return H_ICON_BUTTON + S4;
    }
    2. * S2 + COUNT_INSET + ICON_LG + S4 + small_width(&unread_label(unread)) + S8
}

// The icon's inset from the left of the face with a count, the same as in
// the round button without one, so the icon stays put when an item arrives.
const COUNT_INSET: f32 = (H_ICON_BUTTON - ICON_LG) / 2.;

// The inbox with nothing in it: what will show up. The key that goes to
// the tab that needs you is in the menus and All keys, not in the sentence.
pub(super) fn empty_line() -> String {
    "Finishes, questions and exits from your tabs show up here".to_string()
}

// "3 new · 12 earlier", with the digits one width like the picker's count
// (ux-spec PA3). Only with both sections: with one, its heading and the
// sidebar's button say it already.
fn tally(unread: usize, total: usize, t: &Tokens) -> Option<Div> {
    if unread == 0 || unread == total {
        return None;
    }
    let count = |n: usize, word: &'static str| {
        div()
            .flex()
            .items_baseline()
            .gap(px(S4))
            .child(div().tabular_nums().child(n.to_string()))
            .child(word)
            .into_any_element()
    };
    Some(
        div()
            .flex()
            .items_baseline()
            .gap(px(S6))
            .typ(Type::Small)
            .text_color(t.text_muted)
            .child(count(unread, "new"))
            .child("·")
            .child(count(total - unread, "earlier")),
    )
}

// The same vocabulary as the sidebar: the waiting ring, the exit crosses,
// the asleep ring, and for a finish the done dot a row shows until you
// look; a brake gets a pause, a cut-off or failed turn the alert, a watch
// the eye its row had.
fn glyph(what: What, t: &Tokens) -> AnyElement {
    match what {
        What::Finished => marks::unseen_glyph(t).into_any_element(),
        What::Waiting => marks::status(Shape::Waiting, t),
        What::Failed => marks::status(Shape::Exited, t),
        What::Exited(0) => marks::status(Shape::Ended, t),
        What::Exited(_) => marks::status(Shape::Exited, t),
        What::Slept(_) => marks::status(Shape::Sleeping, t),
        What::Braked { .. } => icon("icons/pause.svg", ICON_SM, t.warn).into_any_element(),
        What::CutOff | What::Errored => {
            icon("icons/circle-alert.svg", ICON_SM, t.warn).into_any_element()
        }
        What::Printed => icon(super::watch::EYE, ICON_SM, t.text_secondary).into_any_element(),
    }
}

#[cfg(test)]
mod tests {
    use super::{COUNT_FROM, Inbox, Line, empty_line, inbox_button_width, lines, tally, wants_you};
    use crate::attention::{Event, What};
    use std::time::{Duration, Instant, SystemTime};

    // Finishes alone leave the inbox's count quiet; a question or a failure
    // among them turns it to the waiting color.
    #[test]
    fn only_news_that_wants_you_takes_the_waiting_color() {
        assert!(!wants_you([What::Finished, What::Finished]));
        let quiet = [
            What::Exited(0),
            What::Slept(Duration::from_secs(600)),
            What::Printed,
        ];
        assert!(!wants_you(quiet));
        assert!(wants_you([What::Finished, What::Waiting]));
        assert!(wants_you([What::Exited(1)]));
        assert!(wants_you([What::Failed]));
        assert!(wants_you([What::Errored]));
        assert!(wants_you([What::CutOff]));
        assert!(!wants_you([]));
    }

    #[test]
    fn the_inbox_button_is_wider_only_while_it_shows_a_number() {
        // Nothing new: no button at all.
        assert_eq!(inbox_button_width(0, COUNT_FROM), 0.);
        assert_eq!(inbox_button_width(5, COUNT_FROM - 1.), 32.);
        // 2 + 5 + 18 + 4 + the figures (7.9 each, 99+ past 99) + 8 + 2.
        assert!((inbox_button_width(5, COUNT_FROM) - 46.9).abs() < 0.01);
        assert!((inbox_button_width(140, COUNT_FROM) - 62.7).abs() < 0.01);
    }

    fn event(serial: u64) -> Event {
        Event {
            serial,
            tab: serial,
            what: What::Finished,
            at: Instant::now(),
            wall: SystemTime::now(),
            read: false,
            detail: None,
        }
    }

    #[test]
    fn the_selection_stays_on_its_event_while_others_arrive() {
        let (a, b, c, d) = (event(0), event(1), event(2), event(3));
        let mut inbox = Inbox::new();
        // Opened: the first row.
        assert_eq!(inbox.index(&[&c, &b, &a]), 0);
        inbox.step(1, &[&c, &b, &a], 3);
        assert_eq!(inbox.selected, Some(1));
        // A new event at the top pushes it down a row; it stays selected.
        assert_eq!(inbox.index(&[&d, &c, &b, &a]), 2);
        assert_eq!(inbox.selected, Some(1));
        // Its event went: the one now in its place takes over.
        assert_eq!(inbox.index(&[&d, &c, &a]), 2);
        assert_eq!(inbox.selected, Some(0));
        assert_eq!(inbox.index(&[&d]), 0);
        assert_eq!(inbox.index(&[]), 0);
        assert_eq!(inbox.selected, None);
    }

    #[test]
    fn new_and_earlier_head_their_events() {
        assert!(lines(0, 0).is_empty());
        assert_eq!(
            lines(1, 3),
            [
                Line::Heading("New"),
                Line::Event(0),
                Line::Heading("Earlier"),
                Line::Event(1),
                Line::Event(2)
            ]
        );
        assert_eq!(
            lines(2, 2),
            [Line::Heading("New"), Line::Event(0), Line::Event(1)]
        );
        assert_eq!(lines(0, 1), [Line::Heading("Earlier"), Line::Event(0)]);
    }

    // "Mark All Read" is in the footer only while something is new, and
    // pressing it leaves nothing new.
    #[test]
    fn mark_all_read_shows_only_while_something_is_new() {
        use crate::ui::headless::Headless;
        let mut h = Headless::new();
        h.bring_front();
        h.steps("inbox");
        let stops = h.round("tab", 40);
        assert!(
            !stops.iter().any(|s| s == "control:Mark All Read"),
            "{stops:?}"
        );
        h.steps("esc");
        h.window.update(|this, _, _| {
            let (at, wall) = (Instant::now(), SystemTime::now());
            this.attention.record(7, What::Finished, false, at, wall);
        });
        h.steps("inbox");
        h.tab_to("control:Mark All Read");
        h.press("enter");
        assert_eq!(h.read(|this, _, _| this.attention.unread()), 0);
    }

    // "3 new · 2 earlier" only with both sections; with one, its heading
    // says it, and an inbox with nothing to tally or mark has no footer.
    #[test]
    fn the_tally_shows_only_with_both_sections() {
        let t = crate::ui::theme::dark();
        assert!(tally(3, 5, &t).is_some());
        assert!(tally(0, 0, &t).is_none());
        assert!(tally(0, 4, &t).is_none());
        assert!(tally(4, 4, &t).is_none());
    }

    #[test]
    fn an_empty_inbox_reads_without_a_key() {
        assert_eq!(
            empty_line(),
            "Finishes, questions and exits from your tabs show up here"
        );
    }
}
