# kennel

A terminal app that keeps all your coding agent sessions in one window, with a sidebar of named tabs. Each tab runs the real `claude` or `codex` CLI exactly as it ships, and every tab comes back where you left it after a crash, a reboot, or closing the terminal.

Status: v0.1 built and tested against real claude 2.1.301 and codex 0.163.

kennel is a wrapper, not a new agent tool. It saves you from opening a terminal, `cd`-ing into a folder, typing `claude --resume`, and hunting for the right session, once per session, every time the machine restarts.

## Problem

Running 10 to 15 agent sessions means 10 to 15 terminal tabs with names like `claude` and `zsh`. When the terminal crashes (or the laptop runs out of memory), all of them are gone and getting them back means `claude --resume`, scrolling a picker, guessing which session was which, and `cd`-ing to the right folder first, fifteen times.

T3 Code tried to solve this by importing sessions into its own database and rendering them in its own UI. That brought a 30-day cutoff, a 32 MiB transcript cap, and a UI that isn't the one Claude Code or Codex actually ship.

## What kennel is

- A sidebar of tabs. Each tab is one agent session: a name, a folder, a provider, and a session id.
- The main pane is a real terminal running the real CLI. kennel never parses the conversation or redraws it; it only passes bytes through.
- A small state file on disk. kennel writes it every time a tab changes, so a crash loses nothing.
- When you come back, each tab relaunches with that provider's own resume command (`claude --resume <id>`, `codex resume <id>`).

## What kennel is not

- Not a custom Claude or Codex UI. No chat view, no message rendering, no API calls.
- Not an importer. It never copies transcripts and has no history limit; it reads a few KB at the start and end of a transcript to show a title in the picker.
- Not a tmux replacement. No splits, no remote attach, no plugins, no config language.
- Not a daemon. When kennel exits, its child processes exit too. That's fine, because every session can be resumed.

## Target

Linux first (Fedora + niri + Ghostty is the daily setup). macOS should work since nothing is Linux-specific, but it won't be tested in v1.

## Layout

```
╭ kennel ─────────────╮
│                     │  ┌──────────────────────────────────────────┐
│ ● psdlift        ✳  │  │                                          │
│   ~/Coding/psdlift  │  │   (the real claude TUI, untouched)       │
│▌● launchmaxxing  ✳  │  │                                          │
│   ~/C/launchmaxxing │  │                                          │
│ ○ gyotaku polish ✳  │  │                                          │
│   ~/Coding/gyotaku  │  │                                          │
│ ○ os lab        ◇   │  │                                          │
│   ~/C/iitj…/os-lab  │  │                                          │
│ ✕ resume         ✳  │  │                                          │
│                     │  │                                          │
│                     │  │                                          │
│ alt+n new  alt+g open│  │                                          │
╰─────────────────────╯  └──────────────────────────────────────────┘
```

- Sidebar width 26 columns, collapsible with `alt+s`.
- Per tab: status dot, name, provider mark, and a dimmed shortened path on the second line.
- Status: `●` running, `○` sleeping (no process, will resume on wake), `✕` exited on its own (the card in the pane shows the exit code and the last lines it printed).
- Active tab: a coloured bar on the left edge and bold name.
- Colours come from the terminal's own 16-colour palette (blue, magenta, bright black and so on), never hard-coded RGB, so kennel picks up whatever theme the terminal has. With Ghostty's catppuccin-mocha it will look catppuccin; with someone else's theme it looks like theirs. The background stays the terminal's default, so transparency and blur show through.
- Bottom of the sidebar: two lines of dimmed key hints. Hidden when the terminal is shorter than 20 rows.

## Features (v1)

Each item has the check that decides whether it's done.

### 1. Tabs

- **New tab** (`alt+n`): a small dialog asks for the folder (pre-filled with the folder kennel was started in, `~` expanded, Tab completes directory names) and the provider (claude / codex / shell, cycled with left/right). Enter creates it and starts the process. It has no kennel name, so it shows the folder name until the session gets a title (see Tab names).
  *Done when:* a new claude tab in `~/Coding/foo` runs `claude` in that folder and the tab survives a kennel restart.
- **Switch tabs**: `alt+j` / `alt+k` move to the next or previous tab, wrapping at the ends. Clicking a tab in the sidebar switches to it.
- **Tab names**: a tab shows, in order of preference:
  1. the name you gave it in kennel (`TabSpec.name`, set only by renaming),
  2. else the session's own title, read live from its transcript with `sessions::title(home, provider, id)`: Claude's `/rename` title or its auto-generated title, or Codex's first prompt. kennel re-reads it when a tab wakes and every 15 s while a claude tab runs (Claude updates its title as the conversation goes),
  3. else the folder's name (a brand-new session with no title yet, or a shell tab).
