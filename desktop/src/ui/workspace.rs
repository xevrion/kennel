use std::time::{Duration, Instant};

use gpui_kit::component::ActiveTheme;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use kennel::sessions::Session;

use super::confirm::ConfirmDialog;
use super::marks::{SPIN_STEP, Shape};
use super::menu::Menu;
use super::motion::Motion;
use super::new_tab::NewTab;
use super::picker::Picker;
use super::sidebar::{ResizeSidebar, SidebarState};
use super::switcher::Switcher;
use super::tab_row::Rename;
use super::theme;
use super::toasts::Toast;
use crate::actions::CONTEXT;
use crate::app::{Confirm, Kennel, Tab};
use crate::notify;
use crate::prefs::{self, Prefs};

// Below this window width the sidebar hides itself unless alt+s forces it back.
const AUTO_SIDEBAR: Pixels = px(720.);

pub enum Overlay {
    NewTab(NewTab),
    Picker(Picker),
    Switcher(Switcher),
    Confirm(ConfirmDialog),
    Help,
    Menu(Menu),
    Settings,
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
    pub(super) toast: Option<Toast>,
    pub(super) sidebar: SidebarState,
    pub(super) motion: Motion,
    pub(super) sessions: Option<Vec<Session>>,
    pub(super) scanning: bool,
    // The settings page's values; the sidebar width and window size live in
    // `sidebar` and `window_size` and join them when saved.
    pub(super) prefs: Prefs,
    // The folder a new tab dialog was opened from, by its + button.
    pub(super) new_tab_folder: Option<String>,
    // Holds focus while the active tab shows a card instead of a terminal.
    pub(super) card_focus: FocusHandle,
    // Holds focus for the overlays that have no input of their own.
    pub(super) overlay_focus: FocusHandle,
    // Counts overlays opened, so each one replays its fade.
    pub(super) opened: u64,
    // The session bus for desktop notifications, once connected; None if
    // there is no bus to reach.
    pub(super) bus: Option<zbus::Connection>,
    pub(super) shown: notify::Shown,
    title: String,
    window_size: Size<Pixels>,
    ticker: Option<Task<()>>,
    looking: Option<Task<()>>,
    spin: Option<Task<()>>,
    _clicks: Task<()>,
    _appearance: Subscription,
    _bounds: Subscription,
    _quit: Subscription,
}

