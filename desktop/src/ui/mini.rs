//! The mini window: a small window, above other apps' where the system
//! lets it, that lists the tabs that matter right now, from every
//! workspace: waiting on you, working, and finished while you looked
//! elsewhere. A click on a row brings kennel
//! up on that tab. docs/design/mini-window.md says why it is a window of its
//! own and what each system does with it (platform/*/window.rs,
//! `mini_options`).
//!
//! It redraws only when what it lists changes: the model is rebuilt when the
//! workspace changes and kept only when it differs, as the tray's is, and
//! the spinner steps only while a listed tab works.

use std::rc::Rc;

use gpui_kit::assets::IconNamed;
use gpui_kit::component::IconName;
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use kennel::term::Activity;

use super::controls::{
    action_tooltip, icon_button, row as list_row, tooltip, tooltip_delay, washed_row,
};
use super::marks::{self, Shape};
use super::motion;
use super::style::px;
use super::style::{
    H_MINI_HEADER, H_MINI_ROW, R_SM, S2, S4, S6, S8, S16, Type, TypeExt, W_MINI, mini_height,
};
use super::tab_row::{LINE_2, status_slot};
use super::theme::{self, Tokens};
use super::workspace::Workspace;
use crate::app::{Kennel, Tab};
use crate::placement::{self, MiniSaved};

// What the window is called where a title shows: Linux's window rules match
// it.
pub const TITLE: &str = "kennel mini";

// Its key context. Only its own key works here: where it takes the keys
// (Linux, opened from the tray), the same key hides it again.
pub const MINI: &str = "Mini";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Waiting,
    Working,
    Finished,
}

// One tab, as its row shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub tab: u64,
    pub kind: Kind,
    pub name: String,
    // Under the name: what it asks, else what it does.
    pub detail: String,
    // Its share of its account's 5-hour window once that is worth a look
    // ("~42%"), or "Braked" with true, as on its sidebar row.
    pub share: Option<(String, bool)>,
    // The workspace it is in, while there is more than one.
    pub space: Option<String>,
    // The account it runs on, when that is not kennel's own.
    pub account: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Model {
    pub rows: Vec<Row>,
    // Running tabs, for "All quiet" to say how many.
    pub awake: usize,
}

impl Model {
    // The header's line: "2 waiting · 1 working", or "All quiet".
    pub fn summary(&self) -> String {
        let count = |kind| self.rows.iter().filter(|r| r.kind == kind).count();
        let parts: Vec<String> = [
            (Kind::Waiting, "waiting"),
            (Kind::Working, "working"),
            (Kind::Finished, "finished"),
        ]
        .into_iter()
        .map(|(kind, word)| (count(kind), word))
        .filter(|(n, _)| *n > 0)
        .map(|(n, word)| format!("{n} {word}"))
        .collect();
        if parts.is_empty() {
            "All quiet".into()
        } else {
            parts.join(" · ")
        }
    }

    // Under "All quiet".
    pub fn quiet_line(&self) -> String {
        match self.awake {
            0 => "No tabs awake".into(),
            1 => "1 tab awake, nothing needs you".into(),
            n => format!("{n} tabs awake, nothing needs you"),
        }
    }

    fn spins(&self) -> bool {
        self.rows.iter().any(|r| r.kind == Kind::Working)
    }
}

// Waiting on you, longest wait first, and finished, oldest first, as alt+u
// visits them (snoozed tabs neither), with the working tabs between, in
// the order the tabs were made.
pub fn model(kennel: &Kennel, share: impl Fn(&Tab) -> Option<(String, bool)>) -> Model {
    let several = kennel.spaces.len() > 1;
    let row = |index: usize, kind: Kind| {
        let tab = &kennel.tabs[index];
        let detail = match kind {
            Kind::Waiting => tab
                .asked
                .as_ref()
                .map_or_else(|| Shape::Waiting.label().to_string(), |a| a.row.clone()),
            Kind::Working => Shape::Working.label().to_string(),
            Kind::Finished => "Finished".to_string(),
        };
        Row {
            tab: tab.id,
            kind,
            name: tab.name(),
            detail,
            share: share(tab),
            space: several
                .then(|| kennel.spaces.get(kennel.space_of(index)))
                .flatten()
                .map(|s| s.name.clone()),
            account: kennel.tab_account(tab).filter(|a| !a.own).map(|a| a.name),
        }
    };
    let (waiting, finished): (Vec<usize>, Vec<usize>) = kennel
        .needing_you()
        .into_iter()
        .partition(|&index| kennel.tabs[index].activity == Activity::Blocked);
    let working = (0..kennel.tabs.len()).filter(|&i| Shape::of(&kennel.tabs[i]) == Shape::Working);
    let rows = (waiting.into_iter().map(|i| row(i, Kind::Waiting)))
        .chain(working.map(|i| row(i, Kind::Working)))
        .chain(finished.into_iter().map(|i| row(i, Kind::Finished)))
        .collect();
    Model {
        rows,
        awake: kennel.running_count(),
    }
}

