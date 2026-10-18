# AGENTS.md

Notes for coding agents (and people) working on kennel. Read this, then
[CONTRIBUTING.md](CONTRIBUTING.md) and "What kennel is not" in
[TODO.md](TODO.md), before changing anything.

## What kennel is

A native Linux desktop app that keeps every coding agent you run in one
window: a sidebar of named tabs, each running the real `claude`, `codex`, a
shell or another agent CLI in a terminal, resumed by its exact session id
after a restart. kennel stores a few fields per tab and passes bytes
through; it never renders its own chat UI.

## Layout

```
src/                 core library shared by both apps, plus the older TUI
  agents.rs          custom agent CLIs and presets
  launch.rs          the command line and environment each tab starts with
  sessions.rs        finds Claude and Codex sessions on disk
  search.rs          full-text search inside transcripts, in memory only
  state.rs           tabs.json: load, save, folders, lock
  term.rs            alacritty_terminal wrapper and the OSC status reports
  git.rs             branches and worktrees
desktop/             the desktop app (GPUI), where new features go
  src/app.rs         Kennel: tabs, folders, wake, sleep, close
  src/prefs.rs       desktop.json, the settings page's preferences
  src/keys.rs        every key you can change: ids, defaults per system, labels
  src/keymap_file.rs keys.json: read, checked and laid over the defaults
  src/terminal/      the terminal view: layout, drawing, input, mouse, find
  src/ui/            every surface: sidebar, pane, picker, dialogs, settings
    theme.rs         Tokens, derived from a palette in palettes.rs
    style.rs         spacing, radii, heights, type and motion numbers
    controls.rs      shared buttons, keycaps, inputs, switches, surfaces
    fx.rs, spring.rs presence springs and motion, stepped only while moving
    demo.rs          KENNEL_DEMO steps for headless testing (debug builds)
  packaging/         install.sh, release.sh (.tar.xz, .deb, .rpm), AUR, AppStream
scripts/bench.sh     memory, CPU and startup numbers for the README
scripts/licenses.sh  the THIRD_PARTY_* license files, from Cargo.lock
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

Before every commit, from `desktop/`:

```sh
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

The TUI at the repo root (`cargo run` there) shares the core library and
`tabs.json`. It has to keep building and passing its tests.

## Rules

- **Never touch other tools' files.** kennel does not write to `~/.claude`,
  `~/.codex` or any other tool's config, does not install hooks, does not
  read login tokens, and opens no network connections of its own.
- **Never lose a user's data.** New fields in `tabs.json` and `desktop.json`
  are optional with defaults, and a file written by an older kennel loads
  unchanged. Closing a tab never deletes a transcript.
- **Test against a throwaway state folder.** Set `KENNEL_STATE_DIR` (and a
  fake `HOME`, `CLAUDE_CONFIG_DIR` and `CODEX_HOME` for anything that scans
  sessions). Never run tests against a real user's tabs.
- **Stay fast at rest.** Animations run only while something moves; nothing
  ticks on a timer while the app is idle. Startup stays around a second.
- **Use the design system.** Colors come from `Tokens` (never hard-coded),
  sizes from `style.rs`, and shared pieces from `controls.rs`. Every theme
  must stay readable; `theme.rs` tests contrast for all of them.
- **Document what users can see.** A new key or visible feature goes in
  `desktop/README.md` and in the in-app key sheet (`desktop/src/ui/help.rs`).
  A key kennel binds that people may want elsewhere is an entry in
  `desktop/src/keys.rs`, with an id and its default keys on every system,
  and the UI shows it with `keys::first("id")` (or `{id}` in text passed
  through `keys::fill`, with the words about the key in `[brackets]` so
  they go when keys.json takes it away), never a hard-coded label.

## Style

- Code reads like the code around it: plain names, small functions, no
  clever abstractions for one caller.
- Comments explain why, in plain sentences, and only where the code doesn't
  say it already.
- UI copy is lowercase, short and concrete ("3 awake", "open folder"), and
  keys are written like `alt+g` or `ctrl+shift+k`.
- Commit messages are a single line that says what changed for the user,
  for example "Toasts pause while the window is in the background".

## Testing the UI without a screen

Debug builds read `KENNEL_DEMO`, a comma-separated list of steps from
`desktop/src/ui/demo.rs` (for example `picker,query=api` or
`theme=nord,settings`), that drive the app the way keys would. Combined with
a headless compositor (weston with `--backend=headless`) and a fake state
folder, that gives repeatable screenshots of any surface. `KENNEL_SLOW=10`
plays motion ten times slower so a screenshot can catch it halfway.

## Things that bite

- `CLAUDE_CODE_CHILD_SESSION` and similar variables from the terminal kennel
  was started in must not reach a tab, or Claude stops saving its transcript.
  `src/launch.rs` strips them; add new ones there.
- GPUI drops fallback fonts that lack an "m" glyph and cannot draw COLRv1
  emoji, which is why kennel bundles its own bitmap emoji font
  (`desktop/assets/fonts`).
- alacritty_terminal hangs when a grid holding a wide character is resized
  to one column; `src/term.rs` clamps grids to at least two.
