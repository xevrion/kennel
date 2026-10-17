use gpui_kit::assets::IconNamed;
use gpui_kit::component::IconName;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use kennel::agents::{self, Agent, Program};
use kennel::paths::tilde;

use super::controls::{
    Kind, TOOLTIP_DELAY, dialog_title, icon, icon_button, key_button, keys, tooltip,
};
use super::marks;
use super::theme::{self, MONO, Tokens};
use super::workspace::{SidebarMode, Workspace};
use crate::assets;
use crate::prefs::{FONT_MAX, FONT_MIN, SleepAfter, ThemeChoice};

// A few things worth changing, each saved the moment it changes.
impl Workspace {
    pub(super) fn render_settings(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> AnyElement {
        let t = theme::tokens(cx).clone();
        let prefs = self.prefs.clone();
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
                    theme::apply(&this.prefs, window.appearance(), cx);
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
        let default = self.default_program();
        let agents = &self.kennel.agents;
        let programs: Vec<Stateful<Div>> = Program::all(agents)
            .into_iter()
            .enumerate()
            .map(|(i, program)| {
                let chosen = program == default;
                let color = if chosen { t.text_primary } else { t.text_muted };
                let mark = marks::program(&program, agents, color).into_any_element();
                let label = program.label().to_string();
                segment(("program", i), label, Some(mark), chosen, &t).on_click(cx.listener(
                    move |this, _, _, cx| {
                        match &program {
                            Program::Builtin(provider) => {
                                this.prefs.provider = *provider;
                                this.prefs.agent = None;
                            }
                            Program::Agent(name) => this.prefs.agent = Some(name.clone()),
                        }
                        this.save_prefs();
                        cx.notify();
                    },
                ))
            })
            .collect();
        let providers = segments(programs, &t);
        let agents_section = self.render_agents(&t, cx);
        let sidebar = switch("sidebar-switch", shown, &t)
            .on_click(cx.listener(move |this, _, _, cx| this.set_sidebar(!shown, cx)));
        let hide_asleep = self.kennel.hide_asleep;
        let asleep = switch("asleep-switch", hide_asleep, &t).on_click(
            cx.listener(move |this, _, _, cx| this.set_hide_asleep(!hide_asleep, false, cx)),
        );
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
        let claude_usage = switch("claude-usage-switch", prefs.claude_usage, &t).on_click(
            cx.listener(|this, _, _, cx| {
                this.prefs.claude_usage = !this.prefs.claude_usage;
                this.save_prefs();
                cx.notify();
            }),
        );
        let sleep_idle = segments(
            SleepAfter::ALL.map(|after| {
                segment(
                    ("sleep-idle", after as usize),
                    after.label(),
                    None,
                    after == prefs.sleep_idle,
                    &t,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.prefs.sleep_idle = after;
                    this.save_prefs();
                    this.sync_meter(cx);
                    cx.notify();
                }))
            }),
            &t,
        );

        let page = div()
            .flex()
            .flex_col()
            .flex_none()
            .p(px(20.))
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
                "hide sleeping tabs in the sidebar",
                Some(muted("alt+shift+h. the tab you're on always shows", &t)),
                asleep.into_any_element(),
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
            ))
            .child(setting(
                "put idle tabs to sleep after",
                Some(muted("skips the tab you're on and any that are busy", &t)),
                sleep_idle,
                &t,
            ))
            .child(setting(
                "show claude usage",
                Some(muted(
                    "alt+l. claude tabs started from now on tell kennel through its status line",
                    &t,
                )),
                claude_usage.into_any_element(),
                &t,
            ))
            .child(agents_section);
        // The page scrolls under the footer once your agents make it taller
        // than the dialog may grow; the page itself never shrinks its rows.
        let body = div()
            .id("settings")
            .flex()
            .flex_col()
            .min_h_0()
            .overflow_y_scroll()
            .child(page);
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
            .min_h_0()
            .child(body)
            .child(footer.flex_none())
            .into_any_element()
    }
}

