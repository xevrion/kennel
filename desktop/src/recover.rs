// `kennel-desktop recover FOLDER [--since TIME]`: the files claude sessions
// wrote in a project that are gone or differ now, rebuilt from what the
// sessions recorded (kennel::edits::Index::rebuild), byte for byte or not
// at all, into a new folder beside it. Nothing in FOLDER is ever written,
// so it works even when undo kept no copy, or kennel wasn't running when
// the files went. Read from the transcripts on this machine, like `why`.

use std::fs;
use std::path::{Component, Path, PathBuf};
use std::process::ExitCode;

use kennel::edits::{Cache, Index, Rebuilt};
use kennel::launch::{self, Roots};
use kennel::{paths, platform as core};

use crate::{log, platform, why};

pub const ARG: &str = "recover";

pub const USAGE: &str = "\
usage: kennel-desktop recover FOLDER [--since TIME]

Brings back files claude sessions wrote in FOLDER's project that are gone or
differ now, rebuilt from what the sessions recorded with their last edit to
each, byte for byte. They go into a new folder beside it, FOLDER.recovered-
and the time, never into FOLDER. A file that can't be rebuilt byte for byte
(its last change was a command's or a codex patch, or its record doesn't
check out) is listed with why, and left out. Compare, then copy back what
you want.

--since TIME  only files whose last edit is since TIME: 90m, 6h, 2d or 1w ago,
              or a day such as 2026-11-01";

#[derive(Debug, PartialEq)]
struct Ask {
    folder: PathBuf,
    since: Option<String>,
}

fn parse(args: impl IntoIterator<Item = String>) -> Result<Option<Ask>, String> {
    let (mut folder, mut since) = (None, None);
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        let (name, inline) = match arg.split_once('=') {
            Some((name, v)) if name.starts_with("--") => (name, Some(v.to_string())),
            _ => (arg.as_str(), None),
        };
        match name {
            "-h" | "--help" => return Ok(None),
            "--since" => {
                since = Some(match inline {
                    Some(v) => v,
                    None => args.next().ok_or("--since needs a value")?,
                })
            }
            _ if arg.starts_with('-') => return Err(format!("unknown option {arg}")),
            _ if folder.is_some() => return Err("one folder at a time".into()),
            _ => folder = Some(PathBuf::from(arg)),
        }
    }
    let folder = folder.ok_or("name the project folder: kennel-desktop recover ~/Coding/api")?;
    Ok(Some(Ask { folder, since }))
}

pub fn main(args: impl IntoIterator<Item = String>) -> ExitCode {
    let ask = match parse(args) {
        Ok(Some(ask)) => ask,
        Ok(None) => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        Err(err) => {
            eprintln!("kennel-desktop recover: {err}\n\n{USAGE}");
            return ExitCode::FAILURE;
        }
    };
    let home = launch::home();
    let folder = paths::expand_home(&ask.folder.to_string_lossy(), &home);
    let folder = match std::env::current_dir() {
        Ok(here) if folder.is_relative() => here.join(folder),
        _ => folder,
    };
    // A folder an agent deleted whole is still one to recover.
    let folder = match folder.is_dir() {
        true => core::canonical(&folder),
        false => folder,
    };
    let now = log::now_ms();
    let from = match ask.since.as_deref() {
        Some(text) => {
            match log::since(text, now, |y, m, d| platform::time::to_unix(y, m, d, 0, 0)) {
                Ok(from) => from,
                Err(err) => {
                    eprintln!("kennel-desktop recover: {err}");
                    return ExitCode::FAILURE;
                }
            }
        }
        None => i64::MIN,
    };
    let roots = why::accounts(&home);
    let found = find(&roots, &folder, from);
    if found.rebuilt.is_empty() {
        print!("{}", found.report(&folder, None, &home));
        return ExitCode::SUCCESS;
    }
    let stamp = log::local(now).replace([' ', ':'], "-");
    match write(&folder, &stamp, &found.rebuilt) {
        Ok(to) => {
            print!("{}", found.report(&folder, Some(&to), &home));
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("kennel-desktop recover: {err}");
            ExitCode::FAILURE
        }
    }
}

// What a look through the sessions found for one project.
#[derive(Debug, Default)]
struct Found {
    // Path under the folder, the bytes, and what wrote them: the session's
    // title and when.
    rebuilt: Vec<(PathBuf, Vec<u8>, String)>,
    // The same as on disk now.
    same: usize,
    // Path, and why not.
    refused: Vec<(PathBuf, String)>,
}

