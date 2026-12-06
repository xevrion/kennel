# Privacy

Kennel collects nothing about you. Its own code opens no network connections, sends no
telemetry or crash reports, and has no account to sign in to. Nothing about your machine,
your sessions or how you use Kennel leaves your computer because of Kennel.

The agents in your tabs are another matter: `claude`, `codex` and any other CLI you run talk
to their own servers exactly as they do in any terminal. Their privacy policies cover that.
One of those is started by Kennel itself: when the usage popover (`Alt+L`) opens, at most every
5 minutes, Kennel runs `codex app-server` to ask for your Codex limits, the way Codex's own app
does, and Codex asks OpenAI with its own login. No prompt is sent and nothing goes to a model.
Without a `~/.codex` folder it is never started.

The count on the app icon stays on your computer too: on Linux Kennel says it on your own
session bus, where any program of yours can hear it (a dock does), and it is a number only,
with no tab names. With the sound setting on, Kennel plays its own two sounds,
which it carries inside the app, and first asks whether you have notifications paused: on
Linux it reads the notification server's `Inhibited` property and GNOME's `show-banners`
setting (running `gsettings`), then starts the first of `pw-play`, `paplay`, `aplay` and
`canberra-gtk-play` that plays the sound's file; on Windows it asks
`SHQueryUserNotificationState`. The buttons beside the setting play them without asking. Nothing
of the answer is kept. At start on Linux Kennel asks the desktop's settings portal, on your
session bus, what a double click on a title bar should do (GNOME's
`action-double-click-titlebar`), and keeps the answer in memory only. It also reads whether
the system asks for less motion, at start and when the setting changes: the portal's
`reduced-motion` and GNOME's `enable-animations` through the same portal (and its
`SettingChanged` signal) on Linux, and NSWorkspace's reduce motion setting on a Mac. On
Windows it reads `SPI_GETCLIENTAREAANIMATION` at start and each time its window comes to the
front. That answer is kept in memory only too.

## What Kennel Keeps

Everything Kennel stores is in one folder on your machine:

| System | Folder |
|---|---|
| Linux | `~/.local/state/kennel` (or `$XDG_STATE_HOME/kennel`) |
| macOS | `~/Library/Application Support/kennel` |
| Windows | `%LOCALAPPDATA%\kennel` |

`KENNEL_STATE_DIR` moves it anywhere else. On Linux and macOS only your user can open the
folder (mode 0700) and read Kennel's files in it (mode 0600); Kennel closes a folder an older
Kennel left readable when it starts. On Windows your own `%LOCALAPPDATA%` is closed to other
users already. In it:

- `tabs.json`: each tab's name, folder and place in the sidebar, program, session id, note,
  its brake if you set one (a percent, and whether of the 5-hour window or the week), the
  name of the file that holds its last screen, for a Claude or Codex tab the path of the
  account folder its session last ran under (`~/.claude`, or where `CLAUDE_CONFIG_DIR` or
  `CODEX_HOME` pointed), and for a forked tab whose fork Claude hasn't
  written yet, the id of the session it was forked from; for a shell tab, the command a
  program in it reported to resume itself (OSC 7577, below), which holds the program's
  arguments and folder as it sent them, so a file's name or a session id in it is stored,
  and the folder the system saw the program in when it sent none;
  the pane it is in while the window
  is split, and the split's layout (each column's share of the width, where its two panes
  divide, and which pane had the keys); once you make a second workspace, each workspace's
  name, its own layout, which one each tab and top folder is in, and which one was on screen;
  the environment variables you gave a workspace (values included, as you typed them) and the
  account name you gave it, if any, which a lone Main is written for too once it has them;
  and your folders, with the folder each one sits in, the account name you gave it if any,
  and the environment variables you gave it, values included, as you typed them. Those can
  be secrets, such as an API key for a second account. A race's folder also keeps its record:
  the task (with anything that looks like a key masked), the checkout it started from, its
  base commit and branch, when it started, each lane's branch, worktree folder, agent and the
  folder or workspace whose account it runs on, and which lane you kept. For qwen, pi and
  goose tabs the session id is one Kennel made and gave the agent when the tab started;
  Kennel reads none of their files. A new session that was still waiting for undo's first
  copy when it slept or Kennel quit also keeps the task you typed for it, until its agent
  runs. A snoozed tab keeps until when (`snoozed_until`, the time in seconds since 1970) or
  that it waits until you open it (`snoozed_until_opened`), so a restart keeps the snooze.
  A Claude or Codex tab put on an account of its own keeps that account's folder
  (`chosen_account`).
