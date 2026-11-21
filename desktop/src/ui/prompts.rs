// Saved prompts (crate::prompts): the key or the tab's menu lists them, and
// picking one types it into the tab as a paste would go, bracketed when the
// program asked for it. Enter goes after it only for a prompt saved to send;
// otherwise it waits in the prompt, and the tab gets the keys so enter is
// yours to press. The settings list them, with a dialog to add or change
// one, and each change is saved to desktop.json at once.

use gpui_kit::component::input::InputState;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use kennel::term::Activity;
use kennel::text::fit;

use super::controls::{
    Kind, Named, Size, bare_input, button_sized, icon_button, input_frame_failed, key_button,
    switch_row, tooltip, tooltip_delay,
};
use super::forms::{dialog_body, dialog_footer, field_error};
use super::menu::{MENU_WIDTH, Menu};
use super::settings::Section;
use super::style::px;
use super::style::{H_INPUT_INNER, H_PANE_HEADER, H_SETTING_ROW, S2, S8, S16, S24, Type, TypeExt};
use super::theme::{self, Tokens};
use super::workspace::{Overlay, Workspace};
use crate::actions::SavedPrompts;
use crate::app::{Status, Tab};
use crate::assets;
use crate::prompts::{self, SavedPrompt, one_line};

pub(super) const ICON: &str = "icons/message-square-text.svg";
// Beside a prompt that is sent, in the menus and the settings.
pub(super) const SENDS: &str = "+ enter";
const SEND_LABEL: &str = "Press enter after it";
pub(super) const ADD_LABEL: &str = "Add a prompt…";
const DESCRIPTION: &str = "kennel types it into the tab as a paste would go. enter is yours \
                           to press, unless it is set to go after it.";
// The longest a prompt is in a toast or a button's name, in characters.
const SAID_CHARS: usize = 40;
const NAME_CHARS: usize = 24;

pub struct PromptForm {
    // The prompt it changes, by its place in the list; None adds one.
    at: Option<usize>,
    pub input: Entity<InputState>,
    send: bool,
    error: Option<String>,
}

impl PromptForm {
    fn new(
        at: Option<usize>,
        now: Option<&SavedPrompt>,
        window: &mut Window,
        cx: &mut App,
    ) -> PromptForm {
        let text = now.map(|p| p.text.clone()).unwrap_or_default();
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("run the tests and fix what fails")
                .default_value(text)
        });
        input.update(cx, |input, cx| input.select_all(window, cx));
        PromptForm {
            at,
            input,
            send: now.is_some_and(|p| p.send),
            error: None,
        }
    }

    #[cfg(debug_assertions)]
    pub fn set(&mut self, text: &str, send: bool, window: &mut Window, cx: &mut App) {
        self.send = send;
        self.input.update(cx, |input, cx| {
            input.set_value(text.to_string(), window, cx)
        });
    }
}

// What a saved prompt's toast and buttons call it: “/compact”.
fn said(text: &str) -> String {
    format!("“{}”", fit(&one_line(text), SAID_CHARS))
}

// The name of a row's edit and delete buttons, by the prompt they act on.
fn edit_name(prompt: &SavedPrompt) -> String {
    format!("Edit {}", said(&prompt.text))
}

fn delete_name(prompt: &SavedPrompt) -> String {
    format!("Delete {}", said(&prompt.text))
}

// Why nothing can be typed into the tab now, or None when it can. A tab
// waiting on you never gets it, since what kennel types could answer the
// question it asks.
fn refusal(tab: &Tab) -> Option<String> {
    let name = fit(&tab.name(), NAME_CHARS);
    match &tab.status {
        Status::Running(run) if !run.started => {
            Some(format!("{name} is still starting. Try again once it is up"))
        }
        Status::Running(_) if tab.activity == Activity::Blocked => {
            Some(format!("{name} is waiting on you. Answer it first"))
        }
        Status::Running(_) => None,
        Status::Holding { .. } => {
            Some(format!("{name} is still starting. Try again once it is up"))
        }
        _ => Some(format!("Wake {name} first")),
    }
}

