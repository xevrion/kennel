//! What a program says in its own words in an OSC 7501 report (the Program
//! Status Protocol, revision 0.4,
//! https://www.superlogical.com/rex/docs/build/program-status): the state
//! and id, which term.rs's ActivityScan keeps, and for a program that waits
//! on you, why (`kind`) and in a line of text (`msg`), which the tab's
//! status then shows.
//!
//! A report's text is untrusted input from a program that controls the
//! screen. A report with a message that isn't single-line UTF-8 base64, or
//! over a limit, is discarded whole, and what is shown has anything that
//! hides or reorders text taken out.

use crate::resume;
use crate::text;

// The whole sequence, from its ESC to its terminator.
pub const LONGEST: usize = 4096;
// The limits of msg and title, as they come (base64) and decoded.
const MSG_ENCODED: usize = 2732;
const MSG_DECODED: usize = 2048;
const TITLE_ENCODED: usize = 256;
const TITLE_DECODED: usize = 192;
// The rest of the limits: a key's name, app, and an id as a whole, in each
// of its segments and in how many levels it goes down.
const KEY_LONGEST: usize = 16;
const APP_LONGEST: usize = 32;
const ID_LONGEST: usize = 128;
const SEGMENT_LONGEST: usize = 32;
const ID_LEVELS: usize = 8;
// The most of a message a status shows, in columns: a tooltip is a line or
// two, and the spec lets a terminal shorten it.
const SHOWN: usize = 200;

// What a blocked program waits for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Permission,
    Question,
    Auth,
}

impl Kind {
    fn of(value: &str) -> Option<Kind> {
        match value {
            "permission" => Some(Kind::Permission),
            "question" => Some(Kind::Question),
            "auth" => Some(Kind::Auth),
            _ => None,
        }
    }
}

// Why a program waits on you, as it said.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Said {
    pub kind: Option<Kind>,
    // One line, with what hides or reorders text taken out.
    pub msg: Option<String>,
}

impl Said {
    // For a status tooltip: "Waiting for permission: Approve edit to
    // main.rs".
    pub fn words(&self) -> String {
        let what = match self.kind {
            Some(Kind::Permission) => "Waiting for permission",
            Some(Kind::Question) => "Waiting for your answer",
            Some(Kind::Auth) => "Waiting for a login",
            None => "Waiting on you",
        };
        match &self.msg {
            Some(msg) => format!("{what}: {msg}"),
            None => what.to_string(),
        }
    }
}

// A report that held up: its state and id as written, and for "blocked" what
// it said about the wait, if anything.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Status {
    pub state: String,
    pub id: String,
    pub said: Option<Said>,
}

// The value of a key; of one that repeats, the last.
fn field<'a>(body: &'a str, key: &str) -> Option<&'a str> {
    (body.split(':'))
        .filter_map(|pair| {
            let (name, value) = pair.split_once('=')?;
            (name.trim() == key).then(|| value.trim())
        })
        .next_back()
}

// Whether `id` is what the spec's grammar allows: segments of 1 to 32 of
// `A-Za-z0-9_.+-`, joined by "/", at most 8 of them and 128 bytes in all.
pub fn id_ok(id: &str) -> bool {
    id.len() <= ID_LONGEST
        && id.split('/').count() <= ID_LEVELS
        && id.split('/').all(|segment| {
            (1..=SEGMENT_LONGEST).contains(&segment.len())
                && segment
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_.+-".contains(&b))
        })
}

// A text value: base64 of UTF-8 without controls, within its limits.
// Err for a report to discard, Ok(None) when there is none.
fn words(body: &str, key: &str, encoded: usize, decoded: usize) -> Result<Option<String>, ()> {
    let Some(value) = field(body, key).filter(|v| !v.is_empty()) else {
        return Ok(None);
    };
    if value.len() > encoded {
        return Err(());
    }
    let text = resume::text(value).ok_or(())?;
    if text.len() > decoded {
        return Err(());
    }
    Ok(Some(text))
}

