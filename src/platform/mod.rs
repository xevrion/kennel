//! Everything in the core library that depends on the operating system,
//! behind one interface.
//!
//! The rest of the library calls what's re-exported here and never asks which
//! system it runs on. Each system has one file that provides every item below
//! with the same signature, so a port is a matter of writing that file, and
//! the compiler lists exactly what's still missing. No `cfg` on the target
//! system belongs anywhere else.
//!
//! What stays the same everywhere (searching a PATH, the XDG rules, which
//! shell a variable names) is written here as plain functions that take their
//! inputs as arguments, so the tests for every system run on any of them.
//! The same goes for the rules only one system follows (PATHEXT, the names
//! Windows refuses for a file, comparing paths without case): they live here
//! too, and that system's file calls them.
//!
//! | | Linux | macOS | Windows |
//! |---|---|---|---|
//! | state folder | `$XDG_STATE_HOME/kennel`, `~/.local/state/kennel` | `~/Library/Application Support/kennel` | `%LOCALAPPDATA%\kennel` |
//! | shell tab | `$SHELL`, else `/bin/sh` | `$SHELL`, else `/bin/zsh`, as a login shell | PowerShell 7, else Windows PowerShell, else `%ComSpec%` |
//! | a shell tab that runs an editor first | `/bin/sh` runs it, then the shell | the same | none: the line is typed in |
//! | a program | on PATH with an exec bit | the same | on PATH with an extension from PATHEXT |
//! | comparing paths | as they are | without case | without case, either slash, no `\\?\` |
//! | undo's copies: permissions, links, syncing | mode bits, symlinks, one syncfs for many files | mode bits, symlinks, fsync each | the read-only flag, file or folder links (developer mode), FlushFileBuffers |
//! | opening a file that may be a pipe | non-blocking | the same | nothing to do: pipes aren't files |
//! | undo's copies left out of backups | no | Time Machine's exclusion mark | no |

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

// What Linux and macOS share, used only by those two.
#[cfg(any(target_os = "linux", target_os = "macos"))]
mod unix;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
use linux as imp;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
use macos as imp;

#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows as imp;

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
compile_error!(
    "kennel's core library builds for Linux, macOS and Windows. A port to another system \
     means adding a file next to linux.rs that provides the same items."
);

// Where the user's files are, and where kennel keeps its own: tabs.json, the
// lock, desktop.json and the rest. KENNEL_STATE_DIR outranks state_dir on
// every system; state.rs checks it first.
pub use imp::{home_dir, state_dir};

// The shell a new shell tab runs, with the arguments it starts with.
pub use imp::default_shell;

// The program and arguments for a shell tab that first runs `words`, a
// terminal editor say, and then goes on as `shell`, with the words handed
// over as arguments so no shell reads them as a line (see sh_then_shell).
// None on Windows, which has no sh to do that, and when the program is not
// on PATH, since only the shell's rc files may add it there or make it an
// alias; the caller then types the line, quoted for the shell (desktop's
// terminal::Quoting), and the interactive shell finds it.
pub use imp::run_then_shell;

// Whether a program is there to run. `names_a_path` tells a path ("./x",
// "/usr/bin/x", and on Windows "C:\x" or "x\y") from a bare name; a path is
// checked with `is_program` as it is, and only a bare name is looked up on
// PATH by `find_program`, the way the system would when it starts it.
// `find_program` never searches for a path and returns None for one.
// `find_program_on` searches another PATH the same way, a tab's own say.
pub use imp::{find_program, find_program_on, is_program, names_a_path};

// Whether Git runs a hook file it finds (on Linux and macOS one with an
// exec bit; on Windows any file), and the extension Git tries next when
// the hook's own name isn't there ("" for none, ".exe" on Windows).
pub use imp::{HOOK_EXTENSION, runs_as_hook};

// Whether text a program reported (resume.rs) is an absolute path as this
// system reads one, and whether kennel keeps and starts programs that said
// how to resume (not as root, and not where there is no sh to start them).
pub use imp::{absolute_text, can_resume};

// Variables from the terminal kennel was started in that must not reach a
// tab, on top of the ones every system shares (see launch.rs).
pub use imp::{INHERITED_EXTRA, INHERITED_PREFIXES_EXTRA};

