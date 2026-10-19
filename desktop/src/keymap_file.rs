// keys.json: your own keys, in kennel's state folder next to desktop.json.
//
//     {
//       "version": 1,
//       "keys": {
//         "new-tab": "ctrl+t",
//         "next-tab": ["alt+j", "ctrl+pagedown"],
//         "sleep-tab": null
//       }
//     }
//
// Each action the file names gets exactly the keys it lists, and null or []
// takes them all away. Actions it doesn't name keep the keys they start
// with, so a file written on Linux works on a Mac for everything it leaves
// out. A key the file gives one action is taken from any other that had it.
//
// kennel only reads the file. What is wrong with it is said in a toast,
// that one entry is skipped, and the rest still apply; a file that isn't
// JSON at all, or is a version this kennel can't read, leaves every key as
// it was by default.

use std::fmt;

use serde::Deserialize;
use serde::de::{Deserializer, MapAccess, Visitor};
use serde_json::Value;

use crate::actions::CONTEXT;
use crate::keys::{ENTRIES, Entry, Key, default_keys, defaults};
use crate::platform::System;

pub const FILE: &str = "keys.json";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    // An error skipped something the file says; a warning only tells.
    pub error: bool,
    pub text: String,
}

impl Problem {
    fn error(text: String) -> Problem {
        Problem {
            error: true,
            text: format!("{FILE}: {text}"),
        }
    }

    fn warning(text: String) -> Problem {
        Problem {
            error: false,
            text: format!("{FILE}: {text}"),
        }
    }
}

#[derive(Deserialize)]
struct File {
    version: Option<Value>,
    keys: Option<Entries>,
    #[serde(flatten)]
    other: serde_json::Map<String, Value>,
}

// The "keys" object in the order it is written, which decides who keeps a
// key two entries both ask for: the one written first.
struct Entries(Vec<(String, Value)>);

impl<'de> Deserialize<'de> for Entries {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Entries, D::Error> {
        struct InOrder;
        impl<'de> Visitor<'de> for InOrder {
            type Value = Entries;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("an object of action ids and their keys")
            }
            fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Entries, M::Error> {
                let mut entries = Vec::new();
                while let Some(entry) = map.next_entry()? {
                    entries.push(entry);
                }
                Ok(Entries(entries))
            }
        }
        deserializer.deserialize_map(InOrder)
    }
}

// The keys `text` makes, ENTRIES' in ENTRIES' order, and what was wrong
// with it.
pub fn read(text: &str, system: System) -> (Vec<Vec<Key>>, Vec<Problem>) {
    if text.trim().is_empty() {
        return (default_keys(system), Vec::new());
    }
    let file: File = match serde_json::from_str(text) {
        Ok(file) => file,
        Err(err) => {
            let message = err.to_string();
            let message = message.split(" at line ").next().unwrap_or_default();
            let text = format!(
                "line {}: {message}. kennel uses its own keys until the file reads",
                err.line()
            );
            return (default_keys(system), vec![Problem::error(text)]);
        }
    };
    if let Some(version) = file.version.filter(|v| v.as_u64() != Some(1)) {
        let text = format!(
            "version {version} is not one this kennel reads, so it uses its own keys. \
             the version it reads is 1"
        );
        return (default_keys(system), vec![Problem::error(text)]);
    }
    let mut problems: Vec<Problem> = file
        .other
        .keys()
        .map(|name| {
            Problem::warning(format!(
                "\"{name}\" is not something kennel reads. it reads \"version\" and \"keys\""
            ))
        })
        .collect();
    let entries = file.keys.map(|keys| keys.0).unwrap_or_default();
    let (keys, more) = merge(system, &entries);
    problems.extend(more);
    (keys, problems)
}

