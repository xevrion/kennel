use std::time::SystemTime;

use gpui_kit::*;
use kennel::agents::{self, Program};
use kennel::folders::FolderAt;
use kennel::provider::Provider;
use kennel::sessions::Session;
use kennel::term::Activity;

use super::menu::Menu;
use super::style::px;
use super::tab_row::Renaming;
use super::workspace::{Overlay, Workspace};
use crate::app::{Confirm, Status};
use crate::prefs::{AccentChoice, ThemeChoice};

// The drop-over step's switch, read by the pane.
pub static DROP_OVER: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
// The background step's switch, read by the workspace as it renders.
pub static BACKGROUND: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
// The front step's switch, read by the workspace as it renders.
pub static FRONT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
// The caption-end step's switch: settings draws a minimize, maximize and
// close button at its header's end, as Kennel does where it draws them on
// the right, so a Mac can shoot that header.
pub static CAPTION_END: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
// Set by drag-over-folder: the sidebar keeps a drag no pointer is making.
pub static HOLD_DRAG: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

// Debug builds only: KENNEL_DEMO=help,toast and so on opens the window in a
// given state. Screenshots in a headless compositor use it to reach states
// that need input the compositor cannot deliver.
impl Workspace {
    pub fn demo(&mut self, window: &mut Window, cx: &mut Context<Workspace>) {
        let Ok(steps) = std::env::var("KENNEL_DEMO") else {
            return;
        };
        self.demo_steps(&steps, window, cx);
    }

    // wait=SECS runs the steps after it that much later, once the window is
    // up, so they animate like input would.
    pub(super) fn demo_steps(
        &mut self,
        steps: &str,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let mut rest = steps.split(',').filter(|step| !step.is_empty());
        while let Some(step) = rest.next() {
            let (name, arg) = step.split_once('=').unwrap_or((step, ""));
            if name == "wait" {
                let secs = arg.parse().unwrap_or(1.0);
                let later = rest.collect::<Vec<_>>().join(",");
                cx.spawn_in(window, async move |this, cx| {
                    cx.background_executor()
                        .timer(std::time::Duration::from_secs_f32(secs))
                        .await;
                    let _ =
                        this.update_in(cx, |this, window, cx| this.demo_steps(&later, window, cx));
                })
                .detach();
                break;
            }
            self.demo_step(name, arg, window, cx);
        }
        cx.notify();
    }

