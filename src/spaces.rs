//! Workspaces and split view. A workspace is a named set of folders, tabs
//! and a layout of up to four panes, each showing one tab. The UI says
//! "workspace"; the code says `Space`, since `Workspace` is the window's
//! view in the desktop app.
//!
//! A layout is one to three columns side by side, each holding one pane or
//! two stacked, four panes at most. Panes are numbered in reading order,
//! column by column, top to bottom. It is one fixed level, never a tree.
//!
//! Where each tab is: a tab names its workspace (none for the first) and,
//! when it is on screen, its pane. The tab you are on, `active`, is always
//! in the current workspace's focused pane and never names it, so a file
//! with one workspace and one pane says nothing new at all. Every other tab
//! on screen names its pane, in the current workspace and in the others,
//! and every pane of a workspace with tabs holds exactly one of them.

use std::collections::{BTreeMap, HashSet};

use serde::{Deserialize, Deserializer, Serialize};

use crate::folders::{self, Folder};
use crate::state::{State, TabSpec};

pub const MAX_PANES: usize = 4;
pub const MAX_COLUMNS: usize = 3;
// The name the tabs from before workspaces land under.
pub const MAIN: &str = "Main";
// What a workspace with no name of its own is called.
const UNNAMED: &str = "Workspace";
// A split column's top pane takes between a tenth and nine tenths of its
// height; anything else is a hand edit, and becomes half.
const SPLIT_MIN: f32 = 0.1;
const SPLIT_MAX: f32 = 0.9;
// The strip at the pane area's far left and right that adds a column at
// that end, in the same units as the rectangles given.
pub const STRIP: f32 = 24.0;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Space {
    pub id: String,
    pub name: String,
    // Left to right; none is one pane.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub columns: Vec<Column>,
    // The pane that had the keys when you left it.
    #[serde(skip_serializing_if = "is_zero")]
    pub focus: u8,
    // Variables every tab in the workspace starts with, as typed, under its
    // folders' own: CLAUDE_CONFIG_DIR or CODEX_HOME here puts the whole
    // workspace on another account (folders::env_at).
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub env: BTreeMap<String, String>,
    // What that account goes by (folders::AccountLabels). None goes by the
    // workspace's name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Column {
    // Its share of the pane area's width.
    pub width: f32,
    // Two panes stacked: the top one takes this share of the height.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub split: Option<f32>,
}

fn is_zero(n: &u8) -> bool {
    *n == 0
}

fn named(name: &str) -> String {
    let name = name.trim();
    if name.is_empty() { UNNAMED } else { name }.to_string()
}

impl Space {
    pub fn new(name: &str) -> Space {
        Space {
            id: uuid::Uuid::new_v4().to_string(),
            name: named(name),
            columns: Vec::new(),
            focus: 0,
            env: BTreeMap::new(),
            account: None,
        }
    }

    pub fn main() -> Space {
        Space::new(MAIN)
    }

    pub fn places(&self) -> usize {
        places(&self.columns)
    }

    // An empty name keeps the old one: a workspace always has a name.
    // What doesn't draw is left out of a pasted name, as from a title.
    pub fn rename(&mut self, text: &str) {
        let text = crate::text::shown_title(text);
        let text = text.trim();
        if !text.is_empty() {
            self.name = text.to_string();
        }
    }
}

// The list a file without workspaces stands for, written as nothing.
pub fn only_main(spaces: &[Space]) -> bool {
    match spaces {
        [] => true,
        [main] => {
            main.name == MAIN
                && main.columns.is_empty()
                && main.focus == 0
                && main.env.is_empty()
                && main.account.is_none()
        }
        _ => false,
    }
}

// A hand-edited list never costs the file: anything that isn't a list is
// none, a workspace without an id is left out, a missing name is
// "Workspace", and odd numbers are tidied later (see tidy).
pub fn lenient_list<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<Space>, D::Error> {
    let value = Option::<serde_json::Value>::deserialize(deserializer)?;
    let Some(serde_json::Value::Array(items)) = value else {
        return Ok(Vec::new());
    };
    Ok(items.iter().filter_map(lenient_space).collect())
}

fn lenient_space(value: &serde_json::Value) -> Option<Space> {
    let id = value.get("id")?.as_str().filter(|id| !id.is_empty())?;
    let name = value.get("name").and_then(|n| n.as_str()).unwrap_or("");
    let columns = match value.get("columns") {
        Some(serde_json::Value::Array(columns)) => columns
            .iter()
            .map(|c| Column {
                width: c.get("width").and_then(|w| w.as_f64()).unwrap_or(0.0) as f32,
                split: c.get("split").and_then(|s| s.as_f64()).map(|s| s as f32),
            })
            .collect(),
        _ => Vec::new(),
    };
    let focus = value.get("focus").and_then(|f| f.as_u64()).unwrap_or(0);
    // An `env` that isn't an object is none, and a value that isn't a
    // string is left out, as for anything else hand-edited here.
    let env = match value.get("env") {
        Some(serde_json::Value::Object(env)) => env
            .iter()
            .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string())))
            .collect(),
        _ => BTreeMap::new(),
    };
    let account = (value.get("account").and_then(|a| a.as_str()))
        .map(str::trim)
        .filter(|a| !a.is_empty())
        .map(String::from);
    Some(Space {
        id: id.to_string(),
        name: named(name),
        columns,
        focus: focus.min(MAX_PANES as u64) as u8,
        env,
        account,
    })
}

// A workspace's id or none; anything else in the file is none.
pub fn lenient_id<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<String>, D::Error> {
    let value = Option::<serde_json::Value>::deserialize(deserializer)?;
    Ok(value
        .as_ref()
        .and_then(|v| v.as_str())
        .filter(|id| !id.is_empty())
        .map(String::from))
}

// A pane from 0 to 3, or none for anything else.
pub fn lenient_pane<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<u8>, D::Error> {
    let value = Option::<serde_json::Value>::deserialize(deserializer)?;
    Ok(value
        .and_then(|v| v.as_u64())
        .filter(|&p| p < MAX_PANES as u64)
        .map(|p| p as u8))
}