// The defaults with the file's entries laid over them, in the order the
// file has them.
fn merge(system: System, entries: &[(String, Value)]) -> (Vec<Vec<Key>>, Vec<Problem>) {
    let mut live = default_keys(system);
    let mut named = vec![false; ENTRIES.len()];
    let mut problems = Vec::new();
    for (id, value) in entries {
        let Some(at) = crate::keys::index(id) else {
            let near = nearest(id)
                .map(|n| format!(". did you mean {n}?"))
                .unwrap_or_default();
            problems.push(Problem::error(format!(
                "\"{id}\" is not one of kennel's actions{near}"
            )));
            continue;
        };
        let entry = &ENTRIES[at];
        let keys = match keys_of(id, value, system, entry, &mut problems) {
            Some(keys) => keys,
            None => continue,
        };
        if named[at] {
            problems.push(Problem::warning(format!(
                "\"{id}\" is there twice, and the last one counts"
            )));
        }
        let mut kept = Vec::new();
        for key in keys {
            let label = key.label(system);
            let owner = (0..ENTRIES.len()).find(|&other| {
                other != at
                    && named[other]
                    && meets(entry, &ENTRIES[other])
                    && live[other].contains(&key)
            });
            if let Some(owner) = owner {
                problems.push(Problem::error(format!(
                    "{label} is already {}'s, so {id} goes without it",
                    ENTRIES[owner].id
                )));
                continue;
            }
            for other in 0..ENTRIES.len() {
                if other != at && meets(entry, &ENTRIES[other]) && live[other].contains(&key) {
                    live[other].retain(|k| *k != key);
                    problems.push(Problem::warning(format!(
                        "{label} was {}'s and is {id}'s now",
                        ENTRIES[other].id
                    )));
                }
            }
            if !kept.contains(&key) {
                kept.push(key);
            }
        }
        live[at] = kept;
        named[at] = true;
    }
    (live, problems)
}

// An entry's keys, or None when anything about them is wrong, which skips
// the whole entry rather than leave it with half of what was meant.
fn keys_of(
    id: &str,
    value: &Value,
    system: System,
    entry: &Entry,
    problems: &mut Vec<Problem>,
) -> Option<Vec<Key>> {
    let texts: Vec<&str> = match value {
        Value::Null => Vec::new(),
        Value::String(text) => vec![text.as_str()],
        Value::Array(list) if list.iter().all(Value::is_string) => {
            list.iter().filter_map(Value::as_str).collect()
        }
        _ => {
            problems.push(Problem::error(format!(
                "{id} takes a key, a list of keys, or null for none"
            )));
            return None;
        }
    };
    let mut keys = Vec::new();
    for text in texts {
        let key = match Key::parse(text, system) {
            Ok(key) => key,
            Err(err) => {
                problems.push(Problem::error(format!("{id}: {err}")));
                return None;
            }
        };
        match check(&key, id, entry, system) {
            Ok(warning) => {
                if let Some(warning) = warning {
                    problems.push(Problem::warning(warning));
                }
            }
            Err(err) => {
                problems.push(Problem::error(format!("{err}, so {id} keeps its keys")));
                return None;
            }
        }
        keys.push(key);
    }
    Some(keys)
}

// Whether a key can be `id`'s on a system: Err says why not, and Ok can
// still carry a word of warning.
fn check(key: &Key, id: &str, entry: &Entry, system: System) -> Result<Option<String>, String> {
    let label = key.label(system);
    let spelling = key.spelling();
    let in_terminal = entry.in_terminal();
    let modified = key.ctrl || key.alt || key.cmd;
    // Shift+insert pastes in terminals, as kennel's own paste does; insert
    // alone is vim's, mc's and the text fields'.
    let insert = key.name == "insert" && (key.shift || key.ctrl);
    if entry.takes_typing() && !modified && !key.is_function_key() && !insert {
        let held = match system {
            System::Mac => "cmd, ctrl or option",
            System::Linux | System::Windows => "ctrl or alt",
        };
        return Err(format!(
            "{label} has no {held}, so it would take typing away from the tab or the \
             dialog's fields"
        ));
    }
    if let Some(why) = reserved(key, &spelling, system) {
        return Err(format!("{label} {why}"));
    }
    if system == System::Linux && key.cmd {
        return Ok(Some(format!(
            "{label} may never reach kennel. your desktop keeps most super keys for itself"
        )));
    }
    if system == System::Mac && key.alt && !key.cmd && !key.ctrl && key.name.chars().count() == 1 {
        return Ok(Some(format!(
            "kennel takes {label} for itself. it types a character on many keyboard layouts"
        )));
    }
    // Graphics overlays and assistants take alt keys for the whole system
    // (see WINDOWS in keys.rs), and alt+shift switches keyboard layouts.
    if system == System::Windows && key.alt {
        return Ok(Some(format!(
            "{label} may never reach kennel. overlays and assistants on Windows often take alt keys"
        )));
    }
    let a_default = defaults(system, id)
        .iter()
        .filter_map(|text| Key::parse(text, system).ok())
        .any(|k| k == *key);
    if in_terminal
        && !a_default
        && let Some(who) = used_in_tabs(key)
    {
        return Ok(Some(format!("kennel takes {label} from every tab. {who}")));
    }
    Ok(None)
}

