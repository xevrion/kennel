// `kennel-desktop usage --json` as a script runs it: the real binary,
// against a fake home whose Claude and Codex sessions are written by hand,
// with its own state folder and the clock read in UTC, so which day each
// call falls on is known.

use std::fs;
use std::path::Path;
use std::process::Command;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use kennel::text::{civil_from_days, mask_secrets};
use serde_json::{Value, json};

const DAY: i64 = 86_400;
// A prompt with a key in it, which the output masks.
const SECRET: &str = "use sk-ant-api03-abcdefghijklmnopqrstuvwxyz0123 for the deploy";

fn iso(at: i64) -> String {
    let (y, m, d) = civil_from_days(at.div_euclid(DAY));
    let s = at.rem_euclid(DAY);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.000Z",
        s / 3600,
        s / 60 % 60,
        s % 60
    )
}

fn date(day: i64) -> String {
    let (y, m, d) = civil_from_days(day);
    format!("{y:04}-{m:02}-{d:02}")
}

fn write(path: &Path, lines: &[Value]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let text: String = lines.iter().map(|l| format!("{l}\n")).collect();
    fs::write(path, text).unwrap();
}

fn prompt(cwd: &Path, id: &str, text: &str, at: i64) -> Value {
    json!({"type": "user", "cwd": cwd, "sessionId": id, "version": "2.1.3",
        "timestamp": iso(at), "message": {"role": "user", "content": text}})
}

fn answer(cwd: &Path, id: &str, msg: &str, at: i64, input: u64, output: u64) -> Value {
    json!({"type": "assistant", "cwd": cwd, "sessionId": id, "version": "2.1.3",
        "timestamp": iso(at), "message": {"id": msg, "role": "assistant",
        "model": "claude-sonnet-4-5", "content": [{"type": "text", "text": "ok"}],
        "usage": {"input_tokens": input, "cache_creation_input_tokens": 0,
        "cache_read_input_tokens": 0, "output_tokens": output}}})
}

fn usage(home: &Path, args: &[&str]) -> Value {
    let out = Command::new(env!("CARGO_BIN_EXE_kennel-desktop"))
        .arg("usage")
        .args(args)
        // A folder named on the command line is found from here.
        .current_dir(home)
        .env("HOME", home)
        .env("USERPROFILE", home)
        .env("CLAUDE_CONFIG_DIR", home.join(".claude"))
        .env("CODEX_HOME", home.join(".codex"))
        .env("KENNEL_STATE_DIR", home.join("state"))
        .env("TZ", "UTC")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}

#[test]
fn usage_json_names_each_projects_share_its_days_and_its_sessions() {
    let tmp = tempfile::tempdir().unwrap();
    let home = kennel::platform::canonical(tmp.path());
    let (api, web) = (home.join("api"), home.join("web"));
    fs::create_dir_all(&api).unwrap();
    fs::create_dir_all(&web).unwrap();
    // The binary works out today itself, so a run that crossed midnight
    // would expect the wrong days: close to it, wait for it to pass.
    let secs = || {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs() as i64
    };
    let left = DAY - secs().rem_euclid(DAY);
    if left < 300 {
        std::thread::sleep(Duration::from_secs(left as u64 + 1));
    }
    let now = secs();
    let today = now.div_euclid(DAY);
    let midnight = today * DAY;
    let projects = home.join(".claude/projects");
    let a = "11111111-1111-4111-8111-111111111111";
    let b = "22222222-2222-4222-8222-222222222222";
    let c = "33333333-3333-4333-8333-333333333333";
    // Two days back and today in api; yesterday in web, with a key in what
    // was asked.
    write(
        &projects.join("-api").join(format!("{a}.jsonl")),
        &[
            prompt(&api, a, "fix the login flow", midnight - 2 * DAY + 43_200),
            answer(&api, a, "m1", midnight - 2 * DAY + 43_201, 1000, 0),
            answer(&api, a, "m2", midnight, 200, 100),
        ],
    );
    write(
        &projects.join("-web").join(format!("{b}.jsonl")),
        &[
            prompt(&web, b, SECRET, midnight - DAY + 3600),
            answer(&web, b, "m3", midnight - DAY + 3601, 300, 0),
        ],
    );
    write(
        &home.join(format!(
            ".codex/sessions/2026/11/01/rollout-2026-11-01T10-00-00-{c}.jsonl"
        )),
        &[
            json!({"timestamp": iso(midnight), "type": "session_meta", "payload": {"id": c,
                "cwd": api, "originator": "codex_cli_rs", "cli_version": "0.50.0"}}),
            json!({"timestamp": iso(midnight), "type": "event_msg", "payload": {"type": "user_message",
                "message": "add a test"}}),
            json!({"timestamp": iso(midnight), "type": "event_msg", "payload": {"type": "token_count",
                "info": {"total_token_usage": {"input_tokens": 1000, "cached_input_tokens": 0,
                "output_tokens": 0, "total_tokens": 1000}, "last_token_usage": {"input_tokens": 1000,
                "cached_input_tokens": 0, "output_tokens": 0, "total_tokens": 1000}}}}),
        ],
    );
    let got = usage(&home, &["--json"]);
    let days: Vec<String> = (today - 6..=today).map(date).collect();
    let session = |id: &str, cwd: &Path, title: &str, calls, share| json!({"session": id, "cwd": cwd, "title": title, "calls": calls, "share": share});
    // Each account its own whole, never added together: claude's 2000 is
    // api's 1700 and web's 300, and codex's 1000 all api's.
    let want = json!({
        "since": iso(midnight - 6 * DAY),
        "days": days,
        "folder": null,
        "note": "Estimated from token counts; plans don't publish how they count.",
        "unread": [],
        "accounts": [
            {
                "agent": "claude",
                "account": home.join(".claude"),
                "projects": [
                    {
                        "project": api,
                        "name": "api",
                        "share": 85.0,
                        "by_day": [0.0, 0.0, 0.0, 0.0, 50.0, 0.0, 35.0],
                        "sessions": [session(a, &api, "fix the login flow", 2, 85.0)],
                    },
                    {
                        "project": web,
                        "name": "web",
                        "share": 15.0,
                        "by_day": [0.0, 0.0, 0.0, 0.0, 0.0, 15.0, 0.0],
                        "sessions": [session(b, &web, &mask_secrets(SECRET), 1, 15.0)],
                    },
                ],
            },
            {
                "agent": "codex",
                "account": home.join(".codex"),
                "projects": [
                    {
                        "project": api,
                        "name": "api",
                        "share": 100.0,
                        "by_day": [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 100.0],
                        "sessions": [session(c, &api, "add a test", 1, 100.0)],
                    },
                ],
            },
        ],
    });
    assert_eq!(got, want);
    let title = got["accounts"][0]["projects"][1]["sessions"][0]["title"]
        .as_str()
        .unwrap();
    assert!(!title.contains("abcdefghijklmnop"), "{title}");

    // One folder lists only its project, still as shares of its account.
    let web_only = usage(&home, &["--json", "web", "--by", "session"]);
    assert_eq!(web_only["folder"], json!(web));
    let accounts = web_only["accounts"].as_array().unwrap();
    assert_eq!(accounts.len(), 1);
    assert_eq!(accounts[0]["sessions"].as_array().unwrap().len(), 1);
    assert_eq!(accounts[0]["sessions"][0]["share"], json!(15.0));
    let by_day = usage(&home, &["--json", "--by", "day", "--since", "14d"]);
    assert_eq!(by_day["days"].as_array().unwrap().len(), 14);
    // Today: claude's 700 of 2000 in api, and all of codex's.
    let claude = &by_day["accounts"][0]["by_day"];
    assert_eq!(claude[13]["share"], json!(35.0));
    assert_eq!(claude[12]["share"], json!(15.0));
    assert_eq!(by_day["accounts"][1]["by_day"][13]["share"], json!(100.0));
}

