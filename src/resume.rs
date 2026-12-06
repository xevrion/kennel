//! The terminal side of the Program Resume Protocol (OSC 7577, revision 0.6,
//! https://www.superlogical.com/rex/docs/build/program-resume): a program
//! tells its terminal the command that brings it back, kennel keeps it with
//! the tab, and starts it again when it starts that tab.
//!
//! Everything here is plain logic over text, so the tests can play the
//! spec's own example reports and its table of invalid ones. term.rs finds
//! the reports in a tab's output, the desktop app checks the owning process
//! (which needs the system) and keeps the records, and launch.rs starts a
//! record.
//!
//! The words the spec uses: a report is one sequence a program sent, a
//! record what kennel keeps because of it. A report is ignored when it has
//! no effect at all (it fails the mac or the time, or is out of order), and
//! rejected when kennel has verified it and does not accept it, which also
//! removes the records of its owner.

use std::fmt;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::platform;

// What the first process of every tab finds in its environment.
pub const TOKEN_VAR: &str = "OSC7577_TOKEN";

// The start of a report, up to its body.
pub const OSC: &[u8] = b"\x1b]7577;";

// The most the whole sequence may hold, from its ESC to its terminator, and
// the most elements of argv. The spec asks for 2048 bytes and 64 elements at
// least; a report over either is ignored, since it can't be checked whole.
pub const LONGEST: usize = 4096;
pub const MOST_ARGV: usize = 128;

// How far a report's time may be from the clock's, in seconds.
pub const WINDOW: u64 = 60;

// 32 characters of 6 bits each: 192 bits, well over the 128 the spec wants.
const TOKEN_LEN: usize = 32;
const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789_-";

// The keys kennel implements, which `need` may name.
const KEYS: [&str; 7] = ["pid", "time", "argv", "cwd", "clear", "need", "mac"];

// How many programs' last report times kennel remembers for one tab, and
// how many owners' records it keeps. A tab has a few programs at a time.
const MOST_PIDS: usize = 64;
const MOST_OWNERS: usize = 16;

// A tab's token, which proves a report came from a program that was started
// in the tab and not from text that was only printed there. It is set in the
// environment of the tab's first process and held here for the mac, and
// never stored, logged or shown.
#[derive(Clone, PartialEq, Eq)]
pub struct Token(String);

