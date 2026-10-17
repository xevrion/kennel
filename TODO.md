# kennel TODO

What to build next, roughly in order, and ideas worth keeping. Tick things off
as they land; move a line to "done" with its commit.

## Next up

- [ ] **Onboarding and interaction polish** (in progress): a first-run welcome
      that reopens your newest session, a "getting started" list that ticks
      itself off, one-time tips, keys that light up when you use the mouse,
      press states and small confirmations everywhere.
- [ ] **Tray icon on every OS**: show kennel, the tabs waiting on you, new tab,
      sleep idle tabs, and quit kennel (with a confirm while agents work); a
      dot on the icon when something waits. Without a tray, a visible "quit
      kennel" and ctrl+q (cmd+q on macOS). Linux first.
- [ ] **macOS and Windows**: platform modules (no OS checks outside them),
      Cmd shortcuts on macOS, ConPTY on Windows, process memory and
      notifications per OS, session paths under the user profile. Windows
      cross-built on Linux with cargo-xwin and tested on a real PC; macOS
      needs a real Mac to test before it is called supported.
- [ ] **Custom shortcuts**: platform default keymaps plus a user keymap file
      that overrides them and reloads live; the key sheet and keycaps show the
      keys actually bound. A rebind screen in settings later.
- [ ] **New app icon**: professional, at the level of Zed's and Orca's; replace
      kennel.svg, the PNGs and the welcome mark once a concept is picked.
- [ ] **Packaging for launch** (in progress): .deb, .rpm, AUR (kennel-bin,
      kennel-git), AppStream metadata, release script, third-party licenses,
      issue and PR templates, `--version`.
- [ ] **Pick features from the researched list** and build them in waves.
- [ ] **Images in any session** (idea): image paths in output preview on hover
      and open in a quick-look viewer; `[Image #N]` in a Claude tab opens the
      pasted image from the session file (read-only); an images strip per tab.
      Inline images inside Claude's own chat need the CLI to send them.

- [ ] Check the UI revamp on the real screen: motion feel on a real GPU,
      the real esc key in dialogs, toast hover, theme switching while a busy
      tab redraws.
- [ ] Leftovers from the revamp review: gruvbox light's accent reads weak,
      help has no scrollbar (only a fade), the picker footer count is not in
      mono.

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
- [ ] Before launch, on the real screen (niri): drag a file from a file
      manager onto a tab (only X11 drops were tested), click the awake count
      twice (the popover should close, not reopen), and run
      `scripts/bench.sh --other orca` against a real app.
- [ ] The tab menu has the same outside-click catcher as the usage popover
      had: clicking its own button while it is open may reopen it.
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
- Not an importer: it never copies or writes transcripts. It reads them to
  show titles and, while the picker is open, to search inside them, in
  memory only.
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
- [x] scripts/bench.sh, a Numbers section, a 20 MB xz tarball
      (e1274fe..e6c10f1)
- [x] Reopen closed tabs, ctrl+shift+t and "recently closed" in alt+g; alt+u
      goes to the tab that needs you (301e820..3261b85)
- [x] Hide sleeping tabs, alt+shift+h; drop files on a tab to paste their
      paths (1a6bdaf..294b941)
- [x] Git branch on each row, new tab in a worktree (0f4f834..f8c07bd)
- [x] Search inside every session, tab in alt+g (06e9263)
- [x] Claude and Codex usage limits and memory, alt+l, without a login token
      (a8dfba0)
- [x] UI revamp: 31 themes with a dark and a light pick and an accent, a
      live theme gallery, new status marks, shared controls, and every
      surface redone (dfa3e95..ca912d7)
