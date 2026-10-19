# kennel TODO

What to build next, roughly in order, and ideas worth keeping. Tick things off
as they land; move a line to "done" with its commit.

## Direction

kennel is the home for your agent sessions: every Claude Code and Codex
session you have ever run, in one native window, private and light on a
laptop. New work should make that history more useful, not add a terminal
multiplexer, a team cloud or a task board. The work for it is wave B of the
roadmap, next after the port.

## Launch checklist

The repo goes public and the posts go out when every box here is ticked.

**Works on every system, tested by a person**
- [ ] Windows: try the test build on a real PC (`WHAT-TO-TRY.txt` in the zip) and fix
      what breaks. All the code is written; almost none of it has run on Windows yet.
- [ ] macOS: someone runs it on a real Mac. Nothing has run there yet; it is only
      type-checked from Linux. A release build needs a Mac or a macOS build machine.
- [ ] Linux: the leftovers below that need the real screen (drag and drop on Wayland,
      a notification click raising the window, the awake-count popover).

**Ready to install**
- [ ] Release builds for all three: `.tar.xz`, `.deb`, `.rpm` and AUR on Linux (done),
      a zip with an installer script on Windows, an app bundle on macOS.
- [ ] One-line install: `curl -fsSL …/install.sh | sh` (Linux, macOS) and
      `irm …/install.ps1 | iex` (Windows), from GitHub Releases, checked against SHA256SUMS.
- [ ] Tag `v0.1.0` and publish the release with every file.

**Looks like kennel**
- [ ] The brand in the desktop app: its fonts and colours (site/BRAND.md), with the
      app's own themes kept as a choice.
- [ ] A new hero screenshot and a short demo video of the restart, for the README and
      the posts.
- [ ] README rewritten around the brand and the new screenshots; the platform badge
      says what each system really is.

**The site**
- [ ] Pick the domain, set it as `metadataBase` and the repo's website.
- [ ] A real link preview image (1200x630) in the brand.
- [ ] Deploy to Cloudflare Pages (`bun run deploy` in site/): static and free.
- [ ] Later, if it earns its place: texture as a signature (dither, noise or ASCII), for
      example the rain-on-a-window clip in `site/public/media` (see site/MEDIA.md) dithered
      in porchlight and graphite behind one section. A first try with an off-the-shelf
      texture tool looked bad; a small shader of our own, tuned to the brand, is the next
      thing to try.

**Going public**
- [ ] Decide what to do with the history: keep it, or squash it into one first commit.
      Old commits mention other apps by name in TODO and bench docs.
- [ ] Turn on Discussions, upload the social preview image.
- [ ] Launch posts: X thread with the video, Show HN, r/ClaudeAI.

## Next up

- [x] **Onboarding and interaction polish** (landed 2026-10-18): a first-run welcome
      that reopens your newest session, a "getting started" list that ticks
      itself off, one-time tips, keys that light up when you use the mouse,
      press states and small confirmations everywhere.
- [ ] **Tray icon on every OS** (Linux landed 2026-10-18; macOS and Windows
      come with the port): show kennel, the tabs waiting on you, new tab,
      sleep idle tabs, and quit kennel (with a confirm while agents work); a
      dot on the icon when something waits. Without a tray, a visible "quit
      kennel" and ctrl+q (cmd+q on macOS). Linux first. Quit from anywhere
      landed 2026-10-18: `kennel-desktop quit`, a "quit kennel" action on the
      still-running notification, and a footer quit button without a tray.
- [ ] **macOS and Windows**: platform modules (no OS checks outside them),
      Cmd shortcuts on macOS, ConPTY on Windows, process memory and
      notifications per OS, session paths under the user profile. Windows
      cross-built on Linux with cargo-xwin and tested on a real PC; macOS
      needs a real Mac to test before it is called supported. Port waves 1
      and 2 landed 2026-10-18 (platform modules, the Windows cross-build
      script, the macOS check script, the Windows icon); wave 3 fills in the
      Windows and macOS platform modules. Fix the unix-only symlink test in
      `src/launch.rs` (`discover_codex_matches_canonical_cwd`) with it.
- [ ] **Custom shortcuts**: platform default keymaps plus a user keymap file
      that overrides them and reloads live; the key sheet and keycaps show the
      keys actually bound. A rebind screen in settings later. The registry,
      the macOS and Windows default tables and keys.json (read again when the
      window comes back or settings opens) landed 2026-10-18; the rebind
      screen is left.
