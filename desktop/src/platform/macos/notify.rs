//! Desktop notifications through UNUserNotificationCenter, which gpui wraps;
//! see ../gpui_notify.rs. A notification with a tab's tag replaces that
//! tab's last one, and a click comes back to kennel, which brings the window
//! up on that tab.
//!
//! macOS only lets an app bundle post notifications, so gpui shows none when
//! kennel runs as a bare binary (`cargo run`): only Kennel.app has them. The
//! first one asks you to allow kennel's notifications, as every app's does.

pub use crate::platform::gpui_notify::{
    Bus, close, connect, heard, identify, show, show_with_quit, signals,
};