// Keys the system keeps for itself, which never reach kennel, and why.
fn reserved(key: &Key, spelling: &str, system: System) -> Option<&'static str> {
    let arrow = matches!(key.name.as_str(), "up" | "down" | "left" | "right");
    match system {
        System::Mac => {
            if ["cmd+tab", "cmd+space", "alt+cmd+escape"].contains(&spelling) {
                Some("is the Mac's own")
            } else if key.ctrl && arrow {
                Some("is Mission Control's")
            } else if ["shift+cmd+3", "shift+cmd+4", "shift+cmd+5"].contains(&spelling) {
                Some("takes a screenshot on the Mac")
            } else {
                None
            }
        }
        System::Windows => {
            if key.cmd {
                Some("is Windows' own, as every Windows key is")
            } else if key.ctrl && key.alt {
                Some("is AltGr on Windows, which types characters")
            } else if [
                "alt+tab",
                "alt+f4",
                "alt+space",
                "alt+escape",
                "ctrl+escape",
            ]
            .contains(&spelling)
            {
                Some("is Windows' own")
            } else {
                None
            }
        }
        System::Linux => None,
    }
}

// Who already uses a key in a tab: claude and codex, the line editor of
// your shell, and full-screen programs.
fn used_in_tabs(key: &Key) -> Option<&'static str> {
    let only_ctrl = key.ctrl && !key.alt && !key.shift && !key.cmd;
    let only_alt = key.alt && !key.ctrl && !key.shift && !key.cmd;
    if key.is_function_key() && !key.ctrl && !key.alt && !key.cmd {
        return Some("htop, mc and other full-screen programs use it");
    }
    let letter = key.name.len() == 1 && key.name.chars().all(|c| c.is_ascii_lowercase());
    if only_ctrl {
        return match key.name.as_str() {
            "c" => Some("it stops the program in the tab"),
            "d" => Some("it ends input, which closes a shell"),
            "z" => Some("it suspends the program in the tab"),
            "r" => Some("claude and your shell search history with it"),
            "v" => Some("claude pastes images with it"),
            _ if letter => Some("claude, codex and your shell use it"),
            _ => None,
        };
    }
    if only_alt {
        return match key.name.as_str() {
            "b" | "f" | "d" | "backspace" => Some("claude and your shell move by words with it"),
            "o" | "p" | "r" | "t" | "m" | "enter" | "up" | "down" => {
                Some("claude or codex uses it")
            }
            "." | "y" | "c" | "l" | "u" => Some("your shell's line editor uses it"),
            _ => None,
        };
    }
    None
}

// Whether two entries' keys can be live at once, so one key can't be both
// of theirs: the window's own keys reach everywhere, the others only where
// their surface is.
fn meets(a: &Entry, b: &Entry) -> bool {
    a.binds.iter().any(|&(here, _)| {
        b.binds
            .iter()
            .any(|&(there, _)| here == there || here == CONTEXT || there == CONTEXT)
    })
}

// The id closest to a mistyped one, when it is close enough to be meant.
fn nearest(id: &str) -> Option<&'static str> {
    ENTRIES
        .iter()
        .map(|entry| (distance(id, entry.id), entry.id))
        .filter(|&(d, _)| d <= 3)
        .min_by_key(|&(d, _)| d)
        .map(|(_, id)| id)
}

