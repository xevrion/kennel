// `kennel-desktop drill`: watch undo and the brake work on this machine, in
// about a second, with nothing of yours touched. It makes a throwaway
// project in kennel's state folder (`drill/<time>/`, never anywhere else),
// fills it with the files that trip copies up (names in Unicode and with
// spaces, a binary, a link, a read-only file, a hidden one, names that
// differ only in case where the disk tells them apart), keeps a copy with
// undo's real store, has the system's shell `rm -rf` everything, restores,
// checks every byte, and undoes the restore. Then a stand-in agent burns
// tokens in a transcript of its own until the real brake code trips. It
// ends with a report in Markdown to paste into an issue, and removes the
// throwaway folder. Nothing leaves the machine unless you paste it.

use std::collections::BTreeMap;
use std::fs;
use std::io::Write as _;
use std::path::Path;
use std::process::{Command, ExitCode};
use std::time::Instant;

use kennel::provider::Provider;
use kennel::risk;
use kennel::share::{self, Book};
use kennel::snapshots::{Label, Options, Pick, Store, Why};
use kennel::{platform as core, state};

use crate::platform::{self, System};
use crate::{brake, log, why};

pub const ARG: &str = "drill";

pub const USAGE: &str = "\
usage: kennel-desktop drill [--keep]

Shows undo and the brake working on this machine, on a throwaway project in
kennel's state folder (drill/), never on yours: kennel keeps a copy of it, the
system's shell runs rm -rf on it, kennel restores it and checks every byte,
then undoes the restore. A stand-in agent then burns tokens in a transcript
of its own until the brake would stop it. It prints a report in Markdown to
paste into an issue, and removes the throwaway folder.

--keep   leave the throwaway folder, to look at it";

// The command the drill's damage is, as an agent would queue it.
const DAMAGE: &str = "rm -rf ./* ./.[!.]*";
// The stand-in's brake, in percent of the 5-hour window, and the share of
// the account's window it starts at.
const BRAKE_AT: u8 = 20;
const ACCOUNT_USED: f64 = 40.;

pub fn main(args: impl IntoIterator<Item = String>) -> ExitCode {
    let mut keep = false;
    for arg in args {
        match arg.as_str() {
            "-h" | "--help" => {
                println!("{USAGE}");
                return ExitCode::SUCCESS;
            }
            "--keep" => keep = true,
            _ => {
                eprintln!("kennel-desktop drill: unknown option {arg}\n\n{USAGE}");
                return ExitCode::FAILURE;
            }
        }
    }
    let stamp = log::local(log::now_ms()).replace([' ', ':'], "-");
    let state = state::dir();
    let root = match new_folder(&state, &stamp) {
        Ok(root) => root,
        Err(err) => {
            eprintln!(
                "kennel-desktop drill: couldn't make a folder in {}: {err}",
                state.join("drill").display()
            );
            return ExitCode::FAILURE;
        }
    };
    let report = run(&root);
    if !keep {
        clear(&root);
    }
    println!("{}", report.markdown());
    if keep {
        println!("\nThe throwaway folder is {}", root.display());
    }
    match report.passed() {
        true => ExitCode::SUCCESS,
        false => ExitCode::FAILURE,
    }
}

// One part of the drill, and how it went.
#[derive(Debug)]
struct Step {
    name: &'static str,
    passed: bool,
    said: String,
}

#[derive(Debug)]
struct Report {
    system: String,
    case: &'static str,
    steps: Vec<Step>,
}

impl Report {
    fn passed(&self) -> bool {
        self.steps.iter().all(|s| s.passed)
    }

    fn markdown(&self) -> String {
        let mut out = String::from("## kennel drill\n\n");
        out.push_str(&format!(
            "- kennel {}, {}\n",
            env!("CARGO_PKG_VERSION"),
            self.system
        ));
        out.push_str(&format!("- Disk: {}\n", self.case));
        for step in &self.steps {
            let mark = if step.passed { "pass" } else { "FAIL" };
            out.push_str(&format!("- {}: **{mark}**, {}\n", step.name, step.said));
        }
        out
    }
}

// The drill itself, in `root`, which it may fill as it likes.
fn run(root: &Path) -> Report {
    let project = root.join("project");
    let store_root = root.join("store");
    let _ = fs::create_dir_all(&project);
    let blind = ignores_case(&project);
    let system = format!(
        "{} on {}",
        match platform::SYSTEM {
            System::Linux => "Linux",
            System::Mac => "macOS",
            System::Windows => "Windows",
        },
        std::env::consts::ARCH
    );
    let case = match blind {
        Some(true) => "ignores case",
        Some(false) => "tells case apart",
        None => "couldn't tell whether it ignores case",
    };
    let mut steps = vec![undo(&project, &store_root, blind == Some(false))];
    steps.push(tripwire(&project));
    steps.push(stand_in_brake(&root.join("account")));
    Report {
        system,
        case,
        steps,
    }
}

