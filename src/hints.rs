// Keyboard hints: everything in view worth opening or copying, and the
// short labels typed to pick one. Paths (with the line after them), URLs, git
// hashes and session ids are found in the text of each logical line, so a
// path that wraps onto the next row is still one target. Plain text work, no
// disk: whether a path is there is for the caller to look up once picked.
// The desktop's overlay (desktop/src/terminal/hints.rs) draws the labels.

use std::cmp::Reverse;
use std::collections::VecDeque;

use crate::file_links::{self, Spot};
use crate::term::{self, ShownLine, Spans};

// The keys labels are made of: the home row, never w, which picks "Who
// wrote this?" before a label, and lowercase, since shift copies.
pub const KEYS: &str = "asdfghjkl";

// What a stretch of text names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    File {
        path: String,
        line: Option<u32>,
        col: Option<u32>,
    },
    Url(String),
    // A git commit, 7 to 40 hex digits.
    Hash(String),
    // A UUID, as Claude and Codex name their sessions, lowercase.
    Session(String),
}

// One thing to label: the logical line it is on, the chars it covers (end
// exclusive), what it is, and its text as written, which shift copies. For
// a link a program marked, that is the URL, not the words it shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub line: usize,
    pub start: usize,
    pub end: usize,
    pub kind: Kind,
    pub written: String,
}

// A target in view, the cells it covers, and the chars and marked links
// drawn there, to tell when they change (still_shown).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shown {
    pub target: Target,
    pub spans: Spans,
    pub text: Vec<char>,
    pub links: Vec<Option<String>>,
}

// Every target in `lines`, each line's in order.
pub fn targets(lines: &[Vec<char>]) -> Vec<Target> {
    let mut out = Vec::new();
    for (n, text) in lines.iter().enumerate() {
        out.extend(line_targets(n, text, Vec::new()));
    }
    out
}

// The same for the lines a screen shows, with links a program marked
// (OSC 8) first, and the cells each target covers.
pub fn on_screen(lines: &[ShownLine]) -> Vec<Shown> {
    let mut out = Vec::new();
    for (n, line) in lines.iter().enumerate() {
        for target in line_targets(n, &line.text, marked(&line.links)) {
            let spans = line.spans(target.start, target.end);
            let text = line.text[target.start..target.end].to_vec();
            let links = line.links[target.start..target.end].to_vec();
            out.push(Shown {
                target,
                spans,
                text,
                links,
            });
        }
    }
    out
}

// Whether every target is still drawn where it was found, as it was. New
// output scrolls a live screen without scrolling it back, so the same cells
// can come to hold another hash or path, which a label over them would
// then misname. And a line still being printed can grow a target past its
// label's chars ("https://example.com/a" going on to "dmin"), so each line
// is read again for the same target.
pub fn still_shown(shown: &[Shown], lines: &[ShownLine]) -> bool {
    // Targets come in line order, so each line is read once.
    let mut found: Option<(usize, Vec<Target>)> = None;
    shown.iter().all(|s| {
        let Target {
            line, start, end, ..
        } = s.target;
        lines.get(line).is_some_and(|l| {
            if l.text.get(start..end) != Some(s.text.as_slice())
                || l.links.get(start..end) != Some(s.links.as_slice())
                || l.spans(start, end) != s.spans
            {
                return false;
            }
            if found.as_ref().is_none_or(|(n, _)| *n != line) {
                found = Some((line, line_targets(line, &l.text, marked(&l.links))));
            }
            found.as_ref().is_some_and(|(_, t)| t.contains(&s.target))
        })
    })
}

