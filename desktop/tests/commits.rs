// `kennel-desktop commits` from the outside, in a throwaway home, so what it
// prints is checked where people read it.

use std::process::Command;

#[test]
fn a_refused_plan_says_why() {
    let home = tempfile::tempdir().unwrap();
    let folder = home.path().join("plain");
    std::fs::create_dir(&folder).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_kennel-desktop"))
        .args(["commits", "--dry-run"])
        .arg(&folder)
        .env("HOME", home.path())
        .env("KENNEL_STATE_DIR", home.path().join("state"))
        .env("CLAUDE_CONFIG_DIR", home.path().join("claude"))
        .env("CODEX_HOME", home.path().join("codex"))
        .env("GIT_CEILING_DIRECTORIES", home.path())
        .current_dir(&folder)
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success());
    assert!(
        stderr.contains("kennel-desktop commits: not in a Git repository"),
        "{stderr}"
    );
}
