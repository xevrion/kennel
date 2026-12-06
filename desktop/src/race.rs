// Races in the window's model: the sidebar folder that holds one, the
// lanes' tabs found by where they run, and each lane's state worked out
// from its tab every time it is asked (kennel::race says the words and runs
// git). The dialog, the compare view, keeping and tidying are in
// ui/race.rs; nothing here draws.

use std::path::{Path, PathBuf};

use kennel::folders::{Folder, Place};
use kennel::handoff::{self, Account, Target};
use kennel::launch::ACCOUNT_VARS;
use kennel::paths::tilde;
use kennel::platform;
use kennel::provider::Provider;
use kennel::race::{self, Lane, Race, Seen, State};
use kennel::spaces;
use kennel::term::Activity;
use kennel::text::fit;

use crate::app::{Kennel, Status, Tab};

// What a lane is said to be when no tab runs there and none was closed:
// the record was saved, and kennel stopped before the tab started.
pub const NEVER_STARTED: &str = "Kennel stopped before it started";

// One lane as the sidebar and the compare view show it.
#[derive(Clone, Debug, PartialEq)]
pub struct LaneNow {
    pub index: usize,
    // The tab running in its worktree, if any.
    pub tab: Option<u64>,
    pub state: State,
}

// One lane the dialog will start: what runs, the folder or workspace whose
// variables give it its account (neither for the race folder's own), and
// how it is named on its row and in its branch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub provider: Provider,
    pub account: Option<String>,
    pub space: Option<String>,
    pub label: String,
}

impl Choice {
    pub fn own(provider: Provider) -> Choice {
        Choice {
            provider,
            account: None,
            space: None,
            label: provider.label().to_string(),
        }
    }

    fn from_target(target: Target, place: Option<&str>) -> Choice {
        let account = target.folder.filter(|f| Some(f.as_str()) != place);
        Choice {
            provider: target.provider,
            account,
            space: target.workspace,
            label: target.label,
        }
    }

    // The label as the dialog shows it, the agent by its product's name:
    // "Claude in Work" for the stored "claude in Work".
    pub fn shown(&self) -> String {
        match self.label.strip_prefix(self.provider.label()) {
            Some(rest) if rest.is_empty() || rest.starts_with(' ') => {
                format!("{}{rest}", self.provider.name())
            }
            _ => self.label.clone(),
        }
    }

    // The part of the lane's branch after the race's prefix.
    pub fn branch_label(&self) -> String {
        self.label.replace(" in ", " ")
    }
}

impl Tab {
    // What a race needs to know of the tab: kennel::race::Seen.
    pub fn seen(&self) -> Seen {
        // A tab loaded from tabs.json with a session had its turns before
        // this run; one made now has to finish one first.
        let finished = self.turns > 0 || (!self.fresh && self.spec.session.is_some());
        match &self.status {
            Status::Holding { .. } => Seen::Starting,
            Status::Running(run) if !run.started => Seen::Starting,
            Status::Exited { .. } => Seen::Exited { finished },
            Status::Failed(why) => Seen::Failed(why.clone()),
            // A sleeping tab's activity is idle (Tab::stop).
            Status::Running(_) | Status::Sleeping => match self.activity {
                Activity::Working => Seen::Working,
                Activity::Blocked => Seen::Quiet { finished: true },
                Activity::Idle => Seen::Quiet { finished },
            },
        }
    }
}

impl Kennel {
    pub fn race(&self, folder: &str) -> Option<&Race> {
        self.folder(folder)?.race.as_ref()
    }

    // The race folders, in the sidebar's list order.
    pub fn race_folders(&self) -> Vec<String> {
        self.folders
            .iter()
            .filter(|f| f.race.is_some())
            .map(|f| f.id.clone())
            .collect()
    }

    // Whether every lane of the race in `folder` is done or failed.
    pub fn race_finished(&self, folder: &str) -> bool {
        let lanes = self.lanes_now(folder, |_| true);
        !lanes.is_empty() && lanes.iter().all(|l| l.state.finished())
    }

    // The races that are finished now: at load, those whose lanes all
    // finished in an earlier run, whose "all done" was said then.
    pub fn finished_races(&self) -> Vec<String> {
        (self.race_folders().into_iter())
            .filter(|f| self.race_finished(f))
            .collect()
    }

