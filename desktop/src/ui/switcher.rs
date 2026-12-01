use std::ops::Range;
use std::time::Instant;

use gpui_kit::assets::IconNamed;
use gpui_kit::component::IconName;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::*;
use kennel::paths::tilde;
use kennel::term::Activity;

use super::controls::{
    self, Tone, action_hint, badge, empty_state, icon, middle, quiet_tag, quoted, tooltip_delay,
    tooltip_keyed,
};
use super::marks::{self, Shape};
use super::overlay::{
    LIST_PAD, MARK, MARK_GAP, emphasized, join, palette_empty, palette_footer, palette_list,
    search_row, switcher_width,
};
use super::sidebar::Row;
use super::style::px;
use super::style::{H_PALETTE_ROW, INSET_X, S6, S8, S12, Type, TypeExt};
use super::theme::{self, Tokens, UI_AVG};
use super::workspace::{Overlay, Workspace};
use crate::keys;

const ROW: f32 = H_PALETTE_ROW;
const MAX_ROWS: usize = 10;

// The switcher with no tabs, above the new tab key.
pub(super) const NO_TABS_LINE: &str = "Open one to jump between them";
// The most of a row a path takes, at its right end.
const PATH_SHARE: f32 = 0.36;
// A folder tag longer than this ends in an ellipsis.
const TAG_MAX: f32 = 140.;
// A word found in a tab's own name counts for more than one found in its
// folder or path.
const NAME_BONUS: i32 = 4;

// ctrl+shift+k: jump to any open tab or folder by typing a few letters of
// its name, folder or path.
pub struct Switcher {
    pub query: Entity<InputState>,
    // Opened by split-pane: the tab picked comes in beside the focused
    // pane on this side, and only tabs off screen are listed.
    pub split: Option<kennel::spaces::Side>,
    selected: usize,
    // Sidebar rows, best match first.
    matches: Vec<Row>,
    scroll: UniformListScrollHandle,
    _changes: Subscription,
}

impl Switcher {
    pub fn new(window: &mut Window, cx: &mut Context<Workspace>) -> Switcher {
        Switcher::asking("Go to a tab or folder", window, cx)
    }

    fn asking(
        placeholder: &'static str,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> Switcher {
        let query = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        let changes = cx.subscribe(&query, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.refilter_switcher(cx);
                cx.notify();
            }
        });
        Switcher {
            query,
            split: None,
            selected: 0,
            matches: Vec::new(),
            scroll: UniformListScrollHandle::new(),
            _changes: changes,
        }
    }

    // For split-pane: what is picked comes in beside the focused pane.
    pub fn for_split(
        side: kennel::spaces::Side,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> Switcher {
        Switcher {
            split: Some(side),
            ..Switcher::asking("Show a tab beside this one", window, cx)
        }
    }

    pub fn step(&mut self, step: isize) {
        let last = self.matches.len().saturating_sub(1) as isize;
        self.selected = (self.selected as isize + step).clamp(0, last.max(0)) as usize;
        self.scroll
            .scroll_to_item(self.selected, ScrollStrategy::Nearest);
    }
}

impl Workspace {
    pub(super) fn refilter_switcher(&mut self, cx: &App) {
        let up = self.up_front();
        let previous = self.previous_tab();
        let Some(Overlay::Switcher(switcher)) = &self.overlay else {
            return;
        };
        let query = switcher.query.read(cx).value().to_string();
        let splitting = switcher.split.is_some();
        // With nothing typed, the awake tabs come first, wherever they are
        // in the sidebar, and the rest follow in its order. Typing searches
        // everything, the awake tabs first among equals.
        let matches = match query.trim().is_empty() {
            true => {
                let mut rows: Vec<Row> = up.iter().map(|&i| Row::Tab(i)).collect();
                rows.extend(ranked(&self.candidates(&up), "", &[]));
                rows
            }
            false => ranked(&self.candidates(&[]), &query, &up),
        };
        // Picking a tab for a new pane, the tabs already on screen and the
        // other workspaces' are not listed, nor a folder left with none.
        let matches = match splitting {
            true => self.off_screen(matches),
            false => matches,
        };
        // With nothing typed, enter goes back to the tab you were on before,
        // so ctrl+shift+k then enter flips between two tabs. Failing that,
        // the first tab: the list may open on a folder's header.
        let selected = match query.trim().is_empty() {
            true => previous
                .and_then(|p| matches.iter().position(|row| *row == Row::Tab(p)))
                .or_else(|| matches.iter().position(|row| matches!(row, Row::Tab(_))))
                .unwrap_or(0),
            false => 0,
        };
        let Some(Overlay::Switcher(switcher)) = &mut self.overlay else {
            return;
        };
        switcher.matches = matches;
        switcher.selected = selected;
        switcher
            .scroll
            .scroll_to_item(selected, ScrollStrategy::Nearest);
    }

