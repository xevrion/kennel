// No tray on macOS and Windows yet: 3e brings tray-icon's menu bar item and
// notification area icon. Until then kennel hears at once that nothing
// hosts an icon, so it points to the other ways to quit.

use async_channel::Sender;
use gpui_kit::App;

use super::{TrayCommand, TrayModel};

pub struct Tray;

impl Tray {
    pub fn start(_: TrayModel, commands: Sender<TrayCommand>, _: &App) -> Tray {
        let _ = commands.try_send(TrayCommand::Hosted(false));
        Tray
    }

    pub fn show(&self, _: TrayModel) {}
}