impl Workspace {
    // The key: the saved prompts for the tab you are in, hanging from its
    // pane's more button like the tab's menu.
    pub(super) fn saved_prompts(
        &mut self,
        _: &SavedPrompts,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.make_way(window, cx) {
            return;
        }
        let Some(tab) = self.kennel.tab() else {
            return;
        };
        if let Some(text) = refusal(tab) {
            self.toast(text, false, cx);
            return;
        }
        let at = window.viewport_size();
        // Centered under the pane's header when the more button isn't
        // drawn to hang it from.
        let fallback = point(at.width / 2. - px(MENU_WIDTH / 2.), px(H_PANE_HEADER + S24));
        let menu = Menu::prompts(
            tab.id,
            self.prefs.prompts.clone(),
            self.more_button.get(),
            fallback,
        );
        self.open_overlay(Overlay::Menu(menu), window, cx);
    }

    // Types the saved prompt at `at` into the tab, and enter after it when
    // the prompt says to.
    pub(super) fn send_saved_prompt(
        &mut self,
        id: u64,
        at: usize,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let Some(prompt) = self.prefs.prompts.get(at).cloned() else {
            return;
        };
        let Some(index) = self.kennel.index_of(id) else {
            return;
        };
        let tab = &self.kennel.tabs[index];
        if let Some(text) = refusal(tab) {
            self.toast(text, false, cx);
            return;
        }
        let Some(view) = tab.view().cloned() else {
            return;
        };
        let name = fit(&tab.name(), NAME_CHARS);
        if prompt.send {
            view.update(cx, |view, cx| view.send_message(&prompt.text, cx));
            if !self.kennel.in_sight(index) {
                self.done(format!("Sent {} to {name}", said(&prompt.text)), cx);
            }
        } else {
            view.update(cx, |view, cx| view.type_text(&prompt.text, cx));
            // It waits for enter there, so that is where the keys go.
            self.show(index, window, cx);
            self.focus_active(window, cx);
        }
        cx.notify();
    }

    // "Edit saved prompts…" in the menus.
    pub(super) fn manage_prompts(&mut self, window: &mut Window, cx: &mut Context<Workspace>) {
        self.open_settings_at(Section::Agents, window, cx);
    }

    pub(super) fn open_prompt_form(
        &mut self,
        at: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let now = at.and_then(|i| self.prefs.prompts.get(i));
        let form = PromptForm::new(at, now, window, cx);
        self.open_overlay(Overlay::Prompt(form), window, cx);
    }

    pub(super) fn submit_prompt_form(
        &mut self,
        mut form: PromptForm,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let text = form.input.read(cx).value().to_string();
        match prompts::put(&mut self.prefs.prompts, &text, form.send, form.at) {
            Ok(at) => {
                self.save_prefs();
                let saved = self.prefs.prompts[at].clone();
                // Back in its place, so the settings take over its scrim.
                let added = form.at.is_none();
                self.overlay = Some(Overlay::Prompt(form));
                self.open_settings_at(Section::Agents, window, cx);
                self.return_to_control(if added {
                    ADD_LABEL.to_string()
                } else {
                    edit_name(&saved)
                });
                self.done(format!("Saved {}", said(&saved.text)), cx);
            }
            Err(err) => {
                form.error = Some(err.to_string());
                self.overlay = Some(Overlay::Prompt(form));
                cx.notify();
            }
        }
    }

    // Esc goes back to the settings it was opened from.
    pub(super) fn cancel_prompt_form(&mut self, window: &mut Window, cx: &mut Context<Workspace>) {
        self.open_settings_at(Section::Agents, window, cx);
    }

    pub(super) fn delete_prompt(&mut self, at: usize, cx: &mut Context<Workspace>) {
        if at >= self.prefs.prompts.len() {
            return;
        }
        let gone = self.prefs.prompts.remove(at);
        self.save_prefs();
        self.done(format!("Deleted {}", said(&gone.text)), cx);
        cx.notify();
    }

    // The settings row's button.
    pub(super) fn add_prompt_control(&self, t: &Tokens, cx: &mut Context<Workspace>) -> AnyElement {
        button_sized("prompt-add", ADD_LABEL, Kind::Secondary, Size::Md, t)
            .on_click(cx.listener(|this, _, window, cx| this.open_prompt_form(None, window, cx)))
            .into_any_element()
    }

