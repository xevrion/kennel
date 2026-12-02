use gpui_kit::component::input::{InputState, Textarea, TextareaState};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use kennel::agents::Agent;
use kennel::folders::{self, env_text, parse_env};
use kennel::text::fit;

use super::controls::{
    Kind, bare_input, dialog_description, dialog_title, input_frame, input_frame_failed,
    key_button, keycap, start,
};
use super::style::px;
use super::style::{
    DIALOG_GAP, DIALOG_X, DIALOG_Y, FIELD_GAP, H_INPUT_INNER, R_AREA, S2, S4, S6, S8, Type,
    TypeExt, W_DIALOG_BUTTON,
};
use super::theme::{self, Tokens, mono};
use super::workspace::{Overlay, Workspace};
use crate::actions::ENV;
use crate::{keys, platform};

// Adding your own agent from the settings page: tab moves between the
// fields, enter adds it, esc goes back to the settings.
pub struct AgentForm {
    // Name, command, resume command, icon (Agent::mark).
    pub fields: [Entity<InputState>; 4],
    error: Option<String>,
}

// The first two are needed; the rest are marked optional.
const FIELDS: [(&str, &str); 4] = [
    ("Name", "my-agent"),
    ("Command", "my-agent --flag"),
    ("Resume command", "my-agent --continue"),
    (
        "Icon",
        "bot, cpu, star, terminal, globe, or two characters, in place of its logo",
    ),
];
const REQUIRED: usize = 2;
// What the resume command is for, said to the person filling it in.
const AGENT_NOTE: &str = "Waking a tab runs the resume command in its folder, so give one that \
     continues the latest session there. Left empty, waking starts the agent afresh.";
// Saving an account name on a folder whose variables send neither agent
// anywhere else.
const ACCOUNT_NEEDS_VARIABLE: &str =
    "Set CLAUDE_CONFIG_DIR or CODEX_HOME above to name its account, or leave the name empty";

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
            // Starting and resuming by id are set in agents.json by hand.
            ..Agent::default()
        }
    }

    // Tab goes through the fields and on to the buttons, and shift+tab
    // back, as in any dialog (keyboard.rs), so each field is a stop.
    pub fn make_tab_stops(&self, cx: &App) {
        for field in &self.fields {
            let _ = field.focus_handle(cx).tab_stop(true);
        }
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

// Whose variables the environment dialog edits: a folder's or a
// workspace's, by id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EnvFor {
    Folder(String),
    Space(String),
}

// A folder's or workspace's environment: KEY=VALUE lines its tabs start
// with. Enter makes a new line, so ctrl+s saves.
pub struct EnvForm {
    pub target: EnvFor,
    pub input: Entity<TextareaState>,
    // What the account the variables set goes by on the folder's tabs;
    // empty goes by the folder's name (folders::account_label).
    pub account: Entity<InputState>,
    error: Option<String>,
    account_error: Option<String>,
}

