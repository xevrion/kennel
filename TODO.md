# kennel TODO

What to build next, roughly in order, and ideas worth keeping. Tick things off
as they land; move a line to "done" with its commit.

## Next up

- [ ] Check on the real screen: a notification click and a second launch
      bring the window up. On niri this relies on
      `debug { honor-xdg-activation-with-invalid-serial }` in the niri
      config; without it the window stays where it is.
- [ ] Unfolding a folder: its tabs start stacked under the header for a
      moment. Clip them below the header if it bothers.

- [ ] **Faint black specks in text while the window is focused.** They go away
      when the window loses focus. Need a zoomed screenshot to find which cells.
      Suspects: claude's own cursor/input box redrawing on focus-in, or the
      block cursor's glyph.
- [ ] **Claude and Codex usage, and kennel's RAM, out of the way** (a small
      popover from the sidebar header or footer, nothing always on screen).
  - Codex: read `rate_limits` from `~/.codex/sessions` rollouts
    (`payload.rate_limits.primary/secondary`: `used_percent`,
    `window_minutes` 10080 weekly or 43200 monthly, `resets_at` unix secs,
    `plan_type`). Local, no network. File mtime doesn't find the newest (the
    T3 import touched old files), so read the tails of the most recently
    modified ~30 and keep the event with the newest `timestamp`. Show "as of
    <date>": as of 2026-10-17 the newest record was from 2026-07-03, and
    sessions with no prompt sent carry none.
  - Claude: 5 hour, weekly, and per-model weekly limits live on Anthropic's
    servers. Not with the claude login token: Anthropic's terms (Feb 2026)
    keep subscription tokens to Claude Code and Claude.ai. Only something
    the real `claude` itself prints or writes locally is fair game.
  - RAM: kennel itself, plus each running tab's process tree, from /proc.
- [ ] **Ghostty-like terminal fidelity** (decide the approach first, see
      "Terminal engine" below).
  - [ ] Images: kitty graphics protocol (fastfetch logos, image previews).
  - [ ] Emoji made of several parts as one glyph: skin tones, families (ZWJ),
        flags. Needs grapheme clustering, mode 2027.
  - [ ] Look: background opacity and blur, padding, font weight like the
        Ghostty config (JetBrains Mono ExtraBold).
- [ ] **Launching kennel again focuses the running window** instead of the
      "already running" screen.
- [ ] Pressing ctrl alone over a link should underline it without moving the
      mouse.

## Terminal engine

Today: alacritty_terminal keeps the grid, kennel draws it with GPUI. Every
Ghostty nicety (images, grapheme clusters, font shaping details) is ours to
build. Options, none started:

- Keep alacritty_terminal and add the missing pieces one by one.
- libghostty-vt: Ghostty's terminal state as a library. Better correctness
  (graphemes, kitty protocols), still kennel's renderer. Zig toolchain, young
  C API.
- Run inside real Ghostty (the TUI): perfect rendering for free, but it is a
  TUI, not this app.

## Ideas

- Folders: a default start folder per folder, colors or emoji per folder.
- Agents by exact session id, like claude and codex: opencode
  (`opencode --session <id>`), gemini (resumes by index, so needs care).
  Today they resume with their own "continue latest" flag.
- macOS build (GPUI runs there), and later paid users. Linux and personal use
  for now; just avoid Linux-only calls where a portable one costs the same.

## What kennel is not

Kept from the original PRD, so new ideas stay small:

- Not a custom Claude or Codex UI: no chat view, no message rendering. It runs
  the real CLI and passes bytes through.
- Not an importer: it never copies transcripts, only reads a little of one to
  show a title.
- Not tmux: no splits, no remote attach, no plugins, no config language.
- Closing a tab never deletes anything; transcripts belong to Claude and Codex.

## Done

- [x] Desktop app on GPUI, folders, settings page, font zoom, color emoji
      (7dd5e95)
- [x] Spinner no longer sticks when claude's idle report is split or lost
      (4632b48)
- [x] Clickable links, OSC 8 hyperlinks (5c6db27)
- [x] App icon, install script, release tarball for friends (337d04f)
- [x] Ghostty's env vars no longer leak into tab shells (9141d1b)
- [x] Motion with gyotaku's spring: sidebar slide, rows glide, folders fold,
      new rows ease in (2327b49..4e06196)
- [x] Find in the terminal, ctrl+shift+f (b9723f7, 35a7849, 0ffc4d9)
- [x] Quick switcher, ctrl+shift+k; plain ctrl+k is kill-line in claude,
      codex and the shell (70cc755, a77d101)
- [x] One window only: a second launch focuses the open one (f0b58af)
- [x] Desktop notification when a background tab finishes or waits on you,
      switch in settings (56f909b, f7900af, 0995269)
- [x] Closing the window keeps agents running; `kennel-desktop open DIR`
      adds a tab from a terminal (a24d60d, 8c6c03c)
- [x] Any coding agent CLI as a tab, with presets; per-folder environment
      for a second claude or codex account (08bda1a..925e51e)
- [x] Memory per tab, auto-sleep for idle tabs, alt+shift+z sleeps them now
      (43737f4..8495761, 1c5795f)