impl Workspace {
    pub fn new(
        kennel: Kennel,
        warning: Option<String>,
        prefs: Prefs,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> Workspace {
        theme::choose(prefs.theme, window.appearance(), cx);
        let appearance = cx.observe_window_appearance(window, |this, window, cx| {
            theme::choose(this.prefs.theme, window.appearance(), cx);
            cx.notify();
        });
        let bounds = cx.observe_window_bounds(window, |this, window, _| {
            this.window_size = window.bounds().size;
        });
        let quit = cx.on_app_quit(|this, _| {
            this.kennel.stop_all();
            this.save_prefs();
            async {}
        });
        let entity = cx.entity().downgrade();
        window.on_window_should_close(cx, move |window, cx| {
            entity
                .update(cx, |this, cx| this.should_close(window, cx))
                .unwrap_or(true)
        });
        let mut workspace = Workspace {
            kennel,
            overlay: None,
            rename: None,
            toast: None,
            sidebar: SidebarState::new(px(prefs.sidebar_width), prefs.sidebar),
            motion: Motion::new(window.gpu_specs().is_some_and(|g| g.is_software_emulated)),
            sessions: None,
            scanning: false,
            prefs,
            new_tab_folder: None,
            card_focus: cx.focus_handle(),
            overlay_focus: cx.focus_handle(),
            opened: 0,
            bus: None,
            shown: notify::Shown::default(),
            title: String::new(),
            window_size: window.bounds().size,
            ticker: None,
            looking: None,
            spin: None,
            _clicks: Self::listen_for_clicks(window, cx),
            _appearance: appearance,
            _bounds: bounds,
            _quit: quit,
        };
        if let Some(warning) = warning {
            let home = format!("{}/", workspace.kennel.home.display());
            workspace.toast(warning.replace(&home, "~/"), true, cx);
        }
        if !workspace.kennel.tabs.is_empty() {
            workspace.start(workspace.kennel.active, false, window, cx);
        }
        workspace.schedule_tick(cx);
        workspace.focus_active(window, cx);
        #[cfg(debug_assertions)]
        workspace.demo(window, cx);
        workspace
    }

    pub(super) fn sidebar_mode(&self, window: &Window) -> SidebarMode {
        let wide = window.viewport_size().width >= AUTO_SIDEBAR;
        match (self.sidebar.pinned, wide) {
            (Some(false), _) | (None, false) => SidebarMode::Hidden,
            (Some(true), false) => SidebarMode::Floating,
            (_, true) => SidebarMode::Docked,
        }
    }

    // Snaps or only fades instead of moving: when the system asks for
    // reduced motion, and when drawing on the cpu.
    pub(super) fn calm(&self, cx: &App) -> bool {
        self.motion.software || cx.reduce_motion()
    }

    // Keyboard focus goes to the active tab's terminal, or to the pane itself
    // when the tab shows a card, so Enter can wake it.
    pub(super) fn focus_active(&self, window: &mut Window, cx: &mut App) {
        if self.overlay.is_some() || self.rename.is_some() {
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
    // failure in, and losing a setting costs little.
    pub(super) fn save_prefs(&self) {
        let prefs = Prefs {
            sidebar_width: self.sidebar.width.into(),
            sidebar: self.sidebar.pinned,
            window_width: self.window_size.width.into(),
            window_height: self.window_size.height.into(),
            ..self.prefs
        };
        let _ = prefs::save(self.kennel.state_dir(), &prefs);
    }

    pub(super) fn font_size(&self) -> Pixels {
        px(self.prefs.font_size())
    }

    pub(super) fn save(&mut self, cx: &mut Context<Workspace>) {
        if let Err(err) = self.kennel.save() {
            self.toast(format!("could not save tabs: {err}"), true, cx);
        }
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
                    this.save(cx);
                }
                this.schedule_tick(cx);
                cx.notify();
            });
        }));
    }

    fn should_close(&mut self, window: &mut Window, cx: &mut Context<Workspace>) -> bool {
        if self.kennel.running_count() == 0 {
            // The window goes before the app's quit hook would run.
            self.save_prefs();
            return true;
        }
        self.confirm(Confirm::Quit, window, cx);
        false
    }

    pub(super) fn open_overlay(
        &mut self,
        overlay: Overlay,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        self.commit_rename(cx);
        self.opened += 1;
        let focus = match &overlay {
            Overlay::NewTab(dialog) => dialog.input.focus_handle(cx),
            Overlay::Picker(picker) => picker.query.focus_handle(cx),
            Overlay::Switcher(switcher) => switcher.query.focus_handle(cx),
            Overlay::Confirm(_) | Overlay::Help | Overlay::Menu(_) | Overlay::Settings => {
                self.overlay_focus.clone()
            }
        };
        self.overlay = Some(overlay);
        window.focus(&focus, cx);
        cx.notify();
    }

    pub(super) fn close_overlay(&mut self, window: &mut Window, cx: &mut Context<Workspace>) {
        self.overlay = None;
        self.new_tab_folder = None;
        self.focus_active(window, cx);
        cx.notify();
    }

    fn update_title(&mut self, window: &mut Window) {
        let title = match self.kennel.tab() {
            Some(tab) => format!("kennel · {}", tab.name()),
            None => "kennel".to_string(),
        };
        if title != self.title {
            window.set_window_title(&title);
            self.title = title;
        }
    }
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Workspace>) -> impl IntoElement {
        self.update_title(window);
        self.sidebar.forget_finished_drag(cx);
        let t = theme::tokens(cx).clone();
        let mode = self.sidebar_mode(window);
        let drawn = self.animate(mode, window, cx);
        self.sync_spin(mode, cx);
        let sidebar = (drawn != SidebarMode::Hidden).then(|| self.render_sidebar(drawn, cx));
        let (docked, floating) = match drawn {
            SidebarMode::Floating => (None, sidebar.map(|s| self.float(s, &t, cx))),
            _ => (sidebar, None),
        };
        // While the docked sidebar slides the pane takes its final width at
        // once and slides along, clipped by the window. Resizing it every
        // frame would resize the terminal every frame, and each resize makes
        // the program in it redraw.
        let pane_width = (drawn == SidebarMode::Docked && !self.motion.sidebar.is_settled())
            .then(|| self.pane_width(mode, window));
        let mut root = div()
            .id("kennel")
            .key_context(CONTEXT)
            .relative()
            .flex()
            .size_full()
            .overflow_hidden()
            .bg(t.bg_pane)
            .font_family(cx.theme().font_family.clone())
            .text_size(px(13.))
            .line_height(px(18.))
            .text_color(t.text_primary)
            .on_drag_move(
                cx.listener(|this, e: &DragMoveEvent<ResizeSidebar>, _, cx| {
                    this.sidebar.resize_to(e.event.position.x - e.bounds.left());
                    cx.notify();
                }),
            );
        // Session titles and tab names can hold emoji; draw them in color.
        root.text_style().font_fallbacks = Some(FontFallbacks::from_fonts(vec![
            crate::assets::EMOJI_FAMILY.to_string(),
        ]));
        self.register_actions(root, cx)
            .children(docked)
            .child(self.render_pane(mode, pane_width, window, cx))
            .children(floating)
            .children(self.render_overlay(window, cx))
    }
}

