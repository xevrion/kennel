//! The whole workspace in a window that never reaches a screen (gpui's
//! TestApp), over a throwaway state folder and home, for tests that press
//! keys through dialogs and settings and look at where the keys went.

use gpui_kit::*;

use super::workspace::Workspace;
use crate::app::Kennel;
use crate::prefs::Prefs;

pub(super) struct Headless {
    _app: TestApp,
    pub window: TestAppWindow<Workspace>,
    // Kept for as long as the window, which writes its state there.
    _dir: tempfile::TempDir,
}

impl Headless {
    pub fn new() -> Headless {
        let dir = tempfile::tempdir().unwrap();
        let state = dir.path().join("state");
        let home = dir.path().join("home");
        std::fs::create_dir_all(&home).unwrap();
        let mut app = TestApp::new();
        app.update(|cx| {
            let mut installed = crate::assets::load_fonts(cx);
            gpui_kit::init(cx);
            super::theme::init(&Prefs::default(), &mut installed, cx);
            crate::actions::bind(cx);
            crate::terminal::bind(cx);
            super::quicklook::bind(cx);
        });
        let (kennel, _) = Kennel::load(state, home.clone(), home);
        // Notifications and sounds off: the workspace connects to whatever
        // session bus the machine has, and a test must neither reach the
        // desktop nor depend on whether one is there.
        let prefs = Prefs {
            notify: false,
            sound: false,
            ..Prefs::default()
        };
        let window = app.open_window(move |window, cx| {
            Workspace::new(kennel, None, prefs, None, false, window, cx)
        });
        let mut headless = Headless {
            _app: app,
            window,
            _dir: dir,
        };
        headless.window.draw();
        headless
    }

    // The window resized to `size`, as the platform tells it. gpui's own
    // simulate_resize can't reach the window while it holds the app.
    pub fn resize(&mut self, size: Size<Pixels>) {
        let handle: AnyWindowHandle = self.window.handle().into();
        self._app
            .update(|cx| {
                cx.update_window(handle, |_, window, cx| {
                    window.resize(size);
                    window.bounds_changed(cx);
                })
            })
            .unwrap();
        self.window.draw();
    }

    // Runs KENNEL_DEMO steps (ui/demo.rs), then draws, so the tab stops
    // and the key contexts are those of what is now on screen.
    pub fn steps(&mut self, steps: &str) {
        self.window
            .update(|this, window, cx| this.demo_steps(steps, window, cx));
        self.window.draw();
    }

    // Time passes on gpui's test clock, what was waiting for it runs, and
    // a frame is drawn.
    pub fn wait(&mut self, time: std::time::Duration) {
        self._app.advance_clock(time);
        self._app.run_until_parked();
        self.window.draw();
    }

    // A key, then a frame, as a person pressing it would get.
    // Down and up, since enter and space press a control as they come up.
    pub fn press(&mut self, key: &str) {
        self.window.simulate_keystroke(key);
        let keystroke = Keystroke::parse(key).unwrap();
        self.window.simulate_event(KeyUpEvent { keystroke });
        self.window.draw();
    }

    // Tab until the control named `name` has the keys.
    pub fn tab_to(&mut self, name: &str) {
        for _ in 0..400 {
            if self.focused() == name {
                self.window.draw();
                return;
            }
            self.window.simulate_keystroke("tab");
        }
        panic!("tab never reached {name}");
    }

    // Whether the keys are inside the open dialog (or the window with
    // none open), never on a control behind it.
    pub fn inside(&mut self) -> bool {
        self.read(
            |this, window, cx| match (this.overlay_root(), window.focused(cx)) {
                (Some(root), Some(focused)) => root.contains(&focused, window),
                (None, _) => true,
                (Some(_), None) => false,
            },
        )
    }

