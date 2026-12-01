use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use kennel::sessions;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::platform::{console, process};

// Claude and Codex usage limits, read only the ways their own CLIs hand them
// out. kennel never reads or sends a login token: Anthropic's terms keep
// Claude subscription credentials to Claude Code and Claude.ai, so a third
// party app asking the usage API with them is out.
//
// - Claude Code passes rate_limits to its status line command on stdin (see
//   https://code.claude.com/docs/en/statusline). Claude tabs kennel starts
//   run `kennel-desktop statusline` as that command, which tells kennel and
//   then runs your own status line (see statusline.rs).
// - Claude Code also caches what it last fetched in .claude.json under
//   cachedUsageUtilization. Undocumented, so only that key is read, and
//   whatever it says is shown with its age.
// - Codex answers account/rateLimits/read over `codex app-server`, with its
//   own login. Its session rollouts carry the same numbers as of the last
//   turn, which is the fallback.

// How long codex app-server gets to answer. It took about 5 seconds when
// this was written, most of it starting up.
pub const CODEX_WAIT: Duration = Duration::from_secs(15);
// How long it gets to exit after SIGTERM before SIGKILL.
const STOP_GRACE: Duration = Duration::from_millis(500);
// Rollouts newest first, of which this many are read: a session started but
// never prompted carries no limits.
const ROLLOUTS: usize = 30;
const ROLLOUT_TAIL: u64 = 256 * 1024;

// One limit's window: how much of it is used, in percent, and when it
// starts over, in unix seconds.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Window {
    pub used: f64,
    #[serde(default)]
    pub resets_at: Option<i64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Limit {
    // "5 h", "Weekly", "Weekly Fable", "Monthly".
    pub name: String,
    pub window: Window,
}

// One account's limits, as of a time (unix seconds).
#[derive(Clone, Debug, PartialEq)]
pub struct Limits {
    pub limits: Vec<Limit>,
    pub as_of: i64,
    // Codex says which plan; for Claude it comes from .claude.json (its
    // account's plan name), since the status line does not.
    pub plan: Option<String>,
    // Read from a cache or an old rollout, not from the CLI just now.
    pub stale: bool,
}

impl Limits {
    // These limits laid over what the account said before. Claude drops a
    // window from its report once the window resets, so one this report
    // lacks is kept from before, where its bar then reads "has reset",
    // instead of vanishing until the next answer.
    pub fn over(self, before: Option<&Limits>) -> Limits {
        let Some(before) = before else {
            return self;
        };
        let mut limits: Vec<Limit> = before
            .limits
            .iter()
            .map(|old| {
                let new = self.limits.iter().find(|l| l.name == old.name);
                new.unwrap_or(old).clone()
            })
            .collect();
        for limit in &self.limits {
            if !limits.iter().any(|l| l.name == limit.name) {
                limits.push(limit.clone());
            }
        }
        // A report without the plan (Claude's status line) keeps the plan
        // the account said before.
        let plan = self.plan.clone().or_else(|| before.plan.clone());
        Limits {
            limits,
            plan,
            ..self
        }
    }
}

pub fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

// What a claude tab's status line command tells the running kennel, one
// line on the doorbell socket. Every field but the tab may be missing:
// rate_limits come only for Pro and Max plans and only after the first
// answer, and a newer claude may drop or rename any of them.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Report {
    pub tab: u64,
    // CLAUDE_CONFIG_DIR as claude had it, which says whose account it is;
    // None for the default ~/.claude.
    #[serde(default)]
    pub config: Option<String>,
    #[serde(default)]
    pub session: Option<String>,
    #[serde(default)]
    pub five_hour: Option<Window>,
    #[serde(default)]
    pub seven_day: Option<Window>,
    // Claude's own estimate in US dollars, at list price.
    #[serde(default)]
    pub cost: Option<f64>,
    // How full the context window is, in percent.
    #[serde(default)]
    pub context: Option<f64>,
    // How long the session has waited on the API in all, in milliseconds.
    // Claude runs its status line again on a timer, a key or a mode change
    // too, with the rate limits from its last answer; while this stays the
    // same no answer came, so the figures are no newer than before.
    #[serde(default)]
    pub api_ms: Option<f64>,
}

