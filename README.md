<p align="center">
  <img src="desktop/assets/kennel.svg" alt="kennel" width="96" height="96" />
</p>

<h1 align="center">kennel</h1>

<h4 align="center">
  <a href="#install">Install</a> |
  <a href="#undo-ask-brake">Undo, ask, brake</a> |
  <a href="#how-kennel-is-different">How it's different</a> |
  <a href="#what-you-get">Features</a> |
  <a href="#how-it-works">How it works</a> |
  <a href="desktop/README.md">Full guide</a> |
  <a href="CONTRIBUTING.md">Contributing</a>
</h4>

<div align="center">
  <h3>
    kennel knows what every agent did, and can take it back.<br />
    Every coding agent you run, in one native window. Claude Code and Codex resume by their exact id.
  </h3>
</div>

<p align="center">
  <a href="https://github.com/xevrion/kennel/stargazers"><img src="https://img.shields.io/github/stars/xevrion/kennel?style=flat&color=blue" alt="Stars" /></a>
  <a href="https://github.com/xevrion/kennel/actions/workflows/ci.yml"><img src="https://github.com/xevrion/kennel/actions/workflows/ci.yml/badge.svg" alt="Checks" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-blue.svg" alt="MIT licensed" /></a>
  <img src="https://img.shields.io/badge/platform-Linux%20%C2%B7%20macOS%20%C2%B7%20Windows-blue" alt="Linux, macOS and Windows" />
  <img src="https://img.shields.io/badge/built%20with-Rust%20%2B%20GPUI-orange" alt="Built with Rust and GPUI" />
  <a href="CONTRIBUTING.md"><img src="https://img.shields.io/badge/PRs-welcome-brightgreen.svg" alt="PRs welcome" /></a>
</p>

<div align="center">
  <img src="docs/undo.gif" alt="An agent in a kennel tab runs rm -rf src and the folder is gone; alt+shift+u shows what changed and restores all 22 files" width="100%" />
  <p align="center">
    <sub>An agent ran <code>rm -rf src</code>. <code>alt+shift+u</code> shows what changed since kennel's
    last copy, previews the restore, and brings all 22 files back.</sub>
  </p>
</div>

```sh
curl -fsSL https://getkennel.dev/install.sh | sh    # Linux and macOS
irm https://getkennel.dev/install.ps1 | iex         # Windows, in PowerShell
```

kennel is a desktop app that keeps every coding agent you run in one window, as a sidebar of
named tabs. Each tab runs the real `claude`, `codex`, your shell or any other agent CLI, exactly
as it ships. What makes it different:

