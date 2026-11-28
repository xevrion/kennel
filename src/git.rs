//! Just enough git for tabs in worktrees: which branch a folder is on, read
//! from the files git keeps so no git process runs for it, and making or
//! removing a worktree, which runs the real git so its checks and hooks apply.

use std::fs;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};

use crate::platform;

// What a checkout has out: a branch, or a commit with no branch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Head {
    Branch(String),
    // The first 7 characters of the commit, like git's own short form.
    Detached(String),
}

impl Head {
    pub fn label(&self) -> &str {
        match self {
            Head::Branch(name) | Head::Detached(name) => name,
        }
    }
}

// The git checkout a folder is in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Checkout {
    // The checkout's top folder, the one holding `.git`.
    pub top: PathBuf,
    // Where its HEAD lives: `top/.git` for a plain clone, or what a linked
    // worktree's `.git` file points to.
    pub git_dir: PathBuf,
}

impl Checkout {
    // The nearest checkout at or above `dir`. Only stats and small reads,
    // but still disk, so the desktop app calls it off the UI thread or once
    // per typed path.
    pub fn find(dir: &Path) -> Option<Checkout> {
        // A relative path, or the empty one, would be read against kennel's
        // own working folder and find whatever repo kennel was started in.
        if !dir.is_absolute() {
            return None;
        }
        for top in dir.ancestors() {
            let dot = top.join(".git");
            let Ok(meta) = fs::metadata(&dot) else {
                continue;
            };
            let git_dir = if meta.is_dir() {
                dot
            } else {
                pointed_to(&dot)?
            };
            return Some(Checkout {
                top: top.to_path_buf(),
                git_dir,
            });
        }
        None
    }

    pub fn head(&self) -> Option<Head> {
        parse_head(&fs::read_to_string(self.git_dir.join("HEAD")).ok()?)
    }

    // Whether this is a worktree made with `git worktree add`, not the clone
    // itself. Only those can be removed with `git worktree remove`.
    pub fn is_linked(&self) -> bool {
        self.git_dir.join("commondir").is_file()
    }

    // The clone a linked worktree belongs to, or this checkout itself. New
    // worktrees go next to the clone, so a worktree made from a worktree
    // lands beside its siblings and not inside another worktree's folder.
    pub fn main(&self) -> PathBuf {
        if !self.is_linked() {
            return self.top.clone();
        }
        let common = self.common_dir();
        match common.file_name() {
            Some(name) if name == ".git" => common.parent().map(Path::to_path_buf),
            // A bare repository has no checkout of its own to sit beside.
            _ => None,
        }
        .unwrap_or_else(|| self.top.clone())
    }

    // Why a worktree can't be made of a folder, as the new tab dialog, a
    // race and a set say it.
    pub const NOT_A_REPO: &str =
        "That folder isn't in a Git repository, so it can't have a worktree";
    pub const IN_SUBMODULE: &str =
        "A worktree can't go inside a submodule. Pick the repository that holds it";

    // Whether this is a submodule, or a worktree of one: its git folder sits
    // inside the parent repository's `.git/modules`. A worktree beside it
    // would land inside the parent's checkout and show up in its `git
    // status`, so kennel makes none there.
    pub fn is_submodule(&self) -> bool {
        let common = self.common_dir();
        common
            .parent()
            .is_some_and(|up| up.ancestors().any(|dir| dir.ends_with(".git")))
    }

    // The top folders of every worktree of this clone that is still there,
    // read from the `gitdir` file git keeps for each under
    // `.git/worktrees`, which names the worktree's own `.git` file. The
    // clone itself is not among them.
    pub fn worktrees(&self) -> Vec<PathBuf> {
        let Ok(list) = fs::read_dir(self.common_dir().join("worktrees")) else {
            return Vec::new();
        };
        let mut out: Vec<PathBuf> = list
            .flatten()
            .filter_map(|entry| fs::read_to_string(entry.path().join("gitdir")).ok())
            .filter_map(|text| {
                let dot_git = normalize(Path::new(text.trim()));
                let top = dot_git.parent()?.to_path_buf();
                (dot_git.is_absolute() && dot_git.is_file()).then_some(top)
            })
            .collect();
        out.sort();
        out
    }

