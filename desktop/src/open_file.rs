// Opening a file a tab printed, at its line, or a tab's folder, in your
// editor: the command from the settings, else $VISUAL or $EDITOR, else the
// first windowed editor kennel knows on PATH, else one installed as an app
// (platform::files), else a terminal editor on PATH. A file with none of
// those goes to its folder in the file manager. Nothing here runs on hover;
// only a click opens, and always as a program with its arguments, never a
// line a shell reads.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;

use gpui_kit::{App, Global};
use kennel::agents;

use crate::platform::{self, EditorApp};

// The editor command from the settings, kept where the terminal can read
// it when it says which editor a click would open. Empty picks one.
#[derive(Default)]
pub struct EditorSetting(pub String);

impl Global for EditorSetting {}

pub fn setting(cx: &App) -> String {
    cx.try_global::<EditorSetting>()
        .map(|s| s.0.clone())
        .unwrap_or_default()
}

// A file and where in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub path: PathBuf,
    pub line: Option<u32>,
    pub col: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum How {
    // A window of its own: kennel starts it and lets it be.
    Window { program: String, args: Vec<String> },
    // An editor that runs in a terminal: a new shell tab types this in.
    Tab { words: Vec<String> },
    // No editor found: the file's folder in the file manager. Never the
    // file in its default app, which for a script may mean running it.
    Default,
}

// What a click on a file would do, and the editor's name to say so.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    pub name: String,
    pub how: How,
}

// Editors kennel knows how to point at a line: their names, whether they
// run in a terminal, and their arguments.
const KNOWN: &[(&[&str], bool, &[&str])] = &[
    (
        &[
            "code",
            "code-insiders",
            "codium",
            "vscodium",
            "cursor",
            "windsurf",
            "positron",
        ],
        false,
        &["-g", "{file}:{line}:{col}"],
    ),
    (
        &["zed", "zeditor", "zedit", "subl", "sublime_text"],
        false,
        &["{file}:{line}:{col}"],
    ),
    (
        &[
            "idea",
            "idea.sh",
            "pycharm",
            "webstorm",
            "clion",
            "goland",
            "rustrover",
            "phpstorm",
            "rubymine",
            "rider",
            "studio",
            "kate",
        ],
        false,
        &["--line", "{line}", "--column", "{col}", "{file}"],
    ),
    (
        &["gedit", "gnome-text-editor", "emacs"],
        false,
        &["+{line}:{col}", "{file}"],
    ),
    // To vim, +42:7 is the command :42:7, which doesn't move to column 7.
    (&["gvim"], false, &["+call cursor({line},{col})", "{file}"]),
    // These hand what follows -- to nvim.
    (
        &["nvim-qt", "neovide"],
        false,
        &["--", "+call cursor({line},{col})", "{file}"],
    ),
    (&["emacsclient"], false, &["-n", "+{line}:{col}", "{file}"]),
    (&["xed"], false, &["--line", "{line}", "{file}"]),
    (
        &["nvim", "vim"],
        true,
        &["+call cursor({line},{col})", "{file}"],
    ),
    (&["vi", "nvi"], true, &["+{line}", "{file}"]),
    (&["hx", "helix", "micro"], true, &["{file}:{line}:{col}"]),
    (&["nano"], true, &["+{line},{col}", "{file}"]),
    (&["kak"], true, &["+{line}:{col}", "{file}"]),
];

// Looked for on PATH when nothing names an editor: the windowed ones, then
// the apps found, then the ones that run in a terminal. A Mac has vim and
// nano always, so they come after any editor you installed.
const WINDOWED: [&str; 12] = [
    "zed",
    "zeditor",
    "code",
    "cursor",
    "codium",
    "subl",
    "idea",
    "pycharm",
    "webstorm",
    "rustrover",
    "goland",
    "clion",
];
const IN_TERMINAL: [&str; 5] = ["nvim", "vim", "hx", "micro", "nano"];

// The editor a click opens and how. `setting` is the command from the
// settings, `visual` and `editor` the variables, and `on_path` says whether
// a program is installed.
pub fn plan(
    setting: &str,
    visual: Option<&str>,
    editor: Option<&str>,
    on_path: impl Fn(&str) -> bool,
    apps: &[EditorApp],
    place: &Place,
) -> Plan {
    let Some(template) = template(setting, visual, editor, on_path, apps) else {
        return Plan {
            name: "your file manager".into(),
            how: How::Default,
        };
    };
    let mut words = template.words.iter().map(|w| fill(w, place));
    let program = words.next().unwrap_or_default();
    let how = if template.terminal {
        How::Tab {
            words: std::iter::once(program).chain(words).collect(),
        }
    } else {
        How::Window {
            program,
            args: words.collect(),
        }
    };
    Plan {
        name: template.name,
        how,
    }
}

