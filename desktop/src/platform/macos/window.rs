//! The window, with its traffic lights in kennel's own header, and the
//! menus every Mac app has. A Dock click on kennel while its window is
//! closed brings it back (main.rs, through `on_reopen`).

use gpui_kit::*;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

use super::objc;
use crate::actions::{
    CloseTab, Help, NewFolder, NewTab, Quit, ReopenTab, Settings, ToggleMini, ToggleSidebar,
    ZoomIn, ZoomOut, ZoomReset,
};
use crate::platform::TitleBar;
use crate::terminal::{ClearScreen, CopySelection, OpenFind, Paste, SelectAll};

gpui_kit::actions!(
    app_menu,
    [
        About,
        Hide,
        HideOthers,
        ShowAll,
        Minimize,
        ZoomWindow,
        BringAllToFront
    ]
);

// A Mac dialog's default button is the last one, at the right.
pub const PRIMARY_FIRST: bool = false;
// The traffic lights' left edge, and their top in a 40 px header: AppKit's
// buttons are 14 px frames (12 px lights), and GPUI centers them in a bar
// twice this top plus their height, so 13 puts them in the middle of the
// sidebar's and the pane's header at the designed size.
const LIGHTS: (f32, f32) = (14., 13.);

// Where a window opens: where placement.rs says, on that display, and full
// screen again if it was. The title bar is see-through and the lights sit
// in kennel's own header, so the chrome is one 40 px bar in the theme's
// colors instead of AppKit's 28 px strip, in the system's light or dark,
// above it.
pub fn window_options(place: crate::placement::Place) -> WindowOptions {
    WindowOptions {
        window_bounds: Some(place.bounds),
        display_id: place.display,
        window_min_size: Some(crate::placement::min_size()),
        titlebar: Some(TitlebarOptions {
            title: Some("kennel".into()),
            appears_transparent: true,
            traffic_light_position: Some(point(px(LIGHTS.0), px(LIGHTS.1))),
        }),
        ..Default::default()
    }
}

// The mini window (ui/mini.rs): a pop-up, which GPUI makes a panel that
// never brings kennel to the front, above other apps' windows, on every
// Space and over full screen apps. No title bar and no lights: its own
// header drags it (`app_owns_titlebar_drag`, so AppKit doesn't hold a
// click there to see whether it is a double one).
pub fn mini_options(place: crate::placement::Place) -> WindowOptions {
    WindowOptions {
        window_bounds: Some(place.bounds),
        display_id: place.display,
        titlebar: None,
        focus: false,
        kind: WindowKind::PopUp,
        app_owns_titlebar_drag: true,
        is_resizable: false,
        is_minimizable: false,
        ..Default::default()
    }
}

// An NSPanel hides whenever its app is not in front, unless told not to,
// which would take the mini window away just as you switch to another app.
// `[[view window] setHidesOnDeactivate:NO]`.
pub fn keep_up(window: &Window) {
    // Spelled out: GPUI's Window has an inherent `window_handle` of its own.
    let Ok(handle) = HasWindowHandle::window_handle(window) else {
        return;
    };
    let RawWindowHandle::AppKit(handle) = handle.as_raw() else {
        return;
    };
    // SAFETY: the view is the window's live content view, asked on the main
    // thread; `window` returns its NSWindow (nil answers nil), and
    // setHidesOnDeactivate: takes one BOOL and returns nothing.
    unsafe {
        let panel = objc::ask(handle.ns_view.as_ptr(), c"window");
        objc::tell_flag(panel, c"setHidesOnDeactivate:", false);
    }
}

// The room the lights take at the header's left: their left edge, three
// 14 px buttons 6 px apart, then 12 px before kennel's first control,
// rounded to the 4 px grid. None in full screen, where AppKit hides them
// with the menu bar. In window pixels, not design ones: the lights stay
// their size at every interface size.
pub fn title_inset(window: &Window) -> Pixels {
    if window.is_fullscreen() {
        px(0.)
    } else {
        px(80.)
    }
}

// AppKit draws the window's edge, shadow and corners.
pub fn frame(_: &mut Window, _: crate::platform::FrameLook, content: AnyElement) -> AnyElement {
    content
}

// AppKit's shadow is outside the window, so the content fills it.
pub fn margins(_: &Window) -> Edges<Pixels> {
    Edges::default()
}

// A double click on the header does what the user picked for title bars
// in System Settings: zoom, minimize or nothing.
pub fn double_click_title(window: &Window) {
    window.titlebar_double_click();
}

// The kennel menu: about, settings, the system's services, hide and quit.
// Settings and quit run kennel's own actions, so they show the keys
// keys.json gives them and quit asks first while tabs run; the rest are
// AppKit's. The menu bar names the first menu after the app itself.
//
// Then File, Edit, View, Window and Help, as every Mac app has them, in
// sentence case like the rest of kennel. Their items run kennel's own
// actions, so each shows the key keys.json gives it, and goes grey where
// that key would do nothing. Edit, Window and Help are spelled the way
// AppKit looks for them: it adds "Start Dictation" and "Emoji & Symbols" to
// the first, whose keys do nothing without it, lists the open windows in
// the second (GPUI makes it the windows menu by that name) and puts its
// menu search in the third. Copy, paste and find are the terminal's, so
// they work where its keys do.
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
    cx.on_action(|_: &BringAllToFront, _| arrange_in_front());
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
        Menu::new("File").items([
            MenuItem::action("New tab", NewTab),
            MenuItem::action("New folder", NewFolder),
            MenuItem::action("Reopen closed tab", ReopenTab),
            MenuItem::separator(),
            MenuItem::action("Close tab", CloseTab),
        ]),
        Menu::new("Edit").items([
            MenuItem::action("Copy", CopySelection),
            MenuItem::action("Paste", Paste),
            MenuItem::action("Select all", SelectAll),
            MenuItem::separator(),
            MenuItem::action("Find", OpenFind),
            MenuItem::action("Clear to start", ClearScreen),
        ]),
        Menu::new("View").items([
            MenuItem::action("Show or hide sidebar", ToggleSidebar),
            MenuItem::action("Show or hide mini window", ToggleMini),
            MenuItem::separator(),
            MenuItem::action("Bigger text", ZoomIn),
            MenuItem::action("Smaller text", ZoomOut),
            MenuItem::action("Actual size", ZoomReset),
        ]),
        Menu::new("Window").items([
            MenuItem::action("Minimize", Minimize),
            MenuItem::action("Zoom", ZoomWindow),
            MenuItem::separator(),
            MenuItem::action("Bring all to front", BringAllToFront),
        ]),
        Menu::new("Help").items([MenuItem::action("All keys", Help)]),
    ]);
}

// `[NSApp arrangeInFront:nil]`: every kennel window in front of other
// apps', as Window › Bring All to Front does in any Mac app.
fn arrange_in_front() {
    let app = objc::application();
    if app.is_null() {
        return;
    }
    // SAFETY: arrangeInFront: takes one object (nil is allowed) and returns
    // nothing; actions run on the main thread.
    unsafe {
        objc::tell(app, c"arrangeInFront:", std::ptr::null_mut());
    }
}

// kennel paints the title bar itself (see window_options), so there is
// nothing to tint. Giving the NSWindow an appearance of its own to match
// would break the "system" theme: GPUI reports the window's appearance as
// the system's (`Window::appearance`, the window's effectiveAppearance), so
// once set, the theme would never follow a change again.
pub fn match_theme(_: &mut Window, _: TitleBar) {}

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
