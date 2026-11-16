use std::collections::{HashMap, HashSet};

use kennel::keys;
use kennel::signs::{Source, Told};
use kennel::term::Activity;

// "Send when the agent is free": one message per tab, written while its
// agent works and typed into the tab once its turn ends, as soon as kennel
// has read the screen for a usage limit (ui/resume.rs). A turn that ended
// on the limit keeps it until the reset, where it goes in place of
// "continue". Nothing here is saved; a queued message lives as long as
// kennel runs.
//
// It only ever goes in when the agent reports that its turn is over
// (working, then idle), so it can never land on a permission question: a
// tab waiting on you is blocked, not idle. A finish read from an agent's
// frames stopping (kennel::signs) is no such report, since an agent that
// asks without ringing its bell stops its spinner just the same, and enter
// there would pick an answer; the message goes back to being a draft then.
// Typing into the tab yourself while the agent works takes the message back
// as a draft, since what you typed and what kennel would type would end up
// in one prompt; so does answering a bell, which may have ended the turn.
#[derive(Default)]
pub struct Queue {
    queued: HashMap<u64, String>,
    // What the composer held when it closed without queueing, per tab, and
    // queued messages taken back by typing.
    drafts: HashMap<u64, String>,
    // Tabs whose queued message is the task their command line could not
    // carry (launch::add_task_or_hold): it goes in at the first status the
    // agent reports itself, if that is idle, as "Continue them" does
    // (turns.rs), not at the end of a turn nobody has started.
    starting: HashSet<u64>,
}

// When a message queued now would go in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum When {
    // The agent is free: it goes in at once.
    Now,
    // When the agent finishes its turn.
    AfterTurn,
    // The agent waits on you; it goes in once you answer and it finishes.
    AfterAnswer,
}

// What a change in an agent's status did to its queued message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Heard {
    Nothing,
    // Its turn ended by its own report: the message goes in.
    Due,
    // You answered its bell or notification, which may have been the end
    // of its turn and what you typed your next prompt: a draft again.
    Answered,
    // Its frames stopped, which may be the end of its turn or a question
    // asked without a bell: a draft again.
    WentQuiet,
}

impl When {
    pub fn of(activity: Activity) -> When {
        match activity {
            Activity::Idle => When::Now,
            Activity::Working => When::AfterTurn,
            Activity::Blocked => When::AfterAnswer,
        }
    }
}

impl Queue {
    pub fn queued(&self, tab: u64) -> Option<&str> {
        self.queued.get(&tab).map(String::as_str)
    }

    pub fn draft(&self, tab: u64) -> Option<&str> {
        self.drafts.get(&tab).map(String::as_str)
    }

    // What the composer opens with: the queued message, else the draft.
    pub fn text(&self, tab: u64) -> String {
        self.queued(tab)
            .or(self.draft(tab))
            .unwrap_or_default()
            .to_string()
    }

    // Queues `text` for the tab, replacing what was queued. Blank text takes
    // the queued message away. Returns whether anything is queued now.
    pub fn set(&mut self, tab: u64, text: &str) -> bool {
        self.drafts.remove(&tab);
        self.starting.remove(&tab);
        let text = text.trim();
        if text.is_empty() {
            self.queued.remove(&tab);
            return false;
        }
        self.queued.insert(tab, text.to_string());
        true
    }

    // A new tab's task, held back from its command line: queued for when
    // its agent first says it is free (see `ready`).
    pub fn set_starting(&mut self, tab: u64, text: &str) -> bool {
        let queued = self.set(tab, text);
        if queued {
            self.starting.insert(tab);
        }
        queued
    }

    // The task held for the tab's start goes, and nothing else queued: its
    // agent never ran, and the tab keeps the task itself (put_to_sleep in
    // ui/tabs.rs).
    pub fn drop_starting(&mut self, tab: u64) {
        if self.starting.remove(&tab) {
            self.queued.remove(&tab);
        }
    }