    // The git folder shared by a clone and all its worktrees.
    pub fn common_dir(&self) -> PathBuf {
        match fs::read_to_string(self.git_dir.join("commondir")) {
            Ok(common) => normalize(&self.git_dir.join(common.trim())),
            Err(_) => self.git_dir.clone(),
        }
    }
}

// The branch `dir` is on, None outside a checkout.
pub fn head(dir: &Path) -> Option<Head> {
    Checkout::find(dir)?.head()
}

// A `.git` file says "gitdir: <path>", relative to the file's folder or
// absolute. Linked worktrees and submodules both have one.
fn pointed_to(file: &Path) -> Option<PathBuf> {
    let text = fs::read_to_string(file).ok()?;
    let target = text.lines().next()?.strip_prefix("gitdir:")?.trim();
    if target.is_empty() {
        return None;
    }
    let base = file.parent()?;
    Some(normalize(&base.join(target)))
}

// Drops `.` and folds `..` without touching the disk, so a path git wrote
// relative reads the same as an absolute one.
fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out
}

fn parse_head(text: &str) -> Option<Head> {
    let text = text.trim();
    if let Some(name) = text.strip_prefix("ref:") {
        let name = name.trim();
        let name = name.strip_prefix("refs/heads/").unwrap_or(name);
        return (!name.is_empty()).then(|| Head::Branch(name.to_string()));
    }
    let hex = text.len() >= 7 && text.chars().all(|c| c.is_ascii_hexdigit());
    hex.then(|| Head::Detached(text[..7].to_string()))
}

// Where a new worktree for `branch` goes: a folder beside the clone named
// after it, `~/Coding/api.worktrees/fix-login` for `~/Coding/api`. Outside
// the clone, so nothing in it shows up in the clone's own `git status`, and
// in plain sight next to it, so it is easy to find and to delete by hand. A
// branch with slashes becomes one folder: `fix/login` is `fix-login`. On
// Windows, characters git allows in a branch and Windows refuses in a
// folder (`<`, `|`, a name like `con`) are changed too.
pub fn worktree_path(main: &Path, branch: &str) -> PathBuf {
    let name = main
        .file_name()
        .map_or_else(|| "repo".into(), |n| n.to_string_lossy().into_owned());
    let beside = main.parent().unwrap_or(main);
    beside
        .join(format!("{name}.worktrees"))
        .join(platform::file_name(&branch.replace('/', "-")))
}

// git's own rules for a branch name (git help check-ref-format), checked
// before anything runs: a name like `../x` must never make a path.
pub fn check_branch(name: &str) -> Result<(), &'static str> {
    if name.is_empty() {
        return Err("Name the branch");
    }
    let bad_char = name
        .chars()
        .any(|c| c.is_whitespace() || c.is_control() || "~^:?*[\\".contains(c));
    let bad_part = name
        .split('/')
        .any(|part| part.is_empty() || part.starts_with('.') || part.ends_with(".lock"));
    if bad_char
        || bad_part
        || name.starts_with('-')
        || name.ends_with('.')
        || name.contains("..")
        || name.contains("@{")
        || name == "@"
    {
        return Err("That isn't a branch name Git accepts");
    }
    Ok(())
}

// A short name to start from, "kennel-" and four letters or digits that
// change with `seed`.
pub fn suggest_branch(seed: u64) -> String {
    const DIGITS: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let mut n = seed;
    let tail: String = (0..4)
        .map(|_| {
            let c = DIGITS[(n % 36) as usize] as char;
            n /= 36;
            c
        })
        .collect();
    format!("kennel-{tail}")
}

// `git worktree add -b BRANCH PATH BASE`, run in `from`: the new branch
// starts at `base`, "HEAD" for whatever `from` has out, or one commit for
// every lane of a race (race.rs), so a HEAD that moves meanwhile doesn't
// matter. Slow on a big repo, so never on the UI thread. The error is
// git's own message.
pub fn add_worktree(from: &Path, branch: &str, path: &Path, base: &str) -> Result<(), String> {
    check_branch(branch).map_err(str::to_string)?;
    // A base is a commit, never an option git would read.
    if base.is_empty() || base.starts_with('-') {
        return Err("That isn't a commit".into());
    }
    let mut git = git(from);
    git.args(["worktree", "add", "-b", branch])
        .arg(path)
        .arg(base);
    run(git)
}

