//! Watching a tab for some text: "notify me when this tab prints tests
//! passed". The terminal view (desktop/src/terminal) feeds a `Watch` the
//! same chunks of output it reads the status from, and only while a watch
//! is set, so a tab nobody watches pays nothing.
//!
//! What is matched is the text the program prints, with its escape
//! sequences left out: colors, titles and the like. A line break, or the
//! cursor sent somewhere else, ends a line; a cursor moved right is a
//! space, since some programs draw spaces that way, and a run of spaces is
//! one space, as in the text you type. Case doesn't matter, and `*` stands
//! for anything on the same line. Chunks can end anywhere,
//! inside a sequence or a character, so everything half read is carried
//! to the next one. Only output from after the watch began counts.

use std::time::{Duration, Instant};

// Kept watching, a match this soon after the last one is not told again:
// a test runner printing "error" on every line would otherwise notify on
// each.
pub const REST: Duration = Duration::from_secs(10);

// The longest text kennel watches for, in characters.
pub const MAX_CHARS: usize = 200;

// What a tab is watched for, as you typed it, and whether the watch goes on
// after the first match.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Watching {
    pub text: String,
    pub keep: bool,
}

impl Watching {
    // The text tidied: on one line, trimmed. None when nothing is left to
    // match, or it is too long.
    pub fn new(text: &str, keep: bool) -> Result<Watching, &'static str> {
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        if text.chars().all(|c| c == '*' || c == ' ') {
            return Err("Type the text to watch for");
        }
        if text.chars().count() > MAX_CHARS {
            return Err("That is too long to watch for");
        }
        Ok(Watching { text, keep })
    }
}

// The pieces between the stars, lowercased, each with its KMP table.
struct Piece {
    chars: Vec<char>,
    fail: Vec<usize>,
}

impl Piece {
    fn new(text: &str) -> Piece {
        let chars: Vec<char> = text.chars().flat_map(char::to_lowercase).collect();
        let mut fail = vec![0; chars.len()];
        let mut k = 0;
        for i in 1..chars.len() {
            while k > 0 && chars[i] != chars[k] {
                k = fail[k - 1];
            }
            if chars[i] == chars[k] {
                k += 1;
            }
            fail[i] = k;
        }
        Piece { chars, fail }
    }

    // One more character after `at` matched: how much matches now.
    fn step(&self, mut at: usize, c: char) -> usize {
        while at > 0 && self.chars[at] != c {
            at = self.fail[at - 1];
        }
        if self.chars[at] == c { at + 1 } else { 0 }
    }
}

// Where the escape sequence being read is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Seq {
    Text,
    Esc,
    // After ESC and an intermediate byte, like ESC ( B.
    EscMore,
    Csi,
    // An OSC, or a DCS, SOS, PM or APC string, up to its terminator.
    Str,
    StrEsc,
}

pub struct Watch {
    watching: Watching,
    pieces: Vec<Piece>,
    // The piece being looked for on this line, and how much of it matched.
    piece: usize,
    at: usize,
    seq: Seq,
    // A character's first bytes, while the rest are still to come.
    utf8: Vec<u8>,
    last_hit: Option<Instant>,
    // The last character read was a space: a run of spaces is read as one,
    // as the text you typed is, so aligned output still matches.
    space: bool,
}

// What the terminal does with each chunk while a watch is set: feeds it,
// and returns what was watched for when it matched. A watch for one match
// ends with it.
pub fn read(watch: &mut Option<Watch>, bytes: &[u8], echo: bool, now: Instant) -> Option<Watching> {
    let w = watch.as_mut()?;
    if !w.feed(bytes, echo, now) {
        return None;
    }
    let watching = w.watching.clone();
    if !watching.keep {
        *watch = None;
    }
    Some(watching)
}

impl Watch {
    pub fn new(watching: Watching) -> Watch {
        let pieces = watching
            .text
            .split('*')
            .filter(|p| !p.is_empty())
            .map(Piece::new)
            .collect();
        Watch {
            watching,
            pieces,
            piece: 0,
            at: 0,
            seq: Seq::Text,
            utf8: Vec::new(),
            last_hit: None,
            space: false,
        }
    }