    // Each saved prompt on one line of the settings card, "+ enter" by one
    // that is sent, with a button to change it and one to delete it, 2 px
    // apart as icon buttons are in a header. With none saved, one line says
    // so where the first would be.
    pub(super) fn prompt_rows(&self, t: &Tokens, cx: &mut Context<Workspace>) -> Vec<AnyElement> {
        let line = || {
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(S8))
                .min_h(px(H_SETTING_ROW))
                .border_t_1()
                .border_color(t.divider)
        };
        if self.prefs.prompts.is_empty() {
            let none = line()
                .typ(Type::Small)
                .text_color(t.text_muted)
                .child("No saved prompts");
            return vec![none.into_any_element()];
        }
        self.prefs
            .prompts
            .iter()
            .enumerate()
            .map(|(i, prompt)| {
                let edit = edit_name(prompt);
                let delete = delete_name(prompt);
                let edit = icon_button(("prompt-edit", i), assets::PENCIL, &edit, t)
                    .tooltip(tooltip(edit, None))
                    .tooltip_show_delay(tooltip_delay())
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.open_prompt_form(Some(i), window, cx)
                    }));
                let delete = icon_button(("prompt-delete", i), assets::TRASH, &delete, t)
                    .tooltip(tooltip(delete, None))
                    .tooltip_show_delay(tooltip_delay())
                    .on_click(cx.listener(move |this, _, _, cx| this.delete_prompt(i, cx)));
                line()
                    .id(("prompt-row", i))
                    .named_group(said(&prompt.text))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .typ(Type::Body)
                            .text_color(t.text_primary)
                            .child(one_line(&prompt.text)),
                    )
                    .when(prompt.send, |el| {
                        el.child(
                            div()
                                .flex_none()
                                .typ(Type::Small)
                                .text_color(t.text_muted)
                                .child(SENDS),
                        )
                    })
                    // The hit areas' own margin keeps the trash's face in
                    // line with the card's other controls.
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .mr(px(-S2))
                            .child(edit)
                            .child(delete),
                    )
                    .into_any_element()
            })
            .collect()
    }

    pub(super) fn render_prompt_form(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> AnyElement {
        let t = theme::tokens(cx).clone();
        let calm = self.calm(cx);
        let Some(Overlay::Prompt(form)) = &self.overlay else {
            return Empty.into_any_element();
        };
        let send = form.send;
        let knob = self.fx.knob("prompt-send", send, calm);
        let Some(Overlay::Prompt(form)) = &self.overlay else {
            return Empty.into_any_element();
        };
        let focused = form.input.focus_handle(cx).is_focused(window);
        let failed = form.error.is_some();
        let field = input_frame_failed(&t, focused, failed).child(bare_input(
            &form.input,
            "Prompt",
            Type::Body,
            H_INPUT_INNER,
        ));
        // A switch row like the new tab dialog's, its fill past the
        // column's edges while the label lines up with the field.
        let toggle = switch_row(
            "prompt-send",
            SEND_LABEL,
            SEND_LABEL,
            None,
            send,
            knob,
            true,
            &t,
        )
        .mt(px(S8))
        .on_click(cx.listener(|this, _, _, cx| {
            if let Some(Overlay::Prompt(form)) = &mut this.overlay {
                form.send = !form.send;
                cx.notify();
            }
        }));
        let title = match form.at {
            Some(_) => "Edit saved prompt",
            None => "Add a saved prompt",
        };
        dialog_body(title, Some(DESCRIPTION), &t)
            .child(div().mt(px(S16)).child(field))
            .children(form.error.clone().map(|err| field_error(err, &t)))
            .child(toggle)
            .child(
                dialog_footer()
                    .child(
                        key_button("prompt-cancel", "Cancel", "esc", Kind::Ghost, &t).on_click(
                            cx.listener(|this, _, window, cx| this.cancel_prompt_form(window, cx)),
                        ),
                    )
                    .child(
                        key_button("prompt-save", "Save", "enter", Kind::Primary, &t).on_click(
                            cx.listener(|this, _, window, cx| {
                                if let Some(Overlay::Prompt(form)) = this.overlay.take() {
                                    this.submit_prompt_form(form, window, cx);
                                }
                            }),
                        ),
                    ),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::super::headless::Headless;
    use super::super::workspace::Overlay;
    use super::{ADD_LABEL, delete_name, edit_name, said};
    use crate::prompts::{SavedPrompt, defaults};
    use kennel::provider::Provider;
    use kennel::state::TabSpec;

    fn shell() -> TabSpec {
        TabSpec {
            name: Some("api".into()),
            cwd: "/".into(),
            provider: Provider::Shell,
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
            chosen_account: None,
        }
    }

    fn prompts(h: &mut Headless) -> Vec<SavedPrompt> {
        h.read(|this, _, _| this.prefs.prompts.clone())
    }

    #[test]
    fn adding_a_prompt_in_settings_saves_it_and_gives_the_keys_back() {
        let mut h = Headless::new();
        h.steps("settings-at=agents");
        h.tab_to(&format!("control:{ADD_LABEL}"));
        h.press("enter");
        let open = h.read(|this, _, _| matches!(this.overlay, Some(Overlay::Prompt(_))));
        assert!(open);
        assert_eq!(h.focused(), "field:prompt");
        // Blank is refused, and the dialog stays.
        h.press("enter");
        let open = h.read(|this, _, _| matches!(this.overlay, Some(Overlay::Prompt(_))));
        assert!(open);
        assert_eq!(prompts(&mut h), defaults());
        h.window.update(|this, window, cx| {
            if let Some(Overlay::Prompt(form)) = &mut this.overlay {
                form.set("  commit with a one-line message ", true, window, cx);
            }
        });
        h.press("enter");
        let settings = h.read(|this, _, _| matches!(this.overlay, Some(Overlay::Settings(_))));
        assert!(settings);
        let mut want = defaults();
        want.push(SavedPrompt::new("commit with a one-line message", true));
        assert_eq!(prompts(&mut h), want);
        h.window.draw();
        assert_eq!(h.focused(), format!("control:{ADD_LABEL}"));
    }

    #[test]
    fn editing_and_deleting_a_prompt_in_settings() {
        let mut h = Headless::new();
        h.steps("settings-at=agents");
        let compact = SavedPrompt::new("/compact", false);
        h.tab_to(&format!("control:{}", edit_name(&compact)));
        h.press("enter");
        h.window.update(|this, window, cx| {
            if let Some(Overlay::Prompt(form)) = &mut this.overlay {
                form.set("/compact keep the plan", true, window, cx);
            }
        });
        h.press("enter");
        let changed = SavedPrompt::new("/compact keep the plan", true);
        assert_eq!(prompts(&mut h)[1], changed);
        // Back on the button it came from, by the prompt's new words.
        h.window.draw();
        assert_eq!(h.focused(), format!("control:{}", edit_name(&changed)));
        // Esc in the dialog changes nothing and goes back too.
        h.press("enter");
        h.press("escape");
        let settings = h.read(|this, _, _| matches!(this.overlay, Some(Overlay::Settings(_))));
        assert!(settings);
        assert_eq!(prompts(&mut h)[1], changed);
        h.window.draw();
        h.tab_to(&format!("control:{}", delete_name(&changed)));
        h.press("enter");
        assert_eq!(prompts(&mut h), vec![defaults().remove(0)]);
    }

    #[test]
    fn the_key_on_a_tab_that_is_not_running_says_so_and_opens_nothing() {
        let mut h = Headless::new();
        h.steps("prompts");
        // No tab at all: nothing.
        assert!(h.read(|this, _, _| this.overlay.is_none()));
        h.window.update(|this, _, cx| {
            this.kennel.insert(shell(), None);
            cx.notify();
        });
        h.window.draw();
        h.steps("prompts");
        assert!(h.read(|this, _, _| this.overlay.is_none()));
        let said = h.read(|this, _, _| {
            this.toasts
                .texts()
                .into_iter()
                .map(str::to_string)
                .collect::<Vec<_>>()
        });
        assert_eq!(said, vec!["Wake api first".to_string()]);
        // Picking one from a menu types nothing either, and says the same
        // once.
        h.steps("send-prompt=1");
        let toasts = h.read(|this, _, _| this.toasts.texts().len());
        assert_eq!(toasts, 1);
    }

    // Enter on a blank prompt keeps the dialog up with why under the field,
    // drawn with the field's red ring, and the list as it was.
    #[test]
    fn a_blank_prompt_says_why_and_the_dialog_stays() {
        let mut h = Headless::new();
        h.steps("prompt-bad");
        let error = h.read(|this, _, _| match &this.overlay {
            Some(Overlay::Prompt(form)) => form.error.clone(),
            _ => None,
        });
        assert!(error.is_some_and(|e| !e.is_empty()));
        h.window.draw();
        assert_eq!(prompts(&mut h), defaults());
    }

    #[test]
    fn a_prompt_is_named_on_one_line_and_cut_to_fit() {
        let long = SavedPrompt::new(&format!("fix it\nthen {}", "x".repeat(80)), false);
        let name = said(&long.text);
        assert!(name.starts_with("“fix it then x"), "{name}");
        assert!(name.chars().count() <= 42, "{name}");
        let compact = SavedPrompt::new("/compact", true);
        assert_eq!(edit_name(&compact), "Edit “/compact”");
        assert_eq!(delete_name(&compact), "Delete “/compact”");
    }
}