#[test]
fn usage_text_puts_each_account_under_its_own_heading() {
    let tmp = tempfile::tempdir().unwrap();
    let home = kennel::platform::canonical(tmp.path());
    let api = home.join("api");
    fs::create_dir_all(&api).unwrap();
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    let a = "11111111-1111-4111-8111-111111111111";
    write(
        &home
            .join(".claude/projects/-api")
            .join(format!("{a}.jsonl")),
        &[
            prompt(&api, a, "fix the login flow", now - 60),
            answer(&api, a, "m1", now - 59, 1000, 0),
        ],
    );
    let out = Command::new(env!("CARGO_BIN_EXE_kennel-desktop"))
        .arg("usage")
        .env("HOME", &home)
        .env("USERPROFILE", &home)
        .env("CLAUDE_CONFIG_DIR", home.join(".claude"))
        .env("CODEX_HOME", home.join(".codex"))
        .env("KENNEL_STATE_DIR", home.join("state"))
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    // ~/.claude as this system writes it: ~\.claude on Windows.
    let account = format!("claude ~{}.claude", kennel::platform::SEPARATORS[0]);
    assert!(text.contains(&format!("\n{account}\n")), "{text}");
    assert!(text.contains("accounts aren't added together"), "{text}");
    assert!(text.contains("100%"), "{text}");

    // A folder whose project used nothing says so under the headers.
    let web = home.join("web");
    fs::create_dir_all(&web).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_kennel-desktop"))
        .args(["usage", "web"])
        .current_dir(&home)
        .env("HOME", &home)
        .env("USERPROFILE", &home)
        .env("CLAUDE_CONFIG_DIR", home.join(".claude"))
        .env("CODEX_HOME", home.join(".codex"))
        .env("KENNEL_STATE_DIR", home.join("state"))
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(
        text.contains("No token counts for web in the last 7 days"),
        "{text}"
    );
    assert!(!text.contains(&account), "{text}");
}

#[test]
fn usage_with_nothing_used_says_so() {
    let tmp = tempfile::tempdir().unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_kennel-desktop"))
        .arg("usage")
        .env("HOME", tmp.path())
        .env("USERPROFILE", tmp.path())
        .env("CLAUDE_CONFIG_DIR", tmp.path().join(".claude"))
        .env("CODEX_HOME", tmp.path().join(".codex"))
        .env("KENNEL_STATE_DIR", tmp.path().join("state"))
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(
        text.contains("No token counts in the last 7 days"),
        "{text}"
    );
    assert!(
        text.contains("plans don't publish how they count"),
        "{text}"
    );
}
