//! The window, in macOS's own title bar with its traffic lights. 3d adds the
//! menu bar and showing the window again on a Dock click.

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
        ..Default::default()
    }
}
