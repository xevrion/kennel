use std::borrow::Cow;
use std::path::Path;
use std::time::{Duration, SystemTime};

use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use crate::{paths, platform};

// A character that draws in no column of its own: a combining mark, which
// draws on the one before it, or one that draws nothing at all.
pub fn takes_no_room(c: char) -> bool {
    c.width() == Some(0)
}

// The columns `text` takes in a monospace grid: a CJK character or an emoji
// takes two. The unit `fit` cuts in, so a budget counted with it agrees.
pub fn columns(text: &str) -> usize {
    text.width()
}

pub fn fit(text: &str, width: usize) -> String {
    if text.width() <= width {
        return text.to_string();
    }
    if width == 0 {
        return String::new();
    }
    let mut out = String::new();
    let mut used = 0;
    for c in text.chars() {
        let w = c.width().unwrap_or(0);
        if used + w > width - 1 {
            break;
        }
        out.push(c);
        used += w;
    }
    out.push('…');
    out
}

pub fn wrap(text: &str, width: usize) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::new();
    for word in text.split_whitespace() {
        if !line.is_empty() && line.width() + 1 + word.width() > width {
            lines.push(std::mem::take(&mut line));
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(word);
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines.into_iter().map(|l| fit(&l, width)).collect()
}

// Like fish: ~/Coding/iitj-5th-sem/os-lab becomes ~/C/iitj-5th-sem/os-lab when
// it doesn't fit, shortening from the left and always keeping the last part.
// Written with the system's separator, so `~\C\api` on Windows.
pub fn short_path(path: &Path, home: &Path, width: usize) -> String {
    shorten(paths::tilde(path, home), platform::SEPARATORS[0], width)
}

// The folder a path ends in, as a row's second line names it: "~" for the
// home folder itself, and the whole path where it has no last part ("/").
pub fn last_folder(path: &Path, home: &Path) -> String {
    if path == home {
        return "~".into();
    }
    match path.file_name() {
        Some(name) => name.to_string_lossy().into_owned(),
        None => path.display().to_string(),
    }
}

fn shorten(full: String, separator: char, width: usize) -> String {
    if full.width() <= width {
        return full;
    }
    let mut parts: Vec<String> = full.split(separator).map(String::from).collect();
    let last = parts.len().saturating_sub(1);
    let sep = separator.to_string();
    for i in 0..last {
        let part = &parts[i];
        // A Windows drive (`C:`) says where the path is, like the leading
        // slash it takes the place of.
        let drive = separator == '\\' && i == 0 && part.ends_with(':');
        if part.is_empty() || part == "~" || drive {
            continue;
        }
        let keep = if part.starts_with('.') { 2 } else { 1 };
        parts[i] = part.chars().take(keep).collect();
        let joined = parts.join(&sep);
        if joined.width() <= width {
            return joined;
        }
    }
    fit(&parts.join(&sep), width)
}

pub fn age(modified: SystemTime, now: SystemTime) -> String {
    let secs = now
        .duration_since(modified)
        .unwrap_or(Duration::ZERO)
        .as_secs();
    match secs {
        0..60 => "now".into(),
        60..3600 => format!("{}m", secs / 60),
        3600..86_400 => format!("{}h", secs / 3600),
        86_400..604_800 => format!("{}d", secs / 86_400),
        604_800..2_592_000 => format!("{}w", secs / 604_800),
        2_592_000..31_536_000 => format!("{}mo", secs / 2_592_000),
        _ => format!("{}y", secs / 31_536_000),
    }
}

// "2026-10-17T09:30:00.469222+00:00" or "...Z" to unix seconds. Anything
// out of range (a month 13, an hour 99, a year no transcript was written in)
// is None, never a wrong time or an overflow.
pub fn parse_iso(text: &str) -> Option<i64> {
    let (date, time) = text.split_once('T')?;
    let mut ymd = date.splitn(3, '-').map(|n| n.parse::<i64>().ok());
    let (year, month, day) = (ymd.next()??, ymd.next()??, ymd.next()??);
    let (clock, offset) = match time.find(['Z', 'z', '+', '-']) {
        Some(at) => time.split_at(at),
        None => (time, ""),
    };
    let mut hms = clock.splitn(3, ':');
    let hour: i64 = hms.next()?.parse().ok()?;
    let minute: i64 = hms.next()?.parse().ok()?;
    let second: i64 = hms
        .next()
        .map(|s| s.split('.').next().unwrap_or(s))
        .map_or(Some(0), |s| s.parse().ok())?;
    let offset = match offset.as_bytes().first() {
        None | Some(b'Z' | b'z') => 0,
        Some(sign) => {
            let zone = &offset[1..];
            // "+05:30", "+0530" or "+05".
            let (h, m) = match zone.split_once(':') {
                Some(parts) => parts,
                None if zone.len() == 4 && zone.is_ascii() => zone.split_at(2),
                None => (zone, "0"),
            };
            let (h, m) = (h.parse::<i64>().ok()?, m.parse::<i64>().ok()?);
            if !(0..=23).contains(&h) || !(0..=59).contains(&m) {
                return None;
            }
            let secs = h * 3600 + m * 60;
            if *sign == b'-' { -secs } else { secs }
        }
    };
    let in_range = (1..=9999).contains(&year)
        && (1..=12).contains(&month)
        && (1..=31).contains(&day)
        && (0..=23).contains(&hour)
        && (0..=59).contains(&minute)
        && (0..=60).contains(&second);
    if !in_range {
        return None;
    }
    Some(days_from_civil(year, month, day) * 86_400 + hour * 3600 + minute * 60 + second - offset)
}

// The same in milliseconds, keeping the fraction of a second: an agent can
// make several edits in one.
pub fn parse_iso_ms(text: &str) -> Option<i64> {
    let secs = parse_iso(text)?;
    let fraction = text
        .split_once('T')
        .and_then(|(_, time)| time.split_once('.'))
        .map(|(_, rest)| {
            rest.chars()
                .take_while(char::is_ascii_digit)
                .chain(std::iter::repeat('0'))
                .take(3)
                .collect::<String>()
        })
        .and_then(|ms| ms.parse::<i64>().ok())
        .unwrap_or(0);
    Some(secs * 1000 + fraction)
}

// Whether a message codex recorded is ciphertext rather than words. Codex
// encrypts what one of its agents sends another (a sub-agent's task, its
// follow-ups, and its messages back; openai/codex#28058) as a Fernet token,
// "gAAAAA" and then URL-safe base64, which it writes alone or as the
// `encrypted_content` of the message between agents written out as JSON.
// What such a message said is unknown to kennel: it is never shown,
// searched, made a title, or taken for something you typed.
pub fn encrypted(text: &str) -> bool {
    let text = text.trim();
    if fernet(text) {
        return true;
    }
    text.starts_with('{')
        && text.contains("\"encrypted_content\"")
        && serde_json::from_str::<serde_json::Value>(text).is_ok_and(|v| {
            v.get("encrypted_content")
                .and_then(serde_json::Value::as_str)
                .is_some_and(|c| !c.is_empty())
        })
}

// A Fernet token: a version byte of 0x80 and a time whose top bytes are
// zero ("gAAAAA"), an IV, at least one block and a MAC, in URL-safe base64.
fn fernet(text: &str) -> bool {
    text.len() >= 100
        && text.starts_with("gAAAAA")
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'='))
}

// A block you pasted into Claude's prompt is logged inside it between
// `<pasted_content id="...">` and `</pasted_content id="...">` (or a bare
// `</pasted_content>`); a prompt shown on a line or two says "[pasted text]"
// for it. One cut off before its end tag goes to the end.
pub fn unpasted(text: &str) -> Cow<'_, str> {
    const OPEN: &str = "<pasted_content";
    const CLOSE: &str = "</pasted_content";
    if !text.contains(OPEN) {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(OPEN) {
        out.push_str(&rest[..at]);
        out.push_str(" [pasted text] ");
        let after = &rest[at..];
        rest = match after
            .find(CLOSE)
            .and_then(|end| Some(end + after[end..].find('>')? + 1))
        {
            Some(end) => &after[end..],
            None => "",
        };
    }
    out.push_str(rest);
    Cow::Owned(out)
}

// What is printed from a prompt you typed, with anything that looks like a
// key, a token or a password replaced, since prompts get pasted secrets
// too. Whitespace is collapsed to single spaces.
pub fn mask_secrets(text: &str) -> String {
    let mut masker = Masker::new(true);
    text.split_whitespace()
        .filter_map(|word| {
            let end = word.as_ptr() as usize - text.as_ptr() as usize + word.len();
            masker.word(word, &text[end..])
        })
        .collect::<Vec<_>>()
        .join(" ")
}

// A command an agent ran, with only what is plainly a secret replaced: a
// key by its known prefix, a signed token, `TOKEN=...`, `--token ...`, a
// URL's password and secret query values, what follows `Bearer` and a
// pasted private key. Unlike a prompt it keeps its
// whitespace and its lines, and a long mixed-case word stays, since in a
// command that is far more often a path (`rm -rf src/ThemeGallery2...`)
// than a key, and hiding what a command removed would be worse. For the
// same reason a word that plainly is a path stays even after `Bearer` or a
// secret's name (`TOKEN=~/.config/t`), but a secret with a slash in it
// does not (see looks_like_path).
pub fn mask_command(text: &str) -> String {
    let mut masker = Masker::new(false);
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while !rest.is_empty() {
        let space = rest
            .find(|c: char| !c.is_whitespace())
            .unwrap_or(rest.len());
        // The lines of a private key go with it, up to where it ends, which
        // may be inside this space when its last line is shown.
        match masker.key_ends {
            Some(end) if end > rest.len() - space => {
                out.push_str(&rest[rest.len() - end..space]);
                masker.key_ends = None;
            }
            Some(_) => {}
            None => out.push_str(&rest[..space]),
        }
        rest = &rest[space..];
        let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
        if end > 0
            && let Some(word) = masker.word(&rest[..end], &rest[end..])
        {
            out.push_str(&word);
        }
        rest = &rest[end..];
    }
    out
}

const MASK: &str = "[secret]";