// ---- The layout ----------------------------------------------------------

pub fn places(columns: &[Column]) -> usize {
    if columns.is_empty() {
        return 1;
    }
    columns
        .iter()
        .map(|c| 1 + usize::from(c.split.is_some()))
        .sum()
}

// The column and row (0 on top) of a place.
pub fn cell(columns: &[Column], place: usize) -> Option<(usize, usize)> {
    let full = full(columns);
    let mut at = 0;
    for (c, column) in full.iter().enumerate() {
        let rows = 1 + usize::from(column.split.is_some());
        if place < at + rows {
            return Some((c, place - at));
        }
        at += rows;
    }
    None
}

// The first place of a column.
fn first_place(columns: &[Column], column: usize) -> usize {
    columns[..column]
        .iter()
        .map(|c| 1 + usize::from(c.split.is_some()))
        .sum()
}

// One pane written out as the single column it is.
fn full(columns: &[Column]) -> Vec<Column> {
    if columns.is_empty() {
        vec![Column {
            width: 1.0,
            split: None,
        }]
    } else {
        columns.to_vec()
    }
}

// The other way: a single column of one pane is no columns at all.
fn compact(columns: &mut Vec<Column>) {
    if let [only] = columns.as_slice()
        && only.split.is_none()
    {
        columns.clear();
    }
    if let [only] = columns.as_mut_slice() {
        only.width = 1.0;
    }
}

fn even(columns: &mut [Column]) {
    let share = 1.0 / columns.len().max(1) as f32;
    for column in columns {
        column.width = share;
    }
}

// What a hand edit can get wrong in a layout's shape: too many columns or
// places, widths that don't add up, splits out of range.
fn tidy_columns(columns: &mut Vec<Column>) {
    columns.truncate(MAX_COLUMNS);
    let mut room = MAX_PANES;
    let mut kept = Vec::new();
    for mut column in columns.drain(..) {
        if room == 0 {
            break;
        }
        if room == 1 {
            column.split = None;
        }
        if let Some(split) = column.split
            && !(SPLIT_MIN..=SPLIT_MAX).contains(&split)
        {
            column.split = Some(0.5);
        }
        room -= 1 + usize::from(column.split.is_some());
        kept.push(column);
    }
    let sum: f32 = kept.iter().map(|c| c.width).sum();
    let odd = kept.iter().any(|c| !c.width.is_finite() || c.width <= 0.0);
    if odd || (sum - 1.0).abs() > 0.001 {
        even(&mut kept);
    }
    *columns = kept;
    compact(columns);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
    Up,
    Down,
}

// A layout with what each place shows, in reading order.
#[derive(Clone, Debug, PartialEq)]
pub struct Layout<T> {
    pub columns: Vec<Column>,
    pub shown: Vec<T>,
}

impl<T: Clone + PartialEq> Layout<T> {
    pub fn one(tab: T) -> Layout<T> {
        Layout {
            columns: Vec::new(),
            shown: vec![tab],
        }
    }

    pub fn places(&self) -> usize {
        places(&self.columns)
    }

    // Two to four tabs at once: side by side, or a 2 by 2 grid for four.
    pub fn side_by_side(tabs: Vec<T>) -> Option<Layout<T>> {
        let n = tabs.len();
        let column = |split| Column { width: 0.0, split };
        let mut columns = match n {
            1 => Vec::new(),
            2 | 3 => vec![column(None); n],
            4 => vec![column(Some(0.5)); 2],
            _ => return None,
        };
        even(&mut columns);
        Some(Layout {
            columns,
            shown: tabs,
        })
    }

    // A new pane beside the one at `at`, showing `tab`: a new column beside
    // its column, or its column split in two. None when that would break a
    // limit. Returns the new pane's place.
    pub fn split(&mut self, at: usize, side: Side, tab: T) -> Option<usize> {
        let (c, row) = cell(&self.columns, at)?;
        if self.places() >= MAX_PANES {
            return None;
        }
        let mut columns = full(&self.columns);
        let place = match side {
            Side::Left | Side::Right => {
                if columns.len() >= MAX_COLUMNS {
                    return None;
                }
                let width = columns[c].width / 2.0;
                columns[c].width = width;
                let new = if side == Side::Left { c } else { c + 1 };
                columns.insert(new, Column { width, split: None });
                first_place(&columns, new)
            }
            Side::Up | Side::Down => {
                if columns[c].split.is_some() {
                    return None;
                }
                columns[c].split = Some(0.5);
                let top = at - row;
                if side == Side::Up { top } else { top + 1 }
            }
        };
        self.shown.insert(place, tab);
        self.columns = columns;
        compact(&mut self.columns);
        Some(place)
    }

    // A new column at the far left or right, holding `tab`.
    pub fn add_end(&mut self, right: bool, tab: T) -> Option<usize> {
        let mut columns = full(&self.columns);
        if columns.len() >= MAX_COLUMNS || self.places() >= MAX_PANES {
            return None;
        }
        let n = columns.len() as f32;
        for column in &mut columns {
            column.width *= n / (n + 1.0);
        }
        let column = Column {
            width: 1.0 / (n + 1.0),
            split: None,
        };
        let place = if right {
            columns.push(column);
            self.shown.len()
        } else {
            columns.insert(0, column);
            0
        };
        self.shown.insert(place, tab);
        self.columns = columns;
        Some(place)
    }

    // Takes the pane at `at` away and closes the layout up around it: the
    // other pane of its column takes the column, or the columns either side
    // share its width. Returns the place of the pane that took its room;
    // none for the last pane, which never goes.
    pub fn close(&mut self, at: usize) -> Option<usize> {
        let (c, row) = cell(&self.columns, at)?;
        if self.places() <= 1 {
            return None;
        }
        let mut columns = full(&self.columns);
        self.shown.remove(at);
        let took = if columns[c].split.is_some() {
            columns[c].split = None;
            at - row
        } else {
            let width = columns.remove(c).width;
            let left = c.checked_sub(1);
            let right = Some(c).filter(|&r| r < columns.len());
            match (left, right) {
                (Some(l), Some(r)) => {
                    columns[l].width += width / 2.0;
                    columns[r].width += width / 2.0;
                }
                (Some(only), None) | (None, Some(only)) => columns[only].width += width,
                (None, None) => {}
            }
            first_place(&columns, left.unwrap_or(0))
        };
        self.columns = columns;
        compact(&mut self.columns);
        Some(took)
    }
}

