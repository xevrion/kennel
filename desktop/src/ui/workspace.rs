use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::component::ActiveTheme;
use gpui_kit::component::input::InputState;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use kennel::sessions::Session;

use super::attend::Minute;
use super::brake::Watch;
use super::branches::Branches;
use super::cards::Welcome;
use super::changes::Changes;
use super::composer::Prompts;
use super::confirm::ConfirmDialog;
use super::controls::Slide;
use super::editor_setting::EditorField;
use super::elsewhere::Elsewhere;
use super::forms::{AgentForm, EnvForm};
use super::fx::{Fx, SlideKey};
use super::inbox::Inbox;
use super::keyboard::{Opener, Returning};
use super::library::{Library, Shelf};
use super::marks::Shape;
use super::menu::Menu;
use super::meter::Meter;
use super::motion::Motion;
use super::new_tab::NewTab;
use super::onboarding::Guide;
use super::pick_up::PickUp;
use super::picker::Picker;
use super::prompts::PromptForm;
use super::quicklook::QuickLook;
use super::resume::Resume;
use super::screens::Screens;
use super::selection::Selection;
use super::sets::SetForm;
use super::settings::SettingsPage;
use super::sidebar::{DragTab, FOOTER, ResizeSidebar, SidebarState};
use super::snooze::Reminder;
use super::style::px;
use super::style::{ISLAND_GAP, MIN_PANE, S8, S12, Type, TypeExt, design};
use super::switcher::Switcher;
use super::tab_row::Rename;
use super::tabs::WakeKey;
use super::theme;
use super::timeline::Timeline;
use super::toasts::{Saving, Toasts};
use super::turns::Turns;
use super::undo_setting::{CopiesSize, ExcludeField};
use super::usage::UsageState;
use super::wake_look::By;
use super::watch::WatchForm;
use super::who_wrote::WhoView;
use super::workspaces::SpaceList;
use crate::actions::{CONTEXT, Quit};
use crate::app::{Confirm, Kennel, Tab};
use crate::attention::Attention;
use crate::awake::Awake;
use crate::doorbell::{self, Open, Quitting};
use crate::keys;
use crate::notify;
use crate::placement::{self, Saved};
use crate::prefs::Prefs;
use crate::undo::Keeper;
use crate::writes;

// Below this window width, or when the pane would be narrower than MIN_PANE
// beside it, the sidebar hides itself unless alt+s forces it back.
const AUTO_SIDEBAR: f32 = 720.;
// The toast stack's width, unless the docked sidebar is narrower.
const TOASTS_WIDTH: f32 = 320.;
// How far the stack keeps from the window's left edge, the docked
// sidebar's right edge and the sidebar's footer.
pub(super) const TOASTS_INSET: f32 = S8;
// From the window's foot, with no sidebar to sit above.
const TOASTS_FOOT: f32 = S12;

