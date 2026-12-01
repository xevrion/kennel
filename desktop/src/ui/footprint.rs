//! The footprint card under About in settings: kennel's own memory and CPU,
//! how long it took to start, and what each running tab's programs use.
//! Every figure comes from the meter's readings (meter.rs), which it takes
//! anyway for the sidebar, so showing them starts nothing new, and a reading
//! asks for a redraw for the card only while it is in view (see
//! `footprint_shown`). "Copy as Markdown" puts
//! the same figures in a table to paste into an issue or a post. Tabs go in
//! it by program, never by name, since a tab's name is often a project's;
//! an agent you added goes in as "custom agent" (see `program_label`).

use std::cmp::Reverse;
use std::time::{Duration, Instant};

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use kennel::agents::{self, Agent};
use kennel::provider::Provider;

use super::controls::{Kind, Size, button_sized};
use super::marks;
use super::meter::Meter;
use super::settings::Section;
use super::style::px;
use super::style::{H_LIST_ROW, S10, S16, Type, TypeExt};
use super::theme::Tokens;
use super::workspace::{Overlay, Workspace};
use crate::platform::{self, System};
use crate::procs;

// Two readings closer than this say too little about CPU to show.
const SHORTEST: Duration = Duration::from_secs(1);
// How long the button says "Copied".
const COPIED: Duration = Duration::from_millis(1200);

// The share of one core kennel used between two readings, and how far apart
// they were.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Share {
    percent: f64,
    over: Duration,
}

// From kennel's CPU time `before` and `after`, read `wall` apart. None when
// they are too close together, or the CPU time went down, which only a
// clock gone wrong does.
fn share(wall: Duration, before: Duration, after: Duration) -> Option<Share> {
    if wall < SHORTEST || after < before {
        return None;
    }
    let percent = (after - before).as_secs_f64() / wall.as_secs_f64() * 100.;
    Some(Share {
        percent,
        over: wall,
    })
}

// kennel's CPU share as the meter's readings come in (meter.rs). It needs
// two readings, so between the window coming back and the second one it
// says it is measuring, and only a system that gives no CPU time makes it
// unknown.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Cpu {
    // kennel's CPU time at the reading the next share counts from, and when
    // that was.
    from: Option<(Instant, Duration)>,
    share: Option<Share>,
    // The last reading came back without kennel's CPU time.
    unknown: bool,
}

impl Cpu {
    // Starts over, so the share is never an average over the hours the
    // window was away.
    pub fn reset(&mut self) {
        *self = Cpu::default();
    }

    pub fn read(&mut self, now: Instant, time: Option<Duration>) {
        let Some(after) = time else {
            *self = Cpu {
                unknown: true,
                ..Cpu::default()
            };
            return;
        };
        self.unknown = false;
        match self.from {
            // A reading right after another (sleeping idle tabs by hand)
            // leaves the share and where it counts from as they were.
            Some((then, before)) => {
                let wall = now.saturating_duration_since(then);
                if wall >= SHORTEST {
                    self.share = share(wall, before, after);
                    self.from = Some((now, after));
                }
            }
            None => self.from = Some((now, after)),
        }
    }

    fn text(&self) -> String {
        match self.share {
            Some(share) => cpu_text(share),
            None if self.unknown => "Unknown".into(),
            None => "Measuring…".into(),
        }
    }
}

// A memory figure: no reading of it has come back yet, the reading came
// back without it, or what it read.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Memory {
    NotRead,
    Unknown,
    Bytes(u64),
}

impl Memory {
    // From a reading that may not have come yet, of a figure the system may
    // not give.
    pub fn of(reading: Option<Option<u64>>) -> Memory {
        match reading {
            None => Memory::NotRead,
            Some(None) => Memory::Unknown,
            Some(Some(bytes)) => Memory::Bytes(bytes),
        }
    }

    // Never zero for a figure not known.
    fn text(self) -> String {
        match self {
            Memory::NotRead => "Reading…".into(),
            Memory::Unknown => "Unknown".into(),
            Memory::Bytes(bytes) => procs::size(bytes),
        }
    }
}

// What the meter knows of kennel itself.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Own {
    pub memory: Memory,
    pub cpu: Cpu,
}