// What opening a tab's folder does: the editor a click on a file would
// open, given the folder in place of the file. The words that point at a
// line ({file}, {line} and {col}, and a known editor's own flags for them,
// like code's -g) are left out, and the folder goes last.
pub fn folder_plan(
    setting: &str,
    visual: Option<&str>,
    editor: Option<&str>,
    on_path: impl Fn(&str) -> bool,
    apps: &[EditorApp],
    folder: &Path,
) -> Plan {
    let Some(template) = template(setting, visual, editor, on_path, apps) else {
        return Plan {
            name: "your file manager".into(),
            how: How::Default,
        };
    };
    let mut words: Vec<String> = template.words[..1].to_vec();
    words.extend(
        template.words[1..]
            .iter()
            .filter(|w| !w.contains('{') && !template.own.contains(&w.as_str()))
            .cloned(),
    );
    words.push(folder.to_string_lossy().into_owned());
    let how = if template.terminal {
        How::Tab { words }
    } else {
        How::Window {
            program: words.remove(0),
            args: words,
        }
    };
    Plan {
        name: template.name,
        how,
    }
}

// What the settings field shows when it is empty: the command kennel picked
// on its own, placeholders and all, or None when there is none.
fn detected(on_path: impl Fn(&str) -> bool, apps: &[EditorApp]) -> Option<String> {
    let var = |key: &str| std::env::var(key).ok();
    let template = template(
        "",
        var("VISUAL").as_deref(),
        var("EDITOR").as_deref(),
        on_path,
        apps,
    )?;
    Some(typed(&template.words))
}

// What the editor setting shows: the command kennel would pick on its own
// (detected) and the editors to pick from (choices).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Found {
    pub detected: Option<String>,
    pub choices: Vec<Choice>,
}

// Looked for afresh each time the settings open, off the UI thread, since
// it searches PATH for every editor kennel knows: once each, not once for
// the placeholder and again for the chips.
pub fn found_here() -> Found {
    found(on_path, &platform::files::editor_apps())
}

fn found(on_path: impl Fn(&str) -> bool, apps: &[EditorApp]) -> Found {
    let known = |p: &str| WINDOWED.contains(&p) || IN_TERMINAL.contains(&p);
    let there: Vec<&str> = (WINDOWED.into_iter().chain(IN_TERMINAL))
        .filter(|p| on_path(p))
        .collect();
    // $VISUAL or $EDITOR can name one kennel doesn't know.
    let here = |p: &str| match known(p) {
        true => there.contains(&p),
        false => on_path(p),
    };
    Found {
        detected: detected(here, apps),
        choices: choices(here, apps),
    }
}

// The words as one line the settings field takes back: quoted where a
// word has a space, as agents::words reads them.
fn typed(words: &[String]) -> String {
    let words: Vec<String> = words
        .iter()
        .map(|w| match w.contains(char::is_whitespace) {
            true => format!("'{w}'"),
            false => w.clone(),
        })
        .collect();
    words.join(" ")
}

// An editor to pick in the settings: its name and the command that goes
// in the field.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub name: String,
    pub command: String,
}

// Every editor kennel finds: the windowed ones on PATH, the apps, then the
// terminal ones on PATH. An app is left out only when a button by its
// command's name stands for it already: that name is on PATH, it is one of
// the names listed here (xed, say, is on every Mac but listed only as
// Xcode), and no app before it has the same name (Zed Preview stays beside
// a zed button).
pub fn choices(on_path: impl Fn(&str) -> bool, apps: &[EditorApp]) -> Vec<Choice> {
    let by_name = |name: &str| Choice {
        name: name.to_string(),
        command: name.to_string(),
    };
    let mut found: Vec<Choice> = WINDOWED
        .into_iter()
        .filter(|p| on_path(p))
        .map(by_name)
        .collect();
    let listed =
        |name: &str| on_path(name) && (WINDOWED.contains(&name) || IN_TERMINAL.contains(&name));
    found.extend(
        apps.iter()
            .enumerate()
            .filter(|&(i, app)| {
                !listed(app.on_path) || apps[..i].iter().any(|a| a.on_path == app.on_path)
            })
            .map(|(_, app)| Choice {
                name: app.name.clone(),
                command: typed(&app.words),
            }),
    );
    found.extend(IN_TERMINAL.into_iter().filter(|p| on_path(p)).map(by_name));
    found
}

