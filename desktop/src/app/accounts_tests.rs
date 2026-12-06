// Accounts per workspace and folder, and every way a tab's account can
// change: against a throwaway home with real transcripts where a launch
// looks for one, never the user's.

use super::*;
use std::fs;

const ID: &str = "0b5c8f9e-1111-4222-8333-444455556666";
const OTHER: &str = "7d1e2f3a-5555-4666-8777-888899990000";

fn kennel_at(home: &Path) -> Kennel {
    let missing = PathBuf::from("/nonexistent/kennel-state");
    let (k, _) = Kennel::load(missing, home.into(), "/".into());
    k
}

fn spec(name: &str, cwd: &Path) -> TabSpec {
    TabSpec {
        chosen_account: None,
        resume: None,
        name: Some(name.to_string()),
        cwd: cwd.to_path_buf(),
        provider: Provider::Shell,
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
    }
}

// A claude transcript for `id` in the account folder `config`.
fn transcript(config: &Path, id: &str) {
    let project = config.join("projects").join("-p");
    fs::create_dir_all(&project).unwrap();
    fs::write(project.join(format!("{id}.jsonl")), "{}\n").unwrap();
}

fn env(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

// A claude tab with session `id` where insert puts it.
fn claude(k: &mut Kennel, name: &str, cwd: &Path, id: Option<&str>, folder: Option<&str>) -> u64 {
    let mut s = spec(name, cwd);
    s.provider = Provider::Claude;
    s.session = id.map(str::to_string);
    s.folder = folder.map(str::to_string);
    let index = k.insert(s, None);
    k.tabs[index].id
}

// A home with a work account, and kennel with Main and a Work workspace on
// it, Work on screen.
struct World {
    _tmp: tempfile::TempDir,
    home: PathBuf,
    cwd: PathBuf,
    k: Kennel,
    work: usize,
}

fn world() -> World {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().join("home");
    let cwd = tmp.path().join("project");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&cwd).unwrap();
    let mut k = kennel_at(&home);
    let work = k.new_workspace("Work");
    k.set_space_env(work, env(&[("CLAUDE_CONFIG_DIR", "~/.claude-work")]), "");
    k.switch_workspace(work);
    World {
        _tmp: tmp,
        home,
        cwd,
        k,
        work,
    }
}

impl World {
    fn work_dir(&self) -> PathBuf {
        self.home.join(".claude-work")
    }
    fn own_dir(&self) -> PathBuf {
        self.home.join(".claude")
    }
    fn claude_dir_of(&self, id: u64) -> PathBuf {
        let tab = self.k.by_id(id).unwrap();
        self.k.tab_roots(tab).claude
    }
    fn state(&self) -> (Vec<Folder>, Vec<Space>, Vec<(u64, TabSpec)>) {
        let specs = self.k.tabs.iter().map(|t| (t.id, t.spec.clone())).collect();
        (self.k.folders.clone(), self.k.spaces.clone(), specs)
    }
}

#[test]
fn a_new_tab_in_a_workspace_on_an_account_starts_on_it() {
    let mut w = world();
    let cwd = w.cwd.clone();
    let id = claude(&mut w.k, "t", &cwd, None, None);
    let tab = w.k.by_id(id).unwrap();
    assert_eq!(tab.spec.workspace, Some(w.k.spaces[w.work].id.clone()));
    let vars = w.k.vars(Place::of(&tab.spec));
    let work = w.work_dir().display().to_string();
    assert!(vars.contains(&("CLAUDE_CONFIG_DIR".to_string(), work)));
    let label = w.k.tab_account(tab).unwrap();
    assert_eq!((label.name.as_str(), label.own), ("Work", false));
    // A folder of its own wins: one back on kennel's own says default.
    let back = w.k.new_folder("back");
    w.k.set_folder_env(&back, env(&[("CLAUDE_CONFIG_DIR", "")]));
    let id = claude(&mut w.k, "b", &cwd, None, Some(&back));
    let label = w.k.tab_account(w.k.by_id(id).unwrap()).unwrap();
    assert_eq!((label.name.as_str(), label.own), ("default", true));
    // And the launch runs it there: the folder's empty value wins over the
    // workspace's, and claude starts with the variable not set at all,
    // which is the only way it reads ~/.claude (launch::unset_when_empty).
    let index = w.k.index_of(id).unwrap();
    let launch = w.k.launch(index, true).unwrap();
    let set = (launch.env.iter())
        .rev()
        .find(|(k, _)| k == "CLAUDE_CONFIG_DIR");
    assert_eq!(set.map(|(_, v)| v.as_str()), Some(""), "{:?}", launch.env);
    assert_eq!(launch.command().get_env("CLAUDE_CONFIG_DIR"), None);
}

#[test]
fn changing_a_workspaces_account_keeps_its_tabs_with_sessions_on_the_old_one() {
    let mut w = world();
    let cwd = w.cwd.clone();
    // On Main's own account first, then Main goes to work.
    w.k.switch_workspace(0);
    let loose = claude(&mut w.k, "loose", &cwd, Some(ID), None);
    let api = w.k.new_folder("api");
    let inside = claude(&mut w.k, "inside", &cwd, Some(OTHER), Some(&api));
    let fresh = claude(&mut w.k, "fresh", &cwd, None, None);
    let mut sh = spec("sh", &cwd);
    sh.workspace = None;
    let sh = {
        let i = w.k.insert(sh, None);
        w.k.tabs[i].id
    };
    let before = w.state();
    let to_work = env(&[("CLAUDE_CONFIG_DIR", "~/.claude-work")]);
    let keeps = {
        let to_work = to_work.clone();
        w.k.keeps_for(move |k| k.set_space_env(0, to_work, ""))
    };
    // Asking changed nothing.
    assert_eq!(w.state(), before);
    let kept: Vec<u64> = keeps.iter().map(|k| k.tab).collect();
    assert_eq!(kept.len(), 2, "{keeps:?}");
    assert!(kept.contains(&loose) && kept.contains(&inside));
    assert!(!kept.contains(&fresh) && !kept.contains(&sh));
    let loose_keep = keeps.iter().find(|k| k.tab == loose).unwrap();
    assert_eq!(loose_keep.into, KeepIn::New("default".into()));
    assert_eq!(loose_keep.value, "");
    assert_eq!(
        keeps.iter().find(|k| k.tab == inside).unwrap().into,
        KeepIn::Set(api.clone())
    );

    // Said yes.
    w.k.set_space_env(0, to_work, "");
    w.k.apply_keeps(&keeps);
    assert_eq!(w.claude_dir_of(loose), w.own_dir());
    assert_eq!(w.claude_dir_of(inside), w.own_dir());
    // What has nothing to lose follows the workspace.
    assert_eq!(w.claude_dir_of(fresh), w.work_dir());
    assert_eq!(w.claude_dir_of(sh), w.work_dir());
    let folder = w.k.by_id(loose).unwrap().spec.folder.clone().unwrap();
    let made = w.k.folder(&folder).unwrap();
    assert_eq!(made.name, "default");
    assert_eq!(made.env["CLAUDE_CONFIG_DIR"], "");
    assert_eq!(w.k.folder(&api).unwrap().env["CLAUDE_CONFIG_DIR"], "");
}

