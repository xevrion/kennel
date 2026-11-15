// Opening a file a tab printed, at its line, in your editor: the command
// from the settings, else $VISUAL or $EDITOR, else the first editor kennel
// knows on PATH, else the file's folder in the file manager. Nothing here
// runs on hover; only a click opens.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use gpui_kit::{App, Global};
use kennel::agents;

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

// Looked for on PATH when nothing names an editor: the windowed ones first.
const PROBE: [&str; 11] = [
    "zed", "zeditor", "code", "cursor", "codium", "subl", "nvim", "vim", "hx", "micro", "nano",
];

// The editor a click opens and how. `setting` is the command from the
// settings, `visual` and `editor` the variables, and `on_path` says whether
// a program is installed.
pub fn plan(
    setting: &str,
    visual: Option<&str>,
    editor: Option<&str>,
    on_path: impl Fn(&str) -> bool,
    place: &Place,
) -> Plan {
    let Some(template) = template(setting, visual, editor, on_path) else {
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

// What the settings field shows when it is empty: the command kennel picked
// on its own, placeholders and all, or None when there is none.
pub fn detected() -> Option<String> {
    let var = |key: &str| std::env::var(key).ok();
    let template = template(
        "",
        var("VISUAL").as_deref(),
        var("EDITOR").as_deref(),
        on_path,
    )?;
    let words: Vec<String> = template
        .words
        .iter()
        .map(|w| match w.contains(char::is_whitespace) {
            true => format!("'{w}'"),
            false => w.clone(),
        })
        .collect();
    Some(words.join(" "))
}

// An editor's command with {file}, {line} and {col} still in it.
struct Template {
    name: String,
    terminal: bool,
    words: Vec<String>,
}

fn template(
    setting: &str,
    visual: Option<&str>,
    editor: Option<&str>,
    on_path: impl Fn(&str) -> bool,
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
    let program = PROBE.into_iter().find(|p| on_path(p))?;
    Some(command(vec![program.to_string()], true))
}

// The command `words` make. With {file}, {line} or {col} in them, the words
// are the template; otherwise a known editor gets its own arguments after
// any the words carry, and an unknown one just the file.
fn command(mut words: Vec<String>, terminal_if_unknown: bool) -> Template {
    let name = base_name(&words[0]);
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
        name,
        terminal,
        words,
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

pub fn on_path(program: &str) -> bool {
    std::env::var_os("PATH")
        .is_some_and(|path| std::env::split_paths(&path).any(|dir| dir.join(program).is_file()))
}

// The plan for this machine, from the settings and kennel's environment.
pub fn plan_here(setting: &str, place: &Place) -> Plan {
    let var = |key: &str| std::env::var(key).ok();
    plan(
        setting,
        var("VISUAL").as_deref(),
        var("EDITOR").as_deref(),
        on_path,
        place,
    )
}

// Starts a windowed editor in `cwd` and leaves it running; a thread waits
// for it so it never lingers as a zombie. The variables kennel strips from
// its tabs are stripped here too.
pub fn spawn(program: &str, args: &[String], cwd: &Path) -> Result<(), String> {
    let mut cmd = Command::new(program);
    cmd.args(args)
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let keys: Vec<String> = std::env::vars_os()
        .filter_map(|(key, _)| key.into_string().ok())
        .collect();
    for key in kennel::launch::outer(&keys) {
        cmd.env_remove(key);
    }
    let mut child = cmd.spawn().map_err(|err| match err.kind() {
        std::io::ErrorKind::NotFound => format!("{program} isn't on your PATH"),
        _ => format!("Could not start {program}: {err}"),
    })?;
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
        let how = |visual: &str| plan("", Some(visual), None, none, &p).how;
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
            plan("", Some("ed2"), None, none, &p).how,
            window("ed2", &["/w/src/main.rs"])
        );
        assert_eq!(
            plan("", None, Some("ed2"), none, &p).how,
            tab(&["ed2", "/w/src/main.rs"])
        );
        // An empty variable is as good as unset.
        assert_eq!(
            plan(" ", Some(""), Some("nano"), none, &p).how,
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
            plan("", None, None, |name: &str| installed.contains(&name), &p)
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
        let words =
            |visual: &str| template("", Some(visual), None, |_| false).map(|t| t.words.join(" "));
        assert_eq!(
            words("code").as_deref(),
            Some("code -g {file}:{line}:{col}")
        );
        assert_eq!(words("ed2").as_deref(), Some("ed2 {file}"));
        assert!(template("", None, None, |_| false).is_none());
    }

    #[test]
    fn the_card_says_what_a_click_does() {
        let p = place();
        let zed = plan("zed", None, None, |_| false, &p);
        assert_eq!(describe(&zed, &p), "open in zed at line 42");
        let nvim = plan("nvim", None, None, |_| false, &p);
        assert_eq!(describe(&nvim, &p), "open in nvim at line 42 in a new tab");
        let default = plan("", None, None, |_| false, &p);
        assert_eq!(describe(&default, &p), "show in folder (no editor found)");
        assert_eq!(short_place(&p), "main.rs:42");
    }

    #[test]
    fn graphical_vims_go_to_the_column_too() {
        let p = place();
        let how = |visual: &str| plan("", Some(visual), None, |_| false, &p).how;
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