// ---- Where a drop lands --------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn contains(&self, (x, y): (f32, f32)) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }
}

// One rectangle per place, in reading order, filling `area`.
pub fn rects(columns: &[Column], area: Rect) -> Vec<Rect> {
    let mut out = Vec::new();
    let mut x = area.x;
    for column in full(columns) {
        let w = column.width * area.w;
        match column.split {
            Some(split) => {
                let top = split * area.h;
                out.push(Rect {
                    x,
                    y: area.y,
                    w,
                    h: top,
                });
                out.push(Rect {
                    x,
                    y: area.y + top,
                    w,
                    h: area.h - top,
                });
            }
            None => out.push(Rect {
                x,
                y: area.y,
                w,
                h: area.h,
            }),
        }
        x += w;
    }
    out
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Zone {
    // Shows the tab in that pane, or swaps two panes.
    Middle(usize),
    // A new pane on that side of the pane.
    Edge(usize, Side),
    // A new column at the pane area's far left or right.
    End { right: bool },
}

// The zone under the pointer, and the pane under it. The edge zones are the
// outer third of a pane on each side, the left and right ones taking the
// corners, and the strips at the pane area's far edges come first.
// `drawn` is each place on screen and where (fitted), so a drop aims at
// the panes you see when the window is too small for them all.
pub fn zone_at(drawn: &[(usize, Rect)], area: Rect, point: (f32, f32)) -> Option<(usize, Zone)> {
    if !area.contains(point) {
        return None;
    }
    let &(pane, r) = drawn.iter().find(|(_, r)| r.contains(point))?;
    let (x, y) = point;
    if x < area.x + STRIP {
        return Some((pane, Zone::End { right: false }));
    }
    if x >= area.x + area.w - STRIP {
        return Some((pane, Zone::End { right: true }));
    }
    let fx = (x - r.x) / r.w;
    let fy = (y - r.y) / r.h;
    let zone = if fx < 1.0 / 3.0 {
        Zone::Edge(pane, Side::Left)
    } else if fx > 2.0 / 3.0 {
        Zone::Edge(pane, Side::Right)
    } else if fy < 1.0 / 3.0 {
        Zone::Edge(pane, Side::Up)
    } else if fy > 2.0 / 3.0 {
        Zone::Edge(pane, Side::Down)
    } else {
        Zone::Middle(pane)
    };
    Some((pane, zone))
}

// The layout after dropping `dragged` at `point`, or none when the drop
// would change nothing. A tab already in a pane moves with its pane; one
// off screen comes in. A zone that would break a limit (a fourth column, a
// fifth pane, a third pane in a column) is the middle of the pane under the
// pointer instead. The preview and the drop both ask this, so they never
// disagree.
pub fn drop_at<T: Clone + PartialEq>(
    layout: &Layout<T>,
    area: Rect,
    point: (f32, f32),
    dragged: &T,
) -> Option<Layout<T>> {
    let drawn: Vec<(usize, Rect)> = rects(&layout.columns, area)
        .into_iter()
        .enumerate()
        .collect();
    drop_in(layout, &drawn, area, point, dragged)
}

// drop_at for a pane area that shows `drawn` (fitted), not every pane.
pub fn drop_in<T: Clone + PartialEq>(
    layout: &Layout<T>,
    drawn: &[(usize, Rect)],
    area: Rect,
    point: (f32, f32),
    dragged: &T,
) -> Option<Layout<T>> {
    let (pane, zone) = zone_at(drawn, area, point)?;
    let after =
        dropped(layout, zone, dragged).or_else(|| dropped(layout, Zone::Middle(pane), dragged))?;
    (after != *layout).then_some(after)
}

fn dropped<T: Clone + PartialEq>(layout: &Layout<T>, zone: Zone, dragged: &T) -> Option<Layout<T>> {
    let from = layout.shown.iter().position(|t| t == dragged);
    let mut after = layout.clone();
    match zone {
        Zone::Middle(to) => match from {
            Some(from) if from == to => return None,
            Some(from) => after.shown.swap(from, to),
            None => after.shown[to] = dragged.clone(),
        },
        Zone::Edge(to, side) => match from {
            Some(from) if from == to => return None,
            Some(from) => {
                after.close(from)?;
                after.split(to - usize::from(to > from), side, dragged.clone())?;
            }
            None => {
                after.split(to, side, dragged.clone())?;
            }
        },
        Zone::End { right } => {
            if let Some(from) = from {
                after.close(from)?;
            }
            after.add_end(right, dragged.clone())?;
        }
    }
    Some(after)
}

// ---- Moving between panes and resizing them ------------------------------

fn overlap(a: f32, a_len: f32, b: f32, b_len: f32) -> f32 {
    ((a + a_len).min(b + b_len) - a.max(b)).max(0.0)
}

// The pane next to `place` on `side`, where the focus keys go: of the panes
// whose edge meets it on that side, the one that shares the most of that
// edge with it, the first in reading order on a tie. None at the edge.
pub fn neighbor(columns: &[Column], place: usize, side: Side) -> Option<usize> {
    let unit = Rect {
        x: 0.0,
        y: 0.0,
        w: 1.0,
        h: 1.0,
    };
    let rects = rects(columns, unit);
    let from = *rects.get(place)?;
    let meets = |a: f32, b: f32| (a - b).abs() < 1e-4;
    let mut best: Option<(usize, f32)> = None;
    for (i, r) in rects.iter().enumerate() {
        let shared = match side {
            Side::Left if meets(r.x + r.w, from.x) => overlap(r.y, r.h, from.y, from.h),
            Side::Right if meets(from.x + from.w, r.x) => overlap(r.y, r.h, from.y, from.h),
            Side::Up if meets(r.y + r.h, from.y) => overlap(r.x, r.w, from.x, from.w),
            Side::Down if meets(from.y + from.h, r.y) => overlap(r.x, r.w, from.x, from.w),
            _ => 0.0,
        };
        if i != place && shared > 1e-4 && best.is_none_or(|(_, most)| shared > most + 1e-4) {
            best = Some((i, shared));
        }
    }
    best.map(|(i, _)| i)
}

// A line between panes, which a divider drags: the one after column `n`,
// or the one across column `n` between its two panes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Line {
    Between(usize),
    Across(usize),
}

