use std::collections::HashMap;
use std::time::{Duration, Instant};

use gpui_kit::*;

use super::footprint::{Cpu, Memory, Own};
use super::toasts::{Act, Note};
use super::workspace::Workspace;
use crate::app::{Idle, Slept, Tab};
use crate::attention::What;
use crate::procs::{self, Reading, Sample};

// Memory is read this often while the window shows. Hidden, only sleeping
// idle tabs, or a tab close to the runaway warning, still needs readings,
// and far less often.
const EVERY: Duration = Duration::from_secs(5);
const HIDDEN_EVERY: Duration = Duration::from_secs(60);
// Sleeping idle tabs by hand still skips a tab that printed this recently:
// an agent that reports no status may be at work. So does "Sleep it" on a
// tab that ran away (ui/runaway.rs).
pub(super) const QUIET_NOW: Duration = Duration::from_secs(10);

// The last readings of every running tab's process tree and of kennel itself.
#[derive(Default)]
pub struct Meter {
    own: Option<u64>,
    // By tab id, with the pid they were read from: a tab woken since then
    // runs a new process, and the old figure is not its.
    tabs: HashMap<u64, (u32, Reading)>,
    // What the window shows of them, so a reading that changes nothing on
    // screen redraws nothing.
    shown: Vec<String>,
    // Whether the window is open and on screen.
    visible: bool,
    task: Option<Task<()>>,
    // kennel's CPU share, for the footprint card (footprint.rs).
    cpu: Cpu,
    // Whether any reading has come back yet.
    sampled: bool,
}

impl Meter {
    fn reading(&self, tab: u64, pid: u32) -> Option<Reading> {
        self.tabs
            .get(&tab)
            .filter(|(read_from, _)| *read_from == pid)
            .map(|(_, reading)| *reading)
    }

    // What the footprint card shows for tab `tab` running `pid`: not read
    // until a reading of that very process has come back, as for a tab
    // opened or woken since the last one, and then what that reading gave.
    pub(super) fn figure(&self, tab: u64, pid: u32) -> Memory {
        Memory::of(self.reading(tab, pid).map(|reading| reading.bytes))
    }

    // What the footprint card shows of kennel itself.
    pub(super) fn footprint(&self) -> Own {
        Own {
            memory: Memory::of(self.sampled.then_some(self.own)),
            cpu: self.cpu,
        }
    }

    // Keeps a reading that came back at `now`.
    fn store(&mut self, sample: Sample, now: Instant) {
        self.own = sample.own;
        self.sampled = true;
        self.cpu.read(now, sample.cpu);
        self.tabs = sample
            .tabs
            .into_iter()
            .map(|(tab, pid, reading)| (tab, (pid, reading)))
            .collect();
    }

    // The window shown again starts the CPU share over, so it is never an
    // average over the hours it was away.
    fn show(&mut self, visible: bool) {
        self.visible = visible;
        if visible {
            self.cpu.reset();
        }
    }
}

impl Workspace {
    // A running tab's memory, from the last reading of its process.
    pub(super) fn memory(&self, tab: &Tab, cx: &App) -> Option<u64> {
        let pid = tab.view()?.read(cx).pid()?;
        self.reading(tab.id, pid)?.bytes
    }

    pub(super) fn reading(&self, tab: u64, pid: u32) -> Option<Reading> {
        self.meter.reading(tab, pid)
    }

    // kennel's own memory, without the tabs, from the last reading.
    pub(super) fn meter_own(&self) -> Option<u64> {
        self.meter.own
    }

    // "kennel 190 MB, agents 2.4 GB", for the awake counter's tooltip.
    pub(super) fn memory_summary(&self, cx: &App) -> Option<String> {
        let own = self.meter.own?;
        let agents: u64 = self
            .kennel
            .tabs
            .iter()
            .filter_map(|tab| self.memory(tab, cx))
            .sum();
        Some(format!(
            "kennel {}, agents {}",
            procs::size(own),
            procs::size(agents)
        ))
    }

