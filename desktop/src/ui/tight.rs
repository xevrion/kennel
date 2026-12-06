//! Idle tabs put to sleep while the machine is short of memory. Whether it
//! is comes with each memory reading (meter.rs), and where the system says
//! so the moment it happens (platform::memory::tight_signals), from that
//! too, so a hidden kennel needs no timer to hear it. While memory stays
//! tight, the tab idle longest goes to sleep, one at a time and a little
//! apart, so the memory one freed shows before the next goes, until it
//! eases or no tab may go. Only tabs that wake into the very session they
//! ran go: never a shell, or an agent that can't resume by its id.

use std::time::{Duration, Instant};

use futures_lite::StreamExt;
use gpui_kit::*;

use kennel::agents::Agent;
use kennel::launch;

use super::toasts::{Act, Note};
use super::workspace::Workspace;
use crate::app::{Idle, Slept, Tab};
use crate::attention::What;
use crate::platform::memory;
use crate::procs;

// Two tabs go at least this far apart, so a reading between them shows
// what the first one freed.
const APART: Duration = Duration::from_secs(10);
// After a tab went, kennel looks again this long after, while memory stays
// tight. Past APART, so the look is never too early to act on.
const AGAIN: Duration = Duration::from_secs(12);
// How long a tab has printed nothing before memory running low may put it
// to sleep. A tab you left a moment ago is likely one you come back to,
// and memory can stay low for hours on a small machine.
const QUIET_TIGHT: Duration = Duration::from_secs(5 * 60);

#[derive(Default)]
pub struct Tight {
    // Whether kennel listens for the system to say memory got tight: the
    // setting is on. `signals` stays None where the system never says.
    listening: bool,
    signals: Option<Task<()>>,
    // The look again after a tab went, while memory stays tight.
    again: Option<Task<()>>,
    // When the last tab went for it.
    last: Option<Instant>,
    // The tabs put to sleep since memory last got tight, for the toast.
    slept: Vec<u64>,
}

// A running tab, as the choice of which to sleep sees it.
#[derive(Clone, Copy, Debug)]
pub struct Candidate {
    pub id: u64,
    pub idle: Idle,
    // Text you typed and haven't sent: in its terminal, in the composer
    // open on it, or a message queued for it.
    pub unsent: bool,
    // Its brake's esc on its way, or a copy of its folder for undo being
    // taken or waited on.
    pub held: bool,
    // Waking it would not bring back the session it ran (wakes_as_it_was).
    pub fresh: bool,
}

// Whether waking the tab brings back the very session it ran. A shell
// starts over in its first folder, without the folder it was cd'd into,
// what it set or its history. An agent with no resume starts a new
// conversation, and one that resumes only with something like --continue
// goes on with the folder's latest session, which may be another tab's.
// `agent` is the tab's agent, found by its name.
pub fn wakes_as_it_was(tab: &Tab, agent: Option<&Agent>) -> bool {
    if tab.spec.is_shell() {
        return false;
    }
    let session = tab.spec.session.as_deref();
    match tab.spec.agent {
        Some(_) => agent.is_some_and(|a| {
            a.resume_with_id.is_some() && session.is_some_and(launch::is_session_id)
        }),
        None => tab.resumable(),
    }
}

// What outside a tab's own terminal keeps it awake while memory is low.
pub struct Holds<'a> {
    // The tab the composer is open on.
    pub composer: Option<u64>,
    pub queued: &'a dyn Fn(u64) -> bool,
    pub braking: &'a dyn Fn(u64) -> bool,
    pub copying: &'a dyn Fn(u64) -> bool,
}

// A running tab as choose sees it: `typed` is text in its own terminal
// not yet sent.
pub fn candidate(id: u64, idle: Idle, typed: bool, fresh: bool, holds: &Holds) -> Candidate {
    Candidate {
        id,
        idle,
        unsent: typed || holds.composer == Some(id) || (holds.queued)(id),
        held: (holds.braking)(id) || (holds.copying)(id),
        fresh,
    }
}

// The tab to put to sleep now, if memory is tight: the one idle longest of
// those that may sleep (Idle::may_sleep, quiet for QUIET_TIGHT at least),
// none with unsent text or something in progress, none that would wake
// into a new session, and none while the last one went less than APART ago.
pub fn choose(
    tight: Option<bool>,
    since_last: Option<Duration>,
    tabs: &[Candidate],
) -> Option<u64> {
    if tight != Some(true) || since_last.is_some_and(|since| since < APART) {
        return None;
    }
    tabs.iter()
        .filter(|tab| !tab.unsent && !tab.held && !tab.fresh && tab.idle.may_sleep(QUIET_TIGHT))
        .max_by_key(|tab| tab.idle.quiet)
        .map(|tab| tab.id)
}

