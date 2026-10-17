use gpui_kit::component::input::{InputState, Textarea, TextareaState};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use kennel::agents::Agent;
use kennel::folders::{env_text, parse_env};
use kennel::text::fit;

use super::controls::{Kind, bare_input, dialog_title, focus_glow, key_button};
use super::theme::{self, MONO, Tokens};
use super::workspace::{Overlay, Workspace};
use crate::actions::ENV;

// Adding your own agent from the settings page: tab moves between the
// fields, enter adds it, esc goes back to the settings.
pub struct AgentForm {
    // Name, command, resume command, mark.
    pub fields: [Entity<InputState>; 4],
    error: Option<String>,
}

const FIELDS: [(&str, &str); 4] = [
    ("name", "my-agent"),
    ("command", "my-agent --flag"),
    ("resume command, optional", "my-agent --continue"),
    (
        "mark, optional",
        "bot, cpu, star, terminal, globe, or a character",
    ),
];

impl AgentForm {
    pub fn new(window: &mut Window, cx: &mut App) -> AgentForm {
        let fields =
            FIELDS.map(|(_, hint)| cx.new(|cx| InputState::new(window, cx).placeholder(hint)));
        AgentForm {
            fields,
            error: None,
        }
    }

    pub fn focus(&self, cx: &App) -> FocusHandle {
        self.fields[0].focus_handle(cx)
    }

    fn text(&self, field: usize, cx: &App) -> String {
        self.fields[field].read(cx).value().to_string()
    }

    fn agent(&self, cx: &App) -> Agent {
        let optional = |text: String| Some(text).filter(|t| !t.trim().is_empty());
        Agent {
            name: self.text(0, cx),
            command: self.text(1, cx),
            resume: optional(self.text(2, cx)),
            mark: optional(self.text(3, cx)),
        }
    }

    // Tab and shift+tab, wrapping at the ends.
    pub fn next_field(&self, window: &mut Window, cx: &mut App) {
        let at = self
            .fields
            .iter()
            .position(|f| f.focus_handle(cx).is_focused(window))
            .unwrap_or(0);
        let next = self.fields[(at + 1) % self.fields.len()].focus_handle(cx);
        window.focus(&next, cx);
    }

    #[cfg(debug_assertions)]
    pub fn set(&self, field: usize, text: &str, window: &mut Window, cx: &mut App) {
        if let Some(input) = self.fields.get(field) {
            input.update(cx, |input, cx| {
                input.set_value(text.to_string(), window, cx)
            });
        }
    }
}

// A folder's environment: KEY=VALUE lines its tabs start with. Enter makes
// a new line, so ctrl+s saves.
pub struct EnvForm {
    pub folder: String,
    pub input: Entity<TextareaState>,
    error: Option<String>,
}

impl EnvForm {
    pub fn new(folder: String, text: String, window: &mut Window, cx: &mut App) -> EnvForm {
        let input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(4, 10)
                .placeholder("CLAUDE_CONFIG_DIR=~/.claude-work\nCODEX_HOME=~/.codex-work")
                .default_value(text)
        });
        EnvForm {
            folder,
            input,
            error: None,
        }
    }

    #[cfg(debug_assertions)]
    pub fn set(&self, text: &str, window: &mut Window, cx: &mut App) {
        self.input.update(cx, |input, cx| {
            input.set_value(text.to_string(), window, cx)
        });
    }
}

impl Workspace {
    pub(super) fn open_agent_form(&mut self, window: &mut Window, cx: &mut Context<Workspace>) {
        let form = AgentForm::new(window, cx);
        self.open_overlay(Overlay::Agent(form), window, cx);
    }

    pub(super) fn submit_agent(
        &mut self,
        mut form: AgentForm,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let agent = form.agent(cx);
        let name = agent.name.trim().to_string();
        match self.kennel.add_agent(agent) {
            Ok(()) => {
                self.toast(format!("added {}", fit(&name, 24)), false, cx);
                // Back in its place, so settings takes over its scrim.
                self.overlay = Some(Overlay::Agent(form));
                self.open_settings(window, cx);
            }
            Err(err) => {
                form.error = Some(err);
                self.overlay = Some(Overlay::Agent(form));
                cx.notify();
            }
        }
    }

    pub(super) fn open_env(
        &mut self,
        folder: String,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let Some(env) = self.kennel.folder(&folder).map(|f| env_text(&f.env)) else {
            return;
        };
        let form = EnvForm::new(folder, env, window, cx);
        self.open_overlay(Overlay::Env(form), window, cx);
    }

    // Running tabs keep the environment they started with.
    pub(super) fn submit_env(
        &mut self,
        mut form: EnvForm,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let text = form.input.read(cx).value().to_string();
        match parse_env(&text) {
            Ok(env) => {
                let count = env.len();
                self.kennel.set_folder_env(&form.folder, env);
                self.save(cx);
                // Back in its place, so it fades out like any dialog.
                self.overlay = Some(Overlay::Env(form));
                self.close_overlay(window, cx);
                let saved = match count {
                    0 => "folder environment cleared".to_string(),
                    1 => "saved 1 variable. new tabs in the folder get it".to_string(),
                    n => format!("saved {n} variables. new tabs in the folder get them"),
                };
                self.toast(saved, false, cx);
            }
            Err(err) => {
                form.error = Some(err);
                self.overlay = Some(Overlay::Env(form));
                cx.notify();
            }
        }
    }