impl Found {
    fn report(&self, folder: &Path, to: Option<&Path>, home: &Path) -> String {
        let mut out = String::new();
        let name = paths::tilde(folder, home);
        match to {
            Some(to) => out.push_str(&format!(
                "Rebuilt {} into {}:\n",
                files(self.rebuilt.len()),
                paths::tilde(to, home)
            )),
            None => out.push_str(&format!("Nothing to rebuild in {name}.\n")),
        }
        for (path, _, from) in &self.rebuilt {
            out.push_str(&format!("  {}  ({from})\n", path.display()));
        }
        if self.same > 0 {
            out.push_str(&format!(
                "{} sessions wrote {} as they are now, left out.\n",
                match self.same {
                    1 => "1 file",
                    _ => "Files",
                },
                match self.same {
                    1 => "is".to_string(),
                    n => format!("{n} are"),
                }
            ));
        }
        if !self.refused.is_empty() {
            out.push_str(&format!(
                "Not rebuilt, as kennel can't be sure of every byte ({}):\n",
                self.refused.len()
            ));
            for (path, why) in &self.refused {
                out.push_str(&format!("  {}: {why}\n", path.display()));
            }
        }
        out
    }
}

fn files(n: usize) -> String {
    match n {
        1 => "1 file".into(),
        n => format!("{n} files"),
    }
}

// Every file sessions edited under `folder` whose last edit is since
// `from` (unix milliseconds), rebuilt or refused, and only those gone or
// different now.
fn find(roots: &[Roots], folder: &Path, from: i64) -> Found {
    // The project is the folder itself, there or not: Index::build takes
    // the folder a path is in.
    let index = Index::build(roots, &folder.join(".kennel-recover"), &Cache::default());
    let mut found = Found::default();
    for file in index.edited_files() {
        let Ok(rel) = file.strip_prefix(folder) else {
            continue;
        };
        if !plain(rel) {
            continue;
        }
        let last = index.edits().iter().rev().find(|e| e.file == file);
        if last.is_none_or(|e| e.at < from) {
            continue;
        }
        match index.rebuild(&file) {
            Rebuilt::Exact { bytes, edit } => {
                if fs::read(&file).is_ok_and(|now| now == bytes) {
                    found.same += 1;
                    continue;
                }
                let e = &index.edits()[edit];
                let session = &index.sessions()[e.session].session;
                let from = format!("{}, {}", session.title, log::local(e.at));
                found.rebuilt.push((rel.to_path_buf(), bytes, from));
            }
            // Only said of a file that is gone: one still there may well
            // be as it should, and nothing here can tell.
            Rebuilt::Refused(why) if fs::symlink_metadata(&file).is_err() => {
                found.refused.push((rel.to_path_buf(), why));
            }
            Rebuilt::Refused(_) => {}
        }
    }
    found
}

// Only names inside the folder: no `..`, no root.
fn plain(rel: &Path) -> bool {
    rel.components().all(|c| matches!(c, Component::Normal(_)))
}