impl Workspace {
    // Listens while the setting is on, and lets go when it is turned off.
    pub(super) fn sync_tight(&mut self, cx: &mut Context<Workspace>) {
        let want = self.prefs.sleep_tight;
        if want == self.tight.listening {
            return;
        }
        self.tight.listening = want;
        if !want {
            self.tight = Tight::default();
            return;
        }
        self.tight.signals = memory::tight_signals().map(|mut signals| {
            cx.spawn(async move |this, cx| {
                while signals.next().await.is_some() {
                    if this.update(cx, |this, cx| this.read_tight(cx)).is_err() {
                        break;
                    }
                }
            })
        });
    }

    // A fresh reading, which puts a tab to sleep if memory is still tight.
    fn read_tight(&mut self, cx: &mut Context<Workspace>) {
        if self.kennel.running_count() == 0 {
            return;
        }
        let roots = self.roots(cx);
        cx.spawn(async move |this, cx| {
            let sample = cx
                .background_spawn(async move { procs::sample(&roots) })
                .await;
            let _ = this.update(cx, |this, cx| this.took(sample, false, cx));
        })
        .detach();
    }

    // What a reading said of memory (meter.rs, took): tight, the tab idle
    // longest goes to sleep and kennel looks again a little later. Whether
    // a tab went.
    pub(super) fn ease_tight(&mut self, tight: Option<bool>, cx: &mut Context<Workspace>) -> bool {
        if !self.prefs.sleep_tight {
            return false;
        }
        if tight == Some(false) {
            self.tight.slept.clear();
            self.tight.again = None;
            return false;
        }
        let now = Instant::now();
        let tabs = self.tight_candidates(now, cx);
        let since = self
            .tight
            .last
            .map(|last| now.saturating_duration_since(last));
        let Some(id) = choose(tight, since, &tabs) else {
            return false;
        };
        let quiet = tabs.iter().find(|t| t.id == id).map(|t| t.idle.quiet);
        if !self.sleep_for_memory(id, quiet.unwrap_or_default(), cx) {
            return false;
        }
        self.tight.last = Some(now);
        self.tight.slept.push(id);
        self.tight.again = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(AGAIN).await;
            let _ = this.update(cx, |this, cx| {
                this.tight.again = None;
                this.read_tight(cx);
            });
        }));
        self.say_tight(cx);
        true
    }

    fn tight_candidates(&self, now: Instant, cx: &App) -> Vec<Candidate> {
        let holds = Holds {
            composer: self.prompts.composer.as_ref().map(|c| c.tab),
            queued: &|id| self.prompts.queue.queued(id).is_some(),
            braking: &|id| self.braking(id),
            copying: &|id| {
                let folder = self.kennel.by_id(id).map(|t| t.spec.cwd.as_path());
                folder.is_some_and(|folder| self.keeper.busy_for(id, folder))
            },
        };
        let k = &self.kennel;
        (0..k.tabs.len())
            .filter_map(|index| {
                let idle = self.idle_of(index, now, cx)?;
                let tab = &k.tabs[index];
                let typed = tab.view().is_some_and(|v| v.read(cx).unsent());
                let agent = tab.spec.agent.as_deref().and_then(|name| k.agent(name));
                let fresh = !wakes_as_it_was(tab, agent);
                Some(candidate(tab.id, idle, typed, fresh, &holds))
            })
            .collect()
    }

    // As sleeping it by hand does, without moving focus: the tab is never
    // the one you're on. Its card says why it sleeps.
    fn sleep_for_memory(&mut self, id: u64, quiet: Duration, cx: &mut Context<Workspace>) -> bool {
        let freed = self.kennel.by_id(id).and_then(|tab| self.memory(tab, cx));
        self.keep_screen(id, cx);
        let Some(tab) = self.kennel.by_id_mut(id).filter(|t| t.running()) else {
            return false;
        };
        tab.stop();
        tab.slept = Some(Slept {
            after: quiet,
            freed,
            tight: true,
        });
        self.prompts_stopped(id, false, cx);
        self.resume_stopped(id, cx);
        self.sync_awake(cx);
        self.attend(id, What::Slept(quiet), cx);
        true
    }

    // One quiet toast for the whole stretch of tight memory, naming every
    // tab still asleep from it, which grows as more go. With the window
    // closed it would wait and say it late; the inbox has them.
    fn say_tight(&mut self, cx: &mut Context<Workspace>) {
        let k = &self.kennel;
        self.tight
            .slept
            .retain(|&id| k.by_id(id).is_some_and(|t| !t.awake()));
        if !self.has_window() || self.tight.slept.is_empty() {
            return;
        }
        let names: Vec<String> = (self.tight.slept.iter())
            .filter_map(|&id| k.by_id(id).map(|t| t.name()))
            .collect();
        let ids = self.tight.slept.clone();
        self.notice(Note::Slept, tight_toast(&names), Some(Act::Wake(ids)), cx);
    }
}

