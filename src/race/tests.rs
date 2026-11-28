// Each test makes throwaway repositories with the real git, and lanes whose
// "agent" edits files the way one would: plain file writes, or a stand-in
// script run by sh that edits, commits and exits. Without git on the
// machine they pass without checking anything, as git.rs's own do.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use super::*;

fn sh_git(dir: &Path, args: &[&str]) -> Option<String> {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

fn git_ok(dir: &Path, args: &[&str]) {
    assert!(
        sh_git(dir, args).is_some(),
        "git {args:?} in {}",
        dir.display()
    );
}

struct Repo {
    _tmp: tempfile::TempDir,
    root: PathBuf,
    home: PathBuf,
    base: String,
}

impl Repo {
    // A clone with a few files committed on main, and its own identity so
    // commits and cherry-picks never need the user's. None without git.
    fn new() -> Option<Repo> {
        Repo::new_in(None)
    }

    // The same, in a folder of `top` when there is one.
    fn new_in(top: Option<&Path>) -> Option<Repo> {
        let tmp = match top {
            Some(top) => tempfile::tempdir_in(top).unwrap(),
            None => tempfile::tempdir().unwrap(),
        };
        // The real path: git reports one, and a Mac's temporary folder is
        // under a link.
        let root = crate::platform::canonical(tmp.path());
        let home = root.join("api");
        fs::create_dir(&home).unwrap();
        sh_git(&home, &["init", "-q"])?;
        git_ok(&home, &["symbolic-ref", "HEAD", "refs/heads/main"]);
        for (key, value) in [
            ("user.name", "t"),
            ("user.email", "t@t"),
            ("commit.gpgsign", "false"),
            ("core.autocrlf", "false"),
            ("core.hooksPath", "no-hooks-here"),
        ] {
            git_ok(&home, &["config", key, value]);
        }
        fs::write(home.join("a.txt"), "one\ntwo\nthree\n").unwrap();
        fs::write(home.join("b.txt"), "bee\n").unwrap();
        fs::create_dir(home.join("src")).unwrap();
        fs::write(home.join("src/main.rs"), "fn main() {}\n").unwrap();
        fs::write(home.join(".gitignore"), "target/\n").unwrap();
        git_ok(&home, &["add", "-A"]);
        git_ok(&home, &["commit", "-qm", "start"]);
        let base = head_commit(&home).unwrap();
        Some(Repo {
            _tmp: tmp,
            root,
            home,
            base,
        })
    }

    fn lane(&self, name: &str) -> Lane {
        Lane {
            branch: format!("race/t-{name}"),
            path: self.root.join(format!("api.worktrees/race-t-{name}")),
            agent: Provider::Claude,
            env: None,
            space: None,
            folder: None,
        }
    }

    fn make(&self, names: &[&str]) -> Vec<Lane> {
        let lanes: Vec<Lane> = names.iter().map(|n| self.lane(n)).collect();
        make(&self.home, &self.base, &pairs(&lanes)).unwrap();
        lanes
    }

    fn commit(&self, dir: &Path, message: &str) {
        git_ok(dir, &["add", "-A"]);
        git_ok(dir, &["commit", "-qm", message, "--allow-empty"]);
    }
}

fn pairs(lanes: &[Lane]) -> Vec<(String, PathBuf)> {
    lanes
        .iter()
        .map(|l| (l.branch.clone(), l.path.clone()))
        .collect()
}

const ALL: Keep = Keep {
    commits: true,
    changes: true,
};

// Everything that says what a checkout is: its HEAD, its status, its index
// and every file's bytes outside .git.
#[derive(Debug, PartialEq, Eq)]
struct Picture {
    head: String,
    status: String,
    index: String,
    files: BTreeMap<String, Vec<u8>>,
}

fn picture(dir: &Path) -> Picture {
    let mut files = BTreeMap::new();
    walk(dir, dir, &mut files);
    Picture {
        head: head_commit(dir).unwrap_or_default(),
        status: sh_git(dir, &["status", "--porcelain", "-uall"]).unwrap_or_default(),
        index: sh_git(dir, &["ls-files", "-s"]).unwrap_or_default(),
        files,
    }
}

fn walk(top: &Path, dir: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
    let Ok(list) = fs::read_dir(dir) else {
        return;
    };
    for entry in list.flatten() {
        let path = entry.path();
        if path.file_name().is_some_and(|n| n == ".git") {
            continue;
        }
        if path.is_dir() {
            walk(top, &path, out);
        } else {
            let rel = path.strip_prefix(top).unwrap();
            let rel = rel.to_string_lossy().replace('\\', "/");
            out.insert(rel, fs::read(&path).unwrap());
        }
    }
}

fn branches(dir: &Path) -> String {
    sh_git(dir, &["branch", "--format=%(refname:short) %(objectname)"]).unwrap()
}

fn worktrees(dir: &Path) -> String {
    sh_git(dir, &["worktree", "list", "--porcelain"]).unwrap()
}

// A made-up path this system reads as whole, as a lane's must be.
fn whole(rel: &str) -> PathBuf {
    PathBuf::from(format!("{}{rel}", crate::platform::ROOT))
}

#[test]
fn a_race_round_trips_and_a_folder_without_one_is_written_as_before() {
    let mut folder = crate::folders::Folder::new("fix the login redirect");
    let before = serde_json::to_string(&folder).unwrap();
    assert!(!before.contains("race"), "{before}");
    let again: crate::folders::Folder = serde_json::from_str(&before).unwrap();
    assert_eq!(serde_json::to_string(&again).unwrap(), before);

    let mut race = Race::new(
        "Fix the login redirect, key sk-ant-api03-abcdefghijklmnopqrstuvwxyz0123",
        &whole("home/me/api"),
        "a1b2c3d",
        Some("main".into()),
        1_763_460_000,
    );
    assert!(!race.task.contains("abcdefghijklmnop"), "{}", race.task);
    race.lanes.push(Lane {
        branch: "race/fix-claude".into(),
        path: whole("home/me/api.worktrees/race-fix-claude"),
        agent: Provider::Claude,
        env: None,
        space: None,
        folder: None,
    });
    race.lanes.push(Lane {
        branch: "race/fix-codex-work".into(),
        path: whole("home/me/api.worktrees/race-fix-codex-work"),
        agent: Provider::Codex,
        env: Some("9d0".into()),
        space: None,
        folder: Some("c1".into()),
    });
    race.lanes.push(Lane {
        branch: "race/fix-claude-work".into(),
        path: whole("home/me/api.worktrees/race-fix-claude-work"),
        agent: Provider::Claude,
        env: None,
        space: Some("w2".into()),
        folder: Some("c2".into()),
    });
    race.kept = Some(1);
    folder.race = Some(race.clone());
    let text = serde_json::to_string(&folder).unwrap();
    let back: crate::folders::Folder = serde_json::from_str(&text).unwrap();
    assert_eq!(back.race, Some(race));
}

#[test]
fn a_hand_edited_race_loads_as_far_as_it_makes_sense() {
    let at = |rel: &str| serde_json::to_string(&whole(rel)).unwrap();
    let text = r#"{"id":"f","name":"r","race":{"task":"t","home":@H,"base":"b",
        "lanes":[{"branch":"x","path":@P,"agent":"claude","env":"gone"},
                 {"branch":"y","agent":"codex"},
                 {"branch":"z","path":"relative","agent":"codex"},
                 {"branch":"w","path":@W,"agent":"nobody"}],
        "kept":7}}"#
        .replace("@H", &at("h"))
        .replace("@P", &at("p"))
        .replace("@W", &at("w"));
    let folder: crate::folders::Folder = serde_json::from_str(&text).unwrap();
    let race = folder.race.unwrap();
    assert_eq!(race.lanes.len(), 1);
    // An env naming no folder loads; the desktop app falls back to the race
    // folder's own variables.
    assert_eq!(race.lanes[0].env.as_deref(), Some("gone"));
    assert_eq!(race.kept, None);
    for broken in [r#""race":7"#, r#""race":{"task":1}"#, r#""race":null"#] {
        let text = format!(r#"{{"id":"f","name":"r",{broken}}}"#);
        let folder: crate::folders::Folder = serde_json::from_str(&text).unwrap();
        assert_eq!(folder.race, None, "{broken}");
    }
}

