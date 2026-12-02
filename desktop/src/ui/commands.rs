use gpui_kit::*;
use kennel::agents::Program;

use super::confirm::ConfirmDialog;
use super::new_tab::NewTab as NewTabDialog;
use super::picker::Picker;
use super::settings::Section;
use super::switcher::Switcher;
use super::tab_row::Renaming;
use super::workspace::{Overlay, Workspace};
use super::{style, theme};
use crate::actions::*;
use crate::app::Confirm;
use crate::keys;
use crate::prefs::{self, FONT_DEFAULT, FONT_MAX, FONT_MIN, INTERFACE_DEFAULT};

// Rows moved by pageup and pagedown in the palette.
const PAGE: isize = 10;

// How what is in front meets a command from a key or the menu bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Stance {
    // Nothing is: the command runs.
    Clear,
    // A sheet or popover that only shows things: it closes and the command
    // runs, as a Mac app's panel gives way to the menu.
    Gives,
    // A form, a question or a restore under way: the commands that would
    // leave it do nothing, so a stray key can't stack a second dialog on
    // top or drop what was typed, and the menu bar shows them grey.
    Holds,
}

pub(super) fn stance(overlay: Option<&Overlay>) -> Stance {
    match overlay {
        None => Stance::Clear,
        Some(
            Overlay::Help
            | Overlay::Usage
            | Overlay::Inbox(_)
            | Overlay::Library(_)
            | Overlay::Who(_)
            | Overlay::Spaces(_)
            | Overlay::Menu(_)
            | Overlay::Picker(_)
            | Overlay::Switcher(_)
            | Overlay::Settings(_),
        ) => Stance::Gives,
        Some(Overlay::Timeline(timeline)) if !timeline.in_preview() => Stance::Gives,
        Some(_) => Stance::Holds,
    }
}

// The global keys.
impl Workspace {
    pub(super) fn idle(&self) -> bool {
        self.overlay.is_none()
    }

    pub(super) fn stance(&self) -> Stance {
        stance(self.overlay.as_ref())
    }

    // Whether the commands that leave what is in front are there: the
    // workspace registers them only then, so the menu bar greys them while
    // a form or a question holds.
    pub(super) fn commands_live(&self) -> bool {
        self.stance() != Stance::Holds
    }

    // Before a command that opens something or moves away: true once
    // nothing is in front, closing a sheet that gives way first.
    pub(super) fn make_way(&mut self, window: &mut Window, cx: &mut Context<Workspace>) -> bool {
        match self.stance() {
            Stance::Clear => true,
            Stance::Gives => {
                self.close_overlay(window, cx);
                true
            }
            Stance::Holds => false,
        }
    }

    pub(super) fn new_tab(&mut self, _: &NewTab, window: &mut Window, cx: &mut Context<Workspace>) {
        if self.make_way(window, cx) {
            self.open_new_tab(window, cx);
        }
    }

    // It starts where the active tab works, else in the default folder.
    pub(super) fn open_new_tab(&mut self, window: &mut Window, cx: &mut Context<Workspace>) {
        self.new_tab_folder = None;
        self.new_tab_space = None;
        let start = self
            .kennel
            .tab()
            .map(|t| t.spec.cwd.clone())
            .filter(|cwd| cwd.is_dir())
            .unwrap_or_else(|| self.kennel.default_dir.clone());
        let dialog = NewTabDialog::new(&start, &self.kennel.home, window, cx);
        self.open_new_tab_dialog(dialog, window, cx);
    }

    // From a folder's + button: the tab goes in that folder and starts where
    // the folder's first tab works.
    pub(super) fn open_new_tab_in(
        &mut self,
        folder: String,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let start = self
            .kennel
            .in_folder(&folder)
            .next()
            .map(|t| t.spec.cwd.clone())
            .filter(|cwd| cwd.is_dir())
            .unwrap_or_else(|| self.kennel.default_dir.clone());
        self.new_tab_folder = Some(folder);
        let dialog = NewTabDialog::new(&start, &self.kennel.home, window, cx);
        self.open_new_tab_dialog(dialog, window, cx);
    }