// The targets on one line. Where two overlap, the one found first wins: a
// marked link, a written URL, a Windows drive path, any other path, a
// session id, then a hash. So a session id in a transcript's path is the
// path, and a hash in a URL is the URL.
fn line_targets(n: usize, text: &[char], marked: Vec<(usize, usize, Kind)>) -> Vec<Target> {
    let mut found = marked;
    let urls = term::find_urls(text).into_iter().map(|(start, end)| {
        let url: String = text[start..end].iter().collect();
        (start, end, Kind::Url(url))
    });
    add(&mut found, urls.collect());
    add(&mut found, drive_paths(text));
    let paths = file_links::find(text)
        .into_iter()
        .filter_map(|f| match f.spot {
            Spot::File { path, line, col } => {
                Some((f.start, f.end, Kind::File { path, line, col }))
            }
            Spot::Pasted(_) => None,
        });
    add(&mut found, paths.collect());
    add(&mut found, uuids(text));
    add(&mut found, hashes(text));
    found.sort_by_key(|(start, ..)| *start);
    found
        .into_iter()
        .map(|(start, end, kind)| {
            let written = match &kind {
                Kind::Url(url) => url.clone(),
                _ => text[start..end].iter().collect(),
            };
            Target {
                line: n,
                start,
                end,
                kind,
                written,
            }
        })
        .collect()
}

// Adds what overlaps nothing found already.
fn add(found: &mut Vec<(usize, usize, Kind)>, more: Vec<(usize, usize, Kind)>) {
    for (start, end, kind) in more {
        if !found.iter().any(|(s, e, _)| start < *e && *s < end) {
            found.push((start, end, kind));
        }
    }
}

// Runs of chars a program marked with the same link, for the schemes
// that may open.
fn marked(links: &[Option<String>]) -> Vec<(usize, usize, Kind)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < links.len() {
        let Some(url) = &links[i] else {
            i += 1;
            continue;
        };
        let mut end = i + 1;
        while end < links.len() && links[end].as_ref() == Some(url) {
            end += 1;
        }
        if term::openable(url) {
            out.push((i, end, Kind::Url(url.clone())));
        }
        i = end;
    }
    out
}

fn word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

// C:\Users\me\x.rs and C:/x.rs:42, as Windows programs print them. Read on
// every system, since it is only text; on another one the path is simply
// not there when it is looked up.
fn drive_paths(text: &[char]) -> Vec<(usize, usize, Kind)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i + 3 < text.len() {
        let drive = text[i].is_ascii_alphabetic()
            && text[i + 1] == ':'
            && matches!(text[i + 2], '\\' | '/')
            && (i == 0 || !word_char(text[i - 1]));
        if !drive {
            i += 1;
            continue;
        }
        let mut end = i + 3;
        while end < text.len() && (file_links::path_char(text[end]) || text[end] == '\\') {
            end += 1;
        }
        // A full stop or a dash after a path is the sentence's.
        while end > i + 3 && matches!(text[end - 1], '.' | '-') {
            end -= 1;
        }
        if end > i + 3 {
            let path: String = text[i..end].iter().collect();
            let (line, col, tail) = file_links::position_after(&text[end..]);
            out.push((i, end + tail, Kind::File { path, line, col }));
        }
        i = end.max(i + 1);
    }
    out
}

// 8-4-4-4-12 hex digits, standing alone.
fn uuids(text: &[char]) -> Vec<(usize, usize, Kind)> {
    const LEN: usize = 36;
    let apart = |c: Option<&char>| c.is_none_or(|&c| !word_char(c) && c != '-');
    let mut out = Vec::new();
    let mut i = 0;
    while i + LEN <= text.len() {
        let word = &text[i..i + LEN];
        let shaped = word.iter().enumerate().all(|(at, c)| match at {
            8 | 13 | 18 | 23 => *c == '-',
            _ => c.is_ascii_hexdigit(),
        });
        let alone = apart(i.checked_sub(1).and_then(|b| text.get(b))) && apart(text.get(i + LEN));
        if shaped && alone {
            let id: String = word.iter().collect::<String>().to_ascii_lowercase();
            out.push((i, i + LEN, Kind::Session(id)));
            i += LEN;
        } else {
            i += 1;
        }
    }
    out
}