// Paths as the system resolves and compares them. `canonical` follows links
// and `..` the way the system does, or gives the path back unchanged when it
// can't (it is gone, say); on Windows it leaves out the `\\?\` that std puts
// in front, which no program prints. `same_path` says whether two paths
// name the same folder by that canonical form: case counts on Linux only,
// and Windows takes either slash. For a tab's folder against the one a
// transcript recorded.
pub use imp::{canonical, same_path};

// The same question as `same_path` for two paths already canonical (a tab's
// folder, a transcript's), by their text alone: no file system call, so it
// is cheap enough for counting matches while the UI draws.
pub use imp::same_folder_text;

// The characters that separate a path's parts in what people type and see:
// the first is the one kennel writes, and any of them is read as one.
pub use imp::SEPARATORS;

// Whether a backslash in a command line keeps the next character as it is,
// as in a unix shell. On Windows it is part of a path (`C:\tools\x.exe`), as
// cmd and PowerShell read it.
pub use imp::BACKSLASH_ESCAPES;

// A file or folder name made from `text`, a branch name say, that the system
// accepts: unchanged on Linux and macOS, while Windows refuses some
// characters and a few device names.
pub use imp::file_name;

// Keeps a console program kennel runs in the background (git, say) from
// opening a console window of its own, which a Windows program without one
// gets. Nothing to do elsewhere.
pub use imp::hide_console;

// Files only their owner may read, such as the screens kept of closed tabs:
// `private` sets up a folder and a file to be made that way. On Windows a
// user's own folders are private already. `make_private` closes a file or
// folder that is already there to everyone but its owner, for one an older
// kennel made readable; it leaves a link alone, and on Windows does nothing.
pub use imp::{make_private, private};

// Opens a file so the open never waits: a named pipe on Linux and macOS
// would block until something writes to it, so it is opened non-blocking.
// Windows' pipes live outside the file system, so there it does nothing.
pub use imp::never_wait;

// A file's permissions as the snapshots keep them (snapshots.rs): its mode
// bits on Linux and macOS, and on Windows 0o444 for a read-only file and
// 0o644 for any other. `set_file_mode` puts them back. `let_write` clears
// what would stop kennel replacing or removing a file: Windows' read-only
// flag; elsewhere the folder's permissions decide, so nothing.
pub use imp::{file_mode, let_write, set_file_mode};

// A symbolic link at `link` that names `target` as it is written. Windows
// asks whether it names a folder, and needs developer mode or an
// administrator to make one.
pub use imp::make_link;

// A number that changes whenever anything about a file at `path` does, even
// when its size and modified time were put back as they were: the inode
// change time on Linux and macOS (from `meta`), NTFS's change time on
// Windows, which std doesn't read, so it opens the file for it. Nanoseconds
// since 1970 on every system, as undo compares it with when a turn began.
// 0 when there is none, and the snapshots then read the file instead of
// trusting it.
pub use imp::change_stamp;

// What a file takes on the disk, which for a small one is a whole block, not
// its length: the blocks Linux and macOS report, and on Windows its length
// rounded up to NTFS's usual 4 KB cluster.
pub use imp::disk_size;

// The room left on the disk `path` is on, for this user: statvfs on Linux
// and macOS, GetDiskFreeSpaceExW on Windows. None when it can't be read.
pub use imp::free_space;

// Makes files kennel just wrote, and their renames into place, survive a
// power cut: one sync of the whole disk on Linux when there are many, else
// each file and the folders holding them. Windows can't sync a folder.
pub use imp::sync_written;

// Marks the folder of undo's copies so backups leave it out: Time Machine's
// own mark on macOS. Linux and Windows have no mark every backup tool reads,
// so there it does nothing.
pub use imp::leave_out_of_backups;

// For tests: whether a file was made private, a link to a folder, a named
// pipe where the system has them, a made-up path the system reads as whole
// (`/`, `C:\`), and the system's own error number for a full disk.
#[cfg(test)]
pub(crate) use imp::{DISK_FULL, ROOT, is_private, is_private_folder, make_fifo, symlink_dir};

// The XDG base directory rule for the state folder: an absolute
// XDG_STATE_HOME, else `.local/state` in the home folder. The spec calls a
// relative XDG_STATE_HOME invalid, to be ignored.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(crate) fn xdg_state_dir(xdg: Option<OsString>, home: Option<OsString>) -> PathBuf {
    if let Some(xdg) = xdg.map(PathBuf::from).filter(|d| d.is_absolute()) {
        return xdg.join("kennel");
    }
    let home = home.map(PathBuf::from).unwrap_or_default();
    home.join(".local/state/kennel")
}

