// What an agent waits on you for, and the turns cut off when kennel last
// stopped, in the words the row, the inbox, the notification and the toast
// use, and when a cut-off tab woken to go on gets its "continue". What the
// transcript says comes from kennel::turn; ui/turns.rs does the rest. No
// window is touched here, so all of it is tested on its own.

use std::collections::HashSet;
use std::path::Path;

use kennel::paths::tilde;
use kennel::provider::Provider;
use kennel::state::{MidTurn, TabSpec};
use kennel::term::Activity;
use kennel::text::fit;
use kennel::turn::{Call, Tool};

// Tab names in the cut-off toasts are cut to this.
pub const NAME_CHARS: usize = 24;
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
// tool still running, or None for "mid-turn". A turn that was `waiting`
// on you had only asked for its call, which never ran, so it says so.
pub fn doing(call: Option<&Call>, waiting: bool, cwd: &Path, home: &Path) -> Option<String> {
    if waiting {
        return Some(asking(call, cwd, home));
    }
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

fn asking(call: Option<&Call>, cwd: &Path, home: &Path) -> String {
    let Some(call) = call else {
        return "waiting on you".into();
    };
    let what = shown(call, cwd, home);
    match &call.tool {
        Tool::Run => format!("asking to run {what}"),
        Tool::Edit => format!("asking to edit {what}"),
        Tool::Write => format!("asking to write {what}"),
        Tool::Read => format!("asking to read {what}"),
        Tool::Fetch => format!("asking to fetch {what}"),
        Tool::Search => format!("asking to search the web for {what}"),
        Tool::Subagent => "waiting on its subagent".into(),
        Tool::Question | Tool::Plan => "asking you".into(),
        Tool::Other(name) => format!("asking to use {name}"),
    }
}

// A cut-off tab's row, until its agent works again.
pub fn cut_off_row(doing: Option<&str>) -> String {
    match doing {
        Some(doing) => format!("Cut off while {doing}"),
        None => "Cut off mid-turn".into(),
    }
}

// The toast as kennel starts: a short lead, then what each tab was doing.
// `cut` is each tab's name and what it was doing. One tab leads with its
// name, on a line of its own (a name can hold a ". "), and says under it
// what its row says; more lead with how many.
pub fn offer(cut: &[(String, Option<String>)]) -> String {
    if let [(name, doing)] = cut {
        let row = cut_off_row(doing.as_deref());
        return format!("{}\n{row} when Kennel stopped", fit(name, NAME_CHARS));
    }
    let lead = format!("{} tabs cut off", cut.len());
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
    format!("{lead}. When Kennel stopped, {list}.")
}

// The toast when "Continue Them" leaves tabs alone because their brake
// holds them. `names` is each such tab's name.
pub fn braked(names: &[String]) -> String {
    match names {
        [one] => format!(
            "{} not continued. Its brake holds it.",
            fit(one, NAME_CHARS)
        ),
        many => format!("{} tabs not continued. Their brakes hold them.", many.len()),
    }
}

// The toast when "Continue Them" leaves tabs alone because kennel can't
// tell yet whether their brake holds (ui/brake.rs's brake_unread).
pub fn unread(names: &[String]) -> String {
    match names {
        [one] => format!(
            "{} not continued. Kennel can't check its brake until it has read the window it goes by.",
            fit(one, NAME_CHARS)
        ),
        many => format!(
            "{} tabs not continued. Kennel can't check their brakes until it has read the windows they go by.",
            many.len()
        ),
    }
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

// The sessions in the middle of a turn, for mid-turn.json: claude tabs
// whose agent works or waits on you. A tab asleep, exited or idle is not,
// so a session you stopped (esc, /exit, sleep, the brake) is never offered
// again. Codex tabs are left out until kennel::turn can read how a codex
// turn ends. Each tab comes with whether its agent's own turn asks you
// something (kennel::signs's Reader::asks): with only a background agent
// waiting, the call the turn has open is running, not asked for.
pub fn mid_turn<'a>(
    tabs: impl Iterator<Item = (&'a TabSpec, bool, Activity, bool)>,
) -> Vec<MidTurn> {
    let mut sessions: Vec<MidTurn> = tabs
        .filter(|(spec, running, activity, _)| {
            *running
                && *activity != Activity::Idle
                && spec.agent.is_none()
                && spec.provider == Provider::Claude
        })
        .filter_map(|(spec, _, activity, asks)| {
            Some(MidTurn {
                provider: spec.provider,
                session: spec.session.clone()?,
                waiting: activity == Activity::Blocked && asks,
            })
        })
        .collect();
    // Two tabs on one session count once, at work if either is.
    sessions.sort_by(|a, b| (&a.session, a.waiting).cmp(&(&b.session, b.waiting)));
    sessions.dedup_by(|later, first| later.session == first.session);
    sessions
}

// What mid-turn.json was last told, so it is written only when the set of
// sessions mid-turn changes. Once kennel quits nothing is written, so the
// tabs it stops on the way out leave the file naming the turns they cut
// off, whatever exit reports still come in.
#[derive(Default)]
pub struct MidTurnNote {
    written: Vec<MidTurn>,
    quitting: bool,
}

impl MidTurnNote {
    // What to write now, when that changed: an empty list removes the file.
    pub fn due(&mut self, now: Vec<MidTurn>) -> Option<Vec<MidTurn>> {
        if self.quitting || now == self.written {
            return None;
        }
        self.written = now.clone();
        Some(now)
    }

    pub fn quit(&mut self) {
        self.quitting = true;
    }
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

// What ui/turns.rs does next for a tab to be continued.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    // Send continue now.
    Send,
    // Type continue, leave enter to you, and say so.
    Type,
    // Wake the tab; its first output comes back as `started`.
    Wake,
    // Wait SETTLE, then ask `settled`.
    Settle,
    Nothing,
}

// The tabs woken to be continued, from the toast's "Continue Them" until
// continue goes in or the tab is no longer kennel's to type into. Every
// decision is here, so the flow is tested without a window; ui/turns.rs
// only carries out each Step.
#[derive(Default)]
pub struct Continuing {
    tabs: HashSet<u64>,
    // Tabs you have typed into since kennel started. Each is yours: a
    // continue typed after your draft would send both as one message.
    yours: HashSet<u64>,
}

impl Continuing {
    // "Continue Them" for one tab, as it stands now.
    pub fn ask(
        &mut self,
        id: u64,
        running: bool,
        started: bool,
        activity: Activity,
        reported: bool,
    ) -> Step {
        if self.yours.contains(&id) {
            return Step::Nothing;
        }
        match on_asked(running, started, activity, reported) {
            Next::Send => Step::Send,
            Next::Wait => {
                self.tabs.insert(id);
                match (running, started) {
                    (false, _) => Step::Wake,
                    (true, true) => Step::Settle,
                    (true, false) => Step::Nothing,
                }
            }
            Next::Type | Next::Drop => Step::Nothing,
        }
    }

    // The wake `ask` asked for is done. A tab that could not start has
    // nothing left to continue, and waking it later by hand must not.
    pub fn woken(&mut self, id: u64, running: bool) {
        if !running {
            self.tabs.remove(&id);
        }
    }

    // The tab's program printed its first output.
    pub fn started(&self, id: u64) -> Step {
        if self.tabs.contains(&id) {
            Step::Settle
        } else {
            Step::Nothing
        }
    }

    // A status report from the tab.
    pub fn report(&mut self, id: u64, activity: Activity) -> Step {
        if !self.tabs.remove(&id) {
            return Step::Nothing;
        }
        match on_report(activity) {
            Next::Send => Step::Send,
            _ => Step::Nothing,
        }
    }

    // SETTLE after its first output, with no report that decided it.
    pub fn settled(&mut self, id: u64, activity: Activity, reported: bool) -> Step {
        if !self.tabs.remove(&id) {
            return Step::Nothing;
        }
        match on_settled(activity, reported) {
            Next::Send => Step::Send,
            Next::Type => Step::Type,
            Next::Wait | Next::Drop => Step::Nothing,
        }
    }

    // It slept, exited or closed: a later "Continue Them" may wake it.
    pub fn stop(&mut self, id: u64) {
        self.tabs.remove(&id);
    }

    // You typed into the tab, before "Continue Them" or after: it gets no
    // continue from kennel from now on.
    pub fn typed(&mut self, id: u64) {
        self.tabs.remove(&id);
        self.yours.insert(id);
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
        // As this system writes a path under home.
        let ssh = crate::under(home, ".ssh/config");
        let ssh = ssh.to_string_lossy();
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
            said(Tool::Read, &ssh).1,
            crate::shown("wants to read ~/.ssh/config")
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
            doing(Some(&run), false, cwd, home).as_deref(),
            Some("running cargo test")
        );
        let edit = call(Tool::Edit, "/w/auth.ts");
        assert_eq!(
            doing(Some(&edit), false, cwd, home).as_deref(),
            Some("editing auth.ts")
        );
        assert_eq!(doing(None, false, cwd, home), None);
        assert_eq!(
            cut_off_row(Some("running cargo test")),
            "Cut off while running cargo test"
        );
        assert_eq!(cut_off_row(None), "Cut off mid-turn");
    }

    #[test]
    fn a_turn_cut_off_while_waiting_on_you_never_says_its_call_ran() {
        let (cwd, home) = (Path::new("/w"), Path::new("/home/me"));
        let push = call(Tool::Run, "git push --force");
        let doing = |call: Option<&Call>| doing(call, true, cwd, home);
        assert_eq!(
            doing(Some(&push)).as_deref(),
            Some("asking to run git push --force")
        );
        assert_eq!(
            cut_off_row(doing(Some(&push)).as_deref()),
            "Cut off while asking to run git push --force"
        );
        assert_eq!(
            offer(&[("api".into(), doing(Some(&push)))]),
            "api\nCut off while asking to run git push --force when Kennel stopped"
        );
        let edit = call(Tool::Edit, "/w/auth.ts");
        assert_eq!(
            doing(Some(&edit)).as_deref(),
            Some("asking to edit auth.ts")
        );
        assert_eq!(doing(None).as_deref(), Some("waiting on you"));
    }

    #[test]
    fn the_offer_names_each_tab_and_counts_the_rest() {
        let tab = |name: &str, doing: Option<&str>| (name.to_string(), doing.map(String::from));
        assert_eq!(
            offer(&[tab("api", Some("running cargo test"))]),
            "api\nCut off while running cargo test when Kennel stopped"
        );
        assert_eq!(
            offer(&[tab("release notes 0.4", None)]),
            "release notes 0.4\nCut off mid-turn when Kennel stopped"
        );
        assert_eq!(
            offer(&[
                tab("api", Some("running cargo test")),
                tab("web", Some("editing auth.ts"))
            ]),
            "2 tabs cut off. When Kennel stopped, api was running cargo test and web was editing auth.ts."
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
            "5 tabs cut off. When Kennel stopped, a was mid-turn, b was running make, c was mid-turn and 2 more were mid-turn."
        );
    }

    #[test]
    fn tabs_their_brake_holds_are_named_when_they_are_not_continued() {
        assert_eq!(
            braked(&["api".into()]),
            "api not continued. Its brake holds it."
        );
        assert_eq!(
            braked(&["api".into(), "web".into()]),
            "2 tabs not continued. Their brakes hold them."
        );
        assert_eq!(
            unread(&["api".into()]),
            "api not continued. Kennel can't check its brake until it has read the window it goes by."
        );
        assert_eq!(
            unread(&["api".into(), "web".into()]),
            "2 tabs not continued. Kennel can't check their brakes until it has read the windows they go by."
        );
    }

    #[test]
    fn only_agents_at_work_or_waiting_count_as_mid_turn() {
        let spec = |provider, session: Option<&str>, agent: Option<&str>| TabSpec {
            chosen_account: None,
            resume: None,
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
            forked_from: None,
            not_run: None,
            workspace: None,
            pane: None,
            account: None,
        };
        let tabs = [
            (
                spec(Provider::Claude, Some("working"), None),
                true,
                Activity::Working,
            ),
            (
                spec(Provider::Claude, Some("waiting"), None),
                true,
                Activity::Blocked,
            ),
            // Not read yet, so never offered.
            (
                spec(Provider::Codex, Some("codex"), None),
                true,
                Activity::Working,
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
            // Two tabs on one session count once, at work if either is.
            (
                spec(Provider::Claude, Some("working"), None),
                true,
                Activity::Blocked,
            ),
        ];
        let sessions: Vec<(String, bool)> = mid_turn(own_turns(&tabs))
            .into_iter()
            .map(|m| (m.session, m.waiting))
            .collect();
        assert_eq!(
            sessions,
            [("waiting".into(), true), ("working".into(), false)]
        );
    }

    #[test]
    fn two_tabs_on_one_session_count_as_at_work_if_either_is() {
        let (working, waiting) = (
            (claude("s"), true, Activity::Working),
            (claude("s"), true, Activity::Blocked),
        );
        // In either order: a waiting note would make the next start say a
        // call that was running had only been asked for.
        for tabs in [
            [waiting.clone(), working.clone()],
            [working.clone(), waiting.clone()],
        ] {
            let sessions: Vec<(String, bool)> = mid_turn(own_turns(&tabs))
                .into_iter()
                .map(|m| (m.session, m.waiting))
                .collect();
            assert_eq!(sessions, [("s".into(), false)]);
        }
    }

    fn claude(session: &str) -> TabSpec {
        TabSpec {
            chosen_account: None,
            resume: None,
            name: None,
            cwd: "/w".into(),
            provider: Provider::Claude,
            session: Some(session.into()),
            folder: None,
            above: None,
            agent: None,
            note: None,
            pinned: false,
            screen: None,
            brake: None,
            forked_from: None,
            not_run: None,
            workspace: None,
            pane: None,
            account: None,
        }
    }

    // Tabs whose agents wait on you with their own turn, as most do.
    fn own_turns(
        tabs: &[(TabSpec, bool, Activity)],
    ) -> impl Iterator<Item = (&TabSpec, bool, Activity, bool)> {
        tabs.iter()
            .map(|(s, r, a)| (s, *r, *a, *a == Activity::Blocked))
    }

    #[test]
    fn a_turn_running_a_call_while_a_background_agent_asks_is_not_waiting() {
        let tab = claude("s");
        let sessions = |asks| -> Vec<(String, bool)> {
            mid_turn([(&tab, true, Activity::Blocked, asks)].into_iter())
                .into_iter()
                .map(|m| (m.session, m.waiting))
                .collect()
        };
        assert_eq!(sessions(false), [("s".into(), false)]);
        assert_eq!(sessions(true), [("s".into(), true)]);
    }

    // What sync_mid_turn in ui/turns.rs does, against a real state folder.
    fn sync(note: &mut MidTurnNote, dir: &Path, tabs: &[(TabSpec, bool, Activity)]) -> bool {
        let now = mid_turn(own_turns(tabs));
        match note.due(now) {
            Some(due) => {
                kennel::state::save_mid_turn(dir, &due).unwrap();
                true
            }
            None => false,
        }
    }

    #[test]
    fn the_note_of_turns_in_progress_is_written_only_when_it_changes() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("mid-turn.json");
        let mut note = MidTurnNote::default();
        let (a, b) = (claude("a"), claude("b"));
        // Nothing mid-turn at start: nothing to write.
        assert!(!sync(
            &mut note,
            dir.path(),
            &[(a.clone(), true, Activity::Idle)]
        ));
        assert!(!file.exists());
        assert!(sync(
            &mut note,
            dir.path(),
            &[(a.clone(), true, Activity::Working)]
        ));
        // The same again, as every report and every minute ask: no write.
        let same = [
            (a.clone(), true, Activity::Working),
            (b.clone(), true, Activity::Idle),
        ];
        assert!(!sync(&mut note, dir.path(), &same));
        // At work to waiting on you is a change, as it changes the words.
        assert!(sync(
            &mut note,
            dir.path(),
            &[(a.clone(), true, Activity::Blocked)]
        ));
        // Back to idle: the file goes.
        assert!(sync(
            &mut note,
            dir.path(),
            &[(a.clone(), true, Activity::Idle)]
        ));
        assert!(!file.exists());
        assert!(!sync(&mut note, dir.path(), &[(a, true, Activity::Idle)]));
    }

    #[test]
    fn quitting_leaves_the_note_naming_the_turns_it_cut_off() {
        let dir = tempfile::tempdir().unwrap();
        let mut note = MidTurnNote::default();
        let (a, b) = (claude("a"), claude("b"));
        sync(
            &mut note,
            dir.path(),
            &[
                (a.clone(), true, Activity::Working),
                (b.clone(), true, Activity::Blocked),
            ],
        );
        note.quit();
        // The tabs stop on the way out, and their exits still report.
        assert!(!sync(
            &mut note,
            dir.path(),
            &[(a, false, Activity::Idle), (b, false, Activity::Idle)]
        ));
        let left = kennel::state::take_mid_turn(dir.path());
        let left: Vec<(&str, bool)> = left
            .iter()
            .map(|m| (m.session.as_str(), m.waiting))
            .collect();
        assert_eq!(left, [("a", false), ("b", true)]);
    }

    #[test]
    fn continue_goes_into_a_woken_tab_once_it_says_it_is_free() {
        let mut c = Continuing::default();
        // Asleep: woken, then its first output starts the settle.
        assert_eq!(c.ask(1, false, false, Activity::Idle, false), Step::Wake);
        c.woken(1, true);
        assert_eq!(c.started(1), Step::Settle);
        // Its first status report, idle as the tab already was, comes
        // before the settle is over (TerminalEvent::FirstReport): continue
        // goes in, once.
        assert_eq!(c.report(1, Activity::Idle), Step::Send);
        assert_eq!(c.settled(1, Activity::Idle, true), Step::Nothing);
        assert_eq!(c.report(1, Activity::Idle), Step::Nothing);
    }

    #[test]
    fn a_woken_tab_that_never_reports_gets_continue_typed_without_enter() {
        let mut c = Continuing::default();
        assert_eq!(c.ask(1, false, false, Activity::Idle, false), Step::Wake);
        c.woken(1, true);
        assert_eq!(c.started(1), Step::Settle);
        assert_eq!(c.settled(1, Activity::Idle, false), Step::Type);
        // Only once.
        assert_eq!(c.settled(1, Activity::Idle, false), Step::Nothing);
    }

    #[test]
    fn continue_never_goes_into_a_tab_that_is_waiting_working_or_yours() {
        let mut c = Continuing::default();
        // It came back waiting on you, or at work by itself.
        c.ask(1, false, false, Activity::Idle, false);
        assert_eq!(c.report(1, Activity::Blocked), Step::Nothing);
        assert_eq!(c.report(1, Activity::Idle), Step::Nothing);
        c.ask(2, false, false, Activity::Idle, false);
        assert_eq!(c.report(2, Activity::Working), Step::Nothing);
        assert_eq!(c.settled(2, Activity::Idle, true), Step::Nothing);
        // You typed into it, or it slept, exited or closed, first.
        c.ask(3, false, false, Activity::Idle, false);
        c.stop(3);
        assert_eq!(c.started(3), Step::Nothing);
        assert_eq!(c.report(3, Activity::Idle), Step::Nothing);
        assert_eq!(c.settled(3, Activity::Idle, true), Step::Nothing);
        // It could not start: waking it by hand later types nothing.
        c.ask(4, false, false, Activity::Idle, false);
        c.woken(4, false);
        assert_eq!(c.report(4, Activity::Idle), Step::Nothing);
        // Already up and busy, or waiting: nothing at all.
        assert_eq!(c.ask(5, true, true, Activity::Working, true), Step::Nothing);
        assert_eq!(c.ask(6, true, true, Activity::Blocked, true), Step::Nothing);
        assert_eq!(c.report(6, Activity::Idle), Step::Nothing);
    }

    #[test]
    fn a_tab_already_up_and_free_is_continued_at_once_or_after_the_settle() {
        let mut c = Continuing::default();
        assert_eq!(c.ask(1, true, true, Activity::Idle, true), Step::Send);
        assert_eq!(c.report(1, Activity::Idle), Step::Nothing);
        // Up but silent so far.
        assert_eq!(c.ask(2, true, true, Activity::Idle, false), Step::Settle);
        assert_eq!(c.settled(2, Activity::Idle, false), Step::Type);
        // Still starting: its first output starts the settle.
        assert_eq!(c.ask(3, true, false, Activity::Idle, false), Step::Nothing);
        assert_eq!(c.started(3), Step::Settle);
    }

    #[test]
    fn a_tab_you_typed_into_gets_no_continue_before_or_after_the_click() {
        let mut c = Continuing::default();
        // Awake, free and reported, with your draft in its prompt.
        c.typed(1);
        assert_eq!(c.ask(1, true, true, Activity::Idle, true), Step::Nothing);
        // Not reported yet: no settle either.
        assert_eq!(c.ask(1, true, true, Activity::Idle, false), Step::Nothing);
        assert_eq!(c.settled(1, Activity::Idle, false), Step::Nothing);
        // Asleep: it isn't woken for it.
        assert_eq!(c.ask(1, false, false, Activity::Idle, false), Step::Nothing);
        // Typed into while it settled after the click.
        assert_eq!(c.ask(2, true, true, Activity::Idle, false), Step::Settle);
        c.typed(2);
        assert_eq!(c.settled(2, Activity::Idle, false), Step::Nothing);
        assert_eq!(c.report(2, Activity::Idle), Step::Nothing);
        // Slept or exited is not yours: a later click wakes it.
        assert_eq!(c.ask(3, true, false, Activity::Idle, false), Step::Nothing);
        c.stop(3);
        assert_eq!(c.ask(3, false, false, Activity::Idle, false), Step::Wake);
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
