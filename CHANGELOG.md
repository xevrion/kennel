# Changelog

Every change you can see or feel in kennel, newest first. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow
[Semantic Versioning](https://semver.org/).

## 0.1.0 - 2026-10-23

The first release. Everything below is new.

### Added

- The usage popover names your Claude plan ("Max plan"), read from the plan name Claude Code
  keeps for its account.
- The usage popover has a Refresh button, shown with a Codex account: it asks codex for its
  limits at once.
- Each account in the usage popover says how old its own figures are, where they come from
  and what brings newer ones ("As of 2 h ago, from a claude tab's last answer. Updates while
  a claude tab works in kennel"), so one account's old figures never make another's look
  old, and figures over 30 minutes old are drawn in grey there and in the sidebar's meter.
  A claude status line that runs again on a timer or a key, with no answer since its last
  run, keeps the age of the figures it repeats.
- Every theme shows its depth: cards, fields, menus, hovered and chosen rows and their edges
  each stand a visible step off what they sit on. kennel black stays black behind the window,
  with dark grey cards and menus and a light edge round the panes, and the palest light
  themes take deeper edges and shadows round their cards.
- Toasts pile up in one neat stack instead of standing in a column: the newest in front and
  up to three older ones peeking out above it, each a little narrower and dimmer. Pointing at
  the stack fans it out to show every toast, and it folds back when the pointer leaves. Swipe
  a toast toward the window's edge to dismiss it: it follows the pointer, goes once it is far
  enough out or flicked, and springs back if let go short; the close button shows only under
  the pointer. Three toasts show at once instead of two. Timers still wait while the pointer
  is on the stack, the keys are on a toast or the window is in the background, and reduced
  motion fans, folds and dismisses without moving.
- Empty places (the inbox, the timeline, search with no results) draw their icon inside a
  ringed well, and a timeline with undo off says so with a button that turns it on.
- The hand off dialog's note on masking reads as a short line under the task, with a mark.
- Settings' cards line up: agents and accounts sit in the same icon tiles as the rows above
  them, and sets and saved prompts start under the label they belong to.
- Settings reads at a glance: every row leads with its own icon and says what it does in
  one short line, with the rest behind an info mark's tooltip; each section's heading carries
  its icon; the cursor choices show each cursor's shape, and the second line switch shows a
  tab row with and without it.
- Icons that were left blank now show: the snooze and reset terminal items in a tab's menu,
  the saved prompts and workspaces marks, the key sheet's mark and the branch in the timeline
  and in commit by session's empty state.
- Settings' theme galleries show every row of cards; the rows after the first no longer
  collapse under the heading below them.
- Tooltips wait before they show again: one only opens at once when another closed a moment
  ago, as moving along a toolbar does, instead of every tooltip opening on the first hover.
- Clicking a folder quickly to open and close it folds and unfolds it each time instead of
  starting a rename; rename a folder from its menu.
- Scrolling behaves more like the system's. On a trackpad that says when the fingers come
  down and lift (a Mac's; a Windows precision touchpad's too, not tried there yet), pulling a
  list, a sheet or the terminal's scrollback past its end stretches it, harder the further it
  goes, and letting go springs it back. A flick or momentum that runs into an end bounces off
  it, on Linux too. The momentum itself is the system's, as it always was (Linux sends none). A mouse wheel's notch glides there over a few frames instead of jumping,
  in lists and sheets, and in the scrollback one line at a time. Each workspace's sidebar
  list keeps its own place, so coming back to one finds it where you left it. Under reduced
  motion lists stop at their ends and the wheel jumps, as before. Menus and pop-up lists
  stay put.
- Input methods compose in a terminal: the text still being composed (Pinyin letters, kana,
  a Hangul syllable, a dead key's accent) is drawn underlined at the cursor with the clause
  being converted underlined heavier and the input method's caret, its candidates open under
  that caret, and the program gets nothing until the text is committed.
- The interface is set larger, to read at arm's length on a laptop: tab names and other row
  titles are 14 px, what sits beside them 12 to 13 px, dialog titles 17 px, icons 16 px in rows
  and buttons and 18 px on the pane's header and the sidebar's top and bottom, with 32 px hit
  areas there. Rows grow to match (36 px for one line, 52 for two), the sidebar starts 300 px
  wide, and icons are drawn with a firmer stroke. Text comes in two tones, bright and grey,
  instead of three greys that ran together.
- Dialogs, sheets and palettes stand off the window as layers, with a firmer edge round them
  and a deeper shadow, so they read over a black terminal too. In the quick switcher, the
  session picker, the inbox, the workspaces list and the account list the row the keys or
  the pointer are on is lit in the theme's accent with its words, marks and buttons in the
  accent's text color, a found word in bold, and rows are 40 px with 16 px marks. In the
  quick switcher a folder is named once:
  as the heading over its tabs with nothing typed, or as a small tag on a tab found by a
  search. Paths there show only when they tell two tabs of one name apart, and in the picker
  only when the sessions listed worked in more than one folder; both set them in the
  interface font, cut in the middle, and never show the home folder alone. "Current" is a
  small tag, and the counts in a palette's foot are set smaller.
- The session library has a toolbar: the search with "Search inside" beside it, then the
  view (Projects, By day, Usage, and the usage view's days) on the left and the agent on the
  right; its foot is only the count. A project's heading is its name, with its path in the
  interface font only when two projects share a name. A row starts with its agent's mark only
  while the list holds more than one agent's sessions, rows are 40 px with 13 px figures, and
  the selected session's actions are "Open", "Fork" and "Continue in…" as buttons, with
  "Copy" answer, id and path as one group under them.
- The usage popover is compact: each account leads with its agent's mark and name and, when
  Codex says which, its plan as a tag on the right, and each limit is one line with its name,
  a short thick bar, its percentage and the time to its reset ("2d 0h"). Bars are the theme's
  accent and turn amber from 80% and red from 95%, the percentage with them. The tabs list
  shows the 5 that used most, with a line for the rest, and how shares are worked out is the
  tabs heading's tooltip. Memory is one line with "Sleep idle" beside it, and "As of 8 min
  ago" is said once at the foot, beside "Last 7 days…". Opened from the meter at the
  sidebar's foot it rises from just above the meter, and the meter's names and figures are
  13 px, its figures bright.
- Dialogs, sheets and palettes dim the window behind them more deeply, so the terminal's text
  sits back under them in every theme. Menus, popovers and toasts take the same firm edge as
  dialogs and a deeper shadow.
- Anything that can't be used yet is the control itself at half strength: a main button that
  waits ("Restore everything…" with nothing to restore) is the plain button, not a muddy tint
  of the accent, and menu lines and settings sections that are off fade the same way. The
  note on a menu line saying why it is off stays readable at full strength.
- Dialogs and questions have a clear order: a 17 px semibold title in the brightest tone, what
  they say in 14 px under it, and each field under a quiet 13 px label, with 24 px at the
  sides, 20 px between fields and 24 px above the buttons, which are never narrower than
  88 px. The new tab dialog's run choice is 40 px tall with 14 px names, "More agents" shows
  its count right after its words, the task field's key is in its label's tooltip instead
  of a "Jump here" beside it, and its switches sit together as one group. A question names
  keys in its sentence as words, not keycaps. Switches are 36 by 20 px with a 16 px knob, on
  36 px rows. Empty lists (an empty inbox, a search that found nothing) set their icon in a
  soft round well over a 16 px title and a 14 px line with room round them, and the empty
  inbox no longer puts a key in its sentence.
- A tab's menu is about a dozen lines in four groups instead of two dozen: the rarer ones wait
  in submenus ("Session", "Notifications", "View", "Move", "Working folder"), every line
  with a key shows it on the right, in submenus too, and lines are 14 px with 16 px icons in
  a menu at least 256 px wide. A folder's menu and a selection's move things from "Move" too.
  A submenu too tall for the room below rises above its menu as far as the window's top,
  and one taller than the window scrolls.
- In light themes the chosen row stands out of the sidebar and lists more clearly.
- Undo's timeline reads at the new size: the picked copy's name is set heavier, times and
  counts in the list are 13 px, "Copy as Markdown" is a proper button beside the copy's title,
  and a copy with nothing changed since says so with room round it.
- Long names and paths in the undo timeline, races, the session picker, the quick switcher,
  "Pick up where you left off", the library and the card of a tab that isn't running end in an
  ellipsis instead of being cut off mid-word, and the sidebar's "Elsewhere" chevron is 14 px
  like every other.
- A tab's row shows its program's mark only while the sidebar holds more than one program, so a
  list of claude tabs no longer ends every row in the same glyph. The session picker does the
  same: a row starts with its agent's mark only while the rows listed ran more than one, and
  the quick switcher leaves a tab that is only running without a dot.
- Tab rows say less and lead more: the status slot stays empty for a tab that is just running
  or asleep, so the spinner, the amber waiting ring, the exited cross and the unseen dot stand
  out; folder names are as bright as tab names, with their count as plain quiet figures rather
  than a pill; and the count at the top of the sidebar says how many tabs wait on you (in
  amber) or are working before it falls back to how many are awake.
- The pane's header reads as a trail, "folder / tab", then the path, and a narrow pane leaves the folder out. It no longer shows a dot
  for a tab that is just running, and shows memory only from 1 GB on; from 300 MB the path's
  tooltip says it.
- Settings' theme cards no longer draw over the "Light theme" and "Terminal" headings under them.
- All keys draws each shortcut as one quiet chip ("⇧⌘T", and "⌘T → ⇧⌘B" for keys pressed one
  after another) instead of a box per key, and arrows under the same modifiers share one chip
  ("⌥⌘ ← → ↑ ↓"). A line's keys stay on one line at its right, so they read down the column,
  and its words, now in the bright tone, wrap beside them instead. The groups sit further
  apart, the filter is wider and has no ring round it, since it has the keys the whole time
  the sheet is open, and the sheet stacks its two columns in a window under 1000 px wide. The
  workspaces list's keys take two lines on the sheet: go to one, new, rename and account, then
  reorder and delete. Tooltips and Settings › Keys show keys in the same chips.
- Settings is a page of the window: its sections down the left where the sidebar is, and the
  settings in one centred column on the pane's island, with nothing of the terminal showing round
  or under them. "Done" sits at the page's top right, "Browse themes" and "Keep" beside the theme
  gallery they act on, and "Show in Finder" ("Open in File Explorer" on Windows, "Open folder"
  on Linux) in About › Settings folder, which says where your settings are saved. The scrollbar runs down the whole
  page. Section titles are 16 px, rows are 60 px tall, and the nav's rows 36. Toasts still show
  while it is open, at the foot of its sections.
- Settings' rows name their keys in their own grey words instead of keycaps, and a theme card no
  longer opens a tooltip over the cards beside it: its gallery's heading names the card under
  the pointer, who made it and its license, on one line that never moves the cards. The accent swatches are larger and sit far enough
  apart that the chosen one's ring never touches the next. Theme cards are taller, with
  their names at 14 px.
- The find bar fits a narrow pane: in a split pane its field gets narrower instead of the bar
  running past the pane's left edge.
- A claude tab no longer spins forever after its turn ends because of a background agent
  carried over from before claude started again: one said to work before claude's own
  first turn doesn't count, and one with nothing new for 10 minutes stops counting once
  claude's own turn is over. The spinners turn again while kennel is in front (they only
  moved when something else redrew), step evenly, one spoke a frame, and hold still while
  another app is in front.
- Shell tabs named by what runs, in testing: a shell tab you haven't named shows the command
  running in it ("bun run dev", "cargo test", "nvim main.rs") and goes back to its folder's
  name at the prompt. A name you gave the tab always wins. kennel reads it only after the
  tab prints something, never while it is quiet.
- Accounts by name, in testing: Settings › Accounts lists every Claude and Codex account
  kennel knows, with what uses it and its last usage, and adds one by name ("work" uses
  `~/.claude-work`), opening a tab where claude asks you to sign in; kennel types nothing
  and never reads the login. It finds `~/.claude-*` and `~/.codex-*` folders that have held
  sessions by their names alone, and a first run offers them once. "Use for new tabs" picks
  the account tabs run on when nothing else sets one, asking first as a workspace's account
  does. A tab can run on an account of its own from the new tab dialog's "Change" or its
  account menu (its badge, its row's account, "Account" in its menu, `alt+shift+l`,
  `ctrl+shift+f4` on Windows, `alt+cmd+l` on a Mac), which also continues its session on
  another account or opens a new tab there. The notice at 80% of a window, a tab stopped at
  its limit and the brake offer to continue on another account with both windows under 50%;
  nothing switches by itself. A session opened on an account no workspace or folder points
  to (one added by name, say), from the picker, the library, `why --open`, a fork,
  an earlier session, a restart's pick-up or a reopened tab, runs on that account and
  resumes. A kennel from before this forgets a tab's own account when it saves; such a tab
  then stops at launch with where its session is instead of starting empty, and "Resume on
  work" on its card or in its account menu puts it back on that account. Picking the
  default account starts the tab with `CLAUDE_CONFIG_DIR` unset, so claude keeps its login.
- Reset terminal, in testing: `ctrl+shift+r` (`option+cmd+r` on a Mac, no key on Windows
  until keys.json gives it one), "View" › "Reset terminal" in a running tab's menu, or Edit › "Reset
  terminal" on a Mac puts back a terminal a program that crashed left stuck: on the other
  screen, with clicks sent to the program, pastes wrapped, no cursor, box corners for
  letters or odd colors. The program keeps running, nothing is sent to it, and the
  scrollback stays.
- Change counts on rows, in testing: a claude or codex tab's row ends with what is left
  uncommitted in its folder, "+120 −30, 4 files" (new files counted whole), or a dot when
  the sidebar is narrow, and pointing at it lists the files. It is read again when a turn
  ends, when you switch to the tab or come back to the window, never on a timer, and says
  "Not counted" rather than wait on a huge repository. A new symbolic link counts as one
  line, as Git counts it, and is never followed. Settings › Tabs › "Show uncommitted
  changes on rows" turns it off.
- Ports per tab, in testing: a tab whose dev server listens on a port shows ":3000" on its
  row, and a click opens `http://localhost:3000` in your browser. It works for a server in a
  shell tab and one an agent started, leaves out the ports a system picks for language
  servers and the like, and reads only while a tab's programs change or its agent works.
- Peeking at a tab, in testing: hold `alt+shift` and press `v` (`alt+cmd+v` on a Mac,
  `ctrl+shift+f8` on Windows) to see the tab you were on before in a card over the pane,
  live, with its name and status, without leaving yours; the last key again (`v`, or `f8`
  on Windows) goes one tab further back, from any workspace, and letting go closes it;
  holding that key down doesn't move it on. `alt` held over a tab's row in the sidebar
  peeks at that tab, unless a key was pressed with that `alt`, and never once the row is
  gone from under the pointer. `enter` goes there, and so does a click on a card the key
  opened; a sleeping tab shows its last screen.
- All keys (`alt+/`, `cmd+/` on a Mac, `f1` on Windows) lists everything kennel does from the
  keyboard, and goes by that one name in the sidebar, the menu bar, getting started and
  Settings › Keys.
- The mini window, in testing: `alt+shift+m` (`ctrl+cmd+m` on a Mac, `ctrl+shift+f9` on
  Windows), the tray's "Show mini window", View › "Show or hide mini window" on a Mac or
  "Show the mini window" in Settings › Background opens a small window that lists, from every workspace, the tabs
  waiting on you with what they ask, the ones working and the ones that finished while you
  looked elsewhere, with each tab's share of its 5-hour window, its workspace and its
  account where that helps. A click on a row brings kennel up on that tab, with the keys in it. It stays above
  your other apps and never takes the keys on macOS and Windows, not even when you click or
  drag it, floats over full screen apps and every Space on a Mac, where a click on kennel
  in the Dock still brings the main window back, and is an ordinary window on Linux that
  "Always on top" or a window rule keeps up. kennel
  remembers whether it was up and where.
- In the new tab dialog, `tab` in the branch and task fields (and in the task when
  continuing a session elsewhere) goes on to the next control instead of back to the folder
  field, and `shift+tab` reaches both fields. In settings, the page scrolls to the control
  `tab` lands on. A dialog opened from another one, like "Your own…" in Settings › Agents,
  gives the keys back to the button that opened it when it closes or is saved.
- A question's answer that `enter` gives is drawn as the strong button, and moves with
  `tab` and the arrow keys; its focus ring shows only once you use the keyboard, like every
  other control's.
- A command from a key or the Mac's menu bar, like a new tab, settings or All keys,
  closes a sheet or popover that only shows things and runs, where it did nothing before;
  under a form, a question or a restore the Mac's menu bar shows those commands grey. The
  close tab key (`cmd+w` on a Mac) closes the sheet in front and leaves the tab open, and on
  a Mac `cmd+.` cancels a dialog, a question or a menu as `esc` does.
- On a Mac, keys.json and Settings › Keys refuse `cmd+h`, `option+cmd+h` and `cmd+m` for
  another action, which would have stopped them hiding kennel and minimizing the window.
- Scroll bars stay up on a Mac set to show them always and on Windows with "Always show
  scrollbars" on, the terminal's too, and follow a change to that setting when kennel's
  window comes back to the front.
- A tab's or folder's menu, and the pane header's `...` menu, pick the line you drag to and
  let go on, as the system's own menus do; the `...` button opens its menu as you press it.
- On a Mac, a right click on kennel's icon in the Dock lists the tabs waiting on you and the
  ones that finished, and has a new tab, plan usage and the mini window, as the menu bar
  item's menu does.
- On GNOME a double click on kennel's own title bar does what "Double-click" in the desktop's
  window settings says (maximize, minimize, the window menu or nothing), instead of always
  maximizing.
- A key for full screen: `alt+shift+enter` (`ctrl+cmd+f` on a Mac, `shift+f11` on Windows),
  `full-screen` in keys.json.
- Fields, dialogs, menus and list rows carry a name and a role for screen readers: a field
  by what goes in it rather than its placeholder, a dialog by its title, a question as an
  alert, and the selected row of a list as you move through it.
- Screen readers read a list (the picker, the library, the tab switcher, the inbox, the file
  finder, recent sessions, settings' sections) by its name with its rows as its options, a
  menu's lines as menu items and a submenu by the line that opens it, and each settings row
  as one group named by its label.
- Racing, in testing: turn on "Race the task across agents" (`alt+r`) in the new tab dialog and
  one task runs in two to four tabs at once, each the agent you pick (claude, codex, or either
  on another workspace's or folder's account), each in a new Git worktree off the same commit,
  side by side. A toast says when every lane is done; the compare view (`alt+shift+r`) shows what
  each changed with its diffs, "Keep this one" cherry-picks the commits your checkout doesn't have
  yet and applies its uncommitted changes there (or leaves it exactly as it was when that can't be
  done), once per race, and the other worktrees can be removed, never with uncommitted work in
  them. A keep never writes over or deletes a file your checkout has without tracking it, ignored
  ones too, whether the lane's commits or its uncommitted changes would, nor the files of yours
  in a folder the lane turns into a file; it names the file and keeps nothing. A rename that
  changes only a name's case keeps once the lane commits it; left uncommitted on a disk that
  ignores case, it is named and nothing is kept, never dropped. A lane on another
  account is offered only when it would start with none of the race place's other variables.
- Once a folder points claude or codex at another account (`CLAUDE_CONFIG_DIR` or
  `CODEX_HOME` in its environment), a tab's row says which account it is on, the pane header
  says it for every claude and codex tab ("default" for kennel's own), and the new tab
  dialog says which account the tab will use before it starts. An account goes by its
  folder's name, or by a name you give it in the folder environment dialog, and `acct:` in
  the picker takes that name. A running tab keeps the account it started on, wherever it
  is moved, and two accounts never show the same name. Editing, deleting or moving a folder,
  or moving a tab by dragging it, from its menu (into a new folder too) or with the keys,
  asks first when a claude or codex tab would end up on another account than its
  session's, and the question names only the tabs that would.
- A sidebar of named tabs, each running the real `claude`, `codex`, your shell or any other
  agent CLI. Every tab comes back after a restart; claude and codex tabs resume their exact
  session.
- "Working folder" › "Open in editor" in the tab menu, the pane header's `</>` button and `alt+shift+d`
  (`alt+cmd+e` on a Mac, `ctrl+shift+home` on Windows) open the tab's folder in your editor
  or IDE. On a Mac, editors installed as apps are found even when their command isn't on
  `PATH`. Settings › Editor lists the editors kennel found to pick one, and a path's menu in
  a tab has "Show in Finder" ("Show in File Explorer" on Windows, "Show in folder" on Linux).
- Split view, in testing: up to four tabs on screen at once, in up to three columns of one
  pane or two stacked. `ctrl+shift+\` (`cmd+\` on a Mac) splits the pane you are in and
  picks a tab to show beside it, and the tab menu's "View" splits, swaps and closes panes. On Linux
  `alt+shift` and an arrow moves the keys between panes, `alt+shift+w` closes a pane and
  `alt+shift+f` shows one alone; on a Mac `alt+cmd` and an arrow, `alt+cmd+w` and
  `shift+cmd+enter`; on Windows `ctrl+shift` and an arrow, `ctrl+f4` and `ctrl+f11`. A
  press on a pane's close button leaves the keys where they were. A ring in the accent
  marks the pane with the keys and glides when they move, or when a swap moves their tab;
  the sidebar fills the rows of tabs in other panes and maps where each one is. Dragging
  the line between panes resizes them, a double click evens them, and the layout is saved
  with the tabs. Closing a pane never stops its tab, a tab is only ever in one pane, and
  tabs on screen are never slept for being idle. `kennel-desktop tabs --json` gains
  `shown`, `pane` and `workspace`. An older kennel opening the file keeps every tab and
  forgets the split.
- Drag a tab from the sidebar onto the terminal and, before you let go, the pane area shows
  the layout you will get: a card for each pane where it will be, the tab you hold in the
  accent. The cards glide as you move between a pane's middle (show the tab there) and its
  outer thirds (a new pane on that side), and the far edges add a column. Two to four
  selected tabs dropped there show side by side. Drag a pane by the map in its header, or
  by a lower pane's whole header, onto another pane to swap them, onto an edge to move it,
  or onto the sidebar's list to take it out of the split; its tab keeps running. Outside
  the list a chip with the tab's name follows the pointer, and while you hold a tab, a
  folder or a pane the pointer is a closed hand. A drop that would change
  nothing shows nothing, and with reduced motion the cards jump into place. With three
  agents running and no split yet, a one-time tip says you can drag a tab onto the
  terminal.
- Workspaces, in testing: named sets of folders, tabs and a split layout, such as "Client
  work" and "Side project". The tabs you had land in one called "Main", and with only Main
  nothing new shows. "Move" › "New workspace…" in a tab's or folder's menu makes one; from two on, a strip under the sidebar's header names each, with
  an amber dot while a tab there waits on you, and a click on one switches. Switching moves
  the keys at once, and the sidebar's list and the panes of the one coming in slide in from
  its side, each terminal at its final size, so no program redraws; with reduced motion it
  is a cut. `alt+shift+space` (`ctrl+cmd+o` on a Mac, `ctrl+shift+f11` on Windows) opens
  every workspace with what it holds: a digit goes to one, `n` makes one, `r` renames,
  `delete` deletes and `shift` with an arrow moves one up or down. `alt+shift+pgdn` and
  `alt+shift+pgup` go to the next and previous one (`ctrl+cmd+]` and `ctrl+cmd+[` on a
  Mac, `ctrl+f12` and `ctrl+shift+f12` on Windows). Drop a dragged tab on a name in the
  strip to move it there. Every workspace's agents keep running while you are elsewhere,
  and going to a tab by any way in (`alt+u`, the quick switcher, a notification) brings
  its workspace on screen, with every pane showing. A session opened from the picker or
  with `kennel-desktop open` into a folder of another workspace, such as the folder that
  sets its account, opens there and brings that workspace on screen; sessions picked up
  after a restart leave you on the workspace and tab you were on. Deleting a workspace
  asks once and moves its tabs and folders to another; no tab closes. A claude or codex
  tab whose folder sets its account (`CLAUDE_CONFIG_DIR`, `CODEX_HOME`) is never moved out
  of it without a question: to another workspace kennel offers to move the whole folder
  instead, for every such tab picked and for a folder moved out of the one that sets it,
  and makes no new workspace until you say; dragged or moved out of the folder in the
  sidebar it asks first. The window's title names the workspace after the tab. An older
  kennel opening `tabs.json` shows every tab of every workspace in one list and forgets
  the workspaces when it saves; no tab is lost.
- A workspace can run claude and codex on an account of its own, like a browser profile:
  the person button on its row in the workspace switcher, or `a` there, picks "default",
  another account kennel knows or "Another account…". Its new tabs start there unless
  their folder sets one, and the switcher, the strip and the workspaces under "Move" name it.
  Changing a workspace's account, moving a tab or folder to a workspace on another one and
  deleting a workspace ask first, and keep each claude and codex tab with a session on its
  own account. "Account…" in a folder's menu picks a folder's account the same way. A tab
  whose session is on another account than its workspace and folder give it waits with the
  way back instead of starting an empty session, and so does a session opened from the
  picker where no workspace or folder has its account. An older kennel forgets a
  workspace's account when it saves, and then shows a claude or codex tab of it with a
  session as one whose session is on another account, saying where, until a folder there
  points at that account; only a kennel from before tabs remembered their account starts
  an empty session with the tab's id instead. No transcript is lost. Not yet tried on a
  real screen.
- `alt+g` opens any Claude or Codex session on disk, including ones started in another
  terminal, and `tab` in there searches inside all of them. Under the list, the highlighted
  session's first prompt and last four messages show as plain lines, read from the start
  and the last 2 MB of its transcript.
- Searching inside in `alt+g` also finds what your tabs printed (a dev server, a test run,
  a shell), listed above the sessions as "web dev · line 4,210" with the line under it, 3
  lines from a tab and 30 in all at most. `enter` goes to that tab with its find bar open
  on that match; a sleeping tab is searched in the last screen it kept, and a finished tab
  not at all.
- Find in the terminal, in testing: the counter says "3 of 12", counted from the newest
  match, and "1 of 1,000+" once a common query has more matches than it counts. Two toggles
  in the field, "Aa" (`alt+c`, `alt+cmd+c` on a Mac, `ctrl+m` on Windows) and ".*" (`alt+r`,
  `alt+cmd+r`, `ctrl+r`), match case and read the query as a regex; without "Aa" find ignores
  case, capitals too. A regex that doesn't compile says "Invalid regex" instead of "No
  matches", one too big to search says "Regex too complex", `\b` and `\B` are ASCII word
  boundaries (so `\bERROR\b` works), and "aa" in "aaaa" is two matches, not three that
  overlap.
- In the picker and the library, `alt+shift+b` forks a claude session into a new tab
  (`claude --resume <id> --fork-session --session-id <new id>`), asking first when another
  terminal is probably still writing it; until claude has written the fork, waking its tab
  forks again instead of starting an empty session. `alt+shift+c` copies a session's id and
  `alt+shift+p` its transcript's path.
- "Session" in a claude tab's menu lists the sessions it ran before each `/clear`,
  newest first, with their titles, when they ended and how many turns they had. Picking one
  resumes it in a new tab, which stays on it until you type in it, after the same look
  through the running programs as any session no tab has; choosing "Fork instead" forks
  it. In the library, a claude session says "Continued from" and "Continued in" the
  sessions on either side of a `/clear`, each a link to it. Read from the transcripts each
  time, nothing stored.
- "Continue in…" (`alt+shift+n` on a tab or the highlighted session in the picker or the
  library, in the tab menu, beside "Fork" in the library and on the toast when a tab stops
  at its usage limit) opens the new tab dialog for the other agent (a codex tab beside a
  claude session, a claude tab beside a codex one), or the same agent in a folder that sets
  another account, in the session's own folder (never a new worktree), with its task
  already written: what the session was asked first and last, the agent's last answer, the
  files it edited most, its last commands, the branch and the transcript's path to read for
  detail, in at most 1,500 characters. Keys, tokens and passwords are masked in that text only: the transcript
  it names is not, and the new agent can read it and send what it reads to its provider. You
  read and edit the text before anything starts; nothing is copied or converted, the new
  agent gets it as its first prompt. Once it does, the tab that had the session no longer
  continues on its own when its limit resets, until you click its "Continue at" mark, so two
  agents don't work the same task. Each place's agent is looked for on the PATH its folder
  gives the tab. Tested without a screen; a real codex reading a claude transcript has not
  been tried.
- A new tab's task that Windows would change on its way to an npm install of claude or codex
  (a quote, a line break or one of `% & | < > ^ ( )`) is typed into the tab once the agent is
  ready, instead of left out. Not tried on a Windows PC yet.
- On Windows, an agent installed while kennel runs, with `npm i -g` say, is found by the
  welcome screen, the new tab dialog and the tab it starts without restarting kennel: they
  look on the PATH a tab gets, which Windows reads fresh, not on the one kennel started with.
  Not tried on a Windows PC yet.
- `alt+shift+a` (`shift+cmd+y` on a Mac, `ctrl+shift+insert` on Windows), or "Copy last
  answer" in the tab menu, copies the agent's latest reply exactly as the model wrote it,
  Markdown and code fences intact, with no box drawing, wrapped lines or gutter. It is read
  from the transcript, so it works in any claude or codex tab, awake or asleep, even after
  the reply has scrolled away; while the tab works or waits for your approval it copies the
  turn before's answer and says so (a background agent still at work doesn't count). "Copy
  answer" in the picker and the library does the same for any session, a claude at work in
  another terminal included, and says when another terminal may still be writing one whose
  transcript doesn't tell.
  Tested on hand-written transcripts, not yet on a screen or with a real claude or codex.
- The session library (`alt+shift+g`; `shift+cmd+l` on a Mac, where `shift+cmd+o`, which task
  apps often take for the whole system, opens it too): every Claude and Codex session by project or by day,
  with what the selected one did (its first prompt, where it stopped, the files it changed
  and the commands it ran; a block you pasted into a prompt reads as `[pasted text]`, in
  session titles too, and a message Claude Code wrote in the agent's place, such as its
  usage limit notice, is left out there and in the picker's preview), and once a day at start an offer to pick up yesterday's sessions
  that no tab has.
- Filter words in the picker's and the library's search: `agent:codex`, `in:api` (a project
  or folder), `acct:work` (a sidebar folder whose environment sets the account), `since:2d`
  (also `30m`, `2h`, `1w`, `today`), `live`, `cut` (sessions cut off mid-turn when kennel last
  quit) and `file:src/auth.rs`, which keeps only the sessions that edited that file, read from
  every Claude and Codex transcript on disk the way "Who wrote this?" reads them. Each word at
  work shows as a chip under the field, and a click on it takes it out; a word kennel can't
  read, like `since:soon`, shows as a warning chip and filters nothing. Plain words match
  titles and folders as before.
- A status dot on claude and codex tabs (working, waiting on you, finished), read from what
  those two CLIs report themselves; every tab also shows awake, asleep, exited or couldn't
  start. `alt+u` jumps to the tab that has waited longest, and the inbox (`alt+i`) lists
  what finished or asked while you were elsewhere.
- Status for the other agent tabs, whose programs don't report it: the tab waits on you when
  the program rings its bell or asks for a desktop notification (OSC 9, 777 or 99), until
  you type or click in it. It works when output starts soon after you asked something and
  keeps coming like a spinner's frames, and is finished once that stops for 5 seconds. A
  question asked without a bell stops the frames too, so it shows as finished. A message
  queued for such a tab (`alt+a`) never goes in by itself: it becomes a draft again when the
  frames stop or when you answer a bell. A shell tab waits on you only when a command sends a
  notification (`make; printf '\e]9;built\a'`). Hover the mark to see where kennel read it
  ("from its bell"). A program that reports its status itself, as claude and codex do, keeps
  only its own reports. Tried with a stand-in agent, not yet with each agent preset.
- When the end of a waiting claude tab's transcript shows the one tool call it waits on, the
  row's second line says what it is ("Run git push --force", "Edit src/auth.rs", "Asks:
  Postgres or SQLite?"), and the inbox and the notification say "claude wants to run git
  push --force". When the transcript isn't clear it says "waiting on you".
- A tab that has waited on you for 20 minutes sends one more notification, saying what the
  agent asks ("claude has waited 20 min: Run git push --force"). Settings sets it to 10, 20
  or 30 minutes, or off. Snooze a tab for 30 minutes, an hour, or until you open it, from
  its menu, `s` in the inbox, or `alt+shift+s` (`alt+cmd+z` on macOS, `ctrl+shift+end` on
  Windows), which steps through them and then off: `alt+u`, notifications and the away
  summary pass it by, and its row says "snoozed till 15:40". A brake's notification still
  comes. Snoozes are saved with the tabs, so a restart keeps them until they end.
- In testing: a short system sound when a tab finishes or waits on you, off until you turn
  it on in Settings › Background, and a count of the tabs waiting on you on the app icon,
  on until you turn it off. The sound comes with notifications on or off, never for a tab
  on screen while kennel is in front or for a snoozed one, once for several tabs at the same
  moment, and not while Windows is in quiet time or a presentation or a Linux desktop has
  notifications paused. macOS plays its alert sound and puts a number on the Dock icon,
  Windows plays its default beep and flashes the taskbar button, and Linux plays the sound
  theme's through `canberra-gtk-play` and shows a number in docks and panels that read it.
  Nobody has heard the sound or seen the count on a screen yet.
- Watch a tab for some text: "Notifications" › "Notify me when it prints…" in the tab's menu, or
  `alt+shift+o` (`alt+cmd+o` on macOS, `ctrl+shift+f3` on Windows). kennel reads the tab's
  new output for it, ignoring case, colors and extra spaces, with `*` for anything on the
  same line, and when it shows up you get one notification (a toast when no notification
  goes) and a line in the inbox: "claude printed “tests passed”". Then the watch ends, or
  with "Keep watching after a match" goes on, at most once every 10 seconds. An eye after
  the tab's name says it is watched. Your own typing echoed back never counts. Watches live
  in memory only and end when the tab sleeps or its program exits.
- Saved prompts: "run the tests and fix what fails", `/compact` or any line you send agents
  again and again, typed into a tab from "Type a saved prompt" in its menu or with
  `alt+shift+t` (`shift+cmd+p` on macOS, `ctrl+shift+f5` on Windows), where `1` to `9` pick
  one at once. A prompt goes in as a paste would, bracketed when the program asked for it,
  and waits for you to press enter, unless it is saved to press enter after it. Never into a
  tab that is asleep, starting or waiting on your answer. Settings › Agents adds, changes and
  deletes them; they are kept in `desktop.json`. In testing: nobody has sent one on a screen
  yet.
- kennel notes which claude tabs are working or waiting on you, and at the next start a tab
  whose transcript ends in the middle of a turn says so on its row's second line ("Cut off
  while running cargo test", or "Cut off while asking to run git push" for one that was waiting
  on you), the inbox lists it, and a toast that stays until you take it or close it offers
  "Continue them", which wakes those tabs and types continue into each once it is free. A tab
  that comes back waiting on you or working, one you have typed into, one its brake holds or
  one with a brake kennel hasn't read a recent share for yet (a toast says which), a turn that
  had ended, and codex tabs are left alone.
- Sessions running outside kennel, in the sidebar: a claude or codex session written to in
  another terminal or editor in the last 10 minutes, that no tab has, shows dimmed under
  "Elsewhere" at the foot of the sidebar, with its folder and, read from the end of its
  transcript, "working" or "done" when a claude transcript marks it (nothing otherwise,
  for a codex session, or when the records it is read from come from a claude version
  kennel wasn't checked on, as after resuming on a newer claude). A click
  opens it in a tab on its exact session, after kennel looks through the programs running
  now: when a claude or codex may have it open (one that names it, any in its folder, since
  `/clear` and `/resume` change the session, a codex in any folder, or a claude in another
  worktree of the same repository) or kennel can't tell, it asks first and names the
  process, one outside kennel first. kennel's own tabs count the same way, and one that has
  the session is shown instead (or named in a toast, if you went on while kennel looked).
  The picker, the library, the welcome, "Who wrote this?", `why --open` and a session
  kennel is started with open sessions no tab has the same way, a closed tab put back
  (`ctrl+shift+t`, the picker's "Recently closed", the closed tabs' "Undo") starts its
  session only after the same look, and the offer of yesterday's sessions leaves out the
  ones another claude or codex may have open, looking again when you take it. The group
  folds with a click, and Settings › Tabs › "Show sessions running elsewhere" turns it off.
- The quick switcher (`ctrl+shift+k`) lists your awake tabs first, wherever they are in the
  sidebar (waiting on you, then working), and opens on the tab you were on before, so
  `ctrl+shift+k` then `enter` flips between two tabs.
- Tabs sleep: an idle tab can stop its process and wake into the same session when you press
  enter. `alt+shift+z` sleeps every idle tab now. A tab armed to type "continue" when its
  usage limit resets is never slept for being idle.
- When the computer runs short of memory, kennel puts idle tabs to sleep, the one idle longest
  first, one at a time about 10 seconds apart, until memory frees up, and one quiet toast names
  them with a button to wake them. Only tabs quiet for 5 minutes that wake into the very session
  they ran go: never a shell, or an agent that can't resume its own session by id. It never
  sleeps the tab you're on, one at work or waiting on you, one with text you typed and haven't
  sent (an enter, or the agent starting its turn, sends it) or a message queued, one whose brake
  is stopping it, or one whose folder is being copied for undo. It checks with each memory
  reading, and on a Mac also the moment macOS says memory pressure turned critical, which needs
  no timer. On by default; Settings › Tabs › "Put idle tabs to sleep when memory is low" turns
  it off.
- A tab whose programs use more than 4 GB of memory, or average 80% or more of a CPU core over
  5 minutes while the tab is idle (never dropping under 40% in that time), gets its figure in
  the warning color on its row and one toast and notification, snoozed or not. The toast offers
  to sleep it only when the rules for sleeping idle tabs allow it and it printed nothing in the
  last 10 seconds, and checks again with a fresh reading when you click. kennel never stops it
  by itself. Set the limit to 2, 8 or 16 GB, or turn it off, in Settings › Tabs.
- A sleeping tab's card shows its last screen, dimmed. Waking the tab, or opening kennel on it,
  keeps that screen in the pane, a little dimmed and with a "Starting" badge, for at most
  2.5 s: until the live terminal has filled about as many rows and printed nothing for 0.7 s,
  or ends a synchronized update with something drawn. Then the live terminal fades in over it.
  It also comes in at once when the program starts working or asks you something, or when you
  click the pane or press a key; that first key is not sent, so it can't answer the old screen.
  A program that exits on start shows its error at once.
- Settings › About has a footprint card: kennel's own memory and CPU, how long it took to
  start, and each running tab's memory, with "Copy as Markdown" for a table that names tabs
  by their program, never by their name, and an agent you added as "custom agent". It shows the readings kennel already takes for the
  sidebar, so it starts no reading of its own. It passes its tests but has not been tried on a
  screen yet.
- `scripts/soak.sh`, for running kennel for hours with stand-in agents and failing the run if
  kennel grows. Only its self-test and dry run have run so far, on macOS; no full soak yet.
- Desktop notifications, a tray icon with the tabs that need you, and quit from anywhere.
- Every agent CLI you have, found for you: the new tab dialog offers each of the 30 agent CLIs
  kennel knows that is on your PATH, and says what waking its tab does (claude and codex resume
  the exact session; qwen, pi and goose are asked for theirs by the flags their docs give; the
  others continue their latest in the folder or start fresh). The dialog
  stays one size however many you have: claude, codex, a shell and your last agent in one row
  (`ctrl+1` to `ctrl+4`), and the rest under "More agents" (`alt+m`), a list you type to filter.
- qwen, pi and goose tabs ask for their own session when they wake, not the folder's latest:
  kennel starts each with a session id it makes, as it does for claude, and resumes that id by
  the flags their docs give. That was checked against their docs, not tried with the CLIs, and
  qwen or goose may say there is no such session if it was never saved. An agent of your own
  whose CLI takes an id can do the same, with `command_with_id` and `resume_with_id` in
  `agents.json`.
- Claude and Codex plan limits (`alt+l`), and "continue" typed into stopped tabs the minute a
  limit resets. The reset time is read in the time zone claude names beside it, on Linux and
  macOS. A tab its brake holds then stays armed, says so once, and goes on when the brake lets
  go; a tab still busy then is tried again each minute, five times, before a toast says kennel
  left it. If a new limit message shows under the continue right after, the tab waits for the
  reset time it or the account gives and tries again; an old one still in view never does.
- Plan usage always in view: a quiet meter at the foot of the sidebar shows the open tab's
  account ("5h 42%", "Week 91%") with when each resets on hover, turns porchlight at 80% and
  flare at 95%, and sends one notification per window at 80%. A click, `alt+l`, or "Plan
  usage" in the tray opens the full popover.
- Each tab's share of your 5-hour and weekly windows, worked out from the token counts in its
  own session file and laid over the percentage the account reports: on the tab's row's second
  line once it is 5% or more (`~12%`), and for every tab in the usage popover. They are
  estimates; the plans don't publish how they count. Each call is weighed by the model it ran
  on, so a codex tab on a mini model counts a fifth of one on the full model for the same
  tokens.
- A brake on any claude or codex tab, from its menu: "Stop at 20% of my 5-hour window", and
  one in Settings › Background for while you're away ("While you're away, stop any tab past
  25%", away after 15 minutes to 2 hours without a key or click, or a locked screen on
  Linux). A tab that reaches its brake gets `esc`, and is put to sleep if it is still working
  4 seconds later, or at once if it goes back to work by itself after that (a loop, a
  scheduled task); its session is kept, and waking the tab resumes it. A notification and an
  inbox entry say what happened and how much it had used, and kennel types no queued message
  or "continue" into a braked tab until you take it over or the window starts over.
- The brake looks ahead. While an agent works, the meter and the usage popover say when the
  5-hour window runs out at the pace the account's percentage grew at in the last 15 minutes,
  once it has grown at least 3 points, if that is before it resets ("At this pace it runs out
  at 15:40, 1 h 20 min before it resets"). The forecast is tested only in unit tests, not yet
  against a real window. Two more brakes in Settings › Background, both off unless you turn
  them on, stop tabs the same way: "Keep the end of the 5-hour window for you" (10, 20 or 30%)
  stops tabs working in the background once the account has used the rest, never the one
  you're in, and "Stop a tab stuck in a loop" stops one whose agent fails the same call the
  same way in 8 turns in a row with nothing else between, never one that sleeps between
  tries. Turning either off lets go of the tabs it stopped. Both are tested on hand-written
  transcripts, not yet on a running agent.
- Folders with their own environment, git branches on every row, and new tabs in a fresh git
  worktree. Removing a worktree from a tab's menu shows "Removing worktree…" with a spinner
  until git is done, then how it went in the same toast.
- Folders go anywhere in the sidebar: drag one between tabs in no folder, above or below another
  folder, first or last, and drop it on another folder's header to put it inside. Folding one
  hides the folders in it too, its count includes them, and an inner folder starts from the
  outer one's environment. "Delete folder, keep its tabs" keeps its tabs and folders where it
  was, and the toast's Undo brings the folder back with its environment.
  Unfolding one slides its tabs out from under the header, never drawn over or above it, and
  folding one slides them back up under it as the rows below close up; with reduced motion
  they come and go at once.
- Project sets: a folder's menu has "Save tabs as a set…", which asks only for a name and
  keeps what each tab runs, its folder under the folder they share, its name, note, brake and
  pin, and the folder's environment, in `sets.json`. The new tab dialog lists sets under
  "Sets", below the recent folders, and `tab` on part of a set's name finds it. Picking one
  and a folder, and "in a new worktree" if you like (one branch for every tab), opens all its
  tabs in a new sidebar folder named after the set, each on a new session that resumes by its
  own id from then on. A tab's task, written into `sets.json`, is a claude or codex tab's
  first prompt; any other tab gets it typed in once it is up, never entered. Settings › Tabs
  lists the sets to rename or delete.
- Select several tabs with `ctrl+click` (`⌘-click` on a Mac) and `shift+click`, then drag,
  sleep, wake, close or move them to a folder together.
- Every key can be changed in Settings › Keys: pick an action, press its new key, and a key
  another action has offers to swap. Or write `keys.json` by hand; settings keeps what you
  wrote. Default keys for Linux, macOS and Windows; on Windows none holds `alt`, since graphics
  overlays and assistant apps take `alt` keys for the whole system there.
- An interface size from 80% to 150% (`alt+=` / `alt+-` / `alt+0`, or Settings › Appearance)
  makes the sidebar, dialogs, settings, text and terminal bigger or smaller together.
- Menus, settings, dialogs, tooltips, toasts, notifications and the tray read in sentence
  case ("Show kennel", "New tab…", "Keep agents running when the window is closed"), with
  Claude, Codex and Git named properly; kennel's own name and the keys stay lowercase.
- Undo what an agent did: before an agent tab starts and while its agent works, kennel keeps
  a copy of the tab's folder, so `alt+shift+u` (or "Undo changes…" in the tab menu) can bring
  back files an `rm -rf`, a `git reset --hard` or an emptied file took, with a preview of
  exactly what changes first. A restore can be undone too. The copies stay on your machine, in
  kennel's state folder, deduplicated and capped per folder (Settings › Undo).
- An agent tab that starts or wakes runs its agent only once undo's copy of the folder is
  whole, so the copy has every file the agent's first turn deletes or changes. A folder copied
  before takes a fraction of a second; a big folder's very first copy takes seconds, at the
  usual priority, and after 1.5 s "Start now" (`enter`) starts the agent anyway. A new session
  put to sleep while it waits, or left waiting when kennel quits, starts new with the task
  typed for it when you wake it.
- Each claude or codex turn ends with an undo copy, and its inbox row and that copy in the
  timeline say what it did: "3 added, 2 changed, 1,204 deleted · ran cargo test and 4 more ·
  14 min · you asked "clean up the tests"". "Undo this turn…" on that copy puts back only what
  the turn changed and is still as the turn left it, keeping what you or another agent changed
  or wrote since, a file in a folder the turn made included, and on a disk that ignores case a
  file you wrote under another case of a name the turn deleted, and a file you wrote where the
  turn deleted one that is too big to copy, ignored by git or its name spelled in another
  Unicode form, with a preview first and an
  Undo after; a file changed after the preview showed is left as it is then, and so is one
  changed before an undo kennel was stopped in the middle of is finished. A file that was
  there before the turn but left out of its first copy, as git ignored it then, is no file the
  turn added, even when the turn took it out of `.gitignore`: the undo leaves it. On a disk
  that ignores case, a file in the way of one the turn deleted under another case leaves out
  only that file, not the whole undo. What a turn in another tab changed while this one ran is
  left too; anything else another tab changed in the folder during the turn counts as the
  turn's.
  Asking you to approve a command is the middle
  of a turn, not its end, and a turn whose first copy was taken late, or read a file changed
  after it began, or whose last copy was taken after the agent went back to work, gets no
  receipt and says why instead of undoing part of it.
- Undo's copies note where the repository's branches and stash pointed, so the timeline lists
  a branch an agent moved back (`git reset --hard HEAD~3`, a rebase) with how many commits it
  left behind, a branch it deleted and a stash entry it popped or dropped, and "Bring back"
  puts the old commits back as a new branch, or the entry back in the stash, never moving
  anything that is there; the row goes once it has.
- The tripwire: while a claude or codex tab is in a turn, working or waiting on you, kennel
  reads the shell commands its agent queues, and one that can destroy files (`rm -rf`,
  `git reset --hard`, `git clean -fdx`, `git checkout .`, `find -delete`, a `>` over a file and
  more) gets a fresh undo copy at once. Taken while the command waits for your approval, it is
  "Before claude in api-fix ran rm -rf build"; one that runs without asking may already be
  running, and its copy says "After", even while a background agent of the tab waits on you.
  If the turn then deleted or emptied 50 files or more, a toast says how many, counted from
  the copy before the command, and opens the timeline on it; a command aimed outside the
  tab's folder says undo can't bring it back, unless it only reaches a temp folder. A best
  effort that never stops a command.
- `kennel-desktop why FILE:LINE` says which Claude or Codex session wrote those lines, when,
  and what you had asked it, from the sessions on your machine (a second account a folder
  points to included); `--open` wakes that session in a tab so you can ask the agent that
  wrote it, and on text several sessions wrote it opens none and lists the sessions that
  edited the file. `--json` is for editors. An escape or other control character in a prompt,
  a session title or a line `--was` lists prints as `^[` and so on, so it can't write your
  clipboard or retitle the terminal. A place as compilers print it, `FILE:LINE:COLUMN`,
  works too. When a long file's diff runs out of time, lines that still match keep the
  session that wrote them, at most `likely`, a line you put in or took out by hand costs only
  that line, and lines it couldn't place say "kennel couldn't tell", here, in `--open`, in
  "Who wrote this?" and in the editor's hover, rather than that no session wrote them;
  `--json` marks every span such a diff placed `"rough": true`.
- `kennel-desktop why --was FILE:LINE` shows what sessions took out at those lines that the
  file no longer has: the lines, where they were, the agent, when, what you had asked it and
  how sure kennel is (`exact`, `likely` or `unknown`, as for `why`). Lines with others put in
  their place show as changed, at the lines put in, which are followed one by one through
  later edits. In an edit you changed before accepting it, what you took out isn't the
  agent's, and what it took out is at most `likely`. Only lines in the agent's own copy of the
  file count, so a file it made again after you deleted it took nothing out, and a line you
  deleted before it wrote the file whole isn't its (with no copy of the file the write
  replaced, what it took out is `unknown`). A line is listed only while the file has fewer
  lines like it than the agent's copy had, so a line put back or moved elsewhere isn't, even
  when the lines around it are still gone or a long file's diff runs out of time (that place
  is `unknown`); when only some of what an edit took out is gone, only those lines are
  listed, and at most `likely`. The same line taken out twice is listed twice, and lines put
  back and taken out again once, for the edit that took them last. `--json` names the lines
  put in their place `replaced_by`, and its `line` is the first of them. "Who wrote this?"
  lists the same under "Removed or changed here", worked out in the same replay as who wrote
  each line, and a click opens the session that took them out.
- A "Usage" view in the session library (`alt+d` goes round by project, by day and usage,
  `alt+p` through 7, 14 and 30 days), and "Last 7 days…" in the usage popover, say which
  project and session used most of what each account used over the last 7, 14 or 30 days:
  each project's share, a thin bar per day, and under it the sessions that used most, with
  their prompt, agent and model calls in those days; `enter` opens or resumes the one
  picked. Every figure is a share of one account's token counts in the transcripts on this
  machine, weighed as the brake weighs them, never a percent of your plan; each account has
  its own heading, and Claude's and Codex's use, or two accounts', are never added
  together. `kennel-desktop usage [FOLDER] [--since 7d|14d|30d] [--by project|session|day]
  [--json]` prints the same. Sessions in a format kennel can't count yet are left out and
  said so. Not yet looked at on a real screen.
- `kennel-desktop log [FOLDER]` lists what your Claude and Codex sessions did in a project,
  newest first like `git log`: each thing you asked, the files its answer changed and every
  command it ran, whole, the agents it started included. `--since 2d` and `--file F` narrow
  it, and `--json` is for scripts. Tried only on a Mac so far.
- A turn's receipt as Markdown, to paste into a pull request: `m` on a row in the inbox, or
  `m` or "Copy as Markdown" on a copy in the timeline, copies what that turn did: the prompt
  (masked as `log` masks it), the files it added, edited and deleted with their lines, every
  command it ran, how long it took from the prompt to its last change or command, and the
  tab's share of the current 5-hour window for a turn asked inside it. Whatever kennel doesn't know says "unknown". A timeline
  copy with no turn kennel can find, or one a restore took, gives the files that are different in the folder since,
  and says that is all it knows. `kennel-desktop log --markdown` writes the same for a
  folder, and `--until` ends the range `--since` starts. The formatter and `log` are tested;
  the inbox and timeline parts are not yet looked at on a real screen.
- `kennel-desktop commits [FOLDER]`, or "Commit by session" in "Who wrote this?", splits your
  uncommitted changes into one commit per Claude or Codex session that made them, each with a
  message from what you had asked it, and one more for the lines no session wrote. It shows
  the plan first and commits only when you say yes, on the branch that is out, never pushing
  and never writing your files. Lines two authors added side by side are split between them;
  when one change also takes lines out among them, or puts a session's lines in where lines it
  didn't take out went (other than beside the ones it replaced), it commits nothing and says
  where, naming the session that took them out if one did. Lines a long file's diff ran out of
  time on and couldn't place are never committed, as no session's or as a session's: it
  commits nothing, says where, and says to try again. A session's lines go in its commit
  with the lines they replaced when one edit put them in their place, or when its edits, one
  or several, took out those very lines (or an equal one beside them), not other copies of
  them, after the file's last commit, and left the lines there just as they are now, each edit
  made on the file just as the edits before it left it, as Claude recorded it, so nothing was
  changed by hand between them or after. A line taken out on its own goes to a session only
  when it took that line out after the file's last commit, no edit put it back since, and the
  line is in the committed file once, or when its edits, checked the same way, took out just
  that line there. Commits are signed when `commit.gpgsign` is
  set, and while another Git command holds the index nothing is committed. Each message goes
  through your prepare-commit-msg and commit-msg hooks (Git 2.36 or later), so a Change-Id or
  ticket hook still adds its line, and one that refuses commits nothing and kennel says which
  commit's message it refused; they see each commit's files as Git's index, but HEAD stays where
  it was until the last commit is made. The message is then cleaned up as `commit.cleanup` says.
  The plan says which hooks run, and that pre-commit and post-commit don't. `--signoff`,
  or "Sign off each commit" under the plan, ends each message with your Signed-off-by line, as
  `git commit -s` does. `--dry-run` only shows the plan. Tried only on a Mac, in throwaway
  repositories, so far; the hooks are untried on Windows.
- `kennel-desktop recover FOLDER` rebuilds files Claude sessions wrote in a project that are
  gone or differ now, from what each session recorded with its last edit, and only when that
  checks out byte for byte; the rest are listed with why. They go into a new folder beside the
  project (`api.recovered-<time>`), never into the project, so it works even where undo kept
  no copy. A file a command logged as taking every line out comes back as the edit before it
  left it, when that is exactly those lines. Tested on hand-written transcripts on a Mac, not
  yet on real ones.
- `kennel-desktop drill` shows undo and the brake working on your machine, on a throwaway
  project in kennel's state folder: a copy, `rm -rf` by the system's shell, every byte back and
  the restore undone, the tripwire reading the command, and a stand-in agent burning tokens
  until the brake's code would stop it. It prints a report to paste into an issue and removes
  the throwaway folder.
- `kennel-desktop lsp` is a language server: hover a line to see which session wrote it and
  what you had asked, or "unknown" when kennel isn't sure, and open that session in kennel
  from the code lens above it. It is tested by scripted sessions over pipes on a Mac, not yet
  in an editor; desktop/README.md has setups for a few editors to try.
- `kennel-desktop tabs`, `waiting` and `events`, for scripts, status bars and shell prompts:
  every tab with its agent, state, folder and share of your 5-hour window, the tabs waiting
  on you with what they ask, and a line each time a tab changes, all with `--json`. They only
  read, and kennel answers them only for your own user, on its local socket.
- `kennel-desktop open DIR --task "..."` opens a tab in the running kennel, or starts kennel
  with it, that begins a new claude or codex session on the task as its first message.
  `--agent` picks claude, codex, shell or one of your own agents, and `--folder` puts the
  tab in a sidebar folder by name, making it when there is none. A shell or another agent
  gets the task typed in without enter. For your own scripts, editor tasks and Git hooks;
  desktop/README.md has examples. A kennel a Git hook starts keeps the variables git sets
  for hooks out of its tabs, so their commits get their own author, date and editor.
- "Who wrote this?" (`alt+shift+y`, a right click on a file path in a tab, or a file in the
  library): find a file in the project, and see its lines grouped by the session that wrote
  them, with when, how sure kennel is and what you had asked. Pick one and its session opens
  in a tab with "Why did you write src/app.rs:42?" typed in, ready for you to send.
- `why` and "Who wrote this?" skip what they can't read in a transcript instead of guessing:
  a line in a shape kennel doesn't know, an edit that failed or that you rejected, and a patch
  that was only text in another tool's input count for nothing. In an edit you changed before
  accepting it, a line the agent sent is at most `likely` and a line only you wrote is yours.
  A Codex patch is replayed chunk by chunk, each looked for below all of the one before it,
  past its `@@` line, where every line of it fits (a chunk of only new lines goes at the end
  of the file); a patch kennel can't place that way is matched by its text instead. A file a
  Codex patch moved keeps who wrote its lines at its new path. Session titles and the
  library skip the summary a compacted conversation starts with, and the usage shares skip
  token counts they can't read.
- A session from a claude or codex version kennel wasn't checked on (claude 1.0 to 2.1, codex
  0.30 to 0.60, built in) whose edits or token counts are often in a shape kennel doesn't know
  is left unread rather than half read: `why`, "Who wrote this?" and `lsp` say `unknown`
  for every line it wrote and why ("claude 3.0.1 transcripts aren't fully read yet"), and the
  brake gets no share for its tab instead of one too low, while the reserve still holds it.
  An edit counts once, its call and its outcome together, a message claude logs on several
  lines counts once, and claude's own messages for an API error, which count no tokens, don't
  count toward leaving a session unread.
- 33 themes (kennel's own brand theme first, then kennel black: true black behind the window,
  sidebar and terminal, for OLED screens), color emoji, clickable file paths and links, image previews and find in
  scrollback.
- Settings › Terminal: the font (Default, which is kennel's pick, or any monospace font
  installed), its size, the line height (1.0 to 1.4), the cursor (block, bar or underline)
  where the program doesn't choose its own, whether it blinks, and how many lines each tab
  keeps to scroll back through (1,000 to 20,000; 2,000 to start with). Each change reaches
  every open tab at once. A blinking cursor stops 10 seconds after your last key and never
  blinks with reduce motion on, so a terminal left alone draws nothing.
- On Linux without JetBrains Mono the terminal draws in Adwaita Mono, Noto Sans Mono,
  Liberation Mono, Ubuntu Mono or DejaVu Sans Mono, else any installed font whose name says it
  is monospace, instead of asking for a font that isn't there, which GPUI draws in a
  proportional sans. The .deb, .rpm and AUR packages recommend JetBrains Mono.
- Keyboard hints (`alt+h`, `shift+cmd+j` on a Mac, `ctrl+shift+;` on Windows): every file path,
  URL, git hash and session id on screen gets a one- or two-letter label, the shortest nearest
  the prompt. Typing a label opens a path in your editor at its line, a URL in your browser and
  a session id in its tab, and copies a hash; `shift` with a label copies it, and `w` before
  one opens "Who wrote this?" at that file and line. Nothing is stored. Tried in tests, not yet
  on a screen.
- Undo's copies are readable only by you on Linux and macOS, since they can include files git
  doesn't track; a store an earlier build left readable is closed the next time it is used.
- Undo keeps no copies of folders made for keys and tokens (`~/.ssh`, `~/.aws`, `~/.gnupg`,
  `~/.config/gcloud`, `~/.kube` and the like, a keychain or Windows' credential folders), nor of
  your home folder or a whole disk: a tab started in one says so once in a toast, and its
  timeline says why it is empty. On macOS Time Machine leaves undo's copies out of its backups.
- Undo leaves out SSH private keys, `*.pem`, `*.key`, `*.p12`, `.npmrc`, `.netrc` and `.pypirc`
  in any folder, listed in Settings › Undo › "Leave out", where you can take one off (`*.key`
  also matches slide decks saved as `.key` on a Mac); a list an earlier build saved and you never changed gains them.
  The copies' folder carries a `CACHEDIR.TAG`, so backup tools that read it pass it over.
- Searching inside keeps the last results on screen while you type and swaps in the new ones
  in one frame, so the palette never empties and shrinks between keys, and its spinner
  shows only for a search that takes more than a moment. The library searches the same way.
- Searching inside always lists the newest sessions that said it, however long an older one
  takes to read, and finds what a running session said since the search before, reading only
  what it added. It keeps 256 MB of text at most: past that it searches the newest sessions
  that fit, a new session takes the place of the oldest one kept, and the count says so
  ("3 of the newest 1145 sessions said it").
- While another app is in front, the sidebar's spinners hold still and the open tab draws its
  output four times a second, so a window you aren't using costs little battery; it catches
  up the moment you come back.
- With reduced motion on, or when kennel draws without a GPU, every spinner holds still and
  nothing redraws the window to turn it.
- Menus and their submenus, the usage popover, dialogs, the palettes (sessions, the quick
  switcher, keys, the inbox, the library, "Who wrote this?" and undo's timeline), settings,
  quick look, the find bar, the keyboard hints, the peek card and the new tab dialog's folder
  and "More agents" lists open and close in the same frame, as the system's own do, with no
  fade, rise or slide. Toasts still rise in, and the sidebar, folders and rows still glide.
- Dragging a tab or folder in the sidebar, the line where it will land glides from gap to gap
  as you move, in step with the pointer, and jumps there with reduced motion on.
- A segmented choice (theme mode, new tabs run, the library's views and agents, the new tab
  dialog's run choice) slides its lifted knob to what you pick in a short glide, the choices
  beside it staying where they are, and snaps there with reduce motion on. One with more
  choices than fit on a line, like new tabs run with many agents, wraps onto more rows in a
  well with one row's round corners instead of one long oval.
- Buttons, fields and segments are rounded rectangles (6 px corners) and chips and badges
  pills, and buttons come in four heights
  (20, 24, 28 and 32 px): 28 in dialogs, popovers and forms, 24 in the sidebar, the pane's
  header and chips, 32 on the pane's cards. Their labels are medium weight, 12 px, and 13 px
  on the cards. A secondary button
  is raised off the surface by a ring of light instead of a drawn border, a quiet button's
  label lifts to the full text color under the pointer, and a danger button stays soft under
  the pointer, a step deeper, instead of turning solid. Icon buttons are round, with a 12 px
  icon that lights with their face, and the inbox's keeps that face when something new
  arrives, its count beside the icon. The arrow stays the arrow over buttons, icon buttons,
  switches, chips, badges, checkboxes and segmented choices, as over the system's own, and
  over the ones drawn by hand too: the new tab dialog's run choice and "More agents", the
  pane's path and account badge, the new output pill, the accent swatches and theme cards,
  the usage meter, the workspace and inbox buttons in the sidebar, a race's lane chips,
  getting started's header and its way back, "N more files" and the peek card. Pressing one
  draws no flash of its own: what it does shows. A button or switch that can't be used now,
  like "Nothing to clear" or "Clearing…" while undo's copies are deleted, is drawn at half
  strength and doesn't change under the pointer, and the tooltips in the library and "who
  wrote this" wait as long as every other one before they show.
- Keys are in tooltips, menus and All keys, never drawn inside a button or a footer:
  "Cancel", "Save", "Open a session" and the rest name the key that presses them when you
  point at them, and so do the new tab dialog's race and worktree switches, its "More agents"
  row and the pane's "Every session". Dialogs, the palettes, settings and the composer no
  longer spell out keys along their foot. The composer's foot has a Send (or Queue) button
  with `enter` in its tooltip and, on a pane wide enough, Close with `esc`. A palette's foot
  keeps its count and the actions it has no other place for, like what `tab` flips the search
  to and the library, which are plain buttons with their key in the tooltip, and the quick
  switcher's "Needs you" count keeps `alt+u` in its tooltip. Where a key is still said in
  place, beside a field ("shift+enter New line"), under an
  empty quick switcher ("New tab") and as the workspaces list's numbers, it is quiet text with
  the key a step brighter. Menus end their lines with their keys, and tooltips and All keys
  draw each key as one small chip with no border (`⇧⌘T`), in the interface's own
  type; All keys lists every one, now with the inbox's `s` and `r`, a race's `enter` and `k`,
  and `left` and `right` between images.
- Fields are 28 px rounded rectangles on a plane of their own, set off by the same ring of light; a field
  with the keys gets a one-pixel ring in the focus color, with no glow and nothing round it
  moving. The keyboard's ring round buttons and switches hugs them, 2 px with no gap, and
  round an icon button it hugs the round face. A switch is 36 by 20 px with a 16 px knob that
  slides when you click and no longer stretches while you press, its track taking the accent
  as it goes, and a checkbox is 16 px, its border firming while the pointer is anywhere on
  its row. Menus and popovers have 8 px corners. A field that won't take what is in it (the
  new tab dialog's folder and branch, an account's or a project set's name, a folder's
  environment, a saved prompt or a watch) gets a one-pixel red ring in place of the focus
  ring, instead of a red border. Quoted text in a question, a card's last lines and the list
  of sessions to pick up sit in a recessed well with no drawn border.
- Icons keep one size for each kind of place: 12 px in the two smaller buttons, icon
  buttons and the filter and find fields, for chevrons and beside small text; 14 px in medium
  buttons, rows and menus and leading a toast; 16 px in large buttons and leading a header; and 32 px
  in a round well over an empty list, with more room before its title. A menu's submenu arrow is 12 px like
  every chevron.
- Dialogs, palettes and sheets come in three widths: 520 px for dialogs (440 px for a question
  with two answers), 680 px for the
  palettes and the inbox, and 960 px for help, settings, the library, undo's timeline and
  "Who wrote this?". Status rings and the ring on a row you jumped to are a whole number of
  screen pixels thick, so they look the same all the way round at any scale.
- A menu's highlighted line is a solid fill in the theme's accent, or red on a line that closes
  or deletes, with its words, icon, key and arrow in the color drawn on that fill, as the
  system's own menus are. Its lines are 24 px tall on a Mac and 28 px elsewhere, in 12 px text
  with 4 px corners, and a menu is 224 px wide at least (176 px for a submenu), growing up to
  480 px for a long line. The pointer stays an arrow over a menu, and a line shows no press.
- Dialogs have 16 px round what they hold, a little less under their buttons. The palettes'
  and sheets' top row is 44 px, and the palettes and the workspaces and accounts lists hang a
  tenth of the way down the window. The workspaces list's foot says how many there are, and
  the workspace on screen is in medium rather than semibold. In a sidebar too narrow for every
  workspace's name, the button that stands in for them is raised, as a pop-up button is.
- The session picker and the library say they are looking for sessions, and the usage view
  that it is reading token counts, with the spinner where an empty list's icon is and the
  words in the same type and place, so nothing moves when the read finds nothing. The
  picker's "Searching…" line keeps its words still when its spinner shows. The picker's preview has
  small quiet buttons whose last word ends where the ages do, its "Where it stopped" and the
  library's section labels are 12 px medium like the headings over every list, the library's
  files and commands are 24 px lines, its usage bars have round ends, and a project's "N more"
  line shows a "Show all" button beside the list.
- Settings lie on the sidebar's color, with each run of settings in a section on a raised card
  with 8 px corners and a short shadow under it, a line between its rows inset from both
  sides. A row is 44 px at least, with 24 px between its words and its control. A section's
  title is 13 px medium in a quieter tone, in line with the words on its cards. The section
  list gives each section an icon, rests in the quieter tone, lifts a section to the full text
  color under the pointer, and marks where you are by lifting that row, with no bar beside
  it. Your agents, saved prompts, project sets and accounts are rows of their card, each name
  over a line about it (the command it runs, how many tabs and the folder, what uses the
  account), and "New tabs" on an account is a badge. The list of keys is a card of its own
  whose lines light under the pointer, and an action waiting for its new key says so in an
  accent badge. Theme cards, and the welcome's card for accounts found on a first run, are
  raised the same way instead of drawn with a border. The version is in the interface's
  figures, and the editor field's note about an unclosed quote is in the warning color.
- Settings › Terminal's font is a pop-up button showing the font in use, since a computer can
  have more monospace fonts than a row of choices holds. Its list opens as you press it, with
  a check by the font in use, and scrolls once it is long; the pointer or `up` and `down`
  light a line in the accent, as in a menu, and a click, `enter` or `space` uses it. `esc`,
  `tab` or a press anywhere else on the sheet closes it.
- A toast has 12 px corners and padding, and a one-line toast is 40 px tall. Its icon, its
  action and its close button are centered on its first line, the action a small quiet button
  and the close button round like every icon button, both hanging into the padding so neither
  makes the toast taller. The close button sits inside the top right corner, keeping its place
  while it is hidden, so showing it under the pointer moves nothing. A toast with more to say
  sets its first sentence in medium over the rest, as a notification's title sits over its
  text, and an error's "Copy" turns into a check and "Copied" instead of a dimmed button.
- The inbox sets a new event's tab name in medium rather than bold, and a read event's name in
  the quieter text color; the chosen row's age lifts with its words. While anything is new its
  foot has a "Mark all read" button, with `r` in its tooltip.
- A long tooltip, like a toast's whole text, wraps at 320 px instead of running across the
  window, with its key on the first line.
- Settings › Accounts lines its accounts' buttons up down the card: a row with no "Use for
  new tabs" (the account new tabs run on, which says so in a badge) or no remove button keeps
  their places empty. "Open a tab" is a raised button, and so is "Add account…", at the end
  of the card beside what it adds. Account folders found on this computer are rows of their
  own, each with "Add", and "Add all" when there is more than one. The form to add or rename
  an account picks Claude, Codex or Both with a segmented choice, and its main button waits
  at half strength until the name can be an account's: one no other account goes by and whose
  folder no other uses (and a new one, when renaming), with what's in the way said under the
  field as you type. Enter on a name that won't do rings the field in red and says why in red.
- The account list of a workspace or folder marks the account in use with a check at the end
  of its row instead of bolder words and "In use", sets each account's folders in mono, and
  keeps "Add account…" and "Another account…" below a line, each with an icon, the second
  saying it is set by variables. In a tab's account menu the line naming the account it is on
  has a check and reads in full, no longer greyed out like a line that can't be used.
- A race lane in the new tab dialog picks its agent with a raised pill carrying the agent's
  mark and name, instead of a bordered box, and with more than two lanes each lane goes with a round
  button beside its branch to remove it; with two, its place stays empty. In the compare view a lane's state
  is a badge ("Done", "Running", "Failed"), why it failed has a line of its own, and the foot
  says how many lanes there are and how many are still at work. A lane's files say what each
  added and took out in the colors of the diff beside them, a diff Git can't show says so in the middle of the pane,
  and the keep and remove questions put what they will do under their title. "Keep this one"
  and "Remove N worktrees" stay at half strength, unchanged under the pointer, until they can
  be used.
- The mini window's rows are 40 px instead of 48, each with its status mark in the sidebar's
  12 px slot, the tab's name in 12 px and what it waits on or does under it in 11 px, and the
  header and the list share one plane with no line between them. With nothing to list it
  says "All quiet" once, in the middle of the window, instead of in the header too. A waiting
  tab's warm wash stays under the pointer's fill.
- The peek card's screen lies on the terminal's own color across the whole card, and the line
  under it says in words how to go to the tab ("Click or press enter to go to it", with the
  peek key for the next while you hold it), with no keycaps and no line above it. A tab with
  no screen to show says so on the same color.
- All keys no longer spells out `enter` and `esc` in its header, its lines are 28 px like a
  palette's rows, the mouse's lines read like the keys' lines, and the path to keys.json is in
  mono.
- The saved prompt and watch dialogs set their explanation under the title like every other
  dialog, and "Stop watching" keeps to the left, apart from "Cancel" and "Save". The text a
  watch waits for is typed in the interface font. In Settings › Agents a saved prompt's edit and delete buttons
  sit side by side at the end of its line, and "No saved prompts" has a line of its own.
- The window dims the same behind every dialog, palette and sheet, behind the sidebar when it
  opens over a narrow window and behind quick look: more in dark themes, less in light ones.
  Menus, popovers, dialogs, the palettes, tooltips, toasts and a dragged tab have no drawn
  border any more: a one-pixel ring round their edge and short layered shadows lift
  them off the window, as they do on cards and the pane preview while you drag a tab, in every
  theme.
- The interface is set in the system's own font, as native apps are: SF Pro on a Mac, Segoe
  UI on Windows, and on Linux the desktop's own sans (Ubuntu Sans on Ubuntu, Adwaita Sans or
  Cantarell on GNOME, Noto Sans on KDE, when it has a medium weight of its own), in place of
  Funnel Sans, which stays for the "kennel" in the sidebar's header. Rows, menus, buttons,
  tooltips and dialog text are 12 px instead of 13, button labels and segments are medium,
  dialog titles and headings are medium 13 px instead of semibold 15 and 13, the welcome line
  and the settings title 15 px instead of 20, and a palette's search text 13 px instead of 15.
- Ages, counts, sizes, times and percentages are set in the interface font with figures of one
  width, so they still hold still as they change: the memory figure in a tab's header and row,
  how long a tab has worked or waited, a tab's share of its 5-hour window, the selection count,
  the find bar's count of matches, the "lines up" badge on a scrolled terminal, an image
  preview's size, a saved project's tab count and the settings' size readouts among them.
  Keycaps and badges are in it too; mono is kept for paths, branches, ids, commands, code
  with its line numbers, and a tab row's second line apart from its memory figure and timer.
  A saved prompt, and the lines of a session shown in the picker and the library, read in the
  interface font.
- Icons are drawn with thinner lines, 1.5 px on their 24 px grid instead of 2, so they sit
  beside 12 px text as the system's own symbols do.
- A tab's row in the sidebar is one line, 32 px tall, with how long it has waited or worked and
  the marks that need you soon, "Braked" among them, at its end. Settings › Tabs › "Show a
  second line on tab rows" brings back its branch, folder, note, memory and the rest under the
  name. The open tab's row, and the chosen line of every list, palette and the settings'
  sections, is lifted out of its list by a one-pixel ring and a shade along its foot instead of
  a bar beside it. Rows in palettes and sheets are 28 px with 12 px text, headings over them
  24 px in 12 px medium, and sidebar rows sit 2 px apart with 12 px between groups. The pointer
  stays an arrow over rows and a press no longer darkens them; on the sidebar a row under the
  pointer shows its buttons, and brightens its second line, instead of filling. The jump field
  in the sidebar's foot is a pill drawn like the field it opens and names its key in its
  tooltip, and the line between the sidebar and the panes shows only under the pointer, and in
  the accent while you drag it. In Tokyo Night Day,
  Everforest Light and Solarized Light the text is a little darker, so the open tab's name
  reads on its row.
- The welcome is there in one frame instead of rising in three steps, and its recent sessions
  sit on a raised card that, until there are some, says there are none yet in the same place.
  "All keys" under its buttons is a quiet button that opens the key sheet, with its key in
  its tooltip, in place of a row of keycaps, and the keycaps under the recent sessions are
  gone: a recent row's tooltip has its whole title and the key that reopens it. A workspace
  with no tabs while others have some shows the workspaces' icon, its name and how tabs get
  there, without the mark and what kennel found on this computer. The card offering the
  accounts found is raised like the recent sessions instead of outlined.
- The getting started list and its tips sit on cards with 8 px corners. The list's keys are
  quiet text at the end of each line, as a menu shows them, lit by a soft accent pill when
  the mouse did what one does, and its header is 12 px medium, brightening under the pointer.
  A tip's second line is one sentence with its key a step brighter, in place of a keycap.
- Fewer status marks share the waiting color. In themes whose accent is the waiting color, like
  kennel's own, the ring on a row you jumped to is in the text color, and the dot for a turn
  you haven't seen is in the working color. A running tab's dot is gray instead of green, and a
  live session in the picker and the library says "Live" in gray. Buttons, switches,
  checkboxes, focus rings and selections still use the theme's accent.
- Gruvbox Light's accent is Gruvbox's dark blue in place of its orange, so buttons,
  selections and the working spinner stand out on its cream background and no longer look
  like the amber of a tab waiting on you.
- The working spinner is twelve spokes that fade behind the leading one and step round like
  the system's own, in place of an arc that seemed to stutter. It redraws as often as before.
- Text that wraps, like a setting's description, a toast's second sentence and the line under
  a dialog's title, has more room between its lines. The new tab dialog's folders are set in
  the same mono size as every other path.
- Dragging the empty part of the sidebar's header, or the "kennel" in it, moves the window,
  as a title bar does, and a double click there does what one on a title bar does. The window
  moves once the pointer does, so a click there is only a click. While another app is in
  front, that name and the header's buttons turn gray.
- The window opens where you left it, on the display it was on, and full screen or maximized
  again if it was. When that display is unplugged, or too little of the window would be on
  it to drag, it opens in the middle of the main display; on X11, where several monitors
  count as one display, it opens at the top left instead. Moving or resizing it is saved a
  second after you stop. On Wayland the compositor still picks the place.
- On a Mac the window has one 40 px bar in the theme's colors: the traffic lights sit in the
  sidebar's header, in place of the "kennel" there, instead of in a separate strip in the
  system's light or dark above it. With the sidebar hidden, the pane's header makes room for
  them and moves the window too. kennel moves the window itself from that bar's empty parts,
  so a click on a tab row or a button near the top of the window goes straight to it, never
  held to see whether it is a double click and never taken for the start of a drag.
- On a Mac the menu bar has File, View and Help menus too, and find in Edit and bring all to
  front in Window. File lists open session, the library and close window; View quick
  switch, the inbox, the timeline, split and zoom pane and the interface size; Window the
  next and previous tab and workspace. Each item runs what its key does and shows that key,
  the one keys.json gives it if you changed it, and goes grey where it has nothing to act on. Edit has undo, redo and cut for a text field, and its copy,
  paste and select all work in a text field as well as in a terminal.
- A terminal tab on a Mac takes the keys its Terminal and text fields have: `cmd+k` clears the
  screen and the scrollback, keeping a shell's prompt line at the top, `cmd+a` selects all
  the terminal's text, `cmd+backspace` deletes back to the start of the line, `cmd+left` and
  `cmd+right` go to its start and end, and `option+left` and `option+right` move by words,
  whatever "Use option as meta" says. They send the program what shells, claude and codex
  read for these (`ctrl+u`, `ctrl+a`, `ctrl+e`, `esc b`, `esc f`); a full-screen program
  gets home and end, and option with an arrow as before. Edit has "Select all" and "Clear to start". On Linux `ctrl+shift+l`
  clears, `ctrl+shift+a` selects all and `ctrl+shift+backspace` deletes back to the line's
  start; Windows has no free key for them, and keys.json can give them one.
- A tab's "Open folder" and settings' "Open config folder" say "Show in Finder" on a Mac and
  "Open in File Explorer" on Windows.
- On Windows 11 the window's one-pixel edge takes the theme's border color instead of the
  system's gray or accent, and the title bar's text turns gray while another window is in
  front, as the system's own do.
- The panes sit on a rounded island, 6 px clear of the window's edges and of the sidebar,
  which lies flat on the chrome beside it, in every theme. The line under the pane's header
  and the one between the sidebar and the pane are gone: the gap between them is where you
  drag to resize the sidebar, and shows a line only under the pointer. The gap above the
  island moves the window, as the headers do.
- The pane's header sets the tab's name at 12 px in medium weight and its path and memory in
  the interface's own type instead of monospace, and its buttons sit closer together.
- Where the desktop leaves the window's frame to kennel, as GNOME on Wayland does, kennel
  draws one: a short, soft shadow and a one-pixel edge, with every edge and corner resizing the window
  and none while it is maximized or tiled. Its window buttons are round, follow the desktop's
  layout (only close, or on the left, if that is how it is set) and show restore while the
  window is maximized, and a right click on an empty part of the header opens the desktop's
  window menu.
- A narrow sidebar's header makes room by dropping the word "awake" or "selected", then the
  new folder button, then the count, counting what sits at its start (the "kennel" name, two
  or three window buttons on the left, or a Mac's traffic lights), how many digits the count
  has and the inbox's number, so its other buttons stay clear of the pane. At the narrowest
  sidebar the new folder button now goes once a tab is open. A press just inside the window
  at a corner no longer also resizes it.
- On a Mac, and wherever kennel draws the title bar, a click on a tab's "Queued" or
  "Continue at" mark in its header no longer starts dragging the window instead.
- The open tab's name keeps its weight, so it no longer shifts as you move between tabs, and
  its sleep and close buttons show only under the pointer, in the room the end of its row keeps
  for them, like every other row's. The picked section in settings keeps its weight too.
  Everything on a row's second line is one size, so it lines up along one baseline, and how
  long a tab has waited on you is an amber pill. While another app is in front, the edge of
  picked rows turns gray.
- The pane header's more menu hangs from its button, right edges lined up and just below it,
  wherever on the button you click. Menus from a right click still open at the pointer.
- While another app is in front, the open tab's name in the pane header turns gray too.
- The window's title names the open tab first and kennel after it, so where the taskbar,
  alt+tab or the overview cut a long title short, they cut off kennel's name, not the tab's.
- A terminal's columns are a whole number of screen pixels wide, so at 125% and 150% they
  space evenly and box drawing lines meet without seams.
- "340 lines up" over a terminal you scrolled back is a smaller round pill, like the badges
  elsewhere.
- At most two toasts show at once, besides the offer to continue cut-off turns, and a toast's
  action, like Undo, is a quiet button that fills under the pointer instead of an underlined
  link. A new toast sends passing word away before a toast with an Undo or an error, and
  hovering a toast with an action shows its whole text. Mistakes in keys.json fit the two:
  every warning in one, then the first error, counting any others.
- Tooltips are a small raised surface with an edge, like a menu, instead of a near-white block
  in dark themes, their words in the text color, starting below the pointer's arrow instead of
  under it. They wait 800 ms before they show, then open at once on the next control you point
  at while one is up or for 400 ms after it went, so running the pointer along a row of buttons
  reads each in turn. Menus show each line's key as plain gray text at its right end, without
  a box, in the line's own color while it is lit. An empty list's title is a little bolder, and
  its line wraps at a readable width; a palette's empty state has room for three lines.
- Settings, All keys, the inbox and undo's timeline start with the same 44 px header: an
  icon, then the title in one size. The settings title is smaller than before, and the keys
  sheet has an icon.
- On Windows, a dialog's main button comes first in its footer, before Cancel, as in
  Windows' own dialogs, and left and right in a confirm still move to the button on that
  side. On macOS and Linux it stays last.
- All keys' lines are as tall as a menu's, and the new tab dialog's "Recent" heading
  as tall as every other list heading.
- On a sleeping or exited tab's card, the line under the name starts right under it instead
  of 2 px short.
- Undo's timeline reads as a time axis: a thin line runs down the copies with a dot for each,
  the one you picked in the color of the open tab's bar, and a ring for a copy kept before a
  restore, in place of the undo icon. Each copy is two lines: what was about to happen, with
  its time at the right, then what changed since, signed like a diff ("3 changed +1 new −2
  deleted"), new files in green and deleted ones in red, cut off with an ellipsis when they
  don't fit. Times and counts have figures of one width. The picked copy, and every copy while
  a restore's preview is up, doesn't light up under the pointer, since clicking it does nothing.
- Undo's timeline fills the same frame as settings and the library, so reading the copies,
  a copy's files, a preview and an empty folder are all one size. The files that differ now
  are grouped under "Deleted since" (in red), "Changed since" and "New since" (in green),
  each with its count, instead of a badge on every line, and a new file's box is at half strength
  until "Also remove files that are new since" is ticked. "Copy as Markdown" is a quiet button
  beside the copy's name, "Undo this turn…" sits beside the restore button, and with nothing
  to put back the restore button stays at half strength instead of going away. A branch or
  stash entry lost since a copy has a branch mark and a smaller "Bring back", and what a copy
  didn't keep an info mark. Reading the copies and comparing with the folder show a spinner;
  while a restore runs, the footer says "Putting the files back…" with Back and the restore
  button at half strength; and a preview that couldn't be worked out says why in the middle of
  the sheet. A preview's line gives a file's new name, or why it is left as it is, after its
  path in a quieter tone, and its headings of what goes are in red. The folder in the header
  is in the interface's type, as in the pane's header.
- While you drag the window's edge, the open tab's text follows at once and its program hears a
  new size at most every 100 ms and once when you stop. Tabs you can't see take the new size
  when you go to them.
- Reading back while claude redraws its whole screen keeps your place: when a program clears the
  scrollback and prints the same lines again, the view goes back to them instead of to the end.
- Clean copy: text copied from a tab has no spaces at the ends of its lines, and from a claude tab
  none of the indentation claude's layout adds, while a code block keeps its own.
- Packages for any distro (`.tar.xz`), Debian and Ubuntu (`.deb`), and Fedora and openSUSE
  (`.rpm`), and a one-line install: `curl -fsSL https://getkennel.dev/install.sh | sh`.
  When there is no release to download yet, it says "no kennel release is published yet",
  not that it couldn't reach GitHub, which it says only when the network is the problem.
- On Windows, installing again over an old kennel moves the old copy aside first and deletes it
  only once the new one is in place, so a file in use or a move that fails leaves your old
  kennel as it was instead of none at all. Not tried on a Windows PC yet.
- On Windows, tabs run on kennel's own copy of ConPTY, beside the app, instead of
  the older one Windows ships.
- On Windows a terminal tab copies and pastes as the system's own terminals do: with text
  selected, `ctrl+c` or a right click copies it and clears the selection; with none, `ctrl+c`
  still goes to the program and a right click pastes. `ctrl+v` pastes too (keys.json can take
  it away), and claude keeps `alt+v` for pasting images. A program that uses the mouse still
  gets the right click. Not tried on a Windows PC yet.
- kennel never saves over a file of yours it couldn't read. A `tabs.json`, `closed.json`,
  `agents.json` or `desktop.json` that is broken is moved aside to `.bad` and kennel says so.
  One it can't read for a moment (a failing disk, or another program holding it) stays where
  it is, untouched until kennel starts again, and kennel says so; for `desktop.json` that
  means every setting is at its default until then, undo and the brake for while you're away
  too, and the warning says that as well.
- A setting in `desktop.json` that kennel can't read (a step a newer kennel added, or a hand
  edit) is at its default alone, and the others load as you set them. Saving keeps it as
  written until you change that setting in kennel, and keeps a setting kennel doesn't know
  at all. A file saved with a byte order mark, as some Windows editors do, reads as it is,
  `keys.json` included.
- An empty `keys.json` says so, and changing a key in settings keeps a line of `keys.json`
  that kennel can't read (a typo, or a key only a newer kennel knows) as you wrote it, so
  it's still there to fix.
- A new codex tab learns its session once codex has started working: on macOS, and in
  testing on Linux, by the rollout its own codex holds open, so two codex tabs opened a
  second apart in one folder, or a codex started in a terminal there, no longer leave it
  guessing; on Windows, and wherever its open files can't be read, only when no other
  session that began in its folder since the tab opened could be it. A codex tab follows
  codex's `/new` and `/resume` the same way, and never a `codex exec` or sub-agent its codex
  starts. One whose session kennel never learned wakes into a new session and says so.
- The folder dialog asks for a full path (`~/` works) for `CLAUDE_CONFIG_DIR` and
  `CODEX_HOME`, since claude and codex would read a relative one from each tab's folder.
- A claude or codex tab remembers which account its session is under. Moved out of the
  folder that sets that account, by a drag, a key, its folder being deleted or a change to
  the folder's environment, it says so, and waking it finds the session where it is instead
  of starting a blank one under the other account: its card offers "Move back" and "New
  session", and moving back to a folder in another workspace takes the tab there. Deleting
  the folder or saving the new environment asks first. Its "Copy resume command" names the
  account the session is under, so the command never starts a blank one under the same id.
  Looking for a codex session moved off its account no longer holds up the window: kennel
  looks in the day folder its id names first, and walks the rest of `sessions/` in the
  background while the tab waits asleep.
- A link to a `file://` address in a tab opens like a file path does, in your editor (or
  shown in its folder when no editor is found), and its card names the file, since the
  link's text may say something else. A link to a folder, or to no file at all
  (`file://host/`, `file:///`), opens nothing. It is never handed to the system to open,
  which for a script or an app would run it, and on Windows would sign in to another
  computer named in it.
- A plain click opens a link, a path with a line or an image in a tab, with the underline
  and the hand showing on hover, also in an agent's tab while it uses the mouse, as claude
  does when it takes the mouse; `⌘-click` (`ctrl+click` elsewhere) works too. A
  press that drags still selects, or goes to the agent, and opens nothing. In a shell tab a
  program that uses the mouse, like vim or tmux, still gets plain clicks on links in its
  text, and only the links it marks itself open on one. Settings › "Open links with a plain
  click" turns it off.
- Pressing `⌘` (`ctrl` elsewhere) alone with the pointer resting on a tab underlines what a
  click would open there, plain file names too, and shows its card, without moving the
  mouse; letting go takes away what only that key found.
- What a program in a tab copies (OSC 52), as vim's `"+y`, tmux and codex do, also over
  ssh, lands on your clipboard, up to 1 MB at a time, with a toast saying how much and from
  which tab. Programs can never read the clipboard. Settings › Tabs › "Let programs copy to
  the clipboard" turns it off.
- On Linux and macOS only you can open kennel's state folder and read its files, the
  variables your folders give their tabs included, and a folder an older kennel left
  readable is closed when kennel starts.
- On Linux and macOS a running kennel answers `kennel-desktop open`, `quit` and the status
  line's usage reports only from your own user, asked of the socket itself, so someone
  else on the machine can't quit your tabs even where the umask leaves the socket open
  to a group.
- A program in one of kennel's tabs can't drive kennel through its socket. kennel asks the
  system which process sent a request (its parents, the four variables kennel sets on its
  tabs, and the process responsible for it on macOS, its cgroup on Linux, the tab's job
  object on Windows). From a tab, `open` and `why --open` open nothing until you say yes in
  the window. The question names the tab by its processes and shows the whole task, the
  name, the sidebar folder and its account, or the session's title from its transcript, and
  under the task its size, saying so when part of it is below the box. A tab's request is
  refused when its task has more than two blank lines in a row or a run of more than 40
  spaces, when any field it sends has a character that shows as nothing or turns text round
  (bidi controls, zero-width characters, tags, variation selectors, though not the joiner
  and variation selector inside an emoji like ❤️ or 👩‍💻) or more than two marks piled on one
  letter, and when a session is in a folder that is neither kennel's own account nor a
  workspace's or a sidebar folder's. The session title from the transcript and the asking
  tab's name, both of which a program can write, show any such character as its code
  ("[U+202E]") instead, and so does the "Open anyway" question that can follow a yes. A
  double quote in a name the question quotes shows as its code too, so the name can't end
  its quote early. The question starts on "Don't open", takes no yes and no move of the
  focus until it has been on screen for a second and no key or click has gone down for a
  second (a click on the question or around it counts), its yes button dimmed until then,
  and `y` doesn't answer it; one
  question at a time, and none from a tab for a minute after you said no. `quit` from a tab
  is refused, and a `quit` from anywhere, `--force` included, now asks in the window while
  tabs run, held the same way and not answered by `y` either, since a program can ask the
  system to start a command kennel can't tie to its tabs (`launchctl submit`,
  `systemd-run`, a scheduled task). Such a command can still open a tab without asking. A
  claude tab's usage reports count only for the running claude tab whose secret
  (`KENNEL_TAB_TOKEN`) they carry, on the account it was started on, and the secret is
  forgotten when the run ends; any program running as you can still read it from that tab's
  environment. Your own `KENNEL_STATE_DIR` or `KENNEL_JOBS` no longer makes a terminal
  count as a tab. Bringing the window up and `tabs`, `waiting` and `events` work from tabs
  as before. Tried on a Mac; Linux and Windows are in testing.
- A file a link names opens in a terminal editor with its name handed to the editor as it
  is, never typed into a shell, so a name made to look like a command can't run one. On
  Windows, where it is typed, and for files dropped on a tab, the name is quoted the way
  that tab's shell reads quotes: fish, PowerShell and nushell each their own way.
- Pasting a screenshot (`cmd+v` on a Mac) in a claude or codex tab attaches it: with only
  an image on the clipboard, kennel presses the key the agent reads images with (`ctrl+v`,
  or `alt+v` for claude on Windows; codex on Windows is in testing). In other tabs kennel
  sends nothing, and a note says to press that key if the program reads images itself.
- A first run that shows you around: a welcome that says how many Claude and Codex sessions
  kennel found on this computer and reopens the newest with `enter`, a getting started list
  at the bottom of the sidebar that ticks off the basic keys as you use them and then undo,
  who wrote a line and setting a brake, and one-time tips the first time you meet something
  (a status mark, sleeping, folders, the switcher, earlier sessions in a folder, the first
  copy undo keeps, a tab's share of your 5-hour window, three agents running at once). Each
  tip shows once, and Settings › Tabs turns them off. Empty session lists and the inbox say
  what fills them and which key starts.
- Every button, switch, segmented choice and stepper works from the keyboard. In a dialog,
  menu or popover `tab` and `shift+tab` go round its controls and never behind it, `enter`
  or `space` presses one, and `esc` closes it and gives the keys back to where they were.
  `ctrl+f6` (`cmd+f6` on a Mac) takes the keys from the terminal to the window's buttons and
  back. Settings goes down the page control by control, with `down` from its search field
  to the themes. A solid focus ring, tested for contrast on every theme, shows where the
  keys are once you use the keyboard, only while kennel's window is in front: behind another
  app the keys stay where they were with no ring or lit field showing it.
- Buttons, switches and choices have names and roles for screen readers, not yet tried with
  one.
- A tab whose program crashed says "Exited with code N" in the sidebar's tooltip and the
  session list as well as on the card, so it reads apart from one that quit cleanly
  ("Exited") without its color.
- A toast stays while the keys are on its button, so an Undo you reach with `tab` is still
  there when you press it.
- Menus and their submenus stay inside the window: an earlier session's long title is cut
  off instead of running the submenu past the edge, and the submenu opens on the side with
  room, level with its line even in a menu pushed up from the window's bottom.
- The pane header keeps the path's folder in view beside a tab name in Chinese, Japanese,
  Korean or with emoji, which it used to count as half as wide as they are drawn.
- The new tab dialog says which sidebar folder the tab goes in ("In the Work folder"), with
  "Change" to pick another folder of the workspace or none. When the active folder's
  variables set something, such as another Claude account, a path outside where its tabs
  work no longer joins that folder and that account: it goes in the folder whose tabs work
  closest to it, or in none. A folder that sets no variables is joined as before. Not yet
  checked on the real screen.
- A claude tab's share of your 5-hour window still counts the sessions it left with `/clear`
  after kennel starts again, read from the record claude writes into the old transcript, so
  its brake no longer lets it spend its share twice. Only transcripts written in the window
  are read, once per project, and a tab asleep is looked at when it wakes. Nothing new is
  stored. A codex tab's
  sessions from before the restart still aren't counted.
- On macOS, working in another app counts as being here for the away brake and the reserve:
  away now means no key or click in any app, as the system says, so they no longer treat
  the tab you just left as abandoned while you work in your editor. A locked screen counting
  as away on macOS is in testing. On Linux and Windows only keys and clicks in kennel count,
  as before.
- Programs in a tab no longer get the activation token kennel was launched with
  (`XDG_ACTIVATION_TOKEN`, `DESKTOP_STARTUP_ID`), which was spent on kennel's own window.
- Switching tabs no longer waits for the disk: `tabs.json` is written by a thread of its own,
  as `desktop.json` already was, and quitting waits for it so nothing saved is lost. A save
  that fails says "Couldn't save your tabs" once, and says so again when saving works.
- Waking a claude tab looks through `~/.claude/projects` for its transcript once, not
  several times: where each transcript was found is remembered while kennel runs and
  checked first, and one that has gone from there is looked for again.
- Reopening a closed codex tab no longer reads through all of `~/.codex/sessions` while the
  window waits: its account is found from the day folders its session id names, and a
  session only a full search finds is looked for when the tab wakes, off the window's thread.
- The race compare view finds each lane's transcript off the window's thread, so it no longer
  stutters each time a lane's agent reports.
- A long diff in the race compare view scrolls smoothly: only the lines in sight are drawn,
  and the diff is read into lines once, when it arrives. It has a scrollbar, and starts at
  the top for each file picked.
- The timeline draws only the moments in sight, so a folder with hundreds of copies opens and
  moves as quickly as one with a few, and it opens scrolled to the copy picked.
- A long sidebar builds only the rows near what shows, so a window with many tabs draws as
  quickly as one with a few, and a working tab scrolled out of sight no longer redraws the
  window for its spinner. The active tab, a row being renamed or dragged and the folder a
  drag would drop into are always there.
- Pressing tab in the new tab dialog's folder field never freezes the dialog: the folder is
  read off the window's thread, and only names that match are looked at, so a big folder,
  a network mount or a disk asleep no longer holds it up. A link to a folder still completes.
- Opening the settings no longer waits while kennel looks for editors: PATH is searched once,
  off the window's thread, and the editor field's chips and suggestion appear as soon as it
  is done.
- An open tab menu looks at the tab's folder once, as it opens, and the library looks for the
  files a session changed while it reads the transcript, so neither asks the disk on every
  frame. A folder on a network or a disk asleep no longer makes them stutter.
- A tab left waiting on you overnight no longer wakes kennel every minute: its "Waiting 14h"
  is redrawn when it would read differently, once an hour after ten hours and once a day
  after a day. Working tabs still count each minute.
- "Commit by session" lists the first 8 files of each commit and of the new files left out,
  then "12 more files", which lists the rest when clicked, so a plan with thousands of files
  scrolls smoothly. Every file still goes in its commit.
- The welcome looks for Claude Code and Codex again when you come back to the window or
  change your agents, so one installed while kennel is open shows up, with its sessions,
  without a restart.
- A program that prints nothing when it starts (a REPL with no banner, a script reading its
  input) no longer stays behind "Starting" with a spinning mark: after 3 seconds, or 10 for
  claude and codex, its terminal shows and its mark says it runs.
- The sidebar docks beside the terminal only while that leaves the terminal at least 480 px
  wide; in a window too narrow for both it hides or floats as it does under 720 px, and
  dragging its edge while docked stops at that point.
- An empty list's title quotes at most 32 columns of what you typed, so a pasted error or
  path no longer spills its title out of the palette.
- Workspace names in the sidebar's strip, the account in the pane's header and the account
  and branch on a tab's row are measured as wide as they draw, so Chinese, Japanese or
  Korean names no longer overflow the strip or get cut short with room to spare.
- Session titles, and the names you paste for a tab, folder or workspace, leave out terminal
  color codes, control characters and the invisible marks that turn text round or hide it,
  so a first prompt that pasted colored output no longer names its tab with boxes or
  reversed text.
- With no session to reopen, or neither Claude Code nor Codex installed, the welcome no
  longer offers "Open a session", which led to a picker that only said so again; without
  an agent, "Add an agent" takes its place beside "New tab".
- When Git isn't installed, making a worktree, a race or commits by session says "Git isn't
  installed. Install it, then try again" instead of a raw system error, and on a Mac without
  Apple's command line tools it says to finish the install macOS opened.
- A folder whose name is cut short in the sidebar shows the whole name in a tooltip, as a
  tab's row does.
- The undo and race sheets cut a long tab name or task off with "…" at the top instead of
  running it past the sheet's edge, keep room for the folder beside it, and show the whole
  title in a tooltip when it is cut.
- Who wrote this and the library shorten a long path from its start, as the picker and the
  pane header do, so a file's name and line number and a session's last folder stay in view,
  with the whole path in a tooltip.
- On Windows, the race, undo and commit sheets put their main button first in the footer,
  as every dialog does there. The footers of all three now share one height, padding and
  spacing between buttons.
- Every sheet (keys, settings, the library, who wrote this, undo and a race) starts at the
  same height in the window, and settings, the library and who wrote this are the same
  height, so moving from one to another no longer shifts the top edge.
- The library's sessions and a race's lanes, files and worktrees to remove light up under
  the pointer as the picker's and undo's rows do, and a race's selected row is lifted out of
  its list as every other list's is.
- The small buttons in the sidebar's header, the recent sessions card and the library share
  one size and fill: the library's "Continued from" and "Continued in" links are as tall as
  the others, and its folder chip's edge firms under the pointer as every chip's does.
- In a race's new tab dialog, `tab` reaches each lane's agent and the "Side by side" switch,
  and screen readers name them; `enter` or `space` moves a lane to the next agent and a
  shift-click to the one before. "Side by side" is the same row as the dialog's other
  switches, and the agent button has the edge of the fields beside it.
- The frame that shows where a dropped file goes in a pane is drawn on whole pixels, so it
  stays sharp at an interface size of 125% or 150% like the focus rings.
- The account and saved prompt keys close a sheet in front and wait under a form like the
  other commands. The list of accounts a workspace or folder picks from lights its rows
  under the pointer, Settings › Accounts keeps the end of a long folder in view, the saved
  prompt and watch dialogs' switches are the same row as the new tab dialog's, and a
  tabs.json that can't be saved says so once and again when saving works.
