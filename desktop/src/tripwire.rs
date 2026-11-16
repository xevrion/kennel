// The tripwire: while an agent works, kennel reads the shell commands it
// queues from its transcript (kennel::risk::calls_since). One that can
// destroy files (kennel::risk::classify) gets a fresh undo copy right away,
// ahead of the others (undo::urgent), and when the turn ends kennel compares
// that copy with the folder: past `ALARM` files deleted or emptied, a toast
// says so and opens the timeline. It is a best effort: it never stops a
// command, a command auto-approved may run before the copy has read the
// folder (the copy then says After), and one that hides what it does passes
// unseen. ui/tripwire.rs runs it; nothing here touches a window.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Instant;

use kennel::paths::tilde;
use kennel::provider::Provider;
use kennel::risk::{self, Kind, Queued, Risk};
use kennel::snapshots::{Diff, Entry, Files};
use kennel::text::{fit, mask_command};

// Files deleted or emptied by a turn the tripwire saw before kennel says so.
pub const ALARM: u32 = 50;
// How much of a command a toast shows.
const SHOWN: usize = 60;

// One tab's transcript, read from where the last read stopped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Watch {
    pub path: PathBuf,
    pub provider: Provider,
    // None until the first read, which starts at the end: what the session
    // ran before kennel watched it is not news.
    pub offset: Option<u64>,
}

// A command the tripwire saw in one tab's turn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fired {
    pub folder: PathBuf,
    pub command: String,
    pub kind: Kind,
    pub asked: Instant,
    // The copy taken for it, once it is kept.
    pub snapshot: Option<String>,
    // The turn it was in has ended.
    pub ended: bool,
}

#[derive(Default)]
pub struct Tripwire {
    pub watches: HashMap<u64, Watch>,
    // The first command seen in each tab's turn, until the turn is judged.
    pub fired: HashMap<u64, Fired>,
    // A read of the transcripts is under way.
    pub reading: bool,
}

// A command that can destroy files, as one tab's agent queued it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hit {
    pub command: String,
    // It had run already when kennel read it.
    pub ran: bool,
    pub risks: Vec<Risk>,
}

// The commands among `calls` that can destroy files, run in `cwd`.
pub fn hits(calls: &[Queued], cwd: &Path, home: &Path) -> Vec<Hit> {
    calls
        .iter()
        .filter_map(|call| {
            let risks = risk::classify(&call.command, cwd, home);
            (!risks.is_empty()).then(|| Hit {
                command: call.command.clone(),
                ran: call.ran,
                risks,
            })
        })
        .collect()
}

// "rm -rf ~/old is outside what undo covers", for a command aimed at a
// path the tab's folder doesn't hold.
pub fn outside(hit: &Hit, cwd: &Path, home: &Path) -> Option<String> {
    let risk = hit.risks.iter().find(|r| r.outside)?;
    let path = risk.paths.iter().find(|p| !p.starts_with(cwd))?;
    Some(format!(
        "{} reaches {}, outside what undo covers",
        shown(&hit.command),
        tilde(path, home)
    ))
}

// A command as a toast or a timeline row shows it: secrets masked, on one
// line, cut short.
pub fn shown(command: &str) -> String {
    let masked = mask_command(command);
    let one_line = masked.split_whitespace().collect::<Vec<_>>().join(" ");
    fit(&one_line, SHOWN)
}

// What a turn did to the files the copy before its command had: deleted,
// and emptied (a file that had bytes and has none).
pub fn damage(before: &Files, now: &Files) -> (usize, usize) {
    let diff: Diff = kennel::snapshots::diff(before, now);
    let emptied = diff
        .changed
        .iter()
        .filter(|path| {
            let was: Option<&Entry> = before.get(path.as_str());
            let is: Option<&Entry> = now.get(path.as_str());
            was.is_some_and(|e| e.size > 0) && is.is_some_and(|e| e.size == 0)
        })
        .count();
    (diff.deleted.len(), emptied)
}

// The alarm's words, when a turn deleted or emptied at least `at` files:
// "claude in api deleted 1,204 files after rm -rf build".
pub fn alarm(
    who: &str,
    fired: &Fired,
    (deleted, emptied): (usize, usize),
    at: u32,
) -> Option<String> {
    let at = at.max(1) as usize;
    if deleted + emptied < at {
        return None;
    }
    let mut parts = Vec::new();
    if deleted > 0 {
        parts.push(format!("deleted {}", files(deleted)));
    }
    if emptied > 0 {
        parts.push(format!("emptied {}", files(emptied)));
    }
    Some(format!(
        "{who} {} after {}",
        parts.join(" and "),
        shown(&fired.command)
    ))
}

// "1 file", "1,204 files".
fn files(n: usize) -> String {
    if n == 1 {
        return "1 file".into();
    }
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    format!("{out} files")
}

#[cfg(test)]
mod tests {
    use super::*;
    use kennel::snapshots::Kind as FileKind;

    fn entry(size: u64) -> Entry {
        Entry {
            kind: FileKind::File,
            size,
            mtime: 0,
            stamp: 0,
            mode: 0o644,
            hash: format!("{size}"),
            target: String::new(),
        }
    }

    fn files_of(list: &[(&str, u64)]) -> Files {
        list.iter()
            .map(|(p, s)| (p.to_string(), entry(*s)))
            .collect()
    }

    fn fired(command: &str) -> Fired {
        Fired {
            folder: PathBuf::from("/w/api"),
            command: command.into(),
            kind: Kind::Remove,
            asked: Instant::now(),
            snapshot: None,
            ended: true,
        }
    }