// A new folder beside `folder`, `api.recovered-2026-11-16-10-42` (with -2,
// -3 when that is taken), with the rebuilt files in it. The folder must be
// new, so nothing anywhere is written over. With the folder above it gone
// too, nothing is made outside the new folder: you make that one yourself.
fn write(
    folder: &Path,
    stamp: &str,
    rebuilt: &[(PathBuf, Vec<u8>, String)],
) -> Result<PathBuf, String> {
    let parent = folder.parent().ok_or("the folder has no folder above it")?;
    if !parent.is_dir() {
        return Err(format!(
            "{} is gone too: make it again and run recover again",
            parent.display()
        ));
    }
    let name = folder
        .file_name()
        .map_or("project".into(), |n| n.to_string_lossy().into_owned());
    let mut to = None;
    for n in 1..100 {
        let tail = if n == 1 {
            String::new()
        } else {
            format!("-{n}")
        };
        let here = parent.join(format!("{name}.recovered-{stamp}{tail}"));
        match fs::create_dir(&here) {
            Ok(()) => {
                to = Some(here);
                break;
            }
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(err) => return Err(format!("couldn't make {}: {err}", here.display())),
        }
    }
    let to = to.ok_or("couldn't find a new name for the folder")?;
    for (rel, bytes, _) in rebuilt {
        let path = to.join(rel);
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir).map_err(|e| format!("couldn't make {}: {e}", dir.display()))?;
        }
        fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .and_then(|mut f| std::io::Write::write_all(&mut f, bytes))
            .map_err(|e| format!("couldn't write {}: {e}", path.display()))?;
    }
    Ok(to)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn line(path: &Path, value: Value) {
        use std::io::Write;
        let mut f = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .unwrap();
        writeln!(f, "{value}").unwrap();
    }

    // A claude session in `project` that writes a.txt, then edits it, and
    // writes b.txt, under a fake home.
    fn session(home: &Path, project: &Path) -> PathBuf {
        let dir = home
            .join(".claude/projects")
            .join(kennel::sessions::project_name(project));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("rcvr-0001.jsonl");
        let a = project.join("src/a.txt");
        let b = project.join("b.txt");
        let at = |s: u32| format!("2026-11-10T10:00:{s:02}.000Z");
        let call = |s, id: &str, name: &str, input: Value| {
            json!({"type": "assistant", "timestamp": at(s), "cwd": project, "sessionId": "rcvr-0001",
                "message": {"role": "assistant", "content": [
                    {"type": "tool_use", "id": id, "name": name, "input": input}]}})
        };
        let done = |s, id: &str, outcome: Value| {
            json!({"type": "user", "timestamp": at(s), "cwd": project, "sessionId": "rcvr-0001",
                "message": {"role": "user", "content": [
                    {"type": "tool_result", "tool_use_id": id, "content": "ok"}]},
                "toolUseResult": outcome})
        };
        line(
            &path,
            json!({"type": "user", "timestamp": at(0), "cwd": project, "sessionId": "rcvr-0001",
                "message": {"role": "user", "content": "write the files"}}),
        );
        line(
            &path,
            call(
                1,
                "t1",
                "Write",
                json!({"file_path": a, "content": "one\n"}),
            ),
        );
        line(
            &path,
            done(
                2,
                "t1",
                json!({"type": "create", "filePath": a, "content": "one\n",
                "structuredPatch": [], "originalFile": null}),
            ),
        );
        line(
            &path,
            call(
                3,
                "t2",
                "Edit",
                json!({"file_path": a, "old_string": "one", "new_string": "two"}),
            ),
        );
        line(
            &path,
            done(
                4,
                "t2",
                json!({"filePath": a, "oldString": "one", "newString": "two",
                "replaceAll": false, "originalFile": "one\n", "userModified": false,
                "structuredPatch": [{"oldStart": 1, "oldLines": 1, "newStart": 1, "newLines": 1,
                    "lines": ["-one", "+two"]}]}),
            ),
        );
        line(
            &path,
            call(5, "t3", "Write", json!({"file_path": b, "content": "bee"})),
        );
        line(
            &path,
            done(
                6,
                "t3",
                json!({"type": "create", "filePath": b, "content": "bee",
                "structuredPatch": [], "originalFile": null}),
            ),
        );
        path
    }

    #[test]
    fn files_gone_after_an_rm_rf_come_back_beside_the_folder_and_nothing_in_it_is_written() {
        let home = tempfile::tempdir().unwrap();
        let home_path = core::canonical(home.path());
        let project = home_path.join("api");
        fs::create_dir_all(project.join("src")).unwrap();
        session(&home_path, &project);
        // b.txt is still as the session left it; src/ is gone.
        fs::write(project.join("b.txt"), "bee").unwrap();
        fs::remove_dir_all(project.join("src")).unwrap();
        let roots = vec![Roots::home(&home_path)];
        let found = find(&roots, &project, i64::MIN);
        assert_eq!(found.same, 1);
        assert_eq!(found.rebuilt.len(), 1, "{found:?}");
        assert_eq!(found.rebuilt[0].0, PathBuf::from("src/a.txt"));
        assert_eq!(found.rebuilt[0].1, b"two\n");
        let to = write(&project, "2026-11-16-10-42", &found.rebuilt).unwrap();
        assert_eq!(to, home_path.join("api.recovered-2026-11-16-10-42"));
        assert_eq!(fs::read(to.join("src/a.txt")).unwrap(), b"two\n");
        // The project itself is as the agent left it.
        assert!(!project.join("src").exists());
        // A second run never writes into the first one's folder.
        let again = write(&project, "2026-11-16-10-42", &found.rebuilt).unwrap();
        assert_eq!(again, home_path.join("api.recovered-2026-11-16-10-42-2"));
        // A project deleted whole is still found.
        fs::remove_dir_all(&project).unwrap();
        let found = find(&roots, &project, i64::MIN);
        assert_eq!(found.rebuilt.len(), 2, "{found:?}");
        // Nothing edited since a later time.
        assert!(find(&roots, &project, i64::MAX).rebuilt.is_empty());
        let report = found.report(&project, Some(&to), &home_path);
        assert!(report.starts_with("Rebuilt 2 files into "), "{report}");
    }

    // The session then runs `rm -rf src b.txt`, and claude logs what the
    // command did to each file as a change that took every line out. The
    // files come back as the edits before it left them; one whose lines
    // the command's record doesn't match is refused.
    #[test]
    fn files_a_logged_rm_took_out_come_back_from_the_edit_before_it() {
        let home = tempfile::tempdir().unwrap();
        let home_path = core::canonical(home.path());
        let project = home_path.join("api");
        fs::create_dir_all(project.join("src")).unwrap();
        let path = session(&home_path, &project);
        let (a, b) = (project.join("src/a.txt"), project.join("b.txt"));
        let taken = |file: &Path, lines: &[&str]| {
            let lines: Vec<String> = lines.iter().map(|l| format!("-{l}")).collect();
            json!({"filePath": file, "hunks": [{"oldStart": 1, "oldLines": lines.len(),
                "newStart": 0, "newLines": 0, "lines": lines}]})
        };
        line(
            &path,
            json!({"type": "assistant", "timestamp": "2026-11-10T10:00:07.000Z", "cwd": project,
                "sessionId": "rcvr-0001", "message": {"role": "assistant", "content": [
                    {"type": "tool_use", "id": "t4", "name": "Bash",
                        "input": {"command": "rm -rf src b.txt"}}]}}),
        );
        line(
            &path,
            json!({"type": "user", "timestamp": "2026-11-10T10:00:08.000Z", "cwd": project,
                "sessionId": "rcvr-0001", "message": {"role": "user", "content": [
                    {"type": "tool_result", "tool_use_id": "t4", "content": ""}]},
                "toolUseResult": {"stdout": "", "bashEditDiff": {"files": [
                    taken(&a, &["two"]), taken(&b, &["not what b held"])]}}}),
        );
        let roots = vec![Roots::home(&home_path)];
        let found = find(&roots, &project, i64::MIN);
        assert_eq!(found.rebuilt.len(), 1, "{found:?}");
        assert_eq!(found.rebuilt[0].0, PathBuf::from("src/a.txt"));
        assert_eq!(found.rebuilt[0].1, b"two\n");
        assert_eq!(found.refused.len(), 1, "{found:?}");
        assert_eq!(found.refused[0].0, PathBuf::from("b.txt"));
        assert!(found.refused[0].1.contains("a command"), "{found:?}");
        // Nothing in the folder was written.
        assert!(!a.exists() && !b.exists());
    }

    // A path a transcript names under the folder that climbs out of it, or
    // starts at the root, is never rebuilt, so nothing is written outside
    // the new folder.
    #[test]
    fn only_paths_inside_the_folder_are_rebuilt() {
        assert!(plain(Path::new("src/a.txt")));
        assert!(!plain(Path::new("../b.txt")));
        assert!(!plain(Path::new("src/../../b.txt")));
        assert!(!plain(Path::new("/etc/hosts")));
        assert!(!plain(Path::new("./a.txt")));
    }

    // A project whose folder above is gone too: recover says so and makes
    // no folder outside its own.
    #[test]
    fn recover_makes_no_folder_above_the_project_when_that_is_gone_too() {
        let home = tempfile::tempdir().unwrap();
        let home_path = core::canonical(home.path());
        let project = home_path.join("gone/api");
        let rebuilt = vec![(PathBuf::from("a.txt"), b"a\n".to_vec(), String::new())];
        let err = write(&project, "2026-11-16-10-42", &rebuilt).unwrap_err();
        assert!(err.contains("is gone too"), "{err}");
        assert!(!home_path.join("gone").exists());
    }

    #[test]
    fn the_folder_is_needed_and_since_takes_a_value() {
        assert!(parse(Vec::<String>::new()).is_err());
        let ask = parse(["~/api".to_string(), "--since=2d".into()])
            .unwrap()
            .unwrap();
        assert_eq!(ask.since.as_deref(), Some("2d"));
        assert!(parse(["a".to_string(), "b".into()]).is_err());
        assert!(parse(["--help".to_string()]).unwrap().is_none());
    }
}