    fn demo_step(
        &mut self,
        name: &str,
        arg: &str,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let active = self.kennel.tab().map(|t| t.id);
        match name {
            "new-tab" => self.open_new_tab(window, cx),
            "folder" => {
                if let Some(Overlay::NewTab(dialog)) = &mut self.overlay {
                    dialog.set_text(arg.to_string(), window, cx);
                }
            }
            "complete" => self.complete_new_tab(window, cx),
            // The dialog's "Change" buttons: the sidebar folder the tab
            // goes in, and the account it runs on, each one step round.
            "new-tab-place" => self.next_new_tab_place(window, cx),
            "new-tab-account" => self.next_new_tab_account(window, cx),
            "worktree" => {
                if let Some(Overlay::NewTab(dialog)) = &mut self.overlay {
                    dialog.toggle_worktree(window, cx);
                }
            }
            "branch" => {
                if let Some(Overlay::NewTab(dialog)) = &self.overlay {
                    let branch = dialog.branch.clone();
                    branch.update(cx, |b, cx| b.set_value(arg.to_string(), window, cx));
                }
            }
            "worktree-tab" => {
                if let Some(id) = active {
                    self.open_worktree_tab(id, window, cx);
                }
            }
            // The confirm "remove worktree..." opens for the active tab.
            "remove-worktree" => {
                let worktree = self
                    .kennel
                    .tab()
                    .and_then(|tab| self.branches.of(tab)?.worktree.clone());
                if let Some(worktree) = worktree {
                    let (top, main) = (worktree.top, worktree.main);
                    self.confirm(Confirm::RemoveWorktree { top, main }, window, cx);
                }
            }
            "create" => {
                if let Some(Overlay::NewTab(dialog)) = self.overlay.take() {
                    self.submit_new_tab(dialog, window, cx);
                }
            }
            // A race in the new tab dialog, its lanes made and started,
            // then the compare view, a lane's files, the keep question and
            // the tidy one (ui/race.rs).
            "race" | "race-add" | "race-start" | "compare" | "compare-open" | "compare-file"
            | "keep" | "tidy" => self.demo_race(name, arg, window, cx),
            "picker" => self.open_picker(window, cx),
            // picker-down=N moves the picker's highlight N rows, as the
            // arrow keys do, so the preview shows another session.
            "picker-down" => {
                if let Some(Overlay::Picker(picker)) = &mut self.overlay {
                    picker.step(arg.parse().unwrap_or(1));
                }
            }
            // The session library as its key opens it, to see a sheet's
            // width and the scrim behind it.
            "library" => self.open_library(&crate::actions::OpenLibrary, window, cx),
            "query" => {
                if let Some(Overlay::Picker(picker)) = &self.overlay {
                    let query = picker.query.clone();
                    query.update(cx, |q, cx| q.set_value(arg.replace('_', " "), window, cx));
                    // Setting the value is not typing: no change event comes.
                    self.refilter(None, cx);
                } else if let Some(Overlay::Library(library)) = &self.overlay {
                    // Filter words and their chips, as in the picker.
                    let query = library.query.clone();
                    query.update(cx, |q, cx| q.set_value(arg.replace('_', " "), window, cx));
                    self.refilter_library(cx);
                }
            }
            "inside" => self.toggle_inside(window, cx),
            // "Who wrote this?": its key, a query typed into its finder,
            // straight to who-file=PATH:LINE (from the open tab's folder),
            // and enter.
            "who" => self.who_wrote(&crate::actions::WhoWrote, window, cx),
            // The key that copies the last answer: the picker's or the
            // library's highlighted session when one is open, else the
            // active tab's. The toast says what was copied.
            "copy-answer" => window.dispatch_action(Box::new(crate::actions::CopyAnswer), cx),
            "who-query" => {
                if let Some(Overlay::Who(view)) = &self.overlay {
                    let query = view.query.clone();
                    query.update(cx, |q, cx| q.set_value(arg.replace('_', " "), window, cx));
                    self.refilter_who(cx);
                }
            }
            "who-file" | "file-menu" => {
                let (path, line) = match arg.rsplit_once(':') {
                    Some((path, line)) if line.parse::<u32>().is_ok() => (path, line.parse().ok()),
                    _ => (arg, None),
                };
                let cwd = self
                    .kennel
                    .tab()
                    .map(|t| t.spec.cwd.clone())
                    .unwrap_or_default();
                let path = cwd.join(path);
                if name == "who-file" {
                    self.show_who(path, line.map(|l: u32| l as usize), window, cx);
                } else if let Some(id) = active {
                    let place = crate::open_file::Place {
                        path,
                        line,
                        col: None,
                    };
                    let menu = Menu::file(id, place, point(px(420.), px(260.)));
                    self.open_overlay(Overlay::Menu(menu), window, cx);
                }
            }
            "who-enter" => self.submit_who(window, cx),
            // Its "Commit by session" button: the plan, not the commits
            // (who-enter after it makes them).
            "who-commits" => self.plan_commits(window, cx),
            // Its plan's "Sign off each commit" box, ticked or cleared.
            "signoff" => self.toggle_signoff(cx),
            // A file dropped on the open "Who wrote this?".
            "who-drop" => {
                let cwd = self
                    .kennel
                    .tab()
                    .map(|t| t.spec.cwd.clone())
                    .unwrap_or_default();
                self.who_dropped(&[cwd.join(arg)], window, cx);
            }
            // Reads the session list again under an open picker, as opening
            // it does, to see rows follow their sessions when the order moves.
            "rescan" => self.scan(cx),
            // The welcome's states without installing or removing anything:
            // welcome-agents=none, claude, codex or both answers the check
            // for agents on PATH as if it found those, and
            // welcome-sessions=N makes the scan find N made-up sessions
            // (0 for a computer with none yet).
            "welcome-agents" => {
                let found = match arg {
                    "none" => [false, false],
                    "claude" => [true, false],
                    "codex" => [false, true],
                    _ => [true, true],
                };
                self.welcome.pretend(found);
            }
            "welcome-sessions" => {
                let count = arg.parse().unwrap_or(0);
                self.sessions = Some(made_up_sessions(count));
            }
            "switcher" => self.open_switcher(window, cx),
            "switch" => {
                if let Some(Overlay::Switcher(switcher)) = &self.overlay {
                    let query = switcher.query.clone();
                    query.update(cx, |q, cx| q.set_value(arg.replace('_', " "), window, cx));
                    self.refilter_switcher(cx);
                }
            }
            "help" => self.open_overlay(Overlay::Help, window, cx),
            "menu" => {
                if let Some(id) = active {
                    let menu = Menu::new(id, point(px(180.), px(120.)));
                    self.open_overlay(Overlay::Menu(menu), window, cx);
                }
            }
            // The active tab's menu with "Session" open: a claude
            // tab whose fixture transcripts went through a /clear lists them.
            "earlier" => {
                if let Some(id) = active {
                    self.demo_earlier(id, window, cx);
                }
            }
            // more-menu opens the active tab's menu from the pane header's
            // more button, hanging from it as a click there does.
            "more-menu" => {
                if let (Some(id), Some(button)) = (active, self.more_button.get()) {
                    self.open_overlay(Overlay::Menu(Menu::under(id, button)), window, cx);
                }
            }
            // brake-menu: the more menu with the active tab's brake choices
            // open, as pointing at its brake line does.
            "brake-menu" => {
                if let Some(id) = active {
                    self.demo_brake_menu(id, window, cx);
                }
            }
            "close" => {
                if let Some(id) = active {
                    self.confirm(Confirm::Close(id), window, cx);
                }
            }
            "quit" => self.confirm(Confirm::Quit, window, cx),
            // What kennel's own close button does, which a headless
            // compositor cannot click.
            "close-window" => window.dispatch_action(Box::new(crate::actions::CloseWindow), cx),
            "fork-live" => self.confirm(Confirm::ForkLive(fake_session()), window, cx),
            // hand-off=codex: "Continue in..." for the active tab, with a
            // made-up brief and that place picked (a label such as
            // claude_in_Work picks an account).
            "hand-off" => self.demo_hand_off(&arg.replace('_', " "), window, cx),
            // Two sessions running outside kennel in the sidebar, one at work
            // and one done; "elsewhere-open" asks about the one at work.
            "elsewhere" => {
                self.elsewhere.show(fake_elsewhere());
                cx.notify();
            }
            "elsewhere-open" => {
                let holder = crate::platform::Holder::Folder(crate::platform::Holding {
                    pid: 4312,
                    tab: None,
                    terminal: Some("term".into()),
                    cwd: None,
                    newest: false,
                });
                self.confirm(Confirm::OpenElsewhere(fake_session(), holder), window, cx);
            }
            "rename" => {
                if let Some(id) = active {
                    self.start_rename(Renaming::Tab(id), window, cx);
                }
            }
            "settings" => self.open_settings(window, cx),
            // The getting started list and the tips; see onboarding_demo.
            "fresh" | "learn" | "learn-all" | "tip" | "echo" | "corner-fold" | "corner-hide" => {
                self.onboarding_demo(name, arg, cx)
            }
            "zoom" => {
                if let Ok(size) = arg.parse() {
                    self.set_font_size(size, cx);
                }
            }
            // scale=150: the interface size, in percent.
            "scale" => {
                if let Ok(size) = arg.parse() {
                    self.set_interface_size(size, cx);
                }
            }
            // group=NAME:0:2 makes a folder holding the tabs at those places.
            "group" => {
                let mut parts = arg.split(':');
                let name = parts.next().unwrap_or("folder").replace('_', " ");
                let ids: Vec<u64> = parts
                    .filter_map(|p| p.parse::<usize>().ok())
                    .filter_map(|i| self.kennel.tabs.get(i).map(|t| t.id))
                    .collect();
                let folder = self.kennel.new_folder(&name);
                for id in ids {
                    self.kennel.place(id, Some(folder.clone()), None);
                }
            }
            "collapse" => {
                if let Some(id) = arg
                    .parse::<usize>()
                    .ok()
                    .and_then(|i| self.kennel.folders.get(i))
                    .map(|f| f.id.clone())
                {
                    self.kennel.toggle_folder(&id);
                }
            }
            // unfold=N folds folder N at once and unfolds it a moment later,
            // as a click would, so with KENNEL_SLOW and wait= a screenshot
            // catches its tabs coming out from under the header.
            "unfold" => {
                if let Some(id) = arg
                    .parse::<usize>()
                    .ok()
                    .and_then(|i| self.kennel.folders.get(i))
                    .map(|f| f.id.clone())
                {
                    if !self.kennel.folder(&id).is_some_and(|f| f.collapsed) {
                        self.kennel.toggle_folder(&id);
                    }
                    self.demo_steps(&format!("wait=0.5,collapse={arg}"), window, cx);
                }
            }
            "delete-folder" => {
                if let Some(id) = arg
                    .parse::<usize>()
                    .ok()
                    .and_then(|i| self.kennel.folders.get(i))
                    .map(|f| f.id.clone())
                {
                    self.kennel.delete_folder(&id);
                }
            }
            "folder-menu" => {
                if let Some(id) = self.kennel.folders.first().map(|f| f.id.clone()) {
                    let menu = Menu::folder(id, point(px(180.), px(80.)));
                    self.open_overlay(Overlay::Menu(menu), window, cx);
                }
            }
            "rename-folder" => {
                if let Some(id) = self.kennel.folders.first().map(|f| f.id.clone()) {
                    self.start_rename(Renaming::Folder(id), window, cx);
                }
            }
            // presets=opencode:gemini adds those presets to agents.json.
            "presets" => {
                for name in arg.split(':') {
                    if let Some(preset) = agents::presets().into_iter().find(|p| p.name == name) {
                        self.add_agent(preset, cx);
                    }
                }
            }
            // program=N picks the Nth program in the new tab dialog.
            "program" => {
                let all = Program::all(&self.kennel.agents);
                if let (Some(Overlay::NewTab(dialog)), Some(program)) = (
                    &mut self.overlay,
                    arg.parse::<usize>().ok().and_then(|i| all.get(i)),
                ) {
                    dialog.choose(program.clone());
                }
            }
            // more opens "More agents" as alt+m does; more-filter=TEXT types
            // into its filter; tile=N presses the key for tab N+1 there;
            // enter is enter in the dialog.
            "more" => self.more_agents(&crate::actions::MoreAgents, window, cx),
            // more-options opens "More options", with the race switch.
            "more-options" => {
                if let Some(Overlay::NewTab(dialog)) = &mut self.overlay {
                    dialog.toggle_options();
                }
            }
            "more-filter" => {
                if let Some(Overlay::NewTab(dialog)) = &self.overlay
                    && let Some(query) = dialog.more_query()
                {
                    query.update(cx, |q, cx| q.set_value(arg.replace('_', " "), window, cx));
                }
            }
            "tile" => {
                if let Ok(n) = arg.parse() {
                    self.select_tab(&crate::actions::SelectTab(n), window, cx);
                }
            }
            "enter" => self.submit(&crate::actions::Submit, window, cx),
            "agent-form" => self.open_agent_form(window, cx),
            // agent-field=1:my-cli_--fast fills a field, underscores for spaces.
            "agent-field" => {
                if let (Some(Overlay::Agent(form)), Some((field, text))) =
                    (&self.overlay, arg.split_once(':'))
                {
                    let field = field.parse().unwrap_or(0);
                    form.set(field, &text.replace('_', " "), window, cx);
                }
            }
            "agent-add" => {
                if let Some(Overlay::Agent(form)) = self.overlay.take() {
                    self.submit_agent(form, window, cx);
                }
            }
            // env=0 opens the first folder's environment dialog.
            "env" => {
                if let Some(id) = arg
                    .parse::<usize>()
                    .ok()
                    .and_then(|i| self.kennel.folders.get(i))
                    .map(|f| f.id.clone())
                {
                    self.open_env(id, window, cx);
                }
            }
            // env-text=A=1|B=~/x types lines, | between them.
            "env-text" => {
                if let Some(Overlay::Env(form)) = &self.overlay {
                    form.set(&arg.replace('|', "\n"), window, cx);
                }
            }
            // env-account=NAME types the name the folder's account goes by.
            "env-account" => {
                if let Some(Overlay::Env(form)) = &self.overlay {
                    form.set_account(arg, window, cx);
                }
            }
            "env-save" => {
                if let Some(Overlay::Env(form)) = self.overlay.take() {
                    self.submit_env(form, window, cx);
                }
            }
            // watch=TEXT watches the open tab for TEXT (underscores for
            // spaces) through its dialog, as the key and enter would, and
            // watch-keep=TEXT keeps watching after a match; watch alone
            // leaves the dialog open for a screenshot, and watch-bad presses
            // enter on it empty, for its error.
            "watch-bad" => {
                if let Some(id) = self.kennel.tab().map(|t| t.id) {
                    self.open_watch(id, window, cx);
                }
                if let Some(Overlay::Watch(form)) = self.overlay.take() {
                    self.submit_watch(form, window, cx);
                }
            }
            "watch" | "watch-keep" => {
                if let Some(id) = self.kennel.tab().map(|t| t.id) {
                    self.open_watch(id, window, cx);
                }
                if !arg.is_empty()
                    && let Some(Overlay::Watch(mut form)) = self.overlay.take()
                {
                    form.set(&arg.replace('_', " "), name == "watch-keep", window, cx);
                    self.submit_watch(form, window, cx);
                }
            }
            // prompts opens the saved prompts for the active tab, as their
            // key does; prompts-menu the tab's menu with them open;
            // send-prompt=N types the Nth into the active tab, as picking
            // it does. prompt-add=TEXT saves a prompt through its dialog
            // (underscores for spaces), prompt-send=TEXT one that presses
            // enter; prompt-add alone leaves the dialog open, and
            // prompt-edit=N opens it on the Nth; prompt-bad presses enter on
            // it empty, for its error.
            "prompt-bad" => {
                self.open_prompt_form(None, window, cx);
                if let Some(Overlay::Prompt(form)) = self.overlay.take() {
                    self.submit_prompt_form(form, window, cx);
                }
            }
            "prompts" => window.dispatch_action(Box::new(crate::actions::SavedPrompts), cx),
            "prompts-menu" => {
                if let Some(id) = active {
                    self.demo_prompts_menu(id, window, cx);
                }
            }
            "send-prompt" => {
                if let (Some(id), Ok(n)) = (active, arg.parse::<usize>()) {
                    self.send_saved_prompt(id, n.saturating_sub(1), window, cx);
                }
            }
            "prompt-edit" => {
                if let Ok(n) = arg.parse::<usize>() {
                    self.open_prompt_form(Some(n.saturating_sub(1)), window, cx);
                }
            }
            "prompt-add" | "prompt-send" => {
                self.open_prompt_form(None, window, cx);
                if !arg.is_empty()
                    && let Some(Overlay::Prompt(mut form)) = self.overlay.take()
                {
                    form.set(&arg.replace('_', " "), name == "prompt-send", window, cx);
                    self.submit_prompt_form(form, window, cx);
                }
            }
            // save-set=NAME saves the first folder's tabs as a project set
            // through its name dialog, as the folder menu's item and enter
            // would; save-set alone leaves the dialog open for a screenshot.
            "save-set" => {
                if let Some(id) = self.kennel.folders.first().map(|f| f.id.clone()) {
                    self.open_save_set(id, window, cx);
                }
                if !arg.is_empty()
                    && let Some(Overlay::SetName(form)) = self.overlay.take()
                {
                    form.set(&arg.replace('_', " "), window, cx);
                    self.submit_set_form(form, window, cx);
                }
            }
            // open-set=NAME opens the new tab dialog with that set picked;
            // enter then opens its tabs, with whatever stand-in agents are
            // first on PATH.
            "open-set" => {
                self.open_new_tab(window, cx);
                if let Some(Overlay::NewTab(dialog)) = &mut self.overlay {
                    dialog.pick_set_named(&arg.replace('_', " "), window, cx);
                }
            }
            "toast" => self.toast(arg.replace('_', " "), false, cx),
            "toast-act" => self.act_newest(window, cx),
            "toast-focus" => {
                self.focus_newest_toast(window, cx);
            }
            "error" => self.toast(arg.replace('_', " "), true, cx),
            // Later than the window's own first appearance report.
            "light" => cx
                .spawn(async |this, cx| {
                    cx.background_executor()
                        .timer(std::time::Duration::from_secs(1))
                        .await;
                    let _ = this.update(cx, |this, cx| {
                        super::theme::apply(&this.prefs, WindowAppearance::Light, cx);
                        cx.refresh_windows();
                    });
                })
                .detach(),
            // theme=nord shows a theme the way the gallery previews it,
            // without saving it.
            "theme" => {
                super::theme::preview(arg, cx);
                cx.refresh_windows();
            }
            // accent=green, or accent=theme for the theme's own.
            "accent" => {
                self.prefs.accent = AccentChoice::ALL
                    .into_iter()
                    .find(|a| a.label().eq_ignore_ascii_case(arg));
                super::theme::apply(&self.prefs, window.appearance(), cx);
                cx.refresh_windows();
            }
            // mode=system, dark or light, like the settings' segments.
            "mode" => {
                if let Some(mode) = ThemeChoice::ALL
                    .into_iter()
                    .find(|m| m.label().eq_ignore_ascii_case(arg))
                {
                    self.prefs.theme = mode;
                    super::theme::apply(&self.prefs, window.appearance(), cx);
                    cx.refresh_windows();
                }
            }
            "hide-asleep" => self.set_hide_asleep(true, false, cx),
            // The sidebar's rows with their second line, as Settings › Tabs
            // has them at first, or with one line, as it turns it off.
            "two-line-rows" | "one-line-rows" => {
                self.prefs.two_line_rows = name == "two-line-rows";
                self.changes_shown(cx);
            }
            // drop=/a/b:/c d pastes those paths the way a drop on the pane
            // does, for when a real drag can't be made.
            "drop" => {
                if let Some(view) = self.kennel.tab().and_then(|t| t.view()).cloned() {
                    let paths: Vec<std::path::PathBuf> = arg.split(':').map(Into::into).collect();
                    self.paste_dropped(&view, &paths, cx);
                }
            }
            "hide-sidebar" => self.sidebar.pinned = Some(false),
            "show-sidebar" => self.sidebar.pinned = Some(true),
            "focus" => {
                if let Ok(index) = arg.parse() {
                    self.show(index, window, cx);
                }
            }
            "wake" => {
                if let Ok(index) = arg.parse() {
                    self.start(index, false, window, cx);
                }
            }
            // find=QUERY opens the active terminal's find bar with QUERY typed
            // (underscores for spaces); find-older steps up a match, and
            // find-close closes it as esc would.
            "find" => {
                if let Some(view) = self.kennel.tab().and_then(|t| t.view()).cloned() {
                    let query = arg.replace('_', " ");
                    view.update(cx, |view, cx| view.demo_find(&query, window, cx));
                }
            }
            // find-case and find-regex press the open find bar's toggles.
            "find-case" | "find-regex" => {
                if let Some(view) = self.kennel.tab().and_then(|t| t.view()).cloned() {
                    let case = name == "find-case";
                    view.update(cx, |view, cx| {
                        view.flip_find_mode(
                            |mode| {
                                if case {
                                    mode.case = !mode.case;
                                } else {
                                    mode.regex = !mode.regex;
                                }
                            },
                            cx,
                        )
                    });
                }
            }
            "find-older" => {
                if let Some(view) = self.kennel.tab().and_then(|t| t.view()).cloned() {
                    view.update(cx, |view, cx| view.step_find(true, cx));
                }
            }
            // hints labels what the active terminal shows, as its key does;
            // hints-pick=KEYS then types KEYS into them (as, wa, or A for
            // shift+a to copy).
            "hints" | "hints-pick" => {
                if let Some(view) = self.kennel.tab().and_then(|t| t.view()).cloned() {
                    view.update(cx, |view, cx| view.demo_hints(arg, window, cx));
                }
            }
            "find-close" => {
                if let Some(view) = self.kennel.tab().and_then(|t| t.view()).cloned() {
                    view.update(cx, |view, cx| view.demo_close_find(window, cx));
                }
            }
            "busy" => self.demo_activity(),
            // blocked=N has the tab at place N wait on you; finished=N has
            // it finish a turn, which leaves it unseen unless it is active.
            "blocked" | "finished" => {
                if let Some(id) = arg
                    .parse::<usize>()
                    .ok()
                    .and_then(|i| self.kennel.tabs.get(i))
                    .map(|t| t.id)
                {
                    let steps: &[Activity] = match name {
                        "blocked" => &[Activity::Blocked],
                        _ => &[Activity::Working, Activity::Idle],
                    };
                    for &activity in steps {
                        self.kennel.set_activity(id, activity);
                    }
                }
            }
            // asked=N:COMMAND has the tab at place N wait on you to run
            // COMMAND; cut-off=N:DOING marks it cut off while DOING (or
            // mid-turn), with the toast kennel shows at start (turns.rs).
            "asked" | "cut-off" => {
                let (place, text) = arg.split_once(':').unwrap_or((arg, ""));
                if let Ok(place) = place.parse::<usize>() {
                    self.demo_turn(place, text, name == "cut-off", cx);
                }
            }
            "sleep-idle" => self.sleep_idle_tabs(window, cx),
            // exited ends the active tab with an error, exited=N the tab at
            // place N.
            "exited" => {
                let id = match arg.parse::<usize>() {
                    Ok(i) => self.kennel.tabs.get(i).map(|t| t.id),
                    Err(_) => active,
                };
                if let Some(id) = id {
                    self.kennel
                        .exited(id, 1, vec!["error: lost connection".into()]);
                }
            }
            // locate=N rings the tab at place N, as a jump from the switcher.
            "locate" => {
                if let Some(tab) = arg
                    .parse::<usize>()
                    .ok()
                    .and_then(|i| self.kennel.tabs.get(i))
                {
                    self.fx.locate = Some((tab.id, std::time::Instant::now()));
                }
            }
            // peek shows the tab numbers as if ctrl were held.
            "peek" => self.sidebar.peek = true,
            // peek-tab presses the peek key, as if its modifiers stayed
            // held; peek-tab=N peeks at the tab at place N, as alt over its
            // row would.
            "peek-tab" if arg.is_empty() => self.peek_tab(&crate::actions::PeekTab, window, cx),
            "peek-tab" => {
                if let Some(id) = (arg.parse::<usize>().ok())
                    .and_then(|i| self.kennel.tabs.get(i))
                    .map(|t| t.id)
                {
                    self.open_glance(id, super::glance::By::Hover, window, cx);
                }
            }
            // needs-you goes where alt+u goes.
            "needs-you" => self.needs_you(&crate::actions::NeedsYou, window, cx),
            // snooze presses the snooze key on the active tab; snooze=N:30,
            // N:60, N:open or N:off snoozes the tab at place N for that long,
            // until it is opened, or not at all.
            "snooze" if arg.is_empty() => self.snooze_tab(&crate::actions::SnoozeTab, window, cx),
            "snooze" => {
                let (place, how) = arg.split_once(':').unwrap_or((arg, "30"));
                let id = place
                    .parse::<usize>()
                    .ok()
                    .and_then(|i| self.kennel.tabs.get(i))
                    .map(|t| t.id);
                let now = std::time::SystemTime::now();
                let until = match how {
                    "open" => Some(crate::attention::Until::Opened),
                    "off" => None,
                    minutes => {
                        let minutes = minutes.parse::<u64>().unwrap_or(30);
                        let at = now + std::time::Duration::from_secs(minutes * 60);
                        Some(crate::attention::Until::At(at))
                    }
                };
                if let Some(id) = id {
                    self.set_snooze(id, until, cx);
                }
            }
            // remind=MIN reminds of a tab once it has waited MIN minutes;
            // remind=0 does it at once, for a screenshot of the notification.
            // Settings offers only 10, 20 and 30, and reads a saved 0 as 20.
            "remind" => {
                self.prefs.remind_after_min = arg.parse().ok();
                self.sync_nudges(cx);
            }
            // copied clicks the pane header's path, and holds the "copied"
            // it says then until a screenshot catches it.
            "copied" => {
                if let Some(id) = active {
                    self.copy_path(id, cx);
                    self.fx.copied = Some((id, Task::ready(())));
                }
            }
            // new-output fills the active shell's scrollback, scrolls back
            // a page and prints more under it, as a busy agent would.
            "new-output" => {
                if let Some(view) = self.kennel.tab().and_then(|t| t.view()).cloned() {
                    view.read(cx).write(b"seq 1 300\r".to_vec());
                    cx.spawn_in(window, async move |_, cx| {
                        let later = std::time::Duration::from_millis(800);
                        cx.background_executor().timer(later).await;
                        view.update(cx, |view, cx| view.scroll(20, cx));
                        cx.background_executor().timer(later).await;
                        view.update(cx, |view, _| view.write(b"seq 1 40\r".to_vec()));
                    })
                    .detach();
                }
            }
            // type=TEXT types TEXT and enter into the active tab
            // (underscores for spaces); scroll=N scrolls its view N lines
            // back, as the wheel would.
            "type" => {
                if let Some(view) = self.kennel.tab().and_then(|t| t.view()).cloned() {
                    let line = format!("{}\r", arg.replace('_', " "));
                    view.read(cx).write(line.into_bytes());
                }
            }
            "scroll" => {
                if let (Some(view), Ok(lines)) = (
                    self.kennel.tab().and_then(|t| t.view()).cloned(),
                    arg.parse::<i32>(),
                ) {
                    view.update(cx, |view, cx| view.scroll(lines, cx));
                }
            }
            // find-miss presses enter in the open find bar, which shakes
            // when nothing matches.
            "find-miss" => {
                if let Some(view) = self.kennel.tab().and_then(|t| t.view()).cloned() {
                    view.update(cx, |view, cx| view.step_or_shake(true, window, cx));
                }
            }
            // drag-over-folder=N holds the active tab over folder N's
            // header, as a drag would, which a headless compositor can't.
            "drag-over-folder" => {
                let header = arg.parse::<usize>().ok().and_then(|f| {
                    self.rows()
                        .into_iter()
                        .find(|p| p.row == super::sidebar::Row::Folder(f))
                });
                if let (Some(id), Some(header)) = (active, header) {
                    HOLD_DRAG.store(true, std::sync::atomic::Ordering::Relaxed);
                    let grab = px(self.row_height() / 2.);
                    let mut drag = super::sidebar::RowDrag::tab(id, vec![id], grab);
                    drag.y = Some(header.top + px(super::sidebar::FOLDER_ROW / 2.));
                    self.sidebar.drag = Some(drag);
                    self.spring_load(cx);
                }
            }
            // select=N and select-range=N click the tab at place N with ctrl
            // (cmd on a Mac) and with shift held; select-clear is esc on
            // the list, select-menu a right click on the first selected
            // row, and select-close and select-sleep their keys.
            "select" | "select-range" => {
                let how = match name {
                    "select" => super::selection::Click::Toggle,
                    _ => super::selection::Click::Range,
                };
                let at = arg.parse::<usize>().ok();
                if let Some(id) = at.and_then(|i| self.kennel.tabs.get(i)).map(|t| t.id) {
                    self.select_row(id, how, window, cx);
                }
            }
            // new-menu is a right click on the sidebar's + button.
            "new-menu" => {
                let at = point(px(self.sidebar.width - 72.), px(48.));
                let menu = Menu::new_things(at);
                self.open_overlay(Overlay::Menu(menu), window, cx);
            }
            "select-clear" => {
                self.clear_selection(cx);
                self.focus_active(window, cx);
            }
            "select-menu" => {
                let ids = self.selected_tabs();
                if !ids.is_empty() {
                    let menu = Menu::tabs(ids, point(px(180.), px(120.)));
                    self.open_overlay(Overlay::Menu(menu), window, cx);
                }
            }
            "select-close" => self.close_tab(&crate::actions::CloseTab, window, cx),
            "select-sleep" => self.sleep_tab(&crate::actions::SleepTab, window, cx),
            // drag-selected=N holds the selection over folder N's header,
            // grabbed by its first row, as drag-over-folder does one tab.
            "drag-selected" => {
                let header = arg.parse::<usize>().ok().and_then(|f| {
                    self.rows()
                        .into_iter()
                        .find(|p| p.row == super::sidebar::Row::Folder(f))
                });
                let tabs = self.selected_tabs();
                if let (Some(&id), Some(header)) = (tabs.first(), header) {
                    HOLD_DRAG.store(true, std::sync::atomic::Ordering::Relaxed);
                    let grab = px(self.row_height() / 2.);
                    let mut drag = super::sidebar::RowDrag::tab(id, tabs, grab);
                    drag.y = Some(header.top + px(super::sidebar::FOLDER_ROW / 2.));
                    self.sidebar.drag = Some(drag);
                    self.spring_load(cx);
                }
            }
            // drag-to=f0:4:20 holds folder 0 (t2: the tab at place 2) with
            // its middle over row 4 of the list, 20% of the way down it.
            "drag-to" => {
                let mut parts = arg.split(':');
                let what = parts.next().unwrap_or("");
                let mut num = || parts.next().and_then(|p| p.parse::<usize>().ok());
                let (row, part) = (num(), num().unwrap_or(50));
                let index = what.get(1..).and_then(|i| i.parse::<usize>().ok());
                let under = row.and_then(|r| self.rows().into_iter().nth(r));
                let drag = match (what.chars().next(), index) {
                    (Some('f'), Some(f)) => self.kennel.folders.get(f).map(|folder| {
                        let grab = px(super::sidebar::FOLDER_ROW / 2.);
                        super::sidebar::RowDrag::folder(folder.id.clone(), grab)
                    }),
                    (Some('t'), Some(t)) => self.kennel.tabs.get(t).map(|tab| {
                        super::sidebar::RowDrag::tab(
                            tab.id,
                            vec![tab.id],
                            px(self.row_height() / 2.),
                        )
                    }),
                    _ => None,
                };
                if let (Some(mut drag), Some(under)) = (drag, under) {
                    HOLD_DRAG.store(true, std::sync::atomic::Ordering::Relaxed);
                    drag.y = Some(under.top + under.height * (part as f32 / 100.));
                    self.sidebar.drag = Some(drag);
                }
            }
            // nest=1:0 puts folder 1 inside folder 0.
            "nest" => {
                let mut parts = arg.split(':').filter_map(|p| p.parse::<usize>().ok());
                let ids = (parts.next(), parts.next());
                if let (Some(child), Some(parent)) = ids
                    && let (Some(child), Some(parent)) = (
                        self.kennel.folders.get(child),
                        self.kennel.folders.get(parent),
                    )
                {
                    let (child, parent) = (child.id.clone(), parent.id.clone());
                    self.kennel.place_folder(&child, &FolderAt::Into(parent));
                }
            }
            // drag-cancel ends that drag the way esc does; drag-drop lets
            // go of it where it is held.
            "drag-cancel" => {
                HOLD_DRAG.store(false, std::sync::atomic::Ordering::Relaxed);
                self.panes.held = None;
                self.sidebar.cancel_drag(window, cx);
            }
            "drag-drop" => {
                HOLD_DRAG.store(false, std::sync::atomic::Ordering::Relaxed);
                if self.panes.held.as_ref().is_some_and(|h| h.aim().is_some()) {
                    self.let_go(window, cx);
                } else {
                    self.drop_row(window, cx);
                }
            }
            // drag-tab=N picks up the tab at place N of the list out of the
            // sidebar, or drag-tab=selected the selection, and drag-pane=N
            // the pane at place N by its header; over=X:Y then holds it at
            // X% across and Y% down the pane area, or over=list over the
            // sidebar's list, and drag-drop lets go there. KENNEL_SLOW=10
            // catches the preview's cards halfway between two overs.
            "drag-tab" => {
                let tabs = match arg {
                    "selected" => self.selected_tabs(),
                    _ => (arg.parse::<usize>().ok())
                        .and_then(|i| self.kennel.tabs.get(i))
                        .map(|t| vec![t.id])
                        .unwrap_or_default(),
                };
                if let Some(&id) = tabs.first() {
                    HOLD_DRAG.store(true, std::sync::atomic::Ordering::Relaxed);
                    let grab = px(self.row_height() / 2.);
                    let mut drag = super::sidebar::RowDrag::tab(id, tabs.clone(), grab);
                    drag.out = true;
                    self.sidebar.drag = Some(drag);
                    self.demo_hold(tabs, false, window, cx);
                }
            }
            "drag-pane" => {
                let place = arg.parse::<usize>().ok();
                let shown = self.kennel.shown();
                let index = place.and_then(|p| shown?.shown.get(p).copied());
                if let Some(tab) = index.and_then(|i| self.kennel.tabs.get(i)) {
                    HOLD_DRAG.store(true, std::sync::atomic::Ordering::Relaxed);
                    self.demo_hold(vec![tab.id], true, window, cx);
                }
            }
            "over" => {
                let at = match arg {
                    "list" => self.sidebar.list.get().map(|b| b.center()),
                    _ => {
                        let (x, y) = arg.split_once(':').unwrap_or((arg, "50"));
                        let share = |s: &str| s.parse::<f32>().unwrap_or(50.) / 100.;
                        self.panes.area.get().map(|b| {
                            b.origin + point(b.size.width * share(x), b.size.height * share(y))
                        })
                    }
                };
                let held = self.panes.held.as_ref().map(|h| (h.tabs.clone(), h.pane));
                if let (Some(at), Some((tabs, pane))) = (at, held) {
                    self.held_moved(tabs, pane, at, Bounds::default(), window, cx);
                }
            }
            // drop-over draws the pane as if files were dragged over it,
            // which a headless compositor can't do for real.
            "drop-over" => DROP_OVER.store(true, std::sync::atomic::Ordering::Relaxed),
            // pointer=X:Y moves the pointer to that point of the window, in
            // design px, as a mouse would: hover states for screenshots,
            // such as an unfocused pane's header buttons. After a wait, once
            // the window is drawn.
            "pointer" => {
                if let Some((x, y)) = arg.split_once(':')
                    && let (Ok(x), Ok(y)) = (x.parse::<f32>(), y.parse::<f32>())
                {
                    let event = MouseMoveEvent {
                        position: point(px(x), px(y)),
                        pressed_button: None,
                        modifiers: Modifiers::default(),
                    };
                    // Outside this update, which the move's handlers need.
                    window.defer(cx, move |window, cx| {
                        window.dispatch_event(PlatformInput::MouseMove(event), cx);
                    });
                }
            }
            // Split view (panes.rs). split=right or split=down brings the
            // next tab off screen in beside the focused pane, as picking it
            // after split-pane would; split-key opens that switcher.
            "split" => {
                let side = match arg {
                    "down" => kennel::spaces::Side::Down,
                    "left" => kennel::spaces::Side::Left,
                    "up" => kennel::spaces::Side::Up,
                    _ => kennel::spaces::Side::Right,
                };
                let space = self.kennel.space;
                let next = (0..self.kennel.tabs.len())
                    .find(|&i| self.kennel.space_of(i) == space && !self.kennel.on_screen(i));
                if let Some(index) = next {
                    self.split_with(side, index, window, cx);
                }
            }
            "split-key" => self.split_pane(&crate::actions::SplitPane, window, cx),
            // layout=two, three, grid or big-left shows the first tabs of
            // the workspace that way, the first with the keys.
            "layout" => self.demo_layout(arg, window, cx),
            // pane-focus=N gives the keys to the pane at place N.
            "pane-focus" => {
                if let Ok(place) = arg.parse() {
                    let before = self.kennel.tab().and_then(|t| t.view().cloned());
                    if self.kennel.focus_place(place) {
                        if let Some(view) = before {
                            view.read(cx).report_focus(false);
                        }
                        self.focus_active(window, cx);
                    }
                }
            }
            "zoom-pane" => self.toggle_zoom(cx),
            // Workspaces (workspaces.rs). new-workspace=NAME makes one
            // (underscores for spaces) and moves the tab you are on there,
            // workspace=NAME brings one on screen with its slide, by name
            // or by its number from 1, and workspaces opens the switcher.
            "new-workspace" => {
                let name = arg.replace('_', " ");
                let tabs: Vec<u64> = self.kennel.tab().map(|t| t.id).into_iter().collect();
                self.make_workspace(&name, &tabs, None, window, cx);
            }
            "workspace" => {
                let name = arg.replace('_', " ");
                let by_number = arg.parse::<usize>().ok().and_then(|n| n.checked_sub(1));
                let space = (self.kennel.spaces.iter().position(|s| s.name == name)).or(by_number);
                if let Some(space) = space {
                    self.go_to_space(space, window, cx);
                }
            }
            "workspaces" => self.open_workspaces(window, cx),
            // space-account opens the account list for the workspace on
            // screen; space-account-pick=NAME picks the account of that name
            // from it (default for kennel's own), asking first as a click
            // would; space-account-env opens "Another account…".
            "space-account" => self.open_space_accounts(self.kennel.space, window, cx),
            "space-account-pick" => {
                self.open_space_accounts(self.kennel.space, window, cx);
                if let Some(Overlay::Accounts(mut list)) = self.overlay.take() {
                    let name = arg.replace('_', " ");
                    if let Some(i) = list.rows.iter().position(|(_, n)| *n == name) {
                        list.selected = i;
                        self.submit_accounts(list, window, cx);
                    } else {
                        self.overlay = Some(Overlay::Accounts(list));
                    }
                }
            }
            // space-account-step=N moves the list's highlight N rows, as
            // the arrows do.
            "space-account-step" => {
                if let Some(Overlay::Accounts(list)) = &mut self.overlay {
                    list.step(arg.parse().unwrap_or(1));
                }
            }
            "space-account-env" => self.open_space_env(self.kennel.space, window, cx),
            // Accounts by name (ui/account_setting.rs, ui/account_menu.rs).
            // accounts opens Settings › Accounts; account-add=NAME adds a
            // Claude account by that name without opening its tab, and
            // account-add-form=NAME shows the form with the name typed;
            // account-default=NAME runs new tabs on it, asking first as a
            // click would; account-pick=NAME puts the active tab on it alone;
            // account-menu opens the active tab's account menu, as its badge
            // and switch-account do; accounts-found shows the first run's
            // card as if kennel had never run. account-rename=NAME opens the
            // form to rename it, and account-submit presses enter in the
            // form, so account-add-form=! with it shows the form's error.
            "accounts" => {
                self.open_settings_at(super::settings::Section::Accounts, window, cx);
            }
            "account-add" => {
                let name = arg.replace('_', " ");
                match self.add_account_named(&name, true, false, false, window, cx) {
                    Ok(said) => {
                        self.save_prefs();
                        if let Some(said) = said {
                            self.done(said, cx);
                        }
                    }
                    Err(e) => self.toast(e, true, cx),
                }
            }
            "account-add-form" => {
                self.open_settings_at(super::settings::Section::Accounts, window, cx);
                self.open_account_form(None, arg.replace('_', " "), window, cx);
            }
            "account-rename" => {
                let name = arg.replace('_', " ");
                let row = (self.kennel.account_rows().into_iter()).find(|r| r.name == name);
                if let Some(row) = row {
                    self.open_settings_at(super::settings::Section::Accounts, window, cx);
                    self.open_account_form(Some(row), name, window, cx);
                }
            }
            "account-submit" => self.submit_account_form(window, cx),
            "account-default" => {
                let name = arg.replace('_', " ");
                let row = (self.kennel.account_rows().into_iter()).find(|r| r.name == name);
                if let Some(row) = row {
                    self.use_for_new_tabs(row, window, cx);
                }
            }
            "account-pick" => {
                let name = arg.replace('_', " ");
                let picked = self.kennel.tab().and_then(|t| {
                    let other = self
                        .kennel
                        .others_for(t)
                        .into_iter()
                        .find(|o| o.name == name)?;
                    Some((t.id, other.dir))
                });
                if let Some((id, dir)) = picked {
                    self.run_on(id, dir, cx);
                }
            }
            "account-menu" => {
                if let Some(id) = self.kennel.tab().map(|t| t.id) {
                    self.open_account_menu(id, point(px(420.), px(64.)), window, cx);
                }
            }
            "accounts-found" => {
                self.prefs.last_run = None;
                self.prefs
                    .onboarding
                    .seen
                    .retain(|s| s != super::account_setting::FOUND_TIP);
                self.find_accounts(cx);
            }
            // folder-account=0 opens the first folder's account list.
            "folder-account" => {
                if let Some(id) = arg
                    .parse::<usize>()
                    .ok()
                    .and_then(|i| self.kennel.folders.get(i))
                    .map(|f| f.id.clone())
                {
                    self.open_accounts(super::forms::EnvFor::Folder(id), window, cx);
                }
            }
            // pane-line=N:SHARE moves the Nth divider to SHARE of the pane
            // area, as dragging it would.
            "pane-line" => {
                let (n, at) = arg.split_once(':').unwrap_or((arg, "0.5"));
                let lines = kennel::spaces::lines(self.kennel.columns());
                if let (Some(&line), Ok(at)) =
                    (n.parse().ok().and_then(|n: usize| lines.get(n)), at.parse())
                {
                    self.kennel.drag_line(line, at, 0.1);
                    self.save(cx);
                }
            }
            // background draws the window as if another app were in front:
            // the sidebar's open row bar, picked edges and header go quiet,
            // and the focus ring and a field's lit edge hide.
            "background" => BACKGROUND.store(true, std::sync::atomic::Ordering::Relaxed),
            // front draws the window as the one with the keys while
            // another app is in front, so a screenshot taken in the
            // background shows the focus ring as the keys would.
            "front" => FRONT.store(true, std::sync::atomic::Ordering::Relaxed),
            // caption-end draws window buttons at the settings header's end.
            "caption-end" => CAPTION_END.store(true, std::sync::atomic::Ordering::Relaxed),
            // Closes the open overlay the way esc does.
            "dismiss" => self.close_overlay(window, cx),
            // Answers the open confirm dialog, as y and n do.
            "answer" => {
                if let Some(Overlay::Confirm(dialog)) = self.overlay.take() {
                    self.answer(dialog, arg == "y", window, cx);
                }
            }
            // Opens the picker's selected row, as enter does.
            "pick" => {
                if let Some(Overlay::Picker(picker)) = self.overlay.take() {
                    self.submit_picker(picker, window, cx);
                }
            }
            "usage" => self.open_usage(window, cx),
            // The popover's "Last 7 Days", clicked.
            "usage-history" => self.show_usage_history(window, cx),
            // limits=42:91 is a status line saying the open tab's account
            // used 42% of its 5-hour window and 91% of its week, and
            // limits=42:91:Max has Claude Code's cache name its plan too;
            // codex-limits=12:53:plus is codex answering the same for the
            // codex account of the open tab's place, and
            // codex-limits=12:53:plus:old the same from 2 hours ago;
            // share=N:12:3 gives the tab at place N those shares;
            // brake=N:20 sets its brake, brake=N:20:weekly one on the week,
            // and braked=N trips it.
            "limits" => self.demo_limits(arg, cx),
            "codex-limits" => self.demo_codex_limits(arg, cx),
            "share" | "brake" | "braked" => self.demo_brake(name, arg, cx),
            // keys=TEXT types TEXT into the open tab key by key, as a person
            // would, which counts as taking the tab over; no enter.
            "keys" => {
                if let Some(view) = self.kennel.tab().and_then(|t| t.view()).cloned() {
                    for c in arg.chars() {
                        let keystroke = Keystroke {
                            modifiers: Modifiers::default(),
                            key: c.to_string(),
                            key_char: Some(c.to_string()),
                        };
                        view.update(cx, |view, cx| view.type_key(&keystroke, cx));
                    }
                }
            }
            // help-filter=alt_z types into the key sheet's filter
            // (underscores for spaces); help-down moves its arrow keys.
            "help-filter" => {
                let filter = self.help_filter.clone();
                filter.update(cx, |f, cx| f.set_value(arg.replace('_', " "), window, cx));
            }
            "help-down" => self.down(&crate::actions::Down, window, cx),
            // menu-letter=c moves the open menu's highlight the way typing
            // c does.
            "menu-letter" => {
                if let (Some(Overlay::Menu(menu)), Some(letter)) =
                    (&mut self.overlay, arg.chars().next())
                {
                    menu.jump(letter, &self.kennel, &self.branches);
                }
            }
            // copy-toast clicks the newest toast's "copy", as on an error.
            "copy-toast" => self.copy_newest_toast(cx),
            // bad-folder=~/nope opens the new tab dialog, types a folder
            // that isn't there and presses enter.
            "bad-folder" => {
                if !matches!(self.overlay, Some(Overlay::NewTab(_))) {
                    self.open_new_tab(window, cx);
                }
                if let Some(Overlay::NewTab(dialog)) = self.overlay.take() {
                    dialog.set_text(arg.to_string(), window, cx);
                    self.submit_new_tab(dialog, window, cx);
                }
            }
            // scanning holds the picker in its first scan: no session list
            // yet, and one counted as under way so none starts.
            "scanning" => {
                self.sessions = None;
                self.scanning = true;
            }
            // done=TEXT and slept=TEXT toast like a finished action and a
            // sleep (with its "wake them"); dismiss sends the newest away.
            "done" => self.done(arg.replace('_', " "), cx),
            "slept" => {
                let ids = self.kennel.tabs.iter().map(|t| t.id).take(2).collect();
                let act = Some(super::toasts::Act::Wake(ids));
                self.notice(super::toasts::Note::Slept, arg.replace('_', " "), act, cx);
            }
            "closed" => {
                if let Some(id) = active {
                    self.close(id, window, cx);
                }
            }
            // toast-busy=TEXT shows work under way, its spinner in the
            // icon's place; toast-warn=TEXT a warning, as a runaway tab's.
            "toast-busy" => {
                self.busy(arg.replace('_', " "), cx);
            }
            "toast-warn" => {
                let text = arg.replace('_', " ");
                self.notice(super::toasts::Note::Warn, text, None, cx);
            }
            "dismiss-toast" => self.dismiss_newest_toast(cx),
            // toast-stack piles three toasts up, the newest in front;
            // toast-fan fans the stack out as the pointer over it does, and
            // toast-swipe=PX holds the newest PX along a swipe (below 0
            // toward the window's edge).
            "toast-stack" => {
                self.done("Saved your tabs again".into(), cx);
                let ids = self.kennel.tabs.iter().map(|t| t.id).take(2).collect();
                let act = Some(super::toasts::Act::Wake(ids));
                let slept = "Slept 2 idle tabs. Freed 1.6 GB.".to_string();
                self.notice(super::toasts::Note::Slept, slept, act, cx);
                self.toast("Copied ~/code/kennel/src/edits.rs".into(), false, cx);
            }
            "toast-fan" => self.fan_toasts(cx),
            // toast-hover: the pointer on the newest toast, its close
            // badge showing.
            "toast-hover" => self.hover_newest_toast(cx),
            "toast-swipe" => self.swipe_newest_toast(arg.parse().unwrap_or(-48.), cx),
            // As if the window went to the background: toasts stay.
            "away" => self.hold_toasts(true, cx),
            // menu-step=N moves the open menu's highlight N lines; menu-enter
            // acts on it, as enter does; esc, left and right are those keys.
            "menu-step" => {
                let steps: isize = arg.parse().unwrap_or(1);
                if let Some(Overlay::Menu(menu)) = &mut self.overlay {
                    for _ in 0..steps.unsigned_abs() {
                        menu.step(steps.signum(), &self.kennel, &self.branches);
                    }
                }
            }
            "menu-enter" => {
                if let Some(Overlay::Menu(menu)) = self.overlay.take() {
                    self.activate_menu(menu, window, cx);
                }
            }
            "esc" => self.cancel(&crate::actions::Cancel, window, cx),
            "left" => self.prev(&crate::actions::Prev, window, cx),
            "right" => self.next(&crate::actions::Next, window, cx),
            "tab" => self.complete(&crate::actions::Complete, window, cx),
            "down" => self.down(&crate::actions::Down, window, cx),
            // settings-at=agents opens the sheet at a section;
            // settings-filter=dark_mode types into its filter.
            "settings-at" => {
                let section = super::settings::Section::named(arg);
                self.open_settings_at(section, window, cx);
            }
            // settings-scroll=300 scrolls the page down that far, as the
            // wheel would.
            "settings-scroll" => {
                if let (Some(Overlay::Settings(page)), Ok(by)) = (&self.overlay, arg.parse::<f32>())
                {
                    let at = page.scroll.offset();
                    page.scroll.set_offset(point(at.x, at.y - px(by)));
                }
            }
            "settings-filter" => {
                if let Some(Overlay::Settings(page)) = &self.overlay {
                    let filter = page.filter.clone();
                    filter.update(cx, |f, cx| f.set_value(arg.replace('_', " "), window, cx));
                }
            }
            // gallery=tab puts the arrow keys on the theme cards; then
            // gallery=right, left, up or down moves them, enter keeps, esc
            // goes back.
            "gallery" => match arg {
                "tab" => self.enter_cards(window, cx),
                "enter" => {
                    self.settings_enter(window, cx);
                }
                "esc" => {
                    self.settings_escape(window, cx);
                }
                key => self.gallery_key(key, window, cx),
            },
            // key-list puts the arrow keys on the list of keys (once the
            // sheet has been drawn, so after a wait); key-list=down, up,
            // enter or backspace are those keys there. key-press=ctrl-shift-t
            // is a key pressed, as GPUI writes it, which an action waiting
            // for its new key takes.
            "key-list" => match arg {
                "" => {
                    if let Some(Overlay::Settings(page)) = &mut self.overlay {
                        page.cursor = None;
                        page.keys.enter();
                        let gallery = page.gallery.clone();
                        window.focus(&gallery, cx);
                    }
                    self.reveal_key_cursor();
                }
                "enter" => {
                    self.settings_enter(window, cx);
                }
                key => {
                    self.key_list_key(key, cx);
                }
            },
            // agent-list opens the list under Agents' add button.
            "agent-list" => self.open_agent_list(cx),
            // programs-list opens "New tabs run"'s list, which is drawn once
            // there is an agent of your own (presets=gemini); font-list=down,
            // up, enter or esc work on it too.
            "programs-list" => self.open_programs_list(cx),
            // font-list opens the terminal font's list in settings, on the
            // font in use, as a press on its button does; font-list=down,
            // up, enter or esc are those keys on it.
            "font-list" => match arg {
                "" => {
                    let now = self.font_in_use();
                    self.open_popup(now, cx);
                }
                "down" => {
                    self.popup_step(1, cx);
                }
                "up" => {
                    self.popup_step(-1, cx);
                }
                "enter" => {
                    self.settings_enter(window, cx);
                }
                "esc" => {
                    self.settings_escape(window, cx);
                }
                _ => {}
            },
            "key-press" => {
                if let Ok(keystroke) = Keystroke::parse(arg) {
                    self.key_pressed(&keystroke, cx);
                }
            }
            // press=tab, press=shift-tab*3 or press=ctrl-f6 sends the key to
            // the window as typing would, after this step, so the focus ring
            // shows as it does for the keyboard (keyboard.rs).
            "press" => {
                let (key, times) = arg.split_once('*').unwrap_or((arg, "1"));
                let times: usize = times.parse().unwrap_or(1);
                if let Ok(keystroke) = Keystroke::parse(key) {
                    window.defer(cx, move |window, cx| {
                        for _ in 0..times {
                            window.dispatch_keystroke(keystroke.clone(), cx);
                        }
                    });
                }
            }
            // flip=notify flips a settings switch, as a click would.
            "flip" => {
                let name = super::settings::SWITCHES.into_iter().find(|n| *n == arg);
                if let Some(name) = name {
                    self.flip(name, window, cx);
                }
            }
            // task=fix_the_tests types into the new tab dialog's task field.
            "task" => {
                if let Some(Overlay::NewTab(dialog)) = &self.overlay {
                    let task = dialog.task.clone();
                    task.update(cx, |t, cx| t.set_value(arg.replace('_', " "), window, cx));
                }
            }
            // composer opens the active tab's composer, as alt+a does;
            // compose=TEXT types into it, | for a new line; compose-enter
            // queues or sends it, as enter does.
            "composer" => self.queue_message(&crate::actions::QueueMessage, window, cx),
            "compose" => {
                if let Some(composer) = &self.prompts.composer {
                    let input = composer.input.clone();
                    let text = arg.replace('_', " ").replace('|', "\n");
                    input.update(cx, |i, cx| i.set_value(text, window, cx));
                }
            }
            "compose-enter" => self.submit_composer(window, cx),
            // turn=N has the tab at place N work and then finish a turn, as
            // its agent's reports would; working=N only starts one.
            "turn" | "working" => {
                if let Some(id) = arg
                    .parse::<usize>()
                    .ok()
                    .and_then(|i| self.kennel.tabs.get(i))
                    .map(|t| t.id)
                {
                    let steps: &[Activity] = match name {
                        "turn" => &[Activity::Working, Activity::Idle],
                        _ => &[Activity::Working],
                    };
                    for &activity in steps {
                        let before = self.kennel.by_id(id).map_or(activity, |t| t.activity);
                        self.kennel.set_activity(id, activity);
                        self.prompts_heard(id, (before, None), (activity, None), cx);
                        self.resume_heard(id, before, activity, cx);
                    }
                }
            }
            // stall=N:MIN stops the tab at place N on the usage limit,
            // resetting MIN minutes from now; arm=N arms it. Its turn ends
            // there, as a real stop is only read off an idle tab.
            "stall" => {
                let (index, minutes) = arg.split_once(':').unwrap_or((arg, "40"));
                let id = index
                    .parse::<usize>()
                    .ok()
                    .and_then(|i| self.kennel.tabs.get(i))
                    .map(|t| t.id);
                if let (Some(id), Ok(minutes)) = (id, minutes.parse::<i64>()) {
                    let at = crate::usage::now() + minutes * 60;
                    self.kennel.set_activity(id, Activity::Idle);
                    self.resume.stalls.stalled(id, at, self.prefs.auto_continue);
                    self.schedule_resume(cx);
                }
            }
            "arm" => {
                if let Some(id) = arg
                    .parse::<usize>()
                    .ok()
                    .and_then(|i| self.kennel.tabs.get(i))
                    .map(|t| t.id)
                {
                    self.arm_continue(id, true, cx);
                }
            }
            // read-stall=N reads the screen of the tab at place N for a
            // limit message now, as the end of a turn does.
            "read-stall" => {
                if let Some(id) = arg
                    .parse::<usize>()
                    .ok()
                    .and_then(|i| self.kennel.tabs.get(i))
                    .map(|t| t.id)
                {
                    self.read_stall(id, cx);
                }
            }
            // since=N:MIN says the tab at place N has been in its state for
            // MIN minutes, for the rows' waiting and working timers.
            "since" => {
                let (place, minutes) = arg.split_once(':').unwrap_or((arg, "0"));
                let back = std::time::Duration::from_secs(60 * minutes.parse().unwrap_or(0));
                let at = std::time::Instant::now().checked_sub(back);
                if let (Some(tab), Some(at)) = (
                    place
                        .parse::<usize>()
                        .ok()
                        .and_then(|i| self.kennel.tabs.get_mut(i)),
                    at,
                ) {
                    tab.changed = at;
                }
            }
            // inbox opens it as alt+i does; inbox-read marks everything read
            // (r), inbox-go goes to the selected event's tab (enter).
            // mini shows or hides the mini window, as its key does.
            "mini" => {
                let this = cx.entity();
                cx.defer(move |cx| Workspace::toggle_mini(&this, cx));
            }
            "inbox" => self.open_inbox(window, cx),
            "inbox-read" => self.mark_all_read(&crate::actions::MarkAllRead, window, cx),
            "inbox-go" => {
                if let Some(Overlay::Inbox(inbox)) = self.overlay.take() {
                    self.submit_inbox(inbox, window, cx);
                }
            }
            // keep-copy=WHY takes a copy of the active tab's folder for undo,
            // as starting (started), working (working) or a few minutes in
            // (still) would. timeline opens the active tab's timeline;
            // timeline-down picks the next copy, timeline-pick=PATH ticks a
            // file, timeline-remove ticks "also remove", timeline-enter is
            // enter (the preview, then the restore), timeline-turn presses
            // "Undo this turn…" on a copy that ended one, and
            // timeline-state=STATE holds it reading, planning, restoring,
            // failed or unreadable for a screenshot (Workspace::demo_timeline).
            "keep-copy" => {
                let why = match arg {
                    "started" => kennel::snapshots::Why::Started,
                    "still" => kennel::snapshots::Why::StillWorking,
                    _ => kennel::snapshots::Why::Working,
                };
                if let Some(id) = active {
                    self.keep_copy(id, why);
                }
            }
            "timeline" => {
                if let Some(id) = active {
                    self.open_timeline(id, window, cx);
                }
            }
            "timeline-down" => self.down(&crate::actions::Down, window, cx),
            "timeline-pick" | "timeline-remove" | "timeline-turn" | "timeline-state" => {
                self.demo_timeline(name, arg, cx)
            }
            "timeline-enter" => self.submit(&crate::actions::Submit, window, cx),
            // hold puts the active tab, asleep, in the pane that waits for
            // undo's first copy; hold=long as if it had waited long enough
            // to offer "Start now". hold-start presses that button. No copy
            // is taken, and what then runs is your shell, standing in for
            // the agent, never the tab's own program.
            "hold" => {
                let since = match arg {
                    "long" => std::time::Instant::now().checked_sub(super::pane::HOLD_SAYS),
                    _ => Some(std::time::Instant::now()),
                };
                let tab = active.and_then(|id| self.kennel.by_id_mut(id));
                if let (Some(tab), Some(since)) = (tab, since)
                    && !tab.awake()
                {
                    let shell = kennel::launch::start(Provider::Shell, &tab.spec.cwd).0;
                    tab.status = Status::Holding {
                        launch: Box::new(shell),
                        since,
                        _ticket: crate::undo::Ticket::detached(),
                    };
                }
                self.focus_active(window, cx);
            }
            "hold-start" => {
                if let Some(id) = active {
                    self.start_now(id, cx);
                }
            }
            // away-for=MIN: as if the window went to the back MIN minutes
            // ago and just came back, which shows the "while you were away"
            // summary. nap=N puts the tab at place N to sleep as the idle
            // timer would.
            "away-for" => {
                let back = std::time::Duration::from_secs(60 * arg.parse().unwrap_or(0));
                if let Some(since) = std::time::Instant::now().checked_sub(back) {
                    self.attention.left_at(since);
                }
                self.focus_changed(true, cx);
            }
            "nap" => {
                let id = arg
                    .parse::<usize>()
                    .ok()
                    .and_then(|i| self.kennel.tabs.get(i))
                    .map(|t| t.id);
                if let Some(id) = id {
                    self.keep_screen(id, cx);
                }
                if let Some(tab) = id.and_then(|id| self.kennel.by_id_mut(id)) {
                    tab.stop();
                    let idle = std::time::Duration::from_secs(3600);
                    // What the idle timer says, as its pane's bar shows it.
                    tab.slept = Some(crate::app::Slept {
                        after: idle,
                        freed: Some(810 << 20),
                        tight: false,
                    });
                    let id = tab.id;
                    self.attend(id, crate::attention::What::Slept(idle), cx);
                }
            }
            // attend=N:KIND notes an inbox event for the tab at place N, as
            // its program would: finished, waiting, failed or exited.
            "attend" => {
                use crate::attention::What;
                let (place, kind) = arg.split_once(':').unwrap_or((arg, "finished"));
                let what = match kind {
                    "waiting" => What::Waiting,
                    "failed" => What::Failed,
                    "exited" => What::Exited(1),
                    _ => What::Finished,
                };
                let tab = place.parse::<usize>().ok();
                if let Some(id) = tab.and_then(|i| self.kennel.tabs.get(i)).map(|t| t.id) {
                    self.attend_as(id, what, window.is_window_active(), cx);
                }
            }
            // pin=N and unpin=N pin the tab at place N or put it back, as the
            // tab menu does.
            "pin" | "unpin" => {
                if let Some(id) = arg
                    .parse::<usize>()
                    .ok()
                    .and_then(|i| self.kennel.tabs.get(i))
                    .map(|t| t.id)
                {
                    match name {
                        "pin" => self.kennel.pin(id, None),
                        _ => self.kennel.unpin(id),
                    };
                }
            }
            // note=N:TEXT sets the note of the tab at place N, underscores
            // for spaces; note-edit opens the active tab's note field.
            "note" => {
                if let Some((at, text)) = arg.split_once(':')
                    && let Some(id) = at
                        .parse::<usize>()
                        .ok()
                        .and_then(|i| self.kennel.tabs.get(i))
                        .map(|t| t.id)
                {
                    self.kennel.set_note(id, &text.replace('_', " "));
                }
            }
            "note-edit" => {
                if let Some(id) = active {
                    self.start_note(id, window, cx);
                }
            }
            // sleep=N puts the tab at place N to sleep, as alt+z does on it.
            "sleep" => {
                if let Some(id) = arg
                    .parse::<usize>()
                    .ok()
                    .and_then(|i| self.kennel.tabs.get(i))
                    .map(|t| t.id)
                {
                    self.sleep(id, window, cx);
                }
            }
            // point=src/lib.rs:42 rests the pointer on that text in the tab
            // and shows its card; click=TEXT clicks it. Underscores are
            // spaces, and a ctrl+ in front holds ctrl. look opens the quick look on the newest image, and
            // look-step=1 or -1 steps it.
            "point" | "click" => {
                if let Some(view) = self.kennel.tab().and_then(|t| t.view()).cloned() {
                    let text = arg.replace('_', " ");
                    view.update(cx, |view, cx| match name {
                        "point" => view.demo_point(&text, cx),
                        _ => view.demo_click(&text, cx),
                    });
                }
            }
            "look" => self.look_at_images(&super::quicklook::LookAtImages, window, cx),
            "look-step" => {
                let action: Box<dyn Action> = if arg.starts_with('-') {
                    Box::new(super::quicklook::PrevImage)
                } else {
                    Box::new(super::quicklook::NextImage)
                };
                window.dispatch_action(action, cx);
            }
            // The session library and the offer at start; see library_demo.
            name if name.starts_with("library") || name.starts_with("pick-up") => {
                self.library_demo(name, arg, window, cx)
            }
            _ => eprintln!("kennel-desktop: unknown demo step {name}"),
        }
    }