    // Starts reading memory when there is a reason to: the window shows, or
    // idle tabs may need putting to sleep. Stops on its own otherwise.
    pub(super) fn sync_meter(&mut self, cx: &mut Context<Workspace>) {
        self.sync_tight(cx);
        if self.meter.task.is_none() && self.meter_wait().is_some() {
            self.restart_meter(cx);
        }
    }

    // Whether the window is on screen; closed counts as hidden.
    pub(super) fn set_meter_visible(&mut self, visible: bool, cx: &mut Context<Workspace>) {
        self.meter.show(visible);
        if visible {
            // Shown again, the memory figures and the sessions running
            // elsewhere catch up at once.
            self.elsewhere.read_soon();
            self.restart_meter(cx);
        } else {
            self.sync_meter(cx);
        }
    }

    // Reads right away, then every so often. Not tied to the window: with
    // the window closed, idle tabs still go to sleep.
    pub(super) fn restart_meter(&mut self, cx: &mut Context<Workspace>) {
        self.meter.task = Some(cx.spawn(async move |this, cx| {
            loop {
                let due = this.update(cx, |this, cx| {
                    let wait = this.meter_wait();
                    if wait.is_none() {
                        this.meter.task = None;
                    }
                    wait.map(|wait| (this.roots(cx), wait))
                });
                let Ok(Some((roots, wait))) = due else {
                    break;
                };
                let sample = cx
                    .background_spawn(async move { procs::sample(&roots) })
                    .await;
                let took = this.update(cx, |this, cx| this.took(sample, false, cx));
                if took.is_err() {
                    break;
                }
                cx.background_executor().timer(wait).await;
            }
        }));
    }

    fn meter_wait(&self) -> Option<Duration> {
        wait(
            self.meter.visible,
            self.idle_limit().is_some(),
            self.runaways.near(self.prefs.runaway.bytes()),
            self.kennel.running_count(),
        )
    }

    fn idle_limit(&self) -> Option<Duration> {
        // Debug builds only: KENNEL_DEMO_IDLE=SECS sleeps idle tabs after
        // seconds instead, so a headless test need not wait an hour.
        #[cfg(debug_assertions)]
        if let Some(secs) = std::env::var("KENNEL_DEMO_IDLE")
            .ok()
            .and_then(|s| s.parse().ok())
        {
            return Some(Duration::from_secs(secs));
        }
        self.prefs.sleep_idle.after()
    }

    pub(super) fn roots(&self, cx: &App) -> Vec<(u64, u32)> {
        self.kennel
            .tabs
            .iter()
            .filter_map(|tab| Some((tab.id, tab.view()?.read(cx).pid()?)))
            .collect()
    }

    // Puts every idle tab in the background to sleep now, by the same rules
    // as the timer, after a fresh reading so a command started since the last
    // one is seen.
    pub(super) fn sleep_idle_tabs(&mut self, _: &mut Window, cx: &mut Context<Workspace>) {
        self.sleep_idle_now(cx);
    }

    // The same with the window closed, from the tray.
    pub(super) fn sleep_idle_now(&mut self, cx: &mut Context<Workspace>) {
        let roots = self.roots(cx);
        cx.spawn(async move |this, cx| {
            let sample = cx
                .background_spawn(async move { procs::sample(&roots) })
                .await;
            let _ = this.update(cx, |this, cx| this.took(sample, true, cx));
        })
        .detach();
    }

