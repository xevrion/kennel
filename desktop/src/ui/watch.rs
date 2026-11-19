// Watching a tab for some text: "Notify me when it prints…" in the tab's
// menu, or its key, asks for the text, and the tab's terminal reads new
// output for it (kennel::watch). A match is one notification, or a toast
// when no notification goes, and a line in the inbox; then the watch ends,
// unless it was set to keep going. An eye after the tab's name says it is
// watched. Kept in memory only, with the tab's run: a tab that sleeps or
// whose program ends stops being watched.

use gpui_kit::component::input::InputState;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use kennel::text::fit;
use kennel::watch::Watching;

use super::controls::{
    Kind, TOOLTIP_DELAY, bare_input, button, icon, input_frame, key_button, ringed, switch, tooltip,
};
use super::forms::{dialog_body, dialog_footer, field_error, prose};
use super::style::px;
use super::style::{H_INPUT, H_INPUT_INNER, ICON_SM, R_SM, S6, S8, S20, Type, TypeExt};
use super::theme::{self, mono};
use super::toasts::{Act, Note};
use super::workspace::{Overlay, Workspace};
use crate::actions::WatchTab;
use crate::app::{Status, Tab};
use crate::attention::What;
use crate::keys;
use crate::notify::{self, News};

pub(super) const EYE: &str = "icons/eye.svg";
pub(super) const EYE_OFF: &str = "icons/eye-off.svg";
// The eye after a watched tab's name, as small as the pin beside it.
pub(super) const WATCH_MARK: f32 = ICON_SM;

const KEEP_LABEL: &str = "Keep watching after a match";

pub struct WatchForm {
    pub tab: u64,
    pub input: Entity<InputState>,
    keep: bool,
    // The tab is watched already: the dialog changes the watch, and offers
    // to stop it.
    watched: bool,
    error: Option<String>,
}

impl WatchForm {
    fn new(tab: u64, now: Option<&Watching>, window: &mut Window, cx: &mut App) -> WatchForm {
        let text = now.map(|w| w.text.clone()).unwrap_or_default();
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("tests passed")
                .default_value(text)
        });
        input.update(cx, |input, cx| input.select_all(window, cx));
        WatchForm {
            tab,
            input,
            keep: now.is_some_and(|w| w.keep),
            watched: now.is_some(),
            error: None,
        }
    }

    #[cfg(debug_assertions)]
    pub fn set(&mut self, text: &str, keep: bool, window: &mut Window, cx: &mut App) {
        self.keep = keep;
        self.input.update(cx, |input, cx| {
            input.set_value(text.to_string(), window, cx)
        });
    }
}

impl Workspace {
    // The watch key: the open tab's watch, set or changed.
    pub(super) fn watch_tab(&mut self, _: &WatchTab, window: &mut Window, cx: &mut Context<Self>) {
        if !self.idle() {
            return;
        }
        if let Some(id) = self.kennel.tab().map(|t| t.id) {
            self.open_watch(id, window, cx);
        }
    }

    pub(super) fn open_watch(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.kennel.by_id(id) else {
            return;
        };
        // Only a running program prints anything.
        if !tab.running() {
            self.toast("Wake the tab to watch what it prints".into(), false, cx);
            return;
        }
        let form = WatchForm::new(id, tab.watching(), window, cx);
        self.open_overlay(Overlay::Watch(form), window, cx);
    }

    pub(super) fn submit_watch(
        &mut self,
        mut form: WatchForm,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let text = form.input.read(cx).value().to_string();
        match Watching::new(&text, form.keep) {
            Ok(watching) => {
                let said = watching_said(&watching);
                let set = self.set_watch(form.tab, Some(watching), cx);
                // Back in its place, so it fades out like any dialog.
                self.overlay = Some(Overlay::Watch(form));
                self.close_overlay(window, cx);
                if set {
                    self.done(said, cx);
                }
            }
            Err(err) => {
                form.error = Some(err.to_string());
                self.overlay = Some(Overlay::Watch(form));
                cx.notify();
            }
        }
    }

