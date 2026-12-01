// The tray icon: the way back to kennel while its window is closed, the
// tabs waiting on you, and a way to quit for good.
//
// The workspace builds a `TrayModel` (ui/tray_model.rs) when it changes and
// hands it over only when it differs from the last one, so the tray costs
// nothing while kennel is idle. Every system shows the same `entries`, each
// in its own way, and picking one sends a `TrayCommand` back.

use std::io::Cursor;

// Linux: a StatusNotifierItem through ksni.
#[cfg(target_os = "linux")]
mod sni;
#[cfg(target_os = "linux")]
use sni as imp;

// macOS and Windows: tray-icon's menu bar item and notification area icon,
// each with its own look below.
#[cfg(any(target_os = "macos", windows))]
mod tray_icon;
#[cfg(any(target_os = "macos", windows))]
use self::tray_icon as imp;

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
compile_error!(
    "kennel's tray has backends for Linux, macOS and Windows. A port adds one next to \
     sni.rs that provides the same `Tray`."
);

// `Tray::start(model, commands, cx)` puts the icon up and returns at once,
// and says through `TrayCommand::Hosted` whether anything shows it;
// `tray.show(model)` replaces what it shows. Without a tray to show in, both
// do nothing anyone can see. Dropping the `Tray` takes the icon down, so a
// switch can turn it off and on again by keeping an `Option<Tray>`.
pub use imp::Tray;

// The menu bar on macOS: a template image, which macOS draws in the menu
// bar's own colors, light or dark, and a menu on any click, as menu bar
// items open.
#[cfg(target_os = "macos")]
const LOOK: tray_icon::Look = tray_icon::Look {
    icons: &MENU_BAR,
    attention: &MENU_BAR_ATTENTION,
    click_opens: false,
    with_icon: ::tray_icon::TrayIconBuilder::with_icon_templated,
    set_icon: ::tray_icon::TrayIcon::set_icon_templated,
};

// The notification area on Windows: the app icon as drawn, a click to bring
// the window up and a right click for the menu, as Windows apps do.
#[cfg(windows)]
const LOOK: tray_icon::Look = tray_icon::Look {
    icons: &NOTIFICATION_AREA,
    attention: &NOTIFICATION_AREA_ATTENTION,
    click_opens: true,
    with_icon: ::tray_icon::TrayIconBuilder::with_icon,
    set_icon: ::tray_icon::TrayIcon::set_icon,
};

// Drawn by scripts/icons.sh. The menu bar is 22 pt tall, drawn at 2x for
// Retina screens; macOS halves it on the rest.
#[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]
const MENU_BAR: [&[u8]; 1] = [include_bytes!("../../assets/tray/mac-44.png")];
#[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]
const MENU_BAR_ATTENTION: [&[u8]; 1] = [include_bytes!("../../assets/tray/mac-attention-44.png")];
// For 100%, 150% and 200% scaling; Windows shrinks the nearest larger one
// for the sizes between.
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
const NOTIFICATION_AREA: [&[u8]; 3] = [
    include_bytes!("../../assets/tray/win-16.png"),
    include_bytes!("../../assets/tray/win-24.png"),
    include_bytes!("../../assets/tray/win-32.png"),
];
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
const NOTIFICATION_AREA_ATTENTION: [&[u8]; 3] = [
    include_bytes!("../../assets/tray/win-attention-16.png"),
    include_bytes!("../../assets/tray/win-attention-24.png"),
    include_bytes!("../../assets/tray/win-attention-32.png"),
];

// Rows for tabs that need you, before the rest go under "n more in kennel".
const ROWS: usize = 5;
// Tab names longer than this are cut short in the menu.
pub const NAME_WIDTH: usize = 32;

