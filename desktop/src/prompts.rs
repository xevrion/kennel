// Saved prompts: the lines you send agents again and again ("run the tests
// and fix what fails", "/compact"), kept in desktop.json and managed in the
// settings. The tab's menu and a key (ui/prompts.rs) type one into the tab
// as a paste would go (bracketed when the program asked for it), and press
// enter after it only when the prompt says to.

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedPrompt {
    pub text: String,
    // Whether enter goes after it, so it is sent; otherwise it waits in
    // the prompt for you to read, change or send.
    #[serde(default)]
    pub send: bool,
}

impl SavedPrompt {
    pub fn new(text: &str, send: bool) -> SavedPrompt {
        SavedPrompt {
            text: clean(text),
            send,
        }
    }
}

// What a kennel with no saved prompts in desktop.json starts with.
pub fn defaults() -> Vec<SavedPrompt> {
    vec![
        SavedPrompt::new("run the tests and fix what fails", false),
        SavedPrompt::new("/compact", false),
    ]
}

// The most the list holds, and as many as the digits pick in the list the
// key opens.
pub const MOST: usize = 50;
pub const NUMBERED: usize = 9;
// The longest a prompt may be, in characters: room for a paragraph, not a
// file.
pub const LONGEST: usize = 2_000;

// The text as it is saved: trimmed, without control characters (but new
// lines and tabs, which a paste carries), and cut at LONGEST.
pub fn clean(text: &str) -> String {
    text.trim()
        .chars()
        .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
        .take(LONGEST)
        .collect::<String>()
        .trim_end()
        .to_string()
}

// Why `text` can't be saved at `at` (None for a new one) among `list`.
pub fn problem(list: &[SavedPrompt], text: &str, at: Option<usize>) -> Option<&'static str> {
    let text = clean(text);
    if text.is_empty() {
        return Some("Type the prompt to save");
    }
    let taken = list
        .iter()
        .enumerate()
        .any(|(i, p)| Some(i) != at && p.text == text);
    if taken {
        return Some("That prompt is saved already");
    }
    if at.is_none() && list.len() >= MOST {
        return Some("The list is full. Delete one first");
    }
    None
}

// Saves `text` as a new prompt at the end, or in place of the one at `at`.
// Returns where it went, or why it didn't.
pub fn put(
    list: &mut Vec<SavedPrompt>,
    text: &str,
    send: bool,
    at: Option<usize>,
) -> Result<usize, &'static str> {
    if let Some(problem) = problem(list, text, at) {
        return Err(problem);
    }
    let prompt = SavedPrompt::new(text, send);
    match at {
        Some(i) if i < list.len() => {
            list[i] = prompt;
            Ok(i)
        }
        _ => {
            list.push(prompt);
            Ok(list.len() - 1)
        }
    }
}

// The prompt on one line, for a menu or a row: new lines and runs of
// spaces become one space.
// Also without what wouldn't draw (escape sequences, bidi and hidden
// marks), as a session's title is shown.
pub fn one_line(text: &str) -> String {
    let shown = kennel::text::shown_title(text);
    shown.split_whitespace().collect::<Vec<_>>().join(" ")
}

// desktop.json's list, read leniently: an entry that is not a prompt, or
// whose text is blank or a repeat, is left out rather than costing the
// rest. A bare string is a prompt typed in by hand, sent without enter.
// The setting as written is put back on save while the list is unchanged
// (prefs::parse keeps what it read as something else).
pub fn lenient<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<SavedPrompt>, D::Error> {
    let value = Value::deserialize(deserializer)?;
    let Value::Array(items) = value else {
        return Ok(defaults());
    };
    let mut list: Vec<SavedPrompt> = Vec::new();
    for item in items {
        let prompt = match item {
            Value::String(text) => SavedPrompt::new(&text, false),
            item => match serde_json::from_value::<SavedPrompt>(item) {
                Ok(p) => SavedPrompt::new(&p.text, p.send),
                Err(_) => continue,
            },
        };
        if prompt.text.is_empty() || list.iter().any(|p| p.text == prompt.text) {
            continue;
        }
        if list.len() < MOST {
            list.push(prompt);
        }
    }
    Ok(list)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(json: &str) -> Vec<SavedPrompt> {
        let mut de = serde_json::Deserializer::from_str(json);
        lenient(&mut de).unwrap()
    }

    #[test]
    fn the_list_reads_leniently_and_keeps_order() {
        let list = read(
            r#"[{"text": "/compact"}, "  run the tests ", 7, {"send": true},
                {"text": "commit", "send": true, "later": 1}, {"text": "/compact"}, {"text": "  "}]"#,
        );
        assert_eq!(
            list,
            vec![
                SavedPrompt::new("/compact", false),
                SavedPrompt::new("run the tests", false),
                SavedPrompt::new("commit", true),
            ]
        );
        // Not a list at all: the defaults.
        assert_eq!(read(r#""oops""#), defaults());
        assert_eq!(read("[]"), vec![]);
    }

    #[test]
    fn clean_keeps_new_lines_and_drops_other_control_characters() {
        assert_eq!(
            clean("  fix it\x1b[2J\r\n then test\t \n"),
            "fix it[2J\n then test"
        );
        assert_eq!(clean(&"x".repeat(LONGEST + 10)).chars().count(), LONGEST);
        assert_eq!(one_line("fix it\n\n  then   test"), "fix it then test");
        assert_eq!(one_line("fix\u{202E} it\x1b[1m now"), "fix it now");
    }

    #[test]
    fn put_adds_replaces_and_refuses_blanks_and_repeats() {
        let mut list = defaults();
        assert_eq!(
            put(&mut list, "  ", false, None),
            Err("Type the prompt to save")
        );
        assert_eq!(
            put(&mut list, "/compact ", false, None),
            Err("That prompt is saved already")
        );
        assert_eq!(put(&mut list, "commit it", true, None), Ok(2));
        assert_eq!(list[2], SavedPrompt::new("commit it", true));
        // Editing a prompt may keep its own text, with enter changed.
        assert_eq!(put(&mut list, "/compact", true, Some(1)), Ok(1));
        assert!(list[1].send);
        // But not take another's.
        assert_eq!(
            put(&mut list, "commit it", true, Some(1)),
            Err("That prompt is saved already")
        );
        list.clear();
        for i in 0..MOST {
            put(&mut list, &format!("p{i}"), false, None).unwrap();
        }
        assert_eq!(
            put(&mut list, "one more", false, None),
            Err("The list is full. Delete one first")
        );
        // A full list still takes an edit.
        assert_eq!(put(&mut list, "p0 again", false, Some(0)), Ok(0));
    }
}
