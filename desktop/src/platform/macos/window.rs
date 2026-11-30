//! The window, with its traffic lights in kennel's own header, and the
//! menus every Mac app has. A Dock click on kennel while its window is
//! closed brings it back (main.rs, through `on_reopen`).

use std::ffi::CStr;
use std::sync::atomic::{AtomicUsize, Ordering};

use gpui_kit::component::input;
use gpui_kit::*;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

use super::objc;
use crate::actions::{
    CloseTab, CloseWindow, Help, InterfaceBigger, InterfaceReset, InterfaceSmaller, NewFolder,
    NewTab, NextTab, NextWorkspace, OpenLibrary, OpenSession, PrevTab, PrevWorkspace, QuickSwitch,
    Quit, ReopenTab, Settings, ShowInbox, ShowTimeline, SplitPane, ToggleMini, ToggleSidebar,
    ZoomIn, ZoomOut, ZoomPane, ZoomReset,
};
use crate::platform::{ScrollBars, TitleBar};
use crate::terminal::{ClearScreen, OpenFind, ResetTerminal};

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
// A line of a menu: a little roomier than the system's own context menus,
// for kennel's 14 px menu text and 16 px icons.
pub const MENU_LINE: f32 = 26.;
// The Dock icon's menu (ui/dock_menu.rs).
pub const DOCK_MENU: bool = true;
// The traffic lights' left edge, and their top: AppKit's buttons are 14 px
// frames (12 px lights), and GPUI centers them in a bar twice this top plus
// their height, so their middle sits in the middle of the sidebar's and the
// pane's header, below the gap above the island (ui/chrome.rs), at the
// designed size.
const LIGHT_FRAME: f32 = 14.;
const LIGHTS: (f32, f32) = (
    14.,
    crate::ui::style::ISLAND_GAP + crate::ui::style::H_PANE_HEADER / 2. - LIGHT_FRAME / 2.,
);

// Where a window opens: where placement.rs says, on that display, and full
// screen again if it was. The title bar is see-through and the lights sit
// in kennel's own header, so the chrome is one bar in the theme's colors
// instead of AppKit's 28 px strip, in the system's light or dark, above it.
// kennel moves the window itself from that bar's empty parts
// (`app_owns_titlebar_drag`, ui/chrome.rs): otherwise AppKit takes the top
// 28 px as its own title bar, so a press on a tab row or a button there
// could move the window, and holds every click there to see whether it is
// a double one.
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
        app_owns_titlebar_drag: true,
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

// The mini window's panel, made to stay up and leave the keys alone.
pub fn keep_up(window: &Window) {
    // Spelled out: GPUI's Window has an inherent `window_handle` of its own.
    let Ok(handle) = HasWindowHandle::window_handle(window) else {
        return;
    };
    let RawWindowHandle::AppKit(handle) = handle.as_raw() else {
        return;
    };
    // SAFETY: the view is the window's live content view, asked on the main
    // thread; `window` returns its NSWindow, a panel for a pop-up (nil
    // answers nil).
    unsafe {
        let panel = objc::ask(handle.ns_view.as_ptr(), c"window");
        settle(panel);
    }
}

// An NSPanel hides whenever its app is not in front, unless told not to,
// which would take the mini window away just as you switch to another app.
// And GPUI's panel can become the key window, so a click, a drag on its
// header or its x would take the keys from the app you are typing in,
// without kennel coming forward, and lose them: the mini window handles
// none. With becomesKeyOnlyIfNeeded, a panel becomes key only for a view
// that asks (needsPanelToBecomeKey), and GPUI's doesn't, so it never does;
// a click on a row brings kennel forward itself (`cx.activate`).
//
// SAFETY: `panel` is an NSPanel or nil, on the main thread. Both setters
// take one BOOL and return nothing.
unsafe fn settle(panel: objc::Id) {
    unsafe {
        objc::tell_flag(panel, c"setHidesOnDeactivate:", false);
        objc::tell_flag(panel, c"setBecomesKeyOnlyIfNeeded:", true);
    }
}

// A click on kennel in the Dock brings the main window back (main.rs,
// through `on_reopen`), but GPUI calls that only when AppKit says no window
// is visible, and the mini window's panel stays visible: with it up and the
// main window closed, the click would do nothing. So GPUI's answer to the
// Dock is always given "none visible", and `on_reopen` opens the main
// window when it is closed and brings it forward when it isn't.
pub fn reopen_always() {
    reopen_always_for(c"GPUIApplicationDelegate");
}

fn reopen_always_for(class: &CStr) {
    let ours: Reopen = reopen;
    // SAFETY: from main, on the main thread, before the app runs. `reopen`
    // has the signature GPUI gives the method (an object, a selector, the
    // NSApplication and a BOOL), with the BOOL AppKit reads back.
    let gpui = unsafe {
        objc::replace_method(
            class,
            c"applicationShouldHandleReopen:hasVisibleWindows:",
            std::mem::transmute::<Reopen, unsafe extern "C" fn()>(ours),
        )
    };
    if let Some(gpui) = gpui {
        GPUI_REOPEN.store(gpui as usize, Ordering::Relaxed);
    }
}