fn of(workspace: &Workspace) -> Model {
    model(&workspace.kennel, |tab| workspace.share_row_mark(tab))
}

type Pick = Rc<dyn Fn(u64, &mut App)>;
type Close = Rc<dyn Fn(&mut App)>;

pub struct Mini {
    model: Model,
    // A click on a row, and on the close button, which then closes the
    // window itself: nothing else can while it is handling the click.
    pick: Pick,
    close: Close,
    // Steps the spinner while a listed tab works and motion is on.
    spin: Option<Task<()>>,
    scroll: ScrollHandle,
    // Holds the keys while the window has them, so its key works there.
    focus: FocusHandle,
    watching: Vec<Subscription>,
}

impl Mini {
    pub fn new(model: Model, pick: Pick, close: Close, cx: &mut Context<Mini>) -> Mini {
        // A theme picked or previewed in the main window shows here too.
        let tint = cx.observe_global::<Tokens>(|_, cx| cx.notify());
        Mini {
            model,
            pick,
            close,
            spin: None,
            scroll: ScrollHandle::new(),
            focus: cx.focus_handle(),
            watching: vec![tint],
        }
    }

    // Keeps what it shows current, notifying only when that changes, so the
    // workspace's own redraws (a spinner step, a terminal's output) cost
    // this window nothing.
    fn watch(&mut self, workspace: &Entity<Workspace>, cx: &mut Context<Mini>) {
        let watch = cx.observe(workspace, |this, workspace, cx| {
            this.show(of(workspace.read(cx)), cx);
        });
        self.watching.push(watch);
    }

    pub fn show(&mut self, model: Model, cx: &mut Context<Mini>) {
        if model != self.model {
            self.model = model;
            cx.notify();
        }
    }

    fn sync_spin(&mut self, calm: bool, cx: &mut Context<Mini>) {
        let wanted = !calm && self.model.spins();
        if wanted == self.spin.is_some() {
            return;
        }
        self.spin = wanted.then(|| {
            cx.spawn(async |this, cx| {
                loop {
                    cx.background_executor()
                        .timer(super::marks::next_step_in())
                        .await;
                    if this.update(cx, |_, cx| cx.notify()).is_err() {
                        break;
                    }
                }
            })
        });
    }

    // The window's top: what needs you, and the button that hides it. The
    // words start where the rows' marks do.
    fn header(&self, t: &Tokens, cx: &mut Context<Mini>) -> Div {
        let close = self.close.clone();
        // Nothing to say over "All quiet" below it.
        let summary = (!self.model.rows.is_empty()).then(|| {
            div()
                .min_w_0()
                .truncate()
                .typ(Type::Small)
                .font_weight(FontWeight::MEDIUM)
                .text_color(t.text_muted)
                .child(self.model.summary())
        });
        // Only the part with nothing to click drags: on Windows the system
        // takes every press in a drag area, the close button's too.
        let drag = div()
            .id("mini-drag")
            .flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .items_center()
            .pl(px(ROW_X))
            .window_control_area(WindowControlArea::Drag)
            .on_mouse_down(MouseButton::Left, |_, window, _| window.start_window_move())
            // The desktop's window menu, where Linux keeps "Always on top".
            .on_mouse_down(MouseButton::Right, |e, window, _| {
                if window.window_controls().window_menu {
                    window.show_window_menu(e.position);
                }
            })
            .children(summary);
        let label = "Hide Mini Window";
        div()
            .flex()
            .flex_none()
            .items_center()
            .h(px(H_MINI_HEADER))
            .pr(px(S2))
            .child(drag)
            .child(
                icon_button("mini-close", IconName::Close.path(), label, t)
                    .tooltip(action_tooltip(label, "mini-window"))
                    .tooltip_show_delay(tooltip_delay())
                    .on_click(cx.listener(move |_, _, window, cx| {
                        close(cx);
                        window.remove_window();
                    })),
            )
    }

