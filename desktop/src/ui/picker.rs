use std::ops::Range;
use std::path::Path;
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

use super::controls::{accent_bar, bare_input, hint, icon, middle, start};
use super::marks;
use super::theme::{self, MONO, MONO_12, Tokens};
use super::workspace::{Overlay, Workspace};
use crate::app::{Confirm, Kennel};

const ROW: f32 = 36.;
const MAX_ROWS: usize = 12;
// Between the path column and the live or open tag after it.
const PATH_GAP: f32 = 8.;

// One row of the picker. The headings only show when there are closed tabs
// to list, and the selection steps over them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Item {
    Heading(&'static str),
    // An index into Kennel::closed.
    Closed(usize),
    // An index into Workspace::sessions.
    Session(usize),
}

impl Item {
    fn selectable(self) -> bool {
        !matches!(self, Item::Heading(_))
    }
}

// The row the highlight is on, to find it again once the list changes.
pub(super) enum Keep {
    Closed(usize),
    Session(String),
}

// The session picker, as a command palette over every claude and codex
// session on disk, with the tabs closed lately on top. It opens with those
// and fills in the sessions from a background scan.
pub struct Picker {
    pub query: Entity<InputState>,
    selected: usize,
    // Recomputed when the query or the list changes.
    matches: Vec<Item>,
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
        self.select(stepped(&self.matches, self.selected, step));
    }

    fn select(&mut self, index: usize) {
        self.selected = index;
        // A heading right above the first row scrolls into view with it.
        let shown = match index.checked_sub(1) {
            Some(above) if !self.matches[above].selectable() => above,
            _ => index,
        };
        self.scroll.scroll_to_item(shown, ScrollStrategy::Nearest);
    }

    fn selected(&self) -> Option<Item> {
        self.matches
            .get(self.selected)
            .copied()
            .filter(|i| i.selectable())
    }
}

// The row `step` rows away from `from`, kept inside the list. Landing on a
// heading goes on past it, or back the other way at the top.
fn stepped(items: &[Item], from: usize, step: isize) -> usize {
    let Some(last) = items.len().checked_sub(1) else {
        return 0;
    };
    let at = (from as isize + step).clamp(0, last as isize) as usize;
    let ok = |&i: &usize| items[i].selectable();
    let (ahead, behind) = if step < 0 {
        ((0..=at).rev().find(ok), (at..=last).find(ok))
    } else {
        ((at..=last).find(ok), (0..at).rev().find(ok))
    };
    ahead.or(behind).unwrap_or(from)
}

// `at` if a row can be selected there, else the first one that can.
fn first_selectable(items: &[Item], at: usize) -> usize {
    if items.get(at).is_some_and(|i| i.selectable()) {
        return at;
    }
    items.iter().position(|i| i.selectable()).unwrap_or(0)
}

