// The holder spike from the outside: every client here is its own
// `kennel-desktop holder ...` process that ends, as an app that quits or
// crashes does, while the holder and its stand-in agents go on. Only with
// `--features holder`; the stand-ins are shell scripts.
#![cfg(feature = "holder")]

use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::thread;
use std::time::{Duration, Instant};

const EXE: &str = env!("CARGO_BIN_EXE_kennel-desktop");
// Every client here is quick; one that is not is a bug, not a wait.
const CLIENT_WAIT: Duration = Duration::from_secs(20);

fn holder(state: &Path, args: &[&str]) -> Output {
    let mut child = Command::new(EXE)
        .arg("holder")
        .args(args)
        .env("KENNEL_STATE_DIR", state)
        .env("HOME", state)
        .current_dir(state)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let started = Instant::now();
    while child.try_wait().unwrap().is_none() {
        if started.elapsed() > CLIENT_WAIT {
            let _ = child.kill();
            panic!("holder {args:?} did not finish");
        }
        thread::sleep(Duration::from_millis(20));
    }
    child.wait_with_output().unwrap()
}

fn ok(state: &Path, args: &[&str]) -> (String, String) {
    let out = holder(state, args);
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(out.status.success(), "{args:?}: {stderr}");
    (stdout, stderr)
}

// Where an attach got to, from what it says on stderr: "at N".
fn at(stderr: &str) -> u64 {
    let line = stderr.lines().find_map(|l| l.strip_prefix("at ")).unwrap();
    line.split(',').next().unwrap().parse().unwrap()
}

fn wait_for(what: impl Fn() -> bool) {
    let started = Instant::now();
    while !what() {
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "never happened"
        );
        thread::sleep(Duration::from_millis(20));
    }
}

// Quits the holder however the test ends, so none is left behind.
struct Holder<'a>(&'a Path);

impl Drop for Holder<'_> {
    fn drop(&mut self) {
        let _ = holder(self.0, &["quit"]);
    }
}

#[test]
fn an_agent_outlives_the_client_that_started_it_and_the_next_one_gets_what_it_missed() {
    let tmp = tempfile::tempdir().unwrap();
    let state = tmp.path();
    let _holder = Holder(state);
    let agent = "printf 'ready\\n'; read -r go; i=1; \
                 while [ $i -le 5 ]; do printf 'tick %s\\n' $i; sleep 0.1; i=$((i+1)); done; \
                 printf 'finished\\n'; read -r end; sleep 0.5; printf 'bye\\n'; exit 4";
    // This client starts the holder and ends.
    ok(
        state,
        &["spawn", "t1", "--size", "80x24", "--", "sh", "-c", agent],
    );

    let (seen, said) = ok(
        state,
        &["attach", "t1", "--send", "go", "--until", "tick 1"],
    );
    assert!(seen.contains("ready") && seen.contains("tick 1"), "{seen}");
    let left_at = at(&said);
    // The rest comes out while no client runs at all.
    thread::sleep(Duration::from_millis(1200));
    let (listing, _) = ok(state, &["list"]);
    assert!(
        listing.contains(r#""id":"t1""#) && listing.contains(r#""exited":null"#),
        "{listing}"
    );

    let since = left_at.to_string();
    let (missed, said) = ok(
        state,
        &["attach", "t1", "--since", &since, "--until", "finished"],
    );
    assert!(
        missed.contains("tick 2") && missed.contains("tick 5"),
        "{missed}"
    );
    assert!(
        !missed.contains("tick 1") && !missed.contains("ready"),
        "{missed}"
    );
    assert!(said.starts_with(&format!("from {since}\n")), "{said}");

    // It ends while nobody watches; the next client hears its last words.
    let (_, _) = ok(
        state,
        &["attach", "t1", "--send", "done", "--until", "finished"],
    );
    wait_for(|| ok(state, &["list"]).0.contains(r#""exited":4"#));
    let (last, said) = ok(state, &["attach", "t1", "--since", &since]);
    assert!(last.contains("bye"), "{last}");
    assert!(said.contains("exited 4"), "{said}");
    // Nothing runs and nobody is attached: the holder has gone.
    wait_for(|| !holder(state, &["list"]).status.success());
}

#[test]
fn a_second_holder_for_the_same_kennel_stays_out() {
    let tmp = tempfile::tempdir().unwrap();
    let state = tmp.path();
    let _holder = Holder(state);
    ok(state, &["spawn", "t1", "--", "sh", "-c", "read -r never"]);
    // Started by hand while one runs, it finds the lock taken and ends.
    let second = holder(state, &["serve"]);
    assert!(second.status.success());
    let (listing, _) = ok(state, &["list"]);
    assert!(listing.contains(r#""id":"t1""#), "{listing}");
    ok(state, &["quit"]);
    wait_for(|| !holder(state, &["list"]).status.success());
}

#[test]
fn a_client_killed_while_attached_leaves_the_agent_running() {
    let tmp = tempfile::tempdir().unwrap();
    let state = tmp.path();
    let _holder = Holder(state);
    let agent = "while read -r line; do echo \"got $line\"; done";
    ok(state, &["spawn", "t1", "--", "sh", "-c", agent]);
    // As a crash would end it: no detach, the socket simply closes.
    let mut client = Command::new(EXE)
        .args(["holder", "attach", "t1"])
        .env("KENNEL_STATE_DIR", state)
        .env("HOME", state)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    wait_for(|| ok(state, &["list"]).0.contains(r#""attached":true"#));
    client.kill().unwrap();
    client.wait().unwrap();
    wait_for(|| ok(state, &["list"]).0.contains(r#""attached":false"#));
    let (seen, _) = ok(
        state,
        &[
            "attach",
            "t1",
            "--send",
            "still here",
            "--until",
            "got still here",
        ],
    );
    assert!(seen.contains("got still here"), "{seen}");
}