// "Memory is low, so api and docs went to sleep".
fn tight_toast(names: &[String]) -> String {
    let tabs = match names {
        [] => return String::new(),
        [one] => one.clone(),
        [first, second] => format!("{first} and {second}"),
        [first, second, third] => format!("{first}, {second} and {third}"),
        [first, second, rest @ ..] => format!("{first}, {second} and {} more", rest.len()),
    };
    format!("Memory is low, so {tabs} went to sleep")
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use kennel::agents::Agent;
    use kennel::provider::Provider;
    use kennel::state::TabSpec;
    use kennel::term::Activity;

    use super::{
        AGAIN, Candidate, Holds, Idle, QUIET_TIGHT, Tab, candidate, choose, tight_toast,
        wakes_as_it_was,
    };

    const MIN: Duration = Duration::from_secs(60);

    // A tab in the background, idle for `quiet`, that sleeping kills
    // nothing in.
    fn idle(id: u64, quiet: Duration) -> Candidate {
        Candidate {
            id,
            idle: Idle {
                active: false,
                activity: Activity::Idle,
                quiet,
                busy: Some(false),
                resumable: true,
                armed: false,
            },
            unsent: false,
            held: false,
            fresh: false,
        }
    }

    fn tab(provider: Provider, agent: Option<&str>, session: Option<&str>) -> Tab {
        let spec = TabSpec {
            chosen_account: None,
            resume: None,
            name: None,
            cwd: "/home/me/api".into(),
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
        Tab::new(1, spec)
    }

    #[test]
    fn tight_memory_sleeps_the_tab_idle_longest_first() {
        let tabs = [idle(1, 5 * MIN), idle(2, 90 * MIN), idle(3, 20 * MIN)];
        assert_eq!(choose(Some(true), None, &tabs), Some(2));
        // The next goes only once the first had time to free its memory.
        let rest = [tabs[0], tabs[2]];
        assert_eq!(
            choose(Some(true), Some(Duration::from_secs(4)), &rest),
            None
        );
        assert_eq!(choose(Some(true), Some(AGAIN), &rest), Some(3));
    }

    #[test]
    fn nothing_sleeps_while_memory_is_fine_or_unknown() {
        let tabs = [idle(1, 90 * MIN)];
        assert_eq!(choose(Some(false), None, &tabs), None);
        assert_eq!(choose(None, None, &tabs), None);
    }

    #[test]
    fn tight_memory_never_sleeps_a_tab_in_use_or_in_the_middle_of_something() {
        let long = 90 * MIN;
        let mut active = idle(1, long);
        active.idle.active = true;
        let mut working = idle(2, long);
        working.idle.activity = Activity::Working;
        let mut waiting = idle(3, long);
        waiting.idle.activity = Activity::Blocked;
        let mut unsent = idle(4, long);
        unsent.unsent = true;
        let mut copying = idle(5, long);
        copying.held = true;
        let mut running = idle(6, long);
        running.idle.busy = Some(true);
        let mut unread = idle(7, long);
        unread.idle.busy = None;
        let mut armed = idle(8, long);
        armed.idle.armed = true;
        let mut unresumable = idle(9, long);
        unresumable.idle.resumable = false;
        // Printed something a few minutes ago: likely one you come back to.
        let just_now = idle(10, QUIET_TIGHT - Duration::from_secs(1));
        let mut fresh = idle(12, long);
        fresh.fresh = true;
        let tabs = [
            active,
            working,
            waiting,
            unsent,
            copying,
            running,
            unread,
            armed,
            unresumable,
            just_now,
            fresh,
        ];
        assert_eq!(choose(Some(true), None, &tabs), None);
        // One that may go, idle less long than all of them, is the one.
        let mut all = tabs.to_vec();
        all.push(idle(11, QUIET_TIGHT));
        assert_eq!(choose(Some(true), None, &all), Some(11));
    }

    #[test]
    fn only_a_tab_that_wakes_into_its_own_session_counts_as_coming_back() {
        let id = "0b7c2a52-2f7e-4bd1-9d0e-6a1c1f0e2d33";
        let by_id = Agent {
            name: "pi".into(),
            command: "pi".into(),
            resume: Some("pi --continue".into()),
            command_with_id: Some("pi --session {id}".into()),
            resume_with_id: Some("pi --resume {id}".into()),
            ..Agent::default()
        };
        let by_folder = Agent {
            resume: Some("aider --continue".into()),
            ..Agent::default()
        };
        let never = Agent::default();
        let shell = Provider::Shell;
        assert!(wakes_as_it_was(
            &tab(Provider::Claude, None, Some(id)),
            None
        ));
        assert!(wakes_as_it_was(&tab(Provider::Codex, None, Some(id)), None));
        assert!(wakes_as_it_was(
            &tab(shell, Some("pi"), Some(id)),
            Some(&by_id)
        ));
        let comes_back_new = [
            // A shell starts over in its first folder.
            (tab(shell, None, None), None),
            // Codex before it wrote its id starts a new session.
            (tab(Provider::Codex, None, None), None),
            // An agent goes on with the folder's latest session, a new one,
            // or isn't known any more.
            (tab(shell, Some("aider"), Some(id)), Some(&by_folder)),
            (tab(shell, Some("pi"), None), Some(&by_id)),
            (tab(shell, Some("pi"), Some("not an id")), Some(&by_id)),
            (tab(shell, Some("echo"), None), Some(&never)),
            (tab(shell, Some("gone"), Some(id)), None),
        ];
        for (tab, agent) in &comes_back_new {
            assert!(!wakes_as_it_was(tab, *agent), "{:?}", tab.spec);
        }
    }

    #[test]
    fn the_composer_a_queued_message_a_brake_and_a_copy_each_keep_a_tab_awake() {
        let long = idle(0, 90 * MIN).idle;
        let holds = Holds {
            composer: Some(2),
            queued: &|id| id == 3,
            braking: &|id| id == 4,
            copying: &|id| id == 5,
        };
        let tabs: Vec<Candidate> = (1..=7)
            .map(|id| candidate(id, long, id == 6, id == 7, &holds))
            .collect();
        let kept = |id: u64| {
            let tab = tabs[id as usize - 1];
            (tab.unsent, tab.held, tab.fresh)
        };
        assert_eq!(kept(1), (false, false, false));
        assert_eq!(kept(2), (true, false, false));
        assert_eq!(kept(3), (true, false, false));
        assert_eq!(kept(4), (false, true, false));
        assert_eq!(kept(5), (false, true, false));
        assert_eq!(kept(6), (true, false, false));
        assert_eq!(kept(7), (false, false, true));
        assert_eq!(choose(Some(true), None, &tabs), Some(1));
        assert_eq!(choose(Some(true), None, &tabs[1..]), None);
    }

    // What keeps a tab awake comes from the workspace and its terminal, and
    // each is a field read nowhere else, so this checks the code that reads
    // them: one cut leaves the tests above passing and a tab slept.
    #[test]
    fn every_hold_and_the_setting_reach_the_choice() {
        let body = |text: &'static str, name: &str| {
            let at = text.find(name).unwrap_or_else(|| panic!("no {name}"));
            let rest = &text[at..];
            &rest[..rest.find("\n    }\n").unwrap()]
        };
        let here = include_str!("tight.rs");
        let gathers = body(here, "fn tight_candidates(");
        for read in [
            "composer: self.prompts.composer.as_ref().map(|c| c.tab),",
            "queued: &|id| self.prompts.queue.queued(id).is_some(),",
            "braking: &|id| self.braking(id),",
            "self.keeper.busy_for(id, folder)",
            "let typed = tab.view().is_some_and(|v| v.read(cx).unsent());",
            "let fresh = !wakes_as_it_was(tab, agent);",
            "Some(candidate(tab.id, idle, typed, fresh, &holds))",
        ] {
            assert!(gathers.contains(read), "tight_candidates lost {read}");
        }
        let eases = body(here, "pub(super) fn ease_tight(");
        let off = "if !self.prefs.sleep_tight {\n            return false;\n        }";
        let chooses = eases.find("choose(").expect("ease_tight chooses nothing");
        assert!(
            eases.find(off).is_some_and(|at| at < chooses),
            "turning the setting off no longer stops sleeping"
        );
        let terminal = include_str!("../terminal/mod.rs");
        let input = body(terminal, "fn input(");
        assert!(input.contains("self.unsent = unsent_after(self.unsent, &bytes, edits);"));
        let heard = body(terminal, "fn heard(");
        assert!(heard.contains("unsent_heard(self.unsent, self.own, own, self.status.reported())"));
        assert!(heard.contains("self.own = own;"));
        let unsent = body(terminal, "pub fn unsent(");
        assert!(unsent.contains("self.unsent != Unsent::Nothing"));
    }

    #[test]
    fn the_toast_names_the_tabs_that_went() {
        let names = |list: &[&str]| list.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(
            tight_toast(&names(&["api"])),
            "Memory is low, so api went to sleep"
        );
        assert_eq!(
            tight_toast(&names(&["api", "docs"])),
            "Memory is low, so api and docs went to sleep"
        );
        assert_eq!(
            tight_toast(&names(&["api", "docs", "web"])),
            "Memory is low, so api, docs and web went to sleep"
        );
        assert_eq!(
            tight_toast(&names(&["api", "docs", "web", "cli"])),
            "Memory is low, so api, docs and 2 more went to sleep"
        );
    }
}