// One running tab: its name on screen, its program in the copied table.
#[derive(Clone, Debug, PartialEq)]
struct TabUse {
    id: u64,
    name: String,
    program: String,
    memory: Memory,
}

// Heaviest first by the figure as it reads, so two tabs that both show
// "810 MB" keep their places (by id) from one redraw to the next. Then the
// ones the system wouldn't give, then the ones not read yet.
fn heaviest_first(tabs: &mut [TabUse]) {
    tabs.sort_by_key(|tab| {
        let rank = match tab.memory {
            Memory::Bytes(bytes) => (0, Reverse(procs::shown_order(bytes))),
            Memory::Unknown => (1, Reverse(0)),
            Memory::NotRead => (2, Reverse(0)),
        };
        (rank, tab.id)
    });
}

// Everything the card shows, as text, in its order.
#[derive(Clone, Debug, PartialEq)]
struct Figures {
    own: Own,
    startup: Option<Duration>,
    // The heaviest first.
    tabs: Vec<TabUse>,
    asleep: usize,
}

impl Figures {
    fn own_memory(&self) -> String {
        self.own.memory.text()
    }

    fn cpu(&self) -> String {
        self.own.cpu.text()
    }

    fn startup(&self) -> String {
        self.startup.map_or("Unknown".into(), startup_text)
    }

    fn tab(&self, tab: &TabUse) -> String {
        tab.memory.text()
    }

    // The tabs' memory in all, once every running tab has a figure: a sum
    // that leaves one out would read as less than they use.
    fn tabs_total(&self) -> Option<String> {
        if self.tabs.len() < 2 {
            return None;
        }
        let mut total = Memory::Bytes(0);
        for tab in &self.tabs {
            total = match (total, tab.memory) {
                (Memory::NotRead, _) | (_, Memory::NotRead) => Memory::NotRead,
                (Memory::Unknown, _) | (_, Memory::Unknown) => Memory::Unknown,
                (Memory::Bytes(sum), Memory::Bytes(bytes)) => Memory::Bytes(sum + bytes),
            };
        }
        Some(total.text())
    }

    fn asleep(&self) -> Option<String> {
        match self.asleep {
            0 => None,
            1 => Some("1 tab, using nothing".into()),
            n => Some(format!("{n} tabs, using nothing")),
        }
    }

    // The table "Copy as Markdown" copies.
    fn markdown(&self, version: &str, system: &str, method: &str) -> String {
        let mut rows = vec![
            ("Kennel's own memory".to_string(), self.own_memory()),
            ("Kennel's CPU".to_string(), self.cpu()),
            ("Start to first frame".to_string(), self.startup()),
        ];
        for (i, tab) in self.tabs.iter().enumerate() {
            rows.push((format!("Tab {} ({})", i + 1, tab.program), self.tab(tab)));
        }
        if let Some(total) = self.tabs_total() {
            rows.push((format!("All {} running tabs", self.tabs.len()), total));
        }
        if self.tabs.is_empty() {
            rows.push(("Running tabs".into(), "None".into()));
        }
        if let Some(asleep) = self.asleep() {
            rows.push(("Not running".into(), asleep));
        }
        let mut out = format!("**Kennel {version} on {system}**\n\n| | |\n|---|---|\n");
        for (what, value) in rows {
            out.push_str(&format!("| {} | {} |\n", cell(&what), cell(&value)));
        }
        out.push_str(&format!(
            "\nMemory is {method}; a tab counts its program and everything it started. \
             From Settings › About in Kennel.\n"
        ));
        out
    }
}

// A table cell that a pipe or a line break in an agent's name can't split.
fn cell(text: &str) -> String {
    text.replace('|', "\\|").replace(['\n', '\r'], " ")
}

// "0.4% of one core over 5 seconds": one decimal while it is small, since an idle
// kennel's figure is mostly below one percent.
fn cpu_text(share: Share) -> String {
    let percent = if share.percent < 9.95 {
        format!("{:.1}%", share.percent)
    } else {
        format!("{:.0}%", share.percent)
    };
    let secs = share.over.as_secs_f64().round() as u64;
    let over = match secs {
        1 => "1 second".to_string(),
        s if s < 120 => format!("{s} seconds"),
        s => format!("{} minutes", s / 60),
    };
    format!("{percent} of one core over {over}")
}

