use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use gpui_kit::assets::IconNamed;
use gpui_kit::component::input::InputState;
use gpui_kit::component::{ActiveTheme, IconName};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use kennel::agents::{Agent, Program};
use kennel::git::{self, Checkout, Head};
use kennel::paths::{self, expand_home, tilde};
use kennel::provider::Provider;

use super::controls::{
    Kind, TOOLTIP_DELAY, accent_bar, bare_input, dialog_title, focus_glow, icon, icon_button,
    key_button, keys, tooltip,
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
    // "in a new worktree": the tab starts in a new git worktree of the
    // folder, on a new branch named in `branch`.
    pub worktree: bool,
    pub branch: Entity<InputState>,
    // The checkout the folder text is in, kept with the text it was looked
    // up for. The lookup runs off the UI thread, one at a time, since on a
    // network mount every stat can wait; the last answer shows until the
    // next one is in.
    repo: Option<(String, Option<Repo>)>,
    looking: bool,
    // What git or the branch check said, kept with the branch it was for.
    refused: Option<(String, String)>,
    // While git makes the worktree, enter does nothing more.
    making: bool,
}

// What the dialog shows about the folder's checkout.
struct Repo {
    // The clone, which new worktrees go beside.
    main: PathBuf,
    head: Option<Head>,
    // No worktrees for a submodule: see Checkout::is_submodule.
    submodule: bool,
}