    // Nothing waits, works or finished unseen: said once, in the middle.
    fn quiet(&self, t: &Tokens) -> Div {
        div()
            .flex()
            .flex_col()
            .flex_1()
            .items_center()
            .justify_center()
            .gap(px(S2))
            .px(px(S16))
            // The header's height again, so the words sit in the middle of
            // the window rather than of what is under the header.
            .pb(px(H_MINI_HEADER))
            .text_center()
            .child(
                div()
                    .typ(Type::Heading)
                    .text_color(t.text_primary)
                    .child("All quiet"),
            )
            .child(
                div()
                    .typ(Type::Prose)
                    .text_color(t.text_muted)
                    .child(self.model.quiet_line()),
            )
    }

    // A tab: its status mark and name, its share of the plan at the end,
    // and under the name what it waits on or does, with its workspace and
    // account after that.
    fn row(&self, row: &Row, calm: bool, t: &Tokens, cx: &mut Context<Mini>) -> Stateful<Div> {
        let mark = match row.kind {
            Kind::Waiting => marks::status(Shape::Waiting, t),
            // Reduced motion: the working dot sessions outside kennel get.
            Kind::Working if calm => marks::elsewhere(true, t).into_any_element(),
            Kind::Working => marks::status(Shape::Working, t),
            Kind::Finished => marks::unseen(t).into_any_element(),
        };
        let tags: Vec<&str> = [row.space.as_deref(), row.account.as_deref()]
            .into_iter()
            .flatten()
            .collect();
        let share = row.share.as_ref().map(|(text, braked)| {
            div()
                .flex_none()
                .typ(Type::Caption)
                .text_color(if *braked { t.warn_text } else { t.text_muted })
                .child(text.clone())
        });
        let tip = match tags.is_empty() {
            true => format!("{}: {}", row.name, row.detail),
            false => format!("{}: {} ({})", row.name, row.detail, tags.join(", ")),
        };
        let pick = self.pick.clone();
        let id = row.tab;
        let first = div()
            .flex()
            .items_center()
            .gap(px(S8))
            .h(px(Type::Body.metrics().1))
            .child(status_slot(mark))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .typ(Type::Body)
                    .text_color(t.text_primary)
                    .child(row.name.clone()),
            )
            .children(share);
        let second = div()
            .flex()
            .items_center()
            .gap(px(S8))
            .h(px(Type::Caption.metrics().1))
            .pl(px(LINE_2))
            .typ(Type::Caption)
            .text_color(t.text_muted)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(row.detail.clone()),
            )
            .when(!tags.is_empty(), |el| {
                el.child(
                    div()
                        .flex_none()
                        .max_w(px(W_MINI / 3.))
                        .truncate()
                        .child(tags.join(" · ")),
                )
            });
        // A tab waiting on you keeps the sidebar's warm wash.
        let el = match row.kind {
            Kind::Waiting => washed_row(("mini-row", id), t.warn_wash, t.bg_chrome, H_MINI_ROW, t),
            _ => list_row(("mini-row", id), false, H_MINI_ROW, t),
        };
        el.flex_col()
            .items_stretch()
            .justify_center()
            .gap(px(S2))
            .tooltip(tooltip(tip, None))
            .tooltip_show_delay(tooltip_delay())
            .on_click(cx.listener(move |_, _, _, cx| pick(id, cx)))
            .child(first)
            .child(second)
    }
}

// Where a row's mark starts: the list's padding and the row's own.
const ROW_X: f32 = S4 + S6;