    // The tab running in a lane's worktree: an awake one before one that
    // sleeps, wherever it sits in the sidebar.
    pub fn lane_tab(&self, lane: &Lane) -> Option<&Tab> {
        let at = |t: &&Tab| {
            platform::same_path(&t.spec.cwd, &lane.path) || t.spec.cwd.starts_with(&lane.path)
        };
        let mut found = self.tabs.iter().filter(at);
        let first = found.next()?;
        Some(
            std::iter::once(first)
                .chain(found)
                .find(|t| t.awake())
                .unwrap_or(first),
        )
    }

    // The race and lane a tab runs in, by its folder.
    pub fn race_of(&self, id: u64) -> Option<(String, usize)> {
        let tab = self.by_id(id)?;
        self.folders.iter().find_map(|f| {
            let lane = f.race.as_ref()?.lane_at(&tab.spec.cwd)?;
            Some((f.id.clone(), lane))
        })
    }

    // Every lane of the race with its state. `there` says whether a
    // worktree folder is still there; the sidebar, drawn every frame, says
    // yes without looking, and the compare view looks.
    pub fn lanes_now(&self, folder: &str, there: impl Fn(&Path) -> bool) -> Vec<LaneNow> {
        let Some(race) = self.race(folder) else {
            return Vec::new();
        };
        let made = !self.racing.contains(folder);
        race.lanes
            .iter()
            .enumerate()
            .map(|(index, lane)| {
                let tab = self.lane_tab(lane);
                let seen = match tab {
                    Some(tab) => tab.seen(),
                    None if self.closed_in(&lane.path) => Seen::NoTab,
                    None => Seen::Failed(NEVER_STARTED.into()),
                };
                let state = race::state(index, race.kept, there(&lane.path), made, &seen);
                LaneNow {
                    index,
                    tab: tab.map(|t| t.id),
                    state,
                }
            })
            .collect()
    }

    // Whether a tab closed lately ran in `path`.
    fn closed_in(&self, path: &Path) -> bool {
        self.closed
            .iter()
            .any(|c| platform::same_path(&c.tab.cwd, path) || c.tab.cwd.starts_with(path))
    }

    // "2 of 3 done" for the race folder's row; none for a folder that
    // holds no race.
    pub fn race_tally(&self, folder: &str) -> Option<String> {
        self.race(folder)?;
        if self.racing.contains(folder) {
            return Some("starting".into());
        }
        let states: Vec<State> = self
            .lanes_now(folder, |_| true)
            .into_iter()
            .map(|l| l.state)
            .collect();
        if let Some(kept) = self.race(folder).and_then(|r| r.kept) {
            return Some(format!("kept {}", kept + 1));
        }
        Some(race::tally(&states))
    }

    // What a lane can run on: claude and codex on the account `place` gives
    // them, then each account another workspace or folder sets for either,
    // once per config folder, as "Continue in..." lists them
    // (Kennel::account_places). A race's folders are never one.
    // Choices a lane can't run on faithfully are left out (race_leaks).
    pub fn race_choices(&self, place: Place) -> Vec<Choice> {
        (self.every_race_choice(place).into_iter())
            .filter(|c| self.race_leaks(place, c).is_empty())
            .collect()
    }

    // The choices race_choices leaves out, each with the variables a lane
    // on it would wrongly get, for the dialog to say why.
    pub fn race_left_out(&self, place: Place) -> Vec<(String, Vec<String>)> {
        (self.every_race_choice(place).into_iter())
            .map(|c| {
                let leaks = self.race_leaks(place, &c);
                (c.label, leaks)
            })
            .filter(|(_, leaks)| !leaks.is_empty())
            .collect()
    }

    fn every_race_choice(&self, place: Place) -> Vec<Choice> {
        let in_race = |id: &str| {
            self.folder(id).is_some_and(|f| {
                f.race.is_some() || f.parent.as_deref().is_some_and(|p| self.race(p).is_some())
            })
        };
        let accounts: Vec<Account> = self
            .account_places()
            .into_iter()
            .filter(|a| !a.folder.as_deref().is_some_and(in_race))
            .collect();
        let roots = self.roots(place);
        let mut out = vec![Choice::own(Provider::Claude)];
        out.extend(
            handoff::targets(Provider::Claude, &roots, place.folder, &accounts)
                .into_iter()
                .map(|t| Choice::from_target(t, place.folder)),
        );
        out
    }

