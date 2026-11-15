// What an agent waits on you for, and the turns cut off when kennel last
// stopped, in the words the row, the inbox, the notification and the toast
// use, and when a cut-off tab woken to go on gets its "continue". What the
// transcript says comes from kennel::turn; ui/turns.rs does the rest. No
// window is touched here, so all of it is tested on its own.

use std::path::Path;

use kennel::paths::tilde;
use kennel::provider::Provider;
use kennel::state::{MidTurn, TabSpec};
use kennel::term::Activity;
use kennel::text::fit;
use kennel::turn::{Call, Tool};

// Tab names in the cut-off toast are cut to this.
const NAME_CHARS: usize = 24;
// The toast names this many cut-off tabs, and counts the rest.
const NAMED: usize = 3;

// What a waiting agent asks, said two ways.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asked {
    // On the row's second line, where the path was: "Run git push".
    pub row: String,
    // After the program's name, in the notification and the inbox:
    // "wants to run git push".
    pub says: String,
}

pub fn asked(call: &Call, cwd: &Path, home: &Path) -> Asked {
    let what = shown(call, cwd, home);
    let (row, says) = match &call.tool {
        Tool::Run => (format!("Run {what}"), format!("wants to run {what}")),
        Tool::Edit => (format!("Edit {what}"), format!("wants to edit {what}")),
        Tool::Write => (format!("Write {what}"), format!("wants to write {what}")),
        Tool::Read => (format!("Read {what}"), format!("wants to read {what}")),
        Tool::Fetch => (format!("Fetch {what}"), format!("wants to fetch {what}")),
        Tool::Search => (
            format!("Search the web for {what}"),
            format!("wants to search the web for {what}"),
        ),
        Tool::Question => (format!("Asks: {what}"), format!("asks: {what}")),
        Tool::Plan => (
            "Approve its plan".into(),
            "wants you to approve its plan".into(),
        ),
        Tool::Subagent => ("Answer its subagent".into(), "waits on its subagent".into()),
        Tool::Other(name) => (format!("Use {name}"), format!("wants to use {name}")),
    };
    Asked { row, says }
}

// What a cut-off turn was doing, to follow "was" or "cut off while": the
// tool still running, or None for "mid-turn".
pub fn doing(call: Option<&Call>, cwd: &Path, home: &Path) -> Option<String> {
    let call = call?;
    let what = shown(call, cwd, home);
    Some(match &call.tool {
        Tool::Run => format!("running {what}"),
        Tool::Edit => format!("editing {what}"),
        Tool::Write => format!("writing {what}"),
        Tool::Read => format!("reading {what}"),
        Tool::Fetch => format!("fetching {what}"),
        Tool::Search => format!("searching the web for {what}"),
        Tool::Subagent => "running a subagent".into(),
        Tool::Question | Tool::Plan => "asking you".into(),
        Tool::Other(name) => format!("using {name}"),
    })
}

// A cut-off tab's row, until its agent works again.
pub fn cut_off_row(doing: Option<&str>) -> String {
    match doing {
        Some(doing) => format!("Cut off while {doing}"),
        None => "Cut off mid-turn".into(),
    }
}

// The toast as kennel starts: a short lead, then what each tab was doing.
// `cut` is each tab's name and what it was doing.
pub fn offer(cut: &[(String, Option<String>)]) -> String {
    let lead = match cut.len() {
        1 => "1 tab cut off".to_string(),
        n => format!("{n} tabs cut off"),
    };
    let mut parts: Vec<String> = cut
        .iter()
        .take(NAMED)
        .map(|(name, doing)| {
            let doing = doing.as_deref().unwrap_or("mid-turn");
            format!("{} was {doing}", fit(name, NAME_CHARS))
        })
        .collect();
    let more = cut.len().saturating_sub(NAMED);
    if more > 0 {
        parts.push(format!("{more} more were mid-turn"));
    }
    let list = match parts.as_slice() {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    };
    format!("{lead}. When kennel stopped, {list}")
}

// A file the agent works on, from the tab's folder when it is in it;
// everything else as it was given.
fn shown(call: &Call, cwd: &Path, home: &Path) -> String {
    let files = matches!(call.tool, Tool::Edit | Tool::Write | Tool::Read);
    let path = Path::new(&call.what);
    if !files {
        return call.what.clone();
    }
    match path.strip_prefix(cwd) {
        Ok(inside) if !inside.as_os_str().is_empty() => inside.display().to_string(),
        _ => tilde(path, home),
    }
}

