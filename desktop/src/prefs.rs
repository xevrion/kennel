use std::fs;
use std::io;
use std::path::Path;
use std::time::Duration;

use kennel::provider::Provider;
use serde::{Deserialize, Serialize};

const FILE: &str = "desktop.json";

pub const FONT_DEFAULT: f32 = 14.;
pub const FONT_MIN: f32 = 8.;
pub const FONT_MAX: f32 = 32.;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeChoice {
    // Follows the desktop's light or dark setting.
    #[default]
    System,
    Dark,
    Light,
}

impl ThemeChoice {
    pub const ALL: [ThemeChoice; 3] = [ThemeChoice::System, ThemeChoice::Dark, ThemeChoice::Light];

    pub fn label(self) -> &'static str {
        match self {
            ThemeChoice::System => "system",
            ThemeChoice::Dark => "dark",
            ThemeChoice::Light => "light",
        }
    }
}

// How long a tab in the background sits idle before kennel puts it to
// sleep. Waking resumes the session, so this only gives memory back.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SleepAfter {
    #[default]
    #[serde(rename = "never")]
    Never,
    #[serde(rename = "15m")]
    Minutes15,
    #[serde(rename = "1h")]
    Hour,
    #[serde(rename = "4h")]
    Hours4,
}

impl SleepAfter {
    pub const ALL: [SleepAfter; 4] = [
        SleepAfter::Never,
        SleepAfter::Minutes15,
        SleepAfter::Hour,
        SleepAfter::Hours4,
    ];

    pub fn label(self) -> &'static str {
        match self {
            SleepAfter::Never => "never",
            SleepAfter::Minutes15 => "15 min",
            SleepAfter::Hour => "1 hour",
            SleepAfter::Hours4 => "4 hours",
        }
    }

    pub fn after(self) -> Option<Duration> {
        let minutes = match self {
            SleepAfter::Never => return None,
            SleepAfter::Minutes15 => 15,
            SleepAfter::Hour => 60,
            SleepAfter::Hours4 => 240,
        };
        Some(Duration::from_secs(minutes * 60))
    }
}

// The window, the sidebar and the settings page, per machine, next to
// tabs.json. Losing them costs nothing, so a missing or broken file just means
// defaults, and a field the file lacks gets its default.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    pub sidebar_width: f32,
    // None shows the sidebar when the window is wide enough; the hide and
    // show buttons and alt+s pin it either way.
    pub sidebar: Option<bool>,
    pub window_width: f32,
    pub window_height: f32,
    pub font_size: f32,
    pub theme: ThemeChoice,
    // What the new tab dialog starts on: one of your agents when `agent`
    // names one, else `provider`.
    pub provider: Provider,
    pub agent: Option<String>,
    // Whether closing a running tab asks first.
    pub confirm_close: bool,
    // Whether an agent finishing or waiting in a tab you are not looking at
    // sends a desktop notification.
    pub notify: bool,
    // Whether closing the window while tabs run leaves them running, with
    // kennel out of sight until it is opened again. Off, closing asks to
    // quit like alt+q.
    pub keep_running: bool,
    pub sleep_idle: SleepAfter,
    // Whether sleeping and exited tabs leave the sidebar (alt+shift+h).
    pub hide_asleep: bool,
    // Whether claude tabs started from now on report their usage limits,
    // context and cost to kennel through claude's status line (see
    // statusline.rs). Your own status line still shows either way.
    pub claude_usage: bool,
}

impl Default for Prefs {
    fn default() -> Prefs {
        Prefs {
            sidebar_width: 264.,
            sidebar: None,
            window_width: 1280.,
            window_height: 800.,
            font_size: FONT_DEFAULT,
            theme: ThemeChoice::System,
            provider: Provider::Claude,
            agent: None,
            confirm_close: true,
            notify: true,
            keep_running: true,
            sleep_idle: SleepAfter::Never,
            hide_asleep: false,
            claude_usage: true,
        }
    }
}

impl Prefs {
    pub fn font_size(&self) -> f32 {
        self.font_size.round().clamp(FONT_MIN, FONT_MAX)
    }
}

pub fn load(dir: &Path) -> Prefs {
    fs::read_to_string(dir.join(FILE))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

pub fn save(dir: &Path, prefs: &Prefs) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    let mut json = serde_json::to_vec_pretty(prefs)?;
    json.push(b'\n');
    let tmp = dir.join(format!("{FILE}.tmp"));
    fs::write(&tmp, json)?;
    fs::rename(tmp, dir.join(FILE))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_fallbacks() {
        let tmp = tempfile::tempdir().unwrap();
        assert_eq!(load(tmp.path()), Prefs::default());
        let prefs = Prefs {
            sidebar_width: 300.,
            sidebar: Some(false),
            font_size: 16.,
            theme: ThemeChoice::Light,
            provider: Provider::Codex,
            agent: Some("opencode".into()),
            confirm_close: false,
            notify: false,
            keep_running: false,
            sleep_idle: SleepAfter::Hour,
            hide_asleep: true,
            claude_usage: false,
            ..Prefs::default()
        };
        save(tmp.path(), &prefs).unwrap();
        assert_eq!(load(tmp.path()), prefs);
        let text = fs::read_to_string(tmp.path().join(FILE)).unwrap();
        assert!(text.contains(r#""sleep_idle": "1h""#), "{text}");
        // A file from before the setting existed never sleeps anything.
        fs::write(tmp.path().join(FILE), r#"{"sidebar_width": 320}"#).unwrap();
        assert_eq!(load(tmp.path()).sidebar_width, 320.);
        assert!(load(tmp.path()).confirm_close);
        assert!(load(tmp.path()).notify);
        assert!(load(tmp.path()).keep_running);
        assert_eq!(load(tmp.path()).sleep_idle, SleepAfter::Never);
        assert!(!load(tmp.path()).hide_asleep);
        assert!(load(tmp.path()).claude_usage);
        fs::write(tmp.path().join(FILE), "{ broken").unwrap();
        assert_eq!(load(tmp.path()), Prefs::default());
    }

    #[test]
    fn font_size_stays_in_range() {
        let prefs = |font_size| Prefs {
            font_size,
            ..Prefs::default()
        };
        assert_eq!(prefs(3.).font_size(), FONT_MIN);
        assert_eq!(prefs(99.).font_size(), FONT_MAX);
        assert_eq!(prefs(15.4).font_size(), 15.);
    }
}