- **Rename** (`alt+e`): edit the name inline in the sidebar, prefilled with what the tab currently shows; Enter saves, Esc cancels. Saving an empty name clears your name, so the session's own title shows again. A kennel name is a label on top: it never changes anything inside Claude or Codex.
- **Reorder**: `alt+shift+j` / `alt+shift+k` move the active tab down or up.
- **Close** (`alt+w`): stops the process and removes the tab. If the process is still running, asks `y/n` first. The transcript on disk is never touched; you can open it again with `alt+g`.
- **Sleep** (`alt+z`): stops the process but keeps the tab. Frees the agent's memory (a claude process is about 300-500 MB) without losing the tab.
- **Wake**: a sleeping or exited tab shows a centred card ("sleeping, press Enter to resume"). Enter launches the resume command.

### 2. Coming back after a crash

- kennel restores every tab from the state file at startup, in the same order, with the last active tab selected.
- Only the active tab is started. All others come back as sleeping and start when you press Enter on them. Fifteen restored tabs cost nothing until you use them.
- The state file is written on every change (new, rename, reorder, close, sleep, session id discovered) with write-to-temp-then-rename, so a `kill -9` or a power cut never leaves a half-written file.
  *Done when:* `kill -9` on kennel, restart it, and all tabs are there with the right names, folders and sessions.

### 3. Open an existing session (`alt+g`)

This is how sessions started in Ghostty (or anywhere) get into kennel. No import, no copy.

- A picker lists Claude Code sessions from `~/.claude/projects/*/*.jsonl` and Codex sessions from `~/.codex/sessions/**/rollout-*.jsonl`, newest first, no date cutoff.
- Each row: title, folder, provider mark, age ("3m", "2d"). Title is Claude's `custom-title`, else `ai-title`, else the first user prompt, else "untitled". Codex: first user prompt.
- Typing filters by title and folder (case-insensitive substring; no fuzzy library).
- Sessions with nothing in them (opened and quit without a prompt) are hidden.
- Enter opens the session as a new tab in its own folder, running the resume command. If a kennel tab already has that session, it switches to that tab instead of opening a second copy.
- If the transcript was written less than 2 minutes ago, the row is marked "active" and Enter asks for confirmation, since it's probably still open in another terminal and two processes writing one session corrupts it.
- Speed: reads only the first and last 64 KB of each file, never the whole transcript (some are 130 MB). The list is built on a background thread so the picker opens instantly and fills in.
  *Done when:* the picker opens in under 100 ms and shows the 130 MB psdlift session with its real title.

### 4. Providers

| Provider | New tab | Resume | How kennel knows the session id |
|---|---|---|---|
| claude | `claude --session-id <uuid>` | `claude --resume <id>` | kennel generates the uuid itself before launch |
| codex | `codex` | `codex resume <id>` | after launch, watches `~/.codex/sessions` for the new rollout file whose `session_meta.cwd` matches the tab's folder |
| shell | `$SHELL` | `$SHELL` in the same folder | none, nothing to resume |

Details that matter:

- **`/clear` in Claude starts a new session id.** Claude writes a `continued-in` record into the old transcript pointing at the new id. On wake, kennel follows that chain to the newest session, so a tab always resumes the latest conversation, not the one before your last `/clear`. (Verified: the record exists in real transcripts, e.g. `{"type":"continued-in","continuedInSessionId":"ebdecbca-..."}`.)
- **A claude tab that never got a prompt** has no transcript, so `--resume` would fail. kennel checks for the file first and, if it's missing, starts fresh with the same `--session-id`.
- **Codex id discovery** waits up to 30 seconds for the rollout file. Until then, resuming falls back to `codex resume --last` in that folder.
- **Every child gets** `TERM=xterm-256color` and `COLORTERM=truecolor`, plus a `KENNEL=1` variable for anyone who wants to detect it.

### 5. The terminal pane

kennel's job here is to be invisible.

- Every keystroke goes straight to the child, except kennel's own `alt+` shortcuts listed below.
- Handled correctly: Enter, Tab, Shift+Tab (`ESC [ Z`, Claude's mode switch), Backspace, Esc, arrows (respecting the app's cursor-key mode), Home/End, PageUp/PageDown, Delete, F1-F12, Ctrl+letter, Alt+letter for keys kennel doesn't own, and Ghostty's Shift+Enter (which arrives as `ESC CR` and must pass through as a newline in Claude).
- **Paste**: kennel turns on bracketed paste. Pasted text is forwarded wrapped in paste markers when the child asked for them, so multi-line pastes don't submit early. Claude's Ctrl+V image paste reads the clipboard itself and keeps working.
- **Colours and styles**: 256-colour and truecolor, bold, dim, italic, underline, reverse.
- **Wide characters**: emoji and CJK take two cells and must not shift the rest of the line.
- **Resize**: when the terminal or the sidebar changes size, every running child gets the new size.
- **Scrollback**: 2,000 lines per tab. The mouse wheel scrolls it (or is forwarded to the child if the child turned on mouse reporting). Shift+PageUp/PageDown also scroll. Any keystroke jumps back to the bottom. While scrolled up, a small "↑ 340 lines" marker shows in the corner.
- **Cursor**: drawn where the child puts it, and hidden when the child hides it.
- **Bell/title**: ignored in v1.
- **Text selection**: kennel captures the mouse for sidebar clicks, so selecting text needs Shift+drag (standard for terminal apps with mouse support; works in Ghostty). Documented in the README.