fn undo(project: &Path, store_root: &Path, case_pair: bool) -> Step {
    let fail = |said: String| Step {
        name: "Undo",
        passed: false,
        said,
    };
    let (seeded, notes) = match seed(project, case_pair) {
        Ok(seeded) => seeded,
        Err(err) => return fail(format!("couldn't make the throwaway files: {err}")),
    };
    let options = Options::default();
    let store = match Store::open(store_root, project) {
        Ok(store) => store,
        Err(err) => return fail(format!("couldn't open a store: {err}")),
    };
    let label = Label {
        why: Why::Started,
        tab: Some("drill".into()),
        agent: Some("drill".into()),
        ..Label::default()
    };
    let started = Instant::now();
    let copy = match store.take(label, &options) {
        Ok(taken) => taken.snapshot().clone(),
        Err(err) => return fail(format!("couldn't keep a copy: {err}")),
    };
    let copied = started.elapsed();
    let how = match damage(project) {
        Ok(how) => how,
        Err(err) => return fail(format!("couldn't do the damage: {err}")),
    };
    let damaged = disk(project);
    if !damaged.is_empty() {
        return fail(format!("{how} left {} files", damaged.len()));
    }
    let started = Instant::now();
    let done = store
        .plan(&copy.id, &Pick::All, false, &options)
        .and_then(|plan| store.restore(&plan, Label::default(), &options));
    let done = match done {
        Ok(done) => done,
        Err(err) => return fail(format!("the restore failed: {err}")),
    };
    let restored = started.elapsed();
    let back = disk(project);
    let missing: Vec<&String> = seeded
        .keys()
        .filter(|p| back.get(*p) != seeded.get(*p))
        .collect();
    if !missing.is_empty() {
        let names: Vec<&str> = missing.iter().take(5).map(|s| s.as_str()).collect();
        return fail(format!(
            "{} of {} files didn't come back as they were: {}",
            missing.len(),
            seeded.len(),
            names.join(", ")
        ));
    }
    let started = Instant::now();
    let (id, pick, remove) = done.undo();
    let undone = store
        .plan(&id, &pick, remove, &options)
        .and_then(|plan| store.restore(&plan, Label::default(), &options));
    if let Err(err) = undone {
        return fail(format!("undoing the restore failed: {err}"));
    }
    let undid = started.elapsed();
    if !disk(project).is_empty() {
        return fail("undoing the restore didn't leave the folder as the damage had".into());
    }
    let mut said = format!(
        "{} files kept in {} ms, all deleted by {how}, all back byte for byte in {} ms, \
         the restore undone in {} ms",
        seeded.len(),
        copied.as_millis(),
        restored.as_millis(),
        undid.as_millis()
    );
    for note in notes {
        said.push_str(&format!("; {note}"));
    }
    Step {
        name: "Undo",
        passed: true,
        said,
    }
}

// Whether the disk `dir` is on ignores case: a file made under one case,
// looked for under another. None when it can't be told.
fn ignores_case(dir: &Path) -> Option<bool> {
    let probe = dir.join("kennel-Case-probe");
    fs::write(&probe, b"").ok()?;
    let blind = dir.join("KENNEL-CASE-PROBE").exists();
    let _ = fs::remove_file(&probe);
    Some(blind)
}

// The files that trip copies up, and what the folder then holds, with
// notes on what this system couldn't make.
type Disk = BTreeMap<String, (Vec<u8>, bool)>;

fn seed(project: &Path, case_pair: bool) -> std::io::Result<(Disk, Vec<String>)> {
    let mut notes = Vec::new();
    let write = |path: &str, bytes: &[u8]| -> std::io::Result<()> {
        let full = project.join(path);
        if let Some(dir) = full.parent() {
            fs::create_dir_all(dir)?;
        }
        fs::write(full, bytes)
    };
    write("README.md", b"# drill\n")?;
    write("src/main.rs", b"fn main() {}\n")?;
    write(
        "src/\u{fc}n\u{ef}c\u{f6}d\u{e9} \u{2713}.rs",
        b"// unicode\n",
    )?;
    write("notes/with space.txt", b"spaces\n")?;
    write("a/b/c/deep.txt", b"deep\n")?;
    write(".hidden", b"hidden\n")?;
    write("empty", b"")?;
    let blob: Vec<u8> = (0..=255u8).cycle().take(64 * 1024).collect();
    write("data/blob.bin", &blob)?;
    write("locked.txt", b"read only\n")?;
    core::set_file_mode(&project.join("locked.txt"), 0o444)?;
    if case_pair {
        write("Case.txt", b"upper\n")?;
        write("case.txt", b"lower\n")?;
    } else {
        notes.push("no names that differ only in case, as the disk ignores case".to_string());
    }
    if core::make_link(Path::new("README.md"), &project.join("link-to-readme")).is_err() {
        notes.push("no link, as this system wouldn't make one".to_string());
    }
    Ok((disk(project), notes))
}

