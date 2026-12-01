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
// What is wrong with it is said in a toast, that one entry is skipped, and
// the rest still apply; a file that isn't JSON at all, or is a version this
// kennel can't read, leaves every key as it was by default.
//
// The settings page writes it when you change a key there (`write`). What
// you wrote by hand stays as you wrote it, "mod+p" and all, but for the
// actions you changed; a key back on its default leaves the file, and a
// file that doesn't read is never written over.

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
// A file that is there but empty says so: a crash while it was being saved
// can leave it that way, and every key you set would be gone unsaid.
pub fn read(text: &str, system: System) -> (Vec<Vec<Key>>, Vec<Problem>) {
    let text = kennel::state::without_bom(text);
    if text.trim().is_empty() {
        let empty = Problem::warning("It is empty, so Kennel uses its own keys".to_string());
        return (default_keys(system), vec![empty]);
    }
    let file: File = match serde_json::from_str(text) {
        Ok(file) => file,
        Err(err) => {
            let message = err.to_string();
            let message = message.split(" at line ").next().unwrap_or_default();
            let text = format!(
                "Line {}: {message}. Kennel uses its own keys until the file reads.",
                err.line()
            );
            return (default_keys(system), vec![Problem::error(text)]);
        }
    };
    if let Some(version) = file.version.filter(|v| v.as_u64() != Some(1)) {
        let text = format!(
            "Version {version} is not one this Kennel reads, so it uses its own keys. \
             The version it reads is 1."
        );
        return (default_keys(system), vec![Problem::error(text)]);
    }
    let mut problems: Vec<Problem> = file
        .other
        .keys()
        .map(|name| {
            Problem::warning(format!(
                "\"{name}\" is not something Kennel reads. It reads \"version\" and \"keys\"."
            ))
        })
        .collect();
    let entries = file.keys.map(|keys| keys.0).unwrap_or_default();
    let (keys, more) = merge(system, &entries);
    problems.extend(more);
    (keys, problems)
}

// The file to write so that it reads as `after`, from the file as it is now
// (`old`) and the keys it gave (`before`). An entry whose keys didn't change
// is kept as written, as is anything kennel doesn't know; a changed one is
// written as kennel spells its keys, and one back on its defaults goes.
// Should keeping the hand-written entries not read back as `after` (an
// entry that lost a key to one written before it, which now gave it up),
// every entry is written out instead.
pub fn write(
    old: &str,
    before: &[Vec<Key>],
    after: &[Vec<Key>],
    system: System,
) -> Result<String, String> {
    let old = kennel::state::without_bom(old);
    let file: Option<File> = if old.trim().is_empty() {
        None
    } else {
        let file = serde_json::from_str::<File>(old).map_err(|err| {
            format!(
                "{FILE} has a mistake on line {}, so Kennel leaves it as it is. Fix it, or move it \
                 away, and try again.",
                err.line()
            )
        })?;
        Some(file)
    };
    if let Some(version) = file
        .as_ref()
        .and_then(|f| f.version.as_ref())
        .filter(|v| v.as_u64() != Some(1))
    {
        return Err(format!(
            "{FILE} is version {version}, which this Kennel doesn't write, so it leaves it as it is"
        ));
    }
    let (written, other) = match file {
        Some(file) => (
            once_each(file.keys.map(|k| k.0).unwrap_or_default(), system),
            file.other,
        ),
        None => (Vec::new(), serde_json::Map::new()),
    };
    let defaults = default_keys(system);
    for keep in [true, false] {
        let entries = compose(&written, before, after, &defaults, system, keep);
        let text = render(&entries, &other);
        if read(&text, system).0 == after {
            return Ok(text);
        }
    }
    Err(format!(
        "Kennel couldn't write {FILE} so that it reads back as these keys"
    ))
}