- [x] **New app icon** (landed 2026-10-18): the "pane stack" concept, three
      cascading terminal panes with a status dot, on a graphite squircle.
      Replace kennel.svg, the PNGs and the welcome mark, with a hand-tuned
      16 px version.
- [ ] **Packaging for launch** (in progress): .deb, .rpm, AUR (kennel-bin,
      kennel-git), AppStream metadata, release script, third-party licenses,
      issue and PR templates, `--version`.
- [ ] **One-line install on every OS**: `curl -fsSL .../install.sh | sh` on
      Linux and macOS and `irm .../install.ps1 | iex` on Windows, each
      downloading the prebuilt build for that system from GitHub Releases,
      checking it against SHA256SUMS, and installing for the user, no sudo.
      Proper installers after launch: a Homebrew tap and a signed .dmg on
      macOS, an Inno Setup .exe and winget on Windows. A macOS release build
      needs a Mac (or a macOS runner).
- [ ] **Build the roadmap below** in waves, most important first.
- [x] **Images in any session** (landed in wave A): image paths in output preview on hover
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
      `scripts/bench.sh --other <process>` against a real app.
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

## Roadmap

Picked on 2026-10-18 from a researched list of 97 features. Effort: S is a
day or less, M a few days, L a week or more. Built in waves, most important
first.

### Wave A, landed 2026-10-18 (e0d3285)

- [x] **Continue when the limit resets** (M): When your 5-hour limit runs out,
      kennel types 'continue' into the stalled tabs the minute it resets.
- [x] **Send when the agent is free** (M): Write your next instruction now;
      kennel types it in when the agent finishes.
- [x] **Start a tab with a task** (S): Type the task in the new tab dialog and
      the agent starts on it right away.
- [x] **Waiting and working timers** (S): See 'waiting 12 min' on a row and
      know which agent to unblock first.
- [x] **Inbox of what happened** (M): One list of every finish, question and
      failure across tabs since you last looked.
- [x] **While you were away** (S): Come back to '3 finished, 1 waiting 40 min,
      2 slept' instead of scanning the sidebar.
- [x] **Keep the laptop awake while agents work** (S): Your laptop won't
      suspend in the middle of an agent's long task.
- [x] **Last screen of sleeping tabs** (M): A sleeping tab shows where it
      stopped instead of a blank card.
- [x] **Images in any session** (M): Preview images an agent reads, writes or
      you pasted, without opening a photo viewer.
- [x] **Note on a tab** (S): After a restart, a one-line note tells you what
      you were doing in each tab.
- [x] **Pin tabs** (S): Keep the tabs you use most at the top, above folders.
- [x] **Click src/foo.rs:42 to open it** (M): File paths the agent prints open
      in your editor at that line.

### Wave B, your sessions

What the direction at the top of this file asks for: everything that makes
your session history more useful. Re-picked on 2026-10-18 from waves B to D.

- [x] **Session library** (landed 2026-10-18, alt+shift+g): a full page of
      every session on disk, by project and by day, with its title, length,
      last message and the files it touched; open or resume one with a
      click. Builds on alt+g and its search.
- [x] **What a session did** (landed 2026-10-18): the files it changed and
      the commands it ran, read from the transcript, shown before you resume
      it.
- [x] **Pick up where you left off** (landed 2026-10-18): on start, "yesterday
      you had 4 sessions going" with one key to wake them all.
- [ ] **One history for every agent**: opencode, gemini and other CLIs that
      keep sessions on disk join the same library and search.
- [ ] **Preview in the session picker** (M): See a session's first prompt and
      last few turns before you open it.
- [ ] **Picker filters and sort** (M): Cut hundreds of sessions down to this
      folder, one agent or one account with a single key.
- [ ] **Search live tabs and old sessions together** (M): One query finds text
      in what your tabs printed and in every past session.
- [ ] **Copy session id and transcript path** (S): Hand a session to a bug
      report or another terminal without hunting for its file.
- [ ] **Fork a session into a new tab** (M): Try a second approach from the
      same point without losing the first.
- [ ] **Exact resume for more agents** (L): opencode, gemini and others wake
      into their own session, not just the latest one in the folder.
- [ ] **Continue in another agent or account** (M): Move a task from claude to
      codex, or to your second account, without retyping the context.
- [ ] **Links that open a session** (S): A link in your notes opens that exact
      session in kennel.