    // From a tab's menu: the dialog with "in a new worktree" already on,
    // starting where the tab works and running what it runs, and the new
    // tab goes in the tab's folder.
    pub(super) fn open_worktree_tab(
        &mut self,
        id: u64,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let Some(tab) = self.kennel.by_id(id) else {
            return;
        };
        let (cwd, folder) = (tab.spec.cwd.clone(), tab.spec.folder.clone());
        let program = match &tab.spec.agent {
            Some(name) => Program::Agent(name.clone()),
            None => Program::Builtin(tab.spec.provider),
        };
        let mut dialog = NewTabDialog::new(&cwd, &self.kennel.home, window, cx);
        dialog.worktree = true;
        self.open_new_tab_dialog(dialog, window, cx);
        self.new_tab_folder = folder;
        if let Some(Overlay::NewTab(dialog)) = &mut self.overlay {
            // An agent removed since keeps the settings' choice.
            if !matches!(&program, Program::Agent(name) if self.kennel.agent(name).is_none()) {
                dialog.choose(program);
            }
            dialog.focus_branch(window, cx);
        }
    }

    fn open_new_tab_dialog(
        &mut self,
        mut dialog: NewTabDialog,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        self.reload_agents(cx);
        // The fourth tile: the settings' agent when they start on one, else
        // the one the last tab opened with.
        dialog.fourth = self.prefs.last_agent.clone();
        dialog.choose(self.default_program());
        // Handing a session on opens one tab, never a set.
        if dialog.handoff.is_none() {
            dialog.sets = self.set_offers(cx);
        }
        self.open_overlay(Overlay::NewTab(Box::new(dialog)), window, cx);
    }

    // The settings' choice, or claude's default when it names an agent
    // that is gone.
    pub(super) fn default_program(&self) -> Program {
        match &self.prefs.agent {
            Some(name) if self.kennel.agent(name).is_some() => Program::Agent(name.clone()),
            _ => Program::Builtin(self.prefs.provider),
        }
    }

    pub(super) fn new_folder(
        &mut self,
        _: &NewFolder,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        if self.make_way(window, cx) {
            self.make_folder(&[], window, cx);
        }
    }

    // A new folder, named by typing right away. With tabs, they go in:
    // "Move to a New Folder…". The folder is made at the end of the folders
    // and sets nothing, so a claude or codex tab whose folder gives it its
    // account asks first, and the folder is made only on the answer.
    pub(super) fn make_folder(
        &mut self,
        tabs: &[u64],
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        match super::accounts::new_folder_ask(&mut self.kennel, tabs) {
            Some(ask) => self.confirm(ask, window, cx),
            None => self.make_folder_now(tabs, window, cx),
        }
    }

    pub(super) fn make_folder_now(
        &mut self,
        tabs: &[u64],
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let folder = self.kennel.move_to_new_folder(tabs);
        self.save(cx);
        self.start_rename(Renaming::Folder(folder), window, cx);
    }

    pub(crate) fn settings(
        &mut self,
        _: &Settings,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        // Already open, it keeps where it was and takes the keys.
        if let Some(Overlay::Settings(page)) = &self.overlay {
            let focus = page.focus(cx);
            window.focus(&focus, cx);
            return;
        }
        // Under a form or a question only the app-wide handler (main.rs,
        // for the menu with the window closed) gets here, which the menu
        // can't grey: it shows what holds the keys.
        if self.stance() == Stance::Holds {
            if let Some(overlay) = &self.overlay {
                let focus = self.overlay_home(overlay, cx);
                window.focus(&focus, cx);
            }
            return;
        }
        if self.make_way(window, cx) {
            self.open_settings(window, cx);
        }
    }

    pub(super) fn zoom_in(&mut self, _: &ZoomIn, _: &mut Window, cx: &mut Context<Workspace>) {
        self.set_font_size(self.prefs.font_size() + 1., cx);
    }

    pub(super) fn zoom_out(&mut self, _: &ZoomOut, _: &mut Window, cx: &mut Context<Workspace>) {
        self.set_font_size(self.prefs.font_size() - 1., cx);
    }

    pub(super) fn zoom_reset(
        &mut self,
        _: &ZoomReset,
        _: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        self.set_font_size(FONT_DEFAULT, cx);
    }