#[test]
fn a_tab_moved_to_a_workspace_on_another_account_lands_in_a_folder_on_its_own() {
    let mut w = world();
    let cwd = w.cwd.clone();
    let a = claude(&mut w.k, "a", &cwd, Some(ID), None);
    let b = claude(&mut w.k, "b", &cwd, Some(OTHER), None);
    let before = w.state();
    let SpaceMove::Ask(ids, instead) = w.k.plan_tabs_move(&[a], 0) else {
        panic!("it asks");
    };
    assert_eq!(w.state(), before);
    assert_eq!(ids, [a]);
    assert!(instead.vars.is_empty() && instead.folders.is_empty());
    assert_eq!(instead.keep[0].into, KeepIn::New("Work".into()));
    assert_eq!(instead.keep[0].value, crate::shown("~/.claude-work"));
    w.k.move_instead(&instead, 0);
    assert_eq!(w.k.space_of_id(a), Some(0));
    assert_eq!(w.claude_dir_of(a), w.work_dir());
    let folder = w.k.by_id(a).unwrap().spec.folder.clone().unwrap();
    assert_eq!(w.k.folder(&folder).unwrap().name, "Work");
    // The next one goes into the folder that is there now.
    let SpaceMove::Ask(_, instead) = w.k.plan_tabs_move(&[b], 0) else {
        panic!("it asks");
    };
    assert_eq!(instead.keep[0].into, KeepIn::Folder(folder.clone()));
    w.k.move_instead(&instead, 0);
    assert_eq!(w.k.by_id(b).unwrap().spec.folder, Some(folder));
    // A shell moves with no question.
    let sh = {
        w.k.switch_workspace(w.work);
        let i = w.k.insert(spec("sh", &cwd), None);
        w.k.tabs[i].id
    };
    assert_eq!(w.k.plan_tabs_move(&[sh], 0), SpaceMove::Alone(vec![sh]));
}

#[test]
fn a_folder_moved_to_a_workspace_on_another_account_keeps_its_tabs_account() {
    let mut w = world();
    let cwd = w.cwd.clone();
    let api = w.k.new_folder("api");
    let t = claude(&mut w.k, "t", &cwd, Some(ID), Some(&api));
    let SpaceMove::Ask(_, instead) = w.k.plan_folder_move(&api, 0) else {
        panic!("it asks");
    };
    assert_eq!(instead.folders, std::slice::from_ref(&api));
    assert_eq!(instead.keep[0].into, KeepIn::Set(api.clone()));
    w.k.move_instead(&instead, 0);
    assert_eq!(w.k.space_of_id(t), Some(0));
    assert_eq!(w.claude_dir_of(t), w.work_dir());
    assert_eq!(
        w.k.folder(&api).unwrap().env["CLAUDE_CONFIG_DIR"],
        crate::shown("~/.claude-work")
    );
}

#[test]
fn the_move_folder_question_and_the_keep_come_as_one() {
    let mut w = world();
    let cwd = w.cwd.clone();
    // A folder in Work whose top folder gives codex its account, holding a
    // codex tab and a claude tab on Work's account.
    let top = w.k.new_folder("top");
    w.k.set_folder_env(&top, env(&[("CODEX_HOME", "~/.codex-top")]));
    let inner = w.k.new_folder("inner");
    w.k.place_folder(&inner, &FolderAt::Into(top.clone()));
    let mut codex = spec("codex", &cwd);
    codex.provider = Provider::Codex;
    codex.session = Some("c-session".into());
    codex.folder = Some(inner.clone());
    w.k.insert(codex, None);
    let c = claude(&mut w.k, "c", &cwd, Some(ID), Some(&inner));
    let SpaceMove::Ask(_, instead) = w.k.plan_folder_move(&inner, 0) else {
        panic!("it asks");
    };
    // The top folder moves whole, for codex; claude is kept on work by it.
    assert_eq!(instead.folders, std::slice::from_ref(&top));
    assert_eq!(instead.vars, ["CODEX_HOME"]);
    assert_eq!(instead.keep.len(), 1);
    assert_eq!(instead.keep[0].tab, c);
    assert_eq!(instead.keep[0].into, KeepIn::Set(top.clone()));
    w.k.move_instead(&instead, 0);
    assert_eq!(w.claude_dir_of(c), w.work_dir());
}

#[test]
fn deleting_a_workspace_on_an_account_keeps_its_tabs_on_it() {
    let mut w = world();
    let cwd = w.cwd.clone();
    let t = claude(&mut w.k, "t", &cwd, Some(ID), None);
    let before = w.state();
    let keeps = w.k.delete_keeps(w.work);
    assert_eq!(w.state(), before);
    assert_eq!(keeps.len(), 1);
    assert!(w.k.delete_workspace(w.work));
    w.k.apply_keeps(&keeps);
    assert_eq!(w.k.spaces.len(), 1);
    assert_eq!(w.claude_dir_of(t), w.work_dir());
}

#[test]
fn a_running_tab_keeps_the_account_it_started_on_for_every_reader() {
    let mut w = world();
    let cwd = w.cwd.clone();
    let t = claude(&mut w.k, "t", &cwd, Some(ID), None);
    let index = w.k.index_of(t).unwrap();
    let launch = w.k.launch(index, true).unwrap();
    w.k.tabs[index].status = Status::Holding {
        launch: Box::new(launch),
        since: Instant::now(),
        _ticket: crate::undo::Ticket::detached(),
    };
    w.k.set_space_env(w.work, BTreeMap::new(), "");
    // Its place says default now; it still runs, and reads, on work.
    assert_eq!(w.claude_dir_of(t), w.work_dir());
    assert_eq!(w.k.tab_account(w.k.by_id(t).unwrap()).unwrap().name, "Work");
    // An account nothing points to any more still has its sessions listed.
    assert!(w.k.accounts().iter().any(|r| r.claude == w.work_dir()));
    let lookups = w.k.due(Instant::now() + Duration::from_secs(60));
    assert!(lookups.jobs.iter().all(|j| j.roots.claude == w.work_dir()));
    // A running codex tab with no id yet counts as having a session.
    let mut codex = spec("codex", &cwd);
    codex.provider = Provider::Codex;
    let i = w.k.insert(codex, None);
    let launch = w.k.launch(i, true).unwrap();
    w.k.tabs[i].status = Status::Holding {
        launch: Box::new(launch),
        since: Instant::now(),
        _ticket: crate::undo::Ticket::detached(),
    };
    let id = w.k.tabs[i].id;
    let shifts = w.k.account_shifts(|k| {
        k.set_space_env(1, env(&[("CODEX_HOME", "~/.codex-x")]), "");
    });
    assert!(shifts.iter().any(|s| s.tab == id && s.var == "CODEX_HOME"));
}

#[test]
fn a_session_opens_in_the_workspace_that_has_its_account() {
    let mut w = world();
    w.k.switch_workspace(0);
    let work = session(Provider::Claude, &w.work_dir().to_string_lossy());
    let opening = w.k.place_for(&work, None);
    assert_eq!(opening.folder, None);
    assert_eq!(opening.workspace, Some(w.k.spaces[w.work].id.clone()));
    // Inserted, it lands in Work and brings it on screen.
    let mut s = spec("w", &w.cwd);
    s.provider = Provider::Claude;
    s.workspace = opening.workspace;
    let index = w.k.insert(s, None);
    assert_eq!(w.k.space, w.work);
    assert_eq!(w.k.space_of(index), w.work);
    // One the workspace on screen fits stays on screen.
    let own = session(Provider::Claude, &w.own_dir().to_string_lossy());
    w.k.switch_workspace(0);
    let opening = w.k.place_for(&own, None);
    assert_eq!(opening.workspace, Some(w.k.spaces[0].id.clone()));
    // A folder in Main on work wins over going to Work.
    let f = w.k.new_folder("job");
    w.k.set_folder_env(&f, env(&[("CLAUDE_CONFIG_DIR", "~/.claude-work")]));
    assert_eq!(w.k.place_for(&work, None).folder, Some(f));
}