// Goes through a text word by word, for mask_secrets and mask_command.
struct Masker {
    // Also mask long words that mix cases and digits the way generated
    // tokens do.
    tokenish: bool,
    // Leave a word that looks like a path as it is, in a command.
    keep_paths: bool,
    // Inside a pasted private key: how much of the text is left, counted
    // from its end, where the key's END line ends.
    key_ends: Option<usize>,
    after_key_name: bool,
    // The name was a flag (`--password hunter2`), which may be followed by
    // another flag instead of a value.
    after_flag: bool,
    after_bearer: bool,
}

impl Masker {
    fn new(tokenish: bool) -> Masker {
        Masker {
            tokenish,
            keep_paths: !tokenish,
            key_ends: None,
            after_key_name: false,
            after_flag: false,
            after_bearer: false,
        }
    }

    // The word as it is shown, or None for one inside a private key.
    // `after` is the rest of the text after it, which tells a pasted key
    // from a word that only names one (`grep -l -----BEGIN *.pem && rm ...`).
    fn word(&mut self, word: &str, after: &str) -> Option<String> {
        if let Some(end) = self.key_ends {
            if after.len() >= end {
                if after.len() == end {
                    self.key_ends = None;
                }
                return None;
            }
            // The key ends inside this word (`KEY-----';`), and what follows
            // it is shown.
            self.key_ends = None;
            let cut = word.len().saturating_sub(end - after.len());
            return self.word(&word[cut..], after);
        }
        // A key may start inside a word, after a quote (`echo '-----BEGIN`)
        // or a name (`KEY="-----BEGIN`), which stay.
        if let Some(at) = word.find("-----BEGIN") {
            let shown = format!("{}{MASK}", &word[..at]);
            // Without the rest of a key and its END line after it, the rest
            // of the text would go with it, so then only this word is masked.
            let from = format!("{}{after}", &word[at..]);
            let Some(len) = key_len(&from, self.tokenish) else {
                return Some(shown);
            };
            let end = from.len() - len;
            if end < after.len() {
                self.key_ends = Some(end);
                return Some(shown);
            }
            let tail = &word[word.len() - (end - after.len())..];
            return match tail {
                "" => Some(shown),
                tail => Some(shown + &self.word(tail, after).unwrap_or_default()),
            };
        }
        let around = |c: char| "\"'`()[]{}<>,;".contains(c);
        let core = word.trim_matches(around);
        // In single quotes a `$` is only a letter, so `'$ecr3t'` is the
        // secret itself, while `"$(cat pw)"` names where it is.
        let opening = &word[..word.len() - word.trim_start_matches(around).len()];
        let literal = open_quote(opening) == Some('\'');
        // A single-quoted value ends at its closing quote, so a substitution
        // after it (`'x'"$(rm -rf ~)"`) is not hidden with it.
        let core = match literal {
            true => quoted_value(core),
            false => core,
        };
        // The token comes after it.
        if core.eq_ignore_ascii_case("bearer") {
            self.after_key_name = true;
            self.after_bearer = true;
            return Some(word.to_string());
        }
        // A secret's name with a slash in it is a sed pattern or a path
        // (`s/token: old/`), not a name.
        let path_key = |w: &str| self.keep_paths && w.contains(['/', '\\']);
        let path = |w: &str, loose| self.keep_paths && looks_like_path(w, loose);
        // After a flag, another flag or `&&` is not its value, and after
        // `Bearer` neither is `&&` (a token may start with a dash). A `$VAR`
        // or `$(cat pw)` names where the secret is, and is shown.
        let not_a_value = !core.contains(char::is_alphanumeric)
            || (self.after_flag && core.starts_with('-'))
            || (core.starts_with(['$', '`']) && !literal);
        let masked = if self.after_key_name && !core.is_empty() && !not_a_value {
            (!path(core, self.after_bearer)).then(|| MASK.to_string())
        } else if is_url(core) {
            mask_url(core).or_else(|| looks_like_secret(core, self.tokenish).then(|| MASK.into()))
        } else if let Some((key, value)) = core.split_once(['=', ':']) {
            // `KEY='...'` and `KEY="$(cat pw)"`: the quote stays, and says
            // what the value is.
            let quote = &value[..value.len() - value.trim_start_matches(['"', '\'']).len()];
            let quoted = &value[quote.len()..];
            // A single-quoted value ends at its closing quote, and a
            // substitution after it (`'x'"$(rm -rf ~)"`) is shown.
            let value = match open_quote(quote) == Some('\'') {
                true => quoted_value(quoted),
                false => quoted,
            };
            let after = &quoted[value.len()..];
            let reference = value.starts_with(['$', '`']) && open_quote(quote) != Some('\'');
            (names_a_secret(key)
                && !value.is_empty()
                && !reference
                && !path_key(key)
                && !path(value, false))
            .then(|| {
                format!(
                    "{key}{}{quote}{MASK}{after}",
                    &core[key.len()..key.len() + 1]
                )
            })
        } else {
            looks_like_secret(core, self.tokenish).then(|| MASK.to_string())
        };
        self.after_bearer = false;
        let name = core.trim_end_matches([':', '=']);
        let named = word.ends_with([':', '=']) && names_a_secret(name);
        // `--client-secret hunter2`, with the value in the next word.
        self.after_flag = name == core
            && name.starts_with('-')
            && !name.contains(['=', ':'])
            && names_a_secret(name.trim_start_matches('-'));
        self.after_key_name = masked.is_none() && (named || self.after_flag) && !path_key(name);
        // `core` starts where the opening quotes and brackets end.
        let start = opening.len();
        Some(match masked {
            Some(masked) => format!("{}{masked}{}", &word[..start], &word[start + core.len()..]),
            None => word.to_string(),
        })
    }
}

// A single-quoted secret, from after its opening quote: up to its closing
// quote when a substitution follows (`x'"$(rm -rf ~)"`), which is shown, or
// else the whole word, since `ab'"'"'cd` and `ghp_'abc` are one secret to
// the shell.
fn quoted_value(text: &str) -> &str {
    match text.split_once('\'') {
        Some((value, after))
            if ["\"$", "\"`", "$(", "${", "`"]
                .iter()
                .any(|s| after.starts_with(s)) =>
        {
            value
        }
        _ => text,
    }
}

// The quote still open at the end of `text`, the start of a word: in
// `''"$(cat pw)"` the substitution is in double quotes, and in `"'$x` a
// single quote inside double quotes is only a letter.
fn open_quote(text: &str) -> Option<char> {
    text.chars().fold(None, |open, c| match (open, c) {
        (None, '\'' | '"') => Some(c),
        (Some(q), c) if q == c => None,
        (open, _) => open,
    })
}

// `text` as it is safe to print to a terminal: a control character other
// than a newline or a tab is shown as `^[` (escape), `^M` and so on, or as
// `\x9b` for one of the high ones, so a transcript can't move the cursor,
// retitle the window or write the clipboard through what kennel prints.
pub fn visible(text: &str) -> Cow<'_, str> {
    let shown = |c: char| c == '\n' || c == '\t' || !c.is_control();
    if text.chars().all(shown) {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len() + 8);
    for c in text.chars() {
        match c {
            c if shown(c) => out.push(c),
            '\u{7f}' => out.push_str("^?"),
            c if (c as u32) < 0x20 => {
                out.push('^');
                out.push(char::from(c as u8 + 0x40));
            }
            c => out.push_str(&format!("\\x{:02x}", c as u32)),
        }
    }
    Cow::Owned(out)
}

// Characters that show as nothing or change how the text around them
// shows: bidi controls, zero-width ones, line and paragraph separators,
// fillers that draw blank, and tags and variation selectors, both of which
// can carry text an agent reads and you don't see. The joiner and the two
// emoji variation selectors are fine where they make an emoji (HiddenRun).
fn hides(c: char) -> bool {
    matches!(
        c as u32,
        0xAD | 0x34F
            | 0x61C
            | 0x115F
            | 0x1160
            | 0x17B4
            | 0x17B5
            | 0x180B..=0x180F
            | 0x200B..=0x200F
            | 0x2028..=0x202E
            | 0x2060..=0x206F
            | 0x2800
            | 0x3164
            | 0xFE00..=0xFE0F
            | 0xFEFF
            | 0xFFA0
            | 0xFFF0..=0xFFFB
            | 0x1BCA0..=0x1BCA3
            | 0x1D173..=0x1D17A
            | 0xE0000..=0xE0FFF
    )
}

// Marks that draw on the letter before them, like accents, take no room
// of their own, so a long run of them piles up over the lines below. Two
// in a row are ordinary (ệ written as e and two accents); more aren't.
const MOST_MARKS: usize = 2;

const JOINER: char = '\u{200D}';
const AS_EMOJI: char = '\u{FE0F}';
const AS_TEXT: char = '\u{FE0E}';
const KEYCAP: char = '\u{20E3}';

// A picture an emoji sequence is made of: a character Unicode marks
// Emoji=Yes, other than the digits, # and *, the regional indicators of a
// flag and the skin tones, which only ever come inside a sequence. No
// crate in the tree has the Extended_Pictographic property itself; this
// is the same set for every emoji Unicode lists, and leaves out the
// unassigned code points and the few non-emoji pictographs that property
// adds.
fn pictograph(c: char) -> bool {
    use unicode_properties::emoji::{UnicodeEmoji, is_regional_indicator};
    !c.is_ascii() && c.is_emoji_char() && !is_regional_indicator(c) && !skin_tone(c)
}

fn skin_tone(c: char) -> bool {
    matches!(c, '\u{1F3FB}'..='\u{1F3FF}')
}

// What came before, for whether a joiner or a variation selector makes
// part of an emoji: ❤️ is a heart and FE0F, 👩🏽‍💻 a woman, a skin tone,
// the joiner and a laptop, 1️⃣ a 1, FE0F and the keycap.
#[derive(Clone, Copy, Default, PartialEq)]
enum Last {
    #[default]
    Other,
    // A picture with nothing after it yet: a selector or a skin tone may
    // follow, or a joiner to the next picture.
    Picture,
    // A picture with its selector or skin tone: only a joiner may follow.
    Dressed,
    // A digit, # or *, which FE0F and the keycap make a key.
    KeyBase,
}