    // The agent of a tab with a task held for its start reported `activity`
    // itself. Its first report decides: idle, and the task comes due now;
    // anything else, and it waits for the end of that turn like any other
    // queued message.
    pub fn ready(&mut self, tab: u64, activity: Activity) -> bool {
        self.starting.remove(&tab) && activity == Activity::Idle && self.queued.contains_key(&tab)
    }

    pub fn set_draft(&mut self, tab: u64, text: &str) {
        if text.trim().is_empty() {
            self.drafts.remove(&tab);
        } else {
            self.drafts.insert(tab, text.to_string());
        }
    }

    // Whether the tab's queued message comes due as its agent goes from
    // `before` to `after`: only at the end of a turn the agent `reported`
    // itself.
    pub fn due(&self, tab: u64, before: Activity, after: Activity, reported: bool) -> bool {
        reported
            && before == Activity::Working
            && after == Activity::Idle
            && self.queued.contains_key(&tab)
    }

    // The tab's agent went from `before` to `after`, each with where kennel
    // read it, None when the program reported it itself (kennel::signs).
    // Returns what that does to the queued message.
    pub fn heard(&mut self, tab: u64, before: Told, after: Told) -> Heard {
        let answered = before.0 == Activity::Blocked
            && before.1.is_some_and(Source::calls)
            && after.0 == Activity::Idle;
        let went_quiet =
            before.0 == Activity::Working && after == (Activity::Idle, Some(Source::Output));
        if self.due(tab, before.0, after.0, after.1.is_none()) {
            Heard::Due
        } else if answered && self.take_back(tab) {
            Heard::Answered
        } else if went_quiet && self.take_back(tab) {
            Heard::WentQuiet
        } else {
            Heard::Nothing
        }
    }

    // The queued message, taken off to be typed in.
    pub fn take(&mut self, tab: u64) -> Option<String> {
        self.starting.remove(&tab);
        self.queued.remove(&tab)
    }

    // You typed into the tab while its agent was in `activity`; `due` while
    // the message is on its way in, the turn just over. Answering a question
    // the agent asked leaves the message queued; typing while it works, or
    // as the message goes in, takes it back as a draft. Returns whether it
    // did.
    // A task held for the start is taken back too: what you type before the
    // agent is up would end up in one prompt with it.
    pub fn typed(&mut self, tab: u64, activity: Activity, due: bool) -> bool {
        if activity != Activity::Working && !due && !self.starting.contains(&tab) {
            return false;
        }
        self.take_back(tab)
    }

    fn take_back(&mut self, tab: u64) -> bool {
        self.starting.remove(&tab);
        let Some(text) = self.queued.remove(&tab) else {
            return false;
        };
        self.drafts.insert(tab, text);
        true
    }

    // The tab closed: nothing of it is kept.
    pub fn forget(&mut self, tab: u64) {
        self.queued.remove(&tab);
        self.drafts.remove(&tab);
        self.starting.remove(&tab);
    }
}

// The bytes that put `text` into an agent's prompt, without the enter that
// sends it: a bracketed paste, so its new lines stay new lines inside the
// one message. A program that never asked for bracketed paste would take
// each new line as enter, so there the lines are joined with spaces.
pub fn paste(text: &str, bracketed: bool) -> Vec<u8> {
    let text: String = if bracketed {
        text.to_string()
    } else {
        text.split(['\r', '\n'])
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .collect::<Vec<_>>()
            .join(" ")
    };
    // Control characters other than new lines and tabs would reach the
    // program as keys.
    let clean: String = text
        .chars()
        .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
        .collect();
    keys::paste(&clean, bracketed)
}