    // Every terminal shares one font size, so their grids stay the same.
    pub(super) fn set_font_size(&mut self, size: f32, cx: &mut Context<Workspace>) {
        let size = size.clamp(FONT_MIN, FONT_MAX);
        if size == self.prefs.font_size() {
            return;
        }
        self.prefs.font_size = size;
        self.restyle_terminals(cx);
        self.save_prefs();
        self.toast(format!("Terminal font {size} px"), false, cx);
        cx.notify();
    }

    pub(super) fn interface_bigger(
        &mut self,
        _: &InterfaceBigger,
        _: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        self.step_interface(1, cx);
    }

    pub(super) fn interface_smaller(
        &mut self,
        _: &InterfaceSmaller,
        _: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        self.step_interface(-1, cx);
    }

    pub(super) fn interface_reset(
        &mut self,
        _: &InterfaceReset,
        _: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        self.set_interface_size(INTERFACE_DEFAULT, cx);
    }

    // Whether it moved: the stepper stops repeating at either end.
    pub(super) fn step_interface(&mut self, by: i32, cx: &mut Context<Workspace>) -> bool {
        let before = self.prefs.interface_size();
        self.set_interface_size(prefs::interface_step(before, by), cx);
        self.prefs.interface_size() != before
    }

    // The whole app shares one scale (style::set_scale). The terminals'
    // fonts are sized through it too, so they are set again, which also
    // fits their grids to the new cell size.
    pub(super) fn set_interface_size(&mut self, size: u32, cx: &mut Context<Workspace>) {
        if size == self.prefs.interface_size() {
            return;
        }
        self.prefs.interface_size = size as f32;
        style::set_scale(self.prefs.interface_scale());
        theme::push_sizes(cx);
        self.restyle_terminals(cx);
        self.fit_mini(cx);
        self.save_prefs();
        self.toast(format!("Interface size {size}%"), false, cx);
        cx.refresh_windows();
    }

    pub(super) fn reopen_tab(
        &mut self,
        _: &ReopenTab,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        if !self.make_way(window, cx) {
            return;
        }
        if self.kennel.closed.is_empty() {
            let text = keys::with_key("Nothing closed to reopen", "new-tab", "opens a new tab");
            self.toast(text, false, cx);
            return;
        }
        self.reopen_closed(0, window, cx);
    }

    // alt+u: the tab that needs you. From the quick switcher too, which
    // says when one does.
    pub(super) fn needs_you(
        &mut self,
        _: &NeedsYou,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        if matches!(self.overlay, Some(Overlay::Switcher(_))) {
            self.close_overlay(window, cx);
        }
        if !self.idle() {
            return;
        }
        match self.kennel.next_needing_you() {
            Some(index) => {
                let id = self.kennel.tabs[index].id;
                self.show(index, window, cx);
                // It can land anywhere in the list: the ring says where.
                self.fx.locate = Some((id, std::time::Instant::now()));
            }
            None if self.kennel.needing_you().is_empty() => {
                self.toast("No tab needs you".into(), false, cx)
            }
            None => self.toast("Only this tab needs you".into(), false, cx),
        }
    }

    pub(super) fn open_session(
        &mut self,
        _: &OpenSession,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        if matches!(self.overlay, Some(Overlay::Picker(_))) {
            return;
        }
        if self.make_way(window, cx) {
            self.open_picker(window, cx);
        }
    }

    // In a workspace on another account it opens with that account's
    // `acct:` typed, which its chip drops (Kennel::acct_word).
    pub(super) fn open_picker(&mut self, window: &mut Window, cx: &mut Context<Workspace>) {
        let picker = Picker::new(window, cx);
        if let Some(word) = self.kennel.acct_word() {
            picker
                .query
                .update(cx, |query, cx| query.set_value(word, window, cx));
        }
        self.open_overlay(Overlay::Picker(picker), window, cx);
        self.refilter(None, cx);
        self.scan(cx);
    }

    pub(super) fn quick_switch(
        &mut self,
        _: &QuickSwitch,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        if matches!(self.overlay, Some(Overlay::Switcher(_))) {
            return;
        }
        if self.make_way(window, cx) {
            self.open_switcher(window, cx);
        }
    }