// 7 to 40 lowercase hex digits standing alone, as git prints them, with at
// least one digit and one letter, so neither a number nor a word like
// "added" is one. A dash joins too, so no part of a longer id is one.
fn hashes(text: &[char]) -> Vec<(usize, usize, Kind)> {
    let hex = |c: char| c.is_ascii_digit() || ('a'..='f').contains(&c);
    let joins = |c: char| word_char(c) || c == '-';
    let mut out = Vec::new();
    let mut i = 0;
    while i < text.len() {
        if !hex(text[i]) || (i > 0 && joins(text[i - 1])) {
            i += 1;
            continue;
        }
        let mut end = i;
        while end < text.len() && hex(text[end]) {
            end += 1;
        }
        let word = &text[i..end];
        let alone = end == text.len() || !joins(text[end]);
        if alone
            && (7..=40).contains(&word.len())
            && word.iter().any(char::is_ascii_digit)
            && word.iter().any(char::is_ascii_alphabetic)
        {
            out.push((i, end, Kind::Hash(word.iter().collect())));
        }
        i = end.max(i + 1);
    }
    out
}

// `n` labels, none the start of another, shortest first. Each round turns
// the first label left into a key's worth of longer ones, so up to 9
// targets get one letter each and 10 get eight letters and "aa", "as".
pub fn labels(n: usize) -> Vec<String> {
    if n == 0 {
        return Vec::new();
    }
    let mut labels = VecDeque::from([String::new()]);
    while labels.len() < n || labels.front().is_some_and(String::is_empty) {
        let Some(parent) = labels.pop_front() else {
            break;
        };
        labels.extend(KEYS.chars().map(|key| format!("{parent}{key}")));
    }
    labels.into_iter().take(n).collect()
}

// The order targets take labels in, by where each starts as (row, col):
// nearest the prompt's row first, so the shortest labels go to what was
// printed last. A tie goes to the lower row, then the left.
pub fn nearest_first(starts: &[(u16, u16)], prompt: u16) -> Vec<usize> {
    let mut order: Vec<usize> = (0..starts.len()).collect();
    order.sort_by_key(|&i| {
        let (row, col) = starts[i];
        (row.abs_diff(prompt), Reverse(row), col)
    });
    order
}

// What the keys typed so far pick out of `labels`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Typed {
    Picked(usize),
    // The start of a label or more: wait for the next key.
    Partial,
    // No label starts this way.
    Nothing,
}

