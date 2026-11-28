use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use super::*;

// A file or link on disk, as the tests compare them.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Thing {
    File(Vec<u8>, bool),
    Link(String),
}

// Everything under `folder` but .git folders: path, then contents and
// whether it is read-only, or where a link points.
fn disk(folder: &Path) -> BTreeMap<String, Thing> {
    fn visit(top: &Path, at: &Path, out: &mut BTreeMap<String, Thing>) {
        let Ok(entries) = fs::read_dir(at) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let meta = fs::symlink_metadata(&path).unwrap();
            let rel = walk::relative(top, &path).unwrap();
            if meta.file_type().is_symlink() {
                let target = fs::read_link(&path).unwrap();
                out.insert(rel, Thing::Link(target.to_string_lossy().into_owned()));
            } else if meta.is_dir() {
                if entry.file_name() != ".git" {
                    visit(top, &path, out);
                }
            } else {
                let bytes = fs::read(&path).unwrap();
                out.insert(rel, Thing::File(bytes, meta.permissions().readonly()));
            }
        }
    }
    let mut out = BTreeMap::new();
    visit(folder, folder, &mut out);
    out
}

fn write(folder: &Path, path: &str, bytes: &[u8]) {
    let full = walk::join(folder, path);
    fs::create_dir_all(full.parent().unwrap()).unwrap();
    if full.exists() {
        let _ = platform::set_file_mode(&full, 0o644);
    }
    fs::write(full, bytes).unwrap();
}

struct Setup {
    state: tempfile::TempDir,
    project: tempfile::TempDir,
}

impl Setup {
    fn new() -> Setup {
        Setup {
            state: tempfile::tempdir().unwrap(),
            project: tempfile::tempdir().unwrap(),
        }
    }

    // A project on another disk, such as one that ignores case.
    fn on(disk: &Path) -> Setup {
        Setup {
            state: tempfile::tempdir().unwrap(),
            project: tempfile::tempdir_in(disk).unwrap(),
        }
    }

    fn folder(&self) -> &Path {
        self.project.path()
    }

    fn store(&self) -> Store {
        Store::open(self.state.path(), self.folder()).unwrap()
    }
}

fn label(why: Why) -> Label {
    Label {
        why,
        tab: Some("api-fix".into()),
        agent: Some("claude".into()),
        session: Some("0123".into()),
        late: false,
        command: None,
    }
}

fn take(store: &Store) -> Snapshot {
    // Files written in the same instant as the snapshot are read again
    // next time, which the tests rely on not mattering.
    store
        .take(label(Why::Working), &Options::default())
        .unwrap()
        .snapshot()
        .clone()
}

fn restore(store: &Store, id: &str, pick: Pick, remove: bool) -> Restored {
    let options = Options::default();
    let plan = store.plan(id, &pick, remove, &options).unwrap();
    store.restore(&plan, label(Why::Other), &options).unwrap()
}

fn undo(store: &Store, done: &Restored) -> Restored {
    let (id, pick, remove) = done.undo();
    restore(store, &id, pick, remove)
}

// Every snapshot's every file reads back whole.
fn check_store(store: &Store) {
    for snapshot in store.list() {
        let files = store.files(&snapshot).unwrap();
        for entry in files.values().filter(|e| e.kind == Kind::File) {
            assert_eq!(store.contents(entry).unwrap().len() as u64, entry.size);
        }
    }
}

fn project(s: &Setup) {
    write(s.folder(), "README.md", b"# api\n");
    write(s.folder(), "src/main.rs", b"fn main() {}\n");
    write(s.folder(), "src/lib/util.rs", b"pub fn util() {}\n");
    write(
        s.folder(),
        "data/blob.bin",
        &(0..=255u8).cycle().take(5000).collect::<Vec<_>>(),
    );
    write(s.folder(), "notes/with space.txt", b"spaces\n");
    write(s.folder(), "notes/ünïcödé ✓.md", b"unicode\n");
    write(s.folder(), "empty", b"");
}

#[test]
fn a_restore_brings_everything_back_and_its_undo_takes_it_back() {
    let s = Setup::new();
    project(&s);
    let store = s.store();
    let first = take(&store);
    let before = disk(s.folder());
    assert_eq!(first.files, 7);

    fs::remove_dir_all(s.folder().join("src")).unwrap();
    write(s.folder(), "README.md", b"");
    write(s.folder(), "notes/with space.txt", b"overwritten\n");
    write(s.folder(), "new.txt", b"made after\n");
    let damaged = disk(s.folder());

    let plan = store
        .plan(&first.id, &Pick::All, false, &Options::default())
        .unwrap();
    assert_eq!(plan.count(ChangeKind::Recreate), 2);
    assert_eq!(plan.count(ChangeKind::Restore), 2);
    assert_eq!(plan.count(ChangeKind::Remove), 0);
    assert_eq!(plan.unchanged, 3);

    let done = restore(&store, &first.id, Pick::All, false);
    let mut expected = before.clone();
    expected.insert("new.txt".into(), damaged["new.txt"].clone());
    assert_eq!(disk(s.folder()), expected);
    assert_eq!((done.restored, done.recreated, done.removed), (2, 2, 0));

    // With removal, the file the snapshot didn't have goes too.
    let all = restore(&store, &first.id, Pick::All, true);
    assert_eq!(all.removed, 1);
    assert_eq!(disk(s.folder()), before);

    // Undoing both, newest first, gets back exactly what was there.
    undo(&store, &all);
    undo(&store, &done);
    assert_eq!(disk(s.folder()), damaged);
    // The folders the restore made go with its files, as rm -rf had them.
    assert!(!s.folder().join("src").exists());
    check_store(&store);
}

#[test]
fn a_folder_deleted_whole_is_counted_and_its_first_files_named() {
    let s = Setup::new();
    write(s.folder(), "keep.txt", b"keep");
    let n = tree::LISTED + 25;
    for i in 0..n {
        write(s.folder(), &format!("gen/m{}/f{i}.txt", i % 7), b"x");
    }
    write(s.folder(), "lone/a.txt", b"a");
    write(s.folder(), "lone/b.txt", b"b");
    let store = s.store();
    let first = take(&store);
    write(s.folder(), "keep.txt", b"kept, changed");
    let second = take(&store);
    fs::remove_dir_all(s.folder().join("gen")).unwrap();
    // One file of a folder that stays, deleted on its own.
    fs::remove_file(s.folder().join("lone/a.txt")).unwrap();
    let (moments, _) = store.timeline(&Options::default()).unwrap();
    for moment in &moments {
        let since = &moment.since;
        assert_eq!(since.deleted.len() + since.more_deleted, n + 1);
        assert_eq!(since.deleted.len(), tree::LISTED + 1);
        assert!(since.deleted.contains(&"lone/a.txt".to_string()));
        assert!(
            since
                .deleted
                .iter()
                .all(|p| p == "lone/a.txt" || p.starts_with("gen/m"))
        );
    }
    assert_eq!(moments[0].snapshot.id, second.id);
    assert!(moments[0].since.changed.is_empty());
    assert_eq!(moments[1].since.changed, ["keep.txt"]);
    // A restore brings every one back, named or counted.
    let done = restore(&store, &first.id, Pick::All, false);
    assert_eq!(done.recreated, n + 1);
    assert_eq!(disk(s.folder()).len(), n + 3);
}

#[test]
fn a_folder_an_agent_deleted_whole_comes_back() {
    let s = Setup::new();
    let top = s.folder().join("api");
    write(&top, "README.md", b"# api\n");
    write(&top, "src/main.rs", b"fn main() {}\n");
    // The tab's folder as it named it, through a link, as macOS's /tmp is.
    platform::make_link(s.folder(), &s.state.path().join("via")).unwrap();
    let named = s.state.path().join("via/api");
    let wanted = disk(&top);
    let first = take(&Store::open(s.state.path(), &named).unwrap());
    // rm -rf of the tab's own folder.
    fs::remove_dir_all(&top).unwrap();
    // Opened again as the timeline does, with the folder gone.
    let store = Store::open(s.state.path(), &named).unwrap();
    let options = Options::default();
    let (moments, _) = store.timeline(&options).unwrap();
    assert_eq!(moments[0].snapshot.id, first.id);
    assert_eq!(moments[0].since.deleted, ["README.md", "src/main.rs"]);
    let plan = store.plan(&first.id, &Pick::All, true, &options).unwrap();
    assert_eq!(plan.count(ChangeKind::Recreate), 2);
    let done = store.restore(&plan, label(Why::Other), &options).unwrap();
    assert_eq!(disk(&top), wanted);
    // Its undo takes the files away again.
    undo(&store, &done);
    assert!(disk(&top).is_empty());
}

#[test]
fn the_timeline_says_what_changed_since_each_snapshot() {
    let s = Setup::new();
    project(&s);
    let store = s.store();
    let first = take(&store);
    write(s.folder(), "README.md", b"changed");
    let second = take(&store);
    fs::remove_dir_all(s.folder().join("src")).unwrap();
    write(s.folder(), "late.txt", b"late");
    let (moments, now) = store.timeline(&Options::default()).unwrap();
    assert_eq!(now.len(), 6);
    let ids: Vec<&str> = moments.iter().map(|m| m.snapshot.id.as_str()).collect();
    assert_eq!(ids, [second.id.as_str(), first.id.as_str()]);
    let newest = &moments[0].since;
    assert!(newest.changed.is_empty());
    assert_eq!(newest.deleted, ["src/lib/util.rs", "src/main.rs"]);
    assert_eq!(newest.added, ["late.txt"]);
    assert_eq!(moments[1].since.changed, ["README.md"]);
}

#[test]
fn a_file_git_ignores_now_or_too_big_now_is_not_said_to_be_deleted() {
    let s = Setup::new();
    project(&s);
    let store = s.store();
    let first = take(&store);
    // The agent has git ignore two files and rewrites one of them, and
    // makes another bigger than the copies keep.
    write(s.folder(), ".gitignore", b"README.md\nempty\n");
    write(s.folder(), "README.md", b"rewritten, and ignored now");
    write(s.folder(), "src/main.rs", &[1u8; 2048]);
    fs::remove_file(s.folder().join("src/lib/util.rs")).unwrap();
    let options = Options {
        max_file: 1024,
        ..Options::default()
    };
    let (moments, _) = store.timeline(&options).unwrap();
    let since = &moments.last().unwrap().since;
    assert_eq!(since.deleted, ["src/lib/util.rs"]);
    // The ignored one that wasn't touched is as it was.
    assert_eq!(since.changed, ["README.md", "src/main.rs"]);
    assert_eq!(since.added, [".gitignore"]);
    assert_eq!(first.id, moments.last().unwrap().snapshot.id);
}

#[test]
fn nothing_changed_keeps_no_new_snapshot() {
    let s = Setup::new();
    project(&s);
    let store = s.store();
    let first = take(&store);
    let again = store
        .take(label(Why::Started), &Options::default())
        .unwrap();
    assert!(matches!(again, Taken::Unchanged(ref same) if same.id == first.id));
    // A new modified time alone is no change either.
    write(s.folder(), "README.md", b"# api\n");
    let touched = store
        .take(label(Why::Started), &Options::default())
        .unwrap();
    assert!(matches!(touched, Taken::Unchanged(_)));
    write(s.folder(), "README.md", b"# api!\n");
    assert!(matches!(
        store
            .take(label(Why::Started), &Options::default())
            .unwrap(),
        Taken::New(_)
    ));
    assert_eq!(store.list().len(), 2);
}

#[test]
fn a_copy_says_what_its_label_says_once_it_has_read_the_folder() {
    let s = Setup::new();
    project(&s);
    let store = s.store();
    let options = Options::default();
    let waiting = Mutex::new(label(Why::Started));
    let first = store.take_before(&waiting, &options).unwrap();
    assert!(!first.snapshot().label.late);
    // Started anyway while the copy still read the folder, which the lock
    // held here keeps it from finishing: what it found may already be the
    // agent's doing. The tab it was for slept meanwhile, so it is another
    // tab's now.
    write(s.folder(), "README.md", b"# api, changed\n");
    let reading = store.lock().unwrap();
    let said = Mutex::new(label(Why::Started));
    let late = std::thread::scope(|scope| {
        let copy = scope.spawn(|| store.take_before(&said, &options));
        std::thread::sleep(Duration::from_millis(50));
        let mut label = said.lock().unwrap();
        label.late = true;
        label.tab = Some("tab 3".into());
        drop(label);
        drop(reading);
        copy.join().unwrap().unwrap()
    });
    assert!(matches!(&late, Taken::New(s) if s.label.late));
    assert_eq!(late.snapshot().label.tab.as_deref(), Some("tab 3"));
}

// Copies that stop once they have stored a given file, until the test
// lets them go on: for changing things while a copy is part-way through
// the folder. Keyed by the file's full path, so tests running at the same
// time never stop each other's copies.
type Pause = (PathBuf, mpsc::Sender<()>, mpsc::Receiver<()>);
static PAUSES: Mutex<Vec<Pause>> = Mutex::new(Vec::new());

// Called by the walk after it stores each file.
pub(super) fn stored(path: &Path) {
    let pause = {
        let mut pauses = PAUSES.lock().unwrap_or_else(PoisonError::into_inner);
        let at = pauses.iter().position(|(p, ..)| p == path);
        at.map(|at| pauses.swap_remove(at))
    };
    if let Some((_, reached, go)) = pause {
        let _ = reached.send(());
        let _ = go.recv_timeout(Duration::from_secs(30));
    }
}

// The copy that stores `path` next stops there: the first channel says it
// got there, and a send on the second lets it go on.
fn pause_after(path: PathBuf) -> (mpsc::Receiver<()>, mpsc::Sender<()>) {
    let (reached_tx, reached) = mpsc::channel();
    let (go, go_rx) = mpsc::channel();
    PAUSES
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push((path, reached_tx, go_rx));
    (reached, go)
}

#[test]
fn a_first_copy_says_after_when_the_agent_starts_while_it_reads_the_folder() {
    let s = Setup::new();
    project(&s);
    let store = s.store();
    let options = Options::default();
    let said = Mutex::new(label(Why::Started));
    // The store's lock is free the whole time: the copy has it, and is
    // part-way through the folder when the tab starts anyway ("Start now"
    // during a big first copy), so the rest it reads may be the agent's.
    let (reached, go) = pause_after(store.folder.join("README.md"));
    let taken = std::thread::scope(|scope| {
        let copy = scope.spawn(|| store.take_before(&said, &options));
        reached
            .recv_timeout(Duration::from_secs(30))
            .expect("the copy never stored README.md");
        said.lock().unwrap().late = true;
        go.send(()).unwrap();
        copy.join().unwrap().unwrap()
    });
    assert!(matches!(&taken, Taken::New(s) if s.label.late));
}

#[test]
fn what_git_ignores_and_big_files_are_left_out_and_said() {
    let s = Setup::new();
    let f = s.folder();
    write(f, ".gitignore", b"build/\n*.log\n");
    write(f, "build/out.o", b"object");
    write(f, "run.log", b"log");
    write(f, "node_modules/x/index.js", b"js");
    write(f, ".git/HEAD", b"ref: refs/heads/main\n");
    write(f, ".env", b"SECRET=1\n");
    write(f, "keep.txt", b"keep");
    write(f, "skip/me.txt", b"me");
    write(f, "big.bin", &vec![7u8; 2048]);
    let store = s.store();
    let options = Options {
        max_file: 1024,
        exclude: vec!["skip/".into(), "node_modules/".into()],
        ..Options::default()
    };
    let taken = store.take(label(Why::Started), &options).unwrap();
    let snapshot = taken.snapshot();
    let files = store.files(snapshot).unwrap();
    let names: Vec<&str> = files.keys().map(String::as_str).collect();
    // .env is not ignored here, so it is kept; .git never is.
    assert_eq!(names, [".env", ".gitignore", "keep.txt"]);
    assert_eq!(
        snapshot.skipped,
        [Skipped {
            path: "big.bin".into(),
            size: 2048,
            why: Left::Large
        }]
    );
}

// What the list starts with: private keys and token files stay out, their
// public halves and files that only look alike stay in.
#[test]
fn keys_and_token_files_are_left_out_and_public_keys_kept() {
    let s = Setup::new();
    let f = s.folder();
    for path in [
        "id_rsa",
        "id_ed25519",
        "deploy/id_ecdsa",
        "deploy/server.pem",
        "tls/site.key",
        "cert.p12",
        ".npmrc",
        ".netrc",
        ".pypirc",
    ] {
        write(f, path, b"secret");
    }
    write(f, "id_rsa.pub", b"ssh-rsa public");
    write(f, "id_ed25519.pub", b"ssh-ed25519 public");
    write(f, "id_generator.rs", b"fn next() {}");
    write(f, "src/main.rs", b"fn main() {}");
    let store = s.store();
    let snapshot = take(&store);
    let names: Vec<String> = store.files(&snapshot).unwrap().into_keys().collect();
    assert_eq!(
        names,
        [
            "id_ed25519.pub",
            "id_generator.rs",
            "id_rsa.pub",
            "src/main.rs"
        ]
    );
}