    // Picks `tabs` up as a drag would, over neither the list nor the
    // panes until an over step puts it somewhere; the chip shows at the
    // middle of the pane area meanwhile.
    fn demo_hold(
        &mut self,
        tabs: Vec<u64>,
        pane: bool,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        self.panes.held = Some(super::panes::Held {
            tabs,
            pane,
            at: self
                .panes
                .area
                .get()
                .map(|b| b.center())
                .unwrap_or_default(),
            over: None,
            in_list: false,
        });
        window.refresh();
        cx.notify();
    }

    // A claude status line for the open tab's account, with its 5-hour
    // window resetting in 2 h 10 min and its week in 3 days 4 h.
    fn demo_layout(&mut self, arg: &str, window: &mut Window, cx: &mut Context<Workspace>) {
        let space = self.kennel.space;
        let tabs: Vec<usize> = (0..self.kennel.tabs.len())
            .filter(|&i| self.kennel.space_of(i) == space)
            .collect();
        let count = match arg {
            "two" => 2,
            "three" | "big-left" => 3,
            _ => 4,
        };
        if tabs.len() < count {
            return;
        }
        let first = if arg == "big-left" { 2 } else { count };
        self.kennel.side_by_side(&tabs[..first]);
        if arg == "big-left" {
            self.kennel.focus_place(1);
            self.kennel.split_pane(kennel::spaces::Side::Down, tabs[2]);
            self.kennel.focus_place(0);
        }
        self.save(cx);
        self.focus_active(window, cx);
    }