impl Render for Mini {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Mini>) -> impl IntoElement {
        super::style::fit_rem(window);
        super::controls::set_key_window(window.is_window_active());
        let calm = motion::calm(window, cx);
        self.sync_spin(calm, cx);
        // The main window sets this for its own frame; the mini window,
        // drawn on the same thread, sets it for its own.
        super::marks::hold_still(calm || self.spin.is_none());
        let t = theme::tokens(cx).clone();
        let font = cx
            .try_global::<gpui_kit::component::theme::Theme>()
            .map(|theme| theme.font_family.clone());
        let body = if self.model.rows.is_empty() {
            self.quiet(&t).into_any_element()
        } else {
            let rows: Vec<Stateful<Div>> = (self.model.rows.clone().iter())
                .map(|row| self.row(row, calm, &t, cx))
                .collect();
            div()
                .relative()
                .flex_1()
                .min_h_0()
                .child(super::scroll::elastic(
                    "mini-list-band",
                    &self.scroll,
                    div()
                        .id("mini-list")
                        .flex()
                        .flex_col()
                        .size_full()
                        .px(px(S4))
                        .pb(px(S4))
                        .gap(px(S2))
                        .overflow_y_scroll()
                        .track_scroll(&self.scroll)
                        .children(rows),
                ))
                .vertical_scrollbar(&self.scroll)
                .into_any_element()
        };
        div()
            .id("mini")
            .key_context(MINI)
            .track_focus(&self.focus)
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .bg(t.bg_chrome)
            // The window's own frame, in the color the main window's title
            // bar edge takes: a line, since nothing is lifted off a surface
            // here.
            .border_1()
            .border_color(t.window_edge())
            .rounded(px(R_SM))
            .when_some(font, |el, font| el.font_family(font))
            .typ(Type::Body)
            .text_color(t.text_primary)
            .child(self.header(&t, cx))
            .child(body)
    }
}

// A new window takes the keys on Linux, and they belong to the tab you were
// in: opened from the main window, they go back to it. From the tray, with
// another app in front, there is nowhere of kennel's to send them, and the
// mini window's own key hides it again.
//
// Deferred: the key's handler runs while the window it was pressed in is
// still busy with that key press, and until it is done GPUI can't say
// whether that window has the keys (`is_active` is None then).
fn open_keeping_keys(
    main: Option<AnyWindowHandle>,
    cx: &mut App,
    open: impl FnOnce(&mut App) + 'static,
) {
    cx.defer(move |cx| {
        let active = |main: AnyWindowHandle, cx: &mut App| {
            main.update(cx, |_, window, _| window.is_window_active())
                .unwrap_or(false)
        };
        let had_keys = main.filter(|main| active(*main, cx));
        open(cx);
        if let Some(main) = had_keys {
            let _ = main.update(cx, |_, window, _| window.activate_window());
        }
    });
}

// The window's size at the interface size: its width, and room for its
// header and MINI_ROWS rows.
pub fn mini_size() -> Size<Pixels> {
    size(px(W_MINI), px(mini_height()))
}

impl Workspace {
    // The key, the tray, the View menu and the settings switch.
    pub fn toggle_mini(this: &Entity<Workspace>, cx: &mut App) {
        if this.read(cx).mini.is_some() {
            Self::close_mini(this, cx);
        } else {
            let main = this.read(cx).window.map(|main| main.into());
            let this = this.clone();
            open_keeping_keys(main, cx, move |cx| Self::open_mini(&this, cx));
        }
    }

    // After the main window, if it was up when kennel left off. A new
    // window takes the keys on Linux, and at start they belong to the main
    // window, which no system has told kennel is active yet (X11 and
    // Wayland windows start inactive), so they go back to it whatever it
    // says.
    pub fn open_mini_at_start(this: &Entity<Workspace>, cx: &mut App) {
        if !this.read(cx).prefs.mini {
            return;
        }
        Self::open_mini(this, cx);
        if let Some(main) = this.read(cx).window {
            let _ = main.update(cx, |_, window, _| window.activate_window());
        }
    }

    pub fn close_mini(this: &Entity<Workspace>, cx: &mut App) {
        if let Some(handle) = Self::forget_mini(this, cx) {
            let _ = handle.update(cx, |_, window, _| window.remove_window());
        }
    }

    // Off until asked for again, this run and the next; the caller closes
    // the window.
    fn forget_mini(this: &Entity<Workspace>, cx: &mut App) -> Option<WindowHandle<Mini>> {
        this.update(cx, |this, cx| {
            this.prefs.mini = false;
            this.save_prefs();
            cx.notify();
            this.mini.take()
        })
    }