// `git worktree remove PATH`, without --force: git refuses a worktree with
// changes or untracked files, and says so. Ignored files (`.env`, build
// output) don't stop it and go with the folder, which the confirm says.
pub fn remove_worktree(main: &Path, path: &Path) -> Result<(), String> {
    let mut git = git(main);
    git.args(["worktree", "remove"]).arg(path);
    run(git)
}

// Also how commits.rs runs git, with its output piped.
pub(crate) fn git(dir: &Path) -> Command {
    let mut git = Command::new("git");
    git.arg("-C").arg(dir);
    // Set when kennel itself was started from a git hook or alias; they
    // would point every command at that repository instead of `dir`.
    for var in [
        "GIT_DIR",
        "GIT_WORK_TREE",
        "GIT_INDEX_FILE",
        "GIT_COMMON_DIR",
    ] {
        git.env_remove(var);
    }
    git.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    platform::hide_console(&mut git);
    git
}

// Whether the repository `dir` is in still has `sha` as a commit (undo's
// refs, snapshots/refs.rs).
pub fn has_commit(dir: &Path, sha: &str) -> bool {
    let mut git = git(dir);
    git.args(["cat-file", "-e"])
        .arg(format!("{sha}^{{commit}}"));
    run(git).is_ok()
}

// How many commits `to` lacks that `from` has: what moving a branch from
// `from` to `to` left behind. None when git can't say.
pub fn commits_between(dir: &Path, to: &str, from: &str) -> Option<usize> {
    let mut git = git(dir);
    git.args(["rev-list", "--count"])
        .arg(format!("{to}..{from}"))
        .stdout(Stdio::piped());
    let out = git.output().ok()?;
    if !out.status.success() {
        return None;
    }
    String::from_utf8_lossy(&out.stdout).trim().parse().ok()
}

// `git branch NAME SHA`: a new branch, never one moved. git refuses a name
// that is taken.
pub fn create_branch(dir: &Path, name: &str, sha: &str) -> Result<(), String> {
    check_branch(name).map_err(str::to_string)?;
    let mut git = git(dir);
    git.args(["branch", "--no-track", name, sha]);
    run(git)
}

// `git stash store -m MESSAGE SHA`: the stash entry back on top of the
// stash. It leaves the files and the other entries as they are.
pub fn store_stash(dir: &Path, sha: &str, message: &str) -> Result<(), String> {
    let mut git = git(dir);
    git.args(["stash", "store", "-m", message, sha]);
    run(git)
}

pub(crate) fn run(mut git: Command) -> Result<(), String> {
    let out = git.output().map_err(|e| not_started(&e))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(message(&String::from_utf8_lossy(&out.stderr)))
    }
}

pub const NOT_INSTALLED: &str = "Git isn't installed. Install it, then try again";
pub const NEEDS_TOOLS: &str =
    "Git needs Apple's command line tools. Finish the install macOS opened, then try again";

// Why git didn't start, in words that say what to do.
pub(crate) fn not_started(e: &std::io::Error) -> String {
    match e.kind() {
        std::io::ErrorKind::NotFound => NOT_INSTALLED.into(),
        _ => format!("Couldn't start Git: {e}"),
    }
}

// What git printed when it is the stand-in for one that isn't installed
// (platform::git_missing), as what to do about it.
pub(crate) fn missing(stderr: &str) -> Option<&'static str> {
    platform::git_missing(stderr).then_some(NEEDS_TOOLS)
}