// Backup tools that read CACHEDIR.TAG pass the copies over. The tag is
// kennel's, so clearing the copies keeps it and the room they take leaves
// it out, and a tag that can't be written never stops the copies.
#[test]
fn the_copies_carry_a_cache_tag_that_clearing_keeps() {
    let s = Setup::new();
    project(&s);
    let store = s.store();
    take(&store);
    let tag = s.state.path().join(DIR).join(CACHEDIR_TAG);
    let text = fs::read_to_string(&tag).unwrap();
    assert!(text.starts_with("Signature: 8a477f597d28d172789f06886806bc55"));
    clear_all(s.state.path()).unwrap();
    assert!(tag.is_file());
    assert_eq!(total_size(s.state.path()), 0);

    let other = Setup::new();
    project(&other);
    fs::create_dir_all(other.state.path().join(DIR).join(CACHEDIR_TAG)).unwrap();
    let store = other.store();
    take(&store);
    assert_eq!(store.list().len(), 1);
}

#[test]
fn a_restore_keeps_whole_the_ignored_and_big_files_it_replaces() {
    let s = Setup::new();
    write(s.folder(), "notes.txt", b"the first notes");
    write(s.folder(), "small.bin", b"small then");
    let store = s.store();
    let first = take(&store);
    // The agent has git ignore the notes and rewrites them, and makes a
    // file bigger than the copies keep.
    write(s.folder(), ".gitignore", b"notes.txt\n");
    write(s.folder(), "notes.txt", b"the agent's notes, ignored now");
    write(s.folder(), "small.bin", &[9u8; 4096]);
    let options = Options {
        max_file: 1024,
        ..Options::default()
    };
    let plan = store.plan(&first.id, &Pick::All, false, &options).unwrap();
    assert_eq!(plan.count(ChangeKind::Restore), 2);
    let done = store.restore(&plan, label(Why::Other), &options).unwrap();
    assert_eq!(
        fs::read(s.folder().join("notes.txt")).unwrap(),
        b"the first notes"
    );
    // What it replaced is kept whole, not as an empty file.
    let kept = store.get(&done.before).unwrap();
    let files = store.files(&kept).unwrap();
    assert_eq!(
        store.contents(&files["notes.txt"]).unwrap(),
        b"the agent's notes, ignored now"
    );
    let (id, pick, remove) = done.undo();
    let plan = store.plan(&id, &pick, remove, &options).unwrap();
    store.restore(&plan, label(Why::Other), &options).unwrap();
    assert_eq!(
        fs::read(s.folder().join("notes.txt")).unwrap(),
        b"the agent's notes, ignored now"
    );
    assert_eq!(fs::read(s.folder().join("small.bin")).unwrap(), [9u8; 4096]);
}

#[test]
fn a_file_a_copy_left_out_is_never_new_since_nor_removed() {
    let s = Setup::new();
    write(s.folder(), "keep.txt", b"keep");
    write(s.folder(), "big.bin", &[7u8; 2048]);
    let store = s.store();
    let options = Options {
        max_file: 1024,
        ..Options::default()
    };
    let mut snapshot = store
        .take(label(Why::Started), &options)
        .unwrap()
        .snapshot()
        .clone();
    // As a folder kennel couldn't read would be said; what is in it now
    // was there then.
    write(s.folder(), "locked/a.txt", b"a");
    snapshot.skipped.push(Skipped {
        path: "locked".into(),
        size: 0,
        why: Left::Unreadable,
    });
    let record = store
        .root
        .join(RECORDS)
        .join(format!("{}.json", snapshot.id));
    fs::write(&record, serde_json::to_vec(&snapshot).unwrap()).unwrap();
    // It was there all along; now it is small enough to keep.
    write(s.folder(), "big.bin", b"small now");
    let (moments, _) = store.timeline(&options).unwrap();
    assert!(moments[0].since.added.is_empty(), "{:?}", moments[0].since);
    let plan = store
        .plan(&snapshot.id, &Pick::All, true, &options)
        .unwrap();
    assert!(plan.changes.is_empty(), "{:?}", plan.changes);
}

#[test]
fn a_2_gb_file_is_left_out_without_being_read_and_said() {
    let s = Setup::new();
    write(s.folder(), "small.txt", b"kept");
    // Sparse where the disk allows, so it costs no room.
    let big = fs::File::create(s.folder().join("disk.img")).unwrap();
    big.set_len(2 * 1024 * 1024 * 1024).unwrap();
    drop(big);
    let store = s.store();
    let started = Instant::now();
    let snapshot = take(&store);
    assert!(started.elapsed() < Duration::from_secs(5));
    assert_eq!(snapshot.files, 1);
    assert_eq!(
        snapshot.skipped,
        [Skipped {
            path: "disk.img".into(),
            size: 2 * 1024 * 1024 * 1024,
            why: Left::Large
        }]
    );
    // And a restore asked to remove what the snapshot didn't have leaves
    // it alone, as it does everything the copies leave out.
    let options = Options::default();
    let plan = store
        .plan(&snapshot.id, &Pick::All, true, &options)
        .unwrap();
    assert!(plan.changes.is_empty(), "{:?}", plan.changes);
}

#[test]
fn a_file_rewritten_with_its_old_size_and_time_is_still_seen() {
    let s = Setup::new();
    let path = s.folder().join("a.txt");
    write(s.folder(), "a.txt", b"one");
    let old = std::time::SystemTime::now() - Duration::from_secs(60);
    fs::File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_modified(old)
        .unwrap();
    let store = s.store();
    let first = take(&store);
    // Same size, and the modified time put back, as a tool that keeps
    // times would: the change stamp still tells.
    fs::write(&path, b"two").unwrap();
    fs::File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_modified(old)
        .unwrap();
    // The change stamp tells, or with none the file is read again.
    let second = take(&store);
    assert_ne!(first.id, second.id);
    let files = store.files(&second).unwrap();
    assert_eq!(store.contents(&files["a.txt"]).unwrap(), b"two");
}

#[test]
fn a_file_is_taken_as_unchanged_only_when_everything_says_so_and_it_settled() {
    let at = 1_000_000u64;
    let ns = |ms: u64| (ms * 1_000_000) as i64;
    let old = Entry {
        kind: Kind::File,
        size: 3,
        mode: 0o644,
        mtime: ns(at - 60_000),
        stamp: ns(at - 60_000),
        hash: objects::hash(b"one"),
        target: String::new(),
    };
    let same = |size, mtime, stamp, at| walk::unchanged(&old, size, mtime, stamp, at);
    assert!(same(3, old.mtime, old.stamp, at));
    assert!(!same(4, old.mtime, old.stamp, at));
    assert!(!same(3, old.mtime + 1, old.stamp, at));
    assert!(!same(3, old.mtime, old.stamp + 1, at));
    // Changed less than two seconds before the snapshot: another write in
    // the same tick of the disk's clock wouldn't show.
    assert!(!same(3, old.mtime, old.stamp, at - 60_000 + 1_000));
    // A system with no change stamp (Windows reads none from what std
    // gives) can't tell a file put back with its old size and time, as a
    // copy that keeps times does, so it is read.
    let mut stampless = old.clone();
    stampless.stamp = 0;
    assert!(!walk::unchanged(&stampless, 3, old.mtime, 0, at));
    // Nor is a file read while it was being written.
    let mut torn = old.clone();
    torn.mtime = 0;
    assert!(!walk::unchanged(&torn, 3, 0, old.stamp, at));
}

#[test]
fn a_file_gone_while_the_folder_was_read_is_not_called_unreadable() {
    // What the walk says of a file an agent deleted after it was listed
    // and before it was looked at, and of one kennel may not read.
    let error = |kind| ignore::Error::WithPath {
        path: "/project/src/gone.rs".into(),
        err: Box::new(ignore::Error::Io(io::Error::from(kind))),
    };
    assert!(walk::gone(&error(io::ErrorKind::NotFound)));
    assert!(!walk::gone(&error(io::ErrorKind::PermissionDenied)));
}

#[test]
fn links_are_kept_as_links_and_never_followed_out() {
    let s = Setup::new();
    let outside = tempfile::tempdir().unwrap();
    write(outside.path(), "secret.txt", b"outside");
    write(s.folder(), "a.txt", b"a");
    platform::make_link(outside.path(), &s.folder().join("out")).unwrap();
    platform::make_link(Path::new("a.txt"), &s.folder().join("to-a")).unwrap();
    let store = s.store();
    let first = take(&store);
    let files = store.files(&first).unwrap();
    assert_eq!(files.len(), 3);
    assert_eq!(files["out"].kind, Kind::Link);
    assert_eq!(files["to-a"].target, "a.txt");
    assert!(!files.keys().any(|p| p.contains("secret")));

    // A file replaced by a link, and a link replaced by a file.
    fs::remove_file(s.folder().join("a.txt")).unwrap();
    platform::make_link(Path::new("/etc/passwd"), &s.folder().join("a.txt")).unwrap();
    fs::remove_file(s.folder().join("to-a")).unwrap();
    write(s.folder(), "to-a", b"now a file");
    let done = restore(&store, &first.id, Pick::All, false);
    assert_eq!(done.restored, 2);
    assert_eq!(fs::read(s.folder().join("a.txt")).unwrap(), b"a");
    assert_eq!(
        fs::read_link(s.folder().join("to-a")).unwrap(),
        Path::new("a.txt")
    );
    // The link that pointed out of the folder is a link again, and what it
    // points to was never touched.
    assert_eq!(
        fs::read(outside.path().join("secret.txt")).unwrap(),
        b"outside"
    );
}

#[test]
fn read_only_files_come_back_read_only_and_a_made_read_only_file_comes_back_writable() {
    let s = Setup::new();
    write(s.folder(), "locked.txt", b"locked");
    write(s.folder(), "open.txt", b"open");
    platform::set_file_mode(&s.folder().join("locked.txt"), 0o444).unwrap();
    let store = s.store();
    let first = take(&store);
    let before = disk(s.folder());

    platform::set_file_mode(&s.folder().join("locked.txt"), 0o644).unwrap();
    fs::write(s.folder().join("locked.txt"), b"changed").unwrap();
    platform::set_file_mode(&s.folder().join("open.txt"), 0o444).unwrap();
    let done = restore(&store, &first.id, Pick::All, false);
    assert_eq!(done.restored, 2);
    assert_eq!(disk(s.folder()), before);
}

#[test]
fn one_file_or_one_folder_restores_alone() {
    let s = Setup::new();
    project(&s);
    let store = s.store();
    let first = take(&store);
    write(s.folder(), "README.md", b"changed");
    write(s.folder(), "src/main.rs", b"changed");
    write(s.folder(), "src/lib/util.rs", b"changed");
    write(s.folder(), "src/lib/new.rs", b"new");

    restore(
        &store,
        &first.id,
        Pick::Paths(vec!["src/main.rs".into()]),
        true,
    );
    assert_eq!(
        fs::read(s.folder().join("src/main.rs")).unwrap(),
        b"fn main() {}\n"
    );
    assert_eq!(fs::read(s.folder().join("README.md")).unwrap(), b"changed");
    assert_eq!(
        fs::read(s.folder().join("src/lib/util.rs")).unwrap(),
        b"changed"
    );

    // A folder takes everything under it, and nothing beside it with a
    // name that starts the same.
    write(s.folder(), "src/libx.rs", b"beside");
    let done = restore(&store, &first.id, Pick::Paths(vec!["src/lib".into()]), true);
    assert_eq!((done.restored, done.removed), (1, 1));
    assert!(!s.folder().join("src/lib/new.rs").exists());
    assert_eq!(fs::read(s.folder().join("src/libx.rs")).unwrap(), b"beside");
    assert_eq!(fs::read(s.folder().join("README.md")).unwrap(), b"changed");
}

#[test]
fn a_file_where_a_folder_was_is_moved_aside_and_kept() {
    let s = Setup::new();
    project(&s);
    let store = s.store();
    let first = take(&store);
    fs::remove_dir_all(s.folder().join("src")).unwrap();
    write(s.folder(), "src", b"a file now");
    let plan = store
        .plan(&first.id, &Pick::All, false, &Options::default())
        .unwrap();
    assert!(plan.changes.contains(&Change {
        path: "src".into(),
        kind: ChangeKind::Clear,
        now: None
    }));
    let done = restore(&store, &first.id, Pick::All, false);
    assert_eq!(
        fs::read(s.folder().join("src/main.rs")).unwrap(),
        b"fn main() {}\n"
    );
    // The files under it weren't there to keep, which the snapshot taken
    // first doesn't call unreadable.
    assert!(store.get(&done.before).unwrap().skipped.is_empty());
    // The file that was in the way is in the snapshot before, and undo
    // brings it back.
    undo(&store, &done);
    assert_eq!(fs::read(s.folder().join("src")).unwrap(), b"a file now");
}

#[test]
fn a_folder_in_the_way_goes_only_when_removal_is_asked_and_nothing_ignored_is_in_it() {
    let s = Setup::new();
    write(s.folder(), ".gitignore", b"*.log\n");
    write(s.folder(), "thing", b"a file");
    let store = s.store();
    let first = take(&store);
    fs::remove_file(s.folder().join("thing")).unwrap();
    write(s.folder(), "thing/inside.txt", b"precious");
    let options = Options::default();
    // Without removal it stays, and nothing under it is touched.
    let plan = store.plan(&first.id, &Pick::All, false, &options).unwrap();
    assert_eq!(plan.blocked.len(), 1);
    assert!(plan.changes.is_empty());
    // With it, what is inside goes, kept in the snapshot taken first.
    let plan = store.plan(&first.id, &Pick::All, true, &options).unwrap();
    assert!(plan.blocked.is_empty());
    let done = store.restore(&plan, label(Why::Other), &options).unwrap();
    assert_eq!(fs::read(s.folder().join("thing")).unwrap(), b"a file");
    undo(&store, &done);
    assert_eq!(
        fs::read(s.folder().join("thing/inside.txt")).unwrap(),
        b"precious"
    );
    // A file kennel doesn't keep (an ignored one) is never removed for it.
    write(s.folder(), "thing/debug.log", b"ignored");
    let plan = store.plan(&first.id, &Pick::All, true, &options).unwrap();
    assert_eq!(plan.blocked.len(), 1);
    assert!(plan.changes.iter().all(|c| !c.path.starts_with("thing/")));
    store.restore(&plan, label(Why::Other), &options).unwrap();
    assert_eq!(
        fs::read(s.folder().join("thing/inside.txt")).unwrap(),
        b"precious"
    );
    assert_eq!(
        fs::read(s.folder().join("thing/debug.log")).unwrap(),
        b"ignored"
    );
}

#[test]
fn a_name_that_changed_case_comes_back_beside_it_where_case_counts() {
    // On Linux the two names are two files: the snapshot's comes back and
    // the new one stays unless removal was asked for. Disks that ignore
    // case rename it instead (restore.rs); only a Mac or a PC can test that.
    let s = Setup::new();
    write(s.folder(), "Readme.md", b"old");
    let store = s.store();
    let first = take(&store);
    fs::rename(s.folder().join("Readme.md"), s.folder().join("README.md")).unwrap();
    let plan = store
        .plan(&first.id, &Pick::All, false, &Options::default())
        .unwrap();
    if s.folder().join("readme.md").exists() {
        // This disk ignores case.
        assert_eq!(plan.changes[0].now.as_deref(), Some("README.md"));
        restore(&store, &first.id, Pick::All, false);
        assert_eq!(disk(s.folder()).keys().collect::<Vec<_>>(), ["Readme.md"]);
        return;
    }
    assert_eq!(plan.count(ChangeKind::Recreate), 1);
    // The timeline says so too: one gone, one new.
    let (moments, _) = store.timeline(&Options::default()).unwrap();
    assert_eq!(moments[0].since.deleted, ["Readme.md"]);
    assert_eq!(moments[0].since.added, ["README.md"]);
    restore(&store, &first.id, Pick::All, false);
    assert_eq!(
        disk(s.folder()).keys().collect::<Vec<_>>(),
        ["README.md", "Readme.md"]
    );
}

