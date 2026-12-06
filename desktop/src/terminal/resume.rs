//! The programs in a shell tab that say how to resume them (OSC 7577, see
//! kennel::resume). term.rs finds the reports in the tab's output and
//! checks their mac and time; this is the part that needs the system: is
//! the owning process alive and one of the tab's, and when does it quit.
//!
//! An owner is checked once, off the UI thread: it has to be one of the
//! user's live processes and have the tab's first process above it, which
//! the process list says (platform::process::running). The reports of a
//! program are held in order until its check is done. A checked owner is
//! then watched (platform::process::exit_of) with no timer: when it quits
//! on its own its record goes after a short grace, so a program that quits
//! just before kennel does (logout, a quit that hangs it up) is still
//! brought back. A tab stopped or put to sleep drops this view, and with it
//! the grace, so its record stays. What the tab keeps is the record of the
//! owner nearest its first process (kennel::resume::Records::chosen),
//! which the app stores with the tab.

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::*;
use kennel::resume::{self, Record, Records, Verdict};

use super::{TerminalEvent, TerminalView};
use crate::platform::Ended;
use crate::platform::process::{self, Exit};

// How long an owner that quit still counts as running. The spec calls a
// second or two enough, and longer brings back what you quit on purpose.
pub const GRACE: Duration = Duration::from_secs(2);
// Reports held while an owner is checked. A program that sends more gets
// the first of them.
const WAITING: usize = 64;

// What a tab knows of its programs' reports.
#[derive(Default)]
pub(super) struct Resuming {
    // Whether reports are kept at all: a shell tab, with the setting on.
    on: bool,
    records: Records,
    // The owners checked: how far below the first process each is, and the
    // watch on its exit where the system could watch it.
    known: HashMap<u32, Owner>,
    waiting: VecDeque<Verdict>,
    checking: bool,
    // The record last told to the app.
    told: Option<Record>,
    // The tab's first process quit: nothing that follows is the owner
    // quitting on its own.
    over: bool,
}

struct Owner {
    depth: usize,
    _watch: Option<Watch>,
}

// A wait for an owner's exit, on a thread of its own, heard by a task of the
// view. Dropping it ends both.
struct Watch {
    exit: Arc<Exit>,
    _task: Task<()>,
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.exit.stop();
    }
}

// What the system says of a report's owner.
struct Found {
    // How far below the tab's first process it is.
    depth: usize,
    // Its exit to watch, which the system may refuse.
    exit: Option<Exit>,
    // The folder it is in now, which the spec has a terminal use for a report
    // that names none.
    cwd: Option<PathBuf>,
}

// Whether `pid` is one of the user's live processes with `root` above it,
// and what the system says of it. None when it is neither, or the process
// list can't be read.
//
// The watch is opened first. It holds the process itself, so an owner that
// quits while the list is read is seen to go (the wait ends at once), and one
// that was gone before the watch opened is not in the list either: a report
// never keeps a record for an owner that is already gone. A pid with no watch
// that is in the list is alive and the system can't watch it.
fn owner_of(root: u32, pid: u32) -> Option<Found> {
    let exit = process::exit_of(pid);
    let rows = process::running()?;
    let parents: HashMap<u32, u32> = rows.iter().map(|row| (row.pid, row.ppid)).collect();
    let depth = resume::depth(root, pid, |at| parents.get(&at).copied())?;
    let cwd = rows
        .into_iter()
        .find(|row| row.pid == pid)
        .and_then(|row| row.cwd);
    Some(Found { depth, exit, cwd })
}

impl TerminalView {
    // Whether the programs of this tab are heard when they say how to
    // resume them. Turned off, what it held is forgotten.
    pub fn set_resumes(&mut self, on: bool) {
        let resuming = &mut self.resuming;
        if resuming.on && !on {
            *resuming = Resuming {
                over: resuming.over,
                ..Resuming::default()
            };
        }
        resuming.on = on;
    }

    // Called after output: what the programs reported, in order.
    pub(super) fn read_resumes(&mut self, cx: &mut Context<TerminalView>) {
        let verdicts = self.status.take_resumes();
        if !self.resuming.on {
            return;
        }
        let room = WAITING.saturating_sub(self.resuming.waiting.len());
        self.resuming
            .waiting
            .extend(verdicts.into_iter().take(room));
        self.resume_next(cx);
    }

    // The tab's first process quit.
    pub(super) fn resume_over(&mut self) {
        self.resuming.over = true;
    }

