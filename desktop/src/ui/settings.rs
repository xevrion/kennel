use gpui_kit::assets::IconNamed;
use gpui_kit::component::IconName;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use kennel::paths::tilde;
use kennel::provider::Provider;

use super::controls::{Kind, dialog_title, icon, key_button, keys};
use super::marks;
use super::theme::{self, MONO, Tokens};
use super::workspace::{SidebarMode, Workspace};
use crate::assets;
use crate::prefs::{FONT_MAX, FONT_MIN, ThemeChoice};

// A few things worth changing, each saved the moment it changes.
impl Workspace {
    pub(super) fn render_settings(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> AnyElement {
        let t = theme::tokens(cx).clone();
        let prefs = self.prefs;
        let shown = self.sidebar_mode(window) != SidebarMode::Hidden;
        let file = tilde(
            &self.kennel.state_dir().join("desktop.json"),
            &self.kennel.home,
        );

        let themes = segments(
            ThemeChoice::ALL.map(|choice| {
                let segment = segment(
                    ("theme", choice as usize),
                    choice.label(),
                    None,
                    choice == prefs.theme,
                    &t,
                );
                segment.on_click(cx.listener(move |this, _, window, cx| {
                    this.prefs.theme = choice;
                    theme::choose(choice, window.appearance(), cx);
                    this.save_prefs();
                    cx.refresh_windows();
                }))
            }),
            &t,
        );
        let size = prefs.font_size();
        let font =
            div()
                .flex()
                .items_center()
                .gap(px(4.))
                .child(
                    step_button("font-smaller", assets::MINUS.into(), size > FONT_MIN, &t)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.set_font_size(this.prefs.font_size() - 1., cx)
                        })),
                )
                .child(
                    div()
                        .w(px(56.))
                        .flex()
                        .justify_center()
                        .font_family(MONO)
                        .text_color(t.text_primary)
                        .child(format!("{size} px")),
                )
                .child(
                    step_button("font-bigger", IconName::Plus.path(), size < FONT_MAX, &t)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.set_font_size(this.prefs.font_size() + 1., cx)
                        })),
                );
        let providers = segments(
            Provider::ALL.map(|provider| {
                let chosen = provider == prefs.provider;
                let color = if chosen { t.text_primary } else { t.text_muted };
                let mark = marks::provider(provider, color).into_any_element();
                segment(
                    ("provider", provider as usize),
                    provider.label(),
                    Some(mark),
                    chosen,
                    &t,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.prefs.provider = provider;
                    this.save_prefs();
                    cx.notify();
                }))
            }),
            &t,
        );
        let sidebar = switch("sidebar-switch", shown, &t)
            .on_click(cx.listener(move |this, _, _, cx| this.set_sidebar(!shown, cx)));
        let confirm = switch("confirm-switch", prefs.confirm_close, &t).on_click(cx.listener(
            |this, _, _, cx| {
                this.prefs.confirm_close = !this.prefs.confirm_close;
                this.save_prefs();
                cx.notify();
            },
        ));
        let notify =
            switch("notify-switch", prefs.notify, &t).on_click(cx.listener(|this, _, _, cx| {
                this.prefs.notify = !this.prefs.notify;
                this.save_prefs();
                cx.notify();
            }));
        let keep_running = switch("keep-running-switch", prefs.keep_running, &t).on_click(
            cx.listener(|this, _, _, cx| {
                this.prefs.keep_running = !this.prefs.keep_running;
                this.save_prefs();
                cx.notify();
            }),
        );

        let body = div()
            .id("settings")
            .flex()
            .flex_col()
            .p(px(20.))
            .overflow_y_scroll()
            .child(dialog_title("settings"))
            .child(setting("theme", None, themes, &t).mt(px(12.)))
            .child(setting(
                "terminal font",
                Some(keys_hint(&t)),
                font.into_any_element(),
                &t,
            ))
            .child(setting("new tabs run", None, providers, &t))
            .child(setting(
                "show the sidebar",
                Some(muted("alt+s, or the button at its top", &t)),
                sidebar.into_any_element(),
                &t,
            ))
            .child(setting(
                "ask before closing a running tab",
                None,
                confirm.into_any_element(),
                &t,
            ))
            .child(setting(
                "keep agents running when the window is closed",
                Some(muted("open kennel again to see them. alt+q quits", &t)),
                keep_running.into_any_element(),
                &t,
            ))
            .child(setting(
                "notify when a background tab finishes",
                Some(muted("or when it waits on you. click to jump to it", &t)),
                notify.into_any_element(),
                &t,
            ));
        let footer = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .px(px(20.))
            .py(px(16.))
            .border_t_1()
            .border_color(t.border)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_family(MONO)
                    .text_size(px(11.))
                    .text_color(t.text_muted)
                    .child(format!("saved in {file}")),
            )
            .child(
                key_button("settings-done", "done", "esc", Kind::Ghost, &t)
                    .on_click(cx.listener(|this, _, window, cx| this.close_overlay(window, cx))),
            );
        div()
            .flex()
            .flex_col()
            .child(body)
            .child(footer)
            .into_any_element()
    }
}

