use std::path::Path;
use std::time::{Duration, SystemTime};

use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use crate::{paths, platform};

pub fn fit(text: &str, width: usize) -> String {
    if text.width() <= width {
        return text.to_string();
    }
    if width == 0 {
        return String::new();
    }
    let mut out = String::new();
    let mut used = 0;
    for c in text.chars() {
        let w = c.width().unwrap_or(0);
        if used + w > width - 1 {
            break;
        }
        out.push(c);
        used += w;
    }
    out.push('…');
    out
}

pub fn wrap(text: &str, width: usize) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::new();
    for word in text.split_whitespace() {
        if !line.is_empty() && line.width() + 1 + word.width() > width {
            lines.push(std::mem::take(&mut line));
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(word);
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines.into_iter().map(|l| fit(&l, width)).collect()
}

// Like fish: ~/Coding/iitj-5th-sem/os-lab becomes ~/C/iitj-5th-sem/os-lab when
// it doesn't fit, shortening from the left and always keeping the last part.
// Written with the system's separator, so `~\C\api` on Windows.
pub fn short_path(path: &Path, home: &Path, width: usize) -> String {
    shorten(paths::tilde(path, home), platform::SEPARATORS[0], width)
}

fn shorten(full: String, separator: char, width: usize) -> String {
    if full.width() <= width {
        return full;
    }
    let mut parts: Vec<String> = full.split(separator).map(String::from).collect();
    let last = parts.len().saturating_sub(1);
    let sep = separator.to_string();
    for i in 0..last {
        let part = &parts[i];
        // A Windows drive (`C:`) says where the path is, like the leading
        // slash it takes the place of.
        let drive = separator == '\\' && i == 0 && part.ends_with(':');
        if part.is_empty() || part == "~" || drive {
            continue;
        }
        let keep = if part.starts_with('.') { 2 } else { 1 };
        parts[i] = part.chars().take(keep).collect();
        let joined = parts.join(&sep);
        if joined.width() <= width {
            return joined;
        }
    }
    fit(&parts.join(&sep), width)
}

pub fn age(modified: SystemTime, now: SystemTime) -> String {
    let secs = now
        .duration_since(modified)
        .unwrap_or(Duration::ZERO)
        .as_secs();
    match secs {
        0..60 => "now".into(),
        60..3600 => format!("{}m", secs / 60),
        3600..86_400 => format!("{}h", secs / 3600),
        86_400..604_800 => format!("{}d", secs / 86_400),
        604_800..2_592_000 => format!("{}w", secs / 604_800),
        2_592_000..31_536_000 => format!("{}mo", secs / 2_592_000),
        _ => format!("{}y", secs / 31_536_000),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fit_cuts_on_width_with_one_ellipsis() {
        assert_eq!(fit("psdlift", 10), "psdlift");
        assert_eq!(fit("launchmaxxing", 8), "launchm…");
        assert_eq!(fit("你好世界", 5), "你好…");
        assert_eq!(fit("abc", 0), "");
        assert_eq!(fit("abc", 1), "…");
    }

    #[test]
    fn wraps_on_words() {
        assert_eq!(
            wrap("the session stays on disk", 12),
            ["the session", "stays on", "disk"]
        );
        assert_eq!(wrap("averyveryverylongword x", 6), ["avery…", "x"]);
        assert!(wrap("  ", 10).is_empty());
    }

    #[test]
    fn paths_shorten_like_fish() {
        let home = Path::new("/home/me");
        let p = Path::new("/home/me/Coding/iitj-5th-sem/operating-systems-lab");
        assert_eq!(
            short_path(p, home, 60),
            "~/Coding/iitj-5th-sem/operating-systems-lab"
        );
        assert_eq!(short_path(p, home, 34), "~/C/i/operating-systems-lab");
        assert_eq!(
            short_path(Path::new("/home/me/.config/x"), home, 8),
            "~/.c/x"
        );
        assert_eq!(short_path(home, home, 10), "~");
        assert_eq!(short_path(Path::new("/tmp/a"), home, 10), "/tmp/a");
        assert_eq!(short_path(p, home, 10).width(), 10);
    }

    #[test]
    fn windows_paths_shorten_by_backslash_and_keep_the_drive() {
        let short = |full: &str, width| shorten(full.into(), '\\', width);
        let p = r"~\Coding\iitj-5th-sem\operating-systems-lab";
        assert_eq!(short(p, 60), p);
        assert_eq!(short(p, 34), r"~\C\i\operating-systems-lab");
        assert_eq!(short(r"C:\tools\agents\aider", 16), r"C:\t\a\aider");
        assert_eq!(short(r"~\.config\x", 8), r"~\.c\x");
    }

    #[test]
    fn ages() {
        let now = SystemTime::now();
        let ago = |s| age(now - Duration::from_secs(s), now);
        assert_eq!(ago(5), "now");
        assert_eq!(ago(180), "3m");
        assert_eq!(ago(5 * 3600), "5h");
        assert_eq!(ago(2 * 86_400), "2d");
        assert_eq!(ago(21 * 86_400), "3w");
        assert_eq!(ago(100 * 86_400), "3mo");
        assert_eq!(age(now + Duration::from_secs(9), now), "now");
    }
}