// Every line of a layout, columns' first.
pub fn lines(columns: &[Column]) -> Vec<Line> {
    let n = columns.len();
    let between = (0..n.saturating_sub(1)).map(Line::Between);
    let across = (0..n)
        .filter(|&c| columns[c].split.is_some())
        .map(Line::Across);
    between.chain(across).collect()
}

// Moves a line to `at`, a share of the pane area's width (between columns)
// or height (across one) from its left or top, keeping every pane at least
// `min` of it, or as near as the room allows. The widths still add up.
pub fn drag_line(columns: &mut [Column], line: Line, at: f32, min: f32) {
    if !at.is_finite() {
        return;
    }
    match line {
        Line::Between(c) if c + 1 < columns.len() => {
            let start: f32 = columns[..c].iter().map(|c| c.width).sum();
            let both = columns[c].width + columns[c + 1].width;
            let min = min.min(both / 2.0);
            let left = (at - start).clamp(min, both - min);
            columns[c].width = left;
            columns[c + 1].width = both - left;
        }
        Line::Across(c) if c < columns.len() && columns[c].split.is_some() => {
            let low = min.clamp(SPLIT_MIN, 0.5);
            let high = (1.0 - min).clamp(0.5, SPLIT_MAX);
            columns[c].split = Some(at.clamp(low, high));
        }
        _ => {}
    }
}

// A double click on a line: the panes either side of it even.
pub fn even_line(columns: &mut [Column], line: Line) {
    match line {
        Line::Between(c) if c + 1 < columns.len() => {
            let both = columns[c].width + columns[c + 1].width;
            columns[c].width = both / 2.0;
            columns[c + 1].width = both / 2.0;
        }
        Line::Across(c) if c < columns.len() && columns[c].split.is_some() => {
            columns[c].split = Some(0.5);
        }
        _ => {}
    }
}

// Each place a pane area shows and where, as fitted lays them out.
pub type Drawn = Vec<(usize, Rect)>;

// What a pane area of `area` shows: every pane, each at its rectangle,
// when they all get at least `min_w` by `min_h`. Otherwise less, and the
// saved layout stays as it is. Too narrow, as many columns as get `min_w`
// each, sharing the width by their saved widths but none under `min_w`:
// those of the places in `keep` first, in its order, then the nearest to
// the focused one. `keep` starts with the focused place, then the ones to
// keep in sight after it (the pane a tab was just dropped beside, the tabs
// you were on last). A column too short for its two panes shows the one
// that comes first in `keep`, else its top one. `zoom` shows the focused
// pane alone.
pub fn fitted(
    columns: &[Column],
    keep: &[usize],
    area: Rect,
    min_w: f32,
    min_h: f32,
    zoom: bool,
) -> Drawn {
    let all = rects(columns, area);
    let last = all.len().saturating_sub(1);
    let focus = keep.first().map_or(0, |&p| p.min(last));
    if zoom {
        return vec![(focus, area)];
    }
    let full = full(columns);
    let spans = spans(&full, &all, keep, focus, area, min_w);
    let rank = |place: usize| keep.iter().position(|&k| k == place).unwrap_or(usize::MAX);
    let mut out = Vec::new();
    for (c, column) in full.iter().enumerate() {
        let Some((x, w)) = spans[c] else {
            continue;
        };
        let first = first_place(&full, c);
        let whole = Rect {
            x,
            y: area.y,
            w,
            h: area.h,
        };
        match column.split {
            Some(split) if split * area.h >= min_h && (1.0 - split) * area.h >= min_h => {
                let top = split * area.h;
                out.push((first, Rect { h: top, ..whole }));
                let below = Rect {
                    y: area.y + top,
                    h: area.h - top,
                    ..whole
                };
                out.push((first + 1, below));
            }
            Some(_) => {
                let shown = if rank(first + 1) < rank(first) {
                    first + 1
                } else {
                    first
                };
                out.push((shown, whole));
            }
            None => out.push((first, whole)),
        }
    }
    out
}

// Where each column is drawn across, if it is: at its saved place when
// every column gets `min_w`, else the columns that fit (see fitted).
fn spans(
    full: &[Column],
    all: &[Rect],
    keep: &[usize],
    focus: usize,
    area: Rect,
    min_w: f32,
) -> Vec<Option<(f32, f32)>> {
    if full.iter().all(|c| c.width * area.w >= min_w) {
        return (0..full.len())
            .map(|c| {
                let r = all[first_place(full, c)];
                Some((r.x, r.w))
            })
            .collect();
    }
    let column_of = |place: usize| cell(full, place).map(|(c, _)| c);
    let home = column_of(focus).unwrap_or(0);
    let room = ((area.w / min_w).floor() as usize).clamp(1, full.len());
    let mut order: Vec<usize> = keep.iter().filter_map(|&p| column_of(p)).collect();
    let mut near: Vec<usize> = (0..full.len()).collect();
    near.sort_by_key(|&c| c.abs_diff(home));
    order.insert(0, home);
    order.extend(near);
    let mut picked = vec![false; full.len()];
    let mut count = 0;
    for c in order {
        if count == room {
            break;
        }
        if !picked[c] {
            picked[c] = true;
            count += 1;
        }
    }
    let widths: Vec<f32> = (full.iter().zip(&picked))
        .filter(|(_, p)| **p)
        .map(|(c, _)| c.width)
        .collect();
    let mut shares = share(&widths, area.w, min_w).into_iter();
    let mut x = area.x;
    picked
        .iter()
        .map(|&p| {
            p.then(|| {
                let w = shares.next().unwrap_or(0.0);
                x += w;
                (x - w, w)
            })
        })
        .collect()
}