#[test]
fn files_changed_after_the_preview_are_kept_and_only_previewed_paths_change() {
    let s = Setup::new();
    project(&s);
    let store = s.store();
    let first = take(&store);
    write(s.folder(), "README.md", b"agent wrote this");
    let options = Options::default();
    let plan = store.plan(&first.id, &Pick::All, true, &options).unwrap();
    assert_eq!(plan.changes.len(), 1);
    // The agent goes on after the preview showed.
    write(s.folder(), "README.md", b"agent wrote more");
    write(s.folder(), "src/main.rs", b"and this");
    write(s.folder(), "late.txt", b"late");
    let done = store.restore(&plan, label(Why::Other), &options).unwrap();
    assert_eq!(fs::read(s.folder().join("README.md")).unwrap(), b"# api\n");
    assert_eq!(
        fs::read(s.folder().join("src/main.rs")).unwrap(),
        b"and this"
    );
    assert!(s.folder().join("late.txt").exists());
    let kept = store.get(&done.before).unwrap();
    let files = store.files(&kept).unwrap();
    assert_eq!(
        store.contents(&files["README.md"]).unwrap(),
        b"agent wrote more"
    );
}

#[test]
fn a_damaged_copy_fails_the_restore_and_touches_nothing() {
    let s = Setup::new();
    write(s.folder(), "a.txt", b"original");
    write(s.folder(), "b.txt", b"other");
    let store = s.store();
    let first = take(&store);
    let files = store.files(&first).unwrap();
    let blob = store.objects.path(&files["a.txt"].hash);
    fs::write(&blob, b"rgarbage").unwrap();
    write(s.folder(), "a.txt", b"changed");
    write(s.folder(), "b.txt", b"changed too");
    let before = disk(s.folder());
    let options = Options::default();
    let plan = store.plan(&first.id, &Pick::All, false, &options).unwrap();
    let err = store
        .restore(&plan, label(Why::Other), &options)
        .unwrap_err();
    assert!(err.to_string().contains("damaged"), "{err}");
    assert_eq!(disk(s.folder()), before);
    assert!(store.pending().is_none());
}

#[test]
fn only_you_can_open_the_copies() {
    let s = Setup::new();
    project(&s);
    let store = s.store();
    take(&store);
    for folder in [store.root.parent().unwrap(), store.root.as_path()] {
        assert!(platform::is_private_folder(folder), "{}", folder.display());
    }
}

#[test]
fn a_store_left_by_a_stopped_kennel_opens_and_cleans_up() {
    let s = Setup::new();
    project(&s);
    let store = s.store();
    let first = take(&store);
    // Half a write: a temporary file, an object no record names, and a
    // record that was never renamed into place.
    fs::write(store.root.join("tmp/123-0-abc"), b"half").unwrap();
    let orphan = objects::hash(b"orphan");
    fs::create_dir_all(store.objects.path(&orphan).parent().unwrap()).unwrap();
    fs::write(store.objects.path(&orphan), b"rorphan").unwrap();
    fs::write(store.root.join("snaps/broken.json"), b"{\"version\":").unwrap();
    drop(store);
    let store = s.store();
    assert_eq!(store.list().len(), 1);
    write(s.folder(), "README.md", b"later");
    take(&store);
    assert_eq!(fs::read_dir(store.root.join("tmp")).unwrap().count(), 0);
    store.prune(&Options::default()).unwrap();
    // Nothing old enough to thin out, so the orphan stays until something
    // goes; a sweep after dropping one removes it.
    assert_eq!(store.list().len(), 2);
    store.sweep(&store.list()).unwrap();
    assert!(!store.objects.has(&orphan));
    check_store(&store);
    restore(&store, &first.id, Pick::All, false);
    assert_eq!(fs::read(s.folder().join("README.md")).unwrap(), b"# api\n");
}

#[test]
fn a_restore_cut_short_is_finished_next_time() {
    let s = Setup::new();
    project(&s);
    let store = s.store();
    let first = take(&store);
    let wanted = disk(s.folder());
    fs::remove_dir_all(s.folder().join("src")).unwrap();
    write(s.folder(), "README.md", b"damage");
    let damaged = disk(s.folder());
    // What restore does up to the note, then stops: as if kennel died.
    let options = Options::default();
    let plan = store.plan(&first.id, &Pick::All, false, &options).unwrap();
    let paths: Vec<String> = plan.changes.iter().map(|c| c.path.clone()).collect();
    let kept = store
        .take_locked(&Mutex::new(label(Why::BeforeRestore)), &options, &paths)
        .unwrap();
    let journal = restore::Journal {
        snapshot: first.id.clone(),
        pick: Pick::All,
        remove: false,
        before: kept.snapshot().id.clone(),
        paths,
        turn: None,
    };
    super::write_atomic(
        &store.root.join("restore.json"),
        &serde_json::to_vec(&journal).unwrap(),
        &store.root.join("tmp"),
    )
    .unwrap();
    // A temporary file it had written.
    let temp = restore::temp_path(s.folder(), "README.md");
    fs::write(&temp, b"half").unwrap();
    assert_eq!(store.pending().as_deref(), Some(first.id.as_str()));

    // Copies taken before it is finished (the tabs starting again) prune,
    // and pruning a week on, past every rule that keeps them, still keeps
    // what the cut-short restore needs.
    write(s.folder(), "late.txt", b"a copy taken at start");
    take(&store);
    store.prune_locked(&options, now_ms() + 2 * WEEK).unwrap();
    assert!(store.get(&first.id).is_ok());
    assert!(store.get(&kept.snapshot().id).is_ok());
    fs::remove_file(s.folder().join("late.txt")).unwrap();

    let done = store.finish(label(Why::Other), &options).unwrap().unwrap();
    assert_eq!(disk(s.folder()), wanted);
    assert!(store.pending().is_none());
    // Its undo goes back to before it began.
    assert_eq!(done.before, kept.snapshot().id);
    undo(&store, &done);
    assert_eq!(disk(s.folder()), damaged);
}

fn snapshot_at(id: &str, at: u64, why: Why) -> Snapshot {
    Snapshot {
        version: VERSION,
        id: id.into(),
        at,
        done: None,
        label: Label {
            why,
            ..Label::default()
        },
        root: String::new(),
        content: String::new(),
        files: 0,
        bytes: 0,
        skipped: Vec::new(),
        refs: None,
    }
}

#[test]
fn old_snapshots_thin_out_and_recent_ones_stay() {
    let now = 100 * WEEK;
    let mut list = Vec::new();
    // One every 10 minutes for three weeks, newest first, as an agent that
    // never stopped working would leave them.
    let mut at = now;
    let mut n = 0;
    while at > now - 3 * WEEK {
        list.push(snapshot_at(&format!("{n:06}"), at, Why::StillWorking));
        at -= 10 * MINUTE;
        n += 1;
    }
    let gone = doomed(&list, now);
    let kept: Vec<&Snapshot> = list.iter().filter(|s| !gone.contains(&s.id)).collect();
    let age = |s: &Snapshot| now - s.at;
    // All of the last two hours.
    assert_eq!(kept.iter().filter(|s| age(s) < DENSE).count(), 12);
    // One an hour to a day, one a day to a week, one a week after.
    let hourly = kept
        .iter()
        .filter(|s| (DENSE..DAY).contains(&age(s)))
        .count();
    assert!((21..=23).contains(&hourly), "{hourly}");
    let daily = kept
        .iter()
        .filter(|s| (DAY..WEEK).contains(&age(s)))
        .count();
    assert!((6..=7).contains(&daily), "{daily}");
    let weekly = kept.iter().filter(|s| age(s) >= WEEK).count();
    assert!((2..=3).contains(&weekly), "{weekly}");
    // A restore's own snapshot stays a day, whatever else is near it.
    let mut list = vec![snapshot_at("new", now, Why::Working)];
    list.push(snapshot_at("a", now - 5 * HOUR, Why::BeforeRestore));
    list.push(snapshot_at(
        "b",
        now - 5 * HOUR - MINUTE,
        Why::BeforeRestore,
    ));
    assert!(doomed(&list, now).is_empty());
}

#[test]
fn a_restore_keeps_a_restore_point_even_when_the_newest_copy_has_the_same_files() {
    let s = Setup::new();
    project(&s);
    let store = s.store();
    let first = take(&store);
    write(s.folder(), "README.md", b"the agent's work");
    // A copy taken while the agent worked has the files as they are now.
    let working = store
        .take(label(Why::StillWorking), &Options::default())
        .unwrap()
        .snapshot()
        .clone();
    let done = restore(&store, &first.id, Pick::All, false);
    // The undo goes to a restore point of its own, which thinning keeps a
    // day, not to the working copy, which goes within hours.
    assert_ne!(done.before, working.id);
    let before = store.get(&done.before).unwrap();
    assert_eq!(before.label.why, Why::BeforeRestore);
    assert_eq!(before.root, working.root);
    let later: Vec<Snapshot> = (1..=3)
        .map(|i| {
            snapshot_at(
                &format!("later{i}"),
                before.at + i * MINUTE,
                Why::StillWorking,
            )
        })
        .rev()
        .chain(store.list())
        .collect();
    let gone = doomed(&later, before.at + 3 * HOUR);
    assert!(!gone.contains(&done.before), "{gone:?}");
    undo(&store, &done);
    assert_eq!(
        fs::read(s.folder().join("README.md")).unwrap(),
        b"the agent's work"
    );
}

#[test]
fn the_folder_as_each_turn_found_it_outlives_the_copies_taken_while_the_agent_worked() {
    // An overnight run: the agent goes to work at midnight, does its damage,
    // and a copy is taken every few minutes. Hours later the copy from
    // before it went to work must still be there, though copies taken later
    // in that hour thin out.
    let now = 100 * WEEK;
    let start = now - 8 * HOUR;
    let mut list = vec![snapshot_at("start", start, Why::Working)];
    for i in 1..=90 {
        let id = format!("w{i:03}");
        list.insert(
            0,
            snapshot_at(&id, start + i * 5 * MINUTE, Why::StillWorking),
        );
    }
    // One asked for as the agent went to work but taken late, behind
    // another copy, is no turn's start.
    let mut late = snapshot_at("late", start + 2 * MINUTE, Why::Working);
    late.label.late = true;
    let at = list.len() - 1;
    list.insert(at, late);
    let gone = doomed(&list, now);
    assert!(!gone.contains(&"start".to_string()));
    assert!(gone.contains(&"late".to_string()));
    // Copies taken while it worked still thin out to one an hour.
    assert!(gone.len() > 60, "{}", gone.len());

    // And when nothing changed since the last copy taken while an agent
    // worked, a new turn still marks the folder as it found it.
    let s = Setup::new();
    project(&s);
    let store = s.store();
    let options = Options::default();
    store.take(label(Why::StillWorking), &options).unwrap();
    let turn = store.take(label(Why::Working), &options).unwrap();
    assert!(matches!(turn, Taken::New(_)));
    assert_eq!(turn.snapshot().label.why, Why::Working);
    // Waking a tab over a turn's copy adds nothing.
    let woke = store.take(label(Why::Started), &options).unwrap();
    assert!(matches!(woke, Taken::Unchanged(ref s) if s.id == turn.snapshot().id));
}