// macOS keeps an app's own files in Application Support. Someone who set
// XDG_STATE_HOME on a Mac asked for it by name, so it still wins there.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) fn mac_state_dir(xdg: Option<OsString>, home: Option<OsString>) -> PathBuf {
    if let Some(xdg) = xdg.map(PathBuf::from).filter(|d| d.is_absolute()) {
        return xdg.join("kennel");
    }
    let home = home.map(PathBuf::from).unwrap_or_default();
    home.join("Library/Application Support/kennel")
}

// %LOCALAPPDATA%, which roaming profiles leave on the machine: tabs.json
// names folders on this machine, so it must not follow the user to another.
// Without the variable, the folder it names on every Windows since Vista.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn windows_state_dir(local: Option<OsString>, home: &Path) -> PathBuf {
    match local.map(PathBuf::from).filter(|d| d.is_absolute()) {
        Some(local) => local.join("kennel"),
        None => home.join("AppData").join("Local").join("kennel"),
    }
}

// sh runs the words as its "$@", then replaces itself with the shell, named
// as its $0. Only the script is ever read as shell code, and kennel wrote
// all of it: the shell's own arguments go into it, so they must be plain
// flags like `-l`, and anything else gets None. So does a program `found`
// says sh can't start, which the interactive shell may still find.
#[cfg_attr(windows, allow(dead_code))]
pub(crate) fn sh_then_shell(
    shell: &str,
    shell_args: &[String],
    words: &[String],
    found: impl Fn(&str) -> bool,
) -> Option<(String, Vec<String>)> {
    let flag =
        |a: &String| a.starts_with('-') && a.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
    if !words.first().is_some_and(|w| found(w)) || !shell_args.iter().all(flag) {
        return None;
    }
    let mut script = String::from(r#""$@"; exec "$0""#);
    for arg in shell_args {
        script.push(' ');
        script.push_str(arg);
    }
    let mut args = vec!["-c".to_string(), script, shell.to_string()];
    args.extend(words.iter().cloned());
    Some(("/bin/sh".into(), args))
}

// The shell a Windows shell tab runs: PowerShell 7 when it is installed,
// else the Windows PowerShell every Windows has, else what %ComSpec% names
// (cmd.exe). Found programs come back as full paths, so nothing has to look
// them up again.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn windows_shell(
    find: impl Fn(&str) -> Option<PathBuf>,
    comspec: Option<String>,
) -> String {
    ["pwsh", "powershell"]
        .into_iter()
        .find_map(find)
        .map(|path| path.to_string_lossy().into_owned())
        .unwrap_or_else(|| shell_or(comspec, "cmd.exe"))
}

// The extensions of the programs kennel can start: CreateProcess runs .exe
// and .com itself and .bat and .cmd through cmd. Also what PATHEXT holds
// when it is not set.
const PATHEXT: &str = ".COM;.EXE;.BAT;.CMD";

// PATHEXT's extensions in its order, lower case, each with its dot, keeping
// only those kennel can start. The default PATHEXT also lists .vbs, .js and
// others, which need a program of their own to run, so a stray `codex.js`
// earlier on PATH must not win over `codex.cmd`.
fn extensions(pathext: Option<&OsStr>) -> Vec<String> {
    let pathext = pathext
        .and_then(OsStr::to_str)
        .filter(|p| !p.trim().is_empty())
        .unwrap_or(PATHEXT);
    let startable = PATHEXT.to_ascii_lowercase();
    let startable: Vec<&str> = startable.split(';').collect();
    pathext
        .split(';')
        .map(|ext| ext.trim().to_ascii_lowercase())
        .filter(|ext| startable.contains(&ext.as_str()))
        .collect()
}

// Whether a file name ends in one of PATHEXT's extensions, whatever its case.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn has_pathext(name: &str, pathext: Option<&OsStr>) -> bool {
    let name = name.to_ascii_lowercase();
    extensions(pathext)
        .iter()
        .any(|ext| name.len() > ext.len() && name.ends_with(ext.as_str()))
}

