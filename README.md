<p align="center">
  <img src="desktop/assets/kennel.svg" alt="Kennel" width="96" height="96" />
</p>

<h1 align="center">Kennel</h1>

<p align="center"><b>Every agent CLI you run, in one native window that brings every session back.</b></p>

<p align="center">
  Kennel runs the real <code>claude</code>, <code>codex</code>, your shell or any other agent CLI
  in a sidebar of named tabs, on Linux, macOS and Windows. Quit, crash or reboot, and every tab
  comes back on its exact session. It reads the sessions already on your disk, so it knows what
  each agent did, with no hooks.
</p>

<p align="center">
  <a href="https://github.com/xevrion/kennel/actions/workflows/ci.yml"><img src="https://github.com/xevrion/kennel/actions/workflows/ci.yml/badge.svg" alt="Checks" /></a>
  <a href="https://github.com/xevrion/kennel/releases/latest"><img src="https://img.shields.io/github/v/release/xevrion/kennel?color=blue" alt="Latest release" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-blue.svg" alt="MIT licensed" /></a>
  <img src="https://img.shields.io/badge/platform-Linux%20%C2%B7%20macOS%20%C2%B7%20Windows-blue" alt="Linux, macOS and Windows" />
</p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: light)" srcset="docs/media/hero-light.png" />
    <img src="docs/media/hero-dark.png" alt="Kennel with two folders of agent tabs: one working, one waiting on you, the rest asleep, and a Claude session mid-turn in the pane" width="100%" />
  </picture>
</p>

## Install

```sh
curl -fsSL https://getkennel.dev/install.sh | sh    # Linux and macOS
irm https://getkennel.dev/install.ps1 | iex         # Windows, in PowerShell
```

Or with a package manager:

```sh
brew install --cask xevrion/tap/kennel              # macOS
brew install --formula xevrion/tap/kennel           # Linux (x86_64)
nix run github:xevrion/kennel                       # NixOS (x86_64, flakes on)
scoop bucket add xevrion https://github.com/xevrion/scoop-bucket
scoop install xevrion/kennel                        # Windows, after adding the bucket
```

The one-line installers check the download against the release's `SHA256SUMS` and install for
your user, with no sudo. Read them first if you like:
[`install.sh`](site/public/install.sh), [`install.ps1`](site/public/install.ps1).

Kennel runs on Linux (x86_64, X11 and Wayland), macOS (Apple silicon; Intel in testing) and
Windows (x86_64; the basics have run on a real PC, and notifications, undo, who wrote this and
the brake there are in testing). Agent tabs need `claude` or `codex` on your `PATH`; shell tabs
work without them.

**Unsigned builds.** Kennel isn't signed yet. The one-line installers and Homebrew handle it; a
`Kennel.app` unzipped from a browser download needs this once:
`xattr -dr com.apple.quarantine /Applications/Kennel.app`. On Windows, if SmartScreen warns,
choose **More info**, then **Run anyway**.

<details>
<summary>Release files, AppImage, Arch, removing Kennel, building from source</summary>