type Reopen = extern "C" fn(objc::Id, objc::Id, objc::Id, bool) -> bool;
type GpuiReopen = unsafe extern "C" fn(objc::Id, objc::Id, objc::Id, bool);

// GPUI's own method, which `reopen` hands every Dock click to.
static GPUI_REOPEN: AtomicUsize = AtomicUsize::new(0);

extern "C" fn reopen(this: objc::Id, selector: objc::Id, app: objc::Id, _: bool) -> bool {
    let gpui = GPUI_REOPEN.load(Ordering::Relaxed);
    if gpui != 0 {
        // SAFETY: stored by `reopen_always_for` from the method this one
        // replaced, whose signature GpuiReopen is.
        unsafe {
            let gpui = std::mem::transmute::<usize, GpuiReopen>(gpui);
            gpui(this, selector, app, false);
        }
    }
    // YES: AppKit does its own part too, such as bringing a minimized
    // window back.
    true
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

// System Settings › Appearance › "Show scroll bars": "Always", or
// "Automatically" with a mouse plugged in, keeps them up.
pub fn scroll_bars(cx: &App) -> ScrollBars {
    ScrollBars::from_auto_hide(cx.should_auto_hide_scrollbars())
}

// A double click on the header does what the user picked for title bars
// in System Settings: zoom, minimize or nothing.
pub fn double_click_title(window: &Window, _: Point<Pixels>) {
    window.titlebar_double_click();
}

// GPUI reads the Mac's setting itself (titlebar_double_click).
pub fn read_title_clicks(_: &App) {}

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
// menu search in the third.
//
// Undo, redo and cut are a text field's, so they are there while one has
// the keys and grey elsewhere. Copy, paste and select all are the field's
// too, and the terminal takes the same three (terminal/mod.rs), so they
// work in either; they show the field's keys, which are the terminal's
// unless keys.json moves those. Find and clear are the terminal's.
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
            MenuItem::action("Open session…", OpenSession),
            MenuItem::action("Library…", OpenLibrary),
            MenuItem::separator(),
            MenuItem::action("Reopen closed tab", ReopenTab),
            MenuItem::separator(),
            MenuItem::action("Close tab", CloseTab),
            MenuItem::action("Close window", CloseWindow),
        ]),
        Menu::new("Edit").items([
            MenuItem::os_action("Undo", input::Undo, OsAction::Undo),
            MenuItem::os_action("Redo", input::Redo, OsAction::Redo),
            MenuItem::separator(),
            MenuItem::os_action("Cut", input::Cut, OsAction::Cut),
            MenuItem::os_action("Copy", input::Copy, OsAction::Copy),
            MenuItem::os_action("Paste", input::Paste, OsAction::Paste),
            MenuItem::os_action("Select all", input::SelectAll, OsAction::SelectAll),
            MenuItem::separator(),
            MenuItem::action("Find", OpenFind),
            MenuItem::action("Clear to start", ClearScreen),
            MenuItem::action("Reset terminal", ResetTerminal),
        ]),
        Menu::new("View").items([
            MenuItem::action("Show or hide sidebar", ToggleSidebar),
            MenuItem::action("Show or hide mini window", ToggleMini),
            MenuItem::separator(),
            MenuItem::action("Quick switch…", QuickSwitch),
            MenuItem::action("Inbox", ShowInbox),
            MenuItem::action("Timeline", ShowTimeline),
            MenuItem::separator(),
            MenuItem::action("Split pane", SplitPane),
            MenuItem::action("Zoom pane", ZoomPane),
            MenuItem::separator(),
            MenuItem::action("Bigger text", ZoomIn),
            MenuItem::action("Smaller text", ZoomOut),
            MenuItem::action("Actual size", ZoomReset),
            MenuItem::separator(),
            MenuItem::action("Bigger interface", InterfaceBigger),
            MenuItem::action("Smaller interface", InterfaceSmaller),
            MenuItem::action("Actual interface size", InterfaceReset),
        ]),
        Menu::new("Window").items([
            MenuItem::action("Show next tab", NextTab),
            MenuItem::action("Show previous tab", PrevTab),
            MenuItem::action("Next workspace", NextWorkspace),
            MenuItem::action("Previous workspace", PrevWorkspace),
            MenuItem::separator(),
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

#[cfg(test)]
mod tests {
    use std::ffi::{c_char, c_void};
    use std::sync::atomic::{AtomicUsize, Ordering};

    // Not super::*: that brings in GPUI's own test attribute.
    use super::{GpuiReopen, objc, reopen_always_for, settle};

    #[link(name = "objc", kind = "dylib")]
    unsafe extern "C" {
        fn objc_allocateClassPair(
            superclass: objc::Id,
            name: *const c_char,
            extra: usize,
        ) -> objc::Id;
        fn objc_registerClassPair(class: objc::Id);
        fn class_addMethod(
            class: objc::Id,
            selector: objc::Id,
            implementation: unsafe extern "C" fn(),
            types: *const c_char,
        ) -> bool;
        fn sel_registerName(name: *const c_char) -> objc::Id;
        fn objc_msgSend();
    }

    // What the stand-in for GPUI's method was told: 0 nothing yet, 1 "none
    // visible", 2 "some visible".
    static SEEN: AtomicUsize = AtomicUsize::new(0);

    extern "C" fn stand_in(_: objc::Id, _: objc::Id, _: objc::Id, visible: bool) {
        SEEN.store(1 + usize::from(visible), Ordering::Relaxed);
    }

    // A class with GPUI's method, the replacement put in once, and a Dock
    // click with the mini panel visible: GPUI still hears "none visible",
    // which is what makes it call on_reopen.
    #[test]
    fn a_dock_click_reaches_gpui_as_if_no_window_were_up() {
        let selector = c"applicationShouldHandleReopen:hasVisibleWindows:";
        // SAFETY: a new class of the runtime's, given one method of the
        // signature its type string says, and sent that method.
        let answer = unsafe {
            let class = objc_allocateClassPair(
                objc::class(c"NSObject"),
                c"KennelReopenStandIn".as_ptr(),
                0,
            );
            assert!(!class.is_null());
            let gpui: GpuiReopen = stand_in;
            assert!(class_addMethod(
                class,
                sel_registerName(selector.as_ptr()),
                std::mem::transmute::<GpuiReopen, unsafe extern "C" fn()>(gpui),
                c"v@:@c".as_ptr(),
            ));
            objc_registerClassPair(class);
            reopen_always_for(c"KennelReopenStandIn");
            // Twice changes nothing: GPUI's method is still the one called.
            reopen_always_for(c"KennelReopenStandIn");
            let delegate = objc::ask(class, c"new");
            type Send = unsafe extern "C" fn(objc::Id, objc::Id, objc::Id, bool) -> bool;
            let send = std::mem::transmute::<unsafe extern "C" fn(), Send>(objc_msgSend);
            send(
                delegate,
                sel_registerName(selector.as_ptr()),
                std::ptr::null_mut::<c_void>(),
                true,
            )
        };
        assert!(answer);
        assert_eq!(SEEN.load(Ordering::Relaxed), 1);
    }

    // What the stand-in panel was told, as 0 not yet, 1 NO, 2 YES.
    static HIDES: AtomicUsize = AtomicUsize::new(0);
    static KEY_ONLY_IF_NEEDED: AtomicUsize = AtomicUsize::new(0);

    extern "C" fn hides(_: objc::Id, _: objc::Id, flag: i8) {
        HIDES.store(1 + usize::from(flag != 0), Ordering::Relaxed);
    }

    extern "C" fn key_only_if_needed(_: objc::Id, _: objc::Id, flag: i8) {
        KEY_ONLY_IF_NEEDED.store(1 + usize::from(flag != 0), Ordering::Relaxed);
    }

    // The mini window's panel stays up when kennel isn't in front and
    // never becomes the key window, so a click or a drag on it leaves the
    // keys where they were. A stand-in records what it is told, since a
    // real panel is made only on the main thread; AppKit's own NSPanel
    // answers both selectors, so neither is misspelled.
    #[test]
    fn the_mini_panel_stays_up_and_never_takes_the_keys() {
        type Setter = extern "C" fn(objc::Id, objc::Id, i8);
        type Responds = unsafe extern "C" fn(objc::Id, objc::Id, objc::Id) -> bool;
        let selectors = [c"setHidesOnDeactivate:", c"setBecomesKeyOnlyIfNeeded:"];
        // SAFETY: a new class of the runtime's, given two methods of the
        // signature their type string says; instancesRespondToSelector:
        // takes a selector and returns a BOOL.
        unsafe {
            let class =
                objc_allocateClassPair(objc::class(c"NSObject"), c"KennelPanelStandIn".as_ptr(), 0);
            assert!(!class.is_null());
            let setters: [Setter; 2] = [hides, key_only_if_needed];
            for (selector, setter) in selectors.iter().zip(setters) {
                assert!(class_addMethod(
                    class,
                    sel_registerName(selector.as_ptr()),
                    std::mem::transmute::<Setter, unsafe extern "C" fn()>(setter),
                    c"v@:c".as_ptr(),
                ));
            }
            objc_registerClassPair(class);
            settle(objc::ask(class, c"new"));

            let panel = objc::class(c"NSPanel");
            assert!(!panel.is_null());
            let responds = std::mem::transmute::<unsafe extern "C" fn(), Responds>(objc_msgSend);
            for selector in selectors {
                assert!(
                    responds(
                        panel,
                        sel_registerName(c"instancesRespondToSelector:".as_ptr()),
                        sel_registerName(selector.as_ptr()),
                    ),
                    "{selector:?}"
                );
            }
        }
        assert_eq!(HIDES.load(Ordering::Relaxed), 1);
        assert_eq!(KEY_ONLY_IF_NEEDED.load(Ordering::Relaxed), 2);
    }
}