impl Workspace {
    pub(super) fn scan(&mut self, cx: &mut Context<Workspace>) {
        if self.scanning {
            return;
        }
        self.scanning = true;
        let accounts = self.kennel.accounts();
        cx.spawn(async move |this, cx| {
            let list = cx
                .background_spawn(async move { sessions::scan(&accounts) })
                .await;
            let _ = this.update(cx, |this, cx| {
                // The highlight stays on its row while the rows under it move.
                let kept = this.highlighted();
                this.scanning = false;
                this.sessions = Some(list);
                this.refilter(kept, cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn highlighted(&self) -> Option<Keep> {
        let Some(Overlay::Picker(picker)) = &self.overlay else {
            return None;
        };
        match picker.selected()? {
            Item::Closed(at) => Some(Keep::Closed(at)),
            Item::Session(i) => Some(Keep::Session(self.sessions.as_ref()?.get(i)?.id.clone())),
            Item::Heading(_) => None,
        }
    }

    // Selects the row `keep` names if it still matches, else the first.
    pub(super) fn refilter(&mut self, keep: Option<Keep>, cx: &App) {
        let Some(Overlay::Picker(picker)) = &mut self.overlay else {
            return;
        };
        let list = self.sessions.as_deref().unwrap_or_default();
        picker.matches = filter(list, &self.kennel, &picker.query(cx));
        let index = keep
            .and_then(|keep| {
                picker.matches.iter().position(|&item| match (&keep, item) {
                    (Keep::Closed(a), Item::Closed(b)) => *a == b,
                    (Keep::Session(id), Item::Session(i)) => list[i].id == *id,
                    _ => false,
                })
            })
            .unwrap_or(0);
        picker.select(first_selectable(&picker.matches, index));
    }

    pub(super) fn submit_picker(
        &mut self,
        picker: Picker,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let list = self.sessions.as_deref().unwrap_or_default();
        let session = match picker.selected() {
            Some(Item::Closed(at)) => {
                self.close_overlay(window, cx);
                self.reopen_closed(at, window, cx);
                return;
            }
            Some(Item::Session(i)) => list.get(i).cloned(),
            _ => None,
        };
        let Some(session) = session else {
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
        let found = picker.matches.iter().filter(|i| i.selectable()).count();
        let query = picker.query(cx);
        let selected = picker.selected();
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
                    .child(found.to_string())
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
        let cwd = match selected {
            Some(Item::Closed(at)) => self.kennel.closed.get(at).map(|c| &c.tab.cwd),
            Some(Item::Session(i)) => self
                .sessions
                .as_ref()
                .and_then(|s| s.get(i))
                .map(|s| &s.cwd),
            _ => None,
        };
        let path = cwd
            .map(|cwd| tilde(cwd, &self.kennel.home))
            .unwrap_or_default();
        let open = if matches!(selected, Some(Item::Closed(_))) {
            "reopen"
        } else {
            "open"
        };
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
            .when(selected.is_some(), |el| el.child(hint("enter", open, &t)))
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
        let home = &self.kennel.home;
        range
            .filter_map(|ix| {
                let selected = ix == picker.selected;
                let row = match *picker.matches.get(ix)? {
                    Item::Heading(title) => return Some(heading(title, &t).into_any_element()),
                    Item::Closed(at) => {
                        let closed = self.kennel.closed.get(at)?;
                        let open = closed.tab.session.as_deref();
                        let open = open.and_then(|id| self.kennel.with_session(id));
                        Row {
                            label: closed.name(),
                            mark: marks::tab(&closed.tab, &self.kennel.agents, t.text_muted)
                                .into_any_element(),
                            path: middle(&tilde(&closed.tab.cwd, home), path_chars),
                            tag: open.map(|_| "open"),
                            age: age(closed.closed_at(), now),
                            selected,
                        }
                    }
                    Item::Session(i) => {
                        let session = list.get(i)?;
                        Row {
                            label: self.kennel.label(session).to_string(),
                            mark: marks::provider(session.provider, t.text_muted)
                                .into_any_element(),
                            path: middle(&tilde(&session.cwd, home), path_chars),
                            tag: tag(session, &self.kennel),
                            age: age(session.modified, now),
                            selected,
                        }
                    }
                };
                Some(
                    row.render(&t)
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

// A section's name, as tall as a row: the list needs every row the same
// height, so the words sit at the bottom, next to the rows they name.
fn heading(title: &'static str, t: &Tokens) -> Div {
    div()
        .flex()
        .items_end()
        .w_full()
        .h(px(ROW))
        .px(px(12.))
        .pb(px(6.))
        .text_size(px(11.))
        .line_height(px(14.))
        .text_color(t.text_muted)
        .child(title)
}

struct Row {
    label: String,
    mark: AnyElement,
    path: String,
    tag: Option<&'static str>,
    age: String,
    selected: bool,
}

impl Row {
    fn render(self, t: &Tokens) -> Div {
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
                    .child(self.mark)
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
                            .child(self.label),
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

// Every word of the query has to appear in the title, the folder or the
// provider; no fuzzy matching, so results never surprise. Closed tabs that
// match come first, under their own heading, and a session listed there is
// not listed again below.
fn filter(list: &[Session], kennel: &Kennel, query: &str) -> Vec<Item> {
    let words: Vec<String> = query
        .to_lowercase()
        .split_whitespace()
        .map(String::from)
        .collect();
    let fits = |label: &str, cwd: &Path, program: &str| {
        let hay = format!(
            "{} {} {}",
            label.to_lowercase(),
            tilde(cwd, &kennel.home).to_lowercase(),
            program.to_lowercase()
        );
        words.iter().all(|w| hay.contains(w.as_str()))
    };
    // A closed tab matches on its own name and its session's title both: a
    // renamed tab is still found by the title its plain session row shows.
    let closed: Vec<usize> = (0..kennel.closed.len())
        .filter(|&i| {
            let c = &kennel.closed[i];
            let label = format!("{} {}", c.name(), c.title.as_deref().unwrap_or(""));
            fits(&label, &c.tab.cwd, c.tab.label())
        })
        .collect();
    let listed: Vec<&str> = closed
        .iter()
        .filter_map(|&i| kennel.closed[i].tab.session.as_deref())
        .collect();
    let sessions = (0..list.len()).filter(|&i| {
        let s = &list[i];
        !listed.contains(&s.id.as_str()) && fits(kennel.label(s), &s.cwd, s.provider.label())
    });
    if closed.is_empty() {
        return sessions.map(Item::Session).collect();
    }
    let mut items = vec![Item::Heading("recently closed")];
    items.extend(closed.into_iter().map(Item::Closed));
    let sessions: Vec<Item> = sessions.map(Item::Session).collect();
    if !sessions.is_empty() {
        items.push(Item::Heading("sessions"));
        items.extend(sessions);
    }
    items
}

#[cfg(test)]
mod tests {
    // Not super::*: gpui_kit's glob brings in a `test` macro that shadows
    // the built-in one.
    use super::{Item, filter, first_selectable, stepped};
    use crate::app::Kennel;
    use kennel::closed::{self, Closed};
    use kennel::provider::Provider;
    use kennel::sessions::Session;
    use kennel::state::TabSpec;
    use std::time::SystemTime;

    fn session(id: &str, title: &str) -> Session {
        Session {
            provider: Provider::Claude,
            id: id.into(),
            cwd: "/home/me/api".into(),
            title: title.into(),
            modified: SystemTime::now(),
            config: "/home/me/.claude".into(),
        }
    }

    #[test]
    fn closed_tabs_come_first_and_are_not_listed_twice() {
        let missing = "/nonexistent/kennel-state".into();
        let (mut k, _) = Kennel::load(missing, "/home/me".into(), "/".into());
        let list = [session("s1", "fix the parser"), session("s2", "write docs")];
        assert_eq!(filter(&list, &k, ""), [Item::Session(0), Item::Session(1)]);
        let tab = TabSpec {
            name: None,
            cwd: "/home/me/api".into(),
            provider: Provider::Claude,
            session: Some("s1".into()),
            folder: None,
            agent: None,
        };
        let title = Some("fix the parser".into());
        closed::remember(&mut k.closed, Closed::new(tab, title));
        assert_eq!(
            filter(&list, &k, ""),
            [
                Item::Heading("recently closed"),
                Item::Closed(0),
                Item::Heading("sessions"),
                Item::Session(1),
            ]
        );
        assert_eq!(
            filter(&list, &k, "parser"),
            [Item::Heading("recently closed"), Item::Closed(0)]
        );
        // Only sessions match: no headings at all.
        assert_eq!(filter(&list, &k, "docs"), [Item::Session(1)]);

        // Renamed, it is still found by its session's title, so the plain
        // session row never shows in its place.
        k.closed[0].tab.name = Some("parser work".into());
        assert_eq!(
            filter(&list, &k, "fix the"),
            [Item::Heading("recently closed"), Item::Closed(0)]
        );
    }

    const LIST: [Item; 6] = [
        Item::Heading("recently closed"),
        Item::Closed(0),
        Item::Closed(1),
        Item::Heading("sessions"),
        Item::Session(0),
        Item::Session(1),
    ];

    #[test]
    fn stepping_skips_headings() {
        assert_eq!(stepped(&LIST, 2, 1), 4);
        assert_eq!(stepped(&LIST, 4, -1), 2);
        // Nothing above the first row: it stays.
        assert_eq!(stepped(&LIST, 1, -1), 1);
        // A page up from far below lands on the first row, not a heading.
        assert_eq!(stepped(&LIST, 5, -10), 1);
        assert_eq!(stepped(&LIST, 1, 10), 5);
        assert_eq!(stepped(&[], 0, 1), 0);
        let plain = [Item::Session(0), Item::Session(1)];
        assert_eq!(stepped(&plain, 0, 1), 1);
        assert_eq!(stepped(&plain, 1, 1), 1);
    }

    #[test]
    fn the_first_row_is_never_a_heading() {
        assert_eq!(first_selectable(&LIST, 0), 1);
        assert_eq!(first_selectable(&LIST, 4), 4);
        assert_eq!(first_selectable(&LIST, 3), 1);
        assert_eq!(first_selectable(&[], 0), 0);
    }
}
