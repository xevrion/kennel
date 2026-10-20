use std::ops::Range;
use std::time::Instant;

use gpui_kit::assets::IconNamed;
use gpui_kit::component::IconName;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use kennel::paths::tilde;

use super::controls::{
    Tone, accent_bar, action_hint, badge, empty_state, hint, icon, keycap, start,
};
use super::marks::{self, Shape};
use super::overlay::{
    LIST_PAD, MARK, MARK_GAP, emphasized, join, palette_empty, palette_footer, palette_list,
    search_row, switcher_width,
};
use super::sidebar::Row;
use super::style::px;
use super::style::{H_LIST_ROW, INSET_X, R_SM, S6, S8, S12, Type, TypeExt};
use super::theme::{self, MONO_12, Tokens};
use super::workspace::{Overlay, Workspace};
use crate::keys;

const ROW: f32 = H_LIST_ROW;
const MAX_ROWS: usize = 10;
// The share of a row the path takes, at its right end.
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
    selected: usize,
    // Sidebar rows, best match first.
    matches: Vec<Row>,
    scroll: UniformListScrollHandle,
    _changes: Subscription,
}

impl Switcher {
    pub fn new(window: &mut Window, cx: &mut Context<Workspace>) -> Switcher {
        let query = cx.new(|cx| InputState::new(window, cx).placeholder("Go to a tab or folder"));
        let changes = cx.subscribe(&query, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.refilter_switcher(cx);
                cx.notify();
            }
        });
        Switcher {
            query,
            selected: 0,
            matches: Vec::new(),
            scroll: UniformListScrollHandle::new(),
            _changes: changes,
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
        let candidates = self.candidates();
        let Some(Overlay::Switcher(switcher)) = &mut self.overlay else {
            return;
        };
        let query = switcher.query.read(cx).value().to_string();
        switcher.matches = ranked(&candidates, &query);
        // With nothing typed the list opens on a folder's header; enter is
        // more likely meant for the first tab under it.
        switcher.selected = match query.trim().is_empty() {
            true => switcher
                .matches
                .iter()
                .position(|row| matches!(row, Row::Tab(_)))
                .unwrap_or(0),
            false => 0,
        };
        switcher.scroll.scroll_to_item(0, ScrollStrategy::Top);
    }

    // Every folder that holds a tab, each followed by its tabs, then the tabs
    // in no folder: the sidebar's order. Each comes with the texts a query
    // can match: its name, then its folder's name and its path.
    fn candidates(&self) -> Vec<(Row, Vec<String>)> {
        let home = &self.kennel.home;
        let tab = |i: usize, folder: &str| {
            let t = &self.kennel.tabs[i];
            let texts = vec![t.name(), folder.to_string(), tilde(&t.spec.cwd, home)];
            (Row::Tab(i), texts)
        };
        let mut out = Vec::new();
        for (f, folder) in self.kennel.folders.iter().enumerate() {
            let inside: Vec<usize> = (0..self.kennel.tabs.len())
                .filter(|&i| self.kennel.tabs[i].spec.folder.as_deref() == Some(folder.id.as_str()))
                .collect();
            if inside.is_empty() {
                continue;
            }
            out.push((Row::Folder(f), vec![folder.name.clone()]));
            out.extend(inside.into_iter().map(|i| tab(i, &folder.name)));
        }
        let loose =
            (0..self.kennel.tabs.len()).filter(|&i| self.kennel.tabs[i].spec.folder.is_none());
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
        self.close_overlay(window, cx);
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
        let header = search_row(&switcher.query, [], &t);
        let body = if count > 0 {
            let list = uniform_list(
                "switcher",
                count,
                cx.processor(|this, range: Range<usize>, window, cx| {
                    this.switcher_rows(range, window, cx)
                }),
            );
            palette_list(list, &scroll, ROW * count.min(MAX_ROWS) as f32, &t)
        } else if self.kennel.tabs.is_empty() {
            let empty = empty_state(
                IconName::Plus.path(),
                "No tabs yet",
                "Open one to jump between them",
                &t,
            )
            .children(
                action_hint("new-tab", "New tab", &t).map(|hint| div().mt(px(S12)).child(hint)),
            );
            palette_empty(empty, &t)
        } else {
            let title = format!("Nothing matches “{query}”");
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
                .flex()
                .flex_none()
                .items_center()
                .gap(px(S6))
                .typ(Type::Small)
                .text_color(t.text_muted)
                .child(keycap(&key, &t))
                .child("Needs you")
                .child(badge(needing.to_string(), Tone::Warn, &t))
        });
        let enter = switcher
            .matches
            .get(switcher.selected)
            .map(|row| match row {
                Row::Tab(_) => "Go to tab",
                Row::Folder(_) => "Open folder",
            });
        let hints = needs_you
            .into_iter()
            .chain(enter.map(|label| hint("enter", label, &t)))
            .chain([hint("esc", "Close", &t)])
            .map(IntoElement::into_any_element);
        let footer = palette_footer(tally, hints, &t);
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
        let Some(Overlay::Switcher(switcher)) = &self.overlay else {
            return Vec::new();
        };
        let row_width = switcher_width(window) - px(2. * (LIST_PAD + INSET_X));
        let path_width = row_width * PATH_SHARE;
        let path_chars = (path_width / px(MONO_12)).floor().max(6.) as usize;
        let query = switcher.query.read(cx).value().to_lowercase();
        let words: Vec<&str> = query.split_whitespace().collect();
        // The row under the pointer is the selected one, so a press deepens
        // the selected fill.
        let pressed = t.selected_hover;
        range
            .filter_map(|ix| {
                let row = *switcher.matches.get(ix)?;
                let selected = ix == switcher.selected;
                let look = Look {
                    selected,
                    path_width,
                    path_chars,
                    words: &words,
                };
                let body = self.switcher_row(row, look, &t)?;
                Some(
                    body.id(("switch", ix))
                        .active(move |s| s.bg(pressed))
                        .on_mouse_move(cx.listener(move |this, _, _, cx| {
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

    // A tab reads like its sidebar row: status, name, folder, path. A folder
    // reads as its name and how many tabs it holds.
    fn switcher_row(&self, row: Row, look: Look, t: &Tokens) -> Option<Div> {
        let (mark, name, weight, tag, path) = match row {
            Row::Tab(i) => {
                let tab = self.kennel.tabs.get(i)?;
                let folder = tab.spec.folder.as_deref();
                let tag = folder
                    .and_then(|id| self.kennel.folder(id))
                    .map(|f| badge(f.name.clone(), Tone::Neutral, t).max_w(px(TAG_MAX)));
                let path = start(&tilde(&tab.spec.cwd, &self.kennel.home), look.path_chars);
                let mark = marks::status(Shape::of(tab), t);
                (mark, tab.name(), Type::Body, tag, Some(path))
            }
            Row::Folder(f) => {
                let folder = self.kennel.folders.get(f)?;
                let held = self.kennel.in_folder(&folder.id).count();
                let mark = icon(IconName::Folder.path(), MARK, t.text_muted).into_any_element();
                let tag = badge(counted(held, "tab"), Tone::Neutral, t);
                (mark, folder.name.clone(), Type::BodyStrong, Some(tag), None)
            }
        };
        // The tab you are on says so, as the picker's open sessions do.
        let current = (row == Row::Tab(self.kennel.active)).then(|| {
            div()
                .flex_none()
                .typ(Type::Small)
                .text_color(t.text_muted)
                .child("Current")
        });
        let marks = join(
            look.words
                .iter()
                .filter_map(|word| fuzzy_marks(word, &name))
                .flatten()
                .collect(),
        );
        Some(
            div()
                .relative()
                .flex()
                .items_center()
                .gap(px(MARK_GAP))
                .w_full()
                .h(px(ROW))
                .px(px(INSET_X))
                .rounded(px(R_SM))
                .cursor_pointer()
                .when(look.selected, |el| {
                    el.bg(t.selected).child(accent_bar(ROW, t))
                })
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
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .typ(weight)
                                .text_color(t.text_primary)
                                .child(emphasized(name, marks, Some(t.accent_text))),
                        )
                        .children(tag.map(|tag| tag.overflow_hidden()))
                        .children(current),
                )
                .children(path.map(|path| {
                    div()
                        .flex()
                        .flex_none()
                        .justify_end()
                        .w(look.path_width)
                        .whitespace_nowrap()
                        .overflow_hidden()
                        .typ(Type::Mono)
                        .text_color(t.text_muted)
                        .child(path)
                })),
        )
    }
}

// How the rows in view are drawn.
#[derive(Clone, Copy)]
struct Look<'a> {
    selected: bool,
    path_width: Pixels,
    path_chars: usize,
    // The query's words, lowercase, to set in bold where they matched.
    words: &'a [&'a str],
}

// "1 tab", "3 tabs".
fn counted(n: usize, what: &str) -> String {
    if n == 1 {
        format!("1 {what}")
    } else {
        format!("{n} {what}s")
    }
}

// The candidates every word of the query matches, best first; ties keep the
// sidebar's order. Each word has to be found in one of a candidate's texts,
// and the first text is its own name.
fn ranked(candidates: &[(Row, Vec<String>)], query: &str) -> Vec<Row> {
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
    scored.sort_by_key(|&(score, _)| std::cmp::Reverse(score));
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
    use super::{Row, fuzzy, fuzzy_marks, ranked};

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
        assert_eq!(ranked(&candidates(), ""), all);
        assert_eq!(ranked(&candidates(), "   "), all);
    }

    #[test]
    fn names_beat_folders_and_paths() {
        // Tied on their names, so in sidebar order.
        assert_eq!(
            ranked(&candidates(), "launch"),
            [Row::Folder(1), Row::Tab(2)]
        );
        assert_eq!(ranked(&candidates(), "dapp"), [Row::Tab(1)]);
        assert_eq!(ranked(&candidates(), "scr"), [Row::Tab(3)]);
    }

    #[test]
    fn every_word_has_to_match_somewhere() {
        // "kennel" is the folder, "logs" the name.
        assert_eq!(ranked(&candidates(), "kennel logs"), [Row::Tab(0)]);
        assert!(ranked(&candidates(), "kennel zebra").is_empty());
    }
}
