// File paths written in a tab's output, the line they point at, and the
// "[Image #N]" markers claude puts where you pasted an image. Finding them is
// plain text work on one logical line at a time; whether a path is real is
// for the caller to check against the tab's folder.

use std::path::{Path, PathBuf};

use crate::paths::expand_home;

// What a stretch of output names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Spot {
    // A path as written, maybe with the line and column after it.
    File {
        path: String,
        line: Option<u32>,
        col: Option<u32>,
    },
    // claude's "[Image #3]": the third image pasted into the session.
    Pasted(u32),
}

// A spot and the chars of the line it covers, end exclusive.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub start: usize,
    pub end: usize,
    pub spot: Spot,
}

// The images kennel can show, by extension, compared without case.
pub const IMAGE_EXTENSIONS: [&str; 7] = ["png", "jpg", "jpeg", "gif", "webp", "bmp", "svg"];

pub fn is_image(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| IMAGE_EXTENSIONS.iter().any(|x| x.eq_ignore_ascii_case(e)))
}

// Every path-like word and pasted image marker in a line of text, in order.
pub fn find(text: &[char]) -> Vec<Found> {
    let mut found = pasted_markers(text);
    let mut i = 0;
    while i < text.len() {
        let starts = path_char(text[i]) && (i == 0 || !path_char(text[i - 1]));
        if !starts {
            i += 1;
            continue;
        }
        let mut end = i;
        while end < text.len() && path_char(text[end]) {
            end += 1;
        }
        let next = end;
        // A full stop or a dash after a path is the sentence's.
        while end > i + 1 && matches!(text[end - 1], '.' | '-') && !dots_only(&text[i..end]) {
            end -= 1;
        }
        let word: String = text[i..end].iter().collect();
        if looks_like_path(&word) && !inside(&found, i) {
            let (line, col, tail) = position_after(&text[end..]);
            found.push(Found {
                start: i,
                end: end + tail,
                spot: Spot::File {
                    path: word,
                    line,
                    col,
                },
            });
        }
        i = next.max(i + 1);
    }
    found.sort_by_key(|f| f.start);
    found
}

// Where a path written in a tab's folder `cwd` could be on disk, most
// likely first. "a/src/x.rs" in a git diff is "src/x.rs".
pub fn candidates(path: &str, cwd: &Path, home: &Path) -> Vec<PathBuf> {
    let expanded = expand_home(path, home);
    if expanded.is_absolute() {
        return vec![expanded];
    }
    let mut out = vec![cwd.join(&expanded)];
    for prefix in ["a/", "b/"] {
        if let Some(rest) = path.strip_prefix(prefix).filter(|r| !r.is_empty()) {
            out.push(cwd.join(rest));
        }
    }
    out
}

// The first of `candidates` that is a file.
pub fn resolve(path: &str, cwd: &Path, home: &Path) -> Option<PathBuf> {
    candidates(path, cwd, home)
        .into_iter()
        .find(|p| p.is_file())
}

const FILE_SCHEME: &str = "file://";

// Whether a link is to a file:// address, in any case. One that
// path_of_url finds no path in is never handed to the system instead: on
// Windows file://server/ opens that computer's shares in Explorer, which
// signs in to it with your login.
pub fn is_file_url(url: &str) -> bool {
    url.get(..FILE_SCHEME.len())
        .is_some_and(|s| s.eq_ignore_ascii_case(FILE_SCHEME))
}