    fn off_screen(&self, rows: Vec<Row>) -> Vec<Row> {
        let k = &self.kennel;
        let can_show = |i: usize| k.space_of(i) == k.space && !k.on_screen(i);
        let kept: Vec<Row> = rows
            .into_iter()
            .filter(|row| match *row {
                Row::Tab(i) => can_show(i),
                Row::Folder(_) => true,
            })
            .collect();
        kept.iter()
            .enumerate()
            .filter(|&(n, row)| match *row {
                Row::Folder(f) => kept[n + 1..]
                    .iter()
                    .take_while(|r| matches!(r, Row::Tab(_)))
                    .any(|r| matches!(*r, Row::Tab(i) if self.folder_holds(f, i))),
                Row::Tab(_) => true,
            })
            .map(|(_, row)| *row)
            .collect()
    }

    fn folder_holds(&self, folder: usize, tab: usize) -> bool {
        let id = self.kennel.folders.get(folder).map(|f| f.id.as_str());
        id.is_some() && self.kennel.tabs[tab].spec.folder.as_deref() == id
    }

    // The awake tabs other than the one you're on, in the order the
    // switcher lists them first.
    fn up_front(&self) -> Vec<usize> {
        let tabs = &self.kennel.tabs;
        let awake: Vec<(usize, Activity, Option<Instant>)> = (0..tabs.len())
            .filter(|&i| i != self.kennel.active && tabs[i].running())
            .map(|i| (i, tabs[i].activity, tabs[i].left))
            .collect();
        up_order(&awake)
    }

    // The tab you were on before this one, asleep or awake.
    fn previous_tab(&self) -> Option<usize> {
        let tabs = &self.kennel.tabs;
        (0..tabs.len())
            .filter(|&i| i != self.kennel.active)
            .filter(|&i| tabs[i].left.is_some())
            .max_by_key(|&i| tabs[i].left)
    }

    // Every folder that holds a tab, each followed by its tabs, then the tabs
    // in no folder: the sidebar's order, without the tabs in `skip` (and a
    // folder left with none). Each comes with the texts a query can match:
    // its name, then its folder's name and its path.
    fn candidates(&self, skip: &[usize]) -> Vec<(Row, Vec<String>)> {
        let home = &self.kennel.home;
        let tab = |i: usize, folder: &str| {
            let t = &self.kennel.tabs[i];
            let mut texts = vec![t.name(), folder.to_string(), tilde(&t.spec.cwd, home)];
            // Another workspace's name finds its tabs too.
            if self.kennel.spaces.len() > 1 {
                texts.push(self.kennel.spaces[self.kennel.space_of(i)].name.clone());
            }
            (Row::Tab(i), texts)
        };
        let mut out = Vec::new();
        for (f, folder) in self.kennel.folders.iter().enumerate() {
            let inside: Vec<usize> = (0..self.kennel.tabs.len())
                .filter(|&i| self.kennel.tabs[i].spec.folder.as_deref() == Some(folder.id.as_str()))
                .filter(|i| !skip.contains(i))
                .collect();
            if inside.is_empty() {
                continue;
            }
            out.push((Row::Folder(f), vec![folder.name.clone()]));
            out.extend(inside.into_iter().map(|i| tab(i, &folder.name)));
        }
        let loose = (0..self.kennel.tabs.len())
            .filter(|&i| self.kennel.tabs[i].spec.folder.is_none())
            .filter(|i| !skip.contains(i));
        out.extend(loose.map(|i| tab(i, "")));
        out
    }