    // Where a choice's account comes from: its folder or workspace, None
    // for the race folder's own.
    fn choice_place<'a>(choice: &'a Choice) -> Option<Place<'a>> {
        match (&choice.account, &choice.space) {
            (Some(folder), _) => Some(Place::at(Some(folder))),
            (None, Some(space)) => Some(Place::loose(Some(space))),
            (None, None) => None,
        }
    }

    // Where a race made in `parent` sits: in that folder, else loose in the
    // workspace on screen, as begin_race puts it.
    pub fn race_place<'a>(&'a self, parent: Option<&'a str>) -> Place<'a> {
        match parent.filter(|p| self.folder(p).is_some()) {
            Some(folder) => Place::at(Some(folder)),
            None => self.loose_here(),
        }
    }

    // The variables the race's place sets that a tab on the choice's
    // account would not start with. A lane's folder sits inside the race
    // folder, so its tab would get them too: an ANTHROPIC_API_KEY from a
    // Work workspace would bill a lane labelled Personal to Work. kennel
    // can't take a variable away from a tab, only set one, so such a lane
    // isn't offered. The account variables aren't among them: begin_race
    // sets those on the lane's folder to what a tab there has.
    pub fn race_leaks(&self, place: Place, choice: &Choice) -> Vec<String> {
        let Some(target) = Self::choice_place(choice) else {
            return Vec::new();
        };
        let theirs: Vec<String> = self.vars(target).into_iter().map(|(k, _)| k).collect();
        (self.vars(place).into_iter())
            .map(|(k, _)| k)
            .filter(|k| !theirs.contains(k) && !ACCOUNT_VARS.contains(&k.as_str()))
            .collect()
    }

    // The race folder, inside `parent`, with its record, saved before git
    // runs so a kennel that stops halfway knows which worktrees it made. A
    // lane on another account gets a folder of its own inside it, carrying
    // exactly that account's variables over the race folder's: every one a
    // tab there starts with, and an account variable the race's place sets
    // and the account doesn't set to what a tab there has instead
    // (account_value), so neither config folder comes from the race's
    // place. A choice race_leaks names isn't one this is given. Returns the race
    // folder's id; git is making it until race_made or race_refused.
    pub fn begin_race(
        &mut self,
        parent: Option<String>,
        mut race: Race,
        choices: &[Choice],
    ) -> String {
        let name = fit(
            race.task.lines().next().unwrap_or("race"),
            kennel::sets::NAME_MAX,
        );
        let mut folder = Folder::new(&name);
        let parent = parent.filter(|p| self.folder(p).is_some());
        let around: Vec<String> = (self.vars(self.race_place(parent.as_deref())).into_iter())
            .map(|(k, _)| k)
            .collect();
        match &parent {
            Some(_) => folder.parent = parent.clone(),
            None => folder.workspace = spaces::id_for(&self.spaces, self.space),
        }
        let id = folder.id.clone();
        let mut inner = Vec::new();
        for (lane, choice) in race.lanes.iter_mut().zip(choices) {
            // The account's variables, as a tab there would start with them
            // (its workspace's, then its folders'), and the name it goes by.
            let (vars, name) = if let Some(account) = choice.account.as_deref() {
                let Some(source) = self.folder(account) else {
                    continue;
                };
                lane.env = Some(account.to_string());
                let name = source.account.clone().unwrap_or(source.name.clone());
                (self.vars(Place::at(Some(account))), name)
            } else if let Some(space) = choice.space.as_deref() {
                let Some(source) = self.spaces.iter().find(|s| s.id == space) else {
                    continue;
                };
                lane.space = Some(space.to_string());
                let name = self
                    .space_account_name_of(space)
                    .unwrap_or(source.name.clone());
                (self.vars(Place::loose(Some(space))), name)
            } else {
                continue;
            };
            let mut own = Folder::new(&choice.label);
            own.parent = Some(id.clone());
            for provider in [Provider::Claude, Provider::Codex] {
                let Some(key) = kennel::folders::account_key(provider) else {
                    continue;
                };
                if around.iter().any(|k| k == key) && !vars.iter().any(|(k, _)| k == key) {
                    let roots = kennel::launch::Roots::new(&self.home, &vars);
                    if let Some(dir) = roots.dir(provider) {
                        let value = self.account_value(provider, dir);
                        own.env.insert(key.to_string(), value);
                    }
                }
            }
            own.env.extend(vars);
            own.account = Some(name);
            lane.folder = Some(own.id.clone());
            inner.push(own);
        }
        folder.race = Some(race);
        self.folders.push(folder);
        self.folders.extend(inner);
        self.racing.insert(id.clone());
        id
    }

    // Git made every lane.
    pub fn race_made(&mut self, id: &str) {
        self.racing.remove(id);
    }

    // Git refused a lane, and kennel took the others back: the race folder
    // and the folders made for its lanes go. No tab is in them yet.
    pub fn race_refused(&mut self, id: &str) {
        self.racing.remove(id);
        let inner: Vec<String> = self
            .folders
            .iter()
            .filter(|f| f.parent.as_deref() == Some(id))
            .map(|f| f.id.clone())
            .collect();
        for folder in inner.iter().map(String::as_str).chain([id]) {
            self.delete_folder(folder);
        }
    }

    // The sidebar folder a lane's tab starts in: its own account's, while
    // that is still there, else the race folder.
    pub fn lane_folder(&self, race_folder: &str, lane: &Lane) -> String {
        lane.folder
            .clone()
            .filter(|f| self.folder(f).is_some())
            .unwrap_or_else(|| race_folder.to_string())
    }

    pub fn set_kept(&mut self, folder: &str, lane: usize) {
        if let Some(race) = self
            .folders
            .iter_mut()
            .find(|f| f.id == folder)
            .and_then(|f| f.race.as_mut())
            && lane < race.lanes.len()
        {
            race.kept = Some(lane);
        }
    }

    // "Claude · work" for a lane on another account, "Codex" otherwise.
    pub fn lane_label(&self, lane: &Lane) -> String {
        let folder = lane.env.as_deref().and_then(|f| self.folder(f));
        let space = lane.space.as_deref().and_then(|id| {
            let space = self.spaces.iter().find(|s| s.id == id)?;
            Some(self.space_account_name_of(id).unwrap_or(space.name.clone()))
        });
        match folder.map(|f| f.name.clone()).or(space) {
            Some(account) => format!("{} · {}", lane.agent.name(), fit(&account, 20)),
            None => lane.agent.name().to_string(),
        }
    }
}