- **One window for every agent.** Claude Code, Codex, a shell and [30 more agent
  CLIs](desktop/README.md#other-coding-agents), with a status mark that says which one is
  working and which one waits on you.
- **Sessions that resume exactly.** Quit, reboot or crash, and every tab comes back. A claude or
  codex tab wakes into its exact session by id, and `alt+g` opens any session on your disk,
  started from any terminal on any date; `alt+shift+g` lists them all by project or day.
  [More](desktop/README.md#the-session-library)
- **Undo for what an agent did.** An `rm -rf` or a `git reset --hard`: kennel kept a copy of the
  folder before the agent went to work, shows what changed and brings the files back.
  [More](#undo-ask-brake)
- **Who wrote this line.** Point at a line and kennel names the session that wrote it and what
  you had asked, then opens that session so you can ask why. [More](desktop/README.md#who-wrote-this-line)
- **A brake on your plan's limits.** Each tab's share of your 5-hour window, and a brake that
  stops the tab eating it. Experimental. [More](desktop/README.md#the-brake)
- **Several accounts side by side.** A work and a personal Claude or Codex account in one window,
  by folder, workspace or tab; accounts by name and per workspace are in testing.
  [More](desktop/README.md#accounts)

It is native: Rust and [GPUI](https://www.gpui.rs), drawn on the GPU. No browser engine inside,
no account, no hooks in your agents and no network connection of its own.

## Undo, ask, brake

kennel reads every Claude Code and Codex session on your machine, so it knows what each agent
did. Three things stand on that, with no hooks and nothing installed into your agents:

- **Undo what an agent did** (`alt+shift+u`). An `rm -rf`, a `git reset --hard`, a file
  emptied. Before an agent tab's agent starts (it waits for the copy), as it goes to work, and
  every few minutes while it works, kennel keeps a copy of the tab's folder in its own store
  (no git needed, deduplicated, capped per folder). The
  tab's timeline shows what changed since each copy and exactly what a restore will do, then
  brings the files back, and the restore can itself be undone. It covers what a shell command
  did too, not only the agent's own edits. Limits: the files under the tab's folder that git's
  ignore rules don't exclude (read even in a folder that isn't a repository), up to 50 MB
  each, minus what Settings › Undo leaves out (`node_modules`, private keys and the like); not
  databases, and nothing outside the folder.
- **Ask who wrote a line** (`alt+shift+y`, or `kennel-desktop why src/app.rs:42`). kennel
  replays the edits recorded in your sessions against the file as it is now, and names the
  session that wrote each line, when, and what you had asked it. Pick it and that exact session
  opens in a tab with "Why did you write src/app.rs:42?" typed in (from the command line, add
  `--open`). It works on code written before kennel was installed, and says unknown rather than
  guess, as it does for a session from a claude or codex version whose transcripts it can't
  fully read. `--json` is for editors, and `kennel-desktop lsp` is a language server that gives the
  same answer as a hover on the line; so far it is tested by scripted sessions over pipes on a
  Mac, not yet in an editor.
  `why --was src/app.rs:42` shows what agents took out there instead, the lines a deleted
  guard clause held included, with the session and prompt behind each, and "Who wrote this?"
  lists them under "Removed or changed here".
  `kennel-desktop log` lists what every session did in a project, newest first, like
  `git log`, and `kennel-desktop recover FOLDER` rebuilds files claude sessions wrote there
  that are gone, byte for byte from what they recorded or not at all, into a new folder beside
  the project.
- **Brake the tab eating your limit** (experimental, the tab menu). So far it is tested with
  stand-in agents that burn tokens on a schedule, not yet on a real claude run. Every claude
  and codex tab shows its share of your 5-hour and weekly use, worked out from the token
  counts in its own session file.
  Set a brake on a tab ("stop at 20% of my window"), or one for while you're away, and kennel
  stops that tab at its share: esc first, then sleep. Waking it resumes the same session. A
  session from a version whose token counts kennel can't fully read gets no share, rather
  than a low one. It
  looks ahead too: the meter says when the window runs out at this pace, and two settings, off
  unless you turn them on, keep the end of the window for the tab you're in and stop an agent
  failing the same call over and over. Those two are tested on hand-written transcripts, not
  yet on a running agent, and the forecast only in unit tests.

Undo, who wrote a line and the brake's stop at a share have been used by hand on Linux only
so far; the forecast, the reserve and the loop stop have not been used by hand yet. Their
automated tests also run on macOS. On macOS and Windows they are in testing. Undo is tested
by doing the damage for real in throwaway repositories, with a test that replays random
edits, deletes and restores and checks nothing is lost, and with kennel killed in the middle of a copy and of a restore. The brake is tested against stand-in
agents that burn tokens on a schedule, not yet against a real claude run. How each works and
what it leaves out is in the [full guide](desktop/README.md).

Keys in this README are the Linux ones. On a Mac they are ⌘ keys (`shift+cmd+u` for undo,
`cmd+y` for who wrote a line, `cmd+o` for any session), and on Windows kennel stays off `alt`,
which programs in the background take (`ctrl+shift+backspace`, `ctrl+shift+j`,
`ctrl+shift+p`). All keys in the app (`alt+/`, `cmd+/` on a Mac, `f1` on Windows) shows
yours, and the guide has [every key on every system](desktop/README.md#your-own-keys).

## How kennel is different

Most tools for coding agents are one of two kinds. Agent IDEs and orchestrators want you to
start new sessions inside their own app, often through their own chat window. Terminal
workspaces run your agents in panes inside the terminal you already use. kennel is a desktop
app built around your sessions instead:

- **It starts from the sessions you already have.** Any Claude or Codex session on your disk,
  started from any terminal on any date, opens in a tab and resumes by its exact id. Nothing
  to import, and nothing has to be started inside kennel first.
- **It runs the real CLI, untouched.** No chat window of its own and no wrapper around the
  agent: a tab runs `claude` or `codex` exactly as it ships, so a new CLI feature works in
  kennel the day it comes out.
- **It installs nothing into your agents.** No hooks and no plugins; see
  [what kennel doesn't do](#what-kennel-doesnt-do). A waiting claude tab says what it asks
  for ("Run git push") when its transcript shows it.
- **Tabs sleep.** A tab you aren't using can stop its process, use no memory, and wake into the
  same session when you press enter. Keeping fifteen tabs costs only what the awake ones use.
- **It is native.** No browser engine, and about 160 MB for kennel and five shell tabs when
  [last measured](#numbers) (each agent CLI is its own process on top).
- **It doesn't run your work for you.** No task board and no agent of its own. kennel keeps
  your sessions in order and tells you which one needs you; what the agents do is up to you.

## Why it exists

After every restart I opened fifteen terminal tabs, `cd`-ed into each project, typed
`claude --resume`, and scrolled a picker trying to remember which session was which. Then I'd
find a session from last week I forgot existed.

The agent IDEs I tried didn't fix that: they want you to start new sessions inside them, not
bring back the ones you already have. kennel starts from the sessions on your disk. `alt+g`
lists every Claude and Codex session you have, from any terminal, any date, and opens one in a
tab in the right folder. From then on kennel remembers it for you.

kennel is built inside kennel. It is what I use all day.

## Install

kennel runs on Linux (x86_64, X11 and Wayland), macOS (Apple silicon; Intel in testing) and
Windows (x86_64). On Windows the basics have run on a real PC, and notifications, undo, who
wrote this and the brake there are still in testing.

Linux and macOS, in one line:

```sh
curl -fsSL https://getkennel.dev/install.sh | sh
```

Windows, in PowerShell:

```powershell
irm https://getkennel.dev/install.ps1 | iex
```

Each downloads the newest release, checks it against the release's `SHA256SUMS`, and installs
it for your user, with an icon and an app menu entry. No sudo, nothing outside your home
folder. The scripts are [`site/public/install.sh`](site/public/install.sh) and
[`site/public/install.ps1`](site/public/install.ps1) if you want to read them first. kennel
needs `claude` and/or `codex` on your `PATH` for agent tabs; shell tabs work without them.

**Package managers.**

```sh
brew install --cask xevrion/tap/kennel   # macOS, with Homebrew
brew install xevrion/tap/kennel          # Linux (x86_64), with Homebrew on Linux
nix run github:xevrion/kennel            # NixOS (x86_64, flakes on)
nix profile install github:xevrion/kennel#kennel   # NixOS, to keep it
```

```powershell
winget install --id Xevrion.Kennel -e    # Windows
scoop bucket add xevrion https://github.com/xevrion/scoop-bucket
scoop install xevrion/kennel             # Windows, with Scoop
```

They install the same build as the release files below, checked against its SHA-256. The
Homebrew cask takes macOS's quarantine mark off `kennel.app` once Homebrew has checked the
download, since kennel isn't signed with a Developer ID yet; without that macOS won't open it.
Homebrew on Linux leaves kennel out of your app menu until you make the two links
`brew info xevrion/tap/kennel` prints. winget and Scoop put `kennel-desktop` on your PATH,
and Scoop adds a Start menu entry. The Nix package draws through the system's graphics
driver, so `hardware.graphics.enable` has to be on, as it is on any NixOS desktop; on other
distros a Nix-built program may not load the system's Vulkan driver, so use a package below
there. To remove kennel again: `brew uninstall --cask kennel` (`brew uninstall --formula kennel` on
Linux), `winget uninstall --id Xevrion.Kennel -e`, `scoop uninstall kennel` or
`nix profile remove kennel`.

**Packages.** Each release on the
[releases page](https://github.com/xevrion/kennel/releases) carries these:

| system | package |
|---|---|
| any distro | `kennel-desktop-<version>-linux-x86_64.tar.xz`: unpack it and run `./install.sh` |
| any distro | `kennel-<version>-linux-x86_64.AppImage`: `chmod +x` it and run it, nothing to install |
| Debian, Ubuntu | `kennel_<version>_amd64.deb`: `sudo apt install ./kennel_<version>_amd64.deb` |
| Fedora | `kennel-<version>-1.x86_64.rpm`: `sudo dnf install ./kennel-<version>-1.x86_64.rpm` |
| openSUSE | the same `.rpm`: `sudo zypper install --allow-unsigned-rpm ./kennel-<version>-1.x86_64.rpm` |
| macOS | `kennel-<version>-macos-universal.zip`, for Apple silicon and Intel (Intel in testing): unzip it and move `kennel.app` to Applications |
| Windows | `kennel-<version>-windows-x86_64.zip`: unzip it anywhere and run `kennel-desktop.exe` |

The Linux builds need glibc 2.35 or newer (Ubuntu 22.04, Debian 12, Fedora 36 and later) and
a Vulkan driver, which the AppImage takes from the system too. Without FUSE, start the
AppImage with `--appimage-extract-and-run`. On Arch, until the AUR packages are up, build
the AUR package from this repository: `makepkg -si` in
[`desktop/packaging/aur/kennel-bin`](desktop/packaging/aur/kennel-bin), which downloads the
release's `.tar.xz` and checks its SHA-256. The one-line install on macOS puts `kennel.app`
in `~/Applications` and `kennel-desktop` on your PATH; on Windows it installs for your user in `%LOCALAPPDATA%\Programs\kennel`, with a Start menu
entry, and needs no admin rights.

`kennel.app` isn't signed with a Developer ID yet, so macOS refuses to open it from a zip you
downloaded in a browser. After moving it to Applications, run this once:

```sh
xattr -dr com.apple.quarantine /Applications/kennel.app
```

The one-line install doesn't need it.

To take kennel out again, `curl -fsSL https://getkennel.dev/uninstall.sh | bash` on Linux
and macOS (or `./uninstall.sh` from the `.tar.xz`), or `irm https://getkennel.dev/uninstall.ps1 |
iex` on Windows. Your tabs and settings stay where they are (`~/.local/state/kennel` on Linux,
`~/Library/Application Support/kennel` on macOS, `%LOCALAPPDATA%\kennel` on Windows), and no
Claude or Codex session is touched.

**From source.** You need Rust (`rustup` picks the right version) and GPUI's system
libraries, listed for Ubuntu and Fedora in [CONTRIBUTING.md](CONTRIBUTING.md#building):

```sh
git clone https://github.com/xevrion/kennel
kennel/desktop/packaging/install.sh
```

## What you get

<div align="center">
  <img src="docs/hero.png" alt="kennel with two folders of agent tabs in the sidebar: one working, one waiting on you, the rest asleep" width="100%" />
  <p align="center">
    <sub>Folders of named tabs. A spinner means the agent is working and an amber ring that it is
    waiting on you; a dimmed name is asleep: stopped, using no memory, and one keypress from
    resuming the same session.</sub>
  </p>
</div>

**Your sessions, all of them**
- `alt+g` opens any Claude or Codex session on disk, including ones started in another
  terminal. No import step, no date limit.
- `tab` in there searches inside every session: what you said and what the agent answered,
  without tool output. A few seconds the first time over gigabytes, milliseconds after.
  What your awake and sleeping tabs printed (a dev server's error, a test run) is listed
  first, and `enter` goes to that tab with the line found.
- Closed a tab by accident? `ctrl+shift+t` brings it back into the same session. The last 20
  sit under "Recently closed" in `alt+g`.

**Never lose a session**
- Every tab comes back after a restart, asleep, with the same name and folder. A claude or
  codex tab wakes into its exact session when you press enter (`claude --resume <id>`,
  `codex resume <id>`). qwen, pi and goose tabs are given an id when they start and resumed by
  it, with the flags their docs give (checked against the docs, not yet tried with those CLIs),
  and other agents continue their latest session, where their CLI has a flag for it. A tab
  asleep runs no process and holds no memory of its own.
- A turn an agent was in the middle of when kennel stopped is cut off; its session is kept.
  When a claude tab's transcript ends mid-turn, kennel says so at the next start and offers to
  continue it.
- If you ran `/clear`, kennel follows Claude's own pointer to the newest session, and
  "Session" in a claude tab's menu gets back the ones from before it.
- Closing a tab never deletes anything. Transcripts belong to Claude and Codex.
- Closing the window keeps agents running. kennel tells you when one finishes or needs you.

**Know which agent needs you**
- A claude or codex tab's dot shows what its agent is doing: working, waiting on you,
  finished. Those two report it themselves. For another agent tab, kennel reads its bell,
  the desktop notifications it asks for and whether its output keeps coming, never the
  words on screen; hover the dot to see which ("from its bell"). A question such an agent
  asks without ringing its bell shows as finished. That has been tried with a stand-in
  agent, not yet with each agent preset. Every tab shows whether it is awake or asleep, and
  when its program exits or can't start.
- `alt+u` jumps to the tab that has waited on you longest. Press it again for the next one.
- Rows say how long a tab has waited on you, and the inbox (`alt+i`) lists everything that
  finished, asked or failed while you were elsewhere.
- A desktop notification when a tab in the background finishes or waits on you, and a tray
  icon with the tabs that need you. Notifications are tested on Linux; on macOS and Windows
  they are in testing.
- The mini window (`alt+shift+m`), in testing: a small window above your other apps with the
  tabs waiting on you and what they ask, from every workspace. A click goes to the tab.
- Peek (hold `alt+shift`, press `v`), in testing: the tab you were on before, live in a card
  over yours, without leaving it.

**Keep agents moving**
- Hit your usage limit at night? kennel types "continue" into the stopped tabs the minute the
  limit resets.
- `alt+a` queues your next message while an agent works; kennel sends it when the turn ends.
- Start a tab with its task already typed, from the new tab dialog.
- Saved prompts (`alt+shift+t`), in testing: "run the tests and fix what fails" or `/compact`,
  typed into a tab with two keys, waiting for your `enter`.
- `alt+shift+o` watches a tab for some text ("tests passed") and notifies you once it shows.
- In testing: a dev server's port on its tab's second line (":3000", a click opens it), and
  what a claude or codex tab left uncommitted ("+120 −30, 4 files" on the second line, a dot
  on a one-line row).
- The laptop won't suspend in the middle of an agent's long task.

**Light on your machine**
- kennel's memory and the running tabs' total in the usage popover (`alt+l`), each tab's in
  Settings › About and on a row's second line once it is large. Idle tabs can go to sleep on their own
  after 15 minutes, 1 hour or 4 hours. kennel never sleeps a tab that is working, waiting on you, or running a build.
- `alt+shift+z` sleeps every idle tab now and says how much memory it freed.

**Organized your way**
- Folders, names, drag to reorder. A folder can have its own environment, so one folder can be
  your work Claude account and another your personal one, side by side.
- Split view: up to four tabs on screen at once, such as an agent beside its dev server.
  `ctrl+shift+\` splits the pane you are in, or drag a tab onto the terminal and see the
  layout you will get before you let go. A tab is only ever in one pane, and closing a pane
  never stops its tab. Simple splits, one level deep, not a terminal multiplexer.
- Workspaces: "Client work", "Side project", each with its own folders, tabs and split, and
  every agent in them still running while you are in another (`alt+shift+space`). The tabs
  you have land in "Main", and with only Main nothing changes. A workspace, a folder or a tab
  can run on an account of its own.
- Accounts by name, in testing: Settings › Accounts adds a Claude or Codex account by name
  ("work" uses `~/.claude-work`) and opens a tab where you sign in; kennel never reads the
  login.
- Race a task (`alt+r` in the new tab dialog), in testing: one task in two to four agents at
  once, each in its own Git worktree, then compare what each changed and keep one.
- Split view, workspaces and races are built and covered by automated tests, but in testing:
  nobody has used them on a screen yet.
- Rows are one line: the status mark when it says something, how long the tab has waited or
  worked, and what needs you soon. Settings › Tabs › "Show a second line on tab rows" adds its
  git branch, note, account, memory, 5-hour share, a dev server's port and what the tab left
  uncommitted. Start a tab in a fresh git worktree from
  the new tab dialog (`alt+n`, then `alt+b`).
- Any agent CLI as a tab. kennel knows 30 of them (opencode, gemini, grok, agy, cursor, copilot,
  kimi, amp, droid, devin, aider, crush and more) and offers the ones on your PATH in the new tab
  dialog, with no setup. Or add your own.
- `alt+l` shows your Claude and Codex plan limits and when they reset, read from what the CLIs
  report themselves.

**A real terminal**
- `alt+shift+a` copies the agent's last answer as the model wrote it, Markdown and code fences
  intact, with no box drawing or wrapped lines, even from a tab that is asleep. Tested on
  hand-written transcripts, not yet with a real claude or codex.
- Click `src/main.rs:42` in an agent's output to open your editor at that line. Hover an image
  path, or Claude's `[Image #1]`, to see it, without opening a photo viewer.
- A sleeping tab shows the last screen it had, so you know what each agent was doing.
- Find in scrollback, with case and regex (in testing), clickable links, color emoji, font
  zoom, and 33 themes, 22 dark and 11 light, each tested for contrast.
- Reset terminal (`ctrl+shift+r`), in testing: puts back a terminal a crashed program left
  stuck, keeping the program and the scrollback.
- Input methods (Pinyin, kana, Hangul, dead keys) compose in the terminal before anything
  reaches the program; tested in unit and headless tests only.
- Every button, switch and choice works from the keyboard, with a focus ring tested on every
  theme; `ctrl+f6` takes the keys from the terminal to the window's buttons.
- Drop files on a tab to paste their paths, quoted for a shell.
- `kennel-desktop open ~/Coding/api --codex` adds a tab from any terminal, and
  `--task "fix the login test"` starts it on a task, for your own scripts and Git hooks.

Every key is in All keys in the app (`alt+/`, `cmd+/` on a Mac, `f1` on Windows) and in the
[full guide](desktop/README.md#your-own-keys), for each system.

## What kennel doesn't do

- **No hooks.** kennel never writes to `~/.claude` or `~/.codex`. Agent status comes from what
  the CLIs already send to the terminal, so your settings files stay yours.
- **No login token.** kennel never reads or sends your Claude or Codex credentials. Usage limits
  come from Claude's status line and `codex app-server`, the same way the CLIs show them.
- **No network of its own.** kennel's own code opens no network connections and sends no
  telemetry. The agents in your tabs talk to their servers, as they do anywhere, and so does
  `codex app-server` when the usage popover asks it for your Codex limits.
  [PRIVACY.md](PRIVACY.md) lists everything kennel keeps and reads.
- **No custom chat UI.** It runs the real CLI and passes the bytes through, so every Claude Code
  and Codex feature works on day one.

## How it works

kennel stores a few things per tab in `tabs.json` in its state folder (the folders for each
system are above): a name, the folder, the program, and the session id. It writes that file on
every change, so even `kill -9` loses no tab. On start, every tab comes back asleep and only
the one you were on wakes.

For status, kennel listens for a small terminal escape sequence an agent sends when it starts
working, finishes, or waits on you, the way terminals learn the window title. Claude and Codex
already send it, so no plugin or hook is installed anywhere. In an agent tab whose program
sends none, a bell or a desktop notification it asks the terminal for (OSC 9, 777 or 99)
means it waits on you until you answer, and output that starts soon after you asked something
and keeps coming like a spinner's frames, not echoing what you typed, means it works until it
stops for 5 seconds. Memory per tab is read from `/proc` on Linux (PSS, so shared libraries
count once), as the physical footprint on macOS and as the private working set on Windows.

The terminal is `alacritty_terminal`, drawn on the GPU by GPUI.

## Numbers

Measured with [`scripts/bench.sh`](scripts/bench.sh) on one laptop (Fedora 43, RTX 4060),
release build, five shell tabs, on 2026-10-17. kennel has gained a lot since, and these have
not been measured again on this build:

| | |
|---|---|
| download | 20 MB `.tar.xz` (the binary is 55 MB), measured before the smaller build in the [full guide](desktop/README.md#numbers) |
| memory, kennel and its 5 shell tabs | about 160 MB (PSS) |
| idle CPU | about 1 % of one core |
| first window | about 1 second |
| network connections | 0 |

How these were measured, what they leave out, and how to run the same script against another
app are in the [full guide](desktop/README.md#numbers). Settings › About has a card for the
same kinds of numbers for your own kennel and tabs, which copies them as a Markdown table; it
passes its tests but has not been tried on a screen yet.
[`scripts/soak.sh`](scripts/soak.sh) is for running kennel for hours with stand-in agents and
checking it stays the same size. Only its self-test and dry run have run so far, so there are no
soak numbers yet.

## Run locally

```sh
cd desktop
cargo run                                      # new tabs start in the current folder
KENNEL_STATE_DIR=/tmp/kennel-test cargo run    # without touching your own tabs
cargo test --workspace
```

Always build from `desktop/`, where `rust-toolchain.toml` picks the Rust version.

## Contributing

Bug reports, fixes and small features are welcome. kennel stays small on purpose, so open an
issue before a bigger change. See [CONTRIBUTING.md](CONTRIBUTING.md) for the build, the
checks and the rules, and [SECURITY.md](SECURITY.md) to report a security
problem privately. What changed in each version is in [CHANGELOG.md](CHANGELOG.md).

## Built with

- [GPUI](https://www.gpui.rs) through [gpui-kit](https://crates.io/crates/gpui-kit), for the
  window and everything in it
- [alacritty_terminal](https://crates.io/crates/alacritty_terminal), for the terminal emulation
- [Noto Color Emoji](https://github.com/googlefonts/noto-emoji), for emoji

## Star history

<a href="https://star-history.com/#xevrion/kennel&Date">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://api.star-history.com/svg?repos=xevrion/kennel&type=Date&theme=dark" />
    <img alt="Star history" src="https://api.star-history.com/svg?repos=xevrion/kennel&type=Date" />
  </picture>
</a>

## License

[MIT](LICENSE). The bundled Noto Color Emoji font is under the
[SIL Open Font License 1.1](desktop/assets/fonts/).

kennel is an independent project, not affiliated with Anthropic or OpenAI. Claude Code and
Codex are their trademarks.
