use std::collections::HashMap;

use kennel::keys;
use kennel::term::Activity;

// "Send when the agent is free": one message per tab, written while its
// agent works and typed into the tab the moment its turn ends. Nothing here
// is saved; a queued message lives as long as kennel runs.
//
// It only ever goes in when the agent's own report says its turn is over
// (working, then idle), so it can never land on a permission question: a
// tab waiting on you is blocked, not idle. Typing into the tab yourself
// while the agent works takes the message back as a draft, since what you
// typed and what kennel would type would end up in one prompt.
#[derive(Default)]
pub struct Queue {
    queued: HashMap<u64, String>,
    // What the composer held when it closed without queueing, per tab, and
    // queued messages taken back by typing.
    drafts: HashMap<u64, String>,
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
        let text = text.trim();
        if text.is_empty() {
            self.queued.remove(&tab);
            return false;
        }
        self.queued.insert(tab, text.to_string());
        true
    }

    pub fn set_draft(&mut self, tab: u64, text: &str) {
        if text.trim().is_empty() {
            self.drafts.remove(&tab);
        } else {
            self.drafts.insert(tab, text.to_string());
        }
    }

    // The message to type in, once, when the tab's agent goes from
    // `before` to `after`: only at the end of a turn.
    pub fn due(&mut self, tab: u64, before: Activity, after: Activity) -> Option<String> {
        if before == Activity::Working && after == Activity::Idle {
            self.queued.remove(&tab)
        } else {
            None
        }
    }

    // You typed into the tab while its agent was in `activity`. Answering
    // a question it asked leaves the message queued; typing while it works
    // takes it back as a draft. Returns whether it did.
    pub fn typed(&mut self, tab: u64, activity: Activity) -> bool {
        if activity != Activity::Working {
            return false;
        }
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

#[cfg(test)]
mod tests {
    use super::*;
    use Activity::*;

    #[test]
    fn it_goes_in_once_when_the_turn_ends() {
        let mut q = Queue::default();
        assert!(q.set(1, "  run the tests  "));
        assert_eq!(q.queued(1), Some("run the tests"));
        assert_eq!(q.due(1, Idle, Working), None);
        assert_eq!(q.due(1, Working, Blocked), None);
        assert_eq!(q.due(1, Blocked, Working), None);
        assert_eq!(q.due(1, Working, Idle).as_deref(), Some("run the tests"));
        assert_eq!(q.due(1, Working, Idle), None);
        assert_eq!(q.queued(1), None);
    }

    #[test]
    fn never_on_a_question() {
        let mut q = Queue::default();
        q.set(1, "next");
        // Saying no to a permission question ends the turn straight from
        // blocked. You are at the tab then, so it waits for the next turn.
        assert_eq!(q.due(1, Blocked, Idle), None);
        assert_eq!(q.queued(1), Some("next"));
    }

    #[test]
    fn typing_while_it_works_takes_it_back() {
        let mut q = Queue::default();
        q.set(1, "next");
        assert!(!q.typed(1, Blocked));
        assert_eq!(q.queued(1), Some("next"));
        assert!(q.typed(1, Working));
        assert_eq!(q.queued(1), None);
        assert_eq!(q.draft(1), Some("next"));
        assert_eq!(q.text(1), "next");
        assert_eq!(q.due(1, Working, Idle), None);
        assert!(!q.typed(1, Working));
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
