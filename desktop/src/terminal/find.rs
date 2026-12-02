// Find in the terminal: ctrl+shift+f opens a small bar in the pane's top
// right that searches the tab's scrollback and screen as you type. Like other
// terminals it searches up from the bottom, so enter and up go to the next
// older match, shift+enter and down to the next newer one. Two toggles in
// the field match case and read the query as a regex.

use std::cell::Cell;
use std::f32::consts::TAU;
use std::time::Instant;

use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Line, Point};
use alacritty_terminal::term::search::RegexSearch;
use gpui_kit::assets::IconNamed;
use gpui_kit::component::IconName;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use kennel::term::{BadPattern, FIND_LIMIT, FindMode, Found, Match, Screen, find_query_as};

use super::TerminalView;
use crate::keys;
use crate::ui::controls::{
    action_tooltip, bare_input, field_toggle, grouped, icon, icon_button, input_frame,
    popover_surface, tooltip_delay, tooltip_keyed,
};
use crate::ui::motion;
use crate::ui::style::px;
use crate::ui::style::{
    H_ICON_BUTTON, H_INPUT, ICON_SM, S2, S4, S8, S10, S12, Type, TypeExt, small_width,
};
use crate::ui::theme;

pub const FIND_CONTEXT: &str = "Find";

// The query field's width with its two toggles in it, and the most the
// counter can take of the row beside it, S8 after the field included: "Too
// long to search", the longest it says, in the caption. The field takes
// whatever the counter leaves (count_room), so the count sits S8 after the
// field with no gap before the step buttons. Together they give up width down to FIELD_MIN + COUNTER in
// a narrow pane (two side by side in a 1280 px window), so the bar never
// runs past the pane's left edge.
const FIELD: f32 = 264.;
const FIELD_MIN: f32 = 160.;
const COUNTER: f32 = 136.;

// The shake when enter finds nothing, in seconds: how long it lasts, how
// fast it dies down and one full swing, and how far it swings at most.
const SHAKE: f32 = 0.28;
const SHAKE_DECAY: f32 = 0.09;
const SHAKE_PERIOD: f32 = 0.093;
const SHAKE_PX: f32 = 4.;

gpui_kit::actions!(
    terminal,
    [
        OpenFind,
        FindOlder,
        FindNewer,
        CloseFind,
        ToggleFindCase,
        ToggleFindRegex
    ]
);

// The key that opens the bar, and selects its query again while it has
// focus, is in keys.rs, and so are the toggles'.
pub fn bind(cx: &mut App) {
    let find = Some(FIND_CONTEXT);
    cx.bind_keys([
        KeyBinding::new("enter", FindOlder, find),
        KeyBinding::new("up", FindOlder, find),
        KeyBinding::new("shift-enter", FindNewer, find),
        KeyBinding::new("down", FindNewer, find),
        KeyBinding::new("escape", CloseFind, find),
    ]);
}

pub struct FindBar {
    input: Entity<InputState>,
    // The query and mode the matches are for, compiled once while they stay
    // the same. `bad` when the query can't be searched for, which the
    // counter says instead of "No matches".
    query: String,
    mode: FindMode,
    regex: Option<RegexSearch>,
    bad: Option<BadPattern>,
    matches: Vec<Match>,
    current: Option<usize>,
    // Output or a resize came since the last search, which runs again at
    // the next paint: a burst of output costs one search per frame.
    stale: bool,
    // Lines output pushed up into the scrollback since the last search, so
    // the current match can be found again where it went. None when that
    // is not known, and then its place in the list is kept instead.
    moved: Option<usize>,
    // When enter last found nothing: the field shakes its head once.
    shake: Option<Instant>,
    // The counter's room while something is typed (count_room): it grows
    // to what the counter has said and gives none back until the query is
    // cleared, so a count that grows and shrinks with output never moves
    // the field's end, or the toggles in it, back and forth.
    count_room: Cell<f32>,
    _changes: Subscription,
}

// A visible match's cells on one row; a match that wraps has one per row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hit {
    pub row: u16,
    pub first: u16,
    pub last: u16,
    pub current: bool,
}

impl TerminalView {
    // Whether the find field has the keyboard, so keys typed into it are
    // its own and not the terminal's.
    pub(super) fn find_has_focus(&self, window: &Window, cx: &App) -> bool {
        self.find
            .as_ref()
            .is_some_and(|find| find.input.focus_handle(cx).is_focused(window))
    }

