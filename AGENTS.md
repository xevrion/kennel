# AGENTS.md

Notes for coding agents (and people) working on kennel. Read this, then
[CONTRIBUTING.md](CONTRIBUTING.md) and "What kennel is not" in
[TODO.md](TODO.md), before changing anything.

## What kennel is

A native desktop app for Linux, macOS and Windows that keeps every coding
agent you run in one window: a sidebar of named tabs, each running the real
`claude`, `codex`, a shell or another agent CLI in a terminal, resumed by its
exact session id after a restart. kennel stores a few fields per tab and
passes bytes through; it never renders its own chat UI.

What sets it apart (the "Headline features" in TODO.md): kennel reads every
Claude Code and Codex session on the computer, so it knows what each agent
did. That powers undoing what an agent did, finding which session wrote a
line (`src/edits.rs`, `kennel-desktop why`) and a brake on the tab eating
your plan's limit. People will trust their work and their money to these:
each one meets the test bar written under that heading before it counts as
done, and a change that touches them keeps meeting it.

## Layout

```
src/                 core library the desktop app is built on
  agents.rs          custom agent CLIs and presets
  launch.rs          the command line and environment each tab starts with
  sessions.rs        finds Claude and Codex sessions on disk
  search.rs          full-text search inside transcripts, in memory only
  edits.rs           the edits sessions made, and which one wrote each line of a file
  commits.rs         uncommitted changes split into one commit per session (`commits`)
  turn.rs            a transcript's last turn: what it waits on you for, or whether it was cut off
  snapshots/         undo: copies of project folders, the timeline's diffs, restores
  state.rs           tabs.json: load, save, folders, lock; mid-turn.json
  term.rs            alacritty_terminal wrapper and the OSC status reports
  signs.rs           status for agents that don't report it: bells, notifications, output
  git.rs             branches and worktrees
  platform/          what differs between Linux, macOS and Windows, one file each
desktop/             the desktop app (GPUI), where new features go
  src/platform/      the same for the app: one folder per system, one file per concern
  src/tray/          the tray icon; mod.rs picks the backend for the system
  src/app.rs         Kennel: tabs, folders, wake, sleep, close
  src/prefs.rs       desktop.json, the settings page's preferences
  src/why.rs         `kennel-desktop why FILE:LINE`, printed or as JSON, and --open
  src/undo.rs        the thread that keeps undo's copies; ui/timeline.rs shows and restores them
  src/keys.rs        every key you can change: ids, defaults per system, labels
  src/keymap_file.rs keys.json: read, checked, laid over the defaults, and written by settings
  src/terminal/      the terminal view: layout, drawing, input, mouse, find
  src/ui/            every surface: sidebar, pane, picker, dialogs, settings
    theme.rs         Tokens, derived from a palette in palettes.rs
    style.rs         spacing, radii, heights, type and motion numbers
    controls.rs      shared buttons, keycaps, inputs, switches, surfaces
    fx.rs, spring.rs presence springs and motion, stepped only while moving
    demo.rs          KENNEL_DEMO steps for headless testing (debug builds)
  packaging/         install.sh, release.sh (.tar.xz, .deb, .rpm), AUR, AppStream
    appimage/build.sh  the AppImage, from a release's .tar.xz, on Linux
    nix/             the Nix package flake.nix builds from a release's .tar.xz
    windows/build.sh the Windows test build, cross-compiled on Linux
    macos/build.sh   the Mac test build (Kennel.app), run on a Mac; TESTING.md says how
  build.rs           the Windows icon and version info; nothing elsewhere
flake.nix            `nix run github:xevrion/kennel`: the newest release, for x86_64 Linux
site/                the website (Next.js, bun): `bun dev` there; it copies the app's
                     colors, status marks and icons, so change both together
scripts/bench.sh     memory, CPU and startup numbers for the README
scripts/soak.sh      hours of stand-in agents (soak-agent.sh); fails if kennel grows. For Linux and macOS
scripts/check.sh     every check a pull request needs; --all adds Windows and macOS
scripts/check-macos.sh  cargo check for macOS, on Linux
scripts/check-cross.sh  cargo check or clippy for Linux and Windows, from a Mac
scripts/icons.sh     the app icon's PNGs, kennel.ico and the macOS and Windows tray icons
scripts/licenses.sh  the THIRD_PARTY_* license files, from Cargo.lock
scripts/sounds.py    the two notification sounds in desktop/assets/sounds (python3 -I)
docs/RELEASING.md    the commands for a release
```