- `screens/`: the last screen of each sleeping tab, its text and colors, so you can see what it
  was doing, on its card and when you peek at it. Peeking at a running tab copies its screen
  in memory only while the card is up, and keeps nothing once it closes.
- `closed.json`: the last 20 tabs you closed, so `Ctrl+Shift+T` can bring them back, with what
  `tabs.json` keeps of each. A new session closed while it still waited for undo's first copy
  keeps the task you typed for it there too, so reopening it starts it with that task.
- `desktop.json` and `keys.json`: your settings and your own keys. `desktop.json` also keeps
  the accounts you added in Settings › Accounts, each a name and its Claude and Codex
  folders (`accounts`), and the account new tabs run on (`default_account`), as paths only;
  the window's size and place, the id your system gives the display it was on, and whether
  it was maximized or full screen, when Kennel last ran, the day it last offered to pick up
  your sessions, the name of the agent you last opened a tab with (for the new tab dialog's
  row), the brake for while
  you're away, the share of the 5-hour window you keep for yourself, whether the loop
  stop is on, after how many minutes a waiting tab reminds you (`remind_after_min`),
  whether finishing and waiting tabs play a sound (`sound`, on for a new file) and the app icon counts the
  tabs waiting on you (`badge`), whether the mini window is up and where it was (`mini`,
  `mini_x`, `mini_y`, and `mini_display`, the id of the display it was on), and
  how far you got in getting started and which tips you've seen, and the terminal's font
  family, line height, cursor, blink and scrollback length from Settings › Terminal, and
  your saved prompts (`prompts`), each with its text and whether enter goes after it. To
  offer the fonts there, and to pick the interface's font, Kennel lists the font families
  installed on this computer as it starts and keeps their names in memory only; on Linux it
  also reads `XDG_CURRENT_DESKTOP` to try that desktop's own sans first.
- `sets.json`: the project sets you saved from a folder's menu. Each keeps the folder it was
  saved from, the environment variables of that folder, values included, as you typed them
  (those can be secrets, as in `tabs.json`), and for each tab what it runs, its folder under
  that one, its name, note, brake, pin and any task you wrote in. No session ids.
- `agents.json`: agent CLIs you added yourself, and the ones Kennel knows that you opened a tab
  with, each with the commands it runs. Kennel writes a known agent's commands as it ships
  them, and keeps the id lines it uses for Qwen Code, Pi, goose, Grok Build and GitHub Copilot CLI out of the file.
- `sounds/`, on Linux: Kennel's two sounds, `done.wav` and `needs-you.wav`, written the first
  time each plays, since the programs that play sounds there read a file. They are the same
  as the ones inside the app, and nothing of yours is in them.
- `statusline/`, on Windows: the `--settings` file Claude tabs start with, which names Kennel's
  status line bridge and keeps your status line's padding, refresh interval and whether it
  hides the vim mode indicator.
- `tabs.json.bad`, `closed.json.bad`, `agents.json.bad`, `sets.json.bad` and `desktop.json.bad`: a file of
  these Kennel found broken, moved aside as it was so nothing is saved over it (with the time
  added, as `.bad.<seconds>`, when there is one already). Kennel says so when it moves one,
  never reads them again and never deletes them; delete them yourself once you've looked.