    pub fn watching(&self) -> &Watching {
        &self.watching
    }

    // Output arrived at `now`. `echo` is when it came right after kennel
    // sent the program something, a key or a resize: then it is your own
    // typing echoed or the screen drawn again, and is read past without
    // matching, so what it shows can't count. Returns whether the text was
    // printed, and is to be told.
    pub fn feed(&mut self, bytes: &[u8], echo: bool, now: Instant) -> bool {
        if echo {
            self.new_line();
        }
        let mut hit = false;
        for &b in bytes {
            if let Some(c) = self.next(b)
                && !echo
                && self.text(c)
            {
                hit = true;
            }
        }
        if echo {
            self.new_line();
        }
        if !hit {
            return false;
        }
        let resting = self
            .last_hit
            .is_some_and(|at| now.saturating_duration_since(at) < REST);
        if resting {
            return false;
        }
        self.last_hit = Some(now);
        true
    }

    fn new_line(&mut self) {
        self.piece = 0;
        self.at = 0;
        self.space = false;
    }

    // Reads one byte. Returns the character it finished, if any: '\n' for
    // anything that ends a line and ' ' for a cursor moved right.
    fn next(&mut self, b: u8) -> Option<char> {
        match self.seq {
            Seq::Text => self.text_byte(b),
            Seq::Esc => {
                self.seq = match b {
                    b'[' => Seq::Csi,
                    b']' | b'P' | b'X' | b'^' | b'_' => Seq::Str,
                    0x20..=0x2f => Seq::EscMore,
                    _ => Seq::Text,
                };
                // ESC D, E and M move the cursor to another line.
                matches!(b, b'D' | b'E' | b'M').then_some('\n')
            }
            Seq::EscMore => {
                if !(0x20..=0x2f).contains(&b) {
                    self.seq = Seq::Text;
                }
                None
            }
            Seq::Csi => match b {
                0x40..=0x7e => {
                    self.seq = Seq::Text;
                    match b {
                        b'C' => Some(' '),
                        b'A' | b'B' | b'E' | b'F' | b'G' | b'H' | b'd' | b'f' => Some('\n'),
                        _ => None,
                    }
                }
                0x1b => {
                    self.seq = Seq::Esc;
                    None
                }
                _ => None,
            },
            Seq::Str => {
                match b {
                    0x07 => self.seq = Seq::Text,
                    0x1b => self.seq = Seq::StrEsc,
                    _ => {}
                }
                None
            }
            Seq::StrEsc => {
                if b == b'\\' {
                    self.seq = Seq::Text;
                    return None;
                }
                // Any other ESC cuts the string short and starts a sequence.
                self.seq = Seq::Esc;
                self.next(b)
            }
        }
    }

    fn text_byte(&mut self, b: u8) -> Option<char> {
        if b < 0x80 {
            // A character cut short by anything else is dropped.
            self.utf8.clear();
            return match b {
                0x1b => {
                    self.seq = Seq::Esc;
                    None
                }
                b'\n' | b'\r' | 0x08 | 0x0b | 0x0c => Some('\n'),
                b'\t' => Some(' '),
                0x00..=0x1f | 0x7f => None,
                _ => Some(b as char),
            };
        }
        if b & 0xc0 != 0x80 {
            // A lead byte starts a new character, whatever came before.
            self.utf8.clear();
        } else if self.utf8.is_empty() {
            return None;
        }
        self.utf8.push(b);
        let want = match self.utf8[0] {
            0xc0..=0xdf => 2,
            0xe0..=0xef => 3,
            0xf0..=0xf7 => 4,
            _ => {
                self.utf8.clear();
                return None;
            }
        };
        if self.utf8.len() < want {
            return None;
        }
        let c = std::str::from_utf8(&self.utf8)
            .ok()
            .and_then(|s| s.chars().next());
        self.utf8.clear();
        c
    }

