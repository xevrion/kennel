//! The count of tabs waiting on you on the app's icon: a number on the
//! Dock icon, the taskbar button flashing, a number in docks that show one
//! (platform::alert). Like the tray, it is worked out each time the
//! workspace changes and sent on only when it differs, so the system hears
//! nothing while the tabs stay as they are.

use gpui_kit::*;
use kennel::term::Activity;

use super::workspace::Workspace;
use crate::app::Kennel;
use crate::platform::alert;

pub fn start(workspace: &Entity<Workspace>, cx: &mut App) {
    // What the icon shows now, None until it has been told.
    let mut shown: Option<usize> = None;
    let mut update = move |workspace: &Entity<Workspace>, cx: &mut App| {
        let this = workspace.read(cx);
        let count = if this.prefs.badge {
            waiting(&this.kennel)
        } else {
            0
        };
        let Some(grew) = change(shown, count) else {
            return;
        };
        if show(workspace, count, grew, cx) {
            shown = Some(count);
        }
    };
    update(workspace, cx);
    cx.observe(workspace, move |workspace, cx| update(&workspace, cx))
        .detach();
}

// The tabs waiting on you, as the tray lists them and alt+u visits them:
// a snoozed tab is passed by. The tab you are looking at counts too, since
// leaving kennel doesn't answer it.
fn waiting(kennel: &Kennel) -> usize {
    (kennel.needing_you().into_iter())
        .filter(|&index| kennel.tabs[index].activity == Activity::Blocked)
        .count()
}

// From what the icon shows to `count`: None when the system needn't hear
// anything, else whether the count went up. The first count is always
// said, so a badge left by a kennel that crashed goes.
fn change(shown: Option<usize>, count: usize) -> Option<bool> {
    match shown {
        Some(shown) if shown == count => None,
        Some(shown) => Some(count > shown),
        None => Some(count > 0),
    }
}

// Windows flashes the window's own taskbar button, so it is handed the
// window while there is one.
fn show(workspace: &Entity<Workspace>, count: usize, grew: bool, cx: &mut App) -> bool {
    let this = workspace.read(cx);
    let (bus, handle) = (this.bus.clone(), this.window_handle());
    let in_window = handle.and_then(|handle| {
        handle
            .update(cx, |_, window, _| {
                alert::show_count(count, grew, bus.as_ref(), Some(window))
            })
            .ok()
    });
    in_window.unwrap_or_else(|| alert::show_count(count, grew, bus.as_ref(), None))
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::time::{Duration, SystemTime};

    use kennel::provider::Provider;
    use kennel::state::TabSpec;

    use super::{Activity, Kennel, change, waiting};
    use crate::attention::Until;

    fn kennel(tabs: usize) -> Kennel {
        let missing = PathBuf::from("/nonexistent/kennel-state");
        let (mut kennel, _) = Kennel::load(missing, "/home/me".into(), "/".into());
        for n in 0..tabs {
            let spec = TabSpec {
                chosen_account: None,
                resume: None,
                name: Some(format!("tab{n}")),
                cwd: format!("/home/me/tab{n}").into(),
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

    #[test]
    fn the_icon_counts_waits_but_not_snoozed_finished_or_busy_tabs() {
        let mut k = kennel(5);
        let id = |k: &Kennel, i: usize| k.tabs[i].id;
        assert_eq!(waiting(&k), 0);
        k.focus(0);
        k.set_activity(id(&k, 0), Activity::Blocked);
        k.set_activity(id(&k, 1), Activity::Blocked);
        k.set_activity(id(&k, 2), Activity::Working);
        // A finished tab you haven't looked at is news, not a wait.
        k.set_activity(id(&k, 3), Activity::Working);
        k.set_activity(id(&k, 3), Activity::Idle);
        // The open tab counts: leaving kennel doesn't answer it.
        assert_eq!(waiting(&k), 2);
        let hour = SystemTime::now() + Duration::from_secs(3600);
        k.nudges.snooze(id(&k, 1), Until::At(hour));
        k.set_activity(id(&k, 4), Activity::Blocked);
        assert_eq!(waiting(&k), 2);
        // A snooze that is over counts again.
        let past = SystemTime::now() - Duration::from_secs(1);
        k.nudges.snooze(id(&k, 1), Until::At(past));
        assert_eq!(waiting(&k), 3);
        // Answered, a tab leaves the count.
        k.set_activity(id(&k, 0), Activity::Working);
        assert_eq!(waiting(&k), 2);
    }

    #[test]
    fn the_system_hears_only_a_change() {
        // The first count is always said, even none.
        assert_eq!(change(None, 0), Some(false));
        assert_eq!(change(None, 2), Some(true));
        assert_eq!(change(Some(2), 2), None);
        assert_eq!(change(Some(2), 3), Some(true));
        assert_eq!(change(Some(3), 1), Some(false));
        assert_eq!(change(Some(1), 0), Some(false));
    }

    #[test]
    fn one_more_wait_while_kennel_is_behind_flashes_the_taskbar() {
        let flash = crate::platform::flash;
        // A tab waits while kennel is behind: the button flashes.
        let grew = change(Some(0), 1).unwrap();
        assert_eq!(flash(1, grew, false), Some(true));
        // Answering one of two leaves the flashing as it is.
        let grew = change(Some(2), 1).unwrap();
        assert_eq!(flash(1, grew, false), None);
        // The last answered stops it.
        let grew = change(Some(1), 0).unwrap();
        assert_eq!(flash(0, grew, false), Some(false));
        // In front, a new wait shows in the sidebar instead.
        let grew = change(Some(0), 1).unwrap();
        assert_eq!(flash(1, grew, true), None);
    }
}