fn startup_text(took: Duration) -> String {
    if took < Duration::from_secs(1) {
        format!("{} ms", took.as_millis())
    } else {
        format!("{:.1} s", took.as_secs_f64())
    }
}

fn system_name(system: System) -> &'static str {
    match system {
        System::Linux => "Linux",
        System::Mac => "macOS",
        System::Windows => "Windows",
    }
}

// A preset goes in as its vendor writes it (OpenCode, Aider); any other
// agent is named in agents.json by you, often after a client or a project,
// so it goes in the table as "custom agent".
fn program_label(agent: Option<&str>, provider: Provider, presets: &[Agent]) -> String {
    match agent {
        Some(name) if presets.iter().any(|p| p.name == name) => {
            agents::brand(name).map_or(name, |b| b.short).to_string()
        }
        Some(_) => "custom agent".to_string(),
        None => provider.name().to_string(),
    }
}

// A running tab's line on the card, from the meter's last reading. A tab
// whose program has exited before its status caught up has no process to
// read, so it is left out and counts as not running, never "Reading…" for
// a reading that would never come.
fn tab_use(
    id: u64,
    name: String,
    program: String,
    pid: Option<u32>,
    meter: &Meter,
) -> Option<TabUse> {
    Some(TabUse {
        id,
        name,
        program,
        memory: meter.figure(id, pid?),
    })
}

impl Workspace {
    fn figures(&self, cx: &App) -> Figures {
        let presets = agents::presets();
        let mut tabs: Vec<TabUse> = self
            .kennel
            .tabs
            .iter()
            .filter(|tab| tab.running())
            .filter_map(|tab| {
                let pid = tab.view().and_then(|view| view.read(cx).pid());
                let program = program_label(tab.spec.agent.as_deref(), tab.spec.provider, &presets);
                tab_use(tab.id, tab.name(), program, pid, &self.meter)
            })
            .collect();
        heaviest_first(&mut tabs);
        Figures {
            own: self.meter.footprint(),
            startup: procs::startup(),
            asleep: self.kennel.tabs.len() - tabs.len(),
            tabs,
        }
    }

    // What the card would show, for the meter to tell whether a reading
    // changed it; nothing while the card is out of view, so a reading then
    // redraws nothing.
    pub(super) fn footprint_shown(&self, cx: &App) -> Vec<String> {
        let in_view = match &self.overlay {
            Some(Overlay::Settings(page)) => page.shows(Section::About),
            _ => false,
        };
        if !in_view {
            return Vec::new();
        }
        let f = self.figures(cx);
        let tabs = f
            .tabs
            .iter()
            .map(|tab| format!("{}:{}", tab.id, f.tab(tab)));
        [f.own_memory(), f.cpu(), f.startup()]
            .into_iter()
            .chain(tabs)
            .chain(f.tabs_total())
            .chain(f.asleep())
            .collect()
    }

    pub(super) fn copy_footprint(&mut self, cx: &mut Context<Workspace>) {
        let text = self.figures(cx).markdown(
            env!("CARGO_PKG_VERSION"),
            system_name(platform::SYSTEM),
            procs::METHOD,
        );
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        let back = cx.spawn(async |this, cx| {
            cx.background_executor().timer(COPIED).await;
            let _ = this.update(cx, |this, cx| {
                if let Some(Overlay::Settings(page)) = &mut this.overlay {
                    page.copied = None;
                }
                cx.notify();
            });
        });
        if let Some(Overlay::Settings(page)) = &mut self.overlay {
            page.copied = Some(back);
        }
        cx.notify();
    }

    pub(super) fn footprint_control(&self, t: &Tokens, cx: &mut Context<Workspace>) -> AnyElement {
        let copied =
            matches!(&self.overlay, Some(Overlay::Settings(page)) if page.copied.is_some());
        let label = if copied { "Copied" } else { "Copy as Markdown" };
        button_sized("copy-footprint", label, Kind::Secondary, Size::Md, t)
            .on_click(cx.listener(|this, _, _, cx| this.copy_footprint(cx)))
            .into_any_element()
    }