// The editors installed as apps, looked for once: a click on a file asks
// on every hover card, and an app installed while kennel runs is found
// next time it starts. The settings look again each time they open.
fn installed() -> &'static [EditorApp] {
    static APPS: OnceLock<Vec<EditorApp>> = OnceLock::new();
    APPS.get_or_init(platform::files::editor_apps)
}

// An editor's command with {file}, {line} and {col} still in it, and the
// arguments kennel adds for it when it is a known one.
struct Template {
    name: String,
    terminal: bool,
    words: Vec<String>,
    own: &'static [&'static str],
}

fn template(
    setting: &str,
    visual: Option<&str>,
    editor: Option<&str>,
    on_path: impl Fn(&str) -> bool,
    apps: &[EditorApp],
) -> Option<Template> {
    let chosen = [(setting, false), (visual.unwrap_or(""), false)]
        .into_iter()
        .chain([(editor.unwrap_or(""), true)])
        .find_map(|(line, terminal)| {
            let words = agents::words(line.trim()).filter(|w| !w.is_empty())?;
            Some((words, terminal))
        });
    if let Some((words, terminal_if_unknown)) = chosen {
        return Some(command(words, terminal_if_unknown));
    }
    if let Some(program) = WINDOWED.into_iter().find(|p| on_path(p)) {
        return Some(command(vec![program.to_string()], true));
    }
    if let Some(app) = apps.first() {
        let mut found = command(app.words.clone(), false);
        found.name = app.name.clone();
        return Some(found);
    }
    let program = IN_TERMINAL.into_iter().find(|p| on_path(p))?;
    Some(command(vec![program.to_string()], true))
}

// The command `words` make. With {file}, {line} or {col} in them, the words
// are the template; otherwise a known editor gets its own arguments after
// any the words carry, and an unknown one just the file.
fn command(mut words: Vec<String>, terminal_if_unknown: bool) -> Template {
    let name = base_name(&words[0]);
    let shown = shown_name(&words[0]);
    let known = KNOWN
        .iter()
        .find(|(names, _, _)| names.contains(&name.as_str()));
    let no_window = words[1..]
        .iter()
        .any(|w| matches!(w.as_str(), "-nw" | "-t" | "--no-window-system" | "-tty"));
    let terminal = no_window || known.map_or(terminal_if_unknown, |(_, terminal, _)| *terminal);
    if !words.iter().any(|w| w.contains('{')) {
        match known {
            // emacs -nw takes the same +line:col.
            Some((_, _, own)) => words.extend(own.iter().map(|w| w.to_string())),
            None => words.push("{file}".into()),
        }
    }
    Template {
        name: shown,
        terminal,
        words,
        own: known.map_or(&[], |(_, _, own)| *own),
    }
}

fn fill(word: &str, place: &Place) -> String {
    word.replace("{file}", &place.path.to_string_lossy())
        .replace("{line}", &place.line.unwrap_or(1).to_string())
        .replace("{col}", &place.col.unwrap_or(1).to_string())
}

fn base_name(program: &str) -> String {
    Path::new(program)
        .file_name()
        .map_or_else(|| program.to_string(), |n| n.to_string_lossy().into_owned())
}

// The name toasts and the hover card say: the program's, or for one inside
// a Mac app the app's, "Zed" for /Applications/Zed.app/Contents/MacOS/cli.
// A known editor is still found by the program's own name (code inside its
// bundle).
fn shown_name(program: &str) -> String {
    Path::new(program)
        .components()
        .filter_map(|c| c.as_os_str().to_str()?.strip_suffix(".app"))
        .next()
        .map_or_else(|| base_name(program), str::to_string)
}

// What the hover card says a click does: "open in zed at line 42".
pub fn describe(plan: &Plan, place: &Place) -> String {
    if plan.how == How::Default {
        return "show in folder (no editor found)".into();
    }
    let at = match place.line {
        None => String::new(),
        Some(line) => format!(" at line {line}"),
    };
    let tab = if matches!(plan.how, How::Tab { .. }) {
        " in a new tab"
    } else {
        ""
    };
    format!("open in {}{at}{tab}", plan.name)
}

