use std::ops::Range;

use gpui_kit::assets::IconNamed;
use gpui_kit::component::IconName;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use kennel::paths::tilde;

use super::controls::{accent_bar, bare_input, icon, keycap, middle};
use super::marks::{self, Shape};
use super::sidebar::Row;
use super::theme::{self, MONO, MONO_12, Tokens};
use super::workspace::{Overlay, Workspace};

const ROW: f32 = 36.;
const MAX_ROWS: usize = 10;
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
        let query = cx.new(|cx| InputState::new(window, cx).placeholder("go to a tab or folder"));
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
        switcher.selected = 0;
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
                if folder.collapsed {
                    self.kennel.toggle_folder(&folder.id);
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
        }
    }

    pub(super) fn render_switcher(&mut self, cx: &mut Context<Workspace>) -> AnyElement {
        let t = theme::tokens(cx).clone();
        let Some(Overlay::Switcher(switcher)) = &self.overlay else {
            return Empty.into_any_element();
        };
        let count = switcher.matches.len();
        let scroll = switcher.scroll.clone();
        let header = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(12.))
            .h(px(48.))
            .px(px(16.))
            .border_b_1()
            .border_color(t.border)
            .child(icon(IconName::Search.path(), 16., t.text_muted))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(15.))
                    .child(bare_input(&switcher.query, 15., 24.)),
            );
        let body = if count > 0 {
            let height = px(ROW * count.min(MAX_ROWS) as f32);
            let list = uniform_list(
                "switcher",
                count,
                cx.processor(|this, range: Range<usize>, window, cx| {
                    this.switcher_rows(range, window, cx)
                }),
            )
            .track_scroll(&scroll)
            .h(height);
            div()
                .relative()
                .h(height)
                .child(list)
                .vertical_scrollbar(&scroll)
                .into_any_element()
        } else {
            let text = if self.kennel.tabs.is_empty() {
                "no tabs yet"
            } else {
                "no tab or folder matches"
            };
            div()
                .flex()
                .items_center()
                .justify_center()
                .h(px(96.))
                .text_color(t.text_secondary)
                .child(text)
                .into_any_element()
        };
        let footer = div()
            .flex()
            .flex_none()
            .items_center()
            .justify_end()
            .gap(px(16.))
            .h(px(36.))
            .px(px(16.))
            .border_t_1()
            .border_color(t.border)
            .when(count > 0, |el| el.child(hint("enter", "go", &t)))
            .child(hint("esc", "close", &t));
        div()
            .flex()
            .flex_col()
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
        let width = px(560.).min(window.viewport_size().width - px(64.));
        let path_chars = ((width * 0.4 - px(16.)) / px(MONO_12)).floor().max(6.) as usize;
        range
            .filter_map(|ix| {
                let row = *switcher.matches.get(ix)?;
                let selected = ix == switcher.selected;
                let body = self.switcher_row(row, selected, path_chars, &t)?;
                Some(
                    body.id(("switch", ix))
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
    // shows how many tabs it holds.
    fn switcher_row(&self, row: Row, selected: bool, path_chars: usize, t: &Tokens) -> Option<Div> {
        let (mark, name, folder, path) = match row {
            Row::Tab(i) => {
                let tab = self.kennel.tabs.get(i)?;
                let folder = tab
                    .spec
                    .folder
                    .as_deref()
                    .and_then(|id| self.kennel.folder(id))
                    .map(|f| f.name.clone());
                let path = middle(&tilde(&tab.spec.cwd, &self.kennel.home), path_chars);
                (marks::status(Shape::of(tab), t), tab.name(), folder, path)
            }
            Row::Folder(f) => {
                let folder = self.kennel.folders.get(f)?;
                let held = self.kennel.in_folder(&folder.id).count();
                let mark = icon(IconName::Folder.path(), 14., t.text_muted).into_any_element();
                let tabs = if held == 1 {
                    "1 tab".to_string()
                } else {
                    format!("{held} tabs")
                };
                (mark, folder.name.clone(), None, tabs)
            }
        };
        Some(
            div()
                .relative()
                .flex()
                .items_center()
                .gap(px(10.))
                .w_full()
                .h(px(ROW))
                .px(px(14.))
                .when(selected, |el| el.bg(t.selected).child(accent_bar(ROW, t)))
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .justify_center()
                        .w(px(14.))
                        .child(mark),
                )
                .child(
                    div()
                        .flex_none()
                        .max_w(relative(0.45))
                        .truncate()
                        .text_color(if selected {
                            t.text_primary
                        } else {
                            t.text_secondary
                        })
                        .when(selected, |el| el.font_weight(FontWeight::MEDIUM))
                        .child(name),
                )
                .children(folder.map(|name| {
                    div()
                        .flex_none()
                        .max_w(relative(0.2))
                        .truncate()
                        .text_size(px(12.))
                        .text_color(t.text_muted)
                        .child(name)
                }))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .justify_end()
                        .whitespace_nowrap()
                        .overflow_hidden()
                        .font_family(MONO)
                        .text_size(px(12.))
                        .text_color(t.text_muted)
                        .child(path),
                ),
        )
    }
}

fn hint(key: &str, text: &'static str, t: &Tokens) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(6.))
        .text_size(px(12.))
        .text_color(t.text_muted)
        .child(keycap(key, t))
        .child(text)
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
fn fuzzy(word: &str, text: &str) -> Option<i32> {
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

#[cfg(test)]
mod tests {
    // Not super::*: gpui_kit's glob brings in a `test` macro that shadows
    // the built-in one.
    use super::{Row, fuzzy, ranked};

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
