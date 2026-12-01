//! A turn's receipt as Markdown, to paste into a pull request: the prompt,
//! the files the answer added, edited and deleted, the commands it ran, how
//! long it took and its tab's share of the current usage window. Only what kennel
//! read is written; anything it doesn't know says "unknown" in its place, so
//! a receipt never reads as if nothing happened where kennel couldn't see.
//!
//! Callers gather the facts (`kennel-desktop log --markdown`, and the inbox
//! and the timeline in the desktop app) and this writes them. The prompt is
//! masked the way `log` masks it, and the commands the way `log` masks
//! theirs, here, so no caller can forget to.

use crate::text::{mask_command, mask_secrets, visible};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Receipt {
    // The receipt's heading, like "Claude 5f2a1c3d, 2026-11-16 14:02".
    pub title: String,
    // The agent as people read it: "Claude", "Codex", "OpenCode".
    pub agent: Option<String>,
    pub session: Option<String>,
    // The tab it ran in, when it came from one.
    pub tab: Option<String>,
    // The folder it ran in, as it is shown (`~/api`).
    pub folder: Option<String>,
    // When you asked, as shown on the local clock.
    pub asked: Option<String>,
    // As typed, unmasked; None when kennel doesn't know which prompt it was.
    pub prompt: Option<String>,
    // Milliseconds from the prompt to its last change or command.
    pub took: Option<i64>,
    pub window: Option<Window>,
    // None when kennel can't know them, which is not the same as none.
    pub files: Option<Vec<File>>,
    pub commands: Option<Vec<Ran>>,
    // Anything the reader should know about what is missing.
    pub notes: Vec<String>,
}