    pub(super) fn footprint_description(&self) -> String {
        format!(
            "What Kennel and your running tabs use now, read every 5 seconds. Memory is {}.",
            procs::METHOD
        )
    }

    // The figures under the card's row, one line each.
    pub(super) fn footprint_rows(&self, t: &Tokens, cx: &App) -> Vec<AnyElement> {
        let f = self.figures(cx);
        let mut rows = vec![
            figure(None, "Kennel".into(), f.own_memory(), t),
            figure(None, "CPU".into(), f.cpu(), t),
            figure(None, "Start to first frame".into(), f.startup(), t),
        ];
        for tab in &f.tabs {
            let mark = self
                .kennel
                .by_id(tab.id)
                .map(|it| marks::tab(&it.spec, &self.kennel.agents, t.text_secondary, t));
            rows.push(figure(mark, tab.name.clone(), f.tab(tab), t));
        }
        if let Some(total) = f.tabs_total() {
            rows.push(figure(None, "All running tabs".into(), total, t));
        }
        if f.tabs.is_empty() {
            rows.push(figure(None, "Running tabs".into(), "None".into(), t));
        }
        if let Some(asleep) = f.asleep() {
            rows.push(figure(None, "Not running".into(), asleep, t));
        }
        rows
    }
}

// The program a tab runs is drawn as its mark, like the sidebar's, and the
// rows without one keep their labels on the same edge.
fn figure(mark: Option<Div>, label: String, value: String, t: &Tokens) -> AnyElement {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(S10))
        .h(px(H_LIST_ROW))
        .border_t_1()
        .border_color(t.divider)
        .child(
            div()
                .flex_none()
                .w(px(S16))
                .when_some(mark, |el, m| el.child(m)),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .typ(Type::Body)
                .text_color(t.text_primary)
                .child(label),
        )
        .child(
            div()
                .flex_none()
                .typ(Type::Caption)
                .text_color(t.text_secondary)
                .child(value),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    // Named, not `super::*`, which would bring gpui's `test` attribute in
    // over the standard one.
    use super::{
        Cpu, Figures, Memory, Meter, Own, SHORTEST, TabUse, cpu_text, heaviest_first,
        program_label, share, startup_text, tab_use,
    };
    use kennel::agents;
    use kennel::provider::Provider;
    use std::time::{Duration, Instant};

    const MB: u64 = 1024 * 1024;

    // A tab whose reading has come back, with its memory or without.
    fn tab(program: &str, bytes: Option<u64>) -> TabUse {
        TabUse {
            id: 1,
            name: "secret-client-project".into(),
            program: program.into(),
            memory: Memory::of(Some(bytes)),
        }
    }

    fn unread(program: &str) -> TabUse {
        TabUse {
            memory: Memory::NotRead,
            ..tab(program, None)
        }
    }

    // The CPU after two readings `wall` apart, `used` of it busy.
    fn measured(wall: Duration, used: Duration) -> Cpu {
        let at = Instant::now();
        let mut cpu = Cpu::default();
        cpu.read(at, Some(Duration::from_secs(1)));
        cpu.read(at + wall, Some(Duration::from_secs(1) + used));
        cpu
    }

    fn figures(tabs: Vec<TabUse>, asleep: usize) -> Figures {
        Figures {
            own: Own {
                memory: Memory::Bytes(92 * MB),
                cpu: measured(Duration::from_secs(5), Duration::from_millis(20)),
            },
            startup: Some(Duration::from_millis(412)),
            tabs,
            asleep,
        }
    }

    #[test]
    fn cpu_is_the_share_of_one_core_between_two_readings() {
        let s = share(
            Duration::from_secs(5),
            Duration::from_millis(1000),
            Duration::from_millis(1020),
        )
        .unwrap();
        assert!((s.percent - 0.4).abs() < 1e-9);
        assert_eq!(cpu_text(s), "0.4% of one core over 5 seconds");
        // A busy kennel on several cores goes past one core's worth.
        let busy = share(
            Duration::from_secs(5),
            Duration::ZERO,
            Duration::from_secs(6),
        )
        .unwrap();
        assert_eq!(cpu_text(busy), "120% of one core over 5 seconds");
    }

    #[test]
    fn readings_too_close_or_backwards_give_no_cpu_figure() {
        let ms = Duration::from_millis;
        assert_eq!(share(ms(300), ms(0), ms(10)), None);
        assert_eq!(share(ms(5000), ms(20), ms(10)), None);
        assert!(share(SHORTEST, ms(0), ms(0)).is_some());
    }

    #[test]
    fn the_cpu_measures_until_two_readings_are_far_enough_apart() {
        let s = Duration::from_secs;
        let at = Instant::now();
        let mut cpu = Cpu::default();
        assert_eq!(cpu.text(), "Measuring…");
        cpu.read(at, Some(s(10)));
        assert_eq!(cpu.text(), "Measuring…");
        // Sleeping idle tabs by hand reads again at once: too soon to say
        // anything, and the next share still counts from the first.
        cpu.read(at + Duration::from_millis(300), Some(s(10)));
        assert_eq!(cpu.text(), "Measuring…");
        cpu.read(at + s(5), Some(s(10) + Duration::from_millis(50)));
        assert_eq!(cpu.text(), "1.0% of one core over 5 seconds");
        cpu.read(at + s(5) + Duration::from_millis(300), Some(s(20)));
        assert_eq!(cpu.text(), "1.0% of one core over 5 seconds");
        cpu.read(at + s(10), Some(s(10) + Duration::from_millis(100)));
        assert_eq!(cpu.text(), "1.0% of one core over 5 seconds");
    }

    #[test]
    fn the_window_coming_back_measures_again_and_never_says_unknown() {
        let mut cpu = measured(Duration::from_secs(5), Duration::from_millis(20));
        cpu.reset();
        assert_eq!(cpu.text(), "Measuring…");
        cpu.read(Instant::now(), Some(Duration::from_secs(1)));
        assert_eq!(cpu.text(), "Measuring…");
    }

    #[test]
    fn a_system_that_gives_no_cpu_time_says_unknown_until_it_does() {
        let at = Instant::now();
        let mut cpu = measured(Duration::from_secs(5), Duration::from_millis(20));
        cpu.read(at, None);
        assert_eq!(cpu.text(), "Unknown");
        cpu.read(at, Some(Duration::from_secs(1)));
        assert_eq!(cpu.text(), "Measuring…");
        cpu.read(at + Duration::from_secs(5), Some(Duration::from_secs(2)));
        assert_eq!(cpu.text(), "20% of one core over 5 seconds");
    }

    #[test]
    fn nothing_read_yet_never_shows_as_zero() {
        let mut f = figures(vec![unread("claude")], 0);
        f.own = Own {
            memory: Memory::NotRead,
            cpu: Cpu::default(),
        };
        assert_eq!(f.own_memory(), "Reading…");
        assert_eq!(f.cpu(), "Measuring…");
        assert_eq!(f.tab(&f.tabs[0]), "Reading…");
        // Read, but the system would not say.
        f.own.memory = Memory::of(Some(None));
        assert_eq!(f.own_memory(), "Unknown");
        assert_eq!(f.tab(&tab("claude", None)), "Unknown");
        f.startup = None;
        assert_eq!(f.startup(), "Unknown");
    }

    #[test]
    fn a_tab_opened_after_the_last_reading_is_still_being_read() {
        // kennel itself and the older tab have readings; the new one hasn't.
        let f = figures(vec![tab("claude", Some(400 * MB)), unread("codex")], 0);
        assert_eq!(f.own_memory(), "92 MB");
        assert_eq!(f.tab(&f.tabs[1]), "Reading…");
        assert_eq!(f.tabs_total().as_deref(), Some("Reading…"));
        let table = f.markdown("0.1.0", "macOS", "the physical footprint");
        assert!(table.contains("| Tab 2 (codex) | Reading… |\n"));
        assert!(!table.contains("Unknown"));
    }

    #[test]
    fn a_tab_whose_program_has_exited_counts_as_not_running() {
        let meter = Meter::default();
        let line = |pid| tab_use(1, "api".into(), "claude".into(), pid, &meter);
        // Its process is there but no reading of it has come back yet.
        assert_eq!(line(Some(7)).map(|tab| tab.memory), Some(Memory::NotRead));
        // No process at all: left out, so neither it nor the total waits
        // on a reading that would never come.
        assert_eq!(line(None), None);
    }

    #[test]
    fn the_total_leaves_out_no_tab() {
        let all = figures(
            vec![tab("claude", Some(400 * MB)), tab("codex", Some(100 * MB))],
            0,
        );
        assert_eq!(all.tabs_total().as_deref(), Some("500 MB"));
        // One tab the system gave no figure for: a sum without it would read
        // as less.
        let part = figures(vec![tab("claude", Some(400 * MB)), tab("codex", None)], 0);
        assert_eq!(part.tabs_total().as_deref(), Some("Unknown"));
        // A single tab is its own total.
        assert_eq!(figures(vec![tab("claude", Some(MB))], 0).tabs_total(), None);
    }

    #[test]
    fn tabs_that_read_the_same_keep_their_places() {
        let with = |id, memory| TabUse {
            id,
            memory,
            ..tab("claude", None)
        };
        let mut tabs = vec![
            with(4, Memory::NotRead),
            with(3, Memory::Bytes(812 * MB)),
            with(5, Memory::Unknown),
            with(1, Memory::Bytes(100 * MB)),
            with(2, Memory::Bytes(808 * MB)),
        ];
        heaviest_first(&mut tabs);
        let ids: Vec<u64> = tabs.iter().map(|t| t.id).collect();
        // 3 and 2 both read "810 MB", so the lower id goes first, whichever
        // is a few bytes heavier at this reading.
        assert_eq!(ids, [2, 3, 1, 5, 4]);
    }

    #[test]
    fn the_copied_table_names_tabs_by_program_never_by_name() {
        let f = figures(
            vec![tab("Claude", Some(812 * MB)), tab("Shell", Some(12 * MB))],
            3,
        );
        let table = f.markdown("0.1.0", "macOS", "the physical footprint");
        assert_eq!(
            table,
            "**Kennel 0.1.0 on macOS**\n\
             \n\
             | | |\n\
             |---|---|\n\
             | Kennel's own memory | 92 MB |\n\
             | Kennel's CPU | 0.4% of one core over 5 seconds |\n\
             | Start to first frame | 412 ms |\n\
             | Tab 1 (Claude) | 810 MB |\n\
             | Tab 2 (Shell) | 12 MB |\n\
             | All 2 running tabs | 820 MB |\n\
             | Not running | 3 tabs, using nothing |\n\
             \n\
             Memory is the physical footprint; a tab counts its program and everything \
             it started. From Settings › About in Kennel.\n"
        );
        assert!(!table.contains("secret-client-project"));
    }

    #[test]
    fn an_agent_you_named_goes_in_the_table_as_a_custom_agent() {
        let presets = agents::presets();
        assert_eq!(
            program_label(Some("acme-billing"), Provider::Shell, &presets),
            "custom agent"
        );
        assert_eq!(
            program_label(Some("opencode"), Provider::Shell, &presets),
            "OpenCode"
        );
        assert_eq!(program_label(None, Provider::Codex, &presets), "Codex");
    }

    #[test]
    fn an_agent_named_with_a_pipe_keeps_the_table_whole() {
        let f = figures(vec![tab("my|agent\nx", Some(MB))], 0);
        let table = f.markdown("0.1.0", "Linux", "PSS");
        assert!(table.contains("| Tab 1 (my\\|agent x) | 1 MB |\n"));
        assert!(!table.contains("| Running tabs |"));
    }

    #[test]
    fn no_running_tabs_says_so() {
        let table = figures(Vec::new(), 1).markdown("0.1.0", "Windows", "the private working set");
        assert!(table.contains("| Running tabs | None |\n"));
        assert!(table.contains("| Not running | 1 tab, using nothing |\n"));
    }

    #[test]
    fn startup_reads_in_milliseconds_then_seconds() {
        assert_eq!(startup_text(Duration::from_millis(412)), "412 ms");
        assert_eq!(startup_text(Duration::from_millis(1440)), "1.4 s");
    }

    #[test]
    fn a_long_interval_reads_in_minutes() {
        let s = share(
            Duration::from_secs(300),
            Duration::ZERO,
            Duration::from_secs(3),
        )
        .unwrap();
        assert_eq!(cpu_text(s), "1.0% of one core over 5 minutes");
    }
}
