use std::collections::HashSet;

use gpui_kit::component::input::{InputEvent, MoveToEnd, Textarea, TextareaState};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use kennel::launch;
use kennel::signs::{Source, Told};
use kennel::term::Activity;
use kennel::text::fit;

use super::controls::{
    Kind, Size, action_tooltip, area_frame, button_sized, chip, chip_lit, key_button_with,
    popover_surface, tooltip_delay,
};
use super::style::px;
use super::style::{H_BUTTON_MD, H_SEGMENT, S2, S8, S10, S12, S16, Type, TypeExt};
use super::tab_row::Ink;
use super::theme::{self, Tokens};
use super::workspace::Workspace;
use crate::actions::{COMPOSER, CloseComposer, QueueMessage};
use crate::app::Tab;
use crate::keys;
use crate::names;
use crate::notify::News;
use crate::queue::{Heard, Queue, When};
use crate::{resume_at, usage};

// The composer's widest, so a line of text stays easy to read.
const WIDTH: f32 = 640.;
// Below this pane width the footer drops its Close button.
const NARROW: f32 = 560.;

// "Send when the agent is free" (queue.rs): the messages, and the composer
// while it is open.
#[derive(Default)]
pub struct Prompts {
    pub queue: Queue,
    pub composer: Option<Composer>,
    // Tabs whose turn just ended with a message queued: it goes in after
    // the screen read for a usage limit (send_due), or, while the composer
    // is open on the tab, once that closes.
    due: HashSet<u64>,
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

// What a toast says when a sleeping tab is asked for something only an
// awake one can do, with the key that wakes it while there is one.
pub(super) fn wake_first() -> String {
    keys::fill("Wake the tab first[ ({wake-tab})]")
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
            let text = "Only Claude and Codex say when they're done";
            self.toast(text.into(), false, cx);
            return;
        }
        // A tab waiting for undo's copy starts by itself; enter on it
        // would skip the copy.
        if tab.holding() {
            let text = format!("{} is still starting", names::program(&tab.spec));
            self.toast(text, false, cx);
            return;
        }
        if !tab.running() {
            self.toast(wake_first(), false, cx);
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
        // Another tab's composer goes, and a message it held back with it.
        let other = (self.prompts.composer.take())
            .map(|c| c.tab)
            .filter(|&tab| tab != id);
        if let Some(other) = other {
            self.send_due(other, cx);
        }
        let Some(tab) = self.kennel.by_id(id) else {
            return;
        };
        let placeholder = format!("Next message for {}", fit(&tab.name(), 32));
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

    // Esc: a queued message stays as it was, and goes in now if its turn
    // ended while it was open; anything else typed is kept as the tab's
    // draft for the next time.
    pub(super) fn close_composer(
        &mut self,
        _: &CloseComposer,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let tab = self.prompts.composer.as_ref().map(|c| c.tab);
        self.drop_composer(cx);
        if let Some(tab) = tab {
            self.send_due(tab, cx);
        }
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

    // Enter: queued, or typed in at once when the agent is free. On a tab
    // stopped by the usage limit it is queued, and goes in at the reset in
    // place of "continue". Empty takes a queued message away.
    pub(super) fn submit_composer(&mut self, window: &mut Window, cx: &mut Context<Workspace>) {
        let Some(composer) = self.prompts.composer.take() else {
            return;
        };
        let id = composer.tab;
        self.prompts.due.remove(&id);
        let text = composer.input.read(cx).value().to_string();
        let tab = self.kennel.by_id(id);
        let stalled = self.resume.stalls.get(id).is_some();
        let free = !stalled && tab.is_some_and(|t| t.activity == Activity::Idle);
        match tab.and_then(Tab::view).cloned() {
            Some(view) if free && !text.trim().is_empty() => {
                self.prompts.queue.set(id, "");
                // As typing into it does: you took it over from its brake.
                self.brake_let_go(id);
                view.update(cx, |view, cx| view.send_message(text.trim(), cx));
            }
            _ => {
                if self.prompts.queue.set(id, &text) {
                    self.arm_queued(id, cx);
                }
            }
        }
        self.focus_active(window, cx);
        cx.notify();
    }

    fn remove_queued(&mut self, id: u64, window: &mut Window, cx: &mut Context<Workspace>) {
        self.prompts.queue.set(id, "");
        self.prompts.due.remove(&id);
        if self.prompts.composer.as_ref().is_some_and(|c| c.tab == id) {
            self.prompts.composer = None;
        }
        self.focus_active(window, cx);
        cx.notify();
    }

    // A tab's agent went from `before` to `after`, each with where kennel
    // read it (kennel::signs). The end of a turn it reported makes its
    // queued message due; it goes in after the screen read (send_due).
    // Working again means it waits for the end of that turn instead. A call
    // answered, or frames that stopped, make it a draft again (Queue::heard).
    pub(super) fn prompts_heard(
        &mut self,
        id: u64,
        before: Told,
        after: Told,
        cx: &mut Context<Workspace>,
    ) {
        if after.0 == Activity::Working {
            self.prompts.due.remove(&id);
        }
        let label = (self.kennel.by_id(id)).map(|t| names::program(&t.spec).to_string());
        match self.prompts.queue.heard(id, before, after) {
            Heard::Nothing => {}
            Heard::Due => {
                self.prompts.due.insert(id);
            }
            Heard::Answered => self.drafted_toast("You answered it", cx),
            Heard::WentQuiet => {
                let label = label.unwrap_or_else(|| "The agent".into());
                self.drafted_toast(&format!("{label} went quiet"), cx);
            }
        }
    }

    // A status the tab's agent reported itself, a change or its first
    // (TerminalEvent::FirstReport). A task its command line could not carry
    // goes in at the first, once that is idle (Queue::ready).
    pub(super) fn prompts_ready(
        &mut self,
        id: u64,
        activity: Activity,
        cx: &mut Context<Workspace>,
    ) {
        if self.prompts.queue.ready(id, activity) {
            self.prompts.due.insert(id);
            self.send_due(id, cx);
        }
    }

    // Whether the turn that just ended hands a queued message in: the
    // "finished" notice is left out then, as the work goes on.
    pub(super) fn prompt_follows(&self, id: u64, before: Activity, after: Told) -> bool {
        self.prompts
            .queue
            .due(id, before, after.0, after.1.is_none())
    }

    // After a turn ended and kennel read the tab's screen for a usage limit
    // (resume.rs), or after the composer that held it closed: a due message
    // goes in if the agent is still free. On the limit it waits for the
    // reset, which it arms; the turn did end, so that is announced.
    pub(super) fn send_due(&mut self, id: u64, cx: &mut Context<Workspace>) {
        if !self.prompts.due.contains(&id)
            || self.prompts.composer.as_ref().is_some_and(|c| c.tab == id)
            || self.reading_screen(id)
        {
            return;
        }
        self.prompts.due.remove(&id);
        let Some(tab) = self.kennel.by_id(id) else {
            return;
        };
        if tab.activity != Activity::Idle || self.prompts.queue.queued(id).is_none() {
            return;
        }
        // Its brake stopped it: the message waits for you, still queued.
        if self.brake_holds(id) {
            return;
        }
        // A tab whose task went on elsewhere keeps its message until you
        // arm it yourself (resume_at::Stall).
        if self.resume.stalls.get(id).is_some() {
            self.arm_queued(id, cx);
            self.announce(id, News::Finished, cx);
            return;
        }
        let Some(view) = tab.view().cloned() else {
            return;
        };
        if let Some(text) = self.prompts.queue.take(id) {
            view.update(cx, |view, cx| view.send_message(&text, cx));
            cx.notify();
        }
    }

    // You typed into a tab; `edits` when it changed the prompt. Returns
    // whether that changed anything shown.
    pub(super) fn prompts_typed(
        &mut self,
        id: u64,
        edits: bool,
        cx: &mut Context<Workspace>,
    ) -> bool {
        let Some(activity) = self.kennel.by_id(id).map(|t| t.activity) else {
            return false;
        };
        if !edits {
            return false;
        }
        let due = self.prompts.due.remove(&id);
        if !self.prompts.queue.typed(id, activity, due) {
            return false;
        }
        self.drafted_toast("You typed", cx);
        true
    }

    // `why` the queued message went back to being a draft: "You typed".
    fn drafted_toast(&mut self, why: &str, cx: &mut Context<Workspace>) {
        let text = format!("{why}, so the message is a draft again");
        let text = match keys::first("queue-message") {
            Some(key) => format!("{text}. {key}"),
            None => text,
        };
        self.toast(text, false, cx);
    }

    // The tab closed, slept or exited. A closed tab's messages go with it;
    // a sleeping one keeps its queued message for after it wakes.
    pub(super) fn prompts_stopped(&mut self, id: u64, closed: bool, cx: &App) {
        self.prompts.due.remove(&id);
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
        pane: Pixels,
        window: &Window,
        cx: &mut Context<Workspace>,
    ) -> Option<AnyElement> {
        let composer = self.prompts.composer.as_ref()?;
        let tab = self.kennel.tab().filter(|t| t.id == composer.tab)?;
        let t = theme::tokens(cx).clone();
        let id = tab.id;
        let label = names::program(&tab.spec).to_string();
        let queued = self.prompts.queue.queued(id).is_some();
        let stall = self.resume.stalls.get(id);
        let when = When::of(tab.activity);
        // Called by its bell or a notification: answering it makes the
        // message a draft again, and so does a turn read from its output
        // going quiet (Queue::heard).
        let called = tab.source.is_some_and(Source::calls);
        let read = tab.source == Some(Source::Output);
        let says = match (stall, when) {
            (Some(stall), _) => format!(
                "{label} is at its limit. Sends at {}.",
                resume_at::clock_label(stall.resets_at, usage::now())
            ),
            (None, When::Now) => format!("{label} is free. {} sends now.", keys::fixed("enter")),
            (None, When::AfterTurn) if read => {
                format!("Comes back as a draft when {label} goes quiet")
            }
            (None, When::AfterTurn) => format!("Sends when {label} finishes"),
            (None, When::AfterAnswer) if called => {
                format!("{label} needs you. Answering it keeps this as a draft.")
            }
            (None, When::AfterAnswer) => format!("{label} needs you. Sends after."),
        };
        let action = match (stall, when) {
            (None, When::Now) => "Send",
            _ => "Queue",
        };
        // Grown to hold its lines, like the folder environment's field: the
        // textarea keeps a 10 px inset of its own.
        let focused = composer.input.focus_handle(cx).is_focused(window);
        let field = area_frame(&t, focused).px(px(S2)).py(px(0.)).child(
            Textarea::new(&composer.input)
                .appearance(false)
                .px_0()
                .py_0()
                .typ(Type::Body),
        );
        let remove = queued.then(|| {
            button_sized("composer-remove", "Remove", Kind::Ghost, Size::Md, &t).on_click(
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
            // Narrow, the status line needs the room more than Close does:
            // esc still closes.
            .when(pane > px(NARROW), |el| {
                el.child(
                    key_button_with(
                        "composer-close",
                        "Close",
                        &keys::fixed("escape"),
                        Kind::Ghost,
                        Size::Md,
                        false,
                        &t,
                    )
                    .on_click(|_, window, cx| window.dispatch_action(Box::new(CloseComposer), cx)),
                )
            })
            .child(
                key_button_with(
                    "composer-send",
                    action,
                    &keys::fixed("enter"),
                    Kind::Primary,
                    Size::Md,
                    false,
                    &t,
                )
                .on_click(cx.listener(|this, _, window, cx| this.submit_composer(window, cx))),
            );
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
        let text = fit(self.prompts.queue.queued(id)?, 60);
        let label = names::program(&tab.spec);
        // Free with a message still queued: you said no to a question, or
        // the tab slept and woke. Nothing will send it by itself then.
        let tip = match self.resume.stalls.get(id) {
            Some(stall) => format!(
                "Sends at {} in place of continue: {text}",
                resume_at::clock_label(stall.resets_at, usage::now())
            ),
            None if tab.activity == Activity::Idle => {
                format!(
                    "{label} is free. Click, then {} sends it: {text}",
                    keys::fixed("enter")
                )
            }
            None => format!("Sends when {label} finishes: {text}"),
        };
        Some(
            mark_chip("queued-mark", "Queued".into(), false, t)
                .tooltip(action_tooltip(tip, "queue-message"))
                .tooltip_show_delay(tooltip_delay())
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.open_composer(id, window, cx);
                })),
        )
    }

    // At a row's end: "Queued", else a limit stop, with its ink.
    pub(super) fn prompt_row_mark(&self, tab: &Tab) -> Option<(String, Ink)> {
        self.prompts
            .queue
            .queued(tab.id)
            .map(|_| ("Queued".to_string(), Ink::Muted))
            .or_else(|| self.resume_row_mark(tab))
    }
}

// A quiet button in the pane header; `lit` in the accent, for something
// kennel will do by itself.
pub(super) fn mark_chip(id: &'static str, text: String, lit: bool, t: &Tokens) -> Stateful<Div> {
    let chip = match lit {
        true => chip_lit(id, text, t),
        false => chip(id, text, None, t),
    };
    // A segment tall, so it sits inside the header's 24 px controls.
    chip.flex_none().h(px(H_SEGMENT))
}

#[cfg(test)]
mod tests {
    use super::wake_first;
    use crate::keys;

    #[test]
    fn wake_first_names_the_wake_key_while_it_has_one() {
        assert_eq!(wake_first(), "Wake the tab first (Enter)");
        keys::set_for_test("wake-tab", &["alt+n"]);
        assert_eq!(wake_first(), "Wake the tab first (Alt+N)");
        keys::set_for_test("wake-tab", &[]);
        assert_eq!(wake_first(), "Wake the tab first");
    }
}