// What the tray shows, built from the workspace.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TrayModel {
    // Tabs waiting on you, longest wait first, as alt+u visits them.
    pub waiting: Vec<Row>,
    // Tabs that finished while you were on another one, oldest first.
    pub finished: Vec<Row>,
    // Running tabs. Quitting stops them, so it asks first when there are any.
    pub awake: usize,
    // Tabs waiting on you and tabs at work, counted as the sidebar's header
    // counts them: snoozed tabs wait too, though the menu leaves them out.
    pub blocked: usize,
    pub working: usize,
    // Whether any tab is idle in the background, so "sleep idle tabs" may
    // have something to do.
    pub sleepable: bool,
    // Whether the mini window (ui/mini.rs) is up, so the item says what
    // picking it does.
    pub mini: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub tab: u64,
    // "api fix · Claude"
    pub label: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayCommand {
    // Bring the window up, or open it again.
    Show,
    // The window, on this tab.
    ShowTab(u64),
    // The window, on the next tab that needs you (alt+u).
    NeedsYou,
    NewTab,
    // The window, with the plan usage popover open.
    Usage,
    SleepIdle,
    // Show or hide the mini window.
    Mini,
    // The window, with settings open, as cmd+, or ctrl+, opens them.
    Settings,
    Quit,
    // Not picked by anyone: whether something on the bus hosts the icon,
    // said when that changes, so kennel can name other ways to quit.
    Hosted(bool),
}

// The menu on macOS and Windows names its items by strings and hands back
// the name of the one picked, so each command has one.
#[cfg_attr(target_os = "linux", allow(dead_code))]
impl TrayCommand {
    pub fn id(self) -> String {
        match self {
            TrayCommand::Show => "show".into(),
            TrayCommand::ShowTab(tab) => format!("tab-{tab}"),
            TrayCommand::NeedsYou => "needs-you".into(),
            TrayCommand::NewTab => "new-tab".into(),
            TrayCommand::Usage => "usage".into(),
            TrayCommand::SleepIdle => "sleep-idle".into(),
            TrayCommand::Mini => "mini".into(),
            TrayCommand::Settings => "settings".into(),
            TrayCommand::Quit => "quit".into(),
            // Never on a menu.
            TrayCommand::Hosted(_) => String::new(),
        }
    }