    pub(super) fn open_find(&mut self, _: &OpenFind, window: &mut Window, cx: &mut Context<Self>) {
        if self.find.is_none() {
            let input = cx.new(|cx| {
                let mut state = InputState::new(window, cx).placeholder("Find");
                state.set_value(self.last_query.clone(), window, cx);
                state
            });
            let changes = cx.subscribe(&input, |this, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    this.refind(true, cx);
                    cx.notify();
                }
            });
            self.find = Some(FindBar {
                input,
                query: String::new(),
                mode: self.find_mode,
                regex: None,
                bad: None,
                matches: Vec::new(),
                current: None,
                stale: false,
                moved: Some(0),
                shake: None,
                count_room: Cell::new(0.),
                _changes: changes,
            });
            self.refind(true, cx);
        }
        if let Some(find) = &self.find {
            find.input.update(cx, |input, cx| {
                input.focus(window, cx);
                input.select_all(window, cx);
            });
        }
        cx.notify();
    }

    fn close_find(&mut self, _: &CloseFind, window: &mut Window, cx: &mut Context<Self>) {
        self.drop_find(cx);
        window.focus(&self.focus, cx);
        cx.notify();
    }

    // Closes the bar at once, keeping its query for the next time it opens.
    pub(super) fn drop_find(&mut self, cx: &App) {
        if let Some(find) = self.find.take() {
            self.last_query = find.input.read(cx).value().to_string();
        }
    }

    // For the debug demo: closes the bar as esc would.
    #[cfg(debug_assertions)]
    pub fn demo_close_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_find(&CloseFind, window, cx);
    }

    fn find_older(&mut self, _: &FindOlder, window: &mut Window, cx: &mut Context<Self>) {
        self.step_or_shake(true, window, cx);
    }

    fn find_newer(&mut self, _: &FindNewer, window: &mut Window, cx: &mut Context<Self>) {
        self.step_or_shake(false, window, cx);
    }

    // A step by key. With a query that matches nothing there is nowhere to
    // go, and the field says so where you are looking: it shakes, once.
    // Enter pressed again mid-shake lets it finish rather than restart.
    pub fn step_or_shake(&mut self, older: bool, window: &Window, cx: &mut Context<Self>) {
        self.refresh_find(cx);
        let calm = motion::calm(window, cx);
        if let Some(find) = self.find.as_mut()
            && find.matches.is_empty()
            && !find.query.is_empty()
            && !calm
        {
            if find.shake.and_then(shake_since).is_none() {
                find.shake = Some(Instant::now());
                cx.notify();
            }
            return;
        }
        self.step_find(older, cx);
    }

    // For the debug demo: opens the bar with `query` already typed.
    #[cfg(debug_assertions)]
    pub fn demo_find(&mut self, query: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.open_find(&OpenFind, window, cx);
        if let Some(find) = &self.find {
            let query = query.to_string();
            find.input
                .update(cx, |input, cx| input.set_value(query, window, cx));
        }
        self.refind(true, cx);
        cx.notify();
    }

    // The picker's search inside found `query` in this tab: the bar opens
    // with the query typed and that match current, scrolled into view.
    // Output since may have pushed it up; see moved_since.
    pub fn open_at(
        &mut self,
        query: &str,
        found: &Found,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let at = moved_since(&self.screen, query, found);
        // Search inside found it as plain text, ignoring case, so the bar
        // reads it that way too and finds the same match.
        self.find_mode = FindMode::default();
        self.open_find(&OpenFind, window, cx);
        if let Some(find) = &self.find {
            let query = query.to_string();
            find.input.update(cx, |input, cx| {
                input.set_value(query, window, cx);
                input.select_all(window, cx);
            });
        }
        self.refind_from(Some(at), true, cx);
        cx.notify();
    }

    fn toggle_case(&mut self, _: &ToggleFindCase, _: &mut Window, cx: &mut Context<Self>) {
        self.flip_find_mode(|mode| mode.case = !mode.case, cx);
    }

    fn toggle_regex(&mut self, _: &ToggleFindRegex, _: &mut Window, cx: &mut Context<Self>) {
        self.flip_find_mode(|mode| mode.regex = !mode.regex, cx);
    }

    // A toggle searches again at once, from where the current match is,
    // and the tab keeps it for the next time the bar opens.
    pub fn flip_find_mode(&mut self, flip: impl FnOnce(&mut FindMode), cx: &mut Context<Self>) {
        if !self.find_open() {
            return;
        }
        flip(&mut self.find_mode);
        self.refind(true, cx);
        cx.notify();
    }

    pub fn step_find(&mut self, older: bool, cx: &mut Context<Self>) {
        self.refresh_find(cx);
        let Some(find) = self.find.as_mut() else {
            return;
        };
        find.current = step(find.current, find.matches.len(), older);
        self.reveal_current();
        cx.notify();
    }

    // Where the view and the scrollback stand, as (display offset, history
    // lines), to tell later how far output moved the text.
    pub(super) fn scroll_mark(&self) -> (usize, usize) {
        let grid = self.screen.grid();
        (grid.display_offset(), grid.history_size())
    }

    // Output came in since `before` and may have moved the matches.
    pub(super) fn find_after_output(&mut self, before: (usize, usize)) {
        let after = self.scroll_mark();
        if let Some(find) = &mut self.find {
            find.stale = true;
            let lines = pushed(before, after, self.screen.scrollback());
            find.moved = find.moved.zip(lines).map(|(a, b)| a + b);
        }
    }

    // Lines reflow to the new width, and nothing tells where a match went.
    pub(super) fn find_after_resize(&mut self) {
        if let Some(find) = &mut self.find {
            find.stale = true;
            find.moved = None;
        }
    }

    // Runs before the grid paints.
    pub(super) fn refresh_find(&mut self, cx: &App) {
        if self.find.as_ref().is_some_and(|f| f.stale) {
            self.refind(false, cx);
        }
    }

    // Searches again for the bar's query. The current match becomes the
    // nearest one at or above where the old one is now, or above the bottom
    // of the view when there was none. When the query changed (`jump`) it
    // is scrolled into view; after output the view stays put. The caller
    // redraws.
    pub(super) fn refind(&mut self, jump: bool, cx: &App) {
        self.refind_from(None, jump, cx);
    }

    // refind, with the current match the nearest one at or above `at` when
    // that is given.
    fn refind_from(&mut self, at: Option<Point>, jump: bool, cx: &App) {
        let mode = self.find_mode;
        let Some(find) = self.find.as_mut() else {
            return;
        };
        let query = find.input.read(cx).value();
        if find.query != query.as_ref() || find.mode != mode {
            find.query = query.to_string();
            find.mode = mode;
            (find.regex, find.bad) = match find_query_as(&find.query, mode) {
                Ok(regex) => (regex, None),
                Err(bad) => (None, Some(bad)),
            };
        }
        let current = find.current.and_then(|i| find.matches.get(i));
        let anchor = match (at, current, find.moved) {
            (Some(at), _, _) => Some(at),
            (None, Some(found), Some(moved)) => {
                let start = found.start();
                Some(Point::new(start.line - moved as i32, start.column))
            }
            (None, Some(_), None) => None,
            (None, None, _) => {
                let grid = self.screen.grid();
                let bottom = grid.screen_lines() as i32 - 1 - grid.display_offset() as i32;
                Some(Point::new(Line(bottom), grid.last_column()))
            }
        };
        find.matches = match &mut find.regex {
            Some(regex) => self.screen.find(regex),
            None => Vec::new(),
        };
        find.current = match anchor {
            Some(anchor) => nearest(&find.matches, anchor),
            None => find
                .current
                .map(|i| i.min(find.matches.len().saturating_sub(1)))
                .filter(|_| !find.matches.is_empty()),
        };
        find.stale = false;
        find.moved = Some(0);
        if jump {
            self.reveal_current();
        }
    }

    fn reveal_current(&mut self) {
        let line = self
            .find
            .as_ref()
            .and_then(|f| f.matches.get(f.current?))
            .map(|found| found.start().line);
        if let Some(line) = line {
            self.screen.reveal(line);
            self.caught_up();
        }
    }

    pub(super) fn find_open(&self) -> bool {
        self.find.is_some()
    }

    // The keyboard hints'
    // targets are tinted the same way while they are up.
    pub(super) fn hits(&self) -> Vec<Hit> {
        let Some(find) = self.find.as_ref() else {
            return self.hint_hits();
        };
        let (cols, rows) = self.screen.size();
        let mut found = hits(
            &find.matches,
            find.current,
            self.screen.scrolled(),
            rows,
            cols,
        );
        found.extend(self.hint_hits());
        found
    }

    // Floats 8 px under the header and 12 px in from the right, over where
    // the scrollback badge goes; the badge hides while the bar is open. Like
    // a menu, it is there in the frame the key lands and gone in the one it
    // closes.
    pub(super) fn render_find(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let find = self.find.as_ref()?;
        let t = theme::tokens(cx).clone();
        // Frames only while it shakes.
        let shake = find.shake.and_then(shake_since);
        if shake.is_some() {
            window.request_animation_frame();
        }
        let query = find.input.read(cx).value();
        let focused = find.input.focus_handle(cx).is_focused(window);
        let typed = !query.is_empty();
        let (count, danger) =
            counter_text(typed, find.bad, find.mode, find.current, find.matches.len());
        let count_color = if danger { t.danger_text } else { t.text_muted };
        let room = count_room(find.count_room.get(), typed, &count, find.matches.len());
        find.count_room.set(room);
        let mode = self.find_mode;
        let toggle = |id: &'static str, glyph, label: &'static str, key: &'static str, on| {
            field_toggle(id, glyph, label, on, &t)
                .tooltip(action_tooltip(label, key))
                .tooltip_show_delay(tooltip_delay())
        };
        let case = toggle("find-case", "Aa", "Match case", "find-case", mode.case)
            .on_click(cx.listener(|this, _, _, cx| this.flip_find_mode(|m| m.case = !m.case, cx)));
        let regex = toggle("find-regex", ".*", "Regex", "find-regex", mode.regex).on_click(
            cx.listener(|this, _, _, cx| this.flip_find_mode(|m| m.regex = !m.regex, cx)),
        );
        // With nothing to step through the arrows go quiet and do nothing.
        let can_step = !find.matches.is_empty();
        let step = |id: &'static str, path: &'static str, label: &'static str, key, older| {
            if !can_step {
                return div()
                    .id(id)
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size(px(H_ICON_BUTTON + 4.))
                    .child(icon(path, ICON_SM, t.text_disabled));
            }
            icon_button(id, path, label, &t)
                .tooltip(tooltip_keyed(label, keys::fixed(key)))
                .tooltip_show_delay(tooltip_delay())
                .on_click(cx.listener(move |this, _, _, cx| this.step_find(older, cx)))
        };
        let older = step(
            "find-older",
            "icons/arrow-up.svg",
            "Older match",
            "enter",
            true,
        );
        let newer = step(
            "find-newer",
            "icons/arrow-down.svg",
            "Newer match",
            "shift+enter",
            false,
        );
        let close = icon_button("find-close", IconName::Close.path(), "Close find", &t)
            .tooltip(tooltip_keyed("Close", keys::fixed("escape")))
            .tooltip_show_delay(tooltip_delay())
            .on_click(cx.listener(|this, _, window, cx| this.close_find(&CloseFind, window, cx)));
        let bar = popover_surface(&t)
            .id("find")
            .min_w_0()
            .key_context(FIND_CONTEXT)
            .occlude()
            .on_action(cx.listener(TerminalView::open_find))
            .on_action(cx.listener(TerminalView::close_find))
            .on_action(cx.listener(TerminalView::find_older))
            .on_action(cx.listener(TerminalView::find_newer))
            .on_action(cx.listener(TerminalView::toggle_case))
            .on_action(cx.listener(TerminalView::toggle_regex))
            .flex_row()
            .items_center()
            // 4 px from the outer edge to the field all round.
            .h(px(H_INPUT + 2. * S4))
            .p(px(S4))
            .child(
                // The field and its count in one row of fixed width: the
                // field takes all the count leaves, the count S8 after it.
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .w(px(FIELD + COUNTER))
                    .min_w(px(FIELD_MIN + COUNTER))
                    .flex_shrink(1.)
                    .child(
                        // A field like every other, with its edge and,
                        // focused, its one-pixel ring, which clears the
                        // bar's own edge 4 px away.
                        input_frame(&t, focused)
                            .relative()
                            .left(px(shake.unwrap_or(0.)))
                            .flex_1()
                            .min_w(px(FIELD_MIN))
                            .h(px(H_INPUT))
                            .pl(px(S10))
                            .pr(px(S2))
                            .child(icon(IconName::Search.path(), ICON_SM, t.text_muted))
                            .child(div().flex_1().min_w_0().child(bare_input(
                                &find.input,
                                "Find",
                                Type::Body,
                                Type::Body.metrics().1,
                            )))
                            .child(
                                div()
                                    .flex()
                                    .flex_none()
                                    .gap(px(S2))
                                    .child(case)
                                    .child(regex),
                            ),
                    )
                    // Set against the step buttons, which it counts for.
                    .child(
                        div()
                            .flex_none()
                            .w(px(room + COUNTER_PAD))
                            .when(room > 0., |el| el.ml(px(S8)))
                            .pr(px(COUNTER_PAD))
                            .whitespace_nowrap()
                            .text_right()
                            .typ(Type::Caption)
                            .text_color(count_color)
                            .child(count),
                    ),
            )
            .child(older)
            .child(newer)
            .child(close);
        // Held between the pane's two side margins and set against the
        // right one, so a narrow pane squeezes the field instead of letting
        // the bar spill out on the left.
        let place = div()
            .absolute()
            .top(px(S8))
            .left(px(S12))
            .right(px(S12))
            .flex()
            .flex_row()
            .justify_end()
            .child(bar);
        Some(place.into_any_element())
    }
}

