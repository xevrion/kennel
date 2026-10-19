use std::cmp::Reverse;
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use gpui_kit::assets::IconNamed;
use gpui_kit::component::IconName;
use gpui_kit::component::input::InputState;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use kennel::agents::{self, Agent, Program};
use kennel::git::{self, Checkout, Head};
use kennel::paths::{self, expand_home, tilde};
use kennel::platform;
use kennel::provider::Provider;
use kennel::sessions::Session;

use super::controls::{
    Kind, TOOLTIP_DELAY, bare_input, hint, icon, icon_button, input_frame, key_button, keycap,
    keycap_disabled, popover_surface, section_label, switch, tooltip,
};
use super::forms::{dialog_body, dialog_footer, field_error, field_label};
use super::marks;
use super::style::px;
use super::style::{
    H_INPUT, H_MENU_ITEM, R_SEGMENT, R_SM, S2, S4, S6, S8, S16, S20, Type, TypeExt,
};
use super::theme::{self, Elevation, Tokens, mono};
use super::workspace::{Overlay, Workspace};
use crate::app::Kennel;
use crate::keys;
use crate::procs;

// Rows the folder list shows at once, and how many recent folders it offers.
const MATCH_ROWS: usize = 6;
const RECENT: usize = 5;

// Programs per row in the run choice; more wrap onto the next row. Four
// keeps a name like "opencode" whole beside its mark.
const PROGRAM_COLUMNS: usize = 4;
// The run choice's thumbs, taller than a segmented control's to hold a mark.
const H_PROGRAM: f32 = 32.;

pub struct NewTab {
    pub input: Entity<InputState>,
    pub program: Program,
    // The folder text the dialog opened with. Tab on it offers the folders
    // you were in lately instead of its subfolders.
    start: String,
    recent: Option<Vec<String>>,
    // Each is kept with the text it was made for, and shows only while the
    // input still holds that text: typing hides them without any bookkeeping.
    error: Option<(String, String)>,
    listed: Option<Listed>,
    selected: usize,
    // The programs whose command isn't on PATH, once looked up off the UI
    // thread; they can't be picked.
    missing: Vec<Program>,
    // The presets you haven't added whose command is on PATH, found in the
    // same look: every agent CLI you have shows up without any setup, and
    // opening one adds it to your agents.
    found: Vec<Agent>,
    checked: bool,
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
    // What a new claude or codex session starts on (alt+t), if anything.
    pub task: Entity<InputState>,
}

// The folder list under the field: subfolders tab completed, or the recent
// folders, for the text it was made for.
struct Listed {
    text: String,
    names: Vec<String>,
    recent: bool,
}

impl Listed {
    // The folder a row names, as typed: a recent folder whole, a subfolder
    // after the folder typed so far.
    fn folder(&self, name: &str) -> String {
        if self.recent {
            return name.to_string();
        }
        let parent = self.text.rfind('/').map_or("", |i| &self.text[..=i]);
        format!("{parent}{name}")
    }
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
                .default_value(start.clone());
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
            start,
            recent: None,
            error: None,
            listed: None,
            selected: 0,
            missing: Vec::new(),
            found: Vec::new(),
            checked: false,
            worktree: false,
            branch,
            repo: None,
            looking: false,
            refused: None,
            making: false,
            task: super::task::input(window, cx),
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

    // Recent folders are offered while the text is the one it opened with.
    fn offers_recent(&self, cx: &App) -> bool {
        self.recent.as_ref().is_some_and(|r| !r.is_empty()) && self.text(cx) == self.start
    }

    // Only inside a git checkout that isn't a submodule, unless it is
    // already on.
    fn can_worktree(&self) -> bool {
        self.worktree || self.repo().is_some_and(|repo| !repo.submodule)
    }

