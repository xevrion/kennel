//! The filter words the session picker and the library read in their search
//! field: `agent:codex`, `in:api`, `acct:work`, `since:2d`, `live`, `cut`
//! and `file:src/auth.rs`. Every other word matches titles and folders as
//! it always did, with no fuzzy matching. A filter word kennel can't read
//! is kept aside to show as a warning, and filters nothing, so a typo never
//! empties the list without saying why.
//!
//! `file:` needs every transcript near the file replayed (edits.rs), which
//! is slow, so it is read apart, off the UI thread, into an `Edited` the
//! caller hands back in `Facts`.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use crate::edits::{Cache, Index, Progress};
use crate::launch::Roots;
use crate::paths::tilde;
use crate::platform::SEPARATORS;
use crate::provider::Provider;
use crate::sessions::{LIVE, Session};

// The keys a word can start with; `live` and `cut` stand alone.
const KEYS: [&str; 5] = ["agent", "in", "acct", "since", "file"];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Filter {
    // The plain words, lowercase, each of which has to be in the title,
    // the folder or the agent's name.
    pub words: Vec<String>,
    pub agent: Option<Provider>,
    // A project or folder name, or a piece of a path.
    pub project: Option<String>,
    // A sidebar folder whose environment sets the account.
    pub account: Option<String>,
    pub since: Option<Since>,
    // Written to in the last two minutes, so probably open somewhere.
    pub live: bool,
    // Cut off mid-turn when kennel last quit.
    pub cut: bool,
    // As typed, since a path's case can matter.
    pub file: Option<String>,
    // The filter words that couldn't be read, as typed.
    pub bad: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Since {
    Ago(Duration),
    // Since midnight, wherever you are.
    Today,
}

// One active filter word under the search field. `key` says which words
// dropping it takes out of the query (see `without`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chip {
    pub text: String,
    pub key: &'static str,
    pub bad: bool,
}

// What the words are matched against besides the session itself.
pub struct Facts<'a> {
    pub now: SystemTime,
    // Local midnight, for `since:today`.
    pub today: SystemTime,
    pub home: &'a Path,
    // Each sidebar folder's name with a claude or codex directory its
    // environment points to.
    pub accounts: &'a [(String, PathBuf)],
    // The sessions the last run left mid-turn (state::take_mid_turn).
    pub cut: &'a [(Provider, String)],
    // What `file:` found, once it has been read; None while it is.
    pub edited: Option<&'a Edited>,
}

// The sessions that edited one file, by transcript, and the ones kennel
// can't fully read that may have: those are kept and marked unknown, never
// dropped without a word.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Edited {
    pub edited: HashSet<PathBuf>,
    pub unknown: HashSet<PathBuf>,
}

impl Edited {
    pub fn unknown(&self, s: &Session) -> bool {
        self.unknown.contains(&s.path) && !self.edited.contains(&s.path)
    }
}

pub fn parse(query: &str) -> Filter {
    let mut f = Filter::default();
    for word in query.split_whitespace() {
        let lower = word.to_lowercase();
        match lower.as_str() {
            "live" => {
                f.live = true;
                continue;
            }
            "cut" => {
                f.cut = true;
                continue;
            }
            _ => {}
        }
        let Some((key, value)) = word.split_once(':') else {
            f.words.push(lower);
            continue;
        };
        let key = key.to_lowercase();
        if !KEYS.contains(&key.as_str()) {
            f.words.push(lower);
            continue;
        }
        // Half typed: nothing to read yet, and nothing to warn about.
        if value.is_empty() {
            continue;
        }
        // A word given twice counts once, the later one.
        let value_lower = value.to_lowercase();
        match key.as_str() {
            "agent" => match value_lower.as_str() {
                "claude" => f.agent = Some(Provider::Claude),
                "codex" => f.agent = Some(Provider::Codex),
                _ => f.bad_word(lower),
            },
            "in" => f.project = Some(value_lower),
            "acct" => f.account = Some(value_lower),
            "since" => match since(&value_lower) {
                Some(s) => f.since = Some(s),
                None => f.bad_word(lower),
            },
            _ => f.file = Some(value.to_string()),
        }
    }
    f
}

