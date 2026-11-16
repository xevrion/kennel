// A turn's receipt: what one agent turn did, in one line for the inbox and
// the timeline. "3 added, 2 changed, 1,204 deleted · ran cargo test and 2
// more · 14 min · you asked "clean up the tests"". The counts come from
// undo's copies at the turn's start and end (kennel::snapshots::turns), the
// prompt and commands from the session's transcript (kennel::facts::turn).
// ui/receipts.rs reads them when a turn's last copy is kept.

use std::time::Duration;

use kennel::facts::Turn;
use kennel::snapshots::Diff;
use kennel::text::{fit, mask_command, mask_secrets};

// Characters of the prompt and of each command a receipt shows.
const PROMPT_CHARS: usize = 48;
const COMMAND_CHARS: usize = 32;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Receipt {
    pub added: usize,
    pub changed: usize,
    pub deleted: usize,
    pub commands: Vec<String>,
    pub prompt: Option<String>,
    pub took: Duration,
}

impl Receipt {
    pub fn new(turn: &Diff, facts: Option<Turn>, took: Duration) -> Receipt {
        let facts = facts.unwrap_or_default();
        Receipt {
            added: turn.added.len(),
            changed: turn.changed.len(),
            deleted: turn.deleted.len() + turn.more_deleted,
            commands: facts.commands,
            prompt: facts.prompt,
            took,
        }
    }

    pub fn line(&self) -> String {
        let mut parts = Vec::new();
        let mut files = Vec::new();
        for (n, what) in [
            (self.added, "added"),
            (self.changed, "changed"),
            (self.deleted, "deleted"),
        ] {
            if n > 0 {
                files.push(format!("{} {what}", count(n)));
            }
        }
        parts.push(match files.is_empty() {
            true => "no files changed".to_string(),
            false => files.join(", "),
        });
        if let Some(first) = self.commands.last() {
            let first = shown(&mask_command(first), COMMAND_CHARS);
            parts.push(match self.commands.len() {
                1 => format!("ran {first}"),
                n => format!("ran {first} and {} more", n - 1),
            });
        }
        parts.push(took(self.took));
        if let Some(prompt) = &self.prompt {
            let prompt = shown(&mask_secrets(prompt), PROMPT_CHARS);
            parts.push(format!("you asked \"{prompt}\""));
        }
        parts.join(" · ")
    }
}

// On one line, cut short.
fn shown(text: &str, chars: usize) -> String {
    let one_line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    fit(&one_line, chars)
}

// "under a minute", "14 min", "2 h 5 min".
fn took(d: Duration) -> String {
    let minutes = d.as_secs() / 60;
    match minutes {
        0 => "under a minute".into(),
        1..60 => format!("{minutes} min"),
        _ if minutes.is_multiple_of(60) => format!("{} h", minutes / 60),
        _ => format!("{} h {} min", minutes / 60, minutes % 60),
    }
}

// "1,204".
fn count(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn diff(changed: usize, added: usize, deleted: usize) -> Diff {
        let names = |n: usize, p: &str| (0..n).map(|i| format!("{p}{i}")).collect();
        Diff {
            changed: names(changed, "c"),
            added: names(added, "a"),
            deleted: names(deleted, "d"),
            more_deleted: 0,
        }
    }

    #[test]
    fn a_receipt_says_files_commands_time_and_the_prompt() {
        let facts = Turn {
            prompt: Some("clean up\n the tests".into()),
            commands: vec![
                "cargo build".into(),
                "rm -rf old".into(),
                "cargo test".into(),
            ],
        };
        let mut d = diff(2, 3, 1200);
        d.more_deleted = 4;
        let r = Receipt::new(&d, Some(facts), Duration::from_secs(14 * 60 + 5));
        assert_eq!(
            r.line(),
            "3 added, 2 changed, 1,204 deleted · ran cargo test and 2 more · 14 min · \
             you asked \"clean up the tests\""
        );
    }

    #[test]
    fn a_receipt_with_nothing_read_still_says_what_the_copies_saw() {
        let r = Receipt::new(&diff(0, 0, 0), None, Duration::from_secs(20));
        assert_eq!(r.line(), "no files changed · under a minute");
        let r = Receipt::new(&diff(1, 0, 0), None, Duration::from_secs(125 * 60));
        assert_eq!(r.line(), "1 changed · 2 h 5 min");
    }

    #[test]
    fn a_long_prompt_or_command_is_cut_and_secrets_are_masked() {
        let facts = Turn {
            prompt: Some("x".repeat(200)),
            commands: vec![format!(
                "curl -H 'Authorization: Bearer {}' x",
                "s".repeat(40)
            )],
        };
        let line = Receipt::new(&diff(0, 0, 0), Some(facts), Duration::ZERO).line();
        assert!(!line.contains(&"s".repeat(40)), "{line}");
        assert!(line.chars().count() < 160, "{line}");
    }
}
