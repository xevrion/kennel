// What a restart has to keep, with many tabs and many restarts: every tab
// back, each on its exact session, against a throwaway home and state
// folder, never the user's.

use super::*;
use std::fs;

fn spec(name: &str, cwd: &Path, provider: Provider, session: Option<String>) -> TabSpec {
    TabSpec {
        chosen_account: None,
        resume: None,
        name: Some(name.to_string()),
        cwd: cwd.to_path_buf(),
        provider,
        session,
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

fn id(kind: u32, i: usize) -> String {
    format!("{kind:08x}-0000-4000-8000-{i:012x}")
}

// Every tab's name and the command waking it runs now, as a quit, a crash
// or a reboot leaves it: asleep, started by kennel's next start.
fn wake_all(k: &mut Kennel) -> Vec<(String, String, Vec<String>)> {
    (0..k.tabs.len())
        .map(|index| {
            k.tabs[index].stop();
            let launch = k.launch(index, false).expect("the tab didn't wake");
            (k.tabs[index].name(), launch.program, launch.args)
        })
        .collect()
}

// 50 tabs as a long day leaves them: claude tabs with transcripts, claude
// tabs whose session nobody typed in yet, codex tabs that learned their
// rollout, and shells. Each start of kennel wakes each on its own session,
// ten restarts in a row, and none of them drifts.
#[test]
fn fifty_tabs_wake_on_their_exact_sessions_after_every_restart() {
    let home = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let state_dir = home.path().join("state");
    let codex = home.path().join(".codex");
    let project = home.path().join(".claude/projects/-w");
    fs::create_dir_all(&project).unwrap();
    let (shell, shell_args) = kennel::platform::default_shell();
    let mut wanted = Vec::new();
    let mut tabs = Vec::new();
    for i in 0..50 {
        let name = format!("tab {i}");
        let (provider, session, program, args) = match i % 5 {
            0 | 1 => {
                let id = id(0xc1a0de, i);
                fs::write(project.join(format!("{id}.jsonl")), "{}\n").unwrap();
                let args = vec!["--resume".to_string(), id.clone()];
                (Provider::Claude, Some(id), "claude".to_string(), args)
            }
            2 => {
                let id = id(0x0e3a, i);
                let args = vec!["--session-id".to_string(), id.clone()];
                (Provider::Claude, Some(id), "claude".to_string(), args)
            }
            3 => {
                let id = id(0xc0de, i);
                let args = vec!["resume".to_string(), id.clone()];
                (Provider::Codex, Some(id), "codex".to_string(), args)
            }
            _ => (Provider::Shell, None, shell.clone(), shell_args.clone()),
        };
        let mut tab = spec(&name, work.path(), provider, session);
        if provider == Provider::Codex {
            tab.account = Some(codex.clone());
        }
        tabs.push(tab);
        wanted.push((name, program, args));
    }
    let saved = State {
        active: 17,
        tabs,
        ..State::default()
    };
    state::save(&state_dir, &saved).unwrap();
    for restart in 0..10 {
        let (mut k, warning) = Kennel::load(state_dir.clone(), home.path().into(), "/".into());
        assert_eq!(warning, None, "restart {restart}");
        assert_eq!(k.tabs.len(), 50, "restart {restart}");
        assert_eq!(k.tab().map(|t| t.name()), Some("tab 17".into()));
        assert_eq!(wake_all(&mut k), wanted, "restart {restart}");
        k.save().unwrap();
    }
}

// codex 0.157 and later run one shared server per account, so a tab learns
// its rollout by time (launch::codex_served). Once it has, a restart wakes
// it on that rollout, and each tab on its own, never its neighbour's.
#[test]
fn codex_tabs_under_the_shared_server_wake_on_their_own_sessions_after_a_restart() {
    let home = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let state_dir = home.path().join("state");
    let codex = home.path().join(".codex");
    let server = codex.join("app-server-daemon");
    fs::create_dir_all(&server).unwrap();
    fs::write(server.join("daemon.pid"), r#"{"pid":4242}"#).unwrap();
    let (mut k, _) = Kennel::load(state_dir.clone(), home.path().into(), "/".into());
    let now = Instant::now();
    for (name, pid) in [("one", 1), ("two", 2)] {
        let index = k.insert(spec(name, work.path(), Provider::Codex, None), None);
        let launch = k.launch(index, false).unwrap();
        assert_eq!(
            (launch.program.as_str(), &launch.args[..]),
            ("codex", &[][..])
        );
        k.tabs[index].began(Some(pid), now);
    }
    let (one, two) = (id(0xc0de, 1), id(0xc0de, 2));
    // Today's folder (UTC), where kennel looks for a new rollout.
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let (y, m, d) = kennel::text::civil_from_days((secs / 86_400) as i64);
    let day = codex.join(format!("sessions/{y}/{m:02}/{d:02}"));
    fs::create_dir_all(&day).unwrap();
    for (id, stamp) in [
        (&one, "2999-01-01T00:00:01.000Z"),
        (&two, "2999-01-01T00:00:02.000Z"),
    ] {
        let meta = serde_json::json!({
            "type": "session_meta",
            "payload": { "id": id, "timestamp": stamp, "cwd": work.path() },
        });
        let path = day.join(format!("rollout-2999-01-01T00-00-00-{id}.jsonl"));
        fs::write(path, format!("{meta}\n")).unwrap();
    }
    // Their trees hold their terminals and nothing of codex's. Both began
    // together, so by time neither may take either rollout until one of
    // them learned its own some other way.
    let look = |k: &mut Kennel, at: Instant| {
        let ids: Vec<u64> = k.tabs.iter().map(|t| t.id).collect();
        for id in ids {
            k.set_activity(id, Activity::Idle);
            k.set_activity(id, Activity::Working);
            k.look_again(id, at);
        }
        let found = k
            .due(at + DISCOVER_EVERY)
            .look_up_with(|_| Some(vec![PathBuf::from("/dev/null")]));
        k.learn(found, at + DISCOVER_EVERY)
    };
    look(&mut k, now);
    k.tabs[0].spec.session = Some(one.clone());
    k.tabs[0].discovery = None;
    assert!(look(&mut k, now + Duration::from_secs(5)));
    assert_eq!(k.tabs[1].spec.session.as_deref(), Some(two.as_str()));
    k.save().unwrap();
    for restart in 0..3 {
        let (mut k, warning) = Kennel::load(state_dir.clone(), home.path().into(), "/".into());
        assert_eq!(warning, None);
        let woke = wake_all(&mut k);
        let resumes = |id: &str| ("codex".to_string(), vec!["resume".to_string(), id.into()]);
        assert_eq!(
            (woke[0].1.clone(), woke[0].2.clone()),
            resumes(&one),
            "{restart}"
        );
        assert_eq!(
            (woke[1].1.clone(), woke[1].2.clone()),
            resumes(&two),
            "{restart}"
        );
        k.save().unwrap();
    }
}
