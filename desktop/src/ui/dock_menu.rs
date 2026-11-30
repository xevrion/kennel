// The menu kennel's icon in the Dock has on a Mac (a right click, or a
// long press): the tray's own items, the tabs waiting on you and the ones
// that finished, a new tab and the mini window, without what the Dock
// already has, showing kennel and quitting it, or what kennel's own menu
// has, its settings. Kept current the way the
// tray is: the model is rebuilt each time the workspace changes and handed
// on only when it differs, so nothing runs while the tabs stay as they are.

use gpui_kit::*;

use super::tray_model;
use super::workspace::Workspace;
use crate::tray::{Entry, TrayCommand, TrayModel, menu_label};

// A line picked, by its command's id (TrayCommand::id).
#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = dock, no_json)]
pub struct DockPick(pub String);

// A heading or a line with nothing to do: no handler takes it, so the menu
// shows it grey.
gpui_kit::actions!(dock, [DockNothing]);

pub fn start(workspace: &Entity<Workspace>, cx: &mut App) {
    if !crate::platform::window::DOCK_MENU {
        return;
    }
    let of = |workspace: &Workspace| TrayModel {
        mini: workspace.mini.is_some(),
        ..tray_model::model(&workspace.kennel)
    };
    let mut shown = dock_entries(&of(workspace.read(cx)));
    cx.set_dock_menu(menu(&shown));
    cx.observe(workspace, move |workspace, cx| {
        let entries = dock_entries(&of(workspace.read(cx)));
        // GPUI keeps every item's action for as long as kennel runs, so
        // the menu is only handed over again when it changed.
        if entries != shown {
            cx.set_dock_menu(menu(&entries));
            shown = entries;
        }
    })
    .detach();
    let workspace = workspace.downgrade();
    cx.on_action(move |pick: &DockPick, cx| {
        if let (Some(workspace), Some(command)) =
            (workspace.upgrade(), TrayCommand::from_id(&pick.0))
        {
            tray_model::run(&workspace, command, cx);
        }
    });
}

// The tray's menu without showing kennel and quitting, which the Dock has
// already, and settings, which kennel's menu has, and without the
// separators those leave at the ends.
fn dock_entries(model: &TrayModel) -> Vec<Entry> {
    let mut entries: Vec<Entry> = model
        .entries()
        .into_iter()
        .filter(|entry| {
            !matches!(
                entry,
                Entry::Item(
                    _,
                    Some(TrayCommand::Show | TrayCommand::Settings | TrayCommand::Quit)
                )
            )
        })
        .collect();
    entries.dedup_by(|a, b| *a == Entry::Separator && *b == Entry::Separator);
    while entries.first() == Some(&Entry::Separator) {
        entries.remove(0);
    }
    while entries.last() == Some(&Entry::Separator) {
        entries.pop();
    }
    entries
}

fn menu(entries: &[Entry]) -> Vec<MenuItem> {
    entries
        .iter()
        .map(|entry| match entry {
            Entry::Item(label, Some(command)) => {
                MenuItem::action(menu_label(label), DockPick(command.id()))
            }
            Entry::Item(label, None) | Entry::Heading(label) => {
                MenuItem::action(menu_label(label), DockNothing)
            }
            Entry::Separator => MenuItem::separator(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    // Not super::*: that brings in GPUI's own test attribute.
    use super::{Entry, TrayCommand, TrayModel, dock_entries};
    use crate::tray::Row;

    fn model(waiting: &[(u64, &str)]) -> TrayModel {
        TrayModel {
            waiting: waiting
                .iter()
                .map(|&(tab, label)| Row {
                    tab,
                    label: label.into(),
                })
                .collect(),
            finished: Vec::new(),
            awake: waiting.len(),
            blocked: waiting.len(),
            working: 0,
            sleepable: false,
            mini: false,
        }
    }

    // The Dock shows kennel and quits it itself, and kennel's menu opens
    // settings, so the menu leaves those out and starts on what it adds.
    #[test]
    fn the_dock_menu_is_the_trays_without_show_and_quit() {
        let entries = dock_entries(&model(&[(7, "api · claude")]));
        assert_eq!(entries[0], Entry::Heading("Waiting on you".into()));
        assert_eq!(
            entries[1],
            Entry::Item("api · claude".into(), Some(TrayCommand::ShowTab(7)))
        );
        let commands: Vec<_> = entries
            .iter()
            .filter_map(|entry| match entry {
                Entry::Item(_, command) => *command,
                _ => None,
            })
            .collect();
        assert!(!commands.contains(&TrayCommand::Show));
        assert!(!commands.contains(&TrayCommand::Quit));
        assert!(!commands.contains(&TrayCommand::Settings));
        assert!(commands.contains(&TrayCommand::NewTab));
        assert!(commands.contains(&TrayCommand::Mini));
        assert_ne!(entries.last(), Some(&Entry::Separator));
    }

    #[test]
    fn with_nobody_waiting_it_starts_on_a_new_tab() {
        let entries = dock_entries(&model(&[]));
        assert_eq!(
            entries[0],
            Entry::Item("New tab…".into(), Some(TrayCommand::NewTab))
        );
        assert!(!entries.windows(2).any(|w| w[0] == w[1]));
    }
}