- `snapshots/`: **copies of your project files**, for undo. Before an agent tab starts and while
  its agent works, Kennel copies the files under the tab's folder that Git's ignore rules don't
  exclude, read even in a folder that isn't a repository (not `.git`, not files over 50 MB, not
  what Settings › Undo › “Leave out” names) into
  `snapshots/<folder key>/`, each file's contents kept once and compressed, with a record of when
  each copy began and finished reading the folder and which tab, agent and session id was about to work (for a copy the
  tripwire took, the first 60 characters of the command on one line, with what is plainly a
  key, a token or a password masked), in a Git repository the name and commit id of each branch and each stash entry's
  commit id and message, and a file naming the project folder. Anything in your project is
  copied this way, secrets in files Git doesn't ignore included. They take at most what Settings › Undo › “Room for each folder's copies” allows
  per folder (2 GB to start with). Settings › Undo turns the copies off and clears them all, and
  deleting `snapshots/` does the same. **The copies include files like `.env` that Git doesn't
  ignore**, with whatever keys are in them. They are kept only on this computer and never sent
  anywhere, and only you can read them: on Linux and macOS `snapshots/` is mode 0700, and on
  Windows it is in your own `%LOCALAPPDATA%`, which other users can't open (an administrator
  can, as with any of your files). To keep a file out, add it to `.gitignore` or to Settings ›
  Undo › “Leave out”, which starts with SSH private keys (`id_rsa`, `id_ed25519` and the like,
  not their `.pub` halves), `*.pem`, `*.key`, `*.p12`, `.npmrc`, `.netrc` and `.pypirc`; a
  list an earlier build saved and you never changed gains them. `*.key` also matches slide
  decks saved as `.key` on a Mac, so take it off the list to keep them. Kennel keeps no copies of folders made for keys
  and tokens: a tab in `~/.ssh`, `~/.aws`, `~/.gnupg`, `~/.config/gcloud`, `~/.kube`, `~/.azure`, `~/.docker`,
  `~/.password-store`, `~/.config/gh`, `~/.local/share/keyrings`, `~/Library/Keychains` or
  Windows' `Credentials` and `Protect` folders, in a folder inside one or holding one (such as
  `~/.config`), in your home folder itself or at the top of a disk gets none, and says so once.
  On macOS `snapshots/` carries Time Machine's exclusion mark (the one `tmutil addexclusion`
  sets), so Time Machine leaves the copies out of its backups; other backup apps may not read
  it. On every system `snapshots/CACHEDIR.TAG` tells backup tools that follow that convention
  to pass the copies over. Linux and Windows have no mark that every backup tool reads, so
  there a backup of your home folder made by a tool that ignores the tag includes the copies
  unless you leave out Kennel's state folder yourself.
- `drill/`: only while `kennel-desktop drill` runs, a throwaway project of files Kennel makes
  up, its copies, and a stand-in's transcript with made-up token counts. The drill removes it
  when it ends (`--keep` leaves it). It holds nothing of yours, and its report is only printed.
- `mid-turn.json`: the program and session id of each Claude tab whose agent is working or
  waiting on you right now, and whether it waits, so that after a crash, a power cut or a
  quit the next start can offer to continue the turns that were cut off. It is rewritten
  whenever that changes, gone when no agent is mid-turn, and read and removed at the next
  start. Nothing else is in it.
- A lock file and a socket (a named pipe on Windows) so a second Kennel finds the first.
  The same socket answers `kennel-desktop tabs`, `waiting` and `events`, which tell a
  script your tabs' names, folders, agents, session ids, states, what a waiting tab asks and
  each tab's share of your 5-hour window. Kennel answers them only for your own user, and
  only on that socket: nothing listens on a network port, and nothing it answers can change
  a tab. With no Kennel running, `kennel-desktop tabs` reads `tabs.json` and changes nothing
  in it. `kennel-desktop open` asks on the same socket, again only for your own user, for a
  new tab: its folder, what it runs, its name, its sidebar folder and the task it starts
  on. The task goes to the agent as its first message, or is typed into a shell without
  enter, and is kept only as a task typed in the new tab dialog is (see `tabs.json`). To
  check an agent's name before it asks, `open --agent` reads `agents.json` and changes
  nothing in it.
  To tell you from a program in one of its tabs, Kennel asks the system about the process
  that asked it to open a tab or a session or to quit: its parents, the four variables
  Kennel sets on its tabs (`KENNEL`, `KENNEL_TAB`, `KENNEL_SOCKET`, `KENNEL_TAB_TOKEN`) if
  its environment has them (nothing else of it), and on macOS the process responsible for
  it, on Linux its cgroup, on Windows whether a tab's job object holds it. It keeps none of
  it once it has answered. A request from a tab opens nothing until you say yes in the
  window, and a quit from a tab is refused. For a session asked for this way, Kennel reads
  its transcript's title to show in the question.