    fn demo_limits(&mut self, arg: &str, cx: &mut Context<Workspace>) {
        let mut words = arg.split(':');
        let mut parts = words.by_ref().take(2).map(|p| p.parse::<f64>().ok());
        let (five, week) = (parts.next().flatten(), parts.next().flatten());
        let plan = words.next().map(String::from);
        let now = crate::usage::now();
        let window = |used: Option<f64>, left: i64| {
            used.map(|used| crate::usage::Window {
                used,
                resets_at: Some(now + left),
            })
        };
        let root = match self.kennel.tab() {
            Some(tab) => self.kennel.tab_roots(tab).claude,
            None => self.kennel.roots(self.kennel.loose_here()).claude,
        };
        let report = crate::usage::Report {
            tab: self.kennel.tab().map_or(0, |t| t.id),
            config: Some(root.to_string_lossy().into_owned()),
            five_hour: window(five, 2 * 3600 + 10 * 60),
            seven_day: window(week, 3 * 86_400 + 4 * 3600),
            ..Default::default()
        };
        if plan.is_some() {
            let cached = crate::usage::Limits {
                limits: Vec::new(),
                as_of: now - 3600,
                plan,
                stale: true,
            };
            self.usage.cached.insert(root.clone(), cached);
        }
        self.keep_usage(report, root, cx);
    }