impl Workspace {
    // Your agents, each with a remove button, then the presets not added
    // yet and a way to add your own. Changes save to agents.json at once.
    fn render_agents(&self, t: &Tokens, cx: &mut Context<Workspace>) -> Div {
        let file = tilde(
            &self.kennel.state_dir().join("agents.json"),
            &self.kennel.home,
        );
        let agents = &self.kennel.agents;
        let rows = agents.iter().enumerate().map(|(i, agent)| {
            let name = agent.name.clone();
            let remove = icon_button(("agent-remove", i), IconName::Close.path(), t)
                .tooltip(tooltip("remove", None))
                .tooltip_show_delay(TOOLTIP_DELAY)
                .on_click(cx.listener(move |this, _, _, cx| this.remove_agent(&name, cx)));
            let commands = match &agent.resume {
                Some(resume) => format!("{}  ·  {resume}", agent.command),
                None => agent.command.clone(),
            };
            let program = Program::Agent(agent.name.clone());
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .h(px(32.))
                .child(marks::program(&program, agents, t.text_secondary))
                .child(
                    div()
                        .flex_none()
                        .text_color(t.text_primary)
                        .child(agent.name.clone()),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .font_family(MONO)
                        .text_size(px(12.))
                        .text_color(t.text_muted)
                        .child(commands),
                )
                .child(remove)
        });
        let presets: Vec<Stateful<Div>> = agents::presets()
            .into_iter()
            .filter(|p| self.kennel.agent(&p.name).is_none())
            .enumerate()
            .map(|(i, preset)| {
                let mark = marks::program(
                    &Program::Agent(preset.name.clone()),
                    std::slice::from_ref(&preset),
                    t.text_secondary,
                );
                chip(("preset", i), preset.name.clone(), Some(mark), t)
                    .on_click(cx.listener(move |this, _, _, cx| this.add_agent(preset.clone(), cx)))
            })
            .collect();
        let own = chip("agent-own", "your own...".into(), None, t)
            .on_click(cx.listener(|this, _, window, cx| this.open_agent_form(window, cx)));
        div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .pt(px(16.))
            .child(div().text_color(t.text_primary).child("agents"))
            .child(muted_text(
                format!("any coding CLI in a tab. saved in {file}"),
                t,
            ))
            .child(div().mt(px(4.)).flex().flex_col().children(rows))
            .child(
                div()
                    .mt(px(6.))
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(6.))
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(t.text_muted)
                            .child("add"),
                    )
                    .children(presets)
                    .child(own),
            )
    }

    // Picks up hand edits to agents.json wherever agents are picked from.
    pub(super) fn reload_agents(&mut self, cx: &mut Context<Workspace>) {
        if let Some(warning) = self.kennel.reload_agents() {
            self.toast(warning, true, cx);
        }
    }

    pub(super) fn add_agent(&mut self, agent: Agent, cx: &mut Context<Workspace>) {
        let name = agent.name.clone();
        match self.kennel.add_agent(agent) {
            Ok(()) => self.toast(format!("added {name}"), false, cx),
            Err(err) => self.toast(err, true, cx),
        }
        cx.notify();
    }

    fn remove_agent(&mut self, name: &str, cx: &mut Context<Workspace>) {
        if let Err(err) = self.kennel.remove_agent(name) {
            self.toast(err, true, cx);
            cx.notify();
            return;
        }
        if self.prefs.agent.as_deref() == Some(name) {
            self.prefs.agent = None;
            self.save_prefs();
        }
        cx.notify();
    }
}

// A small button in a row that wraps: a preset to add.
fn chip(id: impl Into<ElementId>, label: String, mark: Option<Div>, t: &Tokens) -> Stateful<Div> {
    let hover = t.hover;
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(6.))
        .h(px(26.))
        .px(px(8.))
        .rounded(px(6.))
        .border_1()
        .border_color(t.border)
        .text_size(px(12.))
        .text_color(t.text_secondary)
        .cursor_pointer()
        .hover(move |s| s.bg(hover))
        .children(mark)
        .child(label)
}

fn muted_text(text: String, t: &Tokens) -> Div {
    div()
        .text_size(px(12.))
        .line_height(px(16.))
        .text_color(t.text_muted)
        .child(text)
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

// Wraps onto more rows once your agents make it wider than the room.
fn segments(items: impl IntoIterator<Item = Stateful<Div>>, t: &Tokens) -> AnyElement {
    div()
        .flex()
        .flex_wrap()
        .max_w(px(330.))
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
    label: impl Into<SharedString>,
    mark: Option<AnyElement>,
    chosen: bool,
    t: &Tokens,
) -> Stateful<Div> {
    let hover = t.hover;
    div()
        .id(id)
        .flex()
        .h(px(24.))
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
        .child(label.into())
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