    pub(super) fn open_switcher(&mut self, window: &mut Window, cx: &mut Context<Workspace>) {
        let switcher = Switcher::new(window, cx);
        self.open_overlay(Overlay::Switcher(switcher), window, cx);
        self.refilter_switcher(cx);
    }

    pub(super) fn next_tab(
        &mut self,
        _: &NextTab,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        self.step(1, window, cx);
    }

    pub(super) fn prev_tab(
        &mut self,
        _: &PrevTab,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        self.step(-1, window, cx);
    }

    fn step(&mut self, step: isize, window: &mut Window, cx: &mut Context<Workspace>) {
        if let Some(index) = self.kennel.neighbor(step)
            && self.make_way(window, cx)
        {
            self.show(index, window, cx);
        }
    }

    pub(super) fn select_tab(
        &mut self,
        action: &SelectTab,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        // In the new tab dialog the first four pick what the tab runs.
        if let Some(Overlay::NewTab(dialog)) = &mut self.overlay {
            let offered = dialog.offered(&self.kennel.agents);
            dialog.pick_tile(action.0, &offered, window, cx);
            cx.notify();
            return;
        }
        // ctrl+9 is the last tab, like in a browser. Tabs folded away in a
        // collapsed folder don't count.
        let index = self.kennel.nth_visible(action.0, action.0 == 8);
        if let Some(index) = index.filter(|_| self.idle()) {
            self.show(index, window, cx);
        }
    }

    pub(super) fn move_down(
        &mut self,
        _: &MoveTabDown,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        self.shift(1, window, cx);
    }

    pub(super) fn move_up(
        &mut self,
        _: &MoveTabUp,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        self.shift(-1, window, cx);
    }

    // The active tab one place up or down; out of a folder that gives it
    // its account, or into one that gives another, asks first.
    pub(super) fn shift(&mut self, step: isize, window: &mut Window, cx: &mut Context<Workspace>) {
        if let Some(id) = self.kennel.tab().map(|t| t.id).filter(|_| self.idle()) {
            self.step_tab_asking(id, step, window, cx);
        }
    }

    pub(super) fn rename_tab(
        &mut self,
        _: &RenameTab,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        if let Some(id) = self.kennel.tab().map(|t| t.id).filter(|_| self.idle()) {
            self.start_rename(Renaming::Tab(id), window, cx);
        }
    }

    pub(super) fn sleep_tab(
        &mut self,
        _: &SleepTab,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        if self.idle() {
            let ids = self.key_targets();
            self.sleep_all(&ids, window, cx);
        }
    }

    pub(super) fn sleep_idle(
        &mut self,
        _: &SleepIdle,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        if self.idle() {
            self.sleep_idle_tabs(window, cx);
        }
    }

    pub(super) fn wake_tab(
        &mut self,
        _: &WakeTab,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        if self.idle() {
            let ids = self.key_targets();
            self.wake_all(&ids, window, cx);
        }
    }

    pub(super) fn close_tab(
        &mut self,
        _: &CloseTab,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        // A sheet in front closes, as cmd+w closes a Mac app's front panel,
        // and the tab behind it stays.
        match self.stance() {
            Stance::Clear => {
                let ids = self.key_targets();
                self.ask_close_all(ids, window, cx);
            }
            Stance::Gives => self.close_overlay(window, cx),
            Stance::Holds => {}
        }
    }

    // Several tabs ask once for all of them, when any is running and the
    // settings ask; one goes the usual way.
    pub(super) fn ask_close_all(
        &mut self,
        ids: Vec<u64>,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        if let [id] = ids[..] {
            return self.ask_close(id, window, cx);
        }
        let running = ids
            .iter()
            .filter_map(|&id| self.kennel.by_id(id))
            .any(|t| t.awake());
        if running && self.prefs.confirm_close {
            self.confirm(Confirm::CloseTabs(ids), window, cx);
        } else {
            self.close_all(&ids, window, cx);
        }
    }

    // Closing a running tab asks first, unless the settings say not to;
    // anything else closes right away.
    pub(super) fn ask_close(&mut self, id: u64, window: &mut Window, cx: &mut Context<Workspace>) {
        match self.kennel.by_id(id) {
            Some(tab) if tab.awake() && self.prefs.confirm_close => {
                self.confirm(Confirm::Close(id), window, cx)
            }
            Some(_) => self.close(id, window, cx),
            None => {}
        }
    }