pub enum Overlay {
    NewTab(Box<NewTab>),
    Picker(Picker),
    Switcher(Switcher),
    Confirm(ConfirmDialog),
    Help,
    Menu(Menu),
    Settings(Box<SettingsPage>),
    // Adding your own agent, from the settings.
    Agent(AgentForm),
    // A folder's environment, from its menu.
    Env(EnvForm),
    // A project set's name, saving a folder's tabs or renaming (sets.rs).
    SetName(SetForm),
    // The text a tab's output is watched for (watch.rs).
    Watch(WatchForm),
    // A saved prompt, added or changed from the settings (prompts.rs).
    Prompt(PromptForm),
    // Usage limits and memory, a popover under the sidebar's header.
    Usage,
    // What happened across tabs (alt+i).
    Inbox(Inbox),
    // Every session on disk (library.rs).
    Library(Box<Library>),
    // Yesterday's sessions, offered at start (pick_up.rs).
    PickUp(PickUp),
    // "Who wrote this?": a file's lines by the session that wrote them
    // (who_wrote.rs).
    Who(Box<WhoView>),
    // A tab's copies of its folder, to undo what an agent did (timeline.rs).
    Timeline(Box<Timeline>),
    // Every workspace, to switch, make, rename and delete (workspaces.rs).
    Spaces(SpaceList),
    // A race's lanes side by side, to compare, keep one and tidy (race.rs).
    Race(Box<super::race::RaceView>),
    // The accounts a workspace or folder can run claude and codex on
    // (accounts.rs).
    Accounts(super::accounts::AccountList),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SidebarMode {
    Hidden,
    Docked,
    // Forced open in a window too narrow to dock it: it floats over the pane.
    Floating,
}

pub struct Workspace {
    pub(super) kennel: Kennel,
    pub(super) overlay: Option<Overlay>,
    pub(super) rename: Option<Rename>,
    pub(super) toasts: Toasts,
    pub(super) sidebar: SidebarState,
    // A peek at another tab's screen (glance.rs).
    pub(super) glancing: super::glance::Glancing,
    // Tabs picked with ctrl+click and shift+click, to act on together.
    pub(super) selection: Selection,
    // Holds the keys while there is a selection, so esc and enter go to it
    // and not to a program.
    pub(super) list_focus: FocusHandle,
    pub(super) motion: Motion,
    // Everything else that moves: overlays, toasts, knobs, halos.
    pub(super) fx: Fx,
    pub(super) sessions: Option<Vec<Session>>,
    pub(super) scanning: bool,
    // The window with no tabs.
    pub(super) welcome: Welcome,
    // The getting started list, tips and echoes while kennel runs.
    pub(super) onboarding: Guide,
    // The settings page's values; the sidebar width and the window's place
    // live in `sidebar` and `window_place` and join them when saved.
    pub(super) prefs: Prefs,
    // The folder a new tab dialog was opened from, by its + button.
    pub(super) new_tab_folder: Option<String>,
    // The next new tab goes in new_tab_folder and nowhere else, so in no
    // folder when that is None or gone, even when the active tab is in
    // one: a session handed on to an account (ui/hand_off.rs).
    pub(super) new_tab_exact: bool,
    // The workspace the next new tab goes in loose, by id: a session handed
    // on to a workspace's account (ui/hand_off.rs).
    pub(super) new_tab_space: Option<String>,
    // The account the next new tab picks for itself, from the new tab
    // dialog's account row or "Continue in..." onto an added account
    // (TabSpec::chosen_account). Taken by create.
    pub(super) new_tab_account: Option<std::path::PathBuf>,
    // The account folders found in the home folder, by name only, once
    // looked for (ui/account_setting.rs), and whether a look runs now.
    pub(super) found_accounts: Option<Vec<kennel::accounts::Found>>,
    pub(super) finding_accounts: bool,
    // A folder's or workspace's environment dialog as it was typed, while
    // the question its tabs' accounts asked is open: "Keep it" brings it
    // back (accounts.rs). Whose it is, its text and account name.
    pub(super) parked_env: Option<(super::forms::EnvFor, String, String)>,
    // Holds focus while the active tab shows a card instead of a terminal.
    pub(super) card_focus: FocusHandle,
    // Holds focus for the overlays that have no input of their own.
    pub(super) overlay_focus: FocusHandle,
    // Never focused: it marks out a dialog whose input has the keys, so
    // tab can tell what is inside it (keyboard.rs).
    pub(super) modal_focus: FocusHandle,
    // Where the keys were when the first overlay opened, and the tab open
    // then, to give them back there when it closes (keyboard.rs).
    pub(super) return_to: Option<(WeakFocusHandle, Option<u64>)>,
    // A dialog opened from another one (the agent form from Settings)
    // remembers the control in the first that opened it, and puts the keys
    // back on it when that dialog comes back (keyboard.rs).
    pub(super) opened_from: Option<Opener>,
    pub(super) returning: Option<Returning>,
    // Counts overlays opened, so work started for one can tell it is still
    // the one open.
    pub(super) opened: u64,
    // The session bus for desktop notifications, once connected; None if
    // there is no bus to reach.
    pub(super) bus: Option<notify::Bus>,
    pub(super) shown: notify::Shown,
    // When the sound last played, so tabs finishing together play it once.
    pub(super) chimes: notify::Chimes,
    // The "kennel is still running" notification while it is up, else 0.
    pub(super) running_note: u32,
    // The tab whose terminal the pane drew last, to tell when another one
    // comes into view (render_pane).
    pub(super) in_pane: Option<u64>,
    // Split view: the focused pane's place, zoom and the dividers (panes.rs).
    pub(super) panes: super::panes::Panes,
    // Whether a panel shows kennel in its tray, as far as kennel can tell:
    // the tray is on in settings and something on the bus hosts it. Without
    // one, what says how to quit names the key and the sidebar instead.
    pub(super) tray: bool,
    // The mini window while it is up (mini.rs).
    pub(super) mini: Option<WindowHandle<super::mini::Mini>>,
    // Whether a second launch reaches this kennel through the doorbell,
    // which brings the window back. False where nothing listens yet.
    listens: bool,
    pub(super) meter: Meter,
    // Idle tabs put to sleep while memory is short (tight.rs).
    pub(super) tight: super::tight::Tight,
    // Tabs using far more memory or CPU than they should (runaway.rs).
    pub(super) runaways: crate::runaway::Runaways,
    pub(super) branches: Branches,
    pub(super) changes: Changes,
    // The ports each running tab listens on (ports.rs).
    pub(super) ports: super::ports::Ports,
    // The sessions running outside kennel, for the sidebar (elsewhere.rs).
    pub(super) elsewhere: Elsewhere,
    // Sleeping tabs looked at before they wake (wake_look.rs).
    pub(super) wake_looks: super::wake_look::WakeLooks,
    // Sessions to open once the process that has them quits (when_quits.rs).
    pub(super) quit_waits: super::when_quits::QuitWaits,
    pub(super) usage: UsageState,
    // Each running tab's secret, and the requests its programs asked of
    // the doorbell (callers.rs).
    pub(super) callers: super::callers::Callers,
    // Each tab's share of its account's windows, and the brakes (brake.rs).
    pub(super) watch: Watch,
    // The key sheet's filter, and the line its arrow keys are on with the
    // filter text that was showing then; see help.rs.
    pub(super) help_filter: Entity<InputState>,
    pub(super) help_cursor: Option<(String, usize)>,
    pub(super) help_scroll: ScrollHandle,
    // The task the new tab dialog hands the tab it starts (task.rs).
    pub(super) next_task: Option<String>,
    // The races whose "all done" toast this run has shown (race.rs).
    pub(super) raced: std::collections::HashSet<String>,
    // The program and arguments a shell tab opened for a terminal editor
    // starts with instead of the shell alone (quicklook.rs, take_editor).
    pub(super) next_editor: Option<(String, Vec<String>)>,
    // Whether the wake key is held, for "Start now" (tabs.rs).
    pub(super) wake_key: WakeKey,
    // Messages queued for when an agent is free (composer.rs).
    pub(super) prompts: Prompts,
    // Tabs stopped on the usage limit, to continue (resume.rs).
    pub(super) resume: Resume,
    // What waiting agents ask, and the turns cut off last run (turns.rs).
    pub(super) turns: Turns,
    // Redraws the rows' waiting and working timers once a minute.
    pub(super) minute: Minute,
    // The one timer for the next reminder or snooze end (snooze.rs).
    pub(super) reminder: Reminder,
    // Every finish, question and exit, for the inbox.
    pub(super) attention: Attention,
    // The lock that keeps the machine awake while an agent works.
    pub(super) awake: Awake,
    // Sleeping tabs' last screens (screens.rs).
    pub(super) screens: Screens,
    // An image from a tab's output, shown over everything but dialogs.
    pub(super) look: Option<QuickLook>,
    // The settings field for the editor command, while the sheet shows it.
    pub(super) editor_field: Option<EditorField>,
    // What the session library read from transcripts, kept between openings.
    pub(super) shelf: Shelf,
    // What the transcripts said about edits, for "Who wrote this?", kept
    // between lookups so the next one reads only what changed.
    pub(super) who_cache: Arc<kennel::edits::Cache>,
    // The sessions the last run left mid-turn, for `cut` in the picker and
    // the library (kennel::filter).
    pub(super) cut_left: Vec<(kennel::provider::Provider, String)>,
    // Whether each sleeping tab's folder is there, read off the UI thread
    // for its card (Workspace::folder_gone): None while a read is out.
    pub(super) folders: std::cell::RefCell<HashMap<u64, Option<bool>>>,
    // The session and question for a tab woken to be asked it, until its
    // program is up (who_wrote.rs).
    pub(super) asks: HashMap<u64, (String, String)>,
    // A key was pressed since kennel started; the pick-up offer then stays
    // away, as you are already at work.
    pub(super) typed: bool,
    // "Copy answer" presses (ui/answer.rs): a read off the UI thread that a
    // later press overtook puts nothing on the clipboard.
    pub(super) answer_presses: super::answer::Presses,
    // The pick-up offer, made while the window was in the background, until
    // you come to it.
    pub(super) waiting_offer: Option<PickUp>,
    // Takes the copies of agent tabs' folders for undo, off the UI thread.
    pub(super) keeper: Keeper,
    // Asks for another copy every few minutes while an agent works.
    pub(super) keeping: Option<Task<()>>,
    // The commands that can destroy files, read from working tabs'
    // transcripts, and the reads while one works (ui/tripwire.rs).
    pub(super) tripwire: crate::tripwire::Tripwire,
    pub(super) tripping: Option<Task<()>>,
    // Each turn's receipt, by the id of the copy that ended it
    // (ui/receipts.rs), in memory only.
    pub(super) receipts: HashMap<String, String>,
    // What all the copies take on disk, once the settings have counted it,
    // and the settings field for what they leave out.
    pub(super) undo_size: CopiesSize,
    pub(super) exclude_field: Option<ExcludeField>,
    _kept: Task<()>,
    // The window showing this workspace. None while kennel runs with its
    // window closed; the workspace, its tabs and their terminals live on
    // and the next window shows them again.
    pub(super) window: Option<WindowHandle<Workspace>>,
    title: String,
    // Where the window is, its display and whether it is maximized or full
    // screen, kept for the next start (placement.rs).
    window_place: Saved,
    // Saves the place once the window holds still (save_place_soon).
    placing: Option<Task<()>>,
    // Whether the window is in front, as it said when this render began:
    // asking its handle fails while it draws. The sidebar's marks go quiet
    // while another app is in front.
    pub(super) front: bool,
    // Where the pane header's more button was last drawn, so its menu hangs
    // from it (tab_buttons).
    pub(super) more_button: std::rc::Rc<std::cell::Cell<Option<Bounds<Pixels>>>>,
    // The room the system's window buttons take at the left of the header
    // under them (platform::window::title_inset), as of this render.
    pub(super) title_inset: Pixels,
    pub(super) caption: Caption,
    // A press on the title bar waiting for the pointer to move
    // (chrome::TitlePress).
    pub(super) title_press: super::chrome::TitlePress,
    ticker: Option<Task<()>>,
    looking: Option<Task<()>>,
    spin: Option<Task<()>>,
    // The one redraw that ends a still halo under calm, and when it is due.
    halo_end: Option<(Instant, Task<()>)>,
    _clicks: Task<()>,
    // The current window's appearance, visibility and bounds; each new
    // window replaces them.
    watching_window: Vec<Subscription>,
    _closed: Subscription,
    _quit: Subscription,
    _keys_down: Subscription,
}

// Where a window opens and how it is framed differ by system.
pub use crate::platform::window::window_options;

// The window buttons kennel draws itself, at the headers' start and end,
// which it does only where the compositor leaves the frame to it.
#[derive(Default)]
pub(super) struct Caption {
    pub start: Vec<WindowButton>,
    pub end: Vec<WindowButton>,
    pub maximized: bool,
}

impl Caption {
    fn of(window: &Window, cx: &App) -> Caption {
        if !matches!(window.window_decorations(), Decorations::Client { .. }) {
            return Caption::default();
        }
        let (start, end) =
            crate::platform::client_buttons(cx.button_layout(), window.window_controls());
        Caption {
            start,
            end,
            maximized: window.is_maximized(),
        }
    }
}

impl Workspace {
    // `open` is a tab asked for by `kennel-desktop open`; it starts instead
    // of the tab that was active last time.
    pub fn new(
        kennel: Kennel,
        warning: Option<String>,
        prefs: Prefs,
        open: Option<Open>,
        listens: bool,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> Workspace {
        // Races whose lanes all finished before this run had their "all
        // done" toast then; resumed lanes count as finished at once.
        let kennel_races_done = kennel.finished_races().into_iter().collect();
        let quit = cx.on_app_quit(|this, cx| {
            this.keep_all_screens(cx);
            // Before the tabs stop, so their exits leave mid-turn.json
            // naming the turns this quit cuts off (ui/turns.rs).
            let saving = this.turns.quit();
            this.kennel.stop_all();
            this.save_prefs();
            writes::flush();
            // Left up, "kennel is still running" would outlive kennel in the
            // notification history.
            let note = std::mem::take(&mut this.running_note);
            let bus = this.bus.clone().filter(|_| note != 0);
            async move {
                if let Some(saving) = saving {
                    saving.await;
                }
                if let Some(bus) = bus {
                    let _ = notify::close(&bus, note).await;
                }
            }
        });
        let entity = cx.weak_entity();
        // Every key going down, ahead of every binding and its repeats too,
        // so "Start now" can tell a held key from a new press (WakeKey in
        // tabs.rs).
        let workspace = cx.weak_entity();
        let keys_down = cx.intercept_keystrokes(move |event, _, cx| {
            let key = &event.keystroke.key;
            let _ = workspace.update(cx, |this, _| {
                this.wake_key.went_down(key);
                if let Some(Overlay::Confirm(dialog)) = &mut this.overlay {
                    dialog.key_down(Instant::now());
                }
            });
        });
        let closed = cx.on_window_closed(move |cx, id| {
            let _ = entity.update(cx, |this, cx| this.window_closed(id, cx));
        });
        let welcome = Welcome::default();
        let keeper = Keeper::start(kennel.state_dir().to_path_buf());
        let kept = Self::listen_for_copies(keeper.kept.clone(), cx);
        let window_place = Saved::from_prefs(&prefs);
        let mut workspace = Workspace {
            kennel,
            overlay: None,
            rename: None,
            toasts: Toasts::default(),
            sidebar: SidebarState::new(prefs.sidebar_width, prefs.sidebar),
            selection: Selection::default(),
            list_focus: cx.focus_handle(),
            motion: Motion::new(window.gpu_specs().is_some_and(|g| g.is_software_emulated)),
            fx: Fx::new(),
            sessions: None,
            scanning: false,
            welcome,
            onboarding: Guide::new(),
            prefs,
            new_tab_folder: None,
            parked_env: None,
            new_tab_space: None,
            new_tab_account: None,
            found_accounts: None,
            finding_accounts: false,
            new_tab_exact: false,
            card_focus: cx.focus_handle(),
            overlay_focus: cx.focus_handle(),
            modal_focus: cx.focus_handle(),
            return_to: None,
            opened_from: None,
            returning: None,
            opened: 0,
            bus: None,
            shown: notify::Shown::default(),
            chimes: notify::Chimes::default(),
            running_note: 0,
            in_pane: None,
            panes: Default::default(),
            tray: false,
            mini: None,
            listens,
            meter: Meter::default(),
            tight: Default::default(),
            runaways: crate::runaway::Runaways::default(),
            branches: Branches::default(),
            changes: Changes::default(),
            ports: Default::default(),
            elsewhere: Elsewhere::default(),
            wake_looks: super::wake_look::WakeLooks::new(),
            quit_waits: Default::default(),
            usage: UsageState::default(),
            callers: Default::default(),
            watch: Watch::default(),
            help_filter: cx.new(|cx| InputState::new(window, cx).placeholder("Filter")),
            help_cursor: None,
            help_scroll: ScrollHandle::new(),
            next_task: None,
            raced: kennel_races_done,
            next_editor: None,
            wake_key: WakeKey::default(),
            prompts: Prompts::default(),
            resume: Resume::default(),
            turns: Turns::default(),
            minute: Minute::default(),
            reminder: Reminder::default(),
            attention: Attention::default(),
            awake: Awake::default(),
            screens: Screens::default(),
            glancing: Default::default(),
            look: None,
            editor_field: None,
            shelf: Shelf::default(),
            who_cache: Arc::default(),
            cut_left: Vec::new(),
            folders: Default::default(),
            asks: HashMap::new(),
            typed: false,
            answer_presses: Default::default(),
            waiting_offer: None,
            keeper,
            keeping: None,
            tripwire: Default::default(),
            tripping: None,
            receipts: HashMap::new(),
            undo_size: CopiesSize::Unknown,
            exclude_field: None,
            _kept: kept,
            window: None,
            title: String::new(),
            window_place,
            placing: None,
            front: true,
            more_button: Default::default(),
            title_inset: crate::platform::window::title_inset(window),
            caption: Caption::default(),
            title_press: Default::default(),
            ticker: None,
            looking: None,
            spin: None,
            halo_end: None,
            _clicks: Self::listen_for_clicks(cx),
            watching_window: Vec::new(),
            _closed: closed,
            _quit: quit,
            _keys_down: keys_down,
        };
        workspace.kennel.hide_asleep = workspace.prefs.hide_asleep;
        workspace.kennel.book = workspace.prefs.book();
        // Taken as there until the tray says otherwise, which it does at
        // once on a panel without one. So for the first frames there the
        // footer has no quit button, then gains it and the jump field
        // narrows. Starting from false would shift it on every panel with a
        // tray instead: ksni says when the host goes and comes back, but
        // never that one was there from the start.
        workspace.tray = workspace.prefs.tray;
        workspace.share_editor_setting(cx);
        cx.set_global(crate::terminal::PlainClick(workspace.prefs.plain_click));
        cx.set_global(workspace.prefs.option_as_meta);
        workspace.attach(window, cx);
        if let Some(warning) = warning {
            let home = format!("{}/", workspace.kennel.home.display());
            workspace.toast(warning.replace(&home, "~/"), true, cx);
        }
        workspace.say_key_problems(keys::take_problems(), cx);
        // Read before any tab starts, as the first report rewrites it.
        let left = workspace.kennel.take_mid_turn();
        workspace.cut_left = (left.iter())
            .map(|turn| (turn.provider, turn.session.clone()))
            .collect();
        // The first tab starts at the size of the pane it shows in, before
        // the first frame has measured it.
        let mode = workspace.sidebar_mode(window);
        workspace.measure_room(mode, None, window);
        match open {
            Some(open) => workspace.open_dir(open, window, cx),
            // After a look, as a wake: its program may have outlived a
            // crash, or you resumed its session in a terminal since.
            None if !workspace.kennel.tabs.is_empty() => {
                let active = workspace.kennel.tab().map(|tab| tab.id);
                let active: Vec<u64> = active.into_iter().collect();
                workspace.wake_looked(&active, By::Launch, window, cx)
            }
            None => {}
        }
        workspace.schedule_tick(cx);
        // With no tabs loaded, every saved screen would look unnamed.
        if workspace.kennel.tabs_loaded() {
            workspace.prune_screens(cx);
        }
        workspace.finish_restores(cx);
        workspace.focus_active(window, cx);
        workspace.offer_pick_up(cx);
        workspace.offer_continue(left, cx);
        #[cfg(debug_assertions)]
        workspace.demo(window, cx);
        workspace
    }

    // Brings the window up and runs `f` in it. When the window was closed
    // with tabs still running, a new one opens on this same workspace, so
    // the tabs, their scrollback, the active tab and the sidebar are all as
    // they were left.
    pub fn reveal(
        this: &Entity<Workspace>,
        cx: &mut App,
        f: impl FnOnce(&mut Workspace, &mut Window, &mut Context<Workspace>) + 'static,
    ) {
        let handle = match this.read(cx).window {
            Some(handle) => handle,
            None => {
                let saved = this.read(cx).window_place.clone();
                let options = window_options(placement::place(&saved, cx));
                let opened = cx.open_window(options, |window, cx| {
                    this.update(cx, |this, cx| {
                        this.attach(window, cx);
                        this.focus_active(window, cx);
                    });
                    this.clone()
                });
                match opened {
                    Ok(handle) => handle,
                    Err(err) => {
                        eprintln!("kennel-desktop: couldn't open a window: {err}");
                        return;
                    }
                }
            }
        };
        let _ = handle.update(cx, |this, window, cx| {
            // On Wayland GPUI makes its own activation token, which niri only
            // honors with debug { honor-xdg-activation-with-invalid-serial }.
            window.activate_window();
            f(this, window, cx);
        });
    }

    // Everything that belongs to one window, done again for each new one.
    pub(super) fn attach(&mut self, window: &mut Window, cx: &mut Context<Workspace>) {
        // window_place stays as saved until the window moves: one that
        // opened in the middle because its display was unplugged goes back
        // there next time, if it is plugged in again by then.
        self.window = window.window_handle().downcast();
        self.title.clear();
        theme::apply(&self.prefs, window.appearance(), cx);
        let appearance = cx.observe_window_appearance(window, |this, window, cx| {
            theme::apply(&this.prefs, window.appearance(), cx);
            cx.refresh_windows();
        });
        self.set_meter_visible(window.is_visible(), cx);
        let visibility = cx.observe_window_visibility(window, |this, visibility, _, cx| {
            this.set_meter_visible(visibility.is_visible(), cx);
        });
        let bounds = cx.observe_window_bounds(window, |this, window, cx| {
            this.window_place = Saved::of(window, cx, &this.window_place);
            this.save_place_soon(cx);
        });
        // A title bar the system draws follows the theme, picked or previewed,
        // and quiets its text while another window is in front.
        let title_bar = |window: &mut Window, cx: &mut App| {
            let t = theme::tokens(cx);
            let bar = crate::platform::TitleBar {
                dark: t.dark,
                caption: t.bg_chrome,
                text: if window.is_window_active() {
                    t.text_primary
                } else {
                    t.text_muted
                },
                border: t.window_edge(),
            };
            crate::platform::window::match_theme(window, bar);
        };
        title_bar(window, cx);
        let tint = cx
            .observe_global_in::<theme::Tokens>(window, move |_, window, cx| title_bar(window, cx));
        let activation = cx.observe_window_activation(window, move |this, window, cx| {
            title_bar(window, cx);
            this.hold_toasts(!window.is_window_active(), cx);
            if !window.is_window_active() {
                this.end_peek(cx);
                this.close_glance(cx);
                this.glancing.alt_up();
            } else {
                // Back from an editor, maybe with keys.json changed in it,
                // or from System Settings with the scroll bars or reduce
                // motion changed.
                this.reread_keys(cx);
                theme::sync_scrollbars(cx);
                crate::platform::reread_motion(cx);
                this.pick_up_on_return(window, cx);
                // Committed in another terminal, say.
                this.changes_in_sight(cx);
            }
            this.focus_changed(window.is_window_active(), cx);
            // The spinners stop or start again (sync_spin).
            cx.notify();
        });
        let lost = cx.on_focus_lost(window, |this, window, cx| this.keys_lost(window, cx));
        self.watching_window = vec![appearance, visibility, bounds, activation, tint, lost];
        // The observer only hears changes: a window that opens already
        // active would never end the time away the closed one started.
        self.focus_changed(window.is_window_active(), cx);
        let entity = cx.weak_entity();
        window.on_window_should_close(cx, move |window, cx| {
            entity
                .update(cx, |this, cx| this.should_close(window, cx))
                .unwrap_or(true)
        });
        // A session whose process quit while the window was closed opens
        // now (when_quits.rs).
        self.look_after_quits(cx);
        // Whatever it said is over now that the window is back.
        let note = std::mem::take(&mut self.running_note);
        if let (Some(bus), true) = (self.bus.clone(), note != 0) {
            cx.background_spawn(async move {
                let _ = notify::close(&bus, note).await;
            })
            .detach();
        }
    }

    fn window_closed(&mut self, id: WindowId, cx: &mut Context<Workspace>) {
        if self.mini_closed(id, cx) {
            return;
        }
        if self.window.is_none_or(|w| w.window_id() != id) {
            return;
        }
        self.window = None;
        self.watching_window.clear();
        self.attention.left(Instant::now());
        // Nothing is on screen to spin or animate.
        self.spin = None;
        self.set_meter_visible(false, cx);
        // Text inputs belong to the window they were made in, so a rename
        // is kept and dialogs close; the tabs themselves stay as they are.
        self.commit_rename(cx);
        self.drop_composer(cx);
        self.overlay = None;
        if self.look.take().is_some() {
            crate::images::release_full(cx);
        }
        self.new_tab_folder = None;
        self.new_tab_space = None;
        self.new_tab_account = None;
        self.new_tab_exact = false;
        for view in self.kennel.tabs.iter().filter_map(|t| t.view()) {
            view.update(cx, |view, cx| view.window_closed(cx));
        }
    }

    // Whether closing the window leaves kennel running instead of quitting.
    pub fn keeps_running(&self) -> bool {
        self.prefs.keep_running && self.kennel.running_count() > 0 && self.comes_back()
    }

    // Whether anything can show the window again once it is closed: a
    // second launch ringing the doorbell, or the tray. Without either, a
    // kennel left running with no window could only be ended from the task
    // manager, so closing asks to quit instead.
    fn comes_back(&self) -> bool {
        self.listens || self.tray
    }

    // `kennel-desktop quit`: quits at once when nothing runs, else brings
    // the window up with the question alt+q asks, `--force` or not
    // (Quit::decide), held like a tab's request (ConfirmDialog::asked). The
    // caller hears which first, while kennel is still there to say it.
    pub fn asked_to_quit(this: &Entity<Workspace>, quit: doorbell::Quit, cx: &mut App) {
        let running = this.read(cx).kennel.running_count();
        let decided = quit.decide(running);
        quit.answer(decided);
        if decided == Quitting::Now {
            cx.quit();
            return;
        }
        Workspace::reveal(this, cx, |this, window, cx| this.quit_asked(window, cx));
    }

    // The "quit kennel" button on the still-running note, which only shows
    // while the window is closed: the window comes back to ask, as the tray's
    // quit does.
    pub(super) fn quit_picked(&mut self, shown: u32, cx: &mut Context<Workspace>) {
        if shown == 0 || shown != self.running_note {
            return;
        }
        if self.kennel.running_count() == 0 {
            cx.quit();
            return;
        }
        self.in_window(cx, |this, window, cx| this.quit(&Quit, window, cx));
    }

    // What the tray says about itself: whether a panel hosts it.
    pub fn set_tray(&mut self, shown: bool, cx: &mut Context<Workspace>) {
        if self.tray != shown {
            self.tray = shown;
            cx.notify();
        }
    }

    // How to quit for good while the window is closed, for the settings.
    // The key is quit's last, ctrl+shift+q by default, the one other
    // terminals use.
    pub(super) fn how_to_quit(&self) -> String {
        if !self.comes_back() {
            return "Nothing here can bring the window back yet, so closing it asks to quit".into();
        }
        let key = keys::last("quit");
        let (tray, no_tray) = (notify::TRAY, notify::NO_TRAY);
        match (self.tray, key) {
            (true, Some(key)) => {
                format!("Open Kennel again to see them. Quit from the {tray} or with {key}.")
            }
            (true, None) => format!("Open Kennel again to see them. Quit from the {tray}."),
            (false, Some(key)) => format!(
                "Open Kennel again to see them. {no_tray}, so quit from the sidebar or {key}."
            ),
            (false, None) => {
                format!("Open Kennel again to see them. {no_tray}, so quit from the sidebar.")
            }
        }
    }

    // Runs `f` in the window once the current update is over, only if a
    // window is open: nothing a terminal does opens one by itself.
    pub(super) fn if_shown(
        &self,
        cx: &mut Context<Workspace>,
        f: impl FnOnce(&mut Workspace, &mut Window, &mut Context<Workspace>) + 'static,
    ) {
        if let Some(handle) = self.window {
            cx.defer(move |cx| {
                let _ = handle.update(cx, f);
            });
        }
    }

    // Like reveal, from inside an update of the workspace.
    pub(super) fn in_window(
        &self,
        cx: &mut Context<Workspace>,
        f: impl FnOnce(&mut Workspace, &mut Window, &mut Context<Workspace>) + 'static,
    ) {
        let this = cx.entity();
        cx.defer(move |cx| Workspace::reveal(&this, cx, f));
    }

    pub(super) fn has_window(&self) -> bool {
        self.window.is_some()
    }

    pub(super) fn window_handle(&self) -> Option<WindowHandle<Workspace>> {
        self.window
    }

    pub(super) fn window_active(&self, cx: &mut App) -> bool {
        self.window.and_then(|w| w.is_active(cx)).unwrap_or(false)
    }

    // A name is edited in its row, so a hidden sidebar floats out for a
    // rename and goes again when it ends, leaving your choice as it was.
    pub(super) fn sidebar_mode(&self, window: &Window) -> SidebarMode {
        if self.sidebar_hidden(window) {
            return match self.rename {
                Some(_) => SidebarMode::Floating,
                None => SidebarMode::Hidden,
            };
        }
        if docks(design(window.viewport_size().width), self.sidebar.width) {
            SidebarMode::Docked
        } else {
            SidebarMode::Floating
        }
    }

    // Hidden by alt+s, or by a narrow window when nothing pinned it.
    fn sidebar_hidden(&self, window: &Window) -> bool {
        let wide = docks(design(window.viewport_size().width), self.sidebar.width);
        matches!(
            (self.sidebar.pinned, wide),
            (Some(false), _) | (None, false)
        )
    }

    // Snaps or only fades instead of moving: when the system asks for
    // reduced motion, and when drawing on the cpu.
    pub(super) fn calm(&self, cx: &App) -> bool {
        self.motion.software || cx.reduce_motion()
    }

    // The thumb of segmented control `key` this frame, heading for segment
    // `chosen`. While it glides it asks for the next frame, and once it
    // rests it asks for none.
    pub(super) fn slide(
        &mut self,
        key: SlideKey,
        chosen: Option<usize>,
        window: &mut Window,
        cx: &Context<Workspace>,
    ) -> Slide {
        let calm = self.calm(cx);
        let at = self.fx.thumb(key, chosen, calm);
        if self.fx.thumbs_moving() {
            window.request_animation_frame();
        }
        let stops = self.fx.stops(key, cx);
        let ring = stops
            .iter()
            .position(|stop| stop.is_focused(window))
            .filter(|_| super::controls::ring_shows(window));
        Slide {
            key,
            chosen,
            at,
            laid: self.fx.laid.clone(),
            stops,
            ring,
            me: cx.entity_id(),
        }
    }

    // Keyboard focus goes to the active tab's terminal, or to the pane itself
    // when the tab shows a card, so Enter can wake it.
    pub(super) fn focus_active(&self, window: &mut Window, cx: &mut App) {
        if self.overlay.is_some() || self.rename.is_some() {
            return;
        }
        if let Some(look) = &self.look {
            window.focus(&look.focus_handle(), cx);
            return;
        }
        // The keys act on the selection while there is one; esc, a plain
        // click or a click in the pane gives them back.
        if !self.selection.is_empty() {
            window.focus(&self.list_focus, cx);
            return;
        }
        // An open composer keeps the keys while its tab is the one shown.
        if let Some(composer) = &self.prompts.composer
            && self.kennel.tab().is_some_and(|t| t.id == composer.tab)
        {
            let handle = composer.input.focus_handle(cx);
            window.focus(&handle, cx);
            return;
        }
        match self.kennel.tab().and_then(|t| t.view()) {
            Some(view) => {
                let handle = view.focus_handle(cx);
                window.focus(&handle, cx);
            }
            None => window.focus(&self.card_focus, cx),
        }
    }

    // Best effort: on the way out there is no window left to report a
    // failure in, and losing a setting costs little (Kennel::save_prefs).
    pub(super) fn save_prefs(&self) {
        let mut prefs = Prefs {
            sidebar_width: self.sidebar.width,
            sidebar: self.sidebar.pinned,
            hide_asleep: self.kennel.hide_asleep,
            accounts: self.kennel.book.added.clone(),
            default_account: self.kennel.book.new_tabs.clone(),
            // The next start offers what was worked on since (pick_up.rs).
            last_run: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .ok()
                .map(|d| d.as_secs()),
            ..self.prefs.clone()
        };
        self.window_place.write_to(&mut prefs);
        self.kennel.save_prefs(&prefs);
    }

    // A move or resize is saved once the window has held still for a
    // second, so a kennel that is killed still opens where it was. Quitting
    // saves it too (on_app_quit in new).
    pub(super) fn save_place_soon(&mut self, cx: &mut Context<Workspace>) {
        self.placing = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(1)).await;
            let _ = this.update(cx, |this, _| this.save_prefs());
        }));
    }

    // The settings every terminal shares, its font sized through the
    // interface size.
    pub(super) fn term_look(&self) -> crate::terminal::Look {
        crate::terminal::Look::of(&self.prefs, px(self.prefs.font_size()))
    }

    // Every running terminal takes the settings as they are now.
    pub(super) fn restyle_terminals(&mut self, cx: &mut Context<Workspace>) {
        let look = self.term_look();
        for view in self.kennel.tabs.iter().filter_map(|t| t.view()) {
            view.update(cx, |view, cx| view.set_look(look, cx));
        }
    }

    pub(super) fn save(&mut self, cx: &mut Context<Workspace>) {
        // Off the window's thread: tabs.json is saved on every tab switch.
        // A failure says so once, and so does saving working again.
        if let Some(told) = self.kennel.save_soon() {
            cx.spawn(async move |this, cx| {
                if let Ok(saved) = told.recv().await {
                    let _ = this.update(cx, |this, cx| this.saved(Saving::Tabs, saved, cx));
                }
            })
            .detach();
        }
        // Every move goes through here: dragged, moved by key or from the
        // menu, or out of a deleted folder.
        let text = match self.kennel.newly_off_account() {
            0 => return,
            1 => "1 tab moved to another account than its conversation's. Move it back to wake into it again.".to_string(),
            n => format!(
                "{n} tabs moved to another account than their conversations'. Move them back to wake into them again."
            ),
        };
        self.toast(text, false, cx);
    }

    // The next title refresh or codex lookup; nothing is scheduled while
    // there is nothing to look for, so an idle window never wakes up.
    pub(super) fn schedule_tick(&mut self, cx: &mut Context<Workspace>) {
        self.ticker = self.kennel.deadline().map(|at| {
            let wait = at.saturating_duration_since(Instant::now());
            cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(wait.max(Duration::from_millis(50)))
                    .await;
                let _ = this.update(cx, |this, cx| this.tick(cx));
            })
        });
    }

    // The lookups read transcripts, so they run in the background; the next
    // tick is scheduled once their results are in.
    fn tick(&mut self, cx: &mut Context<Workspace>) {
        if self.looking.is_some() {
            return;
        }
        let lookups = self.kennel.due(Instant::now());
        if lookups.is_empty() {
            self.schedule_tick(cx);
            return;
        }
        self.looking = Some(cx.spawn(async move |this, cx| {
            let found = cx.background_spawn(async move { lookups.look_up() }).await;
            let _ = this.update(cx, |this, cx| {
                this.looking = None;
                if this.kennel.learn(found, Instant::now()) {
                    this.refresh_links(cx);
                    this.save(cx);
                }
                this.schedule_tick(cx);
                cx.notify();
            });
        }));
    }

    // With tabs running, closing the window only closes the window, unless
    // the settings say otherwise: the agents keep working and kennel says
    // once that it is still there. alt+q is the way to stop everything.
    pub(super) fn should_close(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> bool {
        let running = self.kennel.running_count();
        if running == 0 || self.keeps_running() {
            // The window goes before the app's quit hook would run.
            self.save_prefs();
            if running > 0 {
                self.say_still_running(running, cx);
            }
            return true;
        }
        self.confirm(Confirm::Quit, window, cx);
        false
    }

    fn say_still_running(&mut self, running: usize, cx: &mut Context<Workspace>) {
        let Some(bus) = self.bus.clone() else {
            return;
        };
        let replaces = self.running_note;
        let body = notify::still_running(running, self.tray, keys::last("quit").as_deref());
        cx.spawn(async move |this, cx| {
            let shown = notify::show_with_quit(&bus, replaces, notify::STILL_RUNNING, &body);
            let Ok(id) = shown.await else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                if this.window.is_none() {
                    this.running_note = id;
                    return;
                }
                // The window came back before the server answered, so the
                // note is already out of date.
                cx.background_spawn(async move {
                    let _ = notify::close(&bus, id).await;
                })
                .detach();
            });
        })
        .detach();
    }

    pub(super) fn open_overlay(
        &mut self,
        mut overlay: Overlay,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        self.commit_rename(cx);
        self.end_preview(window, cx);
        if let Overlay::Menu(menu) = &mut overlay {
            self.read_earlier(menu, cx);
            menu.prompts = self.prefs.prompts.clone();
            menu.undo = self.prefs.undo;
            menu.brake_windows = menu
                .tab()
                .and_then(|id| self.kennel.by_id(id))
                .and_then(|tab| self.brake_windows(tab));
        }
        if matches!(overlay, Overlay::Settings(_)) {
            self.reload_agents(cx);
            self.reread_keys(cx);
        }
        self.opened += 1;
        self.fx.forget_thumbs();
        // The key sheet opens on an empty filter, ready to type into. A
        // fresh one each time, since an input belongs to the window it was
        // made in and the window may have been closed since.
        if matches!(overlay, Overlay::Help) {
            self.help_cursor = None;
            self.help_filter = cx.new(|cx| InputState::new(window, cx).placeholder("Filter"));
        }
        if self.overlay.is_none() {
            self.remember_keys(window, cx);
        }
        self.note_opener(&overlay, window, cx);
        if let Overlay::Agent(form) = &overlay {
            form.make_tab_stops(cx);
        }
        if let Overlay::Env(form) = &overlay {
            form.make_tab_stops(cx);
        }
        if let Overlay::NewTab(dialog) = &overlay {
            dialog.make_tab_stops(cx);
        }
        // Tab comes back round to it after the dialog's buttons.
        let focus = self.overlay_home(&overlay, cx).tab_stop(true);
        self.onboarding_saw(&overlay, cx);
        self.overlay = Some(overlay);
        window.focus(&focus, cx);
        cx.notify();
    }

    // What has the keys in an overlay when it opens: its input, or the
    // overlay itself for those with none.
    pub(super) fn overlay_home(&self, overlay: &Overlay, cx: &App) -> FocusHandle {
        match overlay {
            // Handing a session on, the brief is what to read and edit.
            Overlay::NewTab(dialog) => match &dialog.handoff {
                Some(handoff) => handoff.brief.focus_handle(cx),
                None => dialog.input.focus_handle(cx),
            },
            Overlay::Picker(picker) => picker.query.focus_handle(cx),
            Overlay::Switcher(switcher) => switcher.query.focus_handle(cx),
            Overlay::Agent(form) => form.focus(cx),
            Overlay::Env(form) => form.input.focus_handle(cx),
            Overlay::SetName(form) => form.input.focus_handle(cx),
            Overlay::Watch(form) => form.input.focus_handle(cx),
            Overlay::Prompt(form) => form.input.focus_handle(cx),
            Overlay::Settings(page) => page.focus(cx),
            Overlay::Help => self.help_filter.focus_handle(cx),
            Overlay::Confirm(_) | Overlay::Menu(_) | Overlay::Usage => self.overlay_focus.clone(),
            Overlay::Inbox(_)
            | Overlay::PickUp(_)
            | Overlay::Timeline(_)
            | Overlay::Spaces(_)
            | Overlay::Race(_)
            | Overlay::Accounts(_) => self.overlay_focus.clone(),
            Overlay::Library(library) => library.query.focus_handle(cx),
            // Showing a file's lines or the commits by session, it has no
            // field (who_wrote.rs).
            Overlay::Who(view) if view.look.is_some() || view.commits.is_some() => {
                self.overlay_focus.clone()
            }
            Overlay::Who(view) => view.query.focus_handle(cx),
        }
    }

    pub(super) fn close_overlay(&mut self, window: &mut Window, cx: &mut Context<Workspace>) {
        self.opened_from = None;
        self.returning = None;
        self.end_preview(window, cx);
        self.dismiss();
        self.new_tab_folder = None;
        self.new_tab_space = None;
        self.new_tab_account = None;
        self.new_tab_exact = false;
        self.focus_active(window, cx);
        self.give_keys_back(window, cx);
        cx.notify();
    }

    fn update_title(&mut self, window: &mut Window) {
        let k = &self.kennel;
        let space = (k.spaces.len() > 1).then(|| k.spaces[k.space].name.as_str());
        let title = window_title(k.tab().map(|tab| tab.name()).as_deref(), space);
        if title != self.title {
            window.set_window_title(&title);
            self.title = title;
        }
    }
}