    fn open_mini(this: &Entity<Workspace>, cx: &mut App) {
        let saved = MiniSaved::from_prefs(&this.read(cx).prefs);
        let size = mini_size();
        let options =
            crate::platform::window::mini_options(placement::mini_place(&saved, size, cx));
        let model = of(this.read(cx));
        let pick: Pick = {
            let workspace = this.downgrade();
            Rc::new(move |id, cx| {
                let Some(workspace) = workspace.upgrade() else {
                    return;
                };
                // Once the click is over, as opening the main window again
                // may be what it takes.
                cx.defer(move |cx| {
                    // A Mac panel's click leaves the app in front where it
                    // was; kennel has to come forward with its window.
                    cx.activate(true);
                    Workspace::reveal(&workspace, cx, move |this, window, cx| {
                        this.open_from_outside(id, window, cx);
                    });
                });
            })
        };
        let close: Close = {
            let workspace = this.downgrade();
            Rc::new(move |cx| {
                if let Some(workspace) = workspace.upgrade() {
                    let _ = Workspace::forget_mini(&workspace, cx);
                }
            })
        };
        let workspace = this.clone();
        let closing = close.clone();
        let opened = cx.open_window(options, move |window, cx| {
            crate::platform::window::keep_up(window);
            // Where a list of windows names it (a Mac's Mission Control, the
            // desktop's switcher).
            window.set_window_title(TITLE);
            cx.new(|cx| {
                let mut mini = Mini::new(model, pick, close.clone(), cx);
                mini.watch(&workspace, cx);
                // So its key works wherever it does get the keys.
                window.focus(&mini.focus, cx);
                // The system going dark while the main window is closed: no
                // one else is there to hear it.
                let theme = {
                    let workspace = workspace.downgrade();
                    cx.observe_window_appearance(window, move |_, window, cx| {
                        let Some(workspace) = workspace.upgrade() else {
                            return;
                        };
                        let workspace = workspace.read(cx);
                        if workspace.window.is_none() {
                            let prefs = workspace.prefs.clone();
                            theme::apply(&prefs, window.appearance(), cx);
                            cx.refresh_windows();
                        }
                    })
                };
                // Kept once it holds still for a second, as the main window's
                // place is.
                let moved = {
                    let workspace = workspace.downgrade();
                    cx.observe_window_bounds(window, move |_, window, cx| {
                        let Some(workspace) = workspace.upgrade() else {
                            return;
                        };
                        let before = MiniSaved::from_prefs(&workspace.read(cx).prefs);
                        let now = MiniSaved::of(window, cx, &before);
                        if now != before {
                            workspace.update(cx, |this, cx| {
                                now.write_to(&mut this.prefs);
                                this.save_place_soon(cx);
                            });
                        }
                    })
                };
                mini.watching.extend([theme, moved]);
                mini
            })
        });
        match opened {
            Ok(handle) => {
                // Closed by the desktop (alt+f4, its own frame's button):
                // off until asked for again, as the close button does.
                let _ = handle.update(cx, |_, window, cx| {
                    window.on_window_should_close(cx, move |_, cx| {
                        closing(cx);
                        true
                    });
                });
                this.update(cx, |this, cx| {
                    this.mini = Some(handle);
                    if !this.prefs.mini {
                        this.prefs.mini = true;
                        this.save_prefs();
                    }
                    cx.notify();
                });
            }
            Err(err) => eprintln!("kennel-desktop: couldn't open the mini window: {err}"),
        }
    }

    // The interface size changed: the window grows or shrinks with its rows,
    // keeping its top left where it is. Deferred, as the window the size
    // was changed from may be the one being updated.
    pub(super) fn fit_mini(&self, cx: &mut Context<Workspace>) {
        let Some(handle) = self.mini else {
            return;
        };
        cx.defer(move |cx| {
            let _ = handle.update(cx, |_, window, _| window.resize(mini_size()));
        });
    }

    // Whether a window is the mini window, which never keeps kennel running
    // on its own (main.rs).
    pub fn is_mini(&self, id: WindowId) -> bool {
        self.mini.is_some_and(|m| m.window_id() == id)
    }