- A secret for each run of each tab, `KENNEL_TAB_TOKEN`, made from random bytes when the
  tab starts and kept in memory and in that tab's environment only, never on disk, and
  forgotten when the run ends. A Claude tab's status line sends it with its usage report,
  and Kennel counts the report only for that tab, on the account it started it on. It is
  not hidden from your own programs: any program running as you can read a tab's
  environment, this secret included.

Delete the folder and Kennel starts fresh. Closing a tab never deletes a transcript: those
belong to Claude and Codex.

## What Kennel Reads

- **Your session transcripts**, from where Claude and Codex keep them (`~/.claude/projects`,
  `~/.codex/sessions`, and `~/.codex/archived_sessions` for the Codex sessions you
  archived), to list your sessions in `Alt+G` and to search inside them. The search
  index lives in memory only and is never written to disk. The same search looks through
  what your tabs printed, in each awake tab's scrollback in memory and in the last screens
  sleeping tabs already keep; what it finds is kept only while the picker is open and never
  written anywhere. A tab you watch for some text (“Notify Me When It Prints…”) has its new
  output read for that text as it arrives, and nothing of it kept; the text you typed, and
  the line in the inbox and the notification that say it showed up, are in memory only and
  gone when the tab stops or Kennel quits. Like any notification, your system may show it on
  the lock screen. The session library
  (`Alt+Shift+G`) reads them too, for what a session did (its prompts and answers, the files
  it edited and the commands it ran), and keeps that in memory only until Kennel quits.
  The welcome counts the sessions it found, in memory only.
  The picker's preview reads the highlighted session's first prompt and last few messages
  (the start of its transcript and its last 2 MB) and keeps them in memory only until the
  picker closes. Copying a session's id or transcript path puts only that on your
  clipboard, and forking one starts Claude on it; Kennel writes nothing of either, other
  than the original's id in `tabs.json` until the fork has a transcript.
  “Continue In…” reads the session's transcript as the library does, and the branch from
  its project's `.git`, to write the new tab's task; the text stays in memory, with
  secrets masked, until the new agent gets it as its first prompt, the way a task you type
  would. The transcript the text names is not masked. That agent sends the text, and
  whatever it reads from the transcript, keys you pasted included, to its own provider
  like anything you ask it.
  For the sidebar's “Elsewhere” group, Kennel reads the end (the last 1 MB) of each Claude
  transcript written in the last 10 minutes that no tab has, to tell whether that session
  is working or done; it keeps that in memory only, and `desktop.json` keeps only whether
  the group is shown and folded.
  For the earlier sessions under “Session” in a Claude tab's menu, and the “Continued from” and “Continued
  in” links in the library, Kennel reads the end (the last 256 KB) of each Claude
  transcript in that session's project folder, when the menu opens or a session is
  selected in the library, for the records Claude writes at a `/clear`; it keeps the
  sessions it found in memory only and writes nothing.
  “Copy Last Answer” reads the session's transcript as the library does, and puts the agent's last
  answer on your clipboard only when you ask for it; Kennel keeps no copy of it.
- **The programs running on your computer**, when you open a session no tab has (from the
  sidebar's “Elsewhere” group, the picker, the library, the welcome, “Who Wrote This?”,
  `why --open`, an earlier session under “Session” in a tab's menu or the session Kennel is started with),
  when a closed Claude or Codex tab is put back, when a sleeping Claude or Codex tab wakes
  (and the one Kennel opens on as it starts, and those “Continue Them” wakes), and for the
  offer of yesterday's
  sessions once as Kennel starts and again when you take it: their names, parents,
  command lines and folders (yours only on Linux and macOS; on Windows the command line and
  folder only of programs named like Claude, Codex, node, bun or deno), to tell whether a
  Claude or Codex may have that session open, and which terminal it runs in. For a Claude
  running in another folder, Kennel also reads the `.git` file or folder above it and above
  the session's folder, to tell whether they are worktrees of one repository. For a tab that
  wakes, Kennel also reads when the session's transcript was last written, and on Linux and
  macOS the files each Codex holds open, in a terminal or in another Kennel tab, to tell
  whether it has that session's rollout. It is read once each time (a few times in a row,
  for up to 3 seconds, right after the tab slept), used at once and kept nowhere. After
  “Open When It Quits”, Kennel also holds a watch on the one process the question named,
  which the system ends when that process quits; it reads nothing more of it, and the watch
  goes when Kennel quits.
