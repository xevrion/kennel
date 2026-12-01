//! Desktop notifications as Windows toasts, which gpui shows; see
//! ../gpui_notify.rs. A toast with a tab's tag replaces that tab's last one,
//! and a click on the toast comes back to kennel while it runs, which brings
//! the window up on that tab (whether a click in the notification center
//! later does is untested); with kennel gone, clicking one does nothing.
//!
//! Toasts belong to an AppUserModelID, `gpui_notify::APP_ID`, which
//! `identify` gives the process. gpui registers it under
//! HKCU\Software\Classes\AppUserModelId with the name "Kennel" the first
//! time a toast shows in each run, overwriting the "kennel" older versions
//! wrote, so toasts work without an installer; a Start menu shortcut carrying
//! the same id gives them kennel's icon too.

pub use crate::platform::gpui_notify::{
    Bus, close, connect, heard, identify, show, show_with_quit, signals,
};
