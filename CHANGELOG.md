# Changelog

Every change you can see or feel in kennel, newest first. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow
[Semantic Versioning](https://semver.org/).

## Unreleased

The first release. Everything below is new.

### Added

- A sidebar of named tabs, each running the real `claude`, `codex`, your shell or any other
  agent CLI. Every tab comes back after a restart and resumes its exact session.
- `alt+g` opens any Claude or Codex session on disk, including ones started in another
  terminal, and `tab` in there searches inside all of them.
- The session library (`alt+shift+g`): every Claude and Codex session by project or by day,
  with what the selected one did (its first prompt, where it stopped, the files it changed
  and the commands it ran; a block you pasted into a prompt reads as `[pasted text]`, in
  session titles too), and once a day at start an offer to pick up yesterday's sessions
  that no tab has.
- A status dot on every tab (working, waiting on you, finished, asleep), read from what the
  CLIs report themselves. `alt+u` jumps to the tab that has waited longest, and the inbox
  (`alt+i`) lists what finished or asked while you were elsewhere.
- Tabs sleep: an idle tab can stop its process and wake into the same session when you press
  enter. `alt+shift+z` sleeps every idle tab now.
- Desktop notifications, a tray icon with the tabs that need you, and quit from anywhere.
- Every agent CLI you have, found for you: the new tab dialog offers each of the 30 agent CLIs
  kennel knows that is on your PATH, and says what waking its tab does (claude and codex resume
  the exact session, the others continue their latest in the folder or start fresh). The dialog
  stays one size however many you have: claude, codex, a shell and your last agent in one row
  (`ctrl+1` to `ctrl+4`), and the rest under "More agents" (`alt+m`), a list you type to filter.
- Claude and Codex plan limits (`alt+l`), and "continue" typed into stopped tabs the minute a
  limit resets.
- Folders with their own environment, git branches on every row, and new tabs in a fresh git
  worktree.
- Select several tabs with `ctrl+click` (`⌘-click` on a Mac) and `shift+click`, then drag,
  sleep, wake, close or move them to a folder together.
- Every key can be changed in Settings › Keys: pick an action, press its new key, and a key
  another action has offers to swap. Or write `keys.json` by hand; settings keeps what you
  wrote. Default keys for Linux, macOS and Windows, where none holds `alt`, since graphics
  overlays and assistant apps take `alt` keys for the whole system there.
- An interface size from 80% to 150% (`alt+=` / `alt+-` / `alt+0`, or Settings › Appearance)
  makes the sidebar, dialogs, settings, text and terminal bigger or smaller together.
- Menus, settings, dialogs, tooltips, toasts, notifications and the tray read in sentence
  case ("Show kennel", "New tab…", "Keep agents running when the window is closed"), with
  Claude, Codex and Git named properly; kennel's own name and the keys stay lowercase.
- `kennel-desktop why FILE:LINE` says which Claude or Codex session wrote those lines, when,
  and what you had asked it, from the sessions on your machine (a second account a folder
  points to included); `--open` wakes that session in a tab so you can ask the agent that
  wrote it, and `--json` is for editors.
- "Who wrote this?" (`alt+shift+y`, a right click on a file path in a tab, or a file in the
  library): find a file in the project, and see its lines grouped by the session that wrote
  them, with when, how sure kennel is and what you had asked. Pick one and its session opens
  in a tab with "Why did you write src/app.rs:42?" typed in, ready for you to send.
- 33 themes (kennel's own brand theme first, then kennel black: true black behind the window,
  sidebar and terminal, for OLED screens), color emoji, clickable file paths and links, image previews and find in
  scrollback.
- Reading back while claude redraws its whole screen keeps your place: when a program clears the
  scrollback and prints the same lines again, the view goes back to them instead of to the end.
- Clean copy: text copied from a tab has no spaces at the ends of its lines, and from a claude tab
  none of the indentation claude's layout adds, while a code block keeps its own.
- Packages for any distro (`.tar.xz`), Debian and Ubuntu (`.deb`), Fedora and openSUSE
  (`.rpm`), and Arch (AUR).