    // A window closing: the mini window's handle goes with it. Whether it
    // comes back next time stays as it was, since quitting closes it too.
    pub(super) fn mini_closed(&mut self, id: WindowId, cx: &mut Context<Workspace>) -> bool {
        if !self.is_mini(id) {
            return false;
        }
        self.mini = None;
        cx.notify();
        true
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::path::PathBuf;
    use std::rc::Rc;
    use std::time::{Duration, SystemTime};

    use gpui_kit::{
        AnyWindowHandle, AppContext, Bounds, Context, FocusHandle, InteractiveElement, IntoElement,
        MouseButton, Render, Styled, TestApp, Window, WindowBounds, WindowOptions, div, point, px,
    };
    use kennel::provider::Provider;
    use kennel::state::TabSpec;
    use kennel::term::Activity;

    // Not super::*: that brings in GPUI's own test attribute.
    use super::{Kennel, Kind, Mini, Model, Row, mini_size, model, open_keeping_keys};
    use crate::actions::{CONTEXT, ToggleMini};
    use crate::attention::Until;
    use crate::turns::Asked;
    use crate::ui::style::{H_MINI_HEADER, H_MINI_ROW};
    use crate::ui::theme;

    fn kennel(names: &[&str]) -> Kennel {
        let missing = PathBuf::from("/nonexistent/kennel-state");
        let (mut kennel, _) = Kennel::load(missing, "/home/me".into(), "/".into());
        for name in names {
            let spec = TabSpec {
                chosen_account: None,
                resume: None,
                name: Some(name.to_string()),
                cwd: format!("/home/me/{name}").into(),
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
            };
            kennel.insert(spec, None);
        }
        kennel
    }

    fn rows(model: &Model) -> Vec<(&str, Kind, &str)> {
        (model.rows.iter())
            .map(|r| (r.name.as_str(), r.kind, r.detail.as_str()))
            .collect()
    }

    fn none(_: &crate::app::Tab) -> Option<(String, bool)> {
        None
    }

    #[test]
    fn waiting_then_working_then_finished() {
        let mut k = kennel(&["api", "docs", "web", "cli"]);
        let id = |k: &Kennel, i: usize| k.tabs[i].id;
        k.focus(0);
        let (api, docs, web, cli) = (id(&k, 0), id(&k, 1), id(&k, 2), id(&k, 3));
        // web finishes out of sight, docs waits, cli waits on a question.
        k.set_activity(web, Activity::Working);
        k.set_activity(web, Activity::Idle);
        k.set_activity(docs, Activity::Blocked);
        k.set_activity(cli, Activity::Blocked);
        k.tabs[3].asked = Some(Asked {
            row: "Run git push".into(),
            says: "wants to run git push".into(),
        });
        let shown = model(&k, none);
        assert_eq!(
            rows(&shown),
            [
                ("docs", Kind::Waiting, "Waiting on you"),
                ("cli", Kind::Waiting, "Run git push"),
                ("web", Kind::Finished, "Finished"),
            ]
        );
        assert_eq!(shown.rows[0].tab, docs);
        assert_eq!(shown.summary(), "2 waiting · 1 finished");
        // Answered, it leaves; the tab you are on, quiet, never shows.
        k.set_activity(docs, Activity::Working);
        assert!(
            model(&k, none)
                .rows
                .iter()
                .all(|r| r.tab != docs && r.tab != api)
        );
    }

    #[test]
    fn a_snoozed_tab_is_left_out() {
        let mut k = kennel(&["api", "docs"]);
        k.focus(0);
        let docs = k.tabs[1].id;
        k.set_activity(docs, Activity::Blocked);
        assert_eq!(model(&k, none).rows.len(), 1);
        let later = SystemTime::now() + Duration::from_secs(3600);
        k.nudges.snooze(docs, Until::At(later));
        assert_eq!(model(&k, none), Model::default());
    }

    #[test]
    fn rows_say_their_share_and_workspace_only_when_there_are_several() {
        let mut k = kennel(&["api", "docs"]);
        k.focus(0);
        let docs = k.tabs[1].id;
        k.set_activity(docs, Activity::Blocked);
        let share = |tab: &crate::app::Tab| (tab.id == docs).then(|| ("~42%".into(), false));
        let shown = model(&k, share);
        assert_eq!(shown.rows[0].share, Some(("~42%".into(), false)));
        assert_eq!(shown.rows[0].space, None);
        // Nothing points it at another account, so it names none.
        assert_eq!(shown.rows[0].account, None);
        let work = k.new_workspace("Work");
        k.move_to_workspace(docs, work);
        let names: Vec<_> = model(&k, none).rows.into_iter().map(|r| r.space).collect();
        assert_eq!(names, [Some("Work".to_string())]);
    }

    #[test]
    fn a_quiet_kennel_says_so() {
        let quiet = model(&kennel(&["api"]), none);
        assert_eq!(quiet, Model::default());
        assert_eq!(quiet.summary(), "All quiet");
        assert_eq!(quiet.quiet_line(), "No tabs awake");
        let two = Model {
            awake: 2,
            ..Model::default()
        };
        assert_eq!(two.quiet_line(), "2 tabs awake, nothing needs you");
    }

    fn row(tab: u64, kind: Kind) -> Row {
        Row {
            tab,
            kind,
            name: format!("tab {tab}"),
            detail: "Waiting on you".into(),
            share: None,
            space: Some("Work".into()),
            account: None,
        }
    }

    #[test]
    fn a_click_on_a_row_picks_its_tab_and_the_same_model_draws_nothing_new() {
        let mut app = TestApp::new();
        app.update(|cx| cx.set_global(theme::derived("kennel").clone()));
        let picked = Rc::new(RefCell::new(Vec::new()));
        let closed = Rc::new(RefCell::new(0));
        let model = Model {
            rows: vec![row(7, Kind::Waiting), row(9, Kind::Finished)],
            awake: 2,
        };
        let mut window = app.open_window({
            let (picked, closed, model) = (picked.clone(), closed.clone(), model.clone());
            move |_, cx| {
                let pick = Rc::new(move |id, _: &mut gpui_kit::App| picked.borrow_mut().push(id));
                let close = Rc::new(move |_: &mut gpui_kit::App| *closed.borrow_mut() += 1);
                Mini::new(model, pick, close, cx)
            }
        });
        window.draw();
        // The second row, below the header, the first row and the gap.
        let second = H_MINI_HEADER + H_MINI_ROW * 1.5 + 2.;
        window.simulate_click(point(px(60.), px(second)), MouseButton::Left);
        assert_eq!(*picked.borrow(), [9]);
        // Shown again as it is, nothing changes; a change is kept.
        let changed = window.update(|mini, _, cx| {
            mini.show(model.clone(), cx);
            let same = mini.model == model;
            mini.show(Model::default(), cx);
            (same, mini.model.rows.is_empty())
        });
        assert_eq!(changed, (true, true));
        window.draw();
        assert_eq!(*closed.borrow(), 0);
        // Nothing works, so no spinner steps.
        assert!(window.read(|mini, _| mini.spin.is_none()));
    }

    // At its own size the window shows five rows without a scroll, its edge
    // counted, and a sixth scrolls.
    #[test]
    fn five_rows_fit_and_a_sixth_scrolls() {
        let mut app = TestApp::new();
        app.update(|cx| cx.set_global(theme::derived("kennel").clone()));
        let overflow = |rows: u64, app: &mut TestApp| {
            let model = Model {
                rows: (0..rows).map(|tab| row(tab, Kind::Finished)).collect(),
                awake: rows as usize,
            };
            let bounds = Bounds::new(point(px(0.), px(0.)), mini_size());
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                ..Default::default()
            };
            let mut window = app.open_window_with_options(options, move |_, cx| {
                let pick = Rc::new(|_, _: &mut gpui_kit::App| {});
                let close = Rc::new(|_: &mut gpui_kit::App| {});
                Mini::new(model, pick, close, cx)
            });
            window.draw();
            window.read(|mini, _| mini.scroll.max_offset().y)
        };
        assert_eq!(overflow(5, &mut app), px(0.));
        assert!(overflow(6, &mut app) > px(0.));
    }