    pub(super) fn toggle_sidebar(
        &mut self,
        _: &ToggleSidebar,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let visible = self.sidebar_mode(window) != super::workspace::SidebarMode::Hidden;
        self.set_sidebar(!visible, cx);
    }

    pub(super) fn toggle_full_screen(
        &mut self,
        _: &ToggleFullScreen,
        window: &mut Window,
        _: &mut Context<Workspace>,
    ) {
        window.toggle_fullscreen();
    }

    // Remembered for the next start, like the settings page's switch.
    pub(super) fn set_sidebar(&mut self, shown: bool, cx: &mut Context<Workspace>) {
        self.sidebar.pinned = Some(shown);
        self.save_prefs();
        cx.notify();
    }

    pub(super) fn hide_sleeping(
        &mut self,
        _: &HideSleeping,
        _: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        if self.idle() {
            self.set_hide_asleep(!self.kennel.hide_asleep, true, cx);
        }
    }

    // The rows glide away or ease back in; the toast says what happened,
    // since with every tab awake nothing on screen changes.
    pub(super) fn set_hide_asleep(&mut self, hide: bool, say: bool, cx: &mut Context<Workspace>) {
        self.kennel.hide_asleep = hide;
        self.save_prefs();
        if say {
            let text = if hide {
                keys::with_key("Sleeping tabs hidden", "hide-sleeping", "shows them")
            } else {
                "Sleeping tabs shown".to_string()
            };
            self.toast(text, false, cx);
        }
        cx.notify();
    }

    pub(super) fn help(&mut self, _: &Help, window: &mut Window, cx: &mut Context<Workspace>) {
        if matches!(self.overlay, Some(Overlay::Help)) {
            let focus = self.help_filter.focus_handle(cx);
            window.focus(&focus, cx);
            return;
        }
        if self.make_way(window, cx) {
            self.open_overlay(Overlay::Help, window, cx);
        }
    }

    // Kennel's own close button, drawn when the compositor leaves the
    // decorations to the app. It decides like the compositor's close does,
    // so running agents stay when the window goes.
    pub(super) fn close_window(
        &mut self,
        _: &CloseWindow,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        // remove_window skips the should_close callback, so ask it here.
        if self.should_close(window, cx) {
            window.remove_window();
        }
    }

    // Quitting is never blocked by an open dialog. Only the quit question
    // itself is left alone.
    pub(super) fn quit(&mut self, _: &Quit, window: &mut Window, cx: &mut Context<Workspace>) {
        if let Some(Overlay::Confirm(dialog)) = &self.overlay
            && matches!(dialog.kind, Confirm::Quit)
        {
            return;
        }
        if self.kennel.running_count() > 0 {
            self.confirm(Confirm::Quit, window, cx);
        } else {
            cx.quit();
        }
    }

    pub(super) fn confirm(
        &mut self,
        kind: Confirm,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let dialog = ConfirmDialog::new(kind, &self.kennel);
        self.open_overlay(Overlay::Confirm(dialog), window, cx);
    }

    // The quit question for `kennel-desktop quit`, which anything running as
    // you can send: it starts on "Stay" and is held like a tab's request,
    // so a key typed as it comes up doesn't quit every tab.
    pub(super) fn quit_asked(&mut self, window: &mut Window, cx: &mut Context<Workspace>) {
        if let Some(Overlay::Confirm(dialog)) = &self.overlay
            && matches!(dialog.kind, Confirm::Quit)
        {
            return;
        }
        if self.kennel.running_count() == 0 {
            cx.quit();
            return;
        }
        let dialog = ConfirmDialog::new(Confirm::Quit, &self.kennel).asked();
        self.open_overlay(Overlay::Confirm(dialog), window, cx);
    }

    // Moving through lists and dialogs. Each overlay decides what the keys
    // mean; the inline rename only needs submit and cancel.
    pub(super) fn up(&mut self, _: &Up, _: &mut Window, cx: &mut Context<Workspace>) {
        self.move_selection(-1, cx);
    }