// Every file and link under `dir`: a file's bytes and whether it is
// read-only, a link's target.
fn disk(dir: &Path) -> Disk {
    fn visit(top: &Path, at: &Path, out: &mut Disk) {
        let Ok(entries) = fs::read_dir(at) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(meta) = fs::symlink_metadata(&path) else {
                continue;
            };
            let rel = path
                .strip_prefix(top)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            if meta.file_type().is_symlink() {
                let target = fs::read_link(&path).unwrap_or_default();
                out.insert(
                    rel,
                    (target.to_string_lossy().into_owned().into_bytes(), true),
                );
            } else if meta.is_dir() {
                visit(top, &path, out);
            } else {
                let bytes = fs::read(&path).unwrap_or_default();
                out.insert(rel, (bytes, meta.permissions().readonly()));
            }
        }
    }
    let mut out = Disk::new();
    visit(dir, dir, &mut out);
    out
}

// `rm -rf` everything in the folder with the system's shell, as an agent
// would; where there is no `sh` (Windows without Git Bash), kennel removes
// the files itself and says so.
fn damage(project: &Path) -> Result<&'static str, String> {
    if let Some(sh) = core::find_program("sh") {
        let status = Command::new(sh)
            .args(["-c", DAMAGE])
            .current_dir(project)
            .status()
            .map_err(|e| e.to_string())?;
        if !status.success() {
            return Err(format!("`{DAMAGE}` failed"));
        }
        return Ok("the shell's `rm -rf`");
    }
    for entry in fs::read_dir(project).map_err(|e| e.to_string())?.flatten() {
        let path = entry.path();
        let _ = core::set_file_mode(&path, 0o644);
        let gone = match fs::symlink_metadata(&path).map(|m| m.is_dir()) {
            Ok(true) => fs::remove_dir_all(&path),
            _ => fs::remove_file(&path),
        };
        gone.map_err(|e| e.to_string())?;
    }
    Ok("kennel itself (no `sh` on the PATH)")
}

// Whether the tripwire reads the drill's own damage as a command that
// deletes files, the way it would read an agent's.
fn tripwire(project: &Path) -> Step {
    let found = risk::classify(DAMAGE, project, &kennel::launch::home());
    let deletes = found
        .iter()
        .any(|r| r.kind == risk::Kind::Remove && !r.outside);
    Step {
        name: "Tripwire",
        passed: deletes,
        said: match deletes {
            true => format!("`{DAMAGE}` read as a command that deletes files in the folder"),
            false => format!("`{DAMAGE}` wasn't read as a command that deletes files"),
        },
    }
}

// A stand-in agent writes turns with token counts to a transcript of its
// own, beside a quiet one, in an account of the drill's own. After each,
// the brake's own code works out its share of the window the account
// reports (ACCOUNT_USED) and whether a brake at BRAKE_AT stops it.
fn stand_in_brake(account: &Path) -> Step {
    let fail = |said: String| Step {
        name: "Brake",
        passed: false,
        said,
    };
    let projects = account.join("projects").join("drill");
    if let Err(err) = fs::create_dir_all(&projects) {
        return fail(format!("couldn't make the stand-in's account: {err}"));
    }
    let burner = projects.join("burner.jsonl");
    let quiet = projects.join("quiet.jsonl");
    let now = share::now();
    if let Err(err) = turn(&quiet, "q", 0, 2_000) {
        return fail(format!("couldn't write a transcript: {err}"));
    }
    let limit = Some((BRAKE_AT, brake::Why::Tab));
    let mut book = Book::new(Provider::Claude);
    let started = Instant::now();
    for round in 1..=50 {
        if let Err(err) = turn(&burner, "b", round, 400) {
            return fail(format!("couldn't write a transcript: {err}"));
        }
        book.refresh(account, 0, now);
        let from = now - 5 * 3600;
        let share = share::share(book.spent_by(&burner, from), book.spent(from), ACCOUNT_USED);
        if let Some(hit) = brake::over_share(share, limit, kennel::state::BrakeWindow::FiveHour) {
            return Step {
                name: "Brake",
                passed: true,
                said: format!(
                    "a stand-in burning tokens beside a quiet session tripped a {BRAKE_AT}% \
                     brake at {:.0}% of the window after {round} turns, in {} ms; kennel's \
                     esc and sleep weren't run, as no tab ran it",
                    hit.share,
                    started.elapsed().as_millis()
                ),
            };
        }
    }
    fail(format!("a {BRAKE_AT}% brake never tripped in 50 turns"))
}