impl EnvForm {
    pub fn new(
        target: EnvFor,
        text: String,
        account: String,
        window: &mut Window,
        cx: &mut App,
    ) -> EnvForm {
        let input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(4, 10)
                .placeholder("CLAUDE_CONFIG_DIR=~/.claude-work\nCODEX_HOME=~/.codex-work")
                .default_value(text)
        });
        let account = cx.new(|cx| {
            let placeholder = match target {
                EnvFor::Folder(_) => "The folder's name",
                EnvFor::Space(_) => "The workspace's name",
            };
            let mut input = InputState::new(window, cx).placeholder(placeholder);
            input.set_value(account, window, cx);
            input
        });
        EnvForm {
            target,
            input,
            account,
            error: None,
            account_error: None,
        }
    }

    // Tab goes from the variables to the account name and on to the
    // buttons (keyboard.rs).
    pub fn make_tab_stops(&self, cx: &App) {
        let _ = self.account.focus_handle(cx).tab_stop(true);
    }

    #[cfg(debug_assertions)]
    pub fn set_account(&self, text: &str, window: &mut Window, cx: &mut App) {
        self.account.update(cx, |input, cx| {
            input.set_value(text.to_string(), window, cx)
        });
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
                self.welcome.recheck();
                self.done(format!("Added {}", fit(&name, 24)), cx);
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
        let Some((env, account)) = self
            .kennel
            .folder(&folder)
            .map(|f| (env_text(&f.env), f.account.clone().unwrap_or_default()))
        else {
            return;
        };
        self.open_env_with(folder, env, account, window, cx);
    }

    // The folder's dialog with this text typed in it.
    pub(super) fn open_env_with(
        &mut self,
        folder: String,
        text: String,
        account: String,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let form = EnvForm::new(EnvFor::Folder(folder), text, account, window, cx);
        self.open_overlay(Overlay::Env(form), window, cx);
    }

    // A workspace's environment, from "Another account…" in its account
    // list. With no variables yet it starts on a second claude account,
    // the cursor at the end for its name.
    pub(super) fn open_space_env(
        &mut self,
        space: usize,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let Some(s) = self.kennel.spaces.get(space) else {
            return;
        };
        let env = match s.env.is_empty() {
            true => "CLAUDE_CONFIG_DIR=~/.claude-".to_string(),
            false => env_text(&s.env),
        };
        let account = s.account.clone().unwrap_or_default();
        let form = EnvForm::new(EnvFor::Space(s.id.clone()), env, account, window, cx);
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
        let account = form.account.read(cx).value().trim().to_string();
        match parse_env(&text) {
            // A name only ever names the account these variables set; on a
            // folder that sets none it would change nothing.
            Ok(env) if !account.is_empty() && !folders::sets_account(&env) => {
                form.error = None;
                form.account_error = Some(ACCOUNT_NEEDS_VARIABLE.to_string());
                self.overlay = Some(Overlay::Env(form));
                cx.notify();
            }
            Ok(env) => {
                let target = form.target.clone();
                // Back in its place, so it closes as esc would close it. A
                // question about the tabs' accounts may follow, and "Keep
                // it" there brings the dialog back as you left it.
                self.overlay = Some(Overlay::Env(form));
                self.close_overlay(window, cx);
                match target {
                    EnvFor::Folder(id) => {
                        let typed = Some((text, account.clone()));
                        self.change_folder_env(id, env, account, typed, window, cx)
                    }
                    EnvFor::Space(id) => {
                        let typed = Some((text, account.clone()));
                        self.change_space_env(id, env, account, typed, window, cx)
                    }
                }
            }
            Err(err) => {
                form.error = Some(err);
                form.account_error = None;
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
        // The optional fields say so after their name, quieter.
        let field =
            |(i, (input, (name, _))): (usize, (&Entity<InputState>, (&'static str, &str)))| {
                let focused = input.focus_handle(cx).is_focused(window);
                let label = field_label(name, &t).when(i >= REQUIRED, |el| {
                    el.flex()
                        .gap(px(S4))
                        .child(div().text_color(t.text_muted).child("· optional"))
                });
                div().flex().flex_col().child(label).child(
                    input_frame(&t, focused)
                        .font_family(mono())
                        .child(bare_input(input, name, Type::Body, H_INPUT_INNER)),
                )
            };
        let fields = form.fields.iter().zip(FIELDS).enumerate().map(field);
        let mut column = div().mt(px(FIELD_GAP)).flex().flex_col();
        for (i, field) in fields.enumerate() {
            column = column.child(field.when(i > 0, |el| el.mt(px(FIELD_GAP))));
        }
        let body = dialog_body("Add Your Own Agent", Some(AGENT_NOTE), &t)
            .child(column)
            .children(form.error.clone().map(|err| field_error(err, &t)))
            .child(
                dialog_footer()
                    .child(
                        dialog_button("agent-cancel", "Back", "esc", Kind::Ghost, &t).on_click(
                            cx.listener(|this, _, window, cx| this.open_settings(window, cx)),
                        ),
                    )
                    .child(
                        dialog_button("agent-add", "Add Agent", "enter", Kind::Primary, &t)
                            .on_click(cx.listener(|this, _, window, cx| {
                                if let Some(Overlay::Agent(form)) = this.overlay.take() {
                                    this.submit_agent(form, window, cx);
                                }
                            })),
                    ),
            );
        body.into_any_element()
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
        let (name, about) = match &form.target {
            EnvFor::Folder(id) => (
                self.kennel
                    .folder(id)
                    .map_or(String::new(), |f| fit(&f.name, 30)),
                "One KEY=VALUE per line. Tabs in this folder start with them, over their workspace's, so CLAUDE_CONFIG_DIR or CODEX_HOME here makes it another account; an empty CLAUDE_CONFIG_DIR= starts them with it unset, on the default account. A leading ~ is your home. Running tabs keep theirs until they start again.",
            ),
            EnvFor::Space(id) => (
                (self.kennel.spaces.iter().find(|s| s.id == *id))
                    .map_or(String::new(), |s| fit(&s.name, 30)),
                "One KEY=VALUE per line. Tabs in this workspace start with these, and a folder's own win, so CLAUDE_CONFIG_DIR or CODEX_HOME here puts the workspace on another account. A leading ~ is your home. Running tabs keep theirs until they start again.",
            ),
        };
        let focused = form.input.focus_handle(cx).is_focused(window);
        let failed = form.error.is_some();
        // The input frame, grown to hold lines. The textarea keeps a 10 px
        // inset of its own inside it, which makes the 10 and 12 around the
        // text.
        let field = input_frame_failed(&t, focused, failed)
            .h_auto()
            .rounded(px(R_AREA))
            .px(px(S2))
            .py(px(0.))
            .typ(Type::Mono)
            .child(
                Textarea::new(&form.input)
                    .aria_label("Environment variables")
                    .appearance(false)
                    .px_0()
                    .py_0()
                    .typ(Type::Mono),
            );
        // The name the account goes by on the folder's tabs, which matters
        // only once the variables point claude or codex elsewhere.
        let account_focused = form.account.focus_handle(cx).is_focused(window);
        let account = div()
            .mt(px(FIELD_GAP))
            .flex()
            .flex_col()
            .child(
                field_label("Account name", &t).flex().gap(px(S4)).child(
                    div()
                        .text_color(t.text_muted)
                        .child("· optional, for the account set above"),
                ),
            )
            .child(input_frame(&t, account_focused).child(bare_input(
                &form.account,
                "Account name",
                Type::Body,
                H_INPUT_INNER,
            )))
            .children(form.account_error.clone().map(|err| field_error(err, &t)));
        div()
            .key_context(ENV)
            .child(
                dialog_body(format!("Environment for {name}"), Some(about), &t)
                    .child(div().mt(px(FIELD_GAP)).child(field))
                    .children(form.error.clone().map(|err| field_error(err, &t)))
                    .child(account)
                    .child(
                        dialog_footer()
                            .child(
                                dialog_button("env-cancel", "Cancel", "esc", Kind::Ghost, &t)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.close_overlay(window, cx)
                                    })),
                            )
                            .child(
                                dialog_button(
                                    "env-save",
                                    "Save",
                                    &keys::key("env-save"),
                                    Kind::Primary,
                                    &t,
                                )
                                .on_click(cx.listener(
                                    |this, _, window, cx| {
                                        if let Some(Overlay::Env(form)) = this.overlay.take() {
                                            this.submit_env(form, window, cx);
                                        }
                                    },
                                )),
                            ),
                    ),
            )
            .into_any_element()
    }
}

