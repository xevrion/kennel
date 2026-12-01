use std::env;
use std::ffi::OsString;
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{ExitCode, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use kennel::launch::Launch;
use serde_json::{Map, Value, json};

use crate::doorbell;
use crate::platform::{self, Bridge, console, process};
use crate::usage::Report;

// How kennel hears a claude tab's usage without touching your Claude
// config. Claude tabs kennel starts get
//
//   claude --settings '{"statusLine":{"type":"command","command":"kennel-desktop statusline"}}'
//
// which layers over your settings for that one process: "Values you set here
// override the same keys in your settings.json files for this session. Keys
// you omit keep their file-based values" (https://code.claude.com/docs/en/cli-reference),
// and the command line ranks above user and project settings, below only
// managed ones (https://code.claude.com/docs/en/settings). Claude then
// writes its status JSON to `kennel-desktop statusline`, which passes the
// few numbers kennel shows to the running kennel and runs your own status
// line command with the same input, so the bar at the bottom of claude
// looks the same as without kennel. With no status line of your own it
// prints nothing.
//
// On Windows the command is the bare `kennel-desktop statusline`, with
// kennel's folder on the tab's PATH, and the settings are a file in
// kennel's state folder (see platform::Bridge).

pub const ARG: &str = "statusline";
// Set by kennel on the claude tabs it starts: which tab, and where the
// running kennel listens.
pub const TAB_VAR: &str = "KENNEL_TAB";
pub const SOCKET_VAR: &str = "KENNEL_SOCKET";
// Set while your own status line command runs, so a status line that is
// itself kennel's bridge does not run itself again.
const NESTED_VAR: &str = "KENNEL_STATUSLINE";
// Claude cancels a status line run when the next update comes, so a slow
// one is already lost; these only make sure the bridge never hangs.
const STDIN_WAIT: Duration = Duration::from_secs(2);
const OWN_WAIT: Duration = Duration::from_secs(10);
// The status JSON is a few kilobytes; anything far past that is not it.
const STDIN_MAX: u64 = 4 * 1024 * 1024;
// What claude keeps of your status line object when the bridge stands in.
const KEPT: [&str; 3] = ["padding", "refreshInterval", "hideVimModeIndicator"];

// Adds the bridge to a claude tab's command. `own` is your status line
// object, whose padding and refresh interval are kept. Where claude needs
// the settings in a file (platform::Bridge), it goes in `state`, kennel's
// own folder.
pub fn bridge(
    launch: &mut Launch,
    exe: &Path,
    tab: u64,
    socket: &Path,
    own: Option<&Value>,
    state: &Path,
) {
    bridge_as(console::BRIDGE, launch, exe, tab, socket, own, state);
}

fn bridge_as(
    how: Bridge,
    launch: &mut Launch,
    exe: &Path,
    tab: u64,
    socket: &Path,
    own: Option<&Value>,
    state: &Path,
) {
    let by_name = match how {
        // The PATH the tab would start with, which is not always kennel's
        // own: on Windows portable-pty builds it from the registry, so every
        // tab sees what was installed after kennel started, and none sees
        // what the terminal kennel was started from added.
        Bridge::ByName => on_path(exe, &launch.env, crate::procs::tab_path(), Path::is_file),
        Bridge::Quoted => None,
    };
    let settings = match by_name {
        Some((name, path)) => {
            set_var(&mut launch.env, "PATH", path);
            let settings = settings(&name, own);
            settings_file(state, &settings).unwrap_or(settings)
        }
        None => settings(&quote(&exe.to_string_lossy()), own),
    };
    launch.args.push("--settings".into());
    launch.args.push(settings);
    launch.env.push((TAB_VAR.into(), tab.to_string()));
    launch
        .env
        .push((SOCKET_VAR.into(), socket.to_string_lossy().into_owned()));
}

// What a shell may run for a bare name: Git Bash the name with or without
// .exe, PowerShell and cmd any extension in PATHEXT.
const RUNNABLE: [&str; 6] = ["", ".exe", ".com", ".bat", ".cmd", ".ps1"];

// The bare name claude's shell finds kennel by, and the tab's PATH with
// kennel's folder on it: the PATH the tab sets already, else `base`, the one
// it would start with. The folder goes last, since everything claude and its
// tools run in that tab searches it (a `run` would find kennel's run.bat),
// unless something else by kennel's name comes before it, and then first.
// None when the name would need quoting, or the folder can't go on a PATH:
// Windows puts a folder with a `;` in quotes, which Git Bash doesn't read,
// and has no way to write a `"`.
fn on_path(
    exe: &Path,
    vars: &[(String, String)],
    base: Option<OsString>,
    is_file: impl Fn(&Path) -> bool,
) -> Option<(String, String)> {
    let name = exe.file_stem()?.to_str()?;
    let plain = |c: char| c.is_ascii_alphanumeric() || "-_.".contains(c);
    if name.is_empty() || !name.chars().all(plain) {
        return None;
    }
    let folder = exe.parent()?;
    if folder.to_str()?.contains([';', '"']) {
        return None;
    }
    let base = match vars.iter().rev().find(|(key, _)| is_path(key)) {
        Some((_, path)) => Some(OsString::from(path)),
        None => base,
    };
    let mut dirs: Vec<PathBuf> = base
        .as_deref()
        .map(env::split_paths)
        .into_iter()
        .flatten()
        .collect();
    let at = dirs.iter().position(|dir| dir == folder);
    let shadowed = dirs[..at.unwrap_or(dirs.len())].iter().any(|dir| {
        RUNNABLE
            .iter()
            .any(|ext| is_file(&dir.join(format!("{name}{ext}"))))
    });
    if shadowed {
        dirs.retain(|dir| dir != folder);
        dirs.insert(0, folder.to_path_buf());
    } else if at.is_none() {
        dirs.push(folder.to_path_buf());
    }
    let path = env::join_paths(dirs).ok()?;
    Some((name.to_string(), path.into_string().ok()?))
}

// Windows spells it Path, and reads any case as the same variable.
pub(crate) fn is_path(key: &str) -> bool {
    key.eq_ignore_ascii_case("PATH")
}

fn set_var(vars: &mut Vec<(String, String)>, key: &str, value: String) {
    vars.retain(|(k, _)| !is_path(k));
    vars.push((key.into(), value));
}

// The settings as a file in kennel's state folder, named for what it holds,
// so tabs that need the same one share it and it never changes once
// written. Its path, or None when it can't be written or its path can't
// cross claude's command line as it is, and the settings go inline.
fn settings_file(state: &Path, settings: &str) -> Option<String> {
    let dir = state.join("statusline");
    let file = dir.join(format!(
        "{:016x}.json",
        platform::fnv1a(settings.as_bytes())
    ));
    let path = file.to_str()?.to_string();
    if fs::read(&file).is_ok_and(|held| held == settings.as_bytes()) {
        return Some(path);
    }
    fs::create_dir_all(&dir).ok()?;
    // Whole or not at all, for a claude starting from it in another tab.
    let partial = dir.join(format!(".{}.partial", std::process::id()));
    fs::write(&partial, settings).ok()?;
    if fs::rename(&partial, &file).is_err() {
        let _ = fs::remove_file(&partial);
        return None;
    }
    Some(path)
}

// `command` is how claude's shell names kennel.
fn settings(command: &str, own: Option<&Value>) -> String {
    let mut line = Map::new();
    line.insert("type".into(), "command".into());
    line.insert("command".into(), format!("{command} {ARG}").into());
    if let Some(own) = own.and_then(Value::as_object) {
        for key in KEPT {
            if let Some(value) = own.get(key) {
                line.insert(key.into(), value.clone());
            }
        }
    }
    json!({ "statusLine": line }).to_string()
}

// For sh: the path in single quotes, any single quote in it closed, escaped
// and reopened.
fn quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

// The program to put in the command.
pub fn exe() -> Option<PathBuf> {
    process::exe_path()
}

// Your own status line, the way claude would pick it without kennel: the
// project's local settings, then the project's shared ones, then your user
// settings in `config` (~/.claude or CLAUDE_CONFIG_DIR). The first file that
// sets statusLine decides, even to none. Managed settings outrank kennel's
// --settings, so with one there the bridge never runs at all.
pub fn own_status_line(config: &Path, project: &Path) -> Option<Value> {
    let files = [
        project.join(".claude/settings.local.json"),
        project.join(".claude/settings.json"),
        config.join("settings.json"),
    ];
    files
        .iter()
        .find_map(|file| {
            let text = fs::read(file).ok()?;
            let settings: Value = serde_json::from_slice(&text).ok()?;
            settings.get("statusLine").cloned()
        })?
        .as_object()
        .map(|line| Value::Object(line.clone()))
}

fn command_of(line: &Value) -> Option<&str> {
    (line.get("type").and_then(Value::as_str) == Some("command"))
        .then(|| line.get("command")?.as_str())?
        .filter(|c| !c.trim().is_empty())
}

// `kennel-desktop statusline`: never fails, so claude's status line is at
// worst empty.
pub fn run() -> ExitCode {
    if env::var_os(NESTED_VAR).is_some() {
        return ExitCode::SUCCESS;
    }
    // claude cancelling this run: your command and all it started go with it.
    process::exit_on_cancel();
    let Some(input) = read_stdin() else {
        return ExitCode::SUCCESS;
    };
    tell_kennel(&input);
    let config = config_dir();
    let project = project_dir(&input);
    if let Some(command) = own_status_line(&config, &project)
        .as_ref()
        .and_then(command_of)
    {
        let shown = run_own(command, &input, &project, OWN_WAIT);
        let _ = io::stdout().write_all(&shown);
    }
    ExitCode::SUCCESS
}

// Claude writes the JSON and closes stdin; one that does neither in time
// gets no status line from this run.
fn read_stdin() -> Option<Vec<u8>> {
    let (done, read) = mpsc::channel();
    thread::spawn(move || {
        let mut input = Vec::new();
        let _ = io::stdin().take(STDIN_MAX).read_to_end(&mut input);
        let _ = done.send(input);
    });
    read.recv_timeout(STDIN_WAIT).ok()
}

// The token kennel gave this run of the tab says whose report it is; one
// without it is never sent.
fn tell_kennel(input: &[u8]) {
    let tab = env::var(TAB_VAR).ok().and_then(|t| t.parse().ok());
    let token = env::var(doorbell::TOKEN_VAR).ok().filter(|t| !t.is_empty());
    let (Some(tab), Some(token), Some(socket)) = (tab, token, env::var_os(SOCKET_VAR)) else {
        return;
    };
    let config = env::var("CLAUDE_CONFIG_DIR").ok();
    if let Some(report) = Report::from_status(input, tab, config) {
        doorbell::report(Path::new(&socket), &token, &report);
    }
}

fn config_dir() -> PathBuf {
    match env::var_os("CLAUDE_CONFIG_DIR").filter(|d| !d.is_empty()) {
        Some(dir) => PathBuf::from(dir),
        None => kennel::launch::home().join(".claude"),
    }
}

// Where claude was started, which is where its project settings live.
fn project_dir(input: &[u8]) -> PathBuf {
    let json: Option<Value> = serde_json::from_slice(input).ok();
    json.as_ref()
        .and_then(|j| {
            j.pointer("/workspace/project_dir")
                .or_else(|| j.get("cwd"))
                .and_then(Value::as_str)
        })
        .map(PathBuf::from)
        .or_else(|| env::current_dir().ok())
        .unwrap_or_default()
}

// Runs your status line command the way claude would (see
// platform::process::status_line_command), with the same input and
// environment (COLUMNS and LINES included), and returns what it printed once
// its stdout closes.
//
// It runs in a process group of its own, so that everything it started can
// be stopped together: one that keeps stdout open past `wait` is stopped
// and shows nothing. It also dies with the bridge.
fn run_own(line: &str, input: &[u8], dir: &Path, wait: Duration) -> Vec<u8> {
    let mut command = process::status_line_command(line);
    command
        .env(NESTED_VAR, "1")
        .env_remove(TAB_VAR)
        .env_remove(SOCKET_VAR)
        .env_remove(doorbell::TOKEN_VAR)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    if dir.is_dir() {
        command.current_dir(dir);
    }
    let Ok(mut child) = process::spawn_in_group(&mut command) else {
        return Vec::new();
    };
    process::stop_on_cancel(&child);
    // The child may print before it reads, or never read at all.
    if let Some(mut stdin) = child.stdin.take() {
        let input = input.to_vec();
        thread::spawn(move || {
            let _ = stdin.write_all(&input);
        });
    }
    let (done, printed) = mpsc::channel();
    if let Some(mut stdout) = child.stdout.take() {
        thread::spawn(move || {
            let mut out = Vec::new();
            let _ = stdout.read_to_end(&mut out);
            let _ = done.send(out);
        });
    }
    match printed.recv_timeout(wait) {
        Ok(out) => {
            // Reaped if it is done. If it closed stdout and goes on, it is
            // stopped when the bridge exits; what it sent to the background
            // is left to finish.
            let _ = child.try_wait();
            out
        }
        Err(_) => {
            process::stop_group(&mut child, Duration::ZERO);
            Vec::new()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kennel::provider::Provider;
    use std::process::Command;
    use std::time::Instant;

    // A PATH written with `:`, as this system separates its folders.
    fn list(dirs: &str) -> String {
        let joined = env::join_paths(["a", "b"]).unwrap().into_string().unwrap();
        dirs.replace(':', &joined[1..2])
    }

    #[test]
    fn the_bridge_rides_on_the_claude_command() {
        let (mut launch, _) = kennel::launch::start(Provider::Claude, Path::new("/tmp"));
        let own = json!({"type": "command", "command": "x", "padding": 2, "refreshInterval": 5});
        // Quoted, as on Linux and macOS, whatever this system's bridge is.
        bridge_as(
            Bridge::Quoted,
            &mut launch,
            Path::new("/opt/it's here/kennel-desktop"),
            4,
            Path::new("/run/k.sock"),
            Some(&own),
            Path::new("/nonexistent"),
        );
        let at = launch.args.iter().position(|a| a == "--settings").unwrap();
        let settings: Value = serde_json::from_str(&launch.args[at + 1]).unwrap();
        assert_eq!(
            settings,
            json!({"statusLine": {
                "type": "command",
                "command": r"'/opt/it'\''s here/kennel-desktop' statusline",
                "padding": 2,
                "refreshInterval": 5,
            }})
        );
        assert!(launch.env.contains(&(TAB_VAR.into(), "4".into())));
        assert!(
            launch
                .env
                .contains(&(SOCKET_VAR.into(), "/run/k.sock".into()))
        );
        // The quoting holds in a real shell.
        let command = settings["statusLine"]["command"].as_str().unwrap();
        let echoed = Command::new("sh")
            .args([
                "-c",
                &format!("printf %s {}", command.trim_end_matches(" statusline")),
            ])
            .output()
            .unwrap();
        assert_eq!(echoed.stdout, b"/opt/it's here/kennel-desktop");
    }

    #[test]
    fn by_name_the_bridge_puts_kennel_on_path_and_its_settings_in_a_file() {
        let tmp = tempfile::tempdir().unwrap();
        let state = tmp.path().join("state");
        let exe = Path::new("/opt/kennel app/kennel-desktop");
        let own = json!({"type": "command", "command": "x", "padding": 1});
        let add = |launch: &mut Launch| {
            bridge_as(
                Bridge::ByName,
                launch,
                exe,
                7,
                Path::new(r"\\.\pipe\kennel-me-0"),
                Some(&own),
                &state,
            )
        };
        let (mut launch, _) = kennel::launch::start(Provider::Claude, Path::new("/tmp"));
        // The folder's own PATH, in whatever case it is spelled, is the base.
        launch.env.push(("Path".into(), "/kennel-test/bin".into()));
        add(&mut launch);
        let paths: Vec<_> = launch.env.iter().filter(|(k, _)| is_path(k)).collect();
        assert_eq!(
            paths,
            [&("PATH".to_string(), list("/kennel-test/bin:/opt/kennel app"))]
        );
        let at = launch.args.iter().position(|a| a == "--settings").unwrap();
        let file = PathBuf::from(&launch.args[at + 1]);
        assert_eq!(file.parent(), Some(state.join("statusline").as_path()));
        let settings: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
        assert_eq!(
            settings,
            json!({"statusLine": {
                "type": "command",
                "command": "kennel-desktop statusline",
                "padding": 1,
            }})
        );
        assert!(launch.env.contains(&(TAB_VAR.into(), "7".into())));
        assert!(
            launch
                .env
                .contains(&(SOCKET_VAR.into(), r"\\.\pipe\kennel-me-0".into()))
        );
        // Another tab with the same settings shares the file; nothing else
        // is left in the folder.
        let (mut again, _) = kennel::launch::start(Provider::Claude, Path::new("/tmp"));
        add(&mut again);
        assert_eq!(again.args[again.args.len() - 1], launch.args[at + 1]);
        assert_eq!(fs::read_dir(state.join("statusline")).unwrap().count(), 1);
    }

    #[test]
    fn by_name_puts_kennel_last_on_path_unless_another_comes_first() {
        let exe = Path::new("/opt/k/kennel-desktop");
        let none = |_: &Path| false;
        let path = |dirs: &str| Some(OsString::from(list(dirs)));
        let found = |dirs: &str| Some(("kennel-desktop".to_string(), list(dirs)));
        assert_eq!(
            on_path(exe, &[], path("/usr/bin:/bin"), none),
            found("/usr/bin:/bin:/opt/k")
        );
        assert_eq!(on_path(exe, &[], None, none), found("/opt/k"));
        // Already on it: it stays where it is.
        assert_eq!(
            on_path(exe, &[], path("/opt/k:/usr/bin"), none),
            found("/opt/k:/usr/bin")
        );
        assert_eq!(
            on_path(exe, &[], path("/usr/bin:/opt/k:/bin"), none),
            found("/usr/bin:/opt/k:/bin")
        );
        // Another kennel-desktop before it, under any name a shell runs:
        // kennel's folder goes first, once.
        for other in ["kennel-desktop", "kennel-desktop.exe", "kennel-desktop.cmd"] {
            let older = Path::new("/usr/bin").join(other);
            let is_older = |file: &Path| file == older;
            assert_eq!(
                on_path(exe, &[], path("/usr/bin:/bin"), is_older),
                found("/opt/k:/usr/bin:/bin"),
                "{other}"
            );
            assert_eq!(
                on_path(exe, &[], path("/usr/bin:/opt/k:/bin"), is_older),
                found("/opt/k:/usr/bin:/bin"),
                "{other}"
            );
        }
        // One after it changes nothing.
        let later = |file: &Path| file == Path::new("/bin/kennel-desktop");
        assert_eq!(
            on_path(exe, &[], path("/opt/k:/bin"), later),
            found("/opt/k:/bin")
        );
        // Nor does something else in a folder before it.
        let other = |file: &Path| file == Path::new("/usr/bin/kennel");
        assert_eq!(
            on_path(exe, &[], path("/usr/bin"), other),
            found("/usr/bin:/opt/k")
        );
    }

    #[test]
    fn by_name_needs_a_plain_name_and_a_folder_that_fits_on_path() {
        let path = Some(OsString::from(list("/usr/bin:/bin")));
        let none = |_: &Path| false;
        // A name a shell would split, and a folder with a PATH separator
        // (either system's) or a quote.
        assert_eq!(
            on_path(Path::new("/opt/k/my kennel"), &[], path.clone(), none),
            None
        );
        for folder in [&list("/opt/a:b"), "/opt/a;b", "/opt/a\"b"] {
            let exe = Path::new(folder).join("kennel");
            assert_eq!(on_path(&exe, &[], path.clone(), none), None, "{folder}");
        }
        // When it can't be by name, the quoted path goes inline as on unix.
        let tmp = tempfile::tempdir().unwrap();
        let (mut launch, _) = kennel::launch::start(Provider::Claude, Path::new("/tmp"));
        bridge_as(
            Bridge::ByName,
            &mut launch,
            Path::new("/opt/k/my kennel"),
            1,
            Path::new("/run/k.sock"),
            None,
            tmp.path(),
        );
        let settings: Value = serde_json::from_str(launch.args.last().unwrap()).unwrap();
        assert_eq!(
            settings["statusLine"]["command"],
            "'/opt/k/my kennel' statusline"
        );
        assert!(!launch.env.iter().any(|(k, _)| is_path(k)));
    }

    #[test]
    fn your_status_line_is_found_like_claude_finds_it() {
        let tmp = tempfile::tempdir().unwrap();
        let (config, project) = (tmp.path().join("config"), tmp.path().join("api"));
        fs::create_dir_all(project.join(".claude")).unwrap();
        fs::create_dir_all(&config).unwrap();
        assert_eq!(own_status_line(&config, &project), None);
        let line =
            |cmd: &str| json!({"statusLine": {"type": "command", "command": cmd}}).to_string();
        fs::write(config.join("settings.json"), line("user")).unwrap();
        let found = own_status_line(&config, &project).unwrap();
        assert_eq!(command_of(&found), Some("user"));
        // A project file without the key changes nothing; one with it wins.
        fs::write(project.join(".claude/settings.json"), r#"{"model":"x"}"#).unwrap();
        assert_eq!(
            command_of(&own_status_line(&config, &project).unwrap()),
            Some("user")
        );
        fs::write(project.join(".claude/settings.json"), line("shared")).unwrap();
        fs::write(project.join(".claude/settings.local.json"), line("local")).unwrap();
        assert_eq!(
            command_of(&own_status_line(&config, &project).unwrap()),
            Some("local")
        );
        // A broken file is skipped, as claude would not have read it either.
        fs::write(project.join(".claude/settings.local.json"), "{ broken").unwrap();
        assert_eq!(
            command_of(&own_status_line(&config, &project).unwrap()),
            Some("shared")
        );
        assert_eq!(command_of(&json!({"type": "static", "command": "x"})), None);
        assert_eq!(
            command_of(&json!({"type": "command", "command": "  "})),
            None
        );
    }

    #[test]
    fn your_command_gets_the_same_input_and_its_output_is_kept() {
        let tmp = tempfile::tempdir().unwrap();
        let out = run_own(
            r#"read -r line; printf 'got %s in %s nested=%s' "$line" "$(basename "$PWD")" "$KENNEL_STATUSLINE""#,
            b"{\"a\":1}\n",
            tmp.path(),
            OWN_WAIT,
        );
        let base = tmp.path().file_name().unwrap().to_string_lossy();
        assert_eq!(
            String::from_utf8(out).unwrap(),
            format!("got {{\"a\":1}} in {base} nested=1")
        );
        // Printing without reading, and printing several lines with color.
        let out = run_own(
            r"printf '\033[32mone\033[0m\ntwo\n'",
            &[b'x'; 300_000],
            tmp.path(),
            OWN_WAIT,
        );
        assert_eq!(out, b"\x1b[32mone\x1b[0m\ntwo\n");
        assert_eq!(run_own("exit 3", b"", tmp.path(), OWN_WAIT), b"");
    }

    #[test]
    fn a_slow_command_never_holds_claude_up() {
        let tmp = tempfile::tempdir().unwrap();
        // Done printing, then busy for longer than OWN_WAIT: shown at once,
        // since waiting for it to end would have stopped it with nothing.
        // Not on Windows, where Git Bash keeps stdout open in what it starts
        // after closing its own.
        if process::RUNS_SCRIPTS {
            let started = Instant::now();
            let out = run_own("printf done; exec >&-; sleep 30", b"", tmp.path(), OWN_WAIT);
            assert_eq!(out, b"done");
            assert!(started.elapsed() < OWN_WAIT);
        }
        // Never done printing: stopped at the deadline, long before it ends.
        let started = Instant::now();
        let out = run_own(
            "printf partial; exec sleep 30",
            b"",
            tmp.path(),
            Duration::from_millis(300),
        );
        assert_eq!(out, b"");
        assert!(started.elapsed() < OWN_WAIT);
    }

    #[test]
    fn a_stopped_command_takes_what_it_started_along() {
        let tmp = tempfile::tempdir().unwrap();
        // The pid as the system has it: Git Bash's own pids are its own, and
        // it tells Windows' in /proc/PID/winpid, which Linux doesn't have.
        // A busy machine can take longer than the deadline just to start the
        // shell, which is then stopped before it starts anything: tried again
        // with a longer one until it has.
        let pid: u32 = [300, 1000, 3000, 10_000]
            .into_iter()
            .find_map(|ms| {
                let out = run_own(
                    "sleep 30 & { cat /proc/$!/winpid || echo $!; } > started 2>/dev/null; \
                     printf partial; wait",
                    b"",
                    tmp.path(),
                    Duration::from_millis(ms),
                );
                assert_eq!(out, b"");
                let started = fs::read_to_string(tmp.path().join("started")).ok()?;
                started.trim().parse().ok()
            })
            .expect("the command never got to start what it starts");
        let gone = (0..1500).any(|_| {
            thread::sleep(Duration::from_millis(20));
            !crate::platform::memory::alive(pid)
        });
        assert!(gone, "{pid}, started by the stopped command, still runs");
    }
}
