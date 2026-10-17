use gpui_kit::component::input::{InputEvent, MoveToEnd, Textarea, TextareaState};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use kennel::launch;
use kennel::term::Activity;
use kennel::text::fit;

use super::controls::{
    Kind, Size, TOOLTIP_DELAY, button_sized, hint, input_frame, popover_surface, tooltip,
};
use super::style::{H_BUTTON_MD, R_SM, S2, S4, S8, S10, S12, S16, Type, TypeExt};
use super::theme::{self, Tokens};
use super::workspace::Workspace;
use crate::actions::{COMPOSER, CloseComposer, QueueMessage};
use crate::app::Tab;
use crate::queue::{Queue, When};

// The composer's widest, so a line of text stays easy to read.
const WIDTH: f32 = 640.;

// "Send when the agent is free" (queue.rs): the messages, and the composer
// while it is open.
#[derive(Default)]
pub struct Prompts {
    pub queue: Queue,
    pub composer: Option<Composer>,
}

// The small box over the bottom of a tab's terminal that holds its next
// message. It belongs to one tab, and shows while that tab is the one shown.
pub struct Composer {
    pub tab: u64,
    pub input: Entity<TextareaState>,
    _enter: Subscription,
}

// Whether a tab's agent says when its turn ends: claude and codex do.
fn takes_messages(tab: &Tab) -> bool {
    launch::takes_task(&tab.spec)
}

impl Workspace {
    // alt+a: opens the composer on the active tab, or closes it again.
    pub(super) fn queue_message(
        &mut self,
        _: &QueueMessage,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        if self.overlay.is_some() {
            return;
        }
        let Some(tab) = self.kennel.tab() else {
            return;
        };
        let id = tab.id;
        if self.prompts.composer.as_ref().is_some_and(|c| c.tab == id) {
            self.close_composer(&CloseComposer, window, cx);
            return;
        }
        if !takes_messages(tab) {
            let text = "only claude and codex say when they're done";
            self.toast(text.into(), false, cx);
            return;
        }
        if !tab.running() {
            self.toast("wake the tab first (enter)".into(), false, cx);
            return;
        }
        self.open_composer(id, window, cx);
    }