fn session(provider: Provider, config: &str) -> Session {
    Session {
        provider,
        id: ID.into(),
        cwd: "/".into(),
        title: String::new(),
        modified: SystemTime::now(),
        config: config.into(),
        path: "/".into(),
        headless: false,
        version: None,
    }
}

fn failed(k: &Kennel, id: u64) -> Option<String> {
    match &k.by_id(id)?.status {
        Status::Failed(message) => Some(message.clone()),
        _ => None,
    }
}

#[test]
fn the_launch_check_never_starts_a_session_under_an_account_that_lacks_it() {
    let mut w = world();
    let cwd = w.cwd.clone();
    transcript(&w.work_dir(), ID);
    let t = claude(&mut w.k, "t", &cwd, Some(ID), None);
    let index = w.k.index_of(t).unwrap();
    // It starts on work, and remembers so.
    assert!(w.k.launch(index, false).is_some());
    assert_eq!(w.k.tabs[index].spec.account, Some(w.work_dir()));
    w.k.tabs[index].account = None;

    // Work goes back to default with nothing pointing to work any more:
    // the tab fails, naming the account, and remembers it still.
    w.k.set_space_env(w.work, BTreeMap::new(), "");
    assert!(!w.k.accounts().iter().any(|r| r.claude == w.work_dir()));
    assert!(w.k.launch(index, false).is_none());
    let message = failed(&w.k, t).unwrap();
    assert!(
        message.contains(&crate::shown("~/.claude-work")),
        "{message}"
    );
    assert!(message.contains("Resume it on that account"), "{message}");
    assert_eq!(w.k.tabs[index].moved.as_ref().unwrap().back, None);
    let resume = w.k.resume_account(t).unwrap();
    assert_eq!((resume.name.as_str(), resume.dir), ("work", w.work_dir()));
    assert_eq!(w.k.tabs[index].spec.account, Some(w.work_dir()));

    // Copied to the new account, it starts there and remembers that.
    transcript(&w.own_dir(), ID);
    w.k.tabs[index].status = Status::Sleeping;
    assert!(w.k.launch(index, false).is_some());
    assert_eq!(w.k.tabs[index].spec.account, Some(w.own_dir()));
    w.k.tabs[index].account = None;

    // A new session starts as before, wherever.
    w.k.set_space_env(w.work, env(&[("CLAUDE_CONFIG_DIR", "~/.claude-x")]), "");
    assert!(w.k.launch(index, true).is_some());
}

// desktop/README.md quotes the card a tab off its account shows, so it
// has to stay what the card says.
#[test]
fn the_readme_quotes_what_a_tab_off_its_account_says() {
    let readme = include_str!("../../README.md");
    let mut w = world();
    let cwd = w.cwd.clone();
    transcript(&w.work_dir(), ID);
    let t = claude(&mut w.k, "t", &cwd, Some(ID), None);
    let index = w.k.index_of(t).unwrap();
    assert!(w.k.launch(index, false).is_some());
    w.k.tabs[index].status = Status::Sleeping;
    w.k.tabs[index].account = None;

    // Moved to Main, it points back to Work.
    w.k.move_to_workspace(t, 0);
    let index = w.k.index_of(t).unwrap();
    assert!(w.k.launch(index, false).is_none());
    let back = failed(&w.k, t).unwrap();
    let quoted =
        "This session is in ~/.claude-work. Move the tab back to Work, or start a new session.";
    assert_eq!(back, crate::shown(quoted));
    assert!(readme.contains(quoted), "README doesn't quote: {back}");

    // With nothing on work any more, it names the variable to set.
    w.k.set_space_env(w.work, BTreeMap::new(), "");
    w.k.tabs[index].status = Status::Sleeping;
    assert!(w.k.launch(index, false).is_none());
    let nowhere = failed(&w.k, t).unwrap();
    assert!(
        nowhere.contains("no workspace or folder points there now"),
        "{nowhere}"
    );
    // The README writes the path as Linux and macOS show it.
    let quoted = nowhere.replace(kennel::platform::SEPARATORS[0], "/");
    assert!(readme.contains(&quoted), "README doesn't quote: {nowhere}");
    assert!(
        !readme.contains("Its session is on the"),
        "the old launch check's text"
    );
}

#[test]
fn a_tab_that_never_recorded_its_account_is_looked_for_under_every_account() {
    let mut w = world();
    let cwd = w.cwd.clone();
    transcript(&w.own_dir(), ID);
    let t = claude(&mut w.k, "t", &cwd, Some(ID), None);
    let index = w.k.index_of(t).unwrap();
    // No account, and its session is on kennel's own, which Work's isn't:
    // it fails rather than start empty on work, with Main as the way back.
    assert!(w.k.launch(index, false).is_none());
    let message = failed(&w.k, t).unwrap();
    assert!(message.contains("Move the tab back to Main"), "{message}");
    assert!(w.k.move_back(t));
    assert_eq!(w.k.space, 0);
    assert!(w.k.launch(w.k.index_of(t).unwrap(), false).is_some());
    // With no place on the default account left, the advice is the empty
    // variable kennel writes itself, never ~/.claude written out, which
    // claude would take for another login.
    w.k.set_space_env(0, env(&[("CLAUDE_CONFIG_DIR", "~/.claude-x")]), "");
    let f = claude(&mut w.k, "f", &cwd, Some(ID), None);
    let index = w.k.index_of(f).unwrap();
    assert!(w.k.launch(index, false).is_none());
    let message = failed(&w.k, f).unwrap();
    assert!(message.contains("Resume it on that account"), "{message}");
    // Resumed there, the pick is the empty variable kennel writes itself,
    // never ~/.claude written out, which claude would take for another
    // login.
    assert!(w.k.resume_on_own(f));
    let tab = w.k.by_id(f).unwrap();
    assert_eq!(tab.spec.chosen_account, Some(w.own_dir()));
    assert!(tab.moved.is_none());
    if std::env::var("CLAUDE_CONFIG_DIR").is_err() {
        let vars = w.k.tab_env(&tab.spec);
        assert!(vars.contains(&("CLAUDE_CONFIG_DIR".to_string(), String::new())));
    }
    let index = w.k.index_of(f).unwrap();
    w.k.tabs[index].status = Status::Sleeping;
    assert_eq!(w.k.launch(index, false).unwrap().args, ["--resume", ID]);
    // One whose transcript is nowhere starts, as a new claude tab does.
    let n = claude(&mut w.k, "n", &cwd, Some(OTHER), None);
    let index = w.k.index_of(n).unwrap();
    assert!(w.k.launch(index, false).is_some());
    assert_eq!(w.k.tabs[index].spec.account, Some(w.home.join(".claude-x")));
}