// "30m", "2h", "2d", "1w" or "today".
fn since(value: &str) -> Option<Since> {
    if value == "today" {
        return Some(Since::Today);
    }
    let unit = match value.chars().last()? {
        'm' => 60,
        'h' => 60 * 60,
        'd' => 24 * 60 * 60,
        'w' => 7 * 24 * 60 * 60,
        _ => return None,
    };
    let digits = &value[..value.len() - 1];
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let n: u64 = digits.parse().ok().filter(|&n| n > 0)?;
    Some(Since::Ago(Duration::from_secs(n.checked_mul(unit)?)))
}

impl Filter {
    fn bad_word(&mut self, word: String) {
        if !self.bad.contains(&word) {
            self.bad.push(word);
        }
    }

    // An `acct:` no sidebar folder is named like can't be read either: it
    // goes with the bad words rather than emptying the list.
    pub fn against(mut self, accounts: &[(String, PathBuf)]) -> Filter {
        if let Some(name) = &self.account
            && !accounts
                .iter()
                .any(|(n, _)| n.to_lowercase().contains(name.as_str()))
        {
            self.bad.push(format!("acct:{name}"));
            self.account = None;
        }
        self
    }

    // Whether any filter word is at work, besides plain words.
    pub fn narrows(&self) -> bool {
        self.agent.is_some()
            || self.project.is_some()
            || self.account.is_some()
            || self.since.is_some()
            || self.live
            || self.cut
            || self.file.is_some()
    }

    pub fn chips(&self) -> Vec<Chip> {
        let chip = |key: &'static str, text: String| Chip {
            text,
            key,
            bad: false,
        };
        let mut out = Vec::new();
        if let Some(agent) = self.agent {
            out.push(chip("agent", format!("agent:{}", agent.label())));
        }
        if let Some(p) = &self.project {
            out.push(chip("in", format!("in:{p}")));
        }
        if let Some(a) = &self.account {
            out.push(chip("acct", format!("acct:{a}")));
        }
        if let Some(s) = self.since {
            let text = match s {
                Since::Today => "since:today".to_string(),
                Since::Ago(d) => format!("since:{}", ago(d)),
            };
            out.push(chip("since", text));
        }
        if self.live {
            out.push(chip("live", "live".into()));
        }
        if self.cut {
            out.push(chip("cut", "cut".into()));
        }
        if let Some(file) = &self.file {
            out.push(chip("file", format!("file:{file}")));
        }
        out.extend(self.bad.iter().map(|text| Chip {
            text: text.clone(),
            key: "",
            bad: true,
        }));
        out
    }
}

// A duration as `since:` takes it, in the largest unit it is whole in.
fn ago(d: Duration) -> String {
    let secs = d.as_secs();
    for (unit, name) in [(7 * 24 * 3600, 'w'), (24 * 3600, 'd'), (3600, 'h')] {
        if secs.is_multiple_of(unit) {
            return format!("{}{name}", secs / unit);
        }
    }
    format!("{}m", secs / 60)
}

// The query without `chip`: every word of its key, or for a bad one, that
// word. The other words keep their order.
pub fn without(query: &str, chip: &Chip) -> String {
    let drops = |word: &str| {
        let lower = word.to_lowercase();
        if chip.bad {
            return lower == chip.text;
        }
        match chip.key {
            "live" | "cut" => lower == chip.key,
            key => lower
                .split_once(':')
                .is_some_and(|(k, v)| k == key && !v.is_empty()),
        }
    };
    let kept: Vec<&str> = query.split_whitespace().filter(|w| !drops(w)).collect();
    kept.join(" ")
}

// The query without its filter words, as typed, for searching inside the
// sessions. One with none is given back as it is.
pub fn plain(query: &str) -> String {
    let words: Vec<&str> = query.split_whitespace().collect();
    let kept: Vec<&str> = (words.iter().copied())
        .filter(|w| parse(w).words.len() == 1)
        .collect();
    if kept.len() == words.len() {
        return query.to_string();
    }
    kept.join(" ")
}

// Every plain word is somewhere in `hay`, which is lowercase already.
pub fn fits(words: &[String], hay: &str) -> bool {
    words.iter().all(|w| hay.contains(w.as_str()))
}