Each [release](https://github.com/xevrion/kennel/releases) carries:

| System | File |
|---|---|
| Any distro | `kennel-desktop-<version>-linux-x86_64.tar.xz`: unpack it and run `./install.sh` |
| Any distro | `kennel-<version>-linux-x86_64.AppImage`: `chmod +x` it and run it (without FUSE, add `--appimage-extract-and-run`) |
| Debian, Ubuntu | `sudo apt install ./kennel_<version>_amd64.deb` |
| Fedora | `sudo dnf install ./kennel-<version>-1.x86_64.rpm` |
| openSUSE | `sudo zypper install --allow-unsigned-rpm ./kennel-<version>-1.x86_64.rpm` |
| macOS | `kennel-<version>-macos-universal.zip`: move `Kennel.app` to Applications |
| Windows | `kennel-<version>-windows-x86_64.zip`: unzip it and run `kennel-desktop.exe` |

Linux builds need glibc 2.35 or newer (Ubuntu 22.04, Debian 12, Fedora 36 and later) and a
Vulkan driver. On Arch, until it is on the AUR, run `makepkg -si` in
[`desktop/packaging/aur/kennel-bin`](desktop/packaging/aur/kennel-bin); it downloads the
release's `.tar.xz` and checks its SHA-256. To keep the Nix package,
`nix profile install github:xevrion/kennel#kennel`; it needs `hardware.graphics.enable`, and on
other distros a Nix-built program may not load the system's Vulkan driver. Homebrew on Linux
adds Kennel to your app menu once you make the links `brew info --formula xevrion/tap/kennel`
prints.

To remove Kennel: `curl -fsSL https://getkennel.dev/uninstall.sh | bash` (Linux, macOS),
`irm https://getkennel.dev/uninstall.ps1 | iex` (Windows), `brew uninstall --cask kennel`
(`--formula` on Linux), `scoop uninstall kennel` or `nix profile remove kennel`. Your tabs and
settings stay, and no Claude Code or Codex CLI session is touched.

From source, with Rust and GPUI's libraries ([CONTRIBUTING.md](CONTRIBUTING.md#building)):
`git clone https://github.com/xevrion/kennel && kennel/desktop/packaging/install.sh`.

</details>

## What You'll Use It For

Keys are Linux · macOS · Windows. “All Keys” in the app (`Alt+/` · `⌘/` · `F1`) shows yours,
and every one can be changed.

### Every Session Comes Back

Quit Kennel, reboot, or lose the battery mid-run, and every tab comes back with its name and
folder. Claude and Codex tabs pick up their exact session by id (`claude --resume <id>`,
`codex resume <id>`), so there is no `cd` into each project and no guessing in a resume picker.

Tabs come back asleep, apart from the one you were on; `Enter` wakes one. The agent processes
don't outlive a crash, their sessions do. When a Claude turn was cut off halfway, its row says
what it was doing (“Cut off while running cargo test”) and one click continues it. The tab
list is saved whole on every change, so a crash never leaves it half written. A tab you closed
by mistake comes back with `Ctrl+Shift+T` · `⇧⌘T` · `Ctrl+Shift+T`.

<img src="docs/media/restore.gif" alt="Quitting Kennel and opening it again: every tab comes back asleep, and waking one resumes its exact session" width="100%" />

### One Window for Every Agent CLI

Each tab runs the real CLI, exactly as it ships: Claude Code, Codex CLI, a shell, or any other agent
CLI. Kennel draws no chat window of its own, so a new CLI feature works the day it ships. Tabs
sit in folders you can nest, drag and fold, and can be pinned to the top.

Besides Claude and Codex, Kennel knows 30 agent CLIs (OpenCode, Gemini CLI, Aider, Crush, goose and
more) and offers the ones on your `PATH` in the new tab dialog (`Alt+N` · `⌘T` ·
`Ctrl+Shift+N`), each with its own continue flag where its docs give one. Any other CLI can be
added in Settings › Agents. Exact resume by id is for Claude and Codex; the presets were
checked against each CLI's docs, not run against each one. `Ctrl+Shift+K` · `⌘P` ·
`Ctrl+Shift+K` jumps to any tab by a few letters of its name.

<img src="docs/media/agents.gif" alt="The new tab dialog lists the agent CLIs installed, each with how it resumes" width="100%" />

### Tabs Sleep, and Wake into the Same Session

Fifteen agents open and you're using two? An idle tab can stop its agent and give its memory
back, then wake into the same session on `Enter`. Sleep one tab (`Alt+Z` · `⌥⌘S` ·
`Ctrl+Shift+Z`), every idle tab at once (`Alt+Shift+Z` · `⌥⇧⌘S` · `Ctrl+Shift+X`),
or let them sleep after 15 minutes, 1 hour or 4 hours. Kennel never sleeps the tab you're on
or one that is working, waiting on you or running a command.

When the computer runs short of memory, Kennel sleeps idle agent tabs one at a time, the one
idle longest first, and offers to wake them again. That one skips tabs with text you haven't
sent. It has been tried on macOS and is in testing on Linux and Windows.

<img src="docs/media/sleep.gif" alt="Idle tabs go to sleep and Kennel says how much memory it freed; Enter wakes one into the same session" width="100%" />

### Find Any Session You Ever Ran

`Alt+G` · `⌘O` · `Ctrl+Shift+P` lists every Claude Code and Codex session on the machine,
started from any terminal on any date, with nothing to import, and opens the one you pick in a
tab, in the right folder, on its exact id. Press `Tab` in there to search inside them: what you
said, what the agent answered and what your open tabs printed. The search runs in memory and
writes nothing to disk.

The session library (`Alt+Shift+G` · `⇧⌘L` · `Ctrl+Shift+A`) shows them by project or
by day, each with its first prompt, where it stopped, the files it changed and the commands it
ran. Sessions written in the last 10 minutes that no tab has show dimmed under “Elsewhere” in
the sidebar, so a Claude session you started in another terminal is one click from a tab. Before
opening a session no tab has, Kennel checks the running programs and asks first if another
Claude Code or Codex may have it open. That check is covered by tests and not yet tried on a real
screen.

“Every session” means the default folders (`~/.claude` and `~/.codex`, or `CLAUDE_CONFIG_DIR`
and `CODEX_HOME`) and the accounts you've added to Kennel.

### See Which Agent Needs You

Each Claude and Codex tab shows whether its agent is working, waiting on you or finished, read
from what those two CLIs report themselves, with no hooks installed. A waiting Claude tab says
what it asks (“Run git push --force”, “Edit src/auth.rs”), and `Alt+U` · `⌘U` ·
`Ctrl+Shift+Y` jumps to the tab that has waited longest. The inbox (`Alt+I` · `⌘I` ·
`Ctrl+Shift+M`) lists what finished, asked or failed while you were away.

Other agent CLIs get the same marks from their bell, desktop notifications and output, never
from the words on screen; a question asked without a bell shows as finished. A desktop
notification comes when a background tab finishes or waits on you, and the tray icon (the menu
bar on a Mac) lists the tabs that need you. Notifications are tested on Linux and in testing on
macOS and Windows.

<img src="docs/media/needs.gif" alt="A tab turns amber when its agent waits on you, and Alt+U jumps to it" width="100%" />

## Also in Kennel

Because Kennel reads every Claude Code and Codex session on the machine, it can answer a few
questions about what the agents did. These are newer, and each says how far it has been tried.
The [full guide](desktop/README.md) has how each works and what it leaves out.

- **Undo what an agent did** (`Alt+Shift+U` · `⇧⌘U` · `Ctrl+Shift+Backspace`). Kennel
  keeps copies of an agent tab's folder in its own store before and while the agent works, and
  after an `rm -rf` or a `git reset --hard` shows what changed and brings the files back. Files
  Git doesn't ignore, up to 50 MB each; not databases or anything outside the folder. Used by
  hand on Linux; in testing on macOS and Windows. Off until you turn it on in Settings ›
  Undo.
  [More](desktop/README.md#undo-what-an-agent-did)
- **Who wrote this line** (`Alt+Shift+Y` · `⌘Y` · `Ctrl+Shift+J`, or
  `kennel-desktop why src/app.rs:42`). Names the Claude Code or Codex session that wrote a line,
  when and what you asked, and opens that session to ask why. It says unknown rather than
  guess. Used by hand on Linux; in testing on macOS and Windows.
  [More](desktop/README.md#who-wrote-this-line)
- **Your limit, per tab, and a brake** (experimental). Each Claude and Codex tab shows an
  estimate of its share of your 5-hour and weekly use (`Alt+L` · `⌘L` · `Ctrl+Shift+U`), and
  a brake from the tab menu stops a tab at its share. Tested with stand-in agents that burn
  tokens, not yet on a real Claude run. [More](desktop/README.md#the-brake)
- **Several accounts side by side.** A folder can run Claude or Codex on its own account, so
  work and personal sit in one window. Kennel never reads your login. Accounts by name, per
  workspace and per tab are in testing. [More](desktop/README.md#accounts)

Split view, workspaces, the mini window and more are in the guide too, all in testing.

## How It's Different

- **It starts from the sessions you already have.** Agent IDEs and orchestrators want new
  sessions started inside them; Kennel opens any session on your disk, from any date.
- **It runs the real CLI, untouched.** No chat window of its own and no wrapper.
- **It installs nothing into your agents.** No hooks, no plugins.
- **It is native.** Rust and [GPUI](https://www.gpui.rs), drawn on the GPU, with no browser
  engine inside, unlike Electron agent apps.

## Privacy

Kennel's own code opens no network connections and sends no telemetry; the agents in your tabs
talk to their own servers as usual. It never writes to `~/.claude` or `~/.codex` and never reads
your login. [PRIVACY.md](PRIVACY.md) lists everything it keeps and reads.

## Numbers

Measured once with [`scripts/bench.sh`](scripts/bench.sh) on one Linux laptop (Fedora 43,
i7-14700HX), release build, five shell tabs, on 2026-10-17, and not measured again since: about
160 MB of memory (PSS) for Kennel and its tabs (each agent CLI is its own process on top), about
1 second to the first window, and about 1% of one core when idle. On a MacBook Pro (Apple M6,
macOS 27.0), measured by hand on 2026-12-01 with five shell tabs: 0.28 seconds to the first
frame (0.50 on a busy machine), and 0.34% of one core when idle. Mac memory is measured as the
physical footprint, which doesn't compare with PSS, so those figures are only in the guide.
Waking a tab costs Kennel about 20 milliseconds (on the Mac, with undo off; with undo on, a
folder's first copy comes first); the rest is your agent starting up.
[How, and how to measure yours](desktop/README.md#numbers).

## Why It Exists

After every restart I opened fifteen terminal tabs, `cd`-ed into each project, typed
`claude --resume`, and scrolled a picker trying to remember which session was which. Kennel
starts from the sessions on your disk and remembers them for you from then on. It is built
inside Kennel, and it is what I use all day.

## More

- [Full guide](desktop/README.md): every feature, key and setting, on every system
- [CHANGELOG.md](CHANGELOG.md): what changed in each version
- [CONTRIBUTING.md](CONTRIBUTING.md): building, checks and rules. Open an issue before a bigger change.
- [SECURITY.md](SECURITY.md): report a security problem privately

## License

[MIT](LICENSE). The bundled Noto Color Emoji font is under the
[SIL Open Font License 1.1](desktop/assets/fonts/).

Kennel is an independent project, not affiliated with Anthropic or OpenAI. Claude Code and Codex
are their trademarks.