// `total` shared by `widths`, but none under `least`: a share that would be
// is `least`, and the rest is shared again by the others. Evenly when even
// that can't give each `least`.
fn share(widths: &[f32], total: f32, least: f32) -> Vec<f32> {
    let n = widths.len();
    if n as f32 * least >= total {
        return vec![total / n.max(1) as f32; n];
    }
    let mut fixed = vec![false; n];
    loop {
        let free = total - least * fixed.iter().filter(|f| **f).count() as f32;
        let sum: f32 = (widths.iter().zip(&fixed))
            .filter(|(_, f)| !**f)
            .map(|(w, _)| w)
            .sum();
        let mut more = false;
        for (w, f) in widths.iter().zip(fixed.iter_mut()) {
            if !*f && (sum <= 0.0 || w / sum * free < least) {
                *f = true;
                more = true;
            }
        }
        if fixed.iter().all(|f| *f) {
            return vec![total / n as f32; n];
        }
        if !more {
            return (widths.iter().zip(&fixed))
                .map(|(w, f)| if *f { least } else { w / sum * free })
                .collect();
        }
    }
}

// ---- Which workspace and pane each tab is in -----------------------------

// What the workspace functions need of a tab: its spec. The desktop app's
// tabs carry one, and so does the file's list.
pub trait Spec {
    fn spec(&self) -> &TabSpec;
    fn spec_mut(&mut self) -> &mut TabSpec;
}

impl Spec for TabSpec {
    fn spec(&self) -> &TabSpec {
        self
    }
    fn spec_mut(&mut self) -> &mut TabSpec {
        self
    }
}

// The workspace an id names; none, or one that is gone, is the first.
pub fn index_of(spaces: &[Space], id: Option<&str>) -> usize {
    id.and_then(|id| spaces.iter().position(|s| s.id == id))
        .unwrap_or(0)
}

// The other way: the first workspace is never written.
pub fn id_for(spaces: &[Space], index: usize) -> Option<String> {
    (index > 0)
        .then(|| spaces.get(index).map(|s| s.id.clone()))
        .flatten()
}

pub fn space_of<T: Spec>(spaces: &[Space], tab: &T) -> usize {
    index_of(spaces, tab.spec().workspace.as_deref())
}

// A folder's workspace is its top folder's.
pub fn folder_space(spaces: &[Space], folders: &[Folder], index: usize) -> usize {
    let top = *folders::ancestry(folders, index).last().unwrap_or(&index);
    index_of(spaces, folders[top].workspace.as_deref())
}

pub fn tabs_of<T: Spec>(spaces: &[Space], tabs: &[T], space: usize) -> Vec<usize> {
    (0..tabs.len())
        .filter(|&i| space_of(spaces, &tabs[i]) == space)
        .collect()
}

// The tab each place of a workspace shows, by index; none for a workspace
// with no tabs, or one whose panes don't add up.
pub fn layout<T: Spec>(
    spaces: &[Space],
    current: usize,
    active: usize,
    tabs: &[T],
    space: usize,
) -> Option<Layout<usize>> {
    let columns = spaces.get(space)?.columns.clone();
    let mut shown = vec![None; places(&columns)];
    for i in tabs_of(spaces, tabs, space) {
        if let Some(p) = pane_of(spaces, current, active, tabs, i) {
            *shown.get_mut(p)? = Some(i);
        }
    }
    Some(Layout {
        columns,
        shown: shown.into_iter().collect::<Option<Vec<_>>>()?,
    })
}

// The pane a tab is in, if it is on screen in its workspace.
pub fn pane_of<T: Spec>(
    spaces: &[Space],
    current: usize,
    active: usize,
    tabs: &[T],
    index: usize,
) -> Option<usize> {
    let tab = tabs.get(index)?;
    let space = space_of(spaces, tab);
    if index == active && space == current {
        return Some(usize::from(spaces.get(space)?.focus));
    }
    tab.spec().pane.map(usize::from)
}

// Whether a tab is drawn now: in a pane of the current workspace.
pub fn on_screen<T: Spec>(
    spaces: &[Space],
    current: usize,
    active: usize,
    tabs: &[T],
    index: usize,
) -> bool {
    tabs.get(index)
        .is_some_and(|t| space_of(spaces, t) == current)
        && pane_of(spaces, current, active, tabs, index).is_some()
}

// Keeps each workspace's tabs together, workspaces in list order, and each
// workspace's tabs in sidebar order (folders::arrange). Returns the old
// index of the tab now at each place.
pub fn arrange<T: Spec>(spaces: &[Space], folders: &[Folder], tabs: &mut Vec<T>) -> Vec<usize> {
    let mut buckets: Vec<Vec<(usize, T)>> = (0..spaces.len().max(1)).map(|_| Vec::new()).collect();
    for (i, tab) in tabs.drain(..).enumerate() {
        let space = space_of(spaces, &tab).min(buckets.len() - 1);
        buckets[space].push((i, tab));
    }
    let mut order = Vec::new();
    for mut bucket in buckets {
        folders::arrange(&mut bucket, folders, usize::MAX, |t| t.1.spec_mut());
        for (i, tab) in bucket {
            order.push(i);
            tabs.push(tab);
        }
    }
    order
}

// Where the tab that was at `old` is after arrange.
pub fn moved(order: &[usize], old: usize) -> usize {
    order.iter().position(|&i| i == old).unwrap_or(0)
}

// The workspaces and everything in them, borrowed from whoever keeps them
// (the desktop app's Kennel, or a State), for the changes that touch more
// than one field at once.
pub struct World<'a, T: Spec> {
    pub spaces: &'a mut Vec<Space>,
    pub current: &'a mut usize,
    pub active: &'a mut usize,
    pub tabs: &'a mut Vec<T>,
    pub folders: &'a mut Vec<Folder>,
}

