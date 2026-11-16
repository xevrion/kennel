//! The window: the compositor draws its frame, and `app_id` matches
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

// What a double click on a title bar does under client decorations; with
// the compositor's frame the header is no title bar and this never runs.
pub fn double_click_title(window: &Window) {
    window.zoom_window();
}

// No menu bar: everything is in the window, the tray and the keys.
pub fn app_menus(_: &mut App) {}

// The compositor draws the frame, in the desktop's own theme.
pub fn match_theme(_: &mut Window, _: bool, _: Hsla, _: Hsla) {}