#[test]
fn a_tabs_account_is_kept_where_it_ran_and_saved() {
    let tmp = tempfile::tempdir().unwrap();
    let state = tmp.path().join("state");
    let home = tmp.path().join("home");
    let cwd = tmp.path().join("p");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&cwd).unwrap();
    let (mut k, _) = Kennel::load(state.clone(), home.clone(), "/".into());
    let work = k.new_workspace("Work");
    k.set_space_env(work, env(&[("CLAUDE_CONFIG_DIR", "~/.claude-work")]), "");
    let own = claude(&mut k, "own", &cwd, Some(ID), None);
    let i = k.index_of(own).unwrap();
    k.launch(i, true).unwrap();
    k.switch_workspace(work);
    let second = claude(&mut k, "second", &cwd, Some(OTHER), None);
    let i = k.index_of(second).unwrap();
    k.launch(i, true).unwrap();
    // A shell and a custom agent never get one, there either.
    let s = k.insert(spec("sh", &cwd), None);
    k.launch(s, true).unwrap();
    k.add_agent(Agent {
        name: "helper".into(),
        command: "helper".into(),
        ..Agent::default()
    })
    .unwrap();
    let mut custom = spec("custom", &cwd);
    custom.provider = Provider::Claude;
    custom.agent = Some("helper".into());
    custom.session = Some(ID.into());
    let c = k.insert(custom, None);
    assert!(k.launch(c, true).is_some());
    let ids = [own, second, k.tabs[s].id, k.tabs[c].id];
    // Saved and loaded again, each says what it said.
    k.save().unwrap();
    let (back, _) = Kennel::load(state, home.clone(), "/".into());
    let account = |k: &Kennel| -> Vec<Option<PathBuf>> {
        (ids.iter())
            .map(|&id| k.by_id(id).unwrap().spec.account.clone())
            .collect()
    };
    let expected = vec![
        Some(home.join(".claude")),
        Some(home.join(".claude-work")),
        None,
        None,
    ];
    assert_eq!(account(&k), expected);
    assert_eq!(account(&back), expected);
}

// A tab that failed because its workspace went back to default, its
// session still on work: following its advice from the workspace's own
// account list asks nothing and keeps nothing on default for it, and it
// starts. Before, it counted as on default by where it sat, and "Change
// account" put it in a new default folder that failed again.
#[test]
fn the_failed_tabs_advice_works_from_the_workspaces_account_list() {
    let mut w = world();
    let cwd = w.cwd.clone();
    transcript(&w.work_dir(), ID);
    let t = claude(&mut w.k, "t", &cwd, Some(ID), None);
    let index = w.k.index_of(t).unwrap();
    assert!(w.k.launch(index, false).is_some());
    w.k.tabs[index].stop();
    w.k.tabs[index].status = Status::Sleeping;
    w.k.set_space_env(w.work, BTreeMap::new(), "");
    assert!(w.k.launch(index, false).is_none());
    // Its account is the one its session is on, not where it sits.
    let tab = w.k.by_id(t).unwrap();
    assert_eq!(w.k.session_dir(tab), Some(w.work_dir()));
    assert_eq!(w.k.on_account(tab), None);
    // Nothing else is asked about it either: it is off already.
    let other = w.k.new_folder("other");
    let shifts =
        w.k.account_shifts(|k| k.set_folder_env(&other, env(&[("X", "1")])));
    assert!(shifts.is_empty(), "{shifts:?}");
    assert_eq!(w.k.account_moves(index, Some(&other)), None);
    // Back on work, from the list: no keep, and it wakes there.
    let pick = (w.k.accounts_to_pick().into_iter())
        .find(|(p, _)| matches!(p, Pick::Account(r) if r.claude == w.work_dir()));
    let pick = match pick {
        Some((pick, _)) => pick,
        // Nothing lists work any more; the dialog's text is the same change.
        None => Pick::Account(Roots {
            claude: w.work_dir(),
            ..Roots::new(&w.home, &[])
        }),
    };
    let space_env = w.k.space_env_with(w.work, &pick);
    let keeps = {
        let (e, space) = (space_env.clone(), w.work);
        w.k.keeps_for(move |k| k.set_space_env(space, e, ""))
    };
    assert!(keeps.is_empty(), "{keeps:?}");
    w.k.set_space_env(w.work, space_env, "");
    let index = w.k.index_of(t).unwrap();
    w.k.tabs[index].status = Status::Sleeping;
    assert_eq!(w.k.launch(index, false).unwrap().args, ["--resume", ID]);
}

// Opened where no place has its account (one added by name, or one no
// workspace or folder points to any more): the tab picks the account its
// session is on for itself, so it resumes there, never starting an empty
// session under the same id or stopping with nowhere to go.
#[test]
fn a_session_opened_where_no_place_has_its_account_resumes_on_it() {
    let mut w = world();
    let old = w.home.join(".claude-old");
    transcript(&old, ID);
    let mut s = session(Provider::Claude, &old.to_string_lossy());
    s.cwd = w.cwd.clone();
    let added = w.k.bring_back(std::slice::from_ref(&s));
    let tab = w.k.by_id(added[0]).unwrap();
    assert_eq!(tab.spec.account, Some(old.clone()));
    assert_eq!(tab.spec.chosen_account, Some(old.clone()));
    assert_eq!(w.claude_dir_of(added[0]), old);
    let index = w.k.index_of(added[0]).unwrap();
    assert_eq!(w.k.launch(index, false).unwrap().args, ["--resume", ID]);
    assert_eq!(w.k.tabs[index].moved, None);
    // Forked, the copy runs on the same account.
    let fork = w.k.fork(&s, None);
    assert_eq!(w.k.tabs[fork].spec.account, Some(old.clone()));
    assert_eq!(w.k.tabs[fork].spec.chosen_account, Some(old.clone()));
    assert!(w.k.launch(fork, false).is_some());
    // Opened from "Earlier sessions", the same.
    let mut earlier = s.clone();
    earlier.id = OTHER.into();
    transcript(&old, OTHER);
    let (index, opened) = w.k.open_earlier(&earlier, None);
    assert!(opened);
    assert_eq!(w.k.tabs[index].spec.chosen_account, Some(old.clone()));
    assert!(w.k.launch(index, false).is_some());
}

// The picker's and the library's sessions from an account added by name,
// opened as ui/tabs.rs opens them: place_for finds no place on it, and
// insert has the tab pick it. One whose place gives it its account picks
// nothing, so it goes on following its place.
#[test]
fn a_session_from_an_added_account_opens_on_it() {
    let mut w = world();
    w.k.add_account(kennel::accounts::Added {
        name: "side".into(),
        claude: Some("~/.claude-side".into()),
        codex: None,
    })
    .unwrap();
    let side = w.home.join(".claude-side");
    transcript(&side, ID);
    let open = |w: &mut World, s: &Session| {
        let opening = w.k.place_for(s, None);
        let mut spec = spec("t", &s.cwd);
        spec.provider = s.provider;
        spec.session = Some(s.id.clone());
        spec.folder = opening.folder;
        spec.workspace = opening.workspace;
        spec.account = Some(s.config.clone());
        let index = w.k.insert(spec, Some(s.title.clone()));
        w.k.tabs[index].id
    };
    let mut s = session(Provider::Claude, &side.to_string_lossy());
    s.cwd = w.cwd.clone();
    let t = open(&mut w, &s);
    assert_eq!(
        w.k.by_id(t).unwrap().spec.chosen_account,
        Some(side.clone())
    );
    let index = w.k.index_of(t).unwrap();
    assert_eq!(w.k.launch(index, false).unwrap().args, ["--resume", ID]);
    assert!(failed(&w.k, t).is_none());
    // One on Work's account, opened in Work, follows Work.
    transcript(&w.work_dir(), OTHER);
    let mut s = session(Provider::Claude, &w.work_dir().to_string_lossy());
    s.id = OTHER.into();
    s.cwd = w.cwd.clone();
    let t = open(&mut w, &s);
    assert_eq!(w.k.by_id(t).unwrap().spec.chosen_account, None);
    assert_eq!(w.claude_dir_of(t), w.work_dir());
}