#[test]
fn branch_names_come_from_the_task_and_skip_taken_ones() {
    assert_eq!(
        slug("Fix the login redirect\nand more"),
        "fix-the-login-redirect"
    );
    assert_eq!(slug("  \n Ünïcode: 100% done!"), "n-code-100-done");
    assert_eq!(slug("???"), "task");
    assert!(slug(&"word ".repeat(40)).len() <= 32);
    assert_eq!(slug(&"x".repeat(80)).len(), 32);
    let prefix = prefix("Fix the login redirect");
    assert_eq!(prefix, "race/fix-the-login-redirect");
    let labels: Vec<String> = ["claude", "codex", "claude work", "claude"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    let names = lane_branches(&prefix, &labels);
    assert_eq!(
        names,
        [
            "race/fix-the-login-redirect-claude",
            "race/fix-the-login-redirect-codex",
            "race/fix-the-login-redirect-claude-work",
            "race/fix-the-login-redirect-claude-2",
        ]
    );
    for name in &names {
        assert_eq!(git::check_branch(name), Ok(()));
    }
    let taken = ["race/t-claude", "race/t-claude-2"];
    let free = free_branches(&["race/t-claude".into(), "race/t-codex".into()], |n| {
        taken.contains(&n)
    });
    assert_eq!(free, ["race/t-claude-3", "race/t-codex"]);
    // A number never lands on a later lane's own name.
    let free = free_branches(&["a".into(), "a-2".into()], |n| n == "a");
    assert_eq!(free, ["a-3", "a-2"]);
}

#[test]
fn every_lane_starts_at_the_base_even_once_home_has_moved() {
    let Some(repo) = Repo::new() else { return };
    // Home moves on after the base was read, as it can while the lanes are
    // made one after another.
    fs::write(repo.home.join("b.txt"), "moved\n").unwrap();
    repo.commit(&repo.home, "moved on");
    let lanes = repo.make(&["claude", "codex", "claude-2"]);
    for lane in &lanes {
        assert_eq!(head_commit(&lane.path).as_deref(), Some(repo.base.as_str()));
        assert_eq!(
            git::head(&lane.path),
            Some(git::Head::Branch(lane.branch.clone()))
        );
        assert_eq!(
            fs::read_to_string(lane.path.join("b.txt")).unwrap(),
            "bee\n"
        );
    }
    assert!(has_branch(&repo.home, "race/t-codex"));
    assert!(!has_branch(&repo.home, "race/t-nobody"));
}

#[test]
fn a_lane_git_refuses_takes_the_others_back_with_it() {
    let Some(repo) = Repo::new() else { return };
    // The third lane's branch is taken by the time git gets to it.
    let lanes: Vec<Lane> = ["one", "two", "three"]
        .iter()
        .map(|n| repo.lane(n))
        .collect();
    git_ok(&repo.home, &["branch", &lanes[2].branch]);
    let (branches_before, trees_before) = (branches(&repo.home), worktrees(&repo.home));
    let refused = make(&repo.home, &repo.base, &pairs(&lanes)).unwrap_err();
    assert_eq!(refused.lane, 2);
    assert!(
        refused.message.contains("already exists"),
        "{}",
        refused.message
    );
    assert_eq!(branches(&repo.home), branches_before);
    assert_eq!(worktrees(&repo.home), trees_before);
    assert!(!lanes[0].path.exists() && !lanes[1].path.exists());
}

// git makes a lane's branch before its folder: when the folder can't be
// made (a file sits where its parent should be), the branch it left goes
// with the lanes made before it.
#[test]
fn a_lane_whose_folder_git_cant_make_leaves_no_branch() {
    let Some(repo) = Repo::new() else { return };
    let mut lanes: Vec<Lane> = ["one", "two"].iter().map(|n| repo.lane(n)).collect();
    let blocker = repo.root.join("a-file");
    fs::write(&blocker, "not a folder").unwrap();
    lanes[1].path = blocker.join("race-t-two");
    let (branches_before, trees_before) = (branches(&repo.home), worktrees(&repo.home));
    let refused = make(&repo.home, &repo.base, &pairs(&lanes)).unwrap_err();
    assert_eq!(refused.lane, 1);
    assert_eq!(branches(&repo.home), branches_before);
    assert_eq!(worktrees(&repo.home), trees_before);
    assert!(!lanes[0].path.exists());
}

#[test]
fn changes_count_every_kind_of_file_against_the_base() {
    let Some(repo) = Repo::new() else { return };
    let lanes = repo.make(&["commits", "loose", "both"]);
    // Commits only: an edit and a delete.
    let one = &lanes[0].path;
    fs::write(one.join("a.txt"), "one\n2\nthree\nfour\n").unwrap();
    fs::remove_file(one.join("b.txt")).unwrap();
    repo.commit(one, "edit and delete");
    // Uncommitted only: a new untracked file, a binary one, and an ignored
    // one that never counts.
    let two = &lanes[1].path;
    fs::write(two.join("new.txt"), "x\ny").unwrap();
    fs::write(two.join("logo.bin"), [0u8, 1, 2, 0, 9]).unwrap();
    fs::create_dir(two.join("target")).unwrap();
    fs::write(two.join("target/out"), "built").unwrap();
    // Both.
    let three = &lanes[2].path;
    fs::write(three.join("src/lib.rs"), "pub fn f() {}\n").unwrap();
    repo.commit(three, "add lib");
    fs::write(three.join("src/main.rs"), "fn main() { f() }\n").unwrap();

    let c = changes(one, &repo.base).unwrap();
    assert_eq!((c.commits, c.uncommitted), (1, 0));
    assert_eq!(c.count(Did::Edited), 1);
    assert_eq!(c.count(Did::Deleted), 1);
    assert_eq!(c.lines(), (2, 2));

    let c = changes(two, &repo.base).unwrap();
    assert_eq!((c.commits, c.uncommitted), (0, 2));
    let paths: Vec<&str> = c.files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(paths, ["logo.bin", "new.txt"]);
    assert_eq!(c.files[0].lines, None);
    assert_eq!(c.files[1].lines, Some((2, 0)));

    let c = changes(three, &repo.base).unwrap();
    assert_eq!((c.commits, c.uncommitted), (1, 1));
    assert_eq!((c.count(Did::Added), c.count(Did::Edited)), (1, 1));

    let shown = diff(three, &repo.base, "src/main.rs").unwrap();
    assert!(shown.contains("+fn main() { f() }"), "{shown}");
    let shown = diff(two, &repo.base, "new.txt").unwrap();
    assert!(shown.contains("+x") && shown.contains("+y"), "{shown}");
    assert!(
        diff(two, &repo.base, "logo.bin")
            .unwrap()
            .contains("Binary")
    );
    // Reading changed nothing in the lane.
    let before = picture(three);
    changes(three, &repo.base).unwrap();
    assert_eq!(picture(three), before);
}

// A lane's stand-in agent: a script run by sh in the worktree that edits
// files, commits one and exits, as an agent's shell commands would.
#[test]
fn a_stand_in_agent_that_edits_and_exits_is_kept_exactly() {
    let Some(repo) = Repo::new() else { return };
    let lanes = repo.make(&["sh", "other"]);
    let script = "printf 'one\\ntwo\\nthree\\nfour\\n' > a.txt && git add a.txt \
                  && git commit -qm 'add four' && rm b.txt && echo hi > hello.txt";
    let ran = Command::new("sh")
        .arg("-c")
        .arg(script)
        .current_dir(&lanes[0].path)
        .status();
    if !ran.is_ok_and(|s| s.success()) {
        return;
    }
    let lane_files = picture(&lanes[0].path).files;
    let kept = keep(&repo.home, "race1", &repo.base, &lanes[0], ALL).unwrap();
    assert_eq!((kept.commits, kept.files), (1, 2));
    assert_eq!(picture(&repo.home).files, lane_files);
    // The commit came over; the rest is left uncommitted to read first.
    let subject = sh_git(&repo.home, &["log", "-1", "--format=%s"]).unwrap();
    assert_eq!(subject.trim(), "add four");
    let status = sh_git(&repo.home, &["status", "--porcelain"]).unwrap();
    assert!(
        status.contains(" D b.txt") && status.contains("?? hello.txt"),
        "{status}"
    );
    // What home was is one reset away.
    let before = sh_git(&repo.home, &["rev-parse", &kept.before]).unwrap();
    assert_eq!(before.trim(), repo.base);
    assert_eq!(kept.before, "refs/kennel/race/race1/before");
    // The other lane is untouched.
    assert_eq!(head_commit(&lanes[1].path).unwrap(), repo.base);
}

#[test]
fn keeping_only_commits_or_only_changes_brings_only_those() {
    let Some(repo) = Repo::new() else { return };
    let lanes = repo.make(&["a"]);
    let lane = &lanes[0];
    fs::write(lane.path.join("a.txt"), "one\ntwo\nthree\ncommitted\n").unwrap();
    repo.commit(&lane.path, "committed");
    fs::write(lane.path.join("loose.txt"), "loose\n").unwrap();
    // Each kept into a fresh checkout of the base of its own.
    let only = |what: Keep, name: &str| {
        let at = repo.root.join(name);
        let at_text = at.to_string_lossy().into_owned();
        git_ok(
            &repo.home,
            &["worktree", "add", "-q", "--detach", &at_text, &repo.base],
        );
        let kept = keep(&at, name, &repo.base, lane, what).unwrap();
        (kept, picture(&at).files)
    };
    let commits = Keep {
        commits: true,
        changes: false,
    };
    let (kept, files) = only(commits, "commits");
    assert_eq!((kept.commits, kept.files), (1, 0));
    assert!(files["a.txt"].ends_with(b"committed\n"));
    assert!(!files.contains_key("loose.txt"));
    let changes = Keep {
        commits: false,
        changes: true,
    };
    let (kept, files) = only(changes, "changes");
    assert_eq!((kept.commits, kept.files), (0, 1));
    assert_eq!(files["a.txt"], b"one\ntwo\nthree\n");
    assert_eq!(files["loose.txt"], b"loose\n");
}

#[test]
fn a_conflicting_cherry_pick_leaves_home_exactly_as_it_was() {
    let Some(repo) = Repo::new() else { return };
    let lanes = repo.make(&["a"]);
    fs::write(lanes[0].path.join("a.txt"), "lane\n").unwrap();
    repo.commit(&lanes[0].path, "lane's take");
    fs::write(repo.home.join("a.txt"), "home\n").unwrap();
    repo.commit(&repo.home, "home's take");
    // An untracked file of yours in home stays through it all.
    fs::write(repo.home.join("notes.txt"), "mine").unwrap();
    let before = picture(&repo.home);
    match keep(&repo.home, "r", &repo.base, &lanes[0], ALL).unwrap_err() {
        KeepFailed::Conflict(on) => assert!(on.contains("lane's take"), "{on}"),
        other => panic!("{other:?}"),
    }
    assert_eq!(picture(&repo.home), before);
    assert!(home_ready(&repo.home).is_ok());
}

// A lane's commit can add a file home ignores (an agent's `git add -f
// .env`, or a commit that first takes the line out of .gitignore). git's
// cherry-pick writes over an ignored file as if it weren't there, and a
// failed keep's reset would then delete it, so the keep is refused first.
#[test]
fn a_keep_never_writes_over_a_file_home_ignores_or_doesnt_track() {
    let Some(repo) = Repo::new() else { return };
    fs::write(repo.home.join(".gitignore"), "target/\n.env\n").unwrap();
    repo.commit(&repo.home, "ignore .env");
    let base = head_commit(&repo.home).unwrap();
    let lane = |name: &str| {
        let lane = repo.lane(name);
        make(&repo.home, &base, &pairs(std::slice::from_ref(&lane))).unwrap();
        lane
    };
    let no_mark = || {
        sh_git(
            &repo.home,
            &["rev-parse", "--verify", "--quiet", &Race::before_ref("r")],
        )
        .is_none()
    };
    fs::write(repo.home.join(".env"), "SECRET=mine\n").unwrap();
    fs::create_dir_all(repo.home.join("target")).unwrap();
    fs::write(repo.home.join("target/app.log"), "my log\n").unwrap();
    fs::write(repo.home.join("notes"), "my notes\n").unwrap();

    // Forced in, after a commit of its own.
    let forced = lane("forced");
    fs::write(forced.path.join("b.txt"), "lane\n").unwrap();
    repo.commit(&forced.path, "first");
    fs::write(forced.path.join(".env"), "LANE=1\n").unwrap();
    git_ok(&forced.path, &["add", "-f", ".env"]);
    git_ok(&forced.path, &["commit", "-qm", "env"]);
    let before = picture(&repo.home);
    match keep(&repo.home, "r", &base, &forced, ALL).unwrap_err() {
        KeepFailed::Overwrites(file) => assert_eq!(file, ".env"),
        other => panic!("{other:?}"),
    }
    assert_eq!(picture(&repo.home), before);
    assert!(no_mark());

    // Unignored by one commit, added by the next.
    let unignored = lane("unignored");
    fs::write(unignored.path.join(".gitignore"), ".env\n").unwrap();
    repo.commit(&unignored.path, "unignore target");
    fs::create_dir_all(unignored.path.join("target")).unwrap();
    fs::write(unignored.path.join("target/app.log"), "lane log\n").unwrap();
    repo.commit(&unignored.path, "log");
    match keep(&repo.home, "r", &base, &unignored, ALL).unwrap_err() {
        KeepFailed::Overwrites(file) => assert_eq!(file, "target/app.log"),
        other => panic!("{other:?}"),
    }
    assert_eq!(picture(&repo.home), before);

    // Under a file home has where the lane has a folder.
    let under = lane("under");
    fs::create_dir_all(under.path.join("notes")).unwrap();
    fs::write(under.path.join("notes/todo.txt"), "lane\n").unwrap();
    repo.commit(&under.path, "notes");
    match keep(&repo.home, "r", &base, &under, ALL).unwrap_err() {
        KeepFailed::Overwrites(file) => assert_eq!(file, "notes"),
        other => panic!("{other:?}"),
    }
    assert_eq!(picture(&repo.home), before);
    assert!(no_mark());

    // A file home tracks too is the cherry-pick's to merge or stop on.
    let both = lane("both");
    fs::write(both.path.join("c.txt"), "lane\n").unwrap();
    repo.commit(&both.path, "lane's c");
    fs::write(repo.home.join("c.txt"), "home\n").unwrap();
    git_ok(&repo.home, &["add", "c.txt"]);
    git_ok(&repo.home, &["commit", "-qm", "home's c"]);
    let before = picture(&repo.home);
    match keep(&repo.home, "r", &base, &both, ALL).unwrap_err() {
        KeepFailed::Conflict(on) => assert!(on.contains("lane's c"), "{on}"),
        other => panic!("{other:?}"),
    }
    assert_eq!(picture(&repo.home), before);

    // Once yours is moved away, the same lane keeps.
    fs::remove_file(repo.home.join(".env")).unwrap();
    let kept = keep(&repo.home, "r", &base, &forced, ALL).unwrap();
    assert_eq!(kept.commits, 2);
    assert_eq!(fs::read(repo.home.join(".env")).unwrap(), b"LANE=1\n");
    assert_eq!(
        fs::read(repo.home.join("target/app.log")).unwrap(),
        b"my log\n"
    );
}

// A lane changed a file home has stopped tracking since the base and now
// ignores: the cherry-pick would write the lane's copy over yours, stop on
// a modify/delete conflict, and its abort would then delete it.
#[test]
fn a_keep_never_writes_over_a_file_home_stopped_tracking_that_the_lane_changed() {
    let Some(repo) = Repo::new() else { return };
    fs::write(repo.home.join("config.local"), "secret=1\n").unwrap();
    repo.commit(&repo.home, "config");
    let base = head_commit(&repo.home).unwrap();
    let lane = repo.lane("edits");
    make(&repo.home, &base, &pairs(std::slice::from_ref(&lane))).unwrap();
    fs::write(lane.path.join("config.local"), "lane=1\n").unwrap();
    repo.commit(&lane.path, "lane edits config");

    git_ok(&repo.home, &["rm", "-q", "--cached", "config.local"]);
    fs::write(repo.home.join(".gitignore"), "target/\nconfig.local\n").unwrap();
    git_ok(&repo.home, &["add", ".gitignore"]);
    git_ok(&repo.home, &["commit", "-qm", "untrack config"]);
    fs::write(repo.home.join("config.local"), "MY PRECIOUS\n").unwrap();

    let before = picture(&repo.home);
    match keep(&repo.home, "r", &base, &lane, ALL).unwrap_err() {
        KeepFailed::Overwrites(file) => assert_eq!(file, "config.local"),
        other => panic!("{other:?}"),
    }
    assert_eq!(picture(&repo.home), before);
    assert_eq!(
        fs::read(repo.home.join("config.local")).unwrap(),
        b"MY PRECIOUS\n"
    );
    let mark = Race::before_ref("r");
    assert!(sh_git(&repo.home, &["rev-parse", "--verify", "-q", &mark]).is_none());
}

// The lane's uncommitted edit or delete of a file home has stopped tracking
// since the base and now ignores: a plain `git apply` would change or
// delete your copy whatever git thinks of it, and `git status` would show
// nothing. The keep is refused, and the commit picked before is taken back.
#[test]
fn uncommitted_changes_never_change_or_delete_a_file_home_stopped_tracking() {
    let Some(repo) = Repo::new() else { return };
    fs::write(repo.home.join("config.local"), "a\nb\nc\n").unwrap();
    repo.commit(&repo.home, "config");
    let base = head_commit(&repo.home).unwrap();
    let edits = repo.lane("edits");
    let deletes = repo.lane("deletes");
    make(&repo.home, &base, &pairs(&[edits.clone(), deletes.clone()])).unwrap();
    fs::write(edits.path.join("new.txt"), "picked\n").unwrap();
    repo.commit(&edits.path, "picked");
    fs::write(edits.path.join("config.local"), "a\nLANE\nc\n").unwrap();
    fs::remove_file(deletes.path.join("config.local")).unwrap();

    git_ok(&repo.home, &["rm", "-q", "--cached", "config.local"]);
    fs::write(repo.home.join(".gitignore"), "target/\nconfig.local\n").unwrap();
    git_ok(&repo.home, &["add", ".gitignore"]);
    git_ok(&repo.home, &["commit", "-qm", "untrack config"]);
    let mark = Race::before_ref("r");

    // Yours has a line of its own, so the lane's edit would apply to it.
    fs::write(repo.home.join("config.local"), "a\nb\nc\nMY PRECIOUS\n").unwrap();
    let before = picture(&repo.home);
    match keep(&repo.home, "r", &base, &edits, ALL).unwrap_err() {
        KeepFailed::Overwrites(file) => assert_eq!(file, "config.local"),
        other => panic!("{other:?}"),
    }
    assert_eq!(picture(&repo.home), before);
    assert!(sh_git(&repo.home, &["rev-parse", "--verify", "-q", &mark]).is_none());

    // Yours still matches the base, so the lane's delete would take it.
    fs::write(repo.home.join("config.local"), "a\nb\nc\n").unwrap();
    let before = picture(&repo.home);
    match keep(&repo.home, "r", &base, &deletes, ALL).unwrap_err() {
        KeepFailed::Overwrites(file) => assert_eq!(file, "config.local"),
        other => panic!("{other:?}"),
    }
    assert_eq!(picture(&repo.home), before);
    assert!(sh_git(&repo.home, &["rev-parse", "--verify", "-q", &mark]).is_none());

    // With yours moved away, the delete has nothing to take and the edit
    // nothing to apply to: git says so, and the picked commit goes back.
    fs::remove_file(repo.home.join("config.local")).unwrap();
    let before = picture(&repo.home);
    match keep(&repo.home, "r", &base, &edits, ALL).unwrap_err() {
        KeepFailed::Refused(said) => assert!(said.contains("config.local"), "{said}"),
        other => panic!("{other:?}"),
    }
    assert_eq!(picture(&repo.home), before);
}

// A lane that turns a folder home tracks into a file, committed or not:
// git would take the folder away, and with it the files in it that home
// ignores or doesn't track, which were never committed anywhere.
#[test]
fn a_keep_never_deletes_untracked_files_in_a_folder_the_lane_makes_a_file() {
    let Some(repo) = Repo::new() else { return };
    fs::create_dir_all(repo.home.join("foo")).unwrap();
    fs::write(repo.home.join("foo/a"), "tracked\n").unwrap();
    fs::write(repo.home.join(".gitignore"), "target/\nfoo/*.secret\n").unwrap();
    repo.commit(&repo.home, "foo");
    let base = head_commit(&repo.home).unwrap();
    let committed = repo.lane("committed");
    let uncommitted = repo.lane("uncommitted");
    make(
        &repo.home,
        &base,
        &pairs(&[committed.clone(), uncommitted.clone()]),
    )
    .unwrap();
    for lane in [&committed, &uncommitted] {
        git_ok(&lane.path, &["rm", "-rq", "foo"]);
        fs::write(lane.path.join("foo"), "now a file\n").unwrap();
    }
    repo.commit(&committed.path, "foo is a file");
    fs::write(repo.home.join("foo/my.secret"), "never committed\n").unwrap();
    let mark = Race::before_ref("r");

    let before = picture(&repo.home);
    for lane in [&committed, &uncommitted] {
        match keep(&repo.home, "r", &base, lane, ALL).unwrap_err() {
            KeepFailed::Overwrites(file) => assert_eq!(file, "foo/my.secret"),
            other => panic!("{other:?}"),
        }
        assert_eq!(picture(&repo.home), before);
        assert!(sh_git(&repo.home, &["rev-parse", "--verify", "-q", &mark]).is_none());
    }

    // An untracked file that isn't ignored counts the same.
    fs::remove_file(repo.home.join("foo/my.secret")).unwrap();
    fs::write(repo.home.join("foo/draft.txt"), "mine\n").unwrap();
    match keep(&repo.home, "r", &base, &committed, ALL).unwrap_err() {
        KeepFailed::Overwrites(file) => assert_eq!(file, "foo/draft.txt"),
        other => panic!("{other:?}"),
    }

    // With nothing of yours in it, the folder becomes the lane's file.
    fs::remove_file(repo.home.join("foo/draft.txt")).unwrap();
    let kept = keep(&repo.home, "r", &base, &committed, ALL).unwrap();
    assert_eq!(kept.commits, 1);
    assert_eq!(fs::read(repo.home.join("foo")).unwrap(), b"now a file\n");
}

// Whether `dir`'s disk finds a file by a name in another case, as a Mac's
// and a Windows PC's do.
fn ignores_case(dir: &Path) -> bool {
    let probe = dir.join("case-probe");
    fs::write(&probe, "").unwrap();
    let blind = fs::symlink_metadata(dir.join("CASE-PROBE")).is_ok();
    fs::remove_file(&probe).unwrap();
    blind
}

// The names in `dir` as its disk spells them.
fn names_in(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

// A home that tracks Readme.md and Docs/a, and a lane off it.
fn case_repo(top: Option<&Path>) -> Option<(Repo, String, Lane)> {
    let repo = Repo::new_in(top)?;
    fs::create_dir(repo.home.join("Docs")).unwrap();
    fs::write(repo.home.join("Docs/a"), "doc\n").unwrap();
    fs::write(repo.home.join("Readme.md"), "read me\n").unwrap();
    repo.commit(&repo.home, "docs");
    let base = head_commit(&repo.home).unwrap();
    let lane = repo.lane("case");
    make(&repo.home, &base, &pairs(std::slice::from_ref(&lane))).unwrap();
    Some((repo, base, lane))
}

// A lane that renames a file or a folder only in its case. On a disk that
// ignores case, home's Readme.md is found by the name README.md too, and
// must count as the tracked file it is, not as one of yours git would write
// over. Runs on the disk the temporary folder is on, and in
// KENNEL_CASE_BLIND's folder when that is set (see AGENTS.md), so Linux
// can test the other kind of disk too.
#[test]
fn a_rename_that_changes_only_case_keeps_or_says_why_not() {
    let top = std::env::var_os("KENNEL_CASE_BLIND").map(PathBuf::from);
    let top = top.as_deref();

    // Committed: the cherry-pick renames both, whatever the disk.
    let Some((repo, base, lane)) = case_repo(top) else {
        return;
    };
    let blind = ignores_case(&repo.home);
    git_ok(&lane.path, &["mv", "Readme.md", "README.md"]);
    git_ok(&lane.path, &["mv", "Docs", "tmp"]);
    git_ok(&lane.path, &["mv", "tmp", "docs"]);
    repo.commit(&lane.path, "case only");
    let kept = keep(&repo.home, "r", &base, &lane, ALL).unwrap();
    assert_eq!(kept.commits, 1);
    let tracked = sh_git(&repo.home, &["ls-files"]).unwrap();
    assert!(tracked.contains("README.md\n") && tracked.contains("docs/a\n"));
    assert!(!tracked.contains("Readme.md") && !tracked.contains("Docs/"));
    let names = names_in(&repo.home);
    assert!(names.contains(&"README.md".to_string()), "{names:?}");
    assert!(names.contains(&"docs".to_string()), "{names:?}");
    assert_eq!(sh_git(&repo.home, &["status", "--porcelain"]).unwrap(), "");

    // Uncommitted: git apply can't rename only the case on a disk that
    // ignores it, so the keep says so and nothing changes; elsewhere it
    // keeps. Either way the rename is never dropped without a word.
    let Some((repo, base, lane)) = case_repo(top) else {
        return;
    };
    fs::write(lane.path.join("new.txt"), "picked\n").unwrap();
    repo.commit(&lane.path, "picked");
    git_ok(&lane.path, &["mv", "Readme.md", "README.md"]);
    let before = picture(&repo.home);
    match keep(&repo.home, "r", &base, &lane, ALL) {
        Err(KeepFailed::CaseRenamed(file)) if blind => {
            assert_eq!(file, "README.md");
            assert_eq!(picture(&repo.home), before);
            let mark = Race::before_ref("r");
            assert!(sh_git(&repo.home, &["rev-parse", "--verify", "-q", &mark]).is_none());
        }
        Ok(kept) if !blind => {
            assert_eq!((kept.commits, kept.files), (1, 2));
            let names = names_in(&repo.home);
            assert!(names.contains(&"README.md".to_string()), "{names:?}");
            assert!(!names.contains(&"Readme.md".to_string()), "{names:?}");
        }
        other => panic!("blind {blind}: {other:?}"),
    }
    // The lane's own index and files are as they were.
    let staged = sh_git(&lane.path, &["status", "--porcelain"]).unwrap();
    assert!(staged.contains("README.md"), "{staged}");

    // A file of yours home doesn't track still counts, by its own name:
    // on a disk that ignores case the lane's NOTES.md would be written
    // over your notes.md.
    let Some((repo, base, lane)) = case_repo(top) else {
        return;
    };
    fs::write(lane.path.join("NOTES.md"), "lane\n").unwrap();
    repo.commit(&lane.path, "notes");
    fs::write(repo.home.join("notes.md"), "MY PRECIOUS\n").unwrap();
    let before = picture(&repo.home);
    match keep(&repo.home, "r", &base, &lane, ALL) {
        Err(KeepFailed::Overwrites(file)) if blind => {
            assert_eq!(file, "notes.md");
            assert_eq!(picture(&repo.home), before);
        }
        Ok(kept) if !blind => assert_eq!(kept.commits, 1),
        other => panic!("blind {blind}: {other:?}"),
    }
    assert_eq!(
        fs::read(repo.home.join("notes.md")).unwrap(),
        b"MY PRECIOUS\n"
    );
}

// Home's disk spells a tracked file otherwise than HEAD does, which git
// status calls clean on a disk that ignores case: Readme.md renamed to
// README.md in a file manager, and HEAD's Docs/a and docs/b, which git
// puts in one folder Docs there. A lane that changes the file by HEAD's
// spelling keeps, its commits and its uncommitted changes alike: the file
// is tracked, not one of yours.
#[test]
fn a_tracked_file_renamed_only_on_homes_disk_keeps() {
    let top = std::env::var_os("KENNEL_CASE_BLIND").map(PathBuf::from);
    let top = top.as_deref();
    for committed in [true, false] {
        let Some((repo, base, lane)) = case_repo(top) else {
            return;
        };
        let blind = ignores_case(&repo.home);
        fs::rename(repo.home.join("Readme.md"), repo.home.join("README.md")).unwrap();
        fs::write(lane.path.join("Readme.md"), "read me now\n").unwrap();
        if committed {
            repo.commit(&lane.path, "edit");
        }
        match keep(&repo.home, "r", &base, &lane, ALL) {
            Ok(_) if blind => {
                assert_eq!(
                    fs::read(repo.home.join("README.md")).unwrap(),
                    b"read me now\n"
                );
                let status = sh_git(&repo.home, &["status", "--porcelain"]).unwrap();
                assert_eq!(status.is_empty(), committed, "{status}");
            }
            // Elsewhere home has a deleted file and an untracked one.
            Err(KeepFailed::Blocked(_)) if !blind => {}
            other => panic!("blind {blind}, committed {committed}: {other:?}"),
        }
    }
}

#[test]
fn a_file_in_a_folder_head_spells_two_ways_keeps() {
    let top = std::env::var_os("KENNEL_CASE_BLIND").map(PathBuf::from);
    let top = top.as_deref();
    for committed in [true, false] {
        let Some((repo, _, _)) = case_repo(top) else {
            return;
        };
        fs::create_dir_all(repo.home.join("docs")).unwrap();
        fs::write(repo.home.join("docs/b"), "bee\n").unwrap();
        let blob = sh_git(&repo.home, &["hash-object", "-w", "docs/b"]).unwrap();
        let info = format!("100644,{},docs/b", blob.trim());
        git_ok(&repo.home, &["update-index", "--add", "--cacheinfo", &info]);
        repo.commit(&repo.home, "docs/b");
        let tracked = sh_git(&repo.home, &["ls-files"]).unwrap();
        assert!(tracked.contains("Docs/a\n") && tracked.contains("docs/b\n"));
        assert_eq!(sh_git(&repo.home, &["status", "--porcelain"]).unwrap(), "");
        let base = head_commit(&repo.home).unwrap();
        let lane = repo.lane("docs");
        make(&repo.home, &base, &pairs(std::slice::from_ref(&lane))).unwrap();
        fs::write(lane.path.join("docs/b"), "bee two\n").unwrap();
        if committed {
            repo.commit(&lane.path, "edit b");
        }
        let kept = keep(&repo.home, "r", &base, &lane, ALL).unwrap();
        assert_eq!(kept.commits, usize::from(committed));
        assert_eq!(fs::read(repo.home.join("docs/b")).unwrap(), b"bee two\n");
    }
}

// A lane whose index git splits (core.splitIndex) keeps its uncommitted
// changes like any other, and its own index stays as it was: kennel's copy
// writes no shared index of its own into the lane's git folder, where
// git's clean-up of old ones could take the lane's.
#[test]
fn a_lane_with_a_split_index_keeps_its_changes() {
    let Some(repo) = Repo::new() else { return };
    let lanes = repo.make(&["a"]);
    let lane = &lanes[0];
    git_ok(&lane.path, &["config", "core.splitIndex", "true"]);
    // Every write makes a new shared index, as one that changes a fifth of
    // the files does.
    git_ok(&lane.path, &["config", "splitIndex.maxPercentChange", "0"]);
    git_ok(&lane.path, &["update-index", "--split-index"]);
    fs::write(lane.path.join("a.txt"), "one\n").unwrap();
    fs::write(lane.path.join("new.txt"), "new\n").unwrap();
    git_ok(&lane.path, &["add", "new.txt"]);
    let staged = sh_git(&lane.path, &["status", "--porcelain"]).unwrap();
    let git_dir = sh_git(&lane.path, &["rev-parse", "--absolute-git-dir"]).unwrap();
    let git_dir = PathBuf::from(git_dir.trim());
    let shared = names_in(&git_dir);
    assert!(
        shared.iter().any(|n| n.starts_with("sharedindex.")),
        "{shared:?}"
    );
    let kept = keep(&repo.home, "r", &repo.base, lane, ALL).unwrap();
    assert_eq!(names_in(&git_dir), shared);
    assert_eq!((kept.commits, kept.files), (0, 2));
    assert_eq!(fs::read(repo.home.join("a.txt")).unwrap(), b"one\n");
    assert_eq!(fs::read(repo.home.join("new.txt")).unwrap(), b"new\n");
    assert_eq!(
        sh_git(&lane.path, &["status", "--porcelain"]).unwrap(),
        staged
    );
}

// A rename that changes only the case, made without git mv and left
// uncommitted. On a disk that ignores case git can't see it, in the lane
// or in a patch, so the keep says so and changes nothing rather than drop
// it; elsewhere git sees a delete and a new file, and it keeps. A name the
// disk spells otherwise only because HEAD spells one folder two ways is
// no rename.
#[test]
fn a_case_rename_git_cant_see_is_said_not_dropped() {
    let top = std::env::var_os("KENNEL_CASE_BLIND").map(PathBuf::from);
    let top = top.as_deref();
    for (from, to) in [("Readme.md", "README.md"), ("Docs", "docs")] {
        let Some((repo, base, lane)) = case_repo(top) else {
            return;
        };
        let blind = ignores_case(&repo.home);
        fs::write(lane.path.join("b.txt"), "changed\n").unwrap();
        fs::rename(lane.path.join(from), lane.path.join(to)).unwrap();
        let before = picture(&repo.home);
        match keep(&repo.home, "r", &base, &lane, ALL) {
            Err(KeepFailed::CaseMoved(name)) if blind => {
                assert_eq!(name, to);
                assert_eq!(picture(&repo.home), before);
                let mark = Race::before_ref("r");
                assert!(sh_git(&repo.home, &["rev-parse", "--verify", "-q", &mark]).is_none());
            }
            Ok(_) if !blind => {
                let names = names_in(&repo.home);
                assert!(names.contains(&to.to_string()), "{names:?}");
                assert!(!names.contains(&from.to_string()), "{names:?}");
            }
            other => panic!("blind {blind}, {from}: {other:?}"),
        }
    }

    // HEAD's Docs/a and docs/b, one folder Docs on this disk, keep.
    let Some((repo, _, _)) = case_repo(top) else {
        return;
    };
    fs::create_dir_all(repo.home.join("docs")).unwrap();
    fs::write(repo.home.join("docs/b"), "bee\n").unwrap();
    let blob = sh_git(&repo.home, &["hash-object", "-w", "docs/b"]).unwrap();
    let info = format!("100644,{},docs/b", blob.trim());
    git_ok(&repo.home, &["update-index", "--add", "--cacheinfo", &info]);
    repo.commit(&repo.home, "docs/b");
    let base = head_commit(&repo.home).unwrap();
    let lane = repo.lane("docs");
    make(&repo.home, &base, &pairs(std::slice::from_ref(&lane))).unwrap();
    fs::write(lane.path.join("b.txt"), "changed\n").unwrap();
    keep(&repo.home, "r", &base, &lane, ALL).unwrap();
    assert_eq!(fs::read(repo.home.join("b.txt")).unwrap(), b"changed\n");
}

#[test]
fn a_case_only_rename_is_found_in_a_patch() {
    let patch = b"diff --git a/Readme.md b/Readme.md\n\
deleted file mode 100644\n\
index 1111111..0000000\n\
diff --git a/README.md b/README.md\n\
new file mode 100644\n\
index 0000000..1111111\n\
diff --git a/b.txt b/b.txt\n\
deleted file mode 100644\n\
diff --git a/c.txt b/c.txt\n\
new file mode 100644\n";
    assert_eq!(case_renamed(patch).as_deref(), Some("README.md"));
    let plain = b"diff --git a/b.txt b/b.txt\n\
deleted file mode 100644\n\
diff --git a/c.txt b/c.txt\n\
new file mode 100644\n";
    assert_eq!(case_renamed(plain), None);
}

// A lane's edit made in the same second git wrote its index, to the same
// size, is kept even when the keep comes a second later: git reads such a
// file again only while the index it reads is no older than it.
#[test]
fn an_edit_as_old_as_the_lanes_index_is_kept() {
    let Some(repo) = Repo::new() else { return };
    let lanes = repo.make(&["a"]);
    let lane = &lanes[0];
    fs::write(lane.path.join("a.txt"), "one\nTWO\nthree\n").unwrap();
    std::thread::sleep(std::time::Duration::from_millis(1100));
    let kept = keep(&repo.home, "r", &repo.base, lane, ALL).unwrap();
    assert_eq!(kept.files, 1);
    assert_eq!(
        fs::read_to_string(repo.home.join("a.txt")).unwrap(),
        "one\nTWO\nthree\n"
    );
}

#[test]
fn changes_that_dont_apply_take_back_the_commits_kept_before_them() {
    let Some(repo) = Repo::new() else { return };
    let lanes = repo.make(&["a"]);
    let lane = &lanes[0];
    fs::write(lane.path.join("new.txt"), "picked\n").unwrap();
    repo.commit(&lane.path, "picked");
    fs::write(lane.path.join("a.txt"), "one\nTWO\nthree\n").unwrap();
    // Home changed the same line since the base, so the lane's uncommitted
    // edit doesn't apply after its commit does.
    fs::write(repo.home.join("a.txt"), "one\nzwei\nthree\n").unwrap();
    repo.commit(&repo.home, "home's");
    let before = picture(&repo.home);
    match keep(&repo.home, "r", &repo.base, lane, ALL).unwrap_err() {
        KeepFailed::Refused(said) => assert!(said.contains("a.txt"), "{said}"),
        other => panic!("{other:?}"),
    }
    assert_eq!(picture(&repo.home), before);
}

#[test]
fn a_home_with_changes_or_a_merge_halfway_is_refused_before_anything_is_written() {
    let Some(repo) = Repo::new() else { return };
    let lanes = repo.make(&["a"]);
    fs::write(lanes[0].path.join("a.txt"), "lane\n").unwrap();
    repo.commit(&lanes[0].path, "lane");
    fs::write(repo.home.join("b.txt"), "unsaved work\n").unwrap();
    let before = picture(&repo.home);
    let failed = keep(&repo.home, "r", &repo.base, &lanes[0], ALL).unwrap_err();
    assert_eq!(failed, KeepFailed::Blocked(Blocked::Changes));
    assert_eq!(picture(&repo.home), before);
    // Not even kennel's own ref was written.
    let mark = Race::before_ref("r");
    assert!(sh_git(&repo.home, &["rev-parse", "--verify", "-q", &mark]).is_none());

    git_ok(&repo.home, &["checkout", "-q", "--", "b.txt"]);
    let git_dir = Checkout::find(&repo.home).unwrap().git_dir;
    fs::write(git_dir.join("MERGE_HEAD"), &repo.base).unwrap();
    let failed = keep(&repo.home, "r", &repo.base, &lanes[0], ALL).unwrap_err();
    assert_eq!(failed, KeepFailed::Blocked(Blocked::Halfway("a merge")));
    fs::remove_file(git_dir.join("MERGE_HEAD")).unwrap();
    // Untracked files of yours don't stop it, and stay.
    fs::write(repo.home.join("scratch.txt"), "mine").unwrap();
    keep(&repo.home, "r", &repo.base, &lanes[0], ALL).unwrap();
    assert_eq!(
        fs::read_to_string(repo.home.join("scratch.txt")).unwrap(),
        "mine"
    );
}

#[test]
fn a_home_on_another_branch_now_keeps_onto_that_branch() {
    let Some(repo) = Repo::new() else { return };
    let lanes = repo.make(&["a"]);
    fs::write(lanes[0].path.join("c.txt"), "lane\n").unwrap();
    repo.commit(&lanes[0].path, "lane");
    git_ok(&repo.home, &["checkout", "-q", "-b", "other"]);
    keep(&repo.home, "r", &repo.base, &lanes[0], ALL).unwrap();
    assert_eq!(
        git::head(&repo.home),
        Some(git::Head::Branch("other".into()))
    );
    assert!(repo.home.join("c.txt").is_file());
    let main = sh_git(&repo.home, &["rev-parse", "main"]).unwrap();
    assert_eq!(main.trim(), repo.base);
}

fn log(dir: &Path) -> Vec<String> {
    sh_git(dir, &["log", "--format=%s"])
        .unwrap()
        .lines()
        .map(str::to_string)
        .collect()
}

// A lane that rebased onto home after home moved has home's commit in
// its range; the keep brings only the lane's own, never an empty copy.
#[test]
fn a_lane_that_rebased_onto_home_keeps_only_its_own_commits() {
    let Some(repo) = Repo::new() else { return };
    let lanes = repo.make(&["a"]);
    let lane = &lanes[0];
    fs::write(repo.home.join("b.txt"), "home moved\n").unwrap();
    repo.commit(&repo.home, "home moved");
    fs::write(lane.path.join("c.txt"), "lane\n").unwrap();
    repo.commit(&lane.path, "lane's");
    git_ok(&lane.path, &["rebase", "-q", "main"]);
    let tip = head_commit(&lane.path).unwrap();
    assert_eq!(picks(&repo.home, &repo.base, &tip).unwrap().len(), 1);
    let kept = keep(&repo.home, "r", &repo.base, lane, ALL).unwrap();
    assert_eq!(kept.commits, 1);
    assert_eq!(log(&repo.home), ["lane's", "home moved", "start"]);
    // The lane's tip and home hold the same files now.
    assert!(sh_git(&repo.home, &["diff", "--quiet", "HEAD", &tip]).is_some());
}

// One that merged home in: its own commits come over, the merge doesn't,
// and the result is the lane's tip. The same change home made another way
// isn't copied either.
#[test]
fn a_lane_that_merged_home_keeps_its_own_commits_and_no_copies() {
    let Some(repo) = Repo::new() else { return };
    let lanes = repo.make(&["a", "b"]);
    fs::write(repo.home.join("b.txt"), "home moved\n").unwrap();
    repo.commit(&repo.home, "home moved");
    let lane = &lanes[0];
    fs::write(lane.path.join("c.txt"), "lane\n").unwrap();
    repo.commit(&lane.path, "lane's");
    git_ok(&lane.path, &["merge", "-q", "--no-edit", "main"]);
    let tip = head_commit(&lane.path).unwrap();
    let kept = keep(&repo.home, "r", &repo.base, lane, ALL).unwrap();
    assert_eq!(kept.commits, 1);
    assert_eq!(log(&repo.home), ["lane's", "home moved", "start"]);
    assert!(sh_git(&repo.home, &["diff", "--quiet", "HEAD", &tip]).is_some());

    // A lane that cherry-picked home's commit has it under another id.
    let Some(repo) = Repo::new() else { return };
    let lanes = repo.make(&["a"]);
    fs::write(repo.home.join("b.txt"), "home moved\n").unwrap();
    repo.commit(&repo.home, "home moved");
    let moved = head_commit(&repo.home).unwrap();
    let lane = &lanes[0];
    git_ok(&lane.path, &["cherry-pick", &moved]);
    fs::write(lane.path.join("c.txt"), "lane\n").unwrap();
    repo.commit(&lane.path, "lane's");
    let kept = keep(&repo.home, "r", &repo.base, lane, ALL).unwrap();
    assert_eq!(kept.commits, 1);
    assert_eq!(log(&repo.home), ["lane's", "home moved", "start"]);
}

// A merge whose result picking can't rebuild: home moved past what the
// lane merged, or the merge changed lines itself. Nothing is kept.
#[test]
fn a_lane_whose_merge_cant_be_picked_keeps_nothing() {
    let Some(repo) = Repo::new() else { return };
    let lanes = repo.make(&["a"]);
    fs::write(repo.home.join("b.txt"), "home moved\n").unwrap();
    repo.commit(&repo.home, "home moved");
    let lane = &lanes[0];
    fs::write(lane.path.join("c.txt"), "lane\n").unwrap();
    repo.commit(&lane.path, "lane's");
    git_ok(
        &lane.path,
        &["merge", "-q", "--no-edit", "--no-commit", "main"],
    );
    // An edit made in the merge itself.
    fs::write(lane.path.join("a.txt"), "made in the merge\n").unwrap();
    git_ok(&lane.path, &["add", "-A"]);
    git_ok(&lane.path, &["commit", "-q", "--no-edit"]);
    let before = picture(&repo.home);
    let failed = keep(&repo.home, "r", &repo.base, lane, ALL).unwrap_err();
    assert_eq!(failed, KeepFailed::Merged);
    assert_eq!(picture(&repo.home), before);

    // Home moved on again since the lane merged it.
    fs::write(repo.home.join("d.txt"), "again\n").unwrap();
    repo.commit(&repo.home, "home again");
    let before = picture(&repo.home);
    let failed = keep(&repo.home, "r", &repo.base, lane, ALL).unwrap_err();
    assert_eq!(failed, KeepFailed::Merged);
    assert_eq!(picture(&repo.home), before);
    // Nothing marked, so a keep after works.
    let mark = Race::before_ref("r");
    assert!(sh_git(&repo.home, &["rev-parse", "--verify", "-q", &mark]).is_none());
}

// A race keeps once: a second keep is refused before anything is written,
// so the mark the first one left still says where home was.
#[test]
fn a_second_keep_is_refused_and_the_first_mark_stays() {
    let Some(repo) = Repo::new() else { return };
    let lanes = repo.make(&["a", "b"]);
    for (lane, file) in lanes.iter().zip(["c.txt", "d.txt"]) {
        fs::write(lane.path.join(file), "lane\n").unwrap();
        repo.commit(&lane.path, file);
    }
    let commits = Keep {
        commits: true,
        changes: false,
    };
    let kept = keep(&repo.home, "r", &repo.base, &lanes[0], commits).unwrap();
    let after_first = picture(&repo.home);
    let failed = keep(&repo.home, "r", &repo.base, &lanes[1], commits).unwrap_err();
    assert_eq!(failed, KeepFailed::AlreadyKept);
    assert_eq!(picture(&repo.home), after_first);
    let mark = sh_git(&repo.home, &["rev-parse", &kept.before]).unwrap();
    assert_eq!(mark.trim(), repo.base);
}

// A keep that failed leaves no mark, so the race can still keep a lane.
#[test]
fn a_failed_keep_leaves_no_mark_behind() {
    let Some(repo) = Repo::new() else { return };
    let lanes = repo.make(&["a", "b"]);
    fs::write(lanes[0].path.join("a.txt"), "lane\n").unwrap();
    repo.commit(&lanes[0].path, "lane's take");
    fs::write(repo.home.join("a.txt"), "home\n").unwrap();
    repo.commit(&repo.home, "home's take");
    let failed = keep(&repo.home, "r", &repo.base, &lanes[0], ALL).unwrap_err();
    assert!(matches!(failed, KeepFailed::Conflict(_)), "{failed:?}");
    let mark = Race::before_ref("r");
    assert!(sh_git(&repo.home, &["rev-parse", "--verify", "-q", &mark]).is_none());
    fs::write(lanes[1].path.join("c.txt"), "c\n").unwrap();
    repo.commit(&lanes[1].path, "c");
    keep(&repo.home, "r", &repo.base, &lanes[1], ALL).unwrap();
}

// The toast's way back is said only where it works, and there it does:
// after commits alone `reset --keep` puts home back. With changes applied
// it would leave them, or refuse.
#[test]
fn the_way_back_is_said_only_after_a_keep_of_commits_alone() {
    let Some(repo) = Repo::new() else { return };
    let lanes = repo.make(&["a"]);
    let lane = &lanes[0];
    fs::write(lane.path.join("c.txt"), "c\n").unwrap();
    repo.commit(&lane.path, "c");
    fs::write(lane.path.join("a.txt"), "a changed\n").unwrap();
    fs::write(lane.path.join("n.txt"), "new\n").unwrap();
    let before = picture(&repo.home);
    let commits = Keep {
        commits: true,
        changes: false,
    };
    let at = |name: &str| {
        let at = repo.root.join(name);
        let text = at.to_string_lossy().into_owned();
        git_ok(
            &repo.home,
            &["worktree", "add", "-q", "--detach", &text, &repo.base],
        );
        at
    };
    let kept = keep(&repo.home, "r", &repo.base, lane, commits).unwrap();
    let undo = kept.undo().unwrap();
    assert_eq!(undo, "git reset --keep refs/kennel/race/r/before");
    let args: Vec<&str> = undo.split(' ').skip(1).collect();
    git_ok(&repo.home, &args);
    assert_eq!(picture(&repo.home), before);

    let changes = Keep {
        commits: false,
        changes: true,
    };
    let only = at("changes");
    assert_eq!(
        keep(&only, "s", &repo.base, lane, changes).unwrap().undo(),
        None
    );
    let both = at("both");
    let kept = keep(&both, "t", &repo.base, lane, ALL).unwrap();
    assert_eq!((kept.commits, kept.files), (1, 2));
    assert_eq!(kept.undo(), None);
}

// When git won't take kennel's commits back after a keep failed, the
// failure says so, never that nothing changed.
#[test]
fn a_put_back_git_refuses_is_said() {
    let Some(repo) = Repo::new() else { return };
    let before = repo.base.clone();
    fs::write(repo.home.join("a.txt"), "picked\n").unwrap();
    repo.commit(&repo.home, "picked");
    // A change to the same file since, which reset --keep won't overwrite.
    fs::write(repo.home.join("a.txt"), "yours\n").unwrap();
    let why = KeepFailed::Refused("x".into());
    match put_back(&repo.home, &before, why.clone()) {
        KeepFailed::NotPutBack { why: was, said } => {
            assert_eq!(*was, why);
            assert!(!said.is_empty());
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(
        fs::read_to_string(repo.home.join("a.txt")).unwrap(),
        "yours\n"
    );
    git_ok(&repo.home, &["checkout", "-q", "--", "a.txt"]);
    assert_eq!(put_back(&repo.home, &before, why.clone()), why);
    assert_eq!(head_commit(&repo.home).unwrap(), before);
}

#[test]
fn tidying_never_removes_work_and_deletes_only_empty_branches() {
    let Some(repo) = Repo::new() else { return };
    let lanes = repo.make(&["empty", "committed", "loose", "untracked"]);
    fs::write(lanes[1].path.join("c.txt"), "c\n").unwrap();
    repo.commit(&lanes[1].path, "c");
    fs::write(lanes[2].path.join("a.txt"), "changed\n").unwrap();
    fs::write(lanes[3].path.join("u.txt"), "u\n").unwrap();

    let checks: Vec<Tidy> = lanes.iter().map(|l| tidy_check(l, &repo.base)).collect();
    assert!(checks[0].removable() && checks[0].commits == 0);
    assert!(checks[1].removable() && checks[1].commits == 1);
    assert!(!checks[2].removable() && checks[2].uncommitted == 1);
    assert!(!checks[3].removable() && checks[3].uncommitted == 1);

    let removed = remove(&repo.home, &lanes[0], &repo.base).unwrap();
    assert!(removed.branch_deleted);
    assert!(!lanes[0].path.exists() && !has_branch(&repo.home, &lanes[0].branch));
    let removed = remove(&repo.home, &lanes[1], &repo.base).unwrap();
    assert!(!removed.branch_deleted);
    assert!(has_branch(&repo.home, &lanes[1].branch));
    // Even asked, git refuses the ones with work in them, and nothing goes.
    for lane in &lanes[2..] {
        let before = picture(&lane.path);
        assert!(remove(&repo.home, lane, &repo.base).is_err());
        assert_eq!(picture(&lane.path), before);
        assert!(has_branch(&repo.home, &lane.branch));
    }
    assert!(tidy_check(&lanes[0], &repo.base).gone);
}

#[test]
fn lane_states_follow_their_tabs() {
    let failed = |why: &str| State::Failed(why.into());
    let cases = [
        (None, true, true, Seen::Working, State::Running),
        (None, true, true, Seen::Starting, State::Starting),
        (None, true, false, Seen::NoTab, State::Starting),
        (
            None,
            true,
            true,
            Seen::Quiet { finished: true },
            State::Done,
        ),
        (
            None,
            true,
            true,
            Seen::Quiet { finished: false },
            State::Running,
        ),
        (
            None,
            true,
            true,
            Seen::Exited { finished: true },
            State::Done,
        ),
        (
            None,
            true,
            true,
            Seen::Exited { finished: false },
            failed("It exited before it finished a turn"),
        ),
        (
            None,
            true,
            true,
            Seen::Failed("no claude".into()),
            failed("no claude"),
        ),
        (None, true, true, Seen::NoTab, State::Closed),
        (None, false, true, Seen::Working, State::Gone),
        (Some(0), true, true, Seen::Working, State::Kept),
        (
            Some(1),
            true,
            true,
            Seen::Quiet { finished: true },
            State::SetAside,
        ),
    ];
    for (kept, there, made, seen, want) in cases {
        assert_eq!(state(0, kept, there, made, &seen), want, "{seen:?}");
    }
    let s = [State::Done, State::Running, failed("x")];
    assert_eq!(tally(&s), "2 of 3 done");
    assert_eq!(tally(&[State::Done, failed("x")]), "all 2 done");
}

#[test]
fn a_lane_is_found_by_where_its_tab_runs() {
    let mut race = Race::new("t", Path::new("/h"), "b", None, 0);
    race.lanes.push(Lane {
        branch: "race/t-claude".into(),
        path: "/h.worktrees/race-t-claude".into(),
        agent: Provider::Claude,
        env: None,
        space: None,
        folder: None,
    });
    assert_eq!(
        race.lane_at(Path::new("/h.worktrees/race-t-claude")),
        Some(0)
    );
    assert_eq!(
        race.lane_at(Path::new("/h.worktrees/race-t-claude/src")),
        Some(0)
    );
    assert_eq!(
        race.lane_at(Path::new("/h.worktrees/race-t-claude-2")),
        None
    );
    assert_eq!(race.lane_at(Path::new("/h")), None);
    assert_eq!(Race::before_ref("c4/1 x"), "refs/kennel/race/c4-1-x/before");
}

// A small random source, so the property test needs no crate and every
// failure prints the seed that made it.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

const NAMES: [&str; 5] = ["a.txt", "b.txt", "src/main.rs", "src/new.rs", "img.bin"];

// One thing an agent does in its worktree.
fn act(rng: &mut Rng, dir: &Path, repo: &Repo) {
    let name = NAMES[rng.below(NAMES.len())];
    let path = dir.join(name);
    match rng.below(5) {
        0 if path.exists() => fs::remove_file(&path).unwrap(),
        1 => fs::write(&path, [0u8, rng.below(255) as u8, 7, 0]).unwrap(),
        2 => repo.commit(dir, &format!("step {}", rng.next() % 1000)),
        _ => {
            let mut text = fs::read_to_string(&path).unwrap_or_default();
            text.push_str(&format!("line {}\n", rng.below(100)));
            fs::write(&path, text).unwrap();
        }
    }
}

// Random lanes (edits, commits, untracked and binary files, deletes) and a
// random keep: home after is home before plus exactly the kept lane's
// changes, or home before when the keep fails. KENNEL_RACE_CASES runs more.
#[test]
fn a_keep_brings_exactly_the_kept_lanes_changes_or_nothing() {
    if Repo::new().is_none() {
        return;
    }
    let cases: u64 = std::env::var("KENNEL_RACE_CASES")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(24);
    let (mut kept_any, mut failed_any) = (false, false);
    for seed in 1..=cases {
        let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let repo = Repo::new().unwrap();
        let lanes = repo.make(&["x", "y", "z"]);
        for lane in &lanes {
            for _ in 0..rng.below(7) {
                act(&mut rng, &lane.path, &repo);
            }
        }
        // Sometimes home moves on meanwhile, or holds untracked work.
        if rng.below(3) == 0 {
            act(&mut rng, &repo.home, &repo);
            repo.commit(&repo.home, "home moved");
        }
        if rng.below(3) == 0 {
            fs::write(repo.home.join("mine.txt"), "mine").unwrap();
        }
        let lane = &lanes[rng.below(lanes.len())];
        let what = match rng.below(3) {
            0 => Keep {
                commits: true,
                changes: false,
            },
            1 => Keep {
                commits: false,
                changes: true,
            },
            _ => ALL,
        };
        let home_before = picture(&repo.home);
        let lane_before = picture(&lane.path);
        let at_base = home_before.head == repo.base;
        let base_files = files_at(&repo.home, &repo.base);
        let head_files = files_at(&lane.path, "HEAD");
        let result = keep(&repo.home, "p", &repo.base, lane, what);
        let after = picture(&repo.home);
        // The lane is only ever read.
        assert_eq!(picture(&lane.path), lane_before, "seed {seed}");
        let Ok(kept) = result else {
            failed_any = true;
            assert_eq!(after, home_before, "seed {seed}: {result:?}");
            continue;
        };
        kept_any = true;
        let mut want = home_before.files.clone();
        let mut touched: Vec<String> = Vec::new();
        if what.commits {
            touched.extend(apply_delta(&mut want, &base_files, &head_files));
        }
        if what.changes {
            touched.extend(apply_delta(&mut want, &head_files, &lane_before.files));
        }
        // From home's own base every file comes over exactly as the lane
        // has it. Once home moved on, git merges a hunk into lines home
        // changed, so there the files neither side touched are checked.
        if at_base {
            assert_eq!(after.files, want, "seed {seed}, {what:?}");
        } else {
            for (path, bytes) in &home_before.files {
                if !touched.contains(path) {
                    assert_eq!(after.files.get(path), Some(bytes), "seed {seed}: {path}");
                }
            }
        }
        if kept.commits == 0 {
            assert_eq!(after.head, home_before.head, "seed {seed}");
        }
    }
    assert!(kept_any, "no case kept anything");
    let _ = failed_any;
}

// The tracked files at `commit`, as bytes, read with git.
fn files_at(dir: &Path, commit: &str) -> BTreeMap<String, Vec<u8>> {
    let list = sh_git(dir, &["ls-tree", "-r", "--name-only", "-z", commit]).unwrap();
    list.split('\0')
        .filter(|p| !p.is_empty())
        .map(|p| {
            let out = Command::new("git")
                .arg("-C")
                .arg(dir)
                .args(["show", &format!("{commit}:{p}")])
                .output()
                .unwrap();
            (p.to_string(), out.stdout)
        })
        .collect()
}

// `into` with every file that differs between `from` and `to` as `to` has
// it, gone where `to` has none. Returns the files that differ.
fn apply_delta(
    into: &mut BTreeMap<String, Vec<u8>>,
    from: &BTreeMap<String, Vec<u8>>,
    to: &BTreeMap<String, Vec<u8>>,
) -> Vec<String> {
    let mut touched = Vec::new();
    for (path, bytes) in to {
        if from.get(path) != Some(bytes) {
            into.insert(path.clone(), bytes.clone());
            touched.push(path.clone());
        }
    }
    for path in from.keys() {
        if !to.contains_key(path) {
            into.remove(path);
            touched.push(path.clone());
        }
    }
    touched
}