// The path a file:// URL names, decoded: a program's hyperlink to a file
// opens as that path does, never through the desktop, which would run a
// script or an app.
//
// On Linux and macOS the computer named in the URL is left out, since
// `ls --hyperlink` names this one. On Windows (`windows`), file:///C:/x is
// C:/x, and a computer other than localhost is a share on it:
// file://server/share/x is \\server\share\x.
//
// None for a file:// URL that names no path (file:///, file://host,
// file://host/): such a link must open nothing at all (see is_file_url).
pub fn path_of_url(url: &str, windows: bool) -> Option<String> {
    if !is_file_url(url) {
        return None;
    }
    let rest = &url[FILE_SCHEME.len()..];
    let rest = rest.split(['?', '#']).next().unwrap_or_default();
    let slash = rest.find('/')?;
    let (host, path) = rest.split_at(slash);
    if path == "/" {
        return None;
    }
    let path = String::from_utf8(percent_decoded(path)).ok()?;
    if !windows {
        return Some(path);
    }
    if !host.is_empty() && !host.eq_ignore_ascii_case("localhost") {
        return Some(format!(r"\\{host}{path}").replace('/', r"\"));
    }
    // "/C:/x" or "/C|/x", as some programs write the drive.
    match path.as_bytes() {
        [b'/', letter, b':' | b'|', b'/', ..] if letter.is_ascii_alphabetic() => {
            Some(format!("{}:{}", *letter as char, &path[3..]))
        }
        _ => Some(path),
    }
}

// Whether looking a path up would reach another computer: on Windows
// (`windows`) a path that starts with two slashes, either way round, is a
// share (\\server\share, //server/share) or a device. Windows may send the
// user's login hash to whatever computer that names, so kennel looks one
// up only when you click it, never because the pointer rests on it.
pub fn on_another_computer(path: &str, windows: bool) -> bool {
    let slash = |b: &u8| matches!(b, b'/' | b'\\');
    windows
        && path
            .as_bytes()
            .get(..2)
            .is_some_and(|two| two.iter().all(slash))
}

// %XX as the byte it stands for; a % without two hex digits after it stays.
fn percent_decoded(text: &str) -> Vec<u8> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = bytes
            .get(i + 1..i + 3)
            .filter(|h| h.iter().all(u8::is_ascii_hexdigit))
            .and_then(|h| std::str::from_utf8(h).ok())
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        match (bytes[i], hex) {
            (b'%', Some(byte)) => {
                out.push(byte);
                i += 3;
            }
            (byte, _) => {
                out.push(byte);
                i += 1;
            }
        }
    }
    out
}

pub(crate) fn path_char(c: char) -> bool {
    c.is_alphanumeric() || "/._-~+@".contains(c)
}

fn dots_only(word: &[char]) -> bool {
    word.iter().all(|&c| c == '.' || c == '/')
}

// A word is worth checking on disk when it has a folder in it or ends in an
// extension with a letter: src/x.rs, ./run, ~/a.png, Cargo.toml. Versions
// (1.2.3), flags and URLs are not.
fn looks_like_path(word: &str) -> bool {
    if word.starts_with("//") || word.starts_with('-') || !word.chars().any(char::is_alphanumeric) {
        return false;
    }
    if word.contains('~') && !(word == "~" || word.starts_with("~/")) {
        return false;
    }
    if word.contains('/') {
        // "a/b" alone is too often prose (and/or, w/o); a folder with a
        // file in it, or a path from root or home, is not.
        return word.starts_with(['/', '~', '.'])
            || word.matches('/').count() > 1
            || has_extension(word);
    }
    has_extension(word)
}

fn has_extension(word: &str) -> bool {
    let name = word.rsplit('/').next().unwrap_or(word);
    match name.rsplit_once('.') {
        Some((stem, ext)) => {
            !stem.is_empty()
                && stem.chars().any(char::is_alphanumeric)
                && (1..=10).contains(&ext.len())
                && ext.chars().all(|c| c.is_ascii_alphanumeric())
                && ext.chars().any(|c| c.is_ascii_alphabetic())
        }
        None => false,
    }
}

// The line and column written right after a path, and how many chars of
// that belong to the link: ":42", ":42:7", "(42,7)" join it; the line in
// `", line 42"` (Python) and " line 42" is read but stays outside.
pub(crate) fn position_after(rest: &[char]) -> (Option<u32>, Option<u32>, usize) {
    if rest.first() == Some(&':') {
        let (line, n) = number(&rest[1..]);
        if line.is_some() {
            let after = 1 + n;
            if rest.get(after) == Some(&':') {
                let (col, m) = number(&rest[after + 1..]);
                if col.is_some() {
                    return (line, col, after + 1 + m);
                }
            }
            return (line, None, after);
        }
    }
    if rest.first() == Some(&'(') {
        let (line, n) = number(&rest[1..]);
        if line.is_some() {
            let mut at = 1 + n;
            let mut col = None;
            if rest.get(at) == Some(&',') {
                let (c, m) = number(&rest[at + 1..]);
                col = c;
                at += 1 + m;
            }
            if rest.get(at) == Some(&')') {
                return (line, col, at + 1);
            }
        }
    }
    let text: String = rest.iter().take(16).collect::<String>().to_lowercase();
    for lead in ["\", line ", ", line ", " line ", " on line ", ":line "] {
        if let Some(after) = text.strip_prefix(lead) {
            let digits: Vec<char> = after.chars().collect();
            let (line, _) = number(&digits);
            if line.is_some() {
                return (line, None, 0);
            }
        }
    }
    (None, None, 0)
}