#[test]
fn the_folder_before_a_destructive_command_is_kept_a_day_and_read_by_any_kennel() {
    let now = 100 * WEEK;
    let start = now - 8 * HOUR;
    let mut list = vec![snapshot_at("before-rm", start, Why::BeforeCommand)];
    let mut late = snapshot_at("after-rm", start + MINUTE, Why::BeforeCommand);
    late.label.late = true;
    list.insert(0, late);
    for i in 1..=30 {
        let id = format!("w{i:03}");
        list.insert(
            0,
            snapshot_at(&id, start + i * 5 * MINUTE, Why::StillWorking),
        );
    }
    let gone = doomed(&list, now);
    assert!(!gone.contains(&"before-rm".to_string()));
    assert!(gone.contains(&"after-rm".to_string()));

    // Its record, with the command, as a kennel from before the tripwire
    // reads it: a copy from a newer kennel, still restorable.
    let s = Setup::new();
    project(&s);
    let store = s.store();
    let taken = store
        .take(
            Label {
                command: Some("rm -rf src".into()),
                ..label(Why::BeforeCommand)
            },
            &Options::default(),
        )
        .unwrap();
    let text = serde_json::to_string(taken.snapshot()).unwrap();
    assert!(text.contains(r#""why":"before_command""#), "{text}");
    assert!(text.contains(r#""command":"rm -rf src""#), "{text}");
    let older = text.replace("before_command", "something_newer");
    let read: Snapshot = serde_json::from_str(&older).unwrap();
    assert_eq!(read.label.why, Why::Other);
}

#[test]
fn the_cap_drops_the_oldest_and_keeps_the_newest() {
    let s = Setup::new();
    let store = s.store();
    let options = Options {
        cap: 40_000,
        ..Options::default()
    };
    let mut ids = Vec::new();
    for i in 0..8u8 {
        // Noise that doesn't compress: 10 KB of new data each time.
        let mut bytes = vec![0u8; 10_000];
        let mut x = u64::from(i) * 7919 + 1;
        for b in &mut bytes {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            *b = x as u8;
        }
        if i > 0 {
            fs::remove_file(s.folder().join(format!("f{}.bin", i - 1))).unwrap();
        }
        write(s.folder(), &format!("f{i}.bin"), &bytes);
        ids.push(
            store
                .take(label(Why::Working), &options)
                .unwrap()
                .snapshot()
                .id
                .clone(),
        );
    }
    let left: Vec<String> = store.list().into_iter().map(|s| s.id).collect();
    assert!(left.len() < ids.len());
    assert_eq!(left[0], *ids.last().unwrap());
    assert!(
        store.usage() <= options.cap || left.len() == 1,
        "{}",
        store.usage()
    );
    check_store(&store);
    // What was swept is really gone from disk, and the newest restores.
    let total: u64 = store.objects.all().unwrap().iter().map(|o| o.1).sum();
    assert!(total <= options.cap);
    fs::remove_dir_all(s.folder()).unwrap();
    fs::create_dir(s.folder()).unwrap();
    restore(&store, &left[0], Pick::All, false);
    assert_eq!(disk(s.folder()).len(), 1);
}

#[test]
fn the_home_folder_and_a_disk_are_not_covered() {
    let home = tempfile::tempdir().unwrap();
    let project = home.path().join("Coding/api");
    fs::create_dir_all(&project).unwrap();
    assert!(covers(&project, home.path()));
    assert!(!covers(home.path(), home.path()));
    // A folder holding the home folder (/home, /Users) holds all of it.
    assert!(!covers(home.path().parent().unwrap(), home.path()));
    assert!(!covers(Path::new("/"), home.path()));
    assert_eq!(uncovered(home.path(), home.path()), Some(Uncovered::Home));
    assert_eq!(
        uncovered(Path::new("/"), home.path()),
        Some(Uncovered::Disk)
    );
}

#[test]
fn folders_of_keys_and_tokens_are_never_copied() {
    let home = tempfile::tempdir().unwrap();
    let secret = |p: &str| {
        let folder = home.path().join(p);
        fs::create_dir_all(&folder).unwrap();
        uncovered(&folder, home.path())
    };
    for rel in SECRETS {
        assert_eq!(secret(rel), Some(Uncovered::Secrets), "{rel}");
    }
    // Inside one, or holding one, the same.
    assert_eq!(secret(".ssh/old"), Some(Uncovered::Secrets));
    assert_eq!(secret(".config"), Some(Uncovered::Secrets));
    assert_eq!(secret("Library"), Some(Uncovered::Secrets));
    // By name without case, as a Mac or Windows disk reads it.
    assert_eq!(secret(".SSH"), Some(Uncovered::Secrets));
    // Gone already, as after an rm -rf: still refused.
    assert_eq!(
        uncovered(&home.path().join(".aws/gone"), home.path()),
        Some(Uncovered::Secrets)
    );
    // Folders beside them are copied as usual.
    assert_eq!(secret(".config/nvim"), None);
    assert_eq!(secret("Coding/ssh-tools"), None);
    assert_eq!(secret("Coding/api/.aws"), None);
}

#[test]
fn a_secrets_folder_reached_through_a_link_is_never_copied() {
    let home = tempfile::tempdir().unwrap();
    let keys = home.path().join(".ssh");
    fs::create_dir_all(&keys).unwrap();
    let link = home.path().join("keys");
    platform::make_link(&keys, &link).unwrap();
    assert_eq!(uncovered(&link, home.path()), Some(Uncovered::Secrets));
}

#[test]
fn too_many_files_fails_the_snapshot_and_keeps_nothing() {
    let s = Setup::new();
    for i in 0..20 {
        write(s.folder(), &format!("f{i}"), b"x");
    }
    let store = s.store();
    let options = Options {
        max_files: 10,
        ..Options::default()
    };
    let err = store.take(label(Why::Started), &options).err().unwrap();
    assert!(matches!(err, Error::TooMany(10)));
    assert!(store.list().is_empty());
}

#[test]
fn no_copy_is_kept_while_the_disk_is_nearly_full_but_a_restore_still_keeps_its_own() {
    let s = Setup::new();
    project(&s);
    let store = s.store();
    let first = take(&store);
    write(s.folder(), "README.md", b"damage");
    // More free room asked for than any disk has.
    let low = Options {
        min_free: u64::MAX,
        ..Options::default()
    };
    let err = store.take(label(Why::Working), &low).err().unwrap();
    assert!(matches!(err, Error::LowDisk(_)), "{err}");
    assert!(err.to_string().contains("free"), "{err}");
    assert_eq!(store.list().len(), 1);
    // What a restore replaces is kept whatever the disk has left: a
    // restore never runs without its own copy.
    let plan = store.plan(&first.id, &Pick::All, false, &low).unwrap();
    let done = store.restore(&plan, label(Why::Other), &low).unwrap();
    assert_eq!(fs::read(s.folder().join("README.md")).unwrap(), b"# api\n");
    let kept = store.files(&store.get(&done.before).unwrap()).unwrap();
    assert_eq!(store.contents(&kept["README.md"]).unwrap(), b"damage");
    assert!(platform::free_space(s.state.path()).is_some_and(|n| n > 0));
}

#[test]
fn a_full_disk_is_said_plainly() {
    let full = io::Error::from(io::ErrorKind::StorageFull);
    assert!(matches!(failed("x")(full), Error::Full));
    assert_eq!(Error::Full.to_string(), "the disk is full");
}

// The damage the test bar names, done for real with git and the shell where
// they are installed, in a throwaway repo.
#[test]
fn real_damage_is_undone() {
    let Some(git) = platform::find_program("git") else {
        return;
    };
    let s = Setup::new();
    let f = s.folder();
    let run = |program: &Path, args: &[&str]| {
        let out = Command::new(program)
            .args(args)
            .current_dir(f)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("HOME", f)
            .output()
            .unwrap();
        assert!(out.status.success(), "{args:?}: {out:?}");
    };
    run(&git, &["init", "-q", "-b", "main"]);
    run(&git, &["config", "user.email", "t@t"]);
    run(&git, &["config", "user.name", "t"]);
    write(f, ".gitignore", b"target/\n");
    project(&s);
    run(&git, &["add", "-A"]);
    run(&git, &["commit", "-qm", "first"]);
    // Work nobody committed yet: an edit and a new file.
    write(f, "src/main.rs", b"fn main() { work(); }\n");
    write(f, "src/work.rs", b"pub fn work() {}\n");
    write(f, "target/debug/app", b"build output");
    // A named pipe, which reading would wait on forever, is passed by. Git
    // Bash's mkfifo makes a pipe.lnk file instead, so the system makes it.
    platform::make_fifo(&f.join("target/pipe"));
    platform::make_fifo(&f.join("pipe"));
    let store = s.store();
    let snapshot = take(&store);
    assert!(!store.files(&snapshot).unwrap().contains_key("pipe"));
    let _ = fs::remove_file(f.join("pipe"));
    let _ = fs::remove_file(f.join("target/pipe"));
    let wanted = disk(f);
    let shell = platform::find_program("sh");
    let damage: Vec<Box<dyn Fn()>> = vec![
        Box::new(|| run(&git, &["reset", "-q", "--hard"])),
        Box::new(|| run(&git, &["checkout", "-q", "."])),
        Box::new(|| run(&git, &["clean", "-qfdx"])),
        Box::new(|| match &shell {
            Some(sh) => run(sh, &["-c", "rm -rf src notes"]),
            None => {
                fs::remove_dir_all(f.join("src")).unwrap();
                fs::remove_dir_all(f.join("notes")).unwrap();
            }
        }),
        Box::new(|| match &shell {
            Some(sh) => run(sh, &["-c", "> src/main.rs"]),
            None => fs::write(f.join("src/main.rs"), b"").unwrap(),
        }),
        Box::new(|| write(f, "data/blob.bin", b"overwritten")),
        Box::new(|| fs::rename(f.join("src/work.rs"), f.join("src/renamed.rs")).unwrap()),
        Box::new(|| platform::set_file_mode(&f.join("README.md"), 0o444).unwrap()),
        Box::new(|| {
            fs::remove_file(f.join("README.md")).unwrap();
            platform::make_link(Path::new("/etc/hostname"), &f.join("README.md")).unwrap();
        }),
    ];
    for (i, damage) in damage.iter().enumerate() {
        damage();
        assert_ne!(disk(f), wanted, "damage {i} did nothing");
        restore(&store, &snapshot.id, Pick::All, true);
        let mut now = disk(f);
        // git clean took the ignored build output, which kennel never kept.
        if !now.contains_key("target/debug/app") {
            now.insert(
                "target/debug/app".into(),
                wanted["target/debug/app"].clone(),
            );
        }
        assert_eq!(now, wanted, "after damage {i}");
        write(f, "target/debug/app", b"build output");
    }
    check_store(&store);
}

// Runs git in `folder` with no config of the user's, and gives its output.
fn git_in(folder: &Path) -> Option<impl Fn(&[&str]) -> String> {
    let git = platform::find_program("git")?;
    let folder = folder.to_path_buf();
    Some(move |args: &[&str]| {
        let out = Command::new(&git)
            .args(args)
            .current_dir(&folder)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("HOME", &folder)
            .env("GIT_AUTHOR_DATE", "2026-01-01T00:00:00Z")
            .env("GIT_COMMITTER_DATE", "2026-01-01T00:00:00Z")
            .output()
            .unwrap();
        assert!(out.status.success(), "{args:?}: {out:?}");
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    })
}

// A repo with three commits on main, a feature branch and a stash entry.
fn refs_repo(s: &Setup) -> Option<impl Fn(&[&str]) -> String> {
    let git = git_in(s.folder())?;
    git(&["init", "-q", "-b", "main"]);
    git(&["config", "user.email", "t@t"]);
    git(&["config", "user.name", "t"]);
    for n in 1..=3 {
        write(s.folder(), "notes.md", format!("note {n}\n").as_bytes());
        git(&["add", "-A"]);
        git(&["commit", "-qm", &format!("note {n}")]);
    }
    git(&["branch", "feature"]);
    write(s.folder(), "notes.md", b"half done\n");
    git(&["stash", "push", "-qm", "half done"]);
    Some(git)
}

fn lost_since(store: &Store, snapshot: &Snapshot) -> Vec<refs::RefChange> {
    refs::changes(store.folder(), &[snapshot.refs.as_ref()]).remove(0)
}

// What the test bar names for git, done for real: `reset --hard HEAD~2`,
// `branch -D`, `stash drop` and a rebase that dropped a commit. Each shows
// as lost since the copy before it, and bringing it back adds a branch or
// a stash entry with the old commits, leaving the branch that moved and the
// checkout where they are.
#[test]
fn branches_and_stashes_an_agent_moved_or_dropped_come_back() {
    let s = Setup::new();
    let Some(git) = refs_repo(&s) else {
        return;
    };
    let store = s.store();
    let main = git(&["rev-parse", "main"]);
    let stash = git(&["rev-parse", "stash@{0}"]);
    let before = take(&store);
    let refs = before.refs.clone().unwrap();
    assert_eq!(refs.branches["main"], main);
    assert_eq!(refs.branches["feature"], main);
    assert_eq!(refs.stash[0].commit, stash);
    assert!(refs.stash[0].message.contains("half done"));

    // reset --hard HEAD~2: main moved back, two commits off it.
    git(&["reset", "-q", "--hard", "HEAD~2"]);
    let lost = lost_since(&store, &before);
    assert_eq!(lost.len(), 1, "{lost:?}");
    assert_eq!(
        lost[0].describe(),
        format!(
            "main moved from {} to {}, 2 commits off it",
            refs::short(&main),
            refs::short(&git(&["rev-parse", "main"]))
        )
    );
    let said = refs::bring_back(s.folder(), &lost[0]).unwrap();
    let name = format!("main-before-{}", refs::short(&main));
    assert_eq!(
        said,
        format!("Made branch {name} at {}", refs::short(&main))
    );
    assert_eq!(git(&["rev-parse", &name]), main);
    // main itself stays where the agent left it, and so does the checkout.
    assert_ne!(git(&["rev-parse", "main"]), main);
    assert_eq!(git(&["rev-parse", "--abbrev-ref", "HEAD"]), "main");
    // Its row goes, and a second click makes nothing and moves nothing.
    assert!(lost_since(&store, &before).is_empty());
    assert_eq!(
        refs::bring_back(s.folder(), &lost[0]).unwrap(),
        format!("Branch {name} is at {} already", refs::short(&main))
    );
    assert_eq!(git(&["rev-parse", &name]), main);
    // With the name taken by another commit, git refuses it.
    git(&["branch", "-qf", &name, "HEAD"]);
    assert!(refs::bring_back(s.folder(), &lost[0]).is_err());
    git(&["branch", "-qf", &name, &main]);

    // branch -D feature.
    let before = take(&store);
    git(&["branch", "-qD", "feature"]);
    let lost = lost_since(&store, &before);
    assert!(
        matches!(&lost[..], [refs::RefChange::Deleted { branch, at }] if branch == "feature" && *at == main),
        "{lost:?}"
    );
    refs::bring_back(s.folder(), &lost[0]).unwrap();
    assert_eq!(
        git(&[
            "rev-parse",
            &format!("feature-before-{}", refs::short(&main))
        ]),
        main
    );
    // Its row goes too, though feature itself is still gone.
    assert!(lost_since(&store, &before).is_empty());

    // stash drop.
    let before = take(&store);
    git(&["stash", "drop", "-q"]);
    assert_eq!(git(&["stash", "list"]), "");
    let lost = lost_since(&store, &before);
    assert!(
        matches!(&lost[..], [refs::RefChange::Dropped(s)] if s.commit == stash),
        "{lost:?}"
    );
    assert!(
        lost[0].describe().contains("half done"),
        "{}",
        lost[0].describe()
    );
    refs::bring_back(s.folder(), &lost[0]).unwrap();
    assert_eq!(git(&["rev-parse", "stash@{0}"]), stash);
    assert!(git(&["stash", "list"]).contains("half done"));
    // Its row goes, and a second click stores it no second time.
    assert!(lost_since(&store, &before).is_empty());
    refs::bring_back(s.folder(), &lost[0]).unwrap();
    assert_eq!(git(&["stash", "list"]).lines().count(), 1);

    // A rebase that dropped a commit: main is rewritten without a.md's,
    // and b.md's is made again on top, so both old commits are off it.
    for file in ["a.md", "b.md"] {
        write(s.folder(), file, b"x\n");
        git(&["add", "-A"]);
        git(&["commit", "-qm", file]);
    }
    let before = take(&store);
    git(&["rebase", "-q", "--onto", "HEAD~2", "HEAD~1"]);
    let lost = lost_since(&store, &before);
    assert!(
        matches!(&lost[..], [refs::RefChange::Moved { branch, lost: 2, .. }] if branch == "main"),
        "{lost:?}"
    );
    // Work that only added commits is no loss.
    let before = take(&store);
    write(s.folder(), "more.md", b"more\n");
    git(&["add", "-A"]);
    git(&["commit", "-qm", "more"]);
    assert_eq!(lost_since(&store, &before), Vec::new());
}

#[test]
fn a_branch_deleted_with_no_file_changed_is_still_a_new_copy() {
    let s = Setup::new();
    let Some(git) = refs_repo(&s) else {
        return;
    };
    let store = s.store();
    let options = Options::default();
    let first = store.take(label(Why::StillWorking), &options).unwrap();
    git(&["branch", "-qD", "feature"]);
    let second = store.take(label(Why::StillWorking), &options).unwrap();
    assert!(matches!(second, Taken::New(_)));
    assert_eq!(second.snapshot().root, first.snapshot().root);
    assert!(
        !second
            .snapshot()
            .refs
            .as_ref()
            .unwrap()
            .branches
            .contains_key("feature")
    );
    // Nothing moved since: no new copy.
    let third = store.take(label(Why::StillWorking), &options).unwrap();
    assert!(matches!(third, Taken::Unchanged(_)));
}

#[test]
fn refs_are_read_from_packed_refs_loose_refs_and_the_stash_log() {
    let dir = tempfile::tempdir().unwrap();
    let git = dir.path().join(".git");
    let a = "a".repeat(40);
    let b = "b".repeat(40);
    let c = "c".repeat(40);
    fs::create_dir_all(git.join("refs/heads/fix")).unwrap();
    fs::create_dir_all(git.join("logs/refs")).unwrap();
    fs::write(git.join("HEAD"), "ref: refs/heads/main\n").unwrap();
    fs::write(
        git.join("packed-refs"),
        format!("# pack-refs with: peeled\n{a} refs/heads/main\n{a} refs/heads/old\n{a} refs/tags/v1\n^{b}\n"),
    )
    .unwrap();
    fs::write(git.join("refs/heads/main"), format!("{b}\n")).unwrap();
    fs::write(git.join("refs/heads/fix/login"), format!("{c}\n")).unwrap();
    fs::write(
        git.join("logs/refs/stash"),
        format!(
            "{} {a} t <t@t> 1 +0000\tOn main: one\n{a} {b} t <t@t> 2 +0000\tOn main: two\n",
            "0".repeat(40)
        ),
    )
    .unwrap();
    let refs = refs::read(dir.path()).unwrap();
    let branches: Vec<(&str, &str)> = refs
        .branches
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    assert_eq!(
        branches,
        vec![
            ("fix/login", c.as_str()),
            ("main", b.as_str()),
            ("old", a.as_str())
        ]
    );
    let stash: Vec<&str> = refs.stash.iter().map(|s| s.message.as_str()).collect();
    assert_eq!(stash, vec!["On main: two", "On main: one"]);
    // Outside a repository there are none, and a reftable isn't read.
    assert!(refs::read(tempfile::tempdir().unwrap().path()).is_none());
    fs::create_dir_all(git.join("reftable")).unwrap();
    assert!(refs::read(dir.path()).is_none());
    // A record from before refs were kept loads with none.
    let old = r#"{"version":1,"id":"x","at":1,"why":"working","root":"r","content":"c","files":0,"bytes":0}"#;
    assert_eq!(serde_json::from_str::<Snapshot>(old).unwrap().refs, None);
}

#[test]
fn nested_repos_worktrees_and_plain_folders_are_covered() {
    let s = Setup::new();
    let f = s.folder();
    write(f, "top.txt", b"top");
    write(f, "vendor/lib/.git/HEAD", b"ref");
    write(f, "vendor/lib/.gitignore", b"*.tmp\n");
    write(f, "vendor/lib/code.c", b"int x;");
    write(
        f,
        "vendor/lib/scratch.tmp",
        b"ignored inside the nested repo",
    );
    // A worktree's .git is a file naming its main checkout; it is kept.
    write(f, "wt/.git", b"gitdir: /elsewhere/.git/worktrees/wt\n");
    write(f, "wt/file.txt", b"wt");
    let store = s.store();
    let snapshot = take(&store);
    let names: Vec<String> = store.files(&snapshot).unwrap().into_keys().collect();
    assert_eq!(
        names,
        [
            "top.txt",
            "vendor/lib/.gitignore",
            "vendor/lib/code.c",
            "wt/.git",
            "wt/file.txt"
        ]
    );
}

#[test]
fn a_repo_around_the_folder_ignoring_everything_stops_at_the_folders_own_repo() {
    // A home folder kept in git with "*" in its .gitignore, as dotfile
    // setups do, around a project that is a repo of its own.
    let s = Setup::new();
    let home = s.folder();
    write(home, ".gitignore", b"*\n");
    fs::create_dir_all(home.join(".git")).unwrap();
    let project = home.join("Coding/api");
    write(&project, ".git/HEAD", b"ref");
    write(&project, "main.rs", b"fn main() {}");
    let store = Store::open(s.state.path(), &project).unwrap();
    let snapshot = take(&store);
    let names: Vec<String> = store.files(&snapshot).unwrap().into_keys().collect();
    assert_eq!(names, ["main.rs"]);
    // The clear button empties the store under an open one, which then
    // starts again.
    clear_all(s.state.path()).unwrap();
    assert!(store.list().is_empty());
    write(&project, "main.rs", b"fn main() { again(); }");
    assert!(matches!(
        store
            .take(label(Why::Working), &Options::default())
            .unwrap(),
        Taken::New(_)
    ));
    assert_eq!(store.list().len(), 1);
}

#[test]
fn clearing_the_copies_waits_for_a_restore_running_now() {
    let s = Setup::new();
    project(&s);
    let store = s.store();
    take(&store);
    // A restore (or a snapshot) holds the lock: its own copy is what it
    // needs to finish, roll back or be undone.
    let running = store.lock().unwrap();
    let state = s.state.path().to_path_buf();
    let clearing = std::thread::spawn(move || clear_all(&state));
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(store.list().len(), 1);
    check_store(&store);
    drop(running);
    clearing.join().unwrap().unwrap();
    assert!(store.list().is_empty());
    assert_eq!(total_size(s.state.path()), 0);
    // And the store starts again under the same lock.
    take(&store);
    assert_eq!(store.list().len(), 1);
    check_store(&store);
}

#[test]
fn a_folder_inside_a_repo_follows_its_rules_and_a_nested_repo_its_own() {
    let s = Setup::new();
    let top = s.folder();
    write(top, ".git/HEAD", b"ref");
    write(top, ".git/info/exclude", b"*.secret\n");
    write(top, ".gitignore", b"target/\n*.c\n");
    let desktop = top.join("desktop");
    write(&desktop, "src/main.rs", b"fn main() {}");
    write(&desktop, "target/debug/app", b"build output");
    write(&desktop, "key.secret", b"excluded");
    let store = Store::open(s.state.path(), &desktop).unwrap();
    let snapshot = take(&store);
    let names: Vec<String> = store.files(&snapshot).unwrap().into_keys().collect();
    assert_eq!(names, ["src/main.rs"]);
    // A repository of its own inside: git keeps its files by its own rules,
    // and so does kennel, from the top.
    write(top, "vendor/lib/.git/HEAD", b"ref");
    write(top, "vendor/lib/code.c", b"int x;");
    let store = Store::open(s.state.path(), top).unwrap();
    let snapshot = take(&store);
    let names: Vec<String> = store.files(&snapshot).unwrap().into_keys().collect();
    assert!(
        names.contains(&"desktop/src/main.rs".to_string()),
        "{names:?}"
    );
    assert!(!names.iter().any(|n| n.contains("target")), "{names:?}");
    assert!(
        names.contains(&"vendor/lib/code.c".to_string()),
        "{names:?}"
    );
    // And the top's own .c files stay out.
    write(top, "old.c", b"int y;");
    let snapshot = take(&store);
    let names: Vec<String> = store.files(&snapshot).unwrap().into_keys().collect();
    assert!(!names.contains(&"old.c".to_string()), "{names:?}");
}

// A small random number generator, so the property test replays the same
// steps from the same seed.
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

    fn bytes(&mut self) -> Vec<u8> {
        let len = self.below(40);
        (0..len).map(|_| self.next() as u8).collect()
    }
}

const NAMES: [&str; 9] = [
    "a", "b.txt", "d/e", "d/f", "g/h/i", "spa ce", "ünï", "d/deep/x", "bin.dat",
];

// Random edits, deletes, permission changes, links, snapshots, restores and
// undos, checking after every restore that it did what its plan said and
// that every file that was on disk just before it can still be had: on
// disk, or from the snapshot the restore took first.
#[test]
fn no_content_is_ever_lost() {
    for seed in 1..=12u64 {
        replay(
            seed.wrapping_mul(0x9e37_79b9_7f4a_7c15),
            120,
            &Setup::new(),
            &NAMES,
        );
    }
}

fn replay(seed: u64, steps: usize, s: &Setup, names: &[&str]) {
    let f = s.folder();
    let store = s.store();
    let options = Options::default();
    let mut rng = Rng(seed);
    let mut snapshots: Vec<(String, BTreeMap<String, Thing>)> = Vec::new();
    let mut undos: Vec<Restored> = Vec::new();
    // What a snapshot would keep now, by the rules as they are: only those
    // a restore may remove.
    let listed = |store: &Store| {
        walk::walk(f, &options, None, &mut Keep::List, &store.root)
            .unwrap()
            .files
    };
    for step in 0..steps {
        let name = names[rng.below(names.len())];
        let full = walk::join(f, name);
        match rng.below(11) {
            // The agent has git ignore a file or a folder, or nothing.
            10 => {
                let line = match rng.below(3) {
                    0 => String::new(),
                    1 => format!("{}\n", name.split('/').next().unwrap()),
                    _ => format!("{name}\n"),
                };
                write(f, ".gitignore", line.as_bytes());
            }
            0..=2 => {
                let parent = full.parent().unwrap();
                if fs::symlink_metadata(parent).is_ok_and(|m| !m.is_dir()) {
                    continue;
                }
                if fs::symlink_metadata(&full).is_ok_and(|m| m.file_type().is_symlink()) {
                    fs::remove_file(&full).unwrap();
                }
                write(f, name, &rng.bytes());
            }
            3 => {
                let _ = fs::remove_file(&full);
            }
            4 => {
                let _ = fs::remove_dir_all(f.join("d"));
            }
            5 => {
                if full.is_file() {
                    platform::set_file_mode(&full, 0o444).unwrap();
                }
            }
            6 => {
                if fs::symlink_metadata(&full).is_err() && full.parent().unwrap().is_dir() {
                    platform::make_link(Path::new("b.txt"), &full).unwrap();
                }
            }
            7 => {
                let taken = store.take(label(Why::Working), &options).unwrap();
                let id = taken.snapshot().id.clone();
                // What it kept, which leaves out what git ignores.
                let state = disk_of(&store, &id);
                snapshots.retain(|(i, _)| *i != id);
                snapshots.push((id, state));
                check_timeline(&store, step);
            }
            8 if !snapshots.is_empty() => {
                let (id, then) = snapshots[rng.below(snapshots.len())].clone();
                let pick = if rng.below(2) == 0 {
                    Pick::All
                } else {
                    let names: Vec<String> = (0..1 + rng.below(3))
                        .map(|_| {
                            let n = names[rng.below(names.len())];
                            if rng.below(3) == 0 {
                                n.split('/').next().unwrap().to_string()
                            } else {
                                n.to_string()
                            }
                        })
                        .collect();
                    Pick::Paths(names)
                };
                let remove = rng.below(2) == 0;
                let before = disk(f);
                let removable = listed(&store);
                let plan = store.plan(&id, &pick, remove, &options).unwrap();
                let done = store.restore(&plan, label(Why::Other), &options).unwrap();
                let then = Then {
                    files: &then,
                    removable: &removable,
                };
                check_restore(&store, f, &before, then, &pick, remove, &plan, &done, step);
                if !done.touched.is_empty() {
                    undos.push(done);
                }
            }
            _ => {
                if let Some(done) = undos.pop() {
                    let before = disk(f);
                    let removable = listed(&store);
                    let (id, pick, remove) = done.undo();
                    let plan = store.plan(&id, &pick, remove, &options).unwrap();
                    let back = store.restore(&plan, label(Why::Other), &options).unwrap();
                    let then = Then {
                        files: &disk_of(&store, &id),
                        removable: &removable,
                    };
                    check_restore(&store, f, &before, then, &pick, remove, &plan, &back, step);
                }
            }
        }
    }
    check_store(&store);
}

// The timeline reads only the listings that differ from the folder; it
// says what comparing every file of every snapshot would.
fn check_timeline(store: &Store, step: usize) {
    let (moments, now) = store.timeline(&Options::default()).unwrap();
    for moment in &moments {
        let files = store.files(&moment.snapshot).unwrap();
        let mut every = diff(&files, &now);
        store.still_there(&mut every, &files, &now, &mut HashMap::new());
        let left_out = restore::Picked::left_out(&moment.snapshot);
        every.added.retain(|path| !left_out.has(path));
        assert_eq!(moment.since, every, "step {step}");
    }
}

// A snapshot's files as the tests compare them.
fn disk_of(store: &Store, id: &str) -> BTreeMap<String, Thing> {
    let snapshot = store.get(id).unwrap();
    store
        .files(&snapshot)
        .unwrap()
        .into_iter()
        .map(|(path, e)| {
            let thing = match e.kind {
                Kind::File => Thing::File(store.contents(&e).unwrap(), e.mode & 0o200 == 0),
                Kind::Link => Thing::Link(e.target.clone()),
            };
            (path, thing)
        })
        .collect()
}

// What a restore went back to: the files the snapshot kept, and the files
// there were just before that a snapshot would have kept, the only ones a
// restore may remove.
struct Then<'a> {
    files: &'a BTreeMap<String, Thing>,
    removable: &'a Files,
}

#[allow(clippy::too_many_arguments)]
fn check_restore(
    store: &Store,
    f: &Path,
    before: &BTreeMap<String, Thing>,
    then: Then,
    pick: &Pick,
    remove: bool,
    plan: &Plan,
    done: &Restored,
    step: usize,
) {
    let after = disk(f);
    let blocked: Vec<&String> = plan.blocked.iter().map(|b| &b.0).collect();
    let blocked_under = |p: &str| {
        blocked
            .iter()
            .any(|b| p == *b || p.starts_with(&format!("{b}/")))
    };
    // Picked paths are as the snapshot had them; the rest is as it was.
    for (path, thing) in then.files.iter().filter(|(p, _)| pick.has(p)) {
        if blocked_under(path) {
            continue;
        }
        assert_eq!(
            after.get(path),
            Some(thing),
            "step {step}: {path} not restored: {pick:?} {remove} {:?} before {:?} after {:?}",
            plan.changes,
            before.keys().collect::<Vec<_>>(),
            after.keys().collect::<Vec<_>>()
        );
    }
    for (path, thing) in &after {
        if pick.has(path) && !blocked_under(path) {
            if !then.files.contains_key(path) {
                let gone = remove && then.removable.contains_key(path);
                assert!(!gone, "step {step}: {path} should have gone");
                assert_eq!(before.get(path), Some(thing), "step {step}: {path} changed");
            }
        } else if !plan
            .changes
            .iter()
            .any(|c| c.kind == ChangeKind::Clear && c.path == *path)
        {
            assert_eq!(
                before.get(path),
                Some(thing),
                "step {step}: {path} outside the pick"
            );
        }
    }
    // Nothing that was there before is lost.
    if done.touched.is_empty() {
        assert_eq!(
            &after, before,
            "step {step}: an empty restore changed something"
        );
        return;
    }
    let kept = disk_of(store, &done.before);
    for (path, thing) in before {
        let safe = after.get(path) == Some(thing) || kept.get(path) == Some(thing);
        assert!(safe, "step {step}: lost {path}");
    }
}

// Kill tests: a child process snapshots or restores in a loop and is killed
// at a random moment, many times; the store must open and read whole every
// time, and the project must be untouched or, once `finish` ran, fully
// restored.
const CHILD: &str = "KENNEL_SNAPSHOT_CHILD";

#[test]
fn child_at_work() {
    let Ok(work) = std::env::var(CHILD) else {
        return;
    };
    let mut parts = work.splitn(5, '\n');
    let (what, state, folder) = (
        parts.next().unwrap(),
        parts.next().unwrap(),
        parts.next().unwrap(),
    );
    let store = Store::open(Path::new(state), Path::new(folder)).unwrap();
    let options = Options::default();
    match what {
        "snapshot" => loop {
            let _ = store.take(label(Why::Working), &options);
            // Something new to keep each time.
            let n = std::time::SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let _ = fs::write(Path::new(folder).join("tick"), n.to_string());
        },
        _ => {
            let id = parts.next().unwrap();
            let began = parts.next().unwrap();
            let plan = store.plan(id, &Pick::All, true, &options).unwrap();
            // Tells the test the restore is under way, and then that it is
            // over, so its kill lands in the restore, not in starting the
            // process.
            fs::write(began, b"").unwrap();
            store.restore(&plan, label(Why::Other), &options).unwrap();
            fs::write(format!("{began}.done"), b"").unwrap();
            std::thread::sleep(Duration::from_secs(60));
        }
    }
}

fn spawn_child(work: &str) -> std::process::Child {
    Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "snapshots::tests::child_at_work",
            "--nocapture",
            "--test-threads=1",
        ])
        .env(CHILD, work)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap()
}