    pub(super) fn took(&mut self, sample: Sample, by_hand: bool, cx: &mut Context<Workspace>) {
        let tight = sample.tight;
        self.meter.store(sample, Instant::now());
        self.watch_runaways(cx);
        let limit = if by_hand {
            Some(QUIET_NOW)
        } else {
            self.idle_limit()
        };
        let mut slept = Vec::new();
        let mut ids = Vec::new();
        for (id, quiet) in limit.map(|l| self.sleepy(l, cx)).unwrap_or_default() {
            let freed = self.kennel.by_id(id).and_then(|tab| self.memory(tab, cx));
            // Stopped here, not through Workspace::sleep: that moves focus to
            // the active tab, which would pull it out of the find bar, and a
            // tab slept here is never the active one.
            self.keep_screen(id, cx);
            if let Some(tab) = self.kennel.by_id_mut(id).filter(|t| t.running()) {
                tab.stop();
                // Asleep on a timer, it says the setting, not the few extra
                // seconds until the timer looked.
                let after = if by_hand {
                    quiet
                } else {
                    limit.unwrap_or(quiet)
                };
                tab.slept = Some(Slept {
                    after,
                    freed,
                    tight: false,
                });
                slept.push(freed);
                ids.push(id);
            }
        }
        // From the tray with the window closed, a toast would wait for the
        // window and say it hours late. The tray's menu shows the result.
        let say = by_hand && self.has_window();
        // Slept on the timer, they go in the inbox and the away summary.
        if !by_hand {
            for &id in &ids {
                let after = self.kennel.by_id(id).and_then(|t| t.slept.as_ref());
                let idle = after.map_or(Duration::ZERO, |s| s.after);
                self.attend(id, What::Slept(idle), cx);
            }
        }
        if say && ids.is_empty() {
            self.toast(slept_toast(&slept), false, cx);
        } else if say {
            self.notice(Note::Slept, slept_toast(&slept), Some(Act::Wake(ids)), cx);
        }
        // Branches change as rarely as memory does, and only matter on screen,
        // as do the ports a tab listens on (ports.rs); so do the sessions
        // running elsewhere, read less often still.
        if self.meter.visible && !by_hand {
            self.read_branches(cx);
            self.read_ports(cx);
            self.read_elsewhere(cx);
        }
        let eased = self.ease_tight(tight, cx);
        let shown = self.shown_memory(cx);
        if shown != self.meter.shown || !slept.is_empty() || eased {
            self.meter.shown = shown;
            cx.notify();
        }
    }

    // The running tabs that may sleep for having been idle `limit` long, with
    // how long each has been.
    fn sleepy(&self, limit: Duration, cx: &App) -> Vec<(u64, Duration)> {
        let now = Instant::now();
        (0..self.kennel.tabs.len())
            .filter_map(|index| {
                let idle = self.idle_of(index, now, cx)?;
                let id = self.kennel.tabs[index].id;
                idle.may_sleep(limit).then_some((id, idle.quiet))
            })
            .collect()
    }

    // What deciding whether the running tab at `index` may sleep looks at,
    // from the last reading of its process, or None before there is one.
    pub(super) fn idle_of(&self, index: usize, now: Instant, cx: &App) -> Option<Idle> {
        let k = &self.kennel;
        let tab = k.tabs.get(index)?;
        let view = tab.view()?.read(cx);
        let reading = self.reading(tab.id, view.pid()?)?;
        Some(Idle {
            // On screen, focused or not: a server you watch stays up.
            active: index == k.active || k.on_screen(index),
            activity: tab.activity,
            quiet: now.saturating_duration_since(tab.quiet_since.max(view.last_output())),
            busy: reading.busy,
            resumable: tab.resumable(),
            armed: self.resume.stalls.get(tab.id).is_some_and(|s| s.armed),
        })
    }

    fn shown_memory(&self, cx: &App) -> Vec<String> {
        let tabs = self.kennel.tabs.iter().map(|tab| {
            let bytes = self.memory(tab, cx);
            let mark = self.runaway_mark(tab).map(|(mark, ..)| mark);
            format!(
                "{}:{}:{}",
                tab.id,
                bytes.map(procs::size).unwrap_or_default(),
                mark.unwrap_or_default()
            )
        });
        self.memory_summary(cx)
            .into_iter()
            .chain(tabs)
            .chain(self.footprint_shown(cx))
            .collect()
    }
}

fn slept_toast(freed: &[Option<u64>]) -> String {
    let tabs = match freed.len() {
        0 => return "No idle tabs to sleep".into(),
        1 => "1 idle tab".to_string(),
        n => format!("{n} idle tabs"),
    };
    let bytes: Option<u64> = freed.iter().copied().sum();
    match bytes {
        // Two sentences, so the toast leads with what happened and the
        // freed memory follows under it instead of wrapping on its own.
        Some(bytes) => format!("Slept {tabs}. Freed {}", procs::size(bytes)),
        None => format!("Slept {tabs}"),
    }
}

