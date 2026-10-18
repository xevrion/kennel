// The tray icon: the way back to kennel while its window is closed, the
// tabs waiting on you, and a way to quit for good.
//
// The workspace builds a `TrayModel` (ui/tray_model.rs) when it changes and
// hands it over only when it differs from the last one, so the tray costs
// nothing while kennel is idle. Every system shows the same `entries`, each
// in its own way, and picking one sends a `TrayCommand` back.

// The menu and the icons are drawn only by sni.rs so far; macOS and Windows
// draw them once 3e's backend lands.
#![cfg_attr(not(target_os = "linux"), allow(dead_code))]

use std::io::Cursor;

#[cfg(target_os = "linux")]
mod sni;
#[cfg(target_os = "linux")]
use sni as imp;

#[cfg(any(target_os = "macos", windows))]
mod none;
#[cfg(any(target_os = "macos", windows))]
use none as imp;

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
compile_error!(
    "kennel's tray has backends for Linux, macOS and Windows. A port adds one next to \
     sni.rs that provides the same `Tray`."
);

// `Tray::start(model, commands, cx)` puts the icon up and returns at once;
// `tray.show(model)` replaces what it shows. Without a tray to show in, both
// do nothing anyone can see. Dropping the `Tray` takes the icon down, so a
// switch can turn it off and on again by keeping an `Option<Tray>`.
pub use imp::Tray;

// Rows for tabs that need you, before the rest go under "… n more".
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
    // Whether any tab is idle in the background, so "sleep idle tabs" may
    // have something to do.
    pub sleepable: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub tab: u64,
    // "api fix · claude"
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
    SleepIdle,
    Quit,
    // Not picked by anyone: whether something on the bus hosts the icon,
    // said when that changes, so kennel can name other ways to quit.
    Hosted(bool),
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

    // The icon's tooltip.
    pub fn tooltip(&self) -> String {
        match (self.waiting.len(), self.awake) {
            (1, _) => "1 tab waits on you".into(),
            (0, 0) => "no tabs awake".into(),
            (0, awake) => format!("{awake} awake"),
            (waiting, _) => format!("{waiting} tabs wait on you"),
        }
    }

    // The menu, top to bottom.
    pub fn entries(&self) -> Vec<Entry> {
        let item = |label: &str, command| Entry::Item(label.into(), command);
        let mut entries = vec![item("show kennel", Some(TrayCommand::Show))];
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
        group("waiting on you", &self.waiting, &mut entries);
        group("finished", &self.finished, &mut entries);
        let more = (self.waiting.len() + self.finished.len()).saturating_sub(ROWS);
        if more > 0 {
            entries.push(Entry::Item(
                format!("… {more} more"),
                Some(TrayCommand::NeedsYou),
            ));
        }
        entries.push(Entry::Separator);
        entries.push(item("new tab…", Some(TrayCommand::NewTab)));
        let sleep = self.sleepable.then_some(TrayCommand::SleepIdle);
        entries.push(item("sleep idle tabs", sleep));
        entries.push(Entry::Separator);
        // The dots promise a question first, as alt+q asks.
        let quit = if self.awake > 0 {
            "quit kennel…"
        } else {
            "quit kennel"
        };
        entries.push(item(quit, Some(TrayCommand::Quit)));
        entries
    }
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
                label: format!("tab {tab} · claude"),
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
                "show kennel",
                "--",
                "new tab…",
                "(sleep idle tabs)",
                "--",
                "quit kennel"
            ]
        );
        assert!(!model.wants_you());
        assert_eq!(model.tooltip(), "no tabs awake");
    }

    #[test]
    fn tabs_that_need_you_are_listed_waiting_first() {
        let model = TrayModel {
            waiting: rows(&[3]),
            finished: rows(&[7, 8]),
            awake: 4,
            sleepable: true,
        };
        assert_eq!(
            labels(&model),
            [
                "show kennel",
                "--",
                "[waiting on you]",
                "tab 3 · claude",
                "[finished]",
                "tab 7 · claude",
                "tab 8 · claude",
                "--",
                "new tab…",
                "sleep idle tabs",
                "--",
                "quit kennel…"
            ]
        );
        assert!(model.wants_you());
        assert_eq!(model.tooltip(), "1 tab waits on you");
        let entries = model.entries();
        assert_eq!(
            entries[3],
            Entry::Item("tab 3 · claude".into(), Some(TrayCommand::ShowTab(3)))
        );
    }

    #[test]
    fn a_long_list_ends_in_a_way_to_the_rest() {
        let model = TrayModel {
            waiting: rows(&[1, 2, 3, 4]),
            finished: rows(&[5, 6, 7]),
            awake: 7,
            sleepable: false,
        };
        // Four waiting rows leave room for one finished one.
        assert_eq!(
            labels(&model)[2..10],
            [
                "[waiting on you]",
                "tab 1 · claude",
                "tab 2 · claude",
                "tab 3 · claude",
                "tab 4 · claude",
                "[finished]",
                "tab 5 · claude",
                "… 2 more"
            ]
        );
        assert!(
            model
                .entries()
                .contains(&Entry::Item("… 2 more".into(), Some(TrayCommand::NeedsYou)))
        );
        assert_eq!(model.tooltip(), "4 tabs wait on you");

        // Waiting tabs alone can fill the menu; finished ones are counted.
        let full = TrayModel {
            waiting: rows(&[1, 2, 3, 4, 5, 6]),
            ..model
        };
        let shown = labels(&full);
        assert!(!shown.contains(&"[finished]".to_string()));
        assert!(shown.contains(&"… 4 more".to_string()));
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