    #[test]
    fn the_spinner_steps_only_while_a_tab_works_and_motion_is_on() {
        let mut app = TestApp::new();
        app.update(|cx| cx.set_global(theme::derived("kennel").clone()));
        let working = Model {
            rows: vec![row(3, Kind::Working)],
            awake: 1,
        };
        let mut window = app.open_window(move |_, cx| {
            let pick = Rc::new(|_, _: &mut gpui_kit::App| {});
            let close = Rc::new(|_: &mut gpui_kit::App| {});
            Mini::new(working, pick, close, cx)
        });
        window.draw();
        assert!(window.read(|mini, _| mini.spin.is_some()));
        // Reduced motion: the working dot, and nothing ticking.
        window.update(|_, _, cx| cx.set_reduce_motion(true));
        window.draw();
        assert!(window.read(|mini, _| mini.spin.is_none()));
        window.update(|_, _, cx| cx.set_reduce_motion(false));
        window.draw();
        assert!(window.read(|mini, _| mini.spin.is_some()));
        // The tab done, the spinner stops with it.
        window.update(|mini, _, cx| mini.show(Model::default(), cx));
        window.draw();
        assert!(window.read(|mini, _| mini.spin.is_none()));
    }

    // Where the mini window has the keys (Linux, opened from the tray), its
    // own key, as kennel binds it, hides it again: the app hears it there.
    #[test]
    fn its_key_works_while_it_has_the_keys() {
        let mut app = TestApp::new();
        let heard = Rc::new(RefCell::new(0));
        app.update(|cx| {
            cx.set_global(theme::derived("kennel").clone());
            crate::keys::bind(cx);
            let heard = heard.clone();
            cx.on_action(move |_: &ToggleMini, _| *heard.borrow_mut() += 1);
        });
        let keystroke = the_key(&mut app);
        let mut window = app.open_window(|window, cx| {
            let pick = Rc::new(|_, _: &mut gpui_kit::App| {});
            let close = Rc::new(|_: &mut gpui_kit::App| {});
            let mini = Mini::new(Model::default(), pick, close, cx);
            window.focus(&mini.focus, cx);
            mini
        });
        window.draw();
        window.simulate_keystrokes(&keystroke);
        assert_eq!(*heard.borrow(), 1, "{keystroke} did nothing");
    }