// Where the shaking field is drawn `t` seconds in, in px from its place:
// three quick half swings that die away, then None once it is still.
fn shake_offset(t: f32) -> Option<f32> {
    if !(0. ..SHAKE).contains(&t) {
        return None;
    }
    Some(SHAKE_PX * (-t / SHAKE_DECAY).exp() * (TAU * t / SHAKE_PERIOD).sin())
}

// The same for a shake that started at `at`, played slower under
// KENNEL_SLOW.
fn shake_since(at: Instant) -> Option<f32> {
    shake_offset(at.elapsed().as_secs_f32() / motion::slowed().unwrap_or(1.))
}

// The last match that starts at or before `anchor`, or the first one when
// they all come after it.
fn nearest(matches: &[Match], anchor: Point) -> Option<usize> {
    if matches.is_empty() {
        return None;
    }
    Some(
        matches
            .iter()
            .rposition(|found| *found.start() <= anchor)
            .unwrap_or(0),
    )
}

// How many lines output pushed up into the scrollback between two
// scroll_marks. While the view is scrolled up alacritty raises its offset by
// that much to hold it still, up to the scrollback's size. At the bottom the
// scrollback grows by it until it is full, and after that nothing tells.
// `most` is the lines the scrollback keeps (the settings choose it).
fn pushed(before: (usize, usize), after: (usize, usize), most: usize) -> Option<usize> {
    let ((offset, history), (new_offset, new_history)) = (before, after);
    if offset > 0 && offset < most {
        new_offset.checked_sub(offset)
    } else if offset == 0 && history < most {
        new_history.checked_sub(history)
    } else {
        None
    }
}

