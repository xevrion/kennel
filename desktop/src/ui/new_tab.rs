use std::path::{Path, PathBuf};

use gpui_kit::assets::IconNamed;
use gpui_kit::component::input::InputState;
use gpui_kit::component::{ActiveTheme, IconName};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use kennel::agents::{Agent, Program};
use kennel::paths::{self, expand_home, tilde};
use kennel::provider::Provider;

use super::controls::{
    Kind, TOOLTIP_DELAY, accent_bar, bare_input, dialog_title, focus_glow, icon, icon_button,
    key_button, tooltip,
};
use super::marks;
use super::theme::{self, MONO, Tokens};
use super::workspace::{Overlay, Workspace};

const MATCH_ROWS: usize = 6;

// Programs per row in the run choice; more wrap onto the next row.
const PROGRAM_COLUMNS: usize = 4;

pub struct NewTab {
    pub input: Entity<InputState>,
    pub program: Program,
    // Each is kept with the text it was made for, and shows only while the
    // input still holds that text: typing hides them without any bookkeeping.
    error: Option<(String, &'static str)>,
    listed: Option<(String, Vec<String>)>,
    selected: usize,
}

impl NewTab {
    pub fn new(start: &Path, home: &Path, window: &mut Window, cx: &mut App) -> NewTab {
        let start = tilde(start, home);
        let input = cx.new(|cx| {
            let mut input = InputState::new(window, cx)
                .placeholder("~/Coding/project")
                .default_value(start);
            show_end(&mut input, cx);
            input
        });
        NewTab {
            input,
            program: Program::Builtin(Provider::Claude),
            error: None,
            listed: None,
            selected: 0,
        }
    }

    fn text(&self, cx: &App) -> String {
        self.input.read(cx).value().to_string()
    }

    fn matches(&self, cx: &App) -> Option<&[String]> {
        let text = self.text(cx);
        self.listed
            .as_ref()
            .filter(|(listed, names)| *listed == text && !names.is_empty())
            .map(|(_, names)| names.as_slice())
    }

    fn error(&self, cx: &App) -> Option<&'static str> {
        let text = self.text(cx);
        self.error
            .as_ref()
            .filter(|(failed, _)| *failed == text)
            .map(|(_, message)| *message)
    }

    // Up and down move through the folder list while it is open, and through
    // the programs otherwise.
    pub fn step(&mut self, step: isize, agents: &[Agent], cx: &App) {
        if let Some(count) = self.matches(cx).map(<[String]>::len) {
            self.selected = (self.selected as isize + step).clamp(0, count as isize - 1) as usize;
            return;
        }
        let all = Program::all(agents);
        let at = all.iter().position(|p| *p == self.program).unwrap_or(0) as isize;
        let next = (at + step.signum()).rem_euclid(all.len() as isize);
        self.program = all[next as usize].clone();
    }

    // Like a shell: the first tab completes as far as the folders agree and
    // lists them, the next takes the highlighted one.
    pub fn complete(&mut self, home: &Path, window: &mut Window, cx: &mut App) {
        let text = self.text(cx);
        if let Some(names) = self.matches(cx) {
            let parent = text.rfind('/').map_or("", |i| &text[..=i]);
            let next = format!("{parent}{}/", names[self.selected]);
            self.set_text(next, window, cx);
            self.listed = None;
            return;
        }
        let (completed, names) = paths::complete_dir(&text, home);
        let text = completed.unwrap_or(text);
        self.set_text(text.clone(), window, cx);
        self.listed = Some((text, names));
        self.selected = 0;
    }

    pub fn set_text(&self, text: String, window: &mut Window, cx: &mut App) {
        self.input.update(cx, |input, cx| {
            input.set_value(text, window, cx);
            show_end(input, cx);
        });
    }