    pub(super) fn down(&mut self, _: &Down, window: &mut Window, cx: &mut Context<Workspace>) {
        if self.settings_down(window, cx) {
            return;
        }
        self.move_selection(1, cx);
    }

    // Shift+tab in a dialog's field (keyboard.rs, tab_key).
    pub(super) fn back(&mut self, _: &Back, window: &mut Window, cx: &mut Context<Workspace>) {
        self.tab_key(false, window, cx);
    }

    pub(super) fn page_up(&mut self, _: &PageUp, _: &mut Window, cx: &mut Context<Workspace>) {
        self.move_selection(-PAGE, cx);
    }

    pub(super) fn page_down(&mut self, _: &PageDown, _: &mut Window, cx: &mut Context<Workspace>) {
        self.move_selection(PAGE, cx);
    }

    fn move_selection(&mut self, step: isize, cx: &mut Context<Workspace>) {
        if let Some(Overlay::Help) = self.overlay {
            self.step_help(step.signum(), cx);
            cx.notify();
            return;
        }
        match &mut self.overlay {
            Some(Overlay::NewTab(dialog)) => dialog.step(step, &self.kennel.agents, cx),
            Some(Overlay::Picker(picker)) => picker.step(step),
            Some(Overlay::Switcher(switcher)) => switcher.step(step),
            Some(Overlay::Library(library)) => library.step(step),
            Some(Overlay::Who(view)) => view.step(step),
            Some(Overlay::Timeline(timeline)) => timeline.step(step),
            Some(Overlay::Race(view)) => view.step(step),
            Some(Overlay::Menu(menu)) => menu.step(step, &self.kennel, &self.branches),
            Some(Overlay::Inbox(inbox)) => {
                let listed = self.attention.listed();
                inbox.step(step, &listed, self.attention.unread())
            }
            Some(Overlay::Spaces(list)) => list.step(step, &self.kennel),
            Some(Overlay::Accounts(list)) => list.step(step),
            // The theme cards take the arrow keys themselves.
            Some(Overlay::Settings(_)) => return cx.propagate(),
            _ => return,
        }
        cx.notify();
    }

    // Tab in a dialog's field: the field's own tab where it has one, else
    // on to the next control (keyboard.rs, tab_key).
    pub(super) fn complete(
        &mut self,
        _: &Complete,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        self.tab_key(true, window, cx);
    }

    pub(super) fn submit(&mut self, _: &Submit, window: &mut Window, cx: &mut Context<Workspace>) {
        if self.rename.is_some() {
            self.commit_rename(cx);
            self.focus_active(window, cx);
            return;
        }
        if self.settings_enter(window, cx) {
            return;
        }
        match self.overlay.take() {
            Some(Overlay::NewTab(dialog)) => self.submit_new_tab(dialog, window, cx),
            Some(Overlay::Picker(picker)) => self.submit_picker(picker, window, cx),
            Some(Overlay::Switcher(switcher)) => self.submit_switcher(switcher, window, cx),
            Some(Overlay::Confirm(dialog)) => {
                let yes = dialog.focus_is_yes();
                self.answer(dialog, yes, window, cx);
            }
            Some(Overlay::Menu(menu)) => self.activate_menu(menu, window, cx),
            Some(Overlay::Help) => {
                self.overlay = Some(Overlay::Help);
                self.run_help(window, cx);
            }
            Some(Overlay::Settings(_) | Overlay::Usage) => self.close_overlay(window, cx),
            Some(Overlay::Agent(form)) => self.submit_agent(form, window, cx),
            Some(Overlay::Env(form)) => self.submit_env(form, window, cx),
            Some(Overlay::SetName(form)) => self.submit_set_form(form, window, cx),
            Some(Overlay::Watch(form)) => self.submit_watch(form, window, cx),
            Some(Overlay::Prompt(form)) => self.submit_prompt_form(form, window, cx),
            Some(Overlay::Inbox(inbox)) => self.submit_inbox(inbox, window, cx),
            Some(Overlay::Spaces(list)) => self.submit_workspaces(list, window, cx),
            Some(Overlay::Accounts(list)) => self.submit_accounts(list, window, cx),
            Some(Overlay::Library(library)) => self.submit_library(library, window, cx),
            Some(Overlay::Who(view)) => {
                self.overlay = Some(Overlay::Who(view));
                self.submit_who(window, cx);
            }
            Some(Overlay::PickUp(offer)) => {
                self.overlay = Some(Overlay::PickUp(offer));
                self.pick_up_all(window, cx);
            }
            Some(Overlay::Timeline(timeline)) => {
                self.overlay = Some(Overlay::Timeline(timeline));
                self.submit_timeline(cx);
            }
            Some(Overlay::Race(view)) => {
                self.overlay = Some(Overlay::Race(view));
                self.submit_race_view(window, cx);
            }
            None => {}
        }
    }