// Where the match `found` is now. Output only ever moves it up, by what
// pushed tells while the scrollback has room. Once the scrollback is full
// nothing tells how far, so the newest match at or above that point whose
// line reads as it did is the one; with none left it stays where it was.
fn moved_since(screen: &Screen, query: &str, found: &Found) -> Point {
    let grid = screen.grid();
    let now = (grid.display_offset(), grid.history_size());
    let at = match pushed(found.mark, now, screen.scrollback()) {
        Some(lines) => Point::new(found.at.line - lines as i32, found.at.column),
        None => found.at,
    };
    let Ok(Some(mut regex)) = find_query_as(query, FindMode::default()) else {
        return at;
    };
    screen
        .find(&mut regex)
        .iter()
        .rev()
        .map(|found| *found.start())
        .filter(|start| *start <= at)
        .find(|start| screen.line_at(start.line) == found.line)
        .unwrap_or(at)
}

// One match older (up) or newer (down), wrapping at either end.
fn step(current: Option<usize>, len: usize, older: bool) -> Option<usize> {
    if len == 0 {
        return None;
    }
    Some(match (current, older) {
        (Some(0) | None, true) => len - 1,
        (Some(i), true) => i - 1,
        (Some(i), false) if i + 1 < len => i + 1,
        (_, false) => 0,
    })
}