impl<T: Spec> World<'_, T> {
    fn space_of(&self, index: usize) -> usize {
        space_of(self.spaces, &self.tabs[index])
    }

    fn layout(&self, space: usize) -> Option<Layout<usize>> {
        layout(self.spaces, *self.current, *self.active, self.tabs, space)
    }

    fn active_here(&self) -> bool {
        *self.active < self.tabs.len() && self.space_of(*self.active) == *self.current
    }

    fn pane(&mut self, index: usize) -> &mut Option<u8> {
        &mut self.tabs[index].spec_mut().pane
    }

    // Writes a workspace's layout back to its tabs. In the current one the
    // tab in the focused pane becomes the active tab.
    fn apply(&mut self, space: usize, mut layout: Layout<usize>, focus: usize) {
        for i in tabs_of(self.spaces, self.tabs, space) {
            *self.pane(i) = None;
        }
        for (p, &i) in layout.shown.iter().enumerate() {
            *self.pane(i) = Some(p as u8);
        }
        compact(&mut layout.columns);
        let focus = focus.min(layout.shown.len().saturating_sub(1));
        self.spaces[space].columns = layout.columns;
        self.spaces[space].focus = focus as u8;
        if space == *self.current {
            *self.active = layout.shown[focus];
            *self.pane(*self.active) = None;
        }
    }

    // Makes the layout of a workspace that just got its first tab.
    fn first_tab(&mut self, space: usize, index: usize) {
        self.spaces[space].columns.clear();
        self.spaces[space].focus = 0;
        if space == *self.current {
            *self.active = index;
            *self.pane(index) = None;
        } else {
            *self.pane(index) = Some(0);
        }
    }

    // Puts another workspace on screen. The tab you were on keeps its pane
    // there, and the tab in the new one's focused pane becomes active.
    pub fn switch(&mut self, space: usize) {
        if space == *self.current || space >= self.spaces.len() {
            return;
        }
        if self.active_here() {
            let focus = self.spaces[*self.current].focus;
            *self.pane(*self.active) = Some(focus);
        }
        *self.current = space;
        let focus = self.spaces[space].focus;
        let tabs = tabs_of(self.spaces, self.tabs, space);
        let at_focus = tabs
            .iter()
            .copied()
            .find(|&i| self.tabs[i].spec().pane == Some(focus));
        if let Some(i) = at_focus.or_else(|| tabs.first().copied()) {
            *self.active = i;
            *self.pane(i) = None;
        }
    }

    // The one rule for showing a tab: switch to its workspace if it is
    // elsewhere, focus its pane if it has one, and otherwise put it in the
    // focused pane, where the tab it replaces goes off screen and keeps
    // running.
    pub fn show(&mut self, index: usize) {
        if index >= self.tabs.len() {
            return;
        }
        let space = self.space_of(index);
        self.switch(space);
        if index == *self.active {
            return;
        }
        if let Some(p) = self.tabs[index].spec().pane {
            if self.active_here() {
                let focus = self.spaces[space].focus;
                *self.pane(*self.active) = Some(focus);
            }
            self.spaces[space].focus = p;
            *self.pane(index) = None;
        }
        *self.active = index;
    }

    // Takes a tab out of its pane, which closes up. The only pane of a
    // workspace goes to the next of its tabs, or the one before; a
    // workspace left with none keeps no layout.
    pub fn unshow(&mut self, index: usize) {
        let space = self.space_of(index);
        let Some(mut layout) = self.layout(space) else {
            return;
        };
        let Some(at) = layout.shown.iter().position(|&i| i == index) else {
            return;
        };
        let focus = usize::from(self.spaces[space].focus);
        if let Some(took) = layout.close(at) {
            let focus = match focus.cmp(&at) {
                std::cmp::Ordering::Equal => took,
                std::cmp::Ordering::Greater => focus - 1,
                std::cmp::Ordering::Less => focus,
            };
            self.apply(space, layout, focus);
            return;
        }
        let others = tabs_of(self.spaces, self.tabs, space);
        let next = (others.iter().find(|&&i| i > index))
            .or_else(|| others.iter().rev().find(|&&i| i < index))
            .copied();
        *self.pane(index) = None;
        match next {
            Some(next) => self.apply(space, Layout::one(next), 0),
            None => {
                self.spaces[space].columns.clear();
                self.spaces[space].focus = 0;
            }
        }
    }

    // A tab just added to the list, in its workspace: it is shown by the
    // rule above, so it becomes the active tab.
    pub fn add(&mut self, index: usize) {
        *self.pane(index) = None;
        self.show(index);
    }

    // Takes a tab out of the list, out of its pane first.
    pub fn remove(&mut self, index: usize) -> T {
        self.unshow(index);
        let tab = self.tabs.remove(index);
        if *self.active > index || *self.active >= self.tabs.len() {
            *self.active = self.active.saturating_sub(1);
        }
        tab
    }

    // Moves a tab to another workspace, alone: it leaves its pane and its
    // folder, keeps running, and is in no folder there. Returns its index.
    pub fn move_to(&mut self, index: usize, to: usize) -> usize {
        let from = self.space_of(index);
        if from == to || to >= self.spaces.len() {
            return index;
        }
        self.unshow(index);
        let empty = tabs_of(self.spaces, self.tabs, to).is_empty();
        let id = id_for(self.spaces, to);
        let spec = self.tabs[index].spec_mut();
        spec.workspace = id;
        spec.folder = None;
        spec.above = None;
        spec.pane = None;
        if empty {
            self.first_tab(to, index);
        }
        self.arrange_keeping(index)
    }

    // Moves a folder, its folders and all their tabs to another workspace.
    pub fn move_folder(&mut self, folder: usize, to: usize) {
        if folder >= self.folders.len() || to >= self.spaces.len() {
            return;
        }
        if folder_space(self.spaces, self.folders, folder) == to {
            return;
        }
        // A folder inside another leaves it for the top of the workspace.
        self.folders[folder].parent = None;
        let ids: Vec<String> = (0..self.folders.len())
            .filter(|&f| folders::within(self.folders, f, folder))
            .map(|f| self.folders[f].id.clone())
            .collect();
        self.folders[folder].workspace = id_for(self.spaces, to);
        let moving: Vec<usize> = (0..self.tabs.len())
            .filter(|&i| {
                (self.tabs[i].spec().folder.as_ref()).is_some_and(|f| ids.contains(f))
                    && self.space_of(i) != to
            })
            .collect();
        for &i in &moving {
            self.unshow(i);
        }
        let empty = tabs_of(self.spaces, self.tabs, to).is_empty();
        for &i in &moving {
            let id = id_for(self.spaces, to);
            let spec = self.tabs[i].spec_mut();
            spec.workspace = id;
            spec.pane = None;
        }
        if empty && let Some(&first) = moving.first() {
            self.first_tab(to, first);
        }
        let active = *self.active;
        let order = arrange(self.spaces, self.folders, self.tabs);
        *self.active = moved(&order, active);
    }

    pub fn new_space(&mut self, name: &str) -> usize {
        self.spaces.push(Space::new(name));
        self.spaces.len() - 1
    }

    // Deletes a workspace and closes none of its tabs: they and its folders
    // move to the first workspace, or the next when it is the first. The
    // last workspace stays.
    pub fn delete(&mut self, space: usize) -> bool {
        if self.spaces.len() <= 1 || space >= self.spaces.len() {
            return false;
        }
        let to = if space == 0 { 1 } else { 0 };
        self.switch_from(space, to);
        let empty = tabs_of(self.spaces, self.tabs, to).is_empty();
        let moving = tabs_of(self.spaces, self.tabs, space);
        // Ids written out, since the first workspace may change.
        let spaces: &[Space] = self.spaces;
        let ids: Vec<String> = self
            .tabs
            .iter()
            .map(|t| spaces[space_of(spaces, t)].id.clone())
            .collect();
        let folder_ids: Vec<Option<String>> = (0..self.folders.len())
            .map(|f| {
                (self.folders[f].parent.is_none())
                    .then(|| spaces[folder_space(spaces, self.folders, f)].id.clone())
            })
            .collect();
        let to_id = self.spaces[to].id.clone();
        let gone = self.spaces[space].id.clone();
        for (tab, id) in self.tabs.iter_mut().zip(ids) {
            let spec = tab.spec_mut();
            spec.workspace = Some(if id == gone { to_id.clone() } else { id });
        }
        for (folder, id) in self.folders.iter_mut().zip(folder_ids) {
            folder.workspace = id.map(|id| if id == gone { to_id.clone() } else { id });
        }
        for &i in &moving {
            *self.pane(i) = None;
        }
        self.spaces.remove(space);
        if *self.current > space {
            *self.current -= 1;
        }
        let to = if to > space { to - 1 } else { to };
        self.write_ids();
        if empty && let Some(&first) = moving.first() {
            self.first_tab(to, first);
        }
        let active = *self.active;
        let order = arrange(self.spaces, self.folders, self.tabs);
        *self.active = moved(&order, active);
        true
    }

    // Moves a workspace to another place in the list, the one on screen
    // staying on screen. The first one's tabs and folders name it nowhere,
    // so every id is written out first and the new first one's taken off
    // after.
    pub fn reorder(&mut self, from: usize, to: usize) -> bool {
        let n = self.spaces.len();
        if from >= n || to >= n || from == to {
            return false;
        }
        let spaces: &[Space] = self.spaces;
        let ids: Vec<String> = (self.tabs.iter())
            .map(|t| spaces[space_of(spaces, t)].id.clone())
            .collect();
        let folder_ids: Vec<Option<String>> = (0..self.folders.len())
            .map(|f| {
                (self.folders[f].parent.is_none())
                    .then(|| spaces[folder_space(spaces, self.folders, f)].id.clone())
            })
            .collect();
        let current = self.spaces[*self.current].id.clone();
        for (tab, id) in self.tabs.iter_mut().zip(ids) {
            tab.spec_mut().workspace = Some(id);
        }
        for (folder, id) in self.folders.iter_mut().zip(folder_ids) {
            folder.workspace = id;
        }
        let moving = self.spaces.remove(from);
        self.spaces.insert(to, moving);
        *self.current = index_of(self.spaces, Some(&current));
        self.write_ids();
        let active = *self.active;
        let order = arrange(self.spaces, self.folders, self.tabs);
        *self.active = moved(&order, active);
        true
    }

    fn switch_from(&mut self, space: usize, to: usize) {
        if *self.current == space {
            self.switch(to);
        }
    }

    // Ids as the file writes them: none for the first workspace.
    fn write_ids(&mut self) {
        let first = self.spaces.first().map(|s| s.id.clone());
        for tab in self.tabs.iter_mut() {
            let spec = tab.spec_mut();
            if spec.workspace == first {
                spec.workspace = None;
            }
        }
        for folder in self.folders.iter_mut() {
            if folder.workspace == first {
                folder.workspace = None;
            }
        }
    }

    fn arrange_keeping(&mut self, index: usize) -> usize {
        let active = *self.active;
        let order = arrange(self.spaces, self.folders, self.tabs);
        *self.active = moved(&order, active);
        moved(&order, index)
    }

    // Splits the focused pane of the current workspace to show a tab of it
    // that is off screen; focus goes to the new pane.
    pub fn split(&mut self, side: Side, index: usize) -> bool {
        let space = *self.current;
        if index >= self.tabs.len()
            || self.space_of(index) != space
            || pane_of(self.spaces, space, *self.active, self.tabs, index).is_some()
        {
            return false;
        }
        let Some(mut layout) = self.layout(space) else {
            return false;
        };
        let focus = usize::from(self.spaces[space].focus);
        let Some(new) = layout.split(focus, side, index) else {
            return false;
        };
        self.apply(space, layout, new);
        true
    }

    // Takes the focused pane away; its tab keeps running. The last pane
    // stays.
    pub fn close_pane(&mut self) -> bool {
        let space = *self.current;
        if !self.active_here() || self.spaces[space].places() <= 1 {
            return false;
        }
        self.unshow(*self.active);
        true
    }

    // Swaps two panes of the current workspace; the keys stay with the tab
    // that had them.
    pub fn swap(&mut self, a: usize, b: usize) -> bool {
        let space = *self.current;
        let Some(mut layout) = self.layout(space) else {
            return false;
        };
        if a == b || a >= layout.places() || b >= layout.places() {
            return false;
        }
        layout.shown.swap(a, b);
        let focus = usize::from(self.spaces[space].focus);
        let focus = if focus == a {
            b
        } else if focus == b {
            a
        } else {
            focus
        };
        self.apply(space, layout, focus);
        true
    }

    // Drops a tab of the current workspace on the pane area (see drop_at);
    // focus goes with the dropped tab.
    pub fn drop(&mut self, area: Rect, point: (f32, f32), index: usize) -> bool {
        let Some(layout) = self.layout(*self.current) else {
            return false;
        };
        let drawn: Vec<(usize, Rect)> = rects(&layout.columns, area)
            .into_iter()
            .enumerate()
            .collect();
        self.drop_in(area, &drawn, point, index)
    }

    // drop for a pane area that shows `drawn` (fitted).
    pub fn drop_in(
        &mut self,
        area: Rect,
        drawn: &[(usize, Rect)],
        point: (f32, f32),
        index: usize,
    ) -> bool {
        let space = *self.current;
        if index >= self.tabs.len() || self.space_of(index) != space {
            return false;
        }
        let Some(layout) = self.layout(space) else {
            return false;
        };
        let Some(after) = drop_in(&layout, drawn, area, point, &index) else {
            return false;
        };
        let focus = after.shown.iter().position(|&i| i == index).unwrap_or(0);
        self.apply(space, after, focus);
        true
    }

    // Two to four tabs of the current workspace in a fresh layout, in the
    // order given, the first with the keys.
    pub fn side_by_side(&mut self, picked: &[usize]) -> bool {
        let space = *self.current;
        let distinct: HashSet<usize> = picked.iter().copied().collect();
        if !(2..=MAX_PANES).contains(&picked.len())
            || distinct.len() != picked.len()
            || picked
                .iter()
                .any(|&i| i >= self.tabs.len() || self.space_of(i) != space)
        {
            return false;
        }
        let Some(layout) = Layout::side_by_side(picked.to_vec()) else {
            return false;
        };
        self.apply(space, layout, 0);
        true
    }
}

