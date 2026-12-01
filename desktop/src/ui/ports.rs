// The TCP ports a tab's processes listen on, for ":3000" on its row: a dev
// server in a shell tab, or one an agent started. A click opens the page in
// the browser; kennel itself never connects to it.
//
// Read off the UI thread with the memory readings while the window shows
// (meter.rs), and only for the tabs that may have changed: one whose
// processes changed since the last look, for a while after, since a server
// listens a moment after it starts, and one whose agent is working. A tab
// at rest is never read again, and neither is a window that is hidden.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use gpui_kit::*;
use kennel::term::Activity;

use super::controls::{tooltip, tooltip_delay};
use super::workspace::Workspace;
use crate::app::Tab;
use crate::procs;

// How long after its processes change a tab is still read: long enough for
// a dev server that compiles before it listens.
const SETTLE: Duration = Duration::from_secs(30);

// What the last look found for one tab.
struct Seen {
    // The program the tab ran then: a tab woken since runs a new one.
    pid: u32,
    // Its processes then (Reading::procs).
    procs: Option<u64>,
    // When they last changed.
    changed: Instant,
    ports: Vec<u16>,
}

#[derive(Default)]
pub struct Ports {
    tabs: HashMap<u64, Seen>,
    reading: Option<Task<()>>,
}

impl Ports {
    // The ports tab `tab` running `pid` listens on, lowest first, from the
    // last look at that very program.
    pub fn of(&self, tab: u64, pid: u32) -> &[u16] {
        self.tabs
            .get(&tab)
            .filter(|seen| seen.pid == pid)
            .map_or(&[], |seen| &seen.ports)
    }

    // Whether tab `tab`, running `pid` whose processes are `procs` now, is
    // worth a look, noting when its processes changed. Every tab is looked
    // at once.
    fn due(&mut self, tab: u64, pid: u32, procs: Option<u64>, working: bool, now: Instant) -> bool {
        let seen = self.tabs.entry(tab).or_insert(Seen {
            pid,
            procs,
            changed: now,
            ports: Vec::new(),
        });
        if seen.pid != pid || seen.procs != procs {
            if seen.pid != pid {
                seen.ports.clear();
            }
            seen.pid = pid;
            seen.procs = procs;
            seen.changed = now;
        }
        working || now.duration_since(seen.changed) < SETTLE
    }

    // Keeps what a look found, and forgets the tabs that no longer run.
    // Whether what a row shows changed.
    fn store(&mut self, found: Vec<(u64, u32, Option<Vec<u16>>)>, running: &[u64]) -> bool {
        let before = self.tabs.len();
        self.tabs.retain(|tab, _| running.contains(tab));
        let mut changed = self.tabs.len() != before;
        for (tab, pid, ports) in found {
            let Some(seen) = self.tabs.get_mut(&tab).filter(|seen| seen.pid == pid) else {
                continue;
            };
            let ports = ports.unwrap_or_default();
            if seen.ports != ports {
                seen.ports = ports;
                changed = true;
            }
        }
        changed
    }
}

// ":3000", or ":3000 +2" when it listens on more.
pub fn mark(ports: &[u16]) -> Option<String> {
    let first = ports.first()?;
    Some(match ports.len() {
        1 => format!(":{first}"),
        n => format!(":{first} +{}", n - 1),
    })
}

pub fn url(port: u16) -> String {
    format!("http://localhost:{port}")
}

// What the mark says on hover: which page a click opens, and the others.
fn tip(ports: &[u16]) -> String {
    let Some((first, rest)) = ports.split_first() else {
        return String::new();
    };
    let open = format!("Open localhost:{first} in your browser");
    match rest {
        [] => open,
        rest => {
            let others: Vec<String> = rest.iter().map(|port| format!(":{port}")).collect();
            format!("{open}. Also listening on {}.", others.join(", "))
        }
    }
}

impl Workspace {
    // The ports a running tab listens on, from the last look.
    pub(super) fn ports_of(&self, tab: &Tab, cx: &App) -> &[u16] {
        match tab.view().and_then(|view| view.read(cx).pid()) {
            Some(pid) => self.ports.of(tab.id, pid),
            None => &[],
        }
    }