// The counter's padding from its text to the step buttons, whose icons sit
// 7 px inside their own edge.
const COUNTER_PAD: f32 = S4;

// What the counter says, and whether it says it in red: why the query
// can't be searched for, that it found nothing, nothing before anything is
// typed, or which match is current. A regex half typed is not a mistake
// yet, so it is said quietly, not in red.
fn counter_text(
    typed: bool,
    bad: Option<BadPattern>,
    mode: FindMode,
    current: Option<usize>,
    len: usize,
) -> (String, bool) {
    match bad {
        _ if !typed => (String::new(), false),
        Some(bad) => (bad_label(bad, mode).to_string(), false),
        None if len == 0 => ("No matches".to_string(), true),
        None => (count(current, len), false),
    }
}

// The counter's room: none with nothing typed, so the field runs up to the
// step buttons. Typed, room for what it says now and for the widest count
// of this many matches ("17 of 17", in digits of one width), and never less
// than it had (`held`), so the field only moves when a count gains a digit
// or the counter has something longer to say.
fn count_room(held: f32, typed: bool, says: &str, len: usize) -> f32 {
    if !typed {
        return 0.;
    }
    let widest = count(Some(0), len.max(1));
    held.max(small_width(says)).max(small_width(&widest)).ceil()
}

// "3 of 17", counted from the newest match, where find starts, so enter
// counts up as it goes back. Past FIND_LIMIT the oldest matches are not
// found and the total is a floor, "1,000+"; counted from the newest, the
// place of every match found is still true.
fn count(current: Option<usize>, len: usize) -> String {
    let total = if len >= FIND_LIMIT {
        format!("{}+", grouped(FIND_LIMIT))
    } else {
        grouped(len)
    };
    match current {
        Some(i) if i < len => format!("{} of {total}", grouped(len - i)),
        _ => total,
    }
}