// "main.rs:42", for saying what is being opened.
pub fn short_place(place: &Place) -> String {
    let name = place
        .path
        .file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    match place.line {
        Some(line) => format!("{name}:{line}"),
        None => name,
    }
}

// Found the way the system would start it, so on Windows through PATHEXT
// (code.cmd).
pub fn on_path(program: &str) -> bool {
    kennel::platform::find_program(program).is_some()
}

// The plan for this machine, from the settings and kennel's environment.
pub fn plan_here(setting: &str, place: &Place) -> Plan {
    let var = |key: &str| std::env::var(key).ok();
    plan(
        setting,
        var("VISUAL").as_deref(),
        var("EDITOR").as_deref(),
        on_path,
        installed(),
        place,
    )
}

// The same for opening a tab's folder.
pub fn folder_plan_here(setting: &str, folder: &Path) -> Plan {
    let var = |key: &str| std::env::var(key).ok();
    folder_plan(
        setting,
        var("VISUAL").as_deref(),
        var("EDITOR").as_deref(),
        on_path,
        installed(),
        folder,
    )
}

// Starts a windowed editor in `cwd` and leaves it running; a thread waits
// for it so it never lingers as a zombie. The variables kennel strips from
// its tabs are stripped here too.
// A bare name is looked up first, so on Windows code.cmd starts too.
pub fn spawn(program: &str, args: &[String], cwd: &Path) -> Result<(), String> {
    let found = match kennel::platform::names_a_path(program) {
        true => None,
        false => kennel::platform::find_program(program),
    };
    let mut cmd = Command::new(found.as_deref().unwrap_or(Path::new(program)));
    cmd.args(args).current_dir(cwd);
    start(cmd).map_err(|err| match err.kind() {
        std::io::ErrorKind::NotFound => format!("{program} isn't on your PATH"),
        _ => format!("Could not start {program}: {err}"),
    })
}

