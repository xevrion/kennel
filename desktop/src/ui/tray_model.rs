use gpui_kit::*;
use kennel::term::Activity;
use kennel::text::fit;

use super::marks::Shape;
use super::workspace::{Overlay, Workspace};
use crate::actions::{NeedsYou, Quit, Settings};
use crate::app::Kennel;
use crate::notify;
use crate::tray::{NAME_WIDTH, Row, Tray, TrayCommand, TrayModel};

// Puts kennel in the tray and keeps it current. The model is rebuilt each
// time the workspace changes and sent on only when it differs, so the tray
// hears nothing while the tabs stay as they are.
pub fn start(workspace: &Entity<Workspace>, cx: &mut App) {
    let (commands, heard) = async_channel::unbounded();
    let of = |workspace: &Workspace| TrayModel {
        mini: workspace.mini.is_some(),
        ..model(&workspace.kennel)
    };
    let mut shown = of(workspace.read(cx));
    let tray = Tray::start(shown.clone(), commands, cx);
    cx.observe(workspace, move |workspace, cx| {
        let model = of(workspace.read(cx));
        if model != shown {
            shown = model.clone();
            tray.show(model);
        }
    })
    .detach();
    let workspace = workspace.clone();
    cx.spawn(async move |cx| {
        while let Ok(command) = heard.recv().await {
            cx.update(|cx| run(&workspace, command, cx));
        }
    })
    .detach();
}

pub fn model(kennel: &Kennel) -> TrayModel {
    let row = |&index: &usize| {
        let tab = &kennel.tabs[index];
        Row {
            tab: tab.id,
            label: format!(
                "{} · {}",
                fit(&tab.name(), NAME_WIDTH),
                notify::who(&tab.spec)
            ),
        }
    };
    let (waiting, finished): (Vec<usize>, Vec<usize>) = kennel
        .needing_you()
        .into_iter()
        .partition(|&index| kennel.tabs[index].activity == Activity::Blocked);
    // What alt+shift+z looks at first, short of reading the process tree,
    // which it does once asked.
    let sleepable = kennel.tabs.iter().enumerate().any(|(index, tab)| {
        index != kennel.active && tab.running() && tab.activity == Activity::Idle && tab.resumable()
    });
    let shapes = || kennel.tabs.iter().map(Shape::of);
    TrayModel {
        waiting: waiting.iter().map(row).collect(),
        finished: finished.iter().map(row).collect(),
        awake: kennel.running_count(),
        blocked: shapes().filter(|&shape| shape == Shape::Waiting).count(),
        working: shapes()
            .filter(|&shape| matches!(shape, Shape::Working | Shape::Starting))
            .count(),
        sleepable,
        mini: false,
    }
}

// Everything but sleeping brings the window up first, opening it again if
// it was closed; whether it comes to the front is the compositor's call.
pub(super) fn run(workspace: &Entity<Workspace>, command: TrayCommand, cx: &mut App) {
    match command {
        TrayCommand::Show => Workspace::reveal(workspace, cx, |_, _, _| {}),
        TrayCommand::ShowTab(id) => Workspace::reveal(workspace, cx, move |this, window, cx| {
            this.open_from_outside(id, window, cx);
        }),
        TrayCommand::NeedsYou => Workspace::reveal(workspace, cx, |this, window, cx| {
            this.close_open_overlay(window, cx);
            this.needs_you(&NeedsYou, window, cx);
        }),
        TrayCommand::NewTab => Workspace::reveal(workspace, cx, |this, window, cx| {
            this.close_open_overlay(window, cx);
            this.open_new_tab(window, cx);
        }),
        TrayCommand::Usage => Workspace::reveal(workspace, cx, |this, window, cx| {
            if !matches!(this.overlay, Some(Overlay::Usage)) {
                this.close_open_overlay(window, cx);
                this.open_usage(window, cx);
            }
        }),
        TrayCommand::SleepIdle => workspace.update(cx, |this, cx| this.sleep_idle_now(cx)),
        // Never brings the main window up: the point is to work elsewhere.
        TrayCommand::Mini => Workspace::toggle_mini(workspace, cx),
        // As cmd+, or ctrl+, does: settings already open take the keys,
        // and a dialog that holds them keeps them.
        TrayCommand::Settings => Workspace::reveal(workspace, cx, |this, window, cx| {
            this.settings(&Settings, window, cx);
        }),
        // Nothing to stop, nothing to ask: as alt+q does.
        TrayCommand::Quit if workspace.read(cx).kennel.running_count() == 0 => cx.quit(),
        TrayCommand::Quit => Workspace::reveal(workspace, cx, |this, window, cx| {
            this.quit(&Quit, window, cx);
        }),
        TrayCommand::Hosted(shown) => workspace.update(cx, |this, cx| this.set_tray(shown, cx)),
    }
}