// Edits from one word to the other.
fn distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut last = row[0];
        row[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let next = (last + usize::from(ca != *cb))
                .min(row[j] + 1)
                .min(row[j + 1] + 1);
            last = row[j + 1];
            row[j + 1] = next;
        }
    }
    row[b.len()]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys::index;

    const SYSTEMS: [System; 3] = [System::Linux, System::Mac, System::Windows];

    fn keys_of(keys: &[Vec<Key>], id: &str, system: System) -> Vec<String> {
        keys[index(id).unwrap()]
            .iter()
            .map(|k| k.label(system))
            .collect()
    }

    fn errors(problems: &[Problem]) -> Vec<&str> {
        problems
            .iter()
            .filter(|p| p.error)
            .map(|p| p.text.as_str())
            .collect()
    }

    #[test]
    fn no_file_and_an_empty_one_leave_the_defaults() {
        for system in SYSTEMS {
            assert_eq!(read("", system), (default_keys(system), Vec::new()));
            assert_eq!(read("{}", system), (default_keys(system), Vec::new()));
            assert_eq!(
                read(r#"{"version": 1, "keys": {}}"#, system),
                (default_keys(system), Vec::new())
            );
        }
    }

    #[test]
    fn named_actions_get_exactly_their_keys() {
        let linux = System::Linux;
        let (keys, problems) = read(
            r#"{"version": 1, "keys": {
                "next-tab": ["alt+j", "ctrl+pagedown"],
                "sleep-tab": null,
                "close-tab": [],
                "quick-switch": "mod+p"
            }}"#,
            linux,
        );
        assert_eq!(keys_of(&keys, "next-tab", linux), ["alt+j", "ctrl+pgdn"]);
        assert!(keys_of(&keys, "sleep-tab", linux).is_empty());
        assert!(keys_of(&keys, "close-tab", linux).is_empty());
        // ctrl+p moves up in claude's own lists, which it says.
        assert_eq!(keys_of(&keys, "quick-switch", linux), ["ctrl+p"]);
        assert!(errors(&problems).is_empty());
        assert_eq!(problems.len(), 1);
        assert!(problems[0].text.contains("ctrl+p"));
        // The rest keep theirs.
        assert_eq!(keys_of(&keys, "new-tab", linux), ["alt+n"]);
    }

    #[test]
    fn a_key_moved_to_another_action_leaves_the_first() {
        let linux = System::Linux;
        let (keys, problems) = read(r#"{"keys": {"new-tab": "ctrl+shift+t"}}"#, linux);
        assert_eq!(keys_of(&keys, "new-tab", linux), ["ctrl+shift+t"]);
        assert!(keys_of(&keys, "reopen-tab", linux).is_empty());
        assert_eq!(
            problems,
            [Problem::warning(
                "ctrl+shift+t was reopen-tab's and is new-tab's now".into()
            )]
        );
        // A default that loses one key keeps its others.
        let (keys, _) = read(r#"{"keys": {"new-tab": "ctrl+shift+w"}}"#, linux);
        assert_eq!(keys_of(&keys, "close-tab", linux), ["alt+w"]);
    }

    #[test]
    fn two_entries_asking_for_one_key_leave_it_with_the_first() {
        let linux = System::Linux;
        let (keys, problems) = read(
            r#"{"keys": {"new-tab": "ctrl+t", "reopen-tab": ["ctrl+t", "ctrl+shift+t"]}}"#,
            linux,
        );
        assert_eq!(keys_of(&keys, "new-tab", linux), ["ctrl+t"]);
        assert_eq!(keys_of(&keys, "reopen-tab", linux), ["ctrl+shift+t"]);
        assert_eq!(
            errors(&problems),
            ["keys.json: ctrl+t is already new-tab's, so reopen-tab goes without it"]
        );
    }

    #[test]
    fn keys_in_different_surfaces_do_not_collide() {
        // alt+b in the new tab dialog and alt+b on a card never meet.
        let linux = System::Linux;
        let (keys, problems) = read(r#"{"keys": {"retry-tab": "alt+b"}}"#, linux);
        assert_eq!(keys_of(&keys, "retry-tab", linux), ["alt+b"]);
        assert_eq!(keys_of(&keys, "toggle-worktree", linux), ["alt+b"]);
        assert!(problems.is_empty());
    }

    #[test]
    fn mistakes_skip_their_entry_and_say_so() {
        let linux = System::Linux;
        let (keys, problems) = read(
            r#"{"keys": {
                "nxt-tab": "alt+j",
                "new-tab": "ctrl+banana",
                "sleep-tab": ["alt+x", "y"],
                "rename-tab": 3,
                "show-usage": "alt+shift+l"
            }}"#,
            linux,
        );
        assert_eq!(
            errors(&problems),
            [
                "keys.json: \"nxt-tab\" is not one of kennel's actions. did you mean next-tab?",
                "keys.json: new-tab: banana in \"ctrl+banana\" is not a key kennel knows",
                "keys.json: y has no ctrl or alt, so it would take typing away from the tab \
                 or the dialog's fields, so sleep-tab keeps its keys",
                "keys.json: rename-tab takes a key, a list of keys, or null for none",
            ]
        );
        assert_eq!(keys_of(&keys, "new-tab", linux), ["alt+n"]);
        assert_eq!(keys_of(&keys, "sleep-tab", linux), ["alt+z"]);
        assert_eq!(keys_of(&keys, "rename-tab", linux), ["alt+e"]);
        // The good entry still applies.
        assert_eq!(keys_of(&keys, "show-usage", linux), ["alt+shift+l"]);
    }

    // GPUI runs a dialog's key before its text field gets the character, so
    // {"focus-task": "t"} would eat every t typed in the new tab dialog.
    #[test]
    fn plain_keys_are_refused_where_a_dialog_takes_typing() {
        for (id, key) in [
            ("focus-task", "t"),
            ("toggle-worktree", "shift+b"),
            ("env-save", "s"),
        ] {
            let text = format!(r#"{{"keys": {{"{id}": "{key}"}}}}"#);
            let (keys, problems) = read(&text, System::Linux);
            assert_eq!(errors(&problems).len(), 1, "{id}: {key}");
            assert!(problems[0].text.contains("the dialog's fields"), "{id}");
            assert_eq!(keys, default_keys(System::Linux), "{id}");
        }
    }

    #[test]
    fn plain_keys_are_fine_where_nothing_takes_typing() {
        let (keys, problems) = read(r#"{"keys": {"wake-tab": ["enter", "w"]}}"#, System::Linux);
        assert_eq!(keys_of(&keys, "wake-tab", System::Linux), ["enter", "w"]);
        assert!(problems.is_empty());
    }

    #[test]
    fn insert_needs_shift_and_function_keys_come_with_a_warning() {
        let linux = System::Linux;
        let (keys, problems) = read(r#"{"keys": {"paste": ["shift+insert", "f6"]}}"#, linux);
        assert_eq!(keys_of(&keys, "paste", linux), ["shift+insert", "f6"]);
        assert!(errors(&problems).is_empty());
        assert_eq!(
            problems,
            [Problem::warning(
                "kennel takes f6 from every tab. htop, mc and other full-screen programs use it"
                    .into()
            )]
        );
        // Insert alone is vim's and the text fields'.
        let (_, problems) = read(r#"{"keys": {"new-tab": "insert"}}"#, linux);
        assert_eq!(errors(&problems).len(), 1);
        // With ctrl, a function key is free.
        let (_, problems) = read(r#"{"keys": {"new-tab": "ctrl+f6"}}"#, linux);
        assert!(problems.is_empty());
    }

    #[test]
    fn a_broken_or_newer_file_leaves_every_default() {
        for text in [
            r#"{"keys": {"new-tab": "ctrl+t",}}"#,
            r#"{"version": 2}"#,
            "[1]",
        ] {
            let (keys, problems) = read(text, System::Linux);
            assert_eq!(keys, default_keys(System::Linux), "{text}");
            assert_eq!(errors(&problems).len(), 1, "{text}");
        }
        let (_, problems) = read(
            "{\n  \"keys\": {\n    \"new-tab\": \"ctrl+t\",\n  }\n}",
            System::Linux,
        );
        assert!(
            problems[0]
                .text
                .starts_with("keys.json: line 4: trailing comma")
        );
    }

    #[test]
    fn unknown_fields_and_twice_named_actions_are_warned_about() {
        let linux = System::Linux;
        let (keys, problems) = read(
            r#"{"key": {}, "keys": {"new-tab": "ctrl+t", "new-tab": "ctrl+shift+y"}}"#,
            linux,
        );
        assert_eq!(keys_of(&keys, "new-tab", linux), ["ctrl+shift+y"]);
        assert!(errors(&problems).is_empty());
        assert_eq!(problems.len(), 3, "{problems:?}");
    }

    #[test]
    fn each_system_refuses_its_own_keys() {
        let refused = |system, key: &str| {
            let text = format!(r#"{{"keys": {{"new-tab": "{key}"}}}}"#);
            !errors(&read(&text, system).1).is_empty()
        };
        assert!(refused(System::Mac, "cmd+tab"));
        assert!(refused(System::Mac, "ctrl+left"));
        assert!(refused(System::Mac, "cmd+shift+4"));
        assert!(!refused(System::Mac, "cmd+shift+y"));
        assert!(refused(System::Windows, "ctrl+alt+t"));
        assert!(refused(System::Windows, "win+t"));
        assert!(refused(System::Windows, "alt+f4"));
        assert!(!refused(System::Windows, "alt+shift+y"));
        // Linux leaves super to the desktop, but only warns.
        assert!(!refused(System::Linux, "super+t"));
        assert!(!refused(System::Linux, "ctrl+alt+t"));
        let (_, problems) = read(r#"{"keys": {"new-tab": "super+t"}}"#, System::Linux);
        assert_eq!(problems.len(), 1);
        // Option alone types on a Mac.
        let (_, problems) = read(r#"{"keys": {"new-tab": "option+n"}}"#, System::Mac);
        assert!(problems[0].text.contains("types a character"));
    }

    #[test]
    fn keys_the_programs_use_are_taken_with_a_warning() {
        let (_, problems) = read(r#"{"keys": {"new-tab": "ctrl+r"}}"#, System::Linux);
        assert_eq!(
            problems,
            [Problem::warning(
                "kennel takes ctrl+r from every tab. claude and your shell search history \
                 with it"
                    .into()
            )]
        );
        // A key the action has by default says nothing: alt+u is readline's
        // too, and kennel's from the start.
        let (_, problems) = read(
            r#"{"keys": {"needs-you": ["alt+u", "alt+y"]}}"#,
            System::Linux,
        );
        assert_eq!(problems.len(), 1);
        assert!(problems[0].text.contains(" alt+y "));
    }

    // No two actions that can be live at once start with the same key, on
    // any system, and no default is one the system would refuse from the
    // file.
    #[test]
    fn the_defaults_never_collide_or_get_refused() {
        for system in SYSTEMS {
            let keys = default_keys(system);
            for (a, entry) in ENTRIES.iter().enumerate() {
                for key in &keys[a] {
                    for (b, other) in ENTRIES.iter().enumerate().skip(a + 1) {
                        assert!(
                            !(meets(entry, other) && keys[b].contains(key)),
                            "{system:?}: {} is {}'s and {}'s",
                            key.spelling(),
                            entry.id,
                            other.id
                        );
                    }
                    assert!(
                        check(key, entry.id, entry, system).is_ok(),
                        "{system:?}: {} for {}",
                        key.spelling(),
                        entry.id
                    );
                }
            }
        }
    }

    #[test]
    fn mistyped_ids_find_the_one_meant() {
        assert_eq!(nearest("nxt-tab"), Some("next-tab"));
        assert_eq!(nearest("newtab"), Some("new-tab"));
        assert_eq!(nearest("make-coffee"), None);
        assert_eq!(distance("kitten", "sitting"), 3);
    }
}