impl Report {
    // The few fields kennel shows, from the JSON claude writes to its status
    // line command. None when it is not a JSON object at all.
    pub fn from_status(input: &[u8], tab: u64, config: Option<String>) -> Option<Report> {
        let json: Value = serde_json::from_slice(input).ok()?;
        json.as_object()?;
        let window = |name: &str| {
            let w = json.get("rate_limits")?.get(name)?;
            Some(Window {
                used: number(w.get("used_percentage")?)?,
                // Whole seconds, though a fraction would still be a time.
                resets_at: w.get("resets_at").and_then(number).map(|at| at as i64),
            })
        };
        Some(Report {
            tab,
            config: config.filter(|c| !c.is_empty()),
            session: json
                .get("session_id")
                .and_then(Value::as_str)
                .map(String::from),
            five_hour: window("five_hour"),
            seven_day: window("seven_day"),
            cost: json
                .pointer("/cost/total_cost_usd")
                .and_then(number)
                .filter(|c| *c > 0.),
            context: json
                .pointer("/context_window/used_percentage")
                .and_then(number),
            api_ms: json.pointer("/cost/total_api_duration_ms").and_then(number),
        })
    }

    // The account's limits as of `at`, if the report had any.
    pub fn limits(&self, at: i64) -> Option<Limits> {
        let limits: Vec<Limit> = [("5 h", self.five_hour), ("Weekly", self.seven_day)]
            .into_iter()
            .filter_map(|(name, window)| {
                Some(Limit {
                    name: name.into(),
                    window: window?,
                })
            })
            .collect();
        (!limits.is_empty()).then_some(Limits {
            limits,
            as_of: at,
            plan: None,
            stale: false,
        })
    }

    // "Context 34%, $1.20 so far", for the pane header's tooltip.
    pub fn describe(&self) -> Option<String> {
        let parts: Vec<String> = [
            self.context.map(|c| format!("Context {}% full", c.round())),
            self.cost
                .map(|c| format!("${c:.2} this session at list price")),
        ]
        .into_iter()
        .flatten()
        .collect();
        (!parts.is_empty()).then(|| parts.join(", "))
    }
}

fn number(value: &Value) -> Option<f64> {
    value.as_f64().filter(|n| n.is_finite())
}

// Where claude keeps .claude.json for the account whose config folder is
// `config`: next to the folder for the default ~/.claude, inside it for a
// CLAUDE_CONFIG_DIR.
pub fn claude_state_file(config: &Path, home: &Path) -> PathBuf {
    if config == home.join(".claude") {
        home.join(".claude.json")
    } else {
        config.join(".claude.json")
    }
}

// Only these keys of .claude.json are kept; serde skips the rest: the
// usage Claude Code last fetched, and its account's plan name ("Max"),
// nothing else of the account.
#[derive(Deserialize)]
struct ClaudeState {
    #[serde(rename = "cachedUsageUtilization")]
    cached: Option<Cached>,
    #[serde(rename = "oauthAccount")]
    account: Option<Account>,
}

#[derive(Deserialize)]
struct Account {
    #[serde(rename = "planDisplayName")]
    plan: Option<String>,
}

#[derive(Deserialize)]
struct Cached {
    #[serde(rename = "fetchedAtMs")]
    fetched_at_ms: i64,
    utilization: Value,
}

pub fn read_claude_cache(file: &Path) -> Option<Limits> {
    claude_cache(&fs::read(file).ok()?)
}

// The limits Claude Code last fetched for itself. Its `limits` list names
// each one (the 5 hour session, the weekly total, a weekly limit per model);
// an older shape only has five_hour and seven_day.
fn claude_cache(text: &[u8]) -> Option<Limits> {
    let state: ClaudeState = serde_json::from_slice(text).ok()?;
    let plan = (state.account)
        .and_then(|a| a.plan)
        .map(|p| p.trim().to_string())
        .filter(|p| !p.is_empty());
    let cached = state.cached?;
    let usage = &cached.utilization;
    let mut limits: Vec<Limit> = usage
        .get("limits")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|limit| {
            let name = match limit.get("kind")?.as_str()? {
                "session" => "5 h".to_string(),
                "weekly_all" => "Weekly".to_string(),
                "weekly_scoped" => {
                    let model = limit.pointer("/scope/model/display_name")?.as_str()?;
                    format!("Weekly {model}")
                }
                _ => return None,
            };
            Some(Limit {
                name,
                window: Window {
                    used: number(limit.get("percent")?)?,
                    resets_at: limit
                        .get("resets_at")
                        .and_then(Value::as_str)
                        .and_then(parse_iso),
                },
            })
        })
        .collect();
    if limits.is_empty() {
        for (key, name) in [("five_hour", "5 h"), ("seven_day", "Weekly")] {
            let Some(window) = usage.get(key).filter(|w| w.is_object()) else {
                continue;
            };
            let Some(used) = window.get("utilization").and_then(number) else {
                continue;
            };
            limits.push(Limit {
                name: name.into(),
                window: Window {
                    used,
                    resets_at: window
                        .get("resets_at")
                        .and_then(Value::as_str)
                        .and_then(parse_iso),
                },
            });
        }
    }
    (!limits.is_empty()).then_some(Limits {
        limits,
        as_of: cached.fetched_at_ms / 1000,
        plan,
        stale: true,
    })
}