impl Repo {
    fn find(dir: &Path) -> Option<Repo> {
        let checkout = Checkout::find(dir)?;
        Some(Repo {
            main: checkout.main(),
            head: checkout.head(),
            submodule: checkout.is_submodule(),
        })
    }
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
        // A fresh name each time the dialog opens, from the clock.
        let seed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as u64);
        let branch = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("branch")
                .default_value(git::suggest_branch(seed))
        });
        NewTab {
            input,
            program: Program::Builtin(Provider::Claude),
            error: None,
            listed: None,
            selected: 0,
            worktree: false,
            branch,
            repo: None,
            looking: false,
            refused: None,
            making: false,
        }
    }

    fn text(&self, cx: &App) -> String {
        self.input.read(cx).value().to_string()
    }

    fn branch_text(&self, cx: &App) -> String {
        self.branch.read(cx).value().trim().to_string()
    }

    fn repo(&self) -> Option<&Repo> {
        self.repo.as_ref().and_then(|(_, repo)| repo.as_ref())
    }

    fn refused(&self, cx: &App) -> Option<&str> {
        let branch = self.branch_text(cx);
        self.refused
            .as_ref()
            .filter(|(refused, _)| *refused == branch)
            .map(|(_, message)| message.as_str())
    }

    // On, the branch field takes the keys, its name selected so typing
    // replaces it; off, the folder field takes them back.
    pub fn toggle_worktree(&mut self, window: &mut Window, cx: &mut App) {
        self.worktree = !self.worktree;
        if self.worktree {
            self.focus_branch(window, cx);
        } else {
            let focus = self.input.focus_handle(cx);
            window.focus(&focus, cx);
        }
    }

    pub fn focus_branch(&self, window: &mut Window, cx: &mut App) {
        self.branch.update(cx, |input, cx| {
            input.focus(window, cx);
            input.select_all(window, cx);
        });
    }

    // Tab leaves the branch field for the folder field.
    fn leave_branch(&self, window: &mut Window, cx: &mut App) -> bool {
        if !self.branch.focus_handle(cx).is_focused(window) {
            return false;
        }
        let focus = self.input.focus_handle(cx);
        window.focus(&focus, cx);
        true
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
        if self.leave_branch(window, cx) {
            return;
        }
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
        if dialog.making {
            self.overlay = Some(Overlay::NewTab(dialog));
            return;
        }
        let text = dialog.text(cx);
        let path = expand_home(text.trim(), &self.kennel.home);
        if path.is_dir() {
            let path = path.canonicalize().unwrap_or(path);
            if dialog.worktree {
                self.make_worktree(dialog, path, window, cx);
            } else {
                self.create(path, dialog.program.clone(), window, cx);
                self.leave(Overlay::NewTab(dialog), cx);
            }
            return;
        }
        dialog.error = Some((text, "that folder doesn't exist"));
        self.overlay = Some(Overlay::NewTab(dialog));
        cx.notify();
    }

    // Runs `git worktree add` off the UI thread with the dialog left open,
    // and starts the tab in the new worktree once git is done. The tab starts
    // in the same subfolder it would have in the clone. A refusal shows under
    // the branch field.
    fn make_worktree(
        &mut self,
        mut dialog: NewTab,
        dir: PathBuf,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let branch = dialog.branch_text(cx);
        let made = match Checkout::find(&dir) {
            None => Err("that folder isn't in a git repository"),
            Some(checkout) if checkout.is_submodule() => Err("that folder is a submodule"),
            Some(checkout) => git::check_branch(&branch).map(|()| checkout),
        };
        let checkout = match made {
            Ok(checkout) => checkout,
            Err(message) => {
                dialog.refused = Some((branch, message.to_string()));
                self.overlay = Some(Overlay::NewTab(dialog));
                cx.notify();
                return;
            }
        };
        let target = git::worktree_path(&checkout.main(), &branch);
        let inside = dir
            .strip_prefix(&checkout.top)
            .map(Path::to_path_buf)
            .unwrap_or_default();
        dialog.making = true;
        self.overlay = Some(Overlay::NewTab(dialog));
        cx.notify();
        let opened = self.opened;
        cx.spawn_in(window, async move |this, cx| {
            let (from, to, name) = (dir.clone(), target.clone(), branch.clone());
            let made = cx
                .background_spawn(async move { git::add_worktree(&from, &name, &to) })
                .await;
            let _ = this.update_in(cx, |this, window, cx| {
                // Joining an empty path would leave a trailing slash.
                let start = Some(inside)
                    .filter(|inside| !inside.as_os_str().is_empty())
                    .map(|inside| target.join(inside))
                    .filter(|dir| dir.is_dir())
                    .unwrap_or(target);
                this.worktree_made(opened, made, start, branch, window, cx);
            });
        })
        .detach();
    }

    fn worktree_made(
        &mut self,
        opened: u64,
        made: Result<(), String>,
        start: PathBuf,
        branch: String,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        // The same dialog, still open: not closed, nor closed and opened again.
        let waiting = self.opened == opened && matches!(self.overlay, Some(Overlay::NewTab(_)));
        match (made, waiting) {
            (Ok(()), true) => {
                if let Some(Overlay::NewTab(dialog)) = self.overlay.take() {
                    self.create(start, dialog.program.clone(), window, cx);
                    self.leave(Overlay::NewTab(dialog), cx);
                }
            }
            (Ok(()), false) => {
                let at = tilde(&start, &self.kennel.home);
                self.toast(format!("made worktree {at}"), false, cx);
            }
            (Err(message), true) => {
                if let Some(Overlay::NewTab(dialog)) = &mut self.overlay {
                    dialog.making = false;
                    dialog.refused = Some((branch, message));
                }
                cx.notify();
            }
            (Err(message), false) => self.toast(message, true, cx),
        }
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

    // Starts looking for the checkout the folder text is in when the text
    // has changed since the last answer and no lookup is running. A text
    // typed meanwhile gets its own lookup once this one is back.
    fn look_for_repo(&mut self, cx: &mut Context<Workspace>) {
        let Some(Overlay::NewTab(dialog)) = &mut self.overlay else {
            return;
        };
        let text = dialog.text(cx);
        if dialog.looking || dialog.repo.as_ref().is_some_and(|(seen, _)| *seen == text) {
            return;
        }
        dialog.looking = true;
        let dir = expand_home(text.trim(), &self.kennel.home);
        let opened = self.opened;
        cx.spawn(async move |this, cx| {
            let repo = cx.background_spawn(async move { Repo::find(&dir) }).await;
            let _ = this.update(cx, |this, cx| {
                // Not for a dialog closed, or closed and opened again.
                if this.opened != opened {
                    return;
                }
                if let Some(Overlay::NewTab(dialog)) = &mut this.overlay {
                    dialog.looking = false;
                    dialog.repo = Some((text, repo));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(super) fn render_new_tab(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> AnyElement {
        let t = theme::tokens(cx).clone();
        let home = self.kennel.home.clone();
        self.look_for_repo(cx);
        let Some(Overlay::NewTab(dialog)) = &self.overlay else {
            return Empty.into_any_element();
        };
        let focused = dialog.input.focus_handle(cx).is_focused(window);
        let ui_font = cx.theme().font_family.clone();
        let matches = dialog
            .matches(cx)
            .map(|names| dialog.render_matches(names, ui_font, &t));
        let error = dialog.error(cx);
        let label_color = field_color(error.is_some(), focused, t.text_muted, &t);
        let program = dialog.program.clone();
        let browse = icon_button("browse", IconName::FolderOpen.path(), &t)
            .tooltip(tooltip("choose a folder", None))
            .tooltip_show_delay(TOOLTIP_DELAY)
            .on_click(cx.listener(|this, _, window, cx| this.browse(window, cx)));
        let field = field(error.is_some(), focused, &t)
            .pr(px(4.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(bare_input(&dialog.input, 13., 30.)),
            )
            .child(browse);
        // Only inside a git checkout that isn't a submodule, unless it is
        // already on.
        let worktree = (dialog.worktree || dialog.repo().is_some_and(|repo| !repo.submodule))
            .then(|| worktree_section(dialog, &home, &t, window, cx));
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
            .children(worktree)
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

// A text field's frame: red with an error, accent and a glow with focus.
fn field(error: bool, focused: bool, t: &Tokens) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(4.))
        .h(px(32.))
        .pl(px(10.))
        .pr(px(10.))
        .rounded(px(6.))
        .bg(t.bg_pane)
        .border_1()
        .border_color(field_color(error, focused, t.border, t))
        .font_family(MONO)
        .when(focused && !error, |el| el.shadow(focus_glow(t)))
}

fn field_color(error: bool, focused: bool, idle: Hsla, t: &Tokens) -> Hsla {
    match (error, focused) {
        (true, _) => t.danger,
        (false, true) => t.accent,
        (false, false) => idle,
    }
}

// "in a new worktree" with its key, and once it is on, the branch field and
// a line saying where the worktree goes, or why git said no.
fn worktree_section(
    dialog: &NewTab,
    home: &Path,
    t: &Tokens,
    window: &Window,
    cx: &mut Context<Workspace>,
) -> Div {
    let on = dialog.worktree;
    let check = div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(14.))
        .rounded(px(3.))
        .border_1()
        .border_color(if on { t.accent } else { t.border_strong })
        .when(on, |el| {
            el.bg(t.accent)
                .child(icon(IconName::Check.path(), 10., t.accent_fg))
        });
    let hover = t.text_secondary;
    let toggle = div()
        .id("worktree-toggle")
        .flex()
        .items_center()
        .gap(px(8.))
        .mt(px(12.))
        .h(px(20.))
        .cursor_pointer()
        .text_size(px(12.))
        .text_color(if on { t.text_secondary } else { t.text_muted })
        .hover(move |s| s.text_color(hover))
        .child(check)
        .child(div().flex_1().child("in a new worktree"))
        .child(keys("alt+b", t))
        .on_click(cx.listener(|this, _, window, cx| {
            if let Some(Overlay::NewTab(dialog)) = &mut this.overlay {
                dialog.toggle_worktree(window, cx);
                cx.notify();
            }
        }));
    let section = div().flex().flex_col().child(toggle);
    if !on {
        return section;
    }
    let focused = dialog.branch.focus_handle(cx).is_focused(window);
    let refused = dialog.refused(cx);
    let branch = dialog.branch_text(cx);
    let (note, bad) = match (refused, dialog.repo()) {
        (Some(message), _) => (message.to_string(), true),
        // The first lookup isn't back yet.
        (None, None) if dialog.repo.is_none() => (String::new(), false),
        (None, None) => ("that folder isn't in a git repository".into(), true),
        (None, Some(repo)) if repo.submodule => ("that folder is a submodule".into(), true),
        (None, Some(_)) if dialog.making => ("git is making the worktree".into(), false),
        (None, Some(repo)) => {
            let from = repo
                .head
                .as_ref()
                .map_or("HEAD".into(), |h| h.label().to_string());
            let at = tilde(&git::worktree_path(&repo.main, &branch), home);
            (format!("a new branch from {from}, in {at}"), false)
        }
    };
    let field = field(bad, focused, t).child(div().flex_1().min_w_0().child(bare_input(
        &dialog.branch,
        13.,
        30.,
    )));
    section
        .child(label("branch", field_color(bad, focused, t.text_muted, t)).mt(px(12.)))
        .child(field)
        .child(
            div()
                .mt(px(4.))
                // Holds its line while the first lookup is out.
                .min_h(px(16.))
                .text_size(px(12.))
                .line_height(px(16.))
                .text_color(if bad { t.danger } else { t.text_muted })
                .child(note),
        )
}

fn label(text: &'static str, color: Hsla) -> Div {
    div()
        .mb(px(6.))
        .text_size(px(12.))
        .line_height(px(16.))
        .text_color(color)
        .child(text)
}
