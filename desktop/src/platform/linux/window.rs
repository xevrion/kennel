//! The window: the compositor draws its frame where it will, kennel draws
//! one where it won't (client_frame.rs), and `app_id` matches
//! kennel.desktop so the desktop shows kennel's name and icon for it.

use std::sync::OnceLock;

use gpui_kit::*;

use crate::platform::{ScrollBars, TitleClick};

// GNOME's and KDE's dialogs end with their main button.
pub const PRIMARY_FIRST: bool = false;
// A line of a menu: GNOME's and KDE's menus are roomier than a Mac's.
pub const MENU_LINE: f32 = 28.;
// No dock with a menu of the app's own.
pub const DOCK_MENU: bool = false;

// Where a window opens: where placement.rs says, maximized or full screen
// again if it was. On X11 that is the place it had; a Wayland compositor
// picks the place itself and takes only the size and the state.
pub fn window_options(place: crate::placement::Place) -> WindowOptions {
    WindowOptions {
        window_bounds: Some(place.bounds),
        display_id: place.display,
        window_min_size: Some(crate::placement::min_size()),
        titlebar: Some(TitlebarOptions {
            title: Some("Kennel".into()),
            ..Default::default()
        }),
        app_id: Some("kennel".into()),
        window_decorations: Some(WindowDecorations::Server),
        ..Default::default()
    }
}

// The mini window (ui/mini.rs): an ordinary window. GPUI's pop-up on X11
// is override-redirect, which no window manager can move, and Wayland lets
// no app keep itself on top, so staying above is left to the desktop: its
// title is what a window rule matches, and GNOME and KDE have "Always on
// top" in the window menu its header opens. It draws its own header, the
// same on X11 and Wayland, where a compositor without client decorations
// adds its frame anyway.
pub fn mini_options(place: crate::placement::Place) -> WindowOptions {
    WindowOptions {
        window_bounds: Some(place.bounds),
        display_id: place.display,
        titlebar: Some(TitlebarOptions {
            title: Some(crate::ui::mini::TITLE.into()),
            ..Default::default()
        }),
        focus: false,
        app_id: Some("kennel".into()),
        window_decorations: Some(WindowDecorations::Client),
        is_resizable: false,
        is_minimizable: false,
        ..Default::default()
    }
}

// Nothing to do: the desktop keeps it where it puts it.
pub fn keep_up(_: &Window) {}

// Only a Mac has a Dock click to answer.
pub fn reopen_always() {}

// No system buttons inside kennel's header: the compositor's frame has
// them, or kennel draws its own in the header (ui/pane.rs).
pub fn title_inset(_: &Window) -> Pixels {
    px(0.)
}

// Overlay scroll bars that show while the pointer is over a list, as
// GNOME's do by default. GPUI doesn't read the desktop's setting on Linux.
pub fn scroll_bars(_: &App) -> ScrollBars {
    ScrollBars::Hover
}

// GNOME's setting for a double click on a title bar, once the portal has
// answered (read_title_clicks). Unread, or with no portal or no such
// setting (KDE, wlroots), it zooms, as GNOME and KDE do by default.
static DOUBLE_CLICK: OnceLock<Option<String>> = OnceLock::new();

// What the desktop is set to do for a double click on a title bar.
pub fn double_click_title(window: &Window, position: Point<Pixels>) {
    let setting = DOUBLE_CLICK.get().and_then(|s| s.as_deref());
    match crate::platform::title_click(setting) {
        TitleClick::Zoom => window.zoom_window(),
        TitleClick::Minimize if window.window_controls().minimize => window.minimize_window(),
        TitleClick::Menu
            if matches!(window.window_decorations(), Decorations::Client { .. })
                && window.window_controls().window_menu =>
        {
            window.show_window_menu(position)
        }
        _ => {}
    }
}

// One question to the settings portal on the session bus, at start. A
// change made while kennel runs counts from its next start.
pub fn read_title_clicks(cx: &App) {
    cx.background_spawn(async {
        let setting = read_setting(WM, "action-double-click-titlebar").await;
        let _ = DOUBLE_CLICK.set(setting);
    })
    .detach();
}

const WM: &str = "org.gnome.desktop.wm.preferences";

// A string setting through org.freedesktop.portal.Settings: ReadOne, or
// Read on portals older than version 2, which wraps it in one more variant.
async fn read_setting(namespace: &str, key: &str) -> Option<String> {
    let bus = zbus::Connection::session().await.ok()?;
    for method in ["ReadOne", "Read"] {
        let reply = bus
            .call_method(
                Some("org.freedesktop.portal.Desktop"),
                "/org/freedesktop/portal/desktop",
                Some("org.freedesktop.portal.Settings"),
                method,
                &(namespace, key),
            )
            .await;
        if let Ok(reply) = reply
            && let Ok(value) = reply.body().deserialize::<zbus::zvariant::OwnedValue>()
        {
            return string_of(&value);
        }
    }
    None
}

fn string_of(value: &zbus::zvariant::Value) -> Option<String> {
    match value {
        zbus::zvariant::Value::Str(text) => Some(text.to_string()),
        zbus::zvariant::Value::Value(inner) => string_of(inner),
        _ => None,
    }
}

// GNOME on Wayland refuses to draw the frame kennel asks for, so kennel
// draws its own there; KDE and the others draw theirs.
pub fn frame(
    window: &mut Window,
    look: crate::platform::FrameLook,
    content: AnyElement,
) -> AnyElement {
    super::super::client_frame::frame(window, look, content)
}

// The margin `frame` leaves for the shadow, when it draws one.
pub fn margins(window: &Window) -> Edges<Pixels> {
    super::super::client_frame::margins(window)
}

// No menu bar: everything is in the window, the tray and the keys.
pub fn app_menus(_: &mut App) {}

// The compositor draws the frame, in the desktop's own theme.
pub fn match_theme(_: &mut Window, _: crate::platform::TitleBar) {}