- **A race's worktrees**, for the compare view: Kennel runs Git in each lane's worktree to
  read what it changed against the base (`git diff`, `git status`, `git log`, the untracked
  files that aren't ignored) and reads each lane's transcript for the commands it ran. It
  writes to your repository only when you start a race (`git worktree add`), on “Keep This
  One…” (a ref under `refs/kennel/race/`, then `git cherry-pick` and `git apply` in your
  checkout) and on “Remove” (`git worktree remove`, and `git update-ref -d` for a branch
  still at the base), and only what the question listed. Nothing is sent anywhere.
- **The files in your project, and the edits in your transcripts**, for
  `kennel-desktop why` and “Who Wrote This?”: they read the file you ask about, the edits
  and file reads your sessions made in that project (and the prompts you typed in them), and
  your Git worktree list, and match them up to say which session wrote each line, and
  (`why --was`, “Removed or changed here”) which lines a session took out, printed or shown as the
  transcript recorded them, with anything that looks like a key masked.
  “Who Wrote This?” also lists the names of the open tab's project files (leaving out what
  Git ignores) to find one by, and keeps what the transcripts said in memory until Kennel
  quits, so the next lookup is quicker. `kennel-desktop why` reads Kennel's own `tabs.json`
  for the second accounts your workspaces and folders point to, and `desktop.json` for the
  accounts you added, and changes nothing in either.
  All of it happens locally and in memory; nothing is stored or sent anywhere.
- **The names of the folders in your home folder**, when Settings › Accounts opens and on a
  first run's welcome: Kennel lists your home folder and, for each folder named
  `.claude-*`, `.claude_*`, `.codex-*` or `.codex_*`, asks whether a `projects/` or
  `sessions/` folder is in it, to offer it as an account. It opens no file in them, reads no
  login, and keeps what it found in memory only. An account you add whose folder has
  never held a session says “Not signed in yet” from the same look.
- **The one folder made for a Codex account you add**: Codex won't start on a `CODEX_HOME`
  that isn't there, so adding a Codex account makes that folder (`~/.codex-NAME`), empty,
  only when it is missing. Kennel writes nothing inside it, and never removes it. For
  Claude, Kennel makes nothing; Claude makes its folder on its first run.
- **Whether Codex's shared server runs for an account**: for a new Codex tab whose own
  processes hold no rollout, Kennel asks whether `app-server-daemon/daemon.pid` or
  `app-server-daemon/app-server.pid` is in the account's Codex folder, to know it should
  find the tab's session by its folder and start time. It opens neither file.
- **The Claude or Codex version each transcript names**, read with its edits and token
  counts, to tell a format Kennel was checked on from a newer one. The range it was checked on
  is built into Kennel; it looks nothing up, and the version is kept in memory only.
- **Your Git repository, for `kennel-desktop commits` and “Commit by Session”.** They read
  the uncommitted changes and match them to the sessions' edits as `why` does. Only after you
  say yes, they write to that repository: the commits and the file contents in them, on the
  branch that is out, and an index file of Kennel's own inside `.git` while they work, removed
  afterwards. Your files, other branches and remotes are left alone; nothing is pushed.
  Each session's commit message holds the first line of what you asked that session (with
  anything that looks like a key or a token masked) and the session's full id, so both become
  part of the history and go to anyone you push it to; you can read every message in the plan
  before saying yes. When `commit.gpgsign` is set, Git signs the commits with the signing
  program and key its settings name, as `git commit` does. Making them runs the checkout's
  prepare-commit-msg and commit-msg hooks on each message through `git hook run`, as
  `git commit` would; the plan only looks at which hooks are there (with `git hook list`, when
  your Git has it) and runs none. The plan never runs a Git filter
  on what HEAD holds (Git LFS, say, whose smudge may download files), so such files go whole
  into the last commit; making the commits stages them as `git add` does, which runs their
  clean filter.
- **What is left uncommitted in your agent tabs' folders**, for the count on their rows,
  with Settings › Tabs › “Show uncommitted changes on rows” on: in the folder of each Claude
  or Codex tab that is in a Git checkout, Kennel runs `git diff --numstat HEAD` and
  `git ls-files --others --exclude-standard` (with Git's optional locks off, so it never
  holds up your own Git), and reads each new file Git doesn't track yet, up to 1 MB, to
  count its lines. A symbolic link is never followed, so nothing outside the folder is read
  through one. Only when a turn ends, a tab comes into sight, the window comes back to
  the front or the folder's branch changes; never on a timer. The paths and counts stay in
  memory only, and `desktop.json` keeps only whether the setting is on.