    // Opens with the tab's queued message, or the draft it was left with.
    pub(super) fn open_composer(
        &mut self,
        id: u64,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        self.save_composer_draft(cx);
        let Some(tab) = self.kennel.by_id(id) else {
            return;
        };
        let placeholder = format!("next message for {}", fit(&tab.name(), 32));
        let text = self.prompts.queue.text(id);
        let input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(1, 6)
                .submit_on_enter(true)
                .placeholder(placeholder)
                .default_value(text)
        });
        let enter = cx.subscribe_in(&input, window, |this, _, event: &InputEvent, window, cx| {
            if matches!(event, InputEvent::PressEnter { shift: false, .. }) {
                this.submit_composer(window, cx);
            }
        });
        input.update(cx, |input, cx| input.focus(window, cx));
        // Editing a queued message goes on at its end.
        window.dispatch_action(Box::new(MoveToEnd), cx);
        self.prompts.composer = Some(Composer {
            tab: id,
            input,
            _enter: enter,
        });
        cx.notify();
    }

    // Esc: a queued message stays as it was; anything else typed is kept as
    // the tab's draft for the next time.
    pub(super) fn close_composer(
        &mut self,
        _: &CloseComposer,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        self.drop_composer(cx);
        self.focus_active(window, cx);
        cx.notify();
    }

    // Also when the window closes, which takes the text field with it.
    pub(super) fn drop_composer(&mut self, cx: &App) {
        self.save_composer_draft(cx);
        self.prompts.composer = None;
    }

    fn save_composer_draft(&mut self, cx: &App) {
        let Some(composer) = &self.prompts.composer else {
            return;
        };
        let id = composer.tab;
        if self.prompts.queue.queued(id).is_none() {
            let text = composer.input.read(cx).value().to_string();
            self.prompts.queue.set_draft(id, &text);
        }
    }

    // Enter: queued, or typed in at once when the agent is free. Empty takes
    // a queued message away.
    pub(super) fn submit_composer(&mut self, window: &mut Window, cx: &mut Context<Workspace>) {
        let Some(composer) = self.prompts.composer.take() else {
            return;
        };
        let id = composer.tab;
        let text = composer.input.read(cx).value().to_string();
        let tab = self.kennel.by_id(id);
        let free = tab.is_some_and(|t| t.activity == Activity::Idle);
        match tab.and_then(Tab::view).cloned() {
            Some(view) if free && !text.trim().is_empty() => {
                self.prompts.queue.set(id, "");
                view.update(cx, |view, cx| view.send_message(text.trim(), cx));
            }
            _ => {
                self.prompts.queue.set(id, &text);
            }
        }
        self.focus_active(window, cx);
        cx.notify();
    }

    fn remove_queued(&mut self, id: u64, window: &mut Window, cx: &mut Context<Workspace>) {
        self.prompts.queue.set(id, "");
        if self.prompts.composer.as_ref().is_some_and(|c| c.tab == id) {
            self.prompts.composer = None;
        }
        self.focus_active(window, cx);
        cx.notify();
    }

    // A tab's agent went from `before` to `after`: at the end of a turn its
    // queued message goes in. While you edit it in the composer it waits,
    // and enter then types it in, the agent being free.
    pub(super) fn prompts_heard(
        &mut self,
        id: u64,
        before: Activity,
        after: Activity,
        cx: &mut Context<Workspace>,
    ) {
        if self.prompts.composer.as_ref().is_some_and(|c| c.tab == id) {
            return;
        }
        let Some(text) = self.prompts.queue.due(id, before, after) else {
            return;
        };
        if let Some(view) = self.kennel.by_id(id).and_then(Tab::view).cloned() {
            view.update(cx, |view, cx| view.send_message(&text, cx));
        }
    }

    // You typed into a tab. Returns whether that changed anything shown.
    pub(super) fn prompts_typed(&mut self, id: u64, cx: &mut Context<Workspace>) -> bool {
        let Some(activity) = self.kennel.by_id(id).map(|t| t.activity) else {
            return false;
        };
        if !self.prompts.queue.typed(id, activity) {
            return false;
        }
        let text = "you typed in the tab, so the queued message is a draft again. alt+a edits it";
        self.toast(text.into(), false, cx);
        true
    }

    // The tab closed, slept or exited. A closed tab's messages go with it;
    // a sleeping one keeps its queued message for after it wakes.
    pub(super) fn prompts_stopped(&mut self, id: u64, closed: bool, cx: &App) {
        if self.prompts.composer.as_ref().is_some_and(|c| c.tab == id) {
            self.drop_composer(cx);
        }
        if closed {
            self.prompts.queue.forget(id);
        }
    }

    // The composer, over the bottom of the active tab's terminal.
    pub(super) fn render_composer(
        &self,
        window: &Window,
        cx: &mut Context<Workspace>,
    ) -> Option<AnyElement> {
        let composer = self.prompts.composer.as_ref()?;
        let tab = self.kennel.tab().filter(|t| t.id == composer.tab)?;
        let t = theme::tokens(cx).clone();
        let id = tab.id;
        let label = tab.spec.label().to_string();
        let queued = self.prompts.queue.queued(id).is_some();
        let when = When::of(tab.activity);
        let says = match when {
            When::Now => format!("{label} is free, so enter sends it now"),
            When::AfterTurn => format!("sends when {label} finishes"),
            When::AfterAnswer => format!("{label} is asking you something. sends after"),
        };
        let action = match when {
            When::Now => "send",
            _ => "queue",
        };
        // Grown to hold its lines, like the folder environment's field: the
        // textarea keeps a 10 px inset of its own.
        let focused = composer.input.focus_handle(cx).is_focused(window);
        let field = input_frame(&t, focused)
            .h_auto()
            .px(px(S2))
            .py(px(0.))
            .child(
                Textarea::new(&composer.input)
                    .appearance(false)
                    .px_0()
                    .py_0()
                    .text_size(px(13.)),
            );
        let remove = queued.then(|| {
            button_sized("composer-remove", "remove", Kind::Ghost, Size::Md, &t).on_click(
                cx.listener(move |this, _, window, cx| this.remove_queued(id, window, cx)),
            )
        });
        let footer = div()
            .flex()
            .items_center()
            .gap(px(S12))
            .mt(px(S8))
            .min_h(px(H_BUTTON_MD))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .typ(Type::Small)
                    .text_color(t.text_muted)
                    .child(says),
            )
            .children(remove)
            .child(hint("shift+enter", "new line", &t))
            .child(hint("enter", action, &t))
            .child(hint("esc", "close", &t));
        let card = popover_surface(&t)
            .id("composer")
            .key_context(COMPOSER)
            .on_action(cx.listener(Self::close_composer))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .w_full()
            .max_w(px(WIDTH))
            .p(px(S10))
            .child(field)
            .child(footer);
        Some(
            div()
                .absolute()
                .left_0()
                .right_0()
                .bottom(px(S16))
                .px(px(S16))
                .flex()
                .justify_center()
                .child(card)
                .into_any_element(),
        )
    }

    // In the pane header while the tab has a message queued: what it says,
    // and a click to edit it.
    pub(super) fn queue_mark(
        &self,
        tab: &Tab,
        t: &Tokens,
        cx: &mut Context<Workspace>,
    ) -> Option<Stateful<Div>> {
        let id = tab.id;
        let text = self.prompts.queue.queued(id)?;
        let tip = format!(
            "sends when {} finishes: {}",
            tab.spec.label(),
            fit(text, 60)
        );
        Some(
            mark_chip("queued-mark", "queued".into(), false, t)
                .tooltip(tooltip(tip, Some("alt+a")))
                .tooltip_show_delay(TOOLTIP_DELAY)
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.open_composer(id, window, cx);
                })),
        )
    }

    // On a row's second line, after the path: "queued", else a limit stop.
    pub(super) fn prompt_row_mark(&self, tab: &Tab) -> Option<String> {
        self.prompts
            .queue
            .queued(tab.id)
            .map(|_| "queued".to_string())
            .or_else(|| self.resume_row_mark(tab))
    }
}

// A quiet button in the pane header; `lit` in the accent, for something
// kennel will do by itself.
pub(super) fn mark_chip(id: &'static str, text: String, lit: bool, t: &Tokens) -> Stateful<Div> {
    let (fill, fg, edge) = if lit {
        (Some(t.accent_soft), t.accent_text, t.accent.opacity(0.35))
    } else {
        (None, t.text_secondary, t.border)
    };
    let (hover, pressed, strong) = (t.hover, t.pressed, t.border_strong);
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .gap(px(S4))
        .h(px(22.))
        .px(px(S8))
        .rounded(px(R_SM))
        .border_1()
        .border_color(edge)
        .when_some(fill, |el, fill| el.bg(fill))
        .typ(Type::Small)
        .text_color(fg)
        .cursor_pointer()
        .hover(move |s| s.bg(hover).border_color(strong))
        .active(move |s| s.bg(pressed))
        .child(text)
}