// In the core library, which reads transcripts' timestamps with it too.
pub use kennel::text::parse_iso;

// Codex's limits from the rate limit object it hands out, either shape: the
// app-server's camelCase one or the snake_case one in rollouts.
pub fn codex_limits(snapshot: &Value, as_of: i64, stale: bool) -> Option<Limits> {
    let field = |value: &Value, camel: &str, snake: &str| -> Option<Value> {
        value.get(camel).or_else(|| value.get(snake)).cloned()
    };
    let limits: Vec<Limit> = ["primary", "secondary"]
        .iter()
        .filter_map(|key| {
            let window = snapshot.get(key).filter(|w| w.is_object())?;
            let used = number(&field(window, "usedPercent", "used_percent")?)?;
            let minutes =
                field(window, "windowDurationMins", "window_minutes").and_then(|m| m.as_i64());
            Some(Limit {
                name: minutes.map_or_else(|| (*key).to_string(), window_name),
                window: Window {
                    used,
                    resets_at: field(window, "resetsAt", "resets_at").and_then(|r| r.as_i64()),
                },
            })
        })
        .collect();
    (!limits.is_empty()).then(|| Limits {
        limits,
        as_of,
        plan: field(snapshot, "planType", "plan_type")
            .and_then(|p| p.as_str().map(String::from))
            .filter(|p| p != "unknown"),
        stale,
    })
}

// What a codex window of so many minutes is called: "5 h" is the key the
// meter looks for (ui/brake.rs FIVE), the rest are shown as they are.
fn window_name(minutes: i64) -> String {
    match minutes {
        300 => "5 h".into(),
        10_080 => "Weekly".into(),
        40_000..=46_000 => "Monthly".into(),
        m if m > 0 && m % 1440 == 0 => format!("{}-day", m / 1440),
        m if m > 0 && m % 60 == 0 => format!("{}-hour", m / 60),
        m => format!("{m}-minute"),
    }
}

// The answer to account/rateLimits/read, from its JSON-RPC response.
fn codex_answer(response: &Value, at: i64) -> Option<Limits> {
    codex_limits(response.pointer("/result/rateLimits")?, at, false)
}

// Asks `codex app-server` (with CODEX_HOME = `home`) for the account's
// limits, the way Codex's own UI does: initialize, initialized, then
// account/rateLimits/read. No thread is started and nothing is sent to a
// model. The server is stopped once it answers or after `wait`, in its own
// process group: `codex` is often npm's node wrapper, which starts the real
// binary and does not pass SIGKILL on.
//
// On Windows the program is npm's native codex.exe when `codex` is its
// codex.cmd (platform::console::program), and it opens no console window.
// npm's wrapper would also set CODEX_MANAGED_BY_NPM and
// CODEX_MANAGED_PACKAGE_ROOT, which tell codex how it was installed; reading
// limits has no use for them, so they are left out on purpose.
pub fn ask_codex(program: &str, home: &Path, wait: Duration) -> Result<Limits, String> {
    let mut command = Command::new(console::program(program));
    kennel::platform::hide_console(&mut command);
    command
        // Nothing this asks for runs a tool, so nothing needs approving, and
        // plugins have no business starting.
        .args([
            "-c",
            "approval_policy=\"never\"",
            "-c",
            "features.plugins=false",
            "app-server",
        ])
        .env("CODEX_HOME", home)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut child = process::spawn_in_group(&mut command)
        .map_err(|e| format!("couldn't start {program}: {e}"))?;
    let answer = converse(&mut child, wait);
    process::stop_group(&mut child, STOP_GRACE);
    answer
}

fn converse(child: &mut Child, wait: Duration) -> Result<Limits, String> {
    let initialize = format!(
        r#"{{"id":1,"method":"initialize","params":{{"clientInfo":{{"name":"kennel","version":"{}"}}}}}}"#,
        env!("CARGO_PKG_VERSION")
    );
    let requests = [
        initialize.as_str(),
        r#"{"method":"initialized"}"#,
        r#"{"id":2,"method":"account/rateLimits/read"}"#,
    ];
    let mut stdin = child.stdin.take().ok_or("no stdin")?;
    for request in requests {
        writeln!(stdin, "{request}").map_err(|e| e.to_string())?;
    }
    let stdout = child.stdout.take().ok_or("no stdout")?;
    // Reading blocks, so a thread reads and this side waits with a deadline.
    // The thread ends when the server is killed and its stdout closes.
    let (lines, heard) = mpsc::channel();
    thread::spawn(move || {
        for line in BufReader::new(stdout.take(4 * 1024 * 1024)).lines() {
            let Ok(line) = line else { break };
            if lines.send(line).is_err() {
                break;
            }
        }
    });
    let deadline = Instant::now() + wait;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        let line = heard.recv_timeout(left).map_err(|e| match e {
            mpsc::RecvTimeoutError::Timeout => "codex app-server did not answer in time".into(),
            mpsc::RecvTimeoutError::Disconnected => "codex app-server quit".to_string(),
        })?;
        let Ok(message) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        if message.get("id").and_then(Value::as_i64) != Some(2) {
            continue;
        }
        if let Some(error) = message.pointer("/error/message").and_then(Value::as_str) {
            return Err(error.to_string());
        }
        return codex_answer(&message, now()).ok_or_else(|| "codex sent no limits".into());
    }
}