// The lanes' worktree folders, beside the clone, from their branches.
pub fn lane_paths(main: &Path, branches: &[String]) -> Vec<PathBuf> {
    branches
        .iter()
        .map(|b| kennel::git::worktree_path(main, b))
        .collect()
}

// What the dialog says when the folder has changes the lanes won't have.
pub fn uncommitted_line(base: &str) -> String {
    let short: String = base.chars().take(7).collect();
    format!("Your uncommitted changes aren't in the race. Each lane starts from {short}.")
}

// What the dialog says about the accounts race_left_out leaves out.
pub fn left_out_line(left: &[(String, Vec<String>)]) -> Option<String> {
    let mut keys: Vec<&str> = Vec::new();
    for key in left.iter().flat_map(|(_, k)| k) {
        if !keys.contains(&key.as_str()) {
            keys.push(key);
        }
    }
    let labels: Vec<&str> = left.iter().map(|(l, _)| l.as_str()).collect();
    let (names, verb) = match labels.as_slice() {
        [] => return None,
        [one] => (one.to_string(), "isn't"),
        [rest @ .., last] => (format!("{} and {last}", rest.join(", ")), "aren't"),
    };
    let those = if keys.len() == 1 {
        "that variable"
    } else {
        "those variables"
    };
    Some(format!(
        "{names} {verb} offered: this place sets {}, and a lane here would start with {those} on top of its own account.",
        keys.join(", ")
    ))
}

