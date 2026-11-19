// The tray on Linux: a StatusNotifierItem on the session bus, which KDE,
// waybar, Noctalia and GNOME with the AppIndicator extension all show. A
// left click brings the window up and a right click opens the menu.

use async_channel::Sender;
use gpui_kit::{App, AppContext};
use ksni::menu::StandardItem;
use ksni::{Icon, MenuItem, Status, ToolTip, TrayMethods};

use super::{Entry, TrayCommand, TrayModel, rgba};

// Drawn for the pixel grid of each size by assets/tray/make.sh. The panel
// picks the size closest to its own; 44 and 48 px are 22 and 16 px panels at
// 2x scale.
const ICONS: [&[u8]; 6] = [
    include_bytes!("../../assets/tray/kennel-16.png"),
    include_bytes!("../../assets/tray/kennel-22.png"),
    include_bytes!("../../assets/tray/kennel-24.png"),
    include_bytes!("../../assets/tray/kennel-32.png"),
    include_bytes!("../../assets/tray/kennel-44.png"),
    include_bytes!("../../assets/tray/kennel-48.png"),
];
const ATTENTION_ICONS: [&[u8]; 6] = [
    include_bytes!("../../assets/tray/kennel-attention-16.png"),
    include_bytes!("../../assets/tray/kennel-attention-22.png"),
    include_bytes!("../../assets/tray/kennel-attention-24.png"),
    include_bytes!("../../assets/tray/kennel-attention-32.png"),
    include_bytes!("../../assets/tray/kennel-attention-44.png"),
    include_bytes!("../../assets/tray/kennel-attention-48.png"),
];

pub struct Tray {
    models: Sender<TrayModel>,
}

impl Tray {
    pub fn start(model: TrayModel, commands: Sender<TrayCommand>, cx: &App) -> Tray {
        let (models, newer) = async_channel::unbounded::<TrayModel>();
        cx.background_spawn(async move {
            let item = Item {
                model,
                commands: commands.clone(),
                icons: pixmaps(&ICONS),
                attention: pixmaps(&ATTENTION_ICONS),
            };
            // Started before the panel, as at login, the icon appears once
            // the panel does. With no tray at all it waits on the bus and
            // costs nothing, and says so through watcher_offline; with no
            // bus it is simply never there.
            let Ok(handle) = item.assume_sni_available(true).spawn().await else {
                let _ = commands.try_send(TrayCommand::Hosted(false));
                return;
            };
            while let Ok(mut model) = newer.recv().await {
                // Only the newest one matters.
                while let Ok(next) = newer.try_recv() {
                    model = next;
                }
                if handle.update(|item| item.model = model).await.is_none() {
                    break;
                }
            }
            // `Tray` was dropped. ksni's service would outlive its handle and
            // keep the icon up, so close its connection, which takes the
            // icon off every panel.
            handle.shutdown().await;
        })
        .detach();
        Tray { models }
    }

    pub fn show(&self, model: TrayModel) {
        let _ = self.models.try_send(model);
    }
}

struct Item {
    model: TrayModel,
    commands: Sender<TrayCommand>,
    icons: Vec<Icon>,
    attention: Vec<Icon>,
}

impl Item {
    fn send(&self, command: TrayCommand) {
        let _ = self.commands.try_send(command);
    }
}

impl ksni::Tray for Item {
    fn id(&self) -> String {
        "kennel".into()
    }

    fn title(&self) -> String {
        "kennel".into()
    }

    fn activate(&mut self, _x: i32, _y: i32) {
        self.send(TrayCommand::Show);
    }

    // The StatusNotifierWatcher is what panels with a tray run. ksni calls
    // these only on a change: when registering found one, nothing is said,
    // and kennel takes the tray as there from the start.
    fn watcher_online(&self) {
        self.send(TrayCommand::Hosted(true));
    }

    // Keeps waiting: a panel restarting, or a tray extension turned on
    // later, brings the icon back.
    fn watcher_offline(&self, _reason: ksni::OfflineReason) -> bool {
        self.send(TrayCommand::Hosted(false));
        true
    }