    // A folder opens and shows its first tab; a tab in a shut folder shows
    // anyway, since the active tab always has a row.
    pub(super) fn submit_switcher(
        &mut self,
        switcher: Switcher,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let Some(&row) = switcher.matches.get(switcher.selected) else {
            self.overlay = Some(Overlay::Switcher(switcher));
            return;
        };
        let split = switcher.split;
        // Back in its place first, so it fades as esc would take it.
        self.overlay = Some(Overlay::Switcher(switcher));
        self.close_overlay(window, cx);
        // A folder picked for a new pane gives it its first tab off screen.
        if let Some(side) = split {
            let index = match row {
                Row::Tab(index) => Some(index),
                Row::Folder(f) => (0..self.kennel.tabs.len())
                    .find(|&i| self.folder_holds(f, i) && !self.kennel.on_screen(i)),
            };
            if let Some(index) = index {
                self.split_with(side, index, window, cx);
            }
            return;
        }
        let index = match row {
            Row::Tab(index) => Some(index),
            Row::Folder(f) => {
                let Some(folder) = self.kennel.folders.get(f).cloned() else {
                    return;
                };
                // It opens, and so does every folder holding it.
                let shut: Vec<String> = kennel::folders::ancestry(&self.kennel.folders, f)
                    .into_iter()
                    .filter(|&a| self.kennel.folders[a].collapsed)
                    .map(|a| self.kennel.folders[a].id.clone())
                    .collect();
                for id in &shut {
                    self.kennel.toggle_folder(id);
                }
                if !shut.is_empty() {
                    self.save(cx);
                }
                self.kennel
                    .tabs
                    .iter()
                    .position(|t| t.spec.folder.as_deref() == Some(folder.id.as_str()))
            }
        };
        if let Some(index) = index.filter(|&i| i < self.kennel.tabs.len()) {
            self.show(index, window, cx);
            // A ring on the row you landed on, so the eye finds it.
            self.fx.locate = Some((self.kennel.tabs[index].id, Instant::now()));
        }
    }

    pub(super) fn render_switcher(&mut self, cx: &mut Context<Workspace>) -> AnyElement {
        let t = theme::tokens(cx).clone();
        let Some(Overlay::Switcher(switcher)) = &self.overlay else {
            return Empty.into_any_element();
        };
        let count = switcher.matches.len();
        let scroll = switcher.scroll.clone();
        let query = switcher.query.read(cx).value().trim().to_string();
        let header = search_row(&switcher.query, "Search tabs", [], &t);
        let body = if count > 0 {
            let list = uniform_list(
                "switcher",
                count,
                cx.processor(|this, range: Range<usize>, window, cx| {
                    this.switcher_rows(range, window, cx)
                }),
            );
            palette_list(list, &scroll, ROW * count.min(MAX_ROWS) as f32, "Tabs", &t)
        } else if self.kennel.tabs.is_empty() {
            let empty = empty_state(IconName::Plus.path(), "No tabs yet", NO_TABS_LINE, &t)
                .children(
                    action_hint("new-tab", "New Tab…", &t)
                        .map(|hint| div().mt(px(S12)).child(hint)),
                );
            palette_empty(empty, &t)
        } else {
            let title = format!("Nothing matches {}", quoted(&query));
            let line = "Names, folders and paths are searched";
            palette_empty(empty_state(IconName::Search.path(), title, line, &t), &t)
        };
        // "3 tabs · 1 folder", of the rows listed.
        let folders = switcher
            .matches
            .iter()
            .filter(|row| matches!(row, Row::Folder(_)))
            .count();
        let tabs = count - folders;
        // An empty list says so itself.
        let mut tally = match count {
            0 => String::new(),
            _ => counted(tabs, "tab"),
        };
        if folders > 0 {
            tally = format!("{tally} · {}", counted(folders, "folder"));
        }
        // Only when it would go somewhere, so the hint itself is the news,
        // with how many other tabs wait on you or finished unseen. The count
        // follows the words, so the key still reads as key and what it does.
        let active = self.kennel.active;
        let needing = self
            .kennel
            .needing_you()
            .into_iter()
            .filter(|&i| i != active)
            .count();
        let needs_key = keys::first("needs-you");
        let needs_you = needs_key.filter(|_| needing > 0).map(|key| {
            div()
                .id("switcher-needs-you")
                .flex()
                .flex_none()
                .items_center()
                .gap(px(S6))
                .typ(Type::Small)
                .text_color(t.text_muted)
                .child("Needs you")
                .child(badge(needing.to_string(), Tone::Warn, &t))
                .tooltip(tooltip_keyed("Go to the tab that needs you", key))
                .tooltip_show_delay(tooltip_delay())
        });
        let footer = palette_footer(tally, needs_you.map(IntoElement::into_any_element), &t);
        div()
            .flex()
            .flex_col()
            .min_h_0()
            .child(header)
            .child(body)
            .child(footer)
            .into_any_element()
    }

