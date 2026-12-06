# Changelog

Every change you can see or feel in Kennel, newest first. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow
[Semantic Versioning](https://semver.org/).

## Unreleased

### Changed

- The Mac download and the Homebrew cask no longer ask you to clear the quarantine mark, since
  Kennel.app is signed with a Developer ID and notarized.

## 0.2.0 - 2026-12-06

### Added

- A program in a shell tab can tell Kennel how to bring it back (OSC 7577, the Program Resume
  Protocol): Kennel gives each shell tab a secret token to sign the report
  with, keeps the command with the tab, and starts it again once the next time it starts that
  tab, in the folder the program named (else the one it was in), then gives you your shell.
  Only Neovim, Vim, Helix, lazygit, htop, btop, pi, opencode, crush, Gemini, Codex and Claude
  start this way, and only as the program itself or with the one way each picks up where it
  was (`nvim -S file`, `claude --resume id`, `codex resume id`); a program by its path starts
  only if that is the one on your PATH or in a system folder. Settings › Terminal › “Bring
  back programs that say how to resume” turns it off. Not on Windows yet, where Kennel keeps
  nothing.
- A tab whose program says why it waits on you (OSC 7501), such as Claude Code asking for
  permission, says it in its status tooltip: “Waiting for permission: Approve edit to main.rs”.

- A Mac build made with `desktop/packaging/macos/build.sh` is signed with the Developer ID
  certificate in your keychain, if it has one, under the hardened runtime, so macOS keeps
  the permissions it gave Kennel when you build it again. Without one it is signed ad hoc,
  as before, and `KENNEL_SIGN_IDENTITY=-` asks for that.

- The sidebar's tabs carry roles, names and status for screen readers: a tree named “Tabs”
  of folders and tabs, the open tab selected, each tab saying its status after its name,
  such as “Waiting on you, 3 minutes” or “Finished, not seen yet”, and each folder how many
  tabs it holds and whether it is open. The sessions under Elsewhere are a list of their
  own. This has not been tried with a screen reader yet.
- With the sidebar hidden, the show sidebar button carries a small dot in the waiting color
  while any tab waits on you, and its name says how many.
- `⌃⌘B` moves the keys to the window's buttons on a Mac, beside `⌘F6`, which needs `fn` on
  a laptop. All Keys lists both.

- Screen readers hear toasts as they show (an error at once), and a tab that starts waiting
  on you, finishes or stops on an error while you are in the window, when no notification
  went for it. The same news from a tab is said once until you look at it or a few seconds
  pass, as a notification is. Not tried with VoiceOver, Orca or Narrator yet.

- Every tab shows the logo of what it runs, before its name: Claude's orange starburst,
  Codex's cloud, Gemini's spark and the logos of 26 more agents Kennel knows, in their own
  colors, or in the theme's text color for the ones that are black or white. A shell shows a
  terminal. They sit before the name in the sidebar, the pane header and the quick
  switcher, and beside sessions in the picker, the library and the new tab dialog.

- More ways to install Kennel, each tried in CI against the published release:
  Homebrew on macOS (`brew install --cask xevrion/tap/kennel`) and on Linux
  (`brew install --formula xevrion/tap/kennel`), Scoop
  (from the `xevrion/scoop-bucket` bucket), Nix on NixOS (`nix run github:xevrion/kennel`),
  and an AppImage for any Linux distro (`kennel-<version>-linux-x86_64.AppImage`): make it
  executable and run it, nothing to install. They all carry the same build as the release
  files.
- “Done” and “Needs You” beside the sound switch in Settings › Notifications play the two
  sounds, so you can hear them before you turn them on.
- “Settings…” in the tray's menu (the menu bar's on a Mac), just above quitting, opens
  Kennel on its settings.
- A split with more panes than the window has room for says “+2 Hidden” in the focused
  pane's header, and a click on it brings the next hidden pane in.
- Waking a sleeping Claude or Codex tab, “Continue Them” for turns cut off, and the tab
  Kennel opens on when it starts first check that no other program has the session open,
  such as a terminal where you resumed it or an old program left after a crash. The tab says
  “Starting” while Kennel looks. If something may have the session, Kennel asks before it
  starts the tab, once for all the tabs you wake together, and names the program to quit.
  A Claude you started in another Kennel tab counts too, and that tab shows instead. Kennel's
  Codex usage reading never triggers the question, and neither does a tab's program that is
  still exiting after a quick sleep. Tabs with nothing else on their session start right
  away. A Claude in the session's folder that resumed it but has written nothing since the
  tab ran isn't noticed yet.
- “Open When It Quits” in the question a session open in another terminal asks: Kennel
  opens the session in a tab the moment that Claude or Codex quits, or starts the closed tab
  put back asleep with it, and a toast names the process it waits for, with Cancel. While
  you type in Kennel or a dialog is open it offers the session in a toast instead, and with
  the window closed it opens when the window comes back. Nothing is kept: quitting Kennel
  drops the wait.
- Screen readers can read the terminal: it is a terminal named by its tab and what it runs
  (“api, Claude”), with the rows on screen as its text, line by line, and the caret at the
  cursor when the program shows one (Claude hides it and draws its own, so a Claude tab has no
  caret yet). It is read again only when the screen changes, at most about three times a
  second, and never while no screen reader is connected. A question reads its title, then
  what saying yes does, and a dialog's line under its title can be reached too. Not tried
  with VoiceOver, Orca or Narrator yet.

### Changed

- A new install's tab rows have two lines: under the name, the branch when it isn't main or
  master, else the folder the tab works in, or its whole path from home when the folder's
  name only repeats the sidebar folder's. A `desktop.json` that already says `two_line_rows`
  keeps what it says, so rows stay one line until Settings › Tabs › “Show a second line on
  tab rows” turns them to two.
- A one-line row no longer ends in a dot when its folder has uncommitted changes, which sat
  at the end of nearly every row and read as the tab being asleep. The count stays on the
  second line where it fits, and with one line Git isn't run for it.
- The pane header no longer shows the tab's memory beside its status; the path's tooltip
  says it, as it did for less than 1 GB.
- Folder headers in the sidebar are a step bolder and in the full text color even when all
  their tabs sleep, with a little more room above one that follows a tab, so a long list of
  folders scans by its headers. Folders in a run stay close.
- A tab name cut short in the sidebar shows the folder the tab works in under the whole
  name in its tooltip.
- Each segmented choice is one `Tab` stop instead of one per segment, in settings, the
  sidebar's workspaces, the library, the usage days and the new tab dialog's run choice: `Left`
  and `Right` move along it, `Home` and `End` go to its ends, and `Space` or `Enter` picks.
- Where the accent is close to the amber that means a tab is waiting on you, as Kennel's own
  accent and the Yellow accent are, an on switch and a ticked checkbox are in the text color
  instead. Other accents keep the accent.
- The keyboard's ring goes round the outside of an on switch, so it stands out from the
  track, whatever its color.
- The row the keys are on in the workspaces list, the account list and pop-up lists is lifted
  in the list's own fill instead of a solid slab of the accent.
- Gruvbox Dark's working spinner is the theme's own blue, a teal, no longer the orange
  accent that sat 25 degrees from its yellow waiting mark. Any theme or accent within 40
  degrees of hue of waiting does the same.
- The open tab's row in a light theme is a quieter lift, as quiet as in the dark ones; it
  was a heavy grey slab.
- Words are easier to read in every theme: the names of tabs that are asleep (in the sidebar
  and the quick switcher, also on the row under the pointer), the hints in empty fields like
  “Jump to a tab”, the open row's second line and the amber, green and accent words on the
  sidebar all read at 4.5:1 or more.
- An asleep tab's name stays a clear step dimmer than an awake one's, and typed text a
  step stronger than a field's hint, in every theme. Where a light theme's text had no room
  for that (Ayu Light, Solarized Light, Everforest Light and others), its text is a little
  darker.
- The edge round picked tabs and the terminal's cursor stand out at 3:1 or more in every
  theme. The cursor was faint in Kennel Light, Catppuccin Latte and Ayu Light.
- Every tab shows its agent's logo before its name, even when all your tabs run the same
  agent. The quick switcher, the picker and the library show the logo on every row too.
- A limit stop on a row's end is an amber pill, like the waiting time and “Braked”, so every
  stop that waits on you looks the same.
- With two lines per row, when every tab of a folder is on a branch, the one most of them
  share is no longer repeated on rows that have more to say on that line; a tab on another
  branch still says its own. Beside a tab on main every tab still names its branch.
- The inbox button in the sidebar header turns amber only while something in it waits on
  you, failed, was cut off when Kennel last stopped or was stopped by its brake; finishes
  leave it quiet. In the inbox a finished turn has the sidebar's blue dot, not a green
  check.
- While the window has no tabs, Elsewhere leaves out the sessions the welcome already lists
  under Recent.
- An asleep or exited tab offers Wake once, in the bar or card at the foot of its pane: the
  pane header no longer has a second wake button. The wake key still works.
- The card for an exited or failed tab is the state bar grown upward: it sits on the bar's
  foot, as wide as the bar, says what happened and the last output, and keeps its buttons on
  the right where the bar's are. It no longer repeats the program, folder and note the pane
  header shows.
- The layout map in a split's pane headers marks the pane with the keys in the text color
  instead of the accent color, which in Kennel's own themes is the orange of a tab waiting
  on you.