## Build and check

Always build the desktop app from `desktop/`, where `rust-toolchain.toml`
pins Rust 1.95:

```sh
cd desktop
cargo run                                   # debug build
KENNEL_STATE_DIR=/tmp/kennel-test cargo run # without touching your own tabs
cargo build --profile desktop               # the release build install.sh uses
```

Before every commit, `scripts/check.sh` (or by hand, from `desktop/`):

```sh
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

Building, running and checking on Linux, macOS and Windows themselves, and
the common changes (an agent preset, a theme, a key, a setting), are in
CONTRIBUTING.md.

The core library at the repo root also builds and passes its tests on
stable Rust (`cargo test` there), and has to keep doing so. The older
terminal UI that lived there is archived at the tag `tui-archive`.

### Windows and macOS, from Linux

Both scripts write only under `~/.cache` (never the repo), cap themselves at
4 GB of memory and 3 jobs (`KENNEL_JOBS` changes that), and use their own
target folders, so they never wait on or rebuild a Linux build.
`KENNEL_WINDOWS_DIR` and `KENNEL_MACOS_CHECK_DIR` move those folders
elsewhere, for example onto `/` when `/home` is short of space.

```sh
desktop/packaging/windows/build.sh         # kennel-desktop.exe, staged in ~/.cache/kennel-windows/kennel-desktop
desktop/packaging/windows/build.sh clippy  # clippy for Windows, -D warnings
scripts/check-macos.sh                     # cargo check for aarch64-apple-darwin
scripts/check-macos.sh clippy              # clippy for macOS, -D warnings
```

All four pass, and all four have to keep passing. Every row of the table in
`desktop/src/platform/mod.rs` has real code on all three systems now, and
kennel has run on a Mac and a Windows PC, but this checkout can't build
for either: a change to their files needs someone to try it on one.
Notifications there
go through gpui (`platform/gpui_notify.rs`) and the tray through tray-icon
(`tray/tray_icon.rs`). The doorbell works everywhere (a named pipe on
Windows), so closing the window with agents running leaves them running;
only a kennel whose doorbell could not open and that has no tray asks to
quit instead (`Workspace::keeps_running`).

`kennel-desktop.exe` is a GUI program with no console window of its own:
the forms that print and exit (`open` to a running kennel, `quit`,
`--help`) borrow the terminal's console (`platform::console`), and the app
that goes on running never does. On Windows a claude tab names the status
line bridge as `kennel-desktop statusline` with kennel's folder on its
PATH (last, unless another `kennel-desktop` comes earlier), starting from
the PATH portable-pty gives every tab, and passes `--settings` as a file
in the state folder's `statusline/`, since Git Bash and PowerShell, which
claude runs status lines with there, can't share a quoted path. Not
verified on Windows yet: whether the bridge's output reaches claude when
claude uses PowerShell, and whether starting a GUI-subsystem program on
every status line refresh flashes the busy cursor. If either fails, the
fix is a console-subsystem `kennel-statusline.exe` beside the app that
runs the bridge, named instead of `kennel-desktop statusline`.

- **Windows** builds are real executables for a Windows PC: `cargo xwin`
  with the `wintest` profile (root `Cargo.toml`), which is for testing only.
  GPUI then compiles its shaders when the app starts, from the `.hlsl` files
  staged next to the exe; `run.bat` there puts them where the exe looks. The
  C runtime is linked in (`.cargo/config.toml`), and `desktop/build.rs`
  embeds `assets/kennel.ico` and the version. build.sh stages Microsoft's
  ConPTY beside the exe (`conpty.dll`, `x64\OpenConsole.exe`, a pinned NuGet
  package checked by SHA-256), which portable-pty prefers to the system's;
  the one Windows ships can drop escape sequences it doesn't know. Needs the
  `x86_64-pc-windows-msvc` target, `cargo install cargo-xwin`, clang, lld
  and llvm. Toasts go by the AppUserModelID `io.github.xevrion.kennel`
  (`gpui_notify::APP_ID`); a Start menu shortcut needs the same id for them
  to carry kennel's icon. gpui writes
  `HKCU\Software\Classes\AppUserModelId\io.github.xevrion.kennel` (its
  display name) the first time a toast shows and never removes it, so the
  installer should create the Start menu shortcut with
  `System.AppUserModel.ID` set to that id (and may add an `IconUri` under
  that key), and uninstalling should delete the key.
- **macOS** can only be type-checked here; building and running need a
  Mac. The script checks a copy of the checkout against a patched copy of
  gpui-pre-apple that it generates in `~/.cache/kennel-macos-check`, so
  `Cargo.lock` stays as it is. Needs the `aarch64-apple-darwin` target and
  rsync.
- `desktop/assets/kennel.ico` and the macOS and Windows tray icons
  (`desktop/assets/tray/mac-*`, `win-*`) come from `scripts/icons.sh`
  (needs icoutils and ImageMagick); run it again whenever the icon changes.

## Rules

- **Never touch other tools' files.** kennel does not write to `~/.claude`,
  `~/.codex` or any other tool's config, does not install hooks, does not
  read login tokens, and opens no network connections of its own. The one
  exception: "Add account" for codex makes the empty folder you named
  (`~/.codex-work`), after you press Add, since codex won't start on a
  `CODEX_HOME` that doesn't exist; kennel writes nothing inside it and never
  removes it. Claude makes its own folder on first run.
- **Never lose a user's data.** New fields in `tabs.json` and `desktop.json`
  are optional with defaults, and a file written by an older kennel loads
  unchanged. Closing a tab never deletes a transcript.
- **Keep systems apart in the platform modules.** Anything that differs
  between Linux, macOS and Windows lives in `src/platform/` (the core
  library's) or `desktop/src/platform/`, behind an item every system
  provides with the same signature. No `cfg(target_os)`, `cfg(windows)` or `cfg(unix)`
  anywhere else, except the tray backend choice in `desktop/src/tray/mod.rs`.
  A rule only one system follows but that is plain logic (PATHEXT, the file
  names Windows refuses) is a function in `mod.rs` that takes its inputs as
  arguments, so the Linux tests cover it.
- **Test against a throwaway state folder.** Set `KENNEL_STATE_DIR` (and a
  fake `HOME`, `CLAUDE_CONFIG_DIR` and `CODEX_HOME` for anything that scans
  sessions). Never run tests against a real user's tabs.
- **Stay fast at rest.** Animations run only while something moves; nothing
  ticks on a timer while the app is idle. Startup stays around a second.
- **Use the design system.** Colors come from `Tokens` (never hard-coded),
  sizes from `style.rs`, and shared pieces from `controls.rs`. Every theme
  must stay readable; `theme.rs` tests contrast for all of them.
  `scripts/check.sh` fails on a color or size written out in a call in
  `desktop/src/ui` (hex and rgb colors, `px()` and `rems()` of a number,
  gpui's steps like `.gap_2()`), and CI runs it (`--literals` runs only
  that, in a second); the few places one belongs are listed there, each
  with why. It doesn't see a size constant a view defines
  (`const W: f32 = 13.`), so don't hide a new size in one: name it in
  `style.rs`.
- **Document what users can see.** A new key or visible feature goes in
  `desktop/README.md`, in the in-app key sheet (`desktop/src/ui/help.rs`),
  and as a line under "Unreleased" in `CHANGELOG.md`. Anything new kennel
  stores or reads goes in `PRIVACY.md`.
  A key kennel binds that people may want elsewhere is an entry in
  `desktop/src/keys.rs`, with an id and its default keys on every system,
  and the UI shows it with `keys::first("id")` (or `{id}` in text passed
  through `keys::fill`, with the words about the key in `[brackets]` so
  they go when keys.json takes it away), never a hard-coded label.
- **Say only what is true.** The README, the site (`site/`), `llms.txt`,
  the changelog and release notes describe what is built and tested, never
  what is planned. A number (memory, startup, themes, presets) is measured
  or counted, and changes everywhere it appears when it changes. A system
  nobody has tested kennel on is called "in testing", not supported.
  TODO.md lists work on the repo only: features, fixes, tests, releases,
  docs. Nothing about promotion, posts or plans outside the code goes in
  the repo.
- **No names.** No people's names (other than the author's own credit) and
  no other products' names in the repo, the site or commit messages.
  Comparisons are by category ("Electron agent apps", "terminal
  multiplexers"), and benchmark docs use `--other <process>`.
- **Nothing leaves the machine.** kennel's own code opens no network
  connection. A future update check is opt-in and the only exception, and
  plugins are separate programs that ask for what they need.
- **Pushing, tagging and releasing are the owner's call.** Commit freely
  on a branch; ask before pushing to `main`, tagging or publishing anything.

## Versions and releases

kennel follows [Semantic Versioning](https://semver.org/). Before 1.0 a minor
version (0.2.0) brings features and may change behavior, said in the
changelog; a patch (0.2.1) only fixes things. After 1.0, anything that breaks
how people use kennel waits for the next major version.

What never breaks, in any version: a `tabs.json`, `desktop.json` or
`keys.json` written by an older kennel loads unchanged (see "Never lose a
user's data"), and a session a tab ran is still resumable after an upgrade.
A file format that has to change gets a version field and a migration that
keeps a copy of the old file.

**One version, everywhere.** The number lives in `desktop/Cargo.toml` and the
root `Cargo.toml` (kept equal). Code reads it with
`env!("CARGO_PKG_VERSION")`, never a written-out number. A release also
updates, in the same commit:
- `CHANGELOG.md`: "Unreleased" becomes `## 0.2.0 - 2026-11-02`, and a new
  empty "Unreleased" goes above it.