// A set's task for a shell tab or an agent that takes none on its command
// line (kennel::sets): typed in once the program has printed something
// (TerminalView::write_once_started), on one line and with no control
// characters at all, so no enter goes with it, nor a tab that would
// complete, and nothing runs until you press enter yourself. None for a
// blank one.
pub fn typed_line(text: &str) -> Option<Vec<u8>> {
    let line = text
        .split(|c: char| c.is_control())
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    (!line.is_empty()).then(|| line.into_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use Activity::*;

    #[test]
    fn a_sets_shell_line_is_typed_but_never_entered() {
        assert_eq!(typed_line("bun run dev").unwrap(), b"bun run dev");
        let typed = typed_line("  bun run dev\n\rrm -rf build\t\x1b[A\x03 ").unwrap();
        assert_eq!(typed, b"bun run dev rm -rf build [A");
        assert!(!typed.iter().any(|b| b.is_ascii_control()));
        assert_eq!(typed_line(" \n\t "), None);
    }

    #[test]
    fn it_goes_in_once_when_the_turn_ends() {
        let mut q = Queue::default();
        assert!(q.set(1, "  run the tests  "));
        assert_eq!(q.queued(1), Some("run the tests"));
        assert!(!q.due(1, Idle, Working, true));
        assert!(!q.due(1, Working, Blocked, true));
        assert!(!q.due(1, Blocked, Working, true));
        assert!(q.due(1, Working, Idle, true));
        assert_eq!(q.heard(1, (Working, None), (Idle, None)), Heard::Due);
        assert_eq!(q.take(1).as_deref(), Some("run the tests"));
        assert!(!q.due(1, Working, Idle, true));
        assert_eq!(q.heard(1, (Working, None), (Idle, None)), Heard::Nothing);
        assert_eq!(q.take(1), None);
    }

    #[test]
    fn never_on_a_question() {
        let mut q = Queue::default();
        q.set(1, "next");
        // Saying no to a permission question ends the turn straight from
        // blocked. You are at the tab then, so it waits for the next turn.
        assert!(!q.due(1, Blocked, Idle, true));
        assert_eq!(q.heard(1, (Blocked, None), (Idle, None)), Heard::Nothing);
        assert_eq!(q.queued(1), Some("next"));
    }

    // An agent that shows a numbered allow or deny menu without ringing its
    // bell stops its spinner, and that reads as finished. Enter there would
    // pick the highlighted answer, so the message is never typed in.
    #[test]
    fn never_at_a_finish_read_from_the_frames_stopping() {
        let mut q = Queue::default();
        q.set(1, "next");
        assert!(!q.due(1, Working, Idle, false));
        assert_eq!(
            q.heard(
                1,
                (Working, Some(Source::Output)),
                (Idle, Some(Source::Output))
            ),
            Heard::WentQuiet
        );
        assert_eq!(q.queued(1), None);
        assert_eq!(q.draft(1), Some("next"));
        // A finish the program reports after kennel read it working is its
        // own word, so that one goes in.
        q.set(2, "then this");
        assert_eq!(
            q.heard(2, (Working, Some(Source::Output)), (Idle, None)),
            Heard::Due
        );
        assert_eq!(q.queued(2), Some("then this"));
    }

    #[test]
    fn typing_while_it_works_takes_it_back() {
        let mut q = Queue::default();
        q.set(1, "next");
        assert!(!q.typed(1, Blocked, false));
        assert!(!q.typed(1, Idle, false));
        assert_eq!(q.queued(1), Some("next"));
        assert!(q.typed(1, Working, false));
        assert_eq!(q.queued(1), None);
        assert_eq!(q.draft(1), Some("next"));
        assert_eq!(q.text(1), "next");
        assert!(!q.due(1, Working, Idle, true));
        assert!(!q.typed(1, Working, false));
        // Typed just as the turn ended, before it went in.
        q.set(2, "then this");
        assert!(q.typed(2, Idle, true));
        assert_eq!(q.draft(2), Some("then this"));
    }

    #[test]
    fn answering_a_bell_takes_it_back_so_it_is_never_stuck() {
        let mut q = Queue::default();
        let rang = (Blocked, Some(Source::Bell));
        assert_eq!(q.heard(1, rang, (Idle, None)), Heard::Nothing);
        q.set(1, "next");
        // Ringing while it works isn't an answer.
        assert_eq!(
            q.heard(1, (Working, Some(Source::Output)), rang),
            Heard::Nothing
        );
        assert_eq!(q.heard(1, rang, (Idle, None)), Heard::Answered);
        assert_eq!(q.queued(1), None);
        assert_eq!(q.draft(1), Some("next"));
        assert_eq!(q.heard(1, rang, (Idle, None)), Heard::Nothing);
        // A notification calls you the same way.
        q.set(2, "next");
        let notified = (Blocked, Some(Source::Notice));
        assert_eq!(q.heard(2, notified, (Idle, None)), Heard::Answered);
        // A question the program reported itself is answered with the
        // message still queued for the end of the turn.
        q.set(3, "next");
        assert_eq!(q.heard(3, (Blocked, None), (Idle, None)), Heard::Nothing);
        assert_eq!(q.queued(3), Some("next"));
    }

    #[test]
    fn blank_removes_and_drafts_give_way() {
        let mut q = Queue::default();
        q.set_draft(2, "half a thought");
        assert_eq!(q.text(2), "half a thought");
        assert!(q.set(2, "whole"));
        assert_eq!(q.draft(2), None);
        assert!(!q.set(2, " \n "));
        assert_eq!(q.text(2), "");
        q.set_draft(2, "  ");
        assert_eq!(q.draft(2), None);
        q.set(3, "x");
        q.set_draft(3, "y");
        q.forget(3);
        assert_eq!((q.queued(3), q.draft(3)), (None, None));
    }

    #[test]
    fn a_task_held_from_the_command_line_goes_in_once_the_agent_first_says_it_is_free() {
        let mut q = Queue::default();
        let brief = "Go on with a task.\nAsked first: fix \"login\" & signup";
        assert!(q.set_starting(1, brief));
        assert_eq!(q.queued(1), Some(brief));
        assert!(q.ready(1, Idle));
        assert_eq!(q.take(1).as_deref(), Some(brief));
        assert!(!q.ready(1, Idle));
        // Busy at its first report, it waits for that turn's end instead.
        q.set_starting(2, brief);
        assert!(!q.ready(2, Working));
        assert!(!q.ready(2, Idle));
        assert!(q.due(2, Working, Idle, true));
        // Typing before the agent is up takes it back as a draft.
        q.set_starting(3, brief);
        assert!(q.typed(3, Idle, false));
        assert_eq!(q.draft(3), Some(brief));
        assert!(!q.ready(3, Idle));
        // Blank holds nothing.
        assert!(!q.set_starting(4, "  "));
        assert!(!q.ready(4, Idle));
    }

    #[test]
    fn dropping_a_start_s_task_leaves_a_message_queued_by_hand() {
        let mut q = Queue::default();
        q.set_starting(1, "the brief");
        q.drop_starting(1);
        assert_eq!(q.queued(1), None);
        assert!(!q.ready(1, Idle));
        // Queued by hand over it, it is a message like any other.
        q.set_starting(2, "the brief");
        q.set(2, "mine");
        q.drop_starting(2);
        assert_eq!(q.queued(2), Some("mine"));
    }

    #[test]
    fn when_follows_the_agent() {
        assert_eq!(When::of(Idle), When::Now);
        assert_eq!(When::of(Working), When::AfterTurn);
        assert_eq!(When::of(Blocked), When::AfterAnswer);
    }

    #[test]
    fn pasted_bracketed_or_joined() {
        assert_eq!(
            paste("fix it\nthen test", true),
            b"\x1b[200~fix it\rthen test\x1b[201~"
        );
        assert_eq!(paste(" fix it \n\n then test ", false), b"fix it then test");
        // An escape typed into the message never reaches the program.
        assert_eq!(paste("a\x1b[201~b\x07", true), b"\x1b[200~a[201~b\x1b[201~");
    }
}