// The tab's name first, as a document app names its document: where the
// taskbar, alt+tab or the overview cut a long title short, they cut off
// the app's name, not the tab's. With more than one workspace, the one on
// screen comes after the tab.
// The KENNEL_DEMO step that draws the window as if another app were in
// front. The demo steps exist only in debug builds (ui/demo.rs).
fn demo_front() -> bool {
    #[cfg(debug_assertions)]
    {
        super::demo::FRONT.load(std::sync::atomic::Ordering::Relaxed)
    }
    #[cfg(not(debug_assertions))]
    {
        false
    }
}

fn demo_background() -> bool {
    #[cfg(debug_assertions)]
    {
        super::demo::BACKGROUND.load(std::sync::atomic::Ordering::Relaxed)
    }
    #[cfg(not(debug_assertions))]
    {
        false
    }
}

fn window_title(tab: Option<&str>, space: Option<&str>) -> String {
    let parts: Vec<&str> = tab.into_iter().chain(space).chain(["Kennel"]).collect();
    parts.join(" — ")
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Workspace>) -> impl IntoElement {
        super::style::fit_rem(window);
        self.plan_meter();
        self.front = (window.is_window_active() || demo_front()) && !demo_background();
        super::controls::set_key_window(self.front);
        self.title_inset = crate::platform::window::title_inset(window);
        self.caption = Caption::of(window, cx);
        self.update_title(window);
        self.keep_selection(window, cx);
        self.return_to_opener(window, cx);
        self.sidebar.forget_finished_drag(cx);
        if !cx.has_active_drag() {
            self.kennel.held_row = None;
        }
        self.sidebar.resizing &= cx.has_active_drag();
        // A drag cancelled or let go outside the list folds what it opened.
        if self.sidebar.drag.is_none() && self.fold_sprung(None) {
            self.save(cx);
        }
        let t = theme::tokens(cx).clone();
        let mode = self.sidebar_mode(window);
        let drawn = self.animate(mode, window, cx);
        self.sync_spin(mode, cx);
        super::marks::hold_still(self.calm(cx) || self.spin.is_none());
        // The logos this frame asks for in their colors are made off it,
        // and the window drawn again once they are (logos::image).
        cx.defer_in(window, |_, _, cx| {
            if let Some(asked) = super::logos::take_asked() {
                cx.spawn(async move |this, cx| {
                    let making = cx
                        .background_executor()
                        .spawn(async move { super::logos::make(asked) });
                    let made = making.await;
                    let _ = this.update(cx, |_, cx| {
                        super::logos::keep(made);
                        cx.notify();
                    });
                })
                .detach();
            }
        });
        self.sync_halo(cx);
        self.sync_minute(cx);
        let strip = match drawn {
            SidebarMode::Hidden => None,
            _ => self.render_space_strip(window, cx),
        };
        let sidebar = (drawn != SidebarMode::Hidden).then(|| self.render_sidebar(drawn, strip, cx));
        if sidebar.is_none() {
            self.sidebar.list.set(None);
        }
        let (docked, floating) = match drawn {
            SidebarMode::Floating => (None, sidebar.map(|s| self.float(s, &t, cx))),
            _ => (sidebar, None),
        };
        // While the docked sidebar slides the pane takes its final width at
        // once and slides along, clipped by the window. Resizing it every
        // frame would resize the terminal every frame, and each resize makes
        // the program in it redraw.
        let pane_width = (drawn == SidebarMode::Docked && !self.motion.sidebar.is_settled())
            .then(|| self.area_width(mode, window));
        let mut root = div()
            .id("kennel")
            .key_context(CONTEXT)
            .relative()
            .flex()
            .size_full()
            .overflow_hidden()
            // The chrome: the sidebar lies flat on it and the panes' island
            // stands on it (chrome::island).
            .bg(t.bg_chrome)
            .font_family(cx.theme().font_family.clone())
            .typ(Type::Body)
            .text_color(t.text_primary)
            .on_drag_move(
                cx.listener(|this, e: &DragMoveEvent<ResizeSidebar>, window, cx| {
                    // Docked, it stops where the pane would get too narrow,
                    // instead of jumping out of the window mid-drag. Its
                    // handle is the gap after it, held at its middle.
                    let docked = this.sidebar_mode(window) == SidebarMode::Docked;
                    let room = design(window.viewport_size().width) - super::chrome::across(None);
                    let most = docked.then_some((room - MIN_PANE).floor());
                    let at = design(e.event.position.x - e.bounds.left());
                    let grip = if docked { ISLAND_GAP / 2. } else { 0. };
                    this.sidebar.resizing = true;
                    this.sidebar.resize_to(at - grip, most);
                    cx.notify();
                }),
            )
            .on_drag_move(cx.listener(
                |this, e: &DragMoveEvent<super::panes::ResizePane>, _, cx| {
                    this.drag_pane_line(e, cx)
                },
            ))
            // A tab or pane held anywhere: over the list, the panes or
            // neither (panes.rs). This runs before the list's own handler.
            .on_drag_move(cx.listener(|this, e: &DragMoveEvent<DragTab>, window, cx| {
                super::controls::grabbing(window, cx);
                let Some(tabs) = this.sidebar.drag.as_ref().map(|d| d.tabs.clone()) else {
                    return;
                };
                this.held_moved(tabs, false, e.event.position, e.bounds, window, cx);
                this.reopen_under_drag(window, cx);
            }))
            .on_drag_move(cx.listener(
                |this, e: &DragMoveEvent<super::panes::DragPane>, window, cx| {
                    super::controls::grabbing(window, cx);
                    let id = e.drag(cx).0;
                    this.held_moved(vec![id], true, e.event.position, e.bounds, window, cx);
                },
            ));
        // Session titles and tab names can hold emoji; draw them in color.
        root.text_style().font_fallbacks = Some(FontFallbacks::from_fonts(vec![
            crate::assets::EMOJI_FAMILY.to_string(),
        ]));
        // Toasts sit at the bottom left over everything but dialogs: above
        // the sidebar's footer and usage meter while it shows, else near the
        // window's edge.
        // Over the docked sidebar they keep inside it, clear of the pane.
        // The Settings page covers the window, so there they go above it,
        // inside its nav, which has nothing at its foot.
        let settings = matches!(self.overlay, Some(Overlay::Settings(_)));
        let mut toast = self.render_toasts(&t, window, cx).map(|stack| {
            let bottom = match drawn {
                _ if settings => px(TOASTS_FOOT),
                SidebarMode::Hidden => px(TOASTS_FOOT),
                _ => px(FOOTER + TOASTS_INSET + self.meter_height()) + self.corner_height(),
            };
            let width = match drawn {
                _ if settings => px(TOASTS_WIDTH.min(super::settings::NAV - 2. * TOASTS_INSET)),
                SidebarMode::Docked => px(TOASTS_WIDTH.min(self.sidebar.width - 2. * TOASTS_INSET)),
                _ => px(TOASTS_WIDTH),
            };
            div()
                .absolute()
                .left(px(TOASTS_INSET))
                .bottom(bottom)
                .w(width)
                .max_w(window.viewport_size().width - px(2. * TOASTS_INSET))
                .child(stack)
        });
        // Over the panes' island, right of a docked sidebar.
        let beside = (drawn == SidebarMode::Docked).then_some(self.sidebar.width);
        let glance_left = px(super::chrome::island_left(beside));
        self.forget_hidden_row(drawn != SidebarMode::Hidden, cx);
        let glance = self.render_glance(glance_left, window, cx);
        let root = self.watch_lessons(root, window, cx);
        let root = super::chrome::watch_title_press(root, cx);
        let panes = self.render_panes(mode, pane_width, window, cx);
        let csd = matches!(window.window_decorations(), Decorations::Client { .. });
        let title_bar = csd || self.title_inset > Pixels::ZERO;
        let island = super::chrome::island(
            panes,
            drawn == SidebarMode::Docked,
            pane_width,
            title_bar,
            &t,
            cx,
        );
        let content = self
            .register_actions(root, cx)
            .children(docked)
            .child(island)
            .children(floating)
            .children(glance)
            .children(self.render_held_chip(&t))
            .children(if settings { None } else { toast.take() })
            .children(self.render_quicklook(window, cx))
            .children(self.render_overlay(window, cx))
            .children(toast);
        // Where the compositor leaves the frame to kennel, a dialog's edge
        // goes round the window, with a short shadow that fits the margin.
        let look = crate::platform::FrameLook {
            edge: t.border_float,
            shadow: t.window_shadow(),
        };
        crate::platform::window::frame(window, look, content.into_any_element())
    }
}