// Starts `cmd` with nothing to read or write and leaves it running, as
// spawn does: the file manager that shows a file (platform::files::reveal).
pub fn start(mut cmd: Command) -> std::io::Result<()> {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let keys: Vec<String> = std::env::vars_os()
        .filter_map(|(key, _)| key.into_string().ok())
        .collect();
    for key in kennel::launch::outer(&keys) {
        cmd.env_remove(key);
    }
    let mut child = cmd.spawn()?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place() -> Place {
        Place {
            path: PathBuf::from("/w/src/main.rs"),
            line: Some(42),
            col: Some(7),
        }
    }

    fn window(program: &str, args: &[&str]) -> How {
        How::Window {
            program: program.into(),
            args: args.iter().map(|a| a.to_string()).collect(),
        }
    }

    fn tab(words: &[&str]) -> How {
        How::Tab {
            words: words.iter().map(|a| a.to_string()).collect(),
        }
    }

    #[test]
    fn known_editors_get_their_own_line_arguments() {
        let none = |_: &str| false;
        let p = place();
        let how = |visual: &str| plan("", Some(visual), None, none, &[], &p).how;
        assert_eq!(how("code"), window("code", &["-g", "/w/src/main.rs:42:7"]));
        assert_eq!(
            how("/usr/bin/zed"),
            window("/usr/bin/zed", &["/w/src/main.rs:42:7"])
        );
        assert_eq!(
            how("idea"),
            window("idea", &["--line", "42", "--column", "7", "/w/src/main.rs"])
        );
        assert_eq!(
            how("nvim"),
            tab(&["nvim", "+call cursor(42,7)", "/w/src/main.rs"])
        );
        assert_eq!(how("hx"), tab(&["hx", "/w/src/main.rs:42:7"]));
        // Arguments the variable carries stay, before the file.
        assert_eq!(
            how("code --new-window"),
            window("code", &["--new-window", "-g", "/w/src/main.rs:42:7"])
        );
        assert_eq!(
            how("emacs -nw"),
            tab(&["emacs", "-nw", "+42:7", "/w/src/main.rs"])
        );
    }

    #[test]
    fn the_setting_wins_and_fills_its_placeholders() {
        let p = place();
        let plan = plan(
            "my-editor --goto {file}:{line} --col={col}",
            Some("code"),
            Some("vim"),
            |_| true,
            &[],
            &p,
        );
        assert_eq!(plan.name, "my-editor");
        assert_eq!(
            plan.how,
            window("my-editor", &["--goto", "/w/src/main.rs:42", "--col=7"])
        );
    }

    #[test]
    fn unknown_editors_get_the_file_and_editor_means_a_terminal() {
        let p = place();
        let none = |_: &str| false;
        assert_eq!(
            plan("", Some("ed2"), None, none, &[], &p).how,
            window("ed2", &["/w/src/main.rs"])
        );
        assert_eq!(
            plan("", None, Some("ed2"), none, &[], &p).how,
            tab(&["ed2", "/w/src/main.rs"])
        );
        // An empty variable is as good as unset.
        assert_eq!(
            plan(" ", Some(""), Some("nano"), none, &[], &p).how,
            tab(&["nano", "+42,7", "/w/src/main.rs"])
        );
    }

    #[test]
    fn without_variables_kennel_looks_on_path_then_gives_up() {
        let p = Place {
            line: None,
            col: None,
            ..place()
        };
        let plan_with = |installed: &'static [&'static str]| {
            plan(
                "",
                None,
                None,
                |name: &str| installed.contains(&name),
                &[],
                &p,
            )
        };
        assert_eq!(
            plan_with(&["vim", "code"]).how,
            window("code", &["-g", "/w/src/main.rs:1:1"])
        );
        assert_eq!(
            plan_with(&["vim"]).how,
            tab(&["vim", "+call cursor(1,1)", "/w/src/main.rs"])
        );
        assert_eq!(plan_with(&[]).how, How::Default);
    }

    #[test]
    fn the_setting_shows_what_kennel_picked() {
        let words = |visual: &str| {
            template("", Some(visual), None, |_| false, &[]).map(|t| t.words.join(" "))
        };
        assert_eq!(
            words("code").as_deref(),
            Some("code -g {file}:{line}:{col}")
        );
        assert_eq!(words("ed2").as_deref(), Some("ed2 {file}"));
        assert!(template("", None, None, |_| false, &[]).is_none());
    }

    #[test]
    fn the_card_says_what_a_click_does() {
        let p = place();
        let zed = plan("zed", None, None, |_| false, &[], &p);
        assert_eq!(describe(&zed, &p), "open in zed at line 42");
        let nvim = plan("nvim", None, None, |_| false, &[], &p);
        assert_eq!(describe(&nvim, &p), "open in nvim at line 42 in a new tab");
        let default = plan("", None, None, |_| false, &[], &p);
        assert_eq!(describe(&default, &p), "show in folder (no editor found)");
        assert_eq!(short_place(&p), "main.rs:42");
    }

    fn zed_app() -> EditorApp {
        EditorApp {
            name: "Zed".into(),
            words: vec![
                "/Applications/Zed.app/Contents/MacOS/cli".into(),
                "{file}:{line}:{col}".into(),
            ],
            on_path: "zed",
        }
    }

    #[test]
    fn folders_open_in_the_same_editor_without_a_line() {
        let dir = Path::new("/w/my app");
        let none = |_: &str| false;
        let how = |setting: &str| folder_plan(setting, None, None, none, &[], dir).how;
        assert_eq!(how("code"), window("code", &["/w/my app"]));
        assert_eq!(how("code -g {file}:{line}"), window("code", &["/w/my app"]));
        assert_eq!(
            how("code --new-window"),
            window("code", &["--new-window", "/w/my app"])
        );
        assert_eq!(how("idea"), window("idea", &["/w/my app"]));
        assert_eq!(how("xed"), window("xed", &["/w/my app"]));
        assert_eq!(how("nvim"), tab(&["nvim", "/w/my app"]));
        assert_eq!(
            how("my-editor --goto {file}:{line}"),
            window("my-editor", &["--goto", "/w/my app"])
        );
        assert_eq!(how(""), How::Default);
    }

    #[test]
    fn an_app_comes_after_windowed_editors_on_path_and_before_terminal_ones() {
        let p = place();
        let apps = [zed_app()];
        let with = |installed: &'static [&'static str]| {
            plan("", None, None, |n: &str| installed.contains(&n), &apps, &p)
        };
        let zed = with(&["vim"]);
        assert_eq!(zed.name, "Zed");
        assert_eq!(
            zed.how,
            window(
                "/Applications/Zed.app/Contents/MacOS/cli",
                &["/w/src/main.rs:42:7"]
            )
        );
        assert_eq!(with(&["code", "vim"]).name, "code");
        let folder = folder_plan("", None, None, |_| false, &apps, Path::new("/w"));
        assert_eq!(
            folder.how,
            window("/Applications/Zed.app/Contents/MacOS/cli", &["/w"])
        );
        // Picked in the settings, the app's command says its name too.
        let typed = "'/Applications/Zed.app/Contents/MacOS/cli' {file}:{line}:{col}";
        assert_eq!(plan(typed, None, None, |_| false, &[], &p).name, "Zed");
    }

    // The settings' placeholder and chips come from one search of PATH,
    // each known editor looked for once, and say what each would alone.
    #[test]
    fn the_settings_look_for_each_editor_once() {
        let apps = [zed_app()];
        let asked = std::cell::RefCell::new(Vec::<String>::new());
        let on_path = |n: &str| {
            asked.borrow_mut().push(n.to_string());
            ["vim", "code"].contains(&n)
        };
        let found = found(on_path, &apps);
        // Only the known ones: $VISUAL or $EDITOR may name another.
        let asked: Vec<String> = (asked.into_inner().into_iter())
            .filter(|n| WINDOWED.contains(&n.as_str()) || IN_TERMINAL.contains(&n.as_str()))
            .collect();
        let mut once = asked.clone();
        once.sort();
        once.dedup();
        assert_eq!(asked.len(), once.len(), "{asked:?}");
        let alone = |n: &str| ["vim", "code"].contains(&n);
        assert_eq!(found.choices, choices(alone, &apps));
        // $VISUAL and $EDITOR are the environment's, so only compare.
        let var = |key: &str| std::env::var(key).ok();
        let alone_detected = template(
            "",
            var("VISUAL").as_deref(),
            var("EDITOR").as_deref(),
            alone,
            &apps,
        )
        .map(|t| typed(&t.words));
        assert_eq!(found.detected, alone_detected);
    }

    #[test]
    fn the_settings_offer_every_editor_found_once() {
        let apps = [zed_app()];
        let names = |installed: &'static [&'static str]| {
            choices(|n: &str| installed.contains(&n), &apps)
                .into_iter()
                .map(|c| (c.name, c.command))
                .collect::<Vec<_>>()
        };
        let pair = |a: &str, b: &str| (a.to_string(), b.to_string());
        assert_eq!(
            names(&["vim", "code"]),
            [
                pair("code", "code"),
                pair(
                    "Zed",
                    "/Applications/Zed.app/Contents/MacOS/cli {file}:{line}:{col}"
                ),
                pair("vim", "vim"),
            ]
        );
        // zed on PATH is the same editor as the app.
        assert_eq!(names(&["zed"]), [pair("zed", "zed")]);
    }

    #[test]
    fn an_app_whose_command_gets_no_button_of_its_own_stays_listed() {
        let app = |name: &str, program: &str, on_path: &'static str| EditorApp {
            name: name.into(),
            words: vec![program.into(), "{file}".into()],
            on_path,
        };
        let apps = [
            app("Zed", "/z/cli", "zed"),
            app("Zed Preview", "/zp/cli", "zed"),
            app(
                "Visual Studio Code - Insiders",
                "/i/code-insiders",
                "code-insiders",
            ),
            app("Xcode", "/x/xed", "xed"),
        ];
        // Every Mac has /usr/bin/xed, which no button by name lists.
        let on_path = |n: &str| ["xed", "code-insiders", "zed"].contains(&n);
        let names: Vec<String> = choices(on_path, &apps)
            .into_iter()
            .map(|c| c.name)
            .collect();
        assert_eq!(
            names,
            [
                "zed",
                "Zed Preview",
                "Visual Studio Code - Insiders",
                "Xcode"
            ]
        );
    }

    #[test]
    fn graphical_vims_go_to_the_column_too() {
        let p = place();
        let how = |visual: &str| plan("", Some(visual), None, |_| false, &[], &p).how;
        assert_eq!(
            how("gvim"),
            window("gvim", &["+call cursor(42,7)", "/w/src/main.rs"])
        );
        assert_eq!(
            how("neovide"),
            window("neovide", &["--", "+call cursor(42,7)", "/w/src/main.rs"])
        );
    }
}