// The anatomy every dialog shares: 24 px at the sides and 20 above and
// below, the 17 px title, an optional line under it, then the body and a
// footer the caller adds. Each part of the body starts FIELD_GAP under
// the one before, so the rhythm is even down the dialog.
pub(super) fn dialog_body(
    title: impl Into<SharedString>,
    description: Option<&'static str>,
    t: &Tokens,
) -> Div {
    div()
        .flex()
        .flex_col()
        .px(px(DIALOG_X))
        .pt(px(DIALOG_Y))
        .pb(px(DIALOG_Y))
        .child(dialog_title(title, t))
        .children(description.map(|text| {
            // A node of its own, so a screen reader can reach it: gpui
            // makes none of plain text.
            dialog_description(text, t)
                .id("dialog-description")
                .role(Role::Label)
                .aria_value(text)
        }))
}

// What a field is, 8 px above it: a quiet section label, 13 px medium in
// the muted tone, so the fields and the title lead.
pub(super) fn field_label(text: &'static str, t: &Tokens) -> Div {
    div()
        .mb(px(S8))
        .typ(Type::Heading)
        .text_color(t.text_muted)
        .child(text)
}

// A dialog's button in its footer: a key button never narrower than
// W_DIALOG_BUTTON, so a one-word answer is still a good target.
pub(super) fn dialog_button(
    id: impl Into<ElementId>,
    label: &str,
    combo: &str,
    kind: Kind,
    t: &Tokens,
) -> Stateful<Div> {
    key_button(id, label, combo, kind, t).min_w(px(W_DIALOG_BUTTON))
}

// What went wrong, under the field it went wrong in. Only the text is red;
// the field's edge says where.
pub(super) fn field_error(text: impl Into<SharedString>, t: &Tokens) -> Div {
    let text: SharedString = text.into();
    div()
        .mt(px(S6))
        .typ(Type::Small)
        .text_color(t.danger_text)
        .child(text)
}

// The buttons, bottom right, with no keys beside them: a button's key is in
// its tooltip. Callers add them with the main one last; where the system
// puts it first (platform::window::PRIMARY_FIRST), the row runs the other
// way, still packed to the right.
pub(super) fn dialog_footer() -> Div {
    let row = div().mt(px(DIALOG_GAP)).flex().gap(px(S8));
    if platform::window::PRIMARY_FIRST {
        row.flex_row_reverse().justify_start()
    } else {
        row.justify_end()
    }
}