impl Token {
    // A new one from the system's random source, or None when it gives
    // none, and then the tab has no token: a weak one is worse than none.
    pub fn generate() -> Option<Token> {
        let mut bytes = [0u8; TOKEN_LEN];
        getrandom::fill(&mut bytes).ok()?;
        // 64 divides 256, so every character is as likely as the others.
        let chars = bytes.iter().map(|b| ALPHABET[usize::from(b & 63)] as char);
        Some(Token(chars.collect()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Token {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Token(..)")
    }
}

// The SHA-256 of the body before ":mac=", a ":" and the token, as 64
// lowercase hex characters. A plain hash, not an HMAC, as the spec says.
pub fn mac(before: &str, token: &str) -> String {
    let mut hash = Sha256::new();
    hash.update(before.as_bytes());
    hash.update(b":");
    hash.update(token.as_bytes());
    hash.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

// Seconds since the epoch on this machine's clock, which the program that
// reports reads too.
pub fn unix_now() -> u64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

// What a report asks for, once it is accepted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    pub pid: u32,
    pub time: u64,
    pub what: What,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum What {
    Run(Record),
    Clear,
}

// How to start the program again: what tabs.json keeps for a tab, and may
// hold arguments (PRIVACY.md). argv's first element is the program, a bare
// name looked up on PATH or an absolute path; cwd is where it ran, when it
// said so.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Record {
    pub argv: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<PathBuf>,
    // Where the system said the program was when its report was accepted,
    // which the spec offers for a report with no cwd. Unlike cwd the program
    // never said it matters, so a folder that is gone only means the tab's
    // own folder is used.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seen_cwd: Option<PathBuf>,
}

impl Record {
    // What a report must hold, checked again on a record read from a file:
    // tabs.json can be edited by hand, and a record is run later.
    pub fn usable(&self) -> bool {
        let path = |c: &PathBuf| c.to_str().is_some_and(path_ok);
        !self.argv.is_empty()
            && self.argv.len() <= MOST_ARGV
            && command_ok(&self.argv[0])
            && self.argv.iter().all(|a| no_controls(a))
            && self.cwd.as_ref().is_none_or(path)
            && self.seen_cwd.as_ref().is_none_or(path)
    }

    pub fn program(&self) -> &str {
        self.argv.first().map_or("", String::as_str)
    }

    // The record with where the system saw the program, which counts only
    // when the report named no folder of its own and the folder is a path a
    // record may hold (one tabs.json would load again).
    pub fn seen_in(mut self, cwd: Option<PathBuf>) -> Record {
        self.seen_cwd = match self.cwd {
            None => cwd.filter(|c| c.to_str().is_some_and(path_ok)),
            Some(_) => None,
        };
        self
    }

    // Only the commands described below are started by themselves.
    pub fn trusted(&self) -> bool {
        trusted(&self.argv, platform::find_program, &install_folders())
    }
}

// The programs kennel brings back without asking, and nothing else. A
// record is a command kennel runs later without you typing it, so the
// program has to be one that starts in a state you can read and quit from
// (editors, viewers, a git client, and agent CLIs, which resume a session or
// a saved file their own program wrote), and so has what it is told to do:
// see `arguments`. A shell, ssh, sudo, env, docker, a script runner or
// anything else that takes another program or a login as its argument is
// not, since whatever reported it could have named anything. Others are
// stored and never run.
pub const TRUSTED: &[&str] = &[
    "pi", "nvim", "vim", "hx", "lazygit", "htop", "btop", "opencode", "crush", "gemini", "codex",
    "claude",
];

// Where a program named by an absolute path may live: the folders system
// packages and the usual tools put theirs in. Anyone who can write a file
// called nvim into a folder of their own could otherwise report it.
fn install_folders() -> Vec<PathBuf> {
    let home = platform::home_dir();
    let mut folders: Vec<PathBuf> = [
        "/usr/bin",
        "/usr/local/bin",
        "/opt/homebrew/bin",
        "/home/linuxbrew/.linuxbrew/bin",
        "/run/current-system/sw/bin",
    ]
    .map(PathBuf::from)
    .to_vec();
    folders.push(home.join(".cargo").join("bin"));
    folders.push(home.join(".nix-profile").join("bin"));
    folders
}

// Whether kennel may start `argv` itself: a program on TRUSTED, given only
// the arguments `arguments` allows, and, when it is named by a path, that
// path is the very file the bare name finds on PATH (`find`) or sits directly
// in one of `folders`. A report that fails any of it is kept and never run.
pub fn trusted(
    argv: &[String],
    find: impl Fn(&str) -> Option<PathBuf>,
    folders: &[PathBuf],
) -> bool {
    let Some((program, args)) = argv.split_first() else {
        return false;
    };
    let name = program
        .rsplit(platform::SEPARATORS)
        .next()
        .unwrap_or(program);
    // Only a system with executable suffixes (Windows) has one to take off.
    let name = match platform::HOOK_EXTENSION {
        "" => name,
        suffix => name.strip_suffix(suffix).unwrap_or(name),
    };
    if !TRUSTED.contains(&name) || !arguments(name, args) {
        return false;
    }
    if !platform::absolute_text(program) {
        // A bare name only: a relative path would be whatever is there.
        return !program.contains(platform::SEPARATORS);
    }
    let path = Path::new(program);
    path.parent()
        .is_some_and(|dir| folders.iter().any(|f| f == dir))
        || find(name).is_some_and(|found| platform::canonical(&found) == platform::canonical(path))
}

// What each trusted program may be told: nothing, or the one way it picks up
// what it was doing, which is what its report is for. A flag that runs a
// command (`nvim -c`, `+cmd`, `-u`, `--cmd`, `-s`, `codex -c`) is none of
// them. A session file is vimscript, so `-S` still runs what is in the file;
// that is what resuming Neovim is.
fn arguments(name: &str, args: &[String]) -> bool {
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match (name, args.as_slice()) {
        (_, []) => true,
        ("nvim" | "vim", ["-S", file]) => platform::absolute_text(file),
        ("claude", ["--resume" | "-r", id]) => session_id(id),
        ("codex", ["resume", id]) => session_id(id),
        ("gemini", ["--resume", id]) => session_id(id),
        ("pi" | "opencode" | "crush", ["--session", id]) => session_id(id),
        _ => false,
    }
}

// A session's name as the agents write it, a uuid or a short id: letters,
// digits, "_" and "-", not starting with "-", which would be an option.
fn session_id(text: &str) -> bool {
    text.len() <= 128
        && text.starts_with(|c: char| c.is_ascii_alphanumeric())
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

// A control character in the sense of the spec: U+0000 to U+001F, U+007F
// and U+0080 to U+009F.
fn no_controls(text: &str) -> bool {
    !text.chars().any(char::is_control)
}

fn path_ok(text: &str) -> bool {
    !text.is_empty() && platform::absolute_text(text) && no_controls(text)
}

// An absolute path, or a bare command name: no slash, no backslash, no
// drive letter and not starting with "-", which a program would read as an
// option. Relative paths are not allowed.
fn command_ok(text: &str) -> bool {
    if text.is_empty() || !no_controls(text) {
        return false;
    }
    if platform::absolute_text(text) {
        return true;
    }
    let drive = matches!(text.as_bytes(), [d, b':', ..] if d.is_ascii_alphabetic());
    !text.contains(['/', '\\']) && !drive && !text.starts_with('-')
}

// Standard base64 of bytes. Padding is optional, but when it is there it
// has to be the right amount, and the bits that are left over are zero.
fn base64(text: &str) -> Option<Vec<u8>> {
    let data = text.trim_end_matches('=');
    let padding = text.len() - data.len();
    let want = match data.len() % 4 {
        0 => 0,
        2 => 2,
        3 => 1,
        _ => return None,
    };
    if padding != 0 && padding != want {
        return None;
    }
    let mut out = Vec::with_capacity(data.len() / 4 * 3 + 2);
    let (mut bits, mut have) = (0u32, 0u32);
    for c in data.bytes() {
        let six = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        bits = (bits << 6) | u32::from(six);
        have += 6;
        if have >= 8 {
            have -= 8;
            out.push((bits >> have) as u8);
            bits &= (1 << have) - 1;
        }
    }
    (bits == 0).then_some(out)
}

// UTF-8 text without control characters, from base64: how both OSC 7577 and
// 7501 write a free-form value.
pub fn text(encoded: &str) -> Option<String> {
    let text = String::from_utf8(base64(encoded)?).ok()?;
    no_controls(&text).then_some(text)
}

// A decimal number without a sign or leading zeros, as pid and time are
// written.
fn number(value: &str) -> Option<u64> {
    let first = value.bytes().next()?;
    if !(b'1'..=b'9').contains(&first) || !value.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    value.parse().ok()
}

fn value_of<'a>(pairs: &'a str, key: &str) -> Option<&'a str> {
    pairs
        .split(':')
        .find_map(|pair| pair.strip_prefix(key)?.strip_prefix('='))
}

// What a report's body came to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Read {
    // No effect at all.
    Ignored,
    // Verified and not accepted: its owner's records go. The owner is None
    // when the report named no usable pid. The time is the report's.
    Rejected(Option<u32>, u64),
    Accepted(Report),
}

// The body of one OSC 7577 report, read in the order the spec gives: the mac
// over the bytes as they came, then the time against the clock `now` (in
// seconds since the epoch), and only then every other key, strictly.
pub fn read(body: &str, token: &str, now: u64) -> Read {
    let Some(pairs) = verified(body, token) else {
        return Read::Ignored;
    };
    let Some(time) = value_of(pairs, "time").and_then(number) else {
        return Read::Ignored;
    };
    if time.abs_diff(now) > WINDOW {
        return Read::Ignored;
    }
    let owner = value_of(pairs, "pid")
        .and_then(number)
        .and_then(|pid| u32::try_from(pid).ok());
    match strict(pairs, time) {
        Some(report) => Read::Accepted(report),
        None => Read::Rejected(owner, time),
    }
}

// The keys before the final ":mac=", when that is a lowercase SHA-256 in hex
// of them and the token.
fn verified<'a>(body: &'a str, token: &str) -> Option<&'a str> {
    let at = body.len().checked_sub(":mac=".len() + 64)?;
    let (pairs, last) = (body.get(..at)?, body.get(at..)?);
    let hex = last.strip_prefix(":mac=")?;
    let lower = hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
    (lower && same(&mac(pairs, token), hex)).then_some(pairs)
}