    fn demo_codex_limits(&mut self, arg: &str, cx: &mut Context<Workspace>) {
        let mut words = arg.split(':');
        let five = words.next().and_then(|p| p.parse::<f64>().ok());
        let week = words.next().and_then(|p| p.parse::<f64>().ok());
        let plan = words.next().map(String::from);
        let old = words.next() == Some("old");
        let now = crate::usage::now();
        let limit = |name: &str, used: Option<f64>, left: i64| {
            used.map(|used| crate::usage::Limit {
                name: name.into(),
                window: crate::usage::Window {
                    used,
                    resets_at: Some(now + left),
                },
            })
        };
        let place = match self.kennel.tab() {
            Some(tab) => kennel::folders::Place::of(&tab.spec),
            None => self.kennel.loose_here(),
        };
        let root = self.kennel.roots(place).codex;
        let limits = crate::usage::Limits {
            limits: [
                limit(super::brake::FIVE, five, 2 * 3600 + 13 * 60),
                limit(super::brake::WEEKLY, week, 3 * 86_400 + 11 * 3600),
            ]
            .into_iter()
            .flatten()
            .collect(),
            as_of: if old { now - 2 * 3600 } else { now },
            plan,
            stale: false,
        };
        self.usage.codex.insert(root, limits);
        cx.notify();
    }