// Reopened with ctrl+shift+t after its account lost its place: it picks
// that account, in place of a pick that doesn't have the session.
#[test]
fn a_reopened_tab_whose_account_has_no_place_picks_it() {
    let mut w = world();
    let cwd = w.cwd.clone();
    transcript(&w.work_dir(), ID);
    let t = claude(&mut w.k, "t", &cwd, Some(ID), None);
    let index = w.k.index_of(t).unwrap();
    assert!(w.k.launch(index, false).is_some());
    let mut closed = w.k.tabs[index].spec.clone();
    closed.chosen_account = Some(w.home.join(".claude-elsewhere"));
    w.k.tabs.remove(index);
    w.k.active = 0;
    closed::remember(&mut w.k.closed, Closed::new(closed, None));
    w.k.set_space_env(w.work, BTreeMap::new(), "");
    let Some(Reopened::Added(index)) = w.k.reopen(0) else {
        panic!("not reopened");
    };
    assert_eq!(w.k.tabs[index].spec.chosen_account, Some(w.work_dir()));
    assert_eq!(w.k.launch(index, false).unwrap().args, ["--resume", ID]);
}

// A tab that never recorded its account, in a place on default, whose
// session is under another account kennel knows (a folder's): looked for
// there first, so it fails with the way back.
#[test]
fn a_tab_with_no_account_whose_session_is_elsewhere_is_found_before_starting() {
    let mut w = world();
    let cwd = w.cwd.clone();
    let old = w.home.join(".claude-old");
    transcript(&old, ID);
    w.k.switch_workspace(0);
    let folder = w.k.new_folder("old");
    w.k.set_folder_env(&folder, env(&[("CLAUDE_CONFIG_DIR", "~/.claude-old")]));
    let t = claude(&mut w.k, "t", &cwd, Some(ID), None);
    let index = w.k.index_of(t).unwrap();
    assert!(w.k.launch(index, false).is_none());
    let moved = w.k.tabs[index].moved.clone().unwrap();
    assert_eq!(moved.account, old);
    assert_eq!(moved.back.and_then(|b| b.folder), Some(folder));
}

// The three changes that moved a tab's account without a word.
#[test]
fn editing_deleting_and_moving_a_folder_ask_when_a_tab_minds() {
    let mut w = world();
    let cwd = w.cwd.clone();
    w.k.switch_workspace(0);
    let acct = w.k.new_folder("acct");
    w.k.set_folder_env(&acct, env(&[("CLAUDE_CONFIG_DIR", "~/.claude-work")]));
    let inner = w.k.new_folder("inner");
    w.k.place_folder(&inner, &FolderAt::Into(acct.clone()));
    let t = claude(&mut w.k, "t", &cwd, Some(ID), Some(&inner));
    let sh = {
        let mut s = spec("sh", &cwd);
        s.folder = Some(inner.clone());
        let i = w.k.insert(s, None);
        w.k.tabs[i].id
    };
    let before = w.state();
    // Editing the variables.
    let shifts = {
        let acct = acct.clone();
        w.k.account_shifts(move |k| k.set_folder_env(&acct, BTreeMap::new()))
    };
    assert_eq!(shifts.len(), 1);
    assert_eq!((shifts[0].tab, shifts[0].var), (t, "CLAUDE_CONFIG_DIR"));
    // Deleting the folder, with the tab in a folder inside it.
    let shifts = {
        let acct = acct.clone();
        w.k.account_shifts(move |k| {
            k.delete_folder(&acct);
        })
    };
    assert_eq!(shifts.iter().map(|s| s.tab).collect::<Vec<_>>(), [t]);
    // Moving the folder inside it out to the top.
    let out = w.k.folder_out(&inner).unwrap();
    let shifts = {
        let (inner, out) = (inner.clone(), out.clone());
        w.k.account_shifts(move |k| {
            k.place_folder(&inner, &out);
        })
    };
    assert_eq!(shifts.iter().map(|s| s.tab).collect::<Vec<_>>(), [t]);
    // "Move to a New Folder…": the new folder sets nothing, so the tab would
    // leave its account. With the shell alongside, only the claude tab
    // counts, and no folder is made by asking.
    let folders = w.k.folders.len();
    let shifts = w.k.account_shifts(move |k| {
        k.move_to_new_folder(&[t, sh]);
    });
    assert_eq!(shifts.iter().map(|s| s.tab).collect::<Vec<_>>(), [t]);
    assert_eq!(w.k.folders.len(), folders);
    let alone = w.k.account_shifts(move |k| {
        k.move_to_new_folder(&[sh]);
    });
    assert!(alone.is_empty());
    // None of it happened ("Keep it").
    assert_eq!(w.state(), before);
    // Changes no tab minds ask nothing: a name, a variable that isn't an
    // account, a tab with nothing to lose.
    let shifts = {
        let acct = acct.clone();
        w.k.account_shifts(move |k| {
            let mut e = k.folder(&acct).unwrap().env.clone();
            e.insert("PATH".into(), "/bin".into());
            k.set_folder_env(&acct, e);
        })
    };
    assert!(shifts.is_empty());
    // A tab with nothing to lose, alone in a folder that gives an account:
    // the shell, and a claude tab that never ran, ask nothing when it goes.
    let free = w.k.new_folder("free");
    w.k.set_folder_env(&free, env(&[("CLAUDE_CONFIG_DIR", "~/.claude-work")]));
    let fresh = claude(&mut w.k, "fresh", &cwd, None, Some(&free));
    w.k.by_id_mut(sh).unwrap().spec.folder = Some(free.clone());
    let edits = {
        let free = free.clone();
        w.k.account_shifts(move |k| k.set_folder_env(&free, BTreeMap::new()))
    };
    let deletes = {
        let free = free.clone();
        w.k.account_shifts(move |k| {
            k.delete_folder(&free);
        })
    };
    assert_eq!((edits, deletes), (vec![], vec![]));
    assert_eq!(
        w.k.place_leaves_account(&[sh, fresh], &Group::Loose(None)),
        None
    );
    w.k.by_id_mut(sh).unwrap().spec.folder = Some(inner.clone());
    w.k.delete_folder(&free);

    // "Change anyway": the tab then waits at launch instead of starting
    // empty, since it last ran on work.
    transcript(&w.work_dir(), ID);
    let i = w.k.index_of(t).unwrap();
    assert!(w.k.launch(i, false).is_some());
    w.k.tabs[i].account = None;
    w.k.set_folder_env(&acct, BTreeMap::new());
    assert!(w.k.launch(i, false).is_none());
    assert!(failed(&w.k, t).is_some());
}