    fn resume_next(&mut self, cx: &mut Context<TerminalView>) {
        while !self.resuming.checking {
            let Some(verdict) = self.resuming.waiting.pop_front() else {
                break;
            };
            match verdict {
                Verdict::Clear { pid } | Verdict::Reject { pid: Some(pid) } => {
                    self.resuming.records.remove(pid);
                }
                Verdict::Reject { pid: None } => {}
                Verdict::Set { pid, record } => {
                    match self.resuming.known.get(&pid).map(|owner| owner.depth) {
                        // Where it is now, as of this report.
                        Some(depth) => {
                            let seen = record.cwd.is_none().then(|| process::cwd(pid));
                            let record = record.seen_in(seen.flatten());
                            self.resuming.records.set(pid, depth, record)
                        }
                        None => self.check_owner(pid, record, cx),
                    }
                }
            }
        }
        self.tell_resume(cx);
    }

    fn check_owner(&mut self, pid: u32, record: Record, cx: &mut Context<TerminalView>) {
        // Its first process is reaped: there is no tab to be below.
        let Some(root) = self.pty.pid() else {
            self.resuming.records.remove(pid);
            return;
        };
        self.resuming.checking = true;
        cx.spawn(async move |this, cx| {
            let found = cx
                .background_spawn(async move { owner_of(root, pid) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.resuming.checking = false;
                match found {
                    Some(Found { depth, exit, cwd }) => {
                        let record = record.seen_in(cwd);
                        let watch = exit.and_then(|exit| this.watch_owner(pid, exit, cx));
                        this.resuming.known.insert(
                            pid,
                            Owner {
                                depth,
                                _watch: watch,
                            },
                        );
                        this.resuming.records.set(pid, depth, record);
                    }
                    // Not there, or not this tab's: as a rejected report,
                    // which leaves its owner nothing to resume.
                    None => {
                        this.resuming.records.remove(pid);
                    }
                }
                this.resume_next(cx);
            });
        })
        .detach();
    }

    fn watch_owner(
        &mut self,
        pid: u32,
        exit: Exit,
        cx: &mut Context<TerminalView>,
    ) -> Option<Watch> {
        let exit = Arc::new(exit);
        let waiting = exit.clone();
        let (tx, rx) = async_channel::bounded(1);
        std::thread::Builder::new()
            .name("kennel-resume-wait".into())
            .spawn(move || {
                let _ = tx.send_blocking(waiting.wait());
            })
            .ok()?;
        let task = cx.spawn(async move |this, cx| {
            if rx.recv().await != Ok(Ended::Quit) {
                return;
            }
            cx.background_executor().timer(GRACE).await;
            let _ = this.update(cx, |this, cx| this.owner_quit(pid, cx));
        });
        Some(Watch { exit, _task: task })
    }

    // The owner quit a moment ago, on its own unless the tab's first
    // process went with it, which kennel ended or the user did and which
    // leaves the record for the next start. A pid the system gives to
    // another process later is checked afresh.
    fn owner_quit(&mut self, pid: u32, cx: &mut Context<TerminalView>) {
        if self.resuming.over {
            return;
        }
        self.resuming.records.remove(pid);
        self.resuming.known.remove(&pid);
        self.tell_resume(cx);
    }

    // The app is told the tab's record each time it changes.
    fn tell_resume(&mut self, cx: &mut Context<TerminalView>) {
        let now = self.resuming.records.chosen().cloned();
        if now != self.resuming.told {
            self.resuming.told = now.clone();
            cx.emit(TerminalEvent::Resume(now));
        }
    }
}

#[cfg(test)]
mod tests {
    use std::process::{Command, Stdio};

    // Not super::*: gpui's own test attribute would come with it.
    use super::owner_of;
    use crate::platform::process;

    #[test]
    fn an_owner_is_a_live_process_below_the_tabs_first_process() {
        if !process::RUNS_SCRIPTS {
            return;
        }
        // This test process stands for the tab's shell, `sleep` for a
        // program it started.
        let mut child = Command::new("sleep")
            .arg("30")
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let (me, it) = (std::process::id(), child.id());
        let found = owner_of(me, it).expect("a child of the tab's process is its owner");
        assert_eq!(found.depth, 1);
        // Where the system saw it: the folder this test runs in.
        assert_eq!(
            found.cwd.map(|cwd| cwd.canonicalize().unwrap()),
            Some(std::env::current_dir().unwrap().canonicalize().unwrap())
        );
        assert_eq!(owner_of(me, me).map(|found| found.depth), Some(0));
        // Neither the other way round nor a process of someone else.
        assert!(owner_of(it, me).is_none());
        assert!(owner_of(me, 1).is_none());
        // Once it has quit and been reaped there is nothing to be owner.
        child.kill().unwrap();
        child.wait().unwrap();
        assert!(owner_of(me, it).is_none());
    }
}