// The sessions in the middle of a turn, for mid-turn.json: claude and
// codex tabs whose agent works or waits on you. A tab asleep, exited or
// idle is not, so a session you stopped (esc, /exit, sleep, the brake)
// is never offered again.
pub fn mid_turn<'a>(tabs: impl Iterator<Item = (&'a TabSpec, bool, Activity)>) -> Vec<MidTurn> {
    let mut sessions: Vec<MidTurn> = tabs
        .filter(|(spec, running, activity)| {
            *running
                && *activity != Activity::Idle
                && spec.agent.is_none()
                && spec.provider != Provider::Shell
        })
        .filter_map(|(spec, _, _)| {
            Some(MidTurn {
                provider: spec.provider,
                session: spec.session.clone()?,
            })
        })
        .collect();
    sessions.sort_by(|a, b| a.session.cmp(&b.session));
    sessions.dedup();
    sessions
}

// What to do for a tab woken to continue, as things stand.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Next {
    // Type continue and send it.
    Send,
    // Type it and leave enter to you: the agent never said its prompt is
    // up, and enter sent into a menu could pick something.
    Type,
    // Not yet.
    Wait,
    // Never: it waits on you, or went on by itself.
    Drop,
}

// A status report came from the tab while it was to be continued.
pub fn on_report(activity: Activity) -> Next {
    match activity {
        Activity::Idle => Next::Send,
        Activity::Working | Activity::Blocked => Next::Drop,
    }
}

// The tab's program has been up a moment (ui/turns.rs's SETTLE). `reported`
// is whether the agent has sent any status report since it started.
pub fn on_settled(activity: Activity, reported: bool) -> Next {
    match (activity, reported) {
        (Activity::Idle, true) => Next::Send,
        (Activity::Idle, false) => Next::Type,
        (Activity::Working | Activity::Blocked, _) => Next::Drop,
    }
}