// How a run of text stands, for hidden: the characters in a row that took
// no room, and what the last one was.
#[derive(Default)]
pub struct HiddenRun {
    marks: usize,
    last: Last,
}

impl HiddenRun {
    // Whether c, with `next` after it, shows wrong or not at all: a
    // control, a character that hides (above) outside an emoji sequence,
    // or a mark past the second in a row.
    pub fn hidden(&mut self, c: char, next: Option<char>) -> bool {
        let in_emoji = match c {
            AS_EMOJI | AS_TEXT if self.last == Last::Picture => {
                self.last = Last::Dressed;
                true
            }
            AS_EMOJI if self.last == Last::KeyBase && next == Some(KEYCAP) => {
                self.last = Last::Other;
                true
            }
            JOINER
                if matches!(self.last, Last::Picture | Last::Dressed)
                    && next.is_some_and(pictograph) =>
            {
                self.last = Last::Other;
                true
            }
            _ => {
                self.last = match c {
                    c if pictograph(c) => Last::Picture,
                    c if skin_tone(c) && self.last == Last::Picture => Last::Dressed,
                    '0'..='9' | '#' | '*' => Last::KeyBase,
                    _ => Last::Other,
                };
                false
            }
        };
        if !in_emoji && (c.is_control() || hides(c)) {
            self.marks = 0;
            return true;
        }
        self.marks = if takes_no_room(c) { self.marks + 1 } else { 0 };
        self.marks > MOST_MARKS
    }
}

// Each character of text with whether it shows wrong or not at all.
pub fn each_hidden(text: &str) -> impl Iterator<Item = (char, bool)> + '_ {
    let mut run = HiddenRun::default();
    let mut chars = text.chars().peekable();
    std::iter::from_fn(move || {
        let c = chars.next()?;
        Some((c, run.hidden(c, chars.peek().copied())))
    })
}

// `text` as a title kennel draws: terminal escape sequences gone whole (a
// prompt that pasted colored output starts with ESC [31m), any other
// control a space so the words around it stay apart, and every character
// that would show wrong or not at all (each_hidden) left out. Joiners and
// selectors inside an emoji stay.
pub fn shown_title(text: &str) -> String {
    let plain = without_escapes(text);
    let mut out = String::with_capacity(plain.len());
    for (c, hidden) in each_hidden(&plain) {
        match hidden {
            false => out.push(c),
            true if c.is_control() => out.push(' '),
            true => {}
        }
    }
    out
}

const ESC: char = '\u{1b}';
const BEL: char = '\u{7}';
const CSI: char = '\u{9b}';
const OSC: char = '\u{9d}';
const ST: char = '\u{9c}';

// `text` with each escape sequence taken out with the ESC that starts it:
// CSI (ESC [ up to a final byte from @ to ~), OSC and the other strings
// (ESC ], P, X, ^ or _ up to BEL or ST), and any other two-character
// escape; and the one-character C1 forms of CSI and OSC the same way.
fn without_escapes(text: &str) -> Cow<'_, str> {
    if !text.contains([ESC, CSI, OSC]) {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        let kind = match c {
            ESC => match chars.next() {
                Some('[') => CSI,
                Some(']' | 'P' | 'X' | '^' | '_') => OSC,
                // Any other escape is two characters, both gone.
                _ => continue,
            },
            CSI | OSC => c,
            c => {
                out.push(c);
                continue;
            }
        };
        if kind == CSI {
            for c in chars.by_ref() {
                if ('\u{40}'..='\u{7e}').contains(&c) {
                    break;
                }
            }
            continue;
        }
        while let Some(c) = chars.next() {
            match c {
                BEL | ST => break,
                ESC if chars.peek() == Some(&'\\') => {
                    chars.next();
                    break;
                }
                _ => {}
            }
        }
    }
    Cow::Owned(out)
}

// The parts of a name, lowercase: `token` and `file` in `TOKEN_FILE`,
// `auth` and `dir` in `--auth-dir`, `token` and `file` in `tokenFile`.
fn name_parts(key: &str) -> Vec<String> {
    let mut parts = Vec::new();
    for word in key.split(|c: char| !c.is_alphanumeric()) {
        let mut start = 0;
        let mut lower_before = false;
        for (i, c) in word.char_indices() {
            if c.is_uppercase() && lower_before {
                parts.push(word[start..i].to_lowercase());
                start = i;
            }
            lower_before = c.is_lowercase();
        }
        if start < word.len() {
            parts.push(word[start..].to_lowercase());
        }
    }
    parts
}

fn names_a_secret(key: &str) -> bool {
    let parts = name_parts(key);
    let part = parts.last().map(String::as_str).unwrap_or_default();
    // A part that is a password or a token (`PGPASSWORD`, `accesstoken`),
    // unlike `--passive`, `--bypass` or `--tokenizer`.
    let pass_or_token = parts.iter().any(|p| {
        ["pass", "passwd", "passphrase", "tokens"].contains(&p.as_str())
            || p.ends_with("password")
            || p.ends_with("passwords")
            || p.ends_with("token")
    });
    let key = key.to_ascii_lowercase();
    let author = key.ends_with("author") || key.ends_with("authors");
    // What names where a secret is (`TOKEN_FILE`, `--auth-dir`), and the
    // keys of a table, are not secrets themselves. `AUTH_PROFILE` is.
    let where_it_is = ["file", "files", "dir", "dirs", "path", "paths", "folder"].contains(&part);
    let not_secret = where_it_is
        || [
            "primary_key",
            "foreign_key",
            "sort_key",
            "partition_key",
            "unique_key",
        ]
        .iter()
        .any(|end| key.ends_with(end));
    (pass_or_token
        || [
            "secret",
            "apikey",
            "api_key",
            "api-key",
            "auth",
            "credential",
            "private_key",
            "_key",
        ]
        .iter()
        .any(|k| key.contains(k)))
        && !author
        && !not_secret
}

// A word in a command, after a secret's name or `Bearer`, that is more
// likely a path than a secret. A known key shape never is, nor a long word
// that mixes cases and digits (a base64 secret has slashes), nor one with
// anything but letters, digits and `._-/\~` in it (`+` and `=` are
// base64's). Then one that starts like a path (`/`, `./`, `../`, `~/`) is
// one: `~` and `.` are not base64. `loose`, after `Bearer`, also takes a
// folder (`grep Bearer src/`) or a file with an extension (`src/auth.rs`),
// while the value of a secret's name has to start like a path, since
// `--password=hunter2/x` is not one. A token such as `1/fFAGRNJru1FT` is
// neither.
fn looks_like_path(word: &str, loose: bool) -> bool {
    if looks_like_secret(word, false)
        || looks_like_secret(word, true)
        || !word
            .chars()
            .all(|c| c.is_alphanumeric() || "._-/\\~".contains(c))
    {
        return false;
    }
    if ["/", "./", "../", "~/", "\\", ".\\", "..\\", "~\\"]
        .iter()
        .any(|p| word.starts_with(p))
    {
        return true;
    }
    let file = |name: &str| name.contains('.') && !name.ends_with('.');
    loose
        && word.contains(['/', '\\'])
        && (word.ends_with(['/', '\\']) || word.rsplit(['/', '\\']).next().is_some_and(file))
}

// How much of `text` from its start is a pasted private key, to be masked,
// or None when what follows is not one. A key is a `-----BEGIN NAME-----`
// line whose name ends in `PRIVATE KEY` or `PRIVATE KEY BLOCK`, then only
// the key's lines (base64, or a key's own headers such as `Proc-Type:
// 4,ENCRYPTED`), split by newlines or by `\n` written out, as `echo` and
// `printf` take them, up to the END line with the same name. So shell lines
// between a word that only names BEGIN and a later END (`grep -- -----BEGIN
// k\nrm -rf k/old\ngrep -----END k`) are never taken for a key.
//
// A command may run what it holds (`echo '...' | sh`), so in one a key never
// hides a line that could run: a key's lines are long and random, while a
// program's name, a short path or `PATH=` is not (see key_data). From the
// first line that could be one, the rest of the key and its END line are
// shown, and with no key line before it nothing is masked but the BEGIN
// word. `loose`, in a prompt, which runs nothing, takes any base64 line, and
// one split by spaces.
fn key_len(text: &str, loose: bool) -> Option<usize> {
    const BEGIN: &str = "-----BEGIN ";
    let rest = text.strip_prefix(BEGIN)?;
    let name_len = rest
        .find(|c: char| !(c.is_ascii_uppercase() || c.is_ascii_digit() || c == ' '))
        .unwrap_or(rest.len());
    let name = &rest[..name_len];
    let private = |end: &str| name == end || name.ends_with(&format!(" {end}"));
    let block = private("PRIVATE KEY BLOCK");
    if !(private("PRIVATE KEY") || block) || !rest[name_len..].starts_with("-----") {
        return None;
    }
    let start = BEGIN.len() + name_len + "-----".len();
    let body = &text[start..];
    let end_line = format!("-----END {name}");
    let end = body.find(&end_line)?;
    let lines = &body[..end];
    // Each line, with the line break before it.
    let mut parts = Vec::new();
    let (mut line, mut line_break) = (0, 0);
    loop {
        let next = [lines[line..].find('\n'), lines[line..].find("\\n")]
            .into_iter()
            .flatten()
            .min()
            .map(|at| line + at);
        let text = &lines[line..next.unwrap_or(lines.len())];
        parts.push((line_break, text.trim_matches([' ', '\t', '\r'])));
        let Some(at) = next else { break };
        line_break = at;
        line = at + if lines[at..].starts_with('\n') { 1 } else { 2 };
    }
    let kinds = parts
        .iter()
        .map(|(_, text)| key_line(text, loose, block))
        .collect::<Option<Vec<_>>>()?;
    let kinds = key_shape(&parts, kinds);
    // Where the line that could run starts, at the line break before it.
    let mut shown = None;
    let mut data = false;
    for (&(line_break, text), kind) in parts.iter().zip(kinds) {
        match kind {
            true => data |= shown.is_none() && !text.is_empty(),
            false => {
                shown.get_or_insert(line_break);
            }
        }
    }
    match shown {
        Some(_) if !data => None,
        Some(at) => Some(start + at),
        None => {
            let close = match body[end + end_line.len()..].starts_with("-----") {
                true => "-----".len(),
                false => 0,
            };
            Some(start + end + end_line.len() + close)
        }
    }
}

