//! The transcript formats kennel's readers were checked on, and what is said
//! of a session whose records they mostly could not read. Claude Code and
//! Codex don't document their transcripts, and a new release can change
//! them: a reader that only skips what it doesn't know would then answer
//! from the part it still knows, and sound sure. So each reader (edits.rs,
//! share.rs) counts the records it reads and the ones in a shape it doesn't
//! know, and a session from a version outside the range below with too many
//! of those is left unread: why says "unknown" for its lines and the brake
//! has no share for it. The range ships in the build; nothing is looked up.

use crate::provider::Provider;

// The oldest and newest versions (major.minor) whose transcripts are among
// the hand-written fixtures in tests/fixtures/transcripts. The fixture
// tests check that these are the versions there.
pub const CLAUDE: (&str, &str) = ("1.0", "2.1");
pub const CODEX: (&str, &str) = ("0.30", "0.60");

// A session from another version is left unread once at least this many
// of its records, and at least one in this many, are in shapes kennel
// doesn't know. One odd record is a garbled line; a run of them is a new
// format.
const UNKNOWN_LEAST: usize = 2;
const UNKNOWN_ONE_IN: usize = 5;

// What a reader made of the records that matter to it (edits, or token
// counts): how many it read, and how many it found in a shape it doesn't
// know.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Tally {
    pub known: usize,
    pub unknown: usize,
}

impl Tally {
    pub fn add(&mut self, other: Tally) {
        self.known += other.known;
        self.unknown += other.unknown;
    }
}

// A session kennel won't answer for, and why.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Unread {
    pub provider: Provider,
    // The CLI version its transcript names, the newest when it names
    // several (a session resumed after an update).
    pub version: Option<String>,
    pub tally: Tally,
    // What the records were: "edit" or "usage".
    pub what: &'static str,
}

impl Unread {
    // "claude 3.0.1 transcripts aren't fully read yet".
    pub fn message(&self) -> String {
        let agent = self.provider.label();
        match &self.version {
            Some(version) => format!("{agent} {version} transcripts aren't fully read yet"),
            None => format!("{agent} transcripts without a version aren't fully read yet"),
        }
    }

    // "4 of 6 edit records are in a shape kennel doesn't know; it was
    // checked on claude 1.0 to 2.1".
    pub fn detail(&self) -> String {
        let (oldest, newest) = range(self.provider);
        let Tally { known, unknown } = self.tally;
        format!(
            "{unknown} of {} {} records are in a shape kennel doesn't know; it was checked on {} {oldest} to {newest}",
            known + unknown,
            self.what,
            self.provider.label(),
        )
    }
}

fn range(provider: Provider) -> (&'static str, &'static str) {
    match provider {
        Provider::Codex => CODEX,
        _ => CLAUDE,
    }
}

// Whether `version` is in the range kennel was checked on.
pub fn checked(provider: Provider, version: &str) -> bool {
    let (oldest, newest) = range(provider);
    match (
        major_minor(version),
        major_minor(oldest),
        major_minor(newest),
    ) {
        (Some(v), Some(oldest), Some(newest)) => oldest <= v && v <= newest,
        _ => false,
    }
}

// The session's verdict: unread when it is from a version kennel wasn't
// checked on (or names none) and the tally says the format moved.
pub fn unread(
    provider: Provider,
    version: Option<&str>,
    tally: Tally,
    what: &'static str,
) -> Option<Unread> {
    if version.is_some_and(|v| checked(provider, v)) {
        return None;
    }
    let total = tally.known + tally.unknown;
    let many = tally.unknown >= UNKNOWN_LEAST && tally.unknown * UNKNOWN_ONE_IN >= total;
    many.then(|| Unread {
        provider,
        version: version.map(String::from),
        tally,
        what,
    })
}

// "2.1.3" as (2, 1); a suffix after the numbers ("2.1.3-beta") is left out.
pub(crate) fn major_minor(version: &str) -> Option<(u32, u32)> {
    let mut parts = version.trim().split('.');
    let number = |part: Option<&str>| {
        let part = part?;
        let digits = part.bytes().take_while(u8::is_ascii_digit).count();
        part[..digits].parse::<u32>().ok()
    };
    Some((number(parts.next())?, number(parts.next())?))
}