// What the counter says when the query can't be searched for. Plain text is
// never invalid, and is too much only when very long.
fn bad_label(bad: BadPattern, mode: FindMode) -> &'static str {
    match bad {
        BadPattern::Invalid => "Invalid regex",
        BadPattern::TooComplex if mode.regex => "Regex too complex",
        BadPattern::TooComplex => "Too long to search",
    }
}

// The cells of the matches on screen, row by row. Matches found on a wider
// grid are clipped to this one, so painting never runs past the last column.
fn hits(
    matches: &[Match],
    current: Option<usize>,
    offset: usize,
    rows: u16,
    cols: u16,
) -> Vec<Hit> {
    let offset = offset as i32;
    let (top, bottom) = (-offset, i32::from(rows) - 1 - offset);
    let last_col = cols.saturating_sub(1);
    let mut hits = Vec::new();
    for (i, found) in matches.iter().enumerate() {
        let (start, end) = (found.start(), found.end());
        if end.line.0 < top || start.line.0 > bottom {
            continue;
        }
        for line in start.line.0.max(top)..=end.line.0.min(bottom) {
            let first = if line == start.line.0 {
                start.column.0 as u16
            } else {
                0
            };
            let last = if line == end.line.0 {
                end.column.0 as u16
            } else {
                last_col
            };
            let last = last.min(last_col);
            if first > last {
                continue;
            }
            hits.push(Hit {
                row: (line + offset) as u16,
                first,
                last,
                current: current == Some(i),
            });
        }
    }
    hits
}

#[cfg(test)]
mod tests {
    // Not super::*: gpui_kit's glob brings in a `test` macro that shadows
    // the built-in one.
    use super::{
        FIND_LIMIT, Hit, Line, Match, Point, SHAKE, SHAKE_PX, bad_label, count, hits, moved_since,
        nearest, pushed, shake_offset, step,
    };
    use crate::ui::style::{S8, small_width};
    use alacritty_terminal::index::Column;
    use kennel::term::{
        BadPattern, Colors, FindMode, Rgb, SCROLLBACK, Screen, find_query_as, search_query,
    };

    // Prints a dev server's errors after `before` lines of requests, picks
    // the oldest error as search inside would, prints four more requests,
    // and gives the picked match and where find's current match starts.
    fn pick_then_print(before: usize) -> (Point, Point) {
        let black = Rgb { r: 0, g: 0, b: 0 };
        let colors = Colors {
            fg: black,
            bg: black,
        };
        let mut screen = Screen::new(40, 5);
        for _ in 0..before {
            screen.feed(b"GET / 200\r\n", &colors);
        }
        for line in [
            "error: EADDRINUSE",
            "ok",
            "error: second",
            "ok",
            "error: third",
            "ok",
        ] {
            screen.feed(format!("{line}\r\n").as_bytes(), &colors);
        }
        let mut query = search_query("error").unwrap();
        let picked = screen.find_first(&mut query, 9).pop().unwrap();
        assert_eq!(picked.hit.snippet, "error: EADDRINUSE");
        for _ in 0..4 {
            screen.feed(b"GET / 200\r\n", &colors);
        }
        let matches = screen.find(
            &mut find_query_as("error", FindMode::default())
                .unwrap()
                .unwrap(),
        );
        let current = nearest(&matches, moved_since(&screen, "error", &picked)).unwrap();
        assert_eq!(
            screen.line_at(matches[current].start().line),
            "error: EADDRINUSE"
        );
        (picked.at, *matches[current].start())
    }

    #[test]
    fn a_line_picked_in_search_inside_stays_the_one_found_after_more_output() {
        let (picked, current) = pick_then_print(0);
        assert_eq!(current.line, picked.line - 4);
    }