    // "Stop watching", in the dialog or the tab's menu.
    pub(super) fn stop_watch(&mut self, id: u64, cx: &mut Context<Workspace>) {
        if self.set_watch(id, None, cx) {
            self.done("Stopped watching the tab".into(), cx);
        }
    }

    // Sets the watch on the tab's terminal and says it on its run, for the
    // row and the menu. Returns whether the tab still runs to be watched.
    fn set_watch(
        &mut self,
        id: u64,
        watching: Option<Watching>,
        cx: &mut Context<Workspace>,
    ) -> bool {
        let Some(Status::Running(run)) = self.kennel.by_id_mut(id).map(|t| &mut t.status) else {
            return false;
        };
        run.watching = watching.clone();
        run.view.update(cx, |view, _| view.set_watch(watching));
        cx.notify();
        true
    }

    // The tab printed what it was watched for: a line in the inbox, and a
    // notification, or a toast when none goes (notifications off, none on
    // this system, one with the same news about the tab went moments ago,
    // the system refused it, or you are looking at the tab). A snooze
    // doesn't hold it back: you asked for it.
    pub(super) fn watch_matched(
        &mut self,
        id: u64,
        watching: Watching,
        cx: &mut Context<Workspace>,
    ) {
        let Some(tab) = self.kennel.by_id_mut(id) else {
            return;
        };
        if let Status::Running(run) = &mut tab.status {
            matched(&mut run.watching, &watching);
        }
        let body = notify::printed(tab.spec.label(), &watching.text);
        // A toast is in the window, so it names the tab.
        let said = notify::printed(&fit(&tab.name(), 24), &watching.text);
        self.attend(id, What::Printed, cx);
        self.attention
            .detail(id, What::Printed, watching.text.clone());
        if self.send_news(id, News::Printed, body, Some(said.clone()), cx) {
            return;
        }
        // A tab in any pane on screen is one you are looking at.
        let in_sight = (self.kennel.index_of(id)).is_some_and(|i| self.kennel.in_sight(i));
        let looking = self.window_active(cx) && in_sight;
        let act = (!looking).then_some(Act::Inbox);
        self.notice(Note::Info, said, act, cx);
    }