    // One character of text. Returns whether it finished a match.
    fn text(&mut self, c: char) -> bool {
        if c == '\n' {
            self.new_line();
            return false;
        }
        if c == ' ' && self.space {
            return false;
        }
        self.space = c == ' ';
        let mut hit = false;
        for c in c.to_lowercase() {
            self.at = self.pieces[self.piece].step(self.at, c);
            while self.at == self.pieces[self.piece].chars.len() {
                self.piece += 1;
                self.at = 0;
                if self.piece == self.pieces.len() {
                    self.new_line();
                    hit = true;
                    break;
                }
                // With runs of spaces read as one, the space that ended a
                // piece may also be the one the next begins with: "a * b"
                // finds "a  b".
                if c == ' ' {
                    self.at = self.pieces[self.piece].step(0, ' ');
                }
            }
        }
        hit
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn watch(text: &str) -> Watch {
        Watch::new(Watching::new(text, true).unwrap())
    }

    fn watch_once(text: &str) -> Watch {
        Watch::new(Watching::new(text, false).unwrap())
    }

    // Feeds the chunks at moments REST apart, so every match is told, and
    // says how many were.
    fn hits(w: &mut Watch, chunks: &[&[u8]]) -> usize {
        let t0 = Instant::now();
        let mut n = 0;
        for (i, chunk) in chunks.iter().enumerate() {
            if w.feed(chunk, false, t0 + REST * (i as u32 + 1)) {
                n += 1;
            }
        }
        n
    }

    // Every way of cutting `bytes` in two, then into single bytes.
    fn found_however_cut(text: &str, bytes: &[u8]) -> bool {
        for cut in 0..=bytes.len() {
            let (a, b) = bytes.split_at(cut);
            let mut w = watch(text);
            let t = Instant::now();
            let found = w.feed(a, false, t) | w.feed(b, false, t);
            if !found {
                return false;
            }
        }
        let mut w = watch(text);
        let t = Instant::now();
        bytes
            .iter()
            .fold(false, |found, b| w.feed(&[*b], false, t) | found)
    }

    #[test]
    fn plain_text_is_found_whatever_its_case() {
        assert_eq!(
            hits(&mut watch("tests passed"), &[b"All TESTS Passed\n"]),
            1
        );
        assert_eq!(hits(&mut watch("tests passed"), &[b"tests failed\n"]), 0);
        assert_eq!(hits(&mut watch("ÉCHEC"), &["un échec".as_bytes()]), 1);
    }

    #[test]
    fn text_cut_across_chunks_is_still_found() {
        assert!(found_however_cut(
            "build finished",
            b"\x1b[32mbuild finished\x1b[0m in 3s\r\n"
        ));
        let mut w = watch("done");
        assert_eq!(hits(&mut w, &[b"...d", b"o", b"ne\n"]), 1);
    }

    #[test]
    fn wide_characters_cut_in_their_bytes_are_still_found() {
        assert!(found_however_cut("完成", "构建完成了".as_bytes()));
        assert!(found_however_cut("ok 🎉", "all ok 🎉 shipped".as_bytes()));
        // Half a character, then something else, is no character.
        let mut w = watch("é");
        assert_eq!(hits(&mut w, &[b"\xc3", b"x"]), 0);
        assert_eq!(hits(&mut w, &[b"\xc3", b"\xa9"]), 1);
    }

    #[test]
    fn colors_and_titles_between_the_letters_are_read_past() {
        assert!(found_however_cut("error", b"\x1b[1;31mer\x1b[0mror"));
        // A title is not printed text, BEL or ST ended.
        assert_eq!(hits(&mut watch("secret"), &[b"\x1b]0;secret\x07\n"]), 0);
        assert_eq!(
            hits(&mut watch("secret"), &[b"\x1b]2;sec", b"ret\x1b\\\n"]),
            0
        );
        // And text after it is read again.
        assert!(found_however_cut("after", b"\x1b]0;title\x1b\\after"));
        assert_eq!(hits(&mut watch("pass"), &[b"\x1bPq#0;pass\x1b\\\n"]), 0);
    }

    #[test]
    fn a_line_break_or_a_cursor_jump_ends_the_line() {
        assert_eq!(hits(&mut watch("tests passed"), &[b"tests\npassed\n"]), 0);
        assert_eq!(
            hits(&mut watch("tests passed"), &[b"tests\x1b[5;1Hpassed"]),
            0
        );
        // A cursor moved right is a space, as claude draws them.
        assert_eq!(
            hits(&mut watch("tests passed"), &[b"tests\x1b[1Cpassed"]),
            1
        );
        assert_eq!(hits(&mut watch("a b"), &[b"a\tb"]), 1);
    }

    #[test]
    fn a_star_stands_for_anything_on_the_line() {
        let mut w = watch("test*passed");
        assert_eq!(hits(&mut w, &[b"test result: 12 passed\n"]), 1);
        assert_eq!(hits(&mut w, &[b"test result:\n12 passed\n"]), 0);
        assert_eq!(hits(&mut w, &[b"passed test\n"]), 0);
        // Pieces may follow each other at once, and come in any chunks.
        assert!(found_however_cut("ab*cd", b"xxabcdxx"));
        assert!(found_however_cut("*fail*", b"FAILED"));
    }

    #[test]
    fn a_repeat_inside_the_text_does_not_lose_the_match() {
        assert_eq!(hits(&mut watch("aab"), &[b"aaab"]), 1);
        assert_eq!(hits(&mut watch("abab"), &[b"ababab"]), 1);
    }

    #[test]
    fn your_own_echo_never_counts() {
        let mut w = watch("deploy done");
        let t = Instant::now();
        assert!(!w.feed(b"echo deploy done", true, t));
        // Half the text in an echo is not half a match.
        assert!(!w.feed(b"deploy", true, t));
        assert!(!w.feed(b" done\n", false, t));
        assert!(w.feed(b"deploy done\n", false, t));
    }

    #[test]
    fn a_kept_watch_rests_between_matches() {
        let mut w = watch("error");
        let t = Instant::now();
        assert!(w.feed(b"error 1\n", false, t));
        assert!(!w.feed(b"error 2\n", false, t + Duration::from_secs(1)));
        assert!(w.feed(b"error 3\n", false, t + REST));
    }

    #[test]
    fn runs_of_spaces_match_one_space() {
        // Aligned output, as test runners print it.
        assert_eq!(
            hits(&mut watch("PASS   src"), &[b"PASS   src/a.test.ts\n"]),
            1
        );
        assert_eq!(hits(&mut watch("ok done"), &[b"ok  done\n"]), 1);
        assert!(found_however_cut(
            "tests: 12 passed",
            b"Tests:       12 passed, 12 total\n"
        ));
        // Spaces, tabs and cursor moves right, mixed, are one space too.
        assert_eq!(hits(&mut watch("a b"), &[b"a \t\x1b[3C b"]), 1);
        // A space either side of a star.
        assert_eq!(hits(&mut watch("a * b"), &[b"a  b\n"]), 1);
        assert_eq!(hits(&mut watch("a * b"), &[b"a x  b\n"]), 1);
        assert_eq!(hits(&mut watch("a * * b"), &[b"a  b\n"]), 1);
        // But a space is still needed where one was typed.
        assert_eq!(hits(&mut watch("ok done"), &[b"okdone\n"]), 0);
    }

    #[test]
    fn a_watch_for_one_match_ends_with_it() {
        let t = Instant::now();
        let mut once = Some(watch_once("done"));
        assert_eq!(read(&mut once, b"not yet\n", false, t), None);
        assert!(once.is_some());
        let matched = read(&mut once, b"done\n", false, t);
        assert_eq!(matched, Some(Watching::new("done", false).unwrap()));
        assert!(once.is_none());
        assert_eq!(read(&mut once, b"done\n", false, t + REST), None);
        // A kept one goes on.
        let mut kept = Some(watch("done"));
        assert!(read(&mut kept, b"done\n", false, t).is_some());
        assert!(kept.is_some());
        assert!(read(&mut kept, b"done\n", false, t + REST).is_some());
        // An echo never ends it.
        let mut once = Some(watch_once("done"));
        assert_eq!(read(&mut once, b"done\n", true, t), None);
        assert!(once.is_some());
    }

    #[test]
    fn text_with_nothing_to_match_is_refused() {
        assert!(Watching::new("  ", false).is_err());
        assert!(Watching::new("* *", false).is_err());
        assert!(Watching::new(&"x".repeat(MAX_CHARS + 1), false).is_err());
        let w = Watching::new("  tests \n passed ", true).unwrap();
        assert_eq!(w.text, "tests passed");
    }
}