// Whether two hashes are the same, in the same time wherever they differ.
fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0, |d, (x, y)| d | (x ^ y)) == 0
}

// Every key of a report whose mac and time held, or None for a report to
// reject: a pair that is malformed, a key twice, a value that doesn't fit
// its key, a missing key, base64 that doesn't decode, text that isn't UTF-8
// or has a control character. Unknown keys are ignored, unless `need` names
// one.
fn strict(pairs: &str, time: u64) -> Option<Report> {
    let mut seen: Vec<(&str, &str)> = Vec::new();
    for pair in pairs.split(':') {
        let (key, value) = pair.split_once('=')?;
        let key_ok = !key.is_empty() && key.bytes().all(|b| b.is_ascii_lowercase());
        let value_ok = value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_.,+/=-".contains(&b));
        // The mac is the last key and not one of these.
        if !key_ok || !value_ok || key == "mac" || seen.iter().any(|(k, _)| *k == key) {
            return None;
        }
        seen.push((key, value));
    }
    let get = |key: &str| seen.iter().find(|(k, _)| *k == key).map(|(_, v)| *v);
    let pid = u32::try_from(get("pid").and_then(number)?).ok()?;
    if get("time").and_then(number) != Some(time) {
        return None;
    }
    if let Some(need) = get("need")
        && !need.split(',').all(|key| KEYS.contains(&key))
    {
        return None;
    }
    let what = match (get("argv"), get("clear")) {
        (Some(argv), None) => {
            let elements: Vec<&str> = argv.split(',').collect();
            if elements.len() > MOST_ARGV {
                return None;
            }
            let argv = elements.into_iter().map(text).collect::<Option<Vec<_>>>()?;
            if !command_ok(argv.first()?) {
                return None;
            }
            let cwd = match get("cwd") {
                Some(cwd) => Some(PathBuf::from(text(cwd).filter(|c| path_ok(c))?)),
                None => None,
            };
            What::Run(Record {
                argv,
                cwd,
                seen_cwd: None,
            })
        }
        (None, Some("1")) => What::Clear,
        _ => return None,
    };
    Some(Report { pid, time, what })
}

// What a tab does about a report that wasn't ignored.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    // Keep this for the owner, once its process is checked.
    Set { pid: u32, record: Record },
    Clear { pid: u32 },
    // Remove the owner's records. A report with no owner has none to remove.
    Reject { pid: Option<u32> },
}

// A tab's reports over time: the time of the last one accepted for each
// owner, since a report that comes after a later one is ignored. The
// terminal's sequences are strictly ordered, so an old report can only be a
// replayed one.
#[derive(Default)]
pub struct Reports {
    last: Vec<(u32, u64)>,
}

impl Reports {
    pub fn judge(&mut self, body: &str, token: &str, now: u64) -> Option<Verdict> {
        match read(body, token, now) {
            Read::Ignored => None,
            Read::Rejected(owner, time) => (owner.is_none_or(|pid| !self.stale(pid, time)))
                .then_some(Verdict::Reject { pid: owner }),
            Read::Accepted(Report { pid, time, what }) => {
                if self.stale(pid, time) {
                    return None;
                }
                self.last.retain(|(p, _)| *p != pid);
                self.last.push((pid, time));
                if self.last.len() > MOST_PIDS {
                    self.last.remove(0);
                }
                Some(match what {
                    What::Run(record) => Verdict::Set { pid, record },
                    What::Clear => Verdict::Clear { pid },
                })
            }
        }
    }

    fn stale(&self, pid: u32, time: u64) -> bool {
        self.last.iter().any(|&(p, at)| p == pid && time < at)
    }
}

// What a tab holds for the programs that reported, each with how far its
// owner is below the tab's first process.
#[derive(Debug, Default)]
pub struct Records {
    list: Vec<(u32, usize, Record)>,
}

impl Records {
    pub fn set(&mut self, pid: u32, depth: usize, record: Record) {
        self.list.retain(|(p, ..)| *p != pid);
        self.list.push((pid, depth, record));
        if self.list.len() > MOST_OWNERS {
            self.list.remove(0);
        }
    }

    // Whether the owner had a record.
    pub fn remove(&mut self, pid: u32) -> bool {
        let before = self.list.len();
        self.list.retain(|(p, ..)| *p != pid);
        self.list.len() != before
    }

    // The one a restart runs. A program that reports is expected to bring
    // back what it started, so the record of the owner nearest the tab's
    // first process wins over a descendant's, and the latest among equals.
    pub fn chosen(&self) -> Option<&Record> {
        (self.list.iter().rev())
            .min_by_key(|(_, depth, _)| *depth)
            .map(|(.., record)| record)
    }
}

