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
  and the commands it ran), and once a day at start an offer to pick up yesterday's sessions
  that no tab has.
- A status dot on every tab (working, waiting on you, finished, asleep), read from what the
  CLIs report themselves. `alt+u` jumps to the tab that has waited longest, and the inbox
  (`alt+i`) lists what finished or asked while you were elsewhere.
- Tabs sleep: an idle tab can stop its process and wake into the same session when you press
  enter. `alt+shift+z` sleeps every idle tab now.
- Desktop notifications, a tray icon with the tabs that need you, and quit from anywhere.
- Claude and Codex plan limits (`alt+l`), and "continue" typed into stopped tabs the minute a
  limit resets.
- Folders with their own environment, git branches on every row, and new tabs in a fresh git
  worktree.
- `kennel-desktop why FILE:LINE` says which Claude or Codex session wrote those lines, when,
  and what you had asked it, from the sessions on your machine; `--open` wakes that session
  in a tab so you can ask the agent that wrote it, and `--json` is for editors.
- Every key can be changed in `keys.json`, with default keys for Linux, macOS and Windows.
- 31 themes, color emoji, clickable file paths and links, image previews and find in
  scrollback.
- Packages for any distro (`.tar.xz`), Debian and Ubuntu (`.deb`), Fedora and openSUSE
  (`.rpm`), and Arch (AUR).