- **The same, for `kennel-desktop log` and `kennel-desktop lsp`.** `log` reads the edits,
  prompts and commands your sessions and the agents they started recorded in a project (and
  `tabs.json` for the second accounts of workspaces and folders, as `why` does) and prints
  them. `lsp`, which your editor starts, also gets the text of the files you open from the
  editor, over its standard input; it keeps that and what the transcripts said in memory
  only while the editor runs it, and opens no socket and no network connection. Opening a
  session from it asks the running Kennel through its doorbell, as `why --open` does.
- **The same, for `kennel-desktop recover`.** It reads the edits your Claude sessions recorded
  in the project you name, and for the last edit to each file, the line its outcome is on
  again, with the whole file in it. It reads the project's files to leave out those that are
  as rebuilt, and writes only into the new `<folder>.recovered-<time>` folder it makes beside
  the project, never into the project or the transcripts.
- **A turn's receipt.** `log --markdown` prints what `log` reads, as Markdown. `M` in the
  inbox or the timeline reads the same for one session of the tab, the one it names, from
  its transcripts and the agents' it started, off the UI thread and in memory only, and puts
  the receipt on your clipboard; nothing is written to disk. Its prompt and commands are
  masked as `log` masks them, and for a turn asked inside the current 5-hour window it holds
  the tab's share of that window, which Kennel already has. What you paste it into, a pull request say, is yours to choose.
- **The end of a Claude tab's transcript**, its last megabyte at most: when the tab starts
  waiting on you, for the tool call it waits on (the command, the file, the address or the
  question, with anything that looks like a key, a token or a password masked by its
  pattern, so other private arguments show as written), to show on its row, in the inbox
  and in the notification (which your system may show on the lock screen and keep in its
  notification history, like any notification; turn them off in settings); and as Kennel
  starts, for whether each turn `mid-turn.json` names was really cut off. What it finds is
  kept in memory only, until the tab stops waiting or works again.
- **The token counts in your transcripts**, for each tab's share of your plan's 5-hour and
  weekly windows and for the brakes: the usage numbers on every Claude assistant message and
  every Codex token count (with the rate limit percentages Codex writes next to them), and
  the model each message or Codex turn names, from the transcripts written in those windows.
  For a Claude tab it also reads the end of each transcript in its project's folder written
  in the 5-hour window, once per project folder after Kennel starts, and for a tab asleep
  then when it wakes, for the record Claude leaves when `/clear` moves on to a new
  session, so the sessions the tab ran before count; only their ids are kept, in memory.
  Only the counts, their times and those models are kept, in
  memory, until Kennel quits. For the forecast, Kennel keeps the 5-hour percentages the
  account reported in the last 15 minutes, with their times, in memory.
  The library's usage view and `kennel-desktop usage` read the same counts from the
  transcripts written in the last 7, 14 or 30 days, with each session's folder, title and
  account, when the view opens or the command runs. Nothing of it is stored: the view lets
  go of it when you leave it or close the library, and the command when it exits.
- **The shell commands a working tab's agent queues**, for the tripwire, while undo is on: the
  session file of each Claude or Codex tab that is in a turn (working, or waiting on you to
  approve a command), read every half second from where the last read stopped (the last 64 KB
  the first time) and at once when it starts waiting on you, for the commands its shell tool
  was given, when each was logged, and which have a result. Only where the last read stopped
  is kept, in memory, with when you approved a command in each tab's turn; a command that can
  destroy files is kept in memory until its turn ends, and named in the copy taken for it (see
  `snapshots/` above).
- **What a turn asked and ran**, for its receipt, while undo is on: when a Claude or Codex
  tab's turn ends, the last 8 MB of its session file, for the last prompt you typed before
  the turn ended and the commands run during it. Only the receipt's one line is kept, with
  keys and tokens masked, in memory until Kennel quits.
- **The tool calls in a tab's session**, only with “Stop a tab stuck in a loop” on: the end of
  the session file each Claude or Codex tab runs now (its last 512 KB, then what it gains),
  for which tool was called with what input, whether it failed and what its result said, and
  when you or the session typed something. Only a hash of each call with its result, a count,
  and the ids of the calls still waiting for their result and of the message each was sent in
  are kept, in memory, while the tab runs; never what the call ran or said.