// The line that says what went wrong, without git's "fatal: " in front.
pub(crate) fn message(stderr: &str) -> String {
    if let Some(missing) = missing(stderr) {
        return missing.into();
    }
    let lines: Vec<&str> = stderr
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    let line = lines
        .iter()
        .rev()
        .find(|l| l.starts_with("fatal:") || l.starts_with("error:"))
        .or(lines.last())
        .copied()
        .unwrap_or("git failed");
    line.trim_start_matches("fatal:")
        .trim_start_matches("error:")
        .trim()
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn git_missing_says_what_to_do() {
        let gone = Command::new("kennel-test-no-such-git");
        assert_eq!(run(gone), Err(NOT_INSTALLED.to_string()));
        let stand_in = "xcrun: error: invalid active developer path \
                        (/Library/Developer/CommandLineTools), missing xcrun";
        assert_eq!(message(stand_in), NEEDS_TOOLS);
        assert_eq!(
            message("fatal: not a git repository"),
            "not a git repository"
        );
    }

    #[test]
    fn head_says_branch_or_short_commit() {
        assert_eq!(
            parse_head("ref: refs/heads/main\n"),
            Some(Head::Branch("main".into()))
        );
        assert_eq!(
            parse_head("ref: refs/heads/fix/login"),
            Some(Head::Branch("fix/login".into()))
        );
        assert_eq!(
            parse_head("3f9a2c41d0e5b6a7c8d9e0f1a2b3c4d5e6f7a8b9\n"),
            Some(Head::Detached("3f9a2c4".into()))
        );
        assert_eq!(parse_head(""), None);
        assert_eq!(parse_head("ref: "), None);
        assert_eq!(parse_head("not a head"), None);
    }

    #[test]
    fn a_clone_reads_its_own_head_from_any_folder_inside() {
        let tmp = tempfile::tempdir().unwrap();
        let repo = tmp.path().join("api");
        fs::create_dir_all(repo.join(".git")).unwrap();
        fs::create_dir_all(repo.join("src/deep")).unwrap();
        fs::write(repo.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
        assert_eq!(
            head(&repo.join("src/deep")),
            Some(Head::Branch("main".into()))
        );
        let checkout = Checkout::find(&repo.join("src")).unwrap();
        assert_eq!(checkout.top, repo);
        assert!(!checkout.is_linked());
        assert!(!checkout.is_submodule());
        assert_eq!(checkout.main(), repo);
        assert_eq!(head(tmp.path()), None);
    }

    #[test]
    fn a_worktree_follows_its_git_file_to_its_head_and_its_clone() {
        let tmp = tempfile::tempdir().unwrap();
        let repo = tmp.path().join("api");
        let admin = repo.join(".git/worktrees/fix");
        fs::create_dir_all(&admin).unwrap();
        fs::write(admin.join("HEAD"), "ref: refs/heads/fix\n").unwrap();
        fs::write(admin.join("commondir"), "../..\n").unwrap();
        let tree = tmp.path().join("api.worktrees/fix");
        fs::create_dir_all(&tree).unwrap();
        // git writes an absolute path here; relative ones work too.
        fs::write(tree.join(".git"), "gitdir: ../../api/.git/worktrees/fix\n").unwrap();
        let checkout = Checkout::find(&tree).unwrap();
        assert_eq!(checkout.git_dir, admin);
        assert_eq!(checkout.head(), Some(Head::Branch("fix".into())));
        assert!(checkout.is_linked());
        assert!(!checkout.is_submodule());
        assert_eq!(checkout.main(), repo);

        fs::write(
            admin.join("HEAD"),
            "0123456789abcdef0123456789abcdef01234567",
        )
        .unwrap();
        assert_eq!(head(&tree), Some(Head::Detached("0123456".into())));
    }

    #[test]
    fn a_submodule_and_its_worktrees_are_known() {
        let tmp = tempfile::tempdir().unwrap();
        let repo = tmp.path().join("app");
        let module = repo.join(".git/modules/lib");
        let admin = module.join("worktrees/fix");
        fs::create_dir_all(&admin).unwrap();
        fs::write(module.join("HEAD"), "ref: refs/heads/main\n").unwrap();
        fs::write(admin.join("HEAD"), "ref: refs/heads/fix\n").unwrap();
        fs::write(admin.join("commondir"), "../..\n").unwrap();
        let sub = repo.join("lib");
        fs::create_dir_all(&sub).unwrap();
        fs::write(sub.join(".git"), "gitdir: ../.git/modules/lib\n").unwrap();
        let tree = tmp.path().join("fix");
        fs::create_dir_all(&tree).unwrap();
        fs::write(tree.join(".git"), format!("gitdir: {}\n", admin.display())).unwrap();

        let checkout = Checkout::find(&sub).unwrap();
        assert_eq!(checkout.head(), Some(Head::Branch("main".into())));
        assert!(checkout.is_submodule());
        assert!(!checkout.is_linked());
        assert!(Checkout::find(&tree).unwrap().is_submodule());
        // The parent repository itself is a plain clone.
        fs::write(repo.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
        assert!(!Checkout::find(&repo).unwrap().is_submodule());
    }

    #[test]
    fn only_absolute_paths_are_looked_up() {
        assert_eq!(Checkout::find(Path::new("")), None);
        assert_eq!(Checkout::find(Path::new("src")), None);
    }

    #[test]
    fn a_broken_git_file_is_no_checkout() {
        let tmp = tempfile::tempdir().unwrap();
        fs::write(tmp.path().join(".git"), "nonsense").unwrap();
        assert_eq!(Checkout::find(tmp.path()), None);
    }

    #[test]
    fn worktrees_go_beside_the_clone() {
        assert_eq!(
            worktree_path(Path::new("/home/me/Coding/api"), "fix/login"),
            PathBuf::from("/home/me/Coding/api.worktrees/fix-login")
        );
    }

    #[test]
    fn branch_names_follow_git() {
        for good in ["fix", "fix/login", "kennel-a3f9", "v1.2"] {
            assert_eq!(check_branch(good), Ok(()), "{good}");
        }
        for bad in [
            "", "-x", "../x", "a..b", "a b", "a/", "/a", ".a", "a/.b", "a.lock", "a.", "a~1", "a^",
            "a:b", "a?", "a*", "a[", "a\\b", "a@{1}", "@",
        ] {
            assert!(check_branch(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn suggested_names_are_short_and_valid() {
        let name = suggest_branch(1_760_000_000_123);
        assert_eq!(name.len(), "kennel-".len() + 4);
        assert_eq!(check_branch(&name), Ok(()));
        assert_ne!(suggest_branch(1), suggest_branch(2));
    }

    #[test]
    fn git_messages_lose_their_prefix() {
        assert_eq!(
            message(
                "Preparing worktree (new branch 'x')\nfatal: a branch named 'x' already exists\n"
            ),
            "a branch named 'x' already exists"
        );
        assert_eq!(message("something odd\n"), "something odd");
        assert_eq!(message(""), "git failed");
    }

    // The real git, when there is one: a worktree made, refused twice, and
    // removed only while clean.
    #[test]
    fn worktrees_are_made_and_removed_by_git() {
        let tmp = tempfile::tempdir().unwrap();
        // The real path, since git reports one and the temporary folder on a Mac is
        // under /var, a link to /private/var.
        let repo = crate::platform::canonical(tmp.path()).join("api");
        fs::create_dir(&repo).unwrap();
        let sh = |dir: &Path, args: &[&str]| {
            Command::new("git")
                .arg("-C")
                .arg(dir)
                .args(["-c", "user.name=t", "-c", "user.email=t@t"])
                .args([
                    "-c",
                    "init.defaultBranch=main",
                    "-c",
                    "commit.gpgsign=false",
                ])
                .args(args)
                .output()
                .map(|o| o.status.success())
                .unwrap_or(false)
        };
        if !sh(&repo, &["init", "-q"]) {
            return;
        }
        fs::write(repo.join("a"), "a").unwrap();
        assert!(sh(&repo, &["add", "a"]));
        assert!(sh(&repo, &["commit", "-qm", "a"]));

        let path = worktree_path(&repo, "fix/login");
        add_worktree(&repo, "fix/login", &path, "HEAD").unwrap();
        assert_eq!(head(&path), Some(Head::Branch("fix/login".into())));
        assert_eq!(Checkout::find(&path).unwrap().main(), repo);
        let listed = |dir: &Path| Checkout::find(dir).unwrap().worktrees();
        assert_eq!(listed(&repo), std::slice::from_ref(&path));
        assert_eq!(listed(&path), std::slice::from_ref(&path));

        let again =
            add_worktree(&repo, "fix/login", &tmp.path().join("other"), "HEAD").unwrap_err();
        assert!(again.contains("already exists"), "{again}");
        assert!(add_worktree(&repo, "../escape", &tmp.path().join("x"), "HEAD").is_err());
        assert!(add_worktree(&repo, "ok", &tmp.path().join("y"), "--orphan").is_err());
        assert!(!tmp.path().join("x").exists());

        fs::write(path.join("b"), "b").unwrap();
        let dirty = remove_worktree(&repo, &path).unwrap_err();
        assert!(dirty.contains("untracked"), "{dirty}");
        fs::remove_file(path.join("b")).unwrap();
        remove_worktree(&repo, &path).unwrap();
        assert!(!path.exists());
        assert!(listed(&repo).is_empty());
    }
}