    fn switcher_rows(
        &mut self,
        range: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> Vec<AnyElement> {
        let t = theme::tokens(cx).clone();
        let Some(Overlay::Switcher(switcher)) = self.listed_overlay() else {
            return Vec::new();
        };
        let row_width = switcher_width(window) - px(2. * (LIST_PAD + INSET_X));
        let path_width = row_width * PATH_SHARE;
        let path_chars = (path_width / px(UI_AVG)).floor().max(6.) as usize;
        let query = switcher.query.read(cx).value().to_lowercase();
        let words: Vec<&str> = query.split_whitespace().collect();
        let searching = !words.is_empty();
        range
            .filter_map(|ix| {
                let row = *switcher.matches.get(ix)?;
                let selected = ix == switcher.selected;
                let look = Look {
                    selected,
                    searching,
                    under_folder: under_folder(&switcher.matches, ix, |f, i| {
                        self.folder_holds(f, i)
                    }),
                    path: self.shown_path(&switcher.matches, row, &words, path_chars),
                    path_width,
                    words: &words,
                };
                let body = self.switcher_row(row, ix, look, &t)?;
                Some(
                    body.on_mouse_move(cx.listener(move |this, _, _, cx| {
                        if let Some(Overlay::Switcher(switcher)) = &mut this.overlay
                            && switcher.selected != ix
                        {
                            switcher.selected = ix;
                            cx.notify();
                        }
                    }))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if let Some(Overlay::Switcher(mut switcher)) = this.overlay.take() {
                            switcher.selected = ix;
                            this.submit_switcher(switcher, window, cx);
                        }
                    }))
                    .into_any_element(),
                )
            })
            .collect()
    }

    // A tab's path, cut in the middle, with the letters to set in bold:
    // when a word of the query was found only there, so the row says why it
    // is listed, or when it tells the tab from another listed under the same
    // name. None when the name says enough, or the path is the home folder
    // alone.
    fn shown_path(
        &self,
        rows: &[Row],
        row: Row,
        words: &[&str],
        chars: usize,
    ) -> Option<(String, Vec<Range<usize>>)> {
        let Row::Tab(i) = row else {
            return None;
        };
        let k = &self.kennel;
        let home = &k.home;
        let tabs = &k.tabs;
        let tab = tabs.get(i)?;
        let path = tilde(&tab.spec.cwd, home);
        let folder = (tab.spec.folder.as_deref())
            .and_then(|id| k.folder(id))
            .map(|f| f.name.clone())
            .unwrap_or_default();
        let space = match k.spaces.len() > 1 {
            true => k.spaces[k.space_of(i)].name.clone(),
            false => String::new(),
        };
        let only_there = in_path_only(words, &[&tab.name(), &folder, &space], &path);
        if only_there.is_empty() {
            let named = rows.iter().filter_map(|r| match *r {
                Row::Tab(j) if j != i => tabs.get(j),
                _ => None,
            });
            let twins: Vec<String> = named
                .filter(|other| other.name() == tab.name())
                .map(|other| tilde(&other.spec.cwd, home))
                .collect();
            return telling(&path, &twins).then(|| (middle(&path, chars), Vec::new()));
        }
        let shown = middle(&path, chars);
        let marks = only_there
            .iter()
            .filter_map(|word| fuzzy_marks(word, &shown))
            .flatten()
            .collect();
        Some((shown, join(marks)))
    }

    // A tab reads like its sidebar row, with the same marks in the same
    // places: its status (only one worth showing, or the unseen dot), what
    // it runs while the tabs run more than one program, and its name, dim
    // asleep and a step heavier with a turn you haven't seen; then its
    // folder as a quiet tag unless it is listed under its folder's heading,
    // the unseen pip when the status took the slot, and its path only when
    // that tells it apart. A folder with nothing typed is
    // the heading of the tabs under it; found by a search, it is a row of
    // its own: its name and how many tabs it holds.
    fn switcher_row(&self, row: Row, ix: usize, look: Look, t: &Tokens) -> Option<Stateful<Div>> {
        let (mark, program, name, look_of, tag, pip) = match row {
            Row::Tab(i) => {
                let tab = self.kennel.tabs.get(i)?;
                let folder = (tab.spec.folder.as_deref())
                    .and_then(|id| self.kennel.folder(id))
                    .map(|f| f.name.clone())
                    .filter(|_| !look.under_folder);
                // A tab of another workspace names it first: picking it
                // goes there.
                let k = &self.kennel;
                let space =
                    (k.space_of(i) != k.space).then(|| k.spaces[k.space_of(i)].name.clone());
                let words = match (space, folder) {
                    (Some(space), Some(folder)) => Some(format!("{space} · {folder}")),
                    (space, folder) => space.or(folder),
                };
                let tag = words.map(|w| quiet_tag(w, false, t).max_w(px(TAG_MAX)));
                let shape = Shape::of(tab);
                let showing = marks::worth_showing(shape);
                let unseen_lead = tab.unseen && !showing;
                let mark = super::tab_row::status_slot(match shape {
                    _ if unseen_lead => marks::unseen_glyph(t).into_any_element(),
                    shape if showing => marks::status(shape, t),
                    _ => Empty.into_any_element(),
                })
                .into_any_element();
                let pip = (tab.unseen && !unseen_lead).then(|| marks::unseen(t));
                let program = super::tab_row::mixes_programs(&self.kennel.tabs)
                    .then(|| marks::tab(&tab.spec, &self.kennel.agents, t.text_secondary, t));
                let color = match shape {
                    Shape::Sleeping => t.asleep_text,
                    _ => t.text_primary,
                };
                let weight = super::tab_row::name_weight(tab);
                (
                    mark,
                    program,
                    tab.name(),
                    (Type::Body, weight, color),
                    tag,
                    pip,
                )
            }
            Row::Folder(f) => {
                let folder = self.kennel.folders.get(f)?;
                let held = self.kennel.in_folder(&folder.id).count();
                let heading = !look.searching;
                let mark = icon(IconName::Folder.path(), MARK, t.text_secondary).into_any_element();
                let tag = div()
                    .flex_none()
                    .typ(Type::Caption)
                    .text_color(t.text_muted)
                    .child(counted(held, "tab"));
                let color = match heading {
                    true => t.text_secondary,
                    false => t.text_primary,
                };
                let strong = Type::BodyStrong;
                (
                    mark,
                    None,
                    folder.name.clone(),
                    (strong, strong.metrics().2, color),
                    Some(tag),
                    None,
                )
            }
        };
        // The tab you are on says so, as the picker's open sessions do.
        let current = (row == Row::Tab(self.kennel.active)).then(|| quiet_tag("Current", false, t));
        let marks = join(
            look.words
                .iter()
                .filter_map(|word| fuzzy_marks(word, &name))
                .flatten()
                .collect(),
        );
        let found = Some(t.accent_text);
        let (weight, name_weight, name_color) = look_of;
        // The palette's one selection style, the neutral lifted row
        // (controls::row), as in the session picker.
        Some(
            controls::row(("switch", ix), look.selected, ROW, t)
                .gap(px(MARK_GAP))
                .w_full()
                .px(px(INSET_X))
                .typ(Type::Body)
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .justify_center()
                        .w(px(MARK))
                        .child(mark),
                )
                .child(
                    div()
                        .flex()
                        .flex_1()
                        .min_w_0()
                        .items_center()
                        .gap(px(S8))
                        .children(program)
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .typ(weight)
                                .font_weight(name_weight)
                                .text_color(name_color)
                                .child(emphasized(name, marks, found)),
                        )
                        .children(tag.map(|tag| tag.overflow_hidden()))
                        .children(current),
                )
                .children(pip)
                .children(look.path.map(|(path, marks)| {
                    div()
                        .flex_none()
                        .max_w(look.path_width)
                        .truncate()
                        .typ(Type::Small)
                        .text_color(t.text_secondary)
                        .child(emphasized(path, marks, found))
                })),
        )
    }
}