// Asked to continue a tab: whether it can take it at once. `started` is
// whether its program is up already.
pub fn on_asked(running: bool, started: bool, activity: Activity, reported: bool) -> Next {
    match (running, started) {
        (true, true) if activity == Activity::Idle && reported => Next::Send,
        (true, true) if activity != Activity::Idle => Next::Drop,
        _ => Next::Wait,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(tool: Tool, what: &str) -> Call {
        Call {
            tool,
            what: what.into(),
        }
    }

    #[test]
    fn a_waiting_agent_says_what_it_asks_for() {
        let (cwd, home) = (Path::new("/home/me/api"), Path::new("/home/me"));
        let said = |tool, what| {
            let a = asked(&call(tool, what), cwd, home);
            (a.row, a.says)
        };
        assert_eq!(
            said(Tool::Run, "git push --force"),
            (
                "Run git push --force".into(),
                "wants to run git push --force".into()
            )
        );
        // A file in the tab's folder by its path in there, others from ~.
        assert_eq!(
            said(Tool::Edit, "/home/me/api/src/auth.rs").0,
            "Edit src/auth.rs"
        );
        assert_eq!(
            said(Tool::Read, "/home/me/.ssh/config").1,
            "wants to read ~/.ssh/config"
        );
        assert_eq!(said(Tool::Write, "/etc/hosts").0, "Write /etc/hosts");
        assert_eq!(
            said(Tool::Question, "Postgres or SQLite?"),
            (
                "Asks: Postgres or SQLite?".into(),
                "asks: Postgres or SQLite?".into()
            )
        );
        assert_eq!(said(Tool::Plan, "").1, "wants you to approve its plan");
        assert_eq!(
            said(Tool::Other("mcp__db__query".into()), "").0,
            "Use mcp__db__query"
        );
        // A command is never read as a path, even when it starts like one.
        assert_eq!(
            said(Tool::Run, "/home/me/api/run.sh").0,
            "Run /home/me/api/run.sh"
        );
    }

    #[test]
    fn a_cut_off_turn_says_what_it_was_doing() {
        let (cwd, home) = (Path::new("/w"), Path::new("/home/me"));
        let run = call(Tool::Run, "cargo test");
        assert_eq!(
            doing(Some(&run), cwd, home).as_deref(),
            Some("running cargo test")
        );
        let edit = call(Tool::Edit, "/w/auth.ts");
        assert_eq!(
            doing(Some(&edit), cwd, home).as_deref(),
            Some("editing auth.ts")
        );
        assert_eq!(doing(None, cwd, home), None);
        assert_eq!(
            cut_off_row(Some("running cargo test")),
            "Cut off while running cargo test"
        );
        assert_eq!(cut_off_row(None), "Cut off mid-turn");
    }

    #[test]
    fn the_offer_names_each_tab_and_counts_the_rest() {
        let tab = |name: &str, doing: Option<&str>| (name.to_string(), doing.map(String::from));
        assert_eq!(
            offer(&[tab("api", Some("running cargo test"))]),
            "1 tab cut off. When kennel stopped, api was running cargo test"
        );
        assert_eq!(
            offer(&[
                tab("api", Some("running cargo test")),
                tab("web", Some("editing auth.ts"))
            ]),
            "2 tabs cut off. When kennel stopped, api was running cargo test and web was editing auth.ts"
        );
        let five = [
            tab("a", None),
            tab("b", Some("running make")),
            tab("c", None),
            tab("d", None),
            tab("e", None),
        ];
        assert_eq!(
            offer(&five),
            "5 tabs cut off. When kennel stopped, a was mid-turn, b was running make, c was mid-turn and 2 more were mid-turn"
        );
    }

    #[test]
    fn only_agents_at_work_or_waiting_count_as_mid_turn() {
        let spec = |provider, session: Option<&str>, agent: Option<&str>| TabSpec {
            name: None,
            cwd: "/w".into(),
            provider,
            session: session.map(String::from),
            folder: None,
            above: None,
            agent: agent.map(String::from),
            note: None,
            pinned: false,
            screen: None,
            brake: None,
        };
        let tabs = [
            (
                spec(Provider::Claude, Some("working"), None),
                true,
                Activity::Working,
            ),
            (
                spec(Provider::Codex, Some("waiting"), None),
                true,
                Activity::Blocked,
            ),
            // Stopped by you or done: never offered.
            (
                spec(Provider::Claude, Some("idle"), None),
                true,
                Activity::Idle,
            ),
            (
                spec(Provider::Claude, Some("asleep"), None),
                false,
                Activity::Idle,
            ),
            // Nothing to resume by.
            (spec(Provider::Claude, None, None), true, Activity::Working),
            (
                spec(Provider::Shell, Some("x"), Some("opencode")),
                true,
                Activity::Working,
            ),
            // Two tabs on one session count once.
            (
                spec(Provider::Claude, Some("working"), None),
                true,
                Activity::Blocked,
            ),
        ];
        let sessions: Vec<String> = mid_turn(tabs.iter().map(|(s, r, a)| (s, *r, *a)))
            .into_iter()
            .map(|m| m.session)
            .collect();
        assert_eq!(sessions, ["waiting", "working"]);
    }

    #[test]
    fn continue_goes_in_only_once_the_agent_is_free() {
        // Its own report says it is free: at once.
        assert_eq!(on_report(Activity::Idle), Next::Send);
        // Waiting on you, or at work by itself: never.
        assert_eq!(on_report(Activity::Blocked), Next::Drop);
        assert_eq!(on_report(Activity::Working), Next::Drop);
        // No report after the program came up: typed, enter left to you.
        assert_eq!(on_settled(Activity::Idle, false), Next::Type);
        assert_eq!(on_settled(Activity::Idle, true), Next::Send);
        assert_eq!(on_settled(Activity::Blocked, true), Next::Drop);
    }

    #[test]
    fn a_tab_asked_to_continue_waits_until_its_program_is_up() {
        // Asleep, or still starting.
        assert_eq!(on_asked(false, false, Activity::Idle, false), Next::Wait);
        assert_eq!(on_asked(true, false, Activity::Idle, false), Next::Wait);
        // Up and said it is free.
        assert_eq!(on_asked(true, true, Activity::Idle, true), Next::Send);
        // Up but silent so far: the settle decides.
        assert_eq!(on_asked(true, true, Activity::Idle, false), Next::Wait);
        // Up and busy or waiting on you.
        assert_eq!(on_asked(true, true, Activity::Blocked, true), Next::Drop);
        assert_eq!(on_asked(true, true, Activity::Working, true), Next::Drop);
    }
}
