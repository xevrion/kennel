use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::*;
use kennel::term::Activity;

use super::workspace::Workspace;
use crate::api::{self, Board, State};
use crate::app::{Kennel, Status, Tab};
use crate::usage;

// Keeps the doorbell's Board (api.rs) current for `kennel-desktop tabs` and
// `events`, as tray_model.rs keeps the tray: the tabs are looked at again
// each time the workspace changes, and published only when they differ, so
// nothing runs while the tabs stay as they are.
pub fn start(workspace: &Entity<Workspace>, board: Board, cx: &mut App) {
    let shown = Rc::new(RefCell::new(Shown {
        seen: Seen::default(),
        tabs: None,
        board,
        _wake: None,
    }));
    refresh(&shown, workspace, cx);
    cx.observe(workspace, move |workspace, cx| {
        refresh(&shown, &workspace, cx)
    })
    .detach();
}

// What the Board was last given, and the timer for the next look.
struct Shown {
    seen: Seen,
    tabs: Option<Vec<api::Tab>>,
    board: Board,
    _wake: Option<Task<()>>,
}

// Looks at the tabs and publishes them when they differ. A share or a
// "Braked" goes when its window starts over, which changes nothing in the
// workspace, so one timer looks again then (next_look). It only runs while
// one is shown.
fn refresh(shown: &Rc<RefCell<Shown>>, workspace: &Entity<Workspace>, cx: &mut App) {
    let now = usage::now();
    let ws = workspace.read(cx);
    let mut this = shown.borrow_mut();
    let model = look(&mut this.seen, ws, now);
    let wake = next_look(&ws.kennel, |id| ws.shown_until(id, now), now);
    if this.tabs.as_ref() != Some(&model) {
        this.tabs = Some(model.clone());
        this.board.publish(model, now);
    }
    let (shown, workspace) = (Rc::downgrade(shown), workspace.downgrade());
    this._wake = wake.map(|at| {
        cx.spawn(async move |cx| {
            let wait = Duration::from_secs((at - now).max(0) as u64);
            cx.background_executor().timer(wait).await;
            cx.update(|cx| {
                if let (Some(shown), Some(workspace)) = (shown.upgrade(), workspace.upgrade()) {
                    refresh(&shown, &workspace, cx);
                }
            });
        })
    });
}

// The soonest of the times ahead, by tab, when a share or a "Braked" goes
// (Workspace::shown_until).
fn next_look(kennel: &Kennel, until: impl Fn(u64) -> Option<i64>, now: i64) -> Option<i64> {
    kennel
        .tabs
        .iter()
        .filter_map(|tab| until(tab.id))
        .filter(|&at| at > now)
        .min()
}

fn look(seen: &mut Seen, workspace: &Workspace, now: i64) -> Vec<api::Tab> {
    seen.model(
        &workspace.kennel,
        |id| workspace.shown_shares(id, now).and_then(|s| s.five),
        |id| workspace.stopped_by_brake(id, now),
        now,
    )
}

pub fn state(tab: &Tab) -> State {
    match (&tab.status, tab.activity) {
        (Status::Running(_), Activity::Working) => State::Working,
        (Status::Running(_), Activity::Blocked) => State::Waiting,
        (Status::Running(_), Activity::Idle) => State::Awake,
        // Its program starts once undo's first copy is kept (undo.rs), and
        // waking it again would do nothing, so to a script it is awake.
        (Status::Holding { .. }, _) => State::Awake,
        (Status::Sleeping, _) => State::Asleep,
        (Status::Exited { .. } | Status::Failed(_), _) => State::Exited,
    }
}

// When each tab took the state it is in, in unix seconds, so a look that
// finds nothing new gives the same tabs as the last one.
#[derive(Default)]
struct Seen(HashMap<u64, (State, i64)>);

impl Seen {
    // `share` is a tab's share of its 5-hour window, `braked` whether a
    // brake holds it, both as its row shows them (ui/brake.rs).
    fn model(
        &mut self,
        kennel: &Kennel,
        share: impl Fn(u64) -> Option<f64>,
        braked: impl Fn(u64) -> bool,
        now: i64,
    ) -> Vec<api::Tab> {
        self.0.retain(|id, _| kennel.by_id(*id).is_some());
        kennel
            .tabs
            .iter()
            .enumerate()
            .map(|(index, tab)| {
                let state = state(tab);
                let place = kennel.place_of(index);
                api::Tab {
                    id: Some(tab.id),
                    name: tab.name(),
                    dir: tab.spec.cwd.to_string_lossy().into_owned(),
                    folder: api::folder_name(&kennel.folders, tab.spec.folder.as_deref()),
                    agent: tab.spec.label().to_string(),
                    session: tab.spec.session.clone(),
                    state,
                    since: Some(self.since(tab, state, now)),
                    asks: (state == State::Waiting)
                        .then(|| tab.asked.as_ref().map(|a| a.row.clone()))
                        .flatten(),
                    unseen: tab.unseen,
                    share: share(tab.id).map(|five| five.round().clamp(0., 100.) as u8),
                    brake: tab.spec.brake.map(|b| b.at),
                    brake_window: tab.spec.brake.map(|b| b.window),
                    braked: braked(tab.id),
                    active: kennel.active_here() == Some(index),
                    pinned: tab.spec.pinned,
                    shown: place.is_some(),
                    pane: place.map(|p| p as u8),
                    workspace: Some(kennel.spaces[kennel.space_of(index)].name.clone()),
                }
            })
            .collect()
    }