pub fn typed(labels: &[String], keys: &str) -> Typed {
    if let Some(i) = labels.iter().position(|label| label == keys) {
        return Typed::Picked(i);
    }
    if labels.iter().any(|label| label.starts_with(keys)) {
        Typed::Partial
    } else {
        Typed::Nothing
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::term::{Colors, Rgb, Screen};

    const COLORS: Colors = Colors {
        fg: Rgb {
            r: 0xcd,
            g: 0xd6,
            b: 0xf4,
        },
        bg: Rgb {
            r: 0x1e,
            g: 0x1e,
            b: 0x2e,
        },
    };

    fn found(text: &str) -> Vec<(String, Kind)> {
        let chars: Vec<char> = text.chars().collect();
        targets(std::slice::from_ref(&chars))
            .into_iter()
            .map(|t| (chars[t.start..t.end].iter().collect(), t.kind))
            .collect()
    }

    fn file(path: &str, line: Option<u32>, col: Option<u32>) -> Kind {
        Kind::File {
            path: path.into(),
            line,
            col,
        }
    }

    fn hash(id: &str) -> Kind {
        Kind::Hash(id.into())
    }

    const ID: &str = "0d3a2c1e-5b6f-4a7d-9e8c-1f2a3b4c5d6e";

    #[test]
    fn paths_urls_hashes_and_session_ids_are_found_in_a_line() {
        let cases: Vec<(&str, Vec<(&str, Kind)>)> = vec![
            (
                "error at src/foo.rs:42 and ./a/b.ts:10:5.",
                vec![
                    ("src/foo.rs:42", file("src/foo.rs", Some(42), None)),
                    ("./a/b.ts:10:5", file("./a/b.ts", Some(10), Some(5))),
                ],
            ),
            (
                "see https://kennel.dev/docs. then",
                vec![(
                    "https://kennel.dev/docs",
                    Kind::Url("https://kennel.dev/docs".into()),
                )],
            ),
            (
                "0d3ae27 A holder that refuses you",
                vec![("0d3ae27", hash("0d3ae27"))],
            ),
            (
                "commit 13c03c2b9f4e8a7d6c5b4a3f2e1d0c9b8a7f6e5d",
                vec![(
                    "13c03c2b9f4e8a7d6c5b4a3f2e1d0c9b8a7f6e5d",
                    hash("13c03c2b9f4e8a7d6c5b4a3f2e1d0c9b8a7f6e5d"),
                )],
            ),
            (
                "claude --resume 0D3A2C1E-5B6F-4A7D-9E8C-1F2A3B4C5D6E now",
                vec![(
                    "0D3A2C1E-5B6F-4A7D-9E8C-1F2A3B4C5D6E",
                    Kind::Session(ID.into()),
                )],
            ),
        ];
        for (text, want) in cases {
            let want: Vec<(String, Kind)> = want.into_iter().map(|(s, k)| (s.into(), k)).collect();
            assert_eq!(found(text), want, "{text}");
        }
    }

    #[test]
    fn words_numbers_and_long_runs_are_not_hashes() {
        for text in [
            "added deadbeef faced",
            "1234567 and 20261116",
            "abc123",
            "0x1f2e3d4c5b",
            "gabc1234 and abc1234g",
            "a 41-digit 0123456789abcdef0123456789abcdef01234567a",
            "ABC1234F is not how git writes them",
        ] {
            assert_eq!(found(text), [], "{text}");
        }
    }

    #[test]
    fn a_session_id_inside_a_path_or_a_hash_inside_a_url_is_the_bigger_one() {
        let path = format!("~/.claude/projects/app/{ID}.jsonl");
        assert_eq!(found(&path), [(path.clone(), file(&path, None, None))]);
        let url = "https://github.com/o/r/commit/0d3ae27";
        assert_eq!(found(url), [(url.into(), Kind::Url(url.into()))]);
        // A longer run of dashes and hex is not a session id.
        assert_eq!(found(&format!("{ID}-0")), []);
    }

    #[test]
    fn windows_drive_paths_are_read_with_their_line_and_column() {
        let cases = [
            (
                r"error at C:\Users\me\src\main.rs:42:7.",
                r"C:\Users\me\src\main.rs:42:7",
                file(r"C:\Users\me\src\main.rs", Some(42), Some(7)),
            ),
            (
                "see D:/work/app/x.ts(10,5): error",
                "D:/work/app/x.ts(10,5)",
                file("D:/work/app/x.ts", Some(10), Some(5)),
            ),
            (
                r"wrote c:\tmp\out.png.",
                r"c:\tmp\out.png",
                file(r"c:\tmp\out.png", None, None),
            ),
        ];
        for (text, covers, kind) in cases {
            assert_eq!(found(text), [(covers.to_string(), kind)], "{text}");
        }
        // A word ending in a colon, or a drive with nothing after it.
        assert_eq!(found(r"Error:\x and C:\ alone"), []);
    }

    fn screen(cols: u16, rows: u16, bytes: &[u8]) -> Vec<Shown> {
        let mut s = Screen::new(cols, rows);
        s.feed(bytes, &COLORS);
        on_screen(&s.shown_lines())
    }

    #[test]
    fn new_output_that_scrolls_the_screen_moves_targets_out_from_under_their_labels() {
        let mut s = Screen::new(30, 3);
        s.feed(b"0d3ae27 one\r\n13c03c2 two\r\n41d76e5 three", &COLORS);
        let shown = on_screen(&s.shown_lines());
        assert!(still_shown(&shown, &s.shown_lines()));
        // Drawing elsewhere on the screen leaves them where they are.
        s.feed(b"\x1b[3;15Hspinner", &COLORS);
        assert!(still_shown(&shown, &s.shown_lines()));
        // Two more lines scroll the live screen, which is not scrolled back:
        // 41d76e5 now sits where 0d3ae27 was labeled.
        s.feed(b"\r\n0b6cbac four\r\n29aab80 five", &COLORS);
        assert_eq!(s.scrolled(), 0);
        let now = s.shown_lines();
        assert_eq!(on_screen(&now)[0].spans, shown[0].spans);
        assert!(!still_shown(&shown, &now));
    }

    #[test]
    fn a_marked_link_whose_url_changes_under_the_same_words_is_not_still_shown() {
        let mut s = Screen::new(30, 2);
        s.feed(
            b"\x1b]8;;https://kennel.dev/a\x1b\\docs\x1b]8;;\x1b\\",
            &COLORS,
        );
        let shown = on_screen(&s.shown_lines());
        s.feed(
            b"\x1b[H\x1b]8;;https://kennel.dev/b\x1b\\docs\x1b]8;;\x1b\\",
            &COLORS,
        );
        assert!(!still_shown(&shown, &s.shown_lines()));
    }

    #[test]
    fn a_target_whose_line_goes_on_printing_after_it_is_not_still_shown() {
        for (first, rest) in [
            ("open https://example.com/a", "dmin/delete?all=1 now"),
            ("see src/foo.rs", "x"),
            ("at src/foo.rs", ":42"),
            ("made 0d3ae27", "f91b"),
        ] {
            let mut s = Screen::new(60, 2);
            s.feed(first.as_bytes(), &COLORS);
            let shown = on_screen(&s.shown_lines());
            assert_eq!(shown.len(), 1, "{first}");
            assert!(still_shown(&shown, &s.shown_lines()));
            // The same cells still hold the same chars, but the target
            // there is now a longer one.
            s.feed(rest.as_bytes(), &COLORS);
            assert!(!still_shown(&shown, &s.shown_lines()), "{first}{rest}");
        }
    }

    #[test]
    fn a_session_id_is_copied_as_written_and_looked_up_lowercase() {
        let upper = ID.to_ascii_uppercase();
        let chars: Vec<char> = format!("id {upper}").chars().collect();
        let got = targets(std::slice::from_ref(&chars));
        assert_eq!(got[0].kind, Kind::Session(ID.into()));
        assert_eq!(got[0].written, upper);
    }

    #[test]
    fn a_path_that_wraps_is_one_target_over_both_rows() {
        let shown = screen(12, 3, b"see src/main.rs:42 ok");
        assert_eq!(shown.len(), 1);
        assert_eq!(shown[0].target.kind, file("src/main.rs", Some(42), None));
        // "see src/main" fills the first row, ".rs:42" starts the next.
        assert_eq!(shown[0].spans, [(0, 4, 11), (1, 0, 5)]);
        assert_eq!(shown[0].target.written, "src/main.rs:42");
    }

    #[test]
    fn colors_and_bold_between_the_parts_change_nothing() {
        let shown = screen(
            40,
            2,
            b"\x1b[31msrc/a.rs\x1b[0m:\x1b[1m7\x1b[0m and \x1b[33m0d3ae27\x1b[m",
        );
        let kinds: Vec<&Kind> = shown.iter().map(|s| &s.target.kind).collect();
        assert_eq!(kinds, [&file("src/a.rs", Some(7), None), &hash("0d3ae27")]);
        assert_eq!(shown[0].spans, [(0, 0, 9)]);
    }

    #[test]
    fn wide_characters_before_a_target_move_it_by_their_cells() {
        let shown = screen(30, 2, "日本 src/a.rs ✓ 0d3ae27".as_bytes());
        let spans: Vec<&Spans> = shown.iter().map(|s| &s.spans).collect();
        // 日 and 本 take two cells each.
        assert_eq!(spans, [&vec![(0, 5, 12)], &vec![(0, 16, 22)]]);
    }

    #[test]
    fn a_marked_link_opens_its_url_whatever_it_shows() {
        let shown = screen(
            40,
            2,
            b"\x1b]8;;https://kennel.dev/a\x1b\\src/x.rs\x1b]8;;\x1b\\ \x1b]8;;javascript:x\x1b\\bad\x1b]8;;\x1b\\",
        );
        assert_eq!(shown.len(), 1);
        assert_eq!(
            shown[0].target.kind,
            Kind::Url("https://kennel.dev/a".into())
        );
        assert_eq!(shown[0].target.written, "https://kennel.dev/a");
        assert_eq!(shown[0].spans, [(0, 0, 7)]);
    }

    #[test]
    fn targets_on_separate_lines_say_which_line() {
        let lines: Vec<Vec<char>> = ["a.rs", "", "b.rs"]
            .iter()
            .map(|l| l.chars().collect())
            .collect();
        let at: Vec<usize> = targets(&lines).iter().map(|t| t.line).collect();
        assert_eq!(at, [0, 2]);
    }

    fn prefix_free(labels: &[String]) -> bool {
        labels.iter().enumerate().all(|(i, a)| {
            labels
                .iter()
                .enumerate()
                .all(|(j, b)| i == j || !b.starts_with(a.as_str()))
        })
    }

    #[test]
    fn labels_are_unique_prefix_free_shortest_first_and_stable() {
        for n in 0..400 {
            let got = labels(n);
            assert_eq!(got.len(), n, "{n}");
            assert!(prefix_free(&got), "{n}: {got:?}");
            assert!(got.windows(2).all(|w| w[0].len() <= w[1].len()), "{n}");
            assert!(got.iter().all(|l| l.chars().all(|c| KEYS.contains(c))));
            assert_eq!(got, labels(n), "{n}");
        }
        assert_eq!(labels(3), ["a", "s", "d"]);
        assert_eq!(labels(9).join(""), KEYS);
        assert_eq!(
            labels(10),
            ["s", "d", "f", "g", "h", "j", "k", "l", "aa", "as"]
        );
        // Up to 81 take two keys at most.
        assert!(labels(81).iter().all(|l| l.len() <= 2));
        assert!(labels(82).iter().any(|l| l.len() == 3));
    }

    #[test]
    fn no_label_starts_with_w_or_a_capital() {
        assert!(!KEYS.contains('w'));
        assert!(KEYS.chars().all(|c| c.is_ascii_lowercase()));
    }

    #[test]
    fn the_shortest_labels_go_nearest_the_prompt() {
        // Prompt on row 9; targets on rows 0, 8, 9 and 4.
        let starts = [(0, 3), (8, 0), (9, 2), (4, 1), (8, 5)];
        assert_eq!(nearest_first(&starts, 9), [2, 1, 4, 3, 0]);
        // A tie in distance goes to the lower row.
        assert_eq!(nearest_first(&[(3, 0), (5, 0)], 4), [1, 0]);
    }

    #[test]
    fn keys_typed_pick_a_label_wait_for_more_or_match_nothing() {
        let got = labels(10);
        assert_eq!(typed(&got, "s"), Typed::Picked(0));
        assert_eq!(typed(&got, "a"), Typed::Partial);
        assert_eq!(typed(&got, "as"), Typed::Picked(9));
        assert_eq!(typed(&got, "ad"), Typed::Nothing);
        assert_eq!(typed(&got, "x"), Typed::Nothing);
    }
}