    #[test]
    fn a_line_picked_in_a_full_scrollback_stays_the_one_found_after_more_output() {
        let (picked, current) = pick_then_print(SCROLLBACK + 10);
        assert_eq!(current.line, picked.line - 4);
    }

    fn at(line: i32, col: usize) -> Point {
        Point::new(Line(line), Column(col))
    }

    fn found(a: (i32, usize), b: (i32, usize)) -> Match {
        at(a.0, a.1)..=at(b.0, b.1)
    }

    #[test]
    fn starts_from_the_nearest_match_above() {
        let matches = [
            found((-9, 0), (-9, 2)),
            found((-3, 4), (-3, 6)),
            found((2, 0), (2, 2)),
        ];
        assert_eq!(nearest(&matches, at(1, 79)), Some(1));
        assert_eq!(nearest(&matches, at(2, 0)), Some(2));
        assert_eq!(nearest(&matches, at(-20, 0)), Some(0));
        assert_eq!(nearest(&[], at(0, 0)), None);
    }

    #[test]
    fn output_moves_are_known_until_the_scrollback_fills() {
        let most = SCROLLBACK;
        // Scrolled up: the offset rose to hold the view still.
        assert_eq!(pushed((5, 900), (8, 903), most), Some(3));
        assert_eq!(pushed((5, most), (8, most), most), Some(3));
        // At the bottom: the scrollback grew.
        assert_eq!(pushed((0, 10), (0, 14), most), Some(4));
        assert_eq!(pushed((0, 10), (0, 10), most), Some(0));
        // A full scrollback at the bottom, or a view at its very top.
        assert_eq!(pushed((0, most), (0, most), most), None);
        assert_eq!(pushed((most, most), (most, most), most), None);
        // The scrollback was cleared.
        assert_eq!(pushed((5, 900), (0, 0), most), None);
        // A shorter scrollback from the settings is full sooner.
        assert_eq!(pushed((0, 500), (0, 500), 500), None);
        assert_eq!(pushed((0, 500), (0, 504), 10_000), Some(4));
    }

    #[test]
    fn a_shake_swings_both_ways_and_dies_down() {
        assert_eq!(shake_offset(0.), Some(0.));
        let swings: Vec<f32> = (0..28)
            .filter_map(|ms| shake_offset(ms as f32 / 100.))
            .collect();
        assert!(swings.iter().all(|x| x.abs() < SHAKE_PX));
        assert!(swings.iter().any(|x| *x > 2.) && swings.iter().any(|x| *x < -1.));
        // Nearly still by the end, and gone after it.
        assert!(shake_offset(SHAKE - 0.001).unwrap().abs() < 0.2);
        assert_eq!(shake_offset(SHAKE), None);
        assert_eq!(shake_offset(-0.1), None);
    }

    #[test]
    fn steps_wrap_at_both_ends() {
        assert_eq!(step(Some(2), 3, true), Some(1));
        assert_eq!(step(Some(0), 3, true), Some(2));
        assert_eq!(step(Some(2), 3, false), Some(0));
        assert_eq!(step(Some(1), 3, false), Some(2));
        assert_eq!(step(None, 3, true), Some(2));
        assert_eq!(step(None, 3, false), Some(0));
        assert_eq!(step(Some(0), 0, true), None);
    }

    #[test]
    fn a_regex_the_engine_refuses_is_not_called_invalid() {
        let regex = FindMode {
            case: false,
            regex: true,
        };
        let label = |q| match find_query_as(q, regex) {
            Err(bad) => bad_label(bad, regex),
            Ok(_) => "",
        };
        assert_eq!(label(r"\bERROR\b"), "");
        assert_eq!(label(r"\w{50}"), "Regex too complex");
        assert_eq!(label("(unclosed"), "Invalid regex");
    }

    #[test]
    fn count_goes_up_from_the_newest_match() {
        // Matches run top to bottom, so the last one is the newest.
        assert_eq!(count(Some(16), 17), "1 of 17");
        assert_eq!(count(Some(14), 17), "3 of 17");
        assert_eq!(count(Some(0), 17), "17 of 17");
        assert_eq!(count(None, 4), "4");
        assert_eq!(count(Some(0), 999), "999 of 999");
    }