#[test]
fn a_running_tab_minds_a_folder_change_too() {
    let mut w = world();
    let cwd = w.cwd.clone();
    w.k.switch_workspace(0);
    let acct = w.k.new_folder("acct");
    w.k.set_folder_env(&acct, env(&[("CLAUDE_CONFIG_DIR", "~/.claude-work")]));
    let t = claude(&mut w.k, "t", &cwd, Some(ID), Some(&acct));
    let i = w.k.index_of(t).unwrap();
    let launch = w.k.launch(i, true).unwrap();
    w.k.tabs[i].status = Status::Holding {
        launch: Box::new(launch),
        since: Instant::now(),
        _ticket: crate::undo::Ticket::detached(),
    };
    let shifts = {
        let acct = acct.clone();
        w.k.account_shifts(move |k| k.set_folder_env(&acct, BTreeMap::new()))
    };
    assert_eq!(shifts.len(), 1);
    // Said anyway, it keeps running on work, and reads there.
    w.k.set_folder_env(&acct, BTreeMap::new());
    assert_eq!(w.claude_dir_of(t), w.work_dir());
    // Edited back to work while it runs: nothing to ask, it is there.
    let shifts = {
        let acct = acct.clone();
        let e = env(&[("CLAUDE_CONFIG_DIR", "~/.claude-work")]);
        w.k.account_shifts(move |k| k.set_folder_env(&acct, e))
    };
    assert!(shifts.is_empty());
}

#[test]
fn default_for_a_folder_writes_an_empty_variable_only_under_another_account() {
    let mut w = world();
    let f = w.k.new_folder("api");
    w.k.set_folder_env(&f, env(&[("A", "b")]));
    // In Work, on work: kennel's own needs CLAUDE_CONFIG_DIR= to show
    // through.
    let e = w.k.folder_env_with(&f, &Pick::Own);
    assert_eq!(e["CLAUDE_CONFIG_DIR"], "");
    assert_eq!(e["A"], "b");
    assert!(!e.contains_key("CODEX_HOME"));
    w.k.set_folder_env(&f, e);
    assert_eq!(w.k.roots(Place::at(Some(&f))), Roots::new(&w.home, &[]));
    assert_eq!(w.k.folder_pick(&f), Pick::Own);
    // In Main, on default: the variable just goes.
    w.k.switch_workspace(0);
    let g = w.k.new_folder("plain");
    w.k.set_folder_env(&g, env(&[("CLAUDE_CONFIG_DIR", "~/.claude-work")]));
    let e = w.k.folder_env_with(&g, &Pick::Own);
    assert!(e.is_empty(), "{e:?}");
    // Picking an account the folder already gets from its workspace adds
    // nothing.
    let pick = w.k.space_pick(w.work);
    let e = w.k.folder_env_with(&f, &pick);
    assert_eq!(e.len(), 1, "{e:?}");
}

#[test]
fn picking_an_account_writes_only_its_variables_and_keeps_its_name() {
    let mut w = world();
    w.k.set_space_env(
        w.work,
        env(&[("CLAUDE_CONFIG_DIR", "~/.claude-work"), ("PATH", "/x")]),
        "job",
    );
    let side = w.k.new_workspace("Side");
    let picks = w.k.accounts_to_pick();
    assert_eq!(picks[0], (Pick::Own, "default".to_string()));
    let (pick, name) = picks.iter().find(|(_, n)| n == "job").unwrap().clone();
    assert_eq!(w.k.pick_name(&pick).as_deref(), Some(name.as_str()));
    let e = w.k.space_env_with(side, &pick);
    assert_eq!(
        e,
        env(&[("CLAUDE_CONFIG_DIR", &crate::shown("~/.claude-work"))])
    );
    w.k.set_space_env(side, e, &name);
    // The account keeps the name it had, and Side says it.
    assert_eq!(w.k.space_account_name(side).as_deref(), Some("job"));
    assert_eq!(w.k.space_account_name(w.work).as_deref(), Some("job"));
    // Default takes the account variables away and keeps the rest.
    let e = w.k.space_env_with(w.work, &Pick::Own);
    assert_eq!(e, env(&[("PATH", "/x")]));
    w.k.set_space_env(w.work, e, "job");
    // A name with no account variable goes.
    assert_eq!(w.k.spaces[w.work].account, None);
    assert_eq!(w.k.space_account_name(w.work), None);
}

#[test]
fn the_labels_follow_a_workspace_changing_account_alone() {
    let mut w = world();
    let cwd = w.cwd.clone();
    let t = claude(&mut w.k, "t", &cwd, None, None);
    let name = |k: &Kennel| k.tab_account(k.by_id(t).unwrap()).map(|l| l.name);
    assert_eq!(name(&w.k).as_deref(), Some("Work"));
    let folders = w.k.folders.clone();
    w.k.set_space_env(
        w.work,
        env(&[("CLAUDE_CONFIG_DIR", "~/.claude-work")]),
        "acme",
    );
    assert_eq!(w.k.folders, folders);
    assert_eq!(name(&w.k).as_deref(), Some("acme"));
    w.k.rename_workspace(w.work, "Job");
    w.k.set_space_env(w.work, env(&[("CLAUDE_CONFIG_DIR", "~/.claude-work")]), "");
    assert_eq!(name(&w.k).as_deref(), Some("Job"));
    w.k.set_space_env(w.work, BTreeMap::new(), "");
    assert_eq!(name(&w.k), None);
}

#[test]
fn the_picker_starts_on_the_workspace_account_only_there() {
    let mut w = world();
    assert_eq!(w.k.acct_word().as_deref(), Some("acct:work "));
    // Its chip drops the whole word.
    let filter = kennel::filter::parse("acct:work ");
    let chip = filter
        .chips()
        .into_iter()
        .find(|c| c.key == "acct")
        .unwrap();
    assert_eq!(kennel::filter::without("acct:work ", &chip), "");
    // It names the account as acct: reads it.
    let names = w.k.account_names();
    assert!(names.iter().any(|(n, d)| n == "Work" && *d == w.work_dir()));
    w.k.switch_workspace(0);
    assert_eq!(w.k.acct_word(), None);
    // A name of two words types its first.
    w.k.set_space_env(
        w.work,
        env(&[("CLAUDE_CONFIG_DIR", "~/.claude-work")]),
        "Acme Co",
    );
    w.k.switch_workspace(w.work);
    assert_eq!(w.k.acct_word().as_deref(), Some("acct:acme "));
}

#[test]
fn the_meter_with_no_tab_reads_the_workspaces_account() {
    let w = world();
    assert!(w.k.tab().is_none());
    assert_eq!(w.k.roots(w.k.loose_here()).claude, w.work_dir());
}

#[test]
fn a_set_saved_in_a_workspace_on_an_account_keeps_it() {
    let tmp = tempfile::tempdir().unwrap();
    let mut w = world();
    let cwd = w.cwd.clone();
    let (mut k, _) = Kennel::load(tmp.path().into(), w.home.clone(), "/".into());
    std::mem::swap(&mut k.spaces, &mut w.k.spaces);
    k.space = w.work;
    let api = k.new_folder("api");
    claude(&mut k, "t", &cwd, None, Some(&api));
    k.save_set(&api, "api").unwrap();
    let set = sets::find(&k.sets, "api").unwrap();
    assert_eq!(set.env["CLAUDE_CONFIG_DIR"], "~/.claude-work");
    // A set with no account variable follows the workspace it opens in.
    k.set_space_env(w.work, env(&[("A", "b")]), "");
    let plain = k.new_folder("plain");
    claude(&mut k, "p", &cwd, None, Some(&plain));
    k.save_set(&plain, "plain").unwrap();
    let set = sets::find(&k.sets, "plain").unwrap();
    assert!(!set.env.contains_key("CLAUDE_CONFIG_DIR"));
}