    // Looks at the tabs that may have started or stopped listening, after a
    // memory reading while the window shows.
    pub(super) fn read_ports(&mut self, cx: &mut Context<Workspace>) {
        if self.ports.reading.is_some() {
            return;
        }
        let now = Instant::now();
        let mut running = Vec::new();
        let mut roots = Vec::new();
        for tab in &self.kennel.tabs {
            let Some(pid) = tab.view().and_then(|view| view.read(cx).pid()) else {
                continue;
            };
            running.push(tab.id);
            let procs = self.reading(tab.id, pid).and_then(|reading| reading.procs);
            let working = tab.activity == Activity::Working;
            if self.ports.due(tab.id, pid, procs, working, now) {
                roots.push((tab.id, pid));
            }
        }
        if roots.is_empty() {
            if self.ports.store(Vec::new(), &running) {
                cx.notify();
            }
            return;
        }
        self.ports.reading = Some(cx.spawn(async move |this, cx| {
            let found = cx
                .background_spawn(async move { procs::ports(&roots) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.ports.reading = None;
                let running: Vec<u64> = this.kennel.tabs.iter().map(|tab| tab.id).collect();
                if this.ports.store(found, &running) {
                    cx.notify();
                }
            });
        }));
    }

    // ":3000" at the end of a row's second line, which opens the page.
    pub(super) fn port_mark(&self, tab: &Tab, cx: &App) -> Option<(String, Stateful<Div>)> {
        let ports = self.ports_of(tab, cx);
        let label = mark(ports)?;
        let first = ports[0];
        let hover = super::theme::tokens(cx).text_primary;
        let mark = div()
            .id(("row-port", tab.id))
            .flex_none()
            .cursor_pointer()
            .hover(move |s| s.text_color(hover))
            .tooltip(tooltip(tip(ports), None))
            .tooltip_show_delay(tooltip_delay())
            // The row under it would take the press as picking the tab.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(move |_, _, cx| cx.open_url(&url(first)))
            .child(label.clone());
        Some((label, mark))
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::{Ports, mark, tip, url};

    #[test]
    fn a_row_says_the_first_port_and_how_many_more() {
        assert_eq!(mark(&[]), None);
        assert_eq!(mark(&[3000]).as_deref(), Some(":3000"));
        assert_eq!(mark(&[3000, 5173, 8080]).as_deref(), Some(":3000 +2"));
        assert_eq!(url(3000), "http://localhost:3000");
        assert_eq!(tip(&[3000]), "Open localhost:3000 in your browser");
        assert_eq!(
            tip(&[3000, 5173, 8080]),
            "Open localhost:3000 in your browser. Also listening on :5173, :8080."
        );
    }

    #[test]
    fn a_tab_is_looked_at_once_and_then_only_while_it_changes_or_works() {
        let mut ports = Ports::default();
        let start = Instant::now();
        let later = |secs| start + Duration::from_secs(secs);
        // The first look, and a few more while a server may still start.
        assert!(ports.due(1, 7, Some(10), false, start));
        assert!(ports.due(1, 7, Some(10), false, later(25)));
        // At rest: never again.
        assert!(!ports.due(1, 7, Some(10), false, later(31)));
        assert!(!ports.due(1, 7, Some(10), false, later(600)));
        // A program started or ended in it.
        assert!(ports.due(1, 7, Some(11), false, later(601)));
        assert!(ports.due(1, 7, Some(11), false, later(630)));
        assert!(!ports.due(1, 7, Some(11), false, later(632)));
        // Its agent at work, which may start one.
        assert!(ports.due(1, 7, Some(11), true, later(700)));
        // Woken, it runs a new program.
        assert!(ports.due(1, 8, Some(11), false, later(800)));
    }

    #[test]
    fn what_a_look_found_shows_for_that_program_only() {
        let mut ports = Ports::default();
        let now = Instant::now();
        ports.due(1, 7, Some(10), false, now);
        ports.due(2, 9, Some(20), false, now);
        assert!(ports.store(vec![(1, 7, Some(vec![3000])), (2, 9, None)], &[1, 2]));
        assert_eq!(ports.of(1, 7), &[3000]);
        assert_eq!(ports.of(1, 8), &[] as &[u16]);
        assert_eq!(ports.of(2, 9), &[] as &[u16]);
        // The same again changes nothing on screen.
        assert!(!ports.store(vec![(1, 7, Some(vec![3000]))], &[1, 2]));
        // A look at a program the tab no longer runs is dropped.
        ports.due(1, 8, Some(11), false, now);
        assert_eq!(ports.of(1, 8), &[] as &[u16]);
        assert!(!ports.store(vec![(1, 7, Some(vec![5173]))], &[1, 2]));
        assert_eq!(ports.of(1, 8), &[] as &[u16]);
        // A tab closed or asleep is forgotten.
        assert!(ports.store(Vec::new(), &[2]));
        assert_eq!(ports.of(1, 8), &[] as &[u16]);
    }
}
