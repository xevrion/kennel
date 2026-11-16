//! The window, in macOS's own title bar with its traffic lights, and the
//! menus every Mac app has. A Dock click on kennel while its window is
//! closed brings it back (main.rs, through `on_reopen`).

use gpui_kit::*;

use super::objc;
use crate::actions::{Quit, Settings};
use crate::terminal::{CopySelection, Paste};

gpui_kit::actions!(
    app_menu,
    [About, Hide, HideOthers, ShowAll, Minimize, ZoomWindow]
);

// A Mac dialog's default button is the last one, at the right.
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
        ..Default::default()
    }
}

// The kennel menu: about, settings, the system's services, hide and quit.
// Settings and quit run kennel's own actions, so they show the keys
// keys.json gives them and quit asks first while tabs run; the rest are
// AppKit's. The menu bar names the first menu after the app itself.
//
// Then Edit and Window, spelled the way AppKit looks for them: it adds
// "Start Dictation" and "Emoji & Symbols" to the one, whose keys do nothing
// without it, and lists the open windows in the other (GPUI makes it the
// windows menu by that name). Copy and paste are the terminal's, so they
// work where its keys do and are greyed out elsewhere.
pub fn app_menus(cx: &mut App) {
    cx.on_action(|_: &About, cx| {
        cx.activate(true);
        show_about_panel();
    });
    cx.on_action(|_: &Hide, cx| cx.hide());
    cx.on_action(|_: &HideOthers, cx| cx.hide_other_apps());
    cx.on_action(|_: &ShowAll, cx| cx.unhide_other_apps());
    cx.on_action(|_: &Minimize, cx| {
        if let Some(window) = cx.active_window() {
            let _ = window.update(cx, |_, window, _| window.minimize_window());
        }
    });
    cx.on_action(|_: &ZoomWindow, cx| {
        if let Some(window) = cx.active_window() {
            let _ = window.update(cx, |_, window, _| window.zoom_window());
        }
    });
    cx.bind_keys([
        KeyBinding::new("cmd-h", Hide, None),
        KeyBinding::new("alt-cmd-h", HideOthers, None),
        KeyBinding::new("cmd-m", Minimize, None),
    ]);
    cx.set_menus([
        Menu::new("kennel").items([
            MenuItem::action("About kennel", About),
            MenuItem::separator(),
            MenuItem::action("Settings…", Settings),
            MenuItem::separator(),
            MenuItem::os_submenu("Services", SystemMenuType::Services),
            MenuItem::separator(),
            MenuItem::action("Hide kennel", Hide),
            MenuItem::action("Hide others", HideOthers),
            MenuItem::action("Show all", ShowAll),
            MenuItem::separator(),
            MenuItem::action("Quit kennel", Quit),
        ]),
        Menu::new("Edit").items([
            MenuItem::action("Copy", CopySelection),
            MenuItem::action("Paste", Paste),
        ]),
        Menu::new("Window").items([
            MenuItem::action("Minimize", Minimize),
            MenuItem::action("Zoom", ZoomWindow),
        ]),
    ]);
}

// The title bar follows the system's light or dark, as on every Mac app,
// not kennel's theme. Giving the NSWindow an appearance of its own would
// match them, but GPUI reports the window's appearance as the system's
// (`Window::appearance`, the window's effectiveAppearance), which kennel's
// "system" theme follows: once set, the window would report the theme back
// as the system's and the theme would never follow a change again.
pub fn match_theme(_: &mut Window, _: bool, _: Hsla, _: Hsla) {}

// `[[NSApplication sharedApplication] orderFrontStandardAboutPanel:nil]`:
// AppKit's about panel, with the name, version and icon from the app
// bundle's Info.plist.
fn show_about_panel() {
    let app = objc::application();
    if app.is_null() {
        return;
    }
    // SAFETY: orderFrontStandardAboutPanel: takes one object (nil is
    // allowed) and returns nothing; actions run on the main thread.
    unsafe {
        objc::tell(app, c"orderFrontStandardAboutPanel:", std::ptr::null_mut());
    }
}
