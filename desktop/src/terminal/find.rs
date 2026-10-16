// Find in the terminal: ctrl+shift+f opens a small bar in the pane's top
// right that searches the tab's scrollback and screen as you type. Like other
// terminals it searches up from the bottom, so enter and up go to the next
// older match, shift+enter and down to the next newer one.

use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Line, Point};
use gpui_kit::assets::IconNamed;
use gpui_kit::component::IconName;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::*;
use kennel::term::{FIND_LIMIT, Match};

use super::TerminalView;
use crate::ui::controls::{bare_input, icon, icon_button};
use crate::ui::theme::{self, MONO};

pub const FIND_CONTEXT: &str = "Find";

gpui_kit::actions!(terminal, [OpenFind, FindOlder, FindNewer, CloseFind]);

pub fn bind(cx: &mut App) {
    let find = Some(FIND_CONTEXT);
    cx.bind_keys([
        KeyBinding::new("ctrl-shift-f", OpenFind, Some(super::KEY_CONTEXT)),
        // Again while the bar has focus: selects the query to type over.
        KeyBinding::new("ctrl-shift-f", OpenFind, find),
        KeyBinding::new("enter", FindOlder, find),
        KeyBinding::new("up", FindOlder, find),
        KeyBinding::new("shift-enter", FindNewer, find),
        KeyBinding::new("down", FindNewer, find),
        KeyBinding::new("escape", CloseFind, find),
    ]);
}

pub struct FindBar {
    input: Entity<InputState>,
    matches: Vec<Match>,
    current: Option<usize>,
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
    pub(super) fn open_find(&mut self, _: &OpenFind, window: &mut Window, cx: &mut Context<Self>) {
        if self.find.is_none() {
            let input = cx.new(|cx| {
                let mut state = InputState::new(window, cx).placeholder("find");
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
                matches: Vec::new(),
                current: None,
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
        if let Some(find) = self.find.take() {
            self.last_query = find.input.read(cx).value().to_string();
        }
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn find_older(&mut self, _: &FindOlder, _: &mut Window, cx: &mut Context<Self>) {
        self.step_find(true, cx);
    }

    fn find_newer(&mut self, _: &FindNewer, _: &mut Window, cx: &mut Context<Self>) {
        self.step_find(false, cx);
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

    pub fn step_find(&mut self, older: bool, cx: &mut Context<Self>) {
        let Some(find) = &mut self.find else {
            return;
        };
        find.current = step(find.current, find.matches.len(), older);
        self.reveal_current();
        cx.notify();
    }

    // Searches again for the bar's query. When the query changed (`jump`),
    // the current match becomes the nearest one at or above the old one, or
    // above the bottom of the view, and is scrolled into view. New output
    // only moves the text, so then the current match keeps its place in the
    // list and the view stays put. The caller redraws.
    pub(super) fn refind(&mut self, jump: bool, cx: &App) {
        let Some(find) = &mut self.find else {
            return;
        };
        let query = find.input.read(cx).value().to_string();
        let anchor = match find.current.and_then(|i| find.matches.get(i)) {
            Some(found) => *found.start(),
            None => {
                let grid = self.screen.grid();
                let bottom = grid.screen_lines() as i32 - 1 - grid.display_offset() as i32;
                Point::new(Line(bottom), grid.last_column())
            }
        };
        find.matches = self.screen.find(&query);
        find.current = if jump {
            nearest(&find.matches, anchor)
        } else {
            find.current
                .map(|i| i.min(find.matches.len().saturating_sub(1)))
                .filter(|_| !find.matches.is_empty())
                .or_else(|| nearest(&find.matches, anchor))
        };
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
        }
    }

    pub(super) fn find_open(&self) -> bool {
        self.find.is_some()
    }

    pub(super) fn hits(&self) -> Vec<Hit> {
        let Some(find) = &self.find else {
            return Vec::new();
        };
        let (cols, rows) = self.screen.size();
        hits(
            &find.matches,
            find.current,
            self.screen.scrolled(),
            rows,
            cols,
        )
    }

    // Sits over the terminal's top right corner, where the scrollback badge
    // goes; the badge hides while the bar is open.
    pub(super) fn render_find(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let find = self.find.as_ref()?;
        let t = theme::tokens(cx).clone();
        let query = find.input.read(cx).value();
        let count = count(find.current, find.matches.len());
        let nothing = !query.is_empty() && find.matches.is_empty();
        let bar = div()
            .id("find")
            .key_context(FIND_CONTEXT)
            .absolute()
            .top(px(8.))
            .right(px(8.))
            .occlude()
            .flex()
            .items_center()
            .gap(px(6.))
            .w(px(320.))
            .h(px(36.))
            .pl(px(10.))
            .pr(px(6.))
            .bg(t.bg_elevated)
            .border_1()
            .border_color(t.border)
            .rounded(px(8.))
            .shadow(t.popover_shadow())
            .on_action(cx.listener(TerminalView::open_find))
            .on_action(cx.listener(TerminalView::close_find))
            .on_action(cx.listener(TerminalView::find_older))
            .on_action(cx.listener(TerminalView::find_newer))
            .child(icon(IconName::Search.path(), 14., t.text_muted))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(bare_input(&find.input, 13., 20.)),
            )
            .child(
                div()
                    .flex_none()
                    .font_family(MONO)
                    .text_size(px(12.))
                    .text_color(if nothing { t.danger } else { t.text_muted })
                    .child(count),
            )
            .child(
                icon_button("find-older", IconName::ChevronUp.path(), &t).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.step_find(true, cx);
                    },
                )),
            )
            .child(
                icon_button("find-newer", IconName::ChevronDown.path(), &t).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.step_find(false, cx);
                    },
                )),
            )
            .child(
                icon_button("find-close", IconName::Close.path(), &t).on_click(cx.listener(
                    |this, _, window, cx| {
                        this.close_find(&CloseFind, window, cx);
                    },
                )),
            );
        Some(bar.into_any_element())
    }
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

// "3/17", counted from the top; past FIND_LIMIT the total is a floor.
fn count(current: Option<usize>, len: usize) -> String {
    let total = if len >= FIND_LIMIT {
        format!("{FIND_LIMIT}+")
    } else {
        len.to_string()
    };
    match current {
        Some(i) => format!("{}/{total}", i + 1),
        None => format!("0/{total}"),
    }
}

// The cells of the matches on screen, row by row.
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
            hits.push(Hit {
                row: (line + offset) as u16,
                first,
                last: last.min(last_col),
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
    use super::{FIND_LIMIT, Hit, Line, Match, Point, count, hits, nearest, step};
    use alacritty_terminal::index::Column;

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
    fn count_reads_like_an_editor() {
        assert_eq!(count(Some(2), 17), "3/17");
        assert_eq!(count(None, 0), "0/0");
        assert_eq!(count(Some(0), FIND_LIMIT), format!("1/{FIND_LIMIT}+"));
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
}