### 6. Quit (`alt+q`)

If any tab is running, asks "3 running, quit? y/n". On quit, every child gets SIGHUP like closing a terminal would, the state file is already up to date, and the terminal is restored (raw mode off, alternate screen left, cursor shown). The terminal is also restored when kennel panics.

### 7. Help (`alt+/`)

An overlay listing every shortcut. Esc closes it.

## Keybindings

All of kennel's keys are `alt+` combinations so they never collide with Claude's or Codex's `ctrl+` keys.

| Key | Action |
|---|---|
| `alt+n` | new tab |
| `alt+g` | open an existing session |
| `alt+j` | next tab |
| `alt+k` | previous tab |
| `alt+shift+j` / `alt+shift+k` | move tab down / up |
| `alt+e` | rename tab |
| `alt+z` | sleep tab |
| `alt+w` | close tab |
| `alt+s` | toggle sidebar |
| `alt+/` | help |
| `alt+q` | quit |

Deliberately avoided:

- **`alt+1`…`alt+9`**: Ghostty uses these to switch its own tabs (checked with `ghostty +list-keybinds --default`).
- **`alt+b`, `alt+f`, `alt+d`, `alt+backspace`, `alt+y`**: word movement, delete and yank-pop in Claude's prompt editor.
- **`alt+p`, `alt+t`**: Claude's model picker and thinking toggle.
- **`alt+enter`**: Shift+Enter in Ghostty arrives as this, and it means "newline" in Claude.

- **`alt+o`**: Claude's fast-mode toggle. **`alt+r`**: Codex's raw-output toggle. That is why open is `alt+g` and rename is `alt+e`.
- **`alt+up`, `alt+down`**: Codex edits queued messages with them and Claude scrolls its `/diff` list, so they pass through.

Checked in milestone 0 against codex-rs `tui/src/keymap.rs` and Claude Code's keybinding docs.

## State file

`$XDG_STATE_HOME/kennel/tabs.json` (usually `~/.local/state/kennel/tabs.json`):

```json
{
  "version": 1,
  "active": 1,
  "tabs": [
    { "name": "psdlift", "cwd": "/home/xevrion/Coding/psdlift", "provider": "claude", "session": "da7e08a2-7f5e-4155-8d7d-ae2a7bee9911" },
    { "name": null, "cwd": "/home/xevrion/Coding/iitj-5th-sem/operating-systems-lab", "provider": "codex", "session": null }
  ]
}
```

- Human-readable, safe to edit by hand while kennel is closed.
- An unknown `version` refuses to load, and a broken file gets renamed to `tabs.json.bad` (never deleted) before kennel starts with no tabs.
- A tab whose folder was deleted still loads; waking it shows "folder not found" instead of launching.

## Tech stack

| Piece | Choice | Why |
|---|---|---|
| Language | Rust (2024 edition, stable) | small static binary, no runtime, predictable memory |
| Drawing | `ratatui` | sidebar, dialogs and picker; the terminal pane draws into its buffer directly |
| Input / terminal setup | `crossterm` | raw mode, alternate screen, mouse, bracketed paste, resize events |
| Child processes | `portable-pty` | from WezTerm, the standard way to spawn a program in a pseudo-terminal |
| Terminal emulation | `alacritty_terminal` | parses the child's output into a cell grid with scrollback, answers the programs' terminal queries itself and holds synchronized frames. Picked over `vt100` in milestone 0: both drew claude and codex exactly like tmux, but vt100 answers no queries and panicked on fuzzed input |
| State and transcripts | `serde`, `serde_json` | |
| Session ids | `uuid` (v4) | |

No async runtime. Each running tab has one reader thread that pushes the child's output into a single channel, and one thread reads keyboard and mouse events into the same channel. The main loop blocks on that channel, so an idle kennel uses 0% CPU, then drains everything waiting, feeds it to the right tab's parser, and redraws at most 60 times a second.

No config file in v1. Keys, sidebar width and scrollback are constants.

### Module layout

