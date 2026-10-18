// The tray on macOS and Windows, through tray-icon: an item in the macOS
// menu bar or an icon in the Windows notification area, with the menu every
// system shows (TrayModel::entries) and the amber dot while a tab waits on
// you. How it looks and what a click does differ by system, so mod.rs hands
// this file a `Look`.
//
// tray-icon works on the main thread, where gpui calls `start` and `show`
// and where tray-icon's menu and click events arrive. A process may set its
// event handlers only once, so they send to whichever `Tray` is up, through
// ROUTE.

use std::cell::Cell;
use std::sync::{Mutex, Once, PoisonError};

use ::tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use ::tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use async_channel::Sender;
use gpui_kit::App;

use super::{Entry, LOOK, TrayCommand, TrayModel, fitting, menu_label, rgba, tooltip_line};
use crate::notify::TRAY;

pub struct Look {
    // PNGs at the sizes the system may want, plain and with the dot.
    pub icons: &'static [&'static [u8]],
    pub attention: &'static [&'static [u8]],
    // A left click brings the window up and only a right click opens the
    // menu, instead of any click opening it.
    pub click_opens: bool,
    // How the icon goes on: as drawn, or as a macOS template image.
    pub with_icon: fn(TrayIconBuilder, Icon) -> TrayIconBuilder,
    pub set_icon: fn(&TrayIcon, Option<Icon>) -> ::tray_icon::Result<()>,
}

// Where the menu and click handlers send what was picked: the commands of
// the `Tray` that is up, if any.
static ROUTE: Mutex<Option<Sender<TrayCommand>>> = Mutex::new(None);
static HANDLERS: Once = Once::new();

pub struct Tray {
    // None when the system would not take the icon.
    icon: Option<TrayIcon>,
    commands: Sender<TrayCommand>,
    plain: Option<Icon>,
    attention: Option<Icon>,
    // Whether the icon shows the dot now.
    dotted: Cell<bool>,
}

impl Tray {
    pub fn start(model: TrayModel, commands: Sender<TrayCommand>, cx: &mut App) -> Tray {
        // A 16 px icon at the window's scale, which on Windows is the
        // scale the notification area is drawn at, too, on most setups.
        let wanted = (16.0 * scale(cx)).round() as u32;
        let plain = icon(LOOK.icons, wanted);
        let attention = icon(LOOK.attention, wanted);
        *ROUTE.lock().unwrap_or_else(PoisonError::into_inner) = Some(commands.clone());
        HANDLERS.call_once(listen);
        let dotted = model.wants_you();
        let mut builder = TrayIconBuilder::new()
            .with_tooltip(tooltip_line(&model))
            .with_menu(Box::new(menu(&model)))
            .with_menu_on_left_click(!LOOK.click_opens);
        let shown = if dotted { &attention } else { &plain };
        if let Some(icon) = shown.clone() {
            builder = (LOOK.with_icon)(builder, icon);
        }
        let icon = match builder.build() {
            Ok(icon) => Some(icon),
            Err(err) => {
                eprintln!("kennel-desktop: could not put kennel in the {TRAY}: {err}");
                None
            }
        };
        // Said either way: with the icon up, what says how to quit points
        // to it; without, to the sidebar and the key.
        let _ = commands.try_send(TrayCommand::Hosted(icon.is_some()));
        Tray {
            icon,
            commands,
            plain,
            attention,
            dotted: Cell::new(dotted),
        }
    }

    pub fn show(&self, model: TrayModel) {
        let Some(tray) = &self.icon else {
            return;
        };
        tray.set_menu(Some(Box::new(menu(&model))));
        let _ = tray.set_tooltip(Some(tooltip_line(&model)));
        let dotted = model.wants_you();
        if self.dotted.replace(dotted) != dotted {
            let icon = if dotted { &self.attention } else { &self.plain };
            let _ = (LOOK.set_icon)(tray, icon.clone());
        }
    }
}

impl Drop for Tray {
    // The icon goes with `icon`. The route stays if a newer `Tray` took it.
    fn drop(&mut self) {
        let mut route = ROUTE.lock().unwrap_or_else(PoisonError::into_inner);
        if route
            .as_ref()
            .is_some_and(|route| route.same_channel(&self.commands))
        {
            *route = None;
        }
    }
}

fn listen() {
    MenuEvent::set_event_handler(Some(|event: MenuEvent| {
        if let Some(command) = TrayCommand::from_id(event.id.as_ref()) {
            send(command);
        }
    }));
    // Set where a click only opens the menu, too: without a handler,
    // tray-icon queues every click for a reader kennel does not have.
    TrayIconEvent::set_event_handler(Some(|event: TrayIconEvent| {
        let left_click = matches!(
            event,
            TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            }
        );
        if LOOK.click_opens && left_click {
            send(TrayCommand::Show);
        }
    }));
}

fn send(command: TrayCommand) {
    let route = ROUTE.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(route) = route.as_ref() {
        let _ = route.try_send(command);
    }
}

// These menus have no section titles, so a heading is a greyed-out item,
// as on Linux.
fn menu(model: &TrayModel) -> Menu {
    let menu = Menu::new();
    for entry in model.entries() {
        // Appending fails only for an item already in the menu, and each
        // one here is new.
        let _ = match entry {
            Entry::Item(label, Some(command)) => menu.append(&MenuItem::with_id(
                command.id(),
                menu_label(&label),
                true,
                None,
            )),
            Entry::Item(label, None) | Entry::Heading(label) => {
                menu.append(&MenuItem::new(menu_label(&label), false, None))
            }
            Entry::Separator => menu.append(&PredefinedMenuItem::separator()),
        };
    }
    menu
}

// The scale of kennel's window: 1.5 at 150%. 1 when it has none.
fn scale(cx: &mut App) -> f32 {
    let Some(window) = cx.windows().into_iter().next() else {
        return 1.0;
    };
    window
        .update(cx, |_, window, _| window.scale_factor())
        .unwrap_or(1.0)
}

// The bundled icon that fits `wanted` px best. The tests in mod.rs make sure
// every one of them decodes.
fn icon(pngs: &[&[u8]], wanted: u32) -> Option<Icon> {
    let mut icons: Vec<(u32, u32, Vec<u8>)> = pngs.iter().filter_map(|png| rgba(png)).collect();
    let sizes: Vec<u32> = icons.iter().map(|(width, _, _)| *width).collect();
    let (width, height, pixels) = icons.swap_remove(fitting(&sizes, wanted)?);
    Icon::from_rgba(pixels, width, height).ok()
}