    fn demo_brake(&mut self, name: &str, arg: &str, cx: &mut Context<Workspace>) {
        let mut parts = arg.split(':');
        let tab = parts
            .next()
            .and_then(|i| i.parse::<usize>().ok())
            .and_then(|i| self.kennel.tabs.get(i))
            .map(|t| t.id);
        let Some(id) = tab else {
            return;
        };
        let parts: Vec<&str> = parts.collect();
        let numbers: Vec<f64> = parts.iter().filter_map(|p| p.parse().ok()).collect();
        let window = match parts.contains(&"weekly") {
            true => kennel::state::BrakeWindow::Weekly,
            false => kennel::state::BrakeWindow::FiveHour,
        };
        match name {
            "share" => {
                let shares = super::brake::Shares {
                    five: numbers.first().copied(),
                    week: numbers.get(1).copied(),
                    fresh: true,
                    ..Default::default()
                };
                self.watch.shares.insert(id, shares);
            }
            "brake" => {
                if let Some(tab) = self.kennel.by_id_mut(id) {
                    tab.spec.brake = numbers.first().map(|n| kennel::state::Brake {
                        at: *n as u8,
                        window,
                    });
                }
            }
            _ => {
                let brake = self
                    .kennel
                    .by_id(id)
                    .and_then(|t| t.spec.brake)
                    .unwrap_or(kennel::state::Brake::five_hour(20));
                let share = self.watch.shares.get(&id).and_then(|s| s.of(brake.window));
                let limit = Some((brake.at, crate::brake::Why::Tab));
                let resets = crate::usage::now() + 3600;
                let share = share.or(Some(f64::from(brake.at)));
                let hit = crate::brake::over_share(share, limit, brake.window);
                self.watch.brakes.check(id, hit, true, resets);
            }
        }
        cx.notify();
    }