impl Workspace {
    // ctrl (cmd on a Mac) pressed or let go alone: the pane under the
    // pointer looks again at what it rests on. Only the focused pane hears
    // the key itself, and the pointer may be over another one.
    fn modifiers_over_panes(&mut self, mods: Modifiers, cx: &mut Context<Workspace>) {
        let views: Vec<_> = (0..self.kennel.tabs.len())
            .filter(|&i| self.kennel.in_sight(i))
            .filter_map(|i| self.kennel.tabs[i].view().cloned())
            .collect();
        for view in views {
            view.update(cx, |view, cx| view.modifiers_changed(mods, cx));
        }
    }

    // Moves every spring on to this frame and lays the rows out. Returns how
    // the sidebar is drawn: as `mode`, or while it slides out, the way it
    // was shown.
    fn animate(&mut self, mode: SidebarMode, window: &mut Window, cx: &App) -> SidebarMode {
        let calm = self.calm(cx);
        let shown = mode != SidebarMode::Hidden;
        let dt = self.motion.tick();
        self.fx.step(dt, Instant::now(), calm);
        // After the step, so a workspace that just came on screen is drawn
        // from the start of its slide.
        self.watch_space(calm);
        self.screens.step(dt);
        self.onboarding.step(dt, Instant::now(), calm);
        self.motion.slide(shown, self.sidebar.pinned, calm);
        if shown {
            self.motion.shown_as = mode;
        }
        let drawn = if !shown && self.motion.sidebar.value > 0. {
            self.motion.shown_as
        } else {
            mode
        };
        if drawn == SidebarMode::Hidden {
            self.motion.rows.pause();
            self.motion.elsewhere.pause();
        } else {
            self.lay_out_rows(calm);
            self.lay_out_elsewhere(calm);
        }
        self.elsewhere.drawn(drawn != SidebarMode::Hidden);
        if self.motion.moving()
            || self.fx.moving()
            || self.screens.moving()
            || self.onboarding.moving()
        {
            window.request_animation_frame();
        } else {
            self.motion.rest();
        }
        drawn
    }