// ---- Loading -------------------------------------------------------------

// What tabs.json says, made to say what the window shows: every tab and
// folder in a workspace that is there, a folder's tabs in its workspace,
// each workspace's tabs together, and every layout whole, with each pane
// holding one tab and the active tab in the current one's focused pane.
// A file without workspaces is one, Main, with one pane, and stays a file
// without them. Returns where each tab came from, as arrange does, for
// what is kept beside the tabs (a snooze).
pub fn tidy(state: &mut State) -> Vec<usize> {
    let mut seen = HashSet::new();
    state.workspaces.retain(|s| seen.insert(s.id.clone()));
    let unlisted = state.workspaces.is_empty();
    if unlisted {
        state.workspaces.push(Space::main());
    }
    let spaces = &mut state.workspaces;
    let folders = &mut state.folders;
    let tabs = &mut state.tabs;

    // Folders: a top folder in a workspace that is there; one inside
    // another is in its top folder's.
    for f in 0..folders.len() {
        let inside = folders::parent(folders, f).is_some();
        let space = index_of(spaces, folders[f].workspace.as_deref());
        folders[f].workspace = (!inside).then(|| id_for(spaces, space)).flatten();
    }
    let folder_at = |folders: &[Folder], id: Option<&str>| {
        id.and_then(|id| folders.iter().position(|f| f.id == id))
    };
    for tab in tabs.iter_mut() {
        let space = match folder_at(folders, tab.folder.as_deref()) {
            Some(f) => folder_space(spaces, folders, f),
            None => index_of(spaces, tab.workspace.as_deref()),
        };
        tab.workspace = id_for(spaces, space);
        // A tab in no folder never sits above another workspace's folder.
        if tab.folder.is_none()
            && let Some(f) = folder_at(folders, tab.above.as_deref())
            && folder_space(spaces, folders, f) != space
        {
            tab.above = None;
        }
    }
    let current = index_of(spaces, state.workspace.as_deref());
    let order = arrange(spaces, folders, tabs);
    let mut active = moved(&order, state.active);

    for space in 0..spaces.len() {
        let mine = tabs_of(spaces, tabs, space);
        if mine.is_empty() {
            spaces[space].columns.clear();
            spaces[space].focus = 0;
            continue;
        }
        let mut columns = spaces[space].columns.clone();
        tidy_columns(&mut columns);
        let count = places(&columns);
        let mut focus = usize::from(spaces[space].focus).min(count - 1);
        let act = (space == current && mine.contains(&active)).then_some(active);
        if let Some(p) = act.and_then(|a| tabs[a].pane).map(usize::from)
            && p < count
        {
            focus = p;
        }
        let mut shown: Vec<Option<usize>> = vec![None; count];
        if let Some(a) = act {
            shown[focus] = Some(a);
        }
        for &i in &mine {
            if Some(i) == act {
                continue;
            }
            match tabs[i].pane.map(usize::from) {
                Some(p) if p < count && shown[p].is_none() => shown[p] = Some(i),
                _ => {}
            }
        }
        // Places no tab claims close up, from the last.
        let mut layout = Layout { columns, shown };
        for p in (0..count).rev() {
            if layout.shown[p].is_none()
                && let Some(took) = layout.close(p)
            {
                focus = match focus.cmp(&p) {
                    std::cmp::Ordering::Equal => took,
                    std::cmp::Ordering::Greater => focus - 1,
                    std::cmp::Ordering::Less => focus,
                };
            }
        }
        if layout.shown[0].is_none() {
            layout.shown[0] = Some(mine[0]);
        }
        let focus = focus.min(layout.shown.len() - 1);
        for &i in &mine {
            tabs[i].pane = None;
        }
        for (p, i) in layout.shown.iter().enumerate() {
            if let Some(i) = *i {
                tabs[i].pane = Some(p as u8);
            }
        }
        if space == current
            && let Some(a) = layout.shown[focus]
        {
            active = a;
            tabs[a].pane = None;
        }
        spaces[space].columns = layout.columns;
        spaces[space].focus = focus as u8;
    }
    state.active = active;
    state.workspace = id_for(spaces, current);
    if unlisted && only_main(spaces) {
        spaces.clear();
    }
    order
}

#[cfg(test)]
mod tests;