impl Workspace {
    // Picked in the tray, a tab or the new tab dialog comes first, as with
    // `kennel-desktop open`.
    // A tab picked from outside the window (the tray, the mini window): the
    // keys go to it even when it is the tab already shown, which `show`
    // leaves as it is.
    pub(super) fn open_from_outside(
        &mut self,
        id: u64,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        self.close_open_overlay(window, cx);
        if let Some(index) = self.kennel.index_of(id) {
            self.show_quietly(index, cx);
            self.focus_active(window, cx);
        }
    }

    pub(super) fn close_open_overlay(&mut self, window: &mut Window, cx: &mut Context<Workspace>) {
        if self.overlay.is_some() {
            self.close_overlay(window, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use kennel::provider::Provider;
    use kennel::state::TabSpec;

    // Not super::*: that brings in GPUI's own test attribute.
    use super::{Activity, Kennel, Row, TrayModel, model};

    fn kennel(names: &[&str]) -> Kennel {
        let missing = PathBuf::from("/nonexistent/kennel-state");
        let (mut kennel, _) = Kennel::load(missing, "/home/me".into(), "/".into());
        for name in names {
            let spec = TabSpec {
                chosen_account: None,
                resume: None,
                name: Some(name.to_string()),
                cwd: format!("/home/me/{name}").into(),
                provider: Provider::Claude,
                session: None,
                folder: None,
                above: None,
                agent: None,
                note: None,
                pinned: false,
                screen: None,
                brake: None,
                forked_from: None,
                not_run: None,
                workspace: None,
                pane: None,
                account: None,
            };
            kennel.insert(spec, None);
        }
        kennel
    }

    fn labels(rows: &[Row]) -> Vec<&str> {
        rows.iter().map(|row| row.label.as_str()).collect()
    }

    #[test]
    fn tabs_that_need_you_split_into_waiting_and_finished() {
        let mut k = kennel(&["api", "docs", "web", "a_very_long_name_for_a_tab_in_kennel"]);
        let id = |k: &Kennel, i: usize| k.tabs[i].id;
        k.focus(0);
        // docs waits first, then the long one; web finished out of sight.
        let (docs, long, web) = (id(&k, 1), id(&k, 3), id(&k, 2));
        // An agent added from a preset is named as its vendor writes it.
        k.tabs[2].spec.provider = Provider::Shell;
        k.tabs[2].spec.agent = Some("opencode".into());
        k.set_activity(docs, Activity::Blocked);
        k.set_activity(web, Activity::Working);
        k.set_activity(web, Activity::Idle);
        k.set_activity(long, Activity::Blocked);
        let shown = model(&k);
        assert_eq!(
            labels(&shown.waiting),
            ["docs · Claude", "a_very_long_name_for_a_tab_in_k… · Claude"]
        );
        assert_eq!(shown.waiting[0].tab, docs);
        assert_eq!(labels(&shown.finished), ["web · OpenCode"]);
        assert!(shown.wants_you());
        // Nothing runs in a test, so nothing is awake or sleepable.
        assert_eq!((shown.awake, shown.sleepable), (0, false));

        // Answered, the tab leaves the list.
        k.set_activity(docs, Activity::Working);
        assert_eq!(model(&k).waiting.len(), 1);
    }

    #[test]
    fn a_quiet_kennel_shows_nothing_waiting() {
        assert_eq!(model(&kennel(&["api"])), TrayModel::default());
    }
}