#[test]
fn why_reads_a_workspaces_account_from_tabs_json() {
    let tmp = tempfile::tempdir().unwrap();
    let w = world();
    let state = State {
        active: 0,
        tabs: Vec::new(),
        folders: Vec::new(),
        workspaces: w.k.spaces.clone(),
        workspace: None,
        snoozes: Vec::new(),
    };
    state::save(tmp.path(), &state).unwrap();
    let roots = crate::why::accounts_in(tmp.path(), &w.home);
    assert!(roots.iter().any(|r| r.claude == w.work_dir()), "{roots:?}");
}

// The keys and the menu's "Move Up" and "Move Down" step a tab out of its
// folder at the folder's edge, or into the next: that asks like a drag.
#[test]
fn stepping_a_tab_past_its_folders_edge_asks_first() {
    let mut w = world();
    let cwd = w.cwd.clone();
    w.k.switch_workspace(0);
    let loose = claude(&mut w.k, "loose", &cwd, Some(OTHER), None);
    let acct = w.k.new_folder("acct");
    w.k.set_folder_env(&acct, env(&[("CLAUDE_CONFIG_DIR", "~/.claude-work")]));
    let t = claude(&mut w.k, "t", &cwd, Some(ID), Some(&acct));
    let sh = {
        let mut s = spec("sh", &cwd);
        s.folder = Some(acct.clone());
        let i = w.k.insert(s, None);
        w.k.tabs[i].id
    };
    // Up out of acct, with loose the active tab: asked, nothing moved.
    w.k.active = w.k.index_of(loose).unwrap();
    let before = w.state();
    let up = |w: &mut World, id: u64| {
        w.k.account_shifts(move |k| {
            k.step_tab(id, -1);
        })
    };
    let shifts = up(&mut w, t);
    assert_eq!(
        shifts.iter().map(|s| (s.tab, s.var)).collect::<Vec<_>>(),
        [(t, "CLAUDE_CONFIG_DIR")]
    );
    assert_eq!(w.state(), before);
    assert_eq!(w.k.tab().map(|t| t.id), Some(loose));
    // A shell steps out with nothing to ask.
    assert!(up(&mut w, sh).is_empty());
    // "Move anyway": out it goes, and the active tab stays.
    while w.k.by_id(t).unwrap().spec.folder.is_some() {
        assert!(w.k.step_tab(t, -1));
    }
    assert_eq!(w.k.tab().map(|t| t.id), Some(loose));
    assert_eq!(w.claude_dir_of(t), w.own_dir());
    // Stepping back down into the folder asks too, and finds it again.
    let shifts =
        w.k.account_shifts(
            move |k| {
                while k.by_id(t).unwrap().spec.folder.is_none() && k.step_tab(t, 1) {}
            },
        );
    assert_eq!(shifts.iter().map(|s| s.tab).collect::<Vec<_>>(), [t]);
    while w.k.by_id(t).unwrap().spec.folder.is_none() {
        assert!(w.k.step_tab(t, 1));
    }
    assert_eq!(w.claude_dir_of(t), w.work_dir());
}

// A folder holding a tab kept on one account and another running on a
// second: the variable goes where it moves neither.
#[test]
fn a_keep_never_moves_another_tab_in_the_same_folder() {
    let mut w = world();
    let cwd = w.cwd.clone();
    w.k.switch_workspace(0);
    let work = env(&[("CLAUDE_CONFIG_DIR", "~/.claude-work")]);
    // Main on work for a moment: r starts there and keeps running.
    let top = w.k.new_folder("top");
    let r = claude(&mut w.k, "r", &cwd, Some(OTHER), Some(&top));
    w.k.set_space_env(0, work.clone(), "");
    let i = w.k.index_of(r).unwrap();
    let launch = w.k.launch(i, true).unwrap();
    w.k.tabs[i].status = Status::Holding {
        launch: Box::new(launch),
        since: Instant::now(),
        _ticket: crate::undo::Ticket::detached(),
    };
    w.k.set_space_env(0, BTreeMap::new(), "");
    assert_eq!(w.claude_dir_of(r), w.work_dir());
    // a, asleep beside it, and b in a folder inside top, both on default.
    let a = claude(&mut w.k, "a", &cwd, Some(ID), Some(&top));
    let inner = w.k.new_folder("inner");
    w.k.place_folder(&inner, &FolderAt::Into(top.clone()));
    let b = claude(&mut w.k, "b", &cwd, Some(ID), Some(&inner));
    let keeps = {
        let work = work.clone();
        w.k.keeps_for(move |k| k.set_space_env(0, work, ""))
    };
    let into = |id: u64| keeps.iter().find(|k| k.tab == id).map(|k| k.into.clone());
    // r runs on work already and is not kept; top can't give a default
    // without moving it, so a goes to a folder of its own and b's inner
    // folder takes the variable.
    assert_eq!(into(r), None);
    assert_eq!(into(a), Some(KeepIn::New("default".into())));
    assert_eq!(into(b), Some(KeepIn::Set(inner.clone())));
    w.k.set_space_env(0, work, "");
    w.k.apply_keeps(&keeps);
    for id in [a, b] {
        assert_eq!(w.claude_dir_of(id), w.own_dir());
    }
    let tab = w.k.by_id(r).unwrap();
    let place = w.k.roots(Place::of(&tab.spec)).at(&tab.spec.cwd);
    assert_eq!(
        place.claude,
        w.work_dir(),
        "r's next start is still on work"
    );
    assert!(
        !w.k.folder(&top)
            .unwrap()
            .env
            .contains_key("CLAUDE_CONFIG_DIR")
    );
}

// Dragged out of its folder with a shell, a claude tab whose folder gives
// it work is the only one the question names; both move.
#[test]
fn a_drag_names_only_the_tabs_whose_account_changes() {
    let mut w = world();
    let cwd = w.cwd.clone();
    w.k.switch_workspace(0);
    let job = w.k.new_folder("job");
    w.k.set_folder_env(&job, env(&[("CLAUDE_CONFIG_DIR", "~/.claude-work")]));
    let c = claude(&mut w.k, "c", &cwd, Some(ID), Some(&job));
    let mut sh = spec("sh", &cwd);
    sh.folder = Some(job.clone());
    let sh = {
        let index = w.k.insert(sh, None);
        w.k.tabs[index].id
    };
    let loose = Group::Loose(None);
    assert_eq!(
        w.k.place_leaves_account(&[c, sh], &loose),
        Some("CLAUDE_CONFIG_DIR")
    );
    assert_eq!(w.k.place_leavers(&[c, sh], &loose), [c]);
}