fn big_project(f: &Path) {
    for i in 0..300 {
        let body: Vec<u8> = format!("file {i}\n").repeat(200 + i).into_bytes();
        write(f, &format!("src/m{}/f{i}.txt", i % 17), &body);
    }
}

#[test]
fn killed_in_the_middle_of_a_snapshot() {
    let s = Setup::new();
    big_project(s.folder());
    let mut rng = Rng(0x5eed);
    for _ in 0..12 {
        let work = format!(
            "snapshot\n{}\n{}",
            s.state.path().display(),
            s.folder().display()
        );
        let mut child = spawn_child(&work);
        std::thread::sleep(Duration::from_millis(20 + rng.below(400) as u64));
        child.kill().unwrap();
        child.wait().unwrap();
        let store = s.store();
        check_store(&store);
        // And it goes on working.
        store
            .take(label(Why::Working), &Options::default())
            .unwrap();
    }
    let store = s.store();
    assert!(!store.list().is_empty());
}

// How long after a restore begins a kill may land, at most. A restore of
// big_project takes 160 to 480 ms in a debug build on a Mac, so some kills
// come before its journal, some in the middle and some after.
const KILL_WITHIN: usize = 400;

// Waits for something a child process does, or fails the test.
fn wait_for(done: impl Fn() -> bool, never: &str) {
    let until = Instant::now() + Duration::from_secs(60);
    while !done() {
        assert!(Instant::now() < until, "{never}");
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn killed_in_the_middle_of_a_restore() {
    let mut rng = Rng(0xdead_beef);
    let mut finished = 0;
    let mut untouched = 0;
    let mut cut = 0;
    for round in 0..12 {
        let s = Setup::new();
        big_project(s.folder());
        let store = s.store();
        let snapshot = take(&store);
        let wanted = disk(s.folder());
        fs::remove_dir_all(s.folder().join("src/m3")).unwrap();
        for i in 0..300 {
            let path = format!("src/m{}/f{i}.txt", i % 17);
            if i % 2 == 0 && s.folder().join(&path).exists() {
                write(s.folder(), &path, b"damage");
            }
        }
        write(s.folder(), "extra.txt", b"made by the agent");
        let damaged = disk(s.folder());
        let signals = tempfile::tempdir().unwrap();
        let began = signals.path().join("began");
        let work = format!(
            "restore\n{}\n{}\n{}\n{}",
            s.state.path().display(),
            s.folder().display(),
            snapshot.id,
            began.display()
        );
        let mut child = spawn_child(&work);
        wait_for(|| began.exists(), "the restore never began");
        // Every other time, once its journal is written: from there on a
        // kill must leave a restore that `finish` completes. However slow
        // the machine, some kills land there.
        if round % 2 == 1 {
            let done = signals.path().join("began.done");
            let written = || store.pending().is_some() || done.exists();
            wait_for(written, "the restore wrote no journal");
            std::thread::sleep(Duration::from_millis(rng.below(20) as u64));
        } else {
            std::thread::sleep(Duration::from_millis(rng.below(KILL_WITHIN) as u64));
        }
        child.kill().unwrap();
        child.wait().unwrap();
        let store = s.store();
        check_store(&store);
        let pending = store.pending().is_some();
        cut += usize::from(pending);
        store
            .finish(label(Why::Other), &Options::default())
            .unwrap();
        let now = disk(s.folder());
        if now == wanted {
            finished += 1;
        } else {
            assert!(!pending, "a finished restore left the project half done");
            assert_eq!(now, damaged, "the project is half restored");
            untouched += 1;
        }
        assert!(
            !now.keys().any(|p| p.contains(".kennel-restore-")),
            "a temporary file was left"
        );
    }
    // Both ends were hit, or the timing never cut one short.
    assert!(finished > 0, "{finished} {untouched} {cut}");
}

// Not a test: how long a snapshot of a real folder takes and what it
// stores. KENNEL_SNAPSHOT_BENCH=/some/project cargo test --release -p kennel
// snapshot_bench -- --ignored --nocapture. Only reads the folder; the store
// goes to KENNEL_SNAPSHOT_BENCH_STORE or a temporary folder.
#[test]
#[ignore]
fn snapshot_bench() {
    let folder = std::env::var("KENNEL_SNAPSHOT_BENCH").unwrap();
    let temp = tempfile::tempdir().unwrap();
    let state = std::env::var("KENNEL_SNAPSHOT_BENCH_STORE")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| temp.path().to_path_buf());
    let store = Store::open(&state, Path::new(&folder)).unwrap();
    let options = Options::default();
    let started = Instant::now();
    let first = store.take(label(Why::Started), &options).unwrap();
    let first_time = started.elapsed();
    let snapshot = first.snapshot().clone();
    let size = store.usage();
    let started = Instant::now();
    let again = store.take(label(Why::Working), &options).unwrap();
    let again_time = started.elapsed();
    let started = Instant::now();
    let current = store.current(&options).unwrap();
    let current_time = started.elapsed();
    let started = Instant::now();
    let plan = store
        .plan(&snapshot.id, &Pick::All, true, &options)
        .unwrap();
    let plan_time = started.elapsed();
    println!(
        "files {} bytes {} skipped {} | first {:?} store {} | again {:?} ({}) | current {:?} ({} files) | plan {:?} ({} changes)",
        snapshot.files,
        snapshot.bytes,
        snapshot.skipped.len(),
        first_time,
        size,
        again_time,
        if matches!(again, Taken::New(_)) {
            "new"
        } else {
            "unchanged"
        },
        current_time,
        current.files.len(),
        plan_time,
        plan.changes.len(),
    );
    for skipped in snapshot.skipped.iter().take(10) {
        println!(
            "skipped {:?} {} {}",
            skipped.why, skipped.path, skipped.size
        );
    }
}

// A full disk, for real: KENNEL_FULL_DISK names a folder on a tiny file
// system of its own (a 1 MB tmpfs mounted for the run, see TESTING.md). The
// snapshot fails with "the disk is full", the store still opens, the
// project is never touched, and a restore that can't keep its copy first
// changes nothing.
#[test]
#[ignore]
fn timeline_bench() {
    // Not a test: how long the timeline takes with many copies of a big
    // folder. KENNEL_TIMELINE_BENCH names a throwaway folder, which it
    // changes; the store goes to KENNEL_SNAPSHOT_BENCH_STORE.
    let folder = std::path::PathBuf::from(std::env::var("KENNEL_TIMELINE_BENCH").unwrap());
    let state = std::env::var("KENNEL_SNAPSHOT_BENCH_STORE").unwrap();
    let copies: usize =
        std::env::var("KENNEL_TIMELINE_BENCH_COPIES").map_or(60, |n| n.parse().unwrap());
    let store = Store::open(Path::new(&state), &folder).unwrap();
    let options = Options::default();
    let started = Instant::now();
    take(&store);
    let first = started.elapsed();
    let files: Vec<String> = store.current(&options).unwrap().files.into_keys().collect();
    let started = Instant::now();
    for i in 0..copies {
        for j in 0..10 {
            let path = &files[(i * 10 + j) * 7919 % files.len()];
            write(&folder, path, format!("edit {i} {j}\n").as_bytes());
        }
        store.take(label(Why::StillWorking), &options).unwrap();
    }
    let each = started.elapsed() / copies.max(1) as u32;
    let started = Instant::now();
    let (moments, now) = store.timeline(&options).unwrap();
    let timeline = started.elapsed();
    let peak = fs::read_to_string("/proc/self/status").ok().and_then(|s| {
        let line = s.lines().find(|l| l.starts_with("VmHWM:"))?;
        Some(line.split_whitespace().nth(1)?.parse::<u64>().ok()? / 1024)
    });
    println!(
        "{} files | first copy {first:?} | {} copies, {each:?} each | timeline of {} {timeline:?} | store {} MB | peak memory {peak:?} MB",
        now.len(),
        copies,
        moments.len(),
        store.usage() / 1_048_576
    );
}

#[test]
#[ignore]
fn case_blind_disk() {
    let blind = std::path::PathBuf::from(std::env::var("KENNEL_CASE_BLIND").unwrap());
    let s = Setup::on(&blind);
    let f = s.folder();
    write(f, "Probe", b"");
    assert!(f.join("probe").exists(), "this disk tells case apart");
    fs::remove_file(f.join("Probe")).unwrap();
    let options = Options::default();
    write(f, "Readme.md", b"old");
    write(f, "src/Main.rs", b"fn main() {}");
    let store = s.store();
    let first = take(&store);
    let names = |f: &Path| disk(f).into_keys().collect::<Vec<_>>();
    // Linux takes a rename to the same name in another case for no change
    // at all, where macOS and Windows rename it: by way of another name.
    let recase = |from: &str, to: &str| {
        fs::rename(f.join(from), f.join("recasing")).unwrap();
        fs::rename(f.join("recasing"), f.join(to)).unwrap();
    };

    // Renamed only in case, and changed: one file comes back under its old
    // name, nothing is removed as new, and undo puts the new name back.
    recase("Readme.md", "README.md");
    write(f, "README.md", b"new");
    let since = |store: &Store| store.timeline(&options).unwrap().0.pop().unwrap().since;
    assert_eq!(
        since(&store),
        Diff {
            changed: vec!["Readme.md".into()],
            ..Diff::default()
        }
    );
    let plan = store.plan(&first.id, &Pick::All, true, &options).unwrap();
    assert_eq!(
        plan.changes,
        [Change {
            path: "Readme.md".into(),
            kind: ChangeKind::Restore,
            now: Some("README.md".into())
        }]
    );
    let done = restore(&store, &first.id, Pick::All, true);
    assert_eq!(names(f), ["Readme.md", "src/Main.rs"]);
    assert_eq!(fs::read(f.join("Readme.md")).unwrap(), b"old");
    undo(&store, &done);
    assert_eq!(names(f), ["README.md", "src/Main.rs"]);
    assert_eq!(fs::read(f.join("README.md")).unwrap(), b"new");

    // Only renamed in case: the same.
    write(f, "README.md", b"old");
    let done = restore(&store, &first.id, Pick::All, true);
    assert_eq!(names(f), ["Readme.md", "src/Main.rs"]);
    undo(&store, &done);
    assert_eq!(names(f), ["README.md", "src/Main.rs"]);

    // A folder renamed in case is no change the timeline shows, and a
    // restore leaves nothing it would do again.
    restore(&store, &first.id, Pick::All, true);
    assert!(since(&store).is_empty(), "{:?}", since(&store));
    recase("src", "SRC");
    assert!(since(&store).is_empty(), "{:?}", since(&store));
    restore(&store, &first.id, Pick::All, true);
    let again = store.plan(&first.id, &Pick::All, true, &options).unwrap();
    assert!(again.changes.is_empty(), "{:?}", again.changes);
    assert_eq!(fs::read(f.join("src/Main.rs")).unwrap(), b"fn main() {}");
    check_store(&store);

    // "Undo this turn" never takes a file you wrote since under a name the
    // disk takes for one the turn changed.
    undo_this_turn_on_a_disk_that_ignores_case(&Setup::on(&blind));
    undo_this_turn_on_a_disk_that_matches_unicode_forms(&Setup::on(&blind));
    undo_this_turn_with_a_file_in_the_way_in_another_case(&Setup::on(&blind));

    // And the random edits, restores and undos, with names that differ only
    // in case.
    const CASES: [&str; 10] = [
        "a", "A", "b.txt", "B.TXT", "d/e", "d/E", "g/h/i", "g/h/I", "spa ce", "Spa Ce",
    ];
    for seed in 1..=16u64 {
        replay(
            seed.wrapping_mul(0x9e37_79b9_7f4a_7c15),
            120,
            &Setup::on(&blind),
            &CASES,
        );
    }
}

#[test]
#[ignore]
fn full_disk() {
    let tiny = std::path::PathBuf::from(std::env::var("KENNEL_FULL_DISK").unwrap());
    let project = tempfile::tempdir().unwrap();
    let f = project.path();
    let mut rng = Rng(42);
    for i in 0..30 {
        let bytes: Vec<u8> = (0..100_000).map(|_| rng.next() as u8).collect();
        write(f, &format!("data/{i}.bin"), &bytes);
    }
    let before = disk(f);
    let store = Store::open(&tiny, f).unwrap();
    // A disk this small is under the free room the copies leave, which
    // stops them before they start; here they start and the disk fills.
    let filling = Options {
        min_free: 0,
        ..Options::default()
    };
    let low = store.take(label(Why::Started), &Options::default());
    assert!(matches!(low, Err(Error::LowDisk(_))));
    let err = store.take(label(Why::Started), &filling).err().unwrap();
    assert!(matches!(err, Error::Full), "{err}");
    assert_eq!(disk(f), before);
    let store = Store::open(&tiny, f).unwrap();
    assert!(store.list().is_empty());
    // Room for a small project's copy, then the disk fills up.
    let small = tempfile::tempdir().unwrap();
    write(small.path(), "a.txt", b"precious");
    let store = Store::open(&tiny, small.path()).unwrap();
    store.prune(&Options::default()).unwrap();
    let kept = store
        .take(label(Why::Working), &filling)
        .unwrap()
        .snapshot()
        .clone();
    let filler = tiny.join("filler");
    let mut file = fs::File::create(&filler).unwrap();
    while std::io::Write::write_all(&mut file, &[0u8; 4096]).is_ok() {}
    drop(file);
    write(
        small.path(),
        "a.txt",
        b"damaged by an agent, with more bytes than fit",
    );
    let damaged = disk(small.path());
    let options = Options::default();
    let plan = store.plan(&kept.id, &Pick::All, false, &options).unwrap();
    let err = store
        .restore(&plan, label(Why::Other), &options)
        .err()
        .unwrap();
    assert!(matches!(err, Error::Full), "{err}");
    assert_eq!(disk(small.path()), damaged);
    fs::remove_file(&filler).unwrap();
    restore(&store, &kept.id, Pick::All, false);
    assert_eq!(fs::read(small.path().join("a.txt")).unwrap(), b"precious");
    check_store(&store);
}

// Not a test either: restores the oldest snapshot of a folder the bench
// above kept, with removal, and says how long the preview and the restore
// took. Only for a throwaway folder: it writes to it.
#[test]
#[ignore]
fn restore_bench() {
    let folder = std::env::var("KENNEL_RESTORE_BENCH").unwrap();
    let state = std::env::var("KENNEL_SNAPSHOT_BENCH_STORE").unwrap();
    let store = Store::open(Path::new(&state), Path::new(&folder)).unwrap();
    let options = Options::default();
    let oldest = store.list().pop().unwrap();
    let started = Instant::now();
    let plan = store.plan(&oldest.id, &Pick::All, true, &options).unwrap();
    let plan_time = started.elapsed();
    let started = Instant::now();
    let done = store.restore(&plan, label(Why::Other), &options).unwrap();
    let restore_time = started.elapsed();
    println!(
        "plan {plan_time:?} ({} changes) | restore {restore_time:?} | restored {} recreated {} removed {} | store {}",
        plan.changes.len(),
        done.restored,
        done.recreated,
        done.removed,
        store.usage()
    );
    if std::env::var("KENNEL_RESTORE_BENCH_UNDO").is_ok() {
        let started = Instant::now();
        let undone = undo(&store, &done);
        println!(
            "undo {:?} | restored {} recreated {} removed {}",
            started.elapsed(),
            undone.restored,
            undone.recreated,
            undone.removed
        );
    }
}

// A copy for one session's turn: `who` names the session and the tab.
fn turn_label(who: &str, why: Why) -> Label {
    Label {
        why,
        tab: Some(format!("tab {who}")),
        agent: Some("claude".into()),
        session: Some(format!("session {who}")),
        late: false,
        command: None,
    }
}

fn take_for(store: &Store, who: &str, why: Why) -> Snapshot {
    store
        .take(turn_label(who, why), &Options::default())
        .unwrap()
        .snapshot()
        .clone()
}

#[test]
fn undo_this_turn_takes_back_only_the_turn_and_keeps_what_changed_since() {
    let s = Setup::new();
    let f = s.folder();
    project(&s);
    let store = s.store();
    let options = Options::default();
    let start = take_for(&store, "A", Why::Working);
    write(f, "src/main.rs", b"fn main() { turn(); }\n");
    write(f, "src/turn.rs", b"pub fn turn() {}\n");
    write(f, "README.md", b"# api, by the turn\n");
    fs::remove_file(f.join("notes/with space.txt")).unwrap();
    let end = take_for(&store, "A", Why::TurnEnded);
    assert_eq!(store.turn_start(&end).unwrap().id, start.id);
    let turn = store.turn_diff(&start, &end).unwrap();
    assert_eq!(
        (turn.changed.len(), turn.added.len(), turn.deleted.len()),
        (2, 1, 1)
    );
    // After the turn you edit README.md yourself and another file the turn
    // never touched.
    write(f, "README.md", b"# api, by you\n");
    write(f, "src/lib/util.rs", b"pub fn util() { yours(); }\n");
    let before = disk(f);
    let planned = store.turn_plan(&start.id, &end.id, &options).unwrap();
    assert_eq!(planned.changed_since, vec!["README.md".to_string()]);
    assert!(
        planned
            .plan
            .blocked
            .contains(&("README.md".to_string(), CHANGED_SINCE.to_string()))
    );
    let done = store
        .restore(&planned.plan, label(Why::BeforeRestore), &options)
        .unwrap();
    let after = disk(f);
    assert_eq!(
        after["src/main.rs"],
        Thing::File(b"fn main() {}\n".to_vec(), false)
    );
    assert!(!after.contains_key("src/turn.rs"));
    assert!(after.contains_key("notes/with space.txt"));
    assert_eq!(after["README.md"], before["README.md"]);
    assert_eq!(after["src/lib/util.rs"], before["src/lib/util.rs"]);
    // And undoing that puts the folder back as it was just before.
    undo(&store, &done);
    assert_eq!(disk(f), before);
    check_store(&store);
}

// A turn that turned the file `a` into a folder of that name: a file you
// wrote in that folder since was never the turn's, so "Undo this turn"
// leaves it, and `a` with it, and still takes back the turn's own `a/x`.
#[test]
fn undo_this_turn_keeps_a_file_you_wrote_in_a_folder_the_turn_made_of_a_file() {
    let s = Setup::new();
    let f = s.folder();
    project(&s);
    let store = s.store();
    let options = Options::default();
    write(f, "a", b"a file, before the turn");
    let start = take_for(&store, "A", Why::Working);
    fs::remove_file(f.join("a")).unwrap();
    write(f, "a/x", b"the turn's");
    let end = take_for(&store, "A", Why::TurnEnded);
    write(f, "a/mine.txt", b"yours, after the turn");
    let before = disk(f);
    let planned = store.turn_plan(&start.id, &end.id, &options).unwrap();
    assert!(
        planned
            .plan
            .blocked
            .contains(&("a".to_string(), turns::IN_THE_WAY.to_string()))
    );
    assert!(planned.plan.changes.iter().all(|c| c.path == "a/x"));
    let done = store
        .restore(&planned.plan, label(Why::BeforeRestore), &options)
        .unwrap();
    let after = disk(f);
    assert_eq!(after["a/mine.txt"], before["a/mine.txt"]);
    assert!(!after.contains_key("a/x"));
    undo(&store, &done);
    assert_eq!(disk(f), before);
    check_store(&store);
}

// The other way round: the turn deleted the folder `a`, and you then wrote
// a file `a`. Putting back the turn's `a/x` would clear your file, so it is
// left out.
#[test]
fn undo_this_turn_keeps_a_file_you_wrote_where_the_turn_deleted_a_folder() {
    let s = Setup::new();
    let f = s.folder();
    project(&s);
    let store = s.store();
    let options = Options::default();
    write(f, "a/x", b"in a folder, before the turn");
    let start = take_for(&store, "A", Why::Working);
    fs::remove_dir_all(f.join("a")).unwrap();
    write(f, "b.txt", b"the turn's");
    let end = take_for(&store, "A", Why::TurnEnded);
    write(f, "a", b"yours, after the turn");
    let before = disk(f);
    let planned = store.turn_plan(&start.id, &end.id, &options).unwrap();
    assert!(
        planned
            .plan
            .blocked
            .contains(&("a/x".to_string(), turns::IN_THE_WAY.to_string()))
    );
    let done = store
        .restore(&planned.plan, label(Why::BeforeRestore), &options)
        .unwrap();
    let after = disk(f);
    assert_eq!(after["a"], before["a"]);
    assert!(!after.contains_key("b.txt"));
    undo(&store, &done);
    assert_eq!(disk(f), before);
    check_store(&store);
}

#[test]
fn each_session_has_its_own_turn_copies_though_the_files_are_the_same() {
    let s = Setup::new();
    project(&s);
    let store = s.store();
    let a = take_for(&store, "A", Why::Working);
    let b = take_for(&store, "B", Why::Working);
    assert_ne!(a.id, b.id);
    let b_end = take_for(&store, "B", Why::TurnEnded);
    let a_end = take_for(&store, "A", Why::TurnEnded);
    assert_ne!(b_end.id, a_end.id);
    assert_eq!(store.turn_start(&a_end).unwrap().id, a.id);
    assert_eq!(store.turn_start(&b_end).unwrap().id, b.id);
    // The same session ending again with nothing changed adds nothing, and
    // a turn whose first copy is missing has no start.
    let again = store.take(turn_label("A", Why::TurnEnded), &Options::default());
    assert!(matches!(again.unwrap(), Taken::Unchanged(s) if s.id == a_end.id));
    write(s.folder(), "x", b"x");
    let c_end = take_for(&store, "C", Why::TurnEnded);
    assert_eq!(store.turn_start(&c_end).err(), Some(turns::START_GONE));
}

// A turn whose first copy began after its agent was at work (it waited
// behind another copy) may hold some of the turn's edits already: its
// receipt would leave them out and its undo leave them in place, so it has
// neither, and says why.
#[test]
fn a_turn_whose_first_copy_was_late_has_no_start() {
    let s = Setup::new();
    project(&s);
    let store = s.store();
    write(s.folder(), "early.txt", b"made before the late copy began");
    let late = Label {
        late: true,
        ..turn_label("A", Why::Working)
    };
    store.take(late, &Options::default()).unwrap();
    write(s.folder(), "x", b"x");
    let end = take_for(&store, "A", Why::TurnEnded);
    assert_eq!(store.turn_start(&end).err(), Some(turns::LATE_START));
    // A turn of another session, with its first copy on time, is untouched.
    let b = take_for(&store, "B", Why::Working);
    write(s.folder(), "y", b"y");
    let b_end = take_for(&store, "B", Why::TurnEnded);
    assert_eq!(store.turn_start(&b_end).unwrap().id, b.id);
    // A first copy that began on time but read a file the agent changed
    // after it began (stood in for by a time ahead of now) has no start
    // either.
    let path = s.folder().join("slow.txt");
    write(
        s.folder(),
        "slow.txt",
        b"changed while the copy read the folder",
    );
    let ahead = std::time::SystemTime::now() + std::time::Duration::from_secs(3600);
    let file = fs::File::options().write(true).open(&path).unwrap();
    file.set_modified(ahead).unwrap();
    drop(file);
    take_for(&store, "C", Why::Working);
    write(s.folder(), "z", b"z");
    let c_end = take_for(&store, "C", Why::TurnEnded);
    assert_eq!(store.turn_start(&c_end).err(), Some(turns::SLOW_START));
}

// A tab's copy from when it started or woke can be hours older than its
// turn. With another session's copy in between, what was done before that
// one (by you, or another tab) was not this turn's: neither the receipt nor
// "Undo this turn" may count it, so the turn has no start.
#[test]
fn a_turn_never_goes_back_past_another_session_s_copy_to_its_tab_s_start() {
    let s = Setup::new();
    let f = s.folder();
    project(&s);
    let store = s.store();
    take_for(&store, "B", Why::Started);
    write(f, "yours.txt", b"written by hand, before any turn");
    take_for(&store, "A", Why::Working);
    write(f, "b.txt", b"the turn's");
    let end = take_for(&store, "B", Why::TurnEnded);
    assert_eq!(store.turn_start(&end).err(), Some(turns::START_GONE));
    // With nothing in between, the tab's start is the turn's.
    let s = Setup::new();
    project(&s);
    let store = s.store();
    let started = take_for(&store, "B", Why::Started);
    write(s.folder(), "b.txt", b"the turn's");
    let end = take_for(&store, "B", Why::TurnEnded);
    assert_eq!(store.turn_start(&end).unwrap().id, started.id);
}

// A first copy taken late, with the same files as another session's copy
// just before it, still keeps a record of its own, so its turn is refused
// as late rather than going back to an older start.
#[test]
fn a_late_first_copy_with_nothing_new_keeps_its_own_record() {
    let s = Setup::new();
    let f = s.folder();
    project(&s);
    let store = s.store();
    take_for(&store, "B", Why::Working);
    let b_end = take_for(&store, "B", Why::TurnEnded);
    write(f, "yours.txt", b"written by hand, between turns");
    take_for(&store, "A", Why::Working);
    let late = Label {
        late: true,
        ..turn_label("B", Why::Working)
    };
    let taken = store.take(late, &Options::default()).unwrap();
    assert!(matches!(taken, Taken::New(ref s) if s.label.late));
    write(f, "b.txt", b"the turn's");
    let end = take_for(&store, "B", Why::TurnEnded);
    assert_ne!(end.id, b_end.id);
    assert_eq!(store.turn_start(&end).err(), Some(turns::LATE_START));
}

// A turn's last copy that waited behind another until the agent had gone
// back to work holds some of the next turn: no receipt counts it, and
// "Undo this turn" on it, which would put back what the next turn changed,
// is refused.
#[test]
fn a_turn_whose_last_copy_was_late_has_no_receipt_or_undo() {
    let s = Setup::new();
    project(&s);
    let store = s.store();
    let start = take_for(&store, "A", Why::Working);
    write(s.folder(), "turn.txt", b"the turn's");
    write(
        s.folder(),
        "next.txt",
        b"the next turn's, before the copy began",
    );
    let late = Label {
        late: true,
        ..turn_label("A", Why::TurnEnded)
    };
    let end = store
        .take(late, &Options::default())
        .unwrap()
        .snapshot()
        .clone();
    assert_eq!(store.turn_start(&end).err(), Some(turns::LATE_END));
    let refused = store.turn_plan(&start.id, &end.id, &Options::default());
    assert!(matches!(refused, Err(Error::Blocked(why)) if why == turns::LATE_END));
    assert_eq!(
        fs::read(s.folder().join("next.txt")).unwrap(),
        b"the next turn's, before the copy began"
    );
}

// Two sessions take turns in one folder, interleaved at random, with edits
// and deletes during and after: undoing A's turn puts back, from A's first
// copy, exactly the paths that differ between A's two copies and are still
// as A's turn left them and that B's turn, when it ran inside A's, didn't
// change, leaves every other path as it was, and is itself undone whole.
#[test]
fn undoing_one_of_two_interleaved_turns_takes_back_only_what_it_left() {
    let names = ["a", "b.txt", "d/e", "d/f", "g/h/i", "spa ce", "x"];
    for seed in 1..=16u64 {
        let s = Setup::new();
        let f = s.folder();
        let store = s.store();
        let options = Options::default();
        let mut rng = Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15));
        for name in names {
            if rng.below(2) == 0 {
                write(f, name, &rng.bytes());
            }
        }
        let edit = |rng: &mut Rng| {
            let name = names[rng.below(names.len())];
            match rng.below(3) {
                0 | 1 => write(f, name, &rng.bytes()),
                _ => {
                    let _ = fs::remove_file(walk::join(f, name));
                }
            }
        };
        let a_start = take_for(&store, "A", Why::Working);
        for _ in 0..rng.below(6) {
            edit(&mut rng);
        }
        let mut b_turn = None;
        if rng.below(2) == 0 {
            let b_start = take_for(&store, "B", Why::Working);
            for _ in 0..rng.below(4) {
                edit(&mut rng);
            }
            let b_end = take_for(&store, "B", Why::TurnEnded);
            b_turn = Some((disk_of(&store, &b_start.id), disk_of(&store, &b_end.id)));
        }
        for _ in 0..rng.below(6) {
            edit(&mut rng);
        }
        let a_end = take_for(&store, "A", Why::TurnEnded);
        for _ in 0..rng.below(5) {
            edit(&mut rng);
        }
        assert_eq!(
            store.turn_start(&a_end).unwrap().id,
            a_start.id,
            "seed {seed}"
        );
        let then = disk_of(&store, &a_start.id);
        let left = disk_of(&store, &a_end.id);
        let before = disk(f);
        let planned = store.turn_plan(&a_start.id, &a_end.id, &options).unwrap();
        let done = store
            .restore(&planned.plan, label(Why::BeforeRestore), &options)
            .unwrap();
        let after = disk(f);
        let mut paths: Vec<&String> = (then.keys())
            .chain(left.keys())
            .chain(before.keys())
            .chain(after.keys())
            .collect();
        paths.sort();
        paths.dedup();
        for path in paths {
            let turned = then.get(path) != left.get(path);
            let as_left = left.get(path) == before.get(path);
            let by_b = (b_turn.as_ref()).is_some_and(|(b0, b1)| b0.get(path) != b1.get(path));
            let want = match turned && as_left && !by_b {
                true => then.get(path),
                false => before.get(path),
            };
            assert_eq!(after.get(path), want, "seed {seed}, {path}");
        }
        undo(&store, &done);
        assert_eq!(disk(f), before, "seed {seed}");
    }
}