// The newest limits in Codex's session rollouts, as of the turn that
// carried them. File times say little (an import can touch old files), so
// the newest ROLLOUTS files are read and the record with the newest
// timestamp wins.
pub fn codex_rollouts(home: &Path) -> Option<Limits> {
    let mut files = Vec::new();
    rollouts_under(&home.join(sessions::CODEX_SESSIONS), 3, &mut files);
    // A session archived since its last turn still carried the newest limits.
    rollouts_under(&home.join(sessions::CODEX_ARCHIVED), 0, &mut files);
    files.sort_by_key(|(modified, _)| std::cmp::Reverse(*modified));
    files
        .iter()
        .take(ROLLOUTS)
        .filter_map(|(_, path)| newest_in_rollout(path))
        .max_by_key(|limits| limits.as_of)
}

// sessions/YYYY/MM/DD/rollout-*.jsonl (depth 3) or archived_sessions/
// rollout-*.jsonl (depth 0), with their modification times.
fn rollouts_under(dir: &Path, depth: u32, out: &mut Vec<(SystemTime, PathBuf)>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if depth > 0 {
            rollouts_under(&path, depth - 1, out);
            continue;
        }
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with("rollout-") && name.ends_with(".jsonl") {
            let time = entry.metadata().and_then(|m| m.modified());
            out.push((time.unwrap_or(UNIX_EPOCH), path));
        }
    }
}

fn newest_in_rollout(path: &Path) -> Option<Limits> {
    let tail = read_tail(path, ROLLOUT_TAIL)?;
    tail.split(|&b| b == b'\n')
        // A cheap look first: most lines are messages, not token counts.
        .filter(|line| line.windows(13).any(|w| w == b"\"rate_limits\""))
        .filter_map(rollout_line)
        .max_by_key(|limits| limits.as_of)
}

fn rollout_line(line: &[u8]) -> Option<Limits> {
    let record: Value = serde_json::from_slice(line).ok()?;
    let at = parse_iso(record.get("timestamp")?.as_str()?)?;
    codex_limits(record.pointer("/payload/rate_limits")?, at, true)
}

fn read_tail(path: &Path, max: u64) -> Option<Vec<u8>> {
    let mut file = File::open(path).ok()?;
    let start = file.metadata().ok()?.len().saturating_sub(max);
    file.seek(SeekFrom::Start(start)).ok()?;
    let mut buf = Vec::new();
    file.take(max).read_to_end(&mut buf).ok()?;
    if start > 0 {
        // The first line is cut short.
        let cut = buf
            .iter()
            .position(|&b| b == b'\n')
            .map_or(buf.len(), |i| i + 1);
        buf.drain(..cut);
    }
    Some(buf)
}

// "Resets in 2 hours 10 minutes", "Resets in 3 days 4 hours", "Has reset".
pub fn resets(at: i64, now: i64) -> String {
    let left = at - now;
    if left <= 0 {
        return "Has reset".into();
    }
    format!("Resets in {}", how_long(left))
}

// "2 hours 10 minutes", "3 days 4 hours", "under a minute": spelled out,
// for sentences. Rows and meters write "2h 10m" (ui/usage.rs short_left).
pub fn how_long(secs: i64) -> String {
    let left = secs.max(0);
    let (days, hours, minutes) = (left / 86_400, left % 86_400 / 3600, left % 3600 / 60);
    match (days, hours, minutes) {
        (0, 0, 0) => "under a minute".to_string(),
        (0, 0, m) => count(m, "minute"),
        (0, h, 0) => count(h, "hour"),
        (0, h, m) => format!("{} {}", count(h, "hour"), count(m, "minute")),
        (d, 0, _) => count(d, "day"),
        (d, h, _) => format!("{} {}", count(d, "day"), count(h, "hour")),
    }
}

// "1 minute", "3 minutes".
fn count(n: i64, unit: &str) -> String {
    match n {
        1 => format!("1 {unit}"),
        n => format!("{n} {unit}s"),
    }
}