    // Puts the running tabs into each activity, as if their agents were busy,
    // and marks a sleeping one unseen.
    fn demo_activity(&mut self) {
        let states = [Activity::Working, Activity::Blocked];
        let running = self
            .kennel
            .tabs
            .iter_mut()
            .filter(|t| matches!(t.status, Status::Running(_)));
        for (tab, activity) in running.zip(states) {
            tab.activity = activity;
        }
        if let Some(tab) = self.kennel.tabs.iter_mut().find(|t| !t.running()) {
            tab.unseen = true;
        }
    }
}

fn fake_elsewhere() -> Vec<super::elsewhere::Seen> {
    let codex = Session {
        provider: Provider::Codex,
        id: "019a0000-0000-7000-8000-000000000000".into(),
        title: "write the release notes".into(),
        modified: SystemTime::now() - std::time::Duration::from_secs(300),
        ..fake_session()
    };
    vec![
        super::elsewhere::Seen {
            session: fake_session(),
            turn: Some(kennel::turn::Turn::Working),
        },
        super::elsewhere::Seen {
            session: codex,
            turn: Some(kennel::turn::Turn::Done),
        },
    ]
}

// `count` sessions of both agents in a few folders, newest first, an hour
// apart, for the welcome's recent list.
fn made_up_sessions(count: usize) -> Vec<Session> {
    const TITLES: [&str; 6] = [
        "fix missing sessions after import",
        "add retry to the upload worker",
        "why does the build cache miss on CI",
        "rename the billing tables",
        "write tests for the date parser",
        "move settings into one file",
    ];
    const FOLDERS: [&str; 3] = ["/tmp/api", "/tmp/web", "/tmp/infra"];
    let now = SystemTime::now();
    (0..count)
        .map(|i| {
            let provider = if i % 3 == 2 {
                Provider::Codex
            } else {
                Provider::Claude
            };
            Session {
                provider,
                id: format!("00000000-0000-4000-8000-{i:012}"),
                cwd: FOLDERS[i % FOLDERS.len()].into(),
                title: TITLES[i % TITLES.len()].into(),
                modified: now - std::time::Duration::from_secs(3600 * i as u64),
                ..fake_session()
            }
        })
        .collect()
}

fn fake_session() -> Session {
    Session {
        provider: Provider::Claude,
        id: "00000000-0000-4000-8000-000000000000".into(),
        cwd: "/tmp".into(),
        title: "fix missing sessions after import".into(),
        modified: SystemTime::now(),
        config: "/tmp/.claude".into(),
        path: "/tmp/.claude/projects/-tmp/00000000-0000-4000-8000-000000000000.jsonl".into(),
        headless: false,
        version: None,
    }
}