// Text with the keys it names drawn as keycaps, and paths set in mono and
// shortened from the start so their last folder shows. Text with neither
// stays one run and wraps like any other.
pub(super) fn prose(text: &str, role: Type, color: Hsla, t: &Tokens) -> Div {
    prose_with(text, role, color, true, t)
}

// The same with the keys it names left as words in its own tone, for a
// row whose control is the point and whose words only mention the keys
// (settings' rows), where keycaps would outshout the control.
pub(super) fn prose_quiet_keys(text: &str, role: Type, color: Hsla, t: &Tokens) -> Div {
    prose_with(text, role, color, false, t)
}

fn prose_with(text: &str, role: Type, color: Hsla, keycaps: bool, t: &Tokens) -> Div {
    let el = div().typ(role).text_color(color);
    let special = |word: &str| match Word::of(word).0 {
        Word::Plain => false,
        Word::Keys => keycaps,
        Word::Path => true,
    };
    if !text.split(' ').any(special) {
        return el.child(text.to_string());
    }
    // About a space's width at the role's size. Every word is one line of
    // the role tall, keycaps too, so lines naming a key keep the rhythm of
    // those that don't.
    let (size, line, _) = role.metrics();
    el.flex()
        .flex_wrap()
        .items_center()
        .gap_x(px((size * 0.28).round()))
        .children(text.split(' ').filter(|w| !w.is_empty()).map(|word| {
            let (kind, core, tail) = Word::of(word);
            let core: AnyElement = match kind {
                Word::Plain => return word.to_string().into_any_element(),
                Word::Keys if !keycaps => return word.to_string().into_any_element(),
                Word::Keys => keycap(core, t).into_any_element(),
                // Shortened further from the start when even that is wider
                // than the text, as in a narrow toast.
                Word::Path => div()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis_start()
                    .typ(Type::Mono)
                    .text_size(px(size.min(12.)))
                    .child(start(core, PATH_CHARS))
                    .into_any_element(),
            };
            div()
                .flex()
                .items_center()
                .max_w_full()
                .h(px(line))
                .child(core)
                .when(!tail.is_empty(), |el| el.child(tail.to_string()))
                .into_any_element()
        }))
}

// A path in running text keeps at most this many characters.
pub(super) const PATH_CHARS: usize = 34;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Word {
    Plain,
    Keys,
    Path,
}

impl Word {
    // What a word is, and the word without the punctuation after it.
    fn of(word: &str) -> (Word, &str, &str) {
        let core = word.trim_end_matches(['.', ',', ':', ';', ')']);
        let tail = &word[core.len()..];
        // Keys as each system writes them: alt+k, win+k, and the Mac's ⇧⌘K.
        let modifier = ["alt+", "ctrl+", "shift+", "super+", "cmd+", "win+"]
            .iter()
            .any(|m| core.starts_with(m));
        let glyphs = core.starts_with(['⌃', '⌥', '⇧', '⌘']) && core.chars().count() > 1;
        let kind = if (modifier && core.len() > 4) || glyphs {
            Word::Keys
        } else if (core.starts_with("~/") || core.starts_with('/')) && core.len() > 2 {
            Word::Path
        } else {
            Word::Plain
        };
        (kind, core, tail)
    }
}

#[cfg(test)]
mod tests {
    use super::Word;

    #[test]
    fn keys_and_paths_are_found_in_running_text() {
        assert_eq!(Word::of("ctrl+shift+t,"), (Word::Keys, "ctrl+shift+t", ","));
        assert_eq!(Word::of("alt+g"), (Word::Keys, "alt+g", ""));
        assert_eq!(Word::of("ctrl+-,"), (Word::Keys, "ctrl+-", ","));
        assert_eq!(Word::of("ctrl+="), (Word::Keys, "ctrl+=", ""));
        assert_eq!(Word::of("⇧⌘T."), (Word::Keys, "⇧⌘T", "."));
        assert_eq!(Word::of("win+k"), (Word::Keys, "win+k", ""));
        assert_eq!(
            Word::of("~/Coding/kennel."),
            (Word::Path, "~/Coding/kennel", ".")
        );
        assert_eq!(Word::of("/tmp/x:"), (Word::Path, "/tmp/x", ":"));
        assert_eq!(Word::of("closed"), (Word::Plain, "closed", ""));
        assert_eq!(Word::of("1/2"), (Word::Plain, "1/2", ""));
        assert_eq!(Word::of("/"), (Word::Plain, "/", ""));
    }
}