// What the compare view's keep question says about home, or why it can't.
pub fn blocked_words(blocked: &race::Blocked, home: &Path, user_home: &Path) -> String {
    let at = tilde(home, user_home);
    match blocked {
        race::Blocked::Changes => format!("Commit or stash your changes in {at} first."),
        race::Blocked::Halfway(what) => format!("{at} has {what} in progress. Finish it first."),
        race::Blocked::Gone => format!("{at} isn't a Git checkout any more."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kennel::state::TabSpec;
    use std::time::Instant;

    // The test's home and paths under it, whole on every system.
    fn me(rel: &str) -> PathBuf {
        crate::under(&crate::whole("home/me"), rel)
    }

    fn kennel() -> Kennel {
        let missing = PathBuf::from("/nonexistent/kennel-state");
        let (k, _) = Kennel::load(missing, me(""), "/".into());
        k
    }

    fn lane(name: &str, agent: Provider) -> Lane {
        Lane {
            branch: format!("race/t-{name}"),
            path: me(&format!("api.worktrees/race-t-{name}")),
            agent,
            env: None,
            space: None,
            folder: None,
        }
    }

    fn spec(cwd: &Path, provider: Provider, folder: &str) -> TabSpec {
        TabSpec {
            chosen_account: None,
            resume: None,
            name: None,
            cwd: cwd.to_path_buf(),
            provider,
            session: None,
            folder: Some(folder.into()),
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
        }
    }

    fn a_race(k: &mut Kennel, names: &[(&str, Provider)]) -> String {
        let mut race = Race::new("Fix the login redirect", &me("api"), "abc", None, 1);
        race.lanes = names.iter().map(|(n, p)| lane(n, *p)).collect();
        let choices: Vec<Choice> = names.iter().map(|(_, p)| Choice::own(*p)).collect();
        k.begin_race(None, race, &choices)
    }

    fn states(k: &Kennel, id: &str) -> Vec<State> {
        k.lanes_now(id, |_| true)
            .into_iter()
            .map(|l| l.state)
            .collect()
    }

    // Stand-in agents: one finishes a turn and waits, one is at work, one
    // exits before it finishes, one fails to start and one is closed.
    #[test]
    fn lane_states_come_from_their_tabs() {
        let mut k = kennel();
        let names = [
            ("done", Provider::Claude),
            ("working", Provider::Codex),
            ("exits", Provider::Claude),
            ("fails", Provider::Codex),
        ];
        let id = a_race(&mut k, &names);
        // While git makes the worktrees every lane is starting.
        assert!(states(&k, &id).iter().all(|s| *s == State::Starting));
        assert_eq!(k.race_tally(&id).as_deref(), Some("starting"));
        k.race_made(&id);
        let race = k.race(&id).unwrap().clone();
        let ids: Vec<u64> = race
            .lanes
            .iter()
            .map(|l| {
                let i = k.insert(spec(&l.path, l.agent, &id), None);
                k.tabs[i].id
            })
            .collect();
        // Started, nothing heard yet: running, as a fresh tab can't be done.
        assert!(states(&k, &id).iter().all(|s| *s == State::Running));
        for &tab in &ids[..3] {
            k.set_activity(tab, Activity::Working);
        }
        k.set_activity(ids[0], Activity::Idle);
        k.exited(ids[2], 0, Vec::new());
        k.by_id_mut(ids[3]).unwrap().status = Status::Failed("codex isn't installed".into());
        let now = states(&k, &id);
        assert_eq!(now[0], State::Done);
        assert_eq!(now[1], State::Running);
        assert_eq!(
            now[2],
            State::Failed("It exited before it finished a turn".into())
        );
        assert_eq!(now[3], State::Failed("codex isn't installed".into()));
        assert_eq!(k.race_tally(&id).as_deref(), Some("3 of 4 done"));
        // Typed to again, a done lane runs again.
        k.set_activity(ids[0], Activity::Working);
        assert_eq!(states(&k, &id)[0], State::Running);
        k.set_activity(ids[0], Activity::Blocked);
        assert_eq!(states(&k, &id)[0], State::Done);
        assert_eq!(k.race_of(ids[1]), Some((id.clone(), 1)));
        // A gone worktree shows as gone.
        let gone = k.lanes_now(&id, |p| !p.ends_with("race-t-working"));
        assert_eq!(gone[1].state, State::Gone);
        k.set_kept(&id, 0);
        let now = states(&k, &id);
        assert_eq!(now[0], State::Kept);
        assert!(now[1..].iter().all(|s| *s == State::SetAside));
        assert_eq!(k.race_tally(&id).as_deref(), Some("kept 1"));
        let _ = Instant::now();
    }

    // Saved halfway: the record lists lanes but no tab runs in them. They
    // load as failed with what happened said, so the compare view offers
    // Remove and Start; a lane whose tab was closed is closed.
    #[test]
    fn a_race_saved_before_its_tabs_started_loads_as_failed_lanes() {
        let state = tempfile::tempdir().unwrap();
        let mut k = {
            let (k, _) = Kennel::load(state.path().into(), me(""), "/".into());
            k
        };
        let id = a_race(
            &mut k,
            &[("one", Provider::Claude), ("two", Provider::Codex)],
        );
        let lane_two = k.race(&id).unwrap().lanes[1].path.clone();
        k.save().unwrap();
        let (mut again, warning) = Kennel::load(state.path().into(), me(""), "/".into());
        assert_eq!(warning, None);
        // Nothing is being made in this run.
        assert!(again.racing.is_empty());
        assert_eq!(again.race(&id), k.race(&id));
        let never = State::Failed(NEVER_STARTED.into());
        assert_eq!(states(&again, &id), [never.clone(), never]);
        // One lane's tab closed lately is closed, not failed.
        let mut closed = spec(&lane_two, Provider::Codex, &id);
        closed.session = Some("s".into());
        again.closed.push(kennel::closed::Closed::new(closed, None));
        assert_eq!(states(&again, &id)[1], State::Closed);
        // A tab reopened on its session had its turns before: done.
        let mut reopened = spec(&lane_two, Provider::Codex, &id);
        reopened.session = Some("s".into());
        let i = again.insert(reopened, None);
        assert!(!again.tabs[i].fresh);
        assert_eq!(states(&again, &id)[1], State::Done);
    }

    // A race whose lanes all finished before a restart said "all done"
    // then; its lanes resume finished, and the toast isn't said again. A
    // race with a lane still to finish its first turn is waited on.
    #[test]
    fn a_race_finished_before_a_restart_is_known_as_finished_at_load() {
        let state = tempfile::tempdir().unwrap();
        let (mut k, _) = Kennel::load(state.path().into(), me(""), "/".into());
        let done = a_race(&mut k, &[("a", Provider::Claude), ("b", Provider::Codex)]);
        let waiting = a_race(&mut k, &[("c", Provider::Claude), ("d", Provider::Codex)]);
        for (id, sessions) in [(&done, [true, true]), (&waiting, [true, false])] {
            k.race_made(id);
            let race = k.race(id).unwrap().clone();
            for (lane, session) in race.lanes.iter().zip(sessions) {
                let mut tab = spec(&lane.path, lane.agent, id);
                tab.session = session.then(|| "s".to_string());
                k.insert(tab, None);
            }
        }
        k.save().unwrap();
        let (again, _) = Kennel::load(state.path().into(), me(""), "/".into());
        assert_eq!(again.finished_races(), std::slice::from_ref(&done));
        assert!(again.race_finished(&done));
        assert!(!again.race_finished(&waiting));
    }

    #[test]
    fn a_choice_shows_its_agent_by_name_only_where_the_label_names_it() {
        let shown = |label: &str| {
            let mut c = Choice::own(Provider::Claude);
            c.label = label.into();
            c.shown()
        };
        assert_eq!(shown("claude"), "Claude");
        assert_eq!(shown("claude in Work"), "Claude in Work");
        assert_eq!(shown("claudex"), "claudex");
        assert_eq!(shown("my claude"), "my claude");
        assert_eq!(Choice::own(Provider::Codex).shown(), "Codex");
    }

    #[test]
    fn a_lane_on_another_account_runs_in_a_folder_with_its_variables() {
        let mut k = kennel();
        let work = k.new_folder("work");
        if let Some(f) = k.folders.iter_mut().find(|f| f.id == work) {
            f.env
                .insert("CLAUDE_CONFIG_DIR".into(), "~/.claude-work".into());
        }
        let choices = k.race_choices(k.loose_here());
        let labels: Vec<&str> = choices.iter().map(|c| c.label.as_str()).collect();
        assert_eq!(labels, ["claude", "codex", "claude in work"]);
        assert_eq!(choices[2].account.as_deref(), Some(work.as_str()));
        assert_eq!(choices[2].branch_label(), "claude work");

        let mut race = Race::new("t", &me("api"), "abc", None, 1);
        race.lanes = vec![
            lane("claude", Provider::Claude),
            lane("claude-work", Provider::Claude),
        ];
        let id = k.begin_race(None, race, &[choices[0].clone(), choices[2].clone()]);
        let race = k.race(&id).unwrap().clone();
        assert_eq!(race.lanes[0].folder, None);
        let own = race.lanes[1].folder.clone().unwrap();
        assert_eq!(race.lanes[1].env.as_deref(), Some(work.as_str()));
        assert_eq!(k.lane_folder(&id, &race.lanes[1]), own);
        let vars = k.vars(Place::at(Some(&own)));
        assert!(
            vars.iter()
                .any(|(key, v)| key == "CLAUDE_CONFIG_DIR" && Path::new(v) == me(".claude-work"))
        );
        assert_eq!(k.lane_label(&race.lanes[1]), "Claude · work");
        // The race folder's own lanes, and a lane whose folder went, run
        // with the race folder's variables.
        assert_eq!(k.lane_folder(&id, &race.lanes[0]), id);
        k.delete_folder(&own);
        assert_eq!(k.lane_folder(&id, &race.lanes[1]), id);
        // A race folder is never an account to race on.
        assert_eq!(k.race_choices(k.loose_here()).len(), 3);
    }

    // A workspace that sets an account is one a lane can run on, from
    // another workspace; from inside it, its account is the race's own.
    #[test]
    fn a_lane_can_run_on_a_workspaces_account() {
        let mut k = kennel();
        let work = k.new_workspace("Work");
        let mut vars = std::collections::BTreeMap::new();
        vars.insert(
            "CLAUDE_CONFIG_DIR".to_string(),
            "~/.claude-work".to_string(),
        );
        k.set_space_env(work, vars, "Work account");
        let work_id = k.spaces[work].id.clone();
        k.space = 0;
        let choices = k.race_choices(k.loose_here());
        let labels: Vec<&str> = choices.iter().map(|c| c.label.as_str()).collect();
        assert_eq!(labels, ["claude", "codex", "claude in Work account"]);
        assert_eq!(choices[2].space.as_deref(), Some(work_id.as_str()));
        assert_eq!(choices[2].account, None);

        let mut race = Race::new("t", &me("api"), "abc", None, 1);
        race.lanes = vec![
            lane("claude", Provider::Claude),
            lane("claude-work", Provider::Claude),
        ];
        let id = k.begin_race(None, race, &[choices[0].clone(), choices[2].clone()]);
        let race = k.race(&id).unwrap().clone();
        assert_eq!(race.lanes[1].space.as_deref(), Some(work_id.as_str()));
        let own = race.lanes[1].folder.clone().unwrap();
        let claude_dir = |vars: Vec<(String, String)>| {
            vars.into_iter()
                .find(|(key, _)| key == "CLAUDE_CONFIG_DIR")
                .map(|(_, v)| v)
        };
        assert_eq!(
            claude_dir(k.vars(Place::at(Some(&own)))).map(PathBuf::from),
            Some(me(".claude-work"))
        );
        assert_eq!(k.roots(Place::at(Some(&own))).claude, me(".claude-work"));
        // The race folder's own lane stays on Main's account.
        assert_eq!(claude_dir(k.vars(Place::at(Some(&id)))), None);
        assert_eq!(k.lane_label(&race.lanes[1]), "Claude · Work account");

        // Raced from inside Work, its lanes are on Work's account already,
        // and the race folder sits in Work.
        k.space = work;
        let choices = k.race_choices(k.loose_here());
        let labels: Vec<&str> = choices.iter().map(|c| c.label.as_str()).collect();
        assert_eq!(labels, ["claude", "codex"]);
        let mut race = Race::new("u", &me("api"), "abc", None, 1);
        race.lanes = vec![lane("a", Provider::Claude), lane("b", Provider::Codex)];
        let there = k.begin_race(None, race, &[choices[0].clone(), choices[1].clone()]);
        assert_eq!(
            claude_dir(k.vars(Place::at(Some(&there)))).map(PathBuf::from),
            Some(me(".claude-work"))
        );
    }

    // A lane's folder sits inside the race folder, so a variable the race's
    // place sets reaches the lane unless its account sets it too. An
    // ANTHROPIC_API_KEY from Work would bill a lane labelled personal to
    // Work, so that lane isn't offered, and the dialog says why. An
    // account variable is set on the lane's folder to the account's own.
    #[test]
    fn a_lane_on_another_account_never_starts_with_the_race_places_variables() {
        let mut k = kennel();
        let personal = k.new_folder("personal");
        if let Some(f) = k.folders.iter_mut().find(|f| f.id == personal) {
            f.env
                .insert("CLAUDE_CONFIG_DIR".into(), "~/.claude-personal".into());
        }
        let work = k.new_workspace("Work");
        let mut vars = std::collections::BTreeMap::new();
        for (key, value) in [
            ("CLAUDE_CONFIG_DIR", "~/.claude-work"),
            ("CODEX_HOME", "~/.codex-work"),
            ("ANTHROPIC_API_KEY", "work-key"),
        ] {
            vars.insert(key.to_string(), value.to_string());
        }
        k.set_space_env(work, vars, "Work account");
        k.space = work;
        let here = k.loose_here();
        let labels: Vec<String> = (k.race_choices(here).into_iter())
            .map(|c| c.label)
            .collect();
        assert!(!labels.iter().any(|l| l.contains("personal")), "{labels:?}");
        let left = k.race_left_out(here);
        assert_eq!(left.len(), 1, "{left:?}");
        assert!(left[0].0.contains("personal"));
        assert_eq!(left[0].1, ["ANTHROPIC_API_KEY"]);
        assert_eq!(
            left_out_line(&left).unwrap(),
            format!(
                "{} isn't offered: this place sets ANTHROPIC_API_KEY, and a lane here would start with that variable on top of its own account.",
                left[0].0
            )
        );

        // With a key of its own, personal is offered, and its lane starts
        // on exactly what a tab in personal does: its key, its claude
        // folder, and kennel's own codex folder, not Work's.
        if let Some(f) = k.folders.iter_mut().find(|f| f.id == personal) {
            f.env
                .insert("ANTHROPIC_API_KEY".into(), "personal-key".into());
        }
        let here = k.loose_here();
        assert!(k.race_left_out(here).is_empty());
        let choices = k.race_choices(here);
        let pick = choices
            .iter()
            .find(|c| c.label.contains("personal"))
            .unwrap()
            .clone();
        let mut race = Race::new("t", &me("api"), "abc", None, 1);
        race.lanes = vec![
            lane("claude", Provider::Claude),
            lane("claude-personal", Provider::Claude),
        ];
        let id = k.begin_race(None, race, &[choices[0].clone(), pick]);
        let race = k.race(&id).unwrap().clone();
        let own = race.lanes[1].folder.clone().unwrap();
        let get = |vars: &[(String, String)], key: &str| {
            vars.iter().find(|(k, _)| k == key).map(|(_, v)| v.clone())
        };
        let lane_vars = k.vars(Place::at(Some(&own)));
        let theirs = k.vars(Place::at(Some(&personal)));
        assert_eq!(
            get(&lane_vars, "ANTHROPIC_API_KEY").as_deref(),
            Some("personal-key")
        );
        assert_eq!(
            k.roots(Place::at(Some(&own))),
            k.roots(Place::at(Some(&personal)))
        );
        assert_eq!(get(&lane_vars, "CODEX_HOME").as_deref(), Some(""));
        assert_eq!(get(&theirs, "CODEX_HOME"), None);
        // The race folder's own lane stays on Work.
        let race_vars = k.vars(Place::at(Some(&id)));
        assert_eq!(
            get(&race_vars, "ANTHROPIC_API_KEY").as_deref(),
            Some("work-key")
        );
    }

    #[test]
    fn a_refused_race_takes_its_folders_with_it() {
        let mut k = kennel();
        let before = k.folders.len();
        let work = k.new_folder("work");
        if let Some(f) = k.folders.iter_mut().find(|f| f.id == work) {
            f.env.insert("CODEX_HOME".into(), "/w/.codex".into());
        }
        let choices = k.race_choices(k.loose_here());
        let mut race = Race::new("t", &me("api"), "abc", None, 1);
        race.lanes = vec![lane("a", Provider::Claude), lane("b", Provider::Codex)];
        let id = k.begin_race(None, race, &[choices[0].clone(), choices[2].clone()]);
        assert_eq!(k.folders.len(), before + 3);
        k.race_refused(&id);
        assert_eq!(k.folders.len(), before + 1);
        assert!(k.racing.is_empty());
        assert!(k.folder(&id).is_none());
    }

    #[test]
    fn the_dialog_says_what_the_lanes_start_from() {
        assert_eq!(
            uncommitted_line("a1b2c3d4e5"),
            "Your uncommitted changes aren't in the race. Each lane starts from a1b2c3d."
        );
        let (home, api) = (&me(""), &me("api"));
        assert_eq!(
            blocked_words(&race::Blocked::Changes, api, home),
            crate::shown("Commit or stash your changes in ~/api first.")
        );
        let paths = lane_paths(api, &["race/fix-claude".into()]);
        assert_eq!(paths, [me("api.worktrees/race-fix-claude")]);
    }
}