    // The rows are mono like the field; the count under them is UI text.
    fn render_matches(&self, names: &[String], ui_font: SharedString, t: &Tokens) -> Div {
        let first = self.selected.saturating_sub(MATCH_ROWS - 1);
        let rest = names.len().saturating_sub(first + MATCH_ROWS);
        div()
            .mt(px(4.))
            .flex()
            .flex_col()
            .p(px(4.))
            .rounded(px(6.))
            .bg(t.bg_pane)
            .border_1()
            .border_color(t.border)
            .font_family(MONO)
            .children(
                names
                    .iter()
                    .enumerate()
                    .skip(first)
                    .take(MATCH_ROWS)
                    .map(|(i, name)| completion_row(name, i == self.selected, t)),
            )
            .when(rest > 0, |el| {
                el.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .h(px(24.))
                        .px(px(12.))
                        .font_family(ui_font)
                        .text_size(px(12.))
                        .text_color(t.text_muted)
                        .child(icon(IconName::ChevronDown.path(), 12., t.text_muted))
                        .child(format!("{rest} more")),
                )
            })
    }
}

// A path's last folder is the part being typed, so a long one scrolls to
// its end. The input clamps the offset to the text.
fn show_end(input: &mut InputState, cx: &mut Context<InputState>) {
    input.set_scroll_offset(point(px(-1e6), px(0.)), cx);
}

fn completion_row(name: &str, selected: bool, t: &Tokens) -> Div {
    div()
        .relative()
        .flex()
        .items_center()
        .h(px(28.))
        .px(px(12.))
        .rounded(px(6.))
        .text_color(if selected {
            t.text_primary
        } else {
            t.text_secondary
        })
        .when(selected, |el| el.bg(t.selected).child(accent_bar(28., t)))
        .child(format!("{name}/"))
}

impl Workspace {
    pub(super) fn submit_new_tab(
        &mut self,
        mut dialog: NewTab,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let text = dialog.text(cx);
        let path = expand_home(text.trim(), &self.kennel.home);
        if path.is_dir() {
            let path = path.canonicalize().unwrap_or(path);
            self.create(path, dialog.program, window, cx);
            return;
        }
        dialog.error = Some((text, "that folder doesn't exist"));
        self.overlay = Some(Overlay::NewTab(dialog));
        cx.notify();
    }