// The tab's share of its account's current 5-hour window, estimated from
// token counts (kennel::share): the session's share of the live window
// only, so a caller gives it only for a turn asked inside that window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Window {
    pub percent: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct File {
    pub path: String,
    pub did: Did,
    // Lines, when kennel read the edits themselves; a folder copy's diff
    // knows only which files changed.
    pub lines: Option<Lines>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Did {
    Added,
    Edited,
    Deleted,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lines {
    pub inserted: usize,
    pub removed: usize,
    pub edits: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Ran {
    pub command: String,
    // Run by an agent the session started.
    pub agent: bool,
    // Typed into a command that was still running.
    pub typed: bool,
}

const UNKNOWN: &str = "unknown";

impl Receipt {
    // The receipt under a `###` heading, so several sit under one `##`.
    pub fn markdown(&self) -> String {
        let mut out = format!("### {}\n\n", inline(&self.title));
        let mut facts = Vec::new();
        let or_unknown = |v: &Option<String>| v.as_deref().map_or(UNKNOWN.into(), inline);
        facts.push(format!("Agent: {}", or_unknown(&self.agent)));
        facts.push(format!(
            "Session: {}",
            self.session.as_deref().map_or(UNKNOWN.into(), code)
        ));
        if let Some(tab) = &self.tab {
            facts.push(format!("Tab: {}", inline(tab)));
        }
        if let Some(folder) = &self.folder {
            facts.push(format!("Folder: {}", code(folder)));
        }
        facts.push(format!("Asked: {}", or_unknown(&self.asked)));
        facts.push(format!(
            "Took: {}",
            self.took.map_or(UNKNOWN.into(), |ms| format!(
                "{}, from the prompt to its last change or command",
                took(ms)
            ))
        ));
        facts.push(format!(
            "Usage window: {}",
            self.window.map_or(UNKNOWN.into(), |w| format!(
                "about {}%, this tab's share of the current 5-hour window, estimated from token counts",
                percent(w.percent)
            ))
        ));
        for fact in facts {
            out.push_str(&format!("- {fact}\n"));
        }
        out.push_str("\n**Prompt**\n\n");
        match self.prompt.as_deref().map(mask_secrets) {
            Some(p) if !p.is_empty() => out.push_str(&format!("> {}\n", inline(&p))),
            Some(_) => out.push_str("(empty)\n"),
            None => out.push_str(&format!("{UNKNOWN}\n")),
        }
        match &self.files {
            None => out.push_str(&format!("\n**Files:** {UNKNOWN}\n")),
            Some(files) if files.is_empty() => out.push_str("\n**Files:** none changed\n"),
            Some(files) => {
                out.push_str(&format!("\n**Files:** {}\n\n", tally(files)));
                for f in files {
                    out.push_str(&format!("- {} {}\n", code(&f.path), change(f)));
                }
            }
        }
        match &self.commands {
            None => out.push_str(&format!("\n**Commands:** {UNKNOWN}\n")),
            Some(ran) if ran.is_empty() => out.push_str("\n**Commands:** none run\n"),
            Some(ran) => {
                out.push_str(&format!("\n**Commands:** {}\n\n", ran.len()));
                let lines: Vec<String> = ran.iter().map(command).collect();
                out.push_str(&fenced(&lines.join("\n")));
            }
        }
        if !self.notes.is_empty() {
            out.push('\n');
            for note in &self.notes {
                out.push_str(&format!("_{}_\n", inline(note)));
            }
        }
        out
    }
}

// Several receipts under one heading, newest first as given, with what is
// missing from all of them said once at the top.
pub fn markdown(heading: &str, notes: &[String], receipts: &[Receipt]) -> String {
    let mut out = format!("## {}\n", inline(heading));
    for note in notes {
        out.push_str(&format!("\n_{}_\n", inline(note)));
    }
    if receipts.is_empty() {
        out.push_str("\nNo session kennel can see changed files or ran commands here.\n");
    }
    for r in receipts {
        out.push('\n');
        out.push_str(&r.markdown());
    }
    out
}

// "3 files: 1 added, 1 edited, 1 deleted".
fn tally(files: &[File]) -> String {
    let n = |did| files.iter().filter(|f| f.did == did).count();
    let parts: Vec<String> = [
        (n(Did::Added), "added"),
        (n(Did::Edited), "edited"),
        (n(Did::Deleted), "deleted"),
    ]
    .into_iter()
    .filter(|(n, _)| *n > 0)
    .map(|(n, what)| format!("{n} {what}"))
    .collect();
    let total = match files.len() {
        1 => "1 file".to_string(),
        n => format!("{n} files"),
    };
    format!("{total}: {}", parts.join(", "))
}

fn change(f: &File) -> String {
    let did = match f.did {
        Did::Added => "added",
        Did::Edited => "edited",
        Did::Deleted => "deleted",
    };
    let Some(lines) = f.lines else {
        return did.into();
    };
    let edits = match lines.edits {
        0 | 1 => String::new(),
        n => format!(", {n} edits"),
    };
    match f.did {
        Did::Deleted => format!("{did}{edits}"),
        Did::Added => match lines.inserted {
            1 => format!("{did}, 1 line{edits}"),
            n => format!("{did}, {n} lines{edits}"),
        },
        Did::Edited => format!("{did}, +{} -{}{edits}", lines.inserted, lines.removed),
    }
}

fn command(r: &Ran) -> String {
    let before = match (r.agent, r.typed) {
        (false, false) => "$ ",
        (true, false) => "agent $ ",
        (false, true) => "typed: ",
        (true, true) => "agent typed: ",
    };
    // The lines after a command's first (a heredoc's) line up under it.
    let pad = " ".repeat(before.len());
    let text = visible(&mask_command(&r.command)).into_owned();
    let mut out = String::new();
    for (i, line) in text.split('\n').enumerate() {
        match (i, line.is_empty()) {
            (0, _) => out.push_str(&format!("{before}{line}")),
            (_, true) => out.push('\n'),
            (_, false) => out.push_str(&format!("\n{pad}{line}")),
        }
    }
    out
}

// "40 s", "4 min 10 s", "1 h 5 min".
pub fn took(ms: i64) -> String {
    let secs = ms.max(0) / 1000;
    let (h, m, s) = (secs / 3600, secs % 3600 / 60, secs % 60);
    match (h, m, s) {
        (0, 0, 0) => "under a second".into(),
        (0, 0, s) => format!("{s} s"),
        (0, m, 0) => format!("{m} min"),
        (0, m, s) => format!("{m} min {s} s"),
        (h, 0, _) => format!("{h} h"),
        (h, m, _) => format!("{h} h {m} min"),
    }
}

// Whole percents, and "under 1" rather than a 0 that reads as nothing.
fn percent(p: f64) -> String {
    match p {
        p if p < 1.0 => "under 1".into(),
        p => format!("{}", p.round() as i64),
    }
}

// Text that reads as itself in Markdown: on one line, its control
// characters shown, the characters that would start a link, a list,
// emphasis, code or HTML escaped, and an `@` that would mention someone
// on a code host broken with an empty comment, which renders as nothing.
fn inline(text: &str) -> String {
    let one_line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let shown = visible(&one_line).into_owned();
    let mut out = String::with_capacity(shown.len());
    let mut after: Option<char> = None;
    for (i, c) in shown.chars().enumerate() {
        let prev = after.replace(c);
        // `a@b.c` is an address, not a mention.
        if c == '@' && !prev.is_some_and(char::is_alphanumeric) {
            out.push_str("@<!-- -->");
            continue;
        }
        let special = matches!(
            c,
            '\\' | '`' | '*' | '_' | '[' | ']' | '<' | '>' | '#' | '|' | '~' | '!'
        );
        // A line starting with these is a list or a heading.
        let leading = i == 0 && matches!(c, '-' | '+' | '=');
        if special || leading {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

// A path or an id as inline code, with a fence longer than any run of
// backticks in it.
fn code(text: &str) -> String {
    let text = visible(&text.replace(['\n', '\r'], " ")).into_owned();
    let fence = "`".repeat(longest_run(&text) + 1);
    let pad = if text.starts_with('`') || text.ends_with('`') {
        " "
    } else {
        ""
    };
    format!("{fence}{pad}{text}{pad}{fence}")
}

// A code block whose fence no line in it can close.
fn fenced(text: &str) -> String {
    let fence = "`".repeat((longest_run(text) + 1).max(3));
    format!("{fence}console\n{text}\n{fence}\n")
}

fn longest_run(text: &str) -> usize {
    text.split(|c| c != '`').map(str::len).max().unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn full() -> Receipt {
        Receipt {
            title: "Claude 5f2a, 2026-11-16 14:02".into(),
            agent: Some("Claude".into()),
            session: Some("5f2a".into()),
            tab: Some("api".into()),
            folder: Some("~/api".into()),
            asked: Some("2026-11-16 14:02".into()),
            prompt: Some("make the tests pass".into()),
            took: Some(250_000),
            window: Some(Window { percent: 12.4 }),
            files: Some(vec![
                File {
                    path: "src/new.rs".into(),
                    did: Did::Added,
                    lines: Some(Lines {
                        inserted: 40,
                        removed: 0,
                        edits: 1,
                    }),
                },
                File {
                    path: "src/lib.rs".into(),
                    did: Did::Edited,
                    lines: Some(Lines {
                        inserted: 3,
                        removed: 1,
                        edits: 2,
                    }),
                },
                File {
                    path: "old.rs".into(),
                    did: Did::Deleted,
                    lines: None,
                },
            ]),
            commands: Some(vec![
                Ran {
                    command: "cargo test".into(),
                    agent: false,
                    typed: false,
                },
                Ran {
                    command: "rg foo".into(),
                    agent: true,
                    typed: false,
                },
            ]),
            notes: Vec::new(),
        }
    }

    #[test]
    fn a_full_receipt_reads_as_markdown() {
        let md = full().markdown();
        let want = "\
### Claude 5f2a, 2026-11-16 14:02

- Agent: Claude
- Session: `5f2a`
- Tab: api
- Folder: `~/api`
- Asked: 2026-11-16 14:02
- Took: 4 min 10 s, from the prompt to its last change or command
- Usage window: about 12%, this tab's share of the current 5-hour window, estimated from token counts

**Prompt**

> make the tests pass

**Files:** 3 files: 1 added, 1 edited, 1 deleted

- `src/new.rs` added, 40 lines
- `src/lib.rs` edited, +3 -1, 2 edits
- `old.rs` deleted

**Commands:** 2

```console
$ cargo test
agent $ rg foo
```
";
        assert_eq!(md, want);
    }

    #[test]
    fn what_kennel_does_not_know_says_unknown() {
        let r = Receipt {
            title: "A copy of ~/api".into(),
            ..Receipt::default()
        };
        let md = r.markdown();
        for line in [
            "- Agent: unknown",
            "- Session: unknown",
            "- Asked: unknown",
            "- Took: unknown",
            "- Usage window: unknown",
            "**Files:** unknown",
            "**Commands:** unknown",
        ] {
            assert!(md.contains(line), "{line} in\n{md}");
        }
        assert!(md.contains("**Prompt**\n\nunknown\n"));
        assert!(!md.contains("Tab:") && !md.contains("Folder:"));
    }

    #[test]
    fn none_changed_is_not_unknown() {
        let r = Receipt {
            files: Some(Vec::new()),
            commands: Some(Vec::new()),
            ..Receipt::default()
        };
        let md = r.markdown();
        assert!(md.contains("**Files:** none changed"));
        assert!(md.contains("**Commands:** none run"));
    }

    #[test]
    fn secrets_in_the_prompt_and_commands_are_masked_as_log_masks_them() {
        let key = "sk-ant-api03-abcdefghijklmnopqrstuvwxyz0123456789";
        let r = Receipt {
            prompt: Some(format!("use {key} for it")),
            commands: Some(vec![Ran {
                command: format!("ANTHROPIC_API_KEY={key} make"),
                agent: false,
                typed: false,
            }]),
            ..full()
        };
        let md = r.markdown();
        assert!(!md.contains(key), "{md}");
        assert!(md.contains(&inline(&mask_secrets(&format!("use {key} for it")))));
        assert!(md.contains(&mask_command(&format!("ANTHROPIC_API_KEY={key} make"))));
    }

    #[test]
    fn a_prompt_cannot_turn_into_markup() {
        let r = Receipt {
            prompt: Some("- fix <script> in *all* [files](x) `now`\n# done".into()),
            ..full()
        };
        let md = r.markdown();
        assert!(
            md.contains("> \\- fix \\<script\\> in \\*all\\* \\[files\\](x) \\`now\\` \\# done\n"),
            "{md}"
        );
    }

    #[test]
    fn a_prompt_mentions_no_one_when_pasted() {
        let r = Receipt {
            prompt: Some("ask @devops and @org/team, mail a@b.co".into()),
            ..full()
        };
        let md = r.markdown();
        assert!(
            md.contains("> ask @<!-- -->devops and @<!-- -->org/team, mail a@b.co\n"),
            "{md}"
        );
    }

    #[test]
    fn one_line_is_not_lines() {
        let f = |inserted| File {
            path: "a.rs".into(),
            did: Did::Added,
            lines: Some(Lines {
                inserted,
                removed: 0,
                edits: 1,
            }),
        };
        assert_eq!(change(&f(1)), "added, 1 line");
        assert_eq!(change(&f(2)), "added, 2 lines");
    }

    #[test]
    fn backticks_in_a_path_or_a_command_cannot_end_its_code() {
        assert_eq!(code("a`b"), "``a`b``");
        assert_eq!(code("`x"), "`` `x ``");
        let r = Receipt {
            commands: Some(vec![Ran {
                command: "cat <<EOF\n```\nhi\nEOF".into(),
                agent: false,
                typed: false,
            }]),
            ..full()
        };
        let md = r.markdown();
        assert!(
            md.contains("````console\n$ cat <<EOF\n  ```\n  hi\n  EOF\n````\n"),
            "{md}"
        );
    }

    #[test]
    fn control_characters_are_shown_not_pasted() {
        let r = Receipt {
            prompt: Some("hi\u{1b}]52;c;x\u{7}".into()),
            commands: Some(vec![Ran {
                command: "printf '\u{1b}[2J'".into(),
                agent: false,
                typed: true,
            }]),
            ..full()
        };
        let md = r.markdown();
        assert!(!md.contains('\u{1b}') && !md.contains('\u{7}'), "{md}");
        assert!(md.contains("typed: printf '^[[2J'"), "{md}");
    }

    #[test]
    fn a_folder_copy_lists_files_without_line_counts() {
        let f = File {
            path: "a.rs".into(),
            did: Did::Edited,
            lines: None,
        };
        assert_eq!(change(&f), "edited");
        assert_eq!(tally(&[f]), "1 file: 1 edited");
    }

    #[test]
    fn durations_and_shares_read_plainly() {
        assert_eq!(took(400), "under a second");
        assert_eq!(took(40_000), "40 s");
        assert_eq!(took(240_000), "4 min");
        assert_eq!(took(3_900_000), "1 h 5 min");
        assert_eq!(took(-5), "under a second");
        assert_eq!(percent(0.3), "under 1");
        assert_eq!(percent(12.5), "13");
    }

    #[test]
    fn several_receipts_sit_under_one_heading_with_the_notes_once() {
        let md = markdown(
            "What the agents did in ~/api",
            &["kennel couldn't read one transcript".into()],
            &[full(), full()],
        );
        assert!(md.starts_with("## What the agents did in \\~/api\n\n_kennel couldn't read"));
        assert_eq!(md.matches("### Claude").count(), 2);
        let empty = markdown("x", &[], &[]);
        assert!(empty.contains("No session kennel can see"));
    }
}