- `desktop/packaging/io.github.xevrion.kennel.metainfo.xml`: a new
  `<release version="..." date="...">` with a short summary.
- `desktop/packaging/aur/*/PKGBUILD` and `.SRCINFO` (`pkgver`, sources,
  checksums once the files exist).
- `Cargo.lock` (a build after the bump updates it).

**The changelog is the source of truth.** Every change people can see or feel
gets a line under "Unreleased" in the commit that makes it, in plain words
about what changed for them, under Added, Changed, Fixed or Removed. Release
notes on GitHub are that section, copied, never written fresh.

**Cutting a release** (only the maintainer, only after the owner says so):
1. Start from `main` with a clean tree and everything pushed.
2. Run every check in "Build and check", including the Windows and macOS
   scripts and `scripts/licenses.sh --check`.
3. Try the release build on the real screen: start, a claude tab, quit and
   start again, settings, the tray.
4. Bump the version and the files above in one commit:
   `Release 0.2.0`.
5. Tag it `v0.2.0` (annotated, with the changelog section as its message)
   and push the commit and the tag.
6. Build every target, write `SHA256SUMS`, publish the GitHub release with
   all files and the notes, then update `latest.json` on the site.
7. Install from the one-line installer on a clean machine or user to check
   it.

**Fixing a release.** A tag is never moved or reused. A bad release is fixed
by the next patch version (0.2.1), with a "Fixed" line saying what the bad
one did. If a release can lose data, mark it as a pre-release or pull its
files at once and say so in the notes and the changelog.