// The file's entries with each id once, where it first is and as it last
// says, the one that counts. A copy that doesn't read counts for nothing
// (merge skips it), so it gives way to an earlier one that does.
fn once_each(entries: Vec<(String, Value)>, system: System) -> Vec<(String, Value)> {
    let reads = |id: &str, value: &Value| {
        crate::keys::index(id)
            .is_none_or(|i| keys_of(id, value, system, &ENTRIES[i], &mut Vec::new()).is_some())
    };
    let mut once: Vec<(String, Value)> = Vec::new();
    for (id, value) in entries {
        match once.iter_mut().find(|(seen, _)| *seen == id) {
            Some(slot) if reads(&id, &value) || !reads(&slot.0, &slot.1) => slot.1 = value,
            Some(_) => {}
            None => once.push((id, value)),
        }
    }
    once
}

// The "keys" entries to write: with `keep`, the unchanged ones as written.
// One that doesn't read, a typo or a key only a newer kennel knows, stays
// as written either way unless you changed its action, so the line you
// meant to fix is still there to fix.
fn compose(
    written: &[(String, Value)],
    before: &[Vec<Key>],
    after: &[Vec<Key>],
    defaults: &[Vec<Key>],
    system: System,
    keep: bool,
) -> Vec<(String, Value)> {
    let unread = |i: usize, id: &str, value: &Value| {
        keys_of(id, value, system, &ENTRIES[i], &mut Vec::new()).is_none()
    };
    let mut out = Vec::new();
    for (id, value) in written {
        match crate::keys::index(id) {
            None => out.push((id.clone(), value.clone())),
            Some(i) if keep && after[i] == before[i] => out.push((id.clone(), value.clone())),
            Some(i) if after[i] == before[i] && unread(i, id, value) => {
                out.push((id.clone(), value.clone()))
            }
            Some(i) if after[i] == defaults[i] => {}
            Some(i) => out.push((id.clone(), spelled(&after[i]))),
        }
    }
    for (i, entry) in ENTRIES.iter().enumerate() {
        let named = written.iter().any(|(id, _)| id == entry.id);
        let changed = !keep || after[i] != before[i];
        if !named && changed && after[i] != defaults[i] {
            out.push((entry.id.to_string(), spelled(&after[i])));
        }
    }
    out
}

// Keys as the file writes them: null for none, one as a string, more as a
// list.
fn spelled(keys: &[Key]) -> Value {
    match keys {
        [] => Value::Null,
        [key] => Value::String(key.spelling()),
        keys => Value::Array(keys.iter().map(|k| Value::String(k.spelling())).collect()),
    }
}

// The file, one entry to a line as the guide shows it.
fn render(entries: &[(String, Value)], other: &serde_json::Map<String, Value>) -> String {
    let mut text = String::from("{\n  \"version\": 1,\n  \"keys\": {");
    for (n, (id, value)) in entries.iter().enumerate() {
        text.push_str(if n == 0 { "\n" } else { ",\n" });
        text.push_str(&format!(
            "    {}: {}",
            Value::String(id.clone()),
            one_line(value)
        ));
    }
    text.push_str(if entries.is_empty() { "}" } else { "\n  }" });
    for (name, value) in other {
        text.push_str(&format!(
            ",\n  {}: {}",
            Value::String(name.clone()),
            one_line(value)
        ));
    }
    text.push_str("\n}\n");
    text
}