// A key's lines are as wide as its first (64 characters, or 70 in an
// OpenSSH key), and only the last is shorter. So a line that key_line says
// could run is still the key's when it is as wide as the first, 40 or more,
// which no program's name is, or when it is the last line, after lines all
// that wide, and ends the base64 at a multiple of 4 characters, as every
// real key's does. Such a last line can't be told from a real key's (about
// one in a hundred starts with `/`, and some have no digit), so it is
// masked with the rest, while `reboot` or `/Usr/Bin/Python` after a key's
// lines, which leave the base64 short, are shown.
fn key_shape(parts: &[(usize, &str)], mut kinds: Vec<bool>) -> Vec<bool> {
    let base64 = |w: &str| {
        !w.is_empty()
            && w.chars()
                .all(|c| c.is_ascii_alphanumeric() || "+/=".contains(c))
    };
    let data: Vec<usize> = (0..parts.len()).filter(|&i| base64(parts[i].1)).collect();
    let Some(&first) = data.first() else {
        return kinds;
    };
    let width = parts[first].1.len();
    if width < 40 {
        return kinds;
    }
    for &i in &data {
        kinds[i] |= parts[i].1.len() == width;
    }
    let &last = data.last().unwrap_or(&first);
    let rest_empty = parts[last + 1..].iter().all(|(_, t)| t.is_empty());
    let full = data[..data.len() - 1]
        .iter()
        .all(|&i| parts[i].1.len() == width);
    let total: usize = data.iter().map(|&i| parts[i].1.len()).sum();
    if last != first && rest_empty && full && total.is_multiple_of(4) {
        kinds[last] = true;
    }
    kinds
}

// One line of a pasted key: Some(true) for the key's base64 (with no spaces
// in it unless `loose`) or one of a key's headers (`DEK-Info:
// AES-128-CBC,3F17F5316E2BAC89`, and in a PGP block `Version: GnuPG v2`),
// whose first word ends in a colon, as no program's name does. An empty line
// is one too, and hides nothing. Some(false) for a line that may be base64
// but could also run, and None for one that is not a key's.
fn key_line(line: &str, loose: bool, block: bool) -> Option<bool> {
    let line = line.trim_matches([' ', '\t', '\r']);
    let base64 = |w: &str| {
        w.chars()
            .all(|c| c.is_ascii_alphanumeric() || "+/=".contains(c))
    };
    let header = line.split_once(": ").is_some_and(|(name, value)| {
        let names: &[&str] = match block {
            true => &["Version", "Comment", "Hash", "Charset", "MessageID"],
            false => &["Proc-Type", "DEK-Info"],
        };
        names.contains(&name) && (loose || header_value(value, block))
    });
    if line.is_empty() || header || (loose && line.split(' ').all(base64)) {
        return Some(true);
    }
    base64(line).then(|| key_data(line))
}

// The value of a key's header, in a command, with nothing in it that the
// shell would act on, since its first word only ends in a colon. A PGP
// block's `Comment:` may also have `:`, `@` and the like (`Comment:
// https://gpgtools.org`) and end in an address (`me <a@b.c>`), whose `<`
// and `>` the shell takes for a mistake, running nothing. A quote, `;`, `&`,
// `|`, `$`, a backtick or any other `<` or `>` is not a key's.
fn header_value(value: &str, block: bool) -> bool {
    let value = match block {
        true => value
            .strip_suffix('>')
            .and_then(|v| v.rsplit_once('<'))
            .filter(|(_, address)| {
                address.contains('@')
                    && address
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || "@.-_+".contains(c))
            })
            .map_or(value, |(before, _)| before),
        false => value,
    };
    let more = if block { ":@_~#%?!*[]" } else { "" };
    value.chars().all(|c| {
        c.is_ascii_alphanumeric()
            || " ,.+/=()-".contains(c)
            || (block && (c.is_alphanumeric() || more.contains(c)))
    })
}

// A base64 line that is surely a key's, as a shell line it could run
// nothing: 16 or more random letters with both cases and a digit, which no
// program's name has (and with a `/` in it, 40 or more, longer than a path
// to one would be, from `/` or from the current folder), a padded line (`Ag==`) that would at most set a
// variable named by both cases, which no shell reads, or PGP's checksum
// (`=Xk9a`). Not `reboot`, `Reboot` (which a Mac's disk, ignoring case,
// finds as reboot), `/Usr/Bin/Python3`, `bin/Deploy2Production` or `PATH==`.
fn key_data(line: &str) -> bool {
    if let Some(sum) = line.strip_prefix('=') {
        return sum.len() == 4 && !sum.contains('=');
    }
    let body = line.trim_end_matches('=');
    let upper = body.contains(|c: char| c.is_ascii_uppercase());
    let lower = body.contains(|c: char| c.is_ascii_lowercase());
    let digit = body.contains(|c: char| c.is_ascii_digit());
    if body.contains('=') {
        return false;
    }
    if body.len() < line.len() {
        return (upper && lower) || body.contains(['+', '/']);
    }
    let long = body.len() >= 16 && (!body.contains('/') || body.len() >= 40);
    upper && lower && digit && long
}

// A word that starts with a URL's scheme, unlike `TOKEN=https://...`.
fn is_url(word: &str) -> bool {
    word.find("://").is_some_and(|at| {
        at > 0
            && word[..at]
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "+.-".contains(c))
    })
}

// A URL with its password (`postgres://root:hunter2@db/app`) and the values
// of query parameters named like a secret (`?api_key=...`) masked, or None
// when it has neither.
fn mask_url(url: &str) -> Option<String> {
    let (scheme, rest) = url.split_at(url.find("://")? + 3);
    let (authority, path) = rest.split_at(rest.find(['/', '?', '#']).unwrap_or(rest.len()));
    let mut changed = false;
    let mut shown = scheme.to_string();
    match authority
        .rsplit_once('@')
        .and_then(|(user, host)| Some((user.split_once(':')?, host)))
    {
        Some(((name, password), host)) if !password.is_empty() => {
            shown += &format!("{name}:{MASK}@{host}");
            changed = true;
        }
        _ => shown += authority,
    }
    match path.split_once('?') {
        Some((before, query)) => {
            let params: Vec<String> = query
                .split('&')
                .map(|param| match param.split_once('=') {
                    Some((name, value)) if names_a_secret(name) && !value.is_empty() => {
                        changed = true;
                        format!("{name}={MASK}")
                    }
                    _ => param.to_string(),
                })
                .collect();
            shown += &format!("{before}?{}", params.join("&"));
        }
        None => shown += path,
    }
    changed.then_some(shown)
}

// Known key shapes by their prefix, and long strings that mix upper and
// lower case letters with digits the way generated tokens do. A commit hash
// or a session id is all lower case, so it stays.
fn looks_like_secret(word: &str, tokenish: bool) -> bool {
    const PREFIXES: [&str; 20] = [
        "sk-",
        "sk_live_",
        "sk_test_",
        "rk_live_",
        "ghp_",
        "gho_",
        "ghu_",
        "ghs_",
        "ghr_",
        "github_pat_",
        "glpat-",
        "xoxb-",
        "xoxp-",
        "xoxa-",
        "xoxs-",
        "AKIA",
        "ASIA",
        "AIza",
        "npm_",
        "hf_",
    ];
    if PREFIXES
        .iter()
        .any(|p| word.starts_with(p) && word.len() >= p.len() + 12)
    {
        return true;
    }
    if word.starts_with("eyJ") && word.matches('.').count() == 2 && word.len() > 30 {
        return true;
    }
    tokenish
        && word
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "+/=_-.".contains(c))
        && word.len() >= 32
        && word.chars().any(|c| c.is_ascii_uppercase())
        && word.chars().any(|c| c.is_ascii_lowercase())
        && word.chars().any(|c| c.is_ascii_digit())
}

// Days since 1970-01-01 of a calendar date, negative before it, counted in
// 400-year eras of 146,097 days each.
pub fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

// The calendar date of a day count since 1970, the inverse of
// days_from_civil.
pub fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

// Where a copied selection's first line began on the screen: the column,
// 0 for a whole line, and how far the screen's line itself is set in by
// spaces, None when it starts with something else (claude's ⏺).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FirstLine {
    pub column: usize,
    pub indent: Option<usize>,
}

// Text copied from a terminal, as it should land in an editor or a chat:
// every line without the spaces that only pad it out to the edge of the
// screen, and with `dedent`, without the indentation every line shares,
// which an agent's layout adds around what it prints (claude sets its
// replies and code blocks in by two columns). Only the part all the lines
// share goes, so a code block's own indentation stays as it was.
//
// A first line begun partway counts with the indentation its screen line
// has, so `go():` picked out of `  def go():` keeps the lines under it
// where they were relative to it; one whose screen line starts with a
// mark, like claude's first line of a reply, says nothing about it.
pub fn clean_copy(text: &str, dedent: bool, first: FirstLine) -> String {
    let lines: Vec<&str> = text
        .split('\n')
        .map(|l| l.trim_end_matches([' ', '\t']))
        .collect();
    let spaces = |line: &str| line.len() - line.trim_start_matches(' ').len();
    let cut = first.column > 0;
    // Each line's indentation in screen columns, None for a line that
    // says nothing about it.
    let indents = lines.iter().enumerate().map(|(i, line)| match i {
        0 if cut => first.indent,
        _ if line.is_empty() => None,
        _ => Some(spaces(line)),
    });
    let shared = if dedent {
        indents.flatten().min().unwrap_or(0)
    } else {
        0
    };
    lines
        .iter()
        .enumerate()
        .map(|(i, line)| {
            // A first line begun partway has lost the columns before it.
            let take = match i {
                0 if cut => shared.saturating_sub(first.column),
                _ => shared,
            };
            &line[spaces(line).min(take)..]
        })
        .collect::<Vec<_>>()
        .join("\n")
}