    // On, the branch field takes the keys, its name selected so typing
    // replaces it; off, the folder field takes them back.
    pub fn toggle_worktree(&mut self, window: &mut Window, cx: &mut App) {
        if !self.can_worktree() {
            return;
        }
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

    fn listed(&self, cx: &App) -> Option<&Listed> {
        let text = self.text(cx);
        self.listed
            .as_ref()
            .filter(|listed| listed.text == text && !listed.names.is_empty())
    }

    // Esc closes the folder list before it closes the dialog.
    pub fn close_list(&mut self, cx: &App) -> bool {
        let open = self.listed(cx).is_some();
        self.listed = None;
        open
    }

    fn error(&self, cx: &App) -> Option<&str> {
        let text = self.text(cx);
        self.error
            .as_ref()
            .filter(|(failed, _)| *failed == text)
            .map(|(_, message)| message.as_str())
    }

    // What the run choice offers: your agents, then the presets found on
    // PATH that you haven't added.
    fn offered(&self, agents: &[Agent]) -> Vec<Agent> {
        agents.iter().chain(&self.found).cloned().collect()
    }

    // A found preset this dialog would run, to add to your agents when the
    // tab opens; None for a built-in or an agent you have already.
    pub fn preset_to_add(&self) -> Option<&Agent> {
        let Program::Agent(name) = &self.program else {
            return None;
        };
        self.found.iter().find(|a| &a.name == name)
    }

    // Up and down move through the folder list while it is open, and through
    // the programs otherwise, past the ones that aren't installed.
    pub fn step(&mut self, step: isize, agents: &[Agent], cx: &App) {
        if let Some(count) = self.listed(cx).map(|l| l.names.len()) {
            self.selected = (self.selected as isize + step).clamp(0, count as isize - 1) as usize;
            return;
        }
        let all = Program::all(&self.offered(agents));
        let n = all.len() as isize;
        let mut at = all.iter().position(|p| *p == self.program).unwrap_or(0) as isize;
        for _ in 0..n {
            at = (at + step.signum()).rem_euclid(n);
            if !self.missing.contains(&all[at as usize]) {
                self.program = all[at as usize].clone();
                return;
            }
        }
    }

    // Like a shell: the first tab completes as far as the folders agree and
    // lists them, the next takes the highlighted one. On the text the dialog
    // opened with, the first tab lists recent folders instead.
    pub fn complete(&mut self, home: &Path, window: &mut Window, cx: &mut App) {
        if self.leave_branch(window, cx) || self.leave_task(window, cx) {
            return;
        }
        if self.listed(cx).is_some() {
            self.take(self.selected, window, cx);
            return;
        }
        let text = self.text(cx);
        if self.offers_recent(cx) {
            let names = self.recent.clone().unwrap_or_default();
            self.listed = Some(Listed {
                text,
                names,
                recent: true,
            });
            self.selected = 0;
            return;
        }
        let (completed, names) = paths::complete_dir(&text, home);
        let text = completed.unwrap_or(text);
        self.set_text(text.clone(), window, cx);
        self.listed = Some(Listed {
            text,
            names,
            recent: false,
        });
        self.selected = 0;
    }

    // The list's row `index` goes into the field: a recent folder whole, a
    // subfolder after the folder typed so far, ready for the next tab.
    fn take(&mut self, index: usize, window: &mut Window, cx: &mut App) {
        let Some(listed) = self.listed.take() else {
            return;
        };
        let Some(name) = listed.names.get(index) else {
            return;
        };
        let next = listed.folder(name);
        let next = if listed.recent { next } else { next + "/" };
        self.set_text(next, window, cx);
    }

    pub fn set_text(&self, text: String, window: &mut Window, cx: &mut App) {
        self.input.update(cx, |input, cx| {
            input.set_value(text, window, cx);
            show_end(input, cx);
        });
    }

    // Floats under the field, so the dialog keeps its height whatever it
    // lists. The rows are mono like the field; `used` says what each
    // folder already holds.
    fn render_list(
        &self,
        listed: &Listed,
        used: impl Fn(&str) -> Option<String>,
        t: &Tokens,
        cx: &mut Context<Workspace>,
    ) -> Div {
        let first = self.selected.saturating_sub(MATCH_ROWS - 1);
        let rest = listed.names.len().saturating_sub(first + MATCH_ROWS);
        let rows = listed
            .names
            .iter()
            .enumerate()
            .skip(first)
            .take(MATCH_ROWS)
            .map(|(i, name)| {
                let row = Row {
                    index: i,
                    name,
                    recent: listed.recent,
                    selected: i == self.selected,
                    used: used(&listed.folder(name)),
                };
                list_row(row, t, cx)
            });
        popover_surface(t)
            .w_full()
            // Over the dialog's own controls: they take no pointer under it.
            .occlude()
            .when(listed.recent, |el| {
                el.child(section_label("recent", t).h(px(24.)).pl(px(S6)))
            })
            .children(rows)
            .when(rest > 0, |el| {
                el.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(S6))
                        .h(px(24.))
                        .px(px(S6))
                        .typ(Type::Small)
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

// One row of the folder list.
struct Row<'a> {
    index: usize,
    name: &'a str,
    recent: bool,
    selected: bool,
    // "2 tabs" or "5 sessions" already in the folder.
    used: Option<String>,
}

fn list_row(row: Row, t: &Tokens, cx: &mut Context<Workspace>) -> Stateful<Div> {
    let Row {
        index,
        name,
        recent,
        selected,
        used,
    } = row;
    let text = if recent {
        name.to_string()
    } else {
        format!("{name}/")
    };
    // Like a menu, the pointer moves the highlight, so only one row is ever
    // lit and enter takes the one you see; a press deepens it.
    let pressed = t.selected_hover;
    div()
        .id(("folder-row", index))
        .flex()
        .flex_none()
        .items_center()
        .gap(px(S8))
        .h(px(H_MENU_ITEM))
        .px(px(S6))
        .rounded(px(R_SM))
        .font_family(mono())
        .text_size(px(13.))
        .text_color(if selected {
            t.text_primary
        } else {
            t.text_secondary
        })
        .cursor_pointer()
        .when(selected, |el| el.bg(t.selected))
        .active(move |s| s.bg(pressed))
        .on_mouse_move(cx.listener(move |this, _, _, cx| {
            if let Some(Overlay::NewTab(dialog)) = &mut this.overlay
                && dialog.selected != index
            {
                dialog.selected = index;
                cx.notify();
            }
        }))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis_start()
                .child(text),
        )
        .children(used.map(|used| {
            div()
                .flex_none()
                .typ(Type::Mono)
                .text_color(t.text_muted)
                .child(used)
        }))
        .on_click(cx.listener(move |this, _, window, cx| {
            if let Some(Overlay::NewTab(dialog)) = &mut this.overlay {
                dialog.selected = index;
                dialog.take(index, window, cx);
                let focus = dialog.input.focus_handle(cx);
                window.focus(&focus, cx);
                cx.notify();
            }
        }))
}

impl Workspace {
    pub(super) fn submit_new_tab(
        &mut self,
        mut dialog: Box<NewTab>,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        if dialog.making {
            self.overlay = Some(Overlay::NewTab(dialog));
            return;
        }
        // Enter with the list open opens the highlighted folder: a recent
        // one, or the subfolder, which take() leaves as a whole path.
        if dialog.listed(cx).is_some() {
            dialog.take(dialog.selected, window, cx);
        }
        let text = dialog.text(cx);
        let path = expand_home(text.trim(), &self.kennel.home);
        if path.is_dir() {
            let path = platform::canonical(&path);
            if dialog.worktree {
                self.make_worktree(dialog, path, window, cx);
            } else {
                self.next_task = dialog.task_text(cx);
                self.adopt_preset(&dialog);
                self.create(path, dialog.program.clone(), window, cx);
                self.leave(Overlay::NewTab(dialog), cx);
            }
            return;
        }
        // Said under the field, which turns red until the text changes.
        let at = tilde(&path, &self.kennel.home);
        let message = if text.trim().is_empty() {
            "type the folder to start in".to_string()
        } else if path.exists() {
            format!("{at} is a file, not a folder")
        } else {
            format!("no folder at {at}")
        };
        dialog.error = Some((text, message));
        self.overlay = Some(Overlay::NewTab(dialog));
        cx.notify();
    }

    // Runs `git worktree add` off the UI thread with the dialog left open,
    // and starts the tab in the new worktree once git is done. The tab starts
    // in the same subfolder it would have in the clone. A refusal shows under
    // the branch field.
    fn make_worktree(
        &mut self,
        mut dialog: Box<NewTab>,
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
                    self.next_task = dialog.task_text(cx);
                    self.adopt_preset(&dialog);
                    self.create(start, dialog.program.clone(), window, cx);
                    self.leave(Overlay::NewTab(dialog), cx);
                }
            }
            (Ok(()), false) => {
                let at = tilde(&start, &self.kennel.home);
                self.done(format!("made worktree {at}"), cx);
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

    // A tab is about to run a preset the dialog found but you never added:
    // add it to your agents first, as settings would, so the tab can start
    // and wake again after a restart, and you can edit it there later. If
    // agents.json can't be saved, the tab still tries to start and says why
    // it couldn't, as for any agent that has gone.
    fn adopt_preset(&mut self, dialog: &NewTab) {
        if let Some(preset) = dialog.preset_to_add().cloned()
            && let Err(err) = self.kennel.add_agent(preset)
        {
            eprintln!("kennel-desktop: could not add the agent: {err}");
        }
    }

    // Once per dialog, off the UI thread: which programs' commands aren't
    // on PATH, and which of the presets you haven't added are. A shell is
    // always there. PATH is the one kennel runs with, which on a Mac opened
    // from the Dock is your login shell's (platform::env), so what is found
    // here is what a tab would find on every system.
    fn look_for_programs(&mut self, cx: &mut Context<Workspace>) {
        let presets: Vec<Agent> = agents::presets()
            .into_iter()
            .filter(|p| self.kennel.agent(&p.name).is_none())
            .collect();
        let offered: Vec<Agent> = self.kennel.agents.iter().chain(&presets).cloned().collect();
        let commands: Vec<(Program, String)> = Program::all(&offered)
            .into_iter()
            .filter_map(|program| {
                let command = match &program {
                    Program::Builtin(Provider::Shell) => return None,
                    Program::Builtin(provider) => provider.label().to_string(),
                    Program::Agent(name) => agents::find(&offered, name)?.command.clone(),
                };
                Some((program, command))
            })
            .collect();
        let Some(Overlay::NewTab(dialog)) = &mut self.overlay else {
            return;
        };
        if dialog.checked {
            return;
        }
        dialog.checked = true;
        let opened = self.opened;
        cx.spawn(async move |this, cx| {
            let missing = cx
                .background_spawn(async move {
                    commands
                        .into_iter()
                        .filter(|(_, command)| !procs::installed(command))
                        .map(|(program, _)| program)
                        .collect::<Vec<_>>()
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.opened != opened {
                    return;
                }
                if let Some(Overlay::NewTab(dialog)) = &mut this.overlay {
                    // Presets you don't have aren't offered at all; the ones
                    // you do join the run choice after your own agents.
                    dialog.found = presets
                        .into_iter()
                        .filter(|p| !missing.contains(&Program::Agent(p.name.clone())))
                        .collect();
                    // A default program that isn't installed could only
                    // fail to start, so the first one that is takes its place.
                    if missing.contains(&dialog.program) {
                        let all = Program::all(&dialog.offered(&this.kennel.agents));
                        if let Some(there) = all.into_iter().find(|p| !missing.contains(p)) {
                            dialog.program = there;
                        }
                    }
                    dialog.missing = missing;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    // The folders of your tabs and of your sessions, newest first, without
    // the one the dialog starts in. A tab was last used when it last showed
    // a sign of life, or when its session was last written, if that is later.
    fn recent_folders(&self, start: &str) -> Vec<String> {
        let home = &self.kennel.home;
        let (now, clock) = (Instant::now(), SystemTime::now());
        let sessions = || self.sessions.iter().flatten();
        let tabs = self.kennel.tabs.iter().map(|tab| {
            let quiet = clock
                .checked_sub(now.saturating_duration_since(tab.quiet_since))
                .unwrap_or(UNIX_EPOCH);
            let written = tab
                .spec
                .session
                .as_ref()
                .and_then(|id| sessions().find(|s| s.id == *id))
                .map(|s| s.modified);
            (&tab.spec.cwd, written.map_or(quiet, |w| w.max(quiet)))
        });
        let mut dirs: Vec<(&PathBuf, SystemTime)> = tabs
            .chain(sessions().map(|s| (&s.cwd, s.modified)))
            .collect();
        dirs.sort_by_key(|(_, used)| Reverse(*used));
        let mut folders: Vec<String> = Vec::new();
        for (dir, _) in dirs {
            let text = tilde(dir, home);
            if text != start && !folders.contains(&text) {
                folders.push(text);
            }
            if folders.len() == RECENT {
                break;
            }
        }
        folders
    }

    pub(super) fn render_new_tab(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> AnyElement {
        let t = theme::tokens(cx).clone();
        let home = self.kennel.home.clone();
        self.look_for_repo(cx);
        self.look_for_programs(cx);
        let recent = match &self.overlay {
            Some(Overlay::NewTab(dialog)) if dialog.recent.is_none() => {
                Some(self.recent_folders(&dialog.start))
            }
            _ => None,
        };
        let calm = self.calm(cx);
        let Some(Overlay::NewTab(dialog)) = &mut self.overlay else {
            return Empty.into_any_element();
        };
        if recent.is_some() {
            dialog.recent = recent;
        }
        let knob = self.fx.knob("worktree", dialog.worktree, calm);
        let Some(Overlay::NewTab(dialog)) = &self.overlay else {
            return Empty.into_any_element();
        };
        let focused = dialog.input.focus_handle(cx).is_focused(window);
        let error = dialog.error(cx);
        let sessions = self.sessions.as_deref().unwrap_or_default();
        let used = |text: &str| folder_use(&expand_home(text, &home), &self.kennel, sessions);
        let list = dialog
            .listed(cx)
            .map(|listed| dialog.render_list(listed, used, &t, cx));
        let browse = icon_button("browse", IconName::FolderOpen.path(), &t)
            .mr(px(-S6))
            .tooltip(tooltip("choose a folder", None))
            .tooltip_show_delay(TOOLTIP_DELAY)
            .on_click(cx.listener(|this, _, window, cx| this.browse(window, cx)));
        let field = input_frame(&t, focused && error.is_none())
            .when(error.is_some(), |el| el.border_color(t.danger))
            .font_family(mono())
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(bare_input(&dialog.input, 13., 30.)),
            )
            .child(browse);
        let folder_hint = if dialog.offers_recent(cx) {
            hint("tab", "recent folders", &t)
        } else {
            hint("tab", "complete", &t)
        };
        let folder = div()
            .flex()
            .flex_col()
            .mt(px(S20))
            .child(label_row("folder", folder_hint, &t))
            .child(div().relative().child(field).children(list.map(|list| {
                deferred(
                    div()
                        .absolute()
                        .top(px(H_INPUT + S4))
                        .left_0()
                        .right_0()
                        .child(list),
                )
            })))
            .children(error.map(|message| field_error(message.to_string(), &t)));
        let program = dialog.program.clone();
        let offered = dialog.offered(&self.kennel.agents);
        let run = div()
            .flex()
            .flex_col()
            .mt(px(S16))
            .child(label_row("run", hint("up+down", "to switch", &t), &t))
            .child(self.programs(&program, &dialog.missing, &offered, &t, cx))
            .child(wake_note(&program, &offered, &t));
        let task = super::task::section(dialog, &t, window, cx);
        let worktree = worktree_section(dialog, knob, &home, &t, window, cx);
        let footer = dialog_footer()
            .child(
                key_button("new-cancel", "cancel", "esc", Kind::Ghost, &t)
                    .on_click(cx.listener(|this, _, window, cx| this.close_overlay(window, cx))),
            )
            .child(
                key_button("new-create", "open", "enter", Kind::Primary, &t).on_click(cx.listener(
                    |this, _, window, cx| {
                        if let Some(Overlay::NewTab(dialog)) = this.overlay.take() {
                            this.submit_new_tab(dialog, window, cx);
                        }
                    },
                )),
            );
        dialog_body("new tab", None, &t)
            .child(folder)
            .child(run)
            .child(task)
            .child(worktree)
            .child(footer)
            .on_action(cx.listener(Self::focus_task))
            .into_any_element()
    }

    // The built-ins and your agents, in rows of equal cells.
    fn programs(
        &self,
        chosen: &Program,
        missing: &[Program],
        agents: &[Agent],
        t: &Tokens,
        cx: &mut Context<Workspace>,
    ) -> Div {
        let all = Program::all(agents);
        let columns = all.len().min(PROGRAM_COLUMNS) as u16;
        let cells: Vec<Stateful<Div>> = all
            .iter()
            .enumerate()
            .map(|(i, program)| {
                let there = !missing.contains(program);
                program_thumb(i, program, program == chosen, there, agents, t, cx)
            })
            .collect();
        div()
            .grid()
            .grid_cols(columns)
            .p(px(S2))
            .gap(px(S2))
            .rounded(px(R_SEGMENT))
            .bg(t.bg_inset)
            .border_1()
            .border_color(t.divider)
            .children(cells)
    }
}

// One of the run choice's thumbs: the segmented control's look at a taller
// size, with the program's mark. One whose command isn't installed is drawn
// disabled and says why.
// Under the run choice: what waking the chosen program's tab does, said
// plainly, since only claude and codex can resume an exact session.
fn wake_note(program: &Program, agents: &[Agent], t: &Tokens) -> Div {
    let text = match program {
        Program::Builtin(Provider::Shell) => {
            "a shell starts fresh in the folder when its tab wakes".to_string()
        }
        Program::Builtin(provider) => {
            format!(
                "{} wakes into its exact session after a restart",
                provider.label()
            )
        }
        Program::Agent(name) => match agents::find(agents, name) {
            Some(agent) if agent.resume.is_some() => {
                format!("{name} continues its latest session in this folder when its tab wakes")
            }
            _ => format!("{name} starts a new session each time its tab wakes"),
        },
    };
    div()
        .mt(px(S6))
        .typ(Type::Small)
        .text_color(t.text_muted)
        .child(text)
}

fn program_thumb(
    index: usize,
    program: &Program,
    chosen: bool,
    there: bool,
    agents: &[Agent],
    t: &Tokens,
    cx: &mut Context<Workspace>,
) -> Stateful<Div> {
    let (hover, pressed, lit) = (t.hover, t.pressed, t.text_primary);
    let color = match (there, chosen) {
        (false, _) => t.text_disabled,
        (true, true) => t.text_primary,
        (true, false) => t.text_muted,
    };
    let label = program.label().to_string();
    let missing = format!("{label} isn't installed");
    let program = program.clone();
    div()
        .id(("program", index))
        .group("program")
        .flex()
        .min_w_0()
        .h(px(H_PROGRAM))
        .px(px(S8))
        .items_center()
        .justify_center()
        .gap(px(S6))
        .rounded(px(R_SM))
        .typ(Type::Body)
        .text_color(color)
        .when(chosen, |el| {
            el.bg(t.bg_elevated)
                .shadow(t.shadow(Elevation::Raised))
                .font_weight(FontWeight::MEDIUM)
        })
        .child(marks::program(&program, agents, color))
        .child(div().min_w_0().truncate().child(label))
        .when(!there, |el| {
            el.tooltip(tooltip(missing, None))
                .tooltip_show_delay(TOOLTIP_DELAY)
        })
        .when(there && !chosen, |el| {
            el.cursor_pointer()
                .hover(move |s| s.bg(hover).text_color(lit))
                .active(move |s| s.bg(pressed))
        })
        .when(there, |el| {
            el.on_click(cx.listener(move |this, _, _, cx| {
                if let Some(Overlay::NewTab(dialog)) = &mut this.overlay {
                    dialog.program = program.clone();
                    cx.notify();
                }
            }))
        })
}

// What a folder already holds: its tabs, or with none, the claude and codex
// sessions started there. Nothing for a folder with neither.
fn folder_use(dir: &Path, kennel: &Kennel, sessions: &[Session]) -> Option<String> {
    let tabs = kennel
        .tabs
        .iter()
        .filter(|t| platform::same_folder_text(&t.spec.cwd, dir))
        .count();
    let sessions = sessions
        .iter()
        .filter(|s| platform::same_folder_text(&s.cwd, dir))
        .count();
    match (tabs, sessions) {
        (0, 0) => None,
        (1, _) => Some("1 tab".into()),
        (0, 1) => Some("1 session".into()),
        (0, n) => Some(format!("{n} sessions")),
        (n, _) => Some(format!("{n} tabs")),
    }
}

// A field's label with what its keys do at the right.
fn label_row(text: &'static str, aside: Div, t: &Tokens) -> Div {
    div()
        .flex()
        .items_end()
        .justify_between()
        .mb(px(S6))
        .child(field_label(text, t).mb_0())
        .child(aside)
}

// "in a new worktree" as a switch with its key, and once it is on, the
// branch field and a line saying where the worktree goes, or why git said no.
// The switch is always there, so the dialog keeps its height while the
// folder changes; outside a checkout it is drawn disabled and says why.
fn worktree_section(
    dialog: &NewTab,
    knob: f32,
    home: &Path,
    t: &Tokens,
    window: &Window,
    cx: &mut Context<Workspace>,
) -> Div {
    let on = dialog.worktree;
    let usable = dialog.can_worktree();
    // Nothing to say until the first lookup is back.
    let why = match (&dialog.repo, dialog.repo()) {
        (None, _) => None,
        (Some(_), None) => Some("that folder isn't in a git repository"),
        (Some(_), Some(repo)) if repo.submodule => Some("that folder is a submodule"),
        (Some(_), Some(_)) => None,
    };
    let toggle = div()
        .id("worktree-toggle")
        .flex()
        .items_center()
        .gap(px(S8))
        .h(px(H_INPUT))
        .typ(Type::Body)
        .text_color(if usable {
            t.text_primary
        } else {
            t.text_disabled
        })
        .child(div().flex_1().child("in a new worktree"))
        .child(if usable {
            keycap(&keys::key("toggle-worktree"), t)
        } else {
            keycap_disabled(&keys::key("toggle-worktree"), t)
        })
        .child(
            switch("worktree-switch", on, knob, t)
                .when(!usable, |el| el.opacity(0.4).cursor_default()),
        );
    let toggle = if usable {
        toggle
            .cursor_pointer()
            .on_click(cx.listener(|this, _, window, cx| {
                if let Some(Overlay::NewTab(dialog)) = &mut this.overlay {
                    dialog.toggle_worktree(window, cx);
                    cx.notify();
                }
            }))
    } else {
        toggle.when_some(why, |el, why| {
            el.tooltip(tooltip(why, None))
                .tooltip_show_delay(TOOLTIP_DELAY)
        })
    };
    let section = div().flex().flex_col().mt(px(S8)).child(toggle);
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
        (None, Some(_)) if dialog.making => ("git is making the worktree…".into(), false),
        (None, Some(repo)) => {
            let from = repo
                .head
                .as_ref()
                .map_or("HEAD".into(), |h| h.label().to_string());
            let at = tilde(&git::worktree_path(&repo.main, &branch), home);
            (format!("a new branch from {from}, in {at}"), false)
        }
    };
    let field = input_frame(t, focused && !bad)
        .when(bad, |el| el.border_color(t.danger))
        .font_family(mono())
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(bare_input(&dialog.branch, 13., 30.)),
        );
    section.child(
        div()
            .flex()
            .flex_col()
            .mt(px(S8))
            .child(field_label("branch", t))
            .child(field)
            .child(
                div()
                    .mt(px(S6))
                    // Holds its line while the first lookup is out.
                    .min_h(px(16.))
                    .typ(Type::Small)
                    .text_color(if bad { t.danger_text } else { t.text_muted })
                    .child(note),
            ),
    )
}