// Whether the disk `folder` is on ignores case, by a probe file there.
fn ignores_case(folder: &Path) -> bool {
    write(folder, "Case-probe", b"");
    let blind = folder.join("CASE-PROBE").exists();
    fs::remove_file(folder.join("Case-probe")).unwrap();
    blind
}

// The turn deleted `Readme.md`, and you then wrote `README.md`, which a
// disk that ignores case takes for the same name: "Undo this turn" leaves
// yours alone and says why, where restoring the turn's file would have
// replaced it. A turn that only renamed a file in case is still undone,
// back to its old name.
fn undo_this_turn_on_a_disk_that_ignores_case(s: &Setup) {
    let f = s.folder();
    let blind = ignores_case(f);
    let store = s.store();
    let options = Options::default();
    write(f, "Readme.md", b"before the turn");
    let start = take_for(&store, "A", Why::Working);
    fs::remove_file(f.join("Readme.md")).unwrap();
    write(f, "b.txt", b"the turn's");
    let end = take_for(&store, "A", Why::TurnEnded);
    write(f, "README.md", b"yours, after the turn");
    let before = disk(f);
    let planned = store.turn_plan(&start.id, &end.id, &options).unwrap();
    if blind {
        assert_eq!(planned.changed_since, ["Readme.md"]);
        assert!(planned.plan.changes.iter().all(|c| c.path == "b.txt"));
    }
    let done = store
        .restore(&planned.plan, label(Why::BeforeRestore), &options)
        .unwrap();
    let after = disk(f);
    assert_eq!(after["README.md"], before["README.md"]);
    assert!(!after.contains_key("b.txt"));
    assert_eq!(after.contains_key("Readme.md"), !blind);
    undo(&store, &done);
    assert_eq!(disk(f), before);
    if !blind {
        return;
    }

    // A turn that renamed `Notes.md` to `NOTES.md` and changed nothing else.
    write(f, "Notes.md", b"notes");
    let start = take_for(&store, "B", Why::Working);
    fs::rename(f.join("Notes.md"), f.join("recasing")).unwrap();
    fs::rename(f.join("recasing"), f.join("NOTES.md")).unwrap();
    let end = take_for(&store, "B", Why::TurnEnded);
    let planned = store.turn_plan(&start.id, &end.id, &options).unwrap();
    assert!(
        planned.plan.blocked.is_empty(),
        "{:?}",
        planned.plan.blocked
    );
    store
        .restore(&planned.plan, label(Why::BeforeRestore), &options)
        .unwrap();
    assert!(disk(f).contains_key("Notes.md"));
    assert!(!disk(f).contains_key("NOTES.md"));
    check_store(&store);
}