// A label on the left, its control on the right, a hint under the label.
fn setting(name: &'static str, hint: Option<Div>, control: AnyElement, t: &Tokens) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(16.))
        .min_h(px(52.))
        .py(px(8.))
        .border_b_1()
        .border_color(t.border_subtle)
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .gap(px(2.))
                .child(div().text_color(t.text_primary).child(name))
                .children(hint),
        )
        .child(control)
}

fn muted(text: &'static str, t: &Tokens) -> Div {
    div()
        .text_size(px(12.))
        .line_height(px(16.))
        .text_color(t.text_muted)
        .child(text)
}

fn keys_hint(t: &Tokens) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(6.))
        .text_size(px(12.))
        .text_color(t.text_muted)
        .child(keys("ctrl+=", t))
        .child(keys("ctrl+-", t))
        .child(keys("ctrl+0", t))
}

fn segments<const N: usize>(items: [Stateful<Div>; N], t: &Tokens) -> AnyElement {
    div()
        .flex()
        .flex_none()
        .h(px(30.))
        .p(px(2.))
        .gap(px(2.))
        .rounded(px(6.))
        .bg(t.bg_pane)
        .border_1()
        .border_color(t.border)
        .children(items)
        .into_any_element()
}

fn segment(
    id: impl Into<ElementId>,
    label: &'static str,
    mark: Option<AnyElement>,
    chosen: bool,
    t: &Tokens,
) -> Stateful<Div> {
    let hover = t.hover;
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .gap(px(6.))
        .px(px(10.))
        .rounded(px(4.))
        .text_size(px(12.))
        .text_color(if chosen { t.text_primary } else { t.text_muted })
        .cursor_pointer()
        .when(chosen, |el| {
            el.bg(t.selected).font_weight(FontWeight::MEDIUM)
        })
        .when(!chosen, |el| el.hover(move |s| s.bg(hover)))
        .children(mark)
        .child(label)
}

fn step_button(id: &'static str, path: SharedString, enabled: bool, t: &Tokens) -> Stateful<Div> {
    let hover = t.hover;
    let color = if enabled {
        t.text_secondary
    } else {
        t.text_muted.opacity(0.5)
    };
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .size(px(28.))
        .rounded(px(6.))
        .border_1()
        .border_color(t.border)
        .when(enabled, |el| {
            el.cursor_pointer().hover(move |s| s.bg(hover))
        })
        .child(icon(path, 14., color))
}

fn switch(id: &'static str, on: bool, t: &Tokens) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .w(px(34.))
        .h(px(20.))
        .px(px(3.))
        .rounded_full()
        .cursor_pointer()
        .bg(if on { t.accent } else { t.border_strong })
        .when(on, |el| el.justify_end())
        .child(
            div()
                .size(px(14.))
                .rounded_full()
                .bg(if on { t.accent_fg } else { t.bg_elevated }),
        )
}