// A value on one line, a list's items a space apart: ["alt+j", "ctrl+pgdn"].
fn one_line(value: &Value) -> String {
    match value {
        Value::Array(items) => {
            let items: Vec<String> = items.iter().map(one_line).collect();
            format!("[{}]", items.join(", "))
        }
        value => value.to_string(),
    }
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
                .map(|n| format!(". Did you mean {n}?"))
                .unwrap_or_default();
            problems.push(Problem::error(format!(
                "\"{id}\" is not one of Kennel's actions{near}"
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
pub fn check(key: &Key, id: &str, entry: &Entry, system: System) -> Result<Option<String>, String> {
    let label = key.label(system);
    let spelling = key.spelling();
    let in_terminal = entry.in_terminal();
    let modified = key.ctrl || key.alt || key.cmd;
    // Shift+insert pastes in terminals, as kennel's own paste does; insert
    // alone is vim's, mc's and the text fields'.
    let insert = key.name == "insert" && (key.shift || key.ctrl);
    if entry.takes_typing() && !modified && !key.is_function_key() && !insert {
        let held = match system {
            System::Mac => "Command, Control or Option",
            System::Linux | System::Windows => "Ctrl or Alt",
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
            "{label} may never reach Kennel. Your desktop keeps most Super keys for itself."
        )));
    }
    if system == System::Mac && key.alt && !key.cmd && !key.ctrl && key.name.chars().count() == 1 {
        return Ok(Some(format!(
            "Kennel takes {label} for itself. It types a character on many keyboard layouts."
        )));
    }
    // Graphics overlays and assistants take alt keys for the whole system
    // (see WINDOWS in keys.rs), and alt+shift switches keyboard layouts.
    if system == System::Windows && key.alt {
        return Ok(Some(format!(
            "{label} may never reach Kennel. Overlays and assistants on Windows often take Alt keys."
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
        return Ok(Some(format!("Kennel takes {label} from every tab. {who}.")));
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
            } else if ["cmd+h", "alt+cmd+h"].contains(&spelling) {
                // Bound for the whole app (platform/macos/window.rs), which
                // a key of kennel's own would quietly win over.
                Some("hides Kennel or the other apps on the Mac")
            } else if spelling == "cmd+m" {
                Some("minimizes the window on the Mac")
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
            "c" => Some("It stops the program in the tab"),
            "d" => Some("It ends input, which closes a shell"),
            "z" => Some("It suspends the program in the tab"),
            "r" => Some("Claude and your shell search history with it"),
            "v" => Some("Claude pastes images with it"),
            _ if letter => Some("Claude, Codex and your shell use it"),
            _ => None,
        };
    }
    if only_alt {
        return match key.name.as_str() {
            "b" | "f" | "d" | "backspace" => Some("Claude and your shell move by words with it"),
            "o" | "p" | "r" | "t" | "m" | "enter" | "up" | "down" => {
                Some("Claude or Codex uses it")
            }
            "." | "y" | "c" | "l" | "u" => Some("Your shell's line editor uses it"),
            _ => None,
        };
    }
    None
}

// Whether two entries' keys can be live at once, so one key can't be both
// of theirs: the window's own keys reach everywhere, the others only where
// their surface is.
pub fn meets(a: &Entry, b: &Entry) -> bool {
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
    fn an_empty_file_leaves_the_defaults_and_says_so() {
        for system in SYSTEMS {
            for empty in ["", " \n"] {
                let (keys, problems) = read(empty, system);
                assert_eq!(keys, default_keys(system));
                assert_eq!(problems.len(), 1);
                assert!(!problems[0].error);
                assert_eq!(
                    problems[0].text,
                    "keys.json: It is empty, so Kennel uses its own keys"
                );
            }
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
        assert_eq!(keys_of(&keys, "next-tab", linux), ["Alt+J", "Ctrl+PgDn"]);
        assert!(keys_of(&keys, "sleep-tab", linux).is_empty());
        assert!(keys_of(&keys, "close-tab", linux).is_empty());
        // ctrl+p moves up in claude's own lists, which it says.
        assert_eq!(keys_of(&keys, "quick-switch", linux), ["Ctrl+P"]);
        assert!(errors(&problems).is_empty());
        assert_eq!(problems.len(), 1);
        assert!(problems[0].text.contains("Ctrl+P"));
        // The rest keep theirs.
        assert_eq!(keys_of(&keys, "new-tab", linux), ["Alt+N"]);
    }

    #[test]
    fn a_key_moved_to_another_action_leaves_the_first() {
        let linux = System::Linux;
        let (keys, problems) = read(r#"{"keys": {"new-tab": "ctrl+shift+t"}}"#, linux);
        assert_eq!(keys_of(&keys, "new-tab", linux), ["Ctrl+Shift+T"]);
        assert!(keys_of(&keys, "reopen-tab", linux).is_empty());
        assert_eq!(
            problems,
            [Problem::warning(
                "Ctrl+Shift+T was reopen-tab's and is new-tab's now".into()
            )]
        );
        // A default that loses one key keeps its others.
        let (keys, _) = read(r#"{"keys": {"new-tab": "ctrl+shift+w"}}"#, linux);
        assert_eq!(keys_of(&keys, "close-tab", linux), ["Alt+W"]);
    }

    #[test]
    fn two_entries_asking_for_one_key_leave_it_with_the_first() {
        let linux = System::Linux;
        let (keys, problems) = read(
            r#"{"keys": {"new-tab": "ctrl+t", "reopen-tab": ["ctrl+t", "ctrl+shift+t"]}}"#,
            linux,
        );
        assert_eq!(keys_of(&keys, "new-tab", linux), ["Ctrl+T"]);
        assert_eq!(keys_of(&keys, "reopen-tab", linux), ["Ctrl+Shift+T"]);
        assert_eq!(
            errors(&problems),
            ["keys.json: Ctrl+T is already new-tab's, so reopen-tab goes without it"]
        );
    }

    #[test]
    fn keys_in_different_surfaces_do_not_collide() {
        // alt+b in the new tab dialog and alt+b on a card never meet.
        let linux = System::Linux;
        let (keys, problems) = read(r#"{"keys": {"retry-tab": "alt+b"}}"#, linux);
        assert_eq!(keys_of(&keys, "retry-tab", linux), ["Alt+B"]);
        assert_eq!(keys_of(&keys, "toggle-worktree", linux), ["Alt+B"]);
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
                "keys.json: \"nxt-tab\" is not one of Kennel's actions. Did you mean next-tab?",
                "keys.json: new-tab: banana in \"ctrl+banana\" is not a key Kennel knows",
                "keys.json: Y has no Ctrl or Alt, so it would take typing away from the tab \
                 or the dialog's fields, so sleep-tab keeps its keys",
                "keys.json: rename-tab takes a key, a list of keys, or null for none",
            ]
        );
        assert_eq!(keys_of(&keys, "new-tab", linux), ["Alt+N"]);
        assert_eq!(keys_of(&keys, "sleep-tab", linux), ["Alt+Z"]);
        assert_eq!(keys_of(&keys, "rename-tab", linux), ["Alt+E"]);
        // The good entry still applies.
        assert_eq!(keys_of(&keys, "show-usage", linux), ["Alt+Shift+L"]);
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
        assert_eq!(keys_of(&keys, "wake-tab", System::Linux), ["Enter", "W"]);
        assert!(problems.is_empty());
    }

    #[test]
    fn keys_json_can_give_ctrl_v_back_to_the_program_on_windows() {
        let windows = System::Windows;
        let (keys, _) = read(r#"{"keys": {}}"#, windows);
        assert!(keys_of(&keys, "paste", windows).contains(&"Ctrl+V".to_string()));
        let (keys, problems) = read(r#"{"keys": {"paste": ["ctrl+shift+v"]}}"#, windows);
        assert_eq!(keys_of(&keys, "paste", windows), ["Ctrl+Shift+V"]);
        assert!(errors(&problems).is_empty());
    }

    #[test]
    fn insert_needs_shift_and_function_keys_come_with_a_warning() {
        let linux = System::Linux;
        let (keys, problems) = read(r#"{"keys": {"paste": ["shift+insert", "f6"]}}"#, linux);
        assert_eq!(keys_of(&keys, "paste", linux), ["Shift+Insert", "F6"]);
        assert!(errors(&problems).is_empty());
        assert_eq!(
            problems,
            [Problem::warning(
                "Kennel takes F6 from every tab. htop, mc and other full-screen programs use it."
                    .into()
            )]
        );
        // Insert alone is vim's and the text fields'.
        let (_, problems) = read(r#"{"keys": {"new-tab": "insert"}}"#, linux);
        assert_eq!(errors(&problems).len(), 1);
        // With ctrl, a function key is free.
        let (_, problems) = read(r#"{"keys": {"new-tab": "ctrl+f7"}}"#, linux);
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
                .starts_with("keys.json: Line 4: trailing comma")
        );
    }

    #[test]
    fn unknown_fields_and_twice_named_actions_are_warned_about() {
        let linux = System::Linux;
        let (keys, problems) = read(
            r#"{"key": {}, "keys": {"new-tab": "ctrl+t", "new-tab": "ctrl+shift+y"}}"#,
            linux,
        );
        assert_eq!(keys_of(&keys, "new-tab", linux), ["Ctrl+Shift+Y"]);
        assert!(errors(&problems).is_empty());
        assert_eq!(problems.len(), 3, "{problems:?}");
    }

    // Hide and minimize stay the Mac's: keys.json can't take them away.
    #[test]
    fn on_a_mac_hide_and_minimize_keep_their_keys() {
        let mac = System::Mac;
        let (keys, problems) = read(r#"{"keys": {"toggle-sidebar": ["cmd+m"]}}"#, mac);
        assert_eq!(errors(&problems).len(), 1, "{problems:?}");
        assert!(problems[0].text.contains("minimizes the window"));
        assert_eq!(keys_of(&keys, "toggle-sidebar", mac), ["⌘B"]);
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
        assert!(refused(System::Mac, "cmd+h"));
        assert!(refused(System::Mac, "option+cmd+h"));
        assert!(refused(System::Mac, "cmd+m"));
        assert!(!refused(System::Linux, "super+m"));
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
                "Kennel takes Ctrl+R from every tab. Claude and your shell search history \
                 with it."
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
        assert!(problems[0].text.contains(" Alt+Y "));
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

    fn key(text: &str) -> Key {
        Key::parse(text, System::Linux).unwrap()
    }

    // Gives `id` these keys alone, as the settings page would.
    fn with(keys: &[Vec<Key>], id: &str, texts: &[&str]) -> Vec<Vec<Key>> {
        let mut after = keys.to_vec();
        after[index(id).unwrap()] = texts.iter().map(|t| key(t)).collect();
        after
    }

    #[test]
    fn a_first_change_writes_a_file_that_reads_back() {
        let linux = System::Linux;
        let before = default_keys(linux);
        let after = with(&before, "new-tab", &["ctrl+t"]);
        let text = write("", &before, &after, linux).unwrap();
        assert_eq!(
            text,
            "{\n  \"version\": 1,\n  \"keys\": {\n    \"new-tab\": \"ctrl+t\"\n  }\n}\n"
        );
        assert_eq!(read(&text, linux).0, after);
        // Several keys make a list, none a null.
        let more = with(&after, "next-tab", &["alt+j", "ctrl+pagedown"]);
        let more = with(&more, "sleep-tab", &[]);
        let text = write(&text, &after, &more, linux).unwrap();
        assert!(
            text.contains("\"next-tab\": [\"alt+j\", \"ctrl+pagedown\"]"),
            "{text}"
        );
        assert!(text.contains("\"sleep-tab\": null"), "{text}");
        assert_eq!(read(&text, linux).0, more);
    }

    #[test]
    fn hand_edits_stay_as_written() {
        let linux = System::Linux;
        let old = r#"{
            "keys": {"quick-switch": "Mod+P", "nxt-tab": "alt+j", "new-tab": "ctrl+t"},
            "note": "mine"
        }"#;
        let (before, _) = read(old, linux);
        let after = with(&before, "rename-tab", &["ctrl+shift+e"]);
        let text = write(old, &before, &after, linux).unwrap();
        // Unchanged and unknown entries keep their spelling and place, and
        // what kennel doesn't read stays.
        assert!(text.contains("\"quick-switch\": \"Mod+P\""), "{text}");
        assert!(text.contains("\"nxt-tab\": \"alt+j\""), "{text}");
        assert!(text.contains("\"note\": \"mine\""), "{text}");
        assert!(text.find("quick-switch") < text.find("rename-tab"));
        assert_eq!(read(&text, linux).0, after);
        // Back on its default, an entry leaves the file.
        let reset = with(&after, "new-tab", &["alt+n"]);
        let text = write(&text, &after, &reset, linux).unwrap();
        assert!(!text.contains("new-tab"), "{text}");
        assert_eq!(read(&text, linux).0, reset);
    }

    // new-tab took ctrl+shift+t from reopen-tab without naming it; giving
    // new-tab another key hands it back with no entry for reopen-tab.
    #[test]
    fn keys_taken_without_an_entry_come_back() {
        let linux = System::Linux;
        let old = r#"{"keys": {"new-tab": "ctrl+shift+t"}}"#;
        let (before, _) = read(old, linux);
        let after = with(&before, "new-tab", &["ctrl+t"]);
        let after = with(&after, "reopen-tab", &["ctrl+shift+t"]);
        let text = write(old, &before, &after, linux).unwrap();
        assert!(!text.contains("reopen-tab"), "{text}");
        assert_eq!(read(&text, linux).0, after);
    }

    // An entry that went without a key an earlier one kept would claim it
    // once that one let go, so kennel writes every entry out instead.
    #[test]
    fn a_file_that_would_read_otherwise_is_written_out_whole() {
        let linux = System::Linux;
        let old = r#"{"keys": {"new-tab": "ctrl+t", "reopen-tab": ["ctrl+t", "ctrl+shift+t"]}}"#;
        let (before, _) = read(old, linux);
        let after = with(&before, "new-tab", &["ctrl+shift+y"]);
        let text = write(old, &before, &after, linux).unwrap();
        assert_eq!(read(&text, linux).0, after, "{text}");
        // reopen-tab is on its default again, so it leaves the file.
        assert!(!text.contains("reopen-tab"), "{text}");
    }

    #[test]
    fn an_entry_that_does_not_read_survives_the_file_written_out_whole() {
        let linux = System::Linux;
        let old = r#"{"keys": {"new-tab": "ctrl+t", "reopen-tab": ["ctrl+t", "ctrl+shift+t"],
            "sleep-tab": "ctrl+shfit+z"}}"#;
        let (before, _) = read(old, linux);
        let after = with(&before, "new-tab", &["ctrl+shift+y"]);
        let text = write(old, &before, &after, linux).unwrap();
        assert!(!text.contains("reopen-tab"), "{text}");
        assert!(text.contains("\"sleep-tab\": \"ctrl+shfit+z\""), "{text}");
        assert_eq!(read(&text, linux).0, after, "{text}");
        // Changed in settings, it is written as kennel spells the new key.
        let fixed = with(&after, "sleep-tab", &["ctrl+shift+z"]);
        let text = write(&text, &after, &fixed, linux).unwrap();
        assert!(text.contains("\"sleep-tab\": \"ctrl+shift+z\""), "{text}");
        assert_eq!(read(&text, linux).0, fixed, "{text}");
    }

    #[test]
    fn an_action_there_twice_whose_last_copy_does_not_read_keeps_the_one_that_does() {
        let linux = System::Linux;
        let old = r#"{"keys": {"new-tab": "ctrl+shift+y", "new-tab": "ctrl+typo"}}"#;
        let (before, _) = read(old, linux);
        assert_eq!(keys_of(&before, "new-tab", linux), ["Ctrl+Shift+Y"]);
        let after = with(&before, "sleep-tab", &["ctrl+shift+u"]);
        let text = write(old, &before, &after, linux).unwrap();
        assert!(text.contains("\"new-tab\": \"ctrl+shift+y\""), "{text}");
        assert_eq!(read(&text, linux).0, after, "{text}");
    }

    #[test]
    fn a_byte_order_mark_from_a_windows_editor_costs_nothing() {
        let linux = System::Linux;
        let old = "\u{feff}{\"keys\": {\"new-tab\": \"ctrl+shift+y\"}}";
        let (before, problems) = read(old, linux);
        assert_eq!(problems, Vec::new());
        assert_eq!(
            before,
            with(&default_keys(linux), "new-tab", &["ctrl+shift+y"])
        );
        let after = with(&before, "sleep-tab", &["ctrl+shift+u"]);
        let text = write(old, &before, &after, linux).unwrap();
        assert!(!text.starts_with('\u{feff}'), "{text}");
        assert!(text.contains("\"new-tab\": \"ctrl+shift+y\""), "{text}");
        assert_eq!(read(&text, linux).0, after, "{text}");
    }

    #[test]
    fn a_file_that_does_not_read_is_never_written_over() {
        let linux = System::Linux;
        let before = default_keys(linux);
        let after = with(&before, "new-tab", &["ctrl+t"]);
        for old in [r#"{"keys": {"new-tab": "ctrl+t",}}"#, r#"{"version": 2}"#] {
            assert!(write(old, &before, &after, linux).is_err(), "{old}");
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
