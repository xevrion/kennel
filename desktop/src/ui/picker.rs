use std::ops::Range;
use std::time::SystemTime;

use gpui_kit::assets::IconNamed;
use gpui_kit::component::IconName;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use kennel::paths::tilde;
use kennel::sessions::{self, Session};
use kennel::text::age;

use super::controls::{accent_bar, bare_input, icon, keycap, middle, start};
use super::marks;
use super::theme::{self, MONO, MONO_12, Tokens};
use super::workspace::{Overlay, Workspace};
use crate::app::{Confirm, Kennel};

const ROW: f32 = 36.;
const MAX_ROWS: usize = 12;
// Between the path column and the live or open tag after it.
const PATH_GAP: f32 = 8.;

// The session picker, as a command palette over every claude and codex
// session on disk. It opens empty and fills in from a background scan.
pub struct Picker {
    pub query: Entity<InputState>,
    selected: usize,
    // Indexes into Workspace::sessions, recomputed when the query or the list changes.
    matches: Vec<usize>,
    scroll: UniformListScrollHandle,
    _changes: Subscription,
}

impl Picker {
    pub fn new(window: &mut Window, cx: &mut Context<Workspace>) -> Picker {
        let query =
            cx.new(|cx| InputState::new(window, cx).placeholder("search by title or folder"));
        let changes = cx.subscribe(&query, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.refilter(None, cx);
                cx.notify();
            }
        });
        Picker {
            query,
            selected: 0,
            matches: Vec::new(),
            scroll: UniformListScrollHandle::new(),
            _changes: changes,
        }
    }

    pub fn query(&self, cx: &App) -> String {
        self.query.read(cx).value().to_string()
    }

    pub fn step(&mut self, step: isize) {
        let last = self.matches.len().saturating_sub(1) as isize;
        self.select((self.selected as isize + step).clamp(0, last.max(0)) as usize);
    }

    fn select(&mut self, index: usize) {
        self.selected = index;
        self.scroll.scroll_to_item(index, ScrollStrategy::Nearest);
    }
}