// How the rows in view are drawn.
struct Look<'a> {
    selected: bool,
    // Something is typed: folders are rows found, not headings.
    searching: bool,
    // The tab is listed under its folder's heading, which names the folder.
    under_folder: bool,
    // The path, when it says why the tab is listed or tells it apart,
    // already cut to fit, with the letters a query found in it.
    path: Option<(String, Vec<Range<usize>>)>,
    path_width: Pixels,
    // The query's words, lowercase, to set in bold where they matched.
    words: &'a [&'a str],
}

// Whether row `ix` is a tab listed under its own folder's row: the nearest
// folder above it, with only tabs between, holds it.
fn under_folder(rows: &[Row], ix: usize, holds: impl Fn(usize, usize) -> bool) -> bool {
    let Some(&Row::Tab(tab)) = rows.get(ix) else {
        return false;
    };
    let tabs_between = rows[..ix]
        .iter()
        .rev()
        .take_while(|r| matches!(r, Row::Tab(_)))
        .count();
    match ix.checked_sub(tabs_between + 1).map(|at| rows[at]) {
        Some(Row::Folder(f)) => holds(f, tab),
        _ => false,
    }
}

// The words of a query found in a tab's path and in none of its other
// texts (its name, its folder's, its workspace's): the reason the row is
// listed that only its path can show.
fn in_path_only<'a>(words: &[&'a str], texts: &[&str], path: &str) -> Vec<&'a str> {
    words
        .iter()
        .copied()
        .filter(|word| texts.iter().all(|text| fuzzy(word, text).is_none()))
        .filter(|word| fuzzy(word, path).is_some())
        .collect()
}

