// Programs in a tab that ring the doorbell (doorbell.rs). Each run of a tab
// gets a secret of its own, KENNEL_TAB_TOKEN, kept only here and in that
// tab's environment: a claude tab's status line reports with it, and a
// request from a tab is named by it. A request from a tab to open a tab or
// a session waits for your yes, in a question that starts on no, which the
// y key doesn't answer, so keys meant for a prompt don't open anything.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use gpui_kit::*;
use kennel::launch::Launch;
use kennel::paths::tilde;
use kennel::text::fit;

use super::workspace::{Overlay, Workspace};
use crate::app::{Confirm, Kennel};
use crate::doorbell::{self, Asked, Asks, Resume, Who};

// After you say no to a tab's request, its next ones are turned away
// without asking for this long, so a program that asks over and over can't
// keep a question in front of you.
const QUIET: Duration = Duration::from_secs(60);

#[derive(Default)]
pub struct Callers {
    // Each tab's secret for the run it is in, by tab id.
    tokens: HashMap<u64, String>,
    // When you last said no to a request, by the tab it came from; None for
    // a program kennel couldn't place in a tab.
    refused: HashMap<Option<u64>, Instant>,
}

impl Workspace {
    // A new secret for the run about to start, replacing the last run's.
    pub(super) fn mark_tab(&mut self, index: usize, launch: &mut Launch) {
        let id = self.kennel.tabs[index].id;
        let token = uuid::Uuid::new_v4().simple().to_string();
        launch.env.retain(|(name, _)| name != doorbell::TOKEN_VAR);
        launch.env.push((doorbell::TOKEN_VAR.into(), token.clone()));
        self.callers.tokens.insert(id, token);
    }

    // The tab whose current run has this secret.
    pub(super) fn tab_with_token(&self, token: &str) -> Option<u64> {
        let found = self.callers.tokens.iter().find(|(_, t)| *t == token);
        found.map(|(&id, _)| id)
    }

    // The tab a request came from: by its secret, else the tab whose
    // program is the caller or one of its parents.
    fn tab_that_asked(&self, who: &Who, cx: &App) -> Option<u64> {
        if let Some(id) = who.token.as_deref().and_then(|t| self.tab_with_token(t)) {
            return Some(id);
        }
        let roots = self.roots(cx);
        who.line.iter().find_map(|pid| {
            roots
                .iter()
                .find(|(_, root)| root == pid)
                .map(|&(id, _)| id)
        })
    }

    // An open or a session a program in a tab asked for: the window comes up
    // with the question, and the program hears that kennel asks you, or
    // why not.
    pub fn asked_from_tab(this: &Entity<Workspace>, asked: Asked, cx: &mut App) {
        let (tab, why) = {
            let workspace = this.read(cx);
            let tab = workspace.tab_that_asked(&asked.who, cx);
            (tab, workspace.why_not_ask(tab))
        };
        if let Some(why) = why {
            asked.answer(Err(why));
            return;
        }
        asked.answer(Ok(()));
        let asks = asked.asks;
        Workspace::reveal(this, cx, move |this, window, cx| {
            this.confirm(Confirm::FromTab { asks, tab }, window, cx)
        });
    }

    // One question at a time, and none for a while about a tab you just
    // said no to.
    fn why_not_ask(&self, tab: Option<u64>) -> Option<&'static str> {
        if let Some(Overlay::Confirm(dialog)) = &self.overlay
            && matches!(dialog.kind, Confirm::FromTab { .. } | Confirm::Quit)
        {
            return Some(
                "kennel is asking you about something else; ask again once you have answered",
            );
        }
        let said_no = self.callers.refused.get(&tab);
        if said_no.is_some_and(|at| at.elapsed() < QUIET) {
            return Some("you said no to this tab a moment ago");
        }
        None
    }

    // Your answer to a request from a tab.
    pub(super) fn answered_tab(
        &mut self,
        asks: Asks,
        tab: Option<u64>,
        yes: bool,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        if !yes {
            self.callers.refused.insert(tab, Instant::now());
            return;
        }
        match asks {
            Asks::Open(open) => self.open_dir(open, window, cx),
            Asks::Session(resume) => self.resume_asked(resume, window, cx),
        }
    }

    // The tab that has the session, or a new one for it. Finding its
    // transcript can walk all of ~/.codex/sessions, so not on this thread.
    pub(super) fn resume_asked(
        &mut self,
        resume: Resume,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        cx.spawn_in(window, async move |this, cx| {
            let session = cx.background_spawn(async move { resume.session() }).await;
            let _ = this.update_in(cx, |this, window, cx| this.open_asked(session, window, cx));
        })
        .detach();
    }
}