    pub(super) fn cancel(&mut self, _: &Cancel, window: &mut Window, cx: &mut Context<Workspace>) {
        if self.rename.take().is_some() {
            self.focus_active(window, cx);
            cx.notify();
            return;
        }
        if let Some(Overlay::Picker(picker)) = &self.overlay
            && !picker.query(cx).is_empty()
        {
            let query = picker.query.clone();
            query.update(cx, |query, cx| query.set_value("", window, cx));
            return;
        }
        // The key sheet's filter clears before the sheet closes.
        if let Some(Overlay::Help) = self.overlay
            && !self.help_filter.read(cx).value().is_empty()
        {
            let filter = self.help_filter.clone();
            filter.update(cx, |filter, cx| filter.set_value("", window, cx));
            cx.notify();
            return;
        }
        if let Some(Overlay::Agent(_)) = &self.overlay {
            self.open_settings_at(Section::Agents, window, cx);
            return;
        }
        if let Some(Overlay::SetName(_)) = &self.overlay {
            self.cancel_set_form(window, cx);
            return;
        }
        if let Some(Overlay::Prompt(_)) = &self.overlay {
            self.cancel_prompt_form(window, cx);
            return;
        }
        if self.settings_escape(window, cx)
            || self.library_escape(window, cx)
            || self.who_escape(window, cx)
        {
            return;
        }
        // A folder list, "More agents", a submenu or a restore's preview
        // closes before what holds it.
        let inner = match &mut self.overlay {
            Some(Overlay::NewTab(dialog)) => dialog.close_more(window, cx) || dialog.close_list(cx),
            Some(Overlay::Menu(menu)) => menu.close_sub(),
            Some(Overlay::Timeline(timeline)) if timeline.in_preview() => {
                timeline.back();
                true
            }
            Some(Overlay::Race(view)) => view.back(),
            _ => false,
        };
        if inner {
            cx.notify();
            return;
        }
        self.close_overlay(window, cx);
    }

    // Left: the confirm's button drawn first, or out of a menu's submenu.
    pub(super) fn prev(&mut self, _: &Prev, window: &mut Window, cx: &mut Context<Workspace>) {
        let changed = match &mut self.overlay {
            Some(Overlay::Confirm(_)) => return self.tab_key(false, window, cx),
            Some(Overlay::Menu(menu)) => menu.close_sub(),
            _ => false,
        };
        if changed {
            cx.notify();
        }
    }

    // Right: the confirm's button drawn last, or into "move to" in a menu.
    pub(super) fn next(&mut self, _: &Next, window: &mut Window, cx: &mut Context<Workspace>) {
        let changed = match &mut self.overlay {
            Some(Overlay::Confirm(_)) => return self.tab_key(true, window, cx),
            Some(Overlay::Menu(menu)) => menu.open_sub_on_key(&self.kennel, &self.branches),
            _ => false,
        };
        if changed {
            cx.notify();
        }
    }

    // A question something other than you asked for (a program in a tab,
    // or `kennel-desktop quit`) is answered only by enter on the yes or a
    // click, never the y key, which a prompt typed into takes as an answer.
    pub(super) fn yes(&mut self, _: &Yes, window: &mut Window, cx: &mut Context<Workspace>) {
        if let Some(Overlay::Confirm(dialog)) = &self.overlay
            && dialog.is_from_outside()
        {
            return;
        }
        if let Some(Overlay::Confirm(dialog)) = self.overlay.take() {
            self.answer(dialog, true, window, cx);
        }
    }

