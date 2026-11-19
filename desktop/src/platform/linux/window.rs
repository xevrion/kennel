//! The window: the compositor draws its frame where it will, kennel draws
//! one where it won't (client_frame.rs), and `app_id` matches
//! kennel.desktop so the desktop shows kennel's name and icon for it.

use gpui_kit::*;

use crate::platform::ScrollBars;

// GNOME's and KDE's dialogs end with their main button.
pub const PRIMARY_FIRST: bool = false;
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
            title: Some("kennel".into()),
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

// What a double click on a title bar does on GNOME and KDE by default. The
// desktop's own setting for it is not one GPUI reads.
pub fn double_click_title(window: &Window) {
    window.zoom_window();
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