    #[test]
    fn the_bar_fits_the_narrowest_pane() {
        use crate::ui::style::{H_ICON_BUTTON, MIN_PANE, S4, S12};
        // The field squeezed to its least, the counter, three step and
        // close buttons and the bar's padding, inside both side margins.
        let least = super::FIELD_MIN + super::COUNTER + 3. * (H_ICON_BUTTON + 4.) + 2. * S4;
        assert!(least + 2. * S12 <= MIN_PANE, "{least}");
        // At full width it still fits the pane two sit in at 1280 px.
        let full = least - super::FIELD_MIN + super::FIELD;
        assert!(full + 2. * S12 <= 1280. / 2., "{full}");
    }

    #[test]
    fn the_count_sits_after_the_field_and_its_room_only_grows() {
        use super::{COUNTER, COUNTER_PAD, count_room, counter_text};
        // With nothing typed the counter is empty and takes no room, so the
        // field reaches the step buttons.
        let mode = FindMode::default();
        assert_eq!(
            counter_text(false, None, mode, None, 0),
            (String::new(), false)
        );
        let bad = Some(BadPattern::Invalid);
        assert_eq!(
            counter_text(false, bad, mode, None, 0),
            (String::new(), false)
        );
        assert_eq!(count_room(80., false, "", 0), 0.);
        // Typed, the room holds the widest count of that many matches, so
        // stepping through them never moves the field.
        let room = count_room(0., true, "1 of 17", 17);
        assert!(room >= small_width("17 of 17"));
        for i in 0..17 {
            let (text, _) = counter_text(true, None, mode, Some(i), 17);
            assert_eq!(count_room(room, true, &text, 17), room, "{text}");
        }
        // It grows for something longer and gives nothing back while the
        // query stays.
        let longer = count_room(room, true, "No matches", 0);
        assert!(longer >= small_width("No matches"));
        assert_eq!(count_room(longer, true, "1 of 2", 2), longer);
        // Everything it can say fits beside the field at its full width,
        // S8 after it, so the field never gets narrower than FIELD.
        let fits =
            |text: &str, len: usize| S8 + count_room(0., true, text, len) + COUNTER_PAD <= COUNTER;
        for len in [1, 9, 10, 99, 100, 999, FIND_LIMIT] {
            for i in 0..len {
                let (text, danger) = counter_text(true, None, mode, Some(i), len);
                assert!(!danger);
                assert!(fits(&text, len), "{text}");
            }
            assert!(fits(&counter_text(true, None, mode, None, len).0, len));
        }
        assert_eq!(
            counter_text(true, None, mode, None, 0),
            ("No matches".to_string(), true)
        );
        assert!(fits("No matches", 0));
        for regex in [false, true] {
            let mode = FindMode { case: false, regex };
            for bad in [BadPattern::Invalid, BadPattern::TooComplex] {
                let (text, danger) = counter_text(true, Some(bad), mode, Some(0), 4);
                assert_eq!(text, bad_label(bad, mode));
                assert!(!danger);
                assert!(fits(&text, 4), "{text}");
            }
        }
    }

    #[test]
    fn a_full_count_says_it_stopped() {
        assert_eq!(FIND_LIMIT, 1_000);
        assert_eq!(count(Some(FIND_LIMIT - 1), FIND_LIMIT), "1 of 1,000+");
        assert_eq!(count(Some(0), FIND_LIMIT), "1,000 of 1,000+");
    }

    #[test]
    fn hits_cover_only_the_visible_rows() {
        let matches = [
            found((-12, 0), (-12, 3)),
            // Wraps from the last column onto the next row.
            found((-6, 8), (-5, 1)),
            found((0, 2), (0, 4)),
        ];
        // Scrolled up 6 on a 10 by 5 screen: lines -6 to -2 show.
        let scrolled = hits(&matches, Some(1), 6, 5, 10);
        assert_eq!(
            scrolled,
            [
                Hit {
                    row: 0,
                    first: 8,
                    last: 9,
                    current: true
                },
                Hit {
                    row: 1,
                    first: 0,
                    last: 1,
                    current: true
                },
            ]
        );
        let live = hits(&matches, None, 0, 5, 10);
        assert_eq!(
            live,
            [Hit {
                row: 0,
                first: 2,
                last: 4,
                current: false
            }]
        );
    }

    #[test]
    fn hits_from_a_wider_grid_stay_inside_this_one() {
        let matches = [found((0, 12), (0, 14)), found((1, 8), (2, 3))];
        assert_eq!(
            hits(&matches, None, 0, 5, 10),
            [
                Hit {
                    row: 1,
                    first: 8,
                    last: 9,
                    current: false
                },
                Hit {
                    row: 2,
                    first: 0,
                    last: 3,
                    current: false
                },
            ]
        );
    }
}