**Preview builds** are for testers: `0.3.0-preview.1` and so on, from `main`,
marked as pre-releases, on the preview channel only.

**Removing or renaming things.** A key, setting or command line flag people
use is not removed in one step: it keeps working with a note for one minor
version first, and the changelog says what replaces it.

## Style

- Code reads like the code around it: plain names, small functions, no
  clever abstractions for one caller.
- Comments explain why, in plain sentences, and only where the code doesn't
  say it already.
- UI copy uses Title Case for the names of things you click or pick:
  menu items in every menu, buttons, page, section and dialog titles
  ("Open Session…", "Keep Copy"). Everything that is a phrase or a
  sentence is sentence case: settings rows, tooltips, toasts,
  notifications, dialog text, empty states, errors ("3 awake", "Ask
  before closing a running tab"). One style on every system; only keys
  and the tray's name ("menu bar" on a Mac) differ.
- The product is "Kennel" in all prose and UI, also mid-sentence. It stays
  `kennel` where it is an identifier: `kennel-desktop`, paths, package and
  crate names, URLs, env vars, ids such as `app_id` and the bundle id.
- An agent named as a product takes its vendor's spelling (Claude, Codex,
  OpenCode, GitHub Copilot CLI; goose, omp and fx are lowercase by their
  own brand), from the display name beside each preset, never from its
  stored key. A command shown as what runs stays as typed (`claude
  --resume <id>`). Tab names, agent names users typed and session titles
  are shown exactly as stored. Proper nouns keep their spelling: Git,
  GitHub, macOS, Windows, Linux.