    // Whether a spinner is on screen: a tab working or starting in a list or
    // pane, a palette busy finding sessions, or undo's timeline reading,
    // comparing or restoring.
    fn spin_wanted(&self, mode: SidebarMode) -> bool {
        let spins = |tab: &Tab| Shape::of(tab).spins();
        let picker_busy = match &self.overlay {
            Some(Overlay::Picker(picker)) => self.scanning || picker.searching(),
            Some(Overlay::Library(library)) => self.scanning || library.busy(),
            Some(Overlay::Who(view)) => view.busy(),
            Some(Overlay::Timeline(timeline)) => timeline.busy(),
            _ => false,
        };
        // The switcher lists every tab with its mark, like the sidebar, and
        // the picker and the library mark the sessions open in one.
        // The sidebar lists only the workspace on screen's tabs.
        let every = matches!(
            self.overlay,
            Some(Overlay::Switcher(_) | Overlay::Picker(_) | Overlay::Library(_))
        );
        let k = &self.kennel;
        // The sidebar counts only the rows scrolled into sight, so a long
        // list with its busy tabs out of view rests.
        let listed_spins = match every {
            true => k.tabs.iter().any(spins),
            false => mode != SidebarMode::Hidden && self.spins_in_sidebar(spins),
        };
        let listed = mode != SidebarMode::Hidden || every;
        // Every tab you can see, in each pane of a split that is drawn.
        let on_screen = self.kennel.tabs_in_sight();
        picker_busy
            || self.toast_spins()
            || on_screen.iter().any(|t| spins(t))
            // The "Starting" badge over a waking tab's last screen.
            || on_screen.iter().any(|t| self.held_screen(t.id).is_some())
            || (listed && listed_spins)
    }