impl Workspace {
    // Moves every spring on to this frame and lays the rows out. Returns how
    // the sidebar is drawn: as `mode`, or while it slides out, the way it
    // was shown.
    fn animate(&mut self, mode: SidebarMode, window: &mut Window, cx: &App) -> SidebarMode {
        let calm = self.calm(cx);
        let shown = mode != SidebarMode::Hidden;
        self.motion.tick();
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
        } else {
            self.lay_out_rows(calm);
        }
        if self.motion.moving() {
            window.request_animation_frame();
        }
        drawn
    }

    // Redraws for the next spinner step while one is on screen, and stops
    // as soon as none is.
    fn sync_spin(&mut self, mode: SidebarMode, cx: &mut Context<Workspace>) {
        let spins = |tab: &Tab| Shape::of(tab).spins();
        let picker = matches!(self.overlay, Some(Overlay::Picker(_)));
        // The switcher lists every tab with its mark, like the sidebar.
        let listed =
            mode != SidebarMode::Hidden || matches!(self.overlay, Some(Overlay::Switcher(_)));
        let visible = (picker && self.scanning)
            || self.kennel.tab().is_some_and(spins)
            || (listed && self.kennel.tabs.iter().any(spins));
        if visible == self.spin.is_some() {
            return;
        }
        self.spin = visible.then(|| {
            cx.spawn(async |this, cx| {
                loop {
                    cx.background_executor().timer(SPIN_STEP).await;
                    if this.update(cx, |_, cx| cx.notify()).is_err() {
                        break;
                    }
                }
            })
        });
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
                            cx.listener(|this, _, _, cx| {
                                this.sidebar.pinned = None;
                                cx.notify();
                            }),
                        )
                    }),
            )
            .child(sidebar)
            .into_any_element()
    }

    fn register_actions(&self, root: Stateful<Div>, cx: &mut Context<Workspace>) -> Stateful<Div> {
        root.on_action(cx.listener(Self::new_tab))
            .on_action(cx.listener(Self::open_session))
            .on_action(cx.listener(Self::quick_switch))
            .on_action(cx.listener(Self::next_tab))
            .on_action(cx.listener(Self::prev_tab))
            .on_action(cx.listener(Self::select_tab))
            .on_action(cx.listener(Self::move_down))
            .on_action(cx.listener(Self::move_up))
            .on_action(cx.listener(Self::rename_tab))
            .on_action(cx.listener(Self::sleep_tab))
            .on_action(cx.listener(Self::wake_tab))
            .on_action(cx.listener(Self::close_tab))
            .on_action(cx.listener(Self::toggle_sidebar))
            .on_action(cx.listener(Self::help))
            .on_action(cx.listener(Self::quit))
            .on_action(cx.listener(Self::new_folder))
            .on_action(cx.listener(Self::settings))
            .on_action(cx.listener(Self::zoom_in))
            .on_action(cx.listener(Self::zoom_out))
            .on_action(cx.listener(Self::zoom_reset))
            .on_action(cx.listener(Self::up))
            .on_action(cx.listener(Self::down))
            .on_action(cx.listener(Self::page_up))
            .on_action(cx.listener(Self::page_down))
            .on_action(cx.listener(Self::complete))
            .on_action(cx.listener(Self::submit))
            .on_action(cx.listener(Self::cancel))
            .on_action(cx.listener(Self::prev))
            .on_action(cx.listener(Self::next))
            .on_action(cx.listener(Self::yes))
            .on_action(cx.listener(Self::no))
            .capture_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| {
                if e.keystroke.key == "escape" && this.sidebar.cancel_drag(window, cx) {
                    cx.stop_propagation();
                    cx.notify();
                }
            }))
    }
}