// One assistant message with token counts, as claude logs it.
fn turn(path: &Path, who: &str, round: u32, output: u64) -> std::io::Result<()> {
    let at = why::iso(share::now() * 1000 - 60_000);
    let line = format!(
        r#"{{"type":"assistant","timestamp":"{at}","message":{{"id":"{who}-{round}","model":"claude-sonnet-4-5","role":"assistant","content":[{{"type":"text","text":"working"}}],"usage":{{"input_tokens":100,"cache_creation_input_tokens":0,"cache_read_input_tokens":0,"output_tokens":{output}}}}}}}"#
    );
    let mut file = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?;
    writeln!(file, "{line}")
}

// The throwaway folder goes, read-only files and all. Only ever a folder
// under the state folder's drill/.
fn clear(root: &Path) {
    let Some(drill) = root.parent() else {
        return;
    };
    if drill.file_name().is_none_or(|n| n != "drill") || !root.starts_with(state::dir()) {
        return;
    }
    fn writable(dir: &Path) {
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if fs::symlink_metadata(&path).is_ok_and(|m| m.is_dir()) {
                let _ = core::set_file_mode(&path, 0o700);
                writable(&path);
            } else if !fs::symlink_metadata(&path).is_ok_and(|m| m.file_type().is_symlink()) {
                let _ = core::set_file_mode(&path, 0o600);
            }
        }
    }
    writable(root);
    let _ = fs::remove_dir_all(root);
    let _ = fs::remove_dir(drill);
}

// The drill's own folder, new: `drill/2026-11-16-10-42` in the state
// folder, or `-2`, `-3` and so on when a drill started in the same minute
// has that one, so neither clears the other's.
fn new_folder(state: &Path, stamp: &str) -> std::io::Result<std::path::PathBuf> {
    let drill = state.join("drill");
    fs::create_dir_all(&drill)?;
    for n in 1..100 {
        let name = match n {
            1 => stamp.to_string(),
            n => format!("{stamp}-{n}"),
        };
        let here = drill.join(name);
        match fs::create_dir(&here) {
            Ok(()) => return Ok(here),
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(err) => return Err(err),
        }
    }
    Err(std::io::Error::other(
        "couldn't find a new name for the folder",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_drill_passes_in_a_throwaway_folder_and_says_so_in_markdown() {
        let state = tempfile::tempdir().unwrap();
        let root = new_folder(state.path(), "t").unwrap();
        let report = run(&root);
        let text = report.markdown();
        assert!(report.passed(), "{text}");
        assert!(text.starts_with("## kennel drill\n"), "{text}");
        assert!(text.contains("- Undo: **pass**"), "{text}");
        assert!(text.contains("- Tripwire: **pass**"), "{text}");
        assert!(text.contains("- Brake: **pass**"), "{text}");
    }

    #[test]
    fn two_drills_started_in_the_same_minute_get_folders_of_their_own() {
        let state = tempfile::tempdir().unwrap();
        let first = new_folder(state.path(), "2026-11-16-10-42").unwrap();
        let second = new_folder(state.path(), "2026-11-16-10-42").unwrap();
        assert_ne!(first, second);
        assert_eq!(second, state.path().join("drill/2026-11-16-10-42-2"));
    }

    #[test]
    fn only_a_folder_under_drill_in_the_state_folder_is_ever_cleared() {
        let elsewhere = tempfile::tempdir().unwrap();
        let mine = elsewhere.path().join("mine");
        fs::create_dir_all(&mine).unwrap();
        fs::write(mine.join("keep.txt"), "keep").unwrap();
        clear(&mine);
        assert!(mine.join("keep.txt").exists());
        let fake = elsewhere.path().join("drill").join("x");
        fs::create_dir_all(&fake).unwrap();
        // Under a drill/ folder, but not in kennel's state folder.
        clear(&fake);
        assert!(fake.exists());
    }

    #[test]
    fn the_damage_is_a_command_the_tripwire_catches() {
        let dir = tempfile::tempdir().unwrap();
        assert!(tripwire(dir.path()).passed);
    }
}