// Whether `s` passes every filter word; the plain words are the caller's,
// since what they match differs between a session and a closed tab.
pub fn keeps(f: &Filter, s: &Session, facts: &Facts) -> bool {
    if f.agent.is_some_and(|a| a != s.provider) {
        return false;
    }
    if let Some(p) = &f.project
        && !in_folder(&s.cwd, p, facts.home)
    {
        return false;
    }
    if let Some(name) = &f.account {
        let named = |(n, dir): &(String, PathBuf)| {
            n.to_lowercase().contains(name.as_str()) && *dir == s.config
        };
        if !facts.accounts.iter().any(named) {
            return false;
        }
    }
    match f.since {
        Some(Since::Today) if s.modified < facts.today => return false,
        Some(Since::Ago(d))
            if facts
                .now
                .duration_since(s.modified)
                .is_ok_and(|age| age > d) =>
        {
            return false;
        }
        _ => {}
    }
    if f.live
        && !facts
            .now
            .duration_since(s.modified)
            .is_ok_and(|age| age < LIVE)
    {
        return false;
    }
    if f.cut
        && !facts
            .cut
            .iter()
            .any(|(p, id)| *p == s.provider && *id == s.id)
    {
        return false;
    }
    if f.file.is_some() {
        return facts
            .edited
            .is_some_and(|e| e.edited.contains(&s.path) || e.unknown.contains(&s.path));
    }
    true
}

// `in:api` is a folder on the way to where the session ran, below the home
// folder, or with a slash in it, a piece of that path as `~/...` shows it.
// Where either slash separates folders (Windows), either one matches.
fn in_folder(cwd: &Path, want: &str, home: &Path) -> bool {
    if want.contains('/') || want.contains('\\') || want.starts_with('~') {
        let slashed = |text: &str| text.replace(SEPARATORS, "/");
        return slashed(&tilde(cwd, home).to_lowercase()).contains(&slashed(want));
    }
    let below = cwd.strip_prefix(home).unwrap_or(cwd);
    below.components().any(|c| {
        c.as_os_str()
            .to_string_lossy()
            .to_lowercase()
            .contains(want)
    })
}

// Where `file:` points: as typed when absolute or under `~`, else inside
// `base`, the folder the search is about.
pub fn resolve(file: &str, base: &Path, home: &Path) -> PathBuf {
    let path = crate::paths::expand_home(file, home);
    if path.is_absolute() {
        path
    } else {
        base.join(path)
    }
}