// The file names Windows tries for a bare program name, in order: the name
// as it is when it already ends in one of PATHEXT's extensions, else the
// name with each of them. Never the name alone: npm puts an extension-less
// sh script called `claude` next to `claude.cmd`, and CreateProcess can't
// start it, so finding it first would make claude look broken.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn pathext_names(name: &str, pathext: Option<&OsStr>) -> Vec<String> {
    if has_pathext(name, pathext) {
        return vec![name.to_string()];
    }
    extensions(pathext)
        .iter()
        .map(|ext| format!("{name}{ext}"))
        .collect()
}

// Whether `arg` could reach `program` changed, or run something else, when
// Windows starts it. A .cmd or .bat program, npm's codex.cmd and
// claude.cmd say, runs through cmd, which reads its command line by its own
// rules, not the ones the quoting around each argument follows. portable-pty
// quotes an argument only when it has a space, a tab or a `"`, so a bare
// `a&b` or `x>out` reaches cmd as it is, and any `"` ends the quoting of one
// that has them: then `&`, `|`, `<` and `>` start another command or send
// the output to a file, `^` escapes, and `(` and `)` group. `%` expands a
// variable even inside quotes, and a line break ends the command. So any of
// them is refused, quoted or not. Every other program gets its arguments as
// they are.
pub fn cmd_mangles(program: &Path, arg: &str) -> bool {
    let batch = program
        .extension()
        .and_then(OsStr::to_str)
        .is_some_and(|ext| ext.eq_ignore_ascii_case("cmd") || ext.eq_ignore_ascii_case("bat"));
    batch && arg.contains(['"', '%', '&', '|', '<', '>', '^', '(', ')', '\n', '\r'])
}

// An absolute path on a unix: it starts at the root.
#[cfg_attr(windows, allow(dead_code))]
pub(crate) fn posix_absolute(text: &str) -> bool {
    text.starts_with('/')
}

// An absolute path on Windows: a drive and a slash (`C:\code`, `C:/code`) or
// a network share (`\\server\share\code`). `\code`, `/code` and `C:code`
// are read from the current drive or folder, so they are not, and neither is
// the `/C:/code` of a file: URL.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn windows_absolute(text: &str) -> bool {
    let bytes = text.as_bytes();
    if let [drive, b':', slash, ..] = bytes {
        return drive.is_ascii_alphabetic() && matches!(slash, b'\\' | b'/');
    }
    let Some(share) = text.strip_prefix("\\\\") else {
        return false;
    };
    let mut parts = share.split(['\\', '/']).filter(|part| !part.is_empty());
    parts.next().is_some() && parts.next().is_some()
}

// Whether Windows reads a program name as a path: a slash of either kind, or
// a drive (`C:x`).
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn windows_names_a_path(program: &str) -> bool {
    program.contains(['/', '\\', ':'])
}

// Windows' `find_program`, with what it reads from the system passed in so
// the tests run anywhere: never a path, and a bare name only with one of
// PATHEXT's extensions, in each PATH folder in turn.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn windows_find(
    name: &str,
    path: Option<&OsStr>,
    pathext: Option<&OsStr>,
    is_file: impl Fn(&Path) -> bool,
) -> Option<PathBuf> {
    if windows_names_a_path(name) {
        return None;
    }
    let names = pathext_names(name, pathext);
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    search_path(&names, path, is_file)
}

// Two paths as the same text, for systems whose file names ignore case
// (macOS by default, Windows always). `backslash` reads `\` and `/` as one
// separator, as Windows does, and drops the `\\?\` that dunce keeps on a
// path it can't safely shorten (one past MAX_PATH, say), which a transcript
// never writes. A separator at the end means nothing, unless it is all the
// root has (`/`, `C:\`).
#[cfg_attr(target_os = "linux", allow(dead_code))]
pub(crate) fn same_text(a: &Path, b: &Path, backslash: bool) -> bool {
    let key = |path: &Path| {
        let mut text = path.to_string_lossy().into_owned();
        if backslash {
            text = text.replace('\\', "/");
            if let Some(share) = text.strip_prefix("//?/UNC/") {
                text = format!("//{share}");
            } else if let Some(local) = text.strip_prefix("//?/") {
                text = local.to_string();
            }
        }
        let mut end = text.trim_end_matches('/').len();
        let kept = &text[..end];
        let root = kept.is_empty() || (backslash && kept.ends_with(':') && !kept.contains('/'));
        if root && end < text.len() {
            end += 1;
        }
        text[..end].to_lowercase()
    };
    key(a) == key(b)
}