- **Whether you're at the computer**, for the brake while you're away and the reserve: when
  you last pressed a key or clicked in Kennel (kept in memory); on macOS how long since any
  key or pointer input on the computer, as a number of seconds CoreGraphics gives, never
  which keys or where; and whether the screen is locked, as systemd-logind tells it on Linux
  and the login session on macOS. Asked only when the brakes look, kept in memory.
- **The files in your agent tabs' folders**, to keep the copies above, and your Git ignore rules
  (the folder's `.gitignore` files, `.git/info/exclude` and your global excludes) to leave out
  what Git leaves out, and where the repository's branches and stash point (`packed-refs`,
  `refs/heads`, `refs/stash` and the stash's log). With the timeline open, Kennel runs
  `git cat-file` and `git rev-list --count` in the repository to tell lost commits from new
  work. Kennel writes into your project only when you restore from the timeline or undo a
  restore, to finish a restore a stopped Kennel left halfway, and when you pick “Bring Back”
  on a lost branch or stash entry, which runs `git branch` or `git stash store` to add one.
- **Claude's own settings files**, read only, to find and run your status line command (see
  “Usage Limits” in the [full guide](desktop/README.md)), and two entries of `.claude.json`:
  the usage Claude Code caches there and its account's plan name (“Max”), which the usage
  popover shows. Nothing else of the account (no email, name or token) is read.
- **What the CLIs report in the terminal**, the escape sequences that say whether an agent is
  working or waiting on you. For an agent or shell that sends none, Kennel notes its bells,
  the desktop notifications it asks the terminal for (it counts them and doesn't show or keep
  their text) and when its output arrives, in memory only, to tell working, finished and
  waiting on you.
- **Your system's time zone files**, on Linux and macOS: when a tab stops at its usage limit
  and Claude names a zone beside the reset time (“resets 3:40pm (America/New_York)”), Kennel
  reads that zone's file in `/usr/share/zoneinfo` to know when it resets, and keeps nothing.
- **The text on a tab's screen, for keyboard hints** (`Alt+H`): the paths, links, Git hashes
  and session ids in view, found once when you press the key and kept in memory only until
  you pick one or put the labels away. A path you pick is looked up on disk then; what you
  copy goes only to your clipboard. Nothing is stored.
- **The text on the open tab's screen, for a screen reader**: only while one (VoiceOver,
  Orca, Narrator) is connected, Kennel reads the rows in view and where the cursor is, at most
  about three times a second while they change, and hands them to your system's accessibility
  interface, as any app hands it what it shows. It is kept in memory only, and dropped the
  next time the tab is drawn without a screen reader connected. Nothing is stored.
- **What a program in a tab asks to copy** (OSC 52): Kennel puts the text on your clipboard,
  up to 1 MB, and keeps no copy of it; the toast says only its size and the tab. A program
  can never read your clipboard through Kennel. Settings › Terminal › “Let programs copy to the
  clipboard” turns this off, and then the text is dropped as it arrives.
- **How a program in a shell tab says to resume it** (OSC 7577), such as Neovim naming the
  session file it just saved. The first process of each shell tab started while this is on
  gets a random token in `OSC7577_TOKEN`, new at every start and never stored or logged, which
  a program signs its report with, so text that is only printed in a tab (a file with `cat`, a
  remote host over ssh) cannot make one. Claude, Codex and other agent tabs get none. Kennel
  keeps the command (its arguments as the program sent them, its folder if it sent one, and
  otherwise the folder the system said the program was in) in `tabs.json`, for the program that
  sits nearest the tab's own shell, until that program quits (a short moment after), says it
  need not be resumed, or you close the tab. The next time Kennel starts that tab it runs the
  command once, forgetting it first so a failed or crashing resume is never run again, but only
  if it is one it trusts: Neovim, Vim, Helix, lazygit, htop, btop, pi, opencode, crush, Gemini,
  Codex or Claude, with no arguments or the one way each picks up where it was (`nvim -S file`,
  `claude --resume id`), and when named by a path, only the file the name finds on your PATH or
  one in a system folder. Never ssh, a shell, sudo, or a program with other arguments; those
  are kept and not run. Kennel asks the system for your processes to check that the program
  that reported is yours and runs in that tab, where it is, and to see when it quits. Settings
  › Terminal › “Bring back programs that say how to resume” turns this off, and then nothing
  is kept, and what was kept is deleted. As root, and on Windows for now, Kennel keeps and
  runs nothing.
