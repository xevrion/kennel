//! The window: the compositor draws its frame, and `app_id` matches
//! kennel.desktop so the desktop shows kennel's name and icon for it.

use gpui_kit::*;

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

// No menu bar: everything is in the window, the tray and the keys.
pub fn app_menus(_: &mut App) {}

// The compositor draws the frame, in the desktop's own theme.
pub fn match_theme(_: &mut Window, _: bool, _: Hsla, _: Hsla) {}

// No glass here: kennel draws its own surfaces.
pub fn glass_available() -> bool {
    false
}

pub fn sync_glass(_: &mut Window, _: &[crate::platform::GlassShape]) {}