// On this disk, whichever way it matches names: the temporary folder on a
// Mac ignores case, on Linux it doesn't (case_blind_disk runs it there on
// a disk that does).
#[test]
fn undo_this_turn_keeps_a_file_you_wrote_under_another_case_of_a_name_it_deleted() {
    undo_this_turn_on_a_disk_that_ignores_case(&Setup::new());
}

// `café.txt` with the é as one letter, and as an e and its accent.
const NFC: &str = "caf\u{e9}.txt";
const NFD: &str = "cafe\u{301}.txt";

// The turn deleted `café.txt` spelled one way, and you then wrote it
// spelled the other, which a disk that matches Unicode forms, as macOS's
// do, takes for the same name though no listing compare does: "Undo this
// turn" leaves yours alone and says why. A disk that tells them apart has
// the two side by side, and the turn's comes back beside yours.
fn undo_this_turn_on_a_disk_that_matches_unicode_forms(s: &Setup) {
    let f = s.folder();
    let store = s.store();
    let options = Options::default();
    write(f, NFC, b"before the turn");
    let alike = f.join(NFD).exists();
    let start = take_for(&store, "A", Why::Working);
    fs::remove_file(f.join(NFC)).unwrap();
    write(f, "b.txt", b"the turn's");
    let end = take_for(&store, "A", Why::TurnEnded);
    write(f, NFD, b"yours, after the turn");
    let before = disk(f);
    let planned = store.turn_plan(&start.id, &end.id, &options).unwrap();
    if alike {
        assert_eq!(planned.changed_since, [NFC]);
        assert!(
            planned
                .plan
                .blocked
                .contains(&(NFC.to_string(), CHANGED_SINCE.to_string()))
        );
        assert!(planned.plan.changes.iter().all(|c| c.path == "b.txt"));
    }
    let done = store
        .restore(&planned.plan, label(Why::BeforeRestore), &options)
        .unwrap();
    assert_eq!(fs::read(f.join(NFD)).unwrap(), b"yours, after the turn");
    assert!(!f.join("b.txt").exists());
    undo(&store, &done);
    assert_eq!(disk(f), before);
    check_store(&store);
}

// On this disk: the temporary folder on a Mac matches Unicode forms, on
// Linux it doesn't (case_blind_disk runs it on a disk that does).
#[test]
fn undo_this_turn_keeps_a_file_you_wrote_under_another_unicode_form_of_a_name_it_deleted() {
    undo_this_turn_on_a_disk_that_matches_unicode_forms(&Setup::new());
}

// The turn deleted a small file, and you then wrote one by that name too
// big to copy, which the folder's walk leaves out: "Undo this turn" leaves
// yours alone.
#[test]
fn undo_this_turn_keeps_a_file_you_wrote_too_big_to_copy_where_it_deleted_one() {
    let s = Setup::new();
    let f = s.folder();
    let store = s.store();
    let options = Options {
        max_file: 1000,
        ..Options::default()
    };
    let take = |why| {
        store
            .take(turn_label("A", why), &options)
            .unwrap()
            .snapshot()
            .clone()
    };
    write(f, "data.bin", b"small, before the turn");
    let start = take(Why::Working);
    fs::remove_file(f.join("data.bin")).unwrap();
    write(f, "b.txt", b"the turn's");
    let end = take(Why::TurnEnded);
    let yours = vec![7u8; 5000];
    write(f, "data.bin", &yours);
    let planned = store.turn_plan(&start.id, &end.id, &options).unwrap();
    assert_eq!(planned.changed_since, ["data.bin"]);
    assert!(planned.plan.changes.iter().all(|c| c.path == "b.txt"));
    store
        .restore(&planned.plan, label(Why::BeforeRestore), &options)
        .unwrap();
    assert_eq!(fs::read(f.join("data.bin")).unwrap(), yours);
    assert!(!f.join("b.txt").exists());
}

// The turn deleted `.env`, and you then wrote a new one and had git ignore
// it, so the folder's walk leaves it out: "Undo this turn" leaves yours
// alone. A file the turn only had git ignore, untouched, is no change of
// yours, and putting it back writes nothing.
#[test]
fn undo_this_turn_keeps_a_file_you_wrote_and_git_ignores_where_it_deleted_one() {
    let s = Setup::new();
    let f = s.folder();
    let store = s.store();
    let options = Options::default();
    write(f, ".env", b"OLD=1\n");
    let start = take_for(&store, "A", Why::Working);
    fs::remove_file(f.join(".env")).unwrap();
    write(f, "b.txt", b"the turn's");
    let end = take_for(&store, "A", Why::TurnEnded);
    write(f, ".env", b"NEW=secret\n");
    write(f, ".gitignore", b".env\n");
    let before = disk(f);
    let planned = store.turn_plan(&start.id, &end.id, &options).unwrap();
    assert_eq!(planned.changed_since, [".env"]);
    let done = store
        .restore(&planned.plan, label(Why::BeforeRestore), &options)
        .unwrap();
    assert_eq!(fs::read(f.join(".env")).unwrap(), b"NEW=secret\n");
    assert!(f.join(".gitignore").exists());
    assert!(!f.join("b.txt").exists());
    undo(&store, &done);
    assert_eq!(disk(f), before);

    // A turn that only wrote `secrets.txt` into .gitignore.
    write(f, "secrets.txt", b"untouched");
    let start = take_for(&store, "B", Why::Working);
    write(f, ".gitignore", b".env\nsecrets.txt\n");
    let end = take_for(&store, "B", Why::TurnEnded);
    let turn = store
        .turn_diff(&store.get(&start.id).unwrap(), &end)
        .unwrap();
    assert_eq!(turn.deleted, ["secrets.txt"]);
    let planned = store.turn_plan(&start.id, &end.id, &options).unwrap();
    assert!(
        planned.changed_since.is_empty(),
        "{:?}",
        planned.changed_since
    );
    store
        .restore(&planned.plan, label(Why::BeforeRestore), &options)
        .unwrap();
    assert_eq!(fs::read(f.join(".gitignore")).unwrap(), b".env\n");
    assert_eq!(fs::read(f.join("secrets.txt")).unwrap(), b"untouched");
}