// A path tells a tab apart when another tab listed under the same name sits
// somewhere else; the home folder alone, "~", never does.
fn telling(path: &str, twins: &[String]) -> bool {
    path != "~" && twins.iter().any(|other| other != path)
}

// "1 tab", "3 tabs".
fn counted(n: usize, what: &str) -> String {
    if n == 1 {
        format!("1 {what}")
    } else {
        format!("{n} {what}s")
    }
}

// Awake tabs, as (tab, what it's doing, when you last left it): those
// waiting on you, then those working, then the rest, each kind with the one
// you were on last first.
fn up_order(awake: &[(usize, Activity, Option<Instant>)]) -> Vec<usize> {
    let mut sorted = awake.to_vec();
    sorted.sort_by_key(|&(_, activity, left)| {
        let rank = match activity {
            Activity::Blocked => 0,
            Activity::Working => 1,
            Activity::Idle => 2,
        };
        (rank, std::cmp::Reverse(left))
    });
    sorted.into_iter().map(|(i, _, _)| i).collect()
}

// The candidates every word of the query matches, best first; ties go to
// the tabs in `up`, then keep the sidebar's order. Each word has to be found
// in one of a candidate's texts, and the first text is its own name.
fn ranked(candidates: &[(Row, Vec<String>)], query: &str, up: &[usize]) -> Vec<Row> {
    let words: Vec<&str> = query.split_whitespace().collect();
    let mut scored: Vec<(i32, Row)> = candidates
        .iter()
        .filter_map(|(row, texts)| {
            let mut total = 0;
            for word in &words {
                total += texts
                    .iter()
                    .enumerate()
                    .filter_map(|(i, text)| {
                        let bonus = if i == 0 { NAME_BONUS } else { 0 };
                        fuzzy(word, text).map(|s| s + bonus)
                    })
                    .max()?;
            }
            Some((total, *row))
        })
        .collect();
    scored.sort_by_key(|&(score, row)| {
        let awake = matches!(row, Row::Tab(i) if up.contains(&i));
        (std::cmp::Reverse(score), !awake)
    });
    scored.into_iter().map(|(_, row)| row).collect()
}