- Keys come from `keys.rs` and read as each system writes them: ⇧⌘T on a
  Mac, Ctrl+Shift+T on Linux and Windows. A key starts a sentence as it is
  shown ("Esc cancels"). keys.json keeps its own lowercase syntax.
- `…` (never three dots) ends an item that asks for more before it acts.
  No period on a label, a heading or a one-sentence toast; text with two
  or more sentences ends each with one. No exclamation marks. Curly
  double quotes around words the user wrote and around a control's label
  quoted in a sentence; straight apostrophes. Units: "3 minutes ago",
  "160 MB", "42%" in sentences, "4m", "1h 5m" where space is tight.
- Errors say what failed, then what to do: "Couldn't make ~/.codex-work.
  Run mkdir ~/.codex-work."
- Search over copy compares lowercase on both sides, since the copy itself
  is capitalized.
- Commit messages are a single line that says what changed for the user,
  for example "Toasts pause while the window is in the background".

## Testing the UI without a screen

Debug builds read `KENNEL_DEMO`, a comma-separated list of steps from
`desktop/src/ui/demo.rs` (for example `picker,query=api` or
`theme=nord,settings`), that drive the app the way keys would. Combined with
a headless compositor (weston with `--backend=headless`) and a fake state
folder, that gives repeatable screenshots of any surface. `KENNEL_SLOW=10`
plays motion ten times slower so a screenshot can catch it halfway.

## Undo's tests

Undo (`src/snapshots/`, `desktop/src/undo.rs`, `ui/timeline.rs`) is a
headline feature, so a change to it runs all of these, not only the unit
tests:

- `cargo test -p kennel snapshots` from `desktop/`: the damage done for real
  with git and the shell in throwaway repos, the property test that replays
  random edits, deletes and restores and checks nothing is lost, and the
  tests that kill a child process in the middle of a snapshot and of a
  restore.
- The full disk, on a 1 MB tmpfs in a private namespace, no root needed:
  `unshare -rm sh -c 'mount -t tmpfs -o size=1m tmpfs DIR && KENNEL_FULL_DISK=DIR
  TEST-BINARY --exact snapshots::tests::full_disk --ignored'`.