    // Redraws for the next spinner step while one is on screen, and stops
    // as soon as none is.
    fn sync_spin(&mut self, mode: SidebarMode, cx: &mut Context<Workspace>) {
        // While another app is in front the spinners hold still: each step
        // redraws the whole window, which a window you aren't using doesn't
        // need many times a second. Nor do they turn with reduced motion or
        // on the cpu, where each step is a whole window drawn without a GPU
        // (marks::hold_still).
        // `front` was read off the window this frame (render): the handle
        // behind window_active can't be read while the window draws, and
        // would always say it isn't in front.
        let visible = !self.calm(cx) && self.front && self.spin_wanted(mode);
        if visible == self.spin.is_some() {
            return;
        }
        self.spin = visible.then(|| {
            cx.spawn(async |this, cx| {
                loop {
                    cx.background_executor()
                        .timer(super::marks::next_step_in())
                        .await;
                    if this.update(cx, |_, cx| cx.notify()).is_err() {
                        break;
                    }
                }
            })
        });
    }

    // Under calm a waiting halo holds still and asks for no frames
    // (Fx::moving), so one wake-up redraws the window when it is over.
    fn sync_halo(&mut self, cx: &mut Context<Workspace>) {
        let Some(ends) = self.fx.still_halo_ends() else {
            self.halo_end = None;
            return;
        };
        let now = Instant::now();
        if self
            .halo_end
            .as_ref()
            .is_some_and(|(due, _)| *due == ends && ends > now)
        {
            return;
        }
        let task = cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(ends.saturating_duration_since(now))
                .await;
            this.update(cx, |_, cx| cx.notify()).ok();
        });
        self.halo_end = Some((ends, task));
    }

    // The sidebar forced open over the pane, with a scrim that closes it.
    fn float(
        &self,
        sidebar: AnyElement,
        t: &theme::Tokens,
        cx: &mut Context<Workspace>,
    ) -> AnyElement {
        div()
            .absolute()
            .inset_0()
            .child(
                div()
                    .id("sidebar-scrim")
                    .absolute()
                    .inset_0()
                    .opacity(self.motion.sidebar.value)
                    .bg(t.bg_scrim)
                    // On its way out it already lets clicks through, and
                    // does not take them itself: a click on the pane then
                    // must not undo the hide you just asked for.
                    .when(self.motion.sidebar.target() > 0., |el| {
                        el.occlude().on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, window, cx| {
                                // Out only for a rename, it takes the
                                // rename with it and changes nothing else.
                                if !this.sidebar_hidden(window) {
                                    this.sidebar.pinned = None;
                                }
                                if this.rename.is_some() {
                                    this.commit_rename(cx);
                                    this.focus_active(window, cx);
                                }
                                cx.notify();
                            }),
                        )
                    }),
            )
            .child(sidebar)
            .into_any_element()
    }

    fn register_actions(&self, root: Stateful<Div>, cx: &mut Context<Workspace>) -> Stateful<Div> {
        // The commands that open something or move away are there only
        // while nothing holds the keys (commands.rs, Stance), so the Mac's
        // menu bar shows them grey under a form or a question.
        let live = self.commands_live();
        root.when(live, |root| {
            root.on_action(cx.listener(Self::new_tab))
                .on_action(cx.listener(Self::reopen_tab))
                .on_action(cx.listener(Self::open_session))
                .on_action(cx.listener(Self::quick_switch))
                .on_action(cx.listener(Self::next_tab))
                .on_action(cx.listener(Self::prev_tab))
                .on_action(cx.listener(Self::close_tab))
                .on_action(cx.listener(Self::help))
                .on_action(cx.listener(Self::new_folder))
                .on_action(cx.listener(Self::settings))
                .on_action(cx.listener(Self::show_usage))
                .on_action(cx.listener(Self::show_inbox))
                .on_action(cx.listener(Self::open_library))
                .on_action(cx.listener(Self::who_wrote))
                .on_action(cx.listener(Self::split_pane))
                .on_action(cx.listener(Self::show_workspaces))
                .on_action(cx.listener(Self::switch_account_key))
                .on_action(cx.listener(Self::saved_prompts))
        })
        // And those with nothing to act on are not there either: without
        // them the key goes on to the program in the tab, as their
        // handlers would send it.
        .when(live && self.kennel.tab().is_some(), |root| {
            root.on_action(cx.listener(Self::show_timeline))
        })
        .when(live && self.kennel.places() > 1, |root| {
            root.on_action(cx.listener(Self::zoom_pane))
        })
        .when(live && self.kennel.spaces.len() > 1, |root| {
            root.on_action(cx.listener(Self::next_workspace))
                .on_action(cx.listener(Self::prev_workspace))
        })
        .on_action(cx.listener(Self::needs_you))
        .on_action(cx.listener(Self::select_tab))
        .on_action(cx.listener(Self::move_down))
        .on_action(cx.listener(Self::move_up))
        .on_action(cx.listener(Self::rename_tab))
        .on_action(cx.listener(Self::sleep_tab))
        .on_action(cx.listener(Self::sleep_idle))
        .on_action(cx.listener(Self::wake_tab))
        // Before any handler, so a key let go always counts (WakeKey
        // in tabs.rs).
        .capture_key_up(
            cx.listener(|this, e: &KeyUpEvent, _, _| this.wake_key.went_up(&e.keystroke.key)),
        )
        .on_action(cx.listener(Self::toggle_sidebar))
        .on_action(cx.listener(Self::toggle_full_screen))
        .on_action(cx.listener(Self::hide_sleeping))
        .on_action(cx.listener(Self::quit))
        .on_action(cx.listener(Self::close_window))
        .on_action(cx.listener(Self::zoom_in))
        .on_action(cx.listener(Self::zoom_out))
        .on_action(cx.listener(Self::zoom_reset))
        .on_action(cx.listener(Self::interface_bigger))
        .on_action(cx.listener(Self::interface_smaller))
        .on_action(cx.listener(Self::interface_reset))
        .on_action(cx.listener(Self::queue_message))
        .on_action(cx.listener(Self::hand_off_key))
        .on_action(cx.listener(Self::look_at_images))
        .on_action(cx.listener(Self::peek_tab))
        .on_action(cx.listener(Self::up))
        .on_action(cx.listener(Self::down))
        .on_action(cx.listener(Self::page_up))
        .on_action(cx.listener(Self::page_down))
        .on_action(cx.listener(Self::complete))
        .on_action(cx.listener(Self::back))
        .on_action(cx.listener(Self::focus_controls))
        .on_action(cx.listener(Self::next_control))
        .on_action(cx.listener(Self::prev_control))
        .on_action(cx.listener(Self::leave_control))
        .on_action(cx.listener(Self::submit))
        .on_action(cx.listener(Self::cancel))
        .on_action(cx.listener(Self::prev))
        .on_action(cx.listener(Self::next))
        .on_action(cx.listener(Self::yes))
        .on_action(cx.listener(Self::no))
        .on_action(cx.listener(Self::toggle_worktree))
        .on_action(cx.listener(Self::toggle_race))
        .on_action(cx.listener(Self::compare_race))
        .on_action(cx.listener(Self::tick_race))
        .on_action(cx.listener(Self::keep_race_lane))
        .on_action(cx.listener(Self::mark_all_read))
        .on_action(cx.listener(Self::snooze_selected))
        .on_action(cx.listener(Self::snooze_tab))
        .on_action(cx.listener(Self::note_tab))
        .on_action(cx.listener(Self::watch_tab))
        .on_action(cx.listener(Self::copy_answer))
        .on_action(cx.listener(Self::copy_receipt))
        .on_action(cx.listener(Self::open_in_editor))
        .on_action(cx.listener(Self::pick_sessions))
        .on_action(cx.listener(Self::close_pane))
        .on_action(cx.listener(Self::focus_pane_left))
        .on_action(cx.listener(Self::focus_pane_right))
        .on_action(cx.listener(Self::focus_pane_up))
        .on_action(cx.listener(Self::focus_pane_down))
        .on_action(cx.listener(Self::pick_workspace))
        .on_action(cx.listener(Self::new_workspace_key))
        .on_action(cx.listener(Self::rename_workspace_key))
        .on_action(cx.listener(Self::workspace_account_key))
        .on_action(cx.listener(Self::delete_workspace_key))
        .on_action(cx.listener(Self::workspace_up))
        .on_action(cx.listener(Self::workspace_down))
        .capture_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| {
            if e.keystroke.key == "escape" && this.sidebar.cancel_drag(window, cx) {
                cx.stop_propagation();
                cx.notify();
            }
        }))
        // Only while the list has the keys: in a terminal esc is the
        // program's, and in a dialog the dialog's.
        .capture_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| {
            let plain = !e.keystroke.modifiers.modified();
            if e.keystroke.key == "escape"
                && plain
                && this.list_focus.is_focused(window)
                && this.clear_selection(cx)
            {
                this.focus_active(window, cx);
                cx.stop_propagation();
            }
        }))
        .on_modifiers_changed(cx.listener(|this, e: &ModifiersChangedEvent, window, cx| {
            this.peek_modifiers(e.modifiers, window, cx);
            this.glance_modifiers(e.modifiers, window, cx);
            this.modifiers_over_panes(e.modifiers, cx);
        }))
        // The peek key, sent on by peek_tab to tell a press from a
        // repeat; it never reaches the terminal.
        .capture_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| {
            if this.step_on_press(e, window, cx) {
                cx.stop_propagation();
            }
        }))
        .capture_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| {
            this.typed = true;
            this.saw_input();
            this.end_peek(cx);
            this.pick_up_early_key(e, window, cx);
        }))
        // Not heard while a dialog is up: its scrim blocks the mouse
        // from everything behind it. A confirm hears its presses itself
        // (confirm::every_press).
        .capture_any_mouse_down(cx.listener(|this, _, _, cx| {
            this.saw_input();
            this.end_peek(cx);
            this.close_glance(cx);
        }))
        .on_mouse_move(cx.listener(|this, _, _, cx| this.end_peek(cx)))
        .on_scroll_wheel(cx.listener(|this, _, _, cx| this.end_peek(cx)))
    }
}