- `Ctrl+F6` (`⌃⌘B` or `⌘F6` on a Mac) lands on the newest toast's first button while one
  is up, so its Undo or Copy can be reached before it goes; pressed again it goes on to the
  window's buttons, and once more back to the terminal. A toast that would go while the
  keys are on the window's buttons, or while a screen reader is on, stays as long again
  first.

- A toast's button, like “Wake Them” or “Undo”, has a quiet fill at rest, so it reads as a
  button and not as more of the toast's words.

- The app is named Kennel where the system shows it: the Mac app is Kennel.app, with Kennel
  in its app menu, notifications and Force Quit, Linux app menus list Kennel, and Windows'
  Start menu, Task Manager, Scoop and winget say Kennel. Installing over kennel.app, with
  the one-line install or Homebrew, replaces it, and the Windows install replaces the old
  kennel.lnk in the Start menu, so one copy is left. The bundle id, the command names and your
  tabs and settings stay as they were.
- On Linux and Windows keys read as those systems write them: Alt+Shift+K, Ctrl+Esc and
  Super+K (Win+K on Windows), on keycaps, in tooltips and in the key sheet. keys.json is
  written as before, lowercase. On a Mac a named key after the glyphs takes a capital too
  (⇧⌘ Down).
- Kennel's name takes a capital in the main window's title, the menus, the tray's menu,
  notifications, the sidebar and what `kennel-desktop --help`, `why` and `quit` print, and
  agents are named as their vendors write them ("Claude finished", "OpenCode is waiting on
  you"). Menus use Title Case ("Quit Kennel"), and so do the mini window's hide button and the
  buttons of the dialog that moves folders ("Move Folder"). What `--json` prints, the words `open`
  takes and everything Kennel stores are as before.
- The session picker, the library, the tab switcher, the new tab dialog and the other dialogs
  write buttons, headings and dialog titles in Title Case ("Close Tab", "Open Anyway", "Pick
  Up Where You Left Off"), say Kennel with a capital, and name agents as their vendors write
  them ("Codex has it open now", GitHub Copilot CLI under "More Agents"). Messages of two
  sentences end with a period.
- Settings, the key sheet, the welcome and getting started follow one style: buttons, titles
  and the key sheet's commands in Title Case ("Add Account…", "Reopen Closed Tab"), the rest
  as sentences that end in a period when there are two or more, Kennel with a capital, and
  agents named as their makers write them ("Gemini CLI" in Settings › Agents, "OpenCode" in
  "New tabs run"). Theme names read "Kennel Dark" and "Kennel Light", and time choices in
  settings read 15m, 1h and 4h.
- Notifications, toasts, the inbox and the usage popover name agents as their makers
  write them ("Claude finished", "OpenCode is waiting on you") and Kennel with a capital,
  say how long in words ("Claude has waited 20 minutes", "Resets in 2 hours 10 minutes",
  "Updated 3 minutes ago") and end every sentence of a longer message with a period.
  Toast buttons read in Title Case ("Open Inbox", "Sleep It", "Continue Them"), and so
  do "Mark All Read" and the usage popover's "Last 7 Days", which lost its "…" since it
  only opens a view. Tight places keep the short form: the meter's own windows ("2h",
  "45m"), an account's row in Settings › Accounts ("20m ago") and the state column of
  `kennel-desktop tabs` ("waiting 4m"), while `kennel-desktop waiting` says "for 4
  minutes".
- The pane, the timeline, races, who wrote this, commit by session, workspaces and
  accounts write Kennel with a capital and agents by their own names (Claude, Codex,
  OpenCode), give their buttons and titles Title Case ("Restore 3 Files", "Keep This One…"),
  end text of two or more sentences with a period, and show Enter and Esc as your system
  writes them. `kennel-desktop why`, `log` and `commits`, and the editor hover, say Claude
  and Codex too; `why --json` is unchanged.
- The READMEs, the website and llms.txt write Kennel with a capital, agents by their vendors'
  names (Claude Code, Codex CLI, GitHub Copilot CLI), keys as each system shows them
  (Ctrl+Shift+K, ⌘P) and buttons and menus in Title Case. Commands, paths and keys.json
  examples are written as you type them. Software centers list the app as Kennel.
- A tab's menu and its submenus, the folder menu, the sidebar's + menu and the account menu
  use Title Case too ("Set a Brake", "Stop at 20% of My Weekly Window", "Undo Changes…",
  "Close Tab"), while the lines that only say where things stand stay sentences ("Brakes show
  once this account's limits are known"). A snooze reads "Snooze for 30 Minutes".
- The last buttons still in sentence case are in Title Case too: the icon buttons' names
  and tooltips ("Close Tab" on a tab row, "Close Pane", "Copy Path", "Hide Sidebar", "Your
  Sessions", "Got It") and the library's day choices ("7 Days"). A folder made by "Move to a
  New Folder…" is named "New Folder"; folders you already have keep their names.
- Tabs you pick to act on together are marked in a quiet grey with an edge in Kennel's own
  themes, so orange is left to the tab waiting on you.
- In light themes the dim behind a dialog or a palette is lighter, so the window behind stays
  clean instead of going muddy grey, and the dialog's shadow lifts it off the page.
- The chosen choice in a segmented control (Settings, the new tab dialog) has a crisp edge, so
  it shows at a glance in light themes and in Nord, where it had nearly melted into its groove.
- The “Kennel Light” theme wears Kennel's orange, darkened to read on its pale panes, where it was violet:
  for the tab waiting on you, focus and the main button, as in the dark. Work going on spins
  in the ink, as it does in lamplight in the dark, and selected terminal text is grey, even
  with an accent of your own, which used to tint it.
  Catppuccin Latte keeps the violet for anyone who liked it.
- Undo is off on a new install, so an agent tab starts at once instead of waiting for a
  copy of its folder. Turn it on in Settings › Undo, or with “Turn On Undo” in a tab's
  timeline. A Kennel that already had undo on keeps it on.
- When desktop.json can't be read, the warning says plainly that undo is off and keeps no
  copies until the file is fixed or you turn it on again.
- Getting Started ends at “All set” once its five daily keys are ticked, instead of going
  on to undo, who wrote a line and the brake, and the “Kennel kept a copy” tip is gone. A
  list an older Kennel left on those three is done.
- The getting started list waits for your first tab, so the welcome is the one place that
  says how to start.
- The tray's menu says “2 more in Kennel” for the tabs it has no room for, in place of
  “… 2 more”, and its tooltip leads with the count atop the sidebar (“Kennel · 2 waiting”,
  “Kennel · 1 working”), snoozed tabs counted as waiting there too.
- A tab that finished a turn you haven't seen has a bigger dot in its own blue, apart from
  the working spinner and the amber of waiting, and a turn that ends in the open tab while
  you're in another app gets the dot too, until you come back to Kennel.
- Two sounds instead of the alert beep, Kennel's own and the same on Linux, macOS and
  Windows: three rising marimba notes when a turn finishes where you weren't looking, and
  two when a tab needs you, even in another pane. Where Kennel's sound can't play, the
  system's own plays instead. The sound is on for new installs; if you had it off, it stays
  off until you turn on “Play a sound when a tab finishes or needs you” in Settings ›
  Background.
- A Claude or Codex turn that ends on an error tells you it stopped on an error and waits on
  you, with the needs-you sound, and one you stop with esc no longer says it finished.
- The usage meter and popover say which agent, account and plan each limit belongs to: the
  meter reads “✳ Claude  5h 42%  Week 53%” (with the account after a “·” when the agent has
  more than one), every popover section names its account (“Claude · default”) with its plan
  as a tag for Claude as well as Codex, and the rows read “5-hour” and “Weekly”. The
  meter's thin bars and its tooltip's reset times moved into the popover, which has them for
  every account.
- The usage meter shows a line for each agent Kennel has figures for, so Claude and Codex
  sit one above the other (the open tab's account first, at most two lines; the popover lists
  every account). On a narrow sidebar a line names only the account after the agent's mark.
  Every popover section says when its figures came and from where (“Updated 3 minutes
  ago from a Claude tab”), an account with no figures yet says why (Codex not answering
  too), and with tabs on more than
  one account each tab in the list names its account.
- The sidebar's header holds the count, + and hide sidebar: the inbox button shows only
  while something is new, and New folder moved into the menu a right click on + opens (its
  key works as before, and +'s tooltip says so).
- The keys button left the sidebar's foot; All Keys is still on its key (`Alt+/`, `⌘/`
  on a Mac, `F1` on Windows), in the Help menu on a Mac, and every key is in Settings › Keys.
- Selecting tabs no longer hides how many wait on you: “3 selected” is a small badge beside
  “1 waiting”, and a click on it clears the selection.
- The inbox has a footer only when there is something in it to say, and “3 new · 2 earlier”
  only when it lists both.
- The highlighted row in the inbox is lifted like every other list's, so its mark keeps the
  color that says what happened.
- The library's detail leaves out “Files changed” and “Commands” for a session that
  changed no files or ran no commands, instead of printing “None” under them, and its
  turns sit on the line under the title, after the folder.
- The library's “Copy” group of Answer, Id and Path folded into a ··· menu at the end of
  the selected session's title, with “Copy Last Answer”, “Copy Session ID” and “Copy
  Transcript Path” and their keys.
- The library with no sessions yet is one icon, one line and a “New Tab” button, without the
  views and agent filters it showed before, and a library page with nothing listed no longer
  draws an empty foot.
- The library's usage view with no token counts shows a chart icon instead of the inbox's,
  and says only that there are none: the note that the figures are estimated stays over
  the list.
- The usage popover's bars stay grey until a limit is 80% used, then turn amber, and red
  from 95%, the way the meter's figures do, so orange no longer shows on a limit with room.
  Figures over 30 minutes old draw their bars a fainter grey still, so new and old stay apart.
- The usage popover's foot is one line, Refresh and Last 7 Days: Kennel's memory left it
  (Settings › About shows it, with each tab's), and so did Sleep idle, which keeps its key and
  its menu entry.
- A toast's button ends at its edge, and its close button is a round badge on its top left
  corner that shows under the pointer, so nothing on the toast moves or leaves a gap for it.
- The toast offering to continue a turn cut off when Kennel stopped has the amber alert, as
  its row in the inbox does, in place of the inbox tray, and for one tab leads with the tab's
  name: “release notes 0.4”, then “Cut off while running cargo test when Kennel stopped”.
- Toasts that open the inbox, like the “While you were away” summary, say “Open Inbox” on
  their button instead of “Open”.
- Closing a tab whose agent is working, or waiting on you mid-turn, says first that closing
  stops this turn.
- Opening a session something else may still have open asks in one short sentence where it
  runs and as which process, and “Open Anyway” is a plain button rather than a red one;
  why Kennel can't be sure, and what two programs on one session risk, are in its tooltip.
  “Fork Anyway” is the main button too, since forking only reads the original. A long
  session or tab name in a dialog's title ends on a whole word.
- The sidebar's “Elsewhere” header looks like a folder's, with its count as a plain figure.
- The new tab dialog shows “In a new worktree” only for a folder in a Git checkout, and keeps
  “Race the task across agents” under “More Options” there, instead of greying both out
  elsewhere, and in a submodule a line says why neither is there; `Alt+B` and `Alt+R` work as
  before. The line saying Claude and Codex wake into their exact session is gone, since every
  such tab does; a shell or an agent that wakes another way still says how.
- Settings rows no longer carry an icon in a tile, and section headings no tile of their
  own: the page reads by its words. Agents and accounts keep their marks.
- The (i) marks beside settings are gone: what they said that matters is in each row's line
  now, and the settings search still finds a row by it.
- In settings, a line under the header appears once the page scrolls under it, and a
  section picked in the nav lands with its title at the same height as the first one's.
- The settings header no longer says “Settings” beside a gear: once a section's own title
  scrolls up under it, the header names that section, in line with the page.
- The settings header's “Done” sits on the right edge of the page's column, in line with
  the buttons and switches on the cards, instead of out at the window's edge. Where Kennel
  draws the window's buttons on the right, a narrow window moves it in just far enough to
  clear them.
- “New tabs run” in settings is a pop-up list with each choice's logo once you have an agent
  of your own beside Claude, Codex and a shell, instead of a row of segments that wrapped
  onto a second line.
- The theme you picked is the first card in its gallery when settings opens, and it wears a
  ring in the muted text color and a check instead of two orange marks, so orange on the page
  is the keyboard's ring alone. Picking another theme moves no card until you open settings
  again.
- Saved prompts and sets in settings start at the card's left edge, where the rows above them
  start their words or their mark, instead of 16 px further in, and Settings › Accounts says
  what an account is over its card instead of in a row titled “Accounts” under the heading
  “Accounts”.
- A theme's heading in settings names the theme alone. Who made it and its license are on
  its card's tooltip, and under About › Themes for the two in use.
- Settings lines that named a key first now end with it (“The tab you're on always shows.
  ⇧⌘H hides or shows them.”), and Getting Started has a switch like the rows around it in
  place of a Hide button.
- In Settings › Keys a key's caps reach the row's end: the reset button takes room only on
  a key you changed.
- The key sheet (All Keys) leads with the daily keys: new, switch, sleep and wake, then
  sessions and the inbox. Worktrees, races, who wrote a line and undo have a group of their
  own further down, the “There, …” lines sit in under the line they go on from, and on a
  Mac every key reads the Mac way (⇧↩, not shift+enter). Settings › Keys lists who wrote a
  line beside undo.
- On a Mac the settings row for Kennel's icon says “Show Kennel in the menu bar”, where it
  is, instead of the tray.
- Settings regroup their rows: Terminal holds what the terminal does with keys, links,
  files and copies (option as meta, plain clicks, the editor, programs' copies), and
  Background is now two sections, Notifications and Usage, the brakes under Usage.
- Settings › Agents lists your agents and one “Add Agent…” button, whose list holds the
  presets you haven't added, each with its logo, and your own command, in place of a wall of 30 preset chips.
- A tab waiting on you keeps its amber ring and “Waiting 3m” pill, but its row is no longer
  washed in amber, which read as a second selection. With two lines per row the pill sits at
  the end of the name's line, where pointing at the row swaps in its buttons.
- A tab stopped by the usage limit says “Limit” at the end of its row in amber, and “Resumes
  8:42pm” in the accent once Kennel will continue it (in the text color where the accent is
  Kennel's orange, which means a tab waits on you), in the same type as the row's timer
  instead of grey monospace. “Queued”, “Braked”, the 5-hour share and a dev server's port match.
- A tab on screen in a split no longer repeats the layout's little map on its sidebar row: its
  quieter fill says it is on screen, and the map in its pane header says where.
- Dragging tabs in the sidebar no longer lights up in Kennel's orange, which means a tab
  waits on you: the line where they will land takes the color that marks where you are (the
  text color where the accent is that orange), the counts on the dragged card and on the
  folder they go into sit on quiet badges, and that folder is tinted as picked tabs are.
- A tab row's second line reads at a glance: a note, else the branch when it isn't main or
  master, else the folder the tab works in, in the interface's font instead of a shortened
  monospace path like `~/c/w/packages/charts`. It says nothing when the folder only repeats
  the name of the sidebar folder the tab sits in, and its tooltip has the whole path.
- The picker and the quick switcher mark the row enter takes with the same quiet grey lift
  as the rest of Kennel, not a solid orange or violet slab, so its marks, logos, tags and
  matched letters keep their own colors on it.
- The quick switcher's rows read like the sidebar's: no ring on every sleeping tab, a
  sleeping tab's name dimmed instead, the unseen dot where the sidebar has it, and the
  agent's logo before the name.
- The picker's foot no longer repeats the Titles/Inside chip as a “Search Inside” button: it
  shows the count and the keys for what the list does (enter opens, tab flips to Inside or
  Titles, and the library's key), each one a button too.
- The picker's preview has one copy button, an icon that copies the agent's last answer.
  Copying the session's id or its transcript's path stays on their keys (see the key sheet).
- A session that is open in a tab says “In a tab” in the picker and the library, in one quiet
  tag, where a ring and “Open” read as asleep and open at once.
- A title search in the picker that finds nothing says “No title or folder has …”, as the
  library does, instead of claiming no session mentions it, and its foot says “0 sessions”.
- Searching inside sessions shows the next place the word was said rather than the first
  prompt, which is usually the title already above it; a word said only in the title is
  marked in the title, with no second line repeating it.
- A tab the quick switcher found by its path shows that path, with the letters found in bold,
  so the row says why it is listed.
- Menus, the usage popover, the picker, the quick switcher and the inbox share one frame: the
  same corner, edge and shade, a faint line of light along the top in dark themes, and menu
  separators that stop short of the edges. Everything else that floats (tooltips, toasts, the
  find bar, a tab being dragged) gets the same line of light in dark themes. They come in on a short fade, about 140 ms, from
  the side they open from, and close at once; with reduced motion they just appear.
- The pane header fits a long folder by its parts: the whole path, then only the folder it
  ends in, then nothing, instead of cutting it mid-word down to a lone “…”. Its tooltip
  still holds the whole path.
- A tab's note in the pane header sits between muted “·” separators, so it no longer runs
  into the name and the path.
- A sleeping tab's pane header no longer has a status dot hanging after the path: the pane
  under it already says the tab is asleep.
- A tab that is starting says so once, in its pane header where the wake button was (beside
  its name in a pane without the keys, whose buttons wait for the pointer), instead of also
  in the middle of the pane, in a badge over its last screen and beside its path. It keeps
  saying so for as long as that last screen stands in, even once the program has printed.
- “Undo Changes…” in the tab menu shows only where undo keeps copies: not for a shell, and
  not while undo is off. It sits below View now, and alt+shift+u still opens the timeline,
  which still lists and restores the copies kept before undo was turned off.
- The pane header has fewer buttons: Open in editor left it (it stays in the tab menu under
  Working folder and on alt+shift+d), and in a split the panes without the keys show their
  buttons only while the pointer is over their header, without anything moving.
- The pane header measures the tab's name and folder as the font draws them, so a pane in a
  split keeps the path it has room for instead of giving it up early.
- The pane and sidebar headers are 36 px tall instead of 44, so the terminal starts higher,
  and on a Mac the window's buttons sit in their middle.
- A sleeping tab shows its last screen dimmed but readable, with one bar at the foot of the
  pane that says “Asleep”, or why Kennel put it to sleep, and holds Wake and Close Tab, in
  place of a card that repeated the header, and a tab that exited with nothing to show gets
  the bar too.
- A sleeping or exited tab in a pane without the keys shows the same bar as the pane with
  them, with a quieter button, in place of a smaller card of its own.
- The card of a tab that exited or couldn't start leads with what happened (“Exited with
  code 1”), without the tab's name and mark that the header and the sidebar already show.
- Panes without the keys sit under a faint veil that never moves, so the one you type into
  stands out.
- A first launch says how to start once: the welcome no longer has an “All Keys” link (the
  key sheet keeps its key, settings and, on a Mac, the Help menu), and the empty sidebar no
  longer says “No tabs yet”.
- The session picker, the quick switcher, the inbox and the library sit in the middle of the
  panes beside a docked sidebar, and no wider than the panes, so every row of the sidebar
  stays readable while one is open. In a window too narrow for that they keep to its middle.
- The library's group headings (a project, a day) are in the settings' section type, a step
  quieter than the sessions under them, so they read as headings.
- The welcome's recent sessions show their folders in the interface's type, as the picker
  does, and a folder takes the room its title leaves instead of being cut in the middle while
  there is space. No row is highlighted until the arrow keys move into the list; `Enter`
  still reopens the newest, and a screen reader hears so on its row.
- The new tab dialog keeps no empty line under the run choice: the note on what waking does
  grows in for a program that has one and folds away for one that doesn't.
- The find bar's count sits right after the field instead of against the step buttons with a
  gap before it, and the field and its toggles stay put whatever the count says.
- The usage popover rises from the meter at the sidebar's foot whenever the meter shows, also
  when its key or the awake count opens it. Screen readers read it as “Plan Usage”, with each
  limit as a meter with its figure and when it resets.
- In a menu with submenus every line keeps room for the chevron, so the keys line up whether
  or not a chevron follows them. “Save tabs as a set…” joins “Move” in a folder's menu
  instead of a group of its own.

### Fixed

- A tab no longer inherits the resume token (`OSC7577_TOKEN`) of the outer terminal Kennel
  was started from, so a program in it can't sign its reports with another terminal's token.

- A tab's brake offers only the windows its account reports: an account that reports just a
  week gets “Stop at 20% of My Weekly Window” and no 5-hour brake that could never stop the
  tab, one with both gets both, and before Kennel has the account's figures the menu says the
  choices show once its limits are known. A weekly brake stops the tab at its share of the
  week. A brake kept from before on a window the account doesn't report stays as it was, and
  its menu says it can't stop the tab, above the choices that can.
- The line under the pointer or the keys in a menu is lifted in the neutral selected fill,
  as in every other list, instead of a solid slab of the accent, in every theme and with any
  accent.
- A tab dropped beside a pane shows beside it. A split too wide for the window used to show
  only the pane with the keys; now it shows as many panes as have room, 360 px (40 columns)
  each, keeping the tab you dropped, the pane you dropped it on and the one you were in, and
  the drop's preview says how many panes will hide before you let go. A wider window brings
  the rest back.
- Picking Appearance in the settings nav after another section left its title 8 px higher than
  every other section's. Every section's title now lands at one height.
- The keyboard's ring no longer fills a control with a clear face, such as a segment, a ghost
  button, a stepper or an off switch, in the accent, which left its words hard to read in every
  theme. It is an outline just inside the control's edge.
- Kennel follows the system's reduce motion setting: System Settings › Accessibility ›
  Display › “Reduce motion” on a Mac, “Reduce animation” on GNOME or the desktop portal's
  reduced motion setting on other Linux desktops, and “Animation effects” off on Windows.
  The sidebar's slide, the toasts, the segment thumbs and the spinners now hold still with
  it on; until now it was never read. It is read again when it changes (on Windows, when
  Kennel's window comes to the front). Not tried on Windows yet.
- Toasts behind the newest one in the stack no longer let the sidebar show through them:
  each stays opaque and shades a step further back.
- The agent presets match their vendors' docs as of 2026-12-01: Copilot and Grok tabs are
  given a session id and wake into that session (checked against their docs, not yet tried
  with those CLIs), a Vibe tab wakes into its folder's latest session, and Cursor is named
  the legacy Cursor CLI, now part of Grok Build. Agents you already added keep the commands
  they had, except that Copilot and Grok take the session id.
- Opening a Codex session, or waking a Codex tab, no longer asks about Codex's shared server
  (`codex app-server --managed-daemon`, from Codex 0.157), which runs until the account goes
  idle and has a session open only for a Codex that Kennel sees for itself.
- The “3 more ↓” at the foot of a long sidebar no longer draws over a row's name: its words
  sit on a solid band that fades only at its edge, and only the words take a click.
- In a split too wide for the window, the rows of panes hidden for room no longer light up as
  if they were on screen.
- A new zsh tab no longer shows a highlighted “%” above its first prompt. A tab's program
  now starts at the size of the pane it shows in, the first tab after Kennel starts and each
  pane of a split or a race included, instead of at 120 by 40 until its first screen.
- A Claude or Codex tab stops spinning when its turn ends and tells you it finished: newer
  Claude and Codex versions end a turn with “done”, or “error” when it failed, which Kennel
  didn't read as the end, so the tab stayed working and no finished notification came.
- A tab dragged from the sidebar onto the pane showing another tab opens beside it, or in its
  place over its middle, as the preview shows. The press on its row had already put it in that
  pane, so letting go there changed nothing. Now, once the dragged tab is over the panes, the
  tab it replaced shows again until you let go; esc there leaves that tab showing, and carried
  back over the list the dragged tab is open again.
- On Windows, “Undo This Turn” removes the files the turn made again; it had read every file
  as there before the turn began and left them all in place.
- On Windows, `in:~/coding/api` in the session search finds sessions whatever slash their
  folder is written with, and Tab in the new tab dialog's folder ends a completed folder with
  the slash you typed.
- On Windows, undo's warning about a command reaching outside the tab's folder no longer
  counts the temp folder as outside when Windows writes it with a short name.
- On Windows, that warning cuts a long path down to its last two folders, as it does on Linux
  and macOS.
- Keeping a race's lane brings in an edit the lane made in the same second as its last commit,
  which it could leave behind when the edit kept the file's size.
- `kennel-desktop open` and the other commands that ask the running Kennel say it is busy
  answering others when it is, where they could say it didn't answer.
- A turn a forked Claude session carried over counts for the same session in the brake and
  in the usage history whatever order the disk lists their transcripts in.
- Undo's timeline puts each group's count at the right of its list, instead of
  against its heading (“Deleted since3”, “Brought back11”).
- The toast offering to continue tabs a quit cut off mid-turn wraps its words across the
  toast, under its button, instead of a narrow column of a word or two a line.
- With a submenu opened by the keys (the brake's, “Move”, the accounts'), screen readers are
  told of one focused line, the submenu's, instead of that and the line that opened it.
- Codex sessions you archived in Codex are no longer missing: the picker, the library,
  search, `why`, `log`, “Who Wrote This?” and the usage figures read Codex's
  `archived_sessions/` folder too, and mark those sessions “Archived”. Opening one says to
  run `codex unarchive` first, since Codex won't resume an archived session, instead of
  starting a tab that only quits.
- A new Codex tab finds its session again under Codex 0.157 and later, whose shared
  background server writes every rollout: Kennel goes by the tab's folder and start time
  there, and two Codex tabs started together in one folder never take each other's session.
- Messages Codex's agents send each other encrypted are never shown, searched, used as a
  session's title or taken for your prompt. An edit made after one names no prompt, `log`
  says it was asked in a message Codex encrypted, and a sub-agent whose task is encrypted
  isn't credited to the session that started it.
- Sleeping a new Codex tab by hand before Codex says which session it is leaves it running
  and says so, as sleeping idle tabs does; asleep, it would have woken on a new session.
- Opening an old Claude session no longer asks “may have it open” because of a Claude tab of
  Kennel's in the same folder whose status line says it is on another session, as long as
  nothing was typed into that tab since.
- Opening a session you just quit in another terminal opens it, where Kennel asked whenever a
  session was written in the last 2 minutes even though no program had it open.
- A sleeping tab whose folder was deleted says “Folder missing” on its card, with how to bring
  it back, instead of a normal Wake button that only then failed.
- The new tab dialog's “More Agents” row shows no “0” when no other agent is installed.
- A tab that is only starting no longer counts as working at the top of the sidebar.
- The “N more” cue at the foot or top of a long sidebar counts the rows it covers too, sits
  centered over a fade (“2 more ↓”) instead of looking like a folded folder, turns amber
  with a ring when a tab out of sight waits on you, and lights under the pointer either way.
- The ⎿ Claude hangs under every tool call draws as a bracket joining the line above, as
  heavy as the text around it, instead of a small “L” sitting on the line. The scan lines
  ⎺ ⎻ ⎼ ⎽ and the corner ⎾ draw the same way.
- With nothing typed, the find bar's field runs up to the arrows, instead of stopping
  short of a gap kept for the count. Once you type, the field keeps one width, so new
  output, stepping and the case and regex toggles never move it.

## 0.1.0 - 2026-11-28

The first release: a desktop app that keeps every coding agent you run in one window, as a
sidebar of named tabs, each running the real `claude`, `codex`, your shell or another agent
CLI. Everything below is new. The [full guide](desktop/README.md) says how each part works and
what it leaves out.

Keys here are the Linux ones. On a Mac kennel uses `cmd` keys, and on Windows it stays off
`alt`, which programs in the background take there; the most used are in [Keys](#keys-and-the-keyboard) below,
and every one, on every system, is in All keys in the app (`alt+/`, `cmd+/` on a Mac, `f1` on
Windows) and in the guide's [table of keys](desktop/README.md#your-own-keys). "In testing"
means built and covered by automated tests, but not yet used by a person on a real screen, or
on that system.

### Tabs and sessions

- A sidebar of named tabs, each running the real `claude`, `codex`, your shell or any other
  agent CLI, exactly as it ships. Quit, reboot or crash, and every tab comes back asleep with
  its name and folder; only the one you were on wakes. `tabs.json` is written whole on every
  change, so a crash never leaves a half-written tab list.
- claude and codex tabs resume their exact session (`claude --resume <id>`,
  `codex resume <id>`). qwen, pi and goose tabs are given a session id when they start and
  resume it by the flags their docs give (checked against their docs, not tried with those
  CLIs). The other agents continue their latest session in the folder, where their CLI has a
  flag for it, or start fresh. An agent of your own whose CLI takes an id can do the same, with
  `command_with_id` and `resume_with_id` in `agents.json`.
- If you ran `/clear`, kennel follows Claude's own pointer to the newest session, and
  "Session" in a claude tab's menu lists the sessions from before each `/clear` to resume or
  fork. A new codex tab learns its session once codex starts working, from the rollout its
  own codex holds open (on macOS; in testing on Linux), and follows codex's `/new` and
  `/resume`; on Windows, and wherever open files can't be read, only when no other session
  that began in its folder since could be it.
- `alt+g` opens any Claude or Codex session on disk, started from any terminal on any date,
  with the highlighted session's first prompt and last messages under the list. `tab` in
  there searches inside every session (what you said and what the agent answered, not tool
  output) and what your tabs printed, a dev server's error or a test run, listed first;
  `enter` goes to that tab with its find bar on the line. The search keeps 256 MB of text at
  most, newest sessions first, and says when it searched only the newest.
- Filter words in the picker's and the library's search: `agent:codex`, `in:api`,
  `acct:work`, `since:2d`, `live`, `cut` (cut off mid-turn) and `file:src/auth.rs` (the
  sessions that edited that file). Each shows as a chip under the field; a word kennel can't
  read shows as a warning chip and filters nothing.
- The session library (`alt+shift+g`): every Claude and Codex session by project, by day or by
  what it used, with what the selected one did (its first prompt, where it stopped, the
  files it changed, the commands it ran), "Continued from" and "Continued in" links across a
  `/clear`, and once a day an offer to pick up yesterday's sessions that no tab has.
- In the picker and the library, `alt+shift+b` forks a claude session into a new tab,
  `alt+shift+c` copies its id and `alt+shift+p` its transcript's path.
- "Continue in…" (`alt+shift+n`) opens a session in the other agent (codex for a claude
  session, claude for a codex one) or on another account, in the same folder, with its task
  written for you to read and edit first: what was asked first and last, the last answer, the
  files it edited most, its last commands, the branch and the transcript's path, in at most
  1,500 characters. Keys, tokens and passwords are masked in that text only, not in the
  transcript it names, which the new agent can read. Tested without a screen; a real codex
  reading a claude transcript has not been tried.
- Sessions running outside kennel: a claude or codex session written to in another terminal
  in the last 10 minutes shows dimmed under "Elsewhere" at the foot of the sidebar, and a
  click opens it on its exact session. Before opening any session no tab has (from the
  picker, the library, "Who wrote this?", `why --open` or a reopened tab), kennel looks through
  the running programs and asks first when another claude or codex may have it open (not yet
  tried on a real screen). Settings › Tabs › "Show sessions running elsewhere" turns
  the group off.
- Closing a tab never deletes anything; transcripts belong to Claude and Codex.
  `ctrl+shift+t` reopens the tab you closed last into the same session, and the picker lists
  the last 20 under "Recently closed".
- The quick switcher (`ctrl+shift+k`) lists awake tabs first, waiting on you and then working,
  from every workspace, and opens on the tab you were on before, so `ctrl+shift+k` then
  `enter` flips between two tabs.
- Tabs sleep: an idle tab can stop its process, use no memory, and wake into the same session
  when you press `enter`. Idle tabs can sleep on their own after 15 minutes, 1 hour or 4 hours,
  and `alt+shift+z` sleeps every idle tab now and says how much it freed. kennel never sleeps
  the tab you're on, one working, waiting on you or running a build, one on screen in a split,
  or one armed to continue at its limit's reset.
- When the computer runs short of memory, kennel puts idle tabs that wake into their exact
  session to sleep, the one idle longest first, about 10 seconds apart, and one toast names
  them with a button to wake them (on a Mac also the moment macOS says memory pressure is
  critical). Never a shell, a tab with text you typed and haven't sent, or an agent that
  can't resume its own session by id. On by
  default; Settings › Tabs turns it off.
- A tab whose programs use more than 4 GB, or average 80% of a core for 5 minutes while idle,
  gets its figure in the warning color, one toast and one notification; kennel never stops it
  by itself. The limit is 2, 8 or 16 GB, or off, in Settings › Tabs.
- A sleeping tab's card shows its last screen, dimmed. Waking it keeps that screen in the pane
  with a "Starting" badge until the agent has drawn (2.5 s at most), then the live terminal
  fades in; a key pressed then isn't sent, so it can't answer the old screen.
- Shell tabs named by what runs, in testing: a shell tab you haven't named shows the command
  running in it ("bun run dev", "cargo test") and goes back to its folder's name at the prompt.
  A name you gave it always wins. Not tried on Windows.
- Folders with their own environment, nested anywhere in the sidebar, with drag to reorder,
  fold and unfold. "Delete folder, keep its tabs" keeps what it held, and the toast's Undo
  brings it back.
- Project sets: "Save tabs as a set…" in a folder's menu keeps what each tab runs, its name,
  note, brake and pin, and the folder's environment in `sets.json`; the new tab dialog opens a
  set again in a new folder, optionally in a new worktree, each tab on a new session.
- Select several tabs with `ctrl+click` (`⌘-click` on a Mac) and `shift+click`, then drag,
  sleep, wake, close or move them together.
- Each tab's git branch, and new tabs in a fresh git worktree from the new tab dialog
  (`alt+n`, then `alt+b`).
- Any agent CLI as a tab: the new tab dialog offers each of the 30 agent CLIs kennel knows
  that is on your PATH (opencode, gemini, grok, cursor, copilot, kimi, amp, droid, aider, crush
  and more), with claude, codex, a shell and your last agent in one row (`ctrl+1` to
  `ctrl+4`) and the rest under "More agents" (`alt+m`). Or add your own in Settings › Agents.
- `kennel-desktop open DIR` adds a tab from any terminal: `--claude`, `--codex`, `--shell` or
  `--agent NAME` picks what it runs, `--folder NAME` its sidebar folder and `--task "..."` its
  first message, for your own scripts, editor tasks and Git hooks. A kennel a Git hook starts
  keeps the variables git sets for hooks out of its tabs.
- A first run that shows you around: a welcome that counts the Claude and Codex sessions
  kennel found and reopens the newest with `enter`, a getting started list that ticks off the
  basic keys and then undo, who wrote a line and the brake, and one-time tips. Settings ›
  Tabs turns the tips off.

### Knowing which agent needs you

- A claude or codex tab's status (working, waiting on you, finished) comes from what those two
  CLIs report themselves, with no hooks. Every tab also shows when its program exited ("Exited
  with code N" for one that crashed) or couldn't start.
- Other agent tabs get the same states from the program's bell, the desktop notifications it
  asks for (OSC 9, 777 or 99) and whether its output keeps coming like a spinner's, never the
  words on screen; hover the mark to see which ("from its bell"). A question asked without a
  bell shows as finished. Tried with a stand-in agent, not yet with each agent preset.
- When a waiting claude tab's transcript shows the one tool call it waits on, the row, the
  inbox and the notification say what it is ("Run git push --force", "Edit src/auth.rs",
  "Asks: Postgres or SQLite?"); otherwise "waiting on you".
- `alt+u` goes to the tab that has waited on you longest, then the next. The inbox (`alt+i`)
  lists what finished, asked, failed or slept while you were elsewhere; `r` marks it read and
  `s` snoozes a row's tab. Coming back after ten minutes away, one toast sums it up.
- Desktop notifications when a tab in the background finishes or waits on you, a tray icon
  (the menu bar on a Mac) with the tabs that need you, and a Dock menu on a Mac. Tested on
  Linux; on macOS and Windows in testing.
- A tab still waiting after 20 minutes sends one reminder with what it asks (10, 20 or 30
  minutes, or off). Snooze a tab for 30 minutes, an hour or until you open it, from its menu,
  `s` in the inbox or `alt+shift+s`; snoozes survive a restart.
- In testing: a short system sound when a tab finishes or waits on you (off until you turn it
  on in Settings › Background), and a count of waiting tabs on the app icon (on by default;
  the taskbar button flashes on Windows). Nobody has heard the sound or seen the count on a
  screen yet.
- The mini window, in testing: `alt+shift+m`, the tray's "Show mini window" or Settings ›
  Background opens a small window listing, from every workspace, the tabs waiting on you and
  what they ask, the ones working and the ones that finished, with each tab's share of its
  5-hour window. A click brings kennel up on that tab. On macOS and Windows it stays above
  other apps without taking the keys (on a Mac over full screen apps and every Space too); on
  Linux it is an ordinary window that "Always on top" or a window rule keeps up.
- Peek, in testing: hold `alt+shift` and press `v` to see the tab you were on before in a card
  over the pane, live, without leaving yours; `v` again goes one further back, `enter` goes
  there and letting go closes it. Holding `alt` over a tab's row peeks at that tab.
- The window's title names the open tab first, then its workspace, then kennel.

### Keep agents moving

- `alt+a` queues your next message while an agent works; kennel types it in when the turn
  ends. A message queued for an agent that doesn't report its status becomes a draft again
  rather than going in by itself.
- A tab stopped by its usage limit shows "Continue at 3:40pm"; kennel types continue about
  30 seconds after the limit resets (for every stopped tab with Settings › "Continue tabs when the
  limit resets"). The reset time is read in the time zone claude names beside it, on Linux
  and macOS. A tab still busy then is tried each minute five times; a tab its brake holds
  goes on when the brake lets go.
- Start a tab with its task already typed, from the new tab dialog (`alt+t` jumps to the
  field). On Windows a task Windows would change on its way to an npm install of claude or
  codex is typed in once the agent is ready instead (not tried on a Windows PC yet).
- Saved prompts, in testing: lines you send agents again and again ("run the tests and fix
  what fails", `/compact`), typed into a tab with `alt+shift+t` or "Type a saved prompt" in its
  menu, `1` to `9` picking one at once. A prompt goes in as a paste and waits for your
  `enter`, unless it is saved to press enter after it, and never into a tab that is asleep,
  starting or waiting on your answer. Settings › Agents adds, changes and deletes them; they
  are kept in `desktop.json`.
- Watch a tab for some text: `alt+shift+o` or "Notifications" › "Notify me when it prints…"
  gives one notification and an inbox line when it shows up, ignoring case, colors and extra
  spaces, with `*` for anything on the line. Your own typing echoed back never counts.
  Watches live in memory and end when the tab sleeps or exits.
- Cut-off turns: kennel notes which claude tabs are working or waiting on you, and at the next
  start a tab whose transcript ends mid-turn says so ("Cut off while running cargo test"),
  the inbox lists it, and a toast offers "Continue them", which wakes those tabs and types
  continue into each once it is free. Tabs that came back working or waiting, ones you typed
  into, ones a brake holds, turns that had ended and codex tabs are left alone.
- Closing the window keeps agents running, and kennel still tells you when one finishes or
  needs you. The laptop won't suspend on its own while an agent works.
- `alt+shift+a` copies the agent's latest reply exactly as the model wrote it, Markdown and
  code fences intact, read from the transcript, so it works in a tab that is asleep or after
  the reply scrolled away; "Copy answer" in the picker and the library does the same for any
  session. Tested on hand-written transcripts, not yet with a real claude or codex.
- `alt+shift+d`, the pane header's `</>` button or "Working folder" › "Open in editor" opens
  the tab's folder in your editor; Settings › Editor lists the editors kennel found. On a Mac,
  editors installed as apps are found even when their command isn't on `PATH`.
- Ports, in testing: a tab whose dev server listens on a port shows ":3000" on its row's second
  line, and a click opens `http://localhost:3000` in your browser; kennel itself never connects
  to it. Ports a system hands out for language servers and the like are left out.
- Change counts, in testing: a claude or codex tab's row shows what is left uncommitted in its
  folder, "+120 −30, 4 files" on its second line or a dot on a one-line row, with the files on
  hover. Read when a turn ends, when you switch to the tab or come back to the window, never on
  a timer; "Not counted" for a repository too big to count in 2 seconds. Settings › Tabs ›
  "Show uncommitted changes on rows" turns it off.

### Undo

- Undo what an agent did (`alt+shift+u`, or "Undo changes…" in the tab menu). Before an agent
  tab's agent starts (it waits for the copy), as it goes to work, at the end of each claude or
  codex turn and every few minutes while it works, kennel keeps a copy of the tab's folder in
  its own store: no git needed, deduplicated and capped per folder (Settings › Undo). The
  timeline shows what changed since each copy and exactly what a restore will do, then brings
  the files back, and the restore can itself be undone. It covers what a shell command did,
  not only the agent's own edits.
- Its limits: the files under the tab's folder that git's ignore rules don't exclude (read even
  in a folder that isn't a repository), up to 50 MB each, minus what Settings › Undo ›
  "Leave out" lists (`node_modules`, SSH private keys, `*.pem`, `*.key`, `*.p12`, `.npmrc`,
  `.netrc`, `.pypirc` and the like); not databases, and nothing outside the folder. A big
  folder's very first copy takes seconds, and after 1.5 s "Start now" starts the agent anyway.
- "Undo this turn…" on a turn's copy puts back only what that turn changed and is still as it
  left it, keeping what you or another agent wrote since, with a preview first and an Undo
  after. A turn kennel can't be sure about (its first copy late, a file changed after it
  began) gets no undo and says why rather than undoing part of it. Its row says what it did:
  "3 added, 2 changed, 1,204 deleted · ran cargo test and 4 more · 14 min".
- Branches and the stash: the timeline lists a branch an agent moved back (`git reset --hard
  HEAD~3`, a rebase) with the commits it left behind, a branch it deleted and a stash entry it
  dropped, and "Bring back" puts them back as a new branch or stash entry, never moving
  anything that is there.
- The tripwire: while a claude or codex tab is in a turn, a shell command that can destroy
  files (`rm -rf`, `git reset --hard`, `git clean -fdx`, `git checkout .`, `find -delete`, a `>`
  over a file and more) gets a fresh copy at once. If the turn then deleted or emptied 50 files
  or more, a toast says how many and opens the timeline; a command aimed outside the folder
  says undo can't bring it back. A best effort that never stops a command.
- `m` or "Copy as Markdown" on a copy in the timeline, or on a row in the inbox, copies that
  turn's receipt to paste into a pull request: the prompt (masked), the files it added, edited
  and deleted, every command and how long it took. The inbox and timeline parts have not been
  looked at on a real screen yet.
- `kennel-desktop drill` shows undo and the brake working on your machine, on a throwaway
  project in kennel's state folder, and prints a report to paste into an issue.
- The copies stay on your machine, readable only by you on Linux and macOS, with a
  `CACHEDIR.TAG` so backup tools that read it skip them; Time Machine leaves them out. Undo
  keeps no copies of your home folder, a whole disk or folders made for keys (`~/.ssh`,
  `~/.aws`, `~/.gnupg`, a keychain and the like); a tab started in one says so.
- Undo is tested by doing the damage for real in throwaway repositories, with a property test
  that replays random edits, deletes and restores and checks nothing is lost, with kennel
  killed in the middle of a copy and of a restore, on a full disk and on a disk that ignores
  case. Used by hand on Linux; on macOS and Windows it is in testing.

### Who wrote this

- `kennel-desktop why FILE:LINE` (or `FILE:LINE:COLUMN`) names the Claude or Codex session that
  wrote those lines, when and what you had asked it, from the sessions on your machine, a
  second account included. It works on code written before kennel was installed. It says
  `exact`, `likely` or `unknown`, and says unknown rather than guess: a transcript line it
  can't read, an edit that failed or that you rejected counts for nothing, and lines a long
  file's diff couldn't place say "kennel couldn't tell".
- "Who wrote this?" (`alt+shift+y`, a right click on a file path in a tab, or a file in the
  library) shows a file's lines grouped by the session that wrote them. Pick one and that exact
  session opens in a tab with "Why did you write src/app.rs:42?" typed in. `why --open` does
  the same from the command line, and `--json` is for editors.
- `why --was FILE:LINE` shows what sessions took out there that the file no longer has, a
  deleted guard clause included, with the session and prompt behind each; "Who wrote this?"
  lists the same under "Removed or changed here".
- `kennel-desktop lsp` is a language server: hover a line for the session that wrote it, and
  open that session from the code lens above it. Tested by scripted sessions over pipes on a
  Mac, not yet in an editor; the guide has setups to try.
- A session from a claude or codex version kennel wasn't checked on (claude 1.0 to 2.1, codex
  0.30 to 0.60) whose records are often in a shape kennel doesn't know is left unread:
  `why`, "Who wrote this?" and `lsp` say `unknown` for its lines and why, and the brake gives
  it no share rather than one too low.

### What the agents did

- `kennel-desktop log [FOLDER]` lists what your Claude and Codex sessions did in a project,
  newest first like `git log`: each thing you asked, the files its answer changed and every
  command it ran, whole. `--since 2d`, `--until`, `--file F`, `--json` for scripts and
  `--markdown` for receipts to paste into a pull request. Tried only on a Mac so far.
- `kennel-desktop commits [FOLDER]`, or "Commit by session" in "Who wrote this?", splits your
  uncommitted changes into one commit per session that made them, each with a message from
  what you had asked it, and one for the lines no session wrote. It shows the plan first and
  commits only when you say yes, on the branch that is out, never pushing and never writing
  your files; when lines can't be split safely it commits nothing and says where. Signs when
  `commit.gpgsign` is set, runs your prepare-commit-msg and commit-msg hooks (Git 2.36 or
  later), and `--signoff` adds your Signed-off-by line. Tried only on a Mac, in throwaway
  repositories, so far.
- `kennel-desktop recover FOLDER` rebuilds files Claude sessions wrote in a project that are
  gone or differ now, from what each session recorded, only when that checks out byte for byte,
  into a new folder beside the project (`api.recovered-<time>`), never into the project. It
  works where undo kept no copy. Tested on hand-written transcripts on a Mac, not yet on real
  ones.
- `kennel-desktop tabs`, `waiting` and `events`, for scripts, status bars and shell prompts:
  every tab with its agent, state, folder and share of your 5-hour window, the tabs waiting on
  you with what they ask, and a line each time a tab changes, all with `--json`. They only
  read, and kennel answers them only for your own user, on its local socket.

### Usage and the brake

- `alt+l` shows your Claude and Codex plan limits and when they reset, read from what the
  CLIs report themselves (Claude's status line and `codex app-server`), with your Claude plan's
  name, and a Refresh button for Codex, which asks codex for its limits at once. A quiet
  meter at the foot of the sidebar shows the open tab's account ("5h 42%", "Week 91%"), turns
  amber at 80% and red at 95%, and sends one notification per window at 80%.
- Each account in the usage popover says how old its own figures are, where they come from
  and what brings newer ones ("As of 2 h ago, from a claude tab's last answer. Updates while
  a claude tab works in kennel"); figures over 30 minutes old are drawn in grey there and in
  the sidebar's meter.
- Each claude and codex tab's share of your 5-hour and weekly windows, worked out from the
  token counts in its own session file and weighed by the model each call ran on, on its row
  and for every tab in the usage popover. They are estimates; the plans don't publish how
  they count. A claude tab's sessions from before a `/clear` count after a restart; a codex
  tab's from before kennel last started don't.
- The brake, experimental: set one on any claude or codex tab from its menu ("Stop at 20% of
  my 5-hour window"), or one in Settings › Background for while you're away, and kennel stops
  that tab at its share: `esc` first, then sleep if it is still working 4 seconds later.
  Waking it resumes the same session, and kennel types nothing into a braked tab until you
  take it over. Tested with stand-in agents that burn tokens on a schedule, not yet on a real
  claude run, and used by hand on Linux only.
- The brake looks ahead: while an agent works, the meter says when the 5-hour window runs out
  at the pace of the last 15 minutes, if that is before it resets. Two more settings, off
  unless you turn them on, stop tabs the same way: "Keep the end of the 5-hour window for you"
  (10, 20 or 30%) stops background tabs, never the one you're in, and "Stop a tab stuck in a
  loop" stops one whose agent fails the same call the same way 8 turns in a row. The forecast
  is tested only in unit tests and the two settings on hand-written transcripts, not yet on a
  running agent.
- On macOS, working in another app counts as being here for the away brake and the reserve; a
  locked screen counting as away is in testing there. On Linux a locked screen counts as away,
  and on Linux and Windows only keys and clicks in kennel count as being here.
- A "Usage" view in the session library, and "Last 7 days…" in the usage popover, say which
  project and session used most of each account over the last 7, 14 or 30 days, as shares of
  that account's token counts, never added across accounts. `kennel-desktop usage` prints the
  same. Not yet looked at on a real screen.

### Accounts

- Accounts by name, in testing: Settings › Accounts lists every Claude and Codex account kennel
  knows, with what uses it and its last usage, and adds one by name ("work" uses
  `~/.claude-work`), opening a tab where claude asks you to sign in; kennel types nothing and
  never reads the login. It finds `~/.claude-*` and `~/.codex-*` folders that have held
  sessions, and a first run offers them once. "Use for new tabs" picks the default account.
- A folder or a workspace can run claude and codex on an account of its own, like a browser
  profile, through `CLAUDE_CONFIG_DIR` or `CODEX_HOME` in its environment, and a tab can run on
  one of its own from the new tab dialog or its account menu (`alt+shift+l`). Rows, the pane
  header and the new tab dialog say which account a tab is on, and `acct:` in the picker takes
  its name.
- A claude or codex tab remembers which account its session is under. Nothing moves a tab off
  it without asking: moving tabs or folders, changing an environment or deleting a workspace
  asks first, and a tab that ends up elsewhere waits with "Move back" and "New session" instead
  of starting an empty session. A tab's "Copy resume command" names its account.
- At 80% of a window, at a tab's limit and at the brake, kennel offers to continue on another
  account with both windows under 50%; nothing switches by itself.
- Workspace accounts have not yet been tried on a real screen.

### Split view, workspaces and races

- Split view, in testing: up to four tabs on screen at once, in up to three columns of one pane
  or two stacked. `ctrl+shift+\` splits the pane you are in, `alt+shift` and an arrow moves the
  keys between panes, `alt+shift+w` closes a pane (its tab keeps running) and `alt+shift+f`
  shows one alone. Drag a tab onto the terminal to see the layout you will get before you let
  go, drag a pane by its header to swap or move it, and drag the line between panes to resize
  them. A tab is only ever in one pane, and tabs on screen are never slept for being idle.
  Simple splits, one level deep, not a terminal multiplexer.
- Workspaces, in testing: named sets of folders, tabs and a split, such as "Client work" and
  "Side project", every agent in them still running while you are in another. Your tabs land
  in "Main", and with only Main nothing changes. `alt+shift+space` lists them (a digit goes to
  one, `n` makes one, `r` renames, `a` picks its account), and `alt+shift+pgdn` and
  `alt+shift+pgup` go to the next and previous. Going to a tab by any way in brings its
  workspace on screen, and deleting a workspace moves its tabs to another; no tab closes.
- Racing, in testing: "Race the task across agents" (`alt+r` in the new tab dialog) runs one
  task in two to four tabs at once, each the agent you pick, each in a new Git worktree off the
  same commit. The compare view (`alt+shift+r`) shows what each lane changed; "Keep this one"
  brings that lane's commits and uncommitted changes into your checkout, never over a file of
  yours, and the other worktrees can be removed, never with uncommitted work in them.
- An older kennel opening `tabs.json` keeps every tab, and forgets the split and the
  workspaces when it saves.

### The terminal

- `alacritty_terminal`, drawn on the GPU, with color emoji, clickable file paths and links,
  image previews (hover an image path, or Claude's `[Image #1]`), and drop files on a tab to
  paste their paths, quoted for that tab's shell.
- A plain click opens a link or `src/main.rs:42` in your editor at that line, also in an agent
  tab that takes the mouse; a press that drags still selects. A `file://` link opens like a
  path and is never handed to the system to run. Settings › "Open links with a plain click"
  turns it off. Pressing `⌘` (`ctrl` elsewhere) shows what a click would open.
- Find in scrollback, in testing (`ctrl+shift+f`): "3 of 12", counted from the newest match,
  "Aa" (`alt+c`) to match case and ".*" (`alt+r`) for a regex, with "Invalid regex" for one
  that doesn't compile.
- Keyboard hints (`alt+h`): every path, URL, git hash and session id on screen gets a short
  label; type it to open it, `shift` with it to copy, `w` before it to ask who wrote that file.
  Tried in tests, not yet on a screen.
- Reset terminal, in testing (`ctrl+shift+r`, or "View" › "Reset terminal" in a tab's menu):
  puts back a terminal a program that crashed left stuck (on the other screen, clicks going to
  the program, no cursor, box corners for letters, odd colors), keeping the program running
  and the scrollback.
- Input methods compose in a terminal: Pinyin, kana, Hangul or a dead key's accent is drawn
  underlined at the cursor with its candidates under it, and the program gets nothing until the
  text is committed. Tested in unit and headless tests only.
- Clean copy: text copied from a tab has no spaces at the ends of its lines, and from a claude
  tab none of the indentation claude's layout adds. What a program copies (OSC 52), as vim,
  tmux and codex do, also over ssh, lands on your clipboard, up to 1 MB at a time, with a toast;
  programs can never read the clipboard. Settings › Tabs turns it off.
- Pasting a screenshot in a claude or codex tab attaches it: kennel presses the key the agent
  reads images with (`ctrl+v`, or `alt+v` for claude on Windows; codex on Windows is in
  testing).
- On a Mac a terminal takes the keys Terminal has: `cmd+k` clears, `cmd+a` selects all,
  `cmd+backspace` deletes to the line's start, `cmd+left` and `cmd+right` go to its ends and
  `option+left` and `option+right` move by words. On Linux `ctrl+shift+l` clears,
  `ctrl+shift+a` selects all and `ctrl+shift+backspace` deletes to the line's start. On Windows
  a terminal copies and pastes as the system's own do: `ctrl+c` or a right click copies a
  selection, and with none `ctrl+c` goes to the program (not tried on a Windows PC yet).
- Settings › Terminal: the font (kennel's pick or any monospace font installed), its size, the
  line height, the cursor's shape and blink, and 1,000 to 20,000 lines of scrollback. A
  blinking cursor stops 10 seconds after your last key, so a terminal left alone draws
  nothing. On Linux without JetBrains Mono kennel picks an installed monospace font, never a
  missing one.
- Reading back while claude redraws its whole screen keeps your place.

### The window and its look

- A seated hound icon for the app, tray, menu bar and website. On macOS it follows Apple's
  icon grid, so it sits the same size as the other icons in the Dock.
- Native: Rust and GPUI, drawn on the GPU, with no browser engine inside. The interface is set
  in the system's own font (SF Pro on a Mac, Segoe UI on Windows, the desktop's sans on Linux),
  at a size that reads at arm's length on a laptop, in two text tones.
- 33 themes, 22 dark and 11 light, every one tested for contrast: kennel's own first, then
  kennel black, true black for OLED screens. A dark and a light pick follow your desktop, with
  an accent of your own if you want one. Every theme shows its depth: cards, fields, menus and
  chosen rows each stand a visible step off what they sit on.
- One-line tab rows: the status mark only when it says something (the spinner, the amber
  waiting ring, an exit, a turn you haven't seen), how long it has waited or worked, and the
  marks that need you soon. Settings › Tabs › "Show a second line on tab rows" adds the branch,
  folder, note, account, ports, memory, uncommitted changes and 5-hour share under the name.
- Rounded-rectangle buttons and fields, pills for chips and badges, and switches and
  segmented choices that slide to what you pick. Dialogs, sheets, palettes, menus and toasts
  sit on the window as layers, with a firm edge and a shadow, over a dimmed window; they open
  and close at once, as the system's own do.
- Toasts pile up in one stack, the newest in front and up to three older ones peeking out above
  it; pointing at the stack fans it out, and a swipe toward the window's edge dismisses one.
  Timers wait while the pointer or the keys are on the stack or the window is in the
  background. Not yet tried on a real screen.
- Settings is a page of the window, its sections down the left; every row leads with its icon
  and says what it does in one short line.
- A tab's menu is about a dozen lines in four groups, with the rarer ones in submenus
  ("Session", "Notifications", "View", "Move", "Working folder"), each line showing its key.
- Scrolling behaves like the system's: on a trackpad that reports touches (a Mac's; a Windows
  precision touchpad's too, not tried there yet) pulling a list or the scrollback past its end
  stretches it and springs back, and a flick that runs into an end bounces. A mouse wheel's
  notch glides. Reduced motion turns both off.
- An interface size from 80% to 150% (`alt+=`, `alt+-`, `alt+0`) makes everything bigger or
  smaller together; `ctrl+=`, `ctrl+-` and `ctrl+0` change only the terminal font.
- The window opens where you left it, on the display it was on, maximized or full screen again
  if it was. `alt+shift+enter` goes full screen. On a Mac the traffic lights sit in the
  sidebar's header in one bar in the theme's colors, and the menu bar has File, Edit, View,
  Window and Help menus with every item's key. Where the desktop leaves the frame to kennel,
  as GNOME on Wayland does, kennel draws one with resizable edges and round window buttons
  that follow the desktop's layout.
- Motion only while something moves: animations stop while kennel is idle, spinners hold still
  while another app is in front or under reduced motion, and a window in the background draws
  its output four times a second.
- Fast with many tabs: a long sidebar, the timeline and a race's diffs draw only what is in
  sight, and nothing that reads the disk (a big folder, a network mount, looking for editors)
  holds up the window.

### Keys and the keyboard

- Every key can be changed in Settings › Keys (a key another action has offers to swap) or in
  `keys.json` by hand, and menus, tooltips and All keys show yours. Default keys for Linux,
  macOS and Windows; on Windows none holds `alt`. On a Mac `cmd+h`, `option+cmd+h` and `cmd+m`
  can't be given to another action.
- All keys (`alt+/`) lists everything kennel does from the keyboard; type to filter and
  `enter` runs one.
- Every button, switch, segmented choice and stepper works from the keyboard. In a dialog,
  menu or popover `tab` and `shift+tab` go round its controls and never behind it, `enter` or
  `space` presses one, and `esc` (or `cmd+.` on a Mac) closes it and gives the keys back.
  `ctrl+f6` takes the keys from the terminal to the window's buttons and back. A focus ring,
  tested for contrast on every theme, shows once you use the keyboard.
- Fields, dialogs, menus, lists and controls carry names and roles for screen readers; not yet
  tried with one.

Keys for the main actions on each system:

| | Linux | macOS | Windows |
|---|---|---|---|
| new tab | `alt+n` | `cmd+t` | `ctrl+shift+n` |
| open any session | `alt+g` | `cmd+o` | `ctrl+shift+p` |
| session library | `alt+shift+g` | `shift+cmd+l` | `ctrl+shift+a` |
| undo (the timeline) | `alt+shift+u` | `shift+cmd+u` | `ctrl+shift+backspace` |
| who wrote this | `alt+shift+y` | `cmd+y` | `ctrl+shift+j` |
| the tab that needs you | `alt+u` | `cmd+u` | `ctrl+shift+y` |
| inbox | `alt+i` | `cmd+i` | `ctrl+shift+m` |
| quick switcher | `ctrl+shift+k` | `cmd+p` | `ctrl+shift+k` |
| plan usage | `alt+l` | `cmd+l` | `ctrl+shift+u` |
| queue a message | `alt+a` | `shift+cmd+a` | `ctrl+shift+enter` |
| continue in… | `alt+shift+n` | `alt+cmd+n` | `ctrl+shift+f2` |
| account | `alt+shift+l` | `alt+cmd+l` | `ctrl+shift+f4` |
| copy last answer | `alt+shift+a` | `shift+cmd+y` | `ctrl+shift+insert` |
| open in editor | `alt+shift+d` | `alt+cmd+e` | `ctrl+shift+home` |
| snooze | `alt+shift+s` | `alt+cmd+z` | `ctrl+shift+end` |
| watch for text | `alt+shift+o` | `alt+cmd+o` | `ctrl+shift+f3` |
| saved prompts | `alt+shift+t` | `shift+cmd+p` | `ctrl+shift+f5` |
| peek (held) | `alt+shift+v` | `alt+cmd+v` | `ctrl+shift+f8` |
| mini window | `alt+shift+m` | `ctrl+cmd+m` | `ctrl+shift+f9` |
| sleep idle tabs | `alt+shift+z` | `alt+shift+cmd+s` | `ctrl+shift+x` |
| reopen closed tab | `ctrl+shift+t` | `shift+cmd+t` | `ctrl+shift+t` |
| split the pane | `ctrl+shift+\` | `cmd+\` | `ctrl+shift+\` |
| workspaces | `alt+shift+space` | `ctrl+cmd+o` | `ctrl+shift+f11` |
| compare a race | `alt+shift+r` | `shift+cmd+r` | none (keys.json) |
| find | `ctrl+shift+f` | `cmd+f` | `ctrl+shift+f` |
| keyboard hints | `alt+h` | `shift+cmd+j` | `ctrl+shift+;` |
| reset terminal | `ctrl+shift+r` | `alt+cmd+r` | none (keys.json) |
| full screen | `alt+shift+enter` | `ctrl+cmd+f` | `shift+f11` |
| all keys | `alt+/` | `cmd+/` | `f1` |
| quit | `alt+q` | `cmd+q` | `ctrl+shift+q` |

On a Mac `shift+cmd+o` opens the library too, where nothing else on the system took it.

### Privacy and safety

- kennel never writes to `~/.claude` or `~/.codex`, installs no hooks and never reads your
  Claude or Codex login. Its own code opens no network connections and sends no telemetry; the
  agents in your tabs talk to their servers, and so does `codex app-server` when the usage
  popover asks it for your Codex limits. [PRIVACY.md](PRIVACY.md) lists everything kennel
  keeps and reads.
- On Linux and macOS only you can open kennel's state folder, and a running kennel answers its
  socket (`open`, `quit`, `tabs` and the status line's usage reports) only from your own user.
- A program in one of kennel's tabs can't drive kennel: `open` and `why --open` from a tab open
  nothing until you say yes in the window, to a question that shows the whole task and takes no
  answer until it has been on screen for a second with no key or click; `quit` from a tab is
  refused, and a `quit` from anywhere asks while tabs run. Tried on a Mac; Linux and Windows are
  in testing.
- Session titles and names leave out terminal color codes, control characters and the
  invisible marks that turn text round or hide it, and `why` prints an escape in a prompt as
  `^[`. A file a link names opens with its name handed to the editor, never typed into a shell.
- Nothing kennel stores is lost to a bad file: a `tabs.json`, `closed.json`, `agents.json` or
  `desktop.json` that is broken is moved aside to `.bad` and kennel says so; one it can't read
  for a moment is left untouched. A setting kennel can't read is at its default alone, a line
  of `keys.json` it can't read is kept as you wrote it, and quitting waits for the last save.
- Programs in a tab don't get the variables that would stop Claude saving its transcript, or
  the activation token kennel was launched with.

### Systems and install

- Linux (x86_64, X11 and Wayland), macOS (Apple silicon; Intel in testing) and Windows
  (x86_64). Undo, who wrote a line and the brake have been used by hand on Linux only so far,
  and their automated tests also run on macOS; on macOS and Windows they are in testing.
- One-line install, checked against the release's `SHA256SUMS`, for your user, with no sudo:
  `curl -fsSL https://getkennel.dev/install.sh | sh` on Linux and macOS, and
  `irm https://getkennel.dev/install.ps1 | iex` in PowerShell on Windows. Packages for any
  distro (`.tar.xz`), Debian and Ubuntu (`.deb`), Fedora and openSUSE (`.rpm`), a universal
  macOS zip and a Windows zip.
- On Windows tabs run on kennel's own copy of ConPTY, and installing again over an old kennel
  keeps the old copy until the new one is in place, and an agent installed while kennel runs
  is found without a restart; neither is tried on a Windows PC yet.
- When Git isn't installed, worktrees, races and commits by session say so instead of a raw
  error; on a Mac without Apple's command line tools kennel says to finish the install macOS
  opened.
- Settings › About has a footprint card: kennel's own memory, CPU and start time and each
  tab's memory, with "Copy as Markdown". It passes its tests but has not been tried on a screen
  yet. `scripts/soak.sh` runs kennel for hours with stand-in agents and fails if it grows; only
  its self-test and dry run have run so far.