// "just now", "12 minutes ago", "3 hours ago", "2 days ago".
pub fn ago(at: i64, now: i64) -> String {
    let past = (now - at).max(0);
    match past {
        0..60 => "just now".into(),
        60..3600 => format!("{} ago", count(past / 60, "minute")),
        3600..86_400 => format!("{} ago", count(past / 3600, "hour")),
        _ => format!("{} ago", count(past / 86_400, "day")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Trimmed from the example on https://code.claude.com/docs/en/statusline.
    const STATUS: &str = r#"{
        "cwd": "/home/me/api",
        "session_id": "abc123",
        "model": {"id": "claude-opus-5-5", "display_name": "Opus"},
        "workspace": {"current_dir": "/home/me/api", "project_dir": "/home/me/api"},
        "cost": {"total_cost_usd": 1.2034, "total_duration_ms": 45000, "total_api_duration_ms": 2300},
        "context_window": {"used_percentage": 34.4, "context_window_size": 200000},
        "rate_limits": {
            "five_hour": {"used_percentage": 23.5, "resets_at": 1738425600},
            "seven_day": {"used_percentage": 41.2, "resets_at": 1738857600},
            "spend_limit": {"used_percentage": 62.8, "resets_at": 1740787200}
        }
    }"#;

    #[test]
    fn the_status_line_input_gives_what_kennel_shows() {
        let report = Report::from_status(STATUS.as_bytes(), 7, Some("/w".into())).unwrap();
        assert_eq!(report.tab, 7);
        assert_eq!(report.config.as_deref(), Some("/w"));
        assert_eq!(report.session.as_deref(), Some("abc123"));
        assert_eq!(
            report.five_hour,
            Some(Window {
                used: 23.5,
                resets_at: Some(1738425600)
            })
        );
        assert_eq!(report.seven_day.unwrap().used, 41.2);
        assert_eq!(report.cost, Some(1.2034));
        assert_eq!(report.context, Some(34.4));
        assert_eq!(report.api_ms, Some(2300.));
        assert_eq!(
            report.describe().as_deref(),
            Some("Context 34% full, $1.20 this session at list price")
        );
        let limits = report.limits(100).unwrap();
        assert_eq!(limits.limits.len(), 2);
        assert_eq!(limits.limits[0].name, "5 h");
        assert_eq!(limits.as_of, 100);
        assert!(!limits.stale);
    }

    #[test]
    fn early_or_api_key_sessions_have_less_to_say() {
        // Before the first answer: no rate_limits, a null context, no cost.
        let early = r#"{"session_id":"s","cost":{"total_cost_usd":0},
            "context_window":{"used_percentage":null}}"#;
        let report = Report::from_status(early.as_bytes(), 1, Some(String::new())).unwrap();
        assert_eq!(report.config, None);
        assert_eq!(
            (report.five_hour, report.cost, report.context),
            (None, None, None)
        );
        assert_eq!(report.limits(0), None);
        assert_eq!(report.describe(), None);
        // One window alone is still worth showing.
        let one = r#"{"rate_limits":{"seven_day":{"used_percentage":5}}}"#;
        let limits = Report::from_status(one.as_bytes(), 1, None)
            .unwrap()
            .limits(0)
            .unwrap();
        assert_eq!(limits.limits[0].name, "Weekly");
        assert_eq!(limits.limits[0].window.resets_at, None);
        // A reset time with a fraction is still read.
        let fraction =
            r#"{"rate_limits":{"five_hour":{"used_percentage":5,"resets_at":1738425600.5}}}"#;
        let report = Report::from_status(fraction.as_bytes(), 1, None).unwrap();
        assert_eq!(report.five_hour.unwrap().resets_at, Some(1738425600));
        assert_eq!(report.api_ms, None);
        assert_eq!(Report::from_status(b"not json", 1, None), None);
        assert_eq!(Report::from_status(b"[1]", 1, None), None);
    }

    #[test]
    fn a_window_claude_stops_reporting_is_kept() {
        let report = |json: &str, at| {
            Report::from_status(json.as_bytes(), 1, None)
                .unwrap()
                .limits(at)
                .unwrap()
        };
        let both = report(STATUS, 100);
        // Past the 5 hour reset only the weekly window comes.
        let weekly = report(
            r#"{"rate_limits":{"seven_day":{"used_percentage":44,"resets_at":1738857600}}}"#,
            200,
        );
        let merged = weekly.clone().over(Some(&both));
        assert_eq!(merged.as_of, 200);
        let names: Vec<&str> = merged.limits.iter().map(|l| l.name.as_str()).collect();
        assert_eq!(names, ["5 h", "Weekly"]);
        assert_eq!(merged.limits[0].window, both.limits[0].window);
        assert_eq!(merged.limits[1].window.used, 44.);
        // A new window joins at the end; nothing before keeps it as is.
        let alone = report(STATUS, 300);
        assert_eq!(alone.clone().over(None), alone);
        let fresh = both.clone().over(Some(&weekly));
        assert_eq!(fresh.limits.len(), 2);
        assert_eq!(fresh.limits[0].window.used, 41.2);
        assert_eq!(fresh.limits[1].name, "5 h");
    }

    #[test]
    fn reports_survive_the_trip_through_the_socket() {
        let report = Report::from_status(STATUS.as_bytes(), 3, None).unwrap();
        let line = serde_json::to_string(&report).unwrap();
        assert!(!line.contains('\n'));
        assert_eq!(serde_json::from_str::<Report>(&line).unwrap(), report);
        // An older or newer kennel's report still reads.
        let other: Report = serde_json::from_str(r#"{"tab":2,"new_field":1}"#).unwrap();
        assert_eq!(other.tab, 2);
    }

    #[test]
    fn the_claude_cache_is_found_and_read() {
        let home = Path::new("/home/me");
        assert_eq!(
            claude_state_file(&home.join(".claude"), home),
            home.join(".claude.json")
        );
        assert_eq!(
            claude_state_file(Path::new("/home/me/.claude-work"), home),
            PathBuf::from("/home/me/.claude-work/.claude.json")
        );
        let text = r#"{
            "oauthAccount": {"not": "read"},
            "cachedUsageUtilization": {
                "fetchedAtMs": 1792225149695,
                "utilization": {
                    "five_hour": {"utilization": 20, "resets_at": "2026-10-17T09:30:00.469222+00:00"},
                    "seven_day": {"utilization": 47, "resets_at": "2026-10-20T14:00:00.469242+00:00"},
                    "limits": [
                        {"kind": "session", "percent": 20, "resets_at": "2026-10-17T09:30:00.469222+00:00"},
                        {"kind": "weekly_all", "percent": 47, "resets_at": "2026-10-20T14:00:00+00:00"},
                        {"kind": "weekly_scoped", "percent": 0, "resets_at": "2026-10-20T14:00:00+00:00",
                         "scope": {"model": {"display_name": "Fable"}}},
                        {"kind": "something_new", "percent": 3}
                    ]
                }
            }
        }"#;
        let limits = claude_cache(text.as_bytes()).unwrap();
        let names: Vec<&str> = limits.limits.iter().map(|l| l.name.as_str()).collect();
        assert_eq!(names, ["5 h", "Weekly", "Weekly Fable"]);
        assert_eq!(limits.as_of, 1792225149);
        assert!(limits.stale);
        assert_eq!(limits.limits[0].window.used, 20.);
        assert_eq!(limits.limits[1].window.resets_at, Some(1792504800));
        // The older shape, without the list.
        let old = r#"{"cachedUsageUtilization":{"fetchedAtMs":5000,"utilization":{
            "five_hour":{"utilization":10,"resets_at":null},"seven_day":null}}}"#;
        let limits = claude_cache(old.as_bytes()).unwrap();
        assert_eq!(limits.limits.len(), 1);
        assert_eq!((limits.as_of, limits.limits[0].window.resets_at), (5, None));
        assert_eq!(claude_cache(br#"{"numStartups": 3}"#), None);
        assert_eq!(claude_cache(b"{ broken"), None);
        assert_eq!(limits.plan, None);
    }

    // The plan's name comes from the account Claude Code signed in with,
    // only that field of it; a live report without one keeps it.
    #[test]
    fn claudes_plan_name_is_read_with_its_usage_and_kept_over_live_reports() {
        let text = r#"{"oauthAccount":{"planDisplayName":"Max","emailAddress":"x"},
            "cachedUsageUtilization":{"fetchedAtMs":5000,"utilization":{
            "five_hour":{"utilization":10,"resets_at":null}}}}"#;
        let cached = claude_cache(text.as_bytes()).unwrap();
        assert_eq!(cached.plan.as_deref(), Some("Max"));
        let blank = r#"{"oauthAccount":{"planDisplayName":"  "},
            "cachedUsageUtilization":{"fetchedAtMs":5000,"utilization":{
            "five_hour":{"utilization":10,"resets_at":null}}}}"#;
        assert_eq!(claude_cache(blank.as_bytes()).unwrap().plan, None);
        let live = Limits {
            plan: None,
            ..cached.clone()
        };
        assert_eq!(live.over(Some(&cached)).plan.as_deref(), Some("Max"));
    }

    #[test]
    fn iso_times_read_like_codex_and_claude_write_them() {
        assert_eq!(parse_iso("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(parse_iso("2026-10-20T14:00:00+00:00"), Some(1792504800));
        assert_eq!(
            parse_iso("2026-10-20T14:00:00.469242+00:00"),
            Some(1792504800)
        );
        assert_eq!(parse_iso("2026-07-03T12:29:11.001Z"), Some(1783081751));
        assert_eq!(parse_iso("2026-10-20T19:30:00+05:30"), Some(1792504800));
        assert_eq!(parse_iso("2026-10-20T09:00:00-05:00"), Some(1792504800));
        assert_eq!(parse_iso("2024-02-29T00:00:00Z"), Some(1709164800));
        assert_eq!(parse_iso("yesterday"), None);
        assert_eq!(parse_iso("2026-13-01T00:00:00Z"), None);
    }

    #[test]
    fn the_app_server_answer_is_read() {
        let answer = r#"{"id":2,"result":{"accountId":"x","rateLimits":{
            "limitId":"codex",
            "primary":{"usedPercent":12,"windowDurationMins":300,"resetsAt":1792247413},
            "secondary":{"usedPercent":40,"windowDurationMins":10080,"resetsAt":1792727805},
            "credits":{"hasCredits":false},"planType":"plus"}}}"#;
        let limits = codex_answer(&serde_json::from_str(answer).unwrap(), 9).unwrap();
        assert_eq!(limits.plan.as_deref(), Some("plus"));
        assert_eq!(limits.as_of, 9);
        assert!(!limits.stale);
        let names: Vec<&str> = limits.limits.iter().map(|l| l.name.as_str()).collect();
        assert_eq!(names, ["5 h", "Weekly"]);
        assert_eq!(limits.limits[1].window.used, 40.);
        assert_eq!(limits.limits[0].window.resets_at, Some(1792247413));
        let none = r#"{"id":2,"result":{"rateLimits":{"primary":null,"secondary":null}}}"#;
        assert_eq!(codex_answer(&serde_json::from_str(none).unwrap(), 0), None);
    }

    #[test]
    fn windows_are_named_by_their_length() {
        assert_eq!(window_name(300), "5 h");
        assert_eq!(window_name(10_080), "Weekly");
        assert_eq!(window_name(43_200), "Monthly");
        assert_eq!(window_name(2880), "2-day");
        assert_eq!(window_name(120), "2-hour");
        assert_eq!(window_name(45), "45-minute");
    }

    fn rollout(dir: &Path, name: &str, lines: &[&str]) {
        let day = dir.join("sessions/2026/07/03");
        fs::create_dir_all(&day).unwrap();
        fs::write(day.join(name), lines.join("\n") + "\n").unwrap();
    }

    #[test]
    fn rollouts_give_the_newest_limits_they_carry() {
        let tmp = tempfile::tempdir().unwrap();
        assert_eq!(codex_rollouts(tmp.path()), None);
        let at = |time: &str, used: u32| {
            format!(
                r#"{{"timestamp":"{time}","type":"event_msg","payload":{{"type":"token_count","rate_limits":{{"limit_id":"codex","primary":{{"used_percent":{used}.0,"window_minutes":43200,"resets_at":1785673632}},"secondary":null,"plan_type":"go"}}}}}}"#
            )
        };
        let newer = at("2026-07-03T12:29:11.001Z", 11);
        let older = at("2026-07-03T10:00:00.000Z", 5);
        rollout(
            tmp.path(),
            "rollout-a.jsonl",
            &[r#"{"type":"session_meta"}"#, &newer, "{ cut"],
        );
        // Touched later, but its record is older: the timestamp decides.
        rollout(tmp.path(), "rollout-b.jsonl", &[&older]);
        rollout(
            tmp.path(),
            "notes.jsonl",
            &[&at("2026-08-01T00:00:00Z", 99)],
        );
        let limits = codex_rollouts(tmp.path()).unwrap();
        assert_eq!(limits.limits[0].window.used, 11.);
        assert_eq!(limits.limits[0].name, "Monthly");
        assert_eq!(limits.plan.as_deref(), Some("go"));
        assert_eq!(limits.as_of, 1783081751);
        assert!(limits.stale);
        // The session codex archived since carried newer limits.
        let archived = tmp.path().join("archived_sessions");
        fs::create_dir_all(&archived).unwrap();
        let newest = at("2026-07-03T13:00:00.000Z", 17);
        fs::write(archived.join("rollout-c.jsonl"), newest + "\n").unwrap();
        let limits = codex_rollouts(tmp.path()).unwrap();
        assert_eq!(limits.limits[0].window.used, 17.);
    }

    #[test]
    fn a_fake_app_server_is_asked_and_stopped() {
        if !process::RUNS_SCRIPTS {
            return;
        }
        let tmp = tempfile::tempdir().unwrap();
        let script = tmp.path().join("codex");
        // Answers initialize, ignores the notification, answers the read
        // with CODEX_HOME in the plan, then hangs like a server would.
        fs::write(
            &script,
            r#"#!/bin/sh
read -r init
echo '{"id":1,"result":{}}'
read -r note
read -r ask
echo '{"method":"remoteControl/status/changed","params":{}}'
echo "{\"id\":2,\"result\":{\"rateLimits\":{\"primary\":{\"usedPercent\":7,\"windowDurationMins\":300},\"planType\":\"$(basename "$CODEX_HOME")\"}}}"
exec sleep 30
"#,
        )
        .unwrap();
        process::make_executable(&script);
        let home = tmp.path().join("work");
        let started = Instant::now();
        let limits = ask_codex(script.to_str().unwrap(), &home, Duration::from_secs(5)).unwrap();
        assert!(started.elapsed() < Duration::from_secs(5));
        assert_eq!(limits.plan.as_deref(), Some("work"));
        assert_eq!(limits.limits[0].window.used, 7.);
        // One that never answers is given up on.
        let silent = tmp.path().join("silent");
        fs::write(&silent, "#!/bin/sh\nexec sleep 30\n").unwrap();
        process::make_executable(&silent);
        let started = Instant::now();
        let err = ask_codex(silent.to_str().unwrap(), &home, Duration::from_millis(300));
        assert!(err.is_err());
        assert!(started.elapsed() < Duration::from_secs(10));
        assert!(ask_codex("/no/such/codex", &home, Duration::from_secs(1)).is_err());
    }

    // Like npm's `codex`: a wrapper that starts the real server with its
    // stdio and passes no kill on. Here the server even ignores SIGTERM.
    #[test]
    fn a_wrapped_app_server_is_stopped_with_its_wrapper() {
        if !process::RUNS_SCRIPTS {
            return;
        }
        let tmp = tempfile::tempdir().unwrap();
        let script = tmp.path().join("codex");
        fs::write(
            &script,
            r#"#!/bin/sh
exec 3<&0
sh -c 'trap "" TERM
echo $$ > "$CODEX_HOME.pid"
read -r init
echo "{\"id\":1,\"result\":{}}"
read -r note
read -r ask
echo "{\"id\":2,\"result\":{\"rateLimits\":{\"primary\":{\"usedPercent\":3}}}}"
while :; do sleep 1; done' <&3 &
wait
"#,
        )
        .unwrap();
        process::make_executable(&script);
        let home = tmp.path().join("work");
        let started = Instant::now();
        let limits = ask_codex(script.to_str().unwrap(), &home, Duration::from_secs(5)).unwrap();
        assert_eq!(limits.limits[0].window.used, 3.);
        assert!(started.elapsed() < Duration::from_secs(5));
        let pid: u32 = fs::read_to_string(tmp.path().join("work.pid"))
            .unwrap()
            .trim()
            .parse()
            .unwrap();
        // Killed at once; whoever adopted it reaps it in a moment.
        let gone = (0..1500).any(|_| {
            thread::sleep(Duration::from_millis(20));
            !crate::platform::memory::alive(pid)
        });
        assert!(gone, "the real server {pid} outlived its wrapper");
    }

    #[test]
    fn times_read_plainly() {
        assert_eq!(resets(100, 100), "Has reset");
        assert_eq!(resets(130, 100), "Resets in under a minute");
        assert_eq!(resets(100 + 25 * 60, 100), "Resets in 25 minutes");
        assert_eq!(resets(100 + 2 * 3600, 100), "Resets in 2 hours");
        assert_eq!(
            resets(100 + 2 * 3600 + 600, 100),
            "Resets in 2 hours 10 minutes"
        );
        assert_eq!(resets(100 + 3600 + 60, 100), "Resets in 1 hour 1 minute");
        assert_eq!(resets(100 + 86_400 + 60, 100), "Resets in 1 day");
        assert_eq!(resets(100 + 86_400 + 3600, 100), "Resets in 1 day 1 hour");
        assert_eq!(
            resets(100 + 3 * 86_400 + 4 * 3600, 100),
            "Resets in 3 days 4 hours"
        );
        assert_eq!(ago(100, 110), "just now");
        assert_eq!(ago(100, 100 + 60), "1 minute ago");
        assert_eq!(ago(100, 100 + 12 * 60), "12 minutes ago");
        assert_eq!(ago(100, 100 + 3 * 3600), "3 hours ago");
        assert_eq!(ago(100, 100 + 86_400), "1 day ago");
        assert_eq!(ago(100, 100 + 9 * 86_400), "9 days ago");
        // A clock that went backwards is not "in the future".
        assert_eq!(ago(200, 100), "just now");
    }
}
