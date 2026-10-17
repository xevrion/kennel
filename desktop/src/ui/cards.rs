use gpui_kit::assets::IconNamed;
use gpui_kit::component::IconName;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use kennel::paths::tilde;

use super::controls::{Kind, TOOLTIP_DELAY, button, icon, key_button, keys, tooltip};
use super::marks::{self, Shape};
use super::theme::{self, MONO, Tokens};
use super::workspace::{SidebarMode, Workspace};
use crate::app::Status;

impl Workspace {
    // A sleeping, exited or failed tab. Never more than two buttons: the way
    // back into the session, and closing the tab.
    pub(super) fn render_card(
        &self,
        mode: SidebarMode,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> AnyElement {
        let t = theme::tokens(cx).clone();
        let Some(tab) = self.kennel.tab() else {
            return Empty.into_any_element();
        };
        let id = tab.id;
        let status = Shape::describe(tab);
        // An agent without a resume command starts over too.
        let fresh = tab.spec.is_shell()
            || (tab.spec.agent.as_deref())
                .is_some_and(|name| self.kennel.agent(name).is_none_or(|a| a.resume.is_none()));
        let action = match &tab.status {
            Status::Exited { .. } if fresh => "start again",
            Status::Exited { .. } => "resume",
            Status::Failed(_) => "try again",
            _ => "wake",
        };
        let detail = match &tab.status {
            Status::Exited { code, last_lines } => exit_detail(*code, last_lines, &t),
            Status::Failed(message) => Some(
                div()
                    .text_color(t.danger)
                    .child(message.clone())
                    .into_any_element(),
            ),
            _ => None,
        };
        let max = (self.pane_width(mode, window) - px(48.)).max(px(320.));
        let wake = key_button("card-wake", action, "enter", Kind::Primary, &t)
            .on_click(cx.listener(move |this, _, window, cx| this.wake(id, window, cx)));
        let close = button("card-close", "close tab", Kind::Ghost, &t)
            .tooltip(tooltip("close tab", Some("alt+w")))
            .tooltip_show_delay(TOOLTIP_DELAY)
            .on_click(cx.listener(move |this, _, window, cx| this.ask_close(id, window, cx)));
        div()
            .flex()
            .flex_col()
            .w(px(440.))
            .min_w(px(320.))
            .max_w(max)
            .p(px(24.))
            .rounded(px(10.))
            .bg(t.bg_elevated)
            .border_1()
            .border_color(t.border)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .text_size(px(12.))
                    .line_height(px(16.))
                    .text_color(t.text_muted)
                    .child(marks::status(Shape::of(tab), &t))
                    .child(status),
            )
            .child(
                div()
                    .mt(px(12.))
                    .text_size(px(17.))
                    .line_height(px(22.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .line_clamp(2)
                    .child(tab.name()),
            )
            .child(
                div()
                    .mt(px(4.))
                    .font_family(MONO)
                    .text_size(px(12.))
                    .line_height(px(16.))
                    .text_color(t.text_muted)
                    .child(tilde(&tab.spec.cwd, &self.kennel.home)),
            )
            .child(
                div()
                    .mt(px(4.))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .text_size(px(12.))
                    .line_height(px(16.))
                    .text_color(t.text_muted)
                    .child(marks::tab(&tab.spec, &self.kennel.agents, t.text_muted))
                    .child(tab.spec.label().to_string()),
            )
            // Asleep without you asking: say so, so it doesn't look like a
            // crash.
            .when_some(tab.slept.map(|s| s.describe()), |el, slept| {
                el.child(
                    div()
                        .mt(px(12.))
                        .text_size(px(12.))
                        .line_height(px(16.))
                        .text_color(t.text_secondary)
                        .child(slept),
                )
            })
            .when_some(detail, |el, detail| {
                el.child(div().mt(px(20.)).child(detail))
            })
            .child(
                div()
                    .mt(px(20.))
                    .flex()
                    .gap(px(8.))
                    .child(wake)
                    .child(close),
            )
            .into_any_element()
    }

    pub(super) fn render_empty(&self, t: &Tokens, cx: &mut Context<Workspace>) -> AnyElement {
        let new = empty_button("empty-new", IconName::Plus, "new tab", "alt+n", t).on_click(
            cx.listener(|this, _, window, cx| {
                if this.overlay.is_none() {
                    this.open_new_tab(window, cx);
                }
            }),
        );
        let open = empty_button("empty-open", IconName::Search, "open a session", "alt+g", t)
            .on_click(cx.listener(|this, _, window, cx| {
                if this.overlay.is_none() {
                    this.open_picker(window, cx);
                }
            }));
        div()
            .flex()
            .flex_col()
            .items_center()
            .child(
                div()
                    .text_size(px(20.))
                    .line_height(px(26.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("kennel"),
            )
            .child(
                div()
                    .mt(px(4.))
                    .text_color(t.text_muted)
                    .child("your agent sessions, one keystroke away"),
            )
            .child(
                div()
                    .mt(px(24.))
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .child(new)
                    .child(open),
            )
            .into_any_element()
    }
}

// Quitting a program on purpose ends with code 0, which is no error.
fn exit_detail(code: u32, last_lines: &[String], t: &Tokens) -> Option<AnyElement> {
    let lines: Vec<&String> = last_lines.iter().filter(|l| !l.trim().is_empty()).collect();
    if code == 0 && lines.is_empty() {
        return None;
    }
    let detail = div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .when(code != 0, |el| {
            el.child(
                div()
                    .text_color(t.danger)
                    .child(format!("exited with code {code}")),
            )
        })
        .when(!lines.is_empty(), |el| {
            el.child(
                div()
                    .flex()
                    .flex_col()
                    .py(px(10.))
                    .px(px(12.))
                    .rounded(px(6.))
                    .bg(t.bg_pane)
                    .font_family(MONO)
                    .text_size(px(12.))
                    .line_height(px(16.))
                    .text_color(t.text_muted)
                    .children(
                        lines
                            .into_iter()
                            .map(|line| div().truncate().child(line.trim_end().to_string())),
                    ),
            )
        });
    Some(detail.into_any_element())
}

fn empty_button(
    id: &'static str,
    path: IconName,
    label: &'static str,
    combo: &'static str,
    t: &Tokens,
) -> Stateful<Div> {
    let (hover, pressed) = (t.selected, t.selected_hover);
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(8.))
        .w(px(260.))
        .h(px(36.))
        .px(px(12.))
        .rounded(px(6.))
        .bg(t.hover)
        .border_1()
        .border_color(t.border)
        .cursor_pointer()
        .hover(move |s| s.bg(hover))
        .active(move |s| s.bg(pressed))
        .child(icon(path.path(), 14., t.text_muted))
        .child(div().flex_1().text_color(t.text_primary).child(label))
        .child(keys(combo, t))
}
