//! A shell tab brings back the program that said how to resume it (OSC
//! 7577, kennel::resume). The tab's terminal reports the record it holds
//! (terminal/resume.rs); it is stored with the tab in tabs.json while the
//! program runs, and when kennel starts the tab again the program is run
//! once, as a job of sh with its words as arguments, and the shell comes
//! after it (kennel::launch::resumed).
//!
//! The record is used up when it is run, before the program starts: one that
//! failed, or that was followed by a crash, is never run again. A program
//! that resumed is expected to report again, as the spec asks, and that
//! report is the next record.

use kennel::launch;
use kennel::platform;
use kennel::resume::Record;
use kennel::text::fit;

use super::workspace::Workspace;
use crate::app::Starting;
use gpui_kit::Context;

// What starting a tab does with the record it holds.
#[derive(Debug, PartialEq, Eq)]
enum Plan {
    // Leaves it stored and runs nothing: the setting is off, this system or
    // user can't resume programs (platform::can_resume), or the command is
    // not one kennel trusts.
    Keep,
    // Forgets it: the tab starts as a new shell.
    Drop,
    Run,
}

fn plan(on: bool, can: bool, shell: bool, fresh: bool, record: &Record) -> Plan {
    if !on || !can || !shell {
        return Plan::Keep;
    }
    if fresh {
        return Plan::Drop;
    }
    match record.trusted() {
        true => Plan::Run,
        false => Plan::Keep,
    }
}

impl Workspace {
    // Whether the programs in this tab are heard when they report how to
    // resume them: a plain shell tab, with the setting on, where kennel can
    // start them again (not as root, whose rights a resumed program would
    // have, and not on Windows, which has no sh to start them with).
    pub(super) fn keeps_resumes(&self, shell: bool) -> bool {
        self.prefs.resume_programs && shell && platform::can_resume()
    }

    // Before the tab starts: turns it into its program, once, when it has a
    // record that may run.
    pub(super) fn resume_program(
        &mut self,
        index: usize,
        starting: &mut Starting,
        cx: &mut Context<Workspace>,
    ) {
        let on = self.prefs.resume_programs;
        let tab = &mut self.kennel.tabs[index];
        let Some(record) = tab.spec.resume.clone() else {
            return;
        };
        let what = plan(
            on,
            platform::can_resume(),
            tab.spec.is_shell(),
            starting.fresh,
            &record,
        );
        match what {
            Plan::Keep => return,
            Plan::Drop => {
                tab.spec.resume = None;
                return;
            }
            Plan::Run => {}
        }
        tab.spec.resume = None;
        // Written before the program runs, so a crash can't run it twice.
        self.save(cx);
        if !launch::resumed(&mut starting.launch, &record) {
            let name = record.program().rsplit(['/', '\\']).next().unwrap_or("");
            let text = format!("Couldn't bring back {} in this tab", fit(name, 40));
            self.toast(text, true, cx);
        }
    }

    // The tab's terminal says which record it holds now.
    pub(super) fn resume_told(
        &mut self,
        id: u64,
        record: Option<Record>,
        cx: &mut Context<Workspace>,
    ) {
        let Some(tab) = self.kennel.by_id_mut(id) else {
            return;
        };
        if tab.spec.resume != record {
            tab.spec.resume = record;
            self.save(cx);
        }
    }

    // The settings switch. Off, no program is heard and every record kept is
    // deleted at once: they may hold arguments.
    pub(super) fn set_resume_programs(&mut self, on: bool, cx: &mut Context<Workspace>) {
        self.prefs.resume_programs = on;
        self.save_prefs();
        let mut changed = false;
        for tab in &mut self.kennel.tabs {
            let keeps = on && tab.spec.is_shell() && platform::can_resume();
            if let Some(view) = tab.view() {
                view.update(cx, |view, _| view.set_resumes(keeps));
            }
            if !on && tab.spec.resume.take().is_some() {
                changed = true;
            }
        }
        if changed {
            self.save(cx);
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(program: &str) -> Record {
        Record {
            argv: vec![program.into(), "-S".into(), "/s/1.vim".into()],
            cwd: None,
            seen_cwd: None,
        }
    }

    #[test]
    fn a_trusted_program_runs_in_a_shell_tab_when_it_starts_again() {
        assert_eq!(plan(true, true, true, false, &record("nvim")), Plan::Run);
    }

    #[test]
    fn nothing_runs_with_the_setting_off_where_it_cannot_or_for_a_command_kennel_does_not_trust() {
        let nvim = record("nvim");
        // Stored, not run: the setting is off, this system or user can't
        // resume (Windows, root), or the tab is not a shell's.
        assert_eq!(plan(false, true, true, false, &nvim), Plan::Keep);
        assert_eq!(plan(true, false, true, false, &nvim), Plan::Keep);
        assert_eq!(plan(true, true, false, false, &nvim), Plan::Keep);
        for program in ["ssh", "sudo", "sh", "/bin/bash", "env", "docker"] {
            assert_eq!(
                plan(true, true, true, false, &record(program)),
                Plan::Keep,
                "{program}"
            );
        }
        // A trusted program's name is not enough: a path that is not where
        // the real one lives, and an argument that runs a command.
        assert_eq!(
            plan(true, true, true, false, &record("/tmp/x/nvim")),
            Plan::Keep
        );
        let mut command = record("nvim");
        command.argv = ["nvim", "-c", "!sh"].map(String::from).to_vec();
        assert_eq!(plan(true, true, true, false, &command), Plan::Keep);
    }

    #[test]
    fn a_tab_started_new_forgets_what_it_would_have_resumed() {
        assert_eq!(plan(true, true, true, true, &record("nvim")), Plan::Drop);
        assert_eq!(plan(true, true, true, true, &record("ssh")), Plan::Drop);
    }
}