    // What has the keys: a control by the name a screen reader reads, a
    // field by what it is for, or "surface" for the open dialog itself.
    pub fn focused(&mut self) -> String {
        self.read(|this, window, cx| {
            let control = window
                .context_stack()
                .into_iter()
                .rev()
                .find(|context| context.contains(crate::actions::CONTROL));
            if let Some(control) = control {
                let name = control.get("name").map(|n| n.to_string());
                return format!("control:{}", name.unwrap_or_default());
            }
            let Some(focused) = window.focused(cx) else {
                return "nothing".into();
            };
            field_name(this, &focused, cx)
        })
    }

    // Presses `key` until the keys come back to where they started, and
    // what had them on the way, at most `most` presses.
    pub fn round(&mut self, key: &str, most: usize) -> Vec<String> {
        let start = self.focused();
        let mut seen = Vec::new();
        // Without a frame between: moving the keys changes no stop, and
        // drawing the settings sheet a few hundred times is slow.
        for _ in 0..most {
            self.window.simulate_keystroke(key);
            let now = self.focused();
            if now == start {
                break;
            }
            seen.push(now);
        }
        seen
    }

    // Whether a focused control would wear its ring in the last frame drawn.
    pub fn ring_would_show(&mut self) -> bool {
        self.read(|_, window, _| super::controls::ring_shows(window))
    }

    // Another window takes the keys, as another app in front would, and a
    // frame of kennel's is drawn behind it.
    pub fn send_back(&mut self) {
        struct Other;
        impl Render for Other {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                div()
            }
        }
        let other = self._app.open_window(|_, _| Other);
        let other: AnyWindowHandle = other.handle().into();
        self._app.update(|cx| {
            let _ = other.update(cx, |_, window, _| window.activate_window());
        });
        self._app.run_until_parked();
        self.window.draw();
    }

    // The window has the keys, as a real one has when it opens; this one
    // opens without them.
    pub fn bring_front(&mut self) {
        let main: AnyWindowHandle = self.window.handle().into();
        self._app.update(|cx| {
            let _ = main.update(cx, |_, window, _| window.activate_window());
        });
        self._app.run_until_parked();
        self.window.draw();
    }

    pub fn active(&mut self) -> bool {
        self.read(|_, window, _| window.is_window_active())
    }

    pub fn read<R>(&mut self, f: impl FnOnce(&Workspace, &Window, &App) -> R) -> R {
        let mut f = Some(f);
        self.window
            .update(|this, window, cx| (f.take().unwrap())(this, window, cx))
    }
}

fn field_name(this: &Workspace, focused: &FocusHandle, cx: &App) -> String {
    use super::workspace::Overlay;
    let is = |entity: &Entity<component::input::InputState>| &entity.focus_handle(cx) == focused;
    let named = match &this.overlay {
        Some(Overlay::NewTab(dialog)) => {
            let brief = dialog.handoff.as_ref().map(|h| &h.brief);
            if is(&dialog.input) {
                Some("field:folder")
            } else if is(&dialog.branch) {
                Some("field:branch")
            } else if is(&dialog.task) {
                Some("field:task")
            } else if brief.is_some_and(|b| &b.focus_handle(cx) == focused) {
                Some("field:brief")
            } else if dialog.more_query().as_ref().is_some_and(is) {
                Some("field:more")
            } else {
                None
            }
        }
        Some(Overlay::Picker(picker)) if is(&picker.query) => Some("field:search"),
        Some(Overlay::Library(library)) if is(&library.query) => Some("field:search"),
        Some(Overlay::Switcher(switcher)) if is(&switcher.query) => Some("field:search"),
        Some(Overlay::Help) if is(&this.help_filter) => Some("field:filter"),
        Some(Overlay::Prompt(form)) if is(&form.input) => Some("field:prompt"),
        Some(Overlay::Settings(page)) if &page.focus(cx) == focused => Some("field:filter"),
        _ => None,
    };
    if let Some(named) = named {
        return named.into();
    }
    if focused == &this.overlay_focus || focused == &this.modal_focus {
        return "surface".into();
    }
    if let Some(Overlay::Settings(page)) = &this.overlay {
        if focused == &page.cards_stop {
            return "themes".into();
        }
        if focused == &page.keys_stop {
            return "keys".into();
        }
    }
    format!("other:{focused:?}")
}