    pub fn from_id(id: &str) -> Option<TrayCommand> {
        Some(match id {
            "show" => TrayCommand::Show,
            "needs-you" => TrayCommand::NeedsYou,
            "new-tab" => TrayCommand::NewTab,
            "usage" => TrayCommand::Usage,
            "sleep-idle" => TrayCommand::SleepIdle,
            "mini" => TrayCommand::Mini,
            "settings" => TrayCommand::Settings,
            "quit" => TrayCommand::Quit,
            _ => TrayCommand::ShowTab(id.strip_prefix("tab-")?.parse().ok()?),
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Entry {
    // Picking it sends the command. Without one it is an action with nothing
    // to do, drawn greyed out.
    Item(String, Option<TrayCommand>),
    // The title over a group of tabs. Nothing happens when it is picked; a
    // menu without section titles draws it like a greyed-out item.
    Heading(String),
    Separator,
}

impl TrayModel {
    // An amber dot on the icon, and the attention state where the panel
    // has one.
    pub fn wants_you(&self) -> bool {
        !self.waiting.is_empty()
    }

    // The icon's tooltip: the count atop the sidebar, in its words.
    pub fn tooltip(&self) -> String {
        match (self.blocked, self.working, self.awake) {
            (0, 0, 0) => "No tabs awake".into(),
            (0, 0, awake) => format!("{awake} awake"),
            (0, working, _) => format!("{working} working"),
            (blocked, _, _) => format!("{blocked} waiting"),
        }
    }

    // The menu, top to bottom.
    pub fn entries(&self) -> Vec<Entry> {
        let item = |label: &str, command| Entry::Item(label.into(), command);
        let mut entries = vec![item("Show Kennel", Some(TrayCommand::Show))];
        let mut room = ROWS;
        let mut group = |heading: &str, rows: &[Row], entries: &mut Vec<Entry>| {
            let shown = rows.len().min(room);
            if shown == 0 {
                return;
            }
            room -= shown;
            entries.push(Entry::Heading(heading.into()));
            for row in &rows[..shown] {
                entries.push(Entry::Item(
                    row.label.clone(),
                    Some(TrayCommand::ShowTab(row.tab)),
                ));
            }
        };
        if !self.waiting.is_empty() || !self.finished.is_empty() {
            entries.push(Entry::Separator);
        }
        group("Waiting on You", &self.waiting, &mut entries);
        group("Finished", &self.finished, &mut entries);
        // Picked, it goes where alt+u goes, so it names where they are
        // rather than promising a longer list.
        let more = (self.waiting.len() + self.finished.len()).saturating_sub(ROWS);
        if more > 0 {
            entries.push(Entry::Item(
                format!("{more} More in Kennel"),
                Some(TrayCommand::NeedsYou),
            ));
        }
        entries.push(Entry::Separator);
        entries.push(item("New Tab…", Some(TrayCommand::NewTab)));
        entries.push(item("Plan Usage", Some(TrayCommand::Usage)));
        let mini = if self.mini {
            "Hide Mini Window"
        } else {
            "Show Mini Window"
        };
        entries.push(item(mini, Some(TrayCommand::Mini)));
        let sleep = self.sleepable.then_some(TrayCommand::SleepIdle);
        entries.push(item("Sleep Idle Tabs", sleep));
        entries.push(Entry::Separator);
        // Last but for quitting, where menu bar menus keep it.
        entries.push(item("Settings…", Some(TrayCommand::Settings)));
        // The dots promise a question first, as alt+q asks.
        let quit = if self.awake > 0 {
            "Quit Kennel…"
        } else {
            "Quit Kennel"
        };
        entries.push(item(quit, Some(TrayCommand::Quit)));
        entries
    }
}

// A menu label as macOS and Windows menus should show it. Both read one
// ampersand as "underline the next letter" and drop it, so a tab named
// "R&D" doubles it, and Windows shows what follows a tab character as the
// item's shortcut, so that becomes a space.
#[cfg_attr(target_os = "linux", allow(dead_code))]
pub fn menu_label(label: &str) -> String {
    label.replace('&', "&&").replace('\t', " ")
}

// The tooltip where it is one line, with kennel's name first.
#[cfg_attr(target_os = "linux", allow(dead_code))]
pub fn tooltip_line(model: &TrayModel) -> String {
    format!("Kennel · {}", model.tooltip())
}

// Which of the icons, `sizes` px wide, to show at `wanted` px: the smallest
// that is at least as big, as shrinking blurs less than stretching, else the
// biggest.
#[cfg_attr(target_os = "linux", allow(dead_code))]
pub fn fitting(sizes: &[u32], wanted: u32) -> Option<usize> {
    let bigger = (0..sizes.len())
        .filter(|&i| sizes[i] >= wanted)
        .min_by_key(|&i| sizes[i]);
    bigger.or_else(|| (0..sizes.len()).max_by_key(|&i| sizes[i]))
}

// A bundled PNG as 8-bit RGBA: its width, height and pixels. None means the
// file is broken or not RGBA, which the tests rule out for the bundled ones.
pub fn rgba(png: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    let mut reader = png::Decoder::new(Cursor::new(png)).read_info().ok()?;
    let mut pixels = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut pixels).ok()?;
    if info.color_type != png::ColorType::Rgba || info.bit_depth != png::BitDepth::Eight {
        return None;
    }
    pixels.truncate(info.buffer_size());
    Some((info.width, info.height, pixels))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(tabs: &[u64]) -> Vec<Row> {
        tabs.iter()
            .map(|&tab| Row {
                tab,
                label: format!("tab {tab} · Claude"),
            })
            .collect()
    }

    fn labels(model: &TrayModel) -> Vec<String> {
        model
            .entries()
            .into_iter()
            .map(|entry| match entry {
                Entry::Item(label, Some(_)) => label,
                Entry::Item(label, None) => format!("({label})"),
                Entry::Heading(label) => format!("[{label}]"),
                Entry::Separator => "--".into(),
            })
            .collect()
    }

    #[test]
    fn an_idle_kennel_has_the_short_menu() {
        let model = TrayModel::default();
        assert_eq!(
            labels(&model),
            [
                "Show Kennel",
                "--",
                "New Tab…",
                "Plan Usage",
                "Show Mini Window",
                "(Sleep Idle Tabs)",
                "--",
                "Settings…",
                "Quit Kennel"
            ]
        );
        assert!(!model.wants_you());
        assert_eq!(model.tooltip(), "No tabs awake");
        // With the mini window up, the same item takes it down.
        let up = TrayModel {
            mini: true,
            ..TrayModel::default()
        };
        assert!(up.entries().contains(&Entry::Item(
            "Hide Mini Window".into(),
            Some(TrayCommand::Mini)
        )));
    }

    #[test]
    fn tabs_that_need_you_are_listed_waiting_first() {
        let model = TrayModel {
            waiting: rows(&[3]),
            finished: rows(&[7, 8]),
            awake: 4,
            blocked: 1,
            working: 0,
            sleepable: true,
            mini: false,
        };
        assert_eq!(
            labels(&model),
            [
                "Show Kennel",
                "--",
                "[Waiting on You]",
                "tab 3 · Claude",
                "[Finished]",
                "tab 7 · Claude",
                "tab 8 · Claude",
                "--",
                "New Tab…",
                "Plan Usage",
                "Show Mini Window",
                "Sleep Idle Tabs",
                "--",
                "Settings…",
                "Quit Kennel…"
            ]
        );
        assert!(model.wants_you());
        assert_eq!(model.tooltip(), "1 waiting");
        let entries = model.entries();
        assert_eq!(
            entries[3],
            Entry::Item("tab 3 · Claude".into(), Some(TrayCommand::ShowTab(3)))
        );
    }

    #[test]
    fn a_long_list_ends_in_a_way_to_the_rest() {
        let model = TrayModel {
            waiting: rows(&[1, 2, 3, 4]),
            finished: rows(&[5, 6, 7]),
            awake: 7,
            blocked: 4,
            working: 0,
            sleepable: false,
            mini: false,
        };
        // Four waiting rows leave room for one finished one.
        assert_eq!(
            labels(&model)[2..10],
            [
                "[Waiting on You]",
                "tab 1 · Claude",
                "tab 2 · Claude",
                "tab 3 · Claude",
                "tab 4 · Claude",
                "[Finished]",
                "tab 5 · Claude",
                "2 More in Kennel"
            ]
        );
        assert!(model.entries().contains(&Entry::Item(
            "2 More in Kennel".into(),
            Some(TrayCommand::NeedsYou)
        )));
        assert_eq!(model.tooltip(), "4 waiting");

        // Waiting tabs alone can fill the menu; finished ones are counted.
        let full = TrayModel {
            waiting: rows(&[1, 2, 3, 4, 5, 6]),
            ..model
        };
        let shown = labels(&full);
        assert!(!shown.contains(&"[Finished]".to_string()));
        assert!(shown.contains(&"4 More in Kennel".to_string()));
    }

    #[test]
    fn finished_tabs_alone_put_no_dot_on_the_icon() {
        let model = TrayModel {
            finished: rows(&[2]),
            awake: 2,
            ..TrayModel::default()
        };
        assert!(!model.wants_you());
        assert_eq!(model.tooltip(), "2 awake");
    }

    #[test]
    fn every_menu_command_survives_its_id() {
        let commands = [
            TrayCommand::Show,
            TrayCommand::ShowTab(42),
            TrayCommand::NeedsYou,
            TrayCommand::NewTab,
            TrayCommand::Usage,
            TrayCommand::SleepIdle,
            TrayCommand::Mini,
            TrayCommand::Settings,
            TrayCommand::Quit,
        ];
        for command in commands {
            assert_eq!(TrayCommand::from_id(&command.id()), Some(command));
        }
        // What the menu names on its own: headings, greyed-out items.
        assert_eq!(TrayCommand::from_id(""), None);
        assert_eq!(TrayCommand::from_id("17"), None);
        assert_eq!(TrayCommand::from_id("tab-"), None);
        assert_eq!(TrayCommand::from_id("tab-x"), None);
        assert_eq!(TrayCommand::from_id(&TrayCommand::Hosted(true).id()), None);
        // Every row of a full menu is told apart from the rest.
        let model = TrayModel {
            waiting: rows(&[1, 2]),
            finished: rows(&[3]),
            awake: 3,
            blocked: 2,
            working: 0,
            sleepable: true,
            mini: true,
        };
        let mut ids: Vec<String> = model
            .entries()
            .into_iter()
            .filter_map(|entry| match entry {
                Entry::Item(_, Some(command)) => Some(command.id()),
                _ => None,
            })
            .collect();
        let count = ids.len();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), count);
    }

    #[test]
    fn ampersands_in_tab_names_show() {
        assert_eq!(menu_label("R&D · Claude"), "R&&D · Claude");
        assert_eq!(menu_label("a\tb"), "a b");
        assert_eq!(menu_label("Show Kennel"), "Show Kennel");
    }

    #[test]
    fn the_one_line_tooltip_names_kennel() {
        let model = TrayModel {
            waiting: rows(&[1, 2]),
            blocked: 2,
            ..TrayModel::default()
        };
        assert_eq!(tooltip_line(&model), "Kennel · 2 waiting");
    }

    #[test]
    fn the_tooltip_leads_as_the_sidebar_does() {
        // Tabs at work come before the plain awake count.
        let working = TrayModel {
            awake: 3,
            working: 2,
            ..TrayModel::default()
        };
        assert_eq!(working.tooltip(), "2 working");
        // A snoozed tab is out of the menu and puts no dot on the icon,
        // but the sidebar still counts it as waiting, and so does this.
        let snoozed = TrayModel {
            blocked: 1,
            ..working
        };
        assert!(!snoozed.wants_you());
        assert_eq!(snoozed.tooltip(), "1 waiting");
    }

    #[test]
    fn the_icon_fitting_the_scale_is_picked() {
        let sizes = [16, 24, 32];
        // 100%, 125%, 150%, 200% and 250% scaling.
        assert_eq!(fitting(&sizes, 16), Some(0));
        assert_eq!(fitting(&sizes, 20), Some(1));
        assert_eq!(fitting(&sizes, 24), Some(1));
        assert_eq!(fitting(&sizes, 32), Some(2));
        assert_eq!(fitting(&sizes, 40), Some(2));
        assert_eq!(fitting(&[44], 16), Some(0));
        assert_eq!(fitting(&[], 16), None);
    }

    fn decoded(pngs: &[&[u8]]) -> Vec<(u32, u32, Vec<u8>)> {
        pngs.iter()
            .map(|png| rgba(png).expect("RGBA PNG"))
            .collect()
    }

    fn sizes(icons: &[(u32, u32, Vec<u8>)]) -> Vec<(u32, u32)> {
        icons.iter().map(|(w, h, _)| (*w, *h)).collect()
    }

    // Whether the badge's amber dot is there, at three quarters of the way
    // across and down. The app icon has a smaller amber dot of its own, up
    // on its front pane.
    fn badged((size, _, pixels): &(u32, u32, Vec<u8>)) -> bool {
        let at = (size * 3 / 4 * size + size * 3 / 4) as usize * 4;
        let p = &pixels[at..at + 4];
        p[0] > 230 && p[1] > 140 && p[2] < 40 && p[3] == 255
    }

    #[test]
    fn the_menu_bar_icons_are_templates_and_only_one_has_the_dot() {
        let plain = decoded(&MENU_BAR);
        let attention = decoded(&MENU_BAR_ATTENTION);
        assert_eq!(sizes(&plain), [(44, 44)]);
        assert_eq!(sizes(&attention), [(44, 44)]);
        // A template is drawn from its alpha alone, so it is black.
        for (_, _, pixels) in plain.iter().chain(&attention) {
            assert!(
                pixels
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .all(|p| p[3] == 0 || p[..3] == [0, 0, 0])
            );
        }
        // The dot sits in the bottom right corner, by the hound's tail, with
        // a clear ring around it so it reads apart from the hound; only the
        // attention icon has it.
        let alpha = |pixels: &[u8], x: usize, y: usize| pixels[(y * 44 + x) * 4 + 3];
        assert_eq!(alpha(&attention[0].2, 36, 36), 255, "the dot");
        assert_eq!(alpha(&attention[0].2, 28, 35), 0, "the ring around the dot");
        assert_eq!(
            alpha(&plain[0].2, 28, 35),
            255,
            "the hound, where the ring is cut"
        );
    }

    #[test]
    fn the_notification_area_icons_come_at_three_scales_and_only_one_set_has_the_dot() {
        let plain = decoded(&NOTIFICATION_AREA);
        let attention = decoded(&NOTIFICATION_AREA_ATTENTION);
        assert_eq!(sizes(&plain), [(16, 16), (24, 24), (32, 32)]);
        assert_eq!(sizes(&attention), sizes(&plain));
        assert!(!plain.iter().any(badged));
        assert!(attention.iter().all(badged));
    }

    #[test]
    fn png_pixels_come_out_as_rgba() {
        // A 1x1 opaque orange pixel.
        let mut png = Vec::new();
        let mut encoder = png::Encoder::new(&mut png, 1, 1);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(&[245, 158, 11, 255]).unwrap();
        writer.finish().unwrap();
        assert_eq!(rgba(&png), Some((1, 1, vec![245, 158, 11, 255])));
        assert_eq!(rgba(b"not a png"), None);
    }
}