- **Why a program in a tab waits on you** (OSC 7501's `kind` and `msg`): the one line a program
  sends when it asks for permission or an answer, shown in that tab's status tooltip while it
  waits. Anything that hides or reorders text is taken out of it first. It is kept in memory
  only, and never stored or sent anywhere.
- **How much memory and CPU Kennel and its tabs use**, as the system reports them for your own
  processes, for the memory on each tab and Settings › About › Footprint. The readings stay in
  memory and are never stored. “Copy as Markdown” puts them on your clipboard only when you
  click it, with each tab named by its program, not by its name or folder; an agent you added
  yourself is called “custom agent”, not by the name you gave it. To warn about a tab running
  away, Kennel also reads the CPU time each tab's processes have used, keeps the last reading
  and how long and how hard a tab has been at high CPU while idle in memory, and forgets them
  when the tab sleeps or closes. While the window is hidden it reads once a minute for this
  only while the last reading found a tab it hasn't warned about yet idle at 40% of a core or
  more, or at half the memory limit or more; turn the warning off in Settings › Tabs and, with
  idle tabs never put to sleep, it reads nothing then. “Sleep It” reads that tab's processes
  once more when you click it.
- **Whether the computer is short of memory**, with each of those readings: on macOS the
  kernel's memory pressure level, on Linux `/proc/pressure/memory` and `/proc/meminfo`, on
  Windows the system's free physical memory. On macOS Kennel also asks the system to tell it
  when memory gets tight. Only the answer is used, to put idle tabs to sleep, and nothing is
  stored. Whether you typed something into a tab you haven't sent is kept in memory for that
  too; what you typed is not.
- **Your login shell's environment, on a Mac**, when Kennel is opened from Finder or the Dock:
  it runs your shell once at start and keeps the variables it ends up with (your `PATH`, so
  `claude` and `codex` are found) in memory for the tabs, as a terminal would.
- **Which editors are installed**, to open a file or a tab's folder in one: whether the
  editors Kennel knows by name are in a folder on your `PATH`, asked when a click, a path's
  hover card or “Open in Editor” needs it, and on a Mac whether each editor app it knows has
  its command line program in `/Applications` or `~/Applications`, asked once a run and each
  time Settings › Editor opens. The answers stay in memory only, and Kennel never lists what
  else is installed. The editor's command you pick is saved in `desktop.json`.
- **The command a shell tab runs**, to name a tab you haven't named: the command line of the
  program that has the tab's terminal (on Windows, the newest program the shell started in
  the tab), read from the system a moment after the tab prints something and at most once
  a second while it keeps printing. Only the name it gives (“cargo test”) is kept, in
  memory, until the command ends or the tab stops; it is never stored.
- **The files a Codex tab's programs hold open, on Linux and macOS**: the paths only, read
  from the system for the tab's own processes, every 2 seconds for up to 30 seconds while a
  new Codex tab looks for its session, and for a Codex tab that has one, at most once every
  2 seconds while Codex says it is working, to find the rollout its Codex writes. Everything
  but that rollout's path is dropped at once; nothing is stored but the session id it names.

- **The TCP ports a tab's programs listen on**: the port numbers only, read from the system
  for the tab's own processes, with the memory figures while the window is on screen and
  only for a tab whose programs changed in the last 30 seconds or whose agent is working, to
  show “:3000” on its row. They stay in memory only. Kennel never connects to them; a click
  on one asks your browser to open `http://localhost:` and the port.

Kennel never writes to `~/.claude`, `~/.codex` or any other tool's files, never installs
hooks or plugins, and never reads your Claude or Codex login.

## The Website

Kennel's website counts its visits with Cloudflare Web Analytics: how many people came, from
which site, and roughly where in the world. It sets no cookies, keeps no profile of you and
doesn't follow you to other sites. The app itself sends nothing, website or not.

## Questions

Open an issue, or for anything sensitive, see [SECURITY.md](SECURITY.md).
