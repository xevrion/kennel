//! The window: the compositor draws its frame where it will, kennel draws
//! one where it won't (client_frame.rs), and `app_id` matches
//! kennel.desktop so the desktop shows kennel's name and icon for it.

use gpui_kit::*;

// GNOME's and KDE's dialogs end with their main button.
pub const PRIMARY_FIRST: bool = false;

// Where a window opens: at the size it last had, never below the minimum.
pub fn window_options(saved: Size<Pixels>) -> WindowOptions {
    let min = size(px(640.), px(400.));
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds {
            origin: point(px(0.), px(0.)),
            size: saved.max(&min),
        })),
        window_min_size: Some(min),
        titlebar: Some(TitlebarOptions {
            title: Some("kennel".into()),
            ..Default::default()
        }),
        app_id: Some("kennel".into()),
        window_decorations: Some(WindowDecorations::Server),
        ..Default::default()
    }
}

// No system buttons inside kennel's header: the compositor's frame has
// them, or kennel draws its own in the header (ui/pane.rs).
pub fn title_inset(_: &Window) -> Pixels {
    px(0.)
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
