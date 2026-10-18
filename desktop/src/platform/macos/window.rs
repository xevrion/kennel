//! The window, in macOS's own title bar with its traffic lights, and the app
//! menu every Mac app has. A Dock click on kennel while its window is
//! closed brings it back (main.rs, through `on_reopen`).

use std::ffi::{c_char, c_void};

use gpui_kit::*;

use crate::actions::{Quit, Settings};

gpui_kit::actions!(app_menu, [About, Hide, HideOthers, ShowAll]);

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
pub fn app_menus(cx: &mut App) {
    cx.on_action(|_: &About, cx| {
        cx.activate(true);
        show_about_panel();
    });
    cx.on_action(|_: &Hide, cx| cx.hide());
    cx.on_action(|_: &HideOthers, cx| cx.hide_other_apps());
    cx.on_action(|_: &ShowAll, cx| cx.unhide_other_apps());
    cx.bind_keys([
        KeyBinding::new("cmd-h", Hide, None),
        KeyBinding::new("alt-cmd-h", HideOthers, None),
    ]);
    cx.set_menus([Menu::new("kennel").items([
        MenuItem::action("about kennel", About),
        MenuItem::separator(),
        MenuItem::action("settings…", Settings),
        MenuItem::separator(),
        MenuItem::os_submenu("services", SystemMenuType::Services),
        MenuItem::separator(),
        MenuItem::action("hide kennel", Hide),
        MenuItem::action("hide others", HideOthers),
        MenuItem::action("show all", ShowAll),
        MenuItem::separator(),
        MenuItem::action("quit kennel", Quit),
    ])]);
}

// The title bar follows the system's light or dark, as on every Mac app.
pub fn match_theme(_: &mut Window, _: bool, _: Hsla, _: Hsla) {}

#[link(name = "objc", kind = "dylib")]
unsafe extern "C" {
    fn objc_getClass(name: *const c_char) -> *mut c_void;
    fn sel_registerName(name: *const c_char) -> *mut c_void;
    fn objc_msgSend();
}

// `[[NSApplication sharedApplication] orderFrontStandardAboutPanel:nil]`:
// AppKit's about panel, with the name, version and icon from the app
// bundle's Info.plist.
fn show_about_panel() {
    type Ask = unsafe extern "C" fn(*mut c_void, *mut c_void) -> *mut c_void;
    type Tell = unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void);
    // SAFETY: objc_msgSend is called through the exact signature of each
    // method it reaches: sharedApplication takes nothing and returns the
    // application, orderFrontStandardAboutPanel: takes one object (nil is
    // allowed) and returns nothing. Both run on the main thread, where
    // actions run.
    unsafe {
        let class = objc_getClass(c"NSApplication".as_ptr());
        if class.is_null() {
            return;
        }
        let ask = std::mem::transmute::<unsafe extern "C" fn(), Ask>(objc_msgSend);
        let app = ask(class, sel_registerName(c"sharedApplication".as_ptr()));
        if app.is_null() {
            return;
        }
        let tell = std::mem::transmute::<unsafe extern "C" fn(), Tell>(objc_msgSend);
        tell(
            app,
            sel_registerName(c"orderFrontStandardAboutPanel:".as_ptr()),
            std::ptr::null_mut(),
        );
    }
}