// Where in a record its own fields are: Claude and Codex write them before
// the message, so a key further in belongs to something inside it.
const HEAD: usize = 2048;

// The version a record names in its own `key` (`"version":"` for Claude,
// `"cli_version":"` for Codex), found without parsing the record. One
// inside a string has its quotes escaped, so it is never taken for it.
pub(crate) fn version_in(line: &[u8], key: &[u8]) -> Option<String> {
    // Codex's session record is one a session, and its instructions can
    // come before the version: all of it is looked through.
    let head = match key {
        CODEX_KEY => line,
        _ => &line[..line.len().min(HEAD)],
    };
    let at = memchr::memmem::find(head, key)? + key.len();
    let end = memchr::memchr(b'"', &line[at..])?;
    let version = std::str::from_utf8(&line[at..at + end]).ok()?;
    let sane = !version.is_empty()
        && version.len() <= 32
        && version
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".-+_".contains(&b));
    sane.then(|| version.to_string())
}

pub(crate) const CLAUDE_KEY: &[u8] = br#""version":""#;
pub(crate) const CODEX_KEY: &[u8] = br#""cli_version":""#;

#[cfg(test)]
mod tests {
    use super::*;

    fn tally(known: usize, unknown: usize) -> Tally {
        Tally { known, unknown }
    }

    #[test]
    fn a_version_kennel_was_checked_on_is_always_read() {
        assert!(checked(Provider::Claude, "2.1.3"));
        assert!(checked(Provider::Claude, "1.0.40"));
        assert!(checked(Provider::Claude, "2.1.99-beta"));
        assert!(!checked(Provider::Claude, "2.2.0"));
        assert!(!checked(Provider::Claude, "0.9.1"));
        assert!(checked(Provider::Codex, "0.45.2"));
        assert!(!checked(Provider::Codex, "0.61.0"));
        assert!(!checked(Provider::Codex, "not a version"));
        let mostly_unknown = tally(1, 9);
        assert_eq!(
            unread(Provider::Claude, Some("2.1.3"), mostly_unknown, "edit"),
            None
        );
    }

    #[test]
    fn a_newer_version_is_unread_only_when_many_records_are_unknown() {
        let newer = Some("3.0.1");
        assert_eq!(unread(Provider::Claude, newer, tally(40, 0), "edit"), None);
        // One odd record is a garbled line, not a new format.
        assert_eq!(unread(Provider::Claude, newer, tally(1, 1), "edit"), None);
        // Two in fifty is too few to say the format moved.
        assert_eq!(unread(Provider::Claude, newer, tally(48, 2), "edit"), None);
        let gone = unread(Provider::Claude, newer, tally(6, 4), "edit").unwrap();
        assert_eq!(
            gone.message(),
            "claude 3.0.1 transcripts aren't fully read yet"
        );
        assert_eq!(
            gone.detail(),
            "4 of 10 edit records are in a shape kennel doesn't know; it was checked on claude 1.0 to 2.1"
        );
        let nameless = unread(Provider::Codex, None, tally(0, 3), "usage").unwrap();
        assert_eq!(
            nameless.message(),
            "codex transcripts without a version aren't fully read yet"
        );
    }

    #[test]
    fn a_records_version_is_its_own_not_one_inside_it() {
        let line = br#"{"cwd":"/p","version":"2.1.3","type":"user","message":{}}"#;
        assert_eq!(version_in(line, CLAUDE_KEY).as_deref(), Some("2.1.3"));
        let quoted = br#"{"type":"user","message":{"content":"say \"version\":\"9\""}}"#;
        assert_eq!(version_in(quoted, CLAUDE_KEY), None);
        let codex = br#"{"type":"session_meta","payload":{"id":"x","cli_version":"0.60.0"}}"#;
        assert_eq!(version_in(codex, CODEX_KEY).as_deref(), Some("0.60.0"));
        let odd = br#"{"version":"<script>"}"#;
        assert_eq!(version_in(odd, CLAUDE_KEY), None);
        let mut far = br#"{"message":""#.to_vec();
        far.extend(vec![b'x'; HEAD]);
        far.extend(br#"","version":"9.9.9"}"#);
        assert_eq!(version_in(&far, CLAUDE_KEY), None);
    }
}