// The sessions that edited `file`, read with every account in `roots`, the
// same replay `why` and Who wrote this? use. `progress` counts the
// transcripts read, and stopping it leaves the answer short, so whoever
// stops it drops what comes back.
pub fn edited(roots: &[Roots], file: &Path, cache: &Cache, progress: &Progress) -> Edited {
    let index = Index::build_with(roots, file, cache, progress);
    let sessions = index.sessions();
    let edited = (index.touchers(file).into_iter())
        .map(|i| sessions[i].session.path.clone())
        .collect();
    let unknown = (index.unread_near(file).into_iter())
        .map(|s| s.session.path.clone())
        .collect();
    Edited { edited, unknown }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use serde_json::json;

    use super::*;
    use crate::edits::tests::{Fixture, append, call, created, prompt, result};

    fn words(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn plain_words_stay_plain_and_lowercase() {
        let f = parse("Fix  the Parser");
        assert_eq!(f.words, words(&["fix", "the", "parser"]));
        assert!(!f.narrows());
        assert!(f.chips().is_empty());
        assert_eq!(parse(""), Filter::default());
        // A colon in a word that isn't a filter key keeps it a plain word.
        assert_eq!(parse("http://x a:b").words, words(&["http://x", "a:b"]));
    }

    #[test]
    fn filter_words_mix_with_plain_ones() {
        let f = parse("agent:codex auth in:api acct:Work since:2d live cut file:src/auth.rs");
        assert_eq!(f.words, words(&["auth"]));
        assert_eq!(f.agent, Some(Provider::Codex));
        assert_eq!(f.project.as_deref(), Some("api"));
        assert_eq!(f.account.as_deref(), Some("work"));
        assert_eq!(
            f.since,
            Some(Since::Ago(Duration::from_secs(2 * 24 * 3600)))
        );
        assert!(f.live && f.cut);
        assert_eq!(f.file.as_deref(), Some("src/auth.rs"));
        assert!(f.bad.is_empty());
        let texts: Vec<String> = f.chips().into_iter().map(|c| c.text).collect();
        assert_eq!(
            texts,
            [
                "agent:codex",
                "in:api",
                "acct:work",
                "since:2d",
                "live",
                "cut",
                "file:src/auth.rs"
            ]
        );
    }

    #[test]
    fn keys_ignore_case_and_a_files_case_is_kept() {
        let f = parse("AGENT:Claude Since:Today LIVE File:Src/Auth.rs");
        assert_eq!(f.agent, Some(Provider::Claude));
        assert_eq!(f.since, Some(Since::Today));
        assert!(f.live);
        assert_eq!(f.file.as_deref(), Some("Src/Auth.rs"));
    }

    #[test]
    fn a_repeated_word_counts_once_and_the_last_one_wins() {
        let f = parse("agent:claude agent:codex live live since:1h since:3w");
        assert_eq!(f.agent, Some(Provider::Codex));
        assert_eq!(
            f.since,
            Some(Since::Ago(Duration::from_secs(3 * 7 * 86400)))
        );
        assert_eq!(f.chips().len(), 3);
        let f = parse("since:soon since:soon");
        assert_eq!(f.bad, words(&["since:soon"]));
    }

    #[test]
    fn values_kennel_cant_read_are_kept_aside_and_filter_nothing() {
        for (query, bad) in [
            ("since:soon", "since:soon"),
            ("since:0d", "since:0d"),
            ("since:5y", "since:5y"),
            ("since:d", "since:d"),
            ("since:-2d", "since:-2d"),
            ("since:99999999999999999999w", "since:99999999999999999999w"),
            ("agent:gemini", "agent:gemini"),
            ("AGENT:Shell", "agent:shell"),
        ] {
            let f = parse(query);
            assert_eq!(f.bad, words(&[bad]), "{query}");
            assert!(!f.narrows(), "{query}");
            let chips = f.chips();
            assert_eq!(chips.len(), 1);
            assert!(chips[0].bad);
        }
        // Half typed, a key says nothing yet.
        let f = parse("agent: since:");
        assert_eq!(f, Filter::default());
    }

    #[test]
    fn minutes_hours_days_and_weeks_are_read() {
        for (value, secs) in [
            ("30m", 1800),
            ("2h", 7200),
            ("2d", 172_800),
            ("1w", 604_800),
        ] {
            assert_eq!(since(value), Some(Since::Ago(Duration::from_secs(secs))));
            let f = parse(&format!("since:{value}"));
            assert_eq!(f.chips()[0].text, format!("since:{value}"));
        }
    }

    #[test]
    fn a_path_with_a_colon_is_one_file() {
        let f = parse("file:C:/x/auth.rs");
        assert_eq!(f.file.as_deref(), Some("C:/x/auth.rs"));
        assert!(f.words.is_empty());
    }

    #[test]
    fn an_account_no_folder_is_named_like_is_a_warning() {
        let accounts = [("Work".to_string(), PathBuf::from("/h/.claude-work"))];
        let f = parse("acct:work").against(&accounts);
        assert_eq!(f.account.as_deref(), Some("work"));
        let f = parse("acct:home").against(&accounts);
        assert_eq!(f.account, None);
        assert_eq!(f.bad, words(&["acct:home"]));
    }

    #[test]
    fn dropping_a_chip_takes_its_words_out_of_the_query() {
        let q = "fix agent:claude in:api agent:codex live since:soon";
        let chips = parse(q).chips();
        let agent = chips.iter().find(|c| c.key == "agent").unwrap();
        assert_eq!(without(q, agent), "fix in:api live since:soon");
        let live = chips.iter().find(|c| c.key == "live").unwrap();
        assert_eq!(
            without(q, live),
            "fix agent:claude in:api agent:codex since:soon"
        );
        let bad = chips.iter().find(|c| c.bad).unwrap();
        assert_eq!(without(q, bad), "fix agent:claude in:api agent:codex live");
    }

    #[test]
    fn searching_inside_leaves_the_filter_words_out() {
        assert_eq!(plain("EADDRINUSE  :3000"), "EADDRINUSE  :3000");
        assert_eq!(
            plain("agent:codex EADDRINUSE since:soon live"),
            "EADDRINUSE"
        );
        assert_eq!(plain("file:src/a.rs"), "");
    }

    fn session(id: &str, provider: Provider, cwd: &str, age: u64) -> Session {
        Session {
            provider,
            id: id.into(),
            cwd: cwd.into(),
            title: String::new(),
            modified: now() - Duration::from_secs(age),
            config: "/h/.claude".into(),
            path: format!("/h/.claude/projects/x/{id}.jsonl").into(),
            headless: false,
            version: None,
        }
    }

    fn now() -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000)
    }

    fn facts<'a>(
        accounts: &'a [(String, PathBuf)],
        cut: &'a [(Provider, String)],
        edited: Option<&'a Edited>,
    ) -> Facts<'a> {
        Facts {
            now: now(),
            today: now() - Duration::from_secs(5 * 3600),
            home: Path::new("/h"),
            accounts,
            cut,
            edited,
        }
    }

    fn kept(query: &str, list: &[Session], facts: &Facts) -> Vec<String> {
        let f = parse(query).against(facts.accounts);
        (list.iter())
            .filter(|s| keeps(&f, s, facts))
            .map(|s| s.id.clone())
            .collect()
    }

    #[test]
    fn sessions_are_kept_by_agent_folder_age_live_and_cut() {
        let list = [
            session("a", Provider::Claude, "/h/Coding/api", 30),
            session("b", Provider::Codex, "/h/Coding/api/server", 3 * 3600),
            session("c", Provider::Codex, "/h/Coding/web", 3 * 86400),
            session("d", Provider::Claude, "/srv/api", 6 * 3600),
        ];
        let cut = [
            (Provider::Codex, "c".to_string()),
            (Provider::Claude, "c".to_string()),
        ];
        let facts = facts(&[], &cut, None);
        assert_eq!(kept("", &list, &facts), ["a", "b", "c", "d"]);
        assert_eq!(kept("agent:codex", &list, &facts), ["b", "c"]);
        assert_eq!(kept("in:API", &list, &facts), ["a", "b", "d"]);
        assert_eq!(kept("in:server", &list, &facts), ["b"]);
        // The home folder's own name is not a folder you worked in.
        assert!(kept("in:h", &list, &facts).is_empty());
        assert_eq!(kept("in:~/coding/api", &list, &facts), ["a", "b"]);
        assert_eq!(kept("since:2h", &list, &facts), ["a"]);
        assert_eq!(kept("since:today", &list, &facts), ["a", "b"]);
        assert_eq!(kept("since:1w", &list, &facts), ["a", "b", "c", "d"]);
        assert_eq!(kept("live", &list, &facts), ["a"]);
        // Cut is by agent and id both.
        assert_eq!(kept("cut", &list, &facts), ["c"]);
        // A word kennel can't read keeps every session.
        assert_eq!(
            kept("since:soon agent:gemini", &list, &facts),
            ["a", "b", "c", "d"]
        );
    }

    #[test]
    fn an_account_is_a_folders_claude_or_codex_directory() {
        let mut work = session("w", Provider::Claude, "/h/api", 10);
        work.config = "/h/.claude-work".into();
        let list = [session("p", Provider::Claude, "/h/api", 10), work];
        let accounts = [("Work".to_string(), PathBuf::from("/h/.claude-work"))];
        let facts = facts(&accounts, &[], None);
        assert_eq!(kept("acct:work", &list, &facts), ["w"]);
        assert_eq!(kept("acct:wo", &list, &facts), ["w"]);
        // No folder is named so: a warning, and every session stays.
        assert_eq!(kept("acct:play", &list, &facts), ["p", "w"]);
    }

    #[test]
    fn file_keeps_only_the_sessions_that_edited_it_or_may_have() {
        let list = [
            session("a", Provider::Claude, "/h/api", 10),
            session("b", Provider::Codex, "/h/api", 10),
            session("c", Provider::Claude, "/h/api", 10),
        ];
        let none = facts(&[], &[], None);
        // While it is being read, nothing is listed yet.
        assert!(kept("file:x.rs", &list, &none).is_empty());
        let edited = Edited {
            edited: [list[1].path.clone()].into(),
            unknown: [list[2].path.clone()].into(),
        };
        let facts = facts(&[], &[], Some(&edited));
        assert_eq!(kept("file:x.rs", &list, &facts), ["b", "c"]);
        assert!(edited.unknown(&list[2]) && !edited.unknown(&list[1]));
        assert_eq!(kept("file:x.rs agent:claude", &list, &facts), ["c"]);
    }

    #[test]
    fn a_file_is_found_inside_the_folder_the_search_is_about() {
        let home = Path::new("/h");
        let base = Path::new("/h/api");
        assert_eq!(
            resolve("src/a.rs", base, home),
            Path::new("/h/api/src/a.rs")
        );
        assert_eq!(resolve("~/web/a.rs", base, home), Path::new("/h/web/a.rs"));
        assert_eq!(resolve("/srv/a.rs", base, home), Path::new("/srv/a.rs"));
    }

    // Claude and Codex sessions in one project, written by hand, where only
    // some edited src/auth.rs.
    #[test]
    fn file_finds_every_claude_and_codex_session_that_edited_the_file() {
        let mut f = Fixture::new();
        let app = f.dir("app");
        fs::create_dir_all(app.join("src")).unwrap();
        let auth = app.join("src/auth.rs");
        let other = app.join("src/main.rs");

        let wrote = f.claude(&app, "aaaa-0001");
        let lines = [
            prompt(&mut f, &app, "write auth"),
            call(
                &mut f,
                &app,
                "t1",
                "Write",
                json!({"file_path": auth, "content": "fn login() {}\n"}),
            ),
            result(&mut f, "t1", created(&auth, "fn login() {}\n"), false),
        ];
        append(&wrote, &lines);

        let elsewhere = f.claude(&app, "aaaa-0002");
        let lines = [
            prompt(&mut f, &app, "write main"),
            call(
                &mut f,
                &app,
                "t2",
                "Write",
                json!({"file_path": other, "content": "fn main() {}\n"}),
            ),
            result(&mut f, "t2", created(&other, "fn main() {}\n"), false),
        ];
        append(&elsewhere, &lines);

        // A Codex patch that moved the old file to src/auth.rs: its session
        // edited the file too.
        let old = app.join("src/login.rs");
        let moved = f.codex("019a-0003");
        let meta = |f: &mut Fixture, id: &str| json!({"timestamp": f.tick(), "type": "session_meta", "payload": {"id": id, "cwd": app}});
        let lines = [
            meta(&mut f, "019a-0003"),
            json!({"timestamp": f.tick(), "type": "event_msg", "payload": {"type": "user_message", "message": "move it"}}),
            json!({"timestamp": f.tick(), "type": "event_msg", "payload": {
                "type": "patch_apply_end", "call_id": "p1", "success": true,
                "changes": {old.to_string_lossy(): {"type": "update", "unified_diff": "@@ -1 +1,2 @@\n fn login() {}\n+fn logout() {}\n", "move_path": auth}},
            }}),
        ];
        append(&moved, &lines);

        let untouched = f.codex("019a-0004");
        let lines = [
            meta(&mut f, "019a-0004"),
            json!({"timestamp": f.tick(), "type": "event_msg", "payload": {"type": "user_message", "message": "just looking"}}),
        ];
        append(&untouched, &lines);

        // A session in a shape kennel can't read, with no version it was
        // checked on: kept and marked, never dropped.
        let odd = f.claude(&app, "aaaa-0005");
        let shape = json!({"target": {"path": auth}, "find": "a", "replace": "b"});
        let lines = [
            prompt(&mut f, &app, "change it"),
            call(&mut f, &app, "e1", "Edit", shape.clone()),
            call(&mut f, &app, "e2", "Edit", shape),
        ];
        append(&odd, &lines);

        fs::write(&auth, "fn login() {}\nfn logout() {}\n").unwrap();
        fs::write(&other, "fn main() {}\n").unwrap();

        let found = edited(&f.roots(), &auth, &Cache::default(), &Progress::default());
        let mut got: Vec<&PathBuf> = found.edited.iter().collect();
        got.sort();
        let mut want = vec![&wrote, &moved];
        want.sort();
        assert_eq!(got, want);
        assert_eq!(found.unknown, [odd.clone()].into());

        // Through keeps, on the sessions the scan lists.
        let list = crate::sessions::scan(&f.roots());
        assert_eq!(list.len(), 5);
        let facts = Facts {
            now: SystemTime::now(),
            today: SystemTime::UNIX_EPOCH,
            home: f.home.path(),
            accounts: &[],
            cut: &[],
            edited: Some(&found),
        };
        let filter = parse("file:src/auth.rs");
        let mut kept: Vec<&Path> = (list.iter())
            .filter(|s| keeps(&filter, s, &facts))
            .map(|s| s.path.as_path())
            .collect();
        kept.sort();
        let mut want = vec![wrote.as_path(), moved.as_path(), odd.as_path()];
        want.sort();
        assert_eq!(kept, want);
        let marked: Vec<&Session> = list.iter().filter(|s| found.unknown(s)).collect();
        assert_eq!(marked.len(), 1);
        assert_eq!(marked[0].path, odd);
        // `agent:codex` narrows it to the move.
        let codex = parse("agent:codex file:src/auth.rs");
        let only: Vec<&Path> = (list.iter())
            .filter(|s| keeps(&codex, s, &facts))
            .map(|s| s.path.as_path())
            .collect();
        assert_eq!(only, [moved.as_path()]);
    }
}