- [ ] **Earlier sessions of a tab** (S): Get back to the session a tab ran
      before you typed /clear.

### Wave C, before launch

Small things that make a new user's first day better.

- [x] **Every agent you have, found for you** (landed 2026-10-19, 30 presets): the new tab
      dialog lists every agent CLI kennel knows that is on your PATH (Linux,
      macOS and Windows alike), with no setup and no adding presets in
      settings first. Past four programs the run choice becomes a compact
      list with each agent's mark and number keys. Each row says honestly
      what waking does: "resumes the exact session" for claude and codex,
      "continues the latest" or "starts fresh" for the rest. More presets
      too, each command and resume flag checked against the CLI's own docs.
- [ ] **Notifications that say which tab** (S): A notification names the tab,
      folder and how long it has waited, not just 'waiting for input'.
- [ ] **Usage always in view, with alerts** (M): See how close you are to your
      limit without opening anything, and get warned at 80%.
- [ ] **Context nearly full** (S): A tab whose context is almost full gets a
      badge, so you can /compact on your terms.
- [ ] **Status from bells and notification escapes** (M): opencode, gemini,
      aider and your own scripts get a needs-you mark without any hook.
- [ ] **Count on the app icon** (S): See '2 need you' on the dock or taskbar
      while the window is closed.
- [ ] **No 'done' during a background build** (S): No false 'finished' while
      the agent's background test run is still going.
- [ ] **Background agent count** (S): See '+2 agents' when Claude runs
      background agents in a tab.
- [ ] **Filter the sidebar by status or agent** (S): Show only the tabs
      waiting on you, or only codex tabs.

### Later

Kept from the researched list; each needs a reason that fits the direction
before it is built.

- [ ] **Cost and time per session** (M): See which agent is burning through
      your plan.
- [ ] **Presets for claude and codex** (M): Make 'claude opus, high effort' a
      tab type that still resumes by exact id.
- [ ] **Worktree setup** (M): A new worktree gets its .env and dependencies,
      so the agent's first build works.
- [ ] **Change count on each row** (M): See '+120 -30, 4 files' and a dirty
      dot next to the branch, so you know what an agent left behind.
- [ ] **Reminder after a long wait** (S): Get a second nudge when a question
      has waited too long.
- [ ] **Toasts for background tabs** (S): Notice a tab that needs you even
      while kennel itself is in front.
- [ ] **Sound on finish or waiting** (M): Hear when an agent is done, even
      with the window buried.
- [ ] **Mute per folder or tab, quiet hours** (M): Silence one noisy folder
      without turning every notification off.
- [ ] **Snooze a tab** (M): Hide a tab from alt+u and notifications until a
      time you pick.
- [ ] **Mark unread, with a reason** (S): Flag a tab to come back to, and tell
      'waiting on CI' apart from 'stalled'.
- [ ] **Saved prompts** (S): Reuse 'run the tests and fix them' or '/compact'
      in any tab with two keys.
- [ ] **Copy the last answer** (S): Copy the agent's latest reply as clean
      text, without box drawing or wrapped lines.
- [ ] **Pick the account per tab** (M): Start one tab on your work account
      without moving it to another folder.
- [ ] **Branch a worktree from any ref** (S): Start a worktree from
      origin/main or any branch, not only what the folder has checked out.
- [ ] **Worktree cleanup view** (M): See every worktree with its size, state
      and age, and remove the ones you tick.
- [ ] **Open in your editor** (S): Open the tab's folder in VS Code, Zed or
      $EDITOR from the tab menu.
- [ ] **Ports per tab** (M): See ':3000' on the row of the tab whose dev
      server holds it, and click to open it.
- [ ] **Select several tabs** (M): Sleep, close, move or mark read many tabs
      at once.
- [ ] **Undo sidebar actions** (M): Take back a wrong drag, a folder delete or
      a bulk sleep.
- [ ] **Folder emoji, color and defaults** (S): Tell your work account folder
      from your personal one at a glance.
- [ ] **Tab templates** (M): Open your usual set of tabs (claude, codex, a dev
      server) for a project in one step.
- [ ] **Start command for shell tabs** (M): A shell tab running your dev
      server offers to start it again after a restart.
- [ ] **Name shell tabs by what runs** (S): Shell tabs show 'bun run dev' or
      'nvim' instead of 'shell'.
- [ ] **Keyboard hints** (M): Grab a path, hash or URL from the screen without
      the mouse.