// The question about a request from a tab: its title, its body and its yes.
pub(super) fn words(
    kennel: &Kennel,
    asks: &Asks,
    tab: Option<u64>,
) -> (String, String, &'static str) {
    let who = match tab.and_then(|id| kennel.by_id(id)) {
        Some(tab) => format!("“{}”", fit(&tab.name(), 30)),
        None => "A program in a tab".into(),
    };
    let careful = "Say yes only if you meant this: an agent can be led into asking by \
                   something it read.";
    match asks {
        Asks::Open(open) => {
            let dir = tilde(&open.dir, &kennel.home);
            let what = match &open.program {
                Some(program) => format!("It would run {} in {dir}", program.label()),
                None => format!("It would open a tab in {dir}"),
            };
            let task = match open.task.as_deref().and_then(|t| t.lines().next()) {
                Some(line) => format!(", with the task “{}”", fit(line, 60)),
                None => String::new(),
            };
            (
                format!("{who} asks to open a tab"),
                format!("{what}{task}. {careful}"),
                "Open tab",
            )
        }
        Asks::Session(resume) => (
            format!("{who} asks to open a session"),
            format!(
                "“{}”, a {} session in {}. {careful}",
                fit(&resume.title, 40),
                resume.provider.label(),
                tilde(&resume.dir, &kennel.home)
            ),
            "Open session",
        ),
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use kennel::agents::Program;
    use kennel::provider::Provider;
    use kennel::state::TabSpec;

    // Not super::*: that brings in GPUI's own test attribute.
    use super::{Kennel, words};
    use crate::doorbell::{Asks, Open, Resume};

    fn kennel() -> Kennel {
        let missing = PathBuf::from("/nonexistent/kennel-state");
        let (mut kennel, _) = Kennel::load(missing, "/home/me".into(), "/".into());
        let spec = TabSpec {
            name: Some("api".into()),
            cwd: "/home/me/api".into(),
            provider: Provider::Claude,
            session: None,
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
        };
        kennel.insert(spec, None);
        kennel
    }

    #[test]
    fn the_question_names_the_tab_what_would_run_and_where() {
        let k = kennel();
        let api = k.tabs[0].id;
        let open = Open {
            dir: "/home/me/web".into(),
            program: Some(Program::Builtin(Provider::Codex)),
            name: None,
            folder: None,
            task: Some("delete the old branches\nand push".into()),
        };
        let (title, body, yes) = words(&k, &Asks::Open(open.clone()), Some(api));
        assert_eq!(title, "“api” asks to open a tab");
        assert!(
            body.starts_with(
                "It would run codex in ~/web, with the task “delete the old branches”."
            ),
            "{body}"
        );
        assert!(body.contains("led into asking"));
        assert_eq!(yes, "Open tab");
        // A tab kennel couldn't name, and the agent new tabs start with.
        let plain = Open {
            program: None,
            task: None,
            ..open
        };
        let (title, body, _) = words(&k, &Asks::Open(plain), None);
        assert_eq!(title, "A program in a tab asks to open a tab");
        assert!(body.starts_with("It would open a tab in ~/web."), "{body}");
        let resume = Resume {
            provider: Provider::Claude,
            id: "2f0c9a4e-1b2d-4c3e-8f90-a1b2c3d4e5f6".into(),
            title: "make the sidebar remember".into(),
            config: "/home/me/.claude".into(),
            dir: "/home/me/api".into(),
        };
        let (title, body, yes) = words(&k, &Asks::Session(resume), Some(api));
        assert_eq!(title, "“api” asks to open a session");
        assert!(body.starts_with("“make the sidebar remember”, a claude session in ~/api."));
        assert_eq!(yes, "Open session");
    }
}