// An NTFS time, in 100 nanoseconds since 1601, as nanoseconds since 1970,
// the unit of a change stamp everywhere.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn ntfs_stamp(ticks: i64) -> i64 {
    const TICKS_TO_1970: i64 = 116_444_736_000_000_000;
    ticks.saturating_sub(TICKS_TO_1970).saturating_mul(100)
}

// Names Windows keeps for devices: a file called `con` or `nul.txt` can't
// be made. The digits include the superscript ¹ ² ³, which Windows reads as
// 1 2 3 there.
const DEVICES: [&str; 32] = [
    "con", "prn", "aux", "nul", "conin$", "conout$", "com0", "com1", "com2", "com3", "com4",
    "com5", "com6", "com7", "com8", "com9", "com¹", "com²", "com³", "lpt0", "lpt1", "lpt2", "lpt3",
    "lpt4", "lpt5", "lpt6", "lpt7", "lpt8", "lpt9", "lpt¹", "lpt²", "lpt³",
];

// A name Windows accepts for a file: its forbidden characters become `-`, a
// device name gets a `-` after it, and a dot or space at the end (which
// Windows drops without a word) goes.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn windows_file_name(text: &str) -> String {
    let name: String = text
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '-',
            c if c.is_control() => '-',
            c => c,
        })
        .collect();
    let name = name.trim_end_matches(['.', ' ']);
    let stem = name.split('.').next().unwrap_or_default();
    if DEVICES.contains(&stem.to_lowercase().as_str()) {
        return format!("{stem}-{}", &name[stem.len()..]);
    }
    if name.is_empty() {
        return "-".into();
    }
    name.to_string()
}

// The shell a variable like $SHELL names, or `fallback` when it is unset or
// empty.
pub(crate) fn shell_or(var: Option<String>, fallback: &str) -> String {
    var.filter(|s| !s.is_empty())
        .unwrap_or_else(|| fallback.into())
}

// The first of `names` in a PATH-style list of folders that `runnable`
// accepts, trying every name in one folder before the next folder, as a shell
// does. Several names are for systems that add extensions to a bare one.
pub(crate) fn search_path(
    names: &[&str],
    path: Option<&OsStr>,
    runnable: impl Fn(&Path) -> bool,
) -> Option<PathBuf> {
    std::env::split_paths(path?)
        .flat_map(|dir| names.iter().map(move |name| dir.join(name)))
        .find(|candidate| runnable(candidate))
}