    // Stands in for kennel's main window: its key context, holding the keys.
    struct Main(FocusHandle);

    impl Render for Main {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().key_context(CONTEXT).track_focus(&self.0).size_full()
        }
    }

    struct Other;

    impl Render for Other {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
        }
    }

    fn the_key(app: &mut TestApp) -> String {
        app.update(|cx| {
            let keymap = cx.key_bindings();
            let keymap = keymap.borrow();
            let binding = keymap.bindings_for_action(&ToggleMini).next().cloned();
            let binding = binding.expect("the mini window's key is bound");
            (binding.keystrokes().iter())
                .map(|k| k.inner().unparse())
                .collect::<Vec<_>>()
                .join(" ")
        })
    }

    // The key pressed in the main window, which has the keys: the new
    // window takes them, as a Linux window manager gives them to it, and
    // they come back. GPUI runs the key's handler while the main window is
    // still busy with the key press, when it can't say whether that window
    // has the keys, so this fails unless the check waits until it can.
    #[test]
    fn its_key_from_the_main_window_leaves_the_keys_there() {
        let mut app = TestApp::new();
        app.update(|cx| {
            cx.set_global(theme::derived("kennel").clone());
            crate::keys::bind(cx);
        });
        let keystroke = the_key(&mut app);
        let mut main = app.open_window(|window, cx| {
            let focus = cx.focus_handle();
            window.focus(&focus, cx);
            Main(focus)
        });
        let handle: AnyWindowHandle = main.handle().into();
        let opened = Rc::new(RefCell::new(0));
        app.update(|cx| {
            let opened = opened.clone();
            cx.on_action(move |_: &ToggleMini, cx| {
                let opened = opened.clone();
                open_keeping_keys(Some(handle), cx, move |cx| {
                    *opened.borrow_mut() += 1;
                    let options = WindowOptions::default();
                    let other = cx.open_window(options, |_, cx| cx.new(|_| Other));
                    let other = other.expect("a second window opens");
                    let _ = other.update(cx, |_, window, _| window.activate_window());
                });
            });
            let _ = handle.update(cx, |_, window, _| window.activate_window());
        });
        app.run_until_parked();
        assert_eq!(
            app.update(|cx| handle.update(cx, |_, w, _| w.is_window_active()).ok()),
            Some(true)
        );
        main.draw();
        main.simulate_keystrokes(&keystroke);
        app.run_until_parked();
        assert_eq!(*opened.borrow(), 1, "{keystroke} opened nothing");
        let active = app.update(|cx| handle.update(cx, |_, w, _| w.is_window_active()).ok());
        assert_eq!(active, Some(true), "the keys stayed in the new window");
    }

    // From the tray, with another app in front: nothing of kennel's had the
    // keys, so nothing takes them back from the new window.
    #[test]
    fn opened_while_the_main_window_is_behind_it_leaves_the_keys_alone() {
        let mut app = TestApp::new();
        let main = app.open_window(|_, cx| Main(cx.focus_handle()));
        let handle: AnyWindowHandle = main.handle().into();
        let other = app.update(|cx| {
            let other = Rc::new(RefCell::new(None));
            let slot = other.clone();
            open_keeping_keys(Some(handle), cx, move |cx| {
                let options = WindowOptions::default();
                let window = cx.open_window(options, |_, cx| cx.new(|_| Other));
                let window = window.expect("a second window opens");
                let _ = window.update(cx, |_, window, _| window.activate_window());
                *slot.borrow_mut() = Some(window);
            });
            other
        });
        app.run_until_parked();
        let other: AnyWindowHandle = other.borrow().expect("it opened").into();
        let active = |window: AnyWindowHandle, app: &mut TestApp| {
            app.update(|cx| window.update(cx, |_, w, _| w.is_window_active()).ok())
        };
        assert_eq!(active(handle, &mut app), Some(false));
        assert_eq!(active(other, &mut app), Some(true));
    }
}