// How long until the next reading, or None for none. Hidden, it reads only
// while a tab is awake and something needs the readings: sleeping idle
// tabs, or a tab the runaway warning found close to a limit at the last
// reading (runaway.rs). A hidden kennel with neither reads nothing.
fn wait(visible: bool, idle_sleep: bool, near: bool, running: usize) -> Option<Duration> {
    if visible {
        Some(EVERY)
    } else if (idle_sleep || near) && running > 0 {
        Some(HIDDEN_EVERY)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::{Cpu, EVERY, HIDDEN_EVERY, Memory, Meter, Reading, Sample, slept_toast, wait};
    use std::time::{Duration, Instant};

    const MB: u64 = 1024 * 1024;

    // A reading of kennel and of tab 1 running pid 7.
    fn sample(own: Option<u64>, cpu: Duration) -> Sample {
        let reading = Reading {
            bytes: Some(400 * MB),
            cpu: Some(Duration::from_secs(3)),
            busy: Some(false),
            procs: Some(1),
        };
        Sample {
            own,
            cpu: Some(cpu),
            tabs: vec![(1, 7, reading)],
            tight: None,
        }
    }

    #[test]
    fn hidden_it_reads_only_when_something_needs_it() {
        assert_eq!(wait(true, false, false, 0), Some(EVERY));
        // The most common way to leave kennel: hidden, idle tabs never put
        // to sleep, nothing close to the warning. No readings at all.
        assert_eq!(wait(false, false, false, 3), None);
        assert_eq!(wait(false, true, false, 3), Some(HIDDEN_EVERY));
        assert_eq!(wait(false, false, true, 3), Some(HIDDEN_EVERY));
        // Nothing awake, nothing to read.
        assert_eq!(wait(false, true, true, 0), None);
    }

    #[test]
    fn the_card_says_reading_until_a_reading_of_that_very_process_comes_back() {
        let mut meter = Meter::default();
        assert_eq!(meter.footprint().memory, Memory::NotRead);
        assert_eq!(meter.figure(1, 7), Memory::NotRead);
        meter.store(
            sample(Some(92 * MB), Duration::from_secs(1)),
            Instant::now(),
        );
        assert_eq!(meter.footprint().memory, Memory::Bytes(92 * MB));
        assert_eq!(meter.figure(1, 7), Memory::Bytes(400 * MB));
        // Woken since, tab 1 runs another process; tab 2 opened since.
        assert_eq!(meter.figure(1, 8), Memory::NotRead);
        assert_eq!(meter.figure(2, 9), Memory::NotRead);
        // Read, but the system gave no figure for kennel itself.
        meter.store(sample(None, Duration::from_secs(1)), Instant::now());
        assert_eq!(meter.footprint().memory, Memory::Unknown);
    }

    #[test]
    fn the_window_coming_back_starts_the_cpu_over_and_hiding_it_does_not() {
        let at = Instant::now();
        let mut meter = Meter::default();
        meter.store(sample(Some(MB), Duration::from_secs(1)), at);
        meter.store(
            sample(Some(MB), Duration::from_secs(2)),
            at + Duration::from_secs(5),
        );
        let measured = meter.footprint().cpu;
        assert_ne!(measured, Cpu::default());
        meter.show(false);
        assert_eq!(meter.footprint().cpu, measured);
        meter.show(true);
        assert_eq!(meter.footprint().cpu, Cpu::default());
    }

    #[test]
    fn the_toast_says_what_sleeping_freed() {
        assert_eq!(slept_toast(&[]), "No idle tabs to sleep");
        assert_eq!(
            slept_toast(&[Some(812 * MB)]),
            "Slept 1 idle tab. Freed 810 MB"
        );
        assert_eq!(
            slept_toast(&[Some(812 * MB), Some(1600 * MB)]),
            "Slept 2 idle tabs. Freed 2.4 GB"
        );
        assert_eq!(slept_toast(&[Some(812 * MB), None]), "Slept 2 idle tabs");
    }
}