// Scores `word` as a subsequence of `text`, ignoring case: None unless its
// letters all appear in order. Letters that start a word or follow the
// previous match score more, so "dapp" ranks "desktop app" above "dumb apple".
pub(super) fn fuzzy(word: &str, text: &str) -> Option<i32> {
    let text: Vec<char> = text.to_lowercase().chars().collect();
    let mut from = 0;
    let mut score = 0;
    let mut last: Option<usize> = None;
    for c in word.to_lowercase().chars() {
        let at = from + text.get(from..)?.iter().position(|&t| t == c)?;
        score += 1;
        if last.is_some_and(|l| l + 1 == at) {
            score += 3;
        }
        if at == 0 || !text[at - 1].is_alphanumeric() {
            score += 2;
        }
        last = Some(at);
        from = at + 1;
    }
    Some(score)
}

// Where the letters of `word` land in `text` the way fuzzy finds them, each
// at its first place after the one before, as byte ranges.
pub(super) fn fuzzy_marks(word: &str, text: &str) -> Option<Vec<Range<usize>>> {
    let mut chars = text.char_indices();
    word.chars()
        .map(|w| {
            let (at, c) = chars.find(|(_, c)| c.to_lowercase().eq(w.to_lowercase()))?;
            Some(at..at + c.len_utf8())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    // Not super::*: gpui_kit's glob brings in a `test` macro that shadows
    // the built-in one.
    use std::time::{Duration, Instant};

    use kennel::term::Activity;

    use super::{Row, fuzzy, fuzzy_marks, in_path_only, ranked, telling, under_folder, up_order};

    #[test]
    fn marks_follow_the_fuzzy_letters() {
        assert_eq!(
            fuzzy_marks("dapp", "Desktop App"),
            Some(vec![0..1, 8..9, 9..10, 10..11])
        );
        assert_eq!(fuzzy_marks("ppad", "desktop app"), None);
    }

    #[test]
    fn fuzzy_needs_the_letters_in_order() {
        assert!(fuzzy("dapp", "desktop app").is_some());
        assert!(fuzzy("DAPP", "desktop app").is_some());
        assert!(fuzzy("ppad", "desktop app").is_none());
        assert!(fuzzy("x", "").is_none());
        assert_eq!(fuzzy("", "anything"), Some(0));
    }

    #[test]
    fn word_starts_and_runs_score_higher() {
        let starts = fuzzy("la", "landing copy").unwrap();
        let middle = fuzzy("la", "solar array").unwrap();
        assert!(starts > middle);
        assert!(fuzzy("kit", "launch kit") > fuzzy("kit", "k i t"));
    }

    fn candidates() -> Vec<(Row, Vec<String>)> {
        let tab = |i: usize, name: &str, folder: &str, path: &str| {
            (Row::Tab(i), vec![name.into(), folder.into(), path.into()])
        };
        vec![
            (Row::Folder(0), vec!["kennel".into()]),
            tab(0, "build logs", "kennel", "~/Coding/kennel"),
            tab(1, "desktop app", "kennel", "~/Coding/kennel/desktop"),
            (Row::Folder(1), vec!["launchmaxxing".into()]),
            tab(2, "launch kit", "launchmaxxing", "~/Coding/launchmaxxing"),
            tab(3, "scratch", "", "~"),
        ]
    }

    #[test]
    fn empty_query_lists_everything_in_sidebar_order() {
        let all: Vec<Row> = candidates().into_iter().map(|(row, _)| row).collect();
        assert_eq!(ranked(&candidates(), "", &[]), all);
        assert_eq!(ranked(&candidates(), "   ", &[]), all);
    }

    #[test]
    fn names_beat_folders_and_paths() {
        // Tied on their names, so in sidebar order.
        assert_eq!(
            ranked(&candidates(), "launch", &[]),
            [Row::Folder(1), Row::Tab(2)]
        );
        assert_eq!(ranked(&candidates(), "dapp", &[]), [Row::Tab(1)]);
        assert_eq!(ranked(&candidates(), "scr", &[]), [Row::Tab(3)]);
    }

    #[test]
    fn every_word_has_to_match_somewhere() {
        // "kennel" is the folder, "logs" the name.
        assert_eq!(ranked(&candidates(), "kennel logs", &[]), [Row::Tab(0)]);
        assert!(ranked(&candidates(), "kennel zebra", &[]).is_empty());
    }

    #[test]
    fn awake_tabs_win_a_tie() {
        // "build logs" and "desktop app" both match "kennel" by their folder.
        assert_eq!(
            ranked(&candidates(), "kennel", &[1]),
            [Row::Folder(0), Row::Tab(1), Row::Tab(0)]
        );
    }

    #[test]
    fn waiting_then_working_then_the_rest_each_by_when_you_left_them() {
        let now = Instant::now();
        let ago = |secs| Some(now - Duration::from_secs(secs));
        let awake = [
            (0, Activity::Idle, ago(10)),
            (1, Activity::Working, ago(300)),
            (2, Activity::Blocked, None),
            (3, Activity::Working, ago(20)),
            (4, Activity::Idle, None),
            (5, Activity::Blocked, ago(5)),
        ];
        assert_eq!(up_order(&awake), [5, 2, 3, 1, 0, 4]);
    }

    #[test]
    fn a_folder_is_named_once() {
        // Tabs 0 and 1 are in folder 0, tab 2 in folder 1, tab 3 in none.
        let holds = |f: usize, i: usize| matches!((f, i), (0, 0 | 1) | (1, 2));
        let rows = [
            Row::Tab(2),
            Row::Folder(0),
            Row::Tab(0),
            Row::Tab(1),
            Row::Tab(3),
            Row::Folder(1),
        ];
        // An awake tab listed first has no heading over it.
        assert!(!under_folder(&rows, 0, holds));
        assert!(under_folder(&rows, 2, holds));
        assert!(under_folder(&rows, 3, holds));
        // A loose tab after a folder's tabs is not in it.
        assert!(!under_folder(&rows, 4, holds));
        assert!(!under_folder(&rows, 1, holds));
    }

    #[test]
    fn a_word_found_only_in_the_path_is_why_it_shows() {
        let texts = ["build logs", "kennel", ""];
        let path = "~/Coding/kennel/desktop";
        // "desk" is only in the path; "logs" is in the name, "kennel" in
        // the folder (and the path), so neither needs the path to say it.
        assert_eq!(in_path_only(&["desk", "logs"], &texts, path), ["desk"]);
        assert!(in_path_only(&["kennel", "logs"], &texts, path).is_empty());
        assert!(in_path_only(&["zebra"], &texts, path).is_empty());
    }

    // The switcher with 500 tabs: ranking them all for a query, then the
    // path reasons of every row, as if all were in view. Prints the time.
    #[test]
    #[ignore]
    fn switcher_bench() {
        let names = ["api", "billing", "charts", "docs", "infra", "mobile", "web"];
        let rows: Vec<(Row, Vec<String>)> = (0..500)
            .map(|i| {
                let name = format!("{} task {i}", names[i % names.len()]);
                let folder = format!("folder {}", i % 20);
                let path = format!("~/code/{}-service/src/part{}", names[(i / 7) % 7], i % 13);
                (Row::Tab(i), vec![name, folder, path])
            })
            .collect();
        let start = std::time::Instant::now();
        let runs = 50;
        for _ in 0..runs {
            for query in ["bil", "service src", "zz", "web part1"] {
                let ranked = ranked(&rows, query, &[]);
                let words: Vec<&str> = query.split_whitespace().collect();
                for row in ranked {
                    let Row::Tab(i) = row else { continue };
                    let texts = &rows[i].1;
                    let _ = in_path_only(&words, &[&texts[0], &texts[1]], &texts[2]);
                }
            }
        }
        let each = start.elapsed() / (runs * 4);
        println!("500 tabs: {each:?} a query, ranked and every row's path reason");
    }

    #[test]
    fn a_path_shows_only_when_it_tells_tabs_apart() {
        let other = |p: &str| vec![p.to_string()];
        assert!(!telling("~/Coding/kennel", &[]));
        assert!(!telling("~/Coding/kennel", &other("~/Coding/kennel")));
        assert!(telling("~/Coding/kennel", &other("~/Coding/site")));
        assert!(!telling("~", &other("~/Coding/site")));
    }
}