// One report's body, `length` bytes as a whole sequence. None for one to
// discard whole, before anything is kept: past a limit (the sequence, a key's
// name, app, id, msg or title), a msg or title that doesn't decode or has a
// control character, or an id outside the grammar, which would otherwise be
// read as the root record. What it says of the state is not judged here.
pub fn read(body: &str, length: usize) -> Option<Status> {
    if length > LONGEST {
        return None;
    }
    let mut pairs = body.split(':').filter_map(|pair| pair.split_once('='));
    if pairs.any(|(name, _)| name.trim().len() > KEY_LONGEST) {
        return None;
    }
    // An app outside the character set is none; one past the limit is no
    // report. kennel keeps nothing of it, so only the limit matters.
    if field(body, "app").is_some_and(|app| app.len() > APP_LONGEST) {
        return None;
    }
    if field(body, "id").is_some_and(|id| !id_ok(id)) {
        return None;
    }
    let msg = words(body, "msg", MSG_ENCODED, MSG_DECODED).ok()?;
    words(body, "title", TITLE_ENCODED, TITLE_DECODED).ok()?;
    let state = field(body, "state").unwrap_or_default().to_string();
    let said = (state == "blocked")
        .then(|| {
            let kind = field(body, "kind").and_then(Kind::of);
            let msg = msg
                .map(|msg| text::shown_title(&msg))
                .map(|msg| text::fit(msg.trim(), SHOWN))
                .filter(|msg| !msg.is_empty());
            (kind.is_some() || msg.is_some()).then_some(Said { kind, msg })
        })
        .flatten();
    Some(Status {
        state,
        id: field(body, "id").unwrap_or_default().to_string(),
        said,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    // Standard base64 of text, with padding.
    fn b64(text: &str) -> String {
        let table = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::new();
        for chunk in text.as_bytes().chunks(3) {
            let n = (chunk.iter().enumerate())
                .fold(0u32, |n, (i, b)| n | (u32::from(*b) << (16 - 8 * i)));
            for i in 0..=chunk.len() {
                out.push(table[((n >> (18 - 6 * i)) & 63) as usize] as char);
            }
            out.extend(std::iter::repeat_n('=', 3 - chunk.len()));
        }
        out
    }

    fn read_body(body: &str) -> Option<Status> {
        read(body, body.len() + 8)
    }

    #[test]
    fn a_blocked_report_says_why() {
        let status = read_body(
            "state=blocked:kind=permission:app=terraform:msg=QXBwbHkgMyB0byBhZGQsIDEgdG8gY2hhbmdlLCAwIHRvIGRlc3Ryb3k/",
        )
        .unwrap();
        assert_eq!(status.state, "blocked");
        assert_eq!(status.id, "");
        let said = status.said.unwrap();
        assert_eq!(said.kind, Some(Kind::Permission));
        assert_eq!(
            said.msg.as_deref(),
            Some("Apply 3 to add, 1 to change, 0 to destroy?")
        );
        assert_eq!(
            said.words(),
            "Waiting for permission: Apply 3 to add, 1 to change, 0 to destroy?"
        );
    }

    #[test]
    fn each_kind_has_its_words_and_a_wait_without_either_is_nothing_to_say() {
        let say = |kind: Option<Kind>, msg: Option<&str>| {
            Said {
                kind,
                msg: msg.map(str::to_string),
            }
            .words()
        };
        assert_eq!(say(Some(Kind::Question), None), "Waiting for your answer");
        assert_eq!(say(Some(Kind::Auth), None), "Waiting for a login");
        assert_eq!(say(None, Some("Pick one")), "Waiting on you: Pick one");
        assert_eq!(read_body("state=blocked:app=x").unwrap().said, None);
        // An unknown kind is as if there were none.
        let said = read_body("state=blocked:kind=later:msg=aGk=")
            .unwrap()
            .said
            .unwrap();
        assert_eq!(said.kind, None);
        assert_eq!(said.msg.as_deref(), Some("hi"));
        // The words are for a blocked program only.
        assert_eq!(
            read_body("state=working:kind=auth:msg=aGk=").unwrap().said,
            None
        );
    }

    #[test]
    fn a_report_with_a_bad_message_is_discarded_whole() {
        // Not base64, a newline, a tab, an escape, a C1 control, not UTF-8.
        for msg in ["!!!", "YQpi", "YQli", "G1szMW0=", "wokx", "/w=="] {
            assert_eq!(
                read_body(&format!("state=blocked:msg={msg}")),
                None,
                "{msg}"
            );
        }
        // The same for a title, which is not kept.
        assert_eq!(read_body("state=working:title=YQpi"), None);
        assert!(read_body("state=working:title=VVMgRWFzdA==").is_some());
    }

    #[test]
    fn the_limits_are_checked_before_anything_is_used() {
        let encoded = |n: usize| "QUFB".repeat(n / 4);
        // 2048 decoded bytes is within the limit, 2049 is not.
        let at = |bytes: usize| {
            read(
                &format!("state=blocked:msg={}", b64(&"a".repeat(bytes))),
                100,
            )
        };
        assert!(at(2048).is_some());
        assert_eq!(at(2049), None);
        // Over the encoded size, whatever it decodes to.
        assert_eq!(
            read_body(&format!("state=blocked:msg={}", encoded(2736))),
            None
        );
        assert_eq!(
            read_body(&format!("state=working:title={}", encoded(260))),
            None
        );
        // The whole sequence, from ESC to its terminator.
        assert!(read("state=idle", LONGEST).is_some());
        assert_eq!(read("state=idle", LONGEST + 1), None);
    }

    #[test]
    fn what_hides_or_reorders_text_is_taken_out_and_a_long_line_is_cut() {
        // "go \u{202e}txt.exe" has a right-to-left override.
        let report = |text: &str| {
            read(&format!("state=blocked:msg={}", b64(text)), 100)
                .and_then(|s| s.said)
                .and_then(|s| s.msg)
        };
        assert_eq!(report("go \u{202e}txt.exe").as_deref(), Some("go txt.exe"));
        assert_eq!(report("a\u{200b}b\u{2066}c").as_deref(), Some("abc"));
        assert_eq!(report("\u{202e}\u{200b}"), None);
        assert_eq!(report("   "), None);
        let long = report(&"word ".repeat(100)).unwrap();
        assert!(text::columns(&long) <= SHOWN);
        assert!(long.ends_with('…'));
    }

    #[test]
    fn an_id_has_to_match_the_grammar_and_its_limits_or_the_report_is_ignored() {
        let id = |id: &str| read_body(&format!("state=working:id={id}")).map(|s| s.id);
        for ok in [
            "a",
            "build/test",
            "us-east",
            "a.b+c_d-e",
            "A9/B8/C7",
            &"a".repeat(32),
            "a/b/c/d/e/f/g/h",
        ] {
            assert_eq!(id(ok).as_deref(), Some(ok), "{ok}");
        }
        for bad in [
            "",
            "/",
            "a//b",
            "/a",
            "a/",
            "a b",
            "a=b",
            "é",
            "a*b",
            &"a".repeat(33),
            &"a".repeat(200),
            "a/b/c/d/e/f/g/h/i",
            // 5 segments of 32 and the slashes between them: 164 bytes.
            &vec!["a".repeat(32); 5].join("/"),
        ] {
            assert_eq!(id(bad), None, "{bad}");
        }
        // 128 bytes is the most: three of 32 and one of 29 with 3 slashes.
        let top = [
            "a".repeat(32),
            "a".repeat(32),
            "a".repeat(32),
            "a".repeat(29),
        ]
        .join("/");
        assert_eq!(top.len(), 128);
        assert!(id(&top).is_some());
        assert_eq!(id(&format!("{top}a")), None);
        // A malformed id never falls back to the root record.
        assert_eq!(read_body("state=working:id=a b"), None);
    }

    #[test]
    fn a_key_name_or_app_past_its_limit_discards_the_report() {
        assert!(read_body("state=idle:abcdefghijklmnop=1").is_some());
        assert_eq!(read_body("state=idle:abcdefghijklmnopq=1"), None);
        // A pair with no "=" is malformed, skipped, whatever its length.
        assert!(read_body("state=idle:abcdefghijklmnopqrstuvwxyz").is_some());
        assert!(read_body(&format!("state=idle:app={}", "a".repeat(32))).is_some());
        assert_eq!(
            read_body(&format!("state=idle:app={}", "a".repeat(33))),
            None
        );
        // Outside the character set is no app, not a bad report.
        assert!(read_body("state=idle:app=a/b").is_some());
    }

    #[test]
    fn a_key_that_repeats_takes_its_last_value_and_a_malformed_pair_is_skipped() {
        let status = read_body("state=working:oops:state=blocked:=x:id=a/b:id=c").unwrap();
        assert_eq!(status.state, "blocked");
        assert_eq!(status.id, "c");
        assert_eq!(read_body("state = idle").unwrap().state, "idle");
        assert_eq!(read_body("?").unwrap().state, "");
    }
}