// Docks only when the window is wide and the pane still keeps MIN_PANE
// beside the sidebar (and the island's gaps), in design pixels.
fn docks(window: f32, sidebar: f32) -> bool {
    window >= AUTO_SIDEBAR && window - super::chrome::across(Some(sidebar)) >= MIN_PANE
}

#[cfg(test)]
mod tests {
    use super::super::headless::Headless;
    use super::{docks, window_title};

    #[test]
    fn the_sidebar_docks_only_while_the_pane_keeps_its_room() {
        assert!(!docks(760., 420.));
        assert!(docks(760., 264.));
        assert!(docks(720., 200.));
        assert!(!docks(719., 200.));
        assert!(docks(1200., 420.));
    }

    // A tab starting wants its spinner turning, but a window that isn't in
    // front runs no spinner timer, so its glyph holds still: a redraw for
    // other output must not jump it to a new angle. Reduced motion holds it
    // too. (A test window is never in front, so the timer itself can't
    // start.)
    #[test]
    fn spinners_hold_still_with_reduced_motion() {
        let mut h = Headless::new();
        let spec: kennel::state::TabSpec =
            serde_json::from_str(r#"{"cwd":"/","provider":"shell","session":null}"#).unwrap();
        h.window.update(|this, _, _| {
            this.kennel.insert(spec, None);
        });
        h.steps("hold");
        let mode = super::SidebarMode::Docked;
        assert!(h.read(|this, _, _| this.spin_wanted(mode)));
        assert!(h.read(|this, _, _| this.spin.is_none()));
        assert!(super::super::marks::still());
        h.window.update(|_, _, cx| cx.set_reduce_motion(true));
        h.window.draw();
        assert!(super::super::marks::still());
        assert!(h.read(|this, _, _| this.spin.is_none()));
    }

    #[test]
    fn the_window_title_names_the_tab_before_kennel() {
        assert_eq!(
            window_title(Some("api server"), None),
            "api server — Kennel"
        );
        assert_eq!(window_title(None, None), "Kennel");
    }

    #[test]
    fn with_workspaces_the_title_names_the_one_on_screen_after_the_tab() {
        assert_eq!(
            window_title(Some("api"), Some("Client work")),
            "api — Client work — Kennel"
        );
        assert_eq!(window_title(None, Some("Side")), "Side — Kennel");
    }
}