    pub(super) fn render_watch_form(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> AnyElement {
        let t = theme::tokens(cx).clone();
        let calm = self.calm(cx);
        let Some(Overlay::Watch(form)) = &self.overlay else {
            return Empty.into_any_element();
        };
        let keep = form.keep;
        let knob = self.fx.knob("watch-keep", keep, calm);
        let Some(Overlay::Watch(form)) = &self.overlay else {
            return Empty.into_any_element();
        };
        let name = self
            .kennel
            .by_id(form.tab)
            .map_or(String::new(), |tab| fit(&tab.name(), 30));
        let focused = form.input.focus_handle(cx).is_focused(window);
        let failed = form.error.is_some();
        let field = input_frame(&t, focused && !failed)
            .when(failed, |el| el.border_color(t.danger))
            .font_family(mono())
            .child(bare_input(
                &form.input,
                "Text to watch for",
                Type::Body,
                H_INPUT_INNER,
            ));
        let description = "kennel tells you when new output has this text. Case doesn't \
                           matter, and * stands for anything on the same line. What you type \
                           into the tab doesn't count.";
        let (hover, pressed) = (t.hover, t.pressed);
        let toggled = if keep { Toggled::True } else { Toggled::False };
        // Padded out past the column's edges like the new tab dialog's
        // worktree switch, so its fill has room while the label lines up
        // with the field.
        let toggle = div()
            .id("watch-keep")
            .flex()
            .items_center()
            .gap(px(S8))
            .h(px(H_INPUT))
            .mt(px(S8))
            .px(px(S6))
            .mx(px(-S6))
            .rounded(px(R_SM))
            .typ(Type::Body)
            .text_color(t.text_primary)
            .child(div().flex_1().child(KEEP_LABEL))
            // The row is what the keys stop at, so the switch in it is not.
            .child(switch("watch-keep-switch", KEEP_LABEL, keep, knob, true, &t).tab_stop(false));
        let toggle = ringed(toggle, Role::Switch, KEEP_LABEL, &t)
            .aria_toggled(toggled)
            .cursor_pointer()
            .hover(move |s| s.bg(hover))
            .active(move |s| s.bg(pressed))
            .on_click(cx.listener(|this, _, _, cx| {
                if let Some(Overlay::Watch(form)) = &mut this.overlay {
                    form.keep = !form.keep;
                    cx.notify();
                }
            }));
        let stop = form.watched.then(|| {
            let id = form.tab;
            button("watch-stop", "Stop watching", Kind::Ghost, &t).on_click(cx.listener(
                move |this, _, window, cx| {
                    this.stop_watch(id, cx);
                    this.close_overlay(window, cx);
                },
            ))
        });
        let yes = if form.watched { "Save" } else { "Watch" };
        dialog_body(format!("Notify me when {name} prints…"), None, &t)
            .child(prose(description, Type::Small, t.text_secondary, &t))
            .child(div().mt(px(S20)).child(field))
            .children(form.error.clone().map(|err| field_error(err, &t)))
            .child(toggle)
            .child(
                dialog_footer()
                    .children(stop)
                    .child(
                        key_button("watch-cancel", "Cancel", "esc", Kind::Ghost, &t).on_click(
                            cx.listener(|this, _, window, cx| this.close_overlay(window, cx)),
                        ),
                    )
                    .child(
                        key_button("watch-save", yes, "enter", Kind::Primary, &t).on_click(
                            cx.listener(|this, _, window, cx| {
                                if let Some(Overlay::Watch(form)) = this.overlay.take() {
                                    this.submit_watch(form, window, cx);
                                }
                            }),
                        ),
                    ),
            )
            .into_any_element()
    }
}

// The row's watch once it matched: gone when it was for one match, as the
// terminal's is (kennel::watch::read). A watch set again since stays.
fn matched(now: &mut Option<Watching>, watching: &Watching) {
    if !watching.keep && now.as_ref() == Some(watching) {
        *now = None;
    }
}

// "Watching for “tests passed”", the toast once it is set, and the eye's
// tooltip.
fn watching_said(watching: &Watching) -> String {
    let text = fit(&watching.text, 40);
    match watching.keep {
        true => format!("Watching for “{text}”, each time it prints"),
        false => format!("Watching for “{text}”, once"),
    }
}

// The eye after a watched tab's name, with what it watches for on hover.
pub(super) fn watch_mark(tab: &Tab, color: Hsla) -> Option<Stateful<Div>> {
    let watching = tab.watching()?;
    let tip = keys::fill(&format!(
        "{}[. {{watch-tab}} changes it]",
        watching_said(watching)
    ));
    Some(
        div()
            .id(("row-watch", tab.id))
            .flex()
            .flex_none()
            .items_center()
            .tooltip(tooltip(tip, None))
            .tooltip_show_delay(TOOLTIP_DELAY)
            .child(icon(EYE, WATCH_MARK, color)),
    )
}

#[cfg(test)]
mod tests {
    use super::{matched, watching_said};
    use kennel::watch::Watching;

    #[test]
    fn a_watch_for_one_match_leaves_the_row_when_it_matches() {
        let once = Watching::new("tests passed", false).unwrap();
        let mut row = Some(once.clone());
        matched(&mut row, &once);
        assert_eq!(row, None);
        // Kept watching, the eye stays.
        let kept = Watching::new("error", true).unwrap();
        let mut row = Some(kept.clone());
        matched(&mut row, &kept);
        assert_eq!(row, Some(kept));
        // A new watch set since the match is not the one that ended.
        let new = Watching::new("deployed", false).unwrap();
        let mut row = Some(new.clone());
        matched(&mut row, &once);
        assert_eq!(row, Some(new));
    }

    #[test]
    fn the_watch_says_what_it_watches_for_and_how_often() {
        let once = Watching::new("tests passed", false).unwrap();
        assert_eq!(watching_said(&once), "Watching for “tests passed”, once");
        let kept = Watching::new("error", true).unwrap();
        assert_eq!(
            watching_said(&kept),
            "Watching for “error”, each time it prints"
        );
    }
}