    fn browse(&mut self, window: &mut Window, cx: &mut Context<Workspace>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("choose".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let _ = this.update_in(cx, |this, window, cx| this.set_folder(path, window, cx));
        })
        .detach();
    }

    fn set_folder(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Workspace>) {
        let text = tilde(&path, &self.kennel.home);
        if let Some(Overlay::NewTab(dialog)) = &self.overlay {
            let focus = dialog.input.focus_handle(cx);
            dialog.set_text(text, window, cx);
            window.focus(&focus, cx);
        }
    }

    pub(super) fn render_new_tab(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> AnyElement {
        let t = theme::tokens(cx).clone();
        let Some(Overlay::NewTab(dialog)) = &self.overlay else {
            return Empty.into_any_element();
        };
        let focused = dialog.input.focus_handle(cx).is_focused(window);
        let ui_font = cx.theme().font_family.clone();
        let matches = dialog
            .matches(cx)
            .map(|names| dialog.render_matches(names, ui_font, &t));
        let error = dialog.error(cx);
        let label_color = match (error.is_some(), focused) {
            (true, _) => t.danger,
            (false, true) => t.accent,
            (false, false) => t.text_muted,
        };
        let program = dialog.program.clone();
        let browse = icon_button("browse", IconName::FolderOpen.path(), &t)
            .tooltip(tooltip("choose a folder", None))
            .tooltip_show_delay(TOOLTIP_DELAY)
            .on_click(cx.listener(|this, _, window, cx| this.browse(window, cx)));
        let field = div()
            .flex()
            .items_center()
            .gap(px(4.))
            .h(px(32.))
            .pl(px(10.))
            .pr(px(4.))
            .rounded(px(6.))
            .bg(t.bg_pane)
            .border_1()
            .border_color(match (error.is_some(), focused) {
                (true, _) => t.danger,
                (false, true) => t.accent,
                (false, false) => t.border,
            })
            .font_family(MONO)
            .when(focused && error.is_none(), |el| el.shadow(focus_glow(&t)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(bare_input(&dialog.input, 13., 30.)),
            )
            .child(browse);
        let body = div()
            .flex()
            .flex_col()
            .p(px(20.))
            .child(dialog_title("new tab"))
            .child(label("folder", label_color).mt(px(16.)))
            .child(field)
            .children(matches)
            .children(error.map(|message| {
                div()
                    .mt(px(4.))
                    .text_size(px(12.))
                    .line_height(px(16.))
                    .text_color(t.danger)
                    .child(message)
            }))
            .child(label("run", t.text_muted).mt(px(16.)))
            .child(self.segments(&program, &t, cx));
        let footer = div()
            .flex()
            .justify_end()
            .gap(px(8.))
            .px(px(20.))
            .py(px(16.))
            .border_t_1()
            .border_color(t.border)
            .child(
                key_button("new-cancel", "cancel", "esc", Kind::Ghost, &t)
                    .on_click(cx.listener(|this, _, window, cx| this.close_overlay(window, cx))),
            )
            .child(
                key_button("new-create", "create", "enter", Kind::Primary, &t).on_click(
                    cx.listener(|this, _, window, cx| {
                        if let Some(Overlay::NewTab(dialog)) = this.overlay.take() {
                            this.submit_new_tab(dialog, window, cx);
                        }
                    }),
                ),
            );
        div()
            .flex()
            .flex_col()
            .child(body)
            .child(footer)
            .into_any_element()
    }

    // The built-ins and your agents, in rows of equal cells.
    fn segments(&self, chosen: &Program, t: &Tokens, cx: &mut Context<Workspace>) -> Div {
        let all = Program::all(&self.kennel.agents);
        let columns = all.len().min(PROGRAM_COLUMNS) as u16;
        let agents = &self.kennel.agents;
        let cells: Vec<Stateful<Div>> = all
            .iter()
            .enumerate()
            .map(|(i, program)| segment(i, program, program == chosen, agents, t, cx))
            .collect();
        div()
            .mt(px(6.))
            .grid()
            .grid_cols(columns)
            .p(px(2.))
            .gap(px(2.))
            .rounded(px(6.))
            .bg(t.bg_pane)
            .border_1()
            .border_color(t.border)
            .children(cells)
    }
}

fn segment(
    index: usize,
    program: &Program,
    chosen: bool,
    agents: &[Agent],
    t: &Tokens,
    cx: &mut Context<Workspace>,
) -> Stateful<Div> {
    let hover = t.hover;
    let color = if chosen { t.text_primary } else { t.text_muted };
    let label = program.label().to_string();
    let program = program.clone();
    div()
        .id(("program", index))
        .relative()
        .flex()
        .min_w_0()
        .h(px(26.))
        .px(px(6.))
        .items_center()
        .justify_center()
        .gap(px(6.))
        .rounded(px(4.))
        .text_color(color)
        .cursor_pointer()
        .when(chosen, |el| {
            el.bg(t.selected).font_weight(FontWeight::MEDIUM).child(
                div()
                    .absolute()
                    .bottom(px(1.))
                    .w(px(16.))
                    .h(px(2.))
                    .rounded(px(1.))
                    .bg(t.accent),
            )
        })
        .when(!chosen, |el| el.hover(move |s| s.bg(hover)))
        .child(marks::program(&program, agents, color))
        .child(div().min_w_0().truncate().child(label))
        .on_click(cx.listener(move |this, _, _, cx| {
            if let Some(Overlay::NewTab(dialog)) = &mut this.overlay {
                dialog.program = program.clone();
                cx.notify();
            }
        }))
}

fn label(text: &'static str, color: Hsla) -> Div {
    div()
        .mb(px(6.))
        .text_size(px(12.))
        .line_height(px(16.))
        .text_color(color)
        .child(text)
}