impl Workspace {
    pub(super) fn scan(&mut self, cx: &mut Context<Workspace>) {
        if self.scanning {
            return;
        }
        self.scanning = true;
        let home = self.kennel.home.clone();
        cx.spawn(async move |this, cx| {
            let list = cx
                .background_spawn(async move { sessions::scan(&home) })
                .await;
            let _ = this.update(cx, |this, cx| {
                // The highlight stays on its session while the rows under it move.
                let kept = this.highlighted().map(|s| s.id.clone());
                this.scanning = false;
                this.sessions = Some(list);
                this.refilter(kept, cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn highlighted(&self) -> Option<&Session> {
        let Some(Overlay::Picker(picker)) = &self.overlay else {
            return None;
        };
        let i = *picker.matches.get(picker.selected)?;
        self.sessions.as_ref()?.get(i)
    }

    // Selects the session with id `keep` if it still matches, else the first.
    pub(super) fn refilter(&mut self, keep: Option<String>, cx: &App) {
        let Some(Overlay::Picker(picker)) = &mut self.overlay else {
            return;
        };
        let list = self.sessions.as_deref().unwrap_or_default();
        picker.matches = filter(list, &self.kennel, &picker.query(cx));
        let index = keep
            .and_then(|id| picker.matches.iter().position(|&i| list[i].id == id))
            .unwrap_or(0);
        picker.select(index);
    }

    pub(super) fn submit_picker(
        &mut self,
        picker: Picker,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let list = self.sessions.as_deref().unwrap_or_default();
        let Some(session) = picker
            .matches
            .get(picker.selected)
            .and_then(|&i| list.get(i))
            .cloned()
        else {
            self.overlay = Some(Overlay::Picker(picker));
            return;
        };
        // Probably still open in another terminal: two writers corrupt it.
        if self.kennel.with_session(&session.id).is_none() && session.is_live() {
            self.confirm(Confirm::OpenLive(session), window, cx);
            return;
        }
        self.close_overlay(window, cx);
        self.open(&session, window, cx);
    }

    pub(super) fn render_picker(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> AnyElement {
        let t = theme::tokens(cx).clone();
        let Some(Overlay::Picker(picker)) = &self.overlay else {
            return Empty.into_any_element();
        };
        let count = picker.matches.len();
        let query = picker.query(cx);
        let selected = picker.matches.get(picker.selected).copied();
        let scroll = picker.scroll.clone();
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
                    .child(bare_input(&picker.query, 15., 24.)),
            )
            .child(if self.scanning {
                marks::spinner(t.text_muted).into_any_element()
            } else {
                div()
                    .font_family(MONO)
                    .text_size(px(12.))
                    .text_color(t.text_muted)
                    .child(count.to_string())
                    .into_any_element()
            });
        let body = if count > 0 {
            let height = px(ROW * count.min(MAX_ROWS) as f32);
            let list = uniform_list(
                "sessions",
                count,
                cx.processor(|this, range: Range<usize>, window, cx| {
                    this.picker_rows(range, window, cx)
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
            self.picker_empty(&query, &t)
        };
        let path = selected
            .and_then(|i| self.sessions.as_ref()?.get(i))
            .map(|s| tilde(&s.cwd, &self.kennel.home))
            .unwrap_or_default();
        let width = px(680.).min(window.viewport_size().width - px(64.));
        let path_chars = ((width - px(280.)) / px(MONO_12)).floor().max(8.) as usize;
        let footer = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(16.))
            .h(px(36.))
            .px(px(16.))
            .border_t_1()
            .border_color(t.border)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .whitespace_nowrap()
                    .overflow_hidden()
                    .font_family(MONO)
                    .text_size(px(12.))
                    .text_color(t.text_muted)
                    .child(start(&path, path_chars)),
            )
            .when(count > 0, |el| el.child(hint("enter", "open", &t)))
            .child(hint("esc", "close", &t));
        div()
            .flex()
            .flex_col()
            .child(header)
            .child(body)
            .child(footer)
            .into_any_element()
    }

    fn picker_empty(&self, query: &str, t: &Tokens) -> AnyElement {
        let content = if self.sessions.is_none() {
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .text_color(t.text_muted)
                .child(marks::spinner(t.text_muted))
                .child("reading sessions")
        } else if query.trim().is_empty() {
            div()
                .text_color(t.text_secondary)
                .child("no claude or codex sessions found")
        } else {
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(8.))
                .child(
                    div()
                        .text_color(t.text_secondary)
                        .child(format!("no sessions match “{}”", query.trim())),
                )
                .child(hint("esc", "clear", t))
        };
        div()
            .flex()
            .items_center()
            .justify_center()
            .h(px(120.))
            .child(content)
            .into_any_element()
    }

    fn picker_rows(
        &mut self,
        range: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> Vec<AnyElement> {
        let t = theme::tokens(cx).clone();
        let Some(Overlay::Picker(picker)) = &self.overlay else {
            return Vec::new();
        };
        let list = self.sessions.as_deref().unwrap_or_default();
        let width = px(680.).min(window.viewport_size().width - px(64.));
        let path_chars = ((width * 0.42 - px(84. + PATH_GAP)) / px(MONO_12))
            .floor()
            .max(6.) as usize;
        let now = SystemTime::now();
        range
            .filter_map(|ix| {
                let session = list.get(*picker.matches.get(ix)?)?;
                let row = Row {
                    label: self.kennel.label(session),
                    path: middle(&tilde(&session.cwd, &self.kennel.home), path_chars),
                    tag: tag(session, &self.kennel),
                    age: age(session.modified, now),
                    selected: ix == picker.selected,
                };
                Some(
                    row.render(session, &t)
                        .id(("session", ix))
                        .on_mouse_move(cx.listener(move |this, _, _, cx| {
                            if let Some(Overlay::Picker(picker)) = &mut this.overlay
                                && picker.selected != ix
                            {
                                picker.selected = ix;
                                cx.notify();
                            }
                        }))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            if let Some(Overlay::Picker(mut picker)) = this.overlay.take() {
                                picker.selected = ix;
                                this.submit_picker(picker, window, cx);
                            }
                        }))
                        .into_any_element(),
                )
            })
            .collect()
    }
}

struct Row<'a> {
    label: &'a str,
    path: String,
    tag: Option<&'static str>,
    age: String,
    selected: bool,
}

impl Row<'_> {
    fn render(self, session: &Session, t: &Tokens) -> Div {
        let tag = self.tag.map(|tag| {
            let live = tag == "live";
            div()
                .text_size(px(11.))
                .font_weight(if live {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::NORMAL
                })
                .text_color(if live { t.warn } else { t.text_muted })
                .child(tag)
        });
        div()
            .relative()
            .flex()
            .items_center()
            .w_full()
            .h(px(ROW))
            .when(self.selected, |el| {
                el.bg(t.selected).child(accent_bar(ROW, t))
            })
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(10.))
                    .w(relative(0.58))
                    .pl(px(12.))
                    .pr(px(12.))
                    .child(marks::provider(session.provider, t.text_muted))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_color(if self.selected {
                                t.text_primary
                            } else {
                                t.text_secondary
                            })
                            .when(self.selected, |el| el.font_weight(FontWeight::MEDIUM))
                            .child(self.label.to_string()),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .whitespace_nowrap()
                    .overflow_hidden()
                    .pr(px(PATH_GAP))
                    .font_family(MONO)
                    .text_size(px(12.))
                    .text_color(t.text_muted)
                    .child(self.path),
            )
            .child(div().flex_none().w(px(40.)).pl(px(4.)).children(tag))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .justify_end()
                    .w(px(32.))
                    .mr(px(12.))
                    .font_family(MONO)
                    .text_size(px(12.))
                    .text_color(t.text_muted)
                    .child(self.age),
            )
    }
}

// "live" warns that another terminal is probably writing the session; "open"
// says kennel already has a tab for it.
fn tag(session: &Session, kennel: &Kennel) -> Option<&'static str> {
    if kennel.with_session(&session.id).is_some() {
        Some("open")
    } else if session.is_live() {
        Some("live")
    } else {
        None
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

// Every word of the query has to appear in the title, the folder or the
// provider; no fuzzy matching, so results never surprise.
fn filter(list: &[Session], kennel: &Kennel, query: &str) -> Vec<usize> {
    let words: Vec<String> = query
        .to_lowercase()
        .split_whitespace()
        .map(String::from)
        .collect();
    (0..list.len())
        .filter(|&i| {
            let s = &list[i];
            let hay = format!(
                "{} {} {}",
                kennel.label(s).to_lowercase(),
                tilde(&s.cwd, &kennel.home).to_lowercase(),
                s.provider.label()
            );
            words.iter().all(|w| hay.contains(w.as_str()))
        })
        .collect()
}