// Files by path and contents, as a copy lists them.
fn files(list: &[(&str, &str)]) -> Files {
    let entry = |text: &str| Entry {
        kind: Kind::File,
        size: text.len() as u64,
        mode: 0o644,
        mtime: 0,
        stamp: 0,
        hash: objects::hash(text.as_bytes()),
        target: String::new(),
    };
    list.iter()
        .map(|(p, t)| (p.to_string(), entry(t)))
        .collect()
}

// The same as plain logic, with the disk's case folding passed in, so a
// system whose disks tell case apart tests it too.
#[test]
fn a_turn_s_path_is_looked_up_by_the_name_the_disk_has_it_by_now() {
    let before = files(&[("Readme.md", "old"), ("Notes.md", "notes")]);
    let after = files(&[("b.txt", "the turn's"), ("NOTES.md", "notes")]);
    let turn = diff(&before, &after);
    let now = files(&[
        ("README.md", "yours"),
        ("b.txt", "the turn's"),
        ("NOTES.md", "notes"),
    ]);
    // The disk finds README.md by the name Readme.md, where it ignores case.
    let ignoring = |p: &str| p == "Readme.md";
    let (undo, since) = turns::still_as_left(&turn, &after, &now, true, ignoring);
    assert_eq!(undo, ["NOTES.md", "b.txt", "Notes.md"]);
    assert_eq!(since, ["Readme.md"]);
    // A disk that tells case apart has your README.md beside the turn's
    // Readme.md, which is gone as the turn left it, so it comes back.
    let (undo, since) = turns::still_as_left(&turn, &after, &now, false, |_| false);
    assert_eq!(undo, ["NOTES.md", "b.txt", "Notes.md", "Readme.md"]);
    assert!(since.is_empty());
    // A name whose case changed since counts as changed. No README.md now.
    let now = files(&[("b.txt", "the turn's"), ("Notes.md", "notes")]);
    let (undo, since) = turns::still_as_left(&turn, &after, &now, true, |_| false);
    assert_eq!(undo, ["b.txt", "Readme.md"]);
    assert_eq!(since, ["NOTES.md", "Notes.md"]);
}

// A path the turn deleted that neither its last copy nor the walk of now
// lists counts as gone only when the disk, asked for it, finds nothing.
// As plain logic with the disk's lookup passed in, so a system whose disks
// match no Unicode forms tests it too: there the walk lists your café.txt
// spelled with an e and its accent, and the disk finds it by the turn's
// spelling with an é. A file too big to copy now, or one git ignores now,
// is left out of the walk the same way.
#[test]
fn a_path_gone_from_every_list_counts_as_gone_only_when_the_disk_finds_nothing() {
    let before = files(&[
        (NFC, "before the turn"),
        ("data.bin", "small"),
        (".env", "OLD=1"),
    ]);
    let after = files(&[("b.txt", "the turn's")]);
    let turn = diff(&before, &after);
    let now = files(&[(NFD, "yours"), ("b.txt", "the turn's")]);
    let found = |p: &str| [NFC, "data.bin", ".env"].contains(&p);
    let (undo, since) = turns::still_as_left(&turn, &after, &now, false, found);
    assert_eq!(undo, ["b.txt"]);
    assert_eq!(since.len(), 3);
    let (undo, since) = turns::still_as_left(&turn, &after, &now, false, |_| false);
    assert_eq!(undo.len(), 4);
    assert!(since.is_empty());
}

// The turn deleted `dir/a.txt`, and you then wrote a file `DIR`, which a
// disk that ignores case takes for the folder `dir`: putting back the
// turn's file would clear yours, so that one path is left out, and the rest
// of the turn is still undone. A disk that tells case apart has room for
// both, and the turn's file comes back beside yours.
fn undo_this_turn_with_a_file_in_the_way_in_another_case(s: &Setup) {
    let f = s.folder();
    let blind = ignores_case(f);
    let store = s.store();
    let options = Options::default();
    write(f, "dir/a.txt", b"before the turn");
    let start = take_for(&store, "A", Why::Working);
    fs::remove_dir_all(f.join("dir")).unwrap();
    write(f, "b.txt", b"the turn's");
    let end = take_for(&store, "A", Why::TurnEnded);
    write(f, "DIR", b"yours, after the turn");
    let planned = store.turn_plan(&start.id, &end.id, &options).unwrap();
    if blind {
        assert!(
            (planned.plan.blocked)
                .contains(&("dir/a.txt".to_string(), turns::IN_THE_WAY.to_string()))
        );
        assert!(planned.plan.changes.iter().all(|c| c.path == "b.txt"));
    }
    store
        .restore(&planned.plan, label(Why::BeforeRestore), &options)
        .unwrap();
    assert_eq!(fs::read(f.join("DIR")).unwrap(), b"yours, after the turn");
    assert!(!f.join("b.txt").exists());
    if !blind {
        assert_eq!(fs::read(f.join("dir/a.txt")).unwrap(), b"before the turn");
    }
}

// On this disk: the temporary folder on a Mac ignores case, on Linux it
// doesn't (case_blind_disk runs it there on a disk that does).
#[test]
fn undo_this_turn_leaves_out_only_the_path_a_file_in_another_case_is_in_the_way_of() {
    undo_this_turn_with_a_file_in_the_way_in_another_case(&Setup::new());
}

// The same as plain logic, with the disk's case folding passed in.
#[test]
fn a_file_in_another_case_is_in_the_way_only_where_the_disk_ignores_case() {
    assert!(turns::overlaps("dir/a.txt", "DIR", true));
    assert!(turns::overlaps("DIR", "dir/a.txt", true));
    assert!(turns::overlaps("Notes.md", "NOTES.md", true));
    assert!(!turns::overlaps("dir/a.txt", "DIR", false));
    assert!(!turns::overlaps("dirt", "DIR", true));
    assert!(turns::overlaps("dir/a.txt", "dir", false));
}

// Your `.env` was there before the turn and git ignored it, so the turn's
// first copy left it out; the turn only took it out of .gitignore. Its
// last copy has it, but the turn never made it: the receipt doesn't count
// it as added, and "Undo this turn" puts .gitignore back and leaves your
// .env, saying why. So with a turn that deleted .gitignore whole, and with
// one that wrote to a file git ignored before it took it out of
// .gitignore, where the disk keeps when a file was made.
#[test]
fn undo_this_turn_never_removes_a_file_that_was_there_before_it_but_ignored() {
    let s = Setup::new();
    let f = s.folder();
    let store = s.store();
    let options = Options::default();
    write(f, ".gitignore", b".env\n");
    write(f, ".env", b"SECRET=1\n");
    let mut git = Command::new("git");
    git.arg("init").arg("-q").arg(f);
    assert!(git.status().unwrap().success());
    // A copy reads time in whole milliseconds.
    std::thread::sleep(Duration::from_millis(5));
    let start = take_for(&store, "A", Why::Working);
    assert!(!store.files(&start).unwrap().contains_key(".env"));
    write(f, ".gitignore", b"");
    write(f, "b.txt", b"the turn's");
    let end = take_for(&store, "A", Why::TurnEnded);
    let turn = store.turn_diff(&start, &end).unwrap();
    assert_eq!(turn.added, ["b.txt"]);
    let planned = store.turn_plan(&start.id, &end.id, &options).unwrap();
    assert!(
        (planned.plan.blocked).contains(&(".env".to_string(), turns::THERE_BEFORE.to_string()))
    );
    assert!(planned.plan.changes.iter().all(|c| c.path != ".env"));
    store
        .restore(&planned.plan, label(Why::BeforeRestore), &options)
        .unwrap();
    assert_eq!(fs::read(f.join(".env")).unwrap(), b"SECRET=1\n");
    assert_eq!(fs::read(f.join(".gitignore")).unwrap(), b".env\n");
    assert!(!f.join("b.txt").exists());

    // A turn that deleted .gitignore, under which more of yours hid.
    write(f, ".gitignore", b".env*\ntarget/\n");
    write(f, ".env.local", b"LOCAL=1\n");
    write(f, "target/build.log", b"yours");
    std::thread::sleep(Duration::from_millis(5));
    let start = take_for(&store, "B", Why::Working);
    fs::remove_file(f.join(".gitignore")).unwrap();
    write(f, "c.txt", b"the turn's");
    let end = take_for(&store, "B", Why::TurnEnded);
    let planned = store.turn_plan(&start.id, &end.id, &options).unwrap();
    let mut left: Vec<&str> = (planned.plan.blocked.iter())
        .filter(|(_, why)| why == turns::THERE_BEFORE)
        .map(|(p, _)| p.as_str())
        .collect();
    left.sort();
    assert_eq!(left, [".env", ".env.local", "target/build.log"]);
    store
        .restore(&planned.plan, label(Why::BeforeRestore), &options)
        .unwrap();
    assert_eq!(fs::read(f.join(".env.local")).unwrap(), b"LOCAL=1\n");
    assert_eq!(fs::read(f.join("target/build.log")).unwrap(), b"yours");
    assert_eq!(fs::read(f.join(".env")).unwrap(), b"SECRET=1\n");
    assert!(f.join(".gitignore").exists());
    assert!(!f.join("c.txt").exists());

    // A turn that wrote to your ignored .env, then took it out of
    // .gitignore: the copies never had what it held before, so the undo
    // can't put that back, and leaves the file rather than remove it.
    let made = fs::metadata(f.join(".env")).unwrap().created().is_ok();
    std::thread::sleep(Duration::from_millis(5));
    let start = take_for(&store, "C", Why::Working);
    let mut env = fs::OpenOptions::new()
        .append(true)
        .open(f.join(".env"))
        .unwrap();
    std::io::Write::write_all(&mut env, b"MORE=2\n").unwrap();
    drop(env);
    write(f, ".gitignore", b"target/\n");
    let end = take_for(&store, "C", Why::TurnEnded);
    let planned = store.turn_plan(&start.id, &end.id, &options).unwrap();
    store
        .restore(&planned.plan, label(Why::BeforeRestore), &options)
        .unwrap();
    assert_eq!(f.join(".env").exists(), made);
}

// The same as plain logic: a file last changed, or made, before the turn's
// first copy began was there before the turn; one the turn made is newer
// on both counts; a disk that keeps neither says nothing.
#[test]
fn a_file_older_than_the_turn_was_there_before_it() {
    let start = 1_700_000_000_000u64;
    let ns = |ms: u64| (ms as i64) * 1_000_000;
    assert!(turns::there_before(ns(start - 10), None, start));
    assert!(turns::there_before(
        ns(start + 10),
        Some(ns(start - 10)),
        start
    ));
    assert!(!turns::there_before(
        ns(start + 10),
        Some(ns(start + 5)),
        start
    ));
    assert!(!turns::there_before(ns(start + 10), None, start));
    assert!(!turns::there_before(0, None, start));
    assert!(!turns::there_before(0, Some(0), start));
}

// kennel stopped in the middle of "Undo this turn", and you then edited a
// file the turn had changed: finishing the undo when kennel starts again
// checks the turn again, as `enter` does, and leaves your file.
#[test]
fn undo_this_turn_cut_short_leaves_a_file_you_changed_before_it_was_finished() {
    let s = Setup::new();
    let f = s.folder();
    project(&s);
    let store = s.store();
    let options = Options::default();
    let start = take_for(&store, "A", Why::Working);
    write(f, "src/main.rs", b"fn main() { turn(); }\n");
    write(f, "src/turn.rs", b"pub fn turn() {}\n");
    let end = take_for(&store, "A", Why::TurnEnded);
    let planned = store.turn_plan(&start.id, &end.id, &options).unwrap();
    assert_eq!(planned.plan.changes.len(), 2);
    // What restore does up to the note, then stops.
    let paths: Vec<String> = (planned.plan.changes.iter())
        .map(|c| c.path.clone())
        .collect();
    let kept = store
        .take_locked(&Mutex::new(label(Why::BeforeRestore)), &options, &paths)
        .unwrap();
    let journal = restore::Journal {
        snapshot: start.id.clone(),
        pick: planned.plan.pick.clone(),
        remove: planned.plan.remove,
        before: kept.snapshot().id.clone(),
        paths,
        turn: Some(end.id.clone()),
    };
    super::write_atomic(
        &store.root.join("restore.json"),
        &serde_json::to_vec(&journal).unwrap(),
        &store.root.join("tmp"),
    )
    .unwrap();
    // Copies pruned meanwhile still keep the turn's last one.
    store.prune_locked(&options, now_ms() + 2 * WEEK).unwrap();
    assert!(store.get(&end.id).is_ok());
    write(f, "src/main.rs", b"fn main() { yours(); }\n");
    let done = store.finish(label(Why::Other), &options).unwrap().unwrap();
    assert_eq!(
        fs::read(f.join("src/main.rs")).unwrap(),
        b"fn main() { yours(); }\n"
    );
    assert!(!f.join("src/turn.rs").exists());
    assert_eq!(done.touched, ["src/turn.rs"]);
    assert!(store.pending().is_none());
}

// While A's turn ran, a turn in another tab, B, wrote `x.txt`, both of its
// copies taken inside A's turn: "Undo this turn" on A takes back what A
// wrote and leaves B's work, saying why. B's turn is still undone on its
// own.
#[test]
fn undo_this_turn_leaves_what_a_turn_in_another_tab_changed_meanwhile() {
    let s = Setup::new();
    let f = s.folder();
    project(&s);
    let store = s.store();
    let options = Options::default();
    let a_start = take_for(&store, "A", Why::Working);
    write(f, "a.txt", b"A's");
    let b_start = take_for(&store, "B", Why::Working);
    write(f, "x.txt", b"B's");
    let b_end = take_for(&store, "B", Why::TurnEnded);
    write(f, "src/main.rs", b"fn main() { a(); }\n");
    let a_end = take_for(&store, "A", Why::TurnEnded);
    let turn = store.turn_diff(&a_start, &a_end).unwrap();
    assert_eq!(turn.added, ["a.txt", "x.txt"]);
    let planned = store.turn_plan(&a_start.id, &a_end.id, &options).unwrap();
    assert_eq!(
        planned.plan.blocked,
        [("x.txt".to_string(), turns::OTHER_TURN.to_string())]
    );
    store
        .restore(&planned.plan, label(Why::BeforeRestore), &options)
        .unwrap();
    assert_eq!(fs::read(f.join("x.txt")).unwrap(), b"B's");
    assert!(!f.join("a.txt").exists());
    assert_eq!(fs::read(f.join("src/main.rs")).unwrap(), b"fn main() {}\n");
    let planned = store.turn_plan(&b_start.id, &b_end.id, &options).unwrap();
    assert!(
        planned.plan.blocked.is_empty(),
        "{:?}",
        planned.plan.blocked
    );
}

// The preview of "Undo this turn" is planned while an agent may still be
// at work: a file changed between it and `enter` is left as it is then,
// never put back over.
#[test]
fn undo_this_turn_leaves_a_file_changed_after_its_preview() {
    let s = Setup::new();
    let f = s.folder();
    project(&s);
    let store = s.store();
    let options = Options::default();
    let start = take_for(&store, "A", Why::Working);
    write(f, "src/main.rs", b"fn main() { turn(); }\n");
    write(f, "src/turn.rs", b"pub fn turn() {}\n");
    let end = take_for(&store, "A", Why::TurnEnded);
    let planned = store.turn_plan(&start.id, &end.id, &options).unwrap();
    assert_eq!(planned.plan.changes.len(), 2);
    write(f, "src/main.rs", b"fn main() { yours(); }\n");
    let before = disk(f);
    let done = store
        .restore(&planned.plan, label(Why::BeforeRestore), &options)
        .unwrap();
    let after = disk(f);
    assert_eq!(after["src/main.rs"], before["src/main.rs"]);
    assert!(!after.contains_key("src/turn.rs"));
    assert_eq!(done.touched, ["src/turn.rs"]);
    undo(&store, &done);
    assert_eq!(disk(f), before);
}