    fn status(&self) -> Status {
        if self.model.wants_you() {
            Status::NeedsAttention
        } else {
            Status::Active
        }
    }

    // The dot goes on the main icon too: not every panel shows the
    // attention icon.
    fn icon_pixmap(&self) -> Vec<Icon> {
        if self.model.wants_you() {
            self.attention.clone()
        } else {
            self.icons.clone()
        }
    }

    fn attention_icon_pixmap(&self) -> Vec<Icon> {
        self.attention.clone()
    }

    fn tool_tip(&self) -> ToolTip {
        ToolTip {
            title: "kennel".into(),
            description: self.model.tooltip(),
            ..ToolTip::default()
        }
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        self.model.entries().into_iter().map(menu_item).collect()
    }
}

// dbusmenu has no section titles, so a heading is a greyed-out item.
fn menu_item(entry: Entry) -> MenuItem<Item> {
    let (label, command) = match entry {
        Entry::Item(label, command) => (label, command),
        Entry::Heading(label) => (label, None),
        Entry::Separator => return MenuItem::Separator,
    };
    StandardItem {
        label: mnemonic_free(&label),
        enabled: command.is_some(),
        activate: Box::new(move |item: &mut Item| {
            if let Some(command) = command {
                item.send(command);
            }
        }),
        ..StandardItem::default()
    }
    .into()
}

// Menus read one underscore as "the next letter is the access key" and drop
// it; a doubled one shows as itself, as in a tab named "fix_login".
fn mnemonic_free(label: &str) -> String {
    label.replace('_', "__")
}

// ARGB32 in network byte order, as the specification wants.
fn pixmaps(pngs: &[&[u8]]) -> Vec<Icon> {
    pngs.iter()
        .filter_map(|png| rgba(png))
        .map(|(width, height, pixels)| Icon {
            width: width as i32,
            height: height as i32,
            data: pixels
                .as_chunks::<4>()
                .0
                .iter()
                .flat_map(|&[r, g, b, a]| [a, r, g, b])
                .collect(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tray::Row;

    #[test]
    fn every_bundled_icon_decodes_at_its_size() {
        for set in [&ICONS, &ATTENTION_ICONS] {
            let sizes: Vec<(i32, i32)> = pixmaps(set).iter().map(|i| (i.width, i.height)).collect();
            assert_eq!(
                sizes,
                [(16, 16), (22, 22), (24, 24), (32, 32), (44, 44), (48, 48)]
            );
        }
    }

    #[test]
    fn only_the_attention_icon_has_the_amber_dot() {
        // Mostly red and green with little blue, and opaque: the dot.
        let amber = |icons: &[Icon]| {
            icons.iter().all(|icon| {
                icon.data
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .any(|&[a, r, g, b]| a == 255 && r > 200 && g > 120 && b < 60)
            })
        };
        assert!(amber(&pixmaps(&ATTENTION_ICONS)));
        assert!(!amber(&pixmaps(&ICONS)));
    }

    #[test]
    fn underscores_in_tab_names_show() {
        assert_eq!(mnemonic_free("fix_login · claude"), "fix__login · claude");
        assert_eq!(mnemonic_free("show kennel"), "show kennel");
    }

    #[test]
    fn headings_are_greyed_and_separators_kept() {
        let model = TrayModel {
            waiting: vec![Row {
                tab: 4,
                label: "api_fix · codex".into(),
            }],
            ..TrayModel::default()
        };
        let items: Vec<MenuItem<Item>> = model.entries().into_iter().map(menu_item).collect();
        let shown: Vec<(String, bool)> = items
            .iter()
            .map(|item| match item {
                MenuItem::Standard(item) => (item.label.clone(), item.enabled),
                _ => ("--".into(), false),
            })
            .collect();
        assert_eq!(shown[2], ("Waiting on you".into(), false));
        assert_eq!(shown[3], ("api__fix · codex".into(), true));
        assert_eq!(shown[1], ("--".into(), false));
    }
}
