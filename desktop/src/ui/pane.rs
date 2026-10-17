use gpui_kit::assets::IconNamed;
use gpui_kit::component::IconName;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use kennel::paths::tilde;

use super::controls::{TOOLTIP_DELAY, icon, icon_button, middle, tooltip};
use super::marks::{self, Shape};
use super::menu::Menu;
use super::theme::{self, MONO, MONO_12, Tokens, UI_13};
use super::workspace::{Overlay, SidebarMode, Workspace};
use crate::actions::CARD;
use crate::app::Tab;
use crate::procs;
use crate::terminal::TerminalView;

const HEADER: Pixels = px(40.);
const NAME_MAX: Pixels = px(360.);

impl Workspace {
    // `width` fixes the pane's width while the sidebar slides; otherwise it
    // takes what the sidebar leaves.
    pub(super) fn render_pane(
        &mut self,
        mode: SidebarMode,
        width: Option<Pixels>,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> Div {
        let t = theme::tokens(cx).clone();
        let body = match self.kennel.tab().and_then(Tab::view).cloned() {
            Some(view) => self.render_terminal(view, &t),
            None => {
                let content = match self.kennel.tab() {
                    Some(_) => self.render_card(mode, window, cx),
                    None => self.render_empty(&t, cx),
                };
                div()
                    .id("card")
                    .key_context(CARD)
                    .track_focus(&self.card_focus)
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .p(px(24.))
                    .child(content)
                    .into_any_element()
            }
        };
        let drop = self
            .kennel
            .tab()
            .and_then(Tab::view)
            .cloned()
            .map(|view| self.render_drop(view, &t, cx));
        let toast = (mode == SidebarMode::Hidden && self.toast.is_some()).then(|| {
            div()
                .absolute()
                .top(HEADER + px(12.))
                .right(px(12.))
                .max_w(px(320.))
                .child(self.render_toast(&t, cx))
        });
        div()
            .relative()
            .flex()
            .flex_col()
            .map(|el| match width {
                Some(width) => el.flex_none().w(width),
                None => el.flex_1(),
            })
            .min_w_0()
            .h_full()
            .bg(t.bg_pane)
            .child(self.render_header(mode, window, &t, cx))
            .child(div().relative().flex_1().min_h_0().child(body))
            .children(drop)
            .children(toast)
    }

    // Files dragged in from a file manager land anywhere on the pane of a
    // running tab and are typed in as their paths. The pane says it takes
    // them while they are over it; otherwise this layer is invisible and
    // lets every click and key through to the terminal.
    fn render_drop(
        &self,
        view: Entity<TerminalView>,
        t: &Tokens,
        cx: &mut Context<Workspace>,
    ) -> Div {
        let (accent, tint) = (t.accent, t.accent.opacity(0.06));
        div()
            .absolute()
            .inset(px(6.))
            .rounded(px(8.))
            .drag_over::<ExternalPaths>(move |s, _, _, _| {
                s.bg(tint).border(px(1.5)).border_color(accent)
            })
            .on_drop(cx.listener(move |this, paths: &ExternalPaths, window, cx| {
                this.paste_dropped(&view, paths.paths(), cx);
                this.focus_active(window, cx);
            }))
    }

    pub(super) fn paste_dropped(
        &mut self,
        view: &Entity<TerminalView>,
        paths: &[std::path::PathBuf],
        cx: &mut Context<Workspace>,
    ) {
        let skipped = view.update(cx, |view, cx| view.paste_paths(paths, cx));
        if skipped > 0 {
            let text = match skipped {
                1 => "Left out a file whose name has control characters".to_string(),
                n => format!("Left out {n} files whose names have control characters"),
            };
            self.toast(text, false, cx);
        }
    }

    fn render_header(
        &self,
        mode: SidebarMode,
        window: &mut Window,
        t: &Tokens,
        cx: &mut Context<Workspace>,
    ) -> Stateful<Div> {
        let csd = matches!(window.window_decorations(), Decorations::Client { .. });
        div()
            .id("pane-header")
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.))
            .h(HEADER)
            .px(px(12.))
            .border_b_1()
            .border_color(t.border_subtle)
            .when(mode == SidebarMode::Hidden, |el| {
                el.child(
                    icon_button("show-sidebar", IconName::PanelLeftOpen.path(), t)
                        .tooltip(tooltip("show sidebar", Some("alt+s")))
                        .tooltip_show_delay(TOOLTIP_DELAY)
                        .on_click(cx.listener(|this, _, _, cx| this.set_sidebar(true, cx))),
                )
            })
            .when_some(self.kennel.tab(), |el, tab| {
                let width = self.pane_width(mode, window);
                let memory = self.memory(tab, cx).map(procs::size);
                let usage = self.tab_usage(tab);
                el.child(tab_heading(tab, &self.kennel.home, width, memory, usage, t))
                    .child(self.tab_buttons(tab, t, cx))
            })
            .when(self.kennel.tab().is_none(), |el| el.child(div().flex_1()))
            // Without server decorations the header doubles as the title bar.
            .when(csd, |el| {
                el.window_control_area(WindowControlArea::Drag)
                    .on_mouse_down(MouseButton::Left, |e, window, _| {
                        if e.click_count == 2 {
                            window.zoom_window();
                        } else {
                            window.start_window_move();
                        }
                    })
                    .child(window_controls(t))
            })
    }

    pub(super) fn pane_width(&self, mode: SidebarMode, window: &Window) -> Pixels {
        // The sidebar and its 1 px divider.
        let sidebar = match mode {
            SidebarMode::Docked => self.sidebar.width + px(1.),
            _ => px(0.),
        };
        window.viewport_size().width - sidebar
    }

    fn tab_buttons(&self, tab: &Tab, t: &Tokens, cx: &mut Context<Workspace>) -> Div {
        let id = tab.id;
        let toggle = if tab.running() {
            icon_button("pane-sleep", IconName::Pause.path(), t)
                .tooltip(tooltip("sleep", Some("alt+z")))
                .on_click(cx.listener(move |this, _, window, cx| this.sleep(id, window, cx)))
        } else {
            icon_button("pane-wake", IconName::Play.path(), t)
                .tooltip(tooltip("wake", Some("enter")))
                .on_click(cx.listener(move |this, _, window, cx| this.wake(id, window, cx)))
        };
        let more = icon_button("pane-more", IconName::Ellipsis.path(), t)
            .tooltip(tooltip("more", None))
            .tooltip_show_delay(TOOLTIP_DELAY)
            .on_click(cx.listener(move |this, e: &ClickEvent, window, cx| {
                let at = e.position() + point(px(-200.), px(16.));
                this.open_overlay(Overlay::Menu(Menu::new(id, at)), window, cx);
            }));
        div()
            .flex()
            .flex_none()
            .gap(px(4.))
            .child(toggle.tooltip_show_delay(TOOLTIP_DELAY))
            .child(more)
    }

    // The terminal draws its own scrollback marker.
    fn render_terminal(&self, view: Entity<TerminalView>, t: &Tokens) -> AnyElement {
        let started = self
            .kennel
            .tab()
            .and_then(Tab::run)
            .is_some_and(|r| r.started);
        let provider = self.kennel.tab().map(|tab| tab.spec.label());
        // Cached, so frames drawn for the sidebar (a spinner, a hover) reuse
        // the terminal's last paint instead of laying out its grid again. The
        // terminal pads itself.
        let terminal = view.clone().cached(StyleRefinement::default().size_full());
        div()
            .relative()
            .size_full()
            .child(terminal)
            .when(!started, |el| {
                el.child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .gap(px(8.))
                        .bg(t.bg_pane)
                        .text_color(t.text_muted)
                        .child(marks::spinner(t.text_muted))
                        .child(format!("starting {}", provider.unwrap_or_default())),
                )
            })
            .into_any_element()
    }
}