// Whether what git printed says it is the stand-in macOS ships at
// /usr/bin/git without Apple's command line tools: it opens the system's
// install dialog and fails with this. Plain words, so Linux tests it too.
pub fn git_missing(stderr: &str) -> bool {
    stderr.contains("invalid active developer path") || stderr.contains("xcode-select")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ntfs_times_read_as_nanoseconds_since_1970() {
        assert_eq!(ntfs_stamp(116_444_736_000_000_000), 0);
        // 2026-11-28 00:00:00 UTC.
        let secs = 1_795_824_000;
        let ticks = 116_444_736_000_000_000 + secs * 10_000_000 + 5;
        assert_eq!(ntfs_stamp(ticks), secs * 1_000_000_000 + 500);
        // So undo reads a file NTFS stamped just now as newer than a turn
        // that began a second ago (turns::there_before's milliseconds).
        let began_ms = (secs - 1) * 1000;
        assert!(ntfs_stamp(ticks) > began_ms * 1_000_000);
    }

    #[test]
    fn the_mac_git_stand_in_is_told_from_git() {
        assert!(git_missing(
            "xcrun: error: invalid active developer path (/Library/Developer/CommandLineTools), \
             missing xcrun at: /Library/Developer/CommandLineTools/usr/bin/xcrun"
        ));
        assert!(git_missing(
            "xcode-select: note: No developer tools were found, requesting install."
        ));
        assert!(!git_missing("fatal: not a git repository"));
    }

    fn os(s: &str) -> Option<OsString> {
        Some(s.into())
    }

    #[test]
    fn a_task_cmd_would_cut_up_is_caught_only_for_cmd_and_bat_programs() {
        let shim = Path::new(r"C:\npm\codex.CMD");
        assert!(cmd_mangles(
            shim,
            r#"make the logo 2" wide > 1em on mobile"#
        ));
        assert!(cmd_mangles(shim, r#"say "hi & bye""#));
        assert!(cmd_mangles(Path::new("tool.bat"), "100% done"));
        assert!(cmd_mangles(shim, "first line\nsecond line"));
        // One word gets no quotes at all, so cmd sees these bare.
        for task in ["build&&calc", "a|b", "x>out.txt", "<in", "a^b", "(x)"] {
            assert!(cmd_mangles(shim, task), "{task}");
        }
        // Quoted or not, cmd still reads them.
        assert!(cmd_mangles(shim, "fix login & signup"));
        assert!(cmd_mangles(shim, "rename foo() to bar"));
        assert!(!cmd_mangles(shim, "fix the login page, then test it"));
        assert!(!cmd_mangles(
            Path::new(r"C:\bin\claude.exe"),
            r#"2" & 100%"#
        ));
        assert!(!cmd_mangles(Path::new("/usr/bin/codex"), r#"2" & 100%"#));
    }

    // A folder that is absolute on the system the tests run on: `/x` has no
    // drive, so Windows reads it as relative.
    fn absolute() -> PathBuf {
        std::env::temp_dir().join("x")
    }

    #[test]
    fn the_xdg_state_folder_wins_only_when_absolute() {
        let abs = absolute();
        assert_eq!(
            xdg_state_dir(Some(abs.clone().into()), os("/h")),
            abs.join("kennel")
        );
        assert_eq!(
            xdg_state_dir(os("rel"), os("/h")),
            PathBuf::from("/h/.local/state/kennel")
        );
        assert_eq!(
            xdg_state_dir(None, os("/h")),
            PathBuf::from("/h/.local/state/kennel")
        );
    }

    #[test]
    fn shell_falls_back_when_unset_or_empty() {
        assert_eq!(shell_or(None, "/bin/sh"), "/bin/sh");
        assert_eq!(shell_or(Some(String::new()), "/bin/sh"), "/bin/sh");
        assert_eq!(
            shell_or(Some("/usr/bin/zsh".into()), "/bin/sh"),
            "/usr/bin/zsh"
        );
    }

    #[test]
    fn path_search_takes_the_first_folder_that_has_it() {
        let listing = ["/a/tool.cmd", "/b/tool", "/b/tool.exe", "/c/other"];
        let runnable = |p: &Path| listing.iter().any(|l| Path::new(l) == p);
        let path = std::env::join_paths(["/a", "/b", "/c"]).unwrap();
        let path = Some(path.as_os_str());
        assert_eq!(
            search_path(&["tool"], path, runnable),
            Some(PathBuf::from("/b/tool"))
        );
        // Every name in a folder before the next folder.
        assert_eq!(
            search_path(&["tool.exe", "tool.cmd"], path, runnable),
            Some(PathBuf::from("/a/tool.cmd"))
        );
        assert_eq!(search_path(&["nope"], path, runnable), None);
        assert_eq!(search_path(&["tool"], None, runnable), None);
    }

    #[test]
    fn mac_state_lives_in_application_support() {
        assert_eq!(
            mac_state_dir(None, os("/Users/me")),
            PathBuf::from("/Users/me/Library/Application Support/kennel")
        );
        assert_eq!(
            mac_state_dir(os("rel"), os("/Users/me")),
            PathBuf::from("/Users/me/Library/Application Support/kennel")
        );
        let abs = absolute();
        assert_eq!(
            mac_state_dir(Some(abs.clone().into()), os("/Users/me")),
            abs.join("kennel")
        );
    }

    #[test]
    fn windows_state_lives_in_local_app_data() {
        // Built with this system's separator, so the test runs anywhere.
        let home = Path::new("/home/me");
        let local = absolute();
        assert_eq!(
            windows_state_dir(Some(local.clone().into()), home),
            local.join("kennel")
        );
        assert_eq!(
            windows_state_dir(os("relative"), home),
            home.join("AppData").join("Local").join("kennel")
        );
        assert_eq!(
            windows_state_dir(None, home),
            home.join("AppData").join("Local").join("kennel")
        );
        assert_eq!(
            windows_state_dir(os(""), home),
            home.join("AppData").join("Local").join("kennel")
        );
    }

    #[test]
    fn windows_shell_prefers_powershell_7() {
        let installed = |names: &'static [&'static str]| {
            move |name: &str| {
                names
                    .contains(&name)
                    .then(|| PathBuf::from(format!("/{name}.exe")))
            }
        };
        let comspec = || Some(r"C:\Windows\system32\cmd.exe".to_string());
        assert_eq!(
            windows_shell(installed(&["pwsh", "powershell"]), comspec()),
            "/pwsh.exe"
        );
        assert_eq!(
            windows_shell(installed(&["powershell"]), comspec()),
            "/powershell.exe"
        );
        assert_eq!(
            windows_shell(installed(&[]), comspec()),
            r"C:\Windows\system32\cmd.exe"
        );
        assert_eq!(windows_shell(installed(&[]), None), "cmd.exe");
    }

    #[test]
    fn pathext_never_tries_the_bare_name() {
        assert_eq!(
            pathext_names("claude", None),
            ["claude.com", "claude.exe", "claude.bat", "claude.cmd"]
        );
        // Only what kennel can start, in PATHEXT's order and whatever its
        // case; .ps1, .js and junk are left out.
        let pathext = OsString::from(".CMD;.Exe;;.PS1;.JS;bad");
        let pathext = Some(pathext.as_os_str());
        assert_eq!(pathext_names("codex", pathext), ["codex.cmd", "codex.exe"]);
        // A name that has its extension already is tried as it is.
        assert_eq!(pathext_names("claude.CMD", pathext), ["claude.CMD"]);
        // Any other dot is part of the name.
        assert_eq!(
            pathext_names("python3.12", pathext),
            ["python3.12.cmd", "python3.12.exe"]
        );
        assert!(has_pathext("Tool.Exe", None));
        assert!(!has_pathext(".exe", None));
        assert!(!has_pathext("claude", None));
        assert!(!has_pathext("codex.js", pathext));
    }

    #[test]
    fn the_npm_shim_is_skipped_for_its_cmd() {
        // npm's install folder, then the native installer's: the shim and its
        // .cmd come first on PATH, and the .cmd is what runs. A stray .js
        // comes before both.
        let listing = [
            "/stray/codex.js",
            "/npm/claude",
            "/npm/claude.cmd",
            "/npm/codex",
            "/npm/codex.cmd",
            "/bin/claude.exe",
            "/bin/git.exe",
        ];
        let runnable = |p: &Path| listing.iter().any(|l| Path::new(l) == p);
        let path = std::env::join_paths(["/stray", "/npm", "/bin"]).unwrap();
        let path = Some(path.as_os_str());
        // What Windows has by default, .JS included.
        let pathext = OsString::from(".COM;.EXE;.BAT;.CMD;.VBS;.VBE;.JS;.JSE;.WSF;.WSH;.MSC");
        let pathext = Some(pathext.as_os_str());
        let find = |name: &str| windows_find(name, path, pathext, runnable);
        assert_eq!(find("claude"), Some(PathBuf::from("/npm/claude.cmd")));
        assert_eq!(find("codex"), Some(PathBuf::from("/npm/codex.cmd")));
        assert_eq!(find("git"), Some(PathBuf::from("/bin/git.exe")));
        assert_eq!(find("claude.exe"), Some(PathBuf::from("/bin/claude.exe")));
        assert_eq!(find("nope"), None);
        // A path is never looked up, even one whose file is listed.
        assert_eq!(find(r"C:\x"), None);
        assert_eq!(find("/npm/claude.cmd"), None);
        assert_eq!(find("C:claude"), None);
    }

    #[test]
    fn windows_paths_name_a_path_by_either_slash_or_a_drive() {
        assert!(windows_names_a_path(r"C:\tools\aider.exe"));
        assert!(windows_names_a_path("C:aider.exe"));
        assert!(windows_names_a_path(r"tools\aider"));
        assert!(windows_names_a_path("./aider"));
        assert!(!windows_names_a_path("aider"));
        assert!(!windows_names_a_path("aider.exe"));
    }

    #[test]
    fn paths_compare_without_case_and_either_slash() {
        let p = Path::new;
        assert!(same_text(
            p(r"C:\Users\Me\Coding\api"),
            p("c:/users/me/coding/api/"),
            true
        ));
        assert!(!same_text(
            p(r"C:\Users\Me\Coding\api"),
            p(r"C:\Users\Me\Coding\app"),
            true
        ));
        // The prefix dunce keeps on a long path, against the transcript's.
        assert!(same_text(
            p(r"\\?\C:\Users\me\api"),
            p(r"C:\Users\me\api"),
            true
        ));
        assert!(same_text(
            p(r"\\?\UNC\server\share\api"),
            p(r"\\server\share\api"),
            true
        ));
        // A root keeps its slash: `C:\` is not `C:`, the drive's own folder.
        assert!(same_text(p(r"C:\"), p("c:/"), true));
        assert!(!same_text(p(r"C:\"), p("C:"), true));
        // macOS: case goes, but a backslash is a character in a name there.
        assert!(same_text(p("/Users/Me/API"), p("/users/me/api"), false));
        assert!(!same_text(p(r"/Users/a\b"), p("/Users/a/b"), false));
        assert!(same_text(p("/"), p("/"), false));
        assert!(!same_text(p("/"), p(""), false));
    }

    #[test]
    fn windows_file_names_lose_what_windows_refuses() {
        assert_eq!(windows_file_name("fix-login"), "fix-login");
        assert_eq!(windows_file_name("fix/login"), "fix-login");
        assert_eq!(windows_file_name(r#"a<b>c"d|e"#), "a-b-c-d-e");
        assert_eq!(windows_file_name("con"), "con-");
        assert_eq!(windows_file_name("NUL.txt"), "NUL-.txt");
        assert_eq!(windows_file_name("lpt1"), "lpt1-");
        assert_eq!(windows_file_name("CONIN$"), "CONIN$-");
        assert_eq!(windows_file_name("COM¹.log"), "COM¹-.log");
        assert_eq!(windows_file_name("console"), "console");
        assert_eq!(windows_file_name("v1. "), "v1");
        assert_eq!(windows_file_name(". "), "-");
    }

    fn strings(words: &[&str]) -> Vec<String> {
        words.iter().map(|w| w.to_string()).collect()
    }

    #[test]
    fn sh_gets_the_words_as_arguments_and_only_kennel_writes_its_script() {
        let words = strings(&["nvim", "+42", "/r/a'; rm x"]);
        let found = |_: &str| true;
        let (program, args) =
            sh_then_shell("/usr/bin/fish", &strings(&["-l"]), &words, found).unwrap();
        assert_eq!(program, "/bin/sh");
        assert_eq!(
            args,
            strings(&[
                "-c",
                r#""$@"; exec "$0" -l"#,
                "/usr/bin/fish",
                "nvim",
                "+42",
                "/r/a'; rm x"
            ])
        );
        assert_eq!(
            sh_then_shell("/bin/zsh", &strings(&["-l; rm x"]), &words, found),
            None
        );
        assert_eq!(
            sh_then_shell("/bin/zsh", &strings(&["l"]), &words, found),
            None
        );
        assert_eq!(sh_then_shell("/bin/zsh", &[], &[], found), None);
    }

    // An editor only .bashrc puts on PATH, or an alias, is for the
    // interactive shell to find: sh would say "not found" and leave a tab
    // with no editor in it.
    #[test]
    fn a_program_sh_cant_find_is_left_to_the_shell() {
        let words = strings(&["kennel-no-such-editor", "/r/a.rs"]);
        assert_eq!(run_then_shell("/bin/zsh", &strings(&["-l"]), &words), None);
        let found = |w: &str| w == "nvim";
        assert_eq!(
            sh_then_shell("/bin/zsh", &strings(&["-l"]), &words, found),
            None
        );
        let words = strings(&["nvim", "/r/a.rs"]);
        assert!(sh_then_shell("/bin/zsh", &strings(&["-l"]), &words, found).is_some());
    }

    // Names made to end the quoting of sh, fish and PowerShell early reach
    // the program as they are, and the shell starts after it. Windows has
    // no sh, so there is nothing to run.
    #[test]
    fn a_shell_tab_runs_the_words_as_they_are_and_then_the_shell() {
        let words = strings(&[
            "printf",
            "%s|",
            r"/r/a\';touch pwned;#.rs",
            "/r/x’;calc;’.rs",
            "/r/$(touch pwned) `id` \"q\"",
        ]);
        let shell_args = strings(&["-done"]);
        let Some((program, args)) = run_then_shell("/bin/echo", &shell_args, &words) else {
            return;
        };
        let out = std::process::Command::new(program)
            .args(&args)
            .current_dir(std::env::temp_dir())
            .output()
            .unwrap();
        assert_eq!(
            String::from_utf8_lossy(&out.stdout),
            concat!(
                r"/r/a\';touch pwned;#.rs|",
                "/r/x’;calc;’.rs|",
                "/r/$(touch pwned) `id` \"q\"|",
                "-done\n"
            )
        );
    }
}