```
src/
  main.rs       start-up, args, lock, terminal setup and restore, outer color query, main loop
  app.rs        tabs, focus, modes, tab lifecycle, saving, timers (titles, codex discovery)
  input.rs      keys, mouse and paste for each mode
  ui.rs         drawing: sidebar, pane, cards, dialogs, picker, help
  theme.rs      color roles and text helpers (fit, wrap, short paths, ages)
  tab.rs        one tab: pty, child process, reader / writer / waiter threads
  term.rs       alacritty_terminal wrapper: feed, query replies, render, modes, activity
  keys.rs       crossterm key event -> bytes for the child
  launch.rs     claude / codex / shell commands, continued-in chain, codex id discovery
  sessions.rs   scanning ~/.claude and ~/.codex for the picker and tab titles
  state.rs      load and save tabs.json, single-instance lock
  provider.rs   the provider enum
```

About 3,000 lines of code plus 2,800 of tests.

## Performance budget

Measured, not guessed, before v1 is called done.

- Startup to first frame: under 50 ms with 15 saved tabs.
- kennel's own memory: under 20 MB RSS with 10 tabs open and full scrollback (not counting the agents themselves).
- Idle CPU: 0% (the main loop blocks; no timers or polling while nothing happens).
- Keystroke to child: no added delay a person could notice; kennel forwards immediately and doesn't wait for the next frame.
- Release binary: under 5 MB, built with `lto = true`, `codegen-units = 1`, `strip = true`.

## Edge cases to handle

- Terminal smaller than 40×10: show "terminal too small" instead of drawing garbage.
- Child exits on its own (`/exit`, Ctrl+D, crash): the tab turns `✕` and shows the exit code. Enter resumes, `alt+w` closes.
- `claude` or `codex` not installed or not on PATH: the error appears in the tab, and kennel keeps running.
- Same session opened twice: kennel switches to the existing tab rather than opening a second copy (see feature 3).
- `/clear` in Claude: kennel follows the `continued-in` chain (see providers).
- Folder deleted while the tab was asleep: shows "folder not found".
- Huge transcripts in the picker: only head and tail are read.
- Two kennel instances at once: v1 keeps one lock file next to `tabs.json` and the second instance says "kennel is already running" and exits, because two writers would fight over the state file.
- kennel panics: the terminal is restored before the panic message prints.

## Testing

- Unit tests for the parts with real logic: key encoding (every key in feature 5 to its exact bytes), the `continued-in` chain walk, transcript title extraction (custom-title > ai-title > first prompt > untitled, read from head and tail only), state file save/load including the broken-file path, and path shortening for the sidebar.
- Fixture transcripts under `tests/fixtures`, small hand-written jsonl files, never real ones.
- Manual checklist run against real `claude` and `codex` before each release: Shift+Tab mode switching, Shift+Enter newline, multi-line paste, Ctrl+V image paste, Esc to interrupt, `/resume` and `/clear`, mouse wheel, resizing the window and toggling the sidebar mid-response, `kill -9` and restore.
- The performance numbers above, measured with `/usr/bin/time -v` and `ps`.

## Milestones

0. **Spike (throwaway, kept out of the repo):** one PTY running `claude`, drawn with vt100 into ratatui, keys forwarded. Answers the only risky question up front: does the real Claude and Codex UI render and behave correctly through `vt100`? If not, switch to `alacritty_terminal` before writing anything real. Also verify Codex's alt keys here.
1. **One tab, done properly:** terminal pane, full key encoding, paste, resize, scrollback, clean terminal restore.
2. **Tabs and sidebar:** new, switch, rename, reorder, close, sleep, wake, mouse clicks.
3. **State and restore:** tabs.json, lazy wake, lock file, `kill -9` test.
4. **Providers:** claude session-id launch and `continued-in` chain, codex id discovery, missing-transcript fallback.
5. **Picker:** scan, titles, filter, active warning, de-duplication with open tabs.
6. **Polish and release:** help overlay, small-terminal handling, performance check, README with a GIF, MIT licence, GitHub repo `xevrion/kennel`.

## Later (not v1)

- More providers: opencode (`opencode --session <id>`), gemini (`--resume`, but it resumes by index, not by id, so needs care), qwen, jcode. The provider table is the only place that changes.
- A "busy" indicator in the sidebar (the child is printing output) and a notification when a background tab finishes.
- Search inside a tab's scrollback.
- Groups or folders of tabs.
- Config file for keys and colours.
- `kennel open <dir>` from the shell to add a tab to a running kennel.
- macOS port, then maybe a paid version. v1 is Linux and personal use only; don't build anything for this yet, just avoid Linux-only shortcuts where a portable call costs the same.

## Decisions

1. **Providers in v1:** claude, codex and a plain shell.
2. **Picker scope:** every folder, newest first, so you never need to remember where a session was started.
3. **Closing a tab never deletes anything.** Transcripts belong to Claude and Codex; kennel only forgets the tab.
4. **Name:** `kennel`.