    #[test]
    fn only_commands_that_can_destroy_files_are_hits() {
        let calls = vec![
            Queued {
                call: "a".into(),
                command: "cargo test".into(),
                ran: true,
            },
            Queued {
                call: "b".into(),
                command: "rm -rf build".into(),
                ran: false,
            },
        ];
        let hits = hits(&calls, Path::new("/w/api"), Path::new("/h"));
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].command, "rm -rf build");
        assert!(!hits[0].ran);
    }

    #[test]
    fn a_command_outside_the_folder_names_where_it_reaches() {
        let calls = vec![Queued {
            call: "a".into(),
            command: "rm -rf ~/old".into(),
            ran: false,
        }];
        let hits = hits(&calls, Path::new("/h/w/api"), Path::new("/h"));
        assert_eq!(
            outside(&hits[0], Path::new("/h/w/api"), Path::new("/h")).as_deref(),
            Some("rm -rf ~/old reaches ~/old, outside what undo covers")
        );
        let inside = super::hits(
            &[Queued {
                call: "b".into(),
                command: "rm -rf build".into(),
                ran: false,
            }],
            Path::new("/h/w/api"),
            Path::new("/h"),
        );
        assert_eq!(
            outside(&inside[0], Path::new("/h/w/api"), Path::new("/h")),
            None
        );
    }

    #[test]
    fn damage_counts_deleted_and_emptied_files() {
        let before = files_of(&[("a", 10), ("b", 5), ("c", 0), ("d", 3)]);
        let now = files_of(&[("b", 0), ("c", 0), ("d", 4), ("e", 1)]);
        assert_eq!(damage(&before, &now), (1, 1));
    }

    #[test]
    fn the_alarm_sounds_only_past_its_count_and_says_what_happened() {
        let f = fired("rm -rf build");
        assert_eq!(alarm("claude in api", &f, (3, 0), 50), None);
        assert_eq!(
            alarm("claude in api", &f, (1204, 0), 50).as_deref(),
            Some("claude in api deleted 1,204 files after rm -rf build")
        );
        assert_eq!(
            alarm("codex", &f, (49, 1), 50).as_deref(),
            Some("codex deleted 49 files and emptied 1 file after rm -rf build")
        );
    }

    // A stand-in agent logs `rm -rf src` and then runs it with the system's
    // shell, the way an agent auto-approved would: the copy the tripwire
    // asked for in between holds every file, the alarm counts them, and a
    // restore from that copy brings them all back.
    #[test]
    fn a_queued_rm_rf_gets_a_copy_first_and_the_alarm_and_a_restore_after() {
        use kennel::snapshots::{Label, Options, Pick, Store, Taken, Why};
        use std::time::Duration;

        let state = tempfile::tempdir().unwrap();
        let project = tempfile::tempdir().unwrap();
        let home = tempfile::tempdir().unwrap();
        let folder = kennel::platform::canonical(project.path());
        for n in 0..60 {
            let dir = folder.join("src").join(format!("m{}", n % 6));
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join(format!("f{n}.rs")), format!("fn f{n}() {{}}\n")).unwrap();
        }
        let transcript = state.path().join("session.jsonl");
        let call = serde_json::json!({"type": "assistant", "message": {"content": [
            {"type": "tool_use", "id": "t1", "name": "Bash", "input": {"command": "rm -rf src"}}
        ]}});
        std::fs::write(&transcript, format!("{call}\n")).unwrap();

        let (calls, _) = kennel::risk::calls_since(Provider::Claude, &transcript, 0).unwrap();
        let hits = hits(&calls, &folder, home.path());
        assert_eq!(hits.len(), 1);
        assert!(!hits[0].ran);

        let mut keeper = crate::undo::Keeper::start(state.path().to_path_buf());
        let asked = Instant::now();
        keeper.keep(crate::undo::Job {
            tab: 1,
            folder: folder.clone(),
            label: Label {
                why: Why::BeforeCommand,
                command: Some(hits[0].command.clone()),
                ..Label::default()
            },
            options: Options::default(),
            asked,
            holds: false,
        });
        let kept = keeper.kept.recv_blocking().unwrap();
        assert!(kept.began >= asked);
        let snapshot = match kept.result.unwrap() {
            Taken::New(s) | Taken::Unchanged(s) => s,
        };
        assert_eq!(snapshot.label.why, Why::BeforeCommand);
        assert!(!snapshot.label.late);

        let ran = std::process::Command::new("sh")
            .args(["-c", "rm -rf src"])
            .current_dir(&folder)
            .status()
            .unwrap();
        assert!(ran.success());
        std::thread::sleep(Duration::from_millis(20));

        let store = Store::open(state.path(), &folder).unwrap();
        let before = store.files(&snapshot).unwrap();
        let now = store.current(&Options::default()).unwrap().files;
        let damage = damage(&before, &now);
        assert_eq!(damage, (60, 0));
        let fired = Fired {
            snapshot: Some(snapshot.id.clone()),
            ..fired("rm -rf src")
        };
        assert_eq!(
            alarm("claude", &fired, damage, ALARM).as_deref(),
            Some("claude deleted 60 files after rm -rf src")
        );
        let plan = store
            .plan(&snapshot.id, &Pick::All, false, &Options::default())
            .unwrap();
        store
            .restore(&plan, Label::default(), &Options::default())
            .unwrap();
        let back = store.current(&Options::default()).unwrap().files;
        assert!(kennel::snapshots::diff(&before, &back).is_empty());
    }

    #[test]
    fn a_shown_command_is_one_short_line_with_secrets_masked() {
        let long = format!("rm -rf {}", "a/".repeat(100));
        assert!(shown(&long).chars().count() <= SHOWN);
        assert_eq!(shown("rm -rf\n  build"), "rm -rf build");
    }
}