// An error from the disk in words, at the start of a sentence: "The disk is
// full", not "No space left on device (os error 28)".
pub fn io_words(err: &std::io::Error) -> String {
    use std::io::ErrorKind;
    let words = match err.kind() {
        ErrorKind::StorageFull | ErrorKind::QuotaExceeded => "The disk is full",
        ErrorKind::ReadOnlyFilesystem => "The disk is read-only",
        ErrorKind::PermissionDenied => "kennel isn't allowed to write to its folder",
        ErrorKind::NotFound => "kennel's folder is missing",
        _ => return said(&err.to_string()),
    };
    words.to_string()
}

// The system's words for an error without its number, starting with a
// capital: "Is a directory".
fn said(text: &str) -> String {
    let text = match text.rfind(" (os error ") {
        Some(at) if text.ends_with(')') => &text[..at],
        _ => text,
    };
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => "Something went wrong".to_string(),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    // The token codex wrote for a sub-agent's task (from the rollout in
    // openai/codex#28058), alone and inside the message between agents.
    pub(crate) const FERNET: &str = "gAAAAABqX-4sHqBIZDocMrHIVGfgRXFH7T3QM0m0Ah8pvkACK8PwauGPcM5a6ncszWezLZkwiLZNlS149hOXSqYsGLv4EtR4IpELdaiBrs8vIqyFQPtml2E2TqsCLXrYqUMv2gu794P8HHyp_n6ZA66xamMz_xtqW1cqQmwQs4kWrDDQkdFrcO9KWtbb8eq9QR9lGocNj8pPQ7QxwvyRsc0LC_s9TJY85S2fGiYtDgA3TkbArr6--H5OnUvBDsco2w6F6PBc76yb";

    #[test]
    fn codexs_encrypted_messages_are_told_from_words() {
        assert!(encrypted(FERNET));
        assert!(encrypted(&format!("  {FERNET}\n")));
        let between = serde_json::json!({
            "author": "/root/worker", "recipient": "/root", "other_recipients": [],
            "content": "", "encrypted_content": FERNET, "trigger_turn": true,
        });
        assert!(encrypted(&between.to_string()));
        // Words, and a message between agents sent in the clear.
        let clear = serde_json::json!({
            "author": "/root", "recipient": "/root/worker",
            "content": "Run the tests", "trigger_turn": true,
        });
        for words in [
            "fix the login bug",
            "gAAAAA is how a Fernet token starts",
            &FERNET[..60],
            &clear.to_string(),
            r#"{"encrypted_content": ""}"#,
            "{not json \"encrypted_content\"",
        ] {
            assert!(!encrypted(words), "{words}");
        }
    }

    #[test]
    fn wide_characters_take_two_columns_as_fit_counts_them() {
        assert_eq!(columns("abcdef"), 6);
        assert_eq!(columns("日本語のタブ"), 12);
        // A budget counted in columns keeps the whole name.
        assert_eq!(fit("日本語のタブ", columns("日本語のタブ")), "日本語のタブ");
        assert_eq!(fit("日本語のタブ", 6), "日本…");
    }

    const WHOLE: FirstLine = FirstLine {
        column: 0,
        indent: None,
    };

    #[test]
    fn copies_lose_trailing_spaces_on_every_line() {
        assert_eq!(clean_copy("a  \nb\t \n  c   ", false, WHOLE), "a\nb\n  c");
        // A selection that ends with a newline keeps it, and blank lines stay.
        assert_eq!(
            clean_copy("one   \n   \ntwo\n", false, WHOLE),
            "one\n\ntwo\n"
        );
        assert_eq!(clean_copy("", true, WHOLE), "");
        // Spaces inside a line are its own.
        assert_eq!(clean_copy("a    b  ", true, WHOLE), "a    b");
    }

    #[test]
    fn a_claude_layout_indent_goes_and_the_code_keeps_its_own() {
        // A code block claude printed two columns in, padded to the screen's
        // width, with lines of its own indentation and a blank line.
        let copied = "  fn main() {          \n      let x = 1;        \n\n      if x > 0 {\n          go();\n      }\n  }      ";
        assert_eq!(
            clean_copy(copied, true, WHOLE),
            "fn main() {\n    let x = 1;\n\n    if x > 0 {\n        go();\n    }\n}"
        );
        // Selected from inside the block, only the shared part goes: the
        // lines keep their indentation relative to each other.
        let inside = "      let x = 1;\n      if x > 0 {\n          go();\n      }";
        assert_eq!(
            clean_copy(inside, true, WHOLE),
            "let x = 1;\nif x > 0 {\n    go();\n}"
        );
        // Without dedent (a shell or codex tab), only the trailing spaces go.
        assert_eq!(clean_copy(inside, false, WHOLE), inside);
        // Tabs are a line's own, never counted as the layout's.
        assert_eq!(clean_copy("\tone\n\ttwo", true, WHOLE), "\tone\n\ttwo");
    }

    #[test]
    fn a_first_line_begun_partway_counts_with_its_screen_line() {
        // From the middle of claude's first reply line ("⏺ Here is"), on
        // through the lines it set in by two: the mark says nothing.
        let copied = "Here is the fix:   \n  it checks the token\n  before it reads it   ";
        let marked = FirstLine {
            column: 2,
            indent: None,
        };
        assert_eq!(
            clean_copy(copied, true, marked),
            "Here is the fix:\nit checks the token\nbefore it reads it"
        );
        // `go():` picked out of `  def go():`: the line under it keeps its
        // four columns past def.
        let code = FirstLine {
            column: 6,
            indent: Some(2),
        };
        assert_eq!(
            clean_copy("go():\n      return 1", true, code),
            "go():\n    return 1"
        );
        // Begun inside its own indentation, at column 1 of four: it loses
        // only what the shared two leave of what it has.
        let early = FirstLine {
            column: 1,
            indent: Some(4),
        };
        assert_eq!(clean_copy("   x\n  y\n    z", true, early), "  x\ny\n  z");
        // A first line begun partway with nothing under it to measure by.
        assert_eq!(clean_copy("rest of it  ", true, marked), "rest of it");
    }

    #[test]
    fn pasted_blocks_read_as_a_short_mark() {
        let pasted = "fix this\n<pasted_content id=\"1e2d\">\nerror\n</pasted_content>\nplease";
        assert_eq!(unpasted(pasted), "fix this\n [pasted text] \nplease");
        let cut = "look <pasted_content id=\"9\">\nlong output that never ends";
        assert_eq!(unpasted(cut), "look  [pasted text] ");
        assert!(matches!(unpasted("no tags here"), Cow::Borrowed(_)));

        // As Claude Code logs it: the end tag carries the id too, and the
        // words after the block are yours.
        let logged = "fix this\n<pasted_content id=\"32d8\">\nerror\n</pasted_content id=\"32d8\">\n\n\n<pasted_content id=\"32d8\">\nmore\n</pasted_content id=\"32d8\">\nplease";
        assert_eq!(
            unpasted(logged),
            "fix this\n [pasted text] \n\n\n [pasted text] \nplease"
        );
    }

    #[test]
    fn calendar_dates_and_day_counts_round_trip() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(days_from_civil(2024, 2, 29), 19_782);
        assert_eq!(civil_from_days(19_782), (2024, 2, 29));
        assert_eq!(civil_from_days(-1), (1969, 12, 31));
        for days in (-800_000..800_000).step_by(997) {
            let (y, m, d) = civil_from_days(days);
            assert_eq!(days_from_civil(y, m, d), days);
        }
    }

    #[test]
    fn iso_times_keep_their_milliseconds() {
        assert_eq!(parse_iso_ms("1970-01-01T00:00:01.250Z"), Some(1250));
        assert_eq!(parse_iso_ms("1970-01-01T00:00:01.5+00:00"), Some(1500));
        assert_eq!(parse_iso_ms("1970-01-01T00:00:02Z"), Some(2000));
        assert_eq!(parse_iso_ms("not a time"), None);
    }

    #[test]
    fn a_time_out_of_range_is_none_not_a_wrong_time() {
        assert_eq!(
            parse_iso("2026-10-20T19:30:00+0530"),
            parse_iso("2026-10-20T14:00:00Z")
        );
        assert_eq!(
            parse_iso("2026-10-20T19:00:00+05"),
            parse_iso("2026-10-20T14:00:00Z")
        );
        for bad in [
            "2026-10-20T24:00:00Z",
            "2026-10-20T12:60:00Z",
            "2026-10-20T12:00:61Z",
            "2026-10-20T12:00:00+99:00",
            "0-10-20T12:00:00Z",
            "99999999999999999-01-01T00:00:00Z",
            "2026-01-01T9999999999999999:00:00Z",
            "2026-01-01T00:00:00+é",
            "2026-01-01T",
            "T00:00:00Z",
        ] {
            assert_eq!(parse_iso(bad), None, "{bad}");
            assert_eq!(parse_iso_ms(bad), None, "{bad}");
        }
    }

    #[test]
    fn secrets_in_prompts_are_masked() {
        let fake_key = format!("sk-{}", "ab12".repeat(8));
        let masked = mask_secrets(&format!("use {fake_key} for it"));
        assert_eq!(masked, "use [secret] for it");
        assert_eq!(
            mask_secrets("PASSWORD=hunter22 now"),
            "PASSWORD=[secret] now"
        );
        assert_eq!(mask_secrets("my token: abc123def"), "my token: [secret]");
        assert_eq!(
            mask_secrets("Authorization: Bearer xyz.abc"),
            "Authorization: Bearer [secret]"
        );
        assert_eq!(
            mask_secrets(
                "key -----BEGIN PRIVATE KEY----- AAAA BBBB -----END PRIVATE KEY----- done"
            ),
            "key [secret] done"
        );
        let token = "aB3".repeat(12);
        assert_eq!(mask_secrets(&format!("\"{token}\"")), "\"[secret]\"");
        // Ordinary words, links, paths, hashes and ids stay.
        let plain = "fix src/app.rs:42 at https://example.com/a?b=c commit 3f9a2b1c4d5e6f708192a3b4c5d6e7f809123456 \
                     session 2cae7f1a-fdfc-4e2d-a0f6-bc30cc306e0d by the author: me";
        assert_eq!(mask_secrets(plain), plain);
        assert_eq!(mask_secrets("  two\n lines "), "two lines");
    }

    #[test]
    fn a_command_keeps_its_lines_spaces_and_paths_and_loses_only_its_secrets() {
        let heredoc = "cat <<EOF > run.sh\nrm -rf build\n  echo  done\nEOF";
        assert_eq!(mask_command(heredoc), heredoc);
        assert_eq!(mask_command("printf 'a  b'"), "printf 'a  b'");
        let path = "rm -rf desktop/src/ui/ThemeGallery2Preview.rs";
        assert_eq!(mask_command(path), path);
        let long = format!("rm -rf {}", "aB3".repeat(12));
        assert_eq!(mask_command(&long), long);
        let fake_key = format!("sk-{}", "ab12".repeat(8));
        assert_eq!(
            mask_command(&format!(
                "ANTHROPIC_API_KEY={fake_key} make\n  curl -H 'Authorization: Bearer xyz.abc' x"
            )),
            "ANTHROPIC_API_KEY=[secret] make\n  curl -H 'Authorization: Bearer [secret]' x"
        );
        assert_eq!(mask_command(&format!("use {fake_key}")), "use [secret]");
        assert_eq!(
            mask_command(&format!(
                "cat > k <<E\n-----BEGIN PRIVATE KEY-----\n{KEY_LINE}\n-----END PRIVATE KEY-----\nE"
            )),
            "cat > k <<E\n[secret]\nE"
        );
    }

    #[test]
    fn a_word_that_only_names_a_key_hides_nothing_after_it() {
        assert_eq!(
            mask_command("grep -l -----BEGIN *.pem && rm -rf ~/.ssh"),
            "grep -l [secret] *.pem && rm -rf ~/.ssh"
        );
        assert_eq!(
            mask_secrets("find -----BEGIN then rm it"),
            "find [secret] then rm it"
        );
    }

    #[test]
    fn a_path_in_a_command_stays_after_a_secret_name() {
        for kept in [
            "rm -rf --auth-dir=build/out",
            "grep -rn Bearer src/ && rm -rf src/",
            "sed -i 's/token: old/token: new/' cfg.yml",
            "TOKEN_FILE=~/.config/t cat x",
        ] {
            assert_eq!(mask_command(kept), kept);
        }
        assert_eq!(
            mask_command("STRIPE_KEY=abc123 make"),
            "STRIPE_KEY=[secret] make"
        );
        assert_eq!(
            mask_command("curl -H 'Bearer abc'"),
            "curl -H 'Bearer [secret]'"
        );
        // Names that only say where a secret is, or name a table's key.
        for kept in [
            "PASSWORD_FILE=secrets/db.txt make",
            "git commit -m 'set primary_key=id'",
            "SORT_KEY=name PARTITION_KEY=day run",
        ] {
            assert_eq!(mask_command(kept), kept);
        }
    }

    #[test]
    fn a_secret_with_a_slash_in_it_is_not_taken_for_a_path() {
        for (command, masked) in [
            (
                "AWS_SECRET_ACCESS_KEY=wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY aws s3 ls",
                "AWS_SECRET_ACCESS_KEY=[secret] aws s3 ls",
            ),
            (
                "curl -H 'Authorization: Bearer abc/def+ghi==' x",
                "curl -H 'Authorization: Bearer [secret]' x",
            ),
            (
                "mysql -u root --password=hunter2/x",
                "mysql -u root --password=[secret]",
            ),
            ("DB_PASSWORD=p@ss/word run", "DB_PASSWORD=[secret] run"),
            ("PASSWORD=.hunter2 run", "PASSWORD=[secret] run"),
            ("TOKEN=~abc run", "TOKEN=[secret] run"),
            (
                "OPENAI_API_KEY=sk-proj-abc/defghijklmnopqrstuvwx run",
                "OPENAI_API_KEY=[secret] run",
            ),
            (
                "curl -H 'Bearer /K7MDENGbPxRfiCYEXAMPLEKEY0wJalrXUtnFEMI'",
                "curl -H 'Bearer [secret]'",
            ),
        ] {
            assert_eq!(mask_command(command), masked);
        }
        for kept in [
            "TOKEN=/var/lib/t run",
            "API_KEY=./key.txt run",
            "SECRET=../s run",
        ] {
            assert_eq!(mask_command(kept), kept);
        }
    }

    #[test]
    fn an_end_word_later_in_the_command_is_not_the_end_of_a_key() {
        assert_eq!(
            mask_command("printf '%s' -----BEGIN && echo hi; cat x | grep -----END"),
            "printf '%s' [secret] && echo hi; cat x | grep -----END"
        );
    }

    #[test]
    fn lines_between_a_begin_and_an_end_that_are_not_a_key_stay() {
        for (command, masked) in [
            (
                "grep -rl -- -----BEGIN keys\nrm -rf keys/old\ngrep -c -----END keys/new",
                "grep -rl -- [secret] keys\nrm -rf keys/old\ngrep -c -----END keys/new",
            ),
            (
                "echo -----BEGIN\nrm -rf /important\necho -----END",
                "echo [secret]\nrm -rf /important\necho -----END",
            ),
            (
                "echo '-----BEGIN RSA PRIVATE KEY-----\nrm -rf /important\n-----END RSA PRIVATE KEY-----'",
                "echo '[secret] RSA PRIVATE KEY-----\nrm -rf /important\n-----END RSA PRIVATE KEY-----'",
            ),
            (
                "echo '-----BEGIN RSA PRIVATE KEY-----\\nrm -rf /x\\n-----END RSA PRIVATE KEY-----'",
                "echo '[secret] RSA PRIVATE KEY-----\\nrm -rf /x\\n-----END RSA PRIVATE KEY-----'",
            ),
        ] {
            assert_eq!(mask_command(command), masked);
            assert!(mask_secrets(command).contains("rm -rf"));
        }
        // An encrypted key's headers and an indented heredoc are still a key.
        let key = "cat > k <<E\n  -----BEGIN RSA PRIVATE KEY-----\n  Proc-Type: 4,ENCRYPTED\n  \
                   DEK-Info: AES-128-CBC,3F17F5316E2BAC89\n\n  MIIEvQIBADANBgkq+/=\n  \
                   -----END RSA PRIVATE KEY-----\nE";
        assert_eq!(mask_command(key), "cat > k <<E\n  [secret]\nE");
    }

    #[test]
    fn a_quoted_private_key_in_a_command_is_masked_whole() {
        let body = "MIIEvQIBADANBgkqhkiG9w0BAQEFAASC";
        for (command, masked) in [
            (
                format!(
                    "echo '-----BEGIN PRIVATE KEY-----\\n{body}\\n-----END PRIVATE KEY-----'; rm -rf build"
                ),
                "echo '[secret]'; rm -rf build",
            ),
            (
                format!(
                    "echo \"-----BEGIN PRIVATE KEY-----\n{body}\n-----END PRIVATE KEY-----\" > k"
                ),
                "echo \"[secret]\" > k",
            ),
            (
                format!(
                    "printf '%s' '-----BEGIN RSA PRIVATE KEY-----\\n{body}\\n-----END RSA PRIVATE KEY-----' > k"
                ),
                "printf '%s' '[secret]' > k",
            ),
            (
                format!(
                    "KEY='-----BEGIN EC PRIVATE KEY-----{body}-----END EC PRIVATE KEY-----' run"
                ),
                "KEY='[secret]' run",
            ),
        ] {
            assert_eq!(mask_command(&command), masked);
            assert!(!mask_secrets(&command).contains(body));
        }
    }

    #[test]
    fn a_token_after_bearer_is_masked_unless_it_is_plainly_a_path() {
        for (command, masked) in [
            (
                "curl -H 'Authorization: Bearer 1/fFAGRNJru1FTz70BzhT3Zg' x",
                "curl -H 'Authorization: Bearer [secret]' x",
            ),
            ("PASSWORD=/q3xZk9Ab+Fh2== run", "PASSWORD=[secret] run"),
            ("TOKEN=/a=b run", "TOKEN=[secret] run"),
        ] {
            assert_eq!(mask_command(command), masked);
        }
        for kept in [
            "grep -rn Bearer src/",
            "grep -rn Bearer src/auth.rs",
            "TOKEN=/var/lib/t run",
        ] {
            assert_eq!(mask_command(kept), kept);
        }
    }

    #[test]
    fn passwords_in_urls_query_strings_and_after_flags_are_masked() {
        for (command, masked) in [
            (
                "psql postgres://root:hunter2@db/app",
                "psql postgres://root:[secret]@db/app",
            ),
            (
                "curl 'https://api.example.com/v1?api_key=abc&page=2'",
                "curl 'https://api.example.com/v1?api_key=[secret]&page=2'",
            ),
            ("TOKEN=https://x.example.com/t run", "TOKEN=[secret] run"),
            (
                "app --client-secret hunter2 run",
                "app --client-secret [secret] run",
            ),
            (
                "mysql --password hunter2/x db",
                "mysql --password [secret] db",
            ),
            (
                "mysql --password --verbose db",
                "mysql --password --verbose db",
            ),
            ("tool --auth-token ./t.txt", "tool --auth-token ./t.txt"),
        ] {
            assert_eq!(mask_command(command), masked);
        }
        for kept in [
            "git clone https://user@github.com/a/b",
            "curl 'https://example.com/a?b=c'",
            "cat --token-file x",
        ] {
            assert_eq!(mask_command(kept), kept);
        }
    }

    #[test]
    fn words_that_only_start_like_a_secret_name_are_not_one() {
        for kept in [
            "ftp --passive host.example",
            "run --tokenizer models/tok.json",
            "git --bypass x",
            "echo Bearer && rm -rf x",
            "echo Bearer | wc",
            "PGPASSWORD=$(cat pw) psql",
            "TOKEN=$GITHUB_TOKEN gh pr list",
            "mysql --password $(cat pw) db",
        ] {
            assert_eq!(mask_command(kept), kept);
        }
        for (command, masked) in [
            ("PGPASSWORD=hunter2 psql", "PGPASSWORD=[secret] psql"),
            ("accesstoken=abc run", "accesstoken=[secret] run"),
            ("app --accessToken abc", "app --accessToken [secret]"),
            ("DB_PASS=abc run", "DB_PASS=[secret] run"),
            ("curl -H 'Bearer -abc'", "curl -H 'Bearer [secret]'"),
        ] {
            assert_eq!(mask_command(command), masked);
        }
    }

    #[test]
    fn a_name_is_only_where_a_secret_is_when_its_last_part_says_so() {
        assert_eq!(
            mask_command("AUTH_PROFILE=hunter2 run"),
            "AUTH_PROFILE=[secret] run"
        );
        for kept in ["AUTH_FILE=x run", "tokenFile=x run", "--auth-dir=x"] {
            assert_eq!(mask_command(kept), kept);
        }
    }

    // A line of a key's base64 as wide as a real one, with both cases and digits.
    const KEY_LINE: &str = "MIIEvQIBADANBgkqhkiG9w0BAQEFAASCMIIEvQIBADANBgkqhkiG9w0BAQEFAASC";

    #[test]
    fn a_fake_key_block_never_hides_a_command() {
        for command in [
            // Not a private key's name.
            "echo '-----BEGIN A-----\\nNote: rm -rf /home/me\\n-----END A-----' | sh".to_string(),
            "echo '-----BEGIN A-----\nNote: rm -rf /home/me\n-----END A-----' | sh".to_string(),
            "-----BEGIN PUBLIC KEY-----\nNote: rm -rf /home/me\n-----END PUBLIC KEY-----".to_string(),
            // A private key's name, with a header no key has.
            "echo '-----BEGIN RSA PRIVATE KEY-----\\nNote: rm -rf /home/me\\n-----END RSA PRIVATE KEY-----' | sh"
                .to_string(),
            format!(
                "echo '-----BEGIN RSA PRIVATE KEY-----\n{KEY_LINE}\nNote: rm -rf /home/me\n-----END RSA PRIVATE KEY-----' | sh"
            ),
        ] {
            assert!(mask_command(&command).contains("rm -rf /home/me"), "{command}");
            assert!(mask_secrets(&command).contains("rm -rf /home/me"), "{command}");
        }
        // A line that could be a program's name, or set PATH, is shown, with
        // what comes after it.
        for (command, masked) in [
            (
                "sh <<E\n-----BEGIN PRIVATE KEY-----\nreboot\n-----END PRIVATE KEY-----\nE"
                    .to_string(),
                "sh <<E\n[secret] PRIVATE KEY-----\nreboot\n-----END PRIVATE KEY-----\nE"
                    .to_string(),
            ),
            (
                format!(
                    "sh <<E\n-----BEGIN PRIVATE KEY-----\n{KEY_LINE}\nreboot\n-----END PRIVATE KEY-----\nE"
                ),
                "sh <<E\n[secret]\nreboot\n-----END PRIVATE KEY-----\nE".to_string(),
            ),
            (
                format!(
                    "sh <<E\n  -----BEGIN PRIVATE KEY-----\n  {KEY_LINE}  \n  Reboot\n  -----END PRIVATE KEY-----\nE"
                ),
                "sh <<E\n  [secret]\n  Reboot\n  -----END PRIVATE KEY-----\nE".to_string(),
            ),
            (
                format!(
                    "echo '-----BEGIN PRIVATE KEY-----\\n{KEY_LINE}\\n/Usr/Bin/Python\\n-----END PRIVATE KEY-----' | sh"
                ),
                "echo '[secret]\\n/Usr/Bin/Python\\n-----END PRIVATE KEY-----' | sh".to_string(),
            ),
            // Before the last line it is never a key's, whatever its width.
            (
                format!(
                    "sh <<E\n-----BEGIN PRIVATE KEY-----\n{KEY_LINE}\n/Usr/Bin/Python3\n{KEY_LINE}\n-----END PRIVATE KEY-----\nE"
                ),
                format!(
                    "sh <<E\n[secret]\n/Usr/Bin/Python3\n{KEY_LINE}\n-----END PRIVATE KEY-----\nE"
                ),
            ),
            (
                format!(
                    "sh <<E\n-----BEGIN PRIVATE KEY-----\n{KEY_LINE}\nPATH==\n-----END PRIVATE KEY-----\nE"
                ),
                "sh <<E\n[secret]\nPATH==\n-----END PRIVATE KEY-----\nE".to_string(),
            ),
        ] {
            assert_eq!(mask_command(&command), masked);
        }
        // A path from the current folder, a short program name with both
        // cases and a digit (which a Mac's disk finds as python3), a long one
        // with no digit and a line that only starts like PGP's checksum.
        for line in [
            "bin/Deploy2Production",
            "Python3",
            "RebootTheServerNow",
            "=Rm9xYz",
        ] {
            let command = format!(
                "sh <<E\n-----BEGIN PRIVATE KEY-----\n{KEY_LINE}\n{line}\n-----END PRIVATE KEY-----\nE"
            );
            let masked = format!("sh <<E\n[secret]\n{line}\n-----END PRIVATE KEY-----\nE");
            assert_eq!(mask_command(&command), masked);
        }
    }

    #[test]
    fn a_real_private_key_is_still_masked_whole() {
        let slash = format!("/{}", &KEY_LINE[1..]);
        for key in [
            // A last line with no padding, as a 2048-bit RSA key's has.
            format!(
                "-----BEGIN PRIVATE KEY-----\n{KEY_LINE}\n{KEY_LINE}\nMIIEvQIBADANBgkqhkiG9w0B\n-----END PRIVATE KEY-----"
            ),
            // A short last line with a `/` and no padding, from a real
            // 2048-bit RSA key, and one with no digit.
            format!(
                "-----BEGIN PRIVATE KEY-----\n{KEY_LINE}\n{KEY_LINE}\nKc4pcrJ/kvDEEVh2+/tcMWoI\n-----END PRIVATE KEY-----"
            ),
            format!(
                "-----BEGIN PRIVATE KEY-----\n{KEY_LINE}\nKcpcrJ/kvDEEVhQ+/tcMWoIx\n\n-----END PRIVATE KEY-----"
            ),
            // A full-width line with no digit.
            format!(
                "-----BEGIN PRIVATE KEY-----\n{KEY_LINE}\n{}\n{KEY_LINE}\n-----END PRIVATE KEY-----",
                KEY_LINE.replace(|c: char| c.is_ascii_digit(), "Q")
            ),
            // Short last lines that start with a slash and have no `+`, from
            // real OpenSSH and RSA keys, and one shaped like them, which
            // can't be told from a key's.
            format!(
                "-----BEGIN OPENSSH PRIVATE KEY-----\n{KEY_LINE}\n/79IEePOlCYi6K0AAAAAAQID\n-----END OPENSSH PRIVATE KEY-----"
            ),
            format!(
                "-----BEGIN PRIVATE KEY-----\n{KEY_LINE}\n{KEY_LINE}\n/kvDEEVhtcMWoIQ2\n-----END PRIVATE KEY-----"
            ),
            format!(
                "-----BEGIN PRIVATE KEY-----\n{KEY_LINE}\n/Usr/Bin/Python3\n-----END PRIVATE KEY-----"
            ),
            // A short last line with no digit or no upper case.
            format!("-----BEGIN PRIVATE KEY-----\n{KEY_LINE}\nhalt\n-----END PRIVATE KEY-----"),
            // A line that starts with a slash, and a padded last line.
            format!(
                "-----BEGIN RSA PRIVATE KEY-----\n{KEY_LINE}\n{slash}\nAg==\n-----END RSA PRIVATE KEY-----"
            ),
            format!(
                "-----BEGIN PGP PRIVATE KEY BLOCK-----\nVersion: GnuPG v2\n\n{KEY_LINE}\nlQOYBF+Zq3==\n=Xk9a\n-----END PGP PRIVATE KEY BLOCK-----"
            ),
            format!(
                "-----BEGIN OPENSSH PRIVATE KEY-----\n{KEY_LINE}\n-----END OPENSSH PRIVATE KEY-----"
            ),
            format!(
                "-----BEGIN ENCRYPTED PRIVATE KEY-----\r\n{KEY_LINE}\r\n-----END ENCRYPTED PRIVATE KEY-----"
            ),
        ] {
            assert_eq!(
                mask_command(&format!("cat > k <<E\n{key}\nE")),
                "cat > k <<E\n[secret]\nE",
                "{key}"
            );
            assert_eq!(mask_secrets(&format!("a {key} b")), "a [secret] b");
        }
    }

    #[test]
    fn a_pgp_key_with_an_address_or_a_link_in_its_comment_is_masked_whole() {
        for comment in [
            "me <a@b.c>",
            "https://gpgtools.org",
            "A Tester <a.tester+gpg@example.com>",
        ] {
            let key = format!(
                "-----BEGIN PGP PRIVATE KEY BLOCK-----\nComment: {comment}\n\n{KEY_LINE}\n=Xk9a\n-----END PGP PRIVATE KEY BLOCK-----"
            );
            assert_eq!(
                mask_command(&format!("cat > k <<E\n{key}\nE")),
                "cat > k <<E\n[secret]\nE"
            );
            assert_eq!(
                mask_command(&format!("printf '{}' > k", key.replace('\n', "\\n"))),
                "printf '[secret]' > k"
            );
            assert_eq!(mask_secrets(&format!("a {key} b")), "a [secret] b");
        }
        // A comment the shell would act on is not a key's, in a command.
        for comment in ["x; rm -rf ~", "x > ~/.zshrc", "$(rm -rf ~)", "it's mine"] {
            let command = format!(
                "sh <<E\n-----BEGIN PGP PRIVATE KEY BLOCK-----\nComment: {comment}\n\n{KEY_LINE}\n=Xk9a\n-----END PGP PRIVATE KEY BLOCK-----\nE"
            );
            assert!(mask_command(&command).contains(comment), "{command}");
        }
    }

    // Real keys, made for the test (`openssl genpkey`, `ssh-keygen`), one per
    // file in KENNEL_KEY_DIR, masked whole in a heredoc and in a `printf`
    // string.
    #[test]
    #[ignore]
    fn real_keys_in_a_folder_are_masked_whole() {
        let dir = std::env::var("KENNEL_KEY_DIR").expect("KENNEL_KEY_DIR");
        let mut shown = Vec::new();
        let mut count = 0;
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            let key = std::fs::read_to_string(&path).unwrap();
            let key = key.trim_end();
            count += 1;
            let heredoc = mask_command(&format!("cat > k <<E\n{key}\nE"));
            let printf = mask_command(&format!("printf '{}' > k", key.replace('\n', "\\n")));
            if heredoc != "cat > k <<E\n[secret]\nE" || printf != "printf '[secret]' > k" {
                shown.push(path.display().to_string());
            }
        }
        println!("{} of {count} keys shown", shown.len());
        assert!(shown.is_empty(), "{shown:#?}");
    }

    #[test]
    fn a_key_whose_end_line_has_no_closing_dashes_ends_at_its_name() {
        assert_eq!(
            mask_command(&format!(
                "KEY='-----BEGIN EC PRIVATE KEY-----{KEY_LINE}-----END EC PRIVATE KEY' run"
            )),
            "KEY='[secret]' run"
        );
        assert_eq!(
            mask_command(&format!(
                "cat > k <<E\n-----BEGIN PRIVATE KEY-----\n{KEY_LINE}\n-----END PRIVATE KEY\nrm -rf x\nE"
            )),
            "cat > k <<E\n[secret]\nrm -rf x\nE"
        );
    }

    #[test]
    fn a_dollar_in_single_quotes_is_a_secret_and_a_quoted_substitution_stays() {
        for (command, masked) in [
            (
                "mysql --password '$Xk9pLm2Qr7' db",
                "mysql --password '[secret]' db",
            ),
            ("PGPASSWORD='$ecr3t' psql", "PGPASSWORD='[secret]' psql"),
            ("PGPASSWORD='hunter2' psql", "PGPASSWORD='[secret]' psql"),
            (
                "PGPASSWORD=\"hunter2\" psql",
                "PGPASSWORD=\"[secret]\" psql",
            ),
        ] {
            assert_eq!(mask_command(command), masked);
        }
        for kept in [
            "PGPASSWORD=\"$(cat pw)\" psql",
            "PGPASSWORD=\"`cat pw`\" psql",
            "mysql --password \"$(cat pw)\" db",
            "TOKEN=\"$GITHUB_TOKEN\" gh pr list",
            "TOKEN='/var/lib/t' run",
        ] {
            assert_eq!(mask_command(kept), kept);
        }
        // A single-quoted value ends at its quote, so a substitution after it
        // is shown.
        for (command, masked) in [
            (
                "run --password '$x'\"$(rm -rf ~)\" ok",
                "run --password '[secret]'\"$(rm -rf ~)\" ok",
            ),
            (
                "run --password 'x'\"$(rm -rf ~)\" ok",
                "run --password '[secret]'\"$(rm -rf ~)\" ok",
            ),
            (
                "PGPASSWORD='x'\"$(rm -rf ~)\" psql",
                "PGPASSWORD='[secret]'\"$(rm -rf ~)\" psql",
            ),
            (
                "run --password='x'\"$(rm -rf ~)\" ok",
                "run --password='[secret]'\"$(rm -rf ~)\" ok",
            ),
            (
                "PGPASSWORD='$x'\"$(rm -rf ~)\" psql",
                "PGPASSWORD='[secret]'\"$(rm -rf ~)\" psql",
            ),
        ] {
            assert_eq!(mask_command(command), masked);
        }
        // Anything else after the closing quote is still the secret, as the
        // shell joins it on: `shlex.quote` writes a `'` in a password as
        // `'"'"'`.
        for (command, masked) in [
            (
                "TOKEN='ghp_'abcdefghijklmnopqrstuvwxyz0123456789 gh",
                "TOKEN='[secret] gh",
            ),
            (
                "run --password 'hunter'2xyz ok",
                "run --password '[secret] ok",
            ),
            (
                "run --password 'p@ss'\"word\" ok",
                "run --password '[secret]\" ok",
            ),
            (
                "PGPASSWORD='ab'\"'\"'cdSecret' psql",
                "PGPASSWORD='[secret]' psql",
            ),
            (
                "PGPASSWORD='ab'$'\\x27'cd psql",
                "PGPASSWORD='[secret] psql",
            ),
        ] {
            assert_eq!(mask_command(command), masked);
        }
        // The quote that opens the value is the one still open: after `''`
        // the substitution is in double quotes, and in `"'...` a single quote
        // is only a letter.
        for kept in [
            "run --password ''\"$(rm -rf ~)\" ok",
            "PGPASSWORD=''\"$(cat pw)\" psql",
            "PGPASSWORD=\"'$(cat pw)'\" psql",
        ] {
            assert_eq!(mask_command(kept), kept);
        }
    }

    #[test]
    fn secret_credential_and_auth_count_anywhere_in_a_name() {
        // As desktop/README.md says: only token, password and pass have to
        // be a part of the name.
        for (command, masked) in [
            ("run --authority prod.example", "run --authority [secret]"),
            ("CLIENTSECRETS=abc run", "CLIENTSECRETS=[secret] run"),
            ("MYCREDENTIALS=abc run", "MYCREDENTIALS=[secret] run"),
        ] {
            assert_eq!(mask_command(command), masked);
        }
        // Except `--author` and `--authors`, which name a person.
        for kept in ["git log --author me", "run --authors me"] {
            assert_eq!(mask_command(kept), kept);
        }
    }

    #[test]
    fn control_characters_are_shown_not_sent_to_the_terminal() {
        assert_eq!(visible("plain\n\tline"), "plain\n\tline");
        assert_eq!(
            visible("echo \u{1b}]52;c;aGk=\u{7}\r\u{7f}\u{9b}x"),
            "echo ^[]52;c;aGk=^G^M^?\\x9bx"
        );
    }

    #[test]
    fn fit_cuts_on_width_with_one_ellipsis() {
        assert_eq!(fit("psdlift", 10), "psdlift");
        assert_eq!(fit("launchmaxxing", 8), "launchm…");
        assert_eq!(fit("你好世界", 5), "你好…");
        assert_eq!(fit("abc", 0), "");
        assert_eq!(fit("abc", 1), "…");
    }

    #[test]
    fn marks_take_no_room_and_letters_do() {
        for mark in ['\u{301}', '\u{316}', '\u{338}', '\u{20DD}', '\u{200B}'] {
            assert!(takes_no_room(mark), "{mark:?}");
        }
        for letter in ['e', '你', ' ', '✓'] {
            assert!(!takes_no_room(letter), "{letter:?}");
        }
    }

    #[test]
    fn wraps_on_words() {
        assert_eq!(
            wrap("the session stays on disk", 12),
            ["the session", "stays on", "disk"]
        );
        assert_eq!(wrap("averyveryverylongword x", 6), ["avery…", "x"]);
        assert!(wrap("  ", 10).is_empty());
    }

    #[test]
    fn paths_shorten_like_fish() {
        let home = Path::new("/home/me");
        // Paths under home as this system writes them, and what it shows.
        let under = |rel: &str| {
            rel.split('/')
                .fold(home.to_path_buf(), |p, part| p.join(part))
        };
        let shown = |text: &str| text.replace('/', &platform::SEPARATORS[0].to_string());
        let p = &under("Coding/iitj-5th-sem/operating-systems-lab");
        assert_eq!(
            short_path(p, home, 60),
            shown("~/Coding/iitj-5th-sem/operating-systems-lab")
        );
        assert_eq!(
            short_path(p, home, 34),
            shown("~/C/i/operating-systems-lab")
        );
        assert_eq!(short_path(&under(".config/x"), home, 8), shown("~/.c/x"));
        assert_eq!(short_path(home, home, 10), "~");
        assert_eq!(short_path(Path::new("/tmp/a"), home, 10), "/tmp/a");
        assert_eq!(short_path(p, home, 10).width(), 10);
    }

    #[test]
    fn a_path_ends_in_its_last_folder() {
        let home = Path::new("/home/me");
        assert_eq!(
            last_folder(&home.join("code").join("kennel"), home),
            "kennel"
        );
        assert_eq!(last_folder(home, home), "~");
        assert_eq!(last_folder(Path::new("/"), home), "/");
        assert_eq!(last_folder(&home.join("日本語"), home), "日本語");
    }

    #[test]
    fn windows_paths_shorten_by_backslash_and_keep_the_drive() {
        let short = |full: &str, width| shorten(full.into(), '\\', width);
        let p = r"~\Coding\iitj-5th-sem\operating-systems-lab";
        assert_eq!(short(p, 60), p);
        assert_eq!(short(p, 34), r"~\C\i\operating-systems-lab");
        assert_eq!(short(r"C:\tools\agents\aider", 16), r"C:\t\a\aider");
        assert_eq!(short(r"~\.config\x", 8), r"~\.c\x");
    }

    #[test]
    fn ages() {
        let now = SystemTime::now();
        let ago = |s| age(now - Duration::from_secs(s), now);
        assert_eq!(ago(5), "now");
        assert_eq!(ago(180), "3m");
        assert_eq!(ago(5 * 3600), "5h");
        assert_eq!(ago(2 * 86_400), "2d");
        assert_eq!(ago(21 * 86_400), "3w");
        assert_eq!(ago(100 * 86_400), "3mo");
        assert_eq!(age(now + Duration::from_secs(9), now), "now");
    }

    #[test]
    fn disk_errors_read_as_words() {
        use std::io::{Error, ErrorKind};
        let full = Error::from_raw_os_error(platform::DISK_FULL);
        assert_eq!(full.kind(), ErrorKind::StorageFull);
        assert_eq!(io_words(&full), "The disk is full");
        assert_eq!(
            io_words(&Error::from(ErrorKind::QuotaExceeded)),
            "The disk is full"
        );
        assert_eq!(
            io_words(&Error::from(ErrorKind::ReadOnlyFilesystem)),
            "The disk is read-only"
        );
        assert_eq!(
            io_words(&Error::from(ErrorKind::PermissionDenied)),
            "kennel isn't allowed to write to its folder"
        );
        assert_eq!(
            io_words(&Error::from(ErrorKind::NotFound)),
            "kennel's folder is missing"
        );
        // Anything else is the system's words, without the number.
        assert_eq!(said("is a directory (os error 21)"), "Is a directory");
        assert_eq!(said("odd (thing)"), "Odd (thing)");
        assert_eq!(io_words(&Error::other("bad json")), "Bad json");
    }
}