// Name, path, status and memory on one line; the path gives way first,
// shortened in the middle so the folder at its end stays readable. A claude
// tab's context and cost (`usage`) only show when you hover its status.
fn tab_heading(
    tab: &Tab,
    home: &std::path::Path,
    pane: Pixels,
    memory: Option<String>,
    usage: Option<String>,
    t: &Tokens,
) -> Div {
    let shape = Shape::of(tab);
    let name = tab.name();
    let name_width = (px(UI_13) * name.chars().count() as f32).min(NAME_MAX);
    let memory_width = memory
        .as_ref()
        .map_or(px(0.), |m| px(UI_13) * (m.len() + 2) as f32 + px(6.));
    let room = pane - px(24. + 56. + 140. + 16.) - name_width - memory_width;
    let path_chars = (room / px(MONO_12)).floor().max(0.) as usize;
    div()
        .flex()
        .flex_1()
        .min_w_0()
        .items_center()
        .gap(px(8.))
        .child(
            div()
                .flex_none()
                .max_w(NAME_MAX)
                .truncate()
                .font_weight(FontWeight::MEDIUM)
                .child(name),
        )
        .child(
            div()
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .font_family(MONO)
                .text_size(px(12.))
                .text_color(t.text_muted)
                .child(middle(&tilde(&tab.spec.cwd, home), path_chars)),
        )
        .child(
            div()
                .id("pane-status")
                .flex()
                .flex_none()
                .items_center()
                .gap(px(6.))
                .ml(px(4.))
                .text_size(px(12.))
                .text_color(t.text_muted)
                .child(marks::status(shape, t))
                .child(Shape::describe(tab))
                .children(memory.map(|m| format!("· {m}")))
                .when_some(usage, |el, usage| {
                    el.tooltip(tooltip(usage, None))
                        .tooltip_show_delay(TOOLTIP_DELAY)
                }),
        )
}

fn window_controls(t: &Tokens) -> Div {
    let button = |id: &'static str, path: IconName, area: WindowControlArea| {
        let hover = t.hover;
        div()
            .id(id)
            .flex()
            .items_center()
            .justify_center()
            .size(px(28.))
            .rounded(px(6.))
            .hover(move |s| s.bg(hover))
            .window_control_area(area)
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(icon(path.path(), 14., t.text_secondary))
    };
    div()
        .flex()
        .flex_none()
        .gap(px(4.))
        .ml(px(8.))
        .child(
            button(
                "window-min",
                IconName::WindowMinimize,
                WindowControlArea::Min,
            )
            .on_click(|_, window, _| window.minimize_window()),
        )
        .child(
            button(
                "window-max",
                IconName::WindowMaximize,
                WindowControlArea::Max,
            )
            .on_click(|_, window, _| window.zoom_window()),
        )
        .child(
            button(
                "window-close",
                IconName::WindowClose,
                WindowControlArea::Close,
            )
            .on_click(|_, window, cx| {
                window.dispatch_action(Box::new(crate::actions::CloseWindow), cx)
            }),
        )
}