- [ ] **Find with case, regex and a count** (S): Find shows '3 of 12' and can
      match case or a regex.
- [ ] **Reset terminal** (S): Fix a tab stuck in mouse mode after a program
      crashed, without restarting it.
- [ ] **Kitty keyboard protocol** (M): Programs can tell ctrl+enter, ctrl+i
      and tab, and other key combos apart.
- [ ] **Import your Ghostty look** (M): Bring your Ghostty theme, font and
      cursor over in one click.
- [ ] **Leader key** (M): Give alt+u and alt+e back to your shell.
- [ ] **Peek at a tab** (M): See a background tab's screen without switching
      to it.
- [ ] **One-line rows** (S): Fit twice as many tabs in the sidebar.
- [ ] **'New output below' pill** (S): While you read back, a small pill tells
      you the agent kept going.

### Not decided yet

- Send a prompt to several tabs: Run /compact on every idle agent, or git pull
  in every worktree, safely.
- Copy from programs (OSC 52): Copy commands inside codex, nvim or tmux-aware
  tools reach your clipboard.
- Jump between turns and prompts: Jump back to where the agent's last turn
  began, or to the previous shell prompt.
- Open scrollback in your editor: Search or save a tab's whole output with
  less or your editor.
- Follow the shell's cd: A shell tab's path and branch update when you cd
  somewhere else.
- Show where a link goes: See the real URL behind a link before you click it.
- Images and multi-part emoji: fastfetch logos and image previews show as
  images, and flags or skin tones as one emoji.
- Escape sequence inspector: A debug panel that shows why a tab's status is
  stuck.
- Minimum contrast: Claude's dim gray and diff colors stay readable on every
  theme.
- Follow the system's dark or light mode: kennel and the agents inside it
  switch with your desktop.
- Ghostty-like text and window: Text looks as crisp as in Ghostty, including
  Claude's boxes and spinners, with an optional see-through window.
- Sleep tabs when memory runs low: When your machine is short on memory, idle
  tabs go to sleep before things freeze.
- Agents survive a kennel crash or upgrade: Updating or crashing kennel no
  longer kills agents in the middle of their work.
- Processes of a tab: See what a tab is running and stop one runaway process
  without killing the agent.
- kennel-desktop status and next: Show '2 waiting' in waybar, or jump to the
  waiting tab from a compositor key.
- Send to a tab from scripts: Scripts can type into a tab or read its screen.
- Run a command on news: Get a phone push with ntfy when an agent waits, using
  your own command.
- Scheduled prompts: Start an agent with a prompt at a set time.
- Agents that drive other tabs: A lead agent starts workers in other tabs and
  waits for them.
- Phone companion: Check and answer agents from your phone.
- Tabs on another machine: A folder whose tabs run on a server and resume by
  session id.
- Two tabs side by side: Watch an agent and its dev server at the same time.
- Browser use: An agent can open, see and click the web app it is building.
  Ways in, smallest first: show a tab's dev server URL on its row and open
  it in your browser; start a tab with a browser MCP server (Chrome
  DevTools or Playwright) passed on the command line (`claude --mcp-config`,
  `codex -c mcp_servers...`), so nothing is written to `~/.claude` or
  `~/.codex`; or a browser pane inside kennel, the costliest, since GPUI has
  no web view.

### Decided against for now

- Status labels: Mark tabs as todo, in progress, in review or done, and
  group by that. A task board is not what kennel is.
- Done shelf: Move finished work out of the way without closing it. Sleep
  and pins cover it.
- One task, several agents: Send the same task to claude and codex, or two
  models, in separate worktrees and compare. That is an orchestrator.
- Command palette: Find any action by typing, with its key shown next to
  it. The key sheet (alt+/) already finds and runs any action.
- Comment on diff lines: Leave comments on lines of the diff and send them to
  the agent as one prompt.
- Export a session to Markdown: Save a readable you-and-agent transcript to
  share with a teammate.
- Shell command finished: A shell tab tells you when a long build or test run
  ends.
- PR and CI state on rows: See a branch's PR number and whether its checks
  passed.
- Push and open a PR: Open a pull request for a worktree's branch from the tab
  menu.
- Transcript age and disk use: Know that Claude is about to clean up an old
  session before it is gone, and see what takes disk space.
- Review a tab's changes: See what the agent changed without leaving kennel.
- Warn when two agents share a checkout: Know when two awake agents are
  editing the same working tree.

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