    pub(super) fn no(&mut self, _: &No, window: &mut Window, cx: &mut Context<Workspace>) {
        if let Some(Overlay::Confirm(dialog)) = self.overlay.take() {
            self.answer(dialog, false, window, cx);
        }
    }

    pub(super) fn toggle_worktree(
        &mut self,
        _: &ToggleWorktree,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        if let Some(Overlay::NewTab(dialog)) = &mut self.overlay {
            dialog.toggle_worktree(window, cx);
            cx.notify();
        }
    }

    pub(super) fn answer(
        &mut self,
        dialog: ConfirmDialog,
        yes: bool,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        // A yes in the moment after a held question came up is a key or a
        // click meant for something else: the question stays.
        if yes && !dialog.settled() {
            self.overlay = Some(Overlay::Confirm(dialog));
            return;
        }
        // Back in its place for a moment, so it closes as esc would close it.
        let kind = dialog.kind.clone();
        self.overlay = Some(Overlay::Confirm(dialog));
        self.close_overlay(window, cx);
        if let Confirm::FromTab { asks, tab } = kind {
            self.answered_tab(asks, tab, yes, window, cx);
            return;
        }
        // Its "Keep it" can bring back the dialog it was asked from.
        match kind {
            Confirm::LeaveAccount { tabs, change, .. } => {
                self.answer_leave_account(tabs, change, yes, window, cx);
                return;
            }
            ask @ Confirm::KeepAccounts { .. } => {
                self.answer_keep_accounts(ask, yes, window, cx);
                return;
            }
            _ => {}
        }
        self.parked_env = None;
        if !yes {
            return;
        }
        match kind {
            Confirm::Close(id) => self.close(id, window, cx),
            Confirm::CloseTabs(ids) => self.close_all(&ids, window, cx),
            Confirm::Quit => cx.quit(),
            Confirm::OpenElsewhere(session, _) => {
                // A closed tab put back asleep while kennel asked
                // (start_looked) wakes; a session no tab has opens in one.
                let had = self
                    .kennel
                    .with_session(&session.id)
                    .and_then(|index| self.kennel.tabs.get(index))
                    .map(|tab| (tab.id, tab.running()));
                self.open(&session, window, cx);
                if let Some(id) = super::elsewhere::to_wake(had) {
                    self.wake_now(id, window, cx);
                }
                self.locate_active();
            }
            // Started where they are: the tab you were on stays in front.
            Confirm::WakeElsewhere(held) => {
                for held in held {
                    self.wake_now(held.tab, window, cx);
                }
            }
            Confirm::ForkLive(session) => {
                self.fork(&session, window, cx);
                self.locate_active();
            }
            Confirm::RemoveWorktree { top, main } => self.remove_worktree(top, main, cx),
            Confirm::ClearCopies => self.clear_copies(cx),
            Confirm::DeleteSet(name) => self.delete_set(&name, cx),
            Confirm::DeleteWorkspace(id, keep) => self.delete_workspace(&id, &keep, window, cx),
            Confirm::MoveFolderInstead { instead, to, .. } => {
                self.move_instead(&instead, to, window, cx)
            }
            Confirm::NewTabsAccount {
                new_tabs,
                name,
                keeps,
            } => self.set_new_tabs(new_tabs, name, &keeps, cx),
            Confirm::FollowPlace(id) => {
                self.kennel.asked_off(&[id]);
                self.follow_place_now(id, cx);
            }
            Confirm::LeaveAccount { .. }
            | Confirm::KeepAccounts { .. }
            | Confirm::FromTab { .. } => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Stance, stance};
    use crate::ui::inbox::Inbox;
    use crate::ui::workspace::Overlay;

    // With nothing in front a command runs; a sheet that only shows things
    // gives way to it, so the menu bar's items always do what they say.
    #[test]
    fn a_sheet_gives_way_to_a_command() {
        assert_eq!(stance(None), Stance::Clear);
        assert_eq!(stance(Some(&Overlay::Help)), Stance::Gives);
        assert_eq!(stance(Some(&Overlay::Usage)), Stance::Gives);
        assert_eq!(stance(Some(&Overlay::Inbox(Inbox::new()))), Stance::Gives);
    }
}