// The number at the start of `text` and how many chars it took.
fn number(text: &[char]) -> (Option<u32>, usize) {
    let n = text.iter().take_while(|c| c.is_ascii_digit()).count();
    let value: String = text[..n].iter().collect();
    (value.parse().ok(), n)
}

const MARKER: &str = "[Image #";

fn pasted_markers(text: &[char]) -> Vec<Found> {
    let marker: Vec<char> = MARKER.chars().collect();
    let mut found = Vec::new();
    let mut i = 0;
    while i + marker.len() < text.len() {
        if !text[i..].starts_with(&marker) {
            i += 1;
            continue;
        }
        let at = i + marker.len();
        let (n, len) = number(&text[at..]);
        match n {
            Some(n) if text.get(at + len) == Some(&']') => {
                found.push(Found {
                    start: i,
                    end: at + len + 1,
                    spot: Spot::Pasted(n),
                });
                i = at + len + 1;
            }
            _ => i += 1,
        }
    }
    found
}

fn inside(found: &[Found], at: usize) -> bool {
    found.iter().any(|f| (f.start..f.end).contains(&at))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spots(text: &str) -> Vec<(String, Spot)> {
        let chars: Vec<char> = text.chars().collect();
        find(&chars)
            .into_iter()
            .map(|f| (chars[f.start..f.end].iter().collect(), f.spot))
            .collect()
    }

    fn file(path: &str, line: Option<u32>, col: Option<u32>) -> Spot {
        Spot::File {
            path: path.into(),
            line,
            col,
        }
    }

    #[test]
    fn paths_with_lines_and_columns() {
        assert_eq!(
            spots("error at src/foo.rs:42 and ./a/b.ts:10:5."),
            [
                ("src/foo.rs:42".into(), file("src/foo.rs", Some(42), None)),
                ("./a/b.ts:10:5".into(), file("./a/b.ts", Some(10), Some(5))),
            ]
        );
        assert_eq!(
            spots("  --> desktop/src/app.rs:120:9"),
            [(
                "desktop/src/app.rs:120:9".into(),
                file("desktop/src/app.rs", Some(120), Some(9))
            )]
        );
        assert_eq!(
            spots("src/a.ts(10,5): error TS2304"),
            [("src/a.ts(10,5)".into(), file("src/a.ts", Some(10), Some(5)))]
        );
    }

    #[test]
    fn lines_written_out_in_words() {
        assert_eq!(
            spots("panicked at src/x.rs line 42"),
            [("src/x.rs".into(), file("src/x.rs", Some(42), None))]
        );
        assert_eq!(
            spots("  File \"/srv/app/main.py\", line 7, in run"),
            [(
                "/srv/app/main.py".into(),
                file("/srv/app/main.py", Some(7), None)
            )]
        );
    }

    #[test]
    fn plain_paths_and_images() {
        assert_eq!(
            spots("wrote ~/shots/a.png and /tmp/b.JPG, see Cargo.toml"),
            [
                ("~/shots/a.png".into(), file("~/shots/a.png", None, None)),
                ("/tmp/b.JPG".into(), file("/tmp/b.JPG", None, None)),
                ("Cargo.toml".into(), file("Cargo.toml", None, None)),
            ]
        );
        assert!(is_image(Path::new("/tmp/b.JPG")));
        assert!(is_image(Path::new("x.svg")));
        assert!(!is_image(Path::new("x.rs")));
    }

    #[test]
    fn prose_versions_flags_and_urls_are_not_paths() {
        for text in [
            "version 1.2.3 is out",
            "and/or w/o",
            "--release -j4",
            "see https://kennel.dev/a.png",
            "~bob/x.rs",
            "ok... done.",
        ] {
            assert_eq!(spots(text), [], "{text}");
        }
    }

    #[test]
    fn pasted_image_markers() {
        assert_eq!(
            spots("> look at [Image #2] and [Image #10]"),
            [
                ("[Image #2]".into(), Spot::Pasted(2)),
                ("[Image #10]".into(), Spot::Pasted(10)),
            ]
        );
        assert_eq!(spots("[Image #x] [Image #3"), []);
    }

    #[test]
    fn diff_prefixes_and_home_resolve() {
        let (cwd, home) = (Path::new("/w/app"), Path::new("/home/me"));
        assert_eq!(
            candidates("a/src/x.rs", cwd, home),
            [
                PathBuf::from("/w/app/a/src/x.rs"),
                PathBuf::from("/w/app/src/x.rs")
            ]
        );
        assert_eq!(
            candidates("~/x.png", cwd, home),
            [PathBuf::from("/home/me/x.png")]
        );
        assert_eq!(
            candidates("/etc/hosts", cwd, home),
            [PathBuf::from("/etc/hosts")]
        );

        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("src")).unwrap();
        std::fs::write(dir.path().join("src/x.rs"), "").unwrap();
        assert_eq!(
            resolve("b/src/x.rs", dir.path(), home),
            Some(dir.path().join("src/x.rs"))
        );
        assert_eq!(resolve("src", dir.path(), home), None);
        assert_eq!(resolve("src/nope.rs", dir.path(), home), None);
    }

    #[test]
    fn file_urls_name_the_path_they_point_at() {
        let path = |url| path_of_url(url, false);
        assert_eq!(
            path("file:///tmp/x.command").as_deref(),
            Some("/tmp/x.command")
        );
        assert_eq!(path("FILE:///tmp/x.rs").as_deref(), Some("/tmp/x.rs"));
        // ls --hyperlink names the computer.
        assert_eq!(
            path("file://mac.local/Users/me/a.png").as_deref(),
            Some("/Users/me/a.png")
        );
        assert_eq!(
            path("file://localhost/etc/hosts").as_deref(),
            Some("/etc/hosts")
        );
        assert_eq!(
            path("file:///tmp/My%20Shots/%E6%97%A5.png").as_deref(),
            Some("/tmp/My Shots/日.png")
        );
        assert_eq!(
            path("file:///tmp/a%23b.rs#top").as_deref(),
            Some("/tmp/a#b.rs")
        );
        assert_eq!(path("file:///tmp/%zz%2").as_deref(), Some("/tmp/%zz%2"));
        for not in [
            "https://kennel.dev",
            "file://",
            "file://host",
            "file:///",
            "file:///%FF",
            "mailto:x",
            "日本語のリンク",
        ] {
            assert_eq!(path(not), None, "{not}");
            assert_eq!(path_of_url(not, true), None, "{not}");
        }
        // A drive letter only means something on Windows.
        assert_eq!(path("file:///C:/x.rs").as_deref(), Some("/C:/x.rs"));
    }

    #[test]
    fn on_windows_file_urls_name_drives_and_shares() {
        let path = |url| path_of_url(url, true);
        assert_eq!(
            path("file:///C:/Users/me/x.rs").as_deref(),
            Some("C:/Users/me/x.rs")
        );
        assert_eq!(
            path("file://localhost/d:/My%20Shots/a.png").as_deref(),
            Some("d:/My Shots/a.png")
        );
        assert_eq!(path("file:///C|/x.rs").as_deref(), Some("C:/x.rs"));
        assert_eq!(
            path("file://server/share/dir/x.rs").as_deref(),
            Some(r"\\server\share\dir\x.rs")
        );
        assert_eq!(
            path("FILE://Server/Share%20Two/x.rs#top").as_deref(),
            Some(r"\\Server\Share Two\x.rs")
        );
        // Not a drive: a folder named "C:x", or no folder after the drive.
        assert_eq!(path("file:///C:x").as_deref(), Some("/C:x"));
        assert_eq!(path("file:///C:").as_deref(), Some("/C:"));
        assert_eq!(path("file:///1:/x").as_deref(), Some("/1:/x"));
    }

    #[test]
    fn only_on_windows_do_two_slashes_name_another_computer() {
        let share = path_of_url("file://attacker/s/x.png", true).unwrap();
        for path in [
            share.as_str(),
            r"\\server\share\x.rs",
            "//server/share/x.png",
            r"\/server/x",
            r"\\?\UNC\server\share\x",
            r"\\.\pipe\x",
        ] {
            assert!(on_another_computer(path, true), "{path}");
            assert!(!on_another_computer(path, false), "{path}");
        }
        for path in [
            "C:/x.rs", r"C:\x.rs", "/x.rs", r"\x.rs", "src/x.rs", "", "/",
        ] {
            assert!(!on_another_computer(path, true), "{path}");
        }
    }
}