// An older kennel drops a workspace's variables the first time it saves
// (desktop/README.md). Every one that reads a tab's account, as kennels
// have since tabs remembered it, then fails a claude tab of that workspace
// with the way back rather than starting an empty session with its id: the
// account this kennel records at every launch is what tells it.
#[test]
fn a_workspaces_tab_read_without_its_workspaces_account_fails_rather_than_starts_empty() {
    let tmp = tempfile::tempdir().unwrap();
    let state = tmp.path().join("state");
    let home = tmp.path().join("home");
    let cwd = tmp.path().join("p");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&cwd).unwrap();
    let (mut k, _) = Kennel::load(state.clone(), home.clone(), "/".into());
    let work = k.new_workspace("Work");
    k.set_space_env(
        work,
        env(&[("CLAUDE_CONFIG_DIR", "~/.claude-work")]),
        "work",
    );
    k.switch_workspace(work);
    transcript(&home.join(".claude-work"), ID);
    let t = claude(&mut k, "t", &cwd, Some(ID), None);
    let i = k.index_of(t).unwrap();
    assert!(k.launch(i, false).is_some());
    k.save().unwrap();
    // The file as an older kennel saves it: the workspace stays, its
    // variables and account name go.
    let file = state.join("tabs.json");
    let mut json: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
    for space in json["workspaces"].as_array_mut().unwrap() {
        let space = space.as_object_mut().unwrap();
        space.remove("env");
        space.remove("account");
    }
    let tab = (json["tabs"].as_array().unwrap().iter())
        .find(|t| t["name"] == "t")
        .unwrap();
    assert_eq!(
        tab["account"].as_str().map(PathBuf::from),
        Some(home.join(".claude-work"))
    );
    fs::write(&file, json.to_string()).unwrap();
    let (mut old, _) = Kennel::load(state, home.clone(), "/".into());
    let i = old.index_of(t).unwrap();
    assert!(old.launch(i, false).is_none());
    let message = failed(&old, t).unwrap();
    assert!(
        message.starts_with(&crate::shown(
            "This session is in ~/.claude-work, and no workspace or folder"
        )),
        "{message}"
    );
}

// A codex id as codex makes them (UUIDv7): its first 48 bits are when it
// was made, here noon UTC on 2026-01-02, which names the day folder its
// rollout is filed in.
const V7: &str = "019b7e94-3200-7abc-8def-0123456789ab";

fn rollout(codex: &Path, day: &str, id: &str) {
    let dir = codex.join("sessions").join(day);
    fs::create_dir_all(&dir).unwrap();
    let meta = format!(r#"{{"type":"session_meta","payload":{{"id":"{id}","cwd":"/p"}}}}"#);
    fs::write(
        dir.join(format!("rollout-2026-01-02T12-00-00-{id}.jsonl")),
        meta + "\n",
    )
    .unwrap();
}

// A codex tab already there, which last ran on `account`.
fn codex(k: &mut Kennel, cwd: &Path, id: &str, account: Option<PathBuf>) -> usize {
    let mut s = spec("c", cwd);
    s.provider = Provider::Codex;
    s.session = Some(id.into());
    let index = k.insert(s, None);
    k.tabs[index].spec.account = account;
    index
}

#[test]
fn the_v7_test_id_names_its_day() {
    let millis = i64::from_str_radix(&V7.replace('-', "")[..12], 16).unwrap();
    let day = kennel::text::days_from_civil(2026, 1, 2);
    assert_eq!(millis, (day * 86_400 + 43_200) * 1000);
}

// Waking a codex tab moved off its account walks whole sessions/ folders,
// off the UI thread (find_rollout in ui/tabs.rs). Until each walk is in,
// launch starts nothing and fails nothing: the tab stays asleep, on no
// account, as it was.
#[test]
fn a_codex_tab_waits_asleep_for_the_walk_and_then_fails_with_the_way_back() {
    let mut w = world();
    let cwd = w.cwd.clone();
    let old = w.home.join(".codex-old");
    // Filed under a day its id doesn't name, so only a walk finds it.
    rollout(&old, "2024/05/05", V7);
    w.k.switch_workspace(0);
    let folder = w.k.new_folder("old");
    w.k.set_folder_env(&folder, env(&[("CODEX_HOME", "~/.codex-old")]));
    let index = codex(&mut w.k, &cwd, V7, Some(old.clone()));
    let id = w.k.tabs[index].id;
    let here = w.home.join(".codex");
    let first = w.k.rollout_to_find(index, false).unwrap();
    assert_eq!(first.dir, here);
    assert_eq!(first.id, V7);
    // A fresh start resumes nothing, so it looks nothing up.
    assert_eq!(w.k.rollout_to_find(index, true), None);
    for _ in 0..2 {
        assert!(w.k.launch(index, false).is_none());
        let tab = w.k.by_id(id).unwrap();
        assert!(matches!(tab.status, Status::Sleeping));
        assert!(tab.moved.is_none() && !tab.awake());
        assert_eq!(tab.spec.account, Some(old.clone()));
        // What the walk finds, as find_rollout hands it over.
        let unknown = w.k.rollout_to_find(index, false).unwrap();
        let there = kennel::sessions::rollout_anywhere(&unknown.dir, &unknown.id).is_some();
        assert_eq!(there, unknown.dir == old);
        w.k.rollouts.found(unknown, there);
    }
    assert_eq!(w.k.rollout_to_find(index, false), None);
    assert!(w.k.launch(index, false).is_none());
    assert!(
        failed(&w.k, id)
            .unwrap()
            .contains(&crate::shown("~/.codex-old"))
    );
    let moved = w.k.by_id(id).unwrap().moved.clone().unwrap();
    assert_eq!(moved.account, old);
    assert_eq!(moved.back.and_then(|b| b.folder), Some(folder));
    // The wake took what the walks found: the next one walks again.
    assert!(w.k.rollout_to_find(index, false).is_some());
}

// A rollout in the day folder its id names is found with no walk: the tab
// wakes at once.
#[test]
fn a_codex_rollout_on_its_day_wakes_the_tab_with_no_walk() {
    let mut w = world();
    let cwd = w.cwd.clone();
    w.k.switch_workspace(0);
    rollout(&w.home.join(".codex"), "2026/01/02", V7);
    let index = codex(&mut w.k, &cwd, V7, Some(w.home.join(".codex-old")));
    assert_eq!(w.k.rollout_to_find(index, false), None);
    assert_eq!(w.k.launch(index, false).unwrap().args, ["resume", V7]);
}

// Reopened with ctrl+shift+t, a codex tab whose rollout is in its day folder
// under the account it last ran on goes to that account, looked up with no
// walk of sessions/ (has_session).
#[test]
fn a_reopened_codex_tab_finds_its_account_without_walking() {
    let mut w = world();
    let cwd = w.cwd.clone();
    w.k.switch_workspace(0);
    let old = w.home.join(".codex-old");
    rollout(&old, "2026/01/02", V7);
    let index = codex(&mut w.k, &cwd, V7, Some(old.clone()));
    let closed = w.k.tabs.remove(index).spec;
    w.k.active = 0;
    closed::remember(&mut w.k.closed, Closed::new(closed, None));
    let Some(Reopened::Added(index)) = w.k.reopen(0) else {
        panic!("not reopened");
    };
    assert_eq!(w.k.tabs[index].spec.account, Some(old.clone()));
    assert_eq!(w.k.rollout_to_find(index, false), None);
    assert_eq!(w.k.launch(index, false).unwrap().args, ["resume", V7]);
}