    // An agent's turn and its waiting are timed from when the tab saw
    // them change; the rest from when this first saw them.
    fn since(&mut self, tab: &Tab, state: State, now: i64) -> i64 {
        match self.0.get(&tab.id) {
            Some(&(was, since)) if was == state => since,
            _ => {
                let since = match state {
                    State::Working | State::Waiting => now - tab.changed.elapsed().as_secs() as i64,
                    _ => now,
                };
                self.0.insert(tab.id, (state, since));
                since
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use kennel::folders::Folder;
    use kennel::provider::Provider;
    use kennel::state::TabSpec;

    // Not super::*: that brings in GPUI's own test attribute.
    use super::{Activity, Kennel, Seen, State, Status, next_look};
    use crate::turns::Asked;

    #[test]
    fn the_tabs_are_looked_at_again_when_a_share_or_a_brake_runs_out() {
        let k = kennel(&["api", "docs"]);
        let (api, docs) = (k.tabs[0].id, k.tabs[1].id);
        let until = |id| match id {
            id if id == api => Some(900),
            id if id == docs => Some(400),
            _ => None,
        };
        assert_eq!(next_look(&k, until, 100), Some(400));
        assert_eq!(next_look(&k, until, 400), Some(900));
        // Nothing ahead: no timer, as at rest.
        assert_eq!(next_look(&k, until, 900), None);
        assert_eq!(next_look(&k, |_| None, 100), None);
    }

    fn kennel(names: &[&str]) -> Kennel {
        let missing = PathBuf::from("/nonexistent/kennel-state");
        let (mut kennel, _) = Kennel::load(missing, "/home/me".into(), "/".into());
        kennel.folders.push(Folder {
            id: "f1".into(),
            name: "work".into(),
            collapsed: false,
            env: Default::default(),
            parent: None,
            account: None,
            workspace: None,
            race: None,
        });
        for name in names {
            let spec = TabSpec {
                chosen_account: None,
                resume: None,
                name: Some(name.to_string()),
                cwd: format!("/home/me/{name}").into(),
                provider: Provider::Claude,
                session: Some("2f0c9a4e-1b2d-4c3e-8f90-a1b2c3d4e5f6".into()),
                folder: (*name == "api").then(|| "f1".into()),
                above: None,
                agent: None,
                note: None,
                pinned: false,
                screen: None,
                brake: Some(kennel::state::Brake::five_hour(30)),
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
    fn each_tab_says_its_state_folder_agent_and_share() {
        let k = kennel(&["api", "docs"]);
        let mut seen = Seen::default();
        let tabs = seen.model(
            &k,
            |id| (id == k.tabs[0].id).then_some(12.4),
            |_| false,
            100,
        );
        let api = tabs.iter().find(|t| t.name == "api").unwrap();
        assert_eq!(
            api.id,
            Some(k.tabs.iter().find(|t| t.name() == "api").unwrap().id)
        );
        assert_eq!(api.folder.as_deref(), Some("work"));
        assert_eq!(api.agent, "claude");
        assert_eq!(api.dir, "/home/me/api");
        assert_eq!(api.brake, Some(30));
        assert_eq!(api.state, State::Asleep);
        assert_eq!(api.since, Some(100));
        assert_eq!(tabs.iter().filter(|t| t.share == Some(12)).count(), 1);
        assert_eq!(tabs.iter().filter(|t| t.active).count(), 1);
    }

    #[test]
    fn a_look_that_finds_nothing_new_gives_the_same_tabs() {
        let k = kennel(&["api"]);
        let mut seen = Seen::default();
        let first = seen.model(&k, |_| None, |_| false, 100);
        let again = seen.model(&k, |_| None, |_| false, 160);
        assert_eq!(first, again, "since stays when the state does");
    }

    #[test]
    fn a_sleeping_tab_asks_nothing() {
        let mut k = kennel(&["api"]);
        let id = k.tabs[0].id;
        // A running tab needs a terminal, so this one only says it waits.
        k.set_activity(id, Activity::Blocked);
        k.by_id_mut(id).unwrap().asked = Some(Asked {
            row: "Run git push".into(),
            says: "wants to run git push".into(),
        });
        assert!(matches!(k.tabs[0].status, Status::Sleeping));
        let mut seen = Seen::default();
        let tabs = seen.model(&k, |_| None, |_| false, 100);
        // Asleep, it asks nothing, whatever was read before.
        assert_eq!(
            (tabs[0].state, tabs[0].asks.as_deref()),
            (State::Asleep, None)
        );
    }

    #[test]
    fn a_tab_waiting_for_its_first_copy_is_awake() {
        let mut k = kennel(&["api"]);
        let launch = kennel::launch::start(Provider::Shell, &k.tabs[0].spec.cwd).0;
        k.tabs[0].status = Status::Holding {
            launch: Box::new(launch),
            since: std::time::Instant::now(),
            _ticket: crate::undo::Ticket::detached(),
        };
        let tabs = Seen::default().model(&k, |_| None, |_| false, 100);
        assert_eq!(tabs[0].state, State::Awake);
    }

    #[test]
    fn a_closed_tab_is_forgotten() {
        let mut k = kennel(&["api", "docs"]);
        let mut seen = Seen::default();
        seen.model(&k, |_| None, |_| false, 100);
        assert_eq!(seen.0.len(), 2);
        let gone = k.tabs[1].id;
        k.tabs.retain(|t| t.id != gone);
        seen.model(&k, |_| None, |_| false, 200);
        assert_eq!(seen.0.len(), 1);
    }
}