- A disk that ignores case, as macOS and Windows have, from a tmpfs with
  casefolding in a private namespace (Linux 6.13 or later, no root needed):
  `unshare -rm sh -c 'mount -t tmpfs -o casefold,size=256m tmpfs DIR && mkdir DIR/p &&
  chattr +F DIR/p && KENNEL_CASE_BLIND=DIR/p TEST-BINARY --exact
  snapshots::tests::case_blind_disk --ignored'`. It runs the property test there too.
- Speed and size on a real project, read only, into a store of its own:
  `KENNEL_SNAPSHOT_BENCH=FOLDER KENNEL_SNAPSHOT_BENCH_STORE=DIR cargo test --release
  -p kennel snapshot_bench -- --ignored --nocapture`. `restore_bench` restores and,
  with `KENNEL_RESTORE_BENCH_UNDO=1`, undoes, and `timeline_bench`
  (`KENNEL_TIMELINE_BENCH=FOLDER`) edits files and takes 60 copies to time the
  timeline; only ever on a throwaway copy.
- The KENNEL_DEMO steps `keep-copy`, `timeline`, `timeline-down`,
  `timeline-pick=PATH`, `timeline-remove`, `timeline-turn` and
  `timeline-enter` drive the timeline for screenshots, with a stand-in agent
  that does the damage, and `timeline-state=reading`, `planning`,
  `restoring`, `failed` or `unreadable` holds it in a state that otherwise
  lasts a moment, restoring nothing.
  `hold`, `hold=long` and `hold-start` show the pane of a tab waiting for its
  first copy, with "Start now" for `long`, and press it; your shell stands in
  for the agent.

## Things that bite

- `CLAUDE_CODE_CHILD_SESSION` and similar variables from the terminal kennel
  was started in must not reach a tab, or Claude stops saving its transcript.
  `src/launch.rs` strips them; add new ones there.
- GPUI drops fallback fonts that lack an "m" glyph and cannot draw COLRv1
  emoji, which is why kennel bundles its own bitmap emoji font
  (`desktop/assets/fonts`).
- GPUI draws a font family it can't find in a sans, which would break the
  terminal's grid, so each system's `fonts::MONO` ends with a family that
  system always has (Menlo, Consolas, DejaVu Sans Mono). When none of the
  list is installed, `terminal/metrics.rs` takes any installed family whose
  name says it is monospace (whole words, so Termes or Barcode don't pass)
  before falling back to that last one. A family chosen in Settings › Terminal is used only while it
  is installed.
- A Mac app opened from Finder or the Dock gets launchd's bare PATH, so
  `main` copies the login shell's environment in, and leaves the `/` such
  an app starts in for the home folder
  (`platform::env::adopt_login_environment`), before anything starts a
  thread. Keep it first.
- On macOS, when kennel's stdin isn't a terminal,
  `platform::env::adopt_login_environment` takes every variable a login
  shell ends up with, and `/etc/zprofile`'s `path_helper` puts
  `/etc/paths` and `/etc/paths.d` (Homebrew's folder among them) ahead of
  the PATH kennel was started with. A headless demo's stand-in `claude`
  first on a fake PATH then comes after the real one, and the real claude
  starts. Run demos under `script -q /dev/null`, so stdin is a terminal, or
  with only shell tabs.
- alacritty_terminal hangs when a grid holding a wide character is resized
  to one column; `src/term.rs` clamps grids to at least two.
- On macOS the tray is the menu bar. What says how to quit
  (`still_running` in `desktop/src/notify.rs`, `how_to_quit` in
  `ui/workspace.rs`) names it with `notify::TRAY` and `notify::NO_TRAY`,
  never a hand-written "tray"; the quit key there comes from
  `keys::last("quit")`, and the settings row's label is
  `notify::TRAY_SETTING`.
- tray-icon lets a process set its menu and click handlers only once, so
  `tray/tray_icon.rs` installs them once and routes them to the `Tray`
  that is up. On macOS picking from the menu bar menu, or the "Quit
  kennel" notification button, does not activate the app, so the window
  stays behind the app in front until `Workspace::reveal` also calls
  `cx.activate(true)` (the window lane's `bring_to_front`).