// How many steps up from `pid` lead to `root`, the tab's first process: 0
// for the process itself, None when `pid` isn't alive or isn't below it.
// `parent` is each live process's parent.
pub fn depth(root: u32, pid: u32, parent: impl Fn(u32) -> Option<u32>) -> Option<usize> {
    parent(pid)?;
    let mut at = pid;
    for steps in 0..=512 {
        if at == root {
            return Some(steps);
        }
        at = parent(at).filter(|&p| p != 0)?;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    // The spec's examples use this token, and their macs are real.
    const TOKEN: &str = "dummy-token-replace-me";
    const NOW: u64 = 1_795_543_200;

    const NVIM: &str = "pid=74877:time=1795543200:argv=bnZpbQ==,LVM=,L2hvbWUvdXNlci8ubG9jYWwvc3RhdGUvbnZpbS9zZXNzaW9ucy84ZjJjMWQudmlt:mac=9dbb99bfb856749a87563839d7ce9062818d78cf25909db93f309e0cd3b1909b";
    const CLEAR: &str = "pid=74877:time=1795543200:clear=1:mac=c30603369f98fef581a4098be889175b0c74f0641e49f8b25f4326cb38f97c93";
    const LAZYGIT: &str = "pid=74877:time=1795543200:argv=bGF6eWdpdA==:cwd=L2hvbWUvdXNlci9zcmMvcHJvamVjdA==:mac=35cb909805c380336efd3689a125acc774a9dec8422a1d21492ebec06ca758e1";
    const WRAP: &str = "pid=90412:time=1795543200:argv=cmVzdW1lLXdyYXA=,c3No,ZGV2Ym94:mac=e76149d0ba54a83570ffab0583867dacdfa23928ba9d18604f0badea88b62b65";

    fn strings(words: &[&str]) -> Vec<String> {
        words.iter().map(|w| w.to_string()).collect()
    }

    // A body signed with the token, as a program that knows it would send.
    fn signed(pairs: &str) -> String {
        format!("{pairs}:mac={}", mac(pairs, TOKEN))
    }

    fn accepted(body: &str) -> Report {
        match read(body, TOKEN, NOW) {
            Read::Accepted(report) => report,
            other => panic!("{body} came to {other:?}"),
        }
    }

    fn base64_of(text: &str) -> String {
        let table = ALPHABET_STD.as_bytes();
        let bytes = text.as_bytes();
        let mut out = String::new();
        for chunk in bytes.chunks(3) {
            let n = chunk
                .iter()
                .enumerate()
                .fold(0u32, |n, (i, b)| n | (u32::from(*b) << (16 - 8 * i)));
            for i in 0..=chunk.len() {
                out.push(table[((n >> (18 - 6 * i)) & 63) as usize] as char);
            }
            out.extend(std::iter::repeat_n('=', 3 - chunk.len()));
        }
        out
    }

    const ALPHABET_STD: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

    // The table of invalid reports: T is the clock's time and M the right
    // mac of the keys before it.
    #[test]
    fn the_spec_table_of_invalid_reports() {
        let t = NOW;
        let ignored = |body: String| assert_eq!(read(&body, TOKEN, NOW), Read::Ignored, "{body}");
        let rejected = |pairs: String| {
            assert_eq!(
                read(&signed(&pairs), TOKEN, NOW),
                Read::Rejected(Some(74877), t),
                "{pairs}"
            )
        };
        // The mac does not match.
        ignored(format!(
            "pid=74877:time={t}:argv=bnZpbQ==:mac={}",
            "0".repeat(64)
        ));
        // There is no mac.
        ignored(format!("pid=74877:time={t}:argv=bnZpbQ=="));
        // The mac is not the last key.
        let pairs = format!("pid=74877:time={t}:argv=bnZpbQ==");
        ignored(format!("mac={}:{pairs}", mac("", TOKEN)));
        let moved = format!(
            "mac={}:pid=74877:time={t}:argv=bnZpbQ==",
            mac(&pairs, TOKEN)
        );
        ignored(moved);
        // The time is too far from the clock's.
        ignored(signed("pid=74877:time=1000000000:argv=bnZpbQ=="));
        // There is no time to check.
        ignored(signed("pid=74877:argv=bnZpbQ=="));
        // The first element is ./run.sh, a relative path.
        rejected(format!("pid=74877:time={t}:argv=Li9ydW4uc2g="));
        // A report has exactly one of argv and clear.
        rejected(format!("pid=74877:time={t}:argv=bnZpbQ==:clear=1"));
        rejected(format!("pid=74877:time={t}"));
        // The cwd is project, a relative path.
        rejected(format!("pid=74877:time={t}:argv=bnZpbQ==:cwd=cHJvamVjdA=="));
        // A terminal that doesn't implement a key named later rejects it.
        rejected(format!("pid=74877:time={t}:argv=bnZpbQ==:need=later"));
    }

    #[test]
    fn the_specs_valid_reports_are_accepted_with_their_macs() {
        let nvim = accepted(NVIM);
        assert_eq!(nvim.pid, 74877);
        assert_eq!(nvim.time, NOW);
        let What::Run(record) = nvim.what else {
            panic!("not a command")
        };
        assert_eq!(
            record.argv,
            strings(&[
                "nvim",
                "-S",
                "/home/user/.local/state/nvim/sessions/8f2c1d.vim"
            ])
        );
        assert_eq!(record.cwd, None);
        assert_eq!(accepted(CLEAR).what, What::Clear);
        let What::Run(record) = accepted(LAZYGIT).what else {
            panic!("not a command")
        };
        assert_eq!(record.argv, strings(&["lazygit"]));
        assert_eq!(record.cwd, Some(PathBuf::from("/home/user/src/project")));
        let wrap = accepted(WRAP);
        assert_eq!(wrap.pid, 90412);
        let What::Run(record) = wrap.what else {
            panic!("not a command")
        };
        assert_eq!(record.argv, strings(&["resume-wrap", "ssh", "devbox"]));
    }

    #[test]
    fn the_mac_is_the_hash_of_the_body_a_colon_and_the_token() {
        assert_eq!(
            mac("pid=74877:time=1795543200:clear=1", TOKEN),
            "c30603369f98fef581a4098be889175b0c74f0641e49f8b25f4326cb38f97c93"
        );
        // Another tab's token makes every report of this one ignored.
        assert_eq!(
            read(NVIM, "another-token-of-another-tab", NOW),
            Read::Ignored
        );
    }

    #[test]
    fn a_mac_in_capitals_or_cut_short_is_no_mac() {
        let upper = NVIM.to_uppercase().replace("PID=", "pid=");
        assert_eq!(read(&upper, TOKEN, NOW), Read::Ignored);
        assert_eq!(read(&NVIM[..NVIM.len() - 1], TOKEN, NOW), Read::Ignored);
        assert_eq!(read("", TOKEN, NOW), Read::Ignored);
        assert_eq!(read("?", TOKEN, NOW), Read::Ignored);
        // Multibyte text where the mac would start is no panic.
        assert_eq!(read(&"é".repeat(60), TOKEN, NOW), Read::Ignored);
    }

    #[test]
    fn the_time_may_differ_from_the_clock_by_a_minute() {
        let at = |time: u64| read(&signed(&format!("pid=7:time={time}:clear=1")), TOKEN, NOW);
        assert!(matches!(at(NOW - WINDOW), Read::Accepted(_)));
        assert!(matches!(at(NOW + WINDOW), Read::Accepted(_)));
        assert_eq!(at(NOW - WINDOW - 1), Read::Ignored);
        assert_eq!(at(NOW + WINDOW + 1), Read::Ignored);
        // Too large to represent, written with leading zeros, or no number.
        assert_eq!(at(u64::MAX), Read::Ignored);
        let body = |time: &str| read(&signed(&format!("pid=7:time={time}:clear=1")), TOKEN, NOW);
        assert_eq!(body("99999999999999999999999"), Read::Ignored);
        assert_eq!(body("01795543200"), Read::Ignored);
        assert_eq!(body("x"), Read::Ignored);
    }

    #[test]
    fn a_pid_that_is_not_a_usable_number_has_no_owner_to_remove() {
        let t = NOW;
        for pid in [
            "0",
            "007",
            "-4",
            "x",
            "4294967296",
            "99999999999999999999999",
        ] {
            assert_eq!(
                read(&signed(&format!("pid={pid}:time={t}:clear=1")), TOKEN, NOW),
                Read::Rejected(None, t),
                "{pid}"
            );
        }
        assert_eq!(
            read(&signed(&format!("time={t}:clear=1")), TOKEN, NOW),
            Read::Rejected(None, t)
        );
    }

    #[test]
    fn every_pair_is_read_strictly() {
        let t = NOW;
        let bad = |extra: &str| {
            let body = signed(&format!("pid=9:time={t}:argv=bnZpbQ==:{extra}"));
            assert_eq!(
                read(&body, TOKEN, NOW),
                Read::Rejected(Some(9), t),
                "{extra}"
            );
        };
        // A pair with no =, an empty key, a key outside a-z.
        bad("oops");
        bad("=x");
        bad("Key=x");
        bad("k3=x");
        // A value outside the character set, though the key is unknown.
        bad("x=a b");
        bad("x=a%b");
        bad("x=é");
        // A key that repeats, also of an unknown one.
        bad("x=1:x=2");
        bad("cwd=L2E=:cwd=L2E=");
        bad("pid=10");
        bad("mac=0");
        // A value that doesn't fit its key.
        bad("clear=1");
        bad("clear=0");
        bad("need=");
        bad("need=argv,,cwd");
        bad("cwd=");
        // An unknown key is ignored.
        let ok = signed(&format!("pid=9:time={t}:argv=bnZpbQ==:future=1.5,x"));
        assert!(matches!(read(&ok, TOKEN, NOW), Read::Accepted(_)));
        let ok = signed(&format!(
            "pid=9:time={t}:argv=bnZpbQ==:need=argv,cwd:cwd=L2E="
        ));
        assert!(matches!(read(&ok, TOKEN, NOW), Read::Accepted(_)));
        // Reports come with their keys in any order.
        let ok = signed(&format!("argv=bnZpbQ==:time={t}:pid=9"));
        assert!(matches!(read(&ok, TOKEN, NOW), Read::Accepted(_)));
    }

    #[test]
    fn argv_has_to_be_decodable_text_without_controls() {
        let t = NOW;
        let with = |argv: &str| read(&signed(&format!("pid=9:time={t}:argv={argv}")), TOKEN, NOW);
        let rejected = Read::Rejected(Some(9), t);
        // Empty: argv= with no value, or an empty first element.
        assert_eq!(with(""), rejected);
        assert_eq!(with(",bnZpbQ=="), rejected);
        // An empty element after the first is an empty argument.
        let Read::Accepted(report) = with("bnZpbQ==,,LVM=") else {
            panic!("an empty argument is allowed")
        };
        assert_eq!(
            report.what,
            What::Run(Record {
                argv: strings(&["nvim", "", "-S"]),
                cwd: None,
                seen_cwd: None,
            })
        );
        // Padding when it is there is the right amount, or it can go.
        assert!(matches!(with("bnZpbQ"), Read::Accepted(_)));
        assert_eq!(with("bnZpbQ="), rejected);
        assert_eq!(with("bnZpbQ==="), rejected);
        assert_eq!(with("bnZpb"), rejected);
        assert_eq!(with("bn=ZpbQ=="), rejected);
        // Bits left over after the last byte are not canonical.
        assert_eq!(with("bnZpbR=="), rejected);
        // Not UTF-8: a lone 0xff.
        assert_eq!(with(&format!("bnZpbQ==,{}", "/w==")), rejected);
        // Controls: a newline, a tab, NUL, DEL and a C1 control (U+0085).
        for bad in ["a\nb", "a\tb", "a\0b", "a\u{7f}b", "a\u{85}b", "\u{1b}[31m"] {
            assert_eq!(
                with(&format!("bnZpbQ==,{}", base64_of(bad))),
                rejected,
                "{bad:?}"
            );
        }
        // Spaces and quotes are text and stay text.
        let Read::Accepted(report) =
            with(&format!("bnZpbQ==,{}", base64_of("a b;$(reboot) \"é\"")))
        else {
            panic!("not a command")
        };
        let What::Run(record) = report.what else {
            panic!("not a command")
        };
        assert_eq!(record.argv[1], "a b;$(reboot) \"é\"");
        // 64 elements are within the minimum, 129 past kennel's own limit.
        let many = |n: usize| vec!["YQ=="; n].join(",");
        assert!(matches!(with(&many(MOST_ARGV)), Read::Accepted(_)));
        assert_eq!(with(&many(MOST_ARGV + 1)), rejected);
    }

    #[test]
    fn the_program_is_a_bare_name_or_an_absolute_path() {
        let t = NOW;
        let with = |first: &str| {
            read(
                &signed(&format!("pid=9:time={t}:argv={}", base64_of(first))),
                TOKEN,
                NOW,
            )
        };
        let rejected = Read::Rejected(Some(9), t);
        assert!(matches!(with("nvim"), Read::Accepted(_)));
        assert!(matches!(with("/usr/bin/nvim"), Read::Accepted(_)));
        for bad in [
            "./run.sh", "run.sh/x", "bin/nvim", "-S", "--help", "a\\b", "C:nvim", "c:\\x",
        ] {
            assert_eq!(with(bad), rejected, "{bad}");
        }
    }

    #[test]
    fn the_directory_is_an_absolute_path_without_controls() {
        let t = NOW;
        let with = |cwd: &str| {
            read(
                &signed(&format!(
                    "pid=9:time={t}:argv=bnZpbQ==:cwd={}",
                    base64_of(cwd)
                )),
                TOKEN,
                NOW,
            )
        };
        assert!(matches!(with("/home/user/src"), Read::Accepted(_)));
        assert_eq!(with("project"), Read::Rejected(Some(9), t));
        assert_eq!(with("~/project"), Read::Rejected(Some(9), t));
        assert_eq!(with("/a\nb"), Read::Rejected(Some(9), t));
    }

    #[test]
    fn a_report_of_two_thousand_bytes_is_within_what_kennel_takes() {
        // 40 arguments of 40 characters, about 2200 bytes of body.
        let argv: Vec<String> = ["nvim".to_string()]
            .into_iter()
            .chain(
                (0..40).map(|i| base64_of(&format!("--argument-number-{i:02}-----------------"))),
            )
            .map(|a| if a == "nvim" { base64_of("nvim") } else { a })
            .collect();
        let body = signed(&format!("pid=9:time={NOW}:argv={}", argv.join(",")));
        assert!(body.len() > 2048, "{}", body.len());
        let Read::Accepted(report) = read(&body, TOKEN, NOW) else {
            panic!("a report within the minimums was refused")
        };
        let What::Run(record) = report.what else {
            panic!("not a command")
        };
        assert_eq!(record.argv.len(), 41);
    }

    #[test]
    fn a_report_that_comes_after_a_later_one_for_the_same_owner_is_ignored() {
        let mut reports = Reports::default();
        let report =
            |pid: u32, time: u64, rest: &str| signed(&format!("pid={pid}:time={time}:{rest}"));
        let at = NOW;
        let run = |reports: &mut Reports, body: &str| reports.judge(body, TOKEN, at);
        assert!(matches!(
            run(&mut reports, &report(5, at, "argv=bnZpbQ==")),
            Some(Verdict::Set { pid: 5, .. })
        ));
        // The same second is not earlier.
        assert!(run(&mut reports, &report(5, at, "argv=dmlt")).is_some());
        // An earlier report for the owner is ignored, whatever it holds, even
        // one that would be rejected, so it removes nothing.
        assert_eq!(run(&mut reports, &report(5, at - 1, "argv=dmlt")), None);
        assert_eq!(run(&mut reports, &report(5, at - 1, "clear=1")), None);
        assert_eq!(run(&mut reports, &report(5, at - 1, "argv=Li9h")), None);
        // Another owner has its own time.
        assert!(run(&mut reports, &report(6, at - 1, "clear=1")).is_some());
        // A rejected one is no accepted one: it changes no time.
        assert_eq!(
            run(&mut reports, &report(5, at + 1, "argv=Li9h")),
            Some(Verdict::Reject { pid: Some(5) })
        );
        assert!(run(&mut reports, &report(5, at, "clear=1")).is_some());
    }

    #[test]
    fn a_rejected_report_names_its_owner_and_a_clear_its_pid() {
        let mut reports = Reports::default();
        let clear = signed(&format!("pid=8:time={NOW}:clear=1"));
        assert_eq!(
            reports.judge(&clear, TOKEN, NOW),
            Some(Verdict::Clear { pid: 8 })
        );
        let owner = signed(&format!("pid=8:time={NOW}:argv=Li9h"));
        assert_eq!(
            reports.judge(&owner, TOKEN, NOW),
            Some(Verdict::Reject { pid: Some(8) })
        );
        let nobody = signed(&format!("time={NOW}:argv=bnZpbQ=="));
        assert_eq!(
            reports.judge(&nobody, TOKEN, NOW),
            Some(Verdict::Reject { pid: None })
        );
        assert_eq!(reports.judge("junk", TOKEN, NOW), None);
    }

    #[test]
    fn tokens_are_random_long_enough_and_never_shown() {
        let a = Token::generate().unwrap();
        let b = Token::generate().unwrap();
        assert_ne!(a, b);
        assert_eq!(a.as_str().len(), TOKEN_LEN);
        assert!((22..=64).contains(&a.as_str().len()));
        assert!(
            a.as_str()
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
        );
        assert_eq!(format!("{a:?}"), "Token(..)");
        assert!(!format!("{a:?}").contains(a.as_str()));
    }

    // Two folders, each with a program called nvim: the one the name finds
    // on PATH, and another.
    struct Install {
        _tmp: tempfile::TempDir,
        bin: PathBuf,
        other: PathBuf,
    }

    fn install() -> Install {
        let tmp = tempfile::tempdir().unwrap();
        let (bin, other) = (tmp.path().join("bin"), tmp.path().join("other"));
        for dir in [&bin, &other] {
            std::fs::create_dir(dir).unwrap();
            std::fs::write(dir.join("nvim"), "#!/bin/sh\n").unwrap();
        }
        Install {
            _tmp: tmp,
            bin,
            other,
        }
    }

    fn argv_of(words: &[&str]) -> Vec<String> {
        strings(words)
    }

    #[test]
    fn a_trusted_program_is_started_only_with_the_arguments_it_resumes_with() {
        let found = |_: &str| None;
        let yes = |words: &[&str]| trusted(&argv_of(words), found, &[]);
        for words in [
            &["nvim"][..],
            &["nvim", "-S", "/s/1.vim"],
            &["vim", "-S", "/home/me/.vim/Session.vim"],
            &["lazygit"],
            &["hx"],
            &["htop"],
            &["btop"],
            &["claude"],
            &["claude", "--resume", "015d3962-6f9e-45c3-92bc-c7cef5068215"],
            &["claude", "-r", "abc_123"],
            &["codex", "resume", "015d3962-6f9e-45c3-92bc-c7cef5068215"],
            &["gemini", "--resume", "latest"],
            &["pi", "--session", "a1b2"],
            &["opencode", "--session", "ses_1"],
            &["crush", "--session", "a1"],
        ] {
            assert!(yes(words), "{words:?}");
        }
        for words in [
            // What runs a command, or opens something else.
            &["nvim", "-c", "!sh"][..],
            &["nvim", "+!sh"],
            &["nvim", "--cmd", "!sh"],
            &["nvim", "-u", "/tmp/rc.vim"],
            &["nvim", "-s", "/tmp/keys"],
            &["nvim", "-es"],
            &["nvim", "--headless"],
            &["nvim", "-S", "relative.vim"],
            &["nvim", "-S", "/s/1.vim", "-c", "!sh"],
            &["nvim", "/etc/passwd"],
            &["vim", "-c", "!sh"],
            &["hx", "file"],
            &["lazygit", "-p", "/x"],
            &["codex", "-c", "notify=[\"sh\"]"],
            &["codex", "resume"],
            &[
                "codex",
                "resume",
                "--dangerously-bypass-approvals-and-sandbox",
            ],
            &["codex", "resume", "-x"],
            &["claude", "--resume"],
            &["claude", "--resume", "-p"],
            &["claude", "--resume", "a", "--print"],
            &["claude", "-p", "hi"],
            &["gemini", "--resume", ""],
            // A program that is not on the list, or only looks like one.
            &["ssh", "devbox"],
            &["sh"],
            &["/bin/bash"],
            &["sudo", "nvim"],
            &["env", "nvim"],
            &["nvimm"],
            &["nvim-qt"],
            &["nvim.exe"],
            &[],
        ] {
            assert!(!yes(words), "{words:?}");
        }
        // The same words in the same folder, in capitals, are another file.
        assert!(!yes(&["NVIM"]));
    }

    #[test]
    fn a_program_named_by_a_path_is_trusted_only_where_a_real_one_lives() {
        // Paths below are written as a unix writes them.
        if !platform::absolute_text("/usr/bin") {
            return;
        }
        let at = install();
        let (bin, other) = (at.bin.clone(), at.other.clone());
        let path = |dir: &Path| dir.join("nvim").to_string_lossy().into_owned();
        // The bare name finds the one in `bin`.
        let find = |name: &str| Some(bin.join(name));
        let folders = [
            PathBuf::from("/usr/bin"),
            PathBuf::from("/opt/homebrew/bin"),
        ];
        let yes = |words: &[String]| trusted(words, find, &folders);
        // The very file the name finds, or a folder packages install into.
        assert!(yes(&[path(&bin), "-S".into(), "/s/1.vim".into()]));
        assert!(yes(&argv_of(&["/usr/bin/nvim"])));
        assert!(yes(&argv_of(&[
            "/opt/homebrew/bin/claude",
            "--resume",
            "a1"
        ])));
        assert!(yes(&argv_of(&["nvim"])));
        // Another file of the same name, wherever else it is.
        assert!(!yes(&[path(&other)]));
        assert!(!yes(&argv_of(&["/tmp/x/nvim"])));
        assert!(!yes(&argv_of(&["/usr/bin/../../tmp/x/nvim"])));
        assert!(!yes(&argv_of(&["/usr/bin/sub/nvim"])));
        // A relative path is no program, and is never run as a bare name.
        assert!(!yes(&argv_of(&["./nvim"])));
        assert!(!yes(&argv_of(&["bin/nvim"])));
        // A link to the file the name finds is that file.
        std::fs::remove_file(other.join("nvim")).unwrap();
        platform::make_link(&bin.join("nvim"), &other.join("nvim")).unwrap();
        assert!(yes(&[path(&other)]));
        // No such program on PATH and not in an install folder.
        assert!(!trusted(&[path(&bin)], |_: &str| None, &folders));
        // A backslash is a file's own character on a unix, not a folder.
        assert!(!trusted(
            &argv_of(&["/tmp/a\\nvim"]),
            |_: &str| None,
            &folders
        ));
    }

    #[test]
    fn a_record_that_names_nothing_it_may_start_is_kept_and_not_trusted() {
        let record = |argv: &[&str]| Record {
            argv: strings(argv),
            cwd: None,
            seen_cwd: None,
        };
        assert!(record(&["nvim", "-S", "/x"]).trusted());
        assert!(!record(&["ssh", "devbox"]).trusted());
        assert!(!record(&["nvim", "-c", "q"]).trusted());
        assert!(!record(&["/tmp/x/nvim"]).trusted());
    }

    #[test]
    fn a_record_read_from_a_file_is_checked_again() {
        let record = |argv: &[&str], cwd: Option<&str>| Record {
            argv: strings(argv),
            cwd: cwd.map(PathBuf::from),
            seen_cwd: None,
        };
        assert!(record(&["nvim"], Some("/a")).usable());
        assert!(!record(&[], None).usable());
        assert!(!record(&["./nvim"], None).usable());
        assert!(!record(&["nvim", "a\nb"], None).usable());
        assert!(!record(&["nvim"], Some("rel")).usable());
        let long = vec!["a"; MOST_ARGV + 1];
        assert!(!record(&long, None).usable());
        // The file's own shape: cwd is left out when there is none.
        let json = serde_json::to_string(&record(&["nvim", "-S", "f"], None)).unwrap();
        assert_eq!(json, r#"{"argv":["nvim","-S","f"]}"#);
        let back: Record = serde_json::from_str(&json).unwrap();
        assert_eq!(back.cwd, None);
    }

    #[test]
    fn where_the_program_was_seen_counts_only_without_a_folder_of_its_own() {
        let record = |cwd: Option<&str>| Record {
            argv: strings(&["lazygit"]),
            cwd: cwd.map(PathBuf::from),
            seen_cwd: None,
        };
        let seen = |cwd: &str| Some(PathBuf::from(cwd));
        assert_eq!(
            record(None).seen_in(seen("/src/repo")).seen_cwd,
            seen("/src/repo")
        );
        assert_eq!(record(Some("/a")).seen_in(seen("/src/repo")).seen_cwd, None);
        assert_eq!(record(None).seen_in(None).seen_cwd, None);
        // What a record could not be loaded with is not kept.
        assert_eq!(record(None).seen_in(seen("rel")).seen_cwd, None);
        assert_eq!(record(None).seen_in(seen("/a\nb")).seen_cwd, None);
        let with = record(None).seen_in(seen("/src/repo"));
        assert!(with.usable());
        let json = serde_json::to_string(&with).unwrap();
        assert_eq!(json, r#"{"argv":["lazygit"],"seen_cwd":"/src/repo"}"#);
        assert_eq!(serde_json::from_str::<Record>(&json).unwrap(), with);
        // A file from before has none.
        let old: Record = serde_json::from_str(r#"{"argv":["nvim"]}"#).unwrap();
        assert_eq!(old.seen_cwd, None);
        // A hand edit to something no folder is is not usable.
        let odd = Record {
            seen_cwd: Some("rel".into()),
            ..record(None)
        };
        assert!(!odd.usable());
    }

    #[test]
    fn the_record_of_the_outermost_owner_is_the_one_kept() {
        let record = |name: &str| Record {
            argv: strings(&[name]),
            cwd: None,
            seen_cwd: None,
        };
        let mut records = Records::default();
        assert_eq!(records.chosen(), None);
        records.set(30, 2, record("inner"));
        assert_eq!(records.chosen(), Some(&record("inner")));
        records.set(20, 1, record("outer"));
        assert_eq!(records.chosen(), Some(&record("outer")));
        // Among equals the last to report wins.
        records.set(21, 1, record("sibling"));
        assert_eq!(records.chosen(), Some(&record("sibling")));
        records.set(20, 1, record("outer again"));
        assert_eq!(records.chosen(), Some(&record("outer again")));
        // Taking one away brings the next forward; an unknown owner is nothing.
        assert!(records.remove(20));
        assert!(!records.remove(20));
        assert_eq!(records.chosen(), Some(&record("sibling")));
        assert!(records.remove(21) && records.remove(30));
        assert_eq!(records.chosen(), None);
        // A flood of owners keeps the latest few.
        for pid in 1..=100 {
            records.set(pid, 3, record("x"));
        }
        assert_eq!(records.list.len(), MOST_OWNERS);
    }

    #[test]
    fn an_owner_is_alive_and_below_the_tabs_first_process() {
        use std::collections::HashMap;
        // 10 is the tab's shell, 11 its child, 12 the child's, 50 another tab's.
        let parents: HashMap<u32, u32> = [(10, 1), (11, 10), (12, 11), (50, 1), (60, 99)].into();
        let depth = |pid| super::depth(10, pid, |p| parents.get(&p).copied());
        assert_eq!(depth(10), Some(0));
        assert_eq!(depth(11), Some(1));
        assert_eq!(depth(12), Some(2));
        assert_eq!(depth(50), None);
        // Gone, or its parent is.
        assert_eq!(depth(13), None);
        assert_eq!(depth(60), None);
        // A table that loops is no way up.
        let looped: HashMap<u32, u32> = [(20, 21), (21, 20)].into();
        assert_eq!(super::depth(10, 20, |p| looped.get(&p).copied()), None);
    }
}