    pub(super) fn render_agent_form(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> AnyElement {
        let t = theme::tokens(cx).clone();
        let Some(Overlay::Agent(form)) = &self.overlay else {
            return Empty.into_any_element();
        };
        let fields = form.fields.iter().zip(FIELDS).map(|(input, (name, _))| {
            let focused = input.focus_handle(cx).is_focused(window);
            div()
                .mt(px(12.))
                .child(label(name, if focused { t.accent } else { t.text_muted }))
                .child(
                    frame(focused, false, &t)
                        .h(px(32.))
                        .font_family(MONO)
                        .child(bare_input(input, 13., 30.)),
                )
        });
        let body = div()
            .flex()
            .flex_col()
            .p(px(20.))
            .child(dialog_title("add your own agent"))
            .child(hint(
                "kennel can't learn its session ids, so the resume command should pick up the latest session in the folder.",
                &t,
            ))
            .children(fields)
            .children(form.error.clone().map(|err| error(err, &t)));
        let footer = footer(&t)
            .child(
                key_button("agent-cancel", "back", "esc", Kind::Ghost, &t)
                    .on_click(cx.listener(|this, _, window, cx| this.open_settings(window, cx))),
            )
            .child(
                key_button("agent-add", "add", "enter", Kind::Primary, &t).on_click(cx.listener(
                    |this, _, window, cx| {
                        if let Some(Overlay::Agent(form)) = this.overlay.take() {
                            this.submit_agent(form, window, cx);
                        }
                    },
                )),
            );
        div()
            .flex()
            .flex_col()
            .child(body)
            .child(footer)
            .into_any_element()
    }

    pub(super) fn render_env_form(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> AnyElement {
        let t = theme::tokens(cx).clone();
        let Some(Overlay::Env(form)) = &self.overlay else {
            return Empty.into_any_element();
        };
        let name = self
            .kennel
            .folder(&form.folder)
            .map_or(String::new(), |f| fit(&f.name, 30));
        let focused = form.input.focus_handle(cx).is_focused(window);
        let field = frame(focused, form.error.is_some(), &t)
            .mt(px(16.))
            .py(px(6.))
            .font_family(MONO)
            .child(
                Textarea::new(&form.input)
                    .appearance(false)
                    .px_0()
                    .py_0()
                    .text_size(px(13.)),
            );
        let body = div()
            .flex()
            .flex_col()
            .p(px(20.))
            .child(dialog_title(format!("environment for {name}")))
            .child(hint(
                "one KEY=VALUE per line. tabs in this folder start with them, so CLAUDE_CONFIG_DIR or CODEX_HOME here makes it another account. a leading ~ is your home. running tabs keep theirs until they start again.",
                &t,
            ))
            .child(field)
            .children(form.error.clone().map(|err| error(err, &t)));
        let footer = footer(&t)
            .child(
                key_button("env-cancel", "cancel", "esc", Kind::Ghost, &t)
                    .on_click(cx.listener(|this, _, window, cx| this.close_overlay(window, cx))),
            )
            .child(
                key_button("env-save", "save", "ctrl+s", Kind::Primary, &t).on_click(cx.listener(
                    |this, _, window, cx| {
                        if let Some(Overlay::Env(form)) = this.overlay.take() {
                            this.submit_env(form, window, cx);
                        }
                    },
                )),
            );
        div()
            .key_context(ENV)
            .flex()
            .flex_col()
            .child(body)
            .child(footer)
            .into_any_element()
    }
}

// The field look the new tab dialog uses: accent border and glow on focus.
fn frame(focused: bool, failed: bool, t: &Tokens) -> Div {
    div()
        .flex()
        .items_center()
        .px(px(10.))
        .rounded(px(6.))
        .bg(t.bg_pane)
        .border_1()
        .border_color(match (failed, focused) {
            (true, _) => t.danger,
            (false, true) => t.accent,
            (false, false) => t.border,
        })
        .when(focused && !failed, |el| el.shadow(focus_glow(t)))
}

fn label(text: &'static str, color: Hsla) -> Div {
    div()
        .mb(px(6.))
        .text_size(px(12.))
        .line_height(px(16.))
        .text_color(color)
        .child(text)
}

fn hint(text: &'static str, t: &Tokens) -> Div {
    div()
        .mt(px(6.))
        .text_size(px(12.))
        .line_height(px(16.))
        .text_color(t.text_muted)
        .child(text)
}

fn error(text: String, t: &Tokens) -> Div {
    div()
        .mt(px(8.))
        .text_size(px(12.))
        .line_height(px(16.))
        .text_color(t.danger)
        .child(text)
}

fn footer(t: &Tokens) -> Div {
    div()
        .flex()
        .justify_end()
        .gap(px(8.))
        .px(px(20.))
        .py(px(16.))
        .border_t_1()
        .border_color(t.border)
}
